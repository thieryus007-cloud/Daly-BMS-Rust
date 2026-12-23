//! Formes des identifiants.
//!
//! - objet : `famille:nom` (`matter:2`, `victron:smartshunt`, `toshiba:Shorai-31`,
//!   `lg:chauffe-eau`) ; famille en minuscules, nom en lettres, chiffres et `:_.-` (règle de
//!   l'appareil du bloc `Decision` de home-rules) ;
//! - point : `objet/cle` (`victron:smartshunt/soc_pct`) ; la clé est celle de la passerelle,
//!   sans traduction, et peut désigner une partie d'un objet JSON (`regle/text`) ;
//! - lieu : identifiant de `lieux.json` (`etage-3-chambre-1`) ;
//! - trace : 6 à 80 caractères parmi lettres, chiffres et `:_.-`.

/// Identifiant d'objet du catalogue.
pub fn objet_valide(s: &str) -> bool {
    let Some((famille, nom)) = s.split_once(':') else { return false };
    let famille_ok = !famille.is_empty()
        && famille.len() <= 32
        && famille.starts_with(|c: char| c.is_ascii_lowercase())
        && famille.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    let nom_ok = !nom.is_empty()
        && nom.len() <= 96
        && nom.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '-'));
    famille_ok && nom_ok
}

/// Clé d'une valeur : segments `[A-Za-z0-9_]` séparés par `/`.
pub fn cle_valide(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.split('/').all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// Sépare un identifiant de point en objet et clé (au premier `/`).
pub fn decouper_point(id: &str) -> Option<(&str, &str)> {
    let (objet, cle) = id.split_once('/')?;
    (objet_valide(objet) && cle_valide(cle)).then_some((objet, cle))
}

/// Identifiant de point.
pub fn point_valide(id: &str) -> bool {
    decouper_point(id).is_some()
}

/// Identifiant de lieu (`lieux.json`).
pub fn lieu_valide(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Identifiant de trace.
pub fn trace_valide(s: &str) -> bool {
    (6..=80).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '-'))
}

/// Identifiant d'événement : 1 à 128 caractères ASCII visibles, sans espace.
pub fn evenement_valide(s: &str) -> bool {
    (1..=128).contains(&s.len()) && s.chars().all(|c| c.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objets_du_catalogue() {
        for ok in ["matter:2", "victron:smartshunt", "toshiba:Shorai-31", "lg:chauffe-eau", "capteur:irradiance", "toshiba:budget", "ble:a1b2c3"] {
            assert!(objet_valide(ok), "{ok}");
        }
        for ko in ["matter", ":2", "Matter:2", "matter:", "matter:2/on", "matter:deux espaces"] {
            assert!(!objet_valide(ko), "{ko}");
        }
    }

    #[test]
    fn points() {
        assert_eq!(decouper_point("victron:smartshunt/soc_pct"), Some(("victron:smartshunt", "soc_pct")));
        assert_eq!(decouper_point("toshiba:Shorai-31/regle/text"), Some(("toshiba:Shorai-31", "regle/text")));
        assert!(!point_valide("victron:smartshunt"));
        assert!(!point_valide("victron:smartshunt/"));
        assert!(!point_valide("victron:smartshunt/soc pct"));
        assert!(!point_valide("victron:smartshunt//soc"));
    }

    #[test]
    fn lieux_et_traces() {
        assert!(lieu_valide("etage-3-chambre-1"));
        assert!(!lieu_valide("Etage 3"));
        assert!(trace_valide("em-1798045560000-1"));
        assert!(!trace_valide("court"));
        assert!(!trace_valide("avec espace 123"));
    }
}
