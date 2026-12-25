//! Lever et coucher du soleil (équation du lever du soleil, précision de l'ordre de la minute,
//! réfraction comprise : −0,833°).

use chrono::{NaiveDate, NaiveTime};

/// Lever et coucher en secondes Unix (UTC) pour le jour civil `date`. `None` : nuit ou jour
/// polaire.
pub fn lever_coucher(date: NaiveDate, latitude: f64, longitude: f64) -> Option<(i64, i64)> {
    let midi = date.and_time(NaiveTime::from_hms_opt(12, 0, 0)?).and_utc().timestamp();
    #[allow(clippy::cast_precision_loss)]
    let j_date = midi as f64 / 86_400.0 + 2_440_587.5;
    // Jours depuis J2000 (01/01/2000 12:00) jusqu'au midi UTC de `date` : un entier. Le
    // `ceil(… + 0,0008)` de l'équation suppose une date julienne prise à minuit ; à midi, il
    // ajoutait un jour (lever et coucher du lendemain).
    let n = (j_date - 2_451_545.0).round();
    let j_etoile = n - longitude / 360.0;
    let m = (357.5291 + 0.985_600_28 * j_etoile).rem_euclid(360.0);
    let mr = m.to_radians();
    let c = 1.9148 * mr.sin() + 0.0200 * (2.0 * mr).sin() + 0.0003 * (3.0 * mr).sin();
    let lambda = (m + c + 180.0 + 102.9372).rem_euclid(360.0).to_radians();
    let j_transit = 2_451_545.0 + j_etoile + 0.0053 * mr.sin() - 0.0069 * (2.0 * lambda).sin();
    let sin_d = lambda.sin() * 23.4397_f64.to_radians().sin();
    let cos_d = sin_d.asin().cos();
    let phi = latitude.to_radians();
    let cos_w = ((-0.833_f64).to_radians().sin() - phi.sin() * sin_d) / (phi.cos() * cos_d);
    if !(-1.0..=1.0).contains(&cos_w) {
        return None;
    }
    let w = cos_w.acos().to_degrees();
    #[allow(clippy::cast_possible_truncation)]
    let unix = |j: f64| ((j - 2_440_587.5) * 86_400.0).round() as i64;
    Some((unix(j_transit - w / 360.0), unix(j_transit + w / 360.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Datelike};

    #[test]
    fn paris_17_decembre() {
        // Paris, 17/12/2026 : lever ≈ 07:40 UTC, coucher ≈ 15:54 UTC (éphémérides).
        let (l, c) = lever_coucher(NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(), 48.8566, 2.3522).unwrap();
        let l = DateTime::from_timestamp(l, 0).unwrap();
        let c = DateTime::from_timestamp(c, 0).unwrap();
        let minutes = |d: DateTime<chrono::Utc>| i64::from(d.format("%H").to_string().parse::<u8>().unwrap()) * 60
            + i64::from(d.format("%M").to_string().parse::<u8>().unwrap());
        assert!((minutes(l) - (7 * 60 + 40)).abs() <= 4, "lever {l}");
        assert!((minutes(c) - (15 * 60 + 54)).abs() <= 4, "coucher {c}");
        // L'heure seule ne suffit pas : elle ne bouge que d'une minute d'un jour à l'autre.
        assert_eq!(l.date_naive(), NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(), "jour du lever {l}");
        assert_eq!(c.date_naive(), NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(), "jour du coucher {c}");
    }

    #[test]
    fn jour_civil_sur_l_annee() {
        // Chaque jour de 2026 à Paris : lever et coucher tombent le jour demandé, et le coucher
        // suit le lever.
        let mut j = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        while j.year() == 2026 {
            let (l, c) = lever_coucher(j, 48.8566, 2.3522).unwrap();
            let jour = |t: i64| DateTime::from_timestamp(t, 0).unwrap().date_naive();
            assert_eq!((jour(l), jour(c)), (j, j), "{j}");
            assert!(l < c, "{j}");
            j = j.succ_opt().unwrap();
        }
    }

    #[test]
    fn nuit_polaire() {
        assert!(lever_coucher(NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(), 80.0, 0.0).is_none());
    }
}
