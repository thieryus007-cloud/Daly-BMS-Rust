//! Commandes de haut niveau (page web) -> commande Matter. Logique pure ;
//! l'autorisation (`[control]`) est vérifiée par l'appelant.

use std::collections::BTreeMap;

use matter_codec::Tag;
use matter_controller::{CommandPath, Value};
use serde::Deserialize;
use serde_json::{json, Value as Json};

use crate::model::{
    color_modes, first_ep, first_ep_with, items, uint, AttrMap, CL_COLOR, CL_LEVEL, CL_ONOFF,
};

/// Cluster Identify : l'appareil se signale (voyant ou lampe qui clignote).
const CL_IDENTIFY: u32 = 0x0003;
/// Durée du signal, en secondes.
const IDENTIFY_S: u64 = 15;
/// Attribut global `AcceptedCommandList`.
const ACCEPTED: u32 = 0xFFF9;

/// Durée de transition des variations, en dixièmes de seconde.
const TRANSITION_DS: u64 = 5;

/// `OptionsMask` / `OptionsOverride` des commandes de couleur : `ExecuteIfOff`, la couleur
/// s'applique aussi à une lampe éteinte (la page la rallume ensuite, comme HA).
const EXECUTE_IF_OFF: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    On,
    Off,
    Toggle,
    /// Luminosité en pour cent (1 à 100), comme HA.
    Brightness { value: f64 },
    /// Température de couleur en kelvins.
    ColorTemp { value: f64 },
    /// Couleur : teinte en degrés (0 à 360), saturation en pour cent (0 à 100), comme la
    /// roue chromatique de HA. Convertie en xy pour les lampes sans teinte/saturation.
    Color { hue: f64, saturation: f64 },
    /// L'appareil se signale pendant 15 s, pour le reconnaître. Sans effet sur ses sorties.
    Identify,
}

/// Commandes que l'appareil déclare accepter : « endpoint/cluster » → numéros de commande.
#[must_use]
pub fn accepted(map: &AttrMap) -> Json {
    let lists: BTreeMap<String, Vec<u64>> = map
        .iter()
        .filter(|(k, _)| k.2 == ACCEPTED)
        .map(|(k, v)| (format!("{}/0x{:04X}", k.0, k.1), items(v).into_iter().filter_map(uint).collect::<Vec<_>>()))
        .filter(|(_, l)| !l.is_empty())
        .collect();
    json!(lists)
}

/// Actions de la page que cet appareil accepte.
#[must_use]
pub fn supported(map: &AttrMap) -> Vec<&'static str> {
    let color = first_ep(map, CL_COLOR).map(|ep| color_modes(map, ep)).unwrap_or_default();
    [
        ("on_off", first_ep(map, CL_ONOFF).is_some()),
        ("brightness", first_ep(map, CL_LEVEL).is_some()),
        ("color_temp", first_ep_with(map, CL_COLOR, 7).is_some()),
        ("color", color.iter().any(|m| matches!(*m, "hs" | "xy"))),
        ("identify", first_ep(map, CL_IDENTIFY).is_some()),
    ]
    .into_iter()
    .filter_map(|(name, yes)| yes.then_some(name))
    .collect()
}

/// Teinte/saturation -> coordonnées CIE xy, comme `color_hs_to_xy` de Home Assistant :
/// couleur RVB pleine (valeur 100 %), gamma sRGB, matrice « Wide RGB D65 ».
#[must_use]
pub fn hs_to_xy(hue: f64, saturation: f64) -> (f64, f64) {
    let sector = hue.rem_euclid(360.0) / 60.0;
    let chroma = (saturation / 100.0).clamp(0.0, 1.0);
    let second = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (red, green, blue) = match sector {
        z if z < 1.0 => (chroma, second, 0.0),
        z if z < 2.0 => (second, chroma, 0.0),
        z if z < 3.0 => (0.0, chroma, second),
        z if z < 4.0 => (0.0, second, chroma),
        z if z < 5.0 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let base = 1.0 - chroma;
    let linear = |c: f64| {
        let c = c + base;
        if c > 0.040_45 { ((c + 0.055) / 1.055).powf(2.4) } else { c / 12.92 }
    };
    let (red, green, blue) = (linear(red), linear(green), linear(blue));
    let cie_x = red * 0.664_511 + green * 0.154_324 + blue * 0.162_028;
    let cie_y = red * 0.283_881 + green * 0.668_433 + blue * 0.047_685;
    let cie_z = red * 0.000_088 + green * 0.072_310 + blue * 0.986_039;
    let sum = cie_x + cie_y + cie_z;
    if sum <= 0.0 {
        return (0.0, 0.0);
    }
    (cie_x / sum, cie_y / sum)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub path: CommandPath,
    pub fields: Value,
}

fn ctx(members: Vec<(u8, u64)>) -> Value {
    Value::Structure(
        members
            .into_iter()
            .map(|(t, v)| (Tag::Context(t), Value::Uint(v)))
            .collect(),
    )
}

/// Traduit l'action en commande sur le bon endpoint de l'appareil.
///
/// # Errors
/// Cluster absent de l'appareil ou valeur hors plage.
pub fn plan(action: Action, map: &AttrMap) -> Result<Planned, String> {
    let ep_of = |cluster: u32, what: &str| {
        first_ep(map, cluster).ok_or_else(|| format!("l'appareil n'a pas de {what}"))
    };
    let (endpoint, cluster, command, fields) = match action {
        Action::Off | Action::On | Action::Toggle => {
            let cmd = match action {
                Action::Off => 0x00,
                Action::On => 0x01,
                _ => 0x02,
            };
            (ep_of(CL_ONOFF, "marche/arrêt")?, CL_ONOFF, cmd, Value::Structure(Vec::new()))
        }
        Action::Identify => {
            (ep_of(CL_IDENTIFY, "signal d'identification")?, CL_IDENTIFY, 0x00, ctx(vec![(0, IDENTIFY_S)]))
        }
        Action::Brightness { value } => {
            if !(1.0..=100.0).contains(&value) {
                return Err(format!("luminosité hors plage : {value} (1 à 100 %)"));
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let level = ((value * 254.0 / 100.0).round() as u64).clamp(1, 254);
            // MoveToLevelWithOnOff : niveau, transition, OptionsMask, OptionsOverride.
            let f = ctx(vec![(0, level), (1, TRANSITION_DS), (2, 0), (3, 0)]);
            (ep_of(CL_LEVEL, "variateur")?, CL_LEVEL, 0x04, f)
        }
        Action::ColorTemp { value } => {
            if !(1000.0..=10_000.0).contains(&value) {
                return Err(format!("température de couleur hors plage : {value} K"));
            }
            let ep = first_ep_with(map, CL_COLOR, 7)
                .ok_or_else(|| "l'appareil n'a pas de température de couleur".to_owned())?;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let mut mireds = (1.0e6 / value).round() as u64;
            let lim = |a| map.get(&(ep, CL_COLOR, a)).and_then(uint);
            if let Some(min) = lim(0x400B).filter(|m| *m > 0) {
                mireds = mireds.max(min);
            }
            if let Some(max) = lim(0x400C).filter(|m| *m > 0) {
                mireds = mireds.min(max);
            }
            // MoveToColorTemperature : mireds, transition, OptionsMask, OptionsOverride.
            let f = ctx(vec![(0, mireds), (1, TRANSITION_DS), (2, EXECUTE_IF_OFF), (3, EXECUTE_IF_OFF)]);
            (ep, CL_COLOR, 0x0A, f)
        }
        Action::Color { hue, saturation } => {
            if !(0.0..=360.0).contains(&hue) || !(0.0..=100.0).contains(&saturation) {
                return Err(format!("couleur hors plage : teinte {hue}°, saturation {saturation} %"));
            }
            let ep = first_ep(map, CL_COLOR).ok_or_else(|| "l'appareil n'a pas de couleur".to_owned())?;
            let modes = color_modes(map, ep);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let to_u = |v: f64, max: u64| (v.round().max(0.0) as u64).min(max);
            if modes.contains(&"hs") {
                // MoveToHueAndSaturation : teinte et saturation sur 0 à 254.
                let h = to_u(hue.rem_euclid(360.0) * 254.0 / 360.0, 254);
                let s = to_u(saturation * 254.0 / 100.0, 254);
                let f = ctx(vec![(0, h), (1, s), (2, TRANSITION_DS), (3, EXECUTE_IF_OFF), (4, EXECUTE_IF_OFF)]);
                (ep, CL_COLOR, 0x06, f)
            } else if modes.contains(&"xy") {
                // MoveToColor : x et y sur 0 à 0xFEFF (valeur / 65536).
                let (x, y) = hs_to_xy(hue, saturation);
                let (cx, cy) = (to_u(x * 65_536.0, 0xFEFF), to_u(y * 65_536.0, 0xFEFF));
                let f = ctx(vec![(0, cx), (1, cy), (2, TRANSITION_DS), (3, EXECUTE_IF_OFF), (4, EXECUTE_IF_OFF)]);
                (ep, CL_COLOR, 0x07, f)
            } else {
                return Err("la lampe n'accepte que la température de couleur".to_owned());
            }
        }
    };
    Ok(Planned {
        path: CommandPath {
            endpoint,
            cluster,
            command,
        },
        fields,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bulb() -> AttrMap {
        let mut m = AttrMap::new();
        m.insert((1, CL_ONOFF, 0), Value::Bool(true));
        m.insert((1, CL_LEVEL, 0), Value::Uint(66));
        m.insert((1, CL_COLOR, 7), Value::Uint(454));
        m.insert((1, CL_COLOR, 0x400B), Value::Uint(250));
        m.insert((1, CL_COLOR, 0x400C), Value::Uint(454));
        m
    }

    #[test]
    fn onoff_commands_target_the_onoff_endpoint() {
        let p = plan(Action::Toggle, &bulb()).expect("plan");
        assert_eq!((p.path.endpoint, p.path.cluster, p.path.command), (1, CL_ONOFF, 2));
        assert_eq!(p.fields, Value::Structure(Vec::new()));
        assert_eq!(plan(Action::Off, &bulb()).expect("off").path.command, 0);
    }

    #[test]
    fn sensors_only_identify_and_bulbs_do_everything() {
        let mut sensor = AttrMap::new();
        sensor.insert((1, 0x0406, 0), Value::Uint(0));
        assert!(supported(&sensor).is_empty());
        assert!(plan(Action::Identify, &sensor).is_err());
        sensor.insert((1, CL_IDENTIFY, 0), Value::Uint(0));
        sensor.insert((1, CL_IDENTIFY, ACCEPTED), Value::Array(vec![Value::Uint(0)]));
        assert_eq!(supported(&sensor), vec!["identify"]);
        assert_eq!(accepted(&sensor), json!({ "1/0x0003": [0] }));
        let p = plan(Action::Identify, &sensor).expect("plan");
        assert_eq!((p.path.endpoint, p.path.cluster, p.path.command), (1, CL_IDENTIFY, 0));
        assert_eq!(p.fields, ctx(vec![(0, 15)]));
        assert!(plan(Action::On, &sensor).is_err(), "un capteur ne s'allume pas");
        assert_eq!(supported(&bulb())[..3], ["on_off", "brightness", "color_temp"]);
    }

    #[test]
    fn brightness_percent_maps_to_level() {
        let p = plan(Action::Brightness { value: 50.0 }, &bulb()).expect("plan");
        assert_eq!(p.path.command, 0x04);
        assert_eq!(p.fields, ctx(vec![(0, 127), (1, 5), (2, 0), (3, 0)]));
        assert!(plan(Action::Brightness { value: 0.0 }, &bulb()).is_err());
        assert!(plan(Action::Brightness { value: 101.0 }, &bulb()).is_err());
    }

    #[test]
    fn color_temperature_is_clamped_to_device_limits() {
        // 6500 K = 154 mireds, sous le minimum de l'ampoule (250).
        let p = plan(Action::ColorTemp { value: 6500.0 }, &bulb()).expect("plan");
        assert_eq!(p.fields, ctx(vec![(0, 250), (1, 5), (2, 1), (3, 1)]));
        let p = plan(Action::ColorTemp { value: 2700.0 }, &bulb()).expect("plan");
        assert_eq!(p.fields, ctx(vec![(0, 370), (1, 5), (2, 1), (3, 1)]));
    }

    #[test]
    fn hs_to_xy_matches_home_assistant() {
        // Valeurs de color_util.color_hs_to_xy (HA) : rouge, vert, blanc.
        let close = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 0.001 && (a.1 - b.1).abs() < 0.001;
        assert!(close(hs_to_xy(0.0, 100.0), (0.7006, 0.2993)), "{:?}", hs_to_xy(0.0, 100.0));
        assert!(close(hs_to_xy(120.0, 100.0), (0.1724, 0.7468)), "{:?}", hs_to_xy(120.0, 100.0));
        assert!(close(hs_to_xy(0.0, 0.0), (0.3227, 0.3290)), "{:?}", hs_to_xy(0.0, 0.0));
    }

    #[test]
    fn color_uses_hs_when_supported_else_xy() {
        let mut m = bulb();
        // Sans teinte/saturation ni xy : refus.
        assert!(plan(Action::Color { hue: 120.0, saturation: 100.0 }, &m).is_err());
        m.insert((1, CL_COLOR, 0x400A), Value::Uint(0x18));
        let p = plan(Action::Color { hue: 0.0, saturation: 100.0 }, &m).expect("xy");
        assert_eq!((p.path.cluster, p.path.command), (CL_COLOR, 0x07));
        assert_eq!(p.fields, ctx(vec![(0, 45_915), (1, 19_615), (2, 5), (3, 1), (4, 1)]));
        m.insert((1, CL_COLOR, 0x400A), Value::Uint(0x19));
        let p = plan(Action::Color { hue: 180.0, saturation: 50.0 }, &m).expect("hs");
        assert_eq!(p.path.command, 0x06);
        assert_eq!(p.fields, ctx(vec![(0, 127), (1, 127), (2, 5), (3, 1), (4, 1)]));
        assert!(plan(Action::Color { hue: 400.0, saturation: 50.0 }, &m).is_err());
        let a: Action = serde_json::from_str(r#"{"action":"color","hue":120,"saturation":80}"#).expect("json");
        assert_eq!(a, Action::Color { hue: 120.0, saturation: 80.0 });
    }

    #[test]
    fn missing_cluster_is_refused() {
        let mut plug = AttrMap::new();
        plug.insert((1, CL_ONOFF, 0), Value::Bool(false));
        assert!(plan(Action::On, &plug).is_ok());
        assert!(plan(Action::Brightness { value: 10.0 }, &plug).is_err());
        assert!(plan(Action::ColorTemp { value: 3000.0 }, &plug).is_err());
    }

    #[test]
    fn json_actions_deserialize() {
        let a: Action = serde_json::from_str(r#"{"action":"brightness","value":40}"#).expect("json");
        assert_eq!(a, Action::Brightness { value: 40.0 });
        let a: Action = serde_json::from_str(r#"{"action":"on"}"#).expect("json");
        assert_eq!(a, Action::On);
        assert!(serde_json::from_str::<Action>(r#"{"action":"unlock"}"#).is_err());
    }
}
