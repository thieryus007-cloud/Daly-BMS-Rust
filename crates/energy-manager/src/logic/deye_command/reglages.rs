//! Réglages de la coupure DEYE publiés par home-rules (phase 9.4 du socle de supervision).
//!
//! Le programme `deye-reglages-programme` (bloc `Publication`) publie, retenu et seulement quand
//! ils changent, les curseurs de sa table sur [`REGLAGES_TOPIC`] :
//! `{freq_high_hz, freq_hard_hz, cut_delay_secs, reenable_delay_secs, mppt_cut_enabled}`.
//!
//! Interrupteur `deye.reglages_pilote` (rechargeable à chaud) : `energy-manager` (réglages du
//! fichier de configuration, défaut) ou `automatismes` : les réglages reçus remplacent ceux du
//! fichier dans la décision à la seconde ([`EtatReglages::effective`]). La décision, ses gardes
//! de fraîcheur, le filet matériel des DEYE (auto-coupure à 51,5 Hz) et l'exécution restent dans
//! energy-manager : une panne de home-rules laisse en service les derniers réglages reçus (document
//! retenu), et une panne du Pi5 laisse les DEYE à leur propre protection. Un document illisible,
//! incomplet ou hors bornes est refusé (journalisé à chaque nouveau refus) : les réglages en
//! service ne changent pas. Un document vide (retenu effacé) rend ceux du fichier.
//!
//! En retour, l'état de la règle est publié, retenu et seulement quand il change, sur
//! [`ETAT_TOPIC`] ([`etat_json`]) : home-rules l'affiche et compare ses curseurs aux réglages en
//! service.

use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};

use crate::config::DeyeConfig;
use crate::logic::water_heater::decision::Pilote;
use crate::types::MqttIncoming;

/// Réglages publiés par home-rules, retenus.
pub const REGLAGES_TOPIC: &str = "santuario/em/deye/reglages";
/// État de la règle DEYE, retenu, publié à chaque changement.
pub const ETAT_TOPIC: &str = "santuario/em/deye/regle";
/// Voies de Shelly qu'une personne ou un automatisme a demandé d'arrêter : `{shelly_id, voie, on}`,
/// retenu, publié par daly-bms-server (`POST /api/v1/shelly/{id}/channel/{voie}/control`). Un arrêt
/// demandé tient jusqu'à la demande contraire ; une demande de marche rend la voie à la règle, sans
/// jamais passer outre sa coupure.
pub const DEMANDES_TOPIC: &str = "santuario/shelly/+/+/demande";

/// `(shelly_id, voie, marche)` d'une demande ; `None` : autre sujet ou document illisible.
pub fn demande(sujet: &str, charge: &[u8]) -> Option<(String, u8, bool)> {
    if !(sujet.starts_with("santuario/shelly/") && sujet.ends_with("/demande")) {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(charge).ok()?;
    Some((v["shelly_id"].as_str()?.to_string(), u8::try_from(v["voie"].as_u64()?).ok()?, v["on"].as_bool()?))
}

/// Les cinq réglages de la coupure que le programme règle avec ses curseurs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Reglages {
    pub freq_high_hz: f64,
    pub freq_hard_hz: f64,
    pub cut_delay_secs: u64,
    pub reenable_delay_secs: u64,
    pub mppt_cut_enabled: bool,
}

/// Bornes (incluses) : la coupure doit rester sous l'auto-coupure des DEYE (51,5 Hz) et le délai
/// avant coupure assez court pour la devancer.
const FREQ_HZ: (f64, f64) = (50.2, 51.45);
const FREQ_HIGH_MAX_HZ: f64 = 51.4;
const CUT_DELAY_MAX_SECS: u64 = 60;
const REENABLE_DELAY_SECS: (u64, u64) = (10, 3600);

impl Reglages {
    pub fn de(cfg: &DeyeConfig) -> Self {
        Reglages {
            freq_high_hz: cfg.freq_high_hz,
            freq_hard_hz: cfg.freq_hard_hz,
            cut_delay_secs: cfg.cut_delay_secs,
            reenable_delay_secs: cfg.reenable_delay_secs,
            mppt_cut_enabled: cfg.mppt_cut_enabled,
        }
    }

    pub fn appliquer(&self, cfg: &mut DeyeConfig) {
        cfg.freq_high_hz = self.freq_high_hz;
        cfg.freq_hard_hz = self.freq_hard_hz;
        cfg.cut_delay_secs = self.cut_delay_secs;
        cfg.reenable_delay_secs = self.reenable_delay_secs;
        cfg.mppt_cut_enabled = self.mppt_cut_enabled;
    }

    /// Texte pour le journal.
    pub fn texte(&self) -> String {
        format!(
            "coupure à {} Hz après {} s, immédiate à {} Hz, remise après {} s, batterie pleine : {}",
            self.freq_high_hz,
            self.cut_delay_secs,
            self.freq_hard_hz,
            self.reenable_delay_secs,
            if self.mppt_cut_enabled { "oui" } else { "non" }
        )
    }
}

/// Contrôle des bornes, commun au fichier de configuration et au document de home-rules.
pub fn verifier(r: &Reglages) -> Result<(), String> {
    let (fmin, fmax) = FREQ_HZ;
    if !(fmin..=FREQ_HIGH_MAX_HZ).contains(&r.freq_high_hz) {
        return Err(format!("freq_high_hz = {} hors bornes [{fmin}, {FREQ_HIGH_MAX_HZ}]", r.freq_high_hz));
    }
    if !(fmin..=fmax).contains(&r.freq_hard_hz) {
        return Err(format!("freq_hard_hz = {} hors bornes [{fmin}, {fmax}]", r.freq_hard_hz));
    }
    if r.freq_hard_hz < r.freq_high_hz {
        return Err(format!("freq_hard_hz ({}) doit être ≥ freq_high_hz ({})", r.freq_hard_hz, r.freq_high_hz));
    }
    if r.cut_delay_secs > CUT_DELAY_MAX_SECS {
        return Err(format!("cut_delay_secs = {} hors bornes [0, {CUT_DELAY_MAX_SECS}]", r.cut_delay_secs));
    }
    let (rmin, rmax) = REENABLE_DELAY_SECS;
    if !(rmin..=rmax).contains(&r.reenable_delay_secs) {
        return Err(format!("reenable_delay_secs = {} hors bornes [{rmin}, {rmax}]", r.reenable_delay_secs));
    }
    Ok(())
}

const CLES: [&str; 5] = ["freq_high_hz", "freq_hard_hz", "cut_delay_secs", "reenable_delay_secs", "mppt_cut_enabled"];

/// Réglages tirés d'un message. Strict : un objet avec exactement les cinq clés, fréquences en
/// nombres, délais en secondes entières, `mppt_cut_enabled` booléen, puis [`verifier`].
pub fn parse(payload: &[u8]) -> Result<Reglages, String> {
    let v: serde_json::Value = serde_json::from_slice(payload).map_err(|e| format!("JSON illisible : {e}"))?;
    let o = v.as_object().ok_or("document attendu : un objet")?;
    if let Some(k) = o.keys().find(|k| !CLES.contains(&k.as_str())) {
        return Err(format!("clé inattendue : {k}"));
    }
    let nombre = |k: &str| o.get(k).and_then(|n| n.as_f64()).ok_or_else(|| format!("{k} absent ou pas un nombre"));
    let secondes = |k: &str| -> Result<u64, String> {
        let n = nombre(k)?;
        if n < 0.0 || n.fract() != 0.0 || n > u32::MAX as f64 {
            return Err(format!("{k} = {n} : secondes entières attendues"));
        }
        Ok(n as u64)
    };
    let r = Reglages {
        freq_high_hz: nombre("freq_high_hz")?,
        freq_hard_hz: nombre("freq_hard_hz")?,
        cut_delay_secs: secondes("cut_delay_secs")?,
        reenable_delay_secs: secondes("reenable_delay_secs")?,
        mppt_cut_enabled: o
            .get("mppt_cut_enabled")
            .and_then(|b| b.as_bool())
            .ok_or("mppt_cut_enabled absent ou pas un booléen")?,
    };
    verifier(&r)?;
    Ok(r)
}

/// Section du fichier, interrupteur, derniers réglages reçus de home-rules et dernier refus.
#[derive(Debug, Clone)]
pub struct EtatReglages {
    /// Section `[energy_manager.deye]` lue au démarrage (clés non rechargeables).
    pub demarrage: DeyeConfig,
    /// Interrupteur `reglages_pilote` (rechargeable).
    pub pilote: Pilote,
    /// Réglages du fichier (au démarrage et à chaque rechargement).
    pub fichier: Reglages,
    /// Derniers réglages valides reçus de home-rules, avec leur heure de réception.
    pub recus: Option<(Reglages, DateTime<Utc>)>,
    /// Raison du refus du dernier document (None : dernier document accepté, ou aucun).
    pub refus: Option<String>,
    /// Voies dont l'arrêt est demandé (identifiant du Shelly, voie).
    pub arrets: BTreeSet<(String, u8)>,
    /// Demandes reçues, arrêt ou marche : l'ordre direct a déjà bougé le relais, chacune fait
    /// réémettre l'état voulu, coupure de la règle comprise, sans attendre la resynchronisation.
    pub demandes: u64,
}

/// État partagé entre la tâche de lecture, la boucle de décision et le serveur.
pub type Partage = Arc<RwLock<EtatReglages>>;

impl EtatReglages {
    pub fn new(cfg: &DeyeConfig) -> Self {
        EtatReglages { demarrage: cfg.clone(), pilote: cfg.reglages_pilote, fichier: Reglages::de(cfg), recus: None, refus: None, arrets: BTreeSet::new(), demandes: 0 }
    }

    /// Voies de ce Shelly dont l'arrêt est demandé.
    pub fn arrets_de(&self, shelly_id: &str) -> BTreeSet<u8> {
        self.arrets.iter().filter(|(s, _)| s == shelly_id).map(|(_, v)| *v).collect()
    }

    /// Réglages en service et leur source : ceux de home-rules si l'interrupteur est sur
    /// `automatismes` et qu'il y en a, sinon ceux du fichier.
    pub fn en_service(&self) -> (Reglages, &'static str) {
        match (self.pilote, self.recus) {
            (Pilote::Automatismes, Some((r, _))) => (r, "automatismes"),
            _ => (self.fichier, "energy-manager"),
        }
    }

    /// Configuration de la décision : section du démarrage, réglages en service.
    pub fn effective(&self) -> DeyeConfig {
        let mut c = self.demarrage.clone();
        self.en_service().0.appliquer(&mut c);
        c.reglages_pilote = self.pilote;
        c
    }

    /// Section du fichier telle que lue en dernier (démarrage, puis rechargements).
    pub fn fichier_courant(&self) -> DeyeConfig {
        let mut c = self.demarrage.clone();
        self.fichier.appliquer(&mut c);
        c.reglages_pilote = self.pilote;
        c
    }

    /// Fichier relu : interrupteur et cinq réglages repris (les autres clés exigent un redémarrage).
    pub fn recharger(&mut self, cfg: &DeyeConfig) {
        self.pilote = cfg.reglages_pilote;
        self.fichier = Reglages::de(cfg);
    }

    /// Statut exposé par `/api/rules-status` (`deye.reglages`).
    pub fn statut(&self) -> serde_json::Value {
        let (en_service, source) = self.en_service();
        serde_json::json!({
            "pilote": self.pilote.as_str(),
            "source": source,
            "en_service": en_service,
            "recus": self.recus.map(|(r, _)| r),
            "recus_ts": self.recus.map(|(_, t)| t),
            "refus": self.refus,
            "fichier": self.fichier,
            "arrets": self.arrets.iter().map(|(_, v)| v).collect::<Vec<_>>(),
        })
    }
}

/// Lit [`REGLAGES_TOPIC`] et tient l'état partagé (la boucle de décision le relit chaque seconde).
/// `rx` est créé avant le client MQTT : le document retenu, reçu à la connexion, n'est jamais manqué.
pub async fn task(mut rx: broadcast::Receiver<Arc<MqttIncoming>>, etat: Partage) {
    info!("DEYE: réglages de home-rules lus sur {REGLAGES_TOPIC}");
    loop {
        let msg = match rx.recv().await {
            Ok(m) => m,
            Err(broadcast::error::RecvError::Lagged(n)) => {
                warn!("deye reglages subscriber lagged, dropped {n} message(s)");
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => break,
        };
        if let Some((shelly, voie, on)) = demande(&msg.topic, &msg.payload) {
            let mut e = etat.write().await;
            e.demandes += 1;
            let change = if on { e.arrets.remove(&(shelly, voie)) } else { e.arrets.insert((shelly, voie)) };
            if change {
                info!("DEYE: voie {voie} {}", if on { "rendue à la règle" } else { "arrêtée à la demande" });
            }
            continue;
        }
        if msg.topic != REGLAGES_TOPIC {
            continue;
        }
        let mut e = etat.write().await;
        if msg.payload.is_empty() {
            e.recus = None;
            e.refus = None;
            info!("DEYE: réglages de home-rules effacés");
            continue;
        }
        match parse(&msg.payload) {
            Ok(r) => {
                if e.recus.map(|(x, _)| x) != Some(r) {
                    info!("DEYE: réglages de home-rules reçus : {}", r.texte());
                }
                e.recus = Some((r, Utc::now()));
                e.refus = None;
            }
            Err(why) => {
                if e.refus.as_deref() != Some(why.as_str()) {
                    warn!("DEYE: réglages de home-rules refusés ({why}) — réglages en service inchangés");
                }
                e.refus = Some(why);
            }
        }
    }
}

/// État de la règle publié sur [`ETAT_TOPIC`] : `relais` (`On`/`Off`, état voulu), `frequence_haute`
/// (fréquence de la décision ≥ seuil de coupure), `coupure_immediate` (≥ seuil immédiat),
/// `mppt_plein` (coupure par les MPPT demandée), `freq_perimee` (fréquence muette : nominale),
/// `mppt_perime`, `source_freq`, `arrets` (voies arrêtées à la demande), `reglages` (en service, avec
/// leur `source`). Aucun horodatage ni
/// valeur mesurée : le texte ne change qu'avec l'état.
#[allow(clippy::too_many_arguments)]
pub fn etat_json(
    relais_on: bool,
    frequence_haute: bool,
    coupure_immediate: bool,
    mppt_plein: bool,
    freq_perimee: bool,
    mppt_perime: bool,
    source_freq: &str,
    arrets: &BTreeSet<u8>,
    reglages: (Reglages, &str),
) -> String {
    let mut r = serde_json::to_value(reglages.0).unwrap_or_default();
    if let Some(o) = r.as_object_mut() {
        o.insert("source".into(), reglages.1.into());
    }
    serde_json::json!({
        "relais": if relais_on { "On" } else { "Off" },
        "frequence_haute": frequence_haute,
        "coupure_immediate": coupure_immediate,
        "mppt_plein": mppt_plein,
        "freq_perimee": freq_perimee,
        "mppt_perime": mppt_perime,
        "source_freq": source_freq,
        "arrets": arrets,
        "reglages": r,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"freq_high_hz":51.0,"freq_hard_hz":51.3,"cut_delay_secs":3,"reenable_delay_secs":45,"mppt_cut_enabled":false}"#;

    #[test]
    fn document_strict() {
        let r = parse(DOC.as_bytes()).unwrap();
        assert_eq!(r, Reglages::de(&DeyeConfig::default()), "défauts du fichier");
        assert_eq!(r.texte(), "coupure à 51 Hz après 3 s, immédiate à 51.3 Hz, remise après 45 s, batterie pleine : non");
        let refus = |t: &str| parse(t.as_bytes()).unwrap_err();
        assert!(refus("pas du json").starts_with("JSON illisible"));
        assert_eq!(refus("[1]"), "document attendu : un objet");
        assert_eq!(refus(&DOC.replace("}", r#","x":1}"#)), "clé inattendue : x");
        assert_eq!(refus(&DOC.replace(r#""cut_delay_secs":3,"#, "")), "cut_delay_secs absent ou pas un nombre");
        assert_eq!(refus(&DOC.replace("false", "0")), "mppt_cut_enabled absent ou pas un booléen");
        assert_eq!(refus(&DOC.replace(":45", ":4.5")), "reenable_delay_secs = 4.5 : secondes entières attendues");
        assert_eq!(refus(&DOC.replace(":3,", ":-1,")), "cut_delay_secs = -1 : secondes entières attendues");
        assert_eq!(refus(&DOC.replace("51.0", "51.5")), "freq_high_hz = 51.5 hors bornes [50.2, 51.4]");
        assert_eq!(refus(&DOC.replace("51.3", "51.5")), "freq_hard_hz = 51.5 hors bornes [50.2, 51.45]");
        assert_eq!(refus(&DOC.replace("51.3", "50.9")), "freq_hard_hz (50.9) doit être ≥ freq_high_hz (51)");
        assert_eq!(refus(&DOC.replace(":3,", ":61,")), "cut_delay_secs = 61 hors bornes [0, 60]");
        assert_eq!(refus(&DOC.replace(":45", ":5")), "reenable_delay_secs = 5 hors bornes [10, 3600]");
        let ok = parse(DOC.replace("51.3", "51.0").replace("false", "true").replace(":3,", ":0,").as_bytes()).unwrap();
        assert!(ok.mppt_cut_enabled && ok.freq_hard_hz == ok.freq_high_hz && ok.cut_delay_secs == 0);
        assert!(parse(DOC.replace(":3,", ":3.0,").as_bytes()).is_ok(), "3.0 = 3 s");
    }

    #[test]
    fn reglages_en_service_selon_l_interrupteur() {
        let cfg = DeyeConfig::default();
        let mut e = EtatReglages::new(&cfg);
        let fichier = e.fichier;
        assert_eq!(e.en_service(), (fichier, "energy-manager"));
        let recus = Reglages { reenable_delay_secs: 60, mppt_cut_enabled: true, ..fichier };
        e.recus = Some((recus, Utc::now()));
        assert_eq!(e.en_service(), (fichier, "energy-manager"), "interrupteur energy-manager");
        e.recharger(&DeyeConfig { reglages_pilote: Pilote::Automatismes, cut_delay_secs: 5, ..cfg.clone() });
        assert_eq!(e.fichier.cut_delay_secs, 5, "fichier relu");
        assert_eq!(e.en_service(), (recus, "automatismes"));
        let eff = e.effective();
        assert_eq!(Reglages::de(&eff), recus);
        assert_eq!(eff.mppt_full_states, cfg.mppt_full_states, "autres clés : celles du démarrage");
        assert_eq!(e.fichier_courant().cut_delay_secs, 5);
        let st = e.statut();
        assert_eq!(st["source"], "automatismes");
        assert_eq!(st["en_service"]["reenable_delay_secs"], 60);
        assert_eq!(st["fichier"]["cut_delay_secs"], 5);
    }

    #[test]
    fn etat_publie_sans_mesure() {
        let r = Reglages::de(&DeyeConfig::default());
        let sans = BTreeSet::new();
        let a = etat_json(true, false, false, false, false, false, "inverter_rs", &sans, (r, "energy-manager"));
        let v: serde_json::Value = serde_json::from_str(&a).unwrap();
        assert_eq!(v["relais"], "On");
        assert_eq!(v["reglages"]["freq_high_hz"], 51.0);
        assert_eq!(v["reglages"]["source"], "energy-manager");
        assert_eq!(v["arrets"], serde_json::json!([]));
        assert_eq!(a, etat_json(true, false, false, false, false, false, "inverter_rs", &sans, (r, "energy-manager")));
        assert_ne!(a, etat_json(false, true, false, false, false, false, "inverter_rs", &sans, (r, "energy-manager")));
        assert_ne!(a, etat_json(true, false, false, false, false, false, "inverter_rs", &BTreeSet::from([1]), (r, "energy-manager")));
    }

    #[test]
    fn demandes_d_arret() {
        let s = "santuario/shelly/1/ch0/demande";
        assert_eq!(demande(s, br#"{"shelly_id":"sh","voie":0,"on":false}"#), Some(("sh".into(), 0, false)));
        assert_eq!(demande("santuario/shelly/1/ch0/state", br#"{"shelly_id":"sh","voie":0,"on":false}"#), None);
        for t in [&b""[..], b"0", br#"{"shelly_id":"sh","voie":0}"#, br#"{"shelly_id":"sh","voie":300,"on":true}"#, br#"{"shelly_id":"sh","voie":0,"on":"off"}"#] {
            assert_eq!(demande(s, t), None);
        }
        let mut e = EtatReglages::new(&DeyeConfig::default());
        e.arrets.extend([("sh".into(), 1), ("autre".into(), 0)]);
        assert_eq!(e.arrets_de("sh"), BTreeSet::from([1]), "un autre Shelly ne compte pas");
    }
}
