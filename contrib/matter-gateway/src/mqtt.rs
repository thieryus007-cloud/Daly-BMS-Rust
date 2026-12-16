//! Publication MQTT (broker local). Testament `gateway/status` = offline ; à
//! chaque (re)connexion : online, puis signal pour republier les états retenus.

use std::sync::Arc;
use std::time::Duration;

use rumqttc::{AsyncClient, Event, LastWill, MqttOptions, Packet, QoS};
use serde_json::Value as Json;
use tokio::sync::Notify;

use crate::config::MqttConfig;

#[derive(Clone)]
pub struct Publisher {
    client: AsyncClient,
    prefix: String,
}

impl Publisher {
    #[must_use]
    pub fn topic(&self, leaf: &str) -> String {
        format!("{}/{leaf}", self.prefix)
    }

    /// Publie (`QoS` 1). Une erreur n'est que journalisée : l'état est republié
    /// à la reconnexion.
    pub async fn publish(&self, leaf: &str, payload: Vec<u8>, retain: bool) {
        let topic = self.topic(leaf);
        if let Err(e) = self.client.publish(&topic, QoS::AtLeastOnce, retain, payload).await {
            tracing::warn!("publication MQTT {topic} : {e}");
        }
    }

    pub async fn publish_json(&self, leaf: &str, value: &Json, retain: bool) {
        self.publish(leaf, value.to_string().into_bytes(), retain).await;
    }

    /// Efface un message retenu (charge utile vide).
    pub async fn clear(&self, leaf: &str) {
        self.publish(leaf, Vec::new(), true).await;
    }

    pub async fn disconnect(&self) {
        let _ = self
            .client
            .publish(self.topic("gateway/status"), QoS::AtLeastOnce, true, "offline")
            .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let _ = self.client.disconnect().await;
    }
}

/// Crée le client et lance sa boucle. `reconnected` est notifié à chaque
/// connexion acceptée par le broker (la première comprise).
#[must_use]
pub fn spawn(cfg: &MqttConfig) -> (Publisher, Arc<Notify>) {
    let status = format!("{}/gateway/status", cfg.prefix);
    let mut opts = MqttOptions::new(cfg.client_id.clone(), cfg.host.clone(), cfg.port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_last_will(LastWill::new(status.clone(), "offline", QoS::AtLeastOnce, true));
    let (client, mut eventloop) = AsyncClient::new(opts, 256);
    let reconnected = Arc::new(Notify::new());
    let notify = reconnected.clone();
    let c2 = client.clone();
    tokio::spawn(async move {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    tracing::info!("MQTT connecté");
                    if let Err(e) = c2.try_publish(status.clone(), QoS::AtLeastOnce, true, "online") {
                        tracing::warn!("publication online : {e}");
                    }
                    notify.notify_one();
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("MQTT : {e} ; nouvelle tentative dans 5 s");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    });
    (
        Publisher {
            client,
            prefix: cfg.prefix.clone(),
        },
        reconnected,
    )
}
