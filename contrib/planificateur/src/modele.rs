//! Modèles de prévision : production de chaque champ PV (irradiance dans le plan du champ,
//! température de cellule, coefficient recalé), talon et charges pilotées (profils par quart
//! d'heure local), bandes P10/P50/P90.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

use crate::soleil::{self, Orientation, Position};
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
/// Case du masque d'horizon : azimut et hauteur du soleil, en degrés.
const CASE_AZIMUT: f64 = 5.0;
const CASE_HAUTEUR: f64 = 2.0;
/// Une case passe à l'ombre vue ainsi au moins deux jours distincts (une matinée de brouillard
/// ne fait pas un relief) et au moins deux fois plus souvent qu'au soleil ; elle passe au soleil
/// vue au soleil au moins deux fois et plus souvent qu'à l'ombre. Sinon elle garde son état.
const JOURS_OMBRE: usize = 2;
/// Direct attendu minimal pour juger un quart d'heure : 50 W/m² dans le plan et 30 % du total.
const DIRECT_MIN_WM2: f64 = 50.0;
const DIRECT_MIN_PART: f64 = 0.3;
/// Étendue de la fermeture d'une case à l'ombre vers le lever ou le coucher (cases d'azimut).
const CLOTURE_CASES: i32 = 6;
/// Facteur du diffus : au moins 20 quarts d'heure cachés avec 30 W/m² de diffus dans le plan.
const MIN_POINTS_DIFFUS: usize = 20;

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
    /// Masque d'horizon appris (vide avant le premier apprentissage).
    #[serde(default)]
    pub horizon: Horizon,
}

/// Masque d'horizon d'un champ (relief, obstacles), appris sur l'historique : cases (azimut,
/// hauteur du soleil) où le rayonnement direct ne l'atteint pas, et part du diffus qu'il reçoit
/// alors. Il suit la position du soleil, donc la saison. Comme derrière une montagne, le soleil
/// caché l'après-midi le reste jusqu'au coucher, et celui caché le matin l'était depuis le
/// lever : une case à l'ombre cache aussi les positions plus basses et plus loin du sud du même
/// côté (sur 30° d'azimut au plus), sauf les cases vues au soleil.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Horizon {
    /// Cases à l'ombre : (azimut / 5°, hauteur / 2°), arrondis vers le bas.
    pub ombre: BTreeSet<(i32, i32)>,
    /// Cases vues au soleil.
    #[serde(default)]
    pub soleil: BTreeSet<(i32, i32)>,
    /// Facteur du diffus quand le soleil est caché (part du ciel que le relief laisse voir).
    #[serde(default = "un")]
    pub diffus: f64,
    /// Cases jugées au dernier apprentissage (à l'ombre ou au soleil).
    pub jugees: usize,
}

fn un() -> f64 {
    1.0
}

impl Default for Horizon {
    fn default() -> Self {
        Self { ombre: BTreeSet::new(), soleil: BTreeSet::new(), diffus: 1.0, jugees: 0 }
    }
}

fn case(p: Position) -> (i32, i32) {
    ((p.azimut / CASE_AZIMUT).floor() as i32, (p.hauteur() / CASE_HAUTEUR).floor() as i32)
}

impl Horizon {
    /// Soleil levé mais caché par le relief.
    pub fn cache(&self, p: Position) -> bool {
        if p.zenith >= 90.0 {
            return false;
        }
        let (a, h) = case(p);
        if self.soleil.contains(&(a, h)) {
            return false;
        }
        self.ombre.iter().any(|&(ao, ho)| ho >= h && if ao >= 0 { (ao..=ao + CLOTURE_CASES).contains(&a) } else { (ao - CLOTURE_CASES..=ao).contains(&a) })
    }

    /// Profil lisible : pour chaque azimut (degrés, début de case), hauteur sous laquelle le
    /// soleil est caché (haut de la plus haute case à l'ombre).
    pub fn profil(&self) -> Vec<(f64, f64)> {
        let mut v: BTreeMap<i32, i32> = BTreeMap::new();
        for (a, h) in &self.ombre {
            let e = v.entry(*a).or_insert(*h);
            *e = (*e).max(*h);
        }
        v.into_iter().map(|(a, h)| (f64::from(a) * CASE_AZIMUT, f64::from(h + 1) * CASE_HAUTEUR)).collect()
    }
}

/// Position du soleil au milieu du quart d'heure qui finit à `m.ts`.
fn soleil_du_quart(m: &PasMeteo, latitude: f64, longitude: f64) -> Position {
    soleil::position((m.ts - QUART / 2) as f64, latitude, longitude)
}

/// Irradiance dans le plan d'un champ pour un quart d'heure ; soleil derrière le relief :
/// diffus du ciel seul (ni direct ni circumsolaire), sol à l'ombre, par le facteur du diffus.
pub fn irradiance(m: &PasMeteo, o: Orientation, latitude: f64, longitude: f64, horizon: &Horizon) -> f64 {
    let p = soleil_du_quart(m, latitude, longitude);
    if horizon.cache(p) {
        return horizon.diffus * soleil::plan_du_champ(m.dhi, 0.0, m.dhi, p, o, soleil::jour_annee(m.ts));
    }
    soleil::plan_du_champ(m.ghi, m.dni, m.dhi, p, o, soleil::jour_annee(m.ts))
}

/// Irradiance dans le plan d'un champ avec le diffus seul (soleil supposé caché).
fn irradiance_diffuse(m: &PasMeteo, o: Orientation, latitude: f64, longitude: f64) -> f64 {
    soleil::plan_du_champ(m.dhi, 0.0, m.dhi, soleil_du_quart(m, latitude, longitude), o, soleil::jour_annee(m.ts))
}

fn effective(poa: f64, m: &PasMeteo) -> f64 {
    let t_cellule = m.t2m + poa / (25.0 + 6.84 * m.vent.max(0.0));
    poa * (1.0 - ALPHA * (t_cellule - 25.0))
}

impl ModeleChamp {
    pub fn puissance(&self, m: &PasMeteo, latitude: f64, longitude: f64) -> f64 {
        let p = self.k * effective(irradiance(m, self.orientation, latitude, longitude, &self.horizon), m);
        let p = p.max(0.0);
        self.puissance_max_w.map_or(p, |x| p.min(x))
    }

    /// Ce que reçoivent les panneaux (W/m²), corrigé de la température : la puissance vaut `k` fois ce nombre.
    pub fn recu(&self, m: &PasMeteo, latitude: f64, longitude: f64) -> f64 {
        effective(irradiance(m, self.orientation, latitude, longitude, &self.horizon), m).max(0.0)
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

/// Apprend le masque d'horizon d'un champ à partir d'un premier modèle sans masque (pente `k`,
/// orientation `o`) : un quart d'heure où le direct attendu compte est à l'ombre si le réel reste
/// plus près du diffus seul que du modèle complet. Les cases non tranchées gardent leur état de
/// `precedent`.
pub fn apprendre_horizon(points: &[PointPv], k: f64, o: Orientation, latitude: f64, longitude: f64, precedent: &Horizon) -> Horizon {
    let mut cases: BTreeMap<(i32, i32), (BTreeSet<i64>, usize, usize)> = BTreeMap::new();
    for p in points {
        let s = soleil_du_quart(&p.meteo, latitude, longitude);
        if s.zenith >= 90.0 {
            continue;
        }
        let complet = effective(irradiance(&p.meteo, o, latitude, longitude, &Horizon::default()), &p.meteo);
        let diffus = effective(irradiance_diffuse(&p.meteo, o, latitude, longitude), &p.meteo);
        let direct = complet - diffus;
        if direct < DIRECT_MIN_WM2 || direct < DIRECT_MIN_PART * complet {
            continue;
        }
        let c = cases.entry(case(s)).or_default();
        if p.reel < k * (diffus + 0.5 * direct) {
            c.0.insert(p.meteo.ts.div_euclid(86_400));
            c.1 += 1;
        } else {
            c.2 += 1;
        }
    }
    let mut h = precedent.clone();
    h.jugees = 0;
    for (c, (jours, ombre, soleil)) in cases {
        if jours.len() >= JOURS_OMBRE && ombre >= 2 * soleil {
            h.ombre.insert(c);
            h.soleil.remove(&c);
            h.jugees += 1;
        } else if soleil >= 2 && soleil > ombre {
            h.soleil.insert(c);
            h.ombre.remove(&c);
            h.jugees += 1;
        }
    }
    h
}

/// Facteur du diffus d'un champ quand le soleil est caché : médiane du réel sur le diffus
/// modélisé (pente `k`) des quarts d'heure cachés, borné à [0,2 ; 1,5].
pub fn apprendre_diffus(points: &[PointPv], k: f64, o: Orientation, latitude: f64, longitude: f64, h: &Horizon) -> Option<f64> {
    if k <= 0.0 {
        return None;
    }
    let mut r: Vec<f64> = points
        .iter()
        .filter(|p| h.cache(soleil_du_quart(&p.meteo, latitude, longitude)))
        .filter_map(|p| {
            let d = effective(irradiance_diffuse(&p.meteo, o, latitude, longitude), &p.meteo);
            (d >= 30.0).then(|| p.reel / (k * d))
        })
        .collect();
    if r.len() < MIN_POINTS_DIFFUS {
        return None;
    }
    mediane(&mut r).map(|x| x.clamp(0.2, 1.5))
}

/// Médiane (au moins une valeur).
pub fn mediane(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}

/// Recalage d'un champ avec son masque d'horizon : recalage avec le masque précédent, nouveau
/// masque appris sur ses écarts, recalage avec ce masque, puis facteur du diffus.
#[allow(clippy::too_many_arguments)]
pub fn recaler_avec_horizon(
    id: &str,
    points: &[PointPv],
    latitude: f64,
    longitude: f64,
    orientation: Option<Orientation>,
    puissance_max_w: Option<f64>,
    maintenant: i64,
    precedent: &Horizon,
) -> Option<ModeleChamp> {
    let m0 = recaler(id, points, latitude, longitude, orientation, puissance_max_w, maintenant, precedent)?;
    let mut h = apprendre_horizon(points, m0.k, m0.orientation, latitude, longitude, precedent);
    let mut m = recaler(id, points, latitude, longitude, orientation, puissance_max_w, maintenant, &h).unwrap_or(m0);
    h.diffus = apprendre_diffus(points, m.k, m.orientation, latitude, longitude, &h).unwrap_or(precedent.diffus);
    m.horizon = h;
    Some(m)
}

/// Recalage d'un champ : orientation (donnée ou cherchée sur une grille) et coefficient `k`
/// par moindres carrés sur les quarts d'heure où `horizon` ne cache pas le soleil, puis une
/// passe robuste qui écarte les points à plus de 2,5 écarts absolus médians. Les points doivent
/// exclure les quarts d'heure où les chargeurs peuvent être bridés (batterie presque pleine).
pub fn recaler(
    id: &str,
    points: &[PointPv],
    latitude: f64,
    longitude: f64,
    orientation: Option<Orientation>,
    puissance_max_w: Option<f64>,
    maintenant: i64,
    horizon: &Horizon,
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
            .filter(|p| p.reel < limite && !horizon.cache(soleil_du_quart(&p.meteo, latitude, longitude)))
            .map(|p| (effective(irradiance(&p.meteo, o, latitude, longitude, horizon), &p.meteo), p.reel))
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
                horizon: horizon.clone(),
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
                let reel = 4.2 * effective(irradiance(&m, vraie, LAT, LON, &Horizon::default()), &m);
                if reel > 0.0 {
                    points.push(PointPv { meteo: m, reel: reel * if m.ts % 7 == 0 { 0.98 } else { 1.01 } });
                }
            }
        }
        let m = recaler("pv:essai", &points, LAT, LON, None, None, 0, &Horizon::default()).unwrap();
        assert!((m.k - 4.2).abs() < 0.2, "{m:?}");
        assert!((m.orientation.inclinaison - 30.0).abs() <= 10.0 && (m.orientation.azimut + 15.0).abs() <= 15.0, "{m:?}");
        assert!(m.erreur_relative < 0.05);
        assert_eq!(m.orientation_source, "estimee");
        // Moins de 48 quarts d'heure de jour : orientation par défaut.
        let peu = recaler("pv:essai", &points[..40], LAT, LON, None, None, 0, &Horizon::default()).unwrap();
        assert_eq!((peu.orientation, peu.orientation_source.as_str()), (ORIENTATION_DEFAUT, "defaut"));
        // Orientation imposée : seule candidate.
        let f = recaler("pv:essai", &points, LAT, LON, Some(vraie), Some(3000.0), 0, &Horizon::default()).unwrap();
        assert!(f.orientation_source == "saisie" && (f.k - 4.2).abs() < 0.1);
        let midi = journee(1_797_984_000)[48];
        assert!(f.puissance(&midi, LAT, LON) <= 3000.0);
        // Trop peu de points.
        assert!(recaler("pv:essai", &points[..10], LAT, LON, None, None, 0, &Horizon::default()).is_none());
    }

    /// Production d'un champ dont le relief cache le soleil sous 15° de hauteur et laisse voir
    /// 60 % du ciel diffus.
    fn derriere_le_relief(m: &PasMeteo, o: Orientation, k: f64) -> f64 {
        let p = soleil::position((m.ts - QUART / 2) as f64, LAT, LON);
        let poa = if p.zenith < 90.0 && p.hauteur() < 15.0 {
            0.6 * soleil::plan_du_champ(m.dhi, 0.0, m.dhi, p, o, soleil::jour_annee(m.ts))
        } else {
            irradiance(m, o, LAT, LON, &Horizon::default())
        };
        k * effective(poa, m)
    }

    #[test]
    fn horizon_appris_coupe_le_direct() {
        let vraie = Orientation { inclinaison: 30.0, azimut: -15.0 };
        let debut = 1_797_984_000;
        // Six jours ; l'après-midi (après 13:00 UTC), seulement les deux premiers (batterie
        // pleine les autres jours).
        // Diffus d'un matin clair d'hiver : au moins 30 W/m².
        let ciel = |j: i64| journee(debut + j * 86_400).into_iter().map(|m| if m.ghi > 0.0 { PasMeteo { ghi: m.ghi + 30.0, dhi: m.dhi + 30.0, ..m } } else { m });
        let points: Vec<PointPv> = (0..6)
            .flat_map(ciel)
            .filter(|m| m.ts < debut + 2 * 86_400 || (m.ts - QUART).rem_euclid(86_400) < 13 * 3600)
            .map(|m| PointPv { meteo: m, reel: derriere_le_relief(&m, vraie, 4.2) })
            .filter(|p| p.reel > 0.0)
            .collect();
        let h0 = Horizon::default();
        // Orientation saisie, comme les champs du site.
        let sans = recaler("pv:essai", &points, LAT, LON, Some(vraie), None, 0, &h0).unwrap();
        let avec = recaler_avec_horizon("pv:essai", &points, LAT, LON, Some(vraie), None, 0, &h0).unwrap();
        let h = &avec.horizon;
        assert!((avec.k - 4.2).abs() < 0.2 && avec.erreur_relative < 0.05, "sans {sans:?}\navec {avec:?}");
        assert!(avec.erreur_relative < sans.erreur_relative && sans.k < 4.0, "sans {sans:?}\navec {avec:?}");
        assert!((h.diffus - 0.6).abs() < 0.1, "{h:?}");
        // Sur la course du soleil (six jours entiers) : caché entre 5° et 13° de hauteur, au
        // soleil au-dessus de 17°.
        let course: Vec<Position> = (0..6)
            .flat_map(|j| journee(debut + j * 86_400))
            .map(|m| soleil::position((m.ts - QUART / 2) as f64, LAT, LON))
            .filter(|p| p.zenith < 90.0)
            .collect();
        let hors: Vec<(i32, i32)> = course.iter().filter(|p| (5.0..13.0).contains(&p.hauteur()) && !h.cache(**p)).map(|p| case(*p)).collect();
        assert!(hors.is_empty(), "{hors:?} {h:?}");
        assert!(course.iter().filter(|p| p.hauteur() > 17.0).all(|p| !h.cache(*p)), "{h:?}");
        assert!(h.profil().iter().all(|(_, haut)| *haut <= 16.0), "{:?}", h.profil());
        // Le matin, le modèle suit le réel.
        let matin = points.iter().find(|p| soleil::position((p.meteo.ts - QUART / 2) as f64, LAT, LON).hauteur() < 8.0).unwrap();
        assert!((avec.puissance(&matin.meteo, LAT, LON) - matin.reel).abs() < 0.15 * matin.reel + 5.0, "{} {}", avec.puissance(&matin.meteo, LAT, LON), matin.reel);
        // Une seule journée d'ombre (brouillard) ne fait pas de relief.
        let un_jour: Vec<PointPv> = points.iter().filter(|p| p.meteo.ts < debut + 86_400).map(|p| PointPv { meteo: p.meteo, reel: p.reel }).collect();
        assert!(apprendre_horizon(&un_jour, sans.k, sans.orientation, LAT, LON, &h0).ombre.is_empty());
        // Fusion : une case jamais revue garde son état, une case vue au soleil est retirée.
        let midi = *course.iter().max_by(|a, b| a.hauteur().total_cmp(&b.hauteur())).unwrap();
        let precedent = Horizon { ombre: [(30, 1), case(midi)].into_iter().collect(), ..Horizon::default() };
        let fusion = apprendre_horizon(&points, sans.k, sans.orientation, LAT, LON, &precedent);
        assert!(fusion.ombre.contains(&(30, 1)) && !fusion.cache(midi) && fusion.soleil.contains(&case(midi)), "{fusion:?}");
        assert!(fusion.jugees > 0);
    }

    #[test]
    fn fermeture_du_masque() {
        let pos = |az: f64, haut: f64| Position { zenith: 90.0 - haut, azimut: az };
        // Ombre à 40-45° d'azimut, 12-14° de hauteur.
        let mut h = Horizon { ombre: [(8, 6)].into_iter().collect(), ..Horizon::default() };
        assert!(h.cache(pos(42.0, 13.0)) && h.cache(pos(42.0, 3.0)) && h.cache(pos(55.0, 8.0)) && h.cache(pos(74.0, 1.0)));
        assert!(!h.cache(pos(42.0, 15.0)) && !h.cache(pos(35.0, 8.0)) && !h.cache(pos(76.0, 1.0)) && !h.cache(pos(-50.0, 8.0)));
        assert!(!h.cache(pos(42.0, -1.0)));
        // Une case vue au soleil lève la fermeture pour elle seule.
        h.soleil.insert(case(pos(55.0, 8.0)));
        assert!(!h.cache(pos(55.0, 8.0)) && h.cache(pos(60.0, 8.0)));
        // Côté est, vers le lever.
        let e = Horizon { ombre: [(-9, 5)].into_iter().collect(), ..Horizon::default() };
        assert!(e.cache(pos(-43.0, 11.0)) && e.cache(pos(-60.0, 4.0)) && !e.cache(pos(-38.0, 8.0)) && !e.cache(pos(-43.0, 12.5)));
        assert_eq!(e.profil(), vec![(-45.0, 12.0)]);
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
