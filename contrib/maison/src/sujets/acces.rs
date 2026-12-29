//! Sujet `acces` : le boîtier qui actionne la porte du garage et la gâche, en lecture seule. Il dit s'il répond, jamais
//! si la porte est ouverte : sa position n'est pas mesurée. `commande` reste faux et aucune route n'agit sur une porte
//! tant que le préalable de docs/dashboards/05-cameras-portier.md § 6 n'est pas rempli.

use serde_json::{json, Value};

use super::Amonts;

/// Messages gardés, y compris retenus : ils n'existent dans aucune API.
pub const BOITIER: &str = "santuario/remootio/garage/availability";
pub const PONT: &str = "santuario/remootio/bridge/availability";
pub const ETAT: &str = "santuario/remootio/garage/state";

/// Ce que dit un message, ajouté à ce qu'on savait ; `None` s'il n'apprend rien.
pub fn recevoir(su: &Value, sujet: &str, message: &[u8]) -> Option<Value> {
    let mut n = if su.is_object() { su.clone() } else { json!({}) };
    match sujet {
        BOITIER => n["boitier"] = (message == b"online").into(),
        PONT => n["pont"] = (message == b"online").into(),
        ETAT => n["dernier_s"] = serde_json::from_slice::<Value>(message).ok()?["ts"].as_i64()?.into(),
        _ => return None,
    }
    (n != *su).then_some(n)
}

pub fn construire(a: &Amonts) -> Option<Value> {
    let d = a.json("acces").unwrap_or(&Value::Null);
    let etat = match (d["boitier"].as_bool(), d["pont"].as_bool()) {
        (Some(true), Some(true)) => "pret",
        (Some(false), _) | (_, Some(false)) => "injoignable",
        _ => "inconnu",
    };
    // Un seul boîtier, deux sorties : la porte et la gâche.
    let sortie = json!({"etat": etat, "dernier": d["dernier_s"].as_i64().map(|s| s * 1000)});
    Some(json!({"porte": sortie, "gache": sortie, "commande": false, "appel": null}))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::Doc;
    use super::*;

    #[test]
    fn etat_du_boitier() {
        let mut a = Amonts::default();
        let mut su = Value::Null;
        let mut dire = |sujet: &str, message: &str| {
            if let Some(n) = recevoir(&su, sujet, message.as_bytes()) {
                su = n;
            }
            a.docs.insert("acces", Arc::new(Doc { json: su.clone(), ts: 1 }));
            construire(&a).unwrap()
        };
        assert_eq!(dire("autre", "online")["porte"]["etat"], "inconnu");
        assert_eq!(dire(PONT, "online")["porte"]["etat"], "inconnu", "le pont seul ne dit rien du boîtier");
        assert_eq!(dire(BOITIER, "offline")["porte"]["etat"], "injoignable");
        let d = dire(ETAT, r#"{"state":"no sensor","ts":1784132169}"#);
        assert_eq!((&d["gache"]["dernier"], &d["commande"], &d["appel"]), (&json!(1_784_132_169_000_i64), &json!(false), &Value::Null));
        assert_eq!(dire(BOITIER, "online")["porte"]["etat"], "pret");
        assert_eq!(dire(PONT, "offline")["porte"]["etat"], "injoignable");
        assert_eq!(dire(PONT, "online")["commande"], false, "jamais de commande de porte");
        assert!(recevoir(&Value::Null, ETAT, b"illisible").is_none());
    }
}
