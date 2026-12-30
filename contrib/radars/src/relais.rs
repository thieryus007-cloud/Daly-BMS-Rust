//! Une tâche par radar : elle seule parle à la carte, sur une seule connexion. Le relais tient la liste, l'état de
//! chacun, la carte des positions, et transmet les réglages.

use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::task::JoinHandle;

use crate::base::Base;
use crate::config::Config;
use crate::modele::{Cible, Lecture, Modele, Piece, Zone};
use crate::presence::Presence;

/// Réglages et pièce relus de temps en temps : ils peuvent changer depuis la page de la carte.
const RELECTURE_MS: i64 = 300_000;
const ECRITURE_MS: i64 = 300_000;
const HEURE_MS: i64 = 3_600_000;
pub const PAS_M: f64 = 0.25;
pub const ABSENCE_S: i64 = 30;
/// Une carte qui se tait est demandée moins souvent.
const REPRISE_MS: u64 = 5_000;

/// Heure du relais. `SANTUARIO_HORLOGE` (ms Unix) la fait partir d'ailleurs, pour le banc ; absente en production.
pub fn maintenant() -> i64 {
    static DECALAGE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    t + DECALAGE.get_or_init(|| std::env::var("SANTUARIO_HORLOGE").ok().and_then(|x| x.parse::<i64>().ok()).map_or(0, |v| v - t))
}

/// Refus en une phrase, avec le code HTTP qui va avec.
#[derive(Debug, PartialEq)]
pub enum Refus {
    Demande(String),
    Inconnu,
    Conflit(String),
    /// La carte ne répond pas, ou pas ce qu'il faut.
    Carte(String),
    Interne,
}
impl From<anyhow::Error> for Refus {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!("{e:#}");
        Refus::Interne
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Etat {
    /// Pas encore de quoi dire s'il y a quelqu'un.
    Attente,
    Direct,
    Muet,
    /// La carte répond, le radar n'envoie plus rien.
    Fige,
}
impl Etat {
    pub fn mot(self) -> &'static str {
        ["attente", "direct", "muet", "fige"][self as usize]
    }
}

/// Ce que la base garde d'un radar.
#[derive(Debug, Clone)]
pub struct Fiche {
    pub id: String,
    pub modele: Modele,
    pub adresse: String,
    pub nom: String,
    pub absence_s: i64,
    /// Plan tourné de 0 à 3 quarts de tour, pour l'écran seulement.
    pub quarts: i64,
    pub piece: Option<Piece>,
}

#[derive(Default)]
struct Vivant {
    presence: Presence,
    lecture: Lecture,
    cibles: Vec<Cible>,
    reglages: Value,
    relu: i64,
    ok: Option<i64>,
    trame: i64,
    cadence: Option<f64>,
    etat: Option<Etat>,
    /// Depuis quand l'état est celui-ci.
    etat_ts: i64,
    passages: HashMap<(i64, i64, i64), u32>,
    ecrit: i64,
    dernier: i64,
}

pub struct Radar {
    fiche: Mutex<Fiche>,
    vivant: Mutex<Vivant>,
    /// Une seule demande à la fois vers la carte.
    porte: tokio::sync::Mutex<()>,
    debut: i64,
}

pub struct Relais {
    pub config: Config,
    base: Base,
    http: reqwest::Client,
    radars: Mutex<BTreeMap<String, (Arc<Radar>, JoinHandle<()>)>>,
    pub publier: tokio::sync::Notify,
    /// Ajouts et suppressions, un à la fois.
    liste: tokio::sync::Mutex<()>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changement {
    pub nom: Option<String>,
    pub adresse: Option<String>,
    pub absence_s: Option<i64>,
    pub quarts: Option<i64>,
}

fn nom_valide(n: &str) -> Result<String, Refus> {
    let n = n.trim();
    if (1..=40).contains(&n.chars().count()) && !n.chars().any(char::is_control) { Ok(n.into()) } else { Err(Refus::Demande("Nom : de 1 à 40 caractères.".into())) }
}

impl Radar {
    pub fn fiche(&self) -> Fiche {
        self.fiche.lock().unwrap().clone()
    }

    fn etat_a(&self, v: &Vivant, c: &Config, ts: i64) -> Etat {
        match v.ok {
            None if ts - self.debut <= c.radars.muet_s * 1000 => Etat::Attente,
            None => Etat::Muet,
            Some(ok) if ts - ok > c.radars.muet_s * 1000 => Etat::Muet,
            Some(_) if ts - v.trame > c.radars.fige_s * 1000 => Etat::Fige,
            Some(_) if v.presence.occupe.is_none() => Etat::Attente,
            Some(_) => Etat::Direct,
        }
    }

    /// Un relevé réussi.
    fn recevoir(&self, l: Lecture, ts: i64) {
        let f = self.fiche();
        let mut v = self.vivant.lock().unwrap();
        let coupure = v.ok.is_none_or(|ok| ts - ok > 5_000);
        if coupure || matches!(v.etat, Some(Etat::Muet | Etat::Fige)) && l.trames != v.lecture.trames {
            v.presence.reprendre(ts);
        }
        if l.trames != v.lecture.trames || v.ok.is_none() {
            if let Some(ok) = v.ok.filter(|ok| !coupure && l.trames > v.lecture.trames && ts > *ok) {
                let c = (l.trames - v.lecture.trames) as f64 * 1000.0 / (ts - ok) as f64;
                v.cadence = Some(v.cadence.map_or(c, |a| a * 0.8 + c * 0.2));
            }
            v.trame = ts;
        }
        v.cibles = f.piece.as_ref().map(|p| p.cibles(&l)).unwrap_or_default();
        // Un radar figé répète sa dernière image : elle ne prouve plus rien.
        if ts - v.trame <= 3_000 && f.piece.is_some() {
            let dedans = v.cibles.iter().filter(|c| c.dedans).count() as u32;
            v.presence.noter(ts, dedans, f.absence_s * 1000);
            let secondes = v.ok.map_or(1, |ok| ((ts - ok) as f64 / 1000.0).round().clamp(1.0, 3.0) as u32);
            let places: Vec<_> = v.cibles.iter().filter(|c| c.dedans).map(|c| (ts / HEURE_MS, (c.u / PAS_M).floor() as i64, (c.v / PAS_M).floor() as i64)).collect();
            places.into_iter().for_each(|k| *v.passages.entry(k).or_default() += secondes);
        }
        (v.lecture, v.ok) = (l, Some(ts));
    }

    /// Message MQTT retenu ; `None` tant que la présence n'est pas sue. Une carte muette garde sa dernière valeur, dite indisponible.
    pub fn message(&self) -> Option<Value> {
        let (f, v) = (self.fiche(), self.vivant.lock().unwrap());
        let occupe = v.presence.occupe?;
        Some(json!({"name": f.nom, "model": f.modele.cle(), "available": v.etat == Some(Etat::Direct), "values": {"occupied": occupe, "people": v.presence.personnes, "rssi": v.lecture.rssi_dbm}}))
    }

    /// Document de l'application.
    pub fn document(&self) -> Value {
        let (f, v) = (self.fiche(), self.vivant.lock().unwrap());
        let etat = v.etat.unwrap_or(Etat::Attente);
        let direct = etat == Etat::Direct;
        let zones = f.piece.map(|p| f.modele.zones(&v.reglages, &p)).unwrap_or_default();
        // Rien qui change à chaque seconde sans rien apprendre : le document ne part que s'il a changé.
        json!({
            "id": f.id, "nom": f.nom, "modele": f.modele.nom(), "etat": etat.mot(), "depuis": v.etat_ts,
            "presence": v.presence.occupe.filter(|_| direct), "personnes": v.presence.occupe.filter(|_| direct).map(|_| v.presence.personnes), "presence_ts": (direct && v.presence.depuis > 0).then_some(v.presence.depuis),
            "cibles": if matches!(etat, Etat::Direct | Etat::Attente) { json!(v.cibles) } else { json!([]) },
            "piece": f.piece, "radar": f.piece.map(|p| p.radar()), "quarts": f.quarts, "portee_m": f.modele.portee_m(&v.reglages),
            "zones": zones.iter().filter(|z| z.active).collect::<Vec<_>>(), "genre_zone": f.modele.genre_zone(), "absence_s": f.absence_s,
            "sante": {
                "version": f.modele.version(&v.reglages), "trames_s": v.cadence.map(f64::round), "rssi_dbm": v.lecture.rssi_dbm.map(|x| (x as f64 / 3.0).round() as i64 * 3),
                "allume_ts": v.ok.map(|ok| (ok - v.lecture.uptime_s * 1000) / 60_000 * 60_000), "recuperations": v.lecture.recuperations,
            },
        })
    }

    pub fn nuage(&self) -> Value {
        let (f, v) = (self.fiche(), self.vivant.lock().unwrap());
        let vif = !matches!(v.etat, Some(Etat::Muet | Etat::Fige) | None);
        json!({"ts": v.ok, "points": f.piece.filter(|_| vif).map(|p| p.points(&v.lecture)).unwrap_or_default()})
    }
}

impl Relais {
    pub async fn nouveau(config: Config, base: Base) -> anyhow::Result<Arc<Self>> {
        let http = reqwest::Client::builder()
            .no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_millis(config.radars.delai_ms))
            .pool_max_idle_per_host(1).pool_idle_timeout(Duration::from_secs(10)).tcp_nodelay(true).build()?;
        let r = Arc::new(Self { config, base, http, radars: Mutex::default(), publier: Default::default(), liste: Default::default() });
        for f in r.fiches().await? {
            r.demarrer(f);
        }
        Ok(r)
    }

    async fn fiches(&self) -> anyhow::Result<Vec<Fiche>> {
        self.base.faire(|c| {
            let mut r = c.prepare("SELECT id, modele, adresse, nom, absence_s, quarts, piece FROM radar ORDER BY id")?;
            let l = r.query_map([], |l| Ok((l.get::<_, String>(1)?, Fiche { id: l.get(0)?, modele: Modele::A, adresse: l.get(2)?, nom: l.get(3)?, absence_s: l.get(4)?, quarts: l.get(5)?, piece: l.get::<_, Option<String>>(6)?.and_then(|t| serde_json::from_str(&t).ok()) })))?;
            Ok(l.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().filter_map(|(m, f)| Some(Fiche { modele: Modele::depuis(&m)?, ..f })).collect())
        }).await
    }

    fn demarrer(self: &Arc<Self>, f: Fiche) -> Arc<Radar> {
        let id = f.id.clone();
        let ts = maintenant();
        let r = Arc::new(Radar { fiche: Mutex::new(f), vivant: Mutex::new(Vivant { trame: ts, etat_ts: ts, ecrit: ts, ..Vivant::default() }), porte: Default::default(), debut: ts });
        let tache = tokio::spawn(self.clone().suivre(r.clone()));
        if let Some((_, ancienne)) = self.radars.lock().unwrap().insert(id, (r.clone(), tache)) {
            ancienne.abort();
        }
        r
    }

    pub fn tous(&self) -> Vec<Arc<Radar>> {
        self.radars.lock().unwrap().values().map(|x| x.0.clone()).collect()
    }
    pub fn un(&self, id: &str) -> Result<Arc<Radar>, Refus> {
        self.radars.lock().unwrap().get(id).map(|x| x.0.clone()).ok_or(Refus::Inconnu)
    }

    async fn suivre(self: Arc<Self>, r: Arc<Radar>) {
        let mut tic = tokio::time::interval(Duration::from_millis(self.config.radars.periode_ms));
        tic.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tic.tick().await;
            let f = r.fiche();
            let lu = self.demander(&r, &f.adresse, "/hlk_targets.json").await.and_then(|j| f.modele.lire(&j).ok_or_else(|| "réponse illisible".into()));
            let ts = maintenant();
            let echec = match lu {
                Ok(l) => {
                    r.recevoir(l, ts);
                    let relire = { let v = r.vivant.lock().unwrap(); ts - v.relu >= RELECTURE_MS };
                    if relire {
                        self.relire(&r).await;
                    }
                    None
                }
                Err(e) => Some(e),
            };
            self.constater(&r, echec.as_deref());
            if maintenant() - r.vivant.lock().unwrap().ecrit >= ECRITURE_MS {
                self.ranger(&r).await;
            }
            if r.vivant.lock().unwrap().etat == Some(Etat::Muet) {
                tokio::time::sleep(Duration::from_millis(REPRISE_MS.min(self.config.radars.periode_ms * 5))).await;
            }
        }
    }

    /// Met l'état à jour, dit au journal ce qui change, et demande une publication s'il le faut.
    fn constater(&self, r: &Radar, echec: Option<&str>) {
        let ts = maintenant();
        let change = {
            let mut v = r.vivant.lock().unwrap();
            let etat = r.etat_a(&v, &self.config, ts);
            let change = v.etat != Some(etat);
            if change {
                let id = r.fiche().id;
                match (v.etat, etat) {
                    (_, Etat::Muet) => tracing::warn!("{id} ne répond plus ({})", echec.unwrap_or("aucune réponse")),
                    (_, Etat::Fige) => tracing::warn!("{id} : la carte répond, mais le radar n'envoie plus rien"),
                    (Some(Etat::Muet | Etat::Fige), _) => tracing::info!("{id} répond de nouveau"),
                    _ => {}
                }
                // Une panne date de la dernière réponse, pas du moment où on la constate.
                v.etat_ts = match etat { Etat::Muet => v.ok.unwrap_or(r.debut), Etat::Fige => v.trame, _ => ts };
                v.etat = Some(etat);
            }
            let resume = i64::from(v.presence.occupe == Some(true)) * 1000 + i64::from(v.presence.personnes) + 1;
            let bouge = v.dernier != resume;
            v.dernier = resume;
            change || bouge
        };
        if change {
            self.publier.notify_one();
        }
    }

    // ── La carte ──────────────────────────────────────────────────────────────────────────

    /// Une adresse n'apparaît jamais dans un message ni dans le journal.
    async fn repondre(&self, q: reqwest::RequestBuilder) -> Result<Value, String> {
        let raison = |e: reqwest::Error| if e.is_timeout() { "délai dépassé" } else if e.is_connect() { "connexion impossible" } else if e.is_decode() { "réponse illisible" } else { "erreur réseau" }.to_string();
        let r = q.send().await.map_err(raison)?;
        if !r.status().is_success() {
            return Err(format!("réponse {}", r.status().as_u16()));
        }
        let octets = r.bytes().await.map_err(raison)?;
        if octets.len() > 64 * 1024 { Err("réponse trop longue".into()) } else { serde_json::from_slice(&octets).map_err(|_| "réponse illisible".into()) }
    }
    async fn demander(&self, r: &Radar, adresse: &str, chemin: &str) -> Result<Value, String> {
        let _seul = r.porte.lock().await;
        self.repondre(self.http.get(format!("http://{adresse}{chemin}"))).await
    }
    async fn envoyer(&self, r: &Radar, chemin: &str, f: &[(String, String)]) -> Result<Value, Refus> {
        let corps = f.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
        let adresse = r.fiche().adresse;
        let _seul = r.porte.lock().await;
        self.repondre(self.http.post(format!("http://{adresse}{chemin}")).header("content-type", "application/x-www-form-urlencoded").body(corps)).await.map_err(|e| Refus::Carte(format!("Le radar n’a pas pris le réglage : {e}.")))
    }

    /// Réglages et pièce, relus sur la carte. Un échec garde ce qu'on savait.
    async fn relire(&self, r: &Radar) {
        let f = r.fiche();
        let reglages = self.demander(r, &f.adresse, "/radar_settings").await.ok().filter(|j| Modele::reconnaitre(j) == Some(f.modele));
        let piece = self.demander(r, &f.adresse, "/room_config").await.ok().and_then(|j| Piece::depuis(&j));
        {
            let mut v = r.vivant.lock().unwrap();
            // Un échec est retenté dix secondes plus tard, pas au relevé suivant.
            v.relu = if reglages.is_some() && piece.is_some() { maintenant() } else { maintenant() - RELECTURE_MS + 10_000 };
            if let Some(j) = reglages {
                v.reglages = j;
            }
        }
        if let Some(p) = piece.filter(|p| f.piece != Some(*p)) {
            r.fiche.lock().unwrap().piece = Some(p);
            self.garder(r).await;
        }
    }

    // ── La base ───────────────────────────────────────────────────────────────────────────

    async fn garder(&self, r: &Radar) {
        let f = r.fiche();
        let piece = f.piece.and_then(|p| serde_json::to_string(&p).ok());
        let e = self.base.faire(move |c| c.execute("UPDATE radar SET adresse = ?2, nom = ?3, absence_s = ?4, quarts = ?5, piece = ?6 WHERE id = ?1", rusqlite::params![f.id, f.adresse, f.nom, f.absence_s, f.quarts, piece])).await;
        if let Err(e) = e {
            tracing::error!("fiche non gardée : {e:#}");
        }
    }

    /// Temps passé par endroit, ajouté à la base.
    pub async fn ranger(&self, r: &Radar) {
        let id = r.fiche().id;
        let (l, limite) = {
            let mut v = r.vivant.lock().unwrap();
            v.ecrit = maintenant();
            (std::mem::take(&mut v.passages), (maintenant() - i64::from(self.config.donnees.jours) * 86_400_000) / HEURE_MS)
        };
        let e = self.base.faire(move |c| {
            let t = c.transaction()?;
            for ((heure, x, y), n) in l {
                t.execute("INSERT INTO passage VALUES(?1, ?2, ?3, ?4, ?5) ON CONFLICT DO UPDATE SET secondes = secondes + excluded.secondes", rusqlite::params![id, heure, x, y, n])?;
            }
            t.execute("DELETE FROM passage WHERE radar = ?1 AND heure < ?2", rusqlite::params![id, limite])?;
            t.commit()
        }).await;
        if let Err(e) = e {
            tracing::error!("positions non gardées : {e:#}");
        }
    }

    /// Secondes passées par carré de 25 cm depuis `heures`.
    pub async fn carte(&self, id: &str, heures: i64) -> Result<Value, Refus> {
        let r = self.un(id)?;
        self.ranger(&r).await;
        let (id, de) = (id.to_string(), maintenant() / HEURE_MS - heures.clamp(1, i64::from(self.config.donnees.jours) * 24) + 1);
        let (l, premier) = self.base.faire(move |c| {
            let mut q = c.prepare("SELECT x, y, SUM(secondes) FROM passage WHERE radar = ?1 AND heure >= ?2 GROUP BY x, y ORDER BY y, x")?;
            let l = q.query_map(rusqlite::params![id, de], |l| Ok([l.get::<_, i64>(0)?, l.get(1)?, l.get(2)?]))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((l, c.query_row("SELECT MIN(heure) FROM passage WHERE radar = ?1", [&id], |l| l.get::<_, Option<i64>>(0))?))
        }).await?;
        Ok(json!({"pas_m": PAS_M, "carres": l, "premier_ts": premier.map(|h| h * HEURE_MS)}))
    }

    // ── La liste ──────────────────────────────────────────────────────────────────────────

    /// Une adresse de la maison, et rien d'autre : ce service ne doit pas servir à en joindre une ailleurs.
    fn adresse(&self, texte: &str) -> Result<String, Refus> {
        let t = texte.trim().trim_start_matches("http://").trim_end_matches('/');
        if self.config.radars.locales && t.strip_prefix("127.0.0.1:").is_some_and(|p| p.parse::<u16>().is_ok()) {
            return Ok(t.into());
        }
        match t.parse::<Ipv4Addr>() {
            Ok(a) if a.is_private() => Ok(a.to_string()),
            _ => Err(Refus::Demande("Une adresse de la maison est attendue, par exemple 192.168.1.50.".into())),
        }
    }

    /// Regarde ce qui répond à cette adresse, sans rien garder. Seule l'adresse est à donner : le modèle se reconnaît seul.
    pub async fn essayer(&self, adresse: &str) -> Result<(Value, Fiche), Refus> {
        let adresse = self.adresse(adresse)?;
        let muet = |e: String| Refus::Carte(format!("Rien ne répond comme un radar à cette adresse ({e})."));
        let lire = |c: &'static str| self.repondre(self.http.get(format!("http://{adresse}{c}")));
        let reglages = lire("/radar_settings").await.map_err(muet)?;
        let modele = Modele::reconnaitre(&reglages).ok_or_else(|| Refus::Carte("Un appareil répond, mais ce n’est ni un HLK-LD6001A ni un HLK-LD6001B.".into()))?;
        let piece = Piece::depuis(&lire("/room_config").await.map_err(muet)?);
        let l = modele.lire(&lire("/hlk_targets.json").await.map_err(muet)?).ok_or_else(|| muet("réponse illisible".into()))?;
        let fiches: Vec<Fiche> = self.tous().iter().map(|r| r.fiche()).collect();
        let n = fiches.iter().filter(|f| f.modele == modele).filter_map(|f| f.id.rsplit_once('-')?.1.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        let id = format!("{}-{n:02}", modele.prefixe());
        let deja = fiches.iter().find(|f| f.adresse == adresse).map(|f| f.nom.clone());
        let nom = format!("Radar {}", id.to_uppercase());
        let vus = piece.map(|p| p.cibles(&l).iter().filter(|c| c.dedans).count());
        let j = json!({"modele": modele.nom(), "version": modele.version(&reglages), "nom": nom, "piece": piece, "personnes": vus, "deja": deja});
        Ok((j, Fiche { id, modele, adresse, nom, absence_s: ABSENCE_S, quarts: 0, piece }))
    }

    pub async fn ajouter(self: &Arc<Self>, adresse: &str, nom: Option<&str>) -> Result<Arc<Radar>, Refus> {
        let _un = self.liste.lock().await;
        let (vu, mut f) = self.essayer(adresse).await?;
        if let Some(n) = vu["deja"].as_str() {
            return Err(Refus::Conflit(format!("Ce radar est déjà là : {n}.")));
        }
        if let Some(n) = nom.filter(|n| !n.trim().is_empty()) {
            f.nom = nom_valide(n)?;
        }
        let g = f.clone();
        self.base.faire(move |c| c.execute("INSERT INTO radar VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", rusqlite::params![g.id, g.modele.cle(), g.adresse, g.nom, g.absence_s, g.quarts, g.piece.and_then(|p| serde_json::to_string(&p).ok()), maintenant()])).await?;
        tracing::info!("{} ajouté ({})", f.id, f.modele.nom());
        Ok(self.demarrer(f))
    }

    pub async fn changer(self: &Arc<Self>, id: &str, c: Changement) -> Result<(), Refus> {
        let _un = self.liste.lock().await;
        let r = self.un(id)?;
        let nom = c.nom.as_deref().map(nom_valide).transpose()?;
        if c.absence_s.is_some_and(|x| !(5..=3600).contains(&x)) {
            return Err(Refus::Demande("Délai d’absence : de 5 secondes à une heure.".into()));
        }
        if c.quarts.is_some_and(|x| !(0..=3).contains(&x)) {
            return Err(Refus::Demande("Le plan tourne par quarts de tour.".into()));
        }
        let adresse = match c.adresse {
            Some(a) if self.adresse(&a)? != r.fiche().adresse => {
                let (vu, f) = self.essayer(&a).await?;
                if let Some(n) = vu["deja"].as_str() {
                    return Err(Refus::Conflit(format!("Cette adresse est celle de {n}.")));
                }
                if f.modele != r.fiche().modele {
                    return Err(Refus::Demande(format!("À cette adresse répond un {} : ajoutez-le comme un nouveau radar.", f.modele.nom())));
                }
                Some(f.adresse)
            }
            _ => None,
        };
        {
            let mut f = r.fiche.lock().unwrap();
            f.nom = nom.unwrap_or_else(|| f.nom.clone());
            f.absence_s = c.absence_s.unwrap_or(f.absence_s);
            f.quarts = c.quarts.unwrap_or(f.quarts);
            f.adresse = adresse.unwrap_or_else(|| f.adresse.clone());
        }
        r.vivant.lock().unwrap().relu = 0;
        self.garder(&r).await;
        self.publier.notify_one();
        Ok(())
    }

    pub async fn retirer(&self, id: &str) -> Result<(), Refus> {
        let _un = self.liste.lock().await;
        let (_, tache) = self.radars.lock().unwrap().remove(id).ok_or(Refus::Inconnu)?;
        tache.abort();
        let i = id.to_string();
        self.base.faire(move |c| {
            c.execute("DELETE FROM passage WHERE radar = ?1", [&i])?;
            c.execute("DELETE FROM radar WHERE id = ?1", [&i])
        }).await?;
        tracing::info!("{id} retiré");
        self.publier.notify_one();
        Ok(())
    }

    // ── Les réglages ──────────────────────────────────────────────────────────────────────

    /// Réglages lus sur la carte à l'instant ; à défaut, les derniers connus.
    pub async fn reglages(&self, id: &str) -> Result<Value, Refus> {
        let r = self.un(id)?;
        self.relire(&r).await;
        let (f, v) = (r.fiche(), r.vivant.lock().unwrap());
        if v.reglages.is_null() {
            return Err(Refus::Carte("Le radar ne répond pas : ses réglages ne sont pas connus.".into()));
        }
        Ok(json!({
            "adresse": f.adresse, "reglages": f.modele.decrire(&v.reglages), "zones": f.piece.map(|p| f.modele.zones(&v.reglages, &p)).unwrap_or_default(), "genre_zone": f.modele.genre_zone(),
            "piece": f.piece, "memoire_o": v.lecture.memoire_o, "cote_max_m": crate::modele::COTE_MAX_M, "hauteur_max_m": crate::modele::HAUTEUR_MAX_M,
        }))
    }

    pub async fn regler(&self, id: &str, demande: &Map<String, Value>) -> Result<(), Refus> {
        let r = self.un(id)?;
        let m = r.fiche().modele;
        let f = m.formulaire(demande).map_err(Refus::Demande)?;
        if f.is_empty() {
            return Err(Refus::Demande("Aucun réglage à changer.".into()));
        }
        let j = self.envoyer(&r, "/radar_settings", &f).await?;
        let pris = m.accepte(&f, &j);
        self.poser_reglages(&r, j);
        if pris { Ok(()) } else { Err(Refus::Carte("Le radar a gardé son ancien réglage.".into())) }
    }

    pub async fn poser_zones(&self, id: &str, zones: &[Zone]) -> Result<(), Refus> {
        let r = self.un(id)?;
        let f = r.fiche();
        let piece = f.piece.ok_or_else(|| Refus::Carte("Les dimensions de la pièce ne sont pas encore lues.".into()))?;
        if r.vivant.lock().unwrap().reglages.is_null() {
            self.relire(&r).await;
        }
        let actuelles = f.modele.zones(&r.vivant.lock().unwrap().reglages.clone(), &piece);
        for envoi in f.modele.formulaires_zones(zones, &actuelles, &piece).map_err(Refus::Demande)? {
            let j = self.envoyer(&r, "/radar_settings", &envoi).await?;
            self.poser_reglages(&r, j);
        }
        Ok(())
    }

    fn poser_reglages(&self, r: &Radar, j: Value) {
        if Modele::reconnaitre(&j).is_some() {
            r.vivant.lock().unwrap().reglages = j;
        }
    }

    pub async fn poser_piece(&self, id: &str, p: Piece) -> Result<(), Refus> {
        p.controler().map_err(Refus::Demande)?;
        let r = self.un(id)?;
        let lue = Piece::depuis(&self.envoyer(&r, "/room_config", &p.formulaire()).await?).ok_or_else(|| Refus::Carte("Le radar a donné une réponse illisible.".into()))?;
        r.fiche.lock().unwrap().piece = Some(lue);
        self.garder(&r).await;
        let proche = |a: f64, b: f64| (a - b).abs() < 0.011;
        if proche(lue.largeur_m, p.largeur_m) && proche(lue.longueur_m, p.longueur_m) && proche(lue.hauteur_m, p.hauteur_m) && lue.mur == p.mur { Ok(()) } else { Err(Refus::Carte("Le radar a gardé d’autres dimensions.".into())) }
    }

    /// Relance le module radar ; la carte et son Wi-Fi continuent.
    pub async fn redemarrer(&self, id: &str) -> Result<(), Refus> {
        let r = self.un(id)?;
        tracing::info!("{id} : redémarrage du radar demandé");
        self.envoyer(&r, "/radar_restart", &[]).await.map(drop)
    }

    /// Avant l'arrêt : rien ne se perd, et personne ne croit lire du direct.
    pub async fn finir(&self) {
        for r in self.tous() {
            self.ranger(&r).await;
            r.vivant.lock().unwrap().etat = Some(Etat::Muet);
        }
    }
}

#[cfg(test)]
#[path = "relais_essais.rs"]
mod tests;
