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

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PREFIX: &str = "santuario/toshiba_rules/";
pub const CONFIG_TOPIC: &str = "santuario/toshiba_rules/config";
pub const STATUS_TOPIC: &str = "santuario/toshiba_rules/status";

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
    Eco50,
    Free,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub at: String,
    pub action: SlotAction,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitRule {
    pub priority: u8,
    pub slots: Vec<Slot>,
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
            }
            if let Some(sp) = &u.suspended {
                NaiveDateTime::parse_from_str(&sp.since, "%Y-%m-%dT%H:%M:%S")
                    .map_err(|_| format!("{node} : date de suspension invalide"))?;
            }
        }
        Ok(())
    }

    /// Garde les suspensions de `current` (la page n'édite pas les suspensions dans
    /// le formulaire de configuration : elles passent par [`Self::set_suspension`]).
    pub fn keep_suspensions_from(&mut self, current: &RulesConfig) {
        for (node, u) in self.units.iter_mut() {
            u.suspended = current.units.get(node).and_then(|c| c.suspended.clone());
        }
    }

    /// Pose (`Some`) ou lève (`None`) la suspension de la règle d'une unité.
    pub fn set_suspension(&mut self, node: &str, kind: Option<SuspendKind>, local_now: NaiveDateTime) -> Result<(), String> {
        let u = self.units.get_mut(node).ok_or(format!("aucune règle pour {node}"))?;
        u.suspended = kind.map(|kind| Suspension { kind, since: local_now.format("%Y-%m-%dT%H:%M:%S").to_string() });
        Ok(())
    }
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
        edited.keep_suspensions_from(&c);
        assert_eq!(edited.units["Shorai-31"].suspended, Some(sp));
        c.set_suspension("Shorai-31", None, now).unwrap();
        assert!(c.units["Shorai-31"].suspended.is_none());
        assert!(c.set_suspension("Shorai-99", None, now).is_err());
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
