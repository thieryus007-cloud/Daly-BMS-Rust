//! Climatiseurs Toshiba (Shorai) pilotés par le firmware ESP32
//! `firmware/toshiba-suzumi-rs` — registre des unités + commandes MQTT.
//!
//! Topics (par unité `<node>`, ex. `Shorai-31`) :
//! - `santuario/toshiba/<node>/state`        JSON retenu (télémétrie clim)
//! - `santuario/toshiba/<node>/availability` `online` / `offline` (LWT)
//! - `santuario/toshiba/<node>/firmware`     JSON retenu (version, build, slot)
//! - `santuario/toshiba/<node>/ota/status`   texte (déroulé d'une OTA)
//! - `santuario/toshiba/<node>/command`      ← JSON de commande (publié ici)
//! - `santuario/toshiba/<node>/ota`          ← URL du binaire (publié ici)
//!
//! Les valeurs acceptées dans une commande sont celles du firmware
//! (`src/mqtt_payload.rs`) : toute autre valeur est refusée AVANT publication.

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const TOPIC_PREFIX: &str = "santuario/toshiba/";

pub const MODES: &[&str] = &["off", "heat_cool", "cool", "heat", "dry", "fan_only"];
pub const FANS: &[&str] = &["auto", "quiet", "low", "low_medium", "medium", "medium_high", "high"];
pub const SWINGS: &[&str] = &["off", "vertical", "horizontal", "both", "pos1", "pos2", "pos3", "pos4", "pos5"];
pub const PRESETS: &[&str] = &[
    "standard", "hi_power", "silent_1", "eco", "eight_deg", "sleep", "floor", "comfort",
    "silent_2", "fireplace_1", "fireplace_2",
];
pub const POWER_LEVELS: &[u64] = &[50, 75, 100];
pub const TARGET_MIN_C: u64 = 17;
pub const TARGET_MAX_C: u64 = 30;

/// Dernières données connues d'une unité.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ToshibaUnit {
    pub node: String,
    pub state: Option<Value>,
    pub state_at: Option<DateTime<Utc>>,
    pub availability: Option<String>,
    pub availability_at: Option<DateTime<Utc>>,
    pub firmware: Option<Value>,
    pub ota_status: Option<String>,
    pub ota_status_at: Option<DateTime<Utc>>,
    /// Diagnostic réseau de l'ESP32 (`<base>/net`) : RSSI, canal, etc.
    pub net: Option<Value>,
    pub net_at: Option<DateTime<Utc>>,
    /// Dernier compte rendu d'un réglage de diagnostic (`<base>/diag/result`).
    pub diag_result: Option<String>,
    pub diag_result_at: Option<DateTime<Utc>>,
}

pub type ToshibaRegistry = BTreeMap<String, ToshibaUnit>;

/// Nom d'unité valide (segment de topic MQTT sûr).
pub fn valid_node(node: &str) -> bool {
    !node.is_empty()
        && node.len() <= 32
        && node.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Met à jour le registre avec un message reçu sur `santuario/toshiba/#`.
/// Ignore les topics que l'on publie soi-même (`command`, `ota`).
pub fn apply_message(reg: &mut ToshibaRegistry, topic: &str, payload: &[u8]) {
    let Some(rest) = topic.strip_prefix(TOPIC_PREFIX) else { return };
    let Some((node, kind)) = rest.split_once('/') else { return };
    if !valid_node(node) {
        return;
    }
    let text = String::from_utf8_lossy(payload).trim().to_string();
    let now = Utc::now();
    let entry = || ToshibaUnit { node: node.to_string(), ..Default::default() };
    match kind {
        "state" => {
            let Ok(v) = serde_json::from_str::<Value>(&text) else { return };
            let u = reg.entry(node.to_string()).or_insert_with(entry);
            u.state = Some(v);
            u.state_at = Some(now);
        }
        "availability" => {
            let u = reg.entry(node.to_string()).or_insert_with(entry);
            u.availability = Some(text);
            u.availability_at = Some(now);
        }
        "firmware" => {
            let Ok(v) = serde_json::from_str::<Value>(&text) else { return };
            reg.entry(node.to_string()).or_insert_with(entry).firmware = Some(v);
        }
        "ota/status" => {
            let u = reg.entry(node.to_string()).or_insert_with(entry);
            u.ota_status = Some(text);
            u.ota_status_at = Some(now);
        }
        "net" => {
            let Ok(v) = serde_json::from_str::<Value>(&text) else { return };
            let u = reg.entry(node.to_string()).or_insert_with(entry);
            u.net = Some(v);
            u.net_at = Some(now);
        }
        "diag/result" => {
            let u = reg.entry(node.to_string()).or_insert_with(entry);
            u.diag_result = Some(text);
            u.diag_result_at = Some(now);
        }
        _ => {}
    }
}

/// Commande reçue de la page web (champs tous optionnels, au moins un requis).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRequest {
    pub power: Option<bool>,
    pub mode: Option<String>,
    pub target_temp: Option<u64>,
    pub fan: Option<String>,
    pub swing: Option<String>,
    pub preset: Option<String>,
    pub power_level: Option<u64>,
}

/// Valide la commande et produit le JSON attendu par le firmware.
pub fn build_command(req: &CommandRequest) -> Result<String, String> {
    fn pick(field: &str, v: &Option<String>, allowed: &[&str], out: &mut Map<String, Value>) -> Result<(), String> {
        if let Some(s) = v {
            if !allowed.contains(&s.as_str()) {
                return Err(format!("{field} « {s} » refusé (valeurs : {})", allowed.join(", ")));
            }
            out.insert(field.into(), Value::from(s.as_str()));
        }
        Ok(())
    }
    let mut out = Map::new();
    if let Some(p) = req.power {
        out.insert("power".into(), Value::from(p));
    }
    pick("mode", &req.mode, MODES, &mut out)?;
    if let Some(t) = req.target_temp {
        if !(TARGET_MIN_C..=TARGET_MAX_C).contains(&t) {
            return Err(format!("consigne {t} °C hors plage {TARGET_MIN_C}-{TARGET_MAX_C} °C"));
        }
        out.insert("target_temp".into(), Value::from(t));
    }
    pick("fan", &req.fan, FANS, &mut out)?;
    pick("swing", &req.swing, SWINGS, &mut out)?;
    pick("preset", &req.preset, PRESETS, &mut out)?;
    if let Some(l) = req.power_level {
        if !POWER_LEVELS.contains(&l) {
            return Err(format!("niveau de puissance {l} % refusé (50, 75 ou 100)"));
        }
        out.insert("power_level".into(), Value::from(l));
    }
    if out.is_empty() {
        return Err("commande vide".into());
    }
    Ok(Value::Object(out).to_string())
}

/// Publie un message (QoS 1, non retenu) et attend l'accusé du broker.
pub async fn publish_confirmed(host: &str, port: u16, topic: &str, payload: String) -> Result<(), String> {
    publish_qos1(host, port, topic, payload, false).await
}

/// Publie un message **retenu** (QoS 1) et attend l'accusé du broker.
pub async fn publish_retained(host: &str, port: u16, topic: &str, payload: String) -> Result<(), String> {
    publish_qos1(host, port, topic, payload, true).await
}

async fn publish_qos1(host: &str, port: u16, topic: &str, payload: String, retain: bool) -> Result<(), String> {
    use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
    // Compteur : deux publications dans la même milliseconde ne prennent pas le même
    // identifiant (le broker déconnecterait la première session).
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!("daly-bms-toshiba-{}-{n}", Utc::now().timestamp_millis());
    let mut opts = MqttOptions::new(id, host, port);
    opts.set_keep_alive(Duration::from_secs(10));
    let (client, mut eventloop) = AsyncClient::new(opts, 8);
    client
        .publish(topic, QoS::AtLeastOnce, retain, payload.into_bytes())
        .await
        .map_err(|e| format!("publication MQTT : {e}"))?;
    let acked = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::PubAck(_))) => return Ok(()),
                Ok(_) => {}
                Err(e) => return Err(format!("broker MQTT : {e}")),
            }
        }
    })
    .await
    .unwrap_or_else(|_| Err("pas d'accusé du broker MQTT en 5 s".into()));
    let _ = client.disconnect().await;
    // Laisse partir le DISCONNECT proprement (sans bloquer la réponse HTTP).
    tokio::spawn(async move {
        let _ = tokio::time::timeout(Duration::from_secs(2), async { while eventloop.poll().await.is_ok() {} }).await;
    });
    acked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_tracks_all_topics_and_ignores_own_publications() {
        let mut r = ToshibaRegistry::new();
        apply_message(&mut r, "santuario/toshiba/Shorai-31/state", br#"{"power":true,"mode":"cool"}"#);
        apply_message(&mut r, "santuario/toshiba/Shorai-31/availability", b"online");
        apply_message(&mut r, "santuario/toshiba/Shorai-31/firmware", br#"{"slot":"ota_1"}"#);
        apply_message(&mut r, "santuario/toshiba/Shorai-31/ota/status", b"progress 50%");
        apply_message(&mut r, "santuario/toshiba/Shorai-31/command", br#"{"power":false}"#);
        apply_message(&mut r, "santuario/toshiba/Shorai-31/ota", b"http://x/y.bin");
        apply_message(&mut r, "santuario/toshiba/bad node/state", b"{}");
        apply_message(&mut r, "santuario/toshiba/Shorai-31/net", br#"{"rssi":-61}"#);
        apply_message(&mut r, "santuario/toshiba/Shorai-31/diag/result", b"ok bw=20");
        apply_message(&mut r, "santuario/toshiba/Shorai-31/diag", br#"{"bw":20}"#);
        let u = &r["Shorai-31"];
        assert_eq!(r.len(), 1);
        assert_eq!(u.state.as_ref().unwrap()["mode"], "cool");
        assert_eq!(u.availability.as_deref(), Some("online"));
        assert_eq!(u.firmware.as_ref().unwrap()["slot"], "ota_1");
        assert_eq!(u.ota_status.as_deref(), Some("progress 50%"));
        assert_eq!(u.net.as_ref().unwrap()["rssi"], -61);
        assert_eq!(u.diag_result.as_deref(), Some("ok bw=20"));
    }

    #[test]
    fn command_validation() {
        let ok = CommandRequest { mode: Some("cool".into()), target_temp: Some(24), ..Default::default() };
        let v: Value = serde_json::from_str(&build_command(&ok).unwrap()).unwrap();
        assert_eq!(v["mode"], "cool");
        assert_eq!(v["target_temp"], 24);
        assert!(build_command(&CommandRequest::default()).is_err());
        assert!(build_command(&CommandRequest { target_temp: Some(31), ..Default::default() }).is_err());
        assert!(build_command(&CommandRequest { target_temp: Some(16), ..Default::default() }).is_err());
        assert!(build_command(&CommandRequest { fan: Some("turbo".into()), ..Default::default() }).is_err());
        assert!(build_command(&CommandRequest { power_level: Some(60), ..Default::default() }).is_err());
        assert!(build_command(&CommandRequest { power: Some(false), ..Default::default() }).is_ok());
        assert!(serde_json::from_str::<CommandRequest>(r#"{"unknown":1}"#).is_err());
    }

    #[test]
    fn node_names() {
        assert!(valid_node("Shorai-31"));
        assert!(!valid_node(""));
        assert!(!valid_node("a/b"));
        assert!(!valid_node("a+"));
        assert!(!valid_node("#"));
    }
}
