//! `dbus-mqtt-venus` — Bridge MQTT → D-Bus Venus OS (batteries + capteurs)
//!
//! Ce binaire enregistre sur le D-Bus du Victron GX (Venus OS) :
//! - `com.victronenergy.battery.{n}` pour chaque BMS (topic `bms/{n}/venus`)
//! - `com.victronenergy.temperature.{n}` pour chaque capteur température
//!   (topic `heat/{n}/venus` — outdoor temp, water heater…)
//!
//! ## Flux
//!
//! ```text
//! [MQTT: bms/{n}/venus]  → [BatteryManager] → [D-Bus: com.victronenergy.battery.{n}]
//! [MQTT: heat/{n}/venus] → [SensorManager]  → [D-Bus: com.victronenergy.temperature.{n}]
//!                                                    ↓
//!                                             [Venus systemcalc → VRM Portal]
//! ```
//!
//! ## Utilisation
//!
//! ```sh
//! # Production (Venus OS)
//! dbus-mqtt-venus --config /data/daly-bms/config.toml
//!
//! # Développement (D-Bus session bus)
//! DALY_CONFIG=Config.toml dbus-mqtt-venus
//! ```

mod battery_service;
mod config;
mod custom_names;
mod dvcc_bms;
mod dvcc_service;
mod grid_manager;
mod grid_service;
mod heatpump_manager;
mod heatpump_service;
mod manager;
mod meteo_manager;
mod meteo_service;
mod mqtt_source;
mod platform_manager;
mod platform_service;
mod pvinverter_manager;
mod pvinverter_service;
mod sensor_manager;
mod switch_manager;
mod switch_service;
mod temperature_service;
mod types;

use anyhow::Result;
use clap::Parser;
use config::VenusServiceConfig;
use grid_manager::GridManager;
use heatpump_manager::HeatpumpManager;
use manager::BatteryManager;
use meteo_manager::MeteoManager;
use mqtt_source::{
    start_grid_mqtt_source, start_heatpump_mqtt_source, start_meteo_mqtt_source,
    start_mqtt_source, start_platform_mqtt_source, start_pvinverter_mqtt_source,
    start_sensor_mqtt_source, start_switch_mqtt_source,
};
use platform_manager::PlatformManager;
use pvinverter_manager::PvinverterManager;
use sensor_manager::SensorManager;
use switch_manager::SwitchManager;
use std::path::PathBuf;
use tokio::sync::mpsc;
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, fmt};

// =============================================================================
// CLI
// =============================================================================

#[derive(Parser, Debug)]
#[command(
    name    = "dbus-mqtt-venus",
    about   = "Venus OS D-Bus bridge service — MQTT → D-Bus for any device type",
    version = env!("CARGO_PKG_VERSION"),
)]
struct Cli {
    /// Chemin vers le fichier de configuration TOML.
    /// Si absent, utilise DALY_CONFIG ou Config.toml / /etc/daly-bms/config.toml.
    #[arg(short, long, env = "DALY_CONFIG")]
    config: Option<PathBuf>,

    /// Override: bus D-Bus à utiliser ("system" ou "session")
    #[arg(long, env = "VENUS_DBUS_BUS")]
    dbus_bus: Option<String>,
}

// =============================================================================
// Point d'entrée
// =============================================================================

// =============================================================================
// Supervision des tâches critiques (audit robustesse §2)
// =============================================================================

/// Lance une tâche critique de service. Si son future se termine (retour) — ce
/// qui ne doit jamais arriver pour une boucle de bridge MQTT→D-Bus — on log une
/// erreur fatale et on arrête le process pour forcer un redémarrage propre par
/// le superviseur (runit sur Venus OS, systemd sur Pi5). Auparavant, seul le
/// PlatformManager (bloquant) terminait le process : un manager dont `run()`
/// retournait (D-Bus perdu) mourait silencieusement, le service restant « up »
/// alors qu'un bridge était éteint. Les panics sont déjà fatals via
/// `panic = "abort"` (profil release) ; ce helper couvre les retours propres.
pub(crate) fn spawn_critical<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::task::spawn(async move {
        fut.await;
        error!(
            "Une tâche critique de bridge s'est terminée de façon inattendue — \
             arrêt du process pour redémarrage par le superviseur"
        );
        // Laisse le temps aux logs de partir avant l'exit.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        std::process::exit(1);
    });
}

#[tokio::main]
async fn main() -> Result<()> {
    // Initialiser le logging
    fmt()
        .with_env_filter(
            EnvFilter::try_from_env("RUST_LOG")
                .unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();

    // Charger la configuration
    let mut cfg = match &cli.config {
        Some(path) => VenusServiceConfig::load(path)?,
        None       => VenusServiceConfig::load_default()?,
    };

    // Override CLI
    if let Some(bus) = cli.dbus_bus {
        cfg.venus.dbus_bus = bus;
    }

    // Noms saisis dans la console Venus : `custom-names.json` à côté du fichier de config
    // (sur le GX : /data/daly-bms/custom-names.json, non réécrit par les redéploiements).
    let names_path = cli
        .config
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.join("custom-names.json")))
        .unwrap_or_else(|| PathBuf::from("/data/daly-bms/custom-names.json"));
    custom_names::init(&names_path);

    info!(
        version            = env!("CARGO_PKG_VERSION"),
        dbus_bus           = %cfg.venus.dbus_bus,
        mqtt_host          = %cfg.mqtt.host,
        bms_prefix         = %cfg.mqtt.topic_prefix,
        heat_prefix        = %cfg.heat.topic_prefix,
        heatpump_prefix    = %cfg.heatpump.topic_prefix,
        meteo_topic        = %cfg.meteo.topic,
        switch_prefix      = %cfg.switch.topic_prefix,
        grid_prefix        = %cfg.grid.topic_prefix,
        pvinverter_prefix  = %cfg.pvinverter.topic_prefix,
        platform_topic     = %cfg.platform.topic,
        bms_count          = cfg.bms.len(),
        sensor_count       = cfg.sensors.len(),
        heatpump_count     = cfg.heatpumps.len(),
        switch_count       = cfg.switches.len(),
        grid_count         = cfg.grids.len(),
        pvinverter_count   = cfg.pvinverters.len(),
        "dbus-mqtt-venus démarrage"
    );

    if !cfg.venus.enabled {
        info!("Service Venus désactivé dans la config (venus.enabled = false). Sortie.");
        return Ok(());
    }

    // -------------------------------------------------------------------------
    // Bridge BMS batteries : MQTT bms/{n}/venus → D-Bus battery.{n}
    // -------------------------------------------------------------------------
    let (bms_tx, bms_rx) = mpsc::channel(64);
    let mqtt_cfg = cfg.mqtt.clone();
    spawn_critical(async move {
        start_mqtt_source(mqtt_cfg, bms_tx).await;
    });

    let battery_manager = BatteryManager::new(cfg.venus.clone(), cfg.bms, bms_rx);
    spawn_critical(async move {
        if let Err(e) = battery_manager.run().await {
            error!("BatteryManager terminé avec erreur : {:#}", e);
        }
    });

    // -------------------------------------------------------------------------
    // Bridge capteurs température : MQTT heat/{n}/venus → D-Bus temperature.{n}
    // -------------------------------------------------------------------------
    let (sensor_tx, sensor_rx) = mpsc::channel(64);
    let mqtt_cfg2    = cfg.mqtt.clone();
    let heat_prefix  = cfg.heat.topic_prefix.clone();
    spawn_critical(async move {
        start_sensor_mqtt_source(mqtt_cfg2, heat_prefix, sensor_tx).await;
    });

    let sensor_manager = SensorManager::new(cfg.venus.clone(), cfg.sensors, sensor_rx);
    spawn_critical(async move {
        if let Err(e) = sensor_manager.run().await {
            error!("SensorManager terminé avec erreur : {:#}", e);
        }
    });

    // -------------------------------------------------------------------------
    // Bridge heatpump : MQTT heatpump/{n}/venus → D-Bus heatpump.{n}
    // -------------------------------------------------------------------------
    let (heatpump_tx, heatpump_rx) = mpsc::channel(64);
    let mqtt_cfg3       = cfg.mqtt.clone();
    let heatpump_prefix = cfg.heatpump.topic_prefix.clone();
    spawn_critical(async move {
        start_heatpump_mqtt_source(mqtt_cfg3, heatpump_prefix, heatpump_tx).await;
    });

    let heatpump_manager = HeatpumpManager::new(cfg.venus.clone(), cfg.heatpumps, heatpump_rx);
    spawn_critical(async move {
        if let Err(e) = heatpump_manager.run().await {
            error!("HeatpumpManager terminé avec erreur : {:#}", e);
        }
    });

    // -------------------------------------------------------------------------
    // Bridge météo : MQTT santuario/meteo/venus → D-Bus com.victronenergy.meteo
    // -------------------------------------------------------------------------
    let (meteo_tx, meteo_rx) = mpsc::channel(16);
    let mqtt_cfg4    = cfg.mqtt.clone();
    let meteo_topic  = cfg.meteo.topic.clone();
    spawn_critical(async move {
        start_meteo_mqtt_source(mqtt_cfg4, meteo_topic, meteo_tx).await;
    });

    let meteo_manager = MeteoManager::new(cfg.venus.clone(), cfg.meteo, meteo_rx);
    spawn_critical(async move {
        if let Err(e) = meteo_manager.run().await {
            error!("MeteoManager terminé avec erreur : {:#}", e);
        }
    });

    // -------------------------------------------------------------------------
    // Bridge switch/ATS : MQTT santuario/switch/{n}/venus → D-Bus com.victronenergy.switch.{n}
    // -------------------------------------------------------------------------
    let (switch_tx, switch_rx) = mpsc::channel(32);
    let mqtt_cfg5      = cfg.mqtt.clone();
    let switch_prefix  = cfg.switch.topic_prefix.clone();
    spawn_critical(async move {
        start_switch_mqtt_source(mqtt_cfg5, switch_prefix, switch_tx).await;
    });

    let switch_manager = SwitchManager::new(cfg.venus.clone(), cfg.switches, switch_rx, cfg.mqtt.clone());
    spawn_critical(async move {
        if let Err(e) = switch_manager.run().await {
            error!("SwitchManager terminé avec erreur : {:#}", e);
        }
    });

    // -------------------------------------------------------------------------
    // Bridge grid/acload : MQTT santuario/grid/{n}/venus → D-Bus com.victronenergy.grid.{n}
    // -------------------------------------------------------------------------
    let (grid_tx, grid_rx) = mpsc::channel(32);
    let mqtt_cfg6    = cfg.mqtt.clone();
    let grid_prefix  = cfg.grid.topic_prefix.clone();
    spawn_critical(async move {
        start_grid_mqtt_source(mqtt_cfg6, grid_prefix, grid_tx).await;
    });

    let grid_manager = GridManager::new(cfg.venus.clone(), cfg.grids, grid_rx);
    spawn_critical(async move {
        if let Err(e) = grid_manager.run().await {
            error!("GridManager terminé avec erreur : {:#}", e);
        }
    });

    // -------------------------------------------------------------------------
    // Bridge pvinverter/ET112 : MQTT santuario/pvinverter/{n}/venus → D-Bus com.victronenergy.pvinverter.{n}
    // -------------------------------------------------------------------------
    let (pvinverter_tx, pvinverter_rx) = mpsc::channel(32);
    let mqtt_cfg7          = cfg.mqtt.clone();
    let pvinverter_prefix  = cfg.pvinverter.topic_prefix.clone();
    spawn_critical(async move {
        start_pvinverter_mqtt_source(mqtt_cfg7, pvinverter_prefix, pvinverter_tx).await;
    });

    let pvinverter_manager = PvinverterManager::new(cfg.venus.clone(), cfg.pvinverters, pvinverter_rx);
    spawn_critical(async move {
        if let Err(e) = pvinverter_manager.run().await {
            error!("PvinverterManager terminé avec erreur : {:#}", e);
        }
    });

    // -------------------------------------------------------------------------
    // Bridge platform : MQTT santuario/platform/venus → D-Bus com.victronenergy.santuario.pi5
    // Le PlatformManager est le dernier et bloque le thread principal
    // -------------------------------------------------------------------------
    let (platform_tx, platform_rx) = mpsc::channel(16);
    let mqtt_cfg8      = cfg.mqtt.clone();
    let platform_topic = cfg.platform.topic.clone();
    spawn_critical(async move {
        start_platform_mqtt_source(mqtt_cfg8, platform_topic, platform_tx).await;
    });

    let platform_manager = PlatformManager::new(cfg.venus, cfg.platform, platform_rx);
    if let Err(e) = platform_manager.run().await {
        error!("PlatformManager terminé avec erreur : {:#}", e);
        std::process::exit(1);
    }

    Ok(())
}
