//! API en lecture (boucle locale) : état du service, prévision contre réel, notes, plan en
//! ombre et comptes rendus. Relayée par home-rules (page Énergie) et lue par santuario-mcp.

use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::coeur::Coeur;

pub type Partage = Arc<Mutex<Coeur>>;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Params {
    passe_h: Option<i64>,
    jours: Option<usize>,
}

/// Essai demandé ; tout absent : la maison d'aujourd'hui.
#[derive(Deserialize)]
struct ParamsEtSi {
    panneaux_kwc: Option<f64>,
    batterie_ah: Option<f64>,
    consommation_pct: Option<f64>,
    chauffe_h: Option<u32>,
}

fn maintenant() -> i64 {
    chrono::Utc::now().timestamp()
}

fn repondre(r: anyhow::Result<Value>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"erreur": e.to_string()}))).into_response(),
    }
}

fn avec<F: FnOnce(&Coeur) -> anyhow::Result<Value>>(p: &Partage, f: F) -> Response {
    match p.lock() {
        Ok(c) => repondre(f(&c)),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"erreur": "état indisponible"}))).into_response(),
    }
}

async fn etat(State(p): State<Partage>) -> Response {
    avec(&p, |c| c.json_etat())
}

async fn prevision(State(p): State<Partage>, Query(q): Query<Params>) -> Response {
    avec(&p, |c| c.json_prevision(q.passe_h.unwrap_or(48), maintenant()))
}

async fn qualite(State(p): State<Partage>, Query(q): Query<Params>) -> Response {
    avec(&p, |c| c.json_qualite(q.jours.unwrap_or(14)))
}

async fn energie(State(p): State<Partage>) -> Response {
    avec(&p, |c| Ok(c.json_plan()))
}

async fn ombre(State(p): State<Partage>, Query(q): Query<Params>) -> Response {
    avec(&p, |c| c.json_ombre(&chrono::Local, q.jours.unwrap_or(14), maintenant()))
}

async fn et_si(State(p): State<Partage>, Query(q): Query<ParamsEtSi>) -> Response {
    let borne = |x: Option<f64>, defaut: f64, a: f64, b: f64| x.filter(|x| x.is_finite()).unwrap_or(defaut).clamp(a, b);
    avec(&p, |c| c.json_et_si(&chrono::Local, borne(q.panneaux_kwc, 0.0, 0.0, 30.0), borne(q.batterie_ah, 0.0, 0.0, 5000.0), borne(q.consommation_pct, 100.0, 20.0, 300.0), q.chauffe_h.map(|h| h.min(23))))
}

pub fn routeur(p: Partage) -> Router {
    Router::new()
        .route("/api/v1/plan/etat", get(etat))
        .route("/api/v1/plan/prevision", get(prevision))
        .route("/api/v1/plan/qualite", get(qualite))
        .route("/api/v1/plan/energie", get(energie))
        .route("/api/v1/plan/ombre", get(ombre))
        .route("/api/v1/plan/et-si", get(et_si))
        .with_state(p)
}
