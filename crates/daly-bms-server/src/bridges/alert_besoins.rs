//! Pré-liste des besoins d'alerte (docs/ETUDE-pre-listes-automatismes.md § 5) : règles PromQL
//! proposées d'après les métriques présentes dans la base et les règles en place. Une règle
//! proposée n'apparaît que si ses métriques existent ; elle disparaît dès qu'une règle en
//! service lit sa métrique principale (en observation : « en observation »).

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::alert_rules::RuleCfg;

struct Candidat {
    famille: &'static str,
    titre: &'static str,
    raison: &'static str,
    etat: &'static str,
    detail: Option<&'static str>,
    /// Métrique principale (couverture) ; toutes celles de `metriques` doivent exister.
    metrique: &'static str,
    metriques: &'static [&'static str],
    id: &'static str,
    description: &'static str,
    expr: &'static str,
    above: Option<f64>,
    below: Option<f64>,
    clear: Option<f64>,
    for_secs: u64,
    severity: &'static str,
    cooldown_secs: u64,
}

const fn c(
    famille: &'static str,
    titre: &'static str,
    raison: &'static str,
    metrique: &'static str,
    id: &'static str,
    description: &'static str,
    expr: &'static str,
) -> Candidat {
    Candidat {
        famille,
        titre,
        raison,
        etat: "possible",
        detail: None,
        metrique,
        metriques: &[],
        id,
        description,
        expr,
        above: None,
        below: None,
        clear: None,
        for_secs: 0,
        severity: "warning",
        cooldown_secs: 3600,
    }
}

fn candidats() -> Vec<Candidat> {
    vec![
        Candidat {
            above: Some(1.5),
            for_secs: 30,
            severity: "critical",
            ..c(
                "Énergie",
                "Commutateur de sources au neutre",
                "L'ATS en position centrale coupe AC-1 et AC-2 (double déclenché).",
                "ats_active_source",
                "ats_neutre",
                "ATS au neutre : maison sans source AC",
                "ats_active_source",
            )
        },
        Candidat {
            above: Some(0.0),
            for_secs: 30,
            severity: "critical",
            ..c("Énergie", "Défaut du commutateur de sources", "Le code de défaut de l'ATS n'est pas surveillé.", "ats_fault", "ats_defaut", "ATS : code de défaut", "ats_fault")
        },
        Candidat {
            etat: "a_preciser",
            detail: Some("changements de source fréquents (relevés sur 24 h) : dire si une bascule doit alerter ; règle en observation d'abord"),
            above: Some(0.0),
            cooldown_secs: 1800,
            ..c(
                "Énergie",
                "Bascule du commutateur de sources",
                "Aucun suivi des passages AC-1 MultiPlus ↔ AC-2 Inverter RS.",
                "ats_active_source",
                "ats_bascule",
                "ATS : changement de source dans les 10 dernières minutes",
                "changes(ats_active_source[10m])",
            )
        },
        Candidat {
            below: Some(0.5),
            for_secs: 120,
            severity: "critical",
            ..c(
                "Énergie",
                "MultiPlus à l'arrêt",
                "L'état du MultiPlus (AC-1) n'est pas surveillé.",
                "venus_inverter_state",
                "multiplus_arret",
                "MultiPlus (AC-1) à l'arrêt depuis 2 min",
                "venus_inverter_state",
            )
        },
        Candidat {
            above: Some(0.0),
            for_secs: 60,
            severity: "critical",
            ..c("Énergie", "Alarme de l'Inverter RS", "Les alarmes de l'Inverter RS (AC-2) ne sont pas surveillées.", "venus_inverter_rs_alarm", "inverter_rs_alarme", "Inverter RS (AC-2) : alarme", "venus_inverter_rs_alarm")
        },
        Candidat {
            above: Some(0.0),
            for_secs: 60,
            severity: "critical",
            ..c("Énergie", "Code d'erreur de l'Inverter RS", "Le code d'erreur de l'Inverter RS (AC-2) n'est pas surveillé.", "venus_inverter_rs_error_code", "inverter_rs_erreur", "Inverter RS (AC-2) : code d'erreur", "venus_inverter_rs_error_code")
        },
        Candidat {
            below: Some(0.5),
            for_secs: 300,
            ..c("Énergie", "Inverter RS déconnecté du GX", "La connexion de l'Inverter RS au GX n'est pas surveillée.", "venus_inverter_rs_connected", "inverter_rs_deconnecte", "Inverter RS : déconnecté du GX depuis 5 min", "venus_inverter_rs_connected")
        },
        Candidat {
            above: Some(0.0),
            for_secs: 300,
            ..c("Batteries", "Pack BMS hors ligne", "Les modules hors ligne des BMS ne sont pas surveillés.", "bms_modules_offline", "bms_hors_ligne", "BMS : module hors ligne depuis 5 min", "bms_modules_offline")
        },
        Candidat {
            above: Some(0.0),
            for_secs: 600,
            ..c("Batteries", "Pack qui bloque la charge", "Un pack peut bloquer la charge sans message.", "bms_modules_blocking_charge", "bms_charge_bloquee", "BMS : charge bloquée depuis 10 min", "bms_modules_blocking_charge")
        },
        Candidat {
            above: Some(0.0),
            for_secs: 60,
            severity: "critical",
            ..c("Batteries", "Pack qui bloque la décharge", "Un pack peut bloquer la décharge sans message.", "bms_modules_blocking_discharge", "bms_decharge_bloquee", "BMS : décharge bloquée", "bms_modules_blocking_discharge")
        },
        Candidat {
            etat: "a_preciser",
            detail: Some("seuil à choisir : 2 °C proposé (3 °C relevé sur un pack fin décembre ; charge limitée par le froid)"),
            below: Some(2.0),
            clear: Some(4.0),
            for_secs: 900,
            ..c("Batteries", "Batterie trop froide", "Seule la température haute des packs est surveillée.", "bms_temp_min", "bms_froid", "BMS : pack sous 2 °C depuis 15 min", "bms_temp_min")
        },
        Candidat {
            above: Some(75.0),
            clear: Some(70.0),
            for_secs: 600,
            ..c("Pi5", "Température du processeur du Pi5", "La température du Pi5 n'est pas surveillée.", "pi5_cpu_temp_c", "pi5_temperature", "Pi5 : processeur au-dessus de 75 °C depuis 10 min", "pi5_cpu_temp_c")
        },
        Candidat {
            above: Some(90.0),
            clear: Some(85.0),
            for_secs: 900,
            ..c("Pi5", "Mémoire du Pi5", "La mémoire du Pi5 n'est pas surveillée.", "pi5_memory_percent", "pi5_memoire", "Pi5 : mémoire utilisée au-dessus de 90 % depuis 15 min", "pi5_memory_percent")
        },
        Candidat {
            below: Some(0.5),
            for_secs: 120,
            severity: "critical",
            ..c("Pi5", "Service du Pi5 arrêté", "L'état des services du Pi5 n'est pas surveillé.", "pi5_service_active", "pi5_service", "Pi5 : service arrêté depuis 2 min", "pi5_service_active")
        },
        Candidat {
            below: Some(0.5),
            for_secs: 300,
            ..c("Pi5", "Service réseau du Pi5 arrêté", "Les services réseau (MQTT, GX) ne sont pas surveillés.", "pi5_network_service_active", "pi5_service_reseau", "Pi5 : service réseau arrêté depuis 5 min", "pi5_network_service_active")
        },
        Candidat {
            below: Some(0.5),
            for_secs: 120,
            severity: "critical",
            ..c("Pi5", "Port série du Pi5 en défaut", "Le port série des BMS n'est pas surveillé.", "pi5_serial_port_ok", "pi5_port_serie", "Pi5 : port série en défaut depuis 2 min", "pi5_serial_port_ok")
        },
        Candidat {
            etat: "a_preciser",
            detail: Some("seuil à choisir : 5000 W pendant 5 min proposé (maximum relevé sur 7 jours fin décembre : environ 4400 W)"),
            above: Some(5000.0),
            for_secs: 300,
            ..c("Consommation", "Consommation de la maison élevée", "Aucun message en cas de forte consommation.", "house_power_w", "maison_conso_haute", "Maison : plus de 5000 W depuis 5 min", "house_power_w")
        },
    ]
}

/// La règle lit-elle la métrique (nom entier, pas un préfixe d'un autre nom) ?
fn lit(expr: &str, metrique: &str) -> bool {
    let mut debut = 0;
    while let Some(i) = expr[debut..].find(metrique) {
        let a = debut + i;
        let b = a + metrique.len();
        let avant = expr[..a].chars().next_back();
        let apres = expr[b..].chars().next();
        let mot = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':');
        if !mot(avant) && !mot(apres) {
            return true;
        }
        debut = b;
    }
    false
}

/// Besoins d'alerte : `metriques` présentes dans la base, `regles` PromQL en place.
pub fn calculer(metriques: &BTreeSet<String>, regles: &[RuleCfg]) -> Vec<Value> {
    let mut sortie = Vec::new();
    for c in candidats() {
        if !metriques.contains(c.metrique) || !c.metriques.iter().all(|m| metriques.contains(*m)) {
            continue;
        }
        let couvrants: Vec<&RuleCfg> = regles.iter().filter(|r| r.id == c.id || lit(&r.expr, c.metrique)).collect();
        if couvrants.iter().any(|r| !r.observation) {
            continue;
        }
        let etat = if couvrants.is_empty() { c.etat } else { "en_observation" };
        let rule = RuleCfg {
            id: c.id.into(),
            description: c.description.into(),
            expr: c.expr.into(),
            above: c.above,
            below: c.below,
            clear: c.clear,
            for_secs: c.for_secs,
            severity: c.severity.into(),
            cooldown_secs: c.cooldown_secs,
            observation: true,
            brouillon: None,
        };
        let mut v = json!({
            "id": c.id, "famille": c.famille, "titre": c.titre, "raison": c.raison, "etat": etat,
            "rule": rule,
            "couvert_par": couvrants.iter().map(|r| json!({"id": r.id, "observation": r.observation})).collect::<Vec<_>>(),
        });
        if let Some(d) = c.detail {
            v["detail"] = json!(d);
        }
        sortie.push(v);
    }
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridges::alert_routing::RoutingCfg;
    use crate::bridges::alert_rules::{validate, RulesFile, DEFAULT_INTERVAL_SECS};

    fn regle(id: &str, expr: &str, observation: bool) -> RuleCfg {
        serde_json::from_value(json!({"id": id, "expr": expr, "above": 1.0, "observation": observation})).unwrap()
    }

    #[test]
    fn regles_proposees_valides() {
        let rules: Vec<RuleCfg> = candidats()
            .into_iter()
            .map(|c| RuleCfg {
                id: c.id.into(),
                description: c.description.into(),
                expr: c.expr.into(),
                above: c.above,
                below: c.below,
                clear: c.clear,
                for_secs: c.for_secs,
                severity: c.severity.into(),
                cooldown_secs: c.cooldown_secs,
                observation: true,
                brouillon: None,
            })
            .collect();
        let file = RulesFile { interval_secs: DEFAULT_INTERVAL_SECS, notify: false, rules, routing: RoutingCfg::default() };
        validate(&file, &crate::bridges::alerts::NATIVE_RULE_IDS).expect("règles proposées valides");
    }

    #[test]
    fn metriques_absentes_et_couverture() {
        let m: BTreeSet<String> = ["ats_active_source", "pi5_cpu_temp_c", "pi5_memory_percent"].iter().map(|s| s.to_string()).collect();
        let b = calculer(&m, &[]);
        let ids: Vec<&str> = b.iter().map(|x| x["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["ats_neutre", "ats_bascule", "pi5_temperature", "pi5_memoire"]);
        assert_eq!(b[0]["rule"]["observation"], json!(true));
        // Règle en service sur la métrique : besoin retiré ; en observation : signalé.
        let b = calculer(&m, &[regle("chaud", "max_over_time(pi5_cpu_temp_c[5m])", false), regle("mem", "pi5_memory_percent", true)]);
        assert!(b.iter().all(|x| x["id"] != "pi5_temperature"));
        let mem = b.iter().find(|x| x["id"] == "pi5_memoire").unwrap();
        assert_eq!(mem["etat"], "en_observation");
        // Un nom plus long qui commence pareil ne couvre pas.
        assert!(!lit("pi5_cpu_temp_c_moy", "pi5_cpu_temp_c"));
        assert!(lit("abs(pi5_cpu_temp_c - 3)", "pi5_cpu_temp_c"));
    }
}
