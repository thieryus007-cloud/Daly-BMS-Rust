//! Décision de home-rules pour le chauffe-eau (phase 6 du socle de supervision).
//!
//! home-rules (programme `chauffe-eau-programme`, bloc `Decision`) publie, retenu, sur
//! `santuario/home-rules/decision/lg:chauffe-eau` :
//! `{appareil, valeur, raison, automatisme, etat, ts, periode_s}` — `valeur` = `VACATION`,
//! `HEAT_PUMP` ou `TURBO`, `etat` = état de l'automatisme (`observation` ou `actif`), `ts` en
//! ms Unix, republié toutes les `periode_s` (60 s).
//!
//! Interrupteur `water_heater.pilote` : `energy-manager` (ses règles, défaut) ou
//! `automatismes`. En `automatismes`, la décision remplace la cible de la règle seulement si
//! elle est lisible, d'un automatisme **actif** et âgée d'au plus `decision_max_age_secs` ;
//! sinon retour automatique aux règles d'energy-manager. Les garde-fous restent appliqués
//! quelle que soit la source : plafond du verrou de décharge, délai entre deux bascules,
//! tolérance de démarrage, coupure rapide (toutes les 30 s).
//!
//! En retour, energy-manager publie, retenu et seulement quand il change, l'état de sa règle sur
//! [`ETAT_TOPIC`] (voir [`etat_json`]) : home-rules compare sa table aux seuils d'energy-manager
//! (`regle_mode`, plafond du verrou compris) et non au mode relu, qui suit la décision publiée.

use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};

use crate::bus::AppBus;
use crate::types::WaterHeaterMode;

/// Pilote du chauffe-eau.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pilote {
    /// Règles d'energy-manager (comme avant la phase 6).
    #[default]
    EnergyManager,
    /// Décision de home-rules, avec retour automatique aux règles si elle manque.
    Automatismes,
}

/// État de la règle du chauffe-eau, retenu, publié à chaque changement.
pub const ETAT_TOPIC: &str = "santuario/em/water_heater/regle";

/// État publié sur [`ETAT_TOPIC`]. Modes en 0 VACATION, 1 HEAT_PUMP, 2 TURBO (comme
/// `santuario/em/water_heater/mode`) : `mode` et `raison` = cible appliquée par energy-manager
/// depuis `source` (`automatismes` ou `energy-manager`) ; `regle_mode` et `regle_raison` = ce que
/// donneraient ses propres règles (verrou compris) ; `plafond` = mode maximal du verrou après une
/// coupure pour décharge (null sans verrou) ; `retour` = raison du retour aux règles
/// d'energy-manager quand le pilote est `automatismes` (null sinon) ; `seuils` = seuils de la règle
/// en service et leur source (`automatismes` : publiés par home-rules, `energy-manager` : fichier,
/// voir [`super::seuils`]) ; `garantie` = état de la chauffe garantie en une phrase (voir
/// [`super::garantie::Suivi::texte`]) ; `manuel` = mode manuel en cours en une phrase (« aucun » sinon,
/// voir [`super::manuel`]). Aucun horodatage : le texte ne change qu'avec l'état, donc home-rules
/// ne reçoit un message qu'à un vrai changement.
pub fn etat_json(
    pilote: Pilote,
    source: &str,
    applique: (WaterHeaterMode, &str),
    regle: (WaterHeaterMode, &str),
    plafond: Option<WaterHeaterMode>,
    retour: Option<&str>,
    seuils: (super::seuils::Seuils, &str),
    garantie: &str,
    manuel: &str,
) -> String {
    let mut s = serde_json::to_value(seuils.0).unwrap_or_default();
    if let Some(o) = s.as_object_mut() {
        o.insert("source".into(), seuils.1.into());
    }
    serde_json::json!({
        "pilote": pilote.as_str(),
        "source": source,
        "mode": applique.0.to_venus_state(),
        "raison": applique.1,
        "regle_mode": regle.0.to_venus_state(),
        "regle_raison": regle.1,
        "plafond": plafond.map(WaterHeaterMode::to_venus_state),
        "retour": retour,
        "seuils": s,
        "garantie": garantie,
        "manuel": manuel,
    })
    .to_string()
}

/// Dernier état publié, remis à jour pour un mode manuel qui commence ou finit entre deux cycles.
/// `None` : rien ne change.
pub fn etat_avec_manuel(etat: &str, manuel: Option<&super::manuel::Manuel>) -> Option<String> {
    let mut v: serde_json::Value = serde_json::from_str(etat).ok()?;
    let texte = manuel.map_or_else(|| "aucun".to_string(), super::manuel::Manuel::texte);
    if v["manuel"] == texte.as_str() {
        return None;
    }
    v["manuel"] = texte.into();
    if let Some(m) = manuel {
        v["mode"] = m.mode.to_venus_state().into();
        v["raison"] = super::manuel::RAISON.into();
    }
    Some(v.to_string())
}

impl Pilote {
    pub fn as_str(self) -> &'static str {
        match self {
            Pilote::EnergyManager => "energy-manager",
            Pilote::Automatismes => "automatismes",
        }
    }
}

/// Une décision reçue de home-rules.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub mode: WaterHeaterMode,
    pub raison: Option<String>,
    pub automatisme: Option<String>,
    /// Automatisme actif (`etat` = `actif`) ; en observation, la décision n'est jamais appliquée.
    pub actif: bool,
    /// Heure de publication (champ `ts`).
    pub ts: DateTime<Utc>,
}

/// Décision tirée d'un message. Mode strict : `valeur` doit être exactement `VACATION`,
/// `HEAT_PUMP` ou `TURBO` (jamais de mode par défaut sur une valeur inconnue).
pub fn parse(payload: &[u8]) -> Result<Decision, String> {
    let v: serde_json::Value = serde_json::from_slice(payload).map_err(|e| format!("JSON illisible : {e}"))?;
    let mode = match v.get("valeur").and_then(|x| x.as_str()) {
        Some("VACATION") => WaterHeaterMode::Vacation,
        Some("HEAT_PUMP") => WaterHeaterMode::HeatPump,
        Some("TURBO") => WaterHeaterMode::Turbo,
        autre => return Err(format!("valeur inattendue : {autre:?}")),
    };
    let ts_ms = v.get("ts").and_then(|x| x.as_i64()).ok_or("ts absent")?;
    let ts = Utc.timestamp_millis_opt(ts_ms).single().ok_or("ts invalide")?;
    let texte = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    Ok(Decision {
        mode,
        raison: texte("raison"),
        automatisme: texte("automatisme"),
        actif: v.get("etat").and_then(|x| x.as_str()) == Some("actif"),
        ts,
    })
}

/// Avance tolérée de l'horodatage d'une décision sur l'horloge locale (même machine).
const MAX_AVANCE_SECS: i64 = 60;

/// Décision applicable, ou raison du retour aux règles d'energy-manager (None : pilote
/// `energy-manager`, rien à signaler).
pub fn choisir(
    pilote: Pilote,
    d: Option<&Decision>,
    now: DateTime<Utc>,
    max_age_secs: u64,
) -> Result<&Decision, Option<String>> {
    if pilote == Pilote::EnergyManager {
        return Err(None);
    }
    let Some(d) = d else { return Err(Some("décision de home-rules absente".into())) };
    if !d.actif {
        return Err(Some("automatisme de home-rules pas actif (observation)".into()));
    }
    let age = (now - d.ts).num_seconds();
    if age < -MAX_AVANCE_SECS {
        return Err(Some(format!("décision datée de {} s dans le futur", -age)));
    }
    if age > max_age_secs as i64 {
        return Err(Some(format!("décision périmée ({age} s > {max_age_secs} s)")));
    }
    Ok(d)
}

/// Dernière décision reçue (None : jamais reçue, effacée ou illisible).
pub type Dernier = Arc<RwLock<Option<Decision>>>;

/// Lit `topic` sur le bus MQTT et garde la dernière décision. Un message vide ou illisible
/// efface la précédente : rien d'inconnu n'est appliqué.
pub async fn task(topic: String, bus: AppBus, dernier: Dernier) {
    let mut rx = bus.subscribe_mqtt();
    info!("Water heater: décision de home-rules lue sur {topic}");
    loop {
        let msg = match rx.recv().await {
            Ok(m) => m,
            Err(broadcast::error::RecvError::Lagged(n)) => {
                warn!("water heater decision subscriber lagged, dropped {n} message(s)");
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => break,
        };
        if msg.topic != topic {
            continue;
        }
        let lu = if msg.payload.is_empty() {
            None
        } else {
            match parse(&msg.payload) {
                Ok(d) => Some(d),
                Err(e) => {
                    warn!("Water heater: décision de home-rules ignorée ({e})");
                    None
                }
            }
        };
        *dernier.write().await = lu;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::water_heater::seuils::Seuils;

    const SEUILS: Seuils = Seuils {
        soc_min_pct: 90.0,
        irradiance_min_wm2: 200.0,
        temp_max_c: 60.0,
        turbo_soc_enter_pct: 95.0,
        turbo_soc_exit_pct: 92.0,
        garantie_jours: 2.0,
        garantie_consigne_c: 45.0,
        garantie_batterie_pct: 5.0,
        garantie_soc_min_pct: 50.0,
    };

    #[test]
    fn etat_publie_pour_home_rules() {
        let v: serde_json::Value = serde_json::from_str(&etat_json(
            Pilote::Automatismes,
            "automatismes",
            (WaterHeaterMode::Vacation, "hors créneau du plan"),
            (WaterHeaterMode::HeatPump, "verrou après coupure pour décharge"),
            Some(WaterHeaterMode::HeatPump),
            None,
            (SEUILS, "automatismes"),
            "demain à partir de 12 h sans chauffe solaire d'ici là",
            "aucun",
        ))
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "pilote": "automatismes", "source": "automatismes", "mode": 0,
                "raison": "hors créneau du plan", "regle_mode": 1,
                "regle_raison": "verrou après coupure pour décharge", "plafond": 1, "retour": null,
                "seuils": {
                    "soc_min_pct": 90.0, "irradiance_min_wm2": 200.0, "temp_max_c": 60.0,
                    "turbo_soc_enter_pct": 95.0, "turbo_soc_exit_pct": 92.0, "garantie_jours": 2.0,
                    "garantie_consigne_c": 45.0, "garantie_batterie_pct": 5.0, "garantie_soc_min_pct": 50.0,
                    "source": "automatismes",
                },
                "garantie": "demain à partir de 12 h sans chauffe solaire d'ici là",
                "manuel": "aucun",
            })
        );
        let retour = etat_json(
            Pilote::Automatismes,
            "energy-manager",
            (WaterHeaterMode::Turbo, "batterie pleine"),
            (WaterHeaterMode::Turbo, "batterie pleine"),
            None,
            Some("décision de home-rules absente"),
            (SEUILS, "energy-manager"),
            "désactivée",
            "TURBO jusqu'à 16 h 30",
        );
        let v: serde_json::Value = serde_json::from_str(&retour).unwrap();
        assert_eq!((v["mode"].as_i64(), v["regle_mode"].as_i64(), v["plafond"].is_null()), (Some(2), Some(2), true));
        assert_eq!(v["retour"], "décision de home-rules absente");
        assert_eq!(v["manuel"], "TURBO jusqu'à 16 h 30");
        assert_eq!(retour, etat_json(Pilote::Automatismes, "energy-manager", (WaterHeaterMode::Turbo, "batterie pleine"),
            (WaterHeaterMode::Turbo, "batterie pleine"), None, Some("décision de home-rules absente"),
            (SEUILS, "energy-manager"), "désactivée", "TURBO jusqu'à 16 h 30"),
            "même état, même texte : aucune republication");
        let autres = etat_json(Pilote::Automatismes, "energy-manager", (WaterHeaterMode::Turbo, "batterie pleine"),
            (WaterHeaterMode::Turbo, "batterie pleine"), None, Some("décision de home-rules absente"),
            (Seuils { soc_min_pct: 85.0, ..SEUILS }, "automatismes"), "désactivée", "TURBO jusqu'à 16 h 30");
        assert_ne!(retour, autres, "seuils changés : état republié");

        let fin = etat_avec_manuel(&retour, None).expect("mode manuel fini entre deux cycles");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&fin).unwrap()["manuel"], "aucun");
        assert_eq!(etat_avec_manuel(&fin, None), None);
        let t = Utc.timestamp_opt(1_798_100_000, 0).unwrap();
        let m = super::super::manuel::Manuel { mode: WaterHeaterMode::HeatPump, depuis: t, jusqua: t, par: String::new() };
        let v: serde_json::Value = serde_json::from_str(&etat_avec_manuel(&fin, Some(&m)).unwrap()).unwrap();
        assert_eq!((&v["mode"], &v["raison"], &v["regle_mode"]), (&serde_json::json!(1), &serde_json::json!("mode manuel"), &serde_json::json!(2)));
    }

    fn message(valeur: &str, etat: &str, ts: DateTime<Utc>) -> Vec<u8> {
        serde_json::json!({
            "appareil": "lg:chauffe-eau", "valeur": valeur, "raison": "hors créneau du plan",
            "automatisme": "chauffe-eau-programme", "etat": etat, "ts": ts.timestamp_millis(), "periode_s": 60,
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn parse_strict() {
        let t = Utc.timestamp_opt(1_798_100_000, 0).unwrap();
        let d = parse(&message("HEAT_PUMP", "actif", t)).unwrap();
        assert_eq!(
            d,
            Decision {
                mode: WaterHeaterMode::HeatPump,
                raison: Some("hors créneau du plan".into()),
                automatisme: Some("chauffe-eau-programme".into()),
                actif: true,
                ts: t,
            }
        );
        assert!(!parse(&message("TURBO", "observation", t)).unwrap().actif);
        assert!(parse(&message("heat_pump", "actif", t)).is_err(), "valeur inconnue refusée");
        assert!(parse(br#"{"valeur": "TURBO"}"#).is_err(), "ts exigé");
        assert!(parse(b"pas du json").is_err());
    }

    #[test]
    fn choisir_et_retour_automatique() {
        let now = Utc.timestamp_opt(1_798_100_000, 0).unwrap();
        let s = |n: i64| now - chrono::Duration::seconds(n);
        let d = |actif: bool, age: i64| Decision { mode: WaterHeaterMode::Turbo, raison: None, automatisme: None, actif, ts: s(age) };
        // Pilote energy-manager : jamais de décision, rien à signaler.
        assert_eq!(choisir(Pilote::EnergyManager, Some(&d(true, 10)), now, 180), Err(None));
        // Automatismes : décision fraîche d'un automatisme actif appliquée.
        let ok = d(true, 180);
        assert_eq!(choisir(Pilote::Automatismes, Some(&ok), now, 180), Ok(&ok));
        // Retours automatiques.
        let e = |r: Result<&Decision, Option<String>>| r.unwrap_err().unwrap();
        assert!(e(choisir(Pilote::Automatismes, None, now, 180)).contains("absente"));
        assert!(e(choisir(Pilote::Automatismes, Some(&d(false, 10)), now, 180)).contains("observation"));
        assert!(e(choisir(Pilote::Automatismes, Some(&d(true, 181)), now, 180)).contains("périmée"));
        assert!(e(choisir(Pilote::Automatismes, Some(&d(true, -61)), now, 180)).contains("futur"));
        assert!(choisir(Pilote::Automatismes, Some(&d(true, -60)), now, 180).is_ok());
    }

    #[test]
    fn pilote_en_toml() {
        #[derive(Deserialize)]
        struct C {
            pilote: Pilote,
        }
        let c: C = toml::from_str("pilote = \"automatismes\"").unwrap();
        assert_eq!(c.pilote, Pilote::Automatismes);
        let c: C = toml::from_str("pilote = \"energy-manager\"").unwrap();
        assert_eq!(c.pilote, Pilote::EnergyManager);
        assert!(toml::from_str::<C>("pilote = \"moteur\"").is_err(), "valeur inconnue refusée au chargement");
    }
}
