//! Couche MQTT ESP-IDF — transport pour [`crate::mqtt_payload`] (état→JSON
//! publié ; commande JSON→`Command` appliquée via [`crate::machine::Client`]).
//!
//! Topics et LWT : [`NodeConfig::topics`] (plan §17, schéma figé
//! `santuario/toshiba/<node>/{state,command,availability}`). Les commandes
//! reçues arrivent via le callback d'événements d'`EspMqttClient` (exécuté sur
//! le thread interne de la lib MQTT ESP-IDF), relayées par un canal `mpsc`
//! lu de façon non bloquante par la boucle principale (`drain_commands`).

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use esp_idf_svc::mqtt::client::{
    EspMqttClient, EventPayload, LwtConfiguration, MqttClientConfiguration, QoS,
};

use crate::config::NodeConfig;

pub struct ToshibaMqtt {
    client: EspMqttClient<'static>,
    state_topic: String,
    availability_topic: String,
    commands_rx: Receiver<String>,
    ota_rx: Receiver<String>,
}

impl ToshibaMqtt {
    pub fn connect(cfg: &NodeConfig) -> anyhow::Result<Self> {
        let topics = cfg.topics();
        let broker_url = format!("mqtt://{}:{}", cfg.mqtt_host, cfg.mqtt_port);
        let availability_topic = topics.availability();
        let command_topic = topics.command();

        let mqtt_config = MqttClientConfiguration {
            client_id: Some(cfg.hostname()),
            lwt: Some(LwtConfiguration {
                topic: &availability_topic,
                payload: b"offline",
                qos: QoS::AtLeastOnce,
                retain: true,
            }),
            ..Default::default()
        };

        let ota_topic = topics.ota();

        let (tx, rx): (Sender<String>, Receiver<String>) = mpsc::channel();
        let (ota_tx, ota_rx): (Sender<String>, Receiver<String>) = mpsc::channel();
        let (connected_tx, connected_rx): (Sender<()>, Receiver<()>) = mpsc::channel();
        let command_topic_for_thread = command_topic.clone();
        let ota_topic_for_thread = ota_topic.clone();

        let mut client = EspMqttClient::new_cb(&broker_url, &mqtt_config, move |event| {
            match event.payload() {
                EventPayload::Connected(_) => {
                    let _ = connected_tx.send(());
                }
                EventPayload::Received { topic, data, .. } => {
                    let Ok(s) = std::str::from_utf8(data) else {
                        return;
                    };
                    if topic == Some(command_topic_for_thread.as_str()) {
                        let _ = tx.send(s.to_string());
                    } else if topic == Some(ota_topic_for_thread.as_str()) {
                        let _ = ota_tx.send(s.to_string());
                    }
                }
                _ => {}
            }
        })?;

        // `new_cb` ne fait que démarrer la connexion en tâche de fond
        // (`esp_mqtt_client_start`) et retourne immédiatement — attendre
        // l'événement `Connected` avant de souscrire/publier, sinon
        // `subscribe`/`publish` échouent avec ESP_FAIL (client pas encore
        // connecté au broker).
        connected_rx
            .recv_timeout(Duration::from_secs(15))
            .map_err(|_| anyhow::anyhow!("Timeout connexion MQTT (broker {broker_url} injoignable ?)"))?;

        client.subscribe(&command_topic, QoS::AtLeastOnce)?;
        client.subscribe(&ota_topic, QoS::AtLeastOnce)?;
        client.publish(&availability_topic, QoS::AtLeastOnce, true, b"online")?;

        Ok(Self {
            client,
            state_topic: topics.state(),
            availability_topic,
            commands_rx: rx,
            ota_rx,
        })
    }

    /// Commandes JSON reçues depuis le dernier appel (non bloquant).
    pub fn drain_commands(&mut self) -> Vec<String> {
        self.commands_rx.try_iter().collect()
    }

    /// URLs de mise à jour OTA reçues depuis le dernier appel (non bloquant).
    pub fn drain_ota_requests(&mut self) -> Vec<String> {
        self.ota_rx.try_iter().collect()
    }

    /// Publication libre (statut OTA, identité firmware…) ; échec seulement loggé.
    pub fn publish(&mut self, topic: &str, payload: &str, retain: bool) {
        if let Err(e) = self
            .client
            .publish(topic, QoS::AtLeastOnce, retain, payload.as_bytes())
        {
            log::warn!("Publication MQTT {topic} échouée : {e:?}");
        }
    }

    /// Publie la télémétrie (retained).
    pub fn publish_state(&mut self, json: &str) {
        if let Err(e) = self
            .client
            .publish(&self.state_topic, QoS::AtLeastOnce, true, json.as_bytes())
        {
            log::warn!("Publication MQTT état échouée : {e:?}");
        }
    }
}

impl Drop for ToshibaMqtt {
    fn drop(&mut self) {
        let _ = self.client.publish(
            &self.availability_topic,
            QoS::AtLeastOnce,
            true,
            b"offline",
        );
    }
}
