//! API climatiseurs Toshiba (Shorai) — page /dashboard/toshiba.
//!
//! GET  /api/v1/toshiba                 → unités connues + image OTA disponible
//! POST /api/v1/toshiba/{node}/command  → commande clim (JSON validé, cf. crate::toshiba)
//! POST /api/v1/toshiba/{node}/ota      → lance une mise à jour OTA ({"confirm": true})

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;

use crate::state::AppState;
use crate::toshiba::{self, CommandRequest, TOPIC_PREFIX};

fn error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

/// Image OTA présente pour l'unité (`<ota_dir>/<node>.bin`).
fn ota_image(state: &AppState, node: &str) -> Option<serde_json::Value> {
    let path = std::path::Path::new(&state.config.toshiba.ota_dir).join(format!("{node}.bin"));
    let meta = std::fs::metadata(&path).ok()?;
    let modified: Option<DateTime<Utc>> = meta.modified().ok().map(DateTime::<Utc>::from);
    Some(json!({ "file": format!("{node}.bin"), "size": meta.len(), "modified": modified }))
}

/// GET /api/v1/toshiba
pub async fn list_toshiba(State(state): State<AppState>) -> Response {
    let units: Vec<toshiba::ToshibaUnit> = state.toshiba.read().await.values().cloned().collect();
    let units: Vec<serde_json::Value> = units
        .into_iter()
        .map(|u| {
            let image = ota_image(&state, &u.node);
            let mut v = serde_json::to_value(&u).unwrap_or_default();
            v["ota_image"] = image.unwrap_or(serde_json::Value::Null);
            v
        })
        .collect();
    Json(json!({
        "now": Utc::now(),
        "units": units,
        "choices": {
            "mode": toshiba::MODES,
            "fan": toshiba::FANS,
            "swing": toshiba::SWINGS,
            "preset": toshiba::PRESETS,
            "power_level": toshiba::POWER_LEVELS,
            "target_min_c": toshiba::TARGET_MIN_C,
            "target_max_c": toshiba::TARGET_MAX_C,
        }
    }))
    .into_response()
}

/// POST /api/v1/toshiba/{node}/command
pub async fn command_toshiba(
    State(state): State<AppState>,
    Path(node): Path<String>,
    Json(req): Json<CommandRequest>,
) -> Response {
    if !toshiba::valid_node(&node) {
        return error(StatusCode::BAD_REQUEST, "nom d'unité invalide");
    }
    if !state.toshiba.read().await.contains_key(&node) {
        return error(StatusCode::NOT_FOUND, format!("unité {node} inconnue"));
    }
    let payload = match toshiba::build_command(&req) {
        Ok(p) => p,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    let topic = format!("{TOPIC_PREFIX}{node}/command");
    let mqtt = &state.config.mqtt;
    match toshiba::publish_confirmed(&mqtt.host, mqtt.port, &topic, payload.clone()).await {
        Ok(()) => {
            tracing::info!("[Toshiba] commande {topic} : {payload}");
            Json(json!({ "ok": true, "topic": topic, "payload": payload })).into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, e),
    }
}

#[derive(Deserialize)]
pub struct OtaRequest {
    #[serde(default)]
    pub confirm: bool,
}

/// POST /api/v1/toshiba/{node}/ota
pub async fn ota_toshiba(
    State(state): State<AppState>,
    Path(node): Path<String>,
    Json(req): Json<OtaRequest>,
) -> Response {
    if !toshiba::valid_node(&node) {
        return error(StatusCode::BAD_REQUEST, "nom d'unité invalide");
    }
    if !req.confirm {
        return error(StatusCode::BAD_REQUEST, "confirmation requise");
    }
    if state.toshiba.read().await.get(&node).and_then(|u| u.availability.as_deref()) != Some("online") {
        return error(StatusCode::CONFLICT, format!("{node} n'est pas en ligne"));
    }
    if ota_image(&state, &node).is_none() {
        return error(
            StatusCode::NOT_FOUND,
            format!("aucune image {node}.bin dans {} (ota-deploy.ps1 la dépose)", state.config.toshiba.ota_dir),
        );
    }
    let url = format!("{}/{node}.bin", state.config.toshiba.ota_base_url.trim_end_matches('/'));
    let topic = format!("{TOPIC_PREFIX}{node}/ota");
    let mqtt = &state.config.mqtt;
    match toshiba::publish_confirmed(&mqtt.host, mqtt.port, &topic, url.clone()).await {
        Ok(()) => {
            tracing::info!("[Toshiba] OTA déclenchée {topic} : {url}");
            Json(json!({ "ok": true, "url": url })).into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, e),
    }
}
