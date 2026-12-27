//! Routes de lecture de l'énergie : jours, courbes, ruban d'un jour passé (01-architecture.md § 8 à 11).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Days, NaiveDate};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::energie;
use crate::historique::{self, Refus};
use crate::horloge::{jour, maintenant_ms, minuit};
use crate::releves::Maison;
use crate::web::{erreur, interne, Erreur};

type Etat = State<Arc<Maison>>;

#[derive(Deserialize)]
pub struct Periode {
    debut: Option<NaiveDate>,
    fin: Option<NaiveDate>,
    format: Option<String>,
}

pub async fn energie_jours(State(m): Etat, Query(p): Query<Periode>) -> Result<Response, Erreur> {
    let auj = jour(maintenant_ms());
    let fin = p.fin.unwrap_or(auj).min(auj);
    let debut = p.debut.unwrap_or(fin - Days::new(6));
    if debut > fin || (fin - debut).num_days() > 366 {
        return Err(erreur(StatusCode::UNPROCESSABLE_ENTITY, "Période attendue : 367 jours au plus, dans l’ordre."));
    }
    let mut jours = energie::lire(&m.base, debut, fin).await.map_err(interne)?;
    if fin == auj {
        // Un amont muet n'empêche pas de lire les jours gardés.
        jours.extend(m.jour_en_cours().await.ok());
    }
    if p.format.as_deref() == Some("csv") {
        let nom = format!("attachment; filename=\"{}\"", energie::nom_csv(minuit(debut) * 1000));
        return Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, nom)], energie::csv(&jours)).into_response());
    }
    let premier = energie::premier(&m.base).await.map_err(interne)?;
    Ok(Json(json!({"jours": jours, "premier": premier})).into_response())
}

#[derive(Deserialize)]
pub struct Courbes {
    points: String,
    debut: i64,
    fin: i64,
    max: Option<i64>,
}

pub async fn courbes(State(m): Etat, Query(c): Query<Courbes>) -> Result<Json<Value>, Erreur> {
    historique::lire(&m, &c.points, c.debut, c.fin, c.max.unwrap_or(400)).await.map(Json).map_err(|r| match r {
        Refus::Demande(t) => erreur(StatusCode::UNPROCESSABLE_ENTITY, t),
        Refus::Amont(t) => amont(&t),
    })
}

fn amont(detail: &str) -> Erreur {
    tracing::warn!("historique : {detail}");
    erreur(StatusCode::BAD_GATEWAY, "L’historique ne répond pas.")
}

#[derive(Deserialize)]
pub struct Jour {
    jour: NaiveDate,
}

pub async fn ruban_jour(State(m): Etat, Query(j): Query<Jour>) -> Result<Json<Value>, Erreur> {
    let auj = jour(maintenant_ms());
    if j.jour > auj || (auj - j.jour).num_days() > i64::from(m.config.amont.jours_brut) {
        return Err(erreur(StatusCode::UNPROCESSABLE_ENTITY, "Ce jour n’a plus de relevé détaillé."));
    }
    historique::ruban_du_jour(&m, j.jour).await.map(Json).map_err(|e| amont(&e))
}
