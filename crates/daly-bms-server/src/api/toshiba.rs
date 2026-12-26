//! API climatiseurs Toshiba (Shorai) — page /dashboard/toshiba.
//!
//! GET  /api/v1/toshiba                 → unités connues + image OTA disponible
//! POST /api/v1/toshiba/{node}/command  → commande clim (JSON validé, cf. crate::toshiba)
//! POST /api/v1/toshiba/{node}/ota      → lance une mise à jour OTA ({"confirm": true})
//! GET  /api/v1/toshiba/rules           → configuration + statut des règles (energy-manager)
//! PUT  /api/v1/toshiba/rules           → refusé (409) : réglages dans les automatismes de home-rules
//! POST /api/v1/toshiba/rules/{node}/suspend → {"mode":"next_slot"|"manual"|"none"}
//! POST /api/v1/toshiba/rules/{node}/mode    → refusé (409) : pilotage dans les automatismes
//!
//! Tâche de fond : [`run_suspension_expiry`] lève les suspensions « prochain créneau » échues.
//!
//! Chaque commande et chaque changement de règle réussi publie aussi un événement du socle
//! avec son origine (page, adresse, navigateur ; voir [`crate::socle_evenements`]).

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;

use crate::socle_evenements::{self as evt, Origine};
use crate::state::AppState;
use crate::toshiba::{self, CommandRequest, TOPIC_PREFIX};
use socle::evenement::{Auteur, Evenement};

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
    origine: Origine,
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
            tracing::info!("[Toshiba] commande {topic} : {payload} ({origine})");
            let charge = serde_json::from_str(&payload).unwrap_or_else(|_| json!({}));
            evt::publier(&state, vec![evt::commande_toshiba(&node, charge, &origine)]);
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

// ---------------------------------------------------------------------------
// Règles (energy-manager logic/toshiba_ac/schedule.rs)
// ---------------------------------------------------------------------------

use crate::toshiba_rules::{self as rules, RulesConfig, SuspendKind};

/// Configuration en vigueur (retenue), désérialisée.
async fn current_rules(state: &AppState) -> Result<RulesConfig, Response> {
    let cfg = state.toshiba_rules.read().await.config.clone();
    let Some(v) = cfg else {
        return Err(error(
            StatusCode::CONFLICT,
            "configuration des règles pas encore publiée (energy-manager : toshiba_ac.rules_enabled)",
        ));
    };
    serde_json::from_value(v).map_err(|e| error(StatusCode::CONFLICT, format!("configuration retenue illisible : {e}")))
}

/// Publie la configuration (retenue), puis, si elle est acceptée, les événements qui
/// décrivent le changement.
async fn publish_rules(state: &AppState, cfg: &RulesConfig, evenements: Vec<Evenement>) -> Response {
    if let Err(e) = cfg.validate() {
        return error(StatusCode::BAD_REQUEST, e);
    }
    let payload = match serde_json::to_string(cfg) {
        Ok(p) => p,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let mqtt = &state.config.mqtt;
    match toshiba::publish_retained(&mqtt.host, mqtt.port, rules::CONFIG_TOPIC, payload).await {
        Ok(()) => {
            // Mise à jour immédiate du cache (l'écho retenu suit).
            state.toshiba_rules.write().await.config = serde_json::to_value(cfg).ok();
            let modes: Vec<String> = cfg.units.iter().map(|(n, u)| format!("{n}={:?}", cfg.unit_mode(u))).collect();
            tracing::info!("[Toshiba] règles publiées (budget {} W, {})", cfg.budget_w, modes.join(" "));
            evt::publier(state, evenements);
            Json(json!({ "ok": true, "config": cfg })).into_response()
        }
        Err(e) => error(StatusCode::BAD_GATEWAY, e),
    }
}

/// GET /api/v1/toshiba/rules
pub async fn get_rules(State(state): State<AppState>) -> Response {
    let cache = state.toshiba_rules.read().await.clone();
    Json(json!({
        "now": Utc::now(),
        "config": cache.config,
        "status": cache.status,
        "status_at": cache.status_at,
    }))
    .into_response()
}

/// Les réglages des règles (saison, budget, délais, pilotage et priorité de chaque unité,
/// créneaux) sont gérés par les automatismes de home-rules, qui publient la configuration.
const REGLES_AUTOMATISMES: &str = "règles gérées par les automatismes de home-rules : programme \
toshiba-reglages-programme (saison, budget, délais, pilotage, priorité) et table toshiba-reglages \
(créneaux), page Automatismes";

/// PUT /api/v1/toshiba/rules — refusé (409), voir [`REGLES_AUTOMATISMES`].
pub async fn put_rules(origine: Origine) -> Response {
    tracing::info!("[Toshiba] modification des règles refusée ({origine}) : réglées dans les automatismes");
    error(StatusCode::CONFLICT, REGLES_AUTOMATISMES)
}

#[derive(Deserialize)]
pub struct SuspendRequest {
    /// `next_slot` (jusqu'au prochain créneau), `manual` (jusqu'à réactivation), `none`.
    pub mode: String,
}

/// POST /api/v1/toshiba/rules/{node}/suspend
pub async fn suspend_rule(
    State(state): State<AppState>,
    Path(node): Path<String>,
    origine: Origine,
    Json(req): Json<SuspendRequest>,
) -> Response {
    let kind = match req.mode.as_str() {
        "next_slot" => Some(SuspendKind::NextSlot),
        "manual" => Some(SuspendKind::Manual),
        "none" => None,
        other => return error(StatusCode::BAD_REQUEST, format!("mode « {other} » refusé (next_slot, manual, none)")),
    };
    let mut cfg = match current_rules(&state).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(e) = cfg.set_suspension(&node, kind, chrono::Local::now().naive_local()) {
        return error(StatusCode::NOT_FOUND, e);
    }
    tracing::info!("[Toshiba] règle {node} : suspension {} ({origine})", req.mode);
    let texte = match kind {
        Some(SuspendKind::NextSlot) => "suspendue jusqu'au créneau suivant",
        Some(SuspendKind::Manual) => "suspendue jusqu'à réactivation",
        None => "suspension levée",
    };
    let e = evt::changement_regle(&format!("toshiba:{node}"), Auteur::Utilisateur, &origine.0, format!("{node} : {texte}"), None);
    publish_rules(&state, &cfg, vec![e]).await
}

/// Toutes les 60 s : lève les suspensions « jusqu'au prochain créneau » échues et
/// republie la configuration (voir [`RulesConfig::expire_suspensions`]). Ne se termine
/// jamais.
pub async fn run_suspension_expiry(state: AppState) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let Ok(mut cfg) = current_rules(&state).await else { continue };
        let expired = cfg.expire_suspensions(chrono::Local::now().naive_local());
        if expired.is_empty() {
            continue;
        }
        tracing::info!("[Toshiba] suspension échue levée : {} (la règle a repris)", expired.join(", "));
        let evenements = expired
            .iter()
            .map(|node| {
                evt::changement_regle(
                    &format!("toshiba:{node}"),
                    Auteur::Service,
                    "daly-bms-server (levée automatique d'une suspension échue)",
                    format!("{node} : suspension échue levée, la règle a repris"),
                    None,
                )
            })
            .collect();
        let r = publish_rules(&state, &cfg, evenements).await;
        if !r.status().is_success() {
            tracing::warn!("[Toshiba] levée de suspension non publiée (HTTP {})", r.status());
        }
    }
}

/// POST /api/v1/toshiba/rules/{node}/mode — refusé (409) : le pilotage de chaque unité
/// (automatique, observation, manuel) se règle dans le programme toshiba-reglages-programme.
pub async fn set_rule_mode(Path(node): Path<String>, origine: Origine) -> Response {
    tracing::info!("[Toshiba] mode de {node} refusé ({origine}) : réglé dans les automatismes");
    error(StatusCode::CONFLICT, REGLES_AUTOMATISMES)
}

