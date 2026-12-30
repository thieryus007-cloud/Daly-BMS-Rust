//! Sujet `musique` : ce que joue l'enceinte (02-donnees.md § 8). La bibliothèque reste dans la page musique.

use serde_json::{json, Value};

use super::Amonts;
use crate::amont::Source;

pub fn construire(a: &Amonts) -> Option<Value> {
    let (l, ts) = a.docs.get("lecteur").map(|d| (&d.json, d.ts))?;
    let t = &l["titre"];
    let titre = t["titre"].as_str().map(|nom| json!({
        "id": t["id"], "titre": nom, "artiste": t["artiste"], "album": t["album"], "pochette": t["pochette"] == true, "favori": t["favori"] == true,
    }));
    // Une source extérieure (téléphone, télévision) n'a pas de titre : l'enceinte en donne parfois le nom.
    let autre = l["autre"].as_str().map(|nom| json!({"id": null, "titre": nom, "artiste": null, "album": null, "pochette": false, "favori": false}));
    Some(json!({
        "etat": match l["etat"].as_str() {
            _ if a.muette(Source::HomeRules) => "absente",
            Some("lecture" | "chargement") => "lecture",
            Some("pause") => "pause",
            Some("arrêt") => "arret",
            _ => "absente",
        },
        "volume": l["volume"], "volume_max": l["volume_max"], "titre": titre.or(autre), "position_ms": l["position_ms"],
        // Une position qui n'avance pas n'a pas d'heure : le document ne change pas à chaque relevé.
        "position_ts": (l["etat"] == "lecture").then_some(ts), "duree_ms": l["duree_ms"],
        // Rang dans la file ; absent si l'enceinte joue autre chose. `a_restaurer` : on peut revenir à ce qui jouait avant.
        "piste": l["piste"].as_u64(), "a_restaurer": l["a_restaurer"] == true, "aleatoire": l["aleatoire"] == true, "repetition": l["repetition"].as_str().filter(|r| matches!(*r, "tout" | "titre")).unwrap_or("non"),
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::Doc;
    use super::*;

    #[test]
    fn lecteur() {
        let mut a = Amonts::default();
        assert!(construire(&a).is_none());
        let mut poser = |json: Value| {
            a.docs.insert("lecteur", Arc::new(Doc { json, ts: 1 }));
            construire(&a).unwrap()
        };
        let d = poser(json!({"etat": "lecture", "volume": 6, "volume_max": 15, "titre": {"id": 7, "titre": "Un air", "artiste": "Quelqu'un", "source": "fichier", "pochette": true, "favori": false}, "position_ms": 10, "duree_ms": 20, "repetition": "titre", "piste": 4, "a_restaurer": true}));
        assert_eq!((&d["etat"], &d["titre"]["titre"], &d["titre"]["album"], &d["repetition"], &d["aleatoire"]), (&json!("lecture"), &json!("Un air"), &Value::Null, &json!("titre"), &json!(false)));
        assert_eq!((&d["piste"], &d["a_restaurer"]), (&json!(4), &json!(true)));
        assert!(d["titre"].get("source").is_none() && d["position_ts"] == 1);
        let d = poser(json!({"etat": "arrêt", "titre": null, "autre": null, "position_ms": 0}));
        assert_eq!((&d["etat"], &d["titre"], &d["position_ts"]), (&json!("arret"), &Value::Null, &Value::Null));
        assert_eq!((&d["piste"], &d["a_restaurer"]), (&Value::Null, &json!(false)));
        let d = poser(json!({"etat": "inconnu", "titre": null, "autre": "Radio du téléphone"}));
        assert_eq!((&d["etat"], &d["titre"]["titre"], &d["volume"]), (&json!("absente"), &json!("Radio du téléphone"), &Value::Null));
    }
}
