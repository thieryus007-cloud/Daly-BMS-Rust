//! Une commande de bout en bout, contre un petit amont : lampes de daly-bms-server et relevé de home-rules.

use super::*;
use crate::base::Base;
use axum::extract::Path;
use axum::routing::{get, post};
use axum::Router;
use std::future::IntoFuture;

/// Lampe 2 obéit, 7 accepte sans rien faire, 3 refuse ; tout ce qui est reçu est noté.
#[derive(Default)]
struct Banc {
    etats: Mutex<HashMap<i64, bool>>,
    recu: Mutex<Vec<(i64, Value, String)>>,
}

async fn amont(b: Arc<Banc>) -> String {
    let recevoir = |State(b): State<Arc<Banc>>, Path(n): Path<i64>, h: HeaderMap, Json(v): Json<Value>| async move {
        b.recu.lock().unwrap().push((n, v.clone(), h["x-forwarded-for"].to_str().unwrap().into()));
        tokio::time::sleep(Duration::from_millis(60)).await;
        if n == 3 {
            return (StatusCode::BAD_GATEWAY, Json(json!({"ok": false, "error": "appareil injoignable"})));
        }
        if n == 2 {
            b.etats.lock().unwrap().insert(2, v["action"] == "on");
        }
        (StatusCode::OK, Json(json!({"ok": true})))
    };
    let point = |n: i64| json!({"id": format!("matter:{n}/on"), "objet": format!("matter:{n}"), "cle": "on", "type": "booleen", "nom": "on", "source": {}, "commande": {"actions": ["on", "off", "toggle"]}});
    let registre = json!({"points": [point(2), point(3), point(7), point(8)]});
    let valeurs = |State(b): State<Arc<Banc>>| async move {
        let e = b.etats.lock().unwrap();
        let l: Vec<_> = [2, 3, 7, 8].iter().map(|n| json!({"point": format!("matter:{n}/on"), "valeur": e.get(n).copied().unwrap_or(false), "ts": 1000, "disponible": true, "qualite": "mesuree"})).collect();
        Json(json!({"valeurs": l}))
    };
    let r = Router::new()
        .route("/api/v1/matter/nodes/{id}/command", post(recevoir))
        .route("/api/v1/socle/registre", get(move || async move { Json(registre) }))
        .route("/api/v1/socle/valeurs", get(valeurs))
        .with_state(b);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(axum::serve(l, r).into_future());
    base
}

async fn maison(actives: bool) -> (Arc<Maison>, Arc<Banc>) {
    let (b, mut c) = (Arc::new(Banc::default()), crate::config::essai());
    c.amont.daly = amont(b.clone()).await;
    (c.amont.home_rules, c.amont.energy_manager) = (c.amont.daly.clone(), c.amont.daly.clone());
    c.commandes.actives = actives;
    let m = Maison::nouvelle(c, Base::memoire()).await.unwrap();
    tokio::spawn(m.clone().tenir());
    for _ in 0..100 {
        if m.magasin.valeur("matter:2/on").is_some() {
            return (m, b);
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("aucun relevé");
}

fn demande(objet: &str, valeur: Value) -> Demande {
    Demande { objet: objet.into(), cle: "on".into(), valeur, id_client: "c1".into() }
}
fn ici() -> Origine {
    Origine { page: Some("http://192.0.2.1:8100/lumieres".into()), navigateur: None, adresse: "192.0.2.10".into() }
}
async fn journal(m: &Arc<Maison>) -> Vec<Value> {
    lister(State(m.clone()), Query(Recherche { objet: None, limite: None })).await.unwrap().0.as_array().unwrap().clone()
}
/// Attend la fin de la commande `id` et rend sa ligne du journal.
async fn fin(m: &Arc<Maison>, id: i64) -> Value {
    for _ in 0..200 {
        if let Some(l) = journal(m).await.into_iter().find(|l| l["id"] == id && l["etat"] != "envoyee") {
            return l;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("commande {id} jamais finie");
}

#[tokio::test]
async fn confirmee_refusee_remplacee() {
    let (m, b) = maison(true).await;
    let id = demander(&m, demande("matter:2", json!(true)), ici()).await.unwrap();
    let l = fin(&m, id).await;
    assert_eq!((l["etat"].as_str(), l["valeur"].clone(), l["par"].as_str()), (Some("confirmee"), json!(true), Some("page /lumieres, 192.0.2.10")));
    assert!(l["delai_ms"].as_i64().unwrap() < 2_000);
    assert_eq!(b.recu.lock().unwrap()[0], (2, json!({"action": "on"}), "192.0.2.10".to_string()));
    assert_eq!(m.magasin.valeur("matter:2/on").unwrap().v, json!(true), "la page a déjà la valeur relue");

    let id = demander(&m, demande("matter:3", json!(true)), ici()).await.unwrap();
    let l = fin(&m, id).await;
    assert_eq!((l["etat"].as_str(), l["message"].as_str()), (Some("refusee"), Some("appareil injoignable")));

    // Lampe sourde : la première commande attend, la seconde prend sa place.
    let premiere = demander(&m, demande("matter:7", json!(true)), ici()).await.unwrap();
    assert_eq!(demander(&m, demande("matter:7", json!(false)), ici()).await.unwrap_err().0, StatusCode::CONFLICT, "moins de 300 ms après");
    tokio::time::sleep(Duration::from_millis(350)).await;
    let seconde = demander(&m, demande("matter:7", json!(false)), ici()).await.unwrap();
    let l = fin(&m, premiere).await;
    assert_eq!((l["etat"].as_str(), l["message"].as_str()), (Some("sans_confirmation"), Some("remplacée")));
    assert_eq!(fin(&m, seconde).await["etat"], "confirmee");
    assert!(m.suivi.en_cours.lock().unwrap().is_empty());
}

#[tokio::test]
async fn protegee_desactivee_et_trop_nombreuses() {
    let (m, b) = maison(true).await;
    let e = demander(&m, demande("matter:8", json!(false)), ici()).await.unwrap_err();
    assert_eq!((e.0, e.1.as_str()), (StatusCode::FORBIDDEN, "Frigo 3 : reste toujours alimenté."));
    assert_eq!(demander(&m, demande("matter:8", json!("toggle")), ici()).await.unwrap_err().0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(demander(&m, demande("matter:1", json!(true)), ici()).await.unwrap_err().0, StatusCode::UNPROCESSABLE_ENTITY, "sans point commandable");
    assert!(b.recu.lock().unwrap().is_empty() && journal(&m).await.is_empty(), "rien n'est parti");

    let ts = maintenant_ms();
    assert!((0..SALVE).all(|_| m.suivi.compter("192.0.2.10", ts)) && !m.suivi.compter("192.0.2.10", ts) && m.suivi.compter("192.0.2.11", ts));
    assert!(m.suivi.compter("192.0.2.10", ts + SALVE_MS));

    let (m, b) = maison(false).await;
    assert_eq!(demander(&m, demande("matter:2", json!(true)), ici()).await.unwrap_err().0, StatusCode::FORBIDDEN);
    assert!(b.recu.lock().unwrap().is_empty());
}

#[tokio::test]
async fn journal_repris_et_purge() {
    let b = Base::memoire();
    let ligne = |ts: i64| b.faire(move |c| c.execute("INSERT INTO commande(ts, objet, cle, valeur, par, etat) VALUES(?1, 'matter:2', 'on', 'true', 'x', 'envoyee')", [ts]));
    ligne(1_000).await.unwrap();
    ligne(maintenant_ms()).await.unwrap();
    let m = Maison::nouvelle(crate::config::essai(), b.clone()).await.unwrap();
    let l = journal(&m).await;
    assert!(l.len() == 2 && l.iter().all(|x| x["message"] == "service redémarré"));
    purger(&m).await;
    assert_eq!(journal(&m).await.len(), 1);
}

#[test]
fn ce_que_la_maison_permet() {
    let (a, _) = crate::sujets::contrat::jeu("calme");
    let x = contexte(&a, &crate::config::essai());
    assert!(x.commandables.contains("matter:2/on") && !x.commandables.contains("matter:20/on") && !x.commandables.iter().any(|p| p.starts_with("matter:19/")));
    assert_eq!(x.en_couleur, HashSet::from(["matter:26".to_string()]));
    assert!(x.regle_active.contains("toshiba:Shorai-31") && x.volume_max > 0.0 && !x.actives);
}
