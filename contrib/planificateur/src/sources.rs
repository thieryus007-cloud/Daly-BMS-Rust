//! Sources lues : Open-Meteo (rayonnement au pas de 15 min prévu par plusieurs modèles, rayonnement
//! vu par satellite) et l'API PromQL de daly-bms-server (quarts d'heure réels, SOC).

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::NaiveDate;
use serde::Deserialize;

pub const QUART: i64 = 900;

/// Un quart d'heure de météo : moyennes sur les 15 minutes qui précèdent `ts` (fin du quart).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, Deserialize)]
pub struct PasMeteo {
    pub ts: i64,
    pub ghi: f64,
    pub dni: f64,
    pub dhi: f64,
    pub t2m: f64,
    /// Vent à 10 m (m/s).
    pub vent: f64,
}

/// Ciel prévu : moyenne des modèles, et rayonnement global de chacun (pour mesurer leur désaccord).
#[derive(Debug, Default)]
pub struct Ciel {
    pub pas: Vec<PasMeteo>,
    pub globaux: Vec<BTreeMap<i64, f64>>,
}

/// Un quart d'heure de rayonnement vu par satellite (W/m²) : global, direct normal, diffus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rayonnement {
    pub ts: i64,
    pub ghi: f64,
    pub dni: f64,
    pub dhi: f64,
}

pub struct Sources {
    client: reqwest::Client,
    historique: String,
    home_rules: String,
    meteo: String,
    modeles: Vec<String>,
    rayonnement: String,
    annee: String,
}

/// Colonnes d'une réponse d'Open-Meteo, `time` compris (secondes).
type Colonnes = BTreeMap<String, Vec<Option<f64>>>;

#[derive(Deserialize)]
struct ReponseMeteo {
    minutely_15: Option<Colonnes>,
    hourly: Option<Colonnes>,
    error: Option<bool>,
    reason: Option<String>,
}

const RAYONNEMENTS: [&str; 3] = ["shortwave_radiation", "direct_normal_irradiance", "diffuse_radiation"];

/// Erreur HTTP sans son URL : celle d'Open-Meteo contient la position du lieu, qui ne doit
/// apparaître ni dans le journal ni dans `derniere_erreur` (API, page Énergie, MCP).
fn sans_url(e: reqwest::Error) -> anyhow::Error {
    anyhow::Error::new(e.without_url())
}

impl Sources {
    pub fn new(c: &crate::config::Sources) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("santuario-planificateur/", env!("CARGO_PKG_VERSION")))
            .build()?;
        let modeles = if c.modeles.is_empty() { vec!["best_match".into()] } else { c.modeles.clone() };
        Ok(Self {
            client,
            historique: c.historique.trim_end_matches('/').into(),
            home_rules: c.home_rules.trim_end_matches('/').into(),
            meteo: c.meteo.clone(),
            modeles,
            rayonnement: c.rayonnement.clone(),
            annee: c.annee.clone(),
        })
    }

    /// Rayonnement et température, `passe` jours passés et `futur` jours prévus.
    pub async fn meteo(&self, latitude: f64, longitude: f64, passe: u32, futur: u32) -> anyhow::Result<Ciel> {
        let r = self
            .open_meteo(
                &self.meteo,
                &[
                    ("latitude", latitude.to_string()),
                    ("longitude", longitude.to_string()),
                    ("minutely_15", format!("{},temperature_2m,wind_speed_10m", RAYONNEMENTS.join(","))),
                    ("models", self.modeles.join(",")),
                    ("past_days", passe.to_string()),
                    ("forecast_days", futur.to_string()),
                    ("timeformat", "unixtime".into()),
                    ("wind_speed_unit", "ms".into()),
                ],
            )
            .await?;
        let m = r.minutely_15.ok_or_else(|| anyhow::anyhow!("Open-Meteo : pas de minutely_15"))?;
        Ok(depouiller(&m, &self.modeles))
    }

    /// Rayonnement vu par satellite du jour UTC `debut` au jour `fin`, par quart d'heure complet
    /// (retard d'une à deux heures sur l'instant présent). Vide sans source configurée.
    pub async fn rayonnement(&self, latitude: f64, longitude: f64, debut: NaiveDate, fin: NaiveDate) -> anyhow::Result<Vec<Rayonnement>> {
        if self.rayonnement.is_empty() {
            return Ok(Vec::new());
        }
        let r = self
            .open_meteo(
                &self.rayonnement,
                &[
                    ("latitude", latitude.to_string()),
                    ("longitude", longitude.to_string()),
                    ("hourly", RAYONNEMENTS.join(",")),
                    ("models", "satellite_radiation_seamless".into()),
                    ("temporal_resolution", "native".into()),
                    ("start_date", debut.to_string()),
                    ("end_date", fin.to_string()),
                    ("timeformat", "unixtime".into()),
                ],
            )
            .await?;
        let h = r.hourly.ok_or_else(|| anyhow::anyhow!("Open-Meteo : pas de rayonnement"))?;
        Ok(par_quart(&h))
    }

    /// Météo des jours UTC `debut` à `fin`, telle que prévue au plus près de chaque quart d'heure.
    pub async fn annee(&self, latitude: f64, longitude: f64, debut: NaiveDate, fin: NaiveDate) -> anyhow::Result<Vec<PasMeteo>> {
        let r = self
            .open_meteo(
                &self.annee,
                &[
                    ("latitude", latitude.to_string()),
                    ("longitude", longitude.to_string()),
                    ("minutely_15", format!("{},temperature_2m,wind_speed_10m", RAYONNEMENTS.join(","))),
                    ("start_date", debut.to_string()),
                    ("end_date", fin.to_string()),
                    ("timeformat", "unixtime".into()),
                    ("wind_speed_unit", "ms".into()),
                ],
            )
            .await?;
        let m = r.minutely_15.ok_or_else(|| anyhow::anyhow!("Open-Meteo : pas de minutely_15"))?;
        Ok(depouiller(&m, &["best_match".into()]).pas)
    }

    async fn open_meteo(&self, url: &str, demande: &[(&str, String)]) -> anyhow::Result<ReponseMeteo> {
        let r: ReponseMeteo = self
            .client
            .get(url)
            .query(demande)
            .send()
            .await
            .map_err(sans_url)?
            .error_for_status()
            .map_err(sans_url)?
            .json()
            .await
            .map_err(sans_url)?;
        if r.error == Some(true) {
            anyhow::bail!("Open-Meteo : {}", r.reason.unwrap_or_default());
        }
        Ok(r)
    }

    /// Moyennes par quart d'heure d'une somme d'expressions PromQL, sur [debut, fin] (fins de
    /// quart). Un quart d'heure n'est gardé que si toutes les expressions ont une valeur.
    pub async fn quarts(&self, expressions: &[String], debut: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, f64>> {
        let mut somme: BTreeMap<i64, (f64, usize)> = BTreeMap::new();
        for e in expressions {
            let q = format!("avg_over_time({e}[15m])");
            for (ts, v) in self.plage(&q, debut, fin).await? {
                let s = somme.entry(ts).or_insert((0.0, 0));
                s.0 += v;
                s.1 += 1;
            }
        }
        Ok(somme.into_iter().filter(|(_, (_, n))| *n == expressions.len()).map(|(t, (v, _))| (t, v)).collect())
    }

    async fn plage(&self, requete: &str, debut: i64, fin: i64) -> anyhow::Result<Vec<(i64, f64)>> {
        let mut series = self.series(requete, debut, fin, QUART).await?;
        if series.len() > 1 {
            anyhow::bail!("PromQL {requete} : {} séries (une seule attendue)", series.len());
        }
        Ok(series.pop().map(|s| s.1).unwrap_or_default())
    }

    /// Séries d'une expression PromQL : étiquettes et points, au pas donné.
    pub async fn series(&self, requete: &str, debut: i64, fin: i64, pas: i64) -> anyhow::Result<Vec<(serde_json::Value, Vec<(i64, f64)>)>> {
        let v: serde_json::Value = self
            .client
            .get(format!("{}/api/v1/query_range", self.historique))
            .query(&[("query", requete.to_string()), ("start", debut.to_string()), ("end", fin.to_string()), ("step", pas.to_string())])
            .send()
            .await
            .map_err(sans_url)?
            .error_for_status()
            .map_err(sans_url)?
            .json()
            .await
            .map_err(sans_url)?;
        if v["status"] != "success" {
            anyhow::bail!("PromQL {requete} : {}", v["error"]);
        }
        let point = |p: &serde_json::Value| {
            let ts = p[0].as_f64()? as i64;
            let x: f64 = p[1].as_str()?.parse().ok()?;
            x.is_finite().then_some((ts - ts.rem_euclid(pas), x))
        };
        let series = v["data"]["result"].as_array().into_iter().flatten();
        Ok(series.map(|s| (s["metric"].clone(), s["values"].as_array().into_iter().flatten().filter_map(point).collect())).collect())
    }

    /// Températures d'un capteur Matter, par quart d'heure, sur les `heures` passées.
    pub async fn temperatures(&self, noeud: u32, heures: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, f64>> {
        Ok(crate::pieces::par_quart(&self.releves(noeud, "temperature_c", heures).await?, fin))
    }

    /// Relevés bruts d'un appareil Matter, sur les `heures` passées.
    pub async fn releves(&self, noeud: u32, cle: &str, heures: i64) -> anyhow::Result<Vec<(i64, f64)>> {
        let v: serde_json::Value = self
            .client
            .get(format!("{}/api/v1/matter/nodes/{noeud}/history", self.historique))
            .query(&[("hours", heures.to_string())])
            .send()
            .await
            .map_err(sans_url)?
            .error_for_status()
            .map_err(sans_url)?
            .json()
            .await
            .map_err(sans_url)?;
        let points = v["series"][cle]["points"].as_array().into_iter().flatten();
        Ok(points.filter_map(|p| Some((p[0].as_i64()? / 1000, p[1].as_f64().filter(|x| x.is_finite())?))).collect())
    }

    /// Présence vue par un objet de home-rules depuis `debut` : chaque changement, du plus ancien au plus récent.
    pub async fn presence(&self, objet: &str, debut: i64, fin: i64) -> anyhow::Result<Vec<(i64, bool)>> {
        let v: serde_json::Value = self
            .client
            .get(format!("{}/api/historique", self.home_rules))
            .query(&[("objet", objet), ("cle", "occupied"), ("limite", "20000")])
            .query(&[("debut", debut * 1000), ("fin", fin * 1000)])
            .send()
            .await
            .map_err(sans_url)?
            .error_for_status()
            .map_err(sans_url)?
            .json()
            .await
            .map_err(sans_url)?;
        let mut l: Vec<(i64, bool)> = v["valeurs"].as_array().into_iter().flatten().filter_map(|x| Some((x["ts"].as_i64()? / 1000, x["valeur"].as_bool()?))).collect();
        l.sort_by_key(|x| x.0);
        Ok(l)
    }

    /// Valeur instantanée d'une expression PromQL.
    pub async fn instant(&self, requete: &str) -> anyhow::Result<Option<f64>> {
        let v: serde_json::Value = self
            .client
            .get(format!("{}/api/v1/query", self.historique))
            .query(&[("query", requete)])
            .send()
            .await
            .map_err(sans_url)?
            .error_for_status()
            .map_err(sans_url)?
            .json()
            .await
            .map_err(sans_url)?;
        Ok(v["data"]["result"][0]["value"][1].as_str().and_then(|s| s.parse::<f64>().ok()).filter(|x| x.is_finite()))
    }
}

fn valeur(c: &Colonnes, nom: &str, i: usize) -> Option<f64> {
    c.get(nom)?.get(i).copied().flatten()
}

/// Moyenne des modèles à chaque quart d'heure. Un modèle sans valeur (au bout de son horizon) n'y
/// compte pas ; température et vent viennent du premier modèle qui les donne.
fn depouiller(c: &Colonnes, modeles: &[String]) -> Ciel {
    // Un seul modèle : Open-Meteo ne met pas son nom dans celui des colonnes.
    let nom = |v: &str, m: &str| if modeles.len() == 1 { v.to_string() } else { format!("{v}_{m}") };
    let mut ciel = Ciel { pas: Vec::new(), globaux: vec![BTreeMap::new(); modeles.len()] };
    for (i, t) in c.get("time").into_iter().flatten().enumerate() {
        let Some(ts) = t.map(|x| x as i64).filter(|t| t % QUART == 0) else { continue };
        let mut somme = [0.0; 3];
        let mut n = 0.0;
        for (m, globaux) in modeles.iter().zip(&mut ciel.globaux) {
            let [Some(ghi), Some(dni), Some(dhi)] = RAYONNEMENTS.map(|v| valeur(c, &nom(v, m), i)) else { continue };
            for (s, x) in somme.iter_mut().zip([ghi, dni, dhi]) {
                *s += x;
            }
            n += 1.0;
            globaux.insert(ts, ghi);
        }
        let premier = |v: &str| modeles.iter().find_map(|m| valeur(c, &nom(v, m), i));
        let Some(t2m) = premier("temperature_2m").filter(|_| n > 0.0) else { continue };
        let [ghi, dni, dhi] = somme.map(|s| s / n);
        ciel.pas.push(PasMeteo { ts, ghi, dni, dhi, t2m, vent: premier("wind_speed_10m").unwrap_or(1.0) });
    }
    ciel
}

/// Ramène des moyennes au pas du satellite (10, 15 ou 30 min, datées de leur fin) à des quarts
/// d'heure ; seuls les quarts entièrement couverts sont gardés.
fn par_quart(c: &Colonnes) -> Vec<Rayonnement> {
    let temps: Vec<i64> = c.get("time").into_iter().flatten().map(|t| t.unwrap_or(0.0) as i64).collect();
    let Some(pas) = temps.windows(2).map(|w| w[1] - w[0]).min().filter(|p| *p > 0) else { return Vec::new() };
    let mut quarts: BTreeMap<i64, (i64, [f64; 3])> = BTreeMap::new();
    for (i, &t) in temps.iter().enumerate() {
        let [Some(ghi), Some(dni), Some(dhi)] = RAYONNEMENTS.map(|v| valeur(c, v, i)) else { continue };
        let mut debut = t - pas;
        while debut < t {
            let fin_quart = debut - debut.rem_euclid(QUART) + QUART;
            let fin = fin_quart.min(t);
            let q = quarts.entry(fin_quart).or_default();
            q.0 += fin - debut;
            for (s, x) in q.1.iter_mut().zip([ghi, dni, dhi]) {
                *s += x * (fin - debut) as f64 / QUART as f64;
            }
            debut = fin;
        }
    }
    quarts.into_iter().filter(|(_, (d, _))| *d == QUART).map(|(ts, (_, [ghi, dni, dhi]))| Rayonnement { ts, ghi, dni, dhi }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn erreur_sans_position() {
        let c = crate::config::Sources {
            historique: "http://127.0.0.1:1".into(),
            meteo: "http://127.0.0.1:1/v1/forecast".into(),
            rayonnement: "http://127.0.0.1:1/v1/archive".into(),
            ..Default::default()
        };
        let s = Sources::new(&c).unwrap();
        let j = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        for e in [s.meteo(12.3456, -7.6543, 1, 1).await.unwrap_err(), s.rayonnement(12.3456, -7.6543, j, j).await.unwrap_err()] {
            let e = e.to_string();
            assert!(!e.contains("12.3456") && !e.contains("7.6543") && !e.contains("127.0.0.1"), "{e}");
        }
        let e = s.instant("venus_shunt_soc_percent").await.unwrap_err().to_string();
        assert!(!e.contains("127.0.0.1"), "{e}");
    }

    fn colonnes(json: &str) -> Colonnes {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn un_seul_modele() {
        let c = colonnes(
            r#"{"time":[1798112700,1798113600],"shortwave_radiation":[347.0,null],
            "direct_normal_irradiance":[607.2,600.0],"diffuse_radiation":[113.0,110.0],
            "temperature_2m":[14.7,14.9],"wind_speed_10m":[0.2,null]}"#,
        );
        let p = depouiller(&c, &["best_match".into()]);
        assert_eq!(p.pas.len(), 1);
        assert_eq!(p.pas[0].ghi, 347.0);
    }

    #[test]
    fn moyenne_des_modeles() {
        let c = colonnes(
            r#"{"time":[900,1800,2700],
            "shortwave_radiation_a":[100.0,200.0,null],"direct_normal_irradiance_a":[10.0,20.0,null],"diffuse_radiation_a":[50.0,60.0,null],
            "temperature_2m_a":[5.0,null,null],"wind_speed_10m_a":[2.0,2.0,null],
            "shortwave_radiation_b":[300.0,null,null],"direct_normal_irradiance_b":[30.0,40.0,null],"diffuse_radiation_b":[70.0,80.0,null],
            "temperature_2m_b":[9.0,8.0,null],"wind_speed_10m_b":[4.0,4.0,null]}"#,
        );
        let p = depouiller(&c, &["a".into(), "b".into()]);
        assert_eq!(p.pas.len(), 2);
        assert_eq!(p.pas[0], PasMeteo { ts: 900, ghi: 200.0, dni: 20.0, dhi: 60.0, t2m: 5.0, vent: 2.0 });
        // Le modèle b n'a pas de rayonnement global à 1800 : il ne compte pas, sa température si.
        assert_eq!(p.pas[1], PasMeteo { ts: 1800, ghi: 200.0, dni: 20.0, dhi: 60.0, t2m: 8.0, vent: 2.0 });
        assert_eq!((p.globaux[0].len(), p.globaux[1].len()), (2, 1));
    }

    #[test]
    fn dix_minutes_en_quarts() {
        // Trois pas de 10 min : ]0, 600] = 100, ]600, 1200] = 200, ]1200, 1800] = 300, puis un trou.
        let c = colonnes(
            r#"{"time":[600,1200,1800,2400,3000],"shortwave_radiation":[100.0,200.0,300.0,null,500.0],
            "direct_normal_irradiance":[0.0,0.0,0.0,null,0.0],"diffuse_radiation":[100.0,200.0,300.0,null,500.0]}"#,
        );
        let q = par_quart(&c);
        assert_eq!(q.iter().map(|q| q.ts).collect::<Vec<_>>(), [900, 1800]);
        assert!((q[0].ghi - (100.0 * 600.0 + 200.0 * 300.0) / 900.0).abs() < 1e-9 && (q[1].ghi - (200.0 * 300.0 + 300.0 * 600.0) / 900.0).abs() < 1e-9);
        assert!(par_quart(&colonnes(r#"{"time":[]}"#)).is_empty());
    }
}
