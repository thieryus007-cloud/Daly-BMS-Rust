//! Simulation d'une règle d'alerte PromQL sur une période passée : l'expression est
//! évaluée sur la période (`eval_range`, au pas choisi), puis la machine d'état du
//! moteur (`alert_rules::apply`) avance pas à pas comme en service. Il en sort les
//! épisodes (déclenchement, effacement, durée), les notifications qui seraient parties
//! (cooldown compris) et leur nombre par jour. Rien n'est écrit, rien n'est envoyé.
//!
//! Limite, rendue dans le résultat : au-delà de l'intervalle d'évaluation du moteur, le
//! pas approche `for_secs` (un dépassement plus court que le pas peut passer inaperçu).

use crate::bridges::alert_rules::{self, EventKind, InstanceState, RuleCfg};
use metrics_store::promql::RangeSeries;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// Période la plus longue d'une simulation.
pub const MAX_JOURS: i64 = 14;
/// Points par série au plus (limite de l'évaluateur, marge comprise).
pub const MAX_PAS: i64 = 10_000;
/// Épisodes détaillés dans le résultat (tous sont comptés).
const EPISODES_LISTES: usize = 100;

/// Pas de la simulation : au moins `pas_ms`, assez grand pour rester sous [`MAX_PAS`].
pub fn pas_effectif(debut_ms: i64, fin_ms: i64, pas_ms: i64) -> i64 {
    let duree = (fin_ms - debut_ms).max(1);
    let min = (duree + MAX_PAS - 1) / MAX_PAS;
    pas_ms.max(min).max(1000)
}

fn heure_locale(ts_ms: i64, format: &str) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ts_ms).single().map(|t| t.format(format).to_string()).unwrap_or_default()
}

/// Rejoue `rule` sur les séries évaluées de `debut_ms` à `fin_ms` au pas `pas_ms`.
/// `notify` : notifications activées dans le fichier de règles en service (sinon le
/// moteur est en observation et rien ne partirait, quelle que soit la règle).
pub fn simuler(rule: &RuleCfg, series: &[RangeSeries], debut_ms: i64, fin_ms: i64, pas_ms: i64, notify: bool) -> Value {
    let moteur_notifie = notify;
    let notify = notify && !rule.observation;
    // Valeurs par instant : instant → (instance → valeur).
    let mut par_instant: BTreeMap<i64, HashMap<String, f64>> = BTreeMap::new();
    let mut t = debut_ms;
    while t <= fin_ms {
        par_instant.insert(t, HashMap::new());
        t += pas_ms;
    }
    let mut instances_vues = BTreeMap::new();
    for s in series {
        let cle = alert_rules::instance_key(&s.labels);
        instances_vues.insert(cle.clone(), s.samples.len());
        for (ts, v) in &s.samples {
            if v.is_finite() {
                par_instant.entry(*ts).or_default().insert(cle.clone(), *v);
            }
        }
    }

    let mut instances: HashMap<String, InstanceState> = HashMap::new();
    let mut ouverts: HashMap<String, (i64, f64, f64)> = HashMap::new();
    let mut episodes: Vec<Value> = Vec::new();
    let (mut n_episodes, mut declenchements, mut effacements, mut notifications, mut sans_notification) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut par_jour: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut duree_totale_ms: i64 = 0;
    let mut noter = |episodes: &mut Vec<Value>, instance: &str, debut: i64, fin: Option<i64>, v_debut: f64, v_max: f64| {
        let d = fin.unwrap_or(fin_ms) - debut;
        duree_totale_ms += d;
        if episodes.len() < EPISODES_LISTES {
            episodes.push(json!({
                "instance": alert_rules::key_labels(instance),
                "debut": heure_locale(debut, "%d/%m %H:%M"),
                "fin": fin.map(|f| heure_locale(f, "%d/%m %H:%M")),
                "duree_min": (d as f64 / 60_000.0 * 10.0).round() / 10.0,
                "valeur_au_declenchement": v_debut,
                "valeur_extreme": v_max,
            }));
        }
    };
    for (ts, observe) in &par_instant {
        for (instance, v) in observe {
            if let Some((_, _, extreme)) = ouverts.get_mut(instance) {
                *extreme = if rule.below.is_some() && rule.above.is_none() { extreme.min(*v) } else { extreme.max(*v) };
            }
        }
        for ch in alert_rules::apply(rule, &mut instances, observe, *ts) {
            let Some(tr) = ch.transition else { continue };
            let jour = heure_locale(*ts, "%Y-%m-%d");
            match tr.kind {
                EventKind::Fired => {
                    declenchements += 1;
                    let part = tr.notify && notify;
                    if tr.notify {
                        notifications += 1;
                    } else {
                        sans_notification += 1;
                    }
                    let e = par_jour.entry(jour).or_default();
                    e.0 += 1;
                    if part {
                        e.1 += 1;
                    }
                    ouverts.insert(ch.instance.clone(), (*ts, tr.value, tr.value));
                }
                EventKind::Resolved => {
                    effacements += 1;
                    if let Some((debut, v0, extreme)) = ouverts.remove(&ch.instance) {
                        n_episodes += 1;
                        noter(&mut episodes, &ch.instance, debut, Some(*ts), v0, extreme);
                    }
                }
            }
        }
    }
    let en_cours: Vec<Value> = ouverts.keys().map(|k| json!(alert_rules::key_labels(k))).collect();
    for (instance, (debut, v0, extreme)) in &ouverts {
        n_episodes += 1;
        noter(&mut episodes, instance, *debut, None, *v0, *extreme);
    }
    let jours = (fin_ms - debut_ms) as f64 / 86_400_000.0;
    let mut avertissements = Vec::new();
    if series.is_empty() {
        avertissements.push("l'expression ne renvoie aucune série sur la période : la règle ne se déclencherait jamais (nom de métrique ou étiquettes à vérifier)".to_string());
    }
    if (rule.for_secs as i64) * 1000 < pas_ms && rule.for_secs > 0 {
        avertissements.push(format!("for_secs ({} s) plus court que le pas ({} s) : approché", rule.for_secs, pas_ms / 1000));
    }
    if pas_ms > 60_000 {
        avertissements.push(format!("pas de {} s (le moteur évalue plus souvent) : un dépassement plus court peut passer inaperçu", pas_ms / 1000));
    }
    if !moteur_notifie {
        avertissements.push("le moteur est en observation (notify = false) : aucune notification ne partirait, quelle que soit la règle".into());
    } else if rule.observation {
        avertissements.push("règle en observation (brouillon) : aucune notification ne partirait tant que l'utilisateur ne l'en sort pas ; « dues » donne ce qui partirait ensuite".into());
    }
    if rule.above.is_none() && rule.below.is_none() {
        avertissements.push("ni above ni below : toute série présente déclenche".into());
    }
    let max_jour = par_jour.values().map(|(d, _)| *d).max().unwrap_or(0);
    json!({
        "regle": rule.id,
        "periode": {
            "debut": debut_ms, "fin": fin_ms,
            "texte": format!("du {} au {}", heure_locale(debut_ms, "%d/%m %H:%M"), heure_locale(fin_ms, "%d/%m %H:%M")),
            "jours": (jours * 10.0).round() / 10.0,
        },
        "pas_s": pas_ms / 1000,
        "series": instances_vues.len(),
        "instances": instances_vues.keys().take(20).map(|k| json!(alert_rules::key_labels(k))).collect::<Vec<_>>(),
        "declenchements": declenchements,
        "effacements": effacements,
        "notifications": {
            "dues": notifications,
            "retenues_par_cooldown": sans_notification,
            "parties_avec_le_mode_actuel": if notify { notifications } else { 0 },
            "max_par_jour": max_jour,
            "moyenne_par_jour": if jours > 0.0 { ((declenchements as f64 / jours) * 10.0).round() / 10.0 } else { 0.0 },
        },
        "par_jour": par_jour.iter().map(|(j, (d, p))| json!({"jour": j, "declenchements": d, "notifiees": p})).collect::<Vec<_>>(),
        "episodes": {
            "total": n_episodes,
            "duree_totale_h": (duree_totale_ms as f64 / 3_600_000.0 * 10.0).round() / 10.0,
            "liste": episodes,
            "liste_tronquee": n_episodes > EPISODES_LISTES,
        },
        "en_cours_a_la_fin": en_cours,
        "avertissements": avertissements,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regle(above: Option<f64>, clear: Option<f64>, for_secs: u64, cooldown_secs: u64) -> RuleCfg {
        RuleCfg {
            id: "essai".into(),
            description: "Essai".into(),
            expr: "x".into(),
            above,
            below: None,
            clear,
            for_secs,
            severity: "warning".into(),
            cooldown_secs,
            observation: false,
            brouillon: None,
        }
    }

    fn serie(valeurs: &[f64], pas_ms: i64) -> RangeSeries {
        let mut labels = BTreeMap::new();
        labels.insert("bms".to_string(), "1".to_string());
        RangeSeries { labels, samples: valeurs.iter().enumerate().map(|(i, v)| (i as i64 * pas_ms, *v)).collect() }
    }

    /// Deux dépassements : le premier tient `for_secs`, le second non ; hystérésis par
    /// `clear` ; un troisième dépassement dans le cooldown est déclenché sans notification.
    #[test]
    fn episodes_for_clear_et_cooldown() {
        let pas = 60_000;
        // 0-2 : bas ; 3-6 : haut (4 pas ≥ 120 s) ; 7 : entre clear et above (tient) ;
        // 8 : bas (efface) ; 9 : haut 1 pas (pas assez) ; 10 : bas ; 11-14 : haut (cooldown).
        let v = [1.0, 1.0, 1.0, 9.0, 9.0, 9.0, 9.0, 6.0, 1.0, 9.0, 1.0, 9.0, 9.0, 9.0, 9.0, 1.0];
        let r = simuler(&regle(Some(8.0), Some(5.0), 120, 3600), &[serie(&v, pas)], 0, 15 * pas, pas, true);
        assert_eq!(r["declenchements"], 2, "{r:#}");
        assert_eq!(r["effacements"], 2, "{r:#}");
        assert_eq!(r["notifications"]["dues"], 1, "{r:#}");
        assert_eq!(r["notifications"]["retenues_par_cooldown"], 1, "{r:#}");
        assert_eq!(r["episodes"]["total"], 2);
        assert_eq!(r["episodes"]["liste"][0]["valeur_extreme"], 9.0);
        assert!(r["en_cours_a_la_fin"].as_array().unwrap().is_empty());
    }

    #[test]
    fn observation_et_aucune_serie() {
        let r = simuler(&regle(Some(8.0), None, 0, 0), &[], 0, 3_600_000, 60_000, false);
        assert_eq!(r["declenchements"], 0);
        let a = r["avertissements"].as_array().unwrap();
        assert!(a.iter().any(|x| x.as_str().unwrap().contains("aucune série")), "{r:#}");
        assert!(a.iter().any(|x| x.as_str().unwrap().contains("observation")), "{r:#}");
    }

    #[test]
    fn regle_en_observation() {
        let pas = 60_000;
        let mut r0 = regle(Some(8.0), None, 0, 0);
        r0.observation = true;
        let r = simuler(&r0, &[serie(&[1.0, 9.0, 1.0], pas)], 0, 2 * pas, pas, true);
        assert_eq!(r["notifications"]["dues"], 1);
        assert_eq!(r["notifications"]["parties_avec_le_mode_actuel"], 0, "{r:#}");
        assert_eq!(r["par_jour"][0]["notifiees"], 0);
    }

    #[test]
    fn episode_ouvert_a_la_fin() {
        let pas = 60_000;
        let r = simuler(&regle(Some(8.0), None, 0, 0), &[serie(&[1.0, 9.0, 9.0], pas)], 0, 2 * pas, pas, true);
        assert_eq!(r["declenchements"], 1);
        assert_eq!(r["en_cours_a_la_fin"].as_array().unwrap().len(), 1);
        assert!(r["episodes"]["liste"][0]["fin"].is_null());
    }

    /// Observation et brouillon traversent l'enregistrement d'une version (TOML relu).
    #[test]
    fn brouillon_aller_retour_toml() {
        let mut r = regle(Some(8.0), Some(5.0), 60, 900);
        r.observation = true;
        r.brouillon = Some(crate::bridges::alert_rules::Brouillon {
            auteur: "ia".into(),
            demande: "prévenir si « x » dépasse 8".into(),
            explication: "seuil 8, retour 5".into(),
            cree_ms: 42,
        });
        let f = crate::bridges::alert_rules::RulesFile {
            interval_secs: 15,
            notify: true,
            rules: vec![r.clone(), regle(Some(1.0), None, 0, 0)],
            routing: Default::default(),
        };
        let mut f2 = f.clone();
        f2.rules[1].id = "autre".into();
        let (texte, relu) = crate::bridges::alerts::render_rules(&f2).unwrap();
        assert_eq!(relu.rules[0], r, "{texte}");
        assert!(!relu.rules[1].observation && relu.rules[1].brouillon.is_none());
        assert!(!texte.contains("observation = false"), "{texte}");
    }

    #[test]
    fn pas_borne() {
        assert_eq!(pas_effectif(0, 3_600_000, 15_000), 15_000);
        assert!((14 * 86_400_000) / pas_effectif(0, 14 * 86_400_000, 15_000) <= MAX_PAS);
    }
}
