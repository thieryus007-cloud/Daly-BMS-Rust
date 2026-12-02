//! Paramètres des BMS lus sur le bus CAN des cartes DL-WNT (niveau 2, lecture seule).
//!
//! Catalogue limité aux paramètres dont le format est vérifié ou sans ambiguïté
//! (`docs/protocole-can-dl-wnt.md` §4). Ce module ne fait que construire les
//! requêtes et décoder les réponses ; les échanges sur le bus sont faits par
//! `bms_can::ParamClient`.

use serde::Serialize;

/// Adresse source des requêtes : les cartes ne répondent qu'à 0x80.
pub const HOST_ADDR: u8 = 0x80;

/// Identifiant 29 bits d'une requête `id` (type << 8 | numéro) vers le pack `pack`.
pub fn request_id(id: u16, pack: u8) -> u32 {
    (u32::from(id) << 16) | (u32::from(pack) << 8) | u32::from(HOST_ADDR)
}

/// Une trame `frame_id` est-elle la réponse du pack `pack` au paramètre `id` ?
/// Pour un seuil multi-niveaux, `nt` = `niveau × 16 + type` attendu en octet 2.
pub fn is_reply(frame_id: u32, data: &[u8; 8], id: u16, pack: u8, nt: Option<u8>) -> bool {
    (frame_id >> 16) as u16 == id
        && (frame_id >> 8) as u8 == HOST_ADDR
        && frame_id as u8 == pack
        && nt.is_none_or(|nt| data[0] == 1 && data[2] == nt)
}

// =============================================================================
// Paramètres simples
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    /// u8 brut.
    U8,
    /// u16 BE brut.
    U16,
    /// u8 = °C + 40.
    TempU8,
    /// u8 × 0,1.
    U8Tenth,
    /// u16 BE × 0,1.
    U16Tenth,
    /// u32 BE en mAh, rendu en Ah.
    MahToAh,
    /// Année − 2000, mois, jour, heure, minute, seconde.
    Clock,
}

pub struct SimpleParam {
    pub id: u16,
    pub label: &'static str,
    pub unit: &'static str,
    pub format: Format,
}

const fn p(id: u16, label: &'static str, unit: &'static str, format: Format) -> SimpleParam {
    SimpleParam { id, label, unit, format }
}

pub const SIMPLE_PARAMS: [SimpleParam; 14] = [
    p(0x1601, "Numéro de carte (board number)", "", Format::U8),
    p(0x1603, "Nombre de cellules", "", Format::U16),
    p(0x1605, "Nombre de sondes de température", "", Format::U16),
    p(0x1607, "Capacité nominale", "Ah", Format::MahToAh),
    p(0x1609, "Capacité réelle", "Ah", Format::MahToAh),
    p(0x160B, "Cumul de charge", "Ah", Format::MahToAh),
    p(0x160D, "Cumul de décharge", "Ah", Format::MahToAh),
    p(0x160F, "Chauffage : température de mise en marche", "°C", Format::TempU8),
    p(0x1611, "Chauffage : température d'arrêt", "°C", Format::TempU8),
    p(0x1613, "Courant d'équilibrage", "A", Format::U16Tenth),
    p(0x1619, "Seuil de courant de repos", "A", Format::U8Tenth),
    p(0x161B, "Horloge du BMS", "", Format::Clock),
    p(0x162B, "Commande du MOS de charge", "", Format::U8),
    p(0x162D, "Commande du MOS de décharge", "", Format::U8),
];

// =============================================================================
// Horloge (lecture 0x161B, écriture 0x161A — niveau 3)
// =============================================================================

pub const CLOCK_READ_ID: u16 = 0x161B;
pub const CLOCK_WRITE_ID: u16 = 0x161A;

/// Horloge lue : année − 2000, mois, jour, heure, minute, seconde.
pub fn clock_from_reply(d: &[u8; 8]) -> Option<chrono::NaiveDateTime> {
    chrono::NaiveDate::from_ymd_opt(2000 + i32::from(d[0]), u32::from(d[1]), u32::from(d[2]))?
        .and_hms_opt(u32::from(d[3]), u32::from(d[4]), u32::from(d[5]))
}

/// Compte rendu d'une mise à l'heure.
#[derive(Debug, Clone, Serialize)]
pub struct ClockWrite {
    pub pack: u8,
    /// Heure du BMS avant l'écriture.
    pub before: Option<String>,
    /// Heure écrite (heure locale du Pi5).
    pub written: String,
    /// Octet 0 de l'accusé : 1 = accepté, 0 = refusé ; absent = pas d'accusé.
    pub ack: Option<u8>,
    /// Heure relue après l'écriture (dernière relecture).
    pub after: Option<String>,
    /// Écart entre l'heure relue et l'heure attendue à cet instant, en secondes.
    pub difference_s: Option<i64>,
    /// Accusé 1 et relecture à ±5 s de l'heure attendue (relectures pendant 20 s au plus).
    pub verified: bool,
}

/// Données de l'écriture de l'horloge (même format que la lecture, octets 6–7 à zéro).
pub fn clock_write_data(t: &chrono::NaiveDateTime) -> Option<[u8; 8]> {
    use chrono::{Datelike, Timelike};
    let year = u8::try_from(t.year() - 2000).ok()?;
    Some([
        year,
        t.month() as u8,
        t.day() as u8,
        t.hour() as u8,
        t.minute() as u8,
        t.second() as u8,
        0,
        0,
    ])
}

/// Calibration du SOC : 4 × u16 dans une seule réponse.
pub const SOC_CALIBRATION_ID: u16 = 0x171D;
const SOC_CALIBRATION_ITEMS: [(&str, &str); 4] = [
    ("Calibration SOC : tension à 0 %", "mV"),
    ("Calibration SOC : délai à 0 %", "ms"),
    ("Calibration SOC : tension à 100 %", "mV"),
    ("Calibration SOC : délai à 100 %", "ms"),
];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ParamValue {
    Number(f64),
    Text(String),
}

/// Ligne affichée : `value` absent si le pack n'a pas répondu ou si la valeur
/// n'est pas renseignée (`ffff`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParamRow {
    pub id: String,
    pub label: String,
    pub unit: String,
    pub value: Option<ParamValue>,
}

fn u16_at(d: &[u8; 8], i: usize) -> u16 {
    u16::from_be_bytes([d[i], d[i + 1]])
}

impl SimpleParam {
    pub fn decode(&self, d: &[u8; 8]) -> Option<ParamValue> {
        let n = |v: f64| Some(ParamValue::Number(v));
        match self.format {
            Format::U8 => n(f64::from(d[0])),
            Format::U16 => match u16_at(d, 0) {
                0xFFFF => None,
                v => n(f64::from(v)),
            },
            Format::TempU8 => n(f64::from(d[0]) - 40.0),
            Format::U8Tenth => n(f64::from(d[0]) / 10.0),
            Format::U16Tenth => match u16_at(d, 0) {
                0xFFFF => None,
                v => n(f64::from(v) / 10.0),
            },
            Format::MahToAh => n(f64::from(u32::from_be_bytes([d[0], d[1], d[2], d[3]])) / 1000.0),
            Format::Clock => Some(ParamValue::Text(format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                2000 + u16::from(d[0]),
                d[1],
                d[2],
                d[3],
                d[4],
                d[5]
            ))),
        }
    }

    pub fn row(&self, reply: Option<&[u8; 8]>) -> ParamRow {
        ParamRow {
            id: format!("0x{:04X}", self.id),
            label: self.label.to_string(),
            unit: self.unit.to_string(),
            value: reply.and_then(|d| self.decode(d)),
        }
    }
}

/// Les 4 lignes de la calibration du SOC (`ffff` = non renseigné).
pub fn soc_calibration_rows(reply: Option<&[u8; 8]>) -> Vec<ParamRow> {
    SOC_CALIBRATION_ITEMS
        .iter()
        .enumerate()
        .map(|(i, (label, unit))| ParamRow {
            id: format!("0x{SOC_CALIBRATION_ID:04X}"),
            label: (*label).to_string(),
            unit: (*unit).to_string(),
            value: reply
                .map(|d| u16_at(d, 2 * i))
                .filter(|&v| v != 0xFFFF)
                .map(|v| ParamValue::Number(f64::from(v))),
        })
        .collect()
}

// =============================================================================
// Seuils de protection multi-niveaux (0x16B0 à 0x16BE)
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LevelScale {
    /// Valeur brute (mV, °C d'écart).
    Raw,
    /// × 0,1.
    Tenth,
    /// °C + 40.
    Temp,
    /// (30000 − valeur) × 0,1 A.
    ChargeCurrent,
    /// (valeur − 30000) × 0,1 A.
    DischargeCurrent,
    /// mV affichés en V (valeur / 1000).
    Milli,
}

/// Valeur d'un seuil (octets 3–4 de la réponse). Les délais (types 2 et 4) sont en ms, sans
/// échelle. Un courant hors de sa plage (0 = non renseigné, ou du mauvais côté de 30000)
/// n'a pas de valeur.
pub fn decode_level(scale: LevelScale, nt: u8, raw: u16) -> Option<f64> {
    let v = f64::from(raw);
    if matches!(nt & 0x0F, 2 | 4) {
        return Some(v);
    }
    match scale {
        LevelScale::Raw => Some(v),
        LevelScale::Tenth => Some(v / 10.0),
        LevelScale::Temp => Some(v - 40.0),
        LevelScale::ChargeCurrent => (raw != 0 && raw <= 30_000).then(|| (30_000.0 - v) / 10.0),
        LevelScale::DischargeCurrent => (raw >= 30_000).then(|| (v - 30_000.0) / 10.0),
        LevelScale::Milli => Some(v / 1000.0),
    }
}

/// Valeur brute d'un seuil à écrire (inverse de [`decode_level`]) ; None hors format.
pub fn encode_level(scale: LevelScale, nt: u8, value: f64) -> Option<u16> {
    let raw = if matches!(nt & 0x0F, 2 | 4) {
        value
    } else {
        match scale {
            LevelScale::Raw => value,
            LevelScale::Tenth => value * 10.0,
            LevelScale::Temp => value + 40.0,
            LevelScale::ChargeCurrent => 30_000.0 - value * 10.0,
            LevelScale::DischargeCurrent => 30_000.0 + value * 10.0,
            LevelScale::Milli => value * 1000.0,
        }
    }
    .round();
    (0.0..=65535.0).contains(&raw).then_some(raw as u16)
}

pub struct LevelParam {
    pub id: u16,
    pub label: &'static str,
    pub unit: &'static str,
    pub scale: LevelScale,
}

const fn l(id: u16, label: &'static str, unit: &'static str, scale: LevelScale) -> LevelParam {
    LevelParam { id, label, unit, scale }
}

pub const LEVEL_PARAMS: [LevelParam; 15] = [
    l(0x16B0, "Tension cellule haute", "mV", LevelScale::Raw),
    l(0x16B1, "Tension du pack haute", "V", LevelScale::Tenth),
    l(0x16B2, "Tension cellule basse", "mV", LevelScale::Raw),
    l(0x16B3, "Tension du pack basse", "V", LevelScale::Tenth),
    l(0x16B4, "Courant de charge élevé", "A", LevelScale::ChargeCurrent),
    l(0x16B5, "Courant de décharge élevé", "A", LevelScale::DischargeCurrent),
    l(0x16B6, "Température de charge haute", "°C", LevelScale::Temp),
    l(0x16B7, "Température de décharge haute", "°C", LevelScale::Temp),
    l(0x16B8, "Température de charge basse", "°C", LevelScale::Temp),
    l(0x16B9, "Température de décharge basse", "°C", LevelScale::Temp),
    l(0x16BA, "Écart de tension entre cellules", "mV", LevelScale::Raw),
    l(0x16BB, "Écart de température", "°C", LevelScale::Raw),
    l(0x16BC, "SOC bas", "%", LevelScale::Tenth),
    l(0x16BD, "Température MOS haute", "°C", LevelScale::Temp),
    l(0x16BE, "Température de la carte haute", "°C", LevelScale::Temp),
];

/// Valeurs lues pour chaque seuil, comme l'écran Daly : `niveau × 16 + type`
/// (type 1 = valeur, 2 = délai, 3 = valeur de retour).
pub const LEVEL_ITEMS: [u8; 7] = [0x11, 0x21, 0x22, 0x23, 0x31, 0x32, 0x33];

/// Données d'une requête de lecture d'un seuil multi-niveaux.
pub fn level_request(nt: u8) -> [u8; 8] {
    [0xFF, 0x02, nt, 0, 0, 0, 0, 0]
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LevelRow {
    pub id: String,
    pub label: String,
    pub unit: String,
    pub l1: Option<f64>,
    pub l2: Option<f64>,
    pub l2_delay_ms: Option<f64>,
    pub l2_release: Option<f64>,
    pub l3: Option<f64>,
    pub l3_delay_ms: Option<f64>,
    pub l3_release: Option<f64>,
}

impl LevelParam {
    /// Valeur d'une réponse : les délais (types 2 et 4) sont en ms, sans échelle.
    /// Un courant hors de sa plage (0 = non renseigné, ou du mauvais côté de 30000)
    /// n'est pas affiché.
    pub fn decode(&self, nt: u8, d: &[u8; 8]) -> Option<f64> {
        decode_level(self.scale, nt, u16_at(d, 3))
    }

    /// Ligne complète à partir des réponses reçues, dans l'ordre de [`LEVEL_ITEMS`].
    pub fn row(&self, replies: &[Option<[u8; 8]>; 7]) -> LevelRow {
        let v: Vec<Option<f64>> = LEVEL_ITEMS
            .iter()
            .zip(replies)
            .map(|(&nt, r)| r.as_ref().and_then(|d| self.decode(nt, d)))
            .collect();
        LevelRow {
            id: format!("0x{:04X}", self.id),
            label: self.label.to_string(),
            unit: self.unit.to_string(),
            l1: v[0],
            l2: v[1],
            l2_delay_ms: v[2],
            l2_release: v[3],
            l3: v[4],
            l3_delay_ms: v[5],
            l3_release: v[6],
        }
    }
}

/// Paramètres d'un pack lus sur le bus CAN.
#[derive(Debug, Clone, Serialize)]
pub struct CanSettings {
    pub simple: Vec<ParamRow>,
    pub protections: Vec<LevelRow>,
    /// Nombre de requêtes restées sans réponse.
    pub unanswered: usize,
    pub duration_ms: u64,
}

// =============================================================================
// Tests (réponses réelles du pack 2, capture du 2026-12-01 18:27)
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> [u8; 8] {
        let v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().unwrap()
    }

    fn simple(id: u16) -> &'static SimpleParam {
        SIMPLE_PARAMS.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn request_and_reply_ids() {
        assert_eq!(request_id(0x1601, 2), 0x1601_0280);
        let d = hex("01 00 00 00 00 00 00 00");
        assert!(is_reply(0x1601_8002, &d, 0x1601, 2, None));
        assert!(!is_reply(0x1601_8003, &d, 0x1601, 2, None), "autre pack");
        assert!(!is_reply(0x1601_0280, &d, 0x1601, 2, None), "notre propre requête");
        let lv = hex("01 02 21 00 8c 00 00 00");
        assert!(is_reply(0x16BE_8002, &lv, 0x16BE, 2, Some(0x21)));
        assert!(!is_reply(0x16BE_8002, &lv, 0x16BE, 2, Some(0x11)), "autre niveau");
    }

    #[test]
    fn decodes_captured_simple_params() {
        let num = |id, s| simple(id).decode(&hex(s));
        assert_eq!(num(0x1601, "01 00 00 00 00 00 00 00"), Some(ParamValue::Number(1.0)));
        assert_eq!(num(0x1603, "00 10 00 00 00 00 00 00"), Some(ParamValue::Number(16.0)));
        assert_eq!(num(0x1607, "00 04 e2 00 00 00 00 00"), Some(ParamValue::Number(320.0)));
        assert_eq!(num(0x160B, "00 fb d6 11 00 00 00 00"), Some(ParamValue::Number(16504.337)));
        assert_eq!(num(0x160F, "28 00 00 00 00 00 00 00"), Some(ParamValue::Number(0.0)));
        assert_eq!(num(0x1611, "2d 00 00 00 00 00 00 00"), Some(ParamValue::Number(5.0)));
        assert_eq!(num(0x1613, "00 0a 00 00 00 00 00 00"), Some(ParamValue::Number(1.0)));
        assert_eq!(num(0x1619, "14 00 00 00 00 00 00 00"), Some(ParamValue::Number(2.0)));
        assert_eq!(
            num(0x161B, "1a 0c 01 12 1f 19 00 00"),
            Some(ParamValue::Text("2026-12-01 18:31:25".into()))
        );
        assert!(simple(0x1601).row(None).value.is_none(), "pas de réponse → valeur absente");
    }

    #[test]
    fn clock_round_trip() {
        // Lu sur le pack 2 le 2026-12-01 : 18:31:25.
        let t = clock_from_reply(&hex("1a 0c 01 12 1f 19 00 00")).unwrap();
        assert_eq!(t.to_string(), "2026-12-01 18:31:25");
        assert_eq!(clock_write_data(&t), Some(hex("1a 0c 01 12 1f 19 00 00")));
        assert!(clock_from_reply(&hex("1a 0d 01 12 1f 19 00 00")).is_none(), "mois 13 rejeté");
        let old = chrono::NaiveDate::from_ymd_opt(1999, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
        assert!(clock_write_data(&old).is_none(), "année hors plage");
    }

    #[test]
    fn decodes_soc_calibration() {
        let rows = soc_calibration_rows(Some(&hex("0b 54 0b b8 0d ac 0b b8")));
        let vals: Vec<_> = rows.iter().map(|r| r.value.clone()).collect();
        assert_eq!(
            vals,
            [2900.0, 3000.0, 3500.0, 3000.0].map(|v| Some(ParamValue::Number(v))).to_vec()
        );
        let unset = soc_calibration_rows(Some(&hex("ff ff 0b b8 ff ff 0b b8")));
        assert!(unset[0].value.is_none() && unset[2].value.is_none());
    }

    #[test]
    fn decodes_captured_protection_levels() {
        // 0x16B8, pack 2 : 10 / 0 °C, délai 1000 ms, retour 5 °C ; niveau 3 : −10 °C, 500 ms, −5 °C.
        let replies = [
            "01 02 11 00 32", "01 02 21 00 28", "01 02 22 03 e8", "01 02 23 00 2d",
            "01 02 31 00 1e", "01 02 32 01 f4", "01 02 33 00 23",
        ]
        .map(|s| Some(hex(&format!("{s} 00 00 00"))));
        let row = LEVEL_PARAMS.iter().find(|p| p.id == 0x16B8).unwrap().row(&replies);
        assert_eq!(
            (row.l1, row.l2, row.l2_delay_ms, row.l2_release),
            (Some(10.0), Some(0.0), Some(1000.0), Some(5.0))
        );
        assert_eq!((row.l3, row.l3_delay_ms, row.l3_release), (Some(-10.0), Some(500.0), Some(-5.0)));

        // Courant de charge : 28560 → 144 A ; courant de décharge : 31000 → 100 A.
        let chg = LEVEL_PARAMS.iter().find(|p| p.id == 0x16B4).unwrap();
        assert_eq!(chg.decode(0x11, &hex("01 02 11 6f 90 00 00 00")), Some(144.0));
        let dsg = LEVEL_PARAMS.iter().find(|p| p.id == 0x16B5).unwrap();
        assert_eq!(dsg.decode(0x11, &hex("01 02 11 79 18 00 00 00")), Some(100.0));
        // Délai de niveau 2 des courants : 55 000 ms, sans échelle de courant.
        assert_eq!(chg.decode(0x22, &hex("01 02 22 d6 d8 00 00 00")), Some(55_000.0));
        // Valeurs de retour non renseignées (lues le 02/12) : 0 en charge, 139 en décharge.
        assert_eq!(chg.decode(0x23, &hex("01 02 23 00 00 00 00 00")), None);
        assert_eq!(dsg.decode(0x23, &hex("01 02 23 00 8b 00 00 00")), None);
    }
}
