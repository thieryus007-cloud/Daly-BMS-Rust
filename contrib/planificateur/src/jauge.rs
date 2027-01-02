//! Charge réelle de chaque batterie, recomptée depuis ses courants.
//!
//! L'affichage d'un BMS ou du SmartShunt dérive dès que la batterie n'est plus chargée à fond. Ici, la charge est tenue
//! entre deux bornes : elles avancent avec les ampères-heures, s'écartent avec le temps, et se resserrent sur deux repères
//! que la tension donne sans calibrage :
//! - **pleine** : une cellule à 3,45 V et un courant presque nul, une demi-heure de suite ;
//! - **marche** : au repos, une cellule LFP passe de 3,29 V à 3,32 V vers deux tiers de charge. Sous la marche, la batterie
//!   est en dessous ; au-dessus, elle est au-dessus. Après une charge, la tension reste haute des heures : « au-dessus » ne
//!   compte qu'une fois un peu de courant ressorti.
//!
//! Essayée sur les mesures de mai à décembre 2026 : 461 pleines charges retrouvées à un point près (médiane).

use std::collections::BTreeMap;

use crate::config::Pack;
use crate::sources::QUART;

const HEURES: f64 = QUART as f64 / 3600.0;
/// Cellule pleine (V), et courants « presque nul » et « au repos » (part de la capacité).
pub const PLEINE_V: f64 = 3.45;
pub const REPOS: f64 = 0.02;
/// Au-dessus : mesure fausse (relevés aberrants d'un bus en panne).
pub const ABERRANTE_V: f64 = 3.8;
const SOUS_LA_MARCHE_V: f64 = 3.290;
const SUR_LA_MARCHE_V: f64 = 3.320;
/// Incertitude sur la place de la marche (points).
const MARCHE: f64 = 3.0;
/// Décharge (points) qui efface la tension laissée par une charge.
const DETENTE: f64 = 2.0;
/// Écartement des bornes : part des ampères-heures comptés, points par jour, points par heure sans mesure.
const ERREUR_COURANT: f64 = 0.02;
const DERIVE_JOUR: f64 = 0.5;
const TROU_HEURE: f64 = 1.5;
/// Une marge plus large ne dit plus rien d'utile.
pub const MARGE_MAX: f64 = 15.0;

/// Charge (%) et marge (points) ; derniers repères (fins de quart d'heure).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Charge {
    pub pct: f64,
    pub marge: f64,
    pub ts: i64,
    pub pleine_ts: Option<i64>,
    pub repere_ts: Option<i64>,
}

/// Recompte la charge d'un pack sur ses quarts d'heure : courant moyen (A, positif en charge) et cellule la plus haute (V).
pub fn compter(p: &Pack, courants: &BTreeMap<i64, f64>, cellules: &BTreeMap<i64, f64>) -> Option<Charge> {
    let c = p.capacite_ah;
    let (mut bas, mut haut) = (0.0_f64, 100.0_f64);
    let (mut avant, mut repos, mut pleine, mut ressorti) = (None::<i64>, 0, 0, 0.0);
    let (mut pleine_ts, mut repere_ts) = (None, None);
    for (&ts, &i) in courants {
        if let Some(t) = avant {
            let trou = ((ts - t) / QUART - 1).max(0) as f64 * HEURES;
            if trou > 0.0 {
                (bas, haut) = (bas - trou * TROU_HEURE, haut + trou * TROU_HEURE);
                (repos, pleine) = (0, 0);
            }
        }
        avant = Some(ts);
        let d = 100.0 * i * HEURES / c;
        let doute = d.abs() * ERREUR_COURANT + DERIVE_JOUR * HEURES / 24.0;
        (bas, haut) = (bas + d - doute, haut + d + doute);
        ressorti = if d > 0.0 && i > 0.01 * c { 0.0 } else { ressorti - d.min(0.0) };
        let calme = i.abs() < REPOS * c;
        repos = if calme { repos + 1 } else { 0 };
        let v = cellules.get(&ts).copied().filter(|v| *v < ABERRANTE_V);
        pleine = if calme && v.is_some_and(|v| v >= PLEINE_V) { pleine + 1 } else { 0 };
        if pleine >= 2 {
            (bas, haut) = (99.0, 100.0);
            (pleine_ts, repere_ts) = (Some(ts), Some(ts));
        } else if let Some(v) = v.filter(|_| repos >= 4) {
            let (sous, sur) = (p.marche_pct + MARCHE, p.marche_pct - MARCHE);
            if v <= SOUS_LA_MARCHE_V && haut > sous {
                haut = sous;
                bas = bas.min(haut - MARCHE);
                repere_ts = Some(ts);
            } else if v >= SUR_LA_MARCHE_V && ressorti >= DETENTE && bas < sur {
                bas = sur;
                haut = haut.max(bas + MARCHE);
                repere_ts = Some(ts);
            }
        }
        bas = bas.clamp(0.0, 100.0);
        haut = haut.clamp(bas, 100.0);
    }
    Some(Charge { pct: (bas + haut) / 2.0, marge: (haut - bas) / 2.0, ts: avant?, pleine_ts, repere_ts })
}

/// Charge de l'ensemble, d'après celle de chaque pack ; rien s'il en manque un.
pub fn ensemble(l: &[(f64, Option<Charge>)]) -> Option<(f64, f64)> {
    let total: f64 = l.iter().map(|(c, _)| c).sum();
    let mut r = (0.0, 0.0);
    for (c, x) in l {
        let x = x.as_ref()?;
        r = (r.0 + x.pct * c / total, r.1 + x.marge * c / total);
    }
    (total > 0.0).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> Pack {
        Pack { id: "bms-1".into(), nom: "Batterie 1".into(), courant: "i".into(), cellule: "v".into(), affichee: "s".into(), capacite_ah: 320.0, marche_pct: 68.0, cellules: String::new(), mesures: vec![] }
    }
    /// Suite de (heures, courant, cellule).
    fn suite(l: &[(f64, f64, f64)]) -> (BTreeMap<i64, f64>, BTreeMap<i64, f64>) {
        let (mut i, mut v, mut ts) = (BTreeMap::new(), BTreeMap::new(), 0);
        for (heures, a, volts) in l {
            for _ in 0..(heures / HEURES) as usize {
                ts += QUART;
                i.insert(ts, *a);
                v.insert(ts, *volts);
            }
        }
        (i, v)
    }
    fn charge(l: &[(f64, f64, f64)]) -> Charge {
        let (i, v) = suite(l);
        compter(&pack(), &i, &v).unwrap()
    }

    #[test]
    fn pleine_puis_comptee() {
        let c = charge(&[(1.0, 1.0, 3.46), (10.0, -16.0, 3.31)]);
        assert!((c.pct - 49.5).abs() < 0.5 && c.marge < 2.0, "{c:?}");
        assert_eq!(c.pleine_ts, Some(4 * QUART));
        // Une cellule haute sous un fort courant n'est pas pleine ; un relevé aberrant non plus.
        for (a, v) in [(30.0, 3.46), (1.0, 36.0)] {
            assert_eq!(charge(&[(2.0, a, v)]).pleine_ts, None);
        }
    }

    #[test]
    fn la_marche_resserre() {
        let sous = charge(&[(2.0, -3.0, 3.28)]);
        assert!(sous.pct < 36.0 && sous.repere_ts.is_some(), "{sous:?}");
        // Montée depuis le dessous : au-dessus de la marche, seulement après un peu de décharge.
        let montee = [(2.0, -3.0, 3.28), (2.0, 32.0, 3.38)];
        let juste_apres = charge(&[&montee[..], &[(1.5, -3.0, 3.33)]].concat());
        let repos = charge(&[&montee[..], &[(3.0, -3.0, 3.33)]].concat());
        assert!(juste_apres.marge > 30.0, "{juste_apres:?}");
        assert!(repos.pct > 65.0 && repos.pct < 90.0 && repos.marge < 15.0, "{repos:?}");
    }

    #[test]
    fn trou_et_bornes() {
        let (mut i, v) = suite(&[(1.0, 1.0, 3.46), (4.0, -3.0, 3.33)]);
        let avant = compter(&pack(), &i, &v).unwrap();
        i.insert(15 * 3600, 0.0);
        let apres = compter(&pack(), &i, &v).unwrap();
        assert!(apres.marge > avant.marge + 5.0 && apres.pct <= 100.0, "{apres:?}");
        // Trop de courant compté : jamais plus de 100 %.
        let c = charge(&[(1.0, 1.0, 3.46), (5.0, 60.0, 3.40)]);
        assert!(c.pct <= 100.0 && c.marge >= 0.0, "{c:?}");
        assert_eq!(compter(&pack(), &BTreeMap::new(), &BTreeMap::new()), None);
    }

    #[test]
    fn ensemble_pondere() {
        let c = |pct: f64| Some(Charge { pct, marge: 4.0, ts: 0, pleine_ts: None, repere_ts: None });
        assert_eq!(ensemble(&[(100.0, c(40.0)), (300.0, c(60.0))]), Some((55.0, 4.0)));
        assert_eq!(ensemble(&[(100.0, c(40.0)), (300.0, None)]), None);
        assert_eq!(ensemble(&[]), None);
    }
}
