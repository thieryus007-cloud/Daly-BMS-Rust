//! Configuration d'un **nœud** (un ESP32 = une unité intérieure) : identité,
//! WiFi, réseau (DHCP/IP statique), broker MQTT, brochage UART, et dérivation
//! des topics MQTT.
//!
//! Logique **pure**, host-testable. Le chargement réel (NVS sur ESP32, variables
//! d'environnement au flash) sera un adaptateur mince ajouté avec la partie
//! firmware ; ce module ne porte que la **structure**, la **validation**, les
//! **valeurs par défaut** et la **dérivation des topics/hostname**.
//!
//! **Identité du nœud** : `node_name` (ex. `"Shorai-31"`) sert de **3 choses à la
//! fois** :
//! 1. **hostname WiFi** (repérable / réservable par DHCP côté box),
//! 2. **segment de topic MQTT** → `santuario/toshiba/Shorai-31/...`,
//! 3. **SSID de l'AP de secours** → `Shorai-31-setup`.
//!
//! Un seul paramètre à changer par unité : `Shorai-31`, `-32`, `-33`, … jusqu'à `-37`.
//! L'IP fixe en découle via [`STATIC_IP_PLAN`] (`Shorai-31` → `192.168.1.41`, …).
//!
//! **Schéma de topics** (préfixe LOCAL, non relayé par le bridge NanoPi — règle #11) :
//! ```text
//! santuario/toshiba/<node>/state         (publish, retained : télémétrie JSON)
//! santuario/toshiba/<node>/command       (subscribe : commande JSON)
//! santuario/toshiba/<node>/availability  (publish, LWT : "online"/"offline")
//! santuario/toshiba/<node>/ota           (subscribe : URL texte brut du .bin —
//!                                          déclenche une mise à jour OTA, voir
//!                                          `crate::ota`. Solution pérenne pour
//!                                          ne plus jamais dépendre du bouton
//!                                          BOOT physique après le premier flash.)
//! santuario/toshiba/<node>/ota/status    (publish, non retenu : déroulé d'une OTA —
//!                                          début, progression, échec, fin)
//! santuario/toshiba/<node>/firmware      (publish, retained : build + slot courant,
//!                                          pour vérifier une OTA sans câble série)
//! santuario/toshiba/<node>/net           (publish, retained : diagnostic réseau)
//! santuario/toshiba/<node>/diag          (subscribe : réglages WiFi à chaud, JSON)
//! ```
//!
//! ⚠️ **Secret (règle projet #12)** : le **mot de passe WiFi n'est PAS** codé en dur
//! ici. `new()` laisse `wifi_pass` **vide** ; la valeur réelle est injectée au
//! **flash** (`option_env!("WIFI_PASS")`) ou provisionnée en **NVS** par le code
//! firmware — jamais commitée.

use std::net::Ipv4Addr;

/// Racine de topics **locale** (non bridgée).
pub const TOPIC_ROOT: &str = "santuario/toshiba";

/// SSID WiFi par défaut (non secret).
pub const DEFAULT_WIFI_SSID: &str = "StarTh";
/// Broker MQTT par défaut (Mosquitto du Pi5).
pub const DEFAULT_MQTT_HOST: &str = "192.168.1.141";
/// Port MQTT par défaut.
pub const DEFAULT_MQTT_PORT: u16 = 1883;
/// Tampons d'entrée/sortie du client MQTT (octets) : la configuration de
/// découverte Home Assistant du thermostat dépasse le défaut ESP-IDF (1024).
pub const MQTT_BUFFER_SIZE: usize = 4096;
/// Fuseau horaire (règle POSIX) de l'horloge réglée dans l'unité : heure de
/// Paris, changements d'heure automatiques.
pub const UNIT_TZ: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

/// Réseau local (box) : passerelle + DNS, masque /24.
pub const LAN_GATEWAY: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
pub const LAN_NETMASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 0);
pub const LAN_DNS: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);

/// Plan d'adressage IP fixe des unités (choisi le 09/12/2026). Une unité hors
/// plan reste en DHCP.
pub const STATIC_IP_PLAN: &[(&str, Ipv4Addr)] = &[
    ("Shorai-31", Ipv4Addr::new(192, 168, 1, 41)),
    ("Shorai-32", Ipv4Addr::new(192, 168, 1, 42)),
    ("Shorai-33", Ipv4Addr::new(192, 168, 1, 43)),
];

/// Nom de nœud de chaque carte connue, par adresse MAC WiFi (station). Une même
/// image OTA sert ainsi toutes les cartes : chacune garde son identité (topics,
/// IP fixe, client MQTT) quelle que soit l'image reçue. Carte absente de la
/// table → nom fixé à la compilation (`NODE_NAME`).
pub const NODE_BY_MAC: &[([u8; 6], &str)] = &[
    ([0x68, 0x09, 0x47, 0x26, 0xd7, 0x6c], "Shorai-31"),
    ([0x68, 0x09, 0x47, 0x26, 0xe0, 0x40], "Shorai-32"),
    ([0x38, 0x3e, 0x51, 0xc1, 0x1b, 0xc0], "Shorai-33"),
];

/// Nom de nœud d'une carte connue de [`NODE_BY_MAC`].
pub fn node_for_mac(mac: [u8; 6]) -> Option<&'static str> {
    NODE_BY_MAC.iter().find(|(m, _)| *m == mac).map(|(_, n)| *n)
}

/// IP fixe prévue pour un nœud, s'il figure au [`STATIC_IP_PLAN`].
pub fn planned_static_ip(node_name: &str) -> Option<Ipv4Addr> {
    STATIC_IP_PLAN
        .iter()
        .find(|(n, _)| *n == node_name)
        .map(|(_, ip)| *ip)
}

/// Longueur de préfixe d'un masque (`255.255.255.0` → 24) ; `None` si le masque
/// n'est pas contigu ou est nul.
pub fn netmask_prefix(netmask: Ipv4Addr) -> Option<u8> {
    let m = u32::from(netmask);
    let len = m.leading_ones();
    (len > 0 && m.checked_shl(len).unwrap_or(0) == 0).then_some(len as u8)
}

/// GPIO par défaut : 25 (TX) / 26 (RX). La référence ESPHome utilise 33/32 ;
/// abandonnés le 10/12 (broches 32/33 de Shorai-31 tirant les lignes à la masse).
pub const DEFAULT_TX_PIN: u8 = 25;
pub const DEFAULT_RX_PIN: u8 = 26;

/// Mode d'adressage IP du nœud.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IpMode {
    /// Adresse obtenue par DHCP (défaut). Réservation par MAC conseillée côté box.
    #[default]
    Dhcp,
    /// IP fixe côté firmware (utile si pas de réservation DHCP possible).
    Static {
        ip: Ipv4Addr,
        gateway: Ipv4Addr,
        netmask: Ipv4Addr,
        dns: Ipv4Addr,
    },
}

/// Erreurs de validation de configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    EmptyNodeName,
    /// `node_name` contient un caractère interdit (topic/hostname) : `/ + # espace`.
    InvalidNodeName(char),
    EmptyWifiSsid,
    EmptyMqttHost,
    ZeroMqttPort,
    /// TX et RX sur le même GPIO.
    DuplicatePins(u8),
    /// IP statique invalide (adresse ou passerelle non spécifiée, masque nul).
    InvalidStaticIp,
}

/// Configuration d'un nœud. `NodeConfig::new("Shorai-31")` suffit pour une mise
/// en service : WiFi `StarTh` en DHCP + broker Pi5, hostname/topics dérivés.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeConfig {
    /// Identité (ex. `"Shorai-31"`) = hostname + segment de topic + SSID AP secours.
    pub node_name: String,
    pub wifi_ssid: String,
    /// Mot de passe WiFi — **injecté au flash/NVS**, jamais commité (vide par défaut).
    pub wifi_pass: String,
    pub ip: IpMode,
    /// AP de secours si la connexion station échoue (portail de config). Recommandé.
    pub ap_fallback: bool,
    pub mqtt_host: String,
    pub mqtt_port: u16,
    pub mqtt_user: Option<String>,
    pub mqtt_pass: Option<String>,
    pub uart_tx_pin: u8,
    pub uart_rx_pin: u8,
}

impl NodeConfig {
    /// Config de mise en service avec **tous les défauts** : WiFi `StarTh` (mot de
    /// passe à injecter), DHCP, broker Pi5 `192.168.1.141:1883`, GPIO 33/32, AP de
    /// secours activé. Seul `node_name` change d'une unité à l'autre.
    pub fn new(node_name: impl Into<String>) -> Self {
        Self {
            node_name: node_name.into(),
            wifi_ssid: DEFAULT_WIFI_SSID.to_string(),
            wifi_pass: String::new(), // injecté au flash (WIFI_PASS) / NVS — règle #12
            ip: IpMode::Dhcp,
            ap_fallback: true,
            mqtt_host: DEFAULT_MQTT_HOST.to_string(),
            mqtt_port: DEFAULT_MQTT_PORT,
            mqtt_user: None,
            mqtt_pass: None,
            uart_tx_pin: DEFAULT_TX_PIN,
            uart_rx_pin: DEFAULT_RX_PIN,
        }
    }

    /// Fixe une IP statique (au lieu du DHCP par défaut).
    pub fn with_static_ip(
        mut self,
        ip: Ipv4Addr,
        gateway: Ipv4Addr,
        netmask: Ipv4Addr,
        dns: Ipv4Addr,
    ) -> Self {
        self.ip = IpMode::Static {
            ip,
            gateway,
            netmask,
            dns,
        };
        self
    }

    /// Applique l'IP fixe du [`STATIC_IP_PLAN`] si le nœud y figure (sinon DHCP).
    pub fn with_planned_ip(self) -> Self {
        match planned_static_ip(&self.node_name) {
            Some(ip) => self.with_static_ip(ip, LAN_GATEWAY, LAN_NETMASK, LAN_DNS),
            None => self,
        }
    }

    /// Renseigne le mot de passe WiFi (depuis env/NVS au bring-up).
    pub fn with_wifi_pass(mut self, pass: impl Into<String>) -> Self {
        self.wifi_pass = pass.into();
        self
    }

    /// Valide la configuration (à appeler au démarrage — échec = refus de boot).
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.node_name.is_empty() {
            return Err(ConfigError::EmptyNodeName);
        }
        if let Some(c) = self
            .node_name
            .chars()
            .find(|&c| c == '/' || c == '+' || c == '#' || c.is_whitespace())
        {
            return Err(ConfigError::InvalidNodeName(c));
        }
        if self.wifi_ssid.is_empty() {
            return Err(ConfigError::EmptyWifiSsid);
        }
        if self.mqtt_host.is_empty() {
            return Err(ConfigError::EmptyMqttHost);
        }
        if self.mqtt_port == 0 {
            return Err(ConfigError::ZeroMqttPort);
        }
        if self.uart_tx_pin == self.uart_rx_pin {
            return Err(ConfigError::DuplicatePins(self.uart_tx_pin));
        }
        if let IpMode::Static {
            ip,
            gateway,
            netmask,
            ..
        } = self.ip
        {
            if ip.is_unspecified() || gateway.is_unspecified() || netmask_prefix(netmask).is_none() {
                return Err(ConfigError::InvalidStaticIp);
            }
        }
        Ok(())
    }

    /// Hostname WiFi = nom du nœud.
    pub fn hostname(&self) -> &str {
        &self.node_name
    }

    /// SSID de l'AP de secours (`<node_name>-setup`).
    pub fn ap_ssid(&self) -> String {
        format!("{}-setup", self.node_name)
    }

    /// Topics MQTT dérivés du nom du nœud.
    pub fn topics(&self) -> Topics {
        Topics::for_node(&self.node_name)
    }
}

/// Topics MQTT d'un nœud. Voir le schéma en tête de module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topics {
    base: String,
}

impl Topics {
    pub fn for_node(node_name: &str) -> Self {
        Self {
            base: format!("{TOPIC_ROOT}/{node_name}"),
        }
    }

    /// `santuario/toshiba/<node>`
    pub fn base(&self) -> &str {
        &self.base
    }

    /// Télémétrie (publish, retained).
    pub fn state(&self) -> String {
        format!("{}/state", self.base)
    }

    /// Commandes (subscribe).
    pub fn command(&self) -> String {
        format!("{}/command", self.base)
    }

    /// Disponibilité (publish + LWT).
    pub fn availability(&self) -> String {
        format!("{}/availability", self.base)
    }

    /// Déclencheur OTA (subscribe) : payload = URL texte brut du `.bin`.
    pub fn ota(&self) -> String {
        format!("{}/ota", self.base)
    }

    /// Déroulé d'une OTA (publish, non retenu).
    pub fn ota_status(&self) -> String {
        format!("{}/ota/status", self.base)
    }

    /// Identité du firmware en cours (publish, retained).
    pub fn firmware(&self) -> String {
        format!("{}/firmware", self.base)
    }

    /// Diagnostic réseau publié périodiquement (retained) : RSSI, canal, etc.
    pub fn net(&self) -> String {
        format!("{}/net", self.base)
    }

    /// Diagnostic de la liaison série avec l'unité (publish, retained).
    pub fn uart(&self) -> String {
        format!("{}/uart", self.base)
    }

    /// Réglages réseau/diagnostic à chaud (subscribe, JSON) — non persistants.
    pub fn diag(&self) -> String {
        format!("{}/diag", self.base)
    }
}

/// Une URL OTA n'est acceptée que si elle pointe en HTTP sur l'hôte du broker
/// (le Pi5) : sans ce filtre, n'importe quel client MQTT du réseau local
/// pourrait faire flasher un binaire arbitraire au climatiseur.
pub fn ota_url_allowed(url: &str, ota_host: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("");
    host == ota_host && rest.len() > authority.len() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commissioning_defaults() {
        // Une seule ligne suffit à mettre en service une unité.
        let c = NodeConfig::new("Shorai-31");
        assert_eq!(c.wifi_ssid, "StarTh");
        assert_eq!(c.mqtt_host, "192.168.1.141");
        assert_eq!(c.mqtt_port, 1883);
        assert_eq!(c.uart_tx_pin, 25);
        assert_eq!(c.uart_rx_pin, 26);
        assert_eq!(c.ip, IpMode::Dhcp);
        assert!(c.ap_fallback);
        assert!(
            c.wifi_pass.is_empty(),
            "le mot de passe n'est PAS codé en dur (règle #12)"
        );
        assert!(c.validate().is_ok());
    }

    #[test]
    fn node_name_drives_hostname_topics_and_ap() {
        let c = NodeConfig::new("Shorai-32");
        assert_eq!(c.hostname(), "Shorai-32");
        assert_eq!(c.ap_ssid(), "Shorai-32-setup");
        let t = c.topics();
        assert_eq!(t.base(), "santuario/toshiba/Shorai-32");
        assert_eq!(t.state(), "santuario/toshiba/Shorai-32/state");
        assert_eq!(t.command(), "santuario/toshiba/Shorai-32/command");
        assert_eq!(t.availability(), "santuario/toshiba/Shorai-32/availability");
        assert_eq!(t.ota(), "santuario/toshiba/Shorai-32/ota");
        assert_eq!(t.ota_status(), "santuario/toshiba/Shorai-32/ota/status");
        assert_eq!(t.firmware(), "santuario/toshiba/Shorai-32/firmware");
    }

    #[test]
    fn ota_url_only_from_broker_host() {
        let h = "192.168.1.141";
        assert!(ota_url_allowed("http://192.168.1.141:8099/toshiba-suzumi-rs.bin", h));
        assert!(ota_url_allowed("http://192.168.1.141/fw.bin", h));
        assert!(!ota_url_allowed("http://192.168.1.14:8099/fw.bin", h));
        assert!(!ota_url_allowed("http://192.168.1.1410:8099/fw.bin", h));
        assert!(!ota_url_allowed("https://192.168.1.141/fw.bin", h));
        assert!(!ota_url_allowed("http://evil.example/192.168.1.141/fw.bin", h));
        assert!(!ota_url_allowed("http://192.168.1.141:8099/", h));
        assert!(!ota_url_allowed("", h));
    }

    #[test]
    fn static_ip_plan() {
        let c = NodeConfig::new("Shorai-31").with_planned_ip();
        assert_eq!(
            c.ip,
            IpMode::Static {
                ip: Ipv4Addr::new(192, 168, 1, 41),
                gateway: LAN_GATEWAY,
                netmask: LAN_NETMASK,
                dns: LAN_DNS,
            }
        );
        assert!(c.validate().is_ok());
        assert_eq!(planned_static_ip("Shorai-32"), Some(Ipv4Addr::new(192, 168, 1, 42)));
        assert_eq!(planned_static_ip("Shorai-33"), Some(Ipv4Addr::new(192, 168, 1, 43)));
        assert_eq!(NodeConfig::new("Shorai-37").with_planned_ip().ip, IpMode::Dhcp);
    }

    #[test]
    fn netmask_prefix_lengths() {
        assert_eq!(netmask_prefix(Ipv4Addr::new(255, 255, 255, 0)), Some(24));
        assert_eq!(netmask_prefix(Ipv4Addr::new(255, 255, 0, 0)), Some(16));
        assert_eq!(netmask_prefix(Ipv4Addr::new(255, 255, 255, 255)), Some(32));
        assert_eq!(netmask_prefix(Ipv4Addr::new(255, 0, 255, 0)), None);
        assert_eq!(netmask_prefix(Ipv4Addr::UNSPECIFIED), None);
    }

    #[test]
    fn static_ip_configurable_and_validated() {
        let c = NodeConfig::new("Shorai-33").with_static_ip(
            Ipv4Addr::new(192, 168, 1, 33),
            Ipv4Addr::new(192, 168, 1, 1),
            Ipv4Addr::new(255, 255, 255, 0),
            Ipv4Addr::new(192, 168, 1, 1),
        );
        assert!(c.validate().is_ok());
        assert!(matches!(c.ip, IpMode::Static { .. }));

        // IP non spécifiée → rejetée.
        let bad = NodeConfig::new("Shorai-33").with_static_ip(
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::new(192, 168, 1, 1),
            Ipv4Addr::new(255, 255, 255, 0),
            Ipv4Addr::new(192, 168, 1, 1),
        );
        assert_eq!(bad.validate(), Err(ConfigError::InvalidStaticIp));
    }

    #[test]
    fn validation_rejects_bad_input() {
        let mut c = NodeConfig::new("Shorai-31");

        c.node_name = String::new();
        assert_eq!(c.validate(), Err(ConfigError::EmptyNodeName));

        c.node_name = "Shorai 31".to_string(); // espace interdit (hostname/topic)
        assert_eq!(c.validate(), Err(ConfigError::InvalidNodeName(' ')));

        c.node_name = "a/b".to_string();
        assert_eq!(c.validate(), Err(ConfigError::InvalidNodeName('/')));

        c.node_name = "Shorai-31".to_string();
        c.wifi_ssid = String::new();
        assert_eq!(c.validate(), Err(ConfigError::EmptyWifiSsid));

        c.wifi_ssid = "StarTh".to_string();
        c.mqtt_port = 0;
        assert_eq!(c.validate(), Err(ConfigError::ZeroMqttPort));

        c.mqtt_port = 1883;
        c.uart_rx_pin = c.uart_tx_pin;
        assert_eq!(c.validate(), Err(ConfigError::DuplicatePins(DEFAULT_TX_PIN)));
    }

    #[test]
    fn node_name_follows_board_mac() {
        assert_eq!(node_for_mac([0x68, 0x09, 0x47, 0x26, 0xd7, 0x6c]), Some("Shorai-31"));
        assert_eq!(node_for_mac([0x68, 0x09, 0x47, 0x26, 0xe0, 0x40]), Some("Shorai-32"));
        assert_eq!(node_for_mac([0x38, 0x3e, 0x51, 0xc1, 0x1b, 0xc0]), Some("Shorai-33"));
        assert_eq!(node_for_mac([0; 6]), None);
        // Chaque nom de la table a son IP fixe, et aucun nom n'est en double.
        for (i, (_, n)) in NODE_BY_MAC.iter().enumerate() {
            assert!(planned_static_ip(n).is_some(), "{n} hors plan IP");
            assert!(NODE_BY_MAC[..i].iter().all(|(_, m)| m != n), "{n} en double");
        }
    }

    #[test]
    fn wildcard_in_node_name_is_rejected() {
        let mut c = NodeConfig::new("a#b");
        assert_eq!(c.validate(), Err(ConfigError::InvalidNodeName('#')));
        c.node_name = "a+b".to_string();
        assert_eq!(c.validate(), Err(ConfigError::InvalidNodeName('+')));
    }
}
