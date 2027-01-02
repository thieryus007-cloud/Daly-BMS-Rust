//! Registre des points.
//!
//! Un point est une valeur d'un objet du catalogue (`victron:smartshunt/soc_pct`,
//! `matter:2/on`, `toshiba:Shorai-32/target_temp`). Le registre dit, pour chacun : ce que
//! c'est (type, unité, étiquettes), où (lieu), d'où ça vient (service, sujet MQTT, série
//! PromQL), à quelle fraîcheur s'attendre et, s'il est commandable, qui seul peut écrire
//! dessus et s'il est protégé.
//!
//! Servi par l'API (`GET /api/v1/socle/registre`), jamais publié en entier sur MQTT.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::qualite::{qualifier_complet, ModeMaj, Nature, Qualite};
use crate::{ident, verifier_schema, Probleme, Service};

pub const SCHEMA: &str = "socle.registre/1";

/// Vocabulaire des étiquettes (inspiré de Project Haystack : on reprend ses noms quand ils
/// existent). La liste fait foi : une étiquette absente est refusée par la validation.
pub const ETIQUETTES: &[(&str, &str)] = &[
    // Rôle du point
    ("sensor", "mesure"),
    ("cmd", "commande (état piloté)"),
    ("sp", "consigne"),
    ("forecast", "prévision"),
    ("avg", "moyenne glissante"),
    ("diag", "diagnostic (liaison, signal, trames)"),
    // Grandeur
    ("power", "puissance"),
    ("energy", "énergie"),
    ("volt", "tension"),
    ("current", "courant"),
    ("freq", "fréquence"),
    ("temp", "température"),
    ("humidity", "humidité"),
    ("irradiance", "irradiance"),
    ("illuminance", "éclairement"),
    ("pressure", "pression"),
    ("air", "qualité de l'air (CO₂, particules)"),
    ("soc", "état de charge"),
    ("duration", "durée"),
    ("signal", "qualité de signal (RSSI)"),
    ("mode", "mode de fonctionnement"),
    // Domaine
    ("elec", "électricité"),
    ("battery", "batterie"),
    ("pv", "photovoltaïque"),
    ("inverter", "onduleur ou convertisseur"),
    ("charger", "chargeur solaire (MPPT)"),
    ("meter", "compteur"),
    ("load", "consommation"),
    ("hvac", "climatisation, pompe à chaleur"),
    ("heating", "chauffage"),
    ("water", "eau chaude sanitaire"),
    ("light", "éclairage"),
    ("plug", "prise"),
    ("occupancy", "présence"),
    ("door", "porte, ouverture"),
    ("button", "bouton, molette"),
    ("weather", "météo"),
    ("safety", "sécurité : fumée, monoxyde de carbone, fuite d'eau, gel"),
    // Lieu
    ("outside", "extérieur"),
    ("zone", "pièce"),
];

/// Unités admises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Unite {
    #[serde(rename = "%")]
    Pourcent,
    #[serde(rename = "W")]
    Watt,
    #[serde(rename = "kW")]
    Kilowatt,
    #[serde(rename = "Wh")]
    WattHeure,
    #[serde(rename = "kWh")]
    KilowattHeure,
    #[serde(rename = "V")]
    Volt,
    #[serde(rename = "mV")]
    Millivolt,
    #[serde(rename = "A")]
    Ampere,
    #[serde(rename = "Ah")]
    AmpereHeure,
    #[serde(rename = "°C")]
    DegreCelsius,
    #[serde(rename = "W/m²")]
    WattParM2,
    #[serde(rename = "s")]
    Seconde,
    #[serde(rename = "min")]
    Minute,
    #[serde(rename = "h")]
    Heure,
    #[serde(rename = "Hz")]
    Hertz,
    #[serde(rename = "dBm")]
    Dbm,
    #[serde(rename = "lx")]
    Lux,
    #[serde(rename = "hPa")]
    Hectopascal,
    #[serde(rename = "K")]
    Kelvin,
    #[serde(rename = "°")]
    Degre,
    #[serde(rename = "m/s²")]
    MetreParSeconde2,
    #[serde(rename = "€")]
    Euro,
    #[serde(rename = "€/kWh")]
    EuroParKwh,
    #[serde(rename = "ppm")]
    Ppm,
    #[serde(rename = "µg/m³")]
    MicrogrammeParM3,
}

/// Type d'une valeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TypeValeur {
    Nombre,
    Booleen,
    Texte,
    /// Valeur parmi une liste (`valeurs`).
    Enum,
    /// Objet JSON (réglages, statut composé).
    Objet,
}

/// Valeur admise d'un point de type `enum`, avec son libellé.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ValeurEnum {
    pub valeur: serde_json::Value,
    pub libelle: String,
}

/// D'où vient la valeur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    /// Service qui publie la valeur.
    pub service: Service,
    /// Sujet MQTT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sujet: Option<String>,
    /// Pointeur JSON dans le message du sujet (`/soc_pct`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointeur: Option<String>,
    /// Série PromQL de l'historique (redb), avec ses étiquettes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serie: Option<String>,
}

/// Point commandable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Commande {
    /// Seul service qui écrit sur l'appareil ; il applique l'arbitrage.
    pub proprietaire: Service,
    /// Jamais commandé par un automatisme, un plan ou une IA (Frigo 3, P3).
    #[serde(default, skip_serializing_if = "crate::est_faux")]
    pub protege: bool,
    /// Actions admises (`on`, `off`, `toggle`, `brightness`…) ; vide : la valeur elle-même.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
}

/// Un point du registre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Point {
    /// `objet/cle`.
    pub id: String,
    /// Objet du catalogue (`victron:smartshunt`).
    pub objet: String,
    /// Clé de la valeur chez la passerelle (`soc_pct`).
    pub cle: String,
    /// Nom lisible.
    pub nom: String,
    #[serde(rename = "type")]
    pub type_valeur: TypeValeur,
    /// Unité (type `nombre` seulement).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unite: Option<Unite>,
    /// Valeurs admises (type `enum` seulement).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub valeurs: Vec<ValeurEnum>,
    /// Lieu (`lieux.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lieu: Option<String>,
    /// Étiquettes du vocabulaire [`ETIQUETTES`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub etiquettes: Vec<String>,
    pub source: Source,
    pub nature: Nature,
    /// Rythme de publication ; absent : `periodique`.
    #[serde(default, skip_serializing_if = "ModeMaj::est_periodique")]
    pub maj: ModeMaj,
    /// Âge au-delà duquel la valeur est périmée (s), pour un point périodique.
    pub fraicheur_s: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commande: Option<Commande>,
}

impl Point {
    /// Qualité de la valeur de ce point (âge `None` : jamais reçue).
    pub fn qualifier(&self, age_s: Option<f64>, disponible: bool) -> Qualite {
        qualifier_complet(self.nature, self.maj, age_s, self.fraicheur_s, disponible)
    }

    pub fn valider(&self, chemin: &str, problemes: &mut Vec<Probleme>) {
        let mut pb = |m: String| problemes.push(Probleme::new(chemin, m));
        if !ident::objet_valide(&self.objet) {
            pb(format!("objet « {} » invalide", self.objet));
        }
        if !ident::cle_valide(&self.cle) {
            pb(format!("clé « {} » invalide", self.cle));
        }
        if self.id != format!("{}/{}", self.objet, self.cle) {
            pb(format!("id « {} » différent de objet/cle", self.id));
        }
        if self.nom.trim().is_empty() {
            pb("nom vide".into());
        }
        if self.unite.is_some() && self.type_valeur != TypeValeur::Nombre {
            pb("une unité ne s'applique qu'à un nombre".into());
        }
        match (self.type_valeur == TypeValeur::Enum, self.valeurs.is_empty()) {
            (true, true) => pb("type enum sans valeurs".into()),
            (false, false) => pb("valeurs données pour un type autre que enum".into()),
            _ => {}
        }
        if let Some(lieu) = &self.lieu {
            if !ident::lieu_valide(lieu) {
                pb(format!("lieu « {lieu} » invalide"));
            }
        }
        let mut vues = BTreeSet::new();
        for e in &self.etiquettes {
            if !ETIQUETTES.iter().any(|(nom, _)| nom == e) {
                pb(format!("étiquette « {e} » hors vocabulaire"));
            }
            if !vues.insert(e) {
                pb(format!("étiquette « {e} » en double"));
            }
        }
        if self.fraicheur_s == 0 {
            pb("fraicheur_s doit être > 0".into());
        }
        if let Some(p) = &self.source.pointeur {
            if !p.starts_with('/') {
                pb(format!("pointeur « {p} » : doit commencer par /"));
            }
        }
        if let Some(c) = &self.commande {
            if self.nature != Nature::Mesure {
                pb("un point commandable est une mesure de l'appareil".into());
            }
            if !self.etiquettes.iter().any(|e| e == "cmd" || e == "sp") {
                pb("point commandable sans étiquette cmd ou sp".into());
            }
            if c.actions.iter().any(|a| a.trim().is_empty()) {
                pb("action vide".into());
            }
        }
    }
}

/// Registre complet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Registre {
    /// Toujours `socle.registre/1`.
    pub schema: String,
    /// Instant de génération (ms Unix).
    pub genere_ts: i64,
    /// Service qui a assemblé le registre.
    pub service: Service,
    pub points: Vec<Point>,
}

impl Registre {
    pub fn valider(&self) -> Vec<Probleme> {
        let mut p = Vec::new();
        verifier_schema(SCHEMA, &self.schema, &mut p);
        let mut ids = BTreeSet::new();
        for (i, point) in self.points.iter().enumerate() {
            let chemin = format!("points[{i}]");
            point.valider(&chemin, &mut p);
            if !ids.insert(point.id.as_str()) {
                p.push(Probleme::new(chemin, format!("id « {} » en double", point.id)));
            }
        }
        p
    }

    pub fn point(&self, id: &str) -> Option<&Point> {
        self.points.iter().find(|p| p.id == id)
    }

    /// Points portant toutes les étiquettes demandées.
    pub fn par_etiquettes<'a>(&'a self, etiquettes: &'a [&str]) -> impl Iterator<Item = &'a Point> + 'a {
        self.points.iter().filter(move |p| etiquettes.iter().all(|e| p.etiquettes.iter().any(|x| x == e)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point() -> Point {
        Point {
            id: "matter:8/on".into(),
            objet: "matter:8".into(),
            cle: "on".into(),
            nom: "Frigo 3".into(),
            type_valeur: TypeValeur::Booleen,
            unite: None,
            valeurs: vec![],
            lieu: None,
            etiquettes: vec!["cmd".into(), "plug".into()],
            source: Source { service: Service::MatterGateway, sujet: Some("santuario/matter/node/8/state".into()), pointeur: Some("/on".into()), serie: None },
            nature: Nature::Mesure,
            maj: ModeMaj::SurChangement,
            fraicheur_s: 3600,
            commande: Some(Commande { proprietaire: Service::HomeRules, protege: true, actions: vec!["on".into(), "off".into()] }),
        }
    }

    #[test]
    fn point_valide() {
        let mut p = Vec::new();
        point().valider("p", &mut p);
        assert!(p.is_empty(), "{p:?}");
    }

    #[test]
    fn erreurs_relevees() {
        let mut pt = point();
        pt.id = "matter:8/off".into();
        pt.unite = Some(Unite::Watt);
        pt.etiquettes = vec!["plug".into(), "plug".into(), "frigo".into()];
        let mut p = Vec::new();
        pt.valider("p", &mut p);
        let textes: Vec<String> = p.iter().map(|x| x.message.clone()).collect();
        assert!(textes.iter().any(|t| t.contains("différent de objet/cle")), "{textes:?}");
        assert!(textes.iter().any(|t| t.contains("unité")), "{textes:?}");
        assert!(textes.iter().any(|t| t.contains("en double")), "{textes:?}");
        assert!(textes.iter().any(|t| t.contains("hors vocabulaire")), "{textes:?}");
        assert!(textes.iter().any(|t| t.contains("sans étiquette cmd")), "{textes:?}");
    }
}
