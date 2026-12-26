//! Bilan quotidien envoyé sur Telegram : production, consommation et SOC du jour.
//!
//! Envoi chaque jour à `[alerts] daily_report_time` (« HH:MM », 23:55 par défaut, heure locale du
//! Pi5 ; vide = désactivé), si `telegram_token` et `telegram_chat_id` sont renseignés. Période
//! couverte : minuit local → heure d'envoi. L'heure locale suit le fuseau du système
//! (Europe/Paris sur le Pi5) : l'envoi reste à 23:55 en heure d'été comme en heure d'hiver, et le
//! jour d'un changement d'heure la période fait 22 h 55 (fin mars) ou 24 h 55 (fin octobre). Lecture seule de metrics-store (données brutes, un point
//! toutes les 5 s) :
//!
//! - production : pic = max de `solar_total_w` (MPPT + micro-onduleurs) ; énergie = max de
//!   `solar_yield_kwh` (compteurs journaliers Victron, remis à zéro chaque soir entre 21 h et
//!   22 h, donc à 0 entre minuit et le lever du soleil) ;
//! - consommation : `house_power_w` (charges AC des deux réseaux, la « Maison » de la page
//!   Visualisation) ; pic = max ; énergie ≈ intégration par trapèzes, trous de plus de 60 s
//!   exclus (Victron ne fournit pas de compteur journalier) ;
//! - batterie : `venus_shunt_soc_percent` (SOC système, SmartShunt) : dernière valeur, min, max ;
//! - climatisation (seulement s'il y a lieu) : en hiver, climatiseurs que leur règle ne pilote
//!   pas (mode Manuel ou Observation), lus dans la configuration retenue des règles Toshiba ;
//! - automatismes : section de home-rules (`GET /api/bilan` sur la même période, adresse
//!   `[alerts] daily_report_home_rules_url`, vide = pas de section) : décisions et écarts des
//!   règles prioritaires, commandes, messages, erreurs, alertes, verdict des brouillons.
//!
//! Un redémarrage du service pendant la minute d'envoi peut faire manquer le bilan du jour.

use std::time::Duration;

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime, TimeZone};
use tracing::{info, warn};

use crate::config::AlertsConfig;
use crate::state::AppState;
use crate::toshiba_rules::{RulesConfig, UnitMode};

/// Écart maximal entre deux points pour intégrer l'énergie (au-delà : trou de données).
const MAX_GAP_MS: i64 = 60_000;
/// Nouvelles tentatives d'envoi si Telegram ne répond pas.
const SEND_ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_secs(300);

const JOURS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const MOIS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin",
    "juillet", "août", "septembre", "octobre", "novembre", "décembre",
];
/// Espace insécable avant les unités, espace fine insécable entre les milliers.
const NBSP: char = '\u{00A0}';
const NNBSP: char = '\u{202F}';

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub ts_ms: i64,
    pub value: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SeriesStats {
    pub min:  Option<Point>,
    pub max:  Option<Point>,
    pub last: Option<Point>,
    /// Intégrale en kWh d'une série en W, sur les intervalles d'au plus `MAX_GAP_MS`.
    pub energy_kwh: f64,
    /// Durée couverte par ces intervalles (ms).
    pub covered_ms: i64,
}

/// Min, max, dernière valeur et intégrale d'une série triée par date.
pub fn series_stats(points: &[(i64, f64)]) -> SeriesStats {
    let mut s = SeriesStats::default();
    for &(ts_ms, value) in points {
        if !value.is_finite() {
            continue;
        }
        let p = Point { ts_ms, value };
        if s.min.is_none_or(|m| value < m.value) {
            s.min = Some(p);
        }
        if s.max.is_none_or(|m| value > m.value) {
            s.max = Some(p);
        }
        if let Some(prev) = s.last {
            let dt = ts_ms - prev.ts_ms;
            if dt > 0 && dt <= MAX_GAP_MS {
                s.energy_kwh += (prev.value + value) / 2.0 * dt as f64 / 3_600_000_000.0;
                s.covered_ms += dt;
            }
        }
        s.last = Some(p);
    }
    s
}

pub struct ReportData {
    pub from:        DateTime<Local>,
    pub to:          DateTime<Local>,
    pub solar:       SeriesStats,
    pub solar_yield: SeriesStats,
    pub house:       SeriesStats,
    pub soc:         SeriesStats,
    /// Climatiseurs que leur règle ne pilote pas (hiver, mode Manuel ou Observation).
    pub clim_not_driven: Vec<(String, UnitMode)>,
}

fn hm(ts_ms: i64) -> String {
    Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_else(|| "?".into())
}

fn kwh(v: f64) -> String {
    format!("{v:.1}{NBSP}kWh").replace('.', ",")
}

fn pct(v: f64) -> String {
    format!("{v:.0}{NBSP}%")
}

fn watts(v: f64) -> String {
    let n = v.round() as i64;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(NNBSP);
        }
        out.push(c);
    }
    out.push(NBSP);
    out.push('W');
    out
}

fn peak(p: Option<Point>) -> String {
    p.map(|p| format!(" · pic {} à {}", watts(p.value), hm(p.ts_ms))).unwrap_or_default()
}

/// Texte du bilan (sans balise HTML : envoyé avec `parse_mode` HTML).
pub fn format_report(d: &ReportData) -> String {
    let mut out = format!(
        "📊 Bilan du {} {} {} ({} → {})\n\n",
        JOURS[d.from.weekday().num_days_from_monday() as usize],
        d.from.day(),
        MOIS[d.from.month0() as usize],
        d.from.format("%H:%M"),
        d.to.format("%H:%M"),
    );

    match (d.solar_yield.max, d.solar.max) {
        (None, None) => out.push_str("☀️ Production : données indisponibles\n"),
        (y, p) => out.push_str(&format!(
            "☀️ Production : {}{}\n",
            y.map(|y| kwh(y.value)).unwrap_or_else(|| "?".into()),
            peak(p),
        )),
    }

    match d.house.max {
        None => out.push_str("🏠 Consommation : données indisponibles\n"),
        Some(p) => {
            let period_ms = (d.to - d.from).num_milliseconds().max(1);
            let coverage = d.house.covered_ms as f64 / period_ms as f64;
            let partial = if coverage < 0.9 {
                format!(" (mesurée sur {}{NBSP}% de la période)", (coverage * 100.0).round() as i64)
            } else {
                String::new()
            };
            out.push_str(&format!(
                "🏠 Consommation : ≈{NBSP}{}{}{}\n",
                kwh(d.house.energy_kwh),
                partial,
                peak(Some(p)),
            ));
        }
    }

    match (d.soc.last, d.soc.min, d.soc.max) {
        (Some(l), Some(mn), Some(mx)) => out.push_str(&format!(
            "🔋 Batterie : {} à {} · min {} à {} · max {} à {}\n",
            pct(l.value), hm(l.ts_ms), pct(mn.value), hm(mn.ts_ms), pct(mx.value), hm(mx.ts_ms),
        )),
        _ => out.push_str("🔋 Batterie : données indisponibles\n"),
    }

    if !d.clim_not_driven.is_empty() {
        let units: Vec<String> = d
            .clim_not_driven
            .iter()
            .map(|(n, m)| match m {
                UnitMode::Manual => format!("{n} en mode Manuel"),
                UnitMode::Observe => format!("{n} en Observation"),
                UnitMode::Auto => format!("{n} en Automatique"),
            })
            .collect();
        out.push_str(&format!(
            "\n⚠️ Climatisation : {} — la règle ne pilote pas {} (page Toshiba pour {} remettre en Automatique)\n",
            units.join(", "),
            if units.len() > 1 { "ces unités" } else { "cette unité" },
            if units.len() > 1 { "les" } else { "la" },
        ));
    }
    out
}

/// `date` à l'heure locale `t` dans le fuseau `tz` ; heure répétée au passage à l'heure
/// d'hiver : la première ; heure sautée au passage à l'heure d'été : aucune.
fn local_at<Tz: TimeZone>(tz: &Tz, date: NaiveDate, t: NaiveTime) -> Option<DateTime<Tz>> {
    tz.from_local_datetime(&date.and_time(t)).earliest()
}

/// Minuit local du jour de `t`.
pub fn start_of_day<Tz: TimeZone>(t: DateTime<Tz>) -> DateTime<Tz> {
    local_at(&t.timezone(), t.date_naive(), NaiveTime::MIN).unwrap_or(t)
}

/// `"HH:MM"` → heure ; vide ou invalide → `None` (bilan désactivé).
pub fn parse_hhmm(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s.trim(), "%H:%M").ok()
}

/// Prochaine occurrence de `at` (heure locale), strictement après `now`. Instant absolu : le
/// décalage de son propre jour est appliqué, même si `now` est de l'autre côté d'un changement
/// d'heure.
pub fn next_occurrence<Tz: TimeZone>(now: DateTime<Tz>, at: NaiveTime) -> Option<DateTime<Tz>> {
    let tz = now.timezone();
    let mut date = now.date_naive();
    for _ in 0..3 {
        if let Some(t) = local_at(&tz, date, at) {
            if t > now {
                return Some(t);
            }
        }
        date = date.succ_opt()?;
    }
    None
}

fn gather(
    store: &metrics_store::MetricsStore,
    from: DateTime<Local>,
    to: DateTime<Local>,
) -> anyhow::Result<ReportData> {
    let reader = store.reader();
    let (a, b) = (from.timestamp_millis(), to.timestamp_millis());
    let load = |metric: &str| -> anyhow::Result<SeriesStats> {
        Ok(match reader.lookup_series_id(metric, "{}")? {
            Some(id) => series_stats(&reader.query_range_raw(id, a, b)?),
            None => SeriesStats::default(),
        })
    };
    Ok(ReportData {
        from,
        to,
        solar:       load("solar_total_w")?,
        solar_yield: load("solar_yield_kwh")?,
        house:       load("house_power_w")?,
        soc:         load("venus_shunt_soc_percent")?,
        clim_not_driven: Vec::new(),
    })
}

/// Section « Automatismes » de home-rules (`GET {base}/api/bilan` sur la période), texte déjà
/// mis en forme par home-rules. Injoignable ou réponse illisible : une ligne le dit, le bilan
/// part quand même. `base` vide : pas de section.
pub async fn automation_section(base: &str, from: DateTime<Local>, to: DateTime<Local>) -> Option<String> {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        return None;
    }
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    });
    let url = format!("{base}/api/bilan?debut={}&fin={}", from.timestamp_millis(), to.timestamp_millis());
    let reponse: anyhow::Result<serde_json::Value> = async {
        Ok(client.get(&url).send().await?.error_for_status()?.json::<serde_json::Value>().await?)
    }
    .await;
    Some(match reponse {
        Ok(v) => match v.get("texte").and_then(serde_json::Value::as_str).filter(|t| !t.trim().is_empty()) {
            Some(t) if t.ends_with('\n') => t.to_string(),
            Some(t) => format!("{t}\n"),
            None => "🤖 Automatismes : bilan de home-rules illisible\n".into(),
        },
        Err(e) => {
            warn!("Bilan quotidien : section automatismes indisponible : {e:#}");
            "🤖 Automatismes : bilan indisponible (home-rules injoignable)\n".into()
        }
    })
}

/// Bilan de minuit à `to`.
pub async fn build_report(state: &AppState, to: DateTime<Local>) -> anyhow::Result<String> {
    let store = state
        .metrics_store()
        .ok_or_else(|| anyhow::anyhow!("metrics-store pas encore ouvert"))?;
    let from = start_of_day(to);
    let mut data = tokio::task::spawn_blocking(move || gather(&store, from, to)).await??;
    // Règles des climatiseurs (configuration retenue d'energy-manager) ; illisible = rien.
    let rules = state.toshiba_rules.read().await.config.clone();
    if let Some(cfg) = rules.and_then(|v| serde_json::from_value::<RulesConfig>(v).ok()) {
        data.clim_not_driven = cfg.not_driven(to.date_naive());
    }
    let mut text = format_report(&data);
    if let Some(section) = automation_section(&state.config.alerts.daily_report_home_rules_url, from, to).await {
        text.push('\n');
        text.push_str(&section);
    }
    Ok(text)
}

/// Construit le bilan de minuit à maintenant et l'envoie sur Telegram.
pub async fn send_report(state: &AppState, cfg: &AlertsConfig) -> anyhow::Result<String> {
    if cfg.telegram_token.is_empty() || cfg.telegram_chat_id.is_empty() {
        anyhow::bail!("Telegram non configuré");
    }
    let text = build_report(state, Local::now()).await?;
    crate::bridges::alerts::send_telegram(&cfg.telegram_token, &cfg.telegram_chat_id, &text).await?;
    Ok(text)
}

/// Boucle d'envoi quotidien. Ne se termine jamais.
pub async fn run_daily_report(state: AppState, cfg: AlertsConfig, at: NaiveTime) {
    info!(heure = %at.format("%H:%M"), "Bilan quotidien Telegram activé");
    loop {
        let Some(next) = next_occurrence(Local::now(), at) else {
            warn!("Bilan quotidien : prochaine heure d'envoi introuvable, nouvel essai dans 1 h");
            tokio::time::sleep(Duration::from_secs(3600)).await;
            continue;
        };
        // Attente par tranches de 10 min : suit un changement d'heure système.
        loop {
            let now = Local::now();
            if now >= next {
                break;
            }
            let wait = (next - now).to_std().unwrap_or(Duration::ZERO);
            tokio::time::sleep(wait.min(Duration::from_secs(600))).await;
        }
        for attempt in 1..=SEND_ATTEMPTS {
            match send_report(&state, &cfg).await {
                Ok(_) => {
                    info!("Bilan quotidien envoyé sur Telegram");
                    break;
                }
                Err(e) => {
                    warn!("Bilan quotidien : envoi impossible (essai {attempt}/{SEND_ATTEMPTS}) : {e:#}");
                    if attempt < SEND_ATTEMPTS {
                        tokio::time::sleep(RETRY_DELAY).await;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u32, m: u32) -> DateTime<Local> {
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        local_at(&Local, d, NaiveTime::from_hms_opt(h, m, 0).unwrap()).unwrap()
    }

    /// Fuseau de Paris pour les tests (indépendant du fuseau de la machine) : heure d'été du
    /// dernier dimanche de mars 01:00 UTC au dernier dimanche d'octobre 01:00 UTC.
    #[derive(Clone, Copy, Debug)]
    struct Paris;

    fn dernier_dimanche(annee: i32, mois: u32) -> NaiveDate {
        let mut d = NaiveDate::from_ymd_opt(annee, mois + 1, 1).unwrap().pred_opt().unwrap();
        while d.weekday() != chrono::Weekday::Sun {
            d = d.pred_opt().unwrap();
        }
        d
    }

    impl TimeZone for Paris {
        type Offset = chrono::FixedOffset;
        fn from_offset(_: &chrono::FixedOffset) -> Self {
            Paris
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> chrono::FixedOffset {
            let y = utc.date().year();
            let ete = *utc >= dernier_dimanche(y, 3).and_hms_opt(1, 0, 0).unwrap()
                && *utc < dernier_dimanche(y, 10).and_hms_opt(1, 0, 0).unwrap();
            chrono::FixedOffset::east_opt(if ete { 7200 } else { 3600 }).unwrap()
        }
        fn offset_from_utc_date(&self, utc: &NaiveDate) -> chrono::FixedOffset {
            self.offset_from_utc_datetime(&utc.and_time(NaiveTime::MIN))
        }
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::MappedLocalTime<chrono::FixedOffset> {
            // Décalages possibles pour cette heure locale, le plus tôt (été) d'abord.
            let ok: Vec<chrono::FixedOffset> = [7200, 3600]
                .iter()
                .map(|&s| chrono::FixedOffset::east_opt(s).unwrap())
                .filter(|o| {
                    self.offset_from_utc_datetime(&(*local - chrono::Duration::seconds(o.local_minus_utc().into())))
                        == *o
                })
                .collect();
            match ok[..] {
                [] => chrono::MappedLocalTime::None,
                [o] => chrono::MappedLocalTime::Single(o),
                [a, b] => chrono::MappedLocalTime::Ambiguous(a, b),
                _ => unreachable!(),
            }
        }
        fn offset_from_local_date(&self, local: &NaiveDate) -> chrono::MappedLocalTime<chrono::FixedOffset> {
            self.offset_from_local_datetime(&local.and_time(NaiveTime::MIN))
        }
    }

    fn paris(a: i32, mo: u32, j: u32, h: u32, mi: u32, s: u32) -> DateTime<Paris> {
        local_at(&Paris, NaiveDate::from_ymd_opt(a, mo, j).unwrap(), NaiveTime::from_hms_opt(h, mi, s).unwrap())
            .unwrap()
    }

    fn utc(dt: &DateTime<Paris>) -> String {
        dt.naive_utc().format("%d/%m %H:%M").to_string()
    }

    #[test]
    fn fuseau_de_test_change_d_heure() {
        let d = |m, j| NaiveDate::from_ymd_opt(2027, m, j).unwrap();
        assert_eq!((dernier_dimanche(2027, 3), dernier_dimanche(2027, 10)), (d(3, 28), d(10, 31)));
        let t = |h| NaiveTime::from_hms_opt(h, 30, 0).unwrap();
        assert!(local_at(&Paris, d(3, 28), t(2)).is_none(), "02:30 n'existe pas le 28/03/2027");
        assert!(matches!(Paris.from_local_datetime(&d(10, 31).and_time(t(2))), chrono::MappedLocalTime::Ambiguous(..)));
        assert_eq!(utc(&local_at(&Paris, d(10, 31), t(2)).unwrap()), "31/10 00:30", "02:30 répétée : la première (été)");
    }

    #[test]
    fn bilan_a_23_55_en_heure_d_ete_et_d_hiver() {
        let t = parse_hhmm("23:55").unwrap();
        // Passage à l'heure d'été (dimanche 28/03/2027) : 23:55 heure d'été = 21:55 UTC, 23 h après
        // l'envoi de la veille ; période du jour : 22 h 55.
        let veille = paris(2027, 3, 27, 23, 55, 1);
        let n = next_occurrence(veille, t).unwrap();
        assert_eq!((n.naive_local().format("%d/%m %H:%M").to_string(), utc(&n)), ("28/03 23:55".into(), "28/03 21:55".into()));
        assert_eq!((n - veille).num_seconds(), 23 * 3600 - 1);
        assert_eq!(utc(&start_of_day(n)), "27/03 23:00");
        assert_eq!((n - start_of_day(n)).num_minutes(), 22 * 60 + 55);
        // Lendemain : heure d'été, 24 h.
        let n2 = next_occurrence(n, t).unwrap();
        assert_eq!((utc(&n2), (n2 - n).num_hours()), ("29/03 21:55".into(), 24));
        // Passage à l'heure d'hiver (dimanche 31/10/2027) : 23:55 heure d'hiver = 22:55 UTC, 25 h
        // après l'envoi de la veille ; période du jour : 24 h 55.
        let veille = paris(2027, 10, 30, 23, 55, 1);
        let n = next_occurrence(veille, t).unwrap();
        assert_eq!((n.naive_local().format("%d/%m %H:%M").to_string(), utc(&n)), ("31/10 23:55".into(), "31/10 22:55".into()));
        assert_eq!((n - veille).num_seconds(), 25 * 3600 - 1);
        assert_eq!(utc(&start_of_day(n)), "30/10 22:00");
        assert_eq!((n - start_of_day(n)).num_minutes(), 24 * 60 + 55);
        // Juste avant l'heure : envoi le jour même.
        assert_eq!(next_occurrence(paris(2027, 10, 31, 23, 54, 0), t), Some(n));
    }

    #[test]
    fn stats_integrates_and_skips_gaps() {
        // 1000 W pendant 1 h par pas de 5 s, puis un trou de 2 min, puis 1 point.
        let mut pts: Vec<(i64, f64)> = (0..=720).map(|i| (i * 5_000, 1000.0)).collect();
        pts.push((3_600_000 + 120_000, 4000.0));
        let s = series_stats(&pts);
        assert!((s.energy_kwh - 1.0).abs() < 1e-9, "{}", s.energy_kwh);
        assert_eq!(s.covered_ms, 3_600_000);
        assert_eq!(s.max, Some(Point { ts_ms: 3_720_000, value: 4000.0 }));
        assert_eq!(s.min.map(|p| p.ts_ms), Some(0));
        assert_eq!(s.last.map(|p| p.value), Some(4000.0));
    }

    #[test]
    fn stats_ignores_non_finite_and_empty() {
        assert_eq!(series_stats(&[]), SeriesStats::default());
        let s = series_stats(&[(0, f64::NAN), (5_000, 10.0)]);
        assert_eq!(s.min.map(|p| p.value), Some(10.0));
        assert_eq!(s.energy_kwh, 0.0);
    }

    #[test]
    fn number_formats() {
        assert_eq!(watts(6352.4), "6\u{202F}352\u{00A0}W");
        assert_eq!(watts(980.0), "980\u{00A0}W");
        assert_eq!(watts(-1234567.0), "-1\u{202F}234\u{202F}567\u{00A0}W");
        assert_eq!(kwh(9.46), "9,5\u{00A0}kWh");
        assert_eq!(pct(84.6), "85\u{00A0}%");
    }

    #[test]
    fn next_occurrence_today_or_tomorrow() {
        let t = parse_hhmm("21:00").unwrap();
        assert_eq!(next_occurrence(at(15, 0), t), Some(at(21, 0)));
        let tomorrow = next_occurrence(at(21, 0), t).unwrap();
        assert_eq!(tomorrow.date_naive(), NaiveDate::from_ymd_opt(2026, 12, 5).unwrap());
        assert_eq!(parse_hhmm(""), None);
        assert_eq!(parse_hhmm("25:00"), None);
        assert_eq!(start_of_day(at(15, 0)), at(0, 0));
    }

    #[test]
    fn report_text() {
        let p = |h: u32, m: u32, v: f64| Point { ts_ms: at(h, m).timestamp_millis(), value: v };
        let st = |max: Point| SeriesStats { max: Some(max), ..Default::default() };
        let data = ReportData {
            from: at(0, 0),
            to: at(21, 0),
            solar: st(p(10, 49, 6352.0)),
            solar_yield: st(p(17, 0, 9.46)),
            house: SeriesStats {
                max: Some(p(19, 32, 4820.0)),
                energy_kwh: 7.84,
                covered_ms: 21 * 3_600_000,
                ..Default::default()
            },
            soc: SeriesStats {
                min: Some(p(6, 15, 62.0)),
                max: Some(p(14, 30, 98.0)),
                last: Some(p(21, 0, 85.0)),
                ..Default::default()
            },
            clim_not_driven: vec![],
        };
        let text = format_report(&data).replace(['\u{00A0}', '\u{202F}'], " ");
        assert_eq!(
            text,
            "📊 Bilan du vendredi 4 décembre (00:00 → 21:00)\n\n\
             ☀️ Production : 9,5 kWh · pic 6 352 W à 10:49\n\
             🏠 Consommation : ≈ 7,8 kWh · pic 4 820 W à 19:32\n\
             🔋 Batterie : 85 % à 21:00 · min 62 % à 06:15 · max 98 % à 14:30\n"
        );
    }

    #[test]
    fn report_reminds_units_not_driven_by_their_rule() {
        let mut data = ReportData {
            from: at(0, 0),
            to: at(21, 0),
            solar: SeriesStats::default(),
            solar_yield: SeriesStats::default(),
            house: SeriesStats::default(),
            soc: SeriesStats::default(),
            clim_not_driven: vec![("Shorai-32".into(), UnitMode::Manual)],
        };
        let text = format_report(&data);
        assert!(
            text.ends_with("\n⚠️ Climatisation : Shorai-32 en mode Manuel — la règle ne pilote pas cette unité (page Toshiba pour la remettre en Automatique)\n"),
            "{text}"
        );
        data.clim_not_driven.push(("Shorai-33".into(), UnitMode::Observe));
        let text = format_report(&data);
        assert!(text.contains("Shorai-32 en mode Manuel, Shorai-33 en Observation — la règle ne pilote pas ces unités (page Toshiba pour les remettre"), "{text}");
    }

    #[tokio::test]
    async fn automation_section_disabled_or_unreachable() {
        assert_eq!(automation_section("", at(0, 0), at(21, 0)).await, None);
        assert_eq!(automation_section("  ", at(0, 0), at(21, 0)).await, None);
        // Port 1 : connexion refusée tout de suite.
        assert_eq!(
            automation_section("http://127.0.0.1:1/", at(0, 0), at(21, 0)).await.as_deref(),
            Some("🤖 Automatismes : bilan indisponible (home-rules injoignable)\n")
        );
    }

    #[test]
    fn report_flags_partial_and_missing_data() {
        let data = ReportData {
            from: at(0, 0),
            to: at(21, 0),
            solar: SeriesStats::default(),
            solar_yield: SeriesStats::default(),
            house: SeriesStats {
                max: Some(Point { ts_ms: at(19, 0).timestamp_millis(), value: 3000.0 }),
                energy_kwh: 2.0,
                covered_ms: 6 * 3_600_000,
                ..Default::default()
            },
            soc: SeriesStats::default(),
            clim_not_driven: vec![],
        };
        let text = format_report(&data).replace(['\u{00A0}', '\u{202F}'], " ");
        assert!(text.contains("☀️ Production : données indisponibles"), "{text}");
        assert!(text.contains("≈ 2,0 kWh (mesurée sur 29 % de la période) · pic 3 000 W à 19:00"), "{text}");
        assert!(text.contains("🔋 Batterie : données indisponibles"), "{text}");
    }
}
