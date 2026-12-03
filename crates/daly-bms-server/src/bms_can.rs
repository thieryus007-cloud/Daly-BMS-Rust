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
//! Décodage (référence complète : `docs/protocole-can-dl-wnt.md`) :
//!
//! | MM   | Contenu                                                                    |
//! |------|----------------------------------------------------------------------------|
//! | 0x00 | tensions cellules : octet 0 = n° de trame (1..), puis 3 × u16 BE en mV     |
//! | 0x01 | températures : octet 0 = n° de trame (1..), puis 7 × (°C + 40)             |
//! | 0x02 | tension u16 BE ×0,1 V, courant u16 BE (−30000) ×0,1 A, SOC u16 BE ×0,1 %   |
//! | 0x04 | cellule max (u16 mV, n°), cellule min (u16 mV, n°)                         |
//! | 0x05 | température max (+40, n°), température min (+40, n°)                      |
//! | 0x06 | MOS charge, décharge, précharge, chauffage, ventilateur (1 = fermé)        |
//! | 0x08 | nb cellules, nb sondes, capacité restante u32 BE mAh, cycles u16 BE        |
//! | 0x0A | équilibrage : octets 4..7 = cellules 1–8, 9–16, 17–24, 25–32 (bit 0 = 1re) |
//! | 0x0D | octets 3–4 = SOH u16 BE ×0,1 %                                             |
//! | 0x0E | alarmes : octet 0 = n° de trame (1 ou 2), puis 7 des 14 octets d'alarme    |
//!
//! Vers Victron, les alarmes restent en 0/1 : une alarme Daly de niveau 1 ou plus
//! donne 1. Les états informatifs (chargeur connecté, ventilateur…) ne remontent pas.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use daly_bms_core::bus::BmsConfig;
use daly_bms_core::poll::{compute_time_to_go, compute_time_to_soc};
use daly_bms_core::types::{
    Alarms, BmsAlarmDetail, BmsSnapshot, DcData, HistoryData, InfoData, IoData, SystemData,
};
use tracing::{error, info, warn};

use crate::bms_can_catalog as catalog;
use crate::bms_can_params as params;
use crate::bms_can_params::ParamValue;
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
const MSG_BALANCE: u8 = 0x0A;
const MSG_LIMIT: u8 = 0x0D;
const MSG_ALARMS: u8 = 0x0E;

const CELLS_PER_FRAME: usize = 3;
const TEMPS_PER_FRAME: usize = 7;
const TEMP_OFFSET: i16 = 40;
const CURRENT_OFFSET: f32 = 30_000.0;
const ALARM_FRAME_LEN: usize = 7;
const ALARM_BYTES: usize = 2 * ALARM_FRAME_LEN;
/// Relectures de l'horloge après écriture (une par seconde).
const CLOCK_READBACK_TRIES: u32 = 20;
/// Écart toléré entre l'heure relue et l'heure attendue.
const CLOCK_TOLERANCE_S: i64 = 5;
/// Relectures d'un paramètre après écriture (une par seconde).
const WRITE_READBACK_TRIES: u32 = 10;

// =============================================================================
// Alarmes (trame 0x0E, 14 octets)
// =============================================================================

/// Alarmes à niveau, par numéro (protocole §3.2).
const LEVEL_ALARMS: [&str; 18] = [
    "Tension cellule haute",
    "Tension cellule basse",
    "Écart de tension entre cellules",
    "Température de charge haute",
    "Température de charge basse",
    "Température de décharge haute",
    "Température de décharge basse",
    "Écart de température",
    "Tension du pack haute",
    "Tension du pack basse",
    "Courant de charge élevé",
    "Courant de décharge élevé",
    "SOC bas",
    "SOH bas",
    "Température MOS haute",
    "Emballement thermique",
    "Température ambiante",
    "Erreur 2",
];

/// Alarmes tout-ou-rien, par numéro (protocole §3.3). `None` = bit sans libellé.
const FLAG_ALARMS: [Option<&str>; 58] = [
    Some("Chargeur intelligent connecté"),
    Some("Chargeur intelligent déconnecté"),
    Some("Décharge intelligente connectée"),
    Some("Décharge intelligente déconnectée"),
    Some("Température MOS de charge haute"),
    Some("Défaut de mesure de température MOS de charge"),
    Some("Température MOS de décharge haute"),
    Some("Défaut de mesure de température MOS de décharge"),
    Some("Protection court-circuit"),
    Some("Indicateur de mise à jour"),
    Some("Charge interdite (tension basse)"),
    Some("Décharge interdite (tension haute)"),
    Some("Communication parallèle interne correcte"),
    Some("Communication parallèle interne en défaut"),
    Some("Erreur de communication Bluetooth"),
    Some("Programme incohérent entre BMS"),
    Some("Défaut de communication du module d'équilibrage"),
    Some("Conditions d'équilibrage non remplies"),
    None,
    None,
    None,
    None,
    None,
    None,
    Some("Batterie pleine"),
    Some("Défaut de température ambiante"),
    Some("Chargeur branché à l'envers"),
    Some("Charge branchée à l'envers"),
    Some("MOS de décharge forcé fermé"),
    Some("Mesure de la sonde de limitation anormale"),
    None,
    None,
    Some("B− déconnecté"),
    Some("Défaut du mode d'équilibrage"),
    Some("Défaut du circuit AFE"),
    Some("Défaut de communication AFE"),
    Some("Défaut de conversion AFE"),
    Some("Défaut de mesure de tension"),
    Some("Fil de mesure de tension coupé"),
    Some("Défaut de mesure de la tension totale"),
    Some("Défaut de mesure du courant"),
    Some("Défaut de mesure de température"),
    Some("Fil de sonde de température coupé"),
    Some("Défaut EEPROM"),
    Some("Défaut FLASH"),
    Some("Défaut d'horloge"),
    Some("MOS de charge claqué"),
    Some("MOS de décharge claqué"),
    Some("Défaut du MOS de précharge ou charge complète (libellé ambigu)"),
    Some("Échec de la précharge"),
    Some("MOS de charge ouvert par commande"),
    Some("MOS de décharge ouvert par commande"),
    Some("MOS de charge ouvert par la clé"),
    Some("MOS de décharge ouvert par la clé"),
    Some("Ventilateur en marche"),
    Some("Chauffage en marche"),
    Some("Module de limitation de courant actif"),
    Some("Défaut du chauffage"),
];

/// Alarmes tout-ou-rien qui décrivent un état, pas un défaut.
const FLAG_STATES: [usize; 15] = [0, 1, 2, 3, 9, 12, 17, 24, 50, 51, 52, 53, 54, 55, 56];

/// Numéro de l'alarme tout-ou-rien « protection court-circuit ».
const FLAG_SHORT_CIRCUIT: usize = 8;

/// Contenu décodé des 14 octets d'alarme.
#[derive(Debug, Default, Clone, PartialEq)]
struct DalyAlarms {
    /// Niveau (0 = aucune) de chaque alarme à niveau.
    levels: [u8; 18],
    /// Bit `n` = alarme tout-ou-rien `n`.
    flags: u64,
}

/// Octets 0 à 8 : deux alarmes à niveau sur 3 bits (bits 0–2, 3–5) et deux alarmes
/// tout-ou-rien (bits 6, 7). Octets 9 à 13 : alarmes tout-ou-rien 18 à 57.
fn decode_alarms(raw: &[u8; ALARM_BYTES]) -> DalyAlarms {
    let mut a = DalyAlarms::default();
    for (i, &b) in raw[..9].iter().enumerate() {
        a.levels[2 * i] = b & 0x07;
        a.levels[2 * i + 1] = (b >> 3) & 0x07;
        a.flags |= u64::from((b >> 6) & 1) << (2 * i);
        a.flags |= u64::from(b >> 7) << (2 * i + 1);
    }
    for (j, &b) in raw[9..].iter().enumerate() {
        a.flags |= u64::from(b) << (18 + 8 * j);
    }
    a
}

impl DalyAlarms {
    fn flag(&self, n: usize) -> bool {
        (self.flags >> n) & 1 == 1
    }

    /// Drapeaux 0/1 envoyés à Victron : niveau 1 ou plus → 1.
    fn victron(&self) -> Alarms {
        let lv = |n: usize| u8::from(self.levels[n] > 0);
        Alarms {
            high_voltage: lv(0) | lv(8),
            low_voltage: lv(1) | lv(9),
            low_cell_voltage: lv(1),
            low_soc: lv(12),
            high_charge_current: lv(10),
            high_discharge_current: lv(11),
            high_current: lv(10) | lv(11) | u8::from(self.flag(FLAG_SHORT_CIRCUIT)),
            cell_imbalance: lv(2),
            high_charge_temperature: lv(3),
            low_charge_temperature: lv(4),
            high_temperature: lv(5) | lv(14) | lv(15),
            low_temperature: lv(6),
            fuse_blown: 0,
        }
    }

    /// Liste des alarmes et états actifs, avec leur libellé.
    fn details(&self) -> Vec<BmsAlarmDetail> {
        let leveled = self
            .levels
            .iter()
            .zip(LEVEL_ALARMS)
            .filter(|(lv, _)| **lv > 0)
            .map(|(&lv, label)| BmsAlarmDetail {
                label: label.to_string(),
                level: Some(lv),
                is_state: false,
            });
        let flags = FLAG_ALARMS
            .iter()
            .enumerate()
            .filter(|&(n, _)| self.flag(n))
            .map(|(n, label)| BmsAlarmDetail {
                label: label.map_or_else(
                    || format!("Code défaut octet {} bit {}", 9 + (n - 18) / 8, (n - 18) % 8),
                    str::to_string,
                ),
                level: None,
                is_state: FLAG_STATES.contains(&n),
            });
        leveled.chain(flags).collect()
    }
}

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

/// État des MOS (trame 0x06), `true` = fermé.
#[derive(Debug, Clone, Copy)]
struct MosState {
    charge: bool,
    discharge: bool,
    heat: bool,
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
    mos: Option<MosState>,
    counts: Option<PackCounts>,
    /// Cellules en équilibrage (bit 0 = cellule 1), trame 0x0A.
    balancing_cells: Option<u32>,
    /// SOH (%), trame 0x0D.
    soh: Option<f32>,
    /// Trames d'alarme 1 et 2 (7 octets chacune), trame 0x0E.
    alarm_frames: [Option<[u8; ALARM_FRAME_LEN]>; 2],
    /// Dernière trame reçue de chaque type MM (écran « Surveillance »).
    raw: BTreeMap<u8, [u8; 8]>,
}

/// Données temps réel d'un pack, pour l'écran « Surveillance » (Data Monitoring de BMSTool).
/// Un octet de remplissage `ff` (packs 2 et 3) donne une valeur absente.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct LiveData {
    pub voltage: Option<f32>,
    pub current: Option<f32>,
    pub soc: Option<f32>,
    pub soh: Option<f32>,
    pub power_w: Option<u16>,
    pub life: Option<u8>,
    pub chg_mos: Option<bool>,
    pub dsg_mos: Option<bool>,
    pub precharge_mos: Option<bool>,
    pub heat_mos: Option<bool>,
    pub fan_mos: Option<bool>,
    /// 0 repos, 1 charge, 2 décharge.
    pub battery_state: Option<u8>,
    pub charger_detected: Option<bool>,
    pub load_detected: Option<bool>,
    /// Bit n = sortie DO(n+1) / entrée DI(n+1).
    pub do_mask: Option<u8>,
    pub di_mask: Option<u8>,
    pub key: Option<u8>,
    pub limit_state: Option<u8>,
    pub limit_current: Option<f32>,
    pub pwm_duty: Option<f32>,
    pub mos_temp: Option<i16>,
    pub limit_ntc_temp: Option<i16>,
    pub balance_state: Option<u8>,
    pub balance_current_ma: Option<i32>,
    pub balancing_cells: Vec<u8>,
    pub cells_mv: Vec<u16>,
    pub temps_c: Vec<i16>,
    pub max_cell_mv: Option<u16>,
    pub max_cell_no: Option<u8>,
    pub min_cell_mv: Option<u16>,
    pub min_cell_no: Option<u8>,
    pub cell_diff_mv: Option<u16>,
    pub max_temp: Option<i16>,
    pub max_temp_no: Option<u8>,
    pub min_temp: Option<i16>,
    pub min_temp_no: Option<u8>,
    pub temp_diff: Option<u8>,
    pub cycles: Option<u16>,
    pub remaining_ah: Option<f32>,
    pub rtc: Option<String>,
    pub alarms: Vec<BmsAlarmDetail>,
}

fn byte(raw: &BTreeMap<u8, [u8; 8]>, mm: u8, i: usize) -> Option<u8> {
    raw.get(&mm).map(|d| d[i]).filter(|&b| b != 0xFF)
}

fn word(raw: &BTreeMap<u8, [u8; 8]>, mm: u8, i: usize) -> Option<u16> {
    raw.get(&mm).map(|d| u16::from_be_bytes([d[i], d[i + 1]])).filter(|&w| w != 0xFFFF)
}

impl PackState {
    fn live(&self) -> LiveData {
        let r = &self.raw;
        let temp = |mm: u8, i: usize| byte(r, mm, i).map(|b| i16::from(b) - TEMP_OFFSET);
        let flag = |mm: u8, i: usize| byte(r, mm, i).map(|b| b == 1);
        let cell_count = self.counts.map_or(0, |c| usize::from(c.cells));
        let sensor_count = self.counts.map_or(0, |c| usize::from(c.sensors));
        let balancing_cells = self
            .balancing_cells
            .map(|mask| (0..32u8).filter(|i| (mask >> i) & 1 == 1).map(|i| i + 1).collect())
            .unwrap_or_default();
        LiveData {
            voltage: self.status.map(|s| s.voltage),
            current: self.status.map(|s| s.current),
            soc: self.status.map(|s| s.soc),
            soh: self.soh,
            power_w: word(r, 0x03, 0),
            life: byte(r, MSG_STATUS, 6),
            chg_mos: flag(MSG_MOS, 0),
            dsg_mos: flag(MSG_MOS, 1),
            precharge_mos: flag(MSG_MOS, 2),
            heat_mos: flag(MSG_MOS, 3),
            fan_mos: flag(MSG_MOS, 4),
            battery_state: byte(r, 0x07, 0),
            charger_detected: flag(0x07, 1),
            load_detected: flag(0x07, 2),
            do_mask: byte(r, 0x07, 3),
            di_mask: byte(r, 0x07, 4),
            key: byte(r, 0x07, 5),
            limit_state: byte(r, MSG_LIMIT, 0),
            limit_current: word(r, MSG_LIMIT, 1).map(|w| (f32::from(w) - CURRENT_OFFSET) / 10.0),
            pwm_duty: word(r, MSG_LIMIT, 5).map(|w| f32::from(w) / 10.0),
            mos_temp: temp(0x03, 4),
            limit_ntc_temp: temp(MSG_TEMP_MINMAX, 5),
            balance_state: byte(r, MSG_BALANCE, 0),
            balance_current_ma: word(r, MSG_BALANCE, 2).map(|w| i32::from(w) - 30_000),
            balancing_cells,
            cells_mv: self.cells.values().flatten().copied().take(cell_count).collect(),
            temps_c: self
                .temps
                .values()
                .flatten()
                .take(sensor_count)
                .map(|&t| i16::from(t) - TEMP_OFFSET)
                .collect(),
            max_cell_mv: self.cell_minmax.map(|c| c.0),
            max_cell_no: self.cell_minmax.map(|c| c.1),
            min_cell_mv: self.cell_minmax.map(|c| c.2),
            min_cell_no: self.cell_minmax.map(|c| c.3),
            cell_diff_mv: self.cell_minmax.map(|c| c.0.saturating_sub(c.2)),
            max_temp: self.temp_minmax.map(|t| t.0),
            max_temp_no: self.temp_minmax.map(|t| t.1),
            min_temp: self.temp_minmax.map(|t| t.2),
            min_temp_no: self.temp_minmax.map(|t| t.3),
            temp_diff: byte(r, MSG_TEMP_MINMAX, 4),
            cycles: self.counts.map(|c| c.cycles),
            remaining_ah: self.counts.map(|c| c.remaining_mah as f32 / 1000.0),
            rtc: r.get(&0x0C).and_then(params::clock_from_reply).map(|t| t.to_string()),
            alarms: decode_alarms(&self.alarm_bytes()).details(),
        }
    }
}

impl PackState {
    /// Les 14 octets d'alarme ; une trame pas encore reçue compte comme « aucune alarme ».
    fn alarm_bytes(&self) -> [u8; ALARM_BYTES] {
        let mut raw = [0u8; ALARM_BYTES];
        for (chunk, frame) in raw.chunks_exact_mut(ALARM_FRAME_LEN).zip(&self.alarm_frames) {
            if let Some(bytes) = frame {
                chunk.copy_from_slice(bytes);
            }
        }
        raw
    }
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
        if let Ok(frame) = <[u8; 8]>::try_from(&data[..8]) {
            st.raw.insert(msg, frame);
        }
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
                // Carte qui ne dialogue plus avec son BMS : trame d'état vide (tension 0,
                // constaté le 02/12/2026 sur la carte 3). Ignorée : le pack devient « sans
                // données » au lieu de publier 0 V / SOC 0 % / −3000 A vers Victron.
                if u16_be(data, 0) == 0 {
                    return Some(pack);
                }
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
            MSG_MOS => {
                st.mos = Some(MosState {
                    charge: data[0] == 1,
                    discharge: data[1] == 1,
                    heat: data[3] == 1,
                });
            }
            MSG_COUNTS => {
                st.counts = Some(PackCounts {
                    cells: data[0],
                    sensors: data[1],
                    remaining_mah: u32::from_be_bytes([data[2], data[3], data[4], data[5]]),
                    cycles: u16_be(data, 6),
                });
            }
            MSG_BALANCE => {
                // Octet 0 à 0xFF = trame de remplissage, pas un état d'équilibrage.
                if data[0] != 0xFF {
                    st.balancing_cells = Some(u32::from_le_bytes([data[4], data[5], data[6], data[7]]));
                }
            }
            MSG_LIMIT => {
                let raw = u16_be(data, 3);
                if raw != 0xFFFF {
                    st.soh = Some(f32::from(raw) / 10.0);
                }
            }
            MSG_ALARMS => {
                if let frame @ 1..=2 = data[0] {
                    let mut bytes = [0u8; ALARM_FRAME_LEN];
                    bytes.copy_from_slice(&data[1..8]);
                    st.alarm_frames[usize::from(frame - 1)] = Some(bytes);
                }
            }
            _ => {}
        }
        Some(pack)
    }

    /// Données temps réel d'un pack (écran « Surveillance »).
    pub fn live(&self, pack: u8) -> Option<LiveData> {
        self.packs.get(&pack).map(PackState::live)
    }

    /// Instant de la dernière trame 0x02 du pack (None si jamais reçue).
    pub fn status_at(&self, pack: u8) -> Option<Instant> {
        self.packs.get(&pack)?.status_at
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

        let mos = st.mos.unwrap_or(MosState { charge: true, discharge: true, heat: false });
        let (charge_mos, discharge_mos) = (mos.charge, mos.discharge);
        let capacity_ah = dev.installed_capacity_ah * status.soc / 100.0;
        let alarms = decode_alarms(&st.alarm_bytes());
        let balances: BTreeMap<String, u8> = st
            .balancing_cells
            .map(|mask| {
                (1..=cell_count)
                    .map(|i| {
                        let on = mask.checked_shr((i - 1) as u32).unwrap_or(0) & 1;
                        (format!("Cell{i}"), on as u8)
                    })
                    .collect()
            })
            .unwrap_or_default();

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
            soh: st.soh.unwrap_or(100.0),
            time_to_go: compute_time_to_go(capacity_ah, status.current),
            balancing: u8::from(balances.values().any(|&b| b == 1)),
            system_switch: u8::from(charge_mos || discharge_mos),
            alarms: alarms.victron(),
            alarm_details: alarms.details(),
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
            balances,
            io: IoData {
                allow_to_charge: u8::from(charge_mos),
                allow_to_discharge: u8::from(discharge_mos),
                allow_to_balance: 1,
                allow_to_heat: 0,
                external_relay: 0,
            },
            heating: u8::from(mos.heat),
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
// Lecture des paramètres à la demande (niveau 2 — le Pi5 émet)
// =============================================================================

/// Requête en attente de sa ou ses réponses.
struct Pending {
    id: u16,
    pack: u8,
    nt: Option<u8>,
    /// Plusieurs trames attendues (texte) : la requête reste en attente après la première.
    multi: bool,
    reply: tokio::sync::mpsc::UnboundedSender<[u8; 8]>,
}

/// Client des paramètres : une seule requête à la fois, source 0x80, espacement minimal
/// entre deux requêtes. N'existe que si `[bms_can] transmit = true`.
pub struct ParamClient {
    interface: String,
    timeout: Duration,
    gap: Duration,
    /// Une requête à la fois, tous appelants confondus.
    turn: tokio::sync::Mutex<()>,
    pending: Mutex<Option<Pending>>,
    /// Trames temps réel (SOC relu après son écriture).
    decoder: Arc<Mutex<CanDecoder>>,
    #[cfg(target_os = "linux")]
    tx: Mutex<Option<linux::CanSocket>>,
}

impl ParamClient {
    pub fn new(cfg: &BmsCanConfig, decoder: Arc<Mutex<CanDecoder>>) -> Self {
        Self {
            interface: cfg.interface.clone(),
            timeout: Duration::from_millis(cfg.request_timeout_ms),
            gap: Duration::from_millis(cfg.request_gap_ms),
            turn: tokio::sync::Mutex::new(()),
            pending: Mutex::new(None),
            decoder,
            #[cfg(target_os = "linux")]
            tx: Mutex::new(None),
        }
    }

    /// Appelé par la boucle de lecture pour chaque trame : remet la réponse attendue.
    fn offer(&self, frame_id: u32, data: &[u8; 8]) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let multi = match pending.as_ref() {
            Some(p) if params::is_reply(frame_id, data, p.id, p.pack, p.nt) => p.multi,
            _ => return,
        };
        if multi {
            let _ = pending.as_ref().map(|p| p.reply.send(*data));
        } else if let Some(p) = pending.take() {
            let _ = p.reply.send(*data);
        }
    }

    #[cfg(target_os = "linux")]
    fn send(&self, can_id: u32, data: &[u8; 8]) -> std::io::Result<()> {
        let mut tx = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        if tx.is_none() {
            *tx = Some(linux::CanSocket::open_tx(&self.interface)?);
        }
        let result = tx.as_ref().map_or(Ok(()), |s| s.write_frame(can_id, data));
        if result.is_err() {
            *tx = None; // rouverte à la requête suivante
        }
        result
    }

    #[cfg(not(target_os = "linux"))]
    fn send(&self, _can_id: u32, _data: &[u8; 8]) -> std::io::Result<()> {
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "SocketCAN indisponible"))
    }

    /// Envoie une requête et attend ses réponses : une seule, ou jusqu'à `frames` trames
    /// (texte), en s'arrêtant après 100 ms de silence. Vide : délai dépassé ou erreur d'émission.
    async fn exchange(&self, id: u16, pack: u8, data: [u8; 8], nt: Option<u8>, frames: u8) -> Vec<[u8; 8]> {
        let _turn = self.turn.lock().await;
        let (reply, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let multi = frames > 1;
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pending { id, pack, nt, multi, reply });
        let mut received = Vec::new();
        match self.send(params::request_id(id, pack), &data) {
            Ok(()) => {
                let mut wait = self.timeout;
                while received.len() < usize::from(frames.max(1)) {
                    match tokio::time::timeout(wait, rx.recv()).await {
                        Ok(Some(frame)) => received.push(frame),
                        _ => break,
                    }
                    wait = Duration::from_millis(100);
                }
            }
            Err(e) => {
                warn!(interface = %self.interface, id = %format!("0x{id:04X}"), pack, error = %e,
                    "CAN : échec d'émission d'une requête de paramètre");
            }
        }
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).take();
        tokio::time::sleep(self.gap).await;
        received
    }

    /// Envoie une requête et attend sa réponse (None : délai dépassé ou erreur d'émission).
    async fn request(&self, id: u16, pack: u8, data: [u8; 8], nt: Option<u8>) -> Option<[u8; 8]> {
        self.exchange(id, pack, data, nt, 1).await.into_iter().next()
    }

    /// Lit une valeur du catalogue.
    async fn read_key(&self, pack: u8, key: catalog::ReadKey) -> Option<catalog::Reply> {
        match key {
            catalog::ReadKey::Simple(id) => self.request(id, pack, [0; 8], None).await.map(catalog::Reply::Frame),
            catalog::ReadKey::Level(id, nt) => self
                .request(id, pack, params::level_request(nt), Some(nt))
                .await
                .map(catalog::Reply::Frame),
            catalog::ReadKey::Text(id, frames) => {
                let received = self.exchange(id, pack, [0; 8], None, frames).await;
                (!received.is_empty()).then(|| catalog::Reply::Text(catalog::text_from_frames(&received)))
            }
        }
    }

    /// SOC des trames temps réel.
    fn live_soc(&self, pack: u8) -> Option<f32> {
        let dec = self.decoder.lock().unwrap_or_else(|e| e.into_inner());
        dec.packs.get(&pack).and_then(|st| st.status).map(|s| s.soc)
    }

    /// Valeur actuelle d'un champ (None : pas de réponse).
    async fn read_field(&self, pack: u8, field: &catalog::Field) -> Option<ParamValue> {
        match field.codec {
            catalog::Codec::LiveSoc => self.live_soc(pack).map(|s| ParamValue::Number((f64::from(s) * 10.0).round() / 10.0)),
            _ => match field.read_key() {
                Some(key) => self.read_key(pack, key).await.and_then(|r| catalog::decode(field, &r)),
                None => None,
            },
        }
    }

    /// Lit tous les champs d'un écran (une requête par valeur distincte). Erreur si le pack
    /// ne répond pas à la première requête (numéro de carte).
    pub async fn read_screen(&self, pack: u8, screen: catalog::Screen) -> Result<catalog::ScreenReading, String> {
        let start = Instant::now();
        if self.request(0x1601, pack, [0; 8], None).await.is_none() {
            warn!(pack, "CAN : le pack ne répond pas à la lecture du numéro de carte — lecture abandonnée");
            return Err(format!("Le pack {pack} ne répond pas aux requêtes de paramètres sur le bus CAN"));
        }
        let fields: Vec<&catalog::Field> = catalog::catalog().iter().filter(|f| f.screen == screen).collect();
        let mut replies: std::collections::HashMap<catalog::ReadKey, Option<catalog::Reply>> =
            std::collections::HashMap::new();
        for key in fields.iter().filter_map(|f| f.read_key()) {
            if let std::collections::hash_map::Entry::Vacant(slot) = replies.entry(key) {
                slot.insert(self.read_key(pack, key).await);
            }
        }
        let live_soc = self.live_soc(pack);
        let values = fields
            .iter()
            .map(|f| catalog::FieldValue {
                key: f.key.clone(),
                value: match f.codec {
                    catalog::Codec::LiveSoc => live_soc.map(|s| ParamValue::Number((f64::from(s) * 10.0).round() / 10.0)),
                    _ => f
                        .read_key()
                        .and_then(|k| replies.get(&k).cloned().flatten())
                        .and_then(|r| catalog::decode(f, &r)),
                },
            })
            .collect();
        let unanswered = replies.values().filter(|r| r.is_none()).count();
        let duration_ms = start.elapsed().as_millis() as u64;
        info!(pack, screen = ?screen, unanswered, duration_ms, "CAN : écran lu");
        Ok(catalog::ScreenReading { values, unanswered, duration_ms })
    }

    /// Niveau 3 — écrit un champ : lecture de la valeur actuelle (abandon si le pack ne
    /// répond pas), écriture, accusé, puis relecture chaque seconde jusqu'à concordance
    /// (10 s au plus : la carte répond depuis un cache rafraîchi auprès du BMS).
    pub async fn write_field(
        &self,
        pack: u8,
        field: &catalog::Field,
        input: &catalog::Input,
    ) -> Result<catalog::WriteOutcome, String> {
        let data = catalog::encode(field, input)?;
        let write_id = field
            .write_id
            .ok_or_else(|| format!("« {} » n'a pas d'identifiant d'écriture", field.label))?;
        if self.request(0x1601, pack, [0; 8], None).await.is_none() {
            return Err(format!("Le pack {pack} ne répond pas — rien n'a été écrit"));
        }
        let before = self.read_field(pack, field).await;
        let ack = self.request(write_id, pack, data, None).await.map(|a| a[0]);
        let mut after = None;
        let mut verified = false;
        if ack == Some(1) {
            for _ in 0..WRITE_READBACK_TRIES {
                tokio::time::sleep(Duration::from_secs(1)).await;
                after = self.read_field(pack, field).await;
                if after.as_ref().is_some_and(|a| catalog::matches(field, input, a)) {
                    verified = true;
                    break;
                }
            }
        }
        let outcome = catalog::WriteOutcome {
            key: field.key.clone(),
            label: field.label.to_string(),
            before,
            requested: input.display(),
            ack,
            after,
            verified,
        };
        if verified {
            info!(pack, key = %outcome.key, before = ?outcome.before, requested = %outcome.requested,
                after = ?outcome.after, "CAN : ÉCRITURE — paramètre écrit et vérifié par relecture");
        } else {
            warn!(pack, key = %outcome.key, before = ?outcome.before, requested = %outcome.requested,
                ack = ?ack, after = ?outcome.after, "CAN : ÉCRITURE — paramètre NON vérifié");
        }
        Ok(outcome)
    }

    /// Niveau 3 — envoie une commande de l'écran Engineering (accusé attendu).
    pub async fn send_command(&self, pack: u8, cmd: &catalog::Command) -> Result<catalog::CommandOutcome, String> {
        if self.request(0x1601, pack, [0; 8], None).await.is_none() {
            return Err(format!("Le pack {pack} ne répond pas — commande non envoyée"));
        }
        let mut data = [0u8; 8];
        data[0] = cmd.data;
        let ack = self.request(cmd.id, pack, data, None).await.map(|a| a[0]);
        warn!(pack, command = cmd.key, ack = ?ack, "CAN : COMMANDE envoyée au BMS");
        Ok(catalog::CommandOutcome { key: cmd.key.to_string(), label: cmd.label.to_string(), ack, confirmed: None })
    }

    /// Lit le catalogue complet d'un pack (environ 120 requêtes, quelques secondes).
    /// Erreur si le pack ne répond pas à la première requête (numéro de carte).
    pub async fn read_settings(&self, pack: u8) -> Result<params::CanSettings, String> {
        let start = Instant::now();
        let mut unanswered = 0usize;
        let mut simple = Vec::new();
        for (i, param) in params::SIMPLE_PARAMS.iter().enumerate() {
            let reply = self.request(param.id, pack, [0; 8], None).await;
            if i == 0 && reply.is_none() {
                warn!(pack, "CAN : le pack ne répond pas à la lecture du numéro de carte — lecture abandonnée");
                return Err(format!("Le pack {pack} ne répond pas aux requêtes de paramètres sur le bus CAN"));
            }
            unanswered += usize::from(reply.is_none());
            simple.push(param.row(reply.as_ref()));
        }
        let soc = self.request(params::SOC_CALIBRATION_ID, pack, [0; 8], None).await;
        unanswered += usize::from(soc.is_none());
        simple.extend(params::soc_calibration_rows(soc.as_ref()));

        let mut protections = Vec::new();
        for param in &params::LEVEL_PARAMS {
            let mut replies = [None; 7];
            for (slot, &nt) in replies.iter_mut().zip(&params::LEVEL_ITEMS) {
                *slot = self.request(param.id, pack, params::level_request(nt), Some(nt)).await;
                unanswered += usize::from(slot.is_none());
            }
            protections.push(param.row(&replies));
        }
        let duration_ms = start.elapsed().as_millis() as u64;
        info!(pack, unanswered, duration_ms, "CAN : paramètres lus");
        Ok(params::CanSettings { simple, protections, unanswered, duration_ms })
    }

    /// Niveau 3 — met l'horloge du pack à `now` : lecture, écriture (0x161A), accusé,
    /// relecture. Erreur (sans rien écrire) si le pack ne répond pas à la première lecture.
    pub async fn set_clock(&self, pack: u8, now: chrono::NaiveDateTime) -> Result<params::ClockWrite, String> {
        let data = params::clock_write_data(&now).ok_or_else(|| format!("heure du Pi5 hors plage : {now}"))?;
        let before = self
            .request(params::CLOCK_READ_ID, pack, [0; 8], None)
            .await
            .ok_or_else(|| format!("Le pack {pack} ne répond pas à la lecture de l'horloge — rien n'a été écrit"))?;
        let before = params::clock_from_reply(&before);
        let ack = self.request(params::CLOCK_WRITE_ID, pack, data, None).await.map(|a| a[0]);
        let written_at = Instant::now();
        // La carte répond aux lectures depuis un cache qu'elle rafraîchit auprès du BMS :
        // la nouvelle heure n'apparaît qu'après quelques secondes (constaté le 02/12/2026).
        // Relecture chaque seconde, 20 s au plus, comparée à l'heure attendue à cet instant.
        let mut after = None;
        let mut difference_s = None;
        if ack == Some(1) {
            for _ in 0..CLOCK_READBACK_TRIES {
                tokio::time::sleep(Duration::from_secs(1)).await;
                after = self
                    .request(params::CLOCK_READ_ID, pack, [0; 8], None)
                    .await
                    .and_then(|d| params::clock_from_reply(&d));
                let expected = now + chrono::Duration::from_std(written_at.elapsed()).unwrap_or_default();
                difference_s = after.map(|a| (a - expected).num_seconds());
                if difference_s.is_some_and(|d| d.abs() <= CLOCK_TOLERANCE_S) {
                    break;
                }
            }
        }
        let verified = ack == Some(1) && difference_s.is_some_and(|d| d.abs() <= CLOCK_TOLERANCE_S);
        let result = params::ClockWrite {
            pack,
            before: before.map(|t| t.to_string()),
            written: now.to_string(),
            ack,
            after: after.map(|t| t.to_string()),
            difference_s,
            verified,
        };
        if verified {
            info!(pack, before = ?result.before, written = %result.written, after = ?result.after,
                "CAN : ÉCRITURE — horloge du BMS mise à l'heure (vérifiée par relecture)");
        } else {
            warn!(pack, before = ?result.before, written = %result.written, ack = ?ack, after = ?result.after,
                "CAN : ÉCRITURE — mise à l'heure NON vérifiée");
        }
        Ok(result)
    }
}

// =============================================================================
// Boucles d'exécution
// =============================================================================

/// Lance la lecture des packs — bus CAN (`interface`) et/ou chaîne RS485 des cartes
/// (`rs485_port`, voir [`crate::bms_wnt`]) — et la publication périodique des
/// snapshots. Ne se termine jamais (les erreurs d'interface sont réessayées).
pub async fn run(cfg: BmsCanConfig, devices: Vec<BmsConfig>, state: AppState) {
    let decoder = Arc::new(Mutex::new(CanDecoder::default()));
    state.set_can_decoder(decoder.clone()).await;
    let mut readers = Vec::new();
    if !cfg.interface.trim().is_empty() {
        let params_client = cfg.transmit.then(|| Arc::new(ParamClient::new(&cfg, decoder.clone())));
        if let Some(client) = &params_client {
            info!(interface = %cfg.interface, "CAN : lecture des paramètres à la demande activée (le Pi5 émet, source 0x80)");
            state.set_can_params(client.clone()).await;
        }
        readers.push(tokio::spawn(read_loop(cfg.interface.clone(), decoder.clone(), params_client)));
    }
    if !cfg.rs485_port.trim().is_empty() {
        let packs = devices.iter().map(|d| d.address).collect();
        let (client, jobs) = crate::bms_wnt::WntParams::channel();
        info!(port = %cfg.rs485_port, "RS485 WNT : lecture des paramètres à la demande activée (Modbus 0x80 + DIP)");
        state.set_wnt_params(Arc::new(client)).await;
        readers.push(tokio::spawn(crate::bms_wnt::run(cfg.rs485_port.clone(), cfg.rs485_baud, packs, decoder.clone(), jobs)));
    }
    publish_loop(&cfg, &devices, &decoder, &state).await;
    for r in readers {
        r.abort();
    }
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

/// Signale une rafale anormale de trames de paramètres (une carte en boucle : 02/12/2026,
/// carte 2, environ 560 trames/s pendant 37 min, à arrêter par remise à zéro de la carte).
#[derive(Debug)]
struct StormWatch {
    window_start: Instant,
    counts: BTreeMap<u32, u32>,
    last_warn: Option<Instant>,
}

/// Au-delà, sur une seconde, pour un même identifiant de paramètre : rafale anormale
/// (l'écran Daly et le Pi5 espacent leurs requêtes de 15 à 20 ms, soit 60/s au plus).
const STORM_FRAMES_PER_S: u32 = 100;

impl StormWatch {
    fn new(now: Instant) -> Self {
        Self { window_start: now, counts: BTreeMap::new(), last_warn: None }
    }

    /// Compte la trame ; renvoie (identifiant, trames/s) à signaler, au plus une fois par minute.
    fn observe(&mut self, id: u32, now: Instant) -> Option<(u32, u32)> {
        if !matches!(id >> 24, 0x16 | 0x17) {
            return None;
        }
        *self.counts.entry(id).or_default() += 1;
        if now.duration_since(self.window_start) < Duration::from_secs(1) {
            return None;
        }
        let worst = self.counts.iter().max_by_key(|(_, &n)| n).map(|(&i, &n)| (i, n));
        self.counts.clear();
        self.window_start = now;
        let quiet = self.last_warn.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(60));
        match worst {
            Some((i, n)) if n > STORM_FRAMES_PER_S && quiet => {
                self.last_warn = Some(now);
                Some((i, n))
            }
            _ => None,
        }
    }
}

#[cfg(target_os = "linux")]
async fn read_loop(interface: String, decoder: Arc<Mutex<CanDecoder>>, params: Option<Arc<ParamClient>>) {
    use tokio::io::unix::AsyncFd;

    let mut last_err = String::new();
    let mut storm = StormWatch::new(Instant::now());
    loop {
        let result: std::io::Result<()> = async {
            let sock = AsyncFd::new(linux::CanSocket::open(&interface)?)?;
            info!(interface = %interface, "CAN : socket ouverte (écoute)");
            last_err.clear();
            loop {
                let mut guard = sock.readable().await?;
                match guard.try_io(|s| s.get_ref().read_frame()) {
                    Ok(Ok((id, data))) => {
                        if let Some((sid, n)) = storm.observe(id, Instant::now()) {
                            error!(id = %format!("0x{sid:08X}"), frames_per_s = n,
                                "CAN : rafale anormale de trames de paramètres — une carte DL-WNT est probablement en boucle (remise à zéro de la carte nécessaire)");
                        }
                        if let Some(p) = &params {
                            p.offer(id, &data);
                        }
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
async fn read_loop(interface: String, _decoder: Arc<Mutex<CanDecoder>>, _params: Option<Arc<ParamClient>>) {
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

    const SOL_CAN_RAW: libc::c_int = 101;
    const CAN_RAW_FILTER: libc::c_int = 1;

    impl CanSocket {
        /// Socket d'émission : aucun filtre de réception, elle ne reçoit rien.
        pub fn open_tx(ifname: &str) -> io::Result<Self> {
            let sock = Self::open(ifname)?;
            // SAFETY: setsockopt avec une liste de filtres vide (pointeur nul, longueur 0).
            let rc = unsafe {
                libc::setsockopt(sock.0.as_raw_fd(), SOL_CAN_RAW, CAN_RAW_FILTER, std::ptr::null(), 0)
            };
            if rc < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(sock)
        }

        /// Émet une trame de données étendue de 8 octets.
        pub fn write_frame(&self, id: u32, data: &[u8; 8]) -> io::Result<()> {
            let frame = CanFrame {
                can_id: (id & CAN_EFF_MASK) | CAN_EFF_FLAG,
                len: 8,
                _pad: 0,
                _res0: 0,
                _len8_dlc: 0,
                data: *data,
            };
            // SAFETY: écriture d'une structure de 16 octets dont la taille est passée au noyau.
            let n = unsafe {
                libc::write(
                    self.0.as_raw_fd(),
                    (&frame as *const CanFrame).cast::<libc::c_void>(),
                    std::mem::size_of::<CanFrame>(),
                )
            };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            if n as usize != std::mem::size_of::<CanFrame>() {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "trame CAN émise incomplète"));
            }
            Ok(())
        }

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

    /// Pack 1 le 2026-12-02 vers 10 h 30 : cellules à 5 °C, seuil « charge basse »
    /// niveau 1 à 10 °C → alarme de niveau 1, rien d'autre.
    #[test]
    fn decodes_live_alarm_balance_and_soh() {
        let now = Instant::now();
        let mut dec = CanDecoder::default();
        for (id, data) in [
            (0x0402_8001, "02 15 75 1f 03 e0 fa 00"),
            (0x0406_8001, "01 01 00 00 00 00 00 00"),
            (0x040A_8001, "00 00 75 30 00 00 00 00"),
            (0x040D_8001, "00 75 30 03 e8 00 00 00"),
            (0x040E_8001, "01 00 00 01 00 00 00 00"),
            (0x040E_8001, "02 00 00 00 00 00 00 00"),
        ] {
            assert_eq!(dec.handle(id, &hex(data), now), Some(1));
        }
        let s = dec.snapshot(&dev(1, "BMS-360Ah", 360.0)).expect("snapshot");
        assert_eq!(s.alarms.low_charge_temperature, 1);
        let others = [
            s.alarms.low_voltage, s.alarms.high_voltage, s.alarms.low_soc,
            s.alarms.high_charge_current, s.alarms.high_discharge_current, s.alarms.high_current,
            s.alarms.cell_imbalance, s.alarms.high_charge_temperature, s.alarms.low_cell_voltage,
            s.alarms.low_temperature, s.alarms.high_temperature, s.alarms.fuse_blown,
        ];
        assert!(others.iter().all(|&a| a == 0), "une seule alarme active");
        assert_eq!(
            s.alarm_details,
            vec![BmsAlarmDetail {
                label: "Température de charge basse".into(),
                level: Some(1),
                is_state: false,
            }]
        );
        assert_eq!(s.balancing, 0);
        assert_eq!(s.balances.len(), 16);
        assert!(s.balances.values().all(|&b| b == 0));
        assert!((s.soh - 100.0).abs() < 1e-3);
        assert_eq!(s.heating, 0);
    }

    /// Pack 3 au même moment : seuil à −10 °C, aucune alarme.
    #[test]
    fn no_alarm_when_frames_are_zero() {
        let now = Instant::now();
        let mut dec = CanDecoder::default();
        dec.handle(0x0402_8003, &hex("02 13 75 1c 03 e8 c8 ff"), now);
        dec.handle(0x040E_8003, &hex("01 00 00 00 00 00 00 00"), now);
        dec.handle(0x040E_8003, &hex("02 00 00 00 00 00 00 00"), now);
        let s = dec.snapshot(&dev(3, "BMS-620Ah", 628.0)).expect("snapshot");
        assert!(!s.alarms.any_active());
        assert!(s.alarm_details.is_empty());
    }

    #[test]
    fn alarm_bit_positions() {
        let mut raw = [0u8; ALARM_BYTES];
        raw[0] = 0b1100_1010; // niveau 2 « cellule haute », niveau 1 « cellule basse », drapeaux 0 et 1
        raw[4] = 0b0100_0000; // drapeau 8 : court-circuit
        raw[9] = 0b0100_0001; // drapeaux 18 (sans libellé) et 24 (batterie pleine)
        raw[13] = 0b1000_0000; // drapeau 57 : défaut du chauffage
        let a = decode_alarms(&raw);
        assert_eq!(&a.levels[..2], &[2, 1]);
        assert!(a.levels[2..].iter().all(|&l| l == 0));

        let v = a.victron();
        assert_eq!((v.high_voltage, v.low_voltage, v.low_cell_voltage), (1, 1, 1));
        assert_eq!(v.high_current, 1, "court-circuit → HighCurrent");
        assert_eq!((v.high_charge_current, v.low_soc, v.fuse_blown), (0, 0, 0));

        let d = a.details();
        let find = |label: &str| d.iter().find(|x| x.label == label).cloned();
        assert_eq!(find("Tension cellule haute").and_then(|x| x.level), Some(2));
        assert_eq!(find("Tension cellule basse").and_then(|x| x.level), Some(1));
        assert!(find("Chargeur intelligent connecté").is_some_and(|x| x.is_state));
        assert!(find("Chargeur intelligent déconnecté").is_some_and(|x| x.is_state));
        assert!(find("Protection court-circuit").is_some_and(|x| !x.is_state));
        assert!(find("Code défaut octet 9 bit 0").is_some());
        assert!(find("Batterie pleine").is_some_and(|x| x.is_state));
        assert!(find("Défaut du chauffage").is_some_and(|x| !x.is_state));
        assert_eq!(d.len(), 8, "2 alarmes à niveau + 6 drapeaux");
    }

    /// Équilibrage de la cellule 4 à 802 mA (comme sur la capture BMSTool du 04/03)
    /// et chauffage en marche (synthétique).
    #[test]
    fn decodes_balancing_and_heating() {
        let now = Instant::now();
        let mut dec = CanDecoder::default();
        dec.handle(0x0402_8002, &hex("02 14 75 25 03 d7 a4 ff"), now);
        dec.handle(0x040A_8002, &hex("01 01 78 52 08 00 00 00"), now);
        dec.handle(0x0406_8002, &hex("01 01 00 01 00 ff ff ff"), now);
        dec.handle(0x040E_8002, &hex("03 ff ff ff ff ff ff ff"), now); // n° de trame invalide
        let s = dec.snapshot(&dev(2, "BMS-320Ah", 320.0)).expect("snapshot");
        assert_eq!(s.balancing, 1);
        assert_eq!(s.balances["Cell4"], 1);
        assert_eq!(s.balances.values().filter(|&&b| b == 1).count(), 1);
        assert_eq!(s.heating, 1);
        assert!(!s.alarms.any_active(), "trame d'alarme n° 3 ignorée");
    }

    /// La boucle de lecture remet à la requête en attente sa réponse, et rien d'autre.
    fn test_client() -> ParamClient {
        ParamClient::new(&BmsCanConfig::default(), Arc::new(Mutex::new(CanDecoder::default())))
    }

    /// Texte : la requête reste en attente pour recevoir toutes ses trames.
    #[test]
    fn multi_frame_reply_kept_pending() {
        let client = test_client();
        let (reply, mut rx) = tokio::sync::mpsc::unbounded_channel();
        *client.pending.lock().unwrap() = Some(Pending { id: 0x1633, pack: 2, nt: None, multi: true, reply });
        client.offer(0x1633_8002, &[1, b'2', b'2', b'7', b'L', b'A', b'0', b'8']);
        client.offer(0x1633_8002, &[2, b'1', b'3', b'0', b'0', b'9', b'6', b'9']);
        let frames = [rx.try_recv().unwrap(), rx.try_recv().unwrap()];
        assert_eq!(catalog::text_from_frames(&frames), "227LA081300969");
        assert!(client.pending.lock().unwrap().is_some(), "toujours en attente");
    }

    #[test]
    fn param_reply_routed_to_pending_request() {
        let client = test_client();
        let (reply, mut rx) = tokio::sync::mpsc::unbounded_channel();
        *client.pending.lock().unwrap() = Some(Pending { id: 0x16BE, pack: 2, nt: Some(0x21), multi: false, reply });
        let other_pack = hex("01 02 21 00 8c 00 00 00");
        client.offer(0x16BE_8003, other_pack.as_slice().try_into().unwrap());
        client.offer(0x16BE_0280, &[0xFF, 0x02, 0x21, 0, 0, 0, 0, 0]); // requête (écran ou Pi5)
        client.offer(0x16BE_8002, &[0x01, 0x02, 0x11, 0x00, 0x82, 0, 0, 0]); // autre niveau
        assert!(rx.try_recv().is_err(), "aucune de ces trames n'est la réponse attendue");
        client.offer(0x16BE_8002, &[0x01, 0x02, 0x21, 0x00, 0x8C, 0, 0, 0]);
        assert_eq!(rx.try_recv().unwrap()[4], 0x8C);
        assert!(client.pending.lock().unwrap().is_none());
    }

    /// Carte sans liaison avec son BMS (pack 3 pendant l'incident du 02/12/2026) :
    /// trame d'état vide ignorée, pas de 0 V / SOC 0 % publié.
    #[test]
    fn empty_status_frame_ignored() {
        let now = Instant::now();
        let mut dec = CanDecoder::default();
        dec.handle(0x0402_8003, &hex("00 00 00 00 00 00 00 ff"), now);
        assert!(dec.snapshot(&dev(3, "BMS-620Ah", 628.0)).is_none());
        assert!(dec.fresh_packs(now, Duration::from_secs(10)).is_empty());
        dec.handle(0x0402_8003, &hex("02 19 75 1c 03 e6 c1 ff"), now);
        assert_eq!(dec.fresh_packs(now, Duration::from_secs(10)), vec![3]);
    }

    /// Boucle d'une carte : environ 357 trames/s du même identifiant → signalée une fois par minute.
    #[test]
    fn storm_reported_once_per_minute() {
        let t0 = Instant::now();
        let mut w = StormWatch::new(t0);
        let mut reports = Vec::new();
        for i in 0..(3 * 400u32) {
            let t = t0 + Duration::from_micros(u64::from(i) * 2_500);
            if let Some(r) = w.observe(0x1680_0280, t) {
                reports.push(r);
            }
            assert_eq!(w.observe(0x0402_8001, t), None, "trames temps réel ignorées");
        }
        assert_eq!(reports.len(), 1, "un seul signalement par minute");
        assert_eq!(reports[0].0, 0x1680_0280);
        assert!(reports[0].1 > STORM_FRAMES_PER_S);
        // Débit normal (écran : une requête toutes les 20 ms) : rien à signaler.
        let mut calm = StormWatch::new(t0);
        assert!((0..200u64).all(|i| calm.observe(0x16B0_0280, t0 + Duration::from_millis(i * 20)).is_none()));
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
