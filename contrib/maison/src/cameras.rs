//! Caméras : la dernière image de chacune, gardée en mémoire seulement, et le direct relayé depuis go2rtc
//! (docs/dashboards/05-cameras-portier.md § 4). Aucune adresse de caméra ne sort de ce fichier, journal compris.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{future, StreamExt};
use serde_json::{json, Value};

use crate::config::{Camera, Config};
use crate::horloge::maintenant_ms;
use crate::releves::Maison;
use crate::web::{erreur, Erreur};

const AFFICHEE_MS: i64 = 10_000;
const REPOS_MS: i64 = 60_000;
const DELAI: Duration = Duration::from_secs(5);
const IMAGE_MAX: usize = 1024 * 1024;
/// Caméras en direct à la fois, pour toute la maison ; plusieurs écrans partagent le même direct.
const DIRECTS: usize = 2;
const ECRANS: usize = 8;
/// L'écran demande « Toujours là ? » à 5 min ; ceci arrête un direct que plus personne ne regarde.
const DIRECT_MAX: Duration = Duration::from_secs(310);
const ECHECS: u32 = 3;

#[derive(Default)]
struct Vue {
    image: Option<(Bytes, i64)>,
    essai: i64,
    echecs: u32,
    ecrans: usize,
}

pub struct Cameras {
    http: reqwest::Client,
    vues: Mutex<HashMap<String, Vue>>,
}

impl Cameras {
    pub fn nouvelles(c: &Config) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).connect_timeout(DELAI).build()?;
        Ok(Self { http, vues: Mutex::new(c.camera.iter().map(|x| (x.id.clone(), Vue::default())).collect()) })
    }

    /// Sujet `cameras`. `choix` : la préférence de même nom, pour que tous les écrans suivent aussitôt.
    pub fn construire(&self, c: &Config, choix: &Value) -> Value {
        let coupees = choix["coupees"] == true;
        let vues = self.vues.lock().unwrap();
        c.camera.iter().map(|x| {
            let v = &vues[&x.id];
            let image = v.image.as_ref().filter(|_| !coupees);
            json!({
                "id": x.id, "nom": x.nom, "lieu": x.lieu, "coupee": coupees, "en_ligne": image.is_some() && v.echecs < ECHECS, "image_ts": image.map(|i| i.1),
                "direct": x.flux.as_ref().map(|_| "mjpeg"), "ecrans": v.ecrans, "angle": choix["angles"][&x.id].as_i64().unwrap_or(0), "portier": x.portier, "parole": x.parole, "gache": x.gache,
            })
        }).collect()
    }

    async fn demander(&self, adresse: &str) -> Result<Bytes, String> {
        let lire = async {
            // `without_url` : l'adresse d'une caméra ne va pas dans le journal.
            let r = self.http.get(adresse).send().await.and_then(reqwest::Response::error_for_status).map_err(|e| e.without_url().to_string())?;
            let (mut l, mut flux) = (Vec::new(), r.bytes_stream());
            while let Some(m) = flux.next().await {
                l.extend_from_slice(&m.map_err(|e| e.without_url().to_string())?);
                if l.len() > IMAGE_MAX {
                    return Err("image de plus de 1 Mo".to_string());
                }
            }
            if l.starts_with(&[0xff, 0xd8]) { Ok(Bytes::from(l)) } else { Err("ce n'est pas une image JPEG".to_string()) }
        };
        tokio::time::timeout(DELAI, lire).await.unwrap_or_else(|_| Err("pas de réponse".into()))
    }

    /// Un nouvel écran regarde `id` ; `Err` si deux autres caméras sont déjà en direct.
    fn ouvrir(&self, id: &str) -> Result<(), Erreur> {
        let mut vues = self.vues.lock().unwrap();
        let ouverts: HashSet<&String> = vues.iter().filter(|(k, v)| v.ecrans > 0 && *k != id).map(|(k, _)| k).collect();
        if ouverts.len() >= DIRECTS {
            return Err(erreur(StatusCode::SERVICE_UNAVAILABLE, "Deux directs sont déjà ouverts."));
        }
        let v = vues.get_mut(id).ok_or_else(inconnue)?;
        if v.ecrans >= ECRANS {
            return Err(erreur(StatusCode::SERVICE_UNAVAILABLE, "Trop d’écrans regardent cette caméra."));
        }
        v.ecrans += 1;
        Ok(())
    }
}

fn inconnue() -> Erreur {
    erreur(StatusCode::NOT_FOUND, "Caméra inconnue.")
}
fn coupees() -> Erreur {
    erreur(StatusCode::SERVICE_UNAVAILABLE, "Les caméras sont coupées.")
}

/// Une caméra par tâche : jamais deux demandes à la fois à la même.
pub async fn tenir(m: Arc<Maison>) {
    future::join_all(m.config.camera.iter().map(|c| suivre(&m, c))).await;
}

async fn suivre(m: &Arc<Maison>, c: &Camera) {
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let ts = maintenant_ms();
        if m.cameras_coupees() {
            if let Some(v) = m.cameras.vues.lock().unwrap().get_mut(&c.id) {
                (v.image, v.essai, v.echecs) = (None, 0, 0);
            }
            continue;
        }
        let cadence = if m.magasin.affiche("cameras") { AFFICHEE_MS } else { REPOS_MS };
        if ts - m.cameras.vues.lock().unwrap()[&c.id].essai < cadence {
            continue;
        }
        let lu = m.cameras.demander(&c.image).await;
        if let Some(v) = m.cameras.vues.lock().unwrap().get_mut(&c.id) {
            v.essai = ts;
            match lu {
                Ok(image) => {
                    if v.echecs >= ECHECS {
                        tracing::info!("{} répond de nouveau", c.id);
                    }
                    (v.image, v.echecs) = (Some((image, maintenant_ms())), 0);
                }
                Err(e) => {
                    v.echecs = v.echecs.saturating_add(1);
                    if v.echecs == ECHECS {
                        tracing::warn!("{} ne donne plus d'image : {e}", c.id);
                    }
                }
            }
        }
        m.publier("cameras");
    }
}

/// Dernière image d'une caméra.
pub async fn image(State(m): State<Arc<Maison>>, Path(id): Path<String>) -> Result<Response, Erreur> {
    if m.cameras_coupees() {
        return Err(coupees());
    }
    let image = m.cameras.vues.lock().unwrap().get(&id).ok_or_else(inconnue)?.image.clone();
    let (octets, _) = image.ok_or_else(|| erreur(StatusCode::SERVICE_UNAVAILABLE, "Pas encore d’image."))?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")], octets).into_response())
}

/// Rend sa place quand le direct se ferme, quelle qu'en soit la raison.
struct Ecran(Arc<Maison>, String);
impl Drop for Ecran {
    fn drop(&mut self) {
        if let Some(v) = self.0.cameras.vues.lock().unwrap().get_mut(&self.1) {
            v.ecrans -= 1;
        }
        self.0.publier("cameras");
    }
}

/// Direct : go2rtc n'ouvre la caméra qu'une fois pour tous les écrans, et la ferme après le dernier.
pub async fn direct(State(m): State<Arc<Maison>>, Path(id): Path<String>) -> Result<Response, Erreur> {
    let c = m.config.camera.iter().find(|c| c.id == id).ok_or_else(inconnue)?;
    let flux = c.flux.as_ref().ok_or_else(|| erreur(StatusCode::NOT_FOUND, "Cette caméra n’a pas de direct."))?;
    if m.cameras_coupees() {
        return Err(coupees());
    }
    m.cameras.ouvrir(&id)?;
    let ecran = Ecran(m.clone(), id.clone());
    m.publier("cameras");
    let demande = m.cameras.http.get(format!("{}/api/stream.mjpeg", m.config.cameras.go2rtc)).query(&[("src", flux)]).send();
    let muet = |e: String| {
        tracing::warn!("direct de {id} : {e}");
        erreur(StatusCode::BAD_GATEWAY, "Le direct ne répond pas.")
    };
    let r = tokio::time::timeout(DELAI + DELAI, demande).await.map_err(|_| muet("pas de réponse".into()))?.map_err(|e| muet(e.without_url().to_string()))?;
    let genre = r.headers().get(header::CONTENT_TYPE).cloned().filter(|g| g.as_bytes().starts_with(b"multipart/x-mixed-replace"));
    let Some(genre) = genre.filter(|_| r.status().is_success()) else {
        return Err(muet(format!("réponse {} inattendue", r.status())));
    };
    let corps = r.bytes_stream().take_until(tokio::time::sleep(DIRECT_MAX)).take_while(move |_| {
        // La garde vit aussi longtemps que le flux ; couper les caméras l'arrête.
        future::ready(!ecran.0.cameras_coupees())
    });
    Ok(([(header::CONTENT_TYPE, genre), (header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"))], Body::from_stream(corps)).into_response())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::routing::get;
    use axum::Router;

    use super::*;
    use crate::base::Base;

    /// Fausse caméra et faux go2rtc sur le même port : une image, puis un direct qui ne finit pas.
    async fn maison(ouverts: &'static AtomicUsize) -> (Arc<Maison>, Router) {
        let flux = || async {
            ouverts.fetch_add(1, Ordering::SeqCst);
            let l = futures_util::stream::unfold((), |()| async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                Some((Ok::<_, std::io::Error>("--x\r\nContent-Type: image/jpeg\r\n\r\n\u{0}\r\n"), ()))
            });
            ([(header::CONTENT_TYPE, "multipart/x-mixed-replace; boundary=x")], Body::from_stream(l))
        };
        let faux = Router::new().route("/image", get(|| async { vec![0xff_u8, 0xd8, 0xff, 1] })).route("/texte", get(|| async { "non" })).route("/api/stream.mjpeg", get(flux));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ici = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, faux).await });
        let cam = |n: u8, chemin: &str| format!("[[camera]]\nid = \"cam-{n}\"\nnom = \"Caméra {n}\"\nlieu = \"jardin-4\"\nimage = \"{ici}/{chemin}\"\nflux = \"cam-{n}\"\n");
        let c = Config::analyser(&format!("[cameras]\ngo2rtc = \"{ici}\"\n{}{}{}", cam(1, "image"), cam(2, "texte"), cam(3, "image"))).unwrap();
        let m = Maison::nouvelle(c, Base::memoire()).await.unwrap();
        let r = Router::new().route("/{id}/image", get(image)).route("/{id}/direct", get(direct)).with_state(m.clone());
        (m, r)
    }
    async fn demander(r: &Router, chemin: &str) -> Response {
        use tower::ServiceExt;
        r.clone().oneshot(axum::http::Request::get(chemin).body(Body::empty()).unwrap()).await.unwrap()
    }

    #[tokio::test]
    async fn images_directs_et_coupure() {
        static OUVERTS: AtomicUsize = AtomicUsize::new(0);
        let (m, r) = maison(&OUVERTS).await;
        let doc = || m.cameras.construire(&m.config, &m.choix_cameras());
        assert_eq!((demander(&r, "/cam-1/image").await.status().as_u16(), demander(&r, "/autre/image").await.status().as_u16()), (503, 404), "rien encore ; caméra inconnue");
        assert!(!doc().to_string().contains("127.0.0.1"), "aucune adresse vers les pages");

        let tache = tokio::spawn(tenir(m.clone()));
        while doc()[0]["en_ligne"] != true {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let i = demander(&r, "/cam-1/image").await;
        assert_eq!((i.status().as_u16(), &i.headers()[header::CONTENT_TYPE], &i.headers()[header::CACHE_CONTROL]), (200, &header::HeaderValue::from_static("image/jpeg"), &header::HeaderValue::from_static("no-store")));
        assert_eq!((&doc()[1]["en_ligne"], &doc()[1]["image_ts"]), (&json!(false), &Value::Null), "pas une image : refusée");

        // Deux écrans sur la même caméra ne font qu'un direct ; une troisième caméra est refusée.
        let (a, b, c) = (demander(&r, "/cam-1/direct").await, demander(&r, "/cam-1/direct").await, demander(&r, "/cam-2/direct").await);
        assert_eq!((a.status().as_u16(), &doc()[0]["ecrans"], c.status().as_u16()), (200, &json!(2), 200));
        assert_eq!(demander(&r, "/cam-3/direct").await.status(), 503);
        drop((a, b));
        assert_eq!(doc()[0]["ecrans"], 0, "la place est rendue dès que l'écran part");

        // Couper : plus d'image, et le direct ouvert s'arrête.
        m.poser_preferences([("cameras".to_string(), crate::preferences::Preference { version: 1, valeur: json!({"coupees": true, "angles": {"cam-1": 135}}) })].into());
        assert_eq!((&doc()[0]["angle"], &doc()[1]["angle"]), (&json!(135), &json!(0)));
        assert_eq!((demander(&r, "/cam-1/image").await.status().as_u16(), demander(&r, "/cam-1/direct").await.status().as_u16()), (503, 503));
        tokio::time::timeout(Duration::from_secs(2), axum::body::to_bytes(c.into_body(), usize::MAX)).await.expect("direct arrêté").unwrap();
        assert_eq!((&doc()[1]["ecrans"], &doc()[0]["en_ligne"], &doc()[0]["image_ts"]), (&json!(0), &json!(false), &Value::Null));
        assert!(OUVERTS.load(Ordering::SeqCst) >= 3);
        tache.abort();
    }

    #[tokio::test]
    async fn go2rtc_absent() {
        let c = Config::analyser("[cameras]\ngo2rtc = \"http://127.0.0.1:9\"\n[[camera]]\nid = \"cam-1\"\nnom = \"Caméra 1\"\nimage = \"http://127.0.0.1:9/\"\nflux = \"cam-1\"").unwrap();
        let m = Maison::nouvelle(c, Base::memoire()).await.unwrap();
        let r = Router::new().route("/{id}/direct", get(direct)).with_state(m.clone());
        assert_eq!(demander(&r, "/cam-1/direct").await.status(), 502);
        assert_eq!(m.cameras.construire(&m.config, &Value::Null)[0]["ecrans"], 0);
        let e = m.cameras.demander("http://127.0.0.1:9/").await.unwrap_err();
        assert!(!e.contains("127.0.0.1"), "l'adresse ne va pas dans le journal : {e}");
    }
}
