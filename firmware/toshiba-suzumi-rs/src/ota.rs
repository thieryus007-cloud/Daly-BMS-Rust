//! Mise à jour OTA (par le réseau) — **solution pérenne** pour ne plus jamais
//! dépendre du bouton BOOT physique après le premier flash USB.
//!
//! Déclenchée par un message MQTT sur `Topics::ota()` (payload = URL texte
//! brut du `.bin`, image app-only produite par `espflash save-image`).
//! Télécharge le binaire par HTTP, l'écrit dans le slot OTA inactif
//! (`ota_0`/`ota_1`), puis redémarre dessus. En cas d'échec (URL refusée,
//! réseau, HTTP, taille, flash), retourne une erreur **sans redémarrer** : le
//! firmware actuel continue de tourner. Chaque étape est publiée via
//! `report` (topic `Topics::ota_status()`), pour suivre une OTA sans câble
//! série.

use std::time::{Duration, Instant};

use embedded_svc::http::client::Client;
use embedded_svc::http::Headers;
use esp_idf_svc::http::client::{Configuration as HttpConfig, EspHttpConnection};
use esp_idf_svc::ota::EspOta;

use crate::config::ota_url_allowed;

/// Taille des slots `ota_0`/`ota_1` (cf. `partitions.csv`).
const SLOT_SIZE: u64 = 0x18_0000;

/// Délai max sans aucun octet reçu avant abandon (par lecture HTTP).
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Télécharge le firmware à `url` et l'active au prochain boot.
///
/// Ne retourne **jamais** `Ok` : en cas de succès, redémarre directement.
/// `ota_host` : seul hôte HTTP accepté (celui du broker, le Pi5).
pub fn update_from_url(
    url: &str,
    ota_host: &str,
    report: &mut dyn FnMut(&str),
) -> anyhow::Result<()> {
    if !ota_url_allowed(url, ota_host) {
        anyhow::bail!("URL refusée (seul http://{ota_host}[:port]/… est accepté)");
    }
    log::info!("OTA : téléchargement depuis {url}");
    report(&format!("start {url}"));

    let connection = EspHttpConnection::new(&HttpConfig {
        timeout: Some(READ_TIMEOUT),
        ..Default::default()
    })?;
    let mut client = Client::wrap(connection);
    let request = client.get(url)?;
    let mut response = request.submit()?;

    let status = response.status();
    if status != 200 {
        anyhow::bail!("HTTP {status}");
    }
    let total = response
        .content_len()
        .ok_or_else(|| anyhow::anyhow!("réponse sans Content-Length"))?;
    if total == 0 || total > SLOT_SIZE {
        anyhow::bail!("taille {total} o hors limites (slot {SLOT_SIZE} o)");
    }

    // Effacement limité à la taille de l'image (et non au slot entier).
    let mut ota = EspOta::new()?;
    let mut update = ota.initiate_update_with_known_size(total as usize)?;

    let started = Instant::now();
    let mut buf = [0u8; 2048];
    let mut received: u64 = 0;
    let mut next_report: u64 = total / 10;
    loop {
        // `{:?}` garde le code numérique : un `-ESP_ERR_HTTP_EAGAIN` (délai
        // dépassé) n'a pas de nom dans la table ESP-IDF et s'afficherait
        // sinon comme un simple « ERROR ».
        let n = response
            .read(&mut buf)
            .map_err(|e| anyhow::anyhow!("lecture HTTP après {received}/{total} o : {e:?}"))?;
        if n == 0 {
            break;
        }
        update
            .write(&buf[..n])
            .map_err(|e| anyhow::anyhow!("écriture flash à {received} o : {e:?}"))?;
        received += n as u64;
        if received >= next_report {
            report(&format!(
                "progress {}% ({received}/{total} o, {} s)",
                received * 100 / total,
                started.elapsed().as_secs()
            ));
            next_report += total / 10;
        }
    }
    if received != total {
        anyhow::bail!("reçu {received} o sur {total} annoncés");
    }
    log::info!("OTA : {received} octets reçus, finalisation");

    // `complete()` vérifie l'image (en-tête, checksum) avant de l'activer.
    update.complete()?;
    report(&format!(
        "done {received} o en {} s, redémarrage",
        started.elapsed().as_secs()
    ));
    log::info!("OTA : terminé, redémarrage sur le nouveau firmware");
    // Laisse le temps au client MQTT d'émettre le dernier statut.
    std::thread::sleep(Duration::from_secs(2));
    esp_idf_hal::reset::restart();
}

/// Fait démarrer le prochain boot sur l'autre slot OTA (le firmware
/// précédent), après avoir vérifié qu'il contient une application valide
/// (`esp_ota_set_boot_partition` revérifie aussi l'image).
pub fn revert_to_previous_slot() -> anyhow::Result<String> {
    use esp_idf_svc::sys;
    // SAFETY : pointeurs de partitions renvoyés par ESP-IDF (valides pour toute
    // la durée de l'application), descripteur initialisé à zéro.
    unsafe {
        let running = sys::esp_ota_get_running_partition();
        let other = sys::esp_ota_get_next_update_partition(core::ptr::null());
        if other.is_null() || other == running {
            anyhow::bail!("pas d'autre slot OTA");
        }
        let mut desc: sys::esp_app_desc_t = core::mem::zeroed();
        sys::esp!(sys::esp_ota_get_partition_description(other, &mut desc))
            .map_err(|e| anyhow::anyhow!("autre slot sans application valide : {e:?}"))?;
        sys::esp!(sys::esp_ota_set_boot_partition(other))
            .map_err(|e| anyhow::anyhow!("esp_ota_set_boot_partition : {e:?}"))?;
        let label = std::ffi::CStr::from_ptr((*other).label.as_ptr())
            .to_string_lossy()
            .into_owned();
        Ok(label)
    }
}

/// Compteur d'échecs réseau au démarrage, en RAM RTC non initialisée : il
/// survit à un `esp_restart()` (pas à une coupure d'alimentation, d'où le
/// marqueur `MAGIC`).
#[link_section = ".rtc_noinit"]
static mut BOOT_FAILS: [u32; 2] = [0; 2];
const BOOT_FAILS_MAGIC: u32 = 0x5A3C_0D31;
/// Démarrages consécutifs sans WiFi+MQTT avant de rebasculer sur le firmware
/// précédent (≈ 10 × (connexion ~1 min + 30 s) : une simple coupure du WiFi
/// ou du broker ne provoque pas de retour arrière).
const MAX_BOOT_FAILS: u32 = 10;

/// WiFi + MQTT opérationnels : remet le compteur d'échecs à zéro.
pub fn network_ok() {
    // SAFETY : accès mono-thread au démarrage, sans référence conservée.
    unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(BOOT_FAILS), [BOOT_FAILS_MAGIC, 0]) };
}

/// WiFi ou MQTT indisponible au démarrage : ne laisse JAMAIS l'unité inerte.
/// Échec définitif (aucun identifiant WiFi) ou trop d'échecs consécutifs →
/// rebascule sur le firmware précédent ; sinon redémarre et réessaie.
pub fn network_failed(err: &anyhow::Error, definitive: bool) -> ! {
    // SAFETY : idem `network_ok`.
    let fails = unsafe {
        let [magic, n] = core::ptr::read_volatile(core::ptr::addr_of!(BOOT_FAILS));
        let n = if magic == BOOT_FAILS_MAGIC { n.saturating_add(1) } else { 1 };
        core::ptr::write_volatile(core::ptr::addr_of_mut!(BOOT_FAILS), [BOOT_FAILS_MAGIC, n]);
        n
    };
    log::error!("Réseau indisponible au démarrage (échec {fails}/{MAX_BOOT_FAILS}) : {err:#}");
    if definitive || fails >= MAX_BOOT_FAILS {
        match revert_to_previous_slot() {
            Ok(label) => {
                log::error!("Retour au firmware précédent ({label}), redémarrage");
                network_ok();
                std::thread::sleep(Duration::from_secs(1));
                esp_idf_hal::reset::restart();
            }
            Err(e) => log::error!("Retour arrière impossible : {e:#}"),
        }
    }
    std::thread::sleep(Duration::from_secs(30));
    esp_idf_hal::reset::restart();
}

/// Démarrages consécutifs à un plantage (panic, watchdog), en RAM
/// RTC non initialisée — survit au redémarrage, pas à une coupure.
#[link_section = ".rtc_noinit"]
static mut CRASH_BOOTS: [u32; 2] = [0; 2];
const CRASH_BOOTS_MAGIC: u32 = 0x5A3C_C0A5;
/// Plantages consécutifs (sans [`mark_stable`] entre deux) avant de revenir
/// au firmware précédent. Couvre un firmware qui plante avant d'atteindre le
/// réseau, cas que [`network_failed`] ne voit pas.
const MAX_CRASH_BOOTS: u32 = 3;
/// Durée de fonctionnement après laquelle le firmware est jugé stable.
pub const STABLE_AFTER_S: u64 = 300;

#[allow(non_upper_case_globals)] // constantes ESP-IDF générées (bindgen)
fn crash_reset(reason: esp_idf_svc::sys::esp_reset_reason_t) -> bool {
    use esp_idf_svc::sys::*;
    matches!(
        reason,
        esp_reset_reason_t_ESP_RST_PANIC
            | esp_reset_reason_t_ESP_RST_INT_WDT
            | esp_reset_reason_t_ESP_RST_TASK_WDT
            | esp_reset_reason_t_ESP_RST_WDT
            | esp_reset_reason_t_ESP_RST_CPU_LOCKUP
    )
}

/// À appeler en tout début de `main` : compte les démarrages consécutifs à un
/// plantage et rebascule sur le firmware précédent au-delà de
/// [`MAX_CRASH_BOOTS`]. Une mise sous tension remet le compteur à zéro.
pub fn check_crash_loop() {
    // SAFETY : appel sans argument ; accès RTC mono-thread au démarrage.
    let reason = unsafe { esp_idf_svc::sys::esp_reset_reason() };
    let n = unsafe {
        let [magic, n] = core::ptr::read_volatile(core::ptr::addr_of!(CRASH_BOOTS));
        let n = if magic == CRASH_BOOTS_MAGIC { n } else { 0 };
        let n = if crash_reset(reason) {
            n.saturating_add(1)
        } else if reason == esp_idf_svc::sys::esp_reset_reason_t_ESP_RST_POWERON {
            0
        } else {
            n
        };
        core::ptr::write_volatile(core::ptr::addr_of_mut!(CRASH_BOOTS), [CRASH_BOOTS_MAGIC, n]);
        n
    };
    log::info!("Démarrage : cause {}, plantages consécutifs {n}/{MAX_CRASH_BOOTS}", reset_reason_name());
    if n >= MAX_CRASH_BOOTS {
        match revert_to_previous_slot() {
            Ok(label) => {
                log::error!("Plantages répétés : retour au firmware précédent ({label})");
                mark_stable();
                std::thread::sleep(Duration::from_secs(1));
                esp_idf_hal::reset::restart();
            }
            Err(e) => log::error!("Plantages répétés, retour arrière impossible : {e:#}"),
        }
    }
}

/// Firmware stable (fonctionne depuis [`STABLE_AFTER_S`]) : remet à zéro le
/// compteur de plantages.
pub fn mark_stable() {
    // SAFETY : écriture RTC simple, sans référence conservée.
    unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(CRASH_BOOTS), [CRASH_BOOTS_MAGIC, 0]) };
}

/// Cause du dernier redémarrage, en clair (diagnostic publié).
#[allow(non_upper_case_globals)] // constantes ESP-IDF générées (bindgen)
pub fn reset_reason_name() -> &'static str {
    use esp_idf_svc::sys::*;
    // SAFETY : appel sans argument.
    match unsafe { esp_reset_reason() } {
        esp_reset_reason_t_ESP_RST_POWERON => "poweron",
        esp_reset_reason_t_ESP_RST_EXT => "ext",
        esp_reset_reason_t_ESP_RST_SW => "sw",
        esp_reset_reason_t_ESP_RST_PANIC => "panic",
        esp_reset_reason_t_ESP_RST_INT_WDT => "int_wdt",
        esp_reset_reason_t_ESP_RST_TASK_WDT => "task_wdt",
        esp_reset_reason_t_ESP_RST_WDT => "wdt",
        esp_reset_reason_t_ESP_RST_BROWNOUT => "brownout",
        esp_reset_reason_t_ESP_RST_CPU_LOCKUP => "cpu_lockup",
        _ => "autre",
    }
}

/// Slot en cours d'exécution (`ota_0`/`ota_1`), pour l'identité publiée.
pub fn running_slot() -> String {
    EspOta::new()
        .and_then(|ota| ota.get_running_slot())
        .map(|s| s.label.as_str().to_string())
        .unwrap_or_else(|e| format!("inconnu ({e})"))
}
