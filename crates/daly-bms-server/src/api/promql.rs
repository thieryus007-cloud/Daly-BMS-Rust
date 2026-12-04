//! Endpoints PromQL Prometheus-compat servis exclusivement par le shim
//! `metrics-store` (redb) via `AppState::dispatched_query_*`.
//!
//! Post-Phase 5 cleanup : plus de dispatcher vm/redb — VM est retiré.
//! Le flag `[metrics_store].default_backend` n'existe plus.
//!
//! Routes (GET + POST tous les deux — Grafana httpMethod=POST par défaut) :
//!   /api/v1/query        — instant
//!   /api/v1/query_range  — range
//!   /api/v1/labels       — labels distincts (scan dynamique `series_meta`)

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Form, Json,
};
use serde::Deserialize;
use serde_json::json;

use crate::api::redb::{self as redb_api, deser_step_ms, deser_time_ms, deser_time_ms_opt};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct InstantQueryParams {
    pub query: String,
    /// Timestamp en secondes float (Prom std) OU millisecondes int (interne).
    #[serde(default, deserialize_with = "deser_time_ms_opt")]
    pub time: Option<i64>,
}

#[derive(Deserialize)]
pub struct RangeQueryParams {
    pub query: String,
    #[serde(deserialize_with = "deser_time_ms")]
    pub start: i64,
    #[serde(deserialize_with = "deser_time_ms")]
    pub end: i64,
    #[serde(deserialize_with = "deser_step_ms")]
    pub step: i64,
}

// =============================================================================
// Réponse d'erreur (format Prometheus)
// =============================================================================

#[derive(serde::Serialize)]
pub struct ApiError {
    status: String,
    error: String,
    /// Clé Prometheus standard `errorType` (`bad_data` = requête invalide,
    /// `execution` = échec d'évaluation), comme les routes `/api/v1/redb/*`.
    #[serde(rename = "errorType", skip_serializing_if = "Option::is_none")]
    error_type: Option<String>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (StatusCode::BAD_REQUEST, Json(self)).into_response()
    }
}

fn backend_unavailable() -> ApiError {
    ApiError {
        status: "error".into(),
        error: "metrics-store backend not enabled".into(),
        error_type: Some("unavailable".into()),
    }
}

fn exec_error(e: anyhow::Error) -> ApiError {
    ApiError {
        status: "error".into(),
        error: e.to_string(),
        error_type: Some("execution".into()),
    }
}

/// Requête mal formée ou non supportée → `bad_data`, avant toute évaluation
/// (sinon l'échec remontait en `execution`).
fn invalid_query(query: &str) -> Option<ApiError> {
    metrics_store::promql::parse_and_validate(query).err().map(|e| ApiError {
        status: "error".into(),
        error: format!("PromQL: {}", e.message()),
        error_type: Some(e.error_type().into()),
    })
}

// =============================================================================
// Handlers — GET + POST partagent la même logique via Form/Query
// =============================================================================

pub async fn query_instant(
    State(state): State<AppState>,
    Query(params): Query<InstantQueryParams>,
) -> Response {
    handle_query_instant(state, params).await
}

pub async fn query_instant_post(
    State(state): State<AppState>,
    Form(params): Form<InstantQueryParams>,
) -> Response {
    handle_query_instant(state, params).await
}

async fn handle_query_instant(state: AppState, params: InstantQueryParams) -> Response {
    if !state.is_query_backend_ready() {
        return backend_unavailable().into_response();
    }
    if let Some(e) = invalid_query(&params.query) {
        return e.into_response();
    }
    let time_ms = params
        .time
        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
    match state.dispatched_query_instant(&params.query, time_ms).await {
        Ok(value) => Json(value).into_response(),
        Err(e) => exec_error(e).into_response(),
    }
}

pub async fn query_range(
    State(state): State<AppState>,
    Query(params): Query<RangeQueryParams>,
) -> Response {
    handle_query_range(state, params).await
}

pub async fn query_range_post(
    State(state): State<AppState>,
    Form(params): Form<RangeQueryParams>,
) -> Response {
    handle_query_range(state, params).await
}

async fn handle_query_range(state: AppState, params: RangeQueryParams) -> Response {
    if !state.is_query_backend_ready() {
        return backend_unavailable().into_response();
    }
    if params.start > params.end {
        return ApiError {
            status: "error".into(),
            error: "start must be before end".into(),
            error_type: Some("bad_data".into()),
        }
        .into_response();
    }
    if params.step <= 0 {
        return ApiError {
            status: "error".into(),
            error: "step must be positive".into(),
            error_type: Some("bad_data".into()),
        }
        .into_response();
    }
    if let Some(e) = invalid_query(&params.query) {
        return e.into_response();
    }
    match state
        .dispatched_query_range(&params.query, params.start, params.end, params.step)
        .await
    {
        Ok(value) => Json(value).into_response(),
        Err(e) => exec_error(e).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_function_is_bad_data_with_standard_key() {
        let e = invalid_query("histogram_quantile(0.95, foo)").expect("doit être rejetée");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["status"], "error");
        assert_eq!(v["errorType"], "bad_data");
        assert!(v.get("error_type").is_none());
        assert!(invalid_query("sum(").is_some(), "erreur de syntaxe");
        assert!(invalid_query("max_over_time(solar_total_w[1h])").is_none());
    }
}

/// `GET /api/v1/labels` — Liste les labels distincts via scan du
/// catalogue `series_meta` (délègue à `api::redb::run_list_labels`).
pub async fn list_metrics(State(state): State<AppState>) -> Response {
    if !state.is_query_backend_ready() {
        return Json(json!({"status": "error", "error": "metrics-store backend not enabled"}))
            .into_response();
    }
    redb_api::run_list_labels(&state).await
}
