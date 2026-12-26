//! Module climatiseurs Toshiba — **télémétrie (lecture) + règles horaires/budget
//! (opt-in) + contrôle par présence (opt-in)**.
//!
//! - **Lecture** : souscrit `santuario/toshiba/<zone>/state` (publié par le firmware ESP32
//!   Rust, cf. `docs/toshiba-suzumi-rs-plan.md`), remplit `EnergyState.toshiba_ac[zone]` et
//!   diffuse un événement live.
//! - **Règles** (opt-in `rules_enabled`) : créneaux horaires par unité + budget de
//!   puissance de l'unité extérieure (Tasmota `tasmota_id`), logique pure dans
//!   [`schedule`]. Configuration retenue sur `santuario/toshiba_rules/config` (éditée
//!   depuis /dashboard/toshiba ; défauts publiés au premier démarrage), statut retenu
//!   sur `santuario/toshiba_rules/status`. Mode observation (`dry_run`) : aucune
//!   commande envoyée.
//! - **Présence** (opt-in `control_enabled`) : souscrit la présence FP2
//!   `santuario/toshiba/presence/<zone>` (pont `bridge/aqara-fp2-mqtt`) et, au tick 1 Hz,
//!   émet une commande `santuario/toshiba/<zone>/command` **uniquement sur changement**
//!   d'action (ECO dès absence, OFF après N min, rallumage au retour — cf. plan §18).
//! - **Décision de home-rules** (phase 6 du socle, [`decision`]) : lue sur
//!   `santuario/home-rules/decision/toshiba:<unité>` ; appliquée à la place du créneau pour
//!   les unités au pilote `automatismes` (`toshiba_ac.pilotes`, rechargeable à chaud), si elle
//!   est fraîche et vient d'un automatisme actif, sinon retour automatique aux règles.
//! - **Budget de home-rules** (phase 9.2) : décision `toshiba:budget` (unité à délester, unité
//!   à démarrer) lue sur `santuario/home-rules/decision/toshiba:budget`, appliquée à la place
//!   du choix d'energy-manager si `toshiba_ac.budget_pilote` = `automatismes` (rechargeable à
//!   chaud), mêmes règles de fraîcheur, garde-fous gardés.
//!
//! La logique est **pure et testée** dans [`rules`] et [`schedule`] ; cette boucle ne
//! fait que l'alimenter et publier. Modèle : `logic/deye_command` (tick + MQTT dans un
//! `select!`).

pub mod decision;
pub mod evenements;
pub mod rules;
pub mod schedule;

use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tokio::time::{interval, Duration, Instant};
use tracing::{debug, info, warn};

use crate::bus::AppBus;
use crate::config::ToshibaAcConfig;
use crate::mqtt::topics::publish::toshiba_command;
use crate::types::{EnergyState, LiveEvent, MqttOutgoing};

use rules::{
    parse_presence_zone, parse_zone, presence_command_json, snapshot_from_payload,
    PresenceControl, PresencePayload, ToshibaStatePayload,
};
use schedule::{Engine, Pilotage, PilotageBudget, RulesConfig, UnitObs};

/// Configuration des règles (retenue, écrite par la page /dashboard/toshiba).
pub const RULES_CONFIG_TOPIC: &str = "santuario/toshiba_rules/config";
/// Statut des règles (retenu, lu par la page).
pub const RULES_STATUS_TOPIC: &str = "santuario/toshiba_rules/status";
/// Capteurs de pièce (température °C, nombre ou `{"temperature": x}`), un par unité —
/// publiés par Home Assistant (automatisation `mqtt.publish`).
pub const ROOM_TOPIC_PREFIX: &str = "santuario/toshiba_rules/room/";
/// Période d'évaluation des règles.
const RULES_TICK: Duration = Duration::from_secs(10);
/// Sans configuration retenue reçue après ce délai → publication des défauts.
const RULES_BOOTSTRAP: Duration = Duration::from_secs(15);

/// Topics supplémentaires à souscrire quand les règles sont actives.
pub fn rules_subscriptions(cfg: &ToshibaAcConfig) -> Vec<String> {
    if !(cfg.enabled && cfg.rules_enabled) {
        return Vec::new();
    }
    let mut v = vec![
        "santuario/toshiba/+/availability".to_string(),
        RULES_CONFIG_TOPIC.to_string(),
        format!("{ROOM_TOPIC_PREFIX}+"),
    ];
    if !cfg.tasmota_id.is_empty() {
        v.push(format!("tele/{}/SENSOR", cfg.tasmota_id));
    }
    // Décisions de home-rules (appliquées aux unités au pilote `automatismes`) et décision de
    // budget (appliquée si `budget_pilote` = `automatismes`).
    v.extend(cfg.decision_topics());
    v.push(cfg.budget_topic());
    v
}

/// `partage` : la même section, rechargeable à chaud (`pilotes`, `budget_pilote`, `decision_max_age_secs`),
/// lue à chaque évaluation des règles.
pub async fn spawn(
    cfg: ToshibaAcConfig,
    partage: Arc<RwLock<ToshibaAcConfig>>,
    bus: AppBus,
    state: Arc<RwLock<EnergyState>>,
) {
    if !cfg.enabled {
        debug!("toshiba_ac désactivé (energy_manager.toshiba_ac.enabled=false)");
        return;
    }
    info!(
        zones = ?cfg.zones,
        control_enabled = cfg.control_enabled,
        rules_enabled = cfg.rules_enabled,
        tasmota_id = %cfg.tasmota_id,
        eco_after_secs = cfg.eco_after_secs,
        off_after_secs = cfg.off_after_secs,
        stale_after_secs = cfg.stale_after_secs,
        pilotes = ?cfg.pilotes,
        "toshiba_ac activé"
    );
    crate::supervise::spawn_critical(run(cfg, partage, bus, state));
}

/// Température de pièce : `15.3`, `"15.3"` ou `{"temperature": 15.3}` ; plage -20..50 °C.
fn parse_room_temp(s: &str) -> Option<f32> {
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    let t = match &v {
        serde_json::Value::Number(n) => n.as_f64()?,
        serde_json::Value::String(x) => x.trim().parse().ok()?,
        serde_json::Value::Object(m) => m.get("temperature")?.as_f64()?,
        _ => return None,
    };
    (-20.0..=50.0).contains(&t).then_some(t as f32)
}

/// Extrait `ENERGY.Power` d'un `tele/<id>/SENSOR` Tasmota.
fn tasmota_power(payload: &serde_json::Value) -> Option<f64> {
    payload.get("ENERGY")?.get("Power")?.as_f64()
}

/// Pilotage de chaque unité au pilote `automatismes` : décision applicable ou retour aux
/// règles ; les unités au pilote `energy-manager` n'y figurent pas.
fn pilotage(
    cfg: &ToshibaAcConfig,
    decisions: &BTreeMap<String, decision::Decision>,
    now: chrono::DateTime<chrono::Utc>,
) -> BTreeMap<String, Pilotage> {
    cfg.pilotes
        .iter()
        .filter_map(|(unite, pilote)| {
            match decision::choisir(*pilote, decisions.get(unite), now, cfg.decision_max_age_secs) {
                Ok(d) => Some((unite.clone(), Pilotage::Decision(d.applied()))),
                Err(Some(why)) => Some((unite.clone(), Pilotage::Retour(why))),
                Err(None) => None,
            }
        })
        .collect()
}

/// Pilotage du budget : décision de home-rules applicable, retour au choix d'energy-manager,
/// ou pilote `energy-manager`.
fn pilotage_budget(
    cfg: &ToshibaAcConfig,
    d: Option<&decision::DecisionBudget>,
    now: chrono::DateTime<chrono::Utc>,
) -> PilotageBudget {
    match decision::choisir_budget(cfg.budget_pilote, d, now, cfg.decision_max_age_secs) {
        Ok(d) => PilotageBudget::Decision(d.applied()),
        Err(Some(why)) => PilotageBudget::Retour(why),
        Err(None) => PilotageBudget::EnergyManager,
    }
}

async fn run(cfg: ToshibaAcConfig, partage: Arc<RwLock<ToshibaAcConfig>>, bus: AppBus, state: Arc<RwLock<EnergyState>>) {
    let mut rx = bus.subscribe_mqtt();
    let mut control = PresenceControl::default();
    // Pilote 1 Hz : ré-évalue la présence et émet les commandes changées. La branche
    // est **désactivée** tant que `control_enabled=false` → aucune commande, aucun réveil.
    let mut ticker = interval(Duration::from_secs(1));
    let mut rules_ticker = interval(RULES_TICK);

    let sensor_topic = format!("tele/{}/SENSOR", cfg.tasmota_id);
    let started = Instant::now();
    let mut engine = Engine::default();
    let mut rules_cfg: Option<RulesConfig> = None;
    let mut rules_cfg_error: Option<String> = None;
    let mut bootstrapped = false;
    let mut obs: BTreeMap<String, UnitObs> = BTreeMap::new();
    // Dernière décision de home-rules par unité, et sujets lus (unités de `zones` et de `pilotes`).
    let mut decisions: BTreeMap<String, decision::Decision> = BTreeMap::new();
    let decision_topics = cfg.decision_topics();
    let mut refusees: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    // Source de chaque unité au pilote `automatismes` au tick précédent : changement journalisé.
    let mut sources: BTreeMap<String, &'static str> = BTreeMap::new();
    // Décision de budget de home-rules, refus déjà signalé, source au tick précédent.
    let budget_topic = cfg.budget_topic();
    let mut decision_budget: Option<decision::DecisionBudget> = None;
    let mut budget_refusee = false;
    // Trace de la décision de chaque unité et du budget, avec sa première réception (socle § 6).
    let mut traces_vues: BTreeMap<String, (String, chrono::DateTime<chrono::Utc>)> = BTreeMap::new();
    let mut trace_budget: Option<(String, chrono::DateTime<chrono::Utc>)> = None;
    let mut source_budget: &'static str = "energy-manager";

    loop {
        tokio::select! {
            _ = ticker.tick(), if cfg.control_enabled => {
                let now = chrono::Utc::now();
                for (zone, action) in control.evaluate(now, cfg.eco_after_secs, cfg.off_after_secs) {
                    let payload = presence_command_json(action);
                    bus.publish(MqttOutgoing::raw(toshiba_command(&zone), payload, false)).await;
                    info!("toshiba_ac[{zone}] présence → {action:?} : commande {payload}");
                }
            }

            _ = rules_ticker.tick(), if cfg.rules_enabled => {
                // Aucune configuration retenue après le délai : publier les défauts
                // (une seule fois ; la page les modifie ensuite).
                if rules_cfg.is_none() && rules_cfg_error.is_none() && !bootstrapped
                    && started.elapsed() >= RULES_BOOTSTRAP
                {
                    bootstrapped = true;
                    let json = schedule::default_config_json();
                    bus.publish(MqttOutgoing::raw(RULES_CONFIG_TOPIC, json, true)).await;
                    rules_cfg = Some(RulesConfig::default());
                    info!("toshiba_ac règles : configuration par défaut publiée ({RULES_CONFIG_TOPIC})");
                }
                let Some(rc) = rules_cfg.as_ref() else { continue };
                let now = chrono::Utc::now();
                let local = chrono::Local::now().naive_local();
                let (pil, pb) = {
                    let partagee = partage.read().await;
                    (pilotage(&partagee, &decisions, now), pilotage_budget(&partagee, decision_budget.as_ref(), now))
                };
                let src = match &pb {
                    PilotageBudget::Decision(_) => "automatismes",
                    PilotageBudget::Retour(_) => "retour",
                    PilotageBudget::EnergyManager => "energy-manager",
                };
                if src != source_budget {
                    match &pb {
                        PilotageBudget::Decision(a) => info!(
                            "toshiba_ac budget : pilote automatismes — décision de home-rules appliquée (automatisme {})",
                            a.automatisme.as_deref().unwrap_or("?")
                        ),
                        PilotageBudget::Retour(why) => {
                            warn!("toshiba_ac budget : pilote automatismes — retour au choix d'energy-manager ({why})")
                        }
                        PilotageBudget::EnergyManager => info!("toshiba_ac budget : pilote energy-manager — choix d'energy-manager"),
                    }
                    source_budget = src;
                }
                for unite in pil.keys().chain(sources.keys()).cloned().collect::<std::collections::BTreeSet<_>>() {
                    let source = match pil.get(&unite) {
                        Some(Pilotage::Decision(_)) => "automatismes",
                        Some(Pilotage::Retour(_)) => "retour",
                        None => "energy-manager",
                    };
                    if sources.get(&unite).copied().unwrap_or("energy-manager") != source {
                        match pil.get(&unite) {
                            Some(Pilotage::Decision(a)) => info!(
                                "toshiba_ac[{unite}] pilote automatismes — décision de home-rules appliquée (automatisme {})",
                                a.automatisme.as_deref().unwrap_or("?")
                            ),
                            Some(Pilotage::Retour(why)) => {
                                warn!("toshiba_ac[{unite}] pilote automatismes — retour aux règles d'energy-manager ({why})")
                            }
                            None => info!("toshiba_ac[{unite}] pilote energy-manager — règles d'energy-manager"),
                        }
                    }
                    if source == "energy-manager" {
                        sources.remove(&unite);
                    } else {
                        sources.insert(unite, source);
                    }
                }
                let (cmds, mut status) = engine.tick_complet(rc, &obs, &pil, &pb, now, local);
                status.config_error = rules_cfg_error.clone();
                for c in cmds {
                    info!("toshiba_ac[{}] règle → commande {}", c.node, c.payload);
                    // Décision et commande tracées (socle), publiées avant la commande ; trace de
                    // la décision de home-rules appliquée, reprise.
                    let reprise = evenements::trace_reprise(&c, &status, traces_vues.get(&c.node), trace_budget.as_ref(), now);
                    for e in evenements::pour_commande(&c, &status, now, reprise) {
                        bus.publish(MqttOutgoing::raw(evenements::SUJET, e, false)).await;
                    }
                    bus.publish(MqttOutgoing::raw(toshiba_command(&c.node), c.payload, false)).await;
                }
                bus.publish(MqttOutgoing::retained(RULES_STATUS_TOPIC, &status)).await;
            }

            result = rx.recv() => {
                let msg = match result {
                    Ok(m) => m,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        warn!("toshiba_ac MQTT subscriber lagged, dropped {n} message(s)");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };

                // 1) Télémétrie d'état (lecture seule) : santuario/toshiba/<zone>/state.
                if let Some(zone) = parse_zone(&msg.topic) {
                    let Some(payload) = msg.json::<ToshibaStatePayload>() else {
                        debug!("toshiba_ac: JSON d'état invalide sur {}", msg.topic);
                        continue;
                    };
                    let now = chrono::Utc::now();
                    if cfg.rules_enabled {
                        let o = obs.entry(zone.to_string()).or_default();
                        o.power = payload.power;
                        o.preset = payload.preset.clone();
                        o.pwr_level = payload.pwr_level;
                        o.target_temp = payload.target_temp;
                        o.fan = payload.fan.clone();
                        o.mode = payload.mode.clone();
                        o.room_temp = payload.current_temp;
                        o.updated = Some(now);
                    }
                    let snap = snapshot_from_payload(payload, now);
                    state
                        .write()
                        .await
                        .toshiba_ac
                        .insert(zone.to_string(), snap.clone());
                    bus.emit_live(LiveEvent::new(format!("toshiba_{zone}"), &snap));
                    debug!("toshiba_ac[{zone}] mis à jour (mode={:?})", snap.mode);
                    continue;
                }

                if cfg.rules_enabled {
                    // 1a) Décision de budget de home-rules : un message vide ou illisible efface
                    //     la précédente (rien d'inconnu n'est appliqué).
                    if msg.topic == budget_topic {
                        if msg.payload.is_empty() {
                            decision_budget = None;
                            trace_budget = None;
                        } else {
                            match decision::parse_budget(&msg.payload, &cfg.zones) {
                                Ok(d) => {
                                    budget_refusee = false;
                                    trace_budget = evenements::trace_vue(trace_budget.take(), d.trace_id.as_deref(), chrono::Utc::now());
                                    decision_budget = Some(d);
                                }
                                Err(e) => {
                                    decision_budget = None;
                                    trace_budget = None;
                                    // Une fois jusqu'à la prochaine décision lisible.
                                    if !budget_refusee {
                                        budget_refusee = true;
                                        warn!("toshiba_ac budget : décision de home-rules ignorée ({e})");
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    // 1b) Décision de home-rules : un message vide ou illisible efface la
                    //     précédente (rien d'inconnu n'est appliqué).
                    if decision_topics.contains(&msg.topic) {
                        let unite = msg.topic[cfg.decision_prefix.len()..].to_string();
                        if msg.payload.is_empty() {
                            decisions.remove(&unite);
                            traces_vues.remove(&unite);
                        } else {
                            match decision::parse(&msg.payload) {
                                Ok(d) => {
                                    refusees.remove(&unite);
                                    if let Some(t) = evenements::trace_vue(traces_vues.remove(&unite), d.trace_id.as_deref(), chrono::Utc::now()) {
                                        traces_vues.insert(unite.clone(), t);
                                    }
                                    decisions.insert(unite, d);
                                }
                                Err(e) => {
                                    decisions.remove(&unite);
                                    traces_vues.remove(&unite);
                                    // Une fois par unité jusqu'à la prochaine décision lisible.
                                    if refusees.insert(unite.clone()) {
                                        warn!("toshiba_ac[{unite}] décision de home-rules ignorée ({e})");
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    // 2) Disponibilité (LWT) d'une unité.
                    if let Some(zone) = msg
                        .topic
                        .strip_prefix("santuario/toshiba/")
                        .and_then(|r| r.strip_suffix("/availability"))
                        .filter(|z| !z.is_empty() && !z.contains('/'))
                    {
                        obs.entry(zone.to_string()).or_default().online =
                            msg.payload_str().trim() == "online";
                        continue;
                    }
                    // 3) Puissance de l'unité extérieure (Tasmota « Climatisation »).
                    if msg.topic == sensor_topic {
                        if let Some(w) = msg.json::<serde_json::Value>().as_ref().and_then(tasmota_power) {
                            engine.on_power(chrono::Utc::now(), w);
                        }
                        continue;
                    }
                    // 3b) Capteur de pièce indépendant.
                    if let Some(zone) = msg.topic.strip_prefix(ROOM_TOPIC_PREFIX).filter(|z| !z.is_empty()) {
                        match parse_room_temp(msg.payload_str().trim()) {
                            Some(t) => {
                                let o = obs.entry(zone.to_string()).or_default();
                                o.room_ext = Some(t);
                                o.room_ext_at = Some(chrono::Utc::now());
                            }
                            None => debug!("toshiba_ac: température de pièce illisible sur {}", msg.topic),
                        }
                        continue;
                    }
                    // 4) Configuration des règles (retenue).
                    if msg.topic == RULES_CONFIG_TOPIC {
                        match serde_json::from_str::<RulesConfig>(msg.payload_str().trim())
                            .map_err(|e| format!("JSON invalide : {e}"))
                            .and_then(|c| c.validate().map(|_| c))
                        {
                            Ok(c) => {
                                let modes: Vec<String> = c.units.iter().map(|(n, u)| format!("{n}={:?}", c.unit_mode(u))).collect();
                                info!(budget_w = c.budget_w, modes = %modes.join(" "), "toshiba_ac règles : configuration reçue");
                                rules_cfg = Some(c);
                                rules_cfg_error = None;
                            }
                            Err(e) => {
                                warn!("toshiba_ac règles : configuration refusée ({e}) — précédente conservée");
                                rules_cfg_error = Some(e);
                            }
                        }
                        continue;
                    }
                }

                // 5) Présence FP2 : santuario/toshiba/presence/<zone> (contrôle opt-in).
                //    Ignorée tant que control_enabled=false (rien à piloter).
                if cfg.control_enabled {
                    if let Some(zone) = parse_presence_zone(&msg.topic) {
                        match msg.json::<PresencePayload>() {
                            Some(p) => control.on_presence(zone, p.present, chrono::Utc::now()),
                            None => debug!("toshiba_ac: présence JSON invalide sur {}", msg.topic),
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod room_tests {
    use super::parse_room_temp;

    #[test]
    fn room_temperature_formats() {
        assert_eq!(parse_room_temp("15.3"), Some(15.3));
        assert_eq!(parse_room_temp("\"15.3\""), Some(15.3));
        assert_eq!(parse_room_temp(r#"{"temperature":14.9}"#), Some(14.9));
        assert_eq!(parse_room_temp("unavailable"), None);
        assert_eq!(parse_room_temp("\"unknown\""), None);
        assert_eq!(parse_room_temp("99"), None);
    }
}
