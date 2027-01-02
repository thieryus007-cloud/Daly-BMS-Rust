//! Configuration : `config.example.toml`, embarqué, donne toutes les valeurs par défaut ; le fichier
//! passé en argument ne contient que ce qui diffère. Une clé inconnue est une erreur.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

const DEFAUT: &str = include_str!("../config.example.toml");
/// Identifiants MQTT des autres services : deux clients de même nom se chassent l'un l'autre.
const CLIENTS_PRIS: &[&str] = &["home-rules", "santuario-collecteur", "santuario-planificateur", "santuario-musique", "santuario-radars", "energy-manager", "daly-bms"];

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub http: Http,
    pub https: Https,
    pub notifications: Notifications,
    pub donnees: Donnees,
    pub sauvegardes: Sauvegardes,
    pub reseau: Reseau,
    pub amont: Amonts,
    pub mqtt: Mqtt,
    pub commandes: Commandes,
    pub maison: Maison,
    pub meteo: Meteo,
    pub cameras: Cameras,
    pub plans: Plans,
    /// Une par caméra, dans la configuration du Pi5 seulement : elles portent des adresses.
    #[serde(default)]
    pub camera: Vec<Camera>,
}

/// Position : dans la configuration du Pi5 seulement.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Meteo {
    pub source: String,
    /// Fichier d'une ligne qui porte la clé.
    pub cle: PathBuf,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cameras {
    pub go2rtc: String,
}

/// Plans et maquette de la maison, posés à la main sur le Pi5 ; vide : pas de maquette.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plans {
    pub dossier: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub id: String,
    pub nom: String,
    /// Identifiant d'une pièce ou d'un extérieur du registre.
    pub lieu: Option<String>,
    /// Adresse d'une image à la demande.
    pub image: String,
    /// Nom du flux dans go2rtc ; absent : pas de direct.
    pub flux: Option<String>,
    #[serde(default)]
    pub portier: bool,
    #[serde(default)]
    pub parole: bool,
    #[serde(default)]
    pub gache: bool,
    /// Choix écrit de l'utilisateur : une caméra dans une chambre ou une salle de bain.
    #[serde(default)]
    pub piece_privee: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Http {
    pub ecoute: String,
    pub ui: PathBuf,
}

/// `ecoute` vide : pas d'adresse sécurisée.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Https {
    pub ecoute: String,
    pub dossier: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Notifications {
    pub contact: String,
    pub hotes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Donnees {
    pub fichier: PathBuf,
    pub jours_commandes: u32,
}

/// Sauvegardes du Pi5 ; `copies` vide : l'écran n'en parle pas.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sauvegardes {
    pub copies: PathBuf,
    pub etats: PathBuf,
    pub en_cours: PathBuf,
    pub demandes: PathBuf,
}

/// Accès au Pi5 par appareil connu ; `etat` vide : l'écran n'en parle pas.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reseau {
    pub etat: PathBuf,
    pub demandes: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Amonts {
    pub daly: String,
    pub home_rules: String,
    pub energy_manager: String,
    /// Relais des radars de présence ; vide : aucun radar, et aucun écran n'en parle.
    pub radars: String,
    pub delai_ms: u64,
    pub jours_brut: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mqtt {
    pub actif: bool,
    pub hote: String,
    pub port: u16,
    pub client_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Commandes {
    pub actives: bool,
    pub proteges: Vec<String>,
    pub pausables: Vec<String>,
    pub reglables: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Maison {
    pub intermittents: Vec<String>,
    pub favoris: Vec<String>,
    pub masques: Vec<String>,
    pub hors_piece: Vec<String>,
    pub capacite_wh: f64,
    pub reserve_pct: f64,
    pub genres: BTreeMap<String, String>,
    pub zones: BTreeMap<String, String>,
    pub exterieurs: BTreeMap<String, String>,
    pub courts: BTreeMap<String, String>,
    pub champs: BTreeMap<String, Champ>,
    pub reglages: BTreeMap<String, Reglage>,
    pub automatismes: BTreeMap<String, Automatisme>,
    /// Nom en clair de chaque service de l'écran Système.
    pub services: BTreeMap<String, String>,
    pub energie: Energie,
}

/// Nom simple d'un réglage, et son repère pour les contrôles de cohérence de l'interface.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reglage {
    pub nom: String,
    pub cle: Option<String>,
}

/// Nom et phrases simples d'un automatisme ; `pause` : ce qui ne se fait plus quand il est en pause.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Automatisme {
    pub nom: String,
    pub phrase: String,
    pub pause: Option<String>,
}

/// Un champ de panneaux et son chargeur ; orientation en degrés de boussole.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Champ {
    pub nom: String,
    pub crete_w: f64,
    pub azimut: Option<f64>,
    pub inclinaison: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Energie {
    pub eau: u32,
    pub clim: u32,
    pub deye: u32,
    pub electro: Vec<u32>,
    pub froid: Vec<u32>,
    pub prises: Vec<u32>,
    pub departs: Vec<u32>,
    pub champs: Vec<u32>,
}

/// Les tables se complètent, toute autre valeur remplace.
fn fusionner(base: &mut toml::Table, plus: toml::Table) {
    for (k, v) in plus {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(b)), toml::Value::Table(p)) => fusionner(b, p),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

impl Config {
    pub fn analyser(texte: &str) -> Result<Self> {
        let mut t: toml::Table = DEFAUT.parse()?;
        fusionner(&mut t, texte.parse()?);
        Ok(t.try_into()?)
    }

    pub fn lire(chemin: &Path) -> Result<Self> {
        let texte = std::fs::read_to_string(chemin).with_context(|| format!("lecture de {}", chemin.display()))?;
        let c = Self::analyser(&texte).with_context(|| format!("configuration {}", chemin.display()))?;
        c.controler()?;
        Ok(c)
    }

    fn controler(&self) -> Result<()> {
        if self.http.ecoute.parse::<std::net::SocketAddr>().is_err() {
            bail!("[http] ecoute : adresse invalide « {} »", self.http.ecoute);
        }
        if !self.http.ui.join("index.html").is_file() {
            bail!("[http] ui : pas d'index.html dans {}", self.http.ui.display());
        }
        self.controler_regles()
    }

    fn controler_regles(&self) -> Result<()> {
        let id = &self.mqtt.client_id;
        if id.is_empty() || CLIENTS_PRIS.contains(&id.as_str()) {
            bail!("[mqtt] client_id « {id} » : il faut un nom propre à ce service");
        }
        if self.commandes.actives {
            for p in ["matter:8", "matter:25"] {
                if !self.commandes.proteges.iter().any(|x| x == p) {
                    bail!("[commandes] proteges doit contenir {p} : cette prise reste toujours alimentée");
                }
            }
        }
        // Un programme publie des réglages ou des décisions que d'autres attendent ; la surveillance protège les prises du froid.
        if let Some(p) = self.commandes.pausables.iter().find(|p| p.ends_with("-programme") || matches!(p.as_str(), "surveillance-froid" | "piles-faibles")) {
            bail!("[commandes] pausables : {p} ne se met pas en pause depuis ces écrans");
        }
        if let Some(p) = self.commandes.pausables.iter().find(|p| self.maison.automatismes.get(*p).is_none_or(|a| a.pause.is_none())) {
            bail!("[maison.automatismes] {p} : il manque la phrase qui dit ce que change sa pause");
        }
        if !(1..=400).contains(&self.amont.jours_brut) || self.amont.delai_ms < 200 {
            bail!("[amont] jours_brut (1 à 400) ou delai_ms (200 au moins) hors plage");
        }
        if !self.https.ecoute.is_empty() && self.https.ecoute.parse::<std::net::SocketAddr>().is_err() {
            bail!("[https] ecoute : adresse invalide « {} »", self.https.ecoute);
        }
        // La clé voyage dans l'adresse demandée : jamais en clair hors de ce poste.
        if !["https://", "http://127.0.0.1:"].iter().any(|d| self.meteo.source.starts_with(d)) {
            bail!("[meteo] source : il faut une adresse https://");
        }
        if self.meteo.latitude.is_some_and(|x| x.abs() > 90.0) || self.meteo.longitude.is_some_and(|x| x.abs() > 180.0) {
            bail!("[meteo] latitude ou longitude hors plage");
        }
        self.controler_cameras()
    }

    /// Les messages nomment la caméra, jamais son adresse.
    fn controler_cameras(&self) -> Result<()> {
        // L'API de go2rtc sait changer sa configuration : elle ne doit exister que sur le Pi5 lui-même.
        if !self.cameras.go2rtc.starts_with("http://127.0.0.1:") {
            bail!("[cameras] go2rtc : il doit écouter sur 127.0.0.1, et nulle part ailleurs");
        }
        for (i, c) in self.camera.iter().enumerate() {
            if c.id.is_empty() || !c.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || self.camera[..i].iter().any(|x| x.id == c.id) {
                bail!("[[camera]] id « {} » : lettres, chiffres et tirets, une seule fois", c.id);
            }
            if !c.image.starts_with("http://") {
                bail!("[[camera]] {} : `image` doit être une adresse http://", c.id);
            }
            if !c.piece_privee && c.lieu.as_ref().is_some_and(|l| ["chambre", "salle-de-bain"].iter().any(|x| l.contains(x))) {
                bail!("[[camera]] {} : une chambre ou une salle de bain demande `piece_privee = true`", c.id);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub fn essai() -> Config {
    Config::analyser("").unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_differences_completent_les_valeurs_par_defaut() {
        let c = Config::analyser("[http]\necoute = \"127.0.0.1:8101\"\n[maison.courts]\n\"matter:2\" = \"Lit\"").unwrap();
        assert_eq!((c.http.ecoute.as_str(), c.amont.jours_brut, c.commandes.actives), ("127.0.0.1:8101", 7, false));
        assert_eq!((c.maison.courts["matter:2"].as_str(), c.maison.courts["matter:8"].as_str()), ("Lit", "Frigo 3"));
        assert!(c.maison.courts.values().chain(c.maison.zones.values()).all(|n| n.chars().count() <= 14));
        assert!(Config::analyser("[http]\nport = 3").is_err(), "clé inconnue");
        assert!(!Config::analyser(include_str!("../config.dev.toml")).unwrap().commandes.actives);
    }

    #[test]
    fn demarrages_refuses() {
        let refuse = |t: &str| Config::analyser(t).unwrap().controler_regles().unwrap_err().to_string();
        assert!(refuse("[mqtt]\nclient_id = \"home-rules\"").contains("client_id"));
        assert!(refuse("[commandes]\nactives = true\nproteges = [\"matter:8\"]").contains("matter:25"));
        for p in ["chauffe-eau-programme", "surveillance-froid"] {
            assert!(refuse(&format!("[commandes]\npausables = [\"{p}\"]")).contains(p));
        }
        assert!(refuse("[commandes]\npausables = [\"inconnu\"]").contains("phrase"));
        let camera = |plus: &str| format!("[[camera]]\nid = \"cam-1\"\nnom = \"Caméra 1\"\nimage = \"http://192.0.2.1:8081/\"\n{plus}");
        assert!(refuse(&camera("lieu = \"etage-4-chambre-1\"")).contains("piece_privee"));
        assert!(refuse(&(camera("") + &camera(""))).contains("une seule fois"));
        assert!(refuse("[cameras]\ngo2rtc = \"http://0.0.0.0:1984\"").contains("127.0.0.1"));
        for plus in ["lieu = \"jardin-4\"", "lieu = \"etage-4-chambre-1\"\npiece_privee = true"] {
            assert!(Config::analyser(&camera(plus)).unwrap().controler_regles().is_ok());
        }
        assert!(refuse("[https]\necoute = \"8443\"").contains("[https]"));
        assert!(refuse("[meteo]\nsource = \"http://192.0.2.1\"").contains("https://"));
        assert!(refuse("[meteo]\nlatitude = 91.0").contains("hors plage"));
        assert!(essai().controler_regles().is_ok());
        assert!(Config::analyser("[commandes]\nactives = true").unwrap().controler_regles().is_ok());
    }
}
