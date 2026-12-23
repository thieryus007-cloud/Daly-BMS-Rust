//! Arbitrage des commandes.
//!
//! Plusieurs auteurs proposent une valeur pour un même appareil ; chaque proposition a un
//! niveau de priorité (inspiré du tableau de priorités d'écriture BACnet). La proposition
//! retenue est la plus forte parmi celles qui sont actives et non échues. Une proposition
//! en observation est montrée et comparée, jamais retenue : `retenue_si_actif` dit ce qui
//! serait appliqué si elle l'était, et `ecart` signale une différence (critère de parité
//! déjà utilisé pour la reprise des règles d'`energy-manager`).
//!
//! Le propriétaire de l'appareil (registre, `commande.proprietaire`) reste seul à écrire :
//! `energy-manager` pour le chauffe-eau LG et les Shorai, home-rules pour Matter. Il publie
//! l'arbitrage, retenu, sur `santuario/socle/arbitrage/<appareil>`.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{ident, verifier_schema, Probleme};

pub const SCHEMA: &str = "socle.arbitrage/1";

/// Nombre de périodes de republication sans nouvelle décision au-delà duquel une décision
/// de home-rules est échue (3 × 60 s).
pub const PERIODES_AVANT_ECHEANCE: i64 = 3;

/// Niveau de priorité, du plus fort au plus faible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Niveau {
    /// Gardes de sûreté d'`energy-manager` (coupure rapide sur décharge, verrou, DVCC).
    Surete,
    /// Commande de l'utilisateur (mode manuel, application, page).
    Manuel,
    /// Délestage d'`energy-manager` (budget de puissance, démarrages échelonnés).
    Delestage,
    /// Décision d'un automatisme de home-rules (`…/decision/<appareil>`).
    Automatisme,
    /// Proposition directe du planificateur.
    Plan,
    /// Règles intégrées d'`energy-manager` (comportement actuel).
    Regles,
    /// Valeur de repli fixe, choisie par l'utilisateur.
    Defaut,
}

impl Niveau {
    /// Rang de 1 (le plus fort) à 7.
    pub fn rang(self) -> u8 {
        self as u8 + 1
    }
}

/// Une proposition de valeur pour un appareil.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Proposition {
    pub niveau: Niveau,
    /// Auteur : service (`energy-manager`) ou automatisme (`home-rules:shorai-31-programme`).
    pub auteur: String,
    /// Valeur proposée (chauffe-eau : `"HEAT_PUMP"` ; Shorai : objet de réglages).
    pub valeur: serde_json::Value,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub raison: String,
    /// Instant de la proposition (ms Unix).
    pub ts: i64,
    /// Échéance (ms Unix) ; absente : sans échéance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_ts: Option<i64>,
    /// Montrée et comparée, jamais retenue.
    #[serde(default, skip_serializing_if = "crate::est_faux")]
    pub observation: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
}

impl Proposition {
    fn echue(&self, maintenant: i64) -> bool {
        self.expire_ts.is_some_and(|e| e <= maintenant)
    }
}

/// État de l'arbitrage d'un appareil.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Arbitrage {
    /// Toujours `socle.arbitrage/1`.
    pub schema: String,
    /// Objet du catalogue (`toshiba:Shorai-31`).
    pub appareil: String,
    /// Instant du calcul (ms Unix).
    pub ts: i64,
    /// Propositions non échues, de la plus forte à la plus faible (puis la plus récente).
    pub propositions: Vec<Proposition>,
    /// Proposition appliquée : la plus forte parmi les actives.
    pub retenue: Option<Proposition>,
    /// Celle qui serait appliquée si les propositions en observation étaient actives.
    pub retenue_si_actif: Option<Proposition>,
    /// `retenue` et `retenue_si_actif` diffèrent par leur valeur.
    pub ecart: bool,
    /// Niveaux tenus en même temps par plusieurs auteurs actifs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflits: Vec<Niveau>,
}

impl Arbitrage {
    /// Calcule l'arbitrage à l'instant `maintenant` : écarte les propositions échues, trie,
    /// retient la plus forte active (la plus récente à niveau égal).
    pub fn calculer(appareil: &str, propositions: Vec<Proposition>, maintenant: i64) -> Self {
        let mut props: Vec<Proposition> = propositions.into_iter().filter(|p| !p.echue(maintenant)).collect();
        props.sort_by(|a, b| a.niveau.cmp(&b.niveau).then(b.ts.cmp(&a.ts)));
        let retenue = props.iter().find(|p| !p.observation).cloned();
        let retenue_si_actif = props.first().cloned();
        let ecart = retenue.as_ref().map(|p| &p.valeur) != retenue_si_actif.as_ref().map(|p| &p.valeur);
        let mut conflits = Vec::new();
        let mut niveaux: Vec<Niveau> = props.iter().filter(|p| !p.observation).map(|p| p.niveau).collect();
        niveaux.dedup();
        for n in niveaux {
            let auteurs: BTreeSet<&str> =
                props.iter().filter(|p| !p.observation && p.niveau == n).map(|p| p.auteur.as_str()).collect();
            if auteurs.len() > 1 {
                conflits.push(n);
            }
        }
        Self { schema: SCHEMA.into(), appareil: appareil.into(), ts: maintenant, propositions: props, retenue, retenue_si_actif, ecart, conflits }
    }

    pub fn valider(&self) -> Vec<Probleme> {
        let mut p = Vec::new();
        verifier_schema(SCHEMA, &self.schema, &mut p);
        if !ident::objet_valide(&self.appareil) {
            p.push(Probleme::new("appareil", format!("« {} » invalide", self.appareil)));
        }
        for (i, prop) in self.propositions.iter().enumerate() {
            let chemin = format!("propositions[{i}]");
            if prop.auteur.trim().is_empty() {
                p.push(Probleme::new(&chemin, "auteur vide"));
            }
            if prop.echue(self.ts) {
                p.push(Probleme::new(&chemin, "proposition échue"));
            }
            if let Some(t) = &prop.trace_id {
                if !ident::trace_valide(t) {
                    p.push(Probleme::new(&chemin, format!("trace_id « {t} » invalide")));
                }
            }
        }
        let recalcule = Self::calculer(&self.appareil, self.propositions.clone(), self.ts);
        if recalcule != *self {
            p.push(Probleme::new("retenue", "ne correspond pas au calcul (ordre, retenue, écart ou conflits)"));
        }
        p
    }
}

/// Décision publiée par home-rules sur `santuario/home-rules/decision/<appareil>` (contrat
/// en service, `docs/TRANSITION-home-rules.md` § 5, bloc `Decision`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DecisionHomeRules {
    pub appareil: String,
    pub valeur: serde_json::Value,
    pub raison: String,
    /// Identifiant de l'automatisme.
    pub automatisme: String,
    /// État de l'automatisme : `observation` ou `actif`.
    pub etat: String,
    /// ms Unix.
    pub ts: i64,
    /// Période de republication (60 s).
    pub periode_s: u32,
    /// Ajout prévu par le socle (facultatif).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
}

impl DecisionHomeRules {
    /// Proposition de niveau `automatisme` ; échue après [`PERIODES_AVANT_ECHEANCE`]
    /// périodes ; en observation tant que l'automatisme n'est pas `actif`.
    pub fn en_proposition(&self) -> Proposition {
        Proposition {
            niveau: Niveau::Automatisme,
            auteur: format!("home-rules:{}", self.automatisme),
            valeur: self.valeur.clone(),
            raison: self.raison.clone(),
            ts: self.ts,
            expire_ts: Some(self.ts + PERIODES_AVANT_ECHEANCE * i64::from(self.periode_s) * 1000),
            observation: self.etat != "actif",
            trace_id: self.trace_id.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn prop(niveau: Niveau, auteur: &str, valeur: serde_json::Value, ts: i64, observation: bool) -> Proposition {
        Proposition { niveau, auteur: auteur.into(), valeur, raison: String::new(), ts, expire_ts: None, observation, trace_id: None }
    }

    #[test]
    fn la_plus_forte_active_est_retenue() {
        let a = Arbitrage::calculer(
            "lg:chauffe-eau",
            vec![
                prop(Niveau::Regles, "energy-manager", json!("HEAT_PUMP"), 10, false),
                prop(Niveau::Surete, "energy-manager", json!("VACATION"), 5, false),
                prop(Niveau::Automatisme, "home-rules:chauffe-eau", json!("TURBO"), 12, false),
            ],
            20,
        );
        assert_eq!(a.retenue.unwrap().valeur, json!("VACATION"));
        assert!(!a.ecart);
        assert!(a.conflits.is_empty());
        assert_eq!(a.propositions.iter().map(|p| p.niveau.rang()).collect::<Vec<_>>(), vec![1, 4, 6]);
    }

    #[test]
    fn observation_montree_jamais_retenue() {
        let a = Arbitrage::calculer(
            "lg:chauffe-eau",
            vec![
                prop(Niveau::Regles, "energy-manager", json!("HEAT_PUMP"), 10, false),
                prop(Niveau::Automatisme, "home-rules:chauffe-eau", json!("TURBO"), 12, true),
            ],
            20,
        );
        assert_eq!(a.retenue.as_ref().unwrap().valeur, json!("HEAT_PUMP"));
        assert_eq!(a.retenue_si_actif.as_ref().unwrap().valeur, json!("TURBO"));
        assert!(a.ecart);
    }

    #[test]
    fn echue_ignoree_et_conflit_signale() {
        let mut vieille = prop(Niveau::Automatisme, "home-rules:a", json!("TURBO"), 1, false);
        vieille.expire_ts = Some(15);
        let a = Arbitrage::calculer(
            "lg:chauffe-eau",
            vec![
                vieille,
                prop(Niveau::Manuel, "utilisateur", json!("HEAT_PUMP"), 10, false),
                prop(Niveau::Manuel, "page-toshiba", json!("VACATION"), 12, false),
            ],
            20,
        );
        assert_eq!(a.propositions.len(), 2);
        assert_eq!(a.retenue.unwrap().valeur, json!("VACATION"), "la plus récente à niveau égal");
        assert_eq!(a.conflits, vec![Niveau::Manuel]);
    }

    #[test]
    fn decision_home_rules() {
        let d: DecisionHomeRules = serde_json::from_value(json!({
            "appareil": "toshiba:Shorai-31", "valeur": {"action": "on", "target_temp": 19},
            "raison": "créneau", "automatisme": "shorai-31-programme", "etat": "observation",
            "ts": 1000, "periode_s": 60
        }))
        .unwrap();
        let p = d.en_proposition();
        assert_eq!(p.niveau, Niveau::Automatisme);
        assert_eq!(p.auteur, "home-rules:shorai-31-programme");
        assert_eq!(p.expire_ts, Some(181_000));
        assert!(p.observation);
        assert!(Arbitrage::calculer("toshiba:Shorai-31", vec![p], 181_000).propositions.is_empty());
    }
}
