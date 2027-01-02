use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

// ---------------------------------------------------------------------------
// Top-level config — read from the same Config.toml as daly-bms-server
// (section [energy_manager]) or from ENERGY_CONFIG env var.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct EnergyConfig {
    pub energy_manager: EnergyManagerConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnergyManagerConfig {
    #[serde(default)]
    pub mqtt: MqttConfig,
    #[serde(default)]
    pub api: ApiConfig,
    pub victron: VictronConfig,
    #[serde(default)]
    pub open_meteo: OpenMeteoConfig,
    #[serde(default)]
    pub lg_thinq: LgThinqConfig,
    #[serde(default)]
    pub charge_current: ChargeCurrent,
    #[serde(default)]
    pub deye: DeyeConfig,
    #[serde(default)]
    pub water_heater: WaterHeaterConfig,
    #[serde(default)]
    pub solar: SolarConfig,
    #[serde(default)]
    pub platform: PlatformConfig,
    #[serde(default)]
    pub toshiba_ac: ToshibaAcConfig,
}

// ---------------------------------------------------------------------------
// MQTT
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct MqttConfig {
    #[serde(default = "default_mqtt_host")]
    pub host: String,
    #[serde(default = "default_mqtt_port")]
    pub port: u16,
    #[serde(default = "default_client_id")]
    pub client_id: String,
    pub username: Option<String>,
    pub password: Option<String>,
    #[serde(default = "default_keep_alive_secs")]
    pub keep_alive_secs: u64,
    #[serde(default = "default_reconnect_delay_secs")]
    pub reconnect_delay_secs: u64,
}

fn default_mqtt_host() -> String { "192.168.1.141".into() }
fn default_mqtt_port() -> u16 { 1883 }
fn default_client_id() -> String { format!("energy-manager-{}", uuid::Uuid::new_v4()) }
fn default_keep_alive_secs() -> u64 { 60 }
fn default_reconnect_delay_secs() -> u64 { 5 }

impl Default for MqttConfig {
    fn default() -> Self {
        Self {
            host: default_mqtt_host(),
            port: default_mqtt_port(),
            client_id: default_client_id(),
            username: None,
            password: None,
            keep_alive_secs: default_keep_alive_secs(),
            reconnect_delay_secs: default_reconnect_delay_secs(),
        }
    }
}

// ---------------------------------------------------------------------------
// API / WebSocket server
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct ApiConfig {
    #[serde(default = "default_bind")]
    pub bind: String,
}

fn default_bind() -> String { "0.0.0.0:8081".into() }

impl Default for ApiConfig {
    fn default() -> Self {
        Self { bind: default_bind() }
    }
}

// ---------------------------------------------------------------------------
// Victron / Venus OS identifiers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct VictronConfig {
    /// Victron GX portal ID (e.g. "d81d13b31a8b")
    pub portal_id: String,
    /// VEBus device instance (e.g. 276 — derived from the GX VE.Bus port, Cerbo GX MK3 ttyS4)
    #[serde(default = "default_vebus_instance")]
    pub vebus_instance: u32,
    /// MPPT 1 device instance (e.g. 273)
    #[serde(default = "default_mppt1_instance")]
    pub mppt1_instance: u32,
    /// MPPT 2 device instance (e.g. 289)
    #[serde(default = "default_mppt2_instance")]
    pub mppt2_instance: u32,
    /// All solar-charger (MPPT) instances to follow: daily yield, per-charger detail and
    /// the DEYE "MPPT full" decision. Empty → falls back to `[mppt1_instance, mppt2_instance]`.
    #[serde(default)]
    pub mppt_instances: Vec<u32>,
    /// PVInverter device instance (e.g. 32)
    #[serde(default = "default_pvinv_instance")]
    pub pvinverter_instance: u32,
    /// Shelly device ID for DEYE relay (e.g. "shellypro2pm-ec62608840a4")
    #[serde(default)]
    pub shelly_deye_id: String,
    /// Shelly switch channel for DEYE (0-indexed) — legacy single-channel fallback.
    #[serde(default)]
    pub shelly_deye_channel: u8,
    /// Shelly switch channels for the DEYE relays (0-indexed, one per DEYE).
    /// When non-empty this takes precedence over `shelly_deye_channel`.
    /// Example: `[0, 1]` to drive both channels of a Shelly Pro 2PM.
    #[serde(default)]
    pub shelly_deye_channels: Vec<u8>,
    /// Tasmota du chauffe-eau LG (topic MQTT, ex. "tongou_B459B8") : relais + mesure ; vide = désactivé
    #[serde(default)]
    pub tasmota_waterheater_id: String,
    /// SmartShunt device instance on Venus OS (VRM ID 274)
    #[serde(default = "default_smartshunt_instance")]
    pub smartshunt_instance: u32,
    /// Inverter RS (réseau AC-2) : instance VRM du service Venus `inverter` (VE.Can).
    /// 0 par défaut (instance attribuée par VRM au RS 48/6000 HQ2634DFG72).
    #[serde(default)]
    pub inverter_rs_instance: u32,
}

fn default_vebus_instance() -> u32 { 276 }
fn default_mppt1_instance() -> u32 { 273 }
fn default_mppt2_instance() -> u32 { 289 }

impl VictronConfig {
    /// MPPT instances actually followed (`mppt_instances`, or `[mppt1, mppt2]` when empty),
    /// deduplicated, configured order preserved.
    pub fn mppt_list(&self) -> Vec<u32> {
        let src = if self.mppt_instances.is_empty() {
            vec![self.mppt1_instance, self.mppt2_instance]
        } else {
            self.mppt_instances.clone()
        };
        let mut out = Vec::with_capacity(src.len());
        for i in src {
            if !out.contains(&i) {
                out.push(i);
            }
        }
        out
    }
}
fn default_pvinv_instance() -> u32 { 32 }
fn default_smartshunt_instance() -> u32 { 274 }

// ---------------------------------------------------------------------------
// Open-Meteo
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct OpenMeteoConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_latitude")]
    pub latitude: f64,
    #[serde(default = "default_longitude")]
    pub longitude: f64,
    #[serde(default = "default_meteo_interval_secs")]
    pub poll_interval_secs: u64,
}

fn default_latitude() -> f64 { 43.9025 }
fn default_longitude() -> f64 { 7.8364 }
fn default_meteo_interval_secs() -> u64 { 300 }

impl Default for OpenMeteoConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            latitude: default_latitude(),
            longitude: default_longitude(),
            poll_interval_secs: default_meteo_interval_secs(),
        }
    }
}

// ---------------------------------------------------------------------------
// LG ThinQ
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct LgThinqConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Base URL for the API (e.g. "https://api-eic.lgthinq.com")
    #[serde(default = "default_lg_base_url")]
    pub base_url: String,
    /// Device ID (read from env LG_DEVICE_ID or Config.toml)
    #[serde(default)]
    pub device_id: String,
    /// Bearer token (read from env LG_BEARER_TOKEN or Config.toml)
    #[serde(default)]
    pub bearer_token: String,
    /// API key (read from env LG_API_KEY or Config.toml)
    #[serde(default)]
    pub api_key: String,
    /// x-country header (e.g. "FR")
    #[serde(default = "default_lg_country")]
    pub country: String,
    /// x-client-id header
    #[serde(default = "default_lg_client_id")]
    pub client_id: String,
    #[serde(default = "default_lg_poll_secs")]
    pub poll_interval_secs: u64,
    #[serde(default = "default_lg_vm_url")]
    pub vm_url: String,
}

fn default_lg_base_url()  -> String { "https://api-eic.lgthinq.com".into() }
fn default_lg_country()   -> String { "FR".into() }
fn default_lg_client_id() -> String { "energy-manager".into() }
fn default_lg_poll_secs() -> u64 { 600 }
fn default_lg_vm_url()    -> String { "http://127.0.0.1:8080".into() }

impl Default for LgThinqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: default_lg_base_url(),
            device_id: String::new(),
            bearer_token: String::new(),
            api_key: String::new(),
            country: default_lg_country(),
            client_id: default_lg_client_id(),
            poll_interval_secs: default_lg_poll_secs(),
            vm_url: default_lg_vm_url(),
        }
    }
}

// ---------------------------------------------------------------------------
// Charge current logic
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct ChargeCurrent {
    /// Max charge current when off-grid (A)
    #[serde(default = "default_offgrid_charge_a")]
    pub offgrid_max_a: f64,
    /// Charge current when grid is connected and PV excess (A)
    #[serde(default = "default_pgrid_pv_a")]
    pub grid_pv_excess_a: f64,
    /// Charge current when grid is connected and no PV excess (A)
    #[serde(default)]
    pub grid_no_excess_a: f64,
    /// Minimum PV excess to trigger grid_pv_excess_a (W)
    #[serde(default = "default_pv_excess_threshold_w")]
    pub pv_excess_threshold_w: f64,
}

fn default_offgrid_charge_a() -> f64 { 70.0 }
fn default_pgrid_pv_a() -> f64 { 4.0 }
fn default_pv_excess_threshold_w() -> f64 { 50.0 }

impl Default for ChargeCurrent {
    fn default() -> Self {
        Self {
            offgrid_max_a: default_offgrid_charge_a(),
            grid_pv_excess_a: default_pgrid_pv_a(),
            grid_no_excess_a: 0.0,
            pv_excess_threshold_w: default_pv_excess_threshold_w(),
        }
    }
}

// ---------------------------------------------------------------------------
// DEYE command logic
// ---------------------------------------------------------------------------

/// Appareil dont la fréquence AC-Out pilote la coupure DEYE : celui qui forme le réseau
/// sur lequel les DEYE sont raccordés.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeyeFreqSource {
    /// Inverter RS (`N/{portal}/inverter/{inverter_rs_instance}/Ac/Out/L1/F`) — réseau AC-2,
    /// celui des DEYE.
    #[default]
    InverterRs,
    /// MultiPlus (`N/{portal}/vebus/{vebus_instance}/Ac/Out/L1/F`) — réseau AC-1.
    Vebus,
}

impl DeyeFreqSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::InverterRs => "inverter_rs",
            Self::Vebus => "vebus",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DeyeConfig {
    /// Source de la fréquence AC-Out lue par la décision (`"inverter_rs"` par défaut,
    /// `"vebus"` = MultiPlus).
    #[serde(default)]
    pub freq_source: DeyeFreqSource,
    /// Single frequency boundary (Hz): freq ≥ this → cut side (debounced by `cut_delay_secs`,
    /// or immediate at `freq_hard_hz`); freq < this → restore side. No dead band. Set below
    /// the DEYE's own 51.5 Hz self-trip so the Shelly relay pre-empts it.
    #[serde(default = "default_freq_high")]
    pub freq_high_hz: f64,
    /// Hard frequency threshold for an immediate cut, bypassing the debounce (Hz).
    /// Safety net if the frequency ramps quickly toward the 51.5 Hz self-trip.
    #[serde(default = "default_freq_hard")]
    pub freq_hard_hz: f64,
    /// Debounce before a soft cut: frequency must stay at/above the boundary this long (seconds).
    #[serde(default = "default_cut_delay_secs")]
    pub cut_delay_secs: u64,
    /// Sustained below-boundary time required before restoring the DEYE (seconds).
    /// Also the anti-oscillation guard: a cut DEYE can only restore after this clear time.
    #[serde(default = "default_reenable_delay_secs")]
    pub reenable_delay_secs: u64,
    /// Period at which the desired relay state is re-asserted on every channel,
    /// so the physical relay reconverges after a missed command or Shelly reboot (seconds).
    #[serde(default = "default_relay_resync_secs")]
    pub relay_resync_secs: u64,
    /// Cut the DEYE based on the MPPT charge stage (battery topping/full), on top of the
    /// AC-frequency machine. Lets the battery finish charging on the DC-coupled MPPT alone,
    /// pre-empting the AC-out frequency rise. Disable to fall back to frequency-only.
    #[serde(default)]
    pub mppt_cut_enabled: bool,
    /// MPPT solar-charger State codes meaning "battery topping off / full" → cut & hold DEYE.
    /// Default [4,5,6] = Absorption, Float, Storage (3=Bulk means the battery still charges,
    /// so a charger in Bulk allows restore).
    #[serde(default = "default_mppt_full_states")]
    pub mppt_full_states: Vec<i64>,
    /// Freshness window for the DEYE decision inputs (frequency + MPPT State), in seconds.
    /// Beyond this a telemetry value is considered stale (topic silent): a stale MPPT State
    /// no longer blocks restore, and a stale frequency is treated as nominal (restore allowed,
    /// the DEYE 51.5 Hz auto-trip being the hardware net). Must stay well above the Venus
    /// keepalive period (30 s) to avoid false positives. Default 90 s (3× keepalive).
    #[serde(default = "default_input_max_age_secs")]
    pub input_max_age_secs: u64,
    /// Réglages de la coupure (`freq_high_hz`, `freq_hard_hz`, `cut_delay_secs`,
    /// `reenable_delay_secs`, `mppt_cut_enabled`) : `energy-manager` (ceux de ce fichier, défaut)
    /// ou `automatismes` (ceux publiés par home-rules sur `santuario/em/deye/reglages`, retenus ;
    /// ceux du fichier tant qu'aucun n'est reçu). Rechargeable à chaud, comme ces cinq réglages.
    #[serde(default)]
    pub reglages_pilote: crate::logic::water_heater::decision::Pilote,
}

fn default_freq_high() -> f64 { 51.0 }
fn default_freq_hard() -> f64 { 51.3 }
fn default_cut_delay_secs() -> u64 { 3 }
fn default_reenable_delay_secs() -> u64 { 45 }
fn default_relay_resync_secs() -> u64 { 60 }
fn default_mppt_full_states() -> Vec<i64> { vec![4, 5, 6] }
fn default_input_max_age_secs() -> u64 { 90 }

impl Default for DeyeConfig {
    fn default() -> Self {
        Self {
            freq_source: DeyeFreqSource::default(),
            freq_high_hz: default_freq_high(),
            freq_hard_hz: default_freq_hard(),
            cut_delay_secs: default_cut_delay_secs(),
            reenable_delay_secs: default_reenable_delay_secs(),
            relay_resync_secs: default_relay_resync_secs(),
            mppt_cut_enabled: false,
            mppt_full_states: default_mppt_full_states(),
            input_max_age_secs: default_input_max_age_secs(),
            reglages_pilote: Default::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Water heater management
// ---------------------------------------------------------------------------

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WaterHeaterConfig {
    /// Kept for TOML compatibility — no longer used in rule evaluation
    #[serde(default = "default_solar_min_w")]
    pub solar_min_w: f64,
    /// Kept for TOML compatibility — no longer used in rule evaluation
    #[serde(default = "default_debounce_secs")]
    pub debounce_secs: u64,
    /// Minimum time between two mode changes (seconds)
    #[serde(default = "default_mode_change_min_secs")]
    pub mode_change_min_secs: u64,
    /// Target temperature in HEAT_PUMP mode (°C)
    #[serde(default = "default_hp_target_c")]
    pub heat_pump_target_c: f64,
    /// Target temperature in VACATION mode (°C)
    #[serde(default = "default_vacation_target_c")]
    pub vacation_target_c: f64,
    /// Delay after mode change before setting temperature (seconds)
    #[serde(default = "default_temp_set_delay_secs")]
    pub temp_set_delay_secs: u64,
    /// Keepalive interval for Venus OS watchdog (seconds)
    #[serde(default = "default_keepalive_secs")]
    pub keepalive_secs: u64,
    /// Minimum irradiance to allow HEAT_PUMP mode (W/m²)
    #[serde(default = "default_irradiance_min_wm2")]
    pub irradiance_min_wm2: f64,
    /// Minimum battery SOC to allow HEAT_PUMP mode (%)
    #[serde(default = "default_soc_min_pct")]
    pub soc_min_pct: f64,
    /// Température à partir de laquelle la cuve est considérée « cible atteinte » (°C).
    /// Si la température actuelle reste ≥ ce seuil pendant `temp_max_hold_secs`,
    /// la règle force le passage en VACATION (inutile de maintenir la pompe à chaleur).
    #[serde(default = "default_temp_max_c")]
    pub temp_max_c: f64,
    /// Durée de maintien à `temp_max_c` avant de forcer VACATION (secondes). Défaut : 600 (10 min).
    #[serde(default = "default_temp_max_hold_secs")]
    pub temp_max_hold_secs: u64,
    /// Batterie pleine : SOC au-dessus duquel TURBO remplace HEAT_PUMP (%). Défaut : 98.
    #[serde(default = "default_turbo_soc_enter_pct")]
    pub turbo_soc_enter_pct: f64,
    /// Hystérésis : une fois en TURBO, maintien tant que SOC ≥ ce seuil (%). Défaut : 95.
    #[serde(default = "default_turbo_soc_exit_pct")]
    pub turbo_soc_exit_pct: f64,
    /// Target temperature in TURBO mode (°C). Défaut : 60.
    #[serde(default = "default_turbo_target_c")]
    pub turbo_target_c: f64,
    /// Décharge batterie : puissance SmartShunt moyenne sous `-discharge_block_w` → un cran de
    /// moins (TURBO → HEAT_PUMP, HEAT_PUMP → VACATION) — sur le cycle de 5 min, et sur la
    /// dernière minute pour la coupure rapide (toutes les 30 s, sans cooldown). En VACATION,
    /// empêche le démarrage. Tolérance en W. Défaut : 50.
    #[serde(default = "default_discharge_block_w")]
    pub discharge_block_w: f64,
    /// Après une descente pour décharge, le mode quitté reste interdit pendant ce délai (s) :
    /// TURBO après TURBO → HEAT_PUMP, HEAT_PUMP et TURBO après HEAT_PUMP → VACATION. Défaut : 1800.
    #[serde(default = "default_discharge_lockout_secs")]
    pub discharge_lockout_secs: u64,
    /// Tolérance de démarrage (s) : après un passage vers un mode qui consomme plus, la
    /// décharge ne déclenche pas de descente pendant ce délai (démarrage du LG + remontée des
    /// MPPT batterie pleine), sauf dépassement de `start_grace_max_wh`. Défaut : 300.
    #[serde(default = "default_start_grace_secs")]
    pub start_grace_secs: u64,
    /// Budget du démarrage : énergie maximale fournie par la batterie pendant la tolérance de
    /// démarrage (Wh) ; au-delà, un cran de moins immédiatement. Défaut : 40.
    #[serde(default = "default_start_grace_max_wh")]
    pub start_grace_max_wh: f64,
    /// SOC minimal (%) pour tolérer la décharge de régulation batterie pleine (MPPT limités en
    /// tension) : la batterie peut ainsi céder au plus (100 − seuil) % avant que la décharge
    /// compte de nouveau. Défaut : 98.
    #[serde(default = "default_full_battery_soc_pct")]
    pub full_battery_soc_pct: f64,
    /// URL d'écriture des métriques chauffe-eau (daly-bms-server → redb,
    /// endpoint POST /api/v1/import/prometheus). Défaut : http://127.0.0.1:8080
    #[serde(default = "default_wh_vm_url")]
    pub vm_url: String,
    /// Pilote du chauffe-eau : `energy-manager` (ses règles, défaut) ou `automatismes` (applique
    /// la décision de home-rules lue sur `decision_topic` si elle vient d'un automatisme actif et
    /// a au plus `decision_max_age_secs`, sinon retour automatique à ses règles). Garde-fous
    /// gardés dans les deux cas. Rechargeable à chaud.
    #[serde(default)]
    pub pilote: crate::logic::water_heater::decision::Pilote,
    /// Sujet MQTT de la décision de home-rules (lu au démarrage : abonnement).
    #[serde(default = "default_wh_decision_topic")]
    pub decision_topic: String,
    /// Âge maximal de la décision de home-rules (s) ; au-delà, retour aux règles. Défaut : 180
    /// (trois périodes de publication de 60 s).
    #[serde(default = "default_wh_decision_max_age_secs")]
    pub decision_max_age_secs: u64,
    /// Seuils de la règle (`soc_min_pct`, `irradiance_min_wm2`, `temp_max_c`,
    /// `turbo_soc_enter_pct`, `turbo_soc_exit_pct`) : `energy-manager` (ceux de ce fichier,
    /// défaut) ou `automatismes` (ceux publiés par home-rules sur
    /// `santuario/em/water_heater/seuils`, retenus ; ceux du fichier tant qu'aucun n'est reçu).
    /// Rechargeable à chaud.
    #[serde(default)]
    pub seuils_pilote: crate::logic::water_heater::decision::Pilote,
    /// Chauffe garantie (`water_heater::garantie`) : une vraie chauffe au moins tous les N jours,
    /// avec l'aide de la batterie si le soleil n'a pas suffi ; 0 : désactivée. Défaut : 2.
    #[serde(default = "default_garantie_jours")]
    pub garantie_jours: f64,
    /// Consigne de la chauffe garantie (°C, 35 à 60 sur le LG). Défaut : 45.
    #[serde(default = "default_garantie_consigne_c")]
    pub garantie_consigne_c: f64,
    /// Température gagnée par la cuve pour un kWh pris par le LG (°C), pour l'estimer entre deux
    /// lectures. Mesuré le 2 janvier 2027 sur 270 L : 36 °C pour 5,0 kWh, 41 °C pour 5,84 kWh. Défaut : 7.
    #[serde(default = "default_garantie_degres_par_kwh")]
    pub garantie_degres_par_kwh: f64,
    /// Part de la batterie qu'une chauffe garantie peut prendre (% de sa capacité). Défaut : 5.
    #[serde(default = "default_garantie_batterie_pct")]
    pub garantie_batterie_pct: f64,
    /// SOC sous lequel une chauffe garantie s'arrête ; elle démarre au plus bas à ce seuil plus la
    /// part de batterie (%). Défaut : 50.
    #[serde(default = "default_garantie_soc_min_pct")]
    pub garantie_soc_min_pct: f64,
    /// Heures locales entre lesquelles une chauffe garantie peut démarrer. Défaut : 12 à 16.
    #[serde(default = "default_garantie_debut_h")]
    pub garantie_debut_h: u32,
    #[serde(default = "default_garantie_fin_h")]
    pub garantie_fin_h: u32,
    /// Capacité de la batterie (kWh), pour `garantie_batterie_pct`. Défaut : 66,56 (1300 Ah).
    #[serde(default = "default_batterie_capacite_kwh")]
    pub batterie_capacite_kwh: f64,
}

fn default_solar_min_w() -> f64 { 1000.0 }
fn default_debounce_secs() -> u64 { 300 }
fn default_mode_change_min_secs() -> u64 { 900 }
fn default_hp_target_c() -> f64 { 60.0 }
fn default_vacation_target_c() -> f64 { 45.0 }
fn default_temp_set_delay_secs() -> u64 { 15 }
fn default_keepalive_secs() -> u64 { 25 }
fn default_irradiance_min_wm2() -> f64 { 300.0 }
fn default_soc_min_pct() -> f64 { 90.0 }
fn default_temp_max_c() -> f64 { 60.0 }
fn default_temp_max_hold_secs() -> u64 { 600 }
fn default_turbo_soc_enter_pct() -> f64 { 98.0 }
fn default_turbo_soc_exit_pct() -> f64 { 95.0 }
fn default_turbo_target_c() -> f64 { 60.0 }
fn default_discharge_block_w() -> f64 { 50.0 }
fn default_discharge_lockout_secs() -> u64 { 1800 }
fn default_start_grace_secs() -> u64 { 300 }
fn default_start_grace_max_wh() -> f64 { 40.0 }
fn default_full_battery_soc_pct() -> f64 { 98.0 }
fn default_wh_vm_url() -> String { "http://127.0.0.1:8080".into() }
fn default_wh_decision_topic() -> String { "santuario/home-rules/decision/lg:chauffe-eau".into() }
fn default_wh_decision_max_age_secs() -> u64 { 180 }
fn default_garantie_jours() -> f64 { 2.0 }
fn default_garantie_consigne_c() -> f64 { 45.0 }
fn default_garantie_degres_par_kwh() -> f64 { 7.0 }
fn default_garantie_batterie_pct() -> f64 { 5.0 }
fn default_garantie_soc_min_pct() -> f64 { 50.0 }
fn default_garantie_debut_h() -> u32 { 12 }
fn default_garantie_fin_h() -> u32 { 16 }
fn default_batterie_capacite_kwh() -> f64 { 66.56 }

impl Default for WaterHeaterConfig {
    fn default() -> Self {
        Self {
            solar_min_w: default_solar_min_w(),
            debounce_secs: default_debounce_secs(),
            mode_change_min_secs: default_mode_change_min_secs(),
            heat_pump_target_c: default_hp_target_c(),
            vacation_target_c: default_vacation_target_c(),
            temp_set_delay_secs: default_temp_set_delay_secs(),
            keepalive_secs: default_keepalive_secs(),
            irradiance_min_wm2: default_irradiance_min_wm2(),
            soc_min_pct: default_soc_min_pct(),
            temp_max_c: default_temp_max_c(),
            temp_max_hold_secs: default_temp_max_hold_secs(),
            turbo_soc_enter_pct: default_turbo_soc_enter_pct(),
            turbo_soc_exit_pct: default_turbo_soc_exit_pct(),
            turbo_target_c: default_turbo_target_c(),
            discharge_block_w: default_discharge_block_w(),
            discharge_lockout_secs: default_discharge_lockout_secs(),
            start_grace_secs: default_start_grace_secs(),
            start_grace_max_wh: default_start_grace_max_wh(),
            full_battery_soc_pct: default_full_battery_soc_pct(),
            vm_url: default_wh_vm_url(),
            pilote: Default::default(),
            decision_topic: default_wh_decision_topic(),
            decision_max_age_secs: default_wh_decision_max_age_secs(),
            seuils_pilote: Default::default(),
            garantie_jours: default_garantie_jours(),
            garantie_consigne_c: default_garantie_consigne_c(),
            garantie_degres_par_kwh: default_garantie_degres_par_kwh(),
            garantie_batterie_pct: default_garantie_batterie_pct(),
            garantie_soc_min_pct: default_garantie_soc_min_pct(),
            garantie_debut_h: default_garantie_debut_h(),
            garantie_fin_h: default_garantie_fin_h(),
            batterie_capacite_kwh: default_batterie_capacite_kwh(),
        }
    }
}

// ---------------------------------------------------------------------------
// Solar production
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct SolarConfig {
    /// URL of daly-bms-server for solar data POST
    #[serde(default = "default_bms_server_url")]
    pub bms_server_url: String,
}

fn default_bms_server_url() -> String { "http://192.168.1.141:8080".into() }

impl Default for SolarConfig {
    fn default() -> Self {
        Self {
            bms_server_url: default_bms_server_url(),
        }
    }
}

// ---------------------------------------------------------------------------
// Platform status
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct PlatformConfig {
    #[serde(default = "default_platform_interval_secs")]
    pub publish_interval_secs: u64,
}

fn default_platform_interval_secs() -> u64 { 60 }

impl Default for PlatformConfig {
    fn default() -> Self {
        Self { publish_interval_secs: default_platform_interval_secs() }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn default_true() -> bool { true }

// ---------------------------------------------------------------------------
// Toshiba climatiseurs (télémétrie lecture seule ; contrôle opt-in futur)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ToshibaAcConfig {
    /// Active le module (souscription `santuario/toshiba/+/state`).
    #[serde(default)]
    pub enabled: bool,
    /// Zones attendues (informatif — la souscription utilise un wildcard).
    #[serde(default)]
    pub zones: Vec<String>,
    /// Âge (s) au-delà duquel une unité est considérée muette (liveness).
    #[serde(default = "default_toshiba_stale_secs")]
    pub stale_after_secs: u64,
    /// Pilotage des clim par l'EM (phase contrôle par présence Aqara FP2) — OFF par
    /// défaut. À activer une fois les FP2 posés et la source de présence câblée.
    #[serde(default)]
    pub control_enabled: bool,
    /// Contrôle présence : délai d'absence avant de passer en **ECO** (0 = dès l'absence).
    #[serde(default = "default_eco_after_secs")]
    pub eco_after_secs: u64,
    /// Contrôle présence : délai d'absence avant de passer en **OFF** (défaut 300 s = 5 min).
    #[serde(default = "default_off_after_secs")]
    pub off_after_secs: u64,
    /// Règles horaires + budget de puissance (logic/toshiba_ac/schedule.rs) — OFF par
    /// défaut. Leur configuration est retenue sur `santuario/toshiba_rules/config`
    /// (éditée depuis /dashboard/toshiba) ; mode observation par défaut.
    #[serde(default)]
    pub rules_enabled: bool,
    /// Tasmota mesurant l'unité extérieure (budget de puissance des règles).
    #[serde(default = "default_toshiba_tasmota_id")]
    pub tasmota_id: String,
    /// Pilote de chaque unité (phase 6 du socle) : absente = `energy-manager` (ses règles) ;
    /// `automatismes` = applique la décision de home-rules lue sur `decision_prefix` + unité
    /// si elle vient d'un automatisme actif et a au plus `decision_max_age_secs`, sinon retour
    /// automatique aux règles. Garde-fous gardés dans les deux cas. Rechargeable à chaud.
    #[serde(default)]
    pub pilotes: std::collections::BTreeMap<String, crate::logic::water_heater::decision::Pilote>,
    /// Pilote du budget (phase 9.2) : `energy-manager` (son choix de l'unité à délester et de
    /// l'unité à démarrer, défaut) ou `automatismes` (décision `toshiba:budget` de home-rules,
    /// lue sur `decision_prefix` + `budget`, mêmes règles de fraîcheur, sinon retour automatique ;
    /// garde-fous gardés). Rechargeable à chaud.
    #[serde(default)]
    pub budget_pilote: crate::logic::water_heater::decision::Pilote,
    /// Préfixe du sujet MQTT de la décision d'une unité (lu au démarrage : abonnement aux
    /// unités de `zones` et de `pilotes`).
    #[serde(default = "default_toshiba_decision_prefix")]
    pub decision_prefix: String,
    /// Âge maximal de la décision (s) ; au-delà, retour aux règles. Défaut : 180 (trois
    /// périodes de publication de 60 s). Rechargeable à chaud.
    #[serde(default = "default_toshiba_decision_max_age_secs")]
    pub decision_max_age_secs: u64,
}

impl ToshibaAcConfig {
    /// Interrupteur des unités (phase 6) : unités connues, sujet sans joker, âge ≥ 60 s.
    pub fn validate_pilotage(&self) -> Result<()> {
        anyhow::ensure!(
            self.decision_max_age_secs >= 60,
            "config invalide : `toshiba_ac.decision_max_age_secs` doit être ≥ 60 (une période de publication)"
        );
        anyhow::ensure!(
            !self.decision_prefix.is_empty() && !self.decision_prefix.contains(['+', '#']),
            "config invalide : `toshiba_ac.decision_prefix` doit être un préfixe de sujet sans joker"
        );
        for unite in self.pilotes.keys() {
            anyhow::ensure!(
                self.zones.contains(unite),
                "config invalide : `toshiba_ac.pilotes` : unité « {unite} » absente de `zones`"
            );
        }
        Ok(())
    }

    /// Sujet de la décision de budget de home-rules (`toshiba:budget`), lu dans tous les cas
    /// (l'interrupteur `budget_pilote` se recharge à chaud).
    pub fn budget_topic(&self) -> String {
        format!("{}budget", self.decision_prefix)
    }

    /// Sujets des décisions de home-rules : une par unité de `zones` et de `pilotes`.
    pub fn decision_topics(&self) -> Vec<String> {
        let mut unites: Vec<&String> = self.zones.iter().chain(self.pilotes.keys()).collect();
        unites.sort();
        unites.dedup();
        unites.into_iter().map(|u| format!("{}{u}", self.decision_prefix)).collect()
    }
}

fn default_toshiba_stale_secs() -> u64 { 300 }
fn default_eco_after_secs() -> u64 { 0 }
fn default_off_after_secs() -> u64 { 300 }
fn default_toshiba_tasmota_id() -> String { "tongou_3BC764".into() }
fn default_toshiba_decision_prefix() -> String { "santuario/home-rules/decision/toshiba:".into() }
fn default_toshiba_decision_max_age_secs() -> u64 { 180 }

impl Default for ToshibaAcConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            zones: Vec::new(),
            stale_after_secs: default_toshiba_stale_secs(),
            control_enabled: false,
            eco_after_secs: default_eco_after_secs(),
            off_after_secs: default_off_after_secs(),
            rules_enabled: false,
            tasmota_id: default_toshiba_tasmota_id(),
            pilotes: Default::default(),
            budget_pilote: Default::default(),
            decision_prefix: default_toshiba_decision_prefix(),
            decision_max_age_secs: default_toshiba_decision_max_age_secs(),
        }
    }
}

// ---------------------------------------------------------------------------
// Loader
// ---------------------------------------------------------------------------

pub fn load() -> Result<EnergyManagerConfig> {
    // Load .env first (secrets: LG tokens, etc.)
    dotenvy::dotenv().ok();

    let path = std::env::var("ENERGY_CONFIG")
        .unwrap_or_else(|_| find_config_path());

    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Cannot read config file: {path}"))?;

    // Détection des typos dans NOTRE section (audit 2026-06 §12) : une clé
    // inconnue sous [energy_manager.*] était silencieusement ignorée → la
    // valeur par défaut s'appliquait sans bruit. Le reste du fichier
    // (sections daly-bms-server) est légitimement inconnu ici — pas de
    // `deny_unknown_fields`, qui casserait le Config.toml partagé.
    let de = toml::Deserializer::new(&raw);
    let mut unknown: Vec<String> = Vec::new();
    let mut cfg: EnergyConfig = serde_ignored::deserialize(de, |p| unknown.push(p.to_string()))
        .with_context(|| format!("Invalid TOML in {path}"))?;
    for key in unknown.iter().filter(|p| p.starts_with("energy_manager")) {
        tracing::warn!(cle = %key, fichier = %path, "Config : clé inconnue ignorée (typo ?)");
    }

    // Override sensitive fields from environment
    if let Ok(v) = std::env::var("LG_DEVICE_ID") {
        cfg.energy_manager.lg_thinq.device_id = v;
    }
    if let Ok(v) = std::env::var("LG_BEARER_TOKEN") {
        cfg.energy_manager.lg_thinq.bearer_token = v;
    }
    if let Ok(v) = std::env::var("LG_API_KEY") {
        cfg.energy_manager.lg_thinq.api_key = v;
    }
    cfg.energy_manager.validate()?;
    Ok(cfg.energy_manager)
}

impl EnergyManagerConfig {
    /// Validation des bornes (audit 2026-06 §12) — volontairement minimale :
    /// uniquement les invariants dont la violation produit un comportement
    /// pathologique (boucle de polling chaude, service inopérant).
    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            !self.mqtt.host.trim().is_empty(),
            "config invalide : `energy_manager.mqtt.host` est vide"
        );
        anyhow::ensure!(
            self.mqtt.port > 0,
            "config invalide : `energy_manager.mqtt.port` doit être > 0"
        );
        anyhow::ensure!(
            !self.api.bind.trim().is_empty(),
            "config invalide : `energy_manager.api.bind` est vide"
        );
        if self.open_meteo.enabled {
            anyhow::ensure!(
                self.open_meteo.poll_interval_secs > 0,
                "config invalide : `energy_manager.open_meteo.poll_interval_secs` doit être > 0"
            );
        }
        if self.lg_thinq.enabled {
            anyhow::ensure!(
                self.lg_thinq.poll_interval_secs > 0,
                "config invalide : `energy_manager.lg_thinq.poll_interval_secs` doit être > 0"
            );
        }
        anyhow::ensure!(
            self.water_heater.turbo_soc_exit_pct <= self.water_heater.turbo_soc_enter_pct,
            "config invalide : `water_heater.turbo_soc_exit_pct` doit être ≤ `turbo_soc_enter_pct`"
        );
        anyhow::ensure!(
            self.water_heater.discharge_block_w >= 0.0,
            "config invalide : `water_heater.discharge_block_w` doit être ≥ 0 (tolérance en W)"
        );
        anyhow::ensure!(
            self.water_heater.start_grace_max_wh >= 0.0,
            "config invalide : `water_heater.start_grace_max_wh` doit être ≥ 0 (budget en Wh)"
        );
        anyhow::ensure!(
            (0.0..=100.0).contains(&self.water_heater.full_battery_soc_pct),
            "config invalide : `water_heater.full_battery_soc_pct` doit être entre 0 et 100 (%)"
        );
        anyhow::ensure!(
            self.water_heater.decision_max_age_secs >= 60,
            "config invalide : `water_heater.decision_max_age_secs` doit être ≥ 60 (une période de publication)"
        );
        let wh = &self.water_heater;
        anyhow::ensure!(
            wh.garantie_debut_h < wh.garantie_fin_h && wh.garantie_fin_h <= 24 && wh.batterie_capacite_kwh > 0.0,
            "config invalide : `water_heater.garantie_debut_h` < `garantie_fin_h` ≤ 24 et `batterie_capacite_kwh` > 0"
        );
        if let Err(e) = crate::logic::water_heater::seuils::Seuils::de(wh).verifier() {
            anyhow::bail!("config invalide : `water_heater` : {e}");
        }
        if self.toshiba_ac.enabled {
            anyhow::ensure!(
                self.toshiba_ac.stale_after_secs > 0,
                "config invalide : `energy_manager.toshiba_ac.stale_after_secs` doit être > 0"
            );
            if self.toshiba_ac.control_enabled {
                anyhow::ensure!(
                    self.toshiba_ac.off_after_secs >= self.toshiba_ac.eco_after_secs,
                    "config invalide : `toshiba_ac.off_after_secs` doit être ≥ `eco_after_secs`"
                );
            }
        }
        self.toshiba_ac.validate_pilotage()?;
        crate::logic::deye_command::reglages::verifier(&crate::logic::deye_command::reglages::Reglages::de(&self.deye))
            .map_err(|e| anyhow::anyhow!("config invalide : `deye` : {e}"))?;
        Ok(())
    }
}

fn find_config_path() -> String {
    let candidates = [
        "./Config.toml",
        "/etc/daly-bms/config.toml",
    ];
    for p in &candidates {
        if Path::new(p).exists() {
            return p.to_string();
        }
    }
    candidates[0].to_string()
}

#[cfg(test)]
mod mppt_list_tests {
    use super::VictronConfig;

    fn parse(extra: &str) -> VictronConfig {
        toml::from_str(&format!("portal_id = \"x\"\n{extra}")).unwrap()
    }

    #[test]
    fn falls_back_to_mppt1_mppt2() {
        assert_eq!(parse("").mppt_list(), vec![273, 289]);
    }

    #[test]
    fn uses_mppt_instances_deduplicated_in_order() {
        assert_eq!(parse("mppt_instances = [289, 273, 289, 290]").mppt_list(), vec![289, 273, 290]);
    }
}

#[cfg(test)]
mod toshiba_pilotage_tests {
    use super::ToshibaAcConfig;
    use crate::logic::water_heater::decision::Pilote;

    fn parse(extra: &str) -> ToshibaAcConfig {
        toml::from_str(&format!("enabled = true\nzones = [\"Shorai-31\", \"Shorai-32\"]\n{extra}")).unwrap()
    }

    #[test]
    fn pilotes_par_unite() {
        let c = parse("");
        assert!(c.pilotes.is_empty(), "défaut : règles d'energy-manager pour toutes les unités");
        assert_eq!(c.decision_max_age_secs, 180);
        assert_eq!(
            c.decision_topics(),
            vec![
                "santuario/home-rules/decision/toshiba:Shorai-31".to_string(),
                "santuario/home-rules/decision/toshiba:Shorai-32".to_string(),
            ]
        );
        c.validate_pilotage().unwrap();
        let c = parse("pilotes = { Shorai-32 = \"automatismes\" }");
        assert_eq!(c.pilotes.get("Shorai-32"), Some(&Pilote::Automatismes));
        c.validate_pilotage().unwrap();
        assert!(parse("pilotes = { Shorai-33 = \"automatismes\" }").validate_pilotage().is_err(), "unité hors zones");
        assert_eq!(c.budget_pilote, Pilote::EnergyManager, "budget : choix d'energy-manager par défaut");
        let b = parse("budget_pilote = \"automatismes\"");
        assert_eq!(b.budget_pilote, Pilote::Automatismes);
        assert_eq!(b.budget_topic(), "santuario/home-rules/decision/toshiba:budget");
        assert!(!b.decision_topics().contains(&b.budget_topic()), "le budget n'est pas une unité");
        assert!(parse("decision_max_age_secs = 30").validate_pilotage().is_err());
        assert!(parse("decision_prefix = \"santuario/+/toshiba:\"").validate_pilotage().is_err());
        assert!(toml::from_str::<ToshibaAcConfig>("pilotes = { Shorai-32 = \"auto\" }").is_err(), "valeur inconnue refusée");
    }

    #[test]
    fn seuils_du_chauffe_eau() {
        use super::WaterHeaterConfig;
        let c: WaterHeaterConfig = toml::from_str("").unwrap();
        assert_eq!(c.seuils_pilote, Pilote::EnergyManager, "défaut : seuils du fichier");
        assert_eq!(WaterHeaterConfig::default().seuils_pilote, Pilote::EnergyManager);
        let c: WaterHeaterConfig = toml::from_str("seuils_pilote = \"automatismes\"").unwrap();
        assert_eq!(c.seuils_pilote, Pilote::Automatismes);
        assert!(toml::from_str::<WaterHeaterConfig>("seuils_pilote = \"home-rules\"").is_err(), "valeur inconnue refusée");
    }

    #[test]
    fn reglages_de_la_coupure_deye() {
        use super::DeyeConfig;
        use crate::logic::deye_command::reglages::{verifier, Reglages};
        let c: DeyeConfig = toml::from_str("").unwrap();
        assert_eq!(c.reglages_pilote, Pilote::EnergyManager, "défaut : réglages du fichier");
        verifier(&Reglages::de(&c)).unwrap();
        let c: DeyeConfig = toml::from_str("reglages_pilote = \"automatismes\"\nfreq_high_hz = 51.4\nfreq_hard_hz = 51.45").unwrap();
        assert_eq!(c.reglages_pilote, Pilote::Automatismes);
        verifier(&Reglages::de(&c)).unwrap();
        let c: DeyeConfig = toml::from_str("freq_hard_hz = 50.8").unwrap();
        assert!(verifier(&Reglages::de(&c)).is_err(), "coupure immédiate sous la coupure");
    }
}
