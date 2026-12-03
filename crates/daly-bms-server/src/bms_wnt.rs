//! Lecture des BMS Daly par la chaîne RS485 des cartes parallèles DL-WNT (Modbus RTU).
//!
//! Câblage (03/12/2026) : Pi5 → WNT-1 port 1, WNT-1 port 2 → WNT-2 port 1, WNT-2 port 2 →
//! WNT-3 port 1 ; aucune liaison CAN. Chaque carte répond sur son port RS485 à l'adresse
//! Modbus `0x80 + DIP`, avec l'adresse de réponse `0x50 + DIP` (comme le mode parallèle de
//! BMSTool). Les BMS restent au board number 1 : la carte n'interroge que celui-là.
//!
//! La carte DIP 1 diffuse aussi d'elle-même, environ toutes les 0,6 s, ses 127 registres
//! temps réel (45 % de la ligne, constaté le 03/12/2026). Le Pi5 :
//! - capte ces diffusions, sans rien émettre ;
//! - interroge les autres packs juste après la fin d'une diffusion, par demi-blocs
//!   (64 + 63 registres) qui tiennent dans le silence qui suit ;
//! - convertit chaque bloc complet en trames équivalentes à celles du bus CAN
//!   (`docs/protocole-can-dl-wnt.md` §2) et les passe à [`CanDecoder::handle`] : snapshots,
//!   alarmes, publication vers Victron et écran « Surveillance » restent ceux du module CAN.
//!
//! Registres temps réel (BMSTool `ModbusRegisterMap`, `CheckModbusRead0x00to0x7EData`) :
//! 0–47 cellules (mV), 48–55 sondes (°C + 40), 56 tension (0,1 V), 57 courant
//! (−30000, 0,1 A), 58 SOC (0,1 %), 59 vie, 60 nb cellules, 61 nb sondes, 62–66 cellule
//! max/n°/min/n°/écart, 67–71 température max/n°/min/n°/écart, 72 état, 73 chargeur,
//! 74 charge, 75 capacité restante (0,1 Ah), 76 cycles, 77 équilibrage, 78 courant
//! d'équilibrage, 79–81 cellules en équilibrage, 82–86 MOS (charge, décharge, précharge,
//! chauffage, ventilateur), 88 puissance, 89 énergie, 90 température MOS, 91 carte,
//! 92 chauffage, 93 courant de chauffage, 95 limitation, 96 courant de limitation,
//! 97–99 horloge, 101 DO (octet fort) / DI (octet faible), 109–115 les 14 octets d'alarme
//! (octet faible d'abord), 120 PWM, 124 sonde de limitation.
//!
//! Paramètres (page « Paramétrages BMS ») : la carte relaie aussi les registres de
//! configuration de son BMS (0x100 à 0x22F, carte des champs dans `bms_can_catalog`). Les
//! lectures et écritures demandées par [`WntParams`] passent par une file servie en priorité
//! dans les mêmes silences de ligne que le relevé temps réel. Écritures comme BMSTool : FC06
//! au registre lu, ou FC16 sans octet de longueur (format Daly) pour plusieurs registres.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};

use crate::bms_can::CanDecoder;
use crate::bms_can_catalog as catalog;
use crate::bms_can_params::{clock_from_reply, ClockWrite, ParamValue};

/// Nombre de registres du bloc temps réel (0x00 à 0x7E).
pub const REG_COUNT: usize = 127;
/// Adresse Modbus d'une carte = `REQUEST_BASE + DIP`.
const REQUEST_BASE: u8 = 0x80;
/// Adresse des réponses = `REPLY_BASE + DIP`.
const REPLY_BASE: u8 = 0x50;
/// Demi-blocs interrogés (premier registre, nombre) : 133 et 131 octets, soit environ
/// 140 ms à 9600 bit/s, ce qui tient dans le silence d'environ 330 ms entre deux
/// diffusions de la carte 1.
const HALVES: [(u16, u16); 2] = [(0x00, 64), (0x40, 63)];
/// Silence de ligne avant d'émettre. Le CH340 livre les octets par paquets USB de 32, soit
/// un paquet toutes les 33 ms environ à 9600 bit/s (constaté le 03/12/2026) : un silence
/// plus court peut être un simple intervalle entre deux paquets d'une même trame.
const LINE_IDLE: Duration = Duration::from_millis(50);
/// Sans nouvel octet pendant ce délai, un début de trame incomplet est abandonné.
const PARTIAL_STALE: Duration = Duration::from_millis(150);
/// Après la fin d'une diffusion, fenêtre dans laquelle une requête peut partir.
const AFTER_BROADCAST: Duration = Duration::from_millis(150);
/// Sans diffusion depuis ce délai, la ligne est considérée libre.
const BROADCAST_FRESH: Duration = Duration::from_secs(2);
/// Attente d'une réponse.
const REPLY_TIMEOUT: Duration = Duration::from_millis(400);
/// Intervalle minimal entre deux relevés complets d'un même pack interrogé.
const PACK_REFRESH: Duration = Duration::from_millis(1500);
/// Âge maximal d'un demi-bloc pour reconstituer un bloc complet.
const HALF_MAX_AGE: Duration = Duration::from_secs(10);
/// Intervalle des statistiques dans le journal.
const STATS_EVERY: Duration = Duration::from_secs(600);
/// Écoute seule à l'ouverture du port, plus longue qu'une période de diffusion (≈ 0,6 s),
/// pour repérer une carte qui diffuse avant d'émettre la première requête.
const LISTEN_FIRST: Duration = Duration::from_secs(1);
/// Registres par lecture de paramètres : 133 octets de réponse au plus, comme un demi-bloc.
pub const MAX_READ: u16 = 64;
/// Tentatives d'une lecture de paramètres (réponse altérée ou absente).
const READ_ATTEMPTS: u32 = 3;
/// Attente de l'accusé d'une écriture (une seule tentative : jamais de réémission automatique).
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
/// Délai maximal d'une opération demandée, attente dans la file comprise.
const JOB_DEADLINE: Duration = Duration::from_secs(15);
/// Écart toléré entre l'horloge relue et l'heure attendue.
const CLOCK_TOLERANCE_S: i64 = 5;
/// Registres de l'horloge du BMS (année − 2000 | mois, jour | heure, minute | seconde).
const CLOCK_REG: u16 = 0x123;

const FRAME_TYPE_DATA: u32 = 0x04;
const MASTER_ADDR: u32 = 0x80;

// =============================================================================
// Modbus RTU
// =============================================================================

/// CRC Modbus (polynôme 0xA001, valeur initiale 0xFFFF), octet faible transmis en premier.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 };
        }
    }
    crc
}

/// Requête FC03 (lecture de registres) vers la carte DIP `pack`.
pub fn read_request(pack: u8, start: u16, count: u16) -> [u8; 8] {
    let [sh, sl] = start.to_be_bytes();
    let [ch, cl] = count.to_be_bytes();
    let body = [REQUEST_BASE + pack, 0x03, sh, sl, ch, cl];
    let [lo, hi] = crc16(&body).to_le_bytes();
    [body[0], body[1], body[2], body[3], body[4], body[5], lo, hi]
}

/// Ajoute le CRC (octet faible d'abord).
fn with_crc(mut body: Vec<u8>) -> Vec<u8> {
    let crc = crc16(&body).to_le_bytes();
    body.extend_from_slice(&crc);
    body
}

/// Requête FC06 (écriture d'un registre) vers la carte DIP `pack`.
pub fn write_single_request(pack: u8, reg: u16, value: u16) -> Vec<u8> {
    let [rh, rl] = reg.to_be_bytes();
    let [vh, vl] = value.to_be_bytes();
    with_crc(vec![REQUEST_BASE + pack, 0x06, rh, rl, vh, vl])
}

/// Requête FC16 au format de BMSTool (`SendModbusData_Func0x10`) : adresse, 0x10, premier
/// registre, nombre de registres, puis les données SANS l'octet de longueur de la norme
/// Modbus, et le CRC. L'accusé attendu est l'écho des six premiers octets.
pub fn write_multi_request(pack: u8, start: u16, values: &[u16]) -> Vec<u8> {
    let mut f = vec![REQUEST_BASE + pack, 0x10];
    f.extend_from_slice(&start.to_be_bytes());
    f.extend_from_slice(&u16::try_from(values.len()).unwrap_or(u16::MAX).to_be_bytes());
    for v in values {
        f.extend_from_slice(&v.to_be_bytes());
    }
    with_crc(f)
}

/// Réponse FC03 valide trouvée dans le flux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// Numéro de pack (DIP de la carte).
    pub pack: u8,
    pub regs: Vec<u16>,
}

/// Trame reçue sur la chaîne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// Réponse FC03 (adresses 0x51 à 0x5F).
    Registers(Reply),
    /// Accusé d'écriture : écho FC06 (registre, valeur) ou FC16 (premier registre, nombre).
    WriteAck { pack: u8, addr: u8, func: u8, reg: u16, value: u16 },
    /// Exception Modbus : fonction demandée | 0x80, code.
    Exception { pack: u8, func: u8, code: u8 },
}

/// Pack d'un accusé ou d'une exception, d'après son adresse (0x50 + N ou 0x80 + N).
///
/// Pour une écriture, cette adresse ne désigne PAS le pack écrit : relevé du 03/12/2026,
/// l'accusé d'une écriture à la carte 2 (`82 06 …`, `82 10 …`) vient de 0x51, comme pour
/// la carte 1 (les 3 BMS ont le board number 1). L'accusé d'une écriture est donc reconnu
/// à sa fonction, son registre et sa valeur (voir `Op::result`).
fn ack_pack(addr: u8) -> Option<u8> {
    match addr {
        0x51..=0x5F => Some(addr - REPLY_BASE),
        0x81..=0x8F => Some(addr - REQUEST_BASE),
        _ => None,
    }
}

/// Extrait du tampon les trames valides : réponses FC03, accusés FC06/FC16, exceptions. Les
/// octets traités sont retirés ; un début de trame incomplet reste dans le tampon. Renvoie
/// aussi le nombre d'octets écartés (collision, bruit).
pub fn extract_frames(buf: &mut Vec<u8>) -> (Vec<Incoming>, usize) {
    let mut frames = Vec::new();
    let mut skipped = 0;
    let mut i = 0;
    while i + 3 <= buf.len() {
        let (addr, func, n) = (buf[i], buf[i + 1], usize::from(buf[i + 2]));
        let total = match func {
            0x03 if (REPLY_BASE + 1..=REPLY_BASE + 0x0F).contains(&addr) && n % 2 == 0 && n > 0 => Some(5 + n),
            0x06 | 0x10 if ack_pack(addr).is_some() => Some(8),
            0x83 | 0x86 | 0x90 if ack_pack(addr).is_some() => Some(5),
            _ => None,
        };
        let Some(total) = total else {
            i += 1;
            skipped += 1;
            continue;
        };
        if i + total > buf.len() {
            break; // trame peut-être incomplète : attendre la suite
        }
        let frame = &buf[i..i + total];
        if crc16(&frame[..total - 2]) != u16::from_le_bytes([frame[total - 2], frame[total - 1]]) {
            i += 1;
            skipped += 1;
            continue;
        }
        let word = |k: usize| u16::from_be_bytes([frame[k], frame[k + 1]]);
        let pack = ack_pack(addr).unwrap_or_default();
        frames.push(match func {
            0x03 => Incoming::Registers(Reply {
                pack: addr - REPLY_BASE,
                regs: frame[3..3 + n].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect(),
            }),
            0x06 | 0x10 => Incoming::WriteAck { pack, addr, func, reg: word(2), value: word(4) },
            _ => Incoming::Exception { pack, func, code: frame[2] },
        });
        i += total;
    }
    buf.drain(..i);
    (frames, skipped)
}

// =============================================================================
// Conversion registres → trames au format CAN
// =============================================================================

fn can_id(mm: u8, pack: u8) -> u32 {
    (FRAME_TYPE_DATA << 24) | (u32::from(mm) << 16) | (MASTER_ADDR << 8) | u32::from(pack)
}

/// Octet bas d'un registre ; 0xFF (absent) s'il dépasse 255.
fn lo(r: u16) -> u8 {
    u8::try_from(r).unwrap_or(0xFF)
}

/// Trames équivalentes aux trames CAN cycliques `0x04 MM 80 PP` d'un pack, construites à
/// partir de ses 127 registres temps réel.
pub fn frames_from_registers(pack: u8, r: &[u16; REG_COUNT]) -> Vec<(u32, [u8; 8])> {
    let be = |v: u16| v.to_be_bytes();
    let mut out = Vec::new();

    let cells = usize::from(r[60]).min(48);
    for f in 0..cells.div_ceil(3) {
        let [a0, a1] = be(r[3 * f]);
        let [b0, b1] = be(r[3 * f + 1]);
        let [c0, c1] = be(r[3 * f + 2]);
        out.push((can_id(0x00, pack), [f as u8 + 1, a0, a1, b0, b1, c0, c1, 0xFF]));
    }
    let sensors = usize::from(r[61]).min(8);
    for f in 0..sensors.div_ceil(7) {
        let mut d = [0xFF; 8];
        d[0] = f as u8 + 1;
        for (k, slot) in d[1..].iter_mut().enumerate() {
            let i = 7 * f + k;
            if i < sensors {
                *slot = lo(r[48 + i]);
            }
        }
        out.push((can_id(0x01, pack), d));
    }
    let [v0, v1] = be(r[56]);
    let [i0, i1] = be(r[57]);
    let [s0, s1] = be(r[58]);
    out.push((can_id(0x02, pack), [v0, v1, i0, i1, s0, s1, lo(r[59]), 0xFF]));
    let [p0, p1] = be(r[88]);
    let [e0, e1] = be(r[89]);
    out.push((can_id(0x03, pack), [p0, p1, e0, e1, lo(r[90]), lo(r[91]), lo(r[92]), lo(r[93])]));
    let [mx0, mx1] = be(r[62]);
    let [mn0, mn1] = be(r[64]);
    let [d0, d1] = be(r[66]);
    out.push((can_id(0x04, pack), [mx0, mx1, lo(r[63]), mn0, mn1, lo(r[65]), d0, d1]));
    out.push((can_id(0x05, pack), [lo(r[67]), lo(r[68]), lo(r[69]), lo(r[70]), lo(r[71]), lo(r[124]), 0xFF, 0xFF]));
    out.push((can_id(0x06, pack), [lo(r[82]), lo(r[83]), lo(r[84]), lo(r[85]), lo(r[86]), 0xFF, 0xFF, 0xFF]));
    let [dout, din] = be(r[101]);
    out.push((can_id(0x07, pack), [lo(r[72]), lo(r[73]), lo(r[74]), dout, din, 0xFF, 0xFF, 0xFF]));
    let [m0, m1, m2, m3] = (u32::from(r[75]) * 100).to_be_bytes();
    let [y0, y1] = be(r[76]);
    out.push((can_id(0x08, pack), [lo(r[60]), lo(r[61]), m0, m1, m2, m3, y0, y1]));
    let [bc0, bc1] = be(r[78]);
    let [b9, b1to8] = be(r[79]);
    let [b25, b17] = be(r[80]);
    out.push((can_id(0x0A, pack), [lo(r[77]), 0xFF, bc0, bc1, b1to8, b9, b17, b25]));
    let [yy, mo] = be(r[97]);
    let [dd, hh] = be(r[98]);
    let [mi, ss] = be(r[99]);
    out.push((can_id(0x0C, pack), [yy, mo, dd, hh, mi, ss, 0xFF, 0xFF]));
    let [l0, l1] = be(r[96]);
    let [w0, w1] = be(r[120]);
    // SOH absent du bloc temps réel : 0xFFFF = « non fourni ».
    out.push((can_id(0x0D, pack), [lo(r[95]), l0, l1, 0xFF, 0xFF, w0, w1, 0xFF]));
    let mut alarms = [0u8; 14];
    for (k, reg) in r[109..=115].iter().enumerate() {
        let [hi, low] = reg.to_be_bytes();
        alarms[2 * k] = low;
        alarms[2 * k + 1] = hi;
    }
    for (n, chunk) in alarms.chunks_exact(7).enumerate() {
        let mut d = [0u8; 8];
        d[0] = n as u8 + 1;
        d[1..].copy_from_slice(chunk);
        out.push((can_id(0x0E, pack), d));
    }
    out
}

// =============================================================================
// Ordonnancement
// =============================================================================

#[derive(Debug)]
struct PackCache {
    regs: [u16; REG_COUNT],
    half_at: [Option<Instant>; 2],
    /// Dernier bloc complet diffusé spontanément par la carte.
    broadcast_at: Option<Instant>,
    /// Dernier bloc complet transmis au décodeur.
    fed_at: Option<Instant>,
    next_half: usize,
}

impl Default for PackCache {
    fn default() -> Self {
        Self { regs: [0; REG_COUNT], half_at: [None; 2], broadcast_at: None, fed_at: None, next_half: 0 }
    }
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    pack: u8,
    half: usize,
    sent_at: Instant,
}

#[derive(Debug, Default)]
struct Stats {
    broadcasts: u64,
    replies: u64,
    timeouts: u64,
    skipped_bytes: u64,
    jobs: u64,
    job_timeouts: u64,
    empty_blocks: u64,
}

/// Opération demandée par la page « Paramétrages BMS ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Lecture FC03 (`count` ≤ [`MAX_READ`]).
    Read { start: u16, count: u16 },
    /// Écriture : FC06 pour un registre, FC16 au format BMSTool pour plusieurs.
    Write { start: u16, values: Vec<u16> },
}

impl Op {
    fn func(&self) -> u8 {
        match self {
            Self::Read { .. } => 0x03,
            Self::Write { values, .. } if values.len() == 1 => 0x06,
            Self::Write { .. } => 0x10,
        }
    }

    fn request(&self, pack: u8) -> Vec<u8> {
        match self {
            Self::Read { start, count } => read_request(pack, *start, *count).to_vec(),
            Self::Write { start, values } if values.len() == 1 => write_single_request(pack, *start, values[0]),
            Self::Write { start, values } => write_multi_request(pack, *start, values),
        }
    }

    /// Tentatives : une seule pour une écriture (jamais réémise automatiquement).
    fn attempts(&self) -> u32 {
        match self {
            Self::Read { .. } => READ_ATTEMPTS,
            Self::Write { .. } => 1,
        }
    }

    fn timeout(&self) -> Duration {
        match self {
            Self::Read { .. } => REPLY_TIMEOUT,
            Self::Write { .. } => WRITE_TIMEOUT,
        }
    }

    /// Résultat si `frame` répond à cette opération envoyée au pack `pack`.
    ///
    /// Lecture : réponse de 0x50 + pack. Écriture : accusé ou exception de n'importe quelle
    /// adresse de carte (l'accusé vient de 0x51 quel que soit le pack, voir `ack_pack`),
    /// reconnu à sa fonction et à son registre ; une seule requête est en cours sur la ligne.
    fn result(&self, pack: u8, frame: &Incoming) -> Option<OpResult> {
        match (self, frame) {
            (Self::Read { count, .. }, Incoming::Registers(r)) if r.pack == pack && r.regs.len() == usize::from(*count) => {
                Some(OpResult::Registers(r.regs.clone()))
            }
            (Self::Write { start, values }, Incoming::WriteAck { addr, func, reg, value, .. })
                if *func == self.func() && reg == start =>
            {
                let expected = if values.len() == 1 { values[0] } else { u16::try_from(values.len()).unwrap_or(u16::MAX) };
                Some(OpResult::Ack { addr: *addr, echoed: *value == expected })
            }
            (Self::Write { .. }, Incoming::Exception { func, code, .. }) if *func == self.func() | 0x80 => {
                Some(OpResult::Exception(*code))
            }
            (Self::Read { .. }, Incoming::Exception { pack: p, func, code }) if *p == pack && *func == self.func() | 0x80 => {
                Some(OpResult::Exception(*code))
            }
            _ => None,
        }
    }
}

/// Résultat d'une opération.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpResult {
    /// Registres lus.
    Registers(Vec<u16>),
    /// Accusé d'écriture : adresse de l'accusé ; écho conforme (valeur FC06, nombre FC16).
    Ack { addr: u8, echoed: bool },
    /// Exception Modbus (code).
    Exception(u8),
}

/// Opération en file, avec le canal de son résultat.
#[derive(Debug)]
pub struct Job {
    pub pack: u8,
    pub op: Op,
    pub done: oneshot::Sender<Result<OpResult, String>>,
}

#[derive(Debug)]
struct ActiveJob {
    job: Job,
    /// Émission de la tentative en cours (None : à émettre dès que la ligne le permet).
    sent_at: Option<Instant>,
    attempts: u32,
}

struct Scheduler {
    packs: Vec<u8>,
    cache: BTreeMap<u8, PackCache>,
    pending: Option<Pending>,
    /// Opérations demandées, servies avant le relevé cyclique.
    jobs: VecDeque<Job>,
    active: Option<ActiveJob>,
    last_byte_at: Option<Instant>,
    last_broadcast_end: Option<Instant>,
    next_pack: usize,
    stats: Stats,
    seen: BTreeMap<u8, bool>,
}

impl Scheduler {
    fn new(packs: Vec<u8>) -> Self {
        let cache = packs.iter().map(|&p| (p, PackCache::default())).collect();
        Self {
            packs,
            cache,
            pending: None,
            jobs: VecDeque::new(),
            active: None,
            last_byte_at: None,
            last_broadcast_end: None,
            next_pack: 0,
            stats: Stats::default(),
            seen: BTreeMap::new(),
        }
    }

    /// Traite une trame : d'abord la réponse à l'opération en cours, sinon le relevé
    /// temps réel. Renvoie le bloc complet à transmettre au décodeur.
    fn on_frame(&mut self, frame: Incoming, now: Instant) -> Option<(u8, [u16; REG_COUNT])> {
        let result = self
            .active
            .as_ref()
            .filter(|a| a.sent_at.is_some())
            .and_then(|a| a.job.op.result(a.job.pack, &frame));
        if let Some(result) = result {
            if let Some(a) = self.active.take() {
                self.stats.jobs += 1;
                let _ = a.job.done.send(Ok(result));
            }
            return None;
        }
        match frame {
            Incoming::Registers(reply) => self.on_reply(reply, now),
            Incoming::WriteAck { .. } | Incoming::Exception { .. } => None,
        }
    }

    /// Opération en cours : `true` si elle attend encore sa réponse (rien d'autre ne part).
    /// Une tentative sans réponse est réémise (lectures) ou l'opération échoue.
    fn active_job_waiting(&mut self, now: Instant) -> bool {
        let Some(a) = self.active.as_mut() else { return false };
        if a.job.done.is_closed() {
            self.active = None; // l'appelant a abandonné
            return false;
        }
        let Some(sent) = a.sent_at else { return false };
        if now.duration_since(sent) < a.job.op.timeout() {
            return true;
        }
        self.stats.job_timeouts += 1;
        a.sent_at = None;
        if a.attempts >= a.job.op.attempts() {
            if let Some(a) = self.active.take() {
                let msg = format!("pas de réponse de la carte {} ({} essai(s))", a.job.pack, a.attempts);
                let _ = a.job.done.send(Err(msg));
            }
        }
        false
    }

    /// Traite une réponse ; renvoie le bloc complet à transmettre au décodeur.
    fn on_reply(&mut self, reply: Reply, now: Instant) -> Option<(u8, [u16; REG_COUNT])> {
        let pending = self.pending.filter(|p| p.pack == reply.pack);
        let cache = self.cache.get_mut(&reply.pack)?;
        if reply.regs.len() == REG_COUNT {
            // Bloc complet : toujours une diffusion spontanée (seuls des demi-blocs sont demandés).
            cache.broadcast_at = Some(now);
            self.last_broadcast_end = Some(now);
            self.stats.broadcasts += 1;
            cache.regs.copy_from_slice(&reply.regs);
            cache.fed_at = Some(now);
            return Some((reply.pack, cache.regs));
        }
        let p = pending?;
        let (start, count) = HALVES[p.half];
        if reply.regs.len() != usize::from(count) {
            return None;
        }
        self.pending = None;
        self.stats.replies += 1;
        let start = usize::from(start);
        cache.regs[start..start + reply.regs.len()].copy_from_slice(&reply.regs);
        cache.half_at[p.half] = Some(now);
        let complete = cache.half_at.iter().all(|t| t.is_some_and(|t| now.duration_since(t) <= HALF_MAX_AGE));
        if complete && p.half == HALVES.len() - 1 {
            cache.fed_at = Some(now);
            return Some((reply.pack, cache.regs));
        }
        None
    }

    /// Prochaine requête à envoyer maintenant, s'il y en a une.
    fn next_request(&mut self, now: Instant) -> Option<Vec<u8>> {
        if let Some(p) = self.pending {
            if now.duration_since(p.sent_at) < REPLY_TIMEOUT {
                return None;
            }
            self.pending = None;
            self.stats.timeouts += 1;
            if let Some(c) = self.cache.get_mut(&p.pack) {
                c.next_half = 0;
            }
        }
        if self.active_job_waiting(now) {
            return None;
        }
        // Ligne silencieuse depuis au moins LINE_IDLE.
        if self.last_byte_at.is_some_and(|t| now.duration_since(t) < LINE_IDLE) {
            return None;
        }
        // Une carte diffuse : ne parler que juste après la fin d'une diffusion.
        let broadcasting = self.cache.values().any(|c| c.broadcast_at.is_some_and(|t| now.duration_since(t) < BROADCAST_FRESH));
        if broadcasting && self.last_broadcast_end.is_none_or(|t| now.duration_since(t) > AFTER_BROADCAST) {
            return None;
        }
        // Opérations demandées d'abord.
        while self.active.is_none() {
            let Some(job) = self.jobs.pop_front() else { break };
            if !job.done.is_closed() {
                self.active = Some(ActiveJob { job, sent_at: None, attempts: 0 });
            }
        }
        if let Some(a) = self.active.as_mut() {
            a.sent_at = Some(now);
            a.attempts += 1;
            self.last_broadcast_end = None;
            return Some(a.job.op.request(a.job.pack));
        }
        for k in 0..self.packs.len() {
            let idx = (self.next_pack + k) % self.packs.len();
            let pack = self.packs[idx];
            let cache = self.cache.get_mut(&pack)?;
            if cache.broadcast_at.is_some_and(|t| now.duration_since(t) < BROADCAST_FRESH) {
                continue; // ce pack diffuse lui-même
            }
            let mid_block = cache.next_half > 0;
            if !mid_block && cache.fed_at.is_some_and(|t| now.duration_since(t) < PACK_REFRESH) {
                continue;
            }
            let half = cache.next_half;
            cache.next_half = (half + 1) % HALVES.len();
            if cache.next_half == 0 {
                self.next_pack = (idx + 1) % self.packs.len();
            }
            self.pending = Some(Pending { pack, half, sent_at: now });
            // Une diffusion ne peut servir qu'une fois.
            self.last_broadcast_end = None;
            let (start, count) = HALVES[half];
            return Some(read_request(pack, start, count).to_vec());
        }
        None
    }
}

/// Un début de trame resté dans le tampon est-il abandonné (aucun octet depuis
/// [`PARTIAL_STALE`]) ?
fn partial_is_stale(last_byte_at: Option<Instant>, now: Instant) -> bool {
    last_byte_at.is_some_and(|t| now.duration_since(t) >= PARTIAL_STALE)
}

/// Extrait les réponses complètes du tampon et abandonne un reste incomplet resté sans suite.
/// Renvoie les réponses et le nombre d'octets écartés.
fn ingest(buf: &mut Vec<u8>, last_byte_at: Option<Instant>, now: Instant) -> (Vec<Incoming>, u64) {
    let (frames, skipped) = extract_frames(buf);
    let mut skipped = skipped as u64;
    if !buf.is_empty() && partial_is_stale(last_byte_at, now) {
        skipped += buf.len() as u64;
        buf.clear();
    }
    (frames, skipped)
}

/// Lit les packs `packs` (numéros DIP) sur la chaîne RS485 `port`, alimente `decoder` et
/// sert les opérations reçues sur `jobs` (voir [`WntParams`]). Ne se termine jamais : un
/// port absent ou en erreur est rouvert toutes les 5 s.
pub async fn run(
    port: String,
    baud: u32,
    packs: Vec<u8>,
    decoder: Arc<Mutex<CanDecoder>>,
    mut jobs: mpsc::UnboundedReceiver<Job>,
) {
    use tokio_serial::SerialPortBuilderExt;

    let mut last_err = String::new();
    loop {
        let opened = tokio_serial::new(&port, baud)
            .data_bits(tokio_serial::DataBits::Eight)
            .stop_bits(tokio_serial::StopBits::One)
            .parity(tokio_serial::Parity::None)
            .flow_control(tokio_serial::FlowControl::None)
            .open_native_async();
        match opened {
            Ok(stream) => {
                info!(port = %port, baud, packs = ?packs, "RS485 WNT : port ouvert (Modbus, adresses 0x80 + DIP)");
                last_err.clear();
                if let Err(e) = serve(stream, &packs, &decoder, &mut jobs).await {
                    warn!(port = %port, error = %e, "RS485 WNT : erreur du port — réouverture dans 5 s");
                }
            }
            Err(e) => {
                let msg = e.to_string();
                if msg != last_err {
                    warn!(port = %port, error = %msg, "RS485 WNT : port indisponible — nouvel essai toutes les 5 s");
                    last_err = msg;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        // Port fermé : les opérations en attente échouent tout de suite.
        while let Ok(job) = jobs.try_recv() {
            let _ = job.done.send(Err(format!("port RS485 {port} indisponible")));
        }
    }
}

async fn serve(
    mut stream: tokio_serial::SerialStream,
    packs: &[u8],
    decoder: &Mutex<CanDecoder>,
    jobs: &mut mpsc::UnboundedReceiver<Job>,
) -> std::io::Result<()> {
    let mut sched = Scheduler::new(packs.to_vec());
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut tmp = [0u8; 512];
    let mut stats_at = Instant::now();
    let listen_until = Instant::now() + LISTEN_FIRST;
    // Packs dont la carte renvoie un bloc vide, depuis quand.
    let mut empty_since: BTreeMap<u8, Instant> = BTreeMap::new();
    loop {
        match tokio::time::timeout(Duration::from_millis(5), stream.read(&mut tmp)).await {
            Ok(Ok(0)) => return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "port fermé")),
            Ok(Ok(n)) => {
                buf.extend_from_slice(&tmp[..n]);
                sched.last_byte_at = Some(Instant::now());
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => {}
        }
        while let Ok(job) = jobs.try_recv() {
            sched.jobs.push_back(job);
        }
        let now = Instant::now();
        let (frames, skipped) = ingest(&mut buf, sched.last_byte_at, now);
        sched.stats.skipped_bytes += skipped;
        for frame in frames {
            let replied = match &frame {
                Incoming::Registers(r) => Some(r.pack),
                _ => None,
            };
            if let Some((pack, regs)) = sched.on_frame(frame, now) {
                // Bloc vide : la carte n'a pas de données de son BMS (rechargement de ses
                // paramètres, liaison perdue) — rien n'est transmis, le pack vieillit.
                if is_empty_image(&regs) {
                    sched.stats.empty_blocks += 1;
                    empty_since.entry(pack).or_insert_with(|| {
                        warn!(pack, "RS485 WNT : la carte renvoie un bloc temps réel vide (0 cellule) — ignoré");
                        now
                    });
                    continue;
                }
                if let Some(t) = empty_since.remove(&pack) {
                    info!(pack, after_s = now.duration_since(t).as_secs(), "RS485 WNT : bloc temps réel de nouveau complet");
                }
                if sched.seen.insert(pack, true).is_none() {
                    info!(pack, voltage = f32::from(regs[56]) / 10.0, soc = f32::from(regs[58]) / 10.0,
                        "RS485 WNT : premier relevé complet du pack");
                }
                let mut dec = decoder.lock().unwrap_or_else(|e| e.into_inner());
                for (id, data) in frames_from_registers(pack, &regs) {
                    dec.handle(id, &data, now);
                }
            } else if let Some(pack) = replied.filter(|p| !sched.cache.contains_key(p)) {
                sched.seen.entry(pack).or_insert_with(|| {
                    warn!(pack, "RS485 WNT : réponse d'une carte sans entrée [[bms]] — ignorée");
                    false
                });
            }
        }
        let now = Instant::now();
        if now >= listen_until {
            if let Some(req) = sched.next_request(now) {
                stream.write_all(&req).await?;
                stream.flush().await?;
            }
        }
        if stats_at.elapsed() >= STATS_EVERY {
            let s = &sched.stats;
            info!(broadcasts = s.broadcasts, replies = s.replies, timeouts = s.timeouts, skipped_bytes = s.skipped_bytes,
                jobs = s.jobs, job_timeouts = s.job_timeouts, empty_blocks = s.empty_blocks,
                "RS485 WNT : statistiques des 10 dernières minutes");
            sched.stats = Stats::default();
            stats_at = Instant::now();
        }
    }
}

// =============================================================================
// Paramètres (page « Paramétrages BMS »)
// =============================================================================

/// Zones de paramètres lues en bloc (≤ [`MAX_READ`] registres), chacune avec des valeurs
/// connues non nulles : une réponse entièrement nulle signale une carte qui n'a pas (encore)
/// les paramètres de son BMS.
///
/// Constaté le 03/12/2026 : la première lecture de paramètres après environ une minute sans
/// lecture fait recharger à la carte les paramètres de son BMS, pendant 35 à 45 s. Pendant ce
/// temps la carte 1 renvoie des zones nulles et un bloc temps réel vide, la carte 2 ne répond
/// plus ; la carte 3 n'est pas affectée. Les lectures suivantes ne perturbent rien. D'où une
/// lecture groupée, gardée en mémoire, et des zones nulles relues plutôt qu'affichées.
pub const PARAM_CHUNKS: [(u16, u16); 6] = [(0x100, 64), (0x140, 56), (0x178, 64), (0x1B8, 40), (0x1E0, 32), (0x220, 12)];
/// Registres lus à part, une fois les zones complètes (carte prête) : leur valeur peut être
/// nulle (apprentissage de capacité à OFF, 0x20F) et une carte peut ne pas les servir —
/// seul le champ concerné reste alors sans valeur.
pub const EXTRA_PARAM_CHUNKS: [(u16, u16); 1] = [(0x20F, 1)];
/// Durée pendant laquelle les écrans se servent des paramètres lus, sans rien émettre.
const PARAM_CACHE_TTL: Duration = Duration::from_secs(600);
/// Attente maximale de paramètres complets (rechargement par la carte compris).
const PARAM_READ_DEADLINE: Duration = Duration::from_secs(75);
/// Intervalle entre deux essais d'une zone nulle ou sans réponse.
const NOT_READY_RETRY: Duration = Duration::from_secs(3);
/// Relecture après une écriture : intervalle et durée maximale.
const READBACK_EVERY: Duration = Duration::from_secs(2);
const READBACK_FOR: Duration = Duration::from_secs(60);
/// Attente maximale d'une carte qui recharge les données de son BMS, avant une commande ou
/// une mise à l'heure.
const READY_DEADLINE: Duration = Duration::from_secs(60);

/// Zone de [`PARAM_CHUNKS`] ou de [`EXTRA_PARAM_CHUNKS`] contenant les registres
/// `start .. start + count`.
fn chunk_of(start: u16, count: u16) -> Option<(u16, u16)> {
    PARAM_CHUNKS
        .iter()
        .chain(EXTRA_PARAM_CHUNKS.iter())
        .copied()
        .find(|&(s, n)| start >= s && start + count <= s + n)
}

/// Bloc temps réel vide (0 cellule) : la carte n'a pas de données de son BMS.
pub fn is_empty_image(regs: &[u16; REG_COUNT]) -> bool {
    regs[60] == 0
}

/// Paramètres lus pour un pack.
#[derive(Debug, Clone)]
struct ParamSet {
    regs: BTreeMap<u16, u16>,
    read_at: Instant,
}

/// Valeur d'un champ à partir des registres lus.
fn value_of(field: &catalog::Field, regs: &BTreeMap<u16, u16>) -> Option<ParamValue> {
    let (start, n) = field.modbus?;
    let values: Option<Vec<u16>> = (start..start + n).map(|r| regs.get(&r).copied()).collect();
    catalog::decode_registers(field, &values?)
}

/// Horloge à partir des registres 0x123 à 0x125.
fn clock_of(regs: &[u16]) -> Option<chrono::NaiveDateTime> {
    let b: [u8; 6] = regs.iter().flat_map(|r| r.to_be_bytes()).collect::<Vec<u8>>().try_into().ok()?;
    clock_from_reply(&[b[0], b[1], b[2], b[3], b[4], b[5], 0, 0])
}

/// Client des paramètres par la chaîne RS485 des cartes : lectures et écritures Modbus,
/// servies par la boucle [`run`] entre deux relevés temps réel.
pub struct WntParams {
    jobs: mpsc::UnboundedSender<Job>,
    /// Paramètres lus, par pack ; le verrou sérialise aussi les lectures complètes.
    params: tokio::sync::Mutex<BTreeMap<u8, ParamSet>>,
}

impl WntParams {
    /// Client et file à passer à [`run`].
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<Job>) {
        let (jobs, rx) = mpsc::unbounded_channel();
        (Self { jobs, params: tokio::sync::Mutex::new(BTreeMap::new()) }, rx)
    }

    async fn submit(&self, pack: u8, op: Op) -> Result<OpResult, String> {
        let (done, rx) = oneshot::channel();
        self.jobs
            .send(Job { pack, op, done })
            .map_err(|_| "lecture RS485 des cartes arrêtée".to_string())?;
        match tokio::time::timeout(JOB_DEADLINE, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("opération interrompue (port RS485 rouvert)".into()),
            Err(_) => Err(format!("pas de résultat en {} s", JOB_DEADLINE.as_secs())),
        }
    }

    /// Lit `count` registres (≤ [`MAX_READ`]) à partir de `start` (FC03).
    pub async fn read_registers(&self, pack: u8, start: u16, count: u16) -> Result<Vec<u16>, String> {
        if count == 0 || count > MAX_READ {
            return Err(format!("lecture de {count} registres refusée (1 à {MAX_READ})"));
        }
        match self.submit(pack, Op::Read { start, count }).await? {
            OpResult::Registers(regs) => Ok(regs),
            OpResult::Exception(code) => Err(format!("exception Modbus 0x{code:02X}")),
            OpResult::Ack { .. } => Err("réponse inattendue".into()),
        }
    }

    /// Lit des zones de paramètres ; une zone nulle ou sans réponse est relue toutes les 3 s
    /// jusqu'à `deadline` (un seul passage si l'échéance est déjà proche). Renvoie les
    /// registres lus et les zones restées manquantes.
    async fn read_chunks(&self, pack: u8, chunks: &[(u16, u16)], deadline: Instant) -> (BTreeMap<u16, u16>, Vec<(u16, u16)>) {
        let mut regs = BTreeMap::new();
        let mut todo = chunks.to_vec();
        let mut waiting_logged = false;
        loop {
            let mut missing = Vec::new();
            for (start, count) in todo {
                match self.read_registers(pack, start, count).await {
                    Ok(values) if values.iter().any(|&v| v != 0) => regs.extend((start..).zip(values)),
                    _ => missing.push((start, count)),
                }
            }
            if missing.is_empty() || Instant::now() + NOT_READY_RETRY >= deadline {
                return (regs, missing);
            }
            if !waiting_logged {
                info!(pack, missing = missing.len(),
                    "RS485 WNT : paramètres pas encore disponibles (zones nulles ou sans réponse) — nouvel essai toutes les 3 s");
                waiting_logged = true;
            }
            tokio::time::sleep(NOT_READY_RETRY).await;
            todo = missing;
        }
    }

    /// Paramètres d'un pack : ceux en mémoire s'ils ont moins de 10 min (sauf `refresh`),
    /// sinon toutes les zones relues. Renvoie les registres, le nombre de zones manquantes
    /// et si la mémoire a servi.
    async fn param_set(&self, pack: u8, refresh: bool) -> Result<(BTreeMap<u16, u16>, usize, bool), String> {
        let mut cache = self.params.lock().await;
        if !refresh {
            if let Some(p) = cache.get(&pack).filter(|p| p.read_at.elapsed() < PARAM_CACHE_TTL) {
                return Ok((p.regs.clone(), 0, true));
            }
        }
        let (mut regs, missing) = self.read_chunks(pack, &PARAM_CHUNKS, Instant::now() + PARAM_READ_DEADLINE).await;
        if missing.is_empty() {
            self.read_extra(pack, &mut regs).await;
        }
        if regs.is_empty() {
            warn!(pack, "RS485 WNT : le pack ne répond pas à la lecture des paramètres");
            return Err(format!(
                "Le pack {pack} ne répond pas aux lectures de paramètres (aucune zone lue en {} s)",
                PARAM_READ_DEADLINE.as_secs()
            ));
        }
        if missing.is_empty() {
            cache.insert(pack, ParamSet { regs: regs.clone(), read_at: Instant::now() });
        } else {
            cache.remove(&pack);
            let zones: Vec<String> = missing.iter().map(|(s, n)| format!("0x{s:03X}+{n}")).collect();
            warn!(pack, zones = %zones.join(" "), "RS485 WNT : paramètres incomplets (zones nulles ou sans réponse)");
        }
        Ok((regs, missing.len(), false))
    }

    /// Lit tous les champs d'un écran (paramètres en mémoire, ou relus si `refresh`).
    pub async fn read_screen(
        &self,
        pack: u8,
        screen: catalog::Screen,
        refresh: bool,
    ) -> Result<catalog::ScreenReading, String> {
        let t0 = Instant::now();
        let (regs, unanswered, cached) = self.param_set(pack, refresh).await?;
        let values = catalog::catalog()
            .iter()
            .filter(|f| f.screen == screen)
            .map(|f| catalog::FieldValue { key: f.key.clone(), value: value_of(f, &regs) })
            .collect();
        let duration_ms = t0.elapsed().as_millis() as u64;
        if !cached {
            info!(pack, screen = ?screen, unanswered, duration_ms, "RS485 WNT : paramètres lus");
        }
        Ok(catalog::ScreenReading { values, unanswered, duration_ms })
    }

    /// Valeur actuelle d'un champ relue sur la carte (sa zone entière) ; erreur si la zone
    /// reste nulle ou sans réponse jusqu'à `deadline`.
    async fn read_field(&self, pack: u8, field: &catalog::Field, deadline: Instant) -> Result<Option<ParamValue>, String> {
        let (start, n) = field
            .modbus
            .ok_or_else(|| format!("« {} » n'a pas de registre Modbus connu", field.label))?;
        let chunk = chunk_of(start, n).ok_or_else(|| format!("« {} » hors des zones de paramètres", field.label))?;
        let (regs, missing) = if EXTRA_PARAM_CHUNKS.contains(&chunk) {
            // Carte prête d'abord (zone principale non nulle) : une valeur nulle est alors réelle.
            let (mut regs, missing) = self.read_chunks(pack, &PARAM_CHUNKS[..1], deadline).await;
            if missing.is_empty() && !self.read_extra(pack, &mut regs).await {
                (regs, vec![chunk])
            } else {
                (regs, missing)
            }
        } else {
            self.read_chunks(pack, &[chunk], deadline).await
        };
        if !missing.is_empty() {
            return Err(format!("Le pack {pack} ne fournit pas la valeur de « {} »", field.label));
        }
        Ok(value_of(field, &regs))
    }

    /// Lit [`EXTRA_PARAM_CHUNKS`] (valeurs nulles acceptées). `false` si l'un d'eux reste
    /// sans réponse.
    async fn read_extra(&self, pack: u8, regs: &mut BTreeMap<u16, u16>) -> bool {
        let mut all = true;
        for (start, count) in EXTRA_PARAM_CHUNKS {
            match self.read_registers(pack, start, count).await {
                Ok(values) => regs.extend((start..).zip(values)),
                Err(e) => {
                    warn!(pack, reg = %format!("0x{start:03X}"), error = %e, "RS485 WNT : registre de paramètre sans réponse");
                    all = false;
                }
            }
        }
        all
    }

    /// Oublie les paramètres en mémoire d'un pack (après une écriture ou une commande).
    async fn forget(&self, pack: u8) {
        self.params.lock().await.remove(&pack);
    }

    /// Écrit des registres. Accusé au format du CAN : `Some(1)` écho conforme, `Some(0)`
    /// exception ou écho différent, `None` sans accusé reconnu.
    async fn write(&self, pack: u8, start: u16, values: Vec<u16>) -> Option<u8> {
        let count = values.len();
        let reg = format!("0x{start:03X}");
        match self.submit(pack, Op::Write { start, values }).await {
            Ok(OpResult::Ack { addr, echoed }) => {
                info!(pack, reg = %reg, count, ack_addr = %format!("0x{addr:02X}"), echoed, "RS485 WNT : accusé d'écriture");
                Some(u8::from(echoed))
            }
            Ok(OpResult::Exception(code)) => {
                warn!(pack, reg = %reg, count, code = %format!("0x{code:02X}"), "RS485 WNT : écriture refusée (exception Modbus)");
                Some(0)
            }
            Ok(OpResult::Registers(_)) => None,
            Err(e) => {
                warn!(pack, reg = %reg, count, error = %e, "RS485 WNT : écriture sans accusé reconnu");
                None
            }
        }
    }

    /// Écrit un champ : lecture de la valeur actuelle (abandon si le pack ne la fournit pas),
    /// écriture, accusé, puis relecture toutes les 2 s jusqu'à concordance (60 s au plus : la
    /// carte peut recharger les paramètres de son BMS).
    /// Vérifié si la valeur relue est la valeur demandée et que l'accusé est conforme — ou,
    /// sans accusé reconnu, si la valeur a effectivement changé.
    pub async fn write_field(
        &self,
        pack: u8,
        field: &catalog::Field,
        input: &catalog::Input,
    ) -> Result<catalog::WriteOutcome, String> {
        let values = catalog::encode_registers(field, input)?;
        let (start, _) = field
            .modbus
            .ok_or_else(|| format!("« {} » n'a pas de registre Modbus connu", field.label))?;
        let before = self
            .read_field(pack, field, Instant::now() + PARAM_READ_DEADLINE)
            .await
            .map_err(|e| format!("{e} — rien n'a été écrit"))?;
        let ack = self.write(pack, start, values).await;
        self.forget(pack).await;
        let mut after = None;
        let mut readback_ok = false;
        let until = Instant::now() + if ack == Some(0) { READBACK_EVERY } else { READBACK_FOR };
        while Instant::now() < until {
            tokio::time::sleep(READBACK_EVERY).await;
            // Un seul passage par relecture : échéance immédiate.
            after = self.read_field(pack, field, Instant::now()).await.ok().flatten();
            if after.as_ref().is_some_and(|a| catalog::matches(field, input, a)) {
                readback_ok = true;
                break;
            }
        }
        let changed = !before.as_ref().is_some_and(|b| catalog::matches(field, input, b));
        let verified = readback_ok && (ack == Some(1) || (ack.is_none() && changed));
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
                ack = ?ack, after = ?outcome.after, "RS485 WNT : ÉCRITURE — paramètre écrit et vérifié par relecture");
        } else {
            warn!(pack, key = %outcome.key, before = ?outcome.before, requested = %outcome.requested,
                ack = ?ack, after = ?outcome.after, "RS485 WNT : ÉCRITURE — paramètre NON vérifié");
        }
        Ok(outcome)
    }

    /// Attend que la carte réponde avec ses paramètres (numéro de carte `0x100` non nul).
    ///
    /// Après une commande ou une écriture, la carte 1 recharge les données de son BMS : elle
    /// se tait ou renvoie des zéros pendant 14 à 45 s (relevé du 03/12/2026). Nouvel essai
    /// toutes les 3 s, [`READY_DEADLINE`] au plus.
    async fn wait_ready(&self, pack: u8) -> Result<(), String> {
        let started = Instant::now();
        let mut logged = false;
        loop {
            let last = match self.read_registers(pack, 0x100, 1).await {
                Ok(r) if r.first().is_some_and(|&v| v != 0) => return Ok(()),
                Ok(_) => "registres à zéro".to_string(),
                Err(e) => e,
            };
            if started.elapsed() + NOT_READY_RETRY > READY_DEADLINE {
                return Err(format!(
                    "Le pack {pack} ne répond pas depuis {} s ({last}) — rien n'a été envoyé",
                    started.elapsed().as_secs()
                ));
            }
            if !logged {
                info!(pack, reason = %last, "RS485 WNT : carte pas prête (rechargement des données du BMS) — attente");
                logged = true;
            }
            tokio::time::sleep(NOT_READY_RETRY).await;
        }
    }

    /// Envoie une commande de l'écran Engineering (FC06, accusé attendu), une fois la carte
    /// prête. La commande n'est jamais réémise.
    pub async fn send_command(&self, pack: u8, cmd: &catalog::Command) -> Result<catalog::CommandOutcome, String> {
        self.wait_ready(pack).await?;
        let (reg, value) = cmd.modbus;
        let ack = self.write(pack, reg, vec![value]).await;
        self.forget(pack).await;
        warn!(pack, command = cmd.key, ack = ?ack, "RS485 WNT : COMMANDE envoyée au BMS");
        Ok(catalog::CommandOutcome { key: cmd.key.to_string(), label: cmd.label.to_string(), ack, confirmed: None })
    }

    async fn read_clock(&self, pack: u8) -> Result<Option<chrono::NaiveDateTime>, String> {
        Ok(clock_of(&self.read_registers(pack, CLOCK_REG, 3).await?))
    }

    /// Met l'horloge du pack à `now` (FC16 au registre 0x123), puis relit toutes les 2 s
    /// (60 s au plus) jusqu'à ±5 s de l'heure attendue.
    pub async fn set_clock(&self, pack: u8, now: chrono::NaiveDateTime) -> Result<ClockWrite, String> {
        let regs = catalog::clock_registers(&now).ok_or_else(|| format!("heure du Pi5 hors plage : {now}"))?;
        self.wait_ready(pack).await?;
        let before = self
            .read_clock(pack)
            .await
            .map_err(|e| format!("Le pack {pack} ne répond pas à la lecture de l'horloge ({e}) — rien n'a été écrit"))?;
        let ack = self.write(pack, CLOCK_REG, regs.to_vec()).await;
        self.forget(pack).await;
        let written_at = Instant::now();
        let mut after = None;
        let mut difference_s = None;
        if ack != Some(0) {
            while written_at.elapsed() < READBACK_FOR {
                tokio::time::sleep(READBACK_EVERY).await;
                after = self.read_clock(pack).await.ok().flatten();
                let expected = now + chrono::Duration::from_std(written_at.elapsed()).unwrap_or_default();
                difference_s = after.map(|a| (a - expected).num_seconds());
                if difference_s.is_some_and(|d| d.abs() <= CLOCK_TOLERANCE_S) {
                    break;
                }
            }
        }
        let verified = ack != Some(0) && difference_s.is_some_and(|d| d.abs() <= CLOCK_TOLERANCE_S);
        let result = ClockWrite {
            pack,
            before: before.map(|t| t.to_string()),
            written: now.to_string(),
            ack,
            after: after.map(|t| t.to_string()),
            difference_s,
            verified,
        };
        if verified {
            info!(pack, before = ?result.before, written = %result.written, ack = ?ack, after = ?result.after,
                "RS485 WNT : ÉCRITURE — horloge du BMS mise à l'heure (vérifiée par relecture)");
        } else {
            warn!(pack, before = ?result.before, written = %result.written, ack = ?ack, after = ?result.after,
                "RS485 WNT : ÉCRITURE — mise à l'heure NON vérifiée");
        }
        Ok(result)
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use daly_bms_core::bus::BmsConfig;

    /// Bloc temps réel du pack 1 (BMS-360) capturé le 03/12/2026 à 09 h 01 (réponse à
    /// `81 03 00 00 00 7f`), identique aux diffusions spontanées de la carte 1.
    const PACK1_BLOCK: &str = "51 03 fe 0c ff 0c ff 0c ff 0c ff 0d 01 0c ff 0c ff 0c ff 0c ff 0c ff 0c ff 0c ff 0c ff 0c ff 0c ff 0c ff 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 2b 00 2d 00 ff 00 ff 00 ff 00 ff 00 ff 00 ff 02 14 75 30 03 a8 00 06 00 10 00 02 0d 01 00 05 0c ff 00 01 00 02 00 2d 00 02 00 2b 00 01 00 02 00 00 00 00 00 00 0d 29 00 3c 00 00 75 30 00 00 00 00 00 00 00 01 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 2e 00 ff 00 00 00 00 00 00 00 00 75 30 1a 0c 03 09 04 27 00 00 00 00 04 00 00 00 00 00 00 00 75 30 00 00 00 00 00 00 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 18 00 ff 00 01 00 00 00 00 ff ff ff ff ff ff ff ff 00 ff fa 6c";

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// Réponses FC03 seules.
    fn extract_replies(buf: &mut Vec<u8>) -> (Vec<Reply>, usize) {
        let (frames, skipped) = extract_frames(buf);
        let replies = frames
            .into_iter()
            .filter_map(|f| match f {
                Incoming::Registers(r) => Some(r),
                _ => None,
            })
            .collect();
        (replies, skipped)
    }

    fn rq(pack: u8, start: u16, count: u16) -> Option<Vec<u8>> {
        Some(read_request(pack, start, count).to_vec())
    }

    fn block_regs() -> [u16; REG_COUNT] {
        let mut buf = hex(PACK1_BLOCK);
        let (replies, skipped) = extract_replies(&mut buf);
        assert_eq!((replies.len(), skipped), (1, 0));
        replies[0].regs.clone().try_into().unwrap()
    }

    #[test]
    fn request_matches_captured_bytes() {
        assert_eq!(read_request(1, 0x38, 3), [0x81, 0x03, 0x00, 0x38, 0x00, 0x03, 0x9b, 0xc6]);
        assert_eq!(read_request(2, 0x38, 3), [0x82, 0x03, 0x00, 0x38, 0x00, 0x03, 0x9b, 0xf5]);
        assert_eq!(read_request(1, 0x00, 0x7F), [0x81, 0x03, 0x00, 0x00, 0x00, 0x7f, 0x1b, 0xea]);
    }

    #[test]
    fn short_reply_parsed() {
        let mut buf = hex("51 03 06 02 14 75 36 03 a8 17 db");
        let (r, skipped) = extract_replies(&mut buf);
        assert_eq!(skipped, 0);
        assert_eq!(r, vec![Reply { pack: 1, regs: vec![532, 30006, 936] }]);
        assert!(buf.is_empty());
    }

    #[test]
    fn reply_glued_after_broadcast_and_noise() {
        // Constaté le 03/12/2026 : diffusion de la carte 1 suivie de la réponse de la carte 2.
        let mut buf = vec![0x00, 0xe8, 0xa8];
        buf.extend(hex(PACK1_BLOCK));
        buf.extend(hex("52 03 06 00 00 00 00 00 00 c9 86"));
        let (r, skipped) = extract_replies(&mut buf);
        assert_eq!(skipped, 3);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].pack, r[0].regs.len()), (1, REG_COUNT));
        assert_eq!(r[1], Reply { pack: 2, regs: vec![0, 0, 0] });
    }

    #[test]
    fn incomplete_frame_kept_then_completed() {
        let full = hex("51 03 06 02 14 75 36 03 a8 17 db");
        let mut buf = full[..6].to_vec();
        assert!(extract_replies(&mut buf).0.is_empty());
        assert_eq!(buf.len(), 6);
        buf.extend_from_slice(&full[6..]);
        assert_eq!(extract_replies(&mut buf).0.len(), 1);
    }

    #[test]
    fn corrupted_frame_rejected() {
        let mut bytes = hex("51 03 06 02 14 75 36 03 a8 17 db");
        bytes[4] ^= 0x01;
        let mut buf = bytes;
        let (r, _) = extract_replies(&mut buf);
        assert!(r.is_empty());
    }

    #[test]
    fn block_decodes_to_pack_snapshot() {
        let regs = block_regs();
        let mut dec = CanDecoder::default();
        let now = Instant::now();
        for (id, data) in frames_from_registers(1, &regs) {
            assert_eq!(dec.handle(id, &data, now), Some(1));
        }
        let dev = BmsConfig { address: 1, name: "BMS-360Ah".into(), installed_capacity_ah: 360.0, ..BmsConfig::new(1) };
        let snap = dec.snapshot(&dev).expect("snapshot");
        assert!((snap.dc.voltage - 53.2).abs() < 1e-3);
        assert!(snap.dc.current.abs() < 1e-3);
        assert!((snap.soc - 93.6).abs() < 1e-3);
        assert_eq!(snap.voltages.len(), 16);
        assert!((snap.voltages["Cell5"] - 3.329).abs() < 1e-4);
        assert!((snap.system.max_cell_voltage - 3.329).abs() < 1e-4);
        assert_eq!(snap.system.max_voltage_cell_id, "C5");
        assert!((snap.system.min_cell_temperature - 3.0).abs() < 1e-3);
        assert!((snap.system.max_cell_temperature - 5.0).abs() < 1e-3);
        assert!((snap.bms_reported_capacity_ah - 336.9).abs() < 1e-3);
        assert_eq!(snap.history.charge_cycles, 60);
        assert_eq!(snap.io.allow_to_charge, 1);
        assert_eq!(snap.io.allow_to_discharge, 1);
        // Registre 110 = 0x0001 : octet d'alarme 2 = 0x01, température de charge basse niveau 1
        // (seuil 10 °C, sondes à 3 et 5 °C) — même alarme que sur le CAN le 02/12/2026.
        assert!(snap.alarm_details.iter().any(|a| a.label == "Température de charge basse" && a.level == Some(1)));
        let live = dec.live(1).expect("live");
        assert_eq!(live.rtc.as_deref(), Some("2026-12-03 09:04:39"));
        assert_eq!(live.temps_c, vec![3, 5]);
        assert_eq!(live.mos_temp, Some(6));
    }

    #[test]
    fn zero_block_publishes_nothing() {
        // Carte sans données de son BMS (constaté le 03/12/2026, cartes 2 et 3 sans CAN).
        let mut regs = [0u16; REG_COUNT];
        regs[57] = 30_000;
        let mut dec = CanDecoder::default();
        for (id, data) in frames_from_registers(2, &regs) {
            dec.handle(id, &data, Instant::now());
        }
        assert!(dec.snapshot(&BmsConfig::new(2)).is_none());
    }

    #[test]
    fn scheduler_waits_for_broadcast_gap_then_polls_halves() {
        let t0 = Instant::now();
        let mut s = Scheduler::new(vec![1, 2, 3]);
        // Diffusion du pack 1 reçue.
        let regs = block_regs().to_vec();
        s.last_byte_at = Some(t0);
        assert!(s.on_reply(Reply { pack: 1, regs }, t0).is_some());
        // Juste après : ligne pas encore silencieuse.
        assert!(s.next_request(t0 + Duration::from_millis(5)).is_none());
        // Intervalle entre deux paquets USB : pas encore un silence de ligne.
        assert!(s.next_request(t0 + Duration::from_millis(35)).is_none());
        // Silence atteint, dans la fenêtre après diffusion : premier demi-bloc du pack 2.
        let t1 = t0 + LINE_IDLE + Duration::from_millis(5);
        assert_eq!(s.next_request(t1), rq(2, 0x00, 64));
        // Réponse au premier demi-bloc : pas encore de bloc complet.
        assert!(s.on_reply(Reply { pack: 2, regs: vec![0; 64] }, t1 + Duration::from_millis(150)).is_none());
        // Hors fenêtre de diffusion : rien ne part.
        s.last_byte_at = Some(t1 + Duration::from_millis(150));
        assert!(s.next_request(t1 + Duration::from_millis(300)).is_none());
        // Diffusion suivante, puis second demi-bloc du pack 2 et bloc complet.
        let t2 = t0 + Duration::from_millis(600);
        s.last_byte_at = Some(t2);
        s.on_reply(Reply { pack: 1, regs: block_regs().to_vec() }, t2);
        assert_eq!(s.next_request(t2 + LINE_IDLE), rq(2, 0x40, 63));
        let done = s.on_reply(Reply { pack: 2, regs: vec![7; 63] }, t2 + Duration::from_millis(170));
        assert_eq!(done.map(|(p, r)| (p, r[0x40])), Some((2, 7)));
        // Le pack 1 diffuse : jamais interrogé ; le suivant est le pack 3.
        let t3 = t0 + Duration::from_millis(1200);
        s.last_byte_at = Some(t3);
        s.on_reply(Reply { pack: 1, regs: block_regs().to_vec() }, t3);
        assert_eq!(s.next_request(t3 + LINE_IDLE), rq(3, 0x00, 64));
    }

    #[test]
    fn frame_delivered_in_usb_packets_is_kept() {
        // Constaté le 03/12/2026 : le CH340 livre 32 octets toutes les 33 ms environ. La boucle
        // passe toutes les 5 ms entre deux paquets ; la trame ne doit jamais être abandonnée.
        let frame = hex(PACK1_BLOCK);
        let t0 = Instant::now();
        let mut buf = Vec::new();
        let mut got = Vec::new();
        let mut last = None;
        for (k, chunk) in frame.chunks(32).enumerate() {
            let arrival = t0 + Duration::from_millis(33 * k as u64);
            if let Some(prev) = last {
                let mut t = prev;
                while t < arrival {
                    let (r, skipped) = ingest(&mut buf, Some(prev), t);
                    assert_eq!(skipped, 0, "octets abandonnés à +{:?}", t - t0);
                    got.extend(r);
                    t += Duration::from_millis(5);
                }
            }
            buf.extend_from_slice(chunk);
            last = Some(arrival);
            let (r, _) = ingest(&mut buf, last, arrival);
            got.extend(r);
        }
        assert_eq!(got.len(), 1);
        assert!(matches!(&got[0], Incoming::Registers(r) if r.regs.len() == REG_COUNT));
        // Un reste sans suite est abandonné après PARTIAL_STALE.
        let mut buf = frame[..40].to_vec();
        assert_eq!(ingest(&mut buf, Some(t0), t0 + Duration::from_millis(40)).1, 0);
        assert_eq!(ingest(&mut buf, Some(t0), t0 + PARTIAL_STALE).1, 40);
        assert!(buf.is_empty());
    }

    #[test]
    fn scheduler_polls_freely_without_broadcast_and_counts_timeouts() {
        let t0 = Instant::now();
        let mut s = Scheduler::new(vec![1]);
        assert_eq!(s.next_request(t0), rq(1, 0x00, 64));
        assert!(s.next_request(t0 + Duration::from_millis(100)).is_none());
        // Pas de réponse : délai dépassé, reprise au premier demi-bloc.
        assert_eq!(s.next_request(t0 + REPLY_TIMEOUT), rq(1, 0x00, 64));
        assert_eq!(s.stats.timeouts, 1);
    }

    fn job(pack: u8, op: Op) -> (Job, oneshot::Receiver<Result<OpResult, String>>) {
        let (done, rx) = oneshot::channel();
        (Job { pack, op, done }, rx)
    }

    #[test]
    fn write_frames_match_bmstool_format() {
        // FC06 : écart d'ouverture de l'équilibrage (0x11B) à 15 mV sur la carte 1.
        assert_eq!(write_single_request(1, 0x11B, 15), hex("81 06 01 1b 00 0f a7 f5"));
        // FC16 sans octet de longueur (BMSTool `Send0x123ModbusFrm`) : horloge 2026-12-03 11:55:04.
        assert_eq!(
            write_multi_request(1, 0x123, &[0x1a0c, 0x030b, 0x3704]),
            hex("81 10 01 23 00 03 1a 0c 03 0b 37 04 54 c5")
        );
    }

    #[test]
    fn acks_exceptions_and_replies_parsed_in_order() {
        let mut buf = hex("51 06 01 1b 00 0f b4 65  51 10 01 23 00 03 7c 6e  52 86 02 33 b0  52 03 02 00 0f 7c 4c");
        let (frames, skipped) = extract_frames(&mut buf);
        assert_eq!(skipped, 0);
        assert_eq!(
            frames,
            vec![
                Incoming::WriteAck { pack: 1, addr: 0x51, func: 0x06, reg: 0x11B, value: 15 },
                Incoming::WriteAck { pack: 1, addr: 0x51, func: 0x10, reg: 0x123, value: 3 },
                Incoming::Exception { pack: 2, func: 0x86, code: 2 },
                Incoming::Registers(Reply { pack: 2, regs: vec![15] }),
            ]
        );
        assert!(buf.is_empty());
    }

    #[test]
    fn read_job_served_first_and_retried() {
        let t0 = Instant::now();
        let mut s = Scheduler::new(vec![1, 2]);
        let (j, mut rx) = job(2, Op::Read { start: 0x100, count: 64 });
        s.jobs.push_back(j);
        assert_eq!(s.next_request(t0), Some(read_request(2, 0x100, 64).to_vec()));
        assert!(s.next_request(t0 + Duration::from_millis(100)).is_none());
        // Réponse altérée ou absente : réémission après le délai.
        let t1 = t0 + REPLY_TIMEOUT;
        assert_eq!(s.next_request(t1), Some(read_request(2, 0x100, 64).to_vec()));
        assert_eq!(s.stats.job_timeouts, 1);
        assert!(s.on_frame(Incoming::Registers(Reply { pack: 2, regs: vec![1; 64] }), t1).is_none());
        assert_eq!(rx.try_recv(), Ok(Ok(OpResult::Registers(vec![1; 64]))));
        // File vide : relevé cyclique.
        assert_eq!(s.next_request(t1 + LINE_IDLE), rq(1, 0x00, 64));
    }

    #[test]
    fn broadcast_during_read_job_still_feeds_decoder() {
        let t0 = Instant::now();
        let mut s = Scheduler::new(vec![1]);
        let (j, mut rx) = job(1, Op::Read { start: 0x100, count: 64 });
        s.jobs.push_back(j);
        assert!(s.next_request(t0).is_some());
        // Diffusion de la carte 1 (127 registres) avant la réponse : bloc temps réel.
        assert!(s.on_frame(Incoming::Registers(Reply { pack: 1, regs: block_regs().to_vec() }), t0).is_some());
        assert!(rx.try_recv().is_err(), "l'opération attend toujours");
        assert!(s.on_frame(Incoming::Registers(Reply { pack: 1, regs: vec![9; 64] }), t0).is_none());
        assert_eq!(rx.try_recv(), Ok(Ok(OpResult::Registers(vec![9; 64]))));
    }

    #[test]
    fn write_job_acked_or_failed_without_resend() {
        let t0 = Instant::now();
        let mut s = Scheduler::new(vec![1]);
        let (j, mut rx) = job(1, Op::Write { start: 0x11B, values: vec![15] });
        s.jobs.push_back(j);
        assert_eq!(s.next_request(t0), Some(write_single_request(1, 0x11B, 15)));
        // Accusé d'un autre registre : ignoré.
        s.on_frame(Incoming::WriteAck { pack: 1, addr: 0x51, func: 0x06, reg: 0x11A, value: 15 }, t0);
        assert!(rx.try_recv().is_err());
        s.on_frame(Incoming::WriteAck { pack: 1, addr: 0x51, func: 0x06, reg: 0x11B, value: 15 }, t0);
        assert_eq!(rx.try_recv(), Ok(Ok(OpResult::Ack { addr: 0x51, echoed: true })));
        // Sans accusé : échec après WRITE_TIMEOUT, jamais réémise.
        let (j, mut rx) = job(1, Op::Write { start: 0x123, values: vec![0x1a0c, 0x030b, 0x3704] });
        s.jobs.push_back(j);
        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(s.next_request(t1), Some(write_multi_request(1, 0x123, &[0x1a0c, 0x030b, 0x3704])));
        assert_eq!(s.next_request(t1 + WRITE_TIMEOUT), rq(1, 0x00, 64));
        assert!(matches!(rx.try_recv(), Ok(Err(_))));
        // Exception Modbus.
        let (j, mut rx) = job(1, Op::Read { start: 0x300, count: 1 });
        s.jobs.push_back(j);
        s.pending = None;
        let t2 = t1 + Duration::from_secs(2);
        assert_eq!(s.next_request(t2), Some(read_request(1, 0x300, 1).to_vec()));
        s.on_frame(Incoming::Exception { pack: 1, func: 0x83, code: 2 }, t2);
        assert_eq!(rx.try_recv(), Ok(Ok(OpResult::Exception(2))));
    }

    /// Relevé du 03/12/2026 : l'accusé d'une écriture à la carte 2 vient de 0x51.
    #[test]
    fn write_to_card_2_acked_from_0x51() {
        let t0 = Instant::now();
        let mut s = Scheduler::new(vec![1, 2, 3]);
        for (request, ack) in [
            (Op::Write { start: 0x11B, values: vec![30] }, "51 06 01 1b 00 1e 74 69"),
            (Op::Write { start: 0x123, values: vec![0x1a0c, 0x030d, 0x301a] }, "51 10 01 23 00 03 7c 6e"),
        ] {
            let (j, mut rx) = job(2, request.clone());
            s.jobs.push_back(j);
            s.pending = None;
            assert_eq!(s.next_request(t0 + Duration::from_secs(5)), Some(request.request(2)));
            let mut buf = hex(ack);
            let (frames, skipped) = extract_frames(&mut buf);
            assert_eq!((frames.len(), skipped), (1, 0));
            for f in frames {
                s.on_frame(f, t0);
            }
            assert_eq!(rx.try_recv(), Ok(Ok(OpResult::Ack { addr: 0x51, echoed: true })));
        }
        assert_eq!(write_single_request(2, 0x11B, 30), hex("82 06 01 1b 00 1e 67 ca"));
        assert_eq!(write_multi_request(2, 0x123, &[0x1a0c, 0x030d, 0x301a]), hex("82 10 01 23 00 03 1a 0c 03 0d 30 1a 32 f8"));
        // Une exception de lecture d'une autre carte ne répond pas à une lecture du pack 2.
        let (j, mut rx) = job(2, Op::Read { start: 0x300, count: 1 });
        s.jobs.push_back(j);
        s.pending = None;
        assert!(s.next_request(t0 + Duration::from_secs(10)).is_some());
        s.on_frame(Incoming::Exception { pack: 3, func: 0x83, code: 2 }, t0);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn abandoned_job_is_skipped() {
        let mut s = Scheduler::new(vec![1]);
        let (j, rx) = job(1, Op::Read { start: 0x100, count: 1 });
        drop(rx);
        s.jobs.push_back(j);
        assert_eq!(s.next_request(Instant::now()), rq(1, 0x00, 64));
    }

    #[test]
    fn every_field_lies_in_one_param_chunk() {
        for f in catalog::catalog() {
            if let Some((start, n)) = f.modbus {
                assert!(chunk_of(start, n).is_some(), "{} (0x{start:03X}+{n}) hors des zones", f.key);
            }
        }
        assert!(PARAM_CHUNKS.iter().chain(EXTRA_PARAM_CHUNKS.iter()).all(|&(_, n)| n <= MAX_READ));
        assert!(EXTRA_PARAM_CHUNKS
            .iter()
            .all(|&(s, n)| PARAM_CHUNKS.iter().all(|&(ps, pn)| s + n <= ps || s >= ps + pn)));
        assert_eq!(chunk_of(0x20F, 1), Some((0x20F, 1)), "apprentissage de capacité");
        assert_eq!(chunk_of(0x123, 3), Some((0x100, 64)));
        assert_eq!(chunk_of(0x13F, 2), None, "à cheval sur deux zones");
        assert!(!is_empty_image(&block_regs()));
        assert!(is_empty_image(&[0; REG_COUNT]));
        assert_eq!(clock_of(&[0x1a0c, 0x030b, 0x3704]).map(|t| t.to_string()).as_deref(), Some("2026-12-03 11:55:04"));
    }
}
