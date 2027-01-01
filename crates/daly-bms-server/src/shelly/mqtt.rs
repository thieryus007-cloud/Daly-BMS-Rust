//! Subscriber MQTT Shelly Pro 2PM — réception des topics natifs Shelly Gen3.
//!
//! Topics surveillés :
//!   {shelly_id}/status/switch:0   → état + mesures canal 0 (publié sur changement)
//!   {shelly_id}/status/switch:1   → état + mesures canal 1 (publié sur changement)
//!   daly-bms-shelly/rpc           → réponses aux RPC GetStatus demandées par ce client
//!
//! Interrogation active toutes les 30 s via RPC Switch.GetStatus pour obtenir l'état
//! initial et combler les absences de publication (aucun changement d'état).

use crate::config::{MqttConfig, ShellyDeviceConfig};
use super::types::{ShellyChannelData, ShellyEmSnapshot};
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tracing::{info, warn};
use chrono::Local;

/// Client ID de ce subscriber — utilisé comme topic de réponse RPC.
const RPC_SRC: &str = "daly-bms-shelly";

/// Cache intermédiaire pour assembler les mesures multi-topics.
///
/// Le Shelly répond canal par canal : un canal reste `None` tant qu'il n'a pas répondu.
#[derive(Default)]
struct ShellyCache {
    canaux: [Option<ShellyChannelData>; 2],
    rssi: Option<i32>,
}

impl ShellyCache {
    /// Range la mesure d'un canal (`json` = état d'un `switch` du Shelly).
    fn noter(&mut self, canal: usize, json: &serde_json::Value) {
        if let (Some(c), Some(mesure)) = (self.canaux.get_mut(canal), ShellyChannelData::lire(json)) {
            *c = Some(mesure);
        }
    }

    /// Relevé complet, ou `None` tant que les deux canaux n'ont pas répondu : au démarrage, publier
    /// le canal en attente l'annoncerait ouvert et à 0 kWh.
    fn releve(&self, dev: &ShellyDeviceConfig) -> Option<ShellyEmSnapshot> {
        let [Some(ch0), Some(ch1)] = &self.canaux else { return None };
        Some(ShellyEmSnapshot {
            id:            dev.id,
            name:          dev.name.clone(),
            shelly_id:     dev.shelly_id.clone(),
            timestamp:     Local::now(),
            total_power_w: ch0.power_w + ch1.power_w,
            channel_0:     ch0.clone(),
            channel_1:     ch1.clone(),
            rssi:          self.rssi,
        })
    }
}

/// Boucle principale d'abonnement MQTT Shelly Pro 2PM.
///
/// Reconnexion automatique après déconnexion (backoff 10 s).
/// Appelle `on_snapshot` pour chaque mise à jour reçue.
pub async fn run_shelly_mqtt_loop<F>(
    devices:         Vec<ShellyDeviceConfig>,
    mqtt_cfg:        MqttConfig,
    client_out:      Arc<Mutex<Option<AsyncClient>>>,
    mut on_snapshot: F,
)
where
    F: FnMut(ShellyEmSnapshot) + Send + 'static,
{
    if devices.is_empty() {
        return;
    }

    info!(count = devices.len(), host = %mqtt_cfg.host, "Démarrage Shelly Pro 2PM MQTT subscriber");

    let mut cache: HashMap<u8, ShellyCache> = HashMap::new();
    for dev in &devices {
        cache.insert(dev.id, ShellyCache::default());
    }

    // Tâche de polling périodique spawnée à chaque (re)connexion. On conserve
    // son handle pour ABORTER la précédente avant d'en spawner une nouvelle :
    // sans cela, chaque reconnexion MQTT laissait une tâche zombie qui tickait
    // toutes les 30 s pour toujours sur un client mort (fuite de tâches +
    // mémoire à chaque flap du broker — investigation RSS).
    let mut poll_handle: Option<tokio::task::JoinHandle<()>> = None;

    loop {
        let mut opts = MqttOptions::new(
            format!("{}-{}", RPC_SRC, uuid::Uuid::new_v4()),
            &mqtt_cfg.host,
            mqtt_cfg.port,
        );
        opts.set_keep_alive(Duration::from_secs(30));

        if let (Some(user), Some(pass)) = (&mqtt_cfg.username, &mqtt_cfg.password) {
            opts.set_credentials(user, pass);
        }

        let (client, mut eventloop) = AsyncClient::new(opts, 128);

        {
            let mut guard = client_out.lock().await;
            *guard = Some(client.clone());
        }

        // Abonnement aux topics status de chaque device configuré + réponses RPC
        let rpc_response_topic = format!("{}/rpc", RPC_SRC);
        if let Err(e) = client.subscribe(&rpc_response_topic, QoS::AtMostOnce).await {
            warn!("Shelly MQTT subscribe failed ({rpc_response_topic}): {e}");
        }
        for dev in &devices {
            let t0 = format!("{}/status/switch:0", dev.shelly_id);
            let t1 = format!("{}/status/switch:1", dev.shelly_id);
            let ti = format!("{}/info", dev.shelly_id);
            for topic in [&t0, &t1, &ti] {
                if let Err(e) = client.subscribe(topic, QoS::AtMostOnce).await {
                    warn!("Shelly MQTT subscribe failed ({topic}): {e}");
                }
            }
        }

        // Tâche de polling périodique (30 s) via RPC Switch.GetStatus.
        // Permet d'obtenir l'état initial et de rafraîchir même sans changement d'état.
        // Aborte la tâche de la connexion précédente avant d'en spawner une
        // nouvelle (sinon fuite de tâches à chaque reconnexion).
        if let Some(h) = poll_handle.take() {
            h.abort();
        }
        let poll_client  = client.clone();
        let poll_devices = devices.clone();
        poll_handle = Some(tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(30));
            loop {
                ticker.tick().await;
                for (req_id, dev) in poll_devices.iter().enumerate() {
                    for ch in 0u8..2 {
                        let payload = serde_json::json!({
                            "id":     req_id * 2 + ch as usize,
                            "src":    RPC_SRC,
                            "method": "Switch.GetStatus",
                            "params": { "id": ch }
                        });
                        let topic = format!("{}/rpc", dev.shelly_id);
                        let _ = poll_client.publish(
                            &topic,
                            QoS::AtMostOnce,
                            false,
                            payload.to_string().as_bytes(),
                        ).await;
                    }
                }
            }
        }));

        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    info!("Shelly MQTT connecté (broker {}:{})", mqtt_cfg.host, mqtt_cfg.port);
                    // Demande immédiate de l'état courant via RPC
                    for (req_id, dev) in devices.iter().enumerate() {
                        for ch in 0u8..2 {
                            let payload = serde_json::json!({
                                "id":     req_id * 2 + ch as usize + 100,
                                "src":    RPC_SRC,
                                "method": "Switch.GetStatus",
                                "params": { "id": ch }
                            });
                            let topic = format!("{}/rpc", dev.shelly_id);
                            let _ = client.publish(
                                &topic,
                                QoS::AtMostOnce,
                                false,
                                payload.to_string().as_bytes(),
                            ).await;
                        }
                    }
                }

                Ok(Event::Incoming(Incoming::Publish(msg))) => {
                    let topic = msg.topic.as_str();
                    let payload = match std::str::from_utf8(&msg.payload) {
                        Ok(s) => s,
                        Err(_) => continue,
                    };

                    // Réponse RPC : daly-bms-shelly/rpc
                    if topic == rpc_response_topic {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(payload) {
                            // { "id":..., "src": "{shelly_id}", ..., "result": { "id": 0|1, "output": ..., ... } }
                            let result = match json.get("result") { Some(r) => r, None => continue };
                            let src_id = json["src"].as_str().unwrap_or("");
                            let dev_cfg = match devices.iter().find(|d| d.shelly_id == src_id) {
                                Some(d) => d,
                                None    => continue,
                            };
                            let Some(canal) = result["id"].as_u64() else { continue };
                            let entry = cache.entry(dev_cfg.id).or_default();
                            entry.noter(canal as usize, result);
                            if let Some(snap) = entry.releve(dev_cfg) {
                                on_snapshot(snap);
                            }
                        }
                        continue;
                    }

                    // Trouver le device par shelly_id (préfixe du topic)
                    let dev_cfg = match devices.iter().find(|d| topic.starts_with(&d.shelly_id)) {
                        Some(d) => d,
                        None    => continue,
                    };
                    let entry = cache.entry(dev_cfg.id).or_default();

                    // {shelly_id}/status/switch:0 ou /status/switch:1
                    if topic.ends_with("/status/switch:0") || topic.ends_with("/status/switch:1") {
                        let canal = if topic.ends_with(":0") { 0 } else { 1 };
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(payload) {
                            entry.noter(canal, &json);
                        }
                        if let Some(snap) = entry.releve(dev_cfg) {
                            on_snapshot(snap);
                        }

                    } else if topic.ends_with("/info") {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(payload) {
                            entry.rssi = json["wifi"]["rssi"].as_i64()
                                .or_else(|| json["wifi_sta"]["rssi"].as_i64())
                                .map(|v| v as i32);
                        }
                    }
                }

                Ok(_) => {}

                Err(e) => {
                    warn!("Shelly MQTT erreur : {:?}", e);
                    break;
                }
            }
        }

        warn!("Shelly MQTT déconnecté — reconnexion dans 10s");
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dev() -> ShellyDeviceConfig {
        serde_json::from_value(json!({"id": 1, "shelly_id": "essai", "name": "DEYE"})).unwrap()
    }

    /// Au démarrage, les réponses arrivent canal par canal : rien ne part avant la seconde.
    #[test]
    fn rien_avant_la_reponse_des_deux_canaux() {
        let ferme = |wh: f64| json!({"output": true, "apower": 5.0, "aenergy": {"total": wh}});
        for (premier, second) in [(0, 1), (1, 0)] {
            let mut c = ShellyCache::default();
            assert!(c.releve(&dev()).is_none());
            c.noter(premier, &ferme(7742.0));
            assert!(c.releve(&dev()).is_none(), "un seul canal connu");
            c.noter(second, &json!({"error": "pas un état"}));
            assert!(c.releve(&dev()).is_none(), "réponse sans état du relais");
            c.noter(second, &ferme(7742.0));
            let r = c.releve(&dev()).expect("deux canaux connus");
            assert!(r.channel_0.output && r.channel_1.output);
            assert_eq!((r.channel_0.energy_wh, r.channel_1.energy_wh, r.total_power_w), (7742.0, 7742.0, 10.0));
        }
    }

    /// Ensuite, un message illisible garde la dernière mesure, et un vrai « ouvert » passe.
    #[test]
    fn derniere_mesure_gardee() {
        let mut c = ShellyCache::default();
        c.noter(0, &json!({"output": true, "aenergy": {"total": 10.0}}));
        c.noter(1, &json!({"output": true, "aenergy": {"total": 20.0}}));
        c.noter(1, &json!({}));
        c.noter(7, &json!({"output": false}));
        let r = c.releve(&dev()).unwrap();
        assert!(r.channel_1.output);
        assert_eq!(r.channel_1.energy_wh, 20.0);
        c.noter(1, &json!({"output": false, "aenergy": {"total": 21.0}}));
        let r = c.releve(&dev()).unwrap();
        assert!(r.channel_0.output && !r.channel_1.output);
    }
}
