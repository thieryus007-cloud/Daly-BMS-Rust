//! Dashboard web — serveur de pages HTML + assets.
//!
//! Stack : Axum (SSR) + Askama (templates compilés) + Apache ECharts (JS côté navigateur).
//! Aucune dépendance npm / React / Node.js — binaire unique auto-suffisant.
//!
//! Routes exposées :
//! - `GET /`                   → redirect vers /dashboard
//! - `GET /dashboard`          → vue d'ensemble de tous les BMS
//! - `GET /dashboard/bms/:id`  → détail complet d'un BMS

pub mod charts;
pub mod vendor;

use crate::state::AppState;
use askama::Template;
use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use daly_bms_core::types::BmsSnapshot;
use std::sync::atomic::Ordering;
use tracing::error;
use crate::tasmota::TasmotaSnapshot;
use crate::shelly::ShellyEmSnapshot;

// =============================================================================
// Filtres Askama pour le formatage des nombres
// =============================================================================

mod filters {
    /// Formate un f32 avec 1 décimale : 52.1
    pub fn f1(v: &f32) -> ::askama::Result<String> {
        Ok(format!("{:.1}", v))
    }
    /// Formate un f32 sans décimale : 1234
    pub fn f0(v: &f32) -> ::askama::Result<String> {
        Ok(format!("{:.0}", v))
    }
    /// Formate un f32 avec 2 décimales : 3.40
    pub fn f2(v: &f32) -> ::askama::Result<String> {
        Ok(format!("{:.2}", v))
    }
    /// Formate un f32 avec 3 décimales : 3.405
    pub fn f3(v: &f32) -> ::askama::Result<String> {
        Ok(format!("{:.3}", v))
    }
    /// Formate un courant avec signe : +12.3 ou -8.5
    pub fn sign(v: &f32) -> ::askama::Result<String> {
        if *v >= 0.0 {
            Ok(format!("+{:.1}", v))
        } else {
            Ok(format!("{:.1}", v))
        }
    }
    /// Formate un f32 en millivolts (×1000, 0 décimales) : "23 mV"
    pub fn mv(v: &f32) -> ::askama::Result<String> {
        Ok(format!("{:.0}", v))
    }
    /// "s" si n ≠ 1, "" sinon
    pub fn pluralize(v: &usize) -> ::askama::Result<String> {
        Ok(if *v == 1 { String::new() } else { "s".to_string() })
    }
}

// =============================================================================
// Helpers de rendu
// =============================================================================

/// Rend un template Askama en réponse HTTP, ou 500 en cas d'erreur.
fn render<T: Template>(t: T) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            error!("Template render error: {}", e);
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Parse une adresse BMS depuis un segment de chemin ("1", "0x01", "01").
fn parse_addr(s: &str) -> Option<u8> {
    let s = s.trim();
    if s.starts_with("0x") || s.starts_with("0X") {
        u8::from_str_radix(&s[2..], 16).ok()
    } else {
        s.parse::<u8>().ok()
    }
}

// =============================================================================
// Structures de données pour les templates
// =============================================================================

/// Résumé d'une cellule individuelle pour la page d'accueil.
#[derive(Debug, Clone)]
pub struct CellInfo {
    pub num:    u16,
    pub v:      f32,
    pub is_min: bool,
    pub is_max: bool,
    pub is_bal: bool,
}

/// Résumé d'un BMS pour la carte de la page d'accueil.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct BmsSummary {
    pub address:               u8,
    pub address_hex:           String,   // "0x01"
    pub soc:                   f32,
    pub voltage:               f32,
    pub current:               f32,
    pub power:                 f32,
    pub temp_max:              f32,
    pub temp_min:              f32,
    pub cell_delta_mv:         f32,
    pub capacity_ah:           f32,
    pub bms_capacity_ah:       f32,
    pub any_alarm:             bool,
    pub charge_ok:             bool,
    pub discharge_ok:          bool,
    pub last_update:           String,   // "HH:MM:SS"
    // Carte enrichie Node-RED style
    pub name:                  String,   // "BMS 320Ah"
    pub can_id:                String,   // "CAN02"
    pub cell_count:            u8,
    pub cells:                 Vec<CellInfo>,
    pub min_cell_id:           String,   // "C3"
    pub max_cell_id:           String,   // "C12"
    pub min_cell_v:            f32,
    pub max_cell_v:            f32,
    pub cycles:                u32,
    pub max_charge_current:    f32,
    pub max_discharge_current: f32,
    /// Version firmware (ex: "20210222-1.01T")
    pub firmware_sw:           String,
    // Alarmes individuelles
    pub alarm_high_voltage:    bool,
    pub alarm_low_voltage:     bool,
    pub alarm_high_temp:       bool,
    pub alarm_imbalance:       bool,
    pub alarm_low_soc:         bool,
}

impl BmsSummary {
    fn from_snapshot(snap: &BmsSnapshot) -> Self {
        let delta = (snap.system.max_cell_voltage - snap.system.min_cell_voltage) * 1000.0;

        // Nom de la carte : depuis BmsConfig (via snap.name), sinon fallback capacité
        let name = if !snap.name.is_empty() {
            snap.name.clone()
        } else if snap.installed_capacity > 0.1 {
            format!("BMS-{:.0}Ah", snap.installed_capacity)
        } else {
            format!("BMS-{:#04x}", snap.address)
        };

        // Cellules triées numériquement avec flags MIN/MAX/balance
        let mut sorted: Vec<(&String, &f32)> = snap.voltages.iter().collect();
        sorted.sort_by_key(|(k, _)| k.trim_start_matches("Cell").parse::<u16>().unwrap_or(0));
        let cells: Vec<CellInfo> = sorted.iter().map(|&(k, &v)| {
            let num   = k.trim_start_matches("Cell").parse::<u16>().unwrap_or(0);
            let short = format!("C{}", num);
            CellInfo {
                num,
                v,
                is_min: short == snap.system.min_voltage_cell_id,
                is_max: short == snap.system.max_voltage_cell_id,
                is_bal: snap.balances.get(k).copied().unwrap_or(0) != 0,
            }
        }).collect();

        Self {
            address:               snap.address,
            address_hex:           format!("{:#04x}", snap.address),
            soc:                   snap.soc,
            voltage:               snap.dc.voltage,
            current:               snap.dc.current,
            power:                 snap.dc.power,
            temp_max:              snap.system.max_cell_temperature,
            temp_min:              snap.system.min_cell_temperature,
            cell_delta_mv:         delta,
            capacity_ah:           snap.capacity,
            bms_capacity_ah:       snap.bms_reported_capacity_ah,
            any_alarm:             snap.alarms.any_active(),
            charge_ok:             snap.io.allow_to_charge     != 0,
            discharge_ok:          snap.io.allow_to_discharge  != 0,
            last_update:           snap.timestamp.format("%H:%M:%S").to_string(),
            name,
            can_id:                format!("RS485-{}", snap.address),
            cell_count:            snap.system.nr_of_cells_per_battery,
            cells,
            min_cell_id:           snap.system.min_voltage_cell_id.clone(),
            max_cell_id:           snap.system.max_voltage_cell_id.clone(),
            min_cell_v:            snap.system.min_cell_voltage,
            max_cell_v:            snap.system.max_cell_voltage,
            cycles:                snap.history.charge_cycles,
            max_charge_current:    snap.info.max_charge_current,
            max_discharge_current: snap.info.max_discharge_current,
            firmware_sw:           snap.firmware_sw.clone(),
            alarm_high_voltage:    snap.alarms.high_voltage    != 0,
            alarm_low_voltage:     snap.alarms.low_voltage     != 0,
            alarm_high_temp:       snap.alarms.high_temperature != 0,
            alarm_imbalance:       snap.alarms.cell_imbalance  != 0,
            alarm_low_soc:         snap.alarms.low_soc         != 0,
        }
    }
}

/// Détails complets pour la page d'un BMS.
pub struct BmsDetail {
    pub summary:            BmsSummary,
    // Infos cellules
    pub cell_count:         u8,
    pub min_cell_v:         f32,
    pub max_cell_v:         f32,
    pub min_cell_id:        String,
    pub max_cell_id:        String,
    // Infos état batterie
    pub soh:                f32,
    pub cycles:             u32,
    pub time_to_go_h:       f32,
    // Options ECharts (JSON brut, injectés dans <script>)
    pub cells_bar_json:     String,
    pub cells_boxplot_json: String,
}

// =============================================================================
// Templates Askama
// =============================================================================

#[derive(Template)]
#[template(path = "index.html")]
struct IndexTemplate {
    polling:   bool,
    bms_count: usize,
    bms_list:  Vec<BmsSummary>,
}

#[derive(Template)]
#[template(path = "bms_detail.html")]
struct DetailTemplate {
    detail: BmsDetail,
}

#[derive(Template)]
#[template(path = "logs.html")]
struct LogsTemplate {}

#[derive(Template)]
#[template(path = "visualization.html")]
struct VisualizationTemplate {}

/// Entrée BMS (un onglet) de la page « Paramétrages BMS ».
#[derive(Debug, Clone)]
pub struct SettingsBmsEntry {
    pub address: u8,
    pub name:    String,
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsTemplate {
    bms_list: Vec<SettingsBmsEntry>,
}

// =============================================================================
// Handlers Axum
// =============================================================================

/// Redirige `/` → `/dashboard`.
pub async fn redirect_root() -> Redirect {
    Redirect::temporary("/dashboard")
}

/// Page d'accueil — vue d'ensemble de tous les BMS.
pub async fn dashboard_index(State(state): State<AppState>) -> Response {
    let polling  = state.polling_active.load(Ordering::Relaxed);
    let snaps    = state.latest_snapshots().await;
    let bms_list = snaps.iter().map(BmsSummary::from_snapshot).collect();

    render(IndexTemplate { polling, bms_count: snaps.len(), bms_list })
}

/// Page de détail d'un BMS.
pub async fn dashboard_bms(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let addr = match parse_addr(&id) {
        Some(a) => a,
        None    => return StatusCode::BAD_REQUEST.into_response(),
    };
    let snap = match state.latest_for(addr).await {
        Some(s) => s,
        None    => return (StatusCode::NOT_FOUND, "BMS non trouvé").into_response(),
    };

    // Historique : 300 derniers snapshots (≈ 5 min à 1 Hz), remis en ordre chronologique
    let mut history = state.history_for(addr, 300).await;
    history.reverse();

    let time_to_go_h = if snap.dc.current < -0.5 {
        snap.time_to_go as f32 / 3600.0
    } else { 0.0 };

    let detail = BmsDetail {
        summary:            BmsSummary::from_snapshot(&snap),
        cell_count:         snap.system.nr_of_cells_per_battery,
        min_cell_v:         snap.system.min_cell_voltage,
        max_cell_v:         snap.system.max_cell_voltage,
        min_cell_id:        snap.system.min_voltage_cell_id.clone(),
        max_cell_id:        snap.system.max_voltage_cell_id.clone(),
        soh:                snap.soh,
        cycles:             snap.history.charge_cycles,
        time_to_go_h,
        cells_bar_json:     charts::cell_voltages_bar(
                                &snap.voltages,
                                &snap.system.min_voltage_cell_id,
                                &snap.system.max_voltage_cell_id,
                            ),
        cells_boxplot_json: charts::cell_boxplot(
                                &history,
                                &snap.system.min_voltage_cell_id,
                                &snap.system.max_voltage_cell_id,
                                &snap.balances,
                            ),
    };

    render(DetailTemplate { detail })
}

// =============================================================================
// Routeur du dashboard
// =============================================================================

/// Page des logs serveur.
pub async fn dashboard_logs() -> Response {
    render(LogsTemplate {})
}

/// Page de visualisation ReactFlow.
pub async fn dashboard_visualization() -> Response {
    render(VisualizationTemplate {})
}

/// Page « Paramétrages BMS » : un onglet par BMS (reproduction des écrans de BMSTool).
pub async fn dashboard_settings(State(state): State<AppState>) -> Response {
    let snaps = state.latest_snapshots().await;
    let mut bms_list: Vec<SettingsBmsEntry> = snaps
        .iter()
        .map(|s| SettingsBmsEntry { address: s.address, name: s.name.clone() })
        .collect();
    bms_list.sort_by_key(|b| b.address);
    render(SettingsTemplate { bms_list })
}

// =============================================================================
// Dashboard ET112
// =============================================================================

/// Résumé d'un ET112 pour la page d'ensemble.
#[derive(Debug, Clone)]
pub struct Et112DeviceSummary {
    pub name:              String,
    pub address:           u8,
    pub addr_hex:          String,
    pub connected:         bool,
    pub power_w:           f32,
    pub voltage_v:         f32,
    pub current_a:         f32,
    pub energy_import_kwh: f32,
    pub energy_export_kwh: f32,
    pub last_ts:           String,
    pub service_type:      String,
}

#[derive(Template)]
#[template(path = "et112_all.html")]
struct Et112AllTemplate {
    devices:      Vec<Et112DeviceSummary>,
    device_count: usize,
}

#[derive(Template)]
#[template(path = "et112.html")]
struct Et112Template {
    name:                String,
    address:             u8,
    addr_hex:            String,
    connected:           bool,
    last_ts:             String,
    // Valeurs instantanées
    power_w:             f32,
    voltage_v:           f32,
    current_a:           f32,
    apparent_power_va:   f32,
    power_factor:        f32,
    frequency_hz:        f32,
    // Énergie
    energy_import_wh:    f32,
    energy_export_wh:    f32,
    energy_import_kwh:   f32,
    energy_export_kwh:   f32,
}

/// Page de monitoring ET112.
pub async fn dashboard_et112(
    State(state): State<AppState>,
    Path(addr_str): Path<String>,
) -> Response {
    let addr = match parse_addr(&addr_str) {
        Some(a) => a,
        None    => return StatusCode::BAD_REQUEST.into_response(),
    };

    // Trouver le nom depuis la config
    let name = state.config.et112.devices
        .iter()
        .find(|d| d.parsed_address() == addr)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| format!("ET112 {:#04x}", addr));

    let snap_opt = state.et112_latest_for(addr).await;
    let connected = snap_opt.is_some();

    let (last_ts, power_w, voltage_v, current_a, apparent_power_va,
         power_factor, frequency_hz, energy_import_wh, energy_export_wh) =
        if let Some(ref s) = snap_opt {
            (
                s.timestamp.format("%H:%M:%S").to_string(),
                s.power_w, s.voltage_v, s.current_a, s.apparent_power_va,
                s.power_factor, s.frequency_hz, s.energy_import_wh, s.energy_export_wh,
            )
        } else {
            ("—".to_string(), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        };

    render(Et112Template {
        name,
        address: addr,
        addr_hex: format!("{:#04x}", addr),
        connected,
        last_ts,
        power_w,
        voltage_v,
        current_a,
        apparent_power_va,
        power_factor,
        frequency_hz,
        energy_import_wh,
        energy_export_wh,
        energy_import_kwh: energy_import_wh / 1000.0,
        energy_export_kwh: energy_export_wh / 1000.0,
    })
}

/// Page d'ensemble — tous les ET112 configurés.
pub async fn dashboard_et112_list(State(state): State<AppState>) -> Response {
    let configs = &state.config.et112.devices;
    if configs.is_empty() {
        return (StatusCode::NOT_FOUND, "Aucun ET112 configuré").into_response();
    }

    let mut devices: Vec<Et112DeviceSummary> = Vec::new();
    for cfg in configs {
        let addr = cfg.parsed_address();
        let snap_opt = state.et112_latest_for(addr).await;
        let connected = snap_opt.is_some();
        let (power_w, voltage_v, current_a, energy_import_kwh, energy_export_kwh, last_ts) =
            if let Some(ref s) = snap_opt {
                (
                    s.power_w,
                    s.voltage_v,
                    s.current_a,
                    s.energy_import_kwh(),
                    s.energy_export_kwh(),
                    s.timestamp.format("%H:%M:%S").to_string(),
                )
            } else {
                (0.0, 0.0, 0.0, 0.0, 0.0, "—".to_string())
            };
        devices.push(Et112DeviceSummary {
            name:              cfg.name.clone(),
            address:           addr,
            addr_hex:          format!("{:#04x}", addr),
            connected,
            power_w,
            voltage_v,
            current_a,
            energy_import_kwh,
            energy_export_kwh,
            last_ts,
            service_type:      cfg.service_type.clone(),
        });
    }

    let device_count = devices.len();
    render(Et112AllTemplate { devices, device_count })
}

// =============================================================================
// Dashboard Tasmota
// =============================================================================

/// Résumé d'une prise Tasmota pour la page d'ensemble.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct TasmotaDeviceSummary {
    pub id:                   u8,
    pub name:                 String,
    pub tasmota_id:           String,
    pub connected:            bool,
    pub power_on:             bool,
    pub power_w:              f32,
    pub voltage_v:            f32,
    pub current_a:            f32,
    pub power_factor:         f32,
    pub energy_today_kwh:     f32,
    pub energy_yesterday_kwh: f32,
    pub energy_total_kwh:     f32,
    pub rssi:                 Option<i32>,
    pub last_ts:              String,
    pub service_type:         String,
}

/// Résumé d'un compteur Shelly Pro 2PM pour la page Tasmota.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ShellyDeviceSummary {
    pub id:            u8,
    pub name:          String,
    pub shelly_id:     String,
    pub connected:     bool,
    pub total_power_w: f32,
    pub ch0_output:    bool,
    pub ch0_power_w:   f32,
    pub ch0_voltage_v: f32,
    pub ch0_current_a: f32,
    pub ch0_energy_kwh: f32,
    pub ch1_output:    bool,
    pub ch1_power_w:   f32,
    pub ch1_voltage_v: f32,
    pub ch1_current_a: f32,
    pub ch1_energy_kwh: f32,
    pub rssi:          Option<i32>,
    pub last_ts:       String,
}

fn summary_from_shelly(id: u8, name: &str, shelly_id: &str, snap_opt: Option<ShellyEmSnapshot>) -> ShellyDeviceSummary {
    if let Some(s) = snap_opt {
        ShellyDeviceSummary {
            id,
            name:          s.name.clone(),
            shelly_id:     s.shelly_id.clone(),
            connected:     true,
            total_power_w: s.total_power_w,
            ch0_output:    s.channel_0.output,
            ch0_power_w:   s.channel_0.power_w,
            ch0_voltage_v: s.channel_0.voltage_v,
            ch0_current_a: s.channel_0.current_a,
            ch0_energy_kwh: (s.channel_0.energy_wh / 1000.0) as f32,
            ch1_output:    s.channel_1.output,
            ch1_power_w:   s.channel_1.power_w,
            ch1_voltage_v: s.channel_1.voltage_v,
            ch1_current_a: s.channel_1.current_a,
            ch1_energy_kwh: (s.channel_1.energy_wh / 1000.0) as f32,
            rssi:          s.rssi,
            last_ts:       s.timestamp.format("%H:%M:%S").to_string(),
        }
    } else {
        ShellyDeviceSummary {
            id, name: name.to_string(), shelly_id: shelly_id.to_string(),
            connected: false, total_power_w: 0.0,
            ch0_output: false, ch0_power_w: 0.0, ch0_voltage_v: 0.0, ch0_current_a: 0.0, ch0_energy_kwh: 0.0,
            ch1_output: false, ch1_power_w: 0.0, ch1_voltage_v: 0.0, ch1_current_a: 0.0, ch1_energy_kwh: 0.0,
            rssi: None, last_ts: "—".to_string(),
        }
    }
}

#[derive(Template)]
#[template(path = "tasmota_all.html")]
struct TasmotaAllTemplate {
    devices:        Vec<TasmotaDeviceSummary>,
    device_count:   usize,
    shelly_devices: Vec<ShellyDeviceSummary>,
    shelly_count:   usize,
}

#[derive(Template)]
#[template(path = "tasmota.html")]
struct TasmotaTemplate {
    id:                   u8,
    name:                 String,
    tasmota_id:           String,
    connected:            bool,
    last_ts:              String,
    power_on:             bool,
    power_w:              f32,
    voltage_v:            f32,
    current_a:            f32,
    apparent_power_va:    f32,
    power_factor:         f32,
    energy_today_kwh:     f32,
    energy_yesterday_kwh: f32,
    energy_total_kwh:     f32,
    rssi:                 String,
    service_type:         String,
}

fn summary_from_tasmota(cfg: &crate::config::TasmotaDeviceConfig, snap_opt: Option<TasmotaSnapshot>) -> TasmotaDeviceSummary {
    let connected = snap_opt.is_some();
    if let Some(s) = snap_opt {
        TasmotaDeviceSummary {
            id:                   s.id,
            name:                 s.name.clone(),
            tasmota_id:           s.tasmota_id.clone(),
            connected,
            power_on:             s.power_on,
            power_w:              s.power_w,
            voltage_v:            s.voltage_v,
            current_a:            s.current_a,
            power_factor:         s.power_factor,
            energy_today_kwh:     s.energy_today_kwh,
            energy_yesterday_kwh: s.energy_yesterday_kwh,
            energy_total_kwh:     s.energy_total_kwh,
            rssi:                 s.rssi,
            last_ts:              s.timestamp.format("%H:%M:%S").to_string(),
            service_type:         cfg.service_type.clone(),
        }
    } else {
        TasmotaDeviceSummary {
            id:                   cfg.id,
            name:                 cfg.name.clone(),
            tasmota_id:           cfg.tasmota_id.clone(),
            connected:            false,
            power_on:             false,
            power_w:              0.0,
            voltage_v:            0.0,
            current_a:            0.0,
            power_factor:         0.0,
            energy_today_kwh:     0.0,
            energy_yesterday_kwh: 0.0,
            energy_total_kwh:     0.0,
            rssi:                 None,
            last_ts:              "—".to_string(),
            service_type:         cfg.service_type.clone(),
        }
    }
}

/// Page d'ensemble — toutes les prises Tasmota configurées.
pub async fn dashboard_tasmota_list(State(state): State<AppState>) -> Response {
    let configs = &state.config.tasmota.devices;
    if configs.is_empty() {
        return (StatusCode::NOT_FOUND, "Aucune prise Tasmota configurée").into_response();
    }

    let mut devices: Vec<TasmotaDeviceSummary> = Vec::new();
    for cfg in configs {
        let snap_opt = state.tasmota_latest_for(cfg.id).await;
        devices.push(summary_from_tasmota(cfg, snap_opt));
    }

    let mut shelly_devices: Vec<ShellyDeviceSummary> = Vec::new();
    for dev in &state.config.shelly.devices {
        let snap = state.shelly_latest_for(dev.id).await;
        shelly_devices.push(summary_from_shelly(dev.id, &dev.name, &dev.shelly_id, snap));
    }

    let device_count = devices.len();
    let shelly_count = shelly_devices.len();
    render(TasmotaAllTemplate { devices, device_count, shelly_devices, shelly_count })
}

/// Page de détail d'une prise Tasmota.
pub async fn dashboard_tasmota(
    State(state): State<AppState>,
    Path(id_str): Path<String>,
) -> Response {
    let id = match id_str.trim().parse::<u8>() {
        Ok(v)  => v,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };

    let cfg_opt = state.config.tasmota.devices.iter().find(|d| d.id == id);
    let name = cfg_opt.map(|d| d.name.clone()).unwrap_or_else(|| format!("Tasmota {}", id));
    let tasmota_id = cfg_opt.map(|d| d.tasmota_id.clone()).unwrap_or_default();
    let service_type = cfg_opt.map(|d| d.service_type.clone()).unwrap_or_else(|| "switch".to_string());

    let snap_opt  = state.tasmota_latest_for(id).await;
    let connected = snap_opt.is_some();

    let (last_ts, power_on, power_w, voltage_v, current_a, apparent_power_va,
         power_factor, energy_today_kwh, energy_yesterday_kwh, energy_total_kwh, rssi_str) =
        if let Some(ref s) = snap_opt {
            (
                s.timestamp.format("%H:%M:%S").to_string(),
                s.power_on,
                s.power_w,
                s.voltage_v,
                s.current_a,
                s.apparent_power_va,
                s.power_factor,
                s.energy_today_kwh,
                s.energy_yesterday_kwh,
                s.energy_total_kwh,
                s.rssi.map(|v| format!("{} dBm", v)).unwrap_or_else(|| "—".to_string()),
            )
        } else {
            ("—".to_string(), false, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, "—".to_string())
        };

    render(TasmotaTemplate {
        id,
        name,
        tasmota_id,
        connected,
        last_ts,
        power_on,
        power_w,
        voltage_v,
        current_a,
        apparent_power_va,
        power_factor,
        energy_today_kwh,
        energy_yesterday_kwh,
        energy_total_kwh,
        rssi: rssi_str,
        service_type,
    })
}

// =============================================================================
// Dashboard ATS CHINT — Standalone (no Askama variables)
// =============================================================================

#[derive(Template)]
#[template(path = "ats.html")]
struct AtsTemplate {}

/// Page de monitoring ATS CHINT (standalone, données via API JS).
pub async fn dashboard_ats(State(_state): State<AppState>) -> Response {
    render(AtsTemplate {})
}

// =============================================================================
// Dashboard Monitoring système Pi5
// =============================================================================

#[derive(Template)]
#[template(path = "monitor.html")]
struct MonitorTemplate {}

/// Page de monitoring système Pi5 (standalone, données via API JS).
pub async fn dashboard_monitor() -> Response {
    render(MonitorTemplate {})
}

#[derive(Template)]
#[template(path = "console.html")]
struct ConsoleTemplate {}

/// Console de diagnostic — streaming WebSocket temps réel.
pub async fn dashboard_console() -> Response {
    render(ConsoleTemplate {})
}

// =============================================================================
// Dashboard Alertes
// =============================================================================

#[derive(Template)]
#[template(path = "alerts.html")]
struct AlertsTemplate {
    alerts_enabled: bool,
}

/// Page Alertes : onglet « Graphe » (règles en nœuds, lecture et édition,
/// templates/alerts_editor.js) et onglet « Journal » (#journal).
pub async fn dashboard_alerts(State(state): State<AppState>) -> Response {
    let alerts_enabled = state.alert_engine.is_some();
    render(AlertsTemplate { alerts_enabled })
}

/// Ancienne adresse de la page « Règles en graphe », devenue l'onglet principal de
/// la page Alertes.
pub async fn redirect_alerts_graph() -> Redirect {
    Redirect::permanent("/dashboard/alerts")
}

#[derive(Template)]
#[template(path = "toshiba.html")]
struct ToshibaTemplate;

/// Page climatiseurs Toshiba (données chargées en JS via /api/v1/toshiba).
pub async fn dashboard_toshiba() -> Response {
    render(ToshibaTemplate)
}

#[derive(Template)]
#[template(path = "ble.html")]
struct BleTemplate;

/// Page relais BLE + appareils BTHome (données chargées en JS via /api/v1/ble).
pub async fn dashboard_ble() -> Response {
    render(BleTemplate)
}

#[derive(Template)]
#[template(path = "matter.html")]
struct MatterTemplate;

/// Page appareils Matter + réseau Thread + OTBR (données chargées en JS via /api/v1/matter).
pub async fn dashboard_matter() -> Response {
    render(MatterTemplate)
}

/// Construit le routeur du dashboard (à fusionner dans le routeur principal).
pub fn build_dashboard_router() -> Router<AppState> {
    Router::new()
        .route("/",                            get(redirect_root))
        .route("/dashboard",                   get(dashboard_index))
        .route("/dashboard/bms/{id}",           get(dashboard_bms))
        .route("/dashboard/logs",              get(dashboard_logs))
        .route("/dashboard/settings",          get(dashboard_settings))
        .route("/dashboard/et112",             get(dashboard_et112_list))
        .route("/dashboard/et112/{addr}",       get(dashboard_et112))
        .route("/dashboard/tasmota",           get(dashboard_tasmota_list))
        .route("/dashboard/tasmota/{id}",       get(dashboard_tasmota))
        .route("/dashboard/ats",               get(dashboard_ats))
        .route("/dashboard/toshiba",           get(dashboard_toshiba))
        .route("/dashboard/ble",               get(dashboard_ble))
        .route("/dashboard/matter",            get(dashboard_matter))
        .route("/dashboard/monitor",           get(dashboard_monitor))
        .route("/dashboard/console",           get(dashboard_console))
        .route("/dashboard/visualization",     get(dashboard_visualization))
        .route("/visualization",               get(dashboard_visualization))
        .route("/dashboard/alerts",            get(dashboard_alerts))
        .route("/dashboard/alerts/graph",      get(redirect_alerts_graph))
        .route("/static/vendor/{file}",        get(vendor::vendor_asset))
        // Barre de navigation et jetons de conception communs avec home-rules (socle, phase 7).
        .route(socle::interface::CHEMIN_BARRE,  get(socle_barre))
        .route(socle::interface::CHEMIN_JETONS, get(socle_jetons))
        .route(socle::interface::CHEMIN_POLICE, get(socle_police))
}

/// `/socle/barre.js` : barre de navigation commune (rechargée à chaque version).
async fn socle_barre() -> Response {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")],
        socle::interface::BARRE_JS,
    )
        .into_response()
}

/// `/socle/inter.woff2` : police de la barre (Inter, OFL), sans accès à Internet.
async fn socle_police() -> Response {
    (
        [(header::CONTENT_TYPE, "font/woff2"), (header::CACHE_CONTROL, "public, max-age=86400")],
        socle::interface::POLICE_WOFF2,
    )
        .into_response()
}

/// `/socle/design-tokens.css` : jetons de conception communs.
async fn socle_jetons() -> Response {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")],
        socle::interface::JETONS_CSS,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La page Alertes ne charge que des bibliothèques embarquées dans le binaire,
    /// et contient ses deux onglets et l'éditeur.
    #[test]
    fn alerts_page_uses_embedded_assets_only() {
        let html = AlertsTemplate { alerts_enabled: true }.render().expect("rendu");
        let mut refs = 0;
        for part in html.split("/static/vendor/").skip(1) {
            let name: String = part.chars().take_while(|c| !matches!(c, '"' | '\'' | ' ' | '>')).collect();
            assert!(vendor::find(&name).is_some(), "/static/vendor/{name} absent du binaire");
            refs += 1;
        }
        assert_eq!(refs, 4, "React, ReactDOM, ReactFlow et sa feuille de style");
        for needle in ["id=\"tab-graphe\"", "id=\"tab-journal\"", "id=\"al-editor\"", "ReactDOM.createRoot"] {
            assert!(html.contains(needle), "{needle} manquant");
        }
        let off = AlertsTemplate { alerts_enabled: false }.render().expect("rendu");
        assert!(off.contains("AlertEngine désactivé"));
        assert!(!off.contains("id=\"tab-graphe\""));
    }
}
