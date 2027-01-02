//! Catalogue des objets : chaque appareil publié sur MQTT devient un objet au nom stable
//! (`matter:2`, `ble:<id>`), avec son état courant. Les clés des valeurs sont celles des
//! passerelles (`on`, `brightness_pct`, `power_w`, `occupied`…), sans traduction.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::lieux::Lieux;

/// Fabricant IKEA (0x117C) et produit BILRESA à molette (0x8000).
const IKEA: u64 = 0x117C;
const BILRESA_MOLETTE: u64 = 0x8000;

#[derive(Debug, Clone)]
pub struct Objet {
    pub id: String,
    pub nom: String,
    /// Genre principal (`lampe`, `prise`, `bouton`, `presence`, `contact`, `climat`…).
    pub genre: String,
    pub genres: Vec<String>,
    pub source: &'static str,
    pub disponible: bool,
    pub valeurs: Map<String, Value>,
    /// Dernière mise à jour, en secondes Unix.
    pub maj_s: i64,
    pub vendor_id: Option<u64>,
    pub product_id: Option<u64>,
    /// Matter : commandes autorisées par la passerelle (`control`). `None` : non publié.
    pub autorise: Option<bool>,
}

impl Objet {
    pub fn est_molette_bilresa(&self) -> bool {
        self.vendor_id == Some(IKEA) && self.product_id == Some(BILRESA_MOLETTE)
    }

    pub fn a_genre(&self, g: &str) -> bool {
        self.genre == g || self.genres.iter().any(|x| x == g)
    }

    /// Vue donnée aux graphes : les valeurs, plus `disponible`, `nom`, `genre`, `lieu`,
    /// `etage` et `age_s` (secondes depuis la dernière valeur).
    pub fn vue(&self, lieux: &Lieux, maintenant_s: i64) -> Value {
        let mut m = self.valeurs.clone();
        m.insert("id".into(), json!(self.id));
        m.insert("nom".into(), json!(lieux.nom_de(&self.id).unwrap_or(&self.nom)));
        m.insert("genre".into(), json!(self.genre));
        m.insert("disponible".into(), json!(self.disponible));
        m.insert("age_s".into(), json!((maintenant_s - self.maj_s).max(0)));
        let (lieu, etage) = lieux.lieu_de(&self.id);
        m.insert("lieu".into(), lieu.map_or(Value::Null, |z| json!(z)));
        m.insert("etage".into(), etage.map_or(Value::Null, |e| json!(e)));
        Value::Object(m)
    }

    /// Description pour l'API et l'éditeur.
    pub fn fiche(&self, lieux: &Lieux, maintenant_s: i64, commandable: bool, protege: bool) -> Value {
        json!({
            "id": self.id,
            "nom": lieux.nom_de(&self.id).unwrap_or(&self.nom),
            "nom_source": self.nom,
            "genre": self.genre,
            "genres": self.genres,
            "source": self.source,
            "commandable": commandable,
            "protege": protege,
            "molette": self.est_molette_bilresa(),
            "etat": self.vue(lieux, maintenant_s),
        })
    }
}

/// Climatiseur Toshiba : un automatisme peut seulement l'arrêter, et seulement nommé (alarme).
/// Sa marche reste à sa règle, tenue par energy-manager.
pub fn est_clim(id: &str) -> bool {
    id.strip_prefix("toshiba:").is_some_and(|u| u != "budget")
}

/// Chauffe-eau LG : un automatisme peut lui donner un mode pour une durée (mode manuel, tenu par
/// energy-manager), et seulement nommé. Sa marche ordinaire passe par la décision publiée.
pub fn est_chauffe_eau(id: &str) -> bool {
    id == "lg:chauffe-eau"
}

/// Départ du tableau électrique (Tongou, voies du Shelly des DEYE), commandé par daly-bms-server.
/// Il ne se coupe que nommé dans une action, jamais par une action de zone.
pub fn est_depart(id: &str) -> bool {
    id.starts_with("tasmota:") || id.starts_with("shelly:")
}

fn genre_matter(kind: &str) -> &'static str {
    match kind {
        "light" => "lampe",
        "plug" => "prise",
        "switch" => "bouton",
        "occupancy" => "presence",
        "contact" => "contact",
        "lock" => "serrure",
        "climate" => "climat",
        "illuminance" => "luminosite",
        "alarm" => "fumee",
        "leak" => "fuite",
        "air" => "air",
        _ => "autre",
    }
}

/// État Matter publié par `matter-gateway` (`santuario/matter/node/<id>/state`).
/// `None` : message vide (appareil retiré) ou illisible.
pub fn depuis_matter(node: &str, charge: &[u8]) -> Option<Objet> {
    let v: Value = serde_json::from_slice(charge).ok()?;
    let o = v.as_object()?;
    let kind = o.get("kind").and_then(Value::as_str).unwrap_or("other");
    let genres = o
        .get("kinds")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(|k| genre_matter(k).to_string()).collect())
        .unwrap_or_default();
    Some(Objet {
        id: format!("matter:{node}"),
        nom: o.get("label").and_then(Value::as_str).unwrap_or(node).to_string(),
        genre: genre_matter(kind).to_string(),
        genres,
        source: "matter",
        disponible: o.get("available").and_then(Value::as_bool).unwrap_or(false),
        valeurs: o.get("values").and_then(Value::as_object).cloned().unwrap_or_default(),
        maj_s: o.get("updated_at").and_then(Value::as_i64).unwrap_or(0),
        vendor_id: o.get("vendor_id").and_then(Value::as_u64),
        product_id: o.get("product_id").and_then(Value::as_u64),
        autorise: o.get("control").and_then(Value::as_bool),
    })
}

/// État BLE publié par `ble-gateway` (`santuario/ble/<id>/state`). L'adresse MAC n'est pas
/// reprise dans les valeurs.
pub fn depuis_ble(id: &str, charge: &[u8], maintenant_s: i64) -> Option<Objet> {
    let v: Value = serde_json::from_slice(charge).ok()?;
    let mut valeurs = v.as_object()?.clone();
    valeurs.remove("mac");
    let nom = valeurs.get("name").and_then(Value::as_str).unwrap_or(id).to_string();
    let maj_s = valeurs.get("last_seen").and_then(Value::as_i64).unwrap_or(maintenant_s);
    Some(Objet {
        id: format!("ble:{id}"),
        nom,
        genre: "capteur".into(),
        genres: vec!["capteur".into()],
        source: "ble",
        disponible: true,
        valeurs,
        maj_s,
        vendor_id: None,
        product_id: None,
        autorise: None,
    })
}

/// État d'un radar de présence publié par `santuario-radars` (`santuario/radar/<id>/state`). Radar muet : indisponible,
/// avec sa dernière valeur ; ce n'est jamais une absence. `None` : message vide (radar retiré) ou illisible.
pub fn depuis_radar(id: &str, charge: &[u8], maintenant_s: i64) -> Option<Objet> {
    let v: Value = serde_json::from_slice(charge).ok()?;
    let valeurs = v.get("values")?.as_object()?.clone();
    Some(Objet {
        id: format!("radar:{id}"),
        nom: v.get("name").and_then(Value::as_str).unwrap_or(id).to_string(),
        genre: "presence".into(),
        genres: vec!["presence".into()],
        source: "radar",
        disponible: v.get("available").and_then(Value::as_bool).unwrap_or(false),
        valeurs,
        maj_s: v.get("updated_at").and_then(Value::as_i64).unwrap_or(maintenant_s),
        vendor_id: None,
        product_id: None,
        autorise: None,
    })
}

/// Appui de bouton normalisé.
#[derive(Debug, Clone, PartialEq)]
pub struct Appui {
    pub objet: String,
    /// Endpoint Matter (touche).
    pub bouton: u64,
    /// Canal d'une molette BILRESA (1 à 3).
    pub canal: Option<u64>,
    pub geste: String,
    /// Nom Matter de l'événement (`multi_press_complete`…).
    pub evenement: String,
    pub appuis: u64,
    /// Crans d'une rotation de molette.
    pub crans: Option<u64>,
}

impl Appui {
    pub fn json(&self) -> Value {
        json!({
            "bouton": self.bouton,
            "canal": self.canal,
            "geste": self.geste,
            "evenement": self.evenement,
            "appuis": self.appuis,
            "crans": self.crans,
        })
    }
}

fn geste_simple(evenement: &str, appuis: u64) -> &'static str {
    match evenement {
        "multi_press_complete" => match appuis {
            0 | 1 => "appui",
            2 => "double_appui",
            _ => "appuis_multiples",
        },
        "long_press" => "appui_long",
        "long_release" => "fin_appui_long",
        "initial_press" => "debut_appui",
        "short_release" => "relache",
        "multi_press_ongoing" => "appuis_en_cours",
        "switch_latched" => "bascule",
        _ => "autre",
    }
}

/// Événement publié par `matter-gateway` (`santuario/matter/node/<id>/event`). Molette BILRESA :
/// 3 canaux de 3 touches (↻, ↺, appui central), une rotation arrive en appuis multiples, un par
/// cran (même correspondance que la page Matter).
pub fn appui_matter(objet: Option<&Objet>, node: &str, charge: &[u8]) -> Option<Appui> {
    let v: Value = serde_json::from_slice(charge).ok()?;
    let bouton = v.get("endpoint").and_then(Value::as_u64)?;
    let evenement = v.get("event").and_then(Value::as_str).unwrap_or("unknown").to_string();
    let appuis = v.get("presses").and_then(Value::as_u64).unwrap_or(1);
    let molette = objet.is_some_and(Objet::est_molette_bilresa) && (1..=9).contains(&bouton);
    let (canal, geste, crans) = if molette {
        let canal = (bouton - 1) / 3 + 1;
        match (bouton - 1) % 3 {
            0 => (Some(canal), "rotation_horaire".to_string(), Some(appuis.max(1))),
            1 => (Some(canal), "rotation_antihoraire".to_string(), Some(appuis.max(1))),
            _ => (Some(canal), geste_simple(&evenement, appuis).to_string(), None),
        }
    } else {
        (None, geste_simple(&evenement, appuis).to_string(), None)
    };
    Some(Appui { objet: format!("matter:{node}"), bouton, canal, geste, evenement, appuis, crans })
}

/// Valeur d'une clé dans la vue d'un objet (`on`, `brightness_pct`, `disponible`…).
pub fn valeur<'a>(vue: &'a Value, cle: &str) -> Option<&'a Value> {
    cle.split('.').try_fold(vue, |v, k| v.get(k))
}

pub type Catalogue = BTreeMap<String, Objet>;

#[cfg(test)]
mod tests {
    use super::*;

    fn molette() -> Objet {
        depuis_matter(
            "27",
            br#"{"label":"B1","kind":"switch","kinds":["switch"],"available":true,
                 "values":{"battery_pct":100.0},"updated_at":10,"vendor_id":4476,"product_id":32768}"#,
        )
        .unwrap()
    }

    #[test]
    fn molette_rotation_et_appui() {
        let m = molette();
        assert!(m.est_molette_bilresa());
        let a = appui_matter(Some(&m), "27", br#"{"endpoint":4,"event":"multi_press_complete","presses":3}"#).unwrap();
        assert_eq!((a.canal, a.geste.as_str(), a.crans), (Some(2), "rotation_horaire", Some(3)));
        let a = appui_matter(Some(&m), "27", br#"{"endpoint":8,"event":"multi_press_complete","presses":1}"#).unwrap();
        assert_eq!((a.canal, a.geste.as_str()), (Some(3), "rotation_antihoraire"));
        let a = appui_matter(Some(&m), "27", br#"{"endpoint":3,"event":"multi_press_complete","presses":2}"#).unwrap();
        assert_eq!((a.canal, a.geste.as_str(), a.crans), (Some(1), "double_appui", None));
        let a = appui_matter(Some(&m), "27", br#"{"endpoint":6,"event":"long_press","presses":0}"#).unwrap();
        assert_eq!((a.canal, a.geste.as_str()), (Some(2), "appui_long"));
    }

    #[test]
    fn bouton_ordinaire() {
        let a = appui_matter(None, "5", br#"{"endpoint":2,"event":"multi_press_complete","presses":1}"#).unwrap();
        assert_eq!((a.objet.as_str(), a.bouton, a.canal, a.geste.as_str()), ("matter:5", 2, None, "appui"));
    }

    #[test]
    fn radar_de_presence() {
        let o = depuis_radar("6001a-01", br#"{"name":"Radar salon","model":"ld6001a","available":false,"values":{"occupied":true,"people":2,"rssi":-60},"updated_at":100}"#, 160).unwrap();
        assert_eq!((o.id.as_str(), o.nom.as_str(), o.genre.as_str(), o.disponible), ("radar:6001a-01", "Radar salon", "presence", false));
        assert_eq!((&o.valeurs["occupied"], &o.valeurs["people"], o.maj_s), (&json!(true), &json!(2), 100), "muet : la dernière valeur, dite indisponible");
        assert!(depuis_radar("6001a-01", b"", 1).is_none() && depuis_radar("6001a-01", b"{}", 1).is_none());
    }

    /// L'autorisation donnée dans la page Matter l'emporte sur la liste ; un capteur ne se commande pas.
    #[test]
    fn autorisation_de_la_passerelle() {
        let c = crate::config::Controle { proprietaire: vec!["matter:2".into(), "matter:9".into()], ..Default::default() };
        let o = |id: &str, genre: &str, control: &str| {
            depuis_matter(id, format!(r#"{{"label":"x","kind":"{genre}","kinds":["{genre}"],"available":true,"values":{{}},"updated_at":1{control}}}"#).as_bytes()).unwrap()
        };
        assert!(c.commandable(&o("36", "light", r#","control":true"#)), "hors liste, autorisée");
        assert!(c.commandable(&o("32", "plug", r#","control":true"#)));
        assert!(!c.commandable(&o("2", "light", r#","control":false"#)), "autorisation retirée");
        assert!(c.commandable(&o("2", "light", "")) && !c.commandable(&o("36", "light", "")), "non publié : la liste");
        assert!(!c.commandable(&o("9", "occupancy", r#","control":true"#)), "capteur");
    }

    #[test]
    fn etat_matter_lampe() {
        let o = depuis_matter("2", br#"{"label":"Lampe 2","kind":"light","kinds":["light"],"available":true,
            "values":{"on":true,"brightness_pct":32.0},"updated_at":100}"#).unwrap();
        assert_eq!((o.id.as_str(), o.genre.as_str(), o.disponible), ("matter:2", "lampe", true));
        assert!(depuis_matter("2", b"").is_none());
        assert_eq!(o.autorise, None, "passerelle qui ne dit rien");
        let vue = o.vue(&Lieux::default(), 160);
        assert_eq!(valeur(&vue, "age_s"), Some(&json!(60)));
        assert_eq!(valeur(&vue, "brightness_pct"), Some(&json!(32.0)));
    }
}
