//! Endpoints REST pour le journal d'alertes (lecture depuis SQLite via AlertEngine).

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::state::AppState;
use crate::bridges::alerts::{AlertEventRow, AlertRulesStatus, AlertStats, ORIGIN_BMS, ORIGIN_PROMQL};

// =============================================================================
// Types de réponse
// =============================================================================

#[derive(Serialize)]
pub struct AlertListResponse {
    pub total:  i64,
    pub events: Vec<AlertEventRow>,
}

// =============================================================================
// Paramètres de requête
// =============================================================================

#[derive(Deserialize)]
pub struct AlertListQuery {
    /// Nombre max d'événements (défaut 100, max 500).
    limit:    Option<usize>,
    /// Décalage pour la pagination.
    offset:   Option<usize>,
    /// Filtrer par sévérité : "critical" | "warning".
    severity: Option<String>,
    /// Si `true`, ne retourner que les événements "triggered" (non effacés).
    active:   Option<bool>,
    /// Filtrer par origine : "bms" (règles natives) | "promql".
    origin:   Option<String>,
}

#[derive(Deserialize)]
pub struct AlertStatsQuery {
    /// Filtrer par origine : "bms" | "promql".
    origin: Option<String>,
}

/// Origine reconnue → constante (la valeur part dans le SQL : jamais la saisie brute).
fn parse_origin(o: Option<&str>) -> Result<Option<&'static str>, StatusCode> {
    match o {
        None | Some("") => Ok(None),
        Some("bms") => Ok(Some(ORIGIN_BMS)),
        Some("promql") => Ok(Some(ORIGIN_PROMQL)),
        Some(_) => Err(StatusCode::BAD_REQUEST),
    }
}

// =============================================================================
// Handlers
// =============================================================================

/// Liste les événements d'alerte avec pagination et filtres optionnels.
///
/// `GET /api/v1/alerts/list?limit=50&offset=0&severity=critical&active=true`
pub async fn list_alerts(
    State(state): State<AppState>,
    Query(q): Query<AlertListQuery>,
) -> Result<Json<AlertListResponse>, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();

    let limit      = q.limit.unwrap_or(100).min(500);
    let offset     = q.offset.unwrap_or(0);
    let only_active = q.active.unwrap_or(false);
    let severity   = q.severity;
    let origin     = parse_origin(q.origin.as_deref())?;

    let result = spawn_blocking(move || {
        engine.query_events(limit, offset, only_active, severity, origin)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let (total, events) = result;
    Ok(Json(AlertListResponse { total, events }))
}

/// Retourne les compteurs agrégés.
///
/// `GET /api/v1/alerts/stats?origin=bms`
pub async fn get_stats(
    State(state): State<AppState>,
    Query(q): Query<AlertStatsQuery>,
) -> Result<Json<AlertStats>, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();
    let origin = parse_origin(q.origin.as_deref())?;

    let stats = spawn_blocking(move || engine.count_stats(origin))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(stats))
}

/// Acquitte une alerte par son ID.
///
/// `POST /api/v1/alerts/:id/acknowledge`
pub async fn acknowledge_alert(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();

    let found = spawn_blocking(move || engine.acknowledge(id))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if found { Ok(StatusCode::OK) } else { Err(StatusCode::NOT_FOUND) }
}

// =============================================================================
// Règles d'alerte (natives + PromQL)
// =============================================================================

/// État des règles : fichier PromQL, mode (observation / notification), dernière
/// évaluation, instances en attente ou déclenchées, règles natives déclenchées.
///
/// `GET /api/v1/alerts/rules`
pub async fn list_rules(
    State(state): State<AppState>,
) -> Result<Json<AlertRulesStatus>, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();
    Ok(Json(engine.rules_status()))
}

#[derive(Serialize)]
pub struct ReloadResponse {
    pub ok:     bool,
    pub rules:  usize,
    pub errors: Vec<String>,
}

/// Relit le fichier de règles PromQL du Pi5 (`[alerts] rules_file`). N'accepte
/// aucun contenu : seul le fichier sur disque fait foi. Fichier absent ou invalide
/// → 422 avec les erreurs, règles en vigueur conservées.
///
/// `POST /api/v1/alerts/rules/reload`
pub async fn reload_rules(
    State(state): State<AppState>,
) -> Result<Json<ReloadResponse>, (StatusCode, Json<ReloadResponse>)> {
    let unavailable = || (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(ReloadResponse { ok: false, rules: 0, errors: vec!["AlertEngine désactivé".into()] }),
    );
    let engine = state.alert_engine.as_ref().ok_or_else(unavailable)?.clone();
    let res = spawn_blocking(move || engine.reload_promql_rules())
        .await
        .map_err(|e| (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ReloadResponse { ok: false, rules: 0, errors: vec![format!("{e}")] }),
        ))?;
    match res {
        Ok(n) => Ok(Json(ReloadResponse { ok: true, rules: n, errors: vec![] })),
        Err(errors) => Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(ReloadResponse { ok: false, rules: 0, errors }),
        )),
    }
}

// =============================================================================
// Bilan quotidien Telegram (cf. bridges::daily_report)
// =============================================================================

#[derive(Serialize)]
pub struct DailyReportResponse {
    pub text: String,
    pub sent: bool,
}

/// Aperçu du bilan quotidien, de minuit à maintenant. N'envoie rien.
///
/// `GET /api/v1/alerts/daily-report`
pub async fn preview_daily_report(
    State(state): State<AppState>,
) -> Result<Json<DailyReportResponse>, (StatusCode, String)> {
    let text = crate::bridges::daily_report::build_report(&state, chrono::Local::now())
        .await
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, format!("{e:#}")))?;
    Ok(Json(DailyReportResponse { text, sent: false }))
}

/// Envoie tout de suite le bilan quotidien sur Telegram (test).
///
/// `POST /api/v1/alerts/daily-report/send`
pub async fn send_daily_report(
    State(state): State<AppState>,
) -> Result<Json<DailyReportResponse>, (StatusCode, String)> {
    let cfg = state.config.alerts.clone();
    let text = crate::bridges::daily_report::send_report(&state, &cfg)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    Ok(Json(DailyReportResponse { text, sent: true }))
}
