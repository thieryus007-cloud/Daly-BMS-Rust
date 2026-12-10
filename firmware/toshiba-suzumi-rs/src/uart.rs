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
    /// Octets reçus depuis le démarrage (diagnostic câblage).
    pub rx_bytes: u32,
    /// Trames émises depuis le démarrage.
    pub tx_frames: u32,
    /// Derniers octets reçus (bruts), pour diagnostic.
    last_rx: std::collections::VecDeque<u8>,
    /// TX/RX inversés par logiciel (TX=GPIO32, RX=GPIO33).
    pub swapped: bool,
}

const TX_GPIO: i32 = 33;
const RX_GPIO: i32 = 32;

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
        Ok(Self {
            driver,
            rx_bytes: 0,
            tx_frames: 0,
            last_rx: std::collections::VecDeque::with_capacity(32),
            swapped: false,
        })
    }

    /// Inverse (ou rétablit) TX et RX par le multiplexeur GPIO, sans recâblage.
    /// Les deux broches sont d'abord réinitialisées : `uart_set_pin` ne
    /// détache pas l'ancienne broche TX de la sortie UART.
    pub fn set_swapped(&mut self, swapped: bool) -> anyhow::Result<()> {
        use esp_idf_svc::sys;
        let (tx, rx) = if swapped { (RX_GPIO, TX_GPIO) } else { (TX_GPIO, RX_GPIO) };
        // SAFETY : broches et port UART1 possédés par ce pilote.
        unsafe {
            sys::esp!(sys::gpio_reset_pin(TX_GPIO))?;
            sys::esp!(sys::gpio_reset_pin(RX_GPIO))?;
            sys::esp!(sys::uart_set_pin(sys::uart_port_t_UART_NUM_1, tx, rx, -1, -1))?;
            sys::esp!(sys::uart_flush_input(sys::uart_port_t_UART_NUM_1))?;
        }
        self.swapped = swapped;
        log::warn!("UART : TX=GPIO{tx}, RX=GPIO{rx}");
        Ok(())
    }

    /// Diagnostic série en JSON (publié sur `<base>/uart`).
    pub fn stats_json(&self, client: &Client) -> String {
        let hex: Vec<String> = self.last_rx.iter().map(|b| format!("{b:02x}")).collect();
        let (tx, rx) = if self.swapped { (RX_GPIO, TX_GPIO) } else { (TX_GPIO, RX_GPIO) };
        serde_json::json!({
            "tx_gpio": tx,
            "rx_gpio": rx,
            "swapped": self.swapped,
            "rx_bytes": self.rx_bytes,
            "tx_frames": self.tx_frames,
            "frames_ok": client.frames_ok,
            "frames_bad": client.frames_bad,
            "phase": format!("{:?}", client.phase()),
            "last_rx": hex.join(" "),
        })
        .to_string()
    }

    /// Lit tous les octets actuellement disponibles (non bloquant) et les
    /// relaie un par un au client. À appeler en boucle serrée dans `main`.
    pub fn poll_rx(&mut self, client: &mut Client, now_ms: u32) {
        let mut byte = [0u8; 1];
        loop {
            match self.driver.read(&mut byte, NON_BLOCK) {
                Ok(1) => {
                    self.rx_bytes = self.rx_bytes.wrapping_add(1);
                    if self.last_rx.len() == 32 {
                        self.last_rx.pop_front();
                    }
                    self.last_rx.push_back(byte[0]);
                    client.on_rx_byte(byte[0], now_ms);
                }
                _ => break, // 0 octet dispo, ou erreur transitoire → on repasse plus tard
            }
        }
    }

    /// Émet la prochaine trame prête, si le pacing interne du client l'autorise.
    pub fn poll_tx(&mut self, client: &mut Client, now_ms: u32) {
        if let Some(frame) = client.poll_tx(now_ms) {
            match self.driver.write(&frame) {
                Ok(_) => self.tx_frames = self.tx_frames.wrapping_add(1),
                Err(e) => log::warn!("UART write échoué : {e:?}"),
            }
        }
    }
}
