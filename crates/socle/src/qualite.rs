//! Qualité d'une valeur.
//!
//! Une valeur porte toujours sa qualité : un écran ou une règle sait si elle vient d'une
//! mesure fraîche, d'un calcul, d'une prévision, si elle est figée depuis trop longtemps, ou
//! si elle n'a jamais été reçue. Une valeur absente vaut `null`, jamais zéro.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{ident, verifier_schema, Probleme};

pub const SCHEMA_VALEURS: &str = "socle.valeurs/1";

/// Origine d'un point, déclarée dans le registre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Nature {
    /// Lue sur un appareil ou un capteur.
    Mesure,
    /// Calculée à partir d'autres valeurs (moyenne glissante, somme, modèle).
    Calcul,
    /// Prévue (planificateur, météo).
    Prevision,
}

/// Qualité d'une valeur à un instant donné.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Qualite {
    /// Mesure plus récente que la fraîcheur attendue.
    Mesuree,
    /// Valeur calculée, à jour.
    Estimee,
    /// Valeur prévue, à jour.
    Prevue,
    /// Dernière valeur connue, plus vieille que la fraîcheur attendue (affichée hachurée).
    Perimee,
    /// Jamais reçue, ou source indisponible : `valeur` vaut `null`.
    Absente,
}

/// Qualité d'une valeur d'après sa nature, son âge (`None` : jamais reçue) et la fraîcheur
/// attendue. Un âge négatif (horloges décalées) compte pour zéro.
pub fn qualifier(nature: Nature, age_s: Option<f64>, fraicheur_s: u32) -> Qualite {
    match age_s {
        None => Qualite::Absente,
        Some(age) if age.max(0.0) > f64::from(fraicheur_s) => Qualite::Perimee,
        Some(_) => match nature {
            Nature::Mesure => Qualite::Mesuree,
            Nature::Calcul => Qualite::Estimee,
            Nature::Prevision => Qualite::Prevue,
        },
    }
}

/// Valeur d'un point avec sa qualité (réponses d'API, outils MCP, écrans).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Valeur {
    /// Identifiant du point (`victron:smartshunt/soc_pct`).
    pub point: String,
    /// Valeur, telle que publiée par la passerelle ; `null` si absente.
    pub valeur: Option<serde_json::Value>,
    /// Horodatage de la valeur (ms Unix) ; absent si la valeur n'a jamais été reçue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
    /// Âge de la valeur au moment de la réponse (s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_s: Option<f64>,
    pub qualite: Qualite,
}

impl Valeur {
    pub fn valider(&self, chemin: &str, problemes: &mut Vec<Probleme>) {
        if !ident::point_valide(&self.point) {
            problemes.push(Probleme::new(format!("{chemin}.point"), format!("identifiant « {} » invalide", self.point)));
        }
        let absente = self.qualite == Qualite::Absente;
        if absente {
            if self.valeur.is_some() || self.ts.is_some() || self.age_s.is_some() {
                problemes.push(Probleme::new(chemin, "valeur absente : valeur null, sans ts ni age_s"));
            }
        } else {
            if self.valeur.is_none() {
                problemes.push(Probleme::new(chemin, "valeur null : la qualité doit être « absente »"));
            }
            if self.ts.is_none() || self.age_s.is_none_or(|a| a < 0.0) {
                problemes.push(Probleme::new(chemin, "ts et age_s (≥ 0) attendus pour une valeur présente"));
            }
        }
    }
}

/// Relevé de valeurs (`GET /api/v1/socle/valeurs`, outil MCP `lire_point`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReleveValeurs {
    /// Toujours `socle.valeurs/1`.
    pub schema: String,
    /// Instant du relevé (ms Unix).
    pub ts: i64,
    pub valeurs: Vec<Valeur>,
}

impl ReleveValeurs {
    pub fn valider(&self) -> Vec<Probleme> {
        let mut p = Vec::new();
        verifier_schema(SCHEMA_VALEURS, &self.schema, &mut p);
        for (i, v) in self.valeurs.iter().enumerate() {
            v.valider(&format!("valeurs[{i}]"), &mut p);
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualification() {
        assert_eq!(qualifier(Nature::Mesure, Some(3.0), 30), Qualite::Mesuree);
        assert_eq!(qualifier(Nature::Calcul, Some(3.0), 30), Qualite::Estimee);
        assert_eq!(qualifier(Nature::Prevision, Some(600.0), 1800), Qualite::Prevue);
        assert_eq!(qualifier(Nature::Mesure, Some(31.0), 30), Qualite::Perimee);
        assert_eq!(qualifier(Nature::Prevision, Some(4000.0), 1800), Qualite::Perimee);
        assert_eq!(qualifier(Nature::Mesure, Some(-2.0), 30), Qualite::Mesuree);
        assert_eq!(qualifier(Nature::Mesure, None, 30), Qualite::Absente);
    }

    #[test]
    fn absente_vaut_null() {
        let mut p = Vec::new();
        Valeur { point: "matter:4/on".into(), valeur: Some(false.into()), ts: None, age_s: None, qualite: Qualite::Absente }
            .valider("v", &mut p);
        assert_eq!(p.len(), 1);
        let mut p = Vec::new();
        Valeur { point: "matter:4/on".into(), valeur: None, ts: Some(1), age_s: Some(1.0), qualite: Qualite::Mesuree }
            .valider("v", &mut p);
        assert_eq!(p.len(), 1);
    }
}
