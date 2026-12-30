//! De la suite des cibles à « quelqu'un est là » : vrai aussitôt, faux après un délai sans personne, et inconnu tant
//! que le radar se tait. Un silence n'est jamais une absence.

use std::collections::VecDeque;

/// Le nombre de personnes suit ce que le radar a vu sur ce temps, pas un passage isolé.
const FENETRE_MS: i64 = 15_000;

#[derive(Debug, Default)]
pub struct Presence {
    /// `None` : pas encore su.
    pub occupe: Option<bool>,
    pub personnes: u32,
    /// Depuis quand `occupe` a cette valeur.
    pub depuis: i64,
    /// Dernière cible vue, ou début de l'observation : le délai d'absence part de là.
    vu: i64,
    fenetre: VecDeque<(i64, u32)>,
}

impl Presence {
    /// Début ou reprise de l'observation : le temps d'une coupure ne compte pas comme une absence.
    pub fn reprendre(&mut self, ts: i64) {
        self.vu = ts;
        self.fenetre.clear();
    }

    /// Un relevé : `n` personnes dans la pièce. Vrai si la présence ou le nombre change.
    pub fn noter(&mut self, ts: i64, n: u32, absence_ms: i64) -> bool {
        let avant = (self.occupe, self.personnes);
        self.fenetre.push_back((ts, n));
        while self.fenetre.front().is_some_and(|(t, _)| ts - t > FENETRE_MS) {
            self.fenetre.pop_front();
        }
        if n > 0 {
            self.vu = ts;
            self.poser(ts, true);
        } else if ts - self.vu >= absence_ms {
            self.poser(ts, false);
        }
        self.personnes = if self.occupe == Some(true) { self.nombre().max(1) } else { 0 };
        avant != (self.occupe, self.personnes)
    }

    fn poser(&mut self, ts: i64, occupe: bool) {
        if self.occupe != Some(occupe) {
            (self.occupe, self.depuis) = (Some(occupe), ts);
        }
    }

    /// Le plus grand nombre vu, ou dépassé, dans six relevés sur dix.
    fn nombre(&self) -> u32 {
        let mut l: Vec<u32> = self.fenetre.iter().map(|x| x.1).collect();
        l.sort_unstable();
        l.get(l.len() * 4 / 10).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1000;

    #[test]
    fn vrai_aussitot_faux_apres_le_delai() {
        let mut p = Presence::default();
        p.reprendre(0);
        assert!(!p.noter(S, 0, 30 * S) && p.occupe.is_none(), "au démarrage : pas encore su");
        assert!(p.noter(2 * S, 1, 30 * S));
        assert_eq!((p.occupe, p.personnes, p.depuis), (Some(true), 1, 2 * S));
        for t in 3..32 {
            assert!(!p.noter(t * S, 0, 30 * S), "{t} s");
        }
        assert!(p.noter(32 * S, 0, 30 * S));
        assert_eq!((p.occupe, p.personnes, p.depuis), (Some(false), 0, 32 * S));
    }

    #[test]
    fn une_coupure_n_est_pas_une_absence() {
        let mut p = Presence::default();
        p.reprendre(0);
        p.noter(S, 1, 30 * S);
        p.reprendre(600 * S);
        assert!(!p.noter(601 * S, 0, 30 * S), "le délai repart de la reprise");
        assert_eq!(p.occupe, Some(true));
        assert!(p.noter(630 * S, 0, 30 * S) && p.occupe == Some(false));
    }

    #[test]
    fn nombre_stable() {
        let mut p = Presence::default();
        p.reprendre(0);
        for t in 1..=15 {
            p.noter(t * S, 1, 30 * S);
        }
        assert!(!p.noter(16 * S, 3, 30 * S), "un relevé isolé ne compte pas");
        assert!((17..=26).any(|t| p.noter(t * S, 2, 30 * S)));
        assert_eq!(p.personnes, 2);
    }
}
