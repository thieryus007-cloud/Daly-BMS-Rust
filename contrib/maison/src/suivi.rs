//! Commandes en cours : envoi, preuve par relecture, remplacement, limites et journal
//! (docs/dashboards/01-architecture.md § 7). Ce qui part vers un appareil est décidé par `commandes::preparer`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{ConnectInfo, Query, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::amont::Echec;
use crate::commandes::{obei, preparer, Contexte, Demande, Plan, Refus};
use crate::config::Config;
use crate::horloge::maintenant_ms;
use crate::releves::Maison;
use crate::sujets::{automatismes, texte, Amonts};
use crate::web::{erreur, interne, Erreur};

const PAS: Duration = Duration::from_millis(250);
/// Un appareil lent à répondre garde ce temps pour montrer son nouvel état.
const APRES_REPONSE: Duration = Duration::from_secs(3);
/// Commande sans preuve : temps laissé au nouvel état pour arriver sur les pages.
const RELECTURE: Duration = Duration::from_secs(2);
const DOUBLE_MS: i64 = 300;
const SALVE: usize = 20;
const SALVE_MS: i64 = 10_000;

/// D'où vient la demande : en-têtes de la page, transmis en amont, et adresse de l'écran.
#[derive(Clone, Default)]
pub struct Origine {
    pub page: Option<String>,
    pub navigateur: Option<String>,
    pub adresse: String,
}

impl Origine {
    pub fn lire(h: &HeaderMap, x: &Extensions) -> Self {
        let lire = |n: &str| h.get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
        let adresse = x.get::<ConnectInfo<SocketAddr>>().map_or_else(|| "locale".into(), |c| c.0.ip().to_canonical().to_string());
        Self { page: lire("referer"), navigateur: lire("user-agent"), adresse }
    }
    pub fn par(&self) -> String {
        socle::origine::decrire(self.page.as_deref(), Some(&self.adresse), self.navigateur.as_deref())
    }
}

struct EnCours {
    numero: u64,
    ts: i64,
    remplacer: watch::Sender<bool>,
}

#[derive(Default)]
pub struct Suivi {
    /// Par point : la dernière commande, tant qu'elle n'est pas close.
    en_cours: Mutex<HashMap<String, EnCours>>,
    /// Par appareil : les envois se font l'un après l'autre, le dernier geste arrive donc le dernier.
    files: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    salves: Mutex<HashMap<String, VecDeque<i64>>>,
    suivant: AtomicU64,
}

impl Suivi {
    /// Vingt commandes en 10 s au plus pour une même adresse.
    fn compter(&self, adresse: &str, ts: i64) -> bool {
        let mut s = self.salves.lock().unwrap();
        s.retain(|_, l| l.back().is_some_and(|t| ts - t < SALVE_MS));
        let l = s.entry(adresse.into()).or_default();
        l.retain(|t| ts - t < SALVE_MS);
        if l.len() >= SALVE {
            return false;
        }
        l.push_back(ts);
        true
    }

    /// Prend la place de la commande précédente du même point ; `None` si elle part à l'instant.
    fn prendre(&self, point: &str, ts: i64) -> Option<(u64, watch::Receiver<bool>)> {
        let mut l = self.en_cours.lock().unwrap();
        if l.get(point).is_some_and(|e| ts - e.ts < DOUBLE_MS) {
            return None;
        }
        let (numero, (tx, rx)) = (self.suivant.fetch_add(1, Ordering::Relaxed), watch::channel(false));
        if let Some(ancienne) = l.insert(point.into(), EnCours { numero, ts, remplacer: tx }) {
            ancienne.remplacer.send_replace(true);
        }
        Some((numero, rx))
    }

    fn rendre(&self, point: &str, numero: u64) {
        let mut l = self.en_cours.lock().unwrap();
        if l.get(point).is_some_and(|e| e.numero == numero) {
            l.remove(point);
        }
    }

    fn file(&self, objet: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.files.lock().unwrap().entry(objet.into()).or_default().clone()
    }
}

/// Ce que la maison permet à cet instant.
fn contexte(a: &Amonts, c: &Config) -> Contexte {
    let ids = |l: &[String]| l.iter().cloned().collect::<HashSet<_>>();
    let mut x = Contexte {
        actives: c.commandes.actives,
        proteges: ids(&c.commandes.proteges),
        pausables: ids(&c.commandes.pausables),
        reglables: ids(&c.commandes.reglables),
        volume_max: a.point("musique:enceinte/volume_max").unwrap_or(0.0),
        deye_coupes: a.json("regles").is_some_and(|x| x["deye"]["on"] == false),
        ..Contexte::default()
    };
    x.proteges.extend(a.liste("objets", "").iter().filter(|o| o["protege"] == true).map(|o| texte(o, "id").to_string()));
    for p in a.liste("automatismes", "/automatismes").iter().filter(|p| !automatismes::pausable(p, c)) {
        x.pausables.remove(texte(p, "id"));
    }
    for p in a.liste("registre", "/points") {
        if p["commande"]["actions"].as_array().is_some_and(|l| !l.is_empty()) {
            x.commandables.insert(texte(p, "id").into());
        }
        if p["cle"] == "hue_deg" {
            x.en_couleur.insert(texte(p, "objet").into());
        }
    }
    for v in a.liste("valeurs", "/valeurs") {
        if let Some(o) = texte(v, "point").strip_suffix("/regle").filter(|o| o.starts_with("toshiba:")) {
            if v["valeur"]["mode"] == "auto" && v["valeur"]["suspended"].is_null() {
                x.regle_active.insert(o.into());
            }
        }
    }
    x
}

fn refuser(r: Refus, a: &Amonts, c: &Config) -> Erreur {
    match r {
        Refus::Desactivees => erreur(StatusCode::FORBIDDEN, "Les commandes ne sont pas encore en service sur ces écrans."),
        Refus::Protege(o) => {
            let nom = c.maison.courts.get(&o).cloned().or_else(|| a.liste("objets", "").iter().find(|x| x["id"] == o.as_str()).map(|x| texte(x, "nom").to_string()));
            erreur(StatusCode::FORBIDDEN, format!("{} : reste toujours alimenté.", nom.unwrap_or(o)))
        }
        Refus::Invalide(m) => erreur(StatusCode::UNPROCESSABLE_ENTITY, m),
    }
}

/// Fin d'une commande : `confirmee`, `refusee` ou `sans_confirmation`.
struct Issue(&'static str, Option<String>);

fn remplacee() -> Issue {
    Issue("sans_confirmation", Some("remplacée".into()))
}

/// Relevés à refaire avant d'annoncer la fin : les pages reçoivent le nouvel état d'abord, sinon l'ancien
/// reparaîtrait un instant. Une valeur prouvée est déjà relue ; restent les documents tirés d'une autre route.
fn a_relire(objet: &str, prouvee: bool) -> &'static [&'static str] {
    match (objet.split(':').next(), prouvee) {
        (Some("toshiba"), _) => &["toshiba", "toshiba_regles"],
        (Some("musique"), _) => &["lecteur"],
        (_, true) => &[],
        (Some("automatisme"), _) => &["automatismes"],
        (Some("alarme"), _) => &["alertes"],
        (Some("lg"), _) => &["regles"],
        _ => &["valeurs"],
    }
}

async fn relire(m: &Maison, cles: &[&str]) {
    let (ts, fin) = (maintenant_ms(), Instant::now() + RELECTURE);
    cles.iter().for_each(|c| m.hater(c));
    while Instant::now() < fin && cles.iter().any(|c| m.amonts().docs.get(c).is_none_or(|d| d.ts <= ts)) {
        tokio::time::sleep(PAS / 2).await;
    }
}

async fn executer(m: &Maison, d: &Demande, plan: &Plan, o: &Origine, rx: &mut watch::Receiver<bool>) -> Issue {
    let debut = Instant::now();
    {
        let file = m.suivi.file(&d.objet);
        let _tour = file.lock().await;
        if *rx.borrow() {
            return remplacee();
        }
        for r in &plan.requetes {
            match m.amont.envoyer(r, o, plan.delai).await {
                Ok(()) => {}
                Err(Echec::Refus(t)) => return Issue("refusee", Some(t)),
                Err(Echec::Silence(t)) => return Issue("sans_confirmation", Some(t)),
            }
        }
    }
    if plan.attendus.is_empty() {
        relire(m, a_relire(&d.objet, false)).await;
        return Issue("confirmee", None);
    }
    let (envoye, fin) = (maintenant_ms(), (debut + plan.delai).max(Instant::now() + APRES_REPONSE));
    loop {
        m.hater("valeurs");
        tokio::select! {
            _ = rx.changed() => return remplacee(),
            _ = tokio::time::sleep(PAS) => {}
        }
        let a = m.amonts();
        // Un relevé d'avant l'envoi ne prouve rien.
        let frais = a.docs.get("valeurs").is_some_and(|d| d.ts >= envoye);
        if frais && plan.attendus.iter().all(|x| obei(x, a.brut(&x.point).unwrap_or(&Value::Null))) {
            relire(m, a_relire(&d.objet, true)).await;
            return Issue("confirmee", None);
        }
        if Instant::now() >= fin {
            return Issue("sans_confirmation", Some("Pas de réponse".into()));
        }
    }
}

/// Accepte la demande et la suit jusqu'à sa fin ; rend son numéro.
pub async fn demander(m: &Arc<Maison>, d: Demande, o: Origine) -> Result<i64, Erreur> {
    let (a, ts, point) = (m.amonts(), maintenant_ms(), format!("{}/{}", d.objet, d.cle));
    let plan = preparer(&d, &contexte(&a, &m.config)).map_err(|r| refuser(r, &a, &m.config))?;
    if !m.suivi.compter(&o.adresse, ts) {
        return Err(erreur(StatusCode::TOO_MANY_REQUESTS, "Trop de commandes à la fois : attendez quelques secondes."));
    }
    let (numero, mut rx) = m.suivi.prendre(&point, ts).ok_or_else(|| erreur(StatusCode::CONFLICT, "Une commande vient de partir : recommencez."))?;
    let (par, ligne) = (o.par(), (d.objet.clone(), d.cle.clone(), d.valeur.to_string()));
    let qui = par.clone();
    let id = m.base.faire(move |c| {
        c.execute("INSERT INTO commande(ts, objet, cle, valeur, par, etat) VALUES(?1, ?2, ?3, ?4, ?5, 'envoyee')", rusqlite::params![ts, ligne.0, ligne.1, ligne.2, qui])?;
        Ok(c.last_insert_rowid())
    });
    // Sans journal, rien ne part.
    let id = id.await.inspect_err(|_| m.suivi.rendre(&point, numero)).map_err(interne)?;
    let m = m.clone();
    tokio::spawn(async move {
        let debut = Instant::now();
        let Issue(etat, message) = executer(&m, &d, &plan, &o, &mut rx).await;
        let delai = debut.elapsed().as_millis() as i64;
        m.suivi.rendre(&point, numero);
        tracing::info!("commande {id} : {point} = {} ; {etat}{} en {delai} ms ({par})", d.valeur, message.as_ref().map(|t| format!(" ({t})")).unwrap_or_default());
        let texte = message.clone();
        if let Err(e) = m.base.faire(move |c| c.execute("UPDATE commande SET etat = ?2, message = ?3, delai_ms = ?4 WHERE id = ?1", rusqlite::params![id, etat, texte, delai])).await {
            tracing::error!("journal des commandes : {e:#}");
        }
        // Les pages ont la valeur relue avant d'apprendre que la commande est finie.
        m.publier("points");
        let relu = m.magasin.valeur(&point).map_or(Value::Null, |v| v.v);
        m.magasin.annoncer("commande", &json!({"id": id, "id_client": d.id_client, "objet": d.objet, "cle": d.cle, "etat": etat, "message": message, "delai_ms": delai, "relu": relu}));
    });
    Ok(id)
}

pub async fn commander(State(m): State<Arc<Maison>>, h: HeaderMap, x: Extensions, Json(d): Json<Demande>) -> Result<Response, Erreur> {
    if d.objet.len() > 600 || d.cle.len() > 80 || d.id_client.len() > 40 {
        return Err(erreur(StatusCode::UNPROCESSABLE_ENTITY, "Demande illisible."));
    }
    let id = demander(&m, d, Origine::lire(&h, &x)).await?;
    Ok((StatusCode::ACCEPTED, Json(json!({"id": id, "etat": "envoyee"}))).into_response())
}

#[derive(Deserialize)]
pub struct Recherche {
    objet: Option<String>,
    limite: Option<u32>,
}

/// Dernières commandes, de la plus récente à la plus ancienne.
pub async fn lister(State(m): State<Arc<Maison>>, Query(r): Query<Recherche>) -> Result<Json<Value>, Erreur> {
    let lues = m.base.faire(move |c| {
        let mut q = c.prepare("SELECT id, ts, objet, cle, valeur, par, etat, message, delai_ms FROM commande WHERE ?1 IS NULL OR objet = ?1 ORDER BY id DESC LIMIT ?2")?;
        let l = q.query_map(rusqlite::params![r.objet, r.limite.unwrap_or(50).min(500)], |l| {
            let valeur: String = l.get(4)?;
            Ok(json!({
                "id": l.get::<_, i64>(0)?, "ts": l.get::<_, i64>(1)?, "objet": l.get::<_, String>(2)?, "cle": l.get::<_, String>(3)?,
                "valeur": serde_json::from_str::<Value>(&valeur).unwrap_or(Value::Null), "par": l.get::<_, String>(5)?, "etat": l.get::<_, String>(6)?,
                "message": l.get::<_, Option<String>>(7)?, "delai_ms": l.get::<_, Option<i64>>(8)?,
            }))
        })?;
        l.collect::<rusqlite::Result<Vec<_>>>()
    });
    Ok(Json(lues.await.map_err(interne)?.into()))
}

/// Au démarrage : une commande que l'arrêt a interrompue n'aura pas de réponse.
pub async fn reprendre(b: &crate::base::Base) -> anyhow::Result<()> {
    b.faire(|c| c.execute("UPDATE commande SET etat = 'sans_confirmation', message = 'service redémarré' WHERE etat = 'envoyee'", [])).await.map(drop)
}

pub async fn purger(m: &Maison) {
    let limite = maintenant_ms() - i64::from(m.config.donnees.jours_commandes) * 86_400_000;
    if let Err(e) = m.base.faire(move |c| c.execute("DELETE FROM commande WHERE ts < ?1", [limite])).await {
        tracing::warn!("journal des commandes : {e:#}");
    }
}

#[cfg(test)]
#[path = "suivi_essais.rs"]
mod tests;
