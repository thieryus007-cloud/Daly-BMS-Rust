//! Sujet `radars` (docs/dashboards/ecrans/15-presence.md) : ce que voit chaque radar de présence, dans le repère de sa
//! pièce. Le relais (contrib/radars) donne la mesure, home-rules la pièce et le nom.

use serde_json::{json, Value};

use super::{texte, Amonts};
use crate::amont::Source;

/// Identifiant de l'objet de home-rules.
pub fn objet(id: &str) -> String {
    format!("radar:{id}")
}

pub fn construire(a: &Amonts) -> Value {
    let vu = a.muettes.iter().find(|(s, _)| *s == Source::Radars).map(|(_, t)| *t);
    let affectations = a.json("lieux").map(|l| &l["affectations"]);
    a.liste("radars", "/radars").iter().map(|r| {
        let mut r = r.clone();
        let id = objet(texte(&r, "id"));
        r["lieu"] = affectations.map(|l| l[&id].clone()).unwrap_or_default();
        if let Some(o) = a.liste("objets", "").iter().find(|o| o["id"] == id.as_str()) {
            r["nom"] = o["nom"].clone();
        }
        // Relais muet : ce qu'il montrait n'est plus du direct, et une absence ne se déduit pas d'un silence.
        if let Some(ts) = vu {
            (r["etat"], r["depuis"], r["cibles"]) = (json!("muet"), json!(ts), json!([]));
            (r["presence"], r["personnes"], r["presence_ts"]) = (Value::Null, Value::Null, Value::Null);
        }
        r
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::contrat::jeu;
    use super::*;

    #[test]
    fn piece_nom_et_silence() {
        let (mut a, t) = jeu("presence");
        let l = construire(&a);
        assert_eq!((l[0]["id"].as_str(), l[0]["lieu"].as_str(), l[0]["etat"].as_str(), &l[0]["presence"]), (Some("6001a-01"), Some("etage-1-sejour"), Some("direct"), &json!(true)), "{l}");
        assert_eq!((l[1]["etat"].as_str(), &l[1]["presence"]), (Some("muet"), &Value::Null));
        a.muettes.push((Source::Radars, t - 60_000));
        let l = construire(&a);
        assert_eq!((l[0]["etat"].as_str(), &l[0]["presence"], l[0]["cibles"].as_array().unwrap().len(), &l[0]["depuis"]), (Some("muet"), &Value::Null, 0, &json!(t - 60_000)));
        assert!(l[0]["piece"]["largeur_m"].is_number(), "le plan reste");
        a.docs.remove("radars");
        assert_eq!(construire(&a), json!([]));
    }
}
