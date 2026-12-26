//! Rejeu d'un programme Logic-Mesh de bout en bout : le processus `home-rules rejeu-programme`
//! reçoit un travail (programme préparé, valeurs passées) et rend décisions et actions, à
//! l'heure virtuelle de la période rejouée.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

const E: &str = "00000000-0000-4000-8000-000000000001";
const G: &str = "00000000-0000-4000-8000-000000000002";
const D: &str = "00000000-0000-4000-8000-000000000003";
const A: &str = "00000000-0000-4000-8000-000000000004";
const DB: &str = "00000000-0000-4000-8000-000000000005";
const EM: &str = "00000000-0000-4000-8000-000000000006";
const GM: &str = "00000000-0000-4000-8000-000000000007";
const DM: &str = "00000000-0000-4000-8000-000000000008";

fn lien(n: u32, s: &str, sp: &str, t: &str, tp: &str) -> (String, Value) {
    let id = format!("00000000-0000-4000-9000-{n:012}");
    (id.clone(), json!({"id": id, "sourceBlockUuid": s, "targetBlockUuid": t, "sourceBlockPinName": sp, "targetBlockPinName": tp}))
}

/// Programme préparé : puissance > 1 300 W → décision « essai:brut » ; pendant 4 min →
/// coupure de la prise ; moyenne sur 60 s > 1 300 W → décision « essai:moyenne ».
fn programme() -> Value {
    let liens: serde_json::Map<String, Value> = [
        lien(1, E, "valeur", G, "in1"),
        lien(2, G, "out", D, "in"),
        lien(3, D, "out", A, "declencher"),
        lien(4, G, "out", DB, "valeur"),
        lien(5, EM, "valeur", GM, "in1"),
        lien(6, GM, "out", DM, "valeur"),
    ]
    .into_iter()
    .collect();
    json!({
        "version": 1,
        "blocks": {
            E: {"name": "Entree", "lib": "santuario", "inputs": {
                "objet": {"value": "matter:23"}, "cle": {"value": "power_w"}, "age_max_s": {"value": 0}}},
            G: {"name": "GreaterThan", "lib": "santuario", "inputs": {"in2": {"value": 1300}, "in1": {"value": null}}},
            D: {"name": "OnDelayP", "lib": "santuario", "inputs": {"delay": {"value": 240000}, "in": {"value": null}}},
            A: {"name": "Action", "lib": "santuario", "inputs": {
                "objet": {"value": "prise"}, "action": {"value": "off"}, "declencher": {"value": null}}},
            DB: {"name": "Decision", "lib": "santuario", "inputs": {
                "appareil": {"value": "essai:brut"}, "valeur": {"value": null}, "raison": {"value": "puissance"}}},
            EM: {"name": "Entree", "lib": "santuario", "inputs": {
                "objet": {"value": "matter:23"}, "cle": {"value": "power_w_moy_60s"}, "age_max_s": {"value": 0}}},
            GM: {"name": "GreaterThan", "lib": "santuario", "inputs": {"in2": {"value": 1300}, "in1": {"value": null}}},
            DM: {"name": "Decision", "lib": "santuario", "inputs": {
                "appareil": {"value": "essai:moyenne"}, "valeur": {"value": null}, "raison": {"value": "moyenne"}}},
        },
        "links": liens,
    })
}

fn rejouer(travail: &Value) -> Value {
    let mut p = Command::new(env!("CARGO_BIN_EXE_home-rules"))
        .arg("rejeu-programme")
        .env("RUST_LOG", "warn")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(travail.to_string().as_bytes()).unwrap();
    let s = p.wait_with_output().unwrap();
    serde_json::from_slice(&s.stdout).unwrap_or_else(|e| panic!("{e} : {}", String::from_utf8_lossy(&s.stdout)))
}

fn travail(debut: i64, fin: i64, evenements: Vec<(i64, f64)>) -> Value {
    let min = 60_000;
    json!({
        "id": "essai-rejeu", "nom": "Essai",
        "programme": programme(),
        "blocs": [E, G, D, A, DB, EM, GM, DM],
        "tables": [], "etats": [],
        "debut": debut, "fin": fin,
        "objets": [{"id": "matter:23", "vue": {"id": "matter:23", "disponible": true, "power_w": 0.0}, "maj_ms": debut - 30 * min,
                    "moyennes": {"power_w": [60]}}],
        "evenements": evenements.into_iter().map(|(t, w)| json!([t, "matter:23", {"power_w": w}])).collect::<Vec<_>>(),
        "soleil": {}, "plans": [],
        "roles": {"prise": "matter:23"}, "commandables": ["matter:23"], "proteges": [],
    })
}

/// Minutes (au dixième) depuis `t0` de chaque changement de décision d'un appareil.
fn changements(r: &Value, appareil: &str, t0: i64) -> Vec<(f64, Value)> {
    r["decisions"][appareil]["liste"]
        .as_array()
        .unwrap_or_else(|| panic!("{appareil} : {r:#}"))
        .iter()
        .map(|x| ((((x["ts"].as_i64().unwrap() - t0) as f64) / 6_000.0).round() / 10.0, x["valeur"].clone()))
        .collect()
}

#[test]
fn programme_rejoue_a_l_heure_virtuelle() {
    let min = 60_000;
    let t0 = 1_798_200_000_000; // 25/12/2026, heure ronde
    let r = rejouer(&travail(
        t0,
        t0 + 60 * min,
        vec![(t0 + 10 * min, 2000.0), (t0 + 20 * min, 0.0), (t0 + 30 * min, 2000.0), (t0 + 32 * min, 0.0)],
    ));
    assert!(r.get("erreur").is_none(), "{r:#}");
    let brut = changements(&r, "essai:brut", t0);
    let valeurs: Vec<Value> = brut.iter().map(|x| x.1.clone()).collect();
    assert_eq!(valeurs, vec![json!(false), json!(true), json!(false), json!(true), json!(false)], "{brut:?}");
    for (i, attendu) in [(1, 10.0), (2, 20.0), (3, 30.0), (4, 32.0)] {
        assert!((brut[i].0 - attendu).abs() <= 0.1, "changement {i} à {} min, attendu {attendu} : {brut:?}", brut[i].0);
    }
    let moy = changements(&r, "essai:moyenne", t0);
    let montee = moy.iter().find(|x| x.1 == json!(true)).expect("moyenne au-dessus de 1 300 W");
    // Franchie vers 10 min 39 s ; moyennes recalculées toutes les 30 s, lues toutes les 5 s.
    assert!((10.6..=11.2).contains(&montee.0), "moyenne sur 60 s franchie à {} min : {moy:?}", montee.0);
    let actions = r["actions"]["liste"].as_array().unwrap();
    assert_eq!(actions.len(), 1, "une coupure (4 min au-dessus de 1 300 W de 10 à 20 min) : {r:#}");
    let a = (actions[0]["ts"].as_i64().unwrap() - t0) as f64 / min as f64;
    assert!((14.0..=14.2).contains(&a), "coupure à {a} min");
    assert_eq!(actions[0]["decision"], "envoyée");
    assert_eq!(actions[0]["objet_id"], "matter:23");
}

/// Sept jours d'une puissance qui change toutes les 5 min : durée du calcul (relevée).
#[test]
fn sept_jours() {
    let min = 60_000;
    let t0 = 1_798_200_000_000;
    let fin = t0 + 7 * 1440 * min;
    let ev: Vec<(i64, f64)> = (1..7 * 288).map(|i| (t0 + i * 5 * min, if (i / 3) % 2 == 0 { 2000.0 } else { 0.0 })).collect();
    let r = rejouer(&travail(t0, fin, ev));
    assert!(r.get("erreur").is_none(), "{r:#}");
    let n = r["decisions"]["essai:brut"]["changements"].as_u64().unwrap();
    // Changement tous les 3 pas de 5 min : 7 × 288 / 3 ≈ 672 changements.
    assert!((660..=680).contains(&n), "{n} changements");
    eprintln!("sept jours rejoués en {} s", r["duree_calcul_s"]);
}
