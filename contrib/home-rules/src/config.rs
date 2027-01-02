//! Configuration (`/etc/home-rules/config.toml`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub mqtt: Mqtt,
    #[serde(default)]
    pub http: Http,
    pub donnees: Donnees,
    #[serde(default)]
    pub matter: Matter,
    #[serde(default)]
    pub controle: Controle,
    #[serde(default)]
    pub lieu: Option<Lieu>,
    #[serde(default)]
    pub telegram: Option<Telegram>,
    /// Objets en lecture seule tirés de sujets MQTT quelconques (énergie, chauffe-eau, Toshiba…).
    #[serde(default)]
    pub objets_mqtt: Vec<ObjetMqtt>,
    /// Objet agrégé des chargeurs solaires Victron (« MPPT global »).
    #[serde(default)]
    pub mppt: Option<Mppt>,
    /// Socle de supervision (registre, export) ; absent : valeurs par défaut.
    #[serde(default)]
    pub socle: Socle,
    /// Valeurs d'objets republiées sur un sujet MQTT (température de pièce d'un climatiseur
    /// lue sur un capteur Matter, pour energy-manager et daly-bms-server).
    #[serde(default)]
    pub relais: Vec<Relais>,
    /// Sujets sur lesquels un bloc `Publication` peut publier un document (retenu).
    #[serde(default)]
    pub publication: PublicationCfg,
}

/// Sujets autorisés aux blocs `Publication` (configuration publiée pour energy-manager, par
/// exemple `santuario/toshiba_rules/config`). Vide : aucune publication.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationCfg {
    #[serde(default)]
    pub sujets: Vec<String>,
}

/// Une valeur d'objet republiée, retenue, sur un sujet MQTT : la valeur seule (`13.8`), à
/// chaque relevé de l'objet, au plus une fois par minute si elle ne change pas.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relais {
    /// Objet du catalogue (ex. « matter:30 »).
    pub objet: String,
    /// Clé de l'objet (ex. « temperature_c »).
    pub cle: String,
    /// Sujet publié (ex. « santuario/toshiba_rules/room/Shorai-32 »).
    pub sujet: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Socle {
    /// API PromQL de daly-bms-server, source de l'historique exporté.
    #[serde(default = "historique")]
    pub historique: String,
    /// API du collecteur d'événements (santuario-collecteur), relayée pour la vue Chronologie.
    #[serde(default = "collecteur")]
    pub collecteur: String,
    /// API du planificateur (santuario-planificateur), relayée pour la page Énergie.
    #[serde(default = "planificateur")]
    pub planificateur: String,
    /// Service de musique (santuario-musique), relayé sous `/musique/`.
    #[serde(default = "musique")]
    pub musique: String,
    /// API d'energy-manager, qui tient le mode manuel du chauffe-eau.
    #[serde(default = "energy_manager")]
    pub energy_manager: String,
}

impl Default for Socle {
    fn default() -> Self {
        Self { historique: historique(), collecteur: collecteur(), planificateur: planificateur(), musique: musique(), energy_manager: energy_manager() }
    }
}

fn historique() -> String {
    "http://127.0.0.1:8080".into()
}

fn collecteur() -> String {
    "http://127.0.0.1:8095".into()
}

fn energy_manager() -> String {
    "http://127.0.0.1:8081".into()
}

fn musique() -> String {
    "http://127.0.0.1:8097".into()
}

fn planificateur() -> String {
    "http://127.0.0.1:8096".into()
}

/// Objet décrit sujet par sujet : `valeurs` associe une clé de l'objet à un sujet MQTT
/// (`+` admis ; `sujet#/pointeur/json` pour n'en prendre qu'une partie ; la clé `"*"` fusionne
/// un objet JSON entier). Une charge Venus `{"value": x}` donne `x`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjetMqtt {
    /// Identifiant stable, `famille:nom` (`victron:smartshunt`) ; jamais `matter:`, `ble:` ni `radar:`.
    pub id: String,
    pub nom: String,
    #[serde(default = "genre_capteur")]
    pub genre: String,
    #[serde(default)]
    pub valeurs: BTreeMap<String, String>,
    /// Sujet de disponibilité (`online`, `Online`, `1`, `true` → disponible). Absent :
    /// disponible dès la première valeur.
    #[serde(default)]
    pub disponibilite: Option<String>,
    /// Moyennes glissantes (pondérées par le temps) : clé → fenêtres en secondes ; ajoute
    /// `<clé>_moy_<N>s`, nulle tant que la fenêtre n'est pas couverte à 90 %.
    #[serde(default)]
    pub moyennes: BTreeMap<String, Vec<u64>>,
}

fn genre_capteur() -> String {
    "capteur".into()
}

/// Chargeurs solaires Victron (`N/<portail>/solarcharger/<instance>/…`) réunis en un objet.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mppt {
    #[serde(default = "id_mppt")]
    pub id: String,
    #[serde(default = "nom_mppt")]
    pub nom: String,
    /// Instances suivies ; vide : toutes celles qui publient.
    #[serde(default)]
    pub instances: Vec<u32>,
    /// Au-delà, les valeurs d'un chargeur ne comptent plus (`nb_frais`, `bridees`…).
    #[serde(default = "d90i")]
    pub frais_s: i64,
    /// Fenêtres (s) des moyennes de `pv_w`.
    #[serde(default)]
    pub moyennes: Vec<u64>,
}

fn id_mppt() -> String {
    "victron:mppt".into()
}
fn nom_mppt() -> String {
    "MPPT (global)".into()
}
fn d90i() -> i64 {
    90
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mqtt {
    pub hote: String,
    pub port: u16,
    pub client_id: String,
    /// Préfixe des sujets publiés par le service (`<prefixe>/status`, `<prefixe>/stats`).
    pub prefixe: String,
}

impl Default for Mqtt {
    fn default() -> Self {
        Self {
            hote: "127.0.0.1".into(),
            port: 1883,
            client_id: "home-rules".into(),
            prefixe: "santuario/home-rules".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Http {
    pub ecoute: String,
    /// Fichiers construits de l'éditeur (Vite). Absent : page d'attente.
    pub ui: PathBuf,
}

impl Default for Http {
    fn default() -> Self {
        Self { ecoute: "0.0.0.0:8092".into(), ui: "/usr/local/share/home-rules/ui".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Donnees {
    /// Dossier des automatismes, de `lieux.json` et de `home-rules.db`.
    pub dossier: PathBuf,
    #[serde(default = "jours_journal")]
    pub jours_journal: u32,
    /// Conservation de l'historique des états Matter et BLE et des appuis (`historique.db`),
    /// lu par le rejeu des automatismes.
    #[serde(default = "jours_historique")]
    pub jours_historique: u32,
}

fn jours_journal() -> u32 {
    30
}

fn jours_historique() -> u32 {
    14
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matter {
    pub passerelle: String,
}

impl Default for Matter {
    fn default() -> Self {
        Self { passerelle: "http://127.0.0.1:8091".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controle {
    /// Objets que le service a le droit de commander (`matter:2`…).
    #[serde(default)]
    pub proprietaire: Vec<String>,
    /// Objets qu'aucun automatisme ne peut éteindre (`off`, `toggle`).
    #[serde(default)]
    pub proteges: Vec<String>,
    #[serde(default = "d60")]
    pub evaluations_par_minute: usize,
    #[serde(default = "d20")]
    pub commandes_par_objet_par_minute: usize,
    #[serde(default = "d120")]
    pub commandes_par_minute: usize,
    #[serde(default = "d3")]
    pub profondeur_cascade: u32,
}

fn d60() -> usize {
    60
}
fn d20() -> usize {
    20
}
fn d120() -> usize {
    120
}
fn d3() -> u32 {
    3
}

impl Controle {
    /// Vrai si le service peut commander cet objet. Lampe ou prise Matter : l'autorisation de la
    /// passerelle fait foi (page Matter, « Autoriser les commandes ») ; la liste `proprietaire`
    /// sert tant qu'elle n'est pas publiée, et pour les autres familles.
    pub fn commandable(&self, o: &crate::objets::Objet) -> bool {
        o.autorise.map_or_else(|| self.proprietaire.contains(&o.id), |a| a && (o.a_genre("lampe") || o.a_genre("prise")))
    }
}

impl Default for Controle {
    fn default() -> Self {
        Self {
            proprietaire: Vec::new(),
            proteges: Vec::new(),
            evaluations_par_minute: d60(),
            commandes_par_objet_par_minute: d20(),
            commandes_par_minute: d120(),
            profondeur_cascade: d3(),
        }
    }
}

/// Position, pour le lever et le coucher du soleil. Absente : déclencheurs « soleil » inactifs.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lieu {
    pub latitude: f64,
    pub longitude: f64,
}

/// Bot Telegram des notifications. Le jeton et la conversation sont lus dans un fichier à part
/// (root seulement, `LoadCredential=` de systemd), jamais dans ce fichier-ci.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Telegram {
    pub fichier_secret: PathBuf,
}

impl Config {
    pub fn lire(chemin: &Path) -> anyhow::Result<Self> {
        let texte = std::fs::read_to_string(chemin)
            .with_context(|| format!("lecture de {}", chemin.display()))?;
        let c: Self = toml::from_str(&texte).with_context(|| format!("{}", chemin.display()))?;
        c.verifier().with_context(|| format!("{}", chemin.display()))?;
        Ok(c)
    }

    /// Objets MQTT : identifiants uniques, hors des familles des passerelles, sujets non vides.
    pub(crate) fn verifier(&self) -> anyhow::Result<()> {
        let mut vus = BTreeSet::new();
        let ids = self.objets_mqtt.iter().map(|o| o.id.as_str()).chain(self.mppt.as_ref().map(|m| m.id.as_str()));
        for id in ids {
            anyhow::ensure!(
                !id.is_empty() && !id.starts_with("matter:") && !id.starts_with("ble:") && !id.starts_with("radar:") && !id.starts_with(crate::musique::FAMILLE),
                "objet MQTT « {id} » : identifiant vide ou réservé aux passerelles (matter:, ble:, radar:, musique:)"
            );
            anyhow::ensure!(vus.insert(id), "objet MQTT « {id} » décrit deux fois");
        }
        for o in &self.objets_mqtt {
            anyhow::ensure!(!o.valeurs.is_empty(), "objet MQTT « {} » : aucune valeur", o.id);
            for (cle, sujet) in &o.valeurs {
                anyhow::ensure!(!sujet.split('#').next().unwrap_or("").is_empty(), "objet « {} », clé « {cle} » : sujet vide", o.id);
            }
            for (cle, f) in &o.moyennes {
                anyhow::ensure!(o.valeurs.contains_key(cle), "objet « {} » : moyenne de « {cle} », clé inconnue", o.id);
                anyhow::ensure!(f.iter().all(|s| *s > 0), "objet « {} » : fenêtre de moyenne nulle", o.id);
            }
        }
        let mut sujets = BTreeSet::new();
        for r in &self.relais {
            anyhow::ensure!(!r.objet.is_empty() && !r.cle.is_empty(), "relais vers « {} » : objet ou clé vide", r.sujet);
            anyhow::ensure!(
                !r.sujet.is_empty() && !r.sujet.contains(['+', '#']),
                "relais de « {} » : sujet vide ou avec un joker", r.objet
            );
            anyhow::ensure!(
                !r.sujet.starts_with("santuario/matter/") && !r.sujet.starts_with("santuario/ble/")
                    && !r.sujet.starts_with(&format!("{}/", self.mqtt.prefixe)),
                "relais vers « {} » : sujet réservé (passerelles, home-rules)", r.sujet
            );
            anyhow::ensure!(sujets.insert(r.sujet.as_str()), "relais : sujet « {} » publié deux fois", r.sujet);
        }
        for s in &self.publication.sujets {
            anyhow::ensure!(!s.is_empty() && !s.contains(['+', '#']), "publication : sujet « {s} » vide ou avec un joker");
            anyhow::ensure!(
                !s.starts_with("santuario/matter/") && !s.starts_with("santuario/ble/")
                    && !s.starts_with(&format!("{}/", self.mqtt.prefixe)),
                "publication : sujet « {s} » réservé (passerelles, home-rules)"
            );
            anyhow::ensure!(sujets.insert(s.as_str()), "publication : sujet « {s} » déjà publié (relais ou doublon)");
        }
        Ok(())
    }

    /// Sujets MQTT des objets décrits dans la configuration (sans les pointeurs JSON) et sujets
    /// de `[publication]` (document retenu, comparé avant de publier).
    pub fn sujets_objets(&self) -> Vec<String> {
        let mut s: BTreeSet<String> = self.publication.sujets.iter().cloned().collect();
        for o in &self.objets_mqtt {
            for sujet in o.valeurs.values().chain(o.disponibilite.iter()) {
                s.insert(sujet.split('#').next().unwrap_or("").to_string());
            }
        }
        if self.mppt.is_some() {
            for f in crate::sources::CHAMPS_MPPT {
                s.insert(format!("N/+/solarcharger/+/{f}"));
            }
        }
        s.into_iter().filter(|x| !x.is_empty()).collect()
    }

    pub fn dossier_automatismes(&self) -> PathBuf {
        self.donnees.dossier.join("automatismes")
    }
}
