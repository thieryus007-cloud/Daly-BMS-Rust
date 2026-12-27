//! Flux direct vers les pages : un seul flux par onglet, dont la liste de sujets change en route.
//!
//! Fichier de référence éprouvé (axum 0.8, tokio 1) : à copier dans `contrib/maison/src/direct.rs`.
//! Contrat des événements : docs/dashboards/01-architecture.md § 5.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::response::sse::Event;
use futures_util::{stream, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{broadcast, watch};

pub type Sujet = &'static str;
/// Tous les sujets, dans l'ordre d'envoi des instantanés.
pub const SUJETS: &[Sujet] = &[
    "registre", "points", "synthese", "ruban", "alarmes", "batteries", "solaire", "clim", "eau", "reseaux", "plan",
    "automatismes", "musique", "acces", "cameras", "systeme",
];

/// Valeur d'un point : valeur arrondie, qualité, horodatage (ms), appareil joignable.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Valeur {
    pub v: Value,
    pub q: String,
    pub ts: Option<i64>,
    pub d: bool,
}

impl Valeur {
    /// L'horodatage seul ne compte pas : une source périodique le change à chaque relevé.
    fn meme(&self, a: &Valeur) -> bool {
        self.v == a.v && self.q == a.q && self.d == a.d
    }
}

/// Arrondi d'une mesure avant comparaison : un bruit invisible à l'écran n'est pas un changement.
pub fn arrondi(unite: &str, cle: &str, x: f64) -> f64 {
    let pas = match unite {
        "W" | "W/m²" | "lx" | "K" => 1.0,
        "kWh" => 0.01,
        "V" if cle.starts_with("cellule") || cle == "battery_v" => 0.001,
        "s" => 60.0,
        _ => 0.1,
    };
    // Repasser par le texte évite 0,30000000000000004.
    format!("{:.3}", (x / pas).round() * pas).parse().unwrap_or(x)
}

#[derive(Clone)]
pub struct Message {
    /// `None` : pour toutes les pages, quels que soient leurs sujets (suivi d'une commande, appel).
    sujet: Option<Sujet>,
    genre: &'static str,
    json: Arc<str>,
}

/// Dernier état de chaque sujet, pages abonnées, diffusion.
pub struct Magasin {
    points: Mutex<BTreeMap<String, Valeur>>,
    documents: Mutex<HashMap<Sujet, Arc<str>>>,
    diffusion: broadcast::Sender<Message>,
    abonnes: Mutex<HashMap<u64, watch::Sender<HashSet<Sujet>>>>,
    suivant: AtomicU64,
}

impl Magasin {
    pub fn nouveau() -> Arc<Self> {
        Arc::new(Self {
            points: Mutex::default(),
            documents: Mutex::default(),
            diffusion: broadcast::channel(256).0,
            abonnes: Mutex::default(),
            suivant: AtomicU64::new(1),
        })
    }

    /// Un sujet est relevé à sa cadence rapide tant qu'une page l'affiche.
    pub fn affiche(&self, s: Sujet) -> bool {
        self.abonnes.lock().unwrap().values().any(|a| a.borrow().contains(s))
    }

    pub fn pages(&self) -> usize {
        self.abonnes.lock().unwrap().len()
    }

    pub fn valeur(&self, point: &str) -> Option<Valeur> {
        self.points.lock().unwrap().get(point).cloned()
    }

    /// Nouveau relevé complet des points : n'envoie que ceux qui changent, `null` pour un point retiré.
    pub fn poser_points(&self, ts: i64, releve: BTreeMap<String, Valeur>) {
        let mut anciens = self.points.lock().unwrap();
        let mut change: BTreeMap<&String, Option<&Valeur>> =
            releve.iter().filter(|(k, n)| anciens.get(*k).is_none_or(|a| !n.meme(a))).map(|(k, n)| (k, Some(n))).collect();
        change.extend(anciens.keys().filter(|k| !releve.contains_key(*k)).map(|k| (k, None)));
        if !change.is_empty() {
            let j = json!({"sujet": "points", "ts": ts, "donnees": change}).to_string();
            let _ = self.diffusion.send(Message { sujet: Some("points"), genre: "delta", json: j.into() });
        }
        *anciens = releve;
    }

    /// Autres sujets : document entier, envoyé seulement s'il a changé.
    pub fn poser_document(&self, s: Sujet, ts: i64, donnees: &Value) {
        let d: Arc<str> = donnees.to_string().into();
        let mut docs = self.documents.lock().unwrap();
        if docs.get(s) == Some(&d) {
            return;
        }
        let j = json!({"sujet": s, "ts": ts, "donnees": donnees}).to_string();
        docs.insert(s, d);
        let _ = self.diffusion.send(Message { sujet: Some(s), genre: "instantane", json: j.into() });
    }

    /// Événement pour toutes les pages ouvertes (`commande`, `appel`, `source`).
    pub fn annoncer(&self, genre: &'static str, donnees: &Value) {
        let _ = self.diffusion.send(Message { sujet: None, genre, json: donnees.to_string().into() });
    }

    /// Dernier état d'un sujet, en JSON ; `None` tant que rien n'a été relevé.
    pub fn dernier(&self, s: Sujet) -> Option<String> {
        if s == "points" {
            let p = self.points.lock().unwrap();
            return if p.is_empty() { None } else { serde_json::to_string(&*p).ok() };
        }
        self.documents.lock().unwrap().get(s).map(|d| d.to_string())
    }

    fn instantane(&self, s: Sujet) -> Option<Message> {
        let d = self.dernier(s)?;
        Some(Message { sujet: Some(s), genre: "instantane", json: format!("{{\"sujet\":\"{s}\",\"donnees\":{d}}}").into() })
    }

    /// Instantanés des sujets, dernier à envoyer en premier (la file se vide par la fin).
    fn file(&self, sujets: &HashSet<Sujet>) -> Vec<Event> {
        SUJETS.iter().rev().filter(|s| sujets.contains(*s)).filter_map(|s| self.instantane(s)).map(evenement).collect()
    }

    /// Change les sujets d'une page ; `false` si son flux n'existe plus.
    pub fn changer(&self, id: u64, sujets: HashSet<Sujet>) -> bool {
        self.abonnes.lock().unwrap().get(&id).map(|tx| tx.send_replace(sujets)).is_some()
    }
}

/// Retire l'abonné quand la page ferme le flux (axum abandonne alors le flux).
struct Garde(Arc<Magasin>, u64);
impl Drop for Garde {
    fn drop(&mut self) {
        self.0.abonnes.lock().unwrap().remove(&self.1);
    }
}

/// « points,synthese » → ensemble de sujets connus.
pub fn analyser(liste: &str) -> Result<HashSet<Sujet>, String> {
    liste
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| SUJETS.iter().find(|c| **c == s).copied().ok_or_else(|| format!("sujet inconnu : {s}")))
        .collect()
}

fn evenement(m: Message) -> Event {
    Event::default().event(m.genre).data(&*m.json)
}

fn maintenant_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn flux(m: Arc<Magasin>, sujets: HashSet<Sujet>, version: &'static str) -> impl Stream<Item = Result<Event, Infallible>> {
    let id = m.suivant.fetch_add(1, Ordering::Relaxed);
    // S'abonner AVANT de lire l'instantané : un delta reçu en double est sans effet, un delta perdu non.
    let rx = m.diffusion.subscribe();
    let (tx, liste) = watch::channel(sujets.clone());
    m.abonnes.lock().unwrap().insert(id, tx);
    let mut file = m.file(&sujets);
    file.push(Event::default().event("bonjour").data(json!({"id": id, "version": version, "ts": maintenant_ms()}).to_string()));
    let etat = (Garde(m, id), rx, liste, sujets, file);
    stream::unfold(etat, |(g, mut rx, mut liste, mut connus, mut file)| async move {
        loop {
            if let Some(e) = file.pop() {
                return Some((Ok(e), (g, rx, liste, connus, file)));
            }
            tokio::select! {
                r = rx.recv() => match r {
                    Ok(msg) if msg.sujet.is_none_or(|s| connus.contains(s)) => file.push(evenement(msg)),
                    Ok(_) => {}
                    // Page trop lente : des deltas sont perdus, on repart des instantanés.
                    Err(broadcast::error::RecvError::Lagged(_)) => file = g.0.file(&connus),
                    Err(broadcast::error::RecvError::Closed) => return None,
                },
                r = liste.changed() => {
                    if r.is_err() { return None; }
                    let voulus = liste.borrow_and_update().clone();
                    let neufs = voulus.difference(&connus).copied().collect();
                    file = g.0.file(&neufs);
                    connus = voulus;
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::{Path, Query, State};
    use axum::http::StatusCode;
    use axum::response::sse::{KeepAlive, Sse};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use futures_util::StreamExt;
    use std::future::IntoFuture;
    use std::time::Duration;

    #[derive(Deserialize)]
    struct Demande {
        sujets: String,
    }

    fn routeur(m: Arc<Magasin>) -> Router {
        Router::new()
            .route("/direct", get(|State(m): State<Arc<Magasin>>, Query(d): Query<Demande>| async move {
                let s = analyser(&d.sujets).map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, e))?;
                let vie = KeepAlive::new().interval(Duration::from_secs(15)).event(Event::default().event("battement").data("{}"));
                Ok::<_, (StatusCode, String)>(Sse::new(flux(m, s, "essai")).keep_alive(vie))
            }))
            .route("/direct/{id}/sujets", post(|State(m): State<Arc<Magasin>>, Path(id): Path<u64>, Json(d): Json<Demande>| async move {
                match analyser(&d.sujets).map(|s| m.changer(id, s)) {
                    Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e),
                    Ok(true) => (StatusCode::NO_CONTENT, String::new()),
                    Ok(false) => (StatusCode::NOT_FOUND, "flux inconnu : rouvrir /direct".into()),
                }
            }))
            .with_state(m)
    }

    fn v(x: f64, q: &str, ts: i64) -> Valeur {
        Valeur { v: json!(x), q: q.into(), ts: Some(ts), d: true }
    }
    fn releve(l: &[(&str, Valeur)]) -> BTreeMap<String, Valeur> {
        l.iter().map(|(k, x)| (k.to_string(), x.clone())).collect()
    }

    struct Lecteur(std::pin::Pin<Box<dyn Stream<Item = reqwest::Result<axum::body::Bytes>> + Send>>, String);
    impl Lecteur {
        async fn suivant(&mut self) -> (String, Value) {
            loop {
                if let Some(i) = self.1.find("\n\n") {
                    let bloc: String = self.1.drain(..i + 2).collect();
                    let champ = |c: &str| bloc.lines().find_map(|l| l.strip_prefix(c)).unwrap_or("").trim().to_string();
                    return (champ("event:"), serde_json::from_str(&champ("data:")).unwrap());
                }
                let b = tokio::time::timeout(Duration::from_secs(3), self.0.next()).await.expect("rien reçu").unwrap().unwrap();
                self.1.push_str(std::str::from_utf8(&b).unwrap());
            }
        }
    }

    #[test]
    fn arrondis() {
        assert_eq!(arrondi("W", "power_w", 768.4), 768.0);
        assert_eq!(arrondi("V", "voltage_v", 53.0699), 53.1);
        assert_eq!(arrondi("V", "cellule_max_v", 3.3181), 3.318);
        assert_eq!(arrondi("kWh", "energie_jour_kwh", 13.5749), 13.57);
        assert_eq!(arrondi("s", "autonomie_s", 292654.0), 292680.0);
    }

    #[tokio::test]
    async fn instantane_delta_et_changement_de_sujets() {
        let m = Magasin::nouveau();
        m.poser_points(1, releve(&[("a/x", v(1.0, "mesuree", 1)), ("b/y", v(2.0, "mesuree", 1))]));
        m.poser_document("plan", 1, &json!({"soc0": 80}));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(axum::serve(l, routeur(m.clone())).into_future());
        let c = reqwest::Client::new();
        assert_eq!(c.get(format!("{base}/direct?sujets=inconnu")).send().await.unwrap().status(), 422);

        let r = c.get(format!("{base}/direct?sujets=points")).send().await.unwrap();
        assert_eq!(r.headers()["content-type"], "text/event-stream");
        let mut f = Lecteur(Box::pin(r.bytes_stream()), String::new());
        let (e, d) = f.suivant().await;
        assert_eq!((e.as_str(), d["version"].as_str(), d["ts"].is_i64()), ("bonjour", Some("essai"), true));
        let id = d["id"].as_u64().unwrap();
        let (e, d) = f.suivant().await;
        assert_eq!((e.as_str(), d["donnees"]["b/y"]["v"].as_f64()), ("instantane", Some(2.0)));
        assert!(m.affiche("points") && !m.affiche("plan"));

        // Seul l'horodatage change : rien n'est envoyé. Puis une valeur, une qualité, un point retiré.
        m.poser_points(2, releve(&[("a/x", v(1.0, "mesuree", 2)), ("b/y", v(2.0, "mesuree", 2))]));
        m.poser_points(3, releve(&[("a/x", v(1.5, "mesuree", 3)), ("b/y", v(2.0, "mesuree", 3))]));
        let (e, d) = f.suivant().await;
        assert_eq!((e.as_str(), d["ts"].as_i64(), d["donnees"].as_object().unwrap().len()), ("delta", Some(3), 1));
        m.poser_points(4, releve(&[("a/x", v(1.5, "mesuree", 4)), ("b/y", v(2.0, "perimee", 3))]));
        assert_eq!(f.suivant().await.1["donnees"]["b/y"]["q"], "perimee");
        m.poser_points(5, releve(&[("a/x", v(1.5, "mesuree", 5))]));
        assert!(f.suivant().await.1["donnees"]["b/y"].is_null());

        // Le même flux reçoit un sujet de plus, avec son instantané ; un document identique ne repart pas.
        let s = c.post(format!("{base}/direct/{id}/sujets")).json(&json!({"sujets": "points,plan"})).send().await.unwrap();
        assert_eq!(s.status(), 204);
        let (e, d) = f.suivant().await;
        assert_eq!((e.as_str(), d["sujet"].as_str()), ("instantane", Some("plan")));
        m.poser_document("plan", 5, &json!({"soc0": 80}));
        m.poser_document("plan", 6, &json!({"soc0": 79}));
        let (_, d) = f.suivant().await;
        assert_eq!((d["ts"].as_i64(), d["donnees"]["soc0"].as_i64()), (Some(6), Some(79)));

        // Une annonce atteint la page quels que soient ses sujets.
        m.annoncer("commande", &json!({"id": 1, "etat": "confirmee"}));
        let (e, d) = f.suivant().await;
        assert_eq!((e.as_str(), d["etat"].as_str()), ("commande", Some("confirmee")));

        // Page fermée : l'abonné disparaît au prochain envoi, le sujet repasse à sa cadence lente.
        drop(f);
        for i in 0..50 {
            m.poser_document("plan", 10 + i, &json!({"soc0": i}));
            tokio::time::sleep(Duration::from_millis(20)).await;
            if m.pages() == 0 {
                break;
            }
        }
        assert!(!m.affiche("plan"), "abonné non retiré");
        let s = c.post(format!("{base}/direct/{id}/sujets")).json(&json!({"sujets": "plan"})).send().await.unwrap();
        assert_eq!(s.status(), 404);
    }
}
