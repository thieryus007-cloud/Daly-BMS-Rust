//! Fausse enceinte (UPnP) : file, lecture, volume. Elle prend 60 ms par lot et refuse un lot où figure « REFUS ».

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::config::Config;
use crate::lecteur::{Lecteur, Ou};
use crate::scan::Coeur;
use crate::sonos::{echapper, valeur, TitreService};
use crate::stockage::Stockage;

#[derive(Default)]
struct Enceinte {
    file: Vec<String>,
    piste: usize,
    joue: bool,
    volume: u8,
    source: String,
}
type Partagee = Arc<Mutex<Enceinte>>;

async fn repondre(State(e): State<Partagee>, h: HeaderMap, corps: String) -> (StatusCode, String) {
    let action = h["soapaction"].to_str().unwrap().trim_matches('"').rsplit('#').next().unwrap().to_string();
    let v = |n: &str| valeur(&corps, n).unwrap_or_default();
    if action == "AddMultipleURIsToQueue" {
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    let mut e = e.lock().unwrap();
    let refus = |code: u16| (StatusCode::INTERNAL_SERVER_ERROR, format!("<x><errorCode>{code}</errorCode></x>"));
    let r = match action.as_str() {
        "GetMediaInfo" => format!("<CurrentURI>{}</CurrentURI><CurrentURIMetaData/>", e.source),
        "GetPositionInfo" => {
            let u = e.piste.checked_sub(1).and_then(|i| e.file.get(i)).cloned().unwrap_or_default();
            format!("<Track>{}</Track><TrackURI>{}</TrackURI><RelTime>0:00:01</RelTime><TrackDuration>0:03:00</TrackDuration><TrackMetaData/>", e.piste, echapper(&u))
        }
        "GetTransportInfo" => format!("<CurrentTransportState>{}</CurrentTransportState>", if e.joue { "PLAYING" } else { "PAUSED_PLAYBACK" }),
        "GetTransportSettings" => "<PlayMode>NORMAL</PlayMode>".into(),
        "GetVolume" => format!("<CurrentVolume>{}</CurrentVolume>", e.volume),
        "SetVolume" => {
            e.volume = v("DesiredVolume").parse().unwrap();
            String::new()
        }
        "AddMultipleURIsToQueue" => {
            let lot: Vec<String> = v("EnqueuedURIs").split(' ').map(String::from).collect();
            assert!(lot.len() <= 16 && lot.len().to_string() == v("NumberOfURIs"));
            if lot.iter().any(|u| u.contains("REFUS")) {
                return refus(800);
            }
            let rang: usize = v("DesiredFirstTrackNumberEnqueued").parse().unwrap();
            let rang = if rang == 0 { e.file.len() + 1 } else { rang.min(e.file.len() + 1) };
            let n = lot.len();
            e.file.splice(rang - 1..rang - 1, lot);
            format!("<FirstTrackNumberEnqueued>{rang}</FirstTrackNumberEnqueued><NumTracksAdded>{n}</NumTracksAdded>")
        }
        "Seek" if v("Unit") == "TRACK_NR" => {
            e.piste = v("Target").parse().unwrap();
            String::new()
        }
        "Play" | "Pause" => {
            e.joue = action == "Play";
            String::new()
        }
        "Next" if e.piste >= e.file.len() => return refus(711),
        "Next" => {
            e.piste += 1;
            String::new()
        }
        "RemoveTrackFromQueue" => {
            let i: usize = v("ObjectID").trim_start_matches("Q:0/").parse().unwrap();
            e.file.remove(i - 1);
            if e.piste > i || e.piste > e.file.len() {
                e.piste -= 1;
            }
            String::new()
        }
        "Browse" if v("ObjectID") == "Q:0" => {
            let (d, n): (usize, usize) = (v("StartingIndex").parse().unwrap(), v("RequestedCount").parse().unwrap());
            let page: Vec<_> = e.file.iter().skip(d).take(n).map(|u| format!("<item><res duration=\"0:03:00\">{}</res><title>t</title></item>", echapper(u))).collect();
            format!("<Result>{}</Result><NumberReturned>{}</NumberReturned><TotalMatches>{}</TotalMatches>", echapper(&format!("<d>{}</d>", page.join(""))), page.len(), e.file.len())
        }
        "Browse" => format!("<Result>{}</Result>", echapper(&format!("<d><resMD>{}</resMD></d>", echapper("<x><desc>SA_RINCON72711_x</desc></x>")))),
        a => panic!("action {a}"),
    };
    (StatusCode::OK, format!("<x>{r}</x>"))
}

/// Une bibliothèque de `n` titres YouTube Music, dont ceux de `refuses` sont refusés, et 3 titres étrangers dans la file.
/// Une adresse par essai : l'enceinte répond toujours sur le port 1400.
async fn monter(hote: &str, n: usize, refuses: &[usize]) -> (Arc<Lecteur>, Arc<Coeur>, Partagee, Vec<i64>) {
    let e = Partagee::new(Mutex::new(Enceinte { file: vec!["a".into(), "b".into(), "c".into()], piste: 2, volume: 5, source: "x-rincon-queue:R#0".into(), ..Default::default() }));
    let r = Router::new()
        .route("/MediaRenderer/AVTransport/Control", post(repondre))
        .route("/MediaRenderer/RenderingControl/Control", post(repondre))
        .route("/MediaServer/ContentDirectory/Control", post(repondre))
        .route("/getaa", get(|| async { StatusCode::NOT_FOUND }))
        .with_state(e.clone());
    let l = tokio::net::TcpListener::bind((hote, 1400)).await.unwrap();
    tokio::spawn(async move { axum::serve(l, r).await });
    let mut b = Stockage::memoire();
    let t: Vec<_> = (0..n).map(|i| {
        let id = format!("{}{i}", if refuses.contains(&i) { "REFUS" } else { "T" });
        TitreService { adresse: format!("x-sonosapi-hls-static:{id}?sid=284&flags=8&sn=3"), titre: id.clone(), id, artiste: None, album: None, duree_ms: 180_000 }
    }).collect();
    b.poser_liste("Longue", &t, 1).unwrap();
    let ids = t.iter().map(|t| b.id_de("youtube", &t.id).unwrap().unwrap()).collect();
    let c = Config::analyser(&format!("[stockage]\nbase='x.db'\n[sonos]\nadresse='{hote}'\n[lecteur]\n")).unwrap();
    let coeur = Arc::new(Coeur::nouveau(c, b));
    (Arc::new(Lecteur::nouveau(coeur.clone()).unwrap().unwrap()), coeur, e, ids)
}

async fn attendre(quoi: &str, f: impl Fn() -> bool) {
    let debut = Instant::now();
    while !f() {
        assert!(debut.elapsed() < Duration::from_secs(8), "{quoi}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn une_longue_liste_part_tout_de_suite_et_s_ajoute_en_entier() {
    let (l, _, e, ids) = monter("127.0.0.11", 200, &[0, 20]).await;
    // Celui qui demande s'en va avant la fin : la liste s'ajoute quand même.
    let debut = Instant::now();
    let demande = tokio::spawn({ let (l, ids) = (l.clone(), ids.clone()); async move { l.ajouter(&ids, false, Ou::Maintenant, Some(7)).await } });
    attendre("premier titre", || e.lock().unwrap().joue).await;
    let (part, etat) = (debut.elapsed(), { let e = e.lock().unwrap(); (e.piste, e.volume, e.file.len()) });
    assert!(part < Duration::from_secs(2) && etat.2 < 30, "parti en {part:?}, {} titres déjà dans la file", etat.2);
    assert_eq!((etat.0, etat.1), (3, 7), "après la piste en cours, au volume demandé");
    demande.abort();
    attendre("liste entière", || e.lock().unwrap().file.len() == 3 + 198).await;
    let f = e.lock().unwrap().file.clone();
    assert!(f[1] == "b" && f[2].contains(":T1?") && f[199].contains(":T199?") && f[200] == "c", "dans l'ordre, sans les deux refusés");
}

#[tokio::test]
async fn un_nouveau_jouer_remplace_la_liste_en_cours_d_ajout() {
    let (l, _, e, ids) = monter("127.0.0.12", 200, &[]).await;
    assert_eq!(l.ajouter(&ids, false, Ou::Maintenant, None).await.unwrap(), 3);
    let rang = l.ajouter(&ids[..1], false, Ou::Maintenant, None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let e = e.lock().unwrap();
    assert!(e.file.len() < 100 && e.piste == rang && e.file[rang - 1].contains(":T0?"), "{} titres, piste {}", e.file.len(), e.piste);
}

#[tokio::test]
async fn un_refus_total_est_dit() {
    let (l, _, e, ids) = monter("127.0.0.13", 2, &[0, 1]).await;
    let r = l.ajouter(&ids, false, Ou::Maintenant, None).await.unwrap_err().to_string();
    assert!(r.contains("UPnP 800") && !e.lock().unwrap().joue, "{r}");
}

#[tokio::test]
async fn supprimer_le_titre_qui_joue_passe_au_suivant_et_le_sort_de_la_file() {
    let (l, coeur, e, ids) = monter("127.0.0.14", 3, &[]).await;
    l.ajouter(&[ids[0], ids[1], ids[0]], false, Ou::Maintenant, None).await.unwrap();
    let r = crate::http::routeur(coeur.clone(), Some(l), None);
    let demander = |m: &str, u: String, entete: bool| {
        let mut q = Request::builder().method(m).uri(format!("/api/v1/musique/{u}")).header("content-type", "application/json");
        if entete {
            q = q.header("x-santuario", "1");
        }
        let r = r.clone().oneshot(q.body(Body::from("{}")).unwrap());
        async move {
            let r = r.await.unwrap();
            let code = r.status().as_u16();
            let o = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            (code, serde_json::from_slice::<Value>(&o).unwrap_or_default())
        }
    };
    let id = ids[0];
    assert_eq!(demander("POST", format!("titres/{id}/supprimer"), false).await.0, 403, "sans en-tête");
    let (code, vues) = demander("GET", format!("titres/{id}/copies"), false).await;
    assert_eq!((code, &vues["copies"]), (200, &json!([{"source": "youtube", "fichier": null, "octets": 0}])));
    let (code, fait) = demander("POST", format!("titres/{id}/supprimer"), true).await;
    assert_eq!((code, &fait["retires"], &fait["titre"]), (200, &json!(2), &json!("T0")));
    {
        let e = e.lock().unwrap();
        assert_eq!((e.file.iter().filter(|u| u.contains(":T0?")).count(), e.file[e.piste - 1].contains(":T1?"), e.joue), (0, true, true));
    }
    assert_eq!(demander("POST", format!("titres/{id}/supprimer"), true).await.0, 409, "déjà supprimé");
    let n = demander("GET", "corbeille".into(), false).await.1["morceaux"][0]["id"].clone();
    assert_eq!(demander("POST", format!("corbeille/{n}/remettre"), true).await.0, 200);
    assert_eq!(demander("GET", format!("titres/{id}/copies"), false).await.0, 200, "même numéro");
    assert_eq!(demander("POST", "corbeille/vider".into(), true).await.1["effaces"], 0);
}
