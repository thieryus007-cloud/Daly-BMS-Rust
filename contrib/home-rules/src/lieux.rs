//! Lieux de la maison, sur le modèle de Home Assistant : des étages, des zones (pièces ou
//! espaces extérieurs, rattachées ou non à un étage), l'affectation de chaque appareil (objet)
//! à une zone et le nom choisi pour un appareil. Fichier `lieux.json` du dossier de données,
//! modifié par l'éditeur (fiche d'un appareil, onglet Lieux) ou à la main.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Lieux {
    #[serde(default)]
    pub etages: Vec<Etage>,
    #[serde(default)]
    pub zones: Vec<Zone>,
    /// Objet (`matter:2`) → identifiant de zone.
    #[serde(default)]
    pub affectations: BTreeMap<String, String>,
    /// Objet → nom choisi, à la place de celui de sa passerelle (Matter, configuration).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub noms: BTreeMap<String, String>,
    /// Prises non essentielles (`matter:22`…) : délestage et marche sur surplus solaire
    /// (pré-liste des besoins). Case « Non essentielle » de la fiche d'une prise.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub non_essentiels: BTreeSet<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Etage {
    pub id: String,
    pub nom: String,
    /// Ordre d'affichage (0 = rez-de-chaussée, négatif = sous-sol).
    #[serde(default)]
    pub niveau: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub id: String,
    pub nom: String,
    /// `piece` ou `exterieur`.
    #[serde(default = "piece")]
    pub genre: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icone: Option<String>,
}

fn piece() -> String {
    "piece".into()
}

fn id_valide(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

impl Lieux {
    pub fn valider(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for e in &self.etages {
            if !id_valide(&e.id) {
                return Err(format!("identifiant d'étage invalide : « {} » (a-z, 0-9, - et _)", e.id));
            }
            if !ids.insert(e.id.as_str()) {
                return Err(format!("identifiant en double : « {} »", e.id));
            }
        }
        let etages: BTreeSet<&str> = self.etages.iter().map(|e| e.id.as_str()).collect();
        for z in &self.zones {
            if !id_valide(&z.id) {
                return Err(format!("identifiant de zone invalide : « {} » (a-z, 0-9, - et _)", z.id));
            }
            if !ids.insert(z.id.as_str()) {
                return Err(format!("identifiant en double : « {} »", z.id));
            }
            if z.genre != "piece" && z.genre != "exterieur" {
                return Err(format!("zone « {} » : genre « {} » (piece ou exterieur)", z.id, z.genre));
            }
            if let Some(e) = &z.etage {
                if !etages.contains(e.as_str()) {
                    return Err(format!("zone « {} » : étage inconnu « {e} »", z.id));
                }
            }
        }
        for (objet, zone) in &self.affectations {
            if !self.zones.iter().any(|z| &z.id == zone) {
                return Err(format!("objet « {objet} » : zone inconnue « {zone} »"));
            }
        }
        if let Some(o) = self.non_essentiels.iter().find(|o| o.is_empty() || o.len() > 128 || o.trim() != o.as_str()) {
            return Err(format!("prise non essentielle « {o} » : identifiant invalide"));
        }
        for (objet, nom) in &self.noms {
            let n = nom.trim();
            if n.is_empty() || n.chars().count() > 80 || n != nom {
                return Err(format!("appareil « {objet} » : nom « {nom} » (1 à 80 caractères, sans espace au bord)"));
            }
        }
        Ok(())
    }

    pub fn non_essentiel(&self, objet: &str) -> bool {
        self.non_essentiels.contains(objet)
    }

    /// Nom choisi pour un appareil, s'il y en a un.
    pub fn nom_de(&self, objet: &str) -> Option<&str> {
        self.noms.get(objet).map(String::as_str)
    }

    /// Zone et étage d'un objet.
    pub fn lieu_de(&self, objet: &str) -> (Option<&str>, Option<&str>) {
        let Some(zid) = self.affectations.get(objet) else { return (None, None) };
        let etage = self.zones.iter().find(|z| &z.id == zid).and_then(|z| z.etage.as_deref());
        (Some(zid.as_str()), etage)
    }

    /// L'objet est-il dans cette zone, ou dans une zone de cet étage ?
    pub fn contient(&self, zone_ou_etage: &str, objet: &str) -> bool {
        let (zone, etage) = self.lieu_de(objet);
        zone == Some(zone_ou_etage) || etage == Some(zone_ou_etage)
    }

    pub fn existe(&self, id: &str) -> bool {
        self.etages.iter().any(|e| e.id == id) || self.zones.iter().any(|z| z.id == id)
    }

    pub fn lire(chemin: &Path) -> anyhow::Result<Self> {
        if !chemin.exists() {
            return Ok(Self::default());
        }
        let l: Self = serde_json::from_slice(&std::fs::read(chemin)?)?;
        l.valider().map_err(anyhow::Error::msg)?;
        Ok(l)
    }

    pub fn ecrire(&self, chemin: &Path) -> anyhow::Result<()> {
        crate::automatisme::ecrire_atomique(chemin, &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exemple() -> Lieux {
        serde_json::from_str(
            r#"{"etages":[{"id":"etage-1","nom":"Étage 1","niveau":1}],
                "zones":[{"id":"cuisine-1","nom":"Cuisine","etage":"etage-1"},
                         {"id":"jardin","nom":"Jardin","genre":"exterieur"}],
                "affectations":{"matter:19":"cuisine-1"}}"#,
        )
        .unwrap()
    }

    #[test]
    fn lieu_et_appartenance() {
        let l = exemple();
        assert_eq!(l.valider(), Ok(()));
        assert_eq!(l.lieu_de("matter:19"), (Some("cuisine-1"), Some("etage-1")));
        assert!(l.contient("etage-1", "matter:19"));
        assert!(l.contient("cuisine-1", "matter:19"));
        assert!(!l.contient("jardin", "matter:19"));
        assert_eq!(l.lieu_de("matter:2"), (None, None));
        assert_eq!(l.nom_de("matter:19"), None);
    }

    #[test]
    fn noms_choisis() {
        let mut l = exemple();
        l.noms.insert("matter:19".into(), "Lampe de la cuisine".into());
        assert_eq!(l.valider(), Ok(()));
        assert_eq!(l.nom_de("matter:19"), Some("Lampe de la cuisine"));
        // Écrit seulement s'il y en a : un fichier sans noms reste tel quel.
        assert!(serde_json::to_string(&exemple()).unwrap().find("noms").is_none());
        for mauvais in ["", " Lampe", &"x".repeat(81)] {
            let mut l = exemple();
            l.noms.insert("matter:19".into(), mauvais.to_string());
            assert!(l.valider().is_err(), "{mauvais:?}");
        }
    }

    #[test]
    fn refus() {
        let mut l = exemple();
        l.affectations.insert("matter:2".into(), "inconnue".into());
        assert!(l.valider().is_err());
        let mut l = exemple();
        l.zones[0].etage = Some("etage-9".into());
        assert!(l.valider().is_err());
        let mut l = exemple();
        l.zones[1].id = "Jardin".into();
        assert!(l.valider().is_err());
    }
}
