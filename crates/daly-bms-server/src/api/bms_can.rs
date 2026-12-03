//! Page « Paramétrages BMS » : points d'API des paramètres des BMS, lus et écrits par la
//! chaîne RS485 des cartes DL-WNT (Modbus, prioritaire) ou par leur bus CAN (reproduction des
//! écrans de BMSTool). Catalogue : `bms_can_catalog.rs`.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::bms::{require_bms, DALY_WRITE_PASSWORD};
use crate::bms_can::ParamClient;
use crate::bms_can_catalog as catalog;
use crate::bms_can_params::ClockWrite;
use crate::bms_wnt::WntParams;
use crate::state::AppState;

fn conflict(msg: &str) -> Response {
    (StatusCode::CONFLICT, Json(json!({ "error": msg, "bms_can": true }))).into_response()
}

/// Accès aux paramètres des BMS : chaîne RS485 des cartes si configurée, sinon bus CAN
/// (`[bms_can] transmit = true`).
#[derive(Clone)]
pub enum ParamBackend {
    Wnt(Arc<WntParams>),
    Can(Arc<ParamClient>),
}

impl ParamBackend {
    pub async fn get(state: &AppState) -> Option<Self> {
        if let Some(w) = state.wnt_params.read().await.clone() {
            return Some(Self::Wnt(w));
        }
        state.can_params.read().await.clone().map(Self::Can)
    }

    pub fn transport(&self) -> &'static str {
        match self {
            Self::Wnt(_) => "rs485",
            Self::Can(_) => "can",
        }
    }

    /// `refresh` : relire les paramètres au lieu de ceux en mémoire (cartes seulement ; le
    /// CAN relit toujours).
    pub async fn read_screen(&self, pack: u8, screen: catalog::Screen, refresh: bool) -> Result<catalog::ScreenReading, String> {
        match self {
            Self::Wnt(c) => c.read_screen(pack, screen, refresh).await,
            Self::Can(c) => c.read_screen(pack, screen).await,
        }
    }

    pub async fn write_field(
        &self,
        pack: u8,
        field: &catalog::Field,
        input: &catalog::Input,
    ) -> Result<catalog::WriteOutcome, String> {
        match self {
            Self::Wnt(c) => c.write_field(pack, field, input).await,
            Self::Can(c) => c.write_field(pack, field, input).await,
        }
    }

    pub async fn send_command(&self, pack: u8, cmd: &catalog::Command) -> Result<catalog::CommandOutcome, String> {
        match self {
            Self::Wnt(c) => c.send_command(pack, cmd).await,
            Self::Can(c) => c.send_command(pack, cmd).await,
        }
    }

    pub async fn set_clock(&self, pack: u8, now: chrono::NaiveDateTime) -> Result<ClockWrite, String> {
        match self {
            Self::Wnt(c) => c.set_clock(pack, now).await,
            Self::Can(c) => c.set_clock(pack, now).await,
        }
    }

    /// Contrôle de format avant écriture (registres Modbus ou données CAN).
    fn check(&self, field: &catalog::Field, input: &catalog::Input) -> Result<(), String> {
        match self {
            Self::Wnt(_) => catalog::encode_registers(field, input).map(|_| ()),
            Self::Can(_) => catalog::encode(field, input).map(|_| ()),
        }
    }
}

/// GET /api/v1/bms/can/catalog — champs et commandes de la page, avec l'état des clés.
/// `transmit` = paramètres lisibles ; `transport` = "rs485" (cartes) ou "can".
pub async fn get_catalog(State(state): State<AppState>) -> Response {
    let cfg = &state.config.bms_can;
    let backend = if cfg.enabled { ParamBackend::get(&state).await } else { None };
    let readable = backend.is_some();
    Json(json!({
        "enabled": cfg.enabled,
        "transmit": readable,
        "transport": backend.as_ref().map(ParamBackend::transport),
        "write_enabled": readable && cfg.write_enabled && !state.config.read_only.enabled,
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

#[derive(Deserialize, Default)]
pub struct ScreenQuery {
    /// Relire les paramètres sur les cartes au lieu de ceux en mémoire (moins de 10 min).
    #[serde(default)]
    pub refresh: bool,
}

/// GET /api/v1/bms/:id/can/screen/:screen[?refresh=true] — lit tous les champs d'un écran.
pub async fn get_screen(
    Path((id, screen)): Path<(String, String)>,
    Query(q): Query<ScreenQuery>,
    State(state): State<AppState>,
) -> Response {
    let Some(screen) = catalog::Screen::parse(&screen) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Écran inconnu" }))).into_response();
    };
    let Some(client) = ParamBackend::get(&state).await else {
        return conflict("Lecture des paramètres indisponible ([bms_can] : ni rs485_port, ni transmit = true)");
    };
    let snap = match require_bms(&state, &id).await {
        Ok(s) => s,
        Err(e) => return e,
    };
    match client.read_screen(snap.address, screen, q.refresh).await {
        Ok(r) => Json(json!({ "bms": format!("{:#04x}", snap.address), "reading": r })).into_response(),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "error": e }))).into_response(),
    }
}

/// Contrôles communs aux écritures, commandes et mise à l'heure. `Err` = réponse HTTP à renvoyer.
pub async fn write_guard(state: &AppState, id: &str, password: &str, confirm: bool) -> Result<(ParamBackend, u8), Response> {
    let cfg = &state.config.bms_can;
    if !(cfg.enabled && cfg.write_enabled) {
        return Err(conflict("Écritures BMS désactivées ([bms_can] write_enabled = false)"));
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
    let Some(client) = ParamBackend::get(state).await else {
        return Err(conflict("Accès aux paramètres des BMS indisponible"));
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
    if let Err(e) = client.check(field, &input) {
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

/// Attente maximale du nouvel état d'un MOS dans les données temps réel.
const MOS_CONFIRM_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// Commande MOS accusée : attend que deux blocs temps réel reçus après la commande, consécutifs,
/// montrent le nouvel état. Après une commande, la carte peut se taire 14 à 45 s (rechargement
/// des données de son BMS, relevé du 03/12/2026).
async fn confirm_mos(state: &AppState, pack: u8, chg: bool, on: bool) -> bool {
    let Some(decoder) = state.can_decoder.read().await.clone() else { return false };
    let sent_at = std::time::Instant::now();
    let mut last_block = None;
    let mut seen = 0;
    while sent_at.elapsed() < MOS_CONFIRM_FOR {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let (live, at) = {
            let d = decoder.lock().unwrap_or_else(|e| e.into_inner());
            (d.live(pack), d.status_at(pack))
        };
        let Some(at) = at.filter(|&t| t > sent_at && Some(t) != last_block) else { continue };
        last_block = Some(at);
        let mos = live.and_then(|l| if chg { l.chg_mos } else { l.dsg_mos });
        if mos == Some(on) {
            seen += 1;
            if seen >= 2 {
                return true;
            }
        } else {
            seen = 0;
        }
    }
    false
}

/// POST /api/v1/bms/:id/can/command — commande de l'écran Engineering (manuel, un pack).
/// Commandes MOS : 200 seulement si le nouvel état est constaté dans les données du pack.
pub async fn post_command(Path(id): Path<String>, State(state): State<AppState>, Json(body): Json<CommandCmd>) -> Response {
    let (client, pack) = match write_guard(&state, &id, &body.password, body.confirm).await {
        Ok(g) => g,
        Err(e) => return e,
    };
    let Some(cmd) = catalog::command(&body.command) else {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Commande inconnue" }))).into_response();
    };
    match client.send_command(pack, cmd).await {
        Ok(mut r) if r.ack == Some(1) => {
            let Some((chg, on)) = cmd.mos_target() else {
                return Json(json!({ "ok": true, "result": r })).into_response();
            };
            let seen = confirm_mos(&state, pack, chg, on).await;
            r.confirmed = Some(seen);
            if seen {
                Json(json!({ "ok": true, "result": r })).into_response()
            } else {
                (StatusCode::BAD_GATEWAY, Json(json!({
                    "ok": false,
                    "error": format!(
                        "Commande accusée, mais le nouvel état du MOS n'est pas visible dans les données du pack après {} s — vérifier le pack",
                        MOS_CONFIRM_FOR.as_secs()
                    ),
                    "result": r,
                }))).into_response()
            }
        }
        Ok(r) => (StatusCode::BAD_GATEWAY, Json(json!({
            "ok": false,
            "error": "Commande sans accusé positif — vérifier l'état du pack",
            "result": r,
        }))).into_response(),
        Err(e) => (StatusCode::GATEWAY_TIMEOUT, Json(json!({ "ok": false, "error": e }))).into_response(),
    }
}
