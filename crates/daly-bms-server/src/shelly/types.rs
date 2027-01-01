//! Types de données pour les compteurs d'énergie Shelly Pro 2PM (2 canaux).

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Données d'un canal Shelly Pro 2PM.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShellyChannelData {
    /// Relais fermé (ON) ou ouvert (OFF).
    pub output:             bool,
    /// Puissance active instantanée (W).
    pub power_w:            f32,
    /// Tension secteur (V) ; `None` si le Shelly n'en mesure pas (voir [`tension_secteur`]).
    pub voltage_v:          Option<f32>,
    /// Courant (A).
    pub current_a:          f32,
    /// Facteur de puissance.
    pub power_factor:       f32,
    /// Énergie totale consommée depuis la remise à zéro (Wh).
    pub energy_wh:          f64,
    /// Énergie retournée au réseau (Wh).
    pub returned_wh:        f64,
}

impl ShellyChannelData {
    /// Lit l'état d'un canal (`switch`) ; `None` si l'état du relais n'y est pas.
    pub fn lire(json: &serde_json::Value) -> Option<Self> {
        let n = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0);
        Some(Self {
            output:       json["output"].as_bool()?,
            power_w:      n(&json["apower"]) as f32,
            voltage_v:    tension_secteur(&json["voltage"]),
            current_a:    n(&json["current"]) as f32,
            power_factor: n(&json["pf"]) as f32,
            energy_wh:    n(&json["aenergy"]["total"]),
            returned_wh:  n(&json["ret_aenergy"]["total"]),
        })
    }
}

/// Sous cette valeur, la « tension » annoncée n'est pas celle du secteur.
const TENSION_SECTEUR_MIN_V: f64 = 50.0;

/// Tension d'un canal, lue dans le JSON du Shelly. Sans tension sur ses bornes de mesure, il
/// annonce 0 V (et une fréquence quelconque) relais fermé : ce n'est pas une mesure du réseau.
fn tension_secteur(v: &serde_json::Value) -> Option<f32> {
    v.as_f64().filter(|x| *x >= TENSION_SECTEUR_MIN_V).map(|x| x as f32)
}

/// Snapshot complet d'un Shelly Pro 2PM (2 canaux).
#[derive(Debug, Clone, Serialize)]
pub struct ShellyEmSnapshot {
    pub id:           u8,
    pub name:         String,
    pub shelly_id:    String,
    pub timestamp:    DateTime<Local>,
    pub channel_0:    ShellyChannelData,
    pub channel_1:    ShellyChannelData,
    pub rssi:         Option<i32>,
    pub total_power_w: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tension_non_mesuree_n_est_pas_zero() {
        assert_eq!(tension_secteur(&json!({"voltage": 231.4})["voltage"]), Some(231.4));
        // Relevé réel du 31/12/2026 : relais fermé, 0 V, 11,8 Hz.
        let r = json!({"id": 0, "output": true, "apower": 0.0, "voltage": 0.0, "freq": 11.8});
        assert_eq!(tension_secteur(&r["voltage"]), None);
        assert_eq!(tension_secteur(&json!(2.5)), None);
        assert_eq!(tension_secteur(&r["absente"]), None);
        assert!(serde_json::to_value(ShellyChannelData::default()).unwrap()["voltage_v"].is_null());
    }
}
