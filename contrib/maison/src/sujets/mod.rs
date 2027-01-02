//! Un sujet = une fonction pure « documents amont → document du contrat », sans réseau ni horloge cachée.
//! Formes : docs/dashboards/reference/types.ts ; origine de chaque champ : docs/dashboards/02-donnees.md § 8.

pub mod a_traiter;
pub mod acces;
pub mod alarmes;
pub mod automatismes;
pub mod batteries;
pub mod clim;
#[cfg(test)]
pub mod contrat;
pub mod derives;
pub mod eau;
pub mod memoire;
pub mod meteo;
pub mod musique;
pub mod pieces;
pub mod plan;
pub mod points;
pub mod radars;
pub mod registre;
pub mod reseaux;
pub mod ruban;
pub mod solaire;
pub mod synthese;
pub mod systeme;

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::amont::Source;
use crate::config::Config;
use crate::direct::Sujet;
use crate::energie::JourEnergie;
use crate::preferences::Preferences;

/// Dernier document reçu d'une route amont, et son heure (ms).
pub struct Doc {
    pub json: Value,
    #[allow(dead_code)] // âge d'un document : lot 4
    pub ts: i64,
}

/// Tout ce que le service sait à un instant.
#[derive(Clone, Default)]
pub struct Amonts {
    pub docs: HashMap<&'static str, Arc<Doc>>,
    /// Sources muettes, avec la date de leur dernière réponse.
    pub muettes: Vec<(Source, i64)>,
    /// Routes en échec deux fois de suite, avec la date de leur dernière réponse.
    pub pannes: HashMap<&'static str, Option<i64>>,
    pub preferences: Preferences,
    pub memoire: Arc<memoire::Memoire>,
    /// Agrégats du jour en cours.
    pub jour: Option<Arc<JourEnergie>>,
}

impl Amonts {
    pub fn json(&self, cle: &str) -> Option<&Value> {
        self.docs.get(cle).map(|d| &d.json)
    }
    /// Retient la dernière réponse d'une route qui n'aboutit plus ; vrai la première fois.
    pub fn noter_panne(&mut self, cle: &'static str) -> bool {
        let vu = self.docs.get(cle).map(|d| d.ts);
        self.pannes.insert(cle, vu).is_none()
    }
    pub fn muette(&self, s: Source) -> bool {
        self.muettes.iter().any(|(x, _)| *x == s)
    }
    /// Valeur brute d'un point de home-rules, même de type objet.
    pub fn brut(&self, point: &str) -> Option<&Value> {
        self.liste("valeurs", "/valeurs").iter().find(|v| v["point"] == point).map(|v| &v["valeur"])
    }
    pub fn point(&self, point: &str) -> Option<f64> {
        self.brut(point)?.as_f64()
    }
    /// Éléments d'une liste à la racine du document, ou sous `pointeur`.
    pub fn liste(&self, cle: &str, pointeur: &str) -> &[Value] {
        self.json(cle).and_then(|j| j.pointer(pointeur)).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }
}

/// `None` tant qu'il manque un document indispensable.
pub fn construire(s: Sujet, a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    match s {
        "registre" => serde_json::to_value(registre::construire(a, c)?).ok(),
        "synthese" => synthese::construire(a, c, maintenant),
        "ruban" => ruban::construire(a, maintenant),
        "alarmes" => alarmes::construire(a, c),
        "automatismes" => automatismes::construire(a, c, maintenant),
        "batteries" => batteries::construire(a, c, maintenant),
        "solaire" => solaire::construire(a, c, maintenant),
        "reseaux" => reseaux::construire(a, c, maintenant),
        "plan" => plan::construire(a, maintenant),
        "clim" => clim::construire(a, c, maintenant),
        "eau" => eau::construire(a, maintenant),
        "musique" => musique::construire(a),
        "acces" => acces::construire(a),
        "systeme" => systeme::construire(a, c, maintenant),
        "meteo" => meteo::construire(a, maintenant),
        "radars" => Some(radars::construire(a)),
        _ => None,
    }
}

/// Document du planificateur (secondes Unix) émis il y a moins de 2 h.
pub fn frais(emis_ts: &Value, maintenant: i64) -> bool {
    emis_ts.as_i64().is_some_and(|t| maintenant / 1000 - t < 7200)
}

/// Heure d'un relevé amont (ISO 8601) en ms, et s'il a plus de `age_max`. Sans heure lisible, il est vieux.
pub fn vieux(horodatage: &Value, maintenant: i64, age_max: i64) -> (Option<i64>, bool) {
    let ts = horodatage.as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|d| d.timestamp_millis());
    (ts, ts.is_none_or(|t| maintenant - t > age_max))
}

const QUALITES: [&str; 5] = ["absente", "perimee", "prevue", "estimee", "mesuree"];
/// La plus mauvaise qualité d'une liste.
pub fn pire<'a>(l: impl IntoIterator<Item = &'a str>) -> &'a str {
    l.into_iter().min_by_key(|q| QUALITES.iter().position(|x| x == q)).unwrap_or("absente")
}
pub fn dixieme(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
pub fn centieme(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
pub fn millieme(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

pub fn texte<'a>(v: &'a Value, cle: &str) -> &'a str {
    v[cle].as_str().unwrap_or("")
}

#[cfg(test)]
pub mod essai {
    use super::*;
    use serde_json::json;

    /// Petite maison inventée, aux formes des API réelles.
    pub fn maison() -> Amonts {
        let mut a = Amonts::default();
        let mut poser = |cle: &'static str, json: Value| {
            a.docs.insert(cle, Arc::new(Doc { json, ts: 1 }));
        };
        let p = |id: &str, r#type: &str, plus: Value| {
            let (objet, cle) = id.split_once('/').unwrap();
            let mut x = json!({"id": id, "objet": objet, "cle": cle, "type": r#type, "nom": format!("Nom · {cle}"), "source": {}});
            x.as_object_mut().unwrap().extend(plus.as_object().unwrap().clone());
            x
        };
        poser("registre", json!({"points": [
            p("matter:2/on", "booleen", json!({"commande": {"actions": ["on", "off", "toggle"]}})),
            p("matter:2/color_temp_k", "nombre", json!({"unite": "K", "commande": {"actions": ["color_temp"]}})),
            p("matter:2/color_x", "nombre", json!({})),
            p("ble:000000000001/motion", "nombre", json!({})),
            p("victron:smartshunt/soc_pct", "nombre", json!({"unite": "%", "source": {"serie": "venus_shunt_soc_percent"}})),
            p("ats:chint/mode", "enum", json!({"valeurs": [{"libelle": "manuel", "valeur": 0}, {"libelle": "automatique", "valeur": 1}]})),
            p("toshiba:Shorai-31/regle", "objet", json!({})),
        ]}));
        let v = |point: &str, valeur: Value, qualite: &str| json!({"point": point, "valeur": valeur, "ts": 1000, "disponible": true, "qualite": qualite});
        poser("valeurs", json!({"valeurs": [
            v("matter:2/on", json!(true), "mesuree"), v("matter:2/color_temp_k", json!(2702.7), "mesuree"), v("matter:2/color_x", json!(0.4), "mesuree"),
            v("ble:000000000001/motion", json!(1.0), "mesuree"), v("victron:smartshunt/soc_pct", json!(83.69999), "mesuree"),
            v("ats:chint/mode", Value::Null, "absente"), v("toshiba:Shorai-31/regle", json!({"suspended": null}), "mesuree"),
        ]}));
        let o = |id: &str, nom: &str, genre: &str| json!({"id": id, "nom": nom, "genre": genre, "protege": false});
        poser("objets", json!([
            o("matter:2", "Lampe du lit", "lampe"), o("matter:20", "Sonde", "lampe"), o("matter:8", "Frigo", "prise"), o("matter:16", "Présence du bain", "presence"),
            o("ble:000000000001", "XIAO-DOOR A6F1", "capteur"), o("toshiba:Shorai-31", "Shorai-31", "climat"), o("victron:smartshunt", "SmartShunt (batterie)", "batterie"),
            o("ats:chint", "Commutateur de sources (ATS)", "energie"), o("matter:40", "Un nouvel appareil au nom très long", "prise"), o("nouveau:1", "Inconnu", "autre"),
        ]));
        poser("lieux", json!({
            "etages": [{"id": "etage-3", "niveau": 3, "nom": "Étage 3"}],
            "zones": [{"id": "etage-3-chambre-1", "nom": "Chambre 1", "etage": "etage-3", "genre": "piece"}, {"id": "etage-3-salle-de-bain", "nom": "Salle de bain", "etage": "etage-3", "genre": "piece"},
                      {"id": "escalier-3", "nom": "Escalier 3", "genre": "exterieur"}],
            "affectations": {"matter:2": "etage-3-chambre-1", "matter:16": "etage-3-salle-de-bain", "matter:40": "etage-3-chambre-1"}}));
        poser("matter", json!({"nodes": [{"node_id": 2, "values": {"ct_min_mireds": 153, "ct_max_mireds": 454}}]}));
        a
    }
}
