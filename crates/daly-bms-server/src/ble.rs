//! Réception BLE sans Home Assistant : relais ESPHome (XIAO ESP32-S3) et appareils BTHome
//! décodés par la passerelle `contrib/ble-gateway` — registre pour la page /dashboard/ble
//! et commande de redémarrage d'un relais.
//!
//! Topics lus (Mosquitto du Pi5) :
//! - `ble/relay/<relais>/<mesure>` (retenus, firmware `ble-mqtt.yaml` des relais) : `status`
//!   (`online` / `offline`, testament MQTT), `uptime` (s), `wifi_rssi` (dBm), `version`, `ip`,
//!   `adverts` (publicités BLE reçues depuis le démarrage), `bthome_count` (trames relayées) ;
//!   diagnostic (composant `debug` d'ESPHome, firmware qui l'inclut) : `reset_reason` (texte),
//!   `heap_free`, `heap_min_free` (minimum depuis le démarrage), `heap_block` (plus grand bloc
//!   libre), en octets, et `loop_time` (boucle la plus longue sur 60 s, ms)
//! - `santuario/ble/<id>/state`   JSON retenu : dernières valeurs décodées (`last_seen`, `via`…)
//! - `santuario/ble/<id>/status`  `online` / `offline` (retenu) ; `<id>` = `gateway` : la passerelle
//! - `santuario/ble/gateway/stats` JSON retenu : compteurs, dernière trame par récepteur
//!
//! Publié : `ble/relay/<relais>/restart` ← `PRESS` (QoS 1, non retenu : un message retenu
//! redémarrerait le relais à chaque reconnexion).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

pub const RELAY_PREFIX: &str = "ble/relay/";
pub const GATEWAY_PREFIX: &str = "santuario/ble/";

/// Mesures publiées par un relais (une par topic) ; `bthome` (trames brutes) n'en fait pas partie.
pub const RELAY_LEAVES: &[&str] = &[
    "status",
    "uptime",
    "wifi_rssi",
    "version",
    "ip",
    "adverts",
    "bthome_count",
    "reset_reason",
    "heap_free",
    "heap_min_free",
    "heap_block",
    "loop_time",
];

/// Abonnements MQTT nécessaires au registre (pas `#` : les trames brutes `ble/relay/+/bthome`
/// et `santuario/ble/+/frame` n'ont rien à faire ici).
pub fn subscriptions() -> Vec<String> {
    let mut out: Vec<String> = RELAY_LEAVES.iter().map(|l| format!("{RELAY_PREFIX}+/{l}")).collect();
    out.push(format!("{GATEWAY_PREFIX}+/state"));
    out.push(format!("{GATEWAY_PREFIX}+/status"));
    out.push(format!("{GATEWAY_PREFIX}gateway/stats"));
    out
}

/// Un relais ESPHome. Les horodatages `*_at` ne sont posés que pour un message reçu en direct :
/// un message retenu peut dater d'avant le démarrage du serveur.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BleRelay {
    pub name: String,
    pub status: Option<String>,
    pub status_at: Option<DateTime<Utc>>,
    pub uptime_s: Option<f64>,
    pub wifi_rssi: Option<f64>,
    pub version: Option<String>,
    pub ip: Option<String>,
    pub adverts: Option<f64>,
    pub bthome_count: Option<f64>,
    /// Raison du dernier redémarrage (`Reboot request from wifi`, `exception/panic`, `brownout`…).
    pub reset_reason: Option<String>,
    /// Mémoire libre, minimum depuis le démarrage, plus grand bloc libre (octets).
    pub heap_free: Option<f64>,
    pub heap_min_free: Option<f64>,
    pub heap_block: Option<f64>,
    /// Boucle principale la plus longue sur la dernière période (ms).
    pub loop_time_ms: Option<f64>,
    /// Dernier message reçu en direct (n'importe quelle mesure).
    pub updated_at: Option<DateTime<Utc>>,
}

/// Un appareil BTHome vu par la passerelle (`<id>` = adresse MAC sans « : », en minuscules).
#[derive(Debug, Clone, Default, Serialize)]
pub struct BleDevice {
    pub id: String,
    /// JSON publié par la passerelle (nom, `last_seen` en secondes Unix, récepteur, valeurs).
    pub state: Option<Value>,
    pub status: Option<String>,
    pub status_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BleRegistry {
    pub gateway_status: Option<String>,
    pub gateway_status_at: Option<DateTime<Utc>>,
    pub gateway_stats: Option<Value>,
    pub relays: BTreeMap<String, BleRelay>,
    pub devices: BTreeMap<String, BleDevice>,
}

/// Nom de relais valide (segment de topic MQTT sûr, même règle que les nœuds ESPHome).
pub fn valid_relay(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Identifiant d'appareil valide : adresse MAC sans séparateur, 12 chiffres hexadécimaux.
pub fn valid_device_id(id: &str) -> bool {
    id.len() == 12 && id.chars().all(|c| c.is_ascii_hexdigit())
}

fn number(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Met à jour le registre avec un message reçu ; `retained` = message conservé par le broker
/// (remis à l'abonnement), dont la date de réception ne dit rien de sa fraîcheur.
pub fn apply_message(reg: &mut BleRegistry, topic: &str, payload: &[u8], retained: bool) {
    let text = String::from_utf8_lossy(payload).trim().to_string();
    let now = (!retained).then(Utc::now);
    if let Some(rest) = topic.strip_prefix(RELAY_PREFIX) {
        let Some((name, leaf)) = rest.split_once('/') else { return };
        if !valid_relay(name) || !RELAY_LEAVES.contains(&leaf) {
            return;
        }
        let r = reg
            .relays
            .entry(name.to_string())
            .or_insert_with(|| BleRelay { name: name.to_string(), ..Default::default() });
        match leaf {
            "status" => {
                r.status = Some(text);
                r.status_at = now;
            }
            "uptime" => r.uptime_s = number(&text),
            "wifi_rssi" => r.wifi_rssi = number(&text),
            "version" => r.version = Some(text),
            "ip" => r.ip = Some(text),
            "adverts" => r.adverts = number(&text),
            "bthome_count" => r.bthome_count = number(&text),
            "reset_reason" => r.reset_reason = Some(text),
            "heap_free" => r.heap_free = number(&text),
            "heap_min_free" => r.heap_min_free = number(&text),
            "heap_block" => r.heap_block = number(&text),
            "loop_time" => r.loop_time_ms = number(&text),
            _ => {}
        }
        if now.is_some() {
            r.updated_at = now;
        }
        return;
    }
    let Some(rest) = topic.strip_prefix(GATEWAY_PREFIX) else { return };
    let Some((id, leaf)) = rest.split_once('/') else { return };
    match (id, leaf) {
        ("gateway", "status") => {
            reg.gateway_status = Some(text);
            reg.gateway_status_at = now;
        }
        ("gateway", "stats") => {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                reg.gateway_stats = Some(v);
            }
        }
        (id, "state" | "status") if valid_device_id(id) => {
            let d = reg
                .devices
                .entry(id.to_string())
                .or_insert_with(|| BleDevice { id: id.to_string(), ..Default::default() });
            if leaf == "state" {
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    if v.is_object() {
                        d.state = Some(v);
                    }
                }
            } else {
                d.status = Some(text);
                d.status_at = now;
            }
        }
        _ => {}
    }
}

/// Topic et contenu de la commande de redémarrage d'un relais (bouton `restart` d'ESPHome).
pub fn restart_command(name: &str) -> Option<(String, String)> {
    valid_relay(name).then(|| (format!("{RELAY_PREFIX}{name}/restart"), "PRESS".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_measures_and_retained_timestamps() {
        let mut r = BleRegistry::default();
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/status", b"online", true);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/uptime", b"3605", false);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/wifi_rssi", b"-61", false);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/version", b"2026.8.0 Dec 15 2026, 21:30:00", false);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/ip", b"192.168.1.31", false);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/adverts", b"12345", false);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/bthome_count", b"42", false);
        // Ignorés : trames brutes, commande publiée par nous, nom invalide, valeur non numérique.
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/bthome", br#"{"mac":"x"}"#, false);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-1/restart", b"PRESS", false);
        apply_message(&mut r, "ble/relay/bad name/uptime", b"1", false);
        apply_message(&mut r, "ble/relay/xiao-ble-proxy-2/uptime", b"nan", false);
        assert_eq!(r.relays.len(), 2);
        let p = &r.relays["xiao-ble-proxy-1"];
        assert_eq!(p.status.as_deref(), Some("online"));
        assert!(p.status_at.is_none(), "statut retenu : pas d'horodatage de réception");
        assert_eq!(p.uptime_s, Some(3605.0));
        assert_eq!(p.wifi_rssi, Some(-61.0));
        assert_eq!(p.ip.as_deref(), Some("192.168.1.31"));
        assert_eq!(p.adverts, Some(12345.0));
        assert_eq!(p.bthome_count, Some(42.0));
        assert!(p.updated_at.is_some());
        assert_eq!(r.relays["xiao-ble-proxy-2"].uptime_s, None);
        assert!(p.reset_reason.is_none() && p.heap_free.is_none(), "relais sans composant debug");
    }

    #[test]
    fn relay_diagnostic() {
        let mut r = BleRegistry::default();
        let t = |leaf: &str| format!("ble/relay/xiao-ble-proxy-4/{leaf}");
        apply_message(&mut r, &t("reset_reason"), b"Reboot request from wifi", true);
        apply_message(&mut r, &t("heap_free"), b"153768", true);
        apply_message(&mut r, &t("heap_min_free"), b"114416", true);
        apply_message(&mut r, &t("heap_block"), b"106496", true);
        apply_message(&mut r, &t("loop_time"), b"27", true);
        let p = &r.relays["xiao-ble-proxy-4"];
        assert_eq!(p.reset_reason.as_deref(), Some("Reboot request from wifi"));
        assert_eq!(p.heap_free, Some(153_768.0));
        assert_eq!(p.heap_min_free, Some(114_416.0));
        assert_eq!(p.heap_block, Some(106_496.0));
        assert_eq!(p.loop_time_ms, Some(27.0));
        assert!(p.updated_at.is_none(), "messages retenus : pas d'horodatage de réception");
        let json = serde_json::to_value(p).unwrap();
        assert_eq!(json["reset_reason"], "Reboot request from wifi");
        assert_eq!(json["loop_time_ms"], 27.0);
        assert!(subscriptions().contains(&"ble/relay/+/reset_reason".to_string()));
    }

    #[test]
    fn gateway_and_devices() {
        let mut r = BleRegistry::default();
        apply_message(&mut r, "santuario/ble/gateway/status", b"online", false);
        apply_message(&mut r, "santuario/ble/gateway/stats", br#"{"frames":7}"#, true);
        apply_message(&mut r, "santuario/ble/c0ffee000001/state", br#"{"name":"Porte","pitch":12.5}"#, true);
        apply_message(&mut r, "santuario/ble/c0ffee000001/status", b"offline", false);
        apply_message(&mut r, "santuario/ble/c0ffee000001/frame", br#"{"pid":1}"#, false);
        apply_message(&mut r, "santuario/ble/c0ffee000002/state", b"pas du json", false);
        apply_message(&mut r, "santuario/ble/notamac/state", b"{}", false);
        assert_eq!(r.gateway_status.as_deref(), Some("online"));
        assert!(r.gateway_status_at.is_some());
        assert_eq!(r.gateway_stats.as_ref().unwrap()["frames"], 7);
        assert_eq!(r.devices.len(), 2);
        let d = &r.devices["c0ffee000001"];
        assert_eq!(d.state.as_ref().unwrap()["pitch"], 12.5);
        assert_eq!(d.status.as_deref(), Some("offline"));
        assert!(r.devices["c0ffee000002"].state.is_none());
    }

    #[test]
    fn subscriptions_exclude_raw_frames() {
        let subs = subscriptions();
        assert!(subs.contains(&"ble/relay/+/uptime".to_string()));
        assert!(subs.contains(&"santuario/ble/+/state".to_string()));
        assert!(!subs.iter().any(|s| s.contains('#') || s.ends_with("/bthome") || s.ends_with("/frame")));
    }

    #[test]
    fn restart_topic() {
        assert_eq!(
            restart_command("xiao-ble-proxy-4"),
            Some(("ble/relay/xiao-ble-proxy-4/restart".into(), "PRESS".into()))
        );
        assert!(restart_command("a/b").is_none());
        assert!(restart_command("+").is_none());
        assert!(restart_command("").is_none());
    }
}
