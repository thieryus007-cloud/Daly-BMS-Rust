//! Configuration TOML. L'adresse de l'enceinte et les partages n'ont pas de défaut : le dépôt
//! est public, ils ne sont écrits que dans la configuration réelle.

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub http: Http,
    pub stockage: Stockage,
    #[serde(default)]
    pub analyse: Analyse,
    #[serde(default)]
    pub dossiers: Vec<Dossier>,
    pub sonos: Option<Sonos>,
    /// Absent : le service ne commande pas l'enceinte.
    pub lecteur: Option<Lecteur>,
    #[serde(default)]
    pub paroles: Paroles,
    #[serde(default)]
    pub annonces: Annonces,
    #[serde(default)]
    pub corbeille: Corbeille,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Corbeille {
    /// Un morceau supprimé est effacé pour de bon après ce délai.
    pub jours: i64,
}

impl Default for Corbeille {
    fn default() -> Self {
        Self { jours: 30 }
    }
}

/// Voix des annonces (Piper). Programme absent : une annonce est refusée, le reste fonctionne.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Annonces {
    pub programme: PathBuf,
    pub modele: PathBuf,
    /// Volume d'une annonce qui n'en donne pas ; jamais au-dessus de `lecteur.volume_max`.
    pub volume: u8,
}

impl Default for Annonces {
    fn default() -> Self {
        Self { programme: "/usr/local/lib/piper/piper".into(), modele: "/usr/local/lib/piper/voix.onnx".into(), volume: 8 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Paroles {
    /// Faux : aucune demande n'est faite sur Internet.
    pub actives: bool,
    pub adresse: String,
}

impl Default for Paroles {
    fn default() -> Self {
        Self { actives: true, adresse: "https://lrclib.net".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Http {
    pub ecoute: String,
}

impl Default for Http {
    fn default() -> Self {
        Self { ecoute: "127.0.0.1:8097".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stockage {
    pub base: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Analyse {
    pub taches: usize,
    pub intervalle_min: u64,
    pub surveillance_s: u64,
}

impl Default for Analyse {
    fn default() -> Self {
        Self { taches: 2, intervalle_min: 60, surveillance_s: 30 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dossier {
    pub nom: String,
    pub chemin: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sonos {
    pub adresse: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Lecteur {
    /// Port ouvert sur le réseau local, où l'enceinte seule vient chercher le son.
    pub ecoute_flux: String,
    /// Volume (0 à 100) que le service ne dépasse jamais.
    pub volume_max: u8,
    /// Volume sonore visé pour tous les titres (LUFS).
    pub cible_lufs: f64,
    /// Place gardée pour les titres convertis (Mo).
    pub cache_mo: u64,
}

impl Default for Lecteur {
    fn default() -> Self {
        Self { ecoute_flux: "0.0.0.0:8098".into(), volume_max: 25, cible_lufs: -16.0, cache_mo: 2000 }
    }
}

impl Config {
    pub fn lire(chemin: &Path) -> anyhow::Result<Self> {
        let texte = std::fs::read_to_string(chemin).map_err(|e| anyhow::anyhow!("{} : {e}", chemin.display()))?;
        Self::analyser(&texte)
    }

    pub fn analyser(texte: &str) -> anyhow::Result<Self> {
        let c: Self = toml::from_str(texte)?;
        anyhow::ensure!((1..=16).contains(&c.analyse.taches), "analyse.taches : de 1 à 16");
        anyhow::ensure!((1..=3650).contains(&c.corbeille.jours), "corbeille.jours : de 1 à 3650");
        if let Some(l) = &c.lecteur {
            anyhow::ensure!(c.sonos.is_some(), "[lecteur] demande [sonos]");
            anyhow::ensure!(l.volume_max <= 100, "lecteur.volume_max : de 0 à 100");
            anyhow::ensure!((-30.0..=-8.0).contains(&l.cible_lufs), "lecteur.cible_lufs : de -30 à -8");
        }
        let mut noms = std::collections::HashSet::new();
        for d in &c.dossiers {
            anyhow::ensure!(!d.nom.is_empty() && d.nom != "youtube", "dossiers.nom vide ou réservé : {:?}", d.nom);
            anyhow::ensure!(noms.insert(&d.nom), "dossiers.nom en double : {}", d.nom);
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exemple_valide() {
        let c = Config::analyser(include_str!("../config.example.toml")).unwrap();
        assert_eq!(c.dossiers.len(), 1);
        assert!(c.sonos.is_none());
    }

    #[test]
    fn noms_en_double_ou_reserves_refuses() {
        let base = "[stockage]\nbase=\"x.db\"\n";
        let d = |n: &str| format!("[[dossiers]]\nnom=\"{n}\"\nchemin=\"/a\"\n");
        assert!(Config::analyser(&format!("{base}{}{}", d("a"), d("a"))).is_err());
        assert!(Config::analyser(&format!("{base}{}", d("youtube"))).is_err());
        assert!(Config::analyser(&format!("{base}{}{}", d("a"), d("b"))).is_ok());
    }
}
