//! Moteur d'alertes avec hysteresis, durée minimale ("for:"), journal SQLite,
//! notifications Telegram/SMTP.
//!
//! ## Architecture
//!
//! - [`AlertEngine`] évalue chaque snapshot contre les règles configurées.
//! - Chaque règle a un seuil de déclenchement et un seuil d'effacement (hysteresis).
//! - `min_duration` : la condition doit rester vraie pendant X secondes avant de déclencher.
//! - Les événements sont journalisés dans SQLite (table `alert_events`).
//! - Les notifications sont envoyées par Telegram avec cooldown.
//! - Les méthodes `query_events`, `count_stats`, `acknowledge` permettent l'accès API.
//! - Règles PromQL : logique dans `alert_rules`, boucle dans `alerts_promql`, état et
//!   journal communs ici. Les règles en vigueur sont la dernière version de la table
//!   `alert_rule_versions` ; le fichier `[alerts] rules_file` y est importé (premier
//!   démarrage, puis « Relire le fichier »), la page Alertes y enregistre ses versions.
//! - L'état « déclenchée » et le cooldown de chaque instance (natives comprises) sont
//!   persistés dans la table `alert_state` et relus au démarrage : le redémarrage
//!   quotidien ne renvoie plus une alerte déjà notifiée.

use crate::bridges::alert_rules::{self, InstanceState, Phase, RuleCfg, RulesFile};
use crate::config::AlertsConfig;
use crate::state::AppState;
use daly_bms_core::types::BmsSnapshot;
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

/// Identifiants des règles BMS natives ([`build_rules`]), réservés : une règle
/// PromQL ne peut pas les reprendre.
pub const NATIVE_RULE_IDS: [&str; 9] = [
    "cell_ovp", "cell_uvp", "cell_imbalance", "soc_low", "soc_critical",
    "temp_high", "high_current", "pack_ovp", "pack_uvp",
];

/// Origine d'un événement ou d'un état : règle BMS native ou règle PromQL.
pub const ORIGIN_BMS: &str = "bms";
pub const ORIGIN_PROMQL: &str = "promql";

/// Origine d'une version des règles PromQL (table `alert_rule_versions`).
pub const VERSION_FROM_FILE: &str = "fichier";
pub const VERSION_FROM_EDITOR: &str = "editeur";
pub const VERSION_FROM_RESTORE: &str = "restauration";

/// Versions conservées ; les plus anciennes sont supprimées au-delà.
const MAX_RULE_VERSIONS: i64 = 200;

/// En-tête des versions enregistrées depuis la page Alertes.
const EDITOR_HEADER: &str = "# Règles d'alerte PromQL — version enregistrée depuis la page Alertes.\n\
# Format et sémantique : contrib/alert-rules.toml, docs/alertes.md § 14.\n\n";

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Étiquette d'instance d'une règle native, au format des métriques (`bms_id="0x01"`).
fn native_instance(addr: u8) -> String {
    let mut l = BTreeMap::new();
    l.insert("bms_id".to_string(), format!("0x{addr:02x}"));
    alert_rules::instance_key(&l)
}

fn native_addr(instance: &str) -> Option<u8> {
    let labels = alert_rules::key_labels(instance);
    let id = labels.get("bms_id")?;
    u8::from_str_radix(id.strip_prefix("0x")?, 16).ok()
}

// =============================================================================
// Types publics pour l'API REST
// =============================================================================

/// Un événement d'alerte journalisé dans SQLite.
#[derive(Debug, Clone, Serialize)]
pub struct AlertEventRow {
    pub id:              i64,
    /// Adresse du BMS (règles natives) ; 0 pour une règle PromQL.
    pub bms_address:     u8,
    pub rule_id:         String,
    pub description:     String,
    pub severity:        String,
    pub event:           String,
    pub value:           f64,
    pub timestamp:       String,
    pub acknowledged:    bool,
    pub acknowledged_at: Option<String>,
    /// `bms` ou `promql`.
    pub origin:          String,
    /// Étiquettes de l'instance (objet JSON) ; vide pour les événements antérieurs.
    pub labels:          String,
}

/// Ligne à écrire dans le journal.
#[derive(Debug, Clone)]
pub(crate) struct JournalEntry {
    pub origin:      &'static str,
    pub bms_address: u8,
    pub rule_id:     String,
    pub description: String,
    pub severity:    String,
    pub event:       &'static str,
    pub value:       f64,
    pub labels:      String,
}

/// Écriture SQLite groupée (une transaction par lot, sous `spawn_blocking`).
#[derive(Debug, Clone)]
pub(crate) enum DbOp {
    Event(JournalEntry),
    Upsert { origin: &'static str, rule_id: String, instance: String, state: InstanceState },
    Delete { rule_id: String, instance: String },
}

/// Une version des règles PromQL (table `alert_rule_versions`).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RulesVersion {
    pub id:          i64,
    pub saved_at_ms: i64,
    /// `fichier`, `editeur` ou `restauration`.
    pub origin:      String,
    pub note:        String,
    pub rules:       i64,
}

/// Règles PromQL chargées et état de leurs instances.
#[derive(Default)]
pub(crate) struct PromqlRules {
    /// Chemin du fichier (`[alerts] rules_file`) ; vide = désactivé.
    pub path:         String,
    /// Règles en vigueur ; `None` = évaluation PromQL désactivée.
    pub file:         Option<Arc<RulesFile>>,
    /// Version en vigueur (table `alert_rule_versions`).
    pub version:      Option<RulesVersion>,
    pub loaded_at_ms: Option<i64>,
    /// Erreurs du dernier chargement refusé (règles précédentes conservées).
    pub load_error:   Option<Vec<String>>,
    /// rule_id → clé d'instance → état.
    pub instances:    HashMap<String, HashMap<String, InstanceState>>,
    pub last_eval_ms: Option<i64>,
    pub last_eval_duration_ms: Option<u64>,
    /// rule_id → erreur de la dernière évaluation.
    pub eval_errors:  HashMap<String, String>,
}

/// Lecture du fichier de règles. `Ok(None)` : chemin vide ou fichier absent
/// (évaluation PromQL désactivée).
pub fn load_rules_file(path: &str) -> Result<Option<RulesFile>, Vec<String>> {
    read_rules_file(path).map(|o| o.map(|(_, f)| f))
}

/// Comme [`load_rules_file`], avec le texte du fichier (conservé tel quel dans
/// la version importée, commentaires compris).
fn read_rules_file(path: &str) -> Result<Option<(String, RulesFile)>, Vec<String>> {
    if path.is_empty() {
        return Ok(None);
    }
    match std::fs::read_to_string(path) {
        Ok(text) => alert_rules::parse_rules(&text, &NATIVE_RULE_IDS).map(|f| Some((text, f))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(vec![format!("lecture de {path} : {e}")]),
    }
}

/// Valide des règles venues de la page Alertes et produit le texte TOML de la
/// version : même format et même validation qu'un fichier de règles (le texte
/// produit est relu par [`alert_rules::parse_rules`]).
pub fn render_rules(file: &RulesFile) -> Result<(String, RulesFile), Vec<String>> {
    alert_rules::validate(file, &NATIVE_RULE_IDS)?;
    let body = toml::to_string(file).map_err(|e| vec![format!("TOML : {e}")])?;
    let text = format!("{EDITOR_HEADER}{body}");
    let parsed = alert_rules::parse_rules(&text, &NATIVE_RULE_IDS)?;
    Ok((text, parsed))
}

/// Règles PromQL qui s'appliqueraient au démarrage, pour `--check-config` :
/// dernière version enregistrée dans la base des alertes, sinon le fichier.
/// `Ok(None)` : évaluation PromQL désactivée.
pub fn describe_active_rules(cfg: &AlertsConfig) -> Result<Option<String>, Vec<String>> {
    if cfg.rules_file.is_empty() {
        return Ok(None);
    }
    if !cfg.db_path.is_empty() && std::path::Path::new(&cfg.db_path).exists() {
        let conn = Connection::open_with_flags(&cfg.db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| vec![format!("lecture de {} : {e}", cfg.db_path)])?;
        let has_table: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'alert_rule_versions'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| vec![format!("lecture de {} : {e}", cfg.db_path)])?
            > 0;
        if has_table {
            if let Some((v, text)) = latest_version(&conn).map_err(|e| vec![format!("lecture des versions : {e}")])? {
                let f = alert_rules::parse_rules(&text, &NATIVE_RULE_IDS)
                    .map_err(|errs| errs.into_iter().map(|e| format!("version n°{} : {e}", v.id)).collect::<Vec<_>>())?;
                return Ok(Some(format!(
                    "{} règle(s), notify = {} (version n°{} du {}, origine {}, base {})",
                    f.rules.len(), f.notify, v.id, fmt_ms_utc(v.saved_at_ms), v.origin, cfg.db_path
                )));
            }
        }
    }
    Ok(read_rules_file(&cfg.rules_file)?.map(|(_, f)| {
        format!(
            "{} règle(s), notify = {} ({}, importé comme première version au démarrage)",
            f.rules.len(), f.notify, cfg.rules_file
        )
    }))
}

fn fmt_ms_utc(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| ms.to_string())
}

/// État d'une règle PromQL pour l'API.
#[derive(Debug, Clone, Serialize)]
pub struct PromqlRuleStatus {
    #[serde(flatten)]
    pub rule:      RuleCfg,
    pub error:     Option<String>,
    pub instances: Vec<InstanceStatus>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstanceStatus {
    pub labels: BTreeMap<String, String>,
    #[serde(flatten)]
    pub state:  InstanceState,
}

/// Règle native pour l'API : condition, réglages et BMS sur lesquels elle est
/// déclenchée.
#[derive(Debug, Clone, Serialize)]
pub struct NativeRuleStatus {
    pub id:            &'static str,
    pub description:   &'static str,
    pub severity:      &'static str,
    pub condition:     NativeCondition,
    /// Durée minimale de la condition avant déclenchement (0 = immédiat).
    pub for_secs:      u64,
    pub cooldown_secs: u64,
    pub firing:        Vec<String>,
}

/// Condition d'une règle native, pour l'affichage seulement : l'évaluation reste
/// dans les closures `trigger` et `clear`, écrites à côté dans `build_rules`.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct NativeCondition {
    /// `"above"` ou `"below"`, comme les règles PromQL.
    pub cmp:       &'static str,
    pub threshold: f32,
    /// Seuil d'effacement (strict, comme la closure `clear`).
    pub clear:     f32,
    pub unit:      &'static str,
    /// Donnée lue par la règle.
    pub source:    &'static str,
    /// Expression PromQL qui lit la même donnée (valeurs en direct sur la page
    /// « Règles en graphe »).
    pub expr:      &'static str,
}

/// Réponse de `GET /api/v1/alerts/rules`.
#[derive(Debug, Clone, Serialize)]
pub struct AlertRulesStatus {
    pub rules_file:     String,
    /// Règles PromQL chargées et évaluées.
    pub enabled:        bool,
    /// `false` = observation (journal et `alerts_firing`, aucune notification).
    pub notify:         bool,
    /// Jeton et chat Telegram renseignés (aucune valeur exposée).
    pub telegram:       bool,
    pub interval_secs:  u64,
    pub loaded_at_ms:   Option<i64>,
    pub load_error:     Option<Vec<String>>,
    pub last_eval_ms:   Option<i64>,
    pub last_eval_duration_ms: Option<u64>,
    /// Version des règles PromQL en vigueur.
    pub version:        Option<RulesVersion>,
    pub promql:         Vec<PromqlRuleStatus>,
    pub native:         Vec<NativeRuleStatus>,
}

/// Compteurs agrégés pour le dashboard.
#[derive(Debug, Clone, Serialize)]
pub struct AlertStats {
    pub total:           i64,
    pub triggered:       i64,
    pub cleared:         i64,
    pub critical:        i64,
    pub warning:         i64,
    pub unacknowledged:  i64,
}

// =============================================================================
// Règles d'alerte
// =============================================================================

/// Sévérité d'une alerte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Critical,
}

impl Severity {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::Warning  => "warning",
            Self::Critical => "critical",
        }
    }
}

/// État d'une règle pour une clé (adresse BMS, rule_id).
#[derive(Debug, Clone, Default)]
struct RuleState {
    /// Règle actuellement déclenchée (même si le cooldown a retenu la notification).
    active:          bool,
    /// Début du déclenchement en cours (horodatage Unix ms, persisté).
    active_since_ms: i64,
    /// Valeur au déclenchement.
    value:           f64,
    /// Dernière notification envoyée (horodatage Unix ms, persisté : cooldown).
    last_notified_ms: Option<i64>,
    /// Instant où la condition a commencé à être vraie (pour `min_duration`,
    /// non persisté : l'attente repart de zéro après un redémarrage).
    pending_since:   Option<Instant>,
}

impl RuleState {
    fn persisted(&self) -> InstanceState {
        InstanceState {
            phase: if self.active {
                Phase::Firing { since_ms: self.active_since_ms }
            } else {
                Phase::Inactive
            },
            value: self.value,
            last_notified_ms: self.last_notified_ms,
        }
    }
}

/// Contexte d'évaluation passé à chaque règle.
pub struct AlertContext<'a> {
    pub snap:             &'a BmsSnapshot,
    pub cfg:              &'a AlertsConfig,
    /// Courant SmartShunt (A) — positif = charge, négatif = décharge.
    pub shunt_current_a:  Option<f32>,
}

/// Closure type pour évaluer si une règle se déclenche : retourne la valeur si vraie.
pub type AlertTriggerFn = Box<dyn Fn(&AlertContext) -> Option<f32> + Send + Sync>;
/// Closure type pour évaluer si une règle se ré-arme.
pub type AlertClearFn = Box<dyn Fn(&AlertContext) -> bool + Send + Sync>;

/// Définition d'une règle d'alerte.
pub struct AlertRule {
    pub id:           &'static str,
    pub description:  &'static str,
    pub severity:     Severity,
    pub cooldown:     Duration,
    /// Durée minimale pendant laquelle la condition doit rester vraie avant de déclencher.
    /// `None` = déclencher immédiatement (comportement legacy).
    pub min_duration: Option<Duration>,
    /// Condition affichée (API et page « Règles en graphe ») ; doit décrire
    /// `trigger` et `clear`.
    pub condition:    NativeCondition,
    pub trigger:      AlertTriggerFn,
    pub clear:        AlertClearFn,
}

// =============================================================================
// AlertEngine
// =============================================================================

pub struct AlertEngine {
    rules:  Vec<AlertRule>,
    states: Mutex<HashMap<(u8, &'static str), RuleState>>,
    db:     Mutex<Connection>,
    pub cfg: AlertsConfig,
    pub(crate) promql: Mutex<PromqlRules>,
    /// Sérialise les changements de version (import, enregistrement, restauration).
    rules_edit: Mutex<()>,
}

/// Événement d'une règle native, collecté sous le verrou puis traité hors verrou.
struct NativeEvent {
    addr:        u8,
    rule_id:     &'static str,
    description: &'static str,
    severity:    &'static str,
    value:       f32,
    triggered:   bool,
    notify:      bool,
    state:       InstanceState,
}

impl AlertEngine {
    /// Crée le moteur d'alertes, initialise la base SQLite, relit l'état persisté
    /// et charge le fichier de règles PromQL (absent ou invalide : évaluation
    /// PromQL désactivée, jamais d'échec du service pour autant).
    pub fn new(cfg: AlertsConfig) -> anyhow::Result<Arc<Self>> {
        let db = Connection::open(&cfg.db_path)?;
        // Audit 2026-06 §10 : WAL (les lectures API ne bloquent plus l'INSERT
        // d'un orage d'alertes, et inversement) + busy_timeout (un verrou
        // transitoire attend au lieu d'échouer en SQLITE_BUSY).
        db.busy_timeout(std::time::Duration::from_millis(5000))?;
        let journal_mode: String =
            db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("wal") {
            warn!(mode = %journal_mode, "SQLite alertes : WAL indisponible — mode conservé");
        }
        init_db(&db)?;

        let rules = build_rules(&cfg);
        let persisted = load_states(&db)?;

        // ── État des règles natives ─────────────────────────────────────────
        let mut states: HashMap<(u8, &'static str), RuleState> = HashMap::new();
        for (origin, rule_id, instance, s) in &persisted {
            if origin != ORIGIN_BMS {
                continue;
            }
            let (Some(rule), Some(addr)) =
                (rules.iter().find(|r| r.id == rule_id), native_addr(instance))
            else {
                continue;
            };
            let s = alert_rules::restored(s.clone());
            let (active, since) = match s.phase {
                Phase::Firing { since_ms } => (true, since_ms),
                _ => (false, 0),
            };
            states.insert(
                (addr, rule.id),
                RuleState {
                    active,
                    active_since_ms: since,
                    value: s.value,
                    last_notified_ms: s.last_notified_ms,
                    pending_since: None,
                },
            );
        }
        let native_firing = states.values().filter(|s| s.active).count();

        // ── Règles PromQL ───────────────────────────────────────────────────
        let mut promql = PromqlRules { path: cfg.rules_file.clone(), ..Default::default() };
        match load_startup_rules(&db, &cfg.rules_file) {
            Ok(Some((file, version))) => {
                let ids: Vec<&str> = file.rules.iter().map(|r| r.id.as_str()).collect();
                for (origin, rule_id, instance, s) in &persisted {
                    if origin != ORIGIN_PROMQL {
                        continue;
                    }
                    if ids.contains(&rule_id.as_str()) {
                        promql
                            .instances
                            .entry(rule_id.clone())
                            .or_default()
                            .insert(instance.clone(), alert_rules::restored(s.clone()));
                    } else {
                        // Règle retirée du fichier pendant l'arrêt : état oublié.
                        db.execute(
                            "DELETE FROM alert_state WHERE rule_id = ?1 AND instance = ?2",
                            params![rule_id, instance],
                        )?;
                    }
                }
                info!(
                    version = version.id,
                    origin = %version.origin,
                    rules = file.rules.len(),
                    notify = file.notify,
                    interval_secs = file.interval_secs,
                    "Règles d'alerte PromQL chargées"
                );
                promql.file = Some(Arc::new(file));
                promql.version = Some(version);
                promql.loaded_at_ms = Some(now_ms());
            }
            Ok(None) => info!(
                path = %cfg.rules_file,
                "Règles d'alerte PromQL : aucun fichier — évaluation PromQL désactivée"
            ),
            Err(errs) => {
                for e in &errs {
                    warn!("Règles d'alerte PromQL : {e}");
                }
                warn!(path = %cfg.rules_file, "Règles d'alerte PromQL invalides ou illisibles — évaluation PromQL désactivée");
                promql.load_error = Some(errs);
            }
        }
        let promql_firing = promql
            .instances
            .values()
            .flat_map(|m| m.values())
            .filter(|s| matches!(s.phase, Phase::Firing { .. }))
            .count();
        if native_firing + promql_firing > 0 {
            info!(native_firing, promql_firing, "Alertes déclenchées relues depuis SQLite");
        }

        let engine = Arc::new(Self {
            rules,
            states: Mutex::new(states),
            db:     Mutex::new(db),
            cfg,
            promql: Mutex::new(promql),
            rules_edit: Mutex::new(()),
        });
        Ok(engine)
    }

    /// Évalue toutes les règles sur un snapshot et envoie les notifications.
    ///
    /// `shunt_current_a` : courant SmartShunt courant (None si non disponible).
    ///
    /// Chaque déclenchement est journalisé, même quand le cooldown retient la
    /// notification (docs/alertes.md : le journal n'est pas soumis au cooldown).
    pub async fn evaluate(self: &Arc<Self>, snap: &BmsSnapshot, shunt_current_a: Option<f32>) {
        let ctx = AlertContext { snap, cfg: &self.cfg, shunt_current_a };
        let now = now_ms();

        // Collecter les actions (sans tenir le Mutex pendant les await)
        let mut events: Vec<NativeEvent> = Vec::new();

        {
            let mut states = self.states.lock().unwrap();
            for rule in &self.rules {
                let key   = (snap.address, rule.id);
                let state = states.entry(key).or_default();

                if !state.active {
                    if let Some(value) = (rule.trigger)(&ctx) {
                        // Sans durée minimale : déclenchement immédiat ; sinon la
                        // condition doit tenir `min_duration` (timer pending).
                        let due = match rule.min_duration {
                            Some(min_dur) => {
                                let ps = state.pending_since.get_or_insert_with(Instant::now);
                                ps.elapsed() >= min_dur
                            }
                            None => true,
                        };
                        if due {
                            state.active          = true;
                            state.active_since_ms = now;
                            state.value           = value as f64;
                            state.pending_since   = None;
                            let cooldown_ms = rule.cooldown.as_millis() as i64;
                            let notify = state
                                .last_notified_ms
                                .is_none_or(|t| now.saturating_sub(t) >= cooldown_ms);
                            if notify {
                                state.last_notified_ms = Some(now);
                            }
                            events.push(NativeEvent {
                                addr: snap.address,
                                rule_id: rule.id,
                                description: rule.description,
                                severity: rule.severity.as_str(),
                                value,
                                triggered: true,
                                notify,
                                state: state.persisted(),
                            });
                        }
                    } else {
                        // Condition non vraie → réinitialiser le timer pending
                        state.pending_since = None;
                    }
                } else if (rule.clear)(&ctx) {
                    state.active        = false;
                    state.pending_since = None;
                    events.push(NativeEvent {
                        addr: snap.address,
                        rule_id: rule.id,
                        description: rule.description,
                        severity: rule.severity.as_str(),
                        value: 0.0,
                        triggered: false,
                        notify: true,
                        state: state.persisted(),
                    });
                }
            }
        } // Mutex relâché ici

        if events.is_empty() {
            return;
        }

        // Journal + état persisté (une transaction), puis notifications hors du lock
        let mut ops = Vec::with_capacity(events.len() * 2);
        for ev in &events {
            let instance = native_instance(ev.addr);
            ops.push(DbOp::Event(JournalEntry {
                origin:      ORIGIN_BMS,
                bms_address: ev.addr,
                rule_id:     ev.rule_id.to_string(),
                description: ev.description.to_string(),
                severity:    ev.severity.to_string(),
                event:       if ev.triggered { "triggered" } else { "cleared" },
                value:       ev.value as f64,
                labels:      instance.clone(),
            }));
            ops.push(DbOp::Upsert {
                origin: ORIGIN_BMS,
                rule_id: ev.rule_id.to_string(),
                instance,
                state: ev.state.clone(),
            });
        }
        self.persist(ops).await;

        for ev in events {
            let icon   = if ev.triggered { "🔴" } else { "✅" };
            let action = if ev.triggered { "DÉCLENCHÉE" } else { "EFFACÉE" };
            let msg = format!(
                "{} Alerte {} — BMS {:#04x}\nRègle : {}\nValeur : {:.2}\nSévérité : {}",
                icon, action, ev.addr, ev.description, ev.value, ev.severity
            );
            if !ev.notify {
                info!("{msg} (notification retenue : cooldown)");
                continue;
            }
            info!("{}", msg);
            self.notify_telegram(&msg).await;
        }
    }

    /// Envoie un message Telegram si le canal est configuré.
    pub(crate) async fn notify_telegram(&self, msg: &str) {
        if !self.cfg.telegram_token.is_empty() && !self.cfg.telegram_chat_id.is_empty() {
            if let Err(e) = send_telegram(&self.cfg.telegram_token, &self.cfg.telegram_chat_id, msg).await {
                error!("Telegram erreur : {:?}", e);
            }
        }
    }

    /// Écrit un lot (journal + état) dans une transaction. I/O SQLite déportée en
    /// `spawn_blocking` (audit 2026-06 §10) : l'INSERT bloquait un worker tokio
    /// pendant l'écriture disque — sensible en cas d'orage d'alertes + disque lent.
    pub(crate) async fn persist(self: &Arc<Self>, ops: Vec<DbOp>) {
        if ops.is_empty() {
            return;
        }
        let engine = self.clone();
        let res = tokio::task::spawn_blocking(move || {
            let mut db = engine.db.lock().unwrap();
            apply_ops(&mut db, &ops)
        })
        .await;
        match res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => error!("AlertEngine : écriture SQLite en échec : {e}"),
            Err(e) => error!("AlertEngine : tâche blocking en échec : {e}"),
        }
    }

    /// Règles natives actuellement déclenchées : (rule_id, sévérité, adresse BMS).
    pub(crate) fn native_firing(&self) -> Vec<(&'static str, &'static str, u8)> {
        let states = self.states.lock().unwrap();
        let mut out: Vec<_> = states
            .iter()
            .filter(|(_, s)| s.active)
            .filter_map(|((addr, id), _)| {
                let rule = self.rules.iter().find(|r| r.id == *id)?;
                Some((rule.id, rule.severity.as_str(), *addr))
            })
            .collect();
        out.sort();
        out
    }

    /// Importe le fichier de règles PromQL (`[alerts] rules_file`) comme nouvelle
    /// version et l'applique. Fichier absent, illisible ou invalide : erreurs
    /// renvoyées, règles en vigueur conservées. Synchrone (I/O disque et SQLite) :
    /// à appeler sous `spawn_blocking`.
    pub fn reload_promql_rules(&self) -> Result<RulesVersion, Vec<String>> {
        let path = self.cfg.rules_file.clone();
        let res = match read_rules_file(&path) {
            Ok(Some((text, file))) => self.commit_version(VERSION_FROM_FILE, &path, text, file),
            Ok(None) => Err(vec![if path.is_empty() {
                "[alerts] rules_file est vide".to_string()
            } else {
                format!("{path} introuvable")
            }]),
            Err(errs) => Err(errs),
        };
        if let Err(errs) = &res {
            self.promql.lock().unwrap().load_error = Some(errs.clone());
        }
        res
    }

    /// Enregistre des règles venues de la page Alertes comme nouvelle version et
    /// les applique. Règles invalides : erreurs renvoyées, rien n'est enregistré.
    pub fn save_promql_rules(&self, file: RulesFile, note: &str) -> Result<RulesVersion, Vec<String>> {
        if self.cfg.rules_file.is_empty() {
            return Err(vec!["[alerts] rules_file est vide : règles PromQL désactivées".into()]);
        }
        let (text, file) = render_rules(&file)?;
        self.commit_version(VERSION_FROM_EDITOR, note, text, file)
    }

    /// Rétablit une version antérieure : copiée comme nouvelle version, puis appliquée.
    pub fn restore_promql_rules(&self, id: i64) -> Result<RulesVersion, Vec<String>> {
        if self.cfg.rules_file.is_empty() {
            return Err(vec!["[alerts] rules_file est vide : règles PromQL désactivées".into()]);
        }
        let found = {
            let db = self.db.lock().unwrap();
            version_by_id(&db, id).map_err(|e| vec![format!("lecture de la version n°{id} : {e}")])?
        };
        let Some((_, text)) = found else {
            return Err(vec![format!("version n°{id} introuvable")]);
        };
        let file = alert_rules::parse_rules(&text, &NATIVE_RULE_IDS)
            .map_err(|errs| errs.into_iter().map(|e| format!("version n°{id} : {e}")).collect::<Vec<_>>())?;
        self.commit_version(VERSION_FROM_RESTORE, &format!("version n°{id}"), text, file)
    }

    /// Versions enregistrées, de la plus récente à la plus ancienne.
    pub fn rules_versions(&self, limit: i64) -> Result<Vec<RulesVersion>, String> {
        let db = self.db.lock().unwrap();
        list_versions(&db, limit).map_err(|e| e.to_string())
    }

    /// Texte TOML d'une version.
    pub fn rules_version_text(&self, id: i64) -> Result<Option<(RulesVersion, String)>, String> {
        let db = self.db.lock().unwrap();
        version_by_id(&db, id).map_err(|e| e.to_string())
    }

    /// Enregistre `text` comme nouvelle version (sauf s'il est identique à la
    /// dernière) puis applique `file`. Les instances des règles retirées sont
    /// oubliées (mémoire et SQLite).
    fn commit_version(&self, origin: &str, note: &str, text: String, file: RulesFile) -> Result<RulesVersion, Vec<String>> {
        let _edit = self.rules_edit.lock().unwrap();
        let version = {
            let db = self.db.lock().unwrap();
            let latest = latest_version(&db).map_err(|e| vec![format!("lecture des versions : {e}")])?;
            match latest {
                Some((v, t)) if t == text => v,
                _ => insert_version(&db, origin, note, file.rules.len() as i64, &text)
                    .map_err(|e| vec![format!("enregistrement de la version : {e}")])?,
            }
        };
        let n = file.rules.len();
        let removed: Vec<(String, String)> = {
            let mut p = self.promql.lock().unwrap();
            let keep: Vec<&str> = file.rules.iter().map(|r| r.id.as_str()).collect();
            let gone: Vec<String> =
                p.instances.keys().filter(|id| !keep.contains(&id.as_str())).cloned().collect();
            let mut removed = Vec::new();
            for id in gone {
                if let Some(m) = p.instances.remove(&id) {
                    removed.extend(m.into_keys().map(|inst| (id.clone(), inst)));
                }
            }
            p.eval_errors.retain(|id, _| keep.contains(&id.as_str()));
            info!(
                version = version.id, origin = %version.origin, rules = n, notify = file.notify,
                "Règles d'alerte PromQL appliquées"
            );
            p.file = Some(Arc::new(file));
            p.version = Some(version.clone());
            p.loaded_at_ms = Some(now_ms());
            p.load_error = None;
            removed
        };
        if !removed.is_empty() {
            let ops: Vec<DbOp> = removed
                .into_iter()
                .map(|(rule_id, instance)| DbOp::Delete { rule_id, instance })
                .collect();
            let mut db = self.db.lock().unwrap();
            if let Err(e) = apply_ops(&mut db, &ops) {
                error!("AlertEngine : purge des états retirés en échec : {e}");
            }
        }
        Ok(version)
    }

    /// État des règles (PromQL et natives) pour l'API.
    pub fn rules_status(&self) -> AlertRulesStatus {
        let p = self.promql.lock().unwrap();
        let promql: Vec<PromqlRuleStatus> = p
            .file
            .as_ref()
            .map(|f| {
                f.rules
                    .iter()
                    .map(|r| {
                        let mut instances: Vec<InstanceStatus> = p
                            .instances
                            .get(&r.id)
                            .map(|m| {
                                m.iter()
                                    .map(|(k, s)| InstanceStatus {
                                        labels: alert_rules::key_labels(k),
                                        state:  s.clone(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        instances.sort_by(|a, b| a.labels.cmp(&b.labels));
                        PromqlRuleStatus {
                            rule: r.clone(),
                            error: p.eval_errors.get(&r.id).cloned(),
                            instances,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let firing = self.native_firing();
        let native: Vec<NativeRuleStatus> = self
            .rules
            .iter()
            .map(|r| NativeRuleStatus {
                id:            r.id,
                description:   r.description,
                severity:      r.severity.as_str(),
                condition:     r.condition,
                for_secs:      r.min_duration.map_or(0, |d| d.as_secs()),
                cooldown_secs: r.cooldown.as_secs(),
                firing:        firing
                    .iter()
                    .filter(|(id, _, _)| *id == r.id)
                    .map(|(_, _, addr)| format!("0x{addr:02x}"))
                    .collect(),
            })
            .collect();
        AlertRulesStatus {
            rules_file:    p.path.clone(),
            enabled:       p.file.is_some(),
            notify:        p.file.as_ref().is_some_and(|f| f.notify),
            telegram:      !self.cfg.telegram_token.is_empty() && !self.cfg.telegram_chat_id.is_empty(),
            interval_secs: p.file.as_ref().map_or(alert_rules::DEFAULT_INTERVAL_SECS, |f| f.interval_secs),
            loaded_at_ms:  p.loaded_at_ms,
            load_error:    p.load_error.clone(),
            last_eval_ms:  p.last_eval_ms,
            last_eval_duration_ms: p.last_eval_duration_ms,
            version:       p.version.clone(),
            promql,
            native,
        }
    }

    // -------------------------------------------------------------------------
    // Méthodes publiques pour l'API REST
    // -------------------------------------------------------------------------

    /// Liste les événements avec pagination et filtres optionnels.
    /// Retourne (total_count, events).
    pub fn query_events(
        &self,
        limit:         usize,
        offset:        usize,
        only_active:   bool,
        severity_filter: Option<String>,
        origin_filter: Option<&'static str>,
    ) -> rusqlite::Result<(i64, Vec<AlertEventRow>)> {
        let db = self.db.lock().unwrap();

        let mut where_parts: Vec<String> = Vec::new();
        if only_active {
            where_parts.push("event = 'triggered'".to_string());
        }
        if let Some(ref sev) = severity_filter {
            where_parts.push(format!("severity = '{}'", sev.replace('\'', "''")));
        }
        // Valeur prise dans les constantes ORIGIN_* (jamais une saisie brute).
        if let Some(origin) = origin_filter {
            where_parts.push(format!("origin = '{origin}'"));
        }
        let where_clause = if where_parts.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", where_parts.join(" AND "))
        };

        let count: i64 = db.query_row(
            &format!("SELECT COUNT(*) FROM alert_events {}", where_clause),
            [],
            |r| r.get(0),
        )?;

        let mut stmt = db.prepare(&format!(
            "SELECT id, bms_address, rule_id, description, severity, event, value, \
                    timestamp, acknowledged, acknowledged_at, origin, labels \
             FROM alert_events {} \
             ORDER BY timestamp DESC, id DESC \
             LIMIT {} OFFSET {}",
            where_clause, limit, offset
        ))?;

        let rows = stmt.query_map([], |row| {
            Ok(AlertEventRow {
                id:              row.get(0)?,
                bms_address:     row.get::<_, i64>(1)? as u8,
                rule_id:         row.get(2)?,
                description:     row.get(3)?,
                severity:        row.get(4)?,
                event:           row.get(5)?,
                value:           row.get(6)?,
                timestamp:       row.get(7)?,
                acknowledged:    row.get::<_, i64>(8)? != 0,
                acknowledged_at: row.get(9)?,
                origin:          row.get(10)?,
                labels:          row.get(11)?,
            })
        })?.collect::<rusqlite::Result<Vec<_>>>()?;

        Ok((count, rows))
    }

    /// Compteurs agrégés pour le dashboard, toutes origines ou une seule.
    pub fn count_stats(&self, origin_filter: Option<&'static str>) -> rusqlite::Result<AlertStats> {
        let db = self.db.lock().unwrap();

        // Valeur prise dans les constantes ORIGIN_* (jamais une saisie brute).
        let origin = origin_filter.map(|o| format!(" AND origin = '{o}'")).unwrap_or_default();
        let q = |cond: &str| -> rusqlite::Result<i64> {
            db.query_row(
                &format!("SELECT COUNT(*) FROM alert_events WHERE {cond}{origin}"),
                [],
                |r| r.get(0),
            )
        };

        Ok(AlertStats {
            total:          q("1 = 1")?,
            triggered:      q("event = 'triggered'")?,
            cleared:        q("event = 'cleared'")?,
            critical:       q("severity = 'critical'")?,
            warning:        q("severity = 'warning'")?,
            unacknowledged: q("acknowledged = 0 AND event = 'triggered'")?,
        })
    }

    /// Marque une alerte comme acquittée. Retourne `true` si l'enregistrement existe.
    pub fn acknowledge(&self, id: i64) -> rusqlite::Result<bool> {
        let db = self.db.lock().unwrap();
        let n = db.execute(
            "UPDATE alert_events \
             SET acknowledged = 1, acknowledged_at = datetime('now') \
             WHERE id = ?1",
            [id],
        )?;
        Ok(n > 0)
    }
}

// =============================================================================
// Règles par défaut
// =============================================================================

fn dur_opt(secs: u64) -> Option<Duration> {
    if secs > 0 { Some(Duration::from_secs(secs)) } else { None }
}

/// Courant de décharge (A, ≥ 0) : SmartShunt en priorité, sinon courant du BMS ;
/// 0 en charge (courant positif).
fn discharge_current_a(ctx: &AlertContext) -> f32 {
    let i = ctx.shunt_current_a.unwrap_or(ctx.snap.dc.current);
    (-i).max(0.0)
}

/// Condition affichée d'une règle native (voir [`NativeCondition`]).
fn cond(
    cmp: &'static str, threshold: f32, clear: f32,
    unit: &'static str, source: &'static str, expr: &'static str,
) -> NativeCondition {
    NativeCondition { cmp, threshold, clear, unit, source, expr }
}

fn build_rules(cfg: &AlertsConfig) -> Vec<AlertRule> {
    let t = cfg.thresholds.clone();

    vec![
        // ── Règles cellule BMS ────────────────────────────────────────────────
        AlertRule {
            id:           "cell_ovp",
            description:  "Sur-tension cellule",
            severity:     Severity::Critical,
            cooldown:     Duration::from_secs(300),
            min_duration: None,
            condition:    cond("above", t.cell_ovp_v, t.cell_ovp_v - 0.05, "V", "tension cellule max du BMS", "bms_max_cell_voltage"),
            trigger: Box::new(move |ctx| {
                let v = ctx.snap.system.max_cell_voltage;
                if v > ctx.cfg.thresholds.cell_ovp_v { Some(v) } else { None }
            }),
            clear: Box::new(move |ctx| {
                ctx.snap.system.max_cell_voltage < t.cell_ovp_v - 0.05
            }),
        },
        AlertRule {
            id:           "cell_uvp",
            description:  "Sous-tension cellule",
            severity:     Severity::Critical,
            cooldown:     Duration::from_secs(300),
            min_duration: None,
            condition:    cond("below", t.cell_uvp_v, t.cell_uvp_v + 0.05, "V", "tension cellule min du BMS", "bms_min_cell_voltage"),
            trigger: Box::new(|ctx| {
                let v = ctx.snap.system.min_cell_voltage;
                if v < ctx.cfg.thresholds.cell_uvp_v { Some(v) } else { None }
            }),
            clear: Box::new(|ctx| {
                ctx.snap.system.min_cell_voltage > ctx.cfg.thresholds.cell_uvp_v + 0.05
            }),
        },
        AlertRule {
            id:           "cell_imbalance",
            description:  "Déséquilibre cellules",
            severity:     Severity::Warning,
            cooldown:     Duration::from_secs(600),
            min_duration: None,
            condition:    cond("above", t.cell_delta_mv, t.cell_delta_mv - 10.0, "mV", "écart entre cellules du BMS", "bms_cell_delta_mv"),
            trigger: Box::new(|ctx| {
                let d = ctx.snap.system.cell_delta_mv();
                if d > ctx.cfg.thresholds.cell_delta_mv { Some(d) } else { None }
            }),
            clear: Box::new(|ctx| {
                ctx.snap.system.cell_delta_mv() < ctx.cfg.thresholds.cell_delta_mv - 10.0
            }),
        },

        // ── Règles ESS niveau pack ────────────────────────────────────────────
        AlertRule {
            id:           "soc_low",
            description:  "SOC bas",
            severity:     Severity::Warning,
            cooldown:     Duration::from_secs(900),
            min_duration: dur_opt(cfg.soc_low_for_secs),
            condition:    cond("below", t.soc_low_percent, t.soc_low_percent + 5.0, "%", "SOC du BMS", "bms_soc"),
            trigger: Box::new(|ctx| {
                let s = ctx.snap.soc;
                if s < ctx.cfg.thresholds.soc_low_percent { Some(s) } else { None }
            }),
            clear: Box::new(|ctx| {
                ctx.snap.soc > ctx.cfg.thresholds.soc_low_percent + 5.0
            }),
        },
        AlertRule {
            id:           "soc_critical",
            description:  "SOC critique",
            severity:     Severity::Critical,
            cooldown:     Duration::from_secs(300),
            min_duration: dur_opt(cfg.soc_critical_for_secs),
            condition:    cond("below", t.soc_critical_percent, t.soc_critical_percent + 2.0, "%", "SOC du BMS", "bms_soc"),
            trigger: Box::new(|ctx| {
                let s = ctx.snap.soc;
                if s < ctx.cfg.thresholds.soc_critical_percent { Some(s) } else { None }
            }),
            clear: Box::new(|ctx| {
                ctx.snap.soc > ctx.cfg.thresholds.soc_critical_percent + 2.0
            }),
        },
        AlertRule {
            id:           "temp_high",
            description:  "Sur-température batterie",
            severity:     Severity::Critical,
            cooldown:     Duration::from_secs(300),
            min_duration: dur_opt(cfg.temp_high_for_secs),
            condition:    cond("above", t.temp_high_c, t.temp_high_c - 2.0, "°C", "température cellule max du BMS", "bms_temp_max"),
            trigger: Box::new(|ctx| {
                let t = ctx.snap.system.max_cell_temperature;
                if t > ctx.cfg.thresholds.temp_high_c { Some(t) } else { None }
            }),
            clear: Box::new(|ctx| {
                ctx.snap.system.max_cell_temperature < ctx.cfg.thresholds.temp_high_c - 2.0
            }),
        },
        AlertRule {
            id:           "high_current",
            description:  "Sur-courant décharge",
            severity:     Severity::Warning,
            cooldown:     Duration::from_secs(60),
            min_duration: dur_opt(cfg.current_high_for_secs),
            condition:    cond("above", t.current_high_a, t.current_high_a - 5.0, "A", "courant de décharge (SmartShunt, sinon BMS)", "-venus_shunt_current_a"),
            // Décharge seulement (courant négatif, convention Victron) : la valeur absolue
            // déclenchait l'alerte sur la charge solaire (> 100 A à midi).
            trigger: Box::new(|ctx| {
                let c = discharge_current_a(ctx);
                if c > ctx.cfg.thresholds.current_high_a { Some(c) } else { None }
            }),
            clear: Box::new(|ctx| {
                discharge_current_a(ctx) < ctx.cfg.thresholds.current_high_a - 5.0
            }),
        },
        AlertRule {
            id:           "pack_ovp",
            description:  "Tension pack trop haute",
            severity:     Severity::Critical,
            cooldown:     Duration::from_secs(300),
            min_duration: dur_opt(cfg.voltage_for_secs),
            condition:    cond("above", t.pack_ovp_v, t.pack_ovp_v - 0.5, "V", "tension du pack", "bms_voltage"),
            trigger: Box::new(|ctx| {
                let v = ctx.snap.dc.voltage;
                if v > ctx.cfg.thresholds.pack_ovp_v { Some(v) } else { None }
            }),
            clear: Box::new(|ctx| {
                ctx.snap.dc.voltage < ctx.cfg.thresholds.pack_ovp_v - 0.5
            }),
        },
        AlertRule {
            id:           "pack_uvp",
            description:  "Tension pack trop basse",
            severity:     Severity::Critical,
            cooldown:     Duration::from_secs(300),
            min_duration: dur_opt(cfg.voltage_for_secs),
            condition:    cond("below", t.pack_uvp_v, t.pack_uvp_v + 0.5, "V", "tension du pack", "bms_voltage"),
            trigger: Box::new(|ctx| {
                let v = ctx.snap.dc.voltage;
                if v < ctx.cfg.thresholds.pack_uvp_v { Some(v) } else { None }
            }),
            clear: Box::new(|ctx| {
                ctx.snap.dc.voltage > ctx.cfg.thresholds.pack_uvp_v + 0.5
            }),
        },
    ]
}

// =============================================================================
// Notifications
// =============================================================================

pub(crate) async fn send_telegram(token: &str, chat_id: &str, message: &str) -> anyhow::Result<()> {
    // Client borné et réutilisé (audit 2026-06 §6) : appelé depuis la boucle
    // de l'AlertEngine — sans timeout, une connexion gelée vers Telegram
    // suspendait l'évaluation des alertes.
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_else(|e| {
                tracing::warn!("client Telegram : builder en échec ({e}) — fallback sans timeouts");
                reqwest::Client::new()
            })
    });
    let url = format!("https://api.telegram.org/bot{}/sendMessage", token);
    client
        .post(&url)
        .json(&serde_json::json!({
            "chat_id":    chat_id,
            "text":       message,
            "parse_mode": "HTML",
        }))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

// =============================================================================
// Initialisation SQLite
// =============================================================================

fn init_db(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS alert_events (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            bms_address     INTEGER NOT NULL,
            rule_id         TEXT    NOT NULL,
            description     TEXT    NOT NULL DEFAULT '',
            severity        TEXT    NOT NULL DEFAULT 'warning',
            event           TEXT    NOT NULL,
            value           REAL    NOT NULL,
            timestamp       TEXT    NOT NULL,
            acknowledged    INTEGER NOT NULL DEFAULT 0,
            acknowledged_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_alert_ts
            ON alert_events(timestamp);
        CREATE INDEX IF NOT EXISTS idx_alert_bms_rule
            ON alert_events(bms_address, rule_id);
        CREATE INDEX IF NOT EXISTS idx_alert_event
            ON alert_events(event);
        CREATE INDEX IF NOT EXISTS idx_alert_ack
            ON alert_events(acknowledged);
    ")?;

    // Migration pour les bases existantes (ADD COLUMN échoue silencieusement si déjà là)
    let _ = conn.execute("ALTER TABLE alert_events ADD COLUMN description TEXT NOT NULL DEFAULT ''", []);
    let _ = conn.execute("ALTER TABLE alert_events ADD COLUMN severity TEXT NOT NULL DEFAULT 'warning'", []);
    let _ = conn.execute("ALTER TABLE alert_events ADD COLUMN acknowledged INTEGER NOT NULL DEFAULT 0", []);
    let _ = conn.execute("ALTER TABLE alert_events ADD COLUMN acknowledged_at TEXT", []);
    let _ = conn.execute("ALTER TABLE alert_events ADD COLUMN origin TEXT NOT NULL DEFAULT 'bms'", []);
    let _ = conn.execute("ALTER TABLE alert_events ADD COLUMN labels TEXT NOT NULL DEFAULT ''", []);

    // État courant des instances (déclenchée + cooldown), relu au démarrage.
    // Une ligne par (règle, instance) ; les identifiants natifs et PromQL sont
    // disjoints (validation du fichier de règles).
    conn.execute_batch("
        CREATE INDEX IF NOT EXISTS idx_alert_origin
            ON alert_events(origin);
        CREATE TABLE IF NOT EXISTS alert_state (
            rule_id          TEXT    NOT NULL,
            instance         TEXT    NOT NULL,
            origin           TEXT    NOT NULL,
            phase            TEXT    NOT NULL,
            since_ms         INTEGER NOT NULL DEFAULT 0,
            last_notified_ms INTEGER,
            value            REAL    NOT NULL DEFAULT 0,
            PRIMARY KEY (rule_id, instance)
        );
        -- Versions des règles PromQL ; la plus récente est en vigueur.
        CREATE TABLE IF NOT EXISTS alert_rule_versions (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            saved_at_ms INTEGER NOT NULL,
            origin      TEXT    NOT NULL,
            note        TEXT    NOT NULL DEFAULT '',
            rule_count  INTEGER NOT NULL,
            toml        TEXT    NOT NULL
        );
    ")?;

    Ok(())
}

/// Règles PromQL au démarrage : dernière version enregistrée ; sans version, le
/// fichier est importé comme première version. `Ok(None)` : chemin vide, ou ni
/// version ni fichier (évaluation PromQL désactivée).
fn load_startup_rules(conn: &Connection, path: &str) -> Result<Option<(RulesFile, RulesVersion)>, Vec<String>> {
    if path.is_empty() {
        return Ok(None);
    }
    if let Some((v, text)) = latest_version(conn).map_err(|e| vec![format!("lecture des versions : {e}")])? {
        let file = alert_rules::parse_rules(&text, &NATIVE_RULE_IDS)
            .map_err(|errs| errs.into_iter().map(|e| format!("version n°{} : {e}", v.id)).collect::<Vec<_>>())?;
        return Ok(Some((file, v)));
    }
    let Some((text, file)) = read_rules_file(path)? else {
        return Ok(None);
    };
    let v = insert_version(conn, VERSION_FROM_FILE, path, file.rules.len() as i64, &text)
        .map_err(|e| vec![format!("enregistrement de la version : {e}")])?;
    Ok(Some((file, v)))
}

fn version_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(RulesVersion, String)> {
    Ok((
        RulesVersion {
            id:          r.get(0)?,
            saved_at_ms: r.get(1)?,
            origin:      r.get(2)?,
            note:        r.get(3)?,
            rules:       r.get(4)?,
        },
        r.get(5)?,
    ))
}

fn latest_version(conn: &Connection) -> rusqlite::Result<Option<(RulesVersion, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, saved_at_ms, origin, note, rule_count, toml FROM alert_rule_versions \
         ORDER BY id DESC LIMIT 1",
    )?;
    let mut rows = stmt.query_map([], version_row)?;
    rows.next().transpose()
}

fn version_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<(RulesVersion, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, saved_at_ms, origin, note, rule_count, toml FROM alert_rule_versions WHERE id = ?1",
    )?;
    let mut rows = stmt.query_map(params![id], version_row)?;
    rows.next().transpose()
}

fn list_versions(conn: &Connection, limit: i64) -> rusqlite::Result<Vec<RulesVersion>> {
    let mut stmt = conn.prepare(
        "SELECT id, saved_at_ms, origin, note, rule_count, toml FROM alert_rule_versions \
         ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![limit.clamp(1, MAX_RULE_VERSIONS)], version_row)?
        .map(|r| r.map(|(v, _)| v))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Insère une version et supprime les plus anciennes au-delà de
/// [`MAX_RULE_VERSIONS`], dans une transaction.
fn insert_version(conn: &Connection, origin: &str, note: &str, rules: i64, toml: &str) -> rusqlite::Result<RulesVersion> {
    let saved_at_ms = now_ms();
    let note: String = note.chars().take(200).collect();
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| {
        conn.execute(
            "INSERT INTO alert_rule_versions (saved_at_ms, origin, note, rule_count, toml) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![saved_at_ms, origin, note, rules, toml],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "DELETE FROM alert_rule_versions WHERE id <= ?1",
            params![id - MAX_RULE_VERSIONS],
        )?;
        Ok(RulesVersion { id, saved_at_ms, origin: origin.to_string(), note: note.clone(), rules })
    })();
    match res {
        Ok(v) => {
            conn.execute_batch("COMMIT")?;
            Ok(v)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

/// Relit la table `alert_state` : (origin, rule_id, instance, état).
fn load_states(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String, InstanceState)>> {
    let mut stmt = conn.prepare(
        "SELECT origin, rule_id, instance, phase, since_ms, last_notified_ms, value FROM alert_state",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let phase: String = r.get(3)?;
            let since_ms: i64 = r.get(4)?;
            let phase = match phase.as_str() {
                "firing" => Phase::Firing { since_ms },
                "pending" => Phase::Pending { since_ms },
                _ => Phase::Inactive,
            };
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                InstanceState { phase, value: r.get(6)?, last_notified_ms: r.get(5)? },
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// SQLite range NaN en NULL, refusé par les colonnes `value REAL NOT NULL` (et
/// une valeur refusée ferait échouer tout le lot) : valeur non finie → 0.
fn sql_value(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// Applique un lot d'écritures dans une transaction.
fn apply_ops(conn: &mut Connection, ops: &[DbOp]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    for op in ops {
        match op {
            DbOp::Event(e) => {
                tx.execute(
                    "INSERT INTO alert_events \
                     (bms_address, rule_id, description, severity, event, value, timestamp, origin, labels) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'), ?7, ?8)",
                    params![e.bms_address, e.rule_id, e.description, e.severity, e.event, sql_value(e.value), e.origin, e.labels],
                )?;
            }
            DbOp::Upsert { origin, rule_id, instance, state } => {
                let (phase, since_ms) = match state.phase {
                    Phase::Firing { since_ms } => ("firing", since_ms),
                    Phase::Pending { since_ms } => ("pending", since_ms),
                    Phase::Inactive => ("inactive", 0),
                };
                tx.execute(
                    "INSERT INTO alert_state \
                     (rule_id, instance, origin, phase, since_ms, last_notified_ms, value) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                     ON CONFLICT(rule_id, instance) DO UPDATE SET \
                     origin = excluded.origin, phase = excluded.phase, since_ms = excluded.since_ms, \
                     last_notified_ms = excluded.last_notified_ms, value = excluded.value",
                    params![rule_id, instance, origin, phase, since_ms, state.last_notified_ms, sql_value(state.value)],
                )?;
            }
            DbOp::Delete { rule_id, instance } => {
                tx.execute(
                    "DELETE FROM alert_state WHERE rule_id = ?1 AND instance = ?2",
                    params![rule_id, instance],
                )?;
            }
        }
    }
    tx.commit()
}

// =============================================================================
// Tâche principale
// =============================================================================

/// Démarre la boucle d'évaluation en arrière-plan.
/// Accepte un `Arc<AlertEngine>` déjà créé (partagé avec l'API REST via AppState).
///
/// Consomme le canal mpsc dédié `alert_tx`/`rx` (rempli par
/// `AppState::on_snapshot`) — et non plus le broadcast WebSocket : un abonné
/// permanent rendait la garde `receiver_count()` de `on_snapshot` toujours
/// vraie et forçait un clone de tous les snapshots à chaque poll, même sans
/// client WS (churn mémoire continu, cf. docs/diagnostic-depannage.md §17).
pub async fn run_alert_engine(
    state: AppState,
    engine: Arc<AlertEngine>,
    mut rx: tokio::sync::mpsc::Receiver<BmsSnapshot>,
) {
    info!(db = %engine.cfg.db_path, "AlertEngine démarré");

    // `recv()` ne retourne `None` que si tous les Sender sont droppés — le
    // clone détenu par AppState vit aussi longtemps que le process, la boucle
    // est donc effectivement infinie (compatible spawn_critical).
    while let Some(snap) = rx.recv().await {
        let shunt_current_a = state.venus_smartshunt_get().await
            .and_then(|s| s.current_a);
        engine.evaluate(&snap, shunt_current_a).await;
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Base SQLite et fichier de règles temporaires, supprimés en fin de test.
    struct Tmp(std::path::PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("alerts-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
        fn cfg(&self, rules: Option<&str>) -> AlertsConfig {
            let rules_file = self.0.join("rules.toml");
            if let Some(text) = rules {
                std::fs::write(&rules_file, text).unwrap();
            }
            AlertsConfig {
                db_path: self.0.join("alerts.db").to_string_lossy().into_owned(),
                rules_file: rules_file.to_string_lossy().into_owned(),
                ..Default::default()
            }
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const RULES: &str = r#"
        notify = false
        [[rule]]
        id = "pq_soc_low"
        expr = "bms_soc"
        below = 20
        clear = 25
    "#;

    #[test]
    fn native_ids_match_built_rules() {
        let ids: Vec<&str> = build_rules(&AlertsConfig::default()).iter().map(|r| r.id).collect();
        assert_eq!(ids, NATIVE_RULE_IDS);
    }

    #[test]
    fn native_conditions_are_consistent() {
        for r in build_rules(&AlertsConfig::default()) {
            let c = r.condition;
            match c.cmp {
                "above" => assert!(c.clear < c.threshold, "{} : clear du mauvais côté", r.id),
                "below" => assert!(c.clear > c.threshold, "{} : clear du mauvais côté", r.id),
                other => panic!("{} : comparaison inconnue {other}", r.id),
            }
            assert!(!c.unit.is_empty() && !c.source.is_empty(), "{}", r.id);
            assert!(
                metrics_store::promql::parse_and_validate(c.expr).is_ok(),
                "{} : expression PromQL invalide {}", r.id, c.expr
            );
        }
    }

    #[test]
    fn native_instance_roundtrip() {
        assert_eq!(native_instance(1), r#"{"bms_id":"0x01"}"#);
        assert_eq!(native_addr(&native_instance(0x2a)), Some(0x2a));
        assert_eq!(native_addr("{}"), None);
    }

    #[test]
    fn state_is_restored_after_restart() {
        let tmp = Tmp::new("restore");
        let cfg = tmp.cfg(Some(RULES));
        {
            let e = AlertEngine::new(cfg.clone()).unwrap();
            assert!(e.rules_status().enabled);
            let firing = |since_ms| InstanceState {
                phase: Phase::Firing { since_ms },
                value: 1.0,
                last_notified_ms: Some(since_ms),
            };
            let ops = vec![
                DbOp::Upsert { origin: ORIGIN_BMS, rule_id: "cell_ovp".into(), instance: native_instance(1), state: firing(10) },
                DbOp::Upsert { origin: ORIGIN_PROMQL, rule_id: "pq_soc_low".into(), instance: native_instance(3), state: firing(20) },
                DbOp::Upsert {
                    origin: ORIGIN_PROMQL,
                    rule_id: "pq_soc_low".into(),
                    instance: native_instance(2),
                    state: InstanceState { phase: Phase::Pending { since_ms: 5 }, value: 19.0, last_notified_ms: None },
                },
                DbOp::Upsert { origin: ORIGIN_PROMQL, rule_id: "retiree".into(), instance: "{}".into(), state: firing(30) },
                DbOp::Event(JournalEntry {
                    origin: ORIGIN_PROMQL,
                    bms_address: 0,
                    rule_id: "pq_soc_low".into(),
                    description: "SOC bas".into(),
                    severity: "warning".into(),
                    event: "triggered",
                    value: f64::NAN,
                    labels: native_instance(3),
                }),
            ];
            apply_ops(&mut e.db.lock().unwrap(), &ops).unwrap();
        }

        let e = AlertEngine::new(cfg).unwrap();
        assert_eq!(e.native_firing(), vec![("cell_ovp", "critical", 1)]);
        let st = e.rules_status();
        let pq = &st.promql[0];
        assert_eq!(pq.instances.len(), 2);
        let phases: Vec<_> = pq.instances.iter().map(|i| i.state.phase).collect();
        assert!(phases.contains(&Phase::Firing { since_ms: 20 }));
        assert!(phases.contains(&Phase::Inactive), "attente repartie de zéro");
        // Ligne d'une règle retirée du fichier : supprimée au démarrage.
        let n: i64 = e.db.lock().unwrap()
            .query_row("SELECT COUNT(*) FROM alert_state WHERE rule_id = 'retiree'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
        // Valeur NaN journalisée comme 0 (colonne NOT NULL), origine et étiquettes lues.
        let (_, rows) = e.query_events(10, 0, false, None, Some(ORIGIN_PROMQL)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value, 0.0);
        assert_eq!(rows[0].labels, native_instance(3));
        assert_eq!(e.count_stats(Some(ORIGIN_BMS)).unwrap().total, 0);
        assert_eq!(e.count_stats(None).unwrap().total, 1);
    }

    #[test]
    fn missing_or_invalid_rules_file_disables_promql_only() {
        let tmp = Tmp::new("files");
        let e = AlertEngine::new(tmp.cfg(None)).unwrap();
        let st = e.rules_status();
        assert!(!st.enabled);
        assert!(st.load_error.is_none());
        assert!(e.reload_promql_rules().is_err(), "fichier absent : refusé");

        let e = AlertEngine::new(tmp.cfg(Some("[[rule]]\nid = \"x\"\nexpr = \"rate(\"\n"))).unwrap();
        let st = e.rules_status();
        assert!(!st.enabled);
        assert!(st.load_error.is_some());
        assert_eq!(st.native.len(), 9, "règles natives toujours actives");

        // Fichier corrigé : relu sans redémarrage.
        std::fs::write(tmp.0.join("rules.toml"), RULES).unwrap();
        assert_eq!(e.reload_promql_rules().map(|v| v.rules), Ok(1));
        let st = e.rules_status();
        assert!(st.enabled && st.load_error.is_none());

        // Fichier de nouveau cassé : refusé, règles en vigueur conservées.
        std::fs::write(tmp.0.join("rules.toml"), "interval_secs = 0").unwrap();
        assert!(e.reload_promql_rules().is_err());
        let st = e.rules_status();
        assert!(st.enabled);
        assert_eq!(st.promql.len(), 1);
        assert!(st.load_error.is_some());
    }

    #[test]
    fn rule_versions_save_restore_and_restart() {
        let tmp = Tmp::new("versions");
        let cfg = tmp.cfg(Some(RULES));
        let e = AlertEngine::new(cfg.clone()).unwrap();
        // Premier démarrage : le fichier devient la version 1.
        let v1 = e.rules_status().version.unwrap();
        assert_eq!((v1.id, v1.origin.as_str(), v1.rules), (1, VERSION_FROM_FILE, 1));

        // Enregistrement depuis la page : nouvelle version, appliquée.
        let mut f = load_rules_file(&cfg.rules_file).unwrap().unwrap();
        f.rules[0].below = Some(18.0);
        f.rules.push(RuleCfg {
            id: "pq_temp".into(),
            description: "Température".into(),
            expr: r#"source_last_update_age_seconds{source=~"bms_.*"}"#.into(),
            above: Some(45.0),
            below: None,
            clear: Some(43.0),
            for_secs: 60,
            severity: "critical".into(),
            cooldown_secs: 300,
        });
        let v2 = e.save_promql_rules(f.clone(), "seuil 18").unwrap();
        assert_eq!((v2.id, v2.origin.as_str(), v2.rules, v2.note.as_str()), (2, VERSION_FROM_EDITOR, 2, "seuil 18"));
        assert_eq!(e.rules_status().promql.len(), 2);
        // Même contenu : pas de nouvelle version.
        assert_eq!(e.save_promql_rules(f.clone(), "").unwrap().id, 2);

        // Règles invalides : refusées, version 2 conservée.
        let mut bad = f.clone();
        bad.rules[0].clear = Some(10.0);
        let errs = e.save_promql_rules(bad, "").unwrap_err();
        assert!(errs.iter().any(|m| m.contains("clear")), "{errs:?}");
        assert_eq!(e.rules_status().version.unwrap().id, 2);

        // Le texte enregistré se relit à l'identique.
        let (_, text) = e.rules_version_text(2).unwrap().unwrap();
        assert_eq!(alert_rules::parse_rules(&text, &NATIVE_RULE_IDS).unwrap(), f);

        // Redémarrage : la dernière version s'applique, pas le fichier.
        drop(e);
        let e = AlertEngine::new(cfg.clone()).unwrap();
        assert_eq!(e.rules_status().version.unwrap().id, 2);
        assert_eq!(e.rules_status().promql.len(), 2);

        // Restauration de la version 1 : copiée en version 3, appliquée.
        let v3 = e.restore_promql_rules(1).unwrap();
        assert_eq!((v3.id, v3.origin.as_str(), v3.rules), (3, VERSION_FROM_RESTORE, 1));
        assert_eq!(e.rules_status().promql.len(), 1);
        assert!(e.restore_promql_rules(99).is_err());

        // Relire le fichier : même texte que la dernière version, pas de doublon.
        assert_eq!(e.reload_promql_rules().unwrap().id, 3);
        let ids: Vec<i64> = e.rules_versions(10).unwrap().iter().map(|v| v.id).collect();
        assert_eq!(ids, vec![3, 2, 1]);

        // --check-config décrit la version en vigueur (base ouverte en lecture seule).
        let d = describe_active_rules(&cfg).unwrap().unwrap();
        assert!(d.contains("version n°3"), "{d}");
    }

    #[test]
    fn rendered_rules_roundtrip() {
        let text = include_str!("../../../../contrib/alert-rules.toml");
        let f = alert_rules::parse_rules(text, &NATIVE_RULE_IDS).unwrap();
        let (out, parsed) = render_rules(&f).unwrap();
        assert_eq!(parsed, f);
        assert!(out.starts_with("# Règles d'alerte PromQL"));
    }
}
