//! Adresse sécurisée : les mêmes routes en HTTPS, sur un second port (docs/dashboards/ecrans/13-plus-recherche-telephone.md § 5).
//! L'adresse simple ne change pas : jamais d'en-tête HSTS, qui obligerait aussi les autres pages du Pi5 à passer en HTTPS.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::serve::Listener;
use axum::Json;
use chrono::NaiveDate;
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Semaphore};
use tokio_rustls::rustls::{self, ServerConfig};
use tokio_rustls::server::TlsStream;
use tokio_rustls::TlsAcceptor;

use crate::config;
use crate::releves::Maison;
use crate::web::{erreur, Erreur};

const POIGNEE_MAX: Duration = Duration::from_secs(10);
const POIGNEES: usize = 32;

/// Ce que l'écran Téléphone en dit.
pub struct Adresse {
    port: u16,
    expire: Option<NaiveDate>,
    autorite: Vec<u8>,
}

/// Connexions déjà déchiffrées : une poignée de main lente n'en retarde aucune autre.
pub struct Ecoute {
    pretes: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    adresse: SocketAddr,
}

impl Listener for Ecoute {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.pretes.recv().await {
            Some(x) => x,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        Ok(self.adresse)
    }
}

pub async fn ouvrir(c: &config::Https) -> Result<(Ecoute, Adresse)> {
    let lire = |nom: &str| c.dossier.join(nom);
    let certificats = |nom: &str| -> Result<Vec<CertificateDer<'static>>> {
        let l = CertificateDer::pem_file_iter(lire(nom)).and_then(Iterator::collect::<Result<Vec<_>, _>>).with_context(|| nom.to_string())?;
        anyhow::ensure!(!l.is_empty(), "{nom} : aucun certificat");
        Ok(l)
    };
    let (chaine, autorite) = (certificats("serveur.crt")?, certificats("autorite.crt")?);
    let cle = PrivateKeyDer::from_pem_file(lire("serveur.key")).context("serveur.key")?;
    let expire = echeance(&chaine[0]);
    // `ring` n'a pas l'échange de clés post-quantique, d'où l'avertissement ; l'autre fournisseur demanderait de compiler une
    // bibliothèque C de plus, pour une liaison qui ne sort pas de la maison.
    #[allow(deprecated)]
    let fournisseur = rustls::crypto::ring::default_provider();
    let mut tls = ServerConfig::builder_with_provider(Arc::new(fournisseur)).with_safe_default_protocol_versions()?.with_no_client_auth().with_single_cert(chaine, cle)?;
    tls.alpn_protocols = vec![b"http/1.1".to_vec()];

    let tcp = TcpListener::bind(&c.ecoute).await.with_context(|| c.ecoute.clone())?;
    let adresse = tcp.local_addr()?;
    let (tx, pretes) = mpsc::channel(16);
    let (accepteur, places) = (TlsAcceptor::from(Arc::new(tls)), Arc::new(Semaphore::new(POIGNEES)));
    tokio::spawn(async move {
        while let Ok(place) = places.clone().acquire_owned().await {
            let (flux, de) = match tcp.accept().await {
                Ok(x) => x,
                Err(e) => {
                    tracing::warn!("adresse sécurisée : {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };
            let (accepteur, tx) = (accepteur.clone(), tx.clone());
            tokio::spawn(async move {
                let _place = place;
                // Un appareil qui n'a pas encore le certificat raccroche ici : rien à signaler.
                if let Ok(Ok(s)) = tokio::time::timeout(POIGNEE_MAX, accepteur.accept(flux)).await {
                    drop(tx.send((s, de)).await);
                }
            });
        }
    });
    Ok((Ecoute { pretes, adresse }, Adresse { port: adresse.port(), expire, autorite: autorite[0].to_vec() }))
}

/// Fin de validité lue dans le certificat : une suite de deux dates « AAMMJJhhmmssZ ».
fn echeance(der: &[u8]) -> Option<NaiveDate> {
    let suite = der.windows(32).find(|w| w[..4] == [0x30, 0x1e, 0x17, 0x0d] && w[17..19] == [0x17, 0x0d] && w[31] == b'Z')?;
    NaiveDate::parse_from_str(&format!("20{}", std::str::from_utf8(&suite[19..25]).ok()?), "%Y%m%d").ok()
}

pub async fn dire(State(m): State<Arc<Maison>>) -> Json<Value> {
    let simple = m.config.http.ecoute.rsplit(':').next().and_then(|p| p.parse::<u16>().ok());
    Json(m.https.get().map_or(json!({"port": null, "simple": simple}), |a| json!({"port": a.port, "expire": a.expire, "simple": simple})))
}

/// Le certificat à installer sur un téléphone : public par nature, il ne contient aucune clé.
pub async fn autorite(State(m): State<Arc<Maison>>) -> Result<Response, Erreur> {
    let a = m.https.get().ok_or_else(|| erreur(StatusCode::NOT_FOUND, "L’adresse sécurisée n’est pas en service."))?;
    Ok(([(header::CONTENT_TYPE, "application/x-x509-ca-cert")], a.autorite.clone()).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echeance_du_certificat() {
        let der = [&b"\x30\x82\x01\x02avant\x30\x1e\x17\x0d261229080818Z\x17\x0d290308080818Z"[..], b"apres"].concat();
        assert_eq!(echeance(&der).unwrap().to_string(), "2029-03-08");
        assert!(echeance(b"rien").is_none() && echeance(&der[..30]).is_none());
    }
}
