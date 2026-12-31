//! Radars de présence : ajout, réglages et lectures, transmis au relais (contrib/radars) ; la pièce se range chez
//! home-rules, comme celle de tout appareil. Aucun réglage n'est changé sans un geste.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::Json;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::amont::Source;
use crate::releves::Maison;
use crate::suivi::Origine;
use crate::sujets::radars::objet;
use crate::web::{erreur, Erreur};

type Etat = State<Arc<Maison>>;
type Rendu = Result<Json<Value>, Erreur>;
const API: &str = "/api/v1/radars";
/// Un ajout interroge la carte trois fois, 4 s au plus chacune.
const DELAI: Duration = Duration::from_secs(15);

/// Il finit dans une adresse : rien d'autre que « 6001a-01 ».
fn controler(id: &str) -> Result<(), Erreur> {
    let bon = (1..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if bon { Ok(()) } else { Err(erreur(StatusCode::NOT_FOUND, "Radar inconnu.")) }
}

/// Ce qui agit hors du suivi des commandes suit le même interrupteur.
pub(crate) fn permis(m: &Maison) -> Result<(), Erreur> {
    if m.config.commandes.actives { Ok(()) } else { Err(erreur(StatusCode::FORBIDDEN, "Les commandes ne sont pas encore en service sur ces écrans.")) }
}

async fn demander(m: &Maison, methode: Method, chemin: &str, corps: Option<&Value>, o: &Origine) -> Result<Value, Erreur> {
    m.amont.relayer(Source::Radars, methode, &format!("{API}{chemin}"), corps, o, DELAI).await
}

/// Tout ce qui parle des radars, relu sans attendre la prochaine minute.
fn relire(m: &Maison) {
    ["radars", "lieux", "objets", "registre", "valeurs"].iter().for_each(|c| m.hater(c));
}

/// Range un radar dans une pièce. `lieu` : `Some("")` pour aucune ; `None` : inchangé. Un nom choisi ailleurs s'efface devant le nouveau.
fn ranger_dans(lieux: &mut Value, id: &str, lieu: Option<&str>, renomme: bool) {
    let id = objet(id);
    let table = |l: &mut Value, cle: &str| -> Option<()> { l.as_object_mut()?.entry(cle).or_insert_with(|| json!({})).as_object_mut().map(|_| ()) };
    if let Some(z) = lieu.filter(|_| table(lieux, "affectations").is_some()) {
        let a = lieux["affectations"].as_object_mut().expect("table");
        if z.is_empty() { drop(a.remove(&id)) } else { drop(a.insert(id.clone(), json!(z))) }
    }
    // `get_mut` : indexer une table absente la créerait vide (`null`), et home-rules refuserait tout le document.
    if let Some(n) = lieux.get_mut("noms").and_then(Value::as_object_mut).filter(|_| renomme) {
        n.remove(&id);
    }
}
async fn ranger(m: &Maison, id: &str, lieu: Option<&str>, renomme: bool, o: &Origine) -> Result<(), Erreur> {
    let relayer = |methode, corps: Option<Value>| async move { m.amont.relayer(Source::HomeRules, methode, "/api/lieux", corps.as_ref(), o, DELAI).await };
    let avant = relayer(Method::GET, None).await?;
    let mut lieux = avant.clone();
    ranger_dans(&mut lieux, id, lieu, renomme);
    if lieux != avant { relayer(Method::PUT, Some(lieux)).await.map(drop) } else { Ok(()) }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ajout {
    adresse: String,
    nom: Option<String>,
    lieu: Option<String>,
}

/// Ce qui répond à cette adresse, sans rien garder.
pub async fn essayer(State(m): Etat, h: HeaderMap, x: Extensions, Json(a): Json<Ajout>) -> Rendu {
    permis(&m)?;
    Ok(Json(demander(&m, Method::POST, "/essai", Some(&json!({"adresse": a.adresse})), &Origine::lire(&h, &x)).await?))
}

pub async fn ajouter(State(m): Etat, h: HeaderMap, x: Extensions, Json(a): Json<Ajout>) -> Rendu {
    permis(&m)?;
    let o = Origine::lire(&h, &x);
    let r = demander(&m, Method::POST, "", Some(&json!({"adresse": a.adresse, "nom": a.nom})), &o).await?;
    let id = r["id"].as_str().unwrap_or("").to_string();
    tracing::info!("radar {id} ajouté par {}", o.par());
    // Le radar est là même si sa pièce n'a pas pu être notée : on le dit, sans défaire l'ajout.
    let note = match &a.lieu {
        Some(l) => ranger(&m, &id, Some(l), true, &o).await.err().map(|e| format!("Radar ajouté, mais sa pièce n’est pas notée : {}", e.1)),
        None => None,
    };
    relire(&m);
    Ok(Json(json!({"id": id, "note": note})))
}

/// Nom, adresse, délai d'absence, sens du plan, pièce de la maison.
pub async fn changer(State(m): Etat, Path(id): Path<String>, h: HeaderMap, x: Extensions, Json(mut c): Json<Map<String, Value>>) -> Rendu {
    controler(&id)?;
    permis(&m)?;
    let o = Origine::lire(&h, &x);
    let lieu = c.remove("lieu");
    let renomme = c.contains_key("nom");
    if !c.is_empty() {
        demander(&m, Method::PUT, &format!("/{id}"), Some(&Value::Object(c)), &o).await?;
    }
    if lieu.is_some() || renomme {
        ranger(&m, &id, lieu.as_ref().map(|l| l.as_str().unwrap_or("")), renomme, &o).await?;
    }
    relire(&m);
    Ok(Json(json!({"ok": true})))
}

pub async fn retirer(State(m): Etat, Path(id): Path<String>, h: HeaderMap, x: Extensions) -> Rendu {
    controler(&id)?;
    permis(&m)?;
    let o = Origine::lire(&h, &x);
    demander(&m, Method::DELETE, &format!("/{id}"), None, &o).await?;
    tracing::info!("radar {id} retiré par {}", o.par());
    if let Err(e) = ranger(&m, &id, Some(""), true, &o).await {
        tracing::warn!("radar {id} : sa pièce reste notée ({})", e.1);
    }
    relire(&m);
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct Duree {
    heures: Option<u32>,
}

/// `points` : le nuage de l'instant ; `carte` : temps passé par endroit ; `reglages` : ceux de la carte, avec leurs bornes.
pub async fn lire(State(m): Etat, Path((id, quoi)): Path<(String, String)>, Query(d): Query<Duree>, h: HeaderMap, x: Extensions) -> Rendu {
    controler(&id)?;
    let chemin = match quoi.as_str() {
        "points" | "reglages" => format!("/{id}/{quoi}"),
        "carte" => format!("/{id}/carte?heures={}", d.heures.unwrap_or(24)),
        _ => return Err(erreur(StatusCode::NOT_FOUND, "Adresse inconnue.")),
    };
    Ok(Json(demander(&m, Method::GET, &chemin, None, &Origine::lire(&h, &x)).await?))
}

/// Réglages, zones ou dimensions, écrits dans la carte.
pub async fn ecrire(State(m): Etat, Path((id, quoi)): Path<(String, String)>, h: HeaderMap, x: Extensions, Json(c): Json<Value>) -> Rendu {
    controler(&id)?;
    permis(&m)?;
    if !matches!(quoi.as_str(), "reglages" | "zones" | "piece") {
        return Err(erreur(StatusCode::NOT_FOUND, "Adresse inconnue."));
    }
    let o = Origine::lire(&h, &x);
    let r = demander(&m, Method::PUT, &format!("/{id}/{quoi}"), Some(&c), &o).await;
    tracing::info!("radar {id}, {quoi} : {} ({})", if r.is_ok() { "changé" } else { "refusé" }, o.par());
    m.hater("radars");
    r.map(Json)
}

pub async fn redemarrer(State(m): Etat, Path((id, quoi)): Path<(String, String)>, h: HeaderMap, x: Extensions) -> Rendu {
    controler(&id)?;
    permis(&m)?;
    if quoi != "redemarrer" {
        return Err(erreur(StatusCode::NOT_FOUND, "Adresse inconnue."));
    }
    let o = Origine::lire(&h, &x);
    tracing::info!("radar {id} : redémarrage demandé par {}", o.par());
    Ok(Json(demander(&m, Method::POST, &format!("/{id}/redemarrer"), Some(&json!({})), &o).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiants() {
        assert!(controler("6001a-01").is_ok());
        for x in ["", "../lieux", "6001A-01", "a/b", "6001a-01-et-beaucoup-plus"] {
            assert!(controler(x).is_err(), "{x}");
        }
    }

    #[test]
    fn piece_et_nom_chez_home_rules() {
        let mut l = json!({"zones": [], "affectations": {"matter:2": "a"}, "noms": {"radar:6001a-01": "Vieux", "matter:2": "Lampe"}});
        ranger_dans(&mut l, "6001a-01", Some("salon"), false);
        assert_eq!((&l["affectations"], &l["noms"]["radar:6001a-01"]), (&json!({"matter:2": "a", "radar:6001a-01": "salon"}), &json!("Vieux")));
        ranger_dans(&mut l, "6001a-01", None, true);
        assert_eq!((&l["affectations"]["radar:6001a-01"], &l["noms"]), (&json!("salon"), &json!({"matter:2": "Lampe"})));
        ranger_dans(&mut l, "6001a-01", Some(""), true);
        assert_eq!(l["affectations"], json!({"matter:2": "a"}));
        let mut vide = json!({"zones": []});
        ranger_dans(&mut vide, "6001b-01", Some("salon"), true);
        assert_eq!(vide, json!({"zones": [], "affectations": {"radar:6001b-01": "salon"}}), "rien d'ajouté que la pièce");
    }
}
