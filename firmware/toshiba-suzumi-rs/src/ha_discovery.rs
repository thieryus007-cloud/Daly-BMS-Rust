//! Découverte MQTT Home Assistant : messages de configuration retenus sur
//! `homeassistant/<composant>/<id>/config`, publiés par la carte à chaque
//! connexion au broker. HA crée alors un appareil par nœud (thermostat,
//! températures, puissance max, diagnostics) sans configuration côté HA.
//!
//! Les entités lisent les topics existants (`state`, `net`, `uart`,
//! `availability`) et écrivent sur `command` (JSON de
//! [`crate::mqtt_payload::parse_command`]) : le firmware fonctionne à
//! l'identique sans HA. Aucune entité énergie : les unités au masque `0xEE`
//! sans le bit énergie ne la fournissent pas (cf. `ToshibaState::energy_supported`).
//!
//! Pur (sans ESP-IDF) → testé sur host.

use serde_json::{json, Value};

use crate::config::Topics;
use crate::protocol::{MAX_TEMP, MIN_TEMP_STANDARD};

/// Préfixe de découverte par défaut de Home Assistant.
pub const DISCOVERY_PREFIX: &str = "homeassistant";

const MODES: &[&str] = &["off", "heat_cool", "cool", "heat", "dry", "fan_only"];
const FANS: &[&str] = &["auto", "quiet", "low", "low_medium", "medium", "medium_high", "high"];
const SWINGS: &[&str] = &["off", "vertical", "horizontal", "both", "pos1", "pos2", "pos3", "pos4", "pos5"];
/// `standard` est exposé comme le préréglage « aucun » de HA (`none`).
const PRESETS: &[&str] = &["hi_power", "eco", "silent_1", "silent_2", "eight_deg", "sleep", "comfort"];
const POWER_LEVELS: &[&str] = &["50", "75", "100"];

/// Identifiant stable dérivé du nom de nœud (`Shorai-31` → `toshiba_shorai_31`).
fn object_id(node: &str) -> String {
    let id: String = node
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    format!("toshiba_{id}")
}

/// Liste `(topic, payload)` des configurations de découverte du nœud
/// (à publier en retenu).
pub fn discovery_messages(node: &str, topics: &Topics, sw_version: &str) -> Vec<(String, String)> {
    let oid = object_id(node);
    let device = json!({
        "identifiers": [oid],
        "name": node,
        "manufacturer": "Toshiba",
        "model": "Shorai (ESP32 CN22)",
        "sw_version": sw_version,
    });
    let common = |suffix: &str| -> Value {
        json!({
            "~": topics.base(),
            "unique_id": format!("{oid}_{suffix}"),
            "availability_topic": "~/availability",
            "device": device,
        })
    };
    let merge = |mut base: Value, extra: Value| -> Value {
        if let (Some(b), Value::Object(e)) = (base.as_object_mut(), extra) {
            b.extend(e);
        }
        base
    };

    let mut out = Vec::new();
    let mut push = |component: &str, suffix: &str, extra: Value| {
        let topic = format!("{DISCOVERY_PREFIX}/{component}/{oid}_{suffix}/config");
        out.push((topic, merge(common(suffix), extra).to_string()));
    };

    push(
        "climate",
        "climate",
        json!({
            "name": null,
            "modes": MODES,
            "mode_state_topic": "~/state",
            "mode_state_template": "{{ value_json.mode }}",
            "mode_command_topic": "~/command",
            "mode_command_template": "{\"mode\":\"{{ value }}\"}",
            "temperature_state_topic": "~/state",
            "temperature_state_template": "{{ value_json.target_temp }}",
            "temperature_command_topic": "~/command",
            "temperature_command_template": "{\"target_temp\":{{ value | round(0) | int }}}",
            "current_temperature_topic": "~/state",
            "current_temperature_template": "{{ value_json.current_temp }}",
            "fan_modes": FANS,
            "fan_mode_state_topic": "~/state",
            "fan_mode_state_template": "{{ value_json.fan }}",
            "fan_mode_command_topic": "~/command",
            "fan_mode_command_template": "{\"fan\":\"{{ value }}\"}",
            "swing_modes": SWINGS,
            "swing_mode_state_topic": "~/state",
            "swing_mode_state_template": "{{ value_json.swing }}",
            "swing_mode_command_topic": "~/command",
            "swing_mode_command_template": "{\"swing\":\"{{ value }}\"}",
            "preset_modes": PRESETS,
            "preset_mode_state_topic": "~/state",
            "preset_mode_value_template":
                "{% set p = value_json.get('preset', 'standard') %}{{ 'none' if p == 'standard' else p }}",
            "preset_mode_command_topic": "~/command",
            "preset_mode_command_template":
                "{\"preset\":\"{{ 'standard' if value == 'none' else value }}\"}",
            "min_temp": MIN_TEMP_STANDARD,
            "max_temp": MAX_TEMP,
            "temp_step": 1,
            "precision": 1.0,
            "temperature_unit": "C",
        }),
    );
    push(
        "sensor",
        "room_temp",
        json!({
            "name": "Température intérieure",
            "state_topic": "~/state",
            "value_template": "{{ value_json.current_temp }}",
            "device_class": "temperature",
            "state_class": "measurement",
            "unit_of_measurement": "°C",
        }),
    );
    push(
        "sensor",
        "outdoor_temp",
        json!({
            "name": "Température extérieure",
            "state_topic": "~/state",
            "value_template": "{{ value_json.outdoor_temp }}",
            "device_class": "temperature",
            "state_class": "measurement",
            "unit_of_measurement": "°C",
        }),
    );
    push(
        "select",
        "power_level",
        json!({
            "name": "Puissance max",
            "icon": "mdi:speedometer",
            "options": POWER_LEVELS,
            "state_topic": "~/state",
            "value_template": "{{ value_json.pwr_level }}",
            "command_topic": "~/command",
            "command_template": "{\"power_level\":{{ value }}}",
        }),
    );
    push(
        "sensor",
        "rssi",
        json!({
            "name": "Signal WiFi",
            "state_topic": "~/net",
            "value_template": "{{ value_json.rssi }}",
            "device_class": "signal_strength",
            "state_class": "measurement",
            "unit_of_measurement": "dBm",
            "entity_category": "diagnostic",
        }),
    );
    push(
        "binary_sensor",
        "link",
        json!({
            "name": "Liaison climatiseur",
            "state_topic": "~/uart",
            "value_template": "{{ 'ON' if value_json.phase == 'Online' else 'OFF' }}",
            "device_class": "connectivity",
            "entity_category": "diagnostic",
        }),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt_payload::parse_command;

    fn messages() -> Vec<(String, Value)> {
        discovery_messages("Shorai-31", &Topics::for_node("Shorai-31"), "abc1234")
            .into_iter()
            .map(|(t, p)| (t, serde_json::from_str(&p).unwrap()))
            .collect()
    }

    #[test]
    fn topics_and_ids_are_stable() {
        let m = messages();
        let topics: Vec<&str> = m.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(
            topics,
            [
                "homeassistant/climate/toshiba_shorai_31_climate/config",
                "homeassistant/sensor/toshiba_shorai_31_room_temp/config",
                "homeassistant/sensor/toshiba_shorai_31_outdoor_temp/config",
                "homeassistant/select/toshiba_shorai_31_power_level/config",
                "homeassistant/sensor/toshiba_shorai_31_rssi/config",
                "homeassistant/binary_sensor/toshiba_shorai_31_link/config",
            ]
        );
        for (_, p) in &m {
            assert_eq!(p["~"], "santuario/toshiba/Shorai-31");
            assert_eq!(p["availability_topic"], "~/availability");
            assert_eq!(p["device"]["identifiers"][0], "toshiba_shorai_31");
            assert_eq!(p["device"]["sw_version"], "abc1234");
        }
    }

    /// Les valeurs proposées à HA sont toutes acceptées par le firmware.
    #[test]
    fn advertised_values_are_accepted_by_the_firmware() {
        for m in MODES {
            parse_command(&format!(r#"{{"mode":"{m}"}}"#)).unwrap();
        }
        for f in FANS {
            parse_command(&format!(r#"{{"fan":"{f}"}}"#)).unwrap();
        }
        for s in SWINGS {
            parse_command(&format!(r#"{{"swing":"{s}"}}"#)).unwrap();
        }
        for p in PRESETS.iter().chain(&["standard"]) {
            parse_command(&format!(r#"{{"preset":"{p}"}}"#)).unwrap();
        }
        for l in POWER_LEVELS {
            parse_command(&format!(r#"{{"power_level":{l}}}"#)).unwrap();
        }
        // Le préréglage « none » de HA ne doit jamais être proposé tel quel.
        assert!(!PRESETS.contains(&"none") && !PRESETS.contains(&"standard"));
    }

    #[test]
    fn payloads_fit_the_mqtt_buffer() {
        for (t, p) in discovery_messages("Shorai-33", &Topics::for_node("Shorai-33"), "0123456-dirty") {
            assert!(p.len() + t.len() < crate::config::MQTT_BUFFER_SIZE - 64, "{t}: {} octets", p.len());
        }
    }
}
