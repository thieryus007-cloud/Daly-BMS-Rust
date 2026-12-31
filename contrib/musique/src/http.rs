//! API (boucle locale) et page de navigation. Les actions (`POST`) relisent les dossiers et
//! la file de l'enceinte ; `lecteur/…` commande l'enceinte si `[lecteur]` est configuré.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::listes::Modification;
use crate::lecteur::{Lecteur, Ou, Repetition, AJOUT_MAX};
use crate::ordres::Ordre as OrdreAuto;
use crate::paroles::{Chercheur, DECALAGE_MAX_MS};
use crate::scan::{maintenant, Partage};
use crate::sonos;
use crate::stockage::{Demande, Stockage};

/// Exigé sur les actions : un autre site ouvert dans le navigateur ne peut pas l'envoyer.
const ENTETE: &str = "x-santuario";

fn erreur(code: StatusCode, m: impl ToString) -> Response {
    (code, Json(json!({"erreur": m.to_string()}))).into_response()
}

async fn lire<T: Send + 'static>(
    p: Partage, f: impl FnOnce(&mut Stockage) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(move || f(&mut p.base())).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, e)),
        Err(e) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

async fn etat(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    let ko: Vec<Value> = p
        .injoignables
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(n, e)| json!({"dossier": n, "erreur": e}))
        .collect();
    let (en_cours, sonos) = (p.en_cours(), p.config.sonos.is_some());
    let (sources, corbeille) = lire(p, |b| Ok((b.bilan()?, b.a_la_corbeille()?))).await?;
    Ok(Json(json!({"version": env!("CARGO_PKG_VERSION"), "passage_en_cours": en_cours, "enceinte_configuree": sonos,
        "sources": sources, "dossiers_injoignables": ko, "corbeille": corbeille})))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Params {
    q: String,
    source: Option<String>,
    liste: Option<i64>,
    album: Option<i64>,
    /// Liste automatique.
    auto: Option<String>,
    doublons: bool,
    limite: Option<i64>,
    decalage: Option<i64>,
}

async fn titres(State(p): State<Partage>, Query(q): Query<Params>) -> Result<Json<Value>, Response> {
    if let Some(cle) = q.auto {
        let (texte, debut) = (q.q.trim().to_lowercase(), q.decalage.unwrap_or(0).max(0) as usize);
        let n = q.limite.unwrap_or(100).clamp(1, 500) as usize;
        let lus = lire(p, move |b| {
            let Some(ids) = b.liste_auto(&cle, maintenant())? else { return Ok(None) };
            let mut v = vec![];
            for id in ids {
                v.extend(b.un(id)?.filter(|t| format!("{} {}", t.titre, t.artiste.as_deref().unwrap_or("")).to_lowercase().contains(&texte)));
            }
            Ok(Some(v))
        });
        let v = lus.await?.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "liste inconnue"))?;
        let total = v.len();
        return Ok(Json(json!({"total": total, "titres": v.into_iter().skip(debut).take(n).collect::<Vec<_>>()})));
    }
    let d = Demande {
        texte: q.q,
        source: q.source.filter(|s| !s.is_empty()),
        liste: q.liste,
        album: q.album,
        doublons: q.doublons,
        limite: q.limite.unwrap_or(100).clamp(1, 500),
        decalage: q.decalage.unwrap_or(0).max(0),
    };
    let (titres, total) = lire(p, move |b| b.chercher(&d)).await?;
    Ok(Json(json!({"total": total, "titres": titres})))
}

async fn albums(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    Ok(Json(json!({"albums": lire(p, |b| b.albums()).await?})))
}

async fn listes(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    let (listes, auto) = lire(p, |b| Ok((b.listes()?, b.listes_auto(maintenant())?))).await?;
    Ok(Json(json!({"listes": listes, "auto": auto})))
}

async fn doublons(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    Ok(Json(json!({"doublons": lire(p, |b| b.doublons()).await?})))
}

async fn pochette(State(c): State<Commande>, Path(id): Path<i64>) -> Result<Response, Response> {
    let mut p = lire(c.0, move |b| b.pochette(id)).await?;
    if let (None, Some(l)) = (&p, &c.1) {
        p = l.pochette(id).await.map_err(enceinte)?;
    }
    let (mime, image) = p.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "sans pochette"))?;
    let tetes = [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=3600".into())];
    Ok((tetes, [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")], image).into_response())
}

#[derive(Deserialize)]
struct Periode {
    jours: Option<i64>,
    /// « AAAA-MM » : bilan complet de ce mois.
    mois: Option<String>,
}

async fn historique(State(p): State<Partage>, Query(q): Query<Params>) -> Result<Json<Value>, Response> {
    let (l, d) = (q.limite.unwrap_or(100).clamp(1, 500), q.decalage.unwrap_or(0).max(0));
    let (ecoutes, total) = lire(p, move |b| b.ecoutes(l, d)).await?;
    Ok(Json(json!({"total": total, "ecoutes": ecoutes})))
}

async fn bilan_ecoutes(State(p): State<Partage>, Query(q): Query<Periode>) -> Result<Json<Value>, Response> {
    if let Some(m) = q.mois {
        let b = lire(p, move |b| b.bilan_mois(&m, maintenant())).await?;
        return b.map(Json).ok_or_else(|| erreur(StatusCode::BAD_REQUEST, "mois attendu : AAAA-MM"));
    }
    let depuis = maintenant() - q.jours.unwrap_or(30).clamp(1, 36_500) * 86_400;
    Ok(Json(lire(p, move |b| b.bilan_ecoutes(depuis, i64::MAX)).await?))
}

#[derive(Deserialize)]
struct Ligne {
    id: i64,
}

async fn retirer_ecoute(State(p): State<Partage>, h: HeaderMap, Json(l): Json<Ligne>) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    if !lire(p, move |b| b.oublier_ecoute(l.id)).await? {
        return Err(erreur(StatusCode::NOT_FOUND, "écoute inconnue"));
    }
    Ok(Json(json!({"retiree": l.id})))
}

/// Refus à montrer tel quel (409), ou panne.
fn refus(r: Result<Value, String>) -> Result<Json<Value>, Response> {
    r.map(Json).map_err(|e| erreur(StatusCode::CONFLICT, e))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NouvelleListe {
    nom: String,
    #[serde(default)]
    titres: Vec<i64>,
}

async fn creer_liste(State(p): State<Partage>, h: HeaderMap, Json(l): Json<NouvelleListe>) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    refus(lire(p, move |b| b.creer_liste(&l.nom, l.titres, maintenant())).await?)
}

async fn modifier_liste(
    State(p): State<Partage>, Path(id): Path<i64>, h: HeaderMap, Json(m): Json<Modification>,
) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    refus(lire(p, move |b| b.modifier_liste(id, m, maintenant())).await?)
}

async fn sans_copie_locale(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    Ok(Json(json!({"albums": lire(p, |b| b.sans_copie_locale()).await?})))
}

#[derive(Deserialize)]
struct Coeur {
    favori: bool,
}

async fn marquer_favori(State(p): State<Partage>, Path(id): Path<i64>, h: HeaderMap, Json(c): Json<Coeur>) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    if !lire(p, move |b| b.marquer_favori(id, c.favori, maintenant())).await? {
        return Err(erreur(StatusCode::NOT_FOUND, "titre inconnu"));
    }
    Ok(Json(json!({"titre": id, "favori": c.favori})))
}

type Mots = (Partage, Option<Arc<Chercheur>>);

async fn paroles(State((p, c)): State<Mots>, Path(id): Path<i64>) -> Result<Response, Response> {
    let c = c.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "paroles désactivées dans la configuration"))?;
    let lues = c.de(&p, id).await.map_err(|e| erreur(StatusCode::BAD_GATEWAY, format!("paroles : {e:#}")))?;
    Ok(Json(lues.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "titre inconnu"))?).into_response())
}

#[derive(Deserialize)]
struct Decalage {
    decalage_ms: i64,
}

async fn decaler(
    State((p, _)): State<Mots>, Path(id): Path<i64>, h: HeaderMap, Json(d): Json<Decalage>,
) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    if d.decalage_ms.abs() > DECALAGE_MAX_MS {
        return Err(erreur(StatusCode::BAD_REQUEST, "décalage : 30 s au plus"));
    }
    if !lire(p, move |b| b.decaler_paroles(id, d.decalage_ms)).await? {
        return Err(erreur(StatusCode::NOT_FOUND, "aucune parole gardée pour ce titre"));
    }
    Ok(Json(json!({"decalage_ms": d.decalage_ms})))
}

fn autoriser(h: &HeaderMap) -> Result<(), Response> {
    h.contains_key(ENTETE).then_some(()).ok_or_else(|| erreur(StatusCode::FORBIDDEN, "en-tête X-Santuario absent"))
}

async fn passer(State(p): State<Partage>, h: HeaderMap) -> Result<Response, Response> {
    autoriser(&h)?;
    if p.en_cours() {
        return Err(erreur(StatusCode::CONFLICT, "un passage est déjà en cours"));
    }
    tokio::task::spawn_blocking(move || p.passer());
    Ok((StatusCode::ACCEPTED, Json(json!({"passage": "lancé"}))).into_response())
}

#[derive(Deserialize)]
struct Import {
    nom: String,
}

/// Enregistre les titres YouTube Music de la file de l'enceinte sous un nom de liste.
async fn importer(State(p): State<Partage>, h: HeaderMap, Json(i): Json<Import>) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    let nom = i.nom.trim().to_string();
    if nom.is_empty() || nom.chars().count() > 100 {
        return Err(erreur(StatusCode::BAD_REQUEST, "nom de liste : de 1 à 100 caractères"));
    }
    let hote = p.config.sonos.as_ref().map(|s| s.adresse.clone());
    let hote = hote.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "enceinte non configurée"))?;
    let lue = async { sonos::file(&sonos::client()?, &hote).await }.await;
    let elements = lue.map_err(|e| erreur(StatusCode::BAD_GATEWAY, format!("enceinte : {e:#}")))?;
    let file = elements.len();
    let titres = sonos::titres_youtube(elements);
    if titres.is_empty() {
        return Err(erreur(StatusCode::CONFLICT, "aucun titre YouTube Music dans la file de l'enceinte"));
    }
    let (n, l) = (titres.len(), nom.clone());
    let distincts = lire(p, move |b| b.poser_liste(&l, &titres, maintenant())).await?;
    Ok(Json(json!({"liste": nom, "titres": n, "distincts": distincts, "file": file})))
}

#[derive(Clone)]
struct Commande(Partage, Option<Arc<Lecteur>>, tokio::sync::mpsc::Sender<(OrdreAuto, Vec<i64>)>);

impl Commande {
    fn lecteur(&self) -> Result<Arc<Lecteur>, Response> {
        self.1.clone().ok_or_else(|| erreur(StatusCode::NOT_FOUND, "lecteur non configuré"))
    }
}

fn enceinte(e: anyhow::Error) -> Response {
    erreur(StatusCode::BAD_GATEWAY, format!("{e:#}"))
}

/// Paramètres d'une commande, selon l'action.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Ordre {
    /// Titres à ajouter, ou toute une liste, ou un album.
    titres: Vec<i64>,
    liste: Option<i64>,
    /// Un titre de l'album : l'album entier, enchaîné sans blanc.
    album: Option<i64>,
    /// Liste automatique.
    auto: Option<String>,
    volume: Option<u8>,
    /// Élément de la file : son rang et son adresse, tels que lus.
    piste: Option<usize>,
    adresse: Option<String>,
    devant: Option<usize>,
    position_ms: Option<i64>,
    aleatoire: bool,
    repetition: Repetition,
}

async fn etat_lecteur(State(c): State<Commande>) -> Result<Response, Response> {
    Ok(Json(c.lecteur()?.etat().await.map_err(enceinte)?).into_response())
}

/// État de l'enceinte, envoyé au début puis à chaque changement (`text/event-stream`).
async fn direct(State(c): State<Commande>) -> Result<impl IntoResponse, Response> {
    let l = c.lecteur()?;
    let mut suivi = l.suivre();
    suivi.mark_changed();
    let flux = futures_util::stream::unfold((l, suivi), |(l, mut suivi)| async move {
        suivi.changed().await.ok()?;
        // Un changement de titre arrive en plusieurs événements rapprochés.
        tokio::time::sleep(Duration::from_millis(150)).await;
        suivi.mark_unchanged();
        let e = match l.etat().await {
            Ok(e) => Event::default().json_data(e),
            Err(e) => Ok(Event::default().event("panne").data(format!("{e:#}").replace(['\r', '\n'], " "))),
        };
        Some((e, (l, suivi)))
    });
    Ok(Sse::new(flux).keep_alive(KeepAlive::default()))
}

async fn lire_file(State(c): State<Commande>) -> Result<Json<Value>, Response> {
    Ok(Json(json!({"file": c.lecteur()?.file().await.map_err(enceinte)?})))
}

/// Titres désignés par l'ordre, dans l'ordre de la liste ou de l'album.
async fn designes(p: Partage, o: &Ordre) -> Result<Vec<i64>, Response> {
    if let Some(cle) = o.auto.clone() {
        let ids = lire(p, move |b| b.liste_auto(&cle, maintenant())).await?;
        return ids.ok_or_else(|| erreur(StatusCode::NOT_FOUND, "liste inconnue"));
    }
    if o.liste.is_none() && o.album.is_none() {
        return Ok(o.titres.clone());
    }
    let d = Demande { liste: o.liste, album: o.album, limite: AJOUT_MAX as i64 + 1, ..Default::default() };
    let titres = lire(p, move |b| b.chercher(&d)).await?.0;
    Ok(titres.into_iter().filter(|t| t.disponible).map(|t| t.id).collect())
}

/// Ordre d'un automatisme : vérifié, puis exécuté sans faire attendre la réponse.
async fn ordonner(State(c): State<Commande>, h: HeaderMap, Json(o): Json<OrdreAuto>) -> Result<Response, Response> {
    autoriser(&h)?;
    let l = c.lecteur()?;
    o.verifier(l.volume_max).map_err(|e| erreur(StatusCode::BAD_REQUEST, e))?;
    let mut ids = vec![];
    if let Some(nom) = o.liste.clone().filter(|_| o.action == "jouer") {
        ids = lire(c.0.clone(), move |b| b.titres_de_liste(&nom, maintenant())).await?;
        if ids.is_empty() {
            return Err(erreur(StatusCode::NOT_FOUND, "liste inconnue ou vide"));
        }
    }
    let action = o.action.clone();
    c.2.try_send((o, ids)).map_err(|_| erreur(StatusCode::SERVICE_UNAVAILABLE, "trop d'ordres en attente"))?;
    Ok((StatusCode::ACCEPTED, Json(json!({"accepte": action}))).into_response())
}

async fn commander(
    State(c): State<Commande>, Path(action): Path<String>, h: HeaderMap, Json(o): Json<Ordre>,
) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    let l = c.lecteur()?;
    let manque = |x: &str| erreur(StatusCode::BAD_REQUEST, format!("{x} manquant"));
    let element = || Ok::<_, Response>((o.piste.ok_or_else(|| manque("piste"))?, o.adresse.as_deref().ok_or_else(|| manque("adresse"))?));
    let ou = match action.as_str() {
        "jouer" => Some(Ou::Maintenant),
        "ensuite" => Some(Ou::Ensuite),
        "ajouter" => Some(Ou::Fin),
        _ => None,
    };
    if matches!(action.as_str(), "jouer" | "volume" | "restaurer") {
        l.interrompre();
    }
    if let Some(ou) = ou {
        let mut ids = designes(c.0.clone(), &o).await?;
        // Un album garde ses propres pistes ; ailleurs, la meilleure copie de chaque morceau.
        if o.album.is_none() {
            ids = l.preferer(&ids).map_err(|e| erreur(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        }
        let piste = l.ajouter(&ids, o.album.is_some(), ou, o.volume).await.map_err(enceinte)?;
        tracing::info!("lecteur : {action} {} titres, rang {piste}", ids.len());
        let n = ids.len();
        l.preparer(ids, o.album.is_some());
        return Ok(Json(json!({"fait": action, "piste": piste, "titres": n})));
    }
    match action.as_str() {
        "pause" => l.pause().await,
        "reprendre" => l.reprendre().await,
        "suivant" => l.suivant().await,
        "precedent" => l.precedent().await,
        "volume" => l.volume(o.volume.ok_or_else(|| manque("volume"))?).await,
        "position" => l.placer(o.position_ms.ok_or_else(|| manque("position_ms"))?).await,
        "mode" => l.mode(o.aleatoire, o.repetition).await,
        "restaurer" => l.restaurer().await,
        "aller" => {
            let (p, a) = element()?;
            l.aller(p, a).await
        }
        "retirer" => {
            let (p, a) = element()?;
            l.retirer(p, a).await
        }
        "deplacer" => {
            let (p, a) = element()?;
            l.deplacer(p, a, o.devant.ok_or_else(|| manque("devant"))?).await
        }
        _ => return Err(erreur(StatusCode::NOT_FOUND, "action inconnue")),
    }
    .map_err(enceinte)?;
    tracing::info!("lecteur : {action} piste={:?} volume={:?}", o.piste, o.volume);
    Ok(Json(json!({"fait": action})))
}

/// Ce que la suppression de ce titre emporterait, pour le dire avant.
async fn copies(State(p): State<Partage>, Path(id): Path<i64>) -> Result<Json<Value>, Response> {
    let v = tokio::task::spawn_blocking(move || p.copies(id)).await;
    match v {
        Ok(Ok(v)) => v.map(Json).ok_or_else(|| erreur(StatusCode::NOT_FOUND, "titre inconnu")),
        Ok(Err(e)) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))),
        Err(e) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

/// Travail sur les fichiers, mené à son terme même si la page n'attend plus.
async fn sur_disque(f: impl FnOnce() -> anyhow::Result<Result<Value, String>> + Send + 'static) -> Result<Json<Value>, Response> {
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(r)) => refus(r),
        Ok(Err(e)) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))),
        Err(e) => Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

/// Met le morceau à la corbeille, puis le retire de la file de l'enceinte.
async fn supprimer(State(c): State<Commande>, Path(id): Path<i64>, h: HeaderMap) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    let travail = async move {
        let ids = lire(c.0.clone(), move |b| b.copies(id)).await?.into_iter().map(|c| c.id).collect();
        // Lues avant : un titre supprimé ne se retrouve plus par son adresse.
        let places = match &c.1 {
            Some(l) => l.places(&ids).await.inspect_err(|e| tracing::warn!("file non relue : {e:#}")).ok(),
            None => None,
        };
        let p = c.0.clone();
        let mut r = sur_disque(move || p.supprimer(id)).await?;
        if let (Some(l), Some((places, joue))) = (&c.1, places) {
            match l.oublier(places, joue).await {
                Ok(n) => r["retires"] = json!(n),
                Err(e) => tracing::warn!("titre supprimé, mais encore dans la file : {e:#}"),
            }
        }
        Ok(r)
    };
    tokio::spawn(travail).await.unwrap_or_else(|e| Err(erreur(StatusCode::INTERNAL_SERVER_ERROR, e)))
}

async fn corbeille(State(p): State<Partage>) -> Result<Json<Value>, Response> {
    sur_disque(move || p.corbeille().map(Ok)).await
}

async fn remettre(State(p): State<Partage>, Path(id): Path<i64>, h: HeaderMap) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    sur_disque(move || p.remettre(id)).await
}

/// Efface pour de bon tout ce que contient la corbeille.
async fn vider(State(p): State<Partage>, h: HeaderMap) -> Result<Json<Value>, Response> {
    autoriser(&h)?;
    sur_disque(move || p.vider(i64::MAX).map(Ok)).await
}

pub fn routeur(p: Partage, l: Option<Arc<Lecteur>>, c: Option<Arc<Chercheur>>) -> Router {
    let mots = Router::new().route("/api/v1/musique/titres/{id}/paroles", get(paroles).post(decaler)).with_state((p.clone(), c));
    let (ordres, file) = tokio::sync::mpsc::channel(16);
    if let Some(l) = &l {
        tokio::spawn(l.clone().suivre_ordres(file));
    }
    let commandes = Router::new()
        .route("/api/v1/musique/ordre", post(ordonner))
        .route("/api/v1/musique/titres/{id}/pochette", get(pochette))
        .route("/api/v1/musique/titres/{id}/supprimer", post(supprimer))
        .route("/api/v1/musique/lecteur", get(etat_lecteur))
        .route("/api/v1/musique/lecteur/direct", get(direct))
        .route("/api/v1/musique/lecteur/file", get(lire_file))
        .route("/api/v1/musique/lecteur/{action}", post(commander))
        .with_state(Commande(p.clone(), l, ordres));
    Router::new()
        .route("/", get(|| async { Html(include_str!("page.html")) }))
        .route("/api/v1/musique/etat", get(etat))
        .route("/api/v1/musique/titres", get(titres))
        .route("/api/v1/musique/titres/{id}/favori", post(marquer_favori))
        .route("/api/v1/musique/titres/{id}/copies", get(copies))
        .route("/api/v1/musique/corbeille", get(corbeille))
        .route("/api/v1/musique/corbeille/vider", post(vider))
        .route("/api/v1/musique/corbeille/{id}/remettre", post(remettre))
        .route("/api/v1/musique/albums", get(albums))
        .route("/api/v1/musique/listes", get(listes).post(creer_liste))
        .route("/api/v1/musique/listes/{id}", post(modifier_liste))
        .route("/api/v1/musique/sans-copie-locale", get(sans_copie_locale))
        .route("/api/v1/musique/doublons", get(doublons))
        .route("/api/v1/musique/historique", get(historique))
        .route("/api/v1/musique/historique/bilan", get(bilan_ecoutes))
        .route("/api/v1/musique/historique/retirer", post(retirer_ecoute))
        .route("/api/v1/musique/passage", post(passer))
        .route("/api/v1/musique/listes/import-sonos", post(importer))
        .with_state(p)
        .merge(commandes)
        .merge(mots)
}
