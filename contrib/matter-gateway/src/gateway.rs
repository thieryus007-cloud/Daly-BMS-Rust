//! Cœur de la passerelle : un abonnement Matter par nœud (joker, comme HA),
//! carte des attributs, états publiés sur MQTT, mise en service, commandes.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use matter_codec::Tag;
use matter_controller::{
    AttributePath, AttributeReport, CommandPath, EventPath, EventReport, ImStatus,
    InvokeResult, MatterController, NodeInfo, ReadPath, SubscriptionEvent, Value,
};
use serde::Serialize;
use serde_json::{json, Value as Json};
use tokio::task::AbortHandle;

use crate::commands::{self, Action};
use crate::config::Config;
use crate::labels::{self, Labels};
use crate::model::{self, AttrMap};
use crate::mqtt::Publisher;
use crate::otbr;

/// Délai entre deux démarrages d'abonnement au lancement (étalement).
const STAGGER: Duration = Duration::from_secs(2);
const BACKOFF_MIN: Duration = Duration::from_secs(10);
const BACKOFF_MAX: Duration = Duration::from_secs(300);
const COMMISSION_TIMEOUT: Duration = Duration::from_secs(180);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
/// Relecture complète après des rapports perdus (appareil endormi : délai long).
const RESYNC_TIMEOUT: Duration = Duration::from_secs(60);

#[must_use]
pub fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Le message d'erreur ne doit jamais contenir le code d'appairage.
fn redact(msg: &str, code: &str) -> String {
    if code.is_empty() {
        msg.to_owned()
    } else {
        msg.replace(code, "<code>")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Connecting,
    Subscribed,
    Resubscribing,
    Failed,
}

pub struct NodeEntry {
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub commissioned_label: Option<String>,
    pub attrs: AttrMap,
    pub link: Link,
    pub last_report: Option<u64>,
    pub last_error: Option<String>,
    pub max_interval: Option<u16>,
    pub resubscriptions: u64,
    /// Rapports perdus (file pleine) depuis le démarrage.
    pub lagged: u64,
    /// Relecture complète en cours après une perte.
    pub resyncing: bool,
    pub max_event_number: Option<u64>,
    pub last_events: BTreeMap<u16, Json>,
    pub dirty: bool,
}

impl NodeEntry {
    fn new(info: &NodeInfo) -> Self {
        Self {
            vendor_id: info.vendor_id,
            product_id: info.product_id,
            commissioned_label: info.label.clone(),
            attrs: AttrMap::new(),
            link: Link::Connecting,
            last_report: None,
            last_error: None,
            max_interval: None,
            resubscriptions: 0,
            lagged: 0,
            resyncing: false,
            max_event_number: None,
            last_events: BTreeMap::new(),
            dirty: true,
        }
    }
}

/// Erreur renvoyée à l'API HTTP (code HTTP choisi par `http.rs`).
#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Forbidden(String),
    NotFound,
    Busy,
    Device(String),
    Timeout(String),
    Internal(String),
}

pub struct Gateway {
    pub cfg: Config,
    pub controller: MatterController,
    pub publisher: Publisher,
    nodes: Mutex<BTreeMap<u64, NodeEntry>>,
    otbr: Mutex<BTreeMap<String, Json>>,
    labels: Mutex<Labels>,
    tasks: Mutex<HashMap<u64, AbortHandle>>,
    commissioning: tokio::sync::Mutex<()>,
    started_at: u64,
}

impl Gateway {
    #[must_use]
    pub fn new(cfg: Config, controller: MatterController, publisher: Publisher, labels: Labels) -> Arc<Self> {
        Arc::new(Self {
            cfg,
            controller,
            publisher,
            nodes: Mutex::new(BTreeMap::new()),
            otbr: Mutex::new(BTreeMap::new()),
            labels: Mutex::new(labels),
            tasks: Mutex::new(HashMap::new()),
            commissioning: tokio::sync::Mutex::new(()),
            started_at: now_s(),
        })
    }

    /// Démarre un abonnement pour chaque nœud déjà mis en service.
    ///
    /// # Errors
    /// Contrôleur arrêté.
    pub async fn start_known_nodes(self: &Arc<Self>) -> anyhow::Result<usize> {
        let known = self.controller.nodes().await?;
        for (i, info) in known.iter().enumerate() {
            lock(&self.nodes).insert(info.node_id, NodeEntry::new(info));
            let delay = STAGGER * u32::try_from(i).unwrap_or(u32::MAX);
            self.spawn_worker(info.node_id, delay);
        }
        Ok(known.len())
    }

    fn spawn_worker(self: &Arc<Self>, node_id: u64, delay: Duration) {
        let gw = self.clone();
        let h = tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            gw.run_node(node_id).await;
        });
        if let Some(old) = lock(&self.tasks).insert(node_id, h.abort_handle()) {
            old.abort();
        }
    }

    /// Boucle d'un nœud : abonnement joker (tous attributs) + événements du
    /// cluster Switch (boutons), réabonnement automatique par la bibliothèque,
    /// nouvel essai avec attente croissante si l'abonnement échoue.
    async fn run_node(self: Arc<Self>, node_id: u64) {
        let node = self.controller.node(node_id);
        let mut switch_events = EventPath::default();
        switch_events.cluster = Some(model::CL_SWITCH);
        switch_events.is_urgent = Some(true);
        let max = self.cfg.controller.max_interval_s;
        let mut backoff = BACKOFF_MIN;
        loop {
            self.update(node_id, |e| e.link = Link::Connecting);
            match node.subscribe(&[ReadPath::all()], &[switch_events], 1, max).await {
                Ok(mut sub) => {
                    backoff = BACKOFF_MIN;
                    let mut tick = tokio::time::interval(Duration::from_secs(1));
                    loop {
                        tokio::select! {
                            ev = sub.next() => match ev {
                                None => break,
                                Some(SubscriptionEvent::Report(r)) => self.on_report(node_id, r),
                                Some(SubscriptionEvent::Event(e)) => self.on_event(node_id, e).await,
                                Some(SubscriptionEvent::Established { max_interval, .. }) => {
                                    tracing::info!(node = node_id, max_interval, "abonnement établi");
                                    self.update(node_id, |e| {
                                        e.link = Link::Subscribed;
                                        e.max_interval = Some(max_interval);
                                        e.last_error = None;
                                    });
                                }
                                Some(SubscriptionEvent::Resubscribing { cause }) => {
                                    tracing::warn!(node = node_id, "réabonnement : {cause}");
                                    self.update(node_id, |e| {
                                        e.link = Link::Resubscribing;
                                        e.resubscriptions += 1;
                                        e.last_error = Some(cause.to_string());
                                    });
                                }
                                Some(SubscriptionEvent::Lagged { dropped }) => {
                                    tracing::warn!(node = node_id, dropped, "rapports perdus (retard) : relecture complète");
                                    let n = u64::try_from(dropped).unwrap_or(u64::MAX);
                                    self.update(node_id, |e| e.lagged = e.lagged.saturating_add(n));
                                    self.clone().spawn_resync(node_id);
                                }
                                Some(_) => {}
                            },
                            _ = tick.tick() => self.flush(node_id).await,
                        }
                    }
                    self.update(node_id, |e| {
                        e.link = Link::Failed;
                        e.last_error = Some("abonnement terminé".into());
                    });
                }
                Err(err) => {
                    tracing::warn!(node = node_id, "abonnement impossible : {err}");
                    self.update(node_id, |e| {
                        e.link = Link::Failed;
                        e.last_error = Some(err.to_string());
                    });
                }
            }
            self.flush(node_id).await;
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(BACKOFF_MAX);
        }
    }

    /// Modifie l'entrée du nœud et la marque à republier.
    fn update(&self, node_id: u64, f: impl FnOnce(&mut NodeEntry)) {
        if let Some(e) = lock(&self.nodes).get_mut(&node_id) {
            f(e);
            e.dirty = true;
        }
    }

    fn on_report(&self, node_id: u64, r: AttributeReport) {
        if skipped(&r.path) {
            return;
        }
        self.update(node_id, |e| {
            e.attrs.insert((r.path.endpoint, r.path.cluster, r.path.attribute), r.value);
            e.last_report = Some(now_s());
        });
    }

    /// Relit tous les attributs du nœud (une lecture ne passe pas par la file
    /// de l'abonnement, elle ne peut pas déborder). Une seule à la fois.
    fn spawn_resync(self: Arc<Self>, node_id: u64) {
        {
            let mut nodes = lock(&self.nodes);
            let Some(e) = nodes.get_mut(&node_id) else { return };
            if e.resyncing {
                return;
            }
            e.resyncing = true;
        }
        tokio::spawn(async move {
            let node = self.controller.node(node_id);
            let res = tokio::time::timeout(RESYNC_TIMEOUT, node.read(&[ReadPath::all()])).await;
            let items = match res {
                Ok(Ok(items)) => Some(items),
                Ok(Err(err)) => {
                    tracing::warn!(node = node_id, "relecture complète impossible : {err}");
                    None
                }
                Err(_) => {
                    tracing::warn!(node = node_id, "relecture complète : pas de réponse");
                    None
                }
            };
            let count = items.as_ref().map_or(0, Vec::len);
            self.update(node_id, |e| {
                for (p, v) in items.into_iter().flatten() {
                    if !skipped(&p) {
                        e.attrs.insert((p.endpoint, p.cluster, p.attribute), v);
                    }
                }
                e.resyncing = false;
            });
            if count > 0 {
                tracing::info!(node = node_id, attributs = count, "relecture complète faite");
            }
        });
    }

    async fn on_event(&self, node_id: u64, ev: EventReport) {
        let EventReport::Data(item) = ev else { return };
        if item.path.cluster != Some(model::CL_SWITCH) {
            return;
        }
        let Some(ep) = item.path.endpoint else { return };
        let name = item.path.event.map_or("unknown", model::switch_event_name);
        let (position, presses) = model::switch_event_fields(&item.value);
        let payload = {
            let mut nodes = lock(&self.nodes);
            let Some(e) = nodes.get_mut(&node_id) else { return };
            let fresh = e.max_event_number.is_none_or(|m| item.event_number > m);
            if fresh {
                e.max_event_number = Some(item.event_number);
            }
            // Événements d'amorçage (historique rejoué avant « établi ») : ignorés.
            if !fresh || e.link != Link::Subscribed {
                return;
            }
            let j = json!({
                "node_id": node_id,
                "endpoint": ep,
                "event": name,
                "position": position,
                "presses": presses,
                "at": now_s(),
            });
            e.last_events.insert(ep, j.clone());
            e.last_report = Some(now_s());
            e.dirty = true;
            j
        };
        let mut payload = payload;
        payload["label"] = json!(self.label_of(node_id));
        self.publisher
            .publish_json(&format!("node/{node_id}/event"), &payload, false)
            .await;
    }

    fn label_of(&self, node_id: u64) -> String {
        let nodes = lock(&self.nodes);
        nodes
            .get(&node_id)
            .map_or_else(|| format!("Nœud {node_id}"), |e| self.label_for(node_id, e))
    }

    fn label_for(&self, node_id: u64, e: &NodeEntry) -> String {
        if let Some(l) = lock(&self.labels).get(node_id) {
            return l.to_owned();
        }
        let basic = model::basic_info(&e.attrs);
        e.commissioned_label
            .clone()
            .or_else(|| basic.get("node_label").and_then(Json::as_str).map(str::to_owned))
            .or_else(|| basic.get("product").and_then(Json::as_str).map(str::to_owned))
            .unwrap_or_else(|| format!("Nœud {node_id}"))
    }

    fn state_json(&self, node_id: u64, e: &NodeEntry) -> Json {
        let kinds = model::classify(&e.attrs);
        json!({
            "node_id": node_id,
            "label": self.label_for(node_id, e),
            "kind": kinds[0],
            "kinds": kinds,
            "vendor_id": e.vendor_id,
            "product_id": e.product_id,
            "info": model::basic_info(&e.attrs),
            "available": e.link == Link::Subscribed,
            "link": e.link,
            "sleepy": model::is_sleepy(&e.attrs),
            "last_report": e.last_report,
            "max_interval_s": e.max_interval,
            "resubscriptions": e.resubscriptions,
            "lagged": e.lagged,
            "error": e.last_error,
            "values": model::derive_values(&e.attrs),
            "last_events": e.last_events,
            "thread": model::thread_info(&e.attrs),
            "control": self.cfg.control.allows(node_id),
            "updated_at": now_s(),
        })
    }

    /// Publie l'état du nœud s'il a changé depuis la dernière publication.
    async fn flush(&self, node_id: u64) {
        let state = {
            let mut nodes = lock(&self.nodes);
            match nodes.get_mut(&node_id) {
                Some(e) if e.dirty => {
                    e.dirty = false;
                    let e = &*e;
                    Some(self.state_json(node_id, e))
                }
                _ => None,
            }
        };
        if let Some(s) = state {
            self.publisher
                .publish_json(&format!("node/{node_id}/state"), &s, true)
                .await;
        }
    }

    /// États courants de tous les nœuds (API locale).
    #[must_use]
    pub fn snapshot(&self) -> Vec<Json> {
        let nodes = lock(&self.nodes);
        nodes.iter().map(|(id, e)| self.state_json(*id, e)).collect()
    }

    /// Dernier état connu des OTBR (API locale).
    #[must_use]
    pub fn otbr_snapshot(&self) -> Vec<Json> {
        lock(&self.otbr).values().cloned().collect()
    }

    fn stats_json(&self) -> Json {
        let (count, available) = {
            let nodes = lock(&self.nodes);
            let up = nodes.values().filter(|e| e.link == Link::Subscribed).count();
            (nodes.len(), up)
        };
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "started_at": self.started_at,
            "uptime_s": now_s().saturating_sub(self.started_at),
            "nodes": count,
            "available": available,
            "control_enabled": self.cfg.control.enabled,
            "control_allow": self.cfg.control.allow,
            "fabric_label": self.cfg.controller.fabric_label,
            "otbr": self.cfg.otbr.len(),
            "at": now_s(),
        })
    }

    pub async fn publish_stats(&self) {
        let s = self.stats_json();
        self.publisher.publish_json("gateway/stats", &s, true).await;
    }

    /// Après une (re)connexion MQTT : tout republier (les messages retenus ont
    /// pu être perdus si le broker a redémarré sans persistance).
    pub async fn republish_all(&self) {
        for e in lock(&self.nodes).values_mut() {
            e.dirty = true;
        }
        let cached: Vec<(String, Json)> = lock(&self.otbr)
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (name, j) in cached {
            self.publisher
                .publish_json(&format!("otbr/{name}/state"), &j, true)
                .await;
        }
        self.publish_stats().await;
    }

    /// Interroge les OTBR à intervalle fixe (lecture seule, `GET /node`).
    pub async fn run_otbr(self: Arc<Self>) {
        if self.cfg.otbr.is_empty() {
            return;
        }
        let mut last_ok: HashMap<String, u64> = HashMap::new();
        let mut seen: HashMap<String, (bool, Json)> = HashMap::new();
        let mut tick = tokio::time::interval(Duration::from_secs(self.cfg.otbr_interval_s));
        loop {
            tick.tick().await;
            for o in &self.cfg.otbr {
                let res = otbr::fetch_node(&o.host, o.port, Duration::from_secs(5)).await;
                let now = now_s();
                if res.is_ok() {
                    last_ok.insert(o.name.clone(), now);
                }
                let j = otbr::status_json(o, now, &res, last_ok.get(&o.name).copied());
                // Journal des changements seulement (hors ligne, retour, rôle Thread).
                let state = (res.is_ok(), j["role"].clone());
                if seen.get(&o.name) != Some(&state) {
                    match &res {
                        Ok(_) => tracing::info!(otbr = %o.name, role = %state.1, "OTBR joignable"),
                        Err(e) => tracing::warn!(otbr = %o.name, "OTBR injoignable : {e:#}"),
                    }
                    seen.insert(o.name.clone(), state);
                }
                lock(&self.otbr).insert(o.name.clone(), j.clone());
                self.publisher
                    .publish_json(&format!("otbr/{}/state", o.name), &j, true)
                    .await;
            }
        }
    }

    /// Mise en service par IP (fenêtre ouverte par un autre administrateur,
    /// ou appareil Wi-Fi/Ethernet en mode appairage). Une seule à la fois.
    ///
    /// # Errors
    /// Code invalide, mise en service déjà en cours, échec de l'appareil.
    pub async fn commission(self: &Arc<Self>, code: &str, label: Option<&str>) -> Result<Json, ApiError> {
        let label = match label.map(str::trim).filter(|l| !l.is_empty()) {
            Some(l) => Some(labels::clean(l).map_err(ApiError::BadRequest)?),
            None => None,
        };
        let code = code.trim();
        if code.is_empty() || code.len() > 64 {
            return Err(ApiError::BadRequest("code d'appairage manquant ou trop long".into()));
        }
        let _guard = self.commissioning.try_lock().map_err(|_| ApiError::Busy)?;
        tracing::info!("mise en service par IP demandée");
        let res = tokio::time::timeout(
            COMMISSION_TIMEOUT,
            self.controller.commission(code, label.clone()),
        )
        .await;
        let info = match res {
            Err(_) => {
                return Err(ApiError::Timeout(format!(
                    "mise en service non terminée en {} s",
                    COMMISSION_TIMEOUT.as_secs()
                )))
            }
            Ok(Err(matter_controller::Error::SetupCode(_))) => {
                return Err(ApiError::BadRequest("code d'appairage invalide".into()))
            }
            Ok(Err(e)) => return Err(ApiError::Device(redact(&format!("{e:#}"), code))),
            Ok(Ok(info)) => info,
        };
        let node_id = info.node_id;
        tracing::info!(node = node_id, "appareil mis en service");
        let node = self.controller.node(node_id);
        match tokio::time::timeout(
            COMMAND_TIMEOUT,
            node.update_fabric_label(&self.cfg.controller.fabric_label),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(node = node_id, "libellé de fabric : {e}"),
            Err(_) => tracing::warn!(node = node_id, "libellé de fabric : pas de réponse"),
        }
        if let Some(l) = &label {
            if let Err(e) = lock(&self.labels).set(node_id, Some(l.clone())) {
                tracing::warn!(node = node_id, "nom non enregistré : {e:#}");
            }
        }
        lock(&self.nodes).insert(node_id, NodeEntry::new(&info));
        self.spawn_worker(node_id, Duration::ZERO);
        Ok(json!({
            "ok": true,
            "node_id": node_id,
            "vendor_id": info.vendor_id,
            "product_id": info.product_id,
        }))
    }

    /// Commande d'un actionneur, seulement si `[control]` l'autorise.
    ///
    /// # Errors
    /// Commandes désactivées, nœud inconnu, action impossible, refus ou silence de l'appareil.
    pub async fn command(&self, node_id: u64, action: Action) -> Result<Json, ApiError> {
        if !self.cfg.control.enabled {
            return Err(ApiError::Forbidden(
                "commandes désactivées (HA pilote encore les appareils : [control] enabled = false)".into(),
            ));
        }
        if !self.cfg.control.allows(node_id) {
            return Err(ApiError::Forbidden(format!("nœud {node_id} absent de [control] allow")));
        }
        let planned = {
            let nodes = lock(&self.nodes);
            let e = nodes.get(&node_id).ok_or(ApiError::NotFound)?;
            commands::plan(action, &e.attrs).map_err(ApiError::BadRequest)?
        };
        tracing::info!(node = node_id, ?action, "commande");
        let node = self.controller.node(node_id);
        match tokio::time::timeout(COMMAND_TIMEOUT, node.invoke(planned.path, planned.fields)).await {
            Err(_) => Err(ApiError::Timeout("pas de réponse de l'appareil en 15 s".into())),
            Ok(Err(e)) => Err(ApiError::Device(e.to_string())),
            Ok(Ok(InvokeResult::Status(ImStatus::Failure(c)))) => {
                Err(ApiError::Device(format!("refus de l'appareil (statut 0x{c:02X})")))
            }
            Ok(Ok(_)) => Ok(json!({ "ok": true })),
        }
    }

    /// Renomme un appareil (côté Pi5 seulement).
    ///
    /// # Errors
    /// Nom invalide, nœud inconnu, fichier non écrit.
    pub fn set_label(&self, node_id: u64, label: &str) -> Result<Json, ApiError> {
        let l = labels::clean(label).map_err(ApiError::BadRequest)?;
        if !lock(&self.nodes).contains_key(&node_id) {
            return Err(ApiError::NotFound);
        }
        lock(&self.labels)
            .set(node_id, Some(l))
            .map_err(|e| ApiError::Internal(format!("{e:#}")))?;
        self.update(node_id, |_| {});
        Ok(json!({ "ok": true }))
    }

    /// Relance tout de suite les abonnements d'un nœud en attente.
    ///
    /// # Errors
    /// Nœud inconnu ou contrôleur arrêté.
    pub async fn resubscribe(&self, node_id: u64) -> Result<Json, ApiError> {
        if !lock(&self.nodes).contains_key(&node_id) {
            return Err(ApiError::NotFound);
        }
        let n = self
            .controller
            .resubscribe_now(node_id)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok(json!({ "ok": true, "subscriptions": n }))
    }

    /// Retire la fabric Pi5 de l'appareil (`RemoveFabric` sur notre propre index,
    /// les autres fabrics, HA ou Apple, ne sont pas touchées), puis oublie le
    /// nœud. `force` : oublier même si l'appareil ne répond pas.
    ///
    /// # Errors
    /// Nœud inconnu ; appareil muet ou refus sans `force`.
    pub async fn remove(&self, node_id: u64, force: bool) -> Result<Json, ApiError> {
        if !lock(&self.nodes).contains_key(&node_id) {
            return Err(ApiError::NotFound);
        }
        let node = self.controller.node(node_id);
        let attempt = tokio::time::timeout(Duration::from_secs(30), async {
            let cur = node
                .read(&[ReadPath::concrete(0, model::CL_OPCREDS, 5)])
                .await
                .map_err(|e| e.to_string())?;
            let idx = cur
                .iter()
                .find_map(|(_, v)| model::uint(v))
                .ok_or_else(|| "index de fabric courant illisible".to_owned())?;
            let fields = Value::Structure(vec![(Tag::Context(0), Value::Uint(idx))]);
            let path = CommandPath {
                endpoint: 0,
                cluster: model::CL_OPCREDS,
                command: 0x0A,
            };
            match node.invoke(path, fields).await.map_err(|e| e.to_string())? {
                InvokeResult::Data { fields, .. } => {
                    match model::field(&fields, 0).and_then(model::uint) {
                        Some(0) => Ok(()),
                        Some(c) => Err(format!("refus de l'appareil (NOCResponse {c})")),
                        None => Err("réponse NOCResponse illisible".to_owned()),
                    }
                }
                InvokeResult::Status(ImStatus::Success) => Ok(()),
                InvokeResult::Status(ImStatus::Failure(c)) => {
                    Err(format!("refus de l'appareil (statut 0x{c:02X})"))
                }
                _ => Err("réponse inattendue".to_owned()),
            }
        })
        .await
        .unwrap_or_else(|_| Err("pas de réponse en 30 s".to_owned()));
        if let Err(e) = &attempt {
            if !force {
                return Err(ApiError::Device(format!(
                    "{e} ; l'appareil garde la fabric Pi5 (oubli forcé possible s'il est hors service ou réinitialisé)"
                )));
            }
            tracing::warn!(node = node_id, "retrait non confirmé par l'appareil ({e}), oubli forcé");
        }
        if let Some(h) = lock(&self.tasks).remove(&node_id) {
            h.abort();
        }
        self.controller
            .forget_node(node_id)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        lock(&self.nodes).remove(&node_id);
        if let Err(e) = lock(&self.labels).set(node_id, None) {
            tracing::warn!(node = node_id, "nom non retiré : {e:#}");
        }
        self.publisher.clear(&format!("node/{node_id}/state")).await;
        tracing::info!(node = node_id, on_device = attempt.is_ok(), "nœud retiré");
        Ok(json!({ "ok": true, "removed_on_device": attempt.is_ok() }))
    }
}


/// Listes globales (attributs, commandes, événements) et révision : inutiles ici.
fn skipped(p: &AttributePath) -> bool {
    matches!(p.attribute, 0xFFF8..=0xFFFB | 0xFFFD)
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn pairing_code_never_appears_in_errors() {
        assert_eq!(redact("échec avec 12345678901", "12345678901"), "échec avec <code>");
        assert_eq!(redact("échec", ""), "échec");
    }
}
