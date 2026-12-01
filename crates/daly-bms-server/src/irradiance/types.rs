//! Types pour le capteur d'irradiance RS485 (PRALRAN Solar Radiation Sensor).

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Snapshot d'une mesure d'irradiance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IrradianceSnapshot {
    /// Adresse Modbus du capteur (ex: 5 pour 0x05)
    pub address: u8,

    /// Nom configuré
    pub name: String,

    /// Instant de la mesure
    pub timestamp: DateTime<Local>,

    /// Irradiance solaire (W/m²)
    pub irradiance_wm2: f32,
}

/// Âge au-delà duquel la dernière mesure n'est plus l'irradiance actuelle (poll 5 s) :
/// capteur muet ou bus RS485 indisponible. Elle n'est alors plus publiée en MQTT et
/// `/api/v1/irradiance/status` répond `connected: false`.
pub const IRRADIANCE_MAX_AGE_SECS: i64 = 120;

impl IrradianceSnapshot {
    /// Âge de la mesure en secondes.
    pub fn age_secs(&self) -> i64 {
        (Local::now() - self.timestamp).num_seconds()
    }

    /// Mesure assez récente pour décrire l'irradiance actuelle.
    pub fn is_fresh(&self) -> bool {
        self.age_secs() <= IRRADIANCE_MAX_AGE_SECS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(age_secs: i64) -> IrradianceSnapshot {
        IrradianceSnapshot {
            address: 5,
            name: "PRALRAN".into(),
            timestamp: Local::now() - chrono::Duration::seconds(age_secs),
            irradiance_wm2: 672.0,
        }
    }

    #[test]
    fn freshness_follows_max_age() {
        assert!(snap(5).is_fresh());
        assert!(snap(IRRADIANCE_MAX_AGE_SECS - 1).is_fresh());
        assert!(!snap(IRRADIANCE_MAX_AGE_SECS + 5).is_fresh());
    }
}
