//! Enceinte Sonos : appels UPnP et lecture de la file (`ContentDirectory/Browse`, `Q:0`). Une
//! liste YouTube Music lancée dans l'application Sonos y est dépliée, avec l'adresse de chaque
//! titre dans le service intégré (voie A du plan). Les commandes sont dans `lecteur`.

use std::time::Duration;

use roxmltree::Document;

/// Service « YouTube Music » dans l'enceinte.
const SID_YOUTUBE: &str = "284";
/// Son « type » dans les descripteurs de compte : 284 × 256 + 7.
const TYPE_YOUTUBE: u32 = 72_711;
const PAGE: usize = 100;
const MAX: usize = 20_000;

#[derive(Debug, Clone, PartialEq)]
pub struct TitreService {
    /// Identifiant du titre dans le service (opaque, différent de celui de YouTube).
    pub id: String,
    pub adresse: String,
    pub titre: String,
    pub artiste: Option<String>,
    pub album: Option<String>,
    pub duree_ms: i64,
}

/// Élément de la file, quelle que soit sa source.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub adresse: String,
    pub titre: String,
    pub artiste: Option<String>,
    pub album: Option<String>,
    pub duree_ms: i64,
}

#[derive(Debug, Default)]
pub struct Page {
    pub elements: Vec<Element>,
    /// Éléments annoncés dans la page.
    pub lus: usize,
    pub total: usize,
}

pub fn duree_ms(t: &str) -> Option<i64> {
    let mut s = 0.0;
    for x in t.split(':') {
        s = s * 60.0 + x.parse::<f64>().ok()?;
    }
    Some((s * 1000.0) as i64)
}

/// Identifiant d'une adresse `x-sonosapi-hls-static:<id>?sid=284&flags=8&sn=3`.
pub fn id_youtube(adresse: &str) -> Option<String> {
    let (chemin, params) = adresse.split_once('?')?;
    params.split('&').any(|p| p.strip_prefix("sid=") == Some(SID_YOUTUBE)).then_some(())?;
    let id = chemin.split_once(':')?.1;
    (!id.is_empty()).then(|| id.to_string())
}

fn texte(n: roxmltree::Node, nom: &str) -> Option<String> {
    let t = n.children().find(|c| c.tag_name().name() == nom)?.text()?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

pub fn lire_page(xml: &str) -> anyhow::Result<Page> {
    let doc = Document::parse(xml)?;
    let champ = |nom: &str| {
        doc.descendants()
            .find(|n| n.tag_name().name() == nom)
            .and_then(|n| n.text())
            .ok_or_else(|| anyhow::anyhow!("réponse sans {nom}"))
    };
    let mut page = Page { total: champ("TotalMatches")?.parse()?, lus: champ("NumberReturned")?.parse()?, elements: vec![] };
    let didl = Document::parse(champ("Result")?)?;
    for n in didl.descendants().filter(|n| n.tag_name().name() == "item") {
        let Some(res) = n.children().find(|c| c.tag_name().name() == "res") else { continue };
        let adresse = res.text().unwrap_or_default();
        page.elements.push(Element {
            adresse: adresse.to_string(),
            titre: texte(n, "title").unwrap_or_default(),
            artiste: texte(n, "creator"),
            album: texte(n, "album"),
            duree_ms: res.attribute("duration").and_then(duree_ms).unwrap_or(0),
        });
    }
    Ok(page)
}

pub fn client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder().timeout(Duration::from_secs(10)).no_proxy().build()?)
}

pub fn echapper(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Appel d'une action UPnP ; renvoie le XML de la réponse.
pub async fn appeler(
    client: &reqwest::Client, hote: &str, chemin: &str, service: &str, action: &str, args: &[(&str, &str)],
) -> anyhow::Result<String> {
    let urn = format!("urn:schemas-upnp-org:service:{service}:1");
    let a: String = args.iter().map(|(k, v)| format!("<{k}>{}</{k}>", echapper(v))).collect();
    let corps = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{urn}\">{a}\
         </u:{action}></s:Body></s:Envelope>"
    );
    let r = client
        .post(format!("http://{hote}:1400{chemin}"))
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", format!("\"{urn}#{action}\""))
        .body(corps)
        .send()
        .await?;
    let (code, texte) = (r.status(), r.text().await?);
    if !code.is_success() {
        let upnp = valeur(&texte, "errorCode").unwrap_or_else(|| "?".into());
        anyhow::bail!("{action} refusée par l'enceinte (HTTP {}, UPnP {upnp})", code.as_u16());
    }
    Ok(texte)
}

/// Texte du premier élément de ce nom.
pub fn valeur(xml: &str, nom: &str) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    let n = doc.descendants().find(|n| n.tag_name().name() == nom)?;
    Some(n.text().unwrap_or_default().to_string())
}

async fn demander(client: &reqwest::Client, hote: &str, objet: &str, debut: usize) -> anyhow::Result<Page> {
    let (debut, page) = (debut.to_string(), PAGE.to_string());
    let args = [
        ("ObjectID", objet), ("BrowseFlag", "BrowseDirectChildren"), ("Filter", "*"), ("StartingIndex", &debut),
        ("RequestedCount", &page), ("SortCriteria", ""),
    ];
    lire_page(&appeler(client, hote, "/MediaServer/ContentDirectory/Control", "ContentDirectory", "Browse", &args).await?)
}

/// Descripteur du compte YouTube Music de l'enceinte, lu dans un de ses favoris. Il contient un
/// identifiant personnel : jamais journalisé ni gardé en base.
pub async fn compte_youtube(client: &reqwest::Client, hote: &str) -> anyhow::Result<Option<String>> {
    let args = [
        ("ObjectID", "FV:2"), ("BrowseFlag", "BrowseDirectChildren"), ("Filter", "*"), ("StartingIndex", "0"),
        ("RequestedCount", "200"), ("SortCriteria", ""),
    ];
    let x = appeler(client, hote, "/MediaServer/ContentDirectory/Control", "ContentDirectory", "Browse", &args).await?;
    Ok(valeur(&x, "Result").as_deref().and_then(lire_compte))
}

fn lire_compte(favoris: &str) -> Option<String> {
    let doc = Document::parse(favoris).ok()?;
    let mut md = doc.descendants().filter(|n| n.tag_name().name() == "resMD").filter_map(|n| n.text());
    md.find_map(|m| valeur(m, "desc").filter(|d| d.starts_with(&format!("SA_RINCON{TYPE_YOUTUBE}_"))))
}

/// Titres YouTube Music parmi les éléments, dans l'ordre.
pub fn titres_youtube(elements: Vec<Element>) -> Vec<TitreService> {
    let un = |e: Element| {
        let id = id_youtube(&e.adresse).filter(|_| !e.titre.is_empty())?;
        Some(TitreService { id, adresse: e.adresse, titre: e.titre, artiste: e.artiste, album: e.album, duree_ms: e.duree_ms })
    };
    elements.into_iter().filter_map(un).collect()
}

/// Élément de la file à cet indice (à partir de 0).
pub async fn element(client: &reqwest::Client, hote: &str, i: usize) -> anyhow::Result<Option<Element>> {
    Ok(demander(client, hote, "Q:0", i).await?.elements.into_iter().next())
}

/// Toute la file, dans l'ordre.
pub async fn file(client: &reqwest::Client, hote: &str) -> anyhow::Result<Vec<Element>> {
    let (mut elements, mut debut) = (Vec::new(), 0);
    loop {
        let p = demander(client, hote, "Q:0", debut).await?;
        elements.extend(p.elements);
        debut += p.lus;
        if p.lus == 0 || debut >= p.total || debut >= MAX {
            anyhow::ensure!(debut >= p.total, "file lue en partie : {debut} sur {}", p.total);
            return Ok(elements);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIDL: &str = r#"<DIDL-Lite xmlns:dc="d" xmlns:upnp="u"><item id="Q:0/1"><res duration="2:04:18">x-sonosapi-hls-static:AbC_1?sid=284&amp;flags=8&amp;sn=3</res><dc:title>A &amp; B</dc:title><dc:creator>X</dc:creator></item><item id="Q:0/2"><res duration="0:03:00">x-file-cifs://hote/a.mp3</res><dc:title>local</dc:title></item></DIDL-Lite>"#;

    #[test]
    fn page_de_file() {
        let echappe = DIDL.replace('&', "&amp;").replace('<', "&lt;");
        let xml = format!("<r><Result>{echappe}</Result><NumberReturned>2</NumberReturned><TotalMatches>5</TotalMatches></r>");
        let p = lire_page(&xml).unwrap();
        assert_eq!((p.lus, p.total, p.elements.len()), (2, 5, 2));
        let y = titres_youtube(p.elements);
        assert_eq!(y.len(), 1);
        let t = &y[0];
        assert_eq!((t.id.as_str(), t.titre.as_str(), t.duree_ms), ("AbC_1", "A & B", 7_458_000));
        assert_eq!(t.artiste.as_deref(), Some("X"));
        assert_eq!(t.adresse, "x-sonosapi-hls-static:AbC_1?sid=284&flags=8&sn=3");
    }

    #[test]
    fn compte_lu_dans_un_favori_du_bon_service() {
        let md = |d: &str| echapper(&format!("<DIDL-Lite><item><desc>{d}</desc></item></DIDL-Lite>"));
        let f = format!("<D><i><resMD>{}</resMD></i><i><resMD>{}</resMD></i></D>", md("SA_RINCON77575_a"), md("SA_RINCON72711_b"));
        assert_eq!(lire_compte(&f).as_deref(), Some("SA_RINCON72711_b"));
        assert_eq!(lire_compte("<D/>"), None);
    }

    #[test]
    fn seul_youtube_music_est_retenu() {
        assert_eq!(id_youtube("x-sonosapi-hls-static:a?sid=2840&flags=8"), None);
        assert_eq!(id_youtube("x-file-cifs://h/a.mp3"), None);
    }
}
