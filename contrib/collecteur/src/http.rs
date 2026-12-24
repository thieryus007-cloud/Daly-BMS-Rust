//! API en lecture seule (boucle locale) :
//! - `GET /api/v1/socle/evenements?appareil=&debut=&fin=&types=&sources=&limite=` ;
//! - `GET /api/v1/socle/traces?appareil=&instant=&avant_min=&apres_min=` : traces de décision
//!   d'un appareil autour d'un instant, assemblées (`socle::trace`), et contexte à cet instant
//!   (dernier état de la règle, dernières décision, commande, relecture, changement,
//!   disponibilité) ;
//! - `GET /api/v1/socle/collecteur` : volume du journal.

use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use socle::evenement::TypeEvenement;

use crate::stockage::{Filtre, Stockage};

pub type Partage = Arc<Mutex<Stockage>>;

const JOUR_MS: i64 = 86_400_000;

pub fn routeur(partage: Partage) -> Router {
    Router::new()
        .route("/api/v1/socle/evenements", get(evenements))
        .route("/api/v1/socle/traces", get(traces))
        .route("/api/v1/socle/collecteur", get(etat))
        .with_state(partage)
}

fn erreur(code: StatusCode, message: impl std::fmt::Display) -> Response {
    (code, Json(json!({ "erreur": message.to_string() }))).into_response()
}

fn liste(s: &Option<String>) -> Vec<String> {
    s.as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect()
}

fn types(s: &Option<String>) -> Result<Vec<TypeEvenement>, String> {
    liste(s)
        .into_iter()
        .map(|t| serde_json::from_value(Value::String(t.clone())).map_err(|_| format!("type inconnu : {t}")))
        .collect()
}

fn maintenant() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Deserialize)]
struct ParamsEvenements {
    appareil: Option<String>,
    debut: Option<i64>,
    fin: Option<i64>,
    types: Option<String>,
    sources: Option<String>,
    limite: Option<u32>,
}

async fn evenements(State(p): State<Partage>, Query(q): Query<ParamsEvenements>) -> Response {
    let types = match types(&q.types) {
        Ok(t) => t,
        Err(e) => return erreur(StatusCode::BAD_REQUEST, e),
    };
    let f = Filtre {
        appareil: q.appareil,
        debut: q.debut,
        fin: q.fin,
        types,
        sources: liste(&q.sources),
        limite: q.limite.unwrap_or(200),
    };
    let lus = p.lock().map_err(|e| e.to_string()).and_then(|s| s.lire(&f).map_err(|e| e.to_string()));
    match lus {
        Ok(evts) => Json(json!({ "evenements": evts })).into_response(),
        Err(e) => erreur(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct ParamsTraces {
    appareil: String,
    instant: Option<i64>,
    avant_min: Option<i64>,
    apres_min: Option<i64>,
}

async fn traces(State(p): State<Partage>, Query(q): Query<ParamsTraces>) -> Response {
    if !socle::ident::objet_valide(&q.appareil) {
        return erreur(StatusCode::BAD_REQUEST, format!("appareil « {} » invalide", q.appareil));
    }
    let instant = q.instant.unwrap_or_else(maintenant);
    let avant = q.avant_min.unwrap_or(30).clamp(0, 24 * 60) * 60_000;
    let apres = q.apres_min.unwrap_or(5).clamp(0, 24 * 60) * 60_000;
    let s = match p.lock() {
        Ok(s) => s,
        Err(e) => return erreur(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let calcul = (|| -> anyhow::Result<Value> {
        let ids = s.traces_de(&q.appareil, instant - avant, instant + apres)?;
        let evts = s.par_traces(&ids)?;
        let mut traces = socle::trace::assembler(&evts, maintenant());
        traces.sort_by_key(|t| t.debut_ts);
        let d = |t: TypeEvenement, source: Option<&str>| s.dernier(&q.appareil, instant, t, source);
        let contexte = json!({
            "etat_regle": d(TypeEvenement::Note, Some("energy-manager"))?,
            "decision_regle": d(TypeEvenement::Decision, Some("energy-manager"))?,
            "decision_home_rules": d(TypeEvenement::Decision, Some("home-rules"))?,
            "changement": d(TypeEvenement::Changement, None)?,
            "commande": d(TypeEvenement::Commande, None)?,
            "relecture": d(TypeEvenement::Relecture, None)?,
            "disponibilite": d(TypeEvenement::Disponibilite, None)?,
        });
        let plus_ancien = s.etat()?.plus_ancien;
        Ok(json!({
            "appareil": q.appareil,
            "instant": instant,
            "fenetre": { "debut": instant - avant, "fin": instant + apres },
            "journal_depuis": plus_ancien,
            "traces": traces,
            "contexte": contexte,
        }))
    })();
    match calcul {
        Ok(v) => Json(v).into_response(),
        Err(e) => erreur(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn etat(State(p): State<Partage>) -> Response {
    let r = p.lock().map_err(|e| e.to_string()).and_then(|s| s.etat().map_err(|e| e.to_string()));
    match r {
        Ok(e) => Json(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "evenements": e.evenements,
            "plus_ancien": e.plus_ancien,
            "plus_recent": e.plus_recent,
            "jours": e.plus_ancien.map(|m| (maintenant() - m) / JOUR_MS),
            "par_type": e.par_type,
        }))
        .into_response(),
        Err(e) => erreur(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
