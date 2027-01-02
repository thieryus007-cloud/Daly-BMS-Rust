//! Santé des appareils : ce que le planificateur a jugé la nuit dernière (contrib/planificateur/src/derives.rs).

use serde_json::{json, Value};

use super::{texte, Amonts};

/// Sans nouveau passage depuis trois jours, le dernier ne dit plus rien.
const AGE_MAX_S: i64 = 3 * 86_400;
const CHAMPS: [&str; 11] = ["id", "genre", "nom", "etat", "mesure", "habitude", "constat", "cause", "action", "jours", "faut"];

/// Appareils suivis : ceux qui s'écartent d'abord, ceux en apprentissage à la fin.
pub fn appareils(a: &Amonts, maintenant: i64) -> Vec<Value> {
    let Some(d) = a.json("prevision").map(|x| &x["derives"]).filter(|d| d["ts"].as_i64().is_some_and(|t| maintenant / 1000 - t < AGE_MAX_S)) else { return Vec::new() };
    let mut l: Vec<Value> = d["appareils"].as_array().into_iter().flatten().map(|x| {
        let mut v: serde_json::Map<String, Value> = CHAMPS.iter().map(|k| (k.to_string(), x[*k].clone())).collect();
        v.insert("depuis_ts".into(), json!(x["depuis_ts"].as_i64().map(|t| t * 1000)));
        v.into()
    }).collect();
    l.sort_by_key(|x| ["derive", "muet", "normal", "apprend"].iter().position(|e| x["etat"] == *e));
    l
}

/// Une phrase : « Consomme 31 % de plus que d’habitude. Vérifier la porte… ».
pub fn detail(x: &Value) -> String {
    format!("{}. {}", crate::synthese::capitale(texte(x, "constat")), texte(x, "action"))
}
