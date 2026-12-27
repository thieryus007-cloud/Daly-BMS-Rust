//! Configuration (facultative en mode stdio : les valeurs par défaut visent le Pi5 lui-même).

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub sources: Sources,
    pub http: Http,
    pub musique: Musique,
}

/// Commande de l'enceinte par l'assistant.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Musique {
    /// Annonce l'outil `commander_musique` ; décision de l'utilisateur, désactivé par défaut.
    pub commandes: bool,
}

/// Services lus, en HTTP local.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sources {
    /// home-rules : registre, valeurs, export, automatismes, journal, lieux.
    pub home_rules: String,
    /// daly-bms-server : historique PromQL et alertes.
    pub historique: String,
    /// santuario-collecteur : événements et traces de décision.
    pub collecteur: String,
    /// santuario-planificateur : prévision PV et consommation, plan énergie en ombre.
    pub planificateur: String,
    /// santuario-musique : enceinte, bibliothèque, écoutes.
    pub musique: String,
}

impl Default for Sources {
    fn default() -> Self {
        Sources {
            home_rules: "http://127.0.0.1:8092".into(),
            historique: "http://127.0.0.1:8080".into(),
            collecteur: "http://127.0.0.1:8095".into(),
            planificateur: "http://127.0.0.1:8096".into(),
            musique: "http://127.0.0.1:8097".into(),
        }
    }
}

/// Mode `--http` : réseau local seulement, jeton porteur obligatoire.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Http {
    pub ecoute: String,
    /// Valeurs admises de l'en-tête `Host` (protection contre le rebinding DNS).
    pub hotes: Vec<String>,
    /// Fichier du jeton (32 caractères au moins), par exemple un identifiant systemd.
    pub jeton_fichier: Option<PathBuf>,
}

impl Default for Http {
    fn default() -> Self {
        Http { ecoute: "0.0.0.0:8094".into(), hotes: vec!["127.0.0.1".into(), "localhost".into()], jeton_fichier: None }
    }
}

impl Config {
    pub fn lire(chemin: Option<&Path>) -> anyhow::Result<Config> {
        let Some(chemin) = chemin else { return Ok(Config::default()) };
        let texte = std::fs::read_to_string(chemin).with_context(|| format!("lecture de {}", chemin.display()))?;
        toml::from_str(&texte).with_context(|| format!("configuration {}", chemin.display()))
    }

    pub fn jeton(&self) -> anyhow::Result<String> {
        let chemin = self.http.jeton_fichier.as_ref().context("[http] jeton_fichier manquant")?;
        let jeton = std::fs::read_to_string(chemin).with_context(|| format!("lecture du jeton {}", chemin.display()))?;
        let jeton = jeton.trim().to_string();
        anyhow::ensure!(jeton.len() >= 32, "jeton trop court (32 caractères au moins)");
        Ok(jeton)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defauts_et_refus() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.sources.home_rules, "http://127.0.0.1:8092");
        assert_eq!(c.http.ecoute, "0.0.0.0:8094");
        assert!(!c.musique.commandes, "désactivé par défaut");
        let c: Config = toml::from_str("[http]\necoute = \"0.0.0.0:9000\"\nhotes = [\"192.168.1.141\"]\n").unwrap();
        assert_eq!((c.http.ecoute.as_str(), c.http.hotes.len()), ("0.0.0.0:9000", 1));
        assert!(toml::from_str::<Config>("[http]\nport = 1\n").is_err());
        assert!(c.jeton().is_err());
    }

    #[test]
    fn exemple() {
        let c: Config = toml::from_str(include_str!("../config.example.toml")).unwrap();
        assert_eq!((c.http.ecoute.as_str(), c.http.hotes.len()), ("0.0.0.0:8094", 3));
        assert!(!c.musique.commandes);
        assert!(c.http.jeton_fichier.is_some_and(|f| f.starts_with("/run/credentials/santuario-mcp.service")));
    }
}
