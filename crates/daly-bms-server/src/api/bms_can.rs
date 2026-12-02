//! Page « Paramétrages BMS » : points d'API du bus CAN des cartes DL-WNT
//! (reproduction des écrans de BMSTool). Catalogue : `bms_can_catalog.rs`.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use super::bms::{require_bms, DALY_WRITE_PASSWORD};
use crate::bms_can_catalog as catalog;
use crate::state::AppState;

fn conflict(msg: &str) -> Response {
    (StatusCode::CONFLICT, Json(json!({ "error": msg, "bms_can": true }))).into_response()
}

/// GET /api/v1/bms/can/catalog — champs et commandes de la page, avec l'état des clés.
pub async fn get_catalog(State(state): State<AppState>) -> Response {
    let cfg = &state.config.bms_can;
    Json(json!({
        "enabled": cfg.enabled,
        "transmit": cfg.transmit,
        "write_enabled": cfg.enabled && cfg.transmit && cfg.write_enabled && !state.config.read_only.enabled,
        "fields": catalog::catalog(),
        "commands": catalog::COMMANDS,
    }))
    .into_response()
}

/// GET /api/v1/bms/:id/can/live — données temps réel (aucune émission sur le bus).
pub async fn get_live(Path(id): Path<String>, State(state): State<AppState>) -> Response {
    let snap = match require_bms(&state, &id).await {
        Ok(s) => s,
        Err(e) => return e,
    };
    let decoder = state.can_decoder.read().await.clone();
    let Some(decoder) = decoder else {
        return conflict("BMS non lus sur le bus CAN ([bms_can] enabled = false)");
    };
    let live = decoder.lock().unwrap_or_else(|e| e.into_inner()).live(snap.address);
    match live {
        Some(l) => Json(json!({ "bms": format!("{:#04x}", snap.address), "live": l })).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "Aucune trame reçue de ce pack" }))).into_response(),
    }
}

/// GET /api/v1/bms/:id/can/screen/:screen — lit tous les champs d'un écran sur le bus CAN.
pub async fn get_screen(Path((id, screen)): Path<(String, String)>, State(state): State<AppState>) -> Response {
    let Some(screen) = catalog::Screen::parse(&screen) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Écran inconnu" }))).into_response();
    };
    let client = state.can_params.read().await.clone();
    let Some(client) = client else {
        return conflict("Lecture des paramètres désactivée ([bms_can] transmit = false)");
    };
    let snap = match require_bms(&state, &id).await {
        Ok(s) => s,
        Err(e) => return e,
    };
    match client.read_screen(snap.address, screen).await {
        Ok(r) => Json(json!({ "bms": format!("{:#04x}", snap.address), "reading": r })).into_response(),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "error": e }))).into_response(),
    }
}

/// Contrôles communs aux écritures et commandes. `Err` = réponse HTTP à renvoyer.
async fn write_guard(
    state: &AppState,
    id: &str,
    password: &str,
    confirm: bool,
) -> Result<(std::sync::Arc<crate::bms_can::ParamClient>, u8), Response> {
    let cfg = &state.config.bms_can;
    if !(cfg.enabled && cfg.transmit && cfg.write_enabled) {
        return Err(conflict("Écritures BMS sur le bus CAN désactivées ([bms_can] write_enabled = false)"));
    }
    if !confirm {
        return Err((StatusCode::BAD_REQUEST, Json(json!({ "error": "confirm: true requis" }))).into_response());
    }
    if password != DALY_WRITE_PASSWORD {
        return Err((StatusCode::FORBIDDEN, Json(json!({ "error": "Mot de passe incorrect" }))).into_response());
    }
    if state.config.read_only.enabled {
        return Err((StatusCode::FORBIDDEN, Json(json!({ "error": "Mode lecture seule actif" }))).into_response());
    }
    let client = state.can_params.read().await.clone();
    let Some(client) = client else {
        return Err(conflict("Client CAN indisponible"));
    };
    let snap = require_bms(state, id).await?;
    Ok((client, snap.address))
}

#[derive(Deserialize)]
pub struct WriteCmd {
    pub key: String,
    pub value: serde_json::Value,
    pub password: String,
    pub confirm: bool,
}

/// POST /api/v1/bms/:id/can/write — écrit un champ (manuel, un pack, un champ).
/// Body : `{"key", "value", "password", "confirm": true}`. 200 si vérifié par relecture,
/// 502 sinon (compte rendu dans `result`).
pub async fn post_write(Path(id): Path<String>, State(state): State<AppState>, Json(body): Json<WriteCmd>) -> Response {
    let (client, pack) = match write_guard(&state, &id, &body.password, body.confirm).await {
        Ok(g) => g,
        Err(e) => return e,
    };
    let Some(field) = catalog::field(&body.key) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Champ inconnu" }))).into_response();
    };
    let Some(input) = catalog::Input::from_json(&body.value) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Valeur invalide" }))).into_response();
    };
    if let Err(e) = catalog::encode(field, &input) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response();
    }
    match client.write_field(pack, field, &input).await {
        Ok(r) if r.verified => Json(json!({ "ok": true, "result": r })).into_response(),
        Ok(r) => (StatusCode::BAD_GATEWAY, Json(json!({
            "ok": false,
            "error": "Écriture non confirmée (accusé ou relecture) — vérifier la valeur",
            "result": r,
        }))).into_response(),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "ok": false, "error": e }))).into_response(),
    }
}

#[derive(Deserialize)]
pub struct CommandCmd {
    pub command: String,
    pub password: String,
    pub confirm: bool,
}

/// POST /api/v1/bms/:id/can/command — commande de l'écran Engineering (manuel, un pack).
pub async fn post_command(Path(id): Path<String>, State(state): State<AppState>, Json(body): Json<CommandCmd>) -> Response {
    let (client, pack) = match write_guard(&state, &id, &body.password, body.confirm).await {
        Ok(g) => g,
        Err(e) => return e,
    };
    let Some(cmd) = catalog::command(&body.command) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Commande inconnue" }))).into_response();
    };
    match client.send_command(pack, cmd).await {
        Ok(r) if r.ack == Some(1) => Json(json!({ "ok": true, "result": r })).into_response(),
        Ok(r) => (StatusCode::BAD_GATEWAY, Json(json!({
            "ok": false,
            "error": "Commande sans accusé positif — vérifier l'état du pack",
            "result": r,
        }))).into_response(),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "ok": false, "error": e }))).into_response(),
    }
}
