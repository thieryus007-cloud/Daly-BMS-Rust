//! Sujet `synthese` : tout ce que l'Accueil et les pastilles affichent (docs/dashboards/02-donnees.md § 5).

use serde_json::{json, Value};

use super::a_traiter::{self, Element};
use super::pieces::{self, nombre, Points};
use super::registre::{self, Registre};
use super::{automatismes, frais, points, texte, Amonts};
use crate::config::Config;
use crate::horloge;
use crate::synthese::{self as calcul, en_lettres, entier, heure, virgule, Etat, Fenetre, Plan, Reperes};

const QUALITES: [&str; 5] = ["absente", "perimee", "prevue", "estimee", "mesuree"];

fn pire<'a>(l: impl IntoIterator<Item = &'a str>) -> &'a str {
    l.into_iter().min_by_key(|q| QUALITES.iter().position(|x| x == q)).unwrap_or("absente")
}
fn centieme(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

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

fn energie(a: &Amonts, p: &Points, plan: Option<&Plan>, maintenant: i64) -> Energie {
    let s = maintenant / 1000;
    let mesure = |id: &str| p.get(id).filter(|v| v.q != "absente").and_then(|v| v.v.as_f64());
    let [soleil, maison, batterie, soc] = ["energie:bilan/solaire_w", "energie:bilan/maison_w", "victron:smartshunt/power_w", "victron:smartshunt/soc_pct"].map(mesure);
    let q = pire(["energie:bilan/solaire_w", "energie:bilan/maison_w", "victron:smartshunt/power_w", "victron:smartshunt/soc_pct"].map(|id| p.get(id).map_or("absente", |v| v.q.as_str())));
    let etat = (|| Some(Etat { soc: soc?, solaire: soleil?, maison: maison?, batterie: batterie? }))();
    let reperes = plan.zip(soc).map_or_else(Reperes::default, |(x, soc)| calcul::pleine_et_bas(x, soc, s));
    let niveau = etat.zip(plan).map(|(e, x)| calcul::disponible(e, mesure("victron:mppt/bridees").unwrap_or(0.0), x, s));

    let jour_kwh = mesure("energie:bilan/rendement_jour_kwh");
    let prevu = a.json("prevision").filter(|x| frais(&x["futur"]["emise_ts"], maintenant)).zip(jour_kwh).map(|(x, deja)| {
        let ts: Vec<i64> = x["futur"]["ts"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let pv: Vec<f64> = x["futur"]["pv"]["p50"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        centieme(deja + calcul::production_restante(&ts, &pv, s, horloge::bornes(horloge::jour(maintenant)).1))
    });
    // Après minuit, les totaux de la veille ne valent plus rien.
    let du_jour = a.jour.as_ref().filter(|j| j.jour == horloge::jour(maintenant).to_string());
    let jour = |cle: &str| du_jour.and_then(|j| j.valeurs.get(cle).copied().flatten()).map(centieme);

    // Une prise absente ou périmée compte pour 0.
    let somme = |objets: &[&str]| objets.iter().filter_map(|o| nombre(p, o, "power_w")).reduce(|a, b| a + b);
    let connus = [somme(&["lg:chauffe-eau"]), somme(&["toshiba:budget"]), somme(&["matter:3", "matter:21"]), somme(&["matter:8", "matter:25"])];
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

fn dehors(a: &Amonts, p: &Points) -> Value {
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

fn conseil(a: &Amonts, p: &Points, plan: Option<&Plan>, maintenant: i64) -> Option<Value> {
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
    Some(json!({"genre": "lave_linge", "titre": titre, "detail": detail, "pourquoi": pourquoi, "fin_ts": f.fin * 1000}))
}

/// Prochain rendez-vous dans les 24 h : créneaux du plan et déclencheurs à heure fixe.
fn prochain(a: &Amonts, maintenant: i64) -> Option<(i64, String)> {
    let s = maintenant / 1000;
    let mut l: Vec<(i64, String)> = Vec::new();
    if let Some(plan) = a.json("plan").filter(|x| frais(&x["emis_ts"], maintenant)) {
        l.extend(Fenetre::lire(&plan["shorai"]).iter().map(|f| (f.debut, "préchauffage".into())));
        let (ts, w) = (plan["ts"].as_array()?, plan["chauffe_w"].as_array()?);
        let chauffe = |i: usize| w.get(i).and_then(Value::as_f64).is_some_and(|x| x > 0.0);
        l.extend((0..ts.len()).filter(|i| chauffe(*i) && (*i == 0 || !chauffe(i - 1))).filter_map(|i| Some((ts[i].as_i64()? - calcul::QUART, "eau chaude".into()))));
    }
    for x in a.liste("automatismes", "/automatismes").iter().filter(|x| x["etat"] == "actif") {
        let declencheurs = x["declencheurs"].as_array().map_or(&[][..], Vec::as_slice);
        // Une surveillance qui se contrôle aussi à heure fixe n'est pas un rendez-vous.
        if declencheurs.iter().any(|d| d["type"] == "etat") {
            continue;
        }
        for d in declencheurs.iter().filter(|d| d["type"] == "heure") {
            let Some((h, m)) = texte(d, "a").split_once(':').and_then(|(h, m)| Some((h.parse::<i64>().ok()?, m.parse::<i64>().ok()?))) else { continue };
            for j in 0..2 {
                let jour = horloge::jour(maintenant) + chrono::Days::new(j);
                let voulu = d["jours"].as_array().is_none_or(|l| l.iter().any(|n| n.as_u64() == Some(u64::from(chrono::Datelike::weekday(&jour).number_from_monday()))));
                if voulu {
                    l.push((horloge::minuit(jour) + h * 3600 + m * 60, minuscule(automatismes::nom_court(texte(x, "nom")))));
                }
            }
        }
    }
    l.into_iter().filter(|x| x.0 > s && x.0 <= s + 86_400).min_by_key(|x| x.0)
}

/// Dans une phrase, un nom perd sa capitale.
fn minuscule(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or_else(String::new, |p| p.to_lowercase().chain(c).collect())
}

fn resumes(a: &Amonts, r: &Registre, p: &Points, pieces: &Value, a_traiter: &[Element], maintenant: i64) -> Value {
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
    let t: Vec<f64> = r.zones.iter().filter(|z| matches!(pieces[&z.id]["q"].as_str(), Some("mesuree" | "estimee"))).filter_map(|z| pieces[&z.id]["temperature_c"].as_f64()).collect();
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
    let suite = prochain(a, maintenant).map_or_else(String::new, |(t, quoi)| {
        let demain = if horloge::jour(t * 1000) == horloge::jour(maintenant) { "" } else { "demain " };
        format!(" · prochain : {quoi} {demain}à {}", heure(t))
    });
    json!({"securite": securite, "confort": format!("{degres} · {effet}"), "lumieres": lumieres, "automatismes": format!("{actifs} en service{suite}")})
}

/// Espaces insécables avant une unité ou un signe double, partout sauf dans ce qui sert d'identifiant.
fn insecables(v: &mut Value) {
    match v {
        Value::String(t) if t.contains(' ') => {
            for u in ["%", "W", "kW", "kWh", "°C", ":"] {
                *t = t.replace(&format!(" {u}"), &format!("\u{a0}{u}"));
            }
        }
        Value::Array(l) => l.iter_mut().for_each(insecables),
        Value::Object(o) => o.iter_mut().filter(|(k, _)| !matches!(k.as_str(), "id" | "alarme" | "automatisme" | "lien")).for_each(|(_, x)| insecables(x)),
        _ => {}
    }
}

pub fn construire(a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    let (r, p) = (registre::construire(a, c)?, points::construire(a)?);
    let plan = a.json("plan").filter(|x| frais(&x["emis_ts"], maintenant)).and_then(Plan::lire);
    let e = energie(a, &p, plan.as_ref(), maintenant);
    let pieces = serde_json::to_value(pieces::construire(&r, &p, c)).ok()?;
    let a_traiter = a_traiter::construire(a, &r, &p, maintenant);

    let combien = |f: &dyn Fn(&Element) -> bool| a_traiter.iter().filter(|x| f(x)).count();
    let critiques = combien(&|x| x.gravite == "critique");
    let ton = if critiques > 0 { "critique" } else if combien(&|x| x.gravite != "basse") > 0 { "attention" } else { "calme" };
    let mut phrase = e.phrase;
    if e.abondante && (7..21).contains(&calcul::heure_du_jour(maintenant / 1000)) {
        phrase += " C’est le moment de lancer une machine.";
    }
    let mut d = json!({
        "titre": calcul::titre(critiques, a_traiter.len(), combien(&|x| x.genre == "source")), "ton": ton, "phrase": phrase, "dehors": dehors(a, &p), "energie": e.json,
        "conseil": conseil(a, &p, plan.as_ref(), maintenant), "resumes": resumes(a, &r, &p, &pieces, &a_traiter, maintenant), "a_traiter": a_traiter, "pieces": pieces,
        "sources": a.muettes.iter().map(|(s, depuis)| json!({"nom": s.nom(), "muette_depuis": depuis})).collect::<Vec<_>>(),
    });
    insecables(&mut d);
    Some(d)
}
