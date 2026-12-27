//! Abonnements MQTT, en lecture seule : un message réveille le relevé qui le concerne. Le contenu n'est pas
//! utilisé, sauf mention contraire : la vérité reste celle des API.

use std::sync::Arc;
use std::time::Duration;

use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS, SubscribeFilter};

use crate::releves::{Maison, ROUTES};

pub async fn ecouter(m: Arc<Maison>) {
    let c = &m.config.mqtt;
    let mut o = MqttOptions::new(&c.client_id, &c.hote, c.port);
    o.set_keep_alive(Duration::from_secs(30)).set_max_packet_size(1 << 20, 1 << 10);
    let (client, mut boucle) = AsyncClient::new(o, 32);
    let mut filtres: Vec<&str> = ROUTES.iter().flat_map(|r| r.eveil).copied().collect();
    filtres.sort_unstable();
    filtres.dedup();
    let mut coupe = false;
    loop {
        match boucle.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                tracing::info!("MQTT : connecté, {} abonnements", filtres.len());
                coupe = false;
                if let Err(e) = client.subscribe_many(filtres.iter().map(|f| SubscribeFilter::new(f.to_string(), QoS::AtMostOnce))).await {
                    tracing::warn!("MQTT : abonnement refusé ({e})");
                }
            }
            Ok(Event::Incoming(Packet::Publish(p))) if !p.retain => m.reveiller(&p.topic),
            Ok(_) => {}
            Err(e) => {
                if !coupe {
                    tracing::warn!("MQTT : coupé ({e}) ; les relevés continuent à leur cadence");
                }
                coupe = true;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}
