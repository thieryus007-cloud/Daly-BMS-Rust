//! Position du soleil (algorithme simplifié de la NOAA) et irradiance dans le plan d'un champ
//! (transposition de Hay-Davies). Azimuts comptés depuis le sud, positifs vers l'ouest (même
//! convention qu'Open-Meteo : −90 est, 0 sud, 90 ouest).

use std::f64::consts::PI;

const RAD: f64 = PI / 180.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    /// Angle zénithal, en degrés (0 : soleil au zénith, > 90 : sous l'horizon).
    pub zenith: f64,
    /// Azimut, en degrés depuis le sud (positif vers l'ouest).
    pub azimut: f64,
}

impl Position {
    /// Hauteur du soleil au-dessus de l'horizon, en degrés.
    pub fn hauteur(self) -> f64 {
        90.0 - self.zenith
    }
}

/// Orientation d'un champ PV.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Orientation {
    /// Inclinaison sur l'horizontale, en degrés.
    pub inclinaison: f64,
    /// Azimut, en degrés depuis le sud (positif vers l'ouest).
    pub azimut: f64,
}

/// Position du soleil à l'instant `ts` (secondes Unix, UTC).
pub fn position(ts: f64, latitude: f64, longitude: f64) -> Position {
    let jd = ts / 86_400.0 + 2_440_587.5;
    let jc = (jd - 2_451_545.0) / 36_525.0;
    let l0 = (280.46646 + jc * (36_000.769_83 + jc * 0.0003032)).rem_euclid(360.0);
    let m = 357.52911 + jc * (35_999.050_29 - 0.0001537 * jc);
    let e = 0.016708634 - jc * (0.000042037 + 0.0000001267 * jc);
    let c = (m * RAD).sin() * (1.914602 - jc * (0.004817 + 0.000014 * jc))
        + (2.0 * m * RAD).sin() * (0.019993 - 0.000101 * jc)
        + (3.0 * m * RAD).sin() * 0.000289;
    let longitude_vraie = l0 + c;
    let omega = 125.04 - 1934.136 * jc;
    let longitude_app = longitude_vraie - 0.00569 - 0.00478 * (omega * RAD).sin();
    let obliquite_moy = 23.0 + (26.0 + (21.448 - jc * (46.815 + jc * (0.00059 - jc * 0.001813))) / 60.0) / 60.0;
    let obliquite = obliquite_moy + 0.00256 * (omega * RAD).cos();
    let declinaison = ((obliquite * RAD).sin() * (longitude_app * RAD).sin()).asin();
    let y = ((obliquite / 2.0) * RAD).tan().powi(2);
    let equation_temps = 4.0
        / RAD
        * (y * (2.0 * l0 * RAD).sin() - 2.0 * e * (m * RAD).sin()
            + 4.0 * e * y * (m * RAD).sin() * (2.0 * l0 * RAD).cos()
            - 0.5 * y * y * (4.0 * l0 * RAD).sin()
            - 1.25 * e * e * (2.0 * m * RAD).sin());
    let minutes = ts.rem_euclid(86_400.0) / 60.0;
    let temps_solaire = (minutes + equation_temps + 4.0 * longitude).rem_euclid(1440.0);
    let angle_horaire = if temps_solaire / 4.0 < 0.0 { temps_solaire / 4.0 + 180.0 } else { temps_solaire / 4.0 - 180.0 };
    let lat = latitude * RAD;
    let cos_zenith = (lat.sin() * declinaison.sin() + lat.cos() * declinaison.cos() * (angle_horaire * RAD).cos()).clamp(-1.0, 1.0);
    let zenith = cos_zenith.acos();
    let denominateur = lat.cos() * zenith.sin();
    let azimut_nord = if denominateur.abs() < 1e-9 {
        180.0
    } else {
        let a = (((lat.sin() * cos_zenith) - declinaison.sin()) / denominateur).clamp(-1.0, 1.0).acos() / RAD;
        if angle_horaire > 0.0 { (a + 180.0).rem_euclid(360.0) } else { (540.0 - a).rem_euclid(360.0) }
    };
    Position { zenith: zenith / RAD, azimut: azimut_nord - 180.0 }
}

/// Irradiance (W/m²) dans le plan d'un champ, à partir du rayonnement global horizontal
/// (`ghi`), direct normal (`dni`) et diffus horizontal (`dhi`), pour une position du soleil.
/// Diffus du ciel selon Hay-Davies, albédo du sol 0,2.
pub fn plan_du_champ(ghi: f64, dni: f64, dhi: f64, soleil: Position, o: Orientation, jour_annee: u32) -> f64 {
    let beta = o.inclinaison * RAD;
    let z = soleil.zenith * RAD;
    let ciel_iso = (1.0 + beta.cos()) / 2.0;
    let sol = ghi.max(0.0) * 0.2 * (1.0 - beta.cos()) / 2.0;
    if soleil.zenith >= 90.0 {
        return dhi.max(0.0) * ciel_iso + sol;
    }
    let cos_incidence = z.cos() * beta.cos() + z.sin() * beta.sin() * ((soleil.azimut - o.azimut) * RAD).cos();
    let direct = dni.max(0.0) * cos_incidence.max(0.0);
    let i0 = 1367.0 * (1.0 + 0.033 * (2.0 * PI * f64::from(jour_annee) / 365.0).cos());
    let anisotropie = (dni.max(0.0) / i0).clamp(0.0, 1.0);
    let rb = cos_incidence.max(0.0) / z.cos().max(0.087);
    let diffus = dhi.max(0.0) * (anisotropie * rb + (1.0 - anisotropie) * ciel_iso);
    direct + diffus + sol
}

/// Jour de l'année (1 à 366) d'un instant UTC.
pub fn jour_annee(ts: i64) -> u32 {
    use chrono::Datelike;
    chrono::DateTime::from_timestamp(ts, 0).map(|d| d.ordinal()).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> f64 {
        chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp() as f64
    }

    #[test]
    fn midi_solaire_au_sud() {
        // Solstice d'été à 45° N, méridien de Greenwich : midi solaire vers 12:02 UTC,
        // soleil au sud, zénith ≈ 45 − 23,44.
        let p = position(ts("2026-06-21T12:02:00Z"), 45.0, 0.0);
        assert!(p.azimut.abs() < 2.0, "{p:?}");
        assert!((p.zenith - 21.56).abs() < 0.3, "{p:?}");
        // Équinoxe sur l'équateur : soleil presque au zénith à midi.
        let q = position(ts("2026-03-20T12:07:00Z"), 0.0, 0.0);
        assert!(q.zenith < 1.0, "{q:?}");
    }

    #[test]
    fn longitude_positive_vers_l_est() {
        // 15° E : midi solaire une heure plus tôt qu'à Greenwich ; 15° O : une heure plus tard.
        let est = position(ts("2026-06-21T11:02:00Z"), 45.0, 15.0);
        let ouest = position(ts("2026-06-21T13:02:00Z"), 45.0, -15.0);
        assert!(est.azimut.abs() < 2.0 && ouest.azimut.abs() < 2.0, "{est:?} {ouest:?}");
        let tot = position(ts("2026-06-21T11:02:00Z"), 45.0, -15.0);
        assert!(tot.azimut < -20.0, "à 15° O, 11:02 UTC est le matin : {tot:?}");
    }

    #[test]
    fn matin_a_l_est_soir_a_l_ouest() {
        let matin = position(ts("2026-06-21T06:00:00Z"), 45.0, 0.0);
        let soir = position(ts("2026-06-21T18:00:00Z"), 45.0, 0.0);
        assert!(matin.azimut < -60.0 && soir.azimut > 60.0, "{matin:?} {soir:?}");
        let nuit = position(ts("2026-12-21T00:00:00Z"), 45.0, 0.0);
        assert!(nuit.zenith > 90.0);
    }

    #[test]
    fn champ_horizontal_recoit_le_global() {
        let soleil = Position { zenith: 60.0, azimut: 10.0 };
        let (dni, dhi) = (600.0, 100.0);
        let ghi = dni * (60.0 * RAD).cos() + dhi;
        let g = plan_du_champ(ghi, dni, dhi, soleil, Orientation { inclinaison: 0.0, azimut: 0.0 }, 355);
        assert!((g - ghi).abs() < 1.0, "{g} {ghi}");
        // Incliné plein sud avec un soleil bas au sud : plus que l'horizontal.
        let i = plan_du_champ(ghi, dni, dhi, soleil, Orientation { inclinaison: 40.0, azimut: 0.0 }, 355);
        assert!(i > ghi * 1.3, "{i} {ghi}");
        // Tourné au nord : moins que l'horizontal.
        let n = plan_du_champ(ghi, dni, dhi, soleil, Orientation { inclinaison: 40.0, azimut: 180.0 }, 355);
        assert!(n < ghi * 0.6, "{n}");
        // Nuit : seulement le diffus.
        let nuit = plan_du_champ(0.0, 0.0, 0.0, Position { zenith: 100.0, azimut: 0.0 }, Orientation { inclinaison: 30.0, azimut: 0.0 }, 1);
        assert_eq!(nuit, 0.0);
    }
}
