//! Couche MQTT ESP-IDF — transport pour [`crate::mqtt_payload`] (état→JSON
//! publié ; commande JSON→`Command` appliquée via [`crate::machine::Client`]).
//!
//! Topics et LWT : [`NodeConfig::topics`] (plan §17, schéma figé
//! `santuario/toshiba/<node>/{state,command,availability}`). Les commandes
//! reçues arrivent via le callback d'événements d'`EspMqttClient` (exécuté sur
//! le thread interne de la lib MQTT ESP-IDF), relayées par un canal `mpsc`
//! lu de façon non bloquante par la boucle principale (`drain_commands`).
//!
//! **Reconnexion broker** : le client ESP-IDF se reconnecte seul, mais en
//! session propre (`clean_session`) — les abonnements sont perdus et
//! `availability` reste à `offline` (LWT). [`ToshibaMqtt::service`] détecte
//! chaque reconnexion et refait abonnements + `online`.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use esp_idf_svc::mqtt::client::{
    EspMqttClient, EventPayload, LwtConfiguration, MqttClientConfiguration, QoS,
};

use crate::config::NodeConfig;

/// Événement de connexion au broker (thread MQTT → boucle principale).
enum Link {
    Connected,
    Disconnected,
}

pub struct ToshibaMqtt {
    client: EspMqttClient<'static>,
    state_topic: String,
    availability_topic: String,
    subscriptions: Vec<String>,
    commands_rx: Receiver<String>,
    ota_rx: Receiver<String>,
    diag_rx: Receiver<String>,
    link_rx: Receiver<Link>,
    connected: bool,
    /// Abonnements/`online` à refaire (reconnexion, ou échec précédent).
    need_announce: bool,
    /// Reconnexions au broker depuis le démarrage (diagnostic).
    pub reconnects: u32,
}

impl ToshibaMqtt {
    pub fn connect(cfg: &NodeConfig) -> anyhow::Result<Self> {
        let topics = cfg.topics();
        let broker_url = format!("mqtt://{}:{}", cfg.mqtt_host, cfg.mqtt_port);
        let availability_topic = topics.availability();
        let command_topic = topics.command();

        let mqtt_config = MqttClientConfiguration {
            client_id: Some(cfg.hostname()),
            buffer_size: crate::config::MQTT_BUFFER_SIZE,
            out_buffer_size: crate::config::MQTT_BUFFER_SIZE,
            lwt: Some(LwtConfiguration {
                topic: &availability_topic,
                payload: b"offline",
                qos: QoS::AtLeastOnce,
                retain: true,
            }),
            ..Default::default()
        };

        let ota_topic = topics.ota();
        let diag_topic = topics.diag();

        let (tx, rx): (Sender<String>, Receiver<String>) = mpsc::channel();
        let (ota_tx, ota_rx): (Sender<String>, Receiver<String>) = mpsc::channel();
        let (diag_tx, diag_rx): (Sender<String>, Receiver<String>) = mpsc::channel();
        let (link_tx, link_rx): (Sender<Link>, Receiver<Link>) = mpsc::channel();
        let command_topic_for_thread = command_topic.clone();
        let ota_topic_for_thread = ota_topic.clone();
        let diag_topic_for_thread = diag_topic.clone();

        let client = EspMqttClient::new_cb(&broker_url, &mqtt_config, move |event| {
            match event.payload() {
                EventPayload::Connected(_) => {
                    let _ = link_tx.send(Link::Connected);
                }
                EventPayload::Disconnected => {
                    let _ = link_tx.send(Link::Disconnected);
                }
                EventPayload::Received { topic, data, .. } => {
                    let Ok(s) = std::str::from_utf8(data) else {
                        return;
                    };
                    let target = if topic == Some(command_topic_for_thread.as_str()) {
                        &tx
                    } else if topic == Some(ota_topic_for_thread.as_str()) {
                        &ota_tx
                    } else if topic == Some(diag_topic_for_thread.as_str()) {
                        &diag_tx
                    } else {
                        return;
                    };
                    let _ = target.send(s.to_string());
                }
                _ => {}
            }
        })?;

        // `new_cb` ne fait que démarrer la connexion en tâche de fond
        // (`esp_mqtt_client_start`) et retourne immédiatement — attendre
        // l'événement `Connected` avant de souscrire/publier, sinon
        // `subscribe`/`publish` échouent avec ESP_FAIL (client pas encore
        // connecté au broker).
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match link_rx.recv_timeout(left) {
                Ok(Link::Connected) => break,
                Ok(Link::Disconnected) => continue,
                Err(_) => anyhow::bail!("Timeout connexion MQTT (broker {broker_url} injoignable ?)"),
            }
        }

        let mut this = Self {
            client,
            state_topic: topics.state(),
            availability_topic,
            subscriptions: vec![command_topic, ota_topic, diag_topic],
            commands_rx: rx,
            ota_rx,
            diag_rx,
            link_rx,
            connected: true,
            need_announce: false,
            reconnects: 0,
        };
        this.announce()?;
        Ok(this)
    }

    /// Abonnements + `availability=online` (à chaque (re)connexion).
    fn announce(&mut self) -> anyhow::Result<()> {
        for t in &self.subscriptions {
            self.client.subscribe(t, QoS::AtLeastOnce)?;
        }
        self.client
            .publish(&self.availability_topic, QoS::AtLeastOnce, true, b"online")?;
        Ok(())
    }

    /// À appeler à chaque tour de boucle. Renvoie `true` juste après une
    /// reconnexion au broker (l'appelant republie alors ses messages retenus).
    pub fn service(&mut self) -> bool {
        let mut reconnected = false;
        for ev in self.link_rx.try_iter().collect::<Vec<_>>() {
            match ev {
                Link::Disconnected => {
                    if self.connected {
                        log::warn!("MQTT : déconnecté du broker (reconnexion automatique)");
                    }
                    self.connected = false;
                }
                Link::Connected => {
                    self.connected = true;
                    self.need_announce = true;
                    self.reconnects += 1;
                    log::info!("MQTT : reconnecté au broker ({})", self.reconnects);
                }
            }
        }
        if self.connected && self.need_announce {
            match self.announce() {
                Ok(()) => {
                    self.need_announce = false;
                    reconnected = true;
                }
                Err(e) => log::warn!("MQTT : réabonnement échoué (nouvel essai) : {e:?}"),
            }
        }
        reconnected
    }

    /// Réglages de diagnostic reçus (JSON, non bloquant).
    pub fn drain_diag(&mut self) -> Vec<String> {
        self.diag_rx.try_iter().collect()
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
