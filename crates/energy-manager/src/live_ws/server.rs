/// HTTP + WebSocket server for energy-manager.
///
/// Routes:
///   GET  /live                       — WebSocket live event stream
///   GET  /health                     — health check
///   GET  /api/water-heater           — current water heater state (JSON)
///   POST /api/v1/em/water_heater/manuel — mode manuel pour une durée {"mode":"TURBO","duree_min":120}, {"mode":"AUTO"} pour finir
///   POST /api/water-heater/mode      — set mode ("HEAT_PUMP" | "VACATION" | "TURBO")
///   GET  /api/rules-status           — aggregated decision status for monitor.html
///   POST /api/v1/em/rules/reload     — recharge à chaud les seuils {"name":"water_heater"}
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Json, State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tracing::info;

use crate::config::{DeyeConfig, ToshibaAcConfig, WaterHeaterConfig};
use crate::logic::deye_command::reglages as deye_reglages;
use crate::http_clients::lg_thinq::LgThinqClient;
use crate::bus::AppBus;
use crate::logic::water_heater::{manuel, seuils};
use crate::types::{EnergyState, LiveEvent, WaterHeaterMode, WaterHeaterRuleStatus};
use chrono::{DateTime, Utc};

#[derive(Clone)]
struct ServerState {
    tx:          broadcast::Sender<LiveEvent>,
    state:       Arc<RwLock<EnergyState>>,
    lg:          Option<Arc<LgThinqClient>>,
    wh_cfg:      Arc<RwLock<WaterHeaterConfig>>,
    ta_cfg:      Arc<RwLock<ToshibaAcConfig>>,
    /// Seuils du chauffe-eau publiés par home-rules (phase 9.3).
    seuils:      seuils::Partage,
    /// Réglages de la coupure DEYE (phase 9.4).
    deye:        deye_reglages::Partage,
    bus:         AppBus,
}

pub async fn serve(
    bind: &str,
    live_tx: broadcast::Sender<LiveEvent>,
    state: Arc<RwLock<EnergyState>>,
    lg: Option<Arc<LgThinqClient>>,
    wh_cfg: Arc<RwLock<WaterHeaterConfig>>,
    ta_cfg: Arc<RwLock<ToshibaAcConfig>>,
    seuils: seuils::Partage,
    deye: deye_reglages::Partage,
    bus: AppBus,
) {
    let srv = ServerState { tx: live_tx, state, lg, wh_cfg, ta_cfg, seuils, deye, bus };

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(origine_permise))
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/live",                         get(ws_handler))
        .route("/health",                       get(health_handler))
        .route("/api/water-heater",             get(wh_status_handler))
        .route("/api/water-heater/mode",        post(wh_set_mode_handler))
        .route("/api/v1/em/water_heater/manuel", post(wh_manuel_handler))
        .route("/api/rules-status",             get(rules_status_handler))
        .route("/api/v1/em/rules/reload",       post(rules_reload_handler))
        .with_state(srv)
        .layer(cors);

    let addr: SocketAddr = bind.parse().unwrap_or_else(|_| "0.0.0.0:8081".parse().unwrap());
    info!("Energy-manager HTTP server listening on {addr}");

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("Cannot bind {addr}: {e}");
            return;
        }
    };
    if let Err(e) = axum::serve(listener, app).await {
        tracing::error!("HTTP server error: {e}");
    }
}

// ---------------------------------------------------------------------------
// Water heater REST handlers
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct WaterHeaterStatus {
    mode:             String,
    current_temp_c:   Option<f64>,
    target_temp_c:    Option<f64>,
    lg_enabled:       bool,
}

async fn wh_status_handler(State(srv): State<ServerState>) -> Response {
    let s = srv.state.read().await;
    let status = WaterHeaterStatus {
        mode:           s.water_heater_mode.to_lg_str().to_string(),
        current_temp_c: s.water_heater_temp_c,
        target_temp_c:  s.water_heater_target_c,
        lg_enabled:     srv.lg.is_some(),
    };
    Json(status).into_response()
}

#[derive(Deserialize)]
struct SetModeRequest {
    mode: String,
}

async fn wh_set_mode_handler(
    State(srv): State<ServerState>,
    Json(body): Json<SetModeRequest>,
) -> Response {
    let Some(lg) = srv.lg else {
        return (StatusCode::SERVICE_UNAVAILABLE, "LG ThinQ not configured").into_response();
    };
    let mode = WaterHeaterMode::from_lg_str(&body.mode);
    if let Err(e) = lg.set_mode(mode).await {
        return (StatusCode::BAD_GATEWAY, format!("LG error: {e}")).into_response();
    }
    {
        let mut s = srv.state.write().await;
        s.water_heater_mode = mode;
    }
    (StatusCode::OK, "ok").into_response()
}

/// Mode manuel pour une durée, ou retour à la logique (`AUTO`) ; appliqué par la tâche de contrôle,
/// réveillée aussitôt.
async fn wh_manuel_handler(State(srv): State<ServerState>, Json(d): Json<manuel::Demande>) -> Response {
    if srv.lg.is_none() {
        return (StatusCode::SERVICE_UNAVAILABLE, "LG ThinQ not configured").into_response();
    }
    let nouveau = match d.lire(Utc::now()) {
        Ok(n) => n,
        Err(e) => return (StatusCode::UNPROCESSABLE_ENTITY, e).into_response(),
    };
    let par = d.par.as_deref().unwrap_or("?");
    match &nouveau {
        Some(m) => info!("Water heater: mode manuel demandé ({par}) — {}", m.texte()),
        None => info!("Water heater: retour à la logique demandé ({par})"),
    }
    let statut = nouveau.as_ref().map(manuel::Manuel::statut);
    manuel::changer(nouveau, &srv.bus, &srv.state).await;
    Json(serde_json::json!({ "manuel": statut })).into_response()
}

// ---------------------------------------------------------------------------
// Rules reload — rechargement à chaud des seuils (sans redémarrage)
// ---------------------------------------------------------------------------

/// Clés lues une seule fois au démarrage : les modifier exige un redémarrage du service.
const RESTART_ONLY_KEYS: [&str; 3] = ["keepalive_secs", "vm_url", "decision_topic"];
/// Seules clés de `[energy_manager.toshiba_ac]` rechargées à chaud (interrupteur de la phase 6) ;
/// les autres exigent un redémarrage.
const TOSHIBA_HOT_KEYS: [&str; 3] = ["pilotes", "budget_pilote", "decision_max_age_secs"];
/// Seules clés de `[energy_manager.deye]` rechargées à chaud (phase 9.4), lues à chaque évaluation
/// de la coupure (1 s) ; les autres exigent un redémarrage.
const DEYE_HOT_KEYS: [&str; 6] = [
    "reglages_pilote", "freq_high_hz", "freq_hard_hz", "cut_delay_secs", "reenable_delay_secs", "mppt_cut_enabled",
];

#[derive(Deserialize, Default)]
struct ReloadRequest {
    #[serde(default)]
    name: Option<String>,
}

/// Différences `clé: ancien → nouveau` entre deux sections de config sérialisées.
fn config_changes(old: &serde_json::Value, new: &serde_json::Value) -> Vec<String> {
    let (Some(o), Some(n)) = (old.as_object(), new.as_object()) else {
        return Vec::new();
    };
    n.iter()
        .filter(|(k, v)| o.get(*k) != Some(*v))
        .map(|(k, v)| format!("{k}: {} → {v}", o.get(k).map_or("∅".to_string(), |x| x.to_string())))
        .collect()
}

/// POST /api/v1/em/rules/reload — relit et valide le fichier de config, puis remplace
/// la section `[energy_manager.water_heater]` en mémoire (`{"name":"water_heater"}`, défaut),
/// seuils de home-rules réappliqués si `seuils_pilote` = automatismes (phase 9.3).
/// Le control_task en prend un clone à chaque tick → appliqué au prochain cycle (≤ 5 min).
/// `{"name":"toshiba_ac"}` : seulement `pilotes`, `budget_pilote` et `decision_max_age_secs` de
/// `[energy_manager.toshiba_ac]`, lus à chaque évaluation des règles Toshiba (≤ 10 s).
/// `{"name":"deye"}` : seulement `reglages_pilote` et les cinq réglages de la coupure de
/// `[energy_manager.deye]`, lus à chaque évaluation de la coupure (≤ 1 s).
/// Config invalide → 422, la config en service est conservée.
async fn rules_reload_handler(State(srv): State<ServerState>, body: axum::body::Bytes) -> Response {
    let req: ReloadRequest = if body.iter().all(|b| b.is_ascii_whitespace()) {
        ReloadRequest::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(r) => r,
            Err(e) => return (StatusCode::BAD_REQUEST, format!("JSON invalide : {e}")).into_response(),
        }
    };
    let name = req.name.as_deref().unwrap_or("water_heater");
    if name != "water_heater" && name != "toshiba_ac" && name != "deye" {
        return (
            StatusCode::BAD_REQUEST,
            format!("rechargement non supporté pour « {name} » (disponible : water_heater, toshiba_ac, deye)"),
        )
            .into_response();
    }

    let loaded = match tokio::task::spawn_blocking(crate::config::load).await {
        Ok(Ok(cfg)) => cfg,
        Ok(Err(e)) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, format!("config refusée, ancienne conservée : {e:#}"))
                .into_response()
        }
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, format!("lecture config : {e}")).into_response(),
    };
    if name == "deye" {
        let new = loaded.deye;
        let mut e = srv.deye.write().await;
        let as_json = |c: &DeyeConfig| serde_json::to_value(c).unwrap_or(serde_json::Value::Null);
        let changes = config_changes(&as_json(&e.fichier_courant()), &as_json(&new));
        let restart_required: Vec<String> = changes
            .iter()
            .filter_map(|c| c.split(':').next())
            .filter(|k| !DEYE_HOT_KEYS.contains(k))
            .map(str::to_string)
            .collect();
        e.recharger(&new);
        info!("Rules reload deye : {} changement(s) {:?}", changes.len(), changes);
        return Json(serde_json::json!({
            "status": "ok",
            "name": "deye",
            "changes": changes,
            "applied": "reglages_pilote et les cinq réglages de la coupure à la prochaine évaluation (≤ 1 s)",
            "restart_required": restart_required,
        }))
        .into_response();
    }
    if name == "toshiba_ac" {
        let new = loaded.toshiba_ac;
        let mut cur = srv.ta_cfg.write().await;
        let as_json = |c: &ToshibaAcConfig| serde_json::to_value(c).unwrap_or(serde_json::Value::Null);
        let changes = config_changes(&as_json(&cur), &as_json(&new));
        let restart_required: Vec<String> = changes
            .iter()
            .filter_map(|c| c.split(':').next())
            .filter(|k| !TOSHIBA_HOT_KEYS.contains(k))
            .map(str::to_string)
            .collect();
        cur.pilotes = new.pilotes;
        cur.budget_pilote = new.budget_pilote;
        cur.decision_max_age_secs = new.decision_max_age_secs;
        info!("Rules reload toshiba_ac : {} changement(s) {:?}", changes.len(), changes);
        return Json(serde_json::json!({
            "status": "ok",
            "name": "toshiba_ac",
            "changes": changes,
            "applied": "pilotes, budget_pilote et decision_max_age_secs à la prochaine évaluation des règles (≤ 10 s)",
            "restart_required": restart_required,
        }))
        .into_response();
    }
    let mut new = loaded.water_heater;
    // Ordre des verrous : seuils, puis configuration (comme la tâche des seuils).
    let mut etat_seuils = srv.seuils.write().await;
    etat_seuils.recharger(&mut new);
    let mut cur = srv.wh_cfg.write().await;
    let as_json = |c: &WaterHeaterConfig| serde_json::to_value(c).unwrap_or(serde_json::Value::Null);
    let changes = config_changes(&as_json(&cur), &as_json(&new));
    let restart_required: Vec<&str> = RESTART_ONLY_KEYS
        .into_iter()
        .filter(|k| changes.iter().any(|c| c.starts_with(&format!("{k}:"))))
        .collect();
    *cur = new;
    drop(cur);
    drop(etat_seuils);
    info!("Rules reload water_heater : {} changement(s) {:?}", changes.len(), changes);

    Json(serde_json::json!({
        "status": "ok",
        "name": "water_heater",
        "changes": changes,
        "applied": "au prochain cycle de contrôle (≤ 5 min)",
        "restart_required": restart_required,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------
// Rules status — aggregated data for monitor.html cards
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct WaterHeaterCard {
    mode:           String,
    current_temp_c: Option<f64>,
    target_temp_c:  Option<f64>,
    last_read_ts:   Option<DateTime<Utc>>,
    last_change_ts: Option<DateTime<Utc>>,
    send_count:     u32,
    lg_enabled:     bool,
    /// Seuil de température « cible atteinte » (°C) — règle 60°C par défaut.
    temp_max_c:     f64,
    /// Durée de maintien à `temp_max_c` avant de forcer VACATION (secondes).
    temp_max_hold_secs: u64,
    /// Depuis quand la cuve tient `temp_max_c` (None si en-dessous).
    temp_max_since: Option<DateTime<Utc>>,
    /// Vrai quand la cuve tient `temp_max_c` depuis ≥ `temp_max_hold_secs`
    /// → la règle force VACATION.
    temp_max_reached: bool,
    /// Seuils de la règle en service (config rechargeable à chaud ; ceux de home-rules si
    /// `seuils_pilote` = automatismes, voir `seuils`).
    soc_min_pct:         f64,
    irradiance_min_wm2:  f64,
    turbo_soc_enter_pct: f64,
    turbo_soc_exit_pct:  f64,
    discharge_block_w:   f64,
    start_grace_secs:    u64,
    start_grace_max_wh:  f64,
    full_battery_soc_pct: f64,
    /// Renvois de consigne permis avant abandon (`rule.target_resends` au-delà : abandon).
    target_resends_max:  u32,
    /// Seuils de home-rules (phase 9.3) : `pilote` (`seuils_pilote`), `source` des seuils en
    /// service, derniers seuils reçus et leur heure, dernier refus, seuils du fichier.
    seuils:              serde_json::Value,
    /// Dernière décision du control_task : cible, raison, batterie (cycle / minute), verrou,
    /// production bridée, tolérance de démarrage, consigne demandée / écart avec la relue.
    rule:                WaterHeaterRuleStatus,
}

#[derive(Serialize)]
struct ChargeCurrent {
    current_a:    Option<f64>,
    power_assist: Option<i64>,
    last_ts:      Option<DateTime<Utc>>,
}

#[derive(Serialize)]
struct DeyeCard {
    on:              bool,
    /// State-machine state: On / PendingCut / Lockout / Off / PendingRestore
    state:           Option<String>,
    last_change:     Option<DateTime<Utc>>,
    /// Restore held off because the battery is full per the MPPT charge stage (4/5/6).
    /// Sole non-frequency restore gate now (no grid/SmartShunt input); AC frequency
    /// remains the primary restore condition.
    restore_blocked: bool,
    /// Combined islanding predicate (ac_ignore != 1 && ac_connected != 0).
    /// INFORMATIONAL ONLY — no longer part of the DEYE decision (Fréquence + MPPT).
    grid_connected:  bool,
    /// AC-out frequency driving the cut/restore thresholds (Hz): last value received from
    /// `freq_source` (shown even when stale — `freq_stale` then flags it).
    freq_hz:         Option<f64>,
    /// Device whose AC-out frequency drives the decision: "inverter_rs" (AC-2) or "vebus" (AC-1).
    freq_source:     &'static str,
    /// Physical grid connection (ActiveIn/Connected): 1=connected, 0=outage
    ac_connected:    Option<i64>,
    /// MPPT charge stage signals a full battery (the MPPT-based cut driver)
    mppt_full:       bool,
    /// MPPT solar-charger State code per followed instance (3=Bulk, 4=Absorption, 5=Float, 6=Storage…)
    mppt_states:     BTreeMap<u32, Option<i64>>,
    /// AC-frequency telemetry is stale (topic silent) → decision treats it as nominal
    /// (restore allowed; DEYE 51.5 Hz auto-trip is the net). Observability/alerting.
    freq_stale:      bool,
    /// MPPT State telemetry is stale (topic silent) → decision treats battery as NOT full
    /// (does not strand the relay off). Observability/alerting.
    mppt_stale:      bool,
    /// Réglages de la coupure (phase 9.4) : `pilote` (`reglages_pilote`), `source` et réglages
    /// `en_service`, derniers reçus de home-rules et leur heure, dernier refus, ceux du fichier.
    reglages:        serde_json::Value,
}

#[derive(Serialize)]
struct RulesStatus {
    water_heater:   WaterHeaterCard,
    charge_current: ChargeCurrent,
    deye:           DeyeCard,
    /// SmartShunt SOC used by the water heater rule engine (None = not yet received from MQTT)
    soc_pct:        Option<f64>,
    /// Irradiance W/m² used by the water heater rule engine (None = not yet received)
    irradiance_wm2: Option<f64>,
    /// ac_ignore flag from VEBus (0 = grid connected, 1 = grid ignored/off-grid)
    ac_ignore:      Option<i64>,
}

async fn rules_status_handler(State(srv): State<ServerState>) -> Response {
    let etat_seuils = srv.seuils.read().await.clone();
    let deye_statut = srv.deye.read().await.statut();
    let wh_cfg = srv.wh_cfg.read().await.clone();
    let s = srv.state.read().await;
    // « Température cible atteinte » : la cuve tient temp_max_c depuis ≥ hold_secs.
    // Recalculé ici à partir de l'horodatage tenu par le control_task. On exige
    // aussi que la température actuelle soit TOUJOURS ≥ temp_max_c : si elle est
    // déjà redescendue (poller plus rapide que le tick control_task qui efface
    // l'horodatage), la carte ne doit pas afficher « cible atteinte » à tort.
    let temp_max_reached = s.water_heater_temp_max_since
        .map(|since| {
            s.water_heater_temp_c.map(|t| t >= wh_cfg.temp_max_c).unwrap_or(false)
                && (Utc::now() - since).num_seconds().max(0) as u64 >= wh_cfg.temp_max_hold_secs
        })
        .unwrap_or(false);
    let status = RulesStatus {
        water_heater: WaterHeaterCard {
            mode:           s.water_heater_mode.to_lg_str().to_string(),
            current_temp_c: s.water_heater_temp_c,
            target_temp_c:  s.water_heater_target_c,
            last_read_ts:   s.water_heater_last_read,
            last_change_ts: s.water_heater_last_change,
            send_count:     s.water_heater_send_count,
            lg_enabled:     srv.lg.is_some(),
            temp_max_c:     wh_cfg.temp_max_c,
            temp_max_hold_secs: wh_cfg.temp_max_hold_secs,
            temp_max_since: s.water_heater_temp_max_since,
            temp_max_reached,
            soc_min_pct:         wh_cfg.soc_min_pct,
            irradiance_min_wm2:  wh_cfg.irradiance_min_wm2,
            turbo_soc_enter_pct: wh_cfg.turbo_soc_enter_pct,
            turbo_soc_exit_pct:  wh_cfg.turbo_soc_exit_pct,
            discharge_block_w:   wh_cfg.discharge_block_w,
            start_grace_secs:    wh_cfg.start_grace_secs,
            start_grace_max_wh:  wh_cfg.start_grace_max_wh,
            full_battery_soc_pct: wh_cfg.full_battery_soc_pct,
            target_resends_max:  crate::logic::water_heater::MAX_TARGET_RESENDS,
            seuils:              etat_seuils.statut(wh_cfg.seuils_pilote),
            rule:                s.water_heater_rule.clone(),
        },
        charge_current: ChargeCurrent {
            current_a:    s.last_charge_current_a,
            power_assist: s.last_power_assist,
            last_ts:      s.last_charge_ts,
        },
        deye: DeyeCard {
            on:              s.deye_on,
            state:           s.deye_state.clone(),
            last_change:     s.deye_last_change,
            restore_blocked: s.deye_restore_blocked,
            grid_connected:  crate::logic::deye_command::is_grid_connected(s.ac_ignore, s.ac_connected),
            freq_hz:         s.deye_freq_hz,
            freq_source:     s.deye_freq_source,
            ac_connected:    s.ac_connected,
            mppt_full:       s.deye_mppt_full,
            mppt_states:     s.mppts.iter().map(|(i, m)| (*i, m.state)).collect(),
            freq_stale:      s.deye_freq_stale,
            mppt_stale:      s.deye_mppt_stale,
            reglages:        deye_statut,
        },
        soc_pct:        s.soc_pct,
        irradiance_wm2: s.irradiance_wm2,
        ac_ignore:      s.ac_ignore,
    };
    Json(status).into_response()
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

async fn health_handler() -> &'static str {
    "energy-manager ok"
}

// ---------------------------------------------------------------------------
// WebSocket
// ---------------------------------------------------------------------------

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, state.tx))
}

async fn handle_socket(mut socket: WebSocket, tx: broadcast::Sender<LiveEvent>) {
    let mut rx = tx.subscribe();
    loop {
        match rx.recv().await {
            Ok(event) => {
                let json = match serde_json::to_string(&event) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                if socket.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::warn!("WebSocket client lagged {n} events");
            }
            Err(_) => break,
        }
    }
}

/// CORS : seules les pages du Pi5 lui-même (`socle::navigateur`).
fn origine_permise(origine: &axum::http::HeaderValue, demande: &axum::http::request::Parts) -> bool {
    socle::navigateur::meme_machine(origine.to_str().ok(), demande.headers.get(axum::http::header::HOST).and_then(|h| h.to_str().ok()))
}

#[cfg(test)]
mod reload_tests {
    use super::config_changes;
    use serde_json::json;

    #[test]
    fn lists_only_changed_keys() {
        let old = json!({"turbo_soc_enter_pct": 98.0, "turbo_target_c": 60.0, "keepalive_secs": 25});
        let new = json!({"turbo_soc_enter_pct": 97.0, "turbo_target_c": 60.0, "keepalive_secs": 25});
        assert_eq!(config_changes(&old, &new), vec!["turbo_soc_enter_pct: 98.0 → 97.0".to_string()]);
    }

    #[test]
    fn identical_config_has_no_change() {
        let c = json!({"discharge_block_w": 100.0});
        assert!(config_changes(&c, &c).is_empty());
    }
}
