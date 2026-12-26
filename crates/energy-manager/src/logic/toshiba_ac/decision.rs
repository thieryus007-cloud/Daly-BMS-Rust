//! Décision de home-rules pour une unité Toshiba (phase 6 du socle de supervision).
//!
//! home-rules (programmes `shorai-31-programme`, `shorai-32-programme`, `shorai-33-programme`,
//! bloc `Decision`) publie, retenu, sur `santuario/home-rules/decision/toshiba:<unité>` :
//! `{appareil, valeur, raison, automatisme, etat, ts, periode_s}` — `valeur` =
//! `{action, mode, preset, power_level, target_temp, fan}` (action `on`, `off` ou `free` ;
//! réglage absent ou nul = non imposé), `etat` = état de l'automatisme (`observation` ou
//! `actif`), `ts` en ms Unix, republié toutes les `periode_s` (60 s).
//!
//! Interrupteur `toshiba_ac.pilotes` : par unité, `energy-manager` (ses règles, défaut) ou
//! `automatismes`. En `automatismes`, la décision remplace l'action et les réglages du créneau
//! seulement si elle est lisible, d'un automatisme **actif** et âgée d'au plus
//! `decision_max_age_secs` ; sinon retour automatique aux règles d'energy-manager. Les
//! garde-fous restent ceux de la règle : mode manuel, suspension, hors saison, unité hors
//! ligne, budget (délestage, démarrages échelonnés), préparation avant mise en marche, délai
//! entre deux commandes, réglages refusés, et au moins 20 min entre deux bascules de
//! préréglage en marche.
//!
//! **Budget** (phase 9.2) : le programme `toshiba-budget-programme` publie sur
//! `santuario/home-rules/decision/toshiba:budget` la même enveloppe, `valeur` =
//! `{delester, demarrer}` (nom d'une unité de `zones` ou nul). Interrupteur
//! `toshiba_ac.budget_pilote` : même règle de fraîcheur ; appliquée à la place du choix
//! d'energy-manager (unité à délester, unité à démarrer), garde-fous gardés (stabilisation,
//! arrêt minimal, délai entre deux commandes, préparation, jamais de démarrage au-dessus du
//! budget).

use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;

use super::schedule::{Applied, BudgetApplied, RunSettings, SlotAction, FANS, MODES, POWER_LEVELS, PRESETS};
use crate::logic::water_heater::decision::Pilote;

/// Une décision reçue de home-rules pour une unité.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// `On`, `Off` ou `Free`.
    pub action: SlotAction,
    /// Réglages imposés d'une décision `on` (mode absent = chauffage).
    pub reglages: RunSettings,
    pub raison: Option<String>,
    pub automatisme: Option<String>,
    /// Automatisme actif (`etat` = `actif`) ; en observation, la décision n'est jamais appliquée.
    pub actif: bool,
    /// Heure de publication (champ `ts`).
    pub ts: DateTime<Utc>,
    /// Trace de la décision (`trace_id`, contrats du socle § 6), reprise par la commande qui
    /// l'applique ; absente ou invalide : ignorée.
    pub trace_id: Option<String>,
}

impl Decision {
    /// Ce que la règle applique à la place du créneau.
    pub fn applied(&self) -> Applied {
        Applied {
            action: self.action,
            settings: self.reglages.clone(),
            raison: self.raison.clone().unwrap_or_else(|| "décision de home-rules".into()),
            automatisme: self.automatisme.clone(),
        }
    }
}

/// Réglage texte : absent ou nul = non imposé ; sinon une des valeurs permises.
fn texte(v: &serde_json::Map<String, Value>, k: &str, permis: &[&str]) -> Result<Option<String>, String> {
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if permis.contains(&s.as_str()) => Ok(Some(s.clone())),
        Some(autre) => Err(format!("{k} inattendu : {autre}")),
    }
}

/// Réglage entier (une valeur JSON entière, même écrite `50.0`) : absent ou nul = non imposé.
fn entier(v: &serde_json::Map<String, Value>, k: &str, ok: impl Fn(u8) -> bool) -> Result<Option<u8>, String> {
    match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x
            .as_f64()
            .filter(|f| f.fract() == 0.0 && (0.0..=255.0).contains(f))
            .map(|f| f as u8)
            .filter(|n| ok(*n))
            .map(Some)
            .ok_or_else(|| format!("{k} inattendu : {x}")),
    }
}

/// Décision tirée d'un message. Mode strict : action `on`, `off` ou `free` exactement, et
/// chaque réglage d'une décision `on` dans les valeurs acceptées par la règle (jamais de
/// valeur par défaut sur une valeur inconnue).
pub fn parse(payload: &[u8]) -> Result<Decision, String> {
    let v: Value = serde_json::from_slice(payload).map_err(|e| format!("JSON illisible : {e}"))?;
    let val = v.get("valeur").and_then(Value::as_object).ok_or("valeur absente ou pas un objet")?;
    let action = match val.get("action").and_then(Value::as_str) {
        Some("on") => SlotAction::On,
        Some("off") => SlotAction::Off,
        Some("free") => SlotAction::Free,
        autre => return Err(format!("action inattendue : {autre:?}")),
    };
    let reglages = if action == SlotAction::On {
        RunSettings {
            mode: texte(val, "mode", &MODES)?.unwrap_or_else(|| "heat".into()),
            preset: texte(val, "preset", &PRESETS)?,
            power_level: entier(val, "power_level", |n| POWER_LEVELS.contains(&n))?,
            target_temp: entier(val, "target_temp", |n| (5..=30).contains(&n))?,
            fan: texte(val, "fan", &FANS)?,
        }
    } else {
        RunSettings::default()
    };
    let ts_ms = v.get("ts").and_then(Value::as_i64).ok_or("ts absent")?;
    let ts = Utc.timestamp_millis_opt(ts_ms).single().ok_or("ts invalide")?;
    let champ = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(Decision {
        action,
        reglages,
        raison: champ("raison"),
        automatisme: champ("automatisme"),
        actif: v.get("etat").and_then(Value::as_str) == Some("actif"),
        ts,
        trace_id: trace_id(&v),
    })
}

/// Décision de budget reçue de home-rules (`toshiba:budget`).
#[derive(Debug, Clone, PartialEq)]
pub struct DecisionBudget {
    /// Unité à délester maintenant (nulle : aucune).
    pub delester: Option<String>,
    /// Unité à démarrer maintenant (nulle : aucune).
    pub demarrer: Option<String>,
    pub raison: Option<String>,
    pub automatisme: Option<String>,
    pub actif: bool,
    pub ts: DateTime<Utc>,
    pub trace_id: Option<String>,
}

impl DecisionBudget {
    /// Ce que le budget applique à la place du choix d'energy-manager.
    pub fn applied(&self) -> BudgetApplied {
        BudgetApplied {
            delester: self.delester.clone(),
            demarrer: self.demarrer.clone(),
            raison: self.raison.clone().unwrap_or_else(|| "décision de home-rules".into()),
            automatisme: self.automatisme.clone(),
        }
    }
}

/// Décision de budget tirée d'un message. Mode strict : `valeur` objet aux seules clés
/// `delester` et `demarrer`, chacune nulle ou le nom d'une unité de `unites` ; jamais la même
/// unité à délester et à démarrer.
pub fn parse_budget(payload: &[u8], unites: &[String]) -> Result<DecisionBudget, String> {
    let v: Value = serde_json::from_slice(payload).map_err(|e| format!("JSON illisible : {e}"))?;
    let val = v.get("valeur").and_then(Value::as_object).ok_or("valeur absente ou pas un objet")?;
    if let Some(k) = val.keys().find(|k| !["delester", "demarrer"].contains(&k.as_str())) {
        return Err(format!("clé inattendue : {k}"));
    }
    let unite = |k: &str| -> Result<Option<String>, String> {
        match val.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if unites.iter().any(|u| u == s) => Ok(Some(s.clone())),
            Some(autre) => Err(format!("{k} inattendu : {autre}")),
        }
    };
    let delester = unite("delester")?;
    let demarrer = unite("demarrer")?;
    if delester.is_some() && delester == demarrer {
        return Err("délester et démarrer la même unité".into());
    }
    let ts_ms = v.get("ts").and_then(Value::as_i64).ok_or("ts absent")?;
    let ts = Utc.timestamp_millis_opt(ts_ms).single().ok_or("ts invalide")?;
    let champ = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Ok(DecisionBudget {
        delester,
        demarrer,
        raison: champ("raison"),
        automatisme: champ("automatisme"),
        actif: v.get("etat").and_then(Value::as_str) == Some("actif"),
        ts,
        trace_id: trace_id(&v),
    })
}

/// `trace_id` d'une décision, s'il est valide.
fn trace_id(v: &Value) -> Option<String> {
    v.get("trace_id").and_then(Value::as_str).filter(|t| socle::ident::trace_valide(t)).map(str::to_string)
}

/// Avance tolérée de l'horodatage d'une décision sur l'horloge locale (même machine).
const MAX_AVANCE_SECS: i64 = 60;

/// Décision applicable (`Ok`), ou raison du retour aux règles d'energy-manager (None : pilote
/// `energy-manager`, rien à signaler). `d` : (automatisme actif, heure de publication).
fn applicable(pilote: Pilote, d: Option<(bool, DateTime<Utc>)>, now: DateTime<Utc>, max_age_secs: u64) -> Result<(), Option<String>> {
    if pilote == Pilote::EnergyManager {
        return Err(None);
    }
    let Some((actif, ts)) = d else { return Err(Some("décision de home-rules absente".into())) };
    if !actif {
        return Err(Some("automatisme de home-rules pas actif (observation)".into()));
    }
    let age = (now - ts).num_seconds();
    if age < -MAX_AVANCE_SECS {
        return Err(Some(format!("décision datée de {} s dans le futur", -age)));
    }
    if age > max_age_secs as i64 {
        return Err(Some(format!("décision périmée ({age} s > {max_age_secs} s)")));
    }
    Ok(())
}

/// Décision applicable, ou raison du retour aux règles d'energy-manager (None : pilote
/// `energy-manager`, rien à signaler).
pub fn choisir(pilote: Pilote, d: Option<&Decision>, now: DateTime<Utc>, max_age_secs: u64) -> Result<&Decision, Option<String>> {
    applicable(pilote, d.map(|d| (d.actif, d.ts)), now, max_age_secs)?;
    d.ok_or(None)
}

/// Décision de budget applicable, ou raison du retour au choix d'energy-manager.
pub fn choisir_budget(
    pilote: Pilote,
    d: Option<&DecisionBudget>,
    now: DateTime<Utc>,
    max_age_secs: u64,
) -> Result<&DecisionBudget, Option<String>> {
    applicable(pilote, d.map(|d| (d.actif, d.ts)), now, max_age_secs)?;
    d.ok_or(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(valeur: Value, etat: &str, ts: DateTime<Utc>) -> Vec<u8> {
        json!({
            "appareil": "toshiba:Shorai-32", "valeur": valeur, "raison": "créneau 00:00 on sans relance",
            "automatisme": "shorai-32-programme", "etat": etat, "ts": ts.timestamp_millis(), "periode_s": 60,
        })
        .to_string()
        .into_bytes()
    }

    fn marche() -> Value {
        json!({"action": "on", "mode": "heat", "preset": "eco", "power_level": 50, "target_temp": 20, "fan": null})
    }

    #[test]
    fn parse_strict() {
        let t = Utc.timestamp_opt(1_798_137_123, 0).unwrap();
        let d = parse(&message(marche(), "actif", t)).unwrap();
        assert_eq!(
            d,
            Decision {
                action: SlotAction::On,
                reglages: RunSettings {
                    mode: "heat".into(),
                    preset: Some("eco".into()),
                    power_level: Some(50),
                    target_temp: Some(20),
                    fan: None,
                },
                raison: Some("créneau 00:00 on sans relance".into()),
                automatisme: Some("shorai-32-programme".into()),
                actif: true,
                ts: t,
                trace_id: None,
            }
        );
        let mut m: Value = serde_json::from_slice(&message(marche(), "actif", t)).unwrap();
        m["trace_id"] = json!("hr-1798137123000-4");
        assert_eq!(parse(m.to_string().as_bytes()).unwrap().trace_id.as_deref(), Some("hr-1798137123000-4"));
        m["trace_id"] = json!("pas valide !");
        assert_eq!(parse(m.to_string().as_bytes()).unwrap().trace_id, None);
        // Message réel de home-rules (24/12) : arrêt, réglages nuls ; en observation.
        let arret = parse(
            r#"{"appareil":"toshiba:Shorai-33","automatisme":"shorai-33-programme","etat":"observation","periode_s":60,"raison":"créneau 00:00 off","ts":1798137123545,"valeur":{"action":"off","fan":null,"mode":null,"power_level":null,"preset":null,"target_temp":null}}"#
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(arret.action, SlotAction::Off);
        assert!(!arret.actif);
        // Mode absent = chauffage ; entier écrit en flottant accepté.
        let d = parse(&message(json!({"action": "on", "power_level": 75.0}), "actif", t)).unwrap();
        assert_eq!(d.reglages.mode, "heat");
        assert_eq!(d.reglages.power_level, Some(75));
        assert_eq!(parse(&message(json!({"action": "free"}), "actif", t)).unwrap().action, SlotAction::Free);
        // Valeurs refusées : rien d'inconnu n'est appliqué.
        let refus = |v: Value| parse(&message(v, "actif", t)).unwrap_err();
        assert!(refus(json!({"action": "eco50"})).contains("action"));
        assert!(refus(json!({"action": "on", "preset": "turbo"})).contains("preset"));
        assert!(refus(json!({"action": "on", "power_level": 60})).contains("power_level"));
        assert!(refus(json!({"action": "on", "power_level": 50.5})).contains("power_level"));
        assert!(refus(json!({"action": "on", "target_temp": 31})).contains("target_temp"));
        assert!(refus(json!({"action": "on", "mode": "HEAT"})).contains("mode"));
        assert!(refus(json!({"action": "on", "fan": 3})).contains("fan"));
        assert!(parse(br#"{"valeur": "on", "ts": 1}"#).is_err(), "valeur objet exigée");
        assert!(parse(br#"{"valeur": {"action": "off"}}"#).is_err(), "ts exigé");
        assert!(parse(b"pas du json").is_err());
    }

    #[test]
    fn choisir_et_retour_automatique() {
        let now = Utc.timestamp_opt(1_798_137_123, 0).unwrap();
        let s = |n: i64| now - chrono::Duration::seconds(n);
        let d = |actif: bool, age: i64| Decision {
            action: SlotAction::Off,
            reglages: RunSettings::default(),
            raison: None,
            automatisme: None,
            actif,
            ts: s(age),
            trace_id: None,
        };
        assert_eq!(choisir(Pilote::EnergyManager, Some(&d(true, 10)), now, 180), Err(None));
        let ok = d(true, 180);
        assert_eq!(choisir(Pilote::Automatismes, Some(&ok), now, 180), Ok(&ok));
        let e = |r: Result<&Decision, Option<String>>| r.unwrap_err().unwrap();
        assert!(e(choisir(Pilote::Automatismes, None, now, 180)).contains("absente"));
        assert!(e(choisir(Pilote::Automatismes, Some(&d(false, 10)), now, 180)).contains("observation"));
        assert!(e(choisir(Pilote::Automatismes, Some(&d(true, 181)), now, 180)).contains("périmée"));
        assert!(e(choisir(Pilote::Automatismes, Some(&d(true, -61)), now, 180)).contains("futur"));
        assert!(choisir(Pilote::Automatismes, Some(&d(true, -60)), now, 180).is_ok());
        assert_eq!(ok.applied().raison, "décision de home-rules");
    }

    fn budget(valeur: Value, etat: &str, ts: DateTime<Utc>) -> Vec<u8> {
        json!({
            "appareil": "toshiba:budget", "valeur": valeur, "raison": "au-dessus du budget : délester Shorai-31",
            "automatisme": "toshiba-budget-programme", "etat": etat, "ts": ts.timestamp_millis(), "periode_s": 60,
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn budget_strict_et_retour_automatique() {
        let unites: Vec<String> = ["Shorai-31", "Shorai-32", "Shorai-33"].map(String::from).to_vec();
        let t = Utc.timestamp_opt(1_798_137_123, 0).unwrap();
        let d = parse_budget(&budget(json!({"delester": "Shorai-31", "demarrer": null}), "actif", t), &unites).unwrap();
        assert_eq!(
            d,
            DecisionBudget {
                delester: Some("Shorai-31".into()),
                demarrer: None,
                raison: Some("au-dessus du budget : délester Shorai-31".into()),
                automatisme: Some("toshiba-budget-programme".into()),
                actif: true,
                ts: t,
                trace_id: None,
            }
        );
        assert_eq!(d.applied().delester.as_deref(), Some("Shorai-31"));
        let rien = parse_budget(&budget(json!({}), "observation", t), &unites).unwrap();
        assert_eq!((rien.delester, rien.demarrer, rien.actif), (None, None, false));
        let refus = |v: Value| parse_budget(&budget(v, "actif", t), &unites).unwrap_err();
        assert!(refus(json!({"delester": "Shorai-34"})).contains("delester"), "unité inconnue");
        assert!(refus(json!({"demarrer": 32})).contains("demarrer"));
        assert!(refus(json!({"delester": "Shorai-32", "demarrer": "Shorai-32"})).contains("même unité"));
        assert!(refus(json!({"delester": null, "arreter": "Shorai-31"})).contains("clé inattendue"));
        assert!(parse_budget(br#"{"valeur": "Shorai-31", "ts": 1}"#, &unites).is_err(), "valeur objet exigée");
        assert!(parse_budget(br#"{"valeur": {}}"#, &unites).is_err(), "ts exigé");

        let now = t + chrono::Duration::seconds(30);
        assert_eq!(choisir_budget(Pilote::EnergyManager, Some(&d), now, 180), Err(None));
        assert_eq!(choisir_budget(Pilote::Automatismes, Some(&d), now, 180), Ok(&d));
        let e = |r: Result<&DecisionBudget, Option<String>>| r.unwrap_err().unwrap();
        assert!(e(choisir_budget(Pilote::Automatismes, None, now, 180)).contains("absente"));
        let obs = DecisionBudget { actif: false, ..d.clone() };
        assert!(e(choisir_budget(Pilote::Automatismes, Some(&obs), now, 180)).contains("observation"));
        assert!(e(choisir_budget(Pilote::Automatismes, Some(&d), t + chrono::Duration::seconds(181), 180)).contains("périmée"));
    }
}
