//! Interface commune (phase 7) : jetons de conception et barre de navigation, servis tels
//! quels par daly-bms-server et home-rules sous [`CHEMIN_JETONS`] et [`CHEMIN_BARRE`].
//!
//! La barre suit les niveaux ISA-101 (vue d'ensemble, fonction ou zone, appareil,
//! diagnostic) et relie les pages des deux services (ports 8080 et 8092 du même hôte).
//! Les jetons réservent la couleur aux écarts : priorités d'alarme, qualité dégradée.

pub const CHEMIN_JETONS: &str = "/socle/design-tokens.css";
pub const CHEMIN_BARRE: &str = "/socle/barre.js";

/// Jetons de conception (variables CSS `--s-…`), thèmes clair et sombre.
pub const JETONS_CSS: &str = include_str!("../interface/design-tokens.css");

/// Barre de navigation commune (script autonome, sans dépendance).
pub const BARRE_JS: &str = include_str!("../interface/barre.js");

/// Balises à placer dans le `<head>` d'une page pour afficher la barre.
pub const BALISES_HEAD: &str =
    "<link rel=\"stylesheet\" href=\"/socle/design-tokens.css\">\n<script src=\"/socle/barre.js\" defer></script>";

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque page de la barre, par service.
    fn pages() -> Vec<(String, String)> {
        let mut v = Vec::new();
        for l in BARRE_JS.lines().filter(|l| l.contains("pages:") || l.trim().starts_with("['")) {
            for (service, marque) in [("daly", "DALY + '"), ("home-rules", "HR + '")] {
                for (i, _) in l.match_indices(marque) {
                    let reste = &l[i + marque.len()..];
                    let fin = reste.find('\'').expect("adresse fermée");
                    v.push((service.to_string(), reste[..fin].to_string()));
                }
            }
        }
        v
    }

    #[test]
    fn barre_relie_les_deux_services() {
        let p = pages();
        assert_eq!(p.len(), 19, "{p:?}");
        let daly: Vec<&str> = p.iter().filter(|(s, _)| s == "daly").map(|(_, c)| c.as_str()).collect();
        let hr: Vec<&str> = p.iter().filter(|(s, _)| s == "home-rules").map(|(_, c)| c.as_str()).collect();
        for c in ["/dashboard", "/dashboard/visualization", "/dashboard/alerts", "/dashboard/toshiba", "/dashboard/logs"] {
            assert!(daly.contains(&c), "{c} absent : {daly:?}");
        }
        for c in ["/#/automatismes", "/#/appareils", "/#/journal", "/#/energie", "/#/changements"] {
            assert!(hr.contains(&c), "{c} absent : {hr:?}");
        }
        // Aucune adresse écrite en dur : l'hôte vient de la page.
        assert!(!BARRE_JS.contains("192.168.") && !BARRE_JS.contains("http://") && !BARRE_JS.contains("https://"));
    }

    #[test]
    fn niveaux_isa_101_et_jetons() {
        for n in ["niveau: 1", "niveau: 2", "niveau: 4", "niveau: 3"] {
            assert!(BARRE_JS.contains(n), "{n}");
        }
        for v in ["--s-alarme-critique", "--s-alarme-haute", "--s-alarme-moyenne", "--s-alarme-basse", "--s-qualite-perimee", "--s-barre-fond"] {
            assert!(JETONS_CSS.contains(v), "{v}");
        }
        assert!(BALISES_HEAD.contains(CHEMIN_JETONS) && BALISES_HEAD.contains(CHEMIN_BARRE));
    }
}
