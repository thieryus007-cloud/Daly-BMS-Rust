//! Mode de la maison : présent, absent, nuit ou vacances. Un seul document retenu le dit, écrit par ce service ;
//! les pages, les automatismes et l'application Maison d'Apple (donc Siri) le demandent.
//!
//! `santuario/maison/mode` (retenu) : `{"mode": "absent", "present": false, "absent": true, …, "depuis_ts", "par"}` ;
//! un booléen par mode, pour les interrupteurs de la passerelle HomeKit.
//! `santuario/maison/mode/demande/<mode>` : `ON` prend ce mode, `OFF` le quitte (retour à « présent »).

use serde_json::{json, Map, Value};

use crate::objets::Objet;

pub const OBJET: &str = "maison:mode";
pub const SUJET: &str = "santuario/maison/mode";
pub const PRESENT: &str = "present";
pub const MODES: [&str; 4] = [PRESENT, "absent", "nuit", "vacances"];

/// Le mode, s'il existe.
pub fn connu(mode: &str) -> Option<&'static str> {
    MODES.into_iter().find(|m| *m == mode)
}

/// Document retenu. `par` : qui l'a demandé.
pub fn document(mode: &str, par: &str, maintenant_s: i64) -> Value {
    let mut d: Map<String, Value> = MODES.iter().map(|m| (m.to_string(), json!(*m == mode))).collect();
    d.insert("mode".into(), json!(mode));
    d.insert("depuis_ts".into(), json!(maintenant_s));
    d.insert("par".into(), json!(par));
    Value::Object(d)
}

/// Interrupteur HomeKit : mode à prendre, ou rien s'il n'y a rien à changer. Éteindre un mode qui n'est pas celui en
/// cours est sans effet : HomeKit éteint ainsi l'ancien interrupteur quand un autre vient d'être allumé.
pub fn demande(mode: &str, charge: &[u8], actuel: Option<&str>) -> Option<&'static str> {
    let mode = connu(mode)?;
    let voulu = match String::from_utf8_lossy(charge).trim().to_ascii_uppercase().as_str() {
        "ON" => mode,
        "OFF" if actuel == Some(mode) => PRESENT,
        _ => return None,
    };
    (actuel != Some(voulu)).then_some(voulu)
}

/// Document reçu, en objet du catalogue. `None` : vide, illisible, ou mode inconnu.
pub fn objet(charge: &[u8], maintenant_s: i64) -> Option<Objet> {
    let v: Value = serde_json::from_slice(charge).ok()?;
    let mode = connu(v.get("mode")?.as_str()?)?;
    let depuis = v.get("depuis_ts").and_then(Value::as_i64).unwrap_or(maintenant_s);
    let mut valeurs = Map::new();
    valeurs.insert("mode".into(), json!(mode));
    valeurs.insert("depuis_ts".into(), json!(depuis));
    valeurs.insert("par".into(), v.get("par").cloned().unwrap_or(Value::Null));
    // `occupee` : quelqu'un est attendu dans la maison.
    valeurs.insert("occupee".into(), json!(matches!(mode, PRESENT | "nuit")));
    Some(Objet {
        id: OBJET.into(),
        nom: "Mode de la maison".into(),
        genre: "mode".into(),
        genres: vec!["mode".into()],
        source: "maison",
        disponible: true,
        valeurs,
        maj_s: depuis,
        vendor_id: None,
        product_id: None,
        autorise: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupteurs() {
        assert_eq!(demande("absent", b"ON", Some(PRESENT)), Some("absent"));
        assert_eq!(demande("absent", b"on", None), Some("absent"), "premier choix, rien de retenu");
        assert_eq!(demande("absent", b"ON", Some("absent")), None, "déjà pris");
        assert_eq!(demande("absent", b"OFF", Some("absent")), Some(PRESENT));
        assert_eq!(demande("absent", b"OFF", Some("vacances")), None, "l'ancien interrupteur s'éteint seul");
        assert_eq!((demande("fete", b"ON", None), demande("nuit", b"?", None)), (None, None));
    }

    #[test]
    fn aller_retour() {
        let d = document("vacances", "application", 1_800_000_000);
        assert_eq!((&d["vacances"], &d["absent"], &d["present"]), (&json!(true), &json!(false), &json!(false)));
        let o = objet(d.to_string().as_bytes(), 1_800_000_100).unwrap();
        assert_eq!((o.id.as_str(), o.maj_s, &o.valeurs["mode"], &o.valeurs["occupee"]), (OBJET, 1_800_000_000, &json!("vacances"), &json!(false)));
        assert_eq!(objet(document("nuit", "x", 1).to_string().as_bytes(), 2).unwrap().valeurs["occupee"], json!(true));
        assert!(objet(b"", 0).is_none() && objet(br#"{"mode":"fete"}"#, 0).is_none() && objet(b"absent", 0).is_none());
    }
}
