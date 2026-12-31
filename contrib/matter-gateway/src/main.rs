//! Passerelle Matter du Pi5 (matter-rust) : appareils Matter -> MQTT
//! `santuario/matter/…`, sans Home Assistant.
//!
//! Sujets publiés (préfixe `mqtt.prefix`, par défaut `santuario/matter`) :
//! - `gateway/status`       online | offline (retenu, testament MQTT)
//! - `gateway/stats`        compteurs de la passerelle (retenu)
//! - `node/<id>/state`      état réduit d'un appareil (retenu)
//! - `node/<id>/event`      appui de bouton (non retenu)
//! - `otbr/<nom>/state`     état d'un routeur de bordure (retenu)
//!
//! API locale (`http.listen`, 127.0.0.1) : mise en service, commandes, noms.

mod autoallow;
mod commands;
mod config;
mod gateway;
mod http;
mod labels;
mod model;
mod mqtt;
mod nodecache;
mod otbr;
mod ping;
mod steps;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use matter_controller::{AttestationTrust, FabricConfig, FileStore, MatterController, MatterTime};

use crate::config::Config;
use crate::gateway::{now_s, Gateway};

const RCAC_ID: u64 = 1;
const COMMISSIONER_NODE_ID: u64 = 1;

fn config_path() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--config" {
            if let Some(p) = args.next() {
                return PathBuf::from(p);
            }
        }
    }
    PathBuf::from("/etc/matter-gateway/config.toml")
}

/// Ouvre le contrôleur et crée la fabric Pi5 au premier lancement.
async fn open_controller(cfg: &Config) -> Result<MatterController> {
    let c = &cfg.controller;
    let trust = AttestationTrust::from_dirs(&c.paa_dir, &c.cd_dir)
        .context("chargement des racines d'attestation (PAA / CD)")?;
    let store = Arc::new(FileStore::new(&c.state_file));
    let controller = MatterController::builder(store)
        .attestation_trust(trust)
        .admin_vendor_id(c.admin_vendor_id)
        .build()
        .await
        .context("ouverture du contrôleur Matter")?;
    let fabrics = controller.fabrics().await.context("liste des fabrics")?;
    match fabrics.first() {
        None => {
            controller
                .create_fabric(FabricConfig::new(
                    c.fabric_id,
                    RCAC_ID,
                    COMMISSIONER_NODE_ID,
                    (
                        MatterTime::from_unix_secs(now_s().saturating_sub(3600)),
                        MatterTime::NO_EXPIRY,
                    ),
                ))
                .await
                .context("création de la fabric")?;
            tracing::info!("fabric Pi5 créée (état neuf)");
        }
        Some(f) if f.fabric_id != c.fabric_id => {
            tracing::warn!(
                "fabric existante 0x{:016X} différente de controller.fabric_id : on garde l'existante",
                f.fabric_id
            );
        }
        Some(_) => {}
    }
    Ok(controller)
}

/// Impose l'adaptateur Bluetooth (avant tout usage) et vérifie au démarrage qu'il répond : une
/// seule session D-Bus BlueZ par processus, gardée ensuite par matter-ble.
fn prepare_ble(adapter: &str) {
    if !adapter.is_empty() {
        matter_ble::central::set_adapter_name(adapter);
    }
    let name = if adapter.is_empty() { "premier listé" } else { adapter }.to_owned();
    tokio::spawn(async move {
        match matter_ble::central::BleCentral::new().await {
            Ok(_) => tracing::info!(adaptateur = %name, "Bluetooth prêt pour la mise en service"),
            Err(e) => tracing::warn!(adaptateur = %name, "Bluetooth indisponible : {e}"),
        }
    });
}

#[tokio::main]
async fn main() -> Result<()> {
    // Débogage du seul module de mise en service de matter-commissioning, même avec RUST_LOG
    // (l'unité systemd le fixe) : il dit pourquoi l'étape CASE a échoué. Jamais tout le crate :
    // ses autres modules tracent le contenu des messages, dont le jeu de données Thread.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
        .add_directive("matter_commissioning::driver::commission=debug".parse()?);
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();

    let path = config_path();
    let cfg = Config::load(&path)?;
    tracing::info!("configuration {} : {} OTBR", path.display(), cfg.otbr.len());
    let labels = labels::Labels::load(&cfg.controller.labels_file)?;
    let auto_allow = autoallow::AutoAllow::load(&cfg.auto_allow_file())?;
    let withdrawn = autoallow::AutoAllow::load(&cfg.withdrawn_file())?;
    if cfg.ble.enabled {
        prepare_ble(&cfg.ble.adapter);
    }
    let controller = open_controller(&cfg).await?;
    let (publisher, reconnected) = mqtt::spawn(&cfg.mqtt);
    let listen = cfg.http.listen.clone();
    let memo = nodecache::NodeCache::load(&cfg.node_cache_file())?;
    let gw = Gateway::new(cfg, controller, publisher, labels, auto_allow, withdrawn, memo);
    gw.watch_commissioning();

    let n = gw.start_known_nodes().await?;
    tracing::info!("{n} nœud(s) connu(s), abonnements lancés");

    {
        let gw = gw.clone();
        tokio::spawn(async move {
            loop {
                reconnected.notified().await;
                gw.republish_all().await;
            }
        });
    }
    {
        let gw = gw.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(30));
            loop {
                tick.tick().await;
                gw.publish_stats().await;
            }
        });
    }
    tokio::spawn(gw.clone().run_otbr());

    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .with_context(|| format!("écoute HTTP {listen}"))?;
    tracing::info!("API locale sur {listen}");
    let app = http::router(gw.clone());
    let server = axum::serve(listener, app).with_graceful_shutdown(shutdown());
    server.await.context("serveur HTTP")?;

    tracing::info!("arrêt demandé");
    gw.publisher.disconnect().await;
    Ok(())
}

async fn shutdown() {
    use tokio::signal::unix::{signal, SignalKind};
    let Ok(mut term) = signal(SignalKind::terminate()) else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
