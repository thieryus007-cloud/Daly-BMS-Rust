//! Plans et maquette de la maison : des fichiers du Pi5, jamais dans le dépôt (docs/dashboards/ecrans/16-maquette.md).

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use tower::ServiceExt;
use tower_http::services::ServeDir;

use crate::releves::Maison;
use crate::web::{erreur, interne, Erreur};

const SOMMAIRE: &str = "maquette.json";
const GENRES: [&str; 3] = ["glb", "svg", "pdf"];

/// Sommaire de la maquette ; aucun niveau si ce Pi5 n'en a pas : l'écran Pièces n'en parle alors pas.
pub async fn sommaire(State(m): State<Arc<Maison>>) -> Result<Json<Value>, Erreur> {
    let (dossier, rien) = (&m.config.plans.dossier, || Ok(Json(json!({"niveaux": []}))));
    if dossier.as_os_str().is_empty() {
        return rien();
    }
    match tokio::fs::read(dossier.join(SOMMAIRE)).await {
        Ok(t) => serde_json::from_slice(&t).map(Json).map_err(|e| interne(anyhow::anyhow!("{SOMMAIRE} : {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => rien(),
        Err(e) => Err(interne(anyhow::anyhow!("{SOMMAIRE} : {e}"))),
    }
}

/// `etage-3.svg` : un nom simple, d'un genre attendu ; ni dossier, ni fichier caché.
fn admis(nom: &str) -> bool {
    nom.rsplit_once('.').is_some_and(|(n, g)| !n.is_empty() && GENRES.contains(&g) && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

/// Un fichier du dossier. Le navigateur le garde, et redemande à chaque fois s'il a changé.
pub async fn fichier(State(m): State<Arc<Maison>>, Path(nom): Path<String>, r: Request) -> Response {
    let absent = || erreur(StatusCode::NOT_FOUND, "Ce plan n’existe pas.").into_response();
    let dossier = &m.config.plans.dossier;
    if dossier.as_os_str().is_empty() || !admis(&nom) {
        return absent();
    }
    let (mut tete, _) = r.into_parts();
    tete.uri = Uri::try_from(format!("/{nom}")).expect("nom admis");
    let mut rep = ServeDir::new(dossier).oneshot(Request::from_parts(tete, Body::empty())).await.into_response();
    if rep.status() == StatusCode::NOT_FOUND {
        return absent();
    }
    rep.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    rep
}

#[cfg(test)]
mod tests {
    use super::admis;

    #[test]
    fn seuls_les_noms_simples_passent() {
        for bon in ["maquette.glb", "etage-3.svg", "plans-cotes.pdf"] {
            assert!(admis(bon), "{bon}");
        }
        for non in ["", ".glb", "../maquette.glb", "a/b.svg", "maquette.json", "config.toml", "Etage.svg", "etage.3.svg", "a%2e.svg", "maquette.glb.bak"] {
            assert!(!admis(non), "{non}");
        }
    }
}
