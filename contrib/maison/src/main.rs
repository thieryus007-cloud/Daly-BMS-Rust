//! santuario-maison : tableaux de bord de la maison (docs/PLAN-dashboards-maison.md).
//!
//! Réunit ce que daly-bms-server, home-rules et energy-manager publient déjà, le met en forme pour les
//! écrans et le pousse aux pages ouvertes. Ne décide de rien : une commande part d'un geste (suivi.rs).

mod amont;
mod base;
mod cameras;
mod commandes;
mod config;
mod direct;
mod energie;
mod evenements;
mod eveil;
mod historique;
mod horloge;
mod https;
mod journal;
mod lecteur;
mod lectures;
mod meteo;
mod mois;
mod notifications;
mod plans;
mod pourquoi;
mod preferences;
mod radars;
mod reglages;
mod releves;
mod reseau;
mod sauvegardes;
mod suivi;
mod sujets;
mod synthese;
mod web;
mod webpush;

use std::future::IntoFuture;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use axum::serve::ListenerExt;

/// Commit du binaire : une page ouverte le voit changer et propose de se recharger.
pub const VERSION: &str = match option_env!("SANTUARIO_COMMIT") {
    Some(c) => c,
    None => "dev",
};
const AIDE: &str = "santuario-maison --config FICHIER\n  --config FICHIER   configuration TOML (différences avec config.example.toml)\n  --version          version";

fn arguments() -> Result<PathBuf, String> {
    let mut args = std::env::args().skip(1);
    let mut config = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config = Some(PathBuf::from(args.next().ok_or("--config sans fichier")?)),
            "--version" => {
                println!("santuario-maison {} ({VERSION})", env!("CARGO_PKG_VERSION"));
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

#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    let chemin = arguments().map_err(|e| anyhow::anyhow!("{e}\n{AIDE}"))?;
    let config = config::Config::lire(&chemin)?;
    let base = base::Base::ouvrir(&config.donnees.fichier)?;
    let ecoute = tokio::net::TcpListener::bind(&config.http.ecoute).await?;
    tracing::info!("version {VERSION}, écoute sur http://{}, commandes {}", config.http.ecoute, if config.commandes.actives { "actives" } else { "désactivées" });
    let mqtt = config.mqtt.actif;
    let m = releves::Maison::nouvelle(config, base).await?;
    match m.amont.lire(amont::Source::HomeRules, "/api/automatismes").await {
        Ok(l) => sujets::automatismes::controler(&l, &m.config)?,
        Err(e) => tracing::warn!("automatismes non contrôlés au démarrage ({e}) ; un prioritaire reste refusé à chaque commande"),
    }
    tokio::spawn(m.clone().tenir());
    tokio::spawn(m.clone().tenir_energie());
    tokio::spawn(lecteur::tenir(m.clone()));
    tokio::spawn(cameras::tenir(m.clone()));
    tokio::spawn(meteo::tenir(m.clone()));
    tokio::spawn(sauvegardes::tenir(m.clone()));
    tokio::spawn(reseau::tenir(m.clone()));
    notifications::preparer(&m);
    tokio::spawn(notifications::tenir(m.clone()));
    if mqtt {
        tokio::spawn(eveil::ecouter(m.clone()));
    }
    let service = web::routeur(m.clone()).into_make_service_with_connect_info::<SocketAddr>();
    // Sans certificat, l'adresse simple marche quand même.
    if !m.config.https.ecoute.is_empty() {
        match https::ouvrir(&m.config.https).await {
            Ok((e, a)) => {
                tracing::info!("écoute sur https://{}", m.config.https.ecoute);
                drop(m.https.set(a));
                tokio::spawn(axum::serve(e.tap_io(|_| ()), service.clone()).with_graceful_shutdown(arret()).into_future());
            }
            Err(e) => tracing::error!("adresse sécurisée hors service : {e:#}"),
        }
    }
    // Un flux ouvert ne finit jamais seul : l'arrêt ne l'attend pas plus d'une seconde.
    let delai = async {
        arret().await;
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    tokio::select! {
        r = async { axum::serve(ecoute, service).with_graceful_shutdown(arret()).await } => r?,
        _ = delai => {}
    }
    // Les écritures sont transactionnelles : rien à perdre.
    std::process::exit(0);
}
