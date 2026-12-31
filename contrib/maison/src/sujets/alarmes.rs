//! Sujet `alarmes` : cycle de vie tenu par le moteur d'alarmes de daly-bms-server. Ici s'ajoutent seulement les mots :
//! appareil concerné, mesure avec son unité (docs/dashboards/02-donnees.md § 8).

use serde_json::{json, Value};

use super::registre::{self, Registre};
use super::{texte, Amonts};
use crate::config::Config;
use crate::synthese::{entier, virgule};

pub const GRAVITES: [&str; 4] = ["critique", "haute", "moyenne", "basse"];

pub fn gravite(severite: &str) -> &'static str {
    match severite {
        "critical" => "critique",
        "warning" => "haute",
        _ => "moyenne",
    }
}
pub fn rang(gravite: &str) -> usize {
    GRAVITES.iter().position(|x| *x == gravite).unwrap_or(GRAVITES.len())
}

/// Unité d'une expression, d'après le nom de sa première mesure ; un rapport n'en a pas.
fn unite_mesure(expr: &str) -> Option<&'static str> {
    const FINS: [(&str, &str); 10] = [("_seconds", "s"), ("_mv", "mV"), ("bms_soc", "%"), ("_percent", "%"), ("_current_a", "A"), ("_voltage", "V"), ("_temp_max", "°C"), ("_temp_c", "°C"), ("_w", "W"), ("_kwh", "kWh")];
    if expr.contains('/') {
        return None;
    }
    expr.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').find_map(|m| FINS.iter().find(|(fin, _)| m.ends_with(fin)).map(|x| x.1))
}

/// « 84 mV », « 31 min » ; `None` si la règle ne dit pas ce qu'elle mesure.
pub fn mesure(a: &Amonts, x: &Value) -> Option<String> {
    let (v, regle) = (x["valeur"].as_f64()?, texte(x, "regle"));
    let native = a.liste("regles_alertes", "/native").iter().find(|r| r["id"] == regle).and_then(|r| r["condition"]["unit"].as_str());
    let unite = native.or_else(|| unite_mesure(texte(a.liste("regles_alertes", "/promql").iter().find(|r| r["id"] == regle)?, "expr")))?;
    Some(match unite {
        "s" if v < 7200.0 => format!("{} min", entier(v / 60.0)),
        "s" => format!("{} h", entier(v / 3600.0)),
        "V" => format!("{v:.2} V").replace('.', ","),
        "°C" => format!("{} °C", if v.fract().abs() < 0.05 { entier(v).to_string() } else { virgule(v) }),
        u => format!("{} {u}", entier(v)),
    })
}

/// Appareil dont parle une alarme, d'après ses étiquettes (« bms_id=0x01 », « source=tasmota_9 ») ou sa règle.
pub fn objet<'a>(x: &Value, r: &'a Registre) -> Option<&'a registre::Objet> {
    let numero = |t: &str| t.strip_prefix("0x").map_or_else(|| t.parse().ok(), |h| i64::from_str_radix(h, 16).ok());
    let source = |s: &str| Some(match s {
        "ats" => "ats:chint".to_string(),
        "irradiance" => "capteur:irradiance".into(),
        // Le départ 6 est celui du chauffe-eau.
        "lg_thinq" | "tasmota_6" => "lg:chauffe-eau".into(),
        "shelly" => "shelly:1".into(),
        "venus_smartshunt" => "victron:smartshunt".into(),
        "venus_mppt" => "victron:mppt".into(),
        "venus_inverter_rs" => "victron:inverter-rs".into(),
        s => { let (famille, n) = s.split_once('_')?; format!("{famille}:{}", numero(n)?) }
    });
    let id = texte(x, "etiquettes").split([' ', ',']).filter_map(|m| m.split_once('=')).find_map(|(k, v)| match (k, v.trim_matches('"')) {
        ("bms_id", v) => Some(format!("bms:{}", numero(v)?)),
        ("source", v) => source(v),
        _ => None,
    }).or_else(|| texte(x, "regle").starts_with("chauffe_eau").then(|| "lg:chauffe-eau".into()))?;
    r.objets.iter().find(|o| o.id == id)
}

/// Ce que les étiquettes désignent : « Batterie 360 Ah » ; telles quelles si l'appareil n'est pas reconnu.
pub fn sujet(x: &Value, r: &Registre) -> String {
    match objet(x, r) {
        _ if texte(x, "etiquettes").is_empty() => String::new(),
        Some(o) if o.genre == "batterie" && o.id.starts_with("bms:") => format!("Batterie {}", o.court),
        Some(o) => o.court.clone(),
        None => texte(x, "etiquettes").into(),
    }
}

pub fn construire(a: &Amonts, c: &Config) -> Option<Value> {
    let r = &a.json("alertes")?["resume"];
    let n = |cle: &str| r[cle].as_i64().unwrap_or(0);
    let registre = registre::construire(a, c);
    let un = |x: &Value| {
        json!({
            "regle": x["regle"], "instance": x["instance"], "description": x["description"], "gravite": gravite(texte(x, "severite")),
            "origine": if x["origine"] == "bms" { "BMS" } else { "Mesures" }, "active": x["active"], "acquittee": x["acquittee"], "depuis": x["depuis_ms"],
            "mesure": mesure(a, x), "valeur": x["valeur"].as_f64().map(super::centieme), "fois": x["non_acquittes"], "sujet": registre.as_ref().map_or_else(|| texte(x, "etiquettes").to_string(), |r| sujet(x, r)),
            "objet": registre.as_ref().and_then(|r| objet(x, r)).map(|o| o.id.clone()), "sommeil": x["sommeil"], "masquee_par": x["masquee_par"],
        })
    };
    let mut liste: Vec<Value> = a.liste("alertes", "/alarmes").iter().map(un).collect();
    liste.sort_by_key(|x| (rang(texte(x, "gravite")), std::cmp::Reverse(x["depuis"].as_i64())));
    Some(json!({
        "resume": {"a_traiter": n("a_traiter"), "critiques_a_traiter": n("critiques_a_traiter"), "active_acquittee": n("active_acquittee"), "en_sommeil": n("en_sommeil"), "masquees": n("masquees"), "revenues": n("revenue_non_acquittee"), "silences": n("silences_actifs")},
        "liste": liste,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::contrat::jeu;
    use super::*;

    #[test]
    fn unites_des_mesures() {
        let l = [("bms_cell_delta_mv", Some("mV")), ("-venus_shunt_current_a", Some("A")), ("max(bms_soc) - min(bms_soc)", Some("%")), ("source_last_update_age_seconds{source=~\"bms_.*\"}", Some("s")),
            ("max_over_time(wh_current_temp_c[15m])", Some("°C")), ("abs(venus_shunt_soc_percent - on() avg(bms_soc))", Some("%")), ("(solar_total_w / irradiance_wm2) and irradiance_wm2 > 300", None), ("bms_voltage", Some("V")), ("autre", None)];
        for (expr, u) in l {
            assert_eq!(unite_mesure(expr), u, "{expr}");
        }
    }

    #[test]
    fn appareil_et_mesure() {
        let (a, _) = jeu("alarme");
        let r = registre::construire(&a, &crate::config::essai()).unwrap();
        let de = |etiquettes: &str, regle: &str| objet(&json!({"etiquettes": etiquettes, "regle": regle}), &r).map(|o| o.id.as_str());
        assert_eq!([de("bms_id=0x02", ""), de("source=tasmota_9", ""), de("source=et112_0x07", ""), de("source=lg_thinq", ""), de("", "chauffe_eau_froid"), de("source=venus_heatpump", ""), de("", "x")],
            [Some("bms:2"), Some("tasmota:9"), Some("et112:7"), Some("lg:chauffe-eau"), Some("lg:chauffe-eau"), None, None]);
        let d = construire(&a, &crate::config::essai()).unwrap();
        let l: Vec<_> = d["liste"].as_array().unwrap().iter().map(|x| (texte(x, "gravite"), texte(x, "sujet"), texte(x, "mesure"), texte(x, "objet"))).collect();
        assert_eq!(l, [("critique", "", "18 %", ""), ("haute", "Batterie 360 Ah", "84 mV", "bms:1")], "la plus grave d'abord");
    }
}
