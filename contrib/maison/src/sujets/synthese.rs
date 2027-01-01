//! Sujet `synthese` : tout ce que l'Accueil et les pastilles affichent (docs/dashboards/02-donnees.md § 5).

use serde_json::{json, Value};

use super::a_traiter::{self, Element};
use super::pieces::{self, nombre, Points};
use super::registre::{self, Registre};
use super::{automatismes, centieme, frais, pire, points, solaire, texte, Amonts};
use crate::config::Config;
use crate::horloge;
use crate::synthese::{self as calcul, en_lettres, entier, heure, virgule, Etat, Fenetre, Plan, Reperes};

/// « 13:18 », « hier 18:20 », « lun. 18:20 », « 15/07 ».
fn heure_relative(ts_ms: i64, maintenant: i64) -> String {
    let (d, h) = (horloge::local(ts_ms), heure(ts_ms / 1000));
    match (horloge::jour(maintenant) - d.date_naive()).num_days() {
        ..=0 => h,
        1 => format!("hier {h}"),
        2..=6 => format!("{} {h}", ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."][chrono::Datelike::weekday(&d).num_days_from_monday() as usize]),
        _ => d.format("%d/%m").to_string(),
    }
}

struct Energie {
    json: Value,
    phrase: String,
    abondante: bool,
}

fn energie(a: &Amonts, c: &Config, p: &Points, plan: Option<&Plan>, maintenant: i64) -> Energie {
    let s = maintenant / 1000;
    let mesure = |id: &str| p.get(id).filter(|v| v.q != "absente").and_then(|v| v.v.as_f64());
    let [soleil, maison, batterie, soc] = ["energie:bilan/solaire_w", "energie:bilan/maison_w", "victron:smartshunt/power_w", "victron:smartshunt/soc_pct"].map(mesure);
    let q = pire(["energie:bilan/solaire_w", "energie:bilan/maison_w", "victron:smartshunt/power_w", "victron:smartshunt/soc_pct"].map(|id| p.get(id).map_or("absente", |v| v.q.as_str())));
    let etat = (|| Some(Etat { soc: soc?, solaire: soleil?, maison: maison?, batterie: batterie? }))();
    let reperes = plan.zip(soc).map_or_else(Reperes::default, |(x, soc)| calcul::pleine_et_bas(x, soc, s));
    let niveau = etat.zip(plan).map(|(e, x)| calcul::disponible(e, mesure("victron:mppt/bridees").unwrap_or(0.0), x, s));

    let jour_kwh = mesure("energie:bilan/rendement_jour_kwh");
    let prevu = solaire::prevu(a, jour_kwh, maintenant);
    // Après minuit, les totaux de la veille ne valent plus rien.
    let du_jour = a.jour.as_ref().filter(|j| j.jour == horloge::jour(maintenant).to_string());
    let jour = |cle: &str| du_jour.and_then(|j| j.valeurs.get(cle).copied().flatten()).map(centieme);

    // Une prise absente ou périmée compte pour 0.
    let prises = |noeuds: &[u32]| noeuds.iter().filter_map(|n| nombre(p, &format!("matter:{n}"), "power_w")).reduce(|a, b| a + b);
    let connus = [nombre(p, "lg:chauffe-eau", "power_w"), nombre(p, "toshiba:budget", "power_w"), prises(&c.maison.energie.electro), prises(&c.maison.energie.froid)];
    let autres = maison.map(|m| calcul::autres(m, &connus));
    let usages: Vec<Value> = ["eau", "clim", "electro", "froid", "autres"].iter().zip(connus.into_iter().chain([autres]))
        .map(|(id, w)| json!({"id": id, "w": w.map(entier), "jour_kwh": jour(&format!("{id}_kwh"))})).collect();
    let abondante = niveau.as_ref().is_some_and(|n| n.0 == "abondante");
    Energie {
        phrase: etat.map_or_else(|| "Les mesures d’énergie manquent.".into(), |e| calcul::phrase_energie(e, reperes, s)),
        abondante,
        json: json!({
            "q": q, "soleil_w": soleil.map(entier), "maison_w": maison.map(entier), "batterie_w": batterie.map(entier), "soc_pct": soc,
            "soleil_jour_kwh": jour_kwh, "soleil_prevu_kwh": prevu, "maison_jour_kwh": jour("maison_kwh"), "charge_jour_kwh": jour("charge_kwh"), "decharge_jour_kwh": jour("decharge_kwh"),
            "pleine_ts": reperes.pleine.map(|t| t * 1000), "bas": reperes.bas.map(|(soc, t)| json!({"soc_pct": soc, "ts": t * 1000})),
            "niveau": niveau.as_ref().map(|n| n.0), "niveau_detail": niveau.map_or_else(|| "Prévision indisponible".into(), |n| n.1),
            "flux": etat.map(|e| calcul::flux(e.solaire, e.maison, e.batterie)), "usages": usages,
        }),
    }
}

pub fn dehors(a: &Amonts, p: &Points) -> Value {
    if let Some(t) = a.liste("temperatures", "/temperatures").iter().find(|t| texte(t, "temp_type") == "Outdoor" && t["connected"] == true && t["temp_c"].is_number()) {
        return json!({"temperature_c": t["temp_c"].as_f64().map(|x| (x * 10.0).round() / 10.0), "humidite_pct": t["humidity_percent"].as_f64().map(entier), "q": if a.muette(crate::amont::Source::Daly) { "perimee" } else { "mesuree" }});
    }
    let sonde = ["31", "32", "33"].iter().filter_map(|n| nombre(p, &format!("toshiba:Shorai-{n}"), "outdoor_temp")).reduce(f64::min);
    json!({"temperature_c": sonde, "humidite_pct": null, "q": if sonde.is_some() { "estimee" } else { "absente" }})
}

/// Puissance écrite comme dans l'interface (02-donnees.md § 1).
fn puissance(w: f64) -> String {
    if w.abs() >= 995.0 { format!("{:.2} kW", w / 1000.0).replace('.', ",") } else if w.abs() < 99.5 { format!("{} W", entier(w)) } else { format!("{} W", entier(w / 10.0) * 10) }
}

fn conseil_linge(a: &Amonts, p: &Points, plan: Option<&Plan>, maintenant: i64) -> Option<Value> {
    let (brut, plan, s) = (a.json("plan")?, plan?, maintenant / 1000);
    let (titre, detail, f) = calcul::conseil_lave_linge(&Fenetre::lire(&brut["lave_linge"]), nombre(p, "matter:3", "power_w"), s)?;
    let dedans: Vec<f64> = plan.ts.iter().zip(&plan.pv_w).filter(|(t, _)| **t > f.debut.max(s) && **t <= f.fin).map(|x| *x.1).collect();
    let mut pourquoi = Vec::new();
    if !dedans.is_empty() {
        pourquoi.push(format!("Soleil prévu pendant la fenêtre : {} en moyenne.", puissance(dedans.iter().sum::<f64>() / dedans.len() as f64)));
    }
    if let (Some(soc), Some(fin)) = (nombre(p, "victron:smartshunt", "soc_pct"), plan.ts.iter().zip(&plan.soc_pct).rev().find(|(t, _)| **t <= f.fin)) {
        pourquoi.push(format!("Batterie à {} % maintenant, {} % attendus à {}.", entier(soc), entier(*fin.1), heure(*fin.0)));
    }
    pourquoi.push(format!("Calculé par le plan d’énergie de {}.", heure(brut["emis_ts"].as_i64()?)));
    Some(json!({"genre": "lave_linge", "lieu": null, "titre": titre, "detail": detail, "pourquoi": pourquoi, "fin_ts": f.fin * 1000}))
}

/// Une mesure de plus d'une heure ne dit plus s'il faut ouvrir.
const AERER_AGE_MS: i64 = 3_600_000;

fn conseil_aerer(a: &Amonts, r: &Registre, p: &Points, maintenant: i64) -> Option<Value> {
    let d = dehors(a, p);
    let ext = (d["temperature_c"].as_f64().filter(|_| d["q"] == "mesuree")?, d["humidite_pct"].as_f64()?);
    let recente = |id: &str, cle: &str| pieces::vive(p, id, cle).filter(|v| v.q == "mesuree" && v.ts.is_some_and(|t| maintenant - t < AERER_AGE_MS))?.v.as_f64();
    let (zones, mesures): (Vec<_>, Vec<_>) = r.objets.iter().filter(|o| o.genre == "climat" && !o.hors_piece).filter_map(|o| {
        let z = r.zones.iter().find(|z| Some(&z.id) == o.lieu.as_ref() && !z.exterieur)?;
        Some((z, (calcul::avec_article(&z.court), recente(&o.id, "temperature_c")?, recente(&o.id, "humidity_pct")?)))
    }).unzip();
    let (i, titre, detail) = calcul::conseil_aerer(&mesures, ext, maintenant / 1000)?;
    let ((_, t, rh), lieu) = (&mesures[i], &zones[i].id);
    let air = |t: f64, rh: f64| format!("{} °C et {} %, soit {} g", virgule(t), entier(rh), virgule(calcul::humidite_absolue(t, rh)));
    let mut pourquoi = vec![format!("Dedans : {} d’eau par m³.", air(*t, *rh)), format!("Dehors : {}.", air(ext.0, ext.1))];
    if r.objets.iter().any(|o| o.genre == "clim" && o.lieu.as_ref() == Some(lieu) && pieces::effet(p, &o.id) == Some("chauffe")) {
        pourquoi.push("Le chauffage de la pièce est en marche : ne laissez pas ouvert longtemps.".into());
    }
    Some(json!({"genre": "aerer", "lieu": lieu, "titre": titre, "detail": detail, "pourquoi": pourquoi, "fin_ts": (horloge::minuit(horloge::jour(maintenant)) + 20 * 3600) * 1000}))
}

/// Prochain rendez-vous dans les 24 h : créneaux du plan et déclencheurs à heure fixe.
fn prochain(a: &Amonts, c: &Config, maintenant: i64) -> Option<(i64, String)> {
    let s = maintenant / 1000;
    let mut l: Vec<(i64, String)> = Vec::new();
    if let Some(plan) = a.json("plan").filter(|x| frais(&x["emis_ts"], maintenant)) {
        l.extend(Fenetre::lire(&plan["shorai"]).iter().map(|f| (f.debut, "préchauffage".into())));
        let (ts, w) = (plan["ts"].as_array()?, plan["chauffe_w"].as_array()?);
        let chauffe = |i: usize| w.get(i).and_then(Value::as_f64).is_some_and(|x| x > 0.0);
        l.extend((0..ts.len()).filter(|i| chauffe(*i) && (*i == 0 || !chauffe(i - 1))).filter_map(|i| Some((ts[i].as_i64()? - calcul::QUART, "eau chaude".into()))));
    }
    for x in a.liste("automatismes", "/automatismes").iter().filter(|x| x["etat"] == "actif") {
        // Une surveillance qui se contrôle aussi à heure fixe n'est pas un rendez-vous.
        if x["declencheurs"].as_array().is_some_and(|l| l.iter().any(|d| d["type"] == "etat")) {
            continue;
        }
        l.extend(automatismes::prochain(x, maintenant).map(|t| (t / 1000, minuscule(&automatismes::nom(x, c)))));
    }
    l.into_iter().filter(|x| x.0 > s && x.0 <= s + 86_400).min_by_key(|x| x.0)
}

/// Dans une phrase, un nom perd sa capitale.
fn minuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or_else(String::new, |p| p.to_lowercase().chain(c).collect())
}

fn resumes(a: &Amonts, c: &Config, r: &Registre, p: &Points, pieces: &Value, a_traiter: &[Element], maintenant: i64) -> Value {
    let zone = |id: &str| r.zones.iter().find(|z| z.id == id).map_or_else(String::new, |z| minuscule(&z.court));
    let de = |cle: &str| r.zones.iter().filter_map(|z| Some((z.id.as_str(), pieces[&z.id].get(cle).filter(|v| !v.is_null())?))).collect::<Vec<_>>();
    // Sécurité
    let points = match a_traiter::de_securite(a_traiter, r) {
        0 => "Rien à signaler".into(),
        1 => "Un point à regarder".into(),
        n => format!("{} points à regarder", calcul::capitale(&en_lettres(n, false))),
    };
    let presents: Vec<String> = de("presence").into_iter().filter(|x| x.1 == true).map(|x| zone(x.0)).collect();
    let passage = de("dernier_passage").into_iter().filter_map(|(z, t)| Some((t.as_i64()?, z))).max();
    let securite = match (presents.is_empty(), passage) {
        (false, _) => format!("{points} · quelqu’un : {}", presents.join(", ")),
        (true, Some((t, z))) => format!("{points} · dernier passage {}, {}", heure_relative(t, maintenant), zone(z)),
        _ => points,
    };
    // Confort
    let t: Vec<f64> = r.zones.iter().filter(|z| !z.exterieur && matches!(pieces[&z.id]["q"].as_str(), Some("mesuree" | "estimee"))).filter_map(|z| pieces[&z.id]["temperature_c"].as_f64()).collect();
    let (min, max) = (t.iter().copied().fold(f64::INFINITY, f64::min), t.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    let degres = match t.len() {
        0 => "Aucune température".into(),
        _ if (max - min).abs() < 0.05 => format!("{} °C", virgule(min)),
        _ => format!("{} à {} °C", virgule(min), virgule(max)),
    };
    let unites = |voulu: &str| r.objets.iter().filter(|o| o.genre == "clim" && pieces::effet(p, &o.id) == Some(voulu)).count();
    let pluriel = |n: usize, mot: &str| { let s = if n > 1 { "s" } else { "" }; format!("{} pièce{s} {mot}{s}", en_lettres(n, true)) };
    let effet = match (unites("chauffe"), unites("refroidit")) {
        (0, 0) => "aucune pièce chauffée".into(),
        (0, n) => pluriel(n, "rafraîchie"),
        (n, _) => pluriel(n, "chauffée"),
    };
    // Lumières
    let allumees = r.objets.iter().filter(|o| o.genre == "lampe" && !o.masque && pieces::vrai(p, &o.id, "on") == Some(true)).count();
    let s = if allumees > 1 { "s" } else { "" };
    let mut lumieres = format!("{} lampe{s} allumée{s}", calcul::capitale(&en_lettres(allumees, true)));
    match a_traiter::lampes_injoignables(r, p) {
        0 => {}
        1 => lumieres += " · une injoignable",
        n => lumieres += &format!(" · {} injoignables", en_lettres(n, true)),
    }
    // Automatismes
    let actifs = a.liste("automatismes", "/automatismes").iter().filter(|x| x["etat"] == "actif").count();
    let suite = prochain(a, c, maintenant).map_or_else(String::new, |(t, quoi)| {
        let demain = if horloge::jour(t * 1000) == horloge::jour(maintenant) { "" } else { "demain " };
        format!(" · prochain : {quoi} {demain}à {}", heure(t))
    });
    json!({"securite": securite, "confort": format!("{degres} · {effet}"), "lumieres": lumieres, "automatismes": format!("{actifs} en service{suite}")})
}

/// Espaces insécables avant une unité ou un signe double, partout sauf dans ce qui sert d'identifiant.
pub fn insecables(v: &mut Value) {
    match v {
        Value::String(t) if t.contains(' ') => *t = lier(t),
        Value::Array(l) => l.iter_mut().for_each(insecables),
        Value::Object(o) => o.iter_mut().filter(|(k, _)| !matches!(k.as_str(), "id" | "alarme" | "automatisme" | "lien" | "objet" | "regle" | "instance")).for_each(|(_, x)| insecables(x)),
        _ => {}
    }
}

fn lier(t: &str) -> String {
    const UNITES: [&str; 16] = ["W", "kW", "Wh", "kWh", "V", "mV", "A", "Hz", "s", "min", "h", "j", "°C", "W/m²", "lx", "K"];
    let mut r = String::with_capacity(t.len() + 8);
    for (i, c) in t.char_indices() {
        if c != ' ' {
            r.push(c);
            continue;
        }
        let (avant, suite) = (r.chars().next_back(), &t[i + 1..]);
        let mot = suite.split(|c: char| !(c.is_alphanumeric() || "°/²".contains(c))).next().unwrap_or("");
        let colle = suite.starts_with([':', ';', '?', '!', '%', '»']) || avant == Some('«') || (avant.is_some_and(|a| a.is_ascii_digit()) && UNITES.contains(&mot));
        r.push(if colle { '\u{a0}' } else { ' ' });
    }
    r
}

pub fn construire(a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    let (r, p) = (registre::construire(a, c)?, points::construire(a)?);
    let plan = a.json("plan").filter(|x| frais(&x["emis_ts"], maintenant)).and_then(Plan::lire);
    let e = energie(a, c, &p, plan.as_ref(), maintenant);
    let pieces = serde_json::to_value(pieces::construire(&r, &p, c)).ok()?;
    let a_traiter = a_traiter::construire(a, c, &r, &p, maintenant);

    let combien = |f: &dyn Fn(&Element) -> bool| a_traiter.iter().filter(|x| f(x)).count();
    let critiques = combien(&|x| x.gravite == "critique");
    let ton = if critiques > 0 { "critique" } else if combien(&|x| x.gravite != "basse") > 0 { "attention" } else { "calme" };
    let mut phrase = e.phrase;
    if e.abondante && (7..21).contains(&calcul::heure_du_jour(maintenant / 1000)) {
        phrase += " C’est le moment de lancer une machine.";
    }
    let conseils: Vec<_> = [conseil_linge(a, &p, plan.as_ref(), maintenant), conseil_aerer(a, &r, &p, maintenant)].into_iter().flatten().collect();
    let mut d = json!({
        "titre": calcul::titre(critiques, a_traiter.len(), combien(&|x| x.genre == "source")), "ton": ton, "phrase": phrase, "dehors": dehors(a, &p), "energie": e.json,
        "conseils": conseils, "resumes": resumes(a, c, &r, &p, &pieces, &a_traiter, maintenant), "a_traiter": a_traiter, "pieces": pieces,
        "sources": a.muettes.iter().map(|(s, depuis)| json!({"nom": s.nom(), "muette_depuis": depuis})).collect::<Vec<_>>(),
    });
    insecables(&mut d);
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::super::essai::maison;
    use super::super::Doc;
    use super::*;
    use crate::config::essai;
    use std::sync::Arc;

    /// La petite maison, avec des mesures en plus : (point, valeur).
    fn avec(mesures: &[(&str, f64)], maintenant: i64) -> Amonts {
        let mut a = maison();
        let mut changer = |cle: &'static str, f: &dyn Fn(&mut Value)| {
            let mut json = a.docs[cle].json.clone();
            f(&mut json);
            a.docs.insert(cle, Arc::new(Doc { json, ts: maintenant }));
        };
        changer("registre", &|r| r["points"].as_array_mut().unwrap().extend(mesures.iter().map(|(id, _)| {
            let (objet, cle) = id.split_once('/').unwrap();
            json!({"id": id, "objet": objet, "cle": cle, "type": "nombre", "nom": cle, "source": {}})
        })));
        changer("valeurs", &|v| v["valeurs"].as_array_mut().unwrap().extend(mesures.iter().map(|(id, x)| json!({"point": id, "valeur": x, "ts": maintenant, "disponible": true, "qualite": "mesuree"}))));
        changer("objets", &|o| o.as_array_mut().unwrap().push(json!({"id": "matter:34", "nom": "Temperature-ext", "genre": "climat", "protege": false})));
        a
    }

    /// Un capteur posé dehors garde sa mesure, mais ne fait ni conseil d'aérer, ni fourchette des pièces.
    #[test]
    fn terrasse_exterieure() {
        let midi = (horloge::minuit(chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()) + 12 * 3600) * 1000;
        let mut a = avec(&[("matter:34/temperature_c", 14.8), ("matter:34/humidity_pct", 90.0)], midi);
        a.docs.insert("temperatures", Arc::new(Doc { json: json!({"temperatures": [{"temp_type": "Outdoor", "connected": true, "temp_c": 9.4, "humidity_percent": 59.0}]}), ts: midi }));
        let mut essayer = |genre: &str| {
            let mut json = a.docs["lieux"].json.clone();
            json["zones"].as_array_mut().unwrap().retain(|z| z["id"] != "terrasse");
            json["zones"].as_array_mut().unwrap().push(json!({"id": "terrasse", "nom": "Terrasse", "etage": "etage-3", "genre": genre}));
            json["affectations"]["matter:34"] = json!("terrasse");
            a.docs.insert("lieux", Arc::new(Doc { json, ts: midi }));
            let (c, r, p) = (essai(), registre::construire(&a, &essai()).unwrap(), points::construire(&a).unwrap());
            let pieces = serde_json::to_value(pieces::construire(&r, &p, &c)).unwrap();
            let confort = resumes(&a, &c, &r, &p, &pieces, &[], midi)["confort"].as_str().unwrap().to_string();
            (conseil_aerer(&a, &r, &p, midi).map(|x| x["lieu"].clone()), pieces["terrasse"]["temperature_c"].clone(), confort)
        };
        assert_eq!(essayer("piece"), (Some(json!("terrasse")), json!(14.8), "14,8 °C · aucune pièce chauffée".into()));
        assert_eq!(essayer("exterieur"), (None, json!(14.8), "Aucune température · aucune pièce chauffée".into()));
    }

    /// Les prises de `[maison.energie]` font l'électroménager et le froid ; le reste va dans « Autres ».
    #[test]
    fn usages_par_prise() {
        let midi = (horloge::minuit(chrono::NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()) + 12 * 3600) * 1000;
        let a = avec(&[("energie:bilan/maison_w", 2000.0), ("matter:33/power_w", 800.0), ("matter:32/power_w", 300.0), ("matter:8/power_w", 90.0), ("matter:22/power_w", 40.0)], midi);
        let e = energie(&a, &essai(), &points::construire(&a).unwrap(), None, midi).json;
        let w: Vec<_> = e["usages"].as_array().unwrap().iter().map(|u| (u["id"].as_str().unwrap(), u["w"].as_i64())).collect();
        assert_eq!(w, [("eau", None), ("clim", None), ("electro", Some(1100)), ("froid", Some(90)), ("autres", Some(810))]);
    }

    #[test]
    fn espaces_insecables() {
        assert_eq!(lier("3 capteurs : 20 °C, 84 mV, 5 min avant minuit, 2 s de soleil"), "3 capteurs\u{a0}: 20\u{a0}°C, 84\u{a0}mV, 5\u{a0}min avant minuit, 2\u{a0}s de soleil");
        assert_eq!(lier("« Oui » 9 V ?"), "«\u{a0}Oui\u{a0}» 9\u{a0}V\u{a0}?");
    }
}
