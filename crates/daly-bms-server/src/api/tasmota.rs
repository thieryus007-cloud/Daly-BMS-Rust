//! Endpoints REST pour les prises connectées Tasmota.
//!
//! Routes :
//! ```text
//! GET /api/v1/tasmota                  → liste des prises configurées + dernier snapshot
//! GET /api/v1/tasmota/:id/status       → dernier snapshot d'une prise
//! GET /api/v1/tasmota/:id/history      → historique (ring buffer)
//! POST /api/v1/tasmota/:id/control     → contrôler l'état du relais (on/off)
//! ```

use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};

/// GET /api/v1/tasmota — liste de toutes les prises + dernier snapshot
pub async fn list_tasmota(State(state): State<AppState>) -> Json<serde_json::Value> {
    let devices = &state.config.tasmota.devices;
    let mut result = Vec::new();
    for dev in devices {
        let snap = state.tasmota_latest_for(dev.id).await;
        // Nom affiché : celui du dernier relevé (nom saisi dans la console Venus s'il existe),
        // sinon `name` de la config.
        let name = snap.as_ref().map(|s| s.name.clone()).unwrap_or_else(|| dev.name.clone());
        result.push(serde_json::json!({
            "id":           dev.id,
            "name":         name,
            "tasmota_id":   dev.tasmota_id,
            "mqtt_index":   dev.mqtt_index,
            "service_type": dev.service_type,
            "network":      dev.network,
            "snapshot":     snap,
        }));
    }
    Json(serde_json::json!({ "tasmota": result }))
}

/// GET /api/v1/tasmota/:id/status — dernier snapshot
pub async fn get_tasmota_status(
    State(state): State<AppState>,
    Path(id_str): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let id   = id_str.trim().parse::<u8>().map_err(|_| StatusCode::BAD_REQUEST)?;
    let snap = state.tasmota_latest_for(id).await.ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(serde_json::to_value(&snap).unwrap_or_default()))
}

#[derive(Deserialize)]
pub struct HistoryParams {
    pub limit: Option<usize>,
}

/// GET /api/v1/tasmota/:id/history — historique complet
pub async fn get_tasmota_history(
    State(state): State<AppState>,
    Path(id_str): Path<String>,
    Query(params): Query<HistoryParams>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let id    = id_str.trim().parse::<u8>().map_err(|_| StatusCode::BAD_REQUEST)?;
    let limit = params.limit.unwrap_or(360).min(1440);
    let snaps = state.tasmota_history_for(id, limit).await;
    Ok(Json(serde_json::json!({ "id": id, "count": snaps.len(), "history": snaps })))
}

#[derive(Deserialize)]
pub struct ControlPayload {
    pub state: String,  // "on" ou "off"
}

#[derive(Serialize)]
pub struct ControlResponse {
    pub id: u8,
    pub state: bool,
    pub command: String,
}

/// État demandé ; `None` : ni marche ni arrêt. Un mot inconnu ne doit jamais couper un départ.
pub(super) fn marche(s: &str) -> Option<bool> {
    match s.trim().to_lowercase().as_str() {
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => None,
    }
}

/// POST /api/v1/tasmota/:id/control — contrôler l'état du relais (on/off)
pub async fn control_tasmota(
    State(state): State<AppState>,
    Path(id_str): Path<String>,
    Json(payload): Json<ControlPayload>,
) -> Result<Json<ControlResponse>, StatusCode> {
    let id = id_str.trim().parse::<u8>().map_err(|_| StatusCode::BAD_REQUEST)?;

    // Trouver la configuration du device Tasmota
    let device = state
        .config
        .tasmota
        .devices
        .iter()
        .find(|d| d.id == id)
        .ok_or(StatusCode::NOT_FOUND)?;

    // Parser l'état désiré
    let power_on = marche(&payload.state).ok_or(StatusCode::BAD_REQUEST)?;
    let cmd = if power_on { "ON" } else { "OFF" };

    // Créer un client MQTT temporaire pour envoyer la commande
    let mqtt_cfg = &state.config.mqtt;
    let mqtt_topic = format!("cmnd/{}/POWER", device.tasmota_id);

    use rumqttc::{AsyncClient, MqttOptions, QoS};
    let mut mqtt_opts = MqttOptions::new(
        format!("daly-bms-control-{}", id),
        &mqtt_cfg.host,
        mqtt_cfg.port,
    );
    mqtt_opts.set_keep_alive(std::time::Duration::from_secs(30));

    // Créer le client et la boucle d'événements
    let (client, mut eventloop) = AsyncClient::new(mqtt_opts, 16);

    // Lancer la boucle d'événements en background
    tokio::spawn(async move {
        while eventloop.poll().await.is_ok() {}
    });

    // Publier le message de contrôle (ne pas attendre la confirmation)
    let cmd_str = cmd.to_string();
    let topic_clone = mqtt_topic.clone();
    tokio::spawn(async move {
        if let Err(e) = client.publish(&topic_clone, QoS::AtLeastOnce, false, cmd_str.as_bytes()).await {
            tracing::warn!("Tasmota command publish failed on {topic_clone}: {e}");
        }
    });

    tracing::info!(
        "[Tasmota] Commande envoyée {} → {} : {}",
        device.tasmota_id,
        mqtt_topic,
        cmd
    );

    Ok(Json(ControlResponse {
        id,
        state: power_on,
        command: format!("{}:{}", mqtt_topic, cmd),
    }))
}

#[cfg(test)]
mod tests {
    use super::marche;

    #[test]
    fn un_mot_inconnu_ne_coupe_rien() {
        assert_eq!(["on", "ON", "1", "true"].map(marche), [Some(true); 4]);
        assert_eq!(["off", " Off ", "0", "false"].map(marche), [Some(false); 4]);
        assert_eq!(["toggle", "", "arret"].map(marche), [None; 3]);
    }
}
