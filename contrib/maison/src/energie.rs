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
        ("eau_kwh", format!("increase(tasmota_energy_total_kwh{{id=\"{}\"}}[{d}s])", e.eau), 1.0),
        ("clim_kwh", format!("increase(tasmota_energy_total_kwh{{id=\"{}\"}}[{d}s])", e.clim), 1.0),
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
    r.extend(e.departs.iter().map(|i| (format!("obj:tasmota:{i}_kwh"), format!("increase(tasmota_energy_total_kwh{{id=\"{i}\"}}[{d}s])"), 1.0)));
    r
}

/// kWh entre `debut` et la fin de la liste, d'après un compteur cumulé ; une baisse est une remise à zéro.
fn hausse(valeurs: &Value, debut_ms: i64) -> Option<f64> {
    let mut v: Vec<(i64, f64)> = valeurs.as_array()?.iter().filter_map(|x| Some((x["ts"].as_i64()?, x["valeur"].as_f64()?))).collect();
    v.sort_by_key(|x| x.0);
    let mut prec = v.iter().rev().find(|x| x.0 <= debut_ms).or(v.first())?.1;
    let mut total = 0.0;
    for (_, x) in v.into_iter().filter(|x| x.0 > debut_ms) {
        total += if x >= prec { x - prec } else { x };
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

/// Mesures de `[debut, fin[` (secondes Unix), sans les clés tardives. Un échec réseau rend une erreur : rien
/// d'incomplet n'est enregistré.
async fn mesurer(a: &Amont, e: &Energie, debut: i64, fin: i64) -> Result<Valeurs, String> {
    let r = requetes(fin - debut, e);
    let mut v: Valeurs = stream::iter(r).map(|(k, q, f)| async move { Ok::<_, String>((k, promql(a, &q, fin).await?.map(|x| x * f))) }).buffer_unordered(4).try_collect().await?;
    for n in &e.prises {
        // Un compteur qui ne bouge pas ne publie pas : sa dernière valeur peut être loin avant minuit.
        let h = a.lire(Source::HomeRules, &format!("/api/historique?objet=matter:{n}&cle=energy_kwh&debut={}&fin={}&limite=20000", (debut - 86_400) * 1000, fin * 1000)).await?;
        v.insert(format!("obj:matter:{n}_kwh"), hausse(&h["valeurs"], debut * 1000));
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
        assert_eq!(q("obj:tasmota:3_kwh").0, "increase(tasmota_energy_total_kwh{id=\"3\"}[86400s])");
        assert_eq!(q("champ:273_kwh").0, "max_over_time(venus_mppt_yield_today_kwh{instance=\"273\"}[86400s])");
        assert_eq!(requetes(23 * 3600, &e())[1].2, 0.023, "jour de 23 h");
        assert_eq!(r.len(), 14 + 5 + 8);
    }

    #[test]
    fn compteur_cumule() {
        let l = json!([{"ts": 40, "valeur": 0.2}, {"ts": 30, "valeur": 5.3}, {"ts": 20, "valeur": null}, {"ts": 10, "valeur": 5.0}, {"ts": 5, "valeur": 4.0}]);
        assert_eq!(hausse(&l, 12).map(|x| (x * 10.0).round()), Some(5.0), "0,3 puis 0,2 après remise à zéro");
        assert_eq!(hausse(&l, 1).map(|x| (x * 10.0).round()), Some(15.0), "rien avant : la première valeur sert de départ");
        assert_eq!((hausse(&json!([]), 1), hausse(&json!([{"ts": 1, "valeur": 3.0}]), 5)), (None, Some(0.0)));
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
