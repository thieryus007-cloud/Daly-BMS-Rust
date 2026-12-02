//! Catalogue des champs de la page « Paramétrages BMS » : reproduction, sur le bus CAN des
//! cartes DL-WNT, des écrans de BMSTool (Active Balancing, Parameter RW, Manufacturing,
//! Engineering). Identifiants et formats : `docs/protocole-can-dl-wnt.md` §4 et §5.
//!
//! Ce module est pur : il décrit les champs, construit les données des requêtes et décode
//! les réponses. Les échanges sur le bus sont faits par `bms_can::ParamClient`.

use std::sync::OnceLock;

use serde::Serialize;

use crate::bms_can_params::{clock_from_reply, LevelScale, ParamValue};

// =============================================================================
// Description des champs
// =============================================================================

/// Écran de BMSTool auquel appartient un champ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    Monitoring,
    ActiveBalancing,
    ParameterRw,
    Manufacturing,
    Engineering,
}

impl Screen {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "monitoring" => Some(Self::Monitoring),
            "active_balancing" => Some(Self::ActiveBalancing),
            "parameter_rw" => Some(Self::ParameterRw),
            "manufacturing" => Some(Self::Manufacturing),
            "engineering" => Some(Self::Engineering),
            _ => None,
        }
    }
}

/// Codage d'un champ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Codec {
    /// u8 : valeur = brut × `scale` + `offset`.
    U8 { scale: f64, offset: f64 },
    /// u16 BE : valeur = brut × `scale` ; `ffff` = non renseigné.
    U16 { scale: f64 },
    /// u32 BE : valeur = brut × `scale`.
    U32 { scale: f64 },
    /// u8 → libellé (codes bruts explicites).
    Choice(&'static [(u8, &'static str)]),
    /// Mise en veille : u16 × 10 s, `ffff` = jamais.
    Sleep,
    /// Seuil multi-niveaux (`nt` = niveau × 16 + type).
    Level { nt: u8, scale: LevelScale },
    /// Calibration du SOC : élément 1 à 4 de la réponse `0x171D`.
    SocCalib { item: u8 },
    /// Horloge du BMS (réglée par le bouton « mettre à l'heure du Pi5 »).
    Clock,
    /// Date : année − 2000, mois, jour.
    Date,
    /// Texte sur plusieurs trames (octet 0 = numéro de trame).
    Text { frames: u8 },
    /// Nombres par BMU (« 16, 0, 0 ») : octets 1 à 3.
    PerBmu,
    /// SOC : lu dans les trames temps réel, écrit en `0x161E` (u16 × 10).
    LiveSoc,
    /// Non réglable par le bus CAN (Modbus ou Bluetooth uniquement dans BMSTool).
    Unavailable,
}

#[derive(Debug, Clone, Serialize)]
pub struct Field {
    pub key: String,
    pub screen: Screen,
    pub group: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    #[serde(skip)]
    pub read_id: u16,
    #[serde(skip)]
    pub write_id: Option<u16>,
    #[serde(skip)]
    pub codec: Codec,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Choix proposés (menus déroulants).
    pub choices: Vec<&'static str>,
    /// Écriture possible depuis la page (hors champs verrouillés).
    pub writable: bool,
    /// Jamais exposé en écriture (`TRANSITION` §8.2).
    pub locked: bool,
    /// Non disponible par le bus CAN.
    pub unavailable: bool,
}

// ── Listes de choix ──────────────────────────────────────────────────────────

const OFF_ON: &[(u8, &str)] = &[(0, "OFF"), (1, "ON")];
const CURRENT_SAMPLING: &[(u8, &str)] = &[(0, "VADC"), (1, "CADC")];
const BATTERY_TYPE: &[(u8, &str)] = &[
    (0, "LiFePO4"),
    (1, "Lithium ternaire"),
    (2, "Titanate de lithium"),
    (3, "Sodium-ion"),
    (4, "Autre"),
];
const KEY_LOGIC: &[(u8, &str)] = &[
    (0x55, "Désactivée"),
    (0xA5, "Décharge et veille"),
    (0x5A, "Décharge"),
    (0xAA, "Charge et décharge"),
    (0xA6, "Charge, décharge et veille"),
];
const INVERTER_BRAND: &[(u8, &str)] = &[
    (0, "NONE"), (1, "Pylon"), (2, "Growatt"), (3, "Sofar"), (4, "Voltronic Power"),
    (5, "Goodwe"), (6, "SRNE"), (7, "Must"), (8, "Victron Energy"), (9, "SMA"),
    (10, "Deye"), (11, "Aiswei"), (12, "Sacolar"), (13, "Sol-Ark"), (14, "XMT"),
    (15, "Solis"), (16, "Luxpower"), (17, "Studer"), (18, "Sorotec"), (19, "Sunsynk"),
    (20, "Megarevo"), (21, "Techfine"), (22, "Schneider"), (23, "YWTNBQ"),
    (255, "Auto-identification"),
];
const INVERTER_PORT: &[(u8, &str)] = &[(0, "RS485"), (1, "CAN")];
const TT_PROTOCOL: &[(u8, &str)] = &[(0, "NONE"), (1, "V2.1"), (2, "V2.4")];
const GOLF_CAR: &[(u8, &str)] = &[(0, "NONE"), (1, "GOLF_ENPOWER"), (2, "GOLF_NV")];
const ONE_LINE: &[(u8, &str)] = &[(0, "NONE"), (1, "JH#1"), (2, "XN#2"), (3, "JP#3"), (4, "XH#4")];

// ── Construction ─────────────────────────────────────────────────────────────

struct B {
    fields: Vec<Field>,
}

impl B {
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        key: &str,
        screen: Screen,
        group: &'static str,
        label: &'static str,
        unit: &'static str,
        read_id: u16,
        write_id: Option<u16>,
        codec: Codec,
        range: Option<(f64, f64)>,
        locked: bool,
    ) {
        let choices = match codec {
            Codec::Choice(list) => list.iter().map(|&(_, l)| l).collect(),
            _ => Vec::new(),
        };
        let unavailable = codec == Codec::Unavailable;
        self.fields.push(Field {
            key: key.to_string(),
            screen,
            group,
            label,
            unit,
            read_id,
            write_id,
            codec,
            min: range.map(|r| r.0),
            max: range.map(|r| r.1),
            choices,
            writable: write_id.is_some() && !locked && !unavailable,
            locked,
            unavailable,
        });
    }

    /// Groupe de seuils multi-niveaux : `items` = (suffixe de clé, libellé, nt).
    #[allow(clippy::too_many_arguments)]
    fn level_group(
        &mut self,
        prefix: &str,
        group: &'static str,
        read_id: u16,
        unit: &'static str,
        scale: LevelScale,
        range: (f64, f64),
        items: &[(&str, &'static str, u8)],
    ) {
        for &(suffix, label, nt) in items {
            let is_delay = matches!(nt & 0x0F, 2 | 4);
            self.add(
                &format!("{prefix}.{suffix}"),
                Screen::ParameterRw,
                group,
                label,
                if is_delay { "ms" } else { unit },
                read_id,
                Some(read_id - 0x30),
                Codec::Level { nt, scale },
                Some(if is_delay { (100.0, 65535.0) } else { range }),
                false,
            );
        }
    }
}

// Ordres d'affichage de BMSTool : tensions (L1, L2, retour 2, délai 2, L3, retour 3, délai 3),
// températures et autres (L1, L2, délai 2, retour 2, L3, délai 3, retour 3), courants (sans retour).
const VOLT_ITEMS: &[(&str, &str, u8)] = &[
    ("l1", "Alarme niveau 1", 0x11),
    ("l2", "Alarme niveau 2", 0x21),
    ("r2", "Retour niveau 2", 0x23),
    ("d2", "Délai niveau 2", 0x22),
    ("l3", "Alarme niveau 3", 0x31),
    ("r3", "Retour niveau 3", 0x33),
    ("d3", "Délai niveau 3", 0x32),
];
const TEMP_ITEMS: &[(&str, &str, u8)] = &[
    ("l1", "Alarme niveau 1", 0x11),
    ("l2", "Alarme niveau 2", 0x21),
    ("d2", "Délai niveau 2", 0x22),
    ("r2", "Retour niveau 2", 0x23),
    ("l3", "Alarme niveau 3", 0x31),
    ("d3", "Délai niveau 3", 0x32),
    ("r3", "Retour niveau 3", 0x33),
];
const CURRENT_ITEMS: &[(&str, &str, u8)] = &[
    ("l1", "Alarme niveau 1", 0x11),
    ("l2", "Alarme niveau 2", 0x21),
    ("d2", "Délai niveau 2", 0x22),
    ("l3", "Alarme niveau 3", 0x31),
    ("d3", "Délai niveau 3", 0x32),
];

fn build() -> Vec<Field> {
    use Codec as C;
    use LevelScale as L;
    use Screen as S;
    let mut b = B { fields: Vec::new() };
    let u8s = |scale: f64, offset: f64| C::U8 { scale, offset };

    // ── Surveillance : versions (pied de page de BMSTool) ────────────────────
    let gv = "Versions";
    b.add("version.hw", S::Monitoring, gv, "Matériel", "", 0x162F, None, C::Text { frames: 2 }, None, false);
    b.add("version.master", S::Monitoring, gv, "Firmware maître", "", 0x1630, None, C::Text { frames: 2 }, None, false);
    b.add("version.platform", S::Monitoring, gv, "Plateforme", "", 0x1631, None, C::Text { frames: 2 }, None, false);

    // ── Équilibrage actif ────────────────────────────────────────────────────
    let g = "Paramètres d'équilibrage actif";
    b.add("ab.switch", S::ActiveBalancing, "Équilibrage actif", "Marche / arrêt", "", 0x1646, Some(0x1645), C::Choice(OFF_ON), None, false);
    b.add("ab.current", S::ActiveBalancing, g, "Courant d'équilibrage", "A", 0x1613, Some(0x1612), C::U16 { scale: 0.1 }, Some((0.0, 10.0)), false);
    b.add("ab.open_volt", S::ActiveBalancing, g, "Tension d'ouverture", "V", 0x16BF, Some(0x168F), C::Level { nt: 0x11, scale: L::Milli }, Some((2.0, 4.5)), false);
    b.add("ab.slope_volt", S::ActiveBalancing, g, "Tension de pente", "V", 0x16D0, Some(0x16A0), C::Level { nt: 0x11, scale: L::Milli }, Some((2.0, 4.5)), false);
    b.add("ab.open_diff", S::ActiveBalancing, g, "Écart d'ouverture", "V", 0x16C0, Some(0x1690), C::Level { nt: 0x11, scale: L::Milli }, Some((0.001, 1.0)), false);
    b.add("ab.sleep", S::ActiveBalancing, g, "Mise en veille de l'équilibrage", "s", 0x1617, Some(0x1616), C::Sleep, Some((10.0, 655_340.0)), false);
    b.add("ab.cell_ov", S::ActiveBalancing, g, "Surtension cellule", "mV", 0x16B0, Some(0x1680), C::Level { nt: 0x21, scale: L::Raw }, Some((1000.0, 5000.0)), false);
    b.add("ab.cell_uv", S::ActiveBalancing, g, "Sous-tension cellule", "mV", 0x16B2, Some(0x1682), C::Level { nt: 0x21, scale: L::Raw }, Some((1000.0, 5000.0)), false);
    b.add("ab.temp_high", S::ActiveBalancing, g, "Température trop haute", "°C", 0x16B7, Some(0x1687), C::Level { nt: 0x21, scale: L::Temp }, Some((-40.0, 125.0)), false);
    b.add("ab.temp_low", S::ActiveBalancing, g, "Température trop basse", "°C", 0x16B9, Some(0x1689), C::Level { nt: 0x21, scale: L::Temp }, Some((-40.0, 125.0)), false);
    b.add("ab.version", S::ActiveBalancing, "Équilibrage actif", "Version (SW V)", "", 0x1647, None, C::Text { frames: 2 }, None, false);

    // ── Parameter RW ─────────────────────────────────────────────────────────
    b.level_group("cell_ov", "Surtension cellule", 0x16B0, "mV", L::Raw, (1000.0, 5000.0), VOLT_ITEMS);
    b.level_group("pack_ov", "Surtension pack", 0x16B1, "V", L::Tenth, (10.0, 200.0), VOLT_ITEMS);
    b.level_group("cell_uv", "Sous-tension cellule", 0x16B2, "mV", L::Raw, (1000.0, 5000.0), VOLT_ITEMS);
    b.level_group("pack_uv", "Sous-tension pack", 0x16B3, "V", L::Tenth, (10.0, 200.0), VOLT_ITEMS);
    b.level_group("chg_oc", "Surintensité de charge", 0x16B4, "A", L::ChargeCurrent, (1.0, 2999.0), CURRENT_ITEMS);
    b.level_group("dsg_oc", "Surintensité de décharge", 0x16B5, "A", L::DischargeCurrent, (1.0, 3000.0), CURRENT_ITEMS);
    b.level_group("chg_ot", "Température de charge haute", 0x16B6, "°C", L::Temp, (-40.0, 125.0), TEMP_ITEMS);
    b.level_group("chg_ut", "Température de charge basse", 0x16B8, "°C", L::Temp, (-40.0, 125.0), TEMP_ITEMS);
    b.level_group("dsg_ot", "Température de décharge haute", 0x16B7, "°C", L::Temp, (-40.0, 125.0), TEMP_ITEMS);
    b.level_group("dsg_ut", "Température de décharge basse", 0x16B9, "°C", L::Temp, (-40.0, 125.0), TEMP_ITEMS);
    let gp = "Équilibrage passif";
    b.add("pb.open_volt", S::ParameterRw, gp, "Tension d'ouverture", "V", 0x16BF, Some(0x168F), C::Level { nt: 0x11, scale: L::Milli }, Some((2.0, 4.5)), false);
    b.add("pb.open_diff", S::ParameterRw, gp, "Écart d'ouverture", "V", 0x16C0, Some(0x1690), C::Level { nt: 0x11, scale: L::Milli }, Some((0.001, 1.0)), false);
    b.level_group("diff_v", "Écart de tension trop grand", 0x16BA, "mV", L::Raw, (1.0, 2000.0), TEMP_ITEMS);
    b.level_group("diff_t", "Écart de température excessif", 0x16BB, "°C", L::Raw, (1.0, 100.0), TEMP_ITEMS);
    b.level_group("soc_low", "SOC trop bas", 0x16BC, "%", L::Tenth, (0.0, 100.0), TEMP_ITEMS);
    b.level_group("mos_ot", "Température MOS trop haute", 0x16BD, "°C", L::Temp, (-40.0, 150.0), TEMP_ITEMS);
    b.level_group("amb_ot", "Température ambiante trop haute", 0x16BE, "°C", L::Temp, (-40.0, 150.0), TEMP_ITEMS);
    let gs = "Calibration du SOC (tensions)";
    b.add("soc_cal.v0", S::ParameterRw, gs, "Tension à 0 %", "mV", 0x171D, Some(0x171C), C::SocCalib { item: 1 }, Some((2000.0, 4000.0)), false);
    b.add("soc_cal.t0", S::ParameterRw, gs, "Délai à 0 %", "ms", 0x171D, Some(0x171C), C::SocCalib { item: 2 }, Some((100.0, 65535.0)), false);
    b.add("soc_cal.v100", S::ParameterRw, gs, "Tension à 100 %", "mV", 0x171D, Some(0x171C), C::SocCalib { item: 3 }, Some((2000.0, 4000.0)), false);
    b.add("soc_cal.t100", S::ParameterRw, gs, "Délai à 100 %", "ms", 0x171D, Some(0x171C), C::SocCalib { item: 4 }, Some((100.0, 65535.0)), false);
    b.add("rtc", S::ParameterRw, "Horloge", "Heure du BMS", "", 0x161B, Some(0x161A), C::Clock, None, false);
    b.add("restore_default", S::ParameterRw, "Horloge", "Restaurer les réglages d'usine", "", 0, None, C::Unavailable, None, true);

    // ── Manufacturing (colonne gauche puis droite, comme BMSTool) ────────────
    let gm = "Fabrication";
    let gd = "Affichage (non réglable par le CAN)";
    let gc = "Configuration";
    b.add("board_no", S::Manufacturing, gm, "Numéro de carte", "", 0x1601, Some(0x1600), u8s(1.0, 0.0), Some((0.0, 16.0)), true);
    b.add("rated_cap", S::Manufacturing, gm, "Capacité nominale", "Ah", 0x1607, Some(0x1606), C::U32 { scale: 0.001 }, Some((0.0, 10_000.0)), false);
    b.add("actual_cap", S::Manufacturing, gm, "Capacité réelle", "Ah", 0x1609, Some(0x1608), C::U32 { scale: 0.001 }, Some((0.0, 10_000.0)), false);
    b.add("total_chg", S::Manufacturing, gm, "Cumul de charge", "Ah", 0x160B, Some(0x160A), C::U32 { scale: 0.001 }, Some((0.0, 4_000_000.0)), false);
    b.add("total_dsg", S::Manufacturing, gm, "Cumul de décharge", "Ah", 0x160D, Some(0x160C), C::U32 { scale: 0.001 }, Some((0.0, 4_000_000.0)), false);
    b.add("drift_current", S::Manufacturing, gm, "Courant de repos (drift)", "A", 0x1619, Some(0x1618), u8s(0.1, 0.0), Some((0.0, 10.0)), false);
    b.add("limit_current", S::Manufacturing, gm, "Courant de limitation", "A", 0x1629, Some(0x1628), u8s(0.1, 0.0), Some((0.0, 25.5)), false);
    b.add("soc", S::Manufacturing, gm, "SOC", "%", 0, Some(0x161E), C::LiveSoc, Some((0.0, 100.0)), false);
    b.add("heat_on", S::Manufacturing, gm, "Chauffage : mise en marche", "°C", 0x160F, Some(0x160E), u8s(1.0, -40.0), Some((-40.0, 80.0)), false);
    b.add("heat_off", S::Manufacturing, gm, "Chauffage : arrêt", "°C", 0x1611, Some(0x1610), u8s(1.0, -40.0), Some((-40.0, 80.0)), false);
    b.add("self_consumption", S::Manufacturing, gm, "Autoconsommation", "mA", 0x165D, Some(0x165C), C::U16 { scale: 1.0 }, Some((0.0, 65535.0)), false);
    b.add("fan_on_temp", S::Manufacturing, gm, "Démarrage du ventilateur", "°C", 0x1657, Some(0x1656), u8s(1.0, -40.0), Some((-40.0, 150.0)), false);
    b.add("soh_coef", S::Manufacturing, gm, "Coefficient SOH", "%", 0x1627, Some(0x1626), u8s(0.1, 0.0), Some((0.0, 25.5)), false);
    b.add("battery_pd", S::Manufacturing, gm, "Date de fabrication", "", 0x165B, None, C::Date, None, false);
    b.add("sn", S::Manufacturing, gm, "Numéro de série", "", 0x1633, None, C::Text { frames: 5 }, None, true);
    for (key, label) in [
        ("off_screen", "Durée avant extinction de l'écran"),
        ("shutdown", "Durée avant arrêt"),
        ("buzzer_switch", "Buzzer"),
        ("brightness", "Luminosité du rétroéclairage"),
        ("language", "Langue des annonces"),
        ("backlight", "Mode du rétroéclairage"),
    ] {
        b.add(key, S::Manufacturing, gd, label, "", 0, None, C::Unavailable, None, false);
    }
    b.add("cells", S::Manufacturing, gc, "Nombre de cellules", "", 0x1603, Some(0x1602), C::PerBmu, None, true);
    b.add("ntc", S::Manufacturing, gc, "Nombre de sondes", "", 0x1605, Some(0x1604), C::PerBmu, None, true);
    b.add("sleep", S::Manufacturing, gc, "Mise en veille", "s", 0x1617, Some(0x1616), C::Sleep, Some((10.0, 655_340.0)), false);
    b.add("sc_accel", S::Manufacturing, gc, "Court-circuit accéléré", "", 0x164F, Some(0x164E), C::Choice(OFF_ON), None, true);
    b.add("current_sampling", S::Manufacturing, gc, "Mesure du courant", "", 0x164B, Some(0x164A), C::Choice(CURRENT_SAMPLING), None, false);
    b.add("buzzer_alarm", S::Manufacturing, gc, "Alarme sonore", "", 0x1644, Some(0x1643), C::Choice(OFF_ON), None, false);
    b.add("battery_type", S::Manufacturing, gc, "Type de batterie", "", 0x161D, Some(0x161C), C::Choice(BATTERY_TYPE), None, true);
    b.add("key_logic", S::Manufacturing, gc, "Logique de la clé", "", 0x1621, Some(0x1620), C::Choice(KEY_LOGIC), None, false);
    b.add("inverter_brand", S::Manufacturing, gc, "Marque d'onduleur", "", 0x1623, Some(0x1622), C::Choice(INVERTER_BRAND), None, false);
    b.add("inverter_port", S::Manufacturing, gc, "Port de l'onduleur", "", 0x1625, Some(0x1624), C::Choice(INVERTER_PORT), None, false);
    b.add("can_res", S::Manufacturing, gc, "Résistance de fin de bus CAN", "", 0x1640, Some(0x163F), C::Choice(OFF_ON), None, false);
    b.add("rs485_res", S::Manufacturing, gc, "Résistance de fin de bus RS485", "", 0x1642, Some(0x1641), C::Choice(OFF_ON), None, false);
    b.add("active_balance", S::Manufacturing, gc, "Équilibrage actif", "", 0x1709, Some(0x1708), C::Choice(OFF_ON), None, false);
    b.add("limit_module", S::Manufacturing, gc, "Module de limitation", "", 0x1707, Some(0x1706), C::Choice(OFF_ON), None, false);
    b.add("tt_protocol", S::Manufacturing, gc, "Protocole TT", "", 0x170F, Some(0x170E), C::Choice(TT_PROTOCOL), None, false);
    b.add("tc_protocol", S::Manufacturing, gc, "Protocole TC", "", 0x1713, Some(0x1712), C::Choice(OFF_ON), None, false);
    b.add("golf_car", S::Manufacturing, gc, "Voiturette de golf", "", 0x171B, Some(0x171A), C::Choice(GOLF_CAR), None, false);
    b.add("one_line", S::Manufacturing, gc, "Communication monofil", "", 0x1715, Some(0x1714), C::Choice(ONE_LINE), None, false);
    // 0x1663 (lecture) : aucune réponse des cartes DL-WNT (02/12/2026) → non vérifiable.
    b.add("cap_learn", S::Manufacturing, gc, "Apprentissage de capacité", "", 0, None, C::Unavailable, None, false);

    // ── Engineering : réglages (les commandes sont dans `COMMANDS`) ──────────
    let ge = "Réglages d'ingénierie";
    // 0x165F (lecture) : aucune réponse des cartes DL-WNT (02/12/2026) → non vérifiable.
    b.add("heat_force", S::Engineering, ge, "Chauffage forcé", "", 0, None, C::Unavailable, None, false);
    b.add("fan_force", S::Engineering, ge, "Ventilateur forcé", "", 0x1705, Some(0x1704), C::Choice(OFF_ON), None, false);
    b.add("sc_current", S::Engineering, ge, "Déclenchement court-circuit", "A", 0x16C1, Some(0x1691), C::Level { nt: 0x11, scale: L::Raw }, None, true);
    b.add("sc_delay", S::Engineering, ge, "Délai court-circuit", "µs", 0x16C1, Some(0x1691), C::Level { nt: 0x12, scale: L::Raw }, None, true);
    b.add("sampling_res", S::Engineering, ge, "Résistance de mesure", "mΩ", 0x1615, Some(0x1614), C::U16 { scale: 0.001 }, None, true);
    b.add("bt_dbm", S::Engineering, ge, "Puissance Bluetooth", "dBm", 0, None, C::Unavailable, None, true);
    b.fields
}

/// Catalogue complet (construit une fois).
pub fn catalog() -> &'static [Field] {
    static CATALOG: OnceLock<Vec<Field>> = OnceLock::new();
    CATALOG.get_or_init(build)
}

pub fn field(key: &str) -> Option<&'static Field> {
    catalog().iter().find(|f| f.key == key)
}

// =============================================================================
// Commandes (écran Engineering)
// =============================================================================

#[derive(Debug, Clone, Serialize)]
pub struct Command {
    pub key: &'static str,
    pub label: &'static str,
    #[serde(skip)]
    pub id: u16,
    #[serde(skip)]
    pub data: u8,
    /// Avertissement affiché dans la confirmation.
    pub warning: &'static str,
}

pub const COMMANDS: &[Command] = &[
    Command { key: "chg_mos_on", label: "MOS de charge : marche", id: 0x162A, data: 1, warning: "Le pack pourra de nouveau être chargé." },
    Command { key: "chg_mos_off", label: "MOS de charge : arrêt", id: 0x162A, data: 0, warning: "Le pack ne pourra plus être chargé jusqu'à la remise en marche." },
    Command { key: "dsg_mos_on", label: "MOS de décharge : marche", id: 0x162C, data: 1, warning: "Le pack pourra de nouveau être déchargé." },
    Command { key: "dsg_mos_off", label: "MOS de décharge : arrêt", id: 0x162C, data: 0, warning: "Le pack ne fournira plus de courant jusqu'à la remise en marche." },
    Command { key: "balance_on", label: "Équilibrage : marche", id: 0x163E, data: 1, warning: "" },
    Command { key: "balance_off", label: "Équilibrage : arrêt", id: 0x163E, data: 0, warning: "" },
    Command { key: "limit_on", label: "Limitation de courant : marche", id: 0x1649, data: 1, warning: "" },
    Command { key: "limit_off", label: "Limitation de courant : arrêt", id: 0x1649, data: 0, warning: "" },
    Command { key: "heat_force_on", label: "Chauffage forcé : marche", id: 0x165E, data: 1, warning: "Le chauffage du pack est forcé en marche." },
    Command { key: "heat_force_off", label: "Chauffage forcé : arrêt", id: 0x165E, data: 0, warning: "" },
    Command { key: "cap_learn_on", label: "Apprentissage de capacité : marche", id: 0x1662, data: 1, warning: "" },
    Command { key: "cap_learn_off", label: "Apprentissage de capacité : arrêt", id: 0x1662, data: 0, warning: "" },
    Command { key: "reboot", label: "Redémarrer le BMS", id: 0x163A, data: 0, warning: "Le BMS redémarre : quelques secondes d'interruption sur ce pack." },
    Command { key: "sleep", label: "Mettre le BMS en veille", id: 0x163B, data: 0, warning: "Le BMS se met en veille : le pack peut rester hors service jusqu'à son réveil (bouton ou chargeur)." },
    Command { key: "engineer_mode", label: "Mode ingénieur", id: 0x170A, data: 1, warning: "" },
];

pub fn command(key: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.key == key)
}

// =============================================================================
// Requêtes et décodage
// =============================================================================

/// Ce qu'il faut demander au BMS pour lire un champ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReadKey {
    Simple(u16),
    Level(u16, u8),
    Text(u16, u8),
}

impl Field {
    pub fn read_key(&self) -> Option<ReadKey> {
        match self.codec {
            Codec::Unavailable | Codec::LiveSoc => None,
            Codec::Level { nt, .. } => Some(ReadKey::Level(self.read_id, nt)),
            Codec::Text { frames } => Some(ReadKey::Text(self.read_id, frames)),
            _ => Some(ReadKey::Simple(self.read_id)),
        }
    }
}

/// Réponse brute à une lecture.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Frame([u8; 8]),
    Text(String),
}

fn u16_at(d: &[u8; 8], i: usize) -> u16 {
    u16::from_be_bytes([d[i], d[i + 1]])
}

/// Valeur affichable d'un champ à partir de sa réponse.
pub fn decode(field: &Field, reply: &Reply) -> Option<ParamValue> {
    let num = |v: f64| Some(ParamValue::Number(v));
    let d = match reply {
        Reply::Text(s) => return Some(ParamValue::Text(s.clone())),
        Reply::Frame(d) => d,
    };
    match field.codec {
        Codec::U8 { scale, offset } => num(f64::from(d[0]) * scale + offset),
        Codec::U16 { scale } => match u16_at(d, 0) {
            0xFFFF => None,
            v => num(f64::from(v) * scale),
        },
        Codec::U32 { scale } => num(f64::from(u32::from_be_bytes([d[0], d[1], d[2], d[3]])) * scale),
        Codec::Choice(list) => Some(ParamValue::Text(
            list.iter()
                .find(|&&(code, _)| code == d[0])
                .map_or_else(|| format!("code 0x{:02X}", d[0]), |&(_, l)| l.to_string()),
        )),
        Codec::Sleep => match u16_at(d, 0) {
            0xFFFF => Some(ParamValue::Text("Jamais".into())),
            v => num(f64::from(v) * 10.0),
        },
        Codec::Level { nt, scale } => {
            if d[0] != 1 || d[2] != nt {
                return None;
            }
            crate::bms_can_params::decode_level(scale, nt, u16_at(d, 3))
                .map(ParamValue::Number)
        }
        Codec::SocCalib { item } => match u16_at(d, 2 * usize::from(item - 1)) {
            0xFFFF => None,
            v => num(f64::from(v)),
        },
        Codec::Clock => clock_from_reply(d).map(|t| ParamValue::Text(t.to_string())),
        Codec::Date => Some(ParamValue::Text(format!("{:04}-{:02}-{:02}", 2000 + u16::from(d[0]), d[1], d[2]))),
        Codec::PerBmu => Some(ParamValue::Text(format!("{}, {}, {}", d[1], d[2], d[3]))),
        Codec::Text { .. } | Codec::LiveSoc | Codec::Unavailable => None,
    }
}

/// Assemble un texte reçu en plusieurs trames (octet 0 = numéro, 7 caractères ensuite).
pub fn text_from_frames(frames: &[[u8; 8]]) -> String {
    let mut sorted: Vec<&[u8; 8]> = frames.iter().collect();
    sorted.sort_by_key(|f| f[0]);
    sorted
        .iter()
        .flat_map(|f| f[1..].iter().copied())
        .take_while(|&b| b != 0)
        .map(char::from)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Valeur lue d'un champ.
#[derive(Debug, Clone, Serialize)]
pub struct FieldValue {
    pub key: String,
    pub value: Option<ParamValue>,
}

/// Lecture d'un écran entier.
#[derive(Debug, Clone, Serialize)]
pub struct ScreenReading {
    pub values: Vec<FieldValue>,
    /// Requêtes restées sans réponse.
    pub unanswered: usize,
    pub duration_ms: u64,
}

/// Compte rendu d'une écriture.
#[derive(Debug, Clone, Serialize)]
pub struct WriteOutcome {
    pub key: String,
    pub label: String,
    pub before: Option<ParamValue>,
    pub requested: String,
    /// Octet 0 de l'accusé : 1 = accepté ; absent = pas d'accusé.
    pub ack: Option<u8>,
    pub after: Option<ParamValue>,
    /// Accusé 1 et valeur relue identique à la valeur demandée.
    pub verified: bool,
}

/// Compte rendu d'une commande.
#[derive(Debug, Clone, Serialize)]
pub struct CommandOutcome {
    pub key: String,
    pub label: String,
    pub ack: Option<u8>,
}

/// Valeur saisie dans la page : nombre ou libellé d'un choix.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Number(f64),
    Text(String),
}

impl Input {
    pub fn display(&self) -> String {
        match self {
            Self::Number(v) => format!("{v}"),
            Self::Text(t) => t.clone(),
        }
    }

    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        match v {
            serde_json::Value::Number(n) => n.as_f64().map(Self::Number),
            serde_json::Value::String(s) => Some(
                s.trim().replace(',', ".").parse::<f64>().map_or_else(|_| Self::Text(s.trim().to_string()), Self::Number),
            ),
            _ => None,
        }
    }
}

/// Données d'écriture d'un champ, après contrôle de la plage. Erreur lisible sinon.
pub fn encode(field: &Field, input: &Input) -> Result<[u8; 8], String> {
    if !field.writable {
        return Err(format!("« {} » n'est pas modifiable depuis cette page", field.label));
    }
    let number = || match input {
        Input::Number(v) => Ok(*v),
        Input::Text(t) => Err(format!("valeur numérique attendue pour « {} » (reçu « {t} »)", field.label)),
    };
    let in_range = |v: f64| {
        if let (Some(min), Some(max)) = (field.min, field.max) {
            if !(min..=max).contains(&v) {
                return Err(format!("« {} » : {v} hors de la plage {min} à {max} {}", field.label, field.unit));
            }
        }
        Ok(v)
    };
    let raw_u8 = |raw: f64| -> Result<u8, String> {
        let r = raw.round();
        if (0.0..=255.0).contains(&r) { Ok(r as u8) } else { Err(format!("« {} » : valeur hors du format (u8)", field.label)) }
    };
    let raw_u16 = |raw: f64| -> Result<u16, String> {
        let r = raw.round();
        if (0.0..=65535.0).contains(&r) { Ok(r as u16) } else { Err(format!("« {} » : valeur hors du format (u16)", field.label)) }
    };
    let mut d = [0u8; 8];
    match field.codec {
        Codec::U8 { scale, offset } => d[0] = raw_u8((in_range(number()?)? - offset) / scale)?,
        Codec::U16 { scale } => d[..2].copy_from_slice(&raw_u16(in_range(number()?)? / scale)?.to_be_bytes()),
        Codec::U32 { scale } => {
            let r = (in_range(number()?)? / scale).round();
            if !(0.0..=f64::from(u32::MAX)).contains(&r) {
                return Err(format!("« {} » : valeur hors du format (u32)", field.label));
            }
            d[..4].copy_from_slice(&(r as u32).to_be_bytes());
        }
        Codec::Choice(list) => {
            let code = match input {
                Input::Text(t) => list.iter().find(|&&(_, l)| l == t).map(|&(c, _)| c),
                Input::Number(v) => list.iter().find(|&&(c, _)| f64::from(c) == *v).map(|&(c, _)| c),
            };
            d[0] = code.ok_or_else(|| format!("« {} » : choix inconnu", field.label))?;
        }
        Codec::Sleep => {
            let raw = match input {
                Input::Text(t) if t.eq_ignore_ascii_case("jamais") => 0xFFFF,
                _ => raw_u16(in_range(number()?)? / 10.0)?,
            };
            d[..2].copy_from_slice(&raw.to_be_bytes());
        }
        Codec::Level { nt, scale } => {
            let raw = crate::bms_can_params::encode_level(scale, nt, in_range(number()?)?)
                .ok_or_else(|| format!("« {} » : valeur hors du format", field.label))?;
            d[..5].copy_from_slice(&[0xFF, 0x02, nt, (raw >> 8) as u8, raw as u8]);
        }
        Codec::SocCalib { item } => {
            let raw = raw_u16(in_range(number()?)?)?;
            d[..3].copy_from_slice(&[item, (raw >> 8) as u8, raw as u8]);
        }
        Codec::LiveSoc => d[..2].copy_from_slice(&raw_u16(in_range(number()?)? * 10.0)?.to_be_bytes()),
        Codec::Clock | Codec::Date | Codec::Text { .. } | Codec::PerBmu | Codec::Unavailable => {
            return Err(format!("« {} » ne s'écrit pas par ce moyen", field.label));
        }
    }
    Ok(d)
}

/// La valeur relue correspond-elle à la valeur écrite (à un pas d'échelle près) ?
pub fn matches(field: &Field, written: &Input, read: &ParamValue) -> bool {
    let tolerance = match field.codec {
        Codec::U8 { scale, .. } | Codec::U16 { scale } | Codec::U32 { scale } => scale / 2.0 + 1e-9,
        Codec::Level { scale: LevelScale::Tenth | LevelScale::ChargeCurrent | LevelScale::DischargeCurrent, nt } if nt & 0x0F != 2 => 0.051,
        Codec::Level { scale: LevelScale::Milli, nt } if nt & 0x0F != 2 => 0.000_51,
        Codec::Sleep => 5.0,
        Codec::LiveSoc => 1.0,
        _ => 0.5,
    };
    match (written, read) {
        (Input::Number(w), ParamValue::Number(r)) => (w - r).abs() <= tolerance,
        (Input::Text(w), ParamValue::Text(r)) => w == r,
        (Input::Number(w), ParamValue::Text(r)) => match field.codec {
            Codec::Choice(list) => list.iter().any(|&(c, l)| f64::from(c) == *w && l == r),
            _ => false,
        },
        _ => false,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> [u8; 8] {
        let v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().unwrap()
    }

    fn f(key: &str) -> &'static Field {
        field(key).unwrap_or_else(|| panic!("champ {key}"))
    }

    #[test]
    fn catalog_keys_are_unique_and_screens_covered() {
        let mut keys: Vec<&str> = catalog().iter().map(|f| f.key.as_str()).collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n, "clés en double");
        for s in [Screen::Monitoring, Screen::ActiveBalancing, Screen::ParameterRw, Screen::Manufacturing, Screen::Engineering] {
            assert!(catalog().iter().any(|f| f.screen == s), "écran {s:?} vide");
        }
        // Les champs verrouillés ne sont jamais modifiables.
        assert!(catalog().iter().filter(|f| f.locked).all(|f| !f.writable));
        assert!(!f("board_no").writable && !f("battery_type").writable && !f("cells").writable);
    }

    #[test]
    fn decodes_captured_manufacturing_replies() {
        let v = |key: &str, s: &str| decode(f(key), &Reply::Frame(hex(s)));
        assert_eq!(v("rated_cap", "00 04 e2 00 00 00 00 00"), Some(ParamValue::Number(320.0)));
        assert_eq!(v("heat_off", "2d 00 00 00 00 00 00 00"), Some(ParamValue::Number(5.0)));
        assert_eq!(v("fan_on_temp", "55 00 00 00 8b 81 02 08"), Some(ParamValue::Number(45.0)));
        assert_eq!(v("self_consumption", "00 1e 00 00 00 00 00 00"), Some(ParamValue::Number(30.0)));
        assert_eq!(v("battery_pd", "1a 01 13 00 00 00 00 00"), Some(ParamValue::Text("2026-01-19".into())));
        assert_eq!(v("cells", "00 10 00 00 00 00 00 00"), Some(ParamValue::Text("16, 0, 0".into())));
        assert_eq!(v("can_res", "01 00 00 00 00 00 00 00"), Some(ParamValue::Text("ON".into())));
        assert_eq!(v("current_sampling", "00 00 00 00 00 00 00 00"), Some(ParamValue::Text("VADC".into())));
        assert_eq!(v("key_logic", "55 00 00 00 00 00 00 00"), Some(ParamValue::Text("Désactivée".into())));
        assert_eq!(v("sleep", "ff ff 00 00 00 00 00 00"), Some(ParamValue::Text("Jamais".into())));
        assert_eq!(v("drift_current", "14 00 00 00 00 00 00 00"), Some(ParamValue::Number(2.0)));
        let sn = text_from_frames(&[hex("02 31 33 30 30 39 36 39"), hex("01 32 32 37 4c 41 30 38"), hex("03 00 00 00 00 00 00 00")]);
        assert_eq!(sn, "227LA081300969");
    }

    #[test]
    fn decodes_levels_and_soc_calibration() {
        let lv = |key: &str, s: &str| decode(f(key), &Reply::Frame(hex(s)));
        assert_eq!(lv("chg_ut.l1", "01 02 11 00 32 00 00 00"), Some(ParamValue::Number(10.0)));
        assert_eq!(lv("chg_ut.l1", "01 02 21 00 28 00 00 00"), None, "réponse d'un autre niveau");
        assert_eq!(lv("chg_oc.l1", "01 02 11 6f 90 00 00 00"), Some(ParamValue::Number(144.0)));
        assert_eq!(lv("pack_ov.l1", "01 02 11 02 30 00 00 00"), Some(ParamValue::Number(56.0)));
        assert_eq!(lv("pb.open_volt", "01 02 11 0d 48 00 00 00"), Some(ParamValue::Number(3.4)));
        let cal = Reply::Frame(hex("0b 54 0b b8 0d ac 0b b8"));
        assert_eq!(decode(f("soc_cal.v0"), &cal), Some(ParamValue::Number(2900.0)));
        assert_eq!(decode(f("soc_cal.v100"), &cal), Some(ParamValue::Number(3500.0)));
    }

    #[test]
    fn encodes_writes_like_bmstool() {
        let e = |key: &str, v: Input| encode(f(key), &v);
        // Seuils : identifiant d'écriture = lecture − 0x30, données ff 02 NT valeur.
        assert_eq!(f("cell_ov.l1").write_id, Some(0x1680));
        assert_eq!(e("cell_ov.l1", Input::Number(3550.0)), Ok(hex("ff 02 11 0d de 00 00 00")));
        assert_eq!(e("chg_oc.l1", Input::Number(144.0)), Ok(hex("ff 02 11 6f 90 00 00 00")));
        assert_eq!(e("dsg_oc.l1", Input::Number(100.0)), Ok(hex("ff 02 11 79 18 00 00 00")));
        assert_eq!(e("chg_ut.l3", Input::Number(-10.0)), Ok(hex("ff 02 31 00 1e 00 00 00")));
        assert_eq!(e("pack_ov.l2", Input::Number(56.5)), Ok(hex("ff 02 21 02 35 00 00 00")));
        assert_eq!(e("cell_ov.d2", Input::Number(1000.0)), Ok(hex("ff 02 22 03 e8 00 00 00")));
        assert!(e("cell_ov.d2", Input::Number(50.0)).is_err(), "délai < 100 ms");
        // Simples.
        assert_eq!(e("heat_on", Input::Number(0.0)), Ok(hex("28 00 00 00 00 00 00 00")));
        assert_eq!(e("rated_cap", Input::Number(320.0)), Ok(hex("00 04 e2 00 00 00 00 00")));
        assert_eq!(e("soc", Input::Number(53.1)), Ok(hex("02 13 00 00 00 00 00 00")));
        assert_eq!(e("key_logic", Input::Text("Décharge".into())), Ok(hex("5a 00 00 00 00 00 00 00")));
        assert_eq!(e("sleep", Input::Text("Jamais".into())), Ok(hex("ff ff 00 00 00 00 00 00")));
        assert_eq!(e("soc_cal.v100", Input::Number(3500.0)), Ok(hex("03 0d ac 00 00 00 00 00")));
        // Verrouillés et non disponibles.
        assert!(e("board_no", Input::Number(1.0)).is_err());
        assert!(e("battery_type", Input::Text("LiFePO4".into())).is_err());
        assert!(e("buzzer_switch", Input::Text("ON".into())).is_err());
        assert!(e("heat_on", Input::Number(95.0)).is_err(), "hors plage");
    }

    #[test]
    fn readback_comparison() {
        assert!(matches(f("pack_ov.l1"), &Input::Number(56.0), &ParamValue::Number(56.0)));
        assert!(matches(f("key_logic"), &Input::Text("Décharge".into()), &ParamValue::Text("Décharge".into())));
        assert!(!matches(f("cell_ov.l1"), &Input::Number(3550.0), &ParamValue::Number(3600.0)));
        assert!(matches(f("pb.open_volt"), &Input::Number(3.4), &ParamValue::Number(3.4)));
    }
}
