//! Instants donnés par le modèle (heure locale du Pi5) et heures affichées.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

/// Instant en ms Unix. Formats admis : `maintenant` ; `-90min`, `-2h`, `-3j` (ou `-3d`, `-45s`) ;
/// `AAAA-MM-JJ` (minuit) ; `AAAA-MM-JJ HH:MM[:SS]` (ou avec `T`) ; `HH:MM` (dernière occurrence
/// passée) ; un nombre de ms Unix.
pub fn instant(texte: &str, maintenant: DateTime<Local>) -> Result<i64, String> {
    let t = texte.trim();
    let refus = || format!("instant « {t} » illisible : AAAA-MM-JJ HH:MM, AAAA-MM-JJ, HH:MM, -2h, -30min, -3j ou maintenant");
    if t.is_empty() {
        return Err(refus());
    }
    if t == "maintenant" || t == "now" {
        return Ok(maintenant.timestamp_millis());
    }
    if let Some(r) = t.strip_prefix('-') {
        let chiffres: String = r.chars().take_while(char::is_ascii_digit).collect();
        let n: i64 = chiffres.parse().map_err(|_| refus())?;
        let s = match &r[chiffres.len()..] {
            "s" => n,
            "min" | "m" => n * 60,
            "h" => n * 3600,
            "j" | "d" => n * 86_400,
            _ => return Err(refus()),
        };
        return Ok(maintenant.timestamp_millis() - s * 1000);
    }
    if t.len() >= 12 && t.chars().all(|c| c.is_ascii_digit()) {
        return t.parse().map_err(|_| refus());
    }
    let local = |n: NaiveDateTime| Local.from_local_datetime(&n).earliest().map(|d| d.timestamp_millis()).ok_or_else(refus);
    if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return local(d.and_time(NaiveTime::MIN));
    }
    for f in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(n) = NaiveDateTime::parse_from_str(t, f) {
            return local(n);
        }
    }
    for f in ["%H:%M:%S", "%H:%M"] {
        if let Ok(h) = NaiveTime::parse_from_str(t, f) {
            let aujourdhui = local(maintenant.date_naive().and_time(h))?;
            return Ok(if aujourdhui > maintenant.timestamp_millis() { aujourdhui - 86_400_000 } else { aujourdhui });
        }
    }
    Err(refus())
}

/// `AAAA-MM-JJ HH:MM:SS`, heure locale.
pub fn texte(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_else(|| ms.to_string())
}

/// Heure UTC de daly-bms-server (`AAAA-MM-JJ HH:MM:SS`, journal des alertes) en heure locale ;
/// un texte d'une autre forme est rendu tel quel, avec « UTC ».
pub fn depuis_utc(t: &str) -> String {
    NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S").map_or_else(|_| format!("{t} UTC"), |n| texte(n.and_utc().timestamp_millis()))
}

/// `JJ/MM HH:MM`, heure locale (points d'une courbe).
pub fn court(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map(|d| d.format("%d/%m %H:%M").to_string()).unwrap_or_else(|| ms.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let m = Local.with_ymd_and_hms(2026, 12, 24, 8, 0, 0).unwrap();
        let ms = |a, mo, j, h, mi| Local.with_ymd_and_hms(a, mo, j, h, mi, 0).unwrap().timestamp_millis();
        assert_eq!(instant("maintenant", m), Ok(m.timestamp_millis()));
        assert_eq!(instant("-2h", m), Ok(ms(2026, 12, 24, 6, 0)));
        assert_eq!(instant("-30min", m), Ok(ms(2026, 12, 24, 7, 30)));
        assert_eq!(instant("-1j", m), Ok(ms(2026, 12, 23, 8, 0)));
        assert_eq!(instant("2026-12-24", m), Ok(ms(2026, 12, 24, 0, 0)));
        assert_eq!(instant("2026-12-24 03:00", m), Ok(ms(2026, 12, 24, 3, 0)));
        assert_eq!(instant("2026-12-24T03:00:00", m), Ok(ms(2026, 12, 24, 3, 0)));
        assert_eq!(instant("03:00", m), Ok(ms(2026, 12, 24, 3, 0)));
        // Heure à venir aujourd'hui : la veille.
        assert_eq!(instant("21:00", m), Ok(ms(2026, 12, 23, 21, 0)));
        assert_eq!(instant("1798096010501", m), Ok(1_798_096_010_501));
        assert!(instant("hier", m).is_err());
        assert!(instant("-2semaines", m).is_err());
        assert_eq!(texte(ms(2026, 12, 24, 3, 5)), "2026-12-24 03:05:00");
        assert_eq!(court(ms(2026, 12, 24, 3, 5)), "24/12 03:05");
    }

    #[test]
    fn heure_utc_en_locale() {
        for (a, mo, j, h) in [(2026, 12, 31, 12), (2026, 12, 31, 23), (2026, 7, 14, 22)] {
            let u = chrono::Utc.with_ymd_and_hms(a, mo, j, h, 43, 32).unwrap();
            assert_eq!(depuis_utc(&u.format("%Y-%m-%d %H:%M:%S").to_string()), texte(u.timestamp_millis()));
        }
        assert_eq!(depuis_utc("hier"), "hier UTC");
    }
}
