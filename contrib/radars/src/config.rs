//! Configuration : `config.example.toml`, embarqué, donne les valeurs par défaut ; une clé inconnue est une erreur.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

const DEFAUT: &str = include_str!("../config.example.toml");

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub http: Http,
    pub donnees: Donnees,
    pub mqtt: Mqtt,
    pub radars: Radars,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Http {
    pub ecoute: String,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Donnees {
    pub fichier: PathBuf,
    pub jours: u32,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mqtt {
    pub actif: bool,
    pub hote: String,
    pub port: u16,
    pub client_id: String,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Radars {
    pub periode_ms: u64,
    pub delai_ms: u64,
    pub muet_s: i64,
    pub fige_s: i64,
    pub locales: bool,
}

fn fusionner(base: &mut toml::Table, plus: toml::Table) {
    for (k, v) in plus {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(b)), toml::Value::Table(p)) => fusionner(b, p),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

impl Config {
    pub fn analyser(texte: &str) -> Result<Self> {
        let mut t: toml::Table = DEFAUT.parse()?;
        fusionner(&mut t, texte.parse()?);
        let c: Self = t.try_into()?;
        c.controler()?;
        Ok(c)
    }

    pub fn lire(chemin: &Path) -> Result<Self> {
        let texte = std::fs::read_to_string(chemin).with_context(|| format!("lecture de {}", chemin.display()))?;
        Self::analyser(&texte).with_context(|| format!("configuration {}", chemin.display()))
    }

    fn controler(&self) -> Result<()> {
        // Sans mot de passe : ce service règle les cartes, il ne doit exister que sur le Pi5 lui-même.
        if !self.http.ecoute.starts_with("127.0.0.1:") {
            bail!("[http] ecoute : ce service n'écoute que sur 127.0.0.1");
        }
        // Le serveur de la carte est petit : plus d'une demande par seconde le gêne.
        if self.radars.periode_ms < 1000 && !self.radars.locales {
            bail!("[radars] periode_ms : 1000 au moins");
        }
        if self.radars.delai_ms < 200 || self.radars.muet_s < 5 && !self.radars.locales || !(1..=365).contains(&self.donnees.jours) {
            bail!("[radars] ou [donnees] : valeur hors plage");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defauts_et_refus() {
        let c = Config::analyser("[donnees]\njours = 7").unwrap();
        assert_eq!((c.donnees.jours, c.radars.periode_ms, c.radars.locales), (7, 1000, false));
        for t in ["[http]\necoute = \"0.0.0.0:8102\"", "[radars]\nperiode_ms = 100", "[radars]\nautre = 1", "[donnees]\njours = 0"] {
            assert!(Config::analyser(t).is_err(), "{t}");
        }
    }
}
