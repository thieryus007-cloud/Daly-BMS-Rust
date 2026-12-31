//! Page et API de santuario-musique, qui n'écoute que sur la boucle locale, relayées sous
//! `/musique/`. Le corps est transmis au fil de l'eau : l'état de l'enceinte est un flux sans fin.
//!
//! L'enceinte est aussi un objet du catalogue (`musique:enceinte`), tenu à jour par ce même flux
//! et commandé par `POST /api/v1/musique/ordre`.

use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::RawQuery;
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::objets::Objet;
use crate::runtime::Message;

pub const FAMILLE: &str = "musique:";
pub const ID: &str = "musique:enceinte";
pub const GENRE: &str = "enceinte";
/// Montée ou baisse progressive la plus longue (min), comme le service.
const DUREE_MAX_MIN: f64 = 60.0;
/// Annonce la plus longue (caractères), comme le service.
const TEXTE_MAX: usize = 300;

/// En-têtes transmis ; `x-santuario` est exigé par le service sur les actions.
const ALLER: [&str; 4] = ["x-santuario", "content-type", "accept", "last-event-id"];
const RETOUR: [header::HeaderName; 4] =
    [header::CONTENT_TYPE, header::CACHE_CONTROL, header::CONTENT_LENGTH, header::X_CONTENT_TYPE_OPTIONS];

pub fn routeur<S: Clone + Send + Sync + 'static>(base: String) -> Router<S> {
    // Pas de délai total : seulement pour joindre le service.
    let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(3)).no_proxy().build().unwrap_or_default();
    let base = base.trim_end_matches('/').to_string();
    let relais = move |m: Method, u: Uri, RawQuery(q): RawQuery, h: HeaderMap, corps: Bytes| {
        let chemin = u.path().strip_prefix("/musique").unwrap_or("/");
        let url = format!("{base}{chemin}{}", q.map(|q| format!("?{q}")).unwrap_or_default());
        relayer(client.clone(), m, url, h, corps)
    };
    Router::new()
        .route("/musique", get(|| async { Redirect::permanent("/musique/") }))
        .route("/musique/", get(relais.clone()))
        .route("/musique/{*chemin}", get(relais.clone()).post(relais))
}

async fn relayer(client: reqwest::Client, m: Method, url: String, h: HeaderMap, corps: Bytes) -> Response {
    let mut r = client.request(m, url).body(corps);
    for n in ALLER {
        if let Some(v) = h.get(n) {
            r = r.header(n, v);
        }
    }
    let Ok(r) = r.send().await else {
        let e = json!({"erreur": "musique indisponible (santuario-musique injoignable)"});
        return (StatusCode::SERVICE_UNAVAILABLE, Json(e)).into_response();
    };
    let (statut, tetes) = (r.status(), r.headers().clone());
    let flux = futures_util::stream::unfold(r, |mut r| async move {
        match r.chunk().await {
            Ok(Some(b)) => Some((Ok(b), r)),
            Ok(None) => None,
            Err(e) => Some((Err(e), r)),
        }
    });
    let mut reponse = (statut, Body::from_stream(flux)).into_response();
    for n in RETOUR {
        if let Some(v) = tetes.get(&n) {
            reponse.headers_mut().insert(n, v.clone());
        }
    }
    reponse
}

/// Objet de l'enceinte d'après l'état donné par le service.
pub fn objet(etat: &Value, maintenant_s: i64) -> Option<Objet> {
    let texte = etat.get("etat")?.as_str()?;
    let titre = etat.pointer("/titre/titre").filter(|t| !t.is_null()).or_else(|| etat.get("autre")).cloned();
    let valeurs = json!({
        "lecture": matches!(texte, "lecture" | "chargement"),
        "etat": texte,
        "volume": etat.get("volume"),
        "volume_max": etat.get("volume_max"),
        "titre": titre,
        "artiste": etat.pointer("/titre/artiste"),
        "erreur": etat.get("erreur_ordre"),
    });
    Some(Objet {
        id: ID.into(),
        nom: "Enceinte (musique)".into(),
        genre: GENRE.into(),
        genres: vec![GENRE.into()],
        source: "musique",
        disponible: true,
        valeurs: valeurs.as_object().cloned().unwrap_or_default(),
        maj_s: maintenant_s,
        vendor_id: None,
        product_id: None,
        autorise: None,
    })
}

/// Valeur d'un ordre, remise en forme et ramenée dans les limites ; message si elle ne convient
/// pas. `jouer` : `{liste, volume, duree_min}` ou le nom de la liste ; `volume` : un nombre ou
/// `{volume, duree_min}` ; `arreter` : rien, une durée (min) ou `{duree_min}` ; `annoncer` : la phrase,
/// ou `{texte, volume}`.
pub fn valeur_ordre(action: &str, v: &Value, volume_max: f64) -> Result<Value, String> {
    let nombre = |c: &str| v.get(c).and_then(Value::as_f64);
    let volume = |x: f64| json!(x.round().clamp(0.0, volume_max) as i64);
    let mut m = serde_json::Map::new();
    let duree = match action {
        "jouer" => {
            let liste = v.as_str().or_else(|| v.get("liste").and_then(Value::as_str)).unwrap_or("").trim();
            if liste.is_empty() {
                return Err("liste à jouer absente".into());
            }
            m.insert("liste".into(), json!(liste));
            if let Some(x) = nombre("volume") {
                m.insert("volume".into(), volume(x));
            }
            nombre("duree_min")
        }
        "volume" => {
            let x = v.as_f64().or_else(|| nombre("volume")).ok_or("volume absent")?;
            m.insert("volume".into(), volume(x));
            nombre("duree_min")
        }
        "annoncer" => {
            let texte = v.as_str().or_else(|| v.get("texte").and_then(Value::as_str)).unwrap_or("").trim();
            if texte.is_empty() {
                return Err("texte à annoncer absent".into());
            }
            m.insert("texte".into(), json!(texte.chars().take(TEXTE_MAX).collect::<String>()));
            if let Some(x) = nombre("volume") {
                m.insert("volume".into(), volume(x));
            }
            None
        }
        "arreter" => v.as_f64().or_else(|| nombre("duree_min")),
        "pause" | "reprendre" | "basculer" | "suivant" | "precedent" => None,
        _ => return Err(format!("action « {action} » impossible sur l'enceinte")),
    };
    if let Some(d) = duree.map(|d| d.clamp(0.0, DUREE_MAX_MIN)).filter(|d| *d > 0.0) {
        m.insert("duree_min".into(), json!(d));
    }
    Ok(if m.is_empty() { Value::Null } else { Value::Object(m) })
}

/// L'enceinte est-elle déjà dans l'état demandé ? (`v` : valeur remise en forme.)
pub fn deja(action: &str, v: &Value, valeurs: &serde_json::Map<String, Value>) -> bool {
    let lecture = valeurs.get("lecture").and_then(Value::as_bool);
    match action {
        "pause" | "arreter" => lecture == Some(false),
        "reprendre" => lecture == Some(true),
        "volume" => valeurs.get("volume").and_then(Value::as_f64) == v.get("volume").and_then(Value::as_f64),
        _ => false,
    }
}

/// Suit l'état de l'enceinte et le remet au service ; `None` : musique injoignable.
pub async fn suivre(base: String, tx: mpsc::Sender<Message>) {
    let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(3)).no_proxy().build().unwrap_or_default();
    let url = format!("{}/api/v1/musique/lecteur/direct", base.trim_end_matches('/'));
    loop {
        if let Ok(mut r) = client.get(&url).send().await.and_then(|r| r.error_for_status()) {
            let mut lu: Vec<u8> = Vec::new();
            // Le service écrit au moins toutes les 15 s.
            while let Ok(Ok(Some(b))) = tokio::time::timeout(Duration::from_secs(60), r.chunk()).await {
                lu.extend_from_slice(&b);
                while let Some(i) = lu.windows(2).position(|w| w == b"\n\n") {
                    let bloc: Vec<u8> = lu.drain(..i + 2).collect();
                    let Some(etat) = evenement(&bloc) else { continue };
                    if tx.send(Message::Musique(etat)).await.is_err() {
                        return;
                    }
                }
            }
        }
        if tx.send(Message::Musique(None)).await.is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

/// Un événement du flux : l'état, ou `Some(None)` si l'enceinte ne répond pas ; `None` pour un
/// simple signe de vie.
fn evenement(bloc: &[u8]) -> Option<Option<Value>> {
    let texte = String::from_utf8_lossy(bloc);
    let donnees: String = texte.lines().filter_map(|l| l.strip_prefix("data:")).collect();
    (!donnees.is_empty()).then(|| {
        let panne = texte.lines().any(|l| l.trim() == "event: panne" || l.trim() == "event:panne");
        (!panne).then(|| serde_json::from_str(donnees.trim()).ok()).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn etat_du_flux_en_objet() {
        assert_eq!(evenement(b":\n\n"), None);
        assert_eq!(evenement("event: panne\ndata: délai\n\n".as_bytes()), Some(None));
        let e = evenement(br#"data: {"etat":"lecture","volume":6,"volume_max":15,"titre":{"titre":"T","artiste":"A"},"autre":null}"#).unwrap().unwrap();
        let o = objet(&e, 5).unwrap();
        assert_eq!((o.valeurs["lecture"].clone(), o.valeurs["titre"].clone(), o.valeurs["volume_max"].clone()), (json!(true), json!("T"), json!(15)));
        let o = objet(&json!({"etat": "pause", "volume": 6, "titre": null, "autre": "Radio"}), 5).unwrap();
        assert_eq!((o.valeurs["lecture"].clone(), o.valeurs["titre"].clone()), (json!(false), json!("Radio")));
    }

    #[test]
    fn ordres_remis_en_forme() {
        let v = |a: &str, v: Value| valeur_ordre(a, &v, 15.0);
        assert_eq!(v("jouer", json!({"liste": "mix", "volume": 40, "duree_min": 90, "x": 1})).unwrap(), json!({"liste": "mix", "volume": 15, "duree_min": 60.0}));
        assert_eq!(v("jouer", json!("mix")).unwrap(), json!({"liste": "mix"}));
        assert!(v("jouer", json!({"liste": ""})).is_err());
        assert_eq!(v("volume", json!(7.4)).unwrap(), json!({"volume": 7}));
        assert!(v("volume", Value::Null).is_err());
        assert_eq!(v("arreter", json!(5)).unwrap(), json!({"duree_min": 5.0}));
        assert_eq!(v("arreter", Value::Null).unwrap(), Value::Null);
        assert_eq!(v("annoncer", json!({"texte": " Fini ", "volume": 40, "liste": "x"})).unwrap(), json!({"texte": "Fini", "volume": 15}));
        assert_eq!(v("annoncer", json!("Fini")).unwrap(), json!({"texte": "Fini"}));
        assert!(v("annoncer", json!({"texte": " "})).is_err());
        assert!(v("off", Value::Null).is_err());
        let en_pause = json!({"lecture": false, "volume": 7}).as_object().unwrap().clone();
        assert!(deja("arreter", &Value::Null, &en_pause) && deja("volume", &json!({"volume": 7}), &en_pause));
        assert!(!deja("reprendre", &Value::Null, &en_pause) && !deja("jouer", &json!({"liste": "mix"}), &en_pause));
    }
    use axum::routing::post;

    async fn servir(r: Router) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, r).await });
        a
    }

    #[tokio::test]
    async fn page_commandes_et_flux_sans_fin() {
        let service = Router::new()
            .route("/", get(|| async { "page" }))
            .route("/api/v1/musique/titres", get(|RawQuery(q): RawQuery| async move { q.unwrap_or_default() }))
            .route(
                "/api/v1/musique/lecteur/{a}",
                post(|h: HeaderMap, c: String| async move {
                    if h.contains_key("x-santuario") { (StatusCode::OK, c) } else { (StatusCode::FORBIDDEN, c) }
                }),
            )
            .route(
                "/direct",
                get(|| async {
                    let s = futures_util::stream::unfold(0, |n| async move {
                        if n > 0 {
                            std::future::pending::<()>().await;
                        }
                        Some((Ok::<_, std::io::Error>("data: 1\n\n"), n + 1))
                    });
                    ([(header::CONTENT_TYPE, "text/event-stream")], Body::from_stream(s))
                }),
            );
        let amont = servir(service).await;
        let ici = servir(routeur::<()>(amont)).await;
        let c = reqwest::Client::new();
        let texte = |u: &str| c.get(format!("{ici}{u}")).send();
        assert_eq!(texte("/musique").await.unwrap().text().await.unwrap(), "page");
        assert_eq!(texte("/musique/api/v1/musique/titres?q=%C3%A9t%C3%A9&limite=1").await.unwrap().text().await.unwrap(), "q=%C3%A9t%C3%A9&limite=1");
        let u = format!("{ici}/musique/api/v1/musique/lecteur/pause");
        assert_eq!(c.post(&u).body("{}").send().await.unwrap().status(), 403);
        let r = c.post(&u).header("X-Santuario", "1").body("{}").send().await.unwrap();
        assert_eq!((r.status().as_u16(), r.text().await.unwrap()), (200, "{}".to_string()));
        let mut d = texte("/musique/direct").await.unwrap();
        assert_eq!(d.headers()["content-type"], "text/event-stream");
        let m = tokio::time::timeout(Duration::from_secs(5), d.chunk()).await.expect("premier événement retenu");
        assert_eq!(&m.unwrap().unwrap()[..], b"data: 1\n\n");
        let seul = servir(routeur::<()>("http://127.0.0.1:1".into())).await;
        assert_eq!(c.get(format!("{seul}/musique/")).send().await.unwrap().status(), 503);
    }
}
