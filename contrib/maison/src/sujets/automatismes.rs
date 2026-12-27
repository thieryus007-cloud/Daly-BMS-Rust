//! Sujet `automatismes` (docs/dashboards/02-donnees.md § 8).

use serde_json::{json, Value};

use super::Amonts;
use crate::config::Config;

pub fn construire(a: &Amonts, c: &Config) -> Option<Value> {
    a.json("automatismes")?;
    let un = |x: &Value| {
        json!({
            "id": x["id"], "nom": x["nom"], "description": x["description"].as_str().unwrap_or(""), "genre": x["genre"], "etat": x["etat"],
            "prioritaire": x["prioritaire"] == true, "brouillon": !x["brouillon"].is_null(), "suspendu": raison(&x["suspendu"]), "erreur": raison(&x["derniere_erreur"]),
            "dernier": x["dernier_ms"], "objets": objets(x), "reglages": c.commandes.reglables.iter().any(|r| x["id"] == r.as_str()),
        })
    };
    Some(a.liste("automatismes", "/automatismes").iter().map(un).collect())
}

/// « Chauffe-eau LG : décision publiée (…) » → « Chauffe-eau LG ».
pub fn nom_court(nom: &str) -> &str {
    let nom = nom.split(" : ").next().unwrap_or(nom);
    nom.split(" (").next().unwrap_or(nom).trim()
}

/// Raison d'une pause ou d'une erreur, `null` s'il n'y en a pas.
pub fn raison(v: &Value) -> Option<String> {
    match v {
        Value::Null | Value::Bool(false) => None,
        Value::String(t) => Some(t.clone()),
        Value::Bool(true) => Some(String::new()),
        v => Some(v["raison"].as_str().map_or_else(|| v.to_string(), str::to_string)),
    }
}

/// Objets d'un automatisme, sans doublon.
pub fn objets(x: &Value) -> Vec<&str> {
    let mut l: Vec<&str> = x["objets"].as_object().into_iter().flat_map(|o| o.values()).filter_map(Value::as_str).collect();
    l.sort_unstable();
    l.dedup();
    l
}
