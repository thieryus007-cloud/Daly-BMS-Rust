//! Sujet `reseaux` : les deux réseaux de sortie, le commutateur, les compteurs, les départs et les
//! micro-onduleurs (02-donnees.md § 6 et 8). Aucun nom amont ne passe : certains portent un identifiant matériel.

use serde_json::{json, Value};

use super::{centieme, dixieme, texte, vieux, Amonts};
use crate::amont::Source;
use crate::config::Config;

const AGE_MAX_MS: i64 = 120_000;

/// État d'un onduleur en mots.
fn etat(amont: &str) -> &str {
    match amont {
        "Inverting" => "Alimente la maison",
        "Off" => "Arrêté",
        "Fault" => "Défaut",
        "Passthru" => "Passe le réseau",
        "Bulk" => "Charge",
        "Absorption" => "Absorption",
        "Float" => "Maintien",
        "" => "Inconnu",
        autre => autre,
    }
}

/// Première alarme levée de l'Inverter RS.
fn defaut(alarmes: &Value) -> Option<&str> {
    let (nom, _) = alarmes.as_object()?.iter().find(|(_, v)| v.as_f64().is_some_and(|x| x != 0.0))?;
    Some(match nom.as_str() {
        "HighTemperature" => "Température haute",
        "HighVoltage" => "Tension de batterie haute",
        "HighVoltageAcOut" => "Tension de sortie haute",
        "LowSoc" => "Batterie trop basse",
        "LowVoltage" => "Tension de batterie basse",
        "LowVoltageAcOut" => "Tension de sortie basse",
        "Overload" => "Surcharge",
        "Ripple" => "Ondulation de la tension",
        "ShortCircuit" => "Court-circuit",
        autre => autre,
    })
}

fn source(amont: &str) -> Option<String> {
    match amont {
        "" | "None" => None,
        x if x.starts_with("AC-1") => Some("MultiPlus (AC-1)".into()),
        x if x.starts_with("AC-2") => Some("Inverter RS (AC-2)".into()),
        x => Some(x.into()),
    }
}

pub fn construire(a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    // Les deux onduleurs d'abord : sans eux, l'écran n'a rien à dire.
    let (multiplus, rs) = (&a.json("multiplus")?["inverter"], &a.json("rs")?["inverter_rs"]);
    let muette = a.muette(Source::Daly);
    let qualite = |ts: &Value| if ts.is_null() { "absente" } else if muette || vieux(ts, maintenant, AGE_MAX_MS).1 { "perimee" } else { "mesuree" };
    let nombre = |x: &Value, f: fn(f64) -> f64| x.as_f64().map(f);
    let onduleur = |nom: &str, d: &Value, defaut: Option<&str>| json!({
        "nom": nom, "puissance_w": nombre(&d["ac_output_power_w"], f64::round), "tension_v": nombre(&d["ac_output_voltage_v"], dixieme), "courant_a": nombre(&d["ac_output_current_a"], dixieme),
        "frequence_hz": nombre(&d["ac_out_frequency_hz"], dixieme), "etat": etat(texte(d, "state")), "defaut": defaut, "q": qualite(&d["timestamp"]),
    });
    let rien = Value::Null;
    let ats = a.json("ats").map_or(&rien, |x| &x["data"]);
    // cos φ : watts sur voltampères. La valeur brute des ET112 est fausse (5,4 sur celui de la maison).
    let facteur = |s: &Value| s["power_w"].as_f64().zip(s["apparent_power_va"].as_f64()).filter(|(_, va)| *va > 0.0).map(|(w, va)| centieme((w / va).abs().min(1.0)));
    let kwh = |wh: &Value| wh.as_f64().map(|x| dixieme(x.abs() / 1000.0));
    let nom = |id: String, defaut: &str| c.maison.courts.get(&id).cloned().unwrap_or_else(|| defaut.into());
    let compteurs: Vec<_> = a.liste("compteurs", "/et112").iter().filter_map(|x| {
        let (n, s) = (x["mqtt_index"].as_i64()?, &x["snapshot"]);
        Some(json!({
            "id": format!("et112:{n}"), "nom": nom(format!("et112:{n}"), &format!("Compteur {n}")), "puissance_w": nombre(&s["power_w"], f64::round), "tension_v": nombre(&s["voltage_v"], dixieme),
            "courant_a": nombre(&s["current_a"], centieme), "importee_kwh": kwh(&s["energy_import_wh"]), "exportee_kwh": kwh(&s["energy_export_wh"]),
            "frequence_hz": nombre(&s["frequency_hz"], dixieme), "apparente_va": nombre(&s["apparent_power_va"], f64::round), "facteur": facteur(s), "q": qualite(&s["timestamp"]),
        }))
    }).collect();
    let mut departs: Vec<(i64, Value)> = a.liste("departs", "/tasmota").iter().filter_map(|x| {
        let (n, s) = (x["id"].as_i64()?, &x["snapshot"]);
        // Ces deux-là se nomment ici par leur usage ; leur nom court est celui du disjoncteur.
        let affiche = if n == i64::from(c.maison.energie.clim) { "Climatisation".into() } else if n == i64::from(c.maison.energie.eau) { "Eau chaude".into() } else { nom(format!("tasmota:{n}"), &format!("Départ {n}")) };
        Some((n, json!({
            "id": format!("tasmota:{n}"), "nom": affiche, "reseau": if texte(x, "network") == "AC-1" { 1 } else { 2 },
            "puissance_w": nombre(&s["power_w"], f64::round), "jour_kwh": nombre(&s["energy_today_kwh"], centieme), "ferme": s["power_on"], "q": qualite(&s["timestamp"]),
            "tension_v": nombre(&s["voltage_v"], dixieme), "courant_a": nombre(&s["current_a"], centieme), "apparente_va": nombre(&s["apparent_power_va"], f64::round), "facteur": facteur(s),
            "hier_kwh": nombre(&s["energy_yesterday_kwh"], centieme), "total_kwh": nombre(&s["energy_total_kwh"], dixieme),
        })))
    }).collect();
    departs.sort_by_key(|x| x.0);
    // Ce que l'onduleur donne et qu'aucun départ ne voit. Les micro-onduleurs produisent sur AC-2 : leur départ s'ajoute.
    for (reseau, d) in [(1, multiplus), (2, rs)] {
        let mesures = departs.iter().filter(|(_, x)| x["reseau"] == reseau).filter_map(|(n, x)| Some(x["puissance_w"].as_f64()? * if *n == i64::from(c.maison.energie.deye) { -1.0 } else { 1.0 }));
        let reste = d["ac_output_power_w"].as_f64().map(|w| (w - mesures.sum::<f64>()).max(0.0).round());
        departs.push((i64::MAX, json!({"id": format!("reste:{reseau}"), "nom": "Non mesuré", "reseau": reseau, "puissance_w": reste, "jour_kwh": null, "ferme": null,
            "tension_v": null, "courant_a": null, "apparente_va": null, "facteur": null, "hier_kwh": null, "total_kwh": null, "q": if reste.is_some() { "estimee" } else { "absente" }})));
    }
    let deye = a.json("regles").map_or(&rien, |x| &x["deye"]);
    let coupee = match (deye["on"].as_bool(), deye["mppt_full"].as_bool()) {
        (Some(false), Some(true)) => Some("batterie pleine"),
        (Some(false), _) => Some("fréquence"),
        _ => None,
    };
    let canal = |nom: &str, cle: &str| {
        let x = &a.liste("shelly", "/shelly").first().unwrap_or(&rien)["snapshot"][cle];
        json!({"nom": nom, "puissance_w": nombre(&x["power_w"], |w| w.abs().round()), "ferme": x["output"].as_bool(), "tension_v": nombre(&x["voltage_v"], dixieme), "courant_a": nombre(&x["current_a"], centieme), "total_kwh": kwh(&x["energy_wh"])})
    };
    Some(json!({
        "ac1": onduleur("MultiPlus", multiplus, None), "ac2": onduleur("Inverter RS", rs, defaut(&rs["alarms"])),
        "ats": {
            "source": source(texte(ats, "active_source")), "defaut": Some(texte(ats, "fault")).filter(|x| !matches!(*x, "" | "None")), "fermes": [ats["sw1_closed"].as_bool(), ats["sw2_closed"].as_bool()],
            "tensions_v": [nombre(&ats["v1a"], f64::round), nombre(&ats["v2a"], f64::round)], "bascules": [ats["cnt1"].as_i64(), ats["cnt2"].as_i64()], "q": qualite(&ats["timestamp"]),
        },
        "compteurs": compteurs, "departs": departs.into_iter().map(|x| x.1).collect::<Vec<_>>(),
        "micro": {
            "en_service": deye["on"].as_bool(), "coupee_par": coupee, "frequence_hz": nombre(&deye["freq_hz"], dixieme), "seuil_hz": nombre(&deye["reglages"]["en_service"]["freq_high_hz"], dixieme),
            "canaux": [canal("DEYE-1", "channel_1"), canal("DEYE-2", "channel_0")],
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::super::contrat::jeu;
    use super::*;
    use std::sync::Arc;

    #[test]
    fn reseaux_du_jeu_calme() {
        let ((mut a, t), c) = (jeu("calme"), crate::config::essai());
        let d = construire(&a, &c, t).unwrap();
        assert_eq!((&d["ac1"]["etat"], &d["ac2"]["defaut"], &d["ats"]["source"], &d["ats"]["defaut"]), (&json!("Alimente la maison"), &Value::Null, &json!("MultiPlus (AC-1)"), &Value::Null));
        let noms: Vec<_> = d["departs"].as_array().unwrap().iter().map(|x| (x["nom"].as_str().unwrap(), x["reseau"].as_u64().unwrap())).collect();
        assert_eq!(noms, [("Climatisation", 1), ("Départ 2", 2), ("Général", 1), ("AC-4", 1), ("Départ 5", 2), ("Eau chaude", 1), ("Départ DEYE", 2), ("Départ 8", 2), ("Départ 9", 2), ("Départ 10", 2), ("Non mesuré", 1), ("Non mesuré", 2)]);
        // 14 h, le soleil donne : ce que voit l'onduleur, plus les micro-onduleurs, moins les autres départs.
        let w = |id: &str| d["departs"].as_array().unwrap().iter().find(|x| x["id"] == id).unwrap()["puissance_w"].as_f64().unwrap();
        let autres: f64 = [2, 5, 8, 9, 10].iter().map(|n| w(&format!("tasmota:{n}"))).sum();
        assert_eq!(w("reste:2"), (d["ac2"]["puissance_w"].as_f64().unwrap() + w("tasmota:7") - autres).max(0.0));
        // Les deux onduleurs se partagent la maison : un départ non mesuré reste petit devant elle.
        assert!((d["ac1"]["puissance_w"].as_f64().unwrap() + d["ac2"]["puissance_w"].as_f64().unwrap() - 671.5).abs() < 30.0 && w("reste:2") < 30.0);
        assert_eq!((d["compteurs"].as_array().unwrap().len(), &d["micro"]["en_service"], &d["micro"]["coupee_par"], &d["micro"]["seuil_hz"]), (3, &json!(true), &Value::Null, &json!(51.0)));
        // Mesures de la feuille d'un départ et d'un compteur ; le cos φ est toujours entre 0 et 1.
        for (l, cles) in [("departs", ["tension_v", "courant_a", "apparente_va", "hier_kwh", "total_kwh"]), ("compteurs", ["tension_v", "frequence_hz", "apparente_va", "importee_kwh", "exportee_kwh"])] {
            for x in d[l].as_array().unwrap().iter().filter(|x| !texte(x, "id").starts_with("reste:")) {
                assert!(cles.iter().all(|k| x[*k].is_number()), "{x}");
                assert!(x["facteur"].is_null() || (0.0..=1.0).contains(&x["facteur"].as_f64().unwrap()), "{x}");
            }
        }
        assert!(d["micro"]["canaux"].as_array().unwrap().iter().all(|x| x["total_kwh"].is_number()));
        let mut modifier = |cle: &'static str, chemin: &str, v: Value| {
            let mut j = a.json(cle).unwrap().clone();
            *j.pointer_mut(chemin).unwrap() = v;
            a.docs.insert(cle, Arc::new(super::super::Doc { json: j, ts: t }));
        };
        modifier("rs", "/inverter_rs/alarms/Overload", 2.into());
        modifier("regles", "/deye/on", false.into());
        let d = construire(&a, &c, t + 130_000).unwrap();
        assert_eq!((&d["ac2"]["defaut"], &d["micro"]["coupee_par"], &d["ac1"]["q"]), (&json!("Surcharge"), &json!("fréquence"), &json!("perimee")));
        a.docs.remove("rs");
        assert!(construire(&a, &c, t).is_none());
    }
}
