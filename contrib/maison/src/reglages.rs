//! Réglages d'un programme, lus à l'ouverture de leur feuille : ses blocs `Slider` et `Checkbox`
//! (docs/dashboards/ecrans/09-automatismes.md § 4). Les bornes viennent toujours du programme.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

use crate::amont::Source;
use crate::config::Reglage;
use crate::releves::Maison;
use crate::web::{erreur, Erreur};

pub async fn lire(State(m): State<Arc<Maison>>, Path(id): Path<String>) -> Result<Json<Value>, Erreur> {
    if !m.config.commandes.reglables.contains(&id) {
        return Err(erreur(StatusCode::NOT_FOUND, "Ce programme ne se règle pas d’ici."));
    }
    let d = m.amont.lire(Source::HomeRules, &format!("/api/automatismes/{id}/direct")).await.map_err(|e| {
        tracing::warn!("réglages de {id} : {e}");
        erreur(StatusCode::BAD_GATEWAY, "Les automatismes ne répondent pas.")
    })?;
    Ok(Json(extraire(&d, &m.config.maison.reglages).into()))
}

/// Blocs réglables, dans l'ordre de leurs identifiants : celui où le programme les a posés.
fn extraire(d: &Value, noms: &BTreeMap<String, Reglage>) -> Vec<Value> {
    let mut l: Vec<_> = d["blocks"].as_object().into_iter().flatten().collect();
    l.sort_by(|a, b| a.0.cmp(b.0));
    l.into_iter().filter_map(|(bloc, b)| {
        let (c, amont) = (&b["editor"]["widget"]["config"], b["label"].as_str().unwrap_or("Réglage").trim());
        let valeur = Some(&b["outputs"]["out"]["value"]).filter(|v| !v.is_null()).unwrap_or(&c["value"]);
        let genre = match b["name"].as_str()? {
            "Slider" if valeur.is_number() => "curseur",
            "Checkbox" if valeur.is_boolean() => "case",
            _ => return None,
        };
        let (nom, unite) = (noms.get(amont), c["unit"].as_str().map(str::trim).filter(|u| !u.is_empty()));
        Some(json!({
            "bloc": bloc, "libelle": nom.map_or_else(|| amont.replace('\'', "’"), |n| n.nom.clone()), "cle": nom.and_then(|n| n.cle.as_ref()), "genre": genre, "valeur": valeur,
            "min": c["min"], "max": c["max"], "pas": c["step"], "unite": unite.map(|u| if u == "w" { "W" } else { u }),
        }))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn programmes() -> Value {
        serde_json::from_str(include_str!("../../../scripts/maison-bench/donnees/calme/programmes.json")).unwrap()
    }

    #[test]
    fn chaque_programme_reglable_a_ses_reglages() {
        let (p, c) = (programmes(), crate::config::essai());
        let n: Vec<_> = c.commandes.reglables.iter().map(|id| (id.as_str(), extraire(&p[id], &c.maison.reglages).len())).collect();
        assert_eq!(n, [("bouilloire-programme", 4), ("chauffe-eau-programme", 6), ("lave-linge-programme", 4), ("shorai-31-programme", 2), ("shorai-32-programme", 2), ("shorai-33-programme", 2), ("toshiba-reglages-programme", 7)]);
        for r in p.as_object().unwrap().values().flat_map(|d| extraire(d, &c.maison.reglages)) {
            assert!(r["genre"] == "case" || (r["min"].as_f64() < r["max"].as_f64() && r["pas"].as_f64() > Some(0.0) && r["valeur"].is_number()), "{r}");
            assert!(!r["libelle"].as_str().unwrap().contains("SOC") && !r["libelle"].as_str().unwrap().contains('\''), "{r}");
        }
        // Les contrôles de cohérence de l'interface s'appuient sur ces repères.
        let cles = |id: &str| extraire(&p[id], &c.maison.reglages).iter().filter_map(|r| r["cle"].as_str().map(str::to_string)).collect::<Vec<_>>();
        assert_eq!(cles("chauffe-eau-programme"), ["turbo_haut", "turbo_bas"]);
        assert_eq!(cles("toshiba-reglages-programme"), ["budget", "depart", "priorite", "priorite", "priorite"]);
    }

    #[test]
    fn valeur_vivante_puis_valeur_ecrite() {
        let d = json!({"blocks": {
            "b": {"name": "Slider", "label": "réglage d'essai", "outputs": {"out": {"value": null}}, "editor": {"widget": {"config": {"min": 0, "max": 9, "step": 1, "unit": " w", "value": 4}}}},
            "a": {"name": "Checkbox", "label": "Case", "outputs": {"out": {"value": false}}, "editor": {"widget": {"config": {"value": true}}}},
            "c": {"name": "Compare", "outputs": {"out": {"value": 3}}}, "d": {"name": "Slider"}}});
        let l = extraire(&d, &BTreeMap::new());
        assert_eq!(l.len(), 2);
        assert_eq!((&l[0]["genre"], &l[0]["valeur"], &l[0]["min"], &l[0]["unite"]), (&json!("case"), &json!(false), &Value::Null, &Value::Null));
        assert_eq!((&l[1]["libelle"], &l[1]["valeur"], &l[1]["unite"], &l[1]["cle"]), (&json!("réglage d’essai"), &json!(4), &json!("W"), &Value::Null));
        assert!(extraire(&json!({}), &BTreeMap::new()).is_empty());
    }
}
