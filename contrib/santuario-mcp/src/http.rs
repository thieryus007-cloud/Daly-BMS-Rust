//! Mode `--http` : MCP « streamable HTTP » sur `/mcp`, jeton porteur obligatoire.

use std::sync::Arc;

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};

use crate::config::Config;
use crate::outils::Outils;

/// Comparaison en temps constant (longueurs comprises dans le résultat, pas dans la durée).
fn egal(a: &[u8], b: &[u8]) -> bool {
    let mut d = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        d |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    d == 0
}

fn porteur_valide(entete: Option<&str>, jeton: &str) -> bool {
    entete.and_then(|v| v.strip_prefix("Bearer ")).is_some_and(|v| egal(v.trim().as_bytes(), jeton.as_bytes()))
}

async fn verifier(jeton: Arc<String>, req: Request, next: Next) -> Response {
    let entete = req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    if porteur_valide(entete, &jeton) {
        next.run(req).await
    } else {
        tracing::warn!("requête refusée : jeton absent ou faux");
        (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, "Bearer")], "jeton requis").into_response()
    }
}

pub async fn servir(config: &Config, outils: Outils) -> anyhow::Result<()> {
    let jeton = Arc::new(config.jeton()?);
    let reglages = StreamableHttpServerConfig::default().with_allowed_hosts(config.http.hotes.clone());
    let arret_sessions = reglages.cancellation_token.clone();
    let service = StreamableHttpService::new(move || Ok(outils.clone()), Arc::new(LocalSessionManager::default()), reglages);
    let app = Router::new()
        .nest_service("/mcp", service)
        .layer(middleware::from_fn(move |req: Request, next: Next| verifier(jeton.clone(), req, next)));
    let ecoute = tokio::net::TcpListener::bind(&config.http.ecoute).await?;
    tracing::info!("santuario-mcp à l'écoute sur {} (/mcp)", config.http.ecoute);
    axum::serve(ecoute, app)
        .with_graceful_shutdown(async move {
            arret().await;
            arret_sessions.cancel();
        })
        .await?;
    Ok(())
}

async fn arret() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal TERM");
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeton() {
        let j = "0123456789abcdef0123456789abcdef";
        assert!(porteur_valide(Some("Bearer 0123456789abcdef0123456789abcdef"), j));
        assert!(!porteur_valide(Some("Bearer 0123456789abcdef0123456789abcdeX"), j));
        assert!(!porteur_valide(Some("Bearer 0123456789abcdef"), j));
        assert!(!porteur_valide(Some("Basic 0123456789abcdef0123456789abcdef"), j));
        assert!(!porteur_valide(None, j));
        assert!(!porteur_valide(Some("Bearer "), j));
    }
}
