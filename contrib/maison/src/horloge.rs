//! Heure du service et jours locaux. `SANTUARIO_HORLOGE` (ms Unix) fixe l'heure de départ pour le banc
//! d'essai, qui avance ensuite normalement ; elle est absente en production.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Days, Local, NaiveDate, NaiveTime, TimeZone};

fn systeme_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn maintenant_ms() -> i64 {
    static DECALAGE: OnceLock<i64> = OnceLock::new();
    let d = DECALAGE.get_or_init(|| std::env::var("SANTUARIO_HORLOGE").ok().and_then(|x| x.parse::<i64>().ok()).map_or(0, |t| t - systeme_ms()));
    systeme_ms() + d
}

pub fn local(ts_ms: i64) -> DateTime<Local> {
    DateTime::from_timestamp_millis(ts_ms).unwrap_or_default().with_timezone(&Local)
}

pub fn jour(ts_ms: i64) -> NaiveDate {
    local(ts_ms).date_naive()
}

/// Début du jour local, en secondes Unix. Un jour de changement d'heure dure 23 ou 25 h.
pub fn minuit(j: NaiveDate) -> i64 {
    let m = j.and_time(NaiveTime::MIN);
    // Heure qui n'existe pas (pays où l'heure change à minuit) : première heure valable.
    Local.from_local_datetime(&m).earliest().or_else(|| Local.from_local_datetime(&(m + chrono::Duration::hours(1))).earliest()).map_or(0, |d| d.timestamp())
}

/// Début et fin du jour local, en secondes Unix.
pub fn bornes(j: NaiveDate) -> (i64, i64) {
    (minuit(j), minuit(j + Days::new(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jours_de_changement_d_heure() {
        // Poste et Pi5 réglés sur Europe/Paris.
        let duree = |a, m, j| { let (d, f) = bornes(NaiveDate::from_ymd_opt(a, m, j).unwrap()); (f - d) / 3600 };
        assert_eq!((duree(2026, 12, 27), duree(2026, 3, 29), duree(2026, 10, 25)), (24, 23, 25));
    }

    #[test]
    fn l_unite_ne_fixe_pas_l_heure() {
        assert!(!include_str!("../santuario-maison.service").contains("HORLOGE"));
    }
}
