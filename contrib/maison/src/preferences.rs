//! Préférences partagées par tous les écrans (docs/dashboards/01-architecture.md § 10).

use std::collections::BTreeMap;

use anyhow::Result;
use rusqlite::OptionalExtension;
use serde::Serialize;
use serde_json::Value;

use crate::base::Base;
use crate::horloge::maintenant_ms;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Preference {
    pub version: i64,
    pub valeur: Value,
}
pub type Preferences = BTreeMap<String, Preference>;

/// Identifiants d'une préférence qui est une liste.
pub fn liste<'a>(p: &'a Preferences, cle: &str) -> Vec<&'a str> {
    p.get(cle).and_then(|x| x.valeur.as_array()).map(|l| l.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
}

pub async fn lire(b: &Base) -> Result<Preferences> {
    b.faire(|c| {
        let mut r = c.prepare("SELECT cle, version, valeur FROM preference")?;
        let l = r.query_map([], |l| Ok((l.get::<_, String>(0)?, l.get(1)?, l.get::<_, String>(2)?)))?;
        l.map(|x| x.map(|(cle, version, v)| (cle, Preference { version, valeur: serde_json::from_str(&v).unwrap_or(Value::Null) }))).collect()
    })
    .await
}

#[derive(Debug, PartialEq)]
pub enum Ecriture {
    Faite(i64),
    /// Un autre écran a écrit entre-temps : la valeur en place.
    Conflit(Preference),
}

pub async fn ecrire(b: &Base, cle: &str, version: i64, valeur: &Value) -> Result<Ecriture> {
    let (cle, texte) = (cle.to_string(), valeur.to_string());
    b.faire(move |c| {
        let t = c.transaction()?;
        let place = t.query_row("SELECT version, valeur FROM preference WHERE cle = ?1", [&cle], |l| Ok((l.get::<_, i64>(0)?, l.get::<_, String>(1)?))).optional()?;
        if let Some((v, x)) = place.filter(|(v, _)| *v != version) {
            return Ok(Ecriture::Conflit(Preference { version: v, valeur: serde_json::from_str(&x).unwrap_or(Value::Null) }));
        }
        t.execute("INSERT OR REPLACE INTO preference VALUES(?1, ?2, ?3, ?4)", rusqlite::params![cle, texte, version + 1, maintenant_ms()])?;
        t.commit()?;
        Ok(Ecriture::Faite(version + 1))
    })
    .await
}

fn identifiant(x: &str) -> bool {
    !x.is_empty() && x.len() <= 64 && x.chars().all(|c| c.is_ascii_alphanumeric() || ":-_.".contains(c))
}

/// Orientation de chaque caméra : 0, 45, 90… 315.
fn angles(v: &Value) -> bool {
    v.as_object().is_some_and(|m| m.len() <= 16 && m.iter().all(|(id, a)| identifiant(id) && a.as_i64().is_some_and(|a| (0..360).contains(&a) && a % 45 == 0)))
}

/// Message si la valeur n'a pas la forme attendue pour cette clé.
pub fn controler(cle: &str, v: &Value) -> Result<(), String> {
    let ids = |v: &Value, max: usize| match v.as_array() {
        Some(l) if l.len() <= max && l.iter().all(|x| x.as_str().is_some_and(identifiant)) => Ok(()),
        Some(l) if l.len() > max => Err(format!("{max} éléments au plus")),
        _ => Err("liste d'identifiants attendue".into()),
    };
    if v.to_string().len() > 16_384 {
        return Err("valeur trop grande (16 Ko au plus)".into());
    }
    match cle {
        "favoris" => ids(v, 8),
        "masques" | "intermittents" => ids(v, 100),
        "courts" => match v.as_object() {
            Some(m) if m.iter().all(|(k, n)| identifiant(k) && n.as_str().is_some_and(|n| (1..=14).contains(&n.trim().chars().count()))) => Ok(()),
            _ => Err("noms de 1 à 14 caractères attendus".into()),
        },
        "pieces" => match v.as_object() {
            Some(m) => m.iter().try_for_each(|(k, l)| if identifiant(k) { ids(l, 40) } else { Err("étage inconnu".into()) }),
            None => Err("ordre des pièces par étage attendu".into()),
        },
        "kiosque" => match v.as_object() {
            Some(m) if m.len() <= 3 && m.values().all(Value::is_object) => Ok(()),
            _ => Err("trois profils au plus".into()),
        },
        "cameras" => match v.as_object() {
            Some(m) if m.keys().all(|k| k == "coupees" || k == "angles") && m.get("coupees").is_some_and(Value::is_boolean) && m.get("angles").is_none_or(angles) => Ok(()),
            _ => Err("« coupees », vrai ou faux, et des angles de 45° en 45° attendus".into()),
        },
        _ => Err(format!("préférence inconnue : {cle}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn deux_ecrans_ne_s_ecrasent_pas() {
        let b = Base::memoire();
        assert_eq!(ecrire(&b, "favoris", 0, &json!(["matter:2"])).await.unwrap(), Ecriture::Faite(1));
        assert_eq!(ecrire(&b, "favoris", 1, &json!(["matter:7"])).await.unwrap(), Ecriture::Faite(2));
        let Ecriture::Conflit(p) = ecrire(&b, "favoris", 1, &json!([])).await.unwrap() else { panic!("conflit attendu") };
        assert_eq!((p.version, p.valeur), (2, json!(["matter:7"])));
        assert_eq!(liste(&lire(&b).await.unwrap(), "favoris"), ["matter:7"]);
    }

    #[test]
    fn formes_acceptees() {
        for (k, v) in [("favoris", json!(["toshiba:Shorai-32"])), ("courts", json!({"matter:2": "Lit"})), ("pieces", json!({"etage-3": ["etage-3-cuisine"]})), ("kiosque", json!({"salon": {}})), ("cameras", json!({"coupees": true})), ("cameras", json!({"coupees": false, "angles": {"cam-3": 315}}))] {
            assert_eq!(controler(k, &v), Ok(()), "{k}");
        }
        for (k, v) in [("favoris", json!([1])), ("favoris", json!(["a", "b", "c", "d", "e", "f", "g", "h", "i"])), ("favoris", json!(["<b>"])), ("courts", json!({"matter:2": "Un nom beaucoup trop long"})), ("autre", json!(1)), ("kiosque", json!([])), ("cameras", json!({"angles": {}})), ("cameras", json!({"coupees": false, "angles": {"cam-3": 30}})), ("cameras", json!({"coupees": false, "angles": {"cam-3": 360}})), ("cameras", json!({"coupees": false, "x": 1}))] {
            assert!(controler(k, &v).is_err(), "{k} {v}");
        }
    }
}
