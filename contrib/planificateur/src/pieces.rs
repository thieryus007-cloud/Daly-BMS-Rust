//! Température des pièces sur 24 h. Une pièce suit le dehors avec retard : sa température est une
//! combinaison du dehors et du soleil, lissés sur douze heures, et d'un écart constant (chauffage et
//! apports de la maison). Les trois nombres sont appris chaque nuit sur l'historique de son capteur ;
//! l'erreur annoncée est celle de prévisions refaites sur les jours passés sans les avoir vus.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::sources::{PasMeteo, QUART};

/// Une heure en quarts d'heure, et un jour.
const HEURE: usize = 4;
const JOUR: usize = 96;
/// Constante de temps du lissage du dehors et du soleil (h).
const LISSAGE_H: f64 = 12.0;
/// L'écart entre le modèle et la dernière mesure s'efface avec cette constante de temps (h).
const RAPPEL_H: f64 = 24.0;
/// Quarts d'heure mesurés au-dessous desquels rien n'est appris, et jours laissés au lissage pour se faire.
const MESURES_MIN: usize = 4 * JOUR;
const AMORCE: usize = JOUR / 2;
/// Une mesure plus vieille n'est plus une valeur de départ.
const FRAICHEUR_S: i64 = 3 * 3600;
/// Erreur minimale annoncée (°C) : résolution et pose du capteur.
const ERREUR_MIN: f64 = 0.2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Modele {
    pub id: String,
    /// Température (°C) = `ecart` + `dehors` × dehors lissé + `soleil` × rayonnement lissé (W/m²).
    pub ecart: f64,
    pub dehors: f64,
    pub soleil: f64,
    pub mesures: usize,
    /// Erreur à 24 h (°C, moyenne quadratique) des prévisions refaites sur les jours passés ; et celle de
    /// « comme hier à la même heure » sur les mêmes instants. Absentes avant cinq jours de mesures.
    pub erreur_24h: Option<f64>,
    pub erreur_hier: Option<f64>,
}

/// Température prévue au quart d'heure `ts` : valeur probable et marge (P10 à P90).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub ts: i64,
    pub c: f64,
    pub marge: f64,
}

/// Dehors et rayonnement lissés, à chaque quart d'heure de la météo.
pub fn lisser(meteo: &BTreeMap<i64, PasMeteo>) -> BTreeMap<i64, [f64; 2]> {
    let n = meteo.len().min(JOUR);
    if n == 0 {
        return BTreeMap::new();
    }
    // Départ : la moyenne du premier jour.
    let premiers = meteo.values().take(n).fold([0.0; 2], |s, m| [s[0] + m.t2m, s[1] + m.ghi]);
    let mut x = premiers.map(|s| s / n as f64);
    let mut avant: Option<i64> = None;
    meteo
        .iter()
        .map(|(ts, m)| {
            let duree = avant.map_or(QUART, |a| ts - a) as f64 / 3600.0;
            avant = Some(*ts);
            let k = 1.0 - (-duree / LISSAGE_H).exp();
            x = [x[0] + k * (m.t2m - x[0]), x[1] + k * (m.ghi - x[1])];
            (*ts, x)
        })
        .collect()
}

/// Série lissée à l'inertie donnée (h), à chacun de ses instants ; départ : sa première valeur.
pub fn lisser_serie(v: &BTreeMap<i64, f64>, inertie_h: f64) -> BTreeMap<i64, f64> {
    let mut avant: Option<(i64, f64)> = None;
    v.iter()
        .map(|(ts, y)| {
            let x = avant.map_or(*y, |(t, x)| x + (1.0 - (-((ts - t) as f64) / 3600.0 / inertie_h).exp()) * (y - x));
            avant = Some((*ts, x));
            (*ts, x)
        })
        .collect()
}

/// Moindres carrés sur des lignes de quatre termes ; rien si elles ne les départagent pas.
pub fn resoudre<'a>(lignes: impl Iterator<Item = (&'a [f64], f64)>) -> Option<[f64; 4]> {
    let mut m = [[0.0; 5]; 4];
    for (x, y) in lignes {
        for i in 0..4 {
            (0..4).for_each(|j| m[i][j] += x[i] * x[j]);
            m[i][4] += x[i] * y;
        }
    }
    for i in 0..4 {
        let p = (i..4).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, p);
        if m[i][i].abs() < 1e-9 {
            return None;
        }
        let pivot = m[i];
        for (_, ligne) in m.iter_mut().enumerate().filter(|(k, _)| *k != i) {
            let f = ligne[i] / pivot[i];
            ligne.iter_mut().zip(pivot).for_each(|(a, b)| *a -= f * b);
        }
    }
    Some([0, 1, 2, 3].map(|i| m[i][4] / m[i][i]))
}

/// Moindres carrés de y sur (1, dehors, soleil) ; sans le soleil s'il ressort négatif ou indéterminé.
fn ajuster(points: &[([f64; 2], f64)]) -> Option<[f64; 3]> {
    let n = points.len() as f64;
    if points.len() < MESURES_MIN - AMORCE {
        return None;
    }
    let moy = points.iter().fold([0.0; 3], |s, (x, y)| [s[0] + x[0] / n, s[1] + x[1] / n, s[2] + y / n]);
    let (mut aa, mut bb, mut ab, mut ay, mut by) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (x, y) in points {
        let (a, b, y) = (x[0] - moy[0], x[1] - moy[1], y - moy[2]);
        aa += a * a;
        bb += b * b;
        ab += a * b;
        ay += a * y;
        by += b * y;
    }
    // Moins d'un demi-degré de variation dehors : rien à apprendre.
    if aa / n < 0.25 {
        return None;
    }
    let det = aa * bb - ab * ab;
    let (mut dehors, mut soleil) = if det > 0.05 * aa * bb { ((ay * bb - by * ab) / det, (by * aa - ay * ab) / det) } else { (ay / aa, 0.0) };
    if soleil < 0.0 {
        (dehors, soleil) = (ay / aa, 0.0);
    }
    let dehors = dehors.clamp(0.0, 1.2);
    Some([moy[2] - dehors * moy[0] - soleil * moy[1], dehors, soleil])
}

fn valeur(w: [f64; 3], x: [f64; 2]) -> f64 {
    w[0] + w[1] * x[0] + w[2] * x[1]
}

fn quadratique(v: &[f64]) -> Option<f64> {
    (v.len() >= JOUR / 4).then(|| (v.iter().map(|e| e * e).sum::<f64>() / v.len() as f64).sqrt())
}

/// Apprend une pièce sur ses quarts d'heure mesurés et la météo des mêmes jours.
pub fn apprendre(id: &str, mesures: &BTreeMap<i64, f64>, meteo: &BTreeMap<i64, PasMeteo>) -> Option<Modele> {
    let lisses = lisser(meteo);
    let debut = *lisses.keys().nth(AMORCE)?;
    let points: Vec<(i64, [f64; 2], f64)> = mesures.range(debut..).filter_map(|(ts, y)| Some((*ts, *lisses.get(ts)?, *y))).collect();
    let xy: Vec<([f64; 2], f64)> = points.iter().map(|(_, x, y)| (*x, *y)).collect();
    let w = ajuster(&xy)?;
    // Prévisions à 24 h refaites toutes les heures, avec ce qui était connu alors.
    let (mut erreurs, mut hier) = (Vec::new(), Vec::new());
    for i in (MESURES_MIN - AMORCE..points.len()).step_by(HEURE) {
        let (ts, x, y) = points[i];
        let cible = ts + JOUR as i64 * QUART;
        let (Some(y24), Some(x24), Some(w)) = (mesures.get(&cible), lisses.get(&cible), ajuster(&xy[..i])) else {
            continue;
        };
        erreurs.push(valeur(w, *x24) + (y - valeur(w, x)) * (-24.0 / RAPPEL_H).exp() - y24);
        hier.push(y - y24);
    }
    Some(Modele {
        id: id.into(),
        ecart: w[0],
        dehors: w[1],
        soleil: w[2],
        mesures: points.len(),
        erreur_24h: quadratique(&erreurs),
        erreur_hier: quadratique(&hier),
    })
}

/// Température des 24 prochaines heures, heure par heure, depuis la dernière mesure. `meteo` : jours
/// passés et prévus. Rien sans mesure fraîche ni erreur connue.
pub fn prevoir(m: &Modele, derniere: (i64, f64), meteo: &BTreeMap<i64, PasMeteo>, maintenant: i64) -> Vec<Point> {
    let Some(erreur) = m.erreur_24h else {
        return Vec::new();
    };
    if maintenant - derniere.0 > FRAICHEUR_S {
        return Vec::new();
    }
    let lisses = lisser(meteo);
    let w = [m.ecart, m.dehors, m.soleil];
    let Some(depart) = lisses.get(&derniere.0) else {
        return Vec::new();
    };
    let reste = derniere.1 - valeur(w, *depart);
    lisses
        .range(derniere.0 + 1..=derniere.0 + JOUR as i64 * QUART)
        .filter(|(ts, _)| (*ts - derniere.0) % (HEURE as i64 * QUART) == 0)
        .map(|(ts, x)| {
            let h = (ts - derniere.0) as f64 / 3600.0;
            // P10 à P90 : ± 1,28 écart type, qui grandit comme la racine du temps.
            Point { ts: *ts, c: valeur(w, *x) + reste * (-h / RAPPEL_H).exp(), marge: 1.28 * (erreur * (h / 24.0).sqrt()).max(ERREUR_MIN) }
        })
        .collect()
}

/// Ce que le dehors et le soleil n'expliquent pas (°C) : chauffage et apports de la maison, à chaque quart d'heure mesuré.
pub fn tenue(m: &Modele, mesures: &BTreeMap<i64, f64>, meteo: &BTreeMap<i64, PasMeteo>) -> BTreeMap<i64, f64> {
    let lisses = lisser(meteo);
    let debut = lisses.keys().nth(AMORCE).copied().unwrap_or(i64::MAX);
    mesures.range(debut..).filter_map(|(ts, y)| Some((*ts, y - valeur([0.0, m.dehors, m.soleil], *lisses.get(ts)?)))).collect()
}

/// Quarts d'heure d'un capteur qui n'écrit que ses changements : interpolés entre deux relevés, sans
/// combler un silence de plus de trois heures ni dépasser d'une heure le dernier.
pub fn par_quart(releves: &[(i64, f64)], fin: i64) -> BTreeMap<i64, f64> {
    let mut v = BTreeMap::new();
    let mut poser = |de: (i64, f64), a: (i64, f64)| {
        let mut ts = de.0 + (QUART - de.0.rem_euclid(QUART)) % QUART;
        while ts <= a.0.min(fin) {
            let part = if a.0 == de.0 { 0.0 } else { (ts - de.0) as f64 / (a.0 - de.0) as f64 };
            v.insert(ts, de.1 + part * (a.1 - de.1));
            ts += QUART;
        }
    };
    for p in releves.windows(2).filter(|p| p[1].0 - p[0].0 <= FRAICHEUR_S) {
        poser(p[0], p[1]);
    }
    if let Some(d) = releves.last() {
        poser(*d, (d.0 + 3600, d.1));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meteo(n: i64) -> BTreeMap<i64, PasMeteo> {
        (1..=n)
            .map(|i| {
                let h = (i * QUART) as f64 / 3600.0;
                let jour = (h / 24.0 * std::f64::consts::TAU).sin();
                let t2m = 8.0 + 3.0 * jour + 2.0 * (h / 110.0).sin();
                (
                    i * QUART,
                    PasMeteo { ts: i * QUART, ghi: 300.0 * jour.max(0.0) * (1.0 + 0.5 * (h / 70.0).cos()), dni: 0.0, dhi: 0.0, t2m, vent: 0.0 },
                )
            })
            .collect()
    }

    /// Une pièce qui suit exactement le modèle, avec un petit bruit alterné.
    fn piece(m: &BTreeMap<i64, PasMeteo>, jusque: i64) -> BTreeMap<i64, f64> {
        lisser(m)
            .into_iter()
            .filter(|(ts, _)| *ts <= jusque)
            .map(|(ts, x)| (ts, 6.0 + 0.9 * x[0] + 0.004 * x[1] + if ts / QUART % 2 == 0 { 0.05 } else { -0.05 }))
            .collect()
    }

    #[test]
    fn apprend_et_prevoit() {
        let m = meteo(11 * 96);
        let fin = 10 * 86_400;
        let p = piece(&m, fin);
        let a = apprendre("chambre", &p, &m).unwrap();
        assert!((a.dehors - 0.9).abs() < 0.03 && (a.soleil - 0.004).abs() < 0.001 && (a.ecart - 6.0).abs() < 0.3, "{a:?}");
        assert!(a.erreur_24h.unwrap() < 0.5 * a.erreur_hier.unwrap(), "{a:?}");
        let v = prevoir(&a, (fin, p[&fin]), &m, fin + 600);
        assert_eq!((v.len(), v[0].ts, v[23].ts), (24, fin + 3600, fin + 86_400));
        let vrai = lisser(&m)[&(fin + 86_400)];
        assert!((v[23].c - (6.0 + 0.9 * vrai[0] + 0.004 * vrai[1])).abs() < 0.1);
        assert!(v[0].marge <= v[23].marge && v[0].marge >= 1.28 * ERREUR_MIN);
        // Capteur muet depuis plus de trois heures : pas de prévision.
        assert!(prevoir(&a, (fin, 14.0), &m, fin + FRAICHEUR_S + 1).is_empty());
    }

    #[test]
    fn peu_de_mesures() {
        let m = meteo(11 * 96);
        assert_eq!(apprendre("x", &piece(&m, 3 * 86_400), &m), None, "moins de quatre jours");
        let a = apprendre("x", &piece(&m, 4 * 86_400 + 7200), &m).unwrap();
        assert!(a.erreur_24h.is_none() && prevoir(&a, (4 * 86_400, 12.0), &m, 4 * 86_400).is_empty(), "erreur pas encore connue : rien d'annoncé");
        // Dehors constant : rien à apprendre.
        let plat: BTreeMap<i64, PasMeteo> = m.into_iter().map(|(t, p)| (t, PasMeteo { t2m: 8.0, ghi: 0.0, ..p })).collect();
        assert_eq!(apprendre("x", &piece(&plat, 10 * 86_400), &plat), None);
    }

    #[test]
    fn releves_en_quarts() {
        let v = par_quart(&[(100, 10.0), (1900, 12.0), (1900 + 4 * 3600, 20.0)], 20_000);
        // Interpolé jusqu'au deuxième relevé, silence de quatre heures laissé vide, une heure après le dernier.
        assert_eq!(v.keys().copied().collect::<Vec<_>>(), [900, 1800, 17_100, 18_000, 18_900, 19_800]);
        assert!((v[&900] - (10.0 + 2.0 * 800.0 / 1800.0)).abs() < 1e-9 && v[&17_100] == 20.0);
        assert!(par_quart(&[], 1000).is_empty());
    }
}
