//! Interface commune (phase 7) : jetons de conception, thème, icônes et menu, servis tels quels
//! par daly-bms-server et home-rules sous `/socle/…` ([`RESSOURCES`]). Une page les charge par
//! [`BALISES_HEAD`].
//!
//! Le menu est celui de l'application de la maison (port 8100) : ses écrans à gauche, les pages
//! des deux services (ports 8080 et 8092 du même hôte) en onglets, par groupe. Les jetons
//! réservent la couleur aux écarts : priorités d'alarme, qualité dégradée.

/// Un fichier de l'interface commune, prêt à servir.
pub struct Ressource {
    pub chemin: &'static str,
    pub genre: &'static str,
    /// Relu à chaque version du service, sauf la police, qui ne change pas.
    pub cache: &'static str,
    pub corps: &'static [u8],
}

pub const CHEMIN_JETONS: &str = "/socle/design-tokens.css";
pub const CHEMIN_POLICE: &str = "/socle/inter.woff2";

/// Police Inter 5.3.2, sous-ensemble latin variable (graisses 100 à 900), SIL Open Font
/// License 1.1 (`interface/Inter-OFL.txt`), servie sans accès à Internet.
pub const POLICE_WOFF2: &[u8] = include_bytes!("../interface/inter-latin.woff2");

/// Jetons de conception (variables CSS `--s-…`), thèmes clair et sombre.
pub const JETONS_CSS: &str = include_str!("../interface/design-tokens.css");

const THEME_JS: &str = include_str!("../interface/theme.js");
const BARRE_JS: &str = include_str!("../interface/barre.js");
const BARRE_CSS: &str = include_str!("../interface/barre.css");
/// Icônes Lucide 1.96, licence ISC (`interface/Lucide-ISC.txt`), une par `<symbol>`.
const ICONES_SVG: &str = include_str!("../interface/icones.svg");

const fn relu(chemin: &'static str, genre: &'static str, corps: &'static str) -> Ressource {
    Ressource { chemin, genre, cache: "no-cache", corps: corps.as_bytes() }
}

pub const RESSOURCES: &[Ressource] = &[
    relu(CHEMIN_JETONS, "text/css; charset=utf-8", JETONS_CSS),
    relu("/socle/barre.css", "text/css; charset=utf-8", BARRE_CSS),
    relu("/socle/theme.js", "text/javascript; charset=utf-8", THEME_JS),
    relu("/socle/barre.js", "text/javascript; charset=utf-8", BARRE_JS),
    relu("/socle/icones.svg", "image/svg+xml", ICONES_SVG),
    Ressource { chemin: CHEMIN_POLICE, genre: "font/woff2", cache: "public, max-age=86400", corps: POLICE_WOFF2 },
];

/// Balises à placer dans le `<head>` d'une page : thème posé avant l'affichage, menu ensuite.
pub const BALISES_HEAD: &str = concat!(
    "<link rel=\"stylesheet\" href=\"/socle/design-tokens.css\">\n",
    "<link rel=\"stylesheet\" href=\"/socle/barre.css\">\n",
    "<script src=\"/socle/theme.js\"></script>\n",
    "<script src=\"/socle/barre.js\" defer></script>",
);

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque page de la barre, par service.
    fn pages() -> Vec<(String, String)> {
        let mut v = Vec::new();
        for l in BARRE_JS.lines().filter(|l| l.contains("pages:") || l.trim().starts_with("['") || l.trim().starts_with("[\"")) {
            for (service, marque) in [("daly", "DALY + '"), ("home-rules", "HR + '"), ("maison", "MAISON + '")] {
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
        assert_eq!(p.len(), 22, "{p:?}");
        let daly: Vec<&str> = p.iter().filter(|(s, _)| s == "daly").map(|(_, c)| c.as_str()).collect();
        let hr: Vec<&str> = p.iter().filter(|(s, _)| s == "home-rules").map(|(_, c)| c.as_str()).collect();
        for c in [
            "/dashboard/visualization",
            "/dashboard/alerts",
            "/dashboard/alerts#indicateurs",
            "/dashboard/toshiba",
            "/dashboard/logs",
        ] {
            assert!(daly.contains(&c), "{c} absent : {daly:?}");
        }
        for c in ["/#/automatismes", "/#/appareils", "/#/journal", "/#/energie", "/#/changements", "/musique/"] {
            assert!(hr.contains(&c), "{c} absent : {hr:?}");
        }
        // Écrans de l'application : leurs anciennes pages n'existent plus.
        let maison: Vec<&str> = p.iter().filter(|(s, _)| s == "maison").map(|(_, c)| c.as_str()).collect();
        assert_eq!(maison, ["/energie/batteries", "/energie/usages", "/alarmes"]);
        assert!(!daly.iter().any(|c| *c == "/dashboard" || c.contains("tasmota") || c.contains("et112") || c.contains("#encours")));
        // Aucune adresse écrite en dur : l'hôte vient de la page (l'espace de noms SVG n'en est pas une).
        let sans_svg = BARRE_JS.replace("http://www.w3.org/2000/svg", "");
        assert!(!sans_svg.contains("192.168.") && !sans_svg.contains("http://") && !sans_svg.contains("https://"));
    }

    #[test]
    fn niveaux_isa_101_et_jetons() {
        for n in ["niveau: 2", "niveau: 4", "niveau: 3"] {
            assert!(BARRE_JS.contains(n), "{n}");
        }
        for v in ["--s-alarme-critique", "--s-alarme-haute", "--s-alarme-moyenne", "--s-alarme-basse", "--s-qualite-perimee", "--s-marche-fond", "--s-fond-bon"] {
            // Une valeur pour le thème clair, une pour le sombre (la qualité garde la sienne).
            assert!(JETONS_CSS.matches(&format!("{v}:")).count() == 2, "{v}");
        }
    }

    #[test]
    fn balises_et_ressources() {
        for r in RESSOURCES {
            assert!(!r.corps.is_empty() && r.chemin.starts_with("/socle/"), "{}", r.chemin);
            // La police est chargée par les jetons, les icônes par le menu et les pages.
            assert!(BALISES_HEAD.contains(r.chemin) || r.chemin == CHEMIN_POLICE || r.chemin == "/socle/icones.svg", "{}", r.chemin);
        }
        assert_eq!(&POLICE_WOFF2[..4], b"wOF2");
        assert!(JETONS_CSS.contains(CHEMIN_POLICE) && JETONS_CSS.contains("--s-police: \"Socle Inter\""));
        assert!(BARRE_CSS.contains("var(--s-police"));
    }

    /// Chaque icône nommée par le menu existe.
    #[test]
    fn icones_du_menu() {
        let nommees: Vec<&str> = BARRE_JS
            .lines()
            .filter(|l| l.trim().starts_with("['") || l.trim().starts_with("[\""))
            .filter_map(|l| {
                let champs: Vec<&str> = l.split(", ").collect();
                champs.get(2).map(|c| c.trim_matches(|x| "'],".contains(x)))
            })
            .collect();
        assert!(nommees.len() > 30, "{nommees:?}");
        for n in nommees {
            assert!(ICONES_SVG.contains(&format!("id=\"{n}\"")), "{n}");
        }
    }
}
