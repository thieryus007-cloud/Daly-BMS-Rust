//! Chauffage des pièces : effet mesuré, et plan des 24 heures à venir. En simulation : rien n'est commandé.
//!
//! Une pièce garde la chaleur reçue et la perd en un jour environ. Chauffer toute la journée à puissance constante dépense
//! donc autant quand la pièce est vide. Le plan cherche, pièce par pièce et heure par heure, la puissance qui donne la même
//! température aux heures occupées avec le moins d'énergie ; celle du soleil, qui n'a pas à passer par la batterie, coûte un
//! peu moins. Les pièces chauffées partagent l'unité extérieure à parts égales : leurs puissances ne sont pas mesurées à part.
//!
//! Effet mesuré sur les deux chambres du 10/12/2026 au 2/1/2027, puissance de 0 à 2 400 W : 3 °C pour 490 W tenus, inertie de
//! 24 h. L'économie ne dépend pas de cet effet, seulement de l'inertie.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::coeur::{arrondi, date_de, heure_locale, Coeur};
use crate::pieces::{lisser, lisser_serie, resoudre};
use crate::sources::{PasMeteo, QUART};
use crate::surveillance::Chauffee;

/// Puissance à laquelle l'effet est donné (W), et inertie (h) avec ses bornes.
pub const REFERENCE_W: f64 = 490.0;
pub const INERTIE_H: f64 = 24.0;
pub const INERTIES_H: [f64; 2] = [12.0, 48.0];
/// Puissances tenues par l'unité extérieure (W), relevées en décembre 2026, sous le budget de 900 W.
const NIVEAUX: [f64; 4] = [0.0, 255.0, 490.0, 850.0];
/// Jours de présence relevés sans lesquels une pièce compte comme toujours occupée.
const PRESENCE_MIN: usize = 3;
/// Jours de mesures, et variation de la puissance (W, lissée), sans lesquels l'effet n'est pas mesurable.
const JOURS_MIN: usize = 14;
const VARIATION_MIN_W: f64 = 60.0;

/// Réchauffement d'une pièce (°C) pour `REFERENCE_W` tenus longtemps.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Effet {
    pub c: f64,
    pub marge: f64,
}

/// Mesure l'effet sur l'historique : température expliquée par le dehors, le soleil et la puissance, tous lissés. La marge
/// vient du même calcul refait sans chacun des jours.
pub fn mesurer(temperatures: &BTreeMap<i64, f64>, meteo: &BTreeMap<i64, PasMeteo>, puissance: &BTreeMap<i64, f64>) -> Option<Effet> {
    let (dehors, chaud) = (lisser(meteo), lisser_serie(puissance, INERTIE_H));
    // Trois jours d'amorce : la puissance d'avant les relevés n'est pas connue.
    let debut = *puissance.keys().next()? + 3 * 86_400;
    let points: Vec<(i64, Vec<f64>, f64)> =
        temperatures.range(debut..).filter_map(|(ts, t)| dehors.get(ts).zip(chaud.get(ts)).map(|(x, p)| (ts / 86_400, vec![1.0, x[0], x[1] / 100.0, p / REFERENCE_W], *t))).collect();
    let jours: BTreeSet<i64> = points.iter().map(|p| p.0).collect();
    let n = points.len() as f64;
    let moyenne = points.iter().map(|p| p.1[3]).sum::<f64>() / n;
    let variation = (points.iter().map(|p| (p.1[3] - moyenne).powi(2)).sum::<f64>() / n).sqrt();
    if jours.len() < JOURS_MIN || variation * REFERENCE_W < VARIATION_MIN_W {
        return None;
    }
    let effet = |sans: Option<i64>| resoudre(points.iter().filter(|p| Some(p.0) != sans).map(|p| (&p.1[..], p.2))).map(|w| w[3]);
    let tous = effet(None)?;
    let refaits: Vec<f64> = jours.iter().filter_map(|j| effet(Some(*j))).collect();
    let k = refaits.len() as f64;
    let m = refaits.iter().sum::<f64>() / k;
    Some(Effet { c: tous, marge: ((k - 1.0) / k * refaits.iter().map(|x| (x - m).powi(2)).sum::<f64>()).sqrt().max(0.2) })
}

/// Heures locales où la pièce est occupée : celles où quelqu'un a été vu au moins un jour sur deux ; et jours relevés.
/// Rien sans assez de jours, ou sans heure régulière. `releves` : présence écrite à chaque changement.
pub fn presence<Tz: TimeZone>(tz: &Tz, releves: &[(i64, bool)], maintenant: i64) -> Option<([bool; 24], usize)> {
    let (mut releves_h, mut vues) = (vec![BTreeSet::<NaiveDate>::new(); 24], vec![BTreeSet::<NaiveDate>::new(); 24]);
    let fins = releves.iter().skip(1).map(|r| r.0).chain([maintenant]);
    for ((debut, vue), fin) in releves.iter().zip(fins) {
        let mut t = *debut;
        while t < fin {
            let (h, j) = (heure_locale(tz, t) as usize, date_de(tz, t));
            releves_h[h].insert(j);
            if *vue {
                vues[h].insert(j);
            }
            t = (t.div_euclid(3600) + 1) * 3600;
        }
    }
    let jours = releves_h.iter().map(BTreeSet::len).min()?;
    let heures: [bool; 24] = std::array::from_fn(|h| 2 * vues[h].len() >= releves_h[h].len());
    (jours >= PRESENCE_MIN && heures.contains(&true)).then_some((heures, jours))
}

/// Une heure à venir : soleil disponible une fois la maison servie (W), et soleil sinon perdu, batterie pleine.
#[derive(Debug, Clone, Copy)]
pub struct Heure {
    pub surplus_w: f64,
    pub perdu: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Puissance de chaque heure (W).
    pub niveaux: Vec<f64>,
    pub kwh: f64,
    /// Part prise à la batterie (kWh).
    pub batterie_kwh: f64,
}

/// Énergie prise à la batterie (Wh) pour `w` pendant une heure.
fn batterie(h: &Heure, w: f64) -> f64 {
    (w - h.surplus_w.max(0.0)).max(0.0)
}

pub fn constant(heures: &[Heure], w: f64) -> Plan {
    Plan { niveaux: vec![w; heures.len()], kwh: w * heures.len() as f64 / 1000.0, batterie_kwh: heures.iter().map(|h| batterie(h, w)).sum::<f64>() / 1000.0 }
}

/// Part de la chaleur d'une heure encore là `l` heures après, le même plan se répétant chaque jour ; somme : 1.
fn noyau(n: usize, inertie_h: f64) -> Vec<f64> {
    let a = (-1.0 / inertie_h).exp();
    (0..n).map(|l| (1.0 - a) * a.powi(l as i32) / (1.0 - a.powi(n as i32))).collect()
}

/// Puissances qui donnent aux heures occupées la même température moyenne que `actuel_w` en continu. `rendement` : part d'un
/// kWh solaire que la batterie rend.
pub fn planifier(heures: &[Heure], occupee: &[bool], actuel_w: f64, inertie_h: f64, rendement: f64) -> Option<Plan> {
    let (n, g) = (heures.len(), noyau(heures.len(), inertie_h));
    // Part de la chaleur de chaque heure qui sert aux heures occupées.
    let utile: Vec<f64> = (0..n).map(|h| (0..n).filter(|t| occupee[*t]).map(|t| g[(t + n - h) % n]).sum::<f64>()).collect();
    let cible = actuel_w * utile.iter().sum::<f64>();
    if cible <= 0.0 {
        return None;
    }
    let cout = |h: usize, w: f64| {
        let b = batterie(&heures[h], w);
        b + (w - b) * if heures[h].perdu { 0.0 } else { rendement }
    };
    let (mut rang, mut fait) = (vec![0; n], 0.0);
    while fait < cible {
        // Le palier suivant qui donne le plus de degrés pour son énergie ; à gain égal, l'heure la moins chauffée : pas d'à-coups.
        let (h, _) = (0..n)
            .filter(|h| rang[*h] + 1 < NIVEAUX.len())
            .map(|h| {
                let (a, b) = (NIVEAUX[rang[h]], NIVEAUX[rang[h] + 1]);
                (h, (1e9 * utile[h] * (b - a) / (cout(h, b) - cout(h, a)).max(1e-3)).round())
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then(rang[b.0].cmp(&rang[a.0])))?;
        fait += utile[h] * (NIVEAUX[rang[h] + 1] - NIVEAUX[rang[h]]);
        rang[h] += 1;
    }
    let niveaux: Vec<f64> = rang.iter().map(|r| NIVEAUX[*r]).collect();
    Some(Plan { kwh: niveaux.iter().sum::<f64>() / 1000.0, batterie_kwh: heures.iter().zip(&niveaux).map(|(h, w)| batterie(h, *w)).sum::<f64>() / 1000.0, niveaux })
}

/// Écart de température (°C) à chaque heure entre le plan, répété chaque jour, et `actuel_w` en continu.
pub fn ecarts(plan: &Plan, effet_c: f64, actuel_w: f64, inertie_h: f64) -> Vec<f64> {
    let n = plan.niveaux.len();
    let g = noyau(n, inertie_h);
    (0..n).map(|t| effet_c / REFERENCE_W * (0..n).map(|l| g[l] * (plan.niveaux[(t + n - l) % n] - actuel_w)).sum::<f64>()).collect()
}

/// Puissance moyenne des derniers jours au-dessous de laquelle le chauffage est arrêté : pas de plan (W).
const CHAUFFE_MIN_W: f64 = 100.0;
const JOURS_ACTUELS: i64 = 3;

impl Coeur {
    /// Heures pleines à venir : début, soleil resté disponible une fois la maison servie, et soleil sinon perdu.
    fn heures_a_venir(&self, id: &str) -> Vec<(i64, Heure)> {
        let (Some(p), Some(plan)) = (&self.prevision, &self.plan) else { return Vec::new() };
        let Some(shorai) = p.series.get(id) else { return Vec::new() };
        let ecretes: BTreeSet<i64> = plan.resultat.lignes.iter().filter(|l| l.ecrete_w > 50.0).map(|l| l.ts).collect();
        let debut = p.ts.iter().position(|t| (t - QUART) % 3600 == 0).unwrap_or(0);
        let quarts: Vec<usize> = (debut..p.ts.len()).collect();
        quarts
            .chunks_exact(4)
            .take(24)
            .map(|q| {
                let surplus = q.iter().map(|i| (p.pv[*i].p50 - p.conso[*i].p50 + shorai[*i]).max(0.0)).sum::<f64>() / 4.0;
                (p.ts[q[0]] - QUART, Heure { surplus_w: surplus, perdu: q.iter().all(|i| ecretes.contains(&p.ts[*i])) })
            })
            .collect()
    }

    /// Plan des pièces chauffées pour les 24 heures à venir, et ce qu'il économiserait ; `null` : rien à annoncer.
    pub fn json_chauffage<Tz: TimeZone>(&self, tz: &Tz, maintenant: i64) -> anyhow::Result<Value> {
        let Some(id) = self.cfg.consommation.pilotees.iter().find(|p| p.climat).map(|p| &p.id) else { return Ok(Value::Null) };
        let reels = self.stockage.reels(id, maintenant - JOURS_ACTUELS * 86_400, maintenant)?;
        let actuel = reels.values().sum::<f64>() / reels.len().max(1) as f64;
        let mut heures = self.heures_a_venir(id);
        let pieces: Vec<_> = self.cfg.pieces.iter().filter(|p| p.clim.is_some()).collect();
        if heures.len() < 24 || reels.len() < 96 || actuel < CHAUFFE_MIN_W || pieces.is_empty() {
            return Ok(Value::Null);
        }
        let connues: BTreeMap<String, Chauffee> = self.stockage.etat("chauffees")?.and_then(|x| serde_json::from_str(&x).ok()).unwrap_or_default();
        let (part, rendement) = (1.0 / pieces.len() as f64, self.cfg.batterie.rendement_charge * self.cfg.batterie.rendement_decharge);
        let (mut l, mut kwh, mut batterie_kwh, mut batterie_actuelle) = (Vec::new(), 0.0, 0.0, 0.0);
        for p in pieces {
            let Chauffee { effet, presence } = connues.get(&p.id).cloned().unwrap_or_default();
            let occupee: Vec<bool> = heures.iter().map(|(t, _)| presence.is_none_or(|(h, _)| h[heure_locale(tz, *t) as usize])).collect();
            // Une pièce, sa part de l'unité extérieure : même calcul que pour l'unité entière, le surplus à la même échelle.
            let vues: Vec<Heure> = heures.iter().map(|(_, h)| Heure { surplus_w: h.surplus_w / part, ..*h }).collect();
            let Some(plan) = planifier(&vues, &occupee, actuel, INERTIE_H, rendement) else { continue };
            let reference = constant(&vues, actuel);
            let gain = |inertie: f64| planifier(&vues, &occupee, actuel, inertie, rendement).map_or(0.0, |x| part * (reference.kwh - x.kwh));
            let bornes = INERTIES_H.map(gain);
            let ecart = effet.map(|e| ecarts(&plan, e.c, actuel, INERTIE_H));
            let moyenne = |o: bool| {
                let v: Vec<f64> = ecart.iter().flatten().zip(&occupee).filter(|x| *x.1 == o).map(|x| *x.0).collect();
                (!v.is_empty()).then(|| arrondi(v.iter().sum::<f64>() / v.len() as f64))
            };
            l.push(json!({
                "id": p.id, "nom": p.nom, "effet_c": effet.map(|e| arrondi(e.c)), "marge_c": effet.map(|e| arrondi(e.marge)),
                "occupee": occupee, "presence_jours": presence.map(|x| x.1),
                "w": plan.niveaux.iter().map(|w| arrondi(w * part)).collect::<Vec<_>>(),
                "gain_kwh": arrondi(part * (reference.kwh - plan.kwh)), "gain_bas_kwh": arrondi(bornes[0].min(bornes[1])), "gain_haut_kwh": arrondi(bornes[0].max(bornes[1])),
                "ecart_occupee_c": moyenne(true), "ecart_vide_c": moyenne(false),
                "ecart_bas_c": ecart.iter().flatten().zip(&occupee).filter(|x| *x.1).map(|x| *x.0).min_by(f64::total_cmp).map(arrondi),
                // Ce que coûte un degré tenu toute la journée.
                "degre_kwh": effet.filter(|e| e.c > 0.0 && e.marge < e.c / 2.0).map(|e| arrondi(part * REFERENCE_W * 0.024 / e.c)),
            }));
            kwh += part * plan.kwh;
            batterie_kwh += part * plan.batterie_kwh;
            batterie_actuelle += part * reference.batterie_kwh;
            // Le soleil pris par une pièce ne sert plus aux suivantes.
            heures.iter_mut().zip(&plan.niveaux).for_each(|(h, w)| h.1.surplus_w = (h.1.surplus_w - w * part).max(0.0));
        }
        Ok(json!({
            "simulation": true, "emis_ts": maintenant, "ts": heures.iter().map(|h| h.0).collect::<Vec<_>>(), "actuel_w": arrondi(actuel), "actuel_kwh": arrondi(actuel * 0.024),
            "kwh": arrondi(kwh), "batterie_kwh": arrondi(batterie_kwh), "batterie_actuelle_kwh": arrondi(batterie_actuelle), "pieces": l,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nuit() -> Vec<bool> {
        (0..24).map(|h| !(8..21).contains(&h)).collect()
    }
    fn heures(soleil: impl Fn(usize) -> f64) -> Vec<Heure> {
        (0..24).map(|h| Heure { surplus_w: soleil(h), perdu: false }).collect()
    }

    #[test]
    fn meme_nuit_avec_moins() {
        let h = heures(|_| 0.0);
        let p = planifier(&h, &nuit(), 490.0, 24.0, 0.92).unwrap();
        let actuel = constant(&h, 490.0);
        assert!(p.kwh < 0.9 * actuel.kwh && p.kwh > 0.6 * actuel.kwh, "{} kWh au lieu de {}", p.kwh, actuel.kwh);
        let e = ecarts(&p, 3.0, 490.0, 24.0);
        let moyenne = |o: bool| { let v: Vec<f64> = e.iter().zip(nuit()).filter(|x| x.1 == o).map(|x| *x.0).collect(); v.iter().sum::<f64>() / v.len() as f64 };
        assert!((0.0..0.15).contains(&moyenne(true)), "aussi chaud la nuit : {e:?}");
        assert!(moyenne(false) < -0.1, "plus frais quand la pièce est vide : {e:?}");
    }

    #[test]
    fn piece_toujours_occupee() {
        // Rien à gagner sur les heures ; seul le soleil compte, et il évite la batterie.
        let soleil = heures(|h| if (10..16).contains(&h) { 2000.0 } else { 0.0 });
        let p = planifier(&soleil, &[true; 24], 490.0, 24.0, 0.92).unwrap();
        let actuel = constant(&soleil, 490.0);
        assert!((p.kwh - actuel.kwh).abs() < 0.4 && p.batterie_kwh < actuel.batterie_kwh - 1.5, "{p:?}");
        assert!((10..16).all(|h| p.niveaux[h] == 850.0), "{:?}", p.niveaux);
        // La nuit est étalée, pas coupée.
        assert!((16..34).all(|h| (255.0..=490.0).contains(&p.niveaux[h % 24])), "{:?}", p.niveaux);
        assert!(planifier(&soleil, &[false; 24], 490.0, 24.0, 0.92).is_none());
    }

    #[test]
    fn effet_retrouve() {
        // Trente jours : dehors variable, puissance coupée certains jours, pièce à 3 °C pour 490 W.
        let (q, mut meteo, mut puissance) = (QUART, BTreeMap::new(), BTreeMap::new());
        for i in 1..=30 * 96 {
            let (ts, j) = (i * q, i / 96);
            let t = i as f64 / 96.0;
            meteo.insert(ts, PasMeteo { ts, ghi: 200.0 * (t * std::f64::consts::TAU).sin().max(0.0) * (1.0 + (t / 3.0).cos()), dni: 0.0, dhi: 0.0, t2m: 8.0 + 4.0 * (t / 2.3).sin(), vent: 1.0 });
            puissance.insert(ts, if j % 7 < 3 { 490.0 } else if j % 7 < 5 { 0.0 } else { 850.0 });
        }
        let (d, p) = (lisser(&meteo), lisser_serie(&puissance, INERTIE_H));
        let t: BTreeMap<i64, f64> = d.iter().map(|(ts, x)| (*ts, 6.0 + 0.5 * x[0] + 3.0 * p[ts] / 490.0 + 0.3 * ((ts / q) as f64 / 50.0).sin())).collect();
        let e = mesurer(&t, &meteo, &puissance).unwrap();
        assert!((e.c - 3.0).abs() < 0.3 && e.marge < 0.5, "{e:?}");
        // Puissance constante : l'effet ne se voit pas, aucun nombre n'est donné.
        let constante = puissance.keys().map(|ts| (*ts, 490.0)).collect();
        assert_eq!(mesurer(&t, &meteo, &constante), None);
    }

    #[test]
    fn presence_par_heure() {
        let (tz, j0) = (chrono::Utc, 1_798_000_000 / 86_400 * 86_400);
        // Quelqu'un passe chaque jour de 10 h 20 à 10 h 25, et une seule fois la nuit.
        let mut r = vec![(j0, false), (j0 + 2 * 3600, true), (j0 + 2 * 3600 + 60, false)];
        r.extend((0..5).flat_map(|j| [(j0 + j * 86_400 + 37_200, true), (j0 + j * 86_400 + 37_500, false)]));
        let (h, jours) = presence(&tz, &r, j0 + 5 * 86_400).unwrap();
        assert_eq!((h.iter().enumerate().filter(|x| *x.1).map(|x| x.0).collect::<Vec<_>>(), jours), (vec![10], 5));
        assert_eq!(presence(&tz, &r[..3], j0 + 2 * 86_400), None, "trop peu de jours");
        assert_eq!(presence(&tz, &[(j0, false)], j0 + 5 * 86_400), None, "personne");
    }
}
