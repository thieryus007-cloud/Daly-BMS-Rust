//! `santuario/radar/<id>/state`, retenu : au changement, et toutes les minutes. Un message vide efface un radar retiré.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use serde_json::{json, Value};

use crate::relais::{maintenant, Relais};

const RAPPEL: Duration = Duration::from_secs(60);

pub fn sujet(id: &str) -> String {
    format!("santuario/radar/{id}/state")
}

/// Ce qui est à publier : les messages nouveaux ou changés (tous si `tout`), et les identifiants à effacer.
fn a_publier(avant: &BTreeMap<String, Value>, voulus: &BTreeMap<String, Value>, tout: bool) -> (Vec<String>, Vec<String>) {
    // Le signal bouge sans cesse : il part avec le reste, il ne déclenche rien.
    let utile = |v: &Value| (v["name"].clone(), v["available"].clone(), v["values"]["occupied"].clone(), v["values"]["people"].clone());
    let neufs = voulus.iter().filter(|(k, v)| tout || avant.get(*k).is_none_or(|a| utile(a) != utile(v))).map(|(k, _)| k.clone()).collect();
    (neufs, avant.keys().filter(|k| !voulus.contains_key(*k)).cloned().collect())
}

/// Tourne jusqu'à ce que `fin` arrive ; publie alors une dernière fois et attend que tout soit parti.
pub async fn tenir(r: Arc<Relais>, fin: Arc<tokio::sync::Notify>) {
    let c = &r.config.mqtt;
    let mut o = MqttOptions::new(&c.client_id, &c.hote, c.port);
    o.set_keep_alive(Duration::from_secs(30));
    let (client, mut boucle) = AsyncClient::new(o, 64);
    let (mut avant, mut coupe, mut connecte) = (BTreeMap::new(), false, false);
    let mut rappel = tokio::time::interval(RAPPEL);
    let mut dernier = false;
    loop {
        let tout = tokio::select! {
            e = boucle.poll() => match e {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    tracing::info!("MQTT : connecté");
                    (connecte, coupe) = (true, false);
                    true
                }
                Ok(Event::Outgoing(rumqttc::Outgoing::Disconnect)) if dernier => return,
                Ok(_) => continue,
                Err(e) => {
                    if dernier { return }
                    if !coupe {
                        tracing::warn!("MQTT : coupé ({e})");
                    }
                    (connecte, coupe) = (false, true);
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                }
            },
            _ = r.publier.notified() => false,
            _ = rappel.tick() => true,
            () = fin.notified() => { dernier = true; true }
        };
        if !connecte {
            if dernier { return }
            continue;
        }
        let voulus: BTreeMap<String, Value> = r.tous().iter().filter_map(|x| Some((x.fiche().id, x.message()?))).collect();
        let existants: Vec<String> = r.tous().iter().map(|x| x.fiche().id).collect();
        let (neufs, partis) = a_publier(&avant, &voulus, tout);
        for id in neufs {
            let mut m = voulus[&id].clone();
            m["updated_at"] = json!(maintenant() / 1000);
            if client.try_publish(sujet(&id), QoS::AtLeastOnce, true, m.to_string()).is_err() {
                r.publier.notify_one();
            }
        }
        // « Pas encore su » n'est pas « retiré ».
        for id in partis.iter().filter(|id| !existants.contains(id)) {
            let _ = client.try_publish(sujet(id), QoS::AtLeastOnce, true, "");
        }
        avant = voulus;
        if dernier {
            let _ = client.try_disconnect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seulement_ce_qui_change() {
        let m = |occupe: bool, rssi: i64| json!({"name": "R", "available": true, "values": {"occupied": occupe, "people": 1, "rssi": rssi}});
        let l = |x: Vec<(&str, Value)>| x.into_iter().map(|(k, v)| (k.to_string(), v)).collect::<BTreeMap<_, _>>();
        let avant = l(vec![("a", m(true, -60)), ("b", m(true, -60)), ("c", m(true, -60))]);
        let voulus = l(vec![("a", m(true, -70)), ("b", m(false, -60)), ("d", m(true, -60))]);
        assert_eq!(a_publier(&avant, &voulus, false), (vec!["b".to_string(), "d".into()], vec!["c".to_string()]));
        assert_eq!(a_publier(&avant, &voulus, true).0.len(), 3);
    }
}
