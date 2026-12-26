//! Chargement et désérialisation de la configuration TOML.
//!
//! La configuration est lue depuis `/etc/daly-bms/config.toml` par défaut,
//! ou depuis le chemin spécifié par `DALY_CONFIG` ou en argument CLI.

use serde::{Deserialize, Serialize};
use std::path::Path;
use anyhow::{Context, Result};

/// Parse une adresse Modbus au format "0x05" ou "5" en u8.
/// Retourne `None` si le format est invalide (overflow u8 ou non-numérique).
fn parse_modbus_address(s: &str) -> Option<u8> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u8>().ok()
    }
}

// =============================================================================
// Structure principale
// =============================================================================

/// Configuration complète de l'application.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AppConfig {
    #[serde(default)]
    pub serial: SerialConfig,

    #[serde(default)]
    pub api: ApiConfig,

    #[serde(default)]
    pub logging: LoggingConfig,

    #[serde(default)]
    pub mqtt: MqttConfig,

    /// Backend TSDB local redb (metrics-store) — seule source de vérité
    /// des séries temporelles. Cf. `docs/metriques-redb-architecture.md`. Désactivé
    /// par défaut (mode dégradé pour debug).
    #[serde(default)]
    pub metrics_store: MetricsStoreConfig,

    #[serde(default)]
    pub alerts: AlertsConfig,

    #[serde(default)]
    pub read_only: ReadOnlyConfig,

    /// Configurations individuelles par BMS (optionnel)
    #[serde(default)]
    pub bms: Vec<BmsDeviceConfig>,

    /// Lecture des BMS via le bus CAN des cartes parallèles DL-WNT (écoute seule).
    /// Activée, elle remplace le polling RS485 des BMS (`serial.addresses` ignoré) ;
    /// le bus RS485 reste utilisé pour les ET112, l'ATS et le PRALRAN.
    #[serde(default)]
    pub bms_can: BmsCanConfig,

    /// Configuration ET112 (compteurs Carlo Gavazzi RS485)
    #[serde(default)]
    pub et112: Et112Config,

    /// Configuration ATS CHINT NXZB/NXZBN (bus RS485 dédié, parité Even)
    pub ats: Option<AtsConfig>,

    /// Capteur d'irradiance PRALRAN RS485 (sur le bus unifié)
    /// Remplace le service Python `irradiance-rs485`.
    pub irradiance: Option<IrradianceConfig>,

    /// Prises connectées Tasmota (MQTT natif Tasmota)
    #[serde(default)]
    pub tasmota: TasmotaConfig,

    /// Compteurs d'énergie Shelly EM (MQTT natif Shelly)
    #[serde(default)]
    pub shelly: ShellyConfig,

    /// Climatiseurs Toshiba (firmware ESP32) — page /dashboard/toshiba.
    /// Section facultative : les valeurs par défaut suffisent.
    #[serde(default)]
    pub toshiba: ToshibaConfig,

    /// Appareils Matter (passerelle `contrib/matter-gateway`) — page /dashboard/matter.
    /// Section facultative : les valeurs par défaut suffisent.
    #[serde(default)]
    pub matter: MatterConfig,
}

/// ```toml
/// [matter]
/// gateway_url  = "http://127.0.0.1:8091"  # API locale de matter-gateway (http.listen)
/// history_db   = ""   # base SQLite de l'historique ; vide = à côté de metrics_store.db_path
/// history_days = 10   # rétention de l'historique, en jours (comme HA)
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct MatterConfig {
    pub gateway_url: String,
    pub history_db: String,
    pub history_days: u32,
}

impl Default for MatterConfig {
    fn default() -> Self {
        Self { gateway_url: "http://127.0.0.1:8091".into(), history_db: String::new(), history_days: 10 }
    }
}

/// ```toml
/// [toshiba]
/// ota_base_url = "http://192.168.1.141:8099"  # vu par l'ESP32 (= hôte du broker)
/// ota_dir      = "/srv/ota/toshiba"           # dossier servi par ota-server.service
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct ToshibaConfig {
    pub ota_base_url: String,
    pub ota_dir: String,
}

impl Default for ToshibaConfig {
    fn default() -> Self {
        Self {
            ota_base_url: "http://192.168.1.141:8099".into(),
            ota_dir: "/srv/ota/toshiba".into(),
        }
    }
}

// =============================================================================
// Configuration par BMS
// =============================================================================

/// Surcharges de configuration pour un BMS individuel.
///
/// ```toml
/// [[bms]]
/// address        = "0x28"     # adresse RS485 (décimal ou hex)
/// name           = "BMS-360Ah"
/// capacity_ah    = 360.0
/// max_charge_a   = 200.0
/// max_discharge_a= 120.0
/// ```
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct BmsDeviceConfig {
    /// Adresse RS485 (ex : "0x01", "1", "40")
    pub address: String,
    /// Nom affiché dans le dashboard
    pub name: Option<String>,
    /// Capacité nominale installée (Ah)
    pub capacity_ah: Option<f32>,
    /// Courant de charge maximal autorisé (A)
    pub max_charge_a: Option<f32>,
    /// Courant de décharge maximal autorisé (A)
    pub max_discharge_a: Option<f32>,
    /// Index MQTT pour le topic Venus OS (ex: 1 → santuario/bms/1/venus).
    /// Si absent, utilise la position dans le tableau [[bms]] (1-based).
    pub mqtt_index: Option<u8>,
}

impl BmsDeviceConfig {
    /// Parse l'adresse en u8 (supporte "0x28", "40", "1")
    pub fn parsed_address(&self) -> Option<u8> {
        parse_modbus_address(&self.address)
    }
}

impl AppConfig {
    /// Charge la configuration depuis un fichier TOML.
    ///
    /// Les clés inconnues sont signalées sur stderr (audit 2026-06 §12) :
    /// un typo (`pol_interval_ms`) était silencieusement ignoré → la valeur
    /// par défaut s'appliquait sans que personne ne le sache. On n'utilise
    /// PAS `deny_unknown_fields` : `Config.toml` est partagé avec
    /// energy-manager, dont la section `[energy_manager]` est légitimement
    /// inconnue ici (la rejeter casserait le démarrage).
    pub fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Impossible de lire {}", path.display()))?;
        let de = toml::Deserializer::new(&content);
        let mut unknown: Vec<String> = Vec::new();
        let cfg: AppConfig = serde_ignored::deserialize(de, |p| unknown.push(p.to_string()))
            .with_context(|| format!("Erreur de parsing TOML dans {}", path.display()))?;
        // Sections étrangères légitimes du Config.toml partagé : [energy_manager]
        // (energy-manager) et les sections du domaine NanoPi/Venus présentes
        // aussi dans nanoPi/config-nanopi.toml ([venus], [[sensors]], [heat],
        // [heatpump], [meteo]) — on ne signale pas ce qui appartient à un
        // autre consommateur du fichier.
        const FOREIGN_SECTIONS: &[&str] =
            &["energy_manager", "venus", "sensors", "heat", "heatpump", "meteo"];
        for key in unknown.iter().filter(|p| {
            let top = p.split('.').next().unwrap_or(p);
            // `device_instance` sous [[bms]]/[[et112.devices]] : champ
            // documentaire (instance VRM) — le mapping effectif vit dans
            // nanoPi/config-nanopi.toml. Pas un typo.
            !FOREIGN_SECTIONS.contains(&top) && !p.ends_with(".device_instance")
        }) {
            // stderr : le logging tracing n'est pas encore initialisé ici.
            eprintln!(
                "WARN config : clé inconnue `{key}` ignorée dans {} (typo ?)",
                path.display()
            );
        }
        Ok(cfg)
    }

    /// Validation des bornes (audit 2026-06 §12) — à appeler après le parse.
    /// Volontairement minimale : uniquement les invariants dont la violation
    /// produit un comportement pathologique (boucle de polling chaude,
    /// service inopérant), jamais des préférences. Erreur nommant le champ.
    pub fn validate(&self) -> Result<()> {
        fn nz(field: &str, v: u64) -> Result<()> {
            anyhow::ensure!(v > 0, "config invalide : `{field}` doit être > 0 (lu : {v})");
            Ok(())
        }
        // NB : `serial.port` vide est légitime (= auto-détection au démarrage).
        nz("serial.baud", u64::from(self.serial.baud))?;
        nz("serial.poll_interval_ms", self.serial.poll_interval_ms)?;
        nz("serial.ring_buffer_size", self.serial.ring_buffer_size as u64)?;
        nz("et112.poll_interval_ms", self.et112.poll_interval_ms)?;
        if let Some(ats) = &self.ats {
            nz("ats.poll_interval_ms", ats.poll_interval_ms)?;
        }
        if let Some(irr) = &self.irradiance {
            nz("irradiance.poll_interval_ms", irr.poll_interval_ms)?;
        }
        if self.bms_can.enabled {
            nz("bms_can.publish_interval_ms", self.bms_can.publish_interval_ms)?;
            nz("bms_can.stale_after_ms", self.bms_can.stale_after_ms)?;
            nz("bms_can.request_timeout_ms", self.bms_can.request_timeout_ms)?;
            let has_can = !self.bms_can.interface.trim().is_empty();
            let has_rs485 = !self.bms_can.rs485_port.trim().is_empty();
            anyhow::ensure!(
                has_can || has_rs485,
                "config invalide : `bms_can.interface` et `bms_can.rs485_port` sont vides"
            );
            anyhow::ensure!(
                has_can || !self.bms_can.transmit,
                "config invalide : `bms_can.transmit = true` exige `bms_can.interface`"
            );
            if has_rs485 {
                nz("bms_can.rs485_baud", u64::from(self.bms_can.rs485_baud))?;
            }
            anyhow::ensure!(
                !self.bms_can.write_enabled || self.bms_can.transmit || has_rs485,
                "config invalide : `bms_can.write_enabled = true` exige `bms_can.rs485_port` ou `bms_can.transmit = true`"
            );
            anyhow::ensure!(
                self.bms_can.request_gap_ms >= 10,
                "config invalide : `bms_can.request_gap_ms` doit valoir au moins 10 (l'écran Daly espace ses requêtes de 15 à 20 ms)"
            );
        }
        anyhow::ensure!(
            !self.api.bind.trim().is_empty(),
            "config invalide : `api.bind` est vide"
        );
        if self.metrics_store.enabled {
            nz("metrics_store.cache_mb", self.metrics_store.cache_mb as u64)?;
            nz("metrics_store.queue_depth", self.metrics_store.queue_depth as u64)?;
            anyhow::ensure!(
                self.metrics_store.query_max_points >= 0,
                "config invalide : `metrics_store.query_max_points` doit être ≥ 0 (lu : {})",
                self.metrics_store.query_max_points
            );
            anyhow::ensure!(
                !self.metrics_store.db_path.trim().is_empty(),
                "config invalide : `metrics_store.db_path` est vide"
            );
        }
        Ok(())
    }

    /// Charge depuis le chemin par défaut ou `DALY_CONFIG`.
    ///
    /// Ordre de recherche :
    /// 1. Variable d'environnement `DALY_CONFIG`
    /// 2. `./Config.toml` (répertoire courant — développement Windows)
    /// 3. `/etc/daly-bms/config.toml` (déploiement Linux)
    pub fn load_default() -> Result<Self> {
        if let Ok(path) = std::env::var("DALY_CONFIG") {
            return Self::load(Path::new(&path));
        }
        for candidate in &["Config.toml", "/etc/daly-bms/config.toml"] {
            let p = Path::new(candidate);
            if p.exists() {
                return Self::load(p);
            }
        }
        anyhow::bail!("Config non trouvée — ni Config.toml ni /etc/daly-bms/config.toml");
    }

    /// Retourne la liste des adresses BMS configurées.
    pub fn bms_addresses(&self) -> Vec<u8> {
        self.serial.addresses.iter()
            .filter_map(|s| {
                let s = s.trim();
                if s.starts_with("0x") || s.starts_with("0X") {
                    u8::from_str_radix(&s[2..], 16).ok()
                } else {
                    s.parse::<u8>().ok()
                }
            })
            .collect()
    }
}

// =============================================================================
// Sous-sections
// =============================================================================

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SerialConfig {
    /// Chemin du port série (ex: /dev/ttyUSB0)
    pub port: String,
    /// Vitesse en bauds (Daly = 9600)
    pub baud: u32,
    /// Intervalle de polling global (ms)
    pub poll_interval_ms: u64,
    /// Nombre de cellules par défaut
    pub default_cell_count: u8,
    /// Nombre de sondes NTC par défaut
    pub default_temp_sensors: u8,
    /// Taille du ring buffer (snapshots conservés en mémoire)
    pub ring_buffer_size: usize,
    /// Activer la découverte automatique
    pub auto_discover: bool,
    pub auto_discover_start: u8,
    pub auto_discover_end: u8,
    /// Liste explicite d'adresses BMS (ex: ["0x01", "0x02"])
    #[serde(default)]
    pub addresses: Vec<String>,
}

// =============================================================================
// Configuration BMS via CAN (cartes parallèles DL-WNT)
// =============================================================================

/// Lecture du bus CAN des cartes parallèles Daly DL-WNT.
///
/// Le pack N (adresse DIP de sa carte) alimente le `[[bms]]` d'adresse N.
///
/// ```toml
/// [bms_can]
/// enabled             = true
/// interface           = "can0"   # mode fixé par can0-listen.service (/etc/daly-bms/can0.env)
/// publish_interval_ms = 2000     # cadence de publication des snapshots
/// stale_after_ms      = 10000    # pack non publié au-delà de ce silence
/// transmit            = false    # lecture des paramètres à la demande (le Pi5 émet)
/// request_timeout_ms  = 250      # attente d'une réponse de paramètre
/// request_gap_ms      = 20       # intervalle minimal entre deux requêtes
/// write_enabled       = false    # écritures manuelles dans les BMS (niveau 3)
/// rs485_port          = ""       # chaîne RS485 des cartes (Modbus 0x80 + DIP)
/// rs485_baud          = 9600
/// ```
///
/// `transmit = true` exige que `can0` soit configurée sans `listen-only`
/// (`CAN0_LISTEN_ONLY=off` dans `/etc/daly-bms/can0.env`). Les requêtes partent
/// avec la source 0x80, la seule à laquelle les cartes répondent.
///
/// Lecture par la chaîne RS485 des cartes (sans CAN entre les cartes) :
///
/// ```toml
/// [bms_can]
/// enabled    = true
/// interface  = ""                                              # pas de CAN
/// rs485_port = "/dev/serial/by-id/usb-1a86_USB_Serial-if00-port0"
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct BmsCanConfig {
    pub enabled: bool,
    /// Interface CAN ; vide = pas de lecture CAN (exige alors `rs485_port`).
    pub interface: String,
    pub publish_interval_ms: u64,
    pub stale_after_ms: u64,
    pub transmit: bool,
    pub request_timeout_ms: u64,
    pub request_gap_ms: u64,
    /// Écritures dans les BMS (niveau 3), toujours manuelles. Exige `rs485_port` (écritures
    /// Modbus par les cartes, prioritaires) ou `transmit = true` (bus CAN).
    pub write_enabled: bool,
    /// Port série de la chaîne RS485 des cartes DL-WNT ; vide = pas de lecture RS485.
    pub rs485_port: String,
    pub rs485_baud: u32,
}

impl Default for BmsCanConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interface: "can0".to_string(),
            publish_interval_ms: 2000,
            stale_after_ms: 10_000,
            transmit: false,
            request_timeout_ms: 250,
            request_gap_ms: 20,
            write_enabled: false,
            rs485_port: String::new(),
            rs485_baud: 9600,
        }
    }
}

// =============================================================================
// Configuration ET112
// =============================================================================

/// Configuration globale pour les compteurs Carlo Gavazzi ET112.
///
/// Bus RS485 unifié : port et baud hérités du SharedBus global (ttyUSB0).
///
/// ```toml
/// [et112]
/// poll_interval_ms = 5000
/// ring_buffer_size = 720       # 1 heure à 1 mesure / 5s
///
/// [[et112.devices]]
/// address          = "0x07"
/// name             = "Micro-inverseurs"
/// mqtt_index       = 3         # → topic santuario/pvinverter/3/venus
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Et112Config {
    /// Intervalle de polling en ms
    pub poll_interval_ms: u64,
    /// Taille du ring buffer par appareil
    pub ring_buffer_size: usize,
    /// Liste des compteurs ET112 configurés
    #[serde(default)]
    pub devices: Vec<Et112DeviceConfig>,
}

impl Default for Et112Config {
    fn default() -> Self {
        Self {
            poll_interval_ms: 5000,
            ring_buffer_size: 720,
            devices:          Vec::new(),
        }
    }
}

/// Configuration d'un ET112 individuel.
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct Et112DeviceConfig {
    /// Adresse Modbus (ex: "0x03", "3")
    pub address: String,
    /// Nom affiché dans le dashboard
    #[serde(default = "default_et112_name")]
    pub name: String,
    /// Index MQTT → topic `santuario/{service_type}/{mqtt_index}/venus`
    pub mqtt_index: Option<u8>,
    /// Type de service D-Bus : "pvinverter" ou "acload" (défaut: "pvinverter")
    #[serde(default = "default_et112_service_type")]
    pub service_type: String,
    /// Puissance nominale max (W) — pour l'affichage gauge
    pub max_power_w: Option<f32>,
    /// Position sur le bus AC Victron : 0=AC Input, 1=AC Output (défaut)
    #[serde(default = "default_et112_position")]
    pub position: u8,
}

fn default_et112_position() -> u8 { 1 }

const DEFAULT_ET112_SERVICE_TYPE: &str = "pvinverter";
fn default_et112_service_type() -> String { DEFAULT_ET112_SERVICE_TYPE.to_string() }

const DEFAULT_ET112_NAME: &str = "ET112";
fn default_et112_name() -> String { DEFAULT_ET112_NAME.to_string() }

// =============================================================================
// Configuration ATS CHINT
// =============================================================================

/// Configuration du commutateur automatique CHINT ATS (NXZB/NXZBN).
///
/// L'ATS utilise le **bus RS485 unifié** (même port que les BMS Daly, ET112 et irradiance).
/// Câbler l'ATS sur le même bus RS485 `/dev/ttyUSB0`, adresse Modbus unique.
///
/// **IMPORTANT parité** : le bus unifié tourne en 9600-8N1 (aucune parité).
/// Configurer la parité de l'ATS à "None" via son bouton Setup ou via
/// le registre Modbus 0x000E (0=None, 1=Odd, 2=Even) depuis l'ancienne connexion.
///
/// ```toml
/// [ats]
/// enabled          = true
/// address          = 6           # Adresse Modbus configurée sur l'ATS (défaut usine = 6)
/// name             = "ATS CHINT NXZB"
/// poll_interval_ms = 5000
/// mqtt_index       = 1           # → santuario/switch/1/venus → com.victronenergy.switch.mqtt_1
/// device_instance  = 60          # Instance D-Bus Venus OS / VRM
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AtsConfig {
    /// Activer le polling ATS.
    #[serde(default = "default_ats_enabled")]
    pub enabled: bool,

    /// Adresse Modbus de l'ATS (défaut 6, défaut usine CHINT).
    #[serde(default = "default_ats_address")]
    pub address: u8,

    /// Nom affiché dans le dashboard et les logs.
    #[serde(default = "default_ats_name")]
    pub name: String,

    /// Intervalle de polling en ms (défaut 5000 = toutes les 5 secondes).
    #[serde(default = "default_ats_interval")]
    pub poll_interval_ms: u64,

    /// Index MQTT → topic `santuario/switch/{mqtt_index}/venus` (défaut 1).
    #[serde(default = "default_ats_mqtt_index")]
    pub mqtt_index: u8,

    /// Instance D-Bus Venus OS (défaut 60).
    #[serde(default = "default_ats_device_instance")]
    pub device_instance: u16,
}

fn default_ats_enabled()         -> bool   { true }
fn default_ats_address()         -> u8     { 6 }

const DEFAULT_ATS_NAME: &str = "ATS CHINT";
fn default_ats_name()            -> String { DEFAULT_ATS_NAME.to_string() }

fn default_ats_interval()        -> u64    { 5000 }
fn default_ats_mqtt_index()      -> u8     { 1 }
fn default_ats_device_instance() -> u16    { 60 }

impl Et112DeviceConfig {
    /// Parse l'adresse en u8 (supporte "0x03", "3").
    pub fn parsed_address(&self) -> u8 {
        parse_modbus_address(&self.address).unwrap_or_else(|| {
            tracing::warn!(addr = %self.address, "ET112 adresse invalide, fallback 0x03");
            3
        })
    }
}

impl Default for SerialConfig {
    fn default() -> Self {
        Self {
            port:               if cfg!(windows) { "COM1".into() } else { "/dev/ttyUSB0".into() },
            baud:               9600,
            poll_interval_ms:   1000,
            default_cell_count: 16,
            default_temp_sensors: 4,
            ring_buffer_size:   3600,
            auto_discover:      false,
            auto_discover_start: 1,
            auto_discover_end:  16,
            addresses:          vec!["0x01".into()],
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ApiConfig {
    /// Adresse de bind (ex: 0.0.0.0:8000)
    pub bind: String,
    /// Clé API pour les endpoints d'écriture (vide = pas d'auth)
    pub api_key: String,
    /// Activer CORS pour tous les origines
    pub cors_allow_all: bool,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            bind:          "0.0.0.0:8000".into(),
            api_key:       String::new(),
            cors_allow_all: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LoggingConfig {
    /// Niveau de log (trace, debug, info, warn, error)
    pub level: String,
    /// Format (pretty | json)
    pub format: String,
    /// Répertoire pour les logs tournants (daily rolling).
    /// Laisser vide pour désactiver l'écriture sur disque.
    #[serde(default = "default_log_dir")]
    pub log_dir: String,
    /// Nombre de jours de logs à conserver.
    #[serde(default = "default_log_keep_days")]
    pub log_keep_days: u64,
}

fn default_log_dir() -> String { "/var/log/daly-bms".into() }
fn default_log_keep_days() -> u64 { 7 }

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level:         "info".into(),
            format:        "pretty".into(),
            log_dir:       default_log_dir(),
            log_keep_days: default_log_keep_days(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct MqttConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub topic_prefix: String,
    pub publish_interval_sec: f64,
    pub username: Option<String>,
    pub password: Option<String>,
    /// "json" | "simple"
    pub format: String,
}

impl MqttConfig {
    #[allow(dead_code)]
    pub fn default_enabled() -> Self {
        Self {
            enabled:              false,
            host:                 "localhost".into(),
            port:                 1883,
            topic_prefix:         "santuario/bms".into(),
            publish_interval_sec: 5.0,
            username:             None,
            password:             None,
            format:               "json".into(),
        }
    }
}

/// Section `[metrics_store]` — backend TSDB redb (seule source de vérité).
/// Cf. `docs/metriques-redb-architecture.md`. Une fois `enabled = true` :
/// - la base redb est ouverte au démarrage à `db_path` ;
/// - les samples produits par les snapshots (`redb_writes.rs`) sont
///   poussés vers le writer batché (`try_write`, non bloquant) ;
/// - la tâche de maintenance (compaction raw→hourly→daily) tourne
///   selon `maintenance_interval_hours`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MetricsStoreConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Chemin du fichier redb (créé s'il n'existe pas).
    #[serde(default = "default_metrics_db_path")]
    pub db_path: String,
    /// Taille du cache redb en MiB (défaut 64).
    #[serde(default = "default_metrics_cache_mb")]
    pub cache_mb: usize,
    /// Profondeur de la queue mpsc entre producteurs et writer (défaut
    /// 10 000 ⇒ ~13 min de prod à 12 samples/s).
    #[serde(default = "default_metrics_queue_depth")]
    pub queue_depth: usize,
    /// Intervalle de la passe de compaction tiered en heures (défaut 6 ⇒
    /// 4 passes/jour). 0 = désactivé.
    #[serde(default = "default_metrics_maintenance_hours")]
    pub maintenance_interval_hours: u64,
    /// Rétention raw (jours).
    #[serde(default = "default_metrics_raw_days")]
    pub raw_retention_days: u32,
    /// Rétention hourly (jours).
    #[serde(default = "default_metrics_hourly_days")]
    pub hourly_retention_days: u32,
    /// Rétention daily (jours).
    #[serde(default = "default_metrics_daily_days")]
    pub daily_retention_days: u32,
    /// Backend par défaut — kept for backward compat avec les vieux
    /// `Config.toml` qui ont encore `default_backend = "..."`. Ignoré
    /// depuis Phase 5 cleanup : metrics-store est la seule TSDB.
    #[serde(default = "default_metrics_query_backend")]
    #[allow(dead_code)]
    pub default_backend: String,
    /// Borne du nombre de points par requête `query_range` (audit 2026-06 §3).
    /// Défaut 11 000 = limite Prometheus. 0 = désactivé (déconseillé : une
    /// requête à step minuscule peut allouer sans limite — OOM du Pi).
    #[serde(default = "default_metrics_query_max_points")]
    pub query_max_points: i64,
    /// Plancher global d'écriture redb en secondes (défaut 5 = résolution fine).
    /// Une série est écrite au plus 1× par cet intervalle (relevé au-dessus des
    /// planchers par tier). Le porter à 30 divise le débit de commits redb par
    /// 6 MAIS ne corrige PAS la fuite RSS (cf. docs/diagnostic-depannage.md
    /// §20) — restauré à 5 le 2026-06-14.
    #[serde(default = "default_metrics_write_interval_secs")]
    pub raw_write_interval_secs: u64,
}

fn default_metrics_db_path() -> String { "/mnt/nvme/daly-bms/metrics.redb".into() }
fn default_metrics_cache_mb() -> usize { 64 }
fn default_metrics_queue_depth() -> usize { 10_000 }
fn default_metrics_maintenance_hours() -> u64 { 6 }
fn default_metrics_raw_days() -> u32 { 30 }
fn default_metrics_hourly_days() -> u32 { 365 }
fn default_metrics_daily_days() -> u32 { 5 * 365 }
fn default_metrics_query_backend() -> String { "redb".into() }
fn default_metrics_query_max_points() -> i64 { metrics_store::promql::DEFAULT_MAX_RANGE_POINTS }
fn default_metrics_write_interval_secs() -> u64 { 5 }

impl Default for MetricsStoreConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            db_path: default_metrics_db_path(),
            cache_mb: default_metrics_cache_mb(),
            queue_depth: default_metrics_queue_depth(),
            maintenance_interval_hours: default_metrics_maintenance_hours(),
            raw_retention_days: default_metrics_raw_days(),
            hourly_retention_days: default_metrics_hourly_days(),
            daily_retention_days: default_metrics_daily_days(),
            default_backend: default_metrics_query_backend(),
            query_max_points: default_metrics_query_max_points(),
            raw_write_interval_secs: default_metrics_write_interval_secs(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct AlertsConfig {
    pub db_path: String,
    pub check_interval_sec: f64,
    pub telegram_token: String,
    pub telegram_chat_id: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_username: String,
    pub smtp_password: String,
    pub smtp_from: String,
    pub smtp_to: String,
    #[serde(default)]
    pub thresholds: AlertThresholds,
    /// Durée minimale avant déclenchement (secondes). 0 = immédiat (comportement legacy).
    #[serde(default)]
    pub soc_critical_for_secs: u64,
    #[serde(default)]
    pub soc_low_for_secs: u64,
    #[serde(default)]
    pub temp_high_for_secs: u64,
    #[serde(default)]
    pub current_high_for_secs: u64,
    #[serde(default)]
    pub voltage_for_secs: u64,
    /// Heure locale d'envoi du bilan quotidien sur Telegram (« HH:MM »). Vide = désactivé.
    /// Voir `bridges::daily_report`.
    #[serde(default = "default_daily_report_time")]
    pub daily_report_time: String,
    /// Adresse de home-rules pour la section « Automatismes » du bilan quotidien
    /// (`GET {url}/api/bilan`). Vide = pas de section.
    #[serde(default = "default_daily_report_home_rules_url")]
    pub daily_report_home_rules_url: String,
    /// Fichier des règles d'alerte PromQL (modèle : `contrib/alert-rules.toml`,
    /// référence : docs/alertes.md). Fichier absent ou chemin vide = évaluation
    /// PromQL désactivée ; fichier invalide = désactivée, erreurs au journal.
    #[serde(default = "default_alert_rules_file")]
    pub rules_file: String,
}

fn default_daily_report_time() -> String { "23:55".into() }
fn default_daily_report_home_rules_url() -> String { "http://127.0.0.1:8092".into() }
fn default_alert_rules_file() -> String { "/etc/daly-bms/alert-rules.toml".into() }

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AlertThresholds {
    pub cell_ovp_v: f32,
    pub cell_uvp_v: f32,
    pub cell_delta_mv: f32,
    pub soc_low_percent: f32,
    pub soc_critical_percent: f32,
    pub temp_high_c: f32,
    pub current_high_a: f32,
    /// Tension de pack trop haute (V) — règle ESS pack_ovp.
    #[serde(default = "default_pack_ovp_v")]
    pub pack_ovp_v: f32,
    /// Tension de pack trop basse (V) — règle ESS pack_uvp.
    #[serde(default = "default_pack_uvp_v")]
    pub pack_uvp_v: f32,
}

// Seuils d'alerte par défaut — valeurs de production (voir CLAUDE.md §5).
// Ne pas modifier sans mettre à jour la documentation.
const DEFAULT_CELL_OVP_V:           f32 = 3.60;
const DEFAULT_CELL_UVP_V:           f32 = 2.90;
const DEFAULT_CELL_DELTA_MV:        f32 = 100.0;
const DEFAULT_SOC_LOW_PERCENT:      f32 = 20.0;
const DEFAULT_SOC_CRITICAL_PERCENT: f32 = 10.0;
const DEFAULT_TEMP_HIGH_C:          f32 = 45.0;
const DEFAULT_CURRENT_HIGH_A:       f32 = 80.0;
const DEFAULT_PACK_OVP_V:           f32 = 57.0;
const DEFAULT_PACK_UVP_V:           f32 = 44.0;

fn default_pack_ovp_v() -> f32 { DEFAULT_PACK_OVP_V }
fn default_pack_uvp_v() -> f32 { DEFAULT_PACK_UVP_V }

impl Default for AlertThresholds {
    fn default() -> Self {
        Self {
            cell_ovp_v:            DEFAULT_CELL_OVP_V,
            cell_uvp_v:            DEFAULT_CELL_UVP_V,
            cell_delta_mv:         DEFAULT_CELL_DELTA_MV,
            soc_low_percent:       DEFAULT_SOC_LOW_PERCENT,
            soc_critical_percent:  DEFAULT_SOC_CRITICAL_PERCENT,
            temp_high_c:           DEFAULT_TEMP_HIGH_C,
            current_high_a:        DEFAULT_CURRENT_HIGH_A,
            pack_ovp_v:            DEFAULT_PACK_OVP_V,
            pack_uvp_v:            DEFAULT_PACK_UVP_V,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct ReadOnlyConfig {
    pub enabled: bool,
}

// =============================================================================
// Configuration capteur irradiance PRALRAN
// =============================================================================

/// Configuration du capteur d'irradiance solaire PRALRAN RS485.
///
/// Le capteur utilise le **bus RS485 unifié** (même port que les BMS Daly).
/// Aucun `port` / `baud` à configurer ici — ils sont hérités de `[serial]`.
///
/// ```toml
/// [irradiance]
/// address          = "0x05"
/// name             = "Irradiance PRALRAN"
/// poll_interval_ms = 5000
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct IrradianceConfig {
    /// Adresse Modbus du capteur (ex: "0x05", "5")
    pub address: String,
    /// Nom affiché dans les logs et le dashboard
    #[serde(default = "default_irradiance_name")]
    pub name: String,
    /// Intervalle de polling en ms (défaut 5000)
    #[serde(default = "default_irradiance_interval")]
    pub poll_interval_ms: u64,
}

const DEFAULT_IRRADIANCE_NAME: &str = "Irradiance PRALRAN";
fn default_irradiance_name() -> String { DEFAULT_IRRADIANCE_NAME.to_string() }
fn default_irradiance_interval() -> u64 { 5000 }

impl IrradianceConfig {
    /// Parse l'adresse en u8 (supporte "0x05", "5")
    pub fn parsed_address(&self) -> u8 {
        parse_modbus_address(&self.address).unwrap_or_else(|| {
            tracing::warn!(addr = %self.address, "Irradiance adresse invalide, fallback 0x05");
            5
        })
    }
}

// =============================================================================
// Configuration prises Tasmota
// =============================================================================

/// Configuration globale pour les prises connectées Tasmota.
///
/// Tasmota publie nativement via MQTT :
///   tele/{tasmota_id}/SENSOR  → énergie, puissance, tension, courant
///   stat/{tasmota_id}/POWER   → état relais ON/OFF
///
/// ```toml
/// [tasmota]
/// ring_buffer_size = 720
///
/// [[tasmota.devices]]
/// id           = 1
/// tasmota_id   = "tasmota_01"
/// name         = "Prise Salon"
/// mqtt_index   = 1
/// service_type = "switch"
/// device_instance = 500
/// ```
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TasmotaConfig {
    /// Taille du ring buffer par appareil
    pub ring_buffer_size: usize,
    /// Liste des prises Tasmota configurées
    #[serde(default)]
    pub devices: Vec<TasmotaDeviceConfig>,
}

impl Default for TasmotaConfig {
    fn default() -> Self {
        Self {
            ring_buffer_size: 720,
            devices:          Vec::new(),
        }
    }
}

/// Configuration d'une prise Tasmota individuelle.
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct TasmotaDeviceConfig {
    /// Identifiant interne unique (clé du ring buffer, ex: 1)
    pub id: u8,
    /// Nom du device Tasmota dans les topics MQTT (ex: "tasmota_01")
    pub tasmota_id: String,
    /// Nom affiché dans le dashboard
    #[serde(default = "default_tasmota_name")]
    pub name: String,
    /// Index MQTT → forward vers Venus OS : `santuario/{service_type}/{mqtt_index}/venus`
    pub mqtt_index: Option<u8>,
    /// Type de service D-Bus : "switch" (défaut) ou "acload"
    #[serde(default = "default_tasmota_service_type")]
    pub service_type: String,
    /// Instance D-Bus Venus OS (ex: 500)
    pub device_instance: Option<u16>,
    /// Réseau AC qui alimente la prise : "AC-1" (MultiPlus, via l'ATS) ou "AC-2" (Inverter RS
    /// Smart). Regroupe les prises dans la visualisation ; optionnel.
    #[serde(default)]
    pub network: Option<String>,
}

const DEFAULT_TASMOTA_NAME: &str = "Tasmota";
fn default_tasmota_name()         -> String { DEFAULT_TASMOTA_NAME.to_string() }

const DEFAULT_TASMOTA_SERVICE_TYPE: &str = "switch";
fn default_tasmota_service_type() -> String { DEFAULT_TASMOTA_SERVICE_TYPE.to_string() }

const DEFAULT_SHELLY_NAME: &str = "Shelly";
fn default_shelly_name()          -> String { DEFAULT_SHELLY_NAME.to_string() }

// =============================================================================
// Configuration Shelly (stub — implémentation future)
// =============================================================================

/// Configuration des compteurs d'énergie Shelly EM (MQTT natif Shelly).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ShellyConfig {
    /// Taille du ring buffer par appareil
    pub ring_buffer_size: usize,
    /// Liste des appareils Shelly configurés
    #[serde(default)]
    pub devices: Vec<ShellyDeviceConfig>,
}

impl Default for ShellyConfig {
    fn default() -> Self {
        Self {
            ring_buffer_size: 720,
            devices:          Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_modbus_address_hex_lowercase() {
        assert_eq!(parse_modbus_address("0x05"), Some(5));
        assert_eq!(parse_modbus_address("0xff"), Some(255));
    }

    #[test]
    fn parse_modbus_address_hex_uppercase() {
        assert_eq!(parse_modbus_address("0X05"), Some(5));
        assert_eq!(parse_modbus_address("0XFF"), Some(255));
    }

    #[test]
    fn parse_modbus_address_decimal() {
        assert_eq!(parse_modbus_address("5"), Some(5));
        assert_eq!(parse_modbus_address("255"), Some(255));
    }

    #[test]
    fn parse_modbus_address_whitespace_trimmed() {
        assert_eq!(parse_modbus_address("  0x07 "), Some(7));
        assert_eq!(parse_modbus_address(" 40 "), Some(40));
    }

    #[test]
    fn parse_modbus_address_invalid_returns_none() {
        assert_eq!(parse_modbus_address(""), None);
        assert_eq!(parse_modbus_address("0xZZ"), None);
        assert_eq!(parse_modbus_address("300"), None); // overflow u8
        assert_eq!(parse_modbus_address("not-a-number"), None);
    }

    #[test]
    fn alert_thresholds_defaults_unchanged() {
        let t = AlertThresholds::default();
        assert_eq!(t.cell_ovp_v, 3.60);
        assert_eq!(t.cell_uvp_v, 2.90);
        assert_eq!(t.cell_delta_mv, 100.0);
        assert_eq!(t.soc_low_percent, 20.0);
        assert_eq!(t.soc_critical_percent, 10.0);
        assert_eq!(t.temp_high_c, 45.0);
        assert_eq!(t.current_high_a, 80.0);
        assert_eq!(t.pack_ovp_v, 57.0);
        assert_eq!(t.pack_uvp_v, 44.0);
    }
}

/// Configuration d'un appareil Shelly individuel (stub).
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct ShellyDeviceConfig {
    /// Identifiant interne unique
    pub id: u8,
    /// Identifiant du device Shelly dans les topics MQTT (ex: "shellyem-A1B2C3")
    pub shelly_id: String,
    /// Nom affiché dans le dashboard
    #[serde(default = "default_shelly_name")]
    pub name: String,
}
