//! Inverter RS (réseau AC-2) — service Venus `com.victronenergy.inverter`, raccordé au
//! Cerbo en VE.Can (instance VRM `victron.inverter_rs_instance`, 0 par défaut).
//!
//! Agrège les topics `N/{portal}/inverter/{instance}/…` en un JSON retenu
//! `santuario/inverter_rs/venus`, publié au plus une fois par seconde. Consommateur :
//! daly-bms-server (page Visualisation, séries redb `venus_inverter_rs_*`, Grafana 23).
//!
//! La fréquence AC-Out est aussi recopiée dans `EnergyState` (`rs_ac_frequency_hz` +
//! horodatage) à chaque message : c'est l'entrée fréquence de la coupure DEYE
//! (`deye.freq_source = "inverter_rs"`, les DEYE étant sur le réseau AC-2).
//!
//! Une valeur `null` côté Venus (appareil absent ou déconnecté) remet le champ à `null`,
//! affiché « — » par la page. Lecture seule : aucune commande n'est envoyée au RS.

use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, RwLock};
use tokio::time::MissedTickBehavior;
use tracing::warn;

use crate::bus::AppBus;
use crate::config::VictronConfig;
use crate::mqtt::topics::publish;
use crate::types::{EnergyState, LiveEvent, MqttIncoming, MqttOutgoing};

/// Chemin de la fréquence AC-Out, recopiée dans `EnergyState` pour la coupure DEYE.
const FREQ_PATH: &str = "Ac/Out/L1/F";

/// Chemins D-Bus suivis, relatifs au service. À garder alignés sur le bridge
/// `contrib/mosquitto/mosquitto.conf` (bloc « inverter »).
pub const PATHS: &[&str] = &[
    "Ac/Out/L1/V",
    "Ac/Out/L1/I",
    "Ac/Out/L1/P",
    "Ac/Out/L1/F",
    "Ac/Out/L1/NominalInverterPower",
    "Dc/0/Voltage",
    "Dc/0/Current",
    "Dc/0/Power",
    "Dc/0/RippleVoltage",
    "Pv/L1/AcCoupledPower",
    "Relay/0/State",
    "Settings/ChargeCurrentLimit",
    "State",
    "Mode",
    "ErrorCode",
    "DeviceOffReason",
    "Connected",
    "Energy/InverterToAcOut",
    "Energy/OutToInverter",
    "ProductName",
    "CustomName",
    "Serial",
    "FirmwareVersion",
    "Alarms/HighTemperature",
    "Alarms/HighVoltage",
    "Alarms/HighVoltageAcOut",
    "Alarms/LowSoc",
    "Alarms/LowVoltage",
    "Alarms/LowVoltageAcOut",
    "Alarms/Overload",
    "Alarms/Ripple",
    "Alarms/ShortCircuit",
];

/// État agrégé publié sur `santuario/inverter_rs/venus` (clés PascalCase).
#[derive(Debug, Default, Clone, Serialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct RsSnapshot {
    pub instance: u32,
    pub product_name: Option<String>,
    pub custom_name: Option<String>,
    pub serial: Option<String>,
    /// Version firmware brute Venus (ex. 78079 = 0x0130FF → v1.30).
    pub firmware_version: Option<i64>,
    pub connected: Option<i64>,
    /// État Venus : 0 Off, 1 Low power (Eco), 2 Fault, 9 Inverting…
    pub state: Option<i64>,
    /// Mode Venus : 2 On, 4 Off, 5 Eco.
    pub mode: Option<i64>,
    pub error_code: Option<i64>,
    pub device_off_reason: Option<i64>,
    pub dc_voltage: Option<f64>,
    /// < 0 : le RS tire sur les batteries (fonctionnement en onduleur).
    pub dc_current: Option<f64>,
    pub dc_power: Option<f64>,
    pub ac_voltage: Option<f64>,
    pub ac_current: Option<f64>,
    pub ac_power: Option<f64>,
    pub ac_frequency: Option<f64>,
    pub nominal_power: Option<f64>,
    /// Ondulation de la tension DC (V).
    pub dc_ripple_voltage: Option<f64>,
    /// Puissance des onduleurs PV couplés sur la sortie AC (DEYE), vue par le RS (W).
    pub ac_coupled_pv_power: Option<f64>,
    /// Relais programmable : 1 fermé, 0 ouvert.
    pub relay_state: Option<i64>,
    /// Courant de charge maximal réglé (A) — plafonne la charge par le PV couplé AC.
    pub charge_current_limit: Option<f64>,
    /// Compteurs d'énergie Venus (kWh).
    pub energy_inverter_to_ac_out: Option<f64>,
    pub energy_out_to_inverter: Option<f64>,
    /// Alarmes par nom (`Overload`, `LowVoltage`…) : 0 aucune, 1 avertissement, 2 alarme.
    pub alarms: BTreeMap<String, i64>,
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

fn int(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl RsSnapshot {
    pub fn new(instance: u32) -> Self {
        Self { instance, ..Self::default() }
    }

    /// Applique la valeur `value` (déjà extraite de l'enveloppe `{"value": …}`) au
    /// chemin `path`. Retourne `false` pour un chemin non suivi.
    pub fn apply(&mut self, path: &str, value: &Value) -> bool {
        if let Some(name) = path.strip_prefix("Alarms/") {
            if !PATHS.contains(&path) {
                return false;
            }
            match int(value) {
                Some(level) => { self.alarms.insert(name.to_string(), level); }
                None        => { self.alarms.remove(name); }
            }
            return true;
        }
        match path {
            "Ac/Out/L1/V"                    => self.ac_voltage = num(value),
            "Ac/Out/L1/I"                    => self.ac_current = num(value),
            "Ac/Out/L1/P"                    => self.ac_power = num(value),
            "Ac/Out/L1/F"                    => self.ac_frequency = num(value),
            "Ac/Out/L1/NominalInverterPower" => self.nominal_power = num(value),
            "Dc/0/Voltage"                   => self.dc_voltage = num(value),
            "Dc/0/Current"                   => self.dc_current = num(value),
            "Dc/0/Power"                     => self.dc_power = num(value),
            "Dc/0/RippleVoltage"             => self.dc_ripple_voltage = num(value),
            "Pv/L1/AcCoupledPower"           => self.ac_coupled_pv_power = num(value),
            "Relay/0/State"                  => self.relay_state = int(value),
            "Settings/ChargeCurrentLimit"    => self.charge_current_limit = num(value),
            "State"                          => self.state = int(value),
            "Mode"                           => self.mode = int(value),
            "ErrorCode"                      => self.error_code = int(value),
            "DeviceOffReason"                => self.device_off_reason = int(value),
            "Connected"                      => self.connected = int(value),
            "Energy/InverterToAcOut"         => self.energy_inverter_to_ac_out = num(value),
            "Energy/OutToInverter"           => self.energy_out_to_inverter = num(value),
            "ProductName"                    => self.product_name = text(value),
            "CustomName"                     => self.custom_name = text(value),
            "Serial"                         => self.serial = text(value),
            "FirmwareVersion"                => self.firmware_version = int(value),
            _ => return false,
        }
        true
    }

    /// Applique un message MQTT Victron brut (`{"value": …}`). Une enveloppe illisible
    /// est ignorée (`false`).
    pub fn apply_payload(&mut self, path: &str, payload: &[u8]) -> bool {
        let Ok(v) = serde_json::from_slice::<Value>(payload) else { return false };
        let Some(value) = v.get("value") else { return false };
        self.apply(path, value)
    }
}

pub async fn spawn(cfg: Arc<VictronConfig>, bus: AppBus, state: Arc<RwLock<EnergyState>>) {
    crate::supervise::spawn_critical(run(cfg, bus, state));
}

async fn run(cfg: Arc<VictronConfig>, bus: AppBus, state: Arc<RwLock<EnergyState>>) {
    let inst = cfg.inverter_rs_instance;
    let prefix = format!("N/{}/inverter/{inst}/", cfg.portal_id);
    let mut snap = RsSnapshot::new(inst);
    // Tout message reçu (même inchangé) compte : la republication complète de Venus
    // à chaque keepalive (30 s) entretient ainsi la fraîcheur côté daly-bms-server.
    let mut dirty = false;

    let mut rx = bus.subscribe_mqtt();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            r = rx.recv() => match r {
                Ok(msg) => {
                    if let Some(path) = handle(&msg, &prefix, &mut snap) {
                        dirty = true;
                        if path == FREQ_PATH {
                            record_frequency(&state, snap.ac_frequency).await;
                        }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    warn!("inverter_rs MQTT subscriber lagged, dropped {n} message(s)");
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            _ = tick.tick() => {
                if dirty {
                    dirty = false;
                    bus.publish(MqttOutgoing::retained(publish::INVERTER_RS_VENUS, &snap)).await;
                    bus.emit_live(LiveEvent::new("inverter_rs", &snap));
                }
            }
        }
    }
}

/// Applique `msg` s'il concerne l'instance suivie. Retourne le chemin appliqué.
fn handle<'m>(msg: &'m MqttIncoming, prefix: &str, snap: &mut RsSnapshot) -> Option<&'m str> {
    let path = msg.topic.strip_prefix(prefix)?;
    snap.apply_payload(path, &msg.payload).then_some(path)
}

/// Recopie la fréquence RS dans l'état partagé. Chaque message (y compris la
/// republication complète de Venus à chaque keepalive) rafraîchit l'horodatage ; une
/// valeur `null` (RS absent) l'efface → la coupure DEYE voit la fréquence périmée.
async fn record_frequency(state: &Arc<RwLock<EnergyState>>, hz: Option<f64>) {
    let mut s = state.write().await;
    s.rs_ac_frequency_hz = hz;
    s.rs_ac_frequency_last_ts = hz.map(|_| Utc::now());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn applies_measures_identity_and_alarms() {
        let mut s = RsSnapshot::new(0);
        assert!(s.apply_payload("Ac/Out/L1/F", br#"{"value": 50.0}"#));
        assert!(s.apply_payload("Dc/0/Power", br#"{"value": -26}"#));
        assert!(s.apply_payload("State", br#"{"value": 9}"#));
        assert!(s.apply_payload("Serial", br#"{"value": "0795405 HQ2634DFG72"}"#));
        assert!(s.apply_payload("Alarms/Overload", br#"{"value": 1}"#));
        assert!(s.apply_payload("Pv/L1/AcCoupledPower", br#"{"value": 0}"#));
        assert!(s.apply_payload("Relay/0/State", br#"{"max": 1.0, "min": 0.0, "value": 1}"#));
        assert!(s.apply_payload("Settings/ChargeCurrentLimit", br#"{"value": 100.0}"#));
        assert!(s.apply_payload("Dc/0/RippleVoltage", br#"{"value": 0.02}"#));
        assert_eq!(s.ac_coupled_pv_power, Some(0.0));
        assert_eq!(s.relay_state, Some(1));
        assert_eq!(s.charge_current_limit, Some(100.0));
        assert_eq!(s.dc_ripple_voltage, Some(0.02));
        assert_eq!(s.ac_frequency, Some(50.0));
        assert_eq!(s.dc_power, Some(-26.0));
        assert_eq!(s.state, Some(9));
        assert_eq!(s.serial.as_deref(), Some("0795405 HQ2634DFG72"));
        assert_eq!(s.alarms.get("Overload"), Some(&1));
    }

    #[test]
    fn null_clears_value_and_unknown_paths_are_ignored() {
        let mut s = RsSnapshot::new(0);
        s.apply_payload("Ac/Out/L1/P", br#"{"value": 6.0}"#);
        s.apply_payload("Alarms/Ripple", br#"{"value": 0}"#);
        assert!(s.apply_payload("Ac/Out/L1/P", br#"{"value": null}"#));
        assert!(s.apply_payload("Alarms/Ripple", br#"{"value": null}"#));
        assert_eq!(s.ac_power, None);
        assert!(s.alarms.is_empty());
        assert!(!s.apply_payload("Ac/Out/L2/P", br#"{"value": 1.0}"#));
        assert!(!s.apply_payload("Alarms/Unknown", br#"{"value": 1}"#));
        assert!(!s.apply_payload("State", b"not json"));
    }

    #[test]
    fn only_the_configured_instance_is_read() {
        let mut s = RsSnapshot::new(0);
        let msg = |topic: &str| MqttIncoming {
            topic: topic.to_string(),
            payload: bytes::Bytes::from_static(br#"{"value": 51.2}"#),
            retain: false,
        };
        assert_eq!(handle(&msg("N/pid/inverter/1/Ac/Out/L1/F"), "N/pid/inverter/0/", &mut s), None);
        assert_eq!(handle(&msg("N/pid/vebus/276/Ac/Out/L1/F"), "N/pid/inverter/0/", &mut s), None);
        let m = msg("N/pid/inverter/0/Ac/Out/L1/F");
        assert_eq!(handle(&m, "N/pid/inverter/0/", &mut s), Some(FREQ_PATH));
        assert_eq!(s.ac_frequency, Some(51.2));
    }

    #[tokio::test]
    async fn frequency_feeds_deye_state_and_null_clears_it() {
        let state = Arc::new(RwLock::new(EnergyState::default()));
        record_frequency(&state, Some(50.4)).await;
        {
            let s = state.read().await;
            assert_eq!(s.rs_ac_frequency_hz, Some(50.4));
            assert!(s.rs_ac_frequency_last_ts.is_some());
        }
        record_frequency(&state, None).await;
        let s = state.read().await;
        assert_eq!(s.rs_ac_frequency_hz, None);
        assert_eq!(s.rs_ac_frequency_last_ts, None);
    }

    #[test]
    fn serializes_pascal_case() {
        let mut s = RsSnapshot::new(0);
        s.apply("Ac/Out/L1/F", &json!(50.0));
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["Instance"], json!(0));
        assert_eq!(v["AcFrequency"], json!(50.0));
        assert_eq!(v["AcCoupledPvPower"], Value::Null);
        assert_eq!(v["DcRippleVoltage"], Value::Null);
        assert_eq!(v["RelayState"], Value::Null);
        assert_eq!(v["ChargeCurrentLimit"], Value::Null);
        assert_eq!(v["EnergyInverterToAcOut"], Value::Null);
        assert!(v["Alarms"].is_object());
    }
}
