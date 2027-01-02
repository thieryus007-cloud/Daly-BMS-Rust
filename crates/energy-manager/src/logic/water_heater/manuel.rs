//! Mode manuel du chauffe-eau : un mode choisi pour une durée, qui passe devant toute la logique
//! (seuils, plan, décision de home-rules, chauffe garantie, coupure pour décharge).
//!
//! Demandé par `POST /api/v1/em/water_heater/manuel` : bouton du programme Logic-Mesh (home-rules)
//! ou application de la maison. Il finit à l'heure prévue, sur demande (`AUTO`), ou, s'il chauffe,
//! quand la batterie passe sous le plancher de la chauffe garantie (`garantie_soc_min_pct`) ou quand la
//! cuve atteint `garantie_consigne_c` avec une batterie sous le seuil de la règle solaire (`soc_min_pct`).
//! Retenu sur MQTT : un redémarrage ne l'oublie pas.

use std::sync::Arc;

use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, RwLock};
use tracing::warn;

use crate::bus::AppBus;
use crate::types::{EnergyState, MqttOutgoing, WaterHeaterMode};

/// Message retenu (vide : pas de mode manuel).
pub const TOPIC: &str = "santuario/persist/chauffe_eau_manuel";
/// Raison publiée et affichée pendant le mode manuel.
pub const RAISON: &str = "mode manuel";
const DUREE_MIN: std::ops::RangeInclusive<f64> = 5.0..=1440.0;

/// Réveille la tâche de contrôle : une demande s'applique tout de suite.
pub static REVEIL: Notify = Notify::const_new();

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manuel {
    pub mode: WaterHeaterMode,
    pub depuis: DateTime<Utc>,
    pub jusqua: DateTime<Utc>,
    /// Qui l'a demandé (« Logic-Mesh », « application »).
    pub par: String,
}

/// Corps de la demande : `mode` = `TURBO`, `HEAT_PUMP`, `VACATION` ou `AUTO` (retour à la logique).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Demande {
    pub mode: String,
    #[serde(default)]
    pub duree_min: Option<f64>,
    #[serde(default)]
    pub par: Option<String>,
}

impl Demande {
    /// `None` : retour à la logique. Mode strict : jamais de mode par défaut sur un mot inconnu.
    pub fn lire(&self, now: DateTime<Utc>) -> Result<Option<Manuel>, String> {
        let mode = match self.mode.as_str() {
            "AUTO" => return Ok(None),
            "TURBO" => WaterHeaterMode::Turbo,
            "HEAT_PUMP" => WaterHeaterMode::HeatPump,
            "VACATION" => WaterHeaterMode::Vacation,
            m => return Err(format!("mode « {m} » inconnu (TURBO, HEAT_PUMP, VACATION ou AUTO)")),
        };
        let duree = self.duree_min.ok_or("durée absente (duree_min)")?;
        if !DUREE_MIN.contains(&duree) {
            return Err(format!("durée de {duree} min refusée (5 min à 24 h)"));
        }
        let par = self.par.as_deref().unwrap_or("").trim().chars().take(40).collect();
        #[allow(clippy::cast_possible_truncation)]
        let duree = Duration::seconds((duree * 60.0) as i64);
        Ok(Some(Manuel { mode, depuis: now, jusqua: now + duree, par }))
    }
}

/// Pourquoi il finit, et s'il faut couper la chauffe tout de suite.
#[derive(Debug, PartialEq)]
pub struct Fin {
    pub raison: String,
    pub couper: bool,
}

/// Limites d'une chauffe manuelle.
#[derive(Debug, Clone, Copy)]
pub struct Limites {
    pub soc_min_pct: f64,
    /// Sous ce SOC, la cuve ne dépasse pas `plafond_c`.
    pub soc_plafond_pct: f64,
    pub plafond_c: f64,
}

impl Manuel {
    pub fn fin(&self, now: DateTime<Utc>, soc_pct: Option<f64>, cuve_c: Option<f64>, l: &Limites) -> Option<Fin> {
        if now >= self.jusqua {
            return Some(Fin { raison: "durée écoulée".into(), couper: false });
        }
        let chauffe = self.mode != WaterHeaterMode::Vacation;
        if !chauffe {
            return None;
        }
        if soc_pct.is_some_and(|s| s < l.soc_min_pct) {
            return Some(Fin { raison: format!("batterie sous {:.0} %", l.soc_min_pct), couper: true });
        }
        (soc_pct.is_some_and(|s| s < l.soc_plafond_pct) && cuve_c.is_some_and(|t| t >= l.plafond_c))
            .then(|| Fin { raison: format!("{:.0} °C atteints, batterie sous {:.0} %", l.plafond_c, l.soc_plafond_pct), couper: true })
    }

    /// « TURBO jusqu'à 16 h 30 » ; ne change qu'avec la demande.
    pub fn texte(&self) -> String {
        format!("{} jusqu'à {}", self.mode.to_lg_str(), self.jusqua.with_timezone(&Local).format("%-H h %M"))
    }

    pub fn statut(&self) -> serde_json::Value {
        serde_json::json!({
            "mode": self.mode.to_lg_str(), "depuis": self.depuis, "jusqua": self.jusqua, "par": self.par,
        })
    }
}

/// Remplace (ou efface) le mode manuel : état, message retenu, réveil de la tâche de contrôle.
pub async fn changer(nouveau: Option<Manuel>, bus: &AppBus, state: &Arc<RwLock<EnergyState>>) {
    let message = nouveau.as_ref().map(|m| serde_json::to_string(m).unwrap_or_default()).unwrap_or_default();
    {
        let mut s = state.write().await;
        s.water_heater_rule.manuel = nouveau.as_ref().map(Manuel::statut);
        s.water_heater_manuel = nouveau;
        s.water_heater_manuel_repris = true;
    }
    bus.publish(MqttOutgoing::raw(TOPIC, message, true)).await;
    REVEIL.notify_one();
}

/// Message retenu reçu au démarrage. Seul le premier compte : les suivants sont les nôtres.
pub async fn on_retained(payload: &str, state: &Arc<RwLock<EnergyState>>) {
    let mut s = state.write().await;
    if std::mem::replace(&mut s.water_heater_manuel_repris, true) || payload.trim().is_empty() {
        return;
    }
    match serde_json::from_str::<Manuel>(payload) {
        Ok(m) => {
            s.water_heater_rule.manuel = Some(m.statut());
            s.water_heater_manuel = Some(m);
            REVEIL.notify_one();
        }
        Err(e) => warn!("Water heater: mode manuel retenu illisible, ignoré : {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn a(h: u32, m: u32) -> DateTime<Utc> {
        Local.with_ymd_and_hms(2027, 1, 2, h, m, 0).unwrap().with_timezone(&Utc)
    }

    fn demande(json: &str) -> Result<Option<Manuel>, String> {
        serde_json::from_str::<Demande>(json).map_err(|e| e.to_string())?.lire(a(14, 30))
    }

    #[test]
    fn demandes_strictes() {
        let m = demande(r#"{"mode":"TURBO","duree_min":120,"par":"Logic-Mesh"}"#).unwrap().unwrap();
        assert_eq!((m.mode, m.jusqua, m.par.as_str()), (WaterHeaterMode::Turbo, a(16, 30), "Logic-Mesh"));
        assert_eq!(m.texte(), "TURBO jusqu'à 16 h 30");
        assert_eq!(demande(r#"{"mode":"AUTO"}"#), Ok(None));
        for refus in [
            r#"{"mode":"turbo","duree_min":60}"#,
            r#"{"mode":"TURBO"}"#,
            r#"{"mode":"TURBO","duree_min":0}"#,
            r#"{"mode":"TURBO","duree_min":1441}"#,
            r#"{"mode":"TURBO","duree_min":60,"autre":1}"#,
        ] {
            assert!(demande(refus).is_err(), "{refus}");
        }
    }

    #[test]
    fn fin_a_l_heure_ou_batterie_trop_basse() {
        let m = demande(r#"{"mode":"HEAT_PUMP","duree_min":60}"#).unwrap().unwrap();
        const L: Limites = Limites { soc_min_pct: 50.0, soc_plafond_pct: 90.0, plafond_c: 45.0 };
        let fin = |h, min, soc, cuve| m.fin(a(h, min), soc, cuve, &L);
        assert_eq!(fin(15, 0, Some(51.0), Some(44.0)), None);
        assert_eq!(fin(15, 0, None, None), None, "mesures absentes : on continue");
        assert_eq!(fin(15, 0, Some(89.0), Some(45.0)), Some(Fin { raison: "45 °C atteints, batterie sous 90 %".into(), couper: true }));
        assert_eq!(fin(15, 0, Some(90.0), Some(55.0)), None, "batterie remplie : pas de plafond");
        assert_eq!(fin(15, 0, Some(49.9), None), Some(Fin { raison: "batterie sous 50 %".into(), couper: true }));
        assert_eq!(fin(15, 30, Some(80.0), None), Some(Fin { raison: "durée écoulée".into(), couper: false }));
        let arret = demande(r#"{"mode":"VACATION","duree_min":60}"#).unwrap().unwrap();
        assert_eq!(arret.fin(a(15, 0), Some(20.0), Some(60.0), &L), None, "l'arrêt ne dépend pas de la batterie");
    }

    #[tokio::test]
    async fn seul_le_premier_message_retenu_compte() {
        let m = demande(r#"{"mode":"TURBO","duree_min":60}"#).unwrap().unwrap();
        let (texte, state) = (serde_json::to_string(&m).unwrap(), Arc::new(RwLock::new(EnergyState::default())));
        on_retained(&texte, &state).await;
        assert_eq!(state.read().await.water_heater_manuel, Some(m));
        // Arrêté depuis : l'écho de notre ancien message ne le relance pas.
        state.write().await.water_heater_manuel = None;
        on_retained(&texte, &state).await;
        assert_eq!(state.read().await.water_heater_manuel, None);
    }
}
