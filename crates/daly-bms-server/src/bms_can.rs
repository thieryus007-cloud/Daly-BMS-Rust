//! Lecture des BMS Daly via le bus CAN « parallèle » des cartes DL-WNT (écoute seule).
//!
//! Chaque carte parallèle DL-WNT (adresse DIP = numéro de pack) diffuse en continu
//! les mesures de son BMS vers la carte maître (adresse 0x80) sur un bus CAN à
//! 500 kbit/s, en trames étendues 29 bits `0x04 MM 80 PP` (MM = type de message,
//! PP = numéro de pack). Le Pi5 écoute sans jamais émettre : l'interface est
//! configurée en `listen-only` par l'unité systemd `can0-listen.service`. Ce module
//! reconstruit un [`BmsSnapshot`] par pack et le publie par le même chemin que la
//! lecture RS485 (`AppState::on_snapshot`) : le pack N est le `[[bms]]` d'adresse N,
//! donc les topics MQTT `bms/N/venus` et les instances Victron restent identiques.
//!
//! Décodage établi par capture (cohérent avec les lectures RS485 et l'écran Daly) :
//!
//! | MM   | Contenu                                                                    |
//! |------|----------------------------------------------------------------------------|
//! | 0x00 | tensions cellules : octet 0 = n° de trame (1..), puis 3 × u16 BE en mV     |
//! | 0x01 | températures : octet 0 = n° de trame (1..), puis 7 × (°C + 40)             |
//! | 0x02 | tension u16 BE ×0,1 V, courant u16 BE (−30000) ×0,1 A, SOC u16 BE ×0,1 %   |
//! | 0x04 | cellule max (u16 mV, n°), cellule min (u16 mV, n°)                         |
//! | 0x05 | température max (+40, n°), température min (+40, n°)                      |
//! | 0x06 | octet 0 = MOS charge, octet 1 = MOS décharge (1 = fermé)                   |
//! | 0x08 | nb cellules, nb sondes, capacité restante u32 BE mAh, cycles u16 BE        |
//!
//! Non décodés à ce jour : alarmes et équilibrage — publiés à 0.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use daly_bms_core::bus::BmsConfig;
use daly_bms_core::poll::{compute_time_to_go, compute_time_to_soc};
use daly_bms_core::types::{
    Alarms, BmsSnapshot, DcData, HistoryData, InfoData, IoData, SystemData,
};
use tracing::{info, warn};

use crate::config::BmsCanConfig;
use crate::state::AppState;

/// Type de trame (octet de poids fort de l'identifiant 29 bits) des données cycliques.
const FRAME_TYPE_DATA: u32 = 0x04;
/// Adresse de la carte maître, destinataire des données cycliques.
const MASTER_ADDR: u32 = 0x80;

const MSG_CELLS: u8 = 0x00;
const MSG_TEMPS: u8 = 0x01;
const MSG_STATUS: u8 = 0x02;
const MSG_CELL_MINMAX: u8 = 0x04;
const MSG_TEMP_MINMAX: u8 = 0x05;
const MSG_MOS: u8 = 0x06;
const MSG_COUNTS: u8 = 0x08;

const CELLS_PER_FRAME: usize = 3;
const TEMPS_PER_FRAME: usize = 7;
const TEMP_OFFSET: i16 = 40;
const CURRENT_OFFSET: f32 = 30_000.0;

// =============================================================================
// Décodage (pur, testable)
// =============================================================================

#[derive(Debug, Clone, Copy)]
struct PackStatus {
    voltage: f32,
    current: f32,
    soc: f32,
}

#[derive(Debug, Clone, Copy)]
struct PackCounts {
    cells: u8,
    sensors: u8,
    remaining_mah: u32,
    cycles: u16,
}

/// Dernières valeurs reçues pour un pack.
#[derive(Debug, Default)]
struct PackState {
    /// n° de trame → 3 tensions (mV).
    cells: BTreeMap<u8, [u16; CELLS_PER_FRAME]>,
    /// n° de trame → 7 températures brutes (°C + 40).
    temps: BTreeMap<u8, [u8; TEMPS_PER_FRAME]>,
    /// Instant de réception de la dernière trame 0x02 (référence de fraîcheur).
    status_at: Option<Instant>,
    status: Option<PackStatus>,
    /// (max mV, n° max, min mV, n° min)
    cell_minmax: Option<(u16, u8, u16, u8)>,
    /// (max °C, n° max, min °C, n° min)
    temp_minmax: Option<(i16, u8, i16, u8)>,
    /// (MOS charge fermé, MOS décharge fermé)
    mos: Option<(bool, bool)>,
    counts: Option<PackCounts>,
}

/// Agrège les trames reçues, par numéro de pack.
#[derive(Debug, Default)]
pub struct CanDecoder {
    packs: BTreeMap<u8, PackState>,
}

fn u16_be(d: &[u8], i: usize) -> u16 {
    u16::from_be_bytes([d[i], d[i + 1]])
}

impl CanDecoder {
    /// Traite une trame. `id` = identifiant 29 bits (sans les drapeaux SocketCAN).
    /// Retourne le numéro de pack si la trame a été reconnue.
    pub fn handle(&mut self, id: u32, data: &[u8], now: Instant) -> Option<u8> {
        if (id >> 24) & 0xFF != FRAME_TYPE_DATA || (id >> 8) & 0xFF != MASTER_ADDR {
            return None;
        }
        let pack = (id & 0xFF) as u8;
        if pack == 0 || pack >= 0x80 || data.len() < 8 {
            return None;
        }
        let msg = ((id >> 16) & 0xFF) as u8;
        let st = self.packs.entry(pack).or_default();
        match msg {
            MSG_CELLS => {
                let frame = data[0];
                if frame > 0 {
                    st.cells.insert(frame, [u16_be(data, 1), u16_be(data, 3), u16_be(data, 5)]);
                }
            }
            MSG_TEMPS => {
                let frame = data[0];
                if frame > 0 {
                    let mut t = [0u8; TEMPS_PER_FRAME];
                    t.copy_from_slice(&data[1..8]);
                    st.temps.insert(frame, t);
                }
            }
            MSG_STATUS => {
                st.status = Some(PackStatus {
                    voltage: f32::from(u16_be(data, 0)) / 10.0,
                    current: (f32::from(u16_be(data, 2)) - CURRENT_OFFSET) / 10.0,
                    soc: f32::from(u16_be(data, 4)) / 10.0,
                });
                st.status_at = Some(now);
            }
            MSG_CELL_MINMAX => {
                st.cell_minmax = Some((u16_be(data, 0), data[2], u16_be(data, 3), data[5]));
            }
            MSG_TEMP_MINMAX => {
                st.temp_minmax = Some((
                    i16::from(data[0]) - TEMP_OFFSET,
                    data[1],
                    i16::from(data[2]) - TEMP_OFFSET,
                    data[3],
                ));
            }
            MSG_MOS => st.mos = Some((data[0] == 1, data[1] == 1)),
            MSG_COUNTS => {
                st.counts = Some(PackCounts {
                    cells: data[0],
                    sensors: data[1],
                    remaining_mah: u32::from_be_bytes([data[2], data[3], data[4], data[5]]),
                    cycles: u16_be(data, 6),
                });
            }
            _ => {}
        }
        Some(pack)
    }

    /// Packs dont la dernière trame 0x02 date de moins de `max_age`.
    fn fresh_packs(&self, now: Instant, max_age: Duration) -> Vec<u8> {
        self.packs
            .iter()
            .filter(|(_, st)| st.status_at.is_some_and(|t| now.duration_since(t) <= max_age))
            .map(|(&p, _)| p)
            .collect()
    }

    /// Construit le snapshot d'un pack (None si la trame 0x02 n'a jamais été reçue).
    pub fn snapshot(&self, dev: &BmsConfig) -> Option<BmsSnapshot> {
        let st = self.packs.get(&dev.address)?;
        let status = st.status?;

        let cell_count = st
            .counts
            .map(|c| c.cells)
            .filter(|&n| n > 0)
            .unwrap_or(dev.cell_count) as usize;
        let sensor_count = st
            .counts
            .map(|c| c.sensors)
            .filter(|&n| n > 0)
            .unwrap_or(dev.temp_sensor_count) as usize;

        // Tensions cellules : publiées seulement si toutes les trames nécessaires sont là.
        let frames_needed = cell_count.div_ceil(CELLS_PER_FRAME);
        let cells_v: Vec<f32> = if (1..=frames_needed).all(|f| st.cells.contains_key(&(f as u8))) {
            (1..=frames_needed)
                .flat_map(|f| st.cells[&(f as u8)])
                .take(cell_count)
                .map(|mv| f32::from(mv) / 1000.0)
                .collect()
        } else {
            Vec::new()
        };

        let temps_c: Vec<f32> = (1..=sensor_count.div_ceil(TEMPS_PER_FRAME))
            .filter_map(|f| st.temps.get(&(f as u8)))
            .flatten()
            .take(sensor_count)
            .map(|&raw| f32::from(i16::from(raw) - TEMP_OFFSET))
            .collect();

        let (max_cell_v, max_cell_id, min_cell_v, min_cell_id) = match st.cell_minmax {
            Some((max, max_id, min, min_id)) => {
                (f32::from(max) / 1000.0, max_id, f32::from(min) / 1000.0, min_id)
            }
            None => extremes(&cells_v),
        };
        let (max_temp, max_temp_id, min_temp, min_temp_id) = match st.temp_minmax {
            Some((max, max_id, min, min_id)) => (f32::from(max), max_id, f32::from(min), min_id),
            None => extremes(&temps_c),
        };

        let (charge_mos, discharge_mos) = st.mos.unwrap_or((true, true));
        let capacity_ah = dev.installed_capacity_ah * status.soc / 100.0;

        Some(BmsSnapshot {
            address: dev.address,
            name: dev.name.clone(),
            timestamp: Utc::now(),
            dc: DcData {
                voltage: status.voltage,
                current: status.current,
                power: status.voltage * status.current,
                temperature: max_temp,
            },
            installed_capacity: dev.installed_capacity_ah,
            consumed_amphours: dev.installed_capacity_ah - capacity_ah,
            capacity: capacity_ah,
            bms_reported_capacity_ah: st.counts.map_or(0.0, |c| c.remaining_mah as f32 / 1000.0),
            soc: status.soc,
            soh: 100.0,
            time_to_go: compute_time_to_go(capacity_ah, status.current),
            balancing: 0,
            system_switch: u8::from(charge_mos || discharge_mos),
            alarms: Alarms::default(),
            info: InfoData {
                max_charge_current: dev.max_charge_current_a,
                max_discharge_current: dev.max_discharge_current_a,
                ..InfoData::default()
            },
            history: HistoryData {
                charge_cycles: st.counts.map_or(0, |c| u32::from(c.cycles)),
                ..HistoryData::default()
            },
            system: SystemData {
                min_voltage_cell_id: format!("C{min_cell_id}"),
                min_cell_voltage: min_cell_v,
                max_voltage_cell_id: format!("C{max_cell_id}"),
                max_cell_voltage: max_cell_v,
                min_temperature_cell_id: format!("C{min_temp_id}"),
                min_cell_temperature: min_temp,
                max_temperature_cell_id: format!("C{max_temp_id}"),
                max_cell_temperature: max_temp,
                mos_temperature: max_temp,
                nr_of_modules_online: 1,
                nr_of_modules_offline: 0,
                nr_of_cells_per_battery: cell_count as u8,
                nr_of_modules_blocking_charge: u8::from(!charge_mos),
                nr_of_modules_blocking_discharge: u8::from(!discharge_mos),
            },
            voltages: cells_v
                .iter()
                .enumerate()
                .map(|(i, &v)| (format!("Cell{}", i + 1), v))
                .collect(),
            balances: BTreeMap::new(),
            io: IoData {
                allow_to_charge: u8::from(charge_mos),
                allow_to_discharge: u8::from(discharge_mos),
                allow_to_balance: 1,
                allow_to_heat: 0,
                external_relay: 0,
            },
            heating: 0,
            time_to_soc: compute_time_to_soc(status.soc, status.current, dev.installed_capacity_ah),
            firmware_sw: String::new(),
            firmware_hw: String::new(),
        })
    }
}

/// (max, n° max, min, n° min) d'une série (numéros 1-based) — repli si la trame
/// min/max dédiée n'a pas encore été reçue.
fn extremes(values: &[f32]) -> (f32, u8, f32, u8) {
    let mut max = (f32::MIN, 0u8);
    let mut min = (f32::MAX, 0u8);
    for (i, &v) in values.iter().enumerate() {
        if v > max.0 {
            max = (v, (i + 1) as u8);
        }
        if v < min.0 {
            min = (v, (i + 1) as u8);
        }
    }
    if values.is_empty() {
        (0.0, 0, 0.0, 0)
    } else {
        (max.0, max.1, min.0, min.1)
    }
}

// =============================================================================
// Boucles d'exécution
// =============================================================================

/// Lance la lecture CAN (réception continue) et la publication périodique des
/// snapshots. Ne se termine jamais (les erreurs d'interface sont réessayées).
pub async fn run(cfg: BmsCanConfig, devices: Vec<BmsConfig>, state: AppState) {
    let decoder = Arc::new(Mutex::new(CanDecoder::default()));
    let reader = tokio::spawn(read_loop(cfg.interface.clone(), decoder.clone()));
    publish_loop(&cfg, &devices, &decoder, &state).await;
    reader.abort();
}

async fn publish_loop(
    cfg: &BmsCanConfig,
    devices: &[BmsConfig],
    decoder: &Mutex<CanDecoder>,
    state: &AppState,
) {
    let max_age = Duration::from_millis(cfg.stale_after_ms);
    let mut ticker = tokio::time::interval(Duration::from_millis(cfg.publish_interval_ms));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let configured: BTreeSet<u8> = devices.iter().map(|d| d.address).collect();
    let mut online: BTreeSet<u8> = BTreeSet::new();
    let mut unknown_logged: BTreeSet<u8> = BTreeSet::new();

    loop {
        ticker.tick().await;
        let (fresh, snaps) = {
            let dec = decoder.lock().unwrap_or_else(|e| e.into_inner());
            let fresh: BTreeSet<u8> = dec.fresh_packs(Instant::now(), max_age).into_iter().collect();
            let snaps: Vec<BmsSnapshot> = devices
                .iter()
                .filter(|d| fresh.contains(&d.address))
                .filter_map(|d| dec.snapshot(d))
                .collect();
            (fresh, snaps)
        };

        for &p in fresh.difference(&configured) {
            if unknown_logged.insert(p) {
                warn!(pack = p, "CAN : pack sans entrée [[bms]] correspondante — ignoré");
            }
        }
        for d in devices {
            let is_fresh = fresh.contains(&d.address);
            if is_fresh && online.insert(d.address) {
                info!(pack = d.address, name = %d.name, "CAN : pack reçu — publication active");
            } else if !is_fresh && online.remove(&d.address) {
                warn!(
                    pack = d.address,
                    name = %d.name,
                    stale_after_ms = cfg.stale_after_ms,
                    "CAN : plus de données de ce pack — publication suspendue"
                );
            }
        }
        state
            .polling_active
            .store(!online.is_empty(), std::sync::atomic::Ordering::Relaxed);

        for snap in snaps {
            state.on_snapshot(snap).await;
        }
    }
}

#[cfg(target_os = "linux")]
async fn read_loop(interface: String, decoder: Arc<Mutex<CanDecoder>>) {
    use tokio::io::unix::AsyncFd;

    let mut last_err = String::new();
    loop {
        let result: std::io::Result<()> = async {
            let sock = AsyncFd::new(linux::CanSocket::open(&interface)?)?;
            info!(interface = %interface, "CAN : socket ouverte (écoute)");
            last_err.clear();
            loop {
                let mut guard = sock.readable().await?;
                match guard.try_io(|s| s.get_ref().read_frame()) {
                    Ok(Ok((id, data))) => {
                        let mut dec = decoder.lock().unwrap_or_else(|e| e.into_inner());
                        dec.handle(id, &data, Instant::now());
                    }
                    Ok(Err(e)) => return Err(e),
                    Err(_would_block) => continue,
                }
            }
        }
        .await;
        if let Err(e) = result {
            let msg = e.to_string();
            if msg != last_err {
                warn!(interface = %interface, error = %msg, "CAN : interface indisponible — nouvel essai toutes les 5 s");
                last_err = msg;
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(not(target_os = "linux"))]
async fn read_loop(interface: String, _decoder: Arc<Mutex<CanDecoder>>) {
    warn!(interface = %interface, "CAN : SocketCAN indisponible sur cette plateforme — lecture désactivée");
    std::future::pending::<()>().await;
}

#[cfg(target_os = "linux")]
mod linux {
    //! Socket SocketCAN brute (CAN_RAW), non bloquante, en lecture seule.
    use std::ffi::CString;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

    const AF_CAN: libc::c_int = 29;
    const CAN_RAW: libc::c_int = 1;
    const CAN_EFF_FLAG: u32 = 0x8000_0000;
    const CAN_RTR_FLAG: u32 = 0x4000_0000;
    const CAN_ERR_FLAG: u32 = 0x2000_0000;
    const CAN_EFF_MASK: u32 = 0x1FFF_FFFF;

    /// `struct can_frame` (linux/can.h) — 16 octets.
    #[repr(C)]
    struct CanFrame {
        can_id: u32,
        len: u8,
        _pad: u8,
        _res0: u8,
        _len8_dlc: u8,
        data: [u8; 8],
    }

    /// `struct sockaddr_can` (linux/can.h) — 24 octets.
    #[repr(C)]
    struct SockaddrCan {
        can_family: libc::sa_family_t,
        can_ifindex: libc::c_int,
        _addr: [u64; 2],
    }

    pub struct CanSocket(OwnedFd);

    impl CanSocket {
        pub fn open(ifname: &str) -> io::Result<Self> {
            let name = CString::new(ifname)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "nom d'interface invalide"))?;
            // SAFETY: appels FFI libc standards ; le descripteur est immédiatement
            // confié à un OwnedFd (fermeture garantie), les structures passées au
            // noyau ont la disposition mémoire exacte de linux/can.h.
            unsafe {
                let fd = libc::socket(AF_CAN, libc::SOCK_RAW | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC, CAN_RAW);
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                let fd = OwnedFd::from_raw_fd(fd);
                let ifindex = libc::if_nametoindex(name.as_ptr());
                if ifindex == 0 {
                    return Err(io::Error::last_os_error());
                }
                let addr = SockaddrCan {
                    can_family: AF_CAN as libc::sa_family_t,
                    can_ifindex: ifindex as libc::c_int,
                    _addr: [0; 2],
                };
                let rc = libc::bind(
                    fd.as_raw_fd(),
                    (&addr as *const SockaddrCan).cast::<libc::sockaddr>(),
                    std::mem::size_of::<SockaddrCan>() as libc::socklen_t,
                );
                if rc < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(Self(fd))
            }
        }

        /// Lit une trame de données étendue. Les trames standard, RTR et d'erreur
        /// sont ignorées (rendues comme identifiant 0, rejeté par le décodeur).
        pub fn read_frame(&self) -> io::Result<(u32, [u8; 8])> {
            let mut frame = CanFrame { can_id: 0, len: 0, _pad: 0, _res0: 0, _len8_dlc: 0, data: [0; 8] };
            // SAFETY: lecture dans une structure de 16 octets dont la taille est passée au noyau.
            let n = unsafe {
                libc::read(
                    self.0.as_raw_fd(),
                    (&mut frame as *mut CanFrame).cast::<libc::c_void>(),
                    std::mem::size_of::<CanFrame>(),
                )
            };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            if (n as usize) < std::mem::size_of::<CanFrame>() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "trame CAN tronquée"));
            }
            let id = frame.can_id;
            if id & CAN_EFF_FLAG == 0 || id & (CAN_RTR_FLAG | CAN_ERR_FLAG) != 0 || frame.len < 8 {
                return Ok((0, frame.data));
            }
            Ok((id & CAN_EFF_MASK, frame.data))
        }
    }

    impl AsRawFd for CanSocket {
        fn as_raw_fd(&self) -> RawFd {
            self.0.as_raw_fd()
        }
    }
}

// =============================================================================
// Tests (trames réelles capturées le 2026-12-01)
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn dev(addr: u8, name: &str, cap: f32) -> BmsConfig {
        let mut d = BmsConfig::new(addr);
        d.name = name.to_string();
        d.installed_capacity_ah = cap;
        d.cell_count = 16;
        d.temp_sensor_count = 4;
        d
    }

    /// Pack 2 (BMS-320) tel que capturé à 17:49.
    fn feed_pack2(dec: &mut CanDecoder, now: Instant) {
        for (id, data) in [
            (0x0400_8002, "01 0d 03 0d 02 0d 05 ff"),
            (0x0400_8002, "02 0d 04 0d 05 0d 03 ff"),
            (0x0400_8002, "03 0d 03 0d 05 0d 00 ff"),
            (0x0400_8002, "04 0c fa 0d 01 0c fb ff"),
            (0x0400_8002, "05 0d 03 0d 03 0c fd ff"),
            (0x0400_8002, "06 0d 06 0d 03 0c fd ff"),
            (0x0401_8002, "01 30 33 ff ff ff ff ff"),
            (0x0402_8002, "02 14 75 25 03 d7 a4 ff"),
            (0x0404_8002, "0d 07 01 0c f8 0a 00 0f"),
            (0x0405_8002, "33 02 30 01 03 ff ff ff"),
            (0x0406_8002, "01 01 00 00 00 ff ff ff"),
            (0x0408_8002, "10 02 00 04 cc 84 00 33"),
        ] {
            assert_eq!(dec.handle(id, &hex(data), now), Some(2));
        }
    }

    #[test]
    fn decodes_captured_pack() {
        let now = Instant::now();
        let mut dec = CanDecoder::default();
        feed_pack2(&mut dec, now);
        let s = dec.snapshot(&dev(2, "BMS-320Ah", 320.0)).expect("snapshot");
        assert_eq!(s.address, 2);
        assert!((s.dc.voltage - 53.2).abs() < 1e-3);
        assert!((s.dc.current - -1.1).abs() < 1e-3);
        assert!((s.soc - 98.3).abs() < 1e-3);
        assert!((s.bms_reported_capacity_ah - 314.5).abs() < 1e-3);
        assert_eq!(s.history.charge_cycles, 51);
        assert_eq!(s.voltages.len(), 16, "16 cellules, valeurs en trop de la trame 6 ignorées");
        assert!((s.voltages["Cell1"] - 3.331).abs() < 1e-4);
        assert!((s.voltages["Cell16"] - 3.334).abs() < 1e-4);
        assert!((s.system.max_cell_voltage - 3.335).abs() < 1e-4);
        assert_eq!(s.system.max_voltage_cell_id, "C1");
        assert!((s.system.min_cell_voltage - 3.320).abs() < 1e-4);
        assert_eq!(s.system.min_voltage_cell_id, "C10");
        assert_eq!(s.system.max_cell_temperature, 11.0);
        assert_eq!(s.system.min_cell_temperature, 8.0);
        assert_eq!(s.system.nr_of_cells_per_battery, 16);
        assert_eq!((s.io.allow_to_charge, s.io.allow_to_discharge), (1, 1));
        assert!((s.capacity - 320.0 * 0.983).abs() < 1e-2);
    }

    #[test]
    fn ignores_foreign_frames() {
        let now = Instant::now();
        let mut dec = CanDecoder::default();
        // Diffusion de la carte maître (0x80 → 0xFF), requête de paramètres, identifiant nul.
        assert_eq!(dec.handle(0x0400_FF80, &hex("02 29 00 20 9c 16 01 20"), now), None);
        assert_eq!(dec.handle(0x1601_0280, &[0; 8], now), None);
        assert_eq!(dec.handle(0, &[0; 8], now), None);
        assert!(dec.snapshot(&dev(1, "BMS-360Ah", 360.0)).is_none());
    }

    #[test]
    fn freshness_follows_status_frame() {
        let t0 = Instant::now();
        let mut dec = CanDecoder::default();
        dec.handle(0x0402_8001, &hex("02 15 75 1f 03 e0 fa 00"), t0);
        dec.handle(0x0402_8003, &hex("02 13 75 1c 03 e1 c8 ff"), t0 + Duration::from_secs(20));
        let fresh = dec.fresh_packs(t0 + Duration::from_secs(25), Duration::from_secs(10));
        assert_eq!(fresh, vec![3], "pack 1 périmé (25 s), pack 3 frais (5 s)");
    }

    #[test]
    fn cells_withheld_until_all_frames_received() {
        let now = Instant::now();
        let mut dec = CanDecoder::default();
        dec.handle(0x0402_8001, &hex("02 15 75 1f 03 e0 fa 00"), now);
        dec.handle(0x0400_8001, &hex("01 0d 04 0d 04 0d 05 00"), now);
        let s = dec.snapshot(&dev(1, "BMS-360Ah", 360.0)).expect("snapshot");
        assert!(s.voltages.is_empty(), "trames 2..6 manquantes → pas de tensions partielles");
        assert!((s.dc.voltage - 53.3).abs() < 1e-3);
    }
}
