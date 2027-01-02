//! Logique pure : carte des attributs d'un nœud -> type d'appareil et état JSON
//! réduit publié sur MQTT. Aucun accès réseau ici, tout est testable.

use std::collections::BTreeMap;

use matter_codec::Tag;
use matter_controller::Value;
use serde::Serialize;
use serde_json::{json, Map, Value as Json};

/// (endpoint, cluster, attribut).
pub type AttrKey = (u16, u32, u32);
/// Dernière valeur connue de chaque attribut d'un nœud.
pub type AttrMap = BTreeMap<AttrKey, Value>;

pub const CL_DESCRIPTOR: u32 = 0x001D;
pub const CL_BASIC: u32 = 0x0028;
pub const CL_POWER_SOURCE: u32 = 0x002F;
pub const CL_GENERAL_DIAG: u32 = 0x0033;
pub const CL_THREAD_DIAG: u32 = 0x0035;
pub const CL_WIFI_DIAG: u32 = 0x0036;
pub const CL_SWITCH: u32 = 0x003B;
pub const CL_AIR_QUALITY: u32 = 0x005B;
pub const CL_SMOKE_CO: u32 = 0x005C;
pub const CL_OPCREDS: u32 = 0x003E;
pub const CL_BOOLEAN_STATE: u32 = 0x0045;
pub const CL_ICD: u32 = 0x0046;
pub const CL_ONOFF: u32 = 0x0006;
pub const CL_LEVEL: u32 = 0x0008;
pub const CL_EPM: u32 = 0x0090;
pub const CL_EEM: u32 = 0x0091;
pub const CL_DOOR_LOCK: u32 = 0x0101;
pub const CL_COLOR: u32 = 0x0300;
pub const CL_ILLUMINANCE: u32 = 0x0400;
pub const CL_TEMPERATURE: u32 = 0x0402;
pub const CL_PRESSURE: u32 = 0x0403;
pub const CL_HUMIDITY: u32 = 0x0405;
pub const CL_OCCUPANCY: u32 = 0x0406;
pub const CL_CO_PPM: u32 = 0x040C;
pub const CL_CO2: u32 = 0x040D;
pub const CL_PM25: u32 = 0x042A;

/// Types d'appareil dont l'état est porté par `BooleanState` (le sens dépend du type).
const DT_CONTACT: u32 = 0x0015;
const DT_FREEZE: u32 = 0x0041;
const DT_LEAK: u32 = 0x0043;
const DT_RAIN: u32 = 0x0044;

/// Famille d'appareil, une par onglet de la page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Détecteur de fumée et de monoxyde de carbone.
    Alarm,
    /// Détecteur d'eau : fuite, gel, pluie.
    Leak,
    Lock,
    Light,
    Plug,
    Switch,
    Occupancy,
    Contact,
    /// Qualité de l'air (CO₂, particules).
    Air,
    Climate,
    Illuminance,
    Other,
}

impl Kind {
    /// Famille d'un type d'appareil Matter (Device Library), `None` pour les
    /// types utilitaires (nœud racine, source d'alimentation, OTA…).
    #[must_use]
    pub fn from_device_type(dt: u32) -> Option<Self> {
        match dt {
            0x0076 => Some(Self::Alarm),
            DT_LEAK | DT_FREEZE | DT_RAIN => Some(Self::Leak),
            0x002C => Some(Self::Air),
            0x000A => Some(Self::Lock),
            0x0100 | 0x0101 | 0x010C | 0x010D => Some(Self::Light),
            0x010A | 0x010B => Some(Self::Plug),
            0x000F => Some(Self::Switch),
            0x0107 => Some(Self::Occupancy),
            DT_CONTACT => Some(Self::Contact),
            0x0302 | 0x0305 | 0x0307 => Some(Self::Climate),
            0x0106 => Some(Self::Illuminance),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- valeurs TLV

#[must_use]
pub fn num(v: &Value) -> Option<f64> {
    match v {
        #[allow(clippy::cast_precision_loss)]
        Value::Uint(u) => Some(*u as f64),
        #[allow(clippy::cast_precision_loss)]
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(f64::from(*f)),
        Value::Double(d) => Some(*d),
        _ => None,
    }
}

#[must_use]
pub fn uint(v: &Value) -> Option<u64> {
    match v {
        Value::Uint(u) => Some(*u),
        Value::Int(i) => u64::try_from(*i).ok(),
        _ => None,
    }
}

#[must_use]
pub fn boolean(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

#[must_use]
pub fn text(v: &Value) -> Option<&str> {
    match v {
        Value::Utf8(s) => Some(s.as_str()),
        _ => None,
    }
}

/// Membre `ctx` d'une structure TLV.
#[must_use]
pub fn field(v: &Value, ctx: u8) -> Option<&Value> {
    match v {
        Value::Structure(m) | Value::List(m) => {
            m.iter().find(|(t, _)| *t == Tag::Context(ctx)).map(|(_, v)| v)
        }
        _ => None,
    }
}

/// Éléments d'un tableau (ou d'une liste) TLV.
#[must_use]
pub fn items(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::List(l) => l.iter().map(|(_, v)| v).collect(),
        _ => Vec::new(),
    }
}

fn round(x: f64, decimals: i32) -> f64 {
    let p = 10f64.powi(decimals);
    (x * p).round() / p
}

/// Adresse étendue Thread (u64) au format hexadécimal de l'OTBR.
#[must_use]
pub fn ext_hex(v: &Value) -> Option<String> {
    match v {
        Value::Uint(u) => Some(format!("{u:016x}")),
        Value::Bytes(b) if b.len() == 8 => Some(b.iter().fold(String::with_capacity(16), |mut s, x| {
            use std::fmt::Write;
            let _ = write!(s, "{x:02x}");
            s
        })),
        _ => None,
    }
}

// ------------------------------------------------------------- lecture carte

/// Plus petit endpoint portant au moins un attribut du cluster.
#[must_use]
pub fn first_ep(map: &AttrMap, cluster: u32) -> Option<u16> {
    map.keys().filter(|k| k.1 == cluster).map(|k| k.0).min()
}

/// Plus petit endpoint portant cet attribut précis.
#[must_use]
pub fn first_ep_with(map: &AttrMap, cluster: u32, attr: u32) -> Option<u16> {
    map.keys().filter(|k| k.1 == cluster && k.2 == attr).map(|k| k.0).min()
}

fn get(map: &AttrMap, ep: u16, cluster: u32, attr: u32) -> Option<&Value> {
    map.get(&(ep, cluster, attr))
}

/// Adresses IPv6 annoncées par l'appareil (`GeneralDiagnostics.NetworkInterfaces`, champ 6
/// de chaque interface), sans lien local, multicast ni doublon, dans l'ordre de l'appareil.
#[must_use]
pub fn ipv6_addresses(map: &AttrMap) -> Vec<std::net::Ipv6Addr> {
    let mut out = Vec::new();
    let Some(list) = first_ep_with(map, CL_GENERAL_DIAG, 0).and_then(|ep| get(map, ep, CL_GENERAL_DIAG, 0))
    else {
        return out;
    };
    for iface in items(list) {
        for a in field(iface, 6).map(items).unwrap_or_default() {
            let Value::Bytes(b) = a else { continue };
            let Ok(raw) = <[u8; 16]>::try_from(b.as_slice()) else { continue };
            let ip = std::net::Ipv6Addr::from(raw);
            let link_local = ip.segments()[0] & 0xffc0 == 0xfe80;
            if !link_local && !ip.is_multicast() && !ip.is_unspecified() && !ip.is_loopback() && !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

/// Extended PAN ID du réseau Thread de l'appareil (`ThreadNetworkDiagnostics`, attribut 4).
/// Sert seulement à vérifier qu'un jeu de données est celui du réseau des appareils : jamais
/// publié ni journalisé.
#[must_use]
pub fn thread_ext_pan_id(map: &AttrMap) -> Option<u64> {
    let ep = first_ep_with(map, CL_THREAD_DIAG, 4)?;
    get(map, ep, CL_THREAD_DIAG, 4).and_then(uint)
}

/// Types d'appareil déclarés par endpoint (Descriptor `DeviceTypeList`).
#[must_use]
pub fn device_types(map: &AttrMap) -> BTreeMap<u16, Vec<u32>> {
    let mut out = BTreeMap::new();
    for ((ep, cl, at), v) in map {
        if *cl == CL_DESCRIPTOR && *at == 0 {
            let dts: Vec<u32> = items(v)
                .into_iter()
                .filter_map(|s| field(s, 0).and_then(uint))
                .filter_map(|d| u32::try_from(d).ok())
                .collect();
            out.insert(*ep, dts);
        }
    }
    out
}

/// Familles de l'appareil, de la plus prioritaire à la moins prioritaire.
/// Repli sur les clusters présents si la liste des types n'est pas encore lue.
#[must_use]
pub fn classify(map: &AttrMap) -> Vec<Kind> {
    let mut kinds: Vec<Kind> = device_types(map)
        .values()
        .flatten()
        .filter_map(|d| Kind::from_device_type(*d))
        .collect();
    if kinds.is_empty() {
        let has = |c| first_ep(map, c).is_some();
        if has(CL_SMOKE_CO) {
            kinds.push(Kind::Alarm);
        }
        if has(CL_AIR_QUALITY) || has(CL_CO2) {
            kinds.push(Kind::Air);
        }
        if has(CL_DOOR_LOCK) {
            kinds.push(Kind::Lock);
        }
        if has(CL_ONOFF) && (has(CL_LEVEL) || has(CL_COLOR)) {
            kinds.push(Kind::Light);
        } else if has(CL_ONOFF) {
            kinds.push(Kind::Plug);
        }
        if has(CL_SWITCH) {
            kinds.push(Kind::Switch);
        }
        if has(CL_OCCUPANCY) {
            kinds.push(Kind::Occupancy);
        }
        if has(CL_BOOLEAN_STATE) {
            kinds.push(Kind::Contact);
        }
        if has(CL_TEMPERATURE) || has(CL_HUMIDITY) || has(CL_PRESSURE) {
            kinds.push(Kind::Climate);
        }
        if has(CL_ILLUMINANCE) {
            kinds.push(Kind::Illuminance);
        }
    }
    kinds.sort();
    kinds.dedup();
    if kinds.is_empty() {
        kinds.push(Kind::Other);
    }
    kinds
}

/// Appareil endormi : rapports espacés, normal. Le rôle Thread fait foi quand il est connu
/// (2 = enfant endormi ; 3 et plus = enfant éveillé, REED, routeur, leader). Le cluster
/// ICD Management ne sert qu'en repli (pas de diagnostic Thread, ou rôle non attribué) : un
/// firmware peut le garder alors que l'ICD est désactivé (Thingy:53, enfant toujours éveillé).
#[must_use]
pub fn is_sleepy(map: &AttrMap) -> bool {
    match get(map, 0, CL_THREAD_DIAG, 1).and_then(uint) {
        Some(2) => true,
        Some(r) if r >= 3 => false,
        _ => first_ep(map, CL_ICD).is_some(),
    }
}

// ------------------------------------------------------------- état réduit

/// Valeurs utiles de l'appareil (unités SI), seulement celles présentes.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn derive_values(map: &AttrMap) -> Map<String, Json> {
    let mut v = Map::new();
    let mut put = |k: &str, j: Json| {
        v.insert(k.to_owned(), j);
    };

    if let Some(ep) = first_ep_with(map, CL_ONOFF, 0) {
        if let Some(b) = get(map, ep, CL_ONOFF, 0).and_then(boolean) {
            put("on", json!(b));
        }
        put("onoff_ep", json!(ep));
    }
    if let Some(ep) = first_ep_with(map, CL_LEVEL, 0) {
        if let Some(l) = get(map, ep, CL_LEVEL, 0).and_then(uint) {
            put("level", json!(l));
            #[allow(clippy::cast_precision_loss)]
            put("brightness_pct", json!(round(l as f64 * 100.0 / 254.0, 0)));
        }
        put("level_ep", json!(ep));
    }
    if let Some(ep) = first_ep(map, CL_COLOR) {
        if let Some(m) = get(map, ep, CL_COLOR, 7).and_then(uint).filter(|m| *m > 0) {
            put("color_temp_mireds", json!(m));
            #[allow(clippy::cast_precision_loss)]
            put("color_temp_k", json!(round(1.0e6 / m as f64, 0)));
        }
        if let Some(x) = get(map, ep, CL_COLOR, 0x400B).and_then(uint) {
            put("ct_min_mireds", json!(x));
        }
        if let Some(x) = get(map, ep, CL_COLOR, 0x400C).and_then(uint) {
            put("ct_max_mireds", json!(x));
        }
        let modes = color_modes(map, ep);
        if !modes.is_empty() {
            put("color_modes", json!(modes));
        }
        // ColorMode : 0 teinte/saturation, 1 xy, 2 température de couleur.
        if let Some(m) = get(map, ep, CL_COLOR, 8).and_then(uint) {
            put("color_mode", json!(["hs", "xy", "ct"].get(usize::try_from(m).unwrap_or(9)).copied()));
        }
        let at = |a: u32| get(map, ep, CL_COLOR, a).and_then(num);
        if let (Some(x), Some(y)) = (at(3), at(4)) {
            put("color_x", json!(round(x / 65_536.0, 4)));
            put("color_y", json!(round(y / 65_536.0, 4)));
        }
        if let (Some(h), Some(s)) = (at(0), at(1)) {
            put("hue_deg", json!(round(h * 360.0 / 254.0, 1)));
            put("saturation_pct", json!(round(s * 100.0 / 254.0, 1)));
        }
        put("color_ep", json!(ep));
    }

    if let Some(ep) = first_ep(map, CL_EPM) {
        let scaled = |a: u32| get(map, ep, CL_EPM, a).and_then(num);
        if let Some(p) = scaled(8) {
            put("power_w", json!(round(p / 1000.0, 1)));
        }
        if let Some(u) = scaled(4).or_else(|| scaled(11)) {
            put("voltage_v", json!(round(u / 1000.0, 1)));
        }
        if let Some(i) = scaled(5).or_else(|| scaled(12)) {
            put("current_a", json!(round(i / 1000.0, 3)));
        }
        if let Some(f) = scaled(14) {
            // La spécification donne des mHz ; les prises GRILLPLATS (logiciel 1.4.12)
            // envoient des Hz (50). Un secteur sous 1 Hz n'existe pas : valeur prise en Hz.
            let hz = if f > 0.0 && f < 1000.0 { f } else { f / 1000.0 };
            put("frequency_hz", json!(round(hz, 2)));
        }
    }
    if let Some(ep) = first_ep_with(map, CL_EEM, 1) {
        if let Some(mwh) = get(map, ep, CL_EEM, 1).and_then(|s| field(s, 0)).and_then(num) {
            put("energy_kwh", json!(round(mwh / 1.0e6, 3)));
        }
    }

    if let Some(ep) = first_ep_with(map, CL_OCCUPANCY, 0) {
        if let Some(o) = get(map, ep, CL_OCCUPANCY, 0).and_then(uint) {
            put("occupied", json!(o & 1 == 1));
        }
    }
    if let Some(ep) = first_ep_with(map, CL_ILLUMINANCE, 0) {
        match get(map, ep, CL_ILLUMINANCE, 0).and_then(num) {
            Some(x) if x >= 1.0 => {
                put("illuminance_lx", json!(round(10f64.powf((x - 1.0) / 10_000.0), 1)));
            }
            Some(_) => put("illuminance_lx", json!(0.0)),
            None => {}
        }
    }
    for (key, state) in boolean_states(map) {
        put(key, json!(state));
    }
    if let Some(ep) = first_ep(map, CL_SMOKE_CO) {
        let at = |a: u32| get(map, ep, CL_SMOKE_CO, a).and_then(uint);
        // AlarmStateEnum : 0 normal, 1 avertissement, 2 critique. Un essai (bouton de test)
        // n'est pas une alarme : il est publié à part.
        for (key, a) in [("smoke", 1u32), ("co", 2)] {
            if let Some(x) = at(a) {
                put(key, json!(x > 0));
            }
        }
        if let Some(x) = at(0) {
            put("alarm_state", json!(alarm_state_name(x)));
        }
        if let Some(x) = at(3) {
            put("battery_low", json!(x > 0));
        }
        for (key, a) in [("testing", 5u32), ("device_fault", 6)] {
            if let Some(b) = get(map, ep, CL_SMOKE_CO, a).and_then(boolean) {
                put(key, json!(b));
            }
        }
        if let Some(x) = at(7) {
            put("end_of_life", json!(x > 0));
        }
    }
    if let Some(x) = first_ep_with(map, CL_AIR_QUALITY, 0).and_then(|ep| get(map, ep, CL_AIR_QUALITY, 0)).and_then(uint) {
        let names = ["unknown", "good", "fair", "moderate", "poor", "very_poor", "extremely_poor"];
        put("air_quality", json!(names.get(usize::try_from(x).unwrap_or(0)).copied().unwrap_or("unknown")));
    }
    for (key, cluster, unit, decimals) in
        [("co2_ppm", CL_CO2, 0u64, 0), ("co_ppm", CL_CO_PPM, 0, 1), ("pm25_ugm3", CL_PM25, 4, 1)]
    {
        if let Some(x) = concentration(map, cluster, unit) {
            put(key, json!(round(x, decimals)));
        }
    }
    if let Some(ep) = first_ep_with(map, CL_TEMPERATURE, 0) {
        if let Some(t) = get(map, ep, CL_TEMPERATURE, 0).and_then(num) {
            put("temperature_c", json!(round(t / 100.0, 2)));
        }
    }
    if let Some(ep) = first_ep_with(map, CL_HUMIDITY, 0) {
        if let Some(h) = get(map, ep, CL_HUMIDITY, 0).and_then(num) {
            put("humidity_pct", json!(round(h / 100.0, 1)));
        }
    }
    if let Some(ep) = first_ep_with(map, CL_PRESSURE, 0) {
        if let Some(p) = get(map, ep, CL_PRESSURE, 0).and_then(num) {
            put("pressure_hpa", json!(round(p, 1)));
        }
    }
    if let Some(ep) = first_ep_with(map, CL_POWER_SOURCE, 0x0C)
        .or_else(|| first_ep_with(map, CL_POWER_SOURCE, 0x0B))
    {
        if let Some(p) = get(map, ep, CL_POWER_SOURCE, 0x0C).and_then(num) {
            put("battery_pct", json!(round(p / 2.0, 0)));
        }
        if let Some(mv) = get(map, ep, CL_POWER_SOURCE, 0x0B).and_then(num) {
            put("battery_v", json!(round(mv / 1000.0, 2)));
        }
    }
    if let Some(ep) = first_ep_with(map, CL_DOOR_LOCK, 0) {
        let s = match get(map, ep, CL_DOOR_LOCK, 0).and_then(uint) {
            Some(0) => "not_fully_locked",
            Some(1) => "locked",
            Some(2) => "unlocked",
            Some(3) => "unlatched",
            _ => "unknown",
        };
        put("lock_state", json!(s));
    }

    let switches: Vec<Json> = switch_endpoints(map)
        .into_iter()
        .map(|ep| {
            json!({
                "ep": ep,
                "positions": get(map, ep, CL_SWITCH, 0).and_then(uint),
                "position": get(map, ep, CL_SWITCH, 1).and_then(uint),
            })
        })
        .collect();
    if !switches.is_empty() {
        put("switches", Json::Array(switches));
    }
    if let Some(r) = get(map, 0, CL_WIFI_DIAG, 4).and_then(num) {
        put("wifi_rssi_dbm", json!(r));
    }
    if let Some(n) = get(map, 0, CL_GENERAL_DIAG, 1).and_then(uint) {
        put("reboot_count", json!(n));
    }
    v
}

/// États `BooleanState` nommés selon le type d'appareil de leur endpoint. Contact : vrai =
/// fermé. Fuite, gel, pluie : vrai = détecté. Sans type connu : contact.
fn boolean_states(map: &AttrMap) -> Vec<(&'static str, bool)> {
    let types = device_types(map);
    let mut out: Vec<(&'static str, bool)> = Vec::new();
    for ((ep, _, _), v) in map.iter().filter(|(k, _)| k.1 == CL_BOOLEAN_STATE && k.2 == 0) {
        let Some(b) = boolean(v) else { continue };
        let of = |t: u32| types.get(ep).is_some_and(|l| l.contains(&t));
        let key = if of(DT_LEAK) {
            "leak"
        } else if of(DT_FREEZE) {
            "freeze"
        } else if of(DT_RAIN) {
            "rain"
        } else {
            "contact_closed"
        };
        match out.iter_mut().find(|(k, _)| *k == key) {
            // Plusieurs sondes d'eau : une seule mouillée suffit. Contact : le premier fait foi.
            Some(seen) if key != "contact_closed" => seen.1 |= b,
            Some(_) => {}
            None => out.push((key, b)),
        }
    }
    out
}

/// État affiché par un détecteur de fumée ou de CO (`ExpressedStateEnum`).
fn alarm_state_name(x: u64) -> &'static str {
    const NAMES: [&str; 10] = [
        "normal",
        "smoke",
        "co",
        "battery",
        "testing",
        "fault",
        "end_of_life",
        "interconnect_smoke",
        "interconnect_co",
        "inoperative",
    ];
    usize::try_from(x).ok().and_then(|i| NAMES.get(i)).copied().unwrap_or("unknown")
}

/// Concentration mesurée (`MeasuredValue`), seulement dans l'unité attendue
/// (`MeasurementUnit` : 0 ppm, 4 µg/m³) ou si l'appareil ne dit pas son unité.
fn concentration(map: &AttrMap, cluster: u32, unit: u64) -> Option<f64> {
    let ep = first_ep_with(map, cluster, 0)?;
    let same = get(map, ep, cluster, 8).and_then(uint).is_none_or(|u| u == unit);
    get(map, ep, cluster, 0).and_then(num).filter(|x| same && x.is_finite() && *x >= 0.0)
}

/// Modes de couleur acceptés par la lampe (`ColorCapabilities`, sinon attributs présents) :
/// `hs` teinte/saturation, `xy` coordonnées CIE, `ct` température de couleur.
#[must_use]
pub fn color_modes(map: &AttrMap, ep: u16) -> Vec<&'static str> {
    let has = |a: u32| get(map, ep, CL_COLOR, a).is_some();
    let caps = get(map, ep, CL_COLOR, 0x400A).and_then(uint);
    let bit = |b: u64, fallback: bool| caps.map_or(fallback, |c| c & b != 0);
    [("hs", bit(1, has(0) && has(1))), ("xy", bit(8, has(3) && has(4))), ("ct", bit(16, has(7)))]
        .into_iter()
        .filter_map(|(m, ok)| ok.then_some(m))
        .collect()
}

/// Endpoints portant le cluster Switch (boutons, molettes).
#[must_use]
pub fn switch_endpoints(map: &AttrMap) -> Vec<u16> {
    let mut eps: Vec<u16> = map.keys().filter(|k| k.1 == CL_SWITCH).map(|k| k.0).collect();
    eps.dedup();
    eps
}

/// Fiche descriptive (`BasicInformation`, endpoint 0).
#[must_use]
pub fn basic_info(map: &AttrMap) -> Map<String, Json> {
    let mut b = Map::new();
    for (key, attr) in [("vendor", 1u32), ("product", 3), ("node_label", 5), ("sw", 0x0A)] {
        if let Some(s) = get(map, 0, CL_BASIC, attr).and_then(text) {
            if !s.is_empty() {
                b.insert(key.to_owned(), json!(s));
            }
        }
    }
    b
}

fn role_name(r: u64) -> &'static str {
    match r {
        1 => "unassigned",
        2 => "sleepy_end_device",
        3 => "end_device",
        4 => "reed",
        5 => "router",
        6 => "leader",
        _ => "unspecified",
    }
}

/// Diagnostic Thread du nœud (rôle, voisins), `None` si l'appareil n'est pas
/// sur Thread.
#[must_use]
pub fn thread_info(map: &AttrMap) -> Option<Json> {
    first_ep(map, CL_THREAD_DIAG)?;
    let a = |attr: u32| get(map, 0, CL_THREAD_DIAG, attr);
    let neighbors: Vec<Json> = a(7)
        .map(items)
        .unwrap_or_default()
        .into_iter()
        .map(|n| {
            json!({
                "ext_address": field(n, 0).and_then(ext_hex),
                "age_s": field(n, 1).and_then(uint),
                "rloc16": field(n, 2).and_then(uint),
                "lqi": field(n, 5).and_then(uint),
                "avg_rssi": field(n, 6).and_then(num),
                "last_rssi": field(n, 7).and_then(num),
                "rx_on_when_idle": field(n, 10).and_then(boolean),
                "full_thread_device": field(n, 11).and_then(boolean),
                "is_child": field(n, 13).and_then(boolean),
            })
        })
        .collect();
    // Rloc16 (attribut 0x40) n'existe que depuis Matter 1.4. À défaut, celui d'un routeur se
    // déduit de ses enfants : leur RLOC16 garde l'identifiant du routeur (6 bits de poids fort).
    let own = a(0x40).and_then(uint);
    let from_children = a(7)
        .map(items)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| field(n, 13).and_then(boolean) == Some(true))
        .find_map(|n| field(n, 2).and_then(uint))
        .map(|r| r & 0xFC00);
    Some(json!({
        "role": a(1).and_then(uint).map(role_name),
        "channel": a(0).and_then(uint),
        "partition_id": a(9).and_then(uint),
        "leader_router_id": a(0x0D).and_then(uint),
        "ext_address": a(0x3F).and_then(ext_hex),
        "rloc16": own.or(from_children),
        "rloc16_inferred": own.is_none() && from_children.is_some(),
        "neighbors": neighbors,
    }))
}

/// Événement du cluster Switch -> nom publié.
#[must_use]
pub fn switch_event_name(event: u32) -> &'static str {
    match event {
        0 => "switch_latched",
        1 => "initial_press",
        2 => "long_press",
        3 => "short_release",
        4 => "long_release",
        5 => "multi_press_ongoing",
        6 => "multi_press_complete",
        _ => "unknown",
    }
}

/// Position et nombre d'appuis portés par un événement Switch.
#[must_use]
pub fn switch_event_fields(value: &Value) -> (Option<u64>, Option<u64>) {
    (field(value, 0).and_then(uint), field(value, 1).and_then(uint))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(members: Vec<(u8, Value)>) -> Value {
        Value::Structure(members.into_iter().map(|(t, v)| (Tag::Context(t), v)).collect())
    }

    fn dt_list(types: &[u32]) -> Value {
        Value::Array(
            types
                .iter()
                .map(|d| st(vec![(0, Value::Uint(u64::from(*d))), (1, Value::Uint(1))]))
                .collect(),
        )
    }

    fn light() -> AttrMap {
        let mut m = AttrMap::new();
        m.insert((0, CL_DESCRIPTOR, 0), dt_list(&[0x0016]));
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x010C]));
        m.insert((0, CL_BASIC, 1), Value::Utf8("Fabricant".into()));
        m.insert((0, CL_BASIC, 3), Value::Utf8("Ampoule".into()));
        m.insert((1, CL_ONOFF, 0), Value::Bool(true));
        m.insert((1, CL_LEVEL, 0), Value::Uint(66));
        m.insert((1, CL_COLOR, 7), Value::Uint(454));
        m.insert((1, CL_COLOR, 0x400B), Value::Uint(250));
        m.insert((1, CL_COLOR, 0x400C), Value::Uint(454));
        m
    }

    #[test]
    fn light_is_classified_and_values_match_the_step2_reading() {
        let m = light();
        assert_eq!(classify(&m), vec![Kind::Light]);
        let v = derive_values(&m);
        assert_eq!(v["on"], json!(true));
        assert_eq!(v["level"], json!(66));
        assert_eq!(v["brightness_pct"], json!(26.0));
        assert_eq!(v["color_temp_mireds"], json!(454));
        assert_eq!(v["color_temp_k"], json!(2203.0));
        assert_eq!(v["onoff_ep"], json!(1));
        assert_eq!(v["color_modes"], json!(["ct"]));
        assert!(v.get("color_mode").is_none() && v.get("color_x").is_none());
        assert_eq!(basic_info(&m)["product"], json!("Ampoule"));
    }

    #[test]
    fn xy_color_light_reports_mode_and_coordinates() {
        let mut m = light();
        // ColorCapabilities : xy + température de couleur (comme les KAJPLATS).
        m.insert((1, CL_COLOR, 0x400A), Value::Uint(0x18));
        m.insert((1, CL_COLOR, 8), Value::Uint(1));
        m.insert((1, CL_COLOR, 3), Value::Uint(11_468));
        m.insert((1, CL_COLOR, 4), Value::Uint(48_300));
        let v = derive_values(&m);
        assert_eq!(v["color_modes"], json!(["xy", "ct"]));
        assert_eq!(v["color_mode"], json!("xy"));
        assert_eq!(v["color_x"], json!(0.175));
        assert_eq!(v["color_y"], json!(0.737));
        // Sans ColorCapabilities : déduit des attributs présents.
        m.remove(&(1, CL_COLOR, 0x400A));
        assert_eq!(color_modes(&m, 1), vec!["xy", "ct"]);
        m.insert((1, CL_COLOR, 0), Value::Uint(127));
        m.insert((1, CL_COLOR, 1), Value::Uint(254));
        let v = derive_values(&m);
        assert_eq!(v["color_modes"], json!(["hs", "xy", "ct"]));
        assert_eq!(v["hue_deg"], json!(180.0));
        assert_eq!(v["saturation_pct"], json!(100.0));
    }

    #[test]
    fn plug_power_and_energy_are_scaled_to_si_units() {
        let mut m = AttrMap::new();
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x010A]));
        m.insert((2, CL_DESCRIPTOR, 0), dt_list(&[0x0510]));
        m.insert((1, CL_ONOFF, 0), Value::Bool(false));
        m.insert((2, CL_EPM, 8), Value::Int(123_456));
        m.insert((2, CL_EPM, 11), Value::Int(231_500));
        m.insert((2, CL_EPM, 12), Value::Int(540));
        m.insert((2, CL_EEM, 1), st(vec![(0, Value::Int(12_345_678))]));
        assert_eq!(classify(&m), vec![Kind::Plug]);
        let v = derive_values(&m);
        assert_eq!(v["on"], json!(false));
        assert_eq!(v["power_w"], json!(123.5));
        assert_eq!(v["voltage_v"], json!(231.5));
        assert_eq!(v["current_a"], json!(0.54));
        assert_eq!(v["energy_kwh"], json!(12.346));
        assert!(v.get("frequency_hz").is_none());

        m.insert((2, CL_EPM, 14), Value::Int(49_980));
        assert_eq!(derive_values(&m)["frequency_hz"], json!(49.98));
        m.insert((2, CL_EPM, 14), Value::Int(50));
        assert_eq!(derive_values(&m)["frequency_hz"], json!(50.0));
    }

    #[test]
    fn occupancy_with_light_sensor_keeps_occupancy_first() {
        let mut m = AttrMap::new();
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x0107]));
        m.insert((2, CL_DESCRIPTOR, 0), dt_list(&[0x0106]));
        m.insert((1, CL_OCCUPANCY, 0), Value::Uint(1));
        m.insert((2, CL_ILLUMINANCE, 0), Value::Uint(10_001));
        m.insert((0, CL_POWER_SOURCE, 0x0C), Value::Uint(170));
        m.insert((0, CL_THREAD_DIAG, 1), Value::Uint(2));
        assert_eq!(classify(&m), vec![Kind::Occupancy, Kind::Illuminance]);
        assert!(is_sleepy(&m));
        let v = derive_values(&m);
        assert_eq!(v["occupied"], json!(true));
        assert_eq!(v["illuminance_lx"], json!(10.0));
        assert_eq!(v["battery_pct"], json!(85.0));
    }

    #[test]
    fn sleepy_follows_thread_role_before_icd_cluster() {
        let mut m = AttrMap::new();
        m.insert((0, CL_ICD, 0), Value::Uint(3600));
        // Sans diagnostic Thread : repli sur la présence du cluster ICD.
        assert!(is_sleepy(&m));
        // Enfant toujours éveillé qui garde le cluster ICD (Thingy:53) : pas endormi.
        m.insert((0, CL_THREAD_DIAG, 1), Value::Uint(3));
        assert!(!is_sleepy(&m));
        // Rôle non attribué : repli sur le cluster ICD.
        m.insert((0, CL_THREAD_DIAG, 1), Value::Uint(1));
        assert!(is_sleepy(&m));
        m.remove(&(0, CL_ICD, 0));
        assert!(!is_sleepy(&m));
        m.insert((0, CL_THREAD_DIAG, 1), Value::Uint(5));
        assert!(!is_sleepy(&m));
    }

    #[test]
    fn contact_climate_and_lock_values() {
        let mut m = AttrMap::new();
        m.insert((1, CL_BOOLEAN_STATE, 0), Value::Bool(false));
        m.insert((2, CL_TEMPERATURE, 0), Value::Int(2134));
        m.insert((3, CL_HUMIDITY, 0), Value::Uint(4567));
        m.insert((4, CL_PRESSURE, 0), Value::Int(1013));
        m.insert((5, CL_DOOR_LOCK, 0), Value::Uint(1));
        // Pas de DeviceTypeList : repli sur les clusters présents.
        assert_eq!(classify(&m), vec![Kind::Lock, Kind::Contact, Kind::Climate]);
        let v = derive_values(&m);
        assert_eq!(v["contact_closed"], json!(false));
        assert_eq!(v["temperature_c"], json!(21.34));
        assert_eq!(v["humidity_pct"], json!(45.7));
        assert_eq!(v["pressure_hpa"], json!(1013.0));
        assert_eq!(v["lock_state"], json!("locked"));
    }

    #[test]
    fn smoke_and_co_alarm_values() {
        let mut m = AttrMap::new();
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x0076]));
        m.insert((1, CL_SMOKE_CO, 0), Value::Uint(4));
        m.insert((1, CL_SMOKE_CO, 1), Value::Uint(0));
        m.insert((1, CL_SMOKE_CO, 2), Value::Uint(0));
        m.insert((1, CL_SMOKE_CO, 3), Value::Uint(1));
        m.insert((1, CL_SMOKE_CO, 5), Value::Bool(true));
        m.insert((1, CL_SMOKE_CO, 6), Value::Bool(false));
        m.insert((1, CL_SMOKE_CO, 7), Value::Uint(0));
        assert_eq!(classify(&m), vec![Kind::Alarm]);
        let v = derive_values(&m);
        // Un essai n'est pas une alarme.
        assert_eq!((&v["smoke"], &v["co"], &v["testing"]), (&json!(false), &json!(false), &json!(true)));
        assert_eq!((&v["alarm_state"], &v["battery_low"]), (&json!("testing"), &json!(true)));
        assert_eq!((&v["device_fault"], &v["end_of_life"]), (&json!(false), &json!(false)));
        // Avertissement (1) et critique (2) sont tous deux une alarme.
        m.insert((1, CL_SMOKE_CO, 1), Value::Uint(1));
        m.insert((1, CL_SMOKE_CO, 2), Value::Uint(2));
        m.insert((1, CL_SMOKE_CO, 0), Value::Uint(42));
        let v = derive_values(&m);
        assert_eq!((&v["smoke"], &v["co"], &v["alarm_state"]), (&json!(true), &json!(true), &json!("unknown")));
        // Détecteur de fumée seul : pas de valeur CO inventée.
        m.remove(&(1, CL_SMOKE_CO, 2));
        assert!(derive_values(&m).get("co").is_none());
    }

    #[test]
    fn boolean_state_follows_the_device_type() {
        let mut m = AttrMap::new();
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x0043]));
        m.insert((1, CL_BOOLEAN_STATE, 0), Value::Bool(true));
        m.insert((2, CL_DESCRIPTOR, 0), dt_list(&[0x0041]));
        m.insert((2, CL_BOOLEAN_STATE, 0), Value::Bool(false));
        assert_eq!(classify(&m), vec![Kind::Leak]);
        let v = derive_values(&m);
        assert_eq!((&v["leak"], &v["freeze"]), (&json!(true), &json!(false)));
        assert!(v.get("contact_closed").is_none());
        // Deux sondes : une seule mouillée suffit, dans les deux ordres.
        m.insert((2, CL_DESCRIPTOR, 0), dt_list(&[0x0043]));
        assert_eq!(derive_values(&m)["leak"], json!(true));
        m.insert((1, CL_BOOLEAN_STATE, 0), Value::Bool(false));
        m.insert((2, CL_BOOLEAN_STATE, 0), Value::Bool(true));
        assert_eq!(derive_values(&m)["leak"], json!(true));
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x0015]));
        let v = derive_values(&m);
        assert_eq!((&v["contact_closed"], &v["leak"]), (&json!(false), &json!(true)));
    }

    #[test]
    fn air_quality_values() {
        let mut m = AttrMap::new();
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x002C]));
        m.insert((2, CL_DESCRIPTOR, 0), dt_list(&[0x0302]));
        m.insert((1, CL_AIR_QUALITY, 0), Value::Uint(3));
        m.insert((1, CL_CO2, 0), Value::Float(1234.4));
        m.insert((1, CL_CO2, 8), Value::Uint(0));
        m.insert((1, CL_PM25, 0), Value::Float(7.25));
        m.insert((1, CL_PM25, 8), Value::Uint(4));
        m.insert((2, CL_TEMPERATURE, 0), Value::Int(2100));
        assert_eq!(classify(&m), vec![Kind::Air, Kind::Climate]);
        let v = derive_values(&m);
        assert_eq!((&v["air_quality"], &v["co2_ppm"]), (&json!("moderate"), &json!(1234.0)));
        assert_eq!((&v["pm25_ugm3"], &v["temperature_c"]), (&json!(7.3), &json!(21.0)));
        // Autre unité, valeur absente ou infinie : rien plutôt qu'un chiffre faux.
        m.insert((1, CL_CO2, 8), Value::Uint(1));
        m.insert((1, CL_PM25, 0), Value::Float(f32::NAN));
        m.insert((1, CL_AIR_QUALITY, 0), Value::Uint(99));
        let v = derive_values(&m);
        assert!(v.get("co2_ppm").is_none() && v.get("pm25_ugm3").is_none());
        assert_eq!(v["air_quality"], json!("unknown"));
    }

    #[test]
    fn null_values_are_left_out() {
        let mut m = AttrMap::new();
        m.insert((1, CL_TEMPERATURE, 0), Value::Null);
        m.insert((1, CL_LEVEL, 0), Value::Null);
        let v = derive_values(&m);
        assert!(v.get("temperature_c").is_none());
        assert!(v.get("level").is_none());
        assert_eq!(classify(&AttrMap::new()), vec![Kind::Other]);
    }

    #[test]
    fn switch_endpoints_and_events() {
        let mut m = AttrMap::new();
        m.insert((1, CL_DESCRIPTOR, 0), dt_list(&[0x000F]));
        m.insert((2, CL_DESCRIPTOR, 0), dt_list(&[0x000F]));
        m.insert((1, CL_SWITCH, 0), Value::Uint(2));
        m.insert((1, CL_SWITCH, 1), Value::Uint(0));
        m.insert((2, CL_SWITCH, 0), Value::Uint(2));
        assert_eq!(classify(&m), vec![Kind::Switch]);
        assert_eq!(switch_endpoints(&m), vec![1, 2]);
        let v = derive_values(&m);
        assert_eq!(v["switches"][1]["ep"], json!(2));
        assert_eq!(switch_event_name(6), "multi_press_complete");
        let ev = st(vec![(0, Value::Uint(1)), (1, Value::Uint(2))]);
        assert_eq!(switch_event_fields(&ev), (Some(1), Some(2)));
    }

    #[test]
    fn thread_neighbors_are_decoded() {
        let mut m = AttrMap::new();
        m.insert((0, CL_THREAD_DIAG, 0), Value::Uint(12));
        m.insert((0, CL_THREAD_DIAG, 1), Value::Uint(5));
        m.insert((0, CL_THREAD_DIAG, 0x3F), Value::Uint(0x0102_0304_0506_0708));
        m.insert(
            (0, CL_THREAD_DIAG, 7),
            Value::Array(vec![st(vec![
                (0, Value::Uint(0x1112_1314_1516_1718)),
                (2, Value::Uint(0x1C01)),
                (5, Value::Uint(3)),
                (6, Value::Int(-61)),
                (10, Value::Bool(false)),
                (13, Value::Bool(true)),
            ])]),
        );
        let t = thread_info(&m).expect("thread");
        assert_eq!(t["role"], json!("router"));
        assert_eq!(t["channel"], json!(12));
        assert_eq!(t["ext_address"], json!("0102030405060708"));
        assert_eq!(t["neighbors"][0]["ext_address"], json!("1112131415161718"));
        assert_eq!(t["neighbors"][0]["is_child"], json!(true));
        assert_eq!(t["neighbors"][0]["avg_rssi"], json!(-61.0));
        // Pas d'attribut Rloc16 : déduit de l'enfant 0x1C01 -> routeur 0x1C00.
        assert_eq!(t["rloc16"], json!(0x1C00));
        assert_eq!(t["rloc16_inferred"], json!(true));
        assert!(thread_info(&AttrMap::new()).is_none());
    }

    #[test]
    fn ipv6_addresses_skip_link_local_and_duplicates() {
        let ip = |s: &str| Value::Bytes(s.parse::<std::net::Ipv6Addr>().expect("ip").octets().to_vec());
        let mut m = AttrMap::new();
        m.insert(
            (0, CL_GENERAL_DIAG, 0),
            Value::Array(vec![st(vec![
                (0, Value::Utf8("thread0".into())),
                (
                    6,
                    Value::Array(vec![
                        ip("fe80::1"),
                        ip("fd00:db8:1::ff:fe00:1c01"),
                        ip("fd00:db8:2::5"),
                        ip("fd00:db8:2::5"),
                        Value::Bytes(vec![1, 2, 3]),
                    ]),
                ),
            ])]),
        );
        let got: Vec<String> = ipv6_addresses(&m).iter().map(ToString::to_string).collect();
        assert_eq!(got, ["fd00:db8:1::ff:fe00:1c01", "fd00:db8:2::5"]);
        assert!(ipv6_addresses(&AttrMap::new()).is_empty());
    }
}
