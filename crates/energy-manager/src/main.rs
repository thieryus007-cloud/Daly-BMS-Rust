use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::info;
use tracing_subscriber::EnvFilter;

mod bus;
mod config;
mod http_clients;
mod live_ws;
mod logic;
mod monitoring;
mod mqtt;
mod persist;
mod supervise;
mod types;

use bus::AppBus;
use types::EnergyState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // --- Logging ---
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    info!("energy-manager starting");

    // --- Config ---
    let cfg = config::load()?;
    info!("Config loaded — portal_id={}, mqtt={}:{}",
        cfg.victron.portal_id, cfg.mqtt.host, cfg.mqtt.port);

    // `--check-config` : dry-run parse + validation (audit 2026-06 §12).
    if std::env::args().any(|a| a == "--check-config") {
        println!("Config OK");
        return Ok(());
    }

    // --- Shared state ---
    let state: Arc<RwLock<EnergyState>> =
        Arc::new(RwLock::new(EnergyState::with_mppts(&cfg.victron.mppt_list())));

    // --- Bus ---
    let (bus, receivers) = AppBus::new();

    // --- MQTT topics ---
    let mut topics = mqtt::topics::all_subscriptions(
        &cfg.victron.portal_id,
        cfg.victron.vebus_instance,
        &cfg.victron.mppt_list(),
        cfg.victron.pvinverter_instance,
        cfg.victron.smartshunt_instance,
        cfg.victron.inverter_rs_instance,
        &cfg.victron.tasmota_waterheater_id,
    );
    // Règles des clim Toshiba (opt-in) : disponibilité, config retenue, Tasmota clim.
    topics.extend(logic::toshiba_ac::rules_subscriptions(&cfg.toshiba_ac));
    // Décision de home-rules pour le chauffe-eau (appliquée si `water_heater.pilote` = automatismes).
    topics.push(cfg.water_heater.decision_topic.clone());
    // Seuils du chauffe-eau publiés par home-rules (appliqués si `water_heater.seuils_pilote` =
    // automatismes). Document retenu, republié seulement s'il change : le récepteur est créé
    // avant le client MQTT pour ne jamais manquer celui reçu à la connexion.
    topics.push(logic::water_heater::seuils::SEUILS_TOPIC.to_string());

    // Config chauffe-eau partagée (Arc<RwLock>) : le serveur HTTP la lit pour
    // /api/rules-status, et le poller LG y lit `temp_max_c` pour ancrer le chrono
    // « cuve à température cible ». Seuils rechargeables à chaud (POST /api/v1/em/rules/reload)
    // ou publiés par home-rules.
    let wh_cfg = Arc::new(RwLock::new(cfg.water_heater.clone()));
    let seuils: logic::water_heater::seuils::Partage =
        Arc::new(RwLock::new(logic::water_heater::seuils::EtatSeuils::new(&cfg.water_heater)));
    supervise::spawn_critical(logic::water_heater::seuils::task(bus.subscribe_mqtt(), wh_cfg.clone(), seuils.clone()));
    // Réglages de la coupure DEYE publiés par home-rules (appliqués si `deye.reglages_pilote` =
    // automatismes) : même principe, récepteur créé avant le client MQTT.
    topics.push(logic::deye_command::reglages::REGLAGES_TOPIC.to_string());
    let deye_reglages: logic::deye_command::reglages::Partage =
        Arc::new(RwLock::new(logic::deye_command::reglages::EtatReglages::new(&cfg.deye)));
    supervise::spawn_critical(logic::deye_command::reglages::task(bus.subscribe_mqtt(), deye_reglages.clone()));

    // --- Spawn persist MQTT watcher (retained topics at startup) : récepteur créé avant le
    //     client MQTT, pour ne manquer aucun message retenu reçu à la connexion ---
    spawn_persist_watcher(bus.subscribe_mqtt(), state.clone());

    // --- Spawn MQTT client ---
    mqtt::client::spawn(&cfg.mqtt, topics, bus.clone(), receivers.mqtt_out_rx).await?;

    // Section Toshiba partagée : `pilotes` et `decision_max_age_secs` rechargeables à chaud
    // (POST /api/v1/em/rules/reload {"name":"toshiba_ac"}).
    let ta_cfg = Arc::new(RwLock::new(cfg.toshiba_ac.clone()));

    // --- LG ThinQ client ---
    let lg_client = http_clients::lg_thinq::spawn_poller(
        cfg.lg_thinq.clone(),
        bus.clone(),
        state.clone(),
        wh_cfg.clone(),
    ).await;
    let lg_arc = lg_client.map(Arc::new);

    // --- Open-Meteo ---
    http_clients::open_meteo::spawn(
        cfg.open_meteo.clone(),
        bus.clone(),
        state.clone(),
    ).await;

    // --- Logic modules ---
    let vic = Arc::new(cfg.victron.clone());

    logic::inverter::spawn(vic.clone(), bus.clone(), state.clone()).await;
    logic::inverter_rs::spawn(vic.clone(), bus.clone(), state.clone()).await;
    logic::smartshunt::spawn(vic.clone(), bus.clone(), state.clone()).await;
    logic::irradiance::spawn(bus.clone(), state.clone(), cfg.solar.bms_server_url.clone()).await;
    logic::tasmota::spawn(vic.clone(), bus.clone(), state.clone()).await;
    logic::toshiba_ac::spawn(cfg.toshiba_ac.clone(), ta_cfg.clone(), bus.clone(), state.clone()).await;
    logic::switch_ats::spawn(bus.clone(), state.clone()).await;
    logic::platform::spawn(cfg.platform.clone(), bus.clone()).await;
    logic::charge_current::spawn(vic.clone(), cfg.charge_current.clone(), bus.clone(), state.clone()).await;
    logic::solar_power::spawn(vic.clone(), cfg.solar.clone(), bus.clone(), state.clone()).await;
    logic::deye_command::spawn(vic.clone(), cfg.deye.clone(), bus.clone(), state.clone(), deye_reglages.clone()).await;
    logic::water_heater::spawn(wh_cfg.clone(), lg_arc.clone(), bus.clone(), state.clone(), seuils.clone()).await;
    logic::meteo::spawn(cfg.solar.clone(), bus.clone(), state.clone()).await;
    logic::victron_keepalive::spawn(cfg.victron.portal_id.clone(), bus.clone()).await;

    // --- Live WebSocket + REST server ---
    let bind         = cfg.api.bind.clone();
    let live_tx      = bus.live.clone();
    let srv_state    = state.clone();
    let srv_lg       = lg_arc.clone();
    let srv_wh_cfg   = wh_cfg.clone();
    let srv_ta_cfg   = ta_cfg.clone();
    let srv_seuils   = seuils.clone();
    let srv_deye     = deye_reglages.clone();
    let srv_bus      = bus.clone();
    supervise::spawn_critical(async move {
        live_ws::server::serve(&bind, live_tx, srv_state, srv_lg, srv_wh_cfg, srv_ta_cfg, srv_seuils, srv_deye, srv_bus).await;
    });

    // --- Module monitoring Pi5 (métriques système + tokio).
    //     Publication MQTT vers `santuario/em/metrics` — daly-bms souscrit
    //     et écrit dans redb. L'ancien POST VM est conservé pour compat. ---
    monitoring::spawn(cfg.water_heater.vm_url.clone(), bus.clone(), state.clone());

    info!("energy-manager fully started");

    // Notifie systemd que le service est prêt (Type=notify)
    let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Ready]);

    // Heartbeat watchdog systemd (doit arriver avant WatchdogSec=60)
    supervise::spawn_critical(async {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            ticker.tick().await;
            let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Watchdog]);
        }
    });

    // Tout le travail vit dans les tâches spawnées — le main attend le signal
    // d'arrêt (audit 2026-06 §5) : SIGTERM (systemd stop/restart) ou SIGINT.
    // Sortie propre (code 0) + notification STOPPING au lieu d'une mort brute.
    wait_for_shutdown_signal().await;
    let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Stopping]);
    info!("Arrêt gracieux energy-manager");
    Ok(())
}

/// Résout au premier SIGTERM ou SIGINT.
async fn wait_for_shutdown_signal() {
    use tokio::signal::unix::{signal, SignalKind};
    match signal(SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = term.recv() => {}
                r = tokio::signal::ctrl_c() => { let _ = r; }
            }
        }
        Err(e) => {
            tracing::warn!("Inscription SIGTERM impossible ({e}) — arrêt sur SIGINT uniquement");
            let _ = tokio::signal::ctrl_c().await;
        }
    }
    info!("Signal d'arrêt reçu — fermeture gracieuse en cours");
}

/// Subscribes to MQTT retained topics for persist restoration.
fn spawn_persist_watcher(
    mut rx: tokio::sync::broadcast::Receiver<Arc<types::MqttIncoming>>,
    state: Arc<RwLock<EnergyState>>,
) {
    // spawn_critical (audit 2026-06 §9) : la boucle sort normalement sur
    // RecvError::Closed — la restauration des baselines s'arrêtait alors en
    // silence. Fin de boucle = restart propre par systemd.
    supervise::spawn_critical(async move {
        loop {
            let msg = match rx.recv().await {
                Ok(m) => m,
                // Lagged : on a raté des messages (récepteur lent) → continuer.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                // Closed : plus aucun émetteur → sortir au lieu de boucler à vide.
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            if !msg.retain {
                continue;
            }
            match msg.topic.as_str() {
                "santuario/persist/pvinv_baseline" => {
                    persist::baseline::on_retained_baseline(msg.payload_str(), &state).await;
                }
                "santuario/persist/yield_yesterday" => {
                    persist::baseline::on_retained_yield_yesterday(msg.payload_str(), &state).await;
                }
                "santuario/persist/deye_state" => {
                    persist::deye_state::on_retained_deye_state(msg.payload_str(), &state).await;
                }
                crate::mqtt::topics::publish::COMPTEURS_BATTERIE => {
                    persist::batterie::on_retained_compteurs(msg.payload_str(), &state).await;
                }
                logic::water_heater::garantie::SUIVI_TOPIC => {
                    logic::water_heater::garantie::on_retained(msg.payload_str(), &state).await;
                }
                logic::water_heater::manuel::TOPIC => {
                    logic::water_heater::manuel::on_retained(msg.payload_str(), &state).await;
                }
                _ => {}
            }
        }
    });
}
