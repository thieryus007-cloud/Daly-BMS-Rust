//! « Et si » : une année refaite, quart d'heure par quart d'heure, avec le ciel des douze derniers
//! mois, les panneaux et la maison d'aujourd'hui ; puis la même année avec des panneaux ou une
//! batterie de plus, une autre consommation, une autre heure de chauffe. Estimation : la maison y
//! consomme toute l'année comme ces dernières semaines, chauffage corrigé par la température.

use serde::Serialize;

/// Un quart d'heure de l'année, commun à tous les essais.
#[derive(Debug, Clone, Copy)]
pub struct Quart {
    /// Année × 12 + mois (0 à 11), et jour : pour les totaux.
    pub mois: i32,
    pub jour: i32,
    /// Quart d'heure local, de 0 à 95.
    pub rang: usize,
    pub pv_w: f64,
    /// Production d'un kWc de panneaux neufs (W).
    pub neuf_w: f64,
    /// Consommation sans le chauffe-eau (W).
    pub conso_w: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Maison {
    pub capacite_wh: f64,
    pub reserve_pct: f64,
    pub charge_max_w: f64,
    pub rendement_charge: f64,
    pub rendement_decharge: f64,
    pub chauffe_w: f64,
    pub chauffe_quarts: usize,
    pub chauffe_h: usize,
    pub panneaux_kwc: f64,
}

/// Totaux d'un mois ou de l'année. `manque` : énergie qu'il aurait fallu trouver ailleurs pour ne pas
/// descendre sous la réserve ; `perdu` : soleil sans emploi, batterie pleine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Bilan {
    pub pv_kwh: f64,
    pub conso_kwh: f64,
    pub manque_kwh: f64,
    pub perdu_kwh: f64,
    pub jours_manque: usize,
    pub jours_pleins: usize,
    pub soc_min_pct: f64,
}

impl Bilan {
    fn ajouter(&mut self, o: &Bilan) {
        self.pv_kwh += o.pv_kwh;
        self.conso_kwh += o.conso_kwh;
        self.manque_kwh += o.manque_kwh;
        self.perdu_kwh += o.perdu_kwh;
        self.jours_manque += o.jours_manque;
        self.jours_pleins += o.jours_pleins;
        self.soc_min_pct = self.soc_min_pct.min(o.soc_min_pct);
    }

    pub fn arrondi(self) -> Bilan {
        let r = |x: f64| (x * 10.0).round() / 10.0;
        Bilan { pv_kwh: r(self.pv_kwh), conso_kwh: r(self.conso_kwh), manque_kwh: r(self.manque_kwh), perdu_kwh: r(self.perdu_kwh), soc_min_pct: r(self.soc_min_pct), ..self }
    }
}

/// Énergie manquante d'un jour en dessous de laquelle le jour ne compte pas comme « à court ».
const MANQUE_MIN_KWH: f64 = 0.5;
const PLEINE_PCT: f64 = 99.0;

/// Totaux de chaque mois. L'année tourne deux fois : la première donne la charge de départ.
pub fn simuler(m: &Maison, quarts: &[Quart]) -> Vec<(i32, Bilan)> {
    let mut e = 0.5 * m.capacite_wh;
    un_tour(m, quarts, &mut e);
    let mut mois: Vec<(i32, Bilan)> = Vec::new();
    for (k, b) in un_tour(m, quarts, &mut e) {
        match mois.last_mut().filter(|(x, _)| *x == k) {
            Some((_, t)) => t.ajouter(&b),
            None => mois.push((k, b)),
        }
    }
    // Une année commencée en milieu de mois finit dans le même mois : ses deux bouts n'en font qu'un.
    if mois.len() == 13 {
        let (_, fin) = mois.remove(12);
        mois[0].1.ajouter(&fin);
    }
    mois
}

/// Un passage sur l'année, jour par jour ; `e` : énergie dans la batterie (Wh).
fn un_tour(m: &Maison, quarts: &[Quart], e: &mut f64) -> Vec<(i32, Bilan)> {
    let reserve = m.reserve_pct / 100.0 * m.capacite_wh;
    let vide = Bilan { soc_min_pct: 100.0, ..Default::default() };
    let mut jours = Vec::new();
    let mut cle = None;
    let (mut b, mut haut) = (vide, 0.0_f64);
    let clore = |b: &mut Bilan, haut: f64| {
        b.jours_manque = usize::from(b.manque_kwh >= MANQUE_MIN_KWH);
        b.jours_pleins = usize::from(haut >= PLEINE_PCT);
    };
    for q in quarts {
        if cle != Some((q.mois, q.jour)) {
            if let Some((mois, _)) = cle {
                clore(&mut b, haut);
                jours.push((mois, b));
            }
            (cle, b, haut) = (Some((q.mois, q.jour)), vide, 0.0);
        }
        let pv = (q.pv_w + q.neuf_w * m.panneaux_kwc) * 0.25;
        let debut = m.chauffe_h * 4;
        let chauffe = if (debut..debut + m.chauffe_quarts).contains(&q.rang) { m.chauffe_w } else { 0.0 };
        let conso = (q.conso_w + chauffe) * 0.25;
        let solde = pv - conso;
        if solde >= 0.0 {
            let pris = solde.min(m.charge_max_w * 0.25).min((m.capacite_wh - *e).max(0.0) / m.rendement_charge);
            *e += pris * m.rendement_charge;
            b.perdu_kwh += (solde - pris) / 1000.0;
        } else {
            let donne = (-solde).min((*e - reserve).max(0.0) * m.rendement_decharge);
            *e -= donne / m.rendement_decharge;
            b.manque_kwh += (-solde - donne) / 1000.0;
        }
        b.pv_kwh += pv / 1000.0;
        b.conso_kwh += conso / 1000.0;
        let soc = 100.0 * *e / m.capacite_wh;
        b.soc_min_pct = b.soc_min_pct.min(soc);
        haut = haut.max(soc);
    }
    if let Some((mois, _)) = cle {
        clore(&mut b, haut);
        jours.push((mois, b));
    }
    jours
}

/// Somme des mois.
pub fn total(mois: &[(i32, Bilan)]) -> Bilan {
    let mut t = Bilan { soc_min_pct: 100.0, ..Default::default() };
    mois.iter().for_each(|(_, b)| t.ajouter(b));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Soixante jours : 4 kW de soleil pendant `h` heures autour de midi, 500 W jour et nuit.
    fn jours(h: usize) -> Vec<Quart> {
        (0..60 * 96)
            .map(|i| {
                let rang = i % 96;
                let soleil = (48 - 2 * h..48 + 2 * h).contains(&rang);
                Quart { mois: 24_300 + (i / 96 / 30) as i32, jour: (i / 96) as i32, rang, pv_w: if soleil { 4000.0 } else { 0.0 }, neuf_w: if soleil { 500.0 } else { 0.0 }, conso_w: 500.0 }
            })
            .collect()
    }

    fn maison() -> Maison {
        Maison { capacite_wh: 20_000.0, reserve_pct: 20.0, charge_max_w: 10_000.0, rendement_charge: 1.0, rendement_decharge: 1.0, chauffe_w: 0.0, chauffe_quarts: 0, chauffe_h: 12, panneaux_kwc: 0.0 }
    }

    /// 16 kWh produits, 12 consommés : rien ne manque et 4 kWh par jour se perdent ; l'énergie se conserve.
    #[test]
    fn trop_de_soleil() {
        let m = simuler(&maison(), &jours(4));
        let t = total(&m);
        assert_eq!((m.len(), t.jours_manque, t.jours_pleins), (2, 0, 60));
        assert!((t.perdu_kwh - 240.0).abs() < 0.5 && t.manque_kwh == 0.0, "{t:?}");
        assert!((t.pv_kwh - t.conso_kwh - t.perdu_kwh).abs() < 0.5);
    }

    /// 8 kWh produits, 12 consommés : il manque 4 kWh par jour. Une batterie de plus n'y change rien,
    /// un kWc de plus en ramène 1.
    #[test]
    fn pas_assez_de_soleil() {
        let q = jours(2);
        let t = total(&simuler(&maison(), &q));
        assert!((t.manque_kwh - 240.0).abs() < 0.5 && t.jours_manque == 60 && (t.soc_min_pct - 20.0).abs() < 1e-6, "{t:?}");
        let grande = total(&simuler(&Maison { capacite_wh: 40_000.0, ..maison() }, &q));
        assert!((grande.manque_kwh - 240.0).abs() < 0.5, "{grande:?}");
        let panneaux = total(&simuler(&Maison { panneaux_kwc: 1.0, ..maison() }, &q));
        assert!((panneaux.manque_kwh - 180.0).abs() < 0.5, "{panneaux:?}");
    }

    /// Chauffer la nuit passe par la batterie, chauffer à midi non : avec des rendements réels, la nuit
    /// coûte plus.
    #[test]
    fn heure_de_chauffe() {
        let m = |chauffe_h| Maison { rendement_charge: 0.95, rendement_decharge: 0.95, chauffe_w: 1000.0, chauffe_quarts: 8, chauffe_h, ..maison() };
        let (midi, nuit) = (total(&simuler(&m(12), &jours(3))), total(&simuler(&m(2), &jours(3))));
        assert!((midi.conso_kwh - nuit.conso_kwh).abs() < 1e-6 && nuit.manque_kwh > midi.manque_kwh + 5.0, "{midi:?} {nuit:?}");
        assert!(simuler(&maison(), &[]).is_empty());
        // Treize mois entamés : douze rendus, aucun jour perdu.
        let an: Vec<Quart> = jours(4).iter().map(|q| Quart { mois: 24_300 + q.jour / 5, ..*q }).collect();
        let douze = simuler(&maison(), &[an.clone(), an[..5 * 96].iter().map(|q| Quart { mois: 24_312, jour: 99, ..*q }).collect()].concat());
        assert_eq!((douze.len(), douze[0].0), (12, 24_300));
        assert!((total(&douze).pv_kwh - 65.0 * 16.0).abs() < 1e-6);
    }
}
