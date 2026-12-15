//! Routage des notifications d'alerte — configuration et logique **pure** (aucune
//! I/O), testée ci-dessous. Le moteur (`bridges/alerts.rs`) lui soumet chaque
//! notification due et envoie ce qu'elle décide (Telegram, MQTT).
//!
//! Une notification due est un déclenchement hors cooldown ou un effacement, d'une
//! règle native ou d'une règle PromQL hors observation (`notify = true`). Étapes :
//!
//! 1. **silence** : une notification dont les étiquettes satisfont tous les filtres
//!    d'un silence actif n'est pas envoyée ;
//! 2. **inhibition** : un déclenchement dont les étiquettes satisfont `target` n'est
//!    pas envoyé tant qu'une autre alerte déclenchée satisfait `source`, avec les
//!    mêmes valeurs pour les étiquettes `equal` ;
//! 3. **routes** : parcourues dans l'ordre ; la première dont les filtres sont
//!    satisfaits prend la notification, les suivantes aussi si elle a
//!    `continue = true`. Aucune route : récepteurs par défaut (`default_receivers`) ;
//! 4. **groupement** : avec `group_wait_secs > 0`, les notifications d'une route qui
//!    ont les mêmes valeurs pour `group_by` partent ensemble, en un message ;
//! 5. **rappel** : avec `repeat_secs > 0`, une alerte toujours déclenchée est
//!    renvoyée à cet intervalle.
//!
//! Un déclenchement retenu par un silence ou une inhibition est envoyé dès que plus
//! rien ne le retient, si l'alerte est toujours déclenchée ; s'il s'efface avant,
//! rien n'est envoyé, ni le déclenchement ni l'effacement. Le journal SQLite et la
//! série `alerts_firing` ne dépendent pas du routage.
//!
//! Étiquettes d'une alerte : `rule`, `severity`, `origin` (`bms` ou `promql`) et
//! celles de l'instance (`bms_id` pour les règles natives, étiquettes de la série
//! pour les règles PromQL).
//!
//! Sans section `[routing]`, toute notification due part immédiatement sur Telegram,
//! comme avant le routage.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};

pub const RECEIVER_TELEGRAM: &str = "telegram";
pub const RECEIVER_MQTT: &str = "mqtt";
pub const RECEIVERS: [&str; 2] = [RECEIVER_TELEGRAM, RECEIVER_MQTT];

/// Nom de la route implicite (récepteurs par défaut), réservé.
pub const DEFAULT_ROUTE: &str = "defaut";

pub const MAX_ROUTES: usize = 50;
pub const MAX_INHIBITS: usize = 50;
pub const MAX_MATCHERS: usize = 20;
pub const MAX_GROUP_BY: usize = 10;
pub const MAX_GROUP_WAIT_SECS: u64 = 3600;
/// Rappel : au moins 5 min, au plus 7 jours (0 = pas de rappel).
pub const MIN_REPEAT_SECS: u64 = 300;
pub const MAX_REPEAT_SECS: u64 = 7 * 24 * 3600;
/// Silence : de 1 min à 30 jours.
pub const MIN_SILENCE_SECS: u64 = 60;
pub const MAX_SILENCE_SECS: u64 = 30 * 24 * 3600;
pub const MAX_COMMENT_CHARS: usize = 200;
const MAX_MATCHER_CHARS: usize = 256;
/// Décisions gardées en mémoire pour la page (les plus récentes).
pub const MAX_DECISIONS: usize = 200;
/// Lignes d'un message groupé (limite Telegram : 4096 caractères).
const MAX_GROUP_LINES: usize = 30;

pub type Labels = BTreeMap<String, String>;

fn yes() -> bool { true }
fn is_true(b: &bool) -> bool { *b }
fn is_false(b: &bool) -> bool { !*b }
fn is_zero(n: &u64) -> bool { *n == 0 }
fn default_receivers() -> Vec<String> { vec![RECEIVER_TELEGRAM.to_string()] }

// =============================================================================
// Configuration (section [routing] du document des règles)
// =============================================================================

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RoutingCfg {
    /// Récepteurs des notifications qu'aucune route ne prend (vide : aucun envoi).
    #[serde(default = "default_receivers")]
    pub default_receivers: Vec<String>,
    /// Routes, parcourues dans l'ordre (`[[routing.route]]`).
    #[serde(default, rename = "route", skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<RouteCfg>,
    /// Inhibitions (`[[routing.inhibit]]`).
    #[serde(default, rename = "inhibit", skip_serializing_if = "Vec::is_empty")]
    pub inhibits: Vec<InhibitCfg>,
}

impl Default for RoutingCfg {
    fn default() -> Self {
        Self { default_receivers: default_receivers(), routes: Vec::new(), inhibits: Vec::new() }
    }
}

impl RoutingCfg {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RouteCfg {
    /// Identifiant, `[a-z][a-z0-9_]*`.
    pub name: String,
    /// Filtres d'étiquettes (`severity="critical"`, `bms_id=~"0x0[12]"`) ; vide :
    /// toutes les notifications.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matchers: Vec<String>,
    /// `telegram`, `mqtt` ; vide : les notifications prises par la route ne partent pas.
    #[serde(default)]
    pub receivers: Vec<String>,
    /// Étiquettes qui forment un groupe (vide : un seul groupe pour la route).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_by: Vec<String>,
    /// Attente avant l'envoi d'un groupe (0 : envoi immédiat, sans groupement).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub group_wait_secs: u64,
    /// Rappel tant que l'alerte reste déclenchée (0 : aucun).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub repeat_secs: u64,
    /// Envoyer les effacements.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub send_resolved: bool,
    /// Continuer vers les routes suivantes après celle-ci.
    #[serde(default, rename = "continue", skip_serializing_if = "is_false")]
    pub continue_matching: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InhibitCfg {
    /// Filtres de l'alerte qui inhibe (doit être déclenchée).
    pub source: Vec<String>,
    /// Filtres des alertes inhibées.
    pub target: Vec<String>,
    /// Étiquettes qui doivent avoir la même valeur des deux côtés.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub equal: Vec<String>,
}

// =============================================================================
// Filtres d'étiquettes
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOp {
    Eq,
    Ne,
    Re,
    NotRe,
}

/// Filtre `étiquette op "valeur"`, comme un sélecteur PromQL. Étiquette absente :
/// valeur vide. Les expressions régulières portent sur toute la valeur.
#[derive(Debug, Clone)]
pub struct Matcher {
    pub label: String,
    pub op:    MatchOp,
    pub value: String,
    re:        Option<regex::Regex>,
}

fn valid_label(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(x) if x.is_ascii_alphabetic() || x == '_')
        && s.len() <= 64
        && c.all(|x| x.is_ascii_alphanumeric() || x == '_')
}

fn valid_name(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(x) if x.is_ascii_lowercase())
        && s.len() <= 40
        && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_')
}

impl Matcher {
    /// Lit `label="v"`, `label!="v"`, `label=~"re"`, `label!~"re"`. Dans la valeur,
    /// `\"` et `\\` sont des échappements ; les autres `\` sont gardés (`\d`).
    pub fn parse(text: &str) -> Result<Self, String> {
        const HINT: &str = "attendu étiquette=\"valeur\" (opérateurs =, !=, =~, !~)";
        let s = text.trim();
        if s.len() > MAX_MATCHER_CHARS {
            return Err(format!("filtre trop long ({MAX_MATCHER_CHARS} caractères au plus)"));
        }
        let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
        let label = &s[..end];
        if !valid_label(label) {
            return Err(format!("filtre « {s} » : {HINT}"));
        }
        let rest = s[end..].trim_start();
        let (op, rest) = if let Some(r) = rest.strip_prefix("=~") {
            (MatchOp::Re, r)
        } else if let Some(r) = rest.strip_prefix("!~") {
            (MatchOp::NotRe, r)
        } else if let Some(r) = rest.strip_prefix("!=") {
            (MatchOp::Ne, r)
        } else if let Some(r) = rest.strip_prefix('=') {
            (MatchOp::Eq, r)
        } else {
            return Err(format!("filtre « {s} » : {HINT}"));
        };
        let rest = rest.trim();
        let inner = rest
            .strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
            .filter(|_| rest.len() >= 2)
            .ok_or_else(|| format!("filtre « {s} » : valeur entre guillemets doubles attendue"))?;
        let mut value = String::with_capacity(inner.len());
        let mut chars = inner.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' if matches!(chars.peek(), Some('"') | Some('\\')) => value.push(chars.next().unwrap_or('\\')),
                '"' => return Err(format!("filtre « {s} » : guillemet non échappé dans la valeur")),
                _ => value.push(c),
            }
        }
        let re = match op {
            MatchOp::Re | MatchOp::NotRe => Some(
                regex::RegexBuilder::new(&format!("^(?:{value})$"))
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| format!("filtre « {s} » : expression régulière invalide ({e})"))?,
            ),
            _ => None,
        };
        Ok(Self { label: label.to_string(), op, value, re })
    }

    pub fn matches(&self, labels: &Labels) -> bool {
        let v = labels.get(&self.label).map(String::as_str).unwrap_or("");
        match (self.op, &self.re) {
            (MatchOp::Eq, _) => v == self.value,
            (MatchOp::Ne, _) => v != self.value,
            (MatchOp::Re, Some(re)) => re.is_match(v),
            (MatchOp::NotRe, Some(re)) => !re.is_match(v),
            _ => false,
        }
    }

    /// Le filtre accepte-t-il une étiquette absente ?
    fn matches_empty(&self) -> bool {
        self.matches(&Labels::new())
    }
}

fn all_match(ms: &[Matcher], labels: &Labels) -> bool {
    ms.iter().all(|m| m.matches(labels))
}

/// Lit une liste de filtres ; erreurs préfixées par `ctx`.
fn parse_matchers(list: &[String], ctx: &str, errors: &mut Vec<String>) -> Vec<Matcher> {
    if list.len() > MAX_MATCHERS {
        errors.push(format!("{ctx} : {MAX_MATCHERS} filtres au plus"));
    }
    list.iter()
        .filter_map(|t| match Matcher::parse(t) {
            Ok(m) => Some(m),
            Err(e) => {
                errors.push(format!("{ctx} : {e}"));
                None
            }
        })
        .collect()
}

fn check_receivers(list: &[String], ctx: &str, errors: &mut Vec<String>) {
    for (i, r) in list.iter().enumerate() {
        if !RECEIVERS.contains(&r.as_str()) {
            errors.push(format!("{ctx} : récepteur « {r} » inconnu (telegram ou mqtt)"));
        } else if list[..i].contains(r) {
            errors.push(format!("{ctx} : récepteur « {r} » en double"));
        }
    }
}

fn check_labels(list: &[String], what: &str, ctx: &str, errors: &mut Vec<String>) {
    if list.len() > MAX_GROUP_BY {
        errors.push(format!("{ctx} : {what} : {MAX_GROUP_BY} étiquettes au plus"));
    }
    for (i, l) in list.iter().enumerate() {
        if !valid_label(l) {
            errors.push(format!("{ctx} : {what} : étiquette « {l} » invalide"));
        } else if list[..i].contains(l) {
            errors.push(format!("{ctx} : {what} : étiquette « {l} » en double"));
        }
    }
}

// =============================================================================
// Configuration compilée
// =============================================================================

/// Route effective (route configurée ou route par défaut), pour le routeur et l'API.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RouteSpec {
    pub name:            String,
    pub receivers:       Vec<String>,
    pub group_by:        Vec<String>,
    pub group_wait_secs: u64,
    pub repeat_secs:     u64,
    pub send_resolved:   bool,
}

#[derive(Debug, Clone)]
struct CompiledRoute {
    spec:     RouteSpec,
    matchers: Vec<Matcher>,
    cont:     bool,
}

#[derive(Debug, Clone)]
struct CompiledInhibit {
    source: Vec<Matcher>,
    target: Vec<Matcher>,
    equal:  Vec<String>,
}

/// Configuration de routage validée, filtres compilés.
#[derive(Debug, Clone)]
pub struct CompiledRouting {
    pub cfg:  RoutingCfg,
    routes:   Vec<CompiledRoute>,
    inhibits: Vec<CompiledInhibit>,
    default:  RouteSpec,
}

impl Default for CompiledRouting {
    fn default() -> Self {
        Self::compile(&RoutingCfg::default()).unwrap_or_else(|_| unreachable!("routage par défaut valide"))
    }
}

/// Valide une configuration de routage (toutes les erreurs).
pub fn validate(cfg: &RoutingCfg) -> Result<(), Vec<String>> {
    CompiledRouting::compile(cfg).map(|_| ())
}

impl CompiledRouting {
    pub fn compile(cfg: &RoutingCfg) -> Result<Self, Vec<String>> {
        let mut errors = Vec::new();
        check_receivers(&cfg.default_receivers, "routage : default_receivers", &mut errors);
        if cfg.routes.len() > MAX_ROUTES {
            errors.push(format!("routage : {MAX_ROUTES} routes au plus"));
        }
        if cfg.inhibits.len() > MAX_INHIBITS {
            errors.push(format!("routage : {MAX_INHIBITS} inhibitions au plus"));
        }
        let mut routes = Vec::new();
        for (i, r) in cfg.routes.iter().enumerate() {
            let ctx = if valid_name(&r.name) {
                format!("route « {} »", r.name)
            } else {
                errors.push(format!(
                    "route n°{} : nom « {} » invalide ([a-z][a-z0-9_]*, 40 car. max)",
                    i + 1,
                    r.name
                ));
                format!("route n°{}", i + 1)
            };
            if r.name == DEFAULT_ROUTE {
                errors.push(format!("{ctx} : nom réservé à la route par défaut"));
            } else if cfg.routes[..i].iter().any(|o| o.name == r.name) {
                errors.push(format!("{ctx} : nom en double"));
            }
            let matchers = parse_matchers(&r.matchers, &ctx, &mut errors);
            check_receivers(&r.receivers, &ctx, &mut errors);
            check_labels(&r.group_by, "group_by", &ctx, &mut errors);
            if r.group_wait_secs > MAX_GROUP_WAIT_SECS {
                errors.push(format!("{ctx} : group_wait_secs > {MAX_GROUP_WAIT_SECS}"));
            }
            if r.repeat_secs != 0 && !(MIN_REPEAT_SECS..=MAX_REPEAT_SECS).contains(&r.repeat_secs) {
                errors.push(format!(
                    "{ctx} : repeat_secs = {} : 0 (aucun rappel) ou entre {MIN_REPEAT_SECS} et {MAX_REPEAT_SECS}",
                    r.repeat_secs
                ));
            }
            routes.push(CompiledRoute {
                spec: RouteSpec {
                    name:            r.name.clone(),
                    receivers:       r.receivers.clone(),
                    group_by:        r.group_by.clone(),
                    group_wait_secs: r.group_wait_secs,
                    repeat_secs:     r.repeat_secs,
                    send_resolved:   r.send_resolved,
                },
                matchers,
                cont: r.continue_matching,
            });
        }
        let mut inhibits = Vec::new();
        for (i, x) in cfg.inhibits.iter().enumerate() {
            let ctx = format!("inhibition n°{}", i + 1);
            if x.source.is_empty() || x.target.is_empty() {
                errors.push(format!("{ctx} : source et target exigent au moins un filtre chacune"));
            }
            let source = parse_matchers(&x.source, &format!("{ctx} : source"), &mut errors);
            let target = parse_matchers(&x.target, &format!("{ctx} : target"), &mut errors);
            check_labels(&x.equal, "equal", &ctx, &mut errors);
            inhibits.push(CompiledInhibit { source, target, equal: x.equal.clone() });
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let default = RouteSpec {
            name:            DEFAULT_ROUTE.to_string(),
            receivers:       cfg.default_receivers.clone(),
            group_by:        Vec::new(),
            group_wait_secs: 0,
            repeat_secs:     0,
            send_resolved:   true,
        };
        Ok(Self { cfg: cfg.clone(), routes, inhibits, default })
    }

    /// Routes qui prennent une notification : première route satisfaite (et les
    /// suivantes tant que `continue`), sinon la route par défaut.
    pub fn select(&self, labels: &Labels) -> Vec<&RouteSpec> {
        let mut out = Vec::new();
        for r in &self.routes {
            if all_match(&r.matchers, labels) {
                out.push(&r.spec);
                if !r.cont {
                    break;
                }
            }
        }
        if out.is_empty() {
            out.push(&self.default);
        }
        out
    }

    /// Au moins une route avec rappel (le routeur doit alors suivre les alertes
    /// déclenchées même sans notification en cours).
    pub fn has_repeat(&self) -> bool {
        self.routes.iter().any(|r| r.spec.repeat_secs > 0 && !r.spec.receivers.is_empty())
    }

    /// Route effective par son nom (`defaut` compris).
    pub fn route(&self, name: &str) -> Option<&RouteSpec> {
        if name == DEFAULT_ROUTE {
            return Some(&self.default);
        }
        self.routes.iter().map(|r| &r.spec).find(|s| s.name == name)
    }

    /// Numéro (à partir de 1) de la première inhibition qui retient `target`, compte
    /// tenu des alertes déclenchées `firing` (l'alerte elle-même est ignorée).
    pub fn inhibited_by<'a>(&self, target: &Labels, firing: impl Iterator<Item = &'a Labels> + Clone) -> Option<usize> {
        self.inhibits.iter().position(|x| {
            all_match(&x.target, target)
                && firing.clone().any(|s| {
                    s != target
                        && all_match(&x.source, s)
                        && x.equal.iter().all(|l| s.get(l) == target.get(l))
                })
        }).map(|i| i + 1)
    }
}

/// Étiquettes d'une alerte : `rule`, `severity`, `origin`, puis celles de
/// l'instance (sans écraser les trois premières).
pub fn alert_labels(rule: &str, severity: &str, origin: &str, instance: &Labels) -> Labels {
    let mut l: Labels = instance
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "rule" | "severity" | "origin" | "__name__"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    l.insert("rule".into(), rule.into());
    l.insert("severity".into(), severity.into());
    l.insert("origin".into(), origin.into());
    l
}

fn group_key(group_by: &[String], labels: &Labels) -> String {
    group_by
        .iter()
        .map(|k| format!("{k}={}", labels.get(k).map(String::as_str).unwrap_or("")))
        .collect::<Vec<_>>()
        .join(",")
}

// =============================================================================
// Silences
// =============================================================================

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Silence {
    pub id:         i64,
    pub matchers:   Vec<String>,
    pub created_ms: i64,
    pub starts_ms:  i64,
    pub ends_ms:    i64,
    pub comment:    String,
}

#[derive(Debug, Clone)]
pub struct CompiledSilence {
    pub silence: Silence,
    matchers:    Vec<Matcher>,
}

impl CompiledSilence {
    pub fn new(silence: Silence) -> Result<Self, Vec<String>> {
        let matchers = validate_silence_matchers(&silence.matchers)?;
        Ok(Self { silence, matchers })
    }
    pub fn active(&self, now_ms: i64) -> bool {
        self.silence.starts_ms <= now_ms && now_ms < self.silence.ends_ms
    }
    pub fn matches(&self, labels: &Labels) -> bool {
        all_match(&self.matchers, labels)
    }
}

/// Filtres d'un silence : au moins un, dont un qui exige une valeur (un silence ne
/// peut pas tout faire taire).
pub fn validate_silence_matchers(list: &[String]) -> Result<Vec<Matcher>, Vec<String>> {
    let mut errors = Vec::new();
    if list.is_empty() {
        errors.push("silence : au moins un filtre".to_string());
    }
    let ms = parse_matchers(list, "silence", &mut errors);
    if errors.is_empty() && ms.iter().all(Matcher::matches_empty) {
        errors.push("silence : au moins un filtre doit exiger une valeur (ex. bms_id=\"0x02\")".to_string());
    }
    if errors.is_empty() { Ok(ms) } else { Err(errors) }
}

/// Valide une demande de silence (filtres, durée, commentaire).
pub fn validate_silence(matchers: &[String], duration_secs: u64, comment: &str) -> Result<(), Vec<String>> {
    let mut errors = validate_silence_matchers(matchers).err().unwrap_or_default();
    if !(MIN_SILENCE_SECS..=MAX_SILENCE_SECS).contains(&duration_secs) {
        errors.push(format!("silence : durée entre {MIN_SILENCE_SECS} s et {MAX_SILENCE_SECS} s (30 jours)"));
    }
    if comment.chars().count() > MAX_COMMENT_CHARS {
        errors.push(format!("silence : commentaire de {MAX_COMMENT_CHARS} caractères au plus"));
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

/// Premier silence actif qui couvre ces étiquettes.
pub fn silenced_by(silences: &[CompiledSilence], labels: &Labels, now_ms: i64) -> Option<i64> {
    silences.iter().find(|s| s.active(now_ms) && s.matches(labels)).map(|s| s.silence.id)
}

// =============================================================================
// Routeur
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    /// Déclenchement.
    Fired,
    /// Effacement.
    Resolved,
    /// Rappel d'une alerte toujours déclenchée.
    Reminder,
    /// Déclenchement retenu (silence, inhibition), envoyé quand plus rien ne le retient.
    Released,
}

/// Une notification d'alerte.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub kind:        NoteKind,
    /// Identité de l'alerte : règle et instance.
    pub key:         String,
    /// Étiquettes complètes (filtres).
    pub labels:      Labels,
    /// Étiquettes de l'instance (affichage).
    pub instance:    Labels,
    pub rule:        String,
    pub description: String,
    pub severity:    String,
    pub origin:      String,
    pub value:       f64,
    /// Début du déclenchement (0 si inconnu).
    pub since_ms:    i64,
}

/// Alerte déclenchée en ce moment.
#[derive(Debug, Clone)]
pub struct Firing {
    /// Déclenchement (kind `Fired`).
    pub note:     Note,
    /// `false` : règle PromQL en observation (source d'inhibition seulement).
    pub routable: bool,
}

/// Envoi décidé par le routeur.
#[derive(Debug, Clone, PartialEq)]
pub struct Dispatch {
    pub route:     String,
    pub receivers: Vec<String>,
    pub notes:     Vec<Note>,
}

/// Décision gardée pour la page Alertes.
#[derive(Debug, Clone, Serialize)]
pub struct Decision {
    pub at_ms:    i64,
    pub rule:     String,
    pub instance: Labels,
    pub kind:     NoteKind,
    pub outcome:  String,
    pub routes:   Vec<String>,
}

/// Groupe en attente, pour la page Alertes.
#[derive(Debug, Clone, Serialize)]
pub struct GroupInfo {
    pub route:  String,
    pub group:  String,
    pub due_ms: i64,
    pub notes:  usize,
}

/// Données de décision : instant, configuration, silences, alertes déclenchées.
pub struct Ctx<'a> {
    pub now_ms:   i64,
    pub routing:  &'a CompiledRouting,
    pub silences: &'a [CompiledSilence],
    pub firing:   &'a [Firing],
}

impl Ctx<'_> {
    /// Ce qui retient un déclenchement : silence, puis inhibition.
    pub fn suppression(&self, labels: &Labels) -> Option<String> {
        if let Some(id) = silenced_by(self.silences, labels, self.now_ms) {
            return Some(format!("silence n°{id}"));
        }
        self.routing
            .inhibited_by(labels, self.firing.iter().map(|f| &f.note.labels))
            .map(|n| format!("inhibition n°{n}"))
    }
}

#[derive(Debug)]
struct PendingGroup {
    due_ms:    i64,
    receivers: Vec<String>,
    notes:     Vec<Note>,
}

/// État du routeur (mémoire seulement : groupes en attente, rappels, déclenchements
/// retenus, dernières décisions). Après un redémarrage, les rappels repartent de
/// zéro et un déclenchement retenu n'est pas renvoyé.
#[derive(Debug, Default)]
pub struct RouterState {
    groups:    BTreeMap<(String, String), PendingGroup>,
    /// (alerte, route) → dernier envoi.
    reminders: HashMap<(String, String), i64>,
    /// Alerte → raison de la retenue.
    held:      HashMap<String, String>,
    log:       VecDeque<Decision>,
}

impl RouterState {
    fn record(&mut self, note: &Note, at_ms: i64, outcome: String, routes: Vec<String>) {
        if self.log.len() >= MAX_DECISIONS {
            self.log.pop_front();
        }
        self.log.push_back(Decision {
            at_ms,
            rule: note.rule.clone(),
            instance: note.instance.clone(),
            kind: note.kind,
            outcome,
            routes,
        });
    }

    /// Dernières décisions, la plus récente d'abord.
    pub fn decisions(&self) -> Vec<Decision> {
        self.log.iter().rev().cloned().collect()
    }

    /// Décision la plus récente.
    pub fn last_decision(&self) -> Option<&Decision> {
        self.log.back()
    }

    /// Rien en attente : ni groupe, ni rappel, ni déclenchement retenu.
    pub fn is_idle(&self) -> bool {
        self.groups.is_empty() && self.reminders.is_empty() && self.held.is_empty()
    }

    pub fn groups(&self) -> Vec<GroupInfo> {
        self.groups
            .iter()
            .map(|((route, group), g)| GroupInfo {
                route: route.clone(),
                group: group.clone(),
                due_ms: g.due_ms,
                notes: g.notes.len(),
            })
            .collect()
    }

    /// Raison pour laquelle un déclenchement est retenu, s'il l'est.
    pub fn held_reason(&self, key: &str) -> Option<&str> {
        self.held.get(key).map(String::as_str)
    }

    /// Notification due : déclenchement (hors cooldown) ou effacement.
    pub fn submit(&mut self, note: Note, ctx: &Ctx) -> Vec<Dispatch> {
        match note.kind {
            NoteKind::Fired | NoteKind::Released => {
                if let Some(reason) = ctx.suppression(&note.labels) {
                    self.held.insert(note.key.clone(), reason.clone());
                    self.record(&note, ctx.now_ms, format!("retenue : {reason} (envoi quand elle prendra fin)"), vec![]);
                    return Vec::new();
                }
                self.held.remove(&note.key);
                self.route(note, ctx)
            }
            NoteKind::Resolved => {
                self.reminders.retain(|(k, _), _| *k != note.key);
                if let Some(reason) = self.held.remove(&note.key) {
                    self.record(&note, ctx.now_ms, format!("non envoyée : déclenchement jamais notifié ({reason})"), vec![]);
                    return Vec::new();
                }
                // Effacement d'une alerte notifiée : seul un silence le retient.
                if let Some(id) = silenced_by(ctx.silences, &note.labels, ctx.now_ms) {
                    self.record(&note, ctx.now_ms, format!("non envoyée : silence n°{id}"), vec![]);
                    return Vec::new();
                }
                self.route(note, ctx)
            }
            NoteKind::Reminder => self.route(note, ctx),
        }
    }

    fn route(&mut self, note: Note, ctx: &Ctx) -> Vec<Dispatch> {
        let now = ctx.now_ms;
        let mut out = Vec::new();
        let mut names = Vec::new();
        let mut outcomes = Vec::new();
        for spec in ctx.routing.select(&note.labels) {
            names.push(spec.name.clone());
            if note.kind == NoteKind::Resolved && !spec.send_resolved {
                outcomes.push(format!("{} : effacement non envoyé (send_resolved = false)", spec.name));
                continue;
            }
            if spec.receivers.is_empty() {
                outcomes.push(format!("{} : aucun récepteur", spec.name));
                continue;
            }
            if matches!(note.kind, NoteKind::Fired | NoteKind::Released) && spec.repeat_secs > 0 {
                self.reminders.insert((note.key.clone(), spec.name.clone()), now);
            }
            if spec.group_wait_secs > 0 && note.kind != NoteKind::Reminder {
                let gk = (spec.name.clone(), group_key(&spec.group_by, &note.labels));
                // Déclenchée puis effacée pendant l'attente : ni l'un ni l'autre.
                if note.kind == NoteKind::Resolved {
                    if let Some(g) = self.groups.get_mut(&gk) {
                        let before = g.notes.len();
                        g.notes.retain(|n| !(n.key == note.key && n.kind != NoteKind::Resolved));
                        if g.notes.len() < before {
                            if g.notes.is_empty() {
                                self.groups.remove(&gk);
                            }
                            outcomes.push(format!("{} : déclenchement et effacement pendant l'attente, rien envoyé", spec.name));
                            continue;
                        }
                    }
                }
                let g = self.groups.entry(gk).or_insert_with(|| PendingGroup {
                    due_ms:    now + (spec.group_wait_secs as i64) * 1000,
                    receivers: spec.receivers.clone(),
                    notes:     Vec::new(),
                });
                g.notes.push(note.clone());
                outcomes.push(format!("{} : groupée, envoi vers {} à la fin de l'attente", spec.name, spec.receivers.join(", ")));
            } else {
                out.push(Dispatch { route: spec.name.clone(), receivers: spec.receivers.clone(), notes: vec![note.clone()] });
                outcomes.push(format!("{} : envoyée vers {}", spec.name, spec.receivers.join(", ")));
            }
        }
        self.record(&note, now, outcomes.join(" ; "), names);
        out
    }

    /// Tâche périodique : groupes échus, déclenchements qui ne sont plus retenus,
    /// rappels.
    pub fn tick(&mut self, ctx: &Ctx) -> Vec<Dispatch> {
        let now = ctx.now_ms;
        let mut out = Vec::new();

        let due: Vec<(String, String)> =
            self.groups.iter().filter(|(_, g)| g.due_ms <= now).map(|(k, _)| k.clone()).collect();
        for k in due {
            if let Some(g) = self.groups.remove(&k) {
                if !g.notes.is_empty() {
                    out.push(Dispatch { route: k.0, receivers: g.receivers, notes: g.notes });
                }
            }
        }

        let firing: HashMap<&str, &Firing> =
            ctx.firing.iter().filter(|f| f.routable).map(|f| (f.note.key.as_str(), f)).collect();

        // Déclenchements retenus : oubliés si l'alerte n'est plus déclenchée, envoyés
        // si plus rien ne les retient.
        let held: Vec<String> = self.held.keys().cloned().collect();
        for key in held {
            match firing.get(key.as_str()) {
                None => {
                    self.held.remove(&key);
                }
                Some(f) => {
                    if ctx.suppression(&f.note.labels).is_none() {
                        self.held.remove(&key);
                        let note = Note { kind: NoteKind::Released, ..f.note.clone() };
                        out.extend(self.route(note, ctx));
                    }
                }
            }
        }

        // Rappels : un message par route et par groupe.
        let mut batches: BTreeMap<(String, String), Vec<Note>> = BTreeMap::new();
        let mut receivers: HashMap<String, Vec<String>> = HashMap::new();
        let entries: Vec<((String, String), i64)> = self.reminders.iter().map(|(k, v)| (k.clone(), *v)).collect();
        for ((key, route), last) in entries {
            let spec = ctx.routing.route(&route).filter(|s| s.repeat_secs > 0 && !s.receivers.is_empty());
            let (Some(f), Some(spec)) = (firing.get(key.as_str()), spec) else {
                self.reminders.remove(&(key, route));
                continue;
            };
            if now - last < (spec.repeat_secs as i64) * 1000 || ctx.suppression(&f.note.labels).is_some() {
                continue;
            }
            self.reminders.insert((key.clone(), route.clone()), now);
            let note = Note { kind: NoteKind::Reminder, ..f.note.clone() };
            self.record(&note, now, format!("{route} : rappel vers {}", spec.receivers.join(", ")), vec![route.clone()]);
            receivers.insert(route.clone(), spec.receivers.clone());
            batches.entry((route, group_key(&spec.group_by, &f.note.labels))).or_default().push(note);
        }
        for ((route, _), notes) in batches {
            let receivers = receivers.get(&route).cloned().unwrap_or_default();
            out.push(Dispatch { route, receivers, notes });
        }

        // Alertes déclenchées sans entrée de rappel (redémarrage, déclenchement retenu
        // par le cooldown) : le rappel part d'aujourd'hui.
        for f in firing.values() {
            if self.held.contains_key(&f.note.key) {
                continue;
            }
            for spec in ctx.routing.select(&f.note.labels) {
                if spec.repeat_secs > 0 && !spec.receivers.is_empty() {
                    self.reminders.entry((f.note.key.clone(), spec.name.clone())).or_insert(now);
                }
            }
        }
        out
    }
}

// =============================================================================
// Messages
// =============================================================================

/// Échappe le texte inséré dans un message Telegram (`parse_mode` HTML).
pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// « BMS 0x01 » pour une règle native, sinon les étiquettes de l'instance.
fn where_text(n: &Note) -> String {
    if n.origin == "bms" {
        if let Some(id) = n.instance.get("bms_id") {
            return format!("BMS {id}");
        }
    }
    n.instance.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")
}

fn kind_text(k: NoteKind) -> (&'static str, &'static str) {
    match k {
        NoteKind::Fired => ("🔴", "DÉCLENCHÉE"),
        NoteKind::Resolved => ("✅", "EFFACÉE"),
        NoteKind::Reminder => ("🔁", "TOUJOURS DÉCLENCHÉE (rappel)"),
        NoteKind::Released => ("🔴", "DÉCLENCHÉE (silence ou inhibition terminé)"),
    }
}

fn since_text(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_default()
}

fn description(n: &Note) -> &str {
    if n.description.is_empty() { &n.rule } else { &n.description }
}

/// Texte Telegram d'un envoi. Une seule notification : même format qu'avant le
/// routage. Plusieurs : un message groupé.
pub fn telegram_text(notes: &[Note]) -> String {
    match notes {
        [] => String::new(),
        [n] => {
            let (icon, action) = kind_text(n.kind);
            let w = where_text(n);
            let where_ = if w.is_empty() { String::new() } else { format!(" — {w}") };
            let mut msg = format!(
                "{icon} Alerte {action}{}\nRègle : {}\nValeur : {:.2}\nSévérité : {}",
                html_escape(&where_),
                html_escape(description(n)),
                n.value,
                html_escape(&n.severity),
            );
            if n.kind == NoteKind::Reminder && n.since_ms > 0 {
                msg.push_str(&format!("\nDepuis : {}", since_text(n.since_ms)));
            }
            msg
        }
        _ => {
            let same_rule = notes.iter().all(|n| n.rule == notes[0].rule);
            let same_kind = notes.iter().all(|n| n.kind == notes[0].kind);
            let mut msg = if same_rule && same_kind {
                let (icon, action) = kind_text(notes[0].kind);
                format!(
                    "{icon} {} alertes {action} — {}\nSévérité : {}",
                    notes.len(),
                    html_escape(description(&notes[0])),
                    html_escape(&notes[0].severity),
                )
            } else {
                format!("🔔 {} notifications d'alerte", notes.len())
            };
            for n in notes.iter().take(MAX_GROUP_LINES) {
                let w = where_text(n);
                let line = if same_rule && same_kind {
                    format!("{} : {:.2}", if w.is_empty() { "—".to_string() } else { w }, n.value)
                } else {
                    let (icon, action) = kind_text(n.kind);
                    let w = if w.is_empty() { String::new() } else { format!(" — {w}") };
                    format!("{icon} {action} {}{w} : {:.2}", description(n), n.value)
                };
                msg.push_str(&format!("\n• {}", html_escape(&line)));
            }
            if notes.len() > MAX_GROUP_LINES {
                msg.push_str(&format!("\n… et {} autre(s)", notes.len() - MAX_GROUP_LINES));
            }
            msg
        }
    }
}

/// Charge utile MQTT d'une notification (une publication par notification).
pub fn mqtt_payload(n: &Note, route: &str, now_ms: i64) -> serde_json::Value {
    let status = match n.kind {
        NoteKind::Fired | NoteKind::Released => "firing",
        NoteKind::Resolved => "resolved",
        NoteKind::Reminder => "reminder",
    };
    serde_json::json!({
        "status":      status,
        "rule":        n.rule,
        "description": description(n),
        "severity":    n.severity,
        "origin":      n.origin,
        "labels":      n.instance,
        "value":       if n.value.is_finite() { serde_json::json!(n.value) } else { serde_json::Value::Null },
        "since_ms":    n.since_ms,
        "ts_ms":       now_ms,
        "route":       route,
    })
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1000;

    fn labels(pairs: &[(&str, &str)]) -> Labels {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn note(kind: NoteKind, rule: &str, severity: &str, bms: &str, value: f64) -> Note {
        let instance = labels(&[("bms_id", bms)]);
        Note {
            kind,
            key: format!("{rule}|{bms}"),
            labels: alert_labels(rule, severity, "bms", &instance),
            instance,
            rule: rule.into(),
            description: format!("desc {rule}"),
            severity: severity.into(),
            origin: "bms".into(),
            value,
            since_ms: 0,
        }
    }

    fn firing(n: &Note) -> Firing {
        Firing { note: Note { kind: NoteKind::Fired, ..n.clone() }, routable: true }
    }

    fn routing(toml_text: &str) -> CompiledRouting {
        let cfg: RoutingCfg = toml::from_str(toml_text).expect("TOML");
        CompiledRouting::compile(&cfg).unwrap_or_else(|e| panic!("{}", e.join("\n")))
    }

    fn ctx<'a>(now_ms: i64, r: &'a CompiledRouting, s: &'a [CompiledSilence], f: &'a [Firing]) -> Ctx<'a> {
        Ctx { now_ms, routing: r, silences: s, firing: f }
    }

    fn silence(id: i64, matchers: &[&str], starts_ms: i64, ends_ms: i64) -> CompiledSilence {
        CompiledSilence::new(Silence {
            id,
            matchers: matchers.iter().map(|m| m.to_string()).collect(),
            created_ms: starts_ms,
            starts_ms,
            ends_ms,
            comment: String::new(),
        })
        .unwrap()
    }

    #[test]
    fn matchers_parse_and_match() {
        let l = labels(&[("bms_id", "0x02"), ("severity", "critical")]);
        for (m, want) in [
            (r#"bms_id="0x02""#, true),
            (r#"bms_id = "0x01""#, false),
            (r#"bms_id!="0x01""#, true),
            (r#"bms_id=~"0x0[12]""#, true),
            (r#"bms_id=~"0x0""#, false),
            (r#"bms_id!~"0x0[3-9]""#, true),
            (r#"source="""#, true),
            (r#"source!="""#, false),
            (r#"severity=~"crit.*""#, true),
        ] {
            assert_eq!(Matcher::parse(m).unwrap().matches(&l), want, "{m}");
        }
        let esc = Matcher::parse(r#"x="a\"b\\c""#).unwrap();
        assert_eq!(esc.value, r#"a"b\c"#);
        assert_eq!(Matcher::parse(r#"x=~"\d+""#).unwrap().value, r"\d+");
        for bad in ["bms_id", "bms_id==\"1\"", "1x=\"a\"", "x=a", "x=\"a", "x=~\"(\"", "x=\"a\"b\""] {
            assert!(Matcher::parse(bad).is_err(), "{bad} devrait être refusé");
        }
    }

    #[test]
    fn default_routing_sends_everything_to_telegram_now() {
        let r = CompiledRouting::default();
        assert!(r.cfg.is_default());
        let mut st = RouterState::default();
        let n = note(NoteKind::Fired, "soc_low", "warning", "0x01", 19.0);
        let d = st.submit(n.clone(), &ctx(0, &r, &[], &[firing(&n)]));
        assert_eq!(d, vec![Dispatch { route: DEFAULT_ROUTE.into(), receivers: vec!["telegram".into()], notes: vec![n.clone()] }]);
        let res = Note { kind: NoteKind::Resolved, ..n };
        assert_eq!(st.submit(res, &ctx(S, &r, &[], &[])).len(), 1);
        assert!(st.tick(&ctx(10_000 * S, &r, &[], &[])).is_empty(), "ni groupe ni rappel par défaut");
    }

    #[test]
    fn telegram_text_keeps_previous_formats() {
        let n = note(NoteKind::Fired, "cell_ovp", "critical", "0x01", 3.612);
        assert_eq!(
            telegram_text(&[n]),
            "🔴 Alerte DÉCLENCHÉE — BMS 0x01\nRègle : desc cell_ovp\nValeur : 3.61\nSévérité : critical"
        );
        let instance = labels(&[("source", "bms_0x02")]);
        let pq = Note {
            kind: NoteKind::Resolved,
            key: "k".into(),
            labels: alert_labels("source_stale_bms", "critical", "promql", &instance),
            instance,
            rule: "source_stale_bms".into(),
            description: "BMS <muet>".into(),
            severity: "critical".into(),
            origin: "promql".into(),
            value: 4.0,
            since_ms: 0,
        };
        assert_eq!(
            telegram_text(&[pq]),
            "✅ Alerte EFFACÉE — source=bms_0x02\nRègle : BMS &lt;muet&gt;\nValeur : 4.00\nSévérité : critical"
        );
    }

    #[test]
    fn routes_by_severity_with_continue_and_default() {
        let r = routing(
            r#"
            default_receivers = []
            [[route]]
            name = "tout_mqtt"
            receivers = ["mqtt"]
            continue = true
            [[route]]
            name = "critique"
            matchers = ['severity="critical"']
            receivers = ["telegram"]
            [[route]]
            name = "avert"
            matchers = ['severity="warning"']
            receivers = ["telegram"]
            group_wait_secs = 30
            "#,
        );
        let names = |l: &Labels| r.select(l).iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&labels(&[("severity", "critical")])), ["tout_mqtt", "critique"]);
        assert_eq!(names(&labels(&[("severity", "warning")])), ["tout_mqtt", "avert"]);
        assert_eq!(names(&labels(&[("severity", "info")])), ["tout_mqtt"]);
        let r2 = routing("default_receivers = []\n[[route]]\nname = \"c\"\nmatchers = ['severity=\"critical\"']\nreceivers = [\"telegram\"]\n");
        assert_eq!(r2.select(&labels(&[("severity", "warning")]))[0].name, DEFAULT_ROUTE);
        assert!(r2.select(&labels(&[("severity", "warning")]))[0].receivers.is_empty());
    }

    #[test]
    fn grouping_waits_then_sends_one_message() {
        let r = routing("[[route]]\nname = \"g\"\nreceivers = [\"telegram\"]\ngroup_by = [\"rule\"]\ngroup_wait_secs = 30\n");
        let mut st = RouterState::default();
        let a = note(NoteKind::Fired, "soc_low", "warning", "0x01", 19.0);
        let b = note(NoteKind::Fired, "soc_low", "warning", "0x02", 18.5);
        let c = note(NoteKind::Fired, "temp_high", "critical", "0x01", 51.0);
        let f = [firing(&a), firing(&b), firing(&c)];
        assert!(st.submit(a.clone(), &ctx(0, &r, &[], &f)).is_empty());
        assert!(st.submit(b.clone(), &ctx(5 * S, &r, &[], &f)).is_empty());
        assert!(st.submit(c.clone(), &ctx(6 * S, &r, &[], &f)).is_empty());
        assert_eq!(st.groups().len(), 2);
        assert!(st.tick(&ctx(29 * S, &r, &[], &f)).is_empty(), "attente de 30 s depuis la première");
        let d = st.tick(&ctx(30 * S, &r, &[], &f));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].notes, vec![a, b]);
        let text = telegram_text(&d[0].notes);
        assert!(text.starts_with("🔴 2 alertes DÉCLENCHÉE — desc soc_low"), "{text}");
        assert!(text.contains("• BMS 0x01 : 19.00") && text.contains("• BMS 0x02 : 18.50"), "{text}");
        assert_eq!(st.tick(&ctx(36 * S, &r, &[], &f))[0].notes, vec![c]);
    }

    #[test]
    fn fired_then_resolved_within_group_wait_sends_nothing() {
        let r = routing("[[route]]\nname = \"g\"\nreceivers = [\"telegram\"]\ngroup_wait_secs = 30\n");
        let mut st = RouterState::default();
        let a = note(NoteKind::Fired, "soc_low", "warning", "0x01", 19.0);
        st.submit(a.clone(), &ctx(0, &r, &[], &[firing(&a)]));
        st.submit(Note { kind: NoteKind::Resolved, ..a }, &ctx(10 * S, &r, &[], &[]));
        assert!(st.groups().is_empty());
        assert!(st.tick(&ctx(60 * S, &r, &[], &[])).is_empty());
    }

    #[test]
    fn silence_holds_then_releases_if_still_firing() {
        let r = CompiledRouting::default();
        let mut st = RouterState::default();
        let a = note(NoteKind::Fired, "cell_uvp", "critical", "0x02", 2.8);
        let f = [firing(&a)];
        let sil = [silence(7, &[r#"bms_id="0x02""#], 0, 3600 * S)];
        assert!(st.submit(a.clone(), &ctx(10 * S, &r, &sil, &f)).is_empty());
        assert_eq!(st.held_reason(&a.key), Some("silence n°7"));
        assert!(st.tick(&ctx(100 * S, &r, &sil, &f)).is_empty());
        // Silence échu, alerte toujours déclenchée : envoyée.
        let d = st.tick(&ctx(3600 * S, &r, &sil, &f));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].notes[0].kind, NoteKind::Released);
        assert!(st.held_reason(&a.key).is_none());
    }

    #[test]
    fn silenced_alert_resolved_before_end_sends_nothing() {
        let r = CompiledRouting::default();
        let mut st = RouterState::default();
        let a = note(NoteKind::Fired, "cell_uvp", "critical", "0x02", 2.8);
        let sil = [silence(1, &[r#"bms_id="0x02""#], 0, 3600 * S)];
        st.submit(a.clone(), &ctx(0, &r, &sil, &[firing(&a)]));
        // Le silence a été levé avant l'effacement : l'effacement n'est pas envoyé
        // non plus (le déclenchement ne l'a jamais été).
        assert!(st.submit(Note { kind: NoteKind::Resolved, ..a.clone() }, &ctx(10 * S, &r, &[], &[])).is_empty());
        assert!(st.held_reason(&a.key).is_none());
        assert!(st.tick(&ctx(20 * S, &r, &[], &[])).is_empty());
        assert!(st.decisions()[0].outcome.contains("jamais notifié"), "{:?}", st.decisions()[0]);
    }

    #[test]
    fn inhibition_needs_a_firing_source_with_equal_labels() {
        let r = routing(
            "[[inhibit]]\nsource = ['rule=\"soc_critical\"']\ntarget = ['rule=\"soc_low\"']\nequal = [\"bms_id\"]\n",
        );
        let low1 = note(NoteKind::Fired, "soc_low", "warning", "0x01", 9.0);
        let low2 = note(NoteKind::Fired, "soc_low", "warning", "0x02", 9.0);
        let crit1 = note(NoteKind::Fired, "soc_critical", "critical", "0x01", 9.0);
        let f = [firing(&low1), firing(&low2), firing(&crit1)];
        let c = ctx(0, &r, &[], &f);
        assert_eq!(c.suppression(&low1.labels).as_deref(), Some("inhibition n°1"));
        assert_eq!(c.suppression(&low2.labels), None, "autre bms_id");
        assert_eq!(c.suppression(&crit1.labels), None);
        // La source ne s'inhibe pas elle-même.
        let r2 = routing("[[inhibit]]\nsource = ['rule=~\"soc_.*\"']\ntarget = ['rule=~\"soc_.*\"']\n");
        assert_eq!(ctx(0, &r2, &[], &[firing(&crit1)]).suppression(&crit1.labels), None);
        // Une alerte notifiée qui s'efface sous inhibition : effacement envoyé.
        let mut st = RouterState::default();
        st.submit(low1.clone(), &ctx(0, &r, &[], &[firing(&low1)]));
        let d = st.submit(Note { kind: NoteKind::Resolved, ..low1 }, &ctx(S, &r, &[], &[firing(&crit1)]));
        assert_eq!(d.len(), 1);
    }

    #[test]
    fn reminders_repeat_while_firing_and_skip_silences() {
        let r = routing("[[route]]\nname = \"crit\"\nreceivers = [\"telegram\"]\nrepeat_secs = 3600\n");
        let mut st = RouterState::default();
        let a = note(NoteKind::Fired, "temp_high", "critical", "0x01", 50.0);
        let f = [firing(&a)];
        assert_eq!(st.submit(a.clone(), &ctx(0, &r, &[], &f)).len(), 1);
        assert!(st.tick(&ctx(3599 * S, &r, &[], &f)).is_empty());
        let d = st.tick(&ctx(3600 * S, &r, &[], &f));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].notes[0].kind, NoteKind::Reminder);
        // Sous silence : pas de rappel.
        let sil = [silence(2, &[r#"rule="temp_high""#], 0, 100_000 * S)];
        assert!(st.tick(&ctx(7200 * S, &r, &sil, &f)).is_empty());
        // Effacée : plus de rappel.
        st.submit(Note { kind: NoteKind::Resolved, ..a }, &ctx(7300 * S, &r, &[], &[]));
        assert!(st.tick(&ctx(20_000 * S, &r, &[], &[])).is_empty());
    }

    #[test]
    fn reminder_entries_rebuilt_for_alerts_already_firing() {
        let r = routing("[[route]]\nname = \"crit\"\nreceivers = [\"telegram\"]\nrepeat_secs = 600\n");
        let mut st = RouterState::default();
        let a = note(NoteKind::Fired, "temp_high", "critical", "0x01", 50.0);
        let f = [firing(&a)];
        // Après un redémarrage : aucun envoi immédiat, rappel 600 s plus tard.
        assert!(st.tick(&ctx(1000 * S, &r, &[], &f)).is_empty());
        assert!(st.tick(&ctx(1599 * S, &r, &[], &f)).is_empty());
        assert_eq!(st.tick(&ctx(1600 * S, &r, &[], &f)).len(), 1);
        // Règle PromQL en observation : jamais de rappel.
        let mut st = RouterState::default();
        let obs = [Firing { routable: false, ..firing(&a) }];
        assert!(st.tick(&ctx(0, &r, &[], &obs)).is_empty());
        assert!(st.tick(&ctx(10_000 * S, &r, &[], &obs)).is_empty());
    }

    #[test]
    fn send_resolved_false_and_empty_receivers() {
        let r = routing(
            "[[route]]\nname = \"a\"\nmatchers = ['severity=\"warning\"']\nreceivers = [\"telegram\"]\nsend_resolved = false\n\
             [[route]]\nname = \"rien\"\nmatchers = ['severity=\"critical\"']\nreceivers = []\n",
        );
        let mut st = RouterState::default();
        let w = note(NoteKind::Resolved, "soc_low", "warning", "0x01", 25.0);
        assert!(st.submit(w, &ctx(0, &r, &[], &[])).is_empty());
        let c = note(NoteKind::Fired, "cell_ovp", "critical", "0x01", 3.7);
        assert!(st.submit(c.clone(), &ctx(0, &r, &[], &[firing(&c)])).is_empty());
        assert!(st.decisions()[0].outcome.contains("aucun récepteur"));
    }

    #[test]
    fn validation_reports_every_error() {
        let cfg: RoutingCfg = toml::from_str(
            r#"
            default_receivers = ["sms"]
            [[route]]
            name = "Bad"
            matchers = ['x=y']
            receivers = ["telegram", "telegram"]
            group_by = ["1x"]
            group_wait_secs = 7200
            repeat_secs = 10
            [[route]]
            name = "defaut"
            [[inhibit]]
            source = []
            target = ['rule=~"("']
            "#,
        )
        .unwrap();
        let all = CompiledRouting::compile(&cfg).unwrap_err().join("\n");
        for needle in [
            "routage : default_receivers : récepteur « sms » inconnu",
            "route n°1 : nom « Bad » invalide",
            "valeur entre guillemets",
            "en double",
            "group_by : étiquette « 1x »",
            "group_wait_secs",
            "repeat_secs = 10",
            "route « defaut » : nom réservé",
            "inhibition n°1 : source et target",
            "inhibition n°1 : target : filtre",
        ] {
            assert!(all.contains(needle), "erreur attendue « {needle} » dans :\n{all}");
        }
        assert!(toml::from_str::<RoutingCfg>("[[route]]\nname = \"a\"\nfoo = 1\n").is_err(), "clé inconnue refusée");
    }

    #[test]
    fn silences_need_a_value_matcher_and_bounds() {
        assert!(validate_silence(&[r#"bms_id="0x02""#.into()], 3600, "maintenance").is_ok());
        assert!(validate_silence(&[], 3600, "").is_err());
        assert!(validate_silence(&[r#"bms_id!="0x02""#.into()], 3600, "").is_err(), "tout sauf 0x02 : trop large");
        assert!(validate_silence(&[r#"rule=~".*""#.into()], 3600, "").is_err());
        assert!(validate_silence(&[r#"rule="a""#.into()], 30, "").is_err());
        assert!(validate_silence(&[r#"rule="a""#.into()], 31 * 24 * 3600, "").is_err());
        let s = silence(3, &[r#"bms_id="0x02""#, r#"severity="critical""#], 100, 200);
        let l = labels(&[("bms_id", "0x02"), ("severity", "critical")]);
        assert!(s.matches(&l) && !s.active(99) && s.active(100) && !s.active(200));
        assert_eq!(silenced_by(&[s], &l, 150), Some(3));
    }

    #[test]
    fn routing_toml_roundtrip_skips_defaults() {
        let cfg: RoutingCfg = toml::from_str(
            "default_receivers = [\"telegram\"]\n[[route]]\nname = \"a\"\nreceivers = [\"mqtt\"]\ncontinue = true\nsend_resolved = false\n",
        )
        .unwrap();
        let text = toml::to_string(&cfg).unwrap();
        assert!(!text.contains("group_wait_secs") && text.contains("continue = true"), "{text}");
        assert_eq!(toml::from_str::<RoutingCfg>(&text).unwrap(), cfg);
    }

    #[test]
    fn mqtt_payload_fields() {
        let n = note(NoteKind::Reminder, "temp_high", "critical", "0x01", f64::NAN);
        let p = mqtt_payload(&n, "crit", 5);
        assert_eq!(p["status"], "reminder");
        assert_eq!(p["labels"]["bms_id"], "0x01");
        assert!(p["value"].is_null());
        assert_eq!(p["route"], "crit");
    }
}
