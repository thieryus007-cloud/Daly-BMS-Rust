//! Firmware Rust natif pour clim Toshiba (protocole SUZUMI, connecteur CN22).
//!
//! Ce crate est **détaché** du workspace Pi5. À ce stade, il ne contient que la
//! **couche protocole pure** ([`protocol`]) — sans I/O, sans ESP-IDF — entièrement
//! testable sur host. La partie firmware ESP32 (UART/WiFi/MQTT) sera ajoutée quand
//! le matériel arrivera.
//!
//! Référence de spécification : `docs/toshiba-suzumi-rs-plan.md` §6/§8, vérifiée
//! contre `pedobry/esphome_toshiba_suzumi` et recoupée avec `o0Zz/climate-uart`.

pub mod config;
pub mod framing;
pub mod ha_discovery;
pub mod machine;
pub mod mqtt_payload;
pub mod protocol;
pub mod roam;
pub mod state;

// Couche I/O ESP-IDF — compilée UNIQUEMENT avec `--features esp32` (cible
// xtensa-esp32-espidf). Absente du build/tests host par défaut : zéro risque
// pour les couches pures ci-dessus. Voir docs/toshiba-suzumi-rs-plan.md §16.
#[cfg(feature = "esp32")]
pub mod mqtt;
#[cfg(feature = "esp32")]
pub mod netdiag;
#[cfg(feature = "esp32")]
pub mod ota;
#[cfg(feature = "esp32")]
pub mod uart;
#[cfg(feature = "esp32")]
pub mod wifi;
