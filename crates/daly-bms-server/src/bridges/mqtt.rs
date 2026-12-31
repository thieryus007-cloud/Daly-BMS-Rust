//! Bridge MQTT — publication périodique vers Mosquitto.
//!
//! ## Topics publiés
//!
//! ```text
//! {prefix}/{bms_id}/soc          → "56.4"
//! {prefix}/{bms_id}/voltage      → "52.53"
//! {prefix}/{bms_id}/current      → "-1.60"
//! {prefix}/{bms_id}/power        → "-84.0"
//! {prefix}/{bms_id}/status       → JSON complet
//! {prefix}/{bms_id}/cells        → JSON tensions
//! {prefix}/{bms_id}/alarms       → JSON alarmes
//! {prefix}/{bms_id}/venus        → JSON format dbus-mqtt-battery (si activé)
//! ```

use crate::ats::AtsSnapshot;
use crate::config::MqttConfig;
use crate::console::{ConsoleEvent, EventDevice};
use crate::et112::Et112Snapshot;
use crate::state::{AppState, VenusHeatpump, VenusMppt, VenusSmartShunt, VenusTemperature};
use crate::shelly::ShellyEmSnapshot;
use crate::tasmota::TasmotaSnapshot;
use chrono::Utc;
use daly_bms_core::types::BmsSnapshot;
use rumqttc::{AsyncClient, Event, MqttOptions, Outgoing, Packet, QoS};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::time::{interval, timeout};
use tracing::{debug, error, info, trace, warn};

// =============================================================================
// Paramètres MQTT optimisés pour réduire la rétention mémoire
// =============================================================================

/// QoS pour publications périodiques (données temps-réel).
/// AtMostOnce = 0 élimine la file inflight et réduit drastiquement la pression
/// mémoire côté publisher (pas d'attente de PUBACK, pas de retransmission).
const PUB_QOS: QoS = QoS::AtMostOnce;

/// QoS pour les souscriptions. AtMostOnce suffisant pour les données Venus OS
/// qui sont publiées périodiquement toutes les secondes.
const SUB_QOS: QoS = QoS::AtMostOnce;

/// Capacité interne des channels rumqttc. Réduite de 128 → 64 pour limiter
/// la quantité maximale de messages retenus en mémoire en cas de ralentissement.
const EVENTLOOP_CAP: usize = 64;

/// Démarre la tâche de publication MQTT en arrière-plan.
///
/// `addr_map` : table adresse RS485 → identifiant de topic (ex: 0x28 → "1").
/// Permet d'aligner les topics sur la configuration `dbus-mqttbattery` du NanoPi
/// (santuario/bms/1/venus, santuario/bms/2/venus, …).
/// Si l'adresse n'est pas dans la map, on publie avec l'adresse décimale brute.
pub async fn run_mqtt_bridge(state: AppState, cfg: MqttConfig, addr_map: HashMap<u8, String>) {
    if !cfg.enabled {
        info!("MQTT bridge désactivé (enabled = false)");
        return;
    }

    info!(
        host = %cfg.host,
        port = cfg.port,
        authenticated = cfg.username.is_some() && cfg.password.is_some(),
        "Démarrage MQTT bridge"
    );

    let mut opts = MqttOptions::new(
        format!("daly-bms-{}", uuid::Uuid::new_v4()),
        &cfg.host,
        cfg.port,
    );
    opts.set_keep_alive(Duration::from_secs(30));

    if let (Some(user), Some(pass)) = (&cfg.username, &cfg.password) {
        debug!(username = %user, "MQTT credentials configurés");
        opts.set_credentials(user, pass);
    }

    let (client, mut eventloop) = AsyncClient::new(opts, EVENTLOOP_CAP);

    // Récepteur « mqtt » du routage des alertes : même connexion, topics
    // {base}/alerts/<règle> (docs/alertes.md § 14.8).
    if let Some(engine) = &state.alert_engine {
        engine.set_mqtt(client.clone(), format!("{}/alerts", scalar_base(&cfg)));
    }

    // Spawner la boucle d'événements MQTT (requis pour rumqttc async).
    // Timeout ajouté pour éviter les blocages infinis qui empêcheraient
    // la libération des buffers réseau internes.
    tokio::spawn(async move {
        loop {
            match timeout(Duration::from_secs(60), eventloop.poll()).await {
                Ok(Ok(Event::Incoming(Packet::ConnAck(_)))) => {
                    trace!("MQTT publisher connecté");
                }
                Ok(Ok(Event::Incoming(Packet::PubAck(_)))) => {
                    trace!("MQTT publisher PUBACK reçu");
                }
                Ok(Ok(Event::Outgoing(Outgoing::Publish(_)))) => {
                    trace!("MQTT publisher PUBLISH sortant");
                }
                Ok(Ok(_)) => {}
                Ok(Err(e)) => {
                    warn!("MQTT eventloop erreur : {:?}", e);
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                Err(_) => {
                    warn!("MQTT publisher eventloop timeout (60s) — possible blocage réseau");
                }
            }
        }
    });

    let mut ticker = interval(Duration::from_secs_f64(cfg.publish_interval_sec.max(1.0)));

    loop {
        ticker.tick().await;

        // ── BMS snapshots ─────────────────────────────────────────────────────
        let snapshots = state.latest_snapshots().await;
        for snap in &snapshots {
            let topic_id = addr_map
                .get(&snap.address)
                .cloned()
                .unwrap_or_else(|| snap.address.to_string());
            let topic = format!("{}/bms/{}/venus", cfg.topic_prefix.trim_end_matches('/').rsplit_once('/').map(|(p,_)| p).unwrap_or("santuario"), topic_id);
            let device = match snap.address {
                1 => EventDevice::Bms1,
                2 => EventDevice::Bms2,
                3 => EventDevice::Bms3,
                _ => EventDevice::Bms2,
            };
            if state.console_bus.receiver_count() > 0 {
                state.console_bus.emit(ConsoleEvent::mqtt_out(device, &topic, json!({
                    "Soc": snap.soc,
                    "Voltage": snap.dc.voltage,
                    "Current": snap.dc.current,
                })));
            }
            if let Err(e) = publish_snapshot(&client, &cfg, snap, &topic_id).await {
                error!("MQTT publish BMS erreur : {:?}", e);
            }
        }

        // ── ET112 snapshots → topic {service_type}/{mqtt_index}/venus ──────
        let et112_snaps = state.et112_latest_all().await;
        for snap in &et112_snaps {
            // Résoudre le mqtt_index, position et service_type depuis la config
            let dev_cfg = state.config.et112.devices
                .iter()
                .find(|d| d.parsed_address() == snap.address);
            let idx          = dev_cfg.and_then(|d| d.mqtt_index).unwrap_or(snap.address);
            let position     = dev_cfg.map(|d| d.position).unwrap_or(1);
            let service_type = dev_cfg.map(|d| d.service_type.as_str()).unwrap_or("pvinverter");
            if let Err(e) = publish_et112_snapshot(&client, &cfg, snap, idx, position, service_type).await {
                error!("MQTT publish ET112 erreur : {:?}", e);
            }
            // Topics scalaires dédiés (dashboards externes type Dashboard Studio).
            publish_et112_scalars(&client, &cfg, snap).await;
        }

        // ── Irradiance PRALRAN → santuario/irradiance/raw ────────────────────
        // Même topic que l'ancien irradiance_reader.py → Node-RED inchangé.
        // Mesure périmée (capteur muet, bus RS485 indisponible) : plus republiée.
        if let Some(snap) = state.fresh_irradiance().await {
            if let Err(e) = publish_irradiance(&client, &cfg, snap.irradiance_wm2).await {
                error!("MQTT publish irradiance erreur : {:?}", e);
            }
        }

        // ── ATS CHINT → santuario/switch/{idx}/venus ──────────────────────
        if let Some(ats_snap) = state.ats_latest().await {
            if let Some(ats_cfg) = state.config.ats.as_ref() {
                if ats_cfg.enabled {
                    if let Err(e) = publish_ats_snapshot(&client, &cfg, &ats_snap, ats_cfg.mqtt_index).await {
                        error!("MQTT publish ATS erreur : {:?}", e);
                    }
                    publish_ats_scalars(&client, &cfg, &ats_snap).await;
                }
            }
        }

        // ── Tasmota → forward Venus OS switch/acload si mqtt_index défini ──
        let tasmota_snaps = state.tasmota_latest_all().await;
        for snap in &tasmota_snaps {
            // Topics scalaires dédiés (puissance/état par prise Tongou).
            publish_tasmota_scalars(&client, &cfg, snap).await;
            let dev_cfg = state.config.tasmota.devices
                .iter()
                .find(|d| d.id == snap.id);
            if let Some(dev) = dev_cfg {
                if let Some(idx) = dev.mqtt_index {
                    let svc = dev.service_type.as_str();
                    if let Err(e) = publish_tasmota_snapshot(&client, &cfg, snap, idx, svc).await {
                        error!("MQTT publish Tasmota erreur : {:?}", e);
                    }
                }
            }
        }

        // ── Shelly Pro 2PM → topics scalaires (le Shelly ne publie qu'au changement) ──
        for snap in &state.shelly_latest_all().await {
            publish_shelly_scalars(&client, &cfg, snap).await;
        }
    }
}

/// Publie la valeur d'irradiance sur `santuario/irradiance/raw` (retain=true).
///
/// Même format que l'ancien `irradiance_reader.py` — entier W/m² en string.
async fn publish_irradiance(
    client: &AsyncClient,
    cfg: &MqttConfig,
    irradiance_wm2: f32,
) -> anyhow::Result<()> {
    let base = cfg.topic_prefix
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .unwrap_or("santuario");
    let topic = format!("{}/irradiance/raw", base);
    let payload = format!("{:.0}", irradiance_wm2);
    client
        .publish(&topic, PUB_QOS, true, payload)
        .await?;
    Ok(())
}

// =============================================================================
// Topics scalaires (une valeur numérique par topic, retain=true)
// -----------------------------------------------------------------------------
// Destinés aux tableaux de bord externes (Dashboard Studio, etc.) qui lient un
// topic = un nombre, SANS extraction de champ JSON. Complètent les payloads
// `.../venus` (JSON) sans les modifier.
// =============================================================================

/// Racine des topics (préfixe sans le dernier segment, ex: "santuario").
fn scalar_base(cfg: &MqttConfig) -> &str {
    cfg.topic_prefix.rsplit_once('/').map(|(p, _)| p).unwrap_or("santuario")
}

/// Publie une valeur scalaire (nombre nu) en retain.
async fn pub_scalar(client: &AsyncClient, topic: String, value: String) {
    if let Err(e) = client.publish(topic, PUB_QOS, true, value).await {
        warn!("MQTT publish scalaire échoué : {e}");
    }
}

/// ET112 → `{base}/et112/{addr}/{champ}` (inclut fréquence + puissance apparente,
/// absentes du payload Venus).
async fn publish_et112_scalars(client: &AsyncClient, cfg: &MqttConfig, snap: &Et112Snapshot) {
    let base = scalar_base(cfg);
    let a = snap.address;
    pub_scalar(client, format!("{base}/et112/{a}/power"),          format!("{:.1}", snap.power_w)).await;
    pub_scalar(client, format!("{base}/et112/{a}/voltage"),        format!("{:.1}", snap.voltage_v)).await;
    pub_scalar(client, format!("{base}/et112/{a}/current"),        format!("{:.2}", snap.current_a)).await;
    pub_scalar(client, format!("{base}/et112/{a}/apparent_power"), format!("{:.1}", snap.apparent_power_va)).await;
    pub_scalar(client, format!("{base}/et112/{a}/frequency"),      format!("{:.2}", snap.frequency_hz)).await;
    pub_scalar(client, format!("{base}/et112/{a}/energy_import"),  format!("{:.3}", snap.energy_import_kwh())).await;
    pub_scalar(client, format!("{base}/et112/{a}/energy_export"),  format!("{:.3}", snap.energy_export_kwh())).await;
}

/// Tasmota/Tongou → `{base}/tasmota/{tasmota_id}/{champ}` (état relais en 0/1).
async fn publish_tasmota_scalars(client: &AsyncClient, cfg: &MqttConfig, snap: &TasmotaSnapshot) {
    let base = scalar_base(cfg);
    let id = &snap.tasmota_id;
    pub_scalar(client, format!("{base}/tasmota/{id}/power"),        format!("{:.1}", snap.power_w)).await;
    pub_scalar(client, format!("{base}/tasmota/{id}/state"),        (if snap.power_on { 1 } else { 0 }).to_string()).await;
    pub_scalar(client, format!("{base}/tasmota/{id}/voltage"),      format!("{:.1}", snap.voltage_v)).await;
    pub_scalar(client, format!("{base}/tasmota/{id}/current"),      format!("{:.2}", snap.current_a)).await;
    pub_scalar(client, format!("{base}/tasmota/{id}/energy_today"), format!("{:.3}", snap.energy_today_kwh)).await;
}

/// Shelly Pro 2PM → `{base}/shelly/{id}/{power|voltage}` et, par canal,
/// `{base}/shelly/{id}/ch{0|1}/{power|current|state|energy}` (relais 0/1, énergie en kWh).
/// Tension non mesurée : message vide, qui efface la valeur retenue.
async fn publish_shelly_scalars(client: &AsyncClient, cfg: &MqttConfig, snap: &ShellyEmSnapshot) {
    let base = scalar_base(cfg);
    let id = snap.id;
    pub_scalar(client, format!("{base}/shelly/{id}/power"),   format!("{:.1}", snap.total_power_w)).await;
    pub_scalar(client, format!("{base}/shelly/{id}/voltage"), snap.channel_0.voltage_v.map_or(String::new(), |v| format!("{v:.1}"))).await;
    for (n, ch) in [(0, &snap.channel_0), (1, &snap.channel_1)] {
        pub_scalar(client, format!("{base}/shelly/{id}/ch{n}/power"),   format!("{:.1}", ch.power_w)).await;
        pub_scalar(client, format!("{base}/shelly/{id}/ch{n}/current"), format!("{:.2}", ch.current_a)).await;
        pub_scalar(client, format!("{base}/shelly/{id}/ch{n}/state"),   (if ch.output { 1 } else { 0 }).to_string()).await;
        pub_scalar(client, format!("{base}/shelly/{id}/ch{n}/energy"),  format!("{:.3}", ch.energy_wh / 1000.0)).await;
    }
}

/// ATS CHINT → `{base}/ats/{source|mode}` (source active 0/1/2, mode auto=1/manuel=0).
async fn publish_ats_scalars(client: &AsyncClient, cfg: &MqttConfig, snap: &AtsSnapshot) {
    let base = scalar_base(cfg);
    let source = if snap.sw2_closed { 2 } else if snap.sw1_closed { 1 } else { 0 };
    pub_scalar(client, format!("{base}/ats/source"), source.to_string()).await;
    pub_scalar(client, format!("{base}/ats/mode"),   (if snap.sw_mode { 1 } else { 0 }).to_string()).await;
}

/// Publie un snapshot ET112 sur le topic `santuario/{service_type}/{idx}/venus`.
///
/// service_type = "pvinverter" → topic pvinverter/{idx}/venus  (PvinverterPayload)
/// service_type = "grid"       → topic grid/{idx}/venus        (GridPayload → com.victronenergy.grid)
/// service_type = "acload"     → topic grid/{idx}/venus        (GridPayload → com.victronenergy.acload)
/// service_type = "heatpump"   → topic heatpump/{idx}/venus    (HeatpumpPayload)
async fn publish_et112_snapshot(
    client: &AsyncClient,
    cfg: &MqttConfig,
    snap: &Et112Snapshot,
    mqtt_index: u8,
    position: u8,
    service_type: &str,
) -> anyhow::Result<()> {
    let base = cfg.topic_prefix
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .unwrap_or("santuario");

    let topic_prefix = match service_type {
        "grid" | "acload" => "grid",   // → com.victronenergy.grid / acload (selon service_type côté NanoPi)
        "heatpump"        => "heatpump",
        _                 => "pvinverter",
    };
    let topic = format!("{}/{}/{}/venus", base, topic_prefix, mqtt_index);

    let payload = if service_type == "heatpump" {
        // HeatpumpPayload — l'ET112 mesure la consommation AC de la PAC
        json!({
            "Ac": {
                "Power":  snap.power_w,
                "Energy": { "Forward": snap.energy_import_kwh() }
            },
            "Position":    position,   // 1=AC Output
            "State":       0,          // 0=Off/unknown (l'ET112 ne connaît pas l'état)
            "ProductName": snap.name,
            "CustomName":  snap.name,
        })
    } else {
        // PvinverterPayload / GridPayload — format complet L1
        json!({
            "Ac": {
                "L1": {
                    "Voltage": snap.voltage_v,
                    "Current": snap.current_a,
                    "Power":   snap.power_w,
                    "Energy": {
                        "Forward": snap.energy_import_kwh(),
                        "Reverse": snap.energy_export_kwh()
                    }
                },
                "Power":  snap.power_w,
                "Energy": {
                    "Forward": snap.energy_import_kwh(),
                    "Reverse": snap.energy_export_kwh()
                }
            },
            "StatusCode":           7,   // Running
            "ErrorCode":            0,   // No Error
            "Position":             position,
            "IsGenericEnergyMeter": 1,
            "ProductName":          snap.name,
            "CustomName":           snap.name,
        })
    };

    client
        .publish(&topic, PUB_QOS, true, serde_json::to_vec(&payload)?)
        .await?;

    Ok(())
}

/// Publie l'état de l'ATS sur `santuario/switch/{idx}/venus` (retain=true).
///
/// Format compatible SwitchPayload de dbus-mqtt-venus :
/// ```json
/// { "State": 1, "Position": 0, "ProductName": "ATS CHINT", "CustomName": "..." }
/// ```
///
/// Mapping :
/// - Position : 0=AC1/Réseau, 1=AC2/Onduleur
/// - State    : 0=inactive, 1=active, 2=alerted (défaut)
async fn publish_ats_snapshot(
    client:     &AsyncClient,
    cfg:        &MqttConfig,
    snap:       &AtsSnapshot,
    mqtt_index: u8,
) -> anyhow::Result<()> {
    let base = cfg.topic_prefix
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .unwrap_or("santuario");

    let topic = format!("{}/switch/{}/venus", base, mqtt_index);

    let position = snap.active_source.venus_position();
    let state_val = snap.active_source.venus_state(&snap.fault);

    let payload = json!({
        "Position":    position,
        "State":       state_val,
        "ProductName": snap.name,
        "CustomName":  snap.name,
    });

    client
        .publish(&topic, PUB_QOS, true, serde_json::to_vec(&payload)?)
        .await?;

    Ok(())
}

/// Publie un snapshot Tasmota vers Venus OS.
///
/// service_type = "switch" → topic `santuario/switch/{idx}/venus`  (SwitchPayload)
/// service_type = "acload" → topic `santuario/grid/{idx}/venus`    (GridPayload)
async fn publish_tasmota_snapshot(
    client: &AsyncClient,
    cfg: &MqttConfig,
    snap: &TasmotaSnapshot,
    mqtt_index: u8,
    service_type: &str,
) -> anyhow::Result<()> {
    let base = cfg.topic_prefix
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .unwrap_or("santuario");

    let (topic_prefix, payload) = if service_type == "acload" {
        let topic = format!("{}/grid/{}/venus", base, mqtt_index);
        let p = json!({
            "Ac/L1/Power":   snap.power_w,
            "Ac/L1/Voltage": snap.voltage_v,
            "Ac/L1/Current": snap.current_a,
            "ProductName":   snap.name,
            "CustomName":    snap.name,
        });
        (topic, p)
    } else {
        // switch (défaut)
        let topic = format!("{}/switch/{}/venus", base, mqtt_index);
        let p = json!({
            "State":       if snap.power_on { 1 } else { 0 },
            "Position":    1,
            "ProductName": snap.name,
            "CustomName":  snap.name,
        });
        (topic, p)
    };

    client
        .publish(&topic_prefix, PUB_QOS, true, serde_json::to_vec(&payload)?)
        .await?;

    Ok(())
}

/// Publie un snapshot complet sur tous les topics d'un BMS.
///
/// `topic_id` : identifiant résolu (ex: "1" pour 0x28, "2" pour 0x29).
async fn publish_snapshot(
    client: &AsyncClient,
    cfg: &MqttConfig,
    snap: &BmsSnapshot,
    topic_id: &str,
) -> anyhow::Result<()> {
    let prefix = format!("{}/{}", cfg.topic_prefix, topic_id);

    // Scalaires
    publish_str(client, &format!("{}/soc",     prefix), &format!("{:.1}", snap.soc)).await;
    publish_str(client, &format!("{}/voltage", prefix), &format!("{:.2}", snap.dc.voltage)).await;
    publish_str(client, &format!("{}/current", prefix), &format!("{:.1}", snap.dc.current)).await;
    publish_str(client, &format!("{}/power",   prefix), &format!("{:.1}", snap.dc.power)).await;
    publish_str(client, &format!("{}/temperature", prefix), &format!("{:.1}", snap.dc.temperature)).await;

    // JSON status complet
    let status_json = serde_json::to_string(snap)?;
    client
        .publish(format!("{}/status", prefix), PUB_QOS, true, status_json)
        .await?;

    // JSON cellules
    let cells_json = serde_json::to_string(&snap.voltages)?;
    client
        .publish(format!("{}/cells", prefix), PUB_QOS, false, cells_json)
        .await?;

    // JSON alarmes
    let alarms_json = serde_json::to_string(&snap.alarms)?;
    client
        .publish(format!("{}/alarms", prefix), PUB_QOS, false, alarms_json)
        .await?;

    // Format Venus OS (dbus-mqtt-battery)
    let venus_payload = build_venus_payload(snap);
    let venus_json = serde_json::to_string(&venus_payload)?;
    client
        .publish(format!("{}/venus", prefix), PUB_QOS, true, venus_json)
        .await?;

    Ok(())
}

async fn publish_str(client: &AsyncClient, topic: &str, value: &str) {
    if let Err(e) = client
        .publish(topic, PUB_QOS, false, value.to_string())
        .await
    {
        warn!("MQTT publish failed on {topic}: {e}");
    }
}

/// Extrait le numéro entier d'un identifiant de cellule ("C3" → 3, "Cell3" → 3).
fn cell_id_to_int(id: &str) -> u32 {
    id.trim_start_matches("Cell")
      .trim_start_matches('C')
      .parse()
      .unwrap_or(0)
}

/// Construit le payload au format dbus-mqtt-battery (Venus OS).
///
/// Compatible avec https://github.com/mr-manuel/venus-os_dbus-mqtt-battery
///
/// IMPORTANT : seuls les champs reconnus par dbus-mqtt-battery sont inclus.
/// Les champs inconnus (Voltages/sum, Balances, TimeToSoC, Soh, Heating) provoquent
/// une exception Python dans le callback MQTT → first_data_received reste False → timeout.
fn build_venus_payload(snap: &BmsSnapshot) -> serde_json::Value {
    json!({
        "Dc": {
            "Power":       snap.dc.power,
            "Voltage":     snap.dc.voltage,
            "Current":     snap.dc.current,
            "Temperature": snap.dc.temperature,
        },
        "InstalledCapacity":  snap.installed_capacity,
        "ConsumedAmphours":   snap.consumed_amphours,
        "Capacity":           snap.bms_reported_capacity_ah,
        "Soc":                snap.soc,
        "TimeToGo":           snap.time_to_go,
        "Balancing":          snap.balancing,
        "SystemSwitch":       snap.system_switch,
        "Alarms": {
            "LowVoltage":             snap.alarms.low_voltage,
            "HighVoltage":            snap.alarms.high_voltage,
            "LowSoc":                 snap.alarms.low_soc,
            "HighChargeCurrent":      snap.alarms.high_charge_current,
            "HighDischargeCurrent":   snap.alarms.high_discharge_current,
            "HighCurrent":            snap.alarms.high_current,
            "CellImbalance":          snap.alarms.cell_imbalance,
            "HighChargeTemperature":  snap.alarms.high_charge_temperature,
            "LowChargeTemperature":   snap.alarms.low_charge_temperature,
            "LowCellVoltage":         snap.alarms.low_cell_voltage,
            "LowTemperature":         snap.alarms.low_temperature,
            "HighTemperature":        snap.alarms.high_temperature,
            "FuseBlown":              snap.alarms.fuse_blown,
        },
        "System": {
            // Entiers 1-based requis par dbus-mqtt-battery
            "MinVoltageCellId":               cell_id_to_int(&snap.system.min_voltage_cell_id),
            "MinCellVoltage":                 snap.system.min_cell_voltage,
            "MaxVoltageCellId":               cell_id_to_int(&snap.system.max_voltage_cell_id),
            "MaxCellVoltage":                 snap.system.max_cell_voltage,
            "MinTemperatureCellId":           cell_id_to_int(&snap.system.min_temperature_cell_id),
            "MinCellTemperature":             snap.system.min_cell_temperature,
            "MaxTemperatureCellId":           cell_id_to_int(&snap.system.max_temperature_cell_id),
            "MaxCellTemperature":             snap.system.max_cell_temperature,
            "NrOfCellsPerBattery":            snap.system.nr_of_cells_per_battery,
            "NrOfModulesOnline":              snap.system.nr_of_modules_online,
            "NrOfModulesOffline":             snap.system.nr_of_modules_offline,
            "NrOfModulesBlockingCharge":      snap.system.nr_of_modules_blocking_charge,
            "NrOfModulesBlockingDischarge":   snap.system.nr_of_modules_blocking_discharge,
        },
        // AllowToCharge / AllowToDischarge volontairement figés à 1 :
        // on ne veut pas que Venus OS (systemcalc) transmette ces signaux aux MPPT.
        "Io": {
            "AllowToCharge":    1,
            "AllowToDischarge": 1,
            "AllowToBalance":   snap.io.allow_to_balance,
            "ExternalRelay":    snap.io.external_relay,
        },
    })
}

// =============================================================================
// MQTT Subscriber — Réception des données Venus OS
// =============================================================================

/// Démarre un abonnement MQTT pour recevoir les données Venus OS.
///
/// Cette tâche écoute les topics :
/// - `santuario/meteo/venus` → MPPT SolarCharger (puissance, production kWh)
/// - `santuario/heat/*/venus` → Capteurs de température
/// - `santuario/heatpump/*/venus` → PAC/Chauffe-eau (optionnel)
/// - `santuario/system/venus` → SmartShunt (SOC, tension, courant)
pub async fn start_venus_mqtt_subscriber(state: AppState, cfg: MqttConfig) {
    if !cfg.enabled {
        return;
    }

    let mut opts = MqttOptions::new(
        format!("daly-bms-venus-sub-{}", uuid::Uuid::new_v4()),
        &cfg.host,
        cfg.port,
    );
    opts.set_keep_alive(Duration::from_secs(30));

    if let (Some(user), Some(pass)) = (&cfg.username, &cfg.password) {
        opts.set_credentials(user, pass);
    }

    let (client, mut eventloop) = AsyncClient::new(opts, EVENTLOOP_CAP);

    // S'abonner aux topics Venus OS — QoS 0 pour éviter la rétention inflight
    let topics = vec![
        ("santuario/meteo/venus", SUB_QOS),
        ("santuario/inverter/venus", SUB_QOS),
        ("santuario/inverter_rs/venus", SUB_QOS),
        ("santuario/heat/+/venus", SUB_QOS),
        ("santuario/heatpump/+/venus", SUB_QOS),
        ("santuario/system/venus", SUB_QOS),
        ("santuario/em/metrics", SUB_QOS),
        ("santuario/em/water_heater", SUB_QOS),
        ("santuario/em/solar", SUB_QOS),
        // Clims Toshiba (firmware ESP32) : état (→ séries redb toshiba_ac_*),
        // disponibilité, identité firmware, statut OTA (→ page /dashboard/toshiba).
        ("santuario/toshiba/#", SUB_QOS),
        // Règles des clims (energy-manager) : config + statut retenus.
        ("santuario/toshiba_rules/#", SUB_QOS),
    ];
    // Relais BLE ESPHome et appareils BTHome (passerelle ble-gateway) → page /dashboard/ble.
    let topics: Vec<(String, QoS)> = topics
        .into_iter()
        .map(|(t, q)| (t.to_string(), q))
        .chain(crate::ble::subscriptions().into_iter().map(|t| (t, SUB_QOS)))
        // Appareils Matter et OTBR (passerelle matter-gateway) → page /dashboard/matter.
        .chain(crate::matter::subscriptions().into_iter().map(|t| (t, SUB_QOS)))
        .collect();

    for (topic, qos) in &topics {
        if let Err(e) = client.subscribe(topic.as_str(), *qos).await {
            warn!("MQTT subscribe erreur pour {}: {:?}", topic, e);
        } else {
            debug!("MQTT abonné à {}", topic);
        }
    }

    // Boucle de réception avec timeout pour éviter les blocages infinis
    loop {
        match timeout(Duration::from_secs(60), eventloop.poll()).await {
            Ok(Ok(Event::Incoming(Packet::ConnAck(_)))) => {
                info!("MQTT Venus connecté/reconnecté — réabonnement aux topics");
                if state.console_bus.receiver_count() > 0 {
                    state.console_bus.emit(ConsoleEvent::system("MQTT Venus", "Connecté/reconnecté — réabonnement aux topics"));
                }
                for (topic, qos) in &topics {
                    if let Err(e) = client.subscribe(topic.as_str(), *qos).await {
                        warn!("MQTT re-subscribe erreur pour {}: {:?}", topic, e);
                    }
                }
            }
            Ok(Ok(Event::Incoming(Packet::Publish(p)))) => {
                let topic = &p.topic;
                let payload_str = std::str::from_utf8(&p.payload).unwrap_or("");
                debug!("MQTT reçu {} = {}", topic, payload_str);

                // Relais BLE et appareils BTHome : registre de la page /dashboard/ble
                // (mesures texte des relais ESPHome, non JSON).
                if topic.starts_with(crate::ble::RELAY_PREFIX) || topic.starts_with(crate::ble::GATEWAY_PREFIX) {
                    crate::ble::apply_message(&mut *state.ble.write().await, topic, &p.payload, p.retain);
                    continue;
                }
                // Appareils Matter, OTBR et appuis de boutons : registre de la page /dashboard/matter.
                if topic.starts_with(crate::matter::PREFIX) {
                    crate::matter::apply_message(&mut *state.matter.write().await, topic, &p.payload, p.retain);
                    if let Some(h) = &state.matter_history {
                        h.on_message(topic, &p.payload, p.retain);
                    }
                    continue;
                }
                // Clims Toshiba : registre des unités (y compris les messages
                // texte, ex. availability "online", non JSON).
                if topic.starts_with(crate::toshiba::TOPIC_PREFIX) {
                    crate::toshiba::apply_message(&mut *state.toshiba.write().await, topic, &p.payload);
                } else if topic.starts_with(crate::toshiba_rules::PREFIX) {
                    crate::toshiba_rules::apply_message(&mut *state.toshiba_rules.write().await, topic, &p.payload);
                    if let (Some(zone), Some(store)) = (topic.strip_prefix(crate::toshiba_rules::ROOM_PREFIX), state.metrics_store()) {
                        if let Some(t) = crate::toshiba_rules::room_temp(&p.payload).filter(|_| crate::toshiba::valid_node(zone)) {
                            crate::redb_writes::write_toshiba_room_temp(&store.writer(), &state.redb_rl, zone, t);
                        }
                    }
                    continue;
                }

                // Parser directement depuis les bytes sans allocation UTF-8 intermédiaire
                if let Ok(json) = serde_json::from_slice::<Value>(&p.payload) {
                    // Console MQTT IN — device inferred from topic.
                    // Skip si pas d'abonné : évite un clone() complet du JSON
                    // (peut être lourd) à chaque message MQTT entrant.
                    if state.console_bus.receiver_count() > 0 {
                        let ev_device = if topic.contains("/meteo/") {
                            EventDevice::Solar
                        } else if topic.contains("/inverter/") || topic.contains("/inverter_rs/") {
                            EventDevice::Inverter
                        } else if topic.contains("/system/") {
                            EventDevice::SmartShunt
                        } else if topic.contains("/heatpump/") {
                            EventDevice::WaterHeater
                        } else {
                            EventDevice::Venus
                        };
                        state.console_bus.emit(ConsoleEvent::mqtt_in(ev_device, topic, json.clone()));
                    }

                    if topic == "santuario/meteo/venus" {
                        handle_meteo_topic(&state, &json).await;
                    } else if topic.starts_with("santuario/heat/") && topic.ends_with("/venus") {
                        handle_temperature_topic(&state, &json).await;
                    } else if topic.starts_with("santuario/heatpump/") && topic.ends_with("/venus") {
                        handle_heatpump_topic(&state, topic, &json).await;
                    } else if topic == "santuario/system/venus" {
                        handle_system_topic(&state, &json).await;
                    } else if topic == "santuario/inverter/venus" {
                        handle_inverter_topic(&state, &json).await;
                    } else if topic == "santuario/inverter_rs/venus" {
                        state.on_venus_inverter_rs(parse_inverter_rs(&json)).await;
                    } else if topic == "santuario/em/metrics" {
                        handle_em_metrics_topic(&state, &json);
                    } else if topic == "santuario/em/water_heater" {
                        handle_wh_metrics_topic(&state, &json);
                    } else if topic == "santuario/em/solar" {
                        handle_em_solar_topic(&state, &json).await;
                    } else if topic.starts_with("santuario/toshiba/") && topic.ends_with("/state") {
                        handle_toshiba_state_topic(&state, topic, &json);
                    } else if topic.starts_with("santuario/toshiba/") && topic.ends_with("/net") {
                        handle_toshiba_net_topic(&state, topic, &json);
                    }
                }
            }
            Ok(Ok(Event::Outgoing(_))) => {
                // Ignorer les ACK d'envoi
            }
            Ok(Ok(_)) => {
                // Autres variants Event::Incoming (PingResp, SubAck, etc.) — non actionnables
            }
            Ok(Err(e)) => {
                warn!("MQTT Venus eventloop erreur (reconnexion dans 5s) : {:?}", e);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Err(_) => {
                warn!("MQTT Venus eventloop timeout (60s) — possible blocage réseau");
            }
        }
    }
}

/// Traite le topic `santuario/meteo/venus`
///
/// Payload format v1 (legacy) : { "Irradiance": 750, "TodaysYield": 12.5, "MpptPower": 2500 }
/// Payload format v2 (étendu) : { ..., "Mppts": [
///   { "Instance": 273, "State": "Float", "PvVoltage": 72.5, "DcCurrent": 12.3, "Power": 1250, "YieldToday": 8.5 },
///   { "Instance": 289, ... }
/// ] }
async fn handle_meteo_topic(state: &AppState, json: &Value) {
    let irradiance = json.get("Irradiance").and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(0.0);
    let yield_kwh  = json.get("TodaysYield").and_then(|v| v.as_f64()).map(|v| v as f32);
    let mppt_power = json.get("MpptPower").and_then(|v| v.as_f64()).map(|v| v as f32);
    if state.console_bus.receiver_count() > 0 {
        state.console_bus.emit(ConsoleEvent::state(EventDevice::Solar, "Solaire/MPPT update", json!({
            "irradiance_wm2": irradiance,
            "yield_today_kwh": yield_kwh,
            "mppt_power_w": mppt_power,
        })));
    }

    // Format v2 : tableau Mppts avec données individuelles par chargeur.
    // On remplace toute la map en une seule opération pour purger les entrées
    // orphelines (ex : MPPT qui n'est plus connecté disparaît du message).
    if let Some(arr) = json.get("Mppts").and_then(|v| v.as_array()) {
        let mut new_mppts = Vec::with_capacity(arr.len());
        for item in arr {
            let instance = item.get("Instance").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let name     = format!("MPPT-{}", instance);
            // State comes as integer from energy-manager; fall back to string for legacy sources.
            let state_str = item.get("State").and_then(|v| {
                if let Some(i) = v.as_i64() {
                    Some(match i {
                        0  => "Off".to_string(),
                        1  => "Low power".to_string(),
                        2  => "Fault".to_string(),
                        3  => "Bulk".to_string(),
                        4  => "Absorption".to_string(),
                        5  => "Float".to_string(),
                        6  => "Storage".to_string(),
                        7  => "Equalize".to_string(),
                        8  => "Passthru".to_string(),
                        9  => "Inverting".to_string(),
                        10 => "Power assist".to_string(),
                        11 => "Power supply".to_string(),
                        _  => format!("State {}", i),
                    })
                } else {
                    v.as_str().map(|s| s.to_string())
                }
            });
            let pv_v     = item.get("PvVoltage").and_then(|v| v.as_f64()).map(|v| v as f32);
            let dc_i     = item.get("DcCurrent").and_then(|v| v.as_f64()).map(|v| v as f32);
            let power    = item.get("Power").and_then(|v| v.as_f64()).map(|v| v as f32);
            let yield_t  = item.get("YieldToday").and_then(|v| v.as_f64()).map(|v| v as f32);
            let max_pw   = item.get("MaxPowerToday").and_then(|v| v.as_f64()).map(|v| v as f32);
            new_mppts.push(VenusMppt {
                instance,
                name,
                power_w: power,
                yield_today_kwh: yield_t,
                max_power_today_w: max_pw,
                state: state_str,
                pv_voltage_v: pv_v,
                dc_current_a: dc_i,
                timestamp: Utc::now(),
            });
        }
        // Sync mppt_yield_kwh with the sum from all chargers.
        // Distinguish "no data" (no MPPT reported yield_today_kwh) from "zero yield"
        // (fields present but sum is 0 — e.g., immediately after midnight reset).
        // The previous `> 0.0` guard kept yesterday's cached value across midnight.
        let has_yield_data = new_mppts.iter().any(|m| m.yield_today_kwh.is_some());
        let total_yield: f32 = new_mppts.iter().filter_map(|m| m.yield_today_kwh).sum();
        state.on_venus_mppts_replace(new_mppts).await;
        if has_yield_data {
            *state.mppt_yield_kwh.write().await = total_yield;
        }
        return; // format v2 traité, pas de fallback nécessaire
    }

    // Format v1 (legacy) : un seul MPPT agrégé
    if let Some(yield_kwh) = yield_kwh {
        let mppt = VenusMppt {
            instance: 0,
            name: "MPPT SolarCharger".to_string(),
            power_w: mppt_power.or(if irradiance > 0.0 { Some(irradiance) } else { None }),
            yield_today_kwh: Some(yield_kwh),
            max_power_today_w: None,
            state: None,
            pv_voltage_v: None,
            dc_current_a: None,
            timestamp: Utc::now(),
        };
        state.on_venus_mppt(mppt).await;
    }
}

/// Traite les topics `santuario/heat/*/venus`
/// Payload : { "Temperature": 15.3, "TemperatureType": 4, "Humidity": 65 }
async fn handle_temperature_topic(state: &AppState, json: &Value) {
    if let Some(temp_c) = json.get("Temperature").and_then(|v| v.as_f64()).map(|v| v as f32) {
        let instance = json
            .get("DeviceInstance")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;

        let humidity = json.get("Humidity").and_then(|v| v.as_f64()).map(|v| v as f32);
        let pressure = json.get("Pressure").and_then(|v| v.as_f64()).map(|v| v as f32);

        let temp_type = json
            .get("TemperatureType")
            .and_then(|v| v.as_u64())
            .and_then(|t| match t {
                0 => Some("Battery"),
                1 => Some("Fridge"),
                2 => Some("Generic"),
                3 => Some("Room"),
                4 => Some("Outdoor"),
                5 => Some("WaterHeater"),
                6 => Some("Freezer"),
                _ => None,
            })
            .unwrap_or("Generic")
            .to_string();

        let temp = VenusTemperature {
            instance,
            name: format!("Temperature {}", instance),
            temp_c: Some(temp_c),
            humidity_percent: humidity,
            pressure_mbar: pressure,
            temp_type,
            connected: true,
            timestamp: Utc::now(),
        };

        state.on_venus_temperature(temp).await;
    }
}

/// Traite le topic `santuario/system/venus`
///
/// Payload energy-manager : { "Soc":75.2, "Voltage":48.3, "Current":5.5, "Power":266.0,
///   "State":2, "TimeToGo":3600, "ChargedTodayKwh":5.2, "DischargedTodayKwh":2.1,
///   "AhChargedToday":108.0, "AhDischargedToday":43.0 }
async fn handle_system_topic(state: &AppState, json: &Value) {
    if let Some(soc) = json.get("Soc").and_then(|v| v.as_f64()).map(|v| v as f32) {
        let voltage    = json.get("Voltage").and_then(|v| v.as_f64()).map(|v| v as f32);
        let current    = json.get("Current").and_then(|v| v.as_f64()).map(|v| v as f32);
        let power      = json.get("Power").and_then(|v| v.as_f64()).map(|v| v as f32);
        // ChargedTodayKwh / DischargedTodayKwh — publiés par energy-manager en kWh
        let energy_in  = json.get("ChargedTodayKwh").and_then(|v| v.as_f64()).map(|v| v as f32);
        let energy_out = json.get("DischargedTodayKwh").and_then(|v| v.as_f64()).map(|v| v as f32);

        // State : entier Victron → libellé
        let state_str = json.get("State").and_then(|v| v.as_u64()).map(|s| match s {
            0 => "Idle".to_string(),
            1 => "Charging".to_string(),
            2 => "Discharging".to_string(),
            _ => format!("State {}", s),
        });

        // TimeToGo : secondes → minutes (None si absent ou ≥ 864000 s = 10 j → "∞")
        let time_to_go_min = json.get("TimeToGo")
            .and_then(|v| v.as_f64())
            .map(|secs| secs as f32 / 60.0)
            .filter(|&m| m < 14400.0); // > 10 jours → ignorer (= en charge)

        // Ah values computed by energy-manager; fall back to local integration when absent.
        let ah_charged    = json.get("AhChargedToday").and_then(|v| v.as_f64()).map(|v| v as f32);
        let ah_discharged = json.get("AhDischargedToday").and_then(|v| v.as_f64()).map(|v| v as f32);

        let shunt = VenusSmartShunt {
            soc_percent: Some(soc),
            voltage_v: voltage,
            current_a: current,
            power_w: power,
            energy_in_kwh: energy_in,   // déjà en kWh
            energy_out_kwh: energy_out, // déjà en kWh
            state: state_str,
            time_to_go_min,
            ah_charged_today:    ah_charged,
            ah_discharged_today: ah_discharged,
            timestamp: Utc::now(),
        };

        state.on_venus_smartshunt(shunt).await;
    }
}

/// Traite les topics `santuario/heatpump/*/venus`
///
/// Payload (depuis Node-RED setwaterheater.json) :
/// ```json
/// { "State": 1, "Temperature": 52.5, "TargetTemperature": 55.0, "Position": 0,
///   "Ac": { "Power": 0.0, "Energy": { "Forward": 0.0 } } }
/// ```
/// State : 0=Off/Vacances, 1=Pompe chaleur, 2=Turbo
async fn handle_heatpump_topic(state: &AppState, topic: &str, json: &Value) {
    // Extraire l'index depuis le topic : santuario/heatpump/{idx}/venus
    let idx: u8 = topic
        .split('/')
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if idx == 0 { return; }

    // Read previous snapshot so missing fields in this MQTT message keep their last
    // known value instead of fabricating a 0. The upstream device is the source of
    // truth — when it omits a field, we must not invent data.
    let prev = state.venus_heatpump_get(idx).await;

    let hp_state    = json.get("State").and_then(|v| v.as_i64()).map(|v| v as i32)
        .unwrap_or_else(|| prev.as_ref().map(|p| p.state).unwrap_or(0));
    let temperature = json.get("Temperature").and_then(|v| v.as_f64()).map(|v| v as f32)
        .or_else(|| prev.as_ref().and_then(|p| p.temperature));
    let target_temp = json.get("TargetTemperature").and_then(|v| v.as_f64()).map(|v| v as f32)
        .or_else(|| prev.as_ref().and_then(|p| p.target_temperature));
    let position    = json.get("Position").and_then(|v| v.as_i64()).map(|v| v as i32)
        .unwrap_or_else(|| prev.as_ref().map(|p| p.position).unwrap_or(0));
    let ac_power    = json.get("Ac").and_then(|a| a.get("Power")).and_then(|v| v.as_f64()).map(|v| v as f32)
        .unwrap_or_else(|| prev.as_ref().map(|p| p.ac_power).unwrap_or(0.0));
    let ac_energy   = json
        .get("Ac").and_then(|a| a.get("Energy"))
        .and_then(|e| e.get("Forward")).and_then(|v| v.as_f64()).map(|v| v as f32)
        .unwrap_or_else(|| prev.as_ref().map(|p| p.ac_energy_forward).unwrap_or(0.0));

    let hp = VenusHeatpump {
        mqtt_index:          idx,
        state:               hp_state,
        temperature,
        target_temperature:  target_temp,
        ac_power,
        ac_energy_forward:   ac_energy,
        position,
        connected:           true,
        timestamp:           Utc::now(),
    };

    debug!(index = idx, state = hp_state, "Heatpump MQTT reçu");
    if state.console_bus.receiver_count() > 0 {
        let mode_lbl = match hp_state { 0 => "Vacances", 1 => "HEAT_PUMP", 2 => "TURBO", _ => "Inconnu" };
        let temp_str = temperature.map(|t| format!(" | {:.1}°C", t)).unwrap_or_default();
        let tgt_str  = target_temp.map(|t| format!(" → {:.1}°C", t)).unwrap_or_default();
        state.console_bus.emit(ConsoleEvent::state(EventDevice::WaterHeater, &format!("Chauffe-eau idx={idx} — {mode_lbl}{temp_str}{tgt_str}"), json!({
            "idx": idx, "state": hp_state, "mode": mode_lbl,
            "temperature_c": temperature, "target_c": target_temp,
            "power_w": ac_power, "energy_kwh": ac_energy,
        })));
    }
    state.on_venus_heatpump(hp).await;
}

/// Traite le topic `santuario/inverter/venus`
///
/// Payload v1 : { "Voltage": 48.32, "Current": 5.5, "Power": 250.0, "AcVoltage": 230.0, "AcCurrent": 1.09, "AcPower": 250.0, "State": "on", "Mode": "inverter" }
/// Payload v2 : { ..., "AcFrequency": 50.03, "IgnoreAcIn": 0, "VebusState": 244 }
///   VebusState : entier VEBus → libellé État (240=External, 241=Active, 243=Bulk, 244=Absorption, 245=Float,
///                 246=Storage, 249=Passthru, 250=Inverting, 252=Power assist, 254=Charge, 255=Inverter Only, etc.)
async fn handle_inverter_topic(state: &AppState, json: &Value) {
    let voltage    = json.get("Voltage").and_then(|v| v.as_f64()).map(|v| v as f32);
    let current    = json.get("Current").and_then(|v| v.as_f64()).map(|v| v as f32);
    let power      = json.get("Power").and_then(|v| v.as_f64()).map(|v| v as f32);
    let ac_voltage = json.get("AcVoltage").and_then(|v| v.as_f64()).map(|v| v as f32);
    let ac_current = json.get("AcCurrent").and_then(|v| v.as_f64()).map(|v| v as f32);
    let ac_power   = json.get("AcPower").and_then(|v| v.as_f64()).map(|v| v as f32);

    // Fréquence AC sortie (Hz)
    let ac_freq = json.get("AcFrequency").and_then(|v| v.as_f64()).map(|v| v as f32);

    // IgnoreAcIn1 : 0=normal, 1=ignoré (mode îlotage forcé)
    let ac_in_ignore = json.get("IgnoreAcIn").and_then(|v| v.as_u64()).map(|v| v != 0);

    // VebusState → libellé lisible (VEBus numeric state)
    let state_str = if let Some(vs) = json.get("VebusState").and_then(|v| v.as_u64()) {
        match vs {
            0   => "Off".to_string(),
            1   => "Low Power".to_string(),
            2   => "Fault".to_string(),
            3   => "Bulk".to_string(),
            4   => "Absorption".to_string(),
            5   => "Float".to_string(),
            6   => "Storage".to_string(),
            7   => "Equalize".to_string(),
            8   => "Passthru".to_string(),
            9   => "Inverting".to_string(),
            10  => "Power assist".to_string(),
            11  => "Power supply".to_string(),
            244 => "Absorption".to_string(),
            245 => "Float".to_string(),
            246 => "Storage".to_string(),
            249 => "Passthru".to_string(),
            250 => "Inverting".to_string(),
            252 => "Bulk".to_string(),
            _   => json.get("State").and_then(|v| v.as_str()).unwrap_or("—").to_string(),
        }
    } else {
        json.get("State").and_then(|v| v.as_str()).unwrap_or("unknown").to_string()
    };

    let mode_str = json.get("Mode").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();

    let inverter = crate::state::VenusInverter {
        voltage_v: voltage,
        current_a: current,
        power_w: power,
        ac_output_voltage_v: ac_voltage,
        ac_output_current_a: ac_current,
        ac_output_power_w: ac_power,
        ac_out_frequency_hz: ac_freq,
        ac_in_ignore,
        state: state_str,
        mode: mode_str,
        timestamp: Utc::now(),
    };

    state.on_venus_inverter(inverter).await;
}

/// Libellé d'état Venus de l'Inverter RS (service `inverter`, VE.Can).
fn inverter_rs_state_label(code: i64) -> String {
    match code {
        0   => "Off",
        1   => "Low Power",
        2   => "Fault",
        3   => "Bulk",
        4   => "Absorption",
        5   => "Float",
        6   => "Storage",
        7   => "Equalize",
        8   => "Passthru",
        9   => "Inverting",
        10  => "Power assist",
        11  => "Power supply",
        252 => "External control",
        _   => return format!("État {code}"),
    }
    .to_string()
}

/// Libellé de mode Venus de l'Inverter RS. Le RS est un onduleur-chargeur
/// (`IsInverterCharger` = 1) : codes VE.Bus, les mêmes que le menu « Mode » de la
/// console (On / Charger only / Inverter only / Off). 2 = onduleur seul, pas « On ».
fn inverter_rs_mode_label(code: i64) -> String {
    match code {
        1 => "Chargeur seul",
        2 => "Onduleur seul",
        3 => "On",
        4 => "Off",
        5 => "Eco",
        _ => return format!("Mode {code}"),
    }
    .to_string()
}

/// Firmware Victron (ex. 78079 = 0x0130FF → « v1.30 » ; octet bas ≠ 0xFF = pré-version).
fn victron_firmware_label(fw: i64) -> String {
    let (major, minor, rel) = ((fw >> 16) & 0xFF, (fw >> 8) & 0xFF, fw & 0xFF);
    if rel == 0xFF {
        format!("v{major:x}.{minor:02x}")
    } else {
        format!("v{major:x}.{minor:02x}-{rel:02x}")
    }
}

/// Décode `santuario/inverter_rs/venus` (energy-manager logic::inverter_rs, clés PascalCase).
fn parse_inverter_rs(json: &Value) -> crate::state::VenusInverterRs {
    let f = |k: &str| json.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let i = |k: &str| json.get(k).and_then(|v| v.as_i64());
    let s = |k: &str| json.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let alarms: std::collections::BTreeMap<String, i64> = json
        .get("Alarms")
        .and_then(|v| v.as_object())
        .map(|o| o.iter().filter_map(|(k, v)| v.as_i64().map(|n| (k.clone(), n))).collect())
        .unwrap_or_default();
    let alarm_level = alarms.values().copied().max().unwrap_or(0);
    let state_code = i("State");
    let mode_code = i("Mode");
    crate::state::VenusInverterRs {
        instance: i("Instance").unwrap_or(0).max(0) as u32,
        product_name: s("ProductName"),
        custom_name: s("CustomName"),
        serial: s("Serial"),
        firmware: i("FirmwareVersion").map(victron_firmware_label),
        connected: i("Connected").map(|c| c != 0),
        state_code,
        state: state_code.map(inverter_rs_state_label).unwrap_or_else(|| "—".to_string()),
        mode_code,
        mode: mode_code.map(inverter_rs_mode_label).unwrap_or_else(|| "—".to_string()),
        error_code: i("ErrorCode"),
        voltage_v: f("DcVoltage"),
        current_a: f("DcCurrent"),
        power_w: f("DcPower"),
        ac_output_voltage_v: f("AcVoltage"),
        ac_output_current_a: f("AcCurrent"),
        ac_output_power_w: f("AcPower"),
        ac_out_frequency_hz: f("AcFrequency"),
        nominal_power_w: f("NominalPower"),
        ac_pv_power_w: f("AcCoupledPvPower"),
        ripple_v: f("DcRippleVoltage"),
        relay_closed: i("RelayState").map(|r| r != 0),
        charge_current_limit_a: f("ChargeCurrentLimit"),
        energy_to_ac_out_kwh: f("EnergyInverterToAcOut"),
        energy_from_ac_out_kwh: f("EnergyOutToInverter"),
        alarms,
        alarm_level,
        timestamp: Utc::now(),
    }
}

/// Traite le topic `santuario/em/metrics` — métriques système energy-manager.
///
/// Payload JSON attendu (tous champs optionnels) :
/// ```json
/// { "cpu_percent": 4.2, "cpu_temp_c": 51.0, "memory_percent": 35.0,
///   "mem_used_mb": 280, "swap_used_mb": 0, "disk_percent": 27.0,
///   "load_avg_1m": 0.4, "load_avg_5m": 0.6, "load_avg_15m": 0.5,
///   "net_rx_bps": 1234, "net_tx_bps": 567 }
/// ```
fn handle_em_metrics_topic(state: &AppState, json: &Value) {
    let Some(store) = state.metrics_store() else { return };
    let f = |k: &str| json.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let payload = crate::redb_writes::EmMetricsPayload {
        cpu_percent:    f("cpu_percent"),
        cpu_temp_c:     f("cpu_temp_c"),
        memory_percent: f("memory_percent"),
        mem_used_mb:    f("mem_used_mb"),
        swap_used_mb:   f("swap_used_mb"),
        disk_percent:   f("disk_percent"),
        load_avg_1m:    f("load_avg_1m"),
        load_avg_5m:    f("load_avg_5m"),
        load_avg_15m:   f("load_avg_15m"),
        net_rx_bps:     f("net_rx_bps"),
        net_tx_bps:     f("net_tx_bps"),
    };
    crate::redb_writes::write_em_metrics(&store.writer(), &state.redb_rl, &payload);
}

/// Traite `santuario/toshiba/<zone>/state` — télémétrie clim Toshiba publiée par
/// le firmware ESP32 (cf. `docs/toshiba-suzumi-rs-plan.md`). Historise les champs
/// numériques dans redb en séries `toshiba_ac_*` labellisées par `zone`.
///
/// Payload (tous champs optionnels) : `{ "power": true, "mode": "cool",
/// "target_temp": 24, "current_temp": 21, "outdoor_temp": 8, "pwr_level": 100,
/// "self_clean": false, ... }`.
fn handle_toshiba_state_topic(state: &AppState, topic: &str, json: &Value) {
    let Some(store) = state.metrics_store() else { return };
    // santuario/toshiba/<zone>/state → <zone>
    let Some(zone) = topic
        .strip_prefix("santuario/toshiba/")
        .and_then(|s| s.strip_suffix("/state"))
        .filter(|z| !z.is_empty())
    else {
        return;
    };

    let b = |k: &str| json.get(k).and_then(|v| v.as_bool());
    let f = |k: &str| json.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let metrics = crate::redb_writes::ToshibaAcMetrics {
        power:          b("power"),
        target_temp_c:  f("target_temp"),
        current_temp_c: f("current_temp"),
        outdoor_temp_c: f("outdoor_temp"),
        pwr_level_pct:  f("pwr_level"),
        self_clean:     b("self_clean"),
        power_w:        f("power_w"),
        energy_today_wh: f("energy_today_wh"),
        compressor_load_pct: f("compressor_load_pct"),
        preset_code: crate::redb_writes::toshiba_code(
            &crate::redb_writes::TOSHIBA_PRESETS, json.get("preset").and_then(|v| v.as_str())),
        mode_code: crate::redb_writes::toshiba_code(
            &crate::redb_writes::TOSHIBA_MODES, json.get("mode").and_then(|v| v.as_str())),
    };
    crate::redb_writes::write_toshiba_ac(&store.writer(), &state.redb_rl, zone, &metrics);
}

/// Traite `santuario/toshiba/<zone>/net` — diagnostic réseau de l'ESP32 :
/// historise le RSSI (`toshiba_ac_rssi_dbm`).
fn handle_toshiba_net_topic(state: &AppState, topic: &str, json: &Value) {
    let Some(store) = state.metrics_store() else { return };
    let Some(zone) = topic
        .strip_prefix("santuario/toshiba/")
        .and_then(|s| s.strip_suffix("/net"))
        .filter(|z| !z.is_empty() && !z.contains('/'))
    else {
        return;
    };
    if let Some(rssi) = json.get("rssi").and_then(|v| v.as_f64()) {
        crate::redb_writes::write_toshiba_rssi(&store.writer(), &state.redb_rl, zone, rssi as f32);
    }
}

/// Traite le topic `santuario/em/solar` — télémétrie solaire agrégée publiée
/// à 1 Hz par energy-manager (`logic/solar_power::writer_task`).
///
/// Remplace l'ancien POST HTTP 1 Hz vers `/api/v1/solar/mppt-yield` (la
/// rétention par requête de la stack HTTP était le moteur de la fuite RSS
/// résiduelle — cf. docs/diagnostic-depannage.md §17). Sémantique identique
/// au handler `api::system::set_mppt_yield`, conservé en fallback.
///
/// Payload : `{ "solar_total_w": 1234.0, "dc_pv_power_w": 1000.0,
///              "pvinv_power_w": 234.0, "mppt_power_w": 1000.0,
///              "total_yield_kwh": 12.5, "house_power_w": 800.0 }`
async fn handle_em_solar_topic(state: &AppState, json: &Value) {
    let f = |k: &str| json.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);

    if let Some(kwh) = f("total_yield_kwh").or_else(|| f("mppt_yield_kwh")) {
        *state.mppt_yield_kwh.write().await = kwh;
        if let Some(store) = state.metrics_store() {
            crate::redb_writes::write_solar_yield(&store.writer(), &state.redb_rl, kwh);
        }
    }
    // dc_pv_power_w est prioritaire ; mppt_power_w est l'alias rétrocompat.
    let dc_pv_in = f("dc_pv_power_w").or_else(|| f("mppt_power_w"));
    if let Some(v) = dc_pv_in {
        *state.dc_pv_power_w.write().await = v;
        *state.mppt_power_w.write().await  = v;
    }
    let pvinv_in = f("pvinv_power_w");
    if let Some(v) = pvinv_in {
        *state.pvinv_power_w.write().await = v;
    }
    if dc_pv_in.is_some() || pvinv_in.is_some() {
        if let Some(store) = state.metrics_store() {
            crate::redb_writes::write_solar_components(
                &store.writer(), &state.redb_rl, dc_pv_in, pvinv_in);
        }
    }
    if let Some(tw) = f("solar_total_w") {
        *state.solar_total_w.write().await = tw;
        if let Some(store) = state.metrics_store() {
            crate::redb_writes::write_solar_total(&store.writer(), &state.redb_rl, tw);
        }
    }
    if let Some(hw) = f("house_power_w") {
        *state.house_power_w.write().await = hw;
        if let Some(store) = state.metrics_store() {
            crate::redb_writes::write_house_power(&store.writer(), &state.redb_rl, hw);
        }
    }
}

/// Traite le topic `santuario/em/water_heater` — état chauffe-eau LG ThinQ.
///
/// Payload : `{ "current_temp_c": 48.0, "target_temp_c": 50.0, "mode": 1 }`
fn handle_wh_metrics_topic(state: &AppState, json: &Value) {
    let Some(store) = state.metrics_store() else { return };
    let f = |k: &str| json.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let i = |k: &str| json.get(k).and_then(|v| v.as_i64()).map(|v| v as i32);
    let payload = crate::redb_writes::WhMetricsPayload {
        current_temp_c: f("current_temp_c"),
        target_temp_c:  f("target_temp_c"),
        mode:           i("mode"),
    };
    crate::redb_writes::write_wh_metrics(&store.writer(), &state.redb_rl, &payload);
}

#[cfg(test)]
mod inverter_rs_tests {
    use super::{parse_inverter_rs, victron_firmware_label};
    use serde_json::json;

    #[test]
    fn decodes_energy_manager_payload() {
        let rs = parse_inverter_rs(&json!({
            "Instance": 0, "ProductName": "Inverter RS 48V/6000VA/100A 230V",
            "Serial": "0795405 HQ2634DFG72", "FirmwareVersion": 78079, "Connected": 1,
            "State": 9, "Mode": 2, "ErrorCode": 0,
            "DcVoltage": 53.25, "DcCurrent": -0.5, "DcPower": -26,
            "AcVoltage": 229.9, "AcCurrent": 0.0, "AcPower": 6.0, "AcFrequency": 50.0,
            "NominalPower": 5100.0, "EnergyInverterToAcOut": null,
            "AcCoupledPvPower": 0.0, "DcRippleVoltage": 0.02, "RelayState": 1,
            "ChargeCurrentLimit": 100.0,
            "Alarms": { "Overload": 0, "LowVoltage": 1, "Ripple": null }
        }));
        assert_eq!(rs.instance, 0);
        assert_eq!(rs.serial.as_deref(), Some("0795405 HQ2634DFG72"));
        assert_eq!(rs.firmware.as_deref(), Some("v1.30"));
        assert_eq!(rs.connected, Some(true));
        assert_eq!(rs.state, "Inverting");
        assert_eq!(rs.mode, "Onduleur seul");
        assert_eq!(rs.power_w, Some(-26.0));
        assert_eq!(rs.ac_out_frequency_hz, Some(50.0));
        assert_eq!(rs.energy_to_ac_out_kwh, None);
        assert_eq!(rs.ac_pv_power_w, Some(0.0));
        assert_eq!(rs.ripple_v, Some(0.02));
        assert_eq!(rs.relay_closed, Some(true));
        assert_eq!(rs.charge_current_limit_a, Some(100.0));
        assert_eq!(rs.alarms.len(), 2);
        assert_eq!(rs.alarm_level, 1);
    }

    #[test]
    fn missing_fields_stay_empty() {
        let rs = parse_inverter_rs(&json!({ "Instance": 0, "Alarms": {} }));
        assert_eq!(rs.state, "—");
        assert_eq!(rs.mode, "—");
        assert_eq!(rs.alarm_level, 0);
        assert_eq!(rs.ac_out_frequency_hz, None);
    }

    #[test]
    fn mode_labels_follow_inverter_charger_codes() {
        let mode = |m: i64| parse_inverter_rs(&json!({ "Instance": 0, "Mode": m, "Alarms": {} })).mode;
        assert_eq!(mode(1), "Chargeur seul");
        assert_eq!(mode(2), "Onduleur seul");
        assert_eq!(mode(3), "On");
        assert_eq!(mode(4), "Off");
    }

    #[test]
    fn firmware_labels() {
        assert_eq!(victron_firmware_label(0x0130FF), "v1.30");
        assert_eq!(victron_firmware_label(0x011704), "v1.17-04");
    }
}
