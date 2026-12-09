//! Couche UART ESP-IDF — relaie les octets entre la carte et [`crate::machine::Client`].
//!
//! Aucune logique protocolaire ici : lire → [`Client::on_rx_byte`], écrire ←
//! [`Client::poll_tx`]. Brochage **figé** à GPIO33 (TX) / GPIO32 (RX) — défauts
//! de [`crate::config::NodeConfig`] (plan §3.2), communs aux 3 unités du projet.
//! UART**1** utilisé (libère UART0 pour la console/logs ESP-IDF).
//!
//! [`Client::on_rx_byte`]: crate::machine::Client::on_rx_byte
//! [`Client::poll_tx`]: crate::machine::Client::poll_tx

use esp_idf_hal::delay::NON_BLOCK;
use esp_idf_hal::gpio::{AnyIOPin, Gpio32, Gpio33};
use esp_idf_hal::uart::{config::Config as UartHalConfig, UartDriver, UART1};
use esp_idf_hal::units::*;

use crate::machine::Client;

/// Pont UART ↔ [`Client`]. Paramètres fixés par le protocole SUZUMI (plan §6.1) :
/// 9600 bauds, 8 bits, parité **PAIRE**, 1 stop (jamais `None` — piège n°1 du plan).
pub struct ToshibaUart {
    driver: UartDriver<'static>,
}

impl ToshibaUart {
    pub fn new(uart1: UART1<'static>, tx: Gpio33<'static>, rx: Gpio32<'static>) -> anyhow::Result<Self> {
        let config = UartHalConfig::new()
            .baudrate(Hertz(9_600))
            .parity_even()
            .stop_bits(esp_idf_hal::uart::config::StopBits::STOP1)
            .data_bits(esp_idf_hal::uart::config::DataBits::DataBits8);
        let driver = UartDriver::new(
            uart1,
            tx,
            rx,
            Option::<AnyIOPin>::None, // CTS non utilisé
            Option::<AnyIOPin>::None, // RTS non utilisé
            &config,
        )?;
        Ok(Self { driver })
    }

    /// Lit tous les octets actuellement disponibles (non bloquant) et les
    /// relaie un par un au client. À appeler en boucle serrée dans `main`.
    pub fn poll_rx(&mut self, client: &mut Client, now_ms: u32) {
        let mut byte = [0u8; 1];
        loop {
            match self.driver.read(&mut byte, NON_BLOCK) {
                Ok(1) => {
                    client.on_rx_byte(byte[0], now_ms);
                }
                _ => break, // 0 octet dispo, ou erreur transitoire → on repasse plus tard
            }
        }
    }

    /// Émet la prochaine trame prête, si le pacing interne du client l'autorise.
    pub fn poll_tx(&mut self, client: &mut Client, now_ms: u32) {
        if let Some(frame) = client.poll_tx(now_ms) {
            if let Err(e) = self.driver.write(&frame) {
                log::warn!("UART write échoué : {e:?}");
            }
        }
    }
}
