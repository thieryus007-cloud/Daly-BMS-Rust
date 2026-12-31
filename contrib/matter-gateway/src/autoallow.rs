//! Listes de nœuds tenues par la passerelle, une par fichier (liste JSON d'identifiants, non
//! secrète) : `auto_allow.json`, commandes autorisées d'office (appareils mis en service par le
//! Pi5) ou depuis la page ; `control_off.json`, autorisation retirée depuis la page.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub struct AutoAllow {
    path: PathBuf,
    set: BTreeSet<u64>,
}

impl AutoAllow {
    /// Charge le fichier ; absent = liste vide.
    ///
    /// # Errors
    /// Fichier illisible ou JSON invalide.
    pub fn load(path: &Path) -> Result<Self> {
        let set = match std::fs::read(path) {
            Ok(b) => serde_json::from_slice(&b).with_context(|| format!("JSON {}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeSet::new(),
            Err(e) => return Err(e).with_context(|| format!("lecture {}", path.display())),
        };
        Ok(Self {
            path: path.to_owned(),
            set,
        })
    }

    #[must_use]
    pub fn contains(&self, node: u64) -> bool {
        self.set.contains(&node)
    }

    pub fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.set.iter().copied()
    }

    /// Ajoute ou retire un nœud et réécrit le fichier atomiquement s'il change.
    ///
    /// # Errors
    /// Écriture impossible.
    pub fn set(&mut self, node: u64, allowed: bool) -> Result<()> {
        let changed = if allowed {
            self.set.insert(node)
        } else {
            self.set.remove(&node)
        };
        if !changed {
            return Ok(());
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.set)?)
            .with_context(|| format!("écriture {}", tmp.display()))?;
        std::fs::rename(&tmp, &self.path).with_context(|| format!("renommage {}", self.path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_allow_roundtrip_through_the_file() {
        let dir = std::env::temp_dir().join(format!("mg-allow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("auto_allow.json");
        let mut a = AutoAllow::load(&path).expect("vide");
        assert!(!a.contains(21));
        a.set(21, true).expect("ajout");
        a.set(22, true).expect("ajout");
        let relu = AutoAllow::load(&path).expect("relu");
        assert!(relu.contains(21) && relu.contains(22));
        assert_eq!(relu.ids().collect::<Vec<_>>(), vec![21, 22]);
        a.set(21, false).expect("retrait");
        assert!(!AutoAllow::load(&path).expect("relu").contains(21));
        std::fs::remove_dir_all(&dir).ok();
    }
}
