//! Pages autorisées à appeler une API du Pi5 depuis un navigateur.

/// Vrai pour une page de la même machine, quel que soit le port : `Origin: http://pi5:8092`, `Host: pi5:8080`. La page
/// d'un autre site, ouverte depuis la maison, ne peut ni lire ni commander.
#[must_use]
pub fn meme_machine(origine: Option<&str>, hote: Option<&str>) -> bool {
    let nom = |t: &str| t.rsplit_once(':').filter(|(h, p)| !h.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).map_or(t, |(h, _)| h).to_ascii_lowercase();
    let origine = origine.and_then(|o| o.split_once("://")).map(|(_, h)| nom(h));
    origine.is_some() && origine == hote.map(nom)
}

#[cfg(test)]
mod tests {
    use super::meme_machine;

    #[test]
    fn un_autre_site_est_refuse() {
        for (origine, hote, voulu) in [
            ("http://192.0.2.1:8092", "192.0.2.1:8080", true),
            ("http://pi5.local", "PI5.local:8080", true),
            ("http://[fd00::1]:3000", "[fd00::1]:8080", true),
            ("https://exemple.org", "192.0.2.1:8080", false),
            ("http://192.0.2.1.exemple.org", "192.0.2.1:8080", false),
            ("null", "192.0.2.1:8080", false),
        ] {
            assert_eq!(meme_machine(Some(origine), Some(hote)), voulu, "{origine} → {hote}");
        }
        assert!(!meme_machine(None, Some("pi5")) && !meme_machine(Some("http://pi5"), None));
    }
}
