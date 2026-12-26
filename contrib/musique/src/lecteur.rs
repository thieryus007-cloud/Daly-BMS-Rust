//! Lecture d'un titre local sur l'enceinte. Le premier `jouer` retient ce que l'enceinte faisait
//! (file, piste, position, volume) ; `restaurer` le remet.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;

use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Serialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::conversion::{gain_db, lisible, Cache, DUREE_MAX_MS};
use crate::scan::{Coeur, Partage};
use crate::sonos::{appeler, client, duree_ms, echapper, valeur};
use crate::stockage::Titre;

#[derive(Debug, Clone)]
struct Avant {
    adresse: String,
    donnees: String,
    piste: String,
    position: String,
    volume: String,
    jouait: bool,
}

pub struct Lecteur {
    client: reqwest::Client,
    hote: String,
    port: u16,
    volume_max: u8,
    cible: f64,
    cache: Cache,
    /// Fichiers offerts à l'enceinte : nom dans l'adresse → chemin.
    offerts: Mutex<HashMap<String, PathBuf>>,
    avant: tokio::sync::Mutex<Option<Avant>>,
}

#[derive(Debug, Serialize)]
pub struct Etat {
    pub etat: String,
    pub volume: u8,
    pub volume_max: u8,
    /// Titre de la bibliothèque en cours, s'il vient de ce service.
    pub titre: Option<Titre>,
    pub position_ms: i64,
    pub duree_ms: i64,
    /// Ce que l'enceinte jouait avant peut être remis.
    pub a_restaurer: bool,
}

/// Nom du fichier offert, si cette adresse vient de ce service.
fn nom_offert(adresse: &str) -> Option<&str> {
    let (_, nom) = adresse.split_once("/flux/")?;
    adresse.starts_with("http://").then_some(nom)
}

fn didl(t: &Titre, adresse: &str, mime: &str) -> String {
    let ligne = |n: &str, v: &Option<String>| v.as_ref().map(|v| format!("<{n}>{}</{n}>", echapper(v))).unwrap_or_default();
    format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\"><item id=\"{}\" parentID=\"-1\" restricted=\"true\">\
         <res protocolInfo=\"http-get:*:{mime}:*\">{}</res><dc:title>{}</dc:title>{}{}\
         <upnp:class>object.item.audioItem.musicTrack</upnp:class></item></DIDL-Lite>",
        t.id, echapper(adresse), echapper(&t.titre), ligne("dc:creator", &t.artiste), ligne("upnp:album", &t.album)
    )
}

impl Lecteur {
    pub fn nouveau(c: &crate::config::Config) -> anyhow::Result<Option<Self>> {
        let (Some(l), Some(s)) = (&c.lecteur, &c.sonos) else { return Ok(None) };
        let dossier = c.stockage.base.with_file_name("conversions");
        Ok(Some(Self {
            client: client()?,
            hote: s.adresse.clone(),
            port: l.ecoute_flux.rsplit(':').next().unwrap_or_default().parse()?,
            volume_max: l.volume_max,
            cible: l.cible_lufs,
            cache: Cache { dossier, max: l.cache_mo * 1_000_000 },
            offerts: Mutex::new(HashMap::new()),
            avant: tokio::sync::Mutex::new(None),
        }))
    }

    async fn av(&self, action: &str, args: &[(&str, &str)]) -> anyhow::Result<String> {
        let a: Vec<_> = [("InstanceID", "0")].into_iter().chain(args.iter().copied()).collect();
        appeler(&self.client, &self.hote, "/MediaRenderer/AVTransport/Control", "AVTransport", action, &a).await
    }

    async fn son(&self, action: &str, args: &[(&str, &str)]) -> anyhow::Result<String> {
        let a: Vec<_> = [("InstanceID", "0"), ("Channel", "Master")].into_iter().chain(args.iter().copied()).collect();
        appeler(&self.client, &self.hote, "/MediaRenderer/RenderingControl/Control", "RenderingControl", action, &a).await
    }

    async fn lire_volume(&self) -> anyhow::Result<u8> {
        let x = self.son("GetVolume", &[]).await?;
        Ok(valeur(&x, "CurrentVolume").unwrap_or_default().parse()?)
    }

    pub async fn volume(&self, v: u8) -> anyhow::Result<()> {
        anyhow::ensure!(v <= self.volume_max, "volume {v} au-dessus de la limite ({})", self.volume_max);
        self.son("SetVolume", &[("DesiredVolume", &v.to_string())]).await.map(drop)
    }

    pub async fn pause(&self) -> anyhow::Result<()> {
        self.av("Pause", &[]).await.map(drop)
    }

    pub async fn reprendre(&self) -> anyhow::Result<()> {
        self.av("Play", &[("Speed", "1")]).await.map(drop)
    }

    /// Prépare le titre (conversion au besoin) : nom offert et type.
    fn preparer(&self, c: &Coeur, t: &Titre) -> anyhow::Result<(String, &'static str)> {
        let (source, cle, empreinte) = c.base().emplacement(t.id)?.ok_or_else(|| anyhow::anyhow!("titre inconnu"))?;
        let d = c.config.dossiers.iter().find(|d| d.nom == source);
        let d = d.ok_or_else(|| anyhow::anyhow!("seuls les titres locaux sont lus pour l'instant"))?;
        let origine = d.chemin.join(cle);
        let gain = gain_db(t.lufs, t.pic_db, self.cible);
        let natif = lisible(&t.format, t.hz, t.bits, true);
        let (p, ext) = if natif && (gain.abs() < 0.5 || t.duree_ms > DUREE_MAX_MS) {
            (origine, t.format.clone())
        } else {
            anyhow::ensure!(t.duree_ms <= DUREE_MAX_MS, "titre trop long à convertir (20 min au plus)");
            let e = empreinte.ok_or_else(|| anyhow::anyhow!("son pas encore analysé"))?;
            (self.cache.obtenir(&origine, &e, gain)?, "flac".to_string())
        };
        std::fs::File::open(&p)?;
        let nom = format!("{}.{ext}", t.id);
        self.offerts.lock().unwrap_or_else(|e| e.into_inner()).insert(nom.clone(), p);
        Ok((nom, if ext == "mp3" { "audio/mpeg" } else { "audio/flac" }))
    }

    async fn photographier(&self) -> anyhow::Result<Avant> {
        let (m, p, t) = (self.av("GetMediaInfo", &[]).await?, self.av("GetPositionInfo", &[]).await?, self.av("GetTransportInfo", &[]).await?);
        let v = |x: &str, n: &str| valeur(x, n).unwrap_or_default();
        Ok(Avant {
            adresse: v(&m, "CurrentURI"),
            donnees: v(&m, "CurrentURIMetaData"),
            piste: v(&p, "Track"),
            position: v(&p, "RelTime"),
            volume: self.lire_volume().await?.to_string(),
            jouait: v(&t, "CurrentTransportState") == "PLAYING",
        })
    }

    pub async fn jouer(&self, c: Partage, id: i64, volume: Option<u8>, lecteur: std::sync::Arc<Self>) -> anyhow::Result<()> {
        anyhow::ensure!(volume.is_none_or(|v| v <= self.volume_max), "volume au-dessus de la limite ({})", self.volume_max);
        let (t, nom, mime) = tokio::task::spawn_blocking(move || {
            let t = c.base().un(id)?.ok_or_else(|| anyhow::anyhow!("titre inconnu"))?;
            let (nom, mime) = lecteur.preparer(&c, &t)?;
            anyhow::Ok((t, nom, mime))
        })
        .await??;
        // Adresse de cette machine vue de l'enceinte.
        let s = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
        s.connect((self.hote.as_str(), 1400)).await?;
        let adresse = format!("http://{}:{}/flux/{nom}", s.local_addr()?.ip(), self.port);

        let mut avant = self.avant.lock().await;
        let ici = self.photographier().await?;
        if nom_offert(&ici.adresse).is_none() {
            *avant = Some(ici.clone());
        }
        // Le volume d'abord : jamais de départ trop fort.
        let v = volume.unwrap_or_else(|| ici.volume.parse().unwrap_or(0).min(self.volume_max));
        self.volume(v).await?;
        self.av("SetAVTransportURI", &[("CurrentURI", &adresse), ("CurrentURIMetaData", &didl(&t, &adresse, mime))]).await?;
        self.reprendre().await
    }

    /// Remet ce que l'enceinte jouait avant le premier `jouer`.
    pub async fn restaurer(&self) -> anyhow::Result<()> {
        let mut garde = self.avant.lock().await;
        let a = garde.clone().ok_or_else(|| anyhow::anyhow!("rien à remettre"))?;
        self.av("SetAVTransportURI", &[("CurrentURI", &a.adresse), ("CurrentURIMetaData", &a.donnees)]).await?;
        if a.adresse.starts_with("x-rincon-queue:") {
            self.av("Seek", &[("Unit", "TRACK_NR"), ("Target", &a.piste)]).await?;
            // Position perdue si le service ne sait pas s'y placer : la piste reprend au début.
            if let Err(e) = self.av("Seek", &[("Unit", "REL_TIME"), ("Target", &a.position)]).await {
                tracing::warn!("position non remise : {e:#}");
            }
        }
        self.son("SetVolume", &[("DesiredVolume", &a.volume)]).await?;
        if a.jouait {
            self.reprendre().await?;
        }
        *garde = None;
        Ok(())
    }

    pub async fn etat(&self, c: &Coeur) -> anyhow::Result<Etat> {
        let (p, t) = (self.av("GetPositionInfo", &[]).await?, self.av("GetTransportInfo", &[]).await?);
        let v = |x: &str, n: &str| valeur(x, n).unwrap_or_default();
        let adresse = v(&p, "TrackURI");
        let id = nom_offert(&adresse).and_then(|n| n.split('.').next()?.parse().ok());
        let titre = match id {
            Some(id) => c.base().un(id)?,
            None => None,
        };
        Ok(Etat {
            etat: match v(&t, "CurrentTransportState").as_str() {
                "PLAYING" => "lecture",
                "PAUSED_PLAYBACK" => "pause",
                "TRANSITIONING" => "chargement",
                _ => "arrêt",
            }
            .into(),
            volume: self.lire_volume().await?,
            volume_max: self.volume_max,
            titre,
            position_ms: duree_ms(&v(&p, "RelTime")).unwrap_or(0),
            duree_ms: duree_ms(&v(&p, "TrackDuration")).unwrap_or(0),
            a_restaurer: self.avant.lock().await.is_some(),
        })
    }
}

type Service = std::sync::Arc<Lecteur>;

async fn flux(
    State(l): State<Service>, ConnectInfo(de): ConnectInfo<std::net::SocketAddr>, Path(nom): Path<String>, r: Request,
) -> Response {
    // Seule l'enceinte est servie.
    if l.hote.parse::<IpAddr>().is_ok_and(|h| h != de.ip().to_canonical()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let p = l.offerts.lock().unwrap_or_else(|e| e.into_inner()).get(&nom).cloned();
    let Some(p) = p else { return StatusCode::NOT_FOUND.into_response() };
    tracing::info!("flux {nom} : {} {:?}", r.method(), r.headers().get("range"));
    ServeFile::new(p).oneshot(r).await.into_response()
}

pub fn routeur_flux(l: Service) -> Router {
    Router::new().route("/flux/{nom}", get(flux)).with_state(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses_de_ce_service() {
        assert_eq!(nom_offert("http://h:8098/flux/12.flac"), Some("12.flac"));
        assert_eq!(nom_offert("x-rincon-queue:R#0"), None);
    }
}
