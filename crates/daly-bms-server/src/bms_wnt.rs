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

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{info, warn};

use crate::bms_can::CanDecoder;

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

/// Réponse FC03 valide trouvée dans le flux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// Numéro de pack (DIP de la carte).
    pub pack: u8,
    pub regs: Vec<u16>,
}

/// Extrait du tampon les réponses FC03 valides (adresses 0x51 à 0x5F). Les octets traités
/// sont retirés ; un début de trame incomplet reste dans le tampon. Renvoie aussi le nombre
/// d'octets écartés (collision, bruit).
pub fn extract_replies(buf: &mut Vec<u8>) -> (Vec<Reply>, usize) {
    let mut replies = Vec::new();
    let mut skipped = 0;
    let mut i = 0;
    while i + 3 <= buf.len() {
        let (addr, func, n) = (buf[i], buf[i + 1], usize::from(buf[i + 2]));
        let plausible = (REPLY_BASE + 1..=REPLY_BASE + 0x0F).contains(&addr) && func == 0x03 && n % 2 == 0 && n > 0;
        if !plausible {
            i += 1;
            skipped += 1;
            continue;
        }
        let total = 5 + n;
        if i + total > buf.len() {
            break; // trame peut-être incomplète : attendre la suite
        }
        let frame = &buf[i..i + total];
        if crc16(&frame[..total - 2]) == u16::from_le_bytes([frame[total - 2], frame[total - 1]]) {
            let regs = frame[3..3 + n].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            replies.push(Reply { pack: addr - REPLY_BASE, regs });
            i += total;
        } else {
            i += 1;
            skipped += 1;
        }
    }
    buf.drain(..i);
    (replies, skipped)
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
}

struct Scheduler {
    packs: Vec<u8>,
    cache: BTreeMap<u8, PackCache>,
    pending: Option<Pending>,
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
            last_byte_at: None,
            last_broadcast_end: None,
            next_pack: 0,
            stats: Stats::default(),
            seen: BTreeMap::new(),
        }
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
    fn next_request(&mut self, now: Instant) -> Option<[u8; 8]> {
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
        // Ligne silencieuse depuis au moins LINE_IDLE.
        if self.last_byte_at.is_some_and(|t| now.duration_since(t) < LINE_IDLE) {
            return None;
        }
        // Une carte diffuse : ne parler que juste après la fin d'une diffusion.
        let broadcasting = self.cache.values().any(|c| c.broadcast_at.is_some_and(|t| now.duration_since(t) < BROADCAST_FRESH));
        if broadcasting && self.last_broadcast_end.is_none_or(|t| now.duration_since(t) > AFTER_BROADCAST) {
            return None;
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
            return Some(read_request(pack, start, count));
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
fn ingest(buf: &mut Vec<u8>, last_byte_at: Option<Instant>, now: Instant) -> (Vec<Reply>, u64) {
    let (replies, skipped) = extract_replies(buf);
    let mut skipped = skipped as u64;
    if !buf.is_empty() && partial_is_stale(last_byte_at, now) {
        skipped += buf.len() as u64;
        buf.clear();
    }
    (replies, skipped)
}

/// Lit les packs `packs` (numéros DIP) sur la chaîne RS485 `port` et alimente `decoder`.
/// Ne se termine jamais : un port absent ou en erreur est rouvert toutes les 5 s.
pub async fn run(port: String, baud: u32, packs: Vec<u8>, decoder: Arc<Mutex<CanDecoder>>) {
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
                if let Err(e) = serve(stream, &packs, &decoder).await {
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
    }
}

async fn serve(mut stream: tokio_serial::SerialStream, packs: &[u8], decoder: &Mutex<CanDecoder>) -> std::io::Result<()> {
    let mut sched = Scheduler::new(packs.to_vec());
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut tmp = [0u8; 512];
    let mut stats_at = Instant::now();
    let listen_until = Instant::now() + LISTEN_FIRST;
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
        let now = Instant::now();
        let (replies, skipped) = ingest(&mut buf, sched.last_byte_at, now);
        sched.stats.skipped_bytes += skipped;
        for reply in replies {
            let pack = reply.pack;
            if let Some((pack, regs)) = sched.on_reply(reply, now) {
                if sched.seen.insert(pack, true).is_none() {
                    info!(pack, voltage = f32::from(regs[56]) / 10.0, soc = f32::from(regs[58]) / 10.0,
                        "RS485 WNT : premier relevé complet du pack");
                }
                let mut dec = decoder.lock().unwrap_or_else(|e| e.into_inner());
                for (id, data) in frames_from_registers(pack, &regs) {
                    dec.handle(id, &data, now);
                }
            } else if !sched.cache.contains_key(&pack) {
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
                "RS485 WNT : statistiques des 10 dernières minutes");
            sched.stats = Stats::default();
            stats_at = Instant::now();
        }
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
        assert_eq!(s.next_request(t1), Some(read_request(2, 0x00, 64)));
        // Réponse au premier demi-bloc : pas encore de bloc complet.
        assert!(s.on_reply(Reply { pack: 2, regs: vec![0; 64] }, t1 + Duration::from_millis(150)).is_none());
        // Hors fenêtre de diffusion : rien ne part.
        s.last_byte_at = Some(t1 + Duration::from_millis(150));
        assert!(s.next_request(t1 + Duration::from_millis(300)).is_none());
        // Diffusion suivante, puis second demi-bloc du pack 2 et bloc complet.
        let t2 = t0 + Duration::from_millis(600);
        s.last_byte_at = Some(t2);
        s.on_reply(Reply { pack: 1, regs: block_regs().to_vec() }, t2);
        assert_eq!(s.next_request(t2 + LINE_IDLE), Some(read_request(2, 0x40, 63)));
        let done = s.on_reply(Reply { pack: 2, regs: vec![7; 63] }, t2 + Duration::from_millis(170));
        assert_eq!(done.map(|(p, r)| (p, r[0x40])), Some((2, 7)));
        // Le pack 1 diffuse : jamais interrogé ; le suivant est le pack 3.
        let t3 = t0 + Duration::from_millis(1200);
        s.last_byte_at = Some(t3);
        s.on_reply(Reply { pack: 1, regs: block_regs().to_vec() }, t3);
        assert_eq!(s.next_request(t3 + LINE_IDLE), Some(read_request(3, 0x00, 64)));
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
        assert_eq!(got[0].regs.len(), REG_COUNT);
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
        assert_eq!(s.next_request(t0), Some(read_request(1, 0x00, 64)));
        assert!(s.next_request(t0 + Duration::from_millis(100)).is_none());
        // Pas de réponse : délai dépassé, reprise au premier demi-bloc.
        assert_eq!(s.next_request(t0 + REPLY_TIMEOUT), Some(read_request(1, 0x00, 64)));
        assert_eq!(s.stats.timeouts, 1);
    }
}
