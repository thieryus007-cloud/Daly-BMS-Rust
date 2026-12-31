//! API appareils Matter — page /dashboard/matter.
//!
//! GET  /api/v1/matter                          → passerelle, appareils, OTBR, appuis (cf. crate::matter)
//! POST /api/v1/matter/commission               → mise en service, Bluetooth ou IP ({"code", "label"})
//! POST /api/v1/matter/nodes/{id}/command       → commande ({"action": "on" | "off" | "toggle" |
//!                                                "brightness" | "color_temp", "value" ;
//!                                                "color", "hue", "saturation"})
//! POST /api/v1/matter/nodes/{id}/control       → autorise ou retire les commandes ({"allowed"})
//! POST /api/v1/matter/nodes/{id}/label         → renomme ({"label"})
//! POST /api/v1/matter/nodes/{id}/resubscribe   → relance l'abonnement
//! POST /api/v1/matter/nodes/{id}/ping          → ping IPv6 de l'appareil par la passerelle
//! POST /api/v1/matter/nodes/{id}/remove        → retire la fabric Pi5 ({"confirm": true, "force"})
//! GET  /api/v1/matter/nodes/{id}/history?hours=24 → états, mesures et appuis (cf. crate::matter_history)
//!
//! Les POST sont relayés vers l'API locale de la passerelle (`[matter] gateway_url`), qui
//! décide (commandes autorisées seulement par sa section `[control]`). Le corps des requêtes
//! (code d'appairage) n'est jamais journalisé.

use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use serde_json::{json, Value};

use crate::matter;
use crate::state::AppState;

fn error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

/// GET /api/v1/matter
pub async fn list_matter(State(state): State<AppState>) -> Response {
    let reg = state.matter.read().await.clone();
    Json(json!({
        "now": Utc::now(),
        "gateway": {
            "status": reg.gateway_status,
            "status_at": reg.gateway_status_at,
            "stats": reg.gateway_stats,
        },
        "nodes": reg.nodes.into_values().collect::<Vec<_>>(),
        "otbr": reg.otbr.into_values().collect::<Vec<_>>(),
        "events": reg.events,
    }))
    .into_response()
}

fn client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Relaie un POST JSON vers la passerelle et renvoie sa réponse (code HTTP compris).
async fn relay(state: &AppState, path: &str, body: &Value, timeout: Duration) -> Response {
    let url = format!("{}{path}", state.config.matter.gateway_url.trim_end_matches('/'));
    let res = client().post(&url).json(body).timeout(timeout).send().await;
    match res {
        Ok(r) => {
            let status = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            match r.json::<Value>().await {
                Ok(v) => (status, Json(v)).into_response(),
                Err(_) => error(StatusCode::BAD_GATEWAY, "réponse illisible de la passerelle Matter"),
            }
        }
        Err(e) if e.is_timeout() => error(StatusCode::GATEWAY_TIMEOUT, "la passerelle Matter n'a pas répondu à temps"),
        Err(_) => {
            tracing::warn!("[Matter] passerelle injoignable : {url}");
            error(StatusCode::BAD_GATEWAY, "passerelle Matter injoignable (matter-gateway arrêté ?)")
        }
    }
}

/// POST /api/v1/matter/commission
pub async fn commission(State(state): State<AppState>, Json(body): Json<Value>) -> Response {
    if !body.get("code").is_some_and(Value::is_string) {
        return error(StatusCode::BAD_REQUEST, "code d'appairage manquant");
    }
    tracing::info!("[Matter] mise en service demandée depuis la page");
    // La passerelle abandonne après 180 s ; marge pour sa réponse.
    relay(&state, "/api/commission", &body, Duration::from_secs(200)).await
}

/// POST /api/v1/matter/nodes/{id}/{action}
pub async fn node_action(
    State(state): State<AppState>,
    Path((id, action)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let Some(id) = matter::valid_node(&id) else {
        return error(StatusCode::BAD_REQUEST, "identifiant de nœud invalide");
    };
    let timeout = match action.as_str() {
        "label" | "resubscribe" | "control" => Duration::from_secs(20),
        // 40 s au plus côté passerelle (appareil endormi).
        "command" => Duration::from_secs(45),
        "remove" => Duration::from_secs(40),
        // 4 échos, 12 s au plus côté passerelle (appareil endormi).
        "ping" => Duration::from_secs(25),
        _ => return error(StatusCode::NOT_FOUND, "action inconnue"),
    };
    relay(&state, &format!("/api/nodes/{id}/{action}"), &body, timeout).await
}

#[derive(serde::Deserialize)]
pub struct HistoryQuery {
    hours: Option<f64>,
}

/// GET /api/v1/matter/nodes/{id}/history?hours=24
pub async fn node_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<HistoryQuery>,
) -> Response {
    let Some(id) = matter::valid_node(&id) else {
        return error(StatusCode::BAD_REQUEST, "identifiant de nœud invalide");
    };
    let Some(h) = state.matter_history.clone() else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "historique Matter indisponible (base non ouverte)");
    };
    let max_h = f64::from(h.days()) * 24.0;
    let hours = q.hours.filter(|x| x.is_finite()).unwrap_or(24.0).clamp(0.1, max_h);
    let to = Utc::now().timestamp_millis();
    #[allow(clippy::cast_possible_truncation)]
    let from = to - (hours * 3_600_000.0) as i64;
    match tokio::task::spawn_blocking(move || h.query(id, from, to)).await {
        Ok(Ok(mut v)) => {
            v["ok"] = json!(true);
            v["days"] = json!(state.config.matter.history_days);
            Json(v).into_response()
        }
        Ok(Err(e)) => {
            tracing::warn!("[Matter] historique illisible : {e}");
            error(StatusCode::INTERNAL_SERVER_ERROR, "historique Matter illisible")
        }
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "lecture de l'historique interrompue"),
    }
}
