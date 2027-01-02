//! Usure de chaque batterie, mesurée sans la vider.
//!
//! Au repos, la tension d'une cellule LFP chute d'un coup vers deux tiers de charge : c'est le graphite qui change de
//! palier. Les ampères-heures entre la pleine charge et cette marche diminuent d'autant que du lithium est perdu, la
//! première cause d'usure de cette chimie. La mesure demande une pleine charge puis une décharge qui dépasse la marche
//! en cinq jours au plus : au-delà, l'erreur du courant compté l'emporte.
//!
//! Essayée sur les mesures d'octobre et de décembre 2026 : à 1,5 point de la capacité près d'une fois à l'autre. Ce
//! qu'aurait donné la batterie neuve n'est pas connu : l'usure se compte depuis la première mesure.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::config::Pack;
use crate::jauge::{ABERRANTE_V, PLEINE_V, REPOS};
use crate::sources::QUART;

const HEURES: f64 = QUART as f64 / 3600.0;
/// Tension de repos au milieu de la marche (V).
const MARCHE_V: f64 = 3.303;
const SUITE_S: i64 = 5 * 86_400;
/// Trou de mesures toléré (quarts d'heure) : le courant y est supposé inchangé.
const TROU: i64 = 8;
/// Décharge (part de la capacité) qui efface la tension laissée par une charge.
const DETENTE: f64 = 0.02;
/// Quarts d'heure de repos exigés de chaque côté de la marche, et part admise du mauvais côté.
const COTE_MIN: usize = 8;
const MAL_CLASSES: f64 = 0.12;
/// Une mesure n'est jamais annoncée meilleure que ce qui se répète (part de la capacité).
const MARGE_MIN: f64 = 0.015;
/// Mesures réunies en une période, et temps entre deux périodes au-dessous duquel l'usure ne se voit pas (jours).
const PERIODE: i64 = 120;
pub const ECART_MIN: i64 = 180;
/// Une batterie est à remplacer quand elle a perdu cette part de sa capacité.
const FIN: f64 = 0.30;
const ANS_MAX: f64 = 30.0;

/// Ampères-heures entre la pleine charge du `jour` et la marche.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mesure {
    pub jour: NaiveDate,
    pub ah: f64,
    pub marge: f64,
}

/// Coupure qui sépare le mieux les repos au-dessus (vrai) de ceux au-dessous : (mal classés, dernier au-dessus, premier au-dessous).
fn coupure(points: &mut [(f64, bool)]) -> Option<(usize, f64, f64)> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Fautes si la coupure est avant le premier point : tous les « au-dessus » sont mal classés.
    let mut fautes = points.iter().filter(|p| p.1).count();
    let mut meilleure = (usize::MAX, 0, 0);
    for i in 0..=points.len() {
        if i > 0 {
            fautes = if points[i - 1].1 { fautes - 1 } else { fautes + 1 };
        }
        if fautes < meilleure.0 {
            meilleure = (fautes, i, i);
        } else if fautes == meilleure.0 {
            meilleure.2 = i;
        }
    }
    let (fautes, i, j) = meilleure;
    Some((fautes, points.get(i.checked_sub(1)?)?.0, points.get(j)?.0))
}

/// Mesures des quarts d'heure donnés, une par pleine charge suivie d'une décharge assez profonde ; `jour` : date locale d'un instant.
pub fn mesurer(p: &Pack, courants: &BTreeMap<i64, f64>, cellules: &BTreeMap<i64, f64>, jour: impl Fn(i64) -> NaiveDate) -> Vec<Mesure> {
    let c = p.capacite_ah;
    let mut mesures = Vec::new();
    // Décharge suivie : fin de la pleine charge, Ah sortis, repos relevés.
    let mut suite: Option<(i64, f64, Vec<(f64, bool)>)> = None;
    let (mut avant, mut repos, mut pleine, mut ressorti) = (None::<i64>, 0, 0, 0.0);
    let mut clore = |s: Option<(i64, f64, Vec<(f64, bool)>)>| {
        let Some((ts, _, mut points)) = s else { return };
        let dessus = points.iter().filter(|x| x.1).count();
        if dessus < COTE_MIN || points.len() - dessus < COTE_MIN {
            return;
        }
        if let Some((fautes, a, b)) = coupure(&mut points) {
            if (fautes as f64) <= MAL_CLASSES * points.len() as f64 {
                mesures.push(Mesure { jour: jour(ts), ah: (a + b) / 2.0, marge: ((b - a) / 2.0).max(MARGE_MIN * c) });
            }
        }
    };
    for (&ts, &i) in courants {
        let pas = avant.map_or(1, |t| (ts - t) / QUART);
        avant = Some(ts);
        if pas > TROU || suite.as_ref().is_some_and(|s| ts - s.0 > SUITE_S) {
            clore(suite.take());
        }
        if pas > 1 {
            (repos, pleine) = (0, 0);
        }
        let ah = i * HEURES * pas.min(TROU) as f64;
        if let Some(s) = &mut suite {
            s.1 -= ah;
        }
        ressorti = if i > 0.01 * c { 0.0 } else { ressorti - ah.min(0.0) };
        let calme = i.abs() < REPOS * c;
        repos = if calme { repos + 1 } else { 0 };
        let v = cellules.get(&ts).copied().filter(|v| *v < ABERRANTE_V);
        pleine = if calme && v.is_some_and(|v| v >= PLEINE_V) { pleine + 1 } else { 0 };
        if pleine >= 2 {
            // Encore pleine : la décharge n'a pas commencé.
            if suite.as_ref().is_some_and(|s| !s.2.is_empty()) {
                clore(suite.take());
            }
            suite = Some((ts, 0.0, Vec::new()));
        } else if let (Some(v), Some(s), true, true) = (v, &mut suite, repos >= 4, ressorti >= DETENTE * c) {
            s.2.push((s.1, v >= MARCHE_V));
        }
    }
    clore(suite);
    mesures
}

/// Ajoute des mesures ; celle d'une même pleine charge remplace la précédente (la décharge s'est poursuivie).
pub fn joindre(anciennes: &[Mesure], neuves: Vec<Mesure>) -> Vec<Mesure> {
    let mut v: BTreeMap<NaiveDate, Mesure> = anciennes.iter().map(|m| (m.jour, m.clone())).collect();
    v.extend(neuves.into_iter().map(|m| (m.jour, m)));
    v.into_values().collect()
}

/// Ce que disent les mesures. Sans `perte`, il n'y a encore qu'une période : rien à comparer.
#[derive(Debug, Clone, PartialEq)]
pub struct Usure {
    /// Première période : jour moyen, Ah, marge.
    pub reference: (NaiveDate, f64, f64),
    /// Points de capacité perdus depuis, et marge.
    pub perte: Option<(f64, f64)>,
    /// La batterie ne sera pas à remplacer avant ce jour, et sa date probable si l'usure dépasse déjà la marge.
    pub pas_avant: Option<NaiveDate>,
    pub vers: Option<NaiveDate>,
}

/// Moyenne pondérée d'une période : jour, Ah, marge.
fn periode(l: &[&Mesure], c: f64) -> Option<(NaiveDate, f64, f64)> {
    let p: f64 = l.iter().map(|m| m.marge.powi(-2)).sum();
    let premier = l.first()?.jour;
    let ah = l.iter().map(|m| m.ah * m.marge.powi(-2)).sum::<f64>() / p;
    let jours = l.iter().map(|m| (m.jour - premier).num_days() as f64 * m.marge.powi(-2)).sum::<f64>() / p;
    Some((premier + chrono::Duration::days(jours.round() as i64), ah, p.powf(-0.5).max(0.01 * c)))
}

pub fn bilan(mesures: &[Mesure], capacite_ah: f64) -> Option<Usure> {
    let c = capacite_ah;
    let (premier, dernier) = (mesures.first()?.jour, mesures.last()?.jour);
    let (debut, recent): (Vec<_>, Vec<_>) = (
        mesures.iter().filter(|m| (m.jour - premier).num_days() <= PERIODE).collect(),
        mesures.iter().filter(|m| (dernier - m.jour).num_days() <= PERIODE).collect(),
    );
    let (reference, recent) = (periode(&debut, c)?, periode(&recent, c)?);
    let jours = (recent.0 - reference.0).num_days();
    if jours < ECART_MIN {
        return Some(Usure { reference, perte: None, pas_avant: None, vers: None });
    }
    let (perte, marge) = (reference.1 - recent.1, reference.2.hypot(recent.2));
    let ans = jours as f64 / 365.25;
    let date = |par_an: f64| reference.0 + chrono::Duration::days((365.25 * (FIN * c / par_an.max(1e-9)).min(ANS_MAX)) as i64);
    Some(Usure {
        reference,
        perte: Some((100.0 * perte / c, 100.0 * marge / c)),
        pas_avant: Some(date((perte.max(0.0) + marge) / ans)),
        vers: (perte > marge).then(|| date(perte / ans)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> Pack {
        toml::from_str("id='bms-1'\nnom='Batterie 1'\ncourant='i'\ncellule='v'\naffichee='s'\ncapacite_ah=320.0\nmarche_pct=68.0").unwrap()
    }
    fn j(a: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, d).unwrap()
    }
    fn jour(ts: i64) -> NaiveDate {
        chrono::DateTime::from_timestamp(ts, 0).unwrap().date_naive()
    }
    /// Batterie dont la marche est à `marche` Ah sous la pleine : pleine deux heures, puis `heures` de faible décharge à `a`.
    fn decharge(marche: f64, a: f64, heures: i64, trou: i64) -> (BTreeMap<i64, f64>, BTreeMap<i64, f64>) {
        let (mut i, mut v, mut sortis) = (BTreeMap::new(), BTreeMap::new(), 0.0);
        for q in 1..=(8 + heures * 4) {
            let ts = q * QUART;
            let courant = if q <= 8 { 0.5 } else { -a };
            sortis += if q <= 8 { 0.0 } else { a * HEURES };
            if trou > 0 && (40..40 + trou).contains(&q) {
                continue;
            }
            i.insert(ts, courant);
            v.insert(ts, if q <= 8 { 3.47 } else if sortis < marche { 3.325 } else { 3.28 });
        }
        (i, v)
    }

    #[test]
    fn distance_de_la_pleine_a_la_marche() {
        let (i, v) = decharge(96.0, 4.0, 30, 0);
        let m = mesurer(&pack(), &i, &v, jour);
        assert_eq!(m.len(), 1);
        assert!((m[0].ah - 96.0).abs() <= 1.0 && (m[0].marge - 4.8).abs() < 1e-9 && m[0].jour == j(1970, 1, 1), "{m:?}");
        // Un trou d'une heure est comblé ; un trou de trois heures arrête la mesure.
        let (i, v) = decharge(96.0, 4.0, 30, 4);
        assert!((mesurer(&pack(), &i, &v, jour)[0].ah - 96.0).abs() <= 1.5);
        let (i, v) = decharge(96.0, 4.0, 30, 12);
        assert!(mesurer(&pack(), &i, &v, jour).is_empty());
    }

    #[test]
    fn pas_de_mesure_sans_la_marche_ni_apres_cinq_jours() {
        let (i, v) = decharge(96.0, 4.0, 22, 0);
        assert!(mesurer(&pack(), &i, &v, jour).is_empty(), "88 Ah sortis : la marche n'est pas atteinte");
        let (i, v) = decharge(96.0, 0.7, 200, 0);
        assert!(mesurer(&pack(), &i, &v, jour).is_empty(), "marche après 137 h");
        let (i, v) = decharge(96.0, 12.0, 20, 0);
        assert!(mesurer(&pack(), &i, &v, jour).is_empty(), "jamais au repos");
    }

    #[test]
    fn une_mesure_par_pleine_charge() {
        let a = Mesure { jour: j(2026, 10, 24), ah: 90.0, marge: 5.0 };
        let b = Mesure { jour: j(2026, 12, 8), ah: 95.0, marge: 5.0 };
        let b2 = Mesure { ah: 96.0, ..b.clone() };
        assert_eq!(joindre(&[a.clone(), b], vec![b2.clone()]), vec![a, b2]);
    }

    #[test]
    fn usure_et_remplacement() {
        let m = |d, ah| Mesure { jour: d, ah, marge: 4.8 };
        let debut = [m(j(2026, 10, 24), 90.6), m(j(2026, 12, 8), 95.4)];
        let u = bilan(&debut, 320.0).unwrap();
        assert!((u.reference.1 - 93.0).abs() < 0.01 && u.perte.is_none() && u.pas_avant.is_none(), "une seule période : {u:?}");
        // Un an après, 2 Ah de moins : dans la marge, seule la borne est connue.
        let mut un_an = debut.to_vec();
        un_an.push(m(j(2027, 11, 20), 91.0));
        let u = bilan(&un_an, 320.0).unwrap();
        let (perte, marge) = u.perte.unwrap();
        assert!((perte - 0.63).abs() < 0.01 && marge > 1.5 && u.vers.is_none() && u.pas_avant.unwrap() > j(2036, 1, 1), "{u:?}");
        // Cinq ans après, 10 % de perdus : la fin est vers quinze ans.
        let mut cinq = debut.to_vec();
        cinq.extend([m(j(2031, 11, 10), 61.0), m(j(2031, 12, 20), 61.0)]);
        let u = bilan(&cinq, 320.0).unwrap();
        assert!((u.perte.unwrap().0 - 10.0).abs() < 0.1);
        assert!((2040..=2043).contains(&chrono::Datelike::year(&u.vers.unwrap())) && u.pas_avant.unwrap() < u.vers.unwrap(), "{u:?}");
        assert!(bilan(&[], 320.0).is_none());
    }
}
