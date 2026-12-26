//! API (boucle locale) et page de navigation. Les actions (`POST`) relisent les dossiers et
//! la file de l'enceinte ; `lecteur/…` commande l'enceinte si `[lecteur]` est configuré.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::lecteur::Lecteur;
use crate::scan::{maintenant, Partage};
use crate::sonos;
use crate::stockage::{Demande, Stockage};

/// Exigé sur les actions : un autre site ouvert dans le navigateur ne peut pas l'envoyer.
const ENTETE: &str = "x-santuario";

fn erreur(code: StatusCode, m: impl ToString) -> Response {
    (code, Json(json!({"erreur": m.to_string()}))).into_response()
}

async fn lire<T: Send + 'static>(
    p: Partage, f: impl FnOnce(&mut Stockage) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(move || f(&mut p.base())).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, e)),
        Err(e) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

async fn etat(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    let ko: Vec<Value> = p
        .injoignables
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(n, e)| json!({"dossier": n, "erreur": e}))
        .collect();
    let (en_cours, sonos) = (p.en_cours(), p.config.sonos.is_some());
    let sources = lire(p, |b| b.bilan()).await?;
    Ok(Json(json!({"version": env!("CARGO_PKG_VERSION"), "passage_en_cours": en_cours, "enceinte_configuree": sonos,
        "sources": sources, "dossiers_injoignables": ko})))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Params {
    q: String,
    source: Option<String>,
    liste: Option<i64>,
    album: Option<String>,
    doublons: bool,
    limite: Option<i64>,
    decalage: Option<i64>,
}

async fn titres(State(p): State<Partage>, Query(q): Query<Params>) -> Result<Json<Value>, Response> {
    let d = Demande {
        texte: q.q,
        source: q.source.filter(|s| !s.is_empty()),
        liste: q.liste,
        album: q.album,
        doublons: q.doublons,
        limite: q.limite.unwrap_or(100).clamp(1, 500),
        decalage: q.decalage.unwrap_or(0).max(0),
    };
    let (titres, total) = lire(p, move |b| b.chercher(&d)).await?;
    Ok(Json(json!({"total": total, "titres": titres})))
}

async fn albums(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    Ok(Json(json!({"albums": lire(p, |b| b.albums()).await?})))
}

async fn listes(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    Ok(Json(json!({"listes": lire(p, |b| b.listes()).await?})))
}

async fn doublons(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    Ok(Json(json!({"doublons": lire(p, |b| b.doublons()).await?})))
}

async fn pochette(State(p): State<Partage>, Path(id): Path<i64>) -> Result<Response, Response> {
    let (mime, image) = lire(p, move |b| b.pochette(id)).await?.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "sans pochette"))?;
    let tetes = [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=3600".into())];
    Ok((tetes, [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")], image).into_response())
}

fn autoriser(h: &HeaderMap) -> Result<(), Response> {
    h.contains_key(ENTETE).then_some(()).ok_or_else(|| erreur(StatusCode::FORBIDDEN, "en-tête X-Santuario absent"))
}

async fn passer(State(p): State<Partage>, h: HeaderMap) -> Result<Response, Response> {
    autoriser(&h)?;
    if p.en_cours() {
        return Err(erreur(StatusCode::CONFLICT, "un passage est déjà en cours"));
    }
    tokio::task::spawn_blocking(move || p.passer());
    Ok((StatusCode::ACCEPTED, Json(json!({"passage": "lancé"}))).into_response())
}

#[derive(Deserialize)]
struct Import {
    nom: String,
}

/// Enregistre les titres YouTube Music de la file de l'enceinte sous un nom de liste.
async fn importer(State(p): State<Partage>, h: HeaderMap, Json(i): Json<Import>) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    let nom = i.nom.trim().to_string();
    if nom.is_empty() || nom.chars().count() > 100 {
        return Err(erreur(StatusCode::BAD_REQUEST, "nom de liste : de 1 à 100 caractères"));
    }
    let hote = p.config.sonos.as_ref().map(|s| s.adresse.clone());
    let hote = hote.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "enceinte non configurée"))?;
    let (titres, file) = sonos::file(&hote).await.map_err(|e| erreur(StatusCode::BAD_GATEWAY, format!("enceinte : {e:#}")))?;
    if titres.is_empty() {
        return Err(erreur(StatusCode::CONFLICT, "aucun titre YouTube Music dans la file de l'enceinte"));
    }
    let (n, l) = (titres.len(), nom.clone());
    let distincts = lire(p, move |b| b.poser_liste(&l, &titres, maintenant())).await?;
    Ok(Json(json!({"liste": nom, "titres": n, "distincts": distincts, "file": file})))
}

#[derive(Clone)]
struct Commande(Partage, Option<Arc<Lecteur>>);

#[derive(Deserialize, Default)]
#[serde(default)]
struct Ordre {
    titre: Option<i64>,
    volume: Option<u8>,
}

async fn etat_lecteur(State(c): State<Commande>) -> Result<Response, Response> {
    let l = c.1.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "lecteur non configuré"))?;
    let e = l.etat(&c.0).await.map_err(|e| erreur(StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    Ok(Json(e).into_response())
}

async fn commander(
    State(c): State<Commande>, Path(action): Path<String>, h: HeaderMap, Json(o): Json<Ordre>,
) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    let l = c.1.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "lecteur non configuré"))?;
    let manque = |x: &str| erreur(StatusCode::BAD_REQUEST, format!("{x} manquant"));
    match action.as_str() {
        "jouer" => l.jouer(c.0, o.titre.ok_or_else(|| manque("titre"))?, o.volume, l.clone()).await,
        "pause" => l.pause().await,
        "reprendre" => l.reprendre().await,
        "volume" => l.volume(o.volume.ok_or_else(|| manque("volume"))?).await,
        "restaurer" => l.restaurer().await,
        _ => return Err(erreur(StatusCode::NOT_FOUND, "action inconnue")),
    }
    .map_err(|e| erreur(StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    tracing::info!("lecteur : {action} titre={:?} volume={:?}", o.titre, o.volume);
    Ok(Json(json!({"fait": action})))
}

pub fn routeur(p: Partage, l: Option<Arc<Lecteur>>) -> Router {
    let commandes = Router::new()
        .route("/api/v1/musique/lecteur", get(etat_lecteur))
        .route("/api/v1/musique/lecteur/{action}", post(commander))
        .with_state(Commande(p.clone(), l));
    Router::new()
        .route("/", get(|| async { Html(include_str!("page.html")) }))
        .route("/api/v1/musique/etat", get(etat))
        .route("/api/v1/musique/titres", get(titres))
        .route("/api/v1/musique/titres/{id}/pochette", get(pochette))
        .route("/api/v1/musique/albums", get(albums))
        .route("/api/v1/musique/listes", get(listes))
        .route("/api/v1/musique/doublons", get(doublons))
        .route("/api/v1/musique/passage", post(passer))
        .route("/api/v1/musique/listes/import-sonos", post(importer))
        .with_state(p)
        .merge(commandes)
}
