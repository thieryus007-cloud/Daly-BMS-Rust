//! Programmes Logic-Mesh : un automatisme dont le contenu est un programme Logic-Mesh (clé
//! `programme` : blocs et liens) au lieu d'un graphe JDM. Phase 1 du plan
//! `docs/PLAN-decision-et-regulation.md`.
//!
//! Le moteur de Logic-Mesh n'est pas `Send` : tous les programmes tournent sur un thread dédié
//! (`moteur-lm`), un moteur par programme, sur le même `LocalSet`.
//!
//! Blocs de la bibliothèque `santuario` :
//! - `Entree` : une valeur du catalogue (objet + clé) et son âge ;
//! - `Plan` : le plan d'un appareil publié par le planificateur (`santuario/plan/<appareil>`) :
//!   créneau en cours, prochain créneau, âge ; plan absent ou trop vieux → `valide` faux ;
//! - `Action` : sur un front de son entrée `declencher`, une action remise au service, qui
//!   applique les garde-fous et l'état de l'automatisme (en observation, rien n'est envoyé) ;
//! - `Declencheur` : impulsion à chaque déclencheur de l'automatisme (bouton, valeur d'un objet,
//!   heure, soleil, intervalle), les mêmes que ceux des graphes, réglés sur sa page ;
//! - `Musique` : comme `Action`, un ordre à l'enceinte avec sa liste, son volume et sa durée ;
//! - `OnDelayP`, `OffDelayP`, `OneShotP` : délais dont l'état (échéances UTC) est gardé hors
//!   du bloc et repris à son premier passage. Logique reprise des blocs d'origine `OnDelay`,
//!   `OffDelay` et `OneShot` de Logic-Mesh (Copyright (c) 2022-2026, Radu Racariu, licence
//!   BSD-3-Clause) ;
//! - `Decision` : la décision d'un appareil piloté par energy-manager (chauffe-eau LG,
//!   Shorai), remise au service qui la publie sur MQTT ; energy-manager l'appliquera quand
//!   son interrupteur de l'appareil sera sur « automatismes » ;
//! - `DecisionTable` : un graphe JDM de home-rules (identifiant + version du journal) évalué
//!   sur le thread `moteur-zen` ; contexte construit comme pour un automatisme (objets du
//!   catalogue par rôle, heure), complété par les entrées du bloc ; sorties choisies par
//!   chemin. Trace (nœuds) au journal quand les sorties changent.
//!
//! Règle des blocs à mémoire : une entrée inconnue (juste après le chargement) ne remet pas
//! l'état à zéro ; seule une valeur explicite le fait. Règle de `Action` : un passage
//! d'« inconnu » à « vrai » n'est pas un front (rien n'est rejoué au chargement).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use logic_mesh::base::engine::EngineClient;
use logic_mesh::base::program::Program;
use logic_mesh::blocks::registry;
use logic_mesh::prelude::*;
use logic_mesh::single_threaded::SingleThreadedEngine;
use logic_mesh::{Uuid, Value};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use tokio::sync::oneshot::error::TryRecvError;
use tokio::sync::{mpsc, oneshot};

use crate::automatisme::{Etat, Meta};
use crate::moteur::{Evaluation, Moteur};
use crate::objets::Objet;
use crate::runtime::Message;

/// Blocs d'origine écartés : connecteurs hors des garde-fous du service (remplacés par
/// `Entree` et `Action`), requête HTTP depuis le Pi, blocs à mémoire remplacés par leur
/// version `santuario` à état gardé (`…P`). Tous les autres blocs d'origine sont admis (F15).
pub const BLOCS_CORE_ECARTES: &[&str] =
    &["ExternalIn", "ExternalOut", "Request", "OnDelay", "OffDelay", "OneShot", "Integrator", "Deadband", "FlipFlop"];

/// Blocs d'origine admis : la bibliothèque `core` moins `BLOCS_CORE_ECARTES`.
fn core_admis(nom: &str) -> bool {
    static NOMS: OnceLock<HashSet<String>> = OnceLock::new();
    NOMS.get_or_init(|| {
        registry::list_registered_blocks()
            .into_iter()
            .filter(|d| d.library == registry::CORE_LIB && !BLOCS_CORE_ECARTES.contains(&d.name.as_str()))
            .map(|d| d.name)
            .collect()
    })
    .contains(nom)
}

/// Bloc admis dans un programme.
fn admis(lib: &str, nom: &str) -> bool {
    match lib {
        "core" => core_admis(nom),
        "santuario" => BLOCS_SANTUARIO.contains(&nom) || AFFICHAGES.contains(&nom) || COMMANDES.contains(&nom),
        _ => false,
    }
}
/// Comparaisons `core` exécutées par leurs équivalents à trois états du module
/// `comparaisons` (substitution dans `preparer`).
const COMPARAISONS: &[&str] = &["GreaterThan", "GreaterThanEq", "LessThan", "LessThanEq", "Equal", "NotEqual"];
/// Blocs du service.
pub const BLOCS_SANTUARIO: &[&str] = &[
    "Entree", "Plan", "Declencheur", "Action", "Musique", "Notification", "Decision", "OnDelayP", "OffDelayP", "OneShotP", "IntegratorP", "DeadbandP", "FlipFlopP",
    "DecisionTable", "Publication",
];
/// Période de publication d'une décision inchangée (bloc `Decision`) : energy-manager la
/// tient pour périmée après quelques périodes sans nouvelle publication.
pub const PERIODE_DECISION_MS: u64 = 60_000;

/// Broches `in0…in15` et `out0…out7` d'un bloc `DecisionTable` (le nombre d'entrées est
/// aussi écrit dans l'attribut `#[input(count = 16)]` du bloc).
pub const TABLE_ENTREES: usize = 16;
pub const TABLE_SORTIES: usize = 8;
/// Réévaluation d'une table même sans changement d'entrée (heure, âge des mesures).
const PERIODE_TABLE_MS: u64 = 10_000;
/// Au plus une entrée de journal par minute et par bloc `DecisionTable` : une sortie qui
/// change en continu (moyenne, puissance) ne remplit pas le journal.
const JOURNAL_TABLE_MS: u64 = 60_000;

/// Période de démarrage d'un bloc `Action` : les fronts y sont ignorés (valeurs enregistrées
/// dans le fichier, premières valeurs du catalogue).
static DEMARRAGE_MS: AtomicU64 = AtomicU64::new(10_000);
/// Déclencheurs armés par le runtime : avant, une évaluation de table n'est pas journalisée
/// (et n'est pas retenue comme telle, pour que l'état de départ soit écrit après l'armement).
static ARME: AtomicBool = AtomicBool::new(false);
/// Période des instantanés d'une intégrale (`IntegratorP`) : son état change à chaque
/// scrutation, il n'est marqué à enregistrer qu'à cette période (et à sa remise à zéro).
static INSTANTANE_MS: AtomicU64 = AtomicU64::new(60_000);
/// Scrutation des délais (ms) : résolution des échéances.
const SCRUTATION: Duration = Duration::from_millis(500);
/// Scrutation du catalogue par les blocs `Entree`.
const SCRUTATION_ENTREE: Duration = Duration::from_secs(1);

// ── État partagé avec le service ───────────────────────────────────────────────────────

struct Releve {
    /// Vue de l'objet donnée aux graphes : valeurs, `disponible`, `nom`, `genre`, `lieu`…
    vue: Json,
    maj_s: i64,
}

/// Une table (graphe JDM d'une version enregistrée) référencée par un bloc `DecisionTable`.
#[derive(Debug)]
pub struct TableRef {
    pub id: String,
    pub version: i64,
    pub nom: String,
    pub etat: String,
    pub contenu: Arc<Json>,
    pub empreinte: u64,
}

static CATALOGUE: OnceLock<RwLock<HashMap<String, Releve>>> = OnceLock::new();
static PROPRIETAIRES: OnceLock<Mutex<HashMap<Uuid, String>>> = OnceLock::new();
static ETATS: OnceLock<Mutex<HashMap<Uuid, EtatBloc>>> = OnceLock::new();
/// Blocs dont l'état a changé depuis le dernier enregistrement par le service.
static A_ENREGISTRER: OnceLock<Mutex<HashSet<Uuid>>> = OnceLock::new();
static SORTIE: Mutex<Option<mpsc::Sender<Message>>> = Mutex::new(None);
static ZEN: Mutex<Option<Moteur>> = Mutex::new(None);
static TABLES: OnceLock<Mutex<HashMap<Uuid, Arc<TableRef>>>> = OnceLock::new();
/// Blocs dont le programme a fini de se charger : Logic-Mesh met les blocs en marche puis écrit
/// leurs broches fixes une à une ; une table n'est évaluée qu'après (sinon `entrees`, `objets`…
/// encore vides : valeurs par défaut de la table publiées un instant).
static PRETS: OnceLock<Mutex<HashSet<Uuid>>> = OnceLock::new();
static SOLEIL: RwLock<Json> = RwLock::new(Json::Null);
/// Numéro du dernier déclencheur, et derniers reçus : (numéro, programme, déclencheur).
type Declenchements = (u64, VecDeque<(u64, String, Json)>);
static DECLENCHEMENTS: Mutex<Declenchements> = Mutex::new((0, VecDeque::new()));
static PLANS: OnceLock<RwLock<HashMap<String, Json>>> = OnceLock::new();
static COURBES: OnceLock<Mutex<HashMap<Uuid, VecDeque<PointCourbe>>>> = OnceLock::new();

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

fn a_enregistrer() -> &'static Mutex<HashSet<Uuid>> {
    A_ENREGISTRER.get_or_init(Default::default)
}

fn tables() -> &'static Mutex<HashMap<Uuid, Arc<TableRef>>> {
    TABLES.get_or_init(Default::default)
}

fn prets() -> &'static Mutex<HashSet<Uuid>> {
    PRETS.get_or_init(Default::default)
}

fn plans() -> &'static RwLock<HashMap<String, Json>> {
    PLANS.get_or_init(Default::default)
}

/// Le thread `moteur-zen` qui évalue les tables des blocs `DecisionTable`.
pub fn brancher_zen(m: Moteur) {
    *verrou(&ZEN) = Some(m);
}

/// Contexte `soleil` donné aux tables (recalculé par le service).
pub fn fixer_soleil(v: Json) {
    *SOLEIL.write().unwrap_or_else(|e| e.into_inner()) = v;
}

/// Vue d'un objet du catalogue, `age_s` recalculé.
fn vue_catalogue(id: &str, maintenant_s: i64) -> Option<Json> {
    let c = catalogue().read().unwrap_or_else(|e| e.into_inner());
    c.get(id).map(|r| {
        let mut v = r.vue.clone();
        if let Some(o) = v.as_object_mut() {
            o.insert("age_s".into(), json!((maintenant_s - r.maj_s).max(0)));
        }
        v
    })
}

/// Le service reçoit ici les actions des blocs `Action`.
pub fn brancher(tx: mpsc::Sender<Message>) {
    *verrou(&SORTIE) = Some(tx);
}

/// Remet un message au service, sans attendre (file pleine : message perdu, signalé).
fn remettre(m: Message) -> Result<(), String> {
    match verrou(&SORTIE).as_ref() {
        Some(tx) => tx.try_send(m).map_err(|e| e.to_string()),
        None => Err("service non branché".into()),
    }
}

/// Copie d'un objet du catalogue du service (sa vue), lue par les blocs `Entree` et
/// `DecisionTable`.
pub fn noter(o: &Objet, vue: Json) {
    let r = Releve { vue, maj_s: o.maj_s };
    catalogue().write().unwrap_or_else(|e| e.into_inner()).insert(o.id.clone(), r);
}

/// Plan d'un appareil reçu sur `santuario/plan/<appareil>`, lu par les blocs `Plan`. Un
/// message vide, illisible ou d'un autre schéma efface le plan précédent : l'appareil n'a
/// plus de plan valide, ses automatismes reviennent à leurs seuils.
pub fn noter_plan(appareil: &str, charge: &[u8]) {
    let lu = serde_json::from_slice::<Json>(charge).ok().filter(|v| v.get("schema").and_then(Json::as_str) == Some(SCHEMA_PLAN));
    if lu.is_none() && !charge.is_empty() {
        tracing::warn!("plan « {appareil} » illisible ou d'un autre schéma que {SCHEMA_PLAN} : ignoré");
    }
    let mut p = plans().write().unwrap_or_else(|e| e.into_inner());
    match lu {
        Some(v) => p.insert(appareil.to_string(), v),
        None => p.remove(appareil),
    };
}

/// Appelé par le runtime quand ses déclencheurs sont armés.
pub fn armer() {
    ARME.store(true, Ordering::Relaxed);
}

/// Vue d'un objet posée par le rejeu d'un programme (`maj_s` : heure rejouée de sa mesure).
pub fn noter_vue(id: &str, vue: Json, maj_s: i64) {
    catalogue().write().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), Releve { vue, maj_s });
}

pub fn oublier(id: &str) {
    catalogue().write().unwrap_or_else(|e| e.into_inner()).remove(id);
}

#[cfg(test)]
fn fixer_demarrage_ms(ms: u64) {
    DEMARRAGE_MS.store(ms, Ordering::Relaxed);
}

#[cfg(test)]
fn fixer_instantane_ms(ms: u64) {
    INSTANTANE_MS.store(ms, Ordering::Relaxed);
}

/// État d'un bloc à mémoire, enregistré par le service (SQLite, table `etats_blocs`) et
/// rendu au bloc au chargement suivant du même programme. Horodatages : ms Unix UTC, donc
/// des échéances absolues, valables après un redémarrage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "genre", rename_all = "snake_case")]
enum EtatBloc {
    /// `OnDelayP` : instant où l'entrée est passée à vrai ; 0 = entrée fausse.
    Enclenchement { depuis_ms: u64 },
    /// `OffDelayP` : sortie et instant où l'entrée est passée à faux (0 = pas de retard en cours).
    Declenchement { sortie: bool, depuis_ms: u64 },
    /// `OneShotP` : début de l'impulsion (0 = aucune) et dernier état connu de l'entrée.
    Impulsion { debut_ms: u64, prev: Option<bool> },
    /// `Action` : dernier état connu de `declencher` (le front qui le suit est envoyé, même
    /// après un redémarrage).
    Front { prev: Option<bool> },
    /// `Notification` : dernier état connu de `declencher` et heure de la dernière
    /// notification remise (0 = aucune).
    Notification { prev: Option<bool>, dernier_ms: u64 },
    /// `IntegratorP` : cumul et dernier état connu de `reset`.
    Integrale { cumul: f64, prev_reset: Option<bool> },
    /// `DeadbandP` : sortie de l'hystérésis.
    Bande { sortie: bool },
    /// `FlipFlopP` : sortie du verrou.
    Bascule { sortie: bool },
    /// Bloc de commande : consigne donnée dans l'éditeur.
    Consigne { valeur: Json },
    /// `Button` : fin de l'impulsion (ms Unix UTC).
    Appui { jusqu_ms: u64 },
}

fn lire_etat(id: &Uuid) -> Option<EtatBloc> {
    verrou(etats()).get(id).cloned()
}

/// Nouvel état d'un bloc, marqué à enregistrer s'il a changé.
fn ecrire_etat(id: &Uuid, e: EtatBloc) {
    if verrou(etats()).insert(*id, e.clone()).as_ref() != Some(&e) {
        verrou(a_enregistrer()).insert(*id);
    }
}

/// Consigne en service d'un bloc de commande (donnée dans l'éditeur), `None` s'il n'en a pas.
pub fn consigne_courante(bloc: &Uuid) -> Option<Json> {
    match lire_etat(bloc) {
        Some(EtatBloc::Consigne { valeur }) => Some(valeur),
        _ => None,
    }
}

// ── Courbes (blocs `Chart` et `MultiChart`) ────────────────────────────────────────────

/// Durée gardée par courbe (en mémoire : perdue au redémarrage du service).
const DUREE_COURBE_MS: u64 = 24 * 3_600_000;
/// Écart minimal entre deux points : un changement plus proche remplace le dernier point.
const PAS_COURBE_MS: u64 = 10_000;
/// Points gardés au plus par courbe.
const POINTS_COURBE_MAX: usize = 10_000;

/// Un point d'une courbe : heure (ms Unix UTC) et valeurs des séries `in`, `in1`…`in3`.
pub type PointCourbe = (u64, [Option<f64>; 4]);

fn courbes() -> &'static Mutex<HashMap<Uuid, VecDeque<PointCourbe>>> {
    COURBES.get_or_init(Default::default)
}

/// Ajoute un point à la courbe du bloc `id` quand une série a changé ; garde 24 h.
fn noter_courbe(id: &Uuid, valeurs: [Option<f64>; 4], maintenant: u64) {
    let mut c = verrou(courbes());
    let h = c.entry(*id).or_default();
    let n = h.len();
    match h.back().copied() {
        Some((_, v)) if v == valeurs => return,
        Some((t, _)) if n > 1 && maintenant.saturating_sub(t) < PAS_COURBE_MS => {
            if let Some(d) = h.back_mut() {
                *d = (maintenant, valeurs);
            }
        }
        _ => h.push_back((maintenant, valeurs)),
    }
    while h.len() > POINTS_COURBE_MAX || h.front().is_some_and(|p| maintenant.saturating_sub(p.0) > DUREE_COURBE_MS) {
        h.pop_front();
    }
}

/// Points de la courbe du bloc `id` (24 h au plus, depuis le démarrage du service).
pub fn courbe(id: &Uuid) -> Vec<PointCourbe> {
    verrou(courbes()).get(id).map(|h| h.iter().copied().collect()).unwrap_or_default()
}

/// États à enregistrer : (programme, bloc, état). `tout` : tous les états des programmes
/// chargés (arrêt du service) ; sinon ceux qui ont changé depuis l'appel précédent.
pub fn etats_a_enregistrer(tout: bool) -> Vec<(String, Uuid, Json)> {
    let marques: Vec<Uuid> = verrou(a_enregistrer()).drain().collect();
    let e = verrou(etats());
    let p = verrou(proprietaires());
    let blocs: Vec<Uuid> = if tout { e.keys().copied().collect() } else { marques };
    blocs
        .into_iter()
        .filter_map(|b| {
            let prog = p.get(&b)?.clone();
            let etat = serde_json::to_value(e.get(&b)?).ok()?;
            Some((prog, b, etat))
        })
        .collect()
}

// ── Valeurs ────────────────────────────────────────────────────────────────────────────

/// Horloge virtuelle du rejeu d'un programme (`rejeu_programme.rs`) : début de la période
/// rejouée et instant tokio correspondant, sur un runtime au temps arrêté. Posée seulement
/// dans le processus `home-rules rejeu-programme` ; le service lit l'heure réelle.
static HORLOGE_VIRTUELLE: OnceLock<(u64, tokio::time::Instant)> = OnceLock::new();

/// Pose l'horloge virtuelle à `debut_ms` (dans le runtime du rejeu, une fois par processus).
pub fn fixer_horloge_virtuelle(debut_ms: u64) -> bool {
    HORLOGE_VIRTUELLE.set((debut_ms, tokio::time::Instant::now())).is_ok()
}

fn horloge_virtuelle() -> bool {
    HORLOGE_VIRTUELLE.get().is_some()
}

/// Scrutation la plus fine dans un rejeu : des millions de réveils sur une semaine virtuelle
/// sinon. Délais, lectures du catalogue et du plan à 5 s près.
const SCRUTATION_REJEU: Duration = Duration::from_secs(5);
/// Réévaluation d'une table sans changement de son contexte, dans un rejeu.
const PERIODE_TABLE_REJEU_MS: u64 = 60_000;

/// Attente d'une scrutation : celle du service, ou au moins `SCRUTATION_REJEU` dans un rejeu.
fn scrutation(d: Duration) -> Duration {
    if horloge_virtuelle() {
        d.max(SCRUTATION_REJEU)
    } else {
        d
    }
}

/// Heure des blocs (ms Unix UTC) : réelle, ou virtuelle dans un rejeu.
pub(crate) fn maintenant_ms() -> u64 {
    match HORLOGE_VIRTUELLE.get() {
        Some((debut, origine)) => debut + origine.elapsed().as_millis() as u64,
        None => SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
    }
}

fn nombre(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => Some(n.value),
        Some(Value::Bool(b)) => Some(if b.value { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// Durée en ms d'une entrée de minuterie ; `None` tant qu'elle est inconnue (entrée reliée
/// dont la source n'a pas encore de valeur) : la minuterie attend, elle ne la prend pas pour 0.
fn duree_ms(v: Option<&Value>) -> Option<u64> {
    nombre(v).map(|d| d.max(0.0) as u64)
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
        self.wait_on_inputs(scrutation(SCRUTATION_ENTREE)).await;
        let (Some(objet), Some(cle)) = (chaine(self.objet.value()), chaine(self.cle.value())) else { return };
        let age_max = nombre(self.age_max_s.value()).unwrap_or(0.0);
        let maintenant_s = (maintenant_ms() / 1000) as i64;
        let lu = {
            let c = catalogue().read().unwrap_or_else(|e| e.into_inner());
            c.get(&objet).map(|r| {
                let v = crate::objets::valeur(&r.vue, &cle).cloned().unwrap_or(Json::Null);
                let dispo = r.vue.get("disponible").and_then(Json::as_bool).unwrap_or(true);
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

/// Schéma des plans d'appareil du planificateur (`santuario/plan/<appareil>`).
pub const SCHEMA_PLAN: &str = "santuario.plan.appareil/1";
/// Âge maximal d'un plan quand `age_max_s` n'est pas fixé (s) : le planificateur en publie un
/// toutes les 15 min.
pub const PLAN_AGE_MAX_S: i64 = 3_600;

/// Lecture d'un plan d'appareil à un instant donné.
#[derive(Debug, Clone, PartialEq)]
pub struct LecturePlan {
    /// Plan présent, lisible, assez récent, instant dans son horizon.
    pub valide: bool,
    /// Instant dans un créneau du plan.
    pub marche: bool,
    /// Puissance du créneau en cours (W), 0 hors créneau.
    pub puissance_w: f64,
    /// Secondes jusqu'au prochain créneau (0 dans un créneau, `None` s'il n'y en a plus).
    pub prochain_s: Option<i64>,
    /// Âge du plan (s) depuis son émission.
    pub age_s: Option<i64>,
    pub texte: String,
}

/// Lit `plan` (schéma `santuario.plan.appareil/1`) à l'instant `t` (s) : créneaux
/// `[debut_ts, fin_ts[`, horizon `[debut_ts, fin_ts[`, âge depuis `emis_ts`. `heure` écrit un
/// instant en heure locale.
pub fn lire_plan(plan: Option<&Json>, t: i64, age_max_s: i64, heure: &dyn Fn(i64) -> String) -> LecturePlan {
    let mut l = LecturePlan { valide: false, marche: false, puissance_w: 0.0, prochain_s: None, age_s: None, texte: String::new() };
    let Some(p) = plan else {
        l.texte = "plan absent".into();
        return l;
    };
    let champ = |k: &str| p.get(k).and_then(Json::as_i64);
    let (Some(emis), Some(debut), Some(fin), Some(creneaux)) =
        (champ("emis_ts"), champ("debut_ts"), champ("fin_ts"), p.get("creneaux").and_then(Json::as_array))
    else {
        l.texte = "plan illisible".into();
        return l;
    };
    let age = (t - emis).max(0);
    l.age_s = Some(age);
    if age > age_max_s {
        l.texte = "plan trop vieux".into();
        return l;
    }
    if t < debut || t >= fin {
        l.texte = "hors de l'horizon du plan".into();
        return l;
    }
    l.valide = true;
    let mut suivants: Vec<(i64, i64, &Json)> = creneaux
        .iter()
        .filter_map(|c| Some((c.get("debut_ts")?.as_i64()?, c.get("fin_ts")?.as_i64()?, c)))
        .filter(|(_, f, _)| *f > t)
        .collect();
    suivants.sort_by_key(|(d, _, _)| *d);
    match suivants.first() {
        Some((d, f, c)) if *d <= t => {
            l.marche = true;
            l.puissance_w = c.get("puissance_w").and_then(Json::as_f64).unwrap_or(0.0);
            l.prochain_s = Some(0);
            l.texte = format!("créneau {}–{}", heure(*d), heure(*f));
        }
        Some((d, _, _)) => {
            l.prochain_s = Some(d - t);
            l.texte = format!("hors créneau, prochain à {}", heure(*d));
        }
        None => l.texte = "hors créneau, aucun autre prévu".into(),
    }
    l
}

fn heure_locale(t: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(t, 0).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default()
}

/// Plan d'un appareil publié par le planificateur : `appareil` (nom du sujet
/// `santuario/plan/<appareil>`, fixe), `age_max_s` (défaut `PLAN_AGE_MAX_S`). `marche` : dans un
/// créneau ; `valeur` : sa puissance (W, 0 hors créneau) ; `texte` : créneau ou raison de
/// l'invalidité ; `prochain_s` : secondes jusqu'au prochain créneau (0 dedans, inconnu s'il
/// n'y en a plus) ; `age_s` : âge du plan ; `valide` : plan présent, récent, instant dans
/// l'horizon. Hors validité, `marche` est faux et `valide` faux : l'automatisme revient à ses
/// seuils.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Plan {
    #[input(kind = "Str")]
    pub appareil: InputImpl,
    #[input(kind = "Number")]
    pub age_max_s: InputImpl,
    #[output(kind = "Bool")]
    pub marche: OutputImpl,
    #[output(kind = "Number")]
    pub valeur: OutputImpl,
    #[output(kind = "Str")]
    pub texte: OutputImpl,
    #[output(kind = "Number")]
    pub prochain_s: OutputImpl,
    #[output(kind = "Number")]
    pub age_s: OutputImpl,
    #[output(kind = "Bool")]
    pub valide: OutputImpl,
}

impl Block for Plan {
    async fn execute(&mut self) {
        self.wait_on_inputs(scrutation(SCRUTATION_ENTREE)).await;
        let Some(appareil) = chaine(self.appareil.value()) else { return };
        let age_max = nombre(self.age_max_s.value()).filter(|a| *a > 0.0).map_or(PLAN_AGE_MAX_S, |a| a as i64);
        let t = (maintenant_ms() / 1000) as i64;
        let l = {
            let p = plans().read().unwrap_or_else(|e| e.into_inner());
            lire_plan(p.get(&appareil), t, age_max, &heure_locale)
        };
        let secondes = |s: Option<i64>| s.map_or(Value::Null, |s| Value::from(s as f64));
        self.marche.set(l.marche.into());
        self.valeur.set(l.puissance_w.into());
        self.texte.set(Value::from(l.texte.as_str()));
        self.prochain_s.set(secondes(l.prochain_s));
        self.age_s.set(secondes(l.age_s));
        self.valide.set(l.valide.into());
    }
}

/// Remet un déclencheur aux blocs `Declencheur` du programme.
pub fn declencher(programme: &str, declencheur: Json) {
    let mut d = verrou(&DECLENCHEMENTS);
    d.0 += 1;
    let n = d.0;
    d.1.push_back((n, programme.to_string(), declencheur));
    if d.1.len() > 64 {
        d.1.pop_front();
    }
}

/// Impulsion d'une seconde à chaque déclencheur de l'automatisme (page de ses réglages, carte
/// « Déclencheurs » : appui de bouton, valeur d'un objet comme une présence, heure, soleil,
/// intervalle). `filtre` : vide pour tous, sinon seulement ceux de ce type (`evenement`, `etat`,
/// `heure`, `soleil`, `intervalle`), de ce rôle ou de ce geste. `type`, `geste`, `crans` et
/// `valeur` décrivent le dernier.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Declencheur {
    #[input(kind = "Str")]
    pub filtre: InputImpl,
    #[output(kind = "Bool")]
    pub impulsion: OutputImpl,
    #[output(name = "type", kind = "Str")]
    pub genre: OutputImpl,
    #[output(kind = "Str")]
    pub geste: OutputImpl,
    #[output(kind = "Number")]
    pub crans: OutputImpl,
    #[output(kind = "Str")]
    pub valeur: OutputImpl,
    /// Numéro du dernier déclencheur vu ; ceux d'avant le chargement ne comptent pas.
    vu: Option<u64>,
    fin_ms: u64,
}

impl Block for Declencheur {
    async fn execute(&mut self) {
        let Some(vu) = self.vu else {
            self.vu = Some(verrou(&DECLENCHEMENTS).0);
            self.impulsion.set(false.into());
            return;
        };
        self.wait_on_inputs(scrutation(SCRUTATION / 2)).await;
        if self.fin_ms > 0 {
            if maintenant_ms() >= self.fin_ms {
                self.fin_ms = 0;
                self.impulsion.set(false.into());
            }
            // Le suivant attend un passage à faux : chacun fait un front.
            return;
        }
        let Some(programme) = verrou(proprietaires()).get(self.id()).cloned() else { return };
        let filtre = chaine(self.filtre.value()).unwrap_or_default().trim().to_string();
        let suivant = verrou(&DECLENCHEMENTS).1.iter().find(|(n, p, d)| {
            *n > vu
                && *p == programme
                && (filtre.is_empty() || ["type", "objet", "geste"].iter().any(|c| d.get(c).and_then(Json::as_str) == Some(filtre.as_str())))
        }).cloned();
        let Some((n, _, d)) = suivant else { return };
        self.vu = Some(n);
        let texte = |c: &str| d.get(c).and_then(Json::as_str).map_or(Value::Null, Value::from);
        self.genre.set(texte("type"));
        self.geste.set(texte("geste"));
        self.crans.set(d.get("crans").and_then(Json::as_f64).map_or(Value::Null, Value::from));
        self.valeur.set(match d.get("valeur") {
            None | Some(Json::Null) => Value::Null,
            Some(Json::String(s)) => Value::from(s.as_str()),
            Some(v) => Value::from(v.to_string()),
        });
        self.fin_ms = maintenant_ms() + APPUI_MS;
        self.impulsion.set(true.into());
    }
}

/// Une action remise au service sur un front de `declencher` (`front` : `montant`, par
/// défaut, ou `descendant`). `objet` : rôle de l'automatisme ou identifiant ; `action` et
/// `valeur` comme dans les graphes ; `forcer` : envoyer même si l'objet est déjà dans l'état
/// demandé. `envois` : nombre d'actions remises depuis le chargement. Le dernier état connu
/// de `declencher` est enregistré : pendant la période de démarrage (et tant que les
/// déclencheurs du service ne sont pas armés), rien n'est comparé ; ensuite, l'état courant
/// est comparé à celui d'avant le redémarrage, et un front survenu entre-temps (délai arrivé
/// à échéance, impulsion finie) est envoyé une fois.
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

/// Front d'`Action` entre l'état précédent et l'état courant de `declencher` (tri-état : un
/// passage depuis « inconnu » n'est pas un front) ; nouvel état précédent.
fn front_action(prev: Option<bool>, courant: Option<bool>, descendant: bool) -> (bool, Option<bool>) {
    let front = match (prev, courant) {
        (Some(false), Some(true)) => !descendant,
        (Some(true), Some(false)) => descendant,
        _ => false,
    };
    (front, courant.or(prev))
}

impl Block for Action {
    async fn execute(&mut self) {
        if self.debut_ms == 0 {
            self.debut_ms = maintenant_ms();
            self.envois.set(0.0.into());
            if let Some(EtatBloc::Front { prev }) = lire_etat(self.id()) {
                self.prev = prev;
            }
        }
        let fin_demarrage = self.debut_ms + DEMARRAGE_MS.load(Ordering::Relaxed);
        let reste_ms = fin_demarrage.saturating_sub(maintenant_ms());
        let attente = if reste_ms > 0 { Duration::from_millis(reste_ms.clamp(50, 5_000)) } else { Duration::from_secs(5) };
        self.wait_on_inputs(attente).await;
        if maintenant_ms() < fin_demarrage || !ARME.load(Ordering::Relaxed) {
            return;
        }
        let descendant = chaine(self.front.value()).as_deref() == Some("descendant");
        let (front, prev) = front_action(self.prev, booleen(self.declencher.value()), descendant);
        if prev != self.prev {
            self.prev = prev;
            ecrire_etat(self.id(), EtatBloc::Front { prev });
        }
        if !front {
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
        match remettre(m) {
            Ok(()) => {
                self.n += 1;
                self.envois.set((self.n as f64).into());
            }
            Err(e) => tracing::warn!("programme {programme} : action non remise au service ({e})"),
        }
    }
}

/// Un ordre à l'enceinte, remis au service sur un front de `declencher` comme par `Action`.
/// `action` : `jouer` (avec `liste`), `arreter`, `volume`, `pause`, `reprendre`, `basculer`,
/// `suivant`, `precedent` ou `annoncer` (dit `texte`, puis reprend la musique). `liste` : nom d'une liste, ou `mix`, `favoris`, `heure`, `redecouvrir`,
/// `jamais`. `volume` : 0 à la limite du service. `duree_min` : montée ou baisse progressive (min).
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Musique {
    #[input(kind = "Bool")]
    pub declencher: InputImpl,
    #[input(kind = "Str")]
    pub objet: InputImpl,
    #[input(kind = "Str")]
    pub action: InputImpl,
    #[input(kind = "Str")]
    pub liste: InputImpl,
    #[input(kind = "Str")]
    pub texte: InputImpl,
    #[input(kind = "Number")]
    pub volume: InputImpl,
    #[input(kind = "Number")]
    pub duree_min: InputImpl,
    #[input(kind = "Str")]
    pub front: InputImpl,
    #[output(kind = "Number")]
    pub envois: OutputImpl,
    prev: Option<bool>,
    debut_ms: u64,
    n: u64,
}

impl Block for Musique {
    async fn execute(&mut self) {
        if self.debut_ms == 0 {
            self.debut_ms = maintenant_ms();
            self.envois.set(0.0.into());
            if let Some(EtatBloc::Front { prev }) = lire_etat(self.id()) {
                self.prev = prev;
            }
        }
        let fin_demarrage = self.debut_ms + DEMARRAGE_MS.load(Ordering::Relaxed);
        let reste_ms = fin_demarrage.saturating_sub(maintenant_ms());
        let attente = if reste_ms > 0 { Duration::from_millis(reste_ms.clamp(50, 5_000)) } else { Duration::from_secs(5) };
        self.wait_on_inputs(attente).await;
        if maintenant_ms() < fin_demarrage || !ARME.load(Ordering::Relaxed) {
            return;
        }
        let descendant = chaine(self.front.value()).as_deref() == Some("descendant");
        let (front, prev) = front_action(self.prev, booleen(self.declencher.value()), descendant);
        if prev != self.prev {
            self.prev = prev;
            ecrire_etat(self.id(), EtatBloc::Front { prev });
        }
        if !front {
            return;
        }
        let Some(programme) = verrou(proprietaires()).get(self.id()).cloned() else { return };
        let mut action = json!({
            "objet": chaine(self.objet.value()),
            "action": chaine(self.action.value()),
            "valeur": {
                "liste": chaine(self.liste.value()),
                "volume": nombre(self.volume.value()),
                "duree_min": nombre(self.duree_min.value()),
            },
            "forcer": false,
        });
        if let Some(t) = chaine(self.texte.value()) {
            action["valeur"]["texte"] = json!(t);
        }
        let declencheur = json!({
            "type": "programme", "bloc": self.id().to_string(),
            "front": if descendant { "descendant" } else { "montant" },
        });
        let m = Message::Programme { id: programme.clone(), actions: vec![action], declencheur };
        match remettre(m) {
            Ok(()) => {
                self.n += 1;
                self.envois.set((self.n as f64).into());
            }
            Err(e) => tracing::warn!("programme {programme} : action non remise au service ({e})"),
        }
    }
}

/// Notification Telegram remise au service sur un front de `declencher` (`front` : `montant`,
/// par défaut, ou `descendant`) : `message` lu au moment du front (vide ou absent : rien) ;
/// `intervalle_min_s` (facultatif) : pas de nouvelle notification avant ce délai depuis la
/// précédente. Le service l'envoie si l'automatisme est actif et la note au journal en
/// observation, comme les notifications des graphes. `envois` : notifications remises depuis
/// le chargement. Démarrage et redémarrage comme `Action` : le dernier état de `declencher` et
/// l'heure de la dernière notification sont enregistrés.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Notification {
    #[input(kind = "Bool")]
    pub declencher: InputImpl,
    #[input(kind = "Str")]
    pub message: InputImpl,
    #[input(kind = "Number")]
    pub intervalle_min_s: InputImpl,
    #[input(kind = "Str")]
    pub front: InputImpl,
    #[output(kind = "Number")]
    pub envois: OutputImpl,
    prev: Option<bool>,
    dernier_ms: u64,
    debut_ms: u64,
    n: u64,
}

/// Attente des autres sorties d'un bloc amont après un front : elles arrivent une à une.
const STABILISATION: Duration = Duration::from_millis(200);

impl Block for Notification {
    async fn execute(&mut self) {
        if self.debut_ms == 0 {
            self.debut_ms = maintenant_ms();
            self.envois.set(0.0.into());
            if let Some(EtatBloc::Notification { prev, dernier_ms }) = lire_etat(self.id()) {
                self.prev = prev;
                self.dernier_ms = dernier_ms;
            }
        }
        let fin_demarrage = self.debut_ms + DEMARRAGE_MS.load(Ordering::Relaxed);
        let reste_ms = fin_demarrage.saturating_sub(maintenant_ms());
        let attente = if reste_ms > 0 { Duration::from_millis(reste_ms.clamp(50, 5_000)) } else { Duration::from_secs(5) };
        self.wait_on_inputs(attente).await;
        if maintenant_ms() < fin_demarrage || !ARME.load(Ordering::Relaxed) {
            return;
        }
        let descendant = chaine(self.front.value()).as_deref() == Some("descendant");
        let (mut front, _) = front_action(self.prev, booleen(self.declencher.value()), descendant);
        if front {
            // Message et déclencheur viennent souvent de la même évaluation d'une table : le
            // front n'est retenu qu'après l'arrivée des autres sorties (une interruption
            // pendant l'attente le laisse à la scrutation suivante).
            self.wait_on_inputs(STABILISATION).await;
        }
        let (f, prev) = front_action(self.prev, booleen(self.declencher.value()), descendant);
        front &= f;
        let mut changer = prev != self.prev;
        self.prev = prev;
        let maintenant = maintenant_ms();
        let intervalle_ms = nombre(self.intervalle_min_s.value()).filter(|s| *s > 0.0).map_or(0, |s| (s * 1000.0) as u64);
        let trop_tot = self.dernier_ms > 0 && maintenant.saturating_sub(self.dernier_ms) < intervalle_ms;
        let message = chaine(self.message.value()).filter(|m| !m.trim().is_empty());
        let programme = verrou(proprietaires()).get(self.id()).cloned();
        if let (true, false, Some(message), Some(programme)) = (front, trop_tot, message, programme) {
            let declencheur = json!({
                "type": "programme", "bloc": self.id().to_string(),
                "front": if descendant { "descendant" } else { "montant" },
            });
            match remettre(Message::Notification { id: programme.clone(), message, declencheur }) {
                Ok(()) => {
                    self.n += 1;
                    self.dernier_ms = maintenant;
                    self.envois.set((self.n as f64).into());
                    changer = true;
                }
                Err(e) => tracing::warn!("programme {programme} : notification non remise au service ({e})"),
            }
        }
        if changer {
            ecrire_etat(self.id(), EtatBloc::Notification { prev: self.prev, dernier_ms: self.dernier_ms });
        }
    }
}

/// Décision d'un appareil piloté par energy-manager : `appareil` (rôle ou identifiant, fixe),
/// `valeur` (texte, nombre, ou objet JSON écrit en texte, comme les sorties d'une table),
/// `raison` (texte, facultatif), `valide` (facultatif : faux → rien n'est publié). Remise au
/// service à chaque changement et toutes les `PERIODE_DECISION_MS` ; le service la publie,
/// retenue, sur `<prefixe>/decision/<appareil>` avec l'état de l'automatisme et l'heure.
/// Une valeur inconnue n'est pas publiée : sans décision fraîche, energy-manager garde ses
/// propres règles. `publications` : nombre de remises depuis le chargement.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Decision {
    #[input(kind = "Str")]
    pub appareil: InputImpl,
    #[input(kind = "Null")]
    pub valeur: InputImpl,
    #[input(kind = "Str")]
    pub raison: InputImpl,
    #[input(kind = "Bool")]
    pub valide: InputImpl,
    #[output(kind = "Number")]
    pub publications: OutputImpl,
    derniere: Option<Json>,
    derniere_ms: u64,
    n: u64,
}

/// Valeur publiée : un texte qui contient un objet ou un tableau JSON (sortie de table) est
/// rendu comme tel.
fn valeur_decision(v: &Value) -> Json {
    match vers_json(v) {
        Json::String(s) if s.trim_start().starts_with(['{', '[']) => serde_json::from_str(&s).unwrap_or(Json::String(s)),
        autre => autre,
    }
}

impl Block for Decision {
    async fn execute(&mut self) {
        if self.derniere_ms == 0 && self.n == 0 {
            self.publications.set(0.0.into());
        }
        self.wait_on_inputs(Duration::from_secs(5)).await;
        if !ARME.load(Ordering::Relaxed) || booleen(self.valide.value()) == Some(false) {
            return;
        }
        let Some(appareil) = chaine(self.appareil.value()).filter(|a| !a.trim().is_empty()) else { return };
        let valeur = match self.valeur.value() {
            None | Some(Value::Null) => return,
            Some(v) => valeur_decision(v),
        };
        let raison = chaine(self.raison.value()).filter(|r| !r.trim().is_empty());
        let cle = json!([valeur, raison]);
        let maintenant = maintenant_ms();
        let change = self.derniere.as_ref() != Some(&cle);
        if !change && maintenant.saturating_sub(self.derniere_ms) < PERIODE_DECISION_MS {
            return;
        }
        let Some(programme) = verrou(proprietaires()).get(self.id()).cloned() else { return };
        match remettre(Message::Decision { id: programme.clone(), appareil, valeur, raison, change }) {
            Ok(()) => {
                self.derniere = Some(cle);
                self.derniere_ms = maintenant;
                self.n += 1;
                self.publications.set((self.n as f64).into());
            }
            Err(e) => tracing::warn!("programme {programme} : décision non remise au service ({e})"),
        }
    }
}

/// Publication d'un document sur un sujet MQTT autorisé par la configuration
/// (`[publication] sujets`) : `sujet` (fixe), `valeur` (objet JSON écrit en texte, comme les
/// sorties d'une table), `valide` (facultatif : faux → rien n'est remis). Remise au service à
/// chaque changement et toutes les `PERIODE_DECISION_MS` ; le service la publie, retenue, si
/// l'automatisme est actif et si le document diffère de celui retenu sur le sujet ; en
/// observation, il journalise l'écart avec le document retenu. `publications` : nombre de
/// remises depuis le chargement.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
pub struct Publication {
    #[input(kind = "Str")]
    pub sujet: InputImpl,
    #[input(kind = "Null")]
    pub valeur: InputImpl,
    #[input(kind = "Bool")]
    pub valide: InputImpl,
    #[output(kind = "Number")]
    pub publications: OutputImpl,
    derniere: Option<Json>,
    derniere_ms: u64,
    n: u64,
}

impl Block for Publication {
    async fn execute(&mut self) {
        if self.derniere_ms == 0 && self.n == 0 {
            self.publications.set(0.0.into());
        }
        self.wait_on_inputs(Duration::from_secs(5)).await;
        if !ARME.load(Ordering::Relaxed) || booleen(self.valide.value()) == Some(false) {
            return;
        }
        let Some(sujet) = chaine(self.sujet.value()).filter(|s| !s.trim().is_empty()) else { return };
        let valeur = match self.valeur.value() {
            None | Some(Value::Null) => return,
            Some(v) => valeur_decision(v),
        };
        if !valeur.is_object() {
            return;
        }
        let maintenant = maintenant_ms();
        let change = self.derniere.as_ref() != Some(&valeur);
        if !change && maintenant.saturating_sub(self.derniere_ms) < PERIODE_DECISION_MS {
            return;
        }
        let Some(programme) = verrou(proprietaires()).get(self.id()).cloned() else { return };
        match remettre(Message::Publication { id: programme.clone(), sujet, valeur: valeur.clone(), change }) {
            Ok(()) => {
                self.derniere = Some(valeur);
                self.derniere_ms = maintenant;
                self.n += 1;
                self.publications.set((self.n as f64).into());
            }
            Err(e) => tracing::warn!("programme {programme} : publication non remise au service ({e})"),
        }
    }
}

/// Délai à l'enclenchement (`delay` en ms) : `out` passe à vrai quand `in` est vrai depuis
/// `delay`. Délai inconnu (entrée reliée pas encore connue) : jamais écoulé, `out` reste faux.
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
        self.wait_on_inputs(scrutation(SCRUTATION)).await;
        let delai_ms = duree_ms(self.delay.value());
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
                let ecoule = delai_ms.is_some_and(|d| maintenant.saturating_sub(self.depuis_ms) >= d);
                self.out.set(ecoule.into());
            }
            None => {}
        }
        if self.depuis_ms != avant {
            ecrire_etat(self.id(), EtatBloc::Enclenchement { depuis_ms: self.depuis_ms });
        }
    }
}

/// Délai au déclenchement (`delay` en ms) : `out` suit `in` à vrai et reste vrai `delay`
/// après le retour de `in` à faux. Délai inconnu : jamais écoulé, `out` reste vrai.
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
        self.wait_on_inputs(scrutation(SCRUTATION)).await;
        let delai_ms = duree_ms(self.delay.value());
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
                if delai_ms.is_some_and(|d| maintenant.saturating_sub(self.depuis_ms) >= d) {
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
/// ignoré. L'impulsion en cours continue après un redémarrage. Largeur inconnue : l'impulsion
/// en cours ne finit pas.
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
        self.wait_on_inputs(scrutation(SCRUTATION)).await;
        let largeur_ms = duree_ms(self.width.value());
        let avant = (self.debut_ms, self.prev);
        let maintenant = maintenant_ms();
        let courant = booleen(self.input.value());
        if self.prev == Some(false) && courant == Some(true) && self.debut_ms == 0 {
            self.debut_ms = maintenant;
        }
        if courant.is_some() {
            self.prev = courant;
        }
        if self.debut_ms > 0 && largeur_ms.is_some_and(|l| maintenant.saturating_sub(self.debut_ms) >= l) {
            self.debut_ms = 0;
        }
        self.out.set((self.debut_ms > 0).into());
        if (self.debut_ms, self.prev) != avant {
            ecrire_etat(self.id(), EtatBloc::Impulsion { debut_ms: self.debut_ms, prev: self.prev });
        }
    }
}

/// Intégrale de `in` (unité de `in` × s) ; un front montant de `reset` la remet à zéro.
/// Persistante : le cumul est rendu au chargement suivant, la durée de l'arrêt n'est pas
/// intégrée ; instantané toutes les minutes (voir `INSTANTANE_MS`). `in` inconnu : 0.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "misc"]
pub struct IntegratorP {
    #[input(name = "in", kind = "Number")]
    pub input: InputImpl,
    #[input(kind = "Bool")]
    pub reset: InputImpl,
    #[output(kind = "Number")]
    pub out: OutputImpl,
    cumul: f64,
    dernier_ms: u64,
    instantane_ms: u64,
    prev_reset: Option<bool>,
    restaure: bool,
}

impl Block for IntegratorP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(EtatBloc::Integrale { cumul, prev_reset }) = lire_etat(self.id()) {
                self.cumul = cumul;
                self.prev_reset = prev_reset;
            }
            self.out.set(self.cumul.into());
        }
        self.wait_on_inputs(scrutation(SCRUTATION)).await;
        let maintenant = maintenant_ms();
        let v = nombre(self.input.value()).unwrap_or(0.0);
        let reset = booleen(self.reset.value());
        let remise = self.prev_reset == Some(false) && reset == Some(true);
        self.prev_reset = reset.or(self.prev_reset);
        if remise {
            self.cumul = 0.0;
        } else if self.dernier_ms > 0 {
            self.cumul += v * maintenant.saturating_sub(self.dernier_ms) as f64 / 1000.0;
        }
        self.dernier_ms = maintenant;
        self.out.set(self.cumul.into());
        let e = EtatBloc::Integrale { cumul: self.cumul, prev_reset: self.prev_reset };
        verrou(etats()).insert(*self.id(), e);
        if remise || maintenant.saturating_sub(self.instantane_ms) >= INSTANTANE_MS.load(Ordering::Relaxed) {
            self.instantane_ms = maintenant;
            verrou(a_enregistrer()).insert(*self.id());
        }
    }
}

/// Hystérésis : `out` passe à vrai quand `in` ≥ `high`, à faux quand `in` ≤ `low`, et garde
/// sa valeur entre les deux. Persistante : la sortie est rendue dès le chargement ; une entrée
/// inconnue ne la change pas.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "control"]
pub struct DeadbandP {
    #[input(name = "in", kind = "Number")]
    pub input: InputImpl,
    #[input(kind = "Number")]
    pub high: InputImpl,
    #[input(kind = "Number")]
    pub low: InputImpl,
    #[output(kind = "Bool")]
    pub out: OutputImpl,
    sortie: Option<bool>,
    restaure: bool,
}

impl Block for DeadbandP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(EtatBloc::Bande { sortie }) = lire_etat(self.id()) {
                self.sortie = Some(sortie);
                self.out.set(sortie.into());
            }
        }
        self.wait_on_inputs(scrutation(SCRUTATION)).await;
        let (Some(x), Some(haut), Some(bas)) = (nombre(self.input.value()), nombre(self.high.value()), nombre(self.low.value())) else {
            return;
        };
        let sortie = if x >= haut {
            true
        } else if x <= bas {
            false
        } else {
            self.sortie.unwrap_or(false)
        };
        self.sortie = Some(sortie);
        self.out.set(sortie.into());
        ecrire_etat(self.id(), EtatBloc::Bande { sortie });
    }
}

/// Verrou marche/arrêt : `set` vrai → vrai, sinon `reset` vrai → faux, sinon la sortie est
/// gardée. Persistant : la sortie est rendue dès le chargement ; une entrée inconnue ne la
/// change pas.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "logic"]
pub struct FlipFlopP {
    #[input(kind = "Bool")]
    pub set: InputImpl,
    #[input(kind = "Bool")]
    pub reset: InputImpl,
    #[output(kind = "Bool")]
    pub out: OutputImpl,
    sortie: Option<bool>,
    restaure: bool,
}

impl Block for FlipFlopP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(EtatBloc::Bascule { sortie }) = lire_etat(self.id()) {
                self.sortie = Some(sortie);
                self.out.set(sortie.into());
            }
        }
        self.wait_on_inputs(scrutation(SCRUTATION)).await;
        let suivant = match (booleen(self.set.value()), booleen(self.reset.value())) {
            (Some(true), _) => Some(true),
            (_, Some(true)) => Some(false),
            (Some(false), Some(false)) => Some(self.sortie.unwrap_or(false)),
            _ => self.sortie,
        };
        if let Some(sortie) = suivant {
            self.sortie = Some(sortie);
            self.out.set(sortie.into());
            ecrire_etat(self.id(), EtatBloc::Bascule { sortie });
        }
    }
}

// ── Affichage et commandes (catégorie « ui » de l'éditeur) ─────────────────────────────

/// Blocs d'affichage : entrée `in` (et `in1`…`in3` pour `MultiChart`), recopiée sur `out`,
/// sans autre effet. L'éditeur montre la valeur de l'entrée lue dans le programme en service ; le
/// réglage de l'affichage (unité, bornes, couleur) est dans `editor.widget.config` du bloc,
/// hors empreinte. `Chart` et `MultiChart` gardent en plus 24 h de points en mémoire
/// (`courbe`, `GET …/courbes/{bloc}`).
pub const AFFICHAGES: &[&str] = &["Display", "Label", "Led", "Gauge", "Bar", "Chart", "MultiChart"];

/// Blocs de commande : sortie `out` = la consigne donnée dans l'éditeur
/// (`PUT …/consignes/{bloc}`), gardée comme l'état d'un bloc à mémoire (reprise après un
/// redémarrage, même empreinte), sinon l'entrée `valeur` : la valeur enregistrée dans
/// `editor.widget.config.value`, posée par `preparer`. `Button` : impulsion d'une seconde.
pub const COMMANDES: &[&str] = &["Slider", "Input", "Checkbox", "Button", "ComboBox", "Table"];

/// Durée de l'impulsion d'un bloc `Button`.
const APPUI_MS: u64 = 1_000;

mod ui {
    use super::*;

    macro_rules! affichage {
        ($nom:ident) => {
            #[block]
            #[derive(BlockProps, Debug)]
            #[library = "santuario"]
            #[category = "ui"]
            pub struct $nom {
                #[input(name = "in", kind = "Null")]
                pub input: InputImpl,
                #[output(kind = "Null")]
                pub out: OutputImpl,
            }

            impl Block for $nom {
                async fn execute(&mut self) {
                    self.read_inputs_until_ready().await;
                    recopier(self.input.value(), &mut self.out);
                }
            }
        };
    }

    affichage!(Display);
    affichage!(Label);
    affichage!(Led);
    affichage!(Gauge);
    affichage!(Bar);

    /// Courbe : comme un affichage, et chaque valeur notée dans son historique (24 h).
    #[block]
    #[derive(BlockProps, Debug)]
    #[library = "santuario"]
    #[category = "ui"]
    pub struct Chart {
        #[input(name = "in", kind = "Null")]
        pub input: InputImpl,
        #[output(kind = "Null")]
        pub out: OutputImpl,
    }

    impl Block for Chart {
        async fn execute(&mut self) {
            self.read_inputs_until_ready().await;
            noter_courbe(self.id(), [nombre(self.input.value()), None, None, None], maintenant_ms());
            recopier(self.input.value(), &mut self.out);
        }
    }

    #[block]
    #[derive(BlockProps, Debug)]
    #[library = "santuario"]
    #[category = "ui"]
    pub struct MultiChart {
        #[input(name = "in", kind = "Null")]
        pub input: InputImpl,
        #[input(kind = "Null")]
        pub in1: InputImpl,
        #[input(kind = "Null")]
        pub in2: InputImpl,
        #[input(kind = "Null")]
        pub in3: InputImpl,
        #[output(kind = "Null")]
        pub out: OutputImpl,
    }

    impl Block for MultiChart {
        async fn execute(&mut self) {
            self.read_inputs_until_ready().await;
            let v = [self.input.value(), self.in1.value(), self.in2.value(), self.in3.value()].map(nombre);
            noter_courbe(self.id(), v, maintenant_ms());
            recopier(self.input.value(), &mut self.out);
        }
    }

    /// `out` = `in` (un bloc d'affichage se chaîne).
    fn recopier(v: Option<&Value>, out: &mut OutputImpl) {
        let v = v.cloned().unwrap_or(Value::Null);
        if out.value() != &v {
            out.set(v);
        }
    }

    macro_rules! commande {
        ($nom:ident, $genre:literal) => {
            #[block]
            #[derive(BlockProps, Debug)]
            #[library = "santuario"]
            #[category = "ui"]
            pub struct $nom {
                #[input(kind = "Null")]
                pub valeur: InputImpl,
                #[output(kind = $genre)]
                pub out: OutputImpl,
            }

            impl Block for $nom {
                async fn execute(&mut self) {
                    self.wait_on_inputs(scrutation(SCRUTATION)).await;
                    let v = match lire_etat(self.id()) {
                        Some(EtatBloc::Consigne { valeur }) => valeur_consigne(&valeur),
                        _ => self.valeur.value().cloned().unwrap_or(Value::Null),
                    };
                    if self.out.value() != &v {
                        self.out.set(v);
                    }
                }
            }
        };
    }

    commande!(Slider, "Number");
    commande!(Input, "Null");
    commande!(Checkbox, "Bool");
    commande!(ComboBox, "Str");
    commande!(Table, "Dict");

    #[block]
    #[derive(BlockProps, Debug)]
    #[library = "santuario"]
    #[category = "ui"]
    pub struct Button {
        #[output(kind = "Bool")]
        pub out: OutputImpl,
    }

    impl Block for Button {
        async fn execute(&mut self) {
            tokio::time::sleep(SCRUTATION / 2).await;
            let appuye = matches!(lire_etat(self.id()), Some(EtatBloc::Appui { jusqu_ms }) if maintenant_ms() < jusqu_ms);
            if self.out.value() != &Value::from(appuye) {
                self.out.set(appuye.into());
            }
        }
    }
}

/// Consigne JSON → valeur Logic-Mesh ; un objet devient un dictionnaire (bloc `Table`).
fn valeur_consigne(v: &Json) -> Value {
    match v {
        Json::Object(_) => serde_json::from_value::<Value>(v.clone()).unwrap_or(Value::Null),
        autre => vers_lm(autre),
    }
}

/// Valeur admise pour la consigne d'un bloc de commande (genre du bloc) ; message sinon.
pub fn verifier_consigne(nom: &str, v: &Json) -> Result<(), String> {
    let ok = match nom {
        "Slider" => v.is_number(),
        "Checkbox" | "Button" => v.is_boolean(),
        "ComboBox" => v.is_string(),
        "Input" => v.is_string() || v.is_number(),
        "Table" => v.as_object().is_some_and(|o| o.values().all(|x| x.is_string() || x.is_number() || x.is_boolean())),
        _ => return Err(format!("{nom} n'est pas un bloc de commande")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("valeur {v} non admise pour un bloc {nom}"))
    }
}

/// Consigne donnée dans l'éditeur au bloc de commande `bloc` (vérifiée par l'appelant) ;
/// `Button` : appui (impulsion de `APPUI_MS`).
pub fn ecrire_consigne(bloc: &Uuid, nom: &str, valeur: Json) {
    if nom == "Button" {
        ecrire_etat(bloc, EtatBloc::Appui { jusqu_ms: maintenant_ms() + APPUI_MS });
    } else {
        ecrire_etat(bloc, EtatBloc::Consigne { valeur });
    }
}

/// Comparaison à trois états : `None` (sortie inconnue) tant qu'une entrée est inconnue ou
/// que les deux ne sont pas comparables (nombres et booléens entre eux, textes entre eux).
fn comparer(a: Option<&Value>, b: Option<&Value>, nom: &str) -> Option<bool> {
    let ordre = match (a?, b?) {
        (Value::Str(x), Value::Str(y)) => x.as_str().cmp(y.as_str()),
        (x, y) => nombre(Some(x))?.partial_cmp(&nombre(Some(y))?)?,
    };
    Some(match nom {
        "GreaterThan" => ordre.is_gt(),
        "GreaterThanEq" => ordre.is_ge(),
        "LessThan" => ordre.is_lt(),
        "LessThanEq" => ordre.is_le(),
        "Equal" => ordre.is_eq(),
        _ => ordre.is_ne(),
    })
}

/// Comparaisons de la bibliothèque `santuario`, mêmes noms et mêmes broches que celles de
/// `core` (`in1`, `in2` → `out`), qu'elles remplacent au chargement : la sortie reste
/// inconnue tant qu'une entrée est inconnue. Les blocs d'origine rendent alors vrai pour
/// `>`, `>=` et `!=` (`Some(Null) > None` dans leur comparaison), ce qui déclencherait une
/// action sur une donnée absente.
mod comparaisons {
    use super::*;

    macro_rules! comparaison {
        ($nom:ident) => {
            #[block]
            #[derive(BlockProps, Debug)]
            #[library = "santuario"]
            #[category = "logic"]
            pub struct $nom {
                #[input(name = "in1", kind = "Null")]
                pub input1: InputImpl,
                #[input(name = "in2", kind = "Null")]
                pub input2: InputImpl,
                #[output(kind = "Bool")]
                pub out: OutputImpl,
            }

            impl Block for $nom {
                async fn execute(&mut self) {
                    self.read_inputs_until_ready().await;
                    let r = comparer(self.input1.value(), self.input2.value(), stringify!($nom));
                    self.out.set(r.map_or(Value::Null, Value::from));
                }
            }
        };
    }

    comparaison!(GreaterThan);
    comparaison!(GreaterThanEq);
    comparaison!(LessThan);
    comparaison!(LessThanEq);
    comparaison!(Equal);
    comparaison!(NotEqual);
}

/// Liste `a, b, c` d'une broche texte.
fn liste(v: Option<&Value>) -> Vec<String> {
    chaine(v).map(|s| liste_texte(&s)).unwrap_or_default()
}

fn liste_texte(s: &str) -> Vec<String> {
    s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()
}

/// Valeur JSON → valeur Logic-Mesh ; tableaux et objets en texte JSON.
fn vers_lm(v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::Bool(b) => (*b).into(),
        Json::Number(n) => n.as_f64().map_or(Value::Null, Value::from),
        Json::String(s) => Value::from(s.as_str()),
        autre => Value::from(autre.to_string()),
    }
}

/// Valeur au chemin pointé (`a.b.0.c` : clés d'objet ou rangs de tableau).
fn lire_chemin<'a>(v: &'a Json, chemin: &str) -> Option<&'a Json> {
    chemin.split('.').try_fold(v, |v, k| match v {
        Json::Array(a) => k.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => v.get(k),
    })
}

/// Pose une valeur au chemin pointé, en créant les objets intermédiaires.
fn poser(v: &mut Json, chemin: &str, valeur: Json) {
    let mut cur = v;
    let parties: Vec<&str> = chemin.split('.').collect();
    for (i, k) in parties.iter().enumerate() {
        if !cur.is_object() {
            *cur = json!({});
        }
        let o = cur.as_object_mut().expect("objet");
        if i + 1 == parties.len() {
            o.insert((*k).to_string(), valeur);
            return;
        }
        cur = o.entry((*k).to_string()).or_insert_with(|| json!({}));
    }
}

/// Contexte sans ce qui change à chaque seconde (heure exacte, âge des mesures) : clé de
/// réévaluation d'une table.
fn cle_stable(ctx: &Json) -> String {
    let mut c = ctx.clone();
    if let Some(m) = c.get_mut("maintenant").and_then(Json::as_object_mut) {
        m.remove("ts");
        m.remove("iso");
    }
    if let Some(objets) = c.get_mut("objets").and_then(Json::as_object_mut) {
        for o in objets.values_mut().filter_map(Json::as_object_mut) {
            o.remove("age_s");
        }
    }
    c.to_string()
}

/// Trace ZEN réduite aux nœuds : nom, ordre, durée, données de trace (règle retenue d'une
/// table…), sans leurs entrées et sorties complètes.
fn compacter(trace: Json) -> Json {
    let mut noeuds: Vec<Json> = trace
        .as_object()
        .map(|g| {
            g.values()
                .map(|n| {
                    json!({
                        "nom": n.get("name"), "ordre": n.get("order"),
                        "duree": n.get("performance"), "donnees": n.get("traceData"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    noeuds.sort_by_key(|n| n["ordre"].as_u64().unwrap_or(u64::MAX));
    Json::Array(noeuds)
}

fn table_du_bloc(id: &Uuid) -> Option<Arc<TableRef>> {
    verrou(tables()).get(id).cloned()
}

/// Un graphe JDM de home-rules évalué comme table. `table`, `version` : l'automatisme et sa
/// version (journal) ; `objets` : rôles donnés à la table comme `objets.<rôle>` (vue du
/// catalogue, comme pour un automatisme) ; `entrees` : chemins du contexte où poser
/// `in0`, `in1`… (une entrée inconnue suspend l'évaluation : `ok` faux) ; `contexte` : JSON
/// fusionné au premier niveau (constantes) ; `sorties` : chemins lus dans la sortie de la
/// table → `out0`… `out7` (tableaux et objets en texte JSON) ; `journal` : chemins de la
/// sortie dont le changement écrit une entrée au journal (vide : ceux de `sorties`), au
/// plus une par minute. `ok` : dernière évaluation réussie. Les effets des nœuds personnalisés de la table (actions, variables, minuteries)
/// sont ignorés : un programme agit par ses blocs `Action`.
#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "santuario"]
#[input(kind = "Null", count = 16)]
pub struct DecisionTable {
    #[input(kind = "Str")]
    pub table: InputImpl,
    #[input(kind = "Number")]
    pub version: InputImpl,
    #[input(kind = "Str")]
    pub objets: InputImpl,
    #[input(kind = "Str")]
    pub entrees: InputImpl,
    #[input(kind = "Str")]
    pub contexte: InputImpl,
    #[input(kind = "Str")]
    pub sorties: InputImpl,
    #[input(kind = "Str")]
    pub journal: InputImpl,
    #[output(kind = "Null")]
    pub out0: OutputImpl,
    #[output(kind = "Null")]
    pub out1: OutputImpl,
    #[output(kind = "Null")]
    pub out2: OutputImpl,
    #[output(kind = "Null")]
    pub out3: OutputImpl,
    #[output(kind = "Null")]
    pub out4: OutputImpl,
    #[output(kind = "Null")]
    pub out5: OutputImpl,
    #[output(kind = "Null")]
    pub out6: OutputImpl,
    #[output(kind = "Null")]
    pub out7: OutputImpl,
    #[output(kind = "Bool")]
    pub ok: OutputImpl,
    /// Évaluation demandée à `moteur-zen` et son contexte.
    en_cours: Option<(oneshot::Receiver<Result<Evaluation, String>>, Json)>,
    cle: String,
    derniere_ms: u64,
    /// Dernier résultat journalisé (valeurs des chemins de `journal`, ou erreur) et son heure.
    journalise: Option<Json>,
    journal_ms: u64,
}

/// Une évaluation de table s'écrit au journal quand son résumé a changé et que la dernière
/// entrée a au moins `JOURNAL_TABLE_MS` ; sinon le changement attend une évaluation suivante
/// (toutes les 10 s au plus tard).
fn a_journaliser(precedent: Option<&Json>, resume: &Json, dernier_ms: u64, maintenant_ms: u64) -> bool {
    match precedent {
        None => true,
        Some(p) => p != resume && maintenant_ms.saturating_sub(dernier_ms) >= JOURNAL_TABLE_MS,
    }
}

impl DecisionTable {
    fn sortie_mut(&mut self, i: usize) -> Option<&mut OutputImpl> {
        Some(match i {
            0 => &mut self.out0,
            1 => &mut self.out1,
            2 => &mut self.out2,
            3 => &mut self.out3,
            4 => &mut self.out4,
            5 => &mut self.out5,
            6 => &mut self.out6,
            7 => &mut self.out7,
            _ => return None,
        })
    }

    /// Contexte de la table ; `None` tant qu'une entrée déclarée est inconnue.
    fn construire(&self, t: &TableRef) -> Option<Json> {
        let maintenant_s = (maintenant_ms() / 1000) as i64;
        let mut objets = serde_json::Map::new();
        for paire in liste(self.objets.value()) {
            let (role, id) = paire.split_once('=').map_or((paire.as_str(), paire.as_str()), |(r, i)| (r.trim(), i.trim()));
            let vue = vue_catalogue(id, maintenant_s).unwrap_or_else(|| json!({"id": id, "disponible": false, "inconnu": true}));
            objets.insert(role.to_string(), vue);
        }
        let mut ctx = json!({
            "declencheur": {"type": "programme"},
            "maintenant": crate::runtime::maintenant_json(),
            "soleil": SOLEIL.read().unwrap_or_else(|e| e.into_inner()).clone(),
            "objets": objets,
            "variables": {},
            "maison": {},
            "automatisme": {"id": t.id, "nom": t.nom, "etat": t.etat},
        });
        if let Some(c) = chaine(self.contexte.value()).filter(|c| !c.trim().is_empty()) {
            let Ok(Json::Object(c)) = serde_json::from_str::<Json>(&c) else { return None };
            if let Some(o) = ctx.as_object_mut() {
                o.extend(c);
            }
        }
        for (i, chemin) in liste(self.entrees.value()).iter().enumerate().take(TABLE_ENTREES) {
            match self._inputs.get(i).and_then(|e| e.value()) {
                None | Some(Value::Null) => return None,
                Some(v) => poser(&mut ctx, chemin, vers_json(v)),
            }
        }
        Some(ctx)
    }

    /// Résultat d'une évaluation : sorties posées ; journal si le résumé a changé (au plus
    /// une entrée par minute).
    fn appliquer(&mut self, r: Result<Evaluation, String>, entree: Json) {
        let chemins = liste(self.sorties.value());
        let suivis = Some(liste(self.journal.value())).filter(|j| !j.is_empty()).unwrap_or_else(|| chemins.clone());
        let (resume, sortie, trace, duree_us, erreur) = match r {
            Ok(ev) => {
                for (i, c) in chemins.iter().enumerate().take(TABLE_SORTIES) {
                    let v = lire_chemin(&ev.sortie, c).cloned().unwrap_or(Json::Null);
                    if let Some(o) = self.sortie_mut(i) {
                        o.set(vers_lm(&v));
                    }
                }
                self.ok.set(true.into());
                let valeurs: Vec<Json> = suivis.iter().map(|c| lire_chemin(&ev.sortie, c).cloned().unwrap_or(Json::Null)).collect();
                (json!({"sorties": valeurs}), Some(ev.sortie), ev.trace.map(compacter), Some(ev.duree_us), None)
            }
            Err(e) => {
                self.ok.set(false.into());
                (json!({"erreur": e}), None, None, None, Some(e))
            }
        };
        let maintenant = maintenant_ms();
        if !ARME.load(Ordering::Relaxed) || !a_journaliser(self.journalise.as_ref(), &resume, self.journal_ms, maintenant) {
            return;
        }
        self.journalise = Some(resume);
        self.journal_ms = maintenant;
        let Some(programme) = verrou(proprietaires()).get(self.id()).cloned() else { return };
        let t = table_du_bloc(self.id());
        let declencheur = json!({
            "type": "table", "bloc": self.id().to_string(),
            "table": t.as_ref().map(|t| t.id.clone()), "version": t.as_ref().map(|t| t.version),
        });
        let m = Message::Table { id: programme.clone(), declencheur, entree, sortie, trace, duree_us, erreur };
        if let Err(e) = remettre(m) {
            tracing::debug!("programme {programme} : évaluation de table non journalisée ({e})");
        }
    }
}

impl Block for DecisionTable {
    async fn execute(&mut self) {
        let attente = if self.en_cours.is_some() { Duration::from_millis(20) } else { scrutation(SCRUTATION_ENTREE) };
        self.wait_on_inputs(attente).await;
        if let Some((rx, _)) = self.en_cours.as_mut() {
            let r = match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Closed) => Err("moteur ZEN arrêté".to_string()),
                Ok(r) => r,
            };
            if let Some((_, entree)) = self.en_cours.take() {
                self.appliquer(r, entree);
            }
        }
        if !verrou(prets()).contains(self.id()) {
            return;
        }
        let Some(t) = table_du_bloc(self.id()) else {
            self.ok.set(false.into());
            return;
        };
        let Some(ctx) = self.construire(&t) else {
            self.ok.set(false.into());
            return;
        };
        let cle = cle_stable(&ctx);
        let maintenant = maintenant_ms();
        let periode = if horloge_virtuelle() { PERIODE_TABLE_REJEU_MS } else { PERIODE_TABLE_MS };
        if cle == self.cle && maintenant.saturating_sub(self.derniere_ms) < periode {
            return;
        }
        let zen = verrou(&ZEN).clone();
        let Some(zen) = zen else {
            self.ok.set(false.into());
            return;
        };
        self.cle = cle;
        self.derniere_ms = maintenant;
        // Rejeu : sans trace (seul le journal du service s'en sert) ; réponse attendue sans
        // rendre la main, pour que l'horloge virtuelle n'avance pas pendant l'évaluation
        // (sinon l'heure des décisions dépendrait de la vitesse du Pi).
        match zen.demander(&format!("{}@v{}", t.id, t.version), t.empreinte, t.contenu.clone(), ctx.clone(), !horloge_virtuelle()) {
            Ok(mut rx) if horloge_virtuelle() => {
                let r = loop {
                    match rx.try_recv() {
                        Ok(r) => break r,
                        Err(TryRecvError::Closed) => break Err("moteur ZEN arrêté".to_string()),
                        Err(TryRecvError::Empty) => std::thread::yield_now(),
                    }
                };
                self.appliquer(r, ctx);
            }
            Ok(rx) => self.en_cours = Some((rx, ctx)),
            Err(e) => self.appliquer(Err(e), ctx),
        }
    }
}

pub(crate) fn enregistrer_blocs() -> Result<(), String> {
    static FAIT: OnceLock<Result<(), String>> = OnceLock::new();
    FAIT.get_or_init(|| {
        let e = |n: &str, r: Result<(), _>| r.map_err(|x| format!("bloc {n} : {x:?}"));
        e("Entree", registry::register::<Entree>())?;
        e("Plan", registry::register::<Plan>())?;
        e("Action", registry::register::<Action>())?;
        e("Declencheur", registry::register::<Declencheur>())?;
        e("Musique", registry::register::<Musique>())?;
        e("Notification", registry::register::<Notification>())?;
        e("Decision", registry::register::<Decision>())?;
        e("Publication", registry::register::<Publication>())?;
        e("OnDelayP", registry::register::<OnDelayP>())?;
        e("OffDelayP", registry::register::<OffDelayP>())?;
        e("OneShotP", registry::register::<OneShotP>())?;
        e("IntegratorP", registry::register::<IntegratorP>())?;
        e("DeadbandP", registry::register::<DeadbandP>())?;
        e("FlipFlopP", registry::register::<FlipFlopP>())?;
        e("GreaterThan", registry::register::<comparaisons::GreaterThan>())?;
        e("GreaterThanEq", registry::register::<comparaisons::GreaterThanEq>())?;
        e("LessThan", registry::register::<comparaisons::LessThan>())?;
        e("LessThanEq", registry::register::<comparaisons::LessThanEq>())?;
        e("Equal", registry::register::<comparaisons::Equal>())?;
        e("NotEqual", registry::register::<comparaisons::NotEqual>())?;
        e("DecisionTable", registry::register::<DecisionTable>())?;
        e("Display", registry::register::<ui::Display>())?;
        e("Label", registry::register::<ui::Label>())?;
        e("Led", registry::register::<ui::Led>())?;
        e("Gauge", registry::register::<ui::Gauge>())?;
        e("Bar", registry::register::<ui::Bar>())?;
        e("Chart", registry::register::<ui::Chart>())?;
        e("MultiChart", registry::register::<ui::MultiChart>())?;
        e("Slider", registry::register::<ui::Slider>())?;
        e("Input", registry::register::<ui::Input>())?;
        e("Checkbox", registry::register::<ui::Checkbox>())?;
        e("Button", registry::register::<ui::Button>())?;
        e("ComboBox", registry::register::<ui::ComboBox>())?;
        e("Table", registry::register::<ui::Table>())?;
        Ok(())
    })
    .clone()
}

/// Palette de l'éditeur graphique : les blocs admis dans un programme, sous la forme de
/// `listBlocks` de Logic-Mesh. Les comparaisons y sont celles de `core`, comme les
/// programmes les écrivent (la préparation les remplace par les nôtres, à trois états).
pub fn descripteurs_blocs() -> Result<Json, String> {
    enregistrer_blocs()?;
    let broches = |b: &[logic_mesh::base::block::BlockPin]| -> Vec<Json> {
        b.iter().map(|p| json!({"name": p.name, "kind": p.kind.to_string()})).collect()
    };
    let mut blocs: Vec<Json> = registry::list_registered_blocks()
        .into_iter()
        .filter(|d| {
            let (lib, nom) = (d.library.as_str(), d.name.as_str());
            admis(lib, nom) && !(lib == "santuario" && COMPARAISONS.contains(&nom))
        })
        .map(|d| {
            json!({
                "name": d.name, "dis": d.dis, "lib": d.library, "ver": d.ver, "category": d.category,
                "doc": d.doc, "implementation": d.implementation.to_string(),
                "inputs": broches(&d.inputs), "outputs": broches(&d.outputs),
                "runCondition": d.run_condition.map(|c| c.to_string()),
            })
        })
        .collect();
    blocs.sort_by_key(|b| (b["lib"].to_string(), b["category"].to_string(), b["name"].to_string()));
    Ok(Json::Array(blocs))
}

// ── Analyse et préparation ─────────────────────────────────────────────────────────────

fn nom_bloc(b: &Json, uuid: &str) -> String {
    let nom = b.get("name").and_then(Json::as_str).unwrap_or("?");
    match b.get("label").and_then(Json::as_str) {
        Some(l) => format!("{l} ({nom})"),
        None => format!("{nom} {uuid}"),
    }
}

/// Entrées sans lesquelles un bloc ne rend jamais de sortie définie : dans un programme actif,
/// chacune doit être reliée ou avoir une valeur fixe, sinon il est refusé à l'enregistrement
/// (un seuil vidé par erreur laisserait une comparaison muette, donc une commande qui ne part
/// jamais). Un brouillon en observation ou inactif s'enregistre ; son passage en actif est
/// refusé tant qu'il en manque une.
const ENTREES_REQUISES: &[(&str, &str, &[&str])] = &[
    ("core", "GreaterThan", &["in1", "in2"]),
    ("core", "GreaterThanEq", &["in1", "in2"]),
    ("core", "LessThan", &["in1", "in2"]),
    ("core", "LessThanEq", &["in1", "in2"]),
    ("core", "Equal", &["in1", "in2"]),
    ("core", "NotEqual", &["in1", "in2"]),
    ("core", "And", &["in1", "in2"]),
    ("core", "Or", &["in1", "in2"]),
    ("core", "Xor", &["in1", "in2"]),
    ("core", "Not", &["in"]),
    ("santuario", "OnDelayP", &["in", "delay"]),
    ("santuario", "OffDelayP", &["in", "delay"]),
    ("santuario", "OneShotP", &["in", "width"]),
    ("santuario", "DeadbandP", &["in", "high", "low"]),
    ("santuario", "Action", &["declencher"]),
    ("santuario", "Musique", &["declencher"]),
    ("santuario", "Notification", &["declencher", "message"]),
    ("santuario", "Decision", &["valeur"]),
    ("santuario", "Publication", &["valeur"]),
];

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
        if !admis(lib, nom) {
            return Err(format!("bloc « {} » : {lib}/{nom} non admis dans un programme", nom_bloc(b, k)));
        }
        let requises = ENTREES_REQUISES.iter().find(|(l, n, _)| *l == lib && *n == nom).map(|(_, _, r)| *r);
        if let (Etat::Actif, Some(requises)) = (meta.etat, requises) {
            for broche in requises {
                if entree_fixe(b, broche).is_none() && !cibles.iter().any(|(t, p)| t == k && p == broche) {
                    return Err(format!(
                        "bloc « {} » : entrée « {broche} » ni reliée ni fixée (sa sortie resterait inconnue)",
                        nom_bloc(b, k)
                    ));
                }
            }
        }
        if lib == "santuario" && matches!(nom, "Entree" | "Action" | "Musique") {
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
        if lib == "santuario" && nom == "Decision" {
            if cibles.iter().any(|(t, broche)| t == k && broche == "appareil") {
                return Err(format!("bloc « {} » : « appareil » doit être fixe, pas relié", nom_bloc(b, k)));
            }
            let a = entree_fixe(b, "appareil")
                .and_then(Json::as_str)
                .ok_or_else(|| format!("bloc « {} » : « appareil » absent", nom_bloc(b, k)))?;
            let id = meta.resoudre(a).ok_or_else(|| format!("bloc « {} » : rôle « {a} » non défini dans « objets »", nom_bloc(b, k)))?;
            if !id.chars().all(|c| c.is_ascii_alphanumeric() || ":_.-".contains(c)) {
                return Err(format!("bloc « {} » : appareil « {id} » : lettres, chiffres et « :_.- » seulement", nom_bloc(b, k)));
            }
        }
        if lib == "santuario" && nom == "Publication" {
            if cibles.iter().any(|(t, broche)| t == k && broche == "sujet") {
                return Err(format!("bloc « {} » : « sujet » doit être fixe, pas relié", nom_bloc(b, k)));
            }
            let s = entree_fixe(b, "sujet")
                .and_then(Json::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("bloc « {} » : « sujet » absent", nom_bloc(b, k)))?;
            if s.contains(['+', '#']) {
                return Err(format!("bloc « {} » : sujet « {s} » avec un joker", nom_bloc(b, k)));
            }
        }
        if lib == "santuario" && nom == "Plan" {
            if cibles.iter().any(|(t, broche)| t == k && broche == "appareil") {
                return Err(format!("bloc « {} » : « appareil » doit être fixe, pas relié", nom_bloc(b, k)));
            }
            let a = entree_fixe(b, "appareil")
                .and_then(Json::as_str)
                .filter(|a| !a.is_empty())
                .ok_or_else(|| format!("bloc « {} » : « appareil » absent", nom_bloc(b, k)))?;
            if !a.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)) {
                return Err(format!("bloc « {} » : appareil « {a} » : lettres, chiffres et « _.- » seulement", nom_bloc(b, k)));
            }
        }
        if lib == "santuario" && nom == "DecisionTable" {
            analyser_table(b, k, meta, &cibles)?;
        }
        if lib == "santuario" && COMMANDES.contains(&nom) {
            if cibles.iter().any(|(t, broche)| t == k && broche == "valeur") {
                return Err(format!("bloc « {} » : « valeur » vient de l'éditeur, pas d'un lien", nom_bloc(b, k)));
            }
            if let Some(v) = b.pointer("/editor/widget/config/value").filter(|v| !v.is_null() && *v != "") {
                if nom != "Button" {
                    verifier_consigne(nom, v).map_err(|e| format!("bloc « {} » : {e}", nom_bloc(b, k)))?;
                }
            }
        }
    }
    let ecoute = |b: &Json| b.get("name").and_then(Json::as_str) == Some("Declencheur");
    if meta.etat == Etat::Actif && !meta.declencheurs.is_empty() && !blocs.values().any(ecoute) {
        return Err("l'automatisme a des déclencheurs, mais le programme n'a pas de bloc « Déclencheur » pour les recevoir".into());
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

fn analyser_table(b: &Json, k: &str, meta: &Meta, cibles: &[(String, String)]) -> Result<(), String> {
    let n = nom_bloc(b, k);
    let relie = |broche: &str| cibles.iter().any(|(t, c)| t == k && c == broche);
    for broche in ["table", "version", "objets", "entrees", "contexte", "sorties", "journal"] {
        if relie(broche) {
            return Err(format!("bloc « {n} » : « {broche} » doit être fixe, pas relié"));
        }
    }
    let table = entree_fixe(b, "table").and_then(Json::as_str).unwrap_or("");
    if !crate::automatisme::id_valide(table) {
        return Err(format!("bloc « {n} » : « table » (identifiant d'un automatisme graphe) absent ou invalide"));
    }
    if !entree_fixe(b, "version").and_then(Json::as_f64).is_some_and(|v| v >= 1.0 && v.fract() == 0.0) {
        return Err(format!("bloc « {n} » : « version » (numéro de version de la table, voir ses versions) absente"));
    }
    let texte = |broche: &str| entree_fixe(b, broche).and_then(Json::as_str).unwrap_or("");
    for role in liste_texte(texte("objets")) {
        if meta.resoudre(&role).is_none() {
            return Err(format!("bloc « {n} » : rôle « {role} » de « objets » non défini dans « objets » de l'automatisme"));
        }
    }
    let chemin_valide = |c: &str| c.split('.').all(|p| !p.trim().is_empty());
    let entrees = liste_texte(texte("entrees"));
    if entrees.len() > TABLE_ENTREES || !entrees.iter().all(|c| chemin_valide(c)) {
        return Err(format!("bloc « {n} » : « entrees » : {TABLE_ENTREES} chemins au plus (a.b.c), séparés par des virgules"));
    }
    for (t, c) in cibles.iter().filter(|(t, _)| t == k) {
        if let Some(i) = c.strip_prefix("in").and_then(|i| i.parse::<usize>().ok()) {
            if i >= entrees.len() {
                return Err(format!("bloc « {n} » : in{i} est relié mais « entrees » ne lui donne pas de chemin ({t})"));
            }
        }
    }
    let sorties = liste_texte(texte("sorties"));
    if sorties.is_empty() || sorties.len() > TABLE_SORTIES || !sorties.iter().all(|c| chemin_valide(c)) {
        return Err(format!("bloc « {n} » : « sorties » : 1 à {TABLE_SORTIES} chemins (a.b.c), séparés par des virgules"));
    }
    if !liste_texte(texte("journal")).iter().all(|c| chemin_valide(c)) {
        return Err(format!("bloc « {n} » : « journal » : chemins (a.b.c) de la sortie de la table, séparés par des virgules"));
    }
    let c = texte("contexte");
    if !c.trim().is_empty() && !matches!(serde_json::from_str::<Json>(c), Ok(Json::Object(_))) {
        return Err(format!("bloc « {n} » : « contexte » doit être un objet JSON"));
    }
    Ok(())
}

/// Appareils dont un programme publie la décision (blocs `Decision`), rôles résolus.
pub fn appareils_decisions(p: &Json, meta: &Meta) -> Vec<String> {
    let mut v: Vec<String> = p
        .get("blocks")
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, b)| b.get("lib").and_then(Json::as_str) == Some("santuario") && b.get("name").and_then(Json::as_str) == Some("Decision"))
        .filter_map(|(_, b)| meta.resoudre(entree_fixe(b, "appareil")?.as_str()?))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Tables référencées par les blocs `DecisionTable` : (bloc, table, version).
pub fn references_tables(p: &Json) -> Vec<(Uuid, String, i64)> {
    p.get("blocks")
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, b)| b.get("lib").and_then(Json::as_str) == Some("santuario") && b.get("name").and_then(Json::as_str) == Some("DecisionTable"))
        .filter_map(|(k, b)| {
            Some((
                Uuid::parse_str(k).ok()?,
                entree_fixe(b, "table")?.as_str()?.to_string(),
                entree_fixe(b, "version")?.as_f64()? as i64,
            ))
        })
        .collect()
}

/// Programme prêt à charger : rôles des blocs `Entree` résolus en identifiants d'objets ;
/// entrées reliées vidées (leur valeur vient du lien, pas du fichier enregistré) ; rôles
/// des blocs `DecisionTable` associés à leurs objets.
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
            let nom = b.get("name").and_then(Json::as_str).unwrap_or("").to_string();
            if b.get("lib").and_then(Json::as_str) == Some("core") && COMPARAISONS.contains(&nom.as_str()) {
                b["lib"] = json!("santuario");
            }
            // Bloc de commande : valeur enregistrée dans l'éditeur, consigne de départ.
            if b.get("lib").and_then(Json::as_str) == Some("santuario") && COMMANDES.contains(&nom.as_str()) && nom != "Button" {
                if let Some(v) = b.pointer("/editor/widget/config/value").cloned().filter(|v| !v.is_null() && *v != "") {
                    b["inputs"]["valeur"] = json!({"value": v});
                }
            }
            let Some(entrees) = b.get_mut("inputs").and_then(Json::as_object_mut) else { continue };
            for (broche, v) in entrees.iter_mut() {
                if cibles.iter().any(|(t, c)| t == k && c == broche) {
                    v["value"] = Json::Null;
                }
            }
            if nom == "Decision" {
                if let Some(v) = entrees.get_mut("appareil").and_then(|o| o.get_mut("value")) {
                    if let Some(id) = v.as_str().and_then(|r| objets.get(r)) {
                        *v = json!(id);
                    }
                }
            }
            if nom == "Entree" {
                if let Some(v) = entrees.get_mut("objet").and_then(|o| o.get_mut("value")) {
                    if let Some(id) = v.as_str().and_then(|r| objets.get(r)) {
                        *v = json!(id);
                    }
                }
            }
            if nom == "DecisionTable" {
                // « clim, budget » → « clim=toshiba:Shorai-32,budget=toshiba:budget ».
                if let Some(v) = entrees.get_mut("objets").and_then(|o| o.get_mut("value")) {
                    if let Some(roles) = v.as_str().map(liste_texte) {
                        let paires: Vec<String> =
                            roles.iter().map(|r| format!("{r}={}", objets.get(r).map_or(r.as_str(), String::as_str))).collect();
                        *v = json!(paires.join(","));
                    }
                }
            }
        }
    }
    p
}

// ── Thread des programmes ──────────────────────────────────────────────────────────────

enum Tache {
    Charger {
        id: String,
        programme: Json,
        blocs: Vec<Uuid>,
        tables: Vec<(Uuid, Arc<TableRef>)>,
        etats: Vec<(Uuid, Json)>,
        reponse: oneshot::Sender<Result<(), String>>,
    },
    Arreter { id: String, reponse: oneshot::Sender<()> },
    Lire { id: String, reponse: oneshot::Sender<Result<Json, String>> },
}

pub(crate) struct Charge {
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
                        Tache::Charger { id, programme, blocs, tables, etats, reponse } => {
                            if let Some(c) = charges.remove(&id) {
                                arreter(c).await;
                            }
                            let r = charger(&id, programme, blocs, tables, etats).await.map(|c| {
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

    /// Charge (ou recharge) un programme préparé (voir `preparer`), avec les tables de ses
    /// blocs `DecisionTable` et l'état enregistré de ses blocs à mémoire (même empreinte).
    pub async fn charger(
        &self,
        id: &str,
        programme: Json,
        blocs: Vec<Uuid>,
        tables: Vec<(Uuid, Arc<TableRef>)>,
        etats: Vec<(Uuid, Json)>,
    ) -> Result<(), String> {
        let (reponse, rx) = oneshot::channel();
        self.tx
            .send(Tache::Charger { id: id.to_string(), programme, blocs, tables, etats, reponse })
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

pub(crate) async fn charger(
    id: &str,
    programme: Json,
    blocs: Vec<Uuid>,
    tables_du_programme: Vec<(Uuid, Arc<TableRef>)>,
    etats_enregistres: Vec<(Uuid, Json)>,
) -> Result<Charge, String> {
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
    verrou(tables()).extend(tables_du_programme);
    {
        let mut e = verrou(etats());
        for (b, v) in etats_enregistres.into_iter().filter(|(b, _)| blocs.contains(b)) {
            match serde_json::from_value::<EtatBloc>(v) {
                Ok(x) => {
                    e.insert(b, x);
                }
                Err(err) => tracing::warn!("programme {id} : état du bloc {b} écarté ({err})"),
            }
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
    verrou(prets()).extend(c.blocs.iter().copied());
    Ok(c)
}

/// Arrête le moteur d'un programme ; l'état de ses blocs est écarté.
pub(crate) async fn arreter(mut c: Charge) {
    let _ = c.client.shutdown().await;
    if tokio::time::timeout(Duration::from_secs(2), &mut c.fin).await.is_err() {
        c.fin.abort();
    }
    let mut p = verrou(proprietaires());
    let mut e = verrou(etats());
    let mut t = verrou(tables());
    let mut m = verrou(a_enregistrer());
    let mut r = verrou(prets());
    for b in &c.blocs {
        p.remove(b);
        e.remove(b);
        t.remove(b);
        m.remove(b);
        r.remove(b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn courbe_points_sur_changement_et_24_h() {
        let u = Uuid::new_v4();
        let t0 = 1_798_000_000_000u64;
        let v = |x: f64| [Some(x), None, None, None];
        noter_courbe(&u, v(1.0), t0);
        noter_courbe(&u, v(1.0), t0 + 60_000);
        assert_eq!(courbe(&u), vec![(t0, v(1.0))], "même valeur : pas de point");
        noter_courbe(&u, v(2.0), t0 + 61_000);
        noter_courbe(&u, v(3.0), t0 + 65_000);
        assert_eq!(courbe(&u), vec![(t0, v(1.0)), (t0 + 65_000, v(3.0))], "moins de 10 s : le dernier point est remplacé");
        noter_courbe(&u, v(4.0), t0 + 80_000);
        noter_courbe(&u, v(5.0), t0 + 24 * 3_600_000 + 70_000);
        assert_eq!(courbe(&u), vec![(t0 + 80_000, v(4.0)), (t0 + 24 * 3_600_000 + 70_000, v(5.0))], "plus de 24 h : retirés");
        assert!(courbe(&Uuid::new_v4()).is_empty());
    }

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
        p["blocks"][G]["name"] = json!("Request");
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

    /// Objet de test, noté dans la copie du catalogue.
    fn objet(id: &str, valeurs: Json) -> Objet {
        let o = Objet {
            id: id.into(),
            nom: id.into(),
            genre: "prise".into(),
            genres: vec!["prise".into()],
            source: "matter",
            disponible: true,
            valeurs: valeurs.as_object().cloned().unwrap_or_default(),
            maj_s: maintenant_ms() as i64 / 1000,
            vendor_id: None,
            product_id: None,
            autorise: None,
        };
        let mut vue = o.valeurs.clone();
        vue.insert("disponible".into(), json!(true));
        noter(&o, Json::Object(vue));
        o
    }

    /// Canal du service partagé par les tests qui lisent les messages des blocs (un seul
    /// branchement ; le verrou les fait passer l'un après l'autre).
    fn canal() -> &'static tokio::sync::Mutex<mpsc::Receiver<Message>> {
        static C: OnceLock<tokio::sync::Mutex<mpsc::Receiver<Message>>> = OnceLock::new();
        C.get_or_init(|| {
            let (tx, rx) = mpsc::channel(4096);
            brancher(tx);
            tokio::sync::Mutex::new(rx)
        })
    }

    /// Prochaine décision du programme `prog` : (appareil, valeur, raison, changée).
    async fn decision(rx: &mut mpsc::Receiver<Message>, prog: &str, delai: Duration) -> Option<(String, Json, Option<String>, bool)> {
        let fin = tokio::time::Instant::now() + delai;
        loop {
            match tokio::time::timeout_at(fin, rx.recv()).await {
                Ok(Some(Message::Decision { id, appareil, valeur, raison, change })) if id == prog => {
                    return Some((appareil, valeur, raison, change))
                }
                Ok(Some(_)) => continue,
                _ => return None,
            }
        }
    }

    /// Prochaine publication du programme `prog` : (sujet, document, changé).
    async fn publication(rx: &mut mpsc::Receiver<Message>, prog: &str, delai: Duration) -> Option<(String, Json, bool)> {
        let fin = tokio::time::Instant::now() + delai;
        loop {
            match tokio::time::timeout_at(fin, rx.recv()).await {
                Ok(Some(Message::Publication { id, sujet, valeur, change })) if id == prog => return Some((sujet, valeur, change)),
                Ok(Some(_)) => continue,
                _ => return None,
            }
        }
    }

    /// Prochaine notification de programme : (programme, message, déclencheur).
    async fn notification(rx: &mut mpsc::Receiver<Message>, delai: Duration) -> Option<(String, String, Json)> {
        let fin = tokio::time::Instant::now() + delai;
        loop {
            match tokio::time::timeout_at(fin, rx.recv()).await {
                Ok(Some(Message::Notification { id, message, declencheur })) => return Some((id, message, declencheur)),
                Ok(Some(_)) => continue,
                _ => return None,
            }
        }
    }

    /// Bloc `Notification` en service : une notification par front montant, message lu au
    /// front ; pas de deuxième avant `intervalle_min_s` ; dernier envoi enregistré.
    #[tokio::test]
    async fn notification_bout_a_bout() {
        fixer_demarrage_ms(0);
        armer();
        let mut rx = canal().lock().await;
        let m: Meta = serde_json::from_value(json!({"id": "notif-lm", "nom": "N", "objets": {"prise": "matter:93"}})).unwrap();
        let (e, g, n) = ("00000000-0000-4000-8a1c-000000000001", "00000000-0000-4000-8a1c-000000000002", "00000000-0000-4000-8a1c-000000000003");
        let lien = |k: u32, s: &str, sp: &str, t: &str, tp: &str| {
            let id = format!("00000000-0000-4000-9a1c-{k:012}");
            (id.clone(), json!({"id": id, "sourceBlockUuid": s, "targetBlockUuid": t, "sourceBlockPinName": sp, "targetBlockPinName": tp}))
        };
        let liens: serde_json::Map<String, Json> = [lien(1, e, "valeur", g, "in1"), lien(2, g, "out", n, "declencher")].into_iter().collect();
        let p = json!({"version": 1, "blocks": {
            e: {"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "prise"}, "cle": {"value": "power_w"}}},
            g: {"name": "GreaterThan", "lib": "core", "inputs": {"in2": {"value": 50}}},
            n: {"name": "Notification", "lib": "santuario", "inputs": {"message": {"value": "🧺 essai"}, "intervalle_min_s": {"value": 3600}}},
        }, "links": liens});
        let mut actif = m.clone();
        actif.etat = Etat::Actif;
        let mut sans_message = p.clone();
        sans_message["blocks"][n]["inputs"].as_object_mut().unwrap().remove("message");
        let err = analyser(&sans_message, &actif).unwrap_err();
        assert!(err.contains("message"), "{err}");
        objet("matter:93", json!({"on": true, "power_w": 0.4}));
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("notif-lm", preparer(&p, &m.objets), blocs, Vec::new(), Vec::new()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert!(notification(&mut rx, Duration::from_millis(100)).await.is_none(), "pas de front au chargement");
        objet("matter:93", json!({"on": true, "power_w": 180.0}));
        let (id, message, declencheur) = notification(&mut rx, Duration::from_secs(5)).await.expect("notification dans les 5 s");
        assert_eq!((id.as_str(), message.as_str(), declencheur["front"].as_str()), ("notif-lm", "🧺 essai", Some("montant")));
        // Retombée puis nouveau front dans l'intervalle : rien.
        objet("matter:93", json!({"on": true, "power_w": 0.4}));
        tokio::time::sleep(Duration::from_millis(1600)).await;
        objet("matter:93", json!({"on": true, "power_w": 200.0}));
        assert!(notification(&mut rx, Duration::from_secs(3)).await.is_none(), "intervalle d'une heure");
        let d = lm.lire("notif-lm").await.unwrap();
        assert_eq!(d["blocks"][n]["outputs"]["envois"]["value"], json!(1));
        assert!(matches!(lire_etat(&Uuid::parse_str(n).unwrap()), Some(EtatBloc::Notification { prev: Some(true), dernier_ms }) if dernier_ms > 0));
        lm.arreter("notif-lm").await;
    }

    /// Prochaine action de programme (les messages des tables, d'un autre test lancé en
    /// parallèle sur le même service, sont ignorés).
    async fn action(rx: &mut mpsc::Receiver<Message>, delai: Duration) -> Option<(String, Vec<Json>, Json)> {
        let fin = tokio::time::Instant::now() + delai;
        loop {
            match tokio::time::timeout_at(fin, rx.recv()).await {
                Ok(Some(Message::Programme { id, actions, declencheur })) => return Some((id, actions, declencheur)),
                Ok(Some(_)) => continue,
                _ => return None,
            }
        }
    }

    #[test]
    fn comparaisons_a_trois_etats() {
        let n = |x: f64| Value::from(x);
        assert_eq!(comparer(Some(&Value::Null), Some(&n(10.0)), "GreaterThan"), None, "entrée vidée au chargement");
        assert_eq!(comparer(None, Some(&n(10.0)), "GreaterThanEq"), None);
        assert_eq!(comparer(Some(&n(10.0)), None, "NotEqual"), None);
        assert_eq!(comparer(Some(&n(12.0)), Some(&n(10.0)), "GreaterThan"), Some(true));
        assert_eq!(comparer(Some(&n(10.0)), Some(&n(10.0)), "GreaterThanEq"), Some(true));
        assert_eq!(comparer(Some(&n(10.0)), Some(&n(10.0)), "LessThan"), Some(false));
        assert_eq!(comparer(Some(&true.into()), Some(&n(1.0)), "Equal"), Some(true));
        assert_eq!(comparer(Some(&Value::from("a")), Some(&Value::from("b")), "NotEqual"), Some(true));
        assert_eq!(comparer(Some(&Value::from("a")), Some(&n(1.0)), "Equal"), None, "texte et nombre");
        let p = preparer(&bouilloire(1), &meta().objets);
        assert_eq!(p["blocks"][G]["lib"], json!("santuario"), "comparaison remplacée");
    }

    #[test]
    fn front_d_action() {
        assert_eq!(front_action(Some(false), Some(true), false), (true, Some(true)));
        assert_eq!(front_action(None, Some(true), false), (false, Some(true)), "inconnu → vrai : pas un front");
        assert_eq!(front_action(Some(true), None, false), (false, Some(true)), "entrée inconnue : état gardé");
        assert_eq!(front_action(Some(true), Some(false), true), (true, Some(false)), "front descendant");
        assert_eq!(front_action(Some(true), Some(false), false), (false, Some(false)));
    }

    /// Programme à mémoire (phase 3) sur le rôle `m` : `w` > 1 000 pendant 4 s (`OnDelayP`),
    /// verrou mis par `s` (`FlipFlopP`), hystérésis 500/1 500 sur `w` (`DeadbandP`), intégrale
    /// de `w` (`IntegratorP`). `n` distingue les UUID. Rend aussi les UUID D, F, B, I.
    fn memoire(n: u32) -> (Json, [String; 4]) {
        let u = |k: u32| format!("00000000-0000-4000-8{n:03}-{k:012}");
        let (e1, g, d, e2, f, i, b) = (u(1), u(2), u(3), u(4), u(5), u(6), u(7));
        let l = |k: u32, s: &str, sp: &str, t: &str, tp: &str| {
            let id = format!("00000000-0000-4000-9{n:03}-{k:012}");
            (id.clone(), json!({"id": id, "sourceBlockUuid": s, "targetBlockUuid": t, "sourceBlockPinName": sp, "targetBlockPinName": tp}))
        };
        let liens: serde_json::Map<String, Json> = [
            l(1, &e1, "valeur", &g, "in1"),
            l(2, &g, "out", &d, "in"),
            l(3, &e2, "valeur", &f, "set"),
            l(4, &e1, "valeur", &i, "in"),
            l(5, &e1, "valeur", &b, "in"),
        ]
        .into_iter()
        .collect();
        let mut blocs = serde_json::Map::new();
        blocs.insert(e1.clone(), json!({"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "m"}, "cle": {"value": "w"}}}));
        blocs.insert(g.clone(), json!({"name": "GreaterThan", "lib": "core", "inputs": {"in2": {"value": 1000}}}));
        blocs.insert(d.clone(), json!({"name": "OnDelayP", "lib": "santuario", "inputs": {"delay": {"value": 4000}}}));
        blocs.insert(e2.clone(), json!({"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "m"}, "cle": {"value": "s"}}}));
        blocs.insert(f.clone(), json!({"name": "FlipFlopP", "lib": "santuario", "inputs": {}}));
        blocs.insert(i.clone(), json!({"name": "IntegratorP", "lib": "santuario", "inputs": {}}));
        blocs.insert(b.clone(), json!({"name": "DeadbandP", "lib": "santuario", "inputs": {"high": {"value": 1500}, "low": {"value": 500}}}));
        (json!({"version": 1, "blocks": blocs, "links": liens}), [d, f, b, i])
    }

    /// Minuteries dont la durée vient d'un lien encore inconnu (curseur pas encore lu) : le
    /// délai n'est jamais pris pour 0 ; le temps est compté dès le départ.
    #[tokio::test]
    async fn duree_inconnue_jamais_ecoulee() {
        objet("test:dur", json!({"w": 0.0}));
        let m: Meta = serde_json::from_value(json!({"id": "dur", "nom": "Durée", "objets": {"m": "test:dur"}})).unwrap();
        let u = |k: u32| format!("00000000-0000-4000-8500-{k:012}");
        let (e, g, dd, d, o) = (u(1), u(2), u(3), u(4), u(5));
        let l = |k: u32, s: &str, sp: &str, t: &str, tp: &str| {
            let id = format!("00000000-0000-4000-9500-{k:012}");
            (id.clone(), json!({"id": id, "sourceBlockUuid": s, "targetBlockUuid": t, "sourceBlockPinName": sp, "targetBlockPinName": tp}))
        };
        let liens: serde_json::Map<String, Json> = [
            l(1, &e, "valeur", &g, "in1"),
            l(2, &g, "out", &d, "in"),
            l(3, &g, "out", &o, "in"),
            l(4, &dd, "valeur", &d, "delay"),
            l(5, &dd, "valeur", &o, "width"),
        ]
        .into_iter()
        .collect();
        let mut blocs = serde_json::Map::new();
        blocs.insert(e.clone(), json!({"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "m"}, "cle": {"value": "w"}}}));
        blocs.insert(g.clone(), json!({"name": "GreaterThan", "lib": "core", "inputs": {"in2": {"value": 1000}}}));
        blocs.insert(dd.clone(), json!({"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "m"}, "cle": {"value": "d"}}}));
        blocs.insert(d.clone(), json!({"name": "OnDelayP", "lib": "santuario", "inputs": {}}));
        blocs.insert(o.clone(), json!({"name": "OneShotP", "lib": "santuario", "inputs": {}}));
        let p = json!({"version": 1, "blocks": blocs, "links": liens});
        let lm = MoteurLm::demarrer().unwrap();
        let sortie = |v: &Json, bloc: &str| v["blocks"][bloc]["outputs"]["out"]["value"].clone();
        lm.charger("dur", preparer(&p, &m.objets), analyser(&p, &m).unwrap(), Vec::new(), Vec::new()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(700)).await;
        objet("test:dur", json!({"w": 2000.0}));
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let v = lm.lire("dur").await.unwrap();
        assert_eq!(sortie(&v, &d), json!(false), "délai inconnu : pas écoulé");
        assert_eq!(sortie(&v, &o), json!(true), "largeur inconnue : impulsion maintenue");
        objet("test:dur", json!({"w": 2000.0, "d": 500.0}));
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let v = lm.lire("dur").await.unwrap();
        assert_eq!(sortie(&v, &d), json!(true), "délai connu, déjà écoulé depuis le départ");
        assert_eq!(sortie(&v, &o), json!(false), "impulsion finie");
        lm.arreter("dur").await;
    }

    /// Critère de la phase 3 : redémarrage pendant un délai et pendant un verrou → reprise à
    /// l'échéance prévue, verrou et hystérésis rendus, intégrale reprise sans la durée de
    /// l'arrêt ; comparé à un témoin chargé sans état.
    #[tokio::test]
    async fn reprise_apres_redemarrage() {
        fixer_instantane_ms(0);
        objet("test:p3", json!({"w": 2000.0, "s": 1}));
        let m: Meta = serde_json::from_value(json!({"id": "p3", "nom": "P3", "objets": {"m": "test:p3"}})).unwrap();
        let (p, [d, f, b, i]) = memoire(1);
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        let sortie = |v: &Json, bloc: &str| v["blocks"][bloc]["outputs"]["out"]["value"].clone();
        let t0 = tokio::time::Instant::now();
        lm.charger("p3", preparer(&p, &m.objets), blocs.clone(), Vec::new(), Vec::new()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1200)).await;
        objet("test:p3", json!({"w": 2000.0, "s": 0}));
        tokio::time::sleep_until(t0 + Duration::from_millis(2500)).await;
        let v = lm.lire("p3").await.unwrap();
        assert_eq!(sortie(&v, &d), json!(false), "délai de 4 s en cours");
        assert_eq!(sortie(&v, &f), json!(true), "verrou mis puis « set » retombé");
        assert_eq!(sortie(&v, &b), json!(true), "2 000 ≥ 1 500");
        let cumul_avant = sortie(&v, &i).as_f64().unwrap();
        assert!(cumul_avant > 3000.0, "intégrale avant l'arrêt : {cumul_avant}");

        // « Redémarrage » : état relevé comme à l'arrêt du service, programme arrêté, puis
        // rechargé avec cet état ; un témoin identique est chargé sans état.
        let etats: Vec<(Uuid, Json)> =
            etats_a_enregistrer(true).into_iter().filter(|(prog, _, _)| prog == "p3").map(|(_, b, e)| (b, e)).collect();
        assert_eq!(etats.len(), 4, "{etats:?}");
        lm.arreter("p3").await;
        objet("test:p3", json!({"w": 1200.0, "s": 0}));
        let reprise = tokio::time::Instant::now();
        lm.charger("p3", preparer(&p, &m.objets), blocs.clone(), Vec::new(), etats).await.unwrap();
        let (pt, [dt, ft, bt, it]) = memoire(2);
        let blocs_t = analyser(&pt, &m).unwrap();
        lm.charger("p3-temoin", preparer(&pt, &m.objets), blocs_t, Vec::new(), Vec::new()).await.unwrap();

        tokio::time::sleep_until(reprise + Duration::from_millis(800)).await;
        assert!(reprise + Duration::from_millis(800) < t0 + Duration::from_millis(3800), "essai trop lent pour conclure");
        let v = lm.lire("p3").await.unwrap();
        let w = lm.lire("p3-temoin").await.unwrap();
        assert_eq!(sortie(&v, &d), json!(false), "pas avant l'échéance d'origine (t0 + 4 s)");
        assert_eq!(sortie(&v, &f), json!(true), "verrou rendu");
        assert_ne!(sortie(&w, &ft), json!(true), "témoin : verrou perdu");
        assert_eq!(sortie(&v, &b), json!(true), "hystérésis rendue (1 200 dans la bande)");
        assert_eq!(sortie(&w, &bt), json!(false), "témoin : hystérésis repartie à faux");
        let cumul = sortie(&v, &i).as_f64().unwrap();
        let cumul_t = sortie(&w, &it).as_f64().unwrap();
        assert!(cumul > cumul_avant && cumul < cumul_avant + 2000.0, "intégrale reprise : {cumul_avant} → {cumul}");
        assert!(cumul_t < cumul_avant, "témoin : {cumul_t}");

        tokio::time::sleep_until(reprise + Duration::from_millis(2600)).await;
        let v = lm.lire("p3").await.unwrap();
        let w = lm.lire("p3-temoin").await.unwrap();
        assert_eq!(sortie(&v, &d), json!(true), "délai échu à l'échéance d'origine");
        assert_eq!(sortie(&w, &dt), json!(false), "témoin : délai reparti de zéro");
        lm.arreter("p3").await;
        lm.arreter("p3-temoin").await;
    }

    /// Donnée jamais reçue : la comparaison reste inconnue, le délai ne part pas (les blocs
    /// `core` rendaient vrai et le délai échouait sans aucune donnée).
    #[tokio::test]
    async fn donnee_absente_sans_action() {
        let m: Meta = serde_json::from_value(json!({"id": "absente", "nom": "A", "objets": {"prise": "test:jamais-recu"}})).unwrap();
        let mut p = bouilloire(200);
        let u = |k: u32| format!("00000000-0000-4000-8777-{k:012}");
        let texte = p.to_string().replace("00000000-0000-4000-8000-", "00000000-0000-4000-8777-").replace("00000000-0000-4000-9000-", "00000000-0000-4000-9777-");
        p = serde_json::from_str(&texte).unwrap();
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("absente", preparer(&p, &m.objets), blocs, Vec::new(), Vec::new()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let v = lm.lire("absente").await.unwrap();
        assert_eq!(v["blocks"][u(2)]["outputs"]["out"]["value"], Json::Null, "comparaison inconnue");
        assert_ne!(v["blocks"][u(3)]["outputs"]["out"]["value"], json!(true), "délai pas parti");
        assert!(!matches!(lire_etat(&Uuid::parse_str(&u(3)).unwrap()), Some(EtatBloc::Enclenchement { depuis_ms }) if depuis_ms > 0));
        lm.arreter("absente").await;
    }

    /// Bout à bout sur le thread `moteur-lm` : catalogue → programme → action remise au service.
    #[tokio::test]
    async fn bouilloire_bout_a_bout() {
        fixer_demarrage_ms(0);
        armer();
        let mut rx = canal().lock().await;
        objet("matter:23", json!({"on": true, "power_w": 2000.0}));
        let m = meta();
        let p = bouilloire(300);
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("bouilloire-lm", preparer(&p, &m.objets), blocs.clone(), Vec::new(), Vec::new()).await.unwrap();

        let (id, actions, declencheur) = action(&mut rx, Duration::from_secs(5)).await.expect("action dans les 5 s");
        assert_eq!(id, "bouilloire-lm");
        assert_eq!(actions, vec![json!({"objet": "prise", "action": "off", "valeur": null, "forcer": false})]);
        assert_eq!(declencheur["bloc"], json!(A));

        // Une seule action par front, puis plus rien tant que l'entrée ne repasse pas à faux.
        assert!(action(&mut rx, Duration::from_millis(1500)).await.is_none());

        let direct = lm.lire("bouilloire-lm").await.unwrap();
        assert_eq!(direct["blocks"][E]["outputs"]["valeur"]["value"], json!(2000));
        assert_eq!(direct["blocks"][A]["outputs"]["envois"]["value"], json!(1));

        // Puissance retombée puis remontée : nouveau front après le délai.
        objet("matter:23", json!({"on": true, "power_w": 5.0}));
        tokio::time::sleep(Duration::from_millis(1600)).await;
        objet("matter:23", json!({"on": true, "power_w": 1500.0}));
        assert!(action(&mut rx, Duration::from_secs(5)).await.is_some(), "deuxième action");

        // Autre programme avec les mêmes blocs : refusé.
        let e = lm.charger("copie", preparer(&p, &m.objets), blocs.clone(), Vec::new(), Vec::new()).await.unwrap_err();
        assert!(e.contains("déjà utilisé"), "{e}");

        lm.arreter("bouilloire-lm").await;
        assert!(lm.lire("bouilloire-lm").await.is_err());
        let p = verrou(proprietaires());
        assert!(blocs.iter().all(|b| !p.contains_key(b)));
    }

    #[test]
    fn decision_analyse_et_valeur() {
        let m: Meta =
            serde_json::from_value(json!({"id": "dec", "nom": "D", "etat": "actif", "objets": {"ce": "lg:chauffe-eau"}})).unwrap();
        let b = |entrees: Json| json!({"version": 1, "blocks": {D: {"name": "Decision", "lib": "santuario", "inputs": entrees}}, "links": {}});
        let ok = b(json!({"appareil": {"value": "ce"}, "valeur": {"value": "HEAT_PUMP"}}));
        assert_eq!(analyser(&ok, &m).unwrap().len(), 1);
        assert_eq!(appareils_decisions(&ok, &m), vec!["lg:chauffe-eau".to_string()]);
        assert_eq!(preparer(&ok, &m.objets)["blocks"][D]["inputs"]["appareil"]["value"], json!("lg:chauffe-eau"), "rôle résolu");
        assert!(analyser(&b(json!({"valeur": {"value": 1}})), &m).unwrap_err().contains("« appareil » absent"));
        assert!(analyser(&b(json!({"appareil": {"value": "clim"}, "valeur": {"value": 1}})), &m).unwrap_err().contains("rôle « clim »"));
        assert!(analyser(&b(json!({"appareil": {"value": "toshiba:Shorai 31"}, "valeur": {"value": 1}})), &m)
            .unwrap_err()
            .contains("lettres, chiffres"));
        assert!(analyser(&b(json!({"appareil": {"value": "ce"}})), &m).unwrap_err().contains("« valeur » ni reliée ni fixée"), "actif");
        let mut relie = b(json!({"appareil": {"value": "ce"}, "valeur": {"value": 1}}));
        relie["blocks"][G] = json!({"name": "Not", "lib": "core", "inputs": {"in": {"value": true}}});
        relie["links"] = Json::Object([lien(1, G, "out", D, "appareil")].into_iter().collect());
        assert!(analyser(&relie, &m).unwrap_err().contains("« appareil » doit être fixe"));
        assert_eq!(valeur_decision(&Value::from("{\"action\": \"on\", \"preset\": \"eco\"}")), json!({"action": "on", "preset": "eco"}));
        assert_eq!(valeur_decision(&Value::from("HEAT_PUMP")), json!("HEAT_PUMP"));
        assert_eq!(valeur_decision(&Value::from(2.0)), json!(2));
    }

    /// Décision remise au service : au chargement, à chaque changement, pas de répétition avant
    /// la période ; `valide` à faux : rien.
    #[tokio::test]
    async fn decision_publiee() {
        fixer_demarrage_ms(0);
        armer();
        let mut rx = canal().lock().await;
        objet("test:dec", json!({"mode": "HEAT_PUMP"}));
        let m: Meta =
            serde_json::from_value(json!({"id": "dec", "nom": "D", "objets": {"ce": "lg:chauffe-eau", "src": "test:dec"}})).unwrap();
        let u = |k: u32| format!("00000000-0000-4000-8555-{k:012}");
        let (e, d, o) = (u(1), u(2), u(3));
        let mut blocs = serde_json::Map::new();
        blocs.insert(e.clone(), json!({"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "src"}, "cle": {"value": "mode"}}}));
        blocs.insert(d.clone(), json!({"name": "Decision", "lib": "santuario", "inputs": {"appareil": {"value": "ce"}, "raison": {"value": "essai"}}}));
        blocs.insert(o.clone(), json!({"name": "Decision", "lib": "santuario", "inputs": {
            "appareil": {"value": "test:dec"}, "valeur": {"value": "{\"action\": \"on\"}"}, "valide": {"value": false}}}));
        let id = "00000000-0000-4000-9555-000000000001";
        let liens = json!({id: {"id": id, "sourceBlockUuid": e, "targetBlockUuid": d, "sourceBlockPinName": "texte", "targetBlockPinName": "valeur"}});
        let p = json!({"version": 1, "blocks": blocs, "links": liens});
        let uuids = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("dec", preparer(&p, &m.objets), uuids, Vec::new(), Vec::new()).await.unwrap();

        let (appareil, valeur, raison, change) = decision(&mut rx, "dec", Duration::from_secs(8)).await.expect("décision au chargement");
        assert_eq!((appareil.as_str(), valeur, raison.as_deref(), change), ("lg:chauffe-eau", json!("HEAT_PUMP"), Some("essai"), true));
        assert!(decision(&mut rx, "dec", Duration::from_millis(2500)).await.is_none(), "ni répétition avant la période, ni décision « valide » à faux");
        objet("test:dec", json!({"mode": "TURBO"}));
        let (_, valeur, _, change) = decision(&mut rx, "dec", Duration::from_secs(8)).await.expect("décision changée");
        assert_eq!((valeur, change), (json!("TURBO"), true));
        let direct = lm.lire("dec").await.unwrap();
        assert_eq!(direct["blocks"][&d]["outputs"]["publications"]["value"], json!(2));
        assert_eq!(direct["blocks"][&o]["outputs"]["publications"]["value"], json!(0));
        lm.arreter("dec").await;
    }

    #[test]
    fn publication_analyse() {
        let m: Meta = serde_json::from_value(json!({"id": "pub", "nom": "P", "etat": "actif", "objets": {}})).unwrap();
        let b = |entrees: Json| json!({"version": 1, "blocks": {D: {"name": "Publication", "lib": "santuario", "inputs": entrees}}, "links": {}});
        assert!(analyser(&b(json!({"sujet": {"value": "santuario/toshiba_rules/config"}, "valeur": {"value": "{}"}})), &m).is_ok());
        assert!(analyser(&b(json!({"valeur": {"value": "{}"}})), &m).unwrap_err().contains("« sujet » absent"));
        assert!(analyser(&b(json!({"sujet": {"value": "a/#"}, "valeur": {"value": "{}"}})), &m).unwrap_err().contains("joker"));
        assert!(analyser(&b(json!({"sujet": {"value": "a/b"}})), &m).unwrap_err().contains("« valeur » ni reliée ni fixée"));
        let mut relie = b(json!({"sujet": {"value": "a/b"}, "valeur": {"value": "{}"}}));
        relie["blocks"][G] = json!({"name": "Not", "lib": "core", "inputs": {"in": {"value": true}}});
        relie["links"] = Json::Object([lien(1, G, "out", D, "sujet")].into_iter().collect());
        assert!(analyser(&relie, &m).unwrap_err().contains("« sujet » doit être fixe"));
    }

    /// Document remis au service : au chargement, au changement ; pas de répétition avant la
    /// période ; texte qui n'est pas un objet JSON, `valide` à faux : rien.
    #[tokio::test]
    async fn publication_remise() {
        fixer_demarrage_ms(0);
        armer();
        let mut rx = canal().lock().await;
        let m: Meta = serde_json::from_value(json!({"id": "pub", "nom": "P", "objets": {"src": "test:pub"}})).unwrap();
        let u = |k: u32| format!("00000000-0000-4000-8556-{k:012}");
        let (e, p, x, o) = (u(1), u(3), u(4), u(5));
        let mut blocs = serde_json::Map::new();
        blocs.insert(e.clone(), json!({"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "src"}, "cle": {"value": "budget"}}}));
        blocs.insert(p.clone(), json!({"name": "Publication", "lib": "santuario", "inputs": {"sujet": {"value": "essai/config"}}}));
        blocs.insert(x.clone(), json!({"name": "Publication", "lib": "santuario", "inputs": {"sujet": {"value": "essai/texte"}, "valeur": {"value": "pas un objet"}}}));
        blocs.insert(o.clone(), json!({"name": "Publication", "lib": "santuario", "inputs": {
            "sujet": {"value": "essai/faux"}, "valeur": {"value": "{\"a\": 1}"}, "valide": {"value": false}}}));
        let lien = |k: u32, s: &str, sp: &str, t: &str, tp: &str| {
            let id = format!("00000000-0000-4000-9556-{k:012}");
            (id.clone(), json!({"id": id, "sourceBlockUuid": s, "targetBlockUuid": t, "sourceBlockPinName": sp, "targetBlockPinName": tp}))
        };
        let liens: serde_json::Map<String, Json> = [lien(1, &e, "texte", &p, "valeur")].into_iter().collect();
        let prog = json!({"version": 1, "blocks": blocs, "links": liens});
        let uuids = analyser(&prog, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        objet("test:pub", json!({"budget": "{\"budget_w\": 900}"}));
        lm.charger("pub", preparer(&prog, &m.objets), uuids, Vec::new(), Vec::new()).await.unwrap();
        let (sujet, valeur, change) = publication(&mut rx, "pub", Duration::from_secs(8)).await.expect("document au chargement");
        assert_eq!((sujet.as_str(), valeur, change), ("essai/config", json!({"budget_w": 900}), true));
        assert!(publication(&mut rx, "pub", Duration::from_millis(2500)).await.is_none(), "ni répétition, ni texte, ni « valide » à faux");
        objet("test:pub", json!({"budget": "{\"budget_w\": 1000}"}));
        let (_, valeur, change) = publication(&mut rx, "pub", Duration::from_secs(8)).await.expect("document changé");
        assert_eq!((valeur, change), (json!({"budget_w": 1000}), true));
        let direct = lm.lire("pub").await.unwrap();
        assert_eq!(direct["blocks"][&p]["outputs"]["publications"]["value"], json!(2));
        assert_eq!(direct["blocks"][&x]["outputs"]["publications"]["value"], json!(0));
        assert_eq!(direct["blocks"][&o]["outputs"]["publications"]["value"], json!(0));
        lm.arreter("pub").await;
    }

    /// L'exemple livré des réglages Toshiba : curseurs, listes et créneaux de la table → la
    /// configuration en service le 26/12/2026 (premier cas de test de la table), remise pour
    /// santuario/toshiba_rules/config ; budget hors plage : rien ; budget changé : remise.
    #[tokio::test]
    async fn exemple_toshiba_reglages() {
        fixer_demarrage_ms(0);
        armer();
        let zen = Moteur::demarrer().unwrap();
        brancher_zen(zen);
        let mut rx = canal().lock().await;
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples");
        let lire = |f: &str| -> Json { serde_json::from_slice(&std::fs::read(dossier.join(f)).unwrap()).unwrap() };
        let roles = json!({"s31": "test:reglage31", "s32": "test:reglage32", "s33": "test:reglage33", "maison": "test:mode-maison"});
        objet("test:mode-maison", json!({"mode": "present"}));
        let mut ft = lire("toshiba-reglages.json");
        let attendu = ft["santuario"]["tests"][0]["attendu"]["config"].clone();
        ft["santuario"]["objets"] = roles.clone();
        let a = crate::automatisme::analyser(ft).unwrap();
        let table = Arc::new(TableRef {
            id: a.meta.id.clone(), version: 1, nom: a.meta.nom.clone(), etat: a.meta.etat.nom().into(),
            contenu: Arc::new(a.contenu.clone()), empreinte: a.empreinte,
        });
        let mut f = lire("toshiba-reglages-programme.json");
        f["santuario"]["objets"] = roles;
        let m: Meta = serde_json::from_value(f["santuario"].clone()).unwrap();
        let mut p = f["programme"].take();
        let (mut dt, mut budget) = (String::new(), String::new());
        for (k, b) in p["blocks"].as_object_mut().unwrap() {
            match b["name"].as_str() {
                Some("DecisionTable") => dt = k.clone(),
                Some("Slider") if b["label"].as_str().is_some_and(|l| l.starts_with("Budget")) => budget = k.clone(),
                _ => {}
            }
        }
        assert!(!dt.is_empty() && !budget.is_empty(), "blocs de l'exemple");
        for u in ["31", "32", "33"] {
            objet(&format!("test:reglage{u}"), json!({"reglage": {"priority": 1, "slots": [], "mode": "auto", "suspended": null}}));
        }
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("toshiba-reglages-lm", preparer(&p, &m.objets), blocs, vec![(Uuid::parse_str(&dt).unwrap(), table)], Vec::new()).await.unwrap();
        let (sujet, valeur, change) = publication(&mut rx, "toshiba-reglages-lm", Duration::from_secs(10)).await.expect("configuration au chargement");
        assert_eq!((sujet.as_str(), change), ("santuario/toshiba_rules/config", true));
        assert!(crate::automatisme::egaux(&valeur, &attendu), "{valeur}");
        let curseur = Uuid::parse_str(&budget).unwrap();
        ecrire_consigne(&curseur, "Slider", json!(50));
        assert!(publication(&mut rx, "toshiba-reglages-lm", Duration::from_millis(4000)).await.is_none(), "budget hors plage : rien");
        let d = lm.lire("toshiba-reglages-lm").await.unwrap();
        assert_eq!(d["blocks"][&dt]["outputs"]["out1"]["value"], json!(false), "{d}");
        ecrire_consigne(&curseur, "Slider", json!(1000));
        let (_, valeur, change) = publication(&mut rx, "toshiba-reglages-lm", Duration::from_secs(8)).await.expect("budget changé");
        assert!(change && crate::automatisme::egaux(&valeur["budget_w"], &json!(1000)), "{valeur}");
        // La maison se vide : chauffage réduit, sans autre changement ; la cuisine reste arrêtée.
        objet("test:mode-maison", json!({"mode": "absent"}));
        let (_, valeur, change) = publication(&mut rx, "toshiba-reglages-lm", Duration::from_secs(10)).await.expect("maison vide");
        let bornes = |u: &str| (valeur["units"][u]["slots"][0]["temp_low"].as_f64(), valeur["units"][u]["slots"][0]["temp_high"].as_f64());
        assert!(change && bornes("Shorai-31") == (Some(12.0), Some(14.0)) && bornes("Shorai-32") == (Some(12.0), Some(14.0)), "{valeur}");
        assert_eq!(valeur["units"]["Shorai-33"]["slots"][0]["action"], json!("off"));
        lm.arreter("toshiba-reglages-lm").await;
    }

    /// Exemple `deye-reglages-programme` (phase 9.4) : curseur « Délai avant remise » à 60 s
    /// avant le chargement (consigne reprise) : la première publication porte 60 s, jamais
    /// les valeurs par défaut de la table (la table attend la fin du chargement, broches fixes
    /// écrites) ; coupure immédiate sous la coupure : rien (`valide` faux) ; retour à 45 s :
    /// remise, puis identiques aux réglages en service d'energy-manager.
    #[tokio::test]
    async fn exemple_deye_reglages() {
        fixer_demarrage_ms(0);
        armer();
        let zen = Moteur::demarrer().unwrap();
        brancher_zen(zen);
        let mut rx = canal().lock().await;
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples");
        let lire = |f: &str| -> Json { serde_json::from_slice(&std::fs::read(dossier.join(f)).unwrap()).unwrap() };
        let roles = json!({"deye": "test:deye", "onduleur": "test:onduleur", "shelly": "test:shelly"});
        let mut ft = lire("deye-reglages.json");
        let mut attendu = ft["santuario"]["tests"][0]["attendu"]["reglages"].clone();
        attendu["reenable_delay_secs"] = json!(60);
        ft["santuario"]["objets"] = json!({"deye": "test:deye"});
        let a = crate::automatisme::analyser(ft).unwrap();
        let table = Arc::new(TableRef {
            id: a.meta.id.clone(), version: 1, nom: a.meta.nom.clone(), etat: a.meta.etat.nom().into(),
            contenu: Arc::new(a.contenu.clone()), empreinte: a.empreinte,
        });
        let mut f = lire("deye-reglages-programme.json");
        f["santuario"]["objets"] = roles;
        let m: Meta = serde_json::from_value(f["santuario"].clone()).unwrap();
        let p = f["programme"].take();
        let (mut dt, mut immediate, mut remise) = (String::new(), String::new(), String::new());
        for (k, b) in p["blocks"].as_object().unwrap() {
            match (b["name"].as_str(), b["label"].as_str()) {
                (Some("DecisionTable"), _) => dt = k.clone(),
                (Some("Slider"), Some("Coupure immédiate à")) => immediate = k.clone(),
                (Some("Slider"), Some("Délai avant remise en marche")) => remise = k.clone(),
                _ => {}
            }
        }
        assert!(!dt.is_empty() && !immediate.is_empty() && !remise.is_empty(), "blocs de l'exemple");
        let (immediate, remise) = (Uuid::parse_str(&immediate).unwrap(), Uuid::parse_str(&remise).unwrap());
        objet("test:deye", json!({"regle": {"relais": "On", "frequence_haute": false, "coupure_immediate": false,
            "mppt_plein": false, "freq_perimee": false, "mppt_perime": false, "source_freq": "inverter_rs",
            "reglages": {"freq_high_hz": 51.0, "freq_hard_hz": 51.3, "cut_delay_secs": 3, "reenable_delay_secs": 45,
                "mppt_cut_enabled": false, "source": "energy-manager"}}}));
        let blocs = analyser(&p, &m).unwrap();
        ecrire_consigne(&remise, "Slider", json!(60));
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("deye-reglages-lm", preparer(&p, &m.objets), blocs, vec![(Uuid::parse_str(&dt).unwrap(), table)], Vec::new()).await.unwrap();
        let (sujet, valeur, change) = publication(&mut rx, "deye-reglages-lm", Duration::from_secs(10)).await.expect("réglages au chargement");
        assert_eq!((sujet.as_str(), change), ("santuario/em/deye/reglages", true));
        assert!(crate::automatisme::egaux(&valeur, &attendu), "première publication : {valeur}");
        let sortie = |d: &Json, o: &str| d["blocks"][&dt]["outputs"][o]["value"].clone();
        let d = lm.lire("deye-reglages-lm").await.unwrap();
        assert_eq!(sortie(&d, "out4"), json!("DEYE en marche ; fréquence sous le seuil de coupure"), "état d'energy-manager lu : {d}");
        assert_eq!(sortie(&d, "out2"), json!(false), "60 s au curseur, 45 s en service");
        ecrire_consigne(&immediate, "Slider", json!(50.9));
        assert!(publication(&mut rx, "deye-reglages-lm", Duration::from_millis(4000)).await.is_none(), "hors bornes : rien");
        let d = lm.lire("deye-reglages-lm").await.unwrap();
        assert_eq!(sortie(&d, "out1"), json!(false), "{d}");
        ecrire_consigne(&immediate, "Slider", json!(51.3));
        ecrire_consigne(&remise, "Slider", json!(45));
        let mut vu = None;
        for _ in 0..3 {
            match publication(&mut rx, "deye-reglages-lm", Duration::from_secs(8)).await {
                Some((_, v, c)) if v["reenable_delay_secs"] == json!(45) => {
                    vu = Some((v, c));
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }
        let (valeur, change) = vu.expect("délai de remise revenu à 45 s");
        assert!(change && crate::automatisme::egaux(&valeur["freq_hard_hz"], &json!(51.3)), "{valeur}");
        let mut identiques = false;
        for _ in 0..50 {
            if sortie(&lm.lire("deye-reglages-lm").await.unwrap(), "out2") == json!(true) {
                identiques = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(identiques, "réglages d'energy-manager identiques aux curseurs");
        lm.arreter("deye-reglages-lm").await;
    }

    /// Exemple `toshiba-budget-programme` (phase 9.2) : la table choisit l'unité à démarrer puis
    /// l'unité à délester à partir du statut d'energy-manager ; le bloc Décision les remet pour
    /// l'objet du rôle `budget`.
    #[tokio::test]
    async fn exemple_toshiba_budget() {
        fixer_demarrage_ms(0);
        armer();
        let zen = Moteur::demarrer().unwrap();
        brancher_zen(zen);
        let mut rx = canal().lock().await;
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples");
        let lire = |f: &str| -> Json { serde_json::from_slice(&std::fs::read(dossier.join(f)).unwrap()).unwrap() };
        let roles = json!({"budget": "test:budget"});
        let mut ft = lire("toshiba-budget.json");
        ft["santuario"]["objets"] = roles.clone();
        let a = crate::automatisme::analyser(ft).unwrap();
        let table = Arc::new(TableRef {
            id: a.meta.id.clone(), version: 1, nom: a.meta.nom.clone(), etat: a.meta.etat.nom().into(),
            contenu: Arc::new(a.contenu.clone()), empreinte: a.empreinte,
        });
        let mut f = lire("toshiba-budget-programme.json");
        f["santuario"]["objets"] = roles;
        let m: Meta = serde_json::from_value(f["santuario"].clone()).unwrap();
        let p = f["programme"].take();
        let dt = p["blocks"].as_object().unwrap().iter().find(|(_, b)| b["name"] == "DecisionTable").map(|(k, _)| k.clone()).unwrap();
        let unite = |nom: &str, etat: &str, prio: u8| json!({"nom": nom, "priorite": prio, "auto": true, "etat": etat});
        let statut = |unites: Json, moyenne: f64| json!({
            "budget_w": 900, "demarrage_sous_w": 750,
            "regle_budget": {"pilote": "energy-manager", "source": "energy-manager", "moyenne_w": moyenne, "donnees_ok": true,
                "stabilisation_s": 0, "unites": unites, "regle": {"delester": null, "demarrer": null, "attente": null}}});
        objet("test:budget", statut(json!([unite("Shorai-32", "attente", 1), unite("Shorai-31", "attente", 2)]), 13.0));
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("toshiba-budget-lm", preparer(&p, &m.objets), blocs, vec![(Uuid::parse_str(&dt).unwrap(), table)], Vec::new()).await.unwrap();
        let (appareil, valeur, raison, change) = decision(&mut rx, "toshiba-budget-lm", Duration::from_secs(10)).await.expect("décision au chargement");
        assert_eq!(appareil, "test:budget");
        assert!(change && crate::automatisme::egaux(&valeur, &json!({"delester": null, "demarrer": "Shorai-32"})), "{valeur}");
        assert_eq!(raison.as_deref(), Some("démarrer Shorai-32 (la plus prioritaire en attente)"));
        objet("test:budget", statut(json!([unite("Shorai-32", "marche", 1), unite("Shorai-31", "marche", 2)]), 1200.0));
        let mut vu = None;
        for _ in 0..3 {
            match decision(&mut rx, "toshiba-budget-lm", Duration::from_secs(8)).await {
                Some((_, v, r, _)) if v["delester"] == json!("Shorai-31") => {
                    vu = Some((v, r));
                    break;
                }
                Some(_) => continue,
                None => break,
            }
        }
        let (valeur, raison) = vu.expect("délestage décidé");
        assert!(crate::automatisme::egaux(&valeur, &json!({"delester": "Shorai-31", "demarrer": null})), "{valeur}");
        assert_eq!(raison.as_deref(), Some("budget dépassé : délester Shorai-31 (la moins prioritaire en marche)"));
        let d = lm.lire("toshiba-budget-lm").await.unwrap();
        assert_eq!(d["blocks"][&dt]["outputs"]["out5"]["value"], json!(true), "au-dessus du budget : {d}");
        lm.arreter("toshiba-budget-lm").await;
    }

    fn plan_essai(emis: i64, debut: i64, fin: i64, creneaux: Json) -> Json {
        json!({"schema": SCHEMA_PLAN, "appareil": "essai", "emis_ts": emis, "pas_s": 900, "debut_ts": debut, "fin_ts": fin, "creneaux": creneaux})
    }

    #[test]
    fn lecture_du_plan() {
        let h = |t: i64| format!("h{t}");
        let p = plan_essai(1000, 1000, 10_000, json!([
            {"debut_ts": 4000, "fin_ts": 5800, "puissance_w": 2000},
            {"debut_ts": 2000, "fin_ts": 2900, "puissance_w": 500},
        ]));
        let l = lire_plan(None, 1500, 3600, &h);
        assert_eq!((l.valide, l.marche, l.texte.as_str()), (false, false, "plan absent"));
        let l = lire_plan(Some(&json!({"schema": SCHEMA_PLAN})), 1500, 3600, &h);
        assert_eq!((l.valide, l.texte.as_str()), (false, "plan illisible"));
        // Entre deux créneaux (non triés dans le message) : prochain = le plus proche.
        let l = lire_plan(Some(&p), 1500, 3600, &h);
        assert_eq!(l, LecturePlan { valide: true, marche: false, puissance_w: 0.0, prochain_s: Some(500), age_s: Some(500), texte: "hors créneau, prochain à h2000".into() });
        // Début inclus, fin exclue.
        let l = lire_plan(Some(&p), 2000, 3600, &h);
        assert_eq!((l.marche, l.puissance_w, l.prochain_s, l.texte.as_str()), (true, 500.0, Some(0), "créneau h2000–h2900"));
        let l = lire_plan(Some(&p), 2900, 3600, &h);
        assert_eq!((l.marche, l.prochain_s), (false, Some(1100)));
        let l = lire_plan(Some(&p), 5799, 7200, &h);
        assert_eq!((l.marche, l.puissance_w), (true, 2000.0));
        let l = lire_plan(Some(&p), 6000, 7200, &h);
        assert_eq!((l.valide, l.marche, l.prochain_s, l.texte.as_str()), (true, false, None, "hors créneau, aucun autre prévu"));
        // Trop vieux, hors horizon : invalide, jamais en marche.
        let l = lire_plan(Some(&p), 4700, 3600, &h);
        assert_eq!((l.valide, l.marche, l.age_s, l.texte.as_str()), (false, false, Some(3700), "plan trop vieux"));
        let l = lire_plan(Some(&p), 999, 3600, &h);
        assert_eq!((l.valide, l.texte.as_str()), (false, "hors de l'horizon du plan"));
        let l = lire_plan(Some(&p), 10_000, 100_000, &h);
        assert_eq!((l.valide, l.texte.as_str()), (false, "hors de l'horizon du plan"));
    }

    #[test]
    fn analyse_plan() {
        let m = meta();
        let u = "00000000-0000-4000-8a1b-000000000001";
        let p = |entrees: Json| json!({"version": 1, "blocks": {u: {"name": "Plan", "lib": "santuario", "inputs": entrees}}, "links": {}});
        assert!(analyser(&p(json!({"appareil": {"value": "chauffe-eau"}})), &m).is_ok());
        let e = analyser(&p(json!({})), &m).unwrap_err();
        assert!(e.contains("« appareil » absent"), "{e}");
        let e = analyser(&p(json!({"appareil": {"value": "a/b"}})), &m).unwrap_err();
        assert!(e.contains("lettres, chiffres"), "{e}");
    }

    /// Bloc `Plan` en service : un créneau en cours → en marche ; plan effacé → invalide.
    #[tokio::test]
    async fn plan_dans_un_programme() {
        let m = meta();
        let b = "00000000-0000-4000-8a1a-000000000001";
        let p = json!({"version": 1, "blocks": {b: {"name": "Plan", "lib": "santuario", "inputs": {"appareil": {"value": "essai-plan"}}}}, "links": {}});
        let t = (maintenant_ms() / 1000) as i64;
        let plan = plan_essai(t - 60, t - 900, t + 3600, json!([{"debut_ts": t - 300, "fin_ts": t + 600, "puissance_w": 1800}]));
        noter_plan("essai-plan", plan.to_string().as_bytes());
        let uuids = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("plan-lm", preparer(&p, &m.objets), uuids, Vec::new(), Vec::new()).await.unwrap();
        let sortie = |d: &Json, k: &str| d["blocks"][b]["outputs"][k]["value"].clone();
        // Lecture espacée de plus d'une scrutation : chaque lecture passe par la boîte du bloc.
        let mut d = Json::Null;
        for _ in 0..6 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            d = lm.lire("plan-lm").await.unwrap();
            if sortie(&d, "valide") == json!(true) {
                break;
            }
        }
        assert_eq!((sortie(&d, "valide"), sortie(&d, "marche"), sortie(&d, "valeur"), sortie(&d, "prochain_s")), (json!(true), json!(true), json!(1800), json!(0)), "{d}");
        noter_plan("essai-plan", b"");
        for _ in 0..6 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            d = lm.lire("plan-lm").await.unwrap();
            if sortie(&d, "valide") == json!(false) {
                break;
            }
        }
        assert_eq!((sortie(&d, "valide"), sortie(&d, "marche"), sortie(&d, "texte")), (json!(false), json!(false), json!("plan absent")), "{d}");
        lm.arreter("plan-lm").await;
    }

    /// L'exemple livré du lave-linge : créneau qui s'ouvre, machine à l'arrêt → une
    /// notification avec le texte du plan ; cycle lancé → situation notée dans le créneau.
    #[tokio::test]
    async fn exemple_lave_linge_conseil() {
        fixer_demarrage_ms(0);
        armer();
        let zen = Moteur::demarrer().unwrap();
        brancher_zen(zen);
        let mut rx = canal().lock().await;
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples");
        let lire = |f: &str| -> Json { serde_json::from_slice(&std::fs::read(dossier.join(f)).unwrap()).unwrap() };
        let mut ft = lire("lave-linge-conseil.json");
        ft["santuario"]["objets"] = json!({"lave_linge": "matter:94"});
        let a = crate::automatisme::analyser(ft).unwrap();
        let table = Arc::new(TableRef {
            id: a.meta.id.clone(), version: 1, nom: a.meta.nom.clone(), etat: a.meta.etat.nom().into(),
            contenu: Arc::new(a.contenu.clone()), empreinte: a.empreinte,
        });
        let mut f = lire("lave-linge-programme.json");
        f["santuario"]["objets"] = json!({"lave_linge": "matter:94"});
        let m: Meta = serde_json::from_value(f["santuario"].clone()).unwrap();
        let mut p = f["programme"].take();
        let (mut plan, mut dt, mut depart) = (String::new(), String::new(), String::new());
        for (k, b) in p["blocks"].as_object_mut().unwrap() {
            match b["name"].as_str() {
                Some("Plan") => {
                    b["inputs"]["appareil"]["value"] = json!("essai-lave-linge");
                    plan = k.clone();
                }
                Some("DecisionTable") => {
                    b["inputs"]["version"]["value"] = json!(1);
                    dt = k.clone();
                }
                Some("Led") if b["label"] == "Départ conseillé maintenant" => depart = k.clone(),
                _ => {}
            }
        }
        assert!(!plan.is_empty() && !dt.is_empty() && !depart.is_empty(), "blocs de l'exemple");
        let t = (maintenant_ms() / 1000) as i64;
        noter_plan("essai-lave-linge", plan_essai(t - 60, t - 900, t + 86_400, json!([{"debut_ts": t + 3600, "fin_ts": t + 7200, "puissance_w": 1550}])).to_string().as_bytes());
        objet("matter:94", json!({"on": true, "power_w": 0.4}));
        let blocs = analyser(&p, &m).unwrap();
        let tables = vec![(Uuid::parse_str(&dt).unwrap(), table)];
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("lave-linge-lm", preparer(&p, &m.objets), blocs, tables, Vec::new()).await.unwrap();
        // Hors créneau : la table s'évalue, pas de notification.
        assert!(notification(&mut rx, Duration::from_millis(3000)).await.is_none(), "hors créneau");
        // Le créneau s'ouvre (nouveau plan) : une notification avec le texte du plan.
        noter_plan("essai-lave-linge", plan_essai(t - 30, t - 900, t + 86_400, json!([{"debut_ts": t - 60, "fin_ts": t + 900, "puissance_w": 1550}])).to_string().as_bytes());
        let (id, message, _) = notification(&mut rx, Duration::from_secs(8)).await.expect("notification à l'ouverture du créneau");
        let attendu = format!("🧺 Lave-linge : départ conseillé maintenant (créneau {}–{}).", heure_locale(t - 60), heure_locale(t + 900));
        assert_eq!((id.as_str(), message), ("lave-linge-lm", attendu));
        // Voyant « Départ conseillé maintenant » : créneau ouvert, machine à l'arrêt.
        let d = lm.lire("lave-linge-lm").await.unwrap();
        assert_eq!(d["blocks"][&depart]["outputs"]["out"]["value"], json!(true), "{d}");
        // Cycle lancé : situation notée dans le créneau, pas d'autre notification, voyant
        // éteint (le créneau reste ouvert).
        objet("matter:94", json!({"on": true, "power_w": 1550.0}));
        assert!(notification(&mut rx, Duration::from_millis(3000)).await.is_none(), "une seule notification");
        let d = lm.lire("lave-linge-lm").await.unwrap();
        assert_eq!(d["blocks"][&dt]["outputs"]["out2"]["value"], json!("cycle en cours, dans le créneau conseillé"), "{d}");
        assert_eq!(d["blocks"][&dt]["outputs"]["out1"]["value"], json!(""));
        assert_eq!(d["blocks"][&dt]["outputs"]["out0"]["value"], json!(true), "créneau ouvert");
        assert_eq!(d["blocks"][&depart]["outputs"]["out"]["value"], json!(false), "voyant pendant le cycle {d}");
        lm.arreter("lave-linge-lm").await;
        noter_plan("essai-lave-linge", b"");
    }

    /// L'exemple livré (A3 en blocs) : sous 1 300 W pas de coupure, au-dessus coupure puis
    /// impulsion de rallumage. Délais raccourcis ; lu par les sorties des blocs.
    #[tokio::test]
    async fn exemple_bouilloire_comme_a3() {
        fixer_demarrage_ms(0);
        armer();
        let mut f: Json = serde_json::from_str(include_str!("../exemples/bouilloire-programme.json")).unwrap();
        f["santuario"]["objets"] = json!({"bouilloire": "matter:91"});
        let m: Meta = serde_json::from_value(f["santuario"].clone()).unwrap();
        let mut p = f["programme"].take();
        let (mut delai, mut et, mut impulsion) = (String::new(), String::new(), String::new());
        for (k, b) in p["blocks"].as_object_mut().unwrap() {
            // Délai et attente viennent des curseurs (minutes × 60 000) : 1 s et 3 s pour l'essai.
            match (b["name"].as_str(), b["label"].as_str()) {
                (Some("Slider"), Some("Délai avant coupure")) => b["editor"]["widget"]["config"]["value"] = json!(1000.0 / 60_000.0),
                (Some("Slider"), Some("Attente avant rallumage")) => b["editor"]["widget"]["config"]["value"] = json!(0.05),
                (Some("OnDelayP"), _) => delai = k.clone(),
                (Some("OneShotP"), _) => impulsion = k.clone(),
                (Some("And"), _) => et = k.clone(),
                _ => {}
            }
        }
        assert!(!delai.is_empty() && !et.is_empty() && !impulsion.is_empty(), "blocs de l'exemple");
        objet("matter:91", json!({"on": true, "power_w": 1200.0}));
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("exemple-a3", preparer(&p, &m.objets), blocs, Vec::new(), Vec::new()).await.unwrap();
        let sortie = |d: &Json, k: &str| d["blocks"][k]["outputs"]["out"]["value"].clone();

        tokio::time::sleep(Duration::from_millis(2500)).await;
        let d = lm.lire("exemple-a3").await.unwrap();
        assert_eq!(sortie(&d, &delai), json!(true), "plus de 1 000 W depuis le délai");
        assert_eq!(sortie(&d, &et), json!(false), "1 200 W : pas de coupure");

        objet("matter:91", json!({"on": true, "power_w": 5.0}));
        tokio::time::sleep(Duration::from_millis(1600)).await;
        objet("matter:91", json!({"on": true, "power_w": 1500.0}));
        tokio::time::sleep(Duration::from_millis(3000)).await;
        let d = lm.lire("exemple-a3").await.unwrap();
        assert_eq!(sortie(&d, &et), json!(true), "1 500 W après le délai : coupure");
        assert_eq!(sortie(&d, &impulsion), json!(true), "impulsion de rallumage en cours");

        tokio::time::sleep(Duration::from_millis(4000)).await;
        let d = lm.lire("exemple-a3").await.unwrap();
        assert_eq!(sortie(&d, &impulsion), json!(false), "fin de l'impulsion : rallumage");
        lm.arreter("exemple-a3").await;
    }

    /// Modèle « présence → lampe » proposé à la création (exemples/modele-presence-lampe.json) :
    /// en plein jour la présence n'allume pas ; dans le noir elle allume une fois ; sans
    /// présence pendant le délai du curseur, la lampe est éteinte.
    #[tokio::test]
    async fn modele_presence_lampe() {
        /// Prochaine action du programme du test (les autres programmes sont ignorés).
        async fn suivante(rx: &mut mpsc::Receiver<Message>, delai: Duration) -> Option<(String, String)> {
            let fin = tokio::time::Instant::now() + delai;
            loop {
                let reste = fin.saturating_duration_since(tokio::time::Instant::now());
                match action(rx, reste).await {
                    Some((id, actions, _)) if id == "modele-presence" => {
                        let a = &actions[0];
                        return Some((a["objet"].as_str().unwrap_or("").into(), a["action"].as_str().unwrap_or("").into()));
                    }
                    Some(_) => continue,
                    None => return None,
                }
            }
        }
        fixer_demarrage_ms(0);
        armer();
        let mut rx = canal().lock().await;
        let mut f: Json = serde_json::from_str(include_str!("../exemples/modele-presence-lampe.json")).unwrap();
        f["santuario"]["objets"] = json!({"presence": "matter:94", "lampe": "matter:95"});
        let m: Meta = serde_json::from_value(f["santuario"].clone()).unwrap();
        let mut p = f["programme"].take();
        let mut trouve = false;
        for b in p["blocks"].as_object_mut().unwrap().values_mut() {
            if b["name"] == "Slider" && b["label"] == "Éteindre après" {
                b["editor"]["widget"]["config"]["value"] = json!(1500.0 / 60_000.0); // 1,5 s pour l'essai
                trouve = true;
            }
        }
        assert!(trouve, "curseur « Éteindre après » de l'exemple");
        objet("matter:94", json!({"occupied": false, "illuminance_lx": 200.0}));
        objet("matter:95", json!({"on": false}));
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("modele-presence", preparer(&p, &m.objets), blocs, Vec::new(), Vec::new()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(suivante(&mut rx, Duration::from_millis(100)).await, None, "rien au chargement");

        objet("matter:94", json!({"occupied": true, "illuminance_lx": 200.0}));
        assert_eq!(suivante(&mut rx, Duration::from_millis(2500)).await, None, "présence en plein jour : rien");

        objet("matter:94", json!({"occupied": false, "illuminance_lx": 200.0}));
        let off = || Some(("lampe".to_string(), "off".to_string()));
        assert_eq!(suivante(&mut rx, Duration::from_secs(6)).await, off(), "départ : extinction après le délai");

        objet("matter:94", json!({"occupied": true, "illuminance_lx": 5.0}));
        let on = Some(("lampe".to_string(), "on".to_string()));
        assert_eq!(suivante(&mut rx, Duration::from_secs(5)).await, on, "présence dans le noir : allumage");

        objet("matter:94", json!({"occupied": true, "illuminance_lx": 250.0}));
        objet("matter:95", json!({"on": true}));
        assert_eq!(suivante(&mut rx, Duration::from_millis(2500)).await, None, "lampe allumée, plus sombre : rien");

        objet("matter:94", json!({"occupied": false, "illuminance_lx": 250.0}));
        assert_eq!(suivante(&mut rx, Duration::from_secs(6)).await, off(), "départ : extinction");
        lm.arreter("modele-presence").await;
    }

    /// Modèles musicaux : muets au chargement ; un déclencheur ou le bouton de l'éditeur part
    /// une fois avec les réglages des curseurs ; la minuterie arrête à sa fin.
    #[tokio::test(flavor = "multi_thread")]
    async fn modeles_musique_en_service() {
        async fn suivante(rx: &mut mpsc::Receiver<Message>, prog: &str, duree: Duration) -> Option<Json> {
            let fin = tokio::time::Instant::now() + duree;
            loop {
                match tokio::time::timeout_at(fin, rx.recv()).await.ok()? {
                    Some(Message::Programme { id, actions, .. }) if id == prog => return Some(actions[0].clone()),
                    Some(_) => continue,
                    None => return None,
                }
            }
        }
        fixer_demarrage_ms(0);
        armer();
        let mut rx = canal().lock().await;
        let lm = MoteurLm::demarrer().unwrap();
        let charger = |texte: &str| {
            let f: Json = serde_json::from_str(texte).unwrap();
            let mut m: Meta = serde_json::from_value(f["santuario"].clone()).unwrap();
            m.objets.insert("enceinte".into(), "musique:essai".into());
            m.etat = Etat::Actif;
            (f["programme"].clone(), m)
        };
        objet("musique:essai", json!({"lecture": false, "volume": 5}));
        let (p, m) = charger(include_str!("../exemples/modele-musique-montee.json"));
        let blocs = analyser(&p, &m).unwrap();
        lm.charger("essai-montee", preparer(&p, &m.objets), blocs, Vec::new(), Vec::new()).await.unwrap();
        assert_eq!(suivante(&mut rx, "essai-montee", Duration::from_millis(2000)).await, None, "rien au chargement");
        declencher("autre-programme", json!({"type": "heure", "a": "07:00"}));
        declencher("essai-montee", json!({"type": "evenement", "objet": "bouton", "geste": "appui"}));
        let a = suivante(&mut rx, "essai-montee", Duration::from_secs(4)).await.expect("déclencheur");
        assert_eq!((a["action"].as_str(), a["valeur"].clone()), (Some("jouer"), json!({"liste": "mix", "volume": 8.0, "duree_min": 10.0})));
        tokio::time::sleep(Duration::from_millis(1500)).await;
        objet("musique:essai", json!({"lecture": true, "volume": 5}));
        tokio::time::sleep(Duration::from_millis(1500)).await;
        declencher("essai-montee", json!({"type": "heure", "a": "07:00"}));
        assert_eq!(suivante(&mut rx, "essai-montee", Duration::from_millis(2500)).await, None, "musique déjà en cours");
        lm.arreter("essai-montee").await;

        let (mut p, m) = charger(include_str!("../exemples/modele-musique-sommeil.json"));
        let mut bouton = None;
        for (k, b) in p["blocks"].as_object_mut().unwrap() {
            if b["label"] == "Arrêter après" {
                b["editor"]["widget"]["config"]["value"] = json!(1500.0 / 60_000.0); // 1,5 s pour l'essai
            }
            if b["name"] == "Button" {
                bouton = Uuid::parse_str(k).ok();
            }
        }
        let blocs = analyser(&p, &m).unwrap();
        lm.charger("essai-sommeil", preparer(&p, &m.objets), blocs, Vec::new(), Vec::new()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        ecrire_consigne(&bouton.unwrap(), "Button", json!(true));
        assert_eq!(suivante(&mut rx, "essai-sommeil", Duration::from_millis(1200)).await, None, "minuterie en cours");
        let a = suivante(&mut rx, "essai-sommeil", Duration::from_secs(5)).await.expect("fin de la minuterie");
        assert_eq!((a["action"].as_str(), a["valeur"]["duree_min"].clone()), (Some("arreter"), json!(5.0)));
        lm.arreter("essai-sommeil").await;
    }

    #[test]
    fn palette_de_l_editeur() {
        let p = descripteurs_blocs().unwrap();
        if let Ok(f) = std::env::var("PALETTE_JSON") {
            std::fs::write(f, serde_json::to_string_pretty(&p).unwrap()).unwrap();
        }
        let blocs = p.as_array().unwrap();
        let noms: Vec<(String, String)> =
            blocs.iter().map(|b| (b["lib"].as_str().unwrap().into(), b["name"].as_str().unwrap().into())).collect();
        let core: Vec<String> = registry::list_registered_blocks()
            .into_iter()
            .filter(|d| d.library == registry::CORE_LIB)
            .map(|d| d.name)
            .collect();
        assert_eq!(core.len(), 86, "bibliothèque d'origine de logic-mesh 2.1.1");
        let attendus: Vec<(String, String)> = core
            .iter()
            .filter(|n| !BLOCS_CORE_ECARTES.contains(&n.as_str()))
            .map(|n| ("core".to_string(), n.clone()))
            .chain(BLOCS_SANTUARIO.iter().chain(AFFICHAGES).chain(COMMANDES).map(|n| ("santuario".to_string(), n.to_string())))
            .collect();
        for a in &attendus {
            assert!(noms.contains(a), "bloc admis absent de la palette : {a:?}");
        }
        assert_eq!(noms.len(), attendus.len(), "aucun autre bloc : {noms:?}");
        for e in BLOCS_CORE_ECARTES {
            assert!(core.iter().any(|n| n == e), "bloc écarté inconnu de la bibliothèque : {e}");
            assert!(!noms.contains(&("core".to_string(), e.to_string())), "bloc écarté dans la palette : {e}");
        }
        for n in ["Pid", "Sequencer", "LeadLag", "Schedule", "Sun", "Enthalpy", "Concat", "Dict", "BitwiseAnd", "Ema"] {
            assert!(noms.contains(&("core".to_string(), n.to_string())), "{n} attendu dans la palette");
        }
        let gt: Vec<_> = noms.iter().filter(|(_, n)| n == "GreaterThan").collect();
        assert_eq!(gt, vec![&("core".to_string(), "GreaterThan".to_string())], "comparaison une seule fois, sous core");
        let table = blocs.iter().find(|b| b["name"] == "DecisionTable").unwrap();
        let entrees: Vec<&str> = table["inputs"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert!(entrees.contains(&"table") && entrees.contains(&"in15"), "{entrees:?}");
        let entree = blocs.iter().find(|b| b["name"] == "Entree").unwrap();
        assert_eq!(entree["outputs"][0]["kind"].as_str().map(str::is_empty), Some(false));
    }

    #[test]
    fn analyse_blocs_d_origine_et_ui() {
        let m = meta();
        let u = "00000000-0000-4000-8000-000000000081";
        let v = "00000000-0000-4000-8000-000000000082";
        let un = |nom: &str, lib: &str| json!({"version": 1, "blocks": {u: {"name": nom, "lib": lib}}, "links": {}});
        for (nom, lib) in [("Pid", "core"), ("Schedule", "core"), ("Display", "santuario"), ("Slider", "santuario"), ("Button", "santuario")] {
            assert!(analyser(&un(nom, lib), &m).is_ok(), "{lib}/{nom} admis");
        }
        for (nom, lib) in [("Request", "core"), ("ExternalOut", "core"), ("OnDelay", "core"), ("Pid", "santuario"), ("Display", "core")] {
            assert!(analyser(&un(nom, lib), &m).unwrap_err().contains("non admis"), "{lib}/{nom} refusé");
        }
        // Commande : valeur de l'éditeur, jamais par un lien ; genre vérifié.
        let (id, l) = lien(81, v, "out", u, "valeur");
        let relie = json!({"version": 1, "blocks": {u: {"name": "Slider", "lib": "santuario"}, v: {"name": "Add", "lib": "core"}},
                           "links": {id: l}});
        assert!(analyser(&relie, &m).unwrap_err().contains("pas d'un lien"));
        // Seuil d'une comparaison vidé : refusé dans un programme actif ; relié ou fixé :
        // accepté ; brouillon en observation : accepté.
        let mut actif = meta();
        actif.etat = Etat::Actif;
        let (id, l) = lien(83, v, "out", u, "in1");
        let seuil = |in2: Json| {
            json!({"version": 1, "blocks": {u: {"name": "GreaterThan", "lib": "core", "label": "Plus de 1000 W", "inputs": {"in2": in2}},
                   v: {"name": "Add", "lib": "core"}}, "links": {(id.clone()): l.clone()}})
        };
        let e = analyser(&seuil(json!({"value": null})), &actif).unwrap_err();
        assert!(e.contains("Plus de 1000 W") && e.contains("« in2 » ni reliée ni fixée"), "{e}");
        assert!(analyser(&seuil(json!({"value": null})), &m).is_ok());
        assert!(analyser(&seuil(json!({"value": 1000})), &actif).is_ok());
        let (id2, l2) = lien(84, v, "out", u, "in2");
        let deux = json!({"version": 1, "blocks": {u: {"name": "GreaterThan", "lib": "core"}, v: {"name": "Add", "lib": "core"}},
                          "links": {(id.clone()): l.clone(), id2: l2}});
        assert!(analyser(&deux, &actif).is_ok());
        let mal = json!({"version": 1, "blocks": {u: {"name": "Slider", "lib": "santuario",
                         "editor": {"widget": {"kind": "Slider", "config": {"value": "chaud"}}}}}, "links": {}});
        assert!(analyser(&mal, &m).unwrap_err().contains("non admise"));
        assert!(verifier_consigne("Table", &json!({"a": 1, "b": "x"})).is_ok());
        assert!(verifier_consigne("Table", &json!({"a": [1]})).is_err());
        assert!(verifier_consigne("Checkbox", &json!(1)).is_err());
        assert!(verifier_consigne("Display", &json!(1)).is_err());
    }

    /// Commandes en marche : valeur enregistrée au départ, consigne de l'éditeur ensuite,
    /// reprise comme un état ; impulsion du bouton ; dictionnaire de la table ; affichage.
    #[tokio::test]
    async fn commandes_et_affichages() {
        let m = meta();
        let (c, b, t, a, d) = (
            "00000000-0000-4000-8000-000000000091",
            "00000000-0000-4000-8000-000000000092",
            "00000000-0000-4000-8000-000000000093",
            "00000000-0000-4000-8000-000000000094",
            "00000000-0000-4000-8000-000000000095",
        );
        let (l1, j1) = lien(91, c, "out", a, "in1");
        let (l2, j2) = lien(92, a, "out", d, "in");
        let p = json!({"version": 1, "blocks": {
            c: {"name": "Slider", "lib": "santuario", "editor": {"widget": {"kind": "Slider", "config": {"value": 3, "min": 0, "max": 10}}}},
            b: {"name": "Button", "lib": "santuario"},
            t: {"name": "Table", "lib": "santuario", "editor": {"widget": {"kind": "Table", "config": {"value": {"seuil": 5}}}}},
            a: {"name": "Add", "lib": "core", "inputs": {"in2": {"value": 10}}},
            d: {"name": "Display", "lib": "santuario"},
        }, "links": {l1: j1, l2: j2}});
        let blocs = analyser(&p, &m).unwrap();
        let lm = MoteurLm::demarrer().unwrap();
        lm.charger("ui", preparer(&p, &m.objets), blocs.clone(), Vec::new(), Vec::new()).await.unwrap();
        let sortie = |v: &Json, bloc: &str| v["blocks"][bloc]["outputs"]["out"]["value"].clone();
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let v = lm.lire("ui").await.unwrap();
        assert_eq!(sortie(&v, c), json!(3), "valeur enregistrée");
        assert_eq!(sortie(&v, a), json!(13), "3 + 10");
        assert_eq!(v["blocks"][d]["inputs"]["in"]["value"], json!(13), "affichage : valeur reçue");
        assert_eq!(sortie(&v, b), json!(false));
        assert_eq!(sortie(&v, t), json!({"seuil": 5}), "dictionnaire");

        let uc = Uuid::parse_str(c).unwrap();
        ecrire_consigne(&uc, "Slider", json!(7));
        ecrire_consigne(&Uuid::parse_str(b).unwrap(), "Button", json!(true));
        tokio::time::sleep(Duration::from_millis(700)).await;
        let v = lm.lire("ui").await.unwrap();
        assert_eq!(sortie(&v, c), json!(7), "consigne de l'éditeur");
        assert_eq!(sortie(&v, a), json!(17));
        assert_eq!(sortie(&v, b), json!(true), "bouton appuyé");
        tokio::time::sleep(Duration::from_millis(900)).await;
        let v = lm.lire("ui").await.unwrap();
        assert_eq!(sortie(&v, b), json!(false), "fin de l'impulsion");

        // Reprise : la consigne est un état enregistré du bloc.
        let etats: Vec<(Uuid, Json)> =
            etats_a_enregistrer(true).into_iter().filter(|(prog, _, _)| prog == "ui").map(|(_, b, e)| (b, e)).collect();
        assert!(etats.iter().any(|(u, e)| *u == uc && e["valeur"] == json!(7)), "{etats:?}");
        lm.arreter("ui").await;
        lm.charger("ui", preparer(&p, &m.objets), blocs, Vec::new(), etats).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let v = lm.lire("ui").await.unwrap();
        assert_eq!(sortie(&v, c), json!(7), "consigne reprise");
        lm.arreter("ui").await;
    }

    #[test]
    fn analyse_table() {
        let m: Meta = serde_json::from_value(json!({"id": "p", "nom": "P", "objets": {"clim": "toshiba:Shorai-32"}})).unwrap();
        let t = "00000000-0000-4000-8000-000000000071".to_string();
        let bloc = |entrees: Json| json!({"version": 1, "blocks": {&t: {"name": "DecisionTable", "lib": "santuario", "inputs": entrees}}, "links": {}});
        let ok = json!({"table": {"value": "shorai-32-observation"}, "version": {"value": 12}, "objets": {"value": "clim"},
                        "sorties": {"value": "action, consigne"}, "contexte": {"value": "{\"variables\": {\"relance\": false}}"}});
        assert!(analyser(&bloc(ok.clone()), &m).is_ok());
        assert_eq!(references_tables(&bloc(ok.clone())), vec![(Uuid::parse_str(&t).unwrap(), "shorai-32-observation".to_string(), 12)]);
        let p = preparer(&bloc(ok.clone()), &m.objets);
        assert_eq!(p["blocks"][&t]["inputs"]["objets"]["value"], json!("clim=toshiba:Shorai-32"));
        for (broche, valeur, message) in [
            ("version", Json::Null, "version"),
            ("objets", json!("clim, budget"), "budget"),
            ("sorties", json!(""), "sorties"),
            ("contexte", json!("[1]"), "objet JSON"),
            ("journal", json!("voulu, .x"), "journal"),
        ] {
            let mut e = ok.clone();
            e[broche]["value"] = valeur;
            let r = analyser(&bloc(e), &m).unwrap_err();
            assert!(r.contains(message), "{broche} : {r}");
        }
    }

    #[test]
    fn journal_des_tables() {
        let a = json!({"sorties": [0, "SOC bas"]});
        let b = json!({"sorties": [2, "surplus"]});
        assert!(a_journaliser(None, &a, 0, 1_000), "première évaluation");
        assert!(!a_journaliser(Some(&a), &a, 0, 10_000_000), "résumé inchangé");
        assert!(!a_journaliser(Some(&a), &b, 1_000, 30_000), "changement avant la minute : attend");
        assert!(a_journaliser(Some(&a), &b, 1_000, 61_000), "changement après la minute");
    }

    /// Critère de la phase 2 : une table évaluée par un bloc `DecisionTable` donne les mêmes
    /// sorties que le graphe JDM seul, sur tous les cas de test des tables en service
    /// (chauffe-eau, Shorai 31, 32, 33, décision Shorai, lave-linge, réglages Toshiba). Objets donnés par la copie du catalogue (comme en
    /// service), le reste de l'entrée du cas de test par `contexte`.
    #[tokio::test]
    async fn table_comme_le_graphe_seul() {
        let zen = Moteur::demarrer().unwrap();
        brancher_zen(zen.clone());
        let lm = MoteurLm::demarrer().unwrap();
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples");
        let mut cas = 0;
        for f in ["chauffe-eau-observation.json", "shorai-31-observation.json", "shorai-32-observation.json", "shorai-33-observation.json", "shorai-decision.json", "lave-linge-conseil.json", "toshiba-reglages.json", "toshiba-budget.json", "deye-reglages.json"] {
            let a = crate::automatisme::analyser(serde_json::from_slice(&std::fs::read(dossier.join(f)).unwrap()).unwrap()).unwrap();
            let table = Arc::new(TableRef {
                id: a.meta.id.clone(),
                version: 1,
                nom: a.meta.nom.clone(),
                etat: a.meta.etat.nom().into(),
                contenu: Arc::new(a.contenu.clone()),
                empreinte: a.empreinte,
            });
            for t in &a.meta.tests {
                let cles: Vec<String> = t.attendu.as_object().unwrap().keys().filter(|k| *k != "actions").cloned().collect();
                let objets = t.entree.get("objets").and_then(Json::as_object).cloned().unwrap_or_default();
                for (role, vue) in &objets {
                    let o = Objet {
                        id: a.meta.objets[role].clone(),
                        nom: role.clone(),
                        genre: "capteur".into(),
                        genres: Vec::new(),
                        source: "mqtt",
                        disponible: true,
                        valeurs: serde_json::Map::new(),
                        maj_s: maintenant_ms() as i64 / 1000,
                        vendor_id: None,
                        product_id: None,
                        autorise: None,
                    };
                    noter(&o, vue.clone());
                }
                let mut contexte = t.entree.clone();
                contexte.as_object_mut().unwrap().remove("objets");
                let bloc = Uuid::new_v4();
                let p = json!({"version": 1, "blocks": {bloc.to_string(): {"name": "DecisionTable", "lib": "santuario", "inputs": {
                    "table": {"value": a.meta.id}, "version": {"value": 1},
                    "objets": {"value": objets.keys().cloned().collect::<Vec<_>>().join(",")},
                    "contexte": {"value": contexte.to_string()}, "sorties": {"value": cles.join(",")},
                }}}, "links": {}});
                let blocs = analyser(&p, &a.meta).unwrap();
                let id = format!("essai-{}", a.meta.id);
                lm.charger(&id, preparer(&p, &a.meta.objets), blocs, vec![(bloc, table.clone())], Vec::new()).await.unwrap();

                let mut sorties = None;
                for _ in 0..100 {
                    let d = lm.lire(&id).await.unwrap();
                    let o = d["blocks"][bloc.to_string()]["outputs"].clone();
                    if o["ok"]["value"] == json!(true) {
                        sorties = Some(o);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
                let sorties = sorties.unwrap_or_else(|| panic!("{f} « {} » : pas d'évaluation", t.nom));
                lm.arreter(&id).await;

                let direct = zen.evaluer("direct", a.empreinte, table.contenu.clone(), crate::runtime::entree_test(&a, t), false).await.unwrap();
                for (i, k) in cles.iter().enumerate() {
                    let mut v = sorties[format!("out{i}")]["value"].clone();
                    if let (Some(s), true) = (v.as_str(), t.attendu[k].is_object() || t.attendu[k].is_array()) {
                        v = serde_json::from_str(s).unwrap();
                    }
                    let attendu = &t.attendu[k];
                    assert!(crate::automatisme::egaux(&v, attendu), "{f} « {} » : {k} = {v}, attendu {attendu}", t.nom);
                    assert!(crate::automatisme::egaux(&v, &direct.sortie[k]), "{f} « {} » : {k} = {v}, graphe seul {}", t.nom, direct.sortie[k]);
                }
                cas += 1;
            }
        }
        assert_eq!(cas, 22 + 3 * 11 + 28 + 7 + 12 + 16 + 11, "cas de test rejoués");
    }
}
