//! Sujet `eau` : le chauffe-eau, la raison de la règle et son prochain créneau (02-donnees.md § 8). La raison reste
//! celle d'energy-manager : l'interface la met en phrase (§ 2).

use serde_json::{json, Value};

use super::pieces::{nombre, vrai};
use super::{dixieme, frais, plan, points, vieux, Amonts};
use crate::amont::Source;

/// LG est relu toutes les 10 min.
const AGE_MAX_MS: i64 = 25 * 60_000;
const ID: &str = "lg:chauffe-eau";

pub fn construire(a: &Amonts, maintenant: i64) -> Option<Value> {
    let (w, p) = (&a.json("regles")?["water_heater"], points::construire(a)?);
    let n = |k: &str| w[k].as_f64().map(dixieme);
    let mode = w["mode"].as_str().filter(|m| matches!(*m, "VACATION" | "HEAT_PUMP" | "TURBO"));
    let (lu, vieille) = vieux(&w["last_read_ts"], maintenant, AGE_MAX_MS);
    let q = if w["current_temp_c"].is_null() { "absente" } else if vieille || a.muette(Source::EnergyManager) { "perimee" } else { "mesuree" };
    let prochain = a.json("plan").filter(|x| frais(&x["emis_ts"], maintenant)).and_then(|x| plan::chauffe(x).into_iter().find(|c| c.1 * 1000 > maintenant));
    Some(json!({
        "q": q, "lu_ts": lu, "temperature_c": n("current_temp_c"), "cible_c": n("target_temp_c"), "mode": mode,
        "puissance_w": nombre(&p, ID, "power_w"), "jour_kwh": nombre(&p, ID, "energie_jour_kwh"), "relais_ferme": vrai(&p, ID, "relais"),
        "raison": w["rule"]["reason"].as_str(), "repli": !w["rule"]["fallback"].is_null(),
        "soc_min_pct": n("soc_min_pct"), "irradiance_min_wm2": n("irradiance_min_wm2"), "plafond_c": n("temp_max_c"),
        "prochain": prochain.map(|(d, f)| json!({"debut_ts": d * 1000, "fin_ts": f * 1000})),
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::contrat::jeu;
    use super::super::Doc;
    use super::*;

    #[test]
    fn eau_du_jeu_calme() {
        let (mut a, t) = jeu("calme");
        let d = construire(&a, t).unwrap();
        assert_eq!((&d["q"], &d["temperature_c"], &d["mode"], &d["raison"], &d["repli"]), (&json!("mesuree"), &json!(37.0), &json!("VACATION"), &json!("SOC bas"), &json!(false)));
        assert_eq!((&d["cible_c"], &d["soc_min_pct"], &d["irradiance_min_wm2"], &d["relais_ferme"]), (&json!(45.0), &json!(95.0), &json!(200.0), &json!(true)));
        let c = &d["prochain"];
        assert!(c["fin_ts"].as_i64().unwrap() > t && c["debut_ts"].as_i64() < c["fin_ts"].as_i64(), "{c}");

        // LG relu il y a 26 min ; plan de plus de deux heures : plus de créneau annoncé.
        assert_eq!(construire(&a, t + 26 * 60_000).unwrap()["q"], "perimee");
        assert!(construire(&a, t + 3 * 3_600_000).unwrap()["prochain"].is_null());
        // energy-manager décide seul, mode inconnu.
        let mut json = a.docs["regles"].json.clone();
        json["water_heater"]["rule"]["fallback"] = json!("décision de home-rules absente");
        json["water_heater"]["mode"] = json!("AUTRE");
        a.docs.insert("regles", Arc::new(Doc { json, ts: t }));
        let d = construire(&a, t).unwrap();
        assert_eq!((&d["repli"], &d["mode"]), (&json!(true), &Value::Null));
        a.docs.insert("regles", Arc::new(Doc { json: json!({"deye": {}}), ts: t }));
        assert_eq!(construire(&a, t).unwrap()["q"], "absente");
    }
}
