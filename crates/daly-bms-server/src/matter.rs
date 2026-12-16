//! Appareils Matter sans Home Assistant : registre alimenté par la passerelle
//! `contrib/matter-gateway` (matter-rust) — page /dashboard/matter.
//!
//! Topics lus (Mosquitto du Pi5, préfixe `santuario/matter/`) :
//! - `gateway/status`     `online` / `offline` (retenu, testament MQTT)
//! - `gateway/stats`      JSON retenu : compteurs de la passerelle
//! - `node/<id>/state`    JSON retenu : état réduit d'un appareil (`kind`, `values`, `thread`…) ;
//!   charge utile vide = appareil retiré
//! - `node/<id>/event`    JSON non retenu : appui de bouton (cluster Switch)
//! - `otbr/<nom>/state`   JSON retenu : état d'un routeur de bordure OTBR
//!
//! Les commandes, la mise en service et les noms passent par l'API HTTP locale de la
//! passerelle (`[matter] gateway_url`) : le code d'appairage ne transite jamais par MQTT.

use std::collections::{BTreeMap, VecDeque};

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

pub const PREFIX: &str = "santuario/matter/";

/// Derniers appuis de boutons gardés pour la page.
pub const MAX_EVENTS: usize = 30;

pub fn subscriptions() -> Vec<String> {
    ["gateway/status", "gateway/stats", "node/+/state", "node/+/event", "otbr/+/state"]
        .iter()
        .map(|t| format!("{PREFIX}{t}"))
        .collect()
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MatterRegistry {
    pub gateway_status: Option<String>,
    pub gateway_status_at: Option<DateTime<Utc>>,
    pub gateway_stats: Option<Value>,
    /// État publié par la passerelle, par identifiant de nœud (fabric Pi5).
    pub nodes: BTreeMap<u64, Value>,
    pub otbr: BTreeMap<String, Value>,
    /// Appuis de boutons reçus en direct, du plus récent au plus ancien.
    pub events: VecDeque<Value>,
}

/// Nom d'OTBR valide (segment de topic sûr).
pub fn valid_otbr(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn object(payload: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(payload).ok().filter(Value::is_object)
}

/// Met à jour le registre avec un message reçu ; `retained` = message conservé par le
/// broker, dont la date de réception ne dit rien de sa fraîcheur.
pub fn apply_message(reg: &mut MatterRegistry, topic: &str, payload: &[u8], retained: bool) {
    let Some(rest) = topic.strip_prefix(PREFIX) else { return };
    let parts: Vec<&str> = rest.split('/').collect();
    match parts.as_slice() {
        ["gateway", "status"] => {
            reg.gateway_status = Some(String::from_utf8_lossy(payload).trim().to_string());
            reg.gateway_status_at = (!retained).then(Utc::now);
        }
        ["gateway", "stats"] => {
            if let Some(v) = object(payload) {
                reg.gateway_stats = Some(v);
            }
        }
        ["node", id, "state"] => {
            let Ok(id) = id.parse::<u64>() else { return };
            if payload.is_empty() {
                reg.nodes.remove(&id);
            } else if let Some(v) = object(payload) {
                reg.nodes.insert(id, v);
            }
        }
        ["node", id, "event"] if !retained => {
            if id.parse::<u64>().is_err() {
                return;
            }
            if let Some(mut v) = object(payload) {
                v["received_at"] = serde_json::json!(Utc::now());
                reg.events.push_front(v);
                reg.events.truncate(MAX_EVENTS);
            }
        }
        ["otbr", name, "state"] if valid_otbr(name) => {
            if let Some(v) = object(payload) {
                reg.otbr.insert((*name).to_string(), v);
            }
        }
        _ => {}
    }
}

/// Identifiant de nœud accepté par l'API (évite de relayer un chemin arbitraire).
pub fn valid_node(id: &str) -> Option<u64> {
    (!id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit()))
        .then(|| id.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_tracks_nodes_otbr_and_events() {
        let mut r = MatterRegistry::default();
        apply_message(&mut r, "santuario/matter/gateway/status", b"online", true);
        apply_message(&mut r, "santuario/matter/gateway/stats", br#"{"nodes":2}"#, true);
        apply_message(&mut r, "santuario/matter/node/2/state", br#"{"kind":"light","values":{"on":true}}"#, true);
        apply_message(&mut r, "santuario/matter/node/3/state", br#"{"kind":"plug"}"#, true);
        apply_message(&mut r, "santuario/matter/otbr/otbr-2/state", br#"{"online":true,"role":"router"}"#, true);
        apply_message(&mut r, "santuario/matter/node/4/event", br#"{"event":"short_release"}"#, false);
        assert_eq!(r.gateway_status.as_deref(), Some("online"));
        assert!(r.gateway_status_at.is_none(), "message retenu : pas d'horodatage");
        assert_eq!(r.gateway_stats.as_ref().unwrap()["nodes"], 2);
        assert_eq!(r.nodes.len(), 2);
        assert_eq!(r.nodes[&2]["values"]["on"], true);
        assert_eq!(r.otbr["otbr-2"]["role"], "router");
        assert_eq!(r.events.len(), 1);
        assert!(r.events[0].get("received_at").is_some());

        // Appareil retiré : message retenu effacé (charge utile vide).
        apply_message(&mut r, "santuario/matter/node/3/state", b"", false);
        assert!(!r.nodes.contains_key(&3));
    }

    #[test]
    fn invalid_topics_and_payloads_are_ignored() {
        let mut r = MatterRegistry::default();
        apply_message(&mut r, "santuario/matter/node/abc/state", br#"{"kind":"light"}"#, false);
        apply_message(&mut r, "santuario/matter/node/2/state", b"pas du json", false);
        apply_message(&mut r, "santuario/matter/node/2/state", b"[1,2]", false);
        apply_message(&mut r, "santuario/matter/otbr/OTBR 1/state", br#"{"online":true}"#, false);
        apply_message(&mut r, "santuario/matter/node/2/event", br#"{"event":"x"}"#, true);
        apply_message(&mut r, "santuario/ble/x/state", br#"{}"#, false);
        assert!(r.nodes.is_empty() && r.otbr.is_empty() && r.events.is_empty());
    }

    #[test]
    fn event_history_is_bounded() {
        let mut r = MatterRegistry::default();
        for i in 0..(MAX_EVENTS + 5) {
            apply_message(&mut r, "santuario/matter/node/4/event", format!(r#"{{"n":{i}}}"#).as_bytes(), false);
        }
        assert_eq!(r.events.len(), MAX_EVENTS);
        assert_eq!(r.events[0]["n"], MAX_EVENTS + 4, "le plus récent en tête");
    }

    #[test]
    fn node_ids_are_validated() {
        assert_eq!(valid_node("2"), Some(2));
        assert_eq!(valid_node("../x"), None);
        assert_eq!(valid_node(""), None);
        assert_eq!(valid_node("99999999999999999999"), None);
        assert!(subscriptions().contains(&"santuario/matter/node/+/state".to_string()));
    }
}
