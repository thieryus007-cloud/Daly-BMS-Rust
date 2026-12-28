//! Sujet `plan` : les 48 h prévues par santuario-planificateur (02-donnees.md § 8). Un plan ancien reste
//! transmis avec sa date (`emis_ts`) : c'est l'écran qui le dit.

use chrono::Days;
use serde_json::{json, Value};

use super::ruban::reunir;
use super::solaire::somme;
use super::{centieme, dixieme, Amonts};
use crate::horloge;
use crate::synthese::QUART;

/// États du planificateur en mots ; « écrêtage » se dit « soleil sans emploi ».
fn etat(amont: &str) -> &str {
    match amont {
        "Batterie" => "Sur la batterie",
        "Solaire" => "Au soleil",
        "Charge" => "Charge la batterie",
        "Chauffe-eau" => "Chauffe l’eau",
        "Écrêtage" => "Soleil sans emploi",
        "Écrêtage évité" => "Soleil récupéré",
        autre => autre,
    }
}

fn creneaux(l: &Value) -> Vec<Value> {
    l.as_array().into_iter().flatten().filter_map(|f| {
        let t = |cle: &str| f[cle].as_i64().map(|t| t * 1000);
        Some(json!({
            "debut_ts": t("debut_ts")?, "fin_ts": t("fin_ts")?, "depart_ts": t("depart_ts")?,
            "solaire_pct": f["solaire_pct"].as_f64()?.round(), "economise_wh": f["ecretage_evite_wh"].as_f64().unwrap_or(0.0).round(),
        }))
    }).collect()
}

/// Créneaux de chauffe de l'eau (secondes Unix), quarts voisins réunis.
pub fn chauffe(p: &Value) -> Vec<(i64, i64)> {
    let (Some(ts), Some(w)) = (p["ts"].as_array(), p["chauffe_w"].as_array()) else { return Vec::new() };
    reunir(ts.iter().zip(w).filter(|(_, w)| w.as_f64().is_some_and(|w| w > 0.0)).filter_map(|(t, _)| Some((t.as_i64()? - QUART, t.as_i64()?))), 0)
}

pub fn construire(a: &Amonts, maintenant: i64) -> Option<Value> {
    let p = a.json("plan")?;
    let ts: Vec<i64> = p["ts"].as_array()?.iter().map(Value::as_i64).collect::<Option<_>>()?;
    let serie = |cle: &str| -> Option<Vec<f64>> { p[cle].as_array()?.iter().map(Value::as_f64).collect::<Option<Vec<_>>>().filter(|l| l.len() == ts.len()) };
    let watts = |l: Vec<f64>| l.into_iter().map(f64::round).collect::<Vec<_>>();
    let (soc, chauffe_w) = (serie("soc_pct")?, serie("chauffe_w")?);
    let maison: Vec<f64> = serie("conso_w")?.iter().zip(&chauffe_w).map(|(a, b)| a + b).collect();
    let bas = soc.iter().copied().fold(f64::INFINITY, f64::min);

    // Aujourd'hui : réel puis prévu ; demain : prévu. Le surlendemain est incomplet.
    let rien = Value::Null;
    let (passe, futur) = a.json("prevision").map_or((&rien, &rien), |x| (&x["passe"], &x["futur"]));
    let (plan_ts, plan_maison) = (json!(ts), json!(maison));
    let jours: Vec<_> = (0..2).map(|n| {
        let j = horloge::jour(maintenant) + Days::new(n);
        let b = horloge::bornes(j);
        // Ce qui est passé vient des mesures, la suite de la prévision : aucun quart ne compte deux fois.
        let charniere = passe["ts"].as_array().and_then(|l| l.last()?.as_i64()).unwrap_or(b.0).clamp(b.0, b.1);
        let kwh = |reel: &str, ts: &Value, w: &Value| centieme(somme(&passe["ts"], &passe[reel], (b.0, charniere)) + somme(ts, w, (charniere, b.1)));
        let soleil = |k: &str| kwh("pv_reel", &futur["ts"], &futur["pv"][k]);
        json!({"jour": j.to_string(), "soleil_kwh": soleil("p50"), "soleil_bas_kwh": soleil("p10"), "soleil_haut_kwh": soleil("p90"), "maison_kwh": kwh("conso_reel", &plan_ts, &plan_maison)})
    }).collect();
    let r = &p["resume"];
    Some(json!({
        "emis_ts": p["emis_ts"].as_i64()? * 1000, "ts": ts.iter().map(|t| t * 1000).collect::<Vec<_>>(), "soleil_w": watts(serie("pv_w")?), "maison_w": watts(maison), "batterie_w": watts(serie("batterie_w")?),
        "soc_pct": soc.iter().copied().map(dixieme).collect::<Vec<_>>(), "perdu_w": watts(serie("ecrete_w")?), "chauffe_w": watts(chauffe_w),
        "etat": p["etat"].as_array()?.iter().map(|e| etat(e.as_str().unwrap_or(""))).collect::<Vec<_>>(),
        "chauffe": chauffe(p).into_iter().map(|(a, b)| json!({"debut_ts": a * 1000, "fin_ts": b * 1000})).collect::<Vec<_>>(),
        "lave_linge": creneaux(&p["lave_linge"]), "prechauffage": creneaux(&p["shorai"]),
        "resume": {
            "soc_min_pct": r["soc_min_pct"].as_f64().map(dixieme)?, "soc_min_ts": ts[soc.iter().position(|x| *x == bas)?] * 1000, "perdu_kwh": r["ecrete_kwh"].as_f64()?, "chauffe_kwh": r["chauffe_kwh"].as_f64()?,
            "cout_eur": r["cout_eur"].as_f64()?, "eur_kwh": p["parametres"]["eur_kwh"].as_f64(), "sous_reserve": r["sous_reserve"].as_bool()?,
        },
        "jours": jours,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::contrat::jeu;
    use super::*;

    #[test]
    fn plan_du_jeu_calme() {
        let (a, t) = jeu("calme");
        let d = construire(&a, t).unwrap();
        for k in ["soleil_w", "maison_w", "batterie_w", "soc_pct", "perdu_w", "chauffe_w", "etat"] {
            assert_eq!(d[k].as_array().unwrap().len(), d["ts"].as_array().unwrap().len(), "{k}");
        }
        assert!(d["etat"].as_array().unwrap().iter().all(|e| ["Sur la batterie", "Au soleil", "Charge la batterie", "Chauffe l’eau", "Soleil sans emploi", "Soleil récupéré"].contains(&e.as_str().unwrap())), "{}", d["etat"]);
        let (j, r) = (&d["jours"][0], &d["resume"]);
        assert!(j["soleil_bas_kwh"].as_f64() <= j["soleil_kwh"].as_f64() && j["soleil_kwh"].as_f64() <= j["soleil_haut_kwh"].as_f64() && r["soc_min_ts"].as_i64().unwrap() > t, "{j} {r}");
        // Le jour en cours : même total que la synthèse, au quart en cours près.
        let s = super::super::synthese::construire(&a, &crate::config::essai(), t).unwrap();
        let (x, y) = (j["soleil_kwh"].as_f64().unwrap(), s["energie"]["soleil_prevu_kwh"].as_f64().unwrap());
        assert!((x - y).abs() < 0.6, "{x} contre {y}");
        assert_eq!(d["lave_linge"][0]["economise_wh"], json!(680.0));
    }
}
