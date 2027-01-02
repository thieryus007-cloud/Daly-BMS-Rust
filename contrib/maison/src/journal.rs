//! Derniers déclenchements d'un automatisme, en phrases (docs/dashboards/ecrans/09-automatismes.md § 3).
//! Le journal de home-rules note chaque évaluation : celles qui n'ont rien changé sont comptées ensemble.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

use crate::amont::{encoder, Source};
use crate::config::Config;
use crate::evenements::origine;
use crate::pourquoi::{raison_clim, reglage};
use crate::releves::Maison;
use crate::sujets::registre::{self, Registre};
use crate::sujets::synthese::insecables;
use crate::sujets::{eau, texte};
use crate::synthese::{capitale, entier, virgule};
use crate::web::{erreur, Erreur};

const LUES: usize = 200;
const RENDUES: usize = 20;

pub async fn lire(State(m): State<Arc<Maison>>, Path(id): Path<String>) -> Result<Json<Value>, Erreur> {
    let a = m.amonts();
    let r = registre::construire(&a, &m.config).ok_or_else(|| erreur(StatusCode::SERVICE_UNAVAILABLE, "La maison se charge."))?;
    if !a.liste("automatismes", "/automatismes").iter().any(|x| x["id"] == id.as_str()) {
        return Err(erreur(StatusCode::NOT_FOUND, "Automatisme inconnu."));
    }
    let l = m.amont.lire(Source::HomeRules, &format!("/api/journal?automatisme={}&limite={LUES}", encoder(&id))).await.map_err(|e| {
        tracing::warn!("journal de {id} : {e}");
        erreur(StatusCode::BAD_GATEWAY, "Le journal ne répond pas.")
    })?;
    let mut sortie = Value::from(rendre(l.as_array().map_or(&[], Vec::as_slice), &r, &m.config));
    insecables(&mut sortie);
    Ok(Json(sortie))
}

/// Du plus récent au plus ancien, comme en amont.
fn rendre(l: &[Value], r: &Registre, c: &Config) -> Vec<Value> {
    let mut sortie: Vec<Value> = vec![];
    for e in l {
        let actions: Vec<String> = e["actions"].as_array().into_iter().flatten().filter(|x| x["decision"] == "envoyee").filter_map(|x| action(x, r)).collect();
        let (phrase, propre) = phrase(e, r, c);
        let probleme = e["erreur"].as_str().filter(|t| !t.is_empty());
        if actions.is_empty() && !propre && probleme.is_none() {
            match sortie.last_mut().filter(|x| x["nombre"].as_u64() > Some(0) && x["actions"].as_array().is_some_and(Vec::is_empty) && x["sans_effet"] == true) {
                Some(x) => x["nombre"] = json!(x["nombre"].as_u64().unwrap_or(0) + 1),
                None => sortie.push(json!({"ts": e["ts"], "texte": "", "actions": [], "erreur": null, "nombre": 1, "sans_effet": true})),
            }
        } else {
            sortie.push(json!({"ts": e["ts"], "texte": phrase, "actions": actions, "erreur": probleme, "nombre": 1, "sans_effet": false}));
        }
        if sortie.len() > RENDUES {
            sortie.pop();
            break;
        }
    }
    for x in &mut sortie {
        if x["sans_effet"] == true {
            let n = x["nombre"].as_u64().unwrap_or(1);
            x["texte"] = if n == 1 { "Une évaluation sans effet".into() } else { format!("{n} évaluations sans effet").into() };
        }
    }
    sortie
}

/// La phrase d'une entrée ; vrai si elle compte même sans action : une décision publiée, un réglage changé.
fn phrase(e: &Value, r: &Registre, c: &Config) -> (String, bool) {
    let (d, note) = (&e["declencheur"], texte(e, "note"));
    match texte(d, "type") {
        "decision" => decision(note).map_or_else(|| ("Décision publiée.".into(), true), |t| (t, true)),
        "consigne" => (consigne(note, c), true),
        _ => (declencheur(d, r).map_or_else(|| "Le programme l’a décidé.".into(), |x| x.1), false),
    }
}

/// « décision toshiba:Shorai-32 : {…} (créneau 00:00 on en relance …) » : la raison, puis ce qui est demandé.
fn decision(note: &str) -> Option<String> {
    let (objet, suite) = note.strip_prefix("décision ")?.split_once(" : ")?;
    let (valeur, raison) = match suite.starts_with('{') {
        true => {
            let fin = suite.find('}')? + 1;
            (serde_json::from_str::<Value>(&suite[..fin]).ok()?, suite[fin..].trim())
        }
        false => { let (v, r) = suite.split_once(' ').unwrap_or((suite, "")); (json!(v), r) }
    };
    let raison = raison.strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or(raison);
    if objet == "lg:chauffe-eau" {
        return Some(eau::phrase(raison, None, None, None));
    }
    let voulu = if valeur["action"] == "off" { "arrêt".into() } else { reglage(&valeur) };
    let raison = capitale(&raison_clim(raison));
    Some(if voulu.is_empty() { format!("{raison}.") } else { format!("{raison}. Demandé : {voulu}.") })
}

/// « consigne « SOC minimum pour chauffer » : 95 — page …, <adresse>, … » : le nom simple du réglage, sans adresse.
fn consigne(note: &str, c: &Config) -> String {
    let (dit, par) = note.split_once(" — ").unwrap_or((note, ""));
    let ou = origine(par, "home-rules", None).map_or_else(String::new, |x| format!(" {}", x.0.depuis()));
    let Some((nom, valeur)) = dit.split_once("« ").and_then(|x| x.1.split_once(" » : ")) else { return format!("Réglage changé{ou}.") };
    let nom = c.maison.reglages.get(nom).map_or_else(|| nom.replace('\'', "’"), |r| r.nom.clone());
    format!("Réglage changé{ou} : {nom} : {}.", match valeur { "true" => "oui", "false" => "non", v => v })
}

fn action(x: &Value, r: &Registre) -> Option<String> {
    if let Some(t) = x["notification"].as_str() {
        return Some(format!("Message envoyé : {}", t.trim_start_matches(|c: char| !c.is_alphanumeric()).trim()));
    }
    let o = r.objets.iter().find(|o| o.id == texte(x, "objet"));
    let (nom, genre, v) = (o.map_or("Appareil", |o| o.court.as_str()), o.map_or("", |o| o.genre.as_str()), &x["valeur"]);
    let nombre = |v: &Value| v.as_f64().map(entier);
    Some(format!("{nom} : {}", match (genre, texte(x, "action")) {
        ("lampe", "on") => "allumée".into(),
        ("lampe", "off") => "éteinte".into(),
        ("lampe", "toggle") => "allumée ou éteinte".into(),
        ("lampe", "brightness") => format!("{} %", nombre(v)?),
        ("lampe", "color_temp") => format!("{} K", nombre(v)?),
        ("prise", "on") => "mise en marche".into(),
        ("prise", "off") => "coupée".into(),
        ("enceinte", "volume") => format!("volume à {}", nombre(&v["volume"])?),
        ("enceinte", "suivant") => "titre suivant".into(),
        ("enceinte", "precedent") => "titre précédent".into(),
        ("enceinte", "basculer") => "lecture ou pause".into(),
        ("enceinte", "pause") => "pause".into(),
        ("enceinte", "reprendre" | "jouer") => "musique lancée".into(),
        ("enceinte", "annoncer" | "annonce" | "dire") => "annonce parlée".into(),
        (_, a) => a.replace('_', " "),
    }))
}

/// Ce qui a déclenché un automatisme ; `None` : le programme a décidé seul.
pub fn declencheur(d: &Value, r: &Registre) -> Option<(&'static str, String)> {
    let o = r.objets.iter().find(|o| o.id == texte(d, "objet_id"));
    let nom = o.map_or("Un appareil", |o| o.court.as_str());
    let lieu = o.and_then(|o| r.zones.iter().find(|z| Some(&z.id) == o.lieu.as_ref())).map_or(nom, |z| z.court.as_str());
    let v = &d["valeur"];
    Some(match (texte(d, "type"), texte(d, "geste"), texte(d, "cle")) {
        ("evenement", "appui", _) => ("hand", format!("{nom} : un appui.")),
        ("evenement", "double_appui", _) => ("hand", format!("{nom} : double appui.")),
        ("evenement", "appui_long", _) => ("hand", format!("{nom} : appui long.")),
        ("evenement", "rotation_horaire" | "rotation_antihoraire", _) => ("hand", format!("{nom} : tournée.")),
        ("evenement", ..) => ("hand", format!("{nom} : un geste.")),
        ("etat", _, "occupied") if *v == true => ("footprints", format!("Quelqu’un est entré : {lieu}.")),
        ("etat", _, "occupied") => ("footprints", format!("Plus personne : {lieu}.")),
        ("etat", _, "motion") => ("door-closed", format!("{nom} a bougé.")),
        ("etat", _, "disponible") => ("cloud-off", format!("{nom} {}.", if *v == true { "répond de nouveau" } else { "ne répond plus" })),
        ("etat", _, cle @ ("smoke" | "co" | "leak" | "freeze")) => {
            let (icone, quoi, fin) = match cle {
                "smoke" => ("flame", "Fumée détectée", "Plus de fumée"),
                "co" => ("flame", "Monoxyde de carbone détecté", "Plus de monoxyde de carbone"),
                "leak" => ("droplets", "Fuite d’eau détectée", "Plus de fuite"),
                _ => ("snowflake", "Gel détecté", "Plus de gel"),
            };
            (icone, format!("{} : {lieu}.", if *v == true { quoi } else { fin }))
        }
        ("etat", _, "testing") => ("flame", format!("{nom} : essai du détecteur.")),
        ("etat", _, "battery_low") => ("battery-low", format!("{nom} : pile faible.")),
        ("etat", _, "battery_pct") => ("battery-low", format!("{nom} : pile à {} %.", v.as_f64().map(entier)?)),
        ("etat", _, "soc_pct") => ("battery-low", format!("Batterie à {} %.", v.as_f64().map(entier)?)),
        ("etat", _, "temperature_c") => ("thermometer", format!("{nom} : {} °C.", v.as_f64().map(virgule)?)),
        ("etat", _, "power_w") => ("zap", format!("{nom} : {} W.", v.as_f64().map(entier)?)),
        ("etat", ..) => ("workflow", format!("{nom} a changé d’état.")),
        ("heure", ..) => ("clock-3", format!("Heure prévue : {}.", texte(d, "a"))),
        ("soleil", ..) => {
            let quoi = if texte(d, "evenement") == "lever" { "lever" } else { "coucher" };
            ("sun", match d["decalage_min"].as_i64().unwrap_or(0) {
                0 => format!("{} du soleil.", capitale(quoi)),
                n => format!("{} min {} le {quoi} du soleil.", n.abs(), if n < 0 { "avant" } else { "après" }),
            })
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sujets::contrat::jeu;

    #[test]
    fn declenchements_en_phrases() {
        let (a, _) = jeu("calme");
        let c = crate::config::essai();
        let r = registre::construire(&a, &c).unwrap();
        let e = |ts: i64, d: Value, actions: Value, note: &str| json!({"ts": ts, "declencheur": d, "actions": actions, "note": note, "erreur": null, "mode": "actif"});
        let presence = |v: bool| json!({"type": "etat", "cle": "occupied", "objet_id": "matter:11", "valeur": v});
        let rien = json!([{"objet": "matter:7", "action": "on", "decision": "ignoree", "raison": "déjà dans l'état demandé"}]);
        let mut l = vec![e(9, presence(true), json!([{"objet": "matter:7", "action": "on", "decision": "envoyee"}]), "")];
        l.extend((5..8).rev().map(|t| e(t, presence(true), rien.clone(), "")));
        l.push(e(4, json!({"type": "heure", "a": "08:00"}), json!([{"decision": "envoyee", "notification": "🧺 Départ conseillé."}]), ""));
        l.push(json!({"ts": 3, "declencheur": {"type": "table"}, "actions": [], "erreur": "table illisible"}));
        l.push(e(2, json!({"type": "table"}), json!([]), "table x v1"));
        let s = rendre(&l, &r, &c);
        let dit: Vec<_> = s.iter().map(|x| format!("{} | {} | {} | {}", x["ts"], x["texte"].as_str().unwrap(), x["actions"], x["erreur"])).collect();
        assert_eq!(dit, ["9 | Quelqu’un est entré : Bain 2. | [\"Bain 2 : allumée\"] | null", "7 | 3 évaluations sans effet | [] | null", "4 | Heure prévue : 08:00. | [\"Message envoyé : Départ conseillé.\"] | null",
            "3 | Le programme l’a décidé. | [] | \"table illisible\"", "2 | Une évaluation sans effet | [] | null"]);
        assert_eq!((s[1]["nombre"].as_u64(), s.iter().filter(|x| x["sans_effet"] == true).count()), (Some(3), 2));
        let beaucoup: Vec<_> = (0..60).map(|t| e(t, presence(true), json!([{"objet": "matter:7", "action": "off", "decision": "envoyee"}]), "")).collect();
        assert_eq!(rendre(&beaucoup, &r, &c).len(), RENDUES);
    }

    #[test]
    fn decisions_et_reglages() {
        let c = crate::config::essai();
        assert_eq!(decision("décision toshiba:Shorai-32 : {\"action\":\"on\",\"fan\":null,\"mode\":\"heat\",\"power_level\":50,\"preset\":\"eco\",\"target_temp\":20} (créneau 00:00 on en relance (sous 16 °C, jusqu’à 18 °C))").as_deref(),
            Some("Créneau de 00:00, relance sous 16 °C, jusqu’à 18 °C. Demandé : chauffage Éco 50 %, 20 °C."));
        assert_eq!(decision("décision toshiba:budget : {\"delester\":null,\"demarrer\":null} (rien à démarrer)").as_deref(), Some("Rien à démarrer."));
        assert!(decision("décision lg:chauffe-eau : VACATION (SOC bas)").unwrap().ends_with('.'));
        let t = consigne("consigne « SOC minimum pour chauffer » : 95 — page /#/x, 192.0.2.4, Edge (Windows)", &c);
        assert_eq!(t, "Réglage changé depuis la page Automatismes : Batterie minimum pour chauffer : 95.");
        assert_eq!(consigne("consigne « Suivre le plan » : false — API, 192.0.2.4, node", &c), "Réglage changé par un programme de la maison : Suivre les créneaux du plan d’énergie : non.");
        assert_eq!(consigne("consigne « Slider » : 1300", &c), "Réglage changé : Slider : 1300.");
    }
}
