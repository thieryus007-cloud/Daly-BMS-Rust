//! Sujet `batteries` : la batterie vue par le SmartShunt, et chaque pack vu par son BMS (02-donnees.md § 8).

use serde_json::{json, Value};

use super::pieces::Points;
use super::{dixieme, frais, millieme, pire, points, texte, vieux, Amonts};
use crate::amont::Source;
use crate::config::Config;

/// Documents des BMS, dans l'ordre des packs.
pub const PACKS: [&str; 3] = ["bms1", "bms2", "bms3"];
/// Un BMS répond toutes les secondes : au-delà d'une minute, il se tait.
const AGE_MAX_MS: i64 = 60_000;

/// « C10 » → 10.
fn cellule(v: &Value) -> Option<u32> {
    v.as_str()?.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().ok()
}

/// Charge recomptée par le planificateur ; `null` sans elle, ou si elle est trop ancienne.
fn recomptee(a: &Amonts, maintenant: i64) -> Option<&Value> {
    a.json("prevision").filter(|x| frais(&x["futur"]["emise_ts"], maintenant)).map(|x| &x["batteries"])
}
fn reelle(d: &Value) -> Value {
    let Some((pct, marge)) = d["charge_pct"].as_f64().zip(d["marge_pct"].as_f64()) else { return Value::Null };
    json!({"pct": pct.round(), "marge": marge.round().max(1.0), "pleine_ts": d["pleine_ts"].as_i64().map(|t| t * 1000)})
}

fn pack(id: u32, d: &Value, a: &Amonts, c: &Config, maintenant: i64) -> Value {
    let nombre = |chemin: &str, f: fn(f64) -> f64| d.pointer(chemin).and_then(Value::as_f64).map(f);
    let oui = |chemin: &str| d.pointer(chemin).and_then(Value::as_f64).map(|x| x != 0.0);
    // L'objet JSON est trié en texte (Cell1, Cell10, Cell11…) : on relit dans l'ordre des numéros.
    let cellules: Vec<_> = (1..=16).map(|n| nombre(&format!("/Voltages/Cell{n}"), millieme)).collect();
    let equilibrees: Vec<_> = (1..=16).filter(|n| oui(&format!("/Balances/Cell{n}")) == Some(true)).collect();
    let ecart = nombre("/System/MaxCellVoltage", |x| x).zip(nombre("/System/MinCellVoltage", |x| x)).map(|(h, b)| ((h - b) * 1000.0).round());
    let (ts, perime) = vieux(&d["timestamp"], maintenant, AGE_MAX_MS);
    let alertes: Vec<_> = d["AlarmDetails"].as_array().into_iter().flatten().filter(|x| x["Level"].as_i64().unwrap_or(0) >= 1).map(|x| json!({"libelle": texte(x, "Label"), "niveau": x["Level"]})).collect();
    let compte = recomptee(a, maintenant).and_then(|x| x["packs"].as_array()?.iter().find(|p| p["id"] == format!("bms-{id}")));
    json!({
        "reelle": compte.map_or(Value::Null, reelle),
        "usure": compte.map_or(Value::Null, |x| x["usure"].clone()), "faible": compte.map_or(Value::Null, |x| x["faible"].clone()),
        "id": id, "nom": texte(d, "Name"), "court": c.maison.courts.get(&format!("bms:{id}")).cloned().unwrap_or_else(|| format!("Pack {id}")),
        "q": if perime || a.muette(Source::Daly) { "perimee" } else { "mesuree" }, "ts": ts,
        "capacite_ah": nombre("/InstalledCapacity", dixieme), "reste_ah": nombre("/Capacity", dixieme), "reste_bms_ah": nombre("/BmsCapacity", dixieme).filter(|x| *x > 0.1), "soc_pct": nombre("/Soc", dixieme), "soh_pct": nombre("/Soh", dixieme),
        "tension_v": nombre("/Dc/Voltage", dixieme), "courant_a": nombre("/Dc/Current", dixieme), "puissance_w": nombre("/Dc/Power", f64::round), "cycles": nombre("/History/ChargeCycles", f64::round),
        "temp_min_c": nombre("/System/MinCellTemperature", dixieme), "temp_max_c": nombre("/System/MaxCellTemperature", dixieme), "temp_mos_c": nombre("/System/MOSTemperature", dixieme),
        "cellules_v": cellules, "cellules_equilibrees": equilibrees, "cellule_min": cellule(&d["System"]["MinVoltageCellId"]), "cellule_max": cellule(&d["System"]["MaxVoltageCellId"]), "ecart_mv": ecart,
        "equilibrage": oui("/Balancing"), "charge_autorisee": oui("/Io/AllowToCharge"), "decharge_autorisee": oui("/Io/AllowToDischarge"), "alertes": alertes,
    })
}

pub fn construire(a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    let p: Points = points::construire(a)?;
    let mesure = |cle: &str| p.get(&format!("victron:smartshunt/{cle}")).filter(|v| v.q != "absente").and_then(|v| v.v.as_f64());
    let puissance = mesure("power_w");
    let packs: Vec<_> = (1..).zip(PACKS).filter_map(|(id, cle)| Some(pack(id, a.json(cle)?, a, c, maintenant))).collect();
    Some(json!({
        "soc_pct": mesure("soc_pct"), "tension_v": mesure("voltage_v"), "courant_a": mesure("current_a"), "puissance_w": puissance,
        "q": pire(["soc_pct", "voltage_v", "current_a", "power_w"].map(|k| p.get(&format!("victron:smartshunt/{k}")).map_or("absente", |v| v.q.as_str()))),
        "autonomie_min": mesure("time_to_go_s").filter(|_| puissance.is_some_and(|w| w < 0.0)).map(|s| (s / 60.0).round()),
        "reelle": recomptee(a, maintenant).map_or(Value::Null, reelle),
        "capacite_wh": c.maison.capacite_wh, "reserve_pct": c.maison.reserve_pct, "packs": packs,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::contrat::jeu;
    use super::*;
    use std::sync::Arc;

    #[test]
    fn packs_du_jeu_calme() {
        let ((mut a, t), c) = (jeu("calme"), crate::config::essai());
        let d = construire(&a, &c, t).unwrap();
        let packs = d["packs"].as_array().unwrap();
        assert_eq!(packs.iter().map(|p| p["court"].as_str().unwrap()).collect::<Vec<_>>(), ["360 Ah", "320 Ah", "620 Ah"]);
        assert!(packs.iter().all(|p| p["q"] == "mesuree" && p["cellules_v"].as_array().unwrap().len() == 16 && p["charge_autorisee"] == true));
        // Cellules dans l'ordre 1 à 16 : la plus haute et la plus basse sont bien celles que nomme le BMS.
        for p in packs {
            let v: Vec<f64> = p["cellules_v"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let (max, min) = (v.iter().copied().fold(0.0, f64::max), v.iter().copied().fold(9.0, f64::min));
            assert_eq!((v[p["cellule_max"].as_u64().unwrap() as usize - 1], v[p["cellule_min"].as_u64().unwrap() as usize - 1]), (max, min));
            assert_eq!(p["ecart_mv"].as_f64().unwrap(), ((max - min) * 1000.0).round());
        }
        assert_eq!(d["autonomie_min"], Value::Null, "en charge");
        assert_eq!((&d["reelle"], packs[0]["reelle"]["pct"].as_f64(), &packs[2]["reelle"]), (&json!({"pct": 62.0, "marge": 5.0, "pleine_ts": null}), Some(64.0), &Value::Null));
        assert_eq!(construire(&a, &c, t + 24 * 3_600_000).unwrap()["reelle"], Value::Null, "compte trop ancien");
        let mut vieux = a.json("bms2").unwrap().clone();
        vieux["Io"]["AllowToCharge"] = 0.into();
        vieux["Voltages"]["Cell16"] = Value::Null;
        vieux["Balances"]["Cell10"] = 1.into();
        vieux["Balances"]["Cell2"] = 1.into();
        a.docs.insert("bms2", Arc::new(super::super::Doc { json: vieux, ts: t }));
        a.docs.remove("bms3");
        let d = construire(&a, &c, t + 90_000).unwrap();
        let p = &d["packs"][1];
        assert_eq!((d["packs"].as_array().unwrap().len(), &p["q"], &p["charge_autorisee"], &p["cellules_v"][15]), (2, &json!("perimee"), &json!(false), &Value::Null));
        assert_eq!((&p["cellules_equilibrees"], &d["packs"][0]["cellules_equilibrees"]), (&json!([2, 10]), &json!([])));
    }

    #[test]
    fn numero_de_cellule() {
        assert_eq!([json!("C10"), json!("3"), json!(""), Value::Null].map(|v| cellule(&v)), [Some(10), Some(3), None, None]);
    }
}
