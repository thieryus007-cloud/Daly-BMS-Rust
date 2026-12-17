//! Configuration (`/etc/home-rules/config.toml`).

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub mqtt: Mqtt,
    #[serde(default)]
    pub http: Http,
    pub donnees: Donnees,
    #[serde(default)]
    pub matter: Matter,
    #[serde(default)]
    pub controle: Controle,
    #[serde(default)]
    pub lieu: Option<Lieu>,
    #[serde(default)]
    pub telegram: Option<Telegram>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mqtt {
    pub hote: String,
    pub port: u16,
    pub client_id: String,
    /// Préfixe des sujets publiés par le service (`<prefixe>/status`, `<prefixe>/stats`).
    pub prefixe: String,
}

impl Default for Mqtt {
    fn default() -> Self {
        Self {
            hote: "127.0.0.1".into(),
            port: 1883,
            client_id: "home-rules".into(),
            prefixe: "santuario/home-rules".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Http {
    pub ecoute: String,
    /// Fichiers construits de l'éditeur (Vite). Absent : page d'attente.
    pub ui: PathBuf,
}

impl Default for Http {
    fn default() -> Self {
        Self { ecoute: "0.0.0.0:8092".into(), ui: "/usr/local/share/home-rules/ui".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Donnees {
    /// Dossier des automatismes, de `lieux.json` et de `home-rules.db`.
    pub dossier: PathBuf,
    #[serde(default = "jours_journal")]
    pub jours_journal: u32,
}

fn jours_journal() -> u32 {
    30
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matter {
    pub passerelle: String,
}

impl Default for Matter {
    fn default() -> Self {
        Self { passerelle: "http://127.0.0.1:8091".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controle {
    /// Objets que le service a le droit de commander (`matter:2`…).
    #[serde(default)]
    pub proprietaire: Vec<String>,
    /// Objets qu'aucun automatisme ne peut éteindre (`off`, `toggle`).
    #[serde(default)]
    pub proteges: Vec<String>,
    #[serde(default = "d60")]
    pub evaluations_par_minute: usize,
    #[serde(default = "d20")]
    pub commandes_par_objet_par_minute: usize,
    #[serde(default = "d120")]
    pub commandes_par_minute: usize,
    #[serde(default = "d3")]
    pub profondeur_cascade: u32,
}

fn d60() -> usize {
    60
}
fn d20() -> usize {
    20
}
fn d120() -> usize {
    120
}
fn d3() -> u32 {
    3
}

impl Default for Controle {
    fn default() -> Self {
        Self {
            proprietaire: Vec::new(),
            proteges: Vec::new(),
            evaluations_par_minute: d60(),
            commandes_par_objet_par_minute: d20(),
            commandes_par_minute: d120(),
            profondeur_cascade: d3(),
        }
    }
}

/// Position, pour le lever et le coucher du soleil. Absente : déclencheurs « soleil » inactifs.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lieu {
    pub latitude: f64,
    pub longitude: f64,
}

/// Bot Telegram des notifications. Le jeton et la conversation sont lus dans un fichier à part
/// (root seulement, `LoadCredential=` de systemd), jamais dans ce fichier-ci.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Telegram {
    pub fichier_secret: PathBuf,
}

impl Config {
    pub fn lire(chemin: &Path) -> anyhow::Result<Self> {
        let texte = std::fs::read_to_string(chemin)
            .with_context(|| format!("lecture de {}", chemin.display()))?;
        let c: Self = toml::from_str(&texte).with_context(|| format!("{}", chemin.display()))?;
        Ok(c)
    }

    pub fn dossier_automatismes(&self) -> PathBuf {
        self.donnees.dossier.join("automatismes")
    }
}
