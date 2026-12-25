//! Boucle d'évaluation des règles d'alerte PromQL et série `alerts_firing`.
//!
//! Toutes les `interval_secs` (fichier de règles, 15 s par défaut) :
//! 1. évalue chaque règle PromQL sur la base redb (vecteur instantané, sous
//!    `spawn_blocking`) ;
//! 2. fait avancer l'état de chaque instance (`alert_rules::apply`), journalise les
//!    transitions et persiste l'état (SQLite, table `alert_state`) ;
//! 3. si le fichier a `notify = true`, soumet les notifications dues au routage
//!    (`alert_routing` : silences, inhibitions, routes, Telegram, MQTT) ; sinon :
//!    observation, rien n'est envoyé ;
//! 4. écrit `alerts_firing{rule, severity, origin, <étiquettes de l'instance>}` :
//!    1 à chaque cycle tant qu'une alerte (PromQL ou native) est déclenchée, 0 une
//!    fois à son effacement.
//!
//! Base redb pas encore ouverte, requête en échec : le cycle (ou la règle) est
//! sauté sans toucher à l'état — une erreur n'est jamais lue comme une absence.

use crate::bridges::alert_routing::{html_escape, NoteKind};
use crate::bridges::alert_rules::{self, EventKind, RulesFile};
use crate::bridges::alerts::{make_note, AlertEngine, DbOp, JournalEntry, ORIGIN_BMS, ORIGIN_PROMQL};
use crate::state::AppState;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{debug, info, warn};

/// Nom de la série des alertes déclenchées (convention Prometheus `ALERTS`).
pub const FIRING_METRIC: &str = "alerts_firing";

/// Résultat d'une règle : clé d'instance → valeur, ou message d'erreur.
type RuleResult = Result<HashMap<String, f64>, String>;

/// Évalue toutes les règles à `now_ms` (synchrone : à lancer sous `spawn_blocking`).
fn evaluate_all(store: &metrics_store::MetricsStore, file: &RulesFile, now_ms: i64) -> Vec<(String, RuleResult)> {
    use metrics_store::promql::{parse_and_validate, Evaluator};
    let reader = store.reader();
    let ev = Evaluator::new(&reader);
    file.rules
        .iter()
        .map(|r| {
            let res = parse_and_validate(&r.expr)
                .map_err(|e| e.message())
                .and_then(|expr| ev.eval_instant(&expr, now_ms).map_err(|e| e.message()))
                .map(|samples| {
                    samples
                        .into_iter()
                        .map(|s| (alert_rules::instance_key(&s.labels), s.value))
                        .collect::<HashMap<_, _>>()
                });
            (r.id.clone(), res)
        })
        .collect()
}

/// `bms_id=0x01, source=…` pour les messages.
fn labels_text(labels: &BTreeMap<String, String>) -> String {
    labels.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")
}

/// Transition PromQL à journaliser (journal système) et, si `send`, à router.
struct Notice {
    kind:        EventKind,
    rule:        String,
    description: String,
    severity:    String,
    labels:      BTreeMap<String, String>,
    value:       f64,
    since_ms:    i64,
    send:        bool,
}

/// Un cycle PromQL : évaluation, transitions, journal, notifications.
async fn promql_cycle(engine: &Arc<AlertEngine>, store: Arc<metrics_store::MetricsStore>) {
    let Some(file) = engine.promql.lock().unwrap().file.clone() else {
        return;
    };
    if file.rules.is_empty() {
        return;
    }
    let now_ms = chrono::Utc::now().timestamp_millis();
    let t0 = Instant::now();
    let eval_file = file.clone();
    let results = match tokio::task::spawn_blocking(move || evaluate_all(&store, &eval_file, now_ms)).await {
        Ok(r) => r,
        Err(e) => {
            warn!("Règles PromQL : évaluation en échec ({e}) — cycle sauté");
            return;
        }
    };
    let duration_ms = t0.elapsed().as_millis() as u64;

    let mut ops = Vec::new();
    let mut notices = Vec::new();
    {
        let mut p = engine.promql.lock().unwrap();
        // Fichier relu pendant l'évaluation : résultats d'anciennes règles, jetés.
        if !p.file.as_ref().is_some_and(|f| Arc::ptr_eq(f, &file)) {
            return;
        }
        p.last_eval_ms = Some(now_ms);
        p.last_eval_duration_ms = Some(duration_ms);
        for (rule, (id, res)) in file.rules.iter().zip(results) {
            debug_assert_eq!(rule.id, id);
            let observed = match res {
                Ok(o) => {
                    p.eval_errors.remove(&id);
                    o
                }
                Err(msg) => {
                    if p.eval_errors.get(&id) != Some(&msg) {
                        warn!(rule = %id, "Règle PromQL en échec : {msg} — état inchangé");
                    }
                    p.eval_errors.insert(id, msg);
                    continue;
                }
            };
            let instances = p.instances.entry(id.clone()).or_default();
            for ch in alert_rules::apply(rule, instances, &observed, now_ms) {
                if let Some(t) = &ch.transition {
                    let labels = alert_rules::key_labels(&ch.instance);
                    ops.push(DbOp::Event(JournalEntry {
                        origin:      ORIGIN_PROMQL,
                        bms_address: 0,
                        rule_id:     id.clone(),
                        description: if rule.description.is_empty() { id.clone() } else { rule.description.clone() },
                        severity:    rule.severity.clone(),
                        event:       t.kind.journal_event(),
                        value:       t.value,
                        labels:      ch.instance.clone(),
                    }));
                    notices.push(Notice {
                        kind:        t.kind,
                        rule:        id.clone(),
                        description: if rule.description.is_empty() { id.clone() } else { rule.description.clone() },
                        severity:    rule.severity.clone(),
                        labels,
                        value:       t.value,
                        since_ms:    if t.kind == EventKind::Fired { now_ms } else { 0 },
                        send:        t.notify && file.notify && !rule.observation,
                    });
                }
                ops.push(match ch.state {
                    Some(s) => DbOp::Upsert {
                        origin: ORIGIN_PROMQL,
                        rule_id: id.clone(),
                        instance: ch.instance,
                        state: s,
                    },
                    None => DbOp::Delete { rule_id: id.clone(), instance: ch.instance },
                });
            }
            if instances.is_empty() {
                p.instances.remove(&id);
            }
        }
    }
    engine.persist(ops).await;

    let mut notes = Vec::new();
    for n in notices {
        let (icon, action) = match n.kind {
            EventKind::Fired => ("🔴", "DÉCLENCHÉE"),
            EventKind::Resolved => ("✅", "EFFACÉE"),
        };
        let where_ = if n.labels.is_empty() { String::new() } else { format!(" — {}", labels_text(&n.labels)) };
        let msg = format!(
            "{icon} Alerte {action}{}\nRègle : {}\nValeur : {:.2}\nSévérité : {}",
            html_escape(&where_),
            html_escape(&n.description),
            n.value,
            html_escape(&n.severity),
        );
        if n.send {
            info!("[PromQL] {msg}");
            let kind = match n.kind {
                EventKind::Fired => NoteKind::Fired,
                EventKind::Resolved => NoteKind::Resolved,
            };
            notes.push(make_note(kind, &n.rule, &n.description, &n.severity, ORIGIN_PROMQL, n.labels, n.value, n.since_ms));
        } else {
            info!("[PromQL] {msg} (sans notification : observation ou cooldown)");
        }
    }
    engine.route_notes(notes).await;
}

/// Étiquettes de chaque série `alerts_firing` à 1 (clé : identifiant de série).
fn firing_series(engine: &AlertEngine) -> BTreeMap<String, Vec<(String, String)>> {
    let mut out = BTreeMap::new();
    let mut add = |rule: &str, severity: &str, origin: &str, labels: BTreeMap<String, String>| {
        let mut l: Vec<(String, String)> = vec![
            ("rule".into(), rule.to_string()),
            ("severity".into(), severity.to_string()),
            ("origin".into(), origin.to_string()),
        ];
        // Les étiquettes de l'alerte priment sur une homonyme de l'instance.
        l.extend(
            labels
                .into_iter()
                .filter(|(k, _)| !matches!(k.as_str(), "rule" | "severity" | "origin" | "__name__")),
        );
        let id = format!("{rule}|{}", l.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(","));
        out.insert(id, l);
    };
    for (rule, severity, addr) in engine.native_firing() {
        let mut labels = BTreeMap::new();
        labels.insert("bms_id".to_string(), format!("0x{addr:02x}"));
        add(rule, severity, ORIGIN_BMS, labels);
    }
    let p = engine.promql.lock().unwrap();
    if let Some(file) = &p.file {
        for rule in &file.rules {
            let Some(m) = p.instances.get(&rule.id) else { continue };
            for (key, s) in m {
                if matches!(s.phase, alert_rules::Phase::Firing { .. }) {
                    add(&rule.id, &rule.severity, ORIGIN_PROMQL, alert_rules::key_labels(key));
                }
            }
        }
    }
    out
}

/// Boucle principale (infinie : lancée par `spawn_critical`).
pub async fn run_promql_alerts(state: AppState, engine: Arc<AlertEngine>) {
    info!("Évaluation des règles d'alerte PromQL et série {FIRING_METRIC} démarrées");
    // Séries à 1 au cycle précédent : celles qui disparaissent passent à 0 une fois.
    let mut prev: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    loop {
        let interval = engine
            .promql
            .lock()
            .unwrap()
            .file
            .as_ref()
            .map_or(alert_rules::DEFAULT_INTERVAL_SECS, |f| f.interval_secs);
        tokio::time::sleep(Duration::from_secs(interval)).await;

        let Some(store) = state.metrics_store() else {
            debug!("Règles PromQL : base redb pas encore ouverte — cycle sauté");
            continue;
        };
        promql_cycle(&engine, store.clone()).await;

        let current = firing_series(&engine);
        let ts = chrono::Utc::now().timestamp_millis();
        let writer = store.writer();
        let write = |labels: &[(String, String)], v: f64| {
            let sample = labels
                .iter()
                .fold(metrics_store::Sample::new(FIRING_METRIC, ts, v), |s, (k, val)| s.with_label(k, val));
            // try_write : jamais bloquant ; file pleine ou arrêt → point perdu.
            let _ = writer.try_write(sample);
        };
        for labels in current.values() {
            write(labels, 1.0);
        }
        for (id, labels) in &prev {
            if !current.contains_key(id) {
                write(labels, 0.0);
            }
        }
        prev = current;
    }
}
