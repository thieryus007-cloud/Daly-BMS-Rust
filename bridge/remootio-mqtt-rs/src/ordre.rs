//! Ce qu'un message MQTT demande au boîtier, et s'il est encore temps d'obéir.
//!
//! Une impulsion ouvre une porte : un ordre qui n'est pas de l'instant ne part jamais.
//! - message **retenu** par le serveur : toujours ignoré (il reviendrait à chaque connexion) ;
//! - ordre daté `{"action":"trigger","ts":<secondes Unix>}` : `VALIDITE` au plus, dans un sens comme dans l'autre ;
//! - ordre en un mot (`trigger`, `true`…) : accepté s'il vient d'être publié, sauf `[mqtt] ordre_date = true`.

use std::time::Duration;

use crate::device::Command;

/// Âge maximal d'un ordre, de sa publication à son envoi au boîtier.
pub const VALIDITE: Duration = Duration::from_secs(10);

/// Les capabilities booléennes de Homey (onoff/button via MQTT Hub) publient "true"/"on"/"1" en plus
/// (voire à la place) du "trigger" attendu — accepté comme synonyme. Le "false"/"off"/"0" du relâchement
/// est un non-événement volontairement ignoré : le déclencher aussi doublerait l'impulsion physique à
/// chaque pression (validé 2026-07-15 avec Homey).
const FRONT_MONTANT: [&str; 4] = ["trigger", "true", "on", "1"];
const FRONT_DESCENDANT: [&str; 3] = ["false", "off", "0"];

#[derive(Debug, PartialEq, Eq)]
pub enum Lecture {
    Ordre(Command),
    /// Relâchement d'un bouton, message vide qui efface un message retenu : rien à dire.
    Rien,
    Refus(String),
}

/// Lit un message reçu sur `…/set` (`secondaire` : `…/secondary/set`). `maintenant` : secondes Unix.
pub fn lire(
    message: &str,
    retenu: bool,
    secondaire: bool,
    ordre_date: bool,
    maintenant: u64,
) -> Lecture {
    let texte = message.trim();
    if texte.is_empty() {
        return Lecture::Rien;
    }
    if retenu {
        return Lecture::Refus(
            "message retenu par le serveur : ce n'est pas un ordre de l'instant".into(),
        );
    }
    let action = if texte.starts_with('{') {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(texte) else {
            return Lecture::Refus("ordre illisible".into());
        };
        let (Some(action), Some(ts)) = (v["action"].as_str(), v["ts"].as_u64()) else {
            return Lecture::Refus("ordre sans « action » ou sans « ts » (secondes Unix)".into());
        };
        let ecart = maintenant.abs_diff(ts);
        if ecart > VALIDITE.as_secs() {
            return Lecture::Refus(format!("ordre écarté de {ecart} s de l'heure du pont"));
        }
        action.trim().to_lowercase()
    } else if ordre_date {
        return Lecture::Refus("ordre sans date (`[mqtt] ordre_date = true`)".into());
    } else {
        texte.to_lowercase()
    };
    match action.as_str() {
        a if FRONT_DESCENDANT.contains(&a) => Lecture::Rien,
        a if FRONT_MONTANT.contains(&a) => Lecture::Ordre(if secondaire {
            Command::TriggerSecondary
        } else {
            Command::Trigger
        }),
        "open" if !secondaire => Lecture::Ordre(Command::Open),
        "close" if !secondaire => Lecture::Ordre(Command::Close),
        "query" if !secondaire => Lecture::Ordre(Command::Query),
        autre => Lecture::Refus(format!("action inconnue '{autre}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000;
    fn refuse(l: Lecture) -> bool {
        matches!(l, Lecture::Refus(_))
    }

    #[test]
    fn un_message_retenu_n_ouvre_jamais() {
        for m in ["true", "trigger", "on", "1", "open", "close"] {
            assert!(refuse(lire(m, true, false, false, T)), "{m}");
            assert!(refuse(lire(m, true, true, false, T)), "{m} (sortie 2)");
        }
        // Même daté de l'instant.
        let m = format!(r#"{{"action":"trigger","ts":{T}}}"#);
        assert!(refuse(lire(&m, true, false, false, T)));
    }

    #[test]
    fn effacer_un_message_retenu_ne_fait_rien() {
        assert_eq!(lire("", false, false, false, T), Lecture::Rien);
        assert_eq!(lire("", true, true, false, T), Lecture::Rien);
    }

    #[test]
    fn un_ordre_date_vaut_dix_secondes() {
        let m = |ts: u64| format!(r#"{{"action":"trigger","ts":{ts}}}"#);
        for ts in [T, T - 10, T + 10] {
            assert_eq!(
                lire(&m(ts), false, false, true, T),
                Lecture::Ordre(Command::Trigger)
            );
        }
        for ts in [T - 11, T + 11, T - 86_400, 0] {
            assert!(refuse(lire(&m(ts), false, false, true, T)), "{ts}");
        }
        for m in [
            r#"{"action":"trigger"}"#,
            r#"{"ts":1800000000}"#,
            r#"{"action":"trigger","ts":"1800000000"}"#,
            "{trigger",
        ] {
            assert!(refuse(lire(m, false, false, false, T)), "{m}");
        }
    }

    #[test]
    fn les_mots_simples_restent_compris_sauf_reglage() {
        for m in ["trigger", " TRUE ", "on", "1"] {
            assert_eq!(
                lire(m, false, false, false, T),
                Lecture::Ordre(Command::Trigger),
                "{m}"
            );
            assert_eq!(
                lire(m, false, true, false, T),
                Lecture::Ordre(Command::TriggerSecondary),
                "{m}"
            );
            assert!(refuse(lire(m, false, false, true, T)), "{m} sans date");
        }
        for (m, c) in [
            ("open", Command::Open),
            ("close", Command::Close),
            ("query", Command::Query),
        ] {
            assert_eq!(lire(m, false, false, false, T), Lecture::Ordre(c));
            assert!(
                refuse(lire(m, false, true, false, T)),
                "{m} sur la sortie 2"
            );
        }
        for m in ["false", "off", "0"] {
            assert_eq!(lire(m, false, false, false, T), Lecture::Rien);
        }
        assert!(refuse(lire("ouvre", false, false, false, T)));
    }
}
