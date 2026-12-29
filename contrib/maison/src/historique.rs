//! Courbes d'un ou plusieurs points (docs/dashboards/01-architecture.md § 8), et ruban d'un jour passé.
//! Mesures : PromQL du serveur Daly. Matter, Bluetooth, pièces : journal de home-rules.

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::NaiveDate;
use serde_json::{json, Value};

use crate::amont::{encoder, Amont, Source};
use crate::direct::arrondi;
use crate::horloge::{bornes, maintenant_ms};
use crate::releves::Maison;
use crate::sujets::{points, ruban, texte};

/// Pas possibles, en secondes.
const PAS: [i64; 6] = [60, 300, 900, 1800, 3600, 10_800];
const GARDE_MS: i64 = 60_000;
/// Une valeur sans suite vaut au plus deux heures.
const PROLONGE_MS: i64 = 2 * 3_600_000;
/// Ce que home-rules garde des appareils Matter et Bluetooth.
const JOURS_JOURNAL: i64 = 14;
const AVANT_MS: i64 = 48 * 3_600_000;

/// Réponses gardées une minute : plusieurs écrans demandent souvent la même courbe.
#[derive(Default)]
pub struct Garde(Mutex<HashMap<String, (i64, Value)>>);
impl Garde {
    fn lire(&self, cle: &str) -> Option<Value> {
        let ts = maintenant_ms();
        self.0.lock().unwrap().get(cle).filter(|(t, _)| ts - t < GARDE_MS).map(|x| x.1.clone())
    }
    fn poser(&self, cle: String, v: &Value) {
        let (ts, mut g) = (maintenant_ms(), self.0.lock().unwrap());
        g.retain(|_, (t, _)| ts - *t < GARDE_MS);
        g.insert(cle, (ts, v.clone()));
    }
}

fn pas(debut: i64, fin: i64, max: i64) -> i64 {
    PAS.into_iter().find(|p| (fin - debut) / (p * 1000) <= max).unwrap_or(PAS[5])
}

/// Nom de série, avec ses étiquettes ou sans : tout autre texte est un calcul.
fn simple(serie: &str) -> bool {
    let nom = serie.split('{').next().unwrap_or("");
    !nom.is_empty() && nom.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':') && (nom.len() == serie.len() || (serie.ends_with('}') && serie.matches('{').count() == 1))
}

/// Moyenne sur chaque pas ; un compteur se lit tel quel.
fn requete(serie: &str, unite: &str, pas: i64) -> String {
    match (unite, simple(serie)) {
        ("kWh", _) => serie.into(),
        (_, true) => format!("avg_over_time({serie}[{pas}s])"),
        _ => format!("avg_over_time(({serie})[{pas}s:60s])"),
    }
}

/// Valeurs d'une réponse `query_range` posées sur la grille ; un instant absent est un trou.
fn grille(r: &Value, premier: i64, dernier: i64, pas: i64) -> Vec<(i64, Option<f64>)> {
    let lus: HashMap<i64, f64> = r["data"]["result"][0]["values"].as_array().into_iter().flatten()
        .filter_map(|v| Some((v[0].as_f64()?.round() as i64, v[1].as_str()?.parse::<f64>().ok().filter(|x| x.is_finite())?))).collect();
    (0..=(dernier - premier).max(-1) / pas).map(|i| premier + i * pas).filter(|t| *t <= dernier).map(|t| (t, lus.get(&t).copied())).collect()
}

async fn mesures(a: &Amont, q: &str, premier: i64, dernier: i64, pas: i64) -> Result<Vec<(i64, Option<f64>)>, String> {
    if dernier < premier {
        return Ok(Vec::new());
    }
    let r = a.lire(Source::Daly, &format!("/api/v1/query_range?query={}&start={premier}&end={dernier}&step={pas}", encoder(q))).await?;
    Ok(grille(&r, premier, dernier, pas))
}

/// Événements (ms, valeur) dans l'ordre du temps.
fn ordonner(r: &Value) -> Vec<(i64, Value)> {
    let mut l: Vec<_> = r["valeurs"].as_array().into_iter().flatten().filter_map(|v| Some((v["ts"].as_i64()?, v["valeur"].clone()))).collect();
    l.sort_by_key(|x| x.0);
    l
}

/// Moyenne pondérée par le temps sur chaque pas qui finit dans `[premier, dernier]` (s) ; `None` sans aucune valeur.
fn moyennes(l: &[(i64, Value)], premier: i64, dernier: i64, pas: i64, maintenant: i64) -> Vec<(i64, Option<f64>)> {
    let tranches: Vec<(i64, i64, f64)> = l.iter().enumerate().filter_map(|(i, (t, v))| {
        let suite = l.get(i + 1).map_or(maintenant, |x| x.0);
        Some((*t, suite.min(t + PROLONGE_MS), v.as_f64()?))
    }).collect();
    let mut i = 0;
    (0..=(dernier - premier).max(-1) / pas).map(|n| premier + n * pas).filter(|t| *t <= dernier).map(|t| {
        let (a, b) = ((t - pas) * 1000, t * 1000);
        while i < tranches.len() && tranches[i].1 <= a {
            i += 1;
        }
        let (mut somme, mut duree) = (0.0, 0);
        for (d, f, v) in tranches[i..].iter().take_while(|x| x.0 < b) {
            let ms = (*f).min(b) - (*d).max(a);
            if ms > 0 {
                (somme, duree) = (somme + v * ms as f64, duree + ms);
            }
        }
        (t, (duree > 0).then(|| somme / duree as f64))
    }).collect()
}

/// Changements d'un état, précédés de sa valeur en vigueur à `debut` (`null` si inconnue).
fn changements(l: Vec<(i64, Value)>, debut: i64) -> Vec<(i64, Value)> {
    let depart = l.iter().rev().find(|x| x.0 <= debut).map_or(Value::Null, |x| x.1.clone());
    let mut r = vec![(debut, depart)];
    for (t, v) in l.into_iter().filter(|x| x.0 > debut) {
        if r.last().is_some_and(|x| x.1 != v) {
            r.push((t, v));
        }
    }
    r
}

/// Marche ou arrêt d'après une série 0 ou 1 : en marche dès la moitié du pas.
fn etats(l: Vec<(i64, Option<f64>)>, premier: i64) -> Vec<(i64, Value)> {
    changements(l.into_iter().map(|(t, v)| (t * 1000, v.map_or(Value::Null, |x| (x >= 0.5).into()))).collect(), premier * 1000)
}

/// Ce qu'il faut savoir d'un point pour lire son passé.
struct Definition {
    serie: Option<String>,
    unite: Option<String>,
    r#type: String,
}

fn definition(m: &Maison, point: &str) -> Option<Definition> {
    // Points propres au service : la station météo, un champ de panneaux.
    if point == "dehors/temperature_c" {
        return Some(Definition { serie: Some("venus_temp_c".into()), unite: Some("°C".into()), r#type: "nombre".into() });
    }
    if let Some(id) = point.strip_prefix("champ:").and_then(|x| x.strip_suffix("/power_w")) {
        return m.config.maison.champs.contains_key(id).then(|| Definition { serie: Some(format!("venus_mppt_power_w{{instance=\"{id}\"}}")), unite: Some("W".into()), r#type: "nombre".into() });
    }
    let a = m.amonts();
    let p = a.liste("registre", "/points").iter().find(|p| texte(p, "id") == point)?;
    let cle = point.split_once('/')?.1;
    let t = points::type_affiche(cle, texte(p, "type"));
    (!points::ecarte(cle, texte(p, "type"))).then(|| Definition { serie: p["source"]["serie"].as_str().map(str::to_string), unite: p["unite"].as_str().map(str::to_string), r#type: t.into() })
}

pub enum Refus {
    Demande(String),
    Amont(String),
}

pub async fn lire(m: &Maison, demandes: &str, debut: i64, fin: i64, max: i64) -> Result<Value, Refus> {
    let non = |t: &str| Err(Refus::Demande(t.into()));
    let liste: Vec<&str> = demandes.split(',').filter(|p| !p.is_empty()).collect();
    let ts = maintenant_ms();
    if liste.is_empty() || liste.len() > 6 {
        return non("Un à six points attendus.");
    }
    let mut definitions = Vec::new();
    for p in &liste {
        match definition(m, p) {
            Some(d) => definitions.push((*p, d)),
            None => return non(&format!("Point inconnu : {p}.")),
        }
    }
    // Une heure de marge : une page demande sept jours comptés à la minute. Le journal de home-rules garde plus que les mesures.
    let jours = if definitions.iter().all(|x| x.1.serie.is_none()) { JOURS_JOURNAL } else { i64::from(m.config.amont.jours_brut) };
    if debut >= fin || debut < ts - jours * 86_400_000 - 3_600_000 {
        return non("Période hors de l’historique gardé.");
    }
    let cle = format!("h {demandes} {debut} {fin} {max}");
    if let Some(v) = m.garde.lire(&cle) {
        return Ok(v);
    }
    let pas = pas(debut, fin, max.clamp(50, 1500));
    let (premier, dernier) = ((debut / 1000 + pas - 1) / pas * pas, fin.min(ts) / 1000 / pas * pas);
    let (mut series, mut sans) = (Vec::new(), Vec::new());
    for (point, d) in definitions {
        let (objet, nom) = point.split_once('/').unwrap_or((point, ""));
        let unite = d.unite.as_deref().unwrap_or("");
        let nombres = |l: Vec<(i64, Option<f64>)>| l.into_iter().map(|(t, v)| json!([t * 1000, v.map(|x| arrondi(unite, nom, x))])).collect::<Vec<_>>();
        let valeurs = if let Some(s) = d.serie.as_deref().filter(|_| d.r#type == "nombre") {
            nombres(mesures(&m.amont, &requete(s, unite, pas), premier, dernier, pas).await.map_err(Refus::Amont)?)
        } else if let Some(s) = d.serie.as_deref().filter(|_| d.r#type == "booleen") {
            let l = mesures(&m.amont, &requete(s, "", pas), premier, dernier, pas).await.map_err(Refus::Amont)?;
            etats(l, premier).into_iter().map(|(t, v)| json!([t, v])).collect()
        } else if ["matter:", "ble:", "toshiba:", "musique:"].iter().any(|f| point.starts_with(f)) {
            let avant = if d.r#type == "nombre" { PROLONGE_MS } else { AVANT_MS };
            let chemin = format!("/api/historique?objet={}&cle={nom}&debut={}&fin={}&limite=20000", encoder(objet), debut - avant, fin.min(ts));
            let mut l = ordonner(&m.amont.lire(Source::HomeRules, &chemin).await.map_err(Refus::Amont)?);
            if l.is_empty() {
                sans.push(point);
                continue;
            }
            if d.r#type == "nombre" {
                nombres(moyennes(&l, premier, dernier, pas, ts))
            } else {
                if points::a_deux_etats(nom) {
                    l.iter_mut().for_each(|x| if let Some(n) = x.1.as_f64() { x.1 = (n != 0.0).into() });
                }
                changements(l, debut).into_iter().map(|(t, v)| json!([t, v])).collect()
            }
        } else {
            sans.push(point);
            continue;
        };
        series.push(json!({"point": point, "unite": d.unite, "type": d.r#type, "valeurs": valeurs}));
    }
    let r = json!({"debut": debut, "fin": fin, "pas_s": pas, "series": series, "sans_historique": sans});
    m.garde.poser(cle, &r);
    Ok(r)
}

/// Ruban d'un jour passé : mêmes champs que le sujet `ruban`, sans avenir.
pub async fn ruban_du_jour(m: &Maison, jour: NaiveDate) -> Result<Value, String> {
    let cle = format!("r {jour}");
    if let Some(v) = m.garde.lire(&cle) {
        return Ok(v);
    }
    let (debut, fin) = bornes(jour);
    let (a, e, quart) = (&m.amont, &m.config.maison.energie, 900);
    let (premier, dernier) = (debut + quart, fin.min(maintenant_ms() / 1000));
    let lire = |q: String| async move { mesures(a, &q, premier, dernier, quart).await };
    let (soleil, maison, soc, eau) = (lire("avg_over_time(solar_total_w[900s])".into()).await?, lire("avg_over_time(house_power_w[900s])".into()).await?, lire("venus_shunt_soc_percent".into()).await?, lire(format!("avg_over_time(tasmota_power_w{{id=\"{}\"}}[900s])", e.eau)).await?);
    let linge = m.amont.lire(Source::HomeRules, &format!("/api/historique?objet=matter:3&cle=power_w&debut={}&fin={}&limite=20000", debut * 1000, fin * 1000)).await?;
    // Prévision faite la veille ; sans elle, le jour reste lisible.
    let heures = (maintenant_ms() / 1000 - debut) / 3600 + 1;
    let veille = m.amont.lire(Source::HomeRules, &format!("/api/v1/plan/prevision?passe_h={heures}")).await.unwrap_or(Value::Null);
    let r = ruban::passe(&ruban::Mesures { soleil, maison, soc, eau }, &linge["valeurs"], &veille["passe"], (debut, fin));
    m.garde.poser(cle, &r);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pas_et_requetes() {
        let h = 3_600_000;
        assert_eq!([pas(0, h, 400), pas(0, 24 * h, 400), pas(0, 72 * h, 400), pas(0, 168 * h, 400), pas(0, 168 * h, 50)], [60, 300, 900, 1800, 10_800]);
        assert_eq!(requete("venus_shunt_soc_percent", "%", 300), "avg_over_time(venus_shunt_soc_percent[300s])");
        assert_eq!(requete("tasmota_power_w{id=\"3\"}", "W", 60), "avg_over_time(tasmota_power_w{id=\"3\"}[60s])");
        assert_eq!(requete("sum(venus_mppt_power_w{instance=~\"273|288\"})", "W", 900), "avg_over_time((sum(venus_mppt_power_w{instance=~\"273|288\"}))[900s:60s])");
        assert_eq!(requete("et112_energy_import_wh{address=\"0x08\"} / 1000", "kWh", 900), "et112_energy_import_wh{address=\"0x08\"} / 1000");
        assert!(!simple("a{b=\"1\"} / 1000") && !simple("") && simple("a:b"));
    }

    #[test]
    fn marche_d_apres_une_serie() {
        let l = vec![(300, Some(0.0)), (600, Some(0.8)), (900, Some(1.0)), (1200, None), (1500, Some(0.2))];
        assert_eq!(etats(l, 300), [(300_000, json!(false)), (600_000, json!(true)), (1_200_000, Value::Null), (1_500_000, json!(false))]);
    }

    #[test]
    fn trous_de_la_grille() {
        let r = json!({"data": {"result": [{"values": [[300.0, "1.5"], [900.0, "NaN"], [1200.0, "3"]]}]}});
        assert_eq!(grille(&r, 300, 1300, 300), [(300, Some(1.5)), (600, None), (900, None), (1200, Some(3.0))]);
        assert_eq!(grille(&Value::Null, 300, 600, 300), [(300, None), (600, None)], "série absente : que des trous");
    }

    #[test]
    fn evenements_moyennes_et_etats() {
        let l = |v: Vec<(i64, Value)>| v.into_iter().map(|(t, v)| (t * 1000, v)).collect::<Vec<_>>();
        // 10 pendant 150 s puis 20 : 15 sur le premier pas.
        let e = l(vec![(0, json!(10)), (150, json!(20)), (450, json!(40))]);
        assert_eq!(moyennes(&e, 300, 900, 300, 700_000), [(300, Some(15.0)), (600, Some(30.0)), (900, Some(40.0))]);
        let seul = l(vec![(0, json!(10))]);
        assert_eq!(moyennes(&seul, 3600, 14_400, 3600, 99_999_999).iter().map(|x| x.1).collect::<Vec<_>>(), [Some(10.0), Some(10.0), None, None], "prolongée deux heures, pas plus");
        let b = l(vec![(10, json!(true)), (50, json!(true)), (60, json!(false))]);
        assert_eq!(changements(b.clone(), 40_000), [(40_000, json!(true)), (60_000, json!(false))]);
        assert_eq!(changements(b, 5_000)[..2], [(5_000, Value::Null), (10_000, json!(true))]);
    }
}
