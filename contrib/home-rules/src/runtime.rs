//! Le service : un acteur qui traite tout dans l'ordre (messages MQTT, secondes, requêtes de
//! l'API). Pour chaque déclenchement : contexte → graphe → effets → garde-fous → exécution →
//! journal.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Local, TimeZone, Timelike};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};

use crate::automatisme::{self, Automatisme, Declencheur, Etat, Execution, Genre, EVENEMENTS_PAR_DEFAUT};
use crate::besoins;
use crate::bilan;
use crate::changements;
use crate::config::Config;
use crate::executeur::Executeur;
use crate::historique::{self, AppuiNote, Historique, Ligne};
use crate::journal::{maintenant_ms, Journal};
use crate::lieux::Lieux;
use crate::mode_maison;
use crate::moteur::{Evaluation, Moteur};
use crate::objets::{self, Appui, Catalogue, Objet};
use crate::programme::{self, MoteurLm};
use crate::registre;
use crate::rejeu;
use crate::rejeu_programme;
use crate::sources::Sources;

/// Une commande suivie d'un changement d'état de l'objet dans ce délai en est la cause.
const FENETRE_CASCADE_MS: i64 = 5_000;
/// Délai après la connexion MQTT pendant lequel les messages conservés établissent l'état
/// sans rien déclencher.
const ARMEMENT_MS: i64 = 5_000;
const CLE_MAISON: &str = "__maison__";
/// Sujets `santuario/plan/…` du planificateur qui ne sont pas des plans d'appareil.
const PLANS_GLOBAUX: [&str; 2] = ["prevision", "energie"];
/// Alerte d'un automatisme prioritaire : au plus une par sujet et par automatisme sur ce délai.
const DELAI_ALERTE_MS: i64 = 30 * 60_000;
/// Décision d'un programme prioritaire non publiée depuis ce délai (après chargement) : alerte.
const SILENCE_DECISION_MS: i64 = 5 * 60_000;
/// Republication d'une valeur inchangée par un relais (`[[relais]]`) : au plus toutes les minutes.
const RELAIS_INCHANGE_MS: i64 = 60_000;

/// Document comparé par un bloc `Publication` : nombres entiers sans décimale (`900.0` = `900`),
/// clés à `null` retirées des objets (une valeur nulle vaut une valeur absente).
/// Trace d'une décision (`hr-<ts>-<n>`, contrats du socle § 6) : celle de la décision
/// précédente tant que la valeur ne change pas, une nouvelle sinon.
fn trace_de_decision(precedente: Option<&(Value, String)>, valeur: &Value, ts: i64, n: u64) -> String {
    match precedente {
        Some((v, t)) if v == valeur => t.clone(),
        _ => format!("hr-{ts}-{n}"),
    }
}

/// Arrêt au-delà duquel les traces des décisions ne sont pas reprises (même fenêtre que la
/// reprise d'une trace par energy-manager).
const REPRISE_TRACES_MS: i64 = 10 * 60_000;

/// Traces des dernières décisions, écrites à l'arrêt avec les moyennes glissantes.
fn traces_instantane(traces: &HashMap<(String, String), (Value, String)>) -> Value {
    let mut l: Vec<Value> = traces
        .iter()
        .map(|((a, ap), (v, t))| json!({"automatisme": a, "appareil": ap, "valeur": v, "trace": t}))
        .collect();
    l.sort_by(|x, y| x["trace"].as_str().cmp(&y["trace"].as_str()));
    Value::Array(l)
}

/// Traces reprises d'un instantané pris il y a moins de `REPRISE_TRACES_MS` : une décision qui
/// ne change pas garde sa trace après un redémarrage.
fn traces_reprises(v: &Value, maintenant: i64) -> HashMap<(String, String), (Value, String)> {
    let mut r = HashMap::new();
    let Some(arret_ms) = v.get("arret_ms").and_then(Value::as_i64) else { return r };
    if arret_ms > maintenant || maintenant - arret_ms >= REPRISE_TRACES_MS {
        return r;
    }
    for e in v.get("traces").and_then(Value::as_array).into_iter().flatten() {
        let (Some(a), Some(ap), Some(t), Some(val)) =
            (e["automatisme"].as_str(), e["appareil"].as_str(), e["trace"].as_str(), e.get("valeur"))
        else {
            continue;
        };
        if socle::ident::trace_valide(t) {
            r.insert((a.to_string(), ap.to_string()), (val.clone(), t.to_string()));
        }
    }
    r
}

/// Documents d'un programme reçus depuis moins de deux rappels du bloc `Publication`.
fn documents_recents(docs: &HashMap<(String, String), (Value, i64)>, id: &str, maintenant: i64) -> Vec<(String, Value)> {
    let limite = maintenant - 2 * programme::PERIODE_DECISION_MS as i64;
    let mut r: Vec<(String, Value)> =
        docs.iter().filter(|((a, _), (_, t))| a == id && *t >= limite).map(|((_, sujet), (v, _))| (sujet.clone(), v.clone())).collect();
    r.sort_by(|a, b| a.0.cmp(&b.0));
    r
}

fn normaliser_document(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.iter().filter(|(_, x)| !x.is_null()).map(|(k, x)| (k.clone(), normaliser_document(x))).collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(normaliser_document).collect()),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => json!(f as i64),
            _ => v.clone(),
        },
        _ => v.clone(),
    }
}

/// Faut-il publier `valeur` sur un relais dont la dernière publication est `dernier` ?
fn relais_du(dernier: Option<&(String, i64)>, valeur: &str, maintenant_ms: i64) -> bool {
    match dernier {
        None => true,
        Some((v, t)) => v != valeur || maintenant_ms - t >= RELAIS_INCHANGE_MS,
    }
}

pub enum Message {
    Mqtt { sujet: String, charge: Vec<u8> },
    Connecte,
    Deconnecte,
    /// État de l'enceinte donné par santuario-musique ; `None` : injoignable.
    Musique(Option<Value>),
    Seconde,
    Api { requete: Requete, reponse: oneshot::Sender<Result<Value, ErreurApi>> },
    /// Actions d'un bloc `Action` d'un programme Logic-Mesh (thread `moteur-lm`).
    Programme { id: String, actions: Vec<Value>, declencheur: Value },
    /// Notification d'un bloc `Notification` d'un programme (thread `moteur-lm`).
    Notification { id: String, message: String, declencheur: Value },
    /// Décision d'un bloc `Decision` (thread `moteur-lm`), à publier sur MQTT ; `change` :
    /// valeur ou raison différente de la publication précédente (journalisée).
    Decision { id: String, appareil: String, valeur: Value, raison: Option<String>, change: bool },
    /// Document d'un bloc `Publication` (thread `moteur-lm`), à publier sur un sujet autorisé ;
    /// `change` : document différent de la remise précédente.
    Publication { id: String, sujet: String, valeur: Value, change: bool },
    /// Évaluation d'une table par un bloc `DecisionTable`, à journaliser (sorties changées).
    Table {
        id: String,
        declencheur: Value,
        entree: Value,
        sortie: Option<Value>,
        trace: Option<Value>,
        duree_us: Option<u64>,
        erreur: Option<String>,
    },
    /// Arrêt du service : dernier instantané de l'état des blocs à mémoire, puis réponse.
    Arret { reponse: oneshot::Sender<()> },
    /// Ce qu'il faut pour rejouer un graphe (`contenu`, ou l'automatisme `id`) sur
    /// `[debut, fin[` ; le rejeu lui-même tourne hors de cette tâche (`rejeu.rs`).
    PreparerRejeu {
        contenu: Option<Value>,
        id: Option<String>,
        debut: i64,
        fin: i64,
        reponse: oneshot::Sender<Result<rejeu::Preparation, ErreurApi>>,
    },
}

pub enum Requete {
    Sante,
    Objets,
    Lieux,
    /// Pré-liste des besoins, calculée en direct (catalogue, lieux, automatismes en place).
    Besoins,
    /// Bilan de `[debut, fin[` (ms Unix ; défaut : de minuit, heure locale, à maintenant).
    Bilan { debut: Option<i64>, fin: Option<i64> },
    /// `qui` : origine de l'appel (page, adresse, navigateur), auteur du changement publié.
    EcrireLieux { lieux: Value, qui: String },
    /// Mode de la maison (`mode_maison::MODES`) ; `par` : qui le demande.
    ModeMaison { mode: String, par: String },
    Liste,
    Lire(String),
    Ecrire { contenu: Value, origine: &'static str, qui: String },
    /// Comme `Ecrire`, mais refusé (409) si l'identifiant existe déjà.
    Creer { contenu: Value, qui: String },
    ChangerEtat { id: String, etat: Etat, qui: String },
    /// Brouillon rédigé par l'IA : créé (ou remplacé) en observation, objets existants et
    /// non protégés, tests réussis ; `demande` et `explication` gardées avec la version.
    Brouillon { contenu: Value, demande: String, explication: String, qui: String },
    Supprimer { id: String, qui: String },
    Simuler { contenu: Value, declencheur: Option<Value>, entree: Option<Value> },
    Tester(Value),
    Relire,
    Journal { automatisme: Option<String>, debut: Option<i64>, fin: Option<i64>, limite: u32, details: bool },
    Versions(String),
    Version { id: String, version: i64 },
    Restaurer { id: String, version: i64, qui: String },
    /// Programme Logic-Mesh tel qu'il tourne (valeurs des broches).
    Direct(String),
    /// Consigne d'un bloc de commande (`Slider`, `Checkbox`, `Button`…) d'un programme chargé ;
    /// `qui` : auteur du changement publié.
    Consigne { id: String, bloc: String, valeur: Value, qui: String },
    /// Points gardés de la courbe d'un bloc `Chart` ou `MultiChart` d'un programme.
    Courbe { id: String, bloc: String },
    /// Registre du socle (filtré) et, si demandé, valeurs qualifiées :
    /// `{"registre": …, "valeurs": …}`, sinon le registre seul.
    Socle { filtre: registre::Filtre, valeurs: bool },
    /// Historique des états d'un objet Matter ou BLE (`historique.db`), du plus récent au plus ancien.
    Historique { objet: String, cle: Option<String>, debut: i64, fin: i64, limite: u32 },
}

#[derive(Debug)]
pub struct ErreurApi {
    pub statut: u16,
    pub message: String,
    pub details: Value,
}

impl ErreurApi {
    fn new(statut: u16, message: impl Into<String>) -> Self {
        Self { statut, message: message.into(), details: Value::Null }
    }
}

struct Aut {
    a: Automatisme,
    contenu: Arc<Value>,
    suspendu: Option<String>,
    dernier_ms: Option<i64>,
    derniere_erreur: Option<String>,
    evaluations: u64,
}

impl Aut {
    fn new(a: Automatisme) -> Self {
        let contenu = Arc::new(a.contenu.clone());
        Self { a, contenu, suspendu: None, dernier_ms: None, derniere_erreur: None, evaluations: 0 }
    }
}

#[derive(Default)]
struct Compteurs {
    evaluations: u64,
    envoyees: u64,
    observees: u64,
    refusees: u64,
    ignorees: u64,
    erreurs: u64,
}

/// Effets d'une évaluation, sortie du graphe et nœuds personnalisés réunis.
#[derive(Default, Debug)]
pub struct Sorties {
    pub actions: Vec<Value>,
    pub minuteries: Vec<(String, u64)>,
    pub annuler: Vec<String>,
    pub variables: Map<String, Value>,
    pub maison: Map<String, Value>,
    pub notifications: Vec<String>,
    pub note: Option<String>,
}

pub fn extraire(ev: &Evaluation) -> Sorties {
    let s = &ev.sortie;
    let mut r = Sorties::default();
    if let Some(a) = s.get("actions").and_then(Value::as_array) {
        r.actions.extend(a.iter().filter(|x| x.is_object()).cloned());
    }
    for m in s.get("minuteries").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(id), Some(d)) = (m.get("id").and_then(Value::as_str), m.get("dans_s").and_then(Value::as_f64)) {
            r.minuteries.push((id.to_string(), d.max(0.0) as u64));
        }
    }
    for m in s.get("annuler_minuteries").and_then(Value::as_array).into_iter().flatten() {
        if let Some(id) = m.as_str() {
            r.annuler.push(id.to_string());
        }
    }
    if let Some(v) = s.get("variables").and_then(Value::as_object) {
        r.variables.extend(v.clone());
    }
    if let Some(v) = s.get("maison").and_then(Value::as_object) {
        r.maison.extend(v.clone());
    }
    for n in s.get("notifications").and_then(Value::as_array).into_iter().flatten() {
        if let Some(m) = n.as_str().or_else(|| n.get("message").and_then(Value::as_str)) {
            r.notifications.push(m.to_string());
        }
    }
    r.note = s.get("note").and_then(Value::as_str).map(str::to_string);
    for e in &ev.effets {
        match e.get("type").and_then(Value::as_str) {
            Some("action") => {
                // Un gabarit `{{ niveau }}` peut rendre « 47 » en texte : ramené à un nombre.
                let mut a = e.clone();
                if let Some(n) = a.get("valeur").and_then(Value::as_str).and_then(|s| s.trim().parse::<f64>().ok()) {
                    a["valeur"] = json!(n);
                }
                r.actions.push(a);
            }
            Some("minuterie") => {
                let Some(id) = e.get("id").and_then(Value::as_str) else { continue };
                if e.get("annuler").and_then(Value::as_bool).unwrap_or(false) {
                    r.annuler.push(id.to_string());
                } else if let Some(d) = e.get("dans_s").and_then(Value::as_f64) {
                    r.minuteries.push((id.to_string(), d.max(0.0) as u64));
                }
            }
            Some("variable") => {
                let Some(nom) = e.get("nom").and_then(Value::as_str) else { continue };
                let v = e.get("valeur").cloned().unwrap_or(Value::Null);
                if e.get("portee").and_then(Value::as_str) == Some("maison") {
                    r.maison.insert(nom.into(), v);
                } else {
                    r.variables.insert(nom.into(), v);
                }
            }
            Some("notification") => {
                if let Some(m) = e.get("message").and_then(|m| m.as_str().map(str::to_string).or_else(|| (!m.is_null()).then(|| m.to_string()))) {
                    r.notifications.push(m);
                }
            }
            _ => {}
        }
    }
    r
}

/// Empreinte d'un programme telle qu'enregistrée avec l'état de ses blocs.
fn empreinte_texte(e: u64) -> String {
    format!("{e:016x}")
}

/// Contexte « maintenant » donné aux graphes (et aux tables des programmes).
pub(crate) fn maintenant_json() -> Value {
    // Heure des blocs : virtuelle dans le rejeu d'un programme, réelle sinon.
    let n = Local.timestamp_millis_opt(programme::maintenant_ms() as i64).single().unwrap_or_else(Local::now);
    json!({
        "iso": n.to_rfc3339(),
        "date": n.format("%Y-%m-%d").to_string(),
        "heure": n.hour(),
        "minute": n.minute(),
        "jour": n.weekday().number_from_monday(),
        "ts": n.timestamp(),
    })
}

/// Contexte d'un cas de test : contexte vide, puis les clés données par le test.
pub fn entree_test(a: &Automatisme, t: &automatisme::CasTest) -> Value {
    let mut entree = json!({
        "declencheur": {}, "maintenant": maintenant_json(), "soleil": Value::Null, "objets": {},
        "variables": {}, "maison": {}, "automatisme": {"id": a.meta.id, "nom": a.meta.nom, "etat": a.meta.etat.nom()},
    });
    fusion(&mut entree, &t.entree);
    entree
}

/// Exécute les cas de test d'un automatisme : `[{nom, ok, erreur?}]`.
pub async fn tests(moteur: &Moteur, a: &Automatisme) -> Vec<Value> {
    let contenu = Arc::new(a.contenu.clone());
    let mut resultats = Vec::new();
    for t in &a.meta.tests {
        let r = moteur.evaluer(&format!("{}#test", a.meta.id), a.empreinte, contenu.clone(), entree_test(a, t), false).await;
        let verdict = match r {
            Ok(ev) => {
                // Les nœuds personnalisés (variable, minuterie, notification) ne laissent leurs
                // effets que dans la trace : le test compare ce qui est réellement retenu.
                let s = extraire(&ev);
                let mut retenu = if ev.sortie.is_object() { ev.sortie.clone() } else { json!({}) };
                fusion(&mut retenu, &json!({
                    "variables": s.variables, "maison": s.maison, "notifications": s.notifications,
                    "minuteries": s.minuteries.iter().map(|(i, d)| json!({"id": i, "dans_s": d})).collect::<Vec<_>>(),
                    "annuler_minuteries": s.annuler,
                }));
                if let Some(n) = &s.note {
                    retenu["note"] = json!(n);
                }
                automatisme::comparer(&t.attendu, &s.actions, &retenu)
            }
            Err(e) => Err(e),
        };
        resultats.push(match verdict {
            Ok(()) => json!({"nom": t.nom, "ok": true}),
            Err(e) => json!({"nom": t.nom, "ok": false, "erreur": e}),
        });
    }
    resultats
}

/// Fusionne les clés de premier niveau de `dessus` dans `base`.
fn fusion(base: &mut Value, dessus: &Value) {
    if let (Some(b), Some(d)) = (base.as_object_mut(), dessus.as_object()) {
        for (k, v) in d {
            b.insert(k.clone(), v.clone());
        }
    }
}

/// Tables des blocs `DecisionTable` d'un programme : (bloc, table).
type TablesProgramme = Vec<(logic_mesh::Uuid, Arc<programme::TableRef>)>;
/// Programme à faire tourner : empreinte, programme préparé, blocs, tables.
type ProgrammeVoulu = (u64, Value, Vec<logic_mesh::Uuid>, Result<TablesProgramme, String>);

pub struct Runtime {
    config: Arc<Config>,
    moteur: Moteur,
    lm: MoteurLm,
    /// Programmes chargés sur `moteur-lm` : identifiant → empreinte.
    programmes: HashMap<String, u64>,
    journal: Arc<Journal>,
    executeur: Executeur,
    mqtt: Option<rumqttc::AsyncClient>,
    /// Dernière publication de chaque relais : sujet → (valeur, instant en ms).
    relais_publies: HashMap<String, (String, i64)>,
    /// Document retenu sur chaque sujet de `[publication] sujets`, tel que reçu du broker.
    documents_retenus: HashMap<String, Value>,
    /// Dernier constat journalisé par (programme, sujet) d'un bloc `Publication`.
    constats_publication: HashMap<(String, String), String>,
    /// Dernier document reçu d'un bloc `Publication`, même en observation : (programme, sujet)
    /// → (document, instant en ms). Publié dès le passage du programme à l'état actif.
    documents_programmes: HashMap<(String, String), (Value, i64)>,
    catalogue: Catalogue,
    /// Objets MQTT de la configuration (énergie, chauffe-eau, Toshiba…), en lecture seule.
    sources: Sources,
    lieux: Lieux,
    auts: BTreeMap<String, Aut>,
    erreurs_fichiers: Vec<(String, String)>,
    connecte_ms: Option<i64>,
    arme: bool,
    variables: HashMap<String, Value>,
    minuteries: BTreeMap<(String, String), i64>,
    /// Conditions tenues (`pendant_s`) : (automatisme, déclencheur, objet) → (échéance, déclencheur).
    attentes: HashMap<(String, usize, String), (i64, Value)>,
    heures_faites: HashMap<(String, usize), String>,
    intervalles: HashMap<(String, usize), i64>,
    soleil: Option<(chrono::NaiveDate, Option<(i64, i64)>)>,
    evaluations: HashMap<String, VecDeque<i64>>,
    commandes_objet: HashMap<String, VecDeque<i64>>,
    commandes: VecDeque<i64>,
    /// Objet → (instant, automatisme, profondeur) de la dernière commande envoyée.
    dernieres_commandes: HashMap<String, (i64, String, u32)>,
    compteurs: Compteurs,
    demarrage_ms: i64,
    derniere_purge_ms: i64,
    derniere_stat_ms: i64,
    /// Programmes chargés : identifiant → instant du chargement.
    charges_ms: HashMap<String, i64>,
    /// (automatisme, appareil) → instant de la dernière décision publiée.
    decisions: HashMap<(String, String), i64>,
    /// (automatisme, appareil) → (valeur, trace) de la dernière décision publiée : la trace est
    /// reprise tant que la valeur ne change pas (`trace_id` du contrat de décision).
    traces_decisions: HashMap<(String, String), (Value, String)>,
    traces_n: u64,
    /// Décisions signalées muettes (alerte envoyée, rétablissement à signaler).
    decisions_muettes: HashSet<(String, String)>,
    /// (automatisme, sujet) → instant de la dernière alerte.
    alertes: HashMap<(String, String), i64>,
    derniere_surveillance_ms: i64,
    /// Historique des états Matter et BLE et des appuis (rejeu) ; `None` si le fichier n'a pas
    /// pu être ouvert (le service tourne sans).
    historique: Option<Arc<Historique>>,
    filtre_historique: historique::Filtre,
    tampon_etats: Vec<Ligne>,
    tampon_appuis: Vec<AppuiNote>,
    /// `series.json`, relu chaque heure : séries des objets de la configuration.
    series_registre: BTreeMap<String, Option<String>>,
    /// Objet de la configuration → (clés de sa vue, clés sans série gardées dans `historique.db`).
    cles_historique: HashMap<String, (HashSet<String>, HashSet<String>)>,
}

impl Runtime {
    pub fn new(
        config: Arc<Config>,
        moteur: Moteur,
        lm: MoteurLm,
        journal: Arc<Journal>,
        executeur: Executeur,
        mqtt: Option<rumqttc::AsyncClient>,
    ) -> anyhow::Result<Self> {
        let lieux = Lieux::lire(&config.donnees.dossier.join("lieux.json"))?;
        let sources = Sources::new(&config);
        let mut r = Self {
            config,
            moteur,
            lm,
            programmes: HashMap::new(),
            journal,
            executeur,
            mqtt,
            relais_publies: HashMap::new(),
            documents_retenus: HashMap::new(),
            constats_publication: HashMap::new(),
            documents_programmes: HashMap::new(),
            catalogue: Catalogue::new(),
            sources,
            lieux,
            auts: BTreeMap::new(),
            erreurs_fichiers: Vec::new(),
            connecte_ms: None,
            arme: false,
            variables: HashMap::new(),
            minuteries: BTreeMap::new(),
            attentes: HashMap::new(),
            heures_faites: HashMap::new(),
            intervalles: HashMap::new(),
            soleil: None,
            evaluations: HashMap::new(),
            commandes_objet: HashMap::new(),
            commandes: VecDeque::new(),
            dernieres_commandes: HashMap::new(),
            compteurs: Compteurs::default(),
            demarrage_ms: maintenant_ms(),
            derniere_purge_ms: 0,
            derniere_stat_ms: 0,
            charges_ms: HashMap::new(),
            decisions: HashMap::new(),
            traces_decisions: HashMap::new(),
            traces_n: 0,
            decisions_muettes: HashSet::new(),
            alertes: HashMap::new(),
            derniere_surveillance_ms: 0,
            historique: None,
            filtre_historique: historique::Filtre::default(),
            tampon_etats: Vec::new(),
            tampon_appuis: Vec::new(),
            series_registre: BTreeMap::new(),
            cles_historique: HashMap::new(),
        };
        r.series_registre = registre::lire_series(&r.config.donnees.dossier).unwrap_or_default();
        match Historique::ouvrir(&r.config.donnees.dossier.join("historique.db")) {
            Ok(h) => r.historique = Some(Arc::new(h)),
            Err(e) => tracing::warn!("historique des états non ouvert (rejeu sans les objets Matter et BLE) : {e}"),
        }
        r.variables = r.journal.variables().into_iter().collect();
        for (a, id, e) in r.journal.minuteries() {
            r.minuteries.insert((a, id), e);
        }
        r.reprendre_moyennes();
        r.relire();
        Ok(r)
    }

    fn chemin_moyennes(&self) -> std::path::PathBuf {
        self.config.donnees.dossier.join("moyennes.json")
    }

    /// Séries des moyennes glissantes écrites à l'arrêt : reprises si l'arrêt est plus court que
    /// leur fenêtre (sinon la fenêtre de 300 s attendrait 270 s de relevés). Les traces des
    /// décisions le sont si l'arrêt a duré moins de 10 min. Le fichier est lu une fois.
    fn reprendre_moyennes(&mut self) {
        let chemin = self.chemin_moyennes();
        let Ok(octets) = std::fs::read(&chemin) else { return };
        let _ = std::fs::remove_file(&chemin);
        match serde_json::from_slice::<Value>(&octets) {
            Ok(v) => {
                let n = self.sources.reprendre(&v, maintenant_ms());
                self.traces_decisions = traces_reprises(&v, maintenant_ms());
                let m = self.traces_decisions.len();
                let arret_s = v["arret_ms"].as_i64().map_or(0, |t| (maintenant_ms() - t) / 1000);
                tracing::info!("moyennes glissantes : {n} série(s) reprise(s), {m} trace(s) de décision, arrêt de {arret_s} s");
            }
            Err(e) => tracing::warn!("moyennes glissantes non reprises ({}) : {e}", chemin.display()),
        }
    }

    fn enregistrer_moyennes(&self) {
        let chemin = self.chemin_moyennes();
        let mut v = self.sources.instantane(maintenant_ms());
        v["traces"] = traces_instantane(&self.traces_decisions);
        if let Err(e) = automatisme::ecrire_atomique(&chemin, v.to_string().as_bytes()) {
            tracing::warn!("moyennes glissantes non enregistrées ({}) : {e}", chemin.display());
        }
    }

    fn relire(&mut self) {
        let (liste, erreurs) = automatisme::charger_dossier(&self.config.dossier_automatismes());
        for (f, e) in &erreurs {
            tracing::warn!("automatisme {f}.json non chargé : {e}");
        }
        let mut anciens = std::mem::take(&mut self.auts);
        for a in liste {
            if let Err(e) = self.journal.version(&a.meta.id, &a.contenu, "fichier") {
                tracing::warn!("version de {} non enregistrée : {e}", a.meta.id);
            }
            let mut n = Aut::new(a);
            if let Some(v) = anciens.remove(&n.a.meta.id) {
                n.dernier_ms = v.dernier_ms;
                n.evaluations = v.evaluations;
            }
            self.auts.insert(n.a.meta.id.clone(), n);
        }
        self.erreurs_fichiers = erreurs;
        self.intervalles.clear();
        tracing::info!("{} automatisme(s) chargé(s), {} en erreur", self.auts.len(), self.erreurs_fichiers.len());
    }

    pub async fn executer(mut self, mut rx: mpsc::Receiver<Message>) {
        let soleil = self.soleil_json();
        programme::fixer_soleil(soleil);
        self.synchroniser_programmes().await;
        while let Some(m) = rx.recv().await {
            match m {
                Message::Mqtt { sujet, charge } => self.mqtt_recu(&sujet, &charge).await,
                Message::Musique(etat) => self.musique_recue(etat).await,
                Message::Connecte => {
                    self.connecte_ms = Some(maintenant_ms());
                    tracing::info!("MQTT connecté");
                }
                Message::Deconnecte => self.connecte_ms = None,
                Message::Seconde => self.seconde().await,
                Message::Api { requete, reponse } => {
                    let r = self.api(requete).await;
                    let _ = reponse.send(r);
                }
                Message::PreparerRejeu { contenu, id, debut, fin, reponse } => {
                    let r = self.preparer_rejeu(contenu, id, debut, fin).await;
                    let _ = reponse.send(r);
                }
                Message::Programme { id, actions, declencheur } => self.action_programme(&id, actions, declencheur).await,
                Message::Notification { id, message, declencheur } => self.notification_programme(&id, &message, declencheur).await,
                Message::Publication { id, sujet, valeur, change } => self.publication_programme(&id, &sujet, valeur, change).await,
                Message::Decision { id, appareil, valeur, raison, change } => {
                    self.decision_programme(&id, &appareil, valeur, raison, change).await;
                }
                Message::Table { id, declencheur, entree, sortie, trace, duree_us, erreur } => {
                    self.table_evaluee(&id, &declencheur, &entree, sortie.as_ref(), trace.as_ref(), duree_us, erreur.as_deref());
                    if let Some(e) = erreur {
                        self.alerter(&id, "table", &format!("table en erreur : {e}")).await;
                    }
                }
                Message::Arret { reponse } => {
                    let n = self.enregistrer_etats_blocs(true);
                    self.enregistrer_moyennes();
                    tracing::info!("arrêt : état de {n} bloc(s) et moyennes glissantes enregistrés");
                    let _ = reponse.send(());
                }
            }
        }
    }

    // ── MQTT ───────────────────────────────────────────────────────────────────────────

    async fn mqtt_recu(&mut self, sujet: &str, charge: &[u8]) {
        if self.config.publication.sujets.iter().any(|s| s == sujet) {
            match serde_json::from_slice::<Value>(charge) {
                Ok(v) if !charge.is_empty() => {
                    self.documents_retenus.insert(sujet.to_string(), v);
                }
                _ => {
                    self.documents_retenus.remove(sujet);
                }
            }
        }
        let parties: Vec<&str> = sujet.split('/').collect();
        let maintenant_s = maintenant_ms() / 1000;
        match parties.as_slice() {
            ["santuario", "matter", "node", id, "state"] => {
                let ancien = self.catalogue.get(&format!("matter:{id}")).map(|o| o.vue(&self.lieux, maintenant_s));
                match objets::depuis_matter(id, charge) {
                    Some(o) => {
                        let nouveau = o.vue(&self.lieux, maintenant_s);
                        let oid = o.id.clone();
                        self.inserer(o);
                        self.noter_historique(&oid, &nouveau);
                        if self.arme {
                            self.etat_change(&oid, ancien.as_ref(), &nouveau).await;
                        }
                    }
                    None => {
                        self.catalogue.remove(&format!("matter:{id}"));
                        programme::oublier(&format!("matter:{id}"));
                    }
                }
            }
            ["santuario", "matter", "node", id, "event"] => {
                let oid = format!("matter:{id}");
                if let Some(appui) = objets::appui_matter(self.catalogue.get(&oid), id, charge) {
                    self.appui(appui).await;
                }
            }
            ["santuario", "plan", appareil] if !PLANS_GLOBAUX.contains(appareil) => {
                programme::noter_plan(appareil, charge);
                // Plans gardés pour le rejeu des programmes (`plan:<appareil>`, clé `plan`).
                if self.historique.is_some() {
                    let plan = serde_json::from_slice::<Value>(charge).unwrap_or(Value::Null);
                    self.tampon_etats.push(Ligne { ts: maintenant_ms(), objet: rejeu_programme::objet_plan(appareil), cle: "plan".into(), valeur: plan });
                }
            }
            ["santuario", "ble", id, "state"] => {
                let oid = format!("ble:{id}");
                let ancien = self.catalogue.get(&oid).map(|o| o.vue(&self.lieux, maintenant_s));
                if let Some(o) = objets::depuis_ble(id, charge, maintenant_s) {
                    let nouveau = o.vue(&self.lieux, maintenant_s);
                    self.inserer(o);
                    self.noter_historique(&oid, &nouveau);
                    if self.arme {
                        self.etat_change(&oid, ancien.as_ref(), &nouveau).await;
                    }
                }
            }
            ["santuario", "radar", id, "state"] => {
                let oid = format!("radar:{id}");
                let ancien = self.catalogue.get(&oid).map(|o| o.vue(&self.lieux, maintenant_s));
                match objets::depuis_radar(id, charge, maintenant_s) {
                    Some(o) => {
                        let nouveau = o.vue(&self.lieux, maintenant_s);
                        self.inserer(o);
                        self.noter_historique(&oid, &nouveau);
                        if self.arme {
                            self.etat_change(&oid, ancien.as_ref(), &nouveau).await;
                        }
                    }
                    None => {
                        self.catalogue.remove(&oid);
                        programme::oublier(&oid);
                    }
                }
            }
            ["santuario", "maison", "mode"] => {
                let ancien = self.catalogue.get(mode_maison::OBJET).map(|o| o.vue(&self.lieux, maintenant_s));
                if let Some(o) = mode_maison::objet(charge, maintenant_s) {
                    let nouveau = o.vue(&self.lieux, maintenant_s);
                    self.inserer(o);
                    self.noter_historique(mode_maison::OBJET, &nouveau);
                    if self.arme {
                        self.etat_change(mode_maison::OBJET, ancien.as_ref(), &nouveau).await;
                    }
                }
            }
            ["santuario", "maison", "mode", "demande", mode] => {
                if let Some(m) = mode_maison::demande(mode, charge, self.mode_maison()) {
                    if let Err(e) = self.fixer_mode(m, "Maison (Apple)") {
                        tracing::warn!("mode de la maison : {e}");
                    }
                }
            }
            _ => {}
        }
        // Objets décrits dans la configuration (`[[objets_mqtt]]`, `[mppt]`) : tous les sujets,
        // y compris ceux des passerelles Matter et BLE traités ci-dessus (température de pièce
        // d'un climatiseur lue sur un capteur Matter, par exemple).
        for o in self.sources.recu(sujet, charge, maintenant_ms()) {
            let oid = o.id.clone();
            let ancien = self.catalogue.get(&oid).map(|x| x.vue(&self.lieux, maintenant_s));
            let nouveau = o.vue(&self.lieux, maintenant_s);
            self.inserer(o);
            self.noter_historique_mqtt(&oid, &nouveau);
            if self.arme {
                self.etat_change(&oid, ancien.as_ref(), &nouveau).await;
            }
        }
    }

    /// Mode en cours ; `None` tant qu'aucun n'a été reçu.
    fn mode_maison(&self) -> Option<&str> {
        self.catalogue.get(mode_maison::OBJET)?.valeurs.get("mode")?.as_str()
    }

    /// Publie le mode demandé ; le catalogue le prend à son retour du broker.
    fn fixer_mode(&self, mode: &str, par: &str) -> Result<(), String> {
        let mode = mode_maison::connu(mode).ok_or_else(|| format!("mode « {mode} » inconnu ({})", mode_maison::MODES.join(", ")))?;
        if self.mode_maison() == Some(mode) {
            return Ok(());
        }
        let c = self.mqtt.as_ref().ok_or("MQTT absent")?;
        let d = mode_maison::document(mode, par, maintenant_ms() / 1000);
        c.try_publish(mode_maison::SUJET, rumqttc::QoS::AtLeastOnce, true, d.to_string()).map_err(|e| e.to_string())?;
        tracing::info!("mode de la maison : {mode} ({par})");
        Ok(())
    }

    /// État de l'enceinte (`None` : musique injoignable ; ses dernières valeurs sont gardées).
    async fn musique_recue(&mut self, etat: Option<Value>) {
        let maintenant_s = maintenant_ms() / 1000;
        let connu = self.catalogue.get(crate::musique::ID);
        let o = match etat.as_ref().and_then(|e| crate::musique::objet(e, maintenant_s)) {
            Some(o) => o,
            None => match connu.filter(|o| o.disponible) {
                Some(o) => Objet { disponible: false, ..o.clone() },
                None => return,
            },
        };
        let ancien = connu.map(|o| o.vue(&self.lieux, maintenant_s));
        let nouveau = o.vue(&self.lieux, maintenant_s);
        let oid = o.id.clone();
        self.inserer(o);
        self.noter_historique(&oid, &nouveau);
        if self.arme {
            self.etat_change(&oid, ancien.as_ref(), &nouveau).await;
        }
    }

    /// Changements d'un objet Matter ou BLE gardés pour le rejeu (écrits chaque seconde).
    fn noter_historique(&mut self, oid: &str, vue: &Value) {
        if self.historique.is_some() {
            self.filtre_historique.noter(oid, vue, maintenant_ms(), &mut self.tampon_etats);
        }
    }

    /// Clés d'un objet de la configuration sans série dans daly-bms-server, gardées pour le
    /// rejeu (les autres sont relues dans leurs séries, les moyennes glissantes recalculées).
    /// L'ensemble est recalculé quand la vue a une clé nouvelle, et chaque heure.
    fn noter_historique_mqtt(&mut self, oid: &str, vue: &Value) {
        if self.historique.is_none() {
            return;
        }
        let Some(m) = vue.as_object() else { return };
        let a_jour = self.cles_historique.get(oid).is_some_and(|(connues, _)| m.keys().all(|k| connues.contains(k)));
        if !a_jour {
            let Some(o) = self.catalogue.get(oid) else { return };
            let garder = registre::cles_sans_serie(o, &self.lieux, &self.config, &self.series_registre);
            self.cles_historique.insert(oid.to_string(), (m.keys().cloned().collect(), garder));
        }
        let Some((_, garder)) = self.cles_historique.get(oid) else { return };
        if garder.is_empty() {
            return;
        }
        let filtre: Map<String, Value> = m.iter().filter(|(k, _)| garder.contains(*k)).map(|(k, v)| (k.clone(), v.clone())).collect();
        self.filtre_historique.noter(oid, &Value::Object(filtre), maintenant_ms(), &mut self.tampon_etats);
    }

    async fn appui(&mut self, appui: Appui) {
        if self.historique.is_some() {
            self.tampon_appuis.push(AppuiNote { ts: maintenant_ms(), objet: appui.objet.clone(), appui: appui.json() });
        }
        let mut cibles = Vec::new();
        for (id, aut) in &self.auts {
            for d in &aut.a.meta.declencheurs {
                let Declencheur::Evenement { objet, canal, bouton, geste, evenements } = d else { continue };
                if aut.a.meta.resoudre(objet).as_deref() != Some(appui.objet.as_str()) {
                    continue;
                }
                let ev_ok = match evenements {
                    Some(l) => l.iter().any(|e| e == &appui.evenement),
                    None => EVENEMENTS_PAR_DEFAUT.contains(&appui.evenement.as_str()),
                };
                if ev_ok
                    && canal.is_none_or(|c| appui.canal == Some(c))
                    && bouton.is_none_or(|b| appui.bouton == b)
                    && geste.as_ref().is_none_or(|g| g == &appui.geste)
                {
                    let mut decl = appui.json();
                    fusion(&mut decl, &json!({"type": "evenement", "objet": objet, "objet_id": appui.objet}));
                    cibles.push((id.clone(), decl));
                    break;
                }
            }
        }
        for (id, decl) in cibles {
            self.declencher(&id, decl, None).await;
        }
    }

    async fn etat_change(&mut self, oid: &str, ancien: Option<&Value>, nouveau: &Value) {
        let maintenant = maintenant_ms();
        let cause = self
            .dernieres_commandes
            .get(oid)
            .filter(|(t, _, _)| maintenant - t <= FENETRE_CASCADE_MS)
            .map(|(_, a, p)| (a.clone(), *p));
        let mut cibles = Vec::new();
        for (id, aut) in &self.auts {
            for (i, d) in aut.a.meta.declencheurs.iter().enumerate() {
                let Declencheur::Etat { objet, cle, egal, au_dessus, en_dessous, pendant_s } = d else { continue };
                if aut.a.meta.resoudre(objet).as_deref() != Some(oid) {
                    continue;
                }
                let lire = |v: Option<&Value>| -> Value {
                    match (v, cle) {
                        (Some(v), Some(c)) => objets::valeur(v, c).cloned().unwrap_or(Value::Null),
                        (Some(v), None) => {
                            let mut v = v.clone();
                            if let Some(o) = v.as_object_mut() {
                                o.remove("age_s");
                            }
                            v
                        }
                        (None, _) => Value::Null,
                    }
                };
                let (avant, apres) = (lire(ancien), lire(Some(nouveau)));
                let avec_condition = egal.is_some() || au_dessus.is_some() || en_dessous.is_some();
                let tient = |v: &Value| {
                    egal.as_ref().is_none_or(|e| automatisme::egaux(e, v))
                        && au_dessus.is_none_or(|x| v.as_f64().is_some_and(|y| y > x))
                        && en_dessous.is_none_or(|x| v.as_f64().is_some_and(|y| y < x))
                };
                let cle_attente = (id.clone(), i, oid.to_string());
                let decl = json!({
                    "type": "etat", "objet": objet, "objet_id": oid, "cle": cle,
                    "valeur": apres, "avant": avant,
                });
                let franchi = if avec_condition {
                    if !tient(&apres) {
                        self.attentes.remove(&cle_attente);
                        false
                    } else {
                        !tient(&avant)
                    }
                } else {
                    !automatisme::egaux(&avant, &apres)
                };
                if !franchi {
                    continue;
                }
                match pendant_s {
                    Some(s) if *s > 0 => {
                        let echeance = maintenant + i64::try_from(*s).unwrap_or(i64::MAX / 2) * 1000;
                        self.attentes.insert(cle_attente, (echeance, decl));
                    }
                    _ => cibles.push((id.clone(), decl)),
                }
            }
        }
        for (id, decl) in cibles {
            self.declencher(&id, decl, cause.clone()).await;
        }
    }

    /// Objet ajouté ou mis à jour dans le catalogue, et dans la copie lue par les programmes.
    fn inserer(&mut self, o: Objet) {
        let vue = o.vue(&self.lieux, maintenant_ms() / 1000);
        self.relayer(&o.id, &vue);
        programme::noter(&o, vue);
        self.catalogue.insert(o.id.clone(), o);
    }

    /// Relais de la configuration (`[[relais]]`) : valeur numérique de l'objet publiée,
    /// retenue, si elle a changé ou si la dernière publication a au moins une minute.
    fn relayer(&mut self, id: &str, vue: &Value) {
        let Some(c) = &self.mqtt else { return };
        let maintenant = maintenant_ms();
        for r in self.config.relais.iter().filter(|r| r.objet == id) {
            let Some(v) = vue.get(&r.cle).and_then(Value::as_f64).filter(|v| v.is_finite()) else { continue };
            let texte = v.to_string();
            if !relais_du(self.relais_publies.get(&r.sujet), &texte, maintenant) {
                continue;
            }
            match c.try_publish(r.sujet.clone(), rumqttc::QoS::AtLeastOnce, true, texte.clone()) {
                Ok(()) => {
                    self.relais_publies.insert(r.sujet.clone(), (texte, maintenant));
                }
                Err(e) => tracing::warn!("relais {} → {} : non publié ({e})", r.objet, r.sujet),
            }
        }
    }

    // ── Programmes Logic-Mesh ──────────────────────────────────────────────────────────

    /// Aligne les programmes chargés sur `moteur-lm` sur les automatismes : un programme
    /// tourne s'il n'est ni inactif ni suspendu ; il est rechargé si son empreinte change
    /// (programme ou rôles), pas sur un simple changement d'état.
    async fn synchroniser_programmes(&mut self) {
        let voulus: BTreeMap<String, ProgrammeVoulu> = self
            .auts
            .iter()
            .filter(|(_, x)| x.a.genre == Genre::Programme && x.a.meta.etat != Etat::Inactif && x.suspendu.is_none())
            .map(|(id, x)| {
                let p = programme::preparer(&x.a.contenu["programme"], &x.a.meta.objets);
                (id.clone(), (x.a.empreinte, p, x.a.blocs.clone(), self.tables_du_programme(&x.a)))
            })
            .collect();
        let a_arreter: Vec<String> = self
            .programmes
            .iter()
            .filter(|(id, e)| voulus.get(*id).is_none_or(|(v, _, _, _)| v != *e))
            .map(|(id, _)| id.clone())
            .collect();
        for id in a_arreter {
            self.lm.arreter(&id).await;
            self.programmes.remove(&id);
            self.charges_ms.remove(&id);
            // Programme supprimé, inactif, suspendu ou modifié : son état n'est pas repris.
            self.journal.effacer_etats_blocs(&id, None);
            tracing::info!("programme {id} arrêté");
        }
        for (id, (empreinte, p, blocs, tables)) in voulus {
            if self.programmes.contains_key(&id) {
                continue;
            }
            // État enregistré des blocs à mémoire, de cette version du programme seulement.
            let emp = empreinte_texte(empreinte);
            self.journal.effacer_etats_blocs(&id, Some(&emp));
            let etats: Vec<(logic_mesh::Uuid, Value)> = self
                .journal
                .etats_blocs(&id, &emp)
                .into_iter()
                .filter_map(|(b, e)| Some((logic_mesh::Uuid::parse_str(&b).ok()?, e)))
                .collect();
            let repris = etats.len();
            let r = match tables {
                Ok(t) => self.lm.charger(&id, p, blocs, t, etats).await,
                Err(e) => Err(e),
            };
            match r {
                Ok(()) => {
                    self.programmes.insert(id.clone(), empreinte);
                    self.charges_ms.insert(id.clone(), maintenant_ms());
                    tracing::info!("programme {id} chargé ({repris} état(s) de bloc repris)");
                    if let Some(x) = self.auts.get_mut(&id) {
                        x.derniere_erreur = None;
                    }
                }
                Err(e) => {
                    tracing::warn!("programme {id} non chargé : {e}");
                    self.compteurs.erreurs += 1;
                    let etat = self.auts.get(&id).map_or("?", |x| x.a.meta.etat.nom());
                    self.journal.execution(&id, etat, &json!({"type": "chargement"}), None, None, &json!([]), None, None, Some(&e));
                    if let Some(x) = self.auts.get_mut(&id) {
                        x.derniere_erreur = Some(format!("chargement : {e}"));
                    }
                    self.alerter(&id, "chargement", &format!("programme non chargé : {e}")).await;
                }
            }
        }
    }

    /// Enregistre l'état des blocs à mémoire qui a changé (`tout` : de tous les blocs des
    /// programmes chargés) ; nombre de blocs écrits.
    fn enregistrer_etats_blocs(&self, tout: bool) -> usize {
        let lignes: Vec<(String, String, String, Value)> = programme::etats_a_enregistrer(tout)
            .into_iter()
            .filter_map(|(p, b, e)| {
                let emp = empreinte_texte(*self.programmes.get(&p)?);
                Some((p, b.to_string(), emp, e))
            })
            .collect();
        if !lignes.is_empty() {
            self.journal.ecrire_etats_blocs(&lignes);
        }
        lignes.len()
    }

    /// Tables des blocs `DecisionTable` d'un programme, lues dans les versions du journal.
    fn tables_du_programme(&self, a: &Automatisme) -> Result<TablesProgramme, String> {
        let mut r = Vec::new();
        for (bloc, table, version) in programme::references_tables(&a.contenu["programme"]) {
            let contenu = self
                .journal
                .version_contenu(&table, version)
                .ok_or_else(|| format!("table « {table} » : version {version} introuvable (voir les versions de cet automatisme)"))?;
            let t = automatisme::analyser(contenu).map_err(|e| format!("table « {table} » v{version} : {e}"))?;
            if t.genre != Genre::Graphe {
                return Err(format!("table « {table} » v{version} : c'est un programme, pas un graphe"));
            }
            r.push((
                bloc,
                Arc::new(programme::TableRef {
                    id: table,
                    version,
                    nom: t.meta.nom.clone(),
                    etat: t.meta.etat.nom().into(),
                    empreinte: t.empreinte,
                    contenu: Arc::new(t.contenu),
                }),
            ));
        }
        Ok(r)
    }

    /// Évaluation d'une table par un bloc `DecisionTable` : journal (entrée, sortie, nœuds,
    /// durée). Rien avant l'armement (catalogue incomplet).
    #[allow(clippy::too_many_arguments)]
    fn table_evaluee(
        &mut self,
        id: &str,
        declencheur: &Value,
        entree: &Value,
        sortie: Option<&Value>,
        trace: Option<&Value>,
        duree_us: Option<u64>,
        erreur: Option<&str>,
    ) {
        let Some(aut) = self.auts.get(id) else { return };
        let etat = aut.a.meta.etat;
        if etat == Etat::Inactif || !self.arme {
            return;
        }
        if erreur.is_some() {
            self.compteurs.erreurs += 1;
        }
        let note = format!(
            "table {} v{}",
            declencheur["table"].as_str().unwrap_or("?"),
            declencheur["version"].as_i64().unwrap_or(0)
        );
        self.journal.execution_avec_trace(id, etat.nom(), declencheur, Some(entree), sortie, &json!([]), Some(&note), duree_us, erreur, trace);
    }

    /// Actions d'un bloc `Action` : mêmes garde-fous, même état (observation : rien n'est
    /// envoyé) et même journal que les actions des graphes.
    async fn action_programme(&mut self, id: &str, actions: Vec<Value>, declencheur: Value) {
        let maintenant = maintenant_ms();
        let Some(aut) = self.auts.get(id) else { return };
        let etat = aut.a.meta.etat;
        if aut.a.genre != Genre::Programme || etat == Etat::Inactif || aut.suspendu.is_some() {
            return;
        }
        if !self.arme {
            tracing::debug!("{id} : action de programme ignorée (déclencheurs pas encore armés)");
            return;
        }
        let file = self.evaluations.entry(id.to_string()).or_default();
        file.retain(|t| maintenant - t < 60_000);
        if file.len() >= self.config.controle.evaluations_par_minute {
            let raison = format!("plus de {} actions par minute", self.config.controle.evaluations_par_minute);
            tracing::warn!("{id} suspendu : {raison}");
            self.journal.execution(id, etat.nom(), &declencheur, None, None, &json!([]), None, None, Some(&format!("suspendu : {raison}")));
            if let Some(a) = self.auts.get_mut(id) {
                a.suspendu = Some(raison.clone());
            }
            self.alerter(id, "suspension", &format!("suspendu : {raison}")).await;
            self.synchroniser_programmes().await;
            return;
        }
        file.push_back(maintenant);
        let a = aut.a.clone();
        self.compteurs.evaluations += 1;
        if let Some(x) = self.auts.get_mut(id) {
            x.dernier_ms = Some(maintenant);
            x.evaluations += 1;
        }
        let envoyer = etat == Etat::Actif;
        let mut rapport = self.garder(&a, &actions, if envoyer { Mode::Actif } else { Mode::Observation }, 1);
        if envoyer {
            self.envoyer(&mut rapport).await;
        }
        for r in &rapport {
            match r.get("decision").and_then(Value::as_str) {
                Some("observation") => self.compteurs.observees += 1,
                Some("refusee") => self.compteurs.refusees += 1,
                Some("ignoree") => self.compteurs.ignorees += 1,
                _ => {}
            }
        }
        self.journal.execution(id, etat.nom(), &declencheur, None, None, &Value::Array(rapport), None, None, None);
    }

    /// Notification d'un programme : envoyée s'il est actif, notée au journal en
    /// observation ; comptée dans la limite d'évaluations par minute, comme ses actions.
    async fn notification_programme(&mut self, id: &str, message: &str, declencheur: Value) {
        let maintenant = maintenant_ms();
        let Some(aut) = self.auts.get(id) else { return };
        let etat = aut.a.meta.etat;
        if aut.a.genre != Genre::Programme || etat == Etat::Inactif || aut.suspendu.is_some() {
            return;
        }
        if !self.arme {
            tracing::debug!("{id} : notification de programme ignorée (déclencheurs pas encore armés)");
            return;
        }
        let file = self.evaluations.entry(id.to_string()).or_default();
        file.retain(|t| maintenant - t < 60_000);
        if file.len() >= self.config.controle.evaluations_par_minute {
            tracing::warn!("{id} : notification écartée (plus de {} évaluations par minute)", self.config.controle.evaluations_par_minute);
            return;
        }
        file.push_back(maintenant);
        self.compteurs.evaluations += 1;
        if let Some(x) = self.auts.get_mut(id) {
            x.dernier_ms = Some(maintenant);
            x.evaluations += 1;
        }
        let decision = if etat == Etat::Actif {
            match self.executeur.notifier(message).await {
                Ok(()) => json!({"notification": message, "decision": "envoyee"}),
                Err(e) => json!({"notification": message, "decision": "erreur", "raison": e}),
            }
        } else {
            json!({"notification": message, "decision": "observation"})
        };
        self.journal.execution(id, etat.nom(), &declencheur, None, None, &json!([decision]), None, None, None);
    }

    // ── Temps ──────────────────────────────────────────────────────────────────────────

    async fn seconde(&mut self) {
        let maintenant = maintenant_ms();
        if !self.arme && self.connecte_ms.is_some_and(|t| maintenant - t >= ARMEMENT_MS) {
            self.arme = true;
            programme::armer();
            tracing::info!("déclencheurs armés ({} objets connus)", self.catalogue.len());
            if self.mode_maison().is_none() {
                // Aucun document retenu (première mise en service, broker vidé).
                if let Err(e) = self.fixer_mode(mode_maison::PRESENT, "démarrage") {
                    tracing::warn!("mode de la maison : {e}");
                }
            }
        }
        self.enregistrer_etats_blocs(false);
        if let Some(h) = &self.historique {
            if !self.tampon_etats.is_empty() || !self.tampon_appuis.is_empty() {
                h.ecrire(&std::mem::take(&mut self.tampon_etats), &std::mem::take(&mut self.tampon_appuis));
            }
        }
        if maintenant - self.derniere_surveillance_ms >= 30_000 {
            self.derniere_surveillance_ms = maintenant;
            self.surveiller_decisions().await;
        }
        if maintenant - self.derniere_purge_ms > 3_600_000 {
            self.derniere_purge_ms = maintenant;
            self.journal.purger(self.config.donnees.jours_journal);
            if let Some(h) = &self.historique {
                h.purger(self.config.donnees.jours_historique);
            }
            self.series_registre = registre::lire_series(&self.config.donnees.dossier).unwrap_or_default();
            self.cles_historique.clear();
        }
        if maintenant - self.derniere_stat_ms >= 60_000 {
            self.derniere_stat_ms = maintenant;
            self.publier_stats();
            let soleil = self.soleil_json();
            programme::fixer_soleil(soleil);
        }
        // Minuteries demandées par les automatismes (rattrapées au redémarrage).
        let dues: Vec<(String, String)> =
            self.minuteries.iter().filter(|(_, e)| **e <= maintenant).map(|(k, _)| k.clone()).collect();
        if !dues.is_empty() {
            for k in &dues {
                self.minuteries.remove(k);
            }
            self.persister_minuteries();
            for (a, id) in dues {
                self.declencher(&a, json!({"type": "minuterie", "id": id}), None).await;
            }
        }
        if !self.arme {
            return;
        }
        let attentes: Vec<(String, usize, String)> =
            self.attentes.iter().filter(|(_, (e, _))| *e <= maintenant).map(|(k, _)| k.clone()).collect();
        for k in attentes {
            if let Some((_, decl)) = self.attentes.remove(&k) {
                self.declencher(&k.0, decl, None).await;
            }
        }
        let n = Local::now();
        let cle_minute = n.format("%Y-%m-%d %H:%M").to_string();
        let soleil = self.soleil_du_jour(n.date_naive());
        let mut cibles = Vec::new();
        for (id, aut) in &self.auts {
            for (i, d) in aut.a.meta.declencheurs.iter().enumerate() {
                let k = (id.clone(), i);
                match d {
                    Declencheur::Heure { a, jours } => {
                        let Some((h, m)) = automatisme::heure_minute(a) else { continue };
                        if n.hour() == h
                            && n.minute() == m
                            && (jours.is_empty() || jours.contains(&n.weekday().number_from_monday()))
                            && self.heures_faites.get(&k) != Some(&cle_minute)
                        {
                            self.heures_faites.insert(k, cle_minute.clone());
                            cibles.push((id.clone(), json!({"type": "heure", "a": a})));
                        }
                    }
                    Declencheur::Soleil { evenement, decalage_min } => {
                        let Some((lever, coucher)) = soleil else { continue };
                        let base = if evenement == "lever" { lever } else { coucher };
                        let cible = base + decalage_min * 60;
                        let Some(t) = Local.timestamp_opt(cible, 0).single() else { continue };
                        if t.format("%Y-%m-%d %H:%M").to_string() == cle_minute && self.heures_faites.get(&k) != Some(&cle_minute) {
                            self.heures_faites.insert(k, cle_minute.clone());
                            cibles.push((id.clone(), json!({"type": "soleil", "evenement": evenement, "decalage_min": decalage_min})));
                        }
                    }
                    Declencheur::Intervalle { secondes } => {
                        let pas = i64::try_from(*secondes).unwrap_or(i64::MAX / 2) * 1000;
                        let prochain = *self.intervalles.entry(k.clone()).or_insert(maintenant + pas);
                        if maintenant >= prochain {
                            self.intervalles.insert(k, maintenant + pas);
                            cibles.push((id.clone(), json!({"type": "intervalle", "secondes": secondes})));
                        }
                    }
                    _ => {}
                }
            }
        }
        for (id, decl) in cibles {
            self.declencher(&id, decl, None).await;
        }
    }

    fn soleil_du_jour(&mut self, date: chrono::NaiveDate) -> Option<(i64, i64)> {
        let lieu = self.config.lieu?;
        if self.soleil.is_none_or(|(d, _)| d != date) {
            self.soleil = Some((date, crate::soleil::lever_coucher(date, lieu.latitude, lieu.longitude)));
        }
        self.soleil.and_then(|(_, s)| s)
    }

    fn soleil_json(&mut self) -> Value {
        let n = Local::now();
        let Some((lever, coucher)) = self.soleil_du_jour(n.date_naive()) else { return Value::Null };
        let hm = |t: i64| Local.timestamp_opt(t, 0).single().map_or(Value::Null, |d| json!(d.format("%H:%M").to_string()));
        json!({"jour": (lever..coucher).contains(&n.timestamp()), "lever": hm(lever), "coucher": hm(coucher)})
    }

    fn persister_minuteries(&self) {
        let toutes: Vec<(String, String, i64)> =
            self.minuteries.iter().map(|((a, id), e)| (a.clone(), id.clone(), *e)).collect();
        self.journal.ecrire_minuteries(&toutes);
    }

    // ── Déclenchement ──────────────────────────────────────────────────────────────────

    fn contexte(&mut self, aut: &Automatisme, declencheur: Value) -> Value {
        let maintenant_s = maintenant_ms() / 1000;
        let mut objets = Map::new();
        for (role, id) in &aut.meta.objets {
            let vue = self
                .catalogue
                .get(id)
                .map_or_else(|| json!({"id": id, "disponible": false, "inconnu": true}), |o| o.vue(&self.lieux, maintenant_s));
            objets.insert(role.clone(), vue);
        }
        json!({
            "declencheur": declencheur,
            "maintenant": maintenant_json(),
            "soleil": self.soleil_json(),
            "objets": objets,
            "variables": self.variables.get(&aut.meta.id).cloned().unwrap_or_else(|| json!({})),
            "maison": self.variables.get(CLE_MAISON).cloned().unwrap_or_else(|| json!({})),
            "automatisme": {"id": aut.meta.id, "nom": aut.meta.nom, "etat": aut.meta.etat.nom()},
        })
    }

    async fn declencher(&mut self, id: &str, declencheur: Value, cause: Option<(String, u32)>) {
        let maintenant = maintenant_ms();
        let Some(aut) = self.auts.get(id) else { return };
        let etat = aut.a.meta.etat;
        if etat == Etat::Inactif || aut.suspendu.is_some() {
            return;
        }
        let profondeur = match &cause {
            Some((source, p)) => {
                if source == id || *p >= self.config.controle.profondeur_cascade {
                    tracing::debug!("{id} : déclenchement ignoré (cascade depuis {source}, profondeur {p})");
                    return;
                }
                *p
            }
            None => 0,
        };
        let par_minuterie = declencheur.get("type").and_then(Value::as_str) == Some("minuterie");
        if !par_minuterie {
            let en_attente = self.minuteries.keys().any(|(a, _)| a == id);
            match aut.a.meta.execution {
                Execution::Unique if en_attente => return,
                Execution::Redemarrer if en_attente => {
                    self.minuteries.retain(|(a, _), _| a != id);
                    self.persister_minuteries();
                }
                _ => {}
            }
        }
        // Débit d'évaluations : au-delà, l'automatisme est suspendu.
        let file = self.evaluations.entry(id.to_string()).or_default();
        file.retain(|t| maintenant - t < 60_000);
        if file.len() >= self.config.controle.evaluations_par_minute {
            let raison = format!("plus de {} évaluations par minute", self.config.controle.evaluations_par_minute);
            tracing::warn!("{id} suspendu : {raison}");
            self.journal.execution(id, etat.nom(), &declencheur, None, None, &json!([]), None, None, Some(&format!("suspendu : {raison}")));
            if let Some(a) = self.auts.get_mut(id) {
                a.suspendu = Some(raison.clone());
            }
            self.alerter(id, "suspension", &format!("suspendu : {raison}")).await;
            return;
        }
        file.push_back(maintenant);
        let declencheur = if let Some((source, _)) = &cause {
            let mut d = declencheur;
            fusion(&mut d, &json!({"cause": source}));
            d
        } else {
            declencheur
        };
        // Programme : l'impulsion est remise à ses blocs `Declencheur`, qui décident de la suite.
        if self.auts.get(id).is_some_and(|a| a.a.genre == Genre::Programme) {
            self.compteurs.evaluations += 1;
            if let Some(x) = self.auts.get_mut(id) {
                x.dernier_ms = Some(maintenant);
                x.evaluations += 1;
            }
            self.journal.execution(id, etat.nom(), &declencheur, None, None, &json!([]), Some("déclencheur remis au programme"), None, None);
            programme::declencher(id, declencheur);
            return;
        }
        let a = self.auts.get(id).map(|a| (a.a.clone(), a.contenu.clone()));
        let Some((a, contenu)) = a else { return };
        let entree = self.contexte(&a, declencheur.clone());
        self.compteurs.evaluations += 1;
        let r = self.moteur.evaluer(id, a.empreinte, contenu, entree.clone(), false).await;
        if let Some(x) = self.auts.get_mut(id) {
            x.dernier_ms = Some(maintenant);
            x.evaluations += 1;
        }
        let ev = match r {
            Ok(ev) => ev,
            Err(e) => {
                self.compteurs.erreurs += 1;
                tracing::warn!("{id} : {e}");
                self.journal.execution(id, etat.nom(), &declencheur, Some(&entree), None, &json!([]), None, None, Some(&e));
                if let Some(x) = self.auts.get_mut(id) {
                    x.derniere_erreur = Some(e.clone());
                }
                self.alerter(id, "evaluation", &format!("évaluation en erreur : {e}")).await;
                return;
            }
        };
        let s = extraire(&ev);
        let envoyer = etat == Etat::Actif;
        // Variables et minuteries : appliquées en observation aussi (elles ne commandent rien).
        if !s.variables.is_empty() {
            let v = self.variables.entry(id.to_string()).or_insert_with(|| json!({}));
            fusion(v, &Value::Object(s.variables.clone()));
            self.journal.ecrire_variables(id, v);
        }
        if !s.maison.is_empty() {
            let v = self.variables.entry(CLE_MAISON.to_string()).or_insert_with(|| json!({}));
            fusion(v, &Value::Object(s.maison.clone()));
            self.journal.ecrire_variables(CLE_MAISON, v);
        }
        if !s.annuler.is_empty() || !s.minuteries.is_empty() {
            for t in &s.annuler {
                self.minuteries.remove(&(id.to_string(), t.clone()));
            }
            for (t, d) in &s.minuteries {
                let echeance = maintenant + i64::try_from(*d).unwrap_or(i64::MAX / 4) * 1000;
                self.minuteries.insert((id.to_string(), t.clone()), echeance);
            }
            self.persister_minuteries();
        }
        let mut rapport = self.garder(&a, &s.actions, if envoyer { Mode::Actif } else { Mode::Observation }, profondeur + 1);
        if envoyer {
            self.envoyer(&mut rapport).await;
        }
        // Décisions comptées dans tous les états (avant : seulement en actif, `observees`
        // restait donc à 0).
        for r in &rapport {
            match r.get("decision").and_then(Value::as_str) {
                Some("observation") => self.compteurs.observees += 1,
                Some("refusee") => self.compteurs.refusees += 1,
                Some("ignoree") => self.compteurs.ignorees += 1,
                _ => {}
            }
        }
        for m in &s.notifications {
            let decision = if !envoyer {
                json!({"notification": m, "decision": "observation"})
            } else {
                match self.executeur.notifier(m).await {
                    Ok(()) => json!({"notification": m, "decision": "envoyee"}),
                    Err(e) => json!({"notification": m, "decision": "erreur", "raison": e}),
                }
            };
            rapport.push(decision);
        }
        self.journal.execution(
            id,
            etat.nom(),
            &declencheur,
            Some(&entree),
            Some(&ev.sortie),
            &Value::Array(rapport),
            s.note.as_deref(),
            Some(ev.duree_us),
            None,
        );
        if let Some(x) = self.auts.get_mut(id) {
            x.derniere_erreur = None;
        }
    }

    /// Résout les cibles et applique les garde-fous. Rien n'est envoyé ici.
    fn garder(&mut self, a: &Automatisme, actions: &[Value], mode: Mode, profondeur: u32) -> Vec<Value> {
        let maintenant = maintenant_ms();
        let mut rapport = Vec::new();
        for act in actions {
            let action = act.get("action").and_then(Value::as_str).unwrap_or("").to_string();
            let valeur = act.get("valeur").cloned().unwrap_or(Value::Null);
            let forcer = act.get("forcer").and_then(Value::as_bool).unwrap_or(false);
            let cibles: Vec<(String, String)> = if let Some(o) = act.get("objet").and_then(Value::as_str) {
                match a.meta.resoudre(o) {
                    Some(id) => vec![(o.to_string(), id)],
                    None => {
                        rapport.push(json!({"objet": o, "action": action, "decision": "refusee", "raison": "rôle non défini dans « objets »"}));
                        continue;
                    }
                }
            } else if let Some(z) = act.get("zone").and_then(Value::as_str) {
                if !self.lieux.existe(z) {
                    rapport.push(json!({"zone": z, "action": action, "decision": "refusee", "raison": "zone ou étage inconnu"}));
                    continue;
                }
                let genre = act.get("genre").and_then(Value::as_str);
                self.catalogue
                    .values()
                    .filter(|o| self.lieux.contient(z, &o.id) && genre.is_none_or(|g| o.a_genre(g)))
                    .filter(|o| self.config.controle.commandable(o))
                    // Un départ du tableau peut alimenter le Pi5, la box, le froid : il se nomme.
                    .filter(|o| !crate::objets::est_depart(&o.id))
                    // « Tout éteindre » dans une pièce ne vise pas la musique, sauf demande.
                    .filter(|o| o.source != "musique" || genre == Some(crate::musique::GENRE))
                    .map(|o| (o.id.clone(), o.id.clone()))
                    .collect()
            } else {
                rapport.push(json!({"action": action, "decision": "refusee", "raison": "ni « objet » ni « zone »"}));
                continue;
            };
            for (role, id) in cibles {
                let (decision, raison, valeur) = self.garde(&id, &action, &valeur, forcer, mode, maintenant);
                if decision == "envoyee" {
                    self.dernieres_commandes.insert(id.clone(), (maintenant, a.meta.id.clone(), profondeur));
                }
                rapport.push(json!({
                    "objet": id, "role": role, "action": action, "valeur": valeur,
                    "decision": decision, "raison": raison,
                }));
            }
        }
        rapport
    }

    fn garde(&mut self, id: &str, action: &str, valeur: &Value, forcer: bool, mode: Mode, maintenant: i64) -> (&'static str, Value, Value) {
        let c = &self.config.controle;
        let refus = |r: &str| ("refusee", json!(r), valeur.clone());
        let Some(o) = self.catalogue.get(id) else { return refus("objet inconnu") };
        let musique = o.source == "musique";
        let depart = crate::objets::est_depart(id);
        let clim = crate::objets::est_clim(id);
        let chauffe_eau = crate::objets::est_chauffe_eau(id);
        let mode_maison = id == mode_maison::OBJET;
        if o.source != "matter" && !musique && !depart && !clim && !chauffe_eau && !mode_maison {
            return refus("famille non pilotable : lecture seule");
        }
        if clim && action != "off" {
            return refus("climatiseur : un automatisme peut seulement l'arrêter (sa règle décide du reste)");
        }
        if !clim && !chauffe_eau && !mode_maison && !c.commandable(o) {
            return refus("objet non commandable (lampe ou prise : page Matter, « Autoriser les commandes »)");
        }
        if c.proteges.contains(&id.to_string()) && matches!(action, "off" | "toggle") {
            return refus("objet protégé : jamais éteint par un automatisme");
        }
        let lampe = o.a_genre("lampe");
        let valeur = match action {
            _ if musique => {
                let max = o.valeurs.get("volume_max").and_then(Value::as_f64).unwrap_or(0.0);
                match crate::musique::valeur_ordre(action, valeur, max) {
                    Ok(v) => v,
                    Err(e) => return refus(&e),
                }
            }
            // Marche ou arrêt dits en toutes lettres ; la valeur choisit une voie du Shelly.
            "on" | "off" if depart => match crate::executeur::Executeur::chemins_depart(id, valeur) {
                Ok(_) => valeur.clone(),
                Err(e) => return refus(&e),
            },
            "off" if clim => Value::Null,
            _ if mode_maison && mode_maison::connu(action).is_some() => Value::Null,
            _ if chauffe_eau => match crate::executeur::Executeur::corps_chauffe_eau(action, valeur) {
                Ok(_) => valeur.clone(),
                Err(e) => return refus(&e),
            },
            "on" | "off" | "toggle" if !depart && (lampe || o.a_genre("prise")) => Value::Null,
            "brightness" if lampe => match valeur.as_f64() {
                Some(v) => json!(v.round().clamp(1.0, 100.0)),
                None => return refus("valeur de luminosité absente (%)"),
            },
            "color_temp" if lampe => match valeur.as_f64() {
                Some(v) if v > 0.0 => json!(v.round()),
                _ => return refus("température de couleur absente (K)"),
            },
            "color" if lampe => {
                if valeur.get("saturation").is_none() || (valeur.get("teinte").is_none() && valeur.get("hue").is_none()) {
                    return refus("couleur : { teinte, saturation } attendu");
                }
                valeur.clone()
            }
            _ => return refus(&format!("action « {action} » impossible sur « {} » ({})", o.nom, o.genre)),
        };
        if !o.disponible {
            return ("ignoree", json!("objet indisponible : commande non envoyée"), valeur);
        }
        if !forcer {
            let relais = |cle: &str| o.valeurs.get(cle).and_then(Value::as_f64).map(|x| x != 0.0);
            let allume = match (depart, valeur.as_f64()) {
                (false, _) => o.valeurs.get(if clim { "power" } else { "on" }).and_then(Value::as_bool),
                (true, Some(voie)) => relais(&format!("canal{voie}_relais")),
                // Les deux voies : « déjà » seulement si elles sont dans le même état.
                (true, None) if id.starts_with("shelly:") => relais("canal1_relais").filter(|a| relais("canal2_relais") == Some(*a)),
                (true, None) => relais("relais"),
            };
            let deja = match action {
                _ if musique => crate::musique::deja(action, &valeur, &o.valeurs),
                _ if mode_maison => self.mode_maison() == Some(action),
                "on" => allume == Some(true),
                "off" => allume == Some(false),
                "brightness" => {
                    allume == Some(true)
                        && o.valeurs.get("brightness_pct").and_then(Value::as_f64).zip(valeur.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 0.5)
                }
                _ => false,
            };
            if deja {
                return ("ignoree", json!("déjà dans l'état demandé"), valeur);
            }
        }
        if mode == Mode::Simulation {
            return ("simulee", Value::Null, valeur);
        }
        if mode == Mode::Observation {
            return ("observation", json!("automatisme en observation : rien n'est envoyé"), valeur);
        }
        let par_objet = self.commandes_objet.entry(id.to_string()).or_default();
        par_objet.retain(|t| maintenant - t < 60_000);
        self.commandes.retain(|t| maintenant - t < 60_000);
        if par_objet.len() >= c.commandes_par_objet_par_minute || self.commandes.len() >= c.commandes_par_minute {
            return refus("débit de commandes dépassé");
        }
        par_objet.push_back(maintenant);
        self.commandes.push_back(maintenant);
        ("envoyee", Value::Null, valeur)
    }

    /// Envoie les commandes retenues (en parallèle) et complète le rapport.
    async fn envoyer(&mut self, rapport: &mut [Value]) {
        let mut taches = tokio::task::JoinSet::new();
        for (i, r) in rapport.iter().enumerate() {
            if r.get("decision").and_then(Value::as_str) != Some("envoyee") {
                continue;
            }
            if r["objet"] == mode_maison::OBJET {
                let fait = self.fixer_mode(r["action"].as_str().unwrap_or(""), "un automatisme");
                taches.spawn(async move { (i, fait) });
                continue;
            }
            let ex = self.executeur.clone();
            let objet = r["objet"].as_str().unwrap_or("").to_string();
            let action = r["action"].as_str().unwrap_or("").to_string();
            let valeur = r["valeur"].clone();
            taches.spawn(async move { (i, ex.commander(&objet, &action, &valeur).await) });
        }
        let fin = tokio::time::Instant::now() + Duration::from_secs(10);
        while let Ok(Some(res)) = tokio::time::timeout_at(fin, taches.join_next()).await {
            if let Ok((i, r)) = res {
                match r {
                    Ok(()) => self.compteurs.envoyees += 1,
                    Err(e) => {
                        self.compteurs.erreurs += 1;
                        rapport[i]["decision"] = json!("erreur");
                        rapport[i]["raison"] = json!(e);
                    }
                }
            }
        }
    }

    /// Décision d'un bloc `Decision` : publiée, retenue, sur `<prefixe>/decision/<appareil>`
    /// (energy-manager n'applique que celle d'un automatisme actif, encore fraîche).
    async fn decision_programme(&mut self, id: &str, appareil: &str, valeur: Value, raison: Option<String>, change: bool) {
        let Some(aut) = self.auts.get(id) else { return };
        let etat = aut.a.meta.etat;
        if aut.a.genre != Genre::Programme || etat == Etat::Inactif || aut.suspendu.is_some() {
            return;
        }
        let maintenant = maintenant_ms();
        let cle = (id.to_string(), appareil.to_string());
        self.traces_n += 1;
        let trace = trace_de_decision(self.traces_decisions.get(&cle), &valeur, maintenant, self.traces_n);
        let charge = json!({
            "appareil": appareil, "valeur": valeur, "raison": raison, "automatisme": id,
            "etat": etat.nom(), "ts": maintenant, "periode_s": programme::PERIODE_DECISION_MS / 1000,
            "trace_id": trace,
        });
        if let Some(c) = &self.mqtt {
            let sujet = format!("{}/decision/{appareil}", self.config.mqtt.prefixe);
            if let Err(e) = c.try_publish(sujet, rumqttc::QoS::AtLeastOnce, true, charge.to_string()) {
                tracing::warn!("{id} : décision {appareil} non publiée ({e})");
                return;
            }
        }
        self.traces_decisions.insert(cle.clone(), (valeur.clone(), trace));
        self.decisions.insert(cle.clone(), maintenant);
        if self.decisions_muettes.remove(&cle) {
            self.alerter(id, &format!("decision-retablie:{appareil}"), &format!("décision {appareil} de nouveau publiée")).await;
        }
        if change {
            let texte = match &valeur {
                Value::String(s) => s.clone(),
                autre => autre.to_string(),
            };
            let note = format!("décision {appareil} : {texte}{}", raison.map(|r| format!(" ({r})")).unwrap_or_default());
            let declencheur = json!({"type": "decision", "appareil": appareil});
            self.journal.execution(id, etat.nom(), &declencheur, None, Some(&charge), &json!([]), Some(&note), None, None);
        }
    }

    /// Document d'un bloc `Publication` : publié, retenu, sur un sujet de `[publication] sujets`
    /// si l'automatisme est actif et que le document diffère de celui retenu ; en observation,
    /// écart journalisé. Un constat n'est journalisé que s'il change ; une publication l'est
    /// toujours.
    async fn publication_programme(&mut self, id: &str, sujet: &str, valeur: Value, change: bool) {
        self.documents_programmes.insert((id.to_string(), sujet.to_string()), (valeur.clone(), maintenant_ms()));
        self.publier_document(id, sujet, valeur, change).await;
    }

    /// Au passage d'un programme à l'état actif, ses derniers documents (de moins de deux
    /// rappels) sont publiés sans attendre le rappel suivant du bloc.
    async fn publier_documents_du_programme(&mut self, id: &str) {
        for (sujet, v) in documents_recents(&self.documents_programmes, id, maintenant_ms()) {
            self.publier_document(id, &sujet, v, false).await;
        }
    }

    async fn publier_document(&mut self, id: &str, sujet: &str, valeur: Value, change: bool) {
        let Some(aut) = self.auts.get(id) else { return };
        let etat = aut.a.meta.etat;
        if aut.a.genre != Genre::Programme || etat == Etat::Inactif || aut.suspendu.is_some() {
            return;
        }
        let declencheur = json!({"type": "publication", "sujet": sujet, "change": change});
        let cle = (id.to_string(), sujet.to_string());
        if !self.config.publication.sujets.iter().any(|s| s == sujet) {
            let note = format!("publication sur « {sujet} » refusée : sujet absent de [publication] sujets");
            if self.constats_publication.insert(cle, note.clone()).as_deref() != Some(note.as_str()) {
                self.journal.execution(id, etat.nom(), &declencheur, None, None, &json!([]), Some(&note), None, None);
                self.alerter(id, &format!("publication-refusee:{sujet}"), &note).await;
            }
            return;
        }
        let retenu = self.documents_retenus.get(sujet).map(normaliser_document);
        let doc = normaliser_document(&valeur);
        let identique = retenu.as_ref() == Some(&doc);
        let ecart = match &retenu {
            None => "aucun document retenu sur le sujet".to_string(),
            Some(r) => socle::diff::diff_json(r, &doc, 20),
        };
        let note = match (etat, identique) {
            (_, true) => format!("identique au document retenu sur {sujet}"),
            (Etat::Actif, false) => {
                let Some(c) = &self.mqtt else { return };
                if let Err(e) = c.try_publish(sujet.to_string(), rumqttc::QoS::AtLeastOnce, true, valeur.to_string()) {
                    tracing::warn!("{id} : publication sur {sujet} non faite ({e})");
                    return;
                }
                self.documents_retenus.insert(sujet.to_string(), valeur.clone());
                let note = format!("publié sur {sujet} : {ecart}");
                self.constats_publication.insert(cle, note.clone());
                self.journal.execution(id, etat.nom(), &declencheur, None, Some(&valeur), &json!([]), Some(&note), None, None);
                return;
            }
            (_, false) => format!("observation : écart avec le document retenu sur {sujet} : {ecart}"),
        };
        if self.constats_publication.insert(cle, note.clone()).as_deref() != Some(note.as_str()) {
            self.journal.execution(id, etat.nom(), &declencheur, None, Some(&valeur), &json!([]), Some(&note), None, None);
        }
    }

    /// Programmes prioritaires chargés dont une décision n'est plus publiée : alerte (une
    /// fois, puis rétablissement signalé à la publication suivante).
    async fn surveiller_decisions(&mut self) {
        if !self.arme {
            return;
        }
        let maintenant = maintenant_ms();
        let mut muettes = Vec::new();
        for (id, charge_ms) in &self.charges_ms {
            let Some(x) = self.auts.get(id) else { continue };
            if !x.a.meta.prioritaire || x.suspendu.is_some() {
                continue;
            }
            for appareil in programme::appareils_decisions(&x.a.contenu["programme"], &x.a.meta) {
                let cle = (id.clone(), appareil);
                // Après un chargement, une moyenne sur 300 s peut manquer près de 5 min : délai doublé.
                let depuis = self.decisions.get(&cle).copied().unwrap_or(*charge_ms).max(*charge_ms);
                let delai = if self.decisions.get(&cle).is_some_and(|&t| t >= *charge_ms) { SILENCE_DECISION_MS } else { 2 * SILENCE_DECISION_MS };
                if maintenant - depuis >= delai && !self.decisions_muettes.contains(&cle) {
                    muettes.push((cle, (maintenant - depuis) / 60_000));
                }
            }
        }
        for ((id, appareil), minutes) in muettes {
            self.decisions_muettes.insert((id.clone(), appareil.clone()));
            let texte = format!("décision {appareil} non publiée depuis {minutes} min (entrée inconnue ou données manquantes) : energy-manager garde ses propres règles");
            self.alerter(&id, &format!("decision:{appareil}"), &texte).await;
        }
    }

    /// Alerte d'un automatisme prioritaire (ni inactif) : journal du service et Telegram, au
    /// plus une par sujet sur `DELAI_ALERTE_MS`.
    async fn alerter(&mut self, id: &str, sujet: &str, texte: &str) {
        let Some(x) = self.auts.get(id) else { return };
        let m = &x.a.meta;
        if !m.prioritaire || m.etat == Etat::Inactif {
            return;
        }
        let maintenant = maintenant_ms();
        let cle = (id.to_string(), sujet.to_string());
        if self.alertes.get(&cle).is_some_and(|t| maintenant - t < DELAI_ALERTE_MS) {
            return;
        }
        self.alertes.insert(cle, maintenant);
        let message = format!("⚠️ Automatisme prioritaire « {} » : {texte}", m.nom);
        tracing::warn!("{id} : {message}");
        // Au journal aussi, pour le bilan du soir (type « alerte », note = le texte).
        self.journal.execution(id, m.etat.nom(), &json!({"type": "alerte", "sujet": sujet}), None, None, &json!([]), Some(texte), None, None);
        if self.executeur.telegram_configure() {
            if let Err(e) = self.executeur.notifier(&message).await {
                tracing::warn!("{id} : alerte Telegram non envoyée ({e})");
            }
        }
    }

    fn publier_stats(&self) {
        let Some(c) = &self.mqtt else { return };
        let charge = self.sante().to_string();
        let sujet = format!("{}/stats", self.config.mqtt.prefixe);
        if let Err(e) = c.try_publish(sujet, rumqttc::QoS::AtMostOnce, true, charge) {
            tracing::debug!("stats non publiées : {e}");
        }
    }

    fn sante(&self) -> Value {
        let par_etat = |e: Etat| self.auts.values().filter(|a| a.a.meta.etat == e).count();
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "moteur": "zen-engine 2.1.8, logic-mesh 2.1.1",
            "programmes": self.programmes.len(),
            "demarrage_ms": self.demarrage_ms,
            "mqtt": self.connecte_ms.is_some(),
            "arme": self.arme,
            "objets": self.catalogue.len(),
            "automatismes": {"total": self.auts.len(), "actif": par_etat(Etat::Actif), "observation": par_etat(Etat::Observation), "inactif": par_etat(Etat::Inactif),
                             "suspendus": self.auts.values().filter(|a| a.suspendu.is_some()).count(),
                             "fichiers_en_erreur": self.erreurs_fichiers.len()},
            "telegram": self.executeur.telegram_configure(),
            "compteurs": {"evaluations": self.compteurs.evaluations, "envoyees": self.compteurs.envoyees, "observees": self.compteurs.observees,
                          "refusees": self.compteurs.refusees, "ignorees": self.compteurs.ignorees, "erreurs": self.compteurs.erreurs},
            "minuteries": self.minuteries.len(),
        })
    }

    // ── Tests et simulation ────────────────────────────────────────────────────────────

    async fn tester(&self, a: &Automatisme) -> Vec<Value> {
        tests(&self.moteur, a).await
    }

    async fn verifier(&self, contenu: Value) -> Result<(Automatisme, Vec<Value>), ErreurApi> {
        let a = automatisme::analyser(contenu).map_err(|e| ErreurApi::new(422, e))?;
        if a.genre == Genre::Programme {
            // Un bloc appartient à un seul programme (son état est rangé sous son UUID).
            for (autre, x) in &self.auts {
                if autre != &a.meta.id && x.a.blocs.iter().any(|b| a.blocs.contains(b)) {
                    return Err(ErreurApi::new(422, format!("des blocs de ce programme appartiennent déjà au programme « {autre} » (UUID à renouveler)")));
                }
            }
            self.tables_du_programme(&a).map_err(|e| ErreurApi::new(422, e))?;
            return Ok((a, Vec::new()));
        }
        self.moteur.valider(Arc::new(a.contenu.clone())).await.map_err(|e| ErreurApi::new(422, e))?;
        let tests = self.tester(&a).await;
        Ok((a, tests))
    }

    /// Données du rejeu d'un graphe : l'automatisme, la vue et les séries des objets de ses
    /// rôles, les garde-fous, ses variables, le soleil de chaque jour, les automatismes qui
    /// partagent ses objets. Rapide : le rejeu tourne ensuite hors de cette tâche.
    async fn preparer_rejeu(&mut self, contenu: Option<Value>, id: Option<String>, debut: i64, fin: i64) -> Result<rejeu::Preparation, ErreurApi> {
        let a = match (contenu, id) {
            (Some(c), _) => {
                let a = automatisme::analyser(c).map_err(|e| ErreurApi::new(422, e))?;
                if a.genre == Genre::Graphe {
                    self.moteur.valider(Arc::new(a.contenu.clone())).await.map_err(|e| ErreurApi::new(422, e))?;
                }
                a
            }
            (None, Some(id)) => self.auts.get(&id).map(|x| x.a.clone()).ok_or_else(|| ErreurApi::new(404, format!("automatisme « {id} » inconnu")))?,
            (None, None) => return Err(ErreurApi::new(422, "« contenu » ou « id » attendu")),
        };
        let series = registre::lire_series(&self.config.donnees.dossier).map_err(|e| ErreurApi::new(500, e))?;
        let maintenant = maintenant_ms();
        let reg = registre::registre(&self.catalogue, &self.lieux, &self.config, &series, maintenant);
        let c = &self.config.controle;
        // Programme : aussi les objets lus par ses blocs `Entree` et ses tables (rôle = objet).
        let prepare = (a.genre == Genre::Programme).then(|| programme::preparer(&a.contenu["programme"], &a.meta.objets));
        let mut roles: Vec<(String, String)> = a.meta.objets.iter().map(|(r, i)| (r.clone(), i.clone())).collect();
        if let Some(p) = &prepare {
            for id in rejeu_programme::objets_lus(p) {
                if !roles.iter().any(|(_, i)| *i == id) {
                    roles.push((id.clone(), id));
                }
            }
        }
        let objets: Vec<rejeu::ObjetRejeu> = roles
            .iter()
            .map(|(role, id)| rejeu::ObjetRejeu {
                role: role.clone(),
                id: id.clone(),
                vue: self
                    .catalogue
                    .get(id)
                    .map_or_else(|| json!({"id": id, "disponible": false, "inconnu": true}), |o| o.vue(&self.lieux, maintenant / 1000)),
                series: reg.points.iter().filter(|p| &p.objet == id).filter_map(|p| p.source.serie.clone().map(|s| (p.cle.clone(), s))).collect(),
                historise: ["matter:", "ble:", crate::musique::FAMILLE].iter().any(|f| id.starts_with(f)),
                commandable: self.catalogue.get(id).map_or_else(|| c.proprietaire.contains(id), |o| c.commandable(o)),
                protege: c.proteges.contains(id),
            })
            .collect();
        let programme = match prepare {
            None => None,
            Some(p) => Some(self.travail_rejeu(&a, p, &objets).map_err(|e| ErreurApi::new(422, e))?),
        };
        let ids: HashSet<&String> = a.meta.objets.values().collect();
        let autres = self
            .auts
            .values()
            .filter(|x| x.a.meta.id != a.meta.id && x.a.meta.etat != Etat::Inactif)
            .filter_map(|x| {
                let communs: Vec<String> =
                    x.a.meta.objets.iter().filter(|(_, o)| ids.contains(o)).map(|(r, o)| format!("{r} = {o}")).collect();
                (!communs.is_empty()).then(|| {
                    json!({"id": x.a.meta.id, "nom": x.a.meta.nom, "etat": x.a.meta.etat.nom(), "prioritaire": x.a.meta.prioritaire, "objets": communs})
                })
            })
            .collect();
        let mut soleil = BTreeMap::new();
        if let (Some(lieu), Some(d0), Some(d1)) =
            (self.config.lieu, Local.timestamp_millis_opt(debut).single(), Local.timestamp_millis_opt(fin).single())
        {
            for j in d0.date_naive().iter_days().take_while(|d| *d <= d1.date_naive()) {
                if let Some(s) = crate::soleil::lever_coucher(j, lieu.latitude, lieu.longitude) {
                    soleil.insert(j, s);
                }
            }
        }
        Ok(rejeu::Preparation {
            variables: self.variables.get(&a.meta.id).cloned().unwrap_or_else(|| json!({})),
            maison: self.variables.get(CLE_MAISON).cloned().unwrap_or_else(|| json!({})),
            a,
            objets,
            soleil,
            autres,
            evaluations_par_minute: c.evaluations_par_minute,
            historique: self.historique.clone(),
            programme,
        })
    }

    /// Ce que reçoit le processus de rejeu d'un programme, sans les valeurs passées : programme
    /// préparé, tables de ses blocs `DecisionTable`, consignes en service (blocs de commande du
    /// programme chargé), fenêtres des moyennes glissantes des objets lus, garde-fous.
    fn travail_rejeu(&self, a: &Automatisme, prepare: Value, objets: &[rejeu::ObjetRejeu]) -> Result<rejeu_programme::Travail, String> {
        let tables = self.tables_du_programme(a)?;
        let blocs: Vec<String> = a.blocs.iter().map(ToString::to_string).collect();
        let etats = self
            .programmes
            .get(&a.meta.id)
            .map(|e| self.journal.etats_blocs(&a.meta.id, &empreinte_texte(*e)))
            .unwrap_or_default()
            .into_iter()
            .filter(|(b, e)| blocs.contains(b) && e.get("genre").and_then(Value::as_str) == Some("consigne"))
            .collect();
        let c = &self.config.controle;
        Ok(rejeu_programme::Travail {
            id: a.meta.id.clone(),
            nom: a.meta.nom.clone(),
            programme: prepare,
            blocs,
            tables: tables
                .into_iter()
                .map(|(b, t)| rejeu_programme::TableTravail {
                    bloc: b.to_string(),
                    id: t.id.clone(),
                    version: t.version,
                    nom: t.nom.clone(),
                    etat: t.etat.clone(),
                    empreinte: t.empreinte,
                    contenu: (*t.contenu).clone(),
                })
                .collect(),
            etats,
            debut: 0,
            fin: 0,
            objets: objets
                .iter()
                .map(|o| rejeu_programme::ObjetTravail { id: o.id.clone(), vue: Map::new(), maj_ms: 0, moyennes: self.sources.fenetres(&o.id) })
                .collect(),
            evenements: Vec::new(),
            soleil: BTreeMap::new(),
            plans: Vec::new(),
            roles: a.meta.objets.clone(),
            commandables: objets.iter().filter(|o| o.commandable).map(|o| o.id.clone()).collect(),
            proteges: objets.iter().filter(|o| o.protege).map(|o| o.id.clone()).chain(c.proteges.iter().cloned()).collect(),
        })
    }

    /// Brouillon rédigé par l'IA, contrôlé ici, indépendamment du modèle : toujours en
    /// observation et non prioritaire, objets des rôles connus et non protégés, cas de test
    /// réussis, identifiant libre ou déjà un brouillon pas encore activé, 20 brouillons au plus.
    async fn brouillon(&mut self, mut contenu: Value, demande: String, explication: String, qui: &str) -> Result<Value, ErreurApi> {
        const MAX_BROUILLONS: usize = 20;
        let demande = demande.trim().to_string();
        if demande.is_empty() || demande.chars().count() > 2000 || explication.chars().count() > 4000 {
            return Err(ErreurApi::new(422, "« demande » obligatoire (2000 caractères au plus), « explication » 4000 au plus"));
        }
        let Some(s) = contenu.get_mut("santuario").and_then(Value::as_object_mut) else {
            return Err(ErreurApi::new(422, "« santuario » attendu (id, nom, objets…)"));
        };
        s.insert("etat".into(), json!(Etat::Observation.nom()));
        s.remove("prioritaire");
        s.insert(
            "brouillon".into(),
            json!({"auteur": "ia", "demande": demande, "explication": explication.trim(), "cree_ms": maintenant_ms()}),
        );
        let a = automatisme::analyser(contenu.clone()).map_err(|e| ErreurApi::new(422, e))?;
        match self.auts.get(&a.meta.id) {
            Some(x) if x.a.meta.brouillon.is_none() || x.a.meta.etat == Etat::Actif => {
                return Err(ErreurApi::new(
                    409,
                    format!("« {} » est un automatisme en service, pas un brouillon : choisir un autre identifiant", a.meta.id),
                ));
            }
            Some(_) => {}
            None => {
                let n = self.auts.values().filter(|x| x.a.meta.brouillon.is_some() && x.a.meta.etat != Etat::Actif).count();
                if n >= MAX_BROUILLONS {
                    return Err(ErreurApi::new(409, format!("{n} brouillons en attente : en supprimer ou en activer avant d'en créer")));
                }
            }
        }
        let c = &self.config.controle;
        let mut refus = Vec::new();
        for (role, id) in &a.meta.objets {
            if !self.catalogue.contains_key(id) {
                refus.push(format!("rôle « {role} » : objet « {id} » inconnu"));
            } else if c.proteges.contains(id) {
                refus.push(format!("rôle « {role} » : objet « {id} » protégé, interdit à un brouillon de l'IA"));
            }
        }
        if !refus.is_empty() {
            return Err(ErreurApi { statut: 422, message: refus.join(" ; "), details: json!({"refus": refus}) });
        }
        let (_, tests) = self.verifier(contenu.clone()).await?;
        if Self::echecs(&tests) > 0 {
            return Err(ErreurApi {
                statut: 422,
                message: format!("{} cas de test en échec : brouillon refusé", Self::echecs(&tests)),
                details: json!({"tests": tests}),
            });
        }
        let mut avertissements = Vec::new();
        if a.meta.tests.is_empty() {
            avertissements.push("aucun cas de test : en ajouter avant l'activation".to_string());
        }
        let ids: HashSet<&String> = a.meta.objets.values().collect();
        for x in self.auts.values().filter(|x| x.a.meta.id != a.meta.id && x.a.meta.etat == Etat::Actif) {
            let communs: Vec<&String> = x.a.meta.objets.values().filter(|o| ids.contains(o)).collect();
            if !communs.is_empty() {
                avertissements.push(format!(
                    "objets aussi pilotés par « {} » (actif{}) : {}",
                    x.a.meta.id,
                    if x.a.meta.prioritaire { ", prioritaire" } else { "" },
                    communs.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
        }
        let mut r = self.enregistrer(contenu, "ia", qui, None).await?;
        r["brouillon"] = json!(true);
        r["tests"] = json!(tests);
        r["avertissements"] = json!(avertissements);
        Ok(r)
    }

    fn echecs(tests: &[Value]) -> usize {
        tests.iter().filter(|t| t["ok"] != json!(true)).count()
    }

    async fn enregistrer(&mut self, contenu: Value, origine: &'static str, qui: &str, restaure: Option<i64>) -> Result<Value, ErreurApi> {
        let (a, tests) = self.verifier(contenu).await?;
        // Un brouillon de l'IA n'est activé que par l'utilisateur, depuis la page.
        let avant = self.auts.get(&a.meta.id).map(|x| (x.a.meta.brouillon.is_some(), x.a.meta.etat));
        let brouillon = a.meta.brouillon.is_some() || avant.is_some_and(|(b, _)| b);
        if brouillon && a.meta.etat == Etat::Actif && avant.map(|(_, e)| e) != Some(Etat::Actif) && !qui.starts_with("page ") {
            return Err(ErreurApi::new(403, "brouillon rédigé par l'IA : seul l'utilisateur l'active, depuis la page Automatismes"));
        }
        if a.meta.etat == Etat::Actif && Self::echecs(&tests) > 0 {
            return Err(ErreurApi {
                statut: 422,
                message: format!("{} test(s) en échec : l'automatisme ne peut pas être actif", Self::echecs(&tests)),
                details: json!({"tests": tests}),
            });
        }
        let dossier = self.config.dossier_automatismes();
        let chemin = automatisme::chemin(&dossier, &a.meta.id);
        let precedent = self.auts.get(&a.meta.id).map(|x| (x.a.contenu.clone(), x.a.meta.etat));
        let version_avant = self.journal.versions(&a.meta.id).first().and_then(|v| v["id"].as_i64());
        let octets = serde_json::to_vec_pretty(&a.contenu).map_err(|e| ErreurApi::new(500, e.to_string()))?;
        automatisme::ecrire_atomique(&chemin, &octets).map_err(|e| ErreurApi::new(500, format!("écriture : {e}")))?;
        let version = self.journal.version(&a.meta.id, &a.contenu, origine).map_err(|e| ErreurApi::new(500, e.to_string()))?;
        if version.is_some() {
            let quoi = match (restaure, origine, &precedent) {
                (Some(v), _, _) => changements::Quoi::Restaure(v),
                (None, "etat", _) => changements::Quoi::Etat,
                (None, _, None) => changements::Quoi::Cree,
                (None, _, Some(_)) => changements::Quoi::Enregistre,
            };
            let e = changements::automatisme(
                &changements::Automatisme {
                    id: &a.meta.id,
                    nom: &a.meta.nom,
                    avant: precedent.as_ref().map(|(c, _)| c),
                    apres: Some(&a.contenu),
                    version_avant,
                    version_apres: version,
                    etat_avant: precedent.as_ref().map(|(_, e)| *e),
                    etat_apres: a.meta.etat,
                },
                &quoi,
                qui,
                maintenant_ms(),
            );
            self.publier_changement(e);
        }
        let id = a.meta.id.clone();
        let mut n = Aut::new(a);
        if let Some(v) = self.auts.remove(&id) {
            n.dernier_ms = v.dernier_ms;
            n.evaluations = v.evaluations;
        }
        self.auts.insert(id.clone(), n);
        self.intervalles.retain(|(a, _), _| a != &id);
        self.attentes.retain(|(a, _, _), _| a != &id);
        self.erreurs_fichiers.retain(|(f, _)| f != &id);
        tracing::info!("automatisme {id} enregistré ({origine})");
        self.synchroniser_programmes().await;
        let chargement = self.auts.get(&id).and_then(|x| x.derniere_erreur.clone().filter(|e| e.starts_with("chargement")));
        Ok(json!({"id": id, "version": version, "tests": tests, "erreur_chargement": chargement}))
    }

    /// Publie un changement (événement natif du socle), sans jamais faire échouer l'écriture.
    fn publier_changement(&self, e: socle::evenement::Evenement) {
        let problemes = e.valider();
        if !problemes.is_empty() {
            tracing::warn!("changement {} non publié (contrat) : {problemes:?}", e.id);
            return;
        }
        let Some(c) = &self.mqtt else { return };
        match serde_json::to_string(&e) {
            Ok(j) => {
                if let Err(err) = c.try_publish(changements::SUJET, rumqttc::QoS::AtLeastOnce, false, j) {
                    tracing::warn!("changement {} non publié : {err}", e.id);
                }
            }
            Err(err) => tracing::warn!("changement {} illisible : {err}", e.id),
        }
    }

    /// Lignes du journal pour un bilan, sans l'`ecart` des blocs `DecisionTable` qui ne
    /// comparent pas à energy-manager (`bilan::blocs_sans_comparaison`).
    fn lignes_bilan(&self, automatisme: Option<&str>, debut: i64, fin: i64) -> Vec<bilan::Ligne> {
        let mut lignes = self.journal.lignes_bilan(automatisme, debut, fin);
        let blocs: HashSet<String> = self
            .auts
            .values()
            .filter(|x| automatisme.is_none_or(|a| a == x.a.meta.id))
            .flat_map(|x| bilan::blocs_sans_comparaison(&x.a.contenu["programme"]))
            .collect();
        bilan::sans_ecarts_de(&mut lignes, &blocs);
        lignes
    }

    /// Verdict d'observation d'un brouillon de l'IA encore en observation, sur toute son
    /// observation (14 jours au plus, la durée du journal).
    fn observation_brouillon(&self, m: &automatisme::Meta) -> Option<(bilan::Verdict, String, bilan::Stats)> {
        let b = m.brouillon.as_ref()?;
        if m.etat != Etat::Observation {
            return None;
        }
        let fin = maintenant_ms();
        let debut = b.cree_ms.max(fin - 14 * 86_400_000);
        let s = bilan::stats(&self.lignes_bilan(Some(&m.id), debut, fin)).remove(&m.id).unwrap_or_default();
        let (v, r) = bilan::verdict(&s);
        Some((v, r, s))
    }

    fn fiche_aut(&self, x: &Aut) -> Value {
        let m = &x.a.meta;
        let observation = self.observation_brouillon(m).map(|(verdict, raison, s)| {
            json!({"verdict": verdict, "raison": raison, "evaluations": s.evaluations, "derniere_ms": s.derniere_ms})
        });
        json!({
            "observation": observation,
            "id": m.id, "nom": m.nom, "description": m.description, "etat": m.etat.nom(),
            "genre": x.a.genre.nom(), "charge": self.programmes.contains_key(&m.id), "prioritaire": m.prioritaire,
            "execution": m.execution, "objets": m.objets, "declencheurs": m.declencheurs,
            "tests": m.tests.len(), "suspendu": x.suspendu, "dernier_ms": x.dernier_ms, "brouillon": m.brouillon,
            "derniere_erreur": x.derniere_erreur, "evaluations": x.evaluations,
            "minuteries": self.minuteries.iter().filter(|((a, _), _)| a == &m.id).map(|((_, t), e)| json!({"id": t, "echeance_ms": e})).collect::<Vec<_>>(),
        })
    }

    async fn api(&mut self, requete: Requete) -> Result<Value, ErreurApi> {
        let introuvable = |id: &str| ErreurApi::new(404, format!("automatisme « {id} » introuvable"));
        match requete {
            Requete::Sante => Ok(self.sante()),
            Requete::Objets => {
                let maintenant_s = maintenant_ms() / 1000;
                let c = &self.config.controle;
                Ok(Value::Array(
                    self.catalogue
                        .values()
                        .map(|o| o.fiche(&self.lieux, maintenant_s, c.commandable(o), c.proteges.contains(&o.id)))
                        .collect(),
                ))
            }
            Requete::Socle { filtre, valeurs } => {
                let series = registre::lire_series(&self.config.donnees.dossier).map_err(|e| ErreurApi::new(500, e))?;
                let maintenant = maintenant_ms();
                let mut r = registre::registre(&self.catalogue, &self.lieux, &self.config, &series, maintenant);
                registre::filtrer(&mut r, &filtre);
                if valeurs {
                    let v = registre::releve(&r, &self.catalogue, maintenant);
                    Ok(json!({"registre": r, "valeurs": v}))
                } else {
                    serde_json::to_value(&r).map_err(|e| ErreurApi::new(500, e.to_string()))
                }
            }
            Requete::Lieux => serde_json::to_value(&self.lieux).map_err(|e| ErreurApi::new(500, e.to_string())),
            Requete::Besoins => {
                let vues: Vec<besoins::AutVue> =
                    self.auts.values().map(|x| besoins::AutVue { meta: &x.a.meta, genre: x.a.genre, contenu: &x.a.contenu }).collect();
                Ok(Value::Array(besoins::calculer(&self.catalogue, &self.lieux, &self.config.controle, &vues)))
            }
            Requete::Bilan { debut, fin } => {
                let fin = fin.unwrap_or_else(maintenant_ms);
                let debut = debut.unwrap_or_else(|| {
                    let jour = Local.timestamp_millis_opt(fin).single().map_or_else(|| Local::now().date_naive(), |t| t.date_naive());
                    jour.and_hms_opt(0, 0, 0)
                        .and_then(|m| Local.from_local_datetime(&m).earliest())
                        .map_or(fin - 86_400_000, |t| t.timestamp_millis())
                });
                if debut >= fin {
                    return Err(ErreurApi::new(422, "« debut » doit précéder « fin »"));
                }
                let st = bilan::stats(&self.lignes_bilan(None, debut, fin));
                let fiches: Vec<bilan::Fiche> = self
                    .auts
                    .values()
                    .map(|x| {
                        let appareils = programme::appareils_decisions(&x.a.contenu["programme"], &x.a.meta);
                        bilan::Fiche {
                            id: x.a.meta.id.clone(),
                            etat: x.a.meta.etat.nom().to_string(),
                            prioritaire: x.a.meta.prioritaire,
                            verdict: self.observation_brouillon(&x.a.meta).map(|(v, r, _)| (v, r)),
                            publie: !appareils.is_empty(),
                            publiee_ms: appareils.into_iter().filter_map(|a| self.decisions.get(&(x.a.meta.id.clone(), a)).copied()).max(),
                        }
                    })
                    .collect();
                let brouillons: Vec<Value> = fiches
                    .iter()
                    .filter_map(|f| f.verdict.as_ref().map(|(v, r)| json!({"id": f.id, "verdict": v, "raison": r})))
                    .collect();
                Ok(json!({
                    "debut": debut, "fin": fin, "automatismes": st, "brouillons": brouillons,
                    "texte": bilan::texte(&fiches, &st, fin),
                }))
            }
            Requete::Historique { objet, cle, debut, fin, limite } => {
                let h = self.historique.as_ref().ok_or_else(|| ErreurApi::new(503, "historique des états indisponible"))?;
                Ok(json!({
                    "objet": objet,
                    "depuis": h.depuis(),
                    "jours_gardes": self.config.donnees.jours_historique,
                    "valeurs": h.lire(&objet, cle.as_deref(), debut, fin, limite.clamp(1, 10_000)),
                }))
            }
            Requete::ModeMaison { mode, par } => {
                if mode_maison::connu(&mode).is_none() || par.chars().count() > 40 {
                    return Err(ErreurApi::new(422, format!("mode « {mode} » refusé ({})", mode_maison::MODES.join(", "))));
                }
                self.fixer_mode(&mode, &par).map_err(|e| ErreurApi::new(503, e))?;
                Ok(json!({"mode": mode}))
            }
            Requete::EcrireLieux { lieux: v, qui } => {
                let l: Lieux = serde_json::from_value(v).map_err(|e| ErreurApi::new(422, format!("lieux : {e}")))?;
                l.valider().map_err(|e| ErreurApi::new(422, e))?;
                l.ecrire(&self.config.donnees.dossier.join("lieux.json")).map_err(|e| ErreurApi::new(500, e.to_string()))?;
                if let (Ok(avant), Ok(apres)) = (serde_json::to_value(&self.lieux), serde_json::to_value(&l)) {
                    if let Some(e) = changements::lieux(&avant, &apres, &qui, maintenant_ms()) {
                        self.publier_changement(e);
                    }
                }
                self.lieux = l;
                // Nom et lieu font partie de ce que lisent les programmes.
                let maintenant_s = maintenant_ms() / 1000;
                for o in self.catalogue.values() {
                    programme::noter(o, o.vue(&self.lieux, maintenant_s));
                }
                serde_json::to_value(&self.lieux).map_err(|e| ErreurApi::new(500, e.to_string()))
            }
            Requete::Liste => Ok(json!({
                "automatismes": self.auts.values().map(|x| self.fiche_aut(x)).collect::<Vec<_>>(),
                "erreurs": self.erreurs_fichiers.iter().map(|(f, e)| json!({"fichier": format!("{f}.json"), "erreur": e})).collect::<Vec<_>>(),
            })),
            Requete::Lire(id) => self.auts.get(&id).map(|x| x.a.contenu.clone()).ok_or_else(|| introuvable(&id)),
            Requete::Ecrire { contenu, origine, qui } => self.enregistrer(contenu, origine, &qui, None).await,
            Requete::Creer { contenu, qui } => {
                let id = contenu.pointer("/santuario/id").and_then(Value::as_str).unwrap_or_default().to_string();
                if self.auts.contains_key(&id) || automatisme::chemin(&self.config.dossier_automatismes(), &id).exists() {
                    return Err(ErreurApi::new(409, format!("l'automatisme « {id} » existe déjà")));
                }
                self.enregistrer(contenu, "editeur", &qui, None).await
            }
            Requete::Brouillon { contenu, demande, explication, qui } => self.brouillon(contenu, demande, explication, &qui).await,
            Requete::ChangerEtat { id, etat, qui } => {
                let x = self.auts.get(&id).ok_or_else(|| introuvable(&id))?;
                let avant = x.a.meta.etat;
                let mut contenu = x.a.contenu.clone();
                contenu["santuario"]["etat"] = json!(etat.nom());
                let r = self.enregistrer(contenu, "etat", &qui, None).await?;
                if let Some(x) = self.auts.get_mut(&id) {
                    x.suspendu = None;
                }
                if etat == Etat::Actif && avant != Etat::Actif {
                    self.publier_documents_du_programme(&id).await;
                }
                Ok(r)
            }
            Requete::Supprimer { id, qui } => {
                if !self.auts.contains_key(&id) {
                    return Err(introuvable(&id));
                }
                let dossier = self.config.dossier_automatismes();
                let corbeille = dossier.join("corbeille");
                std::fs::create_dir_all(&corbeille).map_err(|e| ErreurApi::new(500, e.to_string()))?;
                let ts = maintenant_ms();
                let fichier = format!("{id}-{ts}.json");
                std::fs::rename(automatisme::chemin(&dossier, &id), corbeille.join(&fichier))
                    .map_err(|e| ErreurApi::new(500, e.to_string()))?;
                if let Some(x) = self.auts.get(&id) {
                    let e = changements::automatisme(
                        &changements::Automatisme {
                            id: &id,
                            nom: &x.a.meta.nom,
                            avant: Some(&x.a.contenu),
                            apres: None,
                            version_avant: self.journal.versions(&id).first().and_then(|v| v["id"].as_i64()),
                            version_apres: None,
                            etat_avant: Some(x.a.meta.etat),
                            etat_apres: x.a.meta.etat,
                        },
                        &changements::Quoi::Supprime(fichier),
                        &qui,
                        ts,
                    );
                    self.publier_changement(e);
                }
                self.auts.remove(&id);
                self.documents_programmes.retain(|(a, _), _| a != &id);
                self.minuteries.retain(|(a, _), _| a != &id);
                self.persister_minuteries();
                self.synchroniser_programmes().await;
                Ok(json!({"id": id, "supprime": true}))
            }
            Requete::Simuler { contenu, declencheur, entree } => {
                let mut contenu = contenu;
                if contenu.get("santuario").is_none() {
                    contenu["santuario"] = json!({"id": "simulation", "nom": "Simulation"});
                }
                let a = automatisme::analyser(contenu).map_err(|e| ErreurApi::new(422, e))?;
                if a.genre == Genre::Programme {
                    return Err(ErreurApi::new(422, "simulation d'un programme : pas encore prise en charge (horloge simulée, F13)"));
                }
                let mut ctx = self.contexte(&a, declencheur.unwrap_or_else(|| json!({"type": "simulation"})));
                if let Some(e) = &entree {
                    fusion(&mut ctx, e);
                }
                let ev = self
                    .moteur
                    .evaluer(&format!("{}#sim", a.meta.id), a.empreinte, Arc::new(a.contenu.clone()), ctx.clone(), true)
                    .await
                    .map_err(|e| ErreurApi::new(422, e))?;
                let s = extraire(&ev);
                let actions = self.garder(&a, &s.actions, Mode::Simulation, 1);
                Ok(json!({
                    "entree": ctx, "sortie": ev.sortie, "effets": ev.effets, "actions": actions,
                    "minuteries": s.minuteries.iter().map(|(i, d)| json!({"id": i, "dans_s": d})).collect::<Vec<_>>(),
                    "annuler_minuteries": s.annuler, "variables": s.variables, "maison": s.maison,
                    "notifications": s.notifications, "note": s.note, "trace": ev.trace, "duree_us": ev.duree_us,
                }))
            }
            Requete::Tester(contenu) => {
                let (_, tests) = self.verifier(contenu).await?;
                Ok(json!({"tests": tests, "echecs": Self::echecs(&tests)}))
            }
            Requete::Relire => {
                self.relire();
                self.synchroniser_programmes().await;
                Ok(json!({
                    "automatismes": self.auts.len(),
                    "erreurs": self.erreurs_fichiers.iter().map(|(f, e)| json!({"fichier": format!("{f}.json"), "erreur": e})).collect::<Vec<_>>(),
                }))
            }
            Requete::Journal { automatisme, debut, fin, limite, details } => {
                Ok(Value::Array(self.journal.executions(automatisme.as_deref(), (debut, fin), limite.clamp(1, 1000), details)))
            }
            Requete::Versions(id) => Ok(Value::Array(self.journal.versions(&id))),
            Requete::Version { id, version } => {
                self.journal.version_contenu(&id, version).ok_or_else(|| ErreurApi::new(404, "version introuvable"))
            }
            Requete::Restaurer { id, version, qui } => {
                let contenu = self.journal.version_contenu(&id, version).ok_or_else(|| ErreurApi::new(404, "version introuvable"))?;
                self.enregistrer(contenu, "restauration", &qui, Some(version)).await
            }
            Requete::Direct(id) => {
                if !self.auts.contains_key(&id) {
                    return Err(introuvable(&id));
                }
                self.lm.lire(&id).await.map_err(|e| ErreurApi::new(409, e))
            }
            Requete::Courbe { id, bloc } => {
                let x = self.auts.get(&id).ok_or_else(|| introuvable(&id))?;
                let nom = x
                    .a
                    .contenu
                    .pointer(&format!("/programme/blocks/{bloc}/name"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| ErreurApi::new(404, format!("bloc « {bloc} » absent du programme")))?;
                if nom != "Chart" && nom != "MultiChart" {
                    return Err(ErreurApi::new(422, format!("bloc « {bloc} » : {nom} n'est pas une courbe")));
                }
                let u = logic_mesh::Uuid::parse_str(&bloc).map_err(|_| ErreurApi::new(422, "identifiant de bloc invalide"))?;
                let points: Vec<Value> = programme::courbe(&u)
                    .into_iter()
                    .map(|(t, v)| json!([t, v[0], v[1], v[2], v[3]]))
                    .collect();
                Ok(json!({"bloc": bloc, "points": points}))
            }
            Requete::Consigne { id, bloc, valeur, qui } => {
                let x = self.auts.get(&id).ok_or_else(|| introuvable(&id))?;
                let b = x
                    .a
                    .contenu
                    .get("programme")
                    .and_then(|p| p.get("blocks"))
                    .and_then(|bs| bs.get(&bloc))
                    .ok_or_else(|| ErreurApi::new(404, format!("bloc « {bloc} » absent du programme")))?;
                let nom = b.get("name").and_then(Value::as_str).unwrap_or("");
                if b.get("lib").and_then(Value::as_str) != Some("santuario") || !programme::COMMANDES.contains(&nom) {
                    return Err(ErreurApi::new(422, format!("bloc « {bloc} » : {nom} n'est pas un bloc de commande")));
                }
                if nom != "Button" {
                    programme::verifier_consigne(nom, &valeur).map_err(|e| ErreurApi::new(422, e))?;
                }
                if !self.programmes.contains_key(&id) {
                    return Err(ErreurApi::new(409, "programme arrêté (inactif ou suspendu) : consigne non appliquée"));
                }
                let u = logic_mesh::Uuid::parse_str(&bloc).map_err(|_| ErreurApi::new(422, "identifiant de bloc invalide"))?;
                let avant = programme::consigne_courante(&u)
                    .or_else(|| b.pointer("/editor/widget/config/value").cloned())
                    .filter(|_| nom != "Button");
                programme::ecrire_consigne(&u, nom, valeur.clone());
                let libelle = b.get("label").and_then(Value::as_str).unwrap_or(nom);
                if avant.as_ref() != Some(&valeur) {
                    let e = changements::consigne(
                        &changements::Consigne {
                            id: &id,
                            nom: &x.a.meta.nom,
                            bloc: &bloc,
                            libelle,
                            genre: nom,
                            avant: avant.as_ref(),
                            apres: &valeur,
                        },
                        x.a.meta.etat,
                        &qui,
                        maintenant_ms(),
                    );
                    self.publier_changement(e);
                }
                let note = format!("consigne « {libelle} » : {valeur} — {qui}");
                self.journal.execution(
                    &id,
                    x.a.meta.etat.nom(),
                    &json!({"type": "consigne", "bloc": bloc, "valeur": valeur}),
                    None,
                    None,
                    &json!([]),
                    Some(&note),
                    None,
                    None,
                );
                tracing::info!("programme {id} : {note}");
                Ok(json!({"bloc": bloc, "valeur": valeur}))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Actif,
    Observation,
    Simulation,
}

#[cfg(test)]
mod tests_relais {
    use super::{documents_recents, normaliser_document, relais_du, trace_de_decision, traces_instantane, traces_reprises, REPRISE_TRACES_MS};
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn trace_reprise_tant_que_la_decision_ne_change_pas() {
        let marche = json!({"action": "on", "target_temp": 20});
        let t = trace_de_decision(None, &marche, 1_798_286_400_000, 1);
        assert_eq!(t, "hr-1798286400000-1");
        assert!(socle::ident::trace_valide(&t));
        let p = (marche.clone(), t.clone());
        assert_eq!(trace_de_decision(Some(&p), &marche, 1_798_286_460_000, 2), t, "rappel de la même décision");
        assert_eq!(trace_de_decision(Some(&p), &json!({"action": "on", "target_temp": 22}), 1_798_286_470_000, 3), "hr-1798286470000-3");
    }

    #[test]
    fn traces_reprises_apres_un_court_arret() {
        let marche = json!({"action": "on", "target_temp": 20});
        let mut traces = HashMap::new();
        traces.insert(("shorai-31-programme".to_string(), "toshiba:Shorai-31".to_string()), (marche.clone(), "hr-1798286400000-1".to_string()));
        traces.insert(("x".to_string(), "y".to_string()), (json!(1), "pas une trace".to_string()));
        let arret = 1_798_286_500_000;
        let v = json!({"arret_ms": arret, "traces": traces_instantane(&traces)});
        let r = traces_reprises(&v, arret + 5_000);
        assert_eq!(r.len(), 1, "identifiant invalide écarté");
        let p = r.get(&("shorai-31-programme".to_string(), "toshiba:Shorai-31".to_string())).unwrap();
        assert_eq!(trace_de_decision(Some(p), &marche, arret + 6_000, 1), "hr-1798286400000-1", "même décision, même trace");
        assert!(traces_reprises(&v, arret + REPRISE_TRACES_MS).is_empty(), "arrêt trop long");
        assert!(traces_reprises(&v, arret - 1).is_empty(), "horloge revenue en arrière");
        assert!(traces_reprises(&json!({"arret_ms": arret}), arret + 5_000).is_empty(), "ancien fichier sans traces");
    }

    #[test]
    fn documents_publies_au_passage_en_actif() {
        let mut docs = HashMap::new();
        docs.insert(("p".to_string(), "s/b".to_string()), (json!({"x": 2}), 200_000));
        docs.insert(("p".to_string(), "s/a".to_string()), (json!({"x": 1}), 100_000));
        docs.insert(("p".to_string(), "s/vieux".to_string()), (json!({"x": 0}), 79_999));
        docs.insert(("autre".to_string(), "s/a".to_string()), (json!({"x": 9}), 200_000));
        let r = documents_recents(&docs, "p", 200_000);
        assert_eq!(r, vec![("s/a".to_string(), json!({"x": 1})), ("s/b".to_string(), json!({"x": 2}))], "plus de deux rappels : non republié");
        assert!(documents_recents(&docs, "absent", 200_000).is_empty());
    }

    #[test]
    fn document_normalise_pour_la_comparaison() {
        let retenu = json!({"budget_w": 900.0, "units": {"Shorai-33": {"suspended": null, "slots": [{"at": "00:00", "action": "off"}]}}});
        let compose = json!({"budget_w": 900, "units": {"Shorai-33": {"slots": [{"action": "off", "at": "00:00"}]}}});
        assert_eq!(normaliser_document(&retenu), normaliser_document(&compose));
        assert_ne!(normaliser_document(&json!({"budget_w": 900.5})), normaliser_document(&json!({"budget_w": 900})));
        assert_ne!(normaliser_document(&json!({"slots": [1, 2]})), normaliser_document(&json!({"slots": [2, 1]})), "ordre des créneaux");
    }

    #[test]
    fn relais_publie_au_changement_et_chaque_minute() {
        assert!(relais_du(None, "13.8", 0));
        let d = ("13.8".to_string(), 1_000);
        assert!(!relais_du(Some(&d), "13.8", 1_000 + 59_999), "inchangée depuis moins d'une minute");
        assert!(relais_du(Some(&d), "13.8", 1_000 + 60_000), "inchangée depuis une minute");
        assert!(relais_du(Some(&d), "13.9", 1_001), "changée");
    }
}
