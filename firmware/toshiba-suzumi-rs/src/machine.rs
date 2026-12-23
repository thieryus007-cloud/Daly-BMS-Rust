//! Client de connexion Toshiba — **logique pure, sans I/O**.
//!
//! Orchestration : séquence de handshake, temporisation inter-trames
//! (`COMMAND_DELAY_MS`), file de commandes, assemblage des trames reçues,
//! mise à jour de l'état, watchdog de re-handshake. Piloté par des *événements*
//! (`poll_tx`, `on_rx_byte`, `on_tick`) → intégralement testable sur host, y
//! compris avec un simulateur d'unité (voir les tests).
//!
//! Le branchement I/O réel (UART/WiFi/MQTT ESP-IDF) se contentera d'appeler ces
//! méthodes : lire l'UART → `on_rx_byte`, écrire l'UART ← `poll_tx`, timer →
//! `on_tick`. Voir `docs/toshiba-suzumi-rs-plan.md` §5 (Phase 5).

use std::collections::VecDeque;

use crate::protocol::{build_clock, LocalTime};

use crate::framing::{FrameAccumulator, Rx};
use crate::mqtt_payload::Command;
use crate::protocol::{
    build_read, build_target_temp, build_write, parse_response, CmdType, Fan, Field, Mode,
    PwrLevel, SpecialMode, State, Swing, AFTER_HANDSHAKE, COMMAND_DELAY_MS, HANDSHAKE,
    HANDSHAKE_DELAY_MS, INIT_QUERIES, MIN_TEMP_STANDARD, RECEIVE_TIMEOUT_MS,
};
use crate::state::ToshibaState;

/// Sans trame reçue pendant ce délai en phase `Online`, on rejoue le handshake.
pub const WATCHDOG_MS: u32 = 60_000;

/// Période des lectures de diagnostic (ODU/IDU) et d'énergie en phase `Online`.
/// 30 s : la réponse au maintien (0x80) doit arriver bien avant [`WATCHDOG_MS`].
pub const POLL_MS: u32 = 30_000;

/// Fenêtre d'estimation de la puissance moyenne à partir de l'énergie du jour.
pub const POWER_WINDOW_MS: u32 = 300_000;

/// Attente entre une écriture et sa relecture : l'unité acquitte l'écriture
/// (trame de 16 o) puis seulement répond aux requêtes ; une relecture émise
/// [`COMMAND_DELAY_MS`] après l'écriture restait sans réponse (Shorai, 12/2026).
pub const WRITE_SETTLE_MS: u32 = 500;

/// Réglages relus à chaque [`POLL_MS`] : une relecture perdue ou un changement
/// non annoncé par l'unité ne laisse pas l'état publié faux plus de 30 s.
/// `SpecialMode` d'abord : il décide du décalage de la consigne (mode 8°).
pub const SETTING_QUERIES: [CmdType; 6] = [
    CmdType::SpecialMode,
    CmdType::Mode,
    CmdType::TargetTemp,
    CmdType::Fan,
    CmdType::PowerSel,
    CmdType::Swing,
];

/// Phase de connexion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Avant [`Client::start`].
    Idle,
    /// Handshake + lectures initiales en cours d'émission.
    Handshaking,
    /// Communication normale établie.
    Online,
}

/// Élément de la file d'émission.
#[derive(Debug, Clone, PartialEq, Eq)]
enum OutFrame {
    Bytes(Vec<u8>),
    /// Attente stricte (ms) avant la trame suivante (temporisation post-handshake).
    Delay(u32),
}

/// Client protocolaire. Ne fait **aucune** I/O : l'appelant relaie octets et temps.
#[derive(Debug)]
pub struct Client {
    phase: Phase,
    queue: VecDeque<OutFrame>,
    accumulator: FrameAccumulator,
    state: ToshibaState,
    last_tx_ms: u32,
    last_rx_ms: u32,
    last_poll_ms: u32,
    /// Dernière trame **valide** reçue de l'unité.
    last_frame_ms: Option<u32>,
    /// Trames complètes valides / invalides (checksum) reçues (diagnostic).
    pub frames_ok: u32,
    pub frames_bad: u32,
    /// Diagnostic : envoie `HANDSHAKE[4]` avec le checksum calculé (0xFB,
    /// variante o0Zz) au lieu de 0xFE (pedobry). Non persistant.
    pub handshake_fb: bool,
    /// (instant ms, énergie du jour Wh) — estimation de puissance.
    energy_samples: VecDeque<(u32, u32)>,
    /// Diagnostic : dernière trame valide non reconnue (octets bruts).
    pub last_unknown: Vec<u8>,
    /// Diagnostic : réponses énergie `0xD8` comprises.
    pub energy_frames: u32,
    /// Diagnostic : (code fonction, longueur de la dernière réponse `0x90`).
    pub replies: Vec<(u8, u16)>,
    /// Diagnostic : dernière réponse portant le code `0xD8`, quelle que soit sa taille.
    pub last_d8: Vec<u8>,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        Self {
            phase: Phase::Idle,
            queue: VecDeque::new(),
            accumulator: FrameAccumulator::new(),
            state: ToshibaState::new(),
            last_tx_ms: 0,
            last_rx_ms: 0,
            last_poll_ms: 0,
            last_frame_ms: None,
            frames_ok: 0,
            frames_bad: 0,
            handshake_fb: false,
            energy_samples: VecDeque::new(),
            last_unknown: Vec::new(),
            energy_frames: 0,
            replies: Vec::new(),
            last_d8: Vec::new(),
        }
    }

    /// (Re)démarre la connexion : purge, puis programme handshake + init.
    pub fn start(&mut self, now: u32) {
        self.queue.clear();
        self.accumulator.reset();
        for (i, frame) in HANDSHAKE.iter().enumerate() {
            let mut bytes = frame.to_vec();
            if i == 4 && self.handshake_fb {
                *bytes.last_mut().expect("trame non vide") = 0xFB;
            }
            self.queue.push_back(OutFrame::Bytes(bytes));
        }
        self.queue.push_back(OutFrame::Delay(HANDSHAKE_DELAY_MS));
        for frame in AFTER_HANDSHAKE {
            self.queue.push_back(OutFrame::Bytes(frame.to_vec()));
        }
        for cmd in INIT_QUERIES {
            self.queue.push_back(OutFrame::Bytes(build_read(cmd)));
        }
        self.queue.push_back(OutFrame::Bytes(build_read(CmdType::FeatureMask)));
        self.phase = Phase::Handshaking;
        self.last_rx_ms = now;
        self.last_poll_ms = now;
        // Autorise une première émission immédiate.
        self.last_tx_ms = now.wrapping_sub(COMMAND_DELAY_MS);
    }

    /// État courant de l'unité.
    pub fn status(&self) -> &ToshibaState {
        &self.state
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Handshake émis (ne garantit PAS que l'unité réponde : voir
    /// [`Client::unit_responding`]).
    pub fn is_online(&self) -> bool {
        self.phase == Phase::Online
    }

    /// L'unité a renvoyé une trame valide depuis moins de [`WATCHDOG_MS`].
    pub fn unit_responding(&self, now: u32) -> bool {
        self.last_frame_ms
            .is_some_and(|t| now.wrapping_sub(t) <= WATCHDOG_MS)
    }

    /// Diagnostic : (dernière trame rejetée/jetée, nombre de buffers jetés).
    pub fn rx_rejects(&self) -> (&[u8], u32, &[u8]) {
        (&self.accumulator.last_rejected, self.accumulator.dropped, &self.accumulator.last_bad)
    }

    /// Nombre de trames encore à émettre (diagnostic/tests).
    pub fn pending_tx(&self) -> usize {
        self.queue.len()
    }

    // ---- Émission (appelé par l'écrivain UART) --------------------------------

    /// Renvoie la prochaine trame à émettre **maintenant**, en respectant le délai
    /// inter-trames et en n'émettant jamais pendant une réception en cours.
    pub fn poll_tx(&mut self, now: u32) -> Option<Vec<u8>> {
        if !self.accumulator.is_empty() {
            return None; // réception en cours → on n'émet pas
        }
        if now.wrapping_sub(self.last_tx_ms) < COMMAND_DELAY_MS {
            return None;
        }
        loop {
            match self.queue.front() {
                None => return None,
                Some(OutFrame::Delay(d)) => {
                    if now.wrapping_sub(self.last_tx_ms) < *d {
                        return None; // délai pas encore écoulé
                    }
                    self.queue.pop_front(); // délai consommé, on tente la trame suivante
                }
                Some(OutFrame::Bytes(_)) => {
                    let Some(OutFrame::Bytes(bytes)) = self.queue.pop_front() else {
                        unreachable!()
                    };
                    self.last_tx_ms = now;
                    if self.queue.is_empty() && self.phase == Phase::Handshaking {
                        self.phase = Phase::Online;
                    }
                    return Some(bytes);
                }
            }
        }
    }

    // ---- Réception (appelé par le lecteur UART) -------------------------------

    /// Ajoute un octet reçu. Sur trame complète et valide, met à jour l'état et
    /// renvoie le [`Field`] parsé.
    pub fn on_rx_byte(&mut self, byte: u8, now: u32) -> Option<Field> {
        self.last_rx_ms = now;
        match self.accumulator.push(byte) {
            Rx::Frame(frame) => {
                self.frames_ok = self.frames_ok.wrapping_add(1);
                self.last_frame_ms = Some(now);
                // Réponses (`[3]==0x90`) : code fonction (EPC) en [14] pour les
                // trames de 16 o et plus, en [12] pour 15 o → longueur relevée.
                if frame.len() >= 15 && frame[3] == 0x90 {
                    let epc = if frame.len() >= 16 { frame[14] } else { frame[12] };
                    let len = frame.len() as u16;
                    if let Some(r) = self.replies.iter_mut().find(|(e, _)| *e == epc) {
                        r.1 = len;
                    } else if self.replies.len() < 32 {
                        self.replies.push((epc, len));
                    }
                    if epc == CmdType::EnergyDaily as u8 {
                        self.last_d8 = frame.clone();
                    }
                }
                let parsed = parse_response(&frame, self.state.eight_deg_active());
                // Trames longues (≥ 18 o, réponses à donnée multi-octets dont
                // 0xD8) non comprises, ou longueur inexploitable.
                if parsed.is_err() || (frame.len() >= 18 && matches!(parsed, Ok(Field::Unknown { .. }))) {
                    self.last_unknown = frame.clone();
                }
                let field = parsed.ok()?;
                self.state.apply(field);
                if let Field::EnergyDaily(_) = field {
                    self.energy_frames = self.energy_frames.wrapping_add(1);
                    self.track_energy(now);
                }
                Some(field)
            }
            Rx::Error(_) => {
                self.frames_bad = self.frames_bad.wrapping_add(1);
                None
            }
            Rx::Incomplete => None,
        }
    }

    // ---- Timer ----------------------------------------------------------------

    /// À appeler périodiquement. Gère le time-out de réception (purge d'une trame
    /// partielle) et le watchdog de re-handshake.
    pub fn on_tick(&mut self, now: u32) {
        if !self.accumulator.is_empty() && now.wrapping_sub(self.last_rx_ms) > RECEIVE_TIMEOUT_MS {
            self.accumulator.discard_partial();
        }
        if self.phase == Phase::Online && now.wrapping_sub(self.last_rx_ms) > WATCHDOG_MS {
            self.start(now); // unité muette → on rejoue tout
            return;
        }
        if self.phase == Phase::Online && now.wrapping_sub(self.last_poll_ms) >= POLL_MS {
            self.last_poll_ms = now;
            // Maintien : l'unité répond toujours à 0x80 ; sans ça elle reste
            // muette entre deux changements d'état et le watchdog rejouerait
            // tout le handshake chaque minute.
            self.queue_read(CmdType::PowerState);
            for cmd in SETTING_QUERIES {
                self.queue_read(cmd);
            }
            if self.state.energy_supported() {
                self.queue_read(CmdType::OduStatus);
                self.queue_read(CmdType::IduStatus);
                if self.state.clock_set {
                    self.queue_read(CmdType::EnergyDaily);
                }
            }
        }
    }

    /// Règle l'horloge de l'unité (heure locale). Nécessaire pour qu'elle
    /// compte l'énergie (`0xD8`) ; à rappeler périodiquement (dérive).
    pub fn set_clock(&mut self, t: &LocalTime) {
        self.queue.push_back(OutFrame::Bytes(build_clock(t)));
        self.state.clock_set = true;
    }

    /// Puissance moyenne (W) sur ~[`POWER_WINDOW_MS`] à partir des relevés
    /// d'énergie du jour ; remise à zéro au passage de minuit (total en baisse).
    fn track_energy(&mut self, now: u32) {
        let Some(total) = self.state.energy_today_wh() else { return };
        if self.energy_samples.back().is_some_and(|&(_, wh)| total < wh) {
            self.energy_samples.clear();
            self.state.power_w = None;
        }
        self.energy_samples.push_back((now, total));
        while self.energy_samples.len() > 1
            && now.wrapping_sub(self.energy_samples[1].0) >= POWER_WINDOW_MS
        {
            self.energy_samples.pop_front();
        }
        let (t0, wh0) = self.energy_samples[0];
        let dt = now.wrapping_sub(t0);
        if dt >= POWER_WINDOW_MS * 3 / 4 {
            self.state.power_w = Some(((total - wh0) as u64 * 3_600_000 / dt as u64) as u32);
        }
    }

    // ---- Commandes de haut niveau (enfilées, émises par poll_tx) --------------

    /// Enfile une lecture (requête) d'un capteur/réglage.
    pub fn queue_read(&mut self, cmd: CmdType) {
        self.queue.push_back(OutFrame::Bytes(build_read(cmd)));
    }

    /// Enfile une écriture brute.
    /// Suivie d'une relecture du même réglage : l'unité n'acquitte l'écriture
    /// que par une trame sans valeur (ex. puissance `0x87` sur Shorai, relevé
    /// le 10/12/2026) — sans relecture, l'état publié resterait l'ancien.
    pub fn queue_write(&mut self, cmd: CmdType, value: u8) {
        self.queue
            .push_back(OutFrame::Bytes(build_write(cmd, value)));
        self.queue.push_back(OutFrame::Delay(WRITE_SETTLE_MS));
        self.queue_read(cmd);
    }

    /// Allume/éteint l'unité (via `PowerState`).
    pub fn set_power(&mut self, on: bool) {
        let v = if on { State::On } else { State::Off } as u8;
        self.queue_write(CmdType::PowerState, v);
    }

    /// Change le mode. Rallume l'unité au préalable si elle est éteinte
    /// (comportement du firmware d'origine, `control()`).
    pub fn set_mode(&mut self, mode: Mode) {
        if !self.state.is_on() {
            self.queue_write(CmdType::PowerState, State::On as u8);
        }
        self.queue_write(CmdType::Mode, mode as u8);
    }

    pub fn set_fan(&mut self, fan: Fan) {
        self.queue_write(CmdType::Fan, fan as u8);
    }

    pub fn set_swing(&mut self, swing: Swing) {
        self.queue_write(CmdType::Swing, swing as u8);
    }

    pub fn set_power_level(&mut self, level: PwrLevel) {
        self.queue_write(CmdType::PowerSel, level as u8);
    }

    pub fn set_preset(&mut self, preset: SpecialMode) {
        self.queue_write(CmdType::SpecialMode, preset as u8);
        self.state.special_mode = Some(preset);
    }

    /// Règle la consigne (°C), en gérant la bascule automatique du mode 8°
    /// (garde hors-gel) sous 17 °C et le décalage `+16` sur le fil (§6.11).
    pub fn set_target_temp(&mut self, celsius: u8) {
        let want_eight = celsius < MIN_TEMP_STANDARD;
        let is_eight = self.state.eight_deg_active();
        if want_eight && !is_eight {
            self.queue_write(CmdType::SpecialMode, SpecialMode::EightDeg as u8);
            self.state.special_mode = Some(SpecialMode::EightDeg);
        } else if !want_eight && is_eight {
            self.queue_write(CmdType::SpecialMode, SpecialMode::Standard as u8);
            self.state.special_mode = Some(SpecialMode::Standard);
        }
        let frame = build_target_temp(celsius, self.state.eight_deg_active());
        self.queue.push_back(OutFrame::Bytes(frame));
        // Acquittée sans valeur par l'unité, comme toute écriture : relire.
        self.queue.push_back(OutFrame::Delay(WRITE_SETTLE_MS));
        self.queue_read(CmdType::TargetTemp);
    }

    /// Applique une commande typée (issue de [`crate::mqtt_payload::parse_command`]).
    pub fn apply_command(&mut self, cmd: Command) {
        match cmd {
            Command::SetPower(on) => self.set_power(on),
            Command::SetMode(m) => self.set_mode(m),
            Command::SetTargetTemp(t) => self.set_target_temp(t),
            Command::SetFan(f) => self.set_fan(f),
            Command::SetSwing(s) => self.set_swing(s),
            Command::SetPreset(p) => self.set_preset(p),
            Command::SetPowerLevel(l) => self.set_power_level(l),
        }
    }
}

// ============================================================================
// Tests — simulateur d'unité en mémoire (aucun matériel)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::checksum;

    /// Unité intérieure simulée : répond aux lectures, applique les écritures.
    struct FakeUnit {
        power: State,
        mode: Mode,
        target: u8,
        room: i8,
        outdoor: i8,
        fan: Fan,
        swing: Swing,
        pwr: PwrLevel,
        special: SpecialMode,
        /// Requêtes ignorées pendant ce délai après une écriture (ms) : unité
        /// occupée à appliquer le réglage (relecture perdue, Shorai 12/2026).
        busy_ms: u32,
        busy_until: u32,
    }

    impl Default for FakeUnit {
        fn default() -> Self {
            Self {
                power: State::On,
                mode: Mode::Cool,
                target: 24,
                room: 21,
                outdoor: 8,
                fan: Fan::Auto,
                swing: Swing::Vertical,
                pwr: PwrLevel::Pct100,
                special: SpecialMode::Standard,
                busy_ms: 0,
                busy_until: 0,
            }
        }
    }

    impl FakeUnit {
        /// Reçoit une trame émise par le client ; renvoie la réponse (peut être vide).
        fn feed(&mut self, frame: &[u8], now: u32) -> Vec<u8> {
            // Handshake : en-tête 0x02 mais [2] != 0x03 → ignoré.
            if frame.len() < 14 || frame[0] != 0x02 || frame[2] != 0x03 {
                return Vec::new();
            }
            if (self.busy_until.wrapping_sub(now) as i32) > 0 {
                return Vec::new(); // occupée : requête perdue
            }
            let cmd = frame[12];
            if frame[11] == 0x01 {
                // lecture
                match self.value_for(cmd) {
                    Some(v) => response15(cmd, v),
                    None => Vec::new(),
                }
            } else {
                // écriture (valeur en [13])
                self.apply_write(cmd, frame[13]);
                self.busy_until = now.wrapping_add(self.busy_ms);
                Vec::new() // pas d'ACK simulé
            }
        }

        fn value_for(&self, cmd: u8) -> Option<u8> {
            Some(match CmdType::from_u8(cmd)? {
                CmdType::PowerState => self.power as u8,
                CmdType::Mode => self.mode as u8,
                CmdType::TargetTemp => {
                    if self.special == SpecialMode::EightDeg {
                        self.target.wrapping_add(16)
                    } else {
                        self.target
                    }
                }
                CmdType::RoomTemp => self.room as u8,
                CmdType::OutdoorTemp => self.outdoor as u8,
                CmdType::Fan => self.fan as u8,
                CmdType::Swing => self.swing as u8,
                CmdType::PowerSel => self.pwr as u8,
                CmdType::SpecialMode => self.special as u8,
                _ => return None,
            })
        }

        fn apply_write(&mut self, cmd: u8, v: u8) {
            let Some(c) = CmdType::from_u8(cmd) else {
                return;
            };
            match c {
                CmdType::PowerState => {
                    if let Some(s) = State::from_u8(v) {
                        self.power = s;
                    }
                }
                CmdType::Mode => {
                    if let Some(m) = Mode::from_u8(v) {
                        self.mode = m;
                    }
                }
                CmdType::TargetTemp => {
                    self.target = if self.special == SpecialMode::EightDeg {
                        v.wrapping_sub(16)
                    } else {
                        v
                    };
                }
                CmdType::Fan => {
                    if let Some(f) = Fan::from_u8(v) {
                        self.fan = f;
                    }
                }
                CmdType::Swing => {
                    if let Some(s) = Swing::from_u8(v) {
                        self.swing = s;
                    }
                }
                CmdType::PowerSel => {
                    if let Some(p) = PwrLevel::from_u8(v) {
                        self.pwr = p;
                    }
                }
                CmdType::SpecialMode => {
                    if let Some(sp) = SpecialMode::from_u8(v) {
                        self.special = sp;
                    }
                }
                _ => {}
            }
        }
    }

    /// Fabrique une réponse de longueur 15 (gabarit d'écriture : cmd [12], val [13]).
    fn response15(cmd: u8, value: u8) -> Vec<u8> {
        let mut f = vec![
            0x02, 0x00, 0x03, 0x10, 0x00, 0x00, 0x07, 0x01, 0x30, 0x01, 0x00, 0x02,
        ];
        f.push(cmd);
        f.push(value);
        f.push(checksum(&f));
        f
    }

    /// Fait tourner client ↔ unité pendant `steps` pas de 25 ms.
    fn drive(client: &mut Client, unit: &mut FakeUnit, now: &mut u32, steps: u32) {
        for _ in 0..steps {
            *now += 25;
            client.on_tick(*now);
            if let Some(tx) = client.poll_tx(*now) {
                let resp = unit.feed(&tx, *now);
                for b in resp {
                    client.on_rx_byte(b, *now);
                }
            }
        }
    }

    #[test]
    fn full_handshake_then_online_reads_state() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        assert_eq!(client.phase(), Phase::Idle);

        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400); // ~10 s simulées

        assert!(
            client.is_online(),
            "le client doit passer Online après le handshake"
        );
        let s = client.status();
        assert_eq!(s.power, Some(State::On));
        assert_eq!(s.mode, Some(Mode::Cool));
        assert_eq!(s.room_temp, Some(21));
        assert_eq!(s.target_temp, Some(24));
        assert_eq!(s.outdoor_temp, Some(8));
        assert_eq!(s.fan, Some(Fan::Auto));
        assert_eq!(s.pwr_level, Some(PwrLevel::Pct100));
    }

    #[test]
    fn set_mode_reaches_unit() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        assert!(client.is_online());

        client.set_mode(Mode::Heat);
        drive(&mut client, &mut unit, &mut now, 40);
        assert_eq!(unit.mode, Mode::Heat, "la commande doit atteindre l'unité");
    }

    /// L'unité n'annonce pas la nouvelle valeur après une écriture : l'état
    /// publié doit quand même la refléter (relecture).
    #[test]
    fn written_setting_is_read_back() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        assert_eq!(client.status().pwr_level, Some(PwrLevel::Pct100));

        // Toutes les commandes utilisateur, comme elles arrivent par MQTT.
        let cmds = crate::mqtt_payload::parse_command(
            r#"{"mode":"cool","target_temp":19,"fan":"low_medium","swing":"pos3","preset":"eco","power_level":75}"#,
        )
        .unwrap();
        for c in cmds {
            client.apply_command(c);
        }
        // 6 écritures, chacune suivie de WRITE_SETTLE_MS puis de sa relecture.
        drive(&mut client, &mut unit, &mut now, 200);
        let s = client.status();
        assert_eq!(unit.pwr, PwrLevel::Pct75);
        assert_eq!(s.pwr_level, Some(PwrLevel::Pct75));
        assert_eq!(s.mode, Some(Mode::Cool));
        assert_eq!(s.target_temp, Some(19));
        assert_eq!(s.fan, Some(Fan::Level2));
        assert_eq!(s.swing, Some(Swing::VFix3));
        assert_eq!(s.special_mode, Some(SpecialMode::Eco));

        client.set_power(false);
        drive(&mut client, &mut unit, &mut now, 40);
        assert_eq!(client.status().power, Some(State::Off));
    }

    /// Unité occupée après une écriture (requêtes ignorées 300 ms) : la
    /// relecture, émise WRITE_SETTLE_MS après l'écriture, obtient la valeur.
    #[test]
    fn read_back_waits_for_a_busy_unit() {
        let mut client = Client::new();
        let mut unit = FakeUnit { busy_ms: 300, ..FakeUnit::default() };
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        assert_eq!(client.status().target_temp, Some(24));

        client.set_target_temp(19);
        drive(&mut client, &mut unit, &mut now, 40); // 1 s, bien avant la relecture périodique
        assert_eq!(unit.target, 19);
        assert_eq!(client.status().target_temp, Some(19));
    }

    /// Réglage changé sans annonce de l'unité (télécommande, relecture perdue) :
    /// l'état publié le rattrape à la relecture périodique suivante.
    #[test]
    fn settings_are_re_read_periodically() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        unit.target = 20;
        unit.fan = Fan::Level2;
        unit.special = SpecialMode::Eco;
        drive(&mut client, &mut unit, &mut now, 10);
        assert_eq!(client.status().target_temp, Some(24), "pas encore relu");
        // Relecture périodique (POLL_MS après le démarrage) + émission des 7 requêtes.
        while now < POLL_MS + 1_000 {
            drive(&mut client, &mut unit, &mut now, 1);
        }
        let s = client.status();
        assert_eq!(s.target_temp, Some(20));
        assert_eq!(s.fan, Some(Fan::Level2));
        assert_eq!(s.special_mode, Some(SpecialMode::Eco));
    }

    #[test]
    fn set_target_temp_switches_to_frost_guard() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);

        // Consigne 8 °C → bascule en mode 8° + valeur décalée de +16 (=24) sur le fil.
        client.set_target_temp(8);
        drive(&mut client, &mut unit, &mut now, 40);
        assert_eq!(unit.special, SpecialMode::EightDeg);
        assert_eq!(unit.target, 8, "l'unité doit dé-offseter 24 → 8 °C");
    }

    #[test]
    fn json_command_reaches_unit() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        assert!(client.is_online());

        // Commande MQTT (JSON) → liste de Command → application.
        let cmds =
            crate::mqtt_payload::parse_command(r#"{"mode":"heat","target_temp":23,"fan":"high"}"#)
                .unwrap();
        for c in cmds {
            client.apply_command(c);
        }
        drive(&mut client, &mut unit, &mut now, 60);

        assert_eq!(unit.mode, Mode::Heat);
        assert_eq!(unit.target, 23);
        assert_eq!(unit.fan, Fan::High);
    }

    #[test]
    fn watchdog_rehandshakes_after_silence() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        assert!(client.is_online());

        // Silence prolongé (> WATCHDOG_MS) sans aucune trame reçue.
        now += WATCHDOG_MS + 1_000;
        client.on_tick(now);
        assert_eq!(
            client.phase(),
            Phase::Handshaking,
            "watchdog → re-handshake"
        );
        assert!(client.pending_tx() > 0);
    }

    #[test]
    fn energy_polling_and_power_estimate() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        assert!(client.is_online());
        assert!(client.unit_responding(now));
        assert!(!Client::new().unit_responding(now), "aucune trame reçue");

        // Sans horloge réglée : pas de lecture énergie.
        client.set_clock(&LocalTime { year: 2026, month: 12, day: 10, hour: 9, minute: 0, second: 0, weekday: 4 });
        assert!(client.status().clock_set);

        // Relevés simulés : +10 Wh par minute = 600 W.
        let mut edt = [0u8; 54];
        for minute in 0..7u32 {
            let wh = 1000 + 10 * minute;
            edt[6 + 18..6 + 20].copy_from_slice(&(wh as u16).to_le_bytes()); // heure 9
            let mut f = vec![0x02, 0x00, 0x03, 0x90, 0x00, 0x00, 0x00, 0x01, 0x30, 0x01, 0x00, 0x00, 0x00, 0x00, 0xD8];
            f.extend_from_slice(&edt);
            f[6] = (f.len() - 7) as u8;
            f.push(checksum(&f));
            now += 60_000;
            for b in f {
                client.on_rx_byte(b, now);
            }
        }
        assert_eq!(client.status().energy_today_wh(), Some(1060));
        assert_eq!(client.status().power_w, Some(600));
    }

    #[test]
    fn periodic_poll_gated_by_energy_feature() {
        let mut client = Client::new();
        let mut unit = FakeUnit::default();
        client.start(0);
        let mut now = 0;
        drive(&mut client, &mut unit, &mut now, 400);
        assert!(client.is_online());
        client.set_clock(&LocalTime { year: 2026, month: 12, day: 10, hour: 9, minute: 0, second: 0, weekday: 4 });
        drive(&mut client, &mut unit, &mut now, 10);
        assert_eq!(client.pending_tx(), 0);

        // Masque 2c 00 (Shorai-31/32) : seul le maintien 0x80 part.
        let mask = |b2: u8| {
            let mut f = vec![0x02, 0x00, 0x03, 0x90, 0x00, 0x00, 0x00, 0x01, 0x30, 0x01, 0x00, 0x00, 0x00, 0x03, 0xEE, 0x2C, b2];
            f[6] = (f.len() - 7) as u8;
            f.push(checksum(&f));
            f
        };
        for b in mask(0x00) {
            client.on_rx_byte(b, now);
        }
        assert!(!client.status().energy_supported());
        now += POLL_MS;
        client.on_tick(now);
        assert_eq!(client.pending_tx(), 1 + SETTING_QUERIES.len(), "maintien 0x80 + réglages");
        drive(&mut client, &mut unit, &mut now, 100);

        // Masque 2c 03 (RAS-13NKVRG) : maintien + ODU + IDU + énergie.
        for b in mask(0x03) {
            client.on_rx_byte(b, now);
        }
        assert!(client.status().energy_supported());
        now += POLL_MS;
        client.on_tick(now);
        assert_eq!(client.pending_tx(), 1 + SETTING_QUERIES.len() + 3);
    }

    #[test]
    fn does_not_emit_during_reception() {
        // Un octet partiel en cours (STX) doit bloquer l'émission.
        let mut client = Client::new();
        client.start(0);
        // Consomme la 1re trame dispo pour caler last_tx.
        let _ = client.poll_tx(1000);
        // Injecte un début de trame (STX) → réception en cours.
        client.on_rx_byte(0x02, 1000);
        assert!(
            client.poll_tx(2000).is_none(),
            "pas d'émission pendant une réception"
        );
    }
}
