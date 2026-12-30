//! API du relais, pour santuario-maison seulement (127.0.0.1). Toute erreur est une phrase en français.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::modele::{Piece, Zone};
use crate::relais::{maintenant, Changement, Refus, Relais};
use crate::VERSION;

type Etat = State<Arc<Relais>>;
type Rendu = Result<Json<Value>, Refus>;

impl IntoResponse for Refus {
    fn into_response(self) -> Response {
        let (code, texte) = match self {
            Refus::Demande(t) => (StatusCode::UNPROCESSABLE_ENTITY, t),
            Refus::Inconnu => (StatusCode::NOT_FOUND, "Ce radar n’est plus dans la liste.".into()),
            Refus::Conflit(t) => (StatusCode::CONFLICT, t),
            // Le relais vit, c'est la carte qui ne répond pas.
            Refus::Carte(t) => (StatusCode::BAD_GATEWAY, t),
            Refus::Interne => (StatusCode::INTERNAL_SERVER_ERROR, "Le relais des radars a rencontré une erreur.".into()),
        };
        (code, Json(json!({"erreur": texte}))).into_response()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ajout {
    adresse: String,
    nom: Option<String>,
}
#[derive(Deserialize)]
struct Duree {
    heures: Option<i64>,
}

pub fn routeur(r: Arc<Relais>) -> Router {
    let fait = || Json(json!({"ok": true}));
    Router::new()
        .route("/api/sante", get(|State(r): Etat| async move { Json(json!({"service": "santuario-radars", "commit": VERSION, "radars": r.tous().len()})) }))
        .route("/api/v1/radars", get(|State(r): Etat| async move { Json(json!({"ts": maintenant(), "radars": r.tous().iter().map(|x| x.document()).collect::<Vec<_>>()})) })
            .post(|State(r): Etat, Json(a): Json<Ajout>| async move { Rendu::Ok(Json(r.ajouter(&a.adresse, a.nom.as_deref()).await?.document())) }))
        .route("/api/v1/radars/essai", post(|State(r): Etat, Json(a): Json<Ajout>| async move { Rendu::Ok(Json(r.essayer(&a.adresse).await?.0)) }))
        .route("/api/v1/radars/{id}", put(move |State(r): Etat, Path(id): Path<String>, Json(c): Json<Changement>| async move { r.changer(&id, c).await?; Rendu::Ok(fait()) })
            .delete(move |State(r): Etat, Path(id): Path<String>| async move { r.retirer(&id).await?; Rendu::Ok(fait()) }))
        .route("/api/v1/radars/{id}/points", get(|State(r): Etat, Path(id): Path<String>| async move { Rendu::Ok(Json(r.un(&id)?.nuage())) }))
        .route("/api/v1/radars/{id}/carte", get(|State(r): Etat, Path(id): Path<String>, Query(d): Query<Duree>| async move { Rendu::Ok(Json(r.carte(&id, d.heures.unwrap_or(24)).await?)) }))
        .route("/api/v1/radars/{id}/reglages", get(|State(r): Etat, Path(id): Path<String>| async move { Rendu::Ok(Json(r.reglages(&id).await?)) })
            .put(move |State(r): Etat, Path(id): Path<String>, Json(d): Json<Map<String, Value>>| async move { r.regler(&id, &d).await?; Rendu::Ok(fait()) }))
        .route("/api/v1/radars/{id}/zones", put(move |State(r): Etat, Path(id): Path<String>, Json(z): Json<Vec<Zone>>| async move { r.poser_zones(&id, &z).await?; Rendu::Ok(fait()) }))
        .route("/api/v1/radars/{id}/piece", put(move |State(r): Etat, Path(id): Path<String>, Json(p): Json<Piece>| async move { r.poser_piece(&id, p).await?; Rendu::Ok(fait()) }))
        .route("/api/v1/radars/{id}/redemarrer", post(move |State(r): Etat, Path(id): Path<String>| async move { r.redemarrer(&id).await?; Rendu::Ok(fait()) }))
        .layer(DefaultBodyLimit::max(8 * 1024))
        .with_state(r)
}
