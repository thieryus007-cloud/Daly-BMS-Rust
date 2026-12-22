//! Programmes Logic-Mesh : un automatisme dont le contenu est un programme Logic-Mesh (clé
//! `programme` : blocs et liens) au lieu d'un graphe JDM. Phase 1 du plan
//! `docs/PLAN-decision-et-regulation.md`.
//!
//! Le moteur de Logic-Mesh n'est pas `Send` : tous les programmes tournent sur un thread dédié
//! (`moteur-lm`), un moteur par programme, sur le même `LocalSet`.
//!
//! Blocs de la bibliothèque `santuario` :
//! - `Entree` : une valeur du catalogue (objet + clé) et son âge ;
//! - `Action` : sur un front de son entrée `declencher`, une action remise au service, qui
//!   applique les garde-fous et l'état de l'automatisme (en observation, rien n'est envoyé) ;
//! - `OnDelayP`, `OffDelayP`, `OneShotP` : délais dont l'état (échéances UTC) est gardé hors
//!   du bloc et repris à son premier passage. Logique reprise des blocs d'origine `OnDelay`,
//!   `OffDelay` et `OneShot` de Logic-Mesh (Copyright (c) 2022-2026, Radu Racariu, licence
//!   BSD-3-Clause).
//!
//! Règle des blocs à mémoire : une entrée inconnue (juste après le chargement) ne remet pas
//! l'état à zéro ; seule une valeur explicite le fait. Règle de `Action` : un passage
//! d'« inconnu » à « vrai » n'est pas un front (rien n'est rejoué au chargement).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use logic_mesh::base::engine::EngineClient;
use logic_mesh::base::program::Program;
use logic_mesh::blocks::registry;
use logic_mesh::prelude::*;
use logic_mesh::single_threaded::SingleThreadedEngine;
use logic_mesh::{Uuid, Value};
use serde_json::{json, Value as Json};
use tokio::sync::{mpsc, oneshot};

use crate::automatisme::Meta;
use crate::objets::Objet;
use crate::runtime::Message;

/// Blocs d'origine admis : sans mémoire (liste F7 de la phase 0).
pub const BLOCS_CORE: &[&str] = &[
    "GreaterThan", "GreaterThanEq", "LessThan", "LessThanEq", "Equal", "NotEqual", "And", "Or", "Not", "Add", "Sub",
    "Mul", "Min", "Max", "Clamp", "Abs", "Latch",
];
/// Blocs du service.
pub const BLOCS_SANTUARIO: &[&str] = &["Entree", "Action", "OnDelayP", "OffDelayP", "OneShotP"];

/// Période de démarrage d'un bloc `Action` : les fronts y sont ignorés (valeurs enregistrées
/// dans le fichier, premières valeurs du catalogue).
static DEMARRAGE_MS: AtomicU64 = AtomicU64::new(10_000);
/// Scrutation des délais (ms) : résolution des échéances.
const SCRUTATION: Duration = Duration::from_millis(500);
/// Scrutation du catalogue par les blocs `Entree`.
const SCRUTATION_ENTREE: Duration = Duration::from_secs(1);

// ── État partagé avec le service ───────────────────────────────────────────────────────

struct Releve {
    /// Valeurs de l'objet, `disponible` compris.
    valeurs: Json,
    maj_s: i64,
}

static CATALOGUE: OnceLock<RwLock<HashMap<String, Releve>>> = OnceLock::new();
static PROPRIETAIRES: OnceLock<Mutex<HashMap<Uuid, String>>> = OnceLock::new();
static ETATS: OnceLock<Mutex<HashMap<Uuid, EtatBloc>>> = OnceLock::new();
static SORTIE: Mutex<Option<mpsc::Sender<Message>>> = Mutex::new(None);

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn catalogue() -> &'static RwLock<HashMap<String, Releve>> {
    CATALOGUE.get_or_init(Default::default)
}

fn proprietaires() -> &'static Mutex<HashMap<Uuid, String>> {
    PROPRIETAIRES.get_or_init(Default::default)
}

fn etats() -> &'static Mutex<HashMap<Uuid, EtatBloc>> {
    ETATS.get_or_init(Default::default)
}

/// Le service reçoit ici les actions des blocs `Action`.
pub fn brancher(tx: mpsc::Sender<Message>) {
    *verrou(&SORTIE) = Some(tx);
}

/// Copie d'un objet du catalogue du service, lue par les blocs `Entree`.
pub fn noter(o: &Objet) {
    let mut v = o.valeurs.clone();
    v.insert("disponible".into(), json!(o.disponible));
    let r = Releve { valeurs: Json::Object(v), maj_s: o.maj_s };
    catalogue().write().unwrap_or_else(|e| e.into_inner()).insert(o.id.clone(), r);
}

pub fn oublier(id: &str) {
    catalogue().write().unwrap_or_else(|e| e.into_inner()).remove(id);
}

#[cfg(test)]
fn fixer_demarrage_ms(ms: u64) {
    DEMARRAGE_MS.store(ms, Ordering::Relaxed);
}

/// État d'un bloc à mémoire. Horodatages : ms Unix UTC (enregistrables tels quels).
#[derive(Clone, Debug, PartialEq)]
enum EtatBloc {
    /// `OnDelayP` : instant où l'entrée est passée à vrai ; 0 = entrée fausse.
    Enclenchement { depuis_ms: u64 },
    /// `OffDelayP` : sortie et instant où l'entrée est passée à faux (0 = pas de retard en cours).
    Declenchement { sortie: bool, depuis_ms: u64 },
    /// `OneShotP` : début de l'impulsion (0 = aucune) et dernier état connu de l'entrée.
    Impulsion { debut_ms: u64, prev: Option<bool> },
}

fn lire_etat(id: &Uuid) -> Option<EtatBloc> {
    verrou(etats()).get(id).cloned()
}

fn ecrire_etat(id: &Uuid, e: EtatBloc) {
    verrou(etats()).insert(*id, e);
}

// ── Valeurs ────────────────────────────────────────────────────────────────────────────

fn maintenant_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn nombre(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => Some(n.value),
        Some(Value::Bool(b)) => Some(if b.value { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn booleen(v: Option<&Value>) -> Option<bool> {
    match v {
        Some(Value::Bool(b)) => Some(b.value),
        Some(Value::Number(n)) => Some(n.value != 0.0),
        _ => None,
    }
}

fn chaine(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::Str(s)) => Some(s.as_str().to_string()),
        _ => None,
    }
}

/// Valeur Logic-Mesh → JSON (nombres entiers sans décimale).
pub fn vers_json(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b.value),
        Value::Number(n) if n.value.fract() == 0.0 && n.value.abs() < 9.0e15 => json!(n.value as i64),
        Value::Number(n) => json!(n.value),
        Value::Str(s) => json!(s.as_str()),
        autre => serde_json::to_value(autre).unwrap_or(Json::Null),
    }
}

// ── Blocs ──────────────────────────────────────────────────────────────────────────────

/// Une valeur du catalogue : `objet` (identifiant, le rôle est résolu au chargement), `cle`
/// (chemin pointé), `age_max_s` (0 : sans limite). `valeur` : nombre (booléen en 0/1) ;
/// `texte` : la valeur en texte ; `valide` : valeur présente, objet disponible, âge admis.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Entree {
    #[input(kind = "Str")]
    pub objet: InputImpl,
    #[input(kind = "Str")]
    pub cle: InputImpl,
    #[input(kind = "Number")]
    pub age_max_s: InputImpl,
    #[output(kind = "Number")]
    pub valeur: OutputImpl,
    #[output(kind = "Str")]
    pub texte: OutputImpl,
    #[output(kind = "Number")]
    pub age_s: OutputImpl,
    #[output(kind = "Bool")]
    pub valide: OutputImpl,
}

impl Block for Entree {
    async fn execute(&mut self) {
        self.wait_on_inputs(SCRUTATION_ENTREE).await;
        let (Some(objet), Some(cle)) = (chaine(self.objet.value()), chaine(self.cle.value())) else { return };
        let age_max = nombre(self.age_max_s.value()).unwrap_or(0.0);
        let maintenant_s = (maintenant_ms() / 1000) as i64;
        let lu = {
            let c = catalogue().read().unwrap_or_else(|e| e.into_inner());
            c.get(&objet).map(|r| {
                let v = crate::objets::valeur(&r.valeurs, &cle).cloned().unwrap_or(Json::Null);
                let dispo = r.valeurs.get("disponible").and_then(Json::as_bool).unwrap_or(true);
                (v, dispo, (maintenant_s - r.maj_s).max(0))
            })
        };
        let Some((v, dispo, age)) = lu else {
            self.valide.set(false.into());
            return;
        };
        let n = match &v {
            Json::Number(x) => x.as_f64(),
            Json::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Json::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        };
        self.valeur.set(n.map_or(Value::Null, Value::from));
        self.texte.set(match &v {
            Json::Null => Value::Null,
            Json::String(s) => Value::from(s.as_str()),
            autre => Value::from(autre.to_string()),
        });
        self.age_s.set((age as f64).into());
        self.valide.set((!v.is_null() && dispo && (age_max <= 0.0 || age as f64 <= age_max)).into());
    }
}

/// Une action remise au service sur un front de `declencher` (`front` : `montant`, par
/// défaut, ou `descendant`). `objet` : rôle de l'automatisme ou identifiant ; `action` et
/// `valeur` comme dans les graphes ; `forcer` : envoyer même si l'objet est déjà dans l'état
/// demandé. `envois` : nombre d'actions remises depuis le chargement.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Action {
    #[input(kind = "Bool")]
    pub declencher: InputImpl,
    #[input(kind = "Str")]
    pub objet: InputImpl,
    #[input(kind = "Str")]
    pub action: InputImpl,
    #[input(kind = "Null")]
    pub valeur: InputImpl,
    #[input(kind = "Bool")]
    pub forcer: InputImpl,
    #[input(kind = "Str")]
    pub front: InputImpl,
    #[output(kind = "Number")]
    pub envois: OutputImpl,
    prev: Option<bool>,
    debut_ms: u64,
    n: u64,
}

impl Block for Action {
    async fn execute(&mut self) {
        if self.debut_ms == 0 {
            self.debut_ms = maintenant_ms();
            self.envois.set(0.0.into());
        }
        self.wait_on_inputs(Duration::from_secs(5)).await;
        let courant = booleen(self.declencher.value());
        let descendant = chaine(self.front.value()).as_deref() == Some("descendant");
        let front = match (self.prev, courant) {
            (Some(false), Some(true)) => !descendant,
            (Some(true), Some(false)) => descendant,
            _ => false,
        };
        if courant.is_some() {
            self.prev = courant;
        }
        if !front || maintenant_ms().saturating_sub(self.debut_ms) < DEMARRAGE_MS.load(Ordering::Relaxed) {
            return;
        }
        let Some(programme) = verrou(proprietaires()).get(self.id()).cloned() else { return };
        let action = json!({
            "objet": chaine(self.objet.value()),
            "action": chaine(self.action.value()),
            "valeur": self.valeur.value().map_or(Json::Null, vers_json),
            "forcer": booleen(self.forcer.value()).unwrap_or(false),
        });
        let declencheur = json!({
            "type": "programme", "bloc": self.id().to_string(),
            "front": if descendant { "descendant" } else { "montant" },
        });
        let m = Message::Programme { id: programme.clone(), actions: vec![action], declencheur };
        match verrou(&SORTIE).as_ref().map(|tx| tx.try_send(m)) {
            Some(Ok(())) => {
                self.n += 1;
                self.envois.set((self.n as f64).into());
            }
            Some(Err(e)) => tracing::warn!("programme {programme} : action non remise au service ({e})"),
            None => tracing::warn!("programme {programme} : service non branché, action perdue"),
        }
    }
}

/// Délai à l'enclenchement (`delay` en ms) : `out` passe à vrai quand `in` est vrai depuis
/// `delay`.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "timers"]
pub struct OnDelayP {
    #[input(name = "in", kind = "Bool")]
    pub input: InputImpl,
    #[input(kind = "Number")]
    pub delay: InputImpl,
    #[output(kind = "Bool")]
    pub out: OutputImpl,
    depuis_ms: u64,
    restaure: bool,
}

impl Block for OnDelayP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(EtatBloc::Enclenchement { depuis_ms }) = lire_etat(self.id()) {
                self.depuis_ms = depuis_ms;
            }
        }
        self.wait_on_inputs(SCRUTATION).await;
        let delai_ms = nombre(self.delay.value()).unwrap_or(0.0).max(0.0) as u64;
        let avant = self.depuis_ms;
        let maintenant = maintenant_ms();
        match booleen(self.input.value()) {
            Some(false) => {
                self.depuis_ms = 0;
                self.out.set(false.into());
            }
            Some(true) => {
                if self.depuis_ms == 0 {
                    self.depuis_ms = maintenant;
                }
                self.out.set((maintenant.saturating_sub(self.depuis_ms) >= delai_ms).into());
            }
            None => {}
        }
        if self.depuis_ms != avant {
            ecrire_etat(self.id(), EtatBloc::Enclenchement { depuis_ms: self.depuis_ms });
        }
    }
}

/// Délai au déclenchement (`delay` en ms) : `out` suit `in` à vrai et reste vrai `delay`
/// après le retour de `in` à faux.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "timers"]
pub struct OffDelayP {
    #[input(name = "in", kind = "Bool")]
    pub input: InputImpl,
    #[input(kind = "Number")]
    pub delay: InputImpl,
    #[output(kind = "Bool")]
    pub out: OutputImpl,
    sortie: bool,
    depuis_ms: u64,
    restaure: bool,
}

impl Block for OffDelayP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(EtatBloc::Declenchement { sortie, depuis_ms }) = lire_etat(self.id()) {
                self.sortie = sortie;
                self.depuis_ms = depuis_ms;
            }
        }
        self.wait_on_inputs(SCRUTATION).await;
        let delai_ms = nombre(self.delay.value()).unwrap_or(0.0).max(0.0) as u64;
        let avant = (self.sortie, self.depuis_ms);
        let maintenant = maintenant_ms();
        match booleen(self.input.value()) {
            Some(true) => {
                self.sortie = true;
                self.depuis_ms = 0;
            }
            Some(false) if self.sortie => {
                if self.depuis_ms == 0 {
                    self.depuis_ms = maintenant;
                }
                if maintenant.saturating_sub(self.depuis_ms) >= delai_ms {
                    self.sortie = false;
                    self.depuis_ms = 0;
                }
            }
            Some(false) => {}
            None => return,
        }
        self.out.set(self.sortie.into());
        if (self.sortie, self.depuis_ms) != avant {
            ecrire_etat(self.id(), EtatBloc::Declenchement { sortie: self.sortie, depuis_ms: self.depuis_ms });
        }
    }
}

/// Impulsion (`width` en ms) sur un front montant de `in` ; un front pendant l'impulsion est
/// ignoré. L'impulsion en cours continue après un redémarrage.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "timers"]
pub struct OneShotP {
    #[input(name = "in", kind = "Bool")]
    pub input: InputImpl,
    #[input(kind = "Number")]
    pub width: InputImpl,
    #[output(kind = "Bool")]
    pub out: OutputImpl,
    debut_ms: u64,
    prev: Option<bool>,
    restaure: bool,
}

impl Block for OneShotP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(EtatBloc::Impulsion { debut_ms, prev }) = lire_etat(self.id()) {
                self.debut_ms = debut_ms;
                self.prev = prev;
            }
        }
        self.wait_on_inputs(SCRUTATION).await;
        let largeur_ms = nombre(self.width.value()).unwrap_or(0.0).max(0.0) as u64;
        let avant = (self.debut_ms, self.prev);
        let maintenant = maintenant_ms();
        let courant = booleen(self.input.value());
        if self.prev == Some(false) && courant == Some(true) && self.debut_ms == 0 {
            self.debut_ms = maintenant;
        }
        if courant.is_some() {
            self.prev = courant;
        }
        if self.debut_ms > 0 && maintenant.saturating_sub(self.debut_ms) >= largeur_ms {
            self.debut_ms = 0;
        }
        self.out.set((self.debut_ms > 0).into());
        if (self.debut_ms, self.prev) != avant {
            ecrire_etat(self.id(), EtatBloc::Impulsion { debut_ms: self.debut_ms, prev: self.prev });
        }
    }
}

fn enregistrer_blocs() -> Result<(), String> {
    static FAIT: OnceLock<Result<(), String>> = OnceLock::new();
    FAIT.get_or_init(|| {
        let e = |n: &str, r: Result<(), _>| r.map_err(|x| format!("bloc {n} : {x:?}"));
        e("Entree", registry::register::<Entree>())?;
        e("Action", registry::register::<Action>())?;
        e("OnDelayP", registry::register::<OnDelayP>())?;
        e("OffDelayP", registry::register::<OffDelayP>())?;
        e("OneShotP", registry::register::<OneShotP>())?;
        Ok(())
    })
    .clone()
}

// ── Analyse et préparation ─────────────────────────────────────────────────────────────

fn nom_bloc(b: &Json, uuid: &str) -> String {
    let nom = b.get("name").and_then(Json::as_str).unwrap_or("?");
    match b.get("label").and_then(Json::as_str) {
        Some(l) => format!("{l} ({nom})"),
        None => format!("{nom} {uuid}"),
    }
}

fn entree_fixe<'a>(b: &'a Json, broche: &str) -> Option<&'a Json> {
    b.pointer(&format!("/inputs/{broche}/value")).filter(|v| !v.is_null())
}

/// Vérifie un programme : format Logic-Mesh, blocs admis, liens entre blocs du programme,
/// objets des blocs `Entree` et `Action` résolus par les rôles. Renvoie les blocs.
pub fn analyser(p: &Json, meta: &Meta) -> Result<Vec<Uuid>, String> {
    let prog: Program = serde_json::from_value(p.clone()).map_err(|e| format!("programme : {e}"))?;
    let blocs = p.get("blocks").and_then(Json::as_object).ok_or("programme sans « blocks »")?;
    let mut uuids = Vec::with_capacity(blocs.len());
    let cibles: Vec<(String, String)> =
        prog.links.values().map(|l| (l.target_block_uuid.clone(), l.target_block_pin_name.clone())).collect();
    for (k, b) in blocs {
        let u = Uuid::parse_str(k).map_err(|_| format!("bloc « {k} » : identifiant UUID invalide"))?;
        uuids.push(u);
        let nom = b.get("name").and_then(Json::as_str).unwrap_or("");
        let lib = b.get("lib").and_then(Json::as_str).unwrap_or("");
        let admis = match lib {
            "core" => BLOCS_CORE.contains(&nom),
            "santuario" => BLOCS_SANTUARIO.contains(&nom),
            _ => false,
        };
        if !admis {
            return Err(format!("bloc « {} » : {lib}/{nom} non admis dans un programme", nom_bloc(b, k)));
        }
        if lib == "santuario" && (nom == "Entree" || nom == "Action") {
            if cibles.iter().any(|(t, broche)| t == k && broche == "objet") {
                return Err(format!("bloc « {} » : « objet » doit être fixe, pas relié", nom_bloc(b, k)));
            }
            let o = entree_fixe(b, "objet")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("bloc « {} » : « objet » absent", nom_bloc(b, k)))?;
            if meta.resoudre(o).is_none() {
                return Err(format!("bloc « {} » : rôle « {o} » non défini dans « objets »", nom_bloc(b, k)));
            }
            let requise = if nom == "Entree" { "cle" } else { "action" };
            if entree_fixe(b, requise).and_then(Json::as_str).is_none() && !cibles.iter().any(|(t, broche)| t == k && broche == requise) {
                return Err(format!("bloc « {} » : « {requise} » absent", nom_bloc(b, k)));
            }
        }
    }
    for l in prog.links.values() {
        for (u, sens) in [(&l.source_block_uuid, "source"), (&l.target_block_uuid, "cible")] {
            if !blocs.contains_key(u) {
                return Err(format!("lien {} : bloc {sens} « {u} » absent du programme", l.id.as_deref().unwrap_or("?")));
            }
        }
    }
    Ok(uuids)
}

/// Programme prêt à charger : rôles des blocs `Entree` résolus en identifiants d'objets ;
/// entrées reliées vidées (leur valeur vient du lien, pas du fichier enregistré).
pub fn preparer(p: &Json, objets: &BTreeMap<String, String>) -> Json {
    let mut p = p.clone();
    let cibles: Vec<(String, String)> = p
        .get("links")
        .and_then(Json::as_object)
        .map(|ls| {
            ls.values()
                .filter_map(|l| {
                    Some((l.get("targetBlockUuid")?.as_str()?.to_string(), l.get("targetBlockPinName")?.as_str()?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(blocs) = p.get_mut("blocks").and_then(Json::as_object_mut) {
        for (k, b) in blocs.iter_mut() {
            let entree = b.get("name").and_then(Json::as_str) == Some("Entree");
            let Some(entrees) = b.get_mut("inputs").and_then(Json::as_object_mut) else { continue };
            for (broche, v) in entrees.iter_mut() {
                if cibles.iter().any(|(t, c)| t == k && c == broche) {
                    v["value"] = Json::Null;
                }
            }
            if entree {
                if let Some(v) = entrees.get_mut("objet").and_then(|o| o.get_mut("value")) {
                    if let Some(id) = v.as_str().and_then(|r| objets.get(r)) {
                        *v = json!(id);
                    }
                }
            }
        }
    }
    p
}

// ── Thread des programmes ──────────────────────────────────────────────────────────────

enum Tache {
    Charger { id: String, programme: Json, blocs: Vec<Uuid>, reponse: oneshot::Sender<Result<(), String>> },
    Arreter { id: String, reponse: oneshot::Sender<()> },
    Lire { id: String, reponse: oneshot::Sender<Result<Json, String>> },
}

struct Charge {
    client: EngineClient,
    fin: tokio::task::JoinHandle<()>,
    blocs: Vec<Uuid>,
}

#[derive(Clone)]
pub struct MoteurLm {
    tx: mpsc::UnboundedSender<Tache>,
}

impl MoteurLm {
    pub fn demarrer() -> anyhow::Result<Self> {
        enregistrer_blocs().map_err(anyhow::Error::msg)?;
        let (tx, mut rx) = mpsc::unbounded_channel::<Tache>();
        std::thread::Builder::new().name("moteur-lm".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_time().build() {
                Ok(rt) => rt,
                Err(e) => {
                    tracing::error!("moteur-lm : runtime impossible : {e}");
                    return;
                }
            };
            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, async move {
                let mut charges: HashMap<String, Charge> = HashMap::new();
                while let Some(t) = rx.recv().await {
                    match t {
                        Tache::Charger { id, programme, blocs, reponse } => {
                            if let Some(c) = charges.remove(&id) {
                                arreter(c).await;
                            }
                            let r = charger(&id, programme, blocs).await.map(|c| {
                                charges.insert(id, c);
                            });
                            let _ = reponse.send(r);
                        }
                        Tache::Arreter { id, reponse } => {
                            if let Some(c) = charges.remove(&id) {
                                arreter(c).await;
                            }
                            let _ = reponse.send(());
                        }
                        Tache::Lire { id, reponse } => {
                            let r = match charges.get(&id) {
                                Some(c) => match c.client.save_program().await {
                                    Ok(p) => serde_json::to_value(&p).map_err(|e| e.to_string()),
                                    Err(e) => Err(format!("{e:?}")),
                                },
                                None => Err("programme non chargé".into()),
                            };
                            let _ = reponse.send(r);
                        }
                    }
                }
                for (_, c) in charges.drain() {
                    arreter(c).await;
                }
            });
        })?;
        Ok(Self { tx })
    }

    /// Charge (ou recharge) un programme préparé (voir `preparer`).
    pub async fn charger(&self, id: &str, programme: Json, blocs: Vec<Uuid>) -> Result<(), String> {
        let (reponse, rx) = oneshot::channel();
        self.tx
            .send(Tache::Charger { id: id.to_string(), programme, blocs, reponse })
            .map_err(|_| "thread moteur-lm arrêté".to_string())?;
        rx.await.map_err(|_| "thread moteur-lm arrêté".to_string())?
    }

    pub async fn arreter(&self, id: &str) {
        let (reponse, rx) = oneshot::channel();
        if self.tx.send(Tache::Arreter { id: id.to_string(), reponse }).is_ok() {
            let _ = rx.await;
        }
    }

    /// Le programme tel qu'il tourne, valeurs des broches comprises.
    pub async fn lire(&self, id: &str) -> Result<Json, String> {
        let (reponse, rx) = oneshot::channel();
        self.tx.send(Tache::Lire { id: id.to_string(), reponse }).map_err(|_| "thread moteur-lm arrêté".to_string())?;
        rx.await.map_err(|_| "thread moteur-lm arrêté".to_string())?
    }
}

async fn charger(id: &str, programme: Json, blocs: Vec<Uuid>) -> Result<Charge, String> {
    let prog: Program = serde_json::from_value(programme).map_err(|e| format!("programme : {e}"))?;
    {
        let mut p = verrou(proprietaires());
        if let Some((b, autre)) = blocs.iter().find_map(|b| p.get(b).filter(|a| a.as_str() != id).map(|a| (b, a.clone()))) {
            return Err(format!("bloc {b} déjà utilisé par le programme « {autre} »"));
        }
        for b in &blocs {
            p.insert(*b, id.to_string());
        }
    }
    let mut eng = SingleThreadedEngine::new();
    let client = eng.client();
    let fin = tokio::task::spawn_local(async move {
        let _ = eng.run().await;
    });
    let c = Charge { client, fin, blocs };
    if let Err(e) = c.client.load_program(prog).await {
        arreter(c).await;
        return Err(format!("chargement : {e:?}"));
    }
    Ok(c)
}

/// Arrête le moteur d'un programme ; l'état de ses blocs est écarté.
async fn arreter(mut c: Charge) {
    let _ = c.client.shutdown().await;
    if tokio::time::timeout(Duration::from_secs(2), &mut c.fin).await.is_err() {
        c.fin.abort();
    }
    let mut p = verrou(proprietaires());
    let mut e = verrou(etats());
    for b in &c.blocs {
        p.remove(b);
        e.remove(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> Meta {
        serde_json::from_value(json!({"id": "bouilloire-lm", "nom": "Bouilloire", "objets": {"prise": "matter:23"}})).unwrap()
    }

    const E: &str = "00000000-0000-4000-8000-000000000001";
    const G: &str = "00000000-0000-4000-8000-000000000002";
    const D: &str = "00000000-0000-4000-8000-000000000003";
    const A: &str = "00000000-0000-4000-8000-000000000004";

    fn lien(n: u32, s: &str, sp: &str, t: &str, tp: &str) -> (String, Json) {
        let id = format!("00000000-0000-4000-9000-{n:012}");
        (id.clone(), json!({"id": id, "sourceBlockUuid": s, "targetBlockUuid": t, "sourceBlockPinName": sp, "targetBlockPinName": tp}))
    }

    /// Puissance > 1 300 W pendant `delai_ms` → action « off » sur la prise.
    fn bouilloire(delai_ms: u64) -> Json {
        let liens: serde_json::Map<String, Json> = [
            lien(1, E, "valeur", G, "in1"),
            lien(2, G, "out", D, "in"),
            lien(3, D, "out", A, "declencher"),
        ]
        .into_iter()
        .collect();
        json!({
            "version": 1,
            "blocks": {
                E: {"name": "Entree", "lib": "santuario", "label": "Puissance", "inputs": {
                    "objet": {"value": "prise"}, "cle": {"value": "power_w"}, "age_max_s": {"value": 300}}},
                G: {"name": "GreaterThan", "lib": "core", "inputs": {"in2": {"value": 1300}, "in1": {"value": 5, "isConnected": true}}},
                D: {"name": "OnDelayP", "lib": "santuario", "inputs": {"delay": {"value": delai_ms}}},
                A: {"name": "Action", "lib": "santuario", "label": "Coupure", "inputs": {
                    "objet": {"value": "prise"}, "action": {"value": "off"}}},
            },
            "links": liens,
        })
    }

    #[test]
    fn analyse() {
        let m = meta();
        assert_eq!(analyser(&bouilloire(240_000), &m).unwrap().len(), 4);
        let mut p = bouilloire(1);
        p["blocks"][G]["name"] = json!("Pid");
        assert!(analyser(&p, &m).unwrap_err().contains("non admis"));
        let mut p = bouilloire(1);
        p["blocks"][A]["inputs"]["objet"]["value"] = json!("lampe");
        assert!(analyser(&p, &m).unwrap_err().contains("rôle « lampe »"));
        let mut p = bouilloire(1);
        p["blocks"].as_object_mut().unwrap().remove(D);
        assert!(analyser(&p, &m).unwrap_err().contains("absent du programme"));
        let mut p = bouilloire(1);
        p["blocks"]["pas-un-uuid"] = json!({"name": "Not", "lib": "core"});
        assert!(analyser(&p, &m).unwrap_err().contains("UUID"));
    }

    #[test]
    fn preparation() {
        let p = preparer(&bouilloire(1), &meta().objets);
        assert_eq!(p["blocks"][E]["inputs"]["objet"]["value"], json!("matter:23"));
        assert_eq!(p["blocks"][A]["inputs"]["objet"]["value"], json!("prise"), "Action garde le rôle");
        assert_eq!(p["blocks"][G]["inputs"]["in1"]["value"], Json::Null, "entrée reliée vidée");
        assert_eq!(p["blocks"][G]["inputs"]["in2"]["value"], json!(1300));
    }

    /// Bout à bout sur le thread `moteur-lm` : catalogue → programme → action remise au service.
    #[tokio::test]
    async fn bouilloire_bout_a_bout() {
        fixer_demarrage_ms(0);
        let (tx, mut rx) = mpsc::channel(16);
        brancher(tx);
        let mut o = Objet {
            id: "matter:23".into(),
            nom: "Prise bouilloire".into(),
            genre: "prise".into(),
            genres: vec!["prise".into()],
            source: "matter",
            disponible: true,
            valeurs: json!({"on": true, "power_w": 2000.0}).as_object().cloned().unwrap(),
            maj_s: maintenant_ms() as i64 / 1000,
            vendor_id: None,
            product_id: None,
        };
        noter(&o);
        let m = meta();
        let p = bouilloire(300);
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("bouilloire-lm", preparer(&p, &m.objets), blocs.clone()).await.unwrap();

        let recu = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.expect("action dans les 5 s").unwrap();
        let Message::Programme { id, actions, declencheur } = recu else { panic!("message inattendu") };
        assert_eq!(id, "bouilloire-lm");
        assert_eq!(actions, vec![json!({"objet": "prise", "action": "off", "valeur": null, "forcer": false})]);
        assert_eq!(declencheur["bloc"], json!(A));

        // Une seule action par front, puis plus rien tant que l'entrée ne repasse pas à faux.
        assert!(tokio::time::timeout(Duration::from_millis(1500), rx.recv()).await.is_err());

        let direct = lm.lire("bouilloire-lm").await.unwrap();
        assert_eq!(direct["blocks"][E]["outputs"]["valeur"]["value"], json!(2000));
        assert_eq!(direct["blocks"][A]["outputs"]["envois"]["value"], json!(1));

        // Puissance retombée puis remontée : nouveau front après le délai.
        o.valeurs.insert("power_w".into(), json!(5.0));
        noter(&o);
        tokio::time::sleep(Duration::from_millis(1600)).await;
        o.valeurs.insert("power_w".into(), json!(1500.0));
        noter(&o);
        let recu = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.expect("deuxième action").unwrap();
        assert!(matches!(recu, Message::Programme { .. }));

        // Autre programme avec les mêmes blocs : refusé.
        let e = lm.charger("copie", preparer(&p, &m.objets), blocs).await.unwrap_err();
        assert!(e.contains("déjà utilisé"), "{e}");

        lm.arreter("bouilloire-lm").await;
        assert!(lm.lire("bouilloire-lm").await.is_err());
        assert!(verrou(proprietaires()).is_empty());
    }
}
