//! Service D-Bus `com.victronenergy.battery.mqtt_bms` : le BMS agrégé vu par
//! DVCC (étape S1 de `docs/PLAN-dvcc-bms-agrege.md`).
//!
//! Créé **seulement** si `[venus.dvcc_bms] publish_info = true`. C'est alors le
//! seul service batterie qui publie `/Info/*` : les services par pack
//! (`mqtt_1..3`) n'en publient jamais.
//!
//! Venus OS v3.86 (`delegates/dvcc.py`, `delegates/batteryservice.py`) :
//! - un service `battery` devient un BMS dès qu'il publie `/Info/MaxChargeVoltage` ;
//! - si un chargeur a `/Settings/BmsPresent = 1` et que ce service disparaît, les
//!   MPPT passent en erreur #67 : le service reste donc présent en permanence,
//!   avec les limites de repli quand aucun pack n'est frais ;
//! - `/Info/BatteryLowVoltage` n'est **pas** publié : Venus le recopie tel quel
//!   dans `/BatteryOperationalLimits/BatteryLowVoltage` du Multi, dont l'effet
//!   n'est pas documenté. Non publié, ce chemin reste invalide comme aujourd'hui ;
//! - pas de `/Dc/0/Temperature` : le service n'entre pas dans la liste des
//!   sondes de température partagées.

use crate::dvcc_bms::Aggregate;
use anyhow::Result;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use tracing::{info, warn};
use zbus::{connection, object_server::SignalContext, Connection};
use zvariant::{OwnedValue, Str};

const SERVICE_PREFIX: &str = "com.victronenergy.battery";

/// Valeurs publiées par le BMS agrégé.
#[derive(Debug, Clone, PartialEq)]
pub struct DvccValues {
    pub device_instance: u32,
    pub product_name: String,
    pub cvl_v: f64,
    pub ccl_a: f64,
    pub dcl_a: f64,
    pub fresh_packs: usize,
    pub known_packs: usize,
    /// `/Alarms/InternalFailure` : 1 (avertissement) quand le repli dure.
    pub fallback_alarm: i32,
}

impl DvccValues {
    /// Valeurs de départ : limites de repli, aucun pack connu.
    pub fn initial(device_instance: u32, product_name: String, agg: &Aggregate) -> Self {
        let mut v = Self {
            device_instance,
            product_name,
            cvl_v: 0.0,
            ccl_a: 0.0,
            dcl_a: 0.0,
            fresh_packs: 0,
            known_packs: 0,
            fallback_alarm: 0,
        };
        v.apply(agg, false);
        v
    }

    pub fn apply(&mut self, agg: &Aggregate, fallback_alarm: bool) {
        self.cvl_v = agg.cvl_v;
        self.ccl_a = agg.ccl_a;
        self.dcl_a = agg.dcl_a;
        self.fresh_packs = agg.fresh_packs;
        self.known_packs = agg.known_packs;
        self.fallback_alarm = i32::from(fallback_alarm);
    }

    /// Chemins D-Bus et leur valeur (avec texte).
    pub fn to_items(&self) -> HashMap<String, (OwnedValue, String)> {
        let mut m: HashMap<String, (OwnedValue, String)> = HashMap::new();
        let mut s = |p: &str, v: &str| {
            m.insert(p.into(), (OwnedValue::from(Str::from(v.to_string())), v.to_string()));
        };
        s("/Mgmt/ProcessName", "dbus-mqtt-venus");
        s("/Mgmt/ProcessVersion", env!("CARGO_PKG_VERSION"));
        s("/Mgmt/Connection", "Agrégat MQTT des BMS Daly");
        s("/ProductName", &self.product_name);
        s("/FirmwareVersion", env!("CARGO_PKG_VERSION"));

        let mut u = |p: &str, v: u32| {
            m.insert(p.into(), (OwnedValue::from(v), v.to_string()));
        };
        u("/ProductId", 0);
        u("/DeviceInstance", self.device_instance);

        let mut i = |p: &str, v: i32| {
            m.insert(p.into(), (OwnedValue::from(v), v.to_string()));
        };
        i("/Connected", 1);
        i("/Io/AllowToCharge", i32::from(self.ccl_a > 0.0));
        i("/Io/AllowToDischarge", i32::from(self.dcl_a > 0.0));
        i("/Alarms/InternalFailure", self.fallback_alarm);
        i("/System/NrOfModulesOnline", self.fresh_packs as i32);
        i("/System/NrOfModulesOffline", self.known_packs.saturating_sub(self.fresh_packs) as i32);

        let mut d = |p: &str, v: f64, text: String| {
            m.insert(p.into(), (OwnedValue::from(v), text));
        };
        d("/Info/MaxChargeVoltage", self.cvl_v, format!("{:.2} V", self.cvl_v));
        d("/Info/MaxChargeCurrent", self.ccl_a, format!("{:.0} A", self.ccl_a));
        d("/Info/MaxDischargeCurrent", self.dcl_a, format!("{:.0} A", self.dcl_a));
        m
    }
}

type ItemsDict = HashMap<String, HashMap<String, OwnedValue>>;

fn to_dict(items: &HashMap<String, (OwnedValue, String)>) -> ItemsDict {
    items
        .iter()
        .map(|(path, (value, text))| {
            let mut d = HashMap::new();
            d.insert("Value".to_string(), value.try_clone().unwrap_or_else(|_| OwnedValue::from(0i32)));
            d.insert("Text".to_string(), OwnedValue::from(Str::from(text.clone())));
            (path.clone(), d)
        })
        .collect()
}

struct RootIface {
    values: Arc<Mutex<DvccValues>>,
}

#[zbus::interface(name = "com.victronenergy.BusItem")]
impl RootIface {
    fn get_items(&self) -> ItemsDict {
        to_dict(&self.values.lock().to_items())
    }

    fn get_value(&self) -> OwnedValue {
        OwnedValue::from(0i32)
    }

    fn get_text(&self) -> String {
        String::new()
    }

    fn set_value(&self, _val: zvariant::Value<'_>) -> i32 {
        1
    }

    #[zbus(signal)]
    async fn items_changed(ctx: &SignalContext<'_>, items: ItemsDict) -> zbus::Result<()>;
}

struct Leaf {
    path: String,
    values: Arc<Mutex<DvccValues>>,
}

#[zbus::interface(name = "com.victronenergy.BusItem")]
impl Leaf {
    fn get_value(&self) -> OwnedValue {
        match self.values.lock().to_items().remove(&self.path) {
            Some((v, _)) => v,
            None => OwnedValue::from(0i32),
        }
    }

    fn get_text(&self) -> String {
        self.values
            .lock()
            .to_items()
            .remove(&self.path)
            .map(|(_, t)| t)
            .unwrap_or_default()
    }

    fn set_value(&self, _val: zvariant::Value<'_>) -> i32 {
        1 // lecture seule
    }
}

/// Service actif ; il vit tant que ce handle existe.
pub struct DvccServiceHandle {
    pub service_name: String,
    values: Arc<Mutex<DvccValues>>,
    connection: Connection,
}

impl DvccServiceHandle {
    /// Met à jour les limites et émet `ItemsChanged` (à chaque calcul : sert
    /// aussi de keepalive).
    pub async fn update(&self, agg: &Aggregate, fallback_alarm: bool) -> Result<()> {
        let items = {
            let mut v = self.values.lock();
            v.apply(agg, fallback_alarm);
            v.to_items()
        };
        let ctx = SignalContext::new(&self.connection, "/")?;
        if let Err(e) = RootIface::items_changed(&ctx, to_dict(&items)).await {
            warn!(service = %self.service_name, "ItemsChanged warning : {}", e);
        }
        Ok(())
    }
}

/// Enregistre `com.victronenergy.battery.{suffix}` avec les valeurs de `agg`
/// déjà en place : Venus lit `/Info/*` valides dès l'apparition du service.
pub async fn create_dvcc_service(
    dbus_bus: &str,
    service_suffix: &str,
    device_instance: u32,
    product_name: String,
    agg: &Aggregate,
) -> Result<DvccServiceHandle> {
    let service_name = format!("{}.{}", SERVICE_PREFIX, service_suffix);
    let values = Arc::new(Mutex::new(DvccValues::initial(device_instance, product_name, agg)));

    let builder = match dbus_bus {
        "session" => connection::Builder::session()?,
        _ => connection::Builder::system()?,
    };
    let conn = builder
        .name(service_name.as_str())?
        .serve_at("/", RootIface { values: values.clone() })?
        .build()
        .await?;

    let paths: Vec<String> = values.lock().to_items().into_keys().collect();
    for path in &paths {
        conn.object_server()
            .at(path.as_str(), Leaf { path: path.clone(), values: values.clone() })
            .await?;
    }

    info!(
        service = %service_name,
        device_instance,
        paths = paths.len(),
        "BMS agrégé DVCC publié sur D-Bus (/Info/*)"
    );
    Ok(DvccServiceHandle { service_name, values, connection: conn })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dvcc_bms::{aggregate, DvccBmsConfig};

    #[test]
    fn items_publish_info_but_never_low_voltage_nor_temperature() {
        let cfg = DvccBmsConfig::default();
        let agg = aggregate(&cfg, &[], &HashMap::new());
        let v = DvccValues::initial(150, "BMS agrégé".into(), &agg);
        let items = v.to_items();
        for p in ["/Info/MaxChargeVoltage", "/Info/MaxChargeCurrent", "/Info/MaxDischargeCurrent", "/DeviceInstance", "/Connected"] {
            assert!(items.contains_key(p), "{p} manquant");
        }
        assert!(!items.contains_key("/Info/BatteryLowVoltage"));
        assert!(!items.contains_key("/Dc/0/Temperature"));
        // Repli au départ : 55,2 V / 90 A / 300 A, pas encore d'alarme.
        assert_eq!((v.cvl_v, v.ccl_a, v.dcl_a, v.fallback_alarm), (55.2, 90.0, 300.0, 0));
        assert_eq!(items["/Info/MaxChargeCurrent"].1, "90 A");
    }

    #[test]
    fn types_match_venus_expectations() {
        let cfg = DvccBmsConfig::default();
        let agg = aggregate(&cfg, &[], &HashMap::new());
        let items = DvccValues::initial(150, "x".into(), &agg).to_items();
        assert_eq!(f64::try_from(&items["/Info/MaxChargeVoltage"].0).unwrap(), 55.2);
        assert_eq!(u32::try_from(&items["/DeviceInstance"].0).unwrap(), 150);
        assert_eq!(i32::try_from(&items["/Connected"].0).unwrap(), 1);
    }
}
