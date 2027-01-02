use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Incoming MQTT message dispatched to all logic tasks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MqttIncoming {
    pub topic: String,
    pub payload: bytes::Bytes,
    pub retain: bool,
}

impl MqttIncoming {
    pub fn payload_str(&self) -> &str {
        std::str::from_utf8(&self.payload).unwrap_or("")
    }

    /// Parse `{"value": <T>}` envelope used by Victron MQTT topics.
    pub fn victron_value<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        #[derive(Deserialize)]
        struct Wrapper<T> { value: T }
        serde_json::from_slice::<Wrapper<T>>(&self.payload)
            .ok()
            .map(|w| w.value)
    }

    pub fn json<T: for<'de> Deserialize<'de>>(&self) -> Option<T> {
        serde_json::from_slice(&self.payload).ok()
    }
}

// ---------------------------------------------------------------------------
// Outgoing MQTT publish request
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MqttOutgoing {
    pub topic: String,
    pub payload: String,
    pub retain: bool,
    pub qos: MqttQos,
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum MqttQos {
    AtMostOnce,
    AtLeastOnce,
}

impl MqttOutgoing {
    pub fn retained(topic: impl Into<String>, payload: impl Serialize) -> Self {
        Self {
            topic: topic.into(),
            payload: serde_json::to_string(&payload).unwrap_or_default(),
            retain: true,
            qos: MqttQos::AtLeastOnce,
        }
    }

    pub fn transient(topic: impl Into<String>, payload: impl Serialize) -> Self {
        Self {
            topic: topic.into(),
            payload: serde_json::to_string(&payload).unwrap_or_default(),
            retain: false,
            qos: MqttQos::AtLeastOnce,
        }
    }

    pub fn raw(topic: impl Into<String>, payload: impl Into<String>, retain: bool) -> Self {
        Self {
            topic: topic.into(),
            payload: payload.into(),
            retain,
            qos: MqttQos::AtLeastOnce,
        }
    }
}

// ---------------------------------------------------------------------------
// Live WebSocket event (broadcast to connected clients)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct LiveEvent {
    pub stream: String,
    pub ts: DateTime<Utc>,
    pub data: serde_json::Value,
}

impl LiveEvent {
    pub fn new(stream: impl Into<String>, data: impl Serialize) -> Self {
        Self {
            stream: stream.into(),
            ts: Utc::now(),
            data: serde_json::to_value(data).unwrap_or(serde_json::Value::Null),
        }
    }
}

// ---------------------------------------------------------------------------
// Shared application state (behind Arc<RwLock<EnergyState>>)
// ---------------------------------------------------------------------------
// Some fields are written by logic tasks but not yet read by any consumer
// (reserved for future API exposure). Suppress the lint globally on the struct.
#[allow(dead_code)]

#[derive(Debug, Default, Clone)]
pub struct EnergyState {
    // --- Solar / PV ---
    pub dc_pv_power_w: Option<f64>,     // N/.../system/0/Dc/Pv/Power (aggregate MPPT)
    pub pvinverter_power_w: Option<f64>, // N/.../pvinverter/32/Ac/Power
    pub solar_total_w: f64,
    pub house_power_w: Option<f64>,
    // N/.../system/0/Ac/PvOnOutput/L1/Power — AC PV available on inverter output.
    // Used by charge_current to decide PV-excess mode; do not confuse with the MPPT DC power (`mppts[..].power_w`).
    pub ac_pv_on_output_w: Option<f64>,

    // --- MPPT detail: one entry per followed instance (VictronConfig::mppt_list) ---
    pub mppts: BTreeMap<u32, MpptState>,

    // --- Battery ---
    pub soc_pct: Option<f64>,
    pub battery_current_a: Option<f64>,
    pub battery_voltage_v: Option<f64>,
    pub battery_power_w: Option<f64>,
    pub battery_state: Option<i64>,
    pub time_to_go_sec: Option<i64>,
    // Timestamp of the last direct SmartShunt topic (battery/{shunt}/Dc/0/*, /Soc, /TimeToGo, /State).
    // Used to gate fallbacks from VEBus / system aggregates: while shunt data is fresh,
    // those secondary sources must not overwrite the authoritative shunt values.
    pub shunt_last_seen_ts: Option<DateTime<Utc>>,

    // --- Grid / AC ---
    pub ac_ignore: Option<i64>,         // IgnoreAcIn1: 0=grid, 1=off-grid
    pub ac_connected: Option<i64>,      // ActiveIn/Connected
    /// Fréquence AC-Out du MultiPlus (VE.Bus, réseau AC-1).
    pub ac_frequency_hz: Option<f64>,
    /// Horodatage de la dernière fréquence MultiPlus reçue — garde de fraîcheur DEYE (source `vebus`).
    pub ac_frequency_last_ts: Option<DateTime<Utc>>,
    /// Fréquence AC-Out de l'Inverter RS (réseau AC-2, celui des DEYE).
    pub rs_ac_frequency_hz: Option<f64>,
    /// Horodatage de la dernière fréquence RS reçue — garde de fraîcheur DEYE (source
    /// `inverter_rs`). None quand Venus publie `null` (RS absent) → télémétrie périmée.
    pub rs_ac_frequency_last_ts: Option<DateTime<Utc>>,

    // --- VEBus (inverter) ---
    pub dc_voltage_v: Option<f64>,
    pub dc_current_a: Option<f64>,
    pub dc_power_w: Option<f64>,
    pub ac_out_voltage_v: Option<f64>,
    pub ac_out_current_a: Option<f64>,
    pub ac_out_power_w: Option<f64>,
    pub vebus_state: Option<i64>,

    // --- Water heater (LG ThinQ) ---
    pub water_heater_mode: WaterHeaterMode,
    pub water_heater_temp_c: Option<f64>,
    pub water_heater_target_c: Option<f64>,
    pub water_heater_last_change: Option<DateTime<Utc>>,
    pub water_heater_last_read: Option<DateTime<Utc>>,
    pub water_heater_send_count: u32,
    /// Horodatage depuis lequel la température de la cuve atteint/dépasse le
    /// seuil `temp_max_c`. None tant qu'elle est en-dessous. Sert à forcer le
    /// passage en VACATION après `temp_max_hold_secs` (cible 60°C atteinte).
    pub water_heater_temp_max_since: Option<DateTime<Utc>>,
    /// Dernière décision de la règle chauffe-eau (exposée par /api/rules-status).
    pub water_heater_rule: WaterHeaterRuleStatus,
    /// Suivi de la chauffe garantie reçu du message retenu, repris par la tâche de contrôle.
    pub water_heater_garantie_retenue: Option<crate::logic::water_heater::garantie::Suivi>,
    /// Mode manuel en cours (`water_heater::manuel`)…
    pub water_heater_manuel: Option<crate::logic::water_heater::manuel::Manuel>,
    /// …et message retenu déjà repris, ou remplacé par une demande.
    pub water_heater_manuel_repris: bool,

    // --- DEYE relay (Shelly) ---
    pub deye_on: bool,
    pub deye_last_change: Option<DateTime<Utc>>,
    pub deye_lockout_until: Option<DateTime<Utc>>,
    /// Persisted DEYE state from retained MQTT (set by persist watcher at startup)
    pub deye_persisted_state: Option<String>,
    /// Current state-machine state name (On/PendingCut/Lockout/Off/PendingRestore) — observability.
    pub deye_state: Option<String>,
    /// Whether DEYE restore is currently held off by the structural-excess guard — observability.
    pub deye_restore_blocked: bool,
    /// Whether the MPPT charge stage signals a full battery (the MPPT-based cut driver) — observability.
    pub deye_mppt_full: bool,
    /// AC-Out frequency telemetry is stale (topic silent > input_max_age_secs) — observability.
    /// On stale freq the decision treats it as nominal (restore allowed; DEYE 51.5 Hz auto-trip is the net).
    pub deye_freq_stale: bool,
    /// Dernière fréquence reçue de la source qui pilote la décision (Hz) — observabilité.
    pub deye_freq_hz: Option<f64>,
    /// Source de cette fréquence (`DeyeFreqSource::label`) — observabilité.
    pub deye_freq_source: &'static str,
    /// MPPT State telemetry is stale (topic silent > input_max_age_secs) — observability.
    /// On stale MPPT the decision treats the battery as NOT full (does not strand the relay off).
    pub deye_mppt_stale: bool,

    // --- Irradiance ---
    pub irradiance_wm2: Option<f64>,

    // --- Weather (Open-Meteo) ---
    pub temperature_c: Option<f64>,
    pub humidity_pct: Option<f64>,
    pub pressure_hpa: Option<f64>,
    pub wind_speed_ms: Option<f64>,
    /// Horodatage du dernier fetch Open-Meteo réussi (audit 2026-06 §18) —
    /// permet d'exporter l'âge de la donnée météo et d'alerter si elle
    /// devient périmée (API down → la logique tournerait sur du stale).
    pub weather_last_read: Option<DateTime<Utc>>,

    // --- Solar production counters ---
    pub mppt_yield_today_kwh: f64,
    pub pvinv_yield_today_kwh: f64,
    pub pvinv_baseline_kwh: Option<f64>,   // ET112 cumulative counter at start of day
    pub pvinv_baseline_day: i32,           // day ordinal when baseline was set (reset at midnight)
    pub total_yield_today_kwh: f64,
    pub yield_yesterday_kwh: f64,

    // --- Tasmota water heater relay ---
    pub tasmota_wh_on: bool,
    pub tasmota_wh_power_w: Option<f64>,
    /// Heure de cette mesure de puissance.
    pub tasmota_wh_last_ts: Option<DateTime<Utc>>,
    pub tasmota_wh_energy_today_kwh: Option<f64>,

    // --- ATS switch ---
    pub ats_position: i64,  // 0=réseau, 1=génératrice
    pub ats_state: i64,     // 0=inactif, 1=actif, 2=alerte

    // --- Platform backup status ---
    pub platform_backup_status: i64,  // 0=idle, 1=running, 2=ok, 3=error

    // --- Charge current (last published) ---
    pub last_charge_current_a: Option<f64>,
    pub last_power_assist: Option<i64>,
    pub last_charge_ts: Option<DateTime<Utc>>,

    // --- SmartShunt Ah accumulators (backup: current integration, reset at midnight) ---
    pub ah_charged_today: f64,
    pub ah_discharged_today: f64,
    pub ah_last_ts: Option<DateTime<Utc>>,
    /// Jour local des compteurs (`persist::batterie::jour_local`).
    pub ah_last_day: i32,
    /// Première mesure de courant comptée depuis le démarrage du service.
    pub ah_premier_ts: Option<DateTime<Utc>>,
    /// Compteurs du service précédent déjà repris (`persist::batterie`).
    pub batterie_reprise: bool,

    // --- SmartShunt kWh from native History/ChargedEnergy & DischargedEnergy ---
    pub shunt_charged_today_kwh:         f64,
    pub shunt_discharged_today_kwh:      f64,
    pub shunt_charged_baseline_kwh:      Option<f64>,
    pub shunt_discharged_baseline_kwh:   Option<f64>,
    pub shunt_charged_day:               i32,
    pub shunt_discharged_day:            i32,

    // --- Climatiseurs Toshiba (télémétrie lecture seule) ---
    // Alimenté par logic/toshiba_ac depuis `santuario/toshiba/<zone>/state`
    // (publié par le firmware ESP32 Rust). Clé = zone (salon/chambre/bureau).
    pub toshiba_ac: HashMap<String, ToshibaAcSnapshot>,
}

impl EnergyState {
    /// Initial state with one MPPT entry per followed instance (values `None` until Venus
    /// publishes), so the per-charger detail always lists every charger.
    pub fn with_mppts(instances: &[u32]) -> Self {
        let mut s = Self::default();
        for &i in instances {
            s.mppts.insert(i, MpptState { instance: i, ..Default::default() });
        }
        s
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct MpptState {
    pub instance: u32,
    pub power_w: Option<f64>,
    pub pv_voltage_v: Option<f64>,
    pub dc_current_a: Option<f64>,
    pub yield_today_kwh: Option<f64>,
    pub max_power_today_w: Option<f64>,
    pub state: Option<i64>,
    /// Timestamp of the last `/State` update — freshness guard for the DEYE decision
    /// (a frozen State must not strand the relay; see deye_command).
    pub state_last_ts: Option<DateTime<Utc>>,
    /// `/MppOperationMode` : 0 = off, 1 = limité en tension/courant (production bridée),
    /// 2 = suivi MPP (tout le solaire disponible est produit). Règle chauffe-eau.
    pub mpp_mode: Option<i64>,
    /// Horodatage de la dernière mise à jour de `/MppOperationMode` (fraîcheur).
    pub mpp_mode_last_ts: Option<DateTime<Utc>>,
}

/// Instantané télémétrie d'un climatiseur Toshiba (une zone), reçu en JSON sur
/// `santuario/toshiba/<zone>/state`. Champs `Option` tant qu'ils n'ont pas été
/// reçus. Voir `docs/toshiba-suzumi-rs-plan.md` (firmware `mqtt_payload`).
#[derive(Debug, Default, Clone, Serialize)]
pub struct ToshibaAcSnapshot {
    pub power: Option<bool>,
    /// Mode « effectif » : `"off"` si éteint, sinon `heat/cool/dry/fan_only/heat_cool`.
    pub mode: Option<String>,
    pub target_temp_c: Option<u8>,
    pub current_temp_c: Option<i8>,
    pub outdoor_temp_c: Option<i8>,
    pub fan: Option<String>,
    pub swing: Option<String>,
    pub preset: Option<String>,
    pub pwr_level_pct: Option<u8>,
    pub self_clean: bool,
    /// Horodatage de la dernière trame reçue (liveness — audit 2026-06 §18).
    pub last_update: Option<DateTime<Utc>>,
}

/// Dernière décision de la règle chauffe-eau (control_task : cycle 5 min et coupure rapide
/// 30 s) — affichée par monitor.html via /api/rules-status.
#[derive(Debug, Default, Clone, Serialize)]
pub struct WaterHeaterRuleStatus {
    /// Mode cible de la dernière évaluation (HEAT_PUMP / TURBO / VACATION).
    pub target: Option<String>,
    /// Raison de cette cible (« batterie pleine », « batterie en décharge »…).
    pub reason: Option<String>,
    /// Horodatage de cette évaluation.
    pub decided_ts: Option<DateTime<Utc>>,
    /// Puissance batterie moyenne du dernier cycle évalué (W, < 0 = décharge).
    pub battery_cycle_avg_w: Option<f64>,
    /// Puissance batterie moyenne de la dernière minute (W), rafraîchie toutes les 30 s.
    /// None : minute incomplète (démarrage, changement de mode récent, mesure périmée).
    pub battery_minute_avg_w: Option<f64>,
    /// Verrou après une descente pour décharge : mode maximal autorisé…
    pub lock_ceiling: Option<String>,
    /// …jusqu'à cette échéance.
    pub lock_until: Option<DateTime<Utc>>,
    /// Production solaire bridée batterie pleine (MPPT limités en tension, SOC ≥
    /// `full_battery_soc_pct`) : la décharge n'est pas imputée au chauffe-eau.
    pub production_curtailed: bool,
    /// Tolérance de démarrage en cours jusqu'à cette échéance…
    pub start_grace_until: Option<DateTime<Utc>>,
    /// …et énergie fournie par la batterie depuis le démarrage (Wh), comparée à
    /// `start_grace_max_wh`.
    pub start_used_wh: Option<f64>,
    /// Consigne (°C) envoyée au LG par le dernier envoi réussi…
    pub target_requested_c: Option<f64>,
    /// …pour ce mode (HEAT_PUMP / TURBO / VACATION).
    pub target_requested_mode: Option<String>,
    /// Depuis quand la consigne relue sur le LG diffère de la consigne demandée, LG dans le
    /// mode demandé (None : conforme ou pas encore relue).
    pub target_refused_since: Option<DateTime<Utc>>,
    /// Renvois de la consigne depuis le dernier envoi (au-delà du maximum : abandon).
    pub target_resends: u32,
    /// Pilote configuré (`water_heater.pilote`) : `energy-manager` ou `automatismes`.
    pub pilote: Option<String>,
    /// Source de la cible : `energy-manager` (ses règles) ou `automatismes` (décision de
    /// home-rules, plafonnée par le verrou de décharge).
    pub source: Option<String>,
    /// Pilote `automatismes` mais décision non appliquée : raison du retour aux règles.
    pub fallback: Option<String>,
    /// Cible et raison des règles d'energy-manager, toujours calculées (comparaison).
    pub rule_target: Option<String>,
    pub rule_reason: Option<String>,
    /// Dernière décision de home-rules reçue : `mode`, `raison`, `automatisme`, `actif`, `ts`.
    pub hr_decision: Option<serde_json::Value>,
    /// Chauffe garantie : état, prochaine, budget (`water_heater::garantie::Suivi::statut`).
    pub garantie: Option<serde_json::Value>,
    /// Mode manuel en cours : `mode`, `depuis`, `jusqua`, `par` (`water_heater::manuel`).
    pub manuel: Option<serde_json::Value>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaterHeaterMode {
    #[default]
    Vacation,
    HeatPump,
    Turbo,
}

impl WaterHeaterMode {
    pub fn to_venus_state(self) -> i64 {
        match self {
            WaterHeaterMode::Vacation  => 0,
            WaterHeaterMode::HeatPump  => 1,
            WaterHeaterMode::Turbo     => 2,
        }
    }

    pub fn from_lg_str(s: &str) -> Self {
        match s {
            "HEAT_PUMP" => WaterHeaterMode::HeatPump,
            "TURBO"     => WaterHeaterMode::Turbo,
            _           => WaterHeaterMode::Vacation,
        }
    }

    pub fn to_lg_str(self) -> &'static str {
        match self {
            WaterHeaterMode::HeatPump => "HEAT_PUMP",
            WaterHeaterMode::Turbo    => "TURBO",
            WaterHeaterMode::Vacation => "VACATION",
        }
    }
}
