//! Commandes de haut niveau (page web) -> commande Matter. Logique pure ;
//! l'autorisation (`[control]`) est vérifiée par l'appelant.

use matter_codec::Tag;
use matter_controller::{CommandPath, Value};
use serde::Deserialize;

use crate::model::{first_ep, first_ep_with, uint, AttrMap, CL_COLOR, CL_LEVEL, CL_ONOFF};

/// Durée de transition des variations, en dixièmes de seconde.
const TRANSITION_DS: u64 = 5;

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
            let f = ctx(vec![(0, mireds), (1, TRANSITION_DS), (2, 0), (3, 0)]);
            (ep, CL_COLOR, 0x0A, f)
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
        assert_eq!(p.fields, ctx(vec![(0, 250), (1, 5), (2, 0), (3, 0)]));
        let p = plan(Action::ColorTemp { value: 2700.0 }, &bulb()).expect("plan");
        assert_eq!(p.fields, ctx(vec![(0, 370), (1, 5), (2, 0), (3, 0)]));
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
