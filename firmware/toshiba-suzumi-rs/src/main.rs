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

use toshiba_suzumi_protocol::config::{node_for_mac, NodeConfig, UNIT_TZ};
use toshiba_suzumi_protocol::ha_discovery::discovery_messages;
use toshiba_suzumi_protocol::machine::Client;
use toshiba_suzumi_protocol::mqtt::ToshibaMqtt;
use toshiba_suzumi_protocol::mqtt_payload::{parse_command, parse_diag, state_to_json};
use toshiba_suzumi_protocol::netdiag::NetSupervisor;
use toshiba_suzumi_protocol::ota;
use toshiba_suzumi_protocol::protocol::LocalTime;
use toshiba_suzumi_protocol::uart::ToshibaUart;
use toshiba_suzumi_protocol::wifi;

/// Republie l'état même sans changement après ce délai (heartbeat télémétrie).
const HEARTBEAT_MS: u32 = 60_000;
/// Période de publication du diagnostic réseau (`<base>/net`).
const NET_DIAG_MS: u32 = 60_000;
/// Re-réglage périodique de l'horloge de l'unité (dérive).
const CLOCK_RESYNC_MS: u32 = 6 * 3_600_000;

/// Heure locale (fuseau [`UNIT_TZ`]) si l'horloge système est synchronisée
/// (SNTP) ; `None` avant la première synchronisation.
fn local_time() -> Option<LocalTime> {
    use esp_idf_svc::sys;
    // SAFETY : `time`/`localtime_r` de newlib, structure `tm` locale.
    unsafe {
        let now = sys::time(core::ptr::null_mut());
        let mut tm: sys::tm = core::mem::zeroed();
        if sys::localtime_r(&now, &mut tm).is_null() || tm.tm_year + 1900 < 2025 {
            return None;
        }
        Some(LocalTime {
            year: (tm.tm_year + 1900) as u16,
            month: (tm.tm_mon + 1) as u8,
            day: tm.tm_mday as u8,
            hour: tm.tm_hour as u8,
            minute: tm.tm_min as u8,
            second: tm.tm_sec as u8,
            weekday: tm.tm_wday as u8,
        })
    }
}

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
    // Avant tout le reste : un firmware qui plante en boucle revient seul au
    // précédent (cf. `ota::check_crash_loop`).
    ota::check_crash_loop();

    // Nom du nœud : d'abord d'après la MAC de la carte (une image OTA commune
    // ne peut alors pas renommer une carte), sinon celui de la compilation.
    let mut mac = [0u8; 6];
    // SAFETY : tampon de 6 octets valide ; lecture eFuse, WiFi non requis.
    let mac_ok = unsafe {
        esp_idf_svc::sys::esp_read_mac(mac.as_mut_ptr(), esp_idf_svc::sys::esp_mac_type_t_ESP_MAC_WIFI_STA)
    } == esp_idf_svc::sys::ESP_OK;
    let build_name = option_env!("NODE_NAME").unwrap_or("Shorai-31");
    let node_name = mac_ok.then(|| node_for_mac(mac)).flatten().unwrap_or(build_name);
    log::info!(
        "MAC {} → nœud {node_name} (compilé pour {build_name})",
        mac.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")
    );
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
    let (mut wifi, wifi_cred, wifi_password) = match wifi::connect(peripherals.modem, sys_loop, nvs, &cfg) {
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

    // Heure (SNTP) pour régler l'horloge de l'unité, condition du comptage
    // d'énergie. Fuseau via la variable TZ de newlib.
    std::env::set_var("TZ", UNIT_TZ);
    // SAFETY : relit TZ, sans argument.
    unsafe { esp_idf_svc::sys::tzset() };
    let _sntp = esp_idf_svc::sntp::EspSntp::new_default()?;
    let mut uart = ToshibaUart::new(
        peripherals.uart1,
        peripherals.pins.gpio25,
        peripherals.pins.gpio26,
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
    // Découverte Home Assistant (retenue) : republiée à chaque reconnexion.
    let ha_config = discovery_messages(cfg.hostname(), &topics, env!("FW_BUILD"));
    for (t, p) in &ha_config {
        mqtt.publish(t, p, true);
    }
    let ota_status_topic = topics.ota_status();
    let net_topic = topics.net();
    let uart_topic = topics.uart();
    let diag_result_topic = format!("{}/result", topics.diag());
    let mut net = NetSupervisor::new(&cfg.wifi_ssid, &wifi_password);
    drop(wifi_password);

    let mut client = Client::new();
    let start = Instant::now();
    let now_ms = || -> u32 { start.elapsed().as_millis() as u32 };
    client.start(now_ms());

    let mut last_published: Option<String> = None;
    let mut last_publish_ms: u32 = now_ms();
    let mut last_net_ms: u32 = now_ms().wrapping_sub(NET_DIAG_MS);
    let mut was_online = false;
    let mut last_clock_ms: Option<u32> = None;
    let mut stable = false;

    loop {
        let now = now_ms();

        // ---- Réseau : lien WiFi, reconnexion broker, diagnostic ----
        net.service(&mut wifi);
        if mqtt.service() {
            // Messages retenus perdus de vue pendant la coupure : republier.
            mqtt.publish(&topics.firmware(), &firmware_info, true);
            for (t, p) in &ha_config {
                mqtt.publish(t, p, true);
            }
            last_published = None;
            last_net_ms = now.wrapping_sub(NET_DIAG_MS);
        }
        for payload in mqtt.drain_diag() {
            let result = parse_diag(&payload)
                .map_err(|e| anyhow::anyhow!("{e:?}"))
                .and_then(|req| {
                    let mut done = Vec::new();
                    if let Some(sw) = req.uart_swap {
                        uart.set_swapped(sw)?;
                        client.start(now); // handshake complet sur le nouveau câblage
                        done.push(format!("uart_swap={sw}"));
                    }
                    if let Some([tx, rx]) = req.uart_pins {
                        uart.set_pins(tx, rx)?;
                        client.start(now);
                        done.push(format!("uart_pins=tx{tx}/rx{rx}"));
                    }
                    if let Some(fb) = req.handshake_fb {
                        client.handshake_fb = fb;
                        client.start(now);
                        done.push(format!("handshake_fb={fb}"));
                    }
                    if let Some(inv) = req.rx_invert {
                        uart.set_rx_invert(inv)?;
                        client.start(now);
                        done.push(format!("rx_invert={inv}"));
                    }
                    let net_done = net.apply_diag(&mut wifi, &req)?;
                    if !net_done.is_empty() {
                        done.push(net_done);
                    }
                    Ok(done.join(", "))
                });
            let msg = match result {
                Ok(done) => format!("ok {done}"),
                Err(e) => format!("error {e:#}"),
            };
            log::info!("Diag ({payload}) : {msg}");
            mqtt.publish(&diag_result_topic, &msg, false);
            last_net_ms = now.wrapping_sub(NET_DIAG_MS);
        }
        if now.wrapping_sub(last_net_ms) >= NET_DIAG_MS {
            mqtt.publish(&net_topic, &net.net_json(&wifi, mqtt.reconnects), true);
            mqtt.publish(&uart_topic, &uart.stats_json(&client), true);
            last_net_ms = now;
        }
        if !stable && start.elapsed().as_secs() >= ota::STABLE_AFTER_S {
            ota::mark_stable();
            stable = true;
        }

        // ---- Horloge de l'unité : à chaque (re)connexion série + toutes les 6 h ----
        // Unité réellement présente (trame valide récente), pas seulement
        // handshake émis — sinon l'horloge serait « réglée » sans unité.
        let online = client.is_online() && client.unit_responding(now);
        let clock_due = match last_clock_ms {
            None => true,
            Some(t) => now.wrapping_sub(t) >= CLOCK_RESYNC_MS,
        };
        if online && (!was_online || clock_due) {
            if let Some(t) = local_time() {
                log::info!(
                    "Horloge unité : {:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                    t.year, t.month, t.day, t.hour, t.minute, t.second
                );
                client.set_clock(&t);
                last_clock_ms = Some(now);
                was_online = true;
            }
        }
        if !online {
            was_online = false;
        }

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
