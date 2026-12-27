//! Ce que les relevés ne datent pas : dernier changement d'un point à deux états, début d'une absence.

use std::collections::HashMap;

use serde_json::Value;

use super::{points, texte};

#[derive(Default, Clone)]
pub struct Memoire {
    changements: HashMap<String, (Value, i64)>,
    absences: HashMap<String, i64>,
}

/// Objets déjà vus dont aucun point n'est joignable, avec l'heure de leur dernier message.
pub fn absents(valeurs: &[Value]) -> HashMap<&str, i64> {
    let mut l: HashMap<&str, (i64, bool)> = HashMap::new();
    for v in valeurs {
        if let (Some((objet, _)), Some(ts)) = (texte(v, "point").split_once('/'), v["ts"].as_i64()) {
            let o = l.entry(objet).or_insert((ts, false));
            *o = (o.0.max(ts), o.1 || v["disponible"] != false);
        }
    }
    l.into_iter().filter(|(_, o)| !o.1).map(|(k, o)| (k, o.0)).collect()
}

impl Memoire {
    pub fn noter(&mut self, valeurs: &[Value], maintenant: i64) {
        let premier = self.changements.is_empty();
        for v in valeurs {
            let point = texte(v, "point");
            let (Some(ts), Some((_, cle))) = (v["ts"].as_i64(), point.split_once('/')) else { continue };
            if (v["valeur"].is_boolean() || points::a_deux_etats(cle)) && self.changements.get(point).is_none_or(|(x, _)| *x != v["valeur"]) {
                self.changements.insert(point.into(), (v["valeur"].clone(), ts));
            }
        }
        let vus = absents(valeurs);
        self.absences.retain(|k, _| vus.contains_key(k.as_str()));
        for (objet, dernier) in vus {
            // Au démarrage, l'absence a pu commencer bien avant : dernier message reçu.
            self.absences.entry(objet.into()).or_insert(if premier { dernier } else { maintenant });
        }
    }
    /// Instant où ce point a pris sa valeur présente ; connu depuis le démarrage du service.
    pub fn change(&self, point: &str) -> Option<i64> {
        self.changements.get(point).map(|x| x.1)
    }
    pub fn absent_depuis(&self, objet: &str) -> Option<i64> {
        self.absences.get(objet).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn changements_et_absences() {
        let v = |valeur: bool, ts: i64, disponible: bool| [json!({"point": "matter:12/occupied", "valeur": valeur, "ts": ts, "disponible": disponible}), json!({"point": "matter:19/on", "valeur": null, "ts": null, "disponible": null})];
        let mut m = Memoire::default();
        m.noter(&v(true, 10, true), 11);
        m.noter(&v(false, 20, true), 21);
        m.noter(&v(false, 30, true), 31);
        assert_eq!((m.change("matter:12/occupied"), m.absent_depuis("matter:12")), (Some(20), None), "un message sans changement ne compte pas");
        m.noter(&v(false, 30, false), 90);
        m.noter(&v(false, 30, false), 95);
        assert_eq!((m.absent_depuis("matter:12"), m.absent_depuis("matter:19")), (Some(90), None), "jamais vu : pas une absence");
        let mut neuf = Memoire::default();
        neuf.noter(&v(false, 30, false), 95);
        assert_eq!(neuf.absent_depuis("matter:12"), Some(30), "au démarrage : dernier message reçu");
    }
}
