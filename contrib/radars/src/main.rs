//! santuario-radars : seul client des radars de présence HLK-LD6001A et HLK-LD6001B. Il lit les pages que leurs cartes
//! servent déjà (aucun micrologiciel à changer), donne le même document pour les deux modèles, et dit sur MQTT s'il y a
//! quelqu'un. Mode d'emploi : README.md.

mod base;
mod config;
mod modele;
mod mqtt;
mod presence;
mod relais;
mod web;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub const VERSION: &str = match option_env!("SANTUARIO_COMMIT") {
    Some(c) => c,
    None => "dev",
};
const AIDE: &str = "santuario-radars --config FICHIER\n  --config FICHIER   configuration TOML (différences avec config.example.toml)\n  --version          version";

fn arguments() -> Result<PathBuf, String> {
    let mut args = std::env::args().skip(1);
    let mut config = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config = Some(PathBuf::from(args.next().ok_or("--config sans fichier")?)),
            "--version" => {
                println!("santuario-radars {} ({VERSION})", env!("CARGO_PKG_VERSION"));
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
    let config = config::Config::lire(&arguments().map_err(|e| anyhow::anyhow!("{e}\n{AIDE}"))?)?;
    let ecoute = tokio::net::TcpListener::bind(&config.http.ecoute).await?;
    let base = base::Base::ouvrir(&config.donnees.fichier)?;
    let (adresse, avec_mqtt) = (config.http.ecoute.clone(), config.mqtt.actif);
    let r = relais::Relais::nouveau(config, base).await?;
    tracing::info!("version {VERSION}, écoute sur http://{adresse}, {} radar(s)", r.tous().len());
    let fin = Arc::new(tokio::sync::Notify::new());
    let mqtt = avec_mqtt.then(|| tokio::spawn(mqtt::tenir(r.clone(), fin.clone())));
    tokio::select! {
        x = async { axum::serve(ecoute, web::routeur(r.clone())).await } => x?,
        () = arret() => {}
    }
    r.finir().await;
    if let Some(t) = mqtt {
        fin.notify_one();
        let _ = tokio::time::timeout(Duration::from_secs(3), t).await;
    }
    std::process::exit(0);
}
