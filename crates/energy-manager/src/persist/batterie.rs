//! Compteurs du jour de la batterie (Ah intégrés et repères des kWh du SmartShunt), gardés d'un
//! démarrage à l'autre par un message MQTT retenu, `santuario/persist/compteurs_batterie`.
//!
//! Le message porte la date locale (un compteur d'un autre jour est ignoré) et l'heure du dernier
//! calcul : le temps d'arrêt du service est compté avec le courant lu à la reprise, comme entre
//! deux mesures (10 minutes au plus).
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, warn};

use crate::types::EnergyState;

/// Au-delà, le temps entre deux mesures de courant n'est pas compté.
pub const TROU_MAX: Duration = Duration::minutes(10);
/// Écart entre deux publications du message retenu.
pub const PERIODE: Duration = Duration::seconds(10);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compteurs {
    /// Date locale des compteurs.
    pub jour: NaiveDate,
    /// Dernière mesure de courant comptée.
    pub ts: DateTime<Utc>,
    pub ah_charges: f64,
    pub ah_decharges: f64,
    /// Compteurs du SmartShunt au début du jour (kWh cumulés). Absents : pas encore relevés.
    #[serde(default)]
    pub charge_base_kwh: Option<f64>,
    #[serde(default)]
    pub decharge_base_kwh: Option<f64>,
}

/// Numéro du jour local : les compteurs « aujourd'hui » repartent à minuit, heure du Pi5.
pub fn jour_local(t: DateTime<Utc>) -> i32 {
    t.with_timezone(&Local).date_naive().num_days_from_ce()
}

/// Ajoute à l'état les Ah passés pendant `duree` sous ce courant (trou trop long : rien).
pub fn compter(s: &mut EnergyState, courant_a: f64, duree: Duration) {
    if duree <= Duration::zero() || duree >= TROU_MAX {
        return;
    }
    let ah = courant_a * duree.num_milliseconds() as f64 / 3_600_000.0;
    if ah > 0.0 {
        s.ah_charged_today += ah;
    } else {
        s.ah_discharged_today -= ah;
    }
}

/// Message à retenir. `None` : rien n'a encore été compté.
pub fn relever(s: &EnergyState) -> Option<Compteurs> {
    let base = |jour: i32, kwh: Option<f64>| kwh.filter(|_| jour == s.ah_last_day);
    Some(Compteurs {
        jour: NaiveDate::from_num_days_from_ce_opt(s.ah_last_day)?,
        ts: s.ah_last_ts?,
        ah_charges: s.ah_charged_today,
        ah_decharges: s.ah_discharged_today,
        charge_base_kwh: base(s.shunt_charged_day, s.shunt_charged_baseline_kwh),
        decharge_base_kwh: base(s.shunt_discharged_day, s.shunt_discharged_baseline_kwh),
    })
}

/// Reprend les compteurs laissés par le service précédent. Une seule fois par démarrage, et
/// jamais son propre message (reçu de nouveau après une coupure du courtier MQTT).
pub fn reprendre(s: &mut EnergyState, c: &Compteurs, maintenant: DateTime<Utc>) -> Result<(), &'static str> {
    if s.batterie_reprise {
        return Err("déjà repris");
    }
    let jour = jour_local(maintenant);
    if c.jour.num_days_from_ce() != jour {
        return Err("compteurs d'un autre jour");
    }
    if s.ah_premier_ts.is_some_and(|p| c.ts >= p) || c.ts > maintenant {
        return Err("message de ce démarrage");
    }
    s.batterie_reprise = true;
    // Mesures comptées depuis le démarrage : gardées (même jour), sauf si le jour vient de changer.
    if s.ah_last_day != jour {
        s.ah_charged_today = 0.0;
        s.ah_discharged_today = 0.0;
        s.ah_last_day = jour;
    }
    s.ah_charged_today += c.ah_charges.max(0.0);
    s.ah_discharged_today += c.ah_decharges.max(0.0);
    match s.ah_premier_ts {
        // Aucune mesure encore reçue : la première comptera le temps d'arrêt.
        None => s.ah_last_ts = Some(c.ts),
        Some(p) => compter(s, s.battery_current_a.unwrap_or(0.0), p - c.ts),
    }
    if let Some(b) = c.charge_base_kwh {
        if s.shunt_charged_day == jour {
            s.shunt_charged_today_kwh += (s.shunt_charged_baseline_kwh.unwrap_or(b) - b).max(0.0);
        }
        s.shunt_charged_baseline_kwh = Some(b);
        s.shunt_charged_day = jour;
    }
    if let Some(b) = c.decharge_base_kwh {
        if s.shunt_discharged_day == jour {
            s.shunt_discharged_today_kwh += (s.shunt_discharged_baseline_kwh.unwrap_or(b) - b).max(0.0);
        }
        s.shunt_discharged_baseline_kwh = Some(b);
        s.shunt_discharged_day = jour;
    }
    Ok(())
}

/// Message retenu reçu au démarrage.
pub async fn on_retained_compteurs(payload: &str, state: &Arc<RwLock<EnergyState>>) {
    if payload.trim().is_empty() {
        return;
    }
    let c: Compteurs = match serde_json::from_str(payload) {
        Ok(c) => c,
        Err(e) => {
            warn!("Compteurs de la batterie retenus illisibles, ignorés : {e}");
            return;
        }
    };
    let mut s = state.write().await;
    match reprendre(&mut s, &c, Utc::now()) {
        Ok(()) => info!(
            "Compteurs de la batterie repris : {:.1} Ah chargés, {:.1} Ah déchargés (relevés à {})",
            s.ah_charged_today, s.ah_discharged_today, c.ts.with_timezone(&Local).format("%H:%M:%S")
        ),
        Err(raison) => info!("Compteurs de la batterie non repris : {raison}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::smartshunt::integrate_ah;
    use chrono::TimeZone;

    /// Midi, heure locale : loin d'un changement de jour.
    fn midi() -> DateTime<Utc> {
        Local.with_ymd_and_hms(2026, 12, 31, 12, 0, 0).unwrap().with_timezone(&Utc)
    }
    fn s(n: i64) -> Duration {
        Duration::seconds(n)
    }
    fn proche(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} au lieu de {b}");
    }
    /// Service qui a tourné une heure à −36 A, une mesure toutes les 10 s.
    fn ancien() -> EnergyState {
        let mut e = EnergyState::default();
        for i in 0..=360 {
            integrate_ah(&mut e, -36.0, midi() + s(i * 10));
        }
        e.shunt_discharged_baseline_kwh = Some(500.0);
        e.shunt_discharged_day = jour_local(midi());
        e
    }

    #[test]
    fn redemarrage_sans_perte() {
        let c = relever(&ancien()).unwrap();
        proche(c.ah_decharges, 36.0);
        assert_eq!((c.charge_base_kwh, c.decharge_base_kwh), (None, Some(500.0)));
        // Le message traverse MQTT.
        let c: Compteurs = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        // 50 s d'arrêt, puis une première mesure : le temps d'arrêt est compté.
        let fin = midi() + s(3600);
        let mut n = EnergyState::default();
        assert_eq!(reprendre(&mut n, &c, fin + s(45)), Ok(()));
        integrate_ah(&mut n, -36.0, fin + s(50));
        proche(n.ah_discharged_today, 36.5);
        proche(n.ah_charged_today, 0.0);
        assert_eq!(n.shunt_discharged_baseline_kwh, Some(500.0));
    }

    #[test]
    fn mesures_arrivees_avant_le_message() {
        let c = relever(&ancien()).unwrap();
        let fin = midi() + s(3600);
        let mut n = EnergyState { battery_current_a: Some(-36.0), ..Default::default() };
        integrate_ah(&mut n, -36.0, fin + s(40));
        integrate_ah(&mut n, -36.0, fin + s(50));
        // Repère des kWh déjà relevé trop tard par le nouveau service.
        n.shunt_discharged_baseline_kwh = Some(501.9);
        n.shunt_discharged_day = jour_local(midi());
        assert_eq!(reprendre(&mut n, &c, fin + s(51)), Ok(()));
        proche(n.ah_discharged_today, 36.5);
        proche(n.shunt_discharged_today_kwh, 1.9);
        assert_eq!(n.shunt_discharged_baseline_kwh, Some(500.0));
        // Le même message une seconde fois : sans effet.
        assert!(reprendre(&mut n, &c, fin + s(52)).is_err());
        proche(n.ah_discharged_today, 36.5);
    }

    #[test]
    fn son_propre_message_est_ignore() {
        let mut e = ancien();
        let c = relever(&e).unwrap();
        assert_eq!(reprendre(&mut e, &c, midi() + s(3700)), Err("message de ce démarrage"));
        proche(e.ah_discharged_today, 36.0);
    }

    #[test]
    fn autre_jour_ignore_et_remise_a_zero_a_minuit_local() {
        let c = relever(&ancien()).unwrap();
        let mut n = EnergyState::default();
        assert_eq!(reprendre(&mut n, &c, midi() + Duration::hours(13)), Err("compteurs d'un autre jour"));
        // 23:59:50 puis 00:00:10, heure locale : la journée repart à zéro à minuit.
        let minuit = Local.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap().with_timezone(&Utc);
        let mut e = EnergyState::default();
        integrate_ah(&mut e, 36.0, minuit - s(110));
        integrate_ah(&mut e, 36.0, minuit - s(10));
        proche(e.ah_charged_today, 1.0);
        integrate_ah(&mut e, 36.0, minuit + s(10));
        assert!(e.ah_charged_today < 0.21);
    }

    #[test]
    fn long_arret_non_compte() {
        let c = relever(&ancien()).unwrap();
        let fin = midi() + s(3600);
        let mut n = EnergyState::default();
        assert_eq!(reprendre(&mut n, &c, fin + s(3000)), Ok(()));
        integrate_ah(&mut n, -36.0, fin + s(3001));
        proche(n.ah_discharged_today, 36.0);
    }

    #[test]
    fn rien_a_relever_avant_la_premiere_mesure() {
        assert_eq!(relever(&EnergyState::default()), None);
    }
}
