//! Boucle de polling Modbus RTU pour l'ATS CHINT NXZB/NXZBN.
//!
//! ## Protocole validé sur matériel réel (Qwen reference)
//!
//! L'ATS CHINT ne supporte PAS les lectures multi-registres.
//! Chaque registre est lu individuellement (FC=03, count=1).
//! Délai de 90 ms entre chaque lecture (requis par le matériel).
//!
//! ## Registres (FC=03, count=1)
//!
//! | Adresse | Contenu                          |
//! |---------|----------------------------------|
//! | 0x0006  | Tension source 1 phase A (V)     |
//! | 0x0007  | Tension source 1 phase B (V)     |
//! | 0x0008  | Tension source 1 phase C (V)     |
//! | 0x0009  | Tension source 2 phase A (V)     |
//! | 0x000A  | Tension source 2 phase B (V)     |
//! | 0x000B  | Tension source 2 phase C (V)     |
//! | 0x000C  | Version SW (÷100)                |
//! | 0x000D  | Fréquences (MN: hi=f1, lo=f2)    |
//! | 0x000E  | Parité Modbus                    |
//! | 0x000F  | Tension max enregistrée source 1 |
//! | 0x0012  | Tension max enregistrée source 2 |
//! | 0x0015  | Compteur commutations S1→S2      |
//! | 0x0016  | Compteur commutations S2→S1      |
//! | 0x0017  | Durée de fonctionnement (h)      |
//! | 0x004F  | Statut tensions phases (bits)    |
//! | 0x0050  | Statut commutation (bits)        |
//! | 0x0100  | Adresse Modbus configurée        |
//! | 0x0101  | Baud rate configuré              |
//! | 0x2065  | UV seuil source 1 (MN)           |
//! | 0x2066  | UV seuil source 2 (MN)           |
//! | 0x2067  | OV seuil source 1 (MN)           |
//! | 0x2068  | OV seuil source 2 (MN)           |
//! | 0x2069  | T1 délai transfert (MN)          |
//! | 0x206A  | T2 délai retour (MN)             |
//! | 0x206D  | Mode opératoire (MN)             |
//! | 0x2700  | Registre forçage position (FC=06)|
//! | 0x2800  | Registre télécommande (FC=06)    |
//!
//! ## Registre muet
//!
//! Il arrive à l'ATS de ne pas répondre à une lecture. Le registre est alors relu une fois ;
//! s'il reste muet, le relevé entier est ignoré et compté comme une erreur. Un registre muet
//! ne vaut jamais 0 : pour 0x0050, 0 veut dire « au neutre, en manuel ».

use super::types::{
    ActiveSource, AtsCommand, AtsSnapshot, FaultCode, OperationMode, PhaseStatus,
};
use crate::config::AtsConfig;
use chrono::Local;
use rs485_bus::{modbus_rtu, SharedBus};
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, info, warn};

/// Délai entre chaque lecture de registre individuel (ms).
/// Validé sur matériel CHINT NXZB — requis pour éviter les timeouts.
const INTER_REG_DELAY_MS: u64 = 90;

/// Timeout de réception pour une réponse ATS (ms).
/// L'ATS répond en < 30 ms à 9600 baud — 150 ms donne une marge ×5.
/// Inférieur au timeout global du bus (500 ms) : libère le Mutex RS485
/// ~3× plus vite quand l'ATS est hors tension, sans impacter BMS ni ET112.
const ATS_TIMEOUT_MS: u64 = 150;

/// Longueur de réponse FC=06 (écho requête).
const FC06_RESPONSE_LEN: usize = 8;

// =============================================================================
// Lecture d'un registre unique (FC=03, count=1)
// =============================================================================

/// Source des registres : le bus en service, une suite de réponses dans les essais.
trait Lecteur {
    async fn lire(&mut self, reg: u16) -> Option<u16>;
}

struct LecteurBus<'a> {
    bus:  &'a SharedBus,
    addr: u8,
}

impl Lecteur for LecteurBus<'_> {
    /// Lit un seul registre Modbus et retourne sa valeur, ou None en cas d'erreur.
    async fn lire(&mut self, reg: u16) -> Option<u16> {
        let req = modbus_rtu::build_fc03(self.addr, reg, 1);
        let resp_len = modbus_rtu::response_len(1);

        tokio::time::sleep(Duration::from_millis(INTER_REG_DELAY_MS)).await;

        match self.bus.transact_with_timeout(&req, resp_len, ATS_TIMEOUT_MS).await {
            Ok(resp) => match modbus_rtu::parse_read_response(self.addr, 0x03, &resp) {
                Ok(regs) if !regs.is_empty() => Some(regs[0]),
                _ => None,
            },
            Err(_) => None,
        }
    }
}

/// Registre facultatif : relu une fois s'il est muet.
async fn facultatif<L: Lecteur>(l: &mut L, reg: u16) -> Option<u16> {
    match l.lire(reg).await {
        Some(v) => Some(v),
        None    => l.lire(reg).await,
    }
}

/// Registre obligatoire : muet deux fois de suite, le relevé est ignoré.
async fn obligatoire<L: Lecteur>(l: &mut L, reg: u16, nom: &str) -> anyhow::Result<u16> {
    facultatif(l, reg)
        .await
        .ok_or_else(|| anyhow::anyhow!("Registre {reg:#06x} ({nom}) muet deux fois, relevé ignoré"))
}

// =============================================================================
// Validation réponse FC=06
// =============================================================================

fn validate_fc06_response(addr: u8, response: &[u8]) -> anyhow::Result<()> {
    if response.len() < FC06_RESPONSE_LEN {
        anyhow::bail!(
            "Réponse FC06 trop courte: {} octets (attendu {})",
            response.len(),
            FC06_RESPONSE_LEN
        );
    }
    if response[0] != addr {
        anyhow::bail!(
            "FC06 adresse inattendue: attendu {:#04x}, reçu {:#04x}",
            addr, response[0]
        );
    }
    if response[1] == 0x86 {
        let exc = response.get(2).copied().unwrap_or(0);
        anyhow::bail!("FC06 exception Modbus: code {:#04x}", exc);
    }
    if response[1] != 0x06 {
        anyhow::bail!("FC06 function code inattendu: {:#04x}", response[1]);
    }
    let crc_calc = modbus_rtu::crc16(&response[..6]);
    let crc_recv = (response[6] as u16) | ((response[7] as u16) << 8);
    if crc_recv != crc_calc {
        anyhow::bail!(
            "FC06 CRC invalide: reçu {:#06x}, calculé {:#06x}",
            crc_recv, crc_calc
        );
    }
    Ok(())
}

// =============================================================================
// Polling principal
// =============================================================================

pub async fn run_ats_poll_loop<F, E>(
    bus: Arc<SharedBus>,
    cfg: AtsConfig,
    mut on_snapshot: F,
    mut on_result: E,
)
where
    F: FnMut(AtsSnapshot) + Send + 'static,
    E: FnMut(u8, &str, Result<(), String>) + Send + 'static,
{
    let addr = cfg.address;
    let poll_interval = Duration::from_millis(cfg.poll_interval_ms);

    info!(
        addr = format!("{:#04x}", addr),
        name = %cfg.name,
        "ATS CHINT polling démarré (lecture registre par registre)"
    );

    // Détection du modèle au démarrage
    let mut lecteur = LecteurBus { bus: &bus, addr };
    let model = detect_model(&mut lecteur).await;
    // Le statut des phases (0x004F) a-t-il déjà répondu ? Voir `poll_ats`.
    let mut phases_connues = false;
    info!(addr = format!("{:#04x}", addr), model = %model, "Modèle ATS détecté");

    let mut consecutive_errors: u32 = 0;

    loop {
        match poll_ats(&mut lecteur, addr, &cfg.name, &model, &mut phases_connues).await {
            Ok(snap) => {
                debug!(
                    addr   = format!("{:#04x}", addr),
                    source = %snap.active_source.label(),
                    v1a    = snap.v1a,
                    v2a    = snap.v2a,
                    "ATS snapshot OK"
                );
                consecutive_errors = 0;
                on_result(addr, &cfg.name, Ok(()));
                on_snapshot(snap);
            }
            Err(e) => {
                consecutive_errors += 1;
                let msg = format!("{:#}", e);
                if consecutive_errors == 1 || consecutive_errors.is_multiple_of(10) {
                    warn!(
                        addr   = format!("{:#04x}", addr),
                        errors = consecutive_errors,
                        "ATS erreur lecture : {}", msg
                    );
                }
                on_result(addr, &cfg.name, Err(msg));
            }
        }

        tokio::time::sleep(poll_interval).await;
    }
}

// =============================================================================
// Détection du modèle
// =============================================================================

async fn detect_model<L: Lecteur>(l: &mut L) -> String {
    match facultatif(l, 0x2065).await {
        Some(_) => "MN".to_string(),
        None    => "BN".to_string(),
    }
}

// =============================================================================
// Lecture d'un snapshot complet (un registre à la fois)
// =============================================================================

async fn poll_ats<L: Lecteur>(
    l:     &mut L,
    addr:  u8,
    name:  &str,
    model: &str,
    phases_connues: &mut bool,
) -> anyhow::Result<AtsSnapshot> {

    // ── Tensions source 1 ────────────────────────────────────────────────────
    let v1a = obligatoire(l, 0x0006, "v1a").await? as f32;
    let v1b = obligatoire(l, 0x0007, "v1b").await? as f32;
    let v1c = obligatoire(l, 0x0008, "v1c").await? as f32;

    // ── Tensions source 2 ────────────────────────────────────────────────────
    let v2a = obligatoire(l, 0x0009, "v2a").await? as f32;
    let v2b = obligatoire(l, 0x000A, "v2b").await? as f32;
    let v2c = obligatoire(l, 0x000B, "v2c").await? as f32;

    // ── Version SW ───────────────────────────────────────────────────────────
    let sw_version = obligatoire(l, 0x000C, "version").await? as f32 / 100.0;

    // ── Fréquences (MN seulement) ─────────────────────────────────────────
    let (freq1_hz, freq2_hz) = if model == "MN" {
        match facultatif(l, 0x000D).await {
            Some(freq) => (Some(((freq >> 8) & 0xFF) as u8), Some((freq & 0xFF) as u8)),
            None       => (None, None),
        }
    } else {
        (None, None)
    };

    // ── Tensions max enregistrées ─────────────────────────────────────────
    let max1_v = obligatoire(l, 0x000F, "max1").await?;
    let max2_v = obligatoire(l, 0x0012, "max2").await?;

    // ── Compteurs & runtime ───────────────────────────────────────────────
    let cnt1      = obligatoire(l, 0x0015, "cnt1").await?;
    let cnt2      = obligatoire(l, 0x0016, "cnt2").await?;
    let runtime_h = obligatoire(l, 0x0017, "runtime").await?;

    // ── Statut tensions phases (0x004F) ───────────────────────────────────
    // Obligatoire seulement s'il a déjà répondu : un modèle qui ne l'a pas garde ses phases
    // « normales » au lieu de faire ignorer tous ses relevés.
    let pwr = match facultatif(l, 0x004F).await {
        Some(v) => { *phases_connues = true; v }
        None if *phases_connues => anyhow::bail!("Registre 0x004f (phases) muet deux fois, relevé ignoré"),
        None => 0,
    };
    let s1a = PhaseStatus::from_bits(((pwr >> 8)  & 0x03) as u8);
    let s1b = PhaseStatus::from_bits(((pwr >> 10) & 0x03) as u8);
    let s1c = PhaseStatus::from_bits(((pwr >> 12) & 0x03) as u8);
    let s2a = PhaseStatus::from_bits((pwr          & 0x03) as u8);
    let s2b = PhaseStatus::from_bits(((pwr >> 2)  & 0x03) as u8);
    let s2c = PhaseStatus::from_bits(((pwr >> 4)  & 0x03) as u8);

    // ── Statut commutation (0x0050) ───────────────────────────────────────
    // bit 3 = SW1 (entrée I, AC-1 MultiPlus) : 1=ouvert, 0=fermé
    // bit 4 = SW2 (entrée II, AC-2 Inverter RS) : 1=ouvert, 0=fermé
    // bit 1 = Mode           : 1=Auto, 0=Manuel
    // bit 8 = Télécommande   : 1=active, 0=inactive
    // bits 5-7 = Code défaut
    let sw = obligatoire(l, 0x0050, "commutateur").await?;
    let sw1_raw    = (sw & 0x0008) != 0;
    let sw2_raw    = (sw & 0x0010) != 0;
    let middle_off = !sw1_raw && !sw2_raw;
    let sw1_closed = !middle_off && !sw1_raw;
    let sw2_closed = !middle_off && !sw2_raw;
    let sw_mode    = (sw & 0x0001) != 0;
    let remote     = (sw & 0x0100) != 0;
    let fault      = FaultCode::from_u8(((sw >> 5) & 0x07) as u8);

    let active_source = if sw1_closed {
        ActiveSource::Source1
    } else if sw2_closed {
        ActiveSource::Source2
    } else {
        ActiveSource::Neutral
    };

    // ── Config Modbus (optionnel) ─────────────────────────────────────────
    let modbus_addr     = facultatif(l, 0x0100).await;
    let modbus_baud_code = facultatif(l, 0x0101).await;

    // ── T1 et T2 — tous modèles (Qwen reference : toujours lus, BN et MN) ──
    let t1_s = facultatif(l, 0x2069).await;
    let t2_s = facultatif(l, 0x206A).await;

    // ── Registres MN uniquement ───────────────────────────────────────────
    let (operation_mode, uv1, uv2, ov1, ov2, t3_s, t4_s) = if model == "MN" {
        (
            facultatif(l, 0x206D).await.map(OperationMode::from_u16),
            facultatif(l, 0x2065).await,
            facultatif(l, 0x2066).await,
            facultatif(l, 0x2067).await,
            facultatif(l, 0x2068).await,
            facultatif(l, 0x206B).await,
            facultatif(l, 0x206C).await,
        )
    } else {
        (None, None, None, None, None, None, None)
    };

    Ok(AtsSnapshot {
        address: addr,
        name: name.to_string(),
        model: model.to_string(),
        timestamp: Local::now(),
        v1a, v1b, v1c,
        v2a, v2b, v2c,
        max1_v, max2_v,
        s1a, s1b, s1c,
        s2a, s2b, s2c,
        sw_mode,
        sw1_closed,
        sw2_closed,
        middle_off,
        remote,
        fault,
        active_source,
        cnt1, cnt2, runtime_h,
        sw_version,
        freq1_hz, freq2_hz,
        operation_mode,
        uv1, uv2, ov1, ov2,
        t1_s, t2_s, t3_s, t4_s,
        modbus_addr,
        modbus_baud_code,
    })
}

// =============================================================================
// Exécution d'une commande FC=06
// =============================================================================

pub async fn execute_ats_command(
    bus:  &SharedBus,
    addr: u8,
    cmd:  AtsCommand,
) -> anyhow::Result<()> {
    let (reg, value) = cmd.register_value();
    let frame = modbus_rtu::build_fc06(addr, reg, value);

    tokio::time::sleep(Duration::from_millis(INTER_REG_DELAY_MS)).await;

    let response = bus
        .transact(&frame, FC06_RESPONSE_LEN)
        .await
        .map_err(|e| anyhow::anyhow!("ATS FC06 TX erreur: {}", e))?;

    validate_fc06_response(addr, &response)?;

    info!(
        addr  = format!("{:#04x}", addr),
        cmd   = cmd.label(),
        reg   = format!("{:#06x}", reg),
        value = format!("{:#06x}", value),
        "ATS commande exécutée"
    );

    Ok(())
}

// =============================================================================
// Essais
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// ATS du modèle BN en service sur l'entrée I ; `muets` : lectures sans réponse à venir,
    /// par registre.
    struct Faux {
        valeurs: HashMap<u16, u16>,
        muets:   HashMap<u16, u32>,
    }

    impl Faux {
        fn bn() -> Self {
            let valeurs = HashMap::from([
                (0x0006, 238), (0x0007, 235), (0x0008, 235), (0x0009, 229), (0x000A, 232), (0x000B, 232),
                (0x000C, 256), (0x000F, 303), (0x0012, 295), (0x0015, 95), (0x0016, 41), (0x0017, 533),
                (0x004F, 0), (0x0050, 0x0011), (0x0100, 6), (0x0101, 1), (0x2069, 0), (0x206A, 30),
            ]);
            Self { valeurs, muets: HashMap::new() }
        }

        fn muet(mut self, reg: u16, fois: u32) -> Self {
            self.muets.insert(reg, fois);
            self
        }
    }

    impl Lecteur for Faux {
        async fn lire(&mut self, reg: u16) -> Option<u16> {
            if let Some(n) = self.muets.get_mut(&reg).filter(|n| **n > 0) {
                *n -= 1;
                return None;
            }
            self.valeurs.get(&reg).copied()
        }
    }

    async fn releve(f: &mut Faux, phases_connues: &mut bool) -> anyhow::Result<AtsSnapshot> {
        poll_ats(f, 6, "ATS", "BN", phases_connues).await
    }

    #[tokio::test]
    async fn releve_normal() {
        let mut f = Faux::bn();
        assert_eq!(detect_model(&mut f).await, "BN");
        let s = releve(&mut f, &mut false).await.unwrap();
        assert_eq!(s.active_source, ActiveSource::Source1);
        assert!(s.sw_mode && s.sw1_closed && !s.sw2_closed && !s.middle_off);
        assert_eq!((s.v1a, s.v2c, s.cnt1, s.cnt2, s.t2_s), (238.0, 232.0, 95, 41, Some(30)));
    }

    #[tokio::test]
    async fn vraies_positions() {
        for (sw, attendue) in [(0x0009, ActiveSource::Source2), (0x0001, ActiveSource::Neutral)] {
            let mut f = Faux::bn();
            f.valeurs.insert(0x0050, sw);
            assert_eq!(releve(&mut f, &mut false).await.unwrap().active_source, attendue);
        }
    }

    /// Un silence isolé, sur n'importe quel registre, ne change rien au relevé.
    #[tokio::test]
    async fn un_silence_est_relu() {
        let registres: Vec<u16> = Faux::bn().valeurs.keys().copied().collect();
        for reg in registres {
            let s = releve(&mut Faux::bn().muet(reg, 1), &mut true).await.unwrap();
            assert_eq!(s.active_source, ActiveSource::Source1, "{reg:#06x}");
            assert_eq!((s.sw_mode, s.v1b, s.max1_v, s.cnt1, s.cnt2, s.runtime_h), (true, 235.0, 303, 95, 41, 533), "{reg:#06x}");
        }
    }

    /// Muet deux fois : relevé ignoré, jamais un neutre, un compteur ou une tension à 0.
    #[tokio::test]
    async fn deux_silences_font_ignorer_le_releve() {
        for reg in [0x0006, 0x0007, 0x0008, 0x0009, 0x000A, 0x000B, 0x000C, 0x000F, 0x0012, 0x0015, 0x0016, 0x0017, 0x004F, 0x0050] {
            let e = releve(&mut Faux::bn().muet(reg, 2), &mut true).await.unwrap_err().to_string();
            assert!(e.contains(&format!("{reg:#06x}")), "{e}");
        }
    }

    /// Un modèle sans statut des phases reste lu ; dès qu'il a répondu, son silence compte.
    #[tokio::test]
    async fn phases_jamais_lues() {
        let mut connues = false;
        let mut f = Faux::bn();
        f.valeurs.remove(&0x004F);
        assert_eq!(releve(&mut f, &mut connues).await.unwrap().s1a, PhaseStatus::Normal);
        assert!(!connues);
        releve(&mut Faux::bn(), &mut connues).await.unwrap();
        assert!(connues);
        assert!(releve(&mut f, &mut connues).await.is_err());
    }
}
