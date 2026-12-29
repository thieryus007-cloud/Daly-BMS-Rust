//! Mois d'énergie : regroupement des agrégats journaliers (docs/dashboards/01-architecture.md § 9).

use chrono::{Datelike, Months, NaiveDate};
use serde::Serialize;

use crate::energie::{tableur, JourEnergie, Valeurs};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MoisEnergie {
    pub mois: String,
    /// Jours du mois qui portent une mesure, jour en cours compris.
    pub jours: usize,
    pub jours_du_mois: i64,
    pub valeurs: Valeurs,
}

/// « 2026-12 » : le premier jour du mois.
pub fn premier_jour(mois: &str) -> Option<NaiveDate> {
    (mois.len() == 7).then(|| NaiveDate::parse_from_str(&format!("{mois}-01"), "%Y-%m-%d").ok())?
}

/// Dernier jour du mois qui commence à `debut`.
pub fn dernier_jour(debut: NaiveDate) -> NaiveDate {
    debut.checked_add_months(Months::new(1)).and_then(|x| x.pred_opt()).unwrap_or(debut)
}

/// Un minimum, un maximum ou une puissance ne s'additionnent pas ; tout le reste est une quantité du jour.
fn regrouper(cle: &str, v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let somme: f64 = v.iter().sum();
    Some(match cle {
        "soc_min_pct" | "ext_min_c" => v.iter().copied().fold(f64::INFINITY, f64::min),
        "soc_max_pct" | "ext_max_c" | "pointe_w" => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "talon_w" => somme / v.len() as f64,
        _ => somme,
    })
}

/// Jours rangés par date → un élément par mois qui a au moins un jour mesuré.
pub fn par_mois(jours: &[JourEnergie]) -> Vec<MoisEnergie> {
    let mesures: Vec<&JourEnergie> = jours.iter().filter(|j| j.jour.len() == 10 && j.valeurs.values().any(Option::is_some)).collect();
    mesures
        .chunk_by(|a, b| a.jour[..7] == b.jour[..7])
        .filter_map(|l| {
            let mois = l[0].jour[..7].to_string();
            let cles: std::collections::BTreeSet<&String> = l.iter().flat_map(|j| j.valeurs.keys()).collect();
            let valeurs = cles.into_iter().map(|k| (k.clone(), regrouper(k, &l.iter().filter_map(|j| *j.valeurs.get(k)?).collect::<Vec<_>>()))).collect();
            Some(MoisEnergie { jours_du_mois: i64::from(dernier_jour(premier_jour(&mois)?).day()), jours: l.len(), mois, valeurs })
        })
        .collect()
}

pub fn csv(mois: &[MoisEnergie]) -> String {
    tableur(&["mois", "jours", "jours_du_mois"], &mois.iter().map(|m| (vec![m.mois.clone(), m.jours.to_string(), m.jours_du_mois.to_string()], &m.valeurs)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(jour: String, v: &[(&str, Option<f64>)]) -> JourEnergie {
        JourEnergie { jour, complet: true, valeurs: v.iter().map(|(k, x)| (k.to_string(), *x)).collect() }
    }

    #[test]
    fn la_somme_des_mois_est_celle_des_jours() {
        let jours: Vec<JourEnergie> = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap().iter_days().take(60).enumerate()
            .map(|(i, d)| j(d.to_string(), &[("pv_kwh", (i % 7 != 3).then_some(10.0 + i as f64 / 7.0)), ("soc_min_pct", Some(80.0 - i as f64)), ("ext_max_c", Some(i as f64)), ("pointe_w", Some(1000.0 + i as f64)), ("talon_w", Some(200.0))])).collect();
        let m = par_mois(&jours);
        assert_eq!(m.iter().map(|m| (m.mois.as_str(), m.jours, m.jours_du_mois)).collect::<Vec<_>>(), [("2026-12", 18, 31), ("2027-01", 31, 31), ("2027-02", 11, 28)]);
        let (a, b): (f64, f64) = (m.iter().filter_map(|m| m.valeurs["pv_kwh"]).sum(), jours.iter().filter_map(|j| j.valeurs["pv_kwh"]).sum());
        assert!((a - b).abs() < 0.1, "{a} contre {b}");
        assert_eq!([m[0].valeurs["soc_min_pct"], m[0].valeurs["ext_max_c"], m[0].valeurs["pointe_w"], m[0].valeurs["talon_w"]], [Some(63.0), Some(17.0), Some(1017.0), Some(200.0)]);
    }

    #[test]
    fn un_jour_vide_ne_compte_pas() {
        let l = [j("2028-02-01".into(), &[("pv_kwh", None)]), j("2028-02-02".into(), &[("pv_kwh", Some(3.0)), ("perdu_kwh", None)])];
        assert_eq!(par_mois(&l), [MoisEnergie { mois: "2028-02".into(), jours: 1, jours_du_mois: 29, valeurs: [("pv_kwh".to_string(), Some(3.0)), ("perdu_kwh".to_string(), None)].into() }]);
        assert_eq!(csv(&par_mois(&l)), "\u{feff}mois;jours;jours_du_mois;perdu_kwh;pv_kwh\r\n2028-02;1;29;;3,000\r\n");
        assert!(par_mois(&[]).is_empty());
        assert_eq!(["2026-13", "2026-1", "hier", "2026-12-01"].map(premier_jour), [None; 4]);
    }
}
