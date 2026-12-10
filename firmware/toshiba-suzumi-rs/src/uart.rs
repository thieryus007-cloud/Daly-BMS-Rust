//! Couche UART ESP-IDF — relaie les octets entre la carte et [`crate::machine::Client`].
//!
//! Aucune logique protocolaire ici : lire → [`Client::on_rx_byte`], écrire ←
//! [`Client::poll_tx`]. Brochage **figé** à GPIO25 (TX) / GPIO26 (RX) (32/33 endommagés sur Shorai-31, 10/12) — défauts
//! de [`crate::config::NodeConfig`] (plan §3.2), communs aux 3 unités du projet.
//! UART**1** utilisé (libère UART0 pour la console/logs ESP-IDF).
//!
//! [`Client::on_rx_byte`]: crate::machine::Client::on_rx_byte
//! [`Client::poll_tx`]: crate::machine::Client::poll_tx

use esp_idf_hal::delay::NON_BLOCK;
use esp_idf_hal::gpio::{AnyIOPin, Gpio25, Gpio26};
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
    /// Broches actuellement routées vers UART1 (diagnostic, changeables à chaud).
    tx_gpio: i32,
    rx_gpio: i32,
    /// Réception en logique inversée (diagnostic, non persistant).
    rx_invert: bool,
    /// Diagnostic : dernière trame d'écriture émise (commande vers l'unité)…
    last_write: Vec<u8>,
    /// … et octets bruts reçus dans les 2 s qui la suivent (indépendant du
    /// découpage en trames) : montre si l'unité accepte, refuse ou ignore.
    write_raw: Vec<u8>,
    write_capture_until: Option<u32>,
}

/// Broches autorisées pour un routage à chaud : GPIO libres de l'ESP32-WROOM-32U
/// (ni flash, ni strapping critique, ni entrée seule pour TX).
pub const ALLOWED_PINS: [i32; 14] = [4, 13, 14, 16, 17, 18, 19, 21, 23, 25, 26, 27, 32, 33];

const TX_GPIO: i32 = 25;
const RX_GPIO: i32 = 26;

impl ToshibaUart {
    pub fn new(uart1: UART1<'static>, tx: Gpio25<'static>, rx: Gpio26<'static>) -> anyhow::Result<Self> {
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
            tx_gpio: TX_GPIO,
            rx_gpio: RX_GPIO,
            rx_invert: false,
            last_write: Vec::new(),
            write_raw: Vec::new(),
            write_capture_until: None,
        })
    }

    /// Inverse (ou rétablit) TX et RX par le multiplexeur GPIO, sans recâblage.
    pub fn set_swapped(&mut self, swapped: bool) -> anyhow::Result<()> {
        let (tx, rx) = if swapped { (RX_GPIO, TX_GPIO) } else { (TX_GPIO, RX_GPIO) };
        self.set_pins(tx, rx)
    }

    /// Route UART1 sur `tx`/`rx` (non persistant). Les anciennes broches sont
    /// réinitialisées : `uart_set_pin` ne détache pas l'ancienne broche TX.
    pub fn set_pins(&mut self, tx: i32, rx: i32) -> anyhow::Result<()> {
        use esp_idf_svc::sys;
        let ok = |p: i32| p == TX_GPIO || ALLOWED_PINS.contains(&p);
        if tx == rx || !ok(tx) || !ok(rx) {
            anyhow::bail!("broches refusées : tx={tx} rx={rx}");
        }
        // SAFETY : port UART1 possédé par ce pilote ; broches validées ci-dessus.
        unsafe {
            for p in [self.tx_gpio, self.rx_gpio, tx, rx] {
                sys::esp!(sys::gpio_reset_pin(p))?;
            }
            sys::esp!(sys::uart_set_pin(sys::uart_port_t_UART_NUM_1, tx, rx, -1, -1))?;
            sys::esp!(sys::uart_flush_input(sys::uart_port_t_UART_NUM_1))?;
        }
        self.tx_gpio = tx;
        self.rx_gpio = rx;
        log::warn!("UART : TX=GPIO{tx}, RX=GPIO{rx}");
        Ok(())
    }

    /// Inverse (ou rétablit) la polarité de la réception UART.
    pub fn set_rx_invert(&mut self, invert: bool) -> anyhow::Result<()> {
        use esp_idf_svc::sys;
        let mask = if invert { sys::uart_signal_inv_t_UART_SIGNAL_RXD_INV } else { 0 };
        // SAFETY : port UART1 possédé par ce pilote.
        unsafe {
            sys::esp!(sys::uart_set_line_inverse(sys::uart_port_t_UART_NUM_1, mask as _))?;
            sys::esp!(sys::uart_flush_input(sys::uart_port_t_UART_NUM_1))?;
        }
        self.rx_invert = invert;
        Ok(())
    }

    /// Diagnostic série en JSON (publié sur `<base>/uart`).
    pub fn stats_json(&self, client: &Client) -> String {
        let hex: Vec<String> = self.last_rx.iter().map(|b| format!("{b:02x}")).collect();
        // SAFETY : lecture seule du niveau d'entrée de la broche RX.
        let rx_level = unsafe { esp_idf_svc::sys::gpio_get_level(self.rx_gpio) };
        // Échantillonnage 100 ms (2000 × 50 µs) : la ligne bouge-t-elle ?
        let (mut high, mut edges, mut prev) = (0u32, 0u32, rx_level);
        for _ in 0..2000 {
            // SAFETY : lecture seule + attente active ROM.
            let l = unsafe {
                esp_idf_svc::sys::esp_rom_delay_us(50);
                esp_idf_svc::sys::gpio_get_level(self.rx_gpio)
            };
            high += l as u32;
            if l != prev {
                edges += 1;
                prev = l;
            }
        }
        // Plafonné à 96 octets : taille du message MQTT.
        let to_hex = |b: &[u8]| b.iter().take(96).map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ");
        let (rejected, dropped, bad) = client.rx_rejects();
        serde_json::json!({
            "last_bad": to_hex(bad),
            "last_write": to_hex(&self.last_write),
            "write_raw": to_hex(&self.write_raw),
            "last_rejected": to_hex(rejected),
            "rx_dropped": dropped,
            "last_unknown_long": to_hex(&client.last_unknown),
            "energy_frames": client.energy_frames,
            "last_d8": to_hex(&client.last_d8),
            "replies": client.replies.iter().map(|(e, l)| format!("{e:02x}:{l}")).collect::<Vec<_>>().join(" "),
            "tx_gpio": self.tx_gpio,
            "rx_gpio": self.rx_gpio,
            "rx_level": rx_level,
            "rx_high_pct": high / 20,
            "rx_edges": edges,
            "rx_invert": self.rx_invert,
            "handshake_fb": client.handshake_fb,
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
                    if let Some(until) = self.write_capture_until {
                        if (until.wrapping_sub(now_ms) as i32) > 0 && self.write_raw.len() < 96 {
                            self.write_raw.push(byte[0]);
                        }
                    }
                    client.on_rx_byte(byte[0], now_ms);
                }
                _ => break, // 0 octet dispo, ou erreur transitoire → on repasse plus tard
            }
        }
    }

    /// Émet la prochaine trame prête, si le pacing interne du client l'autorise.
    pub fn poll_tx(&mut self, client: &mut Client, now_ms: u32) {
        if let Some(frame) = client.poll_tx(now_ms) {
            // Écriture (≠ lecture de 14 o, hors handshake) : capture de la réaction.
            if frame.len() >= 15 && frame[3] == 0x10 {
                self.last_write = frame.to_vec();
                self.write_raw.clear();
                self.write_capture_until = Some(now_ms.wrapping_add(2000));
            }
            match self.driver.write(&frame) {
                Ok(_) => self.tx_frames = self.tx_frames.wrapping_add(1),
                Err(e) => log::warn!("UART write échoué : {e:?}"),
            }
        }
    }
}
