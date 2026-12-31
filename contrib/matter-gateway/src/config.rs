//! Configuration (TOML, /etc/matter-gateway/config.toml). Aucun secret ici :
//! l'état de la fabric (clés) vit dans `controller.state_file`, hors dépôt.

use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Période d'interrogation des OTBR, en secondes.
    #[serde(default = "d_otbr_interval")]
    pub otbr_interval_s: u64,
    #[serde(default)]
    pub mqtt: MqttConfig,
    #[serde(default)]
    pub http: HttpConfig,
    pub controller: ControllerConfig,
    #[serde(default)]
    pub control: ControlConfig,
    #[serde(default)]
    pub ble: BleConfig,
    #[serde(default)]
    pub otbr: Vec<OtbrConfig>,
}

/// Mise en service Bluetooth -> Thread des appareils neufs ou réinitialisés.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BleConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Adaptateur BlueZ imposé (`hci1`…). Vide : le premier listé par BlueZ, ordre non garanti
    /// quand le Pi5 en a plusieurs.
    #[serde(default)]
    pub adapter: String,
    /// Recherche préalable de l'appareil en Bluetooth, en secondes ; sans réponse, la mise en
    /// service passe par le réseau IP.
    #[serde(default = "d_ble_scan")]
    pub scan_s: u64,
}

impl Default for BleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            adapter: String::new(),
            scan_s: d_ble_scan(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MqttConfig {
    #[serde(default = "d_mqtt_host")]
    pub host: String,
    #[serde(default = "d_mqtt_port")]
    pub port: u16,
    #[serde(default = "d_client_id")]
    pub client_id: String,
    /// Racine des sujets publiés (sans « / » final).
    #[serde(default = "d_prefix")]
    pub prefix: String,
}

impl Default for MqttConfig {
    fn default() -> Self {
        Self {
            host: d_mqtt_host(),
            port: d_mqtt_port(),
            client_id: d_client_id(),
            prefix: d_prefix(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpConfig {
    /// Adresse d'écoute de l'API locale (mise en service, commandes).
    #[serde(default = "d_listen")]
    pub listen: String,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self { listen: d_listen() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerConfig {
    /// État du contrôleur (clés de la fabric, en clair) : fichier 0600, SECRET.
    pub state_file: PathBuf,
    /// Noms donnés aux appareils (JSON, non secret).
    pub labels_file: PathBuf,
    /// Racines PAA de production (.der).
    pub paa_dir: PathBuf,
    /// Racines de signature des Certification Declarations (.der).
    pub cd_dir: PathBuf,
    #[serde(default = "d_fabric_id")]
    pub fabric_id: u64,
    /// Identifiant fabricant de l'administrateur : 0xFFF1, VID de test officiel
    /// de la CSA (prendre celui d'un autre fabricant serait une usurpation).
    #[serde(default = "d_vendor_id")]
    pub admin_vendor_id: u16,
    /// Libellé de notre fabric sur chaque appareil (vu par HA, Apple…).
    #[serde(default = "d_fabric_label")]
    pub fabric_label: String,
    /// Intervalle maximal demandé pour les abonnements, en secondes.
    #[serde(default = "d_max_interval")]
    pub max_interval_s: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlConfig {
    /// Commandes autorisées (interrupteur général).
    #[serde(default)]
    pub enabled: bool,
    /// Nœuds (identifiants Pi5) que la passerelle a le droit de commander.
    #[serde(default)]
    pub allow: Vec<u64>,
    /// Appareil mis en service par le Pi5 en Bluetooth : commandes autorisées d'office (liste
    /// tenue dans `auto_allow.json`, à côté de `labels_file`).
    #[serde(default = "d_true")]
    pub auto_allow_ble: bool,
    /// Même chose par le réseau IP (appareil partagé par une autre application, qui garde aussi
    /// le droit de le commander).
    #[serde(default = "d_true")]
    pub auto_allow_ip: bool,
}

impl Default for ControlConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            allow: Vec::new(),
            auto_allow_ble: true,
            auto_allow_ip: true,
        }
    }
}

impl ControlConfig {
    #[must_use]
    pub fn allows(&self, node_id: u64) -> bool {
        self.enabled && self.allow.contains(&node_id)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OtbrConfig {
    /// Nom court (minuscules, chiffres, tirets) : sert dans le sujet MQTT.
    pub name: String,
    pub host: String,
    #[serde(default = "d_http_port")]
    pub port: u16,
    /// Emplacement affiché sur la page.
    #[serde(default)]
    pub location: String,
}

fn d_otbr_interval() -> u64 {
    30
}
fn d_mqtt_host() -> String {
    "127.0.0.1".into()
}
fn d_mqtt_port() -> u16 {
    1883
}
fn d_client_id() -> String {
    "matter-gateway".into()
}
fn d_prefix() -> String {
    "santuario/matter".into()
}
fn d_listen() -> String {
    "127.0.0.1:8091".into()
}
fn d_fabric_id() -> u64 {
    0x0000_0000_5049_3502
}
fn d_vendor_id() -> u16 {
    0xFFF1
}
fn d_fabric_label() -> String {
    "Pi5".into()
}
fn d_max_interval() -> u16 {
    60
}
fn d_http_port() -> u16 {
    80
}
fn d_ble_scan() -> u64 {
    15
}
fn d_true() -> bool {
    true
}

fn topic_safe(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

impl Config {
    /// Lit et valide le fichier.
    ///
    /// # Errors
    /// Fichier illisible, TOML invalide ou valeur incohérente.
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("lecture de {}", path.display()))?;
        Self::parse(&raw)
    }

    /// # Errors
    /// TOML invalide ou valeur incohérente.
    pub fn parse(raw: &str) -> Result<Self> {
        let cfg: Self = toml::from_str(raw).context("configuration TOML invalide")?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<()> {
        let p = &self.mqtt.prefix;
        if p.is_empty() || p.ends_with('/') || p.contains(['+', '#']) {
            bail!("mqtt.prefix invalide : {p:?}");
        }
        if self.otbr_interval_s < 5 {
            bail!("otbr_interval_s doit valoir au moins 5");
        }
        if self.controller.max_interval_s < 10 {
            bail!("controller.max_interval_s doit valoir au moins 10");
        }
        if self.controller.fabric_label.is_empty() || self.controller.fabric_label.len() > 32 {
            bail!("controller.fabric_label : 1 à 32 caractères");
        }
        let mut names = HashSet::new();
        for o in &self.otbr {
            if !topic_safe(&o.name) {
                bail!("nom d'OTBR invalide : {:?} (minuscules, chiffres, - ou _)", o.name);
            }
            if !names.insert(o.name.as_str()) {
                bail!("nom d'OTBR en double : {}", o.name);
            }
            if o.host.is_empty() {
                bail!("OTBR {} sans hôte", o.name);
            }
        }
        if !self.control.enabled && !self.control.allow.is_empty() {
            tracing::info!("control.allow ignoré : control.enabled = false");
        }
        if !(3..=60).contains(&self.ble.scan_s) {
            bail!("ble.scan_s : 3 à 60 secondes");
        }
        let a = &self.ble.adapter;
        if a.len() > 16 || !a.chars().all(|c| c.is_ascii_alphanumeric()) {
            bail!("ble.adapter invalide : {a:?} (nom BlueZ, p. ex. hci1)");
        }
        Ok(())
    }

    /// Fichier des nœuds autorisés d'office (mis en service par le Pi5) ou depuis la page.
    #[must_use]
    pub fn auto_allow_file(&self) -> PathBuf {
        self.controller.labels_file.with_file_name("auto_allow.json")
    }

    /// Fichier des nœuds de `[control] allow` dont l'autorisation a été retirée depuis la page.
    #[must_use]
    pub fn withdrawn_file(&self) -> PathBuf {
        self.controller.labels_file.with_file_name("control_off.json")
    }

    /// Mémoire des nœuds entre deux démarrages (dernier événement reçu, profil).
    #[must_use]
    pub fn node_cache_file(&self) -> PathBuf {
        self.controller.labels_file.with_file_name("nodes.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"
[controller]
state_file = "/var/lib/matter-gateway/controller.bin"
labels_file = "/var/lib/matter-gateway/labels.json"
paa_dir = "/etc/matter-gateway/paa"
cd_dir = "/etc/matter-gateway/cd"
"#;

    #[test]
    fn defaults_are_safe() {
        let c = Config::parse(BASE).expect("config");
        assert_eq!(c.mqtt.prefix, "santuario/matter");
        assert_eq!(c.http.listen, "127.0.0.1:8091");
        assert_eq!(c.controller.admin_vendor_id, 0xFFF1);
        assert_eq!(c.controller.fabric_label, "Pi5");
        assert!(!c.control.enabled);
        assert!(!c.control.allows(2));
        assert!(c.otbr.is_empty());
    }

    #[test]
    fn control_needs_both_switch_and_allowlist() {
        let c = Config::parse(&format!("{BASE}\n[control]\nenabled = true\nallow = [2]\n"))
            .expect("config");
        assert!(c.control.allows(2));
        assert!(!c.control.allows(3));
    }

    #[test]
    fn otbr_names_are_checked() {
        let ok = format!("{BASE}\n[[otbr]]\nname = \"otbr-1\"\nhost = \"192.0.2.1\"\n");
        assert_eq!(Config::parse(&ok).expect("config").otbr[0].port, 80);
        let bad = format!("{BASE}\n[[otbr]]\nname = \"OTBR 1\"\nhost = \"192.0.2.1\"\n");
        assert!(Config::parse(&bad).is_err());
        let dup = format!("{ok}\n[[otbr]]\nname = \"otbr-1\"\nhost = \"192.0.2.2\"\n");
        assert!(Config::parse(&dup).is_err());
    }

    #[test]
    fn example_file_is_valid_and_read_only() {
        let c = Config::parse(include_str!("../config.example.toml")).expect("exemple");
        assert_eq!(c.otbr.len(), 4);
        assert!(!c.control.enabled, "l'exemple ne doit pas activer les commandes");
        assert_eq!(c.controller.admin_vendor_id, 0xFFF1);
    }

    #[test]
    fn ble_defaults_and_checks() {
        let c = Config::parse(BASE).expect("config");
        assert!(!c.ble.enabled);
        assert_eq!(c.ble.scan_s, 15);
        assert!(c.control.auto_allow_ble && c.control.auto_allow_ip);
        assert_eq!(c.withdrawn_file(), PathBuf::from("/var/lib/matter-gateway/control_off.json"));
        assert_eq!(c.auto_allow_file(), PathBuf::from("/var/lib/matter-gateway/auto_allow.json"));
        let ok = Config::parse(&format!("{BASE}\n[ble]\nenabled = true\nadapter = \"hci1\"\n")).expect("ble");
        assert!(ok.ble.enabled);
        assert_eq!(ok.ble.adapter, "hci1");
        assert!(Config::parse(&format!("{BASE}\n[ble]\nadapter = \"hci1; rm\"\n")).is_err());
        assert!(Config::parse(&format!("{BASE}\n[ble]\nscan_s = 1\n")).is_err());
        let off = Config::parse(&format!("{BASE}\n[control]\nauto_allow_ble = false\n")).expect("ctl");
        assert!(!off.control.auto_allow_ble);
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(Config::parse(&format!("{BASE}\nsecret_code = \"x\"\n")).is_err());
    }
}
