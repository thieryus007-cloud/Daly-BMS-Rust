//! Rejeu d'un graphe sur une période passée (N derniers jours) : les états des objets de ses
//! rôles (séries de daly-bms-server, historique des objets Matter et BLE de `historique.rs`),
//! les appuis de boutons, les heures, le soleil, les intervalles et ses propres minuteries sont
//! rejoués dans l'ordre ; à chaque déclencheur, le graphe est évalué par le moteur en service,
//! comme en production, sans rien exécuter. Il en sort les actions qu'il aurait demandées,
//! leur décision (envoyée, refusée par un garde-fou), leur nombre par heure et par jour, et les
//! automatismes qui partagent les mêmes objets.
//!
//! Limites, rendues dans le résultat : les états rejoués sont ceux mesurés (l'effet des actions
//! simulées n'y figure pas) ; une clé sans série ni historique garde sa valeur actuelle ; les
//! programmes Logic-Mesh (continus, minuteries et blocs à mémoire) ne sont pas rejoués.
//!
//! Le rejeu tourne hors de la tâche du runtime : il ne retient ni les messages MQTT ni les
//! automatismes en service. Une évaluation à la fois est envoyée au moteur, à la suite des
//! évaluations de production.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use serde_json::{json, Map, Value};

use crate::automatisme::{self, Automatisme, Declencheur, Execution, Genre, EVENEMENTS_PAR_DEFAUT};
use crate::historique::{self, Historique};
use crate::moteur::Moteur;

/// Période la plus longue d'un rejeu.
pub const JOURS_MAX: i64 = 14;
/// Évaluations au plus : au-delà, le rejeu s'arrête et le dit.
const EVALUATIONS_MAX: usize = 100_000;
/// Actions détaillées dans le résultat (toutes sont comptées).
const ACTIONS_LISTEES: usize = 200;
/// Points par série : limite de `query_range` de daly-bms-server.
const POINTS_PAR_SERIE_MAX: i64 = 10_000;

/// Un objet d'un rôle, tel que le runtime le connaît au moment du rejeu.
#[derive(Debug, Clone)]
pub struct ObjetRejeu {
    pub role: String,
    pub id: String,
    /// Vue actuelle : identité et lieu, et valeur des clés sans série ni historique.
    pub vue: Value,
    /// Clés avec une série dans daly-bms-server : (clé, expression PromQL).
    pub series: Vec<(String, String)>,
    /// Objet Matter ou BLE : états lus dans l'historique de home-rules.
    pub historise: bool,
    pub commandable: bool,
    pub protege: bool,
}

/// Ce que le runtime fournit au rejeu (lu en une fois dans sa tâche).
pub struct Preparation {
    pub a: Automatisme,
    pub objets: Vec<ObjetRejeu>,
    pub variables: Value,
    pub maison: Value,
    /// Lever et coucher (s Unix) de chaque jour de la période, si le lieu est configuré.
    pub soleil: BTreeMap<NaiveDate, (i64, i64)>,
    /// Automatismes non inactifs qui utilisent aussi un objet de ce graphe.
    pub autres: Vec<Value>,
    pub evaluations_par_minute: usize,
    pub historique: Option<Arc<Historique>>,
    /// Programme Logic-Mesh : ce que le processus de rejeu reçoit, sans les valeurs passées.
    pub programme: Option<crate::rejeu_programme::Travail>,
}

#[derive(Debug, Clone, Copy)]
pub struct Periode {
    pub debut: i64,
    pub fin: i64,
    pub pas_s: u32,
}

enum Evt {
    /// Changements d'un objet au même instant.
    Etat { objet: String, valeurs: Vec<(String, Value)> },
    Appui { objet: String, appui: Value },
    /// Heure, soleil ou intervalle : le déclencheur tel que le runtime le donne.
    Temps(Value),
}

fn texte_local(ts_ms: i64, format: &str) -> String {
    Local.timestamp_millis_opt(ts_ms).single().map(|t| t.format(format).to_string()).unwrap_or_default()
}

/// Contexte « maintenant » à l'instant rejoué (même forme que `runtime::maintenant_json`).
fn maintenant_a(ts_ms: i64) -> Value {
    let Some(n) = Local.timestamp_millis_opt(ts_ms).single() else { return Value::Null };
    json!({
        "iso": n.to_rfc3339(),
        "date": n.format("%Y-%m-%d").to_string(),
        "heure": n.hour(),
        "minute": n.minute(),
        "jour": n.weekday().number_from_monday(),
        "ts": n.timestamp(),
    })
}

fn soleil_a(soleil: &BTreeMap<NaiveDate, (i64, i64)>, ts_ms: i64) -> Value {
    let Some(n) = Local.timestamp_millis_opt(ts_ms).single() else { return Value::Null };
    let Some((lever, coucher)) = soleil.get(&n.date_naive()) else { return Value::Null };
    let hm = |t: i64| Local.timestamp_opt(t, 0).single().map_or(Value::Null, |d| json!(d.format("%H:%M").to_string()));
    json!({"jour": (*lever..*coucher).contains(&(ts_ms / 1000)), "lever": hm(*lever), "coucher": hm(*coucher)})
}

/// Première série renvoyée par `query_range` : `[(ts_ms, valeur)]`, changements seulement.
async fn serie(client: &reqwest::Client, base: &str, expr: &str, p: Periode) -> Result<(Vec<(i64, f64)>, usize), String> {
    let rep = client
        .get(format!("{}/api/v1/query_range", base.trim_end_matches('/')))
        .query(&[
            ("query", expr.to_string()),
            ("start", (p.debut / 1000).to_string()),
            ("end", ((p.fin / 1000) - i64::from(p.pas_s)).max(p.debut / 1000).to_string()),
            ("step", p.pas_s.to_string()),
        ])
        .send()
        .await
        .map_err(|e| format!("historique injoignable : {}", e.without_url()))?;
    let corps: Value = rep.json().await.map_err(|e| format!("réponse illisible : {}", e.without_url()))?;
    if corps.get("status").and_then(Value::as_str) != Some("success") {
        return Err(corps.get("error").and_then(Value::as_str).unwrap_or("erreur de l'historique").to_string());
    }
    let resultats = corps.pointer("/data/result").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut v: Vec<(i64, f64)> = Vec::new();
    for x in resultats.first().and_then(|r| r.get("values")).and_then(Value::as_array).into_iter().flatten() {
        let (Some(ts), Some(val)) = (x.get(0).and_then(Value::as_f64), x.get(1).and_then(Value::as_str).and_then(|s| s.parse::<f64>().ok())) else {
            continue;
        };
        if !val.is_finite() || v.last().is_some_and(|(_, d)| *d == val) {
            continue;
        }
        v.push(((ts * 1000.0).round() as i64, val));
    }
    Ok((v, resultats.len()))
}

/// Instants des déclencheurs horaires de la période.
fn instants_temps(a: &Automatisme, soleil: &BTreeMap<NaiveDate, (i64, i64)>, p: Periode) -> Vec<(i64, Value)> {
    let mut v = Vec::new();
    let (Some(d0), Some(d1)) = (Local.timestamp_millis_opt(p.debut).single(), Local.timestamp_millis_opt(p.fin).single()) else {
        return v;
    };
    let jours: Vec<NaiveDate> = d0.date_naive().iter_days().take_while(|d| *d <= d1.date_naive()).collect();
    for d in &a.meta.declencheurs {
        match d {
            Declencheur::Heure { a: hm, jours: js } => {
                let Some((h, m)) = automatisme::heure_minute(hm) else { continue };
                for j in &jours {
                    if !js.is_empty() && !js.contains(&j.weekday().number_from_monday()) {
                        continue;
                    }
                    let Some(n) = j.and_hms_opt(h, m, 0) else { continue };
                    if let Some(t) = Local.from_local_datetime(&n).earliest() {
                        v.push((t.timestamp_millis(), json!({"type": "heure", "a": hm})));
                    }
                }
            }
            Declencheur::Soleil { evenement, decalage_min } => {
                for j in &jours {
                    let Some((lever, coucher)) = soleil.get(j) else { continue };
                    let base = if evenement == "lever" { *lever } else { *coucher };
                    v.push(((base + decalage_min * 60) * 1000, json!({"type": "soleil", "evenement": evenement, "decalage_min": decalage_min})));
                }
            }
            Declencheur::Intervalle { secondes } if *secondes > 0 => {
                let pas = i64::try_from(*secondes).unwrap_or(i64::MAX / 4).saturating_mul(1000);
                let mut t = p.debut + pas;
                while t < p.fin {
                    v.push((t, json!({"type": "intervalle", "secondes": secondes})));
                    t += pas;
                }
            }
            _ => {}
        }
    }
    v.retain(|(t, _)| (p.debut..p.fin).contains(t));
    v
}

/// État rejoué des objets : valeurs et instant du dernier changement de chacun.
struct Etats {
    valeurs: HashMap<String, Map<String, Value>>,
    maj: HashMap<String, i64>,
    identite: HashMap<String, Map<String, Value>>,
}

impl Etats {
    fn vue(&self, id: &str, t: i64) -> Value {
        let mut m = self.identite.get(id).cloned().unwrap_or_default();
        if let Some(v) = self.valeurs.get(id) {
            m.extend(v.clone());
        }
        m.insert("age_s".into(), json!(self.maj.get(id).map_or(0, |x| ((t - x) / 1000).max(0))));
        Value::Object(m)
    }
}

#[derive(Default)]
struct Compte {
    evaluations: usize,
    erreurs: Vec<String>,
    n_erreurs: usize,
    declenchements: BTreeMap<String, usize>,
    ignores: usize,
    actions: Vec<Value>,
    n_actions: usize,
    envoyees: usize,
    refusees: usize,
    par_objet: BTreeMap<String, BTreeMap<String, usize>>,
    par_heure: BTreeMap<String, usize>,
    par_jour: BTreeMap<String, (usize, usize)>,
    notifications: Vec<String>,
    n_notifications: usize,
    suspension: Option<Value>,
    recentes: VecDeque<i64>,
}

struct Contexte<'a> {
    p: &'a Preparation,
    moteur: &'a Moteur,
    contenu: Arc<Value>,
    roles: HashMap<String, &'a ObjetRejeu>,
    variables: Value,
    maison: Value,
    minuteries: BTreeMap<String, i64>,
    attentes: HashMap<(usize, String), (i64, Value)>,
    c: Compte,
}

fn fusion(base: &mut Value, dessus: &Map<String, Value>) {
    if let Some(b) = base.as_object_mut() {
        for (k, v) in dessus {
            b.insert(k.clone(), v.clone());
        }
    }
}

impl Contexte<'_> {
    async fn declencher(&mut self, etats: &Etats, t: i64, decl: Value) {
        if self.c.suspension.is_some() || self.c.evaluations >= EVALUATIONS_MAX {
            return;
        }
        let genre = decl.get("type").and_then(Value::as_str).unwrap_or("?").to_string();
        if genre != "minuterie" && !self.minuteries.is_empty() {
            match self.p.a.meta.execution {
                Execution::Unique => {
                    self.c.ignores += 1;
                    return;
                }
                Execution::Redemarrer => self.minuteries.clear(),
                Execution::File => {}
            }
        }
        // Même débit que le runtime : au-delà, l'automatisme aurait été suspendu.
        self.c.recentes.retain(|x| t - x < 60_000);
        if self.c.recentes.len() >= self.p.evaluations_par_minute {
            self.c.suspension = Some(json!({
                "quand": texte_local(t, "%d/%m %H:%M:%S"),
                "raison": format!("plus de {} évaluations par minute : l'automatisme aurait été suspendu", self.p.evaluations_par_minute),
            }));
            return;
        }
        self.c.recentes.push_back(t);
        *self.c.declenchements.entry(genre.clone()).or_default() += 1;
        let mut objets = Map::new();
        for (role, o) in &self.roles {
            objets.insert(role.clone(), etats.vue(&o.id, t));
        }
        let p: &Preparation = self.p;
        let a = &p.a;
        let entree = json!({
            "declencheur": decl,
            "maintenant": maintenant_a(t),
            "soleil": soleil_a(&self.p.soleil, t),
            "objets": objets,
            "variables": self.variables,
            "maison": self.maison,
            "automatisme": {"id": a.meta.id, "nom": a.meta.nom, "etat": "observation"},
        });
        self.c.evaluations += 1;
        let jour = texte_local(t, "%Y-%m-%d");
        self.c.par_jour.entry(jour.clone()).or_default().1 += 1;
        let ev = match self.moteur.evaluer(&format!("rejeu#{}", a.meta.id), a.empreinte, self.contenu.clone(), entree, false).await {
            Ok(ev) => ev,
            Err(e) => {
                self.c.n_erreurs += 1;
                if self.c.erreurs.len() < 5 {
                    self.c.erreurs.push(format!("{} : {e}", texte_local(t, "%d/%m %H:%M:%S")));
                }
                return;
            }
        };
        let s = crate::runtime::extraire(&ev);
        fusion(&mut self.variables, &s.variables);
        fusion(&mut self.maison, &s.maison);
        for id in &s.annuler {
            self.minuteries.remove(id);
        }
        for (id, d) in &s.minuteries {
            self.minuteries.insert(id.clone(), t + i64::try_from(*d).unwrap_or(i64::MAX / 4).saturating_mul(1000));
        }
        for x in &s.actions {
            let role = x.get("objet").and_then(Value::as_str).unwrap_or_default().to_string();
            let action = x.get("action").and_then(Value::as_str).unwrap_or_default().to_string();
            let objet = self.roles.get(&role).copied();
            // Action de groupe (genre et zone) : ses cibles sont choisies en service.
            let groupe = role.is_empty() && (x.get("zone").is_some() || x.get("genre").is_some());
            let id = if groupe {
                let champ = |k: &str| x.get(k).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
                format!("groupe : {} {}", champ("genre"), champ("zone")).trim_end().to_string()
            } else {
                objet.map_or_else(|| a.meta.resoudre(&role).unwrap_or_else(|| role.clone()), |o| o.id.clone())
            };
            let decision = match objet {
                None if groupe => "envoyée (groupe : cibles choisies en service)",
                None if !id.contains(':') => "refusée (rôle inconnu)",
                Some(o) if o.protege && matches!(action.as_str(), "off" | "toggle") => "refusée (objet protégé)",
                Some(o) if !o.commandable => "refusée (objet non commandable)",
                None => "refusée (objet hors des rôles)",
                _ => "envoyée",
            };
            self.c.n_actions += 1;
            if decision.starts_with("envoyée") {
                self.c.envoyees += 1;
                *self.c.par_heure.entry(texte_local(t, "%Y-%m-%d %H:00")).or_default() += 1;
                self.c.par_jour.entry(jour.clone()).or_default().0 += 1;
            } else {
                self.c.refusees += 1;
            }
            *self.c.par_objet.entry(format!("{role} ({id})")).or_default().entry(action.clone()).or_default() += 1;
            if self.c.actions.len() < ACTIONS_LISTEES {
                let mut d = json!({
                    "quand": texte_local(t, "%d/%m %H:%M:%S"), "ts": t, "objet": role, "objet_id": id,
                    "action": action, "decision": decision, "declencheur": genre,
                });
                if let Some(v) = x.get("valeur") {
                    d["valeur"] = v.clone();
                }
                self.c.actions.push(d);
            }
        }
        for m in &s.notifications {
            self.c.n_notifications += 1;
            if self.c.notifications.len() < 5 {
                self.c.notifications.push(format!("{} : {m}", texte_local(t, "%d/%m %H:%M")));
            }
        }
    }

    /// Changement d'état d'un objet : déclencheurs `etat` (même logique que le runtime).
    async fn changement(&mut self, etats: &Etats, t: i64, objet: &str, ancien: &Value, nouveau: &Value) {
        let p: &Preparation = self.p;
        let mut cibles = Vec::new();
        for (i, d) in p.a.meta.declencheurs.iter().enumerate() {
            let Declencheur::Etat { objet: role, cle, egal, au_dessus, en_dessous, pendant_s } = d else { continue };
            if p.a.meta.resoudre(role).as_deref() != Some(objet) {
                continue;
            }
            let lire = |v: &Value| -> Value {
                match cle {
                    Some(c) => crate::objets::valeur(v, c).cloned().unwrap_or(Value::Null),
                    None => {
                        let mut v = v.clone();
                        if let Some(o) = v.as_object_mut() {
                            o.remove("age_s");
                        }
                        v
                    }
                }
            };
            let (avant, apres) = (lire(ancien), lire(nouveau));
            let avec_condition = egal.is_some() || au_dessus.is_some() || en_dessous.is_some();
            let tient = |v: &Value| {
                egal.as_ref().is_none_or(|e| automatisme::egaux(e, v))
                    && au_dessus.is_none_or(|x| v.as_f64().is_some_and(|y| y > x))
                    && en_dessous.is_none_or(|x| v.as_f64().is_some_and(|y| y < x))
            };
            let cle_attente = (i, objet.to_string());
            let decl = json!({"type": "etat", "objet": role, "objet_id": objet, "cle": cle, "valeur": apres, "avant": avant});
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
                    let echeance = t + i64::try_from(*s).unwrap_or(i64::MAX / 4).saturating_mul(1000);
                    self.attentes.insert(cle_attente, (echeance, decl));
                }
                _ => cibles.push(decl),
            }
        }
        for decl in cibles {
            self.declencher(etats, t, decl).await;
        }
    }

    async fn appui(&mut self, etats: &Etats, t: i64, objet: &str, appui: &Value) {
        let evenement = appui.get("evenement").and_then(Value::as_str).unwrap_or_default();
        let p: &Preparation = self.p;
        for d in &p.a.meta.declencheurs {
            let Declencheur::Evenement { objet: role, canal, bouton, geste, evenements } = d else { continue };
            if p.a.meta.resoudre(role).as_deref() != Some(objet) {
                continue;
            }
            let ev_ok = match evenements {
                Some(l) => l.iter().any(|e| e == evenement),
                None => EVENEMENTS_PAR_DEFAUT.contains(&evenement),
            };
            let ok = ev_ok
                && canal.is_none_or(|c| appui.get("canal").and_then(Value::as_u64) == Some(c))
                && bouton.is_none_or(|b| appui.get("bouton").and_then(Value::as_u64) == Some(b))
                && geste.as_ref().is_none_or(|g| appui.get("geste").and_then(Value::as_str) == Some(g.as_str()));
            if ok {
                let mut decl = appui.clone();
                if let Some(o) = decl.as_object_mut() {
                    o.insert("type".into(), json!("evenement"));
                    o.insert("objet".into(), json!(role));
                    o.insert("objet_id".into(), json!(objet));
                }
                self.declencher(etats, t, decl).await;
                break;
            }
        }
    }
}

/// Valeurs passées des objets : état de départ, changements dans l'ordre (historique des
/// états Matter et BLE, séries de daly-bms-server), appuis des `boutons`, et couverture.
pub(crate) struct Donnees {
    etats: Etats,
    evenements: Vec<(i64, Evt)>,
    couverture: Vec<Value>,
    avertissements: Vec<String>,
}

impl Donnees {
    /// Pour le rejeu d'un programme : vue de départ et heure de sa mesure par objet,
    /// changements dans l'ordre, couverture et avertissements (les appuis sont écartés).
    pub(crate) fn en_changements(self) -> (HashMap<String, (Map<String, Value>, Option<i64>)>, Vec<(i64, String, Map<String, Value>)>, Vec<Value>, Vec<String>) {
        let mut depart = HashMap::new();
        for (id, identite) in self.etats.identite {
            let mut vue = identite;
            if let Some(v) = self.etats.valeurs.get(&id) {
                vue.extend(v.clone());
            }
            depart.insert(id.clone(), (vue, self.etats.maj.get(&id).copied()));
        }
        let evenements = self
            .evenements
            .into_iter()
            .filter_map(|(t, e)| match e {
                Evt::Etat { objet, valeurs } => Some((t, objet, valeurs.into_iter().collect())),
                _ => None,
            })
            .collect();
        (depart, evenements, self.couverture, self.avertissements)
    }
}

/// Pas des séries d'une période : assez grand pour rester sous la limite de `query_range`.
pub(crate) fn pas_de(periode: Periode) -> u32 {
    let duree_s = (periode.fin - periode.debut) / 1000;
    let pas_min = u32::try_from((duree_s + POINTS_PAR_SERIE_MAX - 1) / POINTS_PAR_SERIE_MAX).unwrap_or(u32::MAX);
    periode.pas_s.max(pas_min).max(10)
}

pub(crate) async fn collecter(
    objets: &[ObjetRejeu],
    historique: Option<&Arc<Historique>>,
    boutons: &[String],
    daly: &str,
    periode: Periode,
) -> Result<Donnees, String> {
    let mut avertissements: Vec<String> = Vec::new();
    let mut couverture = Vec::new();
    let mut etats = Etats { valeurs: HashMap::new(), maj: HashMap::new(), identite: HashMap::new() };
    let mut evenements: Vec<(i64, Evt)> = Vec::new();

    for o in objets {
        let mut identite = Map::new();
        let mut valeurs = Map::new();
        for (k, v) in o.vue.as_object().into_iter().flatten() {
            if ["id", "nom", "genre", "lieu", "etage"].contains(&k.as_str()) {
                identite.insert(k.clone(), v.clone());
            } else if k != "age_s" {
                valeurs.insert(k.clone(), v.clone());
            }
        }
        etats.identite.insert(o.id.clone(), identite);
        etats.valeurs.insert(o.id.clone(), valeurs);
    }

    // Historique des états : objets Matter et BLE, et clés sans série des objets de la
    // configuration.
    let ids: Vec<String> = objets.iter().map(|o| o.id.clone()).collect();
    let mut changements_par_objet: HashMap<String, usize> = HashMap::new();
    let mut depuis_par_objet: HashMap<String, i64> = HashMap::new();
    let mut cles_historique: HashMap<String, BTreeSet<String>> = HashMap::new();
    if !ids.is_empty() {
        match historique {
            None if objets.iter().any(|o| o.historise) => {
                avertissements.push("historique des états indisponible : les valeurs actuelles des objets Matter et BLE sont gardées".into())
            }
            None => {}
            Some(h) => {
                let (initial, chg) = h.etats(&ids, periode.debut, periode.fin, historique::LIGNES_MAX).map_err(|e| format!("historique : {e}"))?;
                if chg.len() >= historique::LIGNES_MAX {
                    avertissements.push(format!("plus de {} changements : rejeu tronqué", historique::LIGNES_MAX));
                }
                for l in initial.iter().chain(&chg) {
                    cles_historique.entry(l.objet.clone()).or_default().insert(l.cle.clone());
                }
                for l in initial {
                    depuis_par_objet.entry(l.objet.clone()).and_modify(|x| *x = (*x).min(l.ts)).or_insert(l.ts);
                    if let Some(v) = etats.valeurs.get_mut(&l.objet) {
                        v.insert(l.cle, l.valeur);
                    }
                    etats.maj.insert(l.objet.clone(), periode.debut);
                }
                let mut groupe: Option<(i64, String, Vec<(String, Value)>)> = None;
                for l in chg {
                    *changements_par_objet.entry(l.objet.clone()).or_default() += 1;
                    depuis_par_objet.entry(l.objet.clone()).or_insert(l.ts);
                    match &mut groupe {
                        Some((t, o, v)) if *t == l.ts && *o == l.objet => v.push((l.cle, l.valeur)),
                        _ => {
                            if let Some((t, o, v)) = groupe.take() {
                                evenements.push((t, Evt::Etat { objet: o, valeurs: v }));
                            }
                            groupe = Some((l.ts, l.objet, vec![(l.cle, l.valeur)]));
                        }
                    }
                }
                if let Some((t, o, v)) = groupe {
                    evenements.push((t, Evt::Etat { objet: o, valeurs: v }));
                }
                for x in h.appuis(boutons, periode.debut, periode.fin, historique::LIGNES_MAX).map_err(|e| format!("historique : {e}"))? {
                    evenements.push((x.ts, Evt::Appui { objet: x.objet, appui: x.appui }));
                }
            }
        }
    }

    // Séries de daly-bms-server.
    let client = reqwest::Client::builder().timeout(Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
    let mut lues_par_objet: HashMap<String, Vec<String>> = HashMap::new();
    for o in objets {
        for (cle, expr) in &o.series {
            match serie(&client, daly, expr, periode).await {
                Ok((valeurs, n)) => {
                    if n > 1 {
                        avertissements.push(format!("{} / {cle} : {n} séries, la première est rejouée", o.id));
                    }
                    lues_par_objet.entry(o.id.clone()).or_default().push(cle.clone());
                    *changements_par_objet.entry(o.id.clone()).or_default() += valeurs.len();
                    let mut it = valeurs.into_iter();
                    if let Some((t0, v0)) = it.next() {
                        depuis_par_objet.entry(o.id.clone()).and_modify(|x| *x = (*x).min(t0)).or_insert(t0);
                        if let Some(v) = etats.valeurs.get_mut(&o.id) {
                            v.insert(cle.clone(), json!(v0));
                        }
                        etats.maj.insert(o.id.clone(), t0);
                    }
                    for (t, v) in it {
                        evenements.push((t, Evt::Etat { objet: o.id.clone(), valeurs: vec![(cle.clone(), json!(v))] }));
                    }
                }
                Err(e) => avertissements.push(format!("{} / {cle} : série illisible ({e}), valeur actuelle gardée", o.id)),
            }
        }
    }

    for o in objets {
        let historique_lu = o.historise || cles_historique.contains_key(&o.id);
        let source = match (lues_par_objet.contains_key(&o.id), historique_lu) {
            (true, true) => "séries de daly-bms-server et historique des états de home-rules",
            (true, false) => "séries de daly-bms-server",
            (false, true) => "historique des états de home-rules",
            (false, false) => "aucune : valeurs actuelles",
        };
        let mut x = json!({
            "role": o.role, "objet": o.id, "source": source,
            "changements": changements_par_objet.get(&o.id).copied().unwrap_or(0),
        });
        if let Some(cles) = lues_par_objet.get(&o.id) {
            x["cles"] = json!(cles);
        }
        if let Some(cles) = cles_historique.get(&o.id).filter(|_| !o.historise) {
            x["cles_historique"] = json!(cles);
        }
        match depuis_par_objet.get(&o.id) {
            Some(d) if *d > periode.debut + 3_600_000 => {
                x["remarque"] = json!(format!("données depuis le {} seulement", texte_local(*d, "%d/%m %H:%M")));
            }
            None if o.historise => {
                x["remarque"] = json!("aucun état enregistré sur la période : valeurs actuelles gardées");
            }
            _ => {}
        }
        couverture.push(x);
    }

    Ok(Donnees { etats, evenements, couverture, avertissements })
}

/// Rejoue le graphe de `p` sur `periode` ; `daly` : API PromQL de daly-bms-server.
pub async fn rejouer(p: Preparation, moteur: &Moteur, daly: &str, periode: Periode) -> Result<Value, String> {
    if periode.fin <= periode.debut || periode.fin - periode.debut > JOURS_MAX * 86_400_000 {
        return Err(format!("période vide, ou de plus de {JOURS_MAX} jours"));
    }
    if p.a.genre == Genre::Programme {
        return crate::rejeu_programme::rejouer(p, daly, periode).await;
    }
    let periode = Periode { pas_s: pas_de(periode), ..periode };
    let boutons: Vec<String> = p
        .a
        .meta
        .declencheurs
        .iter()
        .filter_map(|d| match d {
            Declencheur::Evenement { objet, .. } => p.a.meta.resoudre(objet),
            _ => None,
        })
        .collect();
    let Donnees { mut etats, mut evenements, couverture, mut avertissements } = collecter(&p.objets, p.historique.as_ref(), &boutons, daly, periode).await?;
    evenements.extend(instants_temps(&p.a, &p.soleil, periode).into_iter().map(|(t, d)| (t, Evt::Temps(d))));
    evenements.sort_by_key(|(t, _)| *t);

    let roles: HashMap<String, &ObjetRejeu> = p.objets.iter().map(|o| (o.role.clone(), o)).collect();
    let mut cx = Contexte {
        p: &p,
        moteur,
        contenu: Arc::new(p.a.contenu.clone()),
        roles,
        variables: p.variables.clone(),
        maison: p.maison.clone(),
        minuteries: BTreeMap::new(),
        attentes: HashMap::new(),
        c: Compte::default(),
    };
    let mut i = 0;
    loop {
        let prochaine_min = cx.minuteries.iter().min_by_key(|(_, e)| **e).map(|(id, e)| (*e, id.clone()));
        let prochaine_att = cx.attentes.iter().min_by_key(|(_, (e, _))| *e).map(|(k, (e, _))| (*e, k.clone()));
        let t_evt = evenements.get(i).map(|(t, _)| *t);
        let t_dyn = [prochaine_min.as_ref().map(|x| x.0), prochaine_att.as_ref().map(|x| x.0)].into_iter().flatten().min();
        let suivant = match (t_evt, t_dyn) {
            (None, None) => break,
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
        };
        if suivant >= periode.fin || cx.c.suspension.is_some() || cx.c.evaluations >= EVALUATIONS_MAX {
            break;
        }
        if t_dyn == Some(suivant) && t_evt != Some(suivant) {
            if let Some((t, id)) = prochaine_min.filter(|x| x.0 == suivant) {
                cx.minuteries.remove(&id);
                cx.declencher(&etats, t, json!({"type": "minuterie", "id": id})).await;
            } else if let Some((t, k)) = prochaine_att.filter(|x| x.0 == suivant) {
                if let Some((_, decl)) = cx.attentes.remove(&k) {
                    cx.declencher(&etats, t, decl).await;
                }
            }
            continue;
        }
        let (t, evt) = (&evenements[i].0, &evenements[i].1);
        let t = *t;
        i += 1;
        match evt {
            Evt::Etat { objet, valeurs } => {
                let ancien = etats.vue(objet, t);
                if let Some(v) = etats.valeurs.get_mut(objet) {
                    for (k, x) in valeurs {
                        v.insert(k.clone(), x.clone());
                    }
                }
                etats.maj.insert(objet.clone(), t);
                let nouveau = etats.vue(objet, t);
                cx.changement(&etats, t, objet, &ancien, &nouveau).await;
            }
            Evt::Appui { objet, appui } => cx.appui(&etats, t, objet, appui).await,
            Evt::Temps(d) => cx.declencher(&etats, t, d.clone()).await,
        }
    }

    let c = cx.c;
    if c.evaluations >= EVALUATIONS_MAX {
        avertissements.push(format!("plus de {EVALUATIONS_MAX} évaluations : rejeu arrêté avant la fin de la période"));
    }
    if c.n_actions > 0 {
        avertissements.push("les états rejoués sont ceux mesurés : l'effet des actions simulées n'y figure pas".into());
    }
    let max_heure = c.par_heure.iter().max_by_key(|(_, n)| **n).map(|(h, n)| json!({"heure": h, "actions": n}));
    let mut declenchements: Map<String, Value> = c.declenchements.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    if c.ignores > 0 {
        declenchements.insert("ignores_minuterie_en_attente".into(), json!(c.ignores));
    }
    Ok(json!({
        "automatisme": {"id": p.a.meta.id, "nom": p.a.meta.nom},
        "periode": {
            "debut": periode.debut, "fin": periode.fin,
            "texte": format!("du {} au {}", texte_local(periode.debut, "%d/%m %H:%M"), texte_local(periode.fin, "%d/%m %H:%M")),
            "jours": ((periode.fin - periode.debut) as f64 / 86_400_000.0 * 10.0).round() / 10.0,
        },
        "pas_s": periode.pas_s,
        "evaluations": c.evaluations,
        "declenchements": declenchements,
        "erreurs": {"total": c.n_erreurs, "premieres": c.erreurs},
        "actions": {
            "total": c.n_actions,
            "envoyees": c.envoyees,
            "refusees": c.refusees,
            "par_objet": c.par_objet,
            "max_par_heure": max_heure,
            "par_jour": c.par_jour.iter().map(|(j, (a, e))| json!({"jour": j, "actions": a, "evaluations": e})).collect::<Vec<_>>(),
            "liste": c.actions,
            "liste_tronquee": c.n_actions > ACTIONS_LISTEES,
        },
        "notifications": {"total": c.n_notifications, "exemples": c.notifications},
        "suspension": c.suspension,
        "couverture": couverture,
        "objets_partages": p.autres,
        "avertissements": avertissements,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::historique::{AppuiNote, Ligne};

    fn lire(f: &str) -> Automatisme {
        let texte = std::fs::read_to_string(format!("{}/exemples/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        automatisme::analyser(serde_json::from_str(&texte).unwrap()).unwrap()
    }

    fn objet(role: &str, id: &str, vue: Value, commandable: bool) -> ObjetRejeu {
        ObjetRejeu { role: role.into(), id: id.into(), vue, series: Vec::new(), historise: true, commandable, protege: false }
    }

    fn preparation(a: Automatisme, objets: Vec<ObjetRejeu>, h: Arc<Historique>) -> Preparation {
        Preparation {
            a,
            objets,
            variables: json!({}),
            maison: json!({}),
            soleil: BTreeMap::new(),
            autres: Vec::new(),
            evaluations_par_minute: 60,
            historique: Some(h),
            programme: None,
        }
    }

    /// Présence rejouée : arrivée dans le noir → `on` ; personne pendant 15 min → `off` à
    /// l'échéance ; une présence revenue avant l'échéance annule l'extinction.
    #[tokio::test]
    async fn presence_rejouee() {
        let h = Arc::new(Historique::ouvrir(std::path::Path::new(":memory:")).unwrap());
        let t0 = crate::journal::maintenant_ms() - 86_400_000;
        let l = |ts: i64, cle: &str, v: Value| Ligne { ts, objet: "matter:11".into(), cle: cle.into(), valeur: v };
        let min = 60_000;
        h.ecrire(
            &[
                l(t0 - 3_600_000, "occupied", json!(false)),
                l(t0 - 3_600_000, "illuminance_lx", json!(3.0)),
                l(t0 + 10 * min, "occupied", json!(true)),
                l(t0 + 20 * min, "occupied", json!(false)),
                l(t0 + 30 * min, "occupied", json!(true)),
                l(t0 + 40 * min, "occupied", json!(false)),
            ],
            &[],
        );
        let a = lire("presence-sdb2.json");
        let objets = vec![
            objet("presence", "matter:11", json!({"id": "matter:11", "nom": "Présence", "disponible": true, "occupied": false, "illuminance_lx": 200.0}), false),
            objet("lampe", "matter:7", json!({"id": "matter:7", "nom": "Lampe", "disponible": true, "on": false}), true),
        ];
        let moteur = Moteur::demarrer().unwrap();
        let r = rejouer(preparation(a, objets, h), &moteur, "http://127.0.0.1:9", Periode { debut: t0, fin: t0 + 120 * min, pas_s: 60 })
            .await
            .unwrap();
        let actions: Vec<(i64, String)> = r["actions"]["liste"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| ((x["ts"].as_i64().unwrap() - t0) / min, x["action"].as_str().unwrap().to_string()))
            .collect();
        // Arrivées à +10 et +30 min (lampe allumée selon l'historique : non, sa vue reste « off »).
        assert_eq!(actions, vec![(10, "on".into()), (30, "on".into()), (55, "off".into())], "{r:#}");
        assert_eq!(r["actions"]["envoyees"], 3);
        assert_eq!(r["declenchements"]["etat"], 3, "{r:#}");
        assert_eq!(r["couverture"][0]["source"], "historique des états de home-rules");
    }

    /// Bouton rejoué : seule la touche du déclencheur compte ; un objet non commandable est
    /// refusé ; un objet protégé refuse `off` et `toggle`.
    #[tokio::test]
    async fn appuis_rejoues_et_garde_fous() {
        let h = Arc::new(Historique::ouvrir(std::path::Path::new(":memory:")).unwrap());
        let t0 = crate::journal::maintenant_ms() - 86_400_000;
        let appui = |ts: i64, bouton: u64| AppuiNote {
            ts,
            objet: "matter:5".into(),
            appui: json!({"bouton": bouton, "canal": null, "geste": "appui", "evenement": "multi_press_complete", "appuis": 1}),
        };
        h.ecrire(&[], &[appui(t0 + 1_000, 1), appui(t0 + 2_000, 2), appui(t0 + 3_000, 1)]);
        let a = lire("bouton-chambre.json");
        let mut lampe = objet("lampe", "matter:2", json!({"id": "matter:2", "disponible": true, "on": false}), true);
        lampe.protege = true;
        let objets = vec![objet("bouton", "matter:5", json!({"id": "matter:5", "disponible": true}), false), lampe];
        let moteur = Moteur::demarrer().unwrap();
        let r = rejouer(preparation(a, objets, h), &moteur, "http://127.0.0.1:9", Periode { debut: t0, fin: t0 + 60_000, pas_s: 60 })
            .await
            .unwrap();
        assert_eq!(r["declenchements"]["evenement"], 3, "{r:#}");
        let decisions: Vec<(String, String)> = r["actions"]["liste"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| (x["action"].as_str().unwrap().to_string(), x["decision"].as_str().unwrap().to_string()))
            .collect();
        // Touche 1 : bascule de la lampe (protégée : refusée) ; touche 2 : extinction du groupe.
        let groupe = "envoyée (groupe : cibles choisies en service)".to_string();
        let protege = "refusée (objet protégé)".to_string();
        assert_eq!(
            decisions,
            vec![("toggle".into(), protege.clone()), ("off".into(), groupe), ("toggle".into(), protege)],
            "{r:#}"
        );
        assert_eq!((r["actions"]["envoyees"].as_u64(), r["actions"]["refusees"].as_u64()), (Some(1), Some(2)));
    }

    #[tokio::test]
    async fn programme_sans_travail_refuse() {
        let h = Arc::new(Historique::ouvrir(std::path::Path::new(":memory:")).unwrap());
        let moteur = Moteur::demarrer().unwrap();
        let e = rejouer(preparation(lire("modele-presence-lampe.json"), Vec::new(), h), &moteur, "http://127.0.0.1:9", Periode { debut: 0, fin: 60_000, pas_s: 60 })
            .await
            .unwrap_err();
        assert!(e.contains("Logic-Mesh"), "{e}");
    }

    #[test]
    fn heures_et_intervalles() {
        let a = automatisme::analyser(json!({
            "santuario": {"id": "essai", "nom": "Essai", "declencheurs": [
                {"type": "heure", "a": "07:30"}, {"type": "intervalle", "secondes": 3600}
            ]},
            "nodes": [], "edges": [],
        }))
        .unwrap();
        let d = Local.with_ymd_and_hms(2026, 12, 24, 0, 0, 0).unwrap().timestamp_millis();
        let v = instants_temps(&a, &BTreeMap::new(), Periode { debut: d, fin: d + 2 * 86_400_000, pas_s: 60 });
        assert_eq!(v.iter().filter(|(_, x)| x["type"] == "heure").count(), 2);
        assert_eq!(v.iter().filter(|(_, x)| x["type"] == "intervalle").count(), 47);
    }
}
