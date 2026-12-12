//! Règles horaires des climatiseurs Toshiba + budget de puissance du soir — logique
//! **pure** (aucune I/O), testée ci-dessous. La boucle (`mod.rs`) l'alimente avec :
//! l'état des unités (`santuario/toshiba/<node>/state` + `availability`), la puissance
//! de l'unité extérieure (Tasmota « Climatisation », `tele/<id>/SENSOR`) et la
//! configuration retenue `santuario/toshiba_rules/config` (éditée depuis la page
//! /dashboard/toshiba), puis publie les commandes et le statut renvoyés par
//! [`Engine::tick`].
//!
//! Politique (cf. docs/toshiba-mise-en-service-shorai.md §9) :
//! - Hors période d'hiver : aucune action (unités libres).
//! - Par unité, des créneaux journaliers `HH:MM → action` (l'action court jusqu'au
//!   créneau suivant, cycle sur 24 h) : `off` (arrêt imposé), `eco50` (chauffage,
//!   préréglage ECO, puissance 50 % ; mise en marche automatique), `free` (libre).
//! - Règle d'une unité **suspendue** depuis la page : plus aucune action sur elle,
//!   jusqu'au prochain créneau ou jusqu'à réactivation.
//! - Budget (moyenne glissante 15 min de la puissance mesurée) : démarrages échelonnés
//!   par priorité (un à la fois, `settle_min` entre deux changements, seulement si la
//!   moyenne est sous `start_below_w`) ; au-delà de `budget_w`, arrêt de l'unité `eco50`
//!   en marche la moins prioritaire — jamais la plus prioritaire en marche — puis
//!   relance après `shed_min_off_min` quand la moyenne le permet.
//! - Démarrage : ECO + 50 % envoyés d'abord (unité arrêtée), mise en marche une fois
//!   relus (le firmware applique `power` avant `preset`/`power_level` dans une même
//!   commande) ; repli au bout de `PREP_TIMEOUT_S` : commande complète.

use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Délai minimal entre deux commandes à une même unité (relecture d'état ≈ 1-2 s).
pub const CMD_GAP_S: i64 = 60;
/// Préparation ECO + 50 % non relue après ce délai → commande de démarrage complète.
pub const PREP_TIMEOUT_S: i64 = 60;
/// État d'une unité plus vieux que ça → considérée hors ligne (aucune action).
pub const UNIT_STALE_S: i64 = 300;
/// Dernière mesure de puissance plus vieille que ça → données manquantes.
pub const POWER_STALE_S: i64 = 300;
/// Couverture minimale de la fenêtre de moyenne avant toute décision de budget.
pub const MIN_COVERAGE_S: i64 = 300;
/// Fenêtre de la moyenne glissante (délai de réaction de l'unité extérieure 5-15 min).
pub const AVG_WINDOW_S: i64 = 900;
/// Nombre d'événements gardés pour la page.
pub const MAX_EVENTS: usize = 30;

// ---------------------------------------------------------------------------
// Configuration (retenue sur santuario/toshiba_rules/config)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotAction {
    Off,
    Eco50,
    Free,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    /// Heure locale `HH:MM`.
    pub at: String,
    pub action: SlotAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuspendKind {
    /// Jusqu'au prochain changement de créneau.
    NextSlot,
    /// Jusqu'à réactivation depuis la page.
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suspension {
    pub kind: SuspendKind,
    /// Heure locale de la suspension `YYYY-MM-DDTHH:MM:SS`.
    pub since: String,
}

/// Mode de pilotage d'une unité, choisi depuis la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitMode {
    /// La règle s'applique : commandes envoyées.
    Auto,
    /// La règle est calculée et affichée, aucune commande envoyée.
    Observe,
    /// La règle ne fait rien : unité pilotée à la main (page, HA, télécommande).
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitRule {
    /// 1 = la plus prioritaire (démarre en premier, jamais délestée en premier).
    pub priority: u8,
    pub slots: Vec<Slot>,
    /// Absent (configurations antérieures) → déduit de `RulesConfig::dry_run`.
    #[serde(default)]
    pub mode: Option<UnitMode>,
    /// Suspension temporaire (jusqu'au prochain créneau) d'une unité en automatique.
    #[serde(default)]
    pub suspended: Option<Suspension>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulesConfig {
    /// Début de la période d'hiver `MM-DD` (incluse).
    pub winter_start: String,
    /// Fin de la période d'hiver `MM-DD` (incluse).
    pub winter_end: String,
    /// Budget de puissance de l'unité extérieure (W, moyenne 15 min).
    pub budget_w: f64,
    /// Démarrage d'une unité autorisé seulement sous ce seuil (W, moyenne 15 min).
    #[serde(default = "default_start_below_w")]
    pub start_below_w: f64,
    /// Délai minimal entre deux changements de budget (démarrage / délestage), minutes.
    #[serde(default = "default_settle_min")]
    pub settle_min: u32,
    /// Durée minimale d'arrêt d'une unité délestée avant relance, minutes.
    #[serde(default = "default_shed_min_off_min")]
    pub shed_min_off_min: u32,
    /// Ancien mode global (remplacé par `UnitRule::mode`) : mode des unités qui n'en
    /// ont pas (`true` → observation, `false` → automatique).
    #[serde(default)]
    pub dry_run: bool,
    pub units: BTreeMap<String, UnitRule>,
}

fn default_start_below_w() -> f64 { 750.0 }
fn default_settle_min() -> u32 { 15 }
fn default_shed_min_off_min() -> u32 { 30 }

impl Default for RulesConfig {
    /// Règles d'hiver décidées le 12/12/2026 (Shorai-32 = chambre 2 prioritaire,
    /// Shorai-31 = chambre 1, Shorai-33 = cuisine).
    fn default() -> Self {
        let slot = |at: &str, action| Slot { at: at.into(), action };
        let mut units = BTreeMap::new();
        units.insert(
            "Shorai-32".into(),
            UnitRule {
                priority: 1,
                slots: vec![slot("09:00", SlotAction::Off), slot("17:00", SlotAction::Eco50)],
                mode: Some(UnitMode::Observe),
                suspended: None,
            },
        );
        units.insert(
            "Shorai-31".into(),
            UnitRule {
                priority: 2,
                slots: vec![
                    slot("09:00", SlotAction::Off),
                    slot("17:00", SlotAction::Eco50),
                    slot("23:00", SlotAction::Off),
                ],
                mode: Some(UnitMode::Observe),
                suspended: None,
            },
        );
        units.insert(
            "Shorai-33".into(),
            UnitRule {
                priority: 3,
                slots: vec![slot("00:00", SlotAction::Off)],
                mode: Some(UnitMode::Observe),
                suspended: None,
            },
        );
        Self {
            winter_start: "11-01".into(),
            winter_end: "03-31".into(),
            budget_w: 900.0,
            start_below_w: default_start_below_w(),
            settle_min: default_settle_min(),
            shed_min_off_min: default_shed_min_off_min(),
            dry_run: false,
            units,
        }
    }
}

/// `MM-DD` → (mois, jour), validé sur une année bissextile (29/02 accepté).
pub fn parse_month_day(s: &str) -> Option<(u32, u32)> {
    let (m, d) = s.split_once('-')?;
    if m.len() != 2 || d.len() != 2 {
        return None;
    }
    let (m, d) = (m.parse().ok()?, d.parse().ok()?);
    NaiveDate::from_ymd_opt(2024, m, d).map(|_| (m, d))
}

/// `HH:MM` → heure locale.
pub fn parse_hhmm(s: &str) -> Option<NaiveTime> {
    if s.len() != 5 {
        return None;
    }
    NaiveTime::parse_from_str(s, "%H:%M").ok()
}

impl RulesConfig {
    /// Contrôle complet ; message en français pour la page / le journal.
    pub fn validate(&self) -> Result<(), String> {
        parse_month_day(&self.winter_start).ok_or("début d'hiver invalide (MM-JJ)")?;
        parse_month_day(&self.winter_end).ok_or("fin d'hiver invalide (MM-JJ)")?;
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
            if node.is_empty()
                || node.len() > 32
                || !node.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(format!("nom d'unité invalide « {node} »"));
            }
            if u.slots.is_empty() || u.slots.len() > 12 {
                return Err(format!("{node} : 1 à 12 créneaux"));
            }
            let mut seen = Vec::new();
            for s in &u.slots {
                let t = parse_hhmm(&s.at).ok_or(format!("{node} : heure « {} » invalide (HH:MM)", s.at))?;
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

    pub fn in_winter(&self, date: NaiveDate) -> bool {
        use chrono::Datelike;
        let (Some(s), Some(e)) = (parse_month_day(&self.winter_start), parse_month_day(&self.winter_end))
        else {
            return false;
        };
        let d = (date.month(), date.day());
        if s <= e { s <= d && d <= e } else { d >= s || d <= e }
    }

    /// Mode effectif d'une unité (configurations antérieures : `dry_run` global ;
    /// ancienne suspension « jusqu'à réactivation » = manuel).
    pub fn unit_mode(&self, rule: &UnitRule) -> UnitMode {
        if rule.suspended.as_ref().is_some_and(|s| s.kind == SuspendKind::Manual) {
            return UnitMode::Manual;
        }
        rule.mode.unwrap_or(if self.dry_run { UnitMode::Observe } else { UnitMode::Auto })
    }
}

/// Créneau en cours à `local` : (action, début du créneau, début du créneau suivant).
pub fn current_slot(slots: &[Slot], local: NaiveDateTime) -> Option<(SlotAction, NaiveDateTime, NaiveDateTime)> {
    let mut parsed: Vec<(NaiveTime, SlotAction)> =
        slots.iter().filter_map(|s| parse_hhmm(&s.at).map(|t| (t, s.action))).collect();
    if parsed.is_empty() {
        return None;
    }
    parsed.sort_by_key(|(t, _)| *t);
    let today = local.date();
    let now_t = local.time();
    let (start, action) = match parsed.iter().rev().find(|(t, _)| *t <= now_t) {
        Some(&(t, a)) => (today.and_time(t), a),
        None => {
            let &(t, a) = parsed.last().unwrap();
            ((today - Duration::days(1)).and_time(t), a)
        }
    };
    let next = match parsed.iter().find(|(t, _)| *t > now_t) {
        Some(&(t, _)) => today.and_time(t),
        None => (today + Duration::days(1)).and_time(parsed[0].0),
    };
    Some((action, start, next))
}

// ---------------------------------------------------------------------------
// Observations et moteur
// ---------------------------------------------------------------------------

/// État observé d'une unité.
#[derive(Debug, Clone, Default)]
pub struct UnitObs {
    pub online: bool,
    pub power: Option<bool>,
    pub preset: Option<String>,
    pub pwr_level: Option<u8>,
    pub updated: Option<DateTime<Utc>>,
}

impl UnitObs {
    fn eco50(&self) -> bool {
        self.preset.as_deref() == Some("eco") && self.pwr_level == Some(50)
    }
}

#[derive(Debug, Clone, Default)]
struct UnitRt {
    last_cmd_at: Option<DateTime<Utc>>,
    shed_at: Option<DateTime<Utc>>,
    prep_since: Option<DateTime<Utc>>,
    last_event: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UnitStatus {
    /// Mode effectif : `auto` / `observe` / `manual`.
    pub mode: UnitMode,
    /// Action du créneau en cours (`off` / `eco50` / `free`), `null` hors saison.
    pub action: Option<SlotAction>,
    /// Heure locale du prochain créneau `HH:MM`.
    pub until: Option<String>,
    /// Suspension en vigueur (`next_slot` / `manual`), `null` si règle active.
    pub suspended: Option<SuspendKind>,
    pub shed: bool,
    /// Ce que fait la règle, en clair.
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Event {
    pub ts: DateTime<Utc>,
    pub node: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub ts: DateTime<Utc>,
    pub season: bool,
    pub budget_w: f64,
    pub power_w: Option<f64>,
    pub avg15_w: Option<f64>,
    /// Mesure fraîche et fenêtre suffisamment couverte pour décider.
    pub data_ok: bool,
    /// Secondes avant qu'un nouveau démarrage / délestage soit permis.
    pub settle_left_s: i64,
    pub units: BTreeMap<String, UnitStatus>,
    pub events: Vec<Event>,
    pub config_error: Option<String>,
}

/// Commande à publier sur `santuario/toshiba/<node>/command`.
#[derive(Debug, Clone, PartialEq)]
pub struct Cmd {
    pub node: String,
    pub payload: String,
}

#[derive(Default)]
pub struct Engine {
    samples: VecDeque<(DateTime<Utc>, f64)>,
    last_change: Option<DateTime<Utc>>,
    units: BTreeMap<String, UnitRt>,
    events: VecDeque<Event>,
}

const CMD_OFF: &str = r#"{"power":false}"#;
const CMD_PREP: &str = r#"{"preset":"eco","power_level":50}"#;
const CMD_START: &str = r#"{"power":true,"mode":"heat","preset":"eco","power_level":50}"#;

impl Engine {
    /// Mesure de l'unité extérieure (W).
    pub fn on_power(&mut self, now: DateTime<Utc>, w: f64) {
        self.samples.push_back((now, w));
        while self.samples.front().is_some_and(|(t, _)| (now - *t).num_seconds() > AVG_WINDOW_S) {
            self.samples.pop_front();
        }
    }

    /// (dernière mesure, moyenne fenêtre, données exploitables)
    fn power_stats(&self, now: DateTime<Utc>) -> (Option<f64>, Option<f64>, bool) {
        let recent: Vec<&(DateTime<Utc>, f64)> =
            self.samples.iter().filter(|(t, _)| (now - *t).num_seconds() <= AVG_WINDOW_S).collect();
        let last = self.samples.back();
        let avg = (!recent.is_empty()).then(|| recent.iter().map(|(_, w)| w).sum::<f64>() / recent.len() as f64);
        let fresh = last.is_some_and(|(t, _)| (now - *t).num_seconds() <= POWER_STALE_S);
        let covered = recent.first().is_some_and(|(t, _)| (now - *t).num_seconds() >= MIN_COVERAGE_S);
        (last.map(|(_, w)| *w), avg, fresh && covered)
    }

    fn event(&mut self, now: DateTime<Utc>, node: &str, text: String) {
        let rt = self.units.entry(node.to_string()).or_default();
        if rt.last_event.as_deref() == Some(text.as_str()) {
            return;
        }
        rt.last_event = Some(text.clone());
        self.events.push_front(Event { ts: now, node: node.to_string(), text });
        self.events.truncate(MAX_EVENTS);
    }

    fn can_cmd(&self, node: &str, now: DateTime<Utc>) -> bool {
        self.units
            .get(node)
            .and_then(|r| r.last_cmd_at)
            .is_none_or(|t| (now - t).num_seconds() >= CMD_GAP_S)
    }

    /// Évalue toutes les règles. `local` = heure locale (Europe/Paris sur le Pi5).
    pub fn tick(
        &mut self,
        cfg: &RulesConfig,
        obs: &BTreeMap<String, UnitObs>,
        now: DateTime<Utc>,
        local: NaiveDateTime,
    ) -> (Vec<Cmd>, Status) {
        let (power_w, avg, data_ok) = self.power_stats(now);
        let season = cfg.in_winter(local.date());
        let settle_s = i64::from(cfg.settle_min) * 60;
        let settle_left_s = self.last_change.map_or(0, |t| (settle_s - (now - t).num_seconds()).max(0));
        let mut cmds: Vec<Cmd> = Vec::new();
        let mut status: BTreeMap<String, UnitStatus> = BTreeMap::new();
        // Unités pilotées en eco50 : en marche (candidates au délestage) / à démarrer,
        // avec `true` si l'unité est en automatique (seules celles-là reçoivent des
        // commandes ; les unités en observation sont simulées sans peser sur les autres).
        let mut running: Vec<(u8, String, bool)> = Vec::new();
        let mut to_start: Vec<(u8, String, bool)> = Vec::new();
        let mut observed: Vec<String> = Vec::new();

        let mut order: Vec<(&String, &UnitRule)> = cfg.units.iter().collect();
        order.sort_by_key(|(n, u)| (u.priority, (*n).clone()));

        for (node, rule) in order {
            let o = obs.get(node).cloned().unwrap_or_default();
            let mode = cfg.unit_mode(rule);
            let auto = mode == UnitMode::Auto;
            let tag = if mode == UnitMode::Observe { " (observation)" } else { "" };
            if mode == UnitMode::Observe {
                observed.push(node.clone());
            }
            let mut st =
                UnitStatus { mode, action: None, until: None, suspended: None, shed: false, text: String::new() };
            if mode == UnitMode::Manual {
                st.text = "Mode manuel : la règle ne fait rien".into();
                self.units.entry(node.clone()).or_default().shed_at = None;
                status.insert(node.clone(), st);
                continue;
            }
            if !season {
                st.text = "Hors période d'hiver : règle inactive".into();
                self.units.entry(node.clone()).or_default().shed_at = None;
                status.insert(node.clone(), st);
                continue;
            }
            let Some((action, slot_start, next)) = current_slot(&rule.slots, local) else {
                st.text = "Aucun créneau".into();
                status.insert(node.clone(), st);
                continue;
            };
            st.action = Some(action);
            st.until = Some(next.format("%H:%M").to_string());

            // Suspension : manuelle, ou jusqu'au premier changement de créneau suivant.
            if let Some(sp) = &rule.suspended {
                let since = NaiveDateTime::parse_from_str(&sp.since, "%Y-%m-%dT%H:%M:%S").ok();
                let active = match sp.kind {
                    SuspendKind::Manual => true,
                    SuspendKind::NextSlot => since.is_some_and(|s| s >= slot_start),
                };
                if active {
                    st.suspended = Some(sp.kind);
                    st.text = match sp.kind {
                        SuspendKind::Manual => "Règle suspendue (jusqu'à réactivation)".into(),
                        SuspendKind::NextSlot => format!("Règle suspendue jusqu'à {}", next.format("%H:%M")),
                    };
                    self.units.entry(node.clone()).or_default().shed_at = None;
                    status.insert(node.clone(), st);
                    continue;
                }
            }

            let stale = o.updated.is_none_or(|t| (now - t).num_seconds() > UNIT_STALE_S);
            if !o.online || stale || o.power.is_none() {
                st.text = "Unité hors ligne : aucune action".into();
                status.insert(node.clone(), st);
                continue;
            }
            let on = o.power == Some(true);

            match action {
                SlotAction::Free => {
                    self.units.entry(node.clone()).or_default().shed_at = None;
                    st.text = format!("Libre jusqu'à {}", next.format("%H:%M"));
                }
                SlotAction::Off => {
                    self.units.entry(node.clone()).or_default().shed_at = None;
                    if on {
                        st.text = "Arrêt imposé : arrêt envoyé".into();
                        if self.can_cmd(node, now) {
                            cmds.push(Cmd { node: node.clone(), payload: CMD_OFF.into() });
                            self.units.entry(node.clone()).or_default().last_cmd_at = Some(now);
                            self.event(now, node, format!("Arrêt (créneau arrêt jusqu'à {}){tag}", next.format("%H:%M")));
                        }
                    } else {
                        st.text = format!("Arrêtée jusqu'à {}", next.format("%H:%M"));
                    }
                }
                SlotAction::Eco50 => {
                    if on {
                        self.units.entry(node.clone()).or_default().shed_at = None;
                        self.units.entry(node.clone()).or_default().prep_since = None;
                        running.push((rule.priority, node.clone(), auto));
                        if !o.eco50() {
                            st.text = "Correction ECO + 50 %".into();
                            if self.can_cmd(node, now) {
                                cmds.push(Cmd { node: node.clone(), payload: CMD_PREP.into() });
                                self.units.entry(node.clone()).or_default().last_cmd_at = Some(now);
                                self.event(now, node, format!("Correction ECO + 50 %{tag}"));
                            }
                        } else {
                            st.text = format!("En marche ECO 50 % jusqu'à {}", next.format("%H:%M"));
                        }
                    } else {
                        let shed_left = self.units.get(node).and_then(|r| r.shed_at).map(|t| {
                            i64::from(cfg.shed_min_off_min) * 60 - (now - t).num_seconds()
                        });
                        if let Some(left) = shed_left.filter(|l| *l > 0) {
                            st.shed = true;
                            st.text = format!("Délestée (budget) : relance possible dans {} min", (left + 59) / 60);
                        } else {
                            st.shed = shed_left.is_some();
                            to_start.push((rule.priority, node.clone(), auto));
                            st.text = "Démarrage en attente".into();
                        }
                    }
                }
            }
            status.insert(node.clone(), st);
        }

        // ---- Budget : délestage prioritaire sur tout démarrage ----
        let settled = settle_left_s == 0;
        let over = data_ok && avg.is_some_and(|a| a > cfg.budget_w);
        let mut changed = false;
        running.sort();
        // Victime : l'unité automatique en marche la moins prioritaire, jamais la plus
        // prioritaire de toutes celles en marche.
        let victim = running
            .iter()
            .skip(1)
            .rev()
            .find(|(_, _, auto)| *auto)
            .map(|(_, n, _)| n.clone());
        if let Some(victim) = victim.filter(|_| over && settled) {
            let st = status.get_mut(&victim).unwrap();
            st.shed = true;
            st.text = format!("Délestée : moyenne {:.0} W > {:.0} W", avg.unwrap_or(0.0), cfg.budget_w);
            cmds.push(Cmd { node: victim.clone(), payload: CMD_OFF.into() });
            let rt = self.units.entry(victim.clone()).or_default();
            rt.last_cmd_at = Some(now);
            rt.shed_at = Some(now);
            self.last_change = Some(now);
            changed = true;
            self.event(
                now,
                &victim,
                format!("Délestage : moyenne 15 min {:.0} W > budget {:.0} W", avg.unwrap_or(0.0), cfg.budget_w),
            );
        }

        // ---- Démarrage échelonné : une seule unité, la plus prioritaire en attente ----
        let gate_why = if changed || !settled {
            Some(format!("attente stabilisation ({} min)", (settle_left_s + 59) / 60))
        } else if !data_ok {
            Some("mesure de consommation indisponible".to_string())
        } else if avg.is_some_and(|a| a >= cfg.start_below_w) {
            Some(format!("moyenne {:.0} W ≥ {:.0} W", avg.unwrap_or(0.0), cfg.start_below_w))
        } else {
            None
        };
        to_start.sort();
        // Unités en observation : ce qu'elles feraient, sans bloquer les automatiques.
        for (_, node, _) in to_start.iter().filter(|(_, _, auto)| !*auto) {
            let text = match &gate_why {
                Some(why) => format!("Observation : démarrage en attente ({why})"),
                None => "Observation : serait mise en marche ECO 50 % maintenant".to_string(),
            };
            if gate_why.is_none() {
                self.event(now, node, "Mise en marche chauffage ECO 50 % (observation)".into());
            }
            if let Some(s) = status.get_mut(node) {
                s.text = text;
            }
        }
        let to_start: Vec<(u8, String, bool)> = to_start.into_iter().filter(|(_, _, auto)| *auto).collect();
        if let Some((_, node, _)) = to_start.first().cloned() {
            let o = obs.get(&node).cloned().unwrap_or_default();
            let gate_why = gate_why.clone();
            let st = status.get_mut(&node).unwrap();
            match gate_why {
                Some(why) => st.text = format!("Démarrage en attente : {why}"),
                None if self.can_cmd(&node, now) => {
                    let prep_since = self.units.get(&node).and_then(|r| r.prep_since);
                    let prep_timed_out = prep_since.is_some_and(|t| (now - t).num_seconds() >= PREP_TIMEOUT_S);
                    if o.eco50() || prep_timed_out {
                        cmds.push(Cmd { node: node.clone(), payload: CMD_START.into() });
                        let rt = self.units.entry(node.clone()).or_default();
                        rt.last_cmd_at = Some(now);
                        rt.prep_since = None;
                        rt.shed_at = None;
                        self.last_change = Some(now);
                        st.text = "Mise en marche ECO 50 % envoyée".into();
                        self.event(now, &node, "Mise en marche chauffage ECO 50 %".to_string());
                    } else {
                        cmds.push(Cmd { node: node.clone(), payload: CMD_PREP.into() });
                        let rt = self.units.entry(node.clone()).or_default();
                        rt.last_cmd_at = Some(now);
                        rt.prep_since.get_or_insert(now);
                        st.text = "Préparation ECO + 50 % avant mise en marche".into();
                        self.event(now, &node, "Préparation ECO + 50 % avant mise en marche".to_string());
                    }
                }
                None => st.text = "Mise en marche en cours".into(),
            }
            for (_, other, _) in to_start.iter().skip(1) {
                if let Some(s) = status.get_mut(other) {
                    s.text = "Démarrage en attente : une unité plus prioritaire démarre d'abord".into();
                }
            }
        }

        // Observation : rien n'est envoyé pour ces unités.
        cmds.retain(|c| !observed.contains(&c.node));
        let status = Status {
            ts: now,
            season,
            budget_w: cfg.budget_w,
            power_w,
            avg15_w: avg.map(|a| (a * 10.0).round() / 10.0),
            data_ok,
            settle_left_s: self.last_change.map_or(0, |t| (settle_s - (now - t).num_seconds()).max(0)),
            units: status,
            events: self.events.iter().cloned().collect(),
            config_error: None,
        };
        (cmds, status)
    }
}

/// JSON de la configuration par défaut (publiée retenue au premier démarrage).
pub fn default_config_json() -> String {
    serde_json::to_string(&RulesConfig::default()).unwrap_or_else(|_| json!({}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn local(d: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M").unwrap()
    }
    fn utc(d: &str) -> DateTime<Utc> {
        Utc.from_utc_datetime(&local(d))
    }
    fn unit(power: bool, preset: &str, lvl: u8, at: DateTime<Utc>) -> UnitObs {
        UnitObs { online: true, power: Some(power), preset: Some(preset.into()), pwr_level: Some(lvl), updated: Some(at) }
    }
    fn active(mut c: RulesConfig) -> RulesConfig {
        for u in c.units.values_mut() {
            u.mode = Some(UnitMode::Auto);
        }
        c
    }
    /// Remplit 15 min de mesures à `w` jusqu'à `end`.
    fn feed(e: &mut Engine, end: DateTime<Utc>, w: f64) {
        for i in (0..=90).rev() {
            e.on_power(end - Duration::seconds(i * 10), w);
        }
    }

    #[test]
    fn default_config_is_valid_and_roundtrips() {
        let c = RulesConfig::default();
        c.validate().unwrap();
        let back: RulesConfig = serde_json::from_str(&default_config_json()).unwrap();
        assert_eq!(back, c);
        assert!(c.units.values().all(|u| c.unit_mode(u) == UnitMode::Observe), "observation par défaut");
    }

    #[test]
    fn validation_rejects_bad_values() {
        let c = RulesConfig { winter_start: "13-01".into(), ..Default::default() };
        assert!(c.validate().is_err());
        let mut c = RulesConfig::default();
        c.units.get_mut("Shorai-31").unwrap().slots[0].at = "9:00".into();
        assert!(c.validate().is_err());
        let mut c = RulesConfig::default();
        c.units.get_mut("Shorai-31").unwrap().slots[1].at = "09:00".into();
        assert!(c.validate().is_err(), "deux créneaux à la même heure");
        let c = RulesConfig { budget_w: 50.0, ..Default::default() };
        assert!(c.validate().is_err());
        assert!(serde_json::from_str::<RulesConfig>(r#"{"winter_start":"11-01","oops":1}"#).is_err());
    }

    #[test]
    fn winter_wraps_over_new_year() {
        let c = RulesConfig::default();
        let d = |s| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert!(c.in_winter(d("2026-12-12")));
        assert!(c.in_winter(d("2027-01-15")));
        assert!(c.in_winter(d("2026-11-01")));
        assert!(c.in_winter(d("2027-03-31")));
        assert!(!c.in_winter(d("2027-04-01")));
        assert!(!c.in_winter(d("2026-07-14")));
    }

    #[test]
    fn slots_cycle_over_24h() {
        let r = &RulesConfig::default().units["Shorai-31"];
        let (a, start, next) = current_slot(&r.slots, local("2026-12-12 08:00")).unwrap();
        assert_eq!(a, SlotAction::Off, "08:00 = créneau 23:00 de la veille");
        assert_eq!(start, local("2026-12-11 23:00"));
        assert_eq!(next, local("2026-12-12 09:00"));
        assert_eq!(current_slot(&r.slots, local("2026-12-12 12:00")).unwrap().0, SlotAction::Off);
        let (a, _, next) = current_slot(&r.slots, local("2026-12-12 17:00")).unwrap();
        assert_eq!(a, SlotAction::Eco50);
        assert_eq!(next, local("2026-12-12 23:00"));
        let (a, _, next) = current_slot(&r.slots, local("2026-12-12 23:30")).unwrap();
        assert_eq!(a, SlotAction::Off);
        assert_eq!(next, local("2026-12-13 09:00"));
        let k = &RulesConfig::default().units["Shorai-33"];
        assert_eq!(current_slot(&k.slots, local("2026-12-12 19:00")).unwrap().0, SlotAction::Off);
    }

    #[test]
    fn kitchen_is_switched_off_in_winter_only() {
        let c = active(RulesConfig::default());
        let mut e = Engine::default();
        let now = utc("2026-12-12 12:00");
        let obs = BTreeMap::from([("Shorai-33".to_string(), unit(true, "eco", 50, now))]);
        let (cmds, _) = e.tick(&c, &obs, now, local("2026-12-12 12:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-33".into(), payload: CMD_OFF.into() }]);
        // Pas de renvoi avant CMD_GAP_S.
        let (cmds, _) = e.tick(&c, &obs, now + Duration::seconds(10), local("2026-12-12 12:00"));
        assert!(cmds.is_empty());
        // Été : rien.
        let mut e = Engine::default();
        let now = utc("2027-06-12 12:00");
        let obs = BTreeMap::from([("Shorai-33".to_string(), unit(true, "eco", 50, now))]);
        let (cmds, st) = e.tick(&c, &obs, now, local("2027-06-12 12:00"));
        assert!(cmds.is_empty());
        assert!(!st.season);
    }

    #[test]
    fn dry_run_sends_nothing_but_reports() {
        let c = RulesConfig::default();
        let mut e = Engine::default();
        let now = utc("2026-12-12 12:00");
        let obs = BTreeMap::from([("Shorai-33".to_string(), unit(true, "eco", 50, now))]);
        let (cmds, st) = e.tick(&c, &obs, now, local("2026-12-12 12:00"));
        assert!(cmds.is_empty());
        assert!(st.events[0].text.contains("observation"));
    }

    #[test]
    fn evening_start_is_staggered_by_priority() {
        let c = active(RulesConfig::default());
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 17:00");
        feed(&mut e, t0, 13.0);
        let obs = BTreeMap::from([
            ("Shorai-31".to_string(), unit(false, "eco", 50, t0)),
            ("Shorai-32".to_string(), unit(false, "eco", 50, t0)),
            ("Shorai-33".to_string(), unit(false, "eco", 50, t0)),
        ]);
        // 17:00 : seule la 32 (priorité 1) démarre.
        let (cmds, st) = e.tick(&c, &obs, t0, local("2026-12-12 17:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: CMD_START.into() }]);
        assert!(st.units["Shorai-31"].text.contains("plus prioritaire"));
        // 17:05 : la 32 tourne, la 31 attend la stabilisation.
        let t1 = t0 + Duration::minutes(5);
        let mut obs2 = obs.clone();
        obs2.insert("Shorai-32".into(), unit(true, "eco", 50, t1));
        obs2.insert("Shorai-31".into(), unit(false, "eco", 50, t1));
        obs2.insert("Shorai-33".into(), unit(false, "eco", 50, t1));
        feed(&mut e, t1, 1400.0);
        let (cmds, st) = e.tick(&c, &obs2, t1, local("2026-12-12 17:05"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-31"].text.contains("stabilisation"));
        // 17:20 : stabilisé mais moyenne 800 W ≥ 750 W → attente.
        let t2 = t0 + Duration::minutes(20);
        for (_, o) in obs2.iter_mut() { o.updated = Some(t2); }
        feed(&mut e, t2, 800.0);
        let (cmds, st) = e.tick(&c, &obs2, t2, local("2026-12-12 17:20"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-31"].text.contains("≥ 750"));
        // 17:40 : moyenne 500 W → la 31 démarre.
        let t3 = t0 + Duration::minutes(40);
        for (_, o) in obs2.iter_mut() { o.updated = Some(t3); }
        feed(&mut e, t3, 500.0);
        let (cmds, _) = e.tick(&c, &obs2, t3, local("2026-12-12 17:40"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-31".into(), payload: CMD_START.into() }]);
    }

    #[test]
    fn start_prepares_eco50_before_power_on() {
        let c = active(RulesConfig::default());
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 17:00");
        feed(&mut e, t0, 13.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "standard", 100, t0))]);
        let (cmds, _) = e.tick(&c, &obs, t0, local("2026-12-12 17:00"));
        assert_eq!(cmds[0].payload, CMD_PREP);
        // Relue ECO 50 → mise en marche.
        let t1 = t0 + Duration::seconds(60);
        feed(&mut e, t1, 13.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "eco", 50, t1))]);
        let (cmds, _) = e.tick(&c, &obs, t1, local("2026-12-12 17:01"));
        assert_eq!(cmds[0].payload, CMD_START);
        // Jamais relue → commande complète après PREP_TIMEOUT_S.
        let mut e = Engine::default();
        feed(&mut e, t0, 13.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "standard", 100, t0))]);
        e.tick(&c, &obs, t0, local("2026-12-12 17:00"));
        let t1 = t0 + Duration::seconds(60);
        feed(&mut e, t1, 13.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "standard", 100, t1))]);
        let (cmds, _) = e.tick(&c, &obs, t1, local("2026-12-12 17:01"));
        assert_eq!(cmds[0].payload, CMD_START);
    }

    #[test]
    fn running_unit_is_corrected_to_eco50() {
        let c = active(RulesConfig::default());
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 20:00");
        feed(&mut e, t0, 600.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(true, "standard", 100, t0))]);
        let (cmds, _) = e.tick(&c, &obs, t0, local("2026-12-12 20:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: CMD_PREP.into() }]);
    }

    #[test]
    fn over_budget_sheds_lowest_priority_never_the_top_one() {
        let c = active(RulesConfig::default());
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 20:00");
        feed(&mut e, t0, 1200.0);
        let both = BTreeMap::from([
            ("Shorai-31".to_string(), unit(true, "eco", 50, t0)),
            ("Shorai-32".to_string(), unit(true, "eco", 50, t0)),
        ]);
        let (cmds, st) = e.tick(&c, &both, t0, local("2026-12-12 20:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-31".into(), payload: CMD_OFF.into() }]);
        assert!(st.units["Shorai-31"].shed);
        // La 32 seule au-dessus du budget : jamais délestée.
        let mut e = Engine::default();
        feed(&mut e, t0, 1500.0);
        let only32 = BTreeMap::from([("Shorai-32".to_string(), unit(true, "eco", 50, t0))]);
        let (cmds, _) = e.tick(&c, &only32, t0, local("2026-12-12 20:00"));
        assert!(cmds.is_empty());
    }

    #[test]
    fn shed_unit_restarts_after_min_off_when_budget_allows() {
        let c = active(RulesConfig::default());
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 20:00");
        feed(&mut e, t0, 1200.0);
        let obs = |t, on31| {
            BTreeMap::from([
                ("Shorai-31".to_string(), unit(on31, "eco", 50, t)),
                ("Shorai-32".to_string(), unit(true, "eco", 50, t)),
            ])
        };
        e.tick(&c, &obs(t0, true), t0, local("2026-12-12 20:00"));
        // 20 min plus tard, moyenne basse mais délestage < 30 min → pas de relance.
        let t1 = t0 + Duration::minutes(20);
        feed(&mut e, t1, 500.0);
        let (cmds, st) = e.tick(&c, &obs(t1, false), t1, local("2026-12-12 20:20"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-31"].text.contains("relance possible"));
        // 31 min → relance.
        let t2 = t0 + Duration::minutes(31);
        feed(&mut e, t2, 500.0);
        let (cmds, _) = e.tick(&c, &obs(t2, false), t2, local("2026-12-12 20:31"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-31".into(), payload: CMD_START.into() }]);
    }

    #[test]
    fn legacy_global_dry_run_maps_to_unit_modes() {
        let json = r#"{"winter_start":"11-01","winter_end":"03-31","budget_w":900.0,"dry_run":true,
            "units":{"Shorai-33":{"priority":3,"slots":[{"at":"00:00","action":"off"}],"suspended":null}}}"#;
        let c: RulesConfig = serde_json::from_str(json).unwrap();
        assert_eq!(c.unit_mode(&c.units["Shorai-33"]), UnitMode::Observe);
        let c: RulesConfig = serde_json::from_str(&json.replace("true", "false")).unwrap();
        assert_eq!(c.unit_mode(&c.units["Shorai-33"]), UnitMode::Auto);
    }

    #[test]
    fn modes_are_per_unit() {
        // 33 en manuel (rallumée) : rien ; 31 en observation (allumée hors créneau) :
        // rien d'envoyé mais décision journalisée ; 32 en automatique : arrêt envoyé.
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-33").unwrap().mode = Some(UnitMode::Manual);
        c.units.get_mut("Shorai-31").unwrap().mode = Some(UnitMode::Observe);
        let now = utc("2026-12-12 12:00");
        let obs = BTreeMap::from([
            ("Shorai-31".to_string(), unit(true, "eco", 50, now)),
            ("Shorai-32".to_string(), unit(true, "eco", 50, now)),
            ("Shorai-33".to_string(), unit(true, "eco", 50, now)),
        ]);
        let (cmds, st) = Engine::default().tick(&c, &obs, now, local("2026-12-12 12:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: CMD_OFF.into() }]);
        assert!(st.units["Shorai-33"].text.contains("manuel"));
        assert!(st.events.iter().any(|e| e.node == "Shorai-31" && e.text.contains("observation")));
    }

    #[test]
    fn observed_unit_does_not_block_automatic_start() {
        // 32 (priorité 1) en observation, 31 en automatique : la 31 démarre seule.
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().mode = Some(UnitMode::Observe);
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 17:00");
        feed(&mut e, t0, 13.0);
        let obs = BTreeMap::from([
            ("Shorai-31".to_string(), unit(false, "eco", 50, t0)),
            ("Shorai-32".to_string(), unit(false, "eco", 50, t0)),
        ]);
        let (cmds, st) = e.tick(&c, &obs, t0, local("2026-12-12 17:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-31".into(), payload: CMD_START.into() }]);
        assert!(st.units["Shorai-32"].text.starts_with("Observation"));
    }

    #[test]
    fn shedding_only_targets_automatic_units() {
        // 31 en observation : pas de délestage simulé qui toucherait la 32.
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-31").unwrap().mode = Some(UnitMode::Observe);
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 20:00");
        feed(&mut e, t0, 1300.0);
        let obs = BTreeMap::from([
            ("Shorai-31".to_string(), unit(true, "eco", 50, t0)),
            ("Shorai-32".to_string(), unit(true, "eco", 50, t0)),
        ]);
        let (cmds, _) = e.tick(&c, &obs, t0, local("2026-12-12 20:00"));
        assert!(cmds.is_empty(), "32 = la plus prioritaire, 31 en observation");
    }

    #[test]
    fn suspension_leaves_the_unit_alone() {
        let mut c = active(RulesConfig::default());
        let now = utc("2026-12-12 12:00");
        c.units.get_mut("Shorai-33").unwrap().suspended =
            Some(Suspension { kind: SuspendKind::Manual, since: "2026-12-10T08:00:00".into() });
        let obs = BTreeMap::from([("Shorai-33".to_string(), unit(true, "standard", 100, now))]);
        let (cmds, st) = Engine::default().tick(&c, &obs, now, local("2026-12-12 12:00"));
        assert!(cmds.is_empty());
        assert_eq!(st.units["Shorai-33"].mode, UnitMode::Manual, "ancienne suspension manuelle = mode manuel");

        // Jusqu'au prochain créneau : active dans le créneau où elle a été posée…
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().suspended =
            Some(Suspension { kind: SuspendKind::NextSlot, since: "2026-12-12T10:00:00".into() });
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(true, "standard", 100, now))]);
        let (cmds, st) = Engine::default().tick(&c, &obs, now, local("2026-12-12 12:00"));
        assert!(cmds.is_empty());
        assert_eq!(st.units["Shorai-32"].until.as_deref(), Some("17:00"));
        // … et expirée après 17:00 : la règle reprend la main.
        let t = utc("2026-12-12 17:00");
        let mut e = Engine::default();
        feed(&mut e, t, 13.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(true, "standard", 100, t))]);
        let (cmds, st) = e.tick(&c, &obs, t, local("2026-12-12 17:00"));
        assert_eq!(st.units["Shorai-32"].suspended, None);
        assert_eq!(cmds[0].payload, CMD_PREP);
    }

    #[test]
    fn no_start_without_power_data_and_no_action_on_offline_units() {
        let c = active(RulesConfig::default());
        let t0 = utc("2026-12-12 17:00");
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "eco", 50, t0))]);
        let (cmds, st) = Engine::default().tick(&c, &obs, t0, local("2026-12-12 17:00"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-32"].text.contains("indisponible"));
        let mut off = unit(true, "eco", 50, t0);
        off.online = false;
        let obs = BTreeMap::from([("Shorai-33".to_string(), off)]);
        let (cmds, _) = Engine::default().tick(&c, &obs, t0, local("2026-12-12 17:00"));
        assert!(cmds.is_empty());
    }
}
