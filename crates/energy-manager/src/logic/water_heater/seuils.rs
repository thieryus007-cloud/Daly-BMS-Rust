//! Seuils de la règle du chauffe-eau publiés par home-rules (phase 9.3 du socle de supervision).
//!
//! Le programme `chauffe-eau-programme` (bloc `Publication`) publie, retenu et seulement quand ils
//! changent, les curseurs de sa table sur [`SEUILS_TOPIC`] :
//! `{soc_min_pct, irradiance_min_wm2, temp_max_c, turbo_soc_enter_pct, turbo_soc_exit_pct}`.
//!
//! Interrupteur `water_heater.seuils_pilote` (rechargeable à chaud) : `energy-manager` (seuils du
//! fichier de configuration, défaut) ou `automatismes` : les seuils reçus remplacent ceux du
//! fichier dans la configuration en service, donc partout où elle est lue : règle d'energy-manager
//! (retour automatique quand la décision de home-rules manque), état publié pour la comparaison de
//! home-rules ([`super::decision::ETAT_TOPIC`]), `/api/rules-status`, ancrage « cuve à température
//! cible » du poller LG. Un document illisible, incomplet ou hors bornes est refusé (journalisé à
//! chaque nouveau refus) : les seuils en service ne changent pas. Un document vide (retenu
//! effacé) rend ceux du fichier. Les autres réglages du chauffe-eau restent ceux du fichier.

use chrono::{DateTime, Utc};
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};

use super::decision::Pilote;
use crate::config::WaterHeaterConfig;
use crate::types::MqttIncoming;

/// Seuils publiés par home-rules, retenus.
pub const SEUILS_TOPIC: &str = "santuario/em/water_heater/seuils";

/// Les cinq seuils de la règle que le programme règle avec ses curseurs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Seuils {
    pub soc_min_pct: f64,
    pub irradiance_min_wm2: f64,
    pub temp_max_c: f64,
    pub turbo_soc_enter_pct: f64,
    pub turbo_soc_exit_pct: f64,
}

/// Clé du document et bornes acceptées (incluses).
const BORNES: [(&str, f64, f64); 5] = [
    ("soc_min_pct", 0.0, 100.0),
    ("irradiance_min_wm2", 0.0, 1500.0),
    ("temp_max_c", 30.0, 80.0),
    ("turbo_soc_enter_pct", 0.0, 100.0),
    ("turbo_soc_exit_pct", 0.0, 100.0),
];

impl Seuils {
    pub fn de(cfg: &WaterHeaterConfig) -> Self {
        Seuils {
            soc_min_pct: cfg.soc_min_pct,
            irradiance_min_wm2: cfg.irradiance_min_wm2,
            temp_max_c: cfg.temp_max_c,
            turbo_soc_enter_pct: cfg.turbo_soc_enter_pct,
            turbo_soc_exit_pct: cfg.turbo_soc_exit_pct,
        }
    }

    pub fn appliquer(&self, cfg: &mut WaterHeaterConfig) {
        cfg.soc_min_pct = self.soc_min_pct;
        cfg.irradiance_min_wm2 = self.irradiance_min_wm2;
        cfg.temp_max_c = self.temp_max_c;
        cfg.turbo_soc_enter_pct = self.turbo_soc_enter_pct;
        cfg.turbo_soc_exit_pct = self.turbo_soc_exit_pct;
    }

    /// Texte pour le journal : `SOC 90 %, irradiance 200 W/m², cuve 60 °C, TURBO 95 / 92 %`.
    pub fn texte(&self) -> String {
        format!(
            "SOC {} %, irradiance {} W/m², cuve {} °C, TURBO {} / {} %",
            self.soc_min_pct, self.irradiance_min_wm2, self.temp_max_c, self.turbo_soc_enter_pct, self.turbo_soc_exit_pct
        )
    }
}

/// Seuils tirés d'un message. Strict : un objet avec exactement les cinq clés, chacune un nombre
/// dans ses bornes, et `turbo_soc_exit_pct` ≤ `turbo_soc_enter_pct` (comme la configuration).
pub fn parse(payload: &[u8]) -> Result<Seuils, String> {
    let v: serde_json::Value = serde_json::from_slice(payload).map_err(|e| format!("JSON illisible : {e}"))?;
    let o = v.as_object().ok_or("document attendu : un objet")?;
    if let Some(k) = o.keys().find(|k| !BORNES.iter().any(|(c, _, _)| c == k)) {
        return Err(format!("clé inattendue : {k}"));
    }
    let mut x = [0.0; 5];
    for (i, (k, min, max)) in BORNES.iter().enumerate() {
        let n = o.get(*k).and_then(|n| n.as_f64()).ok_or_else(|| format!("{k} absent ou pas un nombre"))?;
        if !(*min..=*max).contains(&n) {
            return Err(format!("{k} = {n} hors bornes [{min}, {max}]"));
        }
        x[i] = n;
    }
    let s = Seuils {
        soc_min_pct: x[0],
        irradiance_min_wm2: x[1],
        temp_max_c: x[2],
        turbo_soc_enter_pct: x[3],
        turbo_soc_exit_pct: x[4],
    };
    if s.turbo_soc_exit_pct > s.turbo_soc_enter_pct {
        return Err(format!(
            "turbo_soc_exit_pct ({}) doit être ≤ turbo_soc_enter_pct ({})",
            s.turbo_soc_exit_pct, s.turbo_soc_enter_pct
        ));
    }
    Ok(s)
}

/// Seuils du fichier, derniers seuils reçus de home-rules et dernier refus.
#[derive(Debug, Clone)]
pub struct EtatSeuils {
    /// Seuils du fichier de configuration (au démarrage et à chaque rechargement).
    pub fichier: Seuils,
    /// Derniers seuils valides reçus de home-rules, avec leur heure de réception.
    pub recus: Option<(Seuils, DateTime<Utc>)>,
    /// Raison du refus du dernier document (None : dernier document accepté, ou aucun).
    pub refus: Option<String>,
}

/// État partagé entre la tâche de lecture, le serveur (rechargement, statut) et le control_task.
/// Ordre des verrous : cet état, puis la configuration du chauffe-eau.
pub type Partage = Arc<RwLock<EtatSeuils>>;

impl EtatSeuils {
    pub fn new(cfg: &WaterHeaterConfig) -> Self {
        EtatSeuils { fichier: Seuils::de(cfg), recus: None, refus: None }
    }

    /// Seuils en service et leur source : ceux de home-rules si l'interrupteur est sur
    /// `automatismes` et qu'il y en a, sinon ceux du fichier.
    pub fn en_service(&self, pilote: Pilote) -> (Seuils, &'static str) {
        match (pilote, self.recus) {
            (Pilote::Automatismes, Some((s, _))) => (s, "automatismes"),
            _ => (self.fichier, "energy-manager"),
        }
    }

    /// Configuration relue du fichier : ses seuils sont notés, puis ceux en service appliqués.
    pub fn recharger(&mut self, cfg: &mut WaterHeaterConfig) {
        self.fichier = Seuils::de(cfg);
        self.en_service(cfg.seuils_pilote).0.appliquer(cfg);
    }

    /// Statut exposé par `/api/rules-status`.
    pub fn statut(&self, pilote: Pilote) -> serde_json::Value {
        let (_, source) = self.en_service(pilote);
        serde_json::json!({
            "pilote": pilote.as_str(),
            "source": source,
            "recus": self.recus.map(|(s, _)| s),
            "recus_ts": self.recus.map(|(_, t)| t),
            "refus": self.refus,
            "fichier": self.fichier,
        })
    }
}

/// Lit [`SEUILS_TOPIC`] et applique les seuils en service à la configuration partagée. `rx` est
/// créé avant le client MQTT : le document retenu, reçu à la connexion, n'est jamais manqué.
pub async fn task(
    mut rx: broadcast::Receiver<Arc<MqttIncoming>>,
    wh_cfg: Arc<RwLock<WaterHeaterConfig>>,
    etat: Partage,
) {
    info!("Water heater: seuils de home-rules lus sur {SEUILS_TOPIC}");
    loop {
        let msg = match rx.recv().await {
            Ok(m) => m,
            Err(broadcast::error::RecvError::Lagged(n)) => {
                warn!("water heater seuils subscriber lagged, dropped {n} message(s)");
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => break,
        };
        if msg.topic != SEUILS_TOPIC {
            continue;
        }
        let mut e = etat.write().await;
        if msg.payload.is_empty() {
            e.recus = None;
            e.refus = None;
            info!("Water heater: seuils de home-rules effacés");
        } else {
            match parse(&msg.payload) {
                Ok(s) => {
                    if e.recus.map(|(r, _)| r) != Some(s) {
                        info!("Water heater: seuils de home-rules reçus : {}", s.texte());
                    }
                    e.recus = Some((s, chrono::Utc::now()));
                    e.refus = None;
                }
                Err(why) => {
                    if e.refus.as_deref() != Some(why.as_str()) {
                        warn!("Water heater: seuils de home-rules refusés ({why}) — seuils en service inchangés");
                    }
                    e.refus = Some(why);
                    continue;
                }
            }
        }
        let mut c = wh_cfg.write().await;
        let (s, source) = e.en_service(c.seuils_pilote);
        if Seuils::de(&c) != s {
            s.appliquer(&mut c);
            info!("Water heater: seuils en service ({source}) : {}", s.texte());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"soc_min_pct":90,"irradiance_min_wm2":200,"temp_max_c":60,"turbo_soc_enter_pct":95,"turbo_soc_exit_pct":92}"#;

    #[test]
    fn document_strict() {
        let s = parse(DOC.as_bytes()).unwrap();
        assert_eq!(s, Seuils { soc_min_pct: 90.0, irradiance_min_wm2: 200.0, temp_max_c: 60.0, turbo_soc_enter_pct: 95.0, turbo_soc_exit_pct: 92.0 });
        assert_eq!(s.texte(), "SOC 90 %, irradiance 200 W/m², cuve 60 °C, TURBO 95 / 92 %");
        let refus = |t: &str| parse(t.as_bytes()).unwrap_err();
        assert!(refus("pas du json").starts_with("JSON illisible"));
        assert_eq!(refus("[1]"), "document attendu : un objet");
        assert_eq!(refus(&DOC.replace("}", r#","automatisme":"x"}"#)), "clé inattendue : automatisme");
        assert_eq!(refus(&DOC.replace(r#""temp_max_c":60,"#, "")), "temp_max_c absent ou pas un nombre");
        assert_eq!(refus(&DOC.replace("200", r#""200""#)), "irradiance_min_wm2 absent ou pas un nombre");
        assert_eq!(refus(&DOC.replace(":90", ":101")), "soc_min_pct = 101 hors bornes [0, 100]");
        assert_eq!(refus(&DOC.replace(":60", ":25")), "temp_max_c = 25 hors bornes [30, 80]");
        assert_eq!(
            refus(&DOC.replace(":92", ":96")),
            "turbo_soc_exit_pct (96) doit être ≤ turbo_soc_enter_pct (95)"
        );
        assert!(parse(&DOC.replace("92", "95").into_bytes()).is_ok(), "sortie égale à l'entrée admise");
    }

    #[test]
    fn seuils_en_service_selon_l_interrupteur() {
        let mut cfg = WaterHeaterConfig::default();
        let mut e = EtatSeuils::new(&cfg);
        let fichier = e.fichier;
        assert_eq!(e.en_service(Pilote::Automatismes), (fichier, "energy-manager"), "rien reçu : fichier");
        let recus = Seuils { soc_min_pct: 85.0, ..fichier };
        e.recus = Some((recus, Utc::now()));
        assert_eq!(e.en_service(Pilote::EnergyManager), (fichier, "energy-manager"));
        assert_eq!(e.en_service(Pilote::Automatismes), (recus, "automatismes"));

        // Rechargement : fichier relu, seuils de home-rules appliqués seulement en automatismes.
        cfg.irradiance_min_wm2 = 250.0;
        cfg.seuils_pilote = Pilote::Automatismes;
        e.recharger(&mut cfg);
        assert_eq!(e.fichier.irradiance_min_wm2, 250.0);
        assert_eq!(Seuils::de(&cfg), recus);
        assert_eq!(cfg.discharge_block_w, WaterHeaterConfig::default().discharge_block_w, "autres réglages : fichier");
        let mut cfg2 = WaterHeaterConfig { irradiance_min_wm2: 250.0, ..Default::default() };
        e.recharger(&mut cfg2);
        assert_eq!(Seuils::de(&cfg2), e.fichier, "interrupteur energy-manager : seuils du fichier");

        let st = e.statut(Pilote::Automatismes);
        assert_eq!(st["pilote"], "automatismes");
        assert_eq!(st["source"], "automatismes");
        assert_eq!(st["recus"]["soc_min_pct"], 85.0);
        assert_eq!(st["fichier"]["irradiance_min_wm2"], 250.0);
        assert!(st["refus"].is_null());
    }
}
