//! Règles d'alerte PromQL — configuration et logique **pure** (aucune I/O), testée
//! ci-dessous. La boucle d'évaluation (`bridges/alerts_promql.rs`) lui fournit le
//! résultat des requêtes et persiste l'état qu'elle renvoie.
//!
//! Fichier de règles : `[alerts] rules_file` (défaut `/etc/daly-bms/alert-rules.toml`),
//! modèle commenté dans `contrib/alert-rules.toml`, référence dans `docs/alertes.md`.
//!
//! Sémantique d'une règle (une instance par série renvoyée par `expr`) :
//! - `above` / `below` : seuil de déclenchement sur la valeur de la série ; sans seuil,
//!   toute série renvoyée déclenche (sémantique Prometheus : `expr` porte la condition).
//! - `clear` : seuil d'effacement (hystérésis). Sans `clear`, l'alerte s'efface dès que
//!   la condition de déclenchement n'est plus vraie.
//! - `for_secs` : la condition doit rester vraie ce temps avant le déclenchement.
//! - Une série absente du résultat compte comme une condition fausse. Une requête en
//!   échec ou une base indisponible ne change aucun état (pas de faux effacement).

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::bridges::alert_routing::{self, RoutingCfg};

/// Intervalle d'évaluation minimal / maximal accepté (secondes).
pub const MIN_INTERVAL_SECS: u64 = 5;
pub const MAX_INTERVAL_SECS: u64 = 3600;
/// Durée `for_secs` maximale acceptée (7 jours).
pub const MAX_FOR_SECS: u64 = 7 * 24 * 3600;

/// Intervalle d'évaluation par défaut (secondes).
pub const DEFAULT_INTERVAL_SECS: u64 = 15;

fn default_interval() -> u64 { DEFAULT_INTERVAL_SECS }
fn default_severity() -> String { "warning".into() }
fn default_cooldown() -> u64 { 900 }

/// Contenu du fichier de règles.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RulesFile {
    /// Intervalle d'évaluation des règles (secondes).
    #[serde(default = "default_interval")]
    pub interval_secs: u64,
    /// `false` = observation : journal et séries `alerts_firing`, sans notification.
    #[serde(default)]
    pub notify: bool,
    /// Règles (`[[rule]]` dans le TOML).
    #[serde(default, rename = "rule")]
    pub rules: Vec<RuleCfg>,
    /// Routage des notifications, natives comprises (`[routing]`, voir
    /// `alert_routing`). Absent : tout part immédiatement sur Telegram.
    #[serde(default, skip_serializing_if = "RoutingCfg::is_default")]
    pub routing: RoutingCfg,
}

/// Une règle PromQL.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RuleCfg {
    /// Identifiant unique, `[a-z][a-z0-9_]*`, distinct des règles BMS natives.
    pub id: String,
    /// Texte affiché dans le journal et les notifications.
    #[serde(default)]
    pub description: String,
    /// Expression PromQL (vecteur instantané).
    pub expr: String,
    #[serde(default)]
    pub above: Option<f64>,
    #[serde(default)]
    pub below: Option<f64>,
    #[serde(default)]
    pub clear: Option<f64>,
    #[serde(default)]
    pub for_secs: u64,
    /// `warning` ou `critical`.
    #[serde(default = "default_severity")]
    pub severity: String,
    /// Délai minimal entre deux notifications de déclenchement d'une même instance.
    #[serde(default = "default_cooldown")]
    pub cooldown_secs: u64,
    /// Observation : journal et série `alerts_firing` comme les autres, jamais de
    /// notification. Un brouillon de l'IA est toujours en observation ; seul
    /// l'utilisateur l'en sort, depuis la page Alertes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub observation: bool,
    /// Brouillon rédigé par l'IA (traçabilité : demande et explication).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brouillon: Option<Brouillon>,
}

/// Origine d'une règle rédigée par l'IA, gardée avec la règle et ses versions.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Brouillon {
    /// `ia`.
    pub auteur: String,
    /// Demande de l'utilisateur à l'origine du brouillon.
    pub demande: String,
    /// Explication de la règle par le modèle.
    #[serde(default)]
    pub explication: String,
    /// Création (ms Unix).
    #[serde(default)]
    pub cree_ms: i64,
}

impl RuleCfg {
    /// Condition de déclenchement sur la valeur d'une série présente.
    pub fn fires(&self, v: f64) -> bool {
        match (self.above, self.below) {
            (Some(a), _) => v > a,
            (None, Some(b)) => v < b,
            (None, None) => true,
        }
    }

    /// Condition de maintien d'une alerte déjà déclenchée (hystérésis par `clear`).
    pub fn holds(&self, v: f64) -> bool {
        match (self.above, self.below) {
            (Some(a), _) => match self.clear {
                Some(c) => v >= c,
                None => v > a,
            },
            (None, Some(b)) => match self.clear {
                Some(c) => v <= c,
                None => v < b,
            },
            (None, None) => true,
        }
    }
}

// =============================================================================
// Lecture et validation
// =============================================================================

/// Lit et valide le texte d'un fichier de règles. `reserved` : identifiants déjà
/// pris (règles BMS natives). Renvoie toutes les erreurs trouvées.
pub fn parse_rules(text: &str, reserved: &[&str]) -> Result<RulesFile, Vec<String>> {
    let file: RulesFile = toml::from_str(text).map_err(|e| vec![format!("TOML : {e}")])?;
    validate(&file, reserved)?;
    Ok(file)
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && id.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Valide un fichier de règles déjà désérialisé (expressions PromQL comprises).
pub fn validate(file: &RulesFile, reserved: &[&str]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if !(MIN_INTERVAL_SECS..=MAX_INTERVAL_SECS).contains(&file.interval_secs) {
        errors.push(format!(
            "interval_secs = {} hors de [{MIN_INTERVAL_SECS}, {MAX_INTERVAL_SECS}]",
            file.interval_secs
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for r in &file.rules {
        let id = r.id.as_str();
        if !valid_id(id) {
            errors.push(format!("règle « {id} » : identifiant invalide ([a-z][a-z0-9_]*, 64 car. max)"));
        }
        if reserved.contains(&id) {
            errors.push(format!("règle « {id} » : identifiant réservé à une règle BMS native"));
        }
        if !seen.insert(id) {
            errors.push(format!("règle « {id} » : identifiant en double"));
        }
        if r.severity != "warning" && r.severity != "critical" {
            errors.push(format!("règle « {id} » : severity « {} » (attendu warning ou critical)", r.severity));
        }
        match (r.above, r.below, r.clear) {
            (Some(_), Some(_), _) => errors.push(format!("règle « {id} » : above et below sont exclusifs")),
            (None, None, Some(_)) => errors.push(format!("règle « {id} » : clear exige above ou below")),
            (Some(a), None, Some(c)) if c > a => {
                errors.push(format!("règle « {id} » : clear ({c}) doit être ≤ above ({a})"))
            }
            (None, Some(b), Some(c)) if c < b => {
                errors.push(format!("règle « {id} » : clear ({c}) doit être ≥ below ({b})"))
            }
            _ => {}
        }
        for (name, v) in [("above", r.above), ("below", r.below), ("clear", r.clear)] {
            if matches!(v, Some(x) if !x.is_finite()) {
                errors.push(format!("règle « {id} » : {name} doit être un nombre fini"));
            }
        }
        if r.for_secs > MAX_FOR_SECS {
            errors.push(format!("règle « {id} » : for_secs > {MAX_FOR_SECS}"));
        }
        if let Err(e) = metrics_store::promql::parse_and_validate(&r.expr) {
            errors.push(format!("règle « {id} » : expr invalide : {}", e.message()));
        }
    }
    if let Err(e) = alert_routing::validate(&file.routing) {
        errors.extend(e);
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

// =============================================================================
// Instances et machine d'états
// =============================================================================

/// Clé d'instance : étiquettes de la série sans `__name__`, en objet JSON trié
/// (`{"bms_id":"0x01"}`, `{}` sans étiquette). Le JSON garde la clé sûre quels que
/// soient les caractères des valeurs ; c'est aussi la colonne `labels` du journal.
pub fn instance_key(labels: &BTreeMap<String, String>) -> String {
    let filtered: BTreeMap<&str, &str> = labels
        .iter()
        .filter(|(k, _)| k.as_str() != "__name__")
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    serde_json::to_string(&filtered).unwrap_or_else(|_| "{}".into())
}

/// Étiquettes d'une clé d'instance (inverse de [`instance_key`]) ; vide si la clé
/// n'est pas un objet JSON de chaînes.
pub fn key_labels(key: &str) -> BTreeMap<String, String> {
    serde_json::from_str(key).unwrap_or_default()
}

/// Phase d'une instance. Les instants sont des horodatages Unix en millisecondes
/// (persistés tels quels dans SQLite).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "phase", rename_all = "lowercase")]
pub enum Phase {
    Inactive,
    Pending { since_ms: i64 },
    Firing { since_ms: i64 },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstanceState {
    #[serde(flatten)]
    pub phase: Phase,
    /// Dernière valeur observée.
    pub value: f64,
    /// Dernière notification de déclenchement envoyée (cooldown).
    pub last_notified_ms: Option<i64>,
}

impl Default for InstanceState {
    fn default() -> Self {
        Self { phase: Phase::Inactive, value: 0.0, last_notified_ms: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Fired,
    Resolved,
}

impl EventKind {
    /// Valeur de la colonne `event` du journal (compatible avec les règles natives).
    pub fn journal_event(self) -> &'static str {
        match self {
            Self::Fired => "triggered",
            Self::Resolved => "cleared",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transition {
    pub kind: EventKind,
    pub value: f64,
    /// Notification due (hors cooldown). Le routage (mode observation, silences)
    /// décide ensuite si elle part.
    pub notify: bool,
}

/// Fait avancer une instance d'un pas. `observed` : valeur de la série si elle est
/// présente dans le résultat de la requête, `None` si elle en est absente.
pub fn step(
    rule: &RuleCfg,
    prev: &InstanceState,
    observed: Option<f64>,
    now_ms: i64,
) -> (InstanceState, Option<Transition>) {
    let for_ms = (rule.for_secs as i64).saturating_mul(1000);
    let cooldown_ms = (rule.cooldown_secs as i64).saturating_mul(1000);
    let value = observed.unwrap_or(prev.value);

    if let Phase::Firing { since_ms } = prev.phase {
        if matches!(observed, Some(v) if rule.holds(v)) {
            let next = InstanceState { phase: Phase::Firing { since_ms }, value, ..prev.clone() };
            return (next, None);
        }
        let next = InstanceState { phase: Phase::Inactive, value, ..prev.clone() };
        return (next, Some(Transition { kind: EventKind::Resolved, value, notify: true }));
    }

    match observed {
        Some(v) if rule.fires(v) => {
            let since = match prev.phase {
                Phase::Pending { since_ms } => since_ms,
                _ => now_ms,
            };
            if now_ms.saturating_sub(since) >= for_ms {
                let notify = prev
                    .last_notified_ms
                    .is_none_or(|t| now_ms.saturating_sub(t) >= cooldown_ms);
                let last_notified_ms = if notify { Some(now_ms) } else { prev.last_notified_ms };
                let next = InstanceState { phase: Phase::Firing { since_ms: now_ms }, value, last_notified_ms };
                (next, Some(Transition { kind: EventKind::Fired, value, notify }))
            } else {
                (InstanceState { phase: Phase::Pending { since_ms: since }, value, ..prev.clone() }, None)
            }
        }
        _ => (InstanceState { phase: Phase::Inactive, value, ..prev.clone() }, None),
    }
}

/// Changement d'une instance après évaluation d'une règle.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub instance: String,
    /// Nouvel état à persister ; `None` = instance oubliée (ligne à supprimer).
    pub state: Option<InstanceState>,
    pub transition: Option<Transition>,
}

/// Une instance est gardée en mémoire (et en base) tant qu'elle est en attente ou
/// déclenchée, ou que son cooldown court encore (sinon un nouveau déclenchement
/// juste après un effacement notifierait de nouveau).
fn retained(rule: &RuleCfg, s: &InstanceState, now_ms: i64) -> bool {
    let cooldown_ms = (rule.cooldown_secs as i64).saturating_mul(1000);
    s.phase != Phase::Inactive
        || s.last_notified_ms.is_some_and(|t| now_ms.saturating_sub(t) < cooldown_ms)
}

/// Applique le résultat d'une requête (`observed` : clé d'instance → valeur) à toutes
/// les instances d'une règle. Les instances connues absentes du résultat reçoivent
/// `None`. Renvoie les instances à persister (phase ou notification changée,
/// instance oubliée) et les transitions à journaliser.
pub fn apply(
    rule: &RuleCfg,
    instances: &mut HashMap<String, InstanceState>,
    observed: &HashMap<String, f64>,
    now_ms: i64,
) -> Vec<Change> {
    let mut keys: Vec<String> = instances.keys().cloned().collect();
    for k in observed.keys() {
        if !instances.contains_key(k) {
            keys.push(k.clone());
        }
    }
    keys.sort();

    let mut changes = Vec::new();
    for key in keys {
        let prev = instances.get(&key).cloned();
        let (next, transition) =
            step(rule, prev.as_ref().unwrap_or(&InstanceState::default()), observed.get(&key).copied(), now_ms);
        let kept = retained(rule, &next, now_ms).then_some(next);
        let persisted_changed = match (&prev, &kept) {
            (None, None) => false,
            (Some(p), Some(n)) => p.phase != n.phase || p.last_notified_ms != n.last_notified_ms,
            _ => true,
        };
        if persisted_changed || transition.is_some() {
            changes.push(Change { instance: key.clone(), state: kept.clone(), transition });
        }
        match kept {
            Some(n) => {
                instances.insert(key, n);
            }
            None => {
                instances.remove(&key);
            }
        }
    }
    changes
}

/// État relu au démarrage : une alerte déclenchée le reste (pas de nouvelle
/// notification), une attente repart de zéro (on ignore si la condition a tenu
/// pendant l'arrêt), le cooldown est conservé.
pub fn restored(s: InstanceState) -> InstanceState {
    match s.phase {
        Phase::Pending { .. } => InstanceState { phase: Phase::Inactive, ..s },
        _ => s,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1000;

    fn rule(above: Option<f64>, below: Option<f64>, clear: Option<f64>, for_secs: u64) -> RuleCfg {
        RuleCfg {
            id: "r".into(),
            description: String::new(),
            expr: "bms_soc".into(),
            above,
            below,
            clear,
            for_secs,
            severity: "warning".into(),
            cooldown_secs: 300,
            observation: false,
            brouillon: None,
        }
    }

    fn firing(since_ms: i64, value: f64, last: Option<i64>) -> InstanceState {
        InstanceState { phase: Phase::Firing { since_ms }, value, last_notified_ms: last }
    }

    #[test]
    fn fires_immediately_without_for() {
        let r = rule(Some(3.6), None, Some(3.55), 0);
        let (s, t) = step(&r, &InstanceState::default(), Some(3.61), 10 * S);
        assert_eq!(s.phase, Phase::Firing { since_ms: 10 * S });
        assert_eq!(t, Some(Transition { kind: EventKind::Fired, value: 3.61, notify: true }));
    }

    #[test]
    fn waits_for_duration_then_fires() {
        let r = rule(None, Some(20.0), Some(25.0), 300);
        let (s1, t1) = step(&r, &InstanceState::default(), Some(19.0), 0);
        assert_eq!(s1.phase, Phase::Pending { since_ms: 0 });
        assert!(t1.is_none());
        let (s2, t2) = step(&r, &s1, Some(18.0), 299 * S);
        assert_eq!(s2.phase, Phase::Pending { since_ms: 0 });
        assert!(t2.is_none());
        let (s3, t3) = step(&r, &s2, Some(18.0), 300 * S);
        assert_eq!(s3.phase, Phase::Firing { since_ms: 300 * S });
        assert_eq!(t3.map(|t| t.kind), Some(EventKind::Fired));
    }

    #[test]
    fn pending_resets_when_condition_drops() {
        let r = rule(None, Some(20.0), None, 300);
        let (s1, _) = step(&r, &InstanceState::default(), Some(19.0), 0);
        let (s2, t2) = step(&r, &s1, Some(21.0), 100 * S);
        assert_eq!(s2.phase, Phase::Inactive);
        assert!(t2.is_none());
        let (s3, _) = step(&r, &s2, Some(19.0), 200 * S);
        assert_eq!(s3.phase, Phase::Pending { since_ms: 200 * S });
    }

    #[test]
    fn hysteresis_holds_between_clear_and_threshold() {
        let r = rule(Some(3.6), None, Some(3.55), 0);
        let s = firing(0, 3.61, Some(0));
        let (s1, t1) = step(&r, &s, Some(3.57), 10 * S);
        assert!(matches!(s1.phase, Phase::Firing { .. }));
        assert!(t1.is_none());
        let (s2, t2) = step(&r, &s1, Some(3.54), 20 * S);
        assert_eq!(s2.phase, Phase::Inactive);
        assert_eq!(t2, Some(Transition { kind: EventKind::Resolved, value: 3.54, notify: true }));
    }

    #[test]
    fn below_hysteresis_mirrors_native_soc_rule() {
        let r = rule(None, Some(15.0), Some(17.0), 0);
        let s = firing(0, 14.0, Some(0));
        assert!(step(&r, &s, Some(16.9), S).1.is_none());
        assert_eq!(step(&r, &s, Some(17.1), S).1.map(|t| t.kind), Some(EventKind::Resolved));
    }

    #[test]
    fn without_clear_resolves_as_soon_as_condition_is_false() {
        let r = rule(Some(30.0), None, None, 0);
        let s = firing(0, 40.0, Some(0));
        assert_eq!(step(&r, &s, Some(30.0), S).1.map(|t| t.kind), Some(EventKind::Resolved));
    }

    #[test]
    fn absent_series_resolves_firing_and_drops_pending() {
        let r = rule(Some(30.0), None, None, 60);
        let s = firing(0, 40.0, Some(0));
        let (s1, t1) = step(&r, &s, None, S);
        assert_eq!(s1.phase, Phase::Inactive);
        assert_eq!(t1, Some(Transition { kind: EventKind::Resolved, value: 40.0, notify: true }));
        let pending = InstanceState { phase: Phase::Pending { since_ms: 0 }, ..Default::default() };
        let (s2, t2) = step(&r, &pending, None, S);
        assert_eq!(s2.phase, Phase::Inactive);
        assert!(t2.is_none());
    }

    #[test]
    fn cooldown_suppresses_repeated_notification_but_not_the_event() {
        let r = rule(Some(30.0), None, None, 0);
        let (s1, t1) = step(&r, &InstanceState::default(), Some(40.0), 0);
        assert!(t1.unwrap().notify);
        let (s2, _) = step(&r, &s1, Some(20.0), 10 * S);
        let (s3, t3) = step(&r, &s2, Some(40.0), 20 * S);
        let t3 = t3.unwrap();
        assert_eq!(t3.kind, EventKind::Fired);
        assert!(!t3.notify, "dans le cooldown (300 s)");
        assert_eq!(s3.last_notified_ms, Some(0));
        let (s4, _) = step(&r, &s3, Some(20.0), 30 * S);
        let (_, t5) = step(&r, &s4, Some(40.0), 301 * S);
        assert!(t5.unwrap().notify, "cooldown écoulé");
    }

    #[test]
    fn presence_rule_fires_on_presence_and_resolves_on_absence() {
        let r = rule(None, None, None, 0);
        let (s1, t1) = step(&r, &InstanceState::default(), Some(f64::NAN), 0);
        assert!(matches!(s1.phase, Phase::Firing { .. }));
        assert_eq!(t1.map(|t| t.kind), Some(EventKind::Fired));
        let (_, t2) = step(&r, &s1, None, S);
        assert_eq!(t2.map(|t| t.kind), Some(EventKind::Resolved));
    }

    #[test]
    fn nan_never_fires_a_threshold_rule() {
        let r = rule(Some(1.0), None, None, 0);
        assert!(step(&r, &InstanceState::default(), Some(f64::NAN), 0).1.is_none());
        let s = firing(0, 2.0, Some(0));
        assert_eq!(step(&r, &s, Some(f64::NAN), S).1.map(|t| t.kind), Some(EventKind::Resolved));
    }

    #[test]
    fn instance_key_is_sorted_and_ignores_name() {
        let mut l = BTreeMap::new();
        l.insert("source".to_string(), "bms_0x01".to_string());
        l.insert("__name__".to_string(), "source_last_update_age_seconds".to_string());
        l.insert("bms_id".to_string(), "0x01".to_string());
        let k = instance_key(&l);
        assert_eq!(k, r#"{"bms_id":"0x01","source":"bms_0x01"}"#);
        l.remove("__name__");
        assert_eq!(key_labels(&k), l);
        assert_eq!(instance_key(&BTreeMap::new()), "{}");
        assert!(key_labels("{}").is_empty());
        assert!(key_labels("pas du json").is_empty());
        // Valeurs avec virgule, égal, guillemet : la clé reste réversible.
        let mut odd = BTreeMap::new();
        odd.insert("x".to_string(), r#"a,b=c"d"#.to_string());
        assert_eq!(key_labels(&instance_key(&odd)), odd);
    }

    #[test]
    fn apply_tracks_instances_and_reports_changes() {
        let r = rule(None, Some(20.0), Some(25.0), 0);
        let k1 = r#"{"bms_id":"0x01"}"#.to_string();
        let k2 = r#"{"bms_id":"0x02"}"#.to_string();
        let mut inst = HashMap::new();
        let obs: HashMap<String, f64> = [(k1.clone(), 19.0), (k2.clone(), 50.0)].into();
        let ch = apply(&r, &mut inst, &obs, 0);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].instance, k1);
        assert!(ch[0].state.is_some());
        assert_eq!(inst.len(), 1, "seule l'instance active est gardée");

        // Instance active toujours vraie : aucun changement à persister.
        assert!(apply(&r, &mut inst, &obs, 15 * S).is_empty());

        // Série disparue : effacement, l'instance reste gardée pour son cooldown.
        let ch = apply(&r, &mut inst, &HashMap::new(), 30 * S);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].transition.as_ref().map(|t| t.kind), Some(EventKind::Resolved));
        assert_eq!(ch[0].state.as_ref().map(|s| s.phase), Some(Phase::Inactive));
        assert_eq!(inst.len(), 1);

        // Redéclenchement dans le cooldown (300 s) : journalisé, pas notifié.
        let ch = apply(&r, &mut inst, &obs, 60 * S);
        let t = ch[0].transition.clone().unwrap();
        assert_eq!(t.kind, EventKind::Fired);
        assert!(!t.notify);

        // Effacement puis cooldown écoulé : l'instance est oubliée (ligne supprimée).
        apply(&r, &mut inst, &HashMap::new(), 90 * S);
        let ch = apply(&r, &mut inst, &HashMap::new(), 301 * S);
        assert_eq!(ch.len(), 1);
        assert!(ch[0].state.is_none());
        assert!(ch[0].transition.is_none());
        assert!(inst.is_empty());
        assert!(apply(&r, &mut inst, &HashMap::new(), 400 * S).is_empty());
    }

    #[test]
    fn restore_keeps_firing_and_drops_pending() {
        let f = firing(5, 1.0, Some(5));
        assert_eq!(restored(f.clone()), f);
        let p = InstanceState { phase: Phase::Pending { since_ms: 5 }, value: 1.0, last_notified_ms: Some(2) };
        let r = restored(p);
        assert_eq!(r.phase, Phase::Inactive);
        assert_eq!(r.last_notified_ms, Some(2));
    }

    #[test]
    fn parses_and_validates_a_rules_file() {
        let text = r#"
            interval_secs = 15
            notify = false

            [[rule]]
            id = "source_stale_bms"
            description = "BMS muet"
            expr = 'source_last_update_age_seconds{source=~"bms_.*"}'
            above = 30.0
            clear = 20.0
            for_secs = 60
            severity = "warning"
        "#;
        let f = parse_rules(text, &["soc_low"]).expect("valide");
        assert_eq!(f.rules.len(), 1);
        assert_eq!(f.rules[0].cooldown_secs, 900);
        assert!(!f.notify);
    }

    #[test]
    fn rejects_invalid_rules() {
        let text = r#"
            interval_secs = 1
            [[rule]]
            id = "soc_low"
            expr = "bms_soc"
            [[rule]]
            id = "Bad-Id"
            expr = "bms_soc"
            above = 1.0
            below = 2.0
            [[rule]]
            id = "dup"
            expr = "bms_soc"
            above = 10.0
            clear = 11.0
            [[rule]]
            id = "dup"
            expr = "histogram_quantile(0.9, bms_soc)"
            severity = "info"
        "#;
        let errs = parse_rules(text, &["soc_low"]).unwrap_err();
        let all = errs.join("\n");
        for needle in [
            "interval_secs",
            "réservé",
            "identifiant invalide",
            "exclusifs",
            "doit être ≤ above",
            "en double",
            "severity",
            "expr invalide",
        ] {
            assert!(all.contains(needle), "erreur attendue « {needle} » dans :\n{all}");
        }
    }

    #[test]
    fn shipped_rules_file_is_valid() {
        let text = include_str!("../../../../contrib/alert-rules.toml");
        let natives = ["cell_ovp", "cell_uvp", "cell_imbalance", "soc_low", "soc_critical",
                       "temp_high", "high_current", "pack_ovp", "pack_uvp"];
        let f = parse_rules(text, &natives).unwrap_or_else(|e| panic!("{}", e.join("\n")));
        assert!(!f.notify, "le fichier livré doit rester en observation");
        assert_eq!(f.interval_secs, 15);
        // Un équivalent pq_ par règle native, seuils entiers lus en f64.
        for n in natives {
            assert!(f.rules.iter().any(|r| r.id == format!("pq_{n}")), "pq_{n} manquant");
        }
        let hc = f.rules.iter().find(|r| r.id == "pq_high_current").unwrap();
        assert_eq!((hc.above, hc.clear, hc.for_secs), (Some(100.0), Some(95.0), 120));
    }

    #[test]
    fn routing_section_is_parsed_validated_and_optional() {
        let text = r#"
            [[rule]]
            id = "a"
            expr = "bms_soc"
            below = 20.0

            [routing]
            default_receivers = ["telegram"]
            [[routing.route]]
            name = "critique"
            matchers = ['severity="critical"']
            receivers = ["telegram", "mqtt"]
            [[routing.inhibit]]
            source = ['rule="soc_critical"']
            target = ['rule="soc_low"']
            equal = ["bms_id"]
        "#;
        let f = parse_rules(text, &[]).expect("valide");
        assert_eq!((f.routing.routes.len(), f.routing.inhibits.len()), (1, 1));
        let out = toml::to_string(&f).unwrap();
        assert_eq!(parse_rules(&out, &[]).unwrap(), f, "{out}");
        // Sans section : routage par défaut, rien d'écrit (versions existantes inchangées).
        let f = parse_rules("[[rule]]\nid = \"a\"\nexpr = \"bms_soc\"\n", &[]).unwrap();
        assert!(f.routing.is_default());
        assert!(!toml::to_string(&f).unwrap().contains("routing"));
        // Erreurs de routage remontées avec celles des règles.
        let errs = parse_rules("[routing]\ndefault_receivers = [\"sms\"]\n", &[]).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("« sms »")), "{errs:?}");
    }

    #[test]
    fn rejects_unknown_keys() {
        let errs = parse_rules("[[rule]]\nid = \"a\"\nexpr = \"bms_soc\"\nthreshold = 3\n", &[]).unwrap_err();
        assert!(errs[0].starts_with("TOML"));
    }
}
