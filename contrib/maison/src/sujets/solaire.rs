//! Sujet `solaire` : production, champs de panneaux et soleil attendu demain (02-donnees.md § 6 et 8).

use chrono::Days;
use serde_json::{json, Value};

use super::pieces::Points;
use super::{centieme, dixieme, frais, pire, points, texte, vieux, Amonts};
use crate::amont::Source;
use crate::config::Config;
use crate::horloge;
use crate::synthese::production_restante;

const AGE_MAX_MS: i64 = 120_000;

/// État d'un chargeur solaire en mots.
fn etat(amont: &str) -> &str {
    match amont {
        "Off" => "Arrêté",
        "Bulk" => "Charge",
        "Absorption" => "Absorption",
        "Float" => "Maintien",
        "Storage" => "Stockage",
        "Equalize" => "Égalisation",
        "Fault" => "Défaut",
        // 252 : le même état, sans nom dans cette version de Venus OS.
        "External control" | "State 252" => "Piloté par le Cerbo",
        autre => autre,
    }
}

/// kWh du jour attendus ce soir : déjà produits, plus la prévision du reste du jour.
pub fn prevu(a: &Amonts, deja: Option<f64>, maintenant: i64) -> Option<f64> {
    let x = a.json("prevision").filter(|x| frais(&x["futur"]["emise_ts"], maintenant))?;
    let ts: Vec<i64> = x["futur"]["ts"].as_array()?.iter().filter_map(Value::as_i64).collect();
    let pv: Vec<f64> = x["futur"]["pv"]["p50"].as_array()?.iter().filter_map(Value::as_f64).collect();
    Some(centieme(deja? + production_restante(&ts, &pv, maintenant / 1000, horloge::bornes(horloge::jour(maintenant)).1)))
}

/// kWh d'une série au quart d'heure, sur les quarts qui finissent dans `]debut, fin]`.
pub fn somme(ts: &Value, w: &Value, (debut, fin): (i64, i64)) -> f64 {
    ts.as_array().into_iter().flatten().zip(w.as_array().into_iter().flatten())
        .filter(|(t, _)| t.as_i64().is_some_and(|t| t > debut && t <= fin)).filter_map(|(_, w)| w.as_f64()).sum::<f64>() / 4000.0
}

fn demain(a: &Amonts, maintenant: i64) -> Option<Value> {
    let f = &a.json("prevision").filter(|x| frais(&x["futur"]["emise_ts"], maintenant))?["futur"];
    let bornes = horloge::bornes(horloge::jour(maintenant) + Days::new(1));
    // La prévision doit couvrir la journée entière.
    f["ts"].as_array()?.last()?.as_i64().filter(|t| *t >= bornes.1)?;
    let kwh = |k: &str| centieme(somme(&f["ts"], &f["pv"][k], bornes));
    Some(json!({"kwh": kwh("p50"), "bas_kwh": kwh("p10"), "haut_kwh": kwh("p90")}))
}

pub fn construire(a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    let p: Points = points::construire(a)?;
    let mesure = |id: &str| p.get(id).filter(|v| v.q != "absente").and_then(|v| v.v.as_f64());
    let muette = a.muette(Source::Daly);
    let chargeurs: Vec<_> = c.maison.champs.iter().map(|(id, champ)| {
        let vide = Value::Null;
        let m = a.liste("mppt", "/mppts").iter().find(|m| m["instance"].as_i64() == id.parse().ok()).unwrap_or(&vide);
        let nombre = |cle: &str, f: fn(f64) -> f64| m[cle].as_f64().map(f);
        let q = if m.is_null() { "absente" } else if muette || vieux(&m["timestamp"], maintenant, AGE_MAX_MS).1 { "perimee" } else { "mesuree" };
        json!({
            "id": id.parse::<u32>().unwrap_or(0), "nom": champ.nom, "crete_w": champ.crete_w, "azimut": champ.azimut, "inclinaison": champ.inclinaison,
            "puissance_w": nombre("power_w", f64::round), "jour_kwh": nombre("yield_today_kwh", centieme), "max_jour_w": nombre("max_power_today_w", f64::round),
            "tension_v": nombre("pv_voltage_v", dixieme), "courant_a": nombre("dc_current_a", dixieme), "etat": etat(texte(m, "state")), "q": q,
        })
    }).collect();
    let jour_kwh = mesure("energie:bilan/rendement_jour_kwh");
    Some(json!({
        "q": pire(["energie:bilan/solaire_w", "energie:bilan/rendement_jour_kwh"].map(|id| p.get(id).map_or("absente", |v| v.q.as_str()))),
        "total_w": mesure("energie:bilan/solaire_w"), "mppt_w": mesure("energie:bilan/mppt_w"), "micro_w": mesure("energie:bilan/micro_onduleurs_w"),
        "irradiance_wm2": mesure("capteur:irradiance/irradiance_wm2"), "jour_kwh": jour_kwh, "prevu_kwh": prevu(a, jour_kwh, maintenant),
        "bridees": mesure("victron:mppt/bridees"), "demain": demain(a, maintenant), "chargeurs": chargeurs,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::contrat::jeu;
    use super::*;
    use std::sync::Arc;

    #[test]
    fn champs_et_demain() {
        let ((mut a, t), c) = (jeu("calme"), crate::config::essai());
        let d = construire(&a, &c, t).unwrap();
        let l = d["chargeurs"].as_array().unwrap();
        assert_eq!(l.iter().map(|x| (x["id"].as_u64().unwrap(), x["nom"].as_str().unwrap())).collect::<Vec<_>>(), [(273, "Est-sud-est"), (288, "Sud, pente forte"), (290, "Sud, à plat A"), (291, "Sud, à plat B"), (292, "Sud, à plat C")]);
        assert!(l.iter().all(|x| x["q"] == "mesuree" && x["puissance_w"].as_f64().unwrap() > 0.0 && x["etat"] == "Charge"), "{l:?}");
        let (total, champs): (f64, f64) = (d["mppt_w"].as_f64().unwrap(), l.iter().map(|x| x["puissance_w"].as_f64().unwrap()).sum());
        assert!((total - champs).abs() < 0.05 * total, "{total} contre {champs}");
        let n = |k: &str| d["demain"][k].as_f64().unwrap();
        assert!(n("bas_kwh") < n("kwh") && n("kwh") < n("haut_kwh"), "{}", d["demain"]);
        a.docs.remove("mppt");
        let mut p = a.json("prevision").unwrap().clone();
        p["futur"]["emise_ts"] = (t / 1000 - 3 * 3600).into();
        a.docs.insert("prevision", Arc::new(super::super::Doc { json: p, ts: t }));
        let d = construire(&a, &c, t).unwrap();
        assert_eq!((&d["demain"], &d["prevu_kwh"], &d["chargeurs"][0]["q"], &d["chargeurs"][0]["nom"]), (&Value::Null, &Value::Null, &json!("absente"), &json!("Est-sud-est")));
    }

    #[test]
    fn etats_en_mots() {
        assert_eq!([etat("State 252"), etat("Bulk"), etat("State 7")], ["Piloté par le Cerbo", "Charge", "State 7"]);
    }

    #[test]
    fn sommes_au_quart() {
        let (ts, w) = (json!([900, 1800, 2700, 3600]), json!([400.0, 400.0, null, 800.0]));
        assert_eq!((somme(&ts, &w, (0, 3600)), somme(&ts, &w, (900, 1800))), (0.4, 0.1));
    }
}
