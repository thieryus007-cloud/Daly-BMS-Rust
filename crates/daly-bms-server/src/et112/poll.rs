//! Boucle de polling Modbus RTU pour le compteur Carlo Gavazzi ET112.
//!
//! ## Registres lus (FC=04, INT32 little-endian word order)
//!
//! Source : notice Carlo Gavazzi `docs/EM111_EM112_ET112_CP.pdf`, et dbus-cgwacs Victron (Em112Commands).
//! Format : INT32 signé, premier registre = LSW, second registre = MSW.
//!
//! | Adresse hex | Description           | Unité | Facteur |
//! |-------------|----------------------|-------|---------|
//! | 0x0000      | Tension L1           | V     | ×0.1    |
//! | 0x0002      | Courant L1           | A     | ×0.001  |
//! | 0x0004      | Puissance active     | W     | ×0.1    |
//! | 0x0006      | Puissance apparente  | VA    | ×0.1    |
//! | 0x0008      | Puissance réactive   | VAr   | ×0.1    |
//! | 0x000A      | Puissance moyenne (« W dmd »), non lue | W | ×0.1 |
//! | 0x000C      | Son maximum (« W dmd peak »), non lu   | W | ×0.1 |
//! | 0x000E      | Facteur de puissance | —     | ×0.001 (INT16 simple, signé) |
//! | 0x000F      | Fréquence            | Hz    | ×0.1 (INT16 simple) |
//! | 0x0010      | Énergie import       | kWh   | ×0.1    |
//! | 0x0020      | Énergie export       | kWh   | ×0.1    |
//!
//! ## Refactoring bus unifié
//!
//! Cette version utilise `rs485_bus::SharedBus` + `rs485_bus::modbus_rtu`
//! au lieu de `tokio-modbus`. Le port série est partagé avec les BMS Daly
//! et le capteur PRALRAN sur un seul `/dev/ttyUSB0`.

use super::types::Et112Snapshot;
use crate::config::Et112DeviceConfig;
use chrono::Local;
use rs485_bus::{modbus_rtu, SharedBus};
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, info, warn};

/// Décode deux registres Modbus ET112 en INT32 signé (little-endian word order).
///
/// Le ET112 envoie le registre de poids faible (LSW) en premier, poids fort (MSW) en second.
/// Source : dbus-cgwacs Victron : `(int32_t)(registers[0] | registers[1] << 16)`
fn regs_to_i32(lo: u16, hi: u16) -> i32 {
    (lo as i32) | ((hi as i32) << 16)
}

/// Bloc 0x0000–0x000F décodé.
#[derive(Debug, PartialEq)]
struct Instantane {
    voltage_v: f32,
    current_a: f32,
    power_w: f32,
    apparent_power_va: f32,
    reactive_power_var: f32,
    power_factor: f32,
    frequency_hz: f32,
}

/// Valeurs 32 bits en deux registres, poids faible d'abord ; facteur de puissance et fréquence
/// sur un seul registre.
fn decoder_instantane(r: &[u16; 16]) -> Instantane {
    let v = |i: usize, facteur: f32| regs_to_i32(r[i], r[i + 1]) as f32 * facteur;
    Instantane {
        voltage_v: v(0, 0.1),
        current_a: v(2, 0.001),
        power_w: v(4, 0.1),
        apparent_power_va: v(6, 0.1),
        reactive_power_var: v(8, 0.1),
        power_factor: r[14] as i16 as f32 * 0.001,
        frequency_hz: r[15] as i16 as f32 * 0.1,
    }
}

/// Lance la boucle de polling ET112 sur le bus RS485 unifié.
///
/// # Paramètres
/// - `bus`           : bus RS485 partagé (même instance que le bus Daly BMS)
/// - `devices`       : liste des ET112 configurés (adresse + nom + ...)
/// - `poll_interval` : intervalle entre deux cycles complets
/// - `on_snapshot`   : callback appelé pour chaque snapshot valide
pub async fn run_et112_poll_loop<F, E>(
    bus: Arc<SharedBus>,
    devices: Vec<Et112DeviceConfig>,
    poll_interval: Duration,
    mut on_snapshot: F,
    mut on_result: E,
)
where
    F: FnMut(Et112Snapshot) + Send + 'static,
    E: FnMut(u8, &str, Result<(), String>) + Send + 'static,
{
    if devices.is_empty() {
        info!("ET112 : aucun appareil configuré, polling désactivé");
        return;
    }

    info!(
        count = devices.len(),
        "ET112 polling démarré (bus RS485 unifié)"
    );

    loop {
        for dev in &devices {
            let address = dev.parsed_address();
            match poll_device(&bus, address, dev).await {
                Ok(snap) => {
                    debug!(
                        addr  = format!("{:#04x}", address),
                        name  = %dev.name,
                        power_w = snap.power_w,
                        "ET112 snapshot OK"
                    );
                    on_result(address, &dev.name, Ok(()));
                    on_snapshot(snap);
                }
                Err(e) => {
                    let msg = format!("{:#}", e);
                    warn!(
                        addr = format!("{:#04x}", address),
                        name = %dev.name,
                        "ET112 erreur lecture : {}",
                        msg
                    );
                    on_result(address, &dev.name, Err(msg));
                }
            }
        }

        tokio::time::sleep(poll_interval).await;
    }
}

/// Interroge un ET112 et retourne un snapshot complet.
async fn poll_device(
    bus: &SharedBus,
    address: u8,
    dev: &Et112DeviceConfig,
) -> anyhow::Result<Et112Snapshot> {
    // ── Bloc 1 : 0x0000–0x000F → 16 registres ────────────────────────────────
    // Tension, courant, puissances (active/apparente/réactive, puis moyenne et maximum non lus),
    // facteur de puissance et fréquence (INT16 aux registres 0x000E et 0x000F)
    let req1 = modbus_rtu::build_fc04(address, 0x0000, 16);
    let resp1 = bus
        .transact(&req1, modbus_rtu::response_len(16))
        .await
        .map_err(|e| anyhow::anyhow!("ET112 {:#04x} bloc1: {}", address, e))?;
    let regs1 = modbus_rtu::parse_read_response(address, 0x04, &resp1)
        .map_err(|e| anyhow::anyhow!("ET112 {:#04x} parse bloc1: {}", address, e))?;

    let Some(regs1) = regs1.first_chunk::<16>() else {
        anyhow::bail!(
            "ET112 {:#04x} bloc1 trop court ({} registres)",
            address,
            regs1.len()
        );
    };

    // ── Bloc 2 : 0x0010–0x0011 → 2 registres (énergie import, INT32) ─────────
    let req2 = modbus_rtu::build_fc04(address, 0x0010, 2);
    let resp2 = bus
        .transact(&req2, modbus_rtu::response_len(2))
        .await
        .map_err(|e| anyhow::anyhow!("ET112 {:#04x} bloc2: {}", address, e))?;
    let regs2 = modbus_rtu::parse_read_response(address, 0x04, &resp2)
        .map_err(|e| anyhow::anyhow!("ET112 {:#04x} parse bloc2: {}", address, e))?;

    if regs2.len() < 2 {
        anyhow::bail!(
            "ET112 {:#04x} bloc2 trop court ({} registres)",
            address,
            regs2.len()
        );
    }

    // ── Bloc 3 : 0x0020–0x0021 → 2 registres (énergie export, INT32) ─────────
    let req3 = modbus_rtu::build_fc04(address, 0x0020, 2);
    let resp3 = bus
        .transact(&req3, modbus_rtu::response_len(2))
        .await
        .map_err(|e| anyhow::anyhow!("ET112 {:#04x} bloc3: {}", address, e))?;
    let regs3 = modbus_rtu::parse_read_response(address, 0x04, &resp3)
        .map_err(|e| anyhow::anyhow!("ET112 {:#04x} parse bloc3: {}", address, e))?;

    if regs3.len() < 2 {
        anyhow::bail!(
            "ET112 {:#04x} bloc3 trop court ({} registres)",
            address,
            regs3.len()
        );
    }

    let i = decoder_instantane(regs1);

    // Énergie : INT32 × 0.1 = kWh ; ×100 pour convertir en Wh
    let energy_import_wh   = regs_to_i32(regs2[0], regs2[1]) as f32 * 100.0;
    let energy_export_wh   = regs_to_i32(regs3[0], regs3[1]) as f32 * 100.0;

    Ok(Et112Snapshot {
        address,
        name: dev.name.clone(),
        timestamp: Local::now(),
        voltage_v: i.voltage_v,
        current_a: i.current_a,
        power_w: i.power_w,
        apparent_power_va: i.apparent_power_va,
        reactive_power_var: i.reactive_power_var,
        power_factor: i.power_factor,
        frequency_hz: i.frequency_hz,
        energy_import_wh,
        energy_export_wh,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instantane_selon_la_notice() {
        // 230,7 V ; 3,209 A ; −615,4 W ; 618,0 VA ; −56,9 VAr ; moyenne 604,4 W ; maximum 2 310,0 W ; −0,996 ; 50,0 Hz
        let bas = |x: i32| x as u32 as u16;
        let haut = |x: i32| (x as u32 >> 16) as u16;
        let r = [
            bas(2307), haut(2307), bas(3209), haut(3209), bas(-6154), haut(-6154), bas(6180), haut(6180),
            bas(-569), haut(-569), bas(6044), haut(6044), bas(23100), haut(23100), -996i16 as u16, 500,
        ];
        let i = decoder_instantane(&r);
        let proche = |a: f32, b: f32| (a - b).abs() < 0.001 * b.abs().max(1.0);
        for (lu, attendu) in [
            (i.voltage_v, 230.7), (i.current_a, 3.209), (i.power_w, -615.4), (i.apparent_power_va, 618.0),
            (i.reactive_power_var, -56.9), (i.power_factor, -0.996), (i.frequency_hz, 50.0),
        ] {
            assert!(proche(lu, attendu), "{lu} au lieu de {attendu}");
        }
        assert!(proche(i.power_factor, i.power_w / i.apparent_power_va), "facteur = W ÷ VA");
    }
}
