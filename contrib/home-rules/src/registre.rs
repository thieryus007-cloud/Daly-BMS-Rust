//! Registre de points du socle (contrat `socle.registre/1`, crate `socle`) et relevé des
//! valeurs qualifiées (`socle.valeurs/1`), tirés du catalogue : chaque valeur d'un objet
//! devient un point `objet/cle` avec son nom, son type, son unité, son lieu, sa source, sa
//! fraîcheur attendue et, s'il est commandable, son seul service propriétaire. Lecture seule :
//! rien ici ne commande un appareil.
//!
//! Le catalogue ne date que l'objet (`maj_s`) : l'âge d'un point est celui de son objet.
//! Les séries PromQL (historique de daly-bms-server) se déduisent du sujet MQTT ; le fichier
//! `series.json` du dossier de données en ajoute ou en retire (`"objet/cle": "série"` ou
//! `null`).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;
use socle::qualite::{ModeMaj, Nature, Qualite, ReleveValeurs, Valeur, SCHEMA_VALEURS};
use socle::registre::{Commande, Point, Registre, Source, TypeValeur, Unite, ValeurEnum, SCHEMA};
use socle::{ident, Service};

use crate::config::{Config, ObjetMqtt};
use crate::lieux::Lieux;
use crate::objets::{Catalogue, Objet};

/// Valeurs ajoutées par le service ou les passerelles, qui ne sont pas des mesures de
/// l'appareil (`name`, `via`, `pid` : identité BLE).
const HORS_POINTS: &[&str] =
    &["id", "nom", "genre", "disponible", "age_s", "lieu", "etage", "name", "last_seen", "via", "pid", "mac"];
/// Redites d'une autre valeur ou détails de câblage Matter.
const REDITES: &[&str] = &["color_temp_mireds", "ct_min_mireds", "ct_max_mireds", "color_modes", "switches"];

/// Fraîcheur des objets à publication périodique (MQTT : Victron ~30 s, Toshiba ~6 s).
const FRAICHEUR_MQTT_S: u32 = 120;
/// Capteurs BLE : trame au mouvement, et au moins toutes les quelques minutes.
const FRAICHEUR_BLE_S: u32 = 1800;
/// Radars : au changement, et toutes les minutes.
const FRAICHEUR_RADAR_S: u32 = 180;
/// Matter : publié au changement ; la disponibilité de la passerelle fait foi.
const FRAICHEUR_MATTER_S: u32 = 3600;

pub const FICHIER_SERIES: &str = "series.json";

fn hors_point(cle: &str, v: &Value) -> bool {
    HORS_POINTS.contains(&cle)
        || REDITES.contains(&cle)
        || cle.ends_with("_ep")
        || v.is_array()
        || !ident::cle_valide(cle)
}

#[derive(Clone, Copy)]
struct Modele {
    libelle: &'static str,
    type_valeur: TypeValeur,
    unite: Option<Unite>,
    etiquettes: &'static [&'static str],
    calcul: bool,
    enumeration: &'static [(i64, &'static str)],
}

/// Description d'une clé selon la famille de l'objet (`matter`, `ble`, `victron`…).
fn modele(famille: &str, cle: &str) -> Option<Modele> {
    use TypeValeur::{Booleen as B, Nombre as N, Objet as O, Texte as T};
    use Unite::*;
    let m = |libelle: &'static str, type_valeur: TypeValeur, unite: Option<Unite>, etiquettes: &'static [&'static str]| {
        Some(Modele { libelle, type_valeur, unite, etiquettes, calcul: false, enumeration: &[] })
    };
    match (famille, cle) {
        // Radars de présence (santuario-radars) ; `occupied` est décrit plus bas, pour tous.
        ("maison", "mode") => m("Mode", T, None, &["cmd"]),
        ("maison", "depuis_ts") => m("Depuis", N, None, &["sensor", "diag"]),
        ("maison", "par") => m("Choisi par", T, None, &["sensor", "diag"]),
        ("maison", "occupee") => m("Quelqu'un est attendu", B, None, &["sensor", "occupancy"]),
        ("radar", "people") => m("Personnes", N, None, &["sensor", "occupancy"]),
        ("radar", "rssi") => m("Signal", N, Some(Dbm), &["sensor", "signal", "diag"]),
        // Capteurs BLE (XIAO) : nombres 0/1 pour les états.
        ("ble", "temperature") => m("Température", N, Some(DegreCelsius), &["sensor", "temp"]),
        ("ble", "battery") => m("Pile", N, Some(Pourcent), &["sensor", "soc", "diag"]),
        ("ble", "voltage") => m("Tension de la pile", N, Some(Volt), &["sensor", "volt", "diag"]),
        ("ble", "battery_low") => m("Pile faible", N, None, &["sensor", "diag"]),
        ("ble", "rssi") => m("Signal", N, Some(Dbm), &["sensor", "signal", "diag"]),
        ("ble", "motion") => m("Mouvement", N, None, &["sensor", "occupancy"]),
        ("ble", "vibration") => m("Vibration", N, None, &["sensor"]),
        ("ble", "tamper") => m("Sabotage", N, None, &["sensor", "diag"]),
        ("ble", "button") => m("Bouton", N, None, &["sensor", "button"]),
        ("ble", "activity") => m("Activité", N, None, &["sensor"]),
        ("ble", "accel_x") => m("Accélération X", N, Some(MetreParSeconde2), &["sensor", "diag"]),
        ("ble", "accel_y") => m("Accélération Y", N, Some(MetreParSeconde2), &["sensor", "diag"]),
        ("ble", "accel_z") => m("Accélération Z", N, Some(MetreParSeconde2), &["sensor", "diag"]),
        ("ble", "accel_magnitude") => m("Accélération", N, Some(MetreParSeconde2), &["sensor"]),
        ("ble", "gyroscope") => m("Rotation", N, None, &["sensor", "diag"]),
        ("ble", "pitch") => m("Tangage", N, Some(Degre), &["sensor"]),
        ("ble", "roll") => m("Roulis", N, Some(Degre), &["sensor"]),
        ("ble", "yaw") => m("Lacet", N, Some(Degre), &["sensor"]),

        // Victron (SmartShunt, MultiPlus) et MPPT global.
        ("victron", "time_to_go_s") => m("Autonomie", N, Some(Seconde), &["sensor", "duration", "battery"]),
        ("victron", "ignore_ac_in") => m("Entrée AC ignorée", N, None, &["sensor", "inverter"]),
        ("victron", "pv_w") => m("Production PV", N, Some(Watt), &["sensor", "power", "pv"]),
        ("victron", "rendement_jour_kwh") => m("Production du jour", N, Some(KilowattHeure), &["sensor", "energy", "pv"]),
        ("victron", "nb") => m("Chargeurs suivis", N, None, &["charger", "diag"]),
        ("victron", "nb_frais") => m("Chargeurs à jour", N, None, &["charger", "diag"]),
        ("victron", "bridees") => m("Chargeurs bridés", N, None, &["charger"]),
        ("victron", "pleins") => m("Chargeurs batterie pleine", N, None, &["charger"]),
        ("victron", "suivi_mpp") => m("Chargeurs en suivi MPP", N, None, &["charger"]),

        // Climatiseurs Toshiba et règle d'energy-manager.
        ("toshiba", "power") => m("Marche", B, None, &["sensor", "hvac"]),
        ("toshiba", "mode") => m("Mode", T, None, &["hvac", "mode"]),
        ("toshiba", "preset") => m("Préréglage", T, None, &["hvac", "mode"]),
        ("toshiba", "target_temp") => m("Consigne", N, Some(DegreCelsius), &["sp", "temp", "hvac"]),
        ("toshiba", "pwr_level") => m("Niveau de puissance", N, Some(Pourcent), &["hvac"]),
        ("toshiba", "current_temp") => m("Température (unité)", N, Some(DegreCelsius), &["sensor", "temp", "hvac"]),
        ("toshiba", "outdoor_temp") => m("Température extérieure", N, Some(DegreCelsius), &["sensor", "temp", "outside"]),
        ("toshiba", "fan") => m("Ventilation", T, None, &["hvac"]),
        ("toshiba", "swing") => m("Balayage", T, None, &["hvac"]),
        ("toshiba", "self_clean") => m("Autonettoyage", B, None, &["hvac", "diag"]),
        ("toshiba", "clock_set") => m("Horloge réglée", B, None, &["diag"]),
        ("toshiba", "features") => m("Fonctions", T, None, &["diag"]),
        ("toshiba", "regle") => m("État de la règle", O, None, &["hvac"]),
        ("toshiba", "reglage") => m("Réglages de la règle", O, None, &["hvac"]),
        ("toshiba", "temp_piece_c") => m("Température de la pièce", N, Some(DegreCelsius), &["sensor", "temp", "zone"]),
        ("toshiba", "budget_w") => m("Budget", N, Some(Watt), &["sp", "power", "hvac"]),
        ("toshiba", "demarrage_sous_w") => m("Démarrage sous", N, Some(Watt), &["sp", "power", "hvac"]),
        ("toshiba", "arret_min_min") => m("Arrêt minimal", N, Some(Minute), &["sp", "duration", "hvac"]),
        ("toshiba", "stabilisation_min") => m("Stabilisation", N, Some(Minute), &["sp", "duration", "hvac"]),
        ("toshiba", "moy15_regle_w") => Some(Modele {
            libelle: "Moyenne 15 min de la règle",
            type_valeur: N,
            unite: Some(Watt),
            etiquettes: &["avg", "power", "hvac"],
            calcul: true,
            enumeration: &[],
        }),
        ("toshiba", "saison") => m("Saison de chauffe", B, None, &["hvac"]),
        ("toshiba", "hiver_debut") => m("Début de l'hiver", T, None, &["hvac"]),
        ("toshiba", "hiver_fin") => m("Fin de l'hiver", T, None, &["hvac"]),

        // Chauffe-eau LG (état décidé par energy-manager, prise Tongou).
        ("lg", "mode") => Some(Modele {
            libelle: "Mode",
            type_valeur: TypeValeur::Enum,
            unite: None,
            etiquettes: &["water", "heating", "mode"],
            calcul: false,
            enumeration: &[(0, "VACATION"), (1, "HEAT_PUMP"), (2, "TURBO")],
        }),
        ("lg", "temp_c") => m("Température de l'eau", N, Some(DegreCelsius), &["sensor", "temp", "water"]),
        ("lg", "cible_c") => m("Consigne", N, Some(DegreCelsius), &["sp", "temp", "water"]),
        ("lg", "relais") => m("Relais", N, None, &["sensor", "water", "elec"]),
        ("lg", "energie_jour_kwh") => m("Énergie du jour", N, Some(KilowattHeure), &["sensor", "energy", "water"]),

        // Commutateur de sources (ATS) et bilan énergétique d'energy-manager.
        ("ats", "source") => Some(Modele {
            libelle: "Source active",
            type_valeur: TypeValeur::Enum,
            unite: None,
            etiquettes: &["sensor", "elec", "mode"],
            calcul: false,
            enumeration: &[(0, "aucune"), (1, "source 1"), (2, "source 2")],
        }),
        ("ats", "mode") => Some(Modele {
            libelle: "Mode du commutateur",
            type_valeur: TypeValeur::Enum,
            unite: None,
            etiquettes: &["elec", "mode"],
            calcul: false,
            enumeration: &[(0, "manuel"), (1, "automatique")],
        }),
        ("energie", "maison_w") => m("Consommation de la maison", N, Some(Watt), &["sensor", "power", "load", "elec"]),
        ("energie", "solaire_w") => m("Production solaire totale", N, Some(Watt), &["sensor", "power", "pv"]),
        ("energie", "micro_onduleurs_w") => m("Micro-onduleurs", N, Some(Watt), &["sensor", "power", "pv", "inverter"]),
        ("energie", "pv_dc_w") => m("PV continu (MPPT)", N, Some(Watt), &["sensor", "power", "pv", "charger"]),
        ("energie", "mppt_w") => m("Chargeurs MPPT", N, Some(Watt), &["sensor", "power", "pv", "charger"]),
        ("energie", "rendement_jour_kwh") => m("Production solaire du jour", N, Some(KilowattHeure), &["sensor", "energy", "pv"]),

        // Shelly Pro 2PM : deux canaux, numérotés 1 et 2 comme dans le tableau de bord.
        ("shelly", "canal1_power_w") => m("Puissance du canal 1", N, Some(Watt), &["sensor", "power", "elec"]),
        ("shelly", "canal2_power_w") => m("Puissance du canal 2", N, Some(Watt), &["sensor", "power", "elec"]),
        ("shelly", "canal1_current_a") => m("Courant du canal 1", N, Some(Ampere), &["sensor", "current", "elec"]),
        ("shelly", "canal2_current_a") => m("Courant du canal 2", N, Some(Ampere), &["sensor", "current", "elec"]),
        ("shelly", "canal1_relais") => m("Relais du canal 1", N, None, &["sensor", "elec"]),
        ("shelly", "canal2_relais") => m("Relais du canal 2", N, None, &["sensor", "elec"]),
        ("shelly", "canal1_energie_kwh") => {
            m("Énergie cumulée du canal 1", N, Some(KilowattHeure), &["sensor", "energy", "elec", "meter"])
        }
        ("shelly", "canal2_energie_kwh") => {
            m("Énergie cumulée du canal 2", N, Some(KilowattHeure), &["sensor", "energy", "elec", "meter"])
        }

        ("capteur", "irradiance_wm2") => {
            m("Irradiance", N, Some(WattParM2), &["sensor", "irradiance", "weather", "outside"])
        }

        ("musique", "lecture") => m("Musique en cours", B, None, &["sensor"]),
        ("musique", "etat") => m("État de l'enceinte", T, None, &["sensor"]),
        ("musique", "volume") => m("Volume", N, None, &["sensor"]),
        ("musique", "volume_max") => m("Volume maximal", N, None, &["sensor", "diag"]),
        ("musique", "titre") => m("Titre en cours", T, None, &["sensor"]),
        ("musique", "artiste") => m("Artiste en cours", T, None, &["sensor"]),
        ("musique", "erreur") => m("Panne du dernier ordre", T, None, &["sensor", "diag"]),

        // Toutes familles (Matter surtout).
        (_, "power_w") => m("Puissance", N, Some(Watt), &["sensor", "power", "elec"]),
        (_, "energy_kwh") => m("Énergie cumulée", N, Some(KilowattHeure), &["sensor", "energy", "elec", "meter"]),
        (_, "voltage_v") => m("Tension", N, Some(Volt), &["sensor", "volt", "elec"]),
        (_, "current_a") => m("Courant", N, Some(Ampere), &["sensor", "current", "elec"]),
        (_, "frequency_hz") => m("Fréquence", N, Some(Hertz), &["sensor", "freq", "elec"]),
        (_, "temperature_c") => m("Température", N, Some(DegreCelsius), &["sensor", "temp"]),
        (_, "humidity_pct") => m("Humidité", N, Some(Pourcent), &["sensor", "humidity"]),
        (_, "illuminance_lx") => m("Éclairement", N, Some(Lux), &["sensor", "illuminance"]),
        (_, "pressure_hpa") => m("Pression", N, Some(Hectopascal), &["sensor", "pressure", "weather"]),
        (_, "battery_pct") => m("Pile", N, Some(Pourcent), &["sensor", "soc", "diag"]),
        (_, "battery_v") => m("Tension de la pile", N, Some(Volt), &["sensor", "volt", "diag"]),
        (_, "occupied") => m("Présence", B, None, &["sensor", "occupancy"]),
        // Détecteurs de sécurité et qualité de l'air (Matter).
        (_, "smoke") => m("Fumée", B, None, &["sensor", "safety"]),
        (_, "co") => m("Monoxyde de carbone", B, None, &["sensor", "safety"]),
        (_, "leak") => m("Fuite d'eau", B, None, &["sensor", "safety"]),
        (_, "freeze") => m("Gel", B, None, &["sensor", "safety"]),
        (_, "rain") => m("Pluie", B, None, &["sensor", "weather"]),
        (_, "alarm_state") => m("État du détecteur", T, None, &["sensor", "diag"]),
        (_, "testing") => m("Essai en cours", B, None, &["sensor", "diag"]),
        (_, "device_fault") => m("Détecteur en panne", B, None, &["sensor", "diag"]),
        (_, "end_of_life") => m("Détecteur à remplacer", B, None, &["sensor", "diag"]),
        (_, "co2_ppm") => m("CO₂", N, Some(Ppm), &["sensor", "air"]),
        (_, "co_ppm") => m("Monoxyde de carbone mesuré", N, Some(Ppm), &["sensor", "air"]),
        (_, "pm25_ugm3") => m("Particules fines PM2,5", N, Some(MicrogrammeParM3), &["sensor", "air"]),
        (_, "air_quality") => m("Qualité de l'air", T, None, &["sensor", "air"]),
        (_, "on") => m("Marche", B, None, &["sensor"]),
        (_, "brightness_pct") => m("Luminosité", N, Some(Pourcent), &["sensor", "light"]),
        (_, "level") => m("Niveau (0-254)", N, None, &["light", "diag"]),
        (_, "color_temp_k") => m("Température de couleur", N, Some(Kelvin), &["sensor", "light"]),
        (_, "color_mode") => m("Mode de couleur", T, None, &["light", "mode"]),
        (_, "color_x") => m("Couleur x", N, None, &["light"]),
        (_, "color_y") => m("Couleur y", N, None, &["light"]),
        (_, "hue_deg") => m("Teinte", N, Some(Degre), &["light"]),
        (_, "saturation_pct") => m("Saturation", N, Some(Pourcent), &["light"]),
        (_, "reboot_count") => m("Redémarrages", N, None, &["diag"]),
        // Batteries (BMS Daly, SmartShunt).
        (_, "soc_pct") => m("État de charge", N, Some(Pourcent), &["sensor", "soc", "battery"]),
        (_, "soh_pct") => m("État de santé", N, Some(Pourcent), &["sensor", "battery", "diag"]),
        (_, "autonomie_s") => m("Autonomie", N, Some(Seconde), &["sensor", "duration", "battery"]),
        (_, "capacite_ah") => m("Capacité restante", N, Some(AmpereHeure), &["sensor", "battery"]),
        (_, "cellule_max_v") => m("Cellule la plus haute", N, Some(Volt), &["sensor", "volt", "battery"]),
        (_, "cellule_min_v") => m("Cellule la plus basse", N, Some(Volt), &["sensor", "volt", "battery"]),
        (_, "temp_max_c") => m("Température maximale", N, Some(DegreCelsius), &["sensor", "temp", "battery"]),
        (_, "temp_min_c") => m("Température minimale", N, Some(DegreCelsius), &["sensor", "temp", "battery"]),
        (_, "temp_mos_c") => m("Température des MOS", N, Some(DegreCelsius), &["sensor", "temp", "battery", "diag"]),
        (_, "cycles") => m("Cycles de charge", N, None, &["battery", "diag"]),
        (_, "equilibrage") => m("Équilibrage", N, None, &["battery", "diag"]),
        (_, "charge_autorisee") => m("Charge autorisée", N, None, &["battery"]),
        (_, "decharge_autorisee") => m("Décharge autorisée", N, None, &["battery"]),
        (_, "alarmes") => m("Alarmes", O, None, &["battery", "diag"]),
        // Compteurs et prises.
        (_, "energie_import_kwh") => m("Énergie importée", N, Some(KilowattHeure), &["sensor", "energy", "elec", "meter"]),
        (_, "energie_export_kwh") => m("Énergie exportée", N, Some(KilowattHeure), &["sensor", "energy", "elec", "meter"]),
        (_, "energie_jour_kwh") => m("Énergie du jour", N, Some(KilowattHeure), &["sensor", "energy", "elec"]),
        (_, "relais") => m("Relais", N, None, &["sensor", "elec"]),
        _ => None,
    }
}

/// Clé inconnue de la table : type déduit de la valeur, sans unité ni étiquette.
fn modele_generique(v: &Value) -> Option<Modele> {
    let type_valeur = match v {
        Value::Bool(_) => TypeValeur::Booleen,
        Value::Number(_) => TypeValeur::Nombre,
        Value::String(_) => TypeValeur::Texte,
        Value::Object(_) => TypeValeur::Objet,
        _ => return None,
    };
    Some(Modele { libelle: "", type_valeur, unite: None, etiquettes: &[], calcul: false, enumeration: &[] })
}

/// `<base>_moy_<N>s` → (`base`, N).
fn moyenne(cle: &str) -> Option<(&str, u64)> {
    let (base, n) = cle.rsplit_once("_moy_")?;
    let n: u64 = n.strip_suffix('s')?.parse().ok()?;
    (!base.is_empty()).then_some((base, n))
}

fn texte_duree(s: u64) -> String {
    if s.is_multiple_of(60) {
        format!("{} min", s / 60)
    } else {
        format!("{s} s")
    }
}

/// Service qui publie un sujet.
fn service_du_sujet(s: &str) -> Service {
    if s.starts_with("N/") {
        Service::Venus
    } else if s.starts_with("santuario/toshiba_rules/") || s.starts_with("santuario/em/") {
        Service::EnergyManager
    } else if s.starts_with("santuario/toshiba/") {
        Service::ToshibaSuzumiRs
    } else if ["santuario/tasmota/", "santuario/shelly/", "santuario/irradiance/", "santuario/bms/", "santuario/et112/", "santuario/grid/", "santuario/pvinverter/", "santuario/ats/"]
        .iter()
        .any(|p| s.starts_with(p))
    {
        Service::DalyBmsServer
    } else if s.starts_with("santuario/matter/") {
        Service::MatterGateway
    } else if s.starts_with("santuario/ble/") {
        Service::BleGateway
    } else {
        // Éditeur inconnu : home-rules est le service qui lit le sujet.
        Service::HomeRules
    }
}

fn etiquette_promql(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Série de daly-bms-server qui historise la même valeur, d'après le sujet MQTT et, pour un
/// message JSON, le pointeur de la valeur.
fn serie_du_sujet(sujet: &str, pointeur: Option<&str>, cle: &str) -> Option<String> {
    let p: Vec<&str> = sujet.split('/').collect();
    if let Some(ptr) = pointeur {
        return serie_du_pointeur(&p, ptr);
    }
    let nom = match p.as_slice() {
        ["N", _, "battery", _, "Soc"] => "venus_shunt_soc_percent",
        ["N", _, "battery", _, "Dc", "0", "Power"] => "venus_shunt_power_w",
        ["N", _, "battery", _, "Dc", "0", "Current"] => "venus_shunt_current_a",
        ["N", _, "battery", _, "Dc", "0", "Voltage"] => "venus_shunt_voltage_v",
        ["N", _, "vebus", _, "Ac", "State", "IgnoreAcIn1"] => "venus_inverter_ac_in_ignore",
        ["santuario", "irradiance", "raw"] => "irradiance_wm2",
        ["santuario", "em", "water_heater", "temp"] => "wh_current_temp_c",
        ["santuario", "em", "water_heater", "target"] => "wh_target_temp_c",
        ["santuario", "em", "water_heater", "mode"] => "wh_mode",
        ["santuario", "ats", "mode"] => "ats_sw_mode",
        ["santuario", "shelly", id, champ] => {
            let nom = match *champ {
                "power" => "shelly_power_w",
                "voltage" => "shelly_voltage_v",
                _ => return None,
            };
            return Some(format!("{nom}{{id=\"{}\"}}", etiquette_promql(id)));
        }
        ["santuario", "shelly", id, canal, champ] => {
            let canal = canal.strip_prefix("ch")?;
            let (nom, kwh) = match *champ {
                "power" => ("shelly_channel_power_w", false),
                "current" => ("shelly_current_a", false),
                "state" => ("shelly_output", false),
                "energy" => ("shelly_energy_wh", true),
                _ => return None,
            };
            let s = format!("{nom}{{id=\"{}\",channel=\"{}\"}}", etiquette_promql(id), etiquette_promql(canal));
            return Some(if kwh { format!("{s} / 1000") } else { s });
        }
        ["santuario", "toshiba_rules", "room", zone] => {
            return Some(format!("toshiba_room_temp_c{{zone=\"{}\"}}", etiquette_promql(zone)))
        }
        ["santuario", "toshiba", zone, "state"] => {
            let nom = match cle {
                "target_temp" => "toshiba_ac_target_temp_c",
                "current_temp" => "toshiba_ac_current_temp_c",
                "outdoor_temp" => "toshiba_ac_outdoor_temp_c",
                "power" => "toshiba_ac_power",
                "pwr_level" => "toshiba_ac_pwr_level_pct",
                "self_clean" => "toshiba_ac_self_clean",
                _ => return None,
            };
            return Some(format!("{nom}{{zone=\"{}\"}}", etiquette_promql(zone)));
        }
        _ => return None,
    };
    Some(nom.to_string())
}

/// Valeur d'un message JSON : BMS (`santuario/bms/<n>/status`), compteurs ET112 au format
/// Venus (`santuario/grid|pvinverter/<adresse>/venus`), bilan solaire (`santuario/em/solar`).
fn serie_du_pointeur(p: &[&str], ptr: &str) -> Option<String> {
    match p {
        ["santuario", "bms", n, "status"] => {
            let nom = match ptr {
                "/Soc" => "bms_soc",
                "/Soh" => "bms_soh",
                "/Dc/Voltage" => "bms_voltage",
                "/Dc/Current" => "bms_current",
                "/Dc/Power" => "bms_power",
                "/Capacity" => "bms_capacity_remaining_ah",
                "/TimeToGo" => "bms_time_to_go_secs",
                "/Balancing" => "bms_balancing_active",
                "/System/MaxCellVoltage" => "bms_max_cell_voltage",
                "/System/MinCellVoltage" => "bms_min_cell_voltage",
                "/System/MaxCellTemperature" => "bms_temp_max",
                "/System/MinCellTemperature" => "bms_temp_min",
                "/System/MOSTemperature" => "bms_mos_temp_c",
                "/History/ChargeCycles" => "bms_charge_cycles",
                _ => return None,
            };
            let n: u32 = n.parse().ok()?;
            Some(format!("{nom}{{bms_id=\"0x{n:02X}\"}}"))
        }
        ["santuario", "grid" | "pvinverter", n, "venus"] => {
            let n: u32 = n.parse().ok()?;
            let etiquette = format!("{{address=\"0x{n:02X}\"}}");
            // daly-bms-server garde l'énergie en Wh, Venus la publie en kWh.
            Some(match ptr {
                "/Ac/Power" => format!("et112_power_w{etiquette}"),
                "/Ac/L1/Voltage" => format!("et112_voltage_v{etiquette}"),
                "/Ac/L1/Current" => format!("et112_current_a{etiquette}"),
                "/Ac/Energy/Forward" => format!("et112_energy_import_wh{etiquette} / 1000"),
                "/Ac/Energy/Reverse" => format!("et112_energy_export_wh{etiquette} / 1000"),
                _ => return None,
            })
        }
        ["santuario", "em", "solar"] => Some(
            match ptr {
                "/house_power_w" => "house_power_w",
                "/solar_total_w" => "solar_total_w",
                "/pvinv_power_w" => "pvinv_power_w",
                "/dc_pv_power_w" => "dc_pv_power_w",
                "/total_yield_kwh" => "solar_yield_kwh",
                _ => return None,
            }
            .to_string(),
        ),
        _ => None,
    }
}

/// Source de fraîcheur de daly-bms-server (`source_last_update_age_seconds{source=…}`)
/// d'une de ses séries : `bms_0x01`, `et112_0x08`, `tasmota_7`, `ats`, `irradiance`.
pub fn source_fraicheur(serie: &str) -> Option<String> {
    let s = serie.trim_start_matches("sum(");
    let nom = &s[..s.find(['{', ' ', ')']).unwrap_or(s.len())];
    let etiquette = |e: &str| -> Option<String> {
        let debut = s.find(&format!("{e}=\""))? + e.len() + 2;
        let fin = s[debut..].find('"')? + debut;
        Some(s[debut..fin].to_ascii_lowercase())
    };
    if nom.starts_with("bms_") {
        etiquette("bms_id").map(|a| format!("bms_{a}"))
    } else if nom.starts_with("et112_") {
        etiquette("address").map(|a| format!("et112_{a}"))
    } else if nom.starts_with("tasmota_") {
        etiquette("id").map(|i| format!("tasmota_{i}"))
    } else if nom.starts_with("ats_") {
        Some("ats".into())
    } else if nom.starts_with("shelly_") {
        Some("shelly".into())
    } else if nom == "irradiance_wm2" {
        Some("irradiance".into())
    } else {
        None
    }
}

/// daly-bms-server republie à chaque tour (1 s) son dernier relevé, frais ou non : pour ses
/// points, l'âge retenu est le plus grand de l'âge MQTT et de l'âge de la source chez lui.
pub fn requalifier(r: &Registre, v: &mut ReleveValeurs, ages_sources: &BTreeMap<String, f64>) {
    let points: BTreeMap<&str, &Point> = r.points.iter().map(|p| (p.id.as_str(), p)).collect();
    for x in &mut v.valeurs {
        let (Some(p), Some(age)) = (points.get(x.point.as_str()), x.age_s) else { continue };
        if p.source.service != Service::DalyBmsServer {
            continue;
        }
        let Some(a) = p.source.serie.as_deref().and_then(source_fraicheur).and_then(|s| ages_sources.get(&s).copied())
        else {
            continue;
        };
        if a > age {
            x.age_s = Some(a);
            x.ts = Some(v.ts - (a * 1000.0) as i64);
            x.qualite = p.qualifier(Some(a), x.disponible.unwrap_or(true));
        }
    }
}

/// Point commandé par energy-manager (seul à écrire sur l'appareil) : clés de l'état Toshiba
/// qu'il envoie (`santuario/toshiba/<zone>/command`) et état du chauffe-eau qu'il décide.
fn commande_em(sujet: &str, cle: &str) -> Option<&'static str> {
    let p: Vec<&str> = sujet.split('/').collect();
    match (p.as_slice(), cle) {
        (["santuario", "toshiba", _, "state"], "power" | "mode" | "preset") => Some("cmd"),
        (["santuario", "toshiba", _, "state"], "target_temp" | "pwr_level") => Some("sp"),
        (["santuario", "em", "water_heater", "mode"], _) => Some("cmd"),
        (["santuario", "em", "water_heater", "target"], _) => Some("sp"),
        _ => None,
    }
}

/// Sujet d'une clé d'un objet décrit dans `[[objets_mqtt]]` : la clé elle-même, sinon la
/// fusion `"*"`. `sujet#/pointeur` se sépare.
fn sujet_mqtt(om: &ObjetMqtt, cle: &str) -> Option<(String, Option<String>)> {
    let brut = om.valeurs.get(cle).or_else(|| om.valeurs.get("*"))?;
    Some(match brut.split_once('#') {
        Some((s, p)) => (s.to_string(), Some(p.to_string())),
        None => (brut.clone(), None),
    })
}

/// Fichier `series.json` : séries ajoutées (`"objet/cle": "série"`) ou retirées (`null`).
pub fn lire_series(dossier: &Path) -> Result<BTreeMap<String, Option<String>>, String> {
    let chemin = dossier.join(FICHIER_SERIES);
    match std::fs::read_to_string(&chemin) {
        Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{} : {e}", chemin.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("{} : {e}", chemin.display())),
    }
}

struct Contexte<'a> {
    lieux: &'a Lieux,
    config: &'a Config,
    series: &'a BTreeMap<String, Option<String>>,
}

impl Contexte<'_> {
    fn points_objet(&self, o: &Objet, sortie: &mut Vec<Point>) {
        let famille = o.id.split_once(':').map_or("", |(f, _)| f);
        let om = self.config.objets_mqtt.iter().find(|x| x.id == o.id);
        let mppt = self.config.mppt.as_ref().filter(|m| m.id == o.id);
        let nom_objet = self.lieux.nom_de(&o.id).unwrap_or(&o.nom);
        let lieu = self.lieux.lieu_de(&o.id).0.filter(|z| ident::lieu_valide(z)).map(str::to_string);
        let commandable = self.config.controle.commandable(o);
        let protege = self.config.controle.proteges.contains(&o.id);
        let (maj, fraicheur_s) = match o.source {
            "matter" | "musique" | "maison" => (ModeMaj::SurChangement, FRAICHEUR_MATTER_S),
            "ble" => (ModeMaj::Periodique, FRAICHEUR_BLE_S),
            "radar" => (ModeMaj::Periodique, FRAICHEUR_RADAR_S),
            _ => (ModeMaj::Periodique, FRAICHEUR_MQTT_S),
        };

        for (cle, v) in &o.valeurs {
            if hors_point(cle, v) {
                continue;
            }
            let moy = moyenne(cle);
            let base = moy.map_or(cle.as_str(), |(b, _)| b);
            let Some(mut md) = modele(famille, base).or_else(|| modele_generique(v)) else { continue };
            let mut libelle = if md.libelle.is_empty() { cle.clone() } else { md.libelle.to_string() };
            let mut etiquettes: Vec<String> = md.etiquettes.iter().map(|e| e.to_string()).collect();
            if let Some((_, n)) = moy {
                // Moyenne glissante calculée par home-rules (`moyennes` de la configuration).
                libelle = format!("{libelle} (moyenne {})", texte_duree(n));
                etiquettes.retain(|e| !matches!(e.as_str(), "sensor" | "cmd" | "sp"));
                etiquettes.insert(0, "avg".into());
                md.calcul = true;
                md.enumeration = &[];
                if md.type_valeur == TypeValeur::Enum {
                    md.type_valeur = TypeValeur::Nombre;
                }
            }
            if cle == "on" {
                match o.genre.as_str() {
                    "lampe" => etiquettes.push("light".into()),
                    "prise" => etiquettes.push("plug".into()),
                    _ => {}
                }
            }

            let id = format!("{}/{cle}", o.id);
            let mut source = Source { service: Service::HomeRules, sujet: None, pointeur: None, serie: None };
            let mut commande = None;
            let mut nature = if md.calcul { Nature::Calcul } else { Nature::Mesure };
            match o.source {
                "matter" => {
                    let n = o.id.trim_start_matches("matter:");
                    source.service = Service::MatterGateway;
                    source.sujet = Some(format!("santuario/matter/node/{n}/state"));
                    source.pointeur = Some(format!("/values/{cle}"));
                    let actions: &[&str] = match cle.as_str() {
                        "on" => &["on", "off", "toggle"],
                        "brightness_pct" => &["brightness"],
                        "color_temp_k" => &["color_temp"],
                        _ => &[],
                    };
                    if commandable && !actions.is_empty() {
                        let role = if cle == "on" { "cmd" } else { "sp" };
                        etiquettes.retain(|e| e != "sensor");
                        etiquettes.insert(0, role.into());
                        commande = Some(Commande {
                            proprietaire: Service::HomeRules,
                            protege,
                            actions: actions.iter().map(|a| a.to_string()).collect(),
                        });
                    }
                }
                "musique" => {
                    let actions: &[&str] = match cle.as_str() {
                        "lecture" => &["jouer", "arreter", "pause", "reprendre", "basculer", "suivant", "precedent", "annoncer"],
                        "volume" => &["volume"],
                        _ => &[],
                    };
                    if commandable && !actions.is_empty() {
                        etiquettes.retain(|e| e != "sensor");
                        etiquettes.insert(0, if cle == "volume" { "sp" } else { "cmd" }.into());
                        commande = Some(Commande {
                            proprietaire: Service::HomeRules,
                            protege,
                            actions: actions.iter().map(|a| a.to_string()).collect(),
                        });
                    }
                }
                "maison" => {
                    source.sujet = Some(crate::mode_maison::SUJET.into());
                    source.pointeur = Some(format!("/{cle}"));
                    if cle == "mode" {
                        let actions = crate::mode_maison::MODES.iter().map(|a| a.to_string()).collect();
                        commande = Some(Commande { proprietaire: Service::HomeRules, protege, actions });
                    }
                }
                "ble" => {
                    let n = o.id.trim_start_matches("ble:");
                    source.service = Service::BleGateway;
                    source.sujet = Some(format!("santuario/ble/{n}/state"));
                    source.pointeur = Some(format!("/{cle}"));
                }
                "radar" => {
                    source.sujet = Some(format!("santuario/radar/{}/state", o.id.trim_start_matches("radar:")));
                    source.pointeur = Some(format!("/values/{cle}"));
                }
                _ if moy.is_some() => {}
                _ if mppt.is_some() => {
                    nature = Nature::Calcul;
                    let m = mppt.expect("vérifié");
                    let filtre = if m.instances.is_empty() {
                        String::new()
                    } else {
                        let l: Vec<String> = m.instances.iter().map(u32::to_string).collect();
                        format!("{{instance=~\"{}\"}}", l.join("|"))
                    };
                    source.serie = match cle.as_str() {
                        "pv_w" => Some(format!("sum(venus_mppt_power_w{filtre})")),
                        "rendement_jour_kwh" => Some(format!("sum(venus_mppt_yield_today_kwh{filtre})")),
                        _ => None,
                    };
                }
                _ => {
                    if let Some((sujet, pointeur)) = om.and_then(|om| sujet_mqtt(om, cle)) {
                        source.service = service_du_sujet(&sujet);
                        source.serie = serie_du_sujet(&sujet, pointeur.as_deref(), cle);
                        if let Some(role) = commande_em(&sujet, cle) {
                            if !etiquettes.iter().any(|e| e == role) {
                                etiquettes.retain(|e| e != "sensor");
                                etiquettes.insert(0, role.into());
                            }
                            commande = Some(Commande { proprietaire: Service::EnergyManager, protege, actions: vec![] });
                        } else if commandable && crate::objets::est_depart(&o.id) && matches!(cle.as_str(), "relais" | "canal1_relais" | "canal2_relais") {
                            etiquettes.retain(|e| e != "sensor");
                            etiquettes.insert(0, "cmd".into());
                            commande = Some(Commande { proprietaire: Service::HomeRules, protege, actions: vec!["on".into(), "off".into()] });
                        }
                        source.sujet = Some(sujet);
                        source.pointeur = pointeur.filter(|p| p.starts_with('/'));
                    }
                }
            }
            if let Some(s) = self.series.get(&id) {
                source.serie = s.clone();
            }
            let valeurs = md
                .enumeration
                .iter()
                .map(|(v, l)| ValeurEnum { valeur: Value::from(*v), libelle: l.to_string() })
                .collect();
            sortie.push(Point {
                id,
                objet: o.id.clone(),
                cle: cle.clone(),
                nom: format!("{nom_objet} · {libelle}"),
                type_valeur: md.type_valeur,
                unite: md.unite.filter(|_| md.type_valeur == TypeValeur::Nombre),
                valeurs,
                lieu: lieu.clone(),
                etiquettes,
                source,
                nature,
                maj,
                fraicheur_s,
                commande,
            });
        }
    }
}

/// Registre de tous les points du catalogue, triés par identifiant.
pub fn registre(
    catalogue: &Catalogue,
    lieux: &Lieux,
    config: &Config,
    series: &BTreeMap<String, Option<String>>,
    maintenant_ms: i64,
) -> Registre {
    let cx = Contexte { lieux, config, series };
    let mut points = Vec::new();
    for o in catalogue.values().filter(|o| ident::objet_valide(&o.id)) {
        cx.points_objet(o, &mut points);
    }
    points.sort_by(|a, b| a.id.cmp(&b.id));
    Registre { schema: SCHEMA.into(), genere_ts: maintenant_ms, service: Service::HomeRules, points }
}

/// Clés de l'objet `o` que le registre décrit sans série de daly-bms-server, moyennes glissantes
/// exclues (recalculées au rejeu) : celles que `historique.db` garde pour un objet de la
/// configuration.
pub fn cles_sans_serie(o: &Objet, lieux: &Lieux, config: &Config, series: &BTreeMap<String, Option<String>>) -> HashSet<String> {
    let cx = Contexte { lieux, config, series };
    let mut points = Vec::new();
    cx.points_objet(o, &mut points);
    points.into_iter().filter(|p| p.source.serie.is_none() && !p.cle.contains("_moy_")).map(|p| p.cle).collect()
}

/// Valeurs des points du registre, qualifiées (âge de l'objet, disponibilité, fraîcheur).
pub fn releve(registre: &Registre, catalogue: &Catalogue, maintenant_ms: i64) -> ReleveValeurs {
    let valeurs = registre
        .points
        .iter()
        .map(|p| {
            let o = catalogue.get(&p.objet);
            let disponible = o.map(|o| o.disponible);
            let v = o.and_then(|o| o.valeurs.get(&p.cle)).filter(|v| !v.is_null());
            match (o, v) {
                (Some(o), Some(v)) => {
                    let age_s = (maintenant_ms - o.maj_s * 1000).max(0) as f64 / 1000.0;
                    Valeur {
                        point: p.id.clone(),
                        valeur: Some(v.clone()),
                        ts: Some(o.maj_s * 1000),
                        age_s: Some(age_s),
                        disponible,
                        qualite: p.qualifier(Some(age_s), o.disponible),
                    }
                }
                _ => Valeur {
                    point: p.id.clone(),
                    valeur: None,
                    ts: None,
                    age_s: None,
                    disponible,
                    qualite: Qualite::Absente,
                },
            }
        })
        .collect();
    ReleveValeurs { schema: SCHEMA_VALEURS.into(), ts: maintenant_ms, valeurs }
}

/// Points demandés : identifiants, objets, étiquettes (toutes requises) ; vide : tous.
#[derive(Debug, Clone, Default)]
pub struct Filtre {
    pub points: BTreeSet<String>,
    pub objets: BTreeSet<String>,
    pub etiquettes: Vec<String>,
}

impl Filtre {
    /// Depuis des listes séparées par des virgules (paramètres d'URL).
    pub fn depuis_listes(points: Option<&str>, objets: Option<&str>, etiquettes: Option<&str>) -> Self {
        let liste = |s: Option<&str>| -> Vec<String> {
            s.unwrap_or_default().split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()
        };
        Self {
            points: liste(points).into_iter().collect(),
            objets: liste(objets).into_iter().collect(),
            etiquettes: liste(etiquettes),
        }
    }
}

pub fn filtrer(r: &mut Registre, f: &Filtre) {
    r.points.retain(|p| {
        (f.points.is_empty() || f.points.contains(&p.id))
            && (f.objets.is_empty() || f.objets.contains(&p.objet))
            && f.etiquettes.iter().all(|e| p.etiquettes.contains(e))
    });
}

/// Champ CSV (RFC 4180) : entre guillemets s'il contient `,`, `"`, `;` ou une fin de ligne.
pub fn champ_csv(s: &str) -> String {
    if s.contains([',', '"', ';', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn texte_json<T: serde::Serialize>(v: &T) -> String {
    match serde_json::to_value(v) {
        Ok(Value::String(s)) => s,
        Ok(Value::Null) | Err(_) => String::new(),
        Ok(x) => x.to_string(),
    }
}

/// Registre en CSV (une ligne par point).
pub fn registre_csv(r: &Registre) -> String {
    let mut s = String::from(
        "id,objet,cle,nom,type,unite,lieu,etiquettes,service,sujet,pointeur,serie,nature,maj,fraicheur_s,proprietaire,protege\r\n",
    );
    for p in &r.points {
        let champs = [
            p.id.clone(),
            p.objet.clone(),
            p.cle.clone(),
            p.nom.clone(),
            texte_json(&p.type_valeur),
            p.unite.as_ref().map(texte_json).unwrap_or_default(),
            p.lieu.clone().unwrap_or_default(),
            p.etiquettes.join(" "),
            texte_json(&p.source.service),
            p.source.sujet.clone().unwrap_or_default(),
            p.source.pointeur.clone().unwrap_or_default(),
            p.source.serie.clone().unwrap_or_default(),
            texte_json(&p.nature),
            texte_json(&p.maj),
            p.fraicheur_s.to_string(),
            p.commande.as_ref().map(|c| texte_json(&c.proprietaire)).unwrap_or_default(),
            p.commande.as_ref().map_or(String::new(), |c| c.protege.to_string()),
        ];
        let ligne: Vec<String> = champs.iter().map(|c| champ_csv(c)).collect();
        let _ = write!(s, "{}\r\n", ligne.join(","));
    }
    s
}

/// Relevé en CSV (une ligne par point), avec l'unité du registre.
pub fn releve_csv(r: &Registre, v: &ReleveValeurs) -> String {
    let unites: BTreeMap<&str, String> =
        r.points.iter().map(|p| (p.id.as_str(), p.unite.as_ref().map(texte_json).unwrap_or_default())).collect();
    let mut s = String::from("point,valeur,unite,qualite,age_s,disponible,ts_ms\r\n");
    for x in &v.valeurs {
        let valeur = match &x.valeur {
            Some(Value::String(t)) => t.clone(),
            Some(o) => o.to_string(),
            None => String::new(),
        };
        let champs = [
            x.point.clone(),
            valeur,
            unites.get(x.point.as_str()).cloned().unwrap_or_default(),
            texte_json(&x.qualite),
            x.age_s.map(|a| format!("{a:.0}")).unwrap_or_default(),
            x.disponible.map(|d| d.to_string()).unwrap_or_default(),
            x.ts.map(|t| t.to_string()).unwrap_or_default(),
        ];
        let ligne: Vec<String> = champs.iter().map(|c| champ_csv(c)).collect();
        let _ = write!(s, "{}\r\n", ligne.join(","));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> Config {
        toml::from_str(
            r##"
[donnees]
dossier = "/tmp/hr"

[controle]
proprietaire = ["matter:2", "matter:8", "shelly:1"]
proteges = ["matter:8"]

[[objets_mqtt]]
id = "victron:smartshunt"
nom = "SmartShunt"
genre = "batterie"
[objets_mqtt.valeurs]
soc_pct = "N/+/battery/274/Soc"
power_w = "N/+/battery/274/Dc/0/Power"
[objets_mqtt.moyennes]
power_w = [300]

[[objets_mqtt]]
id = "toshiba:Shorai-32"
nom = "Shorai-32"
genre = "climat"
disponibilite = "santuario/toshiba/Shorai-32/availability"
[objets_mqtt.valeurs]
"*" = "santuario/toshiba/Shorai-32/state"
regle = "santuario/toshiba_rules/status#/units/Shorai-32"
temp_piece_c = "santuario/toshiba_rules/room/Shorai-32"

[[objets_mqtt]]
id = "lg:chauffe-eau"
nom = "Chauffe-eau LG"
genre = "chauffe-eau"
[objets_mqtt.valeurs]
mode = "santuario/em/water_heater/mode"
power_w = "santuario/tasmota/tongou_X/power"

[[objets_mqtt]]
id = "bms:1"
nom = "BMS-360Ah"
genre = "batterie"
[objets_mqtt.valeurs]
soc_pct = "santuario/bms/1/status#/Soc"
cellule_max_v = "santuario/bms/1/status#/System/MaxCellVoltage"
alarmes = "santuario/bms/1/status#/Alarms"

[[objets_mqtt]]
id = "et112:8"
nom = "ET112-Maison"
genre = "energie"
[objets_mqtt.valeurs]
power_w = "santuario/grid/8/venus#/Ac/Power"
energie_import_kwh = "santuario/grid/8/venus#/Ac/Energy/Forward"

[[objets_mqtt]]
id = "shelly:1"
nom = "Shelly"
genre = "prise"
[objets_mqtt.valeurs]
power_w = "santuario/shelly/1/power"
canal2_power_w = "santuario/shelly/1/ch1/power"
canal2_relais = "santuario/shelly/1/ch1/state"
canal2_energie_kwh = "santuario/shelly/1/ch1/energy"

[[objets_mqtt]]
id = "energie:bilan"
nom = "Bilan"
genre = "energie"
[objets_mqtt.valeurs]
maison_w = "santuario/em/solar#/house_power_w"
rendement_jour_kwh = "santuario/em/solar#/total_yield_kwh"

[mppt]
instances = [273, 288]
"##,
        )
        .expect("config")
    }

    fn objet(id: &str, source: &'static str, genre: &str, disponible: bool, valeurs: Value) -> Objet {
        Objet {
            id: id.into(),
            nom: id.into(),
            genre: genre.into(),
            genres: vec![genre.into()],
            source,
            disponible,
            valeurs: valeurs.as_object().cloned().unwrap_or_default(),
            maj_s: 1_000,
            vendor_id: None,
            product_id: None,
            autorise: None,
        }
    }

    fn catalogue() -> Catalogue {
        let mut c = Catalogue::new();
        for o in [
            objet("victron:smartshunt", "mqtt", "batterie", true, json!({"soc_pct": 90.0, "power_w": -500.0, "power_w_moy_300s": null})),
            objet(
                "toshiba:Shorai-32",
                "mqtt",
                "climat",
                true,
                json!({"power": true, "target_temp": 19, "fan": "auto", "regle": {"mode": "auto"}, "temp_piece_c": 15.4, "inconnue": 3}),
            ),
            objet("lg:chauffe-eau", "mqtt", "chauffe-eau", true, json!({"mode": 1, "power_w": 2.0})),
            objet("victron:mppt", "mqtt", "solaire", true, json!({"pv_w": 800.0, "chargeurs": [], "nb": 2})),
            objet("matter:2", "matter", "lampe", true, json!({"on": true, "brightness_pct": 50.0, "onoff_ep": 1, "color_temp_mireds": 370})),
            objet("matter:8", "matter", "prise", false, json!({"on": true, "power_w": 56.0})),
            objet("ble:abc", "ble", "capteur", true, json!({"temperature": 4.3, "name": "XIAO", "last_seen": 1000, "via": "x"})),
            objet("radar:6001a-01", "radar", "presence", true, json!({"occupied": true, "people": 2, "rssi": -60})),
            objet("maison:mode", "maison", "mode", true, json!({"mode": "absent", "depuis_ts": 1_798_000_000, "par": "application", "occupee": false})),
            objet("bms:1", "mqtt", "batterie", true, json!({"soc_pct": 93.4, "cellule_max_v": 3.322, "alarmes": {"LowSoc": 0}})),
            objet("et112:8", "mqtt", "energie", true, json!({"power_w": 573.4, "energie_import_kwh": 6299.2})),
            objet("energie:bilan", "mqtt", "energie", true, json!({"maison_w": 615.2, "rendement_jour_kwh": 24.59})),
            objet("shelly:1", "mqtt", "prise", true, json!({"power_w": 0.0, "canal2_power_w": 0.0, "canal2_relais": 1, "canal2_energie_kwh": 30.65})),
        ] {
            c.insert(o.id.clone(), o);
        }
        c
    }

    fn lieux() -> Lieux {
        serde_json::from_value(json!({
            "etages": [{"id": "etage-3", "nom": "Étage 3", "niveau": 3}],
            "zones": [{"id": "etage-3-chambre-1", "nom": "Chambre 1", "etage": "etage-3"}],
            "affectations": {"matter:2": "etage-3-chambre-1"},
            "noms": {"matter:2": "Lumière Thiery"}
        }))
        .expect("lieux")
    }

    fn construire(series: BTreeMap<String, Option<String>>) -> Registre {
        registre(&catalogue(), &lieux(), &config(), &series, 1_100_000)
    }

    #[test]
    fn registre_conforme_au_contrat() {
        let r = construire(BTreeMap::new());
        let pb = r.valider();
        assert!(pb.is_empty(), "{}", pb.iter().map(|p| p.to_string()).collect::<Vec<_>>().join("\n"));
        // Ni identité BLE, ni détails Matter, ni tableaux.
        for absent in ["ble:abc/name", "ble:abc/last_seen", "ble:abc/via", "matter:2/onoff_ep", "matter:2/color_temp_mireds", "victron:mppt/chargeurs"] {
            assert!(r.point(absent).is_none(), "{absent}");
        }
        let ids: Vec<&str> = r.points.iter().map(|p| p.id.as_str()).collect();
        let mut tries = ids.clone();
        tries.sort();
        assert_eq!(ids, tries);
    }

    #[test]
    fn points_decrits() {
        let r = construire(BTreeMap::new());
        let soc = r.point("victron:smartshunt/soc_pct").expect("soc");
        assert_eq!(soc.unite, Some(Unite::Pourcent));
        assert_eq!(soc.source.service, Service::Venus);
        assert_eq!(soc.source.serie.as_deref(), Some("venus_shunt_soc_percent"));
        assert_eq!(soc.maj, ModeMaj::Periodique);

        let moy = r.point("victron:smartshunt/power_w_moy_300s").expect("moyenne");
        assert_eq!(moy.nature, Nature::Calcul);
        assert_eq!(moy.etiquettes[0], "avg");
        assert!(moy.nom.ends_with("(moyenne 5 min)"), "{}", moy.nom);

        let lampe = r.point("matter:2/on").expect("on");
        assert_eq!(lampe.nom, "Lumière Thiery · Marche");
        assert_eq!(lampe.lieu.as_deref(), Some("etage-3-chambre-1"));
        assert_eq!(lampe.maj, ModeMaj::SurChangement);
        assert_eq!(lampe.etiquettes, vec!["cmd", "light"]);
        let c = lampe.commande.as_ref().expect("commandable");
        assert_eq!((c.proprietaire, c.protege), (Service::HomeRules, false));
        assert_eq!(lampe.source.pointeur.as_deref(), Some("/values/on"));
        assert_eq!(r.point("matter:2/brightness_pct").and_then(|p| p.commande.as_ref()).map(|c| c.actions.clone()), Some(vec!["brightness".to_string()]));

        let p3 = r.point("matter:8/on").expect("prise");
        assert!(p3.commande.as_ref().expect("commandable").protege);

        let consigne = r.point("toshiba:Shorai-32/target_temp").expect("consigne");
        assert_eq!(consigne.commande.as_ref().map(|c| c.proprietaire), Some(Service::EnergyManager));
        assert_eq!(consigne.source.service, Service::ToshibaSuzumiRs);
        assert_eq!(consigne.source.serie.as_deref(), Some("toshiba_ac_target_temp_c{zone=\"Shorai-32\"}"));
        assert!(r.point("toshiba:Shorai-32/fan").expect("fan").commande.is_none());
        let regle = r.point("toshiba:Shorai-32/regle").expect("regle");
        assert_eq!((regle.type_valeur, regle.source.service), (TypeValeur::Objet, Service::EnergyManager));
        assert_eq!(regle.source.pointeur.as_deref(), Some("/units/Shorai-32"));
        assert_eq!(regle.source.serie, None);
        let piece = r.point("toshiba:Shorai-32/temp_piece_c").expect("pièce");
        assert_eq!(piece.source.serie.as_deref(), Some("toshiba_room_temp_c{zone=\"Shorai-32\"}"));
        let inconnue = r.point("toshiba:Shorai-32/inconnue").expect("générique");
        assert_eq!((inconnue.type_valeur, inconnue.unite, inconnue.etiquettes.len()), (TypeValeur::Nombre, None, 0));

        let mode = r.point("lg:chauffe-eau/mode").expect("mode");
        assert_eq!(mode.type_valeur, TypeValeur::Enum);
        assert_eq!(mode.valeurs.len(), 3);
        assert_eq!(mode.etiquettes[0], "cmd");
        assert_eq!(r.point("lg:chauffe-eau/power_w").map(|p| p.source.service), Some(Service::DalyBmsServer));

        let pv = r.point("victron:mppt/pv_w").expect("pv");
        assert_eq!(pv.nature, Nature::Calcul);
        assert_eq!(pv.source.serie.as_deref(), Some("sum(venus_mppt_power_w{instance=~\"273|288\"})"));

        let mode = r.point("maison:mode/mode").expect("mode de la maison");
        assert_eq!((mode.type_valeur, mode.commande.as_ref().map(|c| c.actions.len())), (TypeValeur::Texte, Some(4)));
        let radar = r.point("radar:6001a-01/people").expect("radar");
        assert_eq!((radar.source.sujet.as_deref(), radar.source.pointeur.as_deref(), radar.fraicheur_s), (Some("santuario/radar/6001a-01/state"), Some("/values/people"), FRAICHEUR_RADAR_S));
        assert_eq!(r.point("radar:6001a-01/occupied").map(|p| p.type_valeur), Some(TypeValeur::Booleen));
        let ble = r.point("ble:abc/temperature").expect("ble");
        assert_eq!((ble.source.service, ble.fraicheur_s), (Service::BleGateway, FRAICHEUR_BLE_S));
    }

    #[test]
    fn points_de_daly_bms_server() {
        let r = construire(BTreeMap::new());
        let serie = |id: &str| r.point(id).and_then(|p| p.source.serie.clone()).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(serie("bms:1/soc_pct"), "bms_soc{bms_id=\"0x01\"}");
        assert_eq!(serie("bms:1/cellule_max_v"), "bms_max_cell_voltage{bms_id=\"0x01\"}");
        assert_eq!(serie("et112:8/power_w"), "et112_power_w{address=\"0x08\"}");
        assert_eq!(serie("et112:8/energie_import_kwh"), "et112_energy_import_wh{address=\"0x08\"} / 1000");
        assert_eq!(serie("energie:bilan/rendement_jour_kwh"), "solar_yield_kwh");
        assert_eq!(serie("shelly:1/power_w"), "shelly_power_w{id=\"1\"}");
        assert_eq!(serie("shelly:1/canal2_power_w"), "shelly_channel_power_w{id=\"1\",channel=\"1\"}");
        assert_eq!(serie("shelly:1/canal2_energie_kwh"), "shelly_energy_wh{id=\"1\",channel=\"1\"} / 1000");
        let voie = r.point("shelly:1/canal2_relais").expect("voie 2");
        let c = voie.commande.as_ref().expect("départ de la liste « proprietaire »");
        assert_eq!((c.proprietaire, c.actions.clone(), voie.etiquettes[0].as_str()), (Service::HomeRules, vec!["on".to_string(), "off".to_string()], "cmd"));
        let canal = r.point("shelly:1/canal2_power_w").expect("canal 2");
        assert_eq!((canal.nom.as_str(), canal.unite, canal.source.service), ("shelly:1 · Puissance du canal 2", Some(Unite::Watt), Service::DalyBmsServer));
        let alarmes = r.point("bms:1/alarmes").expect("alarmes");
        assert_eq!((alarmes.type_valeur, alarmes.source.serie.as_deref()), (TypeValeur::Objet, None));
        let soc = r.point("bms:1/soc_pct").expect("soc");
        assert_eq!((soc.unite, soc.source.service), (Some(Unite::Pourcent), Service::DalyBmsServer));
        assert_eq!(r.point("energie:bilan/maison_w").map(|p| p.source.service), Some(Service::EnergyManager));
        assert_eq!(r.point("et112:8/energie_import_kwh").and_then(|p| p.unite), Some(Unite::KilowattHeure));
    }

    #[test]
    fn fraicheur_des_sources_de_daly_bms_server() {
        assert_eq!(source_fraicheur("bms_soc{bms_id=\"0x01\"}").as_deref(), Some("bms_0x01"));
        assert_eq!(source_fraicheur("et112_energy_import_wh{address=\"0x0A\"} / 1000").as_deref(), Some("et112_0x0a"));
        assert_eq!(source_fraicheur("tasmota_power_w{id=\"6\"}").as_deref(), Some("tasmota_6"));
        assert_eq!(source_fraicheur("ats_sw_mode").as_deref(), Some("ats"));
        assert_eq!(source_fraicheur("shelly_energy_wh{id=\"1\",channel=\"0\"} / 1000").as_deref(), Some("shelly"));
        assert_eq!(source_fraicheur("sum(venus_mppt_power_w{instance=~\"273\"})"), None);

        let mut s = BTreeMap::new();
        s.insert("lg:chauffe-eau/power_w".to_string(), Some("tasmota_power_w{id=\"6\"}".to_string()));
        let r = construire(s);
        let mut v = releve(&r, &catalogue(), 1_100_000);
        let ages = BTreeMap::from([("bms_0x01".to_string(), 400.0), ("tasmota_6".to_string(), 30.0)]);
        requalifier(&r, &mut v, &ages);
        assert!(v.valider().is_empty());
        let x = |id: &str| v.valeurs.iter().find(|x| x.point == id).cloned().expect(id);
        // Relevé BMS figé depuis 400 s, republié chaque seconde : périmé.
        assert_eq!((x("bms:1/soc_pct").qualite, x("bms:1/soc_pct").age_s), (Qualite::Perimee, Some(400.0)));
        assert_eq!(x("bms:1/soc_pct").ts, Some(1_100_000 - 400_000));
        // Âge de la source plus petit que l'âge MQTT : inchangé (100 s, mesurée).
        assert_eq!((x("lg:chauffe-eau/power_w").qualite, x("lg:chauffe-eau/power_w").age_s), (Qualite::Mesuree, Some(100.0)));
        // Point d'un autre service : jamais touché.
        assert_eq!(x("victron:smartshunt/soc_pct").age_s, Some(100.0));
    }

    #[test]
    fn cles_gardees_dans_l_historique() {
        let c = catalogue();
        let cles = |id: &str, series: &BTreeMap<String, Option<String>>| {
            let mut v: Vec<String> = cles_sans_serie(c.get(id).expect(id), &lieux(), &config(), series).into_iter().collect();
            v.sort();
            v
        };
        let vide = BTreeMap::new();
        // Série pour target_temp, power et la température de pièce ; ni moyenne, ni tableau.
        assert_eq!(cles("toshiba:Shorai-32", &vide), ["fan", "inconnue", "regle"]);
        assert!(cles("victron:smartshunt", &vide).is_empty());
        assert_eq!(cles("victron:mppt", &vide), ["nb"]);
        // Une série de `series.json` retire la clé.
        assert_eq!(cles("lg:chauffe-eau", &vide), ["power_w"]);
        let mut s = BTreeMap::new();
        s.insert("lg:chauffe-eau/power_w".to_string(), Some("tasmota_power_w{id=\"6\"}".to_string()));
        assert!(cles("lg:chauffe-eau", &s).is_empty());
    }

    #[test]
    fn series_du_fichier() {
        let mut s = BTreeMap::new();
        s.insert("lg:chauffe-eau/power_w".to_string(), Some("tasmota_power_w{id=\"6\"}".to_string()));
        s.insert("victron:smartshunt/soc_pct".to_string(), None);
        let r = construire(s);
        assert_eq!(r.point("lg:chauffe-eau/power_w").and_then(|p| p.source.serie.as_deref()), Some("tasmota_power_w{id=\"6\"}"));
        assert_eq!(r.point("victron:smartshunt/soc_pct").and_then(|p| p.source.serie.as_deref()), None);
    }

    #[test]
    fn valeurs_qualifiees() {
        let r = construire(BTreeMap::new());
        let mut c = catalogue();
        c.get_mut("matter:2").expect("lampe").maj_s = 1_100_000 / 1000 - 200_000; // 55 h
        let v = releve(&r, &c, 1_100_000);
        assert!(v.valider().is_empty());
        let q = |id: &str| v.valeurs.iter().find(|x| x.point == id).map(|x| x.qualite).expect(id);
        assert_eq!(q("victron:smartshunt/soc_pct"), Qualite::Mesuree); // 100 s ≤ 120 s
        assert_eq!(q("victron:smartshunt/power_w_moy_300s"), Qualite::Absente); // null
        assert_eq!(q("victron:mppt/pv_w"), Qualite::Estimee);
        assert_eq!(q("matter:2/on"), Qualite::Mesuree); // au changement : l'âge ne compte pas
        assert_eq!(q("matter:8/on"), Qualite::Perimee); // indisponible
        let mut c = catalogue();
        c.get_mut("victron:smartshunt").expect("shunt").maj_s = 1_100_000 / 1000 - 121;
        let v = releve(&r, &c, 1_100_000);
        let soc = v.valeurs.iter().find(|x| x.point == "victron:smartshunt/soc_pct").expect("soc");
        assert_eq!((soc.qualite, soc.age_s), (Qualite::Perimee, Some(121.0)));
    }

    #[test]
    fn filtres_et_csv() {
        let mut r = construire(BTreeMap::new());
        filtrer(&mut r, &Filtre::depuis_listes(None, Some("matter:2, matter:8"), Some("cmd,light")));
        assert_eq!(r.points.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec!["matter:2/on"]);
        let csv = registre_csv(&r);
        let lignes: Vec<&str> = csv.split("\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lignes.len(), 2);
        assert_eq!(
            lignes[1],
            "matter:2/on,matter:2,on,Lumière Thiery · Marche,booleen,,etage-3-chambre-1,cmd light,matter-gateway,\
             santuario/matter/node/2/state,/values/on,,mesure,sur_changement,3600,home-rules,false"
        );
        assert_eq!(champ_csv("a,\"b\""), "\"a,\"\"b\"\"\"");
        let v = releve(&r, &catalogue(), 1_100_000);
        let csv = releve_csv(&r, &v);
        assert!(csv.contains("\r\nmatter:2/on,true,,mesuree,100,true,1000000\r\n"), "{csv}");
    }
}
