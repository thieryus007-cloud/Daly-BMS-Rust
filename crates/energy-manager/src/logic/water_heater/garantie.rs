//! Chauffe garantie : de l'eau chaude tous les `jours`, même quand la batterie ne se remplit pas.
//!
//! La règle solaire ([`super::rules`]) n'use jamais la batterie pour le chauffe-eau : en hiver, des
//! jours sombres qui se suivent laissent la cuve froide. Quand la dernière vraie chauffe remonte à
//! `jours` jours locaux, une chauffe en HEAT_PUMP démarre à partir de `debut_h` (le soleil aide au
//! milieu de la journée) et la batterie peut y contribuer, dans des limites strictes :
//! - au plus `batterie_pct` % de sa capacité, comptés sur la seule part du LG (la consommation du
//!   reste de la maison n'est pas imputée) ;
//! - jamais sous `soc_min_pct`, ni réseau connecté ;
//! - au plus `consigne_c` dans la cuve. Le LG continue parfois au-delà de sa consigne et ne transmet sa
//!   température que de loin en loin : elle est estimée entre deux lectures par l'énergie prise
//!   (`degres_par_kwh`), et la chauffe s'arrête sur la première des deux ;
//! - une seule par jour ; arrêtée à la main ou sans effet, elle est reportée au lendemain.
//!
//! Pendant cette chauffe, la coupure rapide et la descente pour décharge ne s'appliquent pas : ces
//! limites les remplacent. Une chauffe solaire d'au moins [`CHAUFFE_VRAIE_WH`] compte aussi, donc la
//! garantie ne sert que si le soleil n'a pas suffi.
//!
//! Le suivi est gardé d'un démarrage à l'autre par un message MQTT retenu ([`SUIVI_TOPIC`]).

use chrono::{DateTime, Duration, Local, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{info, warn};

use crate::config::WaterHeaterConfig;
use crate::types::EnergyState;

/// Suivi retenu, repris au démarrage.
pub const SUIVI_TOPIC: &str = "santuario/persist/chauffe_eau";
/// Raison publiée pendant la chauffe (phrase correspondante dans l'application).
pub const RAISON: &str = "chauffe garantie";

/// Au-dessus, le LG chauffe (en veille : 2 à 130 W par moments ; pompe à chaleur seule : 430 W).
const CHAUFFE_W: f64 = 300.0;
/// Énergie du LG dans un jour local à partir de laquelle la chauffe du jour compte (Wh).
pub const CHAUFFE_VRAIE_WH: f64 = 2000.0;
/// LG à l'arrêt pendant ce temps après avoir chauffé : consigne atteinte.
const ARRET_MIN: i64 = 10;
/// Sans chauffe du LG après ce délai : chauffe sans effet (prise coupée, LG injoignable).
const SANS_EFFET_MIN: i64 = 30;
/// Durée maximale d'une chauffe garantie.
const DUREE_MAX_MIN: i64 = 5 * 60;
/// Au-delà, le temps entre deux relevés n'est pas compté.
const TROU_MAX_SECS: i64 = 120;
/// La prise du LG publie sa mesure par intervalles : au-delà, sa puissance est inconnue.
const PRISE_MAX_AGE_SECS: i64 = 360;
/// Sans message retenu après ce délai, le suivi part de zéro.
const REPRISE_MAX_SECS: i64 = 60;

/// Réglages de la garantie (fichier de configuration, ou curseurs de home-rules).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reglages {
    /// Une vraie chauffe au moins tous les `jours` jours ; sous 1 : garantie désactivée.
    pub jours: f64,
    pub consigne_c: f64,
    pub batterie_pct: f64,
    pub soc_min_pct: f64,
    /// Heures locales de démarrage possibles [debut_h, fin_h[.
    pub debut_h: u32,
    pub fin_h: u32,
    pub capacite_kwh: f64,
    /// Température gagnée par la cuve pour un kWh pris par le LG (°C).
    pub degres_par_kwh: f64,
}

impl Reglages {
    pub fn de(c: &WaterHeaterConfig) -> Self {
        Reglages {
            jours: c.garantie_jours,
            consigne_c: c.garantie_consigne_c,
            batterie_pct: c.garantie_batterie_pct,
            soc_min_pct: c.garantie_soc_min_pct,
            debut_h: c.garantie_debut_h,
            fin_h: c.garantie_fin_h,
            capacite_kwh: c.batterie_capacite_kwh,
            degres_par_kwh: c.garantie_degres_par_kwh,
        }
    }

    pub fn budget_wh(&self) -> f64 {
        self.batterie_pct / 100.0 * self.capacite_kwh * 1000.0
    }

    fn active(&self) -> bool {
        self.jours >= 1.0
    }
}

/// Mesures du moment.
#[derive(Debug, Clone, Copy, Default)]
pub struct Contexte {
    pub soc_pct: Option<f64>,
    pub reseau: bool,
    /// Température de la cuve : lue, puis estimée ([`Suivi::cuve_c`]).
    pub cuve_c: Option<f64>,
    /// Verrou après une coupure pour décharge en cours.
    pub verrou: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnCours {
    pub debut: DateTime<Utc>,
    /// Énergie prise par le LG, et part venue de la batterie (Wh).
    pub lg_wh: f64,
    pub batterie_wh: f64,
    pub a_chauffe: bool,
    /// LG à l'arrêt depuis, après avoir chauffé.
    #[serde(default)]
    pub arret_depuis: Option<DateTime<Utc>>,
}

/// Dernière température transmise par le LG, et énergie qu'il a prise depuis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cuve {
    pub lue_c: f64,
    pub wh: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bilan {
    pub fin: DateTime<Utc>,
    pub raison: String,
    pub lg_wh: f64,
    pub batterie_wh: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Suivi {
    /// Jour local du cumul `jour_wh` (énergie prise par le LG).
    #[serde(default)]
    pub jour: Option<NaiveDate>,
    #[serde(default)]
    pub jour_wh: f64,
    /// Dernière vraie chauffe, solaire ou garantie.
    #[serde(default)]
    pub derniere: Option<DateTime<Utc>>,
    #[serde(default)]
    pub en_cours: Option<EnCours>,
    /// Jour d'une chauffe arrêtée à la main ou sans effet : pas de nouvel essai ce jour-là.
    #[serde(default)]
    pub reportee: Option<NaiveDate>,
    /// Dernière chauffe garantie finie.
    #[serde(default)]
    pub bilan: Option<Bilan>,
    #[serde(default)]
    pub cuve: Option<Cuve>,
}

fn jour_local(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&Local).date_naive()
}

/// Puissance du LG si la mesure de sa prise est récente.
pub fn puissance_lg(s: &EnergyState, now: DateTime<Utc>) -> Option<f64> {
    s.tasmota_wh_last_ts
        .filter(|t| (now - *t).num_seconds() <= PRISE_MAX_AGE_SECS)
        .and(s.tasmota_wh_power_w)
}

impl Suivi {
    /// Température lue sur le LG. Il répète la même valeur entre deux transmissions : seule une valeur
    /// nouvelle repart de zéro.
    pub fn lire_cuve(&mut self, lue_c: Option<f64>) {
        if let Some(t) = lue_c.filter(|t| self.cuve.as_ref().is_none_or(|c| (c.lue_c - t).abs() > 0.01)) {
            self.cuve = Some(Cuve { lue_c: t, wh: 0.0 });
        }
    }

    /// Température de la cuve, estimée depuis la dernière lecture. L'eau puisée et le refroidissement
    /// n'y sont pas : elle est plutôt trop haute, donc la chauffe s'arrête plutôt trop tôt.
    pub fn cuve_c(&self, r: &Reglages) -> Option<f64> {
        self.cuve.as_ref().map(|c| c.lue_c + c.wh / 1000.0 * r.degres_par_kwh)
    }

    /// Compte `duree` passée sous ces puissances. Batterie < 0 : décharge. Puissance du LG inconnue
    /// pendant une chauffe garantie : toute la décharge lui est imputée (le budget tient toujours).
    pub fn compter(&mut self, now: DateTime<Utc>, duree: Duration, lg_w: Option<f64>, batterie_w: Option<f64>) {
        let jour = jour_local(now);
        if self.jour != Some(jour) {
            self.jour = Some(jour);
            self.jour_wh = 0.0;
        }
        if duree <= Duration::zero() || duree.num_seconds() > TROU_MAX_SECS {
            return;
        }
        let h = duree.num_milliseconds() as f64 / 3_600_000.0;
        let lg = lg_w.unwrap_or(0.0).max(0.0);
        self.jour_wh += lg * h;
        let decharge = (-batterie_w.unwrap_or(0.0)).max(0.0);
        if let Some(c) = &mut self.cuve {
            let chauffe = self.en_cours.is_some();
            c.wh += lg_w.map_or(if chauffe { decharge } else { 0.0 }, |_| lg) * h;
        }
        if lg >= CHAUFFE_W && self.jour_wh >= CHAUFFE_VRAIE_WH {
            self.derniere = Some(now);
        }
        if let Some(c) = &mut self.en_cours {
            c.lg_wh += lg * h;
            c.batterie_wh += lg_w.map_or(decharge, |_| decharge.min(lg)) * h;
            if lg >= CHAUFFE_W {
                c.a_chauffe = true;
                c.arret_depuis = None;
            } else if c.a_chauffe && lg_w.is_some() {
                c.arret_depuis.get_or_insert(now);
            }
        }
    }

    /// Jour local de la prochaine chauffe garantie, si aucune vraie chauffe n'a lieu avant.
    pub fn prochaine(&self, now: DateTime<Utc>, r: &Reglages) -> NaiveDate {
        let aujourdhui = jour_local(now);
        let due = self.derniere.map_or(aujourdhui, |t| jour_local(t) + Duration::days(r.jours as i64));
        if due > aujourdhui {
            return due;
        }
        let passee = now.with_timezone(&Local).hour() >= r.fin_h || self.reportee == Some(aujourdhui);
        aujourdhui + Duration::days(i64::from(passee))
    }

    /// Chauffe garantie à démarrer maintenant, ou ce qui la retient (None : rien à signaler, elle
    /// n'est pas due aujourd'hui).
    pub fn a_demarrer(&self, now: DateTime<Utc>, r: &Reglages, c: &Contexte) -> Result<(), Option<String>> {
        if !r.active() || self.en_cours.is_some() || self.prochaine(now, r) != jour_local(now) {
            return Err(None);
        }
        let heure = now.with_timezone(&Local).hour();
        // Marge au démarrage : la part de batterie entière doit tenir au-dessus du plancher.
        let depart = r.soc_min_pct + r.batterie_pct;
        let attente = if heure < r.debut_h {
            return Err(None);
        } else if c.reseau {
            "réseau connecté".to_string()
        } else if c.soc_pct.is_none_or(|s| s < depart) {
            format!("batterie sous {depart:.0} %")
        } else if c.cuve_c.is_some_and(|t| t >= r.consigne_c) {
            format!("cuve déjà à {:.0} °C", c.cuve_c.unwrap_or_default())
        } else if c.verrou {
            "verrou après coupure pour décharge".to_string()
        } else {
            return Ok(());
        };
        Err(Some(attente))
    }

    pub fn demarrer(&mut self, now: DateTime<Utc>) {
        self.en_cours = Some(EnCours { debut: now, lg_wh: 0.0, batterie_wh: 0.0, a_chauffe: false, arret_depuis: None });
    }

    /// Fin de la chauffe en cours : sa raison, et si elle compte comme une vraie chauffe.
    pub fn fin(&self, now: DateTime<Utc>, r: &Reglages, c: &Contexte) -> Option<(String, bool)> {
        let e = self.en_cours.as_ref()?;
        let depuis = (now - e.debut).num_minutes();
        let vraie = e.lg_wh >= CHAUFFE_VRAIE_WH;
        if !r.active() {
            Some(("garantie désactivée".into(), vraie))
        } else if c.reseau {
            Some(("réseau connecté".into(), vraie))
        } else if c.soc_pct.is_some_and(|s| s < r.soc_min_pct) {
            Some((format!("batterie à son plancher de {:.0} %", r.soc_min_pct), vraie))
        } else if e.batterie_wh >= r.budget_wh() {
            Some((format!("part de batterie utilisée ({:.1} kWh)", e.batterie_wh / 1000.0), true))
        } else if c.cuve_c.is_some_and(|t| t >= r.consigne_c) {
            Some((format!("{:.0} °C atteints", r.consigne_c), true))
        } else if e.arret_depuis.is_some_and(|t| (now - t).num_minutes() >= ARRET_MIN) {
            Some(("le LG s'est arrêté".into(), vraie))
        } else if !e.a_chauffe && depuis >= SANS_EFFET_MIN {
            Some(("le LG n'a pas chauffé".into(), false))
        } else if depuis >= DUREE_MAX_MIN {
            Some(("durée maximale".into(), true))
        } else {
            None
        }
    }

    /// Clôt la chauffe en cours. Sans vraie chauffe : reportée au lendemain.
    pub fn terminer(&mut self, now: DateTime<Utc>, raison: &str, vraie: bool) -> Option<Bilan> {
        let e = self.en_cours.take()?;
        if vraie {
            self.derniere = Some(now);
        } else {
            self.reportee = Some(jour_local(now));
        }
        let b = Bilan { fin: now, raison: raison.to_string(), lg_wh: e.lg_wh, batterie_wh: e.batterie_wh };
        self.bilan = Some(b.clone());
        Some(b)
    }

    /// Texte court pour home-rules ; ne change qu'avec l'état (aucune mesure).
    pub fn texte(&self, now: DateTime<Utc>, r: &Reglages, attente: Option<&str>) -> String {
        if !r.active() {
            return "désactivée".into();
        }
        if self.en_cours.is_some() {
            return format!("en cours, jusqu'à {:.0} °C ou {:.0} % de batterie", r.consigne_c, r.batterie_pct);
        }
        let prochaine = self.prochaine(now, r);
        let quand = match (prochaine - jour_local(now)).num_days() {
            0 => "aujourd'hui".to_string(),
            1 => "demain".to_string(),
            _ => format!("le {}", prochaine.format("%d/%m")),
        };
        match attente {
            Some(a) => format!("due aujourd'hui, attend : {a}"),
            None => format!("{quand} à partir de {} h sans chauffe solaire d'ici là", r.debut_h),
        }
    }

    /// État exposé par `/api/rules-status`.
    pub fn statut(&self, now: DateTime<Utc>, r: &Reglages, attente: Option<&str>) -> serde_json::Value {
        let etat = match (&self.en_cours, attente) {
            _ if !r.active() => "desactivee",
            (Some(_), _) => "en_cours",
            (None, Some(_)) => "attend",
            (None, None) => "prevue",
        };
        serde_json::json!({
            "etat": etat,
            "texte": self.texte(now, r, attente),
            "attente": attente,
            "jours": r.jours,
            "consigne_c": r.consigne_c,
            "cuve_estimee_c": self.cuve_c(r).map(|t| (t * 10.0).round() / 10.0),
            "budget_wh": r.budget_wh(),
            "soc_min_pct": r.soc_min_pct,
            "debut_h": r.debut_h,
            "prochaine": r.active().then(|| self.prochaine(now, r)),
            "derniere_ts": self.derniere,
            "en_cours": self.en_cours,
            "bilan": self.bilan,
        })
    }
}

/// Message retenu reçu au démarrage : gardé dans l'état jusqu'à sa reprise par la tâche de
/// contrôle. Seul le premier compte (les suivants sont nos propres messages).
pub async fn on_retained(payload: &str, state: &Arc<RwLock<EnergyState>>) {
    if payload.trim().is_empty() {
        return;
    }
    match serde_json::from_str::<Suivi>(payload) {
        Ok(s) => {
            state.write().await.water_heater_garantie_retenue.get_or_insert(s);
        }
        Err(e) => warn!("Water heater: suivi de la chauffe garantie illisible, ignoré : {e}"),
    }
}

/// Suivi tenu par la tâche de contrôle : reprise, relevés et message retenu.
#[derive(Default)]
pub struct Garantie {
    pub suivi: Suivi,
    /// Repris du message retenu (ou parti de zéro) : rien n'est démarré avant.
    pret: bool,
    debut: Option<DateTime<Utc>>,
    vu: Option<DateTime<Utc>>,
    /// Ce qui retient une chauffe due, au dernier cycle.
    pub attente: Option<String>,
    publie: Option<(DateTime<Utc>, Suivi)>,
}

impl Garantie {
    /// Relevé de la coupure rapide (toutes les 30 s) : reprise au premier passage, puis comptage.
    pub fn relever(&mut self, now: DateTime<Utc>, retenu: Option<Suivi>, lg_w: Option<f64>, batterie_w: Option<f64>, cuve_lue_c: Option<f64>) {
        if !self.pret {
            let debut = *self.debut.get_or_insert(now);
            if let Some(s) = retenu {
                info!("Water heater: suivi de la chauffe garantie repris (dernière vraie chauffe : {:?})", s.derniere);
                self.suivi = s;
            } else if (now - debut).num_seconds() < REPRISE_MAX_SECS {
                return;
            } else {
                info!("Water heater: aucun suivi de chauffe garantie retenu, départ de zéro");
            }
            self.pret = true;
        }
        let duree = self.vu.map_or(Duration::zero(), |t| now - t);
        self.vu = Some(now);
        self.suivi.compter(now, duree, lg_w, batterie_w);
        self.suivi.lire_cuve(cuve_lue_c);
    }

    pub fn pret(&self) -> bool {
        self.pret
    }

    /// Message à retenir : tout de suite quand l'état change, sinon une fois par minute quand seuls
    /// les compteurs ont bougé.
    pub fn a_publier(&mut self, now: DateTime<Utc>) -> Option<String> {
        if !self.pret {
            return None;
        }
        let etat = |s: &Suivi| (s.jour, s.en_cours.as_ref().map(|c| (c.debut, c.a_chauffe)), s.reportee, s.bilan.clone());
        if let Some((t, p)) = &self.publie {
            if *p == self.suivi || (etat(p) == etat(&self.suivi) && (now - *t).num_seconds() < 60) {
                return None;
            }
        }
        self.publie = Some((now, self.suivi.clone()));
        serde_json::to_string(&self.suivi).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const R: Reglages =
        Reglages { jours: 2.0, consigne_c: 45.0, batterie_pct: 5.0, soc_min_pct: 50.0, debut_h: 12, fin_h: 16, capacite_kwh: 66.56, degres_par_kwh: 7.0 };
    const BON: Contexte = Contexte { soc_pct: Some(69.0), reseau: false, cuve_c: Some(13.0), verrou: false };

    fn le(jour: u32, h: u32, m: u32) -> DateTime<Utc> {
        Local.with_ymd_and_hms(2027, 1, jour, h, m, 0).unwrap().with_timezone(&Utc)
    }

    /// Chauffe de `minutes` au pas de 30 s ; renvoie l'heure de fin et la raison si elle se termine.
    fn chauffer(s: &mut Suivi, debut: DateTime<Utc>, minutes: i64, lg: Option<f64>, batt: f64) -> (DateTime<Utc>, Option<(String, bool)>) {
        let mut t = debut;
        while t < debut + Duration::minutes(minutes) {
            t += Duration::seconds(30);
            s.compter(t, Duration::seconds(30), lg, Some(batt));
            if let Some(f) = s.fin(t, &R, &BON) {
                return (t, Some(f));
            }
        }
        (t, None)
    }

    #[test]
    fn due_apres_deux_jours_sans_vraie_chauffe() {
        let mut s = Suivi::default();
        // Jamais chauffé : aujourd'hui, à partir de midi, jusqu'à 16 h.
        assert_eq!(s.a_demarrer(le(2, 11, 59), &R, &BON), Err(None));
        assert_eq!(s.a_demarrer(le(2, 12, 0), &R, &BON), Ok(()));
        assert_eq!(s.a_demarrer(le(2, 15, 59), &R, &BON), Ok(()));
        assert_eq!(s.a_demarrer(le(2, 16, 0), &R, &BON), Err(None));
        assert_eq!(s.prochaine(le(2, 16, 0), &R), le(3, 12, 0).date_naive());
        // Chauffée le 2 : rien le 3, due le 4.
        s.derniere = Some(le(2, 14, 30));
        assert_eq!(s.a_demarrer(le(3, 13, 0), &R, &BON), Err(None));
        assert_eq!(s.a_demarrer(le(4, 12, 0), &R, &BON), Ok(()));
        assert_eq!(s.texte(le(2, 18, 0), &R, None), "le 04/01 à partir de 12 h sans chauffe solaire d'ici là");
        assert_eq!(s.texte(le(3, 18, 0), &R, None), "demain à partir de 12 h sans chauffe solaire d'ici là");
        // Désactivée : jamais.
        let r = Reglages { jours: 0.0, ..R };
        assert_eq!((s.a_demarrer(le(9, 12, 0), &r, &BON), s.texte(le(9, 12, 0), &r, None).as_str()), (Err(None), "désactivée"));
    }

    #[test]
    fn ce_qui_la_retient_est_dit() {
        let s = Suivi::default();
        let a = |c: Contexte| s.a_demarrer(le(2, 13, 0), &R, &c).unwrap_err().unwrap();
        assert_eq!(a(Contexte { reseau: true, ..BON }), "réseau connecté");
        assert_eq!(a(Contexte { soc_pct: Some(54.9), ..BON }), "batterie sous 55 %");
        assert_eq!(a(Contexte { soc_pct: None, ..BON }), "batterie sous 55 %");
        assert_eq!(a(Contexte { cuve_c: Some(47.0), ..BON }), "cuve déjà à 47 °C");
        assert_eq!(a(Contexte { verrou: true, ..BON }), "verrou après coupure pour décharge");
        // Température inconnue : la garantie joue quand même.
        assert_eq!(s.a_demarrer(le(2, 13, 0), &R, &Contexte { cuve_c: None, ..BON }), Ok(()));
        assert_eq!(s.statut(le(2, 13, 0), &R, Some("réseau connecté"))["etat"], "attend");
    }

    #[test]
    fn la_part_de_batterie_est_un_plafond() {
        // LG 2400 W, batterie −1700 W : la part du LG est la décharge, 3,33 kWh en un peu moins de 2 h.
        let mut s = Suivi::default();
        s.demarrer(le(2, 12, 0));
        let (t, fin) = chauffer(&mut s, le(2, 12, 0), 400, Some(2400.0), -1700.0);
        let (raison, vraie) = fin.unwrap();
        assert_eq!((raison.as_str(), vraie), ("part de batterie utilisée (3.3 kWh)", true));
        let c = s.en_cours.clone().unwrap();
        assert!((c.batterie_wh - R.budget_wh()).abs() < 20.0 && c.lg_wh > 4600.0, "{c:?}");
        let b = s.terminer(t, &raison, vraie).unwrap();
        assert_eq!((s.en_cours.is_none(), s.derniere, b.fin), (true, Some(t), t));
        assert_eq!(s.prochaine(t, &R), le(4, 12, 0).date_naive());

        // Décharge plus forte que le LG (four en marche) : seule la part du LG est comptée.
        let mut s = Suivi::default();
        s.demarrer(le(2, 12, 0));
        chauffer(&mut s, le(2, 12, 0), 30, Some(500.0), -4000.0);
        assert!((s.en_cours.clone().unwrap().batterie_wh - 250.0).abs() < 1.0);
        // Prise du LG muette : toute la décharge est comptée, le budget tient toujours.
        let mut s = Suivi::default();
        s.demarrer(le(2, 12, 0));
        s.en_cours.as_mut().unwrap().a_chauffe = true;
        let (t, fin) = chauffer(&mut s, le(2, 12, 0), 200, None, -2000.0);
        assert!(fin.unwrap().0.starts_with("part de batterie") && t <= le(2, 13, 41), "{t}");
    }

    #[test]
    fn autres_fins() {
        // LG arrêté de lui-même : 10 min à l'arrêt après avoir chauffé.
        let mut s = Suivi::default();
        s.demarrer(le(2, 12, 0));
        let (t, fin) = chauffer(&mut s, le(2, 12, 0), 60, Some(2400.0), 300.0);
        assert_eq!(fin, None);
        let (_, fin) = chauffer(&mut s, t, 9, Some(20.0), 300.0);
        assert_eq!(fin, None);
        let (t, fin) = chauffer(&mut s, t + Duration::minutes(9), 5, Some(20.0), 300.0);
        assert_eq!(fin, Some(("le LG s'est arrêté".into(), true)));
        s.terminer(t, "consigne atteinte", true);

        // Prise coupée : sans effet au bout de 30 min, reportée au lendemain sans compter.
        let mut s = Suivi::default();
        s.demarrer(le(2, 12, 0));
        let (t, fin) = chauffer(&mut s, le(2, 12, 0), 60, Some(0.0), -100.0);
        assert_eq!((t, fin.clone()), (le(2, 12, 30), Some(("le LG n'a pas chauffé".into(), false))));
        s.terminer(t, &fin.unwrap().0, false);
        assert_eq!((s.derniere, s.a_demarrer(le(2, 13, 0), &R, &BON)), (None, Err(None)));
        assert_eq!(s.a_demarrer(le(3, 12, 0), &R, &BON), Ok(()));

        // Plancher de la batterie, réseau, durée.
        let mut s = Suivi::default();
        s.demarrer(le(2, 12, 0));
        let f = |c: Contexte, t| s.fin(t, &R, &c);
        assert_eq!(f(Contexte { soc_pct: Some(49.9), ..BON }, le(2, 12, 5)), Some(("batterie à son plancher de 50 %".into(), false)));
        assert_eq!(f(Contexte { reseau: true, ..BON }, le(2, 12, 5)), Some(("réseau connecté".into(), false)));
        assert_eq!(f(BON, le(2, 12, 5)), None);
        let mut s2 = s.clone();
        s2.en_cours.as_mut().unwrap().a_chauffe = true;
        assert_eq!(s2.fin(le(2, 17, 0), &R, &BON), Some(("durée maximale".into(), true)));
    }

    /// Chauffe du 2 janvier 2027 : 13 °C lus à minuit, plus rien avant 49 °C à 14 h 47, 54 °C à l'arrêt
    /// pour 5,84 kWh. Avec l'estimation, elle s'arrête à 45 °C.
    #[test]
    fn quarante_cinq_degres_au_plus() {
        let mut s = Suivi::default();
        s.lire_cuve(Some(13.0));
        s.compter(le(2, 12, 0), Duration::seconds(30), Some(0.0), Some(0.0));
        s.demarrer(le(2, 12, 0));
        let mut t = le(2, 12, 0);
        let fin = loop {
            t += Duration::seconds(30);
            s.compter(t, Duration::seconds(30), Some(2400.0), Some(300.0));
            s.lire_cuve(Some(13.0));
            if let Some(f) = s.fin(t, &R, &Contexte { cuve_c: s.cuve_c(&R), ..BON }) {
                break f;
            }
        };
        assert_eq!(fin, ("45 °C atteints".into(), true));
        let wh = s.en_cours.as_ref().unwrap().lg_wh;
        assert!((4500.0..4650.0).contains(&wh) && t < le(2, 13, 56), "{wh} {t}");
        // Le LG annonce enfin une température : elle remplace l'estimation.
        s.lire_cuve(Some(41.0));
        assert_eq!(s.cuve_c(&R), Some(41.0));
        s.lire_cuve(None);
        assert_eq!(s.statut(t, &R, None)["cuve_estimee_c"], 41.0);
    }

    #[test]
    fn une_chauffe_solaire_compte_et_une_bouffee_non() {
        let mut s = Suivi::default();
        // Entretien de nuit du LG (130 W pendant 2 h) : ne compte pas.
        chauffer(&mut s, le(2, 2, 0), 120, Some(130.0), -130.0);
        assert!(s.derniere.is_none() && s.jour_wh > 250.0);
        // 50 min à 2400 W : deux kWh dépassés avec le cumul du jour.
        chauffer(&mut s, le(2, 13, 0), 50, Some(2400.0), 100.0);
        assert_eq!(s.derniere.map(jour_local), Some(le(2, 12, 0).date_naive()));
        // Le cumul repart à minuit ; un trou dans les relevés n'est pas compté.
        s.compter(le(3, 0, 1), Duration::seconds(30), Some(0.0), None);
        assert_eq!(s.jour_wh, 0.0);
        s.compter(le(3, 10, 0), Duration::hours(3), Some(2400.0), None);
        assert_eq!(s.jour_wh, 0.0);
    }

    #[test]
    fn reprise_apres_un_redemarrage() {
        let mut g = Garantie::default();
        let t = le(2, 12, 30);
        // Rien de retenu : attend une minute avant de partir de zéro.
        g.relever(t, None, None, None, None);
        assert!(!g.pret() && g.a_publier(t).is_none());
        g.relever(t + Duration::seconds(60), None, None, None, None);
        assert!(g.pret());
        let message = g.a_publier(t + Duration::seconds(60)).unwrap();
        assert!(g.a_publier(t + Duration::seconds(61)).is_none(), "rien de nouveau");

        // Chauffe en cours au moment d'un redémarrage : reprise avec son compte d'énergie.
        let mut s: Suivi = serde_json::from_str(&message).unwrap();
        s.demarrer(t);
        chauffer(&mut s, t, 30, Some(2400.0), -1700.0);
        let mut g = Garantie::default();
        g.relever(t + Duration::minutes(32), Some(s.clone()), Some(2400.0), Some(-1700.0), None);
        assert!(g.pret() && g.suivi.en_cours == s.en_cours, "le temps d'arrêt n'est pas compté");
        g.relever(t + Duration::seconds(32 * 60 + 30), None, Some(2400.0), Some(-1700.0), None);
        assert!(g.suivi.en_cours.as_ref().unwrap().batterie_wh > s.en_cours.as_ref().unwrap().batterie_wh);
        // Le message contient tout ce qu'il faut, et un ancien message incomplet reste lisible.
        assert!(serde_json::from_str::<Suivi>("{}").is_ok());
        // Changement d'état : publié tout de suite ; compteurs seuls : une fois par minute.
        let t = t + Duration::minutes(33);
        assert!(g.a_publier(t).is_some());
        g.relever(t, None, Some(2400.0), Some(-1700.0), None);
        assert!(g.a_publier(t + Duration::seconds(30)).is_none());
        assert!(g.a_publier(t + Duration::seconds(61)).is_some());
        g.suivi.terminer(t, "consigne atteinte", true);
        assert!(g.a_publier(t + Duration::seconds(62)).is_some());
    }
}
