//! Pièces de la synthèse : ce que montre chaque case de la coupe (docs/dashboards/02-donnees.md § 5).

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::registre::{Objet, Registre};
use crate::config::Config;
use crate::direct::Valeur;
use crate::synthese::{entier, heure};

pub type Points = BTreeMap<String, Valeur>;

/// Valeur utilisable : reçue, et d'un appareil joignable.
pub fn vive<'a>(p: &'a Points, objet: &str, cle: &str) -> Option<&'a Valeur> {
    p.get(&format!("{objet}/{cle}")).filter(|v| v.d && matches!(v.q.as_str(), "mesuree" | "estimee"))
}
pub fn nombre(p: &Points, objet: &str, cle: &str) -> Option<f64> {
    vive(p, objet, cle)?.v.as_f64()
}
pub fn vrai(p: &Points, objet: &str, cle: &str) -> Option<bool> {
    vive(p, objet, cle)?.v.as_bool()
}

/// Lumière bleutée : blanc froid ou teinte entre 180 et 270°.
fn froide(p: &Points, id: &str) -> bool {
    let teinte = vive(p, id, "color_mode").is_some_and(|m| m.v == "hs");
    if teinte { nombre(p, id, "hue_deg").is_some_and(|h| (180.0..=270.0).contains(&h)) } else { nombre(p, id, "color_temp_k").is_some_and(|k| k > 4500.0) }
}

/// Effet d'une unité en marche ; une simple ventilation ne chauffe ni ne refroidit.
pub fn effet(p: &Points, id: &str) -> Option<&'static str> {
    let mode = vive(p, id, "mode").and_then(|m| m.v.as_str()).unwrap_or("");
    Some(match (vrai(p, id, "power")?, mode) {
        (true, "heat") => "chauffe",
        (true, "cool" | "dry") => "refroidit",
        _ => "arret",
    })
}

/// Complément d'une case : le premier appareil qui a quelque chose à dire.
fn complement(p: &Points, objets: &[&Objet]) -> Option<(&'static str, String)> {
    let genre = |g: &str| objets.iter().copied().filter(move |o| o.genre == g).collect::<Vec<_>>();
    let prises = genre("prise");
    let watts = |o: &Objet| nombre(p, &o.id, "power_w").map(|w| format!("{} W", entier(w)));
    genre("eau").iter().find_map(|o| Some(("droplets", format!("{}°", entier(nombre(p, &o.id, "temp_c")?)))))
        .or_else(|| (!genre("batterie").is_empty()).then(|| Some(("battery-charging", format!("{} %", entier(nombre(p, "victron:smartshunt", "soc_pct")?)))))?)
        .or_else(|| objets.iter().find_map(|o| Some(("sun", format!("{} W/m²", entier(nombre(p, &o.id, "irradiance_wm2")?))))))
        .or_else(|| prises.iter().filter(|o| o.id == "matter:3").find_map(|o| Some(("washing-machine", if nombre(p, &o.id, "power_w")? >= 10.0 { "En marche" } else { "Prêt" }.into()))))
        .or_else(|| prises.iter().filter(|o| o.protege).find_map(|o| Some(("refrigerator", watts(o)?))))
        .or_else(|| prises.iter().find_map(|o| Some(("plug", watts(o)?))))
        .or_else(|| genre("mouvement").iter().find_map(|o| Some(("door-closed", vive(p, &o.id, "motion")?.ts.map(|t| heure(t / 1000))?))))
}

fn piece(p: &Points, objets: &[&Objet], c: &Config) -> Value {
    let genre = |g: &'static str| objets.iter().copied().filter(move |o| o.genre == g);
    let climat = genre("climat").filter(|o| !c.maison.hors_piece.contains(&o.id)).find_map(|o| {
        let v = p.get(&format!("{}/temperature_c", o.id)).filter(|v| v.v.is_number())?;
        Some((v.v.clone(), v.q.clone(), p.get(&format!("{}/humidity_pct", o.id)).map_or(Value::Null, |h| h.v.clone())))
    });
    // Sans capteur dans la pièce : la sonde de l'unité, qui n'est qu'une estimation.
    let climat = climat.or_else(|| genre("clim").find_map(|o| {
        let v = p.get(&format!("{}/current_temp", o.id)).filter(|v| v.v.is_number())?;
        Some((v.v.clone(), if v.q == "mesuree" { "estimee".into() } else { v.q.clone() }, Value::Null))
    }));
    let (temperature, q, humidite) = climat.map_or((Value::Null, None, Value::Null), |(t, q, h)| (t, Some(q), h));

    let presences: Vec<(bool, Option<i64>)> = genre("presence").filter_map(|o| Some((vrai(p, &o.id, "occupied")?, vive(p, &o.id, "occupied")?.ts))).collect();
    let presence = (!presences.is_empty()).then(|| presences.iter().any(|x| x.0));
    let lampes: Vec<(bool, &str)> = genre("lampe").filter_map(|o| Some((vrai(p, &o.id, "on")?, o.id.as_str()))).collect();
    let lumiere = if lampes.is_empty() { None } else {
        Some(match lampes.iter().find(|l| l.0) { None => "eteinte", Some((_, id)) if froide(p, id) => "froide", _ => "chaude" })
    };
    let effets: Vec<_> = genre("clim").filter_map(|o| effet(p, &o.id)).collect();
    let clim = effets.iter().find(|e| **e != "arret").or(effets.first());
    let (icone, texte) = complement(p, objets).unzip();
    json!({
        "temperature_c": temperature, "humidite_pct": humidite, "q": q, "presence": presence, "dernier_passage": presences.iter().filter(|x| !x.0).filter_map(|x| x.1).max(),
        "lumiere": lumiere, "clim": clim, "icone": icone, "texte": texte, "vide": objets.is_empty(),
    })
}

pub fn construire(r: &Registre, p: &Points, c: &Config) -> BTreeMap<String, Value> {
    r.zones.iter().map(|z| {
        let objets: Vec<&Objet> = r.objets.iter().filter(|o| !o.masque && o.lieu.as_ref() == Some(&z.id)).collect();
        (z.id.clone(), piece(p, &objets, c))
    }).collect()
}
