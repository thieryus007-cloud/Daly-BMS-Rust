//! Sujet `points` : la valeur de chaque point du socle, arrondie, avec sa qualité.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::{texte, Amonts};
use crate::amont::Source;
use crate::direct::{arrondi, Valeur};

/// Bruit sans usage à l'écran.
const ECARTES: &[&str] = &[
    "gyroscope", "roll", "pitch", "yaw", "rssi", "color_x", "color_y", "level", "reboot_count", "features", "clock_set", "frequency_hz",
];
/// 0 ou 1 en amont, vrai ou faux ici.
const BOOLEENS: &[&str] = &[
    "motion", "vibration", "tamper", "battery_low", "button", "relais", "canal1_relais", "canal2_relais", "charge_autorisee", "decharge_autorisee", "equilibrage", "ignore_ac_in",
];

pub fn ecarte(cle: &str, r#type: &str) -> bool {
    r#type == "objet" || cle.starts_with("accel_") || ECARTES.contains(&cle)
}

pub fn a_deux_etats(cle: &str) -> bool {
    BOOLEENS.contains(&cle)
}

pub fn type_affiche<'a>(cle: &str, r#type: &'a str) -> &'a str {
    if a_deux_etats(cle) { "booleen" } else { r#type }
}

pub fn construire(a: &Amonts) -> Option<BTreeMap<String, Valeur>> {
    a.json("registre")?;
    let valeurs = a.json("valeurs")?["valeurs"].as_array()?;
    let definitions: HashMap<&str, &Value> = a.liste("registre", "/points").iter().map(|p| (texte(p, "id"), p)).collect();
    let muette = a.muette(Source::HomeRules);
    let points = valeurs.iter().filter_map(|x| {
        let id = texte(x, "point");
        let (_, cle) = id.split_once('/')?;
        let d = definitions.get(id)?;
        let r#type = texte(d, "type");
        if ecarte(cle, r#type) {
            return None;
        }
        let v = match (&x["valeur"], x["valeur"].as_f64()) {
            (_, Some(n)) if BOOLEENS.contains(&cle) => Value::Bool(n != 0.0),
            (_, Some(n)) if r#type != "enum" => arrondi(texte(d, "unite"), cle, n).into(),
            (v, _) => v.clone(),
        };
        let q = match texte(x, "qualite") {
            "absente" | "" => "absente",
            _ if muette => "perimee",
            q => q,
        };
        // « Personne depuis 13:18 » : heure du changement, pas celle du dernier message ; pour une valeur trop vieille,
        // c'est l'âge du dernier message qui compte.
        let change = a.memoire.change(id).filter(|_| v.is_boolean() && matches!(q, "mesuree" | "estimee"));
        Some((id.to_string(), Valeur { v, q: q.into(), ts: change.or(x["ts"].as_i64()), d: x["disponible"].as_bool().unwrap_or(false) }))
    });
    Some(points.collect())
}

#[cfg(test)]
mod tests {
    use super::super::essai::maison;
    use super::*;
    use serde_json::json;

    #[test]
    fn valeurs_utiles_arrondies() {
        let mut a = maison();
        let p = construire(&a).unwrap();
        assert_eq!(p.keys().collect::<Vec<_>>(), ["ats:chint/mode", "ble:000000000001/motion", "matter:2/color_temp_k", "matter:2/on", "victron:smartshunt/soc_pct"]);
        assert_eq!((&p["victron:smartshunt/soc_pct"].v, &p["ble:000000000001/motion"].v, &p["matter:2/color_temp_k"].v), (&json!(83.7), &json!(true), &json!(2703.0)));
        a.muettes.push((Source::HomeRules, 5));
        let p = construire(&a).unwrap();
        assert_eq!((p["matter:2/on"].q.as_str(), p["ats:chint/mode"].q.as_str()), ("perimee", "absente"));
        a.docs.remove("registre");
        assert!(construire(&a).is_none());
    }
}
