//! Page et API de santuario-musique, qui n'écoute que sur la boucle locale, relayées sous
//! `/musique/`. Le corps est transmis au fil de l'eau : l'état de l'enceinte est un flux sans fin.

use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::RawQuery;
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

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

#[cfg(test)]
mod tests {
    use super::*;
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
