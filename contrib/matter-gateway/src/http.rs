//! API HTTP locale (127.0.0.1 uniquement), appelée par daly-bms-server.
//! Le code d'appairage passe ici, jamais par MQTT, et n'est jamais journalisé.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value as JsonValue};

use crate::commands::Action;
use crate::gateway::{ApiError, Gateway};

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self {
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Busy | Self::Conflict(_) => StatusCode::CONFLICT,
            Self::Device(_) => StatusCode::BAD_GATEWAY,
            Self::Timeout(_) => StatusCode::GATEWAY_TIMEOUT,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({ "ok": false, "error": self.message() }))).into_response()
    }
}

type ApiResult = Result<Json<JsonValue>, ApiError>;

#[derive(Deserialize)]
struct CommissionReq {
    code: String,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
struct LabelReq {
    label: String,
}

#[derive(Deserialize)]
struct ControlReq {
    allowed: bool,
}

#[derive(Deserialize)]
struct RemoveReq {
    #[serde(default)]
    confirm: bool,
    #[serde(default)]
    force: bool,
}

pub fn router(gw: Arc<Gateway>) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/nodes", get(nodes))
        .route("/api/otbr", get(otbr))
        .route("/api/commission", post(commission))
        .route("/api/nodes/{id}/command", post(command))
        .route("/api/nodes/{id}/commands", get(accepted_commands))
        .route("/api/nodes/{id}/control", post(control))
        .route("/api/nodes/{id}/label", post(label))
        .route("/api/nodes/{id}/resubscribe", post(resubscribe))
        .route("/api/nodes/{id}/ping", post(ping))
        .route("/api/nodes/{id}/remove", post(remove))
        .with_state(gw)
}

async fn health(State(gw): State<Arc<Gateway>>) -> Json<JsonValue> {
    let n = gw.snapshot();
    let up = n.iter().filter(|s| s["available"] == json!(true)).count();
    Json(json!({ "ok": true, "nodes": n.len(), "available": up }))
}

async fn nodes(State(gw): State<Arc<Gateway>>) -> Json<JsonValue> {
    Json(JsonValue::Array(gw.snapshot()))
}

async fn otbr(State(gw): State<Arc<Gateway>>) -> Json<JsonValue> {
    Json(JsonValue::Array(gw.otbr_snapshot()))
}

async fn commission(State(gw): State<Arc<Gateway>>, Json(req): Json<CommissionReq>) -> ApiResult {
    gw.commission(&req.code, req.label.as_deref()).await.map(Json)
}

async fn command(
    State(gw): State<Arc<Gateway>>,
    Path(id): Path<u64>,
    Json(action): Json<Action>,
) -> ApiResult {
    gw.command(id, action).await.map(Json)
}

async fn label(State(gw): State<Arc<Gateway>>, Path(id): Path<u64>, Json(req): Json<LabelReq>) -> ApiResult {
    gw.set_label(id, &req.label).map(Json)
}

async fn control(State(gw): State<Arc<Gateway>>, Path(id): Path<u64>, Json(req): Json<ControlReq>) -> ApiResult {
    gw.set_control(id, req.allowed).await.map(Json)
}

async fn accepted_commands(State(gw): State<Arc<Gateway>>, Path(id): Path<u64>) -> ApiResult {
    gw.accepted_commands(id).map(Json)
}

async fn resubscribe(State(gw): State<Arc<Gateway>>, Path(id): Path<u64>) -> ApiResult {
    gw.resubscribe(id).await.map(Json)
}

async fn ping(State(gw): State<Arc<Gateway>>, Path(id): Path<u64>) -> ApiResult {
    gw.ping(id).await.map(Json)
}

async fn remove(State(gw): State<Arc<Gateway>>, Path(id): Path<u64>, Json(req): Json<RemoveReq>) -> ApiResult {
    if !req.confirm {
        return Err(ApiError::BadRequest("confirmation requise (confirm: true)".into()));
    }
    gw.remove(id, req.force).await.map(Json)
}
