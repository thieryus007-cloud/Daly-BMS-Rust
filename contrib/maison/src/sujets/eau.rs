//! Sujet `eau` : le chauffe-eau, la raison de la règle en phrase (02-donnees.md § 2) et son prochain créneau (§ 8).

use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};

use super::pieces::{nombre, vrai};
use super::synthese::insecables;
use super::{dixieme, frais, plan, points, vieux, Amonts};
use crate::amont::Source;
use crate::horloge;
use crate::synthese::{capitale, entier, heure, quand, virgule};

/// LG est relu toutes les 10 min.
const AGE_MAX_MS: i64 = 25 * 60_000;
pub const ID: &str = "lg:chauffe-eau";

/// La raison d'energy-manager en phrase ; une raison inconnue reste lisible telle quelle. `autre` : prochain créneau du plan.
pub fn phrase(raison: &str, soc_min: Option<f64>, soleil_min: Option<f64>, autre: Option<String>) -> String {
    let fixe = match raison.trim() {
        "SOC bas" => return soc_min.map_or("Attend que la batterie se remplisse.".into(), |s| format!("Attend que la batterie atteigne {} %.", entier(s))),
        "irradiance faible" => return format!("Attend plus de soleil{}.", soleil_min.map_or_else(String::new, |w| format!(" ({} W/m² au moins)", entier(w)))),
        "hors créneau du plan" => return format!("Le plan a choisi un autre moment{}.", autre.map_or_else(String::new, |t| format!(" : {t}"))),
        "cuve à température cible" => "L’eau est à la température voulue.",
        "batterie en décharge" => "Attend que le soleil couvre la maison.",
        "batterie pleine" => "La batterie est pleine : le soleil en trop chauffe l’eau.",
        "conditions OK" => "Le soleil suffit : l’eau chauffe.",
        "créneau du plan" => "C’est le moment choisi par le plan.",
        "chauffe garantie" => "Le soleil n’a pas suffi ces derniers jours : la batterie aide à chauffer l’eau.",
        "mode manuel" => "Mode choisi à la main : la logique attend.",
        "réseau connecté" => "Réseau électrique connecté : la chauffe attend.",
        "données manquantes : mode conservé" => "Une mesure manque : dernier mode gardé.",
        r => return format!("{}{}", capitale(r), if r.ends_with(['.', '!', '?']) { "" } else { "." }),
    };
    fixe.into()
}

const JOURS: [&str; 7] = ["Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi", "Dimanche"];

/// Chauffe garantie d'energy-manager (`water_heater.rule.garantie`) en une phrase ; `None` : pas publiée.
fn garantie(g: &Value, maintenant: i64) -> Option<String> {
    let (kwh, n) = (|w: f64| virgule(dixieme(w / 1000.0)), |k: &str| g[k].as_f64());
    Some(match g["etat"].as_str()? {
        "desactivee" => "Désactivée".into(),
        "en_cours" => format!("En cours, jusqu’à {} °C : {} kWh de batterie sur {} au plus", entier(n("consigne_c")?), kwh(g["en_cours"]["batterie_wh"].as_f64()?), kwh(n("budget_wh")?)),
        "attend" => format!("Aujourd’hui, attend : {}", g["attente"].as_str()?),
        _ => {
            let jour = NaiveDate::parse_from_str(g["prochaine"].as_str()?, "%Y-%m-%d").ok()?;
            let dans = match (jour - horloge::jour(maintenant)).num_days() {
                0 => "Aujourd’hui",
                1 => "Demain",
                _ => JOURS[jour.weekday().num_days_from_monday() as usize],
            };
            format!("{dans} dès {} h, sauf chauffe solaire avant", entier(n("debut_h")?))
        }
    })
}

/// « demain 12:30 – 14:00 »
fn moment((debut, fin): (i64, i64), maintenant: i64) -> String {
    format!("{} – {}", quand(debut, maintenant / 1000).replace("vers ", ""), heure(fin))
}

pub fn construire(a: &Amonts, maintenant: i64) -> Option<Value> {
    let (w, p) = (&a.json("regles")?["water_heater"], points::construire(a)?);
    let n = |k: &str| w[k].as_f64().map(dixieme);
    let mode = w["mode"].as_str().filter(|m| matches!(*m, "VACATION" | "HEAT_PUMP" | "TURBO"));
    let (lu, vieille) = vieux(&w["last_read_ts"], maintenant, AGE_MAX_MS);
    let q = if w["current_temp_c"].is_null() { "absente" } else if vieille || a.muette(Source::EnergyManager) { "perimee" } else { "mesuree" };
    let prochain = a.json("plan").filter(|x| frais(&x["emis_ts"], maintenant)).and_then(|x| plan::chauffe(x).into_iter().find(|c| c.1 * 1000 > maintenant));
    let autre = prochain.filter(|(d, _)| d * 1000 > maintenant).map(|c| moment(c, maintenant));
    let mut garantie: Value = garantie(&w["rule"]["garantie"], maintenant).into();
    insecables(&mut garantie);
    let mut raison: Value = w["rule"]["reason"].as_str().filter(|r| !r.trim().is_empty()).map(|r| phrase(r, n("soc_min_pct"), n("irradiance_min_wm2"), autre)).into();
    insecables(&mut raison);
    let m = &w["rule"]["manuel"];
    let manuel = m["mode"].as_str().zip(vieux(&m["jusqua"], maintenant, 0).0).map(|(mode, t)| json!({"mode": mode, "jusqua_ts": t}));
    Some(json!({
        "q": q, "lu_ts": lu, "temperature_c": n("current_temp_c"), "cible_c": n("target_temp_c"), "mode": mode,
        "puissance_w": nombre(&p, ID, "power_w"), "jour_kwh": nombre(&p, ID, "energie_jour_kwh"), "relais_ferme": vrai(&p, ID, "relais"),
        "raison": raison, "repli": !w["rule"]["fallback"].is_null(),
        "soc_min_pct": n("soc_min_pct"), "irradiance_min_wm2": n("irradiance_min_wm2"), "plafond_c": n("temp_max_c"),
        "garantie": garantie, "manuel": manuel,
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
    fn raisons_en_phrases() {
        let f = |r: &str| phrase(r, Some(95.0), Some(200.0), None);
        assert_eq!([f("SOC bas"), f("irradiance faible"), f("hors créneau du plan"), f("nouvelle raison"), f("Déjà dit.")],
            ["Attend que la batterie atteigne 95 %.", "Attend plus de soleil (200 W/m² au moins).", "Le plan a choisi un autre moment.", "Nouvelle raison.", "Déjà dit."]);
        assert_eq!([phrase("SOC bas", None, None, None), phrase("irradiance faible", None, None, None)], ["Attend que la batterie se remplisse.", "Attend plus de soleil."]);
        let t = 1_798_376_400; // 27/12, 14 h
        let c = moment((t + 81_000, t + 86_400), t * 1000);
        assert_eq!((c.as_str(), moment((t + 3600, t + 7200), t * 1000).as_str()), ("demain 12:30 – 14:00", "15:00 – 16:00"));
        assert_eq!(phrase("hors créneau du plan", None, None, Some(c)), "Le plan a choisi un autre moment : demain 12:30 – 14:00.");
        for r in ["cuve à température cible", "batterie en décharge", "batterie pleine", "conditions OK", "créneau du plan", "réseau connecté", "chauffe garantie", "mode manuel", "données manquantes : mode conservé"] {
            assert!(!f(r).to_lowercase().contains(r) && f(r).ends_with('.'), "{r} : {}", f(r));
        }
    }

    #[test]
    fn chauffe_garantie_en_phrase() {
        let t = 1_798_887_600_000; // 2 janvier 2027, 12 h (Paris)
        let g = |x: Value| garantie(&x, t);
        assert_eq!(g(Value::Null), None, "energy-manager plus ancien");
        assert_eq!(g(json!({"etat": "desactivee"})).unwrap(), "Désactivée");
        assert_eq!(g(json!({"etat": "attend", "attente": "batterie sous 55 %"})).unwrap(), "Aujourd’hui, attend : batterie sous 55 %");
        let en_cours = json!({"etat": "en_cours", "consigne_c": 45.0, "budget_wh": 3328.0, "en_cours": {"batterie_wh": 1240.0}});
        assert_eq!(g(en_cours).unwrap(), "En cours, jusqu’à 45 °C : 1,2 kWh de batterie sur 3,3 au plus");
        for (jour, attendu) in [("2027-01-02", "Aujourd’hui"), ("2027-01-03", "Demain"), ("2027-01-04", "Lundi"), ("2027-01-08", "Vendredi")] {
            assert_eq!(g(json!({"etat": "prevue", "prochaine": jour, "debut_h": 12})).unwrap(), format!("{attendu} dès 12 h, sauf chauffe solaire avant"));
        }
    }

    #[test]
    fn eau_du_jeu_calme() {
        let (mut a, t) = jeu("calme");
        let d = construire(&a, t).unwrap();
        assert_eq!((&d["q"], &d["temperature_c"], &d["mode"], &d["raison"], &d["repli"]), (&json!("mesuree"), &json!(37.0), &json!("VACATION"), &json!("Attend que la batterie atteigne 95\u{a0}%."), &json!(false)));
        assert_eq!((&d["cible_c"], &d["soc_min_pct"], &d["irradiance_min_wm2"], &d["relais_ferme"]), (&json!(45.0), &json!(95.0), &json!(200.0), &json!(true)));
        assert!(d["manuel"].is_null());
        let c = &d["prochain"];
        assert!(c["fin_ts"].as_i64().unwrap() > t && c["debut_ts"].as_i64() < c["fin_ts"].as_i64(), "{c}");

        // LG relu il y a 26 min ; plan de plus de deux heures : plus de créneau annoncé.
        assert_eq!(construire(&a, t + 26 * 60_000).unwrap()["q"], "perimee");
        assert!(construire(&a, t + 3 * 3_600_000).unwrap()["prochain"].is_null());
        // energy-manager décide seul, mode inconnu.
        let mut json = a.docs["regles"].json.clone();
        json["water_heater"]["rule"]["fallback"] = json!("décision de home-rules absente");
        json["water_heater"]["mode"] = json!("AUTRE");
        json["water_heater"]["rule"]["manuel"] = json!({"mode": "TURBO", "depuis": "2027-01-02T13:30:00Z", "jusqua": "2027-01-02T15:30:00Z", "par": "Logic-Mesh"});
        a.docs.insert("regles", Arc::new(Doc { json, ts: t }));
        let d = construire(&a, t).unwrap();
        assert_eq!((&d["repli"], &d["mode"]), (&json!(true), &Value::Null));
        assert_eq!(d["manuel"], json!({"mode": "TURBO", "jusqua_ts": 1_798_903_800_000_i64}));
        a.docs.insert("regles", Arc::new(Doc { json: json!({"deye": {}}), ts: t }));
        assert_eq!(construire(&a, t).unwrap()["q"], "absente");
    }
}
