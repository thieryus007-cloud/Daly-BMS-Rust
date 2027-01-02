//! Relevés des services actuels. Chaque route a deux cadences : rapide quand un écran affiche un de ses
//! sujets, lente sinon. Un message MQTT avance le relevé suivant (docs/dashboards/01-architecture.md § 6).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde_json::json;

use crate::amont::{Amont, Source, SOURCES};
use crate::base::Base;
use crate::config::Config;
use crate::direct::{Magasin, Sujet};
use crate::energie::{self, JourEnergie};
use crate::horloge::maintenant_ms;
use crate::preferences::Preferences;
use crate::sujets::{self, Amonts, Doc};

pub struct Route {
    pub cle: &'static str,
    pub source: Source,
    /// `{debut}`, `{quart}`, `{maintenant}` : 48 h avant, dernier quart d'heure, à l'instant (secondes Unix).
    chemin: &'static str,
    /// Sujets qui en dépendent : (sujet, cadence affichée, cadence de repos), en secondes.
    pour: &'static [(Sujet, i64, i64)],
    /// Filtres MQTT qui réveillent ce relevé.
    pub eveil: &'static [&'static str],
}

const fn route(cle: &'static str, source: Source, chemin: &'static str, pour: &'static [(Sujet, i64, i64)], eveil: &'static [&'static str]) -> Route {
    Route { cle, source, chemin, pour, eveil }
}

pub const ROUTES: &[Route] = &[
    // `points` a besoin des définitions, `automatismes` du genre des appareils : le registre passe en premier.
    route("registre", Source::HomeRules, "/api/v1/socle/registre", &[("registre", 300, 600), ("points", 300, 600), ("batteries", 300, 600), ("solaire", 300, 600), ("clim", 300, 600), ("eau", 300, 600), ("automatismes", 300, 600)], &[]),
    route("valeurs", Source::HomeRules, "/api/v1/socle/valeurs", &[("points", 2, 15), ("synthese", 2, 15), ("batteries", 5, 15), ("solaire", 5, 15), ("clim", 3, 15), ("eau", 5, 15)], &["santuario/matter/node/+/state", "santuario/ble/+/state", "santuario/radar/+/state", "santuario/toshiba/+/state", "santuario/maison/mode"]),
    route("objets", Source::HomeRules, "/api/objets", &[("registre", 300, 600), ("automatismes", 300, 600)], &[]),
    route("lieux", Source::HomeRules, "/api/lieux", &[("registre", 300, 600), ("automatismes", 300, 600)], &[]),
    route("matter", Source::Daly, "/api/v1/matter", &[("registre", 300, 600), ("systeme", 10, 600)], &[]),
    route("automatismes", Source::HomeRules, "/api/automatismes", &[("automatismes", 10, 60), ("synthese", 10, 60)], &[]),
    route("alertes", Source::Daly, "/api/v1/alerts/etat", &[("alarmes", 5, 15), ("synthese", 5, 15)], &[]),
    // Pour l'unité de la mesure d'une alarme.
    route("regles_alertes", Source::Daly, "/api/v1/alerts/rules", &[("alarmes", 600, 600), ("synthese", 600, 600)], &[]),
    route("temperatures", Source::Daly, "/api/v1/venus/temperatures", &[("synthese", 30, 60), ("clim", 30, 60)], &[]),
    route("plan", Source::HomeRules, "/api/v1/plan/energie", &[("ruban", 60, 300), ("synthese", 60, 300), ("plan", 60, 300), ("eau", 60, 300), ("systeme", 60, 300)], &["santuario/plan/energie"]),
    route("prevision", Source::HomeRules, "/api/v1/plan/prevision?passe_h=48", &[("ruban", 60, 300), ("synthese", 60, 300), ("plan", 60, 300), ("solaire", 60, 300), ("clim", 300, 900), ("batteries", 300, 900), ("systeme", 300, 900)], &["santuario/plan/energie"]),
    // Chauffe-eau (départ 6) et lave-linge (prise 3) : les blocs passés du ruban.
    route("eau", Source::Daly, "/api/v1/query_range?query=avg_over_time(tasmota_power_w%7Bid%3D%226%22%7D%5B900s%5D)&start={debut}&end={quart}&step=900", &[("ruban", 60, 600)], &[]),
    route("linge", Source::HomeRules, "/api/historique?objet=matter:3&cle=power_w&debut={debut}000&fin={maintenant}000&limite=20000", &[("ruban", 60, 600)], &[]),
    route("bms1", Source::Daly, "/api/v1/bms/1/status", &[("batteries", 5, 60)], &[]),
    route("bms2", Source::Daly, "/api/v1/bms/2/status", &[("batteries", 5, 60)], &[]),
    route("bms3", Source::Daly, "/api/v1/bms/3/status", &[("batteries", 5, 60)], &[]),
    route("mppt", Source::Daly, "/api/v1/venus/mppt", &[("solaire", 5, 60)], &[]),
    route("multiplus", Source::Daly, "/api/v1/venus/inverter", &[("reseaux", 5, 60)], &[]),
    route("rs", Source::Daly, "/api/v1/venus/inverter-rs", &[("reseaux", 5, 60)], &[]),
    route("ats", Source::Daly, "/api/v1/ats/status", &[("reseaux", 5, 60)], &["santuario/ats/+"]),
    route("compteurs", Source::Daly, "/api/v1/et112", &[("reseaux", 5, 60)], &[]),
    route("departs", Source::Daly, "/api/v1/tasmota", &[("reseaux", 5, 60)], &[]),
    route("shelly", Source::Daly, "/api/v1/shelly", &[("reseaux", 5, 60)], &[]),
    route("regles", Source::EnergyManager, "/api/rules-status", &[("reseaux", 5, 60), ("eau", 5, 60), ("systeme", 5, 60)], &["santuario/em/water_heater/#"]),
    route("toshiba", Source::Daly, "/api/v1/toshiba", &[("clim", 3, 15)], &["santuario/toshiba/+/state"]),
    route("toshiba_regles", Source::Daly, "/api/v1/toshiba/rules", &[("clim", 3, 15)], &["santuario/toshiba_rules/status"]),
    // Affiché : le flux du lecteur donne les changements (lecteur.rs), ce relevé ne sert qu'à recaler.
    route("lecteur", Source::HomeRules, "/musique/api/v1/musique/lecteur", &[("musique", 30, 30), ("systeme", 10, 30)], &[]),
    // Écran Système : le Pi5, les relais Bluetooth, et la preuve que le collecteur d'événements répond.
    route("moniteur", Source::Daly, "/api/v1/monitor/status", &[("systeme", 5, 60)], &[]),
    route("ble", Source::Daly, "/api/v1/ble", &[("systeme", 10, 600)], &[]),
    // Un plan affiché suit les personnes à la seconde ; la présence elle-même passe par `valeurs`.
    route("radars", Source::Radars, "/api/v1/radars", &[("radars", 1, 60), ("systeme", 10, 60)], &["santuario/radar/+/state"]),
    route("memoire", Source::HomeRules, "/api/v1/socle/evenements?limite=1", &[("systeme", 10, 600)], &[]),
];

fn chemin(modele: &str, ts_ms: i64) -> String {
    let (s, quart) = (ts_ms / 1000, ts_ms / 900_000 * 900);
    modele.replace("{debut}", &(quart - 172_800).to_string()).replace("{quart}", &quart.to_string()).replace("{maintenant}", &s.to_string())
}

const TIC_MS: u64 = 100;
/// Le service amont doit avoir traité le même message avant qu'on le relise.
const REBOND_MS: i64 = 200;
const ECART_MIN_MS: i64 = 400;
const REPRISE_MS: i64 = 5_000;
const MUETTE_MS: i64 = 15_000;
const JOUR_MS: i64 = 300_000;

#[derive(Clone, Copy, Default)]
struct Suivi {
    essai: i64,
    echec: bool,
    en_cours: bool,
    reveil: Option<i64>,
}

pub struct Maison {
    pub config: Config,
    pub amont: Amont,
    pub magasin: Arc<Magasin>,
    pub base: Base,
    pub demarre_ts: i64,
    amonts: RwLock<Amonts>,
    suivis: Mutex<Vec<Suivi>>,
    publication: Mutex<()>,
    pub garde: crate::historique::Garde,
    pub suivi: crate::suivi::Suivi,
    pub cameras: crate::cameras::Cameras,
    pub notifications: crate::notifications::Notifications,
    /// Rempli si l'adresse sécurisée est en service.
    pub https: std::sync::OnceLock<crate::https::Adresse>,
    releve: AtomicBool,
    jour: tokio::sync::Mutex<Option<(i64, JourEnergie)>>,
}

/// Faut-il relever cette route maintenant ?
fn due(s: &Suivi, cadence_ms: i64, ts: i64) -> bool {
    if s.en_cours {
        return false;
    }
    let cadence = if s.echec { cadence_ms.min(REPRISE_MS) } else { cadence_ms };
    ts - s.essai >= cadence || (s.reveil.is_some_and(|r| ts >= r) && ts - s.essai >= ECART_MIN_MS)
}

/// Filtre MQTT : « + » pour un niveau, « # » pour la suite.
fn correspond(filtre: &str, sujet: &str) -> bool {
    let (mut f, mut s) = (filtre.split('/'), sujet.split('/'));
    loop {
        match (f.next(), s.next()) {
            (Some("#"), _) => return true,
            (Some("+"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

impl Maison {
    pub async fn nouvelle(config: Config, base: Base) -> anyhow::Result<Arc<Self>> {
        let preferences = crate::preferences::lire(&base).await?;
        crate::suivi::reprendre(&base).await?;
        Ok(Arc::new(Self {
            amont: Amont::nouveau(&config.amont)?,
            magasin: Magasin::nouveau(),
            base,
            demarre_ts: maintenant_ms(),
            amonts: RwLock::new(Amonts { preferences, ..Amonts::default() }),
            suivis: Mutex::new(vec![Suivi::default(); ROUTES.len()]),
            publication: Mutex::default(),
            garde: Default::default(),
            suivi: Default::default(),
            cameras: crate::cameras::Cameras::nouvelles(&config)?,
            notifications: Default::default(),
            https: Default::default(),
            releve: AtomicBool::new(false),
            jour: tokio::sync::Mutex::new(None),
            config,
        }))
    }

    /// Un premier relevé a abouti.
    pub fn prete(&self) -> bool {
        self.releve.load(Ordering::Relaxed)
    }

    /// Derniers documents reçus ; la copie ne coûte que des compteurs.
    pub fn amonts(&self) -> Amonts {
        self.amonts.read().unwrap().clone()
    }

    pub fn preferences(&self) -> Preferences {
        self.amonts.read().unwrap().preferences.clone()
    }

    /// Préférences vues par les pages : à défaut de choix (version 0), les favoris de la configuration.
    pub fn preferences_ou_defaut(&self) -> Preferences {
        let mut p = self.preferences();
        p.entry("favoris".into()).or_insert_with(|| crate::preferences::Preference { version: 0, valeur: json!(self.config.maison.favoris) });
        p
    }

    pub fn poser_preferences(&self, p: Preferences) {
        self.amonts.write().unwrap().preferences = p;
        self.publier("registre");
        self.publier("synthese");
        self.publier("cameras");
    }

    /// « Couper les caméras » : plus aucune image n'est demandée, montrée ni gardée.
    pub fn cameras_coupees(&self) -> bool {
        self.choix_cameras()["coupees"] == true
    }
    pub fn choix_cameras(&self) -> serde_json::Value {
        self.amonts.read().unwrap().preferences.get("cameras").map(|p| p.valeur.clone()).unwrap_or_default()
    }

    /// Reconstruit un sujet et l'envoie s'il a changé.
    pub fn publier(&self, s: Sujet) {
        let _un_seul = self.publication.lock().unwrap();
        let (a, ts) = (self.amonts.read().unwrap().clone(), maintenant_ms());
        if s == "points" {
            if let Some(p) = sujets::points::construire(&a) {
                self.magasin.poser_points(ts, p);
            }
        } else if s == "cameras" {
            self.magasin.poser_document(s, ts, &self.cameras.construire(&self.config, &self.choix_cameras()));
        } else if let Some(d) = sujets::construire(s, &a, &self.config, ts) {
            self.magasin.poser_document(s, ts, &d);
        }
    }

    pub fn reveiller(&self, sujet_mqtt: &str) {
        let ts = maintenant_ms();
        for (r, s) in ROUTES.iter().zip(self.suivis.lock().unwrap().iter_mut()) {
            if r.eveil.iter().any(|f| correspond(f, sujet_mqtt)) {
                s.reveil.get_or_insert(ts + REBOND_MS);
            }
        }
    }

    /// Relève cette route dès que possible : une commande attend sa preuve.
    pub fn hater(&self, cle: &str) {
        if let Some(i) = ROUTES.iter().position(|r| r.cle == cle) {
            self.suivis.lock().unwrap()[i].reveil = Some(maintenant_ms());
        }
    }

    /// Routes à relever maintenant, déjà marquées en cours.
    fn dues(&self) -> Vec<usize> {
        let (ts, mut suivis) = (maintenant_ms(), self.suivis.lock().unwrap());
        let mut l = Vec::new();
        for (i, r) in ROUTES.iter().enumerate().filter(|(_, r)| self.amont.installee(r.source)) {
            let cadence = r.pour.iter().map(|(s, a, repos)| if self.magasin.affiche(s) { *a } else { *repos }).min().unwrap_or(600) * 1000;
            // Source muette : un seul essai à la fois, toutes les 15 s.
            let muette = self.amont.muette(r.source).is_some();
            let occupee = || ROUTES.iter().zip(suivis.iter()).any(|(x, s)| x.source == r.source && s.en_cours);
            let voulue = if muette { ts - self.amont.essai(r.source) >= MUETTE_MS && !occupee() } else { due(&suivis[i], cadence, ts) };
            if voulue {
                suivis[i] = Suivi { essai: ts, en_cours: true, reveil: None, ..suivis[i] };
                l.push(i);
            }
        }
        l
    }

    /// Document reçu autrement que par un relevé (flux du lecteur).
    pub fn recevoir(&self, cle: &'static str, json: serde_json::Value) {
        self.amonts.write().unwrap().docs.insert(cle, Arc::new(Doc { json, ts: maintenant_ms() }));
        ROUTES.iter().filter(|r| r.cle == cle).flat_map(|r| r.pour).for_each(|(s, ..)| self.publier(s));
    }

    /// Boîtier du garage : seul document tiré du contenu d'un message MQTT. `None` : liaison coupée, plus rien n'est su.
    pub fn noter_acces(&self, message: Option<(&str, &[u8])>) {
        let nouveau = {
            let a = self.amonts.read().unwrap();
            let su = a.json("acces").unwrap_or(&serde_json::Value::Null);
            message.map_or(Some(json!({})), |(sujet, m)| sujets::acces::recevoir(su, sujet, m))
        };
        if let Some(json) = nouveau {
            self.amonts.write().unwrap().docs.insert("acces", Arc::new(Doc { json, ts: maintenant_ms() }));
            self.publier("acces");
        }
    }

    async fn relever(self: Arc<Self>, i: usize) {
        let r = &ROUTES[i];
        let lu = self.amont.lire(r.source, &chemin(r.chemin, maintenant_ms())).await;
        let echec = lu.is_err();
        if let Ok(json) = lu {
            {
                let (mut a, ts) = (self.amonts.write().unwrap(), maintenant_ms());
                if r.cle == "valeurs" {
                    Arc::make_mut(&mut a.memoire).noter(json["valeurs"].as_array().map_or(&[], Vec::as_slice), ts);
                }
                a.pannes.remove(r.cle);
                a.docs.insert(r.cle, Arc::new(Doc { json, ts }));
            }
            r.pour.iter().for_each(|(s, ..)| self.publier(s));
            self.releve.store(true, Ordering::Relaxed);
        }
        let encore = {
            let mut suivis = self.suivis.lock().unwrap();
            let encore = echec && suivis[i].echec;
            (suivis[i].en_cours, suivis[i].echec) = (false, echec);
            encore
        };
        if encore && self.amonts.write().unwrap().noter_panne(r.cle) {
            self.publier("systeme");
        }
        // Enceinte débranchée : ce qu'elle jouait hier n'est plus vrai.
        if encore && r.cle == "lecteur" {
            self.recevoir("lecteur", json!({}));
        }
    }

    /// Une source se tait ou revient : le dire, puis refaire les sujets qui en dépendent.
    fn annoncer_bascules(&self) {
        for (s, muette) in self.amont.bascules() {
            let depuis = self.amont.muette(s);
            {
                let mut a = self.amonts.write().unwrap();
                a.muettes.retain(|(x, _)| *x != s);
                a.muettes.extend(depuis.map(|d| (s, d)));
            }
            if muette {
                tracing::warn!("{} ne répond plus", s.nom());
            } else {
                tracing::info!("{} répond de nouveau", s.nom());
                ROUTES.iter().zip(self.suivis.lock().unwrap().iter_mut()).filter(|(r, _)| r.source == s).for_each(|(_, x)| x.essai = 0);
            }
            self.magasin.annoncer("source", &json!({"nom": s.nom(), "etat": if muette { "muette" } else { "ok" }, "depuis": depuis}));
            let mut faits: Vec<Sujet> = Vec::new();
            for (sujet, ..) in ROUTES.iter().filter(|r| r.source == s).flat_map(|r| r.pour) {
                if !faits.contains(sujet) {
                    faits.push(sujet);
                    self.publier(sujet);
                }
            }
        }
    }

    /// Tourne jusqu'à l'arrêt du service.
    pub async fn tenir(self: Arc<Self>) {
        let (mut tic, mut refait) = (tokio::time::interval(Duration::from_millis(TIC_MS)), 0);
        tic.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.publier("acces");
        self.publier("cameras");
        self.publier("radars");
        loop {
            tic.tick().await;
            self.annoncer_bascules();
            // Aucun relevé ne date plus la synthèse quand une source se tait.
            if maintenant_ms() - refait >= REPRISE_MS && self.muettes() {
                refait = maintenant_ms();
                self.publier("synthese");
            }
            for i in self.dues() {
                tokio::spawn(self.clone().relever(i));
            }
            // Une source que rien n'interroge est tout de même surveillée.
            for s in SOURCES.into_iter().filter(|s| self.amont.installee(*s)) {
                if maintenant_ms() - self.amont.essai(s) >= MUETTE_MS && !self.occupee(s) {
                    let m = self.clone();
                    tokio::spawn(async move { m.amont.lire(s, s.pouls()).await.map(drop) });
                    // Noté tout de suite : la réponse peut prendre plus d'un tic.
                    self.amont.noter_essai(s);
                }
            }
        }
    }

    fn sans_jour(&self) -> bool {
        self.amonts.read().unwrap().jour.is_none()
    }

    fn muettes(&self) -> bool {
        !self.amonts.read().unwrap().muettes.is_empty()
    }

    fn occupee(&self, s: Source) -> bool {
        ROUTES.iter().zip(self.suivis.lock().unwrap().iter()).any(|(r, x)| r.source == s && x.en_cours)
    }

    /// Agrégats : jours finis au passage de minuit, jour en cours toutes les 5 min si un écran est ouvert.
    pub async fn tenir_energie(self: Arc<Self>) {
        let (mut prochain, mut essai) = (0, 0);
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let ts = maintenant_ms();
            if ts >= prochain && self.prete() {
                prochain = match energie::rattraper(&self.amont, &self.base, &self.config.maison.energie, self.config.amont.jours_brut).await {
                    Ok(n) => {
                        tracing::info!("agrégats journaliers : {n} jour(s) écrit(s)");
                        crate::suivi::purger(&self).await;
                        energie::echeance(ts)
                    }
                    Err(e) => {
                        tracing::warn!("agrégats journaliers : {e} ; nouvel essai dans 10 min");
                        ts + 600_000
                    }
                };
            }
            // Prêt avant la première page, puis tenu à jour tant qu'une page est ouverte.
            if self.prete() && ts >= essai && (self.magasin.pages() > 0 || self.sans_jour()) {
                essai = if self.jour_en_cours().await.is_ok() { ts } else { ts + 30_000 };
            }
        }
    }

    /// Agrégats du jour en cours, vieux de 5 min au plus.
    pub async fn jour_en_cours(&self) -> Result<JourEnergie, String> {
        let mut place = self.jour.lock().await;
        let ts = maintenant_ms();
        if let Some((_, j)) = place.as_ref().filter(|(t, j)| ts - t < JOUR_MS && j.jour == crate::horloge::jour(ts).to_string()) {
            return Ok(j.clone());
        }
        let j = energie::en_cours(&self.amont, &self.config.maison.energie).await?;
        *place = Some((ts, j.clone()));
        self.amonts.write().unwrap().jour = Some(Arc::new(j.clone()));
        self.publier("synthese");
        Ok(j)
    }
}

#[cfg(test)]
#[path = "releves_essais.rs"]
mod tests;
