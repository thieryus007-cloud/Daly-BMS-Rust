//! Noms des appareils (`labels_file`, JSON `{ "<nœud>": "<nom>" }`), non secrets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub struct Labels {
    path: PathBuf,
    map: BTreeMap<u64, String>,
}

/// Nom accepté : 1 à 64 caractères, sans caractère de contrôle.
///
/// # Errors
/// Nom vide, trop long ou avec caractère de contrôle.
pub fn clean(label: &str) -> Result<String, String> {
    let l = label.trim();
    if l.is_empty() || l.chars().count() > 64 || l.chars().any(char::is_control) {
        return Err("nom invalide (1 à 64 caractères, sans caractère de contrôle)".into());
    }
    Ok(l.to_owned())
}

impl Labels {
    /// Charge le fichier ; absent = aucun nom.
    ///
    /// # Errors
    /// Fichier illisible ou JSON invalide.
    pub fn load(path: &Path) -> Result<Self> {
        let map = match std::fs::read(path) {
            Ok(b) => {
                let raw: BTreeMap<String, String> =
                    serde_json::from_slice(&b).with_context(|| format!("JSON {}", path.display()))?;
                raw.into_iter()
                    .filter_map(|(k, v)| k.parse::<u64>().ok().map(|k| (k, v)))
                    .collect()
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e).with_context(|| format!("lecture {}", path.display())),
        };
        Ok(Self {
            path: path.to_owned(),
            map,
        })
    }

    #[must_use]
    pub fn get(&self, node: u64) -> Option<&str> {
        self.map.get(&node).map(String::as_str)
    }

    /// Enregistre (`None` retire le nom) et réécrit le fichier atomiquement.
    ///
    /// # Errors
    /// Écriture impossible.
    pub fn set(&mut self, node: u64, label: Option<String>) -> Result<()> {
        match label {
            Some(l) => self.map.insert(node, l),
            None => self.map.remove(&node),
        };
        let raw: BTreeMap<String, &String> = self.map.iter().map(|(k, v)| (k.to_string(), v)).collect();
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&raw)?)
            .with_context(|| format!("écriture {}", tmp.display()))?;
        std::fs::rename(&tmp, &self.path).with_context(|| format!("renommage {}", self.path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_roundtrip_through_the_file() {
        let dir = std::env::temp_dir().join(format!("mg-labels-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("labels.json");
        let mut l = Labels::load(&path).expect("vide");
        assert!(l.get(2).is_none());
        l.set(2, Some("Lumière salon".into())).expect("set");
        assert_eq!(Labels::load(&path).expect("relu").get(2), Some("Lumière salon"));
        l.set(2, None).expect("unset");
        assert!(Labels::load(&path).expect("relu").get(2).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn label_validation() {
        assert_eq!(clean("  Prise frigo ").as_deref(), Ok("Prise frigo"));
        assert!(clean("").is_err());
        assert!(clean("a\nb").is_err());
        assert!(clean(&"x".repeat(65)).is_err());
    }
}
