//! API HTTP et fichiers de l'éditeur. Pas d'authentification (décision de l'utilisateur du
//! 17/12/2026 : réseau local seulement). En-têtes COOP/COEP sur toutes les réponses : le moteur
//! WASM de l'éditeur GoRules les exige.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::{Path as Chemin, Query, Request, State};
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

use crate::automatisme::Etat;
use crate::runtime::{ErreurApi, Message, Requete};

#[derive(Clone)]
struct Partage {
    tx: mpsc::Sender<Message>,
    ui: PathBuf,
}

async fn demander(e: &Partage, requete: Requete) -> Response {
    let (reponse, rx) = oneshot::channel();
    if e.tx.send(Message::Api { requete, reponse }).await.is_err() {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"erreur": "service arrêté"}))).into_response();
    }
    match rx.await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(ErreurApi { statut, message, details })) => {
            let code = StatusCode::from_u16(statut).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            (code, Json(json!({"erreur": message, "details": details}))).into_response()
        }
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"erreur": "service arrêté"}))).into_response(),
    }
}

#[derive(Deserialize)]
struct ParamsJournal {
    automatisme: Option<String>,
    limite: Option<u32>,
    details: Option<bool>,
}

#[derive(Deserialize)]
struct CorpsEtat {
    etat: Etat,
}

#[derive(Deserialize)]
struct CorpsConsigne {
    valeur: Value,
}

#[derive(Deserialize)]
struct CorpsVersion {
    version: i64,
}

#[derive(Deserialize)]
struct CorpsSimulation {
    contenu: Value,
    declencheur: Option<Value>,
    entree: Option<Value>,
}

pub fn routeur(tx: mpsc::Sender<Message>, ui: PathBuf) -> Router {
    let e = Partage { tx, ui };
    Router::new()
        .route("/api/sante", get(|State(e): State<Partage>| async move { demander(&e, Requete::Sante).await }))
        .route("/api/objets", get(|State(e): State<Partage>| async move { demander(&e, Requete::Objets).await }))
        .route(
            "/api/programmes/blocs",
            get(|| async {
                match crate::programme::descripteurs_blocs() {
                    Ok(v) => Json(v).into_response(),
                    Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"erreur": e}))).into_response(),
                }
            }),
        )
        .route(
            "/api/lieux",
            get(|State(e): State<Partage>| async move { demander(&e, Requete::Lieux).await })
                .put(|State(e): State<Partage>, Json(v): Json<Value>| async move { demander(&e, Requete::EcrireLieux(v)).await }),
        )
        .route(
            "/api/automatismes",
            get(|State(e): State<Partage>| async move { demander(&e, Requete::Liste).await })
                .post(|State(e): State<Partage>, Json(v): Json<Value>| async move { demander(&e, Requete::Creer(v)).await }),
        )
        .route(
            "/api/automatismes/{id}",
            get(|State(e): State<Partage>, Chemin(id): Chemin<String>| async move { demander(&e, Requete::Lire(id)).await })
                .put(|State(e): State<Partage>, Chemin(id): Chemin<String>, Json(v): Json<Value>| async move {
                    if v.pointer("/santuario/id").and_then(Value::as_str) != Some(id.as_str()) {
                        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"erreur": "santuario.id différent de l'adresse"})))
                            .into_response();
                    }
                    demander(&e, Requete::Ecrire { contenu: v, origine: "editeur" }).await
                })
                .delete(|State(e): State<Partage>, Chemin(id): Chemin<String>| async move {
                    demander(&e, Requete::Supprimer(id)).await
                }),
        )
        .route(
            "/api/automatismes/{id}/etat",
            post(|State(e): State<Partage>, Chemin(id): Chemin<String>, Json(c): Json<CorpsEtat>| async move {
                demander(&e, Requete::ChangerEtat { id, etat: c.etat }).await
            }),
        )
        .route(
            "/api/automatismes/{id}/direct",
            get(|State(e): State<Partage>, Chemin(id): Chemin<String>| async move { demander(&e, Requete::Direct(id)).await }),
        )
        .route(
            "/api/automatismes/{id}/consignes/{bloc}",
            axum::routing::put(
                |State(e): State<Partage>, Chemin((id, bloc)): Chemin<(String, String)>, Json(c): Json<CorpsConsigne>| async move {
                    demander(&e, Requete::Consigne { id, bloc, valeur: c.valeur }).await
                },
            ),
        )
        .route(
            "/api/automatismes/{id}/versions",
            get(|State(e): State<Partage>, Chemin(id): Chemin<String>| async move { demander(&e, Requete::Versions(id)).await }),
        )
        .route(
            "/api/automatismes/{id}/versions/{v}",
            get(|State(e): State<Partage>, Chemin((id, version)): Chemin<(String, i64)>| async move {
                demander(&e, Requete::Version { id, version }).await
            }),
        )
        .route(
            "/api/automatismes/{id}/restaurer",
            post(|State(e): State<Partage>, Chemin(id): Chemin<String>, Json(c): Json<CorpsVersion>| async move {
                demander(&e, Requete::Restaurer { id, version: c.version }).await
            }),
        )
        .route(
            "/api/tester",
            post(|State(e): State<Partage>, Json(v): Json<Value>| async move { demander(&e, Requete::Tester(v)).await }),
        )
        .route(
            "/api/simuler",
            post(|State(e): State<Partage>, Json(c): Json<CorpsSimulation>| async move {
                demander(&e, Requete::Simuler { contenu: c.contenu, declencheur: c.declencheur, entree: c.entree }).await
            }),
        )
        .route("/api/relire", post(|State(e): State<Partage>| async move { demander(&e, Requete::Relire).await }))
        .route(
            "/api/journal",
            get(|State(e): State<Partage>, Query(p): Query<ParamsJournal>| async move {
                demander(
                    &e,
                    Requete::Journal {
                        automatisme: p.automatisme,
                        limite: p.limite.unwrap_or(100),
                        details: p.details.unwrap_or(false),
                    },
                )
                .await
            }),
        )
        .fallback(fichier)
        .layer(middleware::from_fn(entetes))
        .with_state(e)
}

async fn entetes(req: Request, next: Next) -> Response {
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    h.insert("cross-origin-embedder-policy", HeaderValue::from_static("require-corp"));
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    r
}

fn type_mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

const ATTENTE: &str = "<!DOCTYPE html><html lang=\"fr\"><meta charset=\"utf-8\"><title>home-rules</title>\
<body style=\"font-family:sans-serif;margin:2em\"><h1>Moteur de règles de la maison</h1>\
<p>Éditeur non installé. API : <a href=\"/api/sante\">/api/sante</a>, <a href=\"/api/automatismes\">/api/automatismes</a>, \
<a href=\"/api/objets\">/api/objets</a>, <a href=\"/api/journal\">/api/journal</a>.</p></body></html>";

/// Fichiers construits de l'éditeur ; une adresse sans extension rend `index.html` (page
/// unique). Les chemins qui sortent du dossier sont refusés.
async fn fichier(State(e): State<Partage>, uri: Uri) -> Response {
    let rel = uri.path().trim_start_matches('/');
    let rel = Path::new(rel);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut p = e.ui.join(rel);
    if rel.as_os_str().is_empty() || (rel.extension().is_none() && !p.is_file()) {
        // L'éditeur graphique des programmes (F14) a sa propre page, sous /programmes.
        p = e.ui.join(if rel.starts_with("programmes") { "programmes/index.html" } else { "index.html" });
    }
    match tokio::fs::read(&p).await {
        Ok(octets) => {
            let cache = if p.file_name().is_some_and(|n| n == "index.html") { "no-cache" } else { "max-age=86400" };
            Response::builder()
                .header(header::CONTENT_TYPE, type_mime(&p))
                .header(header::CACHE_CONTROL, cache)
                .body(Body::from(octets))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) if p.ends_with("index.html") => {
            ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], ATTENTE).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
