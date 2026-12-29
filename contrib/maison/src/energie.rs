//! Agrégats journaliers (docs/dashboards/02-donnees.md § 7), gardés dans `energie_jour`. Les mesures
//! brutes ne remontent qu'à `jours_brut` jours : tout jour manqué est rattrapé tant qu'il s'y trouve.

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate, NaiveTime, TimeZone};
use futures_util::{stream, StreamExt, TryStreamExt};
use serde::Serialize;
use serde_json::Value;

use crate::amont::{encoder, Amont, Source};
use crate::base::Base;
use crate::config::Energie;
use crate::horloge::{bornes, jour, local, maintenant_ms, minuit};

pub type Valeurs = BTreeMap<String, Option<f64>>;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct JourEnergie {
    pub jour: String,
    pub complet: bool,
    pub valeurs: Valeurs,
}

/// Tirées du planificateur, prêtes quelques minutes après minuit seulement.
const TARDIVES: &[&str] = &["perdu_kwh", "note_prevu_kwh", "note_reel_kwh", "note_quarts"];

/// (clé, PromQL, facteur) pour un intervalle de `d` secondes, évalué à sa fin.
fn requetes(d: i64, e: &Energie) -> Vec<(String, String, f64)> {
    let kwh = d as f64 / 3_600_000.0;
    let mut r: Vec<(String, String, f64)> = [
        ("pv_kwh", format!("max_over_time(solar_yield_kwh[{d}s])"), 1.0),
        ("maison_kwh", format!("avg_over_time(house_power_w[{d}s])"), kwh),
        ("charge_kwh", format!("avg_over_time(clamp_min(venus_shunt_power_w,0)[{d}s:60s])"), kwh),
        ("decharge_kwh", format!("avg_over_time(clamp_max(venus_shunt_power_w,0)[{d}s:60s])"), -kwh),
        ("micro_kwh", format!("avg_over_time(pvinv_power_w[{d}s])"), kwh),
        ("soc_min_pct", format!("min_over_time(venus_shunt_soc_percent[{d}s])"), 1.0),
        ("soc_max_pct", format!("max_over_time(venus_shunt_soc_percent[{d}s])"), 1.0),
        ("ext_min_c", format!("min_over_time(venus_temp_c[{d}s])"), 1.0),
        ("ext_max_c", format!("max_over_time(venus_temp_c[{d}s])"), 1.0),
        ("pointe_w", format!("max_over_time(house_power_w[{d}s])"), 1.0),
        ("talon_w", format!("quantile_over_time(0.05,house_power_w[{d}s])"), 1.0),
        ("ensoleillement_kwh_m2", format!("avg_over_time(irradiance_wm2[{d}s])"), kwh),
    ]
    .into_iter()
    .map(|(k, q, f)| (k.to_string(), q, f))
    .collect();
    r.extend(e.champs.iter().map(|i| (format!("champ:{i}_kwh"), format!("max_over_time(venus_mppt_yield_today_kwh{{instance=\"{i}\"}}[{d}s])"), 1.0)));
    r
}

/// (clé, numéro) des départs qui ont un compteur Tasmota.
fn compteurs(e: &Energie) -> Vec<(String, u32)> {
    let mut r = vec![("eau_kwh".to_string(), e.eau), ("clim_kwh".to_string(), e.clim)];
    r.extend(e.departs.iter().map(|i| (format!("obj:tasmota:{i}_kwh"), *i)));
    r
}

/// kWh entre `debut` et la fin de la liste, d'après un compteur cumulé (instant, valeur). Après une coupure de courant,
/// un compteur repart de sa dernière sauvegarde, un peu plus bas : rien à ajouter, l'énergie est déjà comptée. Une chute
/// de plus de moitié est une remise à zéro : la nouvelle valeur compte.
fn hausse(mut v: Vec<(i64, f64)>, debut: i64) -> Option<f64> {
    v.sort_by_key(|x| x.0);
    let mut prec = v.iter().rev().find(|x| x.0 <= debut).or(v.first())?.1;
    let mut total = 0.0;
    for (_, x) in v.into_iter().filter(|x| x.0 > debut) {
        total += if x >= prec { x - prec } else if x < prec / 2.0 { x } else { 0.0 };
        prec = x;
    }
    Some(total)
}

/// Clés qui se déduisent des autres : électroménager, froid, et le reste de la maison.
fn completer(v: &mut Valeurs, e: &Energie) {
    for (cle, noeuds) in [("electro_kwh", &e.electro), ("froid_kwh", &e.froid)] {
        let l: Vec<f64> = noeuds.iter().filter_map(|n| *v.get(&format!("obj:matter:{n}_kwh"))?).collect();
        v.insert(cle.into(), (!l.is_empty()).then(|| l.iter().sum()));
    }
    let autres = v["maison_kwh"].map(|m| (m - ["eau_kwh", "clim_kwh", "electro_kwh", "froid_kwh"].iter().filter_map(|k| v[*k]).sum::<f64>()).max(0.0));
    v.insert("autres_kwh".into(), autres);
}

async fn promql(a: &Amont, q: &str, t: i64) -> Result<Option<f64>, String> {
    let r = a.lire(Source::Daly, &format!("/api/v1/query?query={}&time={t}", encoder(q))).await?;
    Ok(r["data"]["result"][0]["value"][1].as_str().and_then(|x| x.parse::<f64>().ok()).filter(|x| x.is_finite()))
}

/// Énergie d'un départ Tasmota sur `[debut, fin[`. `increase` prend toute baisse pour une remise à zéro et ajouterait le
/// compteur entier : un jour qui a une baisse se lit sur la courbe, à la minute.
async fn compteur(a: &Amont, id: u32, debut: i64, fin: i64, baisse: bool) -> Result<Option<f64>, String> {
    let serie = format!("tasmota_energy_total_kwh{{id=\"{id}\"}}");
    if !baisse {
        return promql(a, &format!("increase({serie}[{}s])", fin - debut), fin).await;
    }
    // Une heure de plus : la dernière valeur d'avant minuit, même si le courant manquait à minuit.
    let r = a.lire(Source::Daly, &format!("/api/v1/query_range?query={}&start={}&end={fin}&step=60", encoder(&serie), debut - 3600)).await?;
    let points = r["data"]["result"][0]["values"].as_array().into_iter().flatten();
    Ok(hausse(points.filter_map(|x| Some((x[0].as_f64()? as i64, x[1].as_str()?.parse().ok()?))).collect(), debut))
}

/// Mesures de `[debut, fin[` (secondes Unix), sans les clés tardives. Un échec réseau rend une erreur : rien
/// d'incomplet n'est enregistré.
async fn mesurer(a: &Amont, e: &Energie, debut: i64, fin: i64) -> Result<Valeurs, String> {
    let r = requetes(fin - debut, e);
    let mut v: Valeurs = stream::iter(r).map(|(k, q, f)| async move { Ok::<_, String>((k, promql(a, &q, fin).await?.map(|x| x * f))) }).buffer_unordered(4).try_collect().await?;
    let baisse = promql(a, &format!("max(resets(tasmota_energy_total_kwh[{}s]))", fin - debut), fin).await?.is_some_and(|n| n > 0.0);
    let departs: Valeurs = stream::iter(compteurs(e)).map(|(k, id)| async move { Ok::<_, String>((k, compteur(a, id, debut, fin, baisse).await?)) }).buffer_unordered(4).try_collect().await?;
    v.extend(departs);
    for n in &e.prises {
        // Un compteur qui ne bouge pas ne publie pas : sa dernière valeur peut être loin avant minuit.
        let h = a.lire(Source::HomeRules, &format!("/api/historique?objet=matter:{n}&cle=energy_kwh&debut={}&fin={}&limite=20000", (debut - 86_400) * 1000, fin * 1000)).await?;
        let points = h["valeurs"].as_array().into_iter().flatten().filter_map(|x| Some((x["ts"].as_i64()?, x["valeur"].as_f64()?))).collect();
        v.insert(format!("obj:matter:{n}_kwh"), hausse(points, debut * 1000));
    }
    completer(&mut v, e);
    Ok(v)
}

fn du_planificateur(j: &str, ombre: &Value, qualite: &Value) -> Valeurs {
    let trouver = |l: &Value, serie: Option<&str>| l.as_array().and_then(|l| l.iter().find(|x| x["jour"] == j && serie.is_none_or(|s| x["serie"] == s))).cloned().unwrap_or(Value::Null);
    let (o, n) = (trouver(&ombre["jours"], None), trouver(&qualite["notes"], Some("pv")));
    [("perdu_kwh", &o["energie"]["ecrete_estime_kwh"]), ("note_prevu_kwh", &n["prevue_kwh"]), ("note_reel_kwh", &n["reelle_kwh"]), ("note_quarts", &n["quarts"])]
        .into_iter()
        .map(|(k, x)| (k.to_string(), x.as_f64()))
        .collect()
}

async fn tardives(a: &Amont, j: NaiveDate) -> Result<Valeurs, String> {
    let o = a.lire(Source::HomeRules, "/api/v1/plan/ombre?jours=14").await?;
    let q = a.lire(Source::HomeRules, "/api/v1/plan/qualite?jours=14").await?;
    Ok(du_planificateur(&j.to_string(), &o, &q))
}

async fn enregistrer(b: &Base, j: NaiveDate, v: Valeurs) -> anyhow::Result<()> {
    b.faire(move |c| {
        let t = c.transaction()?;
        for (k, x) in v {
            t.execute("INSERT OR REPLACE INTO energie_jour VALUES(?1, ?2, ?3, ?4)", rusqlite::params![j.to_string(), k, x, maintenant_ms()])?;
        }
        t.commit()
    })
    .await
}

pub async fn lire(b: &Base, debut: NaiveDate, fin: NaiveDate) -> anyhow::Result<Vec<JourEnergie>> {
    b.faire(move |c| {
        let mut r = c.prepare("SELECT jour, cle, valeur FROM energie_jour WHERE jour BETWEEN ?1 AND ?2 ORDER BY jour")?;
        let mut jours: Vec<JourEnergie> = Vec::new();
        for l in r.query_map([debut.to_string(), fin.to_string()], |l| Ok((l.get::<_, String>(0)?, l.get::<_, String>(1)?, l.get::<_, Option<f64>>(2)?)))? {
            let (jour, cle, x) = l?;
            if jours.last().is_none_or(|j| j.jour != jour) {
                jours.push(JourEnergie { jour, complet: true, valeurs: Valeurs::new() });
            }
            jours.last_mut().unwrap().valeurs.insert(cle, x);
        }
        Ok(jours)
    })
    .await
}

/// Premier jour gardé qui porte au moins une mesure.
pub async fn premier(b: &Base) -> anyhow::Result<Option<String>> {
    b.faire(|c| c.query_row("SELECT min(jour) FROM energie_jour WHERE valeur IS NOT NULL", [], |l| l.get(0))).await
}

/// Calcule les jours finis qui manquent, et redemande les clés tardives absentes. Rend le nombre de jours écrits.
pub async fn rattraper(a: &Amont, b: &Base, e: &Energie, jours_brut: u32) -> anyhow::Result<usize> {
    let auj = jour(maintenant_ms());
    // Le plus vieux jour n'est plus entier dans les mesures brutes : il ne compte pas.
    let premier = auj - Days::new(u64::from(jours_brut) - 1);
    let connus = lire(b, premier, auj).await?;
    let mut ecrits = 0;
    let erreur = |e: String| anyhow::anyhow!(e);
    for j in premier.iter_days().take_while(|j| *j < auj) {
        let (debut, fin) = bornes(j);
        let v = match connus.iter().find(|c| c.jour == j.to_string()) {
            None => {
                let mut v = mesurer(a, e, debut, fin).await.map_err(erreur)?;
                v.extend(tardives(a, j).await.map_err(erreur)?);
                v
            }
            Some(c) if TARDIVES.iter().any(|k| c.valeurs.get(*k).is_none_or(Option::is_none)) => {
                let mut v = tardives(a, j).await.map_err(erreur)?;
                v.retain(|k, x| x.is_some() && c.valeurs.get(k) != Some(x));
                v
            }
            Some(_) => continue,
        };
        if !v.is_empty() {
            ecrits += 1;
            enregistrer(b, j, v).await?;
        }
    }
    Ok(ecrits)
}

/// Prochain passage : 00:05, puis 01:00 et 06:00 pour les clés tardives (ms).
pub fn echeance(ts: i64) -> i64 {
    let auj = jour(ts);
    [auj, auj + Days::new(1)]
        .into_iter()
        .flat_map(|j| [(0, 5), (1, 0), (6, 0)].map(|(h, m)| j.and_time(NaiveTime::from_hms_opt(h, m, 0).unwrap())))
        .filter_map(|x| chrono::Local.from_local_datetime(&x).earliest())
        .map(|x| x.timestamp_millis())
        .find(|x| *x > ts)
        .unwrap_or(ts + 3_600_000)
}

/// Le jour en cours, de minuit à maintenant.
pub async fn en_cours(a: &Amont, e: &Energie) -> Result<JourEnergie, String> {
    let ts = maintenant_ms();
    let (debut, fin) = (minuit(jour(ts)), ts / 1000);
    let valeurs = if fin - debut < 60 { Valeurs::new() } else { mesurer(a, e, debut, fin).await? };
    Ok(JourEnergie { jour: jour(ts).to_string(), complet: false, valeurs })
}

pub fn csv(jours: &[JourEnergie]) -> String {
    tableur(&["jour", "complet"], &jours.iter().map(|j| (vec![j.jour.clone(), if j.complet { "oui" } else { "non" }.to_string()], &j.valeurs)).collect::<Vec<_>>())
}

/// Tableur français : « ; », virgule décimale, UTF-8 avec BOM. Chaque ligne : ses premières cases, puis ses valeurs.
pub fn tableur(tete: &[&str], lignes: &[(Vec<String>, &Valeurs)]) -> String {
    let cles: std::collections::BTreeSet<&String> = lignes.iter().flat_map(|l| l.1.keys()).collect();
    let mut s = format!("\u{feff}{}", tete.join(";"));
    cles.iter().for_each(|k| s.extend([";", k]));
    for (debut, valeurs) in lignes {
        s.push_str(&format!("\r\n{}", debut.join(";")));
        for k in &cles {
            s.push(';');
            if let Some(Some(x)) = valeurs.get(*k) {
                s.push_str(&format!("{x:.3}").replace('.', ","));
            }
        }
    }
    s + "\r\n"
}

pub fn nom_csv(ts: i64) -> String {
    format!("energie-{}.csv", local(ts).format("%Y-%m"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn e() -> Energie {
        crate::config::essai().maison.energie
    }

    #[test]
    fn requetes_du_document() {
        let r = requetes(86_400, &e());
        let q = |k: &str| r.iter().find(|x| x.0 == k).map(|x| (x.1.as_str(), x.2)).unwrap();
        assert_eq!(q("maison_kwh"), ("avg_over_time(house_power_w[86400s])", 0.024));
        assert_eq!(q("decharge_kwh"), ("avg_over_time(clamp_max(venus_shunt_power_w,0)[86400s:60s])", -0.024));
        assert_eq!(q("champ:273_kwh").0, "max_over_time(venus_mppt_yield_today_kwh{instance=\"273\"}[86400s])");
        assert_eq!(requetes(23 * 3600, &e())[1].2, 0.023, "jour de 23 h");
        assert_eq!(r.len(), 12 + 5);
        let c = compteurs(&e());
        assert_eq!((c.len(), &c[0], &c[1]), (2 + 8, &("eau_kwh".to_string(), 6), &("clim_kwh".to_string(), 1)));
    }

    #[test]
    fn compteur_cumule() {
        let l = vec![(40, 0.2), (30, 5.3), (10, 5.0), (5, 4.0)];
        assert_eq!(hausse(l.clone(), 12).map(|x| (x * 10.0).round()), Some(5.0), "0,3 puis 0,2 après remise à zéro");
        assert_eq!(hausse(l, 1).map(|x| (x * 10.0).round()), Some(15.0), "rien avant : la première valeur sert de départ");
        assert_eq!((hausse(vec![], 1), hausse(vec![(1, 3.0)], 5)), (None, Some(0.0)));
    }

    /// Baisses relevées sur les compteurs de la maison en 2026 : avant, après, énergie à ajouter.
    #[test]
    fn reprise_apres_une_coupure() {
        for (avant, apres, ajout) in [(285.43, 285.40, 0.0), (355.09, 345.04, 0.0), (73.12, 72.13, 0.0), (5.62, 3.82, 0.0), (2.05, 0.09, 0.09), (4.96, 0.54, 0.54), (0.03, 0.0, 0.0)] {
            let t = hausse(vec![(0, avant - 0.01), (1, avant), (2, apres), (3, apres + 1.5)], 0).unwrap();
            assert!((t - (0.01 + ajout + 1.5)).abs() < 1e-9, "{avant} → {apres} : {t}");
        }
    }

    /// Un jour avec une baisse se lit sur la courbe ; les autres gardent `increase`.
    #[tokio::test]
    async fn jour_de_coupure() {
        use axum::{extract::Query, routing::get, Json, Router};
        use std::collections::HashMap;
        type Q = Query<HashMap<String, String>>;
        let un = |x: f64| Json(json!({"data": {"result": [{"value": [0, x.to_string()]}]}}));
        // Le 6 : une baisse ; le 7 : aucune.
        let mesure = move |Query(q): Q| async move { un(match (q["query"].starts_with("max(resets("), q["time"].as_str()) { (true, "86400") => 1.0, (true, _) => 0.0, _ => 3.25 }) };
        let courbe = |Query(q): Q| async move {
            assert_eq!((q["start"].as_str(), q["end"].as_str(), q["step"].as_str()), ("-3600", "86400", "60"));
            Json(json!({"data": {"result": [{"values": [[-60, "72.5"], [40_000, "73.12"], [40_600, "72.13"], [80_000, "74.13"]]}]}}))
        };
        let r = Router::new().route("/api/v1/query", get(mesure)).route("/api/v1/query_range", get(courbe)).route("/api/historique", get(|| async { Json(json!({"valeurs": []})) }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let b = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, r).await });
        let mut c = crate::config::essai();
        (c.amont.daly, c.amont.home_rules) = (b.clone(), b);
        let a = Amont::nouveau(&c.amont).unwrap();
        let v = mesurer(&a, &e(), 0, 86_400).await.unwrap();
        assert_eq!(v["eau_kwh"].map(|x| (x * 100.0).round()), Some(262.0), "0,62 avant la coupure, 2,00 après");
        assert_eq!(mesurer(&a, &e(), 86_400, 172_800).await.unwrap()["eau_kwh"], Some(3.25));
    }

    #[test]
    fn usages_du_jour() {
        let mut v: Valeurs = [("maison_kwh", Some(21.09)), ("eau_kwh", Some(4.61)), ("clim_kwh", Some(11.68)), ("obj:matter:3_kwh", Some(0.5)), ("obj:matter:21_kwh", Some(0.31)), ("obj:matter:8_kwh", None)]
            .into_iter().map(|(k, x)| (k.to_string(), x)).collect();
        completer(&mut v, &e());
        assert_eq!((v["electro_kwh"], v["froid_kwh"], v["autres_kwh"].map(|x| (x * 100.0).round())), (Some(0.81), None, Some(399.0)));
        v.insert("maison_kwh".into(), None);
        completer(&mut v, &e());
        assert_eq!(v["autres_kwh"], None);
    }

    #[test]
    fn cles_du_planificateur() {
        let o = json!({"jours": [{"jour": "2026-12-26", "energie": {"ecrete_estime_kwh": 1.5}}]});
        let q = json!({"notes": [{"jour": "2026-12-26", "serie": "conso", "prevue_kwh": 9.0}, {"jour": "2026-12-26", "serie": "pv", "prevue_kwh": 18.2, "reelle_kwh": 19.6, "quarts": 27}]});
        let v = du_planificateur("2026-12-26", &o, &q);
        assert_eq!((v["perdu_kwh"], v["note_prevu_kwh"], v["note_quarts"]), (Some(1.5), Some(18.2), Some(27.0)));
        assert!(du_planificateur("2026-12-25", &o, &q).values().all(Option::is_none));
    }

    #[test]
    fn echeances_de_la_nuit() {
        let h = |t: i64| local(t).format("%d %H:%M").to_string();
        let t0 = minuit(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()) * 1000;
        assert_eq!([0, 300_000, 3_600_000, 80_000_000].map(|d| h(echeance(t0 + d))), ["27 00:05", "27 01:00", "27 06:00", "28 00:05"]);
    }

    #[test]
    fn fichier_du_tableur() {
        let j = |jour: &str, complet, x| JourEnergie { jour: jour.into(), complet, valeurs: [("pv_kwh".to_string(), x)].into() };
        assert_eq!(csv(&[j("2026-12-26", true, Some(27.76)), j("2026-12-27", false, None)]), "\u{feff}jour;complet;pv_kwh\r\n2026-12-26;oui;27,760\r\n2026-12-27;non;\r\n");
    }
}
