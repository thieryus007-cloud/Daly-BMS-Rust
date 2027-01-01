//! Dashboard web — serveur de pages HTML + assets.
//!
//! Stack : Axum (SSR) + Askama (templates compilés) + Apache ECharts (JS côté navigateur).
//! Aucune dépendance npm / React / Node.js — binaire unique auto-suffisant.
//!
//! Routes exposées :
//! - `GET /dashboard/bms/:id`  → détail complet d'un BMS
//! - les autres pages : synoptique, ATS, climatiseurs, relais BLE, Matter, alertes, diagnostic
//!
//! Batteries, départs du tableau, compteurs et alarmes en cours sont des écrans de l'application de
//! la maison (:8100) : leurs anciennes adresses y mènent (`ecran`).

pub mod charts;
pub mod vendor;

use crate::state::AppState;
use askama::Template;
use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use daly_bms_core::types::BmsSnapshot;
use tracing::error;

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

/// Résumé d'un BMS : en-tête et chiffres de sa fiche.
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
    pub name:                  String,   // "BMS 320Ah"
    pub can_id:                String,   // "CAN02"
    pub cell_count:            u8,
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

/// Port de l'application de la maison (santuario-maison).
const PORT_APPLICATION: u16 = 8100;

/// Écran de l'application, sur l'hôte par lequel cette page a été demandée.
fn ecran(entetes: &HeaderMap, chemin: &str) -> Redirect {
    let hote = entetes.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("localhost");
    // « [::1] » garde ses crochets ; sinon le port suit le dernier « : ».
    let nom = match hote.rfind(':') {
        Some(i) if !hote.ends_with(']') => &hote[..i],
        _ => hote,
    };
    Redirect::temporary(&format!("http://{nom}:{PORT_APPLICATION}{chemin}"))
}

/// `/` et `/dashboard` : les batteries.
pub async fn vers_batteries(entetes: HeaderMap) -> Redirect {
    ecran(&entetes, "/energie/batteries")
}

/// Listes des prises Tasmota et des compteurs ET112 : départs et compteurs, dans Usages.
pub async fn vers_usages(entetes: HeaderMap) -> Redirect {
    ecran(&entetes, "/energie/usages")
}

/// Fiche d'une prise Tasmota.
pub async fn vers_depart(entetes: HeaderMap, Path(id): Path<String>) -> Redirect {
    match id.trim().parse::<u8>() {
        Ok(n) => ecran(&entetes, &format!("/energie/usages?appareil=tasmota:{n}")),
        Err(_) => ecran(&entetes, "/energie/usages"),
    }
}

/// Fiche d'un ET112 : l'application le connaît par son index MQTT, pas par son adresse Modbus.
pub async fn vers_compteur(State(state): State<AppState>, entetes: HeaderMap, Path(adresse): Path<String>) -> Redirect {
    let index = parse_addr(&adresse)
        .and_then(|a| state.config.et112.devices.iter().find(|d| d.parsed_address() == a))
        .and_then(|d| d.mqtt_index);
    match index {
        Some(n) => ecran(&entetes, &format!("/energie/usages?appareil=et112:{n}")),
        None => ecran(&entetes, "/energie/usages"),
    }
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

    // Historique : 300 derniers snapshots (≈ 10 min, un toutes les 2 s), remis en ordre chronologique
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

/// Page Alertes : règles en nœuds, lecture et édition (templates/alerts_editor.js), indicateurs
/// (#indicateurs) et journal (#journal) ; le menu commun passe de l'une à l'autre. Les alarmes en
/// cours sont un écran de l'application (#encours y mène).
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
        .route("/",                            get(vers_batteries))
        .route("/dashboard",                   get(vers_batteries))
        .route("/dashboard/bms/{id}",           get(dashboard_bms))
        .route("/dashboard/logs",              get(dashboard_logs))
        .route("/dashboard/settings",          get(dashboard_settings))
        .route("/dashboard/et112",             get(vers_usages))
        .route("/dashboard/et112/{addr}",       get(vers_compteur))
        .route("/dashboard/tasmota",           get(vers_usages))
        .route("/dashboard/tasmota/{id}",       get(vers_depart))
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
        .merge(socle_interface())
}

/// `/socle/…` : thème, menu, icônes et police communs aux pages de la maison (socle, phase 7).
fn socle_interface() -> Router<AppState> {
    socle::interface::RESSOURCES.iter().fold(Router::new(), |r, f| {
        r.route(
            f.chemin,
            get(move || async move { ([(header::CONTENT_TYPE, f.genre), (header::CACHE_CONTROL, f.cache)], f.corps) }),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La page Alertes ne charge que des bibliothèques embarquées dans le binaire,
    /// et contient ses trois vues et l'éditeur.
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
        for needle in ["id=\"panel-graphe\"", "id=\"panel-indicateurs\"", "id=\"panel-journal\"", "id=\"al-editor\"", "ReactDOM.createRoot"] {
            assert!(html.contains(needle), "{needle} manquant");
        }
        let off = AlertsTemplate { alerts_enabled: false }.render().expect("rendu");
        assert!(off.contains("AlertEngine désactivé"));
        assert!(!off.contains("id=\"panel-graphe\""));
    }

    /// `ico()` est défini avant tout script qui s'en sert : sinon une page dont les données
    /// arrivent avant la fin de son chargement reste vide (« ico is not defined »).
    #[test]
    fn ico_defini_avant_le_contenu() {
        let bms_list = vec![SettingsBmsEntry { address: 1, name: "BMS-1".into() }];
        for (page, html) in [
            ("settings", SettingsTemplate { bms_list }.render()),
            ("ble", BleTemplate.render()),
            ("matter", MatterTemplate.render()),
        ] {
            // Sans les lignes de commentaire, qui citent ico() en exemple.
            let html: String = html.expect("rendu").lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            let definie = html.find("function ico(").expect("ico() absent");
            let servie = html.find("ico('").into_iter().chain(html.find("ico(r.")).min().expect("aucune icône");
            assert!(definie < servie, "{page} : ico() servi avant d'être défini");
            assert_eq!(html.matches("function ico(").count(), 1, "{page} : ico() défini deux fois");
        }
    }

    /// Les anciennes adresses mènent à l'application, sur l'hôte de la demande.
    #[test]
    fn ecran_de_l_application() {
        let vers = |hote: Option<&str>| {
            let mut e = HeaderMap::new();
            if let Some(h) = hote {
                e.insert(header::HOST, h.parse().unwrap());
            }
            let r = ecran(&e, "/energie/usages?appareil=tasmota:3").into_response();
            assert_eq!(r.status(), StatusCode::TEMPORARY_REDIRECT);
            r.headers()[header::LOCATION].to_str().unwrap().to_string()
        };
        for (hote, attendu) in [(Some("192.0.2.1:8080"), "192.0.2.1"), (Some("pi5.local"), "pi5.local"), (Some("[::1]:8080"), "[::1]"), (Some("[::1]"), "[::1]"), (None, "localhost")] {
            assert_eq!(vers(hote), format!("http://{attendu}:8100/energie/usages?appareil=tasmota:3"));
        }
    }
}
