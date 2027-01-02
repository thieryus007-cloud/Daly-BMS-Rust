//! Serveur HTTP : flux, routes de lecture, préférences, interface. En-têtes et règles d'écriture :
//! docs/dashboards/01-architecture.md § 11 et 12.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tower::ServiceExt;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;

use crate::direct::{self, analyser};
use crate::preferences::{self, Ecriture};
use crate::releves::Maison;
use crate::{cameras, evenements, https, journal, lecteur, lectures, notifications, plans, pourquoi, radars, reglages, reseau, sauvegardes, suivi, VERSION};

const FLUX_MAX: usize = 24;
const CORPS_MAX: usize = 32 * 1024;
type Etat = State<Arc<Maison>>;

/// Toute erreur est une phrase en français.
#[derive(Debug)]
pub struct Erreur(pub StatusCode, pub String);
impl IntoResponse for Erreur {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"erreur": self.1}))).into_response()
    }
}
pub fn erreur(code: StatusCode, message: impl Into<String>) -> Erreur {
    Erreur(code, message.into())
}
pub fn interne(e: anyhow::Error) -> Erreur {
    tracing::error!("{e:#}");
    erreur(StatusCode::INTERNAL_SERVER_ERROR, "Le service a rencontré une erreur.")
}

pub fn routeur(m: Arc<Maison>) -> Router {
    let api = Router::new()
        .route("/direct", get(flux))
        .route("/direct/{id}/sujets", post(sujets))
        .route("/etat", get(etat))
        .route("/instantane", get(instantane))
        .route("/preferences", get(|State(m): Etat| async move { Json(m.preferences_ou_defaut()) }))
        .route("/preferences/{cle}", put(ecrire_preference))
        .route("/https", get(https::dire))
        .route("/notifications", get(notifications::lister).post(notifications::abonner))
        .route("/notifications/{id}", delete(notifications::desabonner))
        .route("/notifications/{id}/essai", post(notifications::essayer))
        .route("/commande", post(suivi::commander))
        .route("/commandes", get(suivi::lister))
        .route("/energie/jours", get(lectures::energie_jours))
        .route("/energie/mois", get(lectures::energie_mois))
        .route("/energie/et-si", get(lectures::et_si))
        .route("/historique", get(lectures::courbes))
        .route("/cameras/{id}/image", get(cameras::image))
        .route("/cameras/{id}/direct", get(cameras::direct))
        .route("/plans", get(plans::sommaire))
        .route("/plans/{fichier}", get(plans::fichier))
        .route("/ruban", get(lectures::ruban_jour))
        .route("/radars", post(radars::ajouter))
        .route("/radars/essai", post(radars::essayer))
        .route("/radars/{id}", put(radars::changer).delete(radars::retirer))
        .route("/radars/{id}/{quoi}", get(radars::lire).put(radars::ecrire).post(radars::redemarrer))
        .route("/reseau/moi", get(reseau::moi))
        .route("/reseau/mode", post(reseau::choisir))
        .route("/reseau/appareils/{id}", put(reseau::noter))
        .route("/sauvegardes/{cle}", post(sauvegardes::demander).put(sauvegardes::regler))
        .route("/evenements", get(evenements::lister))
        .route("/pourquoi", get(pourquoi::expliquer))
        .route("/automatismes/{id}/reglages", get(reglages::lire))
        .route("/automatismes/{id}/journal", get(journal::lire))
        .route("/musique/{quoi}", get(lecteur::bibliotheque))
        .route("/musique/ranger", post(lecteur::ranger))
        .route("/musique/copies/{id}", get(lecteur::copies))
        .route("/musique/supprimer/{id}", post(lecteur::supprimer))
        .route("/musique/remettre/{id}", post(lecteur::remettre))
        .route("/musique/paroles/{id}", get(lecteur::paroles).post(lecteur::decaler))
        .route("/musique/pochette/{id}", get(lecteur::pochette));
    Router::new()
        .nest("/api/v1/maison", api)
        .route("/socle/design-tokens.css", get(|| async { statique("text/css; charset=utf-8", socle::interface::JETONS_CSS.as_bytes()) }))
        .route("/socle/inter.woff2", get(|| async { statique("font/woff2", socle::interface::POLICE_WOFF2) }))
        .route("/maison.crt", get(https::autorite))
        .fallback(fichier)
        .layer(CompressionLayer::new().compress_when(DefaultPredicate::new().and(NotForContentType::const_new("multipart/"))))
        .layer(DefaultBodyLimit::max(CORPS_MAX))
        .layer(middleware::from_fn(garder))
        .with_state(m)
}

/// Hôte de la requête, sans le port, s'il a une forme normale.
fn hote(h: &HeaderMap) -> Option<&str> {
    let complet = h.get(header::HOST)?.to_str().ok()?;
    let nom = complet.rsplit_once(':').filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit())).map_or(complet, |x| x.0);
    (!nom.is_empty() && nom.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')).then_some(nom)
}

/// Une page d'un autre site ne peut rien écrire ici.
fn ecriture_permise(h: &HeaderMap) -> Result<(), &'static str> {
    let lire = |n: &str| h.get(n).and_then(|x| x.to_str().ok());
    if lire("x-santuario") != Some("1") {
        return Err("En-tête X-Santuario attendu.");
    }
    if let Some(o) = lire("origin") {
        if o.split_once("://").map(|x| x.1) != lire("host") {
            return Err("Demande venue d'un autre site : refusée.");
        }
    }
    Ok(())
}

/// Règles d'écriture à l'entrée, en-têtes de sécurité à la sortie.
async fn garder(r: Request, suite: Next) -> Response {
    let cadre = hote(r.headers()).map_or("'none'".to_string(), |h| format!("http://{h}:8080"));
    let refus = (!matches!(*r.method(), Method::GET | Method::HEAD)).then(|| ecriture_permise(r.headers()).err()).flatten();
    let mut rep = match refus {
        Some(e) => erreur(StatusCode::FORBIDDEN, e).into_response(),
        None => suite.run(r).await,
    };
    let csp = format!(
        "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-src {cadre}; object-src 'none'; base-uri 'self'; form-action 'none'; frame-ancestors 'self'"
    );
    let h = rep.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, csp.parse().expect("CSP"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    h.insert("permissions-policy", HeaderValue::from_static("camera=(), geolocation=()"));
    h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    rep
}

fn statique(genre: &'static str, octets: &'static [u8]) -> Response {
    ([(header::CONTENT_TYPE, genre), (header::CACHE_CONTROL, "public, max-age=3600")], octets).into_response()
}

// ── Flux direct ───────────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct Sujets {
    #[serde(default)]
    sujets: String,
}

async fn flux(State(m): Etat, Query(d): Query<Sujets>) -> Result<Response, Erreur> {
    let s = analyser(&d.sujets).map_err(|e| erreur(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    if m.magasin.pages() >= FLUX_MAX {
        return Err(erreur(StatusCode::SERVICE_UNAVAILABLE, "Trop d’écrans ouverts."));
    }
    let vie = KeepAlive::new().interval(Duration::from_secs(15)).event(Event::default().event("battement").data("{}"));
    let mut r = Sse::new(direct::flux(m.magasin.clone(), s, VERSION, m.config.commandes.actives)).keep_alive(vie).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    Ok(r)
}

async fn sujets(State(m): Etat, Path(id): Path<u64>, Json(d): Json<Sujets>) -> Result<StatusCode, Erreur> {
    let s = analyser(&d.sujets).map_err(|e| erreur(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    if m.magasin.changer(id, s) { Ok(StatusCode::NO_CONTENT) } else { Err(erreur(StatusCode::NOT_FOUND, "Flux inconnu : à rouvrir.")) }
}

async fn instantane(State(m): Etat, Query(d): Query<Sujets>) -> Result<Json<Value>, Erreur> {
    let s = analyser(&d.sujets).map_err(|e| erreur(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    let doc = |s| m.magasin.dernier(s).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    Ok(Json(s.into_iter().map(|s| (s.to_string(), doc(s))).collect::<Map<_, _>>().into()))
}

// ── État, préférences ─────────────────────────────────────────────────────────────────────

async fn etat(State(m): Etat) -> Response {
    let base = m.base.faire(|c| c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))).await.is_ok();
    let code = if base && m.prete() { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    let j = json!({
        "service": "santuario-maison", "commit": VERSION, "demarre_ts": m.demarre_ts, "commandes": m.config.commandes.actives,
        "pages": m.magasin.pages(), "sources": m.amont.resume(),
    });
    (code, Json(j)).into_response()
}

#[derive(Deserialize)]
struct NouvellePreference {
    version: i64,
    valeur: Value,
}

async fn ecrire_preference(State(m): Etat, Path(cle): Path<String>, Json(n): Json<NouvellePreference>) -> Result<Response, Erreur> {
    preferences::controler(&cle, &n.valeur).map_err(|e| erreur(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    match preferences::ecrire(&m.base, &cle, n.version, &n.valeur).await.map_err(interne)? {
        Ecriture::Faite(v) => {
            m.poser_preferences(preferences::lire(&m.base).await.map_err(interne)?);
            Ok(Json(json!({"version": v})).into_response())
        }
        Ecriture::Conflit(p) => Ok((StatusCode::CONFLICT, Json(json!({"erreur": "La liste a changé sur un autre écran.", "version": p.version, "valeur": p.valeur}))).into_response()),
    }
}

// ── Interface ─────────────────────────────────────────────────────────────────────────────

/// Fichier de l'interface ; toute autre adresse sans extension est un écran, donc `index.html`.
async fn fichier(State(m): Etat, r: Request) -> Response {
    let chemin = r.uri().path().to_string();
    let absent = || erreur(StatusCode::NOT_FOUND, "Adresse inconnue.").into_response();
    if !matches!(*r.method(), Method::GET | Method::HEAD) || chemin == "/api" || chemin.starts_with("/api/") || chemin.starts_with("/socle/") {
        return absent();
    }
    let ui = &m.config.http.ui;
    if !chemin.rsplit('/').next().unwrap_or("").contains('.') {
        return match tokio::fs::read(ui.join("index.html")).await {
            Ok(page) => ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], page).into_response(),
            Err(_) => erreur(StatusCode::SERVICE_UNAVAILABLE, "Interface absente.").into_response(),
        };
    }
    let mut rep = ServeDir::new(ui).append_index_html_on_directories(false).oneshot(r).await.into_response();
    if rep.status() == StatusCode::NOT_FOUND {
        return absent();
    }
    let duree = if chemin.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    rep.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(duree));
    rep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::Base;
    use std::future::IntoFuture;

    async fn service(nom: &str) -> (String, Arc<Maison>, reqwest::Client) {
        let ui = std::env::temp_dir().join(format!("maison-ui-{}-{nom}", std::process::id()));
        std::fs::create_dir_all(ui.join("assets")).unwrap();
        std::fs::write(ui.join("index.html"), "<!doctype html>écran").unwrap();
        std::fs::write(ui.join("assets/a-1.js"), "x".repeat(4000)).unwrap();
        let mut c = crate::config::essai();
        c.plans.dossier = ui.join("plans");
        c.http.ui = ui;
        c.amont.daly = "http://127.0.0.1:9".into();
        (c.amont.home_rules, c.amont.energy_manager) = (c.amont.daly.clone(), c.amont.daly.clone());
        let m = Maison::nouvelle(c, Base::memoire()).await.unwrap();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(axum::serve(l, routeur(m.clone())).into_future());
        (base, m, reqwest::Client::new())
    }

    #[tokio::test]
    async fn fichiers_ecrans_et_en_tetes() {
        let (b, _, c) = service("fichiers").await;
        let lire = |p: &str| c.get(format!("{b}{p}")).header("accept-encoding", "gzip").send();
        for p in ["/", "/pieces/etage-3-chambre-2", "/energie"] {
            let r = lire(p).await.unwrap();
            assert_eq!((r.status().as_u16(), &r.headers()["cache-control"]), (200, &HeaderValue::from_static("no-cache")), "{p}");
            let csp = r.headers()["content-security-policy"].to_str().unwrap().to_string();
            assert!(csp.contains("frame-src http://127.0.0.1:8080;") && csp.starts_with("default-src 'self'"), "{csp}");
            assert_eq!((&r.headers()["x-content-type-options"], &r.headers()["referrer-policy"]), (&HeaderValue::from_static("nosniff"), &HeaderValue::from_static("same-origin")));
        }
        let r = lire("/assets/a-1.js").await.unwrap();
        assert!(r.headers()["cache-control"].to_str().unwrap().contains("immutable") && r.headers()["content-encoding"] == "gzip");
        assert_eq!(lire("/socle/inter.woff2").await.unwrap().headers()["content-type"], "font/woff2");
        for p in ["/api/v1/maison/inconnu", "/api/x", "/absent.js", "/../../config.toml", "/socle/autre.css"] {
            let r = lire(p).await.unwrap();
            // Le client simplifie « /../.. » : reste une adresse inconnue.
            assert_eq!(r.status(), 404, "{p}");
            assert_eq!(r.headers()["content-type"], "application/json", "{p}");
        }
        assert_eq!(lire("/api/v1/maison/etat").await.unwrap().status(), 503, "aucun relevé n'a abouti");
    }

    #[tokio::test]
    async fn plans_et_maquette() {
        let (b, m, c) = service("plans").await;
        let lire = |p: &str| c.get(format!("{b}/api/v1/maison/plans{p}")).send();
        assert_eq!(lire("").await.unwrap().json::<Value>().await.unwrap(), json!({"niveaux": []}), "pas de maquette : rien à dire");
        let d = &m.config.plans.dossier;
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("maquette.json"), r#"{"modele":"maquette.glb"}"#).unwrap();
        std::fs::write(d.join("maquette.glb"), "glTF").unwrap();
        std::fs::write(d.join("prive.txt"), "non").unwrap();
        assert_eq!(lire("").await.unwrap().json::<Value>().await.unwrap()["modele"], "maquette.glb");
        let r = lire("/maquette.glb").await.unwrap();
        assert_eq!((r.status().as_u16(), &r.headers()["cache-control"], &r.headers()["content-type"]), (200, &HeaderValue::from_static("no-cache"), &HeaderValue::from_static("model/gltf-binary")));
        let date = r.headers()["last-modified"].clone();
        let r = c.get(format!("{b}/api/v1/maison/plans/maquette.glb")).header("if-modified-since", date).send().await.unwrap();
        assert_eq!(r.status(), 304, "inchangée : rien à renvoyer");
        for p in ["/absent.glb", "/prive.txt", "/maquette.json", "/..%2Findex.html"] {
            let r = lire(p).await.unwrap();
            assert_eq!((r.status().as_u16(), &r.headers()["content-type"]), (404, &HeaderValue::from_static("application/json")), "{p}");
        }
        std::fs::write(d.join("maquette.json"), "{").unwrap();
        assert_eq!(lire("").await.unwrap().status(), 500, "sommaire illisible");
    }

    #[tokio::test]
    async fn flux_ni_compresse_ni_garde() {
        let (b, m, c) = service("flux").await;
        let ouvrir = || c.get(format!("{b}/api/v1/maison/direct?sujets=points")).header("accept-encoding", "gzip").send();
        let r = ouvrir().await.unwrap();
        assert_eq!((r.headers()["content-type"].to_str().unwrap(), r.headers()["cache-control"].to_str().unwrap()), ("text/event-stream", "no-store"));
        assert!(!r.headers().contains_key("content-encoding"));
        assert_eq!(c.get(format!("{b}/api/v1/maison/direct?sujets=x")).send().await.unwrap().status(), 422);
        let mut ouverts = vec![r];
        while ouverts.len() < FLUX_MAX {
            ouverts.push(ouvrir().await.unwrap());
        }
        assert_eq!((m.magasin.pages(), ouvrir().await.unwrap().status().as_u16()), (FLUX_MAX, 503));
    }

    #[tokio::test]
    async fn ecritures_protegees_et_preferences() {
        let (b, m, c) = service("ecritures").await;
        let u = format!("{b}/api/v1/maison/preferences/favoris");
        let defaut: Value = c.get(format!("{b}/api/v1/maison/preferences")).send().await.unwrap().json().await.unwrap();
        assert_eq!(defaut["favoris"], json!({"version": 0, "valeur": m.config.maison.favoris}), "à défaut, ceux de la configuration");
        let corps = json!({"version": 0, "valeur": ["matter:2"]});
        assert_eq!(c.put(&u).json(&corps).send().await.unwrap().status(), 403, "sans en-tête");
        assert_eq!(c.put(&u).header("x-santuario", "1").header("origin", "http://ailleurs").json(&corps).send().await.unwrap().status(), 403);
        let ici = |v: Value| c.put(&u).header("x-santuario", "1").header("origin", &b).json(&v).send();
        let r = ici(corps.clone()).await.unwrap();
        assert_eq!((r.status().as_u16(), r.json::<Value>().await.unwrap()), (200, json!({"version": 1})));
        let r = ici(corps).await.unwrap();
        assert_eq!(r.status(), 409);
        assert_eq!(r.json::<Value>().await.unwrap()["valeur"], json!(["matter:2"]));
        assert_eq!(ici(json!({"version": 1, "valeur": "x"})).await.unwrap().status(), 422);
        assert_eq!(ici(json!({"version": 1, "valeur": ["x".repeat(40_000)]})).await.unwrap().status(), 413);
        assert_eq!(m.preferences()["favoris"].version, 1);
    }

    #[tokio::test]
    async fn commandes_par_la_route() {
        let (b, _, c) = service("commandes").await;
        let u = format!("{b}/api/v1/maison/commande");
        let d = json!({"objet": "matter:8", "cle": "on", "valeur": false, "id_client": "x"});
        assert_eq!(c.post(&u).json(&d).send().await.unwrap().status(), 403, "sans en-tête");
        let r = c.post(&u).header("x-santuario", "1").json(&d).send().await.unwrap();
        assert_eq!((r.status().as_u16(), r.json::<Value>().await.unwrap()["erreur"].as_str().unwrap().contains("pas encore en service")), (403, true), "désactivées par défaut");
        assert_eq!(c.post(&u).header("x-santuario", "1").json(&json!({"objet": "matter:8"})).send().await.unwrap().status(), 422);
        assert_eq!(c.get(format!("{b}/api/v1/maison/commandes?objet=matter:8")).send().await.unwrap().json::<Value>().await.unwrap(), json!([]));
    }

    #[tokio::test]
    async fn journal_et_pourquoi_refuses() {
        let (b, m, c) = service("journal").await;
        let t = crate::horloge::maintenant_ms();
        let code = |q: String| { let r = c.get(format!("{b}/api/v1/maison/{q}")).send(); async { r.await.unwrap().status().as_u16() } };
        assert_eq!((code("evenements".into()).await, code("evenements?types=alarme_resolue,autre".into()).await, code(format!("evenements?debut={}", t - 40 * 86_400_000)).await), (502, 422, 422), "amont muet ; type inconnu ; trop ancien");
        assert_eq!((code("pourquoi?objet=matter:2".into()).await, code(format!("pourquoi?objet=matter:2&instant={}", t - 40 * 86_400_000)).await), (503, 422), "registre pas encore lu ; trop ancien");
        // Une porte ne se commande pas : aucune clé, aucun objet.
        for objet in ["acces:porte", "acces:gache"] {
            let d = json!({"objet": objet, "cle": "impulsion", "valeur": true, "id_client": "x"});
            assert!(c.post(format!("{b}/api/v1/maison/commande")).header("x-santuario", "1").json(&d).send().await.unwrap().status().is_client_error());
        }
        assert_eq!(crate::sujets::construire("acces", &m.amonts(), &m.config, t).unwrap()["commande"], false);
    }

    #[tokio::test]
    async fn jours_d_energie() {
        let (b, m, c) = service("jours").await;
        m.base.faire(|c| c.execute("INSERT INTO energie_jour VALUES('2026-12-24','pv_kwh',22.47,1),('2026-12-24','perdu_kwh',NULL,1)", [])).await.unwrap();
        let lire = |q: &str| c.get(format!("{b}/api/v1/maison/energie/jours?{q}")).send();
        let j: Value = lire("debut=2026-12-01&fin=2026-12-25").await.unwrap().json().await.unwrap();
        assert_eq!(j, json!({"jours": [{"jour": "2026-12-24", "complet": true, "valeurs": {"pv_kwh": 22.47, "perdu_kwh": null}}], "premier": "2026-12-24"}));
        let r = lire("debut=2026-12-01&fin=2026-12-25&format=csv").await.unwrap();
        assert!(r.headers()["content-disposition"].to_str().unwrap().contains("energie-2026-12.csv"));
        assert!(r.text().await.unwrap().contains("2026-12-24;oui;;22,470"));
        assert_eq!(lire("debut=2024-01-01&fin=2026-12-25").await.unwrap().status(), 422);
        let mois = |q: &str| c.get(format!("{b}/api/v1/maison/energie/mois?{q}")).send();
        let j: Value = mois("debut=2026-01&fin=2026-12").await.unwrap().json().await.unwrap();
        assert_eq!((&j["premier"], j["mois"][0]["mois"].as_str(), j["mois"][0]["jours_du_mois"].as_i64()), (&json!("2026-12-24"), Some("2026-12"), Some(31)));
        let r = mois("debut=2026-01&fin=2026-12&format=csv").await.unwrap();
        assert!(r.headers()["content-disposition"].to_str().unwrap().contains("energie-2026-01-2026-12.csv"));
        for q in ["debut=2026-12&fin=2026-01", "debut=2020-01&fin=2026-12", "debut=2026&fin=2026-12", "debut=2026-01"] {
            assert!(mois(q).await.unwrap().status().is_client_error(), "{q}");
        }
    }
    #[tokio::test]
    async fn reglages_et_courbes_refuses() {
        let (b, _, c) = service("courbes").await;
        let t = crate::horloge::maintenant_ms();
        let code = |q: String| { let r = c.get(format!("{b}/api/v1/maison/{q}")).send(); async { r.await.unwrap().status().as_u16() } };
        assert_eq!(code(format!("historique?points=champ:273/power_w&debut={}&fin={t}", t - 3_600_000)).await, 502, "amont muet");
        assert_eq!(code(format!("historique?points=dehors/temperature_c&debut={}&fin={t}", t - 3_600_000)).await, 502, "station météo : point du service");
        assert_eq!(code(format!("historique?points=champ:289/power_w&debut={}&fin={t}", t - 3_600_000)).await, 422, "chargeur sans panneaux");
        assert_eq!(code(format!("historique?points=&debut={}&fin={t}", t - 3_600_000)).await, 422);
        assert_eq!(code(format!("historique?points=champ:273/power_w&debut={}&fin={t}", t - 20 * 86_400_000)).await, 422, "trop ancien");
        assert_eq!((code("automatismes/chauffe-eau-programme/reglages".into()).await, code("automatismes/deye-reglages-programme/reglages".into()).await), (502, 404), "amont muet ; programme qui protège l'installation");
        assert_eq!((code("ruban?jour=2020-01-01".into()).await, code("ruban?jour=hier".into()).await), (422, 400));
    }
}
