//! Types du payload Venus OS reçu depuis MQTT.
//!
//! Ce module est un miroir de `build_venus_payload()` dans `bridges/mqtt.rs`.
//! Les champs correspondent exactement au JSON publié sur `{prefix}/{n}/venus`.

use serde::{Deserialize, Serialize};

// =============================================================================
// Payload capteurs de température (santuario/heat/{n}/venus)
// =============================================================================

/// Payload pour capteurs de température/chaleur.
///
/// Publié par Node-RED (Open-Meteo, capteurs physiques…) sur
/// `santuario/heat/{n}/venus` et consommé par `SensorManager`.
///
/// Chemins D-Bus Venus OS cibles : `com.victronenergy.temperature.{n}`
///   /Temperature      °C
///   /TemperatureType  0=battery 1=fridge 2=generic 3=Room 4=Outdoor 5=WaterHeater 6=Freezer
///   /Humidity         %
///   /Pressure         hPa
///   /CustomName       string
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatPayload {
    /// Température en degrés Celsius.
    #[serde(rename = "Temperature")]
    pub temperature: f64,

    /// Type de capteur : 0=battery, 1=fridge, 2=generic, 3=Room,
    /// 4=Outdoor, 5=WaterHeater, 6=Freezer.
    /// Peut être surchargé par la config `[[sensors]]`.
    #[serde(rename = "TemperatureType", default)]
    pub temperature_type: i32,

    /// Humidité relative en % (optionnelle — ex: sonde extérieure).
    #[serde(rename = "Humidity", default)]
    pub humidity: Option<f64>,

    /// Pression atmosphérique en hPa (optionnelle).
    #[serde(rename = "Pressure", default)]
    pub pressure: Option<f64>,

    /// Nom personnalisé affiché dans Venus OS (optionnel).
    #[serde(rename = "CustomName", default)]
    pub custom_name: Option<String>,
}

// =============================================================================
// Payload pompe à chaleur / chauffe-eau (santuario/heatpump/{n}/venus)
// =============================================================================

/// Payload pour pompes à chaleur et chauffe-eau.
///
/// Publié par Node-RED sur `santuario/heatpump/{n}/venus`.
/// Cible D-Bus : `com.victronenergy.heatpump.{n}`
///
/// Chemins D-Bus exposés (wiki Victron — Heatpump) :
///   /State              enum état de la pompe (TBD Victron)
///   /Temperature        température eau courante °C (optionnelle)
///   /TargetTemperature  température eau cible °C (optionnelle)
///   /Ac/Power           puissance consommée W
///   /Ac/Energy/Forward  énergie totale consommée kWh
///   /Position           0=AC Output, 1=AC Input
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatpumpPayload {
    /// État de la pompe à chaleur (enum Victron, TBD).
    #[serde(rename = "State", default)]
    pub state: i32,

    /// Température eau courante °C (optionnelle).
    #[serde(rename = "Temperature", default)]
    pub temperature: Option<f64>,

    /// Température eau cible °C (optionnelle).
    #[serde(rename = "TargetTemperature", default)]
    pub target_temperature: Option<f64>,

    /// Données électriques AC.
    #[serde(rename = "Ac", default)]
    pub ac: Option<HeatpumpAcPayload>,

    /// Position : 0=AC Output, 1=AC Input.
    #[serde(rename = "Position", default)]
    pub position: i32,
}

/// Sous-payload AC pour la pompe à chaleur.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HeatpumpAcPayload {
    /// Puissance consommée en W.
    #[serde(rename = "Power", default)]
    pub power: f64,

    /// Énergie totale consommée.
    #[serde(rename = "Energy", default)]
    pub energy: Option<HeatpumpEnergyPayload>,
}

/// Sous-payload énergie pour la pompe à chaleur.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HeatpumpEnergyPayload {
    /// Énergie totale consommée en kWh.
    #[serde(rename = "Forward", default)]
    pub forward: f64,
}

// =============================================================================
// Payload capteur météo / irradiance (santuario/meteo/venus)
// =============================================================================

/// Payload pour capteur d'irradiance et données météo.
///
/// Publié par Node-RED (capteur RS485 sur Pi5 ou OpenWeatherMap) sur `santuario/meteo/venus`.
/// Cible D-Bus : `com.victronenergy.meteo`
///
/// Chemins D-Bus exposés (wiki Victron — Meteo) :
///   /Irradiance           irradiance courante en W/m²
///   /TodaysYield          production du jour en kWh (depuis le lever du soleil)
///   /ExternalTemperature  température extérieure en °C (OpenWeatherMap)
///   /WindDirection        direction du vent en degrés (0-360)
///   /WindSpeed            vitesse du vent en m/s
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeteoPayload {
    /// Irradiance courante en W/m².
    #[serde(rename = "Irradiance", default)]
    pub irradiance: f64,

    /// Production du jour en kWh (depuis le lever du soleil).
    #[serde(rename = "TodaysYield", default)]
    pub todays_yield: f64,

    /// Température extérieure en °C (depuis OpenWeatherMap).
    #[serde(rename = "ExternalTemperature", default)]
    pub external_temperature: Option<f64>,

    /// Direction du vent en degrés (0-360).
    #[serde(rename = "WindDirection", default)]
    pub wind_direction: Option<f64>,

    /// Vitesse du vent en m/s.
    #[serde(rename = "WindSpeed", default)]
    pub wind_speed: Option<f64>,

    /// Production d'hier en kWh (mise à jour au minuit par Node-RED).
    #[serde(rename = "YieldYesterday", default)]
    pub yield_yesterday: Option<f64>,
}

// =============================================================================
// Payload switch / ATS (santuario/switch/{n}/venus)
// =============================================================================

/// Payload pour commutateurs automatiques (ATS CHINT, relais, etc.).
///
/// Publié par Node-RED sur `santuario/switch/{n}/venus`.
/// Cible D-Bus : `com.victronenergy.switch.{n}`
///
/// Chemins D-Bus exposés (wiki Victron) :
///   /Position  — 0=AC1/Réseau, 1=AC2/Générateur, 2=AC3
///   /State     — 0=inactive, 1=active, 2=alerted
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchPayload {
    /// Position du commutateur : 0=AC1 (réseau), 1=AC2 (générateur/onduleur).
    #[serde(rename = "Position", default)]
    pub position: i32,

    /// État : 0=inactif, 1=actif, 2=alerte.
    #[serde(rename = "State", default)]
    pub state: i32,
}

// =============================================================================
// Payload compteur réseau / consommation AC (santuario/grid/{n}/venus)
// =============================================================================

/// Payload pour compteurs d'énergie AC (réseau, consommation).
///
/// Publié par Node-RED sur `santuario/grid/{n}/venus` ou `santuario/acload/{n}/venus`.
/// Cible D-Bus : `com.victronenergy.grid.{n}` ou `com.victronenergy.acload.{n}`
///
/// Chemins D-Bus exposés (wiki Victron — Grid/ACload meter) :
///   /Ac/L1/Current         — A AC
///   /Ac/L1/Energy/Forward  — kWh consommés
///   /Ac/L1/Energy/Reverse  — kWh injectés (optionnel)
///   /Ac/L1/Power           — W (puissance réelle)
///   /Ac/L1/Voltage         — V AC
///   /Ac/L2/...             — Phase 2 (optionnel)
///   /Ac/L3/...             — Phase 3 (optionnel)
///   /DeviceType            — type de compteur
///   /IsGenericEnergyMeter  — 1 si compteur générique masquerade en grid/acload
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GridPayload {
    /// Données phase L1.
    #[serde(rename = "Ac")]
    pub ac: GridAcPayload,

    /// Type de device (ex: 340 = generic energy meter).
    #[serde(rename = "DeviceType", default)]
    pub device_type: i32,

    /// 1 si compteur générique masquerade en genset ou acload.
    #[serde(rename = "IsGenericEnergyMeter", default)]
    pub is_generic_energy_meter: i32,
}

/// Données AC triphasées (L1, L2, L3).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GridAcPayload {
    /// Phase L1.
    #[serde(rename = "L1", default)]
    pub l1: Option<GridPhasePayload>,

    /// Phase L2 (optionnelle — triphasé).
    #[serde(rename = "L2", default)]
    pub l2: Option<GridPhasePayload>,

    /// Phase L3 (optionnelle — triphasé).
    #[serde(rename = "L3", default)]
    pub l3: Option<GridPhasePayload>,
}

/// Données d'une phase AC.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GridPhasePayload {
    /// Tension en V AC.
    #[serde(rename = "Voltage", default)]
    pub voltage: f64,

    /// Courant en A.
    #[serde(rename = "Current", default)]
    pub current: f64,

    /// Puissance réelle en W.
    #[serde(rename = "Power", default)]
    pub power: f64,

    /// Énergie consommée (Forward) en kWh.
    #[serde(rename = "Energy", default)]
    pub energy: Option<GridPhaseEnergyPayload>,
}

/// Sous-payload énergie par phase.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GridPhaseEnergyPayload {
    /// Énergie consommée en kWh.
    #[serde(rename = "Forward", default)]
    pub forward: f64,

    /// Énergie injectée (export) en kWh.
    #[serde(rename = "Reverse", default)]
    pub reverse: f64,
}

// =============================================================================
// Payload platform / backup Pi5 (santuario/platform/venus)
// =============================================================================

/// Payload de l'état des sauvegardes du Pi5.
///
/// Publié par `energy-manager` sur `santuario/platform/venus` (topic fixe).
/// Cible D-Bus : `com.victronenergy.santuario.pi5` (singleton).
///
/// Chemins D-Bus exposés (service custom) :
///   /Backup/Status   — base redb, quotidienne
///   /Backup/LastRun  — timestamp Unix (secondes)
///   /SdCard/Status   — image de la carte SD, hebdomadaire
///   /SdCard/LastRun  — timestamp Unix (secondes)
///   /Restore/Status  — restauration manuelle, non suivie (toujours 0)
///   /Restore/LastRun — toujours 0
/// Status : 0 = pas d'exécution depuis le démarrage du Pi5, 1 = en cours, 2 = OK, 3 = échec.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformPayload {
    /// Sous-section backup (base redb).
    #[serde(rename = "Backup", default)]
    pub backup: Option<PlatformBackupPayload>,

    /// Sous-section sauvegarde de la carte SD.
    #[serde(rename = "SdCard", default)]
    pub sdcard: Option<PlatformBackupPayload>,

    /// Sous-section restore.
    #[serde(rename = "Restore", default)]
    pub restore: Option<PlatformRestorePayload>,
}

/// État du backup Pi5.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PlatformBackupPayload {
    /// 0=idle, 1=running, 2=OK, 3=error.
    #[serde(rename = "Status", default)]
    pub status: i32,

    /// Timestamp Unix du dernier backup terminé.
    #[serde(rename = "LastRun", default)]
    pub last_run: i64,
}

/// État du restore Pi5.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PlatformRestorePayload {
    /// 0=idle, 1=running, 2=OK, 3=error.
    #[serde(rename = "Status", default)]
    pub status: i32,

    /// Timestamp Unix du dernier restore terminé.
    #[serde(rename = "LastRun", default)]
    pub last_run: i64,
}

// =============================================================================
// Payload onduleur PV / compteur énergie AC (santuario/pvinverter/{n}/venus)
// =============================================================================

/// Payload pour onduleurs PV et compteurs énergie AC (ET112 micro-inverseurs).
///
/// Publié par `daly-bms-server` sur `santuario/pvinverter/{n}/venus`.
/// Cible D-Bus : `com.victronenergy.pvinverter.{n}`
///
/// Chemins D-Bus exposés (wiki Victron — PV Inverter) :
///   /Ac/Power              — W puissance AC totale
///   /Ac/Energy/Forward     — kWh énergie produite totale
///   /Ac/L1/Voltage         — V tension L1
///   /Ac/L1/Current         — A courant L1
///   /Ac/L1/Power           — W puissance L1
///   /Ac/L1/Energy/Forward  — kWh énergie L1
///   /StatusCode            — 0=Startup…7=Running
///   /ErrorCode             — 0=No Error
///   /Position              — 0=AC Input, 1=AC Output
///   /IsGenericEnergyMeter  — 1 si compteur générique (ET112)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PvinverterPayload {
    /// Données AC (L1 + totaux).
    #[serde(rename = "Ac")]
    pub ac: PvinverterAcPayload,

    /// Code d'état : 0=Startup, 1=Fault, 2=Bulk, 3=Absorption,
    /// 4=Float, 5=Inverted, 6=Off, 7=Running.
    #[serde(rename = "StatusCode", default)]
    pub status_code: i32,

    /// Code d'erreur : 0=No Error.
    #[serde(rename = "ErrorCode", default)]
    pub error_code: i32,

    /// Position : 0=AC Input, 1=AC Output.
    #[serde(rename = "Position", default)]
    pub position: i32,

    /// 1 si compteur générique masquerade en pvinverter (ET112).
    #[serde(rename = "IsGenericEnergyMeter", default)]
    pub is_generic_energy_meter: i32,

    /// Nom produit (ex: "ET112 addr=0x03").
    #[serde(rename = "ProductName", default)]
    pub product_name: Option<String>,

    /// Nom personnalisé affiché dans Venus OS.
    #[serde(rename = "CustomName", default)]
    pub custom_name: Option<String>,
}

/// Données AC du payload pvinverter (totaux + phase L1).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PvinverterAcPayload {
    /// Phase L1.
    #[serde(rename = "L1", default)]
    pub l1: Option<PvinverterL1Payload>,

    /// Puissance AC totale en W.
    #[serde(rename = "Power", default)]
    pub power: f64,

    /// Énergie AC totale.
    #[serde(rename = "Energy", default)]
    pub energy: Option<PvinverterEnergyPayload>,
}

/// Données de la phase L1 pour pvinverter.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PvinverterL1Payload {
    /// Tension en V AC.
    #[serde(rename = "Voltage", default)]
    pub voltage: f64,

    /// Courant en A.
    #[serde(rename = "Current", default)]
    pub current: f64,

    /// Puissance en W.
    #[serde(rename = "Power", default)]
    pub power: f64,

    /// Énergie L1.
    #[serde(rename = "Energy", default)]
    pub energy: Option<PvinverterEnergyPayload>,
}

/// Sous-payload énergie pour pvinverter.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PvinverterEnergyPayload {
    /// Énergie produite / importée en kWh.
    #[serde(rename = "Forward", default)]
    pub forward: f64,

    /// Énergie consommée / exportée en kWh (optionnel).
    #[serde(rename = "Reverse", default)]
    pub reverse: f64,
}

// =============================================================================
// Payload batteries (santuario/bms/{n}/venus)
// =============================================================================

/// Payload complet au format Venus OS / dbus-mqtt-battery.
///
/// Publié par `daly-bms-server` sur le topic `{prefix}/{n}/venus`.
/// Désérialisé ici pour alimenter les services D-Bus.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VenusPayload {
    #[serde(rename = "Dc")]
    pub dc: DcPayload,

    #[serde(rename = "InstalledCapacity")]
    pub installed_capacity: f64,

    #[serde(rename = "ConsumedAmphours")]
    pub consumed_amphours: f64,

    #[serde(rename = "Capacity")]
    pub capacity: f64,

    #[serde(rename = "Soc")]
    pub soc: f64,

    #[serde(rename = "TimeToGo")]
    pub time_to_go: i64,

    #[serde(rename = "Balancing")]
    pub balancing: i32,

    #[serde(rename = "SystemSwitch")]
    pub system_switch: i32,

    #[serde(rename = "Alarms")]
    pub alarms: AlarmsPayload,

    #[serde(rename = "System")]
    pub system: SystemPayload,

    #[serde(rename = "Io")]
    pub io: IoPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DcPayload {
    #[serde(rename = "Power")]
    pub power: f64,

    #[serde(rename = "Voltage")]
    pub voltage: f64,

    #[serde(rename = "Current")]
    pub current: f64,

    #[serde(rename = "Temperature")]
    pub temperature: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlarmsPayload {
    #[serde(rename = "LowVoltage")]
    pub low_voltage: i32,

    #[serde(rename = "HighVoltage")]
    pub high_voltage: i32,

    #[serde(rename = "LowSoc")]
    pub low_soc: i32,

    #[serde(rename = "HighChargeCurrent")]
    pub high_charge_current: i32,

    #[serde(rename = "HighDischargeCurrent")]
    pub high_discharge_current: i32,

    #[serde(rename = "HighCurrent")]
    pub high_current: i32,

    #[serde(rename = "CellImbalance")]
    pub cell_imbalance: i32,

    #[serde(rename = "HighChargeTemperature")]
    pub high_charge_temperature: i32,

    #[serde(rename = "LowChargeTemperature")]
    pub low_charge_temperature: i32,

    #[serde(rename = "LowCellVoltage")]
    pub low_cell_voltage: i32,

    #[serde(rename = "LowTemperature")]
    pub low_temperature: i32,

    #[serde(rename = "HighTemperature")]
    pub high_temperature: i32,

    #[serde(rename = "FuseBlown")]
    pub fuse_blown: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemPayload {
    #[serde(rename = "MinVoltageCellId")]
    pub min_voltage_cell_id: i32,

    #[serde(rename = "MinCellVoltage")]
    pub min_cell_voltage: f64,

    #[serde(rename = "MaxVoltageCellId")]
    pub max_voltage_cell_id: i32,

    #[serde(rename = "MaxCellVoltage")]
    pub max_cell_voltage: f64,

    #[serde(rename = "MinTemperatureCellId")]
    pub min_temperature_cell_id: i32,

    #[serde(rename = "MinCellTemperature")]
    pub min_cell_temperature: f64,

    #[serde(rename = "MaxTemperatureCellId")]
    pub max_temperature_cell_id: i32,

    #[serde(rename = "MaxCellTemperature")]
    pub max_cell_temperature: f64,

    #[serde(rename = "NrOfCellsPerBattery")]
    pub nr_of_cells_per_battery: i32,

    #[serde(rename = "NrOfModulesOnline")]
    pub nr_of_modules_online: i32,

    #[serde(rename = "NrOfModulesOffline")]
    pub nr_of_modules_offline: i32,

    #[serde(rename = "NrOfModulesBlockingCharge")]
    pub nr_of_modules_blocking_charge: i32,

    #[serde(rename = "NrOfModulesBlockingDischarge")]
    pub nr_of_modules_blocking_discharge: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IoPayload {
    #[serde(rename = "AllowToCharge")]
    pub allow_to_charge: i32,

    #[serde(rename = "AllowToDischarge")]
    pub allow_to_discharge: i32,

    #[serde(rename = "AllowToBalance")]
    pub allow_to_balance: i32,

    #[serde(rename = "ExternalRelay")]
    pub external_relay: i32,
}

// =============================================================================
// Golden tests payloads MQTT → structs (audit 2026-06 §17)
// =============================================================================
// Le contrat d'interface du bridge : les JSON ci-dessous reproduisent
// exactement la forme publiée par daly-bms-server (bridges/mqtt.rs,
// build_venus_payload / publish_et112_snapshot). Toute évolution côté
// publieur qui casserait la désérialisation NanoPi doit casser ces tests.
#[cfg(test)]
mod golden_tests {
    use super::*;

    /// Payload batterie complet, copie fidèle de `build_venus_payload`.
    const BATTERY_GOLDEN: &str = r#"{
        "Dc": { "Power": -245.7, "Voltage": 53.2, "Current": -4.62, "Temperature": 18.0 },
        "InstalledCapacity": 360.0,
        "ConsumedAmphours": 42.5,
        "Capacity": 317.5,
        "Soc": 88.2,
        "TimeToGo": 64800,
        "Balancing": 0,
        "SystemSwitch": 1,
        "Alarms": {
            "LowVoltage": 0, "HighVoltage": 0, "LowSoc": 0,
            "HighChargeCurrent": 0, "HighDischargeCurrent": 0, "HighCurrent": 0,
            "CellImbalance": 1, "HighChargeTemperature": 0, "LowChargeTemperature": 0,
            "LowCellVoltage": 0, "LowTemperature": 0, "HighTemperature": 0,
            "FuseBlown": 0
        },
        "System": {
            "MinVoltageCellId": 3, "MinCellVoltage": 3.312,
            "MaxVoltageCellId": 14, "MaxCellVoltage": 3.341,
            "MinTemperatureCellId": 1, "MinCellTemperature": 17.0,
            "MaxTemperatureCellId": 2, "MaxCellTemperature": 19.0,
            "NrOfCellsPerBattery": 16, "NrOfModulesOnline": 1,
            "NrOfModulesOffline": 0, "NrOfModulesBlockingCharge": 0,
            "NrOfModulesBlockingDischarge": 0
        },
        "Io": { "AllowToCharge": 1, "AllowToDischarge": 1, "AllowToBalance": 1, "ExternalRelay": 0 }
    }"#;

    #[test]
    fn battery_payload_golden_roundtrip() {
        let p: VenusPayload =
            serde_json::from_str(BATTERY_GOLDEN).expect("payload batterie nominal rejeté");
        assert!((p.dc.voltage - 53.2).abs() < 1e-9);
        assert!((p.dc.current - (-4.62)).abs() < 1e-9);
        assert!((p.soc - 88.2).abs() < 1e-9);
        assert_eq!(p.time_to_go, 64800);
        assert_eq!(p.alarms.cell_imbalance, 1);
        assert_eq!(p.alarms.low_voltage, 0);
        assert_eq!(p.system.min_voltage_cell_id, 3);
        assert_eq!(p.system.nr_of_cells_per_battery, 16);
        assert_eq!(p.io.allow_to_charge, 1);
        assert_eq!(p.io.external_relay, 0);
    }

    #[test]
    fn battery_payload_tolerates_unknown_fields() {
        // Compat ascendante : un champ ajouté côté publieur (version plus
        // récente du serveur) ne doit JAMAIS casser le bridge NanoPi.
        let with_extra = BATTERY_GOLDEN.replacen(
            "\"Soc\": 88.2,",
            "\"Soc\": 88.2, \"ChampFutur\": {\"x\": 1},",
            1,
        );
        assert!(serde_json::from_str::<VenusPayload>(&with_extra).is_ok());
    }

    #[test]
    fn battery_payload_rejects_missing_required_section() {
        // Contrat : un payload sans section "Dc" est rejeté à la
        // désérialisation (le manager conserve alors les dernières valeurs
        // valides au lieu de publier des zéros sur D-Bus).
        let without_dc = BATTERY_GOLDEN.replacen("\"Dc\":", "\"DcX\":", 1);
        assert!(serde_json::from_str::<VenusPayload>(&without_dc).is_err());
    }

    #[test]
    fn grid_payload_monophase_keeps_l2_l3_absent() {
        // ET112 monophasé (publish_et112_snapshot) : seuls L1 + totaux sont
        // publiés. L2/L3 doivent rester None — c'est ce qui permet à
        // grid_service de dériver /Ac/NumberOfPhases=1 (pas de phases
        // fantômes à 0 W dans VRM, cf. CLAUDE.md §8).
        let golden = r#"{
            "Ac": {
                "L1": {
                    "Voltage": 233.1, "Current": 2.94, "Power": 685.0,
                    "Energy": { "Forward": 1234.5, "Reverse": 12.3 }
                },
                "Power": 685.0,
                "Energy": { "Forward": 1234.5, "Reverse": 12.3 }
            },
            "DeviceType": 340,
            "IsGenericEnergyMeter": 1,
            "ProductName": "ET112 addr=0x09",
            "CustomName": "Réseau EDF"
        }"#;
        let p: GridPayload = serde_json::from_str(golden).expect("payload grid mono rejeté");
        let l1 = p.ac.l1.expect("L1 absent");
        assert!((l1.voltage - 233.1).abs() < 1e-9);
        assert!(p.ac.l2.is_none(), "L2 fantôme détecté");
        assert!(p.ac.l3.is_none(), "L3 fantôme détecté");
        assert_eq!(p.device_type, 340);
        assert_eq!(p.is_generic_energy_meter, 1);
    }

    #[test]
    fn pvinverter_payload_golden() {
        let golden = r#"{
            "Ac": {
                "L1": {
                    "Voltage": 234.0, "Current": 3.1, "Power": 726.0,
                    "Energy": { "Forward": 2456.7, "Reverse": 0.0 }
                },
                "Power": 726.0,
                "Energy": { "Forward": 2456.7, "Reverse": 0.0 }
            },
            "StatusCode": 7,
            "ErrorCode": 0,
            "Position": 0,
            "IsGenericEnergyMeter": 1,
            "ProductName": "ET112 addr=0x07",
            "CustomName": "Micro-Onduleurs"
        }"#;
        let p: PvinverterPayload =
            serde_json::from_str(golden).expect("payload pvinverter rejeté");
        assert_eq!(p.status_code, 7);
        assert_eq!(p.error_code, 0);
        assert_eq!(p.position, 0);
        assert_eq!(p.product_name.as_deref(), Some("ET112 addr=0x07"));
        assert!(p.ac.l1.is_some());
    }
}
