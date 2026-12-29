//! Sujet `meteo` : la réponse d'OpenWeatherMap mise en forme. `complet` : heure par heure, 8 jours et alertes ;
//! `actuel` et `suite` : formule gratuite, toutes les 3 h sur 5 jours.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::{dixieme, Amonts};
use crate::horloge::{jour, local};

const VIEUX_MS: i64 = 45 * 60_000;
const HEURE_MS: i64 = 3_600_000;
const ALERTES: usize = 5;

/// Codes d'OpenWeatherMap → un ciel, du plus clair au plus gênant.
const CIELS: [&str; 8] = ["clair", "eclaircies", "couvert", "brume", "bruine", "pluie", "neige", "orage"];
fn ciel(code: i64) -> &'static str {
    CIELS[match code {
        800 => 0,
        801 | 802 => 1,
        700..=799 => 3,
        300..=399 => 4,
        500..=599 => 5,
        600..=699 => 6,
        200..=299 => 7,
        _ => 2,
    }]
}
fn mouille(c: &str) -> bool {
    CIELS.iter().position(|x| *x == c).is_some_and(|i| i >= 4)
}

fn ms(v: &Value) -> Option<i64> {
    v.as_i64().map(|s| s * 1000)
}
fn rond(v: &Value) -> Option<f64> {
    v.as_f64().map(f64::round)
}
fn dix(v: &Value) -> Option<f64> {
    v.as_f64().map(dixieme)
}
fn kmh(v: &Value) -> Option<f64> {
    v.as_f64().map(|x| (x * 3.6).round())
}
fn pourcent(v: &Value) -> Option<f64> {
    v.as_f64().map(|x| (x * 100.0).round())
}
/// Pluie et neige réunies, en mm d'eau ; `cle` : « 1h » ou « 3h », absente quand il ne tombe rien.
fn eau(v: &Value, cle: &str) -> f64 {
    dixieme(["rain", "snow"].iter().filter_map(|k| v[k][cle].as_f64()).sum())
}
fn temps(v: &Value) -> (&'static str, String, bool) {
    let t = &v["weather"][0];
    let d = t["description"].as_str().unwrap_or("");
    let mut l = d.chars();
    (ciel(t["id"].as_i64().unwrap_or(0)), l.next().map_or_else(String::new, |c| c.to_uppercase().chain(l).collect()), t["icon"].as_str().is_some_and(|i| i.ends_with('n')))
}

fn heure(v: &Value, temperature: &Value, vent: &Value, cle: &str) -> Option<Value> {
    let (c, _, nuit) = temps(v);
    Some(json!({"ts": ms(&v["dt"])?, "temperature_c": dix(temperature), "pluie_pct": pourcent(&v["pop"]), "pluie_mm": eau(v, cle), "vent_kmh": kmh(vent), "ciel": c, "nuit": nuit}))
}

fn depuis_complet(d: &Value) -> Value {
    let (n, (c, texte, nuit)) = (&d["current"], temps(&d["current"]));
    let liste = |cle: &str| d[cle].as_array().map_or(&[][..], Vec::as_slice);
    let jours: Vec<_> = liste("daily").iter().filter_map(|j| {
        let (c, texte, _) = temps(j);
        Some(json!({
            "jour": jour(ms(&j["dt"])?).to_string(), "min_c": dix(&j["temp"]["min"]), "max_c": dix(&j["temp"]["max"]), "pluie_pct": pourcent(&j["pop"]),
            "pluie_mm": dixieme(j["rain"].as_f64().unwrap_or(0.0) + j["snow"].as_f64().unwrap_or(0.0)), "vent_kmh": kmh(&j["wind_speed"]), "ciel": c, "texte": texte,
        }))
    }).collect();
    let alertes: Vec<_> = liste("alerts").iter().take(ALERTES).filter_map(|x| {
        let t = |k: &str, n: usize| x[k].as_str().unwrap_or("").trim().chars().take(n).collect::<String>();
        Some(json!({"titre": t("event", 120), "emetteur": t("sender_name", 120), "debut_ts": ms(&x["start"])?, "fin_ts": ms(&x["end"])?, "texte": t("description", 900)}))
    }).collect();
    json!({
        "maintenant": {
            "temperature_c": dix(&n["temp"]), "ressenti_c": dix(&n["feels_like"]), "humidite_pct": rond(&n["humidity"]), "rosee_c": dix(&n["dew_point"]), "pression_hpa": rond(&n["pressure"]),
            "vent_kmh": kmh(&n["wind_speed"]), "rafale_kmh": kmh(&n["wind_gust"]), "vent_deg": rond(&n["wind_deg"]), "nuages_pct": rond(&n["clouds"]), "uv": dix(&n["uvi"]),
            "visibilite_m": rond(&n["visibility"]), "pluie_mm_h": eau(n, "1h"), "ciel": c, "texte": texte, "nuit": nuit, "lever_ts": ms(&n["sunrise"]), "coucher_ts": ms(&n["sunset"]),
        },
        "pas_h": 1, "heures": liste("hourly").iter().filter_map(|h| heure(h, &h["temp"], &h["wind_speed"], "1h")).collect::<Vec<_>>(), "jours": jours, "alertes": alertes,
    })
}

fn depuis_gratuit(n: &Value, suite: &Value) -> Value {
    let (c, texte, nuit) = temps(n);
    let liste = suite["list"].as_array().map_or(&[][..], Vec::as_slice);
    let mut par_jour: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for h in liste {
        if let Some(t) = ms(&h["dt"]) {
            par_jour.entry(jour(t).to_string()).or_default().push(h);
        }
    }
    // Le dernier jour, coupé en route, donnerait un maximum faux ; aujourd'hui dit ce qui reste.
    let jours: Vec<_> = par_jour.iter().enumerate().filter(|(i, (_, l))| *i == 0 || l.len() >= 7).map(|(_, (j, l))| {
        let max = |f: &dyn Fn(&Value) -> Option<f64>| l.iter().filter_map(|h| f(h)).reduce(f64::max);
        let midi = l.iter().min_by_key(|h| (local(ms(&h["dt"]).unwrap_or(0)).format("%H").to_string().parse::<i64>().unwrap_or(0) - 13).abs());
        let (c, texte, _) = temps(midi.copied().unwrap_or(&Value::Null));
        json!({
            "jour": j, "min_c": l.iter().filter_map(|h| h["main"]["temp_min"].as_f64()).reduce(f64::min).map(dixieme), "max_c": max(&|h| h["main"]["temp_max"].as_f64()).map(dixieme),
            "pluie_pct": max(&|h| pourcent(&h["pop"])), "pluie_mm": dixieme(l.iter().map(|h| eau(h, "3h")).sum()), "vent_kmh": max(&|h| kmh(&h["wind"]["speed"])), "ciel": c, "texte": texte,
        })
    }).collect();
    json!({
        "maintenant": {
            "temperature_c": dix(&n["main"]["temp"]), "ressenti_c": dix(&n["main"]["feels_like"]), "humidite_pct": rond(&n["main"]["humidity"]), "rosee_c": null, "pression_hpa": rond(&n["main"]["pressure"]),
            "vent_kmh": kmh(&n["wind"]["speed"]), "rafale_kmh": kmh(&n["wind"]["gust"]), "vent_deg": rond(&n["wind"]["deg"]), "nuages_pct": rond(&n["clouds"]["all"]), "uv": null,
            "visibilite_m": rond(&n["visibility"]), "pluie_mm_h": eau(n, "1h"), "ciel": c, "texte": texte, "nuit": nuit, "lever_ts": ms(&n["sys"]["sunrise"]), "coucher_ts": ms(&n["sys"]["sunset"]),
        },
        "pas_h": 3, "heures": liste.iter().filter_map(|h| heure(h, &h["main"]["temp"], &h["wind"]["speed"], "3h")).collect::<Vec<_>>(), "jours": jours, "alertes": [],
    })
}

/// « vers 17 h », « demain vers 9 h ».
fn vers(ts: i64, maintenant: i64) -> String {
    format!("{}vers {} h", if jour(ts) == jour(maintenant) { "" } else { "demain " }, local(ts).format("%-H"))
}

/// Ce qui change la journée : la pluie, le gel, le vent fort, dans les 24 h.
fn phrase(n: &Value, heures: &[Value], maintenant: i64) -> String {
    let c = |h: &Value| h["ciel"].as_str().unwrap_or("").to_string();
    let tombe = |h: &&Value| mouille(&c(h)) && h["pluie_pct"].as_f64().is_some_and(|p| p >= 40.0);
    let t = |h: &Value| h["ts"].as_i64().unwrap_or(0);
    let l: Vec<&Value> = heures.iter().filter(|h| t(h) < maintenant + 24 * HEURE_MS).collect();
    let quoi = |x: &str| match x { "neige" => "Neige", "orage" => "Orage", _ => "Pluie" };
    let mut p = if mouille(&c(n)) {
        l.iter().copied().find(|h| t(h) > maintenant && !tombe(h)).map_or_else(|| format!("{} pour les prochaines 24 h.", quoi(&c(n))), |h| format!("{} jusque {}.", quoi(&c(n)), vers(t(h), maintenant)).replace("jusque demain", "jusqu’à demain"))
    } else {
        l.iter().copied().find(tombe).map_or_else(|| "Pas de pluie prévue dans les 24 h.".into(), |h| format!("{} probable {}.", quoi(&c(h)), if t(h) <= maintenant { "dans l’heure".into() } else { vers(t(h), maintenant) }))
    };
    let extreme = |cle: &str, signe: f64| l.iter().copied().filter(|h| h[cle].is_number()).max_by(|a, b| (signe * a[cle].as_f64().unwrap()).total_cmp(&(signe * b[cle].as_f64().unwrap())));
    // L'heure où il commence à geler, et le plus froid attendu.
    if let Some(h) = l.iter().copied().find(|h| h["temperature_c"].as_f64().is_some_and(|c| c <= 0.0)) {
        let froid = extreme("temperature_c", -1.0).and_then(|h| h["temperature_c"].as_f64()).unwrap_or(0.0).round().abs();
        p += &format!(" Gel attendu {}{}.", vers(t(h), maintenant), if froid > 0.0 { format!(", jusqu’à −{froid} °C") } else { String::new() });
    }
    if let Some(h) = extreme("vent_kmh", 1.0).filter(|h| h["vent_kmh"].as_f64().unwrap() >= 50.0) {
        p += &format!(" Vent fort {}, {} km/h.", vers(t(h), maintenant), h["vent_kmh"]).replace(".0 km/h", " km/h");
    }
    p
}

pub fn construire(a: &Amonts, maintenant: i64) -> Option<Value> {
    let d = a.json("meteo").unwrap_or(&Value::Null);
    let mut m = match (&d["complet"], &d["actuel"]) {
        (Value::Null, Value::Null) => json!({"maintenant": null, "pas_h": 1, "heures": [], "jours": [], "alertes": []}),
        (Value::Null, n) => depuis_gratuit(n, &d["suite"]),
        (c, _) => depuis_complet(c),
    };
    let pas = m["pas_h"].as_i64().unwrap_or(1) * HEURE_MS;
    // Ce qui est passé depuis la dernière réponse ne se montre plus.
    if let Some(l) = m["heures"].as_array_mut() {
        l.retain(|h| h["ts"].as_i64().is_some_and(|t| t + pas > maintenant));
    }
    let ici = jour(maintenant).to_string();
    if let Some(l) = m["jours"].as_array_mut() {
        l.retain(|j| j["jour"].as_str().is_some_and(|j| j >= ici.as_str()));
    }
    if let Some(l) = m["alertes"].as_array_mut() {
        l.retain(|x| x["fin_ts"].as_i64().is_some_and(|t| t > maintenant));
    }
    let recu = d["recu_ts"].as_i64();
    m["ts"] = recu.into();
    m["etat"] = d["etat"].as_str().unwrap_or("attente").into();
    // Un modèle, jamais une mesure faite ici.
    m["q"] = match recu { None => "absente", Some(t) if maintenant - t > VIEUX_MS => "perimee", _ => "estimee" }.into();
    m["phrase"] = if recu.is_some() { phrase(&m["maintenant"], m["heures"].as_array().map_or(&[], Vec::as_slice), maintenant).into() } else { Value::Null };
    Some(m)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::Doc;
    use super::*;

    const T: i64 = 1_798_550_000; // 29/12/2026, 14 h 13 à Paris

    fn avec(json: Value) -> Amonts {
        let mut a = Amonts::default();
        a.docs.insert("meteo", Arc::new(Doc { json, ts: 1 }));
        a
    }
    fn w(id: i64, icone: &str) -> Value {
        json!([{"id": id, "description": "ciel dégagé", "icon": icone}])
    }

    #[test]
    fn sans_donnees_rien_n_est_invente() {
        let d = construire(&Amonts::default(), T * 1000).unwrap();
        assert_eq!((&d["etat"], &d["q"], &d["maintenant"], &d["phrase"]), (&json!("attente"), &json!("absente"), &Value::Null, &Value::Null));
        assert_eq!(construire(&avec(json!({"etat": "sans_cle"})), T * 1000).unwrap()["etat"], "sans_cle");
    }

    #[test]
    fn formule_complete() {
        let h = |i: i64, temp: f64, id: i64, pop: f64| json!({"dt": T - 780 + 3600 * i, "temp": temp, "pop": pop, "wind_speed": if i == 4 { 15.0 } else { 3.0 }, "rain": {"1h": 0.42}, "weather": w(id, "10n")});
        let brut = json!({"etat": "ok", "recu_ts": T * 1000, "complet": {
            "current": {"dt": T, "temp": 9.46, "feels_like": 7.9, "humidity": 71, "dew_point": 4.4, "pressure": 1019, "wind_speed": 5.0, "wind_gust": 10.0, "wind_deg": 310, "clouds": 40, "uvi": 1.26, "visibility": 10000, "sunrise": T - 20000, "sunset": T + 9000, "weather": w(801, "02d")},
            "hourly": [h(-2, 9.0, 800, 0.0), h(0, 9.0, 800, 0.0), h(3, 6.0, 500, 0.6), h(4, 2.0, 500, 0.3), h(16, -1.5, 800, 0.0)],
            "daily": [{"dt": T - 86400, "temp": {"min": 1.0, "max": 8.0}, "weather": w(800, "01d")}, {"dt": T, "temp": {"min": 2.0, "max": 10.0}, "pop": 0.6, "rain": 1.24, "wind_speed": 5.0, "weather": w(500, "10d")}],
            "alerts": [{"sender_name": "Service", "event": "Vent", "start": T - 10, "end": T + 10, "description": "x"}, {"sender_name": "Service", "event": "Finie", "start": T - 20, "end": T - 10}],
        }});
        let d = construire(&avec(brut.clone()), T * 1000).unwrap();
        let n = &d["maintenant"];
        assert_eq!((&n["temperature_c"], &n["vent_kmh"], &n["rafale_kmh"], &n["ciel"], &n["texte"]), (&json!(9.5), &json!(18.0), &json!(36.0), &json!("eclaircies"), &json!("Ciel dégagé")));
        assert_eq!((d["heures"].as_array().unwrap().len(), &d["heures"][1]["pluie_mm"], &d["heures"][1]["pluie_pct"], &d["heures"][1]["nuit"]), (4, &json!(0.4), &json!(60.0), &json!(true)));
        assert_eq!((d["jours"].as_array().unwrap().len(), &d["jours"][0]["pluie_mm"], d["alertes"].as_array().unwrap().len()), (1, &json!(1.2), 1));
        let p = d["phrase"].as_str().unwrap();
        assert!(p.starts_with("Pluie probable vers ") && p.contains("Gel attendu demain vers ") && p.ends_with(" 54 km/h."), "{p}");
        assert_eq!(construire(&avec(brut), (T + 3600) * 1000).unwrap()["q"], "perimee");
    }

    #[test]
    fn formule_gratuite() {
        let minuit = crate::horloge::minuit(jour(T * 1000));
        let l: Vec<_> = (5..21).map(|i| json!({"dt": minuit + 10_800 * i, "main": {"temp": i, "temp_min": i, "temp_max": i + 1}, "pop": 0.1, "wind": {"speed": 2.0}, "weather": w(if i == 12 { 601 } else { 804 }, "13d")})).collect();
        let d = construire(&avec(json!({"etat": "ok", "recu_ts": T * 1000, "actuel": {"main": {"temp": 5.0, "humidity": 80}, "wind": {"speed": 1.0}, "weather": w(600, "13d"), "sys": {"sunrise": T}}, "suite": {"list": l}})), T * 1000).unwrap();
        assert_eq!((&d["pas_h"], &d["maintenant"]["ciel"], &d["maintenant"]["uv"]), (&json!(3), &json!("neige"), &Value::Null));
        let j = d["jours"].as_array().unwrap();
        assert_eq!(j.len(), 2, "le dernier jour, incomplet, ne se montre pas");
        assert_eq!((&j[1]["min_c"], &j[1]["max_c"], &j[1]["ciel"]), (&json!(8.0), &json!(16.0), &json!("neige")), "le temps de 12 h");
        assert!(d["phrase"].as_str().unwrap().starts_with("Neige jusque vers "));
    }
}
