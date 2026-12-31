//! Cœur de la passerelle : un abonnement Matter par nœud (joker, comme HA),
//! carte des attributs, états publiés sur MQTT, mise en service, commandes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use matter_ble::advert::CommissionableAdvert;
use matter_ble::central::{BleCentral, CentralError};
use matter_codec::Tag;
use matter_commissioning::driver::{set_progress_hook, DriverError};
use matter_commissioning::{parse_manual_code, parse_qr, CommissioningError, SetupPayload};
use matter_controller::{
    AttributePath, AttributeReport, CommandPath, EventFilter, EventPath, EventReport, ImStatus,
    InvokeResult, MatterController, NetworkCredentials, NodeInfo, ReadPath, SubscriptionEvent,
    ThreadDataset, Value,
};
use serde::Serialize;
use serde_json::{json, Value as Json};
use tokio::task::AbortHandle;

use crate::autoallow::AutoAllow;
use crate::commands::{self, Action};
use crate::config::{Config, OtbrConfig};
use crate::labels::{self, Labels};
use crate::model::{self, AttrMap};
use crate::mqtt::Publisher;
use crate::nodecache::NodeCache;
use crate::otbr;
use crate::ping;
use crate::steps::{Diagnosis, StepId, Track};

/// Délai entre deux démarrages d'abonnement au lancement (étalement).
const STAGGER: Duration = Duration::from_secs(2);
const BACKOFF_MIN: Duration = Duration::from_secs(10);
const BACKOFF_MAX: Duration = Duration::from_secs(300);
const COMMISSION_TIMEOUT: Duration = Duration::from_secs(180);
/// Garde-fou d'une mise en service Bluetooth (recherche 60 s au plus, PASE, attestation, réseau
/// Thread, session CASE) ; un nœud qui aboutit après est rattrapé.
const BLE_COMMISSION_TIMEOUT: Duration = Duration::from_secs(300);
/// Nouvel essai après un échec de l'étape CASE : attente, puis nouvelle annonce Bluetooth de
/// l'appareil (il se remet en attente de mise en service une fois l'essai abandonné).
const CASE_RETRY_DELAY: Duration = Duration::from_secs(5);
const CASE_RETRY_SCAN: Duration = Duration::from_secs(60);
/// Attente de la réponse HTTP (daly-bms-server abandonne à 200 s). Au-delà, la mise en service
/// continue et son résultat est publié dans `gateway/stats` (`commissioning`).
const HTTP_WAIT: Duration = Duration::from_secs(190);
/// Rattrapage d'un nœud dont la mise en service aboutit après le délai.
const LATE_ADOPT_AFTER: Duration = Duration::from_secs(180);
const DATASET_TIMEOUT: Duration = Duration::from_secs(5);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
/// Appareil endormi : il ne relève ses messages qu'à son réveil (jusqu'à 17 s, deux échanges).
const SLEEPY_COMMAND_TIMEOUT: Duration = Duration::from_secs(40);
/// Relecture complète après des rapports perdus (appareil endormi : délai long).
const RESYNC_TIMEOUT: Duration = Duration::from_secs(60);
/// Écart minimal entre deux relectures complètes d'un même nœud.
const RESYNC_MIN_GAP: Duration = Duration::from_secs(300);
/// Pings simultanés au plus (page Réseau Matter).
const PINGS_MAX: usize = 4;
/// Après chaque abonnement établi (premier ou réabonnement), durée pendant laquelle les
/// événements reçus sont tenus pour rejoués : déjà en file à cet instant, ils datent d'avant
/// l'abonnement (appuis faits pendant que le Pi5 ne suivait pas l'appareil).
const PRIMING_GRACE: Duration = Duration::from_secs(3);

/// Délai avant une relecture complète, selon le temps écoulé depuis la précédente.
fn resync_delay(since_last: Option<Duration>) -> Duration {
    since_last.map_or(Duration::ZERO, |s| RESYNC_MIN_GAP.saturating_sub(s))
}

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

/// Code d'appairage normalisé (QR `MT:…` tel quel, code manuel sans espaces ni tirets) et son
/// contenu décodé.
fn parse_code(code: &str) -> Option<(String, SetupPayload)> {
    let code = code.trim();
    if code.starts_with("MT:") {
        parse_qr(code).ok().map(|p| (code.to_owned(), p))
    } else {
        let digits: String = code.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
        parse_manual_code(&digits).ok().map(|p| (digits, p))
    }
}

/// Cherche l'appareil du code parmi les annonces Bluetooth de mise en service (discriminateur
/// complet pour un QR, 4 bits de poids fort pour un code manuel).
async fn ble_find(payload: &SetupPayload, timeout: Duration) -> Result<CommissionableAdvert, CentralError> {
    let central = BleCentral::new().await?;
    let d = payload.discriminator;
    let dev = if d.is_short() {
        central.find_device(u16::from(d.short()), true, timeout).await?
    } else {
        central.find_device(d.as_u16(), false, timeout).await?
    };
    Ok(dev.advert)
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
    /// Relecture complète en cours (ou prévue) après une perte.
    pub resyncing: bool,
    /// Fin de la dernière relecture complète.
    pub last_resync: Option<Instant>,
    /// Plus grand numéro d'événement reçu (retenu d'un démarrage à l'autre, `nodes.json`).
    pub max_event_number: Option<u64>,
    /// Abonnement tout juste établi : jusqu'à cet instant, les événements reçus sont ceux que
    /// l'appareil gardait en mémoire, pas des appuis du moment.
    pub priming_until: Option<Instant>,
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
            last_resync: None,
            max_event_number: None,
            priming_until: None,
            last_events: BTreeMap::new(),
            dirty: true,
        }
    }
}

/// Filtre d'événements d'un abonnement : à partir du suivant du dernier numéro reçu.
fn event_filters(max_seen: Option<u64>) -> Vec<EventFilter> {
    max_seen.map(|m| vec![EventFilter::from_event_min(m.saturating_add(1))]).unwrap_or_default()
}

/// Événement rejoué, pas un appui du moment : reçu hors abonnement établi, ou dans la fenêtre
/// qui suit l'établissement (rapport initial, fait de ce que l'appareil gardait en mémoire).
fn replayed(link: Link, priming_until: Option<Instant>, now: Instant) -> bool {
    link != Link::Subscribed || priming_until.is_some_and(|t| now < t)
}

/// Résultat d'un essai de mise en service (délai dépassé, échec ou nœud mis en service).
type Attempt = Result<Result<NodeInfo, matter_controller::Error>, tokio::time::error::Elapsed>;

/// Échec de l'étape CASE, la dernière de la mise en service (réseau déjà remis à l'appareil).
fn is_case_failure(res: &Attempt) -> bool {
    matches!(
        res,
        Ok(Err(matter_controller::Error::Driver(DriverError::Commissioning(
            CommissioningError::CaseEstablishmentFailed
        ))))
    )
}

/// Types de l'appareil reçus (Descriptor) : son profil se calcule.
fn profile_ready(attrs: &AttrMap) -> bool {
    !model::device_types(attrs).is_empty()
}

/// Profil d'un nœud (types, fabricant et produit, endormi), retenu pour l'afficher tant que
/// l'appareil ne s'est pas réabonné.
fn node_profile(attrs: &AttrMap) -> Json {
    json!({
        "kinds": model::classify(attrs),
        "info": model::basic_info(attrs),
        "sleepy": model::is_sleepy(attrs),
    })
}

/// Erreur renvoyée à l'API HTTP (code HTTP choisi par `http.rs`).
#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Forbidden(String),
    NotFound,
    Busy,
    Conflict(String),
    Device(String),
    Timeout(String),
    Internal(String),
}

impl ApiError {
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::BadRequest(m)
            | Self::Forbidden(m)
            | Self::Conflict(m)
            | Self::Device(m)
            | Self::Timeout(m)
            | Self::Internal(m) => m.clone(),
            Self::NotFound => "nœud inconnu".to_owned(),
            Self::Busy => "une mise en service est déjà en cours".to_owned(),
        }
    }
}

pub struct Gateway {
    pub cfg: Config,
    pub controller: MatterController,
    pub publisher: Publisher,
    nodes: Mutex<BTreeMap<u64, NodeEntry>>,
    otbr: Mutex<BTreeMap<String, Json>>,
    labels: Mutex<Labels>,
    auto_allow: Mutex<AutoAllow>,
    /// Nœuds de `[control] allow` dont l'autorisation a été retirée depuis la page.
    withdrawn: Mutex<AutoAllow>,
    /// Dernier événement reçu et profil de chaque nœud, d'un démarrage à l'autre.
    memo: Mutex<NodeCache>,
    tasks: Mutex<HashMap<u64, AbortHandle>>,
    commissioning: Arc<tokio::sync::Mutex<()>>,
    /// Mise en service en cours ou dernière terminée (publiée dans `gateway/stats`).
    track: Arc<Mutex<Option<Track>>>,
    /// Pings simultanés au plus (`PINGS_MAX`).
    pings: tokio::sync::Semaphore,
    started_at: u64,
}

impl Gateway {
    #[must_use]
    pub fn new(
        cfg: Config,
        controller: MatterController,
        publisher: Publisher,
        labels: Labels,
        auto_allow: AutoAllow,
        withdrawn: AutoAllow,
        memo: NodeCache,
    ) -> Arc<Self> {
        Arc::new(Self {
            cfg,
            controller,
            publisher,
            nodes: Mutex::new(BTreeMap::new()),
            otbr: Mutex::new(BTreeMap::new()),
            labels: Mutex::new(labels),
            auto_allow: Mutex::new(auto_allow),
            withdrawn: Mutex::new(withdrawn),
            memo: Mutex::new(memo),
            tasks: Mutex::new(HashMap::new()),
            commissioning: Arc::new(tokio::sync::Mutex::new(())),
            track: Arc::new(Mutex::new(None)),
            pings: tokio::sync::Semaphore::new(PINGS_MAX),
            started_at: now_s(),
        })
    }

    /// Entrée d'un nœud, avec le dernier numéro d'événement retenu d'un démarrage à l'autre.
    fn new_entry(&self, info: &NodeInfo) -> NodeEntry {
        let mut e = NodeEntry::new(info);
        e.max_event_number = lock(&self.memo).event_max(info.node_id);
        e
    }

    /// Commandes autorisées pour ce nœud : `[control] enabled`, et nœud listé dans `allow` ou
    /// mis en service par le Pi5 ou autorisés depuis la page (`auto_allow.json`), sauf autorisation
    /// retirée depuis la page (`control_off.json`).
    fn control_allows(&self, node_id: u64) -> bool {
        self.cfg.control.enabled
            && !lock(&self.withdrawn).contains(node_id)
            && (self.cfg.control.allows(node_id) || lock(&self.auto_allow).contains(node_id))
    }

    /// Démarre un abonnement pour chaque nœud déjà mis en service.
    ///
    /// # Errors
    /// Contrôleur arrêté.
    pub async fn start_known_nodes(self: &Arc<Self>) -> anyhow::Result<usize> {
        let known = self.controller.nodes().await?;
        for (i, info) in known.iter().enumerate() {
            let entry = self.new_entry(info);
            lock(&self.nodes).insert(info.node_id, entry);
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
            // Événements à partir du suivant du dernier reçu (retenu d'un démarrage à l'autre) :
            // l'appareil ne renvoie pas ceux qu'il garde en mémoire.
            let filters = event_filters(lock(&self.nodes).get(&node_id).and_then(|e| e.max_event_number));
            match node.subscribe_filtered(&[ReadPath::all()], &[switch_events], &filters, 1, max).await {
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
                                        // « Établi » passe avant les rapports déjà en file
                                        // (matter-controller le sert en priorité) : les
                                        // événements qui suivent tout de suite datent d'avant
                                        // l'abonnement (mémoire de l'appareil, appuis faits
                                        // pendant une coupure). Leur numéro est retenu, mais ils
                                        // ne sont pas publiés comme appuis du moment.
                                        e.priming_until = Some(Instant::now() + PRIMING_GRACE);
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
                                    let n = u64::try_from(dropped).unwrap_or(u64::MAX);
                                    self.update(node_id, |e| e.lagged = e.lagged.saturating_add(n));
                                    if let Some(delay) = self.clone().spawn_resync(node_id) {
                                        tracing::warn!(
                                            node = node_id,
                                            dropped,
                                            dans_s = delay.as_secs(),
                                            "rapports perdus (retard) : relecture complète"
                                        );
                                    }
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

    /// Relit tous les attributs du nœud (une lecture ne passe pas par la file de l'abonnement,
    /// elle ne peut pas déborder). Une seule à la fois, et au plus une par `RESYNC_MIN_GAP` :
    /// sans limite, relecture complète et nouveau débordement peuvent s'enchaîner en boucle
    /// (observé : toutes les 6 s sur un appareil de 436 attributs, chaque fois une lecture
    /// complète par Thread). Renvoie le délai avant la relecture, `None` si elle est déjà prévue.
    fn spawn_resync(self: Arc<Self>, node_id: u64) -> Option<Duration> {
        let delay = {
            let mut nodes = lock(&self.nodes);
            let e = nodes.get_mut(&node_id)?;
            if e.resyncing {
                return None;
            }
            e.resyncing = true;
            resync_delay(e.last_resync.map(|t| t.elapsed()))
        };
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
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
                e.last_resync = Some(Instant::now());
            });
            if count > 0 {
                tracing::info!(node = node_id, attributs = count, "relecture complète faite");
            }
        });
        Some(delay)
    }

    async fn on_event(&self, node_id: u64, ev: EventReport) {
        let EventReport::Data(item) = ev else { return };
        if item.path.cluster != Some(model::CL_SWITCH) {
            return;
        }
        let Some(ep) = item.path.endpoint else { return };
        let name = item.path.event.map_or("unknown", model::switch_event_name);
        let (position, presses) = model::switch_event_fields(&item.value);
        let (payload, fresh) = {
            let mut nodes = lock(&self.nodes);
            let Some(e) = nodes.get_mut(&node_id) else { return };
            let fresh = e.max_event_number.is_none_or(|m| item.event_number > m);
            if fresh {
                e.max_event_number = Some(item.event_number);
            }
            // Événements que l'appareil gardait en mémoire, rejoués à l'abonnement : déjà vus
            // (numéro retenu d'un démarrage à l'autre), reçus avant « établi », ou juste après
            // (appuis faits pendant que le Pi5 ne suivait pas l'appareil). Ignorés.
            if !fresh || replayed(e.link, e.priming_until, Instant::now()) {
                (None, fresh)
            } else {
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
                (Some(j), fresh)
            }
        };
        if fresh {
            if let Err(err) = lock(&self.memo).set_event_max(node_id, item.event_number) {
                tracing::warn!(node = node_id, "numéro d'événement non retenu : {err:#}");
            }
        }
        let Some(mut payload) = payload else { return };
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
        // Types de l'appareil pas encore reçus depuis le démarrage : profil retenu.
        let profile = if profile_ready(&e.attrs) {
            node_profile(&e.attrs)
        } else {
            lock(&self.memo).profile(node_id).cloned().unwrap_or_else(|| node_profile(&e.attrs))
        };
        json!({
            "node_id": node_id,
            "label": self.label_for(node_id, e),
            "kind": profile["kinds"][0],
            "kinds": profile["kinds"],
            "vendor_id": e.vendor_id,
            "product_id": e.product_id,
            "info": profile["info"],
            "available": e.link == Link::Subscribed,
            "link": e.link,
            "sleepy": profile["sleepy"],
            "last_report": e.last_report,
            "max_interval_s": e.max_interval,
            "resubscriptions": e.resubscriptions,
            "lagged": e.lagged,
            "error": e.last_error,
            "values": model::derive_values(&e.attrs),
            "last_events": e.last_events,
            "thread": model::thread_info(&e.attrs),
            "control": self.control_allows(node_id),
            "actions": commands::supported(&e.attrs),
            "updated_at": now_s(),
        })
    }

    /// Publie l'état du nœud s'il a changé depuis la dernière publication.
    async fn flush(&self, node_id: u64) {
        let (state, profile) = {
            let mut nodes = lock(&self.nodes);
            match nodes.get_mut(&node_id) {
                Some(e) if e.dirty => {
                    e.dirty = false;
                    let e = &*e;
                    let profile = profile_ready(&e.attrs).then(|| node_profile(&e.attrs));
                    (Some(self.state_json(node_id, e)), profile)
                }
                _ => (None, None),
            }
        };
        if let Some(p) = profile {
            if let Err(err) = lock(&self.memo).set_profile(node_id, p) {
                tracing::warn!(node = node_id, "profil non retenu : {err:#}");
            }
        }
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
        let auto: Vec<u64> = lock(&self.auto_allow).ids().collect();
        let mut allow: BTreeSet<u64> = self.cfg.control.allow.iter().copied().collect();
        allow.extend(auto.iter().copied());
        for off in lock(&self.withdrawn).ids() {
            allow.remove(&off);
        }
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "started_at": self.started_at,
            "uptime_s": now_s().saturating_sub(self.started_at),
            "nodes": count,
            "available": available,
            "control_enabled": self.cfg.control.enabled,
            "control_allow": allow,
            "control_auto": auto,
            "fabric_label": self.cfg.controller.fabric_label,
            "otbr": self.cfg.otbr.len(),
            "ble": { "enabled": self.cfg.ble.enabled, "adapter": self.cfg.ble.adapter },
            "commissioning": lock(&self.track).as_ref().map(Track::json),
            "at": now_s(),
        })
    }

    /// Suit la bibliothèque pendant une mise en service : chaque étape franchie est publiée. À
    /// appeler une fois, au démarrage.
    pub fn watch_commissioning(self: &Arc<Self>) {
        let track = self.track.clone();
        let changed = Arc::new(tokio::sync::Notify::new());
        let tell = changed.clone();
        set_progress_hook(move |p| {
            if lock(&track).as_mut().is_some_and(|t| t.progress(p, now_s())) {
                tell.notify_one();
            }
        });
        let gw = self.clone();
        tokio::spawn(async move {
            loop {
                changed.notified().await;
                gw.publish_stats().await;
            }
        });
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

    /// Mise en service, une seule à la fois. Bluetooth puis Thread si l'appareil du code
    /// s'annonce en Bluetooth (neuf ou réinitialisé) ; sinon par le réseau IP (fenêtre ouverte
    /// par un autre administrateur, appareil Wi-Fi/Ethernet en mode appairage). Tourne dans sa
    /// propre tâche : une requête HTTP abandonnée ne l'interrompt pas, et l'avancement est publié
    /// dans `gateway/stats` (`commissioning`).
    ///
    /// # Errors
    /// Code invalide, mise en service déjà en cours, échec de l'appareil.
    pub async fn commission(self: &Arc<Self>, code: &str, label: Option<&str>) -> Result<Json, ApiError> {
        let label = match label.map(str::trim).filter(|l| !l.is_empty()) {
            Some(l) => Some(labels::clean(l).map_err(ApiError::BadRequest)?),
            None => None,
        };
        let raw = code.trim();
        if raw.is_empty() || raw.len() > 64 {
            return Err(ApiError::BadRequest("code d'appairage manquant ou trop long".into()));
        }
        let (code, payload) =
            parse_code(raw).ok_or_else(|| ApiError::BadRequest("code d'appairage invalide".into()))?;
        let guard = self.commissioning.clone().try_lock_owned().map_err(|_| ApiError::Busy)?;
        let gw = self.clone();
        let task = tokio::spawn(async move {
            let res = gw.run_commission(&code, &payload, label).await;
            gw.finish_commission(&res).await;
            drop(guard);
            res
        });
        match tokio::time::timeout(HTTP_WAIT, task).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(ApiError::Internal("mise en service interrompue".into())),
            Err(_) => Ok(json!({
                "ok": true,
                "pending": true,
                "message": "mise en service toujours en cours : le résultat s'affichera sur la page",
            })),
        }
    }

    async fn run_commission(
        self: &Arc<Self>,
        code: &str,
        payload: &SetupPayload,
        label: Option<String>,
    ) -> Result<Json, ApiError> {
        *lock(&self.track) = Some(Track::new(now_s()));
        let ble = self.cfg.ble.enabled && {
            tracing::info!("mise en service : recherche de l'appareil en Bluetooth");
            self.publish_stats().await;
            match ble_find(payload, Duration::from_secs(self.cfg.ble.scan_s)).await {
                Ok(adv) => {
                    tracing::info!(
                        fabricant = %format!("0x{:04X}", adv.vendor_id),
                        produit = %format!("0x{:04X}", adv.product_id),
                        "appareil trouvé en Bluetooth"
                    );
                    self.on_track(|t, _| t.found(adv.vendor_id, adv.product_id));
                    true
                }
                Err(CentralError::ScanTimeout) => {
                    tracing::info!("aucune annonce Bluetooth pour ce code : mise en service par IP");
                    false
                }
                Err(e) => {
                    tracing::warn!("Bluetooth indisponible ({e}) : mise en service par IP");
                    false
                }
            }
        };
        let auto = if ble { self.cfg.control.auto_allow_ble } else { self.cfg.control.auto_allow_ip };
        let (res, limit) = if ble {
            let mut res = self.ble_attempt(code, label.clone()).await?;
            if is_case_failure(&res) {
                // Réseau Thread remis à l'appareil, mais session CASE impossible (en général, son
                // adresse Thread pas trouvée dans les 60 s de matter-commissioning) : l'appareil
                // se remet en attente de mise en service, une relance peut réussir.
                tracing::warn!("étape CASE échouée : nouvel essai automatique");
                self.record_failure(&res, BLE_COMMISSION_TIMEOUT, code);
                let first = lock(&self.track).clone();
                self.on_track(Track::retry);
                self.publish_stats().await;
                tokio::time::sleep(CASE_RETRY_DELAY).await;
                match ble_find(payload, CASE_RETRY_SCAN).await {
                    Ok(_) => res = self.ble_attempt(code, label.clone()).await?,
                    Err(e) => {
                        tracing::warn!("pas de nouvel essai, plus d'annonce Bluetooth : {e}");
                        *lock(&self.track) = first;
                        self.on_track(|t, _| t.note("Pas de second essai : l'appareil ne s'annonce plus en Bluetooth."));
                    }
                }
            }
            (res, BLE_COMMISSION_TIMEOUT)
        } else {
            tracing::info!("mise en service : par le réseau IP");
            self.on_track(Track::by_ip);
            self.publish_stats().await;
            let fut = self.controller.commission(code, label.clone());
            (tokio::time::timeout(COMMISSION_TIMEOUT, fut).await, COMMISSION_TIMEOUT)
        };
        self.record_failure(&res, limit, code);
        let info = match res {
            Err(_) => {
                self.clone().adopt_later(auto);
                return Err(ApiError::Timeout(format!(
                    "mise en service non terminée en {} s",
                    limit.as_secs()
                )));
            }
            Ok(Err(matter_controller::Error::SetupCode(_))) => {
                return Err(ApiError::BadRequest("code d'appairage invalide".into()))
            }
            Ok(Err(e)) => {
                let err = redact(&format!("{e:#}"), code);
                let how = if ble { "Bluetooth" } else { "par IP" };
                return Err(ApiError::Device(format!("échec de la mise en service {how} : {err}")));
            }
            Ok(Ok(info)) => info,
        };
        self.adopt(&info, auto, label.as_deref()).await;
        Ok(json!({
            "ok": true,
            "node_id": info.node_id,
            "vendor_id": info.vendor_id,
            "product_id": info.product_id,
            "method": if ble { "ble" } else { "ip" },
            "control": self.control_allows(info.node_id),
        }))
    }

    /// Nœud tout juste mis en service : libellé de notre fabric sur l'appareil, nom, commandes
    /// autorisées d'office (`auto`), abonnement.
    async fn adopt(self: &Arc<Self>, info: &NodeInfo, auto: bool, label: Option<&str>) {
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
        if let Some(l) = label {
            if let Err(e) = lock(&self.labels).set(node_id, Some(l.to_owned())) {
                tracing::warn!(node = node_id, "nom non enregistré : {e:#}");
            }
        }
        if auto {
            match lock(&self.auto_allow).set(node_id, true) {
                Ok(()) => tracing::info!(node = node_id, "commandes autorisées d'office (mis en service par le Pi5)"),
                Err(e) => tracing::warn!(node = node_id, "autorisation d'office non enregistrée : {e:#}"),
            }
        }
        let entry = self.new_entry(info);
        lock(&self.nodes).insert(node_id, entry);
        self.spawn_worker(node_id, Duration::ZERO);
    }

    /// Après un dépassement de délai, la bibliothèque peut encore aboutir : rattrape plus tard
    /// tout nœud connu du contrôleur mais pas de la passerelle.
    fn adopt_later(self: Arc<Self>, auto: bool) {
        tokio::spawn(async move {
            tokio::time::sleep(LATE_ADOPT_AFTER).await;
            let Ok(known) = self.controller.nodes().await else { return };
            for info in known {
                let already = lock(&self.nodes).contains_key(&info.node_id);
                if !already {
                    tracing::warn!(node = info.node_id, "nœud mis en service après le délai : rattrapé");
                    self.adopt(&info, auto, None).await;
                }
            }
        });
    }

    /// Un essai de mise en service Bluetooth puis Thread, jeu de données lu sur un OTBR.
    async fn ble_attempt(&self, code: &str, label: Option<String>) -> Result<Attempt, ApiError> {
        tracing::info!("mise en service : lecture du jeu de données Thread sur un OTBR");
        self.on_track(|t, now| t.begin(StepId::Dataset, now));
        self.publish_stats().await;
        let dataset = self.thread_dataset().await.inspect_err(|e| {
            self.on_track(|t, now| t.fail(&t.no_dataset(), &e.message(), now));
        })?;
        tracing::info!("mise en service : Bluetooth puis Thread (1 à 2 min)");
        self.on_track(|t, now| t.begin(StepId::Link, now));
        self.publish_stats().await;
        let fut = self.controller.commission_ble(code, NetworkCredentials::Thread(dataset), label);
        Ok(tokio::time::timeout(BLE_COMMISSION_TIMEOUT, fut).await)
    }

    /// Jeu de données Thread actif, lu sur un OTBR (ceux en ligne d'abord) et gardé en mémoire.
    /// S'il existe déjà des appareils Thread, il doit être celui de leur réseau (même Extended
    /// PAN ID, comparé sans jamais être journalisé).
    async fn thread_dataset(&self) -> Result<ThreadDataset, ApiError> {
        let ids: Vec<u64> = lock(&self.nodes)
            .values()
            .filter_map(|e| model::thread_ext_pan_id(&e.attrs))
            .collect();
        let mut order: Vec<&OtbrConfig> = self.cfg.otbr.iter().collect();
        {
            let seen = lock(&self.otbr);
            order.sort_by_key(|o| seen.get(&o.name).and_then(|j| j["online"].as_bool()) != Some(true));
        }
        let mut last = "aucun OTBR configuré".to_owned();
        for o in order {
            let res = otbr::fetch_active_dataset(&o.host, o.port, DATASET_TIMEOUT)
                .await
                .and_then(|b| {
                    let summary = otbr::dataset_summary(&b)?;
                    let ds = ThreadDataset::new(b).map_err(|e| anyhow::anyhow!("jeu de données : {e}"))?;
                    Ok((summary, ds))
                });
            match res {
                Ok((summary, ds)) => {
                    let xp = u64::from_be_bytes(ds.ext_pan_id());
                    let same = ids.iter().filter(|&&i| i == xp).count();
                    if !ids.is_empty() && same == 0 {
                        tracing::warn!(otbr = %o.name, "jeu de données d'un autre réseau Thread que celui des appareils : ignoré");
                        last = format!("{} : réseau Thread différent de celui des appareils", o.name);
                        continue;
                    }
                    tracing::info!(
                        otbr = %o.name,
                        reseau = %summary.network_name,
                        canal = summary.channel,
                        appareils_du_meme_reseau = same,
                        appareils_thread = ids.len(),
                        "jeu de données Thread lu (gardé en mémoire)"
                    );
                    self.on_track(|t, _| t.detail(StepId::Dataset, &format!("lus sur {}", o.name)));
                    return Ok(ds);
                }
                Err(e) => {
                    tracing::warn!(otbr = %o.name, "jeu de données Thread illisible : {e:#}");
                    last = format!("{} : {e:#}", o.name);
                }
            }
        }
        Err(ApiError::Device(format!("jeu de données Thread introuvable ({last})")))
    }

    /// Modifie le suivi de la mise en service en cours.
    fn on_track(&self, f: impl FnOnce(&mut Track, u64)) {
        if let Some(t) = lock(&self.track).as_mut() {
            f(t, now_s());
        }
    }

    /// Note où un essai s'est arrêté et quoi faire (rien si l'essai a réussi).
    fn record_failure(&self, res: &Attempt, limit: Duration, code: &str) {
        self.on_track(|t, now| {
            let (d, technical) = match res {
                Ok(Ok(_)) => return,
                Ok(Err(e)) => (t.diagnose(e), redact(&format!("{e:#}"), code)),
                Err(_) => (t.timed_out(limit.as_secs()), "délai dépassé".to_owned()),
            };
            tracing::warn!("mise en service arrêtée à « {} » : {}", d.step.label(), d.detail);
            t.fail(&d, &technical, now);
        });
    }

    async fn finish_commission(&self, res: &Result<Json, ApiError>) {
        match res {
            Ok(v) => self.on_track(|t, now| t.succeed(v, now)),
            Err(e) => {
                tracing::warn!("mise en service échouée : {}", e.message());
                self.on_track(|t, now| {
                    if t.is_running() {
                        let d = Diagnosis { step: t.current(), detail: e.message(), advice: Vec::new() };
                        t.fail(&d, &e.message(), now);
                    }
                });
            }
        }
        self.publish_stats().await;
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
        if !self.control_allows(node_id) {
            return Err(ApiError::Forbidden(
                "commandes non autorisées pour cet appareil (page Matter : « Autoriser les commandes »)".into(),
            ));
        }
        let (planned, limit) = {
            let nodes = lock(&self.nodes);
            let e = nodes.get(&node_id).ok_or(ApiError::NotFound)?;
            let limit = if model::is_sleepy(&e.attrs) { SLEEPY_COMMAND_TIMEOUT } else { COMMAND_TIMEOUT };
            (commands::plan(action, &e.attrs).map_err(ApiError::BadRequest)?, limit)
        };
        tracing::info!(node = node_id, ?action, "commande");
        let node = self.controller.node(node_id);
        match tokio::time::timeout(limit, node.invoke(planned.path, planned.fields)).await {
            Err(_) => Err(ApiError::Timeout(format!("pas de réponse de l'appareil en {} s", limit.as_secs()))),
            Ok(Err(e)) => Err(ApiError::Device(e.to_string())),
            Ok(Ok(InvokeResult::Status(ImStatus::Failure(c)))) => {
                Err(ApiError::Device(format!("refus de l'appareil (statut 0x{c:02X})")))
            }
            Ok(Ok(_)) => Ok(json!({ "ok": true })),
        }
    }

    /// Autorise ou retire les commandes d'un appareil, sans redémarrage : effet immédiat, gardé
    /// d'un démarrage à l'autre.
    ///
    /// # Errors
    /// Commandes désactivées, nœud inconnu, fichier non écrit.
    pub async fn set_control(&self, node_id: u64, allowed: bool) -> Result<Json, ApiError> {
        if !self.cfg.control.enabled {
            return Err(ApiError::Forbidden("commandes désactivées ([control] enabled = false)".into()));
        }
        if !lock(&self.nodes).contains_key(&node_id) {
            return Err(ApiError::NotFound);
        }
        let listed = self.cfg.control.allows(node_id);
        let internal = |e: anyhow::Error| ApiError::Internal(format!("{e:#}"));
        lock(&self.withdrawn).set(node_id, listed && !allowed).map_err(internal)?;
        lock(&self.auto_allow).set(node_id, allowed && !listed).map_err(internal)?;
        tracing::info!(node = node_id, allowed, "autorisation des commandes");
        self.update(node_id, |_| {});
        self.publish_stats().await;
        Ok(json!({ "ok": true, "control": self.control_allows(node_id) }))
    }

    /// Commandes que l'appareil déclare accepter (`AcceptedCommandList`), par endpoint et cluster,
    /// et actions proposées par la page.
    ///
    /// # Errors
    /// Nœud inconnu.
    pub fn accepted_commands(&self, node_id: u64) -> Result<Json, ApiError> {
        let nodes = lock(&self.nodes);
        let e = nodes.get(&node_id).ok_or(ApiError::NotFound)?;
        Ok(json!({ "actions": commands::supported(&e.attrs), "accepted": commands::accepted(&e.attrs) }))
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

    /// Ping IPv6 du nœud depuis le Pi5, vers l'adresse que l'appareil annonce (diagnostics
    /// généraux) et que le Pi5 route : préfixe Thread des OTBR, ou réseau local en Wi-Fi.
    ///
    /// # Errors
    /// Nœud inconnu, adresse pas encore annoncée, trop de pings en cours, `ping` impossible.
    pub async fn ping(&self, node_id: u64) -> Result<Json, ApiError> {
        let (addrs, sleepy) = {
            let nodes = lock(&self.nodes);
            let e = nodes.get(&node_id).ok_or(ApiError::NotFound)?;
            (model::ipv6_addresses(&e.attrs), model::is_sleepy(&e.attrs))
        };
        let table = std::fs::read_to_string("/proc/net/ipv6_route").unwrap_or_default();
        let Some((addr, routed)) = ping::pick(&addrs, &ping::routed_prefixes(&table)) else {
            return Err(ApiError::Device(
                "adresse IPv6 inconnue : l'appareil ne l'a pas encore annoncée (diagnostics non reçus)".into(),
            ));
        };
        let _permit = self
            .pings
            .try_acquire()
            .map_err(|_| ApiError::Conflict("trop de pings en cours, réessayer dans quelques secondes".into()))?;
        let s = ping::run(addr).await.map_err(|e| ApiError::Device(format!("{e:#}")))?;
        Ok(json!({
            "ok": true,
            "address": addr.to_string(),
            "routed": routed,
            "sleepy": sleepy,
            "sent": s.sent,
            "received": s.received,
            "rtt_ms": s.rtt_ms.map(|(min, avg, max)| json!({ "min": min, "avg": avg, "max": max })),
            "addresses": addrs.iter().map(ToString::to_string).collect::<Vec<_>>(),
        }))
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
        if let Err(e) = lock(&self.auto_allow).set(node_id, false) {
            tracing::warn!(node = node_id, "autorisation d'office non retirée : {e:#}");
        }
        if let Err(e) = lock(&self.withdrawn).set(node_id, false) {
            tracing::warn!(node = node_id, "retrait d'autorisation non effacé : {e:#}");
        }
        if let Err(e) = lock(&self.memo).remove(node_id) {
            tracing::warn!(node = node_id, "mémoire du nœud non retirée : {e:#}");
        }
        self.publisher.clear(&format!("node/{node_id}/state")).await;
        tracing::info!(node = node_id, on_device = attempt.is_ok(), "nœud retiré");
        Ok(json!({ "ok": true, "removed_on_device": attempt.is_ok() }))
    }
}


/// Listes globales (attributs, événements, commandes émises) et révision : inutiles ici. La liste
/// des commandes acceptées (0xFFF9) est gardée : elle dit ce que l'appareil sait faire.
fn skipped(p: &AttributePath) -> bool {
    matches!(p.attribute, 0xFFF8 | 0xFFFA | 0xFFFB | 0xFFFD)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        event_filters, is_case_failure, parse_code, redact, replayed, resync_delay, CommissioningError,
        DriverError, Link, PRIMING_GRACE, RESYNC_MIN_GAP,
    };

    #[test]
    fn subscriptions_start_after_the_last_event() {
        assert!(event_filters(None).is_empty());
        let f = event_filters(Some(196_757));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].event_min, 196_758);
    }

    #[test]
    fn events_of_the_initial_report_are_replays() {
        let now = Instant::now();
        let window = Some(now + PRIMING_GRACE);
        assert!(replayed(Link::Connecting, None, now), "avant « établi »");
        assert!(replayed(Link::Resubscribing, None, now), "pendant un réabonnement");
        assert!(replayed(Link::Subscribed, window, now), "rapport initial");
        assert!(!replayed(Link::Subscribed, window, now + PRIMING_GRACE), "fenêtre close");
        assert!(!replayed(Link::Subscribed, None, now), "appui du moment");
    }

    #[test]
    fn only_case_failures_are_retried() {
        let case = matter_controller::Error::Driver(DriverError::Commissioning(
            CommissioningError::CaseEstablishmentFailed,
        ));
        assert!(is_case_failure(&Ok(Err(case))));
        assert!(!is_case_failure(&Ok(Err(matter_controller::Error::ControllerStopped))));
    }

    #[test]
    fn full_resyncs_are_spaced() {
        assert_eq!(resync_delay(None), Duration::ZERO);
        assert_eq!(resync_delay(Some(Duration::from_secs(6))), RESYNC_MIN_GAP - Duration::from_secs(6));
        assert_eq!(resync_delay(Some(RESYNC_MIN_GAP * 2)), Duration::ZERO);
    }

    #[test]
    fn pairing_code_never_appears_in_errors() {
        assert_eq!(redact("échec avec 12345678901", "12345678901"), "échec avec <code>");
        assert_eq!(redact("échec", ""), "échec");
    }

    #[test]
    fn manual_codes_are_normalised() {
        // Code de test public de la spécification (passcode 20202021, discriminateur 3840).
        let (code, p) = parse_code(" 3497-011-2332 ").expect("code manuel");
        assert_eq!(code, "34970112332");
        assert!(p.discriminator.is_short());
        assert_eq!(p.discriminator.short(), 15);
        assert!(parse_code("3497 011 2333").is_none(), "chiffre de contrôle faux");
        assert!(parse_code("MT:pas-un-qr").is_none());
        assert!(parse_code("abc").is_none());
    }
}
