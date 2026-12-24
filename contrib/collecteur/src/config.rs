//! Configuration TOML (`/etc/santuario-collecteur/config.toml`) ; chaque valeur a un défaut
//! qui vise le Pi5 lui-même.

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub mqtt: Mqtt,
    pub stockage: Stockage,
    pub http: Http,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Mqtt {
    pub hote: String,
    pub port: u16,
    /// Jamais `home-rules` ni l'identifiant d'un autre service : le broker déconnecte
    /// l'ancienne session quand un second client prend le même identifiant.
    pub client_id: String,
}

impl Default for Mqtt {
    fn default() -> Self {
        Self { hote: "127.0.0.1".into(), port: 1883, client_id: "santuario-collecteur".into() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Stockage {
    pub fichier: PathBuf,
    pub retention_jours: u32,
}

impl Default for Stockage {
    fn default() -> Self {
        Self { fichier: "/var/lib/santuario-collecteur/evenements.sqlite".into(), retention_jours: 30 }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Http {
    /// Boucle locale : home-rules (vue Chronologie) et santuario-mcp lisent sur le Pi même.
    pub ecoute: String,
}

impl Default for Http {
    fn default() -> Self {
        Self { ecoute: "127.0.0.1:8095".into() }
    }
}

impl Config {
    pub fn lire(chemin: Option<&Path>) -> anyhow::Result<Self> {
        let Some(chemin) = chemin else { return Ok(Self::default()) };
        let texte = std::fs::read_to_string(chemin).map_err(|e| anyhow::anyhow!("{} : {e}", chemin.display()))?;
        let c: Self = toml::from_str(&texte).map_err(|e| anyhow::anyhow!("{} : {e}", chemin.display()))?;
        if c.mqtt.client_id.trim().is_empty() || c.mqtt.client_id == "home-rules" {
            anyhow::bail!("[mqtt] client_id doit être propre au collecteur");
        }
        if c.stockage.retention_jours == 0 {
            anyhow::bail!("[stockage] retention_jours doit être au moins 1");
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exemple_valide() {
        let c: Config = toml::from_str(include_str!("../config.example.toml")).unwrap();
        assert_eq!(c.http.ecoute, "127.0.0.1:8095");
        assert_eq!(c.stockage.retention_jours, 30);
        assert_eq!(c.mqtt.client_id, "santuario-collecteur");
    }

    #[test]
    fn champ_inconnu_refuse() {
        assert!(toml::from_str::<Config>("[mqtt]\nhote = \"x\"\nmot_de_passe = \"y\"\n").is_err());
    }
}
