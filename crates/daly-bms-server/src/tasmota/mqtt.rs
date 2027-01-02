//! Subscriber MQTT Tasmota — réception des topics natifs Tasmota.
//!
//! Topics surveillés (wildcards) :
//!   tele/+/SENSOR  → payload JSON avec bloc ENERGY (puissance, énergie, tension, courant)
//!   stat/+/POWER   → payload texte "ON" ou "OFF"
//!   tele/+/STATE   → état complet toutes les 5 min, dont `POWER`
//!   stat/+/RESULT  → réponse à une commande ou à la demande d'état faite à chaque connexion
//!
//! L'état du relais n'est jamais supposé : `stat/+/POWER` n'est émis qu'à une bascule, donc rien ne
//! le donne après un redémarrage du service. Il est demandé (`cmnd/<id>/STATE`, simple lecture).
//!
//! Pour chaque message reçu, le device est identifié par son `tasmota_id`
//! (deuxième segment du topic), puis le snapshot est mis à jour et le
//! callback `on_snapshot` est appelé.

use crate::config::{MqttConfig, TasmotaDeviceConfig};
use super::types::TasmotaSnapshot;
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{info, warn};
use chrono::Local;

/// Topic Venus du nom d'un switch : `N/<portail>/switch/<instance VRM>/SwitchableOutput/0/Settings/
/// CustomName` (déjà relayé du GX par le bridge, `switch/+/SwitchableOutput/#`). dbus-mqtt-venus y
/// place le nom saisi dans la console Venus, qui prévaut sur `name` de la config.
const VENUS_NAME_TOPIC: &str = "N/+/switch/+/SwitchableOutput/0/Settings/CustomName";

/// `Some((instance, Some(nom)))` pour un nom Venus non vide, `Some((instance, None))` pour un
/// nom vide (retour au nom de la config) ; `None` si le topic n'est pas un nom de switch Venus.
fn parse_venus_name(topic: &str, payload: &str) -> Option<(u16, Option<String>)> {
    let p: Vec<&str> = topic.split('/').collect();
    if p.len() != 8 || p[0] != "N" || p[2] != "switch" || p[4..] != ["SwitchableOutput", "0", "Settings", "CustomName"] {
        return None;
    }
    let instance = p[3].parse::<u16>().ok()?;
    let v: serde_json::Value = serde_json::from_str(payload).unwrap_or(serde_json::Value::Null);
    let name = v["value"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    Some((instance, name))
}

/// Relais en marche ? Lu dans `stat/<id>/POWER` (texte), `tele/<id>/STATE` et `stat/<id>/RESULT` (JSON).
fn relais(msg_type: &str, payload: &str) -> Option<bool> {
    let json: serde_json::Value;
    let etat = match msg_type {
        "POWER" => payload,
        "STATE" | "RESULT" => {
            json = serde_json::from_str(payload).ok()?;
            json["POWER"].as_str()?
        }
        _ => return None,
    };
    match etat.trim().to_ascii_uppercase().as_str() {
        "ON" => Some(true),
        "OFF" => Some(false),
        _ => None,
    }
}

/// Avant la première réponse de la prise : en marche seulement si elle débite.
fn en_marche(connu: Option<bool>, puissance_w: f32) -> bool {
    connu.unwrap_or(puissance_w > 0.0)
}

/// Boucle principale d'abonnement MQTT Tasmota.
///
/// Se reconnecte automatiquement après déconnexion (backoff 10 s).
/// Appelle `on_snapshot` pour chaque mesure reçue.
pub async fn run_tasmota_mqtt_loop<F>(
    devices: Vec<TasmotaDeviceConfig>,
    mqtt_cfg: MqttConfig,
    mut on_snapshot: F,
)
where
    F: FnMut(TasmotaSnapshot) + Send + 'static,
{
    if devices.is_empty() {
        return;
    }

    info!(count = devices.len(), host = %mqtt_cfg.host, "Démarrage Tasmota MQTT subscriber");

    // État inter-messages : état relais (POWER) et dernier snapshot énergie (SENSOR)
    let mut power_states:    HashMap<u8, bool>             = HashMap::new();
    let mut energy_cache:    HashMap<u8, TasmotaSnapshot>  = HashMap::new();
    // Noms saisis dans la console Venus (VENUS_NAME_TOPIC, par instance VRM) : prévalent
    // sur `name` de la config → un seul endroit pour renommer une prise.
    let mut venus_names:     HashMap<u8, String>           = HashMap::new();

    loop {
        let mut opts = MqttOptions::new(
            format!("daly-bms-tasmota-{}", uuid::Uuid::new_v4()),
            &mqtt_cfg.host,
            mqtt_cfg.port,
        );
        opts.set_keep_alive(Duration::from_secs(30));

        if let (Some(user), Some(pass)) = (&mqtt_cfg.username, &mqtt_cfg.password) {
            opts.set_credentials(user, pass);
        }

        let (client, mut eventloop) = AsyncClient::new(opts, 128);

        for t in ["tele/+/SENSOR", "tele/+/STATE", "stat/+/POWER", "stat/+/RESULT", VENUS_NAME_TOPIC] {
            if let Err(e) = client.subscribe(t, QoS::AtMostOnce).await {
                warn!("Tasmota MQTT subscribe failed ({t}): {e}");
            }
        }

        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    info!("Tasmota MQTT connecté (broker {}:{})", mqtt_cfg.host, mqtt_cfg.port);
                    // Une bascule a pu passer pendant l'arrêt ou la coupure.
                    for d in &devices {
                        let t = format!("cmnd/{}/STATE", d.tasmota_id);
                        if let Err(e) = client.try_publish(&t, QoS::AtMostOnce, false, "") {
                            warn!("Tasmota : état non demandé ({t}) : {e}");
                        }
                    }
                }

                Ok(Event::Incoming(Incoming::Publish(msg))) => {
                    let topic   = msg.topic.as_str();
                    let payload = match std::str::from_utf8(&msg.payload) {
                        Ok(s) => s,
                        Err(_) => continue,
                    };

                    // Nom saisi dans la console Venus pour un switch (instance VRM = device_instance)
                    if let Some((instance, name)) = parse_venus_name(topic, payload) {
                        let Some(dev) = devices.iter().find(|d| d.device_instance == Some(instance)) else {
                            continue;
                        };
                        let shown = name.unwrap_or_else(|| dev.name.clone());
                        match venus_names.insert(dev.id, shown.clone()) {
                            Some(prev) if prev == shown => continue,
                            _ => info!(id = dev.id, tasmota_id = %dev.tasmota_id, name = %shown, "Nom Tasmota repris de Venus"),
                        }
                        if let Some(snap) = energy_cache.get_mut(&dev.id) {
                            snap.name = shown;
                            on_snapshot(snap.clone());
                        }
                        continue;
                    }

                    // Découper le topic : tele/{device_name}/SENSOR|STATE ou stat/{device_name}/POWER|RESULT
                    let parts: Vec<&str> = topic.split('/').collect();
                    if parts.len() != 3 { continue; }
                    let device_name = parts[1];
                    let msg_type    = parts[2];

                    // Trouver la config du device par son tasmota_id
                    let dev_cfg = match devices.iter().find(|d| d.tasmota_id == device_name) {
                        Some(d) => d,
                        None    => continue,
                    };
                    let id = dev_cfg.id;

                    match msg_type {
                        "POWER" | "STATE" | "RESULT" => {
                            let Some(on) = relais(msg_type, payload) else { continue };
                            let nouveau = power_states.insert(id, on) != Some(on);
                            // Si un snapshot énergie existe déjà, mettre à jour et notifier
                            if let Some(snap) = energy_cache.get_mut(&id).filter(|_| nouveau || msg_type == "POWER") {
                                snap.power_on  = on;
                                snap.timestamp = Local::now();
                                on_snapshot(snap.clone());
                            }
                        }

                        "SENSOR" => {
                            if let Ok(json) = serde_json::from_str::<serde_json::Value>(payload) {
                                let energy   = &json["ENERGY"];
                                let power_w  = energy["Power"].as_f64().unwrap_or(0.0) as f32;
                                let power_on = en_marche(power_states.get(&id).copied(), power_w);

                                let snap = TasmotaSnapshot {
                                    id,
                                    name:                  venus_names.get(&id).cloned().unwrap_or_else(|| dev_cfg.name.clone()),
                                    tasmota_id:            dev_cfg.tasmota_id.clone(),
                                    timestamp:             Local::now(),
                                    power_on,
                                    power_w,
                                    voltage_v:             energy["Voltage"]      .as_f64().unwrap_or(0.0) as f32,
                                    current_a:             energy["Current"]      .as_f64().unwrap_or(0.0) as f32,
                                    apparent_power_va:     energy["ApparentPower"].as_f64().unwrap_or(0.0) as f32,
                                    power_factor:          energy["Factor"]       .as_f64().unwrap_or(0.0) as f32,
                                    energy_today_kwh:      energy["Today"]        .as_f64().unwrap_or(0.0) as f32,
                                    energy_yesterday_kwh:  energy["Yesterday"]    .as_f64().unwrap_or(0.0) as f32,
                                    energy_total_kwh:      energy["Total"]        .as_f64().unwrap_or(0.0) as f32,
                                    rssi:                  json["Wifi"]["RSSI"]   .as_i64().map(|v| v as i32),
                                };
                                energy_cache.insert(id, snap.clone());
                                on_snapshot(snap);
                            }
                        }

                        _ => {}
                    }
                }

                Ok(_) => {}

                Err(e) => {
                    warn!("Tasmota MQTT erreur : {:?}", e);
                    break; // sortir pour reconnecter
                }
            }
        }

        warn!("Tasmota MQTT déconnecté — reconnexion dans 10s");
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

#[cfg(test)]
mod venus_name_tests {
    use super::parse_venus_name;

    #[test]
    fn parses_switch_custom_name_topics() {
        assert_eq!(
            parse_venus_name("N/d81d13b31a8b/switch/68/SwitchableOutput/0/Settings/CustomName", r#"{"value": " Pompe piscine "}"#),
            Some((68, Some("Pompe piscine".to_string())))
        );
        let t = "N/pid/switch/68/SwitchableOutput/0/Settings/CustomName";
        assert_eq!(parse_venus_name(t, r#"{"value": ""}"#), Some((68, None)));
        assert_eq!(parse_venus_name(t, r#"{"value": null}"#), Some((68, None)));
        assert_eq!(parse_venus_name("N/pid/switch/68/SwitchableOutput/0/State", r#"{"value": 1}"#), None);
        assert_eq!(parse_venus_name("tele/tongou_0615D8/SENSOR", "{}"), None);
        assert_eq!(parse_venus_name("N/pid/acload/31/CustomName", r#"{"value": "X"}"#), None);
    }
}

#[cfg(test)]
mod relais_tests {
    use super::{en_marche, relais};

    #[test]
    fn etat_lu_dans_les_trois_messages() {
        assert_eq!(relais("POWER", "ON"), Some(true));
        assert_eq!(relais("POWER", "OFF"), Some(false));
        assert_eq!(relais("STATE", r#"{"Time":"2027-01-02T16:36:23","Uptime":"26T01:56:15","POWER":"OFF","Wifi":{"RSSI":80}}"#), Some(false));
        assert_eq!(relais("RESULT", r#"{"POWER":"ON"}"#), Some(true));
        // Réponse à une autre commande, message vide ou illisible : l'état connu reste.
        for (m, p) in [("RESULT", r#"{"TelePeriod":300}"#), ("POWER", ""), ("STATE", "pas du JSON"), ("SENSOR", r#"{"POWER":"ON"}"#)] {
            assert_eq!(relais(m, p), None, "{m} {p}");
        }
    }

    #[test]
    fn jamais_supposee_allumee() {
        assert!(!en_marche(None, 0.0), "prise muette et sans puissance");
        assert!(en_marche(None, 490.0));
        assert!(en_marche(Some(true), 0.0) && !en_marche(Some(false), 3.0), "l'état lu l'emporte");
    }
}
