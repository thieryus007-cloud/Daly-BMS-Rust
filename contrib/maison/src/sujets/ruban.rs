//! Sujet `ruban` : 48 h passées et 48 h prévues, au quart d'heure (docs/dashboards/02-donnees.md § 8).

use std::collections::HashMap;

use serde_json::{json, Value};

use super::{frais, Amonts};
use crate::synthese::{Fenetre, QUART};

const EAU_W: f64 = 150.0;
const LINGE_W: f64 = 10.0;

fn liste<'a>(v: &'a Value, chemin: &str) -> &'a [Value] {
    v.pointer(chemin).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}
fn watts(l: &[Value]) -> Vec<Value> {
    l.iter().map(|x| x.as_f64().map_or(Value::Null, |w| (w.round() as i64).into())).collect()
}
fn dixiemes(l: &[Value]) -> Vec<Value> {
    l.iter().map(|x| x.as_f64().map_or(Value::Null, |s| ((s * 10.0).round() / 10.0).into())).collect()
}
fn ms(l: &[Value]) -> Vec<i64> {
    l.iter().filter_map(Value::as_i64).map(|t| t * 1000).collect()
}

/// Réunit des intervalles triés séparés de moins de `trou`.
fn reunir(l: impl IntoIterator<Item = (i64, i64)>, trou: i64) -> Vec<(i64, i64)> {
    let mut r: Vec<(i64, i64)> = Vec::new();
    for (a, b) in l {
        match r.last_mut() {
            Some(d) if a - d.1 <= trou => d.1 = d.1.max(b),
            _ => r.push((a, b)),
        }
    }
    r
}

/// Cycles du lave-linge, en secondes, d'après ses relevés de puissance ; un cycle en cours va jusqu'à `maintenant`.
fn cycles(valeurs: &[Value], maintenant: i64) -> Vec<(i64, i64)> {
    let mut v: Vec<(i64, f64)> = valeurs.iter().filter_map(|x| Some((x["ts"].as_i64()? / 1000, x["valeur"].as_f64()?))).collect();
    v.sort_by_key(|x| x.0);
    let fins = v.iter().skip(1).map(|x| x.0).chain([maintenant]);
    let marche: Vec<_> = v.iter().zip(fins).filter(|(x, _)| x.1 >= LINGE_W).map(|(x, fin)| (x.0, fin)).collect();
    reunir(marche, 599).into_iter().filter(|(a, b)| b - a >= 300).collect()
}

pub fn construire(a: &Amonts, maintenant: i64) -> Option<Value> {
    let p = a.json("prevision")?;
    // À la minute : un bloc en cours ne change pas le document à chaque relevé.
    let minute = maintenant / 60_000 * 60;
    let ts = ms(liste(p, "/passe/ts"));
    let passe = json!({
        "ts": ts, "soleil_w": watts(liste(p, "/passe/pv_reel")), "soleil_prevu_w": watts(liste(p, "/passe/pv_veille/p50")),
        "maison_w": watts(liste(p, "/passe/conso_reel")), "soc_pct": dixiemes(liste(p, "/passe/soc")),
    });

    let plan = a.json("plan").filter(|p| frais(&p["emis_ts"], maintenant));
    let du_plan = |cle: &str| plan.map_or(&[][..], |p| p[cle].as_array().map_or(&[], Vec::as_slice));
    let rang: HashMap<i64, usize> = du_plan("ts").iter().enumerate().filter_map(|(i, t)| Some((t.as_i64()?, i))).collect();
    let nombre = |l: &[Value], i: usize| l.get(i).and_then(Value::as_f64);
    let mut futur: [Vec<Value>; 6] = Default::default();
    let bandes = ["p50", "p10", "p90"].map(|k| liste(p, &format!("/futur/pv/{k}")));
    for (i, t) in liste(p, "/futur/ts").iter().enumerate().filter_map(|(i, t)| Some((i, t.as_i64()?))) {
        let Some(k) = rang.get(&t).copied().filter(|_| t > maintenant / 1000) else { continue };
        let quart = (|| {
            let pv = [nombre(bandes[0], i)?, nombre(bandes[1], i)?, nombre(bandes[2], i)?];
            Some((pv, nombre(du_plan("conso_w"), k)? + nombre(du_plan("chauffe_w"), k)?, nombre(du_plan("soc_pct"), k)?))
        })();
        if let Some((pv, maison, soc)) = quart {
            let w = |x: f64| Value::from(x.round() as i64);
            for (s, x) in futur.iter_mut().zip([(t * 1000).into(), w(pv[0]), w(pv[1]), w(pv[2]), w(maison), ((soc * 10.0).round() / 10.0).into()]) {
                s.push(x);
            }
        }
    }

    let mut blocs = Vec::new();
    let mut bloc = |usage: &str, (debut, fin): (i64, i64), prevu: bool, noms: &[&str]| {
        blocs.push(json!({"usage": usage, "debut_ts": debut * 1000, "fin_ts": fin * 1000, "prevu": prevu, "noms": noms}));
    };
    // Un créneau prévu commence au plus tôt maintenant.
    let a_venir = |l: Vec<(i64, i64)>| l.into_iter().filter(|x| x.1 > minute).map(|(a, b)| (a.max(minute), b)).collect::<Vec<_>>();
    let eau = &["Eau chaude", "Eau"];
    let chauffe_en_cours = a.point("lg:chauffe-eau/power_w").is_some_and(|w| w >= EAU_W);
    let quarts = a.json("eau").map_or(&[][..], |e| liste(e, "/data/result/0/values")).iter()
        .filter(|v| v[1].as_str().and_then(|w| w.parse::<f64>().ok()).is_some_and(|w| w >= EAU_W)).filter_map(|v| v[0].as_f64()).map(|t| (t as i64 - QUART, t as i64));
    for (a, b) in reunir(quarts, 0) {
        bloc("eau", (a, if chauffe_en_cours && minute - b < 2 * QUART { minute } else { b }), false, eau);
    }
    let chauffe = du_plan("ts").iter().zip(du_plan("chauffe_w")).filter(|(_, w)| w.as_f64().is_some_and(|w| w > 0.0)).filter_map(|(t, _)| t.as_i64()).map(|t| (t - QUART, t));
    a_venir(reunir(chauffe, 0)).into_iter().for_each(|x| bloc("eau", x, true, eau));
    let passes = cycles(a.liste("linge", "/valeurs"), minute);
    let tourne = passes.last().is_some_and(|c| c.1 >= minute);
    passes.into_iter().for_each(|x| bloc("electro", x, false, &["Lave-linge", "Linge"]));
    let fenetres = |cle: &str| a_venir(plan.map_or_else(Vec::new, |p| Fenetre::lire(&p[cle]).iter().map(|f| (f.debut, f.fin)).collect()));
    fenetres("lave_linge").into_iter().take(usize::from(!tourne)).for_each(|x| bloc("electro", x, true, &["Lave-linge conseillé", "Lave-linge", "Linge"]));
    fenetres("shorai").into_iter().for_each(|x| bloc("clim", x, true, &["Préchauffage", "Chauffer", "Clim"]));

    let [f_ts, soleil, bas, haut, maison, soc] = futur;
    Some(json!({
        "pas_s": QUART, "debut_ts": ts.first().map_or(maintenant, |t| t - QUART * 1000), "passe": passe,
        "futur": {"ts": f_ts, "soleil_w": soleil, "soleil_bas_w": bas, "soleil_haut_w": haut, "maison_w": maison, "soc_pct": soc}, "blocs": blocs,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn intervalles_reunis() {
        let v = |l: &[(i64, f64)]| l.iter().map(|(t, w)| json!({"ts": t * 1000, "valeur": w})).collect::<Vec<_>>();
        assert_eq!(reunir([(0, 900), (900, 1800), (3600, 4500)], 0), [(0, 1800), (3600, 4500)]);
        let l = v(&[(9000, 0.0), (4000, 0.5), (1000, 400.0), (2000, 3.0), (2500, 60.0), (5000, 900.0), (5100, 0.0)]);
        assert_eq!(cycles(&l, 10_000), [(1000, 4000)], "trou de 500 s réuni, marche de 100 s écartée");
        assert_eq!(cycles(&v(&[(1000, 400.0)]), 2000), [(1000, 2000)], "cycle en cours");
    }

    #[test]
    fn jeux_enregistres() {
        let (mut a, t) = super::super::contrat::jeu("calme");
        let r = construire(&a, t).unwrap();
        let n = |c: &str| r.pointer(c).unwrap().as_array().unwrap().len();
        assert_eq!((n("/passe/ts"), n("/passe/soc_pct"), n("/futur/ts"), n("/futur/soc_pct")), (192, 192, 192, 192));
        assert!(r["futur"]["ts"][0].as_i64().unwrap() > t && r["passe"]["ts"][191].as_i64().unwrap() <= t);
        let prevus: Vec<_> = r["blocs"].as_array().unwrap().iter().filter(|b| b["prevu"] == true).map(|b| b["noms"][0].as_str().unwrap()).collect();
        assert!(prevus.contains(&"Lave-linge conseillé") && prevus.contains(&"Préchauffage") && prevus.contains(&"Eau chaude"), "{prevus:?}");
        let mut vieux = a.json("plan").unwrap().clone();
        vieux["emis_ts"] = (t / 1000 - 3 * 3600).into();
        a.docs.insert("plan", Arc::new(super::super::Doc { json: vieux, ts: t }));
        let r = construire(&a, t).unwrap();
        assert!(r["futur"]["ts"].as_array().unwrap().is_empty() && r["blocs"].as_array().unwrap().iter().all(|b| b["prevu"] == false), "plan trop vieux : pas d'avenir");
    }
}
