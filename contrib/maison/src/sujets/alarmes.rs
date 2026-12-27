//! Sujet `alarmes` : cycle de vie tenu par le moteur d'alarmes de daly-bms-server.

use serde_json::{json, Value};

use super::{texte, Amonts};

pub fn gravite(severite: &str) -> &'static str {
    match severite {
        "critical" => "critique",
        "warning" => "haute",
        _ => "moyenne",
    }
}

pub fn construire(a: &Amonts) -> Option<Value> {
    let r = &a.json("alertes")?["resume"];
    let n = |cle: &str| r[cle].as_i64().unwrap_or(0);
    let un = |x: &Value| {
        json!({
            "regle": x["regle"], "instance": x["instance"], "description": x["description"], "gravite": gravite(texte(x, "severite")),
            "origine": if x["origine"] == "bms" { "BMS" } else { "Mesures" }, "active": x["active"], "acquittee": x["acquittee"], "depuis": x["depuis_ms"],
            "valeur": x["valeur"].as_f64(), "sommeil": x["sommeil"], "masquee_par": x["masquee_par"],
        })
    };
    let liste: Vec<Value> = a.liste("alertes", "/alarmes").iter().map(un).collect();
    Some(json!({
        "resume": {"a_traiter": n("a_traiter"), "critiques_a_traiter": n("critiques_a_traiter"), "active_acquittee": n("active_acquittee"), "en_sommeil": n("en_sommeil"), "masquees": n("masquees")},
        "liste": liste,
    }))
}
