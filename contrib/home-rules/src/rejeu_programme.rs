//! Rejeu d'un programme Logic-Mesh sur une période passée. Le programme tourne tel quel (ses
//! blocs, ses tables JDM, les consignes en service) dans un processus à part
//! (`home-rules rejeu-programme`), sur une horloge virtuelle : un runtime tokio au temps
//! arrêté, avancé d'un événement rejoué au suivant. Les programmes en service n'en voient
//! rien : catalogue, état des blocs et horloge sont ceux du processus de rejeu.
//!
//! Entrées rejouées : valeurs passées des objets (historique des états Matter et BLE, séries
//! de daly-bms-server, comme le rejeu des graphes), moyennes glissantes recalculées sur ces
//! valeurs, soleil de chaque jour, plans du planificateur gardés dans l'historique. Il en
//! sort les décisions (chaque changement, avec sa raison), les documents publiés, les actions
//! et la décision des garde-fous, les notifications : rien n'est envoyé.
//!
//! Limites, rendues dans le résultat : les blocs à mémoire partent vides (premier
//! chargement) ; l'effet des décisions n'est pas dans les valeurs rejouées (ce sont celles
//! mesurées) ; une clé sans série ni historique garde sa valeur actuelle. Précision : les
//! blocs se réveillent toutes les 5 s virtuelles au plus (`programme::scrutation`) et les
//! moyennes glissantes sont recalculées toutes les 30 s entre deux valeurs.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

use crate::historique;
use crate::moteur::Moteur;
use crate::programme;
use crate::rejeu::{self, Periode, Preparation};
use crate::runtime::Message;
use crate::sources::MoyennesRejeu;

/// Recalcul des moyennes glissantes entre deux valeurs (le service les recalcule à chaque
/// message, soit quelques secondes) : un seuil franchi par une moyenne l'est à 30 s près.
const PAS_MOYENNES_MS: i64 = 30_000;
/// Valeurs lues avant le début de la période : de quoi remplir les moyennes glissantes
/// (fenêtre de 15 min au plus dans les programmes en service).
pub const CHAUFFE_MS: i64 = 30 * 60_000;
/// Changements détaillés par appareil, par sujet et en tout pour les actions.
const LISTES_MAX: usize = 300;
/// Durée réelle au-delà de laquelle le processus de rejeu est arrêté.
const DUREE_MAX: Duration = Duration::from_secs(15 * 60);

/// Un objet lu par le programme : vue de départ (identité, valeurs avant le début de la
/// période), heure de sa mesure, fenêtres de ses moyennes glissantes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjetTravail {
    pub id: String,
    pub vue: Map<String, Value>,
    pub maj_ms: i64,
    #[serde(default)]
    pub moyennes: BTreeMap<String, Vec<u64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableTravail {
    pub bloc: String,
    pub id: String,
    pub version: i64,
    pub nom: String,
    pub etat: String,
    pub empreinte: u64,
    pub contenu: Value,
}

/// Ce que le service remet au processus de rejeu (JSON sur son entrée standard).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Travail {
    pub id: String,
    pub nom: String,
    /// Programme préparé (`programme::preparer`), blocs, tables et consignes en service.
    pub programme: Value,
    pub blocs: Vec<String>,
    pub tables: Vec<TableTravail>,
    pub etats: Vec<(String, Value)>,
    pub debut: i64,
    pub fin: i64,
    pub objets: Vec<ObjetTravail>,
    /// Changements (ms, objet, clés), dans l'ordre ; ceux d'avant `debut` remplissent les
    /// moyennes glissantes avant le chargement du programme.
    pub evenements: Vec<(i64, String, Map<String, Value>)>,
    /// Lever et coucher (s Unix) de chaque jour (« AAAA-MM-JJ »).
    pub soleil: BTreeMap<String, (i64, i64)>,
    /// Plans reçus (ms, appareil, plan ou `null`), dans l'ordre ; ceux d'avant `debut` donnent
    /// le plan de départ.
    pub plans: Vec<(i64, String, Value)>,
    /// Rôles de l'automatisme (rôle → objet) et garde-fous, pour juger les actions.
    pub roles: BTreeMap<String, String>,
    pub commandables: Vec<String>,
    pub proteges: Vec<String>,
}

fn texte_local(ts_ms: i64, format: &str) -> String {
    Local.timestamp_millis_opt(ts_ms).single().map(|t| t.format(format).to_string()).unwrap_or_default()
}

/// Contexte `soleil` à l'instant `t_ms` (même forme que celui du service).
fn soleil_a(soleil: &BTreeMap<String, (i64, i64)>, t_ms: i64) -> Value {
    let Some(n) = Local.timestamp_millis_opt(t_ms).single() else { return Value::Null };
    let Some((lever, coucher)) = soleil.get(&n.format("%Y-%m-%d").to_string()) else { return Value::Null };
    let hm = |t: i64| Local.timestamp_opt(t, 0).single().map_or(Value::Null, |d| json!(d.format("%H:%M").to_string()));
    json!({"jour": (*lever..*coucher).contains(&(t_ms / 1000)), "lever": hm(*lever), "coucher": hm(*coucher)})
}

/// Instants où le contexte `soleil` change : minuit, lever et coucher de chaque jour.
fn instants_soleil(soleil: &BTreeMap<String, (i64, i64)>, debut: i64, fin: i64) -> Vec<i64> {
    let mut v = Vec::new();
    for (jour, (lever, coucher)) in soleil {
        if let Some(minuit) = NaiveDate::parse_from_str(jour, "%Y-%m-%d")
            .ok()
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .and_then(|n| Local.from_local_datetime(&n).earliest())
        {
            v.push(minuit.timestamp_millis());
        }
        v.push(lever * 1000);
        v.push(coucher * 1000);
    }
    v.retain(|t| (debut..fin).contains(t));
    v.sort_unstable();
    v
}

struct Objet {
    vue: Map<String, Value>,
    maj_ms: i64,
    moyennes: MoyennesRejeu,
}

impl Objet {
    fn vue(&self, t_ms: i64) -> Value {
        let mut m = self.vue.clone();
        if !self.moyennes.vide() {
            self.moyennes.calculer(t_ms, &mut m);
        }
        Value::Object(m)
    }
}

#[derive(Default)]
struct Compte {
    decisions: BTreeMap<String, (usize, Vec<Value>, Option<Value>)>,
    publications: BTreeMap<String, (usize, Vec<Value>)>,
    actions: Vec<Value>,
    n_actions: usize,
    envoyees: usize,
    refusees: usize,
    par_objet: BTreeMap<String, BTreeMap<String, usize>>,
    notifications: Vec<String>,
    n_notifications: usize,
    tables: usize,
    erreurs: Vec<String>,
    n_erreurs: usize,
}

impl Compte {
    fn noter(&mut self, t: &Travail, ts: i64, m: Message) {
        let quand = texte_local(ts, "%d/%m %H:%M:%S");
        match m {
            Message::Decision { appareil, valeur, raison, change, .. } => {
                let d = self.decisions.entry(appareil).or_default();
                if !change {
                    return;
                }
                let valeur_changee = d.2.as_ref() != Some(&valeur);
                d.0 += 1;
                if d.1.len() < LISTES_MAX {
                    d.1.push(json!({"quand": quand, "ts": ts, "valeur": valeur, "raison": raison, "valeur_changee": valeur_changee}));
                }
                d.2 = Some(valeur);
            }
            Message::Publication { sujet, valeur, change, .. } => {
                let p = self.publications.entry(sujet).or_default();
                if change {
                    p.0 += 1;
                    if p.1.len() < LISTES_MAX {
                        p.1.push(json!({"quand": quand, "ts": ts, "valeur": valeur}));
                    }
                }
            }
            Message::Programme { actions, .. } => {
                for x in actions {
                    let role = x.get("objet").and_then(Value::as_str).unwrap_or_default().to_string();
                    let action = x.get("action").and_then(Value::as_str).unwrap_or_default().to_string();
                    let id = t.roles.get(&role).cloned().unwrap_or_else(|| role.clone());
                    let decision = if !id.contains(':') {
                        "refusée (rôle inconnu)"
                    } else if t.proteges.contains(&id) && matches!(action.as_str(), "off" | "toggle") {
                        "refusée (objet protégé)"
                    } else if !t.commandables.contains(&id) {
                        "refusée (objet non commandable)"
                    } else {
                        "envoyée"
                    };
                    self.n_actions += 1;
                    if decision == "envoyée" {
                        self.envoyees += 1;
                    } else {
                        self.refusees += 1;
                    }
                    *self.par_objet.entry(format!("{role} ({id})")).or_default().entry(action.clone()).or_default() += 1;
                    if self.actions.len() < LISTES_MAX {
                        let mut d = json!({"quand": quand, "ts": ts, "objet": role, "objet_id": id, "action": action, "decision": decision});
                        if let Some(v) = x.get("valeur").filter(|v| !v.is_null()) {
                            d["valeur"] = v.clone();
                        }
                        self.actions.push(d);
                    }
                }
            }
            Message::Notification { message, .. } => {
                self.n_notifications += 1;
                if self.notifications.len() < 10 {
                    self.notifications.push(format!("{} : {message}", texte_local(ts, "%d/%m %H:%M")));
                }
            }
            Message::Table { erreur, .. } => {
                self.tables += 1;
                if let Some(e) = erreur {
                    self.n_erreurs += 1;
                    if self.erreurs.len() < 5 {
                        self.erreurs.push(format!("{quand} : {e}"));
                    }
                }
            }
            _ => {}
        }
    }
}

enum Pas {
    Etat(usize),
    Plan(usize),
    Soleil,
    Moyennes,
}

/// Exécute un rejeu (processus `rejeu-programme`) ; le runtime au temps arrêté est créé ici.
pub fn executer(t: Travail) -> Result<Value, String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().map_err(|e| e.to_string())?;
    let local = tokio::task::LocalSet::new();
    local.block_on(&rt, executer_programme(t))
}

async fn executer_programme(t: Travail) -> Result<Value, String> {
    let reel = std::time::Instant::now();
    if t.fin <= t.debut {
        return Err("période vide".into());
    }
    programme::enregistrer_blocs()?;
    let premier = t.evenements.first().map_or(t.debut, |e| e.0).min(t.debut);
    if !programme::fixer_horloge_virtuelle(premier as u64) {
        return Err("horloge virtuelle déjà posée".into());
    }
    let origine = tokio::time::Instant::now();
    let instant = |ms: i64| origine + Duration::from_millis((ms - premier).max(0) as u64);
    programme::brancher_zen(Moteur::demarrer().map_err(|e| format!("moteur ZEN : {e}"))?);
    let (tx, mut rx) = mpsc::channel::<Message>(10_000);
    programme::brancher(tx);
    let compte = Rc::new(RefCell::new(Compte::default()));
    let travail = Rc::new(t);
    {
        let (compte, travail) = (compte.clone(), travail.clone());
        tokio::task::spawn_local(async move {
            while let Some(m) = rx.recv().await {
                compte.borrow_mut().noter(&travail, programme::maintenant_ms() as i64, m);
            }
        });
    }
    let t = travail;

    let mut objets: HashMap<String, Objet> = t
        .objets
        .iter()
        .map(|o| (o.id.clone(), Objet { vue: o.vue.clone(), maj_ms: o.maj_ms, moyennes: MoyennesRejeu::new(o.moyennes.clone()) }))
        .collect();
    let avec_moyennes: Vec<String> = objets.iter().filter(|(_, o)| !o.moyennes.vide()).map(|(id, _)| id.clone()).collect();
    for o in objets.values_mut() {
        let cles: Vec<(String, Value)> = o.vue.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (k, v) in cles {
            o.moyennes.ajouter(&k, premier, &v);
        }
    }

    // Pas de la période, dans l'ordre (à instant égal : valeurs, plans, soleil, moyennes).
    let mut pas: Vec<(i64, u8, Pas)> = Vec::new();
    pas.extend(t.evenements.iter().enumerate().map(|(i, e)| (e.0, 0, Pas::Etat(i))));
    pas.extend(t.plans.iter().enumerate().map(|(i, p)| (p.0.max(premier), 1, Pas::Plan(i))));
    pas.extend(instants_soleil(&t.soleil, t.debut, t.fin).into_iter().map(|x| (x, 2, Pas::Soleil)));
    if !avec_moyennes.is_empty() {
        let mut x = premier + PAS_MOYENNES_MS;
        while x < t.fin {
            pas.push((x, 3, Pas::Moyennes));
            x += PAS_MOYENNES_MS;
        }
    }
    pas.sort_by_key(|(x, ordre, _)| (*x, *ordre));
    let mut avertissements: Vec<String> = Vec::new();

    let mut charge: Option<programme::Charge> = None;
    let fixer = |objets: &HashMap<String, Objet>, id: &str, x: i64| {
        if let Some(o) = objets.get(id) {
            programme::noter_vue(id, o.vue(x), o.maj_ms / 1000);
        }
    };
    for o in &t.objets {
        fixer(&objets, &o.id, premier);
    }
    programme::fixer_soleil(soleil_a(&t.soleil, t.debut));

    for (x, _, p) in pas {
        if x >= t.fin {
            break;
        }
        // Le programme est chargé au début de la période, moyennes déjà remplies.
        if charge.is_none() && x >= t.debut {
            tokio::time::sleep_until(instant(t.debut)).await;
            charge = Some(charger(&t).await?);
        }
        tokio::time::sleep_until(instant(x)).await;
        match p {
            Pas::Etat(i) => {
                let (ts, id, cles) = &t.evenements[i];
                if let Some(o) = objets.get_mut(id) {
                    for (k, v) in cles {
                        o.vue.insert(k.clone(), v.clone());
                        o.moyennes.ajouter(k, *ts, v);
                    }
                    o.maj_ms = *ts;
                }
                fixer(&objets, id, *ts);
            }
            Pas::Plan(i) => {
                let (_, appareil, plan) = &t.plans[i];
                let octets = if plan.is_null() { Vec::new() } else { plan.to_string().into_bytes() };
                programme::noter_plan(appareil, &octets);
            }
            Pas::Soleil => programme::fixer_soleil(soleil_a(&t.soleil, x)),
            Pas::Moyennes => {
                for id in &avec_moyennes {
                    fixer(&objets, id, x);
                }
            }
        }
    }
    if charge.is_none() {
        tokio::time::sleep_until(instant(t.debut)).await;
        charge = Some(charger(&t).await?);
    }
    tokio::time::sleep_until(instant(t.fin)).await;
    if let Some(c) = charge {
        programme::arreter(c).await;
    }
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }

    for appareil in plans_appareils(&t.programme) {
        let premier_plan = t.plans.iter().filter(|p| p.1 == appareil && !p.2.is_null()).map(|p| p.0).min();
        match premier_plan {
            None => avertissements.push(format!(
                "aucun plan « {appareil} » gardé pour la période : le programme a tourné sans plan (plans gardés depuis le 26/12/2026)"
            )),
            Some(p) if p > t.debut + programme::PLAN_AGE_MAX_S * 1000 => avertissements.push(format!(
                "plans « {appareil} » gardés seulement depuis le {} : avant, le programme a tourné sans plan",
                texte_local(p, "%d/%m %H:%M")
            )),
            _ => {}
        }
    }
    let c = compte.borrow();
    let decisions: Map<String, Value> = c
        .decisions
        .iter()
        .map(|(a, (n, l, _))| (a.clone(), json!({"changements": n, "liste": l, "liste_tronquee": *n > l.len()})))
        .collect();
    let publications: Map<String, Value> = c
        .publications
        .iter()
        .map(|(s, (n, l))| (s.clone(), json!({"changements": n, "liste": l, "liste_tronquee": *n > l.len()})))
        .collect();
    if c.n_actions > 0 || !decisions.is_empty() {
        avertissements.push("les valeurs rejouées sont celles mesurées : l'effet des décisions et des actions simulées n'y figure pas".into());
    }
    avertissements.push("blocs à mémoire (délais, bascules, hystérésis) vides au début de la période, comme à un premier chargement".into());
    Ok(json!({
        "automatisme": {"id": t.id, "nom": t.nom},
        "genre": "programme",
        "decisions": decisions,
        "publications": publications,
        "actions": {
            "total": c.n_actions, "envoyees": c.envoyees, "refusees": c.refusees,
            "par_objet": c.par_objet, "liste": c.actions, "liste_tronquee": c.n_actions > c.actions.len(),
        },
        "notifications": {"total": c.n_notifications, "exemples": c.notifications},
        "tables": {"journalisees": c.tables, "erreurs": {"total": c.n_erreurs, "premieres": c.erreurs}},
        "avertissements": avertissements,
        "duree_calcul_s": (reel.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    }))
}

async fn charger(t: &Travail) -> Result<programme::Charge, String> {
    let blocs: Vec<logic_mesh::Uuid> = t.blocs.iter().filter_map(|b| logic_mesh::Uuid::parse_str(b).ok()).collect();
    let tables = t
        .tables
        .iter()
        .filter_map(|x| {
            Some((
                logic_mesh::Uuid::parse_str(&x.bloc).ok()?,
                Arc::new(programme::TableRef {
                    id: x.id.clone(),
                    version: x.version,
                    nom: x.nom.clone(),
                    etat: x.etat.clone(),
                    empreinte: x.empreinte,
                    contenu: Arc::new(x.contenu.clone()),
                }),
            ))
        })
        .collect();
    let etats = t.etats.iter().filter_map(|(b, e)| Some((logic_mesh::Uuid::parse_str(b).ok()?, e.clone()))).collect();
    let c = programme::charger(&t.id, t.programme.clone(), blocs, tables, etats).await.map_err(|e| format!("programme non chargé : {e}"))?;
    programme::armer();
    Ok(c)
}

/// Appareils des blocs `Plan` d'un programme (préparé ou non).
pub fn plans_appareils(p: &Value) -> Vec<String> {
    let mut v: Vec<String> = p
        .get("blocks")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|b| b.values())
        .filter(|b| b.get("name").and_then(Value::as_str) == Some("Plan"))
        .filter_map(|b| b.pointer("/inputs/appareil/value").and_then(Value::as_str).map(str::to_string))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Objets lus par un programme préparé : blocs `Entree` et objets des `DecisionTable`.
pub fn objets_lus(p: &Value) -> Vec<String> {
    let mut v = Vec::new();
    for b in p.get("blocks").and_then(Value::as_object).into_iter().flat_map(|b| b.values()) {
        match b.get("name").and_then(Value::as_str) {
            Some("Entree") => {
                if let Some(o) = b.pointer("/inputs/objet/value").and_then(Value::as_str) {
                    v.push(o.to_string());
                }
            }
            Some("DecisionTable") => {
                for paire in b.pointer("/inputs/objets/value").and_then(Value::as_str).unwrap_or("").split(',') {
                    let id = paire.split_once('=').map_or(paire, |(_, i)| i).trim();
                    if !id.is_empty() {
                        v.push(id.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    v.retain(|o| o.contains(':'));
    v.sort();
    v.dedup();
    v
}

/// Point d'entrée du processus `home-rules rejeu-programme` : travail sur l'entrée standard,
/// résultat (ou `{"erreur": …}`) sur la sortie standard.
pub fn ligne_de_commande() -> anyhow::Result<()> {
    let mut texte = String::new();
    std::io::stdin().read_to_string(&mut texte)?;
    let r = serde_json::from_str::<Travail>(&texte).map_err(|e| format!("travail illisible : {e}")).and_then(|t| {
        std::thread::Builder::new()
            .name("rejeu-programme".into())
            .spawn(move || executer(t))
            .map_err(|e| e.to_string())?
            .join()
            .unwrap_or_else(|_| Err("rejeu interrompu (panique)".into()))
    });
    let (sortie, ok) = match r {
        Ok(v) => (v, true),
        Err(e) => (json!({"erreur": e}), false),
    };
    let mut o = std::io::stdout().lock();
    o.write_all(sortie.to_string().as_bytes())?;
    o.flush()?;
    if !ok {
        std::process::exit(2);
    }
    Ok(())
}

/// Objet des plans d'un appareil dans l'historique (`santuario/plan/<appareil>`).
pub fn objet_plan(appareil: &str) -> String {
    format!("plan:{appareil}")
}

/// Rejeu d'un programme depuis le service : valeurs passées des objets lus (30 min de plus
/// avant le début pour les moyennes glissantes) et plans gardés, puis le processus de rejeu.
pub async fn rejouer(p: Preparation, daly: &str, periode: Periode) -> Result<Value, String> {
    let Some(mut t) = p.programme.clone() else {
        return Err("programme Logic-Mesh : travail de rejeu absent".into());
    };
    let periode = Periode { pas_s: rejeu::pas_de(periode), ..periode };
    let donnees = Periode { debut: periode.debut - CHAUFFE_MS, ..periode };
    let d = rejeu::collecter(&p.objets, p.historique.as_ref(), &[], daly, donnees).await?;
    let (depart, evenements, couverture, mut avertissements) = d.en_changements();
    let fenetres: HashMap<String, BTreeMap<String, Vec<u64>>> = t.objets.iter().map(|o| (o.id.clone(), o.moyennes.clone())).collect();
    t.objets = depart
        .into_iter()
        .map(|(id, (vue, maj))| ObjetTravail {
            moyennes: fenetres.get(&id).cloned().unwrap_or_default(),
            maj_ms: maj.unwrap_or(donnees.debut),
            id,
            vue,
        })
        .collect();
    t.evenements = evenements;
    t.debut = periode.debut;
    t.fin = periode.fin;
    t.soleil = p.soleil.iter().map(|(j, s)| (j.format("%Y-%m-%d").to_string(), *s)).collect();
    let appareils = plans_appareils(&t.programme);
    t.plans = Vec::new();
    if let (Some(h), false) = (&p.historique, appareils.is_empty()) {
        let objets: Vec<String> = appareils.iter().map(|a| objet_plan(a)).collect();
        let (initial, changements) =
            h.etats(&objets, donnees.debut, periode.fin, historique::LIGNES_MAX).map_err(|e| format!("historique des plans : {e}"))?;
        for l in initial.into_iter().chain(changements) {
            if let Some(a) = l.objet.strip_prefix("plan:") {
                t.plans.push((l.ts, a.to_string(), l.valeur));
            }
        }
        t.plans.sort_by_key(|x| x.0);
    }
    let mut r = lancer(&t).await?;
    if let Some(a) = r.get_mut("avertissements").and_then(Value::as_array_mut) {
        avertissements.extend(a.drain(..).filter_map(|x| x.as_str().map(str::to_string)));
    }
    if !p.a.meta.declencheurs.is_empty() {
        avertissements.push("déclencheurs du programme (bouton, heure…) non rejoués : ses blocs « Déclencheur » sont restés muets".into());
    }
    r["avertissements"] = json!(avertissements);
    r["couverture"] = json!(couverture);
    r["objets_partages"] = json!(p.autres);
    r["pas_s"] = json!(periode.pas_s);
    r["periode"] = json!({
        "debut": periode.debut, "fin": periode.fin,
        "texte": format!("du {} au {}", texte_local(periode.debut, "%d/%m %H:%M"), texte_local(periode.fin, "%d/%m %H:%M")),
        "jours": ((periode.fin - periode.debut) as f64 / 86_400_000.0 * 10.0).round() / 10.0,
    });
    Ok(r)
}

/// Lance le processus de rejeu (même exécutable, priorité basse) et lit son résultat.
pub async fn lancer(t: &Travail) -> Result<Value, String> {
    let exe = std::env::current_exe().map_err(|e| format!("exécutable introuvable : {e}"))?;
    let mut cmd = if cfg!(unix) {
        let mut c = tokio::process::Command::new("nice");
        c.arg("-n").arg("15").arg(&exe);
        c
    } else {
        tokio::process::Command::new(&exe)
    };
    cmd.arg("rejeu-programme")
        .env("RUST_LOG", "warn")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut enfant = cmd.spawn().map_err(|e| format!("rejeu non lancé : {e}"))?;
    let entree = serde_json::to_vec(t).map_err(|e| e.to_string())?;
    let mut stdin = enfant.stdin.take().ok_or("entrée du rejeu indisponible")?;
    let ecrire = async move {
        use tokio::io::AsyncWriteExt;
        stdin.write_all(&entree).await?;
        stdin.shutdown().await
    };
    let (ecrit, sortie) = tokio::time::timeout(DUREE_MAX, async { tokio::join!(ecrire, enfant.wait_with_output()) })
        .await
        .map_err(|_| format!("rejeu arrêté après {} min", DUREE_MAX.as_secs() / 60))?;
    ecrit.map_err(|e| format!("entrée du rejeu : {e}"))?;
    let sortie = sortie.map_err(|e| format!("rejeu : {e}"))?;
    let v: Value = serde_json::from_slice(&sortie.stdout).map_err(|_| {
        let e = String::from_utf8_lossy(&sortie.stderr);
        format!("rejeu sans résultat ({}) : {}", sortie.status, e.lines().last().unwrap_or(""))
    })?;
    match v.get("erreur").and_then(Value::as_str) {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objets_et_plans_d_un_programme() {
        let p = json!({"blocks": {
            "a": {"name": "Entree", "lib": "santuario", "inputs": {"objet": {"value": "toshiba:Shorai-31"}, "cle": {"value": "x"}}},
            "b": {"name": "DecisionTable", "lib": "santuario", "inputs": {"objets": {"value": "clim=toshiba:Shorai-31,budget=toshiba:budget,x=role"}}},
            "c": {"name": "Plan", "lib": "santuario", "inputs": {"appareil": {"value": "shorai"}}},
            "d": {"name": "Plan", "lib": "santuario", "inputs": {"appareil": {"value": "shorai"}}},
        }});
        assert_eq!(objets_lus(&p), vec!["toshiba:Shorai-31".to_string(), "toshiba:budget".to_string()]);
        assert_eq!(plans_appareils(&p), vec!["shorai".to_string()]);
    }

    #[test]
    fn soleil_minuit_lever_coucher() {
        let d = Local.with_ymd_and_hms(2026, 12, 24, 0, 0, 0).unwrap().timestamp_millis();
        let lever = d / 1000 + 8 * 3600;
        let coucher = d / 1000 + 17 * 3600;
        let s = BTreeMap::from([("2026-12-24".to_string(), (lever, coucher))]);
        assert_eq!(instants_soleil(&s, d, d + 86_400_000), vec![d, lever * 1000, coucher * 1000]);
        assert_eq!(soleil_a(&s, d + 9 * 3_600_000)["jour"], json!(true));
        assert_eq!(soleil_a(&s, d + 18 * 3_600_000)["jour"], json!(false));
    }
}
