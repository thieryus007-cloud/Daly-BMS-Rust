//! Enceinte : le flux du service de musique, suivi seulement tant qu'une page l'affiche, et les pochettes.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};
use tokio::time::Instant;

use crate::amont::Source;
use crate::releves::Maison;
use crate::web::{erreur, Erreur};

const FLUX: &str = "/musique/api/v1/musique/lecteur/direct";
/// Une page qui change d'écran revient souvent aussitôt : le flux l'attend un peu.
const GRACE: Duration = Duration::from_secs(5);
/// Le service envoie un signe de vie toutes les 15 s.
const SILENCE: Duration = Duration::from_secs(45);
const POCHETTE_MAX: u64 = 4 << 20;

/// Premier événement complet du tampon : son genre et ses données. Un signe de vie n'en a pas.
fn prendre(tampon: &mut Vec<u8>) -> Option<(String, String)> {
    let fin = tampon.windows(2).position(|w| w == b"\n\n")?;
    let bloc: Vec<u8> = tampon.drain(..fin + 2).collect();
    let (mut genre, mut donnees) = (String::from("message"), String::new());
    for l in String::from_utf8_lossy(&bloc).lines() {
        match l.split_once(':').map(|(k, v)| (k, v.strip_prefix(' ').unwrap_or(v))) {
            Some(("event", v)) => genre = v.into(),
            Some(("data", v)) => donnees.push_str(v),
            _ => {}
        }
    }
    Some((genre, donnees))
}

/// Relaie les changements jusqu'à ce que plus aucune page ne les regarde. Rend ce qui l'a interrompu.
async fn relayer(m: &Maison) -> Result<(), String> {
    let mut flux = m.amont.ouvrir(Source::HomeRules, FLUX).await?;
    let (mut tampon, mut vu, mut recu) = (Vec::new(), Instant::now(), Instant::now());
    loop {
        tokio::select! {
            morceau = flux.chunk() => {
                tampon.extend_from_slice(&morceau.map_err(|_| "flux coupé")?.ok_or("flux terminé")?);
                recu = Instant::now();
                while let Some((genre, donnees)) = prendre(&mut tampon) {
                    match serde_json::from_str::<Value>(&donnees) {
                        Ok(j) if genre == "message" => m.recevoir("lecteur", j),
                        // L'enceinte ne répond plus au service de musique.
                        _ if genre == "panne" => m.recevoir("lecteur", json!({})),
                        _ => {}
                    }
                }
            }
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        if m.magasin.affiche("musique") {
            vu = Instant::now();
        } else if vu.elapsed() > GRACE {
            return Ok(());
        }
        if recu.elapsed() > SILENCE {
            return Err("flux silencieux".into());
        }
    }
}

pub async fn tenir(m: Arc<Maison>) {
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if m.magasin.affiche("musique") {
            if let Err(e) = relayer(&m).await {
                tracing::debug!("lecteur : {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Pochette d'un titre, relayée ; la page la garde une heure.
pub async fn pochette(State(m): State<Arc<Maison>>, Path(id): Path<i64>) -> Result<Response, Erreur> {
    let absente = || erreur(StatusCode::NOT_FOUND, "Ce titre n'a pas de pochette.");
    let r = m.amont.ouvrir(Source::HomeRules, &format!("/musique/api/v1/musique/titres/{id}/pochette")).await.map_err(|_| absente())?;
    let genre = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).filter(|t| t.starts_with("image/")).ok_or_else(absente)?.to_string();
    if r.content_length().is_none_or(|n| n > POCHETTE_MAX) {
        return Err(absente());
    }
    let image = r.bytes().await.map_err(|_| absente())?;
    Ok(([(header::CONTENT_TYPE, genre), (header::CACHE_CONTROL, "private, max-age=3600".into())], image).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evenements_du_flux() {
        let mut t = b"data: {\"etat\":\"pause\"}\n\n: \n\nevent: panne\ndata: injoi".to_vec();
        assert_eq!(prendre(&mut t).unwrap(), ("message".into(), "{\"etat\":\"pause\"}".into()));
        assert_eq!(prendre(&mut t).unwrap(), ("message".into(), String::new()), "signe de vie");
        assert!(prendre(&mut t).is_none(), "événement incomplet");
        t.extend_from_slice(b"gnable\n\n");
        assert_eq!((prendre(&mut t).unwrap(), t.len()), (("panne".into(), "injoignable".into()), 0));
    }
}
