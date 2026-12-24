//! Modèles de prévision : production de chaque champ PV (irradiance dans le plan du champ,
//! température de cellule, coefficient recalé), talon et charges pilotées (profils par quart
//! d'heure local), bandes P10/P50/P90.

use std::collections::BTreeMap;

use chrono::{Datelike, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

use crate::soleil::{self, Orientation};
use crate::sources::{PasMeteo, QUART};

/// Coefficient de température des modules (par °C au-dessus de 25 °C).
const ALPHA: f64 = 0.004;
/// Points de recalage minimum (4 heures de jour).
const MIN_POINTS: usize = 16;
/// Quarts d'heure de jour (GHI > 50 W/m²) nécessaires pour estimer l'orientation.
const MIN_POINTS_ORIENTATION: usize = 48;
/// Orientation par défaut, en attendant assez de points ou une saisie.
pub const ORIENTATION_DEFAUT: Orientation = Orientation { inclinaison: 30.0, azimut: 0.0 };
/// Une orientation estimée remplace celle par défaut si elle réduit l'écart de plus de 10 %.
const GAIN_ORIENTATION: f64 = 0.9;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Bande {
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
}

impl Bande {
    pub fn plus(self, o: Bande) -> Bande {
        Bande { p10: self.p10 + o.p10, p50: self.p50 + o.p50, p90: self.p90 + o.p90 }
    }
}

/// Modèle recalé d'un champ PV.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModeleChamp {
    pub id: String,
    /// W produits par W/m² reçu dans le plan du champ (corrigé de la température).
    pub k: f64,
    pub orientation: Orientation,
    /// `saisie` (configuration), `estimee` (historique) ou `defaut` (30°, plein sud).
    pub orientation_source: String,
    pub puissance_max_w: Option<f64>,
    /// Points de recalage retenus.
    pub points: usize,
    /// Erreur quadratique relative du recalage (écart type / moyenne).
    pub erreur_relative: f64,
    /// Quantiles du rapport réel / modèle (météo observée), pour la bande.
    pub rapport: Bande,
    pub recale_ts: i64,
}

/// Irradiance dans le plan d'un champ et température de cellule pour un quart d'heure.
pub fn irradiance(m: &PasMeteo, o: Orientation, latitude: f64, longitude: f64) -> f64 {
    // Position du soleil au milieu du quart d'heure.
    let p = soleil::position((m.ts - QUART / 2) as f64, latitude, longitude);
    soleil::plan_du_champ(m.ghi, m.dni, m.dhi, p, o, soleil::jour_annee(m.ts))
}

fn effective(poa: f64, m: &PasMeteo) -> f64 {
    let t_cellule = m.t2m + poa / (25.0 + 6.84 * m.vent.max(0.0));
    poa * (1.0 - ALPHA * (t_cellule - 25.0))
}

impl ModeleChamp {
    pub fn puissance(&self, m: &PasMeteo, latitude: f64, longitude: f64) -> f64 {
        let p = self.k * effective(irradiance(m, self.orientation, latitude, longitude), m);
        let p = p.max(0.0);
        self.puissance_max_w.map_or(p, |x| p.min(x))
    }

    pub fn bande(&self, p50: f64, rapport: Bande) -> Bande {
        let haut = self.puissance_max_w.unwrap_or(f64::INFINITY);
        Bande { p10: (p50 * rapport.p10).max(0.0), p50, p90: (p50 * rapport.p90).min(haut).max(p50) }
    }
}

/// Un point de recalage : météo observée du quart d'heure et puissance réelle du champ.
pub struct PointPv {
    pub meteo: PasMeteo,
    pub reel: f64,
}

/// Recalage d'un champ : orientation (donnée ou cherchée sur une grille) et coefficient `k`
/// par moindres carrés, puis une passe robuste qui écarte les points à plus de 2,5 écarts
/// absolus médians. Les points doivent exclure les quarts d'heure où les chargeurs peuvent
/// être bridés (batterie presque pleine).
pub fn recaler(
    id: &str,
    points: &[PointPv],
    latitude: f64,
    longitude: f64,
    orientation: Option<Orientation>,
    puissance_max_w: Option<f64>,
    maintenant: i64,
) -> Option<ModeleChamp> {
    let limite = puissance_max_w.map_or(f64::INFINITY, |x| 0.97 * x);
    // Quarts d'heure de jour exploitables, indépendamment de l'orientation essayée.
    let utiles = points.iter().filter(|p| p.reel < limite && p.meteo.ghi > 50.0).count();
    let estimer = orientation.is_none() && utiles >= MIN_POINTS_ORIENTATION;
    let candidates: Vec<Orientation> = match orientation {
        Some(o) => vec![o],
        None if estimer => std::iter::once(ORIENTATION_DEFAUT)
            .chain((0..=6).flat_map(|i| (-6..=6).map(move |a| Orientation { inclinaison: f64::from(i) * 10.0, azimut: f64::from(a) * 15.0 })))
            .collect(),
        None => vec![ORIENTATION_DEFAUT],
    };
    let mut meilleur: Option<ModeleChamp> = None;
    let mut defaut: Option<f64> = None;
    for o in candidates {
        let xy: Vec<(f64, f64)> = points
            .iter()
            .filter(|p| p.reel < limite)
            .map(|p| (effective(irradiance(&p.meteo, o, latitude, longitude), &p.meteo), p.reel))
            .filter(|(x, _)| *x > 50.0)
            .collect();
        let Some((k, retenus, erreur)) = moindres_carres_robustes(&xy) else { continue };
        let est_defaut = orientation.is_none() && o == ORIENTATION_DEFAUT;
        if est_defaut && defaut.is_none() {
            defaut = Some(erreur);
        }
        // Une orientation estimée doit battre nettement celle par défaut.
        let seuil = if est_defaut { f64::INFINITY } else { defaut.map_or(f64::INFINITY, |d| d * GAIN_ORIENTATION) };
        let accepte = est_defaut || orientation.is_some() || erreur < seuil;
        if accepte && meilleur.as_ref().is_none_or(|m| erreur < m.erreur_relative || m.orientation_source == "defaut" && !est_defaut) {
            let rapports: Vec<f64> = retenus.iter().filter(|(x, _)| k * x > 100.0).map(|(x, y)| y / (k * x)).collect();
            meilleur = Some(ModeleChamp {
                id: id.into(),
                k,
                orientation: o,
                orientation_source: if orientation.is_some() {
                    "saisie"
                } else if est_defaut {
                    "defaut"
                } else {
                    "estimee"
                }
                .into(),
                puissance_max_w,
                points: retenus.len(),
                erreur_relative: erreur,
                rapport: quantiles(&rapports).unwrap_or(Bande { p10: 0.6, p50: 1.0, p90: 1.2 }),
                recale_ts: maintenant,
            });
        }
    }
    meilleur
}

/// Pente, points retenus et erreur relative d'un recalage.
type Recalage = (f64, Vec<(f64, f64)>, f64);

fn moindres_carres_robustes(xy: &[(f64, f64)]) -> Option<Recalage> {
    if xy.len() < MIN_POINTS {
        return None;
    }
    let k0 = pente(xy)?;
    let mut residus: Vec<f64> = xy.iter().map(|(x, y)| (y - k0 * x).abs()).collect();
    residus.sort_by(f64::total_cmp);
    let mad = residus[residus.len() / 2].max(1.0);
    let retenus: Vec<(f64, f64)> = xy.iter().copied().filter(|(x, y)| (y - k0 * x).abs() <= 2.5 * mad * 1.4826).collect();
    if retenus.len() < MIN_POINTS {
        return None;
    }
    let k = pente(&retenus)?;
    let moyenne = retenus.iter().map(|(_, y)| y).sum::<f64>() / retenus.len() as f64;
    if moyenne <= 0.0 {
        return None;
    }
    let ecart = (retenus.iter().map(|(x, y)| (y - k * x).powi(2)).sum::<f64>() / retenus.len() as f64).sqrt();
    Some((k, retenus, ecart / moyenne))
}

fn pente(xy: &[(f64, f64)]) -> Option<f64> {
    let sxx: f64 = xy.iter().map(|(x, _)| x * x).sum();
    let sxy: f64 = xy.iter().map(|(x, y)| x * y).sum();
    (sxx > 0.0).then(|| (sxy / sxx).max(0.0))
}

/// Quantiles 10, 50 et 90 % (interpolation linéaire) ; `None` sous 5 valeurs.
pub fn quantiles(v: &[f64]) -> Option<Bande> {
    if v.len() < 5 {
        return None;
    }
    let mut s: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    s.sort_by(f64::total_cmp);
    let q = |p: f64| {
        let r = p * (s.len() - 1) as f64;
        let (i, f) = (r.floor() as usize, r - r.floor());
        s[i] + (s[(i + 1).min(s.len() - 1)] - s[i]) * f
    };
    Some(Bande { p10: q(0.1), p50: q(0.5), p90: q(0.9) })
}

/// Médiane et quantiles d'une liste courte (au moins une valeur).
fn bande_libre(v: &[f64]) -> Option<Bande> {
    if v.is_empty() {
        return None;
    }
    quantiles(v).or_else(|| {
        let mut s = v.to_vec();
        s.sort_by(f64::total_cmp);
        Some(Bande { p10: s[0], p50: s[s.len() / 2], p90: s[s.len() - 1] })
    })
}

/// Quart d'heure local (0 à 95) et jour de la semaine (0 = lundi) du quart qui finit à `ts`.
pub fn quart_local<Tz: TimeZone>(tz: &Tz, ts: i64) -> (usize, usize) {
    let d = tz.timestamp_opt(ts - QUART, 0).single().unwrap_or_else(|| tz.timestamp_opt(ts, 0).earliest().expect("instant"));
    ((d.hour() * 4 + d.minute() / 15) as usize, d.weekday().num_days_from_monday() as usize)
}

/// Profil d'une consommation par quart d'heure local : par jour de semaine quand il y a au
/// moins deux échantillons, sinon tous jours confondus.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profil {
    pub tous: Vec<Option<Bande>>,
    pub semaine: Vec<Vec<Option<Bande>>>,
    pub jours: usize,
}

impl Profil {
    pub fn apprendre<Tz: TimeZone>(tz: &Tz, serie: &BTreeMap<i64, f64>) -> Profil {
        let mut tous: Vec<Vec<f64>> = vec![Vec::new(); 96];
        let mut semaine: Vec<Vec<Vec<f64>>> = vec![vec![Vec::new(); 96]; 7];
        let mut jours = std::collections::BTreeSet::new();
        for (&ts, &v) in serie {
            let (q, j) = quart_local(tz, ts);
            tous[q].push(v);
            semaine[j][q].push(v);
            jours.insert(ts.div_euclid(86_400));
        }
        Profil {
            tous: tous.iter().map(|v| bande_libre(v)).collect(),
            semaine: semaine.iter().map(|j| j.iter().map(|v| if v.len() >= 2 { bande_libre(v) } else { None }).collect()).collect(),
            jours: jours.len(),
        }
    }

    pub fn prevoir<Tz: TimeZone>(&self, tz: &Tz, ts: i64) -> Option<Bande> {
        let (q, j) = quart_local(tz, ts);
        self.semaine.get(j).and_then(|s| s[q]).or_else(|| self.tous.get(q).copied().flatten())
    }
}

/// Degrés-heures de chauffage (base 18 °C) d'une suite de quarts d'heure.
pub fn degres_heures<'a>(t: impl Iterator<Item = &'a f64>) -> f64 {
    t.map(|x| (18.0 - x).max(0.0) * 0.25).sum()
}

/// Facteur appliqué au profil d'un chauffage : degrés-heures prévus sur la journée rapportés à
/// la moyenne des jours appris, borné à [0,5 ; 1,5].
pub fn facteur_climat(dh_prevus: f64, dh_moyens: f64) -> f64 {
    if dh_moyens < 1.0 { 1.0 } else { (dh_prevus / dh_moyens).clamp(0.5, 1.5) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::soleil::Position;

    const LAT: f64 = 45.0;
    const LON: f64 = 7.0;

    /// Journée claire synthétique : rayonnement cohérent avec la position du soleil.
    fn journee(debut: i64) -> Vec<PasMeteo> {
        (0..96)
            .map(|i| {
                let ts = debut + (i + 1) * QUART;
                let p: Position = soleil::position((ts - QUART / 2) as f64, LAT, LON);
                let cz = (p.zenith.to_radians()).cos().max(0.0);
                let dni = if cz > 0.05 { 800.0 * cz.powf(0.3) } else { 0.0 };
                let dhi = 80.0 * cz;
                PasMeteo { ts, ghi: dni * cz + dhi, dni, dhi, t2m: 10.0, vent: 1.0 }
            })
            .collect()
    }

    #[test]
    fn recalage_retrouve_k_et_orientation() {
        let vraie = Orientation { inclinaison: 30.0, azimut: -15.0 };
        let mut points = Vec::new();
        for j in 0..5 {
            for m in journee(1_797_984_000 + j * 86_400) {
                let reel = 4.2 * effective(irradiance(&m, vraie, LAT, LON), &m);
                if reel > 0.0 {
                    points.push(PointPv { meteo: m, reel: reel * if m.ts % 7 == 0 { 0.98 } else { 1.01 } });
                }
            }
        }
        let m = recaler("pv:essai", &points, LAT, LON, None, None, 0).unwrap();
        assert!((m.k - 4.2).abs() < 0.2, "{m:?}");
        assert!((m.orientation.inclinaison - 30.0).abs() <= 10.0 && (m.orientation.azimut + 15.0).abs() <= 15.0, "{m:?}");
        assert!(m.erreur_relative < 0.05);
        assert_eq!(m.orientation_source, "estimee");
        // Moins de 48 quarts d'heure de jour : orientation par défaut.
        let peu = recaler("pv:essai", &points[..40], LAT, LON, None, None, 0).unwrap();
        assert_eq!((peu.orientation, peu.orientation_source.as_str()), (ORIENTATION_DEFAUT, "defaut"));
        // Orientation imposée : seule candidate.
        let f = recaler("pv:essai", &points, LAT, LON, Some(vraie), Some(3000.0), 0).unwrap();
        assert!(f.orientation_source == "saisie" && (f.k - 4.2).abs() < 0.1);
        let midi = journee(1_797_984_000)[48];
        assert!(f.puissance(&midi, LAT, LON) <= 3000.0);
        // Trop peu de points.
        assert!(recaler("pv:essai", &points[..10], LAT, LON, None, None, 0).is_none());
    }

    #[test]
    fn quantiles_et_profil() {
        let b = quantiles(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0]).unwrap();
        assert_eq!((b.p10, b.p50, b.p90), (2.0, 6.0, 10.0));
        assert!(quantiles(&[1.0, 2.0]).is_none());
        let tz = chrono::FixedOffset::east_opt(3600).unwrap();
        // Deux jours : 100 W la nuit, 500 W à 12:00-12:15 locale (fin à 11:15 UTC).
        let mut s = BTreeMap::new();
        for j in 0..2 {
            let d = 1_797_984_000 + j * 86_400; // minuit UTC
            for i in 1..=96 {
                s.insert(d + i * QUART, if i == 45 { 500.0 } else { 100.0 });
            }
        }
        let p = Profil::apprendre(&tz, &s);
        assert_eq!(p.jours, 3);
        let midi = p.prevoir(&tz, 1_797_984_000 + 45 * QUART).unwrap();
        assert_eq!(midi.p50, 500.0);
        assert_eq!(p.prevoir(&tz, 1_797_984_000 + 10 * QUART).unwrap().p50, 100.0);
        assert_eq!(quart_local(&tz, 1_797_984_000 + 45 * QUART).0, 48);
    }

    #[test]
    fn climat() {
        assert_eq!(degres_heures([18.0, 14.0, 20.0].iter()), 1.0);
        assert_eq!(facteur_climat(30.0, 20.0), 1.5);
        assert_eq!(facteur_climat(10.0, 20.0), 0.5);
        assert_eq!(facteur_climat(10.0, 0.5), 1.0);
    }
}
