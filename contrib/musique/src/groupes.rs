//! Même titre venu de plusieurs sources : un fichier et son équivalent YouTube Music, ou deux
//! fichiers codés différemment. Une version (remix, concert, version longue) reste un titre à part.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// Écart de durée admis entre deux copies du même titre et du même artiste.
const ECART_MS: i64 = 5_000;
/// Artiste absent d'un côté : écart plus serré, et titre assez long pour ne désigner qu'un morceau.
const ECART_SANS_ARTISTE_MS: i64 = 2_000;
const TITRE_DISTINCTIF: usize = 25;

/// Mentions entre parenthèses qui ne changent pas le morceau…
const MENTIONS: &[&str] = &[
    "feat", "ft", "featuring", "with", "avec", "official", "officiel", "officielle", "lyric", "lyrics", "paroles", "audio",
    "video", "clip", "hd", "hq", "4k", "visualizer", "visualiser",
];
/// … sauf si elles nomment aussi une version.
const VERSIONS: &[&str] = &[
    "remix", "mix", "edit", "version", "live", "acoustic", "acoustique", "extended", "instrumental", "karaoke", "cover",
    "demo", "slowed", "sped", "bootleg", "rework", "unplugged",
];

pub struct Morceau {
    pub id: i64,
    pub titre: String,
    pub artiste: Option<String>,
    pub duree_ms: i64,
    pub empreinte: Option<String>,
}

pub fn plat(s: &str) -> String {
    s.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

fn mots(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|m| !m.is_empty()).collect()
}

fn serrer(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Avant « feat. X » en toutes lettres.
fn sans_invites(s: &str) -> &str {
    let fin = [" feat. ", " feat ", " ft. ", " ft ", " featuring "].iter().filter_map(|m| s.find(m)).min();
    &s[..fin.unwrap_or(s.len())]
}

fn artiste_utile(a: &str) -> String {
    let a = plat(a);
    let a = sans_invites(&a);
    a.split([',', '&', ';', '/']).next().unwrap_or("").split(" x ").next().unwrap_or("").to_string()
}

pub fn premier_artiste(a: &str) -> String {
    serrer(&artiste_utile(a))
}

pub fn cle_titre(titre: &str, artiste: &str) -> String {
    serrer(&titre_utile(titre, artiste))
}

/// Titre et premier artiste en mots simples, pour chercher ailleurs.
pub fn pour_recherche(titre: &str, artiste: &str) -> (String, String) {
    (mots(&titre_utile(titre, &premier_artiste(artiste))).join(" "), mots(&artiste_utile(artiste)).join(" "))
}

fn titre_utile(titre: &str, artiste: &str) -> String {
    let t = plat(titre);
    // Parenthèses de simple mention retirées ; les autres (versions) sont gardées.
    let (mut garde, mut reste) = (String::new(), t.as_str());
    while let Some(d) = reste.find(['(', '[']) {
        let Some(f) = reste[d..].find([')', ']']).map(|f| d + f) else { break };
        let m = mots(&reste[d..f]);
        garde.push_str(&reste[..d]);
        if !m.iter().any(|x| MENTIONS.contains(x)) || m.iter().any(|x| VERSIONS.contains(x)) {
            garde.push_str(&reste[d + 1..f]);
        }
        garde.push(' ');
        reste = &reste[f + 1..];
    }
    garde.push_str(reste);
    let mut g = garde.as_str();
    // « Artiste - Titre » : l'artiste est déjà connu.
    if let Some((a, suite)) = g.split_once(" - ") {
        if !artiste.is_empty() && premier_artiste(a) == artiste {
            g = suite;
        }
    }
    // Ce qui suit l'invité peut nommer une version (« feat. X - Remix ») : on garde alors tout.
    let court = sans_invites(g);
    let version = mots(&g[court.len()..]).iter().any(|x| VERSIONS.contains(x));
    if version { g } else { court }.to_string()
}

/// Numéro de groupe de chaque titre : le plus petit identifiant du groupe.
pub fn grouper(titres: &[Morceau]) -> Vec<(i64, i64)> {
    let mut chef: Vec<usize> = (0..titres.len()).collect();
    fn tete(chef: &mut [usize], mut i: usize) -> usize {
        while chef[i] != i {
            chef[i] = chef[chef[i]];
            i = chef[i];
        }
        i
    }
    let mut unir = |a: usize, b: usize| {
        let (a, b) = (tete(&mut chef, a), tete(&mut chef, b));
        chef[a.max(b)] = a.min(b);
    };
    let mut sons = std::collections::HashMap::new();
    let mut noms: std::collections::BTreeMap<String, Vec<(usize, String)>> = Default::default();
    for (i, t) in titres.iter().enumerate() {
        if let Some(e) = &t.empreinte {
            unir(*sons.entry(e.as_str()).or_insert(i), i);
        }
        let a = premier_artiste(t.artiste.as_deref().unwrap_or(""));
        let k = cle_titre(&t.titre, &a);
        if !k.is_empty() && t.duree_ms > 0 {
            noms.entry(k).or_default().push((i, a));
        }
    }
    for (k, mut v) in noms {
        v.sort_by_key(|(i, _)| (titres[*i].duree_ms, titres[*i].id));
        let d = |i: usize| titres[i].duree_ms;
        // Premier titre de chaque groupe : les écarts ne s'ajoutent pas de proche en proche.
        let mut premiers: Vec<(usize, &str)> = vec![];
        for (i, a) in v.iter().filter(|x| !x.1.is_empty()) {
            match premiers.iter().rev().find(|(j, b)| b == a && d(*i) - d(*j) <= ECART_MS) {
                Some((j, _)) => unir(*j, *i),
                None => premiers.push((*i, a)),
            }
        }
        let distinctif = k.chars().count() >= TITRE_DISTINCTIF;
        let mut seuls: Vec<usize> = vec![];
        for (i, _) in v.iter().filter(|x| x.1.is_empty()) {
            let nommes = v.iter().filter(|x| !x.1.is_empty()).map(|x| x.0);
            let proche = nommes.chain(seuls.iter().copied()).min_by_key(|j| (d(*i) - d(*j)).abs());
            match proche.filter(|j| distinctif && (d(*i) - d(*j)).abs() <= ECART_SANS_ARTISTE_MS) {
                Some(j) => unir(j, *i),
                None => seuls.push(*i),
            }
        }
    }
    let mut petit: std::collections::HashMap<usize, i64> = Default::default();
    let tetes: Vec<usize> = (0..titres.len()).map(|i| tete(&mut chef, i)).collect();
    for (t, h) in titres.iter().zip(&tetes) {
        petit.entry(*h).and_modify(|m| *m = t.id.min(*m)).or_insert(t.id);
    }
    titres.iter().zip(&tetes).map(|(t, h)| (t.id, petit[h])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groupes(t: &[(&str, &str, i64)]) -> Vec<i64> {
        let m: Vec<Morceau> = t
            .iter()
            .enumerate()
            .map(|(i, (t, a, s))| Morceau {
                id: i as i64 + 1, titre: t.to_string(), artiste: (!a.is_empty()).then(|| a.to_string()), duree_ms: s * 1000, empreinte: None,
            })
            .collect();
        grouper(&m).into_iter().map(|x| x.1).collect()
    }

    #[test]
    fn meme_morceau_malgre_l_ecriture() {
        assert_eq!(groupes(&[("Rôle", "Hélène", 200), ("ROLE (Official Video)", "Helene, Paul", 203)]), [1, 1]);
        assert_eq!(groupes(&[("Now We Are Free", "Elysian", 171), ("Elysian - Now We Are Free feat. X", "Elysian & Kryder", 171)]), [1, 1]);
        assert_eq!(groupes(&[("Stay (feat. Y) [Lyrics]", "A ft. B", 100), ("Stay", "A x C", 100)]), [1, 1]);
    }

    #[test]
    fn versions_et_homonymes_separes() {
        assert_eq!(groupes(&[("Titanium", "David Guetta", 212), ("Titanium [Future Rave Remix]", "David Guetta", 212)]), [1, 2]);
        assert_eq!(groupes(&[("Oxygen (Official Extended Mix)", "W", 200), ("Oxygen", "W", 200)]), [1, 2]);
        assert_eq!(groupes(&[("Stay ft. B - X Remix", "A", 200), ("Stay", "A", 200)]), [1, 2]);
        assert_eq!(groupes(&[("Hello", "Adele", 295), ("Hello", "Lionel Richie", 295), ("Hello", "Adele", 367)]), [1, 2, 3]);
        assert_eq!(groupes(&[("X", "A", 100), ("X", "A", 104), ("X", "A", 108)]), [1, 1, 3]);
        assert_eq!(groupes(&[("???", "A", 100), ("!!!", "A", 100)]), [1, 2]);
    }

    #[test]
    fn sans_artiste_seulement_si_le_titre_est_distinctif() {
        let long = "Deep House Mix 2026 | Emotional Night Drive";
        assert_eq!(groupes(&[("Deep House Mix 2026  Emotional Night Drive", "", 6108), (long, "After 2AM", 6109)]), [1, 1]);
        assert_eq!(groupes(&[(long, "", 6100), (long, "After 2AM", 6109)]), [1, 2]);
        assert_eq!(groupes(&[("Hello", "", 295), ("Hello", "Adele", 295)]), [1, 2]);
    }

    #[test]
    fn meme_son_reuni_quel_que_soit_le_nom() {
        let m = |id, titre: &str, e: Option<&str>| Morceau { id, titre: titre.into(), artiste: None, duree_ms: 1000, empreinte: e.map(Into::into) };
        assert_eq!(grouper(&[m(7, "a", Some("h")), m(3, "b", Some("h")), m(5, "c", None)]), [(7, 3), (3, 3), (5, 5)]);
    }
}
