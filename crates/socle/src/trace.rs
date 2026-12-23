//! Trace de décision.
//!
//! Les événements qui portent le même `trace.id` forment la chaîne d'une décision :
//! entrées → règle → décision → arbitrage → commande → relecture → effet. Le premier
//! émetteur (la règle qui décide) crée l'identifiant ; les suivants le reprennent. La
//! relecture d'un appareil qui ne connaît pas les traces (firmware Toshiba) est rattachée
//! par le propriétaire de l'appareil, qui sait quelle commande il vient d'envoyer.
//!
//! L'analyse relève les anomalies visibles dans la chaîne : une commande jamais relue
//! (le cas de la consigne Shorai jusqu'au 23/12), une relecture non conforme.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::evenement::{Etape, Evenement, TypeEvenement};
use crate::{ident, verifier_schema, Probleme};

pub const SCHEMA: &str = "socle.trace/1";

/// Délai après une commande au-delà duquel l'absence de relecture est une anomalie (ms).
/// Le firmware Toshiba relit 0,5 s après l'écriture et relit les réglages toutes les 30 s.
pub const DELAI_RELECTURE_MS: i64 = 35_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Anomalie {
    /// Une commande n'a pas été relue dans le délai.
    RelectureAbsente,
    /// La relecture ne donne pas la valeur commandée (`donnees.conforme` = faux).
    RelectureNonConforme,
}

/// Une trace assemblée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Trace {
    /// Toujours `socle.trace/1`.
    pub schema: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appareil: Option<String>,
    pub debut_ts: i64,
    pub fin_ts: i64,
    /// Événements dans l'ordre (horodatage, puis étape).
    pub evenements: Vec<Evenement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anomalies: Vec<Anomalie>,
}

fn etape(e: &Evenement) -> Etape {
    e.trace.as_ref().map(|t| t.etape).unwrap_or(Etape::Effet)
}

/// Regroupe les événements par trace et relève les anomalies à l'instant `maintenant`.
/// Les événements sans trace sont ignorés.
pub fn assembler(evenements: &[Evenement], maintenant: i64) -> Vec<Trace> {
    let mut groupes: BTreeMap<&str, Vec<Evenement>> = BTreeMap::new();
    for e in evenements {
        if let Some(t) = &e.trace {
            groupes.entry(t.id.as_str()).or_default().push(e.clone());
        }
    }
    groupes
        .into_iter()
        .map(|(id, mut evts)| {
            evts.sort_by(|a, b| a.ts.cmp(&b.ts).then(etape(a).cmp(&etape(b))));
            let anomalies = anomalies(&evts, maintenant);
            Trace {
                schema: SCHEMA.into(),
                id: id.into(),
                appareil: evts.iter().find_map(|e| e.appareil.clone()),
                debut_ts: evts.first().map_or(0, |e| e.ts),
                fin_ts: evts.last().map_or(0, |e| e.ts),
                evenements: evts,
                anomalies,
            }
        })
        .collect()
}

fn anomalies(evts: &[Evenement], maintenant: i64) -> Vec<Anomalie> {
    let mut a = Vec::new();
    for c in evts.iter().filter(|e| e.type_evenement == TypeEvenement::Commande) {
        let relue = evts.iter().any(|r| r.type_evenement == TypeEvenement::Relecture && r.ts >= c.ts && r.point == c.point);
        if !relue && maintenant - c.ts > DELAI_RELECTURE_MS && !a.contains(&Anomalie::RelectureAbsente) {
            a.push(Anomalie::RelectureAbsente);
        }
    }
    let non_conforme = evts.iter().any(|r| {
        r.type_evenement == TypeEvenement::Relecture
            && r.donnees.as_ref().and_then(|d| d.get("conforme")).and_then(|v| v.as_bool()) == Some(false)
    });
    if non_conforme {
        a.push(Anomalie::RelectureNonConforme);
    }
    a.sort();
    a
}

impl Trace {
    /// Vérifie la trace telle qu'elle serait assemblée à l'instant `maintenant`.
    pub fn valider(&self, maintenant: i64) -> Vec<Probleme> {
        let mut p = Vec::new();
        verifier_schema(SCHEMA, &self.schema, &mut p);
        if !ident::trace_valide(&self.id) {
            p.push(Probleme::new("id", format!("« {} » invalide", self.id)));
        }
        if self.evenements.is_empty() {
            p.push(Probleme::new("evenements", "trace vide"));
        }
        for (i, e) in self.evenements.iter().enumerate() {
            for pb in e.valider() {
                p.push(Probleme::new(format!("evenements[{i}].{}", pb.chemin), pb.message));
            }
            if e.trace.as_ref().map(|t| t.id.as_str()) != Some(self.id.as_str()) {
                p.push(Probleme::new(format!("evenements[{i}].trace"), "n'appartient pas à la trace"));
            }
        }
        match assembler(&self.evenements, maintenant).as_slice() {
            [t] if t == self => {}
            _ => p.push(Probleme::new("trace", "ne correspond pas à l'assemblage (ordre, bornes, appareil ou anomalies)")),
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evenement::{RefTrace, Severite};
    use crate::Service;
    use serde_json::json;

    fn evt(ts: i64, t: TypeEvenement, etape: Etape, donnees: Option<serde_json::Value>) -> Evenement {
        Evenement {
            schema: crate::evenement::SCHEMA.into(),
            id: format!("e-{ts}"),
            ts,
            source: Service::EnergyManager,
            type_evenement: t,
            severite: Severite::Info,
            appareil: Some("toshiba:Shorai-31".into()),
            point: Some("toshiba:Shorai-31/target_temp".into()),
            message: "x".into(),
            trace: Some(RefTrace { id: "em-test-1".into(), etape }),
            alarme: None,
            changement: None,
            donnees,
        }
    }

    #[test]
    fn commande_jamais_relue() {
        let c = evt(1_000, TypeEvenement::Commande, Etape::Commande, None);
        assert!(assembler(std::slice::from_ref(&c), 10_000)[0].anomalies.is_empty(), "encore dans le délai");
        assert_eq!(assembler(&[c], 1_000 + DELAI_RELECTURE_MS + 1)[0].anomalies, vec![Anomalie::RelectureAbsente]);
    }

    #[test]
    fn relecture_conforme_ou_non() {
        let c = evt(1_000, TypeEvenement::Commande, Etape::Commande, None);
        let r = evt(1_630, TypeEvenement::Relecture, Etape::Relecture, Some(json!({"conforme": true})));
        assert!(assembler(&[r.clone(), c.clone()], 100_000)[0].anomalies.is_empty());
        let mut faux = r;
        faux.donnees = Some(json!({"conforme": false}));
        assert_eq!(assembler(&[c, faux], 100_000)[0].anomalies, vec![Anomalie::RelectureNonConforme]);
    }

    #[test]
    fn ordre_par_heure_puis_etape() {
        let d = evt(1_000, TypeEvenement::Decision, Etape::Decision, None);
        let c = evt(1_000, TypeEvenement::Commande, Etape::Commande, None);
        let t = &assembler(&[c, d], 2_000)[0];
        assert_eq!(t.evenements[0].type_evenement, TypeEvenement::Decision);
        assert_eq!((t.debut_ts, t.fin_ts), (1_000, 1_000));
    }
}
