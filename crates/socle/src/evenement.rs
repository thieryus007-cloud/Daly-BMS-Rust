//! Événements communs.
//!
//! Chaque service publie ses événements sur `santuario/socle/evenements/<service>` (QoS 1,
//! non retenus) ; le collecteur les enregistre. Les journaux existants (home-rules,
//! alertes, `energy-manager`) restent en place : ils sont convertis, pas remplacés.
//!
//! Deux familles portent un contenu typé :
//! - les alarmes (`alarme_*`), avec l'état ISA-18.2 de l'alarme après l'événement ;
//! - les changements (`changement`), avec l'auteur, les versions, le diff et le retour.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{ident, verifier_schema, Probleme, Service};

pub const SCHEMA: &str = "socle.evenement/1";

/// Taille maximale d'un diff joint à un changement (octets).
pub const DIFF_MAX: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TypeEvenement {
    /// Une règle ou un automatisme a décidé une valeur pour un appareil.
    Decision,
    /// Une commande est partie vers l'appareil.
    Commande,
    /// L'appareil a été relu après une commande (`donnees.conforme`).
    Relecture,
    AlarmeDeclenchee,
    AlarmeResolue,
    AlarmeAcquittee,
    AlarmeEnSommeil,
    /// Fin de mise en sommeil ; la règle est réévaluée aussitôt.
    AlarmeReveil,
    Changement,
    /// Appareil ou service devenu disponible ou indisponible (`donnees.disponible`).
    Disponibilite,
    Note,
}

impl TypeEvenement {
    pub fn est_alarme(self) -> bool {
        matches!(
            self,
            Self::AlarmeDeclenchee | Self::AlarmeResolue | Self::AlarmeAcquittee | Self::AlarmeEnSommeil | Self::AlarmeReveil
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Severite {
    Info,
    Avertissement,
    Alarme,
    Critique,
}

impl Severite {
    /// Sévérité d'une alerte de l'AlertEngine (`warning`, `critical`).
    pub fn depuis_alerte(s: &str) -> Self {
        match s {
            "critical" => Self::Critique,
            "warning" => Self::Avertissement,
            _ => Self::Info,
        }
    }
}

/// Étape d'une trace de décision, dans l'ordre de la chaîne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Etape {
    Entrees,
    Regle,
    Decision,
    Arbitrage,
    Commande,
    Relecture,
    Effet,
}

/// Rattachement d'un événement à une trace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RefTrace {
    pub id: String,
    pub etape: Etape,
}

/// État d'une alarme (ISA-18.2, sans l'état « hors service » : une maintenance est une
/// mise en sommeil avec un motif).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EtatAlarme {
    Normale,
    ActiveNonAcquittee,
    ActiveAcquittee,
    /// Revenue à la normale sans avoir été acquittée.
    RevenueNonAcquittee,
    EnSommeil,
}

impl EtatAlarme {
    pub const TOUS: [EtatAlarme; 5] =
        [Self::Normale, Self::ActiveNonAcquittee, Self::ActiveAcquittee, Self::RevenueNonAcquittee, Self::EnSommeil];

    /// État après un événement d'alarme ; `None` si l'événement n'a pas de sens dans cet
    /// état (acquitter une alarme normale, réveiller une alarme qui ne dort pas).
    pub fn apres(self, evenement: TypeEvenement) -> Option<Self> {
        use EtatAlarme::*;
        use TypeEvenement::*;
        match (self, evenement) {
            (EnSommeil, AlarmeReveil) => Some(Normale),
            (EnSommeil, AlarmeDeclenchee | AlarmeResolue | AlarmeAcquittee | AlarmeEnSommeil) => Some(EnSommeil),
            (_, AlarmeEnSommeil) => Some(EnSommeil),
            (Normale, AlarmeDeclenchee) => Some(ActiveNonAcquittee),
            (Normale, AlarmeResolue) => Some(Normale),
            (ActiveNonAcquittee, AlarmeDeclenchee) => Some(ActiveNonAcquittee),
            (ActiveNonAcquittee, AlarmeAcquittee) => Some(ActiveAcquittee),
            (ActiveNonAcquittee, AlarmeResolue) => Some(RevenueNonAcquittee),
            (ActiveAcquittee, AlarmeDeclenchee) => Some(ActiveAcquittee),
            (ActiveAcquittee, AlarmeResolue) => Some(Normale),
            (RevenueNonAcquittee, AlarmeAcquittee) => Some(Normale),
            (RevenueNonAcquittee, AlarmeDeclenchee) => Some(ActiveNonAcquittee),
            (RevenueNonAcquittee, AlarmeResolue) => Some(RevenueNonAcquittee),
            _ => None,
        }
    }

    /// États possibles juste après un événement d'alarme.
    pub fn possibles_apres(evenement: TypeEvenement) -> Vec<Self> {
        let mut v: Vec<Self> = Self::TOUS.iter().filter_map(|e| e.apres(evenement)).collect();
        v.dedup();
        v
    }
}

/// Contenu d'un événement d'alarme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Alarme {
    /// Identifiant de la règle (AlertEngine).
    pub regle: String,
    /// Instance (étiquettes de la série, adresse du BMS) ; vide si la règle n'en a qu'une.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instance: String,
    /// État après l'événement.
    pub etat: EtatAlarme,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valeur: Option<f64>,
    /// Fin de la mise en sommeil (ms Unix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sommeil_jusqu_ts: Option<i64>,
    /// Motif (acquittement, mise en sommeil).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub motif: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DomaineChangement {
    Automatisme,
    RegleAlerte,
    Configuration,
    Firmware,
    Deploiement,
    Lieux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Auteur {
    Utilisateur,
    /// Assistant IA (serveur MCP, assistant intégré) : brouillons seulement.
    Ia,
    Deploiement,
    Service,
}

/// État d'un automatisme ou d'une règle après un changement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EtatRegle {
    Inactif,
    Observation,
    Actif,
}

/// Contenu d'un événement de changement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Changement {
    pub domaine: DomaineChangement,
    /// Ce qui change : identifiant d'automatisme, service, unité (`Shorai-33`).
    pub cible: String,
    pub auteur: Auteur,
    /// Précision sur l'auteur : modèle IA (`claude-opus-5-5`), script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub par: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_avant: Option<String>,
    pub version_apres: String,
    pub resume: String,
    /// État après le changement (automatisme, règle d'alerte).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etat_apres: Option<EtatRegle>,
    /// Diff lisible, au plus [`DIFF_MAX`] octets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    /// Comment revenir en arrière.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retour: Option<String>,
}

impl Changement {
    fn valider(&self, problemes: &mut Vec<Probleme>) {
        let mut pb = |m: &str| problemes.push(Probleme::new("changement", m));
        if self.cible.trim().is_empty() {
            pb("cible vide");
        }
        if self.version_apres.trim().is_empty() {
            pb("version_apres vide");
        }
        if self.resume.trim().is_empty() {
            pb("résumé vide");
        }
        if self.diff.as_ref().is_some_and(|d| d.len() > DIFF_MAX) {
            pb("diff trop long");
        }
        if self.auteur == Auteur::Ia {
            if self.par.is_none() {
                pb("changement par une IA sans le modèle (par)");
            }
            if self.etat_apres == Some(EtatRegle::Actif) {
                pb("une IA ne crée que des brouillons : activation refusée");
            }
            if matches!(self.domaine, DomaineChangement::Firmware | DomaineChangement::Deploiement | DomaineChangement::Configuration) {
                pb("une IA ne touche ni au firmware, ni au déploiement, ni à la configuration");
            }
        }
        if matches!(self.domaine, DomaineChangement::Automatisme | DomaineChangement::RegleAlerte) && self.etat_apres.is_none() {
            pb("état après le changement attendu pour un automatisme ou une règle d'alerte");
        }
    }
}

/// Un événement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Evenement {
    /// Toujours `socle.evenement/1`.
    pub schema: String,
    /// Unique pour le service (`em-1798045560000-1`).
    pub id: String,
    /// ms Unix.
    pub ts: i64,
    pub source: Service,
    #[serde(rename = "type")]
    pub type_evenement: TypeEvenement,
    pub severite: Severite,
    /// Objet concerné (`toshiba:Shorai-31`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appareil: Option<String>,
    /// Point concerné (`toshiba:Shorai-31/target_temp`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<String>,
    /// Texte lisible, en français.
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<RefTrace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alarme: Option<Alarme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changement: Option<Changement>,
    /// Données libres (objet JSON).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub donnees: Option<serde_json::Value>,
}

impl Evenement {
    pub fn valider(&self) -> Vec<Probleme> {
        let mut p = Vec::new();
        verifier_schema(SCHEMA, &self.schema, &mut p);
        if !ident::evenement_valide(&self.id) {
            p.push(Probleme::new("id", format!("« {} » invalide", self.id)));
        }
        if self.ts <= 0 {
            p.push(Probleme::new("ts", "horodatage attendu"));
        }
        if self.message.trim().is_empty() || self.message.chars().count() > 2000 {
            p.push(Probleme::new("message", "1 à 2000 caractères"));
        }
        if let Some(a) = &self.appareil {
            if !ident::objet_valide(a) {
                p.push(Probleme::new("appareil", format!("« {a} » invalide")));
            }
        }
        if let Some(pt) = &self.point {
            match ident::decouper_point(pt) {
                None => p.push(Probleme::new("point", format!("« {pt} » invalide"))),
                Some((objet, _)) if self.appareil.as_deref().is_some_and(|a| a != objet) => {
                    p.push(Probleme::new("point", "n'appartient pas à l'appareil"))
                }
                Some(_) => {}
            }
        }
        if let Some(t) = &self.trace {
            if !ident::trace_valide(&t.id) {
                p.push(Probleme::new("trace.id", format!("« {} » invalide", t.id)));
            }
        }
        let t = self.type_evenement;
        if matches!(t, TypeEvenement::Decision | TypeEvenement::Commande | TypeEvenement::Relecture) && self.appareil.is_none() {
            p.push(Probleme::new("appareil", "attendu pour une décision, une commande ou une relecture"));
        }
        match (t.est_alarme(), &self.alarme) {
            (true, None) => p.push(Probleme::new("alarme", "contenu d'alarme attendu")),
            (false, Some(_)) => p.push(Probleme::new("alarme", "contenu d'alarme pour un événement qui n'en est pas une")),
            (true, Some(a)) => {
                if a.regle.trim().is_empty() {
                    p.push(Probleme::new("alarme.regle", "vide"));
                }
                if !EtatAlarme::possibles_apres(t).contains(&a.etat) {
                    p.push(Probleme::new("alarme.etat", format!("{:?} impossible après {:?}", a.etat, t)));
                }
                if t == TypeEvenement::AlarmeEnSommeil && a.sommeil_jusqu_ts.is_none_or(|f| f <= self.ts) {
                    p.push(Probleme::new("alarme.sommeil_jusqu_ts", "fin de sommeil future attendue"));
                }
            }
            (false, None) => {}
        }
        match (t == TypeEvenement::Changement, &self.changement) {
            (true, None) => p.push(Probleme::new("changement", "contenu de changement attendu")),
            (false, Some(_)) => p.push(Probleme::new("changement", "contenu de changement pour un autre type")),
            (true, Some(c)) => c.valider(&mut p),
            (false, None) => {}
        }
        if self.donnees.as_ref().is_some_and(|d| !d.is_object()) {
            p.push(Probleme::new("donnees", "objet JSON attendu"));
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use EtatAlarme::*;
    use TypeEvenement::{AlarmeAcquittee, AlarmeDeclenchee, AlarmeEnSommeil, AlarmeResolue, AlarmeReveil, Decision};

    #[test]
    fn cycle_isa_18_2() {
        let mut e = Normale;
        for (evt, attendu) in [
            (AlarmeDeclenchee, ActiveNonAcquittee),
            (AlarmeResolue, RevenueNonAcquittee),
            (AlarmeDeclenchee, ActiveNonAcquittee),
            (AlarmeAcquittee, ActiveAcquittee),
            (AlarmeResolue, Normale),
            (AlarmeEnSommeil, EnSommeil),
            (AlarmeDeclenchee, EnSommeil),
            (AlarmeReveil, Normale),
        ] {
            e = e.apres(evt).unwrap();
            assert_eq!(e, attendu, "après {evt:?}");
        }
        assert_eq!(Normale.apres(AlarmeAcquittee), None);
        assert_eq!(ActiveAcquittee.apres(AlarmeReveil), None);
        assert_eq!(Normale.apres(Decision), None);
    }

    #[test]
    fn ia_sans_activation() {
        let c = Changement {
            domaine: DomaineChangement::Automatisme,
            cible: "lampe-salon".into(),
            auteur: Auteur::Ia,
            par: Some("claude-opus-5-5".into()),
            version_avant: None,
            version_apres: "1".into(),
            resume: "brouillon".into(),
            etat_apres: Some(EtatRegle::Actif),
            diff: None,
            retour: None,
        };
        let mut p = Vec::new();
        c.valider(&mut p);
        assert_eq!(p.len(), 1);
        assert!(p[0].message.contains("activation refusée"));
    }
}
