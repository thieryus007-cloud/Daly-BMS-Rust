//! BMS agrégé pour DVCC — `docs/PLAN-dvcc-bms-agrege.md`.
//!
//! Calcule, à partir des 3 packs (ou plus) reçus par MQTT, les limites qu'un BMS
//! unique présenterait à Venus OS : tension de charge (CVL), courant de charge
//! (CCL) et de décharge (DCL).
//!
//! Exigences de l'utilisateur (04/12/2026) :
//! - ajouter ou retirer un pack ne doit jamais désactiver la charge : un pack muet
//!   ou absent sort simplement de la somme ;
//! - une panne du Pi5 ne doit pas arrêter le système : sans aucun pack frais, les
//!   limites passent en **repli** (jamais « BMS perdu ») ;
//! - les BMS Daly restent le dernier maillon (leurs coupures sont inchangées).
//!
//! **Étape S0 (ombre)**, `publish_info = false` : seul le journal du GX reçoit
//! le résultat, rien n'est publié sur D-Bus, aucun effet sur la charge.
//! **Étape S1**, `publish_info = true` : le résultat est publié par
//! `dvcc_service` (service `battery.mqtt_bms`, `/Info/*`).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

/// Réglages `[venus.dvcc_bms]` (valeurs par défaut = décisions du 04/12/2026).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct DvccBmsConfig {
    /// Calcul + journal. Seul, sans `publish_info`, n'a aucun effet sur la charge.
    pub enabled: bool,
    /// Tension de charge imposée (V) : 16 × 3,45 V, calibrage SOC 100 % des BMS.
    pub cvl_v: f64,
    /// Courant nominal d'un pack, en C (× capacité installée).
    pub c_rate: f64,
    /// Plafond du courant nominal d'un pack (A) ; alarme Daly `chg_oc.l1` à 144 A.
    pub pack_ccl_max_a: f64,
    /// Courant réduit (froid, chaud, approche de la pleine charge), en C.
    pub reduced_c_rate: f64,
    /// Sous cette température de cellule (°C) : 0 A pour le pack.
    pub cold_stop_below_c: f64,
    /// Sous cette température (°C) : courant réduit. Alarme Daly `chg_ut.l1` à 10 °C.
    pub cold_full_from_c: f64,
    /// Au-dessus de cette température de cellule (°C) : courant réduit.
    pub hot_reduce_from_c: f64,
    /// Au-dessus de cette température (°C) : 0 A. Coupure Daly `chg_ot.l2` à 50 °C.
    pub hot_stop_from_c: f64,
    /// Cellule la plus haute au-dessus de cette tension (V) : courant réduit à
    /// `taper_c_rate`.
    pub cell_taper_from_v: f64,
    pub taper_c_rate: f64,
    /// Cellule la plus haute au-dessus de cette tension (V) : 0 A pour le pack.
    /// Alarme Daly `cell_ov.l1` à 3,55 V.
    pub cell_stop_from_v: f64,
    /// Courant de décharge par pack frais (A) ; alarme Daly `dsg_oc.l1` à 100 A.
    pub pack_dcl_a: f64,
    /// Un pack compte si sa dernière donnée a moins de `fresh_sec` secondes.
    pub fresh_sec: u64,
    /// Limites de repli quand aucun pack n'est frais (Pi5 ou MQTT en panne).
    pub fallback_cvl_v: f64,
    pub fallback_ccl_a: f64,
    pub fallback_dcl_a: f64,
    /// Journal : au plus une ligne par changement, plus une ligne toutes les
    /// `log_every_sec` secondes.
    pub log_every_sec: u64,
    /// Période du calcul (s) ; sert aussi de keepalive du service publié.
    pub update_sec: u64,
    /// Étape S1 : publier le service `battery.{prefix}_bms` avec `/Info/*`.
    /// `false` : calcul en ombre seulement, rien sur D-Bus.
    pub publish_info: bool,
    /// `DeviceInstance` du service publié (à choisir dans `BmsInstance`).
    pub device_instance: u32,
    pub product_name: String,
    /// Alarme `/Alarms/InternalFailure` quand le repli dure au moins ce délai
    /// (s) : un redémarrage du service, ~25 s de repli, ne la déclenche pas.
    pub fallback_alarm_after_sec: u64,
}

impl Default for DvccBmsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cvl_v: 55.2,
            c_rate: 0.3,
            pack_ccl_max_a: 140.0,
            reduced_c_rate: 0.1,
            cold_stop_below_c: 2.0,
            cold_full_from_c: 10.0,
            hot_reduce_from_c: 45.0,
            hot_stop_from_c: 50.0,
            cell_taper_from_v: 3.50,
            taper_c_rate: 0.05,
            cell_stop_from_v: 3.55,
            pack_dcl_a: 100.0,
            fresh_sec: 30,
            fallback_cvl_v: 55.2,
            fallback_ccl_a: 90.0,
            fallback_dcl_a: 300.0,
            log_every_sec: 600,
            update_sec: 5,
            publish_info: false,
            device_instance: 150,
            product_name: "BMS agrégé Daly (DVCC)".to_string(),
            fallback_alarm_after_sec: 60,
        }
    }
}

/// Hystérésis de sortie d'un état restrictif (°C et V).
const HYST_T: f64 = 1.0;
const HYST_V: f64 = 0.05;

/// Données d'un pack utiles au calcul.
#[derive(Debug, Clone, Copy)]
pub struct PackInput {
    pub idx: u8,
    pub fresh: bool,
    pub allow_to_charge: bool,
    pub capacity_ah: f64,
    pub min_cell_t: f64,
    pub max_cell_t: f64,
    pub max_cell_v: f64,
}

/// Raison de la limite d'un pack (la plus restrictive l'emporte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Nominal,
    CellTaper,
    Cold,
    Hot,
    ChargeOff,
    ColdStop,
    HotStop,
    CellStop,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Reason::Nominal => "nominal",
            Reason::CellTaper => "fin de charge",
            Reason::Cold => "froid",
            Reason::Hot => "chaud",
            Reason::ChargeOff => "charge refusée par le BMS",
            Reason::ColdStop => "trop froid",
            Reason::HotStop => "trop chaud",
            Reason::CellStop => "cellule pleine",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackLimit {
    pub idx: u8,
    pub ccl_a: f64,
    pub reason: Reason,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Aggregate {
    /// `false` : aucun pack frais → limites de repli.
    pub normal: bool,
    pub fresh_packs: usize,
    pub known_packs: usize,
    pub cvl_v: f64,
    pub ccl_a: f64,
    pub dcl_a: f64,
    /// Packs frais seulement.
    pub packs: Vec<PackLimit>,
}

/// Limite de charge d'un pack frais. `prev` = raison du calcul précédent (hystérésis).
pub fn pack_limit(cfg: &DvccBmsConfig, p: &PackInput, prev: Option<Reason>) -> PackLimit {
    let cap = p.capacity_ah.max(0.0);
    let nominal = (cfg.c_rate * cap).min(cfg.pack_ccl_max_a);
    let reduced = (cfg.reduced_c_rate * cap).min(nominal);
    let taper = (cfg.taper_c_rate * cap).min(nominal);
    let was = |r: Reason| prev == Some(r);

    if !p.allow_to_charge {
        return PackLimit { idx: p.idx, ccl_a: 0.0, reason: Reason::ChargeOff };
    }

    // Chaque règle propose (courant, raison) ; on garde la plus restrictive.
    let mut best = (nominal, Reason::Nominal);
    let mut consider = |a: f64, r: Reason| {
        if a < best.0 || (a == best.0 && best.1 == Reason::Nominal) {
            best = (a, r);
        }
    };

    let t_lo = p.min_cell_t;
    if t_lo < cfg.cold_stop_below_c || (was(Reason::ColdStop) && t_lo < cfg.cold_stop_below_c + HYST_T) {
        consider(0.0, Reason::ColdStop);
    } else if t_lo < cfg.cold_full_from_c
        || ((was(Reason::Cold) || was(Reason::ColdStop)) && t_lo < cfg.cold_full_from_c + HYST_T)
    {
        consider(reduced, Reason::Cold);
    }

    let t_hi = p.max_cell_t;
    if t_hi >= cfg.hot_stop_from_c || (was(Reason::HotStop) && t_hi > cfg.hot_stop_from_c - HYST_T) {
        consider(0.0, Reason::HotStop);
    } else if t_hi >= cfg.hot_reduce_from_c
        || ((was(Reason::Hot) || was(Reason::HotStop)) && t_hi > cfg.hot_reduce_from_c - HYST_T)
    {
        consider(reduced, Reason::Hot);
    }

    let v = p.max_cell_v;
    if v >= cfg.cell_stop_from_v || (was(Reason::CellStop) && v > cfg.cell_stop_from_v - HYST_V) {
        consider(0.0, Reason::CellStop);
    } else if v >= cfg.cell_taper_from_v
        || ((was(Reason::CellTaper) || was(Reason::CellStop)) && v > cfg.cell_taper_from_v - HYST_V)
    {
        consider(taper, Reason::CellTaper);
    }

    PackLimit { idx: p.idx, ccl_a: best.0.round(), reason: best.1 }
}

/// Agrège les packs. `prev` : raisons du calcul précédent, par pack.
pub fn aggregate(
    cfg: &DvccBmsConfig,
    packs: &[PackInput],
    prev: &HashMap<u8, Reason>,
) -> Aggregate {
    let fresh: Vec<&PackInput> = packs.iter().filter(|p| p.fresh).collect();
    if fresh.is_empty() {
        return Aggregate {
            normal: false,
            fresh_packs: 0,
            known_packs: packs.len(),
            cvl_v: cfg.fallback_cvl_v,
            ccl_a: cfg.fallback_ccl_a,
            dcl_a: cfg.fallback_dcl_a,
            packs: Vec::new(),
        };
    }
    let limits: Vec<PackLimit> = fresh
        .iter()
        .map(|p| pack_limit(cfg, p, prev.get(&p.idx).copied()))
        .collect();
    Aggregate {
        normal: true,
        fresh_packs: fresh.len(),
        known_packs: packs.len(),
        cvl_v: cfg.cvl_v,
        ccl_a: limits.iter().map(|l| l.ccl_a).sum(),
        // Jamais 0 tant qu'un pack est frais : une décharge à 0 éteindrait les
        // onduleurs (site hors réseau) ; la coupure reste l'affaire des BMS.
        dcl_a: cfg.pack_dcl_a * fresh.len() as f64,
        packs: limits,
    }
}

impl Aggregate {
    /// Clé de changement pour le journal (sans les décimales sans intérêt).
    pub fn change_key(&self) -> String {
        let mut k = format!("{}/{}/{:.0}/{:.0}", self.normal, self.fresh_packs, self.ccl_a, self.dcl_a);
        for p in &self.packs {
            k.push_str(&format!("|{}:{:.0}:{:?}", p.idx, p.ccl_a, p.reason));
        }
        k
    }
}

impl fmt::Display for Aggregate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.normal {
            return write!(
                f,
                "REPLI (aucun pack frais sur {}) CVL={:.1} V CCL={:.0} A DCL={:.0} A",
                self.known_packs, self.cvl_v, self.ccl_a, self.dcl_a
            );
        }
        write!(
            f,
            "packs frais {}/{} CVL={:.1} V CCL={:.0} A DCL={:.0} A —",
            self.fresh_packs, self.known_packs, self.cvl_v, self.ccl_a, self.dcl_a
        )?;
        for p in &self.packs {
            write!(f, " pack {} {:.0} A ({})", p.idx, p.ccl_a, p.reason)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(idx: u8, cap: f64, t: f64, v: f64) -> PackInput {
        PackInput {
            idx,
            fresh: true,
            allow_to_charge: true,
            capacity_ah: cap,
            min_cell_t: t,
            max_cell_t: t,
            max_cell_v: v,
        }
    }

    fn agg(packs: &[PackInput]) -> Aggregate {
        aggregate(&DvccBmsConfig::default(), packs, &HashMap::new())
    }

    #[test]
    fn nominal_three_packs() {
        let a = agg(&[pack(1, 360.0, 20.0, 3.35), pack(2, 320.0, 20.0, 3.35), pack(3, 620.0, 20.0, 3.35)]);
        assert!(a.normal);
        assert_eq!(a.packs.iter().map(|p| p.ccl_a).collect::<Vec<_>>(), vec![108.0, 96.0, 140.0]);
        assert_eq!(a.ccl_a, 344.0);
        assert_eq!(a.dcl_a, 300.0);
        assert_eq!(a.cvl_v, 55.2);
    }

    #[test]
    fn removed_or_silent_pack_never_stops_charging() {
        let mut p3 = pack(3, 620.0, 20.0, 3.35);
        p3.fresh = false;
        let a = agg(&[pack(1, 360.0, 20.0, 3.35), pack(2, 320.0, 20.0, 3.35), p3]);
        assert!(a.normal);
        assert_eq!(a.fresh_packs, 2);
        assert_eq!(a.ccl_a, 204.0);
        assert_eq!(a.dcl_a, 200.0);
    }

    #[test]
    fn no_fresh_pack_gives_fallback_not_zero() {
        let mut p = pack(1, 360.0, 20.0, 3.35);
        p.fresh = false;
        let a = agg(&[p]);
        assert!(!a.normal);
        assert_eq!((a.cvl_v, a.ccl_a, a.dcl_a), (55.2, 90.0, 300.0));
        let none = agg(&[]);
        assert!(!none.normal);
        assert_eq!(none.ccl_a, 90.0);
    }

    #[test]
    fn cold_and_cold_stop_with_hysteresis() {
        let cfg = DvccBmsConfig::default();
        let p = |t| pack(1, 360.0, t, 3.35);
        assert_eq!(pack_limit(&cfg, &p(7.0), None), PackLimit { idx: 1, ccl_a: 36.0, reason: Reason::Cold });
        assert_eq!(pack_limit(&cfg, &p(1.0), None).reason, Reason::ColdStop);
        // Sortie de l'arrêt seulement à 3 °C (2 + 1).
        assert_eq!(pack_limit(&cfg, &p(2.0), Some(Reason::ColdStop)).reason, Reason::ColdStop);
        assert_eq!(pack_limit(&cfg, &p(3.0), Some(Reason::ColdStop)).reason, Reason::Cold);
        // Retour au nominal seulement à 11 °C (10 + 1).
        assert_eq!(pack_limit(&cfg, &p(10.0), Some(Reason::Cold)).reason, Reason::Cold);
        assert_eq!(pack_limit(&cfg, &p(11.0), Some(Reason::Cold)).reason, Reason::Nominal);
        assert_eq!(pack_limit(&cfg, &p(10.0), None).reason, Reason::Nominal);
    }

    #[test]
    fn hot_limits() {
        let cfg = DvccBmsConfig::default();
        assert_eq!(pack_limit(&cfg, &pack(2, 320.0, 46.0, 3.35), None), PackLimit { idx: 2, ccl_a: 32.0, reason: Reason::Hot });
        assert_eq!(pack_limit(&cfg, &pack(2, 320.0, 50.0, 3.35), None).ccl_a, 0.0);
    }

    #[test]
    fn cell_voltage_taper_and_stop() {
        let cfg = DvccBmsConfig::default();
        assert_eq!(pack_limit(&cfg, &pack(3, 620.0, 20.0, 3.51), None), PackLimit { idx: 3, ccl_a: 31.0, reason: Reason::CellTaper });
        assert_eq!(pack_limit(&cfg, &pack(3, 620.0, 20.0, 3.56), None).reason, Reason::CellStop);
        // Hystérésis : reste à 0 A jusqu'à 3,50 V.
        assert_eq!(pack_limit(&cfg, &pack(3, 620.0, 20.0, 3.52), Some(Reason::CellStop)).reason, Reason::CellStop);
        assert_eq!(pack_limit(&cfg, &pack(3, 620.0, 20.0, 3.49), Some(Reason::CellStop)).reason, Reason::CellTaper);
        assert_eq!(pack_limit(&cfg, &pack(3, 620.0, 20.0, 3.44), Some(Reason::CellTaper)).reason, Reason::Nominal);
    }

    #[test]
    fn most_restrictive_wins_and_charge_off() {
        let cfg = DvccBmsConfig::default();
        // Froid (36 A) + fin de charge (18 A) → fin de charge.
        assert_eq!(pack_limit(&cfg, &pack(1, 360.0, 7.0, 3.51), None).reason, Reason::CellTaper);
        let mut off = pack(1, 360.0, 20.0, 3.35);
        off.allow_to_charge = false;
        assert_eq!(pack_limit(&cfg, &off, None), PackLimit { idx: 1, ccl_a: 0.0, reason: Reason::ChargeOff });
    }
}
