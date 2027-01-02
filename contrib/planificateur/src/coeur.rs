//! Cœur du planificateur : collecte, recalage, prévision 48 h, plan en ombre, note de la
//! veille et compte rendu d'ombre. Les fonctions qui dépendent de l'heure locale prennent un
//! fuseau (`chrono::Local` en service, fuseau fixe dans les tests).

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::Config;
use crate::et_si::{self, Maison, Quart};
use crate::jauge;
use crate::modele::{self, mediane, Bande, ModeleChamp, PointPv, Profil};
use crate::pieces;
use crate::plan::{self, Ligne, Parametres, Pas, Resultat};
use crate::sources::{Ciel, PasMeteo, Rayonnement, QUART};
use crate::stockage::{Qualite, Stockage};

pub const HORIZON: i64 = 48 * 3600;
const JOURS_RECALAGE: i64 = 14;
/// Jours relus pour recompter la charge des batteries.
const JOURS_JAUGE: i64 = 30;
/// Heure de la chauffe garantie d'energy-manager, et tension nominale d'un pack de 16 cellules LFP.
const CHAUFFE_ACTUELLE_H: usize = 12;
const TENSION_PACK_V: f64 = 51.2;
/// Production relevée à partir de laquelle elle recale celle de l'année (Wh) : une semaine d'hiver.
const CALAGE_MIN_WH: f64 = 100_000.0;
const JOURS_PROFIL: i64 = 28;
/// Jours repris de daly-bms-server au premier démarrage (sa rétention est de 7 jours).
pub const JOURS_REPRISE: i64 = 8;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Chauffe {
    pub puissance_w: f64,
    pub energie_kwh: f64,
    pub quarts: usize,
    /// Puissance ou énergie apprise sur l'historique (sinon : configuration).
    pub apprise: bool,
}

/// Énergie (kWh) à partir de laquelle un jour compte comme un jour de vraie chauffe ; en dessous,
/// la cuve n'a pas été chauffée (veille du LG, chauffe interrompue). Comme `CHAUFFE_VRAIE_WH`
/// d'energy-manager.
const CHAUFFE_VRAIE_KWH: f64 = 2.0;
/// Besoin tant qu'aucune vraie chauffe n'a été mesurée (kWh) : 200 L de 15 à 40 °C environ.
const CHAUFFE_DEFAUT_KWH: f64 = 3.5;

/// Énergie d'une vraie chauffe (kWh) : médiane des jours où il y en a eu une, sinon celle apprise
/// auparavant, sinon la valeur par défaut. Un jour sans chauffe ne dit rien du besoin : le compter
/// apprendrait un besoin presque nul après quelques jours sombres, et le plan n'autoriserait plus
/// de chauffe suffisante, même batterie pleine.
fn besoin_chauffe(jours: impl Iterator<Item = f64>, avant_kwh: f64) -> f64 {
    mediane(&mut jours.filter(|e| *e >= CHAUFFE_VRAIE_KWH).collect::<Vec<_>>())
        .or((avant_kwh >= CHAUFFE_VRAIE_KWH).then_some(avant_kwh))
        .unwrap_or(CHAUFFE_DEFAUT_KWH)
}

/// Ce que le recalage produit ; gardé dans l'état pour survivre à un redémarrage.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Apprentissage {
    pub modeles: Vec<ModeleChamp>,
    pub talon: Option<Profil>,
    pub pilotees: BTreeMap<String, Profil>,
    /// Degrés-heures moyens par jour sur la période des profils (chauffages).
    pub dh_moyens: f64,
    pub chauffe: Chauffe,
    /// Quantiles du rapport réel / prévision de la veille pour le PV total (au moins 40 quarts).
    pub rapport_veille_pv: Option<Bande>,
    /// Réponse de chaque pièce au dehors et au soleil.
    #[serde(default)]
    pub pieces: Vec<pieces::Modele>,
    pub recale_ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prevision {
    pub emise_ts: i64,
    pub ts: Vec<i64>,
    pub pv: Vec<Bande>,
    pub conso: Vec<Bande>,
    pub talon: Vec<Bande>,
    /// P50 de chaque champ et de chaque charge pilotée.
    pub series: BTreeMap<String, Vec<f64>>,
    pub t2m: Vec<f64>,
    /// Irradiance du site prévue (W/m²), comparée au seuil de la règle du chauffe-eau.
    #[serde(default)]
    pub irradiance: Vec<f64>,
    /// `accord` : fourchette du PV tirée du désaccord des modèles météo, jour par jour ; à défaut,
    /// `veille` : des erreurs de la prévision de la veille, ou `modele` : des écarts du modèle PV.
    pub bande_pv: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanCourant {
    pub emis_ts: i64,
    pub soc0: f64,
    pub chauffe_faite_quarts: usize,
    pub parametres: Parametres,
    pub resultat: Resultat,
    /// Fenêtres de départ conseillées du lave-linge, une par jour local de l'horizon.
    #[serde(default)]
    pub lave_linge: Vec<Fenetre>,
    /// Préchauffages des Shorai, au plus un par jour local de l'horizon (`depart_ts` = début).
    #[serde(default)]
    pub shorai: Vec<Fenetre>,
}

/// Fenêtre de départ conseillée d'un cycle lancé à la main.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Fenetre {
    /// Départs conseillés `[debut_ts, fin_ts[` (s).
    pub debut_ts: i64,
    pub fin_ts: i64,
    /// Meilleur départ, son coût ajouté au plan (€), la part du cycle couverte par le PV en
    /// surplus (%) et le PV qu'il évite d'écrêter (Wh).
    pub depart_ts: i64,
    pub cout_eur: f64,
    pub solaire_pct: f64,
    pub ecretage_evite_wh: f64,
}

/// Seuils de la règle du chauffe-eau d'energy-manager suivis par le plan : ceux de la
/// configuration, remplacés par le document retenu des curseurs de home-rules
/// (`chauffe_seuils_sujet`) dès qu'il est reçu.
#[derive(Debug, Clone, Serialize)]
pub struct SeuilsChauffe {
    pub soc_min_pct: f64,
    pub irradiance_min_wm2: f64,
    /// `configuration` ou `home-rules`.
    pub source: String,
    pub recus_ts: Option<i64>,
    /// Raison du refus du dernier document illisible ou hors bornes (seuils en service gardés).
    pub refus: Option<String>,
}

impl SeuilsChauffe {
    fn de_config(cfg: &Config) -> Self {
        let p = &cfg.plan;
        Self { soc_min_pct: p.chauffe_soc_min_pct, irradiance_min_wm2: p.chauffe_irradiance_min_wm2, source: "configuration".into(), recus_ts: None, refus: None }
    }
}

pub struct Coeur {
    pub cfg: Config,
    pub stockage: Stockage,
    pub appris: Apprentissage,
    pub seuils: SeuilsChauffe,
    pub prevision: Option<Prevision>,
    pub plan: Option<PlanCourant>,
    /// Plan de chauffage des pièces, en simulation (`chauffage.rs`).
    chauffage: Value,
    pub demarrage_ts: i64,
    pub derniere_collecte_ts: Option<i64>,
    pub derniere_meteo_ts: Option<i64>,
    /// Dernière demande de la météo de l'année (calcul « et si »).
    annee_demandee_ts: i64,
    /// Désaccord des modèles météo sur le rayonnement de chaque jour (écart type / moyenne).
    pub desaccords: BTreeMap<NaiveDate, f64>,
    pub derniere_erreur: Option<(i64, String)>,
}

/// Clé de `etat` du préchauffage des Shorai commencé (une `Fenetre` en JSON).
const ETAT_PRECHAUFFAGE: &str = "shorai_prechauffage_commence";

/// Au-delà, le rayonnement du satellite est relu (il a une à deux heures de retard).
const OBSERVE_S: i64 = 3 * 3600;
/// Quarts d'heure d'un jour au-dessous desquels un modèle météo n'y est pas jugé.
const JOUR_COMPLET: usize = 90;
/// Désaccord retenu pour un jour que deux modèles au moins ne couvrent pas.
const DESACCORD_INCONNU: f64 = 0.25;

/// Désaccord des modèles sur le rayonnement global de chaque jour local : écart type / moyenne.
fn desaccords<Tz: TimeZone>(tz: &Tz, globaux: &[BTreeMap<i64, f64>]) -> BTreeMap<NaiveDate, f64> {
    let mut jours: BTreeMap<NaiveDate, Vec<f64>> = BTreeMap::new();
    for g in globaux {
        let mut du_jour: BTreeMap<NaiveDate, (f64, usize)> = BTreeMap::new();
        for (ts, x) in g {
            let e = du_jour.entry(date_locale(tz, *ts)).or_default();
            e.0 += x;
            e.1 += 1;
        }
        for (j, (somme, n)) in du_jour {
            if n >= JOUR_COMPLET {
                jours.entry(j).or_default().push(somme);
            }
        }
    }
    jours
        .into_iter()
        .filter_map(|(j, v)| {
            let n = v.len() as f64;
            let m = v.iter().sum::<f64>() / n;
            (v.len() >= 2 && m > 0.0).then(|| (j, (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / n).sqrt() / m))
        })
        .collect()
}

/// Fourchette de la production d'un jour, en part de la prévision, selon le désaccord des modèles.
/// Coefficients relevés sur 115 jours (septembre 2026 à janvier 2027, prévision de la veille contre
/// satellite) : 6 % d'erreur quand ils sont d'accord, 22 % quand ils divergent. S'y ajoute l'erreur
/// propre du modèle des panneaux (13 % à 10/90).
fn fourchette(desaccord: Option<f64>) -> Bande {
    const PANNEAUX: f64 = 0.13;
    let d = desaccord.unwrap_or(DESACCORD_INCONNU);
    Bande { p10: (1.0 - (1.8 * d).hypot(PANNEAUX)).max(0.2), p50: 1.0, p90: 1.0 + (1.1 * d + 0.04).hypot(PANNEAUX) }
}

pub fn fin_de_quart(ts: i64) -> i64 {
    ts - ts.rem_euclid(QUART)
}

/// Bornes ]début, fin] (secondes) d'une journée locale.
pub fn bornes_jour<Tz: TimeZone>(tz: &Tz, d: NaiveDate) -> (i64, i64) {
    let minuit = |d: NaiveDate| {
        tz.from_local_datetime(&d.and_hms_opt(0, 0, 0).expect("minuit")).earliest().map(|x| x.timestamp()).unwrap_or(0)
    };
    (minuit(d), minuit(d + Duration::days(1)))
}

/// Date locale du quart d'heure qui finit à `ts`.
pub fn date_locale<Tz: TimeZone>(tz: &Tz, ts: i64) -> NaiveDate {
    tz.timestamp_opt(ts - QUART, 0).earliest().map(|d| d.date_naive()).unwrap_or_default()
}

/// Date locale de l'instant `ts`.
pub fn date_de<Tz: TimeZone>(tz: &Tz, ts: i64) -> NaiveDate {
    tz.timestamp_opt(ts, 0).earliest().map(|d| d.date_naive()).unwrap_or_default()
}

pub fn heure_locale<Tz: TimeZone>(tz: &Tz, ts: i64) -> u32 {
    tz.timestamp_opt(ts, 0).earliest().map(|d| d.hour()).unwrap_or(0)
}

/// Date et minute locales de l'instant `ts`.
fn minute_locale<Tz: TimeZone>(tz: &Tz, ts: i64) -> (NaiveDate, u32) {
    tz.timestamp_opt(ts, 0).earliest().map(|d| (d.date_naive(), d.hour() * 60 + d.minute())).unwrap_or_default()
}

fn heure_minute<Tz: TimeZone>(tz: &Tz, ts: i64) -> (u32, u32) {
    tz.timestamp_opt(ts - QUART, 0).earliest().map(|d| (d.hour(), d.minute())).unwrap_or((0, 0))
}

/// Seuils de la règle du chauffe-eau sur un quart d'heure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeuilsQuart {
    pub soc_min_pct: f64,
    pub irradiance_min_wm2: f64,
    pub decharge_max_w: f64,
}

impl SeuilsQuart {
    /// Sans règle connue (jour passé d'avant le premier document daté) : rien ne bloque.
    pub const SANS: Self = Self { soc_min_pct: 0.0, irradiance_min_wm2: 0.0, decharge_max_w: 1e9 };
}

/// Quarts d'heure du plan : PV et consommation non différable prévus ; chauffe permise dans la
/// fenêtre de la journée, si l'irradiance du site atteint le seuil de la règle (irradiance
/// inconnue : permise) ; seuils de la règle en vigueur au début de chaque quart (`seuils`,
/// appelé avec la fin du quart).
pub fn pas_du_plan<Tz: TimeZone>(
    tz: &Tz,
    cfg: &Config,
    ts: &[i64],
    pv: &[f64],
    conso: &[f64],
    irradiance: &[f64],
    seuils: impl Fn(i64) -> SeuilsQuart,
) -> Vec<Pas> {
    let p = &cfg.plan;
    let soir = if cfg.batterie.heure_soir == 0 { (23, 45) } else { (cfg.batterie.heure_soir - 1, 45) };
    ts.iter()
        .enumerate()
        .map(|(i, &t)| {
            let (h, m) = heure_minute(tz, t);
            let s = seuils(t);
            Pas {
                ts: t,
                pv_w: pv[i].max(0.0),
                conso_w: conso[i].max(0.0),
                chauffe_permise: (p.chauffe_debut_h..p.chauffe_echeance_h).contains(&h)
                    && irradiance.get(i).is_none_or(|x| *x + 1e-9 >= s.irradiance_min_wm2),
                chauffe_soc_min_pct: s.soc_min_pct,
                chauffe_decharge_max_w: s.decharge_max_w,
                echeance: (h, m) == (p.chauffe_echeance_h - 1, 45),
                minuit: (h, m) == (23, 45),
                soir: (h, m) == soir,
            }
        })
        .collect()
}

pub fn arrondi(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 10.0).round() / 10.0)
    } else {
        Value::Null
    }
}

fn bandes(v: &[Bande]) -> Value {
    json!({
        "p10": v.iter().map(|b| arrondi(b.p10)).collect::<Vec<_>>(),
        "p50": v.iter().map(|b| arrondi(b.p50)).collect::<Vec<_>>(),
        "p90": v.iter().map(|b| arrondi(b.p90)).collect::<Vec<_>>(),
    })
}

fn resume(r: &Resultat) -> Value {
    json!({
        "cout_eur": arrondi(r.cout_eur), "ecrete_kwh": arrondi(r.ecrete_kwh), "debit_batterie_kwh": arrondi(r.debit_batterie_kwh),
        "soc_min_pct": arrondi(r.soc_min_pct), "chauffe_kwh": arrondi(r.chauffe_kwh), "chauffe_manquante_quarts": r.chauffe_manquante,
        "sous_reserve": r.sous_reserve,
    })
}

/// Schéma du plan d'un appareil (`santuario/plan/<appareil>`).
pub const SCHEMA_PLAN_APPAREIL: &str = "santuario.plan.appareil/1";

/// Créneaux de chauffe : quarts d'heure consécutifs du plan avec une chauffe, chacun
/// `[debut_ts, fin_ts[` (secondes), puissance maximale du créneau et énergie solaire qu'il
/// évite d'écrêter.
fn creneaux(lignes: &[Ligne]) -> Vec<Value> {
    let mut v: Vec<Value> = Vec::new();
    let mut cours: Option<(i64, i64, f64, f64)> = None;
    for l in lignes {
        if l.chauffe_w > 0.0 {
            let c = cours.get_or_insert((l.ts - QUART, l.ts, 0.0, 0.0));
            c.1 = l.ts;
            c.2 = c.2.max(l.chauffe_w);
            c.3 += l.ecretage_evite_w * 0.25;
        } else if let Some((d, f, w, e)) = cours.take() {
            v.push(json!({"debut_ts": d, "fin_ts": f, "puissance_w": arrondi(w), "ecretage_evite_wh": arrondi(e)}));
        }
    }
    if let Some((d, f, w, e)) = cours {
        v.push(json!({"debut_ts": d, "fin_ts": f, "puissance_w": arrondi(w), "ecretage_evite_wh": arrondi(e)}));
    }
    v
}

impl Coeur {
    pub fn new(cfg: Config, stockage: Stockage, maintenant: i64) -> Self {
        let appris = stockage.etat("appris").ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let seuils = SeuilsChauffe::de_config(&cfg);
        Self {
            cfg,
            stockage,
            appris,
            seuils,
            prevision: None,
            plan: None,
            chauffage: Value::Null,
            demarrage_ts: maintenant,
            derniere_collecte_ts: None,
            derniere_meteo_ts: None,
            annee_demandee_ts: 0,
            desaccords: BTreeMap::new(),
            derniere_erreur: None,
        }
    }

    pub fn erreur(&mut self, ts: i64, e: impl std::fmt::Display) {
        tracing::warn!("{e}");
        self.derniere_erreur = Some((ts, e.to_string()));
    }

    /// Document retenu des seuils de la règle du chauffe-eau (`{soc_min_pct,
    /// irradiance_min_wm2, …}`, curseurs de home-rules) : appliqué s'il est lisible et dans les
    /// bornes d'energy-manager ; vide (retenu effacé) : seuils de la configuration ; sinon refusé,
    /// seuils en service gardés. Pris en compte au plan suivant ; gardés avec leur heure pour les
    /// comptes rendus d'ombre.
    pub fn recevoir_seuils(&mut self, charge: &[u8], maintenant: i64) -> Result<(), String> {
        if charge.is_empty() {
            self.seuils = SeuilsChauffe::de_config(&self.cfg);
            self.dater_seuils(maintenant);
            return Ok(());
        }
        let lu = (|| -> Result<(f64, f64), String> {
            let v: Value = serde_json::from_slice(charge).map_err(|e| format!("illisible : {e}"))?;
            let n = |k: &str| v.get(k).and_then(Value::as_f64).ok_or_else(|| format!("{k} absent"));
            let (soc, irr) = (n("soc_min_pct")?, n("irradiance_min_wm2")?);
            if !(0.0..=100.0).contains(&soc) || !(0.0..=1500.0).contains(&irr) {
                return Err(format!("hors bornes : SOC {soc} %, irradiance {irr} W/m²"));
            }
            Ok((soc, irr))
        })();
        match lu {
            Ok((soc_min_pct, irradiance_min_wm2)) => {
                self.seuils = SeuilsChauffe { soc_min_pct, irradiance_min_wm2, source: "home-rules".into(), recus_ts: Some(maintenant), refus: None };
                self.dater_seuils(maintenant);
                Ok(())
            }
            Err(e) => {
                self.seuils.refus = Some(e.clone());
                Err(e)
            }
        }
    }

    /// Garde les seuils en service avec leur heure (une ligne par changement de valeur) : un jour
    /// passé est jugé avec les seuils de son moment.
    fn dater_seuils(&mut self, maintenant: i64) {
        let s = &self.seuils;
        if let Err(e) = self.stockage.ecrire_seuils(maintenant, s.soc_min_pct, s.irradiance_min_wm2, &s.source) {
            self.derniere_erreur = Some((maintenant, format!("seuils du chauffe-eau non datés : {e}")));
        }
    }

    /// Seuils en service, pour les quarts d'heure du plan à venir.
    fn seuils_du_quart(&self) -> SeuilsQuart {
        SeuilsQuart {
            soc_min_pct: self.seuils.soc_min_pct,
            irradiance_min_wm2: self.seuils.irradiance_min_wm2,
            decharge_max_w: self.cfg.plan.chauffe_decharge_max_w,
        }
    }

    /// Irradiance du site pour la règle du chauffe-eau (capteur PRALRAN) : irradiance dans le
    /// plan du champ le moins incliné, masque d'horizon compris (le PV des 150/35, à 10°, suit le
    /// capteur à 7 % près) ; sans modèle, le rayonnement global.
    fn irradiance_site(&self, m: &PasMeteo) -> f64 {
        let (lat, lon) = (self.cfg.lieu.latitude, self.cfg.lieu.longitude);
        self.appris
            .modeles
            .iter()
            .min_by(|a, b| a.orientation.inclinaison.total_cmp(&b.orientation.inclinaison))
            .map_or(m.ghi, |mo| modele::irradiance(m, mo.orientation, lat, lon, &mo.horizon))
    }

    /// Jours où le plan ne place pas toute la chauffe due (la règle ne la permettrait pas d'après
    /// la prévision) : fenêtre libre `[début de la fenêtre de chauffe, ou du plan ; échéance[`.
    /// Le plan publié n'y contraint pas la chauffe : la règle seule décide, comme sans plan. Une
    /// prévision trop pessimiste ne bloque donc pas une chauffe que la règle permet.
    fn fenetres_libres(&self) -> Vec<(i64, i64)> {
        let Some(p) = &self.plan else { return Vec::new() };
        let Some(premier) = p.resultat.lignes.first() else { return Vec::new() };
        let debut_plan = premier.ts - QUART;
        let duree = i64::from(self.cfg.plan.chauffe_echeance_h - self.cfg.plan.chauffe_debut_h) * 3600;
        p.resultat.echeances_manquees.iter().map(|&e| ((e - duree).max(debut_plan), e)).filter(|(d, f)| d < f).collect()
    }

    /// Séries à collecter : identifiant, expressions sommées, dernier quart d'heure connu.
    pub fn a_collecter(&self, maintenant: i64) -> Vec<(String, Vec<String>, i64)> {
        let mut v: Vec<(String, Vec<String>)> = self.cfg.champs.iter().map(|c| (c.id.clone(), vec![c.requete.clone()])).collect();
        v.push(("conso".into(), self.cfg.consommation.totale.clone()));
        v.extend(self.cfg.consommation.pilotees.iter().map(|p| (p.id.clone(), vec![p.requete.clone()])));
        v.push(("soc".into(), vec![self.cfg.batterie.soc.clone()]));
        v.extend(self.cfg.packs.iter().flat_map(|p| [("a", &p.courant), ("v", &p.cellule), ("pct", &p.affichee)].map(|(m, e)| (format!("{}:{m}", p.id), vec![e.clone()]))));
        let defaut = fin_de_quart(maintenant) - JOURS_REPRISE * 86_400;
        v.into_iter()
            .map(|(id, e)| {
                let depuis = self.stockage.dernier_reel(&id).ok().flatten().unwrap_or(defaut).max(defaut);
                (id, e, depuis)
            })
            .collect()
    }

    /// Capteurs des pièces à relire : zone, nœud Matter, heures passées (un peu de recouvrement : la dernière
    /// heure écrite était une supposition).
    pub fn pieces_a_lire(&self, maintenant: i64) -> Vec<(String, u32, i64)> {
        let defaut = maintenant - JOURS_RECALAGE * 86_400;
        let heures = |id: &str| (maintenant - self.stockage.dernier_reel(id).ok().flatten().unwrap_or(defaut).max(defaut)) / 3600 + 5;
        self.cfg.pieces.iter().map(|p| (p.id.clone(), p.noeud, heures(&p.id))).collect()
    }

    pub fn stocker_reels(&mut self, serie: &str, v: &BTreeMap<i64, f64>) -> anyhow::Result<()> {
        self.stockage.ecrire_reels(serie, v)
    }

    pub fn stocker_meteo(&mut self, m: &[PasMeteo], maintenant: i64) -> anyhow::Result<()> {
        self.stockage.ecrire_meteo(m, maintenant)?;
        self.derniere_meteo_ts = Some(maintenant);
        Ok(())
    }

    /// Météo prévue par plusieurs modèles : leur moyenne, et leur désaccord jour par jour.
    pub fn stocker_ciel<Tz: TimeZone>(&mut self, tz: &Tz, ciel: &Ciel, maintenant: i64) -> anyhow::Result<()> {
        self.stocker_meteo(&ciel.pas, maintenant)?;
        self.desaccords = desaccords(tz, &ciel.globaux);
        Ok(())
    }

    pub fn stocker_observe(&mut self, r: &[Rayonnement]) -> anyhow::Result<()> {
        self.stockage.ecrire_observe(r)
    }

    /// Premier jour UTC de rayonnement satellite à relire, ou rien si le dernier relevé est récent.
    pub fn observe_a_lire(&self, maintenant: i64) -> Option<NaiveDate> {
        let depuis = match self.stockage.dernier_observe().ok().flatten() {
            Some(t) if maintenant - t < OBSERVE_S => return None,
            // Le jour précédent est relu : le satellite complète ses dernières heures après coup.
            Some(t) => (t - 86_400).max(maintenant - JOURS_RECALAGE * 86_400),
            None => maintenant - JOURS_RECALAGE * 86_400,
        };
        chrono::DateTime::from_timestamp(depuis, 0).map(|d| d.date_naive())
    }

    /// Jours de météo à relire pour le calcul « et si » : les douze derniers mois, tous les trente jours ;
    /// après un échec, pas avant six heures.
    pub fn annee_a_lire(&mut self, maintenant: i64) -> Option<(NaiveDate, NaiveDate)> {
        let lue = self.stockage.etat("annee_ts").ok().flatten().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        if self.cfg.sources.annee.is_empty() || maintenant - lue < 30 * 86_400 || maintenant - self.annee_demandee_ts < 6 * 3600 {
            return None;
        }
        self.annee_demandee_ts = maintenant;
        let hier = chrono::DateTime::from_timestamp(maintenant - 86_400, 0)?.date_naive();
        Some((hier - chrono::Days::new(364), hier))
    }

    pub fn stocker_annee(&mut self, m: &[PasMeteo], maintenant: i64) -> anyhow::Result<usize> {
        if m.len() < 300 * 96 {
            anyhow::bail!("{} quarts d'heure seulement", m.len());
        }
        self.stockage.ecrire_annee(m)?;
        self.stockage.ecrire_etat("annee_ts", &maintenant.to_string())?;
        Ok(m.len())
    }

    /// Les douze derniers mois refaits avec l'installation et la consommation d'aujourd'hui, puis avec
    /// celles de l'essai.
    pub fn json_et_si<Tz: TimeZone>(&self, tz: &Tz, panneaux_kwc: f64, batterie_ah: f64, consommation_pct: f64, chauffe_h: Option<u32>) -> anyhow::Result<Value> {
        let meteo = self.stockage.annee()?;
        let (Some(premier), Some(dernier), Some(talon)) = (meteo.first(), meteo.last(), &self.appris.talon) else {
            return Ok(json!({"pret": false, "phrase": "La météo de l'année n'a pas encore été lue."}));
        };
        let (lat, lon) = (self.cfg.lieu.latitude, self.cfg.lieu.longitude);
        let neuf = self.cfg.et_si.as_ref().and_then(|e| {
            let mut m = self.appris.modeles.iter().find(|m| m.id == e.reference)?.clone();
            m.k /= e.reference_kwc;
            m.orientation = crate::soleil::Orientation { inclinaison: e.inclinaison, azimut: e.azimut };
            m.puissance_max_w = None;
            Some(m)
        });
        let mut dh: BTreeMap<NaiveDate, (f64, f64)> = BTreeMap::new();
        for m in &meteo {
            let j = dh.entry(date_locale(tz, m.ts)).or_default();
            j.0 += modele::degres_heures([m.t2m].iter());
            j.1 += 1.0;
        }
        // La météo d'archive n'est pas celle du recalage (satellite) : la production calculée est ramenée à
        // celle relevée, sur les quarts d'heure où la batterie prenait tout.
        let puissance = |m: &PasMeteo| self.appris.modeles.iter().map(|x| x.puissance(m, lat, lon)).sum::<f64>();
        let (pv, soc) = (self.pv_total(premier.ts, dernier.ts)?, self.stockage.reels("soc", premier.ts, dernier.ts)?);
        let (mut reel, mut calcule) = (0.0, 0.0);
        for m in meteo.iter().filter(|m| soc.get(&m.ts).is_some_and(|s| *s < self.cfg.batterie.soc_bridage_pct)) {
            if let Some(x) = pv.get(&m.ts) {
                reel += x;
                calcule += puissance(m);
            }
        }
        let calage = if calcule * 0.25 < CALAGE_MIN_WH { 1.0 } else { (reel / calcule).clamp(0.6, 1.2) };
        let id_ce = &self.cfg.plan.chauffe_eau;
        let quarts: Vec<Quart> = meteo
            .iter()
            .map(|m| {
                let jour = date_locale(tz, m.ts);
                let (s, n) = dh[&jour];
                let f = modele::facteur_climat(s * 96.0 / n, self.appris.dh_moyens);
                let mut conso = talon.prevoir(tz, m.ts).unwrap_or_default().p50;
                for p in self.cfg.consommation.pilotees.iter().filter(|p| p.id != *id_ce) {
                    let x = self.appris.pilotees.get(&p.id).and_then(|x| x.prevoir(tz, m.ts)).unwrap_or_default().p50;
                    conso += if p.climat { x * f } else { x };
                }
                Quart {
                    mois: jour.year() * 12 + jour.month0() as i32,
                    jour: jour.day() as i32,
                    rang: modele::quart_local(tz, m.ts).0,
                    pv_w: calage * puissance(m),
                    neuf_w: calage * neuf.as_ref().map_or(0.0, |x| x.puissance(m, lat, lon)),
                    conso_w: conso,
                }
            })
            .collect();
        let b = &self.cfg.batterie;
        let ch = &self.appris.chauffe;
        let actuelle = Maison {
            capacite_wh: b.capacite_kwh * 1000.0,
            reserve_pct: b.reserve_pct,
            charge_max_w: b.charge_max_w,
            rendement_charge: b.rendement_charge,
            rendement_decharge: b.rendement_decharge,
            chauffe_w: ch.puissance_w,
            chauffe_quarts: ch.quarts,
            chauffe_h: CHAUFFE_ACTUELLE_H,
            panneaux_kwc: 0.0,
        };
        let plus = batterie_ah * TENSION_PACK_V;
        let essai = Maison {
            capacite_wh: actuelle.capacite_wh + plus,
            charge_max_w: b.charge_max_w * (1.0 + plus / actuelle.capacite_wh),
            chauffe_h: chauffe_h.map_or(CHAUFFE_ACTUELLE_H, |h| h as usize),
            panneaux_kwc: if neuf.is_some() { panneaux_kwc } else { 0.0 },
            ..actuelle
        };
        let base = et_si::simuler(&actuelle, &quarts);
        let autres: Vec<Quart> = quarts.iter().map(|q| Quart { conso_w: q.conso_w * consommation_pct / 100.0, ..*q }).collect();
        let essais = et_si::simuler(&essai, &autres);
        let mois: Vec<Value> = base
            .iter()
            .zip(&essais)
            .map(|((k, a), (_, e))| json!({"mois": format!("{}-{:02}", k.div_euclid(12), k.rem_euclid(12) + 1), "base": a.arrondi(), "essai": e.arrondi()}))
            .collect();
        Ok(json!({
            "pret": true,
            "debut_ts": premier.ts,
            "fin_ts": dernier.ts,
            "demande": {"panneaux_kwc": essai.panneaux_kwc, "batterie_ah": batterie_ah, "consommation_pct": consommation_pct, "chauffe_h": essai.chauffe_h},
            "maison": {"capacite_kwh": b.capacite_kwh, "reserve_pct": b.reserve_pct, "chauffe_h": CHAUFFE_ACTUELLE_H, "chauffe_kwh": ch.energie_kwh},
            "calage": (calage * 1000.0).round() / 1000.0,
            "base": et_si::total(&base).arrondi(),
            "essai": et_si::total(&essais).arrondi(),
            "mois": mois,
        }))
    }

    fn pv_total(&self, debut: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, f64>> {
        let mut somme: BTreeMap<i64, (f64, usize)> = BTreeMap::new();
        for c in &self.cfg.champs {
            for (ts, v) in self.stockage.reels(&c.id, debut, fin)? {
                let s = somme.entry(ts).or_insert((0.0, 0));
                s.0 += v;
                s.1 += 1;
            }
        }
        let n = self.cfg.champs.len();
        Ok(somme.into_iter().filter(|(_, (_, k))| *k == n).map(|(t, (v, _))| (t, v)).collect())
    }

    pub fn talon(&self, debut: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, f64>> {
        let mut t = self.stockage.reels("conso", debut, fin)?;
        for p in &self.cfg.consommation.pilotees {
            let r = self.stockage.reels(&p.id, debut, fin)?;
            t = t.into_iter().filter_map(|(ts, v)| r.get(&ts).map(|x| (ts, (v - x).max(0.0)))).collect();
        }
        Ok(t)
    }

    /// Recalage (au démarrage et chaque nuit) : modèles PV, profils, chauffe, bande du PV.
    pub fn recaler<Tz: TimeZone>(&mut self, tz: &Tz, maintenant: i64) -> anyhow::Result<()> {
        let fin = fin_de_quart(maintenant);
        let debut = fin - JOURS_RECALAGE * 86_400;
        let (lat, lon) = (self.cfg.lieu.latitude, self.cfg.lieu.longitude);
        let meteo = self.stockage.meteo_observee(debut, fin)?;
        let soc = self.stockage.reels("soc", debut, fin)?;
        let bridage = self.cfg.batterie.soc_bridage_pct;
        let mut modeles = Vec::new();
        for c in &self.cfg.champs {
            let reel = self.stockage.reels(&c.id, debut, fin)?;
            let points: Vec<PointPv> = reel
                .iter()
                .filter(|(ts, _)| soc.get(ts).is_some_and(|s| *s < bridage))
                .filter_map(|(ts, v)| Some(PointPv { meteo: *meteo.get(ts)?, reel: *v }))
                .collect();
            // Masque d'horizon : cases non revues sur la période, état précédent gardé.
            let precedent = self.appris.modeles.iter().find(|m| m.id == c.id).map(|m| m.horizon.clone()).unwrap_or_default();
            match modele::recaler_avec_horizon(&c.id, &points, lat, lon, c.orientation(), c.puissance_max_w, maintenant, &precedent) {
                Some(m) => modeles.push(m),
                None => {
                    let garde = self.appris.modeles.iter().find(|m| m.id == c.id).cloned();
                    tracing::info!("{} : recalage impossible ({} points), modèle précédent gardé : {}", c.id, points.len(), garde.is_some());
                    modeles.extend(garde);
                }
            }
        }
        // Profils de consommation sur 28 jours.
        let debut_p = fin - JOURS_PROFIL * 86_400;
        let talon = self.talon(debut_p, fin)?;
        let talon = (!talon.is_empty()).then(|| Profil::apprendre(tz, &talon));
        let mut pilotees = BTreeMap::new();
        for p in &self.cfg.consommation.pilotees {
            let r = self.stockage.reels(&p.id, debut_p, fin)?;
            if !r.is_empty() {
                pilotees.insert(p.id.clone(), Profil::apprendre(tz, &r));
            }
        }
        let mut par_jour: BTreeMap<NaiveDate, Vec<f64>> = BTreeMap::new();
        for (ts, m) in self.stockage.meteo(debut_p, fin)? {
            par_jour.entry(date_locale(tz, ts)).or_default().push(m.t2m);
        }
        let complets: Vec<f64> = par_jour.values().filter(|t| t.len() >= 92).map(|t| modele::degres_heures(t.iter())).collect();
        let dh_moyens = if complets.is_empty() { 0.0 } else { complets.iter().sum::<f64>() / complets.len() as f64 };
        let chauffe = self.apprendre_chauffe(tz, debut, fin)?;
        let rapport_veille_pv = self.rapport_veille(debut, fin, &soc)?;
        let meteo = self.stockage.meteo_observee(debut_p, fin)?;
        let mut pieces = Vec::new();
        for p in &self.cfg.pieces {
            pieces.extend(pieces::apprendre(&p.id, &self.stockage.reels(&p.id, debut_p, fin)?, &meteo));
        }
        self.appris = Apprentissage { modeles, talon, pilotees, dh_moyens, chauffe, rapport_veille_pv, pieces, recale_ts: maintenant };
        self.stockage.ecrire_etat("appris", &serde_json::to_string(&self.appris)?)?;
        Ok(())
    }

    /// Puissance et besoin par jour du chauffe-eau, appris sur la période.
    fn apprendre_chauffe<Tz: TimeZone>(&self, tz: &Tz, debut: i64, fin: i64) -> anyhow::Result<Chauffe> {
        let p = &self.cfg.plan;
        if p.chauffe_eau.is_empty() {
            return Ok(Chauffe::default());
        }
        let r = self.stockage.reels(&p.chauffe_eau, debut, fin)?;
        let puissance = if p.chauffe_puissance_w > 0.0 {
            Some(p.chauffe_puissance_w)
        } else {
            mediane(&mut r.values().copied().filter(|v| *v > 500.0).collect::<Vec<_>>())
        };
        let mut jours: BTreeMap<NaiveDate, (f64, usize)> = BTreeMap::new();
        for (ts, v) in &r {
            let e = jours.entry(date_locale(tz, *ts)).or_default();
            e.0 += v * 0.25 / 1000.0;
            e.1 += 1;
        }
        let avant = &self.appris.chauffe;
        // Aucune chauffe sur la période : puissance apprise auparavant.
        let Some(puissance) = puissance.or((avant.puissance_w > 0.0).then_some(avant.puissance_w)) else {
            return Ok(Chauffe::default());
        };
        let energie = if p.chauffe_energie_kwh > 0.0 {
            p.chauffe_energie_kwh
        } else {
            besoin_chauffe(jours.values().filter(|(_, n)| *n >= 92).map(|(e, _)| *e), avant.energie_kwh)
        };
        let quarts = (energie * 1000.0 / (puissance * 0.25)).round().clamp(0.0, 40.0) as usize;
        Ok(Chauffe {
            puissance_w: puissance,
            energie_kwh: energie,
            quarts,
            apprise: p.chauffe_puissance_w <= 0.0 || p.chauffe_energie_kwh <= 0.0,
        })
    }

    fn rapport_veille(&self, debut: i64, fin: i64, soc: &BTreeMap<i64, f64>) -> anyhow::Result<Option<Bande>> {
        let veille = self.stockage.veille("pv", debut, fin)?;
        let reel = self.pv_total(debut, fin)?;
        let bridage = self.cfg.batterie.soc_bridage_pct;
        let r: Vec<f64> = veille
            .iter()
            .filter(|(ts, b)| b.p50 > 200.0 && soc.get(ts).is_some_and(|s| *s < bridage))
            .filter_map(|(ts, b)| reel.get(ts).map(|x| x / b.p50))
            .collect();
        Ok(if r.len() >= 40 { modele::quantiles(&r) } else { None })
    }

    /// Prévision des 48 heures qui suivent le quart d'heure en cours.
    pub fn prevoir<Tz: TimeZone>(&mut self, tz: &Tz, maintenant: i64) -> anyhow::Result<()> {
        let fin = fin_de_quart(maintenant);
        let meteo = self.stockage.meteo(fin, fin + HORIZON)?;
        if meteo.len() < 96 || self.appris.modeles.is_empty() {
            anyhow::bail!("prévision impossible : {} quarts de météo, {} modèle(s) PV", meteo.len(), self.appris.modeles.len());
        }
        let Some(talon) = self.appris.talon.clone() else { anyhow::bail!("prévision impossible : pas de profil de consommation") };
        let (lat, lon) = (self.cfg.lieu.latitude, self.cfg.lieu.longitude);
        // Degrés-heures de chaque jour local (météo passée et prévue du même jour), ramenés à 96 quarts.
        let mut dh: BTreeMap<NaiveDate, Vec<f64>> = BTreeMap::new();
        let (d0, _) = bornes_jour(tz, date_locale(tz, fin));
        for (ts, m) in self.stockage.meteo(d0, fin + HORIZON + 86_400)? {
            dh.entry(date_locale(tz, ts)).or_default().push(m.t2m);
        }
        let mut p = Prevision {
            emise_ts: maintenant,
            ts: Vec::new(),
            pv: Vec::new(),
            conso: Vec::new(),
            talon: Vec::new(),
            series: BTreeMap::new(),
            t2m: Vec::new(),
            irradiance: Vec::new(),
            bande_pv: if !self.desaccords.is_empty() {
                "accord"
            } else if self.appris.rapport_veille_pv.is_some() {
                "veille"
            } else {
                "modele"
            }
            .into(),
        };
        for (ts, m) in &meteo {
            let mut pv = Bande::default();
            for mo in &self.appris.modeles {
                let x = mo.puissance(m, lat, lon);
                pv = pv.plus(mo.bande(x, mo.rapport));
                p.series.entry(mo.id.clone()).or_default().push(x);
            }
            if !self.desaccords.is_empty() {
                let f = fourchette(self.desaccords.get(&date_locale(tz, *ts)).copied());
                pv = Bande { p10: pv.p50 * f.p10, p50: pv.p50, p90: pv.p50 * f.p90 };
            } else if let Some(r) = self.appris.rapport_veille_pv {
                pv = Bande { p10: pv.p50 * r.p10, p50: pv.p50, p90: (pv.p50 * r.p90).max(pv.p50) };
            }
            let t = talon.prevoir(tz, *ts).unwrap_or_default();
            let mut conso = t;
            for pil in &self.cfg.consommation.pilotees {
                let mut b = self.appris.pilotees.get(&pil.id).and_then(|x| x.prevoir(tz, *ts)).unwrap_or_default();
                if pil.climat {
                    let jour = dh
                        .get(&date_locale(tz, *ts))
                        .map(|v| modele::degres_heures(v.iter()) * 96.0 / v.len().max(1) as f64)
                        .unwrap_or(0.0);
                    let f = modele::facteur_climat(jour, self.appris.dh_moyens);
                    b = Bande { p10: b.p10 * f, p50: b.p50 * f, p90: b.p90 * f };
                }
                p.series.entry(pil.id.clone()).or_default().push(b.p50);
                conso = conso.plus(b);
            }
            p.ts.push(*ts);
            p.pv.push(pv);
            p.conso.push(conso);
            p.talon.push(t);
            p.t2m.push(m.t2m);
            p.irradiance.push(self.irradiance_site(m));
        }
        self.prevision = Some(p);
        Ok(())
    }

    /// Plan 48 h à partir du SOC actuel.
    pub fn planifier<Tz: TimeZone>(&mut self, tz: &Tz, maintenant: i64, soc0: f64) -> anyhow::Result<()> {
        let Some(prev) = &self.prevision else { anyhow::bail!("pas de prévision") };
        let ch = self.appris.chauffe.clone();
        let id_ce = self.cfg.plan.chauffe_eau.clone();
        let ce: Vec<f64> = prev.series.get(&id_ce).cloned().unwrap_or_else(|| vec![0.0; prev.ts.len()]);
        let pv: Vec<f64> = prev.pv.iter().map(|b| b.p50).collect();
        let conso: Vec<f64> = prev.conso.iter().zip(&ce).map(|(b, c)| (b.p50 - c).max(0.0)).collect();
        let s = self.seuils_du_quart();
        let pas = pas_du_plan(tz, &self.cfg, &prev.ts, &pv, &conso, &prev.irradiance, move |_| s);
        let parametres = self.parametres(&ch);
        let (d0, _) = bornes_jour(tz, date_locale(tz, fin_de_quart(maintenant) + QUART));
        let (faite, en_marche) = if ch.puissance_w > 0.0 && !id_ce.is_empty() {
            let r = self.stockage.reels(&id_ce, d0, maintenant)?;
            // Chauffe en cours : dernier quart d'heure relevé, s'il est récent.
            let en_marche = r.last_key_value().is_some_and(|(t, v)| *t >= maintenant - 2 * QUART && *v >= 0.5 * ch.puissance_w);
            (r.values().filter(|v| **v >= 0.5 * ch.puissance_w).count(), en_marche)
        } else {
            (0, false)
        };
        let resultat = plan::planifier_depuis(&parametres, &pas, soc0, faite, en_marche);
        let lave_linge = self.fenetres_lave_linge(tz, &parametres, &pas, soc0, faite, &resultat);
        let shorai = self.prechauffages_shorai(tz, &parametres, &pas, soc0, faite, &resultat);
        let shorai = self.garder_prechauffage_commence(tz, maintenant, shorai)?;
        self.plan = Some(PlanCourant { emis_ts: maintenant, soc0, chauffe_faite_quarts: faite, parametres, resultat, lave_linge, shorai });
        self.chauffage = self.json_chauffage(tz, maintenant)?;
        Ok(())
    }

    /// Départs possibles d'une charge de `n` quarts d'heure par jour local : commencée à partir
    /// de `debut_h`, finie au plus tard à `fin_h` (24 : minuit), indices croissants.
    fn candidats_par_jour<Tz: TimeZone>(tz: &Tz, pas: &[Pas], n: usize, debut_h: u32, fin_h: u32) -> BTreeMap<NaiveDate, Vec<usize>> {
        let mut jours: BTreeMap<NaiveDate, Vec<usize>> = BTreeMap::new();
        if n == 0 || pas.len() < n {
            return jours;
        }
        let (min_debut, max_fin) = (debut_h * 60, fin_h * 60);
        for i in 0..=pas.len() - n {
            let (jour, debut) = minute_locale(tz, pas[i].ts - QUART);
            let (jour_fin, fin) = minute_locale(tz, pas[i + n - 1].ts);
            let fin_admise = (jour_fin == jour && fin <= max_fin) || (max_fin == 24 * 60 && jour_fin == jour + Duration::days(1) && fin == 0);
            if debut >= min_debut && fin_admise {
                jours.entry(jour).or_default().push(i);
            }
        }
        jours
    }

    /// Préchauffage des Shorai pour chaque jour local du plan : `shorai_prechauffage_w` ajoutés
    /// pendant `shorai_prechauffage_quarts`, entre `shorai_debut_h` et `shorai_fin_h`, rejoués
    /// sur le plan (chauffe-eau compris) ; le plus tard des préchauffages couverts par le PV en
    /// surplus (`shorai_solaire_min_pct`) et sans coût pour le plan (`shorai_cout_max_eur`).
    fn prechauffages_shorai<Tz: TimeZone>(&self, tz: &Tz, parametres: &Parametres, pas: &[Pas], soc0: f64, faite: usize, r: &Resultat) -> Vec<Fenetre> {
        let c = &self.cfg.plan;
        if c.shorai_prechauffage_w <= 0.0 {
            return Vec::new();
        }
        let n = c.shorai_prechauffage_quarts as usize;
        let profil = vec![c.shorai_prechauffage_w; n];
        let chauffe: Vec<f64> = r.lignes.iter().map(|l| l.chauffe_w).collect();
        Self::candidats_par_jour(tz, pas, n, c.shorai_debut_h, c.shorai_fin_h)
            .values()
            .filter_map(|candidats| {
                let d = plan::departs(parametres, pas, soc0, faite, &chauffe, &profil, candidats);
                let k = plan::plus_tard(&d, c.shorai_solaire_min_pct, c.shorai_cout_max_eur)?;
                let debut = pas[d[k].i].ts - QUART;
                Some(Fenetre {
                    debut_ts: debut,
                    fin_ts: pas[d[k].i + n - 1].ts,
                    depart_ts: debut,
                    cout_eur: d[k].cout_eur,
                    solaire_pct: d[k].solaire_pct,
                    ecretage_evite_wh: d[k].ecretage_evite_wh,
                })
            })
            .collect()
    }

    /// Préchauffage des Shorai commencé (`debut_ts <= maintenant < fin_ts`) : gardé tel quel
    /// jusqu'à sa fin, à la place de celui que le plan recalculé choisirait ce jour-là. Sans
    /// cela il s'arrêterait au recalcul suivant : `plan::plus_tard` choisit la fenêtre la plus
    /// tardive couverte par le PV, et celle qui démarre un quart d'heure plus tard ne l'est
    /// plus. Repris du plan précédent, sinon de `etat` (redémarrage), sinon du nouveau plan ;
    /// mémorisé dans `etat`.
    fn garder_prechauffage_commence<Tz: TimeZone>(&mut self, tz: &Tz, maintenant: i64, mut shorai: Vec<Fenetre>) -> anyhow::Result<Vec<Fenetre>> {
        if self.cfg.plan.shorai_prechauffage_w <= 0.0 {
            return Ok(shorai);
        }
        let en_cours = |f: &Fenetre| f.debut_ts <= maintenant && maintenant < f.fin_ts;
        let memorise: Option<Fenetre> = self.stockage.etat(ETAT_PRECHAUFFAGE)?.and_then(|s| serde_json::from_str(&s).ok());
        let commence = self
            .plan
            .as_ref()
            .and_then(|p| p.shorai.iter().find(|f| en_cours(f)).cloned())
            .or_else(|| memorise.clone().filter(|f| en_cours(f)))
            .or_else(|| shorai.iter().find(|f| en_cours(f)).cloned());
        let Some(f) = commence else { return Ok(shorai) };
        let jour = date_de(tz, f.debut_ts);
        shorai.retain(|x| date_de(tz, x.debut_ts) != jour);
        shorai.push(f.clone());
        shorai.sort_by_key(|x| x.debut_ts);
        if memorise.as_ref() != Some(&f) {
            self.stockage.ecrire_etat(ETAT_PRECHAUFFAGE, &serde_json::to_string(&f)?)?;
        }
        Ok(shorai)
    }

    /// Fenêtre de départ du lave-linge pour chaque jour local du plan : départs à partir de
    /// `lave_linge_debut_h`, cycle fini au plus tard à `lave_linge_fin_h`, rejoués sur le plan
    /// (chauffe-eau compris).
    fn fenetres_lave_linge<Tz: TimeZone>(&self, tz: &Tz, parametres: &Parametres, pas: &[Pas], soc0: f64, faite: usize, r: &Resultat) -> Vec<Fenetre> {
        let c = &self.cfg.plan;
        let profil = &c.lave_linge_profil_w;
        let chauffe: Vec<f64> = r.lignes.iter().map(|l| l.chauffe_w).collect();
        Self::candidats_par_jour(tz, pas, profil.len(), c.lave_linge_debut_h, c.lave_linge_fin_h)
            .values()
            .filter_map(|candidats| {
                let d = plan::departs(parametres, pas, soc0, faite, &chauffe, profil, candidats);
                let (a, m, z) = plan::fenetre(&d, c.lave_linge_marge_eur)?;
                Some(Fenetre {
                    debut_ts: pas[d[a].i].ts - QUART,
                    fin_ts: pas[d[z].i].ts,
                    depart_ts: pas[d[m].i].ts - QUART,
                    cout_eur: d[m].cout_eur,
                    solaire_pct: d[m].solaire_pct,
                    ecretage_evite_wh: d[m].ecretage_evite_wh,
                })
            })
            .collect()
    }

    fn parametres(&self, ch: &Chauffe) -> Parametres {
        let b = &self.cfg.batterie;
        Parametres {
            capacite_wh: b.capacite_kwh * 1000.0,
            reserve_pct: b.reserve_pct,
            cible_soir_pct: b.cible_soir_pct,
            charge_max_w: b.charge_max_w,
            rendement_charge: b.rendement_charge,
            rendement_decharge: b.rendement_decharge,
            eur_kwh: self.cfg.valeur.eur_kwh,
            usure_eur_kwh: self.cfg.valeur.usure_eur_kwh,
            chauffe_w: ch.puissance_w,
            chauffe_quarts: ch.quarts,
        }
    }

    /// À partir de 21:00 locale, archive la prévision et le plan du lendemain (une fois).
    pub fn archiver_lendemain<Tz: TimeZone>(&mut self, tz: &Tz, maintenant: i64) -> anyhow::Result<Option<String>> {
        if heure_locale(tz, maintenant) < 21 {
            return Ok(None);
        }
        let jour = date_de(tz, maintenant) + Duration::days(1);
        let cle = jour.format("%Y-%m-%d").to_string();
        if self.stockage.a_veille(&cle)? {
            return Ok(None);
        }
        let Some(prev) = self.prevision.clone() else { return Ok(None) };
        let (debut, fin) = bornes_jour(tz, jour);
        let idx: Vec<usize> = (0..prev.ts.len()).filter(|&i| prev.ts[i] > debut && prev.ts[i] <= fin).collect();
        if idx.len() < 90 {
            return Ok(None);
        }
        let mut series: Vec<(String, Vec<(i64, Bande)>)> = vec![
            ("pv".into(), idx.iter().map(|&i| (prev.ts[i], prev.pv[i])).collect()),
            ("conso".into(), idx.iter().map(|&i| (prev.ts[i], prev.conso[i])).collect()),
            ("talon".into(), idx.iter().map(|&i| (prev.ts[i], prev.talon[i])).collect()),
        ];
        for (id, v) in &prev.series {
            series.push((id.clone(), idx.iter().map(|&i| (prev.ts[i], Bande { p10: v[i], p50: v[i], p90: v[i] })).collect()));
        }
        for (id, v) in &series {
            self.stockage.archiver_veille(&cle, id, v)?;
        }
        if let Some(pl) = &self.plan {
            let lignes: Vec<&Ligne> = pl.resultat.lignes.iter().filter(|l| l.ts > debut && l.ts <= fin).collect();
            self.stockage.ecrire_etat(&format!("plan_veille:{cle}"), &serde_json::to_string(&lignes)?)?;
        }
        Ok(Some(cle))
    }

    /// Note du jour `jour` : prévision de la veille contre réel, PV (total et par champ,
    /// quarts d'heure de jour sans bridage) et consommation.
    pub fn noter<Tz: TimeZone>(&mut self, tz: &Tz, jour: NaiveDate) -> anyhow::Result<Vec<Qualite>> {
        let (debut, fin) = bornes_jour(tz, jour);
        let cle = jour.format("%Y-%m-%d").to_string();
        let soc = self.stockage.reels("soc", debut, fin)?;
        let bridage = self.cfg.batterie.soc_bridage_pct;
        let mut reels: Vec<(String, BTreeMap<i64, f64>, bool)> =
            vec![("pv".into(), self.pv_total(debut, fin)?, true), ("conso".into(), self.stockage.reels("conso", debut, fin)?, false)];
        for c in &self.cfg.champs {
            reels.push((c.id.clone(), self.stockage.reels(&c.id, debut, fin)?, true));
        }
        let mut notes = Vec::new();
        for (serie, reel, solaire) in reels {
            let veille = self.stockage.veille(&serie, debut, fin)?;
            let ecarts: Vec<(f64, f64)> = veille
                .iter()
                .filter_map(|(ts, b)| reel.get(ts).map(|r| (*ts, b.p50, *r)))
                .filter(|(ts, p, r)| !solaire || ((*p > 20.0 || *r > 20.0) && soc.get(ts).is_some_and(|s| *s < bridage)))
                .map(|(_, p, r)| (p, r))
                .collect();
            if ecarts.len() < 4 {
                continue;
            }
            let n = ecarts.len() as f64;
            notes.push(Qualite {
                jour: cle.clone(),
                serie,
                mae_w: ecarts.iter().map(|(p, r)| (p - r).abs()).sum::<f64>() / n,
                biais_w: ecarts.iter().map(|(p, r)| p - r).sum::<f64>() / n,
                quarts: ecarts.len(),
                prevue_kwh: ecarts.iter().map(|(p, _)| p).sum::<f64>() * 0.25 / 1000.0,
                reelle_kwh: ecarts.iter().map(|(_, r)| r).sum::<f64>() * 0.25 / 1000.0,
            });
        }
        self.stockage.ecrire_qualite(&notes)?;
        Ok(notes)
    }

    /// Compte rendu d'ombre du jour `jour`, sur données rejouées : ce qui s'est passé (chauffe
    /// réelle), le plan publié la veille et le meilleur plan possible (connaissance parfaite du
    /// jour), avec le même modèle de batterie. PV potentiel : réel, ou modèle avec la météo
    /// observée quand les chargeurs pouvaient être bridés.
    pub fn ombre<Tz: TimeZone>(&mut self, tz: &Tz, jour: NaiveDate) -> anyhow::Result<Option<Value>> {
        let (debut, fin) = bornes_jour(tz, jour);
        let cle = jour.format("%Y-%m-%d").to_string();
        let pv = self.pv_total(debut, fin)?;
        let conso = self.stockage.reels("conso", debut, fin)?;
        let soc = self.stockage.reels("soc", debut, fin)?;
        let id_ce = self.cfg.plan.chauffe_eau.clone();
        let ce = if id_ce.is_empty() { BTreeMap::new() } else { self.stockage.reels(&id_ce, debut, fin)? };
        let meteo = self.stockage.meteo_observee(debut, fin)?;
        let ts: Vec<i64> = conso
            .keys()
            .copied()
            .filter(|t| pv.contains_key(t) && soc.contains_key(t) && (id_ce.is_empty() || ce.contains_key(t)))
            .collect();
        if ts.len() < 90 {
            return Ok(None);
        }
        let (lat, lon) = (self.cfg.lieu.latitude, self.cfg.lieu.longitude);
        let bridage = self.cfg.batterie.soc_bridage_pct;
        let mut potentiel = Vec::new();
        let mut ecrete_estime = 0.0;
        for t in &ts {
            let reel = pv[t];
            let modele: f64 = meteo.get(t).map(|m| self.appris.modeles.iter().map(|mo| mo.puissance(m, lat, lon)).sum()).unwrap_or(reel);
            let x = if soc[t] >= bridage { reel.max(modele) } else { reel };
            ecrete_estime += (x - reel) * 0.25 / 1000.0;
            potentiel.push(x);
        }
        let chauffe_reelle: Vec<f64> = ts.iter().map(|t| ce.get(t).copied().unwrap_or(0.0)).collect();
        let non_diff: Vec<f64> = ts.iter().zip(&chauffe_reelle).map(|(t, c)| (conso[t] - c).max(0.0)).collect();
        let irradiance: Vec<f64> = ts.iter().map(|t| meteo.get(t).map_or(f64::INFINITY, |m| self.irradiance_site(m))).collect();
        // Seuils de la règle datés : chaque quart d'heure est jugé avec ceux en vigueur à son
        // début ; avant le premier document daté, sans seuils.
        let dates = self.stockage.seuils(debut, fin)?;
        let decharge = self.cfg.plan.chauffe_decharge_max_w;
        let seuils = |t: i64| {
            dates.iter().rev().find(|d| d.0 <= t - QUART).map_or(SeuilsQuart::SANS, |d| SeuilsQuart {
                soc_min_pct: d.1,
                irradiance_min_wm2: d.2,
                decharge_max_w: decharge,
            })
        };
        let pas = pas_du_plan(tz, &self.cfg, &ts, &potentiel, &non_diff, &irradiance, seuils);
        let mut ch = self.appris.chauffe.clone();
        let energie_reelle: f64 = chauffe_reelle.iter().sum::<f64>() * 0.25 / 1000.0;
        if ch.puissance_w > 0.0 {
            ch.quarts = (energie_reelle * 1000.0 / (ch.puissance_w * 0.25)).round() as usize;
        }
        let par = self.parametres(&ch);
        let soc0 = soc[&ts[0]];
        let reference = plan::simuler(&par, &pas, soc0, 0, &chauffe_reelle);
        let meilleur = plan::planifier(&par, &pas, soc0, 0);
        let publie: Option<Resultat> = self
            .stockage
            .etat(&format!("plan_veille:{cle}"))?
            .and_then(|s| serde_json::from_str::<Vec<Ligne>>(&s).ok())
            .map(|lignes| {
                let par_ts: BTreeMap<i64, f64> = lignes.iter().map(|l| (l.ts, l.chauffe_w)).collect();
                let c: Vec<f64> = ts.iter().map(|t| par_ts.get(t).copied().unwrap_or(0.0)).collect();
                plan::simuler(&par, &pas, soc0, 0, &c)
            });
        let seuil = 0.5 * ch.puissance_w.max(1.0);
        let accord = publie.as_ref().map(|p| {
            let ok = p.lignes.iter().zip(&chauffe_reelle).filter(|(l, r)| (l.chauffe_w > 0.0) == (**r >= seuil)).count();
            ok as f64 / ts.len() as f64 * 100.0
        });
        let eur = self.cfg.valeur.eur_kwh;
        let conso_kwh: f64 = ts.iter().map(|t| conso[t]).sum::<f64>() * 0.25 / 1000.0;
        let pv_kwh: f64 = ts.iter().map(|t| pv[t]).sum::<f64>() * 0.25 / 1000.0;
        let v = json!({
            "jour": cle,
            "quarts": ts.len(),
            "reference": resume(&reference),
            "meilleur": resume(&meilleur),
            "plan_publie": publie.as_ref().map(resume),
            "gain_maximal_eur": arrondi(reference.cout_eur - meilleur.cout_eur),
            "gain_plan_eur": publie.as_ref().map(|p| arrondi(reference.cout_eur - p.cout_eur)),
            "accord_chauffe_pct": accord.map(arrondi),
            // Seuils de la règle qui ont jugé le jour (vide : aucun document daté, sans seuils).
            "seuils_chauffe": dates.iter().map(|d| json!({"depuis_ts": d.0, "soc_min_pct": d.1, "irradiance_min_wm2": d.2})).collect::<Vec<_>>(),
            "energie": {
                "pv_reel_kwh": arrondi(pv_kwh),
                "pv_potentiel_kwh": arrondi(potentiel.iter().sum::<f64>() * 0.25 / 1000.0),
                "ecrete_estime_kwh": arrondi(ecrete_estime),
                "conso_kwh": arrondi(conso_kwh),
                "chauffe_kwh": arrondi(energie_reelle),
                "equivalent_reseau_eur": arrondi(conso_kwh * eur),
                "ecretage_eur": arrondi(ecrete_estime * eur),
            },
            "ts": ts,
            "soc_reel": ts.iter().map(|t| arrondi(soc[t])).collect::<Vec<_>>(),
            "chauffe_reelle_w": chauffe_reelle.iter().map(|x| arrondi(*x)).collect::<Vec<_>>(),
            "chauffe_meilleure_w": meilleur.lignes.iter().map(|l| arrondi(l.chauffe_w)).collect::<Vec<_>>(),
            "chauffe_publiee_w": publie.as_ref().map(|p| p.lignes.iter().map(|l| arrondi(l.chauffe_w)).collect::<Vec<_>>()),
        });
        self.stockage.ecrire_ombre(&cle, &v)?;
        Ok(Some(v))
    }

    // ── Sorties (API et MQTT) ───────────────────────────────────────────────────────────

    pub fn json_prevision(&self, passe_h: i64, maintenant: i64) -> anyhow::Result<Value> {
        let fin = fin_de_quart(maintenant);
        let debut = fin - passe_h.clamp(0, 14 * 24) * 3600;
        let pv = self.pv_total(debut, fin)?;
        let conso = self.stockage.reels("conso", debut, fin)?;
        let soc = self.stockage.reels("soc", debut, fin)?;
        let vpv = self.stockage.veille("pv", debut, fin)?;
        let vco = self.stockage.veille("conso", debut, fin)?;
        let ts: Vec<i64> = (1..=((fin - debut) / QUART)).map(|i| debut + i * QUART).collect();
        let val = |m: &BTreeMap<i64, f64>| ts.iter().map(|t| m.get(t).map_or(Value::Null, |x| arrondi(*x))).collect::<Vec<_>>();
        let ban = |m: &BTreeMap<i64, Bande>| {
            let v: Vec<Option<Bande>> = ts.iter().map(|t| m.get(t).copied()).collect();
            let f = |g: fn(&Bande) -> f64| v.iter().map(|b| b.as_ref().map_or(Value::Null, |b| arrondi(g(b)))).collect::<Vec<_>>();
            json!({"p10": f(|b| b.p10), "p50": f(|b| b.p50), "p90": f(|b| b.p90)})
        };
        let futur = self.prevision.as_ref().map(|p| {
            json!({
                "emise_ts": p.emise_ts, "ts": p.ts, "pv": bandes(&p.pv), "conso": bandes(&p.conso), "talon": bandes(&p.talon),
                "series": p.series.iter().map(|(k, v)| (k.clone(), v.iter().map(|x| arrondi(*x)).collect::<Vec<_>>())).collect::<BTreeMap<_, _>>(),
                "t2m": p.t2m.iter().map(|x| arrondi(*x)).collect::<Vec<_>>(), "bande_pv": p.bande_pv,
            })
        });
        Ok(json!({
            "pas_s": QUART,
            "futur": futur,
            "pieces": self.json_pieces(maintenant)?,
            "batteries": self.json_batteries(fin)?,
            "derives": self.json_surveillance("derives")?,
            "chauffage": self.chauffage,
            "passe": {"ts": ts, "pv_reel": val(&pv), "conso_reel": val(&conso), "soc": val(&soc), "pv_veille": ban(&vpv), "conso_veille": ban(&vco)},
            "noms": self.noms(),
        }))
    }

    /// Charge réelle des batteries, et ce qu'elles affichent au même quart d'heure.
    fn json_batteries(&self, fin: i64) -> anyhow::Result<Value> {
        let debut = fin - JOURS_JAUGE * 86_400;
        let (mut packs, mut charges) = (Vec::new(), Vec::new());
        let usure = self.json_surveillance("usure")?;
        for p in &self.cfg.packs {
            let lire = |m: &str| self.stockage.reels(&format!("{}:{m}", p.id), debut, fin);
            let charge = jauge::compter(p, &lire("a")?, &lire("v")?).filter(|c| fin - c.ts <= 3600);
            let sure = charge.filter(|c| c.marge <= jauge::MARGE_MAX);
            packs.push(json!({
                "id": p.id, "nom": p.nom, "capacite_ah": p.capacite_ah,
                "charge_pct": sure.map(|c| arrondi(c.pct)), "marge_pct": sure.map(|c| arrondi(c.marge)),
                "affichee_pct": lire("pct")?.pop_last().map(|x| arrondi(x.1)),
                "pleine_ts": charge.and_then(|c| c.pleine_ts), "repere_ts": charge.and_then(|c| c.repere_ts),
                "usure": usure[&p.id]["usure"], "faible": usure[&p.id]["faible"],
            }));
            charges.push((p.capacite_ah, sure));
        }
        let ensemble = jauge::ensemble(&charges);
        Ok(json!({
            "charge_pct": ensemble.map(|x| arrondi(x.0)), "marge_pct": ensemble.map(|x| arrondi(x.1)),
            "affichee_pct": self.stockage.reels("soc", fin - 3600, fin)?.pop_last().map(|x| arrondi(x.1)),
            "packs": packs,
        }))
    }

    /// Pièces : dernière mesure, 24 h à venir heure par heure, et qualité des prévisions passées.
    fn json_pieces(&self, maintenant: i64) -> anyhow::Result<Vec<Value>> {
        let fin = fin_de_quart(maintenant);
        let meteo = self.stockage.meteo_observee(fin - 4 * 86_400, fin + 2 * 86_400)?;
        let mut v = Vec::new();
        for p in &self.cfg.pieces {
            let derniere = self.stockage.reels(&p.id, fin - 86_400, fin)?.pop_last();
            let modele = self.appris.pieces.iter().find(|m| m.id == p.id);
            let points = modele.zip(derniere).map(|(m, d)| pieces::prevoir(m, d, &meteo, maintenant)).unwrap_or_default();
            let extreme = |x: Option<&pieces::Point>| x.map(|x| json!({"ts": x.ts, "c": arrondi(x.c)}));
            v.push(json!({
                "id": p.id, "nom": p.nom,
                "mesure": derniere.map(|(ts, c)| json!({"ts": ts, "c": arrondi(c)})),
                "ts": points.iter().map(|x| x.ts).collect::<Vec<_>>(),
                "c": points.iter().map(|x| arrondi(x.c)).collect::<Vec<_>>(),
                "marge": points.iter().map(|x| arrondi(x.marge)).collect::<Vec<_>>(),
                "min": extreme(points.iter().min_by(|a, b| a.c.total_cmp(&b.c))),
                "max": extreme(points.iter().max_by(|a, b| a.c.total_cmp(&b.c))),
                "erreur_24h_c": modele.and_then(|m| m.erreur_24h).map(arrondi),
                "erreur_hier_c": modele.and_then(|m| m.erreur_hier).map(arrondi),
            }));
        }
        Ok(v)
    }

    fn noms(&self) -> BTreeMap<String, String> {
        let mut n: BTreeMap<String, String> = self.cfg.champs.iter().map(|c| (c.id.clone(), c.nom.clone())).collect();
        n.extend(self.cfg.consommation.pilotees.iter().map(|p| (p.id.clone(), p.nom.clone())));
        n
    }

    pub fn json_plan(&self) -> Value {
        let Some(p) = &self.plan else { return json!({"plan": null}) };
        let r = &p.resultat;
        let col = |f: fn(&Ligne) -> f64| r.lignes.iter().map(|l| arrondi(f(l))).collect::<Vec<_>>();
        json!({
            "emis_ts": p.emis_ts,
            "soc0": arrondi(p.soc0),
            "chauffe_faite_quarts": p.chauffe_faite_quarts,
            "parametres": p.parametres,
            "heure_soir": self.cfg.batterie.heure_soir,
            "resume": resume(r),
            "ts": r.lignes.iter().map(|l| l.ts).collect::<Vec<_>>(),
            "pv_w": col(|l| l.pv_w),
            "conso_w": col(|l| l.conso_w),
            "chauffe_w": col(|l| l.chauffe_w),
            "batterie_w": col(|l| l.batterie_w),
            "soc_pct": col(|l| l.soc_pct),
            "ecrete_w": col(|l| l.ecrete_w),
            "ecretage_evite_w": col(|l| l.ecretage_evite_w),
            "etat": r.lignes.iter().map(|l| l.etat.clone()).collect::<Vec<_>>(),
            "lave_linge": p.lave_linge,
            "shorai": p.shorai,
            "seuils_chauffe": self.seuils,
            "chauffe_libre": self.fenetres_libres().iter().map(|(d, f)| json!({"debut_ts": d, "fin_ts": f})).collect::<Vec<_>>(),
        })
    }

    /// Plan du jour (publié la veille) à côté de la chauffe et du SOC réels, et comptes rendus.
    pub fn json_ombre<Tz: TimeZone>(&self, tz: &Tz, jours: usize, maintenant: i64) -> anyhow::Result<Value> {
        let aujourd_hui = date_de(tz, maintenant);
        let (debut, _) = bornes_jour(tz, aujourd_hui);
        let cle = aujourd_hui.format("%Y-%m-%d").to_string();
        let lignes: Vec<Ligne> =
            self.stockage.etat(&format!("plan_veille:{cle}"))?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let soc = self.stockage.reels("soc", debut, maintenant)?;
        let ce = if self.cfg.plan.chauffe_eau.is_empty() {
            BTreeMap::new()
        } else {
            self.stockage.reels(&self.cfg.plan.chauffe_eau, debut, maintenant)?
        };
        Ok(json!({
            "aujourdhui": {
                "jour": cle,
                "ts": lignes.iter().map(|l| l.ts).collect::<Vec<_>>(),
                "chauffe_plan_w": lignes.iter().map(|l| arrondi(l.chauffe_w)).collect::<Vec<_>>(),
                "soc_plan": lignes.iter().map(|l| arrondi(l.soc_pct)).collect::<Vec<_>>(),
                "chauffe_reelle_w": lignes.iter().map(|l| ce.get(&l.ts).map_or(Value::Null, |x| arrondi(*x))).collect::<Vec<_>>(),
                "soc_reel": lignes.iter().map(|l| soc.get(&l.ts).map_or(Value::Null, |x| arrondi(*x))).collect::<Vec<_>>(),
            },
            "jours": self.stockage.ombres(jours.clamp(1, 60))?,
        }))
    }

    pub fn json_qualite(&self, jours: usize) -> anyhow::Result<Value> {
        Ok(json!({"notes": self.stockage.qualite(jours.clamp(1, 90))?, "noms": self.noms()}))
    }

    pub fn json_etat(&self) -> anyhow::Result<Value> {
        let a = &self.appris;
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "demarrage_ts": self.demarrage_ts,
            "derniere_collecte_ts": self.derniere_collecte_ts,
            "derniere_meteo_ts": self.derniere_meteo_ts,
            "dernier_observe_ts": self.stockage.dernier_observe()?,
            "desaccord_modeles_pct": self.desaccords.iter().map(|(j, d)| (j.to_string(), json!(arrondi(d * 100.0)))).collect::<serde_json::Map<_, _>>(),
            "derniere_prevision_ts": self.prevision.as_ref().map(|p| p.emise_ts),
            "dernier_plan_ts": self.plan.as_ref().map(|p| p.emis_ts),
            "recale_ts": a.recale_ts,
            "historique_depuis_ts": self.stockage.premier_reel()?,
            "jours_prevision_veille": self.stockage.jours_veille()?,
            "modeles": a.modeles.iter().map(|m| json!({
                "id": m.id, "k": arrondi(m.k), "inclinaison": m.orientation.inclinaison, "azimut": m.orientation.azimut,
                "orientation_source": m.orientation_source, "points": m.points, "erreur_relative_pct": arrondi(m.erreur_relative * 100.0),
                "rapport": m.rapport, "puissance_max_w": m.puissance_max_w,
                "horizon": m.horizon.profil().iter().map(|(a, h)| json!({"azimut": a, "hauteur": h})).collect::<Vec<_>>(),
                "horizon_cases_jugees": m.horizon.jugees, "horizon_diffus": arrondi(m.horizon.diffus),
            })).collect::<Vec<_>>(),
            "profils_jours": a.talon.as_ref().map(|p| p.jours),
            "dh_moyens": arrondi(a.dh_moyens),
            "chauffe": a.chauffe,
            "rapport_veille_pv": a.rapport_veille_pv,
            "seuils_chauffe": self.seuils,
            "derniere_erreur": self.derniere_erreur.as_ref().map(|(t, e)| json!({"ts": t, "message": e})),
            "noms": self.noms(),
        }))
    }

    /// Message MQTT retenu `santuario/plan/prevision` : 48 h, P50 et bandes du PV et de la
    /// consommation, en tableaux.
    pub fn message_prevision(&self) -> Option<String> {
        let p = self.prevision.as_ref()?;
        Some(
            json!({"schema": "santuario.prevision/1", "emise_ts": p.emise_ts, "debut_ts": p.ts.first(), "pas_s": QUART,
                   "pv": bandes(&p.pv), "conso": bandes(&p.conso), "bande_pv": p.bande_pv})
            .to_string(),
        )
    }

    /// Message MQTT retenu `santuario/plan/energie` : plan en ombre (aucune commande).
    pub fn message_plan(&self) -> Option<String> {
        self.plan.as_ref()?;
        let mut v = self.json_plan();
        v["schema"] = json!("santuario.plan/1");
        v["mode"] = json!("ombre");
        Some(v.to_string())
    }

    /// Message MQTT retenu `santuario/plan/chauffe-eau` (schéma `santuario.plan.appareil/1`) :
    /// créneaux de chauffe du plan courant, lus par le bloc `Plan` de home-rules. Un jour où le
    /// plan ne place pas toute la chauffe due, un seul créneau `libre` (puissance 0) couvre le
    /// reste de la fenêtre de chauffe : la règle seule y décide. Rien tant que le plan ne contient
    /// pas de chauffe-eau (puissance non apprise ou série absente).
    pub fn message_plan_chauffe_eau(&self) -> Option<String> {
        let p = self.plan.as_ref()?;
        if self.cfg.plan.chauffe_eau.is_empty() || p.parametres.chauffe_w <= 0.0 {
            return None;
        }
        let l = &p.resultat.lignes;
        let (premier, dernier) = (l.first()?, l.last()?);
        let libres = self.fenetres_libres();
        let borne = |c: &Value, k: &str| c[k].as_i64().unwrap_or(0);
        let mut cr: Vec<Value> = creneaux(l)
            .into_iter()
            .filter(|c| !libres.iter().any(|(d, f)| borne(c, "debut_ts") < *f && *d < borne(c, "fin_ts")))
            .collect();
        cr.extend(libres.iter().map(|(d, f)| json!({"debut_ts": d, "fin_ts": f, "puissance_w": 0.0, "ecretage_evite_wh": 0.0, "libre": true})));
        cr.sort_by_key(|c| borne(c, "debut_ts"));
        Some(
            json!({
                "schema": SCHEMA_PLAN_APPAREIL, "appareil": "chauffe-eau", "emis_ts": p.emis_ts, "pas_s": QUART,
                "debut_ts": premier.ts - QUART, "fin_ts": dernier.ts,
                "chauffe_quarts": p.parametres.chauffe_quarts, "chauffe_faite_quarts": p.chauffe_faite_quarts,
                "creneaux": cr,
            })
            .to_string(),
        )
    }

    /// Message MQTT retenu `santuario/plan/lave-linge` (schéma `santuario.plan.appareil/1`,
    /// `nature` « depart ») : créneaux = fenêtres de départ conseillées (et non de marche), une
    /// par jour local de l'horizon, avec le meilleur départ ; énergie et durée du cycle. Rien
    /// sans profil de cycle configuré.
    pub fn message_plan_lave_linge(&self) -> Option<String> {
        let p = self.plan.as_ref()?;
        let profil = &self.cfg.plan.lave_linge_profil_w;
        if profil.is_empty() {
            return None;
        }
        let l = &p.resultat.lignes;
        let (premier, dernier) = (l.first()?, l.last()?);
        let pic = profil.iter().copied().fold(0.0, f64::max);
        let creneaux: Vec<Value> = p
            .lave_linge
            .iter()
            .map(|f| {
                json!({
                    "debut_ts": f.debut_ts, "fin_ts": f.fin_ts, "puissance_w": arrondi(pic), "depart_ts": f.depart_ts,
                    "cout_eur": (f.cout_eur * 1000.0).round() / 1000.0, "solaire_pct": arrondi(f.solaire_pct),
                    "ecretage_evite_wh": arrondi(f.ecretage_evite_wh),
                })
            })
            .collect();
        Some(
            json!({
                "schema": SCHEMA_PLAN_APPAREIL, "appareil": "lave-linge", "nature": "depart", "emis_ts": p.emis_ts, "pas_s": QUART,
                "debut_ts": premier.ts - QUART, "fin_ts": dernier.ts,
                "cycle_wh": arrondi(profil.iter().sum::<f64>() * 0.25), "cycle_duree_s": profil.len() as i64 * QUART,
                "creneaux": creneaux,
            })
            .to_string(),
        )
    }

    /// Message MQTT retenu `santuario/plan/shorai` (schéma `santuario.plan.appareil/1`, `nature`
    /// « prechauffage ») : créneaux de préchauffage des Shorai, au plus un par jour local de
    /// l'horizon, avec la puissance ajoutée, le coût pour le plan, la part solaire et le PV
    /// qu'ils évitent d'écrêter. Publié même sans créneau (plan valide, pas de préchauffage) ;
    /// rien sans puissance de préchauffage configurée.
    pub fn message_plan_shorai(&self) -> Option<String> {
        let p = self.plan.as_ref()?;
        let c = &self.cfg.plan;
        if c.shorai_prechauffage_w <= 0.0 {
            return None;
        }
        let l = &p.resultat.lignes;
        let (premier, dernier) = (l.first()?, l.last()?);
        let creneaux: Vec<Value> = p
            .shorai
            .iter()
            .map(|f| {
                json!({
                    "debut_ts": f.debut_ts, "fin_ts": f.fin_ts, "puissance_w": arrondi(c.shorai_prechauffage_w),
                    "cout_eur": (f.cout_eur * 1000.0).round() / 1000.0, "solaire_pct": arrondi(f.solaire_pct),
                    "ecretage_evite_wh": arrondi(f.ecretage_evite_wh),
                })
            })
            .collect();
        Some(
            json!({
                "schema": SCHEMA_PLAN_APPAREIL, "appareil": "shorai", "nature": "prechauffage", "emis_ts": p.emis_ts, "pas_s": QUART,
                "debut_ts": premier.ts - QUART, "fin_ts": dernier.ts,
                "duree_s": i64::from(c.shorai_prechauffage_quarts) * QUART,
                "creneaux": creneaux,
            })
            .to_string(),
        )
    }

    pub fn purger<Tz: TimeZone>(&mut self, tz: &Tz, maintenant: i64) -> anyhow::Result<usize> {
        let avant = maintenant - i64::from(self.cfg.stockage.retention_jours) * 86_400;
        let jour = date_de(tz, avant).format("%Y-%m-%d").to_string();
        self.stockage.purger(avant, &jour)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::soleil;

    fn config() -> Config {
        let texte = include_str!("../config.example.toml").replace("latitude = 0.0", "latitude = 45.0").replace("longitude = 0.0", "longitude = 7.0");
        let c: Config = toml::from_str(&texte).unwrap();
        c.valider().unwrap();
        c
    }

    /// Trois jours synthétiques : ciel clair, PV = 5 × irradiance dans le plan de chaque champ
    /// (orientation de la configuration, sinon plein sud 30°),
    /// consommation 600 W + chauffe-eau 2 kW de 13:00 à 15:00 + Shorai 400 W, SOC 80 %.
    fn remplir(c: &mut Coeur, debut: i64, jours: i64) {
        let o = soleil::Orientation { inclinaison: 30.0, azimut: 0.0 };
        let mut meteo = Vec::new();
        let mut series: BTreeMap<String, BTreeMap<i64, f64>> = BTreeMap::new();
        for i in 1..=(jours * 96 + 2 * 96) {
            let ts = debut + i * QUART;
            let p = soleil::position((ts - QUART / 2) as f64, 45.0, 7.0);
            let cz = p.zenith.to_radians().cos().max(0.0);
            let dni = if cz > 0.05 { 800.0 * cz.powf(0.3) } else { 0.0 };
            let m = PasMeteo { ts, ghi: dni * cz + 80.0 * cz, dni, dhi: 80.0 * cz, t2m: 8.0, vent: 1.0 };
            meteo.push(m);
            if i > jours * 96 {
                continue; // météo prévue seulement
            }
            for ch in &c.cfg.champs {
                let poa = modele::irradiance(&m, ch.orientation().unwrap_or(o), 45.0, 7.0, &modele::Horizon::default());
                series.entry(ch.id.clone()).or_default().insert(ts, 5.0 * poa);
            }
            let h = ((ts - QUART).rem_euclid(86_400)) / 3600; // UTC ; le fuseau des tests est UTC
            let ce = if (13..15).contains(&h) { 2000.0 } else { 0.0 };
            series.entry("conso:chauffe-eau".into()).or_default().insert(ts, ce);
            series.entry("conso:shorai".into()).or_default().insert(ts, 400.0);
            series.entry("conso".into()).or_default().insert(ts, 600.0 + ce + 400.0);
            series.entry("soc".into()).or_default().insert(ts, 80.0);
        }
        for (id, v) in &series {
            c.stocker_reels(id, v).unwrap();
        }
        c.stocker_meteo(&meteo, debut).unwrap();
    }

    #[test]
    fn fourchette_selon_l_accord_des_modeles() {
        let tz = chrono::Utc;
        let jour = |k: i64, x: f64, n: i64| (1..=n).map(move |i| (k * 86_400 + i * QUART, x));
        // Jour 0 : 100 et 110 ; jour 1 : 50 et 150 ; jour 2 : un seul modèle le couvre en entier.
        let a: BTreeMap<i64, f64> = jour(0, 100.0, 96).chain(jour(1, 50.0, 96)).chain(jour(2, 80.0, 96)).collect();
        let b: BTreeMap<i64, f64> = jour(0, 110.0, 96).chain(jour(1, 150.0, 96)).chain(jour(2, 80.0, 20)).collect();
        let d = desaccords(&tz, &[a, b]);
        let v: Vec<f64> = d.values().copied().collect();
        assert!(v.len() == 2 && (v[0] - 5.0 / 105.0).abs() < 1e-9 && (v[1] - 0.5).abs() < 1e-9, "{d:?}");
        let (serree, large, inconnue) = (fourchette(Some(v[0])), fourchette(Some(v[1])), fourchette(None));
        assert!(serree.p10 > 0.8 && serree.p90 < 1.2, "{serree:?}");
        assert!(large.p10 < 0.3 && large.p10 >= 0.2 && large.p90 > 1.5, "{large:?}");
        assert!(inconnue.p10 < serree.p10 && inconnue.p90 > serree.p90 && inconnue.p10 > large.p10, "{inconnue:?}");
        assert!(desaccords(&tz, &[jour(0, 0.0, 96).collect(), jour(0, 0.0, 96).collect()]).is_empty(), "pas de soleil : rien à comparer");
    }

    /// Sans la météo de l'année, rien n'est annoncé ; elle se demande une fois, puis tous les trente jours.
    #[test]
    fn et_si_attend_la_meteo_de_l_annee() {
        let tz = chrono::FixedOffset::east_opt(3600).unwrap();
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), 0);
        assert_eq!(c.json_et_si(&tz, 7.0, 0.0, 100.0, None).unwrap()["pret"], json!(false));
        let t = 1_798_900_000;
        let (debut, fin) = c.annee_a_lire(t).unwrap();
        assert_eq!((fin - debut).num_days(), 364);
        assert!(c.annee_a_lire(t + 3600).is_none() && c.annee_a_lire(t + 7 * 3600).is_some());
        let m: Vec<PasMeteo> = (0..365 * 96).map(|i| PasMeteo { ts: t - (365 * 96 - i) * QUART, ghi: 0.0, dni: 0.0, dhi: 0.0, t2m: 10.0, vent: 1.0 }).collect();
        assert!(c.stocker_annee(&m[..100], t).is_err());
        assert_eq!(c.stocker_annee(&m, t).unwrap(), 365 * 96);
        assert!(c.annee_a_lire(t + 29 * 86_400).is_none() && c.annee_a_lire(t + 31 * 86_400).is_some());
    }

    #[test]
    fn prevision_avec_la_fourchette_des_modeles() {
        let tz = chrono::Utc;
        let debut = 1_797_984_000 - 3 * 86_400;
        let t = debut + 3 * 86_400 + 60;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), debut);
        remplir(&mut c, debut, 3);
        c.recaler(&tz, t).unwrap();
        c.prevoir(&tz, t).unwrap();
        assert_eq!(c.prevision.as_ref().unwrap().bande_pv, "modele", "sans désaccord connu, comme avant");
        let pas: Vec<PasMeteo> = c.stockage.meteo(debut, t + 3 * 86_400).unwrap().into_values().collect();
        let globaux = vec![pas.iter().map(|p| (p.ts, p.ghi)).collect(), pas.iter().map(|p| (p.ts, p.ghi * 1.2)).collect()];
        c.stocker_ciel(&tz, &Ciel { pas, globaux }, t).unwrap();
        c.prevoir(&tz, t).unwrap();
        let p = c.prevision.as_ref().unwrap();
        let f = fourchette(Some(1.0 / 11.0));
        let midi = p.pv.iter().max_by(|a, b| a.p50.total_cmp(&b.p50)).unwrap();
        assert!(p.bande_pv == "accord" && midi.p50 > 1000.0, "{midi:?}");
        assert!((midi.p10 / midi.p50 - f.p10).abs() < 1e-6 && (midi.p90 / midi.p50 - f.p90).abs() < 1e-6, "{midi:?} {f:?}");
        // Le satellite est relu toutes les trois heures, un jour en arrière.
        let j = |ts: i64| chrono::DateTime::from_timestamp(ts, 0).unwrap().date_naive();
        assert_eq!(c.observe_a_lire(t), Some(j(t - JOURS_RECALAGE * 86_400)));
        c.stocker_observe(&[Rayonnement { ts: t - 60, ghi: 0.0, dni: 0.0, dhi: 0.0 }]).unwrap();
        assert_eq!(c.observe_a_lire(t + 3600), None);
        assert_eq!(c.observe_a_lire(t + 4 * 3600), Some(j(t - 60 - 86_400)));
    }

    #[test]
    fn pieces_apprises_et_prevues() {
        let tz = chrono::Utc;
        let (debut, jours) = (1_790_000_000 / 86_400 * 86_400, 9);
        let maintenant = debut + jours * 86_400 + 600;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), maintenant);
        assert_eq!(c.pieces_a_lire(maintenant)[0].2, JOURS_RECALAGE * 24 + 5, "premier passage : tout l'historique");
        remplir(&mut c, debut, jours);
        // Dehors qui change d'un jour à l'autre ; la chambre le suit de loin, avec 6 °C de plus.
        let meteo: Vec<PasMeteo> = c
            .stockage
            .meteo(debut, debut + 12 * 86_400)
            .unwrap()
            .into_values()
            .map(|m| PasMeteo { t2m: 8.0 + 4.0 * ((m.ts - debut) as f64 / 200_000.0).sin(), ..m })
            .collect();
        c.stocker_meteo(&meteo, maintenant).unwrap();
        let chambre = c.cfg.pieces[0].id.clone();
        let reel = meteo.iter().filter(|m| m.ts <= debut + jours * 86_400).map(|m| (m.ts, 6.0 + m.t2m)).collect();
        c.stocker_reels(&chambre, &reel).unwrap();
        c.recaler(&tz, maintenant).unwrap();
        let p = c.json_prevision(1, maintenant).unwrap()["pieces"].clone();
        let (ch, autre) = (&p[0], &p[1]);
        assert_eq!((ch["id"].as_str(), ch["c"].as_array().unwrap().len()), (Some(chambre.as_str()), 24));
        assert!(ch["erreur_24h_c"].as_f64().unwrap() < ch["erreur_hier_c"].as_f64().unwrap(), "{ch}");
        assert!(ch["min"]["c"].as_f64() <= ch["max"]["c"].as_f64());
        assert!(autre["mesure"].is_null() && autre["ts"].as_array().unwrap().is_empty(), "pièce sans relevé : rien d'annoncé");
        assert_eq!(c.pieces_a_lire(maintenant)[0].2, 5);
    }

    #[test]
    fn plan_de_chauffage_simule() {
        let (tz, debut, jours) = (chrono::Utc, 1_790_000_000 / 86_400 * 86_400, 4);
        let maintenant = debut + jours * 86_400 + 600;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), maintenant);
        remplir(&mut c, debut, jours);
        c.recaler(&tz, maintenant).unwrap();
        c.prevoir(&tz, maintenant).unwrap();
        c.planifier(&tz, maintenant, 50.0).unwrap();
        // Rien de connu : pièces comptées occupées en permanence, aucune économie annoncée en degrés ni en énergie.
        let p = c.json_prevision(1, maintenant).unwrap()["chauffage"].clone();
        assert_eq!((p["simulation"].as_bool(), p["ts"].as_array().unwrap().len(), p["actuel_w"].as_f64()), (Some(true), 24, Some(400.0)), "{p}");
        assert!(p["pieces"][0]["effet_c"].is_null() && p["pieces"][0]["degre_kwh"].is_null() && p["pieces"][0]["ecart_vide_c"].is_null(), "{p}");
        assert!(p["pieces"][0]["gain_kwh"].as_f64().unwrap().abs() < 0.3, "{p}");
        // Chambre 2 occupée de 10 h à 16 h : moins de kWh pour la même température à ces heures.
        let heures: [bool; 24] = std::array::from_fn(|h| (10..16).contains(&h));
        let connues = json!({"etage-3-chambre-2": {"effet": {"c": 3.0, "marge": 0.6}, "presence": [heures, 8]}});
        c.stockage.ecrire_etat("chauffees", &connues.to_string()).unwrap();
        let p = c.json_chauffage(&tz, maintenant).unwrap();
        let ch = &p["pieces"][1];
        let n = |k: &str| ch[k].as_f64().unwrap();
        assert!(n("gain_bas_kwh") <= n("gain_kwh") && n("gain_kwh") <= n("gain_haut_kwh") && n("gain_kwh") > 0.3, "{ch}");
        assert!(n("ecart_occupee_c") >= 0.0 && n("ecart_vide_c") < 0.0 && n("degre_kwh") == 2.0, "{ch}");
        assert!(p["kwh"].as_f64() < p["actuel_kwh"].as_f64());
        // Les deux pièces ensemble restent sous le budget de l'unité extérieure.
        assert!((0..24).all(|h| (0..2).map(|i| p["pieces"][i]["w"][h].as_f64().unwrap()).sum::<f64>() <= 900.0));
    }

    #[test]
    fn charge_reelle_des_batteries() {
        let maintenant = 1_790_000_000 / 86_400 * 86_400 + 600;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), maintenant);
        let fin = fin_de_quart(maintenant);
        let vide = c.json_prevision(1, maintenant).unwrap()["batteries"].clone();
        assert!(vide["charge_pct"].is_null() && vide["packs"].as_array().unwrap().len() == 3, "{vide}");
        // Pleines il y a douze heures, puis un dixième de leur capacité ressorti ; les BMS disent encore 99 %.
        let packs: Vec<(String, f64)> = c.cfg.packs.iter().map(|p| (p.id.clone(), p.capacite_ah)).collect();
        for (id, cap) in packs {
            let serie = |f: &dyn Fn(i64) -> f64| (0..48).map(|k| (fin - (47 - k) * QUART, f(k))).collect::<BTreeMap<_, _>>();
            c.stocker_reels(&format!("{id}:a"), &serie(&|k| if k < 8 { 0.0 } else { -cap / 100.0 })).unwrap();
            c.stocker_reels(&format!("{id}:v"), &serie(&|k| if k < 8 { 3.46 } else { 3.31 })).unwrap();
            c.stocker_reels(&format!("{id}:pct"), &serie(&|_| 99.0)).unwrap();
        }
        let b = c.json_prevision(1, maintenant).unwrap()["batteries"].clone();
        assert!((b["charge_pct"].as_f64().unwrap() - 89.5).abs() < 1.0 && b["marge_pct"].as_f64().unwrap() < 2.0, "{b}");
        assert_eq!((b["packs"][0]["affichee_pct"].as_f64(), b["packs"][0]["pleine_ts"].as_i64()), (Some(99.0), Some(fin - 40 * QUART)));
    }

    #[test]
    fn jours_sombres_sans_effet_sur_le_besoin_appris() {
        // Relevé du 20/12 au 01/01 (kWh par jour) : la médiane de tous les jours valait 0,3 kWh, soit
        // un seul quart d'heure de chauffe par jour dans le plan.
        let jours = [0.2, 0.9, 3.6, 3.2, 2.3, 4.7, 0.1, 0.3, 0.1, 0.0, 0.3, 0.3, 0.0];
        assert_eq!(besoin_chauffe(jours.into_iter(), 0.32), 3.6);
        // Plus aucune vraie chauffe sur la période : besoin appris gardé, sinon celui par défaut.
        assert_eq!(besoin_chauffe([0.1, 0.3].into_iter(), 3.4), 3.4);
        assert_eq!(besoin_chauffe([0.1, 0.3].into_iter(), 0.32), CHAUFFE_DEFAUT_KWH);

        // Chaîne complète : trois jours de chauffe de 4 kWh, puis dix-sept jours sans chauffe.
        let tz = chrono::Utc;
        let debut = 1_797_984_000 - 3 * 86_400;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), debut);
        remplir(&mut c, debut, 3);
        c.recaler(&tz, debut + 3 * 86_400 + 60).unwrap();
        let appris = c.appris.chauffe.clone();
        assert_eq!((appris.quarts, appris.puissance_w), (8, 2000.0));
        let veille: BTreeMap<i64, f64> = (1..=17 * 96).map(|i| (debut + 3 * 86_400 + i * QUART, 12.0)).collect();
        c.stocker_reels("conso:chauffe-eau", &veille).unwrap();
        for j in [7, 20] {
            c.recaler(&tz, debut + j * 86_400 + 60).unwrap();
            assert_eq!((c.appris.chauffe.quarts, c.appris.chauffe.puissance_w), (8, 2000.0), "{j} jours : {:?}", c.appris.chauffe);
        }
    }

    #[test]
    fn prechauffage_commence_garde_jusqu_a_sa_fin() {
        let tz = chrono::Utc;
        let debut = 1_797_984_000 - 3 * 86_400;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), debut);
        remplir(&mut c, debut, 3);
        let t0 = debut + 3 * 86_400 + 60;
        c.recaler(&tz, t0).unwrap();
        // SOC de départ : celui que le plan précédent prévoyait à cet instant.
        let replanifier = |c: &mut Coeur, t: i64| {
            let soc = c.plan.as_ref().and_then(|p| p.resultat.lignes.iter().find(|l| l.ts > t)).map_or(50.0, |l| l.soc_pct);
            c.prevoir(&tz, t).unwrap();
            c.planifier(&tz, t, soc).unwrap();
            c.plan.as_ref().unwrap().shorai.clone()
        };
        let f = replanifier(&mut c, t0)[0].clone();
        // Commencé, puis un quart et une heure plus tard : la même fenêtre, jusqu'à sa fin.
        for t in [f.debut_ts + 60, f.debut_ts + QUART + 60, f.debut_ts + 4 * QUART + 60] {
            assert_eq!(replanifier(&mut c, t)[0], f, "{} min après le début", (t - f.debut_ts) / 60);
        }
        // Après un redémarrage (plan perdu) : relue dans `etat`.
        c.plan = None;
        assert_eq!(replanifier(&mut c, f.debut_ts + 5 * QUART + 60)[0], f);
        // Finie : plus gardée.
        assert!(replanifier(&mut c, f.fin_ts + 60).iter().all(|x| x.debut_ts != f.debut_ts));
    }

    #[test]
    fn chaine_complete_sur_donnees_synthetiques() {
        let tz = chrono::Utc;
        let debut = 1_797_984_000 - 3 * 86_400; // 20/12 00:00 UTC
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), debut);
        remplir(&mut c, debut, 3);
        let maintenant = debut + 3 * 86_400 + 60;
        c.recaler(&tz, maintenant).unwrap();
        assert_eq!(c.appris.modeles.len(), 5);
        let m = &c.appris.modeles[0];
        assert!(m.erreur_relative < 0.05, "{m:?}");
        assert_eq!(c.appris.chauffe.puissance_w, 2000.0);
        assert_eq!(c.appris.chauffe.quarts, 8, "{:?}", c.appris.chauffe);
        c.prevoir(&tz, maintenant).unwrap();
        let p = c.prevision.as_ref().unwrap();
        assert_eq!(p.ts.len(), 192);
        // Consommation prévue : talon 600 + Shorai 400 la nuit.
        assert!((p.conso[0].p50 - 1000.0).abs() < 1.0, "{:?}", p.conso[0]);
        let midi = p.ts.iter().position(|t| t.rem_euclid(86_400) == 12 * 3600).unwrap();
        assert!(p.pv[midi].p50 > 5000.0, "{:?}", p.pv[midi]);
        // Seuils SOC et irradiance de la règle neutres ici (ils ont leur propre test) : la
        // chaîne doit placer toute la chauffe de chaque jour.
        c.recevoir_seuils(br#"{"soc_min_pct":0,"irradiance_min_wm2":0}"#, maintenant).unwrap();
        c.planifier(&tz, maintenant, 50.0).unwrap();
        let r = &c.plan.as_ref().unwrap().resultat;
        assert_eq!(r.lignes.len(), 192);
        let jour = |l: &Ligne| (l.ts - QUART).rem_euclid(86_400) / 3600;
        let diag: Vec<(i64, i64, i64, f64)> =
            r.lignes.iter().step_by(4).map(|l| (l.ts / 86_400 % 10, jour(l), l.pv_w as i64, (l.soc_pct * 10.0).round() / 10.0)).collect();
        assert_eq!(r.chauffe_manquante, 0, "{:?}\n{diag:?}", r.lignes.iter().map(|l| l.chauffe_w).sum::<f64>());
        let marche: Vec<i64> = r.lignes.iter().filter(|l| l.chauffe_w > 0.0).map(|l| (l.ts - QUART).rem_euclid(86_400) / 3600).collect();
        assert!(marche.iter().all(|h| (8..18).contains(h)), "{marche:?}");
        assert!(c.message_plan().unwrap().contains("\"mode\":\"ombre\""));
        assert!(c.message_prevision().unwrap().contains("santuario.prevision/1"));
        // Plan du chauffe-eau : créneaux = quarts d'heure de chauffe du plan, bornes au quart.
        let ce: Value = serde_json::from_str(&c.message_plan_chauffe_eau().unwrap()).unwrap();
        assert_eq!(ce["schema"], SCHEMA_PLAN_APPAREIL);
        assert_eq!(ce["debut_ts"].as_i64().unwrap(), r.lignes[0].ts - QUART);
        assert_eq!(ce["fin_ts"].as_i64().unwrap(), r.lignes.last().unwrap().ts);
        let cr = ce["creneaux"].as_array().unwrap();
        let quarts: i64 = cr.iter().map(|x| (x["fin_ts"].as_i64().unwrap() - x["debut_ts"].as_i64().unwrap()) / QUART).sum();
        assert_eq!(quarts as usize, r.lignes.iter().filter(|l| l.chauffe_w > 0.0).count(), "{ce}");
        assert!(cr.iter().all(|x| x["puissance_w"] == 2000.0 && x["debut_ts"].as_i64().unwrap() % QUART == 0), "{ce}");
        // Plan du lave-linge : une fenêtre de départ par jour local, départs de 08:00, cycle fini
        // avant 19:00, meilleur départ au soleil.
        let ll: Value = serde_json::from_str(&c.message_plan_lave_linge().unwrap()).unwrap();
        assert_eq!((ll["schema"].as_str(), ll["appareil"].as_str(), ll["nature"].as_str()), (Some(SCHEMA_PLAN_APPAREIL), Some("lave-linge"), Some("depart")));
        assert_eq!((ll["cycle_wh"].as_f64(), ll["cycle_duree_s"].as_i64()), (Some(680.0), Some(5 * QUART)));
        let fen = ll["creneaux"].as_array().unwrap();
        assert!((2..=3).contains(&fen.len()), "{ll}");
        let h = |t: i64| t.rem_euclid(86_400) as f64 / 3600.0;
        for f in fen {
            let (d, z, m) = (f["debut_ts"].as_i64().unwrap(), f["fin_ts"].as_i64().unwrap(), f["depart_ts"].as_i64().unwrap());
            assert!(d <= m && m < z && h(d) >= 8.0 && h(z - QUART) + 1.25 <= 19.0, "{f}");
            assert!(f["solaire_pct"].as_f64().unwrap() > 99.0 && f["puissance_w"] == 1550.0, "{f}");
        }
        assert_eq!(c.json_plan()["lave_linge"].as_array().unwrap().len(), fen.len());
        // Préchauffage des Shorai : au plus un par jour, 3 h entre 10:00 et 17:00, couvert par
        // le PV en surplus et sans coût pour le plan ; le plus tard possible.
        let sh: Value = serde_json::from_str(&c.message_plan_shorai().unwrap()).unwrap();
        assert_eq!((sh["appareil"].as_str(), sh["nature"].as_str(), sh["duree_s"].as_i64()), (Some("shorai"), Some("prechauffage"), Some(12 * QUART)));
        let pre = sh["creneaux"].as_array().unwrap();
        assert!((1..=2).contains(&pre.len()), "{sh}");
        for f in pre {
            let (d, z) = (f["debut_ts"].as_i64().unwrap(), f["fin_ts"].as_i64().unwrap());
            assert!(z - d == 12 * QUART && h(d) >= 10.0 && h(z - QUART) + 0.25 <= 17.0, "{f}");
            assert!(f["solaire_pct"].as_f64().unwrap() >= 90.0 && f["cout_eur"].as_f64().unwrap() <= 0.0 && f["puissance_w"] == 250.0, "{f}");
        }
        assert_eq!(c.json_plan()["shorai"].as_array().unwrap().len(), pre.len());
        // Archive du lendemain à 21:00, puis note et ombre de ce jour une fois « vécu ».
        let soir = debut + 3 * 86_400 + 21 * 3600 + 60;
        c.prevoir(&tz, soir).unwrap();
        c.planifier(&tz, soir, 60.0).unwrap();
        let jour = c.archiver_lendemain(&tz, soir).unwrap().unwrap();
        assert_eq!(c.archiver_lendemain(&tz, soir).unwrap(), None, "une seule archive par jour");
        let d = NaiveDate::parse_from_str(&jour, "%Y-%m-%d").unwrap();
        remplir(&mut c, debut + 4 * 86_400, 1);
        let notes = c.noter(&tz, d).unwrap();
        let pv = notes.iter().find(|q| q.serie == "pv").unwrap();
        assert!(pv.mae_w / (pv.reelle_kwh * 1000.0 / 0.25 / pv.quarts as f64) < 0.1, "{pv:?}");
        let conso = notes.iter().find(|q| q.serie == "conso").unwrap();
        assert!(conso.biais_w.abs() < 300.0, "{conso:?}");
        let o = c.ombre(&tz, d).unwrap().unwrap();
        assert!(o["plan_publie"].is_object() && o["gain_maximal_eur"].as_f64().unwrap() >= -0.01, "{o}");
        assert_eq!(c.json_ombre(&tz, 7, soir).unwrap()["jours"].as_array().unwrap().len(), 1);
        assert!(c.json_etat().unwrap()["modeles"].as_array().unwrap().len() == 5);
        assert!(c.json_prevision(24, maintenant).unwrap()["passe"]["pv_reel"].as_array().unwrap().len() == 96);
    }

    #[test]
    fn seuils_de_la_regle_et_fenetre_libre() {
        let tz = chrono::Utc;
        let debut = 1_797_984_000 - 3 * 86_400;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), debut);
        assert_eq!((c.seuils.soc_min_pct, c.seuils.irradiance_min_wm2, c.seuils.source.as_str()), (90.0, 200.0, "configuration"));
        // Document des curseurs : appliqué ; illisible ou hors bornes : refusé, seuils gardés ;
        // vide (retenu effacé) : configuration.
        let doc = br#"{"irradiance_min_wm2":200,"soc_min_pct":95,"temp_max_c":60,"turbo_soc_enter_pct":98,"turbo_soc_exit_pct":96}"#;
        c.recevoir_seuils(doc, 5).unwrap();
        assert_eq!((c.seuils.soc_min_pct, c.seuils.source.as_str(), c.seuils.recus_ts), (95.0, "home-rules", Some(5)));
        assert!(c.recevoir_seuils(br#"{"soc_min_pct":120,"irradiance_min_wm2":200}"#, 6).is_err());
        assert!(c.recevoir_seuils(b"pas du json", 7).is_err());
        assert_eq!((c.seuils.soc_min_pct, c.seuils.refus.is_some()), (95.0, true));
        c.recevoir_seuils(b"", 8).unwrap();
        assert_eq!((c.seuils.soc_min_pct, c.seuils.source.as_str()), (90.0, "configuration"));
        // Irradiance du site sous le seuil : quart d'heure non permis ; inconnue : permis.
        let cfg = config();
        let ts = [debut + 12 * 3600 + QUART, debut + 12 * 3600 + 2 * QUART];
        let pas = pas_du_plan(&tz, &cfg, &ts, &[3000.0; 2], &[500.0; 2], &[150.0], |_| SeuilsQuart { irradiance_min_wm2: 200.0, ..SeuilsQuart::SANS });
        assert_eq!((pas[0].chauffe_permise, pas[1].chauffe_permise), (false, true));
        // Plan de 16:00 sans soleil, chauffe du jour pas faite, SOC sous le seuil : aucun quart de
        // chauffe, et un créneau libre de 16:00 à 18:00 où la règle seule décide.
        remplir(&mut c, debut, 3);
        let t = debut + 3 * 86_400 + 16 * 3600 + 60;
        c.recaler(&tz, t).unwrap();
        c.recevoir_seuils(doc, t).unwrap();
        c.prevoir(&tz, t).unwrap();
        c.planifier(&tz, t, 80.0).unwrap();
        let r = &c.plan.as_ref().unwrap().resultat;
        let jour = |x: i64| (x - QUART).div_euclid(86_400);
        assert!(r.lignes.iter().filter(|l| jour(l.ts) == jour(t + QUART)).all(|l| l.chauffe_w == 0.0));
        assert_eq!(r.echeances_manquees.first(), Some(&(debut + 3 * 86_400 + 18 * 3600)), "{:?}", r.echeances_manquees);
        let ce: Value = serde_json::from_str(&c.message_plan_chauffe_eau().unwrap()).unwrap();
        let cr = ce["creneaux"].as_array().unwrap();
        assert_eq!(cr[0]["libre"], true, "{ce}");
        assert_eq!((cr[0]["debut_ts"].as_i64(), cr[0]["fin_ts"].as_i64()), (Some(debut + 3 * 86_400 + 16 * 3600), Some(debut + 3 * 86_400 + 18 * 3600)));
        assert_eq!(c.json_plan()["chauffe_libre"].as_array().unwrap().first().unwrap()["fin_ts"], cr[0]["fin_ts"]);
        // Le lendemain, ciel clair : chauffe placée au soleil, au-dessus du seuil de SOC, sans
        // créneau libre ce jour-là.
        let demain: Vec<&Ligne> = r.lignes.iter().filter(|l| jour(l.ts) == jour(t + QUART) + 1).collect();
        assert!(demain.iter().any(|l| l.chauffe_w > 0.0), "{:?}", r.echeances_manquees);
        assert!(cr.iter().skip(1).all(|x| x.get("libre").is_none()), "{ce}");
        assert!(c.json_etat().unwrap()["seuils_chauffe"]["soc_min_pct"] == 95.0);
    }

    #[test]
    fn ombre_avec_les_seuils_dates() {
        let tz = chrono::Utc;
        let debut = 1_797_984_000 - 3 * 86_400;
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), debut);
        remplir(&mut c, debut, 3);
        c.recaler(&tz, debut + 3 * 86_400 + 60).unwrap();
        let d = date_de(&tz, debut + 86_400 + 3600);
        let (j0, j1) = bornes_jour(&tz, d);
        let kwh = |o: &Value| o["meilleur"]["chauffe_kwh"].as_f64().unwrap();
        // Aucun document daté : jour jugé sans seuils.
        let sans = c.ombre(&tz, d).unwrap().unwrap();
        assert!(sans["seuils_chauffe"].as_array().unwrap().is_empty() && kwh(&sans) > 0.0, "{sans}");
        // Irradiance de 1500 W/m² demandée depuis la veille (jamais atteinte) : le meilleur plan
        // ne chauffe plus ; un document reçu après le jour ne compte pas.
        c.recevoir_seuils(br#"{"soc_min_pct":0,"irradiance_min_wm2":1500}"#, j0 - 3600).unwrap();
        c.recevoir_seuils(br#"{"soc_min_pct":0,"irradiance_min_wm2":1500}"#, j0 + 3600).unwrap();
        c.recevoir_seuils(br#"{"soc_min_pct":0,"irradiance_min_wm2":0}"#, j1 + 3600).unwrap();
        let bloque = c.ombre(&tz, d).unwrap().unwrap();
        assert_eq!(bloque["seuils_chauffe"], json!([{"depuis_ts": j0 - 3600, "soc_min_pct": 0.0, "irradiance_min_wm2": 1500.0}]), "une ligne par changement");
        assert!(kwh(&bloque) == 0.0 && bloque["meilleur"]["chauffe_manquante_quarts"].as_u64().unwrap() > 0, "{bloque}");
        // Seuils levés à 12:00 : chauffe possible l'après-midi seulement, deux seuils pour le jour.
        let mut c = Coeur::new(config(), Stockage::memoire().unwrap(), debut);
        remplir(&mut c, debut, 3);
        c.recaler(&tz, debut + 3 * 86_400 + 60).unwrap();
        c.recevoir_seuils(br#"{"soc_min_pct":0,"irradiance_min_wm2":1500}"#, j0 - 3600).unwrap();
        c.recevoir_seuils(br#"{"soc_min_pct":0,"irradiance_min_wm2":0}"#, j0 + 12 * 3600).unwrap();
        let apres_midi = c.ombre(&tz, d).unwrap().unwrap();
        assert_eq!(apres_midi["seuils_chauffe"].as_array().unwrap().len(), 2);
        assert!(kwh(&apres_midi) > 0.0, "{apres_midi}");
        let quart = |t: i64| {
            let s = c.stockage.seuils(j0, j1).unwrap();
            s.iter().rev().find(|x| x.0 <= t - QUART).map(|x| x.2)
        };
        assert_eq!((quart(j0 + 12 * 3600), quart(j0 + 12 * 3600 + QUART)), (Some(1500.0), Some(0.0)));
    }

    /// Rejeu du plan sur une copie de la base du site (jamais la base en service), avec les
    /// modèles appris en service : plan de maintenant et comptes rendus d'ombre des derniers
    /// jours, sans les seuils de la règle du chauffe-eau, puis avec ceux de `PLANIF_SEUILS`
    /// (document des curseurs, daté de maintenant ; les comptes rendus d'ombre suivent les seuils
    /// datés de la copie). N'écrit que dans la copie.
    /// `PLANIF_CONFIG=… PLANIF_BASE=copie.sqlite PLANIF_SEUILS='{…}' cargo test --release -- --ignored rejeu_plan --nocapture`
    #[test]
    #[ignore]
    fn rejeu_plan_seuils() {
        let chemin = |v: &str| std::path::PathBuf::from(std::env::var(v).unwrap());
        let doc = std::env::var("PLANIF_SEUILS").unwrap();
        let tz = chrono::Local;
        let t = chrono::Utc::now().timestamp();
        let heure = |x: i64| tz.timestamp_opt(x, 0).unwrap().format("%d/%m %H:%M").to_string();
        for avec in [false, true] {
            let mut c = Coeur::new(Config::lire(&chemin("PLANIF_CONFIG")).unwrap(), Stockage::ouvrir(&chemin("PLANIF_BASE")).unwrap(), t);
            if avec {
                c.recevoir_seuils(doc.as_bytes(), t).unwrap();
            } else {
                (c.seuils.soc_min_pct, c.seuils.irradiance_min_wm2, c.cfg.plan.chauffe_decharge_max_w) = (0.0, 0.0, 1e9);
            }
            println!("== {} : SOC {} %, irradiance {} W/m², décharge {} W", if avec { "avec les seuils" } else { "sans seuils" }, c.seuils.soc_min_pct, c.seuils.irradiance_min_wm2, c.cfg.plan.chauffe_decharge_max_w);
            let soc = c.stockage.reels("soc", t - 3 * 3600, t).unwrap().values().last().copied().unwrap();
            c.prevoir(&tz, t).unwrap();
            c.planifier(&tz, t, soc).unwrap();
            let p = c.plan.as_ref().unwrap();
            let r = &p.resultat;
            let soir: Vec<String> = r.lignes.iter().filter(|l| heure(l.ts).ends_with(" 21:00")).map(|l| format!("{} {:.1} %", heure(l.ts), l.soc_pct)).collect();
            println!(
                "plan à {} (SOC {soc:.1} %, {} quarts faits) : coût {:.2} €, chauffe {:.1} kWh, {} quarts manquants, SOC min {:.1} %, soir {soir:?}",
                heure(t), p.chauffe_faite_quarts, r.cout_eur, r.chauffe_kwh, r.chauffe_manquante, r.soc_min_pct
            );
            let ce: Value = serde_json::from_str(&c.message_plan_chauffe_eau().unwrap()).unwrap();
            for x in ce["creneaux"].as_array().unwrap() {
                let (d, f) = (x["debut_ts"].as_i64().unwrap(), x["fin_ts"].as_i64().unwrap());
                println!("  créneau {} → {}{}", heure(d), heure(f), if x["libre"] == true { " (libre : la règle seule décide)" } else { "" });
            }
            for k in 1..=5 {
                let d = date_de(&tz, t) - Duration::days(k);
                let Some(o) = c.ombre(&tz, d).unwrap() else { continue };
                println!(
                    "  ombre {} : réel {} €, meilleur {} € ({} kWh de chauffe, {} manquants), gain maximal {} €, plan publié {} €",
                    o["jour"].as_str().unwrap(), o["reference"]["cout_eur"], o["meilleur"]["cout_eur"], o["meilleur"]["chauffe_kwh"],
                    o["meilleur"]["chauffe_manquante_quarts"], o["gain_maximal_eur"], o["plan_publie"]["cout_eur"]
                );
            }
        }
    }

    /// Rejeu sur une copie de la base du site (jamais la base en service) : écart du modèle PV
    /// avec la météo observée, sans et avec masque d'horizon ; chaque jour est jugé par un
    /// apprentissage qui l'exclut. N'écrit rien.
    /// Année « et si » avec les modèles appris en service : production de chaque mois à comparer aux relevés.
    /// `PLANIF_CONFIG=… PLANIF_BASE=copie.sqlite cargo test --release -- --ignored annee_et_si --nocapture`
    #[tokio::test]
    #[ignore]
    async fn annee_et_si() {
        let chemin = |v: &str| std::path::PathBuf::from(std::env::var(v).unwrap());
        let (tz, t) = (chrono::Local, chrono::Utc::now().timestamp());
        let mut c = Coeur::new(Config::lire(&chemin("PLANIF_CONFIG")).unwrap(), Stockage::ouvrir(&chemin("PLANIF_BASE")).unwrap(), t);
        if let Some((debut, fin)) = c.annee_a_lire(t) {
            let m = crate::sources::Sources::new(&c.cfg.sources).unwrap().annee(c.cfg.lieu.latitude, c.cfg.lieu.longitude, debut, fin).await.unwrap();
            println!("{} quarts d'heure", c.stocker_annee(&m, t).unwrap());
        }
        c.recaler(&tz, t).unwrap();
        for (kwc, ah, conso, h) in [(0.0, 0.0, 100.0, None), (7.0, 0.0, 100.0, None), (0.0, 628.0, 100.0, None), (7.0, 628.0, 100.0, None), (0.0, 0.0, 150.0, None), (7.0, 0.0, 150.0, None), (0.0, 628.0, 150.0, None), (0.0, 0.0, 100.0, Some(2))] {
            let d = std::time::Instant::now();
            let v = c.json_et_si(&tz, kwc, ah, conso, h).unwrap();
            println!("+{kwc} kWc, +{ah} Ah, {conso} %, {h:?} : {} (calage {}, {:?})", v["essai"], v["calage"], d.elapsed());
            if (kwc, ah, conso, h) == (0.0, 0.0, 100.0, None) || conso == 150.0 && kwc + ah == 0.0 {
                v["mois"].as_array().unwrap().iter().for_each(|m| println!("  {} {}", m["mois"], m["essai"]));
            }
        }
    }

    /// `PLANIF_CONFIG=… PLANIF_BASE=copie.sqlite cargo test --release -- --ignored rejeu --nocapture`
    #[test]
    #[ignore]
    fn rejeu_masque_horizon() {
        use std::collections::BTreeSet;
        let cfg = Config::lire(std::path::Path::new(&std::env::var("PLANIF_CONFIG").unwrap())).unwrap();
        let st = Stockage::ouvrir(std::path::Path::new(&std::env::var("PLANIF_BASE").unwrap())).unwrap();
        let (lat, lon, tz) = (cfg.lieu.latitude, cfg.lieu.longitude, chrono::Local);
        let fin = fin_de_quart(chrono::Utc::now().timestamp());
        let debut = fin - JOURS_RECALAGE * 86_400;
        let meteo = st.meteo(debut, fin).unwrap();
        let soc = st.reels("soc", debut, fin).unwrap();
        let tranche = |ts: i64| match modele::quart_local(&tz, ts).0 {
            q if q < 44 => 0,
            q if q < 56 => 1,
            _ => 2,
        };
        let mut site = [[0.0f64; 3]; 3]; // réel, sans, avec, par tranche
        // Par demi-heure locale : réel, sans, avec (kWh), quarts jugés, quarts écartés (SOC haut).
        let mut demi: BTreeMap<usize, [f64; 5]> = BTreeMap::new();
        for c in &cfg.champs {
            let tous = st.reels(&c.id, debut, fin).unwrap();
            for (ts, v) in &tous {
                if *v > 0.0 && soc.get(ts).is_some_and(|s| *s >= cfg.batterie.soc_bridage_pct) {
                    demi.entry(modele::quart_local(&tz, *ts).0 / 2).or_default()[4] += 1.0;
                }
            }
            let points: Vec<PointPv> = tous
                .iter()
                .filter(|(ts, _)| soc.get(ts).is_some_and(|s| *s < cfg.batterie.soc_bridage_pct))
                .filter_map(|(ts, v)| Some(PointPv { meteo: *meteo.get(ts)?, reel: *v }))
                .collect();
            let jours: BTreeSet<NaiveDate> = points.iter().map(|p| date_locale(&tz, p.meteo.ts)).collect();
            let (mut ea_sans, mut ea_avec, mut e) = (0.0, 0.0, [[0.0f64; 3]; 3]);
            for j in &jours {
                let (appr, juges): (Vec<&PointPv>, Vec<&PointPv>) = points.iter().partition(|p| date_locale(&tz, p.meteo.ts) != *j);
                let appr: Vec<PointPv> = appr.iter().map(|p| PointPv { meteo: p.meteo, reel: p.reel }).collect();
                let h0 = modele::Horizon::default();
                let Some(sans) = modele::recaler(&c.id, &appr, lat, lon, c.orientation(), c.puissance_max_w, 0, &h0) else { continue };
                let avec = modele::recaler_avec_horizon(&c.id, &appr, lat, lon, c.orientation(), c.puissance_max_w, 0, &h0).unwrap();
                for p in juges {
                    let (s, a) = (sans.puissance(&p.meteo, lat, lon), avec.puissance(&p.meteo, lat, lon));
                    ea_sans += (s - p.reel).abs();
                    ea_avec += (a - p.reel).abs();
                    let t = tranche(p.meteo.ts);
                    let d = demi.entry(modele::quart_local(&tz, p.meteo.ts).0 / 2).or_default();
                    for (i, v) in [p.reel, s, a].into_iter().enumerate() {
                        e[i][t] += v * 0.25 / 1000.0;
                        site[i][t] += v * 0.25 / 1000.0;
                        d[i] += v * 0.25 / 1000.0;
                    }
                    d[3] += 1.0;
                }
            }
            let tout = modele::recaler(&c.id, &points, lat, lon, c.orientation(), c.puissance_max_w, 0, &modele::Horizon::default()).unwrap();
            let avec = modele::recaler_avec_horizon(&c.id, &points, lat, lon, c.orientation(), c.puissance_max_w, 0, &modele::Horizon::default()).unwrap();
            let h = &avec.horizon;
            // En échantillon (comme en service : appris sur tous les jours).
            let mut ech = [[0.0f64; 3]; 2];
            for p in &points {
                ech[0][tranche(p.meteo.ts)] += p.reel * 0.25 / 1000.0;
                ech[1][tranche(p.meteo.ts)] += avec.puissance(&p.meteo, lat, lon) * 0.25 / 1000.0;
            }
            let n = points.len().max(1) as f64;
            println!(
                "{} : {} jours, {} quarts ; k {:.2} -> {:.2} ; erreur relative {:.0} % -> {:.0} % ; MAE hors échantillon {:.0} W -> {:.0} W",
                c.id, jours.len(), points.len(), tout.k, avec.k, tout.erreur_relative * 100.0, avec.erreur_relative * 100.0, ea_sans / n, ea_avec / n
            );
            for (t, nom) in ["avant 11 h", "11-14 h", "après 14 h"].iter().enumerate() {
                println!("    {nom} : réel {:.1} kWh, modèle sans {:.1}, avec {:.1}", e[0][t], e[1][t], e[2][t]);
            }
            println!("    en échantillon : réel {:.1} / {:.1} / {:.1} kWh, avec {:.1} / {:.1} / {:.1}", ech[0][0], ech[0][1], ech[0][2], ech[1][0], ech[1][1], ech[1][2]);
            println!("    horizon (azimut, hauteur) : {:?} ; {} cases jugées ; facteur du diffus {:.2}", h.profil(), h.jugees, h.diffus);
            println!("    au soleil : {:?}", h.soleil.iter().map(|(a, b)| (a * 5, b * 2)).collect::<Vec<_>>());
        }
        for (t, nom) in ["avant 11 h", "11-14 h", "après 14 h"].iter().enumerate() {
            println!("site {nom} : réel {:.1} kWh, modèle sans {:.1}, avec {:.1}", site[0][t], site[1][t], site[2][t]);
        }
        for (k, d) in demi.iter().filter(|(_, d)| d[0] + d[1] > 0.05 || d[4] > 0.0) {
            println!("  {:02}:{:02} réel {:5.2} sans {:5.2} avec {:5.2} kWh ; {:3} quarts jugés, {:3} écartés (SOC haut)", k / 2, k % 2 * 30, d[0], d[1], d[2], d[3], d[4]);
        }
    }
}
