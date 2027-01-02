//! Contrat avec l'interface : chaque document a exactement les champs de `ui/src/types.ts` (contrat.json), et aucun
//! ne porte d'identifiant matériel. Jeux enregistrés : scripts/maison-bench/donnees.

use std::sync::Arc;

use serde_json::Value;

use super::{construire, points, Amonts, Doc};

const CLES: &[&str] = &[
    "registre", "valeurs", "objets", "lieux", "matter", "automatismes", "alertes", "temperatures", "plan", "prevision", "linge", "eau",
    "bms1", "bms2", "bms3", "mppt", "multiplus", "rs", "ats", "compteurs", "departs", "shelly", "regles",
    "toshiba", "toshiba_regles", "lecteur", "regles_alertes", "acces", "moniteur", "ble", "memoire", "meteo", "radars", "sauvegardes", "reseau",
];

/// Jeu enregistré, complété par sa base et ses changements ; rend aussi son heure (ms).
pub fn jeu(nom: &str) -> (Amonts, i64) {
    let racine = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/maison-bench/donnees");
    let lire = |n: &str, cle: &str| std::fs::read(racine.join(n).join(format!("{cle}.json"))).ok().map(|t| serde_json::from_slice::<Value>(&t).unwrap());
    let j = lire(nom, "jeu").unwrap_or_else(|| panic!("jeu {nom}"));
    let (mut a, mut ts) = j["base"].as_str().map_or_else(|| (Amonts::default(), 0), jeu);
    ts = j["ts"].as_i64().unwrap_or(ts);
    for cle in CLES {
        if let Some(json) = lire(nom, cle) {
            a.docs.insert(cle, Arc::new(Doc { json, ts }));
        }
    }
    for c in j["changements"].as_array().into_iter().flatten() {
        let (cle, chemin) = match c["point"].as_str() {
            Some(p) => {
                let i = a.liste("valeurs", "/valeurs").iter().position(|v| v["point"] == p).unwrap_or_else(|| panic!("point {p}"));
                ("valeurs", format!("/valeurs/{i}"))
            }
            None => (CLES.iter().copied().find(|k| c["cle"] == *k).expect("clé connue"), c["chemin"].as_str().unwrap().to_string()),
        };
        let mut json = a.docs[cle].json.clone();
        if c["point"].is_string() {
            let p = json.pointer_mut(&chemin).unwrap().as_object_mut().unwrap();
            p.extend(c.as_object().unwrap().iter().filter(|(k, _)| *k != "point").map(|(k, v)| (k.clone(), v.clone())));
        } else if let Some(l) = chemin.strip_suffix("/-") {
            json.pointer_mut(l).unwrap().as_array_mut().unwrap().push(c["valeur"].clone());
        } else {
            *json.pointer_mut(&chemin).unwrap_or_else(|| panic!("chemin {chemin}")) = c["valeur"].clone();
        }
        a.docs.insert(cle, Arc::new(Doc { json, ts }));
    }
    (a, ts)
}

/// Documents d'un jeu, tels qu'envoyés aux pages.
fn documents(nom: &str) -> Vec<(&'static str, Value)> {
    let ((a, ts), c) = (jeu(nom), crate::config::essai());
    let mut l: Vec<_> = crate::direct::SUJETS.iter().filter_map(|s| Some((*s, construire(s, &a, &c, ts)?))).collect();
    l.push(("points", serde_json::to_value(points::construire(&a).unwrap()).unwrap()));
    l
}

fn conforme(v: &Value, forme: &Value, contrat: &Value, ou: &str) -> Result<(), String> {
    let non = || Err(format!("{ou} : {forme} attendu, reçu {}", v.to_string().chars().take(80).collect::<String>()));
    if let Some(mot) = forme.as_str() {
        let bon = match mot { "nombre" => v.is_number(), "texte" => v.is_string(), "booleen" => v.is_boolean(), "null" => v.is_null(), "tout" => true, _ => false };
        return if bon { Ok(()) } else { non() };
    }
    let (genre, x) = forme.as_object().and_then(|o| o.iter().next()).ok_or_else(|| format!("{ou} : forme vide"))?;
    match (genre.as_str(), v) {
        ("type", _) => conforme(v, &contrat[x.as_str().unwrap()], contrat, ou),
        ("mot", _) => if v == x { Ok(()) } else { non() },
        ("un", _) => {
            let essais: Vec<_> = x.as_array().unwrap().iter().map(|f| conforme(v, f, contrat, ou)).collect();
            // Une seule forme non nulle : son message dit mieux ce qui manque.
            if essais.iter().any(Result::is_ok) { Ok(()) } else { essais.into_iter().max_by_key(|e| e.as_ref().err().map_or(0, String::len)).unwrap() }
        }
        ("liste", Value::Array(l)) => l.iter().enumerate().try_for_each(|(i, e)| conforme(e, x, contrat, &format!("{ou}[{i}]"))),
        ("table", Value::Object(o)) => o.iter().try_for_each(|(k, e)| conforme(e, x, contrat, &format!("{ou}.{k}"))),
        ("champs", Value::Object(o)) => {
            let voulus = x.as_object().unwrap();
            if let Some(k) = o.keys().find(|k| !voulus.contains_key(*k)) {
                return Err(format!("{ou} : champ {k} absent de types.ts"));
            }
            voulus.iter().try_for_each(|(k, f)| match o.get(k) {
                Some(e) => conforme(e, f, contrat, &format!("{ou}.{k}")),
                None if f.to_string().contains("absent") => Ok(()),
                None => Err(format!("{ou} : champ {k} manquant")),
            })
        }
        _ => non(),
    }
}

/// Adresse MAC, ou 12 chiffres hexadécimaux d'affilée dont une lettre, hors identifiants BLE (clés du registre).
fn identifiant_materiel(texte: &str) -> Option<String> {
    let sans_ble = texte.split("ble:").enumerate().map(|(i, m)| if i == 0 { m } else { m.get(12..).unwrap_or("") }).collect::<String>();
    let sans_ble = sans_ble.split("ble%3A").enumerate().map(|(i, m)| if i == 0 { m } else { m.get(12..).unwrap_or("") }).collect::<String>();
    let mac = sans_ble.as_bytes().windows(17).find(|w| w.iter().enumerate().all(|(i, b)| if i % 3 == 2 { *b == b':' } else { b.is_ascii_hexdigit() }));
    let suite = sans_ble.split(|c: char| !c.is_ascii_hexdigit()).find(|m| m.len() >= 12 && m.bytes().any(|b| b.is_ascii_alphabetic()));
    mac.map(|m| String::from_utf8_lossy(m).into_owned()).or(suite.map(str::to_string))
}

#[test]
fn chaque_document_respecte_le_contrat() {
    let contrat: Value = serde_json::from_str(include_str!("../../ui/contrat.json")).unwrap();
    for nom in ["calme", "nuit", "alarme", "degrade", "presence"] {
        for (sujet, d) in documents(nom) {
            conforme(&d, &contrat["Sujets"]["champs"][sujet], &contrat, sujet).unwrap_or_else(|e| panic!("{nom} : {e}"));
        }
    }
    let mut faux = documents("calme").into_iter().find(|d| d.0 == "registre").unwrap().1;
    faux["zones"][0]["surface"] = 12.into();
    let e = conforme(&faux, &contrat["Sujets"]["champs"]["registre"], &contrat, "registre").unwrap_err();
    assert!(e.contains("surface"), "{e}");
}

#[test]
fn aucun_identifiant_materiel() {
    for nom in ["calme", "nuit", "alarme", "degrade", "presence"] {
        for (sujet, d) in documents(nom) {
            assert_eq!(identifiant_materiel(&d.to_string()), None, "{nom}, {sujet}");
        }
    }
    // Exemples inventés, assemblés ici : le contrôle du dépôt refuse tout ce qui ressemble à un identifiant.
    let (mac, suite) = (["a1", "b2", "c3", "d4", "e5", "f6"].join(":"), ["a1b2c3", "d4e5f6"].concat());
    assert!(identifiant_materiel(&mac).is_some() && identifiant_materiel(&format!("shelly-{suite}")).is_some());
    assert_eq!(identifiant_materiel(&format!("ble:{suite}/motion 1798398561004 appareil=ble%3A{suite}")), None);
}

/// Affiche la synthèse d'un jeu : `JEU=calme cargo test -- --ignored --nocapture montrer`.
#[test]
#[ignore = "aide à la lecture"]
fn montrer() {
    let nom = std::env::var("JEU").unwrap_or_else(|_| "calme".into());
    let d = documents(&nom).into_iter().find(|d| d.0 == "synthese").unwrap().1;
    println!("{}", serde_json::to_string_pretty(&d).unwrap());
}
