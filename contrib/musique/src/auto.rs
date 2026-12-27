//! Listes tirées de l'historique d'écoute, recalculées à chaque lecture : rien n'est enregistré.
//! Le hasard change chaque jour, pas à chaque affichage.

/// Longueur maximale d'une liste.
const MAX: usize = 100;
const MIX: usize = 40;
const JOUR_S: i64 = 86_400;
/// Au-delà, c'est un mix d'une heure : il prendrait toute la place dans une liste tirée au sort.
const LONG_MS: i64 = 15 * 60_000;

/// Clé de la liste des titres marqués d'un cœur : la seule qui vienne de l'auditeur, lue en base.
pub const COEUR: &str = "coeur";

/// (clé, nom, ce que contient la liste).
pub const LISTES: [(&str, &str, &str); 6] = [
    (COEUR, "Mes favoris", "Titres marqués d'un cœur"),
    ("mix", "Mix du jour", "Vos goûts et des découvertes, renouvelé chaque jour"),
    ("favoris", "Les plus écoutés", "Écoutés au moins deux fois en 90 jours"),
    ("heure", "À cette heure-ci", "Ce que vous écoutez d'habitude à ce moment de la journée"),
    ("redecouvrir", "À redécouvrir", "Écoutés plusieurs fois, plus depuis 30 jours"),
    ("jamais", "Jamais écoutés", "Tirés au sort chaque jour, 100 au plus"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trace {
    pub ts: i64,
    /// Heure locale du début, de 0 à 23.
    pub heure: i64,
    /// Écoute retenue (la moitié du titre ou 4 minutes).
    pub vraie: bool,
    /// Titre quitté avant le tiers.
    pub passee: bool,
}

/// Un morceau disponible et ses écoutes, toutes copies réunies.
#[derive(Debug, Clone, Default)]
pub struct Morceau {
    pub id: i64,
    pub artiste: String,
    pub duree_ms: i64,
    pub ecoutes: Vec<Trace>,
}

/// Moment du calcul : heure, heure locale, numéro du jour (graine du tirage).
#[derive(Clone, Copy)]
pub struct Moment {
    pub ts: i64,
    pub heure: i64,
    pub jour: i64,
}

/// Nombre entre 0 et 1, le même toute la journée pour un morceau (splitmix64).
fn hasard(id: i64, jour: i64) -> f64 {
    let mut z = (id as u64 ^ (jour as u64) << 32).wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn vraies(m: &Morceau, depuis: i64) -> usize {
    m.ecoutes.iter().filter(|e| e.vraie && e.ts >= depuis).count()
}

/// Passé au moins deux fois, et plus souvent qu'écouté.
fn boude(m: &Morceau) -> bool {
    let p = m.ecoutes.iter().filter(|e| e.passee).count();
    p >= 2 && p > vraies(m, 0)
}

/// Les plus fréquents d'abord ; à égalité, le plus récent.
fn classer(titres: &[Morceau], compte: impl Fn(&Morceau) -> usize, minimum: usize) -> Vec<i64> {
    let mut v: Vec<_> = titres.iter().map(|m| (compte(m), m.ecoutes.iter().map(|e| e.ts).max(), m.id)).collect();
    v.retain(|x| x.0 >= minimum);
    v.sort_by_key(|x| (std::cmp::Reverse((x.0, x.1)), x.2));
    v.into_iter().take(MAX).map(|x| x.2).collect()
}

fn mix(titres: &[Morceau], m: Moment) -> Vec<i64> {
    let aimes: std::collections::HashSet<&str> =
        titres.iter().filter(|t| vraies(t, 0) > 0 && !t.artiste.is_empty()).map(|t| t.artiste.as_str()).collect();
    // Tirage pondéré sans remise.
    let mut v: Vec<(f64, &Morceau)> = titres
        .iter()
        .filter(|t| t.duree_ms <= LONG_MS && !boude(t))
        .map(|t| {
            let mut poids = 1.0 + 2.0 * vraies(t, 0).min(5) as f64;
            if aimes.contains(t.artiste.as_str()) {
                poids += 2.0;
            }
            if vraies(t, m.ts - 2 * JOUR_S) > 0 {
                poids *= 0.2;
            }
            (hasard(t.id, m.jour).powf(1.0 / poids), t)
        })
        .collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.truncate(MIX);
    // Pas deux fois de suite le même artiste, tant que c'est possible.
    let mut suite: Vec<&Morceau> = vec![];
    while !v.is_empty() {
        let avant = suite.last().map_or("", |t| t.artiste.as_str());
        let i = v.iter().position(|x| x.1.artiste.is_empty() || x.1.artiste != avant).unwrap_or(0);
        suite.push(v.remove(i).1);
    }
    suite.into_iter().map(|t| t.id).collect()
}

/// Morceaux de la liste, dans l'ordre. `None` : liste inconnue.
pub fn calculer(cle: &str, titres: &[Morceau], m: Moment) -> Option<Vec<i64>> {
    Some(match cle {
        "mix" => mix(titres, m),
        "favoris" => classer(titres, |t| vraies(t, m.ts - 90 * JOUR_S), 2),
        "heure" => classer(
            titres,
            |t| {
                let proche = |h: i64| (h - m.heure).rem_euclid(24).min((m.heure - h).rem_euclid(24)) <= 1;
                t.ecoutes.iter().filter(|e| e.vraie && e.ts >= m.ts - 90 * JOUR_S && proche(e.heure)).count()
            },
            1,
        ),
        "redecouvrir" => classer(titres, |t| if vraies(t, m.ts - 30 * JOUR_S) == 0 { vraies(t, 0) } else { 0 }, 2),
        "jamais" => {
            let mut v: Vec<_> = titres.iter().filter(|t| vraies(t, 0) == 0 && !boude(t)).map(|t| (hasard(t.id, m.jour), t.id)).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v.into_iter().take(MAX).map(|x| x.1).collect()
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Moment = Moment { ts: 200 * JOUR_S, heure: 23, jour: 7 };

    /// Écoutes : (jours avant maintenant, heure, retenue).
    fn t(id: i64, artiste: &str, e: &[(i64, i64, bool)]) -> Morceau {
        let ecoutes = e.iter().map(|(j, heure, vraie)| Trace { ts: M.ts - j * JOUR_S, heure: *heure, vraie: *vraie, passee: !vraie }).collect();
        Morceau { id, artiste: artiste.into(), duree_ms: 200_000, ecoutes }
    }

    #[test]
    fn listes_selon_les_ecoutes() {
        let v = [
            t(1, "a", &[(1, 22, true), (2, 12, true), (3, 0, true)]),
            t(2, "a", &[(40, 9, true), (50, 9, true)]),
            t(3, "b", &[(5, 0, true)]),
            t(4, "b", &[(1, 10, false), (2, 10, false)]),
            t(5, "", &[]),
        ];
        let c = |cle| calculer(cle, &v, M).unwrap();
        assert_eq!(c("favoris"), [1, 2]);
        assert_eq!(c("heure"), [1, 3], "minuit est proche de 23 h");
        assert_eq!(c("redecouvrir"), [2]);
        assert_eq!(c("jamais"), [5], "un titre toujours passé n'est pas proposé");
        assert!(!c("mix").contains(&4));
        assert!(calculer("autre", &v, M).is_none());
    }

    #[test]
    fn mix_stable_dans_la_journee_varie_et_suit_les_gouts() {
        let mut v: Vec<Morceau> = (1..=300).map(|i| t(i, &format!("artiste {}", i % 60), &[])).collect();
        for m in v.iter_mut().take(10) {
            *m = t(m.id, &m.artiste.clone(), &[(9, 1, true); 5]);
        }
        v[299].duree_ms = 3_600_000;
        let a = calculer("mix", &v, M).unwrap();
        assert_eq!((a.len(), &a), (MIX, &calculer("mix", &v, M).unwrap()));
        assert!(!a.contains(&300));
        let nom = |i: &i64| i % 60;
        assert!(a.windows(2).all(|x| nom(&x[0]) != nom(&x[1])));
        // Sur 50 jours, un titre écouté souvent revient bien plus qu'un titre jamais entendu.
        let (mut aimes, mut autres) = (0, 0);
        for jour in 0..50 {
            for i in calculer("mix", &v, Moment { jour, ..M }).unwrap() {
                if i <= 10 { aimes += 1 } else if nom(&i) > 10 { autres += 1 }
            }
        }
        assert!(aimes * 239 > autres * 10 * 3, "{aimes} {autres}");
    }
}
