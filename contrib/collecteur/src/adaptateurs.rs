//! Conversion des sujets MQTT existants en événements du socle (contrats § 5.1) et
//! rattachement des relectures Toshiba aux commandes (§ 6). Aucune entrée-sortie ici.
//!
//! Sujets lus, sans rien changer à leurs producteurs :
//! - `santuario/toshiba_rules/config` (retenu) : chaque différence avec la configuration
//!   précédente devient un `changement` par unité, avec son diff ;
//! - `santuario/toshiba_rules/status` : une `note` d'energy-manager à chaque changement d'état
//!   de la règle d'une unité (mode, action, suspension, délestage, texte), et une `decision`
//!   par entrée nouvelle de son journal (`events` : corrections, arrêts, régulation) ;
//! - `santuario/toshiba/<unité>/command` : `commande` ; `…/state` : `relecture` de la commande
//!   en attente, avec `donnees.conforme` ; `…/availability` : `disponibilite` ;
//! - `santuario/home-rules/decision/<appareil>` : `decision` de home-rules à chaque changement
//!   de valeur, de raison ou d'état ;
//! - `santuario/socle/evenements/<service>` : événements natifs, validés puis enregistrés.
//!
//! Un événement natif qui décrit la même commande ou le même changement qu'un message vu sur
//! MQTT (même appareil, même charge, à moins de 3 s d'écart) le remplace : il porte l'émetteur,
//! la trace et l'origine que le message MQTT n'a pas. Sans événement natif, la commande ou le
//! changement est enregistré avec « émetteur non signalé ».

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{json, Map, Value};
use socle::evenement::{
    Auteur, Changement, DomaineChangement, Etape, EtatRegle, Evenement, RefTrace, Severite, TypeEvenement, DIFF_MAX,
    SCHEMA,
};
use socle::trace::DELAI_RELECTURE_MS;
use socle::{ident, Service};

/// Écart maximal entre un événement natif et le message MQTT qu'il décrit (ms).
pub const DELAI_APPARIEMENT_MS: i64 = 3_000;
/// Durée de conservation d'un événement natif en attente de son message MQTT (ms).
const GARDE_NATIFS_MS: i64 = 10_000;

/// Champs d'une commande Toshiba relus dans l'état publié par le firmware.
const CHAMPS_COMMANDE: [(&str, &str); 7] = [
    ("power", "power"),
    ("mode", "mode"),
    ("target_temp", "target_temp"),
    ("fan", "fan"),
    ("swing", "swing"),
    ("preset", "preset"),
    ("power_level", "pwr_level"),
];

const CLE_REGLES: &str = "toshiba:regles";
const CLE_JOURNAL_EM: &str = "em:journal";

#[derive(Debug, Clone)]
struct Releve {
    ts: i64,
    etat: Value,
    conforme: bool,
}

/// Commande vue sur MQTT, suivie jusqu'à sa relecture.
#[derive(Debug, Clone)]
struct CommandeSuivie {
    recu_ts: i64,
    noeud: String,
    charge: Value,
    /// Champs commandés, nommés comme dans l'état relu.
    voulu: Map<String, Value>,
    /// Connue dès l'appariement avec un événement natif ou la commande déduite.
    trace: Option<String>,
    point: Option<String>,
    releve: Option<Releve>,
}

pub struct Adaptateur {
    n: u64,
    /// Mémoire de déduplication, persistée par le stockage (clé → empreinte).
    memoire: BTreeMap<String, String>,
    a_ecrire: BTreeMap<String, String>,
    commandes: Vec<CommandeSuivie>,
    /// Commandes natives récentes (déjà enregistrées), en attente de leur message MQTT.
    natifs: VecDeque<Evenement>,
    /// Changements natifs retenus, en attente du diff de la configuration.
    natifs_changements: Vec<Evenement>,
    /// Changements déduits de la configuration, en attente d'un événement natif.
    changements: Vec<Evenement>,
    /// Décisions natives d'energy-manager récentes (appareil, texte, ts) : l'entrée de son
    /// journal qui dit la même chose n'est pas enregistrée une seconde fois.
    decisions_natives: VecDeque<(String, String, i64)>,
    /// Faux jusqu'à la première configuration reçue après une (re)connexion.
    config_vue: bool,
}

impl Adaptateur {
    pub fn new(memoire: BTreeMap<String, String>) -> Self {
        Self {
            n: 0,
            memoire,
            a_ecrire: BTreeMap::new(),
            commandes: Vec::new(),
            natifs: VecDeque::new(),
            natifs_changements: Vec::new(),
            changements: Vec::new(),
            decisions_natives: VecDeque::new(),
            config_vue: false,
        }
    }

    /// Connexion (ou reconnexion) au broker : la configuration retenue va être redonnée.
    pub fn connecte(&mut self) {
        self.config_vue = false;
    }

    /// Entrées de mémoire modifiées depuis le dernier appel.
    pub fn a_ecrire(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.a_ecrire).into_iter().collect()
    }

    pub fn recevoir(&mut self, sujet: &str, charge: &[u8], ts: i64) -> Vec<Evenement> {
        let mut sortie = Vec::new();
        if let Some(service) = sujet.strip_prefix("santuario/socle/evenements/") {
            self.natif(service, charge, &mut sortie);
        } else if sujet == "santuario/toshiba_rules/config" {
            self.config_regles(charge, ts, &mut sortie);
        } else if sujet == "santuario/toshiba_rules/status" {
            self.statut_regles(charge, ts, &mut sortie);
        } else if let Some(appareil) = sujet.strip_prefix("santuario/home-rules/decision/") {
            self.decision_home_rules(appareil, charge, ts, &mut sortie);
        } else if let Some((noeud, feuille)) = sujet.strip_prefix("santuario/toshiba/").and_then(|r| r.split_once('/')) {
            if ident::objet_valide(&format!("toshiba:{noeud}")) {
                match feuille {
                    "command" => self.commande_mqtt(noeud, charge, ts),
                    "state" => self.etat(noeud, charge, ts),
                    "availability" => self.disponibilite(noeud, charge, ts, &mut sortie),
                    _ => {}
                }
            }
        }
        sortie.extend(self.echeances(ts));
        sortie
    }

    /// À appeler chaque seconde : commandes et changements sans événement natif, relectures.
    pub fn echeances(&mut self, ts: i64) -> Vec<Evenement> {
        let mut sortie = Vec::new();

        // 1) Commande sans événement natif après le délai d'appariement : commande déduite.
        let orphelines: Vec<usize> = (0..self.commandes.len())
            .filter(|&i| self.commandes[i].trace.is_none() && ts - self.commandes[i].recu_ts >= DELAI_APPARIEMENT_MS)
            .collect();
        for i in orphelines {
            let c = self.commandes[i].clone();
            let trace = self.nouvelle_trace(c.recu_ts);
            let point = point_unique(&c.noeud, &c.voulu);
            let mut e = self.evenement(
                c.recu_ts,
                Service::Collecteur,
                TypeEvenement::Commande,
                Severite::Info,
                Some(format!("toshiba:{}", c.noeud)),
                format!("Commande {} (émetteur non signalé)", compact(&c.charge)),
            );
            e.point = point.clone();
            e.trace = Some(RefTrace { id: trace.clone(), etape: Etape::Commande });
            e.donnees = Some(json!({ "charge": c.charge, "emetteur": "non signalé" }));
            sortie.push(e);
            self.commandes[i].trace = Some(trace);
            self.commandes[i].point = point;
        }

        // 2) Relectures : conforme dès qu'elle l'est, non conforme ou absente au délai.
        let mut restantes = Vec::new();
        for c in std::mem::take(&mut self.commandes) {
            let Some(trace) = c.trace.clone() else {
                restantes.push(c);
                continue;
            };
            match &c.releve {
                Some(r) if r.conforme => sortie.push(self.relecture(&c, &trace, r)),
                Some(r) if ts - c.recu_ts >= DELAI_RELECTURE_MS => sortie.push(self.relecture(&c, &trace, r)),
                None if ts - c.recu_ts >= DELAI_RELECTURE_MS => {} // relecture absente : vue par la trace
                _ => restantes.push(c),
            }
        }
        self.commandes = restantes;

        // 3) Changements déduits sans événement natif, et changements natifs sans diff.
        let (prets, attente): (Vec<Evenement>, Vec<Evenement>) =
            std::mem::take(&mut self.changements).into_iter().partition(|e| ts - e.ts >= DELAI_APPARIEMENT_MS);
        self.changements = attente;
        sortie.extend(prets);
        let (prets, attente): (Vec<Evenement>, Vec<Evenement>) =
            std::mem::take(&mut self.natifs_changements).into_iter().partition(|e| ts - e.ts >= DELAI_APPARIEMENT_MS);
        self.natifs_changements = attente;
        sortie.extend(prets);

        // 4) Natifs dont le message MQTT n'est jamais venu.
        while self.natifs.front().is_some_and(|e| ts - e.ts > GARDE_NATIFS_MS) {
            self.natifs.pop_front();
        }
        while self.decisions_natives.front().is_some_and(|(_, _, t)| ts - t > 6 * GARDE_NATIFS_MS) {
            self.decisions_natives.pop_front();
        }
        sortie
    }

    fn relecture(&mut self, c: &CommandeSuivie, trace: &str, r: &Releve) -> Evenement {
        let relu: Map<String, Value> =
            c.voulu.keys().map(|k| (k.clone(), r.etat.get(k).cloned().unwrap_or(Value::Null))).collect();
        let delai = r.ts - c.recu_ts;
        let message = if r.conforme {
            format!("Relue conforme en {} : {}", duree(delai), compact(&Value::Object(relu.clone())))
        } else {
            format!(
                "Relue non conforme : voulu {}, relu {}",
                compact(&Value::Object(c.voulu.clone())),
                compact(&Value::Object(relu.clone()))
            )
        };
        let mut e = self.evenement(
            r.ts,
            Service::Collecteur,
            TypeEvenement::Relecture,
            if r.conforme { Severite::Info } else { Severite::Avertissement },
            Some(format!("toshiba:{}", c.noeud)),
            message,
        );
        e.point = c.point.clone();
        e.trace = Some(RefTrace { id: trace.to_string(), etape: Etape::Relecture });
        e.donnees = Some(json!({ "conforme": r.conforme, "voulu": c.voulu, "relu": relu, "delai_ms": delai }));
        e
    }

    // ── Événements natifs ───────────────────────────────────────────────────────────────

    fn natif(&mut self, service: &str, charge: &[u8], sortie: &mut Vec<Evenement>) {
        let mut e: Evenement = match serde_json::from_slice(charge) {
            Ok(e) => e,
            Err(err) => {
                tracing::warn!("événement natif illisible ({service}) : {err}");
                return;
            }
        };
        let problemes = e.valider();
        if !problemes.is_empty() {
            tracing::warn!("événement natif refusé ({service}, {}) : {problemes:?}", e.id);
            return;
        }
        match e.type_evenement {
            TypeEvenement::Commande => {
                if e.trace.is_none() {
                    e.trace = Some(RefTrace { id: self.nouvelle_trace(e.ts), etape: Etape::Commande });
                }
                let charge = e.donnees.as_ref().and_then(|d| d.get("charge")).cloned();
                let vue = self.commandes.iter_mut().find(|c| {
                    c.trace.is_none()
                        && e.appareil.as_deref() == Some(format!("toshiba:{}", c.noeud).as_str())
                        && charge.as_ref() == Some(&c.charge)
                        && (c.recu_ts - e.ts).abs() <= DELAI_APPARIEMENT_MS
                });
                match vue {
                    Some(c) => {
                        c.trace = e.trace.as_ref().map(|t| t.id.clone());
                        c.point = e.point.clone();
                    }
                    None => self.natifs.push_back(e.clone()),
                }
            }
            TypeEvenement::Decision if e.source == Service::EnergyManager => {
                if let Some(a) = &e.appareil {
                    self.decisions_natives.push_back((a.clone(), e.message.clone(), e.ts));
                }
            }
            TypeEvenement::Changement => {
                let cible = cible_de(&e);
                match self.changements.iter().position(|d| cible_de(d) == cible && (d.ts - e.ts).abs() <= DELAI_APPARIEMENT_MS) {
                    Some(i) => {
                        let deduit = self.changements.remove(i);
                        sortie.push(fusionner(e, deduit));
                    }
                    None => self.natifs_changements.push(e),
                }
                return;
            }
            _ => {}
        }
        sortie.push(e);
    }

    /// Retire et rend l'événement natif apparié, s'il est arrivé avant son message MQTT.
    fn prendre_natif(&mut self, f: impl Fn(&Evenement) -> bool) -> Option<Evenement> {
        let i = self.natifs.iter().position(f)?;
        self.natifs.remove(i)
    }

    // ── Commandes et relectures Toshiba ─────────────────────────────────────────────────

    fn commande_mqtt(&mut self, noeud: &str, charge: &[u8], ts: i64) {
        let Ok(v) = serde_json::from_slice::<Value>(charge) else { return };
        let Some(obj) = v.as_object() else { return };
        let voulu: Map<String, Value> = CHAMPS_COMMANDE
            .iter()
            .filter_map(|(cmd, etat)| obj.get(*cmd).map(|x| (etat.to_string(), x.clone())))
            .collect();
        if voulu.is_empty() {
            return;
        }
        // Une commande plus récente remplace les champs qu'elle reprend.
        for c in self.commandes.iter_mut().filter(|c| c.noeud == noeud) {
            if !c.releve.as_ref().is_some_and(|r| r.conforme) {
                c.voulu.retain(|k, _| !voulu.contains_key(k));
            }
        }
        self.commandes.retain(|c| !c.voulu.is_empty() || c.releve.as_ref().is_some_and(|r| r.conforme));

        let appareil = format!("toshiba:{noeud}");
        let natif = self.prendre_natif(|e| {
            e.type_evenement == TypeEvenement::Commande
                && e.appareil.as_deref() == Some(appareil.as_str())
                && e.donnees.as_ref().and_then(|d| d.get("charge")) == Some(&v)
                && (ts - e.ts).abs() <= DELAI_APPARIEMENT_MS
        });
        self.commandes.push(CommandeSuivie {
            recu_ts: ts,
            noeud: noeud.to_string(),
            charge: v,
            voulu,
            trace: natif.as_ref().and_then(|e| e.trace.as_ref().map(|t| t.id.clone())),
            point: natif.and_then(|e| e.point),
            releve: None,
        });
    }

    fn etat(&mut self, noeud: &str, charge: &[u8], ts: i64) {
        let Ok(etat) = serde_json::from_slice::<Value>(charge) else { return };
        for c in self.commandes.iter_mut().filter(|c| c.noeud == noeud && ts >= c.recu_ts) {
            if c.releve.as_ref().is_some_and(|r| r.conforme) {
                continue;
            }
            let conforme = c.voulu.iter().all(|(k, v)| egal(etat.get(k), v));
            c.releve = Some(Releve { ts, etat: etat.clone(), conforme });
        }
    }

    fn disponibilite(&mut self, noeud: &str, charge: &[u8], ts: i64, sortie: &mut Vec<Evenement>) {
        let disponible = match std::str::from_utf8(charge).map(str::trim) {
            Ok("online") => true,
            Ok("offline") => false,
            _ => return,
        };
        let cle = format!("dispo:toshiba:{noeud}");
        if !self.memoriser(&cle, if disponible { "1" } else { "0" }) {
            return;
        }
        let mut e = self.evenement(
            ts,
            Service::ToshibaSuzumiRs,
            TypeEvenement::Disponibilite,
            if disponible { Severite::Info } else { Severite::Avertissement },
            Some(format!("toshiba:{noeud}")),
            format!("{noeud} {}", if disponible { "en ligne" } else { "hors ligne" }),
        );
        e.donnees = Some(json!({ "disponible": disponible }));
        sortie.push(e);
    }

    // ── Règles Toshiba ──────────────────────────────────────────────────────────────────

    fn config_regles(&mut self, charge: &[u8], ts: i64, sortie: &mut Vec<Evenement>) {
        let Ok(apres) = serde_json::from_slice::<Value>(charge) else {
            tracing::warn!("configuration des règles Toshiba illisible");
            return;
        };
        let reconnexion = !self.config_vue;
        self.config_vue = true;
        let avant = self.memoire.get(CLE_REGLES).and_then(|t| serde_json::from_str::<Value>(t).ok());
        self.memoriser(CLE_REGLES, &apres.to_string());
        let Some(avant) = avant else { return }; // première configuration : référence
        if avant == apres {
            return;
        }
        for d in diff_regles(&avant, &apres) {
            let resume = if reconnexion { format!("{} (constaté à la connexion du collecteur)", d.resume) } else { d.resume };
            let inactif = d.etat_apres == Some(EtatRegle::Inactif);
            let mut e = self.evenement(
                ts,
                Service::Collecteur,
                TypeEvenement::Changement,
                if inactif { Severite::Avertissement } else { Severite::Info },
                Some(d.cible.clone()),
                resume.clone(),
            );
            let mut diff = d.lignes.join("\n");
            tronquer(&mut diff, DIFF_MAX);
            e.changement = Some(Changement {
                domaine: DomaineChangement::Configuration,
                cible: d.cible,
                auteur: Auteur::Service,
                par: Some("non signalé : configuration retenue modifiée sans événement natif".into()),
                version_avant: Some(d.version_avant),
                version_apres: d.version_apres,
                resume,
                etat_apres: d.etat_apres,
                diff: Some(diff),
                retour: Some("Page Toshiba : rétablir les valeurs « avant » du diff".into()),
            });
            let cible = cible_de(&e);
            match self.natifs_changements.iter().position(|n| cible_de(n) == cible && (ts - n.ts).abs() <= DELAI_APPARIEMENT_MS) {
                Some(i) => {
                    let natif = self.natifs_changements.remove(i);
                    sortie.push(fusionner(natif, e));
                }
                None => self.changements.push(e),
            }
        }
    }

    fn statut_regles(&mut self, charge: &[u8], ts: i64, sortie: &mut Vec<Evenement>) {
        let Ok(v) = serde_json::from_slice::<Value>(charge) else { return };
        let commun: Map<String, Value> = ["power_w", "avg15_w", "budget_w", "data_ok", "season", "settle_left_s"]
            .iter()
            .filter_map(|k| v.get(*k).map(|x| (k.to_string(), x.clone())))
            .collect();
        if let Some(unites) = v.get("units").and_then(Value::as_object) {
            for (noeud, u) in unites {
                let appareil = format!("toshiba:{noeud}");
                if !ident::objet_valide(&appareil) {
                    continue;
                }
                let texte = u.get("text").and_then(Value::as_str).unwrap_or("");
                let empreinte = json!([u.get("mode"), u.get("action"), u.get("until"), u.get("suspended"), u.get("shed"), sans_chiffres(texte)]);
                if !self.memoriser(&format!("em:{noeud}"), &empreinte.to_string()) {
                    continue;
                }
                let mut donnees = commun.clone();
                if let Some(o) = u.as_object() {
                    donnees.extend(o.clone());
                }
                let message = if texte.is_empty() { "État de la règle : (sans texte)".to_string() } else { format!("État de la règle : {texte}") };
                let mut e = self.evenement(ts, Service::EnergyManager, TypeEvenement::Note, Severite::Info, Some(appareil), message);
                e.donnees = Some(Value::Object(donnees));
                sortie.push(e);
            }
        }
        // Journal d'energy-manager (le plus récent en tête) : entrées postérieures à la dernière vue.
        if let Some(journal) = v.get("events").and_then(Value::as_array) {
            let dernier: i64 = self.memoire.get(CLE_JOURNAL_EM).and_then(|s| s.parse().ok()).unwrap_or(0);
            let mut plus_recent = dernier;
            for j in journal.iter().rev() {
                let (Some(t), Some(noeud), Some(texte)) =
                    (j.get("ts").and_then(Value::as_str), j.get("node").and_then(Value::as_str), j.get("text").and_then(Value::as_str))
                else {
                    continue;
                };
                let Ok(t) = chrono::DateTime::parse_from_rfc3339(t) else { continue };
                let t = t.timestamp_millis();
                let appareil = format!("toshiba:{noeud}");
                if t <= dernier || texte.trim().is_empty() || !ident::objet_valide(&appareil) {
                    continue;
                }
                plus_recent = plus_recent.max(t);
                if self.decisions_natives.iter().any(|(a, m, tn)| *a == appareil && m == texte && (tn - t).abs() <= 5_000) {
                    continue; // déjà enregistrée, avec sa trace
                }
                let mut e = self.evenement(t, Service::EnergyManager, TypeEvenement::Decision, Severite::Info, Some(appareil), texte.to_string());
                e.donnees = Some(json!({ "journal": "energy-manager" }));
                sortie.push(e);
            }
            if plus_recent > dernier {
                self.memoriser(CLE_JOURNAL_EM, &plus_recent.to_string());
            }
        }
    }

    // ── home-rules ──────────────────────────────────────────────────────────────────────

    fn decision_home_rules(&mut self, sujet: &str, charge: &[u8], ts: i64, sortie: &mut Vec<Evenement>) {
        let Ok(v) = serde_json::from_slice::<Value>(charge) else { return };
        let appareil = v.get("appareil").and_then(Value::as_str).unwrap_or(sujet).to_string();
        if !ident::objet_valide(&appareil) {
            return;
        }
        let automatisme = v.get("automatisme").and_then(Value::as_str).unwrap_or("?");
        let trace = v.get("trace_id").and_then(Value::as_str).filter(|t| ident::trace_valide(t)).map(str::to_string);
        let empreinte = json!([v.get("etat"), v.get("raison"), v.get("valeur"), trace]);
        if !self.memoriser(&format!("hr:{appareil}:{automatisme}"), &empreinte.to_string()) {
            return;
        }
        let etat = v.get("etat").and_then(Value::as_str).unwrap_or("?");
        let raison = v.get("raison").and_then(Value::as_str).unwrap_or("");
        let valeur = v.get("valeur").map(compact).unwrap_or_default();
        let t = v.get("ts").and_then(Value::as_i64).filter(|t| *t > 0).unwrap_or(ts);
        let mut e = self.evenement(
            t,
            Service::HomeRules,
            TypeEvenement::Decision,
            Severite::Info,
            Some(appareil),
            format!("{automatisme} ({etat}) : {raison} → {valeur}"),
        );
        // Premier maillon de la trace : energy-manager reprend ce `trace_id` dans sa commande.
        e.trace = trace.map(|id| RefTrace { id, etape: Etape::Decision });
        e.donnees = Some(if v.is_object() { v } else { json!({ "valeur": v }) });
        sortie.push(e);
    }

    // ── Outils ──────────────────────────────────────────────────────────────────────────

    /// Mémorise `valeur` sous `cle` ; vrai si elle a changé.
    fn memoriser(&mut self, cle: &str, valeur: &str) -> bool {
        if self.memoire.get(cle).map(String::as_str) == Some(valeur) {
            return false;
        }
        self.memoire.insert(cle.to_string(), valeur.to_string());
        self.a_ecrire.insert(cle.to_string(), valeur.to_string());
        true
    }

    fn nouvel_id(&mut self, ts: i64) -> String {
        self.n += 1;
        format!("col-{ts}-{}", self.n)
    }

    fn nouvelle_trace(&mut self, ts: i64) -> String {
        self.n += 1;
        format!("collecteur-{ts}-{}", self.n)
    }

    fn evenement(
        &mut self,
        ts: i64,
        source: Service,
        type_evenement: TypeEvenement,
        severite: Severite,
        appareil: Option<String>,
        mut message: String,
    ) -> Evenement {
        tronquer_car(&mut message, 2000);
        Evenement {
            schema: SCHEMA.into(),
            id: self.nouvel_id(ts),
            ts,
            source,
            type_evenement,
            severite,
            appareil,
            point: None,
            message,
            trace: None,
            alarme: None,
            changement: None,
            donnees: None,
        }
    }
}

/// Changement natif complété par le changement déduit : l'émetteur donne l'auteur et
/// l'origine, le collecteur le diff, les versions et l'état de la règle après.
fn fusionner(mut natif: Evenement, deduit: Evenement) -> Evenement {
    let par = natif.changement.as_ref().and_then(|c| c.par.clone());
    if let (Some(n), Some(d)) = (natif.changement.as_mut(), deduit.changement) {
        n.resume = d.resume;
        n.diff = n.diff.take().or(d.diff);
        n.version_avant = n.version_avant.take().or(d.version_avant);
        n.version_apres = d.version_apres;
        n.etat_apres = n.etat_apres.or(d.etat_apres);
        n.retour = n.retour.take().or(d.retour);
    }
    natif.message = match par {
        Some(p) => format!("{} — {p}", deduit.message),
        None => deduit.message,
    };
    tronquer_car(&mut natif.message, 2000);
    natif.severite = natif.severite.max(deduit.severite);
    if natif.appareil.is_none() {
        natif.appareil = deduit.appareil;
    }
    natif
}

fn cible_de(e: &Evenement) -> String {
    e.changement.as_ref().map(|c| c.cible.clone()).unwrap_or_default()
}

fn point_unique(noeud: &str, voulu: &Map<String, Value>) -> Option<String> {
    (voulu.len() == 1).then(|| format!("toshiba:{noeud}/{}", voulu.keys().next().unwrap()))
}

fn egal(relu: Option<&Value>, voulu: &Value) -> bool {
    match (relu.and_then(Value::as_f64), voulu.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-6,
        _ => relu == Some(voulu),
    }
}

/// JSON compact ; une chaîne seule sans guillemets.
fn compact(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        autre => autre.to_string(),
    }
}

fn duree(ms: i64) -> String {
    if ms < 10_000 {
        format!("{:.2} s", ms as f64 / 1000.0).replace('.', ",")
    } else {
        format!("{} s", ms / 1000)
    }
}

/// Texte sans chiffres : un changement de température ne compte pas comme un changement d'état.
fn sans_chiffres(s: &str) -> String {
    s.chars().filter(|c| !c.is_ascii_digit()).collect()
}

fn tronquer(s: &mut String, octets: usize) {
    if s.len() > octets {
        let mut i = octets;
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        s.truncate(i);
    }
}

fn tronquer_car(s: &mut String, car: usize) {
    if let Some((i, _)) = s.char_indices().nth(car) {
        s.truncate(i);
    }
}

/// Empreinte courte et stable d'une valeur JSON (FNV-1a 64 bits).
fn empreinte(v: &Value) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in v.to_string().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:012x}", h >> 16)
}

// ── Diff de la configuration des règles Toshiba ─────────────────────────────────────────

#[derive(Debug)]
struct DiffRegle {
    cible: String,
    resume: String,
    lignes: Vec<String>,
    version_avant: String,
    version_apres: String,
    etat_apres: Option<EtatRegle>,
}

fn texte_valeur(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "aucun".into(),
        Some(v) => compact(v),
    }
}

fn texte_suspension(v: Option<&Value>) -> String {
    let Some(s) = v.filter(|s| !s.is_null()) else { return "aucune".into() };
    let genre = match s.get("kind").and_then(Value::as_str) {
        Some("next_slot") => "jusqu'au créneau suivant",
        Some("manual") => "jusqu'à réactivation",
        _ => "suspendue",
    };
    match s.get("since").and_then(Value::as_str) {
        Some(depuis) => format!("{genre} (depuis {depuis})"),
        None => genre.into(),
    }
}

fn etat_regle(mode: Option<&Value>, suspension: Option<&Value>) -> EtatRegle {
    if suspension.and_then(|s| s.get("kind")).and_then(Value::as_str) == Some("manual") {
        return EtatRegle::Inactif;
    }
    match mode.and_then(Value::as_str) {
        Some("manual") => EtatRegle::Inactif,
        Some("observe") => EtatRegle::Observation,
        _ => EtatRegle::Actif,
    }
}

fn diff_objet(prefixe: &str, a: &Map<String, Value>, b: &Map<String, Value>, ignorer: &[&str], lignes: &mut Vec<String>) {
    let cles: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    for k in cles {
        if ignorer.contains(&k.as_str()) || a.get(k) == b.get(k) {
            continue;
        }
        lignes.push(format!("{prefixe}{k} : {} → {}", texte_valeur(a.get(k)), texte_valeur(b.get(k))));
    }
}

fn diff_unite(a: &Map<String, Value>, b: &Map<String, Value>) -> Vec<String> {
    let mut lignes = Vec::new();
    if a.get("mode") != b.get("mode") {
        lignes.push(format!("mode : {} → {}", texte_valeur(a.get("mode")), texte_valeur(b.get("mode"))));
    }
    if a.get("suspended") != b.get("suspended") {
        lignes.push(format!("suspension : {} → {}", texte_suspension(a.get("suspended")), texte_suspension(b.get("suspended"))));
    }
    if a.get("priority") != b.get("priority") {
        lignes.push(format!("priorité : {} → {}", texte_valeur(a.get("priority")), texte_valeur(b.get("priority"))));
    }
    let vide = Vec::new();
    let sa = a.get("slots").and_then(Value::as_array).unwrap_or(&vide);
    let sb = b.get("slots").and_then(Value::as_array).unwrap_or(&vide);
    if sa != sb {
        if sa.len() == sb.len() {
            for (x, y) in sa.iter().zip(sb) {
                if let (Some(x), Some(y)) = (x.as_object(), y.as_object()) {
                    let heure = y.get("at").or(x.get("at")).map(compact).unwrap_or_default();
                    diff_objet(&format!("créneau {heure} : "), x, y, &[], &mut lignes);
                }
            }
        } else {
            lignes.push(format!("créneaux : {} → {}", Value::Array(sa.clone()), Value::Array(sb.clone())));
        }
    }
    diff_objet("", a, b, &["mode", "suspended", "priority", "slots"], &mut lignes);
    lignes
}

fn diff_regles(avant: &Value, apres: &Value) -> Vec<DiffRegle> {
    let vide = Map::new();
    let ua = avant.get("units").and_then(Value::as_object).unwrap_or(&vide);
    let ub = apres.get("units").and_then(Value::as_object).unwrap_or(&vide);
    let mut sortie = Vec::new();
    let noeuds: BTreeSet<&String> = ua.keys().chain(ub.keys()).collect();
    for noeud in noeuds {
        let cible = format!("toshiba:{noeud}");
        if !ident::objet_valide(&cible) {
            continue;
        }
        let (a, b) = (ua.get(noeud), ub.get(noeud));
        if a == b {
            continue;
        }
        let lignes = match (a.and_then(Value::as_object), b.and_then(Value::as_object)) {
            (Some(a), Some(b)) => diff_unite(a, b),
            (None, Some(b)) => vec![format!("unité ajoutée : {}", Value::Object(b.clone()))],
            (Some(_), None) => vec!["unité retirée de la configuration".into()],
            (None, None) => continue,
        };
        if lignes.is_empty() {
            continue;
        }
        let resume = match lignes.len() {
            1 => format!("{noeud} : {}", lignes[0]),
            n => format!("{noeud} : {n} réglages modifiés ({}, …)", lignes[0]),
        };
        sortie.push(DiffRegle {
            cible,
            resume,
            lignes,
            version_avant: a.map(empreinte).unwrap_or_else(|| "absente".into()),
            version_apres: b.map(empreinte).unwrap_or_else(|| "retirée".into()),
            etat_apres: b.map(|b| etat_regle(b.get("mode"), b.get("suspended"))),
        });
    }
    // Réglages communs (budget, saison, délais).
    let ga: Map<String, Value> = avant.as_object().map(|o| o.iter().filter(|(k, _)| *k != "units").map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    let gb: Map<String, Value> = apres.as_object().map(|o| o.iter().filter(|(k, _)| *k != "units").map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    if ga != gb {
        let mut lignes = Vec::new();
        diff_objet("", &ga, &gb, &[], &mut lignes);
        let resume = match lignes.len() {
            1 => format!("Règles Toshiba : {}", lignes[0]),
            n => format!("Règles Toshiba : {n} réglages communs modifiés ({}, …)", lignes[0]),
        };
        sortie.push(DiffRegle {
            cible: "toshiba:budget".into(),
            resume,
            lignes,
            version_avant: empreinte(&Value::Object(ga)),
            version_apres: empreinte(&Value::Object(gb)),
            etat_apres: None,
        });
    }
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_798_045_500_000;

    fn config(mode_32: &str, cible_32: u32) -> Vec<u8> {
        json!({
            "winter_start": "11-01", "winter_end": "04-30", "budget_w": 900.0, "dry_run": false,
            "units": {
                "Shorai-31": {"priority": 2, "mode": "auto", "suspended": null,
                              "slots": [{"at": "00:00", "action": "on", "target_temp": 19}]},
                "Shorai-32": {"priority": 1, "mode": mode_32, "suspended": null,
                              "slots": [{"at": "00:00", "action": "on", "target_temp": cible_32}]}
            }
        })
        .to_string()
        .into_bytes()
    }

    fn valides(evts: &[Evenement]) {
        for e in evts {
            assert!(e.valider().is_empty(), "{e:?} : {:?}", e.valider());
        }
    }

    fn natif_commande(ts: i64, charge: Value, trace: &str) -> Vec<u8> {
        json!({
            "schema": SCHEMA, "id": format!("em-{ts}-1"), "ts": ts, "source": "energy-manager",
            "type": "commande", "severite": "info", "appareil": "toshiba:Shorai-31",
            "message": "Correction : consigne 19 °C", "trace": {"id": trace, "etape": "commande"},
            "donnees": {"charge": charge}
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn premiere_configuration_sans_evenement_puis_diff_par_unite() {
        let mut a = Adaptateur::new(BTreeMap::new());
        a.connecte();
        assert!(a.recevoir("santuario/toshiba_rules/config", &config("auto", 20), T0).is_empty());
        assert!(a.recevoir("santuario/toshiba_rules/config", &config("manual", 19), T0 + 1000).is_empty());
        let evts = a.echeances(T0 + 1000 + DELAI_APPARIEMENT_MS);
        valides(&evts);
        assert_eq!(evts.len(), 1, "seule Shorai-32 change : {evts:?}");
        let c = evts[0].changement.as_ref().unwrap();
        assert_eq!(c.cible, "toshiba:Shorai-32");
        assert_eq!(c.etat_apres, Some(EtatRegle::Inactif));
        assert_eq!(evts[0].severite, Severite::Avertissement);
        let diff = c.diff.as_deref().unwrap();
        assert!(diff.contains("mode : auto → manual"), "{diff}");
        assert!(diff.contains("créneau 00:00 : target_temp : 20 → 19"), "{diff}");
        assert_ne!(c.version_avant.as_deref(), Some(c.version_apres.as_str()));
        // La mémoire retient la configuration : une reconnexion avec la même ne produit rien.
        let memoire: BTreeMap<String, String> = a.a_ecrire().into_iter().collect();
        let mut b = Adaptateur::new(memoire);
        b.connecte();
        assert!(b.recevoir("santuario/toshiba_rules/config", &config("manual", 19), T0 + 5000).is_empty());
        assert!(b.echeances(T0 + 60_000).is_empty());
    }

    fn natif_changement(ts: i64) -> Vec<u8> {
        json!({
            "schema": SCHEMA, "id": format!("daly-{ts}-1"), "ts": ts, "source": "daly-bms-server",
            "type": "changement", "severite": "info", "appareil": "toshiba:Shorai-32",
            "message": "Shorai-32 : mode manual",
            "changement": {"domaine": "configuration", "cible": "toshiba:Shorai-32", "auteur": "utilisateur",
                           "par": "page /dashboard/toshiba, 192.0.2.10, Firefox (Windows)",
                           "version_apres": "x", "resume": "Shorai-32 : mode manual"}
        })
        .to_string()
        .into_bytes()
    }

    fn verifier_fusion(e: &Evenement) {
        assert!(e.valider().is_empty(), "{:?}", e.valider());
        assert_eq!(e.source, Service::DalyBmsServer);
        assert_eq!(e.severite, Severite::Avertissement, "le passage en manuel garde l'avertissement");
        let c = e.changement.as_ref().unwrap();
        assert_eq!(c.auteur, Auteur::Utilisateur);
        assert!(c.diff.as_deref().unwrap().contains("mode : auto → manual"));
        assert_eq!(c.etat_apres, Some(EtatRegle::Inactif));
        assert_ne!(c.version_apres, "x", "version calculée sur la configuration");
        assert_eq!(e.message, "Shorai-32 : mode : auto → manual — page /dashboard/toshiba, 192.0.2.10, Firefox (Windows)");
    }

    #[test]
    fn changement_natif_fusionne_avec_le_diff_dans_les_deux_ordres() {
        // Configuration d'abord, puis l'événement de daly-bms-server.
        let mut a = Adaptateur::new(BTreeMap::new());
        a.recevoir("santuario/toshiba_rules/config", &config("auto", 20), T0);
        a.recevoir("santuario/toshiba_rules/config", &config("manual", 20), T0 + 1000);
        let evts = a.recevoir("santuario/socle/evenements/daly-bms-server", &natif_changement(T0 + 1200), T0 + 1300);
        assert_eq!(evts.len(), 1);
        verifier_fusion(&evts[0]);
        assert!(a.echeances(T0 + 10_000).is_empty(), "rien en double");
        // Événement de daly-bms-server d'abord.
        let mut b = Adaptateur::new(BTreeMap::new());
        b.recevoir("santuario/toshiba_rules/config", &config("auto", 20), T0);
        assert!(b.recevoir("santuario/socle/evenements/daly-bms-server", &natif_changement(T0 + 900), T0 + 950).is_empty());
        let evts = b.recevoir("santuario/toshiba_rules/config", &config("manual", 20), T0 + 1000);
        assert_eq!(evts.len(), 1);
        verifier_fusion(&evts[0]);
        assert!(b.echeances(T0 + 10_000).is_empty());
        // Sans changement de configuration (même mode redemandé) : l'événement seul, au délai.
        let mut c = Adaptateur::new(BTreeMap::new());
        assert!(c.recevoir("santuario/socle/evenements/daly-bms-server", &natif_changement(T0), T0).is_empty());
        let evts = c.echeances(T0 + DELAI_APPARIEMENT_MS);
        assert_eq!(evts.len(), 1);
        assert_eq!(evts[0].message, "Shorai-32 : mode manual");
    }

    #[test]
    fn commande_sans_natif_puis_relecture_conforme() {
        let mut a = Adaptateur::new(BTreeMap::new());
        assert!(a.recevoir("santuario/toshiba/Shorai-32/command", br#"{"power":false}"#, T0).is_empty());
        // État d'avant l'écriture, puis état relu 0,6 s après.
        a.recevoir("santuario/toshiba/Shorai-32/state", br#"{"power":true,"mode":"heat"}"#, T0 + 100);
        assert!(a.recevoir("santuario/toshiba/Shorai-32/state", br#"{"power":false,"mode":"off"}"#, T0 + 600).is_empty());
        let evts = a.echeances(T0 + DELAI_APPARIEMENT_MS);
        valides(&evts);
        assert_eq!(evts.len(), 2, "{evts:?}");
        assert_eq!(evts[0].type_evenement, TypeEvenement::Commande);
        assert_eq!(evts[0].point.as_deref(), Some("toshiba:Shorai-32/power"));
        assert!(evts[0].message.contains("émetteur non signalé"));
        assert_eq!(evts[1].type_evenement, TypeEvenement::Relecture);
        assert_eq!(evts[1].donnees.as_ref().unwrap()["conforme"], json!(true));
        assert_eq!(evts[1].donnees.as_ref().unwrap()["delai_ms"], json!(600));
        assert_eq!(evts[0].trace.as_ref().unwrap().id, evts[1].trace.as_ref().unwrap().id);
        let traces = socle::trace::assembler(&evts, T0 + 60_000);
        assert_eq!(traces.len(), 1);
        assert!(traces[0].anomalies.is_empty());
    }

    #[test]
    fn commande_native_avant_ou_apres_le_message_mqtt() {
        let charge = json!({"target_temp": 19});
        // Natif d'abord.
        let mut a = Adaptateur::new(BTreeMap::new());
        let e = a.recevoir("santuario/socle/evenements/energy-manager", &natif_commande(T0, charge.clone(), "em-trace-1"), T0 + 5);
        assert_eq!(e.len(), 1);
        a.recevoir("santuario/toshiba/Shorai-31/command", br#"{"target_temp":19}"#, T0 + 10);
        let r = a.recevoir("santuario/toshiba/Shorai-31/state", br#"{"target_temp":19}"#, T0 + 600);
        valides(&r);
        assert_eq!(r.len(), 1, "relecture seule, pas de commande déduite : {r:?}");
        assert_eq!(r[0].trace.as_ref().unwrap().id, "em-trace-1");
        assert!(a.echeances(T0 + 60_000).is_empty());
        // Message MQTT d'abord.
        let mut b = Adaptateur::new(BTreeMap::new());
        b.recevoir("santuario/toshiba/Shorai-31/command", br#"{"target_temp":19}"#, T0);
        b.recevoir("santuario/toshiba/Shorai-31/state", br#"{"target_temp":19}"#, T0 + 500);
        let e = b.recevoir("santuario/socle/evenements/energy-manager", &natif_commande(T0 + 20, charge, "em-trace-2"), T0 + 700);
        assert_eq!(e.len(), 2, "{e:?}");
        assert_eq!(e[1].type_evenement, TypeEvenement::Relecture);
        assert_eq!(e[1].trace.as_ref().unwrap().id, "em-trace-2");
        assert!(b.echeances(T0 + 60_000).is_empty());
    }

    #[test]
    fn relecture_non_conforme_ou_absente_au_delai() {
        let mut a = Adaptateur::new(BTreeMap::new());
        a.recevoir("santuario/toshiba/Shorai-31/command", br#"{"preset":"eco","power_level":50}"#, T0);
        a.recevoir("santuario/toshiba/Shorai-31/state", br#"{"preset":"standard","pwr_level":50}"#, T0 + 500);
        let c = a.echeances(T0 + DELAI_APPARIEMENT_MS);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].point, None, "plusieurs champs : pas de point");
        let r = a.echeances(T0 + DELAI_RELECTURE_MS);
        valides(&r);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].donnees.as_ref().unwrap()["conforme"], json!(false));
        assert_eq!(r[0].severite, Severite::Avertissement);
        // Sans aucun état relu : aucune relecture, la trace relève l'anomalie.
        let mut b = Adaptateur::new(BTreeMap::new());
        b.recevoir("santuario/toshiba/Shorai-33/command", br#"{"power":true}"#, T0);
        let c = b.echeances(T0 + DELAI_APPARIEMENT_MS);
        assert!(b.echeances(T0 + DELAI_RELECTURE_MS).is_empty());
        let t = socle::trace::assembler(&c, T0 + DELAI_RELECTURE_MS + 1);
        assert_eq!(t[0].anomalies, vec![socle::trace::Anomalie::RelectureAbsente]);
    }

    #[test]
    fn statut_energy_manager_sans_bruit_de_temperature() {
        let mut a = Adaptateur::new(BTreeMap::new());
        let statut = |texte: &str, mode: &str, journal: Value| {
            json!({"budget_w": 900.0, "avg15_w": 480.0, "power_w": 490.0, "data_ok": true, "season": true,
                   "units": {"Shorai-32": {"mode": mode, "action": "on", "until": "00:00", "suspended": null,
                                           "shed": false, "room_temp_c": 16.4, "text": texte}},
                   "events": journal})
            .to_string()
            .into_bytes()
        };
        let journal = json!([{"ts": "2026-12-24T10:56:33.843006963Z", "node": "Shorai-32", "text": "Régulation : 12.0 °C < 16 °C → eco"}]);
        let e = a.recevoir("santuario/toshiba_rules/status", &statut("En marche · unité 12.0 °C", "auto", journal.clone()), T0);
        valides(&e);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].type_evenement, TypeEvenement::Note);
        assert_eq!(e[0].donnees.as_ref().unwrap()["avg15_w"], json!(480.0));
        assert_eq!(e[1].type_evenement, TypeEvenement::Decision);
        assert_eq!(e[1].ts, 1_798_109_793_843);
        // Même état, autre température, même journal : rien.
        assert!(a.recevoir("santuario/toshiba_rules/status", &statut("En marche · unité 11.5 °C", "auto", journal.clone()), T0 + 10_000).is_empty());
        // Passage en manuel : une note.
        let e = a.recevoir("santuario/toshiba_rules/status", &statut("Mode manuel : la règle ne fait rien", "manual", journal), T0 + 20_000);
        assert_eq!(e.len(), 1);
        assert!(e[0].message.contains("Mode manuel"));
    }

    #[test]
    fn journal_energy_manager_sans_doublon_de_la_decision_native() {
        let mut a = Adaptateur::new(BTreeMap::new());
        let decision = json!({
            "schema": SCHEMA, "id": "em-1798109793000-1", "ts": 1_798_109_793_000_i64, "source": "energy-manager",
            "type": "decision", "severite": "info", "appareil": "toshiba:Shorai-31",
            "message": "Régulation : 12.0 °C < 16 °C → eco", "trace": {"id": "em-1798109793000-0", "etape": "decision"}
        });
        assert_eq!(a.recevoir("santuario/socle/evenements/energy-manager", decision.to_string().as_bytes(), T0).len(), 1);
        let statut = json!({"units": {}, "events": [
            {"ts": "2026-12-24T10:56:33.000Z", "node": "Shorai-31", "text": "Régulation : 12.0 °C < 16 °C → eco"},
            {"ts": "2026-12-24T10:56:33.000Z", "node": "Shorai-32", "text": "Correction : consigne 19 °C"}
        ]});
        let e = a.recevoir("santuario/toshiba_rules/status", statut.to_string().as_bytes(), T0 + 1000);
        assert_eq!(e.len(), 1, "seule l'entrée sans décision native : {e:?}");
        assert_eq!(e[0].appareil.as_deref(), Some("toshiba:Shorai-32"));
    }

    #[test]
    fn decisions_home_rules_et_disponibilite_dedupliquees() {
        let mut a = Adaptateur::new(BTreeMap::new());
        let d = |raison: &str| {
            json!({"appareil": "toshiba:Shorai-32", "automatisme": "shorai-32-programme", "etat": "observation",
                   "periode_s": 60, "raison": raison, "ts": T0, "valeur": {"action": "on", "target_temp": 19}})
            .to_string()
            .into_bytes()
        };
        let sujet = "santuario/home-rules/decision/toshiba:Shorai-32";
        let e = a.recevoir(sujet, &d("créneau 00:00 on"), T0);
        valides(&e);
        assert_eq!(e.len(), 1);
        assert!(e[0].message.starts_with("shorai-32-programme (observation) : créneau 00:00 on → "));
        assert!(a.recevoir(sujet, &d("créneau 00:00 on"), T0 + 60_000).is_empty());
        assert_eq!(a.recevoir(sujet, &d("créneau 00:00 on en relance"), T0 + 120_000).len(), 1);
        assert!(e[0].trace.is_none(), "décision sans trace_id");
        // Avec `trace_id` : premier maillon de la trace, reprise aux rappels sans nouvel événement.
        let avec = |trace: &str| {
            json!({"appareil": "toshiba:Shorai-32", "automatisme": "shorai-32-programme", "etat": "actif",
                   "periode_s": 60, "raison": "préchauffage", "ts": T0, "valeur": {"action": "on", "target_temp": 22},
                   "trace_id": trace})
            .to_string()
            .into_bytes()
        };
        let e = a.recevoir(sujet, &avec("hr-1798286400000-7"), T0 + 180_000);
        valides(&e);
        let t = e[0].trace.as_ref().unwrap();
        assert_eq!((t.id.as_str(), t.etape), ("hr-1798286400000-7", Etape::Decision));
        assert!(a.recevoir(sujet, &avec("hr-1798286400000-7"), T0 + 240_000).is_empty());
        assert_eq!(a.recevoir(sujet, &avec("hr-1798286900000-8"), T0 + 300_000).len(), 1, "même valeur, nouvelle trace (redémarrage)");
        assert!(a.recevoir(sujet, &avec("pas valide !"), T0 + 360_000)[0].trace.is_none());
        let e = a.recevoir("santuario/toshiba/Shorai-31/availability", b"offline", T0);
        valides(&e);
        assert_eq!(e[0].donnees.as_ref().unwrap()["disponible"], json!(false));
        assert!(a.recevoir("santuario/toshiba/Shorai-31/availability", b"offline", T0 + 1).is_empty());
        assert!(a.recevoir("santuario/toshiba/presence/Shorai-31", b"1", T0).is_empty());
    }

    #[test]
    fn natif_invalide_refuse() {
        let mut a = Adaptateur::new(BTreeMap::new());
        let sans_appareil = json!({"schema": SCHEMA, "id": "x-1", "ts": T0, "source": "energy-manager",
                                   "type": "commande", "severite": "info", "message": "?"});
        assert!(a.recevoir("santuario/socle/evenements/energy-manager", sans_appareil.to_string().as_bytes(), T0).is_empty());
        assert!(a.recevoir("santuario/socle/evenements/energy-manager", b"pas du json", T0).is_empty());
    }
}
