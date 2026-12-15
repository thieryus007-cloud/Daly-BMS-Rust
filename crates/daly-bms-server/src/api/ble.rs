//! API relais BLE + appareils BTHome — page /dashboard/ble.
//!
//! GET  /api/v1/ble                       → passerelle, relais, appareils (cf. crate::ble)
//! POST /api/v1/ble/relay/{name}/restart  → redémarre un relais ({"confirm": true})

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;

use crate::ble;
use crate::state::AppState;

fn error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

/// GET /api/v1/ble
pub async fn list_ble(State(state): State<AppState>) -> Response {
    let reg = state.ble.read().await.clone();
    Json(json!({
        "now": Utc::now(),
        "gateway": {
            "status": reg.gateway_status,
            "status_at": reg.gateway_status_at,
            "stats": reg.gateway_stats,
        },
        "relays": reg.relays.into_values().collect::<Vec<_>>(),
        "devices": reg.devices.into_values().collect::<Vec<_>>(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct RestartRequest {
    #[serde(default)]
    pub confirm: bool,
}

/// POST /api/v1/ble/relay/{name}/restart
pub async fn restart_relay(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<RestartRequest>,
) -> Response {
    let Some((topic, payload)) = ble::restart_command(&name) else {
        return error(StatusCode::BAD_REQUEST, "nom de relais invalide");
    };
    if !req.confirm {
        return error(StatusCode::BAD_REQUEST, "confirmation requise");
    }
    if state.ble.read().await.relays.get(&name).and_then(|r| r.status.as_deref()) != Some("online") {
        return error(StatusCode::CONFLICT, format!("{name} n'est pas en ligne"));
    }
    let mqtt = &state.config.mqtt;
    match crate::toshiba::publish_confirmed(&mqtt.host, mqtt.port, &topic, payload).await {
        Ok(()) => {
            tracing::info!("[BLE] redémarrage demandé : {topic}");
            Json(json!({ "ok": true, "topic": topic })).into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, e),
    }
}
