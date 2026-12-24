//! Origine d'une requête HTTP faite à un service : page (en-tête `Referer`), adresse du
//! client et navigateur (`User-Agent`). Elle remplit le champ `par` d'un changement
//! (« page /dashboard/toshiba, 192.0.2.10, Firefox (Windows) »).

/// « page /dashboard/toshiba, 192.0.2.10, Firefox (Windows) » ; « API, … » sans page.
pub fn decrire(referer: Option<&str>, ip: Option<&str>, ua: Option<&str>) -> String {
    let mut morceaux = vec![match referer.map(chemin).filter(|p| !p.is_empty()) {
        Some(p) => format!("page {p}"),
        None => "API".to_string(),
    }];
    if let Some(ip) = ip {
        morceaux.push(ip.to_string());
    }
    if let Some(ua) = ua.map(str::trim).filter(|u| !u.is_empty()) {
        morceaux.push(navigateur(ua));
    }
    morceaux.join(", ")
}

/// Chemin d'une URL, avec le fragment d'une application à une page (`/#/automatismes`),
/// sans hôte ni requête.
fn chemin(url: &str) -> String {
    let reste = url.split_once("://").map_or(url, |(_, r)| r);
    let chemin = reste.find('/').map_or("/", |i| &reste[i..]);
    let (avant, fragment) = chemin.split_once('#').unwrap_or((chemin, ""));
    let mut c = avant.split('?').next().unwrap_or("/").to_string();
    let fragment = fragment.split('?').next().unwrap_or("");
    if fragment.starts_with('/') {
        c.push('#');
        c.push_str(fragment);
    }
    c.chars().take(120).collect()
}

/// Navigateur et système, d'après l'en-tête `User-Agent`.
pub fn navigateur(ua: &str) -> String {
    let nav = if ua.contains("Firefox/") {
        "Firefox"
    } else if ua.contains("Edg/") {
        "Edge"
    } else if ua.contains("OPR/") {
        "Opera"
    } else if ua.contains("Chrome/") {
        "Chrome"
    } else if ua.contains("Safari/") {
        "Safari"
    } else if ua.starts_with("curl/") {
        "curl"
    } else if ua.to_ascii_lowercase().contains("python") {
        "Python"
    } else {
        return ua.chars().take(40).collect();
    };
    let systeme = if ua.contains("Android") {
        "Android"
    } else if ua.contains("iPhone") || ua.contains("iPad") {
        "iOS"
    } else if ua.contains("Windows") {
        "Windows"
    } else if ua.contains("Mac OS X") {
        "macOS"
    } else if ua.contains("Linux") {
        "Linux"
    } else {
        ""
    };
    if systeme.is_empty() {
        nav.to_string()
    } else {
        format!("{nav} ({systeme})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origine_lisible() {
        let ua_firefox = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:146.0) Gecko/20100101 Firefox/146.0";
        let ua_android = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";
        assert_eq!(
            decrire(Some("http://192.0.2.1:8080/dashboard/toshiba?x=1#y"), Some("192.0.2.10"), Some(ua_firefox)),
            "page /dashboard/toshiba, 192.0.2.10, Firefox (Windows)"
        );
        assert_eq!(
            decrire(Some("http://192.0.2.1:8092/#/automatisme/bouilloire-arret?x=1"), None, None),
            "page /#/automatisme/bouilloire-arret"
        );
        assert_eq!(decrire(None, Some("192.0.2.11"), Some(ua_android)), "API, 192.0.2.11, Chrome (Android)");
        assert_eq!(decrire(None, None, Some("curl/8.5.0")), "API, curl");
        assert_eq!(decrire(None, None, None), "API");
    }
}
