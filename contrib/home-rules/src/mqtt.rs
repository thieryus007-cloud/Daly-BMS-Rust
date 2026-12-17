//! Abonnement MQTT : états et événements des passerelles Matter et BLE. Le service publie son
//! statut (`<prefixe>/status`, testament `offline`) et ses compteurs (`<prefixe>/stats`).

use std::time::Duration;

use rumqttc::{AsyncClient, Event, LastWill, MqttOptions, Packet, QoS};
use tokio::sync::mpsc;

use crate::config::Config;
use crate::runtime::Message;

const SUJETS: &[&str] = &[
    "santuario/matter/node/+/state",
    "santuario/matter/node/+/event",
    "santuario/ble/+/state",
];

pub fn demarrer(config: &Config, tx: mpsc::Sender<Message>) -> AsyncClient {
    let m = &config.mqtt;
    let statut = format!("{}/status", m.prefixe);
    let mut opts = MqttOptions::new(m.client_id.clone(), m.hote.clone(), m.port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_max_packet_size(1 << 20, 1 << 20);
    opts.set_last_will(LastWill::new(statut.clone(), "offline", QoS::AtLeastOnce, true));
    let (client, mut boucle) = AsyncClient::new(opts, 256);
    let c = client.clone();
    tokio::spawn(async move {
        loop {
            match boucle.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    for s in SUJETS {
                        if let Err(e) = c.try_subscribe(*s, QoS::AtLeastOnce) {
                            tracing::warn!("abonnement {s} : {e}");
                        }
                    }
                    let _ = c.try_publish(statut.clone(), QoS::AtLeastOnce, true, "online");
                    if tx.send(Message::Connecte).await.is_err() {
                        return;
                    }
                }
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    let m = Message::Mqtt { sujet: p.topic, charge: p.payload.to_vec() };
                    if tx.send(m).await.is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("MQTT : {e}");
                    if tx.send(Message::Deconnecte).await.is_err() {
                        return;
                    }
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    });
    client
}
