//! santuario-musique : bibliothèque musicale de la maison (docs/PLAN-musique.md, phase M1).
//!
//! Lit les dossiers de musique (étiquettes, pochettes, volume EBU R128, doublons) et les listes
//! YouTube Music dépliées dans la file de l'enceinte Sonos. N'écrit que dans son propre dossier, et dans
//! `.corbeille/` des dossiers de musique quand un morceau est supprimé. Avec
//! `[lecteur]` dans la configuration, joue un titre local sur l'enceinte (phase M2).

mod annonce;
mod audio;
mod auto;
mod config;
mod conversion;
mod corbeille;
#[cfg(test)]
mod enceinte_essais;
mod groupes;
mod historique;
mod http;
mod lecteur;
mod listes;
mod ordres;
mod paroles;
mod scan;
mod sonos;
mod stockage;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const AIDE: &str = "santuario-musique --config FICHIER\n  --config FICHIER   configuration TOML\n  --version          version";

fn arguments() -> Result<PathBuf, String> {
    let mut args = std::env::args().skip(1);
    let mut config = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config = Some(PathBuf::from(args.next().ok_or("--config sans fichier")?)),
            "--version" => {
                println!("santuario-musique {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-h" | "--help" | "--aide" => {
                println!("{AIDE}");
                std::process::exit(0);
            }
            autre => return Err(format!("argument inconnu : {autre}")),
        }
    }
    config.ok_or_else(|| "--config manquant".into())
}

async fn arret() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            // lofty et symphonia signalent chaque étiquette inhabituelle : sans intérêt ici.
            "info,lofty=error,symphonia=error,symphonia_core=error,symphonia_bundle_mp3=error,symphonia_metadata=error".into()
        }))
        .init();
    let chemin = arguments().map_err(|e| anyhow::anyhow!("{e}\n{AIDE}"))?;
    let config = config::Config::lire(&chemin)?;
    let base = stockage::Stockage::ouvrir(&config.stockage.base)?;
    let ecoute = tokio::net::TcpListener::bind(&config.http.ecoute).await?;
    tracing::info!("écoute sur http://{}", config.http.ecoute);
    let (intervalle, surveillance) = (config.analyse.intervalle_min, config.analyse.surveillance_s);
    let coeur = Arc::new(scan::Coeur::nouveau(config, base));
    let lecteur = lecteur::Lecteur::nouveau(coeur.clone())?.map(Arc::new);
    if let (Some(l), Some(c)) = (&lecteur, &coeur.config.lecteur) {
        let ecoute = tokio::net::TcpListener::bind(&c.ecoute_flux).await?;
        tracing::info!("flux pour l'enceinte sur {}", c.ecoute_flux);
        let r = lecteur::routeur_flux(l.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>();
        tokio::spawn(async move { axum::serve(ecoute, r).await });
        tokio::spawn(l.clone().abonner());
        tokio::spawn(historique::suivre(l.clone(), coeur.clone()));
    }

    let c = coeur.clone();
    tokio::spawn(async move {
        loop {
            let c = c.clone();
            let _ = tokio::task::spawn_blocking(move || c.passer()).await;
            if intervalle == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_secs(intervalle * 60)).await;
        }
    });
    if surveillance > 0 {
        let c = coeur.clone();
        tokio::spawn(async move {
            let mut avant = None;
            loop {
                tokio::time::sleep(Duration::from_secs(surveillance)).await;
                let c = c.clone();
                avant = tokio::task::spawn_blocking(move || {
                    c.surveiller(&mut avant);
                    avant
                })
                .await
                .unwrap_or(None);
            }
        });
    }
    let p = &coeur.config.paroles;
    let paroles = p.actives.then(|| paroles::Chercheur::nouveau(&p.adresse)).transpose()?.map(Arc::new);
    // Une page ouverte garde sa liaison en direct : l'arrêt ne l'attend pas plus de 2 s.
    let delai = async {
        arret().await;
        tokio::time::sleep(Duration::from_secs(2)).await;
    };
    let serveur = axum::serve(ecoute, http::routeur(coeur, lecteur, paroles)).with_graceful_shutdown(arret());
    tokio::select! {
        r = serveur => r?,
        _ = delai => {}
    }
    // Un décodage en cours n'a rien d'irréversible : la base est transactionnelle.
    std::process::exit(0);
}

#[cfg(test)]
mod essai {
    /// Dossier vide propre à un essai.
    pub fn dossier(nom: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("santuario-musique-{}-{nom}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
