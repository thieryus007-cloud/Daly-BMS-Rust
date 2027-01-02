//! Sujet `clim` : les trois climatiseurs, la règle de chacun et le budget commun (02-donnees.md § 8).

use serde_json::{json, Value};

use super::pieces::Points;
use super::registre::Registre;
use super::{dixieme, frais, points, registre, synthese, texte, vieux, Amonts};
use crate::amont::Source;
use crate::config::Config;
use crate::horloge::local;

/// energy-manager publie l'état de ses règles toutes les 30 s.
const AGE_MAX_MS: i64 = 180_000;

/// Décision sans le nom du programme qui l'a prise : « créneau 00:00 off (shorai-33-programme) ».
fn decision(v: &Value) -> Option<String> {
    let t = v.as_str()?.trim();
    let sans = t.strip_suffix(')').and_then(|d| d.rsplit_once(" (")).filter(|(_, p)| p.ends_with("-programme")).map_or(t, |(d, _)| d);
    (!sans.is_empty()).then(|| sans.to_string())
}

/// Créneau en cours : le dernier commencé aujourd'hui, sinon le dernier de la veille. « HH:MM » se compare en texte.
fn creneau<'a>(creneaux: &'a Value, heure: &str) -> Option<&'a Value> {
    let l = creneaux.as_array()?;
    l.iter().filter(|c| texte(c, "at") <= heure).max_by_key(|c| texte(c, "at")).or_else(|| l.iter().max_by_key(|c| texte(c, "at")))
}

/// Température de la pièce, et le capteur qui la donne ; sans capteur, la sonde de l'unité et `None`.
fn piece(r: &Registre, p: &Points, lieu: Option<&String>, suivi: &Value, unite: Option<f64>, c: &Config) -> (Option<f64>, Option<String>) {
    let capteur = lieu.and_then(|z| r.objets.iter().filter(|o| o.genre == "climat" && o.lieu.as_ref() == Some(z) && !c.maison.hors_piece.contains(&o.id)).find_map(|o| {
        let v = p.get(&format!("{}/temperature_c", o.id)).filter(|v| v.d && v.q == "mesuree")?;
        Some((v.v.as_f64(), Some(o.court.clone())))
    }));
    capteur.unwrap_or_else(|| {
        let source = suivi["room_src"].as_str().filter(|s| *s != "unité").map(|_| "Capteur de la pièce".to_string());
        (suivi["room_temp_c"].as_f64().map(dixieme).or(unite), source)
    })
}

fn unite(u: &Value, a: &Amonts, c: &Config, r: &Registre, p: &Points, maintenant: i64) -> Option<Value> {
    let (nom, e) = (u["node"].as_str()?, &u["state"]);
    let (id, regles) = (format!("toshiba:{nom}"), a.json("toshiba_regles").unwrap_or(&Value::Null));
    let (reglage, suivi) = (&regles["config"]["units"][nom], &regles["status"]["units"][nom]);
    let nombre = |k: &str| e[k].as_f64().map(dixieme);
    let lieu = r.objets.iter().find(|o| o.id == id).and_then(|o| o.lieu.clone());
    let (piece_c, piece_source) = piece(r, p, lieu.as_ref(), suivi, nombre("current_temp"), c);
    let en_cours = creneau(&reglage["slots"], &local(maintenant).format("%H:%M").to_string()).unwrap_or(&Value::Null);
    let pilotage = match texte(reglage, "mode") { "auto" => Some("auto"), "observe" => Some("observation"), "manual" => Some("manuel"), _ => None };
    let en_ligne = u["availability"] == "online";
    Some(json!({
        "id": id, "lieu": lieu, "en_ligne": en_ligne,
        "q": if e["power"].is_null() { "absente" } else if !en_ligne || a.muette(Source::Daly) { "perimee" } else { "mesuree" },
        "marche": e["power"], "mode": e["mode"], "consigne_c": nombre("target_temp"), "unite_c": nombre("current_temp"), "piece_c": piece_c, "piece_source": piece_source,
        "preset": e["preset"], "niveau_pct": nombre("pwr_level"), "ventilation": e["fan"], "balayage": e["swing"], "autonettoyage": e["self_clean"],
        "regle": {
            "pilotage": pilotage, "texte": decision(&suivi["decision"]), "jusqua": suivi["until"], "suspendue": suivi["suspended"], "delestee": suivi["shed"] == true,
            "relance_sous_c": en_cours["temp_low"], "arret_a_c": en_cours["temp_high"], "priorite": reglage["priority"],
        },
    }))
}

/// Température prévue sur 24 h des pièces apprises par le planificateur.
fn prevues(a: &Amonts, maintenant: i64) -> Vec<Value> {
    let Some(x) = a.json("prevision").filter(|x| frais(&x["futur"]["emise_ts"], maintenant)) else { return Vec::new() };
    let (ms, l) = (|t: &Value| t.as_i64().map(|t| t * 1000), |v: &Value| v.as_array().cloned().unwrap_or_default());
    let extreme = |v: &Value| json!({"ts": ms(&v["ts"]), "c": v["c"]});
    x["pieces"].as_array().into_iter().flatten().filter(|p| p["min"].is_object() && p["max"].is_object()).map(|p| json!({
        "lieu": p["id"], "points": l(&p["ts"]).iter().zip(l(&p["c"])).map(|(t, c)| json!([ms(t), c])).collect::<Vec<_>>(),
        "min": extreme(&p["min"]), "max": extreme(&p["max"]), "erreur_c": p["erreur_24h_c"],
    })).collect()
}

/// Plan de chauffage simulé par le planificateur : puissance de chaque pièce, heure par heure, et ce qu'il économiserait.
fn chauffage(a: &Amonts, maintenant: i64) -> Value {
    let Some(x) = a.json("prevision").map(|x| &x["chauffage"]).filter(|x| frais(&x["emis_ts"], maintenant)) else { return Value::Null };
    let l = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let ts: Vec<i64> = l(&x["ts"]).iter().filter_map(|t| Some(t.as_i64()? * 1000)).collect();
    let pieces: Vec<Value> = l(&x["pieces"])
        .iter()
        .filter(|p| ts.len() == 24 && l(&p["w"]).len() == 24 && l(&p["occupee"]).len() == 24)
        .map(|p| json!({
            "lieu": p["id"], "heures": ts.iter().zip(l(&p["w"])).zip(l(&p["occupee"])).map(|((t, w), o)| json!([t, w, o])).collect::<Vec<_>>(), "presence_jours": p["presence_jours"],
            "gain_kwh": p["gain_kwh"], "gain_bas_kwh": p["gain_bas_kwh"], "gain_haut_kwh": p["gain_haut_kwh"],
            "ecart_vide_c": p["ecart_vide_c"], "ecart_bas_c": p["ecart_bas_c"], "degre_kwh": p["degre_kwh"],
        }))
        .collect();
    if pieces.is_empty() {
        return Value::Null;
    }
    json!({"actuel_kwh": x["actuel_kwh"], "kwh": x["kwh"], "batterie_actuelle_kwh": x["batterie_actuelle_kwh"], "batterie_kwh": x["batterie_kwh"], "pieces": pieces})
}

pub fn construire(a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    let (r, p) = (registre::construire(a, c)?, points::construire(a)?);
    let regles = a.json("toshiba_regles").unwrap_or(&Value::Null);
    let (s, n) = (&regles["status"], |v: &Value| v.as_f64().map(f64::round));
    let q = if s["power_w"].is_null() { "absente" } else if vieux(&s["ts"], maintenant, AGE_MAX_MS).1 || a.muette(Source::Daly) { "perimee" } else { "mesuree" };
    let mut unites: Vec<_> = a.liste("toshiba", "/units").iter().filter_map(|u| unite(u, a, c, &r, &p, maintenant)).collect();
    a.json("toshiba")?;
    unites.sort_by(|x, y| texte(x, "id").cmp(texte(y, "id")));
    Some(json!({
        "exterieur_c": synthese::dehors(a, &p)["temperature_c"], "unites": unites, "prevues": prevues(a, maintenant), "chauffage": chauffage(a, maintenant),
        "budget": {
            "puissance_w": n(&s["power_w"]), "moyenne_w": n(&s["avg15_w"]), "budget_w": n(&regles["config"]["budget_w"]), "depart_sous_w": n(&regles["config"]["start_below_w"]),
            "attente_s": n(&s["settle_left_s"]), "decision": decision(&s["budget"]["decision"]), "saison": s["season"], "q": q,
        },
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::contrat::jeu;
    use super::super::Doc;
    use super::*;

    /// Modifie un document du jeu.
    fn changer(a: &mut Amonts, cle: &'static str, chemin: &str, v: Value) {
        let d = &a.docs[cle];
        let (mut json, ts) = (d.json.clone(), d.ts);
        *json.pointer_mut(chemin).unwrap_or_else(|| panic!("{cle}{chemin}")) = v;
        a.docs.insert(cle, Arc::new(Doc { json, ts }));
    }

    #[test]
    fn unites_du_jeu_calme() {
        let ((mut a, t), c) = (jeu("calme"), crate::config::essai());
        let d = construire(&a, &c, t).unwrap();
        let l = d["unites"].as_array().unwrap();
        assert_eq!(l.iter().map(|u| u["id"].as_str().unwrap()).collect::<Vec<_>>(), ["toshiba:Shorai-31", "toshiba:Shorai-32", "toshiba:Shorai-33"]);
        assert!(l.iter().all(|u| u["en_ligne"] == true && u["q"] == "mesuree" && u["lieu"].is_string() && !u["regle"]["texte"].as_str().unwrap().contains("programme")));
        // Deux chambres ont un capteur ; la cuisine n'a que la sonde de son unité.
        assert_eq!(l.iter().map(|u| u["piece_source"].is_string()).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!((&d["budget"]["budget_w"], &d["budget"]["q"]), (&json!(900.0), &json!("mesuree")));

        // Le capteur de la chambre se tait : la règle garde sa dernière température.
        let i = a.liste("valeurs", "/valeurs").iter().position(|v| v["point"] == "matter:31/temperature_c").unwrap();
        changer(&mut a, "valeurs", &format!("/valeurs/{i}/disponible"), json!(false));
        changer(&mut a, "toshiba_regles", "/status/units/Shorai-31/room_temp_c", json!(15.04));
        changer(&mut a, "toshiba_regles", "/status/units/Shorai-31/suspended", json!("next_slot"));
        changer(&mut a, "toshiba", "/units/2/availability", json!("offline"));
        let d = construire(&a, &c, t + 400_000).unwrap();
        let (u, v) = (&d["unites"][0], &d["unites"][2]);
        assert_eq!((&u["piece_c"], &u["piece_source"], &u["regle"]["suspendue"]), (&json!(15.0), &json!("Capteur de la pièce"), &json!("next_slot")));
        assert_eq!((&v["en_ligne"], &v["q"], &d["budget"]["q"]), (&json!(false), &json!("perimee"), &json!("perimee")));
        a.docs.remove("toshiba_regles");
        let d = construire(&a, &c, t).unwrap();
        assert_eq!((&d["unites"][0]["regle"]["pilotage"], &d["budget"]["q"]), (&Value::Null, &json!("absente")), "règles pas encore reçues");
    }

    #[test]
    fn pieces_prevues() {
        let ((a, t), c) = (jeu("calme"), crate::config::essai());
        let p = construire(&a, &c, t).unwrap()["prevues"].clone();
        // La cuisine, suivie depuis trop peu de jours, n'annonce rien.
        assert_eq!(p.as_array().unwrap().iter().map(|x| x["lieu"].as_str().unwrap()).collect::<Vec<_>>(), ["etage-3-chambre-1", "etage-3-chambre-2"]);
        let l = p[0]["points"].as_array().unwrap();
        assert!(l.len() == 24 && l[0][0].as_i64().unwrap() > t && p[0]["min"]["c"].as_f64() <= l[0][1].as_f64());
        let vieux = construire(&a, &c, t + 6 * 3_600_000).unwrap();
        assert_eq!((&vieux["prevues"], &vieux["chauffage"]), (&json!([]), &Value::Null), "prévision trop vieille");
    }

    #[test]
    fn creneau_en_cours() {
        let l = json!([{"at": "06:30", "temp_low": 18}, {"at": "22:00", "temp_low": 15}]);
        assert_eq!(["03:00", "06:30", "21:59", "23:10"].map(|h| creneau(&l, h).unwrap()["temp_low"].as_i64().unwrap()), [15, 18, 18, 15]);
        assert!(creneau(&json!([]), "03:00").is_none() && creneau(&Value::Null, "03:00").is_none());
    }

    #[test]
    fn decision_sans_programme() {
        assert_eq!(decision(&json!("créneau 00:00 on en relance (sous 16 °C, jusqu’à 18 °C) (shorai-31-programme)")).unwrap(), "créneau 00:00 on en relance (sous 16 °C, jusqu’à 18 °C)");
        assert_eq!(decision(&json!("arrêt (hors saison)")).unwrap(), "arrêt (hors saison)");
        assert_eq!((decision(&json!("")), decision(&Value::Null)), (None, None));
    }
    #[test]
    fn plan_de_chauffage() {
        let ((mut a, t), c) = (jeu("calme"), crate::config::essai());
        let p = construire(&a, &c, t).unwrap()["chauffage"].clone();
        assert_eq!(p["pieces"].as_array().unwrap().iter().map(|x| x["lieu"].as_str().unwrap()).collect::<Vec<_>>(), ["etage-3-chambre-1", "etage-3-chambre-2"]);
        let h = p["pieces"][1]["heures"].as_array().unwrap();
        assert!(h.len() == 24 && h[0][0].as_i64().unwrap() > t - 3_600_000 && h[0][2].is_boolean(), "{h:?}");
        assert!(p["kwh"].as_f64() < p["actuel_kwh"].as_f64() && p["pieces"][0]["presence_jours"].is_null());
        // Chauffage arrêté ou rien d'appris : pas de plan.
        changer(&mut a, "prevision", "/chauffage", Value::Null);
        assert_eq!(construire(&a, &c, t).unwrap()["chauffage"], Value::Null);
    }
}
