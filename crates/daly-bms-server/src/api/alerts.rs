//! Endpoints REST pour le journal d'alertes (lecture depuis SQLite via AlertEngine).

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::state::AppState;
use crate::socle_evenements::Origine;
use crate::bridges::alert_routing::{Labels, RoutingCfg, Silence};
use crate::bridges::alerts::isa::{EtatIsa, Indicateurs};
use crate::bridges::alert_rules::{RuleCfg, RulesFile};
use crate::bridges::alerts::{
    render_rules, AlertEventRow, AlertRulesStatus, AlertStats, RoutingPreview, RoutingStatus, RulesVersion,
    SilenceStatus, ORIGIN_BMS, ORIGIN_PROMQL,
};

// =============================================================================
// Types de réponse
// =============================================================================

#[derive(Serialize)]
pub struct AlertListResponse {
    pub total:  i64,
    pub events: Vec<AlertEventRow>,
}

// =============================================================================
// Paramètres de requête
// =============================================================================

#[derive(Deserialize)]
pub struct AlertListQuery {
    /// Nombre max d'événements (défaut 100, max 500).
    limit:    Option<usize>,
    /// Décalage pour la pagination.
    offset:   Option<usize>,
    /// Filtrer par sévérité : "critical" | "warning".
    severity: Option<String>,
    /// Si `true`, ne retourner que les événements "triggered" (non effacés).
    active:   Option<bool>,
    /// Filtrer par origine : "bms" (règles natives) | "promql".
    origin:   Option<String>,
}

#[derive(Deserialize)]
pub struct AlertStatsQuery {
    /// Filtrer par origine : "bms" | "promql".
    origin: Option<String>,
}

/// Origine reconnue → constante (la valeur part dans le SQL : jamais la saisie brute).
fn parse_origin(o: Option<&str>) -> Result<Option<&'static str>, StatusCode> {
    match o {
        None | Some("") => Ok(None),
        Some("bms") => Ok(Some(ORIGIN_BMS)),
        Some("promql") => Ok(Some(ORIGIN_PROMQL)),
        Some(_) => Err(StatusCode::BAD_REQUEST),
    }
}

// =============================================================================
// Handlers
// =============================================================================

/// Liste les événements d'alerte avec pagination et filtres optionnels.
///
/// `GET /api/v1/alerts/list?limit=50&offset=0&severity=critical&active=true`
pub async fn list_alerts(
    State(state): State<AppState>,
    Query(q): Query<AlertListQuery>,
) -> Result<Json<AlertListResponse>, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();

    let limit      = q.limit.unwrap_or(100).min(500);
    let offset     = q.offset.unwrap_or(0);
    let only_active = q.active.unwrap_or(false);
    let severity   = q.severity;
    let origin     = parse_origin(q.origin.as_deref())?;

    let result = spawn_blocking(move || {
        engine.query_events(limit, offset, only_active, severity, origin)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let (total, events) = result;
    Ok(Json(AlertListResponse { total, events }))
}

/// Retourne les compteurs agrégés.
///
/// `GET /api/v1/alerts/stats?origin=bms`
pub async fn get_stats(
    State(state): State<AppState>,
    Query(q): Query<AlertStatsQuery>,
) -> Result<Json<AlertStats>, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();
    let origin = parse_origin(q.origin.as_deref())?;

    let stats = spawn_blocking(move || engine.count_stats(origin))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(stats))
}

/// Acquitte une alerte par son ID.
///
/// `POST /api/v1/alerts/:id/acknowledge`
pub async fn acknowledge_alert(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();

    let found = spawn_blocking(move || engine.acknowledge(id))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if found { Ok(StatusCode::OK) } else { Err(StatusCode::NOT_FOUND) }
}

// =============================================================================
// Règles d'alerte (natives + PromQL)
// =============================================================================

/// État des règles : fichier PromQL, mode (observation / notification), dernière
/// évaluation, instances en attente ou déclenchées, règles natives déclenchées.
///
/// `GET /api/v1/alerts/rules`
pub async fn list_rules(
    State(state): State<AppState>,
) -> Result<Json<AlertRulesStatus>, StatusCode> {
    let engine = state.alert_engine.as_ref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .clone();
    Ok(Json(engine.rules_status()))
}

#[derive(Serialize)]
pub struct ReloadResponse {
    pub ok:      bool,
    pub rules:   i64,
    /// Version en vigueur après l'opération.
    pub version: Option<RulesVersion>,
    pub errors:  Vec<String>,
}

type RulesResult = Result<Json<ReloadResponse>, (StatusCode, Json<ReloadResponse>)>;

fn rules_error(code: StatusCode, errors: Vec<String>) -> (StatusCode, Json<ReloadResponse>) {
    (code, Json(ReloadResponse { ok: false, rules: 0, version: None, errors }))
}

/// Exécute une opération de version (synchrone) sous `spawn_blocking`.
async fn version_op<F>(state: &AppState, f: F) -> RulesResult
where
    F: FnOnce(&crate::bridges::alerts::AlertEngine) -> Result<RulesVersion, Vec<String>> + Send + 'static,
{
    let engine = state
        .alert_engine
        .as_ref()
        .ok_or_else(|| rules_error(StatusCode::SERVICE_UNAVAILABLE, vec!["AlertEngine désactivé".into()]))?
        .clone();
    let res = spawn_blocking(move || f(&engine))
        .await
        .map_err(|e| rules_error(StatusCode::INTERNAL_SERVER_ERROR, vec![format!("{e}")]))?;
    match res {
        Ok(v) => Ok(Json(ReloadResponse { ok: true, rules: v.rules, version: Some(v), errors: vec![] })),
        Err(errors) => Err(rules_error(StatusCode::UNPROCESSABLE_ENTITY, errors)),
    }
}

/// Importe le fichier de règles PromQL du Pi5 (`[alerts] rules_file`) comme
/// nouvelle version et l'applique. N'accepte aucun contenu : seul le fichier sur
/// disque fait foi. Fichier absent ou invalide → 422, règles en vigueur conservées.
///
/// `POST /api/v1/alerts/rules/reload`
pub async fn reload_rules(State(state): State<AppState>) -> RulesResult {
    version_op(&state, |e| e.reload_promql_rules()).await
}

/// Règles envoyées par la page Alertes (même contenu qu'un fichier de règles).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RulesRequest {
    #[serde(default = "default_interval")]
    pub interval_secs: u64,
    #[serde(default)]
    pub notify:        bool,
    #[serde(default)]
    pub rules:         Vec<RuleCfg>,
    /// Routage des notifications (absent : routage par défaut).
    #[serde(default)]
    pub routing:       RoutingCfg,
    /// Note de la version (enregistrement seulement).
    #[serde(default)]
    pub note:          String,
}

fn default_interval() -> u64 {
    crate::bridges::alert_rules::DEFAULT_INTERVAL_SECS
}

/// Corps JSON lu sans l'extracteur `Json` : une erreur de forme revient dans
/// `errors`, comme une erreur de validation.
fn parse_request(body: serde_json::Value) -> Result<(RulesFile, String), Vec<String>> {
    let r: RulesRequest = serde_json::from_value(body).map_err(|e| vec![format!("requête : {e}")])?;
    Ok((RulesFile { interval_secs: r.interval_secs, notify: r.notify, rules: r.rules, routing: r.routing }, r.note))
}

/// Enregistre les règles comme nouvelle version et les applique. Règles invalides
/// → 422 avec les erreurs, rien n'est enregistré.
///
/// `POST /api/v1/alerts/rules`
pub async fn save_rules(State(state): State<AppState>, Json(body): Json<serde_json::Value>) -> RulesResult {
    let (file, note) = parse_request(body).map_err(|e| rules_error(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    version_op(&state, move |e| e.save_promql_rules(file, &note)).await
}

#[derive(Serialize)]
pub struct ValidateResponse {
    pub ok:     bool,
    pub errors: Vec<String>,
    /// Texte TOML qui serait enregistré (vide si invalide).
    pub toml:   String,
}

/// Valide des règles sans rien enregistrer ; renvoie le TOML qui serait enregistré.
///
/// `POST /api/v1/alerts/rules/validate`
pub async fn validate_rules(Json(body): Json<serde_json::Value>) -> Json<ValidateResponse> {
    let res = match parse_request(body) {
        Ok((file, _)) => spawn_blocking(move || render_rules(&file).map(|(text, _)| text))
            .await
            .unwrap_or_else(|e| Err(vec![format!("{e}")])),
        Err(e) => Err(e),
    };
    Json(match res {
        Ok(toml) => ValidateResponse { ok: true, errors: vec![], toml },
        Err(errors) => ValidateResponse { ok: false, errors, toml: String::new() },
    })
}

/// Brouillon de règle rédigé par l'IA (santuario-mcp) : la règle, la demande de
/// l'utilisateur et l'explication du modèle.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftRequest {
    rule:        RuleCfg,
    demande:     String,
    #[serde(default)]
    explication: String,
}

/// Brouillons en observation au plus.
const MAX_BROUILLONS: usize = 20;

/// Ajoute (ou remplace) un brouillon de règle rédigé par l'IA : toujours en
/// observation (jamais de notification), avec sa demande et son explication ;
/// nouvelle version des règles, appliquée. Refusé si l'identifiant est celui d'une
/// règle qui n'est pas un brouillon encore en observation. Seul l'utilisateur sort un
/// brouillon de l'observation, depuis la page Alertes.
///
/// `POST /api/v1/alerts/rules/drafts`
pub async fn save_draft_rule(State(state): State<AppState>, Json(body): Json<serde_json::Value>) -> RulesResult {
    let req: DraftRequest = serde_json::from_value(body)
        .map_err(|e| rules_error(StatusCode::UNPROCESSABLE_ENTITY, vec![format!("requête : {e}")]))?;
    let demande = req.demande.trim().to_string();
    if demande.is_empty() || demande.len() > 2000 || req.explication.len() > 4000 {
        return Err(rules_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            vec!["« demande » obligatoire (2000 caractères au plus), « explication » 4000 au plus".into()],
        ));
    }
    let mut rule = req.rule;
    rule.observation = true;
    rule.brouillon = Some(crate::bridges::alert_rules::Brouillon {
        auteur:      "ia".into(),
        demande,
        explication: req.explication.trim().to_string(),
        cree_ms:     chrono::Utc::now().timestamp_millis(),
    });
    version_op(&state, move |e| {
        let actuel = e.promql.lock().unwrap().file.clone()
            .ok_or_else(|| vec!["règles PromQL désactivées".to_string()])?;
        let mut file = (*actuel).clone();
        match file.rules.iter().position(|r| r.id == rule.id) {
            Some(i) if file.rules[i].brouillon.is_some() && file.rules[i].observation => file.rules[i] = rule.clone(),
            Some(_) => {
                return Err(vec![format!(
                    "« {} » est une règle en service, pas un brouillon : choisir un autre identifiant",
                    rule.id
                )])
            }
            None => {
                let n = file.rules.iter().filter(|r| r.brouillon.is_some() && r.observation).count();
                if n >= MAX_BROUILLONS {
                    return Err(vec![format!("{n} brouillons déjà en observation : en supprimer ou en valider avant d'en ajouter")]);
                }
                file.rules.push(rule.clone());
            }
        }
        e.save_promql_rules(file, &format!("brouillon IA : {}", rule.id))
    })
    .await
}

/// Simulation d'une règle : sur les `jours` derniers jours (7 par défaut, 14 au plus)
/// ou sur `[debut, fin]` en ms Unix ; `pas_secs` : pas d'évaluation (défaut :
/// l'intervalle du moteur, relevé si la période l'exige).
#[derive(Deserialize)]
pub struct SimulationRequest {
    rule:     RuleCfg,
    jours:    Option<f64>,
    debut:    Option<i64>,
    fin:      Option<i64>,
    pas_secs: Option<u64>,
}

/// Une simulation à la fois (elle lit toute la période dans la base redb).
static SIMULATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

type SimulationResult = Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)>;

fn simulation_error(code: StatusCode, errors: Vec<String>) -> (StatusCode, Json<serde_json::Value>) {
    (code, Json(serde_json::json!({"ok": false, "errors": errors})))
}

/// Simule une règle PromQL (validée comme une règle enregistrée) sur une période
/// passée, avec la machine d'état du moteur : épisodes, notifications qui seraient
/// parties, nombre par jour. Rien n'est enregistré ni envoyé.
///
/// `POST /api/v1/alerts/rules/simulate`
/// Pré-liste des besoins d'alerte : règles proposées d'après les métriques présentes dans la
/// base et les règles PromQL en place (bridges::alert_besoins).
pub async fn besoins_regles(State(state): State<AppState>) -> Result<Json<Vec<serde_json::Value>>, (StatusCode, String)> {
    let store = state.metrics_store()
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "base redb pas encore ouverte".to_string()))?;
    let series = spawn_blocking(move || store.reader().list_series())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let metriques: std::collections::BTreeSet<String> = series.into_iter().map(|(_, m)| m.metric).collect();
    let regles: Vec<RuleCfg> = state.alert_engine.as_ref()
        .and_then(|e| e.promql.lock().unwrap().file.as_ref().map(|f| f.rules.clone()))
        .unwrap_or_default();
    Ok(Json(crate::bridges::alert_besoins::calculer(&metriques, &regles)))
}

pub async fn simulate_rule(State(state): State<AppState>, Json(body): Json<serde_json::Value>) -> SimulationResult {
    use crate::bridges::{alert_rules, alert_simulation as sim};
    let req: SimulationRequest = serde_json::from_value(body)
        .map_err(|e| simulation_error(StatusCode::UNPROCESSABLE_ENTITY, vec![format!("requête : {e}")]))?;
    let (interval, notify, en_service) = match state.alert_engine.as_ref() {
        Some(e) => {
            let p = e.promql.lock().unwrap();
            let f = p.file.as_ref();
            (
                f.map_or(alert_rules::DEFAULT_INTERVAL_SECS, |f| f.interval_secs),
                f.is_some_and(|f| f.notify),
                f.is_some_and(|f| f.rules.iter().any(|r| r.id == req.rule.id)),
            )
        }
        None => (alert_rules::DEFAULT_INTERVAL_SECS, false, false),
    };
    let file = RulesFile { interval_secs: interval, notify: false, rules: vec![req.rule.clone()], routing: RoutingCfg::default() };
    alert_rules::validate(&file, &crate::bridges::alerts::NATIVE_RULE_IDS)
        .map_err(|e| simulation_error(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    let store = state.metrics_store()
        .ok_or_else(|| simulation_error(StatusCode::SERVICE_UNAVAILABLE, vec!["base redb pas encore ouverte".into()]))?;
    let fin = req.fin.unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
    let jours = req.jours.unwrap_or(7.0);
    let debut = req.debut.unwrap_or(fin - (jours * 86_400_000.0) as i64);
    if !(jours > 0.0) || fin <= debut || fin - debut > sim::MAX_JOURS * 86_400_000 {
        return Err(simulation_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            vec![format!("période vide ou de plus de {} jours", sim::MAX_JOURS)],
        ));
    }
    let pas = sim::pas_effectif(debut, fin, (req.pas_secs.unwrap_or(interval).max(1) as i64).saturating_mul(1000));
    let rule = req.rule;
    let res = spawn_blocking(move || {
        let Ok(_seul) = SIMULATION.try_lock() else {
            return Err((StatusCode::TOO_MANY_REQUESTS, vec!["une simulation est déjà en cours : réessayer dans un moment".to_string()]));
        };
        use metrics_store::promql::{parse_and_validate, Evaluator};
        let reader = store.reader();
        let series = parse_and_validate(&rule.expr)
            .map_err(|e| e.message())
            .and_then(|expr| Evaluator::new(&reader).eval_range(&expr, debut, fin, pas).map_err(|e| e.message()))
            .map_err(|m| (StatusCode::UNPROCESSABLE_ENTITY, vec![format!("expression : {m}")]))?;
        Ok(sim::simuler(&rule, &series, debut, fin, pas, notify))
    })
    .await
    .map_err(|e| simulation_error(StatusCode::INTERNAL_SERVER_ERROR, vec![e.to_string()]))?;
    let mut v = res.map_err(|(c, e)| simulation_error(c, e))?;
    v["ok"] = serde_json::json!(true);
    v["intervalle_moteur_s"] = serde_json::json!(interval);
    v["meme_id_en_service"] = serde_json::json!(en_service);
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct VersionsQuery {
    limit: Option<i64>,
}

#[derive(Serialize)]
pub struct VersionsResponse {
    pub versions: Vec<RulesVersion>,
}

/// Versions des règles PromQL, de la plus récente à la plus ancienne (50 par défaut).
///
/// `GET /api/v1/alerts/rules/versions`
pub async fn list_rule_versions(
    State(state): State<AppState>,
    Query(q): Query<VersionsQuery>,
) -> Result<Json<VersionsResponse>, (StatusCode, String)> {
    let engine = state.alert_engine.as_ref()
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "AlertEngine désactivé".to_string()))?
        .clone();
    let limit = q.limit.unwrap_or(50);
    let versions = spawn_blocking(move || engine.rules_versions(limit))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(VersionsResponse { versions }))
}

#[derive(Serialize)]
pub struct VersionResponse {
    pub version: RulesVersion,
    pub toml:    String,
}

/// Texte TOML d'une version.
///
/// `GET /api/v1/alerts/rules/versions/{id}`
pub async fn get_rule_version(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<VersionResponse>, (StatusCode, String)> {
    let engine = state.alert_engine.as_ref()
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "AlertEngine désactivé".to_string()))?
        .clone();
    let found = spawn_blocking(move || engine.rules_version_text(id))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    match found {
        Some((version, toml)) => Ok(Json(VersionResponse { version, toml })),
        None => Err((StatusCode::NOT_FOUND, format!("version n°{id} introuvable"))),
    }
}

/// Rétablit une version antérieure (copiée comme nouvelle version, puis appliquée).
///
/// `POST /api/v1/alerts/rules/versions/{id}/restore`
pub async fn restore_rule_version(State(state): State<AppState>, Path(id): Path<i64>) -> RulesResult {
    version_op(&state, move |e| e.restore_promql_rules(id)).await
}

// =============================================================================
// Routage des notifications et silences
// =============================================================================

fn engine_of(state: &AppState) -> Result<std::sync::Arc<crate::bridges::alerts::AlertEngine>, (StatusCode, String)> {
    state
        .alert_engine
        .clone()
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "AlertEngine désactivé".to_string()))
}

/// Routage en vigueur, alertes déclenchées et leur chemin, groupes en attente,
/// dernières décisions.
///
/// `GET /api/v1/alerts/routing`
pub async fn routing_status(State(state): State<AppState>) -> Result<Json<RoutingStatus>, (StatusCode, String)> {
    let engine = engine_of(&state)?;
    Ok(Json(engine.routing_status()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    /// Brouillon de routage ; absent : routage en vigueur.
    #[serde(default)]
    pub routing: Option<RoutingCfg>,
    /// Étiquettes complètes de l'alerte (`rule`, `severity`, `origin`, `bms_id`…).
    pub labels:  Labels,
}

#[derive(Serialize)]
pub struct PreviewResponse {
    pub ok:      bool,
    pub errors:  Vec<String>,
    #[serde(flatten)]
    pub preview: Option<RoutingPreview>,
}

/// Chemin qu'une alerte suivrait (silence, inhibition, routes). N'envoie rien.
///
/// `POST /api/v1/alerts/routing/preview`
pub async fn preview_routing(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<PreviewResponse>, (StatusCode, String)> {
    let engine = engine_of(&state)?;
    let fail = |errors| Json(PreviewResponse { ok: false, errors, preview: None });
    let req: PreviewRequest = match serde_json::from_value(body) {
        Ok(r) => r,
        Err(e) => return Ok(fail(vec![format!("requête : {e}")])),
    };
    let res = spawn_blocking(move || engine.preview_routing(req.routing.as_ref(), &req.labels))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(match res {
        Ok(p) => Json(PreviewResponse { ok: true, errors: vec![], preview: Some(p) }),
        Err(errors) => fail(errors),
    })
}

#[derive(Serialize)]
pub struct SilencesResponse {
    pub silences: Vec<SilenceStatus>,
}

/// Silences en cours, à venir et terminés depuis 7 jours.
///
/// `GET /api/v1/alerts/silences`
pub async fn list_silences(State(state): State<AppState>) -> Result<Json<SilencesResponse>, (StatusCode, String)> {
    let engine = engine_of(&state)?;
    let silences = spawn_blocking(move || engine.list_silences())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(SilencesResponse { silences }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SilenceRequest {
    pub matchers:      Vec<String>,
    pub duration_secs: u64,
    #[serde(default)]
    pub comment:       String,
}

#[derive(Serialize)]
pub struct SilenceResponse {
    pub ok:      bool,
    pub errors:  Vec<String>,
    pub silence: Option<Silence>,
}

/// Crée un silence qui commence maintenant. Demande invalide → 422 avec les erreurs.
///
/// `POST /api/v1/alerts/silences`
pub async fn create_silence(
    State(state): State<AppState>,
    origine: Origine,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<SilenceResponse>, (StatusCode, Json<SilenceResponse>)> {
    let fail = |code, errors| (code, Json(SilenceResponse { ok: false, errors, silence: None }));
    let engine = state
        .alert_engine
        .clone()
        .ok_or_else(|| fail(StatusCode::SERVICE_UNAVAILABLE, vec!["AlertEngine désactivé".into()]))?;
    let req: SilenceRequest = serde_json::from_value(body)
        .map_err(|e| fail(StatusCode::UNPROCESSABLE_ENTITY, vec![format!("requête : {e}")]))?;
    let res = spawn_blocking(move || {
        let s = engine.create_silence(req.matchers, req.duration_secs, req.comment)?;
        engine.publier_sommeil(&s, &origine.0);
        Ok(s)
    })
        .await
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, vec![e.to_string()]))?;
    match res {
        Ok(s) => Ok(Json(SilenceResponse { ok: true, errors: vec![], silence: Some(s) })),
        Err(errors) => Err(fail(StatusCode::UNPROCESSABLE_ENTITY, errors)),
    }
}

#[derive(Serialize)]
pub struct ExpireResponse {
    pub ok:      bool,
    /// `false` : le silence était déjà terminé.
    pub changed: bool,
}

/// Lève un silence (le termine maintenant). Inconnu → 404.
///
/// `POST /api/v1/alerts/silences/{id}/expire`
pub async fn expire_silence(
    State(state): State<AppState>,
    origine: Origine,
    Path(id): Path<i64>,
) -> Result<Json<ExpireResponse>, (StatusCode, String)> {
    let engine = engine_of(&state)?;
    let res = spawn_blocking(move || engine.lever_silence(id, &origine.0))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    match res {
        Some(changed) => Ok(Json(ExpireResponse { ok: true, changed })),
        None => Err((StatusCode::NOT_FOUND, format!("silence n°{id} introuvable"))),
    }
}

// =============================================================================
// Bilan quotidien Telegram (cf. bridges::daily_report)
// =============================================================================

#[derive(Serialize)]
pub struct DailyReportResponse {
    pub text: String,
    pub sent: bool,
}

/// Aperçu du bilan quotidien, de minuit à maintenant. N'envoie rien.
///
/// `GET /api/v1/alerts/daily-report`
pub async fn preview_daily_report(
    State(state): State<AppState>,
) -> Result<Json<DailyReportResponse>, (StatusCode, String)> {
    let text = crate::bridges::daily_report::build_report(&state, chrono::Local::now())
        .await
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, format!("{e:#}")))?;
    Ok(Json(DailyReportResponse { text, sent: false }))
}

/// Envoie tout de suite le bilan quotidien sur Telegram (test).
///
/// `POST /api/v1/alerts/daily-report/send`
pub async fn send_daily_report(
    State(state): State<AppState>,
) -> Result<Json<DailyReportResponse>, (StatusCode, String)> {
    let cfg = state.config.alerts.clone();
    let text = crate::bridges::daily_report::send_report(&state, &cfg)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("{e:#}")))?;
    Ok(Json(DailyReportResponse { text, sent: true }))
}

// =============================================================================
// Cycle de vie ISA-18.2 (docs/contrats-socle.md § 5.2)
// =============================================================================

#[derive(Deserialize)]
pub struct EtatQuery {
    /// `true` : compteurs seulement (pastille de la barre de navigation).
    resume: Option<bool>,
}

/// État de chaque alarme active ou revenue sans acquittement, et compteurs.
///
/// `GET /api/v1/alerts/etat`
pub async fn etat_alarmes(
    State(state): State<AppState>,
    Query(q): Query<EtatQuery>,
) -> Result<Json<EtatIsa>, (StatusCode, String)> {
    let engine = engine_of(&state)?;
    let mut e = spawn_blocking(move || engine.etat_isa())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if q.resume == Some(true) {
        e.alarmes.clear();
    }
    Ok(Json(e))
}

#[derive(Deserialize)]
pub struct AcquitterRequest {
    regle:    Option<String>,
    #[serde(default)]
    instance: String,
    /// `true` : toutes les alarmes revenues sans acquittement (pas les actives).
    #[serde(default)]
    revenues: bool,
}

#[derive(Serialize)]
pub struct AcquitterResponse {
    pub ok:        bool,
    /// Déclenchements acquittés dans le journal.
    pub acquittes: usize,
}

/// Acquitte une alarme (`{regle, instance}`) ou toutes les alarmes revenues
/// (`{revenues: true}`).
///
/// `POST /api/v1/alerts/etat/acquitter`
pub async fn acquitter_alarme(
    State(state): State<AppState>,
    origine: Origine,
    Json(req): Json<AcquitterRequest>,
) -> Result<Json<AcquitterResponse>, (StatusCode, String)> {
    let engine = engine_of(&state)?;
    if !req.revenues && req.regle.as_deref().is_none_or(|r| r.trim().is_empty()) {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "règle manquante".to_string()));
    }
    let n = spawn_blocking(move || match req.regle {
        Some(r) if !req.revenues => engine.acquitter_alarme(&r, &req.instance, &origine.0),
        _ => engine.acquitter_revenues(&origine.0),
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(AcquitterResponse { ok: true, acquittes: n }))
}

#[derive(Deserialize)]
pub struct SommeilRequest {
    regle:    String,
    #[serde(default)]
    instance: String,
    duree_s:  u64,
    motif:    String,
}

/// Met une alarme en sommeil pour une durée avec un motif : silence limité à sa règle et
/// à son instance (le lever par `silences/{id}/expire` la réveille).
///
/// `POST /api/v1/alerts/etat/sommeil`
pub async fn endormir_alarme(
    State(state): State<AppState>,
    origine: Origine,
    Json(req): Json<SommeilRequest>,
) -> Result<Json<SilenceResponse>, (StatusCode, Json<SilenceResponse>)> {
    let fail = |code, errors| (code, Json(SilenceResponse { ok: false, errors, silence: None }));
    let engine = state
        .alert_engine
        .clone()
        .ok_or_else(|| fail(StatusCode::SERVICE_UNAVAILABLE, vec!["AlertEngine désactivé".into()]))?;
    let res = spawn_blocking(move || engine.endormir_alarme(&req.regle, &req.instance, req.duree_s, &req.motif, &origine.0))
        .await
        .map_err(|e| fail(StatusCode::INTERNAL_SERVER_ERROR, vec![e.to_string()]))?;
    match res {
        Ok(s) => Ok(Json(SilenceResponse { ok: true, errors: vec![], silence: Some(s) })),
        Err(errors) => Err(fail(StatusCode::UNPROCESSABLE_ENTITY, errors)),
    }
}

#[derive(Deserialize)]
pub struct IndicateursQuery {
    /// Période en jours (1 à 90, défaut 7).
    jours: Option<i64>,
}

/// Indicateurs ISA-18.2 : alarmes par jour, avalanches, permanentes, battantes, top 10,
/// acquittement.
///
/// `GET /api/v1/alerts/indicateurs`
pub async fn indicateurs_alarmes(
    State(state): State<AppState>,
    Query(q): Query<IndicateursQuery>,
) -> Result<Json<Indicateurs>, (StatusCode, String)> {
    let engine = engine_of(&state)?;
    let jours = q.jours.unwrap_or(7);
    let r = spawn_blocking(move || engine.indicateurs_isa(jours))
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(r))
}
