//! Schémas JSON des contrats, générés à partir des types (JSON Schema 2020-12).
//!
//! Fichiers `schemas/<nom>.schema.json` de la crate, pour les consommateurs hors Rust
//! (interface TypeScript, outils du serveur MCP). Régénération :
//! `SOCLE_ECRIRE_SCHEMAS=1 cargo test -p socle`.

use schemars::{schema_for, Schema};

use crate::arbitrage::{Arbitrage, DecisionHomeRules};
use crate::evenement::Evenement;
use crate::qualite::ReleveValeurs;
use crate::registre::Registre;
use crate::trace::Trace;

/// Tous les schémas, avec le nom de leur fichier (sans `.schema.json`).
pub fn tous() -> Vec<(&'static str, Schema)> {
    vec![
        ("registre", schema_for!(Registre)),
        ("valeurs", schema_for!(ReleveValeurs)),
        ("arbitrage", schema_for!(Arbitrage)),
        ("decision-home-rules", schema_for!(DecisionHomeRules)),
        ("evenement", schema_for!(Evenement)),
        ("trace", schema_for!(Trace)),
    ]
}

/// Texte d'un schéma tel qu'il est enregistré (JSON indenté, fin de ligne finale).
pub fn texte(schema: &Schema) -> String {
    let mut s = serde_json::to_string_pretty(schema).expect("schéma sérialisable");
    s.push('\n');
    s
}
