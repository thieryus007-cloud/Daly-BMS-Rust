//! Un automatisme = un fichier JSON : le graphe JDM de GoRules (`nodes`, `edges`, lisible tel
//! quel par l'éditeur) ou un programme Logic-Mesh (`programme`, voir `programme.rs`) et, au
//! premier niveau, la clé `santuario` que les moteurs ignorent (rôles, déclencheurs, état,
//! tests).

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Types de nœuds GoRules admis. `functionNode` (JavaScript avec accès réseau) est refusé ;
/// `decisionNode` (sous-graphe) attend la prise en charge des graphes partagés.
const NOEUDS_ADMIS: &[&str] =
    &["inputNode", "outputNode", "decisionTableNode", "expressionNode", "switchNode", "customNode"];

/// Nœuds personnalisés du service (voir `moteur.rs`).
pub const NOEUDS_PERSO: &[&str] =
    &["appareil.etat", "appareil.commande", "minuterie", "variable", "notification"];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Etat {
    Inactif,
    #[default]
    Observation,
    Actif,
}

impl Etat {
    pub fn nom(self) -> &'static str {
        match self {
            Etat::Inactif => "inactif",
            Etat::Observation => "observation",
            Etat::Actif => "actif",
        }
    }
}

/// Quand un déclencheur arrive alors que des minuteries de l'automatisme sont en attente.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Execution {
    /// Tout est traité.
    #[default]
    File,
    /// Ignoré tant qu'une minuterie est en attente.
    Unique,
    /// Les minuteries en attente sont annulées, puis le déclencheur est traité.
    Redemarrer,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Declencheur {
    /// Appui de bouton. Par défaut, seuls les gestes terminés déclenchent.
    Evenement {
        objet: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        canal: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bouton: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        geste: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evenements: Option<Vec<String>>,
    },
    /// Changement d'une valeur, éventuellement avec une condition tenue `pendant_s` secondes.
    /// Déclenche au passage de la condition de fausse à vraie (sans condition : à chaque
    /// changement de la clé).
    Etat {
        objet: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        egal: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        au_dessus: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        en_dessous: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pendant_s: Option<u64>,
    },
    /// Heure locale `HH:MM`, jours 1 (lundi) à 7 ; vide = tous les jours.
    Heure {
        a: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        jours: Vec<u32>,
    },
    /// `lever` ou `coucher` du soleil, décalage en minutes.
    Soleil {
        evenement: String,
        #[serde(default)]
        decalage_min: i64,
    },
    Intervalle { secondes: u64 },
}

pub const EVENEMENTS_PAR_DEFAUT: &[&str] =
    &["multi_press_complete", "long_press", "switch_latched"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CasTest {
    pub nom: String,
    /// Fusionné dans un contexte vide : `declencheur`, `objets`, `variables`, `maison`,
    /// `maintenant`, `soleil`.
    pub entree: Value,
    /// `actions` (liste exacte, ordre libre), `variables`, `note`… : seules les clés données
    /// sont comparées.
    pub attendu: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub id: String,
    pub nom: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub etat: Etat,
    #[serde(default)]
    pub execution: Execution,
    /// Rôle → objet (`"lampe": "matter:2"`). Le graphe ne parle que des rôles.
    #[serde(default)]
    pub objets: BTreeMap<String, String>,
    #[serde(default)]
    pub declencheurs: Vec<Declencheur>,
    #[serde(default)]
    pub tests: Vec<CasTest>,
    /// Règle importante (règles d'énergie reprises d'energy-manager) : en tête de liste,
    /// confirmation avant tout changement d'état ou enregistrement dans l'éditeur, alerte
    /// Telegram quand elle tombe en erreur, est suspendue ou ne publie plus sa décision.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prioritaire: bool,
    /// Brouillon rédigé par l'IA (santuario-mcp) : demande et explication, gardées avec
    /// chaque version. Créé en observation ; seul l'utilisateur l'active, depuis la page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brouillon: Option<Brouillon>,
}

/// Origine d'un automatisme rédigé par l'IA.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Brouillon {
    /// `ia`.
    pub auteur: String,
    /// Demande de l'utilisateur à l'origine du brouillon.
    pub demande: String,
    /// Explication du modèle.
    #[serde(default)]
    pub explication: String,
    /// Création (ms Unix).
    #[serde(default)]
    pub cree_ms: i64,
}

impl Meta {
    /// Rôle → objet ; un identifiant d'objet (`matter:2`) se désigne lui-même.
    pub fn resoudre(&self, nom: &str) -> Option<String> {
        if let Some(id) = self.objets.get(nom) {
            return Some(id.clone());
        }
        nom.contains(':').then(|| nom.to_string())
    }
}

/// Graphe JDM évalué à chaque déclencheur, ou programme Logic-Mesh qui tourne en continu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    Graphe,
    Programme,
}

impl Genre {
    pub fn nom(self) -> &'static str {
        match self {
            Genre::Graphe => "graphe",
            Genre::Programme => "programme",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Automatisme {
    pub meta: Meta,
    /// Le fichier entier (graphe ou programme, et `santuario`).
    pub contenu: Value,
    /// Graphe : empreinte du fichier. Programme : empreinte du programme et des rôles (un
    /// changement d'état ne recharge pas le programme).
    pub empreinte: u64,
    pub genre: Genre,
    /// Blocs du programme (vide pour un graphe).
    pub blocs: Vec<logic_mesh::Uuid>,
}

pub fn id_valide(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Programme sans sa présentation (position des blocs, métadonnées de l'éditeur graphique),
/// qui ne change rien à son exécution : déplacer un bloc ne recharge pas le programme et
/// garde l'état de ses blocs à mémoire.
fn sans_presentation(p: &Value) -> Value {
    let mut p = p.clone();
    if let Some(blocs) = p.get_mut("blocks").and_then(Value::as_object_mut) {
        for b in blocs.values_mut().filter_map(Value::as_object_mut) {
            b.remove("position");
            b.remove("editor");
        }
    }
    p
}

pub fn empreinte(v: &Value) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.to_string().hash(&mut h);
    h.finish()
}

/// Vérifie la structure (le moteur vérifie ensuite le graphe lui-même).
pub fn analyser(contenu: Value) -> Result<Automatisme, String> {
    let o = contenu.as_object().ok_or("le fichier doit être un objet JSON")?;
    let meta: Meta = serde_json::from_value(o.get("santuario").cloned().ok_or("clé « santuario » absente")?)
        .map_err(|e| format!("santuario : {e}"))?;
    if !id_valide(&meta.id) {
        return Err(format!("identifiant « {} » invalide (a-z, 0-9, - et _ ; 64 caractères au plus)", meta.id));
    }
    for (role, id) in &meta.objets {
        if !id.contains(':') {
            return Err(format!("rôle « {role} » : objet « {id} » invalide (forme matter:2)"));
        }
    }
    if let Some(p) = o.get("programme") {
        if o.contains_key("nodes") || o.contains_key("edges") {
            return Err("un fichier contient un graphe (« nodes », « edges ») ou un programme, pas les deux".into());
        }
        for d in &meta.declencheurs {
            verifier_declencheur(&meta, d)?;
        }
        if !meta.tests.is_empty() {
            return Err("cas de test d'un programme : pas encore pris en charge (horloge simulée, F13)".into());
        }
        let blocs = crate::programme::analyser(p, &meta)?;
        let empreinte = empreinte(&serde_json::json!({"programme": sans_presentation(p), "objets": meta.objets}));
        return Ok(Automatisme { empreinte, meta, contenu, genre: Genre::Programme, blocs });
    }
    let noeuds = o.get("nodes").and_then(Value::as_array).ok_or("graphe sans « nodes »")?;
    if !o.get("edges").is_some_and(Value::is_array) {
        return Err("graphe sans « edges »".into());
    }
    for n in noeuds {
        let t = n.get("type").and_then(Value::as_str).unwrap_or("?");
        let nom = n.get("name").and_then(Value::as_str).unwrap_or("?");
        if !NOEUDS_ADMIS.contains(&t) {
            return Err(match t {
                "functionNode" => format!("nœud « {nom} » : les nœuds Function (JavaScript) sont refusés"),
                "decisionNode" => format!("nœud « {nom} » : les sous-graphes ne sont pas encore pris en charge"),
                _ => format!("nœud « {nom} » : type « {t} » non admis"),
            });
        }
        if t == "customNode" {
            let kind = n.pointer("/content/kind").and_then(Value::as_str).unwrap_or("");
            if !NOEUDS_PERSO.contains(&kind) {
                return Err(format!("nœud « {nom} » : nœud personnalisé inconnu « {kind} »"));
            }
        }
    }
    for d in &meta.declencheurs {
        verifier_declencheur(&meta, d)?;
    }
    Ok(Automatisme { empreinte: empreinte(&contenu), meta, contenu, genre: Genre::Graphe, blocs: Vec::new() })
}

fn verifier_declencheur(meta: &Meta, d: &Declencheur) -> Result<(), String> {
    let objet = |o: &str| {
        meta.resoudre(o).map(|_| ()).ok_or_else(|| format!("déclencheur : rôle « {o} » non défini dans « objets »"))
    };
    match d {
        Declencheur::Evenement { objet: o, .. } => objet(o),
        Declencheur::Etat { objet: o, .. } => objet(o),
        Declencheur::Heure { a, jours } => {
            heure_minute(a).ok_or_else(|| format!("déclencheur heure : « {a} » (forme HH:MM)"))?;
            if jours.iter().any(|j| !(1..=7).contains(j)) {
                return Err("déclencheur heure : jours de 1 (lundi) à 7".into());
            }
            Ok(())
        }
        Declencheur::Soleil { evenement, .. } => match evenement.as_str() {
            "lever" | "coucher" => Ok(()),
            _ => Err(format!("déclencheur soleil : « {evenement} » (lever ou coucher)")),
        },
        Declencheur::Intervalle { secondes } => {
            if *secondes >= 1 {
                Ok(())
            } else {
                Err("déclencheur intervalle : au moins 1 s".into())
            }
        }
    }
}

pub fn heure_minute(a: &str) -> Option<(u32, u32)> {
    let (h, m) = a.split_once(':')?;
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

pub fn ecrire_atomique(chemin: &Path, octets: &[u8]) -> anyhow::Result<()> {
    let tmp = chemin.with_extension("tmp");
    std::fs::write(&tmp, octets)?;
    std::fs::rename(&tmp, chemin)?;
    Ok(())
}

pub fn chemin(dossier: &Path, id: &str) -> PathBuf {
    dossier.join(format!("{id}.json"))
}

/// Lit tous les `*.json` du dossier. Un fichier illisible ou dont le nom ne correspond pas à
/// son identifiant est signalé, pas chargé.
pub fn charger_dossier(dossier: &Path) -> (Vec<Automatisme>, Vec<(String, String)>) {
    let mut ok = Vec::new();
    let mut erreurs = Vec::new();
    let Ok(lecture) = std::fs::read_dir(dossier) else { return (ok, erreurs) };
    let mut fichiers: Vec<PathBuf> = lecture
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    fichiers.sort();
    for p in fichiers {
        let nom = p.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
        let r = std::fs::read(&p)
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| format!("JSON : {e}")))
            .and_then(analyser)
            .and_then(|a| {
                if a.meta.id == nom {
                    Ok(a)
                } else {
                    Err(format!("le fichier {nom}.json contient l'identifiant « {} »", a.meta.id))
                }
            });
        match r {
            Ok(a) => ok.push(a),
            Err(e) => erreurs.push((nom, e)),
        }
    }
    (ok, erreurs)
}

/// Égalité JSON où les nombres se comparent en valeur (47 = 47.0).
pub fn egaux(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-9,
        _ => match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| egaux(v, w)))
            }
            (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| egaux(v, w)),
            _ => a == b,
        },
    }
}

/// Action réduite à ce qui se compare : objet ou cible, action, valeur.
fn reduite(a: &Value) -> Value {
    let mut m = serde_json::Map::new();
    for k in ["objet", "zone", "genre", "action", "valeur"] {
        if let Some(v) = a.get(k).filter(|v| !v.is_null()) {
            m.insert(k.into(), v.clone());
        }
    }
    Value::Object(m)
}

/// Compare la sortie d'un cas de test à l'attendu. `actions` : actions produites (avant
/// résolution des rôles et garde-fous).
pub fn comparer(attendu: &Value, actions: &[Value], sortie: &Value) -> Result<(), String> {
    if let Some(att) = attendu.get("actions").and_then(Value::as_array) {
        let mut restantes: Vec<Value> = actions.iter().map(reduite).collect();
        for a in att.iter().map(reduite) {
            match restantes.iter().position(|r| egaux(r, &a)) {
                Some(i) => {
                    restantes.remove(i);
                }
                None => return Err(format!("action attendue absente : {a} (produites : {})", Value::from(actions.iter().map(reduite).collect::<Vec<_>>()))),
            }
        }
        if !restantes.is_empty() {
            return Err(format!("actions en trop : {}", Value::from(restantes)));
        }
    }
    if let Some(att) = attendu.as_object() {
        for (k, v) in att.iter().filter(|(k, _)| k.as_str() != "actions") {
            // Une sortie nulle n'est pas écrite par le moteur : attendu nul = clé absente.
            match sortie.get(k) {
                Some(w) if egaux(v, w) => {}
                None if v.is_null() => {}
                autre => return Err(format!("« {k} » : attendu {v}, obtenu {}", autre.cloned().unwrap_or(Value::Null))),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fichier() -> Value {
        json!({
            "santuario": {
                "id": "essai", "nom": "Essai",
                "objets": {"lampe": "matter:2", "molette": "matter:27"},
                "declencheurs": [{"type": "evenement", "objet": "molette", "canal": 1}]
            },
            "nodes": [{"id": "e", "type": "inputNode", "name": "Entrée", "position": {"x": 0, "y": 0}, "content": {}}],
            "edges": []
        })
    }

    #[test]
    fn analyse_et_roles() {
        let a = analyser(fichier()).unwrap();
        assert_eq!(a.meta.etat, Etat::Observation);
        assert_eq!(a.meta.resoudre("lampe").as_deref(), Some("matter:2"));
        assert_eq!(a.meta.resoudre("matter:5").as_deref(), Some("matter:5"));
        assert_eq!(a.meta.resoudre("inconnu"), None);
        assert!(!a.meta.prioritaire);
        assert!(serde_json::to_value(&a.meta).unwrap().get("prioritaire").is_none(), "absent quand faux");
        let mut f = fichier();
        f["santuario"]["prioritaire"] = json!(true);
        let a = analyser(f).unwrap();
        assert!(a.meta.prioritaire);
        assert_eq!(serde_json::to_value(&a.meta).unwrap()["prioritaire"], json!(true));
    }

    #[test]
    fn refus() {
        let mut f = fichier();
        f["nodes"][0]["type"] = json!("functionNode");
        assert!(analyser(f).unwrap_err().contains("Function"));
        let mut f = fichier();
        f["santuario"]["declencheurs"][0]["objet"] = json!("bouton");
        assert!(analyser(f).is_err());
        let mut f = fichier();
        f["santuario"]["id"] = json!("Essai 1");
        assert!(analyser(f).is_err());
        let mut f = fichier();
        f["santuario"]["declencheurs"] = json!([{"type": "heure", "a": "25:00"}]);
        assert!(analyser(f).is_err());
    }

    /// Brouillon de l'IA : gardé dans les métadonnées ; champ inconnu refusé.
    #[test]
    fn brouillon_ia() {
        let mut f = json!({
            "santuario": {"id": "essai-ia", "nom": "Essai", "objets": {"lampe": "matter:2"},
                "declencheurs": [{"type": "heure", "a": "07:00"}],
                "brouillon": {"auteur": "ia", "demande": "allumer la lampe à 7 h", "explication": "heure fixe", "cree_ms": 1}},
            "nodes": [{"id": "e", "type": "inputNode", "name": "Entrée", "position": {"x": 0, "y": 0}, "content": {}}],
            "edges": [],
        });
        let a = analyser(f.clone()).unwrap();
        assert_eq!(a.meta.brouillon.as_ref().map(|b| b.demande.as_str()), Some("allumer la lampe à 7 h"));
        f["santuario"]["brouillon"]["modele"] = json!("x");
        assert!(analyser(f).is_err());
    }

    #[test]
    fn programme() {
        let bloc = "00000000-0000-4000-8000-0000000000aa";
        let p = json!({"version": 1, "blocks": {bloc: {"name": "Not", "lib": "core", "inputs": {"in": {"value": false}}}}, "links": {}});
        let f = json!({"santuario": {"id": "prog", "nom": "Programme", "objets": {"lampe": "matter:2"}}, "programme": p});
        let a = analyser(f.clone()).unwrap();
        assert_eq!(a.genre, Genre::Programme);
        assert_eq!(a.blocs.len(), 1);
        // Un changement d'état ne change pas l'empreinte (pas de rechargement).
        let mut g = f.clone();
        g["santuario"]["etat"] = json!("actif");
        assert_eq!(analyser(g).unwrap().empreinte, a.empreinte);
        // Ni la position d'un bloc (éditeur graphique)…
        let mut g = f.clone();
        g["programme"]["blocks"][bloc]["position"] = json!({"x": 120, "y": 40});
        assert_eq!(analyser(g).unwrap().empreinte, a.empreinte);
        // … mais son libellé, si (il paraît dans le journal).
        let mut g = f.clone();
        g["programme"]["blocks"][bloc]["label"] = json!("Inverse");
        assert_ne!(analyser(g).unwrap().empreinte, a.empreinte);
        // Un changement de rôle, si.
        let mut g = f.clone();
        g["santuario"]["objets"]["lampe"] = json!("matter:3");
        assert_ne!(analyser(g).unwrap().empreinte, a.empreinte);
        let mut g = f.clone();
        g["santuario"]["declencheurs"] = json!([{"type": "intervalle", "secondes": 5}]);
        assert_eq!(analyser(g.clone()).unwrap().empreinte, a.empreinte, "un déclencheur ne recharge pas le programme");
        g["santuario"]["etat"] = json!("actif");
        assert!(analyser(g.clone()).unwrap_err().contains("bloc « Déclencheur »"));
        g["santuario"]["declencheurs"] = json!([{"type": "evenement", "objet": "bouton"}]);
        assert!(analyser(g).unwrap_err().contains("non défini"));
        let mut g = f;
        g["nodes"] = json!([]);
        assert!(analyser(g).unwrap_err().contains("pas les deux"));
    }

    #[test]
    fn comparaison() {
        let att = json!({"actions": [{"objet": "lampe", "action": "brightness", "valeur": 47}], "note": "x"});
        let prod = [json!({"objet": "lampe", "action": "brightness", "valeur": 47.0, "forcer": false})];
        assert_eq!(comparer(&att, &prod, &json!({"note": "x"})), Ok(()));
        assert!(comparer(&att, &prod, &json!({"note": "y"})).is_err());
        assert!(comparer(&att, &[], &json!({"note": "x"})).is_err());
        assert!(comparer(&json!({"actions": []}), &prod, &json!({})).is_err());
        assert_eq!(comparer(&json!({"doc": null}), &[], &json!({"note": "x"})), Ok(()), "nul attendu, clé absente");
        assert!(comparer(&json!({"doc": null}), &[], &json!({"doc": 1})).is_err());
    }
}
