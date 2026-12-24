//! Sources lues : Open-Meteo (rayonnement au pas de 15 min, passé et prévu) et l'API PromQL
//! de daly-bms-server (quarts d'heure réels, SOC).

use std::collections::BTreeMap;
use std::time::Duration;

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

pub struct Sources {
    client: reqwest::Client,
    historique: String,
    meteo: String,
}

#[derive(Deserialize)]
struct ReponseMeteo {
    minutely_15: Option<Minutely>,
    error: Option<bool>,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct Minutely {
    time: Vec<i64>,
    shortwave_radiation: Vec<Option<f64>>,
    direct_normal_irradiance: Vec<Option<f64>>,
    diffuse_radiation: Vec<Option<f64>>,
    temperature_2m: Vec<Option<f64>>,
    wind_speed_10m: Vec<Option<f64>>,
}

/// Erreur HTTP sans son URL : celle d'Open-Meteo contient la position du lieu, qui ne doit
/// apparaître ni dans le journal ni dans `derniere_erreur` (API, page Énergie, MCP).
fn sans_url(e: reqwest::Error) -> anyhow::Error {
    anyhow::Error::new(e.without_url())
}

impl Sources {
    pub fn new(historique: &str, meteo: &str) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("santuario-planificateur/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self { client, historique: historique.trim_end_matches('/').into(), meteo: meteo.into() })
    }

    /// Rayonnement et température, `passe` jours passés et `futur` jours prévus.
    pub async fn meteo(&self, latitude: f64, longitude: f64, passe: u32, futur: u32) -> anyhow::Result<Vec<PasMeteo>> {
        let r: ReponseMeteo = self
            .client
            .get(&self.meteo)
            .query(&[
                ("latitude", latitude.to_string()),
                ("longitude", longitude.to_string()),
                ("minutely_15", "shortwave_radiation,direct_normal_irradiance,diffuse_radiation,temperature_2m,wind_speed_10m".into()),
                ("past_days", passe.to_string()),
                ("forecast_days", futur.to_string()),
                ("timeformat", "unixtime".into()),
                ("wind_speed_unit", "ms".into()),
            ])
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
        let m = r.minutely_15.ok_or_else(|| anyhow::anyhow!("Open-Meteo : pas de minutely_15"))?;
        Ok(depouiller(&m))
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
        let v: serde_json::Value = self
            .client
            .get(format!("{}/api/v1/query_range", self.historique))
            .query(&[("query", requete.to_string()), ("start", debut.to_string()), ("end", fin.to_string()), ("step", QUART.to_string())])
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
        let series = v["data"]["result"].as_array().cloned().unwrap_or_default();
        if series.len() > 1 {
            anyhow::bail!("PromQL {requete} : {} séries (une seule attendue)", series.len());
        }
        Ok(series
            .first()
            .and_then(|s| s["values"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let ts = p[0].as_f64()? as i64;
                let x: f64 = p[1].as_str()?.parse().ok()?;
                x.is_finite().then_some((ts - ts.rem_euclid(QUART), x))
            })
            .collect())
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

fn depouiller(m: &Minutely) -> Vec<PasMeteo> {
    let n = m.time.len();
    let ok = |v: &Vec<Option<f64>>, i: usize| v.get(i).copied().flatten();
    (0..n)
        .filter_map(|i| {
            Some(PasMeteo {
                ts: m.time[i],
                ghi: ok(&m.shortwave_radiation, i)?,
                dni: ok(&m.direct_normal_irradiance, i)?,
                dhi: ok(&m.diffuse_radiation, i)?,
                t2m: ok(&m.temperature_2m, i)?,
                vent: ok(&m.wind_speed_10m, i).unwrap_or(1.0),
            })
        })
        .filter(|p| p.ts % QUART == 0)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn erreur_sans_position() {
        let s = Sources::new("http://127.0.0.1:1", "http://127.0.0.1:1/v1/forecast").unwrap();
        let e = s.meteo(12.3456, -7.6543, 1, 1).await.unwrap_err().to_string();
        assert!(!e.contains("12.3456") && !e.contains("7.6543") && !e.contains("127.0.0.1"), "{e}");
        let e = s.instant("venus_shunt_soc_percent").await.unwrap_err().to_string();
        assert!(!e.contains("127.0.0.1"), "{e}");
    }

    #[test]
    fn reponse_open_meteo() {
        let r: ReponseMeteo = serde_json::from_str(
            r#"{"minutely_15":{"time":[1798112700,1798113600],"shortwave_radiation":[347.0,null],
            "direct_normal_irradiance":[607.2,600.0],"diffuse_radiation":[113.0,110.0],
            "temperature_2m":[14.7,14.9],"wind_speed_10m":[0.2,null]}}"#,
        )
        .unwrap();
        let p = depouiller(&r.minutely_15.unwrap());
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].ghi, 347.0);
    }
}
