//! Commande de l'enceinte. Les titres passent par la file de l'enceinte elle-même : elle est
//! visible dans l'application Sonos et continue sans ce service. Ce module n'y fait que des
//! ajouts et des retraits demandés ; `jouer` insère après la piste en cours et ne vide jamais la
//! file. Le premier `jouer` retient la piste, la position et le volume ; `restaurer` les remet.

use std::collections::HashSet;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::Router;
use serde::{Deserialize, Serialize};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::conversion::{gain_album_db, gain_db, lisible, tel_quel, type_son, Cache, Voisins, DUREE_MAX_MS};
use crate::scan::Partage;
use crate::sonos::{self, appeler, client, duree_ms, echapper, valeur};
use crate::stockage::{Piste, Stockage, Titre};

/// Titres par appel d'ajout (limite connue de l'enceinte).
const LOT: usize = 16;
/// Titres ajoutés au plus en une demande.
pub const AJOUT_MAX: usize = 1000;

#[derive(Debug, Clone)]
pub(crate) struct Avant {
    adresse: String,
    donnees: String,
    piste: usize,
    adresse_piste: String,
    position: String,
    pub(crate) volume: String,
    pub(crate) jouait: bool,
}

pub struct Lecteur {
    client: reqwest::Client,
    hote: String,
    port: u16,
    pub(crate) volume_max: u8,
    cible: f64,
    cache: Cache,
    coeur: Partage,
    /// Adresses lancées par `jouer`, à ne pas confondre avec la lecture d'avant.
    lances: Mutex<HashSet<String>>,
    /// Compteur des changements annoncés par l'enceinte.
    changements: tokio::sync::watch::Sender<u64>,
    /// Pochettes demandées à l'enceinte en même temps, et titres qui n'en ont pas.
    images: tokio::sync::Semaphore,
    sans_image: Mutex<HashSet<i64>>,
    /// Verrou des commandes : une seule modifie la file à la fois.
    pub(crate) avant: tokio::sync::Mutex<Option<Avant>>,
    /// Numéro de la variation progressive du volume en cours : une autre valeur l'abandonne.
    pub(crate) fondu: std::sync::atomic::AtomicU64,
    /// Panne du dernier ordre d'automatisme.
    erreur_ordre: Mutex<Option<String>>,
    /// Compte les « jouer » : le dernier arrête l'ajout en cours.
    tour: AtomicU64,
    pub(crate) voix: crate::annonce::Voix,
    /// Tenu pendant une annonce : la variation progressive du volume attend.
    pub(crate) annonce: tokio::sync::Mutex<()>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repetition {
    #[default]
    Non,
    /// Toute la file.
    Tout,
    Titre,
}

/// Modes de lecture de l'enceinte : (aléatoire, répétition) et leur nom UPnP.
const MODES: [(bool, Repetition, &str); 6] = [
    (false, Repetition::Non, "NORMAL"),
    (false, Repetition::Tout, "REPEAT_ALL"),
    (false, Repetition::Titre, "REPEAT_ONE"),
    (true, Repetition::Non, "SHUFFLE_NOREPEAT"),
    (true, Repetition::Tout, "SHUFFLE"),
    (true, Repetition::Titre, "SHUFFLE_REPEAT_ONE"),
];

fn lire_mode(nom: &str) -> (bool, Repetition) {
    MODES.iter().find(|m| m.2 == nom).map_or((false, Repetition::Non), |m| (m.0, m.1))
}

#[derive(Debug, Serialize)]
pub struct Etat {
    pub etat: String,
    pub volume: u8,
    pub volume_max: u8,
    /// Titre de la bibliothèque en cours, s'il y est.
    pub titre: Option<Titre>,
    /// Nom donné par l'enceinte, pour un titre hors de la bibliothèque.
    pub autre: Option<String>,
    /// Rang dans la file (à partir de 1) ; absent si l'enceinte joue autre chose.
    pub piste: Option<usize>,
    pub position_ms: i64,
    pub duree_ms: i64,
    pub a_restaurer: bool,
    pub aleatoire: bool,
    pub repetition: Repetition,
    /// Panne du dernier ordre d'automatisme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub erreur_ordre: Option<String>,
    #[serde(skip)]
    pub adresse: String,
}

#[derive(Debug, Serialize)]
pub struct ElementFile {
    pub piste: usize,
    /// À renvoyer avec le rang pour agir dessus : la file a pu changer entre-temps.
    pub adresse: String,
    pub id: Option<i64>,
    pub titre: String,
    pub artiste: Option<String>,
    pub duree_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ou {
    /// Après la piste en cours, et la lancer.
    Maintenant,
    /// Après la piste en cours.
    Ensuite,
    Fin,
}

/// Nom du fichier offert, si cette adresse vient de ce service.
fn nom_offert(adresse: &str) -> Option<&str> {
    let (_, nom) = adresse.split_once("/flux/")?;
    adresse.starts_with("http://").then_some(nom)
}

/// `12.flac` : titre seul ; `12-album.flac` : titre enchaîné à ses voisins d'album.
fn lire_nom(nom: &str) -> Option<(i64, bool)> {
    let n = nom.split_once('.')?.0;
    let (id, album) = n.strip_suffix("-album").map_or((n, false), |x| (x, true));
    Some((id.parse().ok()?, album))
}

/// Titre de la bibliothèque désigné par une adresse de la file.
fn retrouver(b: &Stockage, adresse: &str) -> anyhow::Result<Option<i64>> {
    if let Some(id) = nom_offert(adresse).and_then(lire_nom).map(|n| n.0) {
        return Ok(Some(id));
    }
    match sonos::id_youtube(adresse) {
        Some(cle) => b.id_de("youtube", &cle),
        None => Ok(None),
    }
}

fn duree_upnp(ms: i64) -> String {
    let s = (ms + 500) / 1000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Fiche d'un titre pour l'enceinte. `compte` : descripteur du service pour YouTube Music.
fn didl(t: &Titre, id: &str, res: Option<(&str, &str)>, compte: Option<&str>) -> String {
    let ligne = |n: &str, v: &Option<String>| v.as_ref().map(|v| format!("<{n}>{}</{n}>", echapper(v))).unwrap_or_default();
    let res = res.map(|(adresse, mime)| {
        format!("<res protocolInfo=\"http-get:*:{mime}:*\" duration=\"{}\">{}</res>", duree_upnp(t.duree_ms), echapper(adresse))
    });
    let compte = compte.map(|c| {
        format!("<desc id=\"cdudn\" nameSpace=\"urn:schemas-rinconnetworks-com:metadata-1-0/\">{}</desc>", echapper(c))
    });
    format!(
        "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns:r=\"urn:schemas-rinconnetworks-com:metadata-1-0/\" xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\">\
         <item id=\"{}\" parentID=\"-1\" restricted=\"true\">{}<dc:title>{}</dc:title>{}{}\
         <upnp:class>object.item.audioItem.musicTrack</upnp:class>{}</item></DIDL-Lite>",
        echapper(id), res.unwrap_or_default(), echapper(&t.titre), ligne("dc:creator", &t.artiste),
        ligne("upnp:album", &t.album), compte.unwrap_or_default()
    )
}

impl Lecteur {
    pub fn nouveau(coeur: Partage) -> anyhow::Result<Option<Self>> {
        let c = &coeur.config;
        let (Some(l), Some(s)) = (&c.lecteur, &c.sonos) else { return Ok(None) };
        let dossier = c.stockage.base.with_file_name("conversions");
        Ok(Some(Self {
            client: client()?,
            hote: s.adresse.clone(),
            port: l.ecoute_flux.rsplit(':').next().unwrap_or_default().parse()?,
            volume_max: l.volume_max,
            cible: l.cible_lufs,
            cache: Cache { dossier, max: l.cache_mo * 1_000_000, tour: Mutex::new(()) },
            lances: Mutex::new(HashSet::new()),
            changements: tokio::sync::watch::Sender::new(0),
            images: tokio::sync::Semaphore::new(4),
            sans_image: Mutex::new(HashSet::new()),
            avant: tokio::sync::Mutex::new(None),
            fondu: Default::default(),
            erreur_ordre: Mutex::new(None),
            tour: AtomicU64::new(0),
            voix: crate::annonce::Voix::nouvelle(&c.annonces, c.stockage.base.with_file_name("annonces"), l.cible_lufs),
            annonce: Default::default(),
            coeur: coeur.clone(),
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

    pub(crate) async fn lire_volume(&self) -> anyhow::Result<u8> {
        let x = self.son("GetVolume", &[]).await?;
        Ok(valeur(&x, "CurrentVolume").unwrap_or_default().parse()?)
    }

    fn verifier_volume(&self, v: u8) -> anyhow::Result<()> {
        anyhow::ensure!(v <= self.volume_max, "volume {v} au-dessus de la limite ({})", self.volume_max);
        Ok(())
    }

    pub async fn volume(&self, v: u8) -> anyhow::Result<()> {
        self.verifier_volume(v)?;
        self.son("SetVolume", &[("DesiredVolume", &v.to_string())]).await.map(drop)
    }

    /// La musique joue-t-elle ?
    pub(crate) async fn joue(&self) -> anyhow::Result<bool> {
        let x = self.av("GetTransportInfo", &[]).await?;
        Ok(matches!(valeur(&x, "CurrentTransportState").as_deref(), Some("PLAYING" | "TRANSITIONING")))
    }

    /// Résultat d'un ordre d'automatisme, montré dans l'état.
    pub(crate) fn noter_ordre(&self, e: Option<anyhow::Error>) {
        *self.erreur_ordre.lock().unwrap_or_else(|e| e.into_inner()) = e.map(|e| format!("{e:#}"));
        self.changements.send_modify(|n| *n += 1);
    }

    pub async fn pause(&self) -> anyhow::Result<()> {
        self.av("Pause", &[]).await.map(drop)
    }

    pub async fn reprendre(&self) -> anyhow::Result<()> {
        self.av("Play", &[("Speed", "1")]).await.map(drop)
    }

    pub async fn suivant(&self) -> anyhow::Result<()> {
        self.av("Next", &[]).await.map(drop)
    }

    /// Se place dans le titre en cours.
    pub async fn placer(&self, ms: i64) -> anyhow::Result<()> {
        anyhow::ensure!((0..86_400_000).contains(&ms), "position hors du titre");
        self.av("Seek", &[("Unit", "REL_TIME"), ("Target", &duree_upnp(ms))]).await.map(drop)
    }

    pub async fn mode(&self, aleatoire: bool, repetition: Repetition) -> anyhow::Result<()> {
        let nom = MODES.iter().find(|m| (m.0, m.1) == (aleatoire, repetition)).map_or("NORMAL", |m| m.2);
        self.av("SetPlayMode", &[("NewPlayMode", nom)]).await.map(drop)
    }

    pub async fn precedent(&self) -> anyhow::Result<()> {
        self.av("Previous", &[]).await.map(drop)
    }

    /// Format sous lequel un titre local est envoyé, et gain ; `None` : fichier tel quel. En
    /// album, le gain est commun.
    fn envoi(&self, t: &Titre, album: Option<&[Piste]>) -> anyhow::Result<(&'static str, Option<f64>)> {
        let gain = match album {
            Some(p) => {
                let duree = |p: &Piste| p.trames.unwrap_or(0) as f64 / p.hz.unwrap_or(48_000).max(1) as f64;
                gain_album_db(&p.iter().map(|p| (p.lufs, p.pic_db, duree(p))).collect::<Vec<_>>(), self.cible)
            }
            None => gain_db(t.lufs, t.pic_db, self.cible),
        };
        if let Some(ext) = tel_quel(&t.format, lisible(&t.format, t.hz, t.bits, true), t.duree_ms, gain, album.is_some()) {
            return Ok((ext, None));
        }
        anyhow::ensure!(t.duree_ms <= DUREE_MAX_MS, "« {} » : trop long à convertir (20 min au plus)", t.titre);
        anyhow::ensure!(t.analyse, "« {} » : son pas encore analysé", t.titre);
        Ok(("flac", Some(gain)))
    }

    /// Remplace chaque titre par la meilleure copie de son morceau, si elle peut être envoyée.
    pub fn preferer(&self, ids: &[i64]) -> anyhow::Result<Vec<i64>> {
        let b = self.coeur.base();
        ids.iter()
            .map(|&id| {
                let Some(joue) = b.un(id)?.map(|t| t.joue).filter(|j| *j != id) else { return Ok(id) };
                let bon = b.un(joue)?.is_some_and(|t| t.source == "youtube" || self.envoi(&t, None).is_ok());
                Ok(if bon { joue } else { id })
            })
            .collect()
    }

    fn chemin(&self, source: &str, cle: &str) -> anyhow::Result<PathBuf> {
        let d = self.coeur.config.dossiers.iter().find(|d| d.nom == source);
        Ok(d.ok_or_else(|| anyhow::anyhow!("dossier {source} non configuré"))?.chemin.join(cle))
    }

    /// Fichier à envoyer pour un titre local, converti au besoin. Bloquant.
    fn fichier(&self, id: i64, album: bool) -> anyhow::Result<PathBuf> {
        let (t, place, pistes) = {
            let b = self.coeur.base();
            (b.un(id)?, b.emplacement(id)?, if album { b.pistes_album(id)? } else { vec![] })
        };
        let (Some(t), Some((source, cle, empreinte))) = (t, place) else { anyhow::bail!("titre local inconnu") };
        let origine = self.chemin(&source, &cle)?;
        let Some(g) = self.envoi(&t, album.then_some(&pistes[..]))?.1 else { return Ok(origine) };
        let e = empreinte.ok_or_else(|| anyhow::anyhow!("« {} » : son illisible", t.titre))?;
        let Some(k) = pistes.iter().position(|p| p.id == id) else {
            return self.cache.obtenir(&origine, &e, g, &Voisins::default());
        };
        let voisin = |p: Option<&Piste>| p.map(|p| self.chemin(&p.source, &p.cle)).transpose();
        let (avant, apres) = (k.checked_sub(1).map(|i| &pistes[i]), pistes.get(k + 1));
        let v = Voisins {
            avant: voisin(avant)?,
            apres: voisin(apres)?,
            debut: pistes[..k].iter().map(|p| p.trames.unwrap_or(0) as u64).sum(),
        };
        let son = |p: Option<&Piste>| p.and_then(|p| p.empreinte.clone()).unwrap_or_default();
        let cle = blake3::hash(format!("{e}|{}|{}|{}", son(avant), son(apres), v.debut).as_bytes()).to_hex();
        self.cache.obtenir(&origine, &format!("{cle}-album"), g, &v)
    }

    /// Piste qui suit celle-ci dans son album.
    fn suivante(&self, id: i64) -> Option<i64> {
        let pistes = self.coeur.base().pistes_album(id).ok()?;
        let k = pistes.iter().position(|p| p.id == id)?;
        Some(pistes.get(k + 1)?.id)
    }

    /// Adresse de base de cette machine, vue de l'enceinte.
    pub(crate) async fn base_flux(&self) -> anyhow::Result<String> {
        let s = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
        s.connect((self.hote.as_str(), 1400)).await?;
        Ok(format!("http://{}:{}/flux", s.local_addr()?.ip(), self.port))
    }

    /// Adresse et fiche de chaque titre pour la file.
    async fn fiches(&self, ids: &[i64], album: bool) -> anyhow::Result<Vec<(String, String)>> {
        let titres = {
            let b = self.coeur.base();
            ids.iter()
                .map(|id| Ok((b.un(*id)?, b.adresse(*id)?)))
                .map(|r: anyhow::Result<_>| match r? {
                    (Some(t), Some(a)) => Ok((t, a)),
                    _ => Err(anyhow::anyhow!("titre inconnu")),
                })
                .collect::<anyhow::Result<Vec<_>>>()?
        };
        let compte = if titres.iter().any(|(t, _)| t.source == "youtube") {
            let c = sonos::compte_youtube(&self.client, &self.hote).await?;
            Some(c.ok_or_else(|| anyhow::anyhow!("aucun favori YouTube Music dans l'application Sonos : le compte y est lu"))?)
        } else {
            None
        };
        let base = self.base_flux().await?;
        titres
            .iter()
            .map(|(t, (_, cle, service))| {
                if t.source == "youtube" {
                    let a = service.clone().ok_or_else(|| anyhow::anyhow!("« {} » sans adresse", t.titre))?;
                    return Ok((a, didl(t, &format!("10030008{cle}"), None, compte.as_deref())));
                }
                anyhow::ensure!(t.disponible, "« {} » : fichier indisponible", t.titre);
                let pistes = if album { self.coeur.base().pistes_album(t.id)? } else { vec![] };
                let ext = self.envoi(t, album.then_some(&pistes[..]))?.0;
                let a = format!("{base}/{}{}.{ext}", t.id, if album { "-album" } else { "" });
                let d = didl(t, &t.id.to_string(), Some((&a, type_son(ext))), None);
                Ok((a, d))
            })
            .collect()
    }

    pub(crate) async fn photographier(&self) -> anyhow::Result<Avant> {
        let (m, p, t) = tokio::try_join!(self.av("GetMediaInfo", &[]), self.av("GetPositionInfo", &[]), self.av("GetTransportInfo", &[]))?;
        let v = |x: &str, n: &str| valeur(x, n).unwrap_or_default();
        Ok(Avant {
            adresse: v(&m, "CurrentURI"),
            donnees: v(&m, "CurrentURIMetaData"),
            piste: v(&p, "Track").parse().unwrap_or(0),
            adresse_piste: v(&p, "TrackURI"),
            position: v(&p, "RelTime"),
            volume: self.lire_volume().await?.to_string(),
            jouait: matches!(v(&t, "CurrentTransportState").as_str(), "PLAYING" | "TRANSITIONING"),
        })
    }

    /// Met un lot dans la file au rang donné (0 = à la fin) ; renvoie le rang du premier. L'enceinte
    /// prend tout le lot ou rien.
    async fn enfiler(&self, lot: &[(String, String)], rang: usize) -> anyhow::Result<usize> {
        let adresses: Vec<&str> = lot.iter().map(|f| f.0.as_str()).collect();
        let donnees: Vec<&str> = lot.iter().map(|f| f.1.as_str()).collect();
        let x = self
            .av("AddMultipleURIsToQueue", &[
                ("UpdateID", "0"), ("NumberOfURIs", &lot.len().to_string()), ("EnqueuedURIs", &adresses.join(" ")),
                ("EnqueuedURIsMetaData", &donnees.join(" ")), ("ContainerURI", ""), ("ContainerMetaData", ""),
                ("DesiredFirstTrackNumberEnqueued", &rang.to_string()), ("EnqueueAsNext", "0"),
            ])
            .await?;
        let n = |k: &str| valeur(&x, k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        anyhow::ensure!(n("NumTracksAdded") == lot.len(), "{} titres ajoutés sur {}", n("NumTracksAdded"), lot.len());
        Ok(n("FirstTrackNumberEnqueued"))
    }

    /// Ajoute des titres à la file de l'enceinte ; renvoie le rang du premier dès qu'il y est (et qu'il joue,
    /// pour `Maintenant`). La suite s'ajoute derrière, même si celui qui a demandé n'attend plus. `album` : ces
    /// titres sont un album, à enchaîner sans blanc.
    pub async fn ajouter(self: &Arc<Self>, ids: &[i64], album: bool, ou: Ou, volume: Option<u8>) -> anyhow::Result<usize> {
        anyhow::ensure!(!ids.is_empty() && ids.len() <= AJOUT_MAX, "de 1 à {AJOUT_MAX} titres");
        volume.map_or(Ok(()), |v| self.verifier_volume(v))?;
        let tour = if ou == Ou::Maintenant { self.tour.fetch_add(1, Ordering::SeqCst) + 1 } else { 0 };
        let (l, ids) = (self.clone(), ids.to_vec());
        let (dire, premier) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let mut dire = Some(dire);
            match (l.remplir(&ids, album, ou, volume, tour, &mut dire).await, dire) {
                (Ok(_), None) => {}
                (Ok(_), Some(d)) => drop(d.send(Err(anyhow::anyhow!("remplacé par une autre demande")))),
                (Err(e), Some(d)) => drop(d.send(Err(e))),
                (Err(e), None) => {
                    tracing::warn!("suite de la liste non ajoutée : {e:#}");
                    l.noter_ordre(Some(e.context("suite de la liste non ajoutée")));
                }
            }
        });
        premier.await?
    }

    /// Lot par lot. Un nouveau « jouer » arrête l'ajout en cours : ses titres passent devant.
    async fn remplir(
        &self, ids: &[i64], album: bool, ou: Ou, volume: Option<u8>, tour: u64,
        dire: &mut Option<tokio::sync::oneshot::Sender<anyhow::Result<usize>>>,
    ) -> anyhow::Result<usize> {
        let fiches = self.fiches(ids, album).await?;
        let ici = self.photographier().await?;
        let dans_file = ici.adresse.starts_with("x-rincon-queue:");
        // 0 = à la fin ; hors de la file, « après la piste en cours » n'a pas de sens.
        let debut = if ou == Ou::Fin || !dans_file { 0 } else { ici.piste + 1 };
        let mut faits = 0;
        let mut refus = None;
        let mut reste: std::collections::VecDeque<&[(String, String)]> = fiches.chunks(LOT).collect();
        while let Some(lot) = reste.pop_front() {
            // Tenu le temps d'un lot : les autres gestes sur la file passent entre deux.
            let mut avant = self.avant.lock().await;
            if ou == Ou::Maintenant && self.tour.load(Ordering::SeqCst) != tour {
                tracing::info!("liste remplacée : {faits} titres ajoutés sur {}", fiches.len());
                return Ok(faits);
            }
            match self.enfiler(lot, if debut == 0 { 0 } else { debut + faits }).await {
                Ok(premier) => {
                    faits += lot.len();
                    if dire.is_some() {
                        if ou == Ou::Maintenant {
                            if !self.lances.lock().unwrap_or_else(|e| e.into_inner()).contains(&ici.adresse_piste) {
                                *avant = Some(ici.clone());
                            }
                            self.lances.lock().unwrap_or_else(|e| e.into_inner()).extend(fiches.iter().map(|f| f.0.clone()));
                            self.partir(premier, dans_file, volume).await?;
                        }
                        if let Some(d) = dire.take() {
                            let _ = d.send(Ok(premier));
                        }
                    }
                }
                // Un seul titre refusé (retiré du catalogue YouTube Music, par exemple) fait refuser
                // tout le lot : ses titres sont alors ajoutés un par un, sans lui.
                Err(e) if e.to_string().contains("refusée") && lot.len() > 1 => lot.chunks(1).rev().for_each(|un| reste.push_front(un)),
                Err(e) if e.to_string().contains("refusée") => {
                    tracing::warn!("titre sauté : {e:#} ({})", valeur(&lot[0].1, "title").unwrap_or_default());
                    refus = Some(e);
                }
                Err(e) => return Err(e),
            }
        }
        if let (0, Some(e)) = (faits, refus) {
            return Err(e);
        }
        tracing::info!("file : {faits} titres ajoutés sur {}", fiches.len());
        Ok(faits)
    }

    /// Lance la file à ce rang. Le volume d'abord : jamais de départ trop fort.
    async fn partir(&self, rang: usize, dans_file: bool, volume: Option<u8>) -> anyhow::Result<()> {
        if let Some(v) = volume {
            self.volume(v).await?;
        }
        if !dans_file {
            self.prendre_file().await?;
        }
        self.av("Seek", &[("Unit", "TRACK_NR"), ("Target", &rang.to_string())]).await?;
        self.reprendre().await
    }

    /// Fait de la file la source de l'enceinte.
    async fn prendre_file(&self) -> anyhow::Result<()> {
        let x = self.client.get(format!("http://{}:1400/xml/device_description.xml", self.hote)).send().await?.text().await?;
        let udn = valeur(&x, "UDN").unwrap_or_default();
        let id = udn.strip_prefix("uuid:").ok_or_else(|| anyhow::anyhow!("enceinte sans identifiant"))?;
        let file = format!("x-rincon-queue:{id}#0");
        self.av("SetAVTransportURI", &[("CurrentURI", &file), ("CurrentURIMetaData", "")]).await.map(drop)
    }

    /// Prépare d'avance les premiers titres locaux ajoutés (sinon, à la demande de l'enceinte).
    pub fn preparer(self: &Arc<Self>, ids: Vec<i64>, album: bool) {
        let l = self.clone();
        tokio::task::spawn_blocking(move || {
            for id in ids.into_iter().take(10) {
                if l.coeur.base().emplacement(id).is_ok_and(|e| e.is_some()) {
                    if let Err(e) = l.fichier(id, album) {
                        tracing::warn!("préparation : {e:#}");
                    }
                }
            }
        });
    }

    pub async fn file(&self) -> anyhow::Result<Vec<ElementFile>> {
        let elements = sonos::file(&self.client, &self.hote).await?;
        let b = self.coeur.base();
        elements
            .into_iter()
            .enumerate()
            .map(|(i, e)| {
                let id = retrouver(&b, &e.adresse)?;
                Ok(ElementFile { piste: i + 1, id, titre: e.titre, artiste: e.artiste, duree_ms: e.duree_ms, adresse: e.adresse })
            })
            .collect()
    }

    /// Places de ces titres dans la file, et si l'un d'eux est en train de jouer.
    pub async fn places(&self, ids: &HashSet<i64>) -> anyhow::Result<(Vec<(usize, String)>, bool)> {
        let (file, e) = tokio::try_join!(self.file(), self.etat())?;
        let ici = e.titre.is_some_and(|t| ids.contains(&t.id));
        let places = file.into_iter().filter(|e| e.id.is_some_and(|id| ids.contains(&id))).map(|e| (e.piste, e.adresse)).collect();
        Ok((places, ici && matches!(e.etat.as_str(), "lecture" | "chargement")))
    }

    /// Retire de la file des titres supprimés, du dernier au premier. Celui qui joue laisse d'abord la place au suivant.
    pub async fn oublier(&self, places: Vec<(usize, String)>, joue: bool) -> anyhow::Result<usize> {
        if joue && self.suivant().await.is_err() {
            // Dernier de la file.
            self.pause().await?;
        }
        let mut n = 0;
        for (piste, adresse) in places.iter().rev() {
            self.retirer(*piste, adresse).await?;
            n += 1;
        }
        Ok(n)
    }

    /// Vérifie que ce rang porte toujours cette adresse.
    async fn verifier_piste(&self, piste: usize, adresse: &str) -> anyhow::Result<()> {
        let e = match piste.checked_sub(1) {
            Some(i) => sonos::element(&self.client, &self.hote, i).await?,
            None => None,
        };
        anyhow::ensure!(e.is_some_and(|e| e.adresse == adresse), "la file a changé : elle est à relire");
        Ok(())
    }

    pub async fn retirer(&self, piste: usize, adresse: &str) -> anyhow::Result<()> {
        let _tour = self.avant.lock().await;
        self.verifier_piste(piste, adresse).await?;
        self.av("RemoveTrackFromQueue", &[("ObjectID", &format!("Q:0/{piste}")), ("UpdateID", "0")]).await.map(drop)
    }

    /// Place l'élément `piste` devant l'élément `devant`.
    pub async fn deplacer(&self, piste: usize, adresse: &str, devant: usize) -> anyhow::Result<()> {
        let _tour = self.avant.lock().await;
        self.verifier_piste(piste, adresse).await?;
        self.av("ReorderTracksInQueue", &[
            ("StartingIndex", &piste.to_string()), ("NumberOfTracks", "1"), ("InsertBefore", &devant.max(1).to_string()), ("UpdateID", "0"),
        ])
        .await
        .map(drop)
    }

    /// Saute à un élément de la file.
    pub async fn aller(&self, piste: usize, adresse: &str) -> anyhow::Result<()> {
        let _tour = self.avant.lock().await;
        self.verifier_piste(piste, adresse).await?;
        if !self.photographier().await?.adresse.starts_with("x-rincon-queue:") {
            self.prendre_file().await?;
        }
        self.av("Seek", &[("Unit", "TRACK_NR"), ("Target", &piste.to_string())]).await?;
        self.reprendre().await
    }

    /// Remet la piste, la position et le volume d'avant le premier `jouer`. Les titres ajoutés
    /// restent dans la file.
    pub async fn restaurer(&self) -> anyhow::Result<()> {
        let mut garde = self.avant.lock().await;
        let a = garde.clone().ok_or_else(|| anyhow::anyhow!("rien à remettre"))?;
        let mut piste = a.piste;
        if a.adresse.starts_with("x-rincon-queue:") {
            // La file a pu bouger : la piste est retrouvée par son adresse, au plus près.
            let file = sonos::file(&self.client, &self.hote).await?;
            let rangs = file.iter().enumerate().filter(|(_, e)| e.adresse == a.adresse_piste).map(|(i, _)| i + 1);
            piste = rangs.min_by_key(|r| r.abs_diff(a.piste)).ok_or_else(|| anyhow::anyhow!("la piste d'avant n'est plus dans la file"))?;
        }
        self.replacer(&a, piste).await?;
        self.son("SetVolume", &[("DesiredVolume", &a.volume)]).await?;
        if a.jouait { self.reprendre().await? } else { self.pause().await.unwrap_or(()) }
        *garde = None;
        self.lances.lock().unwrap_or_else(|e| e.into_inner()).clear();
        Ok(())
    }

    /// Remet la source, la piste et la position ; ni le volume ni la lecture.
    async fn replacer(&self, a: &Avant, piste: usize) -> anyhow::Result<()> {
        if self.photographier().await?.adresse != a.adresse {
            self.av("SetAVTransportURI", &[("CurrentURI", &a.adresse), ("CurrentURIMetaData", &a.donnees)]).await?;
        }
        if a.adresse.starts_with("x-rincon-queue:") && piste > 0 {
            self.av("Seek", &[("Unit", "TRACK_NR"), ("Target", &piste.to_string())]).await?;
            // Position perdue si le service ne sait pas s'y placer : la piste reprend au début.
            if let Err(e) = self.av("Seek", &[("Unit", "REL_TIME"), ("Target", &a.position)]).await {
                tracing::warn!("position non remise : {e:#}");
            }
        }
        Ok(())
    }

    /// Donne à l'enceinte une adresse à jouer hors de la file, sans la lancer.
    pub(crate) async fn jouer_adresse(&self, adresse: &str, nom: &str, duree: std::time::Duration) -> anyhow::Result<()> {
        let d = format!(
            "<DIDL-Lite xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
             xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\"><item id=\"annonce\" parentID=\"-1\" restricted=\"true\">\
             <res protocolInfo=\"http-get:*:audio/flac:*\" duration=\"{}\">{}</res><dc:title>{}</dc:title>\
             <upnp:class>object.item.audioItem.musicTrack</upnp:class></item></DIDL-Lite>",
            duree_upnp(duree.as_millis() as i64), echapper(adresse), echapper(nom)
        );
        self.av("SetAVTransportURI", &[("CurrentURI", adresse), ("CurrentURIMetaData", &d)]).await.map(drop)
    }

    /// (état, adresse jouée) selon l'enceinte.
    pub(crate) async fn transport(&self) -> anyhow::Result<(String, String)> {
        let (t, p) = tokio::try_join!(self.av("GetTransportInfo", &[]), self.av("GetPositionInfo", &[]))?;
        Ok((valeur(&t, "CurrentTransportState").unwrap_or_default(), valeur(&p, "TrackURI").unwrap_or_default()))
    }

    pub(crate) async fn mode_lu(&self) -> anyhow::Result<String> {
        Ok(valeur(&self.av("GetTransportSettings", &[]).await?, "PlayMode").unwrap_or_default())
    }

    /// Après une annonce : remet la source, la piste, la position, le mode et le volume, et relance
    /// si la musique jouait. Rien si quelqu'un a lancé autre chose entre-temps.
    pub(crate) async fn reprendre_apres(&self, annonce: &str, a: &Avant, mode: &str, volume: u8) -> anyhow::Result<()> {
        let (etat, joue) = self.transport().await?;
        let volume_touche = self.lire_volume().await? != volume;
        if joue != annonce {
            return Ok(());
        }
        if matches!(etat.as_str(), "PLAYING" | "TRANSITIONING") {
            self.pause().await.unwrap_or(());
        }
        if !a.adresse.is_empty() {
            self.replacer(a, a.piste).await?;
            if a.adresse.starts_with("x-rincon-queue:") && self.mode_lu().await? != mode {
                self.av("SetPlayMode", &[("NewPlayMode", mode)]).await?;
            }
        }
        // Volume changé à la main pendant l'annonce : il est gardé.
        if !volume_touche {
            self.son("SetVolume", &[("DesiredVolume", &a.volume)]).await?;
        }
        if a.jouait && !a.adresse.is_empty() && etat != "PAUSED_PLAYBACK" {
            self.reprendre().await?;
        }
        Ok(())
    }

    pub fn suivre(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changements.subscribe()
    }

    /// Abonnement aux événements de l'enceinte, renouvelé avant son terme. L'enceinte les envoie
    /// sur le port du flux.
    pub async fn abonner(self: Arc<Self>) {
        const TERME_S: u64 = 600;
        let mut en_panne = false;
        loop {
            let r = async {
                let retour = format!("<{}>", self.base_flux().await?.replace("/flux", "/evenement"));
                for service in ["AVTransport", "RenderingControl"] {
                    let u = format!("http://{}:1400/MediaRenderer/{service}/Event", self.hote);
                    self.client
                        .request(reqwest::Method::from_bytes(b"SUBSCRIBE")?, u)
                        .header("CALLBACK", &retour)
                        .header("NT", "upnp:event")
                        .header("TIMEOUT", format!("Second-{TERME_S}"))
                        .send()
                        .await?
                        .error_for_status()?;
                }
                anyhow::Ok(())
            }
            .await;
            match &r {
                Err(e) if !en_panne => tracing::warn!("abonnement à l'enceinte : {e:#}"),
                Ok(()) if en_panne => tracing::info!("abonnement à l'enceinte rétabli"),
                _ => {}
            }
            en_panne = r.is_err();
            // Un nouvel abonnement, plutôt qu'un renouvellement, survit au redémarrage de
            // l'enceinte ; l'ancien expire seul (un événement reçu deux fois est sans effet).
            let attente = if en_panne { 30 } else { TERME_S - 30 };
            tokio::time::sleep(std::time::Duration::from_secs(attente)).await;
        }
    }

    /// Pochette d'un titre YouTube Music, demandée à l'enceinte puis gardée en base.
    pub async fn pochette(&self, id: i64) -> anyhow::Result<Option<(String, Vec<u8>)>> {
        const MAX: u64 = 3_000_000;
        // Un fichier sans pochette prend celle de sa copie YouTube Music.
        let Some(id) = self.coeur.base().copie_youtube(id)? else { return Ok(None) };
        let connu_sans = || self.sans_image.lock().unwrap_or_else(|e| e.into_inner()).contains(&id);
        let Some((_, _, Some(adresse))) = self.coeur.base().adresse(id)? else { return Ok(None) };
        let _place = self.images.acquire().await?;
        if connu_sans() {
            return Ok(None);
        }
        if let Some(p) = self.coeur.base().pochette(id)? {
            return Ok(Some(p));
        }
        let u = reqwest::Url::parse_with_params(&format!("http://{}:1400/getaa", self.hote), [("s", "1"), ("u", &adresse)])?;
        let r = self.client.get(u).send().await?;
        let taille_ok = r.content_length().is_none_or(|n| n <= MAX);
        let image = if r.status().is_success() && taille_ok { r.bytes().await?.to_vec() } else { vec![] };
        let Some(mime) = crate::audio::type_image(&image) else {
            self.sans_image.lock().unwrap_or_else(|e| e.into_inner()).insert(id);
            return Ok(None);
        };
        self.coeur.base().poser_pochette(id, mime, &image)?;
        Ok(Some((mime.into(), image)))
    }

    pub async fn etat(&self) -> anyhow::Result<Etat> {
        let (m, p, t, r, volume) = tokio::try_join!(
            self.av("GetMediaInfo", &[]), self.av("GetPositionInfo", &[]), self.av("GetTransportInfo", &[]),
            self.av("GetTransportSettings", &[]), self.lire_volume()
        )?;
        let v = |x: &str, n: &str| valeur(x, n).unwrap_or_default();
        let adresse = v(&p, "TrackURI");
        let (aleatoire, repetition) = lire_mode(&v(&r, "PlayMode"));
        let titre = {
            let b = self.coeur.base();
            match retrouver(&b, &adresse)? {
                Some(id) => b.un(id)?,
                None => None,
            }
        };
        Ok(Etat {
            etat: match v(&t, "CurrentTransportState").as_str() {
                "PLAYING" => "lecture",
                "PAUSED_PLAYBACK" => "pause",
                "TRANSITIONING" => "chargement",
                _ => "arrêt",
            }
            .into(),
            volume,
            volume_max: self.volume_max,
            autre: if titre.is_some() { None } else { valeur(&v(&p, "TrackMetaData"), "title").filter(|x| !x.is_empty()) },
            piste: v(&p, "Track").parse().ok().filter(|n| *n > 0 && v(&m, "CurrentURI").starts_with("x-rincon-queue:")),
            position_ms: duree_ms(&v(&p, "RelTime")).unwrap_or(0),
            duree_ms: duree_ms(&v(&p, "TrackDuration")).filter(|d| *d > 0).or(titre.as_ref().map(|t| t.duree_ms)).unwrap_or(0),
            titre,
            // Une commande longue ou une annonce tient le verrou : l'état ne l'attend pas.
            a_restaurer: self.avant.try_lock().is_ok_and(|a| a.is_some()),
            aleatoire,
            repetition,
            erreur_ordre: self.erreur_ordre.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            adresse,
        })
    }
}

type Service = Arc<Lecteur>;

fn vient_de_l_enceinte(l: &Lecteur, de: std::net::SocketAddr) -> bool {
    l.hote.parse::<IpAddr>().is_ok_and(|h| h == de.ip().to_canonical())
}

/// `NOTIFY` de l'enceinte : le contenu n'est pas lu, l'état est redemandé.
async fn evenement(State(l): State<Service>, ConnectInfo(de): ConnectInfo<std::net::SocketAddr>, r: Request) -> StatusCode {
    if !vient_de_l_enceinte(&l, de) {
        return StatusCode::FORBIDDEN;
    }
    if r.method().as_str() != "NOTIFY" {
        return StatusCode::METHOD_NOT_ALLOWED;
    }
    l.changements.send_modify(|n| *n += 1);
    StatusCode::OK
}

async fn flux(
    State(l): State<Service>, ConnectInfo(de): ConnectInfo<std::net::SocketAddr>, Path(nom): Path<String>, r: Request,
) -> Response {
    // Seule l'enceinte est servie.
    if !vient_de_l_enceinte(&l, de) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some((id, album)) = lire_nom(&nom) else { return StatusCode::NOT_FOUND.into_response() };
    tracing::info!("flux {nom} : {} {:?}", r.method(), r.headers().get("range"));
    let m = l.clone();
    let lu = tokio::task::spawn_blocking(move || m.fichier(id, album)).await;
    // La piste suivante est prête avant que l'enceinte la demande.
    if album {
        tokio::task::spawn_blocking(move || l.suivante(id).map(|s| l.fichier(s, true)));
    }
    match lu {
        Ok(Ok(p)) => {
            // Le type servi est celui de la fiche : celui déduit du nom (`audio/m4a`) en diffère.
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let mut rep = ServeFile::new(p).oneshot(r).await.into_response();
            if rep.status().is_success() {
                rep.headers_mut().insert("content-type", axum::http::HeaderValue::from_static(type_son(&ext)));
            }
            rep
        }
        e => {
            tracing::warn!("flux {nom} : {e:?}");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

async fn annonce(
    State(l): State<Service>, ConnectInfo(de): ConnectInfo<std::net::SocketAddr>, Path(nom): Path<String>, r: Request,
) -> Response {
    if !vient_de_l_enceinte(&l, de) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !crate::annonce::nom_correct(&nom) {
        return StatusCode::NOT_FOUND.into_response();
    }
    ServeFile::new(l.voix.dossier.join(nom)).oneshot(r).await.into_response()
}

pub fn routeur_flux(l: Service) -> Router {
    Router::new().route("/flux/{nom}", get(flux)).route("/annonce/{nom}", get(annonce)).route("/evenement", any(evenement)).with_state(l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sonos::TitreService;

    #[test]
    fn adresses_de_ce_service() {
        assert_eq!(nom_offert("http://h:8098/flux/12.flac").and_then(lire_nom), Some((12, false)));
        assert_eq!(lire_nom("12-album.flac"), Some((12, true)));
        assert_eq!(nom_offert("x-rincon-queue:R#0"), None);
        assert_eq!(lire_nom("../x"), None);
    }

    #[test]
    fn modes_de_lecture() {
        assert_eq!(lire_mode("SHUFFLE"), (true, Repetition::Tout));
        assert_eq!(lire_mode("SHUFFLE_NOREPEAT"), (true, Repetition::Non));
        assert_eq!(lire_mode("inconnu"), (false, Repetition::Non));
    }

    #[test]
    fn duree_lue_comme_ecrite() {
        assert_eq!(duree_upnp(163_580), "0:02:44");
        assert_eq!(duree_ms(&duree_upnp(7_458_000)), Some(7_458_000));
    }

    #[test]
    fn titre_youtube_retrouve_et_fiche_valide() {
        let mut b = Stockage::memoire();
        let a = "x-sonosapi-hls-static:Ab_1?sid=284&flags=8&sn=3";
        let s = TitreService {
            id: "Ab_1".into(), adresse: a.into(), titre: "A & <B>".into(), artiste: None, album: None, duree_ms: 1,
        };
        b.poser_liste("L", &[s], 1).unwrap();
        let id = retrouver(&b, a).unwrap().unwrap();
        assert_eq!(retrouver(&b, "x-file-cifs://h/a.mp3").unwrap(), None);
        let t = b.un(id).unwrap().unwrap();
        let d = didl(&t, "10030008Ab_1", None, Some("SA_x"));
        assert_eq!((valeur(&d, "title").as_deref(), valeur(&d, "desc").as_deref()), (Some("A & <B>"), Some("SA_x")));
    }
}
