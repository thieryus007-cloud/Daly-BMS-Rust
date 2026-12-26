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
//!   créneau suivant, cycle sur 24 h) : `off` (arrêt imposé), `on` (mise en marche
//!   automatique avec les réglages du créneau : mode, préréglage, puissance, consigne,
//!   ventilation — chacun imposé ou laissé libre), `free` (libre). `eco50` (ancienne
//!   forme) = `on` chauffage, ECO, 50 %.
//! - Règle d'une unité **suspendue** depuis la page : plus aucune action sur elle,
//!   jusqu'au prochain créneau ou jusqu'à réactivation.
//! - Budget (moyenne glissante 15 min de la puissance mesurée) : démarrages échelonnés
//!   par priorité (un à la fois, `settle_min` entre deux changements, seulement si la
//!   moyenne est sous `start_below_w`) ; au-delà de `budget_w`, arrêt de l'unité `eco50`
//!   en marche la moins prioritaire — jamais la plus prioritaire en marche — puis
//!   relance après `shed_min_off_min` quand la moyenne le permet. Budget au pilote
//!   `automatismes` (`toshiba_ac.budget_pilote`, phase 9.2) : l'unité à délester et l'unité à
//!   démarrer viennent de la décision `toshiba:budget` de home-rules (programme
//!   `toshiba-budget-programme`) ; stabilisation, arrêt minimal, préparation et délai entre
//!   deux commandes gardés, et jamais de démarrage tant que la moyenne dépasse le budget. Le
//!   statut publie les entrées du choix (avant les commandes du tick) et le choix
//!   d'energy-manager, pour la comparaison en observation.
//! - Démarrage : réglages (préréglage, puissance, consigne, ventilation) envoyés d'abord
//!   (unité arrêtée), mise en marche une fois relus (le firmware applique `power` avant
//!   `preset`/`power_level` dans une même commande) ; repli au bout de
//!   `PREP_TIMEOUT_S` : commande complète. En marche, tout écart à un réglage imposé
//!   est corrigé.

use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Délai minimal entre deux commandes à une même unité (relecture d'état ≈ 1-2 s).
pub const CMD_GAP_S: i64 = 60;
/// Préparation (réglages) non relue après ce délai → commande de démarrage complète.
pub const PREP_TIMEOUT_S: i64 = 60;
/// État d'une unité plus vieux que ça → considérée hors ligne (aucune action).
pub const UNIT_STALE_S: i64 = 300;
/// Dernière mesure de puissance plus vieille que ça → données manquantes.
pub const POWER_STALE_S: i64 = 300;
/// Couverture minimale de la fenêtre de moyenne avant toute décision de budget.
pub const MIN_COVERAGE_S: i64 = 300;
/// Fenêtre de la moyenne glissante (délai de réaction de l'unité extérieure 5-15 min).
pub const AVG_WINDOW_S: i64 = 900;
/// Régulation : durée minimale entre deux bascules de préréglage (chaque bascule arrête
/// le compresseur 2-3 min puis il remonte en ~10 min ; le capteur de l'unité intérieure
/// réagit vite aux changements de soufflage).
pub const REG_MIN_DWELL_S: i64 = 1200;
/// Capteur de pièce (`santuario/toshiba_rules/room/<node>`) plus vieux que ça → ignoré
/// (la régulation garde alors son état ; elle ne retombe pas sur le capteur de l'unité,
/// faussé par son propre soufflage).
pub const ROOM_STALE_S: i64 = 1200;
/// Nombre d'événements gardés pour la page.
pub const MAX_EVENTS: usize = 30;
/// Correction en marche : un réglage envoyé autant de fois de suite sans être relu est
/// tenu pour refusé par l'unité ; il n'est alors renvoyé qu'une fois par [`FIX_RETRY_S`]
/// (les autres réglages restent corrigés normalement).
pub const MAX_FIX_TRIES: u8 = 3;
pub const FIX_RETRY_S: i64 = 1800;

// ---------------------------------------------------------------------------
// Configuration (retenue sur santuario/toshiba_rules/config)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotAction {
    Off,
    /// Ancienne forme de `On` : chauffage, ECO, 50 %.
    Eco50,
    On,
    Free,
}

/// Valeurs acceptées (mêmes listes que le firmware et la page).
pub const MODES: [&str; 5] = ["heat", "cool", "heat_cool", "dry", "fan_only"];
pub const PRESETS: [&str; 11] = [
    "standard", "hi_power", "silent_1", "eco", "eight_deg", "sleep", "floor", "comfort",
    "silent_2", "fireplace_1", "fireplace_2",
];
pub const FANS: [&str; 7] = ["auto", "quiet", "low", "low_medium", "medium", "medium_high", "high"];
pub const POWER_LEVELS: [u8; 3] = [50, 75, 100];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    /// Heure locale `HH:MM`.
    pub at: String,
    pub action: SlotAction,
    /// Réglages d'un créneau `on` (absent = non imposé ; mode absent = chauffage).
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
    /// Régulation sur la température lue par l'unité : sous `temp_low` → préréglage
    /// `preset_below` (relance), au-dessus de `temp_high` → retour à `preset`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_below: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_low: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_high: Option<u8>,
    /// Capteur de la régulation (cf. [`REG_SENSORS`]) ; absent = `room`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reg_sensor: Option<String>,
}

/// Capteurs de régulation : `room` = capteur de pièce s'il a déjà été reçu, sinon
/// l'unité ; `unit` = capteur de l'unité seul ; `max` = le plus chaud des deux (retour
/// au préréglage normal dès que l'un atteint le seuil haut, relance seulement si les
/// deux sont sous le seuil bas).
pub const REG_SENSORS: [&str; 3] = ["room", "unit", "max"];

/// Régulation d'un créneau de marche (cf. [`Slot::preset_below`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regulation {
    pub preset_below: String,
    pub temp_low: u8,
    pub temp_high: u8,
    pub sensor: String,
}

/// Réglages imposés par un créneau de marche.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunSettings {
    pub mode: String,
    pub preset: Option<String>,
    pub power_level: Option<u8>,
    pub target_temp: Option<u8>,
    pub fan: Option<String>,
}

impl RunSettings {
    /// Texte court : « chauffage ECO 50 % 19 °C ».
    pub fn label(&self) -> String {
        let mode = match self.mode.as_str() {
            "heat" => "chauffage",
            "cool" => "froid",
            "heat_cool" => "auto",
            "dry" => "déshumidification",
            "fan_only" => "ventilation",
            m => m,
        };
        let mut s = mode.to_string();
        if let Some(p) = &self.preset {
            s.push(' ');
            s.push_str(&match p.as_str() {
                "eco" => "ECO".to_string(),
                "standard" => "standard".to_string(),
                "hi_power" => "Hi POWER".to_string(),
                other => other.replace('_', " "),
            });
        }
        if let Some(l) = self.power_level {
            s.push_str(&format!(" {l} %"));
        }
        if let Some(t) = self.target_temp {
            s.push_str(&format!(" {t} °C"));
        }
        if let Some(f) = &self.fan {
            s.push_str(&format!(" ventil. {}", f.replace('_', " ")));
        }
        s
    }

    /// Réglages (hors marche/mode) qui diffèrent de l'état observé.
    fn diff(&self, o: &UnitObs) -> serde_json::Map<String, serde_json::Value> {
        let mut m = serde_json::Map::new();
        if let Some(p) = &self.preset {
            if o.preset.as_deref() != Some(p.as_str()) {
                m.insert("preset".into(), json!(p));
            }
        }
        if let Some(l) = self.power_level {
            if o.pwr_level != Some(l) {
                m.insert("power_level".into(), json!(l));
            }
        }
        if let Some(t) = self.target_temp {
            if o.target_temp != Some(t) {
                m.insert("target_temp".into(), json!(t));
            }
        }
        if let Some(f) = &self.fan {
            if o.fan.as_deref() != Some(f.as_str()) {
                m.insert("fan".into(), json!(f));
            }
        }
        m
    }

    /// Commande de mise en marche complète.
    fn start_cmd(&self) -> String {
        let mut m = serde_json::Map::new();
        m.insert("power".into(), json!(true));
        m.insert("mode".into(), json!(self.mode));
        if let Some(p) = &self.preset {
            m.insert("preset".into(), json!(p));
        }
        if let Some(l) = self.power_level {
            m.insert("power_level".into(), json!(l));
        }
        if let Some(t) = self.target_temp {
            m.insert("target_temp".into(), json!(t));
        }
        if let Some(f) = &self.fan {
            m.insert("fan".into(), json!(f));
        }
        serde_json::Value::Object(m).to_string()
    }
}

impl Slot {
    pub fn new(at: &str, action: SlotAction) -> Self {
        Slot {
            at: at.into(),
            action,
            mode: None,
            preset: None,
            power_level: None,
            target_temp: None,
            fan: None,
            preset_below: None,
            temp_low: None,
            temp_high: None,
            reg_sensor: None,
        }
    }

    /// Régulation configurée (les trois champs présents).
    pub fn regulation(&self) -> Option<Regulation> {
        Some(Regulation {
            preset_below: self.preset_below.clone()?,
            temp_low: self.temp_low?,
            temp_high: self.temp_high?,
            sensor: self.reg_sensor.clone().unwrap_or_else(|| "room".into()),
        })
    }

    /// Réglages d'un créneau de marche (`None` pour `off` / `free`).
    pub fn run_settings(&self) -> Option<RunSettings> {
        match self.action {
            SlotAction::Eco50 => Some(RunSettings {
                mode: "heat".into(),
                preset: Some("eco".into()),
                power_level: Some(50),
                target_temp: self.target_temp,
                fan: self.fan.clone(),
            }),
            SlotAction::On => Some(RunSettings {
                mode: self.mode.clone().unwrap_or_else(|| "heat".into()),
                preset: self.preset.clone(),
                power_level: self.power_level,
                target_temp: self.target_temp,
                fan: self.fan.clone(),
            }),
            SlotAction::Off | SlotAction::Free => None,
        }
    }

    fn validate(&self, node: &str) -> Result<(), String> {
        let has_settings = self.mode.is_some()
            || self.preset.is_some()
            || self.power_level.is_some()
            || self.target_temp.is_some()
            || self.fan.is_some()
            || self.preset_below.is_some()
            || self.temp_low.is_some()
            || self.temp_high.is_some()
            || self.reg_sensor.is_some();
        if has_settings && matches!(self.action, SlotAction::Off | SlotAction::Free) {
            return Err(format!("{node} {} : réglages seulement pour un créneau de marche", self.at));
        }
        if self.mode.as_deref().is_some_and(|m| !MODES.contains(&m)) {
            return Err(format!("{node} {} : mode invalide", self.at));
        }
        if self.preset.as_deref().is_some_and(|p| !PRESETS.contains(&p)) {
            return Err(format!("{node} {} : préréglage invalide", self.at));
        }
        if self.power_level.is_some_and(|l| !POWER_LEVELS.contains(&l)) {
            return Err(format!("{node} {} : puissance 50, 75 ou 100 %", self.at));
        }
        if self.target_temp.is_some_and(|t| !(5..=30).contains(&t)) {
            return Err(format!("{node} {} : consigne hors plage 5-30 °C", self.at));
        }
        if self.fan.as_deref().is_some_and(|f| !FANS.contains(&f)) {
            return Err(format!("{node} {} : ventilation invalide", self.at));
        }
        let reg = [
            self.preset_below.is_some(),
            self.temp_low.is_some(),
            self.temp_high.is_some(),
            self.reg_sensor.is_some(),
        ];
        if reg.iter().any(|x| *x) {
            let Some(r) = self.regulation() else {
                return Err(format!("{node} {} : régulation incomplète (préréglage de relance + seuils bas et haut)", self.at));
            };
            if !PRESETS.contains(&r.preset_below.as_str()) {
                return Err(format!("{node} {} : préréglage de relance invalide", self.at));
            }
            if !REG_SENSORS.contains(&r.sensor.as_str()) {
                return Err(format!("{node} {} : capteur de régulation invalide", self.at));
            }
            if self.preset.is_none() {
                return Err(format!("{node} {} : régulation sans préréglage normal", self.at));
            }
            if !(5..=30).contains(&r.temp_low) || !(5..=30).contains(&r.temp_high) || r.temp_low >= r.temp_high {
                return Err(format!("{node} {} : seuils de régulation invalides (bas < haut, 5-30 °C)", self.at));
            }
        }
        Ok(())
    }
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
        let slot = Slot::new;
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
                s.validate(node)?;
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
pub fn current_slot(slots: &[Slot], local: NaiveDateTime) -> Option<(Slot, NaiveDateTime, NaiveDateTime)> {
    let mut parsed: Vec<(NaiveTime, &Slot)> =
        slots.iter().filter_map(|s| parse_hhmm(&s.at).map(|t| (t, s))).collect();
    if parsed.is_empty() {
        return None;
    }
    parsed.sort_by_key(|(t, _)| *t);
    let today = local.date();
    let now_t = local.time();
    let (start, action) = match parsed.iter().rev().find(|(t, _)| *t <= now_t) {
        Some(&(t, a)) => (today.and_time(t), a.clone()),
        None => {
            let &(t, a) = parsed.last().unwrap();
            ((today - Duration::days(1)).and_time(t), a.clone())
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
    pub target_temp: Option<u8>,
    pub fan: Option<String>,
    pub mode: Option<String>,
    /// Température lue par l'unité intérieure (°C, entière, faussée par le soufflage).
    pub room_temp: Option<i8>,
    /// Capteur de pièce indépendant (°C) et heure de réception.
    pub room_ext: Option<f32>,
    pub room_ext_at: Option<DateTime<Utc>>,
    pub updated: Option<DateTime<Utc>>,
}

impl UnitObs {
    /// Température de référence : capteur de pièce s'il a déjà été reçu (`None` s'il est
    /// trop vieux), sinon celle de l'unité. Renvoie (°C, source).
    pub fn reference_temp(&self, now: DateTime<Utc>) -> (Option<f32>, &'static str) {
        if self.room_ext_at.is_some() {
            let fresh = self.room_ext_at.is_some_and(|t| (now - t).num_seconds() <= ROOM_STALE_S);
            return (self.room_ext.filter(|_| fresh), "capteur pièce");
        }
        (self.room_temp.map(f32::from), "unité")
    }

    /// Température utilisée par la régulation selon son capteur (cf. [`REG_SENSORS`]).
    /// Renvoie (°C, libellé de la source). En `max`, un capteur de pièce déjà reçu mais
    /// trop vieux suspend la régulation (comme en `room`) : l'unité seule, faussée vers
    /// le bas en ECO, déclencherait des relances à tort.
    pub fn reg_temp(&self, now: DateTime<Utc>, sensor: &str) -> (Option<f32>, String) {
        let unit = self.room_temp.map(f32::from);
        match sensor {
            "unit" => (unit, "unité".into()),
            "max" if self.room_ext_at.is_some() => {
                let (room, _) = self.reference_temp(now);
                match (room, unit) {
                    (Some(r), Some(u)) => {
                        (Some(r.max(u)), format!("plus chaud (pièce {r:.1} / unité {u:.0}) :"))
                    }
                    (Some(r), None) => (Some(r), "capteur pièce".into()),
                    (None, _) => (None, "capteur pièce".into()),
                }
            }
            "max" => (unit, "unité".into()),
            _ => {
                let (t, src) = self.reference_temp(now);
                (t, src.into())
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
struct UnitRt {
    last_cmd_at: Option<DateTime<Utc>>,
    shed_at: Option<DateTime<Utc>>,
    prep_since: Option<DateTime<Utc>>,
    last_event: Option<String>,
    /// Régulation : relance en cours, et heure de la dernière bascule.
    reg_boost: bool,
    reg_changed_at: Option<DateTime<Utc>>,
    /// Correction en marche, par réglage envoyé et pas encore relu.
    fix_tries: BTreeMap<String, FixTry>,
    /// Réglages refusés déjà signalés dans les événements.
    refused_logged: Vec<String>,
    /// Préréglage visé en marche et heure de son dernier changement (garde-fou des
    /// bascules de préréglage d'une décision de home-rules).
    preset_cible: Option<String>,
    preset_cible_at: Option<DateTime<Utc>>,
}

/// Envois d'un même réglage restés sans effet. Oublié dès que le réglage est relu, que la
/// valeur voulue change ou que la valeur relue change (l'unité accepte à nouveau).
#[derive(Debug, Clone)]
struct FixTry {
    want: serde_json::Value,
    read: Option<String>,
    sent: u8,
    last: DateTime<Utc>,
}

/// Valeur relue sur l'unité pour un réglage de correction.
fn read_value(field: &str, o: &UnitObs) -> Option<String> {
    match field {
        "target_temp" => o.target_temp.map(|t| t.to_string()),
        "power_level" => o.pwr_level.map(|l| l.to_string()),
        "preset" => o.preset.clone(),
        "fan" => o.fan.clone(),
        "mode" => o.mode.clone(),
        _ => None,
    }
}

/// « consigne 19 °C (relue 18 °C) » : réglage voulu et valeur relue sur l'unité.
fn refused_text(field: &str, want: &serde_json::Value, o: &UnitObs) -> String {
    let w = want.as_str().map_or_else(|| want.to_string(), str::to_string);
    let r = read_value(field, o).unwrap_or_else(|| "?".into());
    match field {
        "target_temp" => format!("consigne {w} °C (relue {r} °C)"),
        "power_level" => format!("puissance {w} % (relue {r} %)"),
        "preset" => format!("préréglage {w} (relu {r})"),
        "fan" => format!("ventilation {w} (relue {r})"),
        "mode" => format!("mode {w} (relu {r})"),
        f => format!("{f} {w} (relu {r})"),
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UnitStatus {
    /// Mode effectif : `auto` / `observe` / `manual`.
    pub mode: UnitMode,
    /// Action du créneau en cours (`off` / `on` / `eco50` / `free`), `null` hors saison.
    pub action: Option<SlotAction>,
    /// Heure locale du prochain créneau `HH:MM`.
    pub until: Option<String>,
    /// Suspension en vigueur (`next_slot` / `manual`), `null` si règle active.
    pub suspended: Option<SuspendKind>,
    pub shed: bool,
    /// Température de référence de la régulation (°C) et sa source.
    pub room_temp_c: Option<f32>,
    pub room_src: Option<String>,
    /// Ce que fait la règle, en clair.
    pub text: String,
    /// Pilote `automatismes` (`toshiba_ac.pilotes`) : absent pour une unité pilotée par les
    /// règles d'energy-manager.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pilote: Option<String>,
    /// Source de l'action et des réglages : `automatismes` (décision de home-rules) ou
    /// `energy-manager` (retour aux règles) ; absent sans pilote `automatismes`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Raison du retour aux règles (pilote `automatismes`, décision non applicable).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retour: Option<String>,
    /// Raison de la décision appliquée et automatisme qui l'a publiée.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
}

/// Décision d'un automatisme appliquée à une unité à la place de son créneau (pilote
/// `automatismes`, décision fraîche d'un automatisme actif : cf. [`super::decision`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    /// `On`, `Off` ou `Free`.
    pub action: SlotAction,
    /// Réglages imposés d'une action `On` (préréglage de relance déjà choisi par home-rules).
    pub settings: RunSettings,
    pub raison: String,
    pub automatisme: Option<String>,
}

/// Pilotage d'une unité au tick ; une unité absente de la table suit les règles.
#[derive(Debug, Clone, PartialEq)]
pub enum Pilotage {
    /// Décision applicable : remplace l'action et les réglages du créneau.
    Decision(Applied),
    /// Pilote `automatismes` sans décision applicable : retour aux règles (raison).
    Retour(String),
}

/// Décision de budget d'un automatisme (pilote `automatismes` du budget, décision fraîche
/// d'un automatisme actif : cf. [`super::decision::choisir_budget`]).
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetApplied {
    /// Unité à délester (appliquée si elle est en marche, en automatique, et stabilisé).
    pub delester: Option<String>,
    /// Unité à démarrer (appliquée si elle attend un démarrage, en automatique, et si les
    /// garde-fous le permettent).
    pub demarrer: Option<String>,
    pub raison: String,
    pub automatisme: Option<String>,
}

/// Pilotage du budget au tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum PilotageBudget {
    /// Pilote `energy-manager` : son propre choix.
    #[default]
    EnergyManager,
    /// Décision applicable : remplace le choix d'energy-manager.
    Decision(BudgetApplied),
    /// Pilote `automatismes` sans décision applicable : retour au choix d'energy-manager.
    Retour(String),
}

/// Unité vue par le budget, avant les commandes du tick.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BudgetUnite {
    pub nom: String,
    pub priorite: u8,
    /// Mode automatique (une unité en observation ne reçoit rien et n'est jamais délestée).
    pub auto: bool,
    /// `marche` (en marche dans un créneau de marche), `attente` (à démarrer) ou `delestee`
    /// (arrêt minimal après délestage en cours).
    pub etat: &'static str,
}

/// Choix du budget : unité à délester, unité à démarrer, raison de l'attente d'un démarrage.
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct BudgetChoix {
    pub delester: Option<String>,
    pub demarrer: Option<String>,
    pub attente: Option<String>,
}

/// Budget dans le statut : entrées du choix (avant les commandes du tick), choix de la règle
/// d'energy-manager et choix appliqué.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BudgetStatus {
    /// `energy-manager` ou `automatismes` (`toshiba_ac.budget_pilote`).
    pub pilote: &'static str,
    /// Source du choix appliqué : `automatismes` (décision de home-rules) ou `energy-manager`.
    pub source: &'static str,
    /// Raison du retour au choix d'energy-manager (pilote `automatismes`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retour: Option<String>,
    /// Raison de la décision appliquée et automatisme qui l'a publiée.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    pub moyenne_w: Option<f64>,
    pub donnees_ok: bool,
    /// Secondes de stabilisation restantes avant les commandes du tick.
    pub stabilisation_s: i64,
    /// Unités en marche, à démarrer ou délestées, par priorité puis nom.
    pub unites: Vec<BudgetUnite>,
    /// Choix de la règle d'energy-manager (appliqué ou non).
    pub regle: BudgetChoix,
    /// Choix appliqué à ce tick.
    pub applique: BudgetChoix,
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
    pub budget: BudgetStatus,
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

    /// Unité hors marche réglée (arrêt, libre, manuel, suspendue, hors saison) : ni
    /// délestage en cours ni correction en attente.
    fn release(&mut self, node: &str) {
        let rt = self.units.entry(node.to_string()).or_default();
        rt.shed_at = None;
        rt.fix_tries.clear();
        rt.refused_logged.clear();
    }

    fn can_cmd(&self, node: &str, now: DateTime<Utc>) -> bool {
        self.units
            .get(node)
            .and_then(|r| r.last_cmd_at)
            .is_none_or(|t| (now - t).num_seconds() >= CMD_GAP_S)
    }

    /// Évalue toutes les règles, toutes les unités suivant leurs créneaux. `local` = heure
    /// locale (Europe/Paris sur le Pi5).
    #[cfg(test)]
    pub fn tick(
        &mut self,
        cfg: &RulesConfig,
        obs: &BTreeMap<String, UnitObs>,
        now: DateTime<Utc>,
        local: NaiveDateTime,
    ) -> (Vec<Cmd>, Status) {
        self.tick_pilote(cfg, obs, &BTreeMap::new(), now, local)
    }

    /// Comme [`Self::tick_complet`], budget au pilote `energy-manager`.
    #[cfg(test)]
    pub fn tick_pilote(
        &mut self,
        cfg: &RulesConfig,
        obs: &BTreeMap<String, UnitObs>,
        pilotage: &BTreeMap<String, Pilotage>,
        now: DateTime<Utc>,
        local: NaiveDateTime,
    ) -> (Vec<Cmd>, Status) {
        self.tick_complet(cfg, obs, pilotage, &PilotageBudget::EnergyManager, now, local)
    }

    /// Évalue toutes les règles. `pilotage` : unités au pilote `automatismes` (décision
    /// applicable ou retour aux règles) ; les autres suivent leurs créneaux. `budget` : choix
    /// de l'unité à délester et de l'unité à démarrer (décision de home-rules ou règle).
    pub fn tick_complet(
        &mut self,
        cfg: &RulesConfig,
        obs: &BTreeMap<String, UnitObs>,
        pilotage: &BTreeMap<String, Pilotage>,
        budget: &PilotageBudget,
        now: DateTime<Utc>,
        local: NaiveDateTime,
    ) -> (Vec<Cmd>, Status) {
        let (power_w, avg, data_ok) = self.power_stats(now);
        let season = cfg.in_winter(local.date());
        let settle_s = i64::from(cfg.settle_min) * 60;
        let settle_left_s = self.last_change.map_or(0, |t| (settle_s - (now - t).num_seconds()).max(0));
        let mut cmds: Vec<Cmd> = Vec::new();
        let mut status: BTreeMap<String, UnitStatus> = BTreeMap::new();
        // Unités en créneau de marche : en marche (candidates au délestage) / à démarrer,
        // avec `true` si l'unité est en automatique (seules celles-là reçoivent des
        // commandes ; les unités en observation sont simulées sans peser sur les autres).
        let mut running: Vec<(u8, String, bool)> = Vec::new();
        let mut to_start: Vec<(u8, String, bool)> = Vec::new();
        let mut delestees: Vec<(u8, String, bool)> = Vec::new();
        let mut settings: BTreeMap<String, RunSettings> = BTreeMap::new();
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
            let (ref_t, ref_src) = o.reference_temp(now);
            let mut st = UnitStatus {
                mode,
                action: None,
                until: None,
                suspended: None,
                shed: false,
                room_temp_c: ref_t,
                room_src: Some(ref_src.to_string()),
                text: String::new(),
                pilote: None,
                source: None,
                retour: None,
                decision: None,
            };
            // Pilote `automatismes` : décision de home-rules ou retour aux règles.
            let applied = match pilotage.get(node) {
                Some(Pilotage::Decision(a)) => Some(a),
                _ => None,
            };
            let pil_note = match pilotage.get(node) {
                Some(Pilotage::Decision(a)) => {
                    st.source = Some("automatismes".into());
                    st.decision = Some(match &a.automatisme {
                        Some(n) => format!("{} ({n})", a.raison),
                        None => a.raison.clone(),
                    });
                    " · décision de home-rules".to_string()
                }
                Some(Pilotage::Retour(why)) => {
                    st.source = Some("energy-manager".into());
                    st.retour = Some(why.clone());
                    format!(" · retour aux règles d'energy-manager ({why})")
                }
                None => String::new(),
            };
            if pilotage.contains_key(node) {
                st.pilote = Some("automatismes".into());
            }
            if mode == UnitMode::Manual {
                st.text = "Mode manuel : la règle ne fait rien".into();
                self.release(node);
                status.insert(node.clone(), st);
                continue;
            }
            if !season {
                st.text = "Hors période d'hiver : règle inactive".into();
                self.release(node);
                status.insert(node.clone(), st);
                continue;
            }
            let Some((slot, slot_start, next)) = current_slot(&rule.slots, local) else {
                st.text = "Aucun créneau".into();
                status.insert(node.clone(), st);
                continue;
            };
            let action = applied.map_or(slot.action, |a| a.action);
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
                    self.release(node);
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
                    self.release(node);
                    st.text = format!("Libre jusqu'à {}{pil_note}", next.format("%H:%M"));
                }
                SlotAction::Off => {
                    self.release(node);
                    if on {
                        st.text = "Arrêt imposé : arrêt envoyé".into();
                        if self.can_cmd(node, now) {
                            cmds.push(Cmd { node: node.clone(), payload: CMD_OFF.into() });
                            self.units.entry(node.clone()).or_default().last_cmd_at = Some(now);
                            let why = match applied {
                                Some(a) => format!("décision de home-rules : {}", a.raison),
                                None => format!("créneau arrêt jusqu'à {}", next.format("%H:%M")),
                            };
                            self.event(now, node, format!("Arrêt ({why}){tag}"));
                        }
                    } else {
                        st.text = format!("Arrêtée jusqu'à {}{pil_note}", next.format("%H:%M"));
                    }
                }
                SlotAction::Eco50 | SlotAction::On => {
                    let mut rs = match applied {
                        Some(a) => a.settings.clone(),
                        None => slot.run_settings().unwrap_or_default(),
                    };
                    let mut reg_note = String::new();
                    // Décision de home-rules : le préréglage (relance comprise) vient de
                    // l'automatisme ; energy-manager garde au moins REG_MIN_DWELL_S entre deux
                    // bascules de préréglage en marche (chaque bascule arrête le compresseur).
                    if applied.is_some() {
                        let rt = self.units.entry(node.clone()).or_default();
                        if let (Some(want), Some(prev), Some(at)) = (rs.preset.clone(), rt.preset_cible.clone(), rt.preset_cible_at) {
                            let left = REG_MIN_DWELL_S - (now - at).num_seconds();
                            if on && want != prev && left > 0 {
                                rs.preset = Some(prev);
                                reg_note = format!(
                                    " · préréglage {want} de la décision dans {} min (au moins {} min entre deux bascules)",
                                    (left + 59) / 60,
                                    REG_MIN_DWELL_S / 60
                                );
                            }
                        }
                    }
                    if let Some(reg) = slot.regulation().filter(|_| applied.is_none()) {
                        let (ref_t, ref_src) = o.reg_temp(now, &reg.sensor);
                        st.room_temp_c = ref_t;
                        st.room_src = Some(ref_src.clone());
                        let rt = self.units.entry(node.clone()).or_default();
                        let dwell_ok =
                            rt.reg_changed_at.is_none_or(|t| (now - t).num_seconds() >= REG_MIN_DWELL_S);
                        let want = match ref_t {
                            Some(t) if t < f32::from(reg.temp_low) => true,
                            Some(t) if t >= f32::from(reg.temp_high) => false,
                            _ => rt.reg_boost,
                        };
                        if want != rt.reg_boost && (dwell_ok || !on) {
                            rt.reg_boost = want;
                            rt.reg_changed_at = Some(now);
                            let temp = ref_t.map_or("?".into(), |t| format!("{t:.1}"));
                            let ev = if want {
                                format!("Régulation : {temp} °C < {} °C → {}", reg.temp_low, reg.preset_below)
                            } else {
                                format!("Régulation : {temp} °C ≥ {} °C → {}", reg.temp_high, rs.preset.clone().unwrap_or_default())
                            };
                            if on {
                                self.event(now, node, format!("{ev}{tag}"));
                            }
                        }
                        let rt = &self.units[node];
                        if rt.reg_boost {
                            rs.preset = Some(reg.preset_below.clone());
                        }
                        reg_note = format!(
                            " · régulation {}-{} °C, {} {}{}",
                            reg.temp_low,
                            reg.temp_high,
                            ref_src,
                            ref_t.map_or("indisponible".into(), |t| format!("{t:.1} °C")),
                            if rt.reg_boost { " (relance)" } else { "" }
                        );
                    }
                    {
                        let rt = self.units.entry(node.clone()).or_default();
                        if rs.preset != rt.preset_cible {
                            rt.preset_cible_at = rt.preset_cible.as_ref().map(|_| now);
                            rt.preset_cible = rs.preset.clone();
                        }
                    }
                    let label = rs.label();
                    if on {
                        self.units.entry(node.clone()).or_default().shed_at = None;
                        self.units.entry(node.clone()).or_default().prep_since = None;
                        running.push((rule.priority, node.clone(), auto));
                        let mut fix = rs.diff(&o);
                        if o.mode.as_deref().is_some_and(|m| m != rs.mode) {
                            fix.insert("mode".into(), json!(rs.mode));
                        }
                        // Réglage envoyé MAX_FIX_TRIES fois sans être relu : refusé par
                        // l'unité, renvoyé seulement toutes les FIX_RETRY_S (sinon la
                        // correction repart à chaque CMD_GAP_S, sans fin).
                        // Les unités en observation ne reçoivent rien : pas de compte.
                        let rt = self.units.entry(node.clone()).or_default();
                        if !auto {
                            rt.fix_tries.clear();
                        }
                        rt.fix_tries.retain(|k, t| fix.get(k) == Some(&t.want) && read_value(k, &o) == t.read);
                        let mut refused: Vec<(String, i64)> = Vec::new();
                        fix.retain(|k, v| {
                            let left = rt.fix_tries.get(k).and_then(|t| {
                                let left = FIX_RETRY_S - (now - t.last).num_seconds();
                                (t.sent >= MAX_FIX_TRIES && left > 0).then_some(left)
                            });
                            if let Some(left) = left {
                                refused.push((refused_text(k, v, &o), left));
                            }
                            left.is_none()
                        });
                        let refused_texts: Vec<String> = refused.iter().map(|(t, _)| t.clone()).collect();
                        let what = refused_texts.join(", ");
                        let mut new_refusal = false;
                        if !refused.is_empty() {
                            new_refusal = rt.refused_logged != refused_texts;
                            rt.refused_logged = refused_texts;
                        } else if !rt.fix_tries.values().any(|t| t.sent >= MAX_FIX_TRIES) {
                            // (pendant un nouvel essai, le refus reste signalé)
                            rt.refused_logged.clear();
                        }
                        if new_refusal {
                            self.event(
                                now,
                                node,
                                format!(
                                    "Non pris par l'unité après {MAX_FIX_TRIES} envois : {what} ; nouvel essai toutes les {} min",
                                    FIX_RETRY_S / 60
                                ),
                            );
                        }
                        if !fix.is_empty() {
                            st.text = format!("Correction : {label}");
                            if self.can_cmd(node, now) {
                                let rt = self.units.entry(node.clone()).or_default();
                                // Nouvel essai d'un réglage refusé seul : pas d'événement.
                                let retry_only = auto
                                    && fix.keys().all(|k| rt.fix_tries.get(k).is_some_and(|t| t.sent >= MAX_FIX_TRIES));
                                if auto {
                                    for (k, v) in &fix {
                                        let t = rt.fix_tries.entry(k.clone()).or_insert_with(|| FixTry {
                                            want: v.clone(),
                                            read: read_value(k, &o),
                                            sent: 0,
                                            last: now,
                                        });
                                        t.sent = t.sent.saturating_add(1);
                                        t.last = now;
                                    }
                                }
                                rt.last_cmd_at = Some(now);
                                cmds.push(Cmd { node: node.clone(), payload: serde_json::Value::Object(fix).to_string() });
                                if !retry_only {
                                    self.event(now, node, format!("Correction : {label}{tag}"));
                                }
                            }
                        } else {
                            st.text = format!("En marche {label} jusqu'à {}{reg_note}{pil_note}", next.format("%H:%M"));
                            // (« Correction : … » reste tel quel : home-rules le compare.)
                            if let Some(left) = refused.iter().map(|(_, l)| *l).min() {
                                st.text.push_str(&format!(
                                    " · non pris par l'unité : {what}, nouvel essai dans {} min",
                                    (left + 59) / 60
                                ));
                            }
                        }
                    } else {
                        let rt = self.units.entry(node.clone()).or_default();
                        rt.fix_tries.clear();
                        rt.refused_logged.clear();
                        let shed_left = self.units.get(node).and_then(|r| r.shed_at).map(|t| {
                            i64::from(cfg.shed_min_off_min) * 60 - (now - t).num_seconds()
                        });
                        if let Some(left) = shed_left.filter(|l| *l > 0) {
                            st.shed = true;
                            st.text = format!("Délestée (budget) : relance possible dans {} min", (left + 59) / 60);
                            delestees.push((rule.priority, node.clone(), auto));
                        } else {
                            st.shed = shed_left.is_some();
                            to_start.push((rule.priority, node.clone(), auto));
                            st.text = "Démarrage en attente".into();
                        }
                    }
                    settings.insert(node.clone(), rs);
                }
            }
            status.insert(node.clone(), st);
        }

        // ---- Budget : entrées du choix, avant les commandes de ce tick ----
        let settled = settle_left_s == 0;
        let over = data_ok && avg.is_some_and(|a| a > cfg.budget_w);
        running.sort();
        to_start.sort();
        delestees.sort();
        let mut unites_budget: Vec<BudgetUnite> = [("marche", &running), ("attente", &to_start), ("delestee", &delestees)]
            .into_iter()
            .flat_map(|(etat, l)| l.iter().map(move |(p, n, auto)| BudgetUnite { nom: n.clone(), priorite: *p, auto: *auto, etat }))
            .collect();
        unites_budget.sort_by(|a, b| (a.priorite, &a.nom).cmp(&(b.priorite, &b.nom)));
        // Attente d'un démarrage selon la règle (délestage en cours, stabilisation, mesure, seuil).
        let attente_regle = |delestage: bool| -> Option<String> {
            if delestage || !settled {
                Some(format!("attente stabilisation ({} min)", (settle_left_s + 59) / 60))
            } else if !data_ok {
                Some("mesure de consommation indisponible".to_string())
            } else if avg.is_some_and(|a| a >= cfg.start_below_w) {
                Some(format!("moyenne {:.0} W ≥ {:.0} W", avg.unwrap_or(0.0), cfg.start_below_w))
            } else {
                None
            }
        };
        // Choix de la règle. Victime : l'unité automatique en marche la moins prioritaire,
        // jamais la plus prioritaire de toutes celles en marche ; démarrage : une seule unité,
        // la plus prioritaire en attente.
        let victime = running
            .iter()
            .skip(1)
            .rev()
            .find(|(_, _, auto)| *auto)
            .map(|(_, n, _)| n.clone())
            .filter(|_| over && settled);
        let attente = attente_regle(victime.is_some());
        let regle = BudgetChoix {
            demarrer: if attente.is_none() {
                to_start.iter().find(|(_, _, auto)| *auto).map(|(_, n, _)| n.clone())
            } else {
                None
            },
            delester: victime,
            attente,
        };
        // Choix appliqué : décision de home-rules sous les garde-fous, sinon la règle.
        let auto_dans = |l: &[(u8, String, bool)], n: &str| l.iter().any(|(_, r, a)| r == n && *a);
        let applique = match budget {
            PilotageBudget::Decision(d) => {
                let delester = d.delester.clone().filter(|n| settled && auto_dans(&running, n));
                let garde = if delester.is_some() || !settled {
                    Some(format!("attente stabilisation ({} min)", (settle_left_s + 59) / 60))
                } else if !data_ok {
                    Some("mesure de consommation indisponible".to_string())
                } else if avg.is_some_and(|a| a >= cfg.budget_w) {
                    Some(format!("garde-fou : moyenne {:.0} W ≥ budget {:.0} W", avg.unwrap_or(0.0), cfg.budget_w))
                } else {
                    None
                };
                let demarrer = d.demarrer.clone().filter(|n| garde.is_none() && auto_dans(&to_start, n));
                let attente = if demarrer.is_some() { None } else { Some(garde.unwrap_or_else(|| d.raison.clone())) };
                BudgetChoix { delester, demarrer, attente }
            }
            _ => regle.clone(),
        };

        // ---- Délestage : prioritaire sur tout démarrage ----
        let mut changed = false;
        if let Some(victim) = applique.delester.clone() {
            let (texte, ev) = match budget {
                PilotageBudget::Decision(d) => (
                    format!("Délestée : décision de home-rules ({})", d.raison),
                    format!(
                        "Délestage (décision de home-rules : {}) : moyenne 15 min {:.0} W, budget {:.0} W",
                        d.raison,
                        avg.unwrap_or(0.0),
                        cfg.budget_w
                    ),
                ),
                _ => (
                    format!("Délestée : moyenne {:.0} W > {:.0} W", avg.unwrap_or(0.0), cfg.budget_w),
                    format!("Délestage : moyenne 15 min {:.0} W > budget {:.0} W", avg.unwrap_or(0.0), cfg.budget_w),
                ),
            };
            if let Some(st) = status.get_mut(&victim) {
                st.shed = true;
                st.text = texte;
            }
            cmds.push(Cmd { node: victim.clone(), payload: CMD_OFF.into() });
            let rt = self.units.entry(victim.clone()).or_default();
            rt.last_cmd_at = Some(now);
            rt.shed_at = Some(now);
            self.last_change = Some(now);
            changed = true;
            self.event(now, &victim, ev);
        }

        // ---- Démarrage échelonné : une seule unité ----
        // Unités en observation : ce qu'elles feraient selon la règle, sans bloquer les
        // automatiques.
        let gate_why = attente_regle(changed);
        for (_, node, _) in to_start.iter().filter(|(_, _, auto)| !*auto) {
            let label = settings.get(node).map(RunSettings::label).unwrap_or_default();
            let text = match &gate_why {
                Some(why) => format!("Observation : démarrage en attente ({why})"),
                None => format!("Observation : serait mise en marche ({label}) maintenant"),
            };
            if gate_why.is_none() {
                self.event(now, node, format!("Mise en marche {label} (observation)"));
            }
            if let Some(s) = status.get_mut(node) {
                s.text = text;
            }
        }
        let to_start: Vec<(u8, String, bool)> = to_start.into_iter().filter(|(_, _, auto)| *auto).collect();
        let cible = applique.demarrer.clone().or_else(|| to_start.first().map(|(_, n, _)| n.clone()));
        if let Some(node) = cible {
            let o = obs.get(&node).cloned().unwrap_or_default();
            let rs = settings.get(&node).cloned().unwrap_or_default();
            let label = rs.label();
            let prep = rs.diff(&o);
            let demarrer = applique.demarrer.is_some();
            let can = self.can_cmd(&node, now);
            let st = status.get_mut(&node).unwrap();
            if !demarrer {
                st.text = format!("Démarrage en attente : {}", applique.attente.clone().unwrap_or_default());
            } else if can {
                let prep_since = self.units.get(&node).and_then(|r| r.prep_since);
                let prep_timed_out = prep_since.is_some_and(|t| (now - t).num_seconds() >= PREP_TIMEOUT_S);
                let par = match budget {
                    PilotageBudget::Decision(_) => " (décision de home-rules)",
                    _ => "",
                };
                if prep.is_empty() || prep_timed_out {
                    cmds.push(Cmd { node: node.clone(), payload: rs.start_cmd() });
                    let rt = self.units.entry(node.clone()).or_default();
                    rt.last_cmd_at = Some(now);
                    rt.prep_since = None;
                    rt.shed_at = None;
                    self.last_change = Some(now);
                    st.text = format!("Mise en marche envoyée ({label})");
                    self.event(now, &node, format!("Mise en marche {label}{par}"));
                } else {
                    cmds.push(Cmd { node: node.clone(), payload: serde_json::Value::Object(prep).to_string() });
                    let rt = self.units.entry(node.clone()).or_default();
                    rt.last_cmd_at = Some(now);
                    rt.prep_since.get_or_insert(now);
                    st.text = format!("Préparation des réglages avant mise en marche ({label})");
                    self.event(now, &node, format!("Préparation avant mise en marche ({label}){par}"));
                }
            } else {
                st.text = "Mise en marche en cours".into();
            }
            for (_, other, _) in to_start.iter().filter(|(_, n, _)| *n != node) {
                if let Some(s) = status.get_mut(other) {
                    s.text = match budget {
                        PilotageBudget::Decision(d) => format!("Démarrage en attente : décision de home-rules ({})", d.raison),
                        _ => "Démarrage en attente : une unité plus prioritaire démarre d'abord".into(),
                    };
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
            budget: BudgetStatus {
                pilote: if *budget == PilotageBudget::EnergyManager { "energy-manager" } else { "automatismes" },
                source: if matches!(budget, PilotageBudget::Decision(_)) { "automatismes" } else { "energy-manager" },
                retour: match budget {
                    PilotageBudget::Retour(why) => Some(why.clone()),
                    _ => None,
                },
                decision: match budget {
                    PilotageBudget::Decision(d) => Some(match &d.automatisme {
                        Some(n) => format!("{} ({n})", d.raison),
                        None => d.raison.clone(),
                    }),
                    _ => None,
                },
                moyenne_w: avg.map(|a| (a * 10.0).round() / 10.0),
                donnees_ok: data_ok,
                stabilisation_s: settle_left_s,
                unites: unites_budget,
                regle,
                applique,
            },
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

    const CMD_PREP: &str = r#"{"power_level":50,"preset":"eco"}"#;
    const CMD_START: &str = r#"{"mode":"heat","power":true,"power_level":50,"preset":"eco"}"#;

    fn local(d: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M").unwrap()
    }
    fn utc(d: &str) -> DateTime<Utc> {
        Utc.from_utc_datetime(&local(d))
    }
    fn unit(power: bool, preset: &str, lvl: u8, at: DateTime<Utc>) -> UnitObs {
        UnitObs {
            online: true,
            power: Some(power),
            preset: Some(preset.into()),
            pwr_level: Some(lvl),
            mode: Some("heat".into()),
            updated: Some(at),
            ..Default::default()
        }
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
        assert_eq!(a.action, SlotAction::Off, "08:00 = créneau 23:00 de la veille");
        assert_eq!(start, local("2026-12-11 23:00"));
        assert_eq!(next, local("2026-12-12 09:00"));
        assert_eq!(current_slot(&r.slots, local("2026-12-12 12:00")).unwrap().0.action, SlotAction::Off);
        let (a, _, next) = current_slot(&r.slots, local("2026-12-12 17:00")).unwrap();
        assert_eq!(a.action, SlotAction::Eco50);
        assert_eq!(next, local("2026-12-12 23:00"));
        let (a, _, next) = current_slot(&r.slots, local("2026-12-12 23:30")).unwrap();
        assert_eq!(a.action, SlotAction::Off);
        assert_eq!(next, local("2026-12-13 09:00"));
        let k = &RulesConfig::default().units["Shorai-33"];
        assert_eq!(current_slot(&k.slots, local("2026-12-12 19:00")).unwrap().0.action, SlotAction::Off);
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

    fn comfort_slot() -> Slot {
        Slot {
            mode: Some("heat".into()),
            preset: Some("standard".into()),
            power_level: Some(75),
            target_temp: Some(20),
            ..Slot::new("17:00", SlotAction::On)
        }
    }

    #[test]
    fn on_slot_applies_its_own_settings() {
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().slots[1] = comfort_slot();
        c.validate().unwrap();
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 17:00");
        feed(&mut e, t0, 13.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "eco", 50, t0))]);
        let (cmds, st) = e.tick(&c, &obs, t0, local("2026-12-12 17:00"));
        assert_eq!(cmds[0].payload, r#"{"power_level":75,"preset":"standard","target_temp":20}"#);
        assert!(st.units["Shorai-32"].text.contains("standard 75 % 20 °C"));
        // Réglages relus → mise en marche complète.
        let t1 = t0 + Duration::seconds(60);
        feed(&mut e, t1, 13.0);
        let mut o = unit(false, "standard", 75, t1);
        o.target_temp = Some(20);
        let (cmds, _) = e.tick(&c, &BTreeMap::from([("Shorai-32".to_string(), o.clone())]), t1, local("2026-12-12 17:01"));
        assert_eq!(cmds[0].payload, r#"{"mode":"heat","power":true,"power_level":75,"preset":"standard","target_temp":20}"#);
        // En marche, consigne changée à la main → corrigée ; ventilation non imposée : libre.
        let t2 = t1 + Duration::minutes(20);
        feed(&mut e, t2, 600.0);
        o.power = Some(true);
        o.target_temp = Some(23);
        o.fan = Some("high".into());
        o.updated = Some(t2);
        let (cmds, _) = e.tick(&c, &BTreeMap::from([("Shorai-32".to_string(), o)]), t2, local("2026-12-12 17:21"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: r#"{"target_temp":20}"#.into() }]);
    }

    fn decision(action: SlotAction, preset: Option<&str>, temp: Option<u8>) -> Pilotage {
        Pilotage::Decision(Applied {
            action,
            settings: RunSettings {
                mode: "heat".into(),
                preset: preset.map(str::to_string),
                power_level: preset.map(|_| 50),
                target_temp: temp,
                fan: None,
            },
            raison: "préchauffage du plan".into(),
            automatisme: Some("shorai-32-programme".into()),
        })
    }

    #[test]
    fn decision_replaces_the_slot_and_keeps_the_guards() {
        let c = active(RulesConfig::default());
        let t0 = utc("2026-12-24 12:00");
        let midi = local("2026-12-24 12:00");
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "eco", 50, t0))]);
        let marche = BTreeMap::from([("Shorai-32".to_string(), decision(SlotAction::On, Some("eco"), Some(22)))]);
        // Créneau arrêt (09:00-17:00), décision de marche : préparation puis mise en marche.
        let mut e = Engine::default();
        feed(&mut e, t0, 13.0);
        let (cmds, st) = e.tick_pilote(&c, &obs, &marche, t0, midi);
        // (préréglage et puissance déjà relus : seule la consigne de la décision est préparée)
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: r#"{"target_temp":22}"#.into() }]);
        let u = &st.units["Shorai-32"];
        assert_eq!(u.text, "Préparation des réglages avant mise en marche (chauffage ECO 50 % 22 °C)");
        assert_eq!(u.action, Some(SlotAction::On));
        assert_eq!((u.pilote.as_deref(), u.source.as_deref()), (Some("automatismes"), Some("automatismes")));
        assert_eq!(u.decision.as_deref(), Some("préchauffage du plan (shorai-32-programme)"));
        assert_eq!(u.retour, None);
        let json = serde_json::to_value(&st.units["Shorai-31"]).unwrap();
        assert!(json.get("pilote").is_none() && json.get("source").is_none(), "unité aux règles : statut inchangé");
        // Sans pilote automatismes : le créneau (unité arrêtée, rien à envoyer).
        let mut e = Engine::default();
        feed(&mut e, t0, 13.0);
        let (cmds, st) = e.tick(&c, &obs, t0, midi);
        assert!(cmds.is_empty());
        assert_eq!(st.units["Shorai-32"].text, "Arrêtée jusqu'à 17:00");
        // Retour aux règles : le créneau, et la raison dans le statut.
        let retour = BTreeMap::from([("Shorai-32".to_string(), Pilotage::Retour("décision périmée (200 s > 180 s)".into()))]);
        let mut e = Engine::default();
        feed(&mut e, t0, 13.0);
        let (cmds, st) = e.tick_pilote(&c, &obs, &retour, t0, midi);
        assert!(cmds.is_empty());
        let u = &st.units["Shorai-32"];
        assert_eq!(u.text, "Arrêtée jusqu'à 17:00 · retour aux règles d'energy-manager (décision périmée (200 s > 180 s))");
        assert_eq!((u.source.as_deref(), u.retour.as_deref()), (Some("energy-manager"), Some("décision périmée (200 s > 180 s)")));
        // Garde-fous gardés : mode manuel, suspension, hors saison, unité hors ligne.
        let mut manuel = c.clone();
        manuel.units.get_mut("Shorai-32").unwrap().mode = Some(UnitMode::Manual);
        let mut suspendue = c.clone();
        suspendue.units.get_mut("Shorai-32").unwrap().suspended =
            Some(Suspension { kind: SuspendKind::Manual, since: "2026-12-24T11:00:00".into() });
        for cfg in [&manuel, &suspendue] {
            let mut e = Engine::default();
            feed(&mut e, t0, 13.0);
            assert!(e.tick_pilote(cfg, &obs, &marche, t0, midi).0.is_empty());
        }
        let mut e = Engine::default();
        let juillet = utc("2026-07-01 12:00");
        feed(&mut e, juillet, 13.0);
        let ete = BTreeMap::from([("Shorai-32".to_string(), unit(false, "eco", 50, juillet))]);
        assert!(e.tick_pilote(&c, &ete, &marche, juillet, local("2026-07-01 12:00")).0.is_empty());
        let mut e = Engine::default();
        feed(&mut e, t0, 13.0);
        let muette = BTreeMap::from([("Shorai-32".to_string(), unit(false, "eco", 50, t0 - Duration::minutes(10)))]);
        assert!(e.tick_pilote(&c, &muette, &marche, t0, midi).0.is_empty());
        // Décision d'arrêt, unité en marche dans un créneau de marche : arrêt envoyé.
        let soir = utc("2026-12-24 18:00");
        let mut e = Engine::default();
        feed(&mut e, soir, 300.0);
        let en_marche = BTreeMap::from([("Shorai-32".to_string(), unit(true, "eco", 50, soir))]);
        let arret = BTreeMap::from([("Shorai-32".to_string(), decision(SlotAction::Off, None, None))]);
        let (cmds, st) = e.tick_pilote(&c, &en_marche, &arret, soir, local("2026-12-24 18:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: CMD_OFF.into() }]);
        assert!(st.events.iter().any(|e| e.text == "Arrêt (décision de home-rules : préchauffage du plan)"));
        // Budget : délestage de l'unité la moins prioritaire, décision ou non.
        let mut e = Engine::default();
        feed(&mut e, soir, 1200.0);
        let deux = BTreeMap::from([
            ("Shorai-32".to_string(), unit(true, "eco", 50, soir)),
            ("Shorai-31".to_string(), unit(true, "eco", 50, soir)),
        ]);
        let p31 = BTreeMap::from([("Shorai-31".to_string(), decision(SlotAction::On, Some("eco"), None))]);
        let (cmds, st) = e.tick_pilote(&c, &deux, &p31, soir, local("2026-12-24 18:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-31".into(), payload: CMD_OFF.into() }]);
        assert!(st.units["Shorai-31"].shed);
    }

    #[test]
    fn decision_preset_switch_keeps_the_dwell() {
        let c = active(RulesConfig::default());
        let mut e = Engine::default();
        let at = |m: i64| utc("2026-12-24 18:00") + Duration::minutes(m);
        let loc = |m: i64| local("2026-12-24 18:00") + Duration::minutes(m);
        let obs = |m: i64, preset: &str| BTreeMap::from([("Shorai-32".to_string(), unit(true, preset, 50, at(m)))]);
        let p = |preset: &str| BTreeMap::from([("Shorai-32".to_string(), decision(SlotAction::On, Some(preset), None))]);
        feed(&mut e, at(0), 300.0);
        assert!(e.tick_pilote(&c, &obs(0, "eco"), &p("eco"), at(0), loc(0)).0.is_empty());
        // Relance décidée par home-rules : envoyée.
        feed(&mut e, at(5), 300.0);
        let (cmds, _) = e.tick_pilote(&c, &obs(5, "eco"), &p("standard"), at(5), loc(5));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: r#"{"preset":"standard"}"#.into() }]);
        // Retour ECO 5 min après : retenu jusqu'à 20 min après la bascule précédente.
        feed(&mut e, at(10), 1200.0);
        let (cmds, st) = e.tick_pilote(&c, &obs(10, "standard"), &p("eco"), at(10), loc(10));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-32"].text.contains("préréglage eco de la décision dans 15 min"), "{}", st.units["Shorai-32"].text);
        assert!(st.units["Shorai-32"].text.ends_with(" · décision de home-rules"));
        feed(&mut e, at(25), 1200.0);
        let (cmds, _) = e.tick_pilote(&c, &obs(25, "standard"), &p("eco"), at(25), loc(25));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: r#"{"preset":"eco"}"#.into() }]);
    }

    #[test]
    fn refused_setting_is_not_resent_every_minute() {
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().slots[1] = comfort_slot();
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 17:20");
        let mut o = unit(true, "standard", 75, t0);
        o.target_temp = Some(23);
        let run = |e: &mut Engine, o: &mut UnitObs, s: i64| {
            let t = t0 + Duration::seconds(s);
            feed(e, t, 600.0);
            o.updated = Some(t);
            e.tick(&c, &BTreeMap::from([("Shorai-32".to_string(), o.clone())]), t, t.naive_utc())
        };
        let consigne = vec![Cmd { node: "Shorai-32".into(), payload: r#"{"target_temp":20}"#.into() }];
        // Trois envois espacés de CMD_GAP_S, consigne jamais relue.
        for s in [0, 60, 120] {
            assert_eq!(run(&mut e, &mut o, s).0, consigne, "envoi à {s} s");
        }
        let (cmds, st) = run(&mut e, &mut o, 180);
        assert!(cmds.is_empty(), "plus de renvoi chaque minute");
        let text = &st.units["Shorai-32"].text;
        assert!(text.starts_with("En marche chauffage standard 75 % 20 °C jusqu'à"), "{text}");
        assert!(text.ends_with("non pris par l'unité : consigne 20 °C (relue 23 °C), nouvel essai dans 29 min"), "{text}");
        let refus = |st: &Status| st.events.iter().filter(|ev| ev.text.starts_with("Non pris par l'unité")).count();
        assert_eq!(refus(&st), 1);
        assert_eq!(st.events[0].text, "Non pris par l'unité après 3 envois : consigne 20 °C (relue 23 °C) ; nouvel essai toutes les 30 min");
        // Les autres réglages restent corrigés, sans la consigne refusée.
        o.preset = Some("eco".into());
        let (cmds, st) = run(&mut e, &mut o, 240);
        assert_eq!(cmds[0].payload, r#"{"preset":"standard"}"#);
        assert_eq!(st.units["Shorai-32"].text, "Correction : chauffage standard 75 % 20 °C");
        o.preset = Some("standard".into());
        let mut n_events = 0;
        for s in (300..1920).step_by(60) {
            let (cmds, st) = run(&mut e, &mut o, s);
            assert!(cmds.is_empty(), "rien à {s} s");
            n_events = st.events.len();
        }
        // Nouvel essai 30 min après le dernier envoi, sans nouvel événement.
        let (cmds, st) = run(&mut e, &mut o, 1920);
        assert_eq!(cmds, consigne);
        assert_eq!(st.events.len(), n_events);
        let (cmds, st) = run(&mut e, &mut o, 1980);
        assert!(cmds.is_empty());
        assert_eq!(st.events.len(), n_events);
        assert!(st.units["Shorai-32"].text.ends_with("nouvel essai dans 29 min"), "{}", st.units["Shorai-32"].text);
        // Consigne changée sur l'unité : l'unité accepte à nouveau → trois nouveaux essais.
        o.target_temp = Some(22);
        assert_eq!(run(&mut e, &mut o, 2040).0, consigne);
        assert_eq!(run(&mut e, &mut o, 2100).0, consigne);
        // Consigne enfin relue : plus rien à corriger, plus de mention.
        o.target_temp = Some(20);
        let (cmds, st) = run(&mut e, &mut o, 2160);
        assert!(cmds.is_empty());
        assert!(!st.units["Shorai-32"].text.contains("non pris"), "{}", st.units["Shorai-32"].text);

        // En observation, rien n'est envoyé ni compté : la correction reste affichée.
        let mut c = c.clone();
        c.units.get_mut("Shorai-32").unwrap().mode = Some(UnitMode::Observe);
        let mut e = Engine::default();
        let mut o = unit(true, "standard", 75, t0);
        o.target_temp = Some(23);
        for s in (0..600).step_by(60) {
            let t = t0 + Duration::seconds(s);
            feed(&mut e, t, 600.0);
            o.updated = Some(t);
            let (cmds, st) =
                e.tick(&c, &BTreeMap::from([("Shorai-32".to_string(), o.clone())]), t, t.naive_utc());
            assert!(cmds.is_empty());
            assert_eq!(st.units["Shorai-32"].text, "Correction : chauffage standard 75 % 20 °C");
        }
    }

    #[test]
    fn on_slot_without_settings_only_powers_on() {
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().slots[1] = Slot::new("17:00", SlotAction::On);
        let mut e = Engine::default();
        let t0 = utc("2026-12-12 17:00");
        feed(&mut e, t0, 13.0);
        let obs = BTreeMap::from([("Shorai-32".to_string(), unit(false, "standard", 100, t0))]);
        let (cmds, _) = e.tick(&c, &obs, t0, local("2026-12-12 17:00"));
        assert_eq!(cmds[0].payload, r#"{"mode":"heat","power":true}"#);
    }

    #[test]
    fn slot_settings_are_validated_and_roundtrip() {
        let mut c = RulesConfig::default();
        c.units.get_mut("Shorai-31").unwrap().slots[1] = comfort_slot();
        let back: RulesConfig = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        let bad = |f: fn(&mut Slot)| {
            let mut c = RulesConfig::default();
            let mut s = comfort_slot();
            f(&mut s);
            c.units.get_mut("Shorai-31").unwrap().slots[1] = s;
            c.validate().is_err()
        };
        assert!(bad(|s| s.power_level = Some(60)));
        assert!(bad(|s| s.preset = Some("turbo".into())));
        assert!(bad(|s| s.target_temp = Some(35)));
        assert!(bad(|s| s.mode = Some("off".into())));
        assert!(bad(|s| s.fan = Some("max".into())));
        assert!(bad(|s| s.action = SlotAction::Off), "réglages sur un créneau d'arrêt");
        // Ancienne forme eco50 : toujours acceptée, même comportement.
        let s: Slot = serde_json::from_str(r#"{"at":"17:00","action":"eco50"}"#).unwrap();
        assert_eq!(s.run_settings().unwrap().label(), "chauffage ECO 50 %");
    }

    #[test]
    fn regulation_switches_preset_on_room_temperature_with_dwell() {
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().slots[1] = Slot {
            mode: Some("heat".into()),
            preset: Some("eco".into()),
            power_level: Some(50),
            preset_below: Some("standard".into()),
            temp_low: Some(15),
            temp_high: Some(16),
            ..Slot::new("17:00", SlotAction::On)
        };
        c.validate().unwrap();
        let mut e = Engine::default();
        let at = |t: DateTime<Utc>, preset: &str, room: i8| {
            let mut o = unit(true, preset, 50, t);
            o.room_temp = Some(room);
            BTreeMap::from([("Shorai-32".to_string(), o)])
        };
        let t0 = utc("2026-12-12 20:00");
        feed(&mut e, t0, 320.0);
        // 13 °C < 15 → relance standard.
        let (cmds, st) = e.tick(&c, &at(t0, "eco", 13), t0, local("2026-12-12 20:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: r#"{"preset":"standard"}"#.into() }]);
        assert!(st.events.iter().any(|e| e.text.contains("→ standard")));
        // 16 °C atteint après 10 min : bascule retenue (20 min mini).
        let t1 = t0 + Duration::minutes(10);
        feed(&mut e, t1, 1270.0);
        let (cmds, st) = e.tick(&c, &at(t1, "standard", 16), t1, local("2026-12-12 20:10"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-32"].text.contains("(relance)"));
        // 20 min : retour ECO.
        let t2 = t0 + Duration::minutes(20);
        feed(&mut e, t2, 1270.0);
        let (cmds, _) = e.tick(&c, &at(t2, "standard", 16), t2, local("2026-12-12 20:20"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: r#"{"preset":"eco"}"#.into() }]);
        // 15 °C (entre les seuils) : reste en ECO.
        let t3 = t2 + Duration::minutes(30);
        feed(&mut e, t3, 320.0);
        let (cmds, _) = e.tick(&c, &at(t3, "eco", 15), t3, local("2026-12-12 20:50"));
        assert!(cmds.is_empty());
        // Régulation incomplète ou seuils inversés : refusés.
        let mut bad = c.clone();
        bad.units.get_mut("Shorai-32").unwrap().slots[1].temp_high = None;
        assert!(bad.validate().is_err());
        let mut bad = c.clone();
        bad.units.get_mut("Shorai-32").unwrap().slots[1].temp_high = Some(14);
        assert!(bad.validate().is_err());
    }

    #[test]
    fn regulation_prefers_room_sensor_and_holds_when_stale() {
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().slots[1] = Slot {
            preset: Some("eco".into()),
            preset_below: Some("standard".into()),
            temp_low: Some(15),
            temp_high: Some(16),
            ..Slot::new("17:00", SlotAction::On)
        };
        let t0 = utc("2026-12-12 20:00");
        let mut e = Engine::default();
        feed(&mut e, t0, 320.0);
        // Unité : 12 °C (faussé) ; pièce : 15,2 °C → pas de relance.
        let mut o = unit(true, "eco", 50, t0);
        o.room_temp = Some(12);
        o.room_ext = Some(15.2);
        o.room_ext_at = Some(t0);
        let (cmds, st) = e.tick(&c, &BTreeMap::from([("Shorai-32".to_string(), o.clone())]), t0, local("2026-12-12 20:00"));
        assert!(cmds.is_empty());
        assert_eq!(st.units["Shorai-32"].room_src.as_deref(), Some("capteur pièce"));
        assert!(st.units["Shorai-32"].text.contains("15.2 °C"));
        // Pièce à 14,9 °C → relance.
        o.room_ext = Some(14.9);
        let (cmds, _) = e.tick(&c, &BTreeMap::from([("Shorai-32".to_string(), o.clone())]), t0, local("2026-12-12 20:00"));
        assert_eq!(cmds[0].payload, r#"{"preset":"standard"}"#);
        // Capteur muet depuis 30 min : état gardé, jamais de repli sur l'unité.
        let t1 = t0 + Duration::minutes(30);
        feed(&mut e, t1, 1270.0);
        o.preset = Some("standard".into());
        o.room_temp = Some(18);
        o.updated = Some(t1);
        let (cmds, st) = e.tick(&c, &BTreeMap::from([("Shorai-32".to_string(), o)]), t1, local("2026-12-12 20:30"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-32"].text.contains("indisponible"));
    }

    #[test]
    fn regulation_on_warmest_sensor() {
        let mut c = active(RulesConfig::default());
        c.units.get_mut("Shorai-32").unwrap().slots[1] = Slot {
            preset: Some("eco".into()),
            preset_below: Some("standard".into()),
            temp_low: Some(16),
            temp_high: Some(17),
            reg_sensor: Some("max".into()),
            ..Slot::new("17:00", SlotAction::On)
        };
        c.validate().unwrap();
        let obs = |t: DateTime<Utc>, preset: &str, unit_t: i8, room: f32| {
            let mut o = unit(true, preset, 50, t);
            o.room_temp = Some(unit_t);
            o.room_ext = Some(room);
            o.room_ext_at = Some(t);
            BTreeMap::from([("Shorai-32".to_string(), o)])
        };
        let mut e = Engine::default();
        let t0 = utc("2026-12-13 20:00");
        feed(&mut e, t0, 300.0);
        // Les deux sous 16 °C → relance.
        let (cmds, st) = e.tick(&c, &obs(t0, "eco", 12, 15.5), t0, local("2026-12-13 20:00"));
        assert_eq!(cmds[0].payload, r#"{"preset":"standard"}"#);
        assert_eq!(st.units["Shorai-32"].room_temp_c, Some(15.5));
        // 20 min plus tard : pièce 16,4 mais unité 17 → le plus chaud atteint 17 → ECO.
        let t1 = t0 + Duration::minutes(20);
        feed(&mut e, t1, 1400.0);
        let (cmds, st) = e.tick(&c, &obs(t1, "standard", 17, 16.4), t1, local("2026-12-13 20:20"));
        assert_eq!(cmds[0].payload, r#"{"preset":"eco"}"#);
        assert_eq!(st.units["Shorai-32"].room_temp_c, Some(17.0));
        let src = st.units["Shorai-32"].room_src.clone().unwrap_or_default();
        assert!(src.contains("pièce 16.4 / unité 17"), "{src}");
        // Pièce 17,2 alors que l'unité lit 12 en ECO : pas de relance.
        let t2 = t1 + Duration::minutes(30);
        feed(&mut e, t2, 300.0);
        let (cmds, _) = e.tick(&c, &obs(t2, "eco", 12, 17.2), t2, local("2026-12-13 20:50"));
        assert!(cmds.is_empty());
        // Capteur de pièce muet : régulation suspendue, l'unité seule ne relance pas.
        let t3 = t2 + Duration::minutes(30);
        feed(&mut e, t3, 300.0);
        let mut o = obs(t3, "eco", 12, 15.0);
        o.get_mut("Shorai-32").unwrap().room_ext_at = Some(t2);
        let (cmds, st) = e.tick(&c, &o, t3, local("2026-12-13 21:20"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-32"].text.contains("indisponible"));
        // Capteur inconnu : refusé.
        let mut bad = c.clone();
        bad.units.get_mut("Shorai-32").unwrap().slots[1].reg_sensor = Some("moyenne".into());
        assert!(bad.validate().is_err());
    }

    fn budget(delester: Option<&str>, demarrer: Option<&str>) -> PilotageBudget {
        PilotageBudget::Decision(BudgetApplied {
            delester: delester.map(String::from),
            demarrer: demarrer.map(String::from),
            raison: "décision d'essai".into(),
            automatisme: Some("toshiba-budget-programme".into()),
        })
    }

    #[test]
    fn budget_status_gives_inputs_before_the_commands_and_the_rule_choice() {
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
        let b = &st.budget;
        assert_eq!((b.pilote, b.source, b.retour.as_deref(), b.decision.as_deref()), ("energy-manager", "energy-manager", None, None));
        assert_eq!(b.stabilisation_s, 0, "entrées d'avant les commandes du tick");
        assert_eq!(st.settle_left_s, 900, "statut d'après les commandes");
        assert_eq!((b.moyenne_w, b.donnees_ok), (Some(1200.0), true));
        let vus: Vec<(&str, u8, bool, &str)> = b.unites.iter().map(|u| (u.nom.as_str(), u.priorite, u.auto, u.etat)).collect();
        assert_eq!(vus, vec![("Shorai-32", 1, true, "marche"), ("Shorai-31", 2, true, "marche")]);
        assert_eq!(b.regle.delester.as_deref(), Some("Shorai-31"));
        assert_eq!(b.regle.demarrer, None);
        assert!(b.regle.attente.as_deref().unwrap().contains("stabilisation"));
        assert_eq!(b.applique, b.regle);
        let json = serde_json::to_value(&st).unwrap();
        assert_eq!(json["budget"]["unites"][0]["etat"], "marche");
        assert!(json["budget"].get("retour").is_none());

        // 20 min plus tard : la 31 est en arrêt minimal, la 32 tourne, sous le budget.
        let t1 = t0 + Duration::minutes(20);
        feed(&mut e, t1, 500.0);
        let obs1 = BTreeMap::from([
            ("Shorai-31".to_string(), unit(false, "eco", 50, t1)),
            ("Shorai-32".to_string(), unit(true, "eco", 50, t1)),
        ]);
        let (_, st) = e.tick(&c, &obs1, t1, local("2026-12-12 20:20"));
        let etats: Vec<(&str, &str)> = st.budget.unites.iter().map(|u| (u.nom.as_str(), u.etat)).collect();
        assert_eq!(etats, vec![("Shorai-32", "marche"), ("Shorai-31", "delestee")]);
        assert_eq!((st.budget.regle.delester.clone(), st.budget.regle.demarrer.clone()), (None, None));
    }

    #[test]
    fn budget_decision_names_the_units_and_the_guards_stay() {
        let c = active(RulesConfig::default());
        let t0 = utc("2026-12-12 20:00");
        let both = BTreeMap::from([
            ("Shorai-31".to_string(), unit(true, "eco", 50, t0)),
            ("Shorai-32".to_string(), unit(true, "eco", 50, t0)),
        ]);
        // La décision peut délester une autre unité que la règle (ici la plus prioritaire).
        let mut e = Engine::default();
        feed(&mut e, t0, 1200.0);
        let (cmds, st) = e.tick_complet(&c, &both, &BTreeMap::new(), &budget(Some("Shorai-32"), None), t0, local("2026-12-12 20:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-32".into(), payload: CMD_OFF.into() }]);
        assert!(st.units["Shorai-32"].shed);
        assert!(st.units["Shorai-32"].text.contains("décision de home-rules"));
        assert!(st.events[0].text.contains("décision de home-rules"));
        assert_eq!((st.budget.pilote, st.budget.source), ("automatismes", "automatismes"));
        assert_eq!(st.budget.decision.as_deref(), Some("décision d'essai (toshiba-budget-programme)"));
        assert_eq!(st.budget.regle.delester.as_deref(), Some("Shorai-31"), "choix de la règle publié à côté");
        assert_eq!(st.budget.applique.delester.as_deref(), Some("Shorai-32"));
        // Garde-fou : stabilisation après un changement, aucun autre délestage.
        let t1 = t0 + Duration::minutes(5);
        feed(&mut e, t1, 1200.0);
        let mut obs1 = both.clone();
        obs1.insert("Shorai-32".into(), unit(false, "eco", 50, t1));
        obs1.insert("Shorai-31".into(), unit(true, "eco", 50, t1));
        let (cmds, _) = e.tick_complet(&c, &obs1, &BTreeMap::new(), &budget(Some("Shorai-31"), None), t1, local("2026-12-12 20:05"));
        assert!(cmds.is_empty(), "stabilisation gardée");
        // Une unité qui n'est pas en marche n'est jamais délestée.
        let mut e = Engine::default();
        feed(&mut e, t0, 1200.0);
        let (cmds, _) = e.tick_complet(&c, &both, &BTreeMap::new(), &budget(Some("Shorai-33"), None), t0, local("2026-12-12 20:00"));
        assert!(cmds.is_empty());

        // Démarrage : l'unité nommée, même moins prioritaire.
        let s0 = utc("2026-12-12 17:00");
        let off = BTreeMap::from([
            ("Shorai-31".to_string(), unit(false, "eco", 50, s0)),
            ("Shorai-32".to_string(), unit(false, "eco", 50, s0)),
        ]);
        let mut e = Engine::default();
        feed(&mut e, s0, 13.0);
        let (cmds, st) = e.tick_complet(&c, &off, &BTreeMap::new(), &budget(None, Some("Shorai-31")), s0, local("2026-12-12 17:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-31".into(), payload: CMD_START.into() }]);
        assert!(st.units["Shorai-32"].text.contains("décision de home-rules"));
        assert_eq!(st.budget.regle.demarrer.as_deref(), Some("Shorai-32"));
        // Aucune unité à démarrer selon la décision : rien, même si la règle démarrerait.
        let mut e = Engine::default();
        feed(&mut e, s0, 13.0);
        let (cmds, st) = e.tick_complet(&c, &off, &BTreeMap::new(), &budget(None, None), s0, local("2026-12-12 17:00"));
        assert!(cmds.is_empty());
        assert_eq!(st.units["Shorai-32"].text, "Démarrage en attente : décision d'essai");
        // Garde-fou : jamais de démarrage au-dessus du budget.
        let mut e = Engine::default();
        feed(&mut e, s0, 950.0);
        let (cmds, st) = e.tick_complet(&c, &off, &BTreeMap::new(), &budget(None, Some("Shorai-32")), s0, local("2026-12-12 17:00"));
        assert!(cmds.is_empty());
        assert!(st.units["Shorai-32"].text.contains("garde-fou : moyenne 950 W ≥ budget 900 W"));
        // Garde-fou : mesure indisponible.
        let mut e = Engine::default();
        let (cmds, _) = e.tick_complet(&c, &off, &BTreeMap::new(), &budget(None, Some("Shorai-32")), s0, local("2026-12-12 17:00"));
        assert!(cmds.is_empty());
        // Préparation gardée : réglages d'abord, puis mise en marche.
        let mut e = Engine::default();
        feed(&mut e, s0, 13.0);
        let prep = BTreeMap::from([("Shorai-32".to_string(), unit(false, "standard", 100, s0))]);
        let (cmds, _) = e.tick_complet(&c, &prep, &BTreeMap::new(), &budget(None, Some("Shorai-32")), s0, local("2026-12-12 17:00"));
        assert_eq!(cmds[0].payload, CMD_PREP);
    }

    #[test]
    fn budget_retour_follows_the_rule() {
        let c = active(RulesConfig::default());
        let t0 = utc("2026-12-12 20:00");
        let both = BTreeMap::from([
            ("Shorai-31".to_string(), unit(true, "eco", 50, t0)),
            ("Shorai-32".to_string(), unit(true, "eco", 50, t0)),
        ]);
        let mut e = Engine::default();
        feed(&mut e, t0, 1200.0);
        let retour = PilotageBudget::Retour("décision de home-rules absente".into());
        let (cmds, st) = e.tick_complet(&c, &both, &BTreeMap::new(), &retour, t0, local("2026-12-12 20:00"));
        assert_eq!(cmds, vec![Cmd { node: "Shorai-31".into(), payload: CMD_OFF.into() }]);
        assert_eq!((st.budget.pilote, st.budget.source), ("automatismes", "energy-manager"));
        assert_eq!(st.budget.retour.as_deref(), Some("décision de home-rules absente"));
        assert_eq!(st.units["Shorai-31"].text, "Délestée : moyenne 1200 W > 900 W", "texte de la règle inchangé");
    }
}
