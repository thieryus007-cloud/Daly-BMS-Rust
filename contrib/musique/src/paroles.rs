//! Paroles d'un titre, demandées à LRCLIB (base ouverte, sans compte) à l'affichage seulement, puis
//! gardées en base. Seuls le titre et l'artiste partent ; la durée est comparée ici.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use crate::groupes::{cle_titre, premier_artiste, pour_recherche};
use crate::scan::{maintenant, Partage};

/// Au-delà, c'est un mix : aucune parole à chercher.
const DUREE_MAX_MS: i64 = 15 * 60_000;
/// Écart de durée admis : au-delà, les repères de temps ne tomberaient pas juste.
const ECART_SYNCHRO_S: f64 = 3.0;
const ECART_TEXTE_S: f64 = 15.0;
/// Titre sans paroles : nouvelle demande après ce délai, la base s'enrichit.
const REDEMANDER_S: i64 = 30 * 86_400;
/// LRCLIB refuse les demandes trop rapprochées.
const PAUSE: Duration = Duration::from_secs(1);
const REPONSE_MAX: usize = 4_000_000;
pub const DECALAGE_MAX_MS: i64 = 30_000;

/// Une réponse de LRCLIB (`/api/search`).
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Reponse {
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    instrumental: Option<bool>,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

/// Ce qui est gardé en base ; tout à vide : cherché, rien trouvé.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Gardees {
    /// Ce qui a été cherché : un titre corrigé depuis est redemandé.
    pub demande: String,
    pub synchro: Option<String>,
    pub texte: Option<String>,
    pub instrumental: bool,
    pub decalage_ms: i64,
    pub ts: i64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Ligne {
    pub ms: i64,
    pub texte: String,
}

#[derive(Debug, Serialize)]
pub struct Paroles {
    /// `synchro`, `texte`, `instrumental`, `absentes` ou `inconnu` (pas d'artiste : rien à chercher).
    pub etat: &'static str,
    pub lignes: Vec<Ligne>,
    pub texte: Option<String>,
    /// Ajouté au temps des lignes : positif, les paroles viennent plus tard.
    pub decalage_ms: i64,
}

impl From<Gardees> for Paroles {
    fn from(g: Gardees) -> Self {
        let lignes = g.synchro.as_deref().map(lire_lrc).unwrap_or_default();
        let etat = match () {
            _ if !lignes.is_empty() => "synchro",
            _ if g.texte.is_some() => "texte",
            _ if g.instrumental => "instrumental",
            _ => "absentes",
        };
        Self { etat, texte: g.texte.filter(|_| lignes.is_empty()), lignes, decalage_ms: g.decalage_ms }
    }
}

/// « mm:ss », « mm:ss.cc » ou « mm:ss:cc » en millisecondes.
fn instant(s: &str) -> Option<i64> {
    let (m, reste) = s.trim().split_once(':')?;
    let (s, f) = reste.split_once(['.', ':']).unwrap_or((reste, "0"));
    let n = |x: &str| x.parse::<u32>().ok().map(i64::from);
    let fraction = match f.len() {
        1 => n(f)? * 100,
        2 => n(f)? * 10,
        3 => n(f)?,
        _ => return None,
    };
    Some(n(m)? * 60_000 + n(s)? * 1000 + fraction)
}

/// Format LRC : une ligne peut porter plusieurs instants ; `[offset:±ms]` avance les paroles.
fn lire_lrc(texte: &str) -> Vec<Ligne> {
    let (mut lignes, mut avance) = (vec![], 0);
    for l in texte.lines() {
        let (mut l, mut instants) = (l.trim(), vec![]);
        while let Some((balise, suite)) = l.strip_prefix('[').and_then(|x| x.split_once(']')) {
            if let Some(ms) = instant(balise) {
                instants.push(ms);
            } else if let Some(o) = balise.strip_prefix("offset:") {
                avance = o.trim().parse::<i32>().map_or(0, i64::from);
            } else {
                break;
            }
            l = suite.trim_start();
        }
        lignes.extend(instants.into_iter().map(|ms| Ligne { ms, texte: l.to_string() }));
    }
    for l in &mut lignes {
        l.ms = (l.ms - avance).max(0);
    }
    lignes.sort_by_key(|l| l.ms);
    // Des repères sans aucun texte ne sont pas des paroles.
    if lignes.iter().all(|l| l.texte.is_empty()) {
        lignes.clear();
    }
    lignes
}

/// Meilleure réponse pour ce titre : même titre, même artiste, durée proche ; synchronisée d'abord.
fn choisir(reponses: Vec<Reponse>, titre: &str, artiste: &str, duree_ms: i64) -> Option<Reponse> {
    let a = premier_artiste(artiste);
    let t = cle_titre(titre, &a);
    let plein = |x: &Option<String>| x.as_deref().is_some_and(|x| !x.trim().is_empty());
    reponses
        .into_iter()
        .filter_map(|mut r| {
            let (rt, ra) = (r.track_name.as_deref()?, premier_artiste(r.artist_name.as_deref()?));
            if ra != a || cle_titre(rt, &ra) != t {
                return None;
            }
            let ecart = (r.duration? - duree_ms as f64 / 1000.0).abs();
            if ecart > ECART_SYNCHRO_S || !plein(&r.synced_lyrics) {
                r.synced_lyrics = None;
            }
            if !plein(&r.plain_lyrics) {
                r.plain_lyrics = None;
            }
            let rang = match () {
                _ if r.synced_lyrics.is_some() => 0,
                _ if r.plain_lyrics.is_some() => 1,
                _ if r.instrumental == Some(true) => 2,
                _ => return None,
            };
            (ecart <= ECART_TEXTE_S).then_some((rang, ecart, r))
        })
        .min_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)))
        .map(|x| x.2)
}

type Nom = (String, String);

/// Ce qu'il faut chercher (mots simples) et le (titre, artiste) à retrouver : l'artiste connu, puis
/// « Artiste - Titre » quand c'est le titre qui le dit (l'artiste est alors souvent celui qui a mis
/// le morceau en ligne).
fn essais(titre: &str, artiste: &str) -> Vec<(Nom, Nom)> {
    let decoupe = [" - ", " – ", " — "].iter().filter_map(|s| titre.split_once(s)).min_by_key(|x| x.0.len());
    let mut v: Vec<(Nom, Nom)> = vec![];
    for (t, a) in [Some((titre, artiste)), decoupe.map(|(a, t)| (t, a))].into_iter().flatten() {
        let mots = pour_recherche(t, a);
        if !mots.0.is_empty() && !mots.1.is_empty() && v.iter().all(|x| x.0 != mots) {
            v.push((mots, (t.into(), a.into())));
        }
    }
    v
}

pub struct Chercheur {
    client: reqwest::Client,
    adresse: String,
    /// Une demande à la fois : deux pages ouvertes n'en font qu'une. Heure de la dernière.
    tour: tokio::sync::Mutex<Option<Instant>>,
}

impl Chercheur {
    pub fn nouveau(adresse: &str) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("lecteur-musique/1.0")
            .build()?;
        Ok(Self { client, adresse: adresse.trim_end_matches('/').into(), tour: Default::default() })
    }

    async fn demander(&self, titre: &str, artiste: &str) -> anyhow::Result<Vec<Reponse>> {
        let u = reqwest::Url::parse_with_params(
            &format!("{}/api/search", self.adresse),
            [("track_name", titre), ("artist_name", artiste)],
        )?;
        let mut r = self.client.get(u).send().await.map_err(|e| e.without_url())?;
        anyhow::ensure!(r.status().as_u16() != 429, "LRCLIB demande de patienter un peu");
        anyhow::ensure!(r.status().is_success(), "réponse {}", r.status());
        let mut corps = vec![];
        while let Some(m) = r.chunk().await.map_err(|e| e.without_url())? {
            corps.extend_from_slice(&m);
            anyhow::ensure!(corps.len() <= REPONSE_MAX, "réponse trop longue");
        }
        Ok(serde_json::from_slice(&corps)?)
    }

    /// Paroles du titre, de la base ou de LRCLIB. `None` : titre inconnu.
    pub async fn de(&self, p: &Partage, id: i64) -> anyhow::Result<Option<Paroles>> {
        let mut derniere = self.tour.lock().await;
        let (titre, gardees) = {
            let b = p.base();
            let Some(t) = b.un(id)? else { return Ok(None) };
            (t, b.paroles(id)?)
        };
        let vide = |etat| Ok(Some(Paroles { etat, lignes: vec![], texte: None, decalage_ms: 0 }));
        if titre.duree_ms > DUREE_MAX_MS {
            return vide("absentes");
        }
        let essais = essais(&titre.titre, titre.artiste.as_deref().unwrap_or(""));
        if essais.is_empty() {
            return vide("inconnu");
        }
        let cles: Vec<String> = essais.iter().map(|e| format!("{}\u{1f}{}", e.0 .1, e.0 .0)).collect();
        let demande = format!("{}\u{1f}{}", cles.join("\u{1f}"), titre.duree_ms / 1000);
        if let Some(g) = gardees.filter(|g| g.demande == demande) {
            let vides = g.synchro.is_none() && g.texte.is_none() && !g.instrumental;
            if !vides || maintenant() - g.ts < REDEMANDER_S {
                return Ok(Some(g.into()));
            }
        }
        let mut r = None;
        for ((t, a), (titre_vu, artiste)) in &essais {
            if let Some(d) = *derniere {
                tokio::time::sleep_until(d + PAUSE).await;
            }
            let reponses = self.demander(t, a).await;
            *derniere = Some(Instant::now());
            r = choisir(reponses?, titre_vu, artiste, titre.duree_ms);
            if r.is_some() {
                break;
            }
        }
        let r = r.unwrap_or_default();
        let g = Gardees {
            demande, synchro: r.synced_lyrics, texte: r.plain_lyrics, instrumental: r.instrumental == Some(true),
            decalage_ms: 0, ts: maintenant(),
        };
        p.base().poser_paroles(id, &g)?;
        let paroles = Paroles::from(g);
        tracing::info!("paroles du titre {id} : {}", paroles.etat);
        Ok(Some(paroles))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(titre: &str, artiste: &str, duree: f64, synchro: Option<&str>, texte: Option<&str>) -> Reponse {
        Reponse {
            track_name: Some(titre.into()), artist_name: Some(artiste.into()), duration: Some(duree), instrumental: None,
            plain_lyrics: texte.map(Into::into), synced_lyrics: synchro.map(Into::into),
        }
    }

    #[test]
    fn lrc_lu_et_trie() {
        let l = |ms, t: &str| Ligne { ms, texte: t.into() };
        let lu = lire_lrc("[ar:X]\n[00:10.50] b\n[00:01.2][01:02.345]a [fort]\n[00:12:05]\nsans repère\n[99:zz] non");
        assert_eq!(lu, [l(1200, "a [fort]"), l(10_500, "b"), l(12_050, ""), l(62_345, "a [fort]")]);
        assert_eq!(lire_lrc("[offset:+500]\n[00:02.00]a\n[00:00.10]b"), [l(0, "b"), l(1500, "a")]);
        assert!(lire_lrc("[00:01.00]\n[00:02.00] ").is_empty());
    }

    #[test]
    fn choix_par_titre_artiste_et_duree() {
        let s = Some("[00:01.00]x");
        let c = |v: Vec<Reponse>| choisir(v, "Été (Official Video)", "Zoé feat. B", 200_000);
        assert!(c(vec![r("Autre", "Zoé", 200.0, s, None), r("Été", "Autre", 200.0, s, None), r("Été (Remix)", "Zoé", 200.0, s, None)]).is_none());
        // Synchronisé et proche avant texte exact ; trop loin, le texte seul est gardé.
        assert!(c(vec![r("Ete", "ZOE", 200.0, None, Some("t")), r("Été", "Zoé", 202.0, s, None)]).unwrap().synced_lyrics.is_some());
        let loin = c(vec![r("Été", "Zoé", 210.0, s, Some("t"))]).unwrap();
        assert_eq!((loin.synced_lyrics, loin.plain_lyrics.as_deref()), (None, Some("t")));
        assert!(c(vec![r("Été", "Zoé", 230.0, s, Some("t"))]).is_none());
    }

    #[test]
    fn artiste_connu_puis_lu_dans_le_titre() {
        let e = |t, a| essais(t, a).into_iter().map(|x| x.0).collect::<Vec<_>>();
        let n = |t: &str, a: &str| (t.to_string(), a.to_string());
        assert_eq!(e("Zoé - Été [Lyrics]", "Zoé"), [n("ete", "zoe")]);
        assert_eq!(e("Zoé — Été", "Chaîne X"), [n("zoe ete", "chaine x"), n("ete", "zoe")]);
        assert_eq!(e("Zoé - Été", ""), [n("ete", "zoe")]);
        assert!(e("Été", "").is_empty());
    }

    #[tokio::test]
    async fn demandees_une_fois_puis_lues_en_base() {
        use crate::{config::Config, scan::Coeur, stockage::Stockage};
        use std::sync::{atomic::{AtomicUsize, Ordering}, Arc};
        let n = Arc::new(AtomicUsize::new(0));
        let k = n.clone();
        let routes = axum::Router::new().route("/api/search", axum::routing::get(move |axum::extract::RawQuery(q): axum::extract::RawQuery| {
            let i = k.fetch_add(1, Ordering::SeqCst);
            async move {
                assert_eq!(q.as_deref(), Some("track_name=hot&artist_name=inna"));
                if i == 0 {
                    return Err(axum::http::StatusCode::SERVICE_UNAVAILABLE);
                }
                Ok(axum::Json(serde_json::json!([{"trackName": "Hot", "artistName": "Inna", "duration": 1.0,
                    "instrumental": false, "plainLyrics": "a", "syncedLyrics": "[00:00.50] a"}])))
            }
        }));
        let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let c = Chercheur::nouveau(&format!("http://{}/", ecoute.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(ecoute, routes).await });
        let mut b = Stockage::memoire();
        let id = b.essai_titre("Hot [Official Video]", Some("INNA"), 1000);
        let anonyme = b.essai_titre("Hot", None, 9000);
        let p = Arc::new(Coeur::nouveau(Config::analyser("[stockage]\nbase=\"x\"").unwrap(), b));
        // Une panne n'est pas retenue comme « sans paroles ».
        assert!(c.de(&p, id).await.is_err());
        assert_eq!(c.de(&p, id).await.unwrap().unwrap().lignes, [Ligne { ms: 500, texte: "a".into() }]);
        assert!(p.base().decaler_paroles(id, -700).unwrap());
        let relues = c.de(&p, id).await.unwrap().unwrap();
        assert_eq!((relues.etat, relues.decalage_ms, relues.lignes.len()), ("synchro", -700, 1));
        assert_eq!(c.de(&p, anonyme).await.unwrap().unwrap().etat, "inconnu");
        assert!(c.de(&p, 999).await.unwrap().is_none());
        assert_eq!(n.load(Ordering::SeqCst), 2);
    }
}
