//! Couche WiFi ESP-IDF — station (SSID/mot de passe depuis [`NodeConfig`]),
//! avec repli point d'accès si la connexion station échoue.
//!
//! ⚠️ **Portée actuelle (bring-up)** :
//! - **DHCP ou IP fixe** selon `IpMode` de [`NodeConfig`] (IP fixe : netif
//!   station configurée en adresse/passerelle/DNS fixes, plan dans
//!   `config::STATIC_IP_PLAN`).
//! - **Repli AP = diagnostic seulement** : pas de portail de configuration
//!   captif. Si la station échoue, l'unité devient un point d'accès ouvert
//!   `<node_name>-setup` visible au scan, sans page de provisioning servie.
//!
//! Voir `docs/toshiba-suzumi-rs-plan.md` §17.

use esp_idf_hal::modem::WifiModemPeripheral;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::ipv4;
use esp_idf_svc::netif::{EspNetif, NetifConfiguration, NetifStack};
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{
    AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration,
    EspWifi, WifiDriver,
};

use crate::config::{IpMode, NodeConfig};
use crate::roam::{bssid_str, strongest, SeenAp};

/// Scanne `rounds` fois et renvoie le point d'accès `ssid` le plus fort.
/// Utilisable connecté (brève interruption du trafic pendant le scan).
pub fn scan_strongest(
    wifi: &mut BlockingWifi<EspWifi<'static>>,
    ssid: &str,
    rounds: usize,
) -> Option<SeenAp> {
    let mut scans = Vec::new();
    for _ in 0..rounds {
        match wifi.scan() {
            Ok(list) => scans.push(
                list.into_iter()
                    .filter(|a| a.ssid.as_str() == ssid)
                    .map(|a| SeenAp { bssid: a.bssid, channel: a.channel, rssi: a.signal_strength })
                    .collect::<Vec<_>>(),
            ),
            Err(e) => log::warn!("WiFi : scan échoué : {e:?}"),
        }
    }
    for ap in scans.iter().flatten() {
        log::info!("WiFi : vu {} canal {} RSSI {} dBm", bssid_str(&ap.bssid), ap.channel, ap.rssi);
    }
    strongest(&scans)
}

/// Configuration station, ciblant un point d'accès précis si `target`.
pub fn station_config(ssid: &str, password: &str, target: Option<&SeenAp>) -> ClientConfiguration {
    ClientConfiguration {
        ssid: ssid.try_into().unwrap_or_default(),
        password: password.try_into().unwrap_or_default(),
        bssid: target.map(|t| t.bssid),
        channel: target.map(|t| t.channel),
        ..Default::default()
    }
}

/// Aucun identifiant WiFi utilisable : ni compilé (`WIFI_PASS`), ni enregistré
/// en NVS pour le SSID attendu. Échec **définitif** (inutile de réessayer).
#[derive(Debug)]
pub struct NoStoredCredentials(pub String);

impl std::fmt::Display for NoStoredCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "aucun identifiant WiFi utilisable : {}", self.0)
    }
}

impl std::error::Error for NoStoredCredentials {}

/// Origine du mot de passe WiFi utilisé (publiée dans l'identité firmware).
pub const CRED_BUILD: &str = "build";
pub const CRED_NVS: &str = "nvs";

/// Mot de passe station enregistré en NVS par ESP-IDF (`nvs_enable = 1` dans
/// `EspWifi::new(.., Some(nvs))`, stockage flash par défaut : chaque
/// `esp_wifi_set_config` d'un firmware précédent l'y a écrit). Exige que le
/// SSID enregistré soit celui attendu.
fn stored_sta_password(expected_ssid: &str) -> Result<String, NoStoredCredentials> {
    use esp_idf_svc::sys;
    // SAFETY : `wifi_config_t` est une union C de tableaux d'octets/entiers,
    // valide à zéro ; le WiFi est initialisé (EspWifi::new) avant cet appel.
    let sta = unsafe {
        let mut conf: sys::wifi_config_t = core::mem::zeroed();
        let rc = sys::esp_wifi_get_config(sys::wifi_interface_t_WIFI_IF_STA, &mut conf);
        if rc != 0 {
            return Err(NoStoredCredentials(format!("esp_wifi_get_config : code {rc}")));
        }
        conf.sta
    };
    let cstr = |b: &[u8]| {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..end]).into_owned()
    };
    let ssid = cstr(&sta.ssid);
    let password = cstr(&sta.password);
    if ssid != expected_ssid {
        return Err(NoStoredCredentials(format!(
            "SSID en NVS {ssid:?} ≠ SSID attendu {expected_ssid:?}"
        )));
    }
    if password.is_empty() {
        return Err(NoStoredCredentials("mot de passe vide en NVS".into()));
    }
    Ok(password)
}

/// Démarre le WiFi et tente la connexion station (3 essais) ; replie en AP si
/// configuré et que la station échoue. Bloquant (attend la connexion
/// effective). Retourne aussi l'origine du mot de passe ([`CRED_BUILD`] /
/// [`CRED_NVS`]) et le mot de passe lui-même (reconnexion/itinérance).
///
/// Mot de passe : celui compilé (`WIFI_PASS`) s'il est fourni ; sinon celui
/// enregistré en NVS par un firmware précédent — ce qui permet de produire
/// une mise à jour OTA **sans** connaître le secret au build.
pub fn connect<M: WifiModemPeripheral + 'static>(
    modem: M,
    sys_loop: EspSystemEventLoop,
    nvs: EspDefaultNvsPartition,
    cfg: &NodeConfig,
) -> anyhow::Result<(BlockingWifi<EspWifi<'static>>, &'static str, String)> {
    let driver = WifiDriver::new(modem, sys_loop.clone(), Some(nvs))?;
    let sta_netif = match cfg.ip {
        IpMode::Dhcp => {
            log::info!("WiFi : adressage DHCP");
            EspNetif::new(NetifStack::Sta)?
        }
        IpMode::Static { ip, gateway, netmask, dns } => {
            let prefix = crate::config::netmask_prefix(netmask)
                .ok_or_else(|| anyhow::anyhow!("masque réseau invalide : {netmask}"))?;
            log::info!("WiFi : IP fixe {ip}/{prefix}, passerelle {gateway}, DNS {dns}");
            EspNetif::new_with_conf(&NetifConfiguration {
                ip_configuration: Some(ipv4::Configuration::Client(
                    ipv4::ClientConfiguration::Fixed(ipv4::ClientSettings {
                        ip,
                        subnet: ipv4::Subnet { gateway, mask: ipv4::Mask(prefix) },
                        dns: Some(dns),
                        secondary_dns: None,
                    }),
                )),
                ..NetifConfiguration::wifi_default_client()
            })?
        }
    };
    let esp_wifi = EspWifi::wrap_all(driver, sta_netif, EspNetif::new(NetifStack::Ap)?)?;
    let mut wifi = BlockingWifi::wrap(esp_wifi, sys_loop)?;

    let (password, source) = if cfg.wifi_pass.is_empty() {
        (stored_sta_password(&cfg.wifi_ssid)?, CRED_NVS)
    } else {
        (cfg.wifi_pass.clone(), CRED_BUILD)
    };
    log::info!("WiFi : mot de passe issu de « {source} »");

    // Le réseau a plusieurs points d'accès : on choisit nous-mêmes le plus
    // fort (cf. `crate::roam`), le choix interne d'ESP-IDF s'étant révélé non
    // fiable. Essais 1-2 : point d'accès ciblé ; essai 3 : sans cible.
    wifi.set_configuration(&Configuration::Client(station_config(&cfg.wifi_ssid, &password, None)))?;
    wifi.start()?;
    let target = scan_strongest(&mut wifi, &cfg.wifi_ssid, 2);
    match &target {
        Some(t) => log::info!(
            "WiFi : point d'accès retenu {} canal {} ({} dBm)",
            bssid_str(&t.bssid), t.channel, t.rssi
        ),
        None => log::warn!("WiFi : SSID {:?} absent des scans, connexion sans cible", cfg.wifi_ssid),
    }

    let mut attempt = 0;
    let connected = loop {
        attempt += 1;
        let aim = if attempt < 3 { target.as_ref() } else { None };
        wifi.set_configuration(&Configuration::Client(station_config(&cfg.wifi_ssid, &password, aim)))?;
        match wifi.connect() {
            Ok(()) => break Ok(()),
            Err(e) if attempt < 3 => {
                log::warn!("Connexion WiFi échouée (essai {attempt}/3) : {e:?}");
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
            Err(e) => break Err(e),
        }
    };

    match connected {
        Ok(()) => {
            wifi.wait_netif_up()?;
            // Unité alimentée en permanence (pas de batterie) : économie
            // d'énergie WiFi désactivée. Avec le mode par défaut
            // (WIFI_PS_MIN_MODEM), la réception était très dégradée (pings à
            // 100-1100 ms, trames > ~500 o majoritairement perdues, OTA à
            // ~300 o/s) — mesuré le 09/12/2026.
            // SAFETY : appel FFI sans pointeur, WiFi déjà démarré.
            let ps = unsafe {
                esp_idf_svc::sys::esp_wifi_set_ps(esp_idf_svc::sys::wifi_ps_type_t_WIFI_PS_NONE)
            };
            if ps != 0 {
                log::warn!("esp_wifi_set_ps(WIFI_PS_NONE) a échoué : code {ps}");
            }
            log::info!(
                "WiFi station connectée (SSID {:?}), hostname attendu {:?}",
                cfg.wifi_ssid,
                cfg.hostname()
            );
            Ok((wifi, source, password))
        }
        Err(e) if cfg.ap_fallback => {
            log::warn!(
                "Connexion station échouée ({e:?}) → repli AP ouvert {:?} (diagnostic \
                 seulement, pas de portail de config).",
                cfg.ap_ssid()
            );
            let ap_conf = AccessPointConfiguration {
                ssid: cfg.ap_ssid().as_str().try_into().unwrap_or_default(),
                auth_method: AuthMethod::None,
                ..Default::default()
            };
            wifi.set_configuration(&Configuration::AccessPoint(ap_conf))?;
            wifi.start()?;
            Ok((wifi, source, password))
        }
        Err(e) => Err(e.into()),
    }
}
