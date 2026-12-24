//! santuario-collecteur : collecteur d'événements du socle (plan socle, phase 3).
//!
//! Il écoute le broker local, convertit les sujets existants en événements
//! (`socle.evenement/1`, voir `adaptateurs`), enregistre aussi les événements natifs publiés
//! sur `santuario/socle/evenements/<service>`, et garde le tout en SQLite (rétention 30 jours).
//! L'API en lecture (boucle locale) donne les événements d'un appareil et ses traces de
//! décision autour d'un instant. Le collecteur ne publie rien et ne commande rien.

mod adaptateurs;
mod config;
mod http;
mod stockage;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use socle::evenement::Evenement;

use crate::adaptateurs::Adaptateur;
use crate::http::Partage;
use crate::stockage::Stockage;

const AIDE: &str = "santuario-collecteur [--config FICHIER]\n\
  --config FICHIER   configuration TOML (facultative : défauts du Pi5)\n\
  --version          version";

const SUJETS: [&str; 7] = [
    "santuario/toshiba/+/command",
    "santuario/toshiba/+/state",
    "santuario/toshiba/+/availability",
    "santuario/toshiba_rules/config",
    "santuario/toshiba_rules/status",
    "santuario/home-rules/decision/#",
    "santuario/socle/evenements/+",
];

fn arguments() -> Result<Option<PathBuf>, String> {
    let mut config = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config = Some(PathBuf::from(args.next().ok_or("--config sans fichier")?)),
            "--version" => {
                println!("santuario-collecteur {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-h" | "--help" | "--aide" => {
                println!("{AIDE}");
                std::process::exit(0);
            }
            autre => return Err(format!("argument inconnu : {autre}")),
        }
    }
    Ok(config)
}

fn maintenant() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn enregistrer(partage: &Partage, adaptateur: &mut Adaptateur, evenements: Vec<Evenement>) {
    let memoire = adaptateur.a_ecrire();
    if evenements.is_empty() && memoire.is_empty() {
        return;
    }
    let Ok(mut s) = partage.lock() else { return };
    if !evenements.is_empty() {
        if let Err(e) = s.ecrire(&evenements) {
            tracing::warn!("écriture de {} événement(s) : {e}", evenements.len());
        }
    }
    if !memoire.is_empty() {
        if let Err(e) = s.memoriser(&memoire) {
            tracing::warn!("mémoire : {e}");
        }
    }
}

async fn arret() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
        tokio::select! {
            _ = term.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let chemin = match arguments() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n{AIDE}");
            std::process::exit(2);
        }
    };
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let config = config::Config::lire(chemin.as_deref())?;

    let stockage = Stockage::ouvrir(&config.stockage.fichier)?;
    let mut adaptateur = Adaptateur::new(stockage.memoire()?);
    let partage: Partage = Arc::new(Mutex::new(stockage));

    let ecoute = tokio::net::TcpListener::bind(&config.http.ecoute).await?;
    tracing::info!("API en lecture sur http://{}", config.http.ecoute);
    let serveur = axum::serve(ecoute, http::routeur(partage.clone()));
    tokio::spawn(async move {
        if let Err(e) = serveur.await {
            tracing::error!("API : {e}");
        }
    });

    let m = &config.mqtt;
    let mut opts = MqttOptions::new(m.client_id.clone(), m.hote.clone(), m.port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_max_packet_size(1 << 20, 1 << 20);
    let (client, mut boucle) = AsyncClient::new(opts, 256);

    let retention_ms = i64::from(config.stockage.retention_jours) * 86_400_000;
    let mut secondes = tokio::time::interval(Duration::from_secs(1));
    let mut heures = tokio::time::interval(Duration::from_secs(3600));
    let fin = arret();
    tokio::pin!(fin);

    loop {
        tokio::select! {
            ev = boucle.poll() => match ev {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    adaptateur.connecte();
                    for s in SUJETS {
                        if let Err(e) = client.try_subscribe(s, QoS::AtLeastOnce) {
                            tracing::warn!("abonnement {s} : {e}");
                        }
                    }
                    tracing::info!("connecté au broker {}:{}", m.hote, m.port);
                }
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    let evts = adaptateur.recevoir(&p.topic, &p.payload, maintenant());
                    enregistrer(&partage, &mut adaptateur, evts);
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("MQTT : {e}");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            },
            _ = secondes.tick() => {
                let evts = adaptateur.echeances(maintenant());
                enregistrer(&partage, &mut adaptateur, evts);
            }
            _ = heures.tick() => {
                if let Ok(mut s) = partage.lock() {
                    match s.purger(maintenant() - retention_ms) {
                        Ok(0) => {}
                        Ok(n) => tracing::info!("rétention : {n} événement(s) supprimé(s)"),
                        Err(e) => tracing::warn!("rétention : {e}"),
                    }
                }
            }
            _ = &mut fin => {
                tracing::info!("arrêt");
                break;
            }
        }
    }
    Ok(())
}
