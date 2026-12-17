//! Mémoire de chaque nœud d'un démarrage à l'autre (`nodes.json`, non secret) :
//! - dernier numéro d'événement reçu : au (ré)abonnement, l'appareil renvoie les événements
//!   qu'il garde en mémoire (appuis de bouton) ; ceux déjà vus ne sont pas republiés. Les
//!   numéros d'événement d'un appareil ne font que croître, même après son redémarrage ;
//! - profil (types, fabricant et produit, endormi) : affiché tant que l'appareil ne s'est pas
//!   réabonné, au lieu d'un appareil sans type rangé dans « Autres ».

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeMemo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Json>,
}

pub struct NodeCache {
    path: PathBuf,
    map: BTreeMap<u64, NodeMemo>,
}

impl NodeCache {
    /// Charge le fichier ; absent = vide.
    ///
    /// # Errors
    /// Fichier illisible ou JSON invalide.
    pub fn load(path: &Path) -> Result<Self> {
        let map = match std::fs::read(path) {
            Ok(b) => serde_json::from_slice(&b).with_context(|| format!("JSON {}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e).with_context(|| format!("lecture {}", path.display())),
        };
        Ok(Self {
            path: path.to_owned(),
            map,
        })
    }

    #[must_use]
    pub fn event_max(&self, node: u64) -> Option<u64> {
        self.map.get(&node).and_then(|m| m.event_max)
    }

    #[must_use]
    pub fn profile(&self, node: u64) -> Option<&Json> {
        self.map.get(&node).and_then(|m| m.profile.as_ref())
    }

    /// Retient un numéro d'événement s'il dépasse celui retenu.
    ///
    /// # Errors
    /// Écriture impossible.
    pub fn set_event_max(&mut self, node: u64, n: u64) -> Result<()> {
        let m = self.map.entry(node).or_default();
        if m.event_max.is_some_and(|x| x >= n) {
            return Ok(());
        }
        m.event_max = Some(n);
        self.save()
    }

    /// Retient le profil du nœud s'il a changé.
    ///
    /// # Errors
    /// Écriture impossible.
    pub fn set_profile(&mut self, node: u64, profile: Json) -> Result<()> {
        let m = self.map.entry(node).or_default();
        if m.profile.as_ref() == Some(&profile) {
            return Ok(());
        }
        m.profile = Some(profile);
        self.save()
    }

    /// Oublie un nœud retiré.
    ///
    /// # Errors
    /// Écriture impossible.
    pub fn remove(&mut self, node: u64) -> Result<()> {
        if self.map.remove(&node).is_none() {
            return Ok(());
        }
        self.save()
    }

    fn save(&self) -> Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.map)?).with_context(|| format!("écriture {}", tmp.display()))?;
        std::fs::rename(&tmp, &self.path).with_context(|| format!("renommage {}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn memos_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("matter-gw-nodecache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dossier");
        let path = dir.join("nodes.json");
        let _ = std::fs::remove_file(&path);
        let mut c = NodeCache::load(&path).expect("vide");
        assert_eq!(c.event_max(5), None);
        c.set_event_max(5, 40).expect("écrit");
        c.set_event_max(5, 12).expect("plus petit : ignoré");
        c.set_profile(5, json!({ "kinds": ["switch"] })).expect("écrit");
        c.set_event_max(7, 3).expect("écrit");
        c.remove(7).expect("retiré");
        let c = NodeCache::load(&path).expect("relu");
        assert_eq!(c.event_max(5), Some(40));
        assert_eq!(c.profile(5), Some(&json!({ "kinds": ["switch"] })));
        assert_eq!(c.event_max(7), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
