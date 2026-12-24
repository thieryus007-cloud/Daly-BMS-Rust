//! Cycle de vie ISA-18.2 des alarmes de l'AlertEngine (`docs/contrats-socle.md` § 5.2) :
//! état de chaque alarme (active ou revenue, acquittée ou non, en sommeil, masquée par une
//! cause racine), acquittement par alarme, mise en sommeil pour une durée avec un motif, et
//! indicateurs de la norme (alarmes par jour, avalanches, permanentes, battantes, top 10).
//!
//! Une mise en sommeil est un silence du routage limité à l'alarme (étiquette `rule` et
//! étiquettes de l'instance). Une maintenance est un silence sur des étiquettes d'appareil
//! (ex. `bms_id="0x02"`), avec son motif. Le masquage par une cause racine reprend les
//! inhibitions du routage. L'état « hors service » de la norme n'est pas repris.
//!
//! Sous-module d'`alerts` (accès à la base et aux silences du moteur).

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;
use socle::evenement::{Alarme, EtatAlarme, Evenement, Severite, TypeEvenement, SCHEMA};
use socle::Service;
use tracing::{debug, info, warn};

use super::{labels_text, native_instance, now_ms, AlertEngine, DbOp, ORIGIN_BMS};
use crate::socle_evenements::{identifiant, SUJET};
use crate::bridges::alert_routing::{alert_labels, CompiledRouting, CompiledSilence, Firing, Silence};
use crate::bridges::alert_rules;

/// Alarme permanente : active depuis plus de 24 h.
pub const SEUIL_PERMANENTE_MS: i64 = 24 * 3_600_000;
/// Alarme battante : 3 déclenchements ou plus en 1 minute.
pub const FENETRE_BATTANTE_S: i64 = 60;
pub const RAFALE_BATTANTE: usize = 3;
/// Avalanche : plus de 10 déclenchements dans une période de 10 minutes.
pub const FENETRE_AVALANCHE_S: i64 = 600;
pub const SEUIL_AVALANCHE: usize = 10;
/// Charge acceptable pour un opérateur : une alarme par 10 minutes en moyenne.
pub const CIBLE_PAR_JOUR: usize = 144;
/// Période des indicateurs, en jours.
pub const JOURS_MAX: i64 = 90;

// =============================================================================
// Types de l'API
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sommeil {
    /// Silence du routage qui l'endort (le lever réveille l'alarme).
    pub silence:  i64,
    pub jusqu_ms: i64,
    pub motif:    String,
}

/// Une alarme et son état dans le cycle de la norme.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlarmeIsa {
    pub regle:         String,
    pub description:   String,
    /// `warning` ou `critical`.
    pub severite:      String,
    /// `bms` ou `promql`.
    pub origine:       String,
    /// Clé d'instance (objet JSON des étiquettes), à renvoyer pour acquitter ou endormir.
    pub instance:      String,
    /// Étiquettes lisibles (`bms_id=0x01`) ; vide pour une règle sans instance.
    pub etiquettes:    String,
    pub etat:          EtatAlarme,
    pub active:        bool,
    pub acquittee:     bool,
    /// Déclenchements non acquittés dans le journal.
    pub non_acquittes: i64,
    /// Début du déclenchement en cours, sinon dernier déclenchement (ms Unix).
    pub depuis_ms:     i64,
    pub valeur:        f64,
    pub sommeil:       Option<Sommeil>,
    /// Alarme active qui la masque (inhibition du routage) : « règle étiquettes ».
    pub masquee_par:   Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ResumeIsa {
    pub active_non_acquittee:  usize,
    pub active_acquittee:      usize,
    pub revenue_non_acquittee: usize,
    pub en_sommeil:            usize,
    /// Actives masquées par une cause racine (comptées aussi dans leur état).
    pub masquees:              usize,
    /// À traiter : actives non acquittées et revenues non acquittées, hors sommeil.
    pub a_traiter:             usize,
    pub critiques_a_traiter:   usize,
    pub silences_actifs:       usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct EtatIsa {
    pub ts_ms:   i64,
    pub resume:  ResumeIsa,
    pub alarmes: Vec<AlarmeIsa>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct JourIsa {
    /// Date locale `AAAA-MM-JJ`.
    pub jour:           String,
    pub total:          usize,
    pub critiques:      usize,
    pub avertissements: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pointe {
    pub debut_ms: i64,
    pub nombre:   usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Permanente {
    pub regle:       String,
    pub description: String,
    pub etiquettes:  String,
    pub severite:    String,
    pub depuis_ms:   i64,
    pub heures:      f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Battante {
    pub regle:           String,
    pub description:     String,
    pub etiquettes:      String,
    /// Rafales de 3 déclenchements ou plus en 1 minute.
    pub rafales:         usize,
    pub declenchements:  usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Frequente {
    pub regle:       String,
    pub description: String,
    pub etiquettes:  String,
    pub severite:    String,
    pub nombre:      usize,
    pub part_pct:    f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Acquittement {
    pub acquittes:        usize,
    pub non_acquittes:    usize,
    /// Délai médian entre déclenchement et acquittement, en minutes.
    pub delai_median_min: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Seuils {
    pub permanente_h:       i64,
    pub battante_rafale:    usize,
    pub battante_fenetre_s: i64,
    pub avalanche:          usize,
    pub avalanche_fenetre_s: i64,
    pub cible_par_jour:     usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Indicateurs {
    pub jours:              i64,
    pub total:              usize,
    pub critiques:          usize,
    pub avertissements:     usize,
    pub moyenne_par_jour:   f64,
    pub par_jour:           Vec<JourIsa>,
    pub pointe_10min:       Option<Pointe>,
    pub periodes_avalanche: usize,
    pub permanentes:        Vec<Permanente>,
    pub battantes:          Vec<Battante>,
    pub top10:              Vec<Frequente>,
    pub acquittement:       Acquittement,
    pub seuils:             Seuils,
}

// =============================================================================
// Lecture du journal
// =============================================================================

/// Clé d'instance d'une ligne du journal (les plus anciennes n'ont pas d'étiquettes).
fn cle_instance(origine: &str, adresse: u8, etiquettes: &str) -> String {
    if !etiquettes.is_empty() {
        etiquettes.to_string()
    } else if origine == ORIGIN_BMS {
        native_instance(adresse)
    } else {
        "{}".to_string()
    }
}

fn lisible(instance: &str) -> String {
    labels_text(&alert_rules::key_labels(instance))
}

/// Dernier déclenchement d'une instance.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Dernier {
    pub id:            i64,
    pub description:   String,
    pub severite:      String,
    pub origine:       String,
    pub valeur:        f64,
    pub ts_ms:         i64,
    pub acquitte:      bool,
    pub non_acquittes: i64,
}

/// Dernier déclenchement de chaque (règle, instance), tout le journal.
fn derniers(db: &Connection) -> rusqlite::Result<HashMap<(String, String), Dernier>> {
    // Colonnes nues avec MAX(id) : SQLite les prend dans la ligne du maximum.
    let mut stmt = db.prepare(
        "SELECT rule_id, origin, bms_address, labels, MAX(id), description, severity, value, \
                CAST(strftime('%s', timestamp) AS INTEGER), acknowledged, SUM(acknowledged = 0) \
         FROM alert_events WHERE event = 'triggered' \
         GROUP BY rule_id, origin, bms_address, labels",
    )?;
    let lignes = stmt.query_map([], |r| {
        let origine: String = r.get(1)?;
        let adresse = r.get::<_, i64>(2)? as u8;
        let etiquettes: String = r.get(3)?;
        Ok((
            (r.get::<_, String>(0)?, cle_instance(&origine, adresse, &etiquettes)),
            Dernier {
                id:            r.get(4)?,
                description:   r.get(5)?,
                severite:      r.get(6)?,
                origine,
                valeur:        r.get(7)?,
                ts_ms:         r.get::<_, Option<i64>>(8)?.unwrap_or(0) * 1000,
                acquitte:      r.get::<_, i64>(9)? != 0,
                non_acquittes: r.get(10)?,
            },
        ))
    })?;
    let mut out: HashMap<(String, String), Dernier> = HashMap::new();
    for l in lignes {
        let (cle, d) = l?;
        // Une même instance peut avoir des lignes avec et sans étiquettes.
        match out.get_mut(&cle) {
            Some(x) => {
                let n = x.non_acquittes + d.non_acquittes;
                if d.id > x.id {
                    *x = d;
                }
                x.non_acquittes = n;
            }
            None => {
                out.insert(cle, d);
            }
        }
    }
    Ok(out)
}

/// Un déclenchement de la période des indicateurs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Declenchement {
    pub regle:       String,
    pub instance:    String,
    pub description: String,
    pub severite:    String,
    pub ts_s:        i64,
    pub acquitte_s:  Option<i64>,
    pub jour:        String,
}

fn declenchements(db: &Connection, jours: i64) -> rusqlite::Result<Vec<Declenchement>> {
    let mut stmt = db.prepare(
        "SELECT rule_id, origin, bms_address, labels, description, severity, \
                CAST(strftime('%s', timestamp) AS INTEGER), acknowledged, \
                CAST(strftime('%s', acknowledged_at) AS INTEGER), date(timestamp, 'localtime') \
         FROM alert_events WHERE event = 'triggered' AND timestamp >= datetime('now', ?1) \
         ORDER BY timestamp, id",
    )?;
    let lignes = stmt.query_map(params![format!("-{jours} days")], |r| {
        let origine: String = r.get(1)?;
        let acquitte = r.get::<_, i64>(7)? != 0;
        Ok(Declenchement {
            regle:       r.get(0)?,
            instance:    cle_instance(&origine, r.get::<_, i64>(2)? as u8, &r.get::<_, String>(3)?),
            description: r.get(4)?,
            severite:    r.get(5)?,
            ts_s:        r.get::<_, Option<i64>>(6)?.unwrap_or(0),
            acquitte_s:  if acquitte { Some(r.get::<_, Option<i64>>(8)?.unwrap_or(0)) } else { None },
            jour:        r.get::<_, Option<String>>(9)?.unwrap_or_default(),
        })
    })?;
    lignes.collect()
}

// =============================================================================
// Calculs (sans base ni horloge : testés tels quels)
// =============================================================================

fn rang(a: &AlarmeIsa) -> (u8, u8, i64) {
    let etat = match a.etat {
        EtatAlarme::ActiveNonAcquittee => 0,
        EtatAlarme::RevenueNonAcquittee => 1,
        EtatAlarme::ActiveAcquittee => 2,
        EtatAlarme::EnSommeil => 3,
        EtatAlarme::Normale => 4,
    };
    (etat, u8::from(a.severite != "critical"), -a.depuis_ms)
}

/// État de chaque alarme : actives (déclenchées) et revenues sans acquittement.
pub(super) fn deriver(
    firing: &[Firing],
    derniers: &HashMap<(String, String), Dernier>,
    silences: &[CompiledSilence],
    routing: &CompiledRouting,
    now: i64,
) -> EtatIsa {
    let mut alarmes = Vec::new();
    let mut vues: HashSet<(String, String)> = HashSet::new();
    for f in firing {
        let n = &f.note;
        let instance = alert_rules::instance_key(&n.instance);
        let d = derniers.get(&(n.rule.clone(), instance.clone()));
        let masquee_par = firing
            .iter()
            .filter(|s| s.note.key != n.key)
            .find(|s| routing.inhibited_by(&n.labels, std::iter::once(&s.note.labels)).is_some())
            .map(|s| {
                let l = labels_text(&s.note.instance);
                if l.is_empty() { s.note.rule.clone() } else { format!("{} {l}", s.note.rule) }
            });
        let acquittee = d.is_some_and(|d| d.acquitte);
        alarmes.push(AlarmeIsa {
            regle: n.rule.clone(),
            description: n.description.clone(),
            severite: n.severity.clone(),
            origine: n.origin.clone(),
            etiquettes: labels_text(&n.instance),
            instance: instance.clone(),
            etat: if acquittee { EtatAlarme::ActiveAcquittee } else { EtatAlarme::ActiveNonAcquittee },
            active: true,
            acquittee,
            non_acquittes: d.map_or(0, |d| d.non_acquittes),
            depuis_ms: if n.since_ms > 0 { n.since_ms } else { d.map_or(0, |d| d.ts_ms) },
            valeur: n.value,
            sommeil: None,
            masquee_par,
        });
        vues.insert((n.rule.clone(), instance));
    }
    for ((regle, instance), d) in derniers {
        if d.acquitte || vues.contains(&(regle.clone(), instance.clone())) {
            continue;
        }
        alarmes.push(AlarmeIsa {
            regle: regle.clone(),
            description: d.description.clone(),
            severite: d.severite.clone(),
            origine: d.origine.clone(),
            etiquettes: lisible(instance),
            instance: instance.clone(),
            etat: EtatAlarme::RevenueNonAcquittee,
            active: false,
            acquittee: false,
            non_acquittes: d.non_acquittes,
            depuis_ms: d.ts_ms,
            valeur: d.valeur,
            sommeil: None,
            masquee_par: None,
        });
    }
    let mut resume = ResumeIsa {
        silences_actifs: silences.iter().filter(|s| s.active(now)).count(),
        ..ResumeIsa::default()
    };
    for a in &mut alarmes {
        let labels = alert_labels(&a.regle, &a.severite, &a.origine, &alert_rules::key_labels(&a.instance));
        if let Some(s) = silences.iter().find(|s| s.active(now) && s.matches(&labels)) {
            a.etat = EtatAlarme::EnSommeil;
            a.sommeil = Some(Sommeil {
                silence:  s.silence.id,
                jusqu_ms: s.silence.ends_ms,
                motif:    s.silence.comment.clone(),
            });
        }
        match a.etat {
            EtatAlarme::ActiveNonAcquittee => resume.active_non_acquittee += 1,
            EtatAlarme::ActiveAcquittee => resume.active_acquittee += 1,
            EtatAlarme::RevenueNonAcquittee => resume.revenue_non_acquittee += 1,
            EtatAlarme::EnSommeil => resume.en_sommeil += 1,
            EtatAlarme::Normale => {}
        }
        if a.masquee_par.is_some() {
            resume.masquees += 1;
        }
        if matches!(a.etat, EtatAlarme::ActiveNonAcquittee | EtatAlarme::RevenueNonAcquittee) {
            resume.a_traiter += 1;
            if a.severite == "critical" {
                resume.critiques_a_traiter += 1;
            }
        }
    }
    alarmes.sort_by(|a, b| rang(a).cmp(&rang(b)).then_with(|| a.regle.cmp(&b.regle)).then_with(|| a.instance.cmp(&b.instance)));
    EtatIsa { ts_ms: now, resume, alarmes }
}

/// Indicateurs de la norme sur une période ; `jours_locaux` : les dates de la période,
/// de la plus ancienne à aujourd'hui (remplies de zéros quand il n'y a rien).
pub(super) fn indicateurs(
    jours: i64,
    jours_locaux: &[String],
    decl: &[Declenchement],
    firing: &[Firing],
    now: i64,
) -> Indicateurs {
    let critiques = decl.iter().filter(|d| d.severite == "critical").count();
    let mut par_jour: BTreeMap<String, JourIsa> = jours_locaux
        .iter()
        .map(|j| (j.clone(), JourIsa { jour: j.clone(), ..JourIsa::default() }))
        .collect();
    for d in decl {
        let j = par_jour.entry(d.jour.clone()).or_insert_with(|| JourIsa { jour: d.jour.clone(), ..JourIsa::default() });
        j.total += 1;
        if d.severite == "critical" { j.critiques += 1 } else { j.avertissements += 1 }
    }

    // Avalanches : périodes fixes de 10 minutes.
    let mut tranches: BTreeMap<i64, usize> = BTreeMap::new();
    for d in decl {
        *tranches.entry(d.ts_s.div_euclid(FENETRE_AVALANCHE_S)).or_default() += 1;
    }
    let pointe_10min = tranches
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
        .map(|(t, n)| Pointe { debut_ms: t * FENETRE_AVALANCHE_S * 1000, nombre: *n });
    let periodes_avalanche = tranches.values().filter(|n| **n > SEUIL_AVALANCHE).count();

    // Par instance : fréquence et rafales.
    let mut par_instance: BTreeMap<(String, String), Vec<&Declenchement>> = BTreeMap::new();
    for d in decl {
        par_instance.entry((d.regle.clone(), d.instance.clone())).or_default().push(d);
    }
    let mut battantes = Vec::new();
    let mut frequentes = Vec::new();
    for ((regle, instance), v) in &par_instance {
        let mut rafales = 0;
        let mut i = 0;
        while i + RAFALE_BATTANTE - 1 < v.len() {
            if v[i + RAFALE_BATTANTE - 1].ts_s - v[i].ts_s <= FENETRE_BATTANTE_S {
                rafales += 1;
                // Rafale suivante après la fin de celle-ci.
                let fin = v[i].ts_s + FENETRE_BATTANTE_S;
                while i < v.len() && v[i].ts_s <= fin {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        let dernier = v[v.len() - 1];
        if rafales > 0 {
            battantes.push(Battante {
                regle: regle.clone(),
                description: dernier.description.clone(),
                etiquettes: lisible(instance),
                rafales,
                declenchements: v.len(),
            });
        }
        frequentes.push(Frequente {
            regle: regle.clone(),
            description: dernier.description.clone(),
            etiquettes: lisible(instance),
            severite: dernier.severite.clone(),
            nombre: v.len(),
            part_pct: (v.len() as f64 * 1000.0 / decl.len().max(1) as f64).round() / 10.0,
        });
    }
    battantes.sort_by(|a, b| b.rafales.cmp(&a.rafales).then(b.declenchements.cmp(&a.declenchements)));
    frequentes.sort_by(|a, b| b.nombre.cmp(&a.nombre).then_with(|| a.regle.cmp(&b.regle)));
    frequentes.truncate(10);

    let mut permanentes: Vec<Permanente> = firing
        .iter()
        .filter(|f| f.note.since_ms > 0 && now - f.note.since_ms > SEUIL_PERMANENTE_MS)
        .map(|f| Permanente {
            regle: f.note.rule.clone(),
            description: f.note.description.clone(),
            etiquettes: labels_text(&f.note.instance),
            severite: f.note.severity.clone(),
            depuis_ms: f.note.since_ms,
            heures: ((now - f.note.since_ms) as f64 / 360_000.0).round() / 10.0,
        })
        .collect();
    permanentes.sort_by_key(|p| p.depuis_ms);

    let mut delais: Vec<i64> = decl.iter().filter_map(|d| d.acquitte_s.map(|a| a - d.ts_s)).filter(|x| *x >= 0).collect();
    delais.sort_unstable();
    let delai_median_min = match delais.len() {
        0 => None,
        n if n % 2 == 1 => Some(delais[n / 2] as f64 / 60.0),
        n => Some((delais[n / 2 - 1] + delais[n / 2]) as f64 / 120.0),
    }
    .map(|m| (m * 10.0).round() / 10.0);
    let acquittes = decl.iter().filter(|d| d.acquitte_s.is_some()).count();

    Indicateurs {
        jours,
        total: decl.len(),
        critiques,
        avertissements: decl.len() - critiques,
        moyenne_par_jour: (decl.len() as f64 * 10.0 / jours.max(1) as f64).round() / 10.0,
        par_jour: par_jour.into_values().collect(),
        pointe_10min,
        periodes_avalanche,
        permanentes,
        battantes,
        top10: frequentes,
        acquittement: Acquittement { acquittes, non_acquittes: decl.len() - acquittes, delai_median_min },
        seuils: Seuils {
            permanente_h: SEUIL_PERMANENTE_MS / 3_600_000,
            battante_rafale: RAFALE_BATTANTE,
            battante_fenetre_s: FENETRE_BATTANTE_S,
            avalanche: SEUIL_AVALANCHE,
            avalanche_fenetre_s: FENETRE_AVALANCHE_S,
            cible_par_jour: CIBLE_PAR_JOUR,
        },
    }
}

/// État après un acquittement (`EtatAlarme::apres`), en sommeil si un silence la couvre.
fn etat_apres_acquittement(a: &AlarmeIsa) -> EtatAlarme {
    if a.sommeil.is_some() {
        EtatAlarme::EnSommeil
    } else if a.active {
        EtatAlarme::ActiveAcquittee
    } else {
        EtatAlarme::Normale
    }
}

/// Filtres d'un silence limité à une alarme : sa règle et chaque étiquette de l'instance.
pub(super) fn filtres_alarme(regle: &str, instance: &str) -> Vec<String> {
    let echapper = |v: &str| v.replace('\\', "\\\\").replace('"', "\\\"");
    let mut f = vec![format!("rule=\"{}\"", echapper(regle))];
    for (k, v) in alert_rules::key_labels(instance) {
        f.push(format!("{k}=\"{}\"", echapper(&v)));
    }
    f
}

// =============================================================================
// Événements natifs du socle (`alarme_*`)
// =============================================================================

/// Un événement d'alarme à publier.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FaitAlarme {
    pub type_evenement: TypeEvenement,
    pub regle:          String,
    pub description:    String,
    pub severite:       String,
    /// Clé d'instance (objet JSON des étiquettes).
    pub instance:       String,
    /// État après l'événement.
    pub etat:           EtatAlarme,
    pub valeur:         Option<f64>,
    /// Mise en sommeil : fin (ms Unix) et motif.
    pub sommeil:        Option<(i64, String)>,
    /// Auteur d'une action (page, adresse, navigateur).
    pub par:            Option<String>,
}

impl FaitAlarme {
    fn depuis(a: &AlarmeIsa, type_evenement: TypeEvenement, etat: EtatAlarme, par: &str) -> Self {
        Self {
            type_evenement,
            regle: a.regle.clone(),
            description: a.description.clone(),
            severite: a.severite.clone(),
            instance: a.instance.clone(),
            etat,
            valeur: Some(a.valeur),
            sommeil: None,
            par: Some(par.to_string()).filter(|p| !p.is_empty()),
        }
    }
}

fn heure_locale(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|d| d.format("%d/%m %H:%M").to_string())
        .unwrap_or_default()
}

/// Événement du socle (`socle.evenement/1`) pour un fait d'alarme.
pub(crate) fn evenement_alarme(f: &FaitAlarme, ts: i64) -> Evenement {
    let etiquettes = lisible(&f.instance);
    let quoi = if etiquettes.is_empty() { f.description.clone() } else { format!("{} ({etiquettes})", f.description) };
    let mut message = match f.type_evenement {
        TypeEvenement::AlarmeDeclenchee => match f.valeur {
            Some(v) if v.is_finite() => format!("Alarme déclenchée : {quoi}, valeur {v:.2}"),
            _ => format!("Alarme déclenchée : {quoi}"),
        },
        TypeEvenement::AlarmeResolue => format!("Alarme résolue : {quoi}"),
        TypeEvenement::AlarmeAcquittee => format!("Alarme acquittée : {quoi}"),
        TypeEvenement::AlarmeEnSommeil => match &f.sommeil {
            Some((fin, motif)) => format!("Alarme en sommeil jusqu'au {} : {quoi} — motif : {motif}", heure_locale(*fin)),
            None => format!("Alarme en sommeil : {quoi}"),
        },
        TypeEvenement::AlarmeReveil => format!("Alarme réveillée (fin du sommeil) : {quoi}"),
        _ => quoi,
    };
    if f.etat == EtatAlarme::EnSommeil && matches!(f.type_evenement, TypeEvenement::AlarmeDeclenchee | TypeEvenement::AlarmeResolue) {
        message.push_str(" (masquée : en sommeil)");
    }
    if let Some(p) = &f.par {
        message.push_str(&format!(" — {p}"));
    }
    let message: String = message.chars().take(2000).collect();
    Evenement {
        schema: SCHEMA.into(),
        id: identifiant(ts),
        ts,
        source: Service::DalyBmsServer,
        type_evenement: f.type_evenement,
        severite: if f.type_evenement == TypeEvenement::AlarmeDeclenchee {
            Severite::depuis_alerte(&f.severite)
        } else {
            Severite::Info
        },
        appareil: None,
        point: None,
        message,
        trace: None,
        alarme: Some(Alarme {
            regle: f.regle.clone(),
            instance: etiquettes,
            etat: f.etat,
            valeur: f.valeur.filter(|v| v.is_finite()),
            sommeil_jusqu_ts: f.sommeil.as_ref().map(|s| s.0),
            motif: f.sommeil.as_ref().map(|s| s.1.clone()).unwrap_or_default(),
        }),
        changement: None,
        donnees: f.par.as_ref().map(|p| json!({ "par": p })),
    }
}

/// Faits d'alarme des lignes écrites dans le journal (déclenchée, résolue), avec l'état
/// ISA-18.2 qui suit : en sommeil si un silence la couvre ; après une résolution, normale si
/// le dernier déclenchement est acquitté, sinon revenue non acquittée.
pub(super) fn faits_journal(db: &Connection, ops: &[DbOp], silences: &[CompiledSilence], now: i64) -> Vec<FaitAlarme> {
    let mut out = Vec::new();
    for op in ops {
        let DbOp::Event(e) = op else { continue };
        let instance = cle_instance(e.origin, e.bms_address, &e.labels);
        let labels = alert_labels(&e.rule_id, &e.severity, e.origin, &alert_rules::key_labels(&instance));
        let endormie = silences.iter().any(|s| s.active(now) && s.matches(&labels));
        let (type_evenement, etat) = if e.event == "triggered" {
            (TypeEvenement::AlarmeDeclenchee, if endormie { EtatAlarme::EnSommeil } else { EtatAlarme::ActiveNonAcquittee })
        } else {
            let acquitte: bool = db
                .query_row(
                    "SELECT acknowledged FROM alert_events WHERE rule_id = ?1 AND labels = ?2 AND event = 'triggered' \
                     ORDER BY id DESC LIMIT 1",
                    params![e.rule_id, e.labels],
                    |r| r.get::<_, i64>(0),
                )
                .optional()
                .ok()
                .flatten()
                .is_some_and(|a| a != 0);
            let etat = if endormie {
                EtatAlarme::EnSommeil
            } else if acquitte {
                EtatAlarme::Normale
            } else {
                EtatAlarme::RevenueNonAcquittee
            };
            (TypeEvenement::AlarmeResolue, etat)
        };
        out.push(FaitAlarme {
            type_evenement,
            regle: e.rule_id.clone(),
            description: e.description.clone(),
            severite: e.severity.clone(),
            instance,
            etat,
            valeur: Some(e.value),
            sommeil: None,
            par: None,
        });
    }
    out
}

/// Dates locales des `jours` derniers jours, de la plus ancienne à aujourd'hui.
fn jours_locaux(jours: i64) -> Vec<String> {
    let aujourdhui = chrono::Local::now().date_naive();
    (0..jours)
        .rev()
        .filter_map(|i| aujourdhui.checked_sub_days(chrono::Days::new(i as u64)))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .collect()
}

// =============================================================================
// Méthodes du moteur (synchrones : SQLite ; à appeler sous `spawn_blocking`)
// =============================================================================

impl AlertEngine {
    /// État ISA-18.2 de chaque alarme active ou revenue sans acquittement.
    pub fn etat_isa(&self) -> rusqlite::Result<EtatIsa> {
        let now = now_ms();
        let firing = self.firing_alerts();
        let derniers = derniers(&self.db.lock().unwrap())?;
        let silences = self.current_silences(now);
        let routing = self.routing();
        Ok(deriver(&firing, &derniers, &silences, &routing, now))
    }

    /// Indicateurs de la norme sur les `jours` derniers jours (1 à 90).
    pub fn indicateurs_isa(&self, jours: i64) -> rusqlite::Result<Indicateurs> {
        let jours = jours.clamp(1, JOURS_MAX);
        let decl = declenchements(&self.db.lock().unwrap(), jours)?;
        Ok(indicateurs(jours, &jours_locaux(jours), &decl, &self.firing_alerts(), now_ms()))
    }

    /// Acquitte une alarme (tous ses déclenchements non acquittés) et publie l'événement.
    /// Rend le nombre de déclenchements acquittés.
    pub fn acquitter_alarme(&self, regle: &str, instance: &str, par: &str) -> rusqlite::Result<usize> {
        let avant = self.etat_isa()?;
        let n = self.acquitter_si(|r, i| r == regle && i == instance)?;
        if n > 0 {
            let faits: Vec<FaitAlarme> = avant
                .alarmes
                .iter()
                .filter(|a| a.regle == regle && a.instance == instance)
                .map(|a| FaitAlarme::depuis(a, TypeEvenement::AlarmeAcquittee, etat_apres_acquittement(a), par))
                .collect();
            info!(regle, instance = %lisible(instance), acquittes = n, par, "Alarme acquittée");
            self.publier_socle(&faits, now_ms());
        }
        Ok(n)
    }

    /// Acquitte toutes les alarmes revenues à la normale sans acquittement (pas celles qui
    /// sont encore actives). Rend le nombre de déclenchements acquittés.
    pub fn acquitter_revenues(&self, par: &str) -> rusqlite::Result<usize> {
        let avant = self.etat_isa()?;
        let actives: HashSet<(String, String)> = self
            .firing_alerts()
            .into_iter()
            .map(|f| (f.note.rule.clone(), alert_rules::instance_key(&f.note.instance)))
            .collect();
        let n = self.acquitter_si(|r, i| !actives.contains(&(r.to_string(), i.to_string())))?;
        if n > 0 {
            let faits: Vec<FaitAlarme> = avant
                .alarmes
                .iter()
                .filter(|a| !a.active && !a.acquittee)
                .map(|a| FaitAlarme::depuis(a, TypeEvenement::AlarmeAcquittee, etat_apres_acquittement(a), par))
                .collect();
            info!(alarmes = faits.len(), acquittes = n, par, "Alarmes revenues acquittées");
            self.publier_socle(&faits, now_ms());
        }
        Ok(n)
    }

    /// Publie les événements d'alarme sur le sujet natif de daly-bms-server (QoS 1, non
    /// retenus) ; un événement hors contrat n'est pas publié.
    pub(crate) fn publier_socle(&self, faits: &[FaitAlarme], ts: i64) {
        if faits.is_empty() {
            return;
        }
        let Some(m) = self.mqtt.get() else {
            debug!("Socle : {} événement(s) d'alarme non publiés (pont MQTT inactif)", faits.len());
            return;
        };
        for f in faits {
            let e = evenement_alarme(f, ts);
            let problemes = e.valider();
            if !problemes.is_empty() {
                warn!("[Socle] événement {} non publié (contrat) : {problemes:?}", e.id);
                continue;
            }
            let Ok(json) = serde_json::to_string(&e) else { continue };
            if let Err(err) = m.client.try_publish(SUJET, rumqttc::QoS::AtLeastOnce, false, json) {
                warn!("[Socle] événement {} non publié : {err}", e.id);
            }
        }
    }

    /// Après la création d'un silence : publie la mise en sommeil des alarmes qu'il couvre
    /// (actives ou revenues sans acquittement) et retient leur réveil.
    pub fn publier_sommeil(&self, silence: &Silence, par: &str) {
        let Ok(etat) = self.etat_isa() else { return };
        let faits: Vec<FaitAlarme> = etat
            .alarmes
            .iter()
            .filter(|a| a.sommeil.as_ref().is_some_and(|s| s.silence == silence.id))
            .map(|a| FaitAlarme {
                sommeil: Some((silence.ends_ms, silence.comment.clone())),
                ..FaitAlarme::depuis(a, TypeEvenement::AlarmeEnSommeil, EtatAlarme::EnSommeil, par)
            })
            .collect();
        if faits.is_empty() {
            return;
        }
        self.publier_socle(&faits, now_ms());
        self.endormies.lock().unwrap().insert(silence.id, faits);
    }

    /// Lève un silence et publie le réveil des alarmes qu'il endormait.
    pub fn lever_silence(&self, id: i64, par: &str) -> Result<Option<bool>, String> {
        let r = self.expire_silence(id)?;
        if r == Some(true) {
            self.reveiller(id, Some(par));
        }
        Ok(r)
    }

    /// Réveil des alarmes des silences terminés d'eux-mêmes (tâche du routage).
    pub(crate) fn reveils_echus(&self, now: i64) {
        let ids: Vec<i64> = {
            let e = self.endormies.lock().unwrap();
            if e.is_empty() {
                return;
            }
            let actifs: HashSet<i64> = self.current_silences(now).iter().filter(|s| s.active(now)).map(|s| s.silence.id).collect();
            e.keys().filter(|id| !actifs.contains(id)).copied().collect()
        };
        for id in ids {
            self.reveiller(id, None);
        }
    }

    fn reveiller(&self, silence: i64, par: Option<&str>) {
        let Some(faits) = self.endormies.lock().unwrap().remove(&silence) else { return };
        let reveils: Vec<FaitAlarme> = faits
            .into_iter()
            .map(|f| FaitAlarme {
                type_evenement: TypeEvenement::AlarmeReveil,
                etat: EtatAlarme::Normale,
                sommeil: None,
                par: par.map(str::to_string),
                ..f
            })
            .collect();
        self.publier_socle(&reveils, now_ms());
    }

    fn acquitter_si(&self, garder: impl Fn(&str, &str) -> bool) -> rusqlite::Result<usize> {
        let mut db = self.db.lock().unwrap();
        let ids: Vec<i64> = {
            let mut stmt = db.prepare(
                "SELECT id, rule_id, origin, bms_address, labels FROM alert_events \
                 WHERE event = 'triggered' AND acknowledged = 0",
            )?;
            let lignes = stmt.query_map([], |r| {
                let origine: String = r.get(2)?;
                let instance = cle_instance(&origine, r.get::<_, i64>(3)? as u8, &r.get::<_, String>(4)?);
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, instance))
            })?;
            let mut ids = Vec::new();
            for l in lignes {
                let (id, regle, instance) = l?;
                if garder(&regle, &instance) {
                    ids.push(id);
                }
            }
            ids
        };
        let tx = db.transaction()?;
        for id in &ids {
            tx.execute(
                "UPDATE alert_events SET acknowledged = 1, acknowledged_at = datetime('now') WHERE id = ?1",
                params![id],
            )?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    /// Met une alarme en sommeil pour `duree_s` secondes avec un motif (obligatoire) : un
    /// silence du routage limité à sa règle et à son instance. Publie la mise en sommeil.
    pub fn endormir_alarme(&self, regle: &str, instance: &str, duree_s: u64, motif: &str, par: &str) -> Result<Silence, Vec<String>> {
        let motif = motif.trim();
        let mut erreurs = Vec::new();
        if regle.trim().is_empty() {
            erreurs.push("mise en sommeil : règle manquante".to_string());
        }
        if motif.is_empty() {
            erreurs.push("mise en sommeil : motif obligatoire".to_string());
        }
        if !instance.is_empty() && serde_json::from_str::<BTreeMap<String, String>>(instance).is_err() {
            erreurs.push("mise en sommeil : instance illisible".to_string());
        }
        if !erreurs.is_empty() {
            return Err(erreurs);
        }
        let s = self.create_silence(filtres_alarme(regle, instance), duree_s, motif.to_string())?;
        info!(regle, instance = %lisible(instance), silence = s.id, motif, par, "Alarme mise en sommeil");
        self.publier_sommeil(&s, par);
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridges::alert_routing::{self, Labels, NoteKind, RoutingCfg};
    use crate::bridges::alerts::make_note;

    fn firing(rule: &str, sev: &str, bms: &str, since_ms: i64) -> Firing {
        let mut l = Labels::new();
        l.insert("bms_id".into(), bms.into());
        Firing { note: make_note(NoteKind::Fired, rule, rule, sev, ORIGIN_BMS, l, 3.7, since_ms), routable: true }
    }

    fn dernier(id: i64, acquitte: bool, non_acquittes: i64) -> Dernier {
        Dernier {
            id,
            description: "d".into(),
            severite: "warning".into(),
            origine: "promql".into(),
            valeur: 1.0,
            ts_ms: id * 1000,
            acquitte,
            non_acquittes,
        }
    }

    #[test]
    fn etats_du_cycle() {
        let now = 10_000_000;
        let f = vec![firing("cell_ovp", "critical", "0x01", now - 5000), firing("soc_low", "warning", "0x02", now - 9000)];
        let i1 = alert_rules::instance_key(&f[0].note.instance);
        let i2 = alert_rules::instance_key(&f[1].note.instance);
        let revenue = r#"{"source":"venus"}"#.to_string();
        let mut d = HashMap::new();
        d.insert(("cell_ovp".to_string(), i1.clone()), dernier(10, false, 2));
        d.insert(("soc_low".to_string(), i2.clone()), dernier(11, true, 0));
        d.insert(("source_stale".to_string(), revenue.clone()), dernier(12, false, 1));
        d.insert(("source_stale".to_string(), r#"{"source":"ok"}"#.to_string()), dernier(13, true, 0));
        let routing = CompiledRouting::compile(&RoutingCfg::default()).unwrap();

        let e = deriver(&f, &d, &[], &routing, now);
        let etats: Vec<_> = e.alarmes.iter().map(|a| (a.regle.as_str(), a.etat)).collect();
        assert_eq!(
            etats,
            [
                ("cell_ovp", EtatAlarme::ActiveNonAcquittee),
                ("source_stale", EtatAlarme::RevenueNonAcquittee),
                ("soc_low", EtatAlarme::ActiveAcquittee),
            ]
        );
        assert_eq!((e.resume.a_traiter, e.resume.critiques_a_traiter), (2, 1));
        assert_eq!(e.alarmes[0].etiquettes, "bms_id=0x01");
        assert_eq!(e.alarmes[0].non_acquittes, 2);

        // Mise en sommeil de cell_ovp : silence sur sa règle et son instance seulement.
        let filtres = filtres_alarme("cell_ovp", &i1);
        assert_eq!(filtres, ["rule=\"cell_ovp\"", "bms_id=\"0x01\""]);
        let s = CompiledSilence::new(Silence {
            id: 7,
            matchers: filtres,
            created_ms: now - 1,
            starts_ms: now - 1,
            ends_ms: now + 3_600_000,
            comment: "remplacement de la cellule".into(),
        })
        .unwrap();
        let e = deriver(&f, &d, &[s], &routing, now);
        let a = e.alarmes.iter().find(|a| a.regle == "cell_ovp").unwrap();
        assert_eq!(a.etat, EtatAlarme::EnSommeil);
        assert_eq!(a.sommeil.as_ref().map(|s| (s.silence, s.motif.as_str())), Some((7, "remplacement de la cellule")));
        assert_eq!((e.resume.en_sommeil, e.resume.a_traiter, e.resume.silences_actifs), (1, 1, 1));
        assert_eq!(e.alarmes.iter().find(|a| a.regle == "soc_low").unwrap().etat, EtatAlarme::ActiveAcquittee);
    }

    #[test]
    fn filtres_echappes() {
        assert_eq!(
            filtres_alarme("r", r#"{"a":"x\"y"}"#),
            ["rule=\"r\"", "a=\"x\\\"y\""]
        );
        assert!(alert_routing::validate_silence_matchers(&filtres_alarme("r", r#"{"a":"x\"y"}"#)).is_ok());
        assert_eq!(filtres_alarme("r", ""), ["rule=\"r\""]);
    }

    fn decl(regle: &str, ts_s: i64, sev: &str, acq: Option<i64>, jour: &str) -> Declenchement {
        Declenchement {
            regle: regle.into(),
            instance: "{}".into(),
            description: regle.into(),
            severite: sev.into(),
            ts_s,
            acquitte_s: acq,
            jour: jour.into(),
        }
    }

    #[test]
    fn indicateurs_de_la_norme() {
        let jours = vec!["2026-12-22".to_string(), "2026-12-23".to_string(), "2026-12-24".to_string()];
        let base = 1_798_000_200; // début d'une période de 10 min
        let mut d = vec![
            decl("bat", base, "warning", Some(base + 120), "2026-12-23"),
            decl("bat", base + 20, "warning", None, "2026-12-23"),
            decl("bat", base + 50, "warning", Some(base + 650), "2026-12-23"),
            decl("bat", base + 300, "warning", None, "2026-12-23"),
            decl("crit", base + 4000, "critical", Some(base + 4060), "2026-12-24"),
        ];
        // Avalanche : 11 déclenchements dans une même période de 10 minutes.
        for k in 0..11 {
            d.push(decl("flot", base + 7200 + k * 30, "warning", None, "2026-12-24"));
        }
        d.sort_by_key(|x| x.ts_s);
        let now = base * 1000 + 30 * 3_600_000;
        let f = vec![firing("soc_low", "warning", "0x02", now - 25 * 3_600_000), firing("cell_ovp", "critical", "0x01", now - 60_000)];
        let r = indicateurs(3, &jours, &d, &f, now);
        assert_eq!((r.total, r.critiques, r.avertissements), (16, 1, 15));
        assert_eq!(r.par_jour.iter().map(|j| j.total).collect::<Vec<_>>(), [0, 4, 12]);
        assert_eq!(r.periodes_avalanche, 1);
        assert_eq!(r.pointe_10min.as_ref().map(|p| p.nombre), Some(11));
        // « bat » : 3 en 50 s → 1 rafale ; « flot » : 11 en 300 s → rafales de 3 en 60 s.
        let bat = r.battantes.iter().find(|b| b.regle == "bat").unwrap();
        assert_eq!((bat.rafales, bat.declenchements), (1, 4));
        assert!(r.battantes.iter().any(|b| b.regle == "flot" && b.rafales >= 3));
        assert_eq!(r.top10[0].regle, "flot");
        assert_eq!(r.top10[0].part_pct, 68.8);
        assert_eq!(r.permanentes.len(), 1);
        assert_eq!(r.permanentes[0].regle, "soc_low");
        assert_eq!(r.acquittement.acquittes, 3);
        // Délais 120, 600, 60 s → médiane 120 s = 2 min.
        assert_eq!(r.acquittement.delai_median_min, Some(2.0));
        assert_eq!(r.moyenne_par_jour, 5.3);
    }
}
