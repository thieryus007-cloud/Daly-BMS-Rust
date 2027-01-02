//! Contrats du socle commun de supervision (`docs/contrats-socle.md`).
//!
//! Formats partagés par les services du Pi5, sans dépendance à aucun d'eux :
//! - [`registre`] : registre des points (identifiant, unité, lieu, étiquettes, source,
//!   fraîcheur attendue, propriétaire en écriture) ;
//! - [`qualite`] : qualité d'une valeur (mesurée, estimée, prévue, périmée, absente) ;
//! - [`arbitrage`] : propositions de commande par niveau de priorité et proposition retenue ;
//! - [`evenement`] : événements communs, dont les alarmes (cycle de vie ISA-18.2) et les
//!   changements ;
//! - [`trace`] : chaîne d'une décision, de ses entrées à la relecture de l'appareil ;
//! - [`processus`] : consommation des processus du Pi5 entre deux relevés ;
//! - [`interface`] : jetons de conception et barre de navigation communs (phase 7) ;
//! - [`origine`] et [`diff`] : auteur et contenu lisibles d'un changement.
//!
//! Les types sont la source de vérité. Les schémas JSON de `schemas/` en sont générés
//! ([`schemas::tous`]) ; les tests vérifient qu'ils sont à jour et que les exemples de
//! `exemples/` respectent les contrats.
//!
//! Horodatages : millisecondes Unix (UTC), comme le contrat `…/decision/<appareil>` de
//! home-rules. Les consommateurs ignorent les champs qu'ils ne connaissent pas ; un
//! changement incompatible change le numéro de version du champ `schema`.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod arbitrage;
pub mod diff;
pub mod evenement;
pub mod ident;
pub mod interface;
pub mod navigateur;
pub mod origine;
pub mod processus;
pub mod qualite;
pub mod registre;
pub mod schemas;
pub mod trace;

/// Services du Pi5 qui produisent ou consomment les contrats. Ajouter un service ne change
/// pas la version des contrats (les consommateurs TypeScript traitent un nom inconnu comme
/// « autre »).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Service {
    DalyBmsServer,
    EnergyManager,
    HomeRules,
    MatterGateway,
    BleGateway,
    /// Firmware des passerelles Toshiba (ESP32).
    ToshibaSuzumiRs,
    Planificateur,
    SantuarioMcp,
    /// Collecteur d'événements du socle.
    Collecteur,
    /// Scripts de déploiement et d'OTA.
    Deploiement,
    /// Cerbo GX (Venus OS) : SmartShunt, MultiPlus, MPPT.
    Venus,
    /// Prises Tasmota.
    Tasmota,
}

/// Un écart à un contrat : où (chemin dans le document) et quoi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probleme {
    pub chemin: String,
    pub message: String,
}

impl Probleme {
    pub fn new(chemin: impl Into<String>, message: impl Into<String>) -> Self {
        Self { chemin: chemin.into(), message: message.into() }
    }
}

impl fmt::Display for Probleme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} : {}", self.chemin, self.message)
    }
}

/// Vérifie le champ `schema` d'un document.
pub(crate) fn verifier_schema(attendu: &str, lu: &str, problemes: &mut Vec<Probleme>) {
    if lu != attendu {
        problemes.push(Probleme::new("schema", format!("« {lu} » au lieu de « {attendu} »")));
    }
}

pub(crate) fn est_faux(b: &bool) -> bool {
    !*b
}
