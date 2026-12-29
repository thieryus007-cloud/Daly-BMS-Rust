//! Météo d'OpenWeatherMap (docs/dashboards/ecrans/14-meteo.md). La clé et la position restent ici : jamais dans le
//! journal, jamais vers une page. La clé est relue à chaque demande : la poser ne demande pas de redémarrage.

use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::config::Meteo;
use crate::horloge::maintenant_ms;
use crate::releves::Maison;

const CADENCE_S: u64 = 600;
const REPRISE_S: u64 = 120;
const SANS_CLE_S: u64 = 30;
const TROP_S: u64 = 3600;
/// La formule complète est redemandée chaque jour : l'abonnement peut avoir été pris entre-temps.
const JOUR_MS: i64 = 86_400_000;

enum Refus {
    Cle,
    Trop,
    Autre(String),
}

async fn lire(http: &reqwest::Client, c: &Meteo, chemin: &str, cle: &str) -> Result<Value, Refus> {
    // Un centième de degré, soit 1 km : assez pour la météo, sans donner l'adresse de la maison.
    let (la, lo) = (format!("{:.2}", c.latitude.unwrap_or_default()), format!("{:.2}", c.longitude.unwrap_or_default()));
    let q = [("lat", la.as_str()), ("lon", lo.as_str()), ("units", "metric"), ("lang", "fr"), ("exclude", "minutely"), ("appid", cle)];
    // `without_url` : l'adresse porte la clé.
    let dire = |e: reqwest::Error| Refus::Autre(e.without_url().to_string());
    let r = http.get(format!("{}{chemin}", c.source.trim_end_matches('/'))).query(&q).send().await.map_err(dire)?;
    match r.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Refus::Cle),
        StatusCode::TOO_MANY_REQUESTS => Err(Refus::Trop),
        s if !s.is_success() => Err(Refus::Autre(format!("réponse {s}"))),
        _ => r.json().await.map_err(dire),
    }
}

/// Formule complète, sinon gratuite. `refusee` : heure du dernier refus de la complète.
async fn demander(http: &reqwest::Client, c: &Meteo, cle: &str, refusee: &mut Option<i64>) -> Result<Value, Refus> {
    if refusee.is_none_or(|t| maintenant_ms() - t > JOUR_MS) {
        match lire(http, c, "/data/3.0/onecall", cle).await {
            Err(Refus::Cle) => *refusee = Some(maintenant_ms()),
            r => return r.map(|v| json!({"complet": v})),
        }
    }
    let (actuel, suite) = tokio::join!(lire(http, c, "/data/2.5/weather", cle), lire(http, c, "/data/2.5/forecast", cle));
    Ok(json!({"actuel": actuel?, "suite": suite?}))
}

pub async fn tenir(m: Arc<Maison>) {
    let c = &m.config.meteo;
    let http = match reqwest::Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build() {
        Ok(h) => h,
        Err(e) => return tracing::error!("météo hors service : {e}"),
    };
    let (mut refusee, mut avant, mut dit, mut su) = (None, String::new(), "", json!({}));
    loop {
        let cle = std::fs::read_to_string(&c.cle).map(|t| t.trim().to_string()).unwrap_or_default();
        if cle != avant {
            (refusee, avant) = (None, cle.clone());
        }
        let (etat, attente) = if cle.is_empty() {
            ("sans_cle", SANS_CLE_S)
        } else if c.latitude.is_none() || c.longitude.is_none() {
            ("sans_position", CADENCE_S)
        } else {
            match demander(&http, c, &cle, &mut refusee).await {
                Ok(v) => {
                    su = v;
                    su["recu_ts"] = maintenant_ms().into();
                    ("ok", CADENCE_S)
                }
                Err(Refus::Cle) => ("cle_refusee", CADENCE_S),
                Err(Refus::Trop) => ("muette", TROP_S),
                Err(Refus::Autre(e)) => {
                    tracing::debug!("OpenWeatherMap : {e}");
                    ("muette", REPRISE_S)
                }
            }
        };
        if etat != dit {
            tracing::info!("météo : {etat}{}", if etat == "ok" && refusee.is_some() { ", formule gratuite" } else { "" });
            dit = etat;
        }
        // Une demande manquée garde la dernière réponse ; son âge dit ce qu'elle vaut.
        su["etat"] = etat.into();
        m.recevoir("meteo", su.clone());
        m.publier("meteo");
        tokio::time::sleep(Duration::from_secs(attente)).await;
    }
}
