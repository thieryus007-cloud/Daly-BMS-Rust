//! Règles des climatiseurs Toshiba — côté serveur web : cache des topics retenus
//! publiés par energy-manager et validation de la configuration éditée depuis la page
//! /dashboard/toshiba.
//!
//! - `santuario/toshiba_rules/config` (retenu) : configuration en vigueur. Écrite par
//!   l'API ci-dessous (page) ; energy-manager y publie les défauts au premier démarrage.
//! - `santuario/toshiba_rules/status` (retenu, toutes les 10 s) : décisions en cours.
//!
//! Le schéma est celui de `energy-manager/src/logic/toshiba_ac/schedule.rs`
//! (`RulesConfig`) ; energy-manager revalide toute configuration reçue et conserve la
//! précédente si elle est refusée.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PREFIX: &str = "santuario/toshiba_rules/";
pub const CONFIG_TOPIC: &str = "santuario/toshiba_rules/config";
pub const STATUS_TOPIC: &str = "santuario/toshiba_rules/status";
/// Capteurs de pièce publiés par Home Assistant : `santuario/toshiba_rules/room/<node>`.
pub const ROOM_PREFIX: &str = "santuario/toshiba_rules/room/";

/// Température de pièce : `15.3`, `"15.3"` ou `{"temperature": 15.3}` ; plage -20..50 °C.
pub fn room_temp(payload: &[u8]) -> Option<f64> {
    let v: Value = serde_json::from_slice(payload).ok()?;
    let t = match &v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse().ok()?,
        Value::Object(m) => m.get("temperature")?.as_f64()?,
        _ => return None,
    };
    (-20.0..=50.0).contains(&t).then_some(t)
}

/// Derniers messages retenus reçus.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RulesCache {
    pub config: Option<Value>,
    pub status: Option<Value>,
    pub status_at: Option<DateTime<Utc>>,
}

pub fn apply_message(cache: &mut RulesCache, topic: &str, payload: &[u8]) {
    let Ok(v) = serde_json::from_slice::<Value>(payload) else { return };
    match topic {
        CONFIG_TOPIC => cache.config = Some(v),
        STATUS_TOPIC => {
            cache.status = Some(v);
            cache.status_at = Some(Utc::now());
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotAction {
    Off,
    /// Ancienne forme de `on` : chauffage, ECO, 50 %.
    Eco50,
    On,
    Free,
}

const MODES: [&str; 5] = ["heat", "cool", "heat_cool", "dry", "fan_only"];
const PRESETS: [&str; 11] = [
    "standard", "hi_power", "silent_1", "eco", "eight_deg", "sleep", "floor", "comfort",
    "silent_2", "fireplace_1", "fireplace_2",
];
const FANS: [&str; 7] = ["auto", "quiet", "low", "low_medium", "medium", "medium_high", "high"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub at: String,
    pub action: SlotAction,
    /// Réglages d'un créneau `on` (absent = non imposé).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_level: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_temp: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fan: Option<String>,
    /// Régulation : sous `temp_low` → `preset_below`, au-dessus de `temp_high` → `preset`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_below: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_low: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_high: Option<u8>,
    /// Capteur de la régulation : `room` (défaut), `unit`, `max` (le plus chaud des deux).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reg_sensor: Option<String>,
}

const REG_SENSORS: [&str; 3] = ["room", "unit", "max"];

impl Slot {
    /// Mêmes contrôles qu'energy-manager (`schedule::Slot::validate`).
    fn validate(&self, node: &str) -> Result<(), String> {
        let at = &self.at;
        let has = self.mode.is_some()
            || self.preset.is_some()
            || self.power_level.is_some()
            || self.target_temp.is_some()
            || self.fan.is_some()
            || self.preset_below.is_some()
            || self.temp_low.is_some()
            || self.temp_high.is_some()
            || self.reg_sensor.is_some();
        if has && matches!(self.action, SlotAction::Off | SlotAction::Free) {
            return Err(format!("{node} {at} : réglages seulement pour un créneau de marche"));
        }
        if self.mode.as_deref().is_some_and(|m| !MODES.contains(&m)) {
            return Err(format!("{node} {at} : mode invalide"));
        }
        if self.preset.as_deref().is_some_and(|p| !PRESETS.contains(&p)) {
            return Err(format!("{node} {at} : préréglage invalide"));
        }
        if self.power_level.is_some_and(|l| ![50, 75, 100].contains(&l)) {
            return Err(format!("{node} {at} : puissance 50, 75 ou 100 %"));
        }
        if self.target_temp.is_some_and(|t| !(5..=30).contains(&t)) {
            return Err(format!("{node} {at} : consigne hors plage 5-30 °C"));
        }
        if self.fan.as_deref().is_some_and(|f| !FANS.contains(&f)) {
            return Err(format!("{node} {at} : ventilation invalide"));
        }
        match (&self.preset_below, self.temp_low, self.temp_high) {
            (None, None, None) if self.reg_sensor.is_none() => {}
            (Some(p), Some(lo), Some(hi)) => {
                if self.reg_sensor.as_deref().is_some_and(|s| !REG_SENSORS.contains(&s)) {
                    return Err(format!("{node} {at} : capteur de régulation invalide"));
                }
                if !PRESETS.contains(&p.as_str()) {
                    return Err(format!("{node} {at} : préréglage de relance invalide"));
                }
                if self.preset.is_none() {
                    return Err(format!("{node} {at} : régulation sans préréglage normal"));
                }
                if !(5..=30).contains(&lo) || !(5..=30).contains(&hi) || lo >= hi {
                    return Err(format!("{node} {at} : seuils de régulation invalides (bas < haut, 5-30 °C)"));
                }
            }
            _ => return Err(format!("{node} {at} : régulation incomplète (préréglage de relance + seuils bas et haut)")),
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuspendKind {
    NextSlot,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suspension {
    pub kind: SuspendKind,
    pub since: String,
}

/// Mode de pilotage d'une unité : `auto` (commandes envoyées), `observe` (calculé,
/// rien d'envoyé), `manual` (la règle ne fait rien).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitMode {
    Auto,
    Observe,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitRule {
    pub priority: u8,
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub mode: Option<UnitMode>,
    #[serde(default)]
    pub suspended: Option<Suspension>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulesConfig {
    pub winter_start: String,
    pub winter_end: String,
    pub budget_w: f64,
    #[serde(default = "default_start_below_w")]
    pub start_below_w: f64,
    #[serde(default = "default_settle_min")]
    pub settle_min: u32,
    #[serde(default = "default_shed_min_off_min")]
    pub shed_min_off_min: u32,
    /// Ancien mode global (mode des unités sans `mode`).
    #[serde(default)]
    pub dry_run: bool,
    pub units: BTreeMap<String, UnitRule>,
}

fn default_start_below_w() -> f64 { 750.0 }
fn default_settle_min() -> u32 { 15 }
fn default_shed_min_off_min() -> u32 { 30 }

fn month_day_ok(s: &str) -> bool {
    let Some((m, d)) = s.split_once('-') else { return false };
    m.len() == 2
        && d.len() == 2
        && matches!((m.parse::<u32>(), d.parse::<u32>()), (Ok(m), Ok(d)) if NaiveDate::from_ymd_opt(2024, m, d).is_some())
}

fn hhmm(s: &str) -> Option<NaiveTime> {
    (s.len() == 5).then(|| NaiveTime::parse_from_str(s, "%H:%M").ok()).flatten()
}

impl RulesConfig {
    /// Mêmes contrôles qu'energy-manager (`schedule::RulesConfig::validate`).
    pub fn validate(&self) -> Result<(), String> {
        if !month_day_ok(&self.winter_start) || !month_day_ok(&self.winter_end) {
            return Err("période d'hiver invalide (MM-JJ)".into());
        }
        if !(100.0..=10_000.0).contains(&self.budget_w) {
            return Err("budget hors plage 100-10000 W".into());
        }
        if !(0.0..=self.budget_w).contains(&self.start_below_w) {
            return Err("seuil de démarrage hors plage (0 - budget)".into());
        }
        if !(1..=120).contains(&self.settle_min) || !(1..=240).contains(&self.shed_min_off_min) {
            return Err("délais hors plage".into());
        }
        for (node, u) in &self.units {
            if !crate::toshiba::valid_node(node) {
                return Err(format!("nom d'unité invalide « {node} »"));
            }
            if u.slots.is_empty() || u.slots.len() > 12 {
                return Err(format!("{node} : 1 à 12 créneaux"));
            }
            let mut seen = Vec::new();
            for s in &u.slots {
                let t = hhmm(&s.at).ok_or(format!("{node} : heure « {} » invalide (HH:MM)", s.at))?;
                if seen.contains(&t) {
                    return Err(format!("{node} : deux créneaux à {}", s.at));
                }
                seen.push(t);
                s.validate(node)?;
            }
            if let Some(sp) = &u.suspended {
                NaiveDateTime::parse_from_str(&sp.since, "%Y-%m-%dT%H:%M:%S")
                    .map_err(|_| format!("{node} : date de suspension invalide"))?;
            }
        }
        Ok(())
    }

    /// Mode effectif d'une unité (même règle qu'energy-manager `unit_mode`).
    pub fn unit_mode(&self, rule: &UnitRule) -> UnitMode {
        if rule.suspended.as_ref().is_some_and(|s| s.kind == SuspendKind::Manual) {
            return UnitMode::Manual;
        }
        rule.mode.unwrap_or(if self.dry_run { UnitMode::Observe } else { UnitMode::Auto })
    }

    /// Écrit le mode effectif de chaque unité et abandonne l'ancien `dry_run` global.
    fn normalize_modes(&mut self) {
        let modes: Vec<(String, UnitMode)> = self.units.iter().map(|(n, u)| (n.clone(), self.unit_mode(u))).collect();
        for (n, m) in modes {
            let u = self.units.get_mut(&n).expect("unité présente");
            u.mode = Some(m);
            if u.suspended.as_ref().is_some_and(|s| s.kind == SuspendKind::Manual) {
                u.suspended = None;
            }
        }
        self.dry_run = false;
    }

    /// Garde les modes et suspensions de `current` : le formulaire de configuration ne
    /// les édite pas (ils passent par [`Self::set_mode`] / [`Self::set_suspension`]).
    pub fn keep_runtime_from(&mut self, current: &RulesConfig) {
        for (node, u) in self.units.iter_mut() {
            let c = current.units.get(node);
            u.suspended = c.and_then(|c| c.suspended.clone());
            u.mode = Some(c.map(|c| current.unit_mode(c)).unwrap_or(UnitMode::Observe));
        }
        self.normalize_modes();
    }

    /// Choisit le mode d'une unité (lève toute suspension en cours).
    pub fn set_mode(&mut self, node: &str, mode: UnitMode) -> Result<(), String> {
        if !self.units.contains_key(node) {
            return Err(format!("aucune règle pour {node}"));
        }
        self.normalize_modes();
        let u = self.units.get_mut(node).expect("unité présente");
        u.mode = Some(mode);
        u.suspended = None;
        Ok(())
    }

    /// Pose (`Some`) ou lève (`None`) la suspension de la règle d'une unité.
    pub fn set_suspension(&mut self, node: &str, kind: Option<SuspendKind>, local_now: NaiveDateTime) -> Result<(), String> {
        let u = self.units.get_mut(node).ok_or(format!("aucune règle pour {node}"))?;
        u.suspended = kind.map(|kind| Suspension { kind, since: local_now.format("%Y-%m-%dT%H:%M:%S").to_string() });
        Ok(())
    }

    /// Lève les suspensions « jusqu'au prochain créneau » échues et renvoie les unités
    /// concernées. Même règle qu'energy-manager (`schedule.rs`) : une telle suspension ne
    /// vaut que si elle a été posée pendant le créneau en cours. energy-manager ne les
    /// applique déjà plus ; les lever rend la configuration exacte pour ses autres
    /// lecteurs (home-rules, la page, santuario-mcp), qui lisent `suspended` tel quel.
    pub fn expire_suspensions(&mut self, local_now: NaiveDateTime) -> Vec<String> {
        let mut expired = Vec::new();
        for (node, u) in self.units.iter_mut() {
            let Some(sp) = &u.suspended else { continue };
            if sp.kind != SuspendKind::NextSlot {
                continue;
            }
            let since = NaiveDateTime::parse_from_str(&sp.since, "%Y-%m-%dT%H:%M:%S").ok();
            let active = matches!((since, current_slot_start(&u.slots, local_now)), (Some(s), Some(b)) if s >= b);
            if !active {
                u.suspended = None;
                expired.push(node.clone());
            }
        }
        expired
    }

    /// Période d'hiver (`winter_start`..=`winter_end`, à cheval sur l'année possible).
    pub fn in_winter(&self, date: NaiveDate) -> bool {
        let md = |s: &str| -> Option<(u32, u32)> {
            let (m, d) = s.split_once('-')?;
            Some((m.parse().ok()?, d.parse().ok()?))
        };
        let (Some(s), Some(e)) = (md(&self.winter_start), md(&self.winter_end)) else { return false };
        let d = (date.month(), date.day());
        if s <= e { s <= d && d <= e } else { d >= s || d <= e }
    }

    /// En hiver, unités dont la règle ne pilote pas : `(unité, mode)` pour les modes
    /// Manuel et Observation (rappel du bilan quotidien).
    pub fn not_driven(&self, date: NaiveDate) -> Vec<(String, UnitMode)> {
        if !self.in_winter(date) {
            return Vec::new();
        }
        self.units
            .iter()
            .map(|(n, u)| (n.clone(), self.unit_mode(u)))
            .filter(|(_, m)| *m != UnitMode::Auto)
            .collect()
    }
}

/// Début du créneau en cours à `local` : dernier créneau commencé aujourd'hui, sinon le
/// dernier de la veille (même calcul qu'energy-manager `current_slot`).
fn current_slot_start(slots: &[Slot], local: NaiveDateTime) -> Option<NaiveDateTime> {
    let mut times: Vec<NaiveTime> = slots.iter().filter_map(|s| hhmm(&s.at)).collect();
    times.sort();
    let last = *times.last()?;
    Some(match times.iter().rev().find(|t| **t <= local.time()) {
        Some(t) => local.date().and_time(*t),
        None => (local.date() - chrono::Duration::days(1)).and_time(last),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: &str = r#"{"winter_start":"11-01","winter_end":"03-31","budget_w":900.0,
        "start_below_w":750.0,"settle_min":15,"shed_min_off_min":30,"dry_run":true,
        "units":{"Shorai-31":{"priority":2,"slots":[{"at":"09:00","action":"off"},
        {"at":"17:00","action":"eco50"},{"at":"23:00","action":"off"}],"suspended":null},
        "Shorai-33":{"priority":3,"slots":[{"at":"00:00","action":"off"}],"suspended":null}}}"#;

    #[test]
    fn energy_manager_default_config_is_accepted() {
        let c: RulesConfig = serde_json::from_str(CFG).unwrap();
        c.validate().unwrap();
    }

    #[test]
    fn invalid_configs_are_rejected() {
        let mut c: RulesConfig = serde_json::from_str(CFG).unwrap();
        c.winter_end = "02-30".into();
        assert!(c.validate().is_err());
        let mut c: RulesConfig = serde_json::from_str(CFG).unwrap();
        c.units.get_mut("Shorai-31").unwrap().slots[0].at = "24:00".into();
        assert!(c.validate().is_err());
        let mut c: RulesConfig = serde_json::from_str(CFG).unwrap();
        c.units.get_mut("Shorai-31").unwrap().slots.clear();
        assert!(c.validate().is_err());
        assert!(serde_json::from_str::<RulesConfig>(&CFG.replace("\"eco50\"", "\"turbo\"")).is_err());
        let on = r#""action":"on","mode":"heat","preset":"standard","power_level":75,"target_temp":20"#;
        let c: RulesConfig = serde_json::from_str(&CFG.replace(r#""action":"eco50""#, on)).unwrap();
        c.validate().unwrap();
        assert!(serde_json::to_string(&c).unwrap().contains(r#""preset":"standard""#));
        for bad in [r#""power_level":60"#, r#""preset":"turbo""#, r#""target_temp":40"#, r#""fan":"max""#] {
            let s = CFG.replace(r#""action":"eco50""#, &format!(r#""action":"on",{bad}"#));
            let c: RulesConfig = serde_json::from_str(&s).unwrap();
            assert!(c.validate().is_err(), "{bad}");
        }
        let reg = r#""action":"on","preset":"eco","preset_below":"standard","temp_low":15,"temp_high":16"#;
        let c: RulesConfig = serde_json::from_str(&CFG.replace(r#""action":"eco50""#, reg)).unwrap();
        c.validate().unwrap();
        let c: RulesConfig = serde_json::from_str(&CFG.replace(r#""action":"eco50""#, &reg.replace("16", "14"))).unwrap();
        assert!(c.validate().is_err(), "seuils inversés");
        let max = format!(r#"{reg},"reg_sensor":"max""#);
        let c: RulesConfig = serde_json::from_str(&CFG.replace(r#""action":"eco50""#, &max)).unwrap();
        c.validate().unwrap();
        assert!(serde_json::to_string(&c).unwrap().contains(r#""reg_sensor":"max""#));
        let bad = format!(r#"{reg},"reg_sensor":"moyenne""#);
        let c: RulesConfig = serde_json::from_str(&CFG.replace(r#""action":"eco50""#, &bad)).unwrap();
        assert!(c.validate().is_err(), "capteur inconnu");
        let alone = r#""action":"on","preset":"eco","reg_sensor":"max""#;
        let c: RulesConfig = serde_json::from_str(&CFG.replace(r#""action":"eco50""#, alone)).unwrap();
        assert!(c.validate().is_err(), "capteur sans régulation");
        let s = CFG.replace(r#"{"at":"09:00","action":"off"}"#, r#"{"at":"09:00","action":"off","preset":"eco"}"#);
        assert!(serde_json::from_str::<RulesConfig>(&s).unwrap().validate().is_err());
    }

    #[test]
    fn suspension_is_set_cleared_and_kept() {
        let mut c: RulesConfig = serde_json::from_str(CFG).unwrap();
        let now = NaiveDateTime::parse_from_str("2026-12-12 20:15:00", "%Y-%m-%d %H:%M:%S").unwrap();
        c.set_suspension("Shorai-31", Some(SuspendKind::NextSlot), now).unwrap();
        let sp = c.units["Shorai-31"].suspended.clone().unwrap();
        assert_eq!(sp.since, "2026-12-12T20:15:00");
        c.validate().unwrap();
        let mut edited: RulesConfig = serde_json::from_str(CFG).unwrap();
        edited.budget_w = 800.0;
        edited.keep_runtime_from(&c);
        assert_eq!(edited.units["Shorai-31"].suspended, Some(sp));
        assert_eq!(edited.units["Shorai-31"].mode, Some(UnitMode::Observe), "ancien dry_run → observation");
        assert!(!edited.dry_run);
        c.set_mode("Shorai-31", UnitMode::Auto).unwrap();
        assert_eq!(c.units["Shorai-31"].mode, Some(UnitMode::Auto));
        assert!(c.units["Shorai-31"].suspended.is_none(), "changer de mode lève la suspension");
        c.set_suspension("Shorai-31", Some(SuspendKind::NextSlot), now).unwrap();
        c.set_suspension("Shorai-31", None, now).unwrap();
        assert!(c.units["Shorai-31"].suspended.is_none());
        assert!(c.set_suspension("Shorai-99", None, now).is_err());
    }

    #[test]
    fn set_mode_is_per_unit_and_migrates_legacy_dry_run() {
        let mut c: RulesConfig = serde_json::from_str(CFG).unwrap();
        assert_eq!(c.unit_mode(&c.units["Shorai-33"]), UnitMode::Observe);
        c.set_mode("Shorai-31", UnitMode::Auto).unwrap();
        assert!(!c.dry_run);
        assert_eq!(c.units["Shorai-31"].mode, Some(UnitMode::Auto));
        assert_eq!(c.units["Shorai-33"].mode, Some(UnitMode::Observe), "l'autre unité garde son mode");
        assert!(c.set_mode("Shorai-99", UnitMode::Auto).is_err());
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains("\"mode\":\"auto\""));
        let back: RulesConfig = serde_json::from_str(&json).unwrap();
        back.validate().unwrap();
    }

    fn local(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn next_slot_suspension_expires_at_the_next_slot() {
        // 18/12 : créneau unique « 00:00 marche », commande depuis la page à 13:05.
        let s = CFG.replace(r#""slots":[{"at":"00:00","action":"off"}]"#, r#""slots":[{"at":"00:00","action":"off"}],"mode":"auto""#);
        let mut c: RulesConfig = serde_json::from_str(&s).unwrap();
        c.set_suspension("Shorai-33", Some(SuspendKind::NextSlot), local("2026-12-18 13:05:00")).unwrap();
        assert!(c.expire_suspensions(local("2026-12-18 23:59:59")).is_empty(), "toujours dans le créneau");
        assert_eq!(c.expire_suspensions(local("2026-12-19 00:00:30")), vec!["Shorai-33".to_string()]);
        assert!(c.units["Shorai-33"].suspended.is_none());
        c.validate().unwrap();

        // Plusieurs créneaux (09:00, 17:00, 23:00) : posée à 13:05 → levée à 17:00.
        c.set_suspension("Shorai-31", Some(SuspendKind::NextSlot), local("2026-12-18 13:05:00")).unwrap();
        assert!(c.expire_suspensions(local("2026-12-18 16:59:00")).is_empty());
        assert_eq!(c.expire_suspensions(local("2026-12-18 17:00:00")), vec!["Shorai-31".to_string()]);
        // Posée à 08:00 (créneau de la veille 23:00 en cours) → levée à 09:00.
        c.set_suspension("Shorai-31", Some(SuspendKind::NextSlot), local("2026-12-19 08:00:00")).unwrap();
        assert!(c.expire_suspensions(local("2026-12-19 08:59:00")).is_empty());
        assert_eq!(c.expire_suspensions(local("2026-12-19 09:00:00")).len(), 1);

        // « Jusqu'à réactivation » n'expire jamais ; date illisible = sans effet → levée.
        c.set_suspension("Shorai-31", Some(SuspendKind::Manual), local("2026-12-19 08:00:00")).unwrap();
        assert!(c.expire_suspensions(local("2026-12-25 12:00:00")).is_empty());
        c.units.get_mut("Shorai-33").unwrap().suspended =
            Some(Suspension { kind: SuspendKind::NextSlot, since: "hier".into() });
        assert_eq!(c.expire_suspensions(local("2026-12-19 10:00:00")), vec!["Shorai-33".to_string()]);
    }

    #[test]
    fn winter_units_not_driven_by_their_rule() {
        let mut c: RulesConfig = serde_json::from_str(CFG).unwrap();
        c.set_mode("Shorai-31", UnitMode::Auto).unwrap();
        c.set_mode("Shorai-33", UnitMode::Manual).unwrap();
        let d = |m, j| NaiveDate::from_ymd_opt(2026, m, j).unwrap();
        assert_eq!(c.not_driven(d(12, 18)), vec![("Shorai-33".to_string(), UnitMode::Manual)]);
        assert!(c.not_driven(d(6, 15)).is_empty(), "hors saison : rien à signaler");
        assert!(c.in_winter(d(11, 1)) && c.in_winter(d(3, 31)) && !c.in_winter(d(4, 1)));
        c.set_mode("Shorai-33", UnitMode::Observe).unwrap();
        assert_eq!(c.not_driven(d(1, 5)), vec![("Shorai-33".to_string(), UnitMode::Observe)]);
        c.set_mode("Shorai-33", UnitMode::Auto).unwrap();
        assert!(c.not_driven(d(1, 5)).is_empty());
    }

    #[test]
    fn room_temperature_formats() {
        assert_eq!(room_temp(b"15.3"), Some(15.3));
        assert_eq!(room_temp(br#""15.3""#), Some(15.3));
        assert_eq!(room_temp(br#"{"temperature":14.9}"#), Some(14.9));
        assert_eq!(room_temp(br#""unavailable""#), None);
        assert_eq!(room_temp(b"99"), None);
    }

    #[test]
    fn cache_keeps_config_and_status() {
        let mut cache = RulesCache::default();
        apply_message(&mut cache, CONFIG_TOPIC, CFG.as_bytes());
        apply_message(&mut cache, STATUS_TOPIC, br#"{"season":true}"#);
        apply_message(&mut cache, "santuario/toshiba_rules/other", b"{}");
        assert!(cache.config.is_some());
        assert_eq!(cache.status.as_ref().unwrap()["season"], true);
        assert!(cache.status_at.is_some());
    }
}
