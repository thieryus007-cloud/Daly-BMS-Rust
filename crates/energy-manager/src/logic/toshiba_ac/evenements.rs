//! Événements natifs du socle pour les commandes des règles Toshiba
//! (`docs/contrats-socle.md` § 5 et 6), publiés sur `santuario/socle/evenements/energy-manager`.
//!
//! Chaque commande de la règle donne deux événements qui partagent une trace créée ici :
//! - la décision : ce que la règle a décidé (entrée de son journal de ce tick, sinon le
//!   texte d'état de l'unité) et ses entrées (température de référence et sa source, mode,
//!   créneau, suspension, délestage, puissance et moyenne de l'unité extérieure, budget,
//!   source du choix du budget) ;
//! - la commande : la charge publiée sur `santuario/toshiba/<unité>/command`.
//!
//! Le collecteur (`contrib/collecteur`) rattache ensuite la relecture de l'unité à la trace.
//!
//! Une commande qui applique une décision de home-rules (pilote `automatismes`) reprend la
//! trace de cette décision (`trace_id`, premier maillon) si energy-manager l'a reçue pour la
//! première fois il y a au plus [`REPRISE_TRACE_S`] : décision de home-rules, décision
//! d'energy-manager, commande et relecture forment alors une seule chaîne.

use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use socle::evenement::{Etape, Evenement, RefTrace, Severite, TypeEvenement, SCHEMA};
use socle::Service;

use super::schedule::{Cmd, Status};

pub const SUJET: &str = "santuario/socle/evenements/energy-manager";

static N: AtomicU64 = AtomicU64::new(0);

fn suivant() -> u64 {
    N.fetch_add(1, Ordering::Relaxed) + 1
}

/// Décision et commande d'une commande de la règle, en JSON prêt à publier (événements
/// conformes au contrat seulement).
pub fn pour_commande(c: &Cmd, status: &Status, now: DateTime<Utc>, reprise: Option<String>) -> Vec<String> {
    let ts = now.timestamp_millis();
    let appareil = format!("toshiba:{}", c.node);
    let trace = reprise.unwrap_or_else(|| format!("em-{ts}-{}", suivant()));
    let charge: Value = serde_json::from_str(&c.payload).unwrap_or_else(|_| json!({}));
    let unite = status.units.get(&c.node);

    // Ce que la règle a décidé : son entrée de journal de ce tick, sinon l'état de l'unité.
    let raison = status
        .events
        .iter()
        .find(|e| e.node == c.node && e.ts == now)
        .map(|e| e.text.clone())
        .or_else(|| unite.map(|u| u.text.clone()).filter(|t| !t.is_empty()))
        .unwrap_or_else(|| "Commande de la règle".to_string());
    let mut entrees = Map::new();
    if let Some(Value::Object(u)) = unite.and_then(|u| serde_json::to_value(u).ok()) {
        entrees.extend(u);
    }
    entrees.insert("power_w".into(), json!(status.power_w));
    entrees.insert("avg15_w".into(), json!(status.avg15_w));
    entrees.insert("budget_w".into(), json!(status.budget_w));
    entrees.insert("data_ok".into(), json!(status.data_ok));
    entrees.insert("season".into(), json!(status.season));
    // Source du choix du budget (délestage, démarrage) : règle ou décision de home-rules.
    entrees.insert("budget_source".into(), json!(status.budget.source));
    if let Some(d) = &status.budget.decision {
        entrees.insert("budget_decision".into(), json!(d));
    }

    let point = charge.as_object().filter(|o| o.len() == 1).and_then(|o| o.keys().next()).map(|k| {
        let k = if k == "power_level" { "pwr_level" } else { k.as_str() };
        format!("{appareil}/{k}")
    });
    let base = |type_evenement, etape, message: String, donnees: Value| Evenement {
        schema: SCHEMA.into(),
        id: format!("em-{ts}-{}", suivant()),
        ts,
        source: Service::EnergyManager,
        type_evenement,
        severite: Severite::Info,
        appareil: Some(appareil.clone()),
        point: None,
        message,
        trace: Some(RefTrace { id: trace.clone(), etape }),
        alarme: None,
        changement: None,
        donnees: Some(donnees),
    };
    let decision = base(TypeEvenement::Decision, Etape::Decision, raison, Value::Object(entrees));
    let mut commande = base(TypeEvenement::Commande, Etape::Commande, format!("Commande {charge}"), json!({ "charge": charge }));
    commande.point = point;

    [decision, commande]
        .into_iter()
        .filter_map(|e| {
            let problemes = e.valider();
            if problemes.is_empty() {
                serde_json::to_string(&e).ok()
            } else {
                tracing::warn!("toshiba_ac : événement {} non publié (contrat) : {problemes:?}", e.id);
                None
            }
        })
        .collect()
}

/// Durée pendant laquelle les commandes reprennent la trace de la décision de home-rules
/// qu'elles appliquent (préparation, délai entre deux commandes, attente du budget) ; une
/// correction plus tardive ouvre sa propre trace.
pub const REPRISE_TRACE_S: i64 = 600;

/// Trace d'une décision reçue, avec l'heure de sa première réception : gardée tant que la
/// décision porte la même trace.
pub fn trace_vue(precedente: Option<(String, DateTime<Utc>)>, trace: Option<&str>, now: DateTime<Utc>) -> Option<(String, DateTime<Utc>)> {
    let t = trace?;
    match precedente {
        Some(p) if p.0 == t => Some(p),
        _ => Some((t.to_string(), now)),
    }
}

/// Trace reprise par une commande : celle de la décision de l'unité qu'energy-manager applique
/// (source `automatismes`), celle du budget pour un délestage décidé par home-rules ; aucune
/// au-delà de [`REPRISE_TRACE_S`].
pub fn trace_reprise(
    c: &Cmd,
    status: &Status,
    unite: Option<&(String, DateTime<Utc>)>,
    budget: Option<&(String, DateTime<Utc>)>,
    now: DateTime<Utc>,
) -> Option<String> {
    let u = status.units.get(&c.node)?;
    let vue = if u.shed {
        budget.filter(|_| status.budget.source == "automatismes")
    } else {
        unite.filter(|_| u.source.as_deref() == Some("automatismes"))
    }?;
    ((now - vue.1).num_seconds() <= REPRISE_TRACE_S).then(|| vue.0.clone())
}

#[cfg(test)]
mod tests {
    use super::super::schedule::{BudgetStatus, Event, UnitMode, UnitStatus};
    use super::*;
    use std::collections::BTreeMap;

    fn status(now: DateTime<Utc>, journal: &str) -> Status {
        let mut units = BTreeMap::new();
        units.insert(
            "Shorai-31".to_string(),
            UnitStatus {
                mode: UnitMode::Auto,
                action: None,
                until: Some("00:00".into()),
                suspended: None,
                shed: false,
                room_temp_c: Some(12.0),
                room_src: Some("unité".into()),
                text: "En marche chauffage ECO 50 % 19 °C".into(),
                pilote: None,
                source: None,
                retour: None,
                decision: None,
            },
        );
        Status {
            ts: now,
            season: true,
            budget_w: 900.0,
            power_w: Some(490.0),
            avg15_w: Some(480.0),
            data_ok: true,
            settle_left_s: 0,
            units,
            events: vec![Event { ts: now, node: "Shorai-31".into(), text: journal.into() }],
            config_error: None,
            budget: BudgetStatus {
                pilote: "energy-manager",
                source: "energy-manager",
                retour: None,
                decision: None,
                moyenne_w: Some(480.0),
                donnees_ok: true,
                stabilisation_s: 0,
                unites: Vec::new(),
                regle: Default::default(),
                applique: Default::default(),
            },
        }
    }

    #[test]
    fn decision_et_commande_partagent_une_trace() {
        let now = DateTime::parse_from_rfc3339("2026-12-24T10:56:33Z").unwrap().with_timezone(&Utc);
        let c = Cmd { node: "Shorai-31".into(), payload: r#"{"preset":"eco"}"#.into() };
        let evts: Vec<Evenement> = pour_commande(&c, &status(now, "Régulation : 12.0 °C < 16 °C → eco"), now, None)
            .iter()
            .map(|j| serde_json::from_str(j).unwrap())
            .collect();
        assert_eq!(evts.len(), 2);
        let (d, cmd) = (&evts[0], &evts[1]);
        assert_eq!(d.type_evenement, TypeEvenement::Decision);
        assert_eq!(d.message, "Régulation : 12.0 °C < 16 °C → eco");
        assert_eq!(d.donnees.as_ref().unwrap()["room_temp_c"], json!(12.0));
        assert_eq!(d.donnees.as_ref().unwrap()["avg15_w"], json!(480.0));
        assert_eq!(d.donnees.as_ref().unwrap()["budget_source"], json!("energy-manager"));
        assert_eq!(cmd.type_evenement, TypeEvenement::Commande);
        assert_eq!(cmd.point.as_deref(), Some("toshiba:Shorai-31/preset"));
        assert_eq!(cmd.donnees.as_ref().unwrap()["charge"], json!({"preset": "eco"}));
        assert_eq!(d.trace.as_ref().unwrap().id, cmd.trace.as_ref().unwrap().id);
        assert_ne!(d.id, cmd.id);
        let traces = socle::trace::assembler(&evts, now.timestamp_millis() + 1000);
        assert_eq!(traces.len(), 1);
        // Sans entrée de journal à ce tick : le texte d'état de l'unité.
        let plus_tard = now + chrono::Duration::seconds(10);
        let e: Evenement = serde_json::from_str(&pour_commande(&c, &status(now, "x"), plus_tard, None)[0]).unwrap();
        assert_eq!(e.message, "En marche chauffage ECO 50 % 19 °C");
    }

    #[test]
    fn commande_reprend_la_trace_de_home_rules() {
        let now = DateTime::parse_from_rfc3339("2026-12-26T12:00:03Z").unwrap().with_timezone(&Utc);
        let c = Cmd { node: "Shorai-31".into(), payload: r#"{"target_temp":22}"#.into() };
        let recue = now - chrono::Duration::seconds(3);
        // Première réception gardée tant que la trace ne change pas.
        let v = trace_vue(None, Some("hr-1798286400000-5"), recue);
        assert_eq!(trace_vue(v.clone(), Some("hr-1798286400000-5"), now), v);
        assert_eq!(trace_vue(v.clone(), Some("hr-1798286900000-6"), now).unwrap().1, now);
        assert_eq!(trace_vue(v.clone(), None, now), None);

        let mut st = status(now, "x");
        // Unité pilotée par ses propres règles : pas de reprise.
        assert_eq!(trace_reprise(&c, &st, v.as_ref(), None, now), None);
        st.units.get_mut("Shorai-31").unwrap().source = Some("automatismes".into());
        let t = trace_reprise(&c, &st, v.as_ref(), None, now);
        assert_eq!(t.as_deref(), Some("hr-1798286400000-5"));
        let evts: Vec<Evenement> = pour_commande(&c, &st, now, t).iter().map(|j| serde_json::from_str(j).unwrap()).collect();
        assert!(evts.iter().all(|e| e.trace.as_ref().unwrap().id == "hr-1798286400000-5"));
        // Correction plus de 10 min après la décision : sa propre trace.
        let tard = recue + chrono::Duration::seconds(REPRISE_TRACE_S + 1);
        assert_eq!(trace_reprise(&c, &st, v.as_ref(), None, tard), None);
        // Délestage : la trace du budget, seulement s'il vient de home-rules.
        st.units.get_mut("Shorai-31").unwrap().shed = true;
        let b = trace_vue(None, Some("hr-1798286400000-9"), recue);
        assert_eq!(trace_reprise(&c, &st, v.as_ref(), b.as_ref(), now), None);
        st.budget.source = "automatismes";
        assert_eq!(trace_reprise(&c, &st, v.as_ref(), b.as_ref(), now).as_deref(), Some("hr-1798286400000-9"));
    }
}
