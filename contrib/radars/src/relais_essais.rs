//! Fausses cartes des deux modèles, et le vrai relais par son API.

use std::future::IntoFuture;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};

use super::*;
use crate::modele::essai::reponse;

struct Carte {
    modele: Modele,
    cibles: Mutex<Value>,
    reglages: Mutex<Value>,
    piece: Mutex<Value>,
    recu: Mutex<Vec<String>>,
    muette: AtomicBool,
    figee: AtomicBool,
}
type Vers = State<Arc<Carte>>;

/// Une carte répond comme la vraie : elle n'applique que ce qu'elle connaît et rend ses réglages.
async fn carte(modele: Modele) -> (Arc<Carte>, String) {
    let c = Arc::new(Carte { modele, cibles: Mutex::new(reponse(modele, "cibles")), reglages: Mutex::new(reponse(modele, "reglages")), piece: Mutex::new(reponse(modele, "piece")), recu: Mutex::default(), muette: AtomicBool::new(false), figee: AtomicBool::new(false) });
    let lire = |State(c): Vers| async move {
        if c.muette.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        let mut j = c.cibles.lock().unwrap();
        if !c.figee.load(Ordering::SeqCst) {
            j["frameCount"] = json!(j["frameCount"].as_i64().unwrap() + 1);
        }
        Json(j.clone())
    };
    let regler = |State(c): Vers, corps: String| async move {
        c.recu.lock().unwrap().push(corps.clone());
        let mut j = c.reglages.lock().unwrap();
        for (k, v) in corps.split('&').filter_map(|x| x.split_once('=')) {
            let lu = match k { "range_cm" => "rangeCm", "heartbeat_s" => "heartbeatS", "sens_far" if v != "9" => "sensFar", _ => continue };
            j[lu] = json!(v.parse::<i64>().unwrap());
        }
        if let (Modele::B, Some(x)) = (c.modele, corps.strip_prefix("z0_en=")) {
            j["zones"][0]["enabled"] = json!(x.starts_with('1'));
        }
        Json(j.clone())
    };
    let piece = |State(c): Vers, corps: String| async move {
        c.recu.lock().unwrap().push(corps.clone());
        let mut j = c.piece.lock().unwrap();
        for (k, v) in corps.split('&').filter_map(|x| x.split_once('=')) {
            let lu = match k { "radar_height" => "radarHeight", "wall_offset_m" => "wallOffsetM", k => k };
            j[lu] = if k == "mount" { json!(v.parse::<i64>().unwrap()) } else { json!(v.parse::<f64>().unwrap()) };
        }
        Json(j.clone())
    };
    let r = Router::new()
        .route("/hlk_targets.json", get(lire))
        .route("/radar_settings", get(|State(c): Vers| async move { Json(c.reglages.lock().unwrap().clone()) }).post(regler))
        .route("/room_config", get(|State(c): Vers| async move { Json(c.piece.lock().unwrap().clone()) }).post(piece))
        .route("/radar_restart", axum::routing::post(|State(c): Vers| async move { c.recu.lock().unwrap().push("redemarrer".into()); Json(json!({"queued": true})) }))
        .with_state(c.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a = l.local_addr().unwrap().to_string();
    tokio::spawn(axum::serve(l, r).into_future());
    (c, a)
}

async fn relais() -> (Arc<Relais>, String, reqwest::Client) {
    let c = Config::analyser("[radars]\nperiode_ms = 20\ndelai_ms = 200\nmuet_s = 1\nfige_s = 1\nlocales = true").unwrap();
    let r = Relais::nouveau(c, Base::memoire()).await.unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = format!("http://{}/api/v1/radars", l.local_addr().unwrap());
    tokio::spawn(axum::serve(l, crate::web::routeur(r.clone())).into_future());
    (r, b, reqwest::Client::new())
}

async fn attendre(quoi: &str, f: impl Fn() -> bool) {
    for _ in 0..300 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("jamais : {quoi}");
}

#[tokio::test]
async fn un_radar_s_ajoute_avec_sa_seule_adresse() {
    let ((a, ici), (_, la), (r, b, http)) = (carte(Modele::A).await, carte(Modele::B).await, relais().await);
    let poster = |chemin: &str, j: Value| http.post(format!("{b}{chemin}")).json(&j).send();
    let vu: Value = poster("/essai", json!({"adresse": ici})).await.unwrap().json().await.unwrap();
    assert_eq!((&vu["modele"], &vu["nom"], &vu["personnes"], &vu["deja"]), (&json!("HLK-LD6001A"), &json!("Radar 6001A-01"), &json!(1), &Value::Null));
    assert!(r.tous().is_empty(), "un essai ne garde rien");
    for (adresse, code) in [("8.8.8.8", 422), ("exemple.fr", 422), ("192.168.1.50/x", 422), ("127.0.0.1:9", 502)] {
        let rep = poster("", json!({"adresse": adresse})).await.unwrap();
        assert_eq!(rep.status(), code, "{adresse}");
        assert!(!rep.text().await.unwrap().contains(adresse), "l'adresse ne revient pas dans le message");
    }
    let un: Value = poster("", json!({"adresse": ici})).await.unwrap().json().await.unwrap();
    let deux: Value = poster("", json!({"adresse": la, "nom": " Table "})).await.unwrap().json().await.unwrap();
    assert_eq!((&un["id"], &deux["id"], &deux["nom"], &deux["modele"]), (&json!("6001a-01"), &json!("6001b-01"), &json!("Table"), &json!("HLK-LD6001B")));
    assert_eq!(poster("", json!({"adresse": ici})).await.unwrap().status(), 409);

    // Le même document pour les deux modèles.
    attendre("les deux en direct", || r.tous().iter().all(|x| x.document()["etat"] == "direct")).await;
    let l: Value = http.get(&b).send().await.unwrap().json().await.unwrap();
    let cles = |i: usize| l["radars"][i].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(cles(0), cles(1));
    assert_eq!((&l["radars"][0]["personnes"], &l["radars"][1]["personnes"]), (&json!(1), &json!(2)));
    assert!(!l.to_string().contains("127.0.0.1") && !l.to_string().contains("ssid"));
    let p: Value = http.get(format!("{b}/6001a-01/points")).send().await.unwrap().json().await.unwrap();
    assert_eq!(p["points"].as_array().unwrap().len(), 7);

    // Réglages : lus sur la carte, contrôlés, écrits, relus.
    let reg: Value = http.get(format!("{b}/6001a-01/reglages")).send().await.unwrap().json().await.unwrap();
    assert_eq!((&reg["reglages"][0]["nom"], &reg["reglages"][0]["valeur"], &reg["genre_zone"]), (&json!("Portée"), &json!(4.0), &json!("surveillee")));
    let mettre = |chemin: &str, j: Value| http.put(format!("{b}{chemin}")).json(&j).send();
    assert_eq!(mettre("/6001a-01/reglages", json!({"range_cm": 3.5})).await.unwrap().status(), 200);
    assert_eq!(a.recu.lock().unwrap().as_slice(), ["range_cm=350"]);
    assert_eq!(r.un("6001a-01").unwrap().document()["portee_m"], 3.5);
    assert_eq!(mettre("/6001a-01/reglages", json!({"range_cm": 9})).await.unwrap().status(), 422);
    assert_eq!(mettre("/6001a-01/reglages", json!({"sens_far": 9})).await.unwrap().status(), 502, "la carte l'a ignoré : on le dit");
    assert_eq!(mettre("/6001a-01/piece", json!({"largeur_m": 3.2, "longueur_m": 4.5, "hauteur_m": 2.6, "radar_h_m": 1.5, "decalage_m": 1.6, "mur": false})).await.unwrap().status(), 200);
    assert_eq!(r.un("6001a-01").unwrap().document()["radar"], json!([1.6, 2.25, 2.6]));
    let mut z = json!([]);
    (0..6).for_each(|i| z.as_array_mut().unwrap().push(json!({"active": i == 0, "u1": 2.0, "v1": 2.0, "u2": if i == 0 { 3.0 } else { 2.0 }, "v2": if i == 0 { 3.0 } else { 2.0 }})));
    assert_eq!(mettre("/6001b-01/zones", z).await.unwrap().status(), 200);
    assert_eq!(r.un("6001b-01").unwrap().document()["zones"].as_array().unwrap().len(), 1);
    assert_eq!(poster("/6001a-01/redemarrer", json!({})).await.unwrap().status(), 200);
    assert_eq!(a.recu.lock().unwrap().last().unwrap(), "redemarrer");

    // Nom, délai, plan ; puis le retrait, et le numéro suivant.
    assert_eq!(mettre("/6001a-01", json!({"nom": "Salon", "absence_s": 60, "quarts": 1})).await.unwrap().status(), 200);
    assert_eq!(mettre("/6001a-01", json!({"quarts": 4})).await.unwrap().status(), 422);
    assert_eq!(mettre("/6001a-01", json!({"adresse": la})).await.unwrap().status(), 409);
    let gardees = r.fiches().await.unwrap();
    assert_eq!((gardees[0].nom.as_str(), gardees[0].absence_s, gardees[0].quarts, gardees[0].piece.unwrap().largeur_m), ("Salon", 60, 1, 3.2), "gardé pour le prochain démarrage");
    assert_eq!(http.delete(format!("{b}/6001a-01")).send().await.unwrap().status(), 200);
    assert_eq!((r.tous().len(), http.get(format!("{b}/6001a-01/points")).send().await.unwrap().status().as_u16()), (1, 404));
}

#[tokio::test]
async fn une_coupure_n_est_jamais_une_absence() {
    let ((c, ici), (r, _, _)) = (carte(Modele::B).await, relais().await);
    let x = r.ajouter(&ici, None).await.unwrap();
    attendre("présence", || x.message().is_some_and(|m| m["available"] == true && m["values"]["occupied"] == true)).await;
    c.muette.store(true, Ordering::SeqCst);
    attendre("muette", || x.document()["etat"] == "muet").await;
    let (m, d) = (x.message().unwrap(), x.document());
    assert_eq!((&m["available"], &m["values"]["occupied"]), (&json!(false), &json!(true)), "indisponible, jamais « personne »");
    assert_eq!((&d["presence"], &d["personnes"], d["cibles"].as_array().unwrap().len()), (&Value::Null, &Value::Null, 0));
    assert!(maintenant() - d["depuis"].as_i64().unwrap() >= 1000, "datée de la dernière réponse");
    c.muette.store(false, Ordering::SeqCst);
    attendre("de retour", || x.document()["etat"] == "direct").await;

    // La carte répond mais le radar ne mesure plus : une image arrêtée ne prouve rien.
    c.figee.store(true, Ordering::SeqCst);
    attendre("figé", || x.document()["etat"] == "fige").await;
    assert_eq!(x.message().unwrap()["available"], false);
    c.figee.store(false, Ordering::SeqCst);
    attendre("reparti", || x.document()["etat"] == "direct").await;
}

#[tokio::test]
async fn carte_des_positions() {
    let ((c, ici), (r, _, _)) = (carte(Modele::A).await, relais().await);
    // Une personne à (1 ; 1) du radar, une autre 90 cm derrière le mur.
    c.cibles.lock().unwrap()["targets"] = json!([{"id": 1, "x": 1.0, "y": 1.0, "z": 1.0}, {"id": 2, "x": 2.9, "y": 0.0, "z": 1.0}]);
    let x = r.ajouter(&ici, None).await.unwrap();
    attendre("deux cibles", || x.document()["cibles"].as_array().unwrap().len() == 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let m = r.carte("6001a-01", 24).await.unwrap();
    let l = m["carres"].as_array().unwrap();
    assert_eq!((l.len(), &l[0][0], &l[0][1], x.message().unwrap()["values"]["people"].clone()), (1, &json!(12), &json!(12), json!(1)), "{m}");
    let avant = l[0][2].as_i64().unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(r.carte("6001a-01", 24).await.unwrap()["carres"][0][2].as_i64().unwrap() > avant, "les relevés s'ajoutent");
    r.finir().await;
    assert_eq!(x.message().unwrap()["available"], false, "à l'arrêt, plus rien n'est du direct");
}
