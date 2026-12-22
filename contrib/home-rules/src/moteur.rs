//! Le moteur GoRules (zen-engine 2.1.8) sur un thread dédié : ses valeurs (`Variable`) reposent
//! sur `Rc` et ne peuvent pas changer de thread. Les autres tâches lui parlent par un canal.
//!
//! Les nœuds personnalisés sont **purs** : ils ne commandent rien pendant l'évaluation. Chacun
//! laisse passer son entrée et décrit son effet (action, minuterie, variable, notification)
//! dans sa trace ; le service relève ces effets après le graphe, applique les garde-fous et
//! seul exécute. Une simulation suit donc exactement le chemin de production, sans l'exécution.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use zen_engine::model::DecisionContent;
use zen_engine::nodes::custom::{CustomNodeAdapter, CustomNodeRequest};
use zen_engine::nodes::{NodeError, NodeResponse, NodeResult};
use zen_engine::{DecisionEngine, EvaluationOptions, Variable};

#[derive(Debug)]
pub struct Evaluation {
    /// Sortie du graphe (JSON).
    pub sortie: Value,
    /// Effets des nœuds personnalisés, dans l'ordre d'exécution (`type`, `noeud`…).
    pub effets: Vec<Value>,
    /// Trace nœud par nœud (simulation seulement).
    pub trace: Option<Value>,
    pub duree_us: u64,
}

enum Tache {
    Evaluer {
        cle: String,
        empreinte: u64,
        contenu: Arc<Value>,
        entree: Value,
        trace: bool,
        reponse: oneshot::Sender<Result<Evaluation, String>>,
    },
    Valider {
        contenu: Arc<Value>,
        reponse: oneshot::Sender<Result<(), String>>,
    },
}

#[derive(Clone)]
pub struct Moteur {
    tx: mpsc::UnboundedSender<Tache>,
}

/// Le graphe seul : la clé `santuario` est retirée avant de le donner au moteur.
fn graphe(contenu: &Value) -> Result<Arc<DecisionContent>, String> {
    let mut g = contenu.clone();
    if let Some(o) = g.as_object_mut() {
        o.remove("santuario");
    }
    serde_json::from_value::<DecisionContent>(g).map(Arc::new).map_err(|e| format!("graphe : {e}"))
}

impl Moteur {
    pub fn demarrer() -> anyhow::Result<Self> {
        // Les nœuds Function sont refusés à l'enregistrement ; délai réduit par prudence.
        zen_engine::ZEN_CONFIG.function_timeout_millis.store(500, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::unbounded_channel::<Tache>();
        std::thread::Builder::new().name("moteur-zen".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_time().build() {
                Ok(rt) => rt,
                Err(e) => {
                    tracing::error!("moteur : runtime impossible : {e}");
                    return;
                }
            };
            let engine = DecisionEngine::default().with_adapter(Arc::new(NoeudsPerso));
            let mut cache: HashMap<String, (u64, Arc<DecisionContent>)> = HashMap::new();
            rt.block_on(async move {
                while let Some(t) = rx.recv().await {
                    match t {
                        Tache::Valider { contenu, reponse } => {
                            let r = graphe(&contenu).and_then(|c| {
                                let d = engine.create_decision(c).map_err(|e| format!("{e:?}"))?;
                                d.validate().map_err(|e| format!("graphe : {e}"))
                            });
                            let _ = reponse.send(r);
                        }
                        Tache::Evaluer { cle, empreinte, contenu, entree, trace, reponse } => {
                            let c = match cache.get(&cle) {
                                Some((e, c)) if *e == empreinte => Ok(c.clone()),
                                _ => graphe(&contenu).inspect(|c| {
                                    cache.insert(cle.clone(), (empreinte, c.clone()));
                                }),
                            };
                            let r = match c {
                                Ok(c) => evaluer(&engine, c, entree, trace).await,
                                Err(e) => Err(e),
                            };
                            let _ = reponse.send(r);
                        }
                    }
                }
            });
        })?;
        Ok(Self { tx })
    }

    /// `cle` + `empreinte` : cache du graphe analysé (l'automatisme et sa version).
    pub async fn evaluer(
        &self,
        cle: &str,
        empreinte: u64,
        contenu: Arc<Value>,
        entree: Value,
        trace: bool,
    ) -> Result<Evaluation, String> {
        self.demander(cle, empreinte, contenu, entree, trace)?.await.map_err(|_| "moteur arrêté".to_string())?
    }

    /// Comme `evaluer`, sans attendre : la réponse arrive sur le récepteur rendu (bloc
    /// `DecisionTable` des programmes, qui le relève à son passage suivant).
    pub fn demander(
        &self,
        cle: &str,
        empreinte: u64,
        contenu: Arc<Value>,
        entree: Value,
        trace: bool,
    ) -> Result<oneshot::Receiver<Result<Evaluation, String>>, String> {
        let (reponse, rx) = oneshot::channel();
        self.tx
            .send(Tache::Evaluer { cle: cle.into(), empreinte, contenu, entree, trace, reponse })
            .map_err(|_| "moteur arrêté".to_string())?;
        Ok(rx)
    }

    pub async fn valider(&self, contenu: Arc<Value>) -> Result<(), String> {
        let (reponse, rx) = oneshot::channel();
        self.tx.send(Tache::Valider { contenu, reponse }).map_err(|_| "moteur arrêté".to_string())?;
        rx.await.map_err(|_| "moteur arrêté".to_string())?
    }
}

async fn evaluer(
    engine: &DecisionEngine,
    contenu: Arc<DecisionContent>,
    entree: Value,
    avec_trace: bool,
) -> Result<Evaluation, String> {
    let decision = engine.create_decision(contenu).map_err(|e| format!("{e:?}"))?;
    let debut = Instant::now();
    // La trace est toujours demandée : c'est par elle que remontent les effets des nœuds.
    let r = decision
        .evaluate_with_opts(Variable::from(entree), EvaluationOptions { trace: true, max_depth: 5 })
        .await
        .map_err(|e| format!("évaluation : {e}"))?;
    let duree_us = u64::try_from(debut.elapsed().as_micros()).unwrap_or(u64::MAX);
    let mut effets: Vec<(u32, Value)> = Vec::new();
    let mut trace = None;
    if let Some(g) = r.trace.as_ref().and_then(|t| t.as_graph()) {
        for t in g.values() {
            if let Some(effet) = t.trace_data.as_ref().map(Variable::to_value).and_then(|v| v.get("effet").cloned()) {
                let mut effet = effet;
                if let Some(o) = effet.as_object_mut() {
                    o.insert("noeud".into(), json!(&*t.name));
                }
                effets.push((t.order, effet));
            }
        }
        if avec_trace {
            trace = serde_json::to_value(g).ok();
        }
    }
    effets.sort_by_key(|(o, _)| *o);
    Ok(Evaluation {
        sortie: r.result.to_value(),
        effets: effets.into_iter().map(|(_, e)| e).collect(),
        trace,
        duree_us,
    })
}

#[derive(Debug)]
struct NoeudsPerso;

impl CustomNodeAdapter for NoeudsPerso {
    fn handle(&self, requete: CustomNodeRequest) -> Pin<Box<dyn Future<Output = NodeResult> + '_>> {
        Box::pin(async move { traiter(&requete) })
    }
}

/// Champs des nœuds (configuration `config` du nœud ; une chaîne peut être un gabarit
/// `{{ expression }}` évalué sur l'entrée) :
/// - `appareil.commande` : `objet` (rôle ou `matter:2`) ou `zone` (+ `genre`), `action`,
///   `valeur`, `forcer` ;
/// - `appareil.etat` : `objet`, `sortie` (clé où ranger l'état, `etat` par défaut) ;
/// - `minuterie` : `id`, `dans_s`, `annuler` ;
/// - `variable` : `nom`, `valeur`, `portee` (`automatisme` par défaut, ou `maison`) ;
/// - `notification` : `message`.
fn traiter(r: &CustomNodeRequest) -> NodeResult {
    let erreur = |m: String| NodeError { node_id: r.node.id.clone(), trace: None, source: m.into() };
    let champ = |c: &str| -> Result<Value, NodeError> {
        r.get_field(c)
            .map(|v| v.map_or(Value::Null, |v| v.to_value()))
            .map_err(|e| erreur(format!("champ « {c} » : {e}")))
    };
    let mut entree = r.input.to_value();
    if let Some(o) = entree.as_object_mut() {
        o.remove("$nodes");
    }
    let effet = match &*r.node.kind {
        "appareil.commande" => json!({
            "type": "action",
            "objet": champ("objet")?,
            "zone": champ("zone")?,
            "genre": champ("genre")?,
            "action": champ("action")?,
            "valeur": champ("valeur")?,
            "forcer": champ("forcer")?,
        }),
        "appareil.etat" => {
            let objet = champ("objet")?;
            let sortie = champ("sortie")?.as_str().unwrap_or("etat").to_string();
            let etat = objet
                .as_str()
                .and_then(|o| entree.get("objets").and_then(|x| x.get(o)))
                .cloned()
                .unwrap_or(Value::Null);
            if let Some(o) = entree.as_object_mut() {
                o.insert(sortie, etat);
            }
            json!({"type": "lecture", "objet": objet})
        }
        "minuterie" => json!({
            "type": "minuterie",
            "id": champ("id")?,
            "dans_s": champ("dans_s")?,
            "annuler": champ("annuler")?,
        }),
        "variable" => json!({
            "type": "variable",
            "nom": champ("nom")?,
            "valeur": champ("valeur")?,
            "portee": champ("portee")?,
        }),
        "notification" => json!({"type": "notification", "message": champ("message")?}),
        k => return Err(erreur(format!("nœud personnalisé inconnu « {k} »"))),
    };
    Ok(NodeResponse { output: Variable::from(entree), trace_data: Some(Variable::from(json!({ "effet": effet }))) })
}
