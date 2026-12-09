//! Point d'entrée firmware ESP32 — relie `machine::Client` (protocole SUZUMI
//! pur) aux couches I/O ESP-IDF (`uart`, `wifi`, `mqtt`).
//!
//! Identité du nœud et secret WiFi injectés **au build**, jamais commités
//! (règle projet #12) :
//! ```text
//! $env:NODE_NAME="Shorai-31"; $env:WIFI_PASS="..."; cargo +esp run --release --features esp32
//! ```
//! `NODE_NAME` par défaut : `Shorai-31` (cette première unité). Pour dupliquer
//! sur les 2 autres, changer uniquement `NODE_NAME` (`Shorai-32`/`-33`).

use std::time::Instant;

use esp_idf_hal::peripherals::Peripherals;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::nvs::EspDefaultNvsPartition;

use toshiba_suzumi_protocol::config::NodeConfig;
use toshiba_suzumi_protocol::machine::Client;
use toshiba_suzumi_protocol::mqtt::ToshibaMqtt;
use toshiba_suzumi_protocol::mqtt_payload::{parse_command, state_to_json};
use toshiba_suzumi_protocol::ota;
use toshiba_suzumi_protocol::uart::ToshibaUart;
use toshiba_suzumi_protocol::wifi;

/// Republie l'état même sans changement après ce délai (heartbeat télémétrie).
const HEARTBEAT_MS: u32 = 60_000;

/// Logger minimal basé sur `println!` (écrit via `write()`, non bufferisé).
///
/// `esp_idf_svc::log` (`EspLogger`/`init_from_env`) écrit via `fwrite()` sur
/// le `FILE*` `stdout` de newlib — bufferisé par bloc tant que le flux n'est
/// pas reconnu comme un terminal, donc les messages s'accumulent dans un
/// buffer RAM jamais vidé et n'atteignent jamais l'UART. `println!` passe
/// par l'appel système `write()` directement (confirmé fiable pendant le
/// debug initial de ce firmware) : on s'appuie dessus plutôt que sur le
/// mécanisme fwrite d'esp-idf-svc.
struct StdoutLogger;

impl log::Log for StdoutLogger {
    fn enabled(&self, _metadata: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        println!("{} {}: {}", record.level(), record.target(), record.args());
    }

    fn flush(&self) {}
}

static LOGGER: StdoutLogger = StdoutLogger;

fn main() -> anyhow::Result<()> {
    // `app_main()` (glue esp-idf-sys) appelle déjà `link_patches()` avant
    // nous → pas besoin de le refaire ici.
    log::set_logger(&LOGGER).ok();
    log::set_max_level(log::LevelFilter::Info);

    let node_name = option_env!("NODE_NAME").unwrap_or("Shorai-31");
    let wifi_pass = option_env!("WIFI_PASS").unwrap_or("");
    let cfg = NodeConfig::new(node_name).with_planned_ip().with_wifi_pass(wifi_pass);
    cfg.validate()
        .map_err(|e| anyhow::anyhow!("NodeConfig invalide : {e:?}"))?;
    log::info!("Démarrage nœud {} ({})", cfg.node_name, cfg.topics().base());

    let peripherals = Peripherals::take()?;
    let sys_loop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;

    // WiFi + MQTT : sans eux l'unité n'est plus joignable (ni commande, ni
    // OTA). Un échec ne doit donc jamais laisser le firmware arrêté :
    // `network_failed` redémarre pour réessayer, ou rebascule sur le firmware
    // précédent (échec définitif / échecs répétés) — cf. `ota::network_failed`.
    let (_wifi, wifi_cred) = match wifi::connect(peripherals.modem, sys_loop, nvs, &cfg) {
        Ok(v) => v,
        Err(e) => {
            let definitive = e.downcast_ref::<wifi::NoStoredCredentials>().is_some();
            ota::network_failed(&e, definitive)
        }
    };
    log::info!("WiFi connecté");
    let mut mqtt = match ToshibaMqtt::connect(&cfg) {
        Ok(m) => m,
        Err(e) => ota::network_failed(&e, false),
    };
    log::info!("MQTT connecté ({}:{})", cfg.mqtt_host, cfg.mqtt_port);
    ota::network_ok();
    let mut uart = ToshibaUart::new(
        peripherals.uart1,
        peripherals.pins.gpio33,
        peripherals.pins.gpio32,
    )?;

    // WiFi + MQTT fonctionnent : ce firmware est confirmé valide (utile si
    // CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE est un jour activé — sans ce
    // marquage, un reset avant cet appel déclencherait un rollback auto).
    // Échec attendu (ESP_FAIL) tant que l'`otadata` est vierge, c.-à-d. après
    // un flash USB et avant la 1re OTA : sans conséquence, d'où le niveau info.
    {
        let mut ota = esp_idf_svc::ota::EspOta::new()?;
        if let Err(e) = ota.mark_running_slot_valid() {
            log::info!("OTA : slot courant non marqué valide ({e}) — normal avant la 1re OTA");
        }
    }

    // Identité du firmware en cours (retained) : permet de vérifier une OTA
    // par MQTT seul, sans câble série.
    let topics = cfg.topics();
    let firmware_info = format!(
        "{{\"version\":\"{}\",\"build\":\"{}\",\"slot\":\"{}\",\"wifi_cred\":\"{}\"}}",
        env!("CARGO_PKG_VERSION"),
        env!("FW_BUILD"),
        ota::running_slot(),
        wifi_cred
    );
    log::info!("Firmware : {firmware_info}");
    mqtt.publish(&topics.firmware(), &firmware_info, true);
    let ota_status_topic = topics.ota_status();

    let mut client = Client::new();
    let start = Instant::now();
    let now_ms = || -> u32 { start.elapsed().as_millis() as u32 };
    client.start(now_ms());

    let mut last_published: Option<String> = None;
    let mut last_publish_ms: u32 = now_ms();

    loop {
        let now = now_ms();

        client.on_tick(now);
        uart.poll_rx(&mut client, now);
        uart.poll_tx(&mut client, now);

        for payload in mqtt.drain_commands() {
            match parse_command(&payload) {
                Ok(cmds) => {
                    for c in cmds {
                        client.apply_command(c);
                    }
                }
                Err(e) => log::warn!("Commande MQTT invalide ({payload}) : {e:?}"),
            }
        }

        // `update_from_url` ne retourne jamais `Ok` (redémarre directement sur
        // succès) ; une `Err` laisse ce firmware continuer de tourner.
        for url in mqtt.drain_ota_requests() {
            let url = url.trim().to_string();
            let result = {
                let mut report = |msg: &str| mqtt.publish(&ota_status_topic, msg, false);
                ota::update_from_url(&url, &cfg.mqtt_host, &mut report)
            };
            if let Err(e) = result {
                log::warn!("OTA échouée ({url}) : {e:#}");
                mqtt.publish(&ota_status_topic, &format!("error {e:#}"), false);
            }
        }

        let json = state_to_json(client.status());
        let due_heartbeat = now.wrapping_sub(last_publish_ms) > HEARTBEAT_MS;
        if last_published.as_deref() != Some(json.as_str()) || due_heartbeat {
            mqtt.publish_state(&json);
            last_published = Some(json);
            last_publish_ms = now;
        }

        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
