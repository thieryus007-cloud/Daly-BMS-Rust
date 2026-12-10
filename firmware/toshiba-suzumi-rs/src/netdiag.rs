//! Supervision et diagnostic réseau (ESP32).
//!
//! - **Reconnexion WiFi** : ESP-IDF ne se reconnecte pas seul après la perte
//!   du lien station (box redémarrée, coupure radio). [`NetSupervisor::service`]
//!   vérifie le lien toutes les 5 s et le rétablit ; au-delà de 10 min sans
//!   lien, la carte redémarre (repart d'un état propre).
//! - **Diagnostic** : [`NetSupervisor::net_json`] (RSSI, canal, largeur de
//!   bande, mode PHY, économie d'énergie, puissance TX, compteurs, cause du
//!   dernier redémarrage), publié périodiquement sur `<base>/net`.
//! - **Réglages à chaud** ([`NetSupervisor::apply_diag`], topic `<base>/diag`) :
//!   largeur de canal, protocoles, économie d'énergie, puissance TX,
//!   recalibration RF — non persistants (un redémarrage revient aux défauts du
//!   firmware), pour isoler une cause de pertes sans nouvelle OTA.

use std::time::{Duration, Instant};

use esp_idf_svc::sys;
use esp_idf_svc::wifi::{BlockingWifi, EspWifi};

use esp_idf_svc::wifi::Configuration;

use crate::mqtt_payload::DiagRequest;
use crate::roam::{bssid_str, should_roam, ROAM_BELOW_DBM};

const CHECK_EVERY: Duration = Duration::from_secs(5);
const RESTART_AFTER: Duration = Duration::from_secs(600);
/// Réévaluation du point d'accès (si le lien est faible).
const ROAM_CHECK_EVERY: Duration = Duration::from_secs(600);

pub struct NetSupervisor {
    last_check: Instant,
    down_since: Option<Instant>,
    /// Reconnexions WiFi réussies depuis le démarrage.
    pub wifi_reconnects: u32,
    /// Changements de point d'accès (itinérance) depuis le démarrage.
    pub roams: u32,
    last_roam_check: Instant,
    ssid: String,
    password: String,
    started: Instant,
}

impl NetSupervisor {
    /// `ssid`/`password` : ceux de la connexion station (pour l'itinérance).
    pub fn new(ssid: &str, password: &str) -> Self {
        Self {
            last_check: Instant::now(),
            down_since: None,
            wifi_reconnects: 0,
            roams: 0,
            last_roam_check: Instant::now(),
            ssid: ssid.to_string(),
            password: password.to_string(),
            started: Instant::now(),
        }
    }

    /// Lien faible : cherche un point d'accès nettement plus fort du même
    /// réseau et bascule dessus (cf. [`crate::roam`]).
    fn roam_if_better(&mut self, wifi: &mut BlockingWifi<EspWifi<'static>>) {
        if self.last_roam_check.elapsed() < ROAM_CHECK_EVERY {
            return;
        }
        self.last_roam_check = Instant::now();
        // SAFETY : structure POD initialisée à zéro, WiFi connecté.
        let cur = unsafe {
            let mut ap: sys::wifi_ap_record_t = core::mem::zeroed();
            (sys::esp_wifi_sta_get_ap_info(&mut ap) == 0).then_some(ap)
        };
        let Some(cur) = cur else { return };
        if cur.rssi >= ROAM_BELOW_DBM {
            return;
        }
        let Some(best) = crate::wifi::scan_strongest(wifi, &self.ssid, 2) else { return };
        if !should_roam(cur.bssid, cur.rssi, &best) {
            return;
        }
        log::warn!(
            "WiFi : itinérance {} ({} dBm) → {} canal {} ({} dBm)",
            bssid_str(&cur.bssid), cur.rssi, bssid_str(&best.bssid), best.channel, best.rssi
        );
        let conf = crate::wifi::station_config(&self.ssid, &self.password, Some(&best));
        let r = wifi
            .set_configuration(&Configuration::Client(conf))
            .and_then(|_| wifi.disconnect())
            .and_then(|_| wifi.connect())
            .and_then(|_| wifi.wait_netif_up());
        match r {
            Ok(()) => self.roams += 1,
            // `service` reprendra la reconnexion (config sans cible au besoin).
            Err(e) => log::warn!("WiFi : itinérance échouée : {e:?}"),
        }
    }

    /// Rétablit le lien station s'il est tombé (bloquant pendant une tentative).
    pub fn service(&mut self, wifi: &mut BlockingWifi<EspWifi<'static>>) {
        if self.last_check.elapsed() < CHECK_EVERY {
            return;
        }
        self.last_check = Instant::now();
        if wifi.is_connected().unwrap_or(false) {
            self.down_since = None;
            self.roam_if_better(wifi);
            return;
        }
        let since = *self.down_since.get_or_insert_with(Instant::now);
        log::warn!(
            "WiFi : lien station perdu depuis {} s, reconnexion",
            since.elapsed().as_secs()
        );
        // Reconnexion vers le point d'accès le plus fort du moment ; sans
        // cible si aucun n'est vu (ESP-IDF choisit alors).
        let best = crate::wifi::scan_strongest(wifi, &self.ssid, 1);
        let conf = crate::wifi::station_config(&self.ssid, &self.password, best.as_ref());
        if let Err(e) = wifi.set_configuration(&Configuration::Client(conf)) {
            log::warn!("WiFi : configuration station refusée : {e:?}");
        }
        match wifi.connect().and_then(|_| wifi.wait_netif_up()) {
            Ok(()) => {
                self.wifi_reconnects += 1;
                self.down_since = None;
                log::info!("WiFi : reconnecté ({})", self.wifi_reconnects);
            }
            Err(e) => {
                log::warn!("WiFi : reconnexion échouée : {e:?}");
                if since.elapsed() > RESTART_AFTER {
                    log::error!("WiFi : pas de lien depuis plus de 10 min, redémarrage");
                    std::thread::sleep(Duration::from_secs(1));
                    esp_idf_hal::reset::restart();
                }
            }
        }
    }

    /// Diagnostic réseau en JSON (publié retained sur `<base>/net`).
    pub fn net_json(&self, wifi: &BlockingWifi<EspWifi<'static>>, mqtt_reconnects: u32) -> String {
        // SAFETY : lectures d'état du pilote WiFi démarré, structures POD
        // initialisées à zéro, pointeurs valides le temps de l'appel.
        let (ap, bw, phy, ps, txp) = unsafe {
            let mut ap: sys::wifi_ap_record_t = core::mem::zeroed();
            let ap_ok = sys::esp_wifi_sta_get_ap_info(&mut ap) == 0;
            let mut bw: sys::wifi_bandwidth_t = 0;
            sys::esp_wifi_get_bandwidth(sys::wifi_interface_t_WIFI_IF_STA, &mut bw);
            let mut phy: sys::wifi_phy_mode_t = 0;
            let phy_ok = sys::esp_wifi_sta_get_negotiated_phymode(&mut phy) == 0;
            let mut ps: sys::wifi_ps_type_t = 0;
            sys::esp_wifi_get_ps(&mut ps);
            let mut txp: i8 = 0;
            sys::esp_wifi_get_max_tx_power(&mut txp);
            (ap_ok.then_some(ap), bw, phy_ok.then_some(phy), ps, txp)
        };
        let phy_name = match phy {
            Some(sys::wifi_phy_mode_t_WIFI_PHY_MODE_11B) => "11b",
            Some(sys::wifi_phy_mode_t_WIFI_PHY_MODE_11G) => "11g",
            Some(sys::wifi_phy_mode_t_WIFI_PHY_MODE_HT20) => "ht20",
            Some(sys::wifi_phy_mode_t_WIFI_PHY_MODE_HT40) => "ht40",
            Some(sys::wifi_phy_mode_t_WIFI_PHY_MODE_LR) => "lr",
            Some(_) => "autre",
            None => "inconnu",
        };
        let second = ap.map(|a| match a.second {
            sys::wifi_second_chan_t_WIFI_SECOND_CHAN_ABOVE => "above",
            sys::wifi_second_chan_t_WIFI_SECOND_CHAN_BELOW => "below",
            _ => "none",
        });
        let ps_name = match ps {
            sys::wifi_ps_type_t_WIFI_PS_NONE => "none",
            sys::wifi_ps_type_t_WIFI_PS_MIN_MODEM => "min",
            sys::wifi_ps_type_t_WIFI_PS_MAX_MODEM => "max",
            _ => "autre",
        };
        let ip = wifi
            .wifi()
            .sta_netif()
            .get_ip_info()
            .map(|i| i.ip.to_string())
            .unwrap_or_default();
        // SAFETY : fonctions d'information sans argument.
        let (heap, heap_min) =
            unsafe { (sys::esp_get_free_heap_size(), sys::esp_get_minimum_free_heap_size()) };
        serde_json::json!({
            "rssi": ap.map(|a| a.rssi),
            "bssid": ap.map(|a| bssid_str(&a.bssid)),
            "channel": ap.map(|a| a.primary),
            "second_channel": second,
            "bw": if bw == sys::wifi_bandwidth_t_WIFI_BW_HT40 { 40 } else { 20 },
            "phy": phy_name,
            "ps": ps_name,
            "tx_power_dbm": txp as f32 / 4.0,
            "ip": ip,
            "uptime_s": self.started.elapsed().as_secs(),
            "heap": heap,
            "heap_min": heap_min,
            "wifi_reconnects": self.wifi_reconnects,
            "roams": self.roams,
            "mqtt_reconnects": mqtt_reconnects,
            "reset_reason": crate::ota::reset_reason_name(),
        })
        .to_string()
    }

    /// Applique un réglage de diagnostic. Renvoie un compte rendu texte.
    pub fn apply_diag(
        &mut self,
        wifi: &mut BlockingWifi<EspWifi<'static>>,
        req: &DiagRequest,
    ) -> anyhow::Result<String> {
        use sys::wifi_interface_t_WIFI_IF_STA as STA;
        let mut done = Vec::new();

        if let Some(ps) = &req.ps {
            let v = match ps.as_str() {
                "min" => sys::wifi_ps_type_t_WIFI_PS_MIN_MODEM,
                "max" => sys::wifi_ps_type_t_WIFI_PS_MAX_MODEM,
                _ => sys::wifi_ps_type_t_WIFI_PS_NONE,
            };
            // SAFETY : appel FFI sans pointeur, WiFi démarré.
            sys::esp!(unsafe { sys::esp_wifi_set_ps(v) })?;
            done.push(format!("ps={ps}"));
        }
        if let Some(dbm) = req.tx_power_dbm {
            // Unité ESP-IDF : 0,25 dBm.
            sys::esp!(unsafe { sys::esp_wifi_set_max_tx_power((dbm * 4.0) as i8) })?;
            done.push(format!("tx_power={dbm} dBm"));
        }
        if req.bw.is_some() || req.protocol.is_some() {
            wifi.disconnect().ok();
            if let Some(p) = &req.protocol {
                let bitmap = match p.as_str() {
                    "b" => sys::WIFI_PROTOCOL_11B,
                    "bg" => sys::WIFI_PROTOCOL_11B | sys::WIFI_PROTOCOL_11G,
                    _ => sys::WIFI_PROTOCOL_11B | sys::WIFI_PROTOCOL_11G | sys::WIFI_PROTOCOL_11N,
                } as u8;
                sys::esp!(unsafe { sys::esp_wifi_set_protocol(STA, bitmap) })?;
                done.push(format!("protocol={p}"));
            }
            if let Some(bw) = req.bw {
                let v = if bw == 40 {
                    sys::wifi_bandwidth_t_WIFI_BW_HT40
                } else {
                    sys::wifi_bandwidth_t_WIFI_BW_HT20
                };
                sys::esp!(unsafe { sys::esp_wifi_set_bandwidth(STA, v) })?;
                done.push(format!("bw={bw}"));
            }
            // Échec de reconnexion : `service` réessaiera.
            match wifi.connect().and_then(|_| wifi.wait_netif_up()) {
                Ok(()) => done.push("reconnecté".into()),
                Err(e) => done.push(format!("reconnexion différée ({e:?})")),
            }
        }
        if req.phy_cal_reset == Some(true) {
            erase_phy_calibration()?;
            log::warn!("Calibration RF effacée, redémarrage (calibration complète)");
            std::thread::sleep(Duration::from_secs(1));
            esp_idf_hal::reset::restart();
        }
        if req.restart == Some(true) {
            log::warn!("Redémarrage demandé (diag)");
            std::thread::sleep(Duration::from_secs(1));
            esp_idf_hal::reset::restart();
        }
        Ok(done.join(", "))
    }
}

/// Efface l'espace NVS « phy » (données de calibration RF) : le démarrage
/// suivant refait une calibration complète.
fn erase_phy_calibration() -> anyhow::Result<()> {
    // SAFETY : handle NVS ouvert/fermé localement, nom en C-string statique.
    unsafe {
        let mut h: sys::nvs_handle_t = 0;
        sys::esp!(sys::nvs_open(
            c"phy".as_ptr(),
            sys::nvs_open_mode_t_NVS_READWRITE,
            &mut h
        ))?;
        let r = sys::esp!(sys::nvs_erase_all(h)).and_then(|_| sys::esp!(sys::nvs_commit(h)));
        sys::nvs_close(h);
        r?;
    }
    Ok(())
}
