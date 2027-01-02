//! API HTTP et fichiers de l'éditeur. Pas d'authentification (décision de l'utilisateur du
//! 17/12/2026 : réseau local seulement). En-têtes COOP/COEP sur toutes les réponses : le moteur
//! WASM de l'éditeur GoRules les exige.

use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::{ConnectInfo, FromRequestParts, Path as Chemin, Query, RawQuery, Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

use crate::automatisme::Etat;
use crate::moteur::Moteur;
use crate::registre;
use crate::rejeu;
use crate::runtime::{ErreurApi, Message, Requete};

#[derive(Clone)]
struct Partage {
    tx: mpsc::Sender<Message>,
    ui: PathBuf,
    /// API PromQL de daly-bms-server (historique exporté).
    historique: String,
    /// API du collecteur d'événements (vue Chronologie).
    collecteur: String,
    /// API du planificateur (page Énergie : prévision, plan en ombre).
    planificateur: String,
    /// Moteur des graphes, partagé avec le runtime : un rejeu y évalue le graphe rejoué.
    moteur: Moteur,
    /// Un rejeu à la fois.
    rejeu: std::sync::Arc<tokio::sync::Semaphore>,
}

/// Origine d'une écriture : page (`Referer`), adresse du client et navigateur. Elle devient
/// l'auteur (`par`) du changement publié. L'extraction n'échoue jamais.
struct Origine(String);

impl<S: Send + Sync> FromRequestParts<S> for Origine {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let ip = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip().to_string());
        let texte = |h| parts.headers.get(h).and_then(|v: &HeaderValue| v.to_str().ok());
        Ok(Origine(socle::origine::decrire(texte(header::REFERER), ip.as_deref(), texte(header::USER_AGENT))))
    }
}

async fn demander(e: &Partage, requete: Requete) -> Response {
    match demander_valeur(e, requete).await {
        Ok(v) => Json(v).into_response(),
        Err(r) => r,
    }
}

async fn demander_valeur(e: &Partage, requete: Requete) -> Result<Value, Response> {
    let (reponse, rx) = oneshot::channel();
    if e.tx.send(Message::Api { requete, reponse }).await.is_err() {
        return Err(erreur(StatusCode::SERVICE_UNAVAILABLE, "service arrêté"));
    }
    match rx.await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(ErreurApi { statut, message, details })) => {
            let code = StatusCode::from_u16(statut).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            Err((code, Json(json!({"erreur": message, "details": details}))).into_response())
        }
        Err(_) => Err(erreur(StatusCode::SERVICE_UNAVAILABLE, "service arrêté")),
    }
}

fn erreur(code: StatusCode, message: impl Into<String>) -> Response {
    (code, Json(json!({"erreur": message.into()}))).into_response()
}

/// Lectures du planificateur relayées (`/api/v1/plan/<nom>`).
const ROUTES_PLAN: [&str; 6] = ["etat", "prevision", "qualite", "energie", "ombre", "et-si"];

/// Relaie une lecture vers le collecteur d'événements (boucle locale, GET seulement) : même
/// code et même corps JSON ; 503 s'il est injoignable.
async fn relayer_collecteur(e: &Partage, chemin: &str, requete: Option<String>) -> Response {
    relayer(&e.collecteur, "journal des événements indisponible (santuario-collecteur injoignable)", chemin, requete).await
}

/// Relaie une lecture GET vers un service local ; statut et JSON transmis tels quels.
async fn relayer(base: &str, injoignable: &str, chemin: &str, requete: Option<String>) -> Response {
    let url = match requete.filter(|q| !q.is_empty()) {
        Some(q) => format!("{}{chemin}?{q}", base.trim_end_matches('/')),
        None => format!("{}{chemin}", base.trim_end_matches('/')),
    };
    let client = match reqwest::Client::builder().timeout(std::time::Duration::from_secs(5)).build() {
        Ok(c) => c,
        Err(x) => return erreur(StatusCode::INTERNAL_SERVER_ERROR, x.to_string()),
    };
    let r = match client.get(&url).send().await {
        Ok(r) => r,
        Err(_) => return erreur(StatusCode::SERVICE_UNAVAILABLE, injoignable.to_string()),
    };
    let code = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    match r.json::<Value>().await {
        Ok(v) => (code, Json(v)).into_response(),
        Err(x) => erreur(StatusCode::BAD_GATEWAY, format!("réponse illisible de {base} : {x}")),
    }
}

/// Bilan : période `[debut, fin[` en ms Unix (défaut : de minuit, heure locale, à maintenant).
#[derive(Deserialize)]
struct ParamsBilan {
    debut: Option<i64>,
    fin: Option<i64>,
}

#[derive(Deserialize)]
struct ParamsJournal {
    automatisme: Option<String>,
    /// Période `[debut, fin[` en ms Unix.
    debut: Option<i64>,
    fin: Option<i64>,
    limite: Option<u32>,
    details: Option<bool>,
}

/// Paramètres des routes du socle : filtres (listes séparées par des virgules), format et,
/// pour l'export, la période (`jour` local `AAAA-MM-JJ`, ou `debut`/`fin` en ms Unix) et le pas.
#[derive(Deserialize, Default)]
struct ParamsSocle {
    points: Option<String>,
    objet: Option<String>,
    etiquettes: Option<String>,
    format: Option<String>,
    jour: Option<String>,
    debut: Option<i64>,
    fin: Option<i64>,
    pas_s: Option<u32>,
}

impl ParamsSocle {
    fn filtre(&self) -> registre::Filtre {
        registre::Filtre::depuis_listes(self.points.as_deref(), self.objet.as_deref(), self.etiquettes.as_deref())
    }

    fn csv(&self) -> bool {
        self.format.as_deref() == Some("csv")
    }
}

#[derive(Deserialize)]
struct CorpsEtat {
    etat: Etat,
}

#[derive(Deserialize)]
struct CorpsConsigne {
    valeur: Value,
}

#[derive(Deserialize)]
struct CorpsMode {
    mode: String,
    /// Qui le demande, écrit dans le document (40 caractères au plus).
    par: Option<String>,
}

#[derive(Deserialize)]
struct CorpsVersion {
    version: i64,
}

/// Brouillon rédigé par l'IA : l'automatisme, la demande de l'utilisateur, l'explication.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpsBrouillon {
    contenu: Value,
    demande: String,
    #[serde(default)]
    explication: String,
}

/// Rejeu d'un graphe : `contenu` (brouillon) ou `id` (automatisme enregistré), sur les
/// `jours` derniers jours (7 par défaut) ou sur `[debut, fin[` en ms Unix.
#[derive(Deserialize)]
struct CorpsRejeu {
    contenu: Option<Value>,
    id: Option<String>,
    jours: Option<f64>,
    debut: Option<i64>,
    fin: Option<i64>,
    pas_s: Option<u32>,
}

/// Historique des états d'un objet Matter ou BLE ; période `[debut, fin[` en ms Unix
/// (24 dernières heures par défaut).
#[derive(Deserialize)]
struct ParamsHistorique {
    objet: String,
    cle: Option<String>,
    debut: Option<i64>,
    fin: Option<i64>,
    limite: Option<u32>,
}

async fn rejeu(e: Partage, c: CorpsRejeu) -> Response {
    let fin = c.fin.unwrap_or_else(crate::journal::maintenant_ms);
    let jours = c.jours.unwrap_or(7.0);
    if !(jours > 0.0 && jours <= rejeu::JOURS_MAX as f64) {
        return erreur(StatusCode::UNPROCESSABLE_ENTITY, format!("« jours » : de 0 à {} jours", rejeu::JOURS_MAX));
    }
    let debut = c.debut.unwrap_or(fin - (jours * 86_400_000.0) as i64);
    let Ok(_jeton) = e.rejeu.clone().try_acquire_owned() else {
        return erreur(StatusCode::TOO_MANY_REQUESTS, "un rejeu est déjà en cours : réessayer dans un moment");
    };
    let (reponse, rx) = oneshot::channel();
    if e.tx.send(Message::PreparerRejeu { contenu: c.contenu, id: c.id, debut, fin, reponse }).await.is_err() {
        return erreur(StatusCode::SERVICE_UNAVAILABLE, "service arrêté");
    }
    let preparation = match rx.await {
        Ok(Ok(p)) => p,
        Ok(Err(ErreurApi { statut, message, details })) => {
            let code = StatusCode::from_u16(statut).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            return (code, Json(json!({"erreur": message, "details": details}))).into_response();
        }
        Err(_) => return erreur(StatusCode::SERVICE_UNAVAILABLE, "service arrêté"),
    };
    let periode = rejeu::Periode { debut, fin, pas_s: c.pas_s.unwrap_or(60) };
    match rejeu::rejouer(preparation, &e.moteur, &e.historique, periode).await {
        Ok(v) => Json(v).into_response(),
        Err(m) => erreur(StatusCode::UNPROCESSABLE_ENTITY, m),
    }
}

#[derive(Deserialize)]
struct CorpsSimulation {
    contenu: Value,
    declencheur: Option<Value>,
    entree: Option<Value>,
}

pub fn routeur(
    tx: mpsc::Sender<Message>,
    moteur: Moteur,
    ui: PathBuf,
    historique: String,
    collecteur: String,
    planificateur: String,
    musique: String,
) -> Router {
    let un_rejeu = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
    let e = Partage { tx, ui, historique, collecteur, planificateur, moteur, rejeu: un_rejeu };
    Router::new()
        .route("/api/sante", get(|State(e): State<Partage>| async move { demander(&e, Requete::Sante).await }))
        .route("/api/objets", get(|State(e): State<Partage>| async move { demander(&e, Requete::Objets).await }))
        .route("/api/besoins", get(|State(e): State<Partage>| async move { demander(&e, Requete::Besoins).await }))
        .route(
            "/api/bilan",
            get(|State(e): State<Partage>, Query(p): Query<ParamsBilan>| async move {
                demander(&e, Requete::Bilan { debut: p.debut, fin: p.fin }).await
            }),
        )
        .route("/api/modeles", get(|| async { Json(crate::modeles::liste()) }))
        .route(
            "/api/modeles/{id}",
            get(|Chemin(id): Chemin<String>| async move {
                match crate::modeles::contenu(&id) {
                    Some(c) => Json(c).into_response(),
                    None => erreur(StatusCode::NOT_FOUND, format!("modèle « {id} » inconnu")),
                }
            }),
        )
        .route(
            "/api/programmes/blocs",
            get(|| async {
                match crate::programme::descripteurs_blocs() {
                    Ok(v) => Json(v).into_response(),
                    Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"erreur": e}))).into_response(),
                }
            }),
        )
        .route(
            "/api/maison/mode",
            post(|State(e): State<Partage>, Json(c): Json<CorpsMode>| async move {
                demander(&e, Requete::ModeMaison { mode: c.mode, par: c.par.unwrap_or_else(|| "API".into()) }).await
            }),
        )
        .route(
            "/api/lieux",
            get(|State(e): State<Partage>| async move { demander(&e, Requete::Lieux).await })
                .put(|State(e): State<Partage>, Origine(qui): Origine, Json(v): Json<Value>| async move {
                    demander(&e, Requete::EcrireLieux { lieux: v, qui }).await
                }),
        )
        .route(
            "/api/automatismes",
            get(|State(e): State<Partage>| async move { demander(&e, Requete::Liste).await })
                .post(|State(e): State<Partage>, Origine(qui): Origine, Json(v): Json<Value>| async move {
                    demander(&e, Requete::Creer { contenu: v, qui }).await
                }),
        )
        .route(
            "/api/automatismes/{id}",
            get(|State(e): State<Partage>, Chemin(id): Chemin<String>| async move { demander(&e, Requete::Lire(id)).await })
                .put(|State(e): State<Partage>, Chemin(id): Chemin<String>, Origine(qui): Origine, Json(v): Json<Value>| async move {
                    if v.pointer("/santuario/id").and_then(Value::as_str) != Some(id.as_str()) {
                        return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"erreur": "santuario.id différent de l'adresse"})))
                            .into_response();
                    }
                    demander(&e, Requete::Ecrire { contenu: v, origine: "editeur", qui }).await
                })
                .delete(|State(e): State<Partage>, Chemin(id): Chemin<String>, Origine(qui): Origine| async move {
                    demander(&e, Requete::Supprimer { id, qui }).await
                }),
        )
        .route(
            "/api/automatismes/{id}/etat",
            post(|State(e): State<Partage>, Chemin(id): Chemin<String>, Origine(qui): Origine, Json(c): Json<CorpsEtat>| async move {
                demander(&e, Requete::ChangerEtat { id, etat: c.etat, qui }).await
            }),
        )
        .route(
            "/api/automatismes/{id}/direct",
            get(|State(e): State<Partage>, Chemin(id): Chemin<String>| async move { demander(&e, Requete::Direct(id)).await }),
        )
        .route(
            "/api/automatismes/{id}/consignes/{bloc}",
            axum::routing::put(
                |State(e): State<Partage>,
                 Chemin((id, bloc)): Chemin<(String, String)>,
                 Origine(qui): Origine,
                 Json(c): Json<CorpsConsigne>| async move {
                    demander(&e, Requete::Consigne { id, bloc, valeur: c.valeur, qui }).await
                },
            ),
        )
        .route(
            "/api/automatismes/{id}/courbes/{bloc}",
            get(|State(e): State<Partage>, Chemin((id, bloc)): Chemin<(String, String)>| async move {
                demander(&e, Requete::Courbe { id, bloc }).await
            }),
        )
        .route(
            "/api/automatismes/{id}/versions",
            get(|State(e): State<Partage>, Chemin(id): Chemin<String>| async move { demander(&e, Requete::Versions(id)).await }),
        )
        .route(
            "/api/automatismes/{id}/versions/{v}",
            get(|State(e): State<Partage>, Chemin((id, version)): Chemin<(String, i64)>| async move {
                demander(&e, Requete::Version { id, version }).await
            }),
        )
        .route(
            "/api/automatismes/{id}/restaurer",
            post(|State(e): State<Partage>, Chemin(id): Chemin<String>, Origine(qui): Origine, Json(c): Json<CorpsVersion>| async move {
                demander(&e, Requete::Restaurer { id, version: c.version, qui }).await
            }),
        )
        .route(
            "/api/tester",
            post(|State(e): State<Partage>, Json(v): Json<Value>| async move { demander(&e, Requete::Tester(v)).await }),
        )
        .route(
            "/api/simuler",
            post(|State(e): State<Partage>, Json(c): Json<CorpsSimulation>| async move {
                demander(&e, Requete::Simuler { contenu: c.contenu, declencheur: c.declencheur, entree: c.entree }).await
            }),
        )
        .route("/api/relire", post(|State(e): State<Partage>| async move { demander(&e, Requete::Relire).await }))
        .route(
            "/api/brouillons",
            post(|State(e): State<Partage>, Origine(qui): Origine, Json(c): Json<CorpsBrouillon>| async move {
                demander(&e, Requete::Brouillon { contenu: c.contenu, demande: c.demande, explication: c.explication, qui }).await
            }),
        )
        .route("/api/rejeu", post(|State(e): State<Partage>, Json(c): Json<CorpsRejeu>| async move { rejeu(e, c).await }))
        .route(
            "/api/historique",
            get(|State(e): State<Partage>, Query(p): Query<ParamsHistorique>| async move {
                let fin = p.fin.unwrap_or_else(crate::journal::maintenant_ms);
                let debut = p.debut.unwrap_or(fin - 86_400_000);
                demander(&e, Requete::Historique { objet: p.objet, cle: p.cle, debut, fin, limite: p.limite.unwrap_or(1000) }).await
            }),
        )
        .route(
            "/api/journal",
            get(|State(e): State<Partage>, Query(p): Query<ParamsJournal>| async move {
                demander(
                    &e,
                    Requete::Journal {
                        automatisme: p.automatisme,
                        debut: p.debut,
                        fin: p.fin,
                        limite: p.limite.unwrap_or(100),
                        details: p.details.unwrap_or(false),
                    },
                )
                .await
            }),
        )
        .route(
            "/api/v1/socle/registre",
            get(|State(e): State<Partage>, Query(p): Query<ParamsSocle>| async move { routes_socle::registre(&e, p).await }),
        )
        .route(
            "/api/v1/socle/valeurs",
            get(|State(e): State<Partage>, Query(p): Query<ParamsSocle>| async move { routes_socle::valeurs(&e, p).await }),
        )
        .route(
            "/api/v1/socle/export",
            get(|State(e): State<Partage>, Query(p): Query<ParamsSocle>| async move { routes_socle::export(&e, p).await }),
        )
        .route(
            "/api/v1/socle/evenements",
            get(|State(e): State<Partage>, RawQuery(q): RawQuery| async move {
                relayer_collecteur(&e, "/api/v1/socle/evenements", q).await
            }),
        )
        .route(
            "/api/v1/socle/traces",
            get(|State(e): State<Partage>, RawQuery(q): RawQuery| async move {
                relayer_collecteur(&e, "/api/v1/socle/traces", q).await
            }),
        )
        .route(
            "/api/v1/plan/{nom}",
            get(|State(e): State<Partage>, Chemin(nom): Chemin<String>, RawQuery(q): RawQuery| async move {
                if !ROUTES_PLAN.contains(&nom.as_str()) {
                    return erreur(StatusCode::NOT_FOUND, format!("/api/v1/plan/{nom} inconnu"));
                }
                let injoignable = "prévision et plan indisponibles (santuario-planificateur injoignable)";
                relayer(&e.planificateur, injoignable, &format!("/api/v1/plan/{nom}"), q).await
            }),
        )
        .merge(interface_commune())
        .merge(crate::musique::routeur(musique))
        .fallback(fichier)
        .layer(middleware::from_fn(entetes))
        .with_state(e)
}

/// `/socle/…` : thème, menu, icônes et police communs aux pages de la maison (socle, phase 7).
fn interface_commune() -> Router<Partage> {
    socle::interface::RESSOURCES.iter().fold(Router::new(), |r, f| {
        r.route(
            f.chemin,
            get(move || async move { ([(header::CONTENT_TYPE, f.genre), (header::CACHE_CONTROL, f.cache)], f.corps) }),
        )
    })
}

async fn entetes(req: Request, next: Next) -> Response {
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    h.insert("cross-origin-embedder-policy", HeaderValue::from_static("require-corp"));
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    r
}

fn type_mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

const ATTENTE: &str = "<!DOCTYPE html><html lang=\"fr\"><meta charset=\"utf-8\"><title>home-rules</title>\
<body style=\"font-family:sans-serif;margin:2em\"><h1>Moteur de règles de la maison</h1>\
<p>Éditeur non installé. API : <a href=\"/api/sante\">/api/sante</a>, <a href=\"/api/automatismes\">/api/automatismes</a>, \
<a href=\"/api/objets\">/api/objets</a>, <a href=\"/api/journal\">/api/journal</a>.</p></body></html>";

/// Fichiers construits de l'éditeur ; une adresse sans extension rend `index.html` (page
/// unique). Les chemins qui sortent du dossier sont refusés.
async fn fichier(State(e): State<Partage>, uri: Uri) -> Response {
    let rel = uri.path().trim_start_matches('/');
    let rel = Path::new(rel);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut p = e.ui.join(rel);
    if rel.as_os_str().is_empty() || (rel.extension().is_none() && !p.is_file()) {
        // L'éditeur graphique des programmes (F14) a sa propre page, sous /programmes.
        p = e.ui.join(if rel.starts_with("programmes") { "programmes/index.html" } else { "index.html" });
    }
    match tokio::fs::read(&p).await {
        Ok(octets) => {
            let cache = if p.file_name().is_some_and(|n| n == "index.html") { "no-cache" } else { "max-age=86400" };
            Response::builder()
                .header(header::CONTENT_TYPE, type_mime(&p))
                .header(header::CACHE_CONTROL, cache)
                .body(Body::from(octets))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) if p.ends_with("index.html") => {
            ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], ATTENTE).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Routes du socle de supervision : registre des points, valeurs qualifiées, export de
/// l'historique (séries de daly-bms-server). Lecture seule.
mod routes_socle {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use axum::http::{header, StatusCode};
    use axum::response::{IntoResponse, Response};
    use axum::Json;
    use chrono::{Local, NaiveDate, SecondsFormat, TimeZone};
    use serde_json::{json, Value};
    use socle::qualite::ReleveValeurs;
    use socle::registre::{Point, Registre};
    use socle::Service;

    use super::{demander_valeur, erreur, ParamsSocle, Partage};
    use crate::registre::{champ_csv, registre_csv, releve_csv, requalifier};
    use crate::runtime::Requete;

    /// Période la plus longue d'un export.
    const PERIODE_MAX_MS: i64 = 31 * 86_400_000;
    /// Pas le plus fin (s).
    const PAS_MIN_S: u32 = 10;
    /// Points par série : limite de `query_range` de daly-bms-server.
    const POINTS_PAR_SERIE_MAX: i64 = 11_000;
    /// Lignes d'un export.
    const LIGNES_MAX: i64 = 2_000_000;

    fn csv(texte: String, nom: &str) -> Response {
        let fichier = format!("{nom}-{}.csv", Local::now().format("%Y%m%d-%H%M"));
        (
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
                (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{fichier}\"")),
            ],
            // Marque d'ordre UTF-8 : accents lus correctement par les tableurs.
            format!("\u{feff}{texte}"),
        )
            .into_response()
    }

    fn lire<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, Response> {
        serde_json::from_value(v).map_err(|e| erreur(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
    }

    pub async fn registre(e: &Partage, p: ParamsSocle) -> Response {
        let v = match demander_valeur(e, Requete::Socle { filtre: p.filtre(), valeurs: false }).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        if !p.csv() {
            return Json(v).into_response();
        }
        match lire::<Registre>(v) {
            Ok(r) => csv(registre_csv(&r), "socle-registre"),
            Err(r) => r,
        }
    }

    /// Âge de chaque source de daly-bms-server ; vide s'il ne répond pas (la qualité reste
    /// alors celle des messages MQTT).
    async fn ages_sources(base: &str) -> BTreeMap<String, f64> {
        let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(3)).build() else { return BTreeMap::new() };
        let url = format!("{}/api/v1/query", base.trim_end_matches('/'));
        let Ok(rep) = client.get(url).query(&[("query", "source_last_update_age_seconds")]).send().await else {
            return BTreeMap::new();
        };
        let Ok(corps) = rep.json::<Value>().await else { return BTreeMap::new() };
        corps
            .pointer("/data/result")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| {
                        let s = r.pointer("/metric/source")?.as_str()?.to_string();
                        let age = r.pointer("/value/1")?.as_str()?.parse::<f64>().ok()?;
                        age.is_finite().then_some((s, age))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub async fn valeurs(e: &Partage, p: ParamsSocle) -> Response {
        let mut v = match demander_valeur(e, Requete::Socle { filtre: p.filtre(), valeurs: true }).await {
            Ok(v) => v,
            Err(r) => return r,
        };
        let (Some(r), Some(vals)) = (v.get_mut("registre").map(Value::take), v.get_mut("valeurs").map(Value::take)) else {
            return erreur(StatusCode::INTERNAL_SERVER_ERROR, "réponse du service incomplète");
        };
        let (r, mut vals) = match (lire::<Registre>(r), lire::<ReleveValeurs>(vals)) {
            (Ok(r), Ok(v)) => (r, v),
            (Err(x), _) | (_, Err(x)) => return x,
        };
        if r.points.iter().any(|p| p.source.service == Service::DalyBmsServer) {
            requalifier(&r, &mut vals, &ages_sources(&e.historique).await);
        }
        if p.csv() {
            csv(releve_csv(&r, &vals), "socle-valeurs")
        } else {
            Json(vals).into_response()
        }
    }

    /// Début et fin (exclue) en ms Unix.
    fn periode(p: &ParamsSocle) -> Result<(i64, i64), String> {
        if let Some(j) = &p.jour {
            let d = NaiveDate::parse_from_str(j, "%Y-%m-%d").map_err(|_| format!("jour « {j} » : attendu AAAA-MM-JJ"))?;
            let minuit = |d: NaiveDate| -> Result<i64, String> {
                let n = d.and_hms_opt(0, 0, 0).ok_or("date invalide")?;
                Local.from_local_datetime(&n).earliest().map(|t| t.timestamp_millis()).ok_or_else(|| "date invalide".into())
            };
            let suivant = d.succ_opt().ok_or("date invalide")?;
            return Ok((minuit(d)?, minuit(suivant)?));
        }
        match (p.debut, p.fin) {
            (Some(d), Some(f)) => Ok((d, f)),
            (Some(d), None) => Ok((d, Local::now().timestamp_millis())),
            _ => Err("période absente : `jour=AAAA-MM-JJ`, ou `debut` (et `fin`) en ms Unix".into()),
        }
    }

    fn horodatage(ts_ms: i64) -> String {
        Local
            .timestamp_millis_opt(ts_ms)
            .single()
            .map(|t| t.to_rfc3339_opts(SecondsFormat::Secs, false))
            .unwrap_or_default()
    }

    /// Une série lue : identifiant affiché (point, plus les étiquettes si la série en rend
    /// plusieurs) et valeurs `[ts_ms, texte]`.
    struct Serie {
        id: String,
        valeurs: Vec<(i64, String)>,
    }

    async fn lire_serie(
        client: &reqwest::Client,
        base: &str,
        point: &Point,
        serie: &str,
        debut_s: i64,
        fin_s: i64,
        pas_s: u32,
    ) -> Result<Vec<Serie>, String> {
        let url = format!("{}/api/v1/query_range", base.trim_end_matches('/'));
        let rep = client
            .get(url)
            .query(&[
                ("query", serie.to_string()),
                ("start", debut_s.to_string()),
                ("end", fin_s.to_string()),
                ("step", pas_s.to_string()),
            ])
            .send()
            .await
            .map_err(|e| format!("historique injoignable : {e}"))?;
        let corps: Value = rep.json().await.map_err(|e| format!("réponse illisible : {e}"))?;
        if corps.get("status").and_then(Value::as_str) != Some("success") {
            return Err(corps.get("error").and_then(Value::as_str).unwrap_or("erreur de l'historique").to_string());
        }
        let resultats = corps.pointer("/data/result").and_then(Value::as_array).cloned().unwrap_or_default();
        let plusieurs = resultats.len() > 1;
        Ok(resultats
            .iter()
            .map(|r| {
                let mut id = point.id.clone();
                if plusieurs {
                    let mut m = r.get("metric").cloned().unwrap_or(Value::Null);
                    if let Some(o) = m.as_object_mut() {
                        o.remove("__name__");
                    }
                    id.push_str(&m.to_string());
                }
                let valeurs = r
                    .get("values")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| {
                                let ts = x.get(0)?.as_f64()?;
                                let v = x.get(1)?.as_str()?;
                                Some(((ts * 1000.0).round() as i64, v.to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Serie { id, valeurs }
            })
            .collect())
    }

    pub async fn export(e: &Partage, p: ParamsSocle) -> Response {
        let (debut, fin) = match periode(&p) {
            Ok(x) => x,
            Err(m) => return erreur(StatusCode::UNPROCESSABLE_ENTITY, m),
        };
        let pas = p.pas_s.unwrap_or(60);
        if pas < PAS_MIN_S {
            return erreur(StatusCode::UNPROCESSABLE_ENTITY, format!("pas_s : au moins {PAS_MIN_S} s"));
        }
        if fin <= debut || fin - debut > PERIODE_MAX_MS {
            return erreur(StatusCode::UNPROCESSABLE_ENTITY, "période vide, ou de plus de 31 jours");
        }
        let par_serie = (fin - debut) / 1000 / i64::from(pas);
        if par_serie > POINTS_PAR_SERIE_MAX {
            return erreur(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("{par_serie} valeurs par série : au plus {POINTS_PAR_SERIE_MAX}, augmenter pas_s"),
            );
        }
        let r: Registre = match demander_valeur(e, Requete::Socle { filtre: p.filtre(), valeurs: false }).await {
            Ok(v) => match lire(v) {
                Ok(r) => r,
                Err(x) => return x,
            },
            Err(x) => return x,
        };
        let points: Vec<&Point> = r.points.iter().filter(|p| p.source.serie.is_some()).collect();
        if points.is_empty() {
            return erreur(StatusCode::UNPROCESSABLE_ENTITY, "aucun des points demandés n'a d'historique (série)");
        }
        if par_serie * points.len() as i64 > LIGNES_MAX {
            return erreur(StatusCode::UNPROCESSABLE_ENTITY, format!("plus de {LIGNES_MAX} lignes : réduire la période ou les points"));
        }
        let client = match reqwest::Client::builder().timeout(Duration::from_secs(30)).build() {
            Ok(c) => c,
            Err(x) => return erreur(StatusCode::INTERNAL_SERVER_ERROR, x.to_string()),
        };
        // `query_range` inclut la fin : dernier pas avant la fin exclue.
        let (debut_s, fin_s) = (debut / 1000, (fin / 1000 - i64::from(pas)).max(debut / 1000));
        let mut lues: Vec<(&Point, Serie)> = Vec::new();
        let mut erreurs = Vec::new();
        for pt in &points {
            let serie = pt.source.serie.as_deref().unwrap_or_default();
            match lire_serie(&client, &e.historique, pt, serie, debut_s, fin_s, pas).await {
                Ok(s) => lues.extend(s.into_iter().map(|s| (*pt, s))),
                Err(m) => erreurs.push(json!({"point": pt.id, "serie": serie, "erreur": m})),
            }
        }
        if lues.is_empty() && !erreurs.is_empty() {
            return (StatusCode::BAD_GATEWAY, Json(json!({"erreur": "historique indisponible", "details": erreurs})))
                .into_response();
        }
        let unite = |pt: &Point| -> String {
            pt.unite.as_ref().and_then(|u| serde_json::to_value(u).ok()).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
        };
        if p.csv() {
            let mut s = String::from("horodatage,ts_ms,point,valeur,unite\r\n");
            for (pt, serie) in &lues {
                let u = unite(pt);
                for (ts, v) in &serie.valeurs {
                    s.push_str(&format!("{},{ts},{},{},{}\r\n", horodatage(*ts), champ_csv(&serie.id), champ_csv(v), champ_csv(&u)));
                }
            }
            let mut rep = csv(s, "socle-export");
            if let Ok(h) = erreurs.len().to_string().parse() {
                rep.headers_mut().insert("x-socle-erreurs", h);
            }
            return rep;
        }
        Json(json!({
            "debut": debut,
            "fin": fin,
            "pas_s": pas,
            "series": lues.iter().map(|(pt, s)| json!({
                "id": s.id,
                "point": pt.id,
                "nom": pt.nom,
                "unite": unite(pt),
                "serie": pt.source.serie,
                "valeurs": s.valeurs.iter().map(|(ts, v)| json!([ts, v.parse::<f64>().ok().filter(|x| x.is_finite())])).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "erreurs": erreurs,
        }))
        .into_response()
    }
}
