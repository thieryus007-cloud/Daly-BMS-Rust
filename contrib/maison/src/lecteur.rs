//! Enceinte : le flux du service de musique, suivi seulement tant qu'une page l'affiche ; pochettes, listes, albums,
//! derniers titres, file et paroles, lus à la demande ; titre rangé dans une liste, supprimé ou remis (docs/dashboards/ecrans/08-musique.md § 4).

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{header, Extensions, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::time::Instant;

use crate::amont::Source;
use crate::releves::Maison;
use crate::suivi::Origine;
use crate::web::{erreur, Erreur};

const FLUX: &str = "/musique/api/v1/musique/lecteur/direct";
/// Une page qui change d'écran revient souvent aussitôt : le flux l'attend un peu.
const GRACE: Duration = Duration::from_secs(5);
/// Le service envoie un signe de vie toutes les 15 s.
const SILENCE: Duration = Duration::from_secs(45);
const POCHETTE_MAX: u64 = 4 << 20;

/// Premier événement complet du tampon : son genre et ses données. Un signe de vie n'en a pas.
fn prendre(tampon: &mut Vec<u8>) -> Option<(String, String)> {
    let fin = tampon.windows(2).position(|w| w == b"\n\n")?;
    let bloc: Vec<u8> = tampon.drain(..fin + 2).collect();
    let (mut genre, mut donnees) = (String::from("message"), String::new());
    for l in String::from_utf8_lossy(&bloc).lines() {
        match l.split_once(':').map(|(k, v)| (k, v.strip_prefix(' ').unwrap_or(v))) {
            Some(("event", v)) => genre = v.into(),
            Some(("data", v)) => donnees.push_str(v),
            _ => {}
        }
    }
    Some((genre, donnees))
}

/// Relaie les changements jusqu'à ce que plus aucune page ne les regarde. Rend ce qui l'a interrompu.
async fn relayer(m: &Maison) -> Result<(), String> {
    let mut flux = m.amont.ouvrir(Source::HomeRules, FLUX).await?;
    let (mut tampon, mut vu, mut recu) = (Vec::new(), Instant::now(), Instant::now());
    loop {
        tokio::select! {
            morceau = flux.chunk() => {
                tampon.extend_from_slice(&morceau.map_err(|_| "flux coupé")?.ok_or("flux terminé")?);
                recu = Instant::now();
                while let Some((genre, donnees)) = prendre(&mut tampon) {
                    match serde_json::from_str::<Value>(&donnees) {
                        Ok(j) if genre == "message" => m.recevoir("lecteur", j),
                        // L'enceinte ne répond plus au service de musique.
                        _ if genre == "panne" => m.recevoir("lecteur", json!({})),
                        _ => {}
                    }
                }
            }
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        if m.magasin.affiche("musique") {
            vu = Instant::now();
        } else if vu.elapsed() > GRACE {
            return Ok(());
        }
        if recu.elapsed() > SILENCE {
            return Err("flux silencieux".into());
        }
    }
}

pub async fn tenir(m: Arc<Maison>) {
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if m.magasin.affiche("musique") {
            if let Err(e) = relayer(&m).await {
                tracing::debug!("lecteur : {e}");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Pochette d'un titre, relayée ; la page la garde une heure.
pub async fn pochette(State(m): State<Arc<Maison>>, Path(id): Path<i64>) -> Result<Response, Erreur> {
    let absente = || erreur(StatusCode::NOT_FOUND, "Ce titre n'a pas de pochette.");
    let r = m.amont.ouvrir(Source::HomeRules, &format!("/musique/api/v1/musique/titres/{id}/pochette")).await.map_err(|_| absente())?;
    let genre = r.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).filter(|t| t.starts_with("image/")).ok_or_else(absente)?.to_string();
    if r.content_length().is_none_or(|n| n > POCHETTE_MAX) {
        return Err(absente());
    }
    let image = r.bytes().await.map_err(|_| absente())?;
    Ok(([(header::CONTENT_TYPE, genre), (header::CACHE_CONTROL, "private, max-age=3600".into())], image).into_response())
}

const API: &str = "/musique/api/v1/musique";
const ALBUMS: usize = 8;
const TITRES: usize = 6;
/// Les paroles d'un titre jamais demandé sont cherchées sur Internet par le service de musique.
const DELAI: Duration = Duration::from_secs(20);

/// `listes`, `albums`, `historique`, `file`, `voisins` du titre en cours, ou `position` (lue à l'instant, pour suivre
/// les paroles).
pub async fn bibliotheque(State(m): State<Arc<Maison>>, Path(quoi): Path<String>) -> Result<Json<Value>, Erreur> {
    let lire = |chemin: &'static str| {
        let m = m.clone();
        async move {
            m.amont.lire(Source::HomeRules, &format!("{API}/{chemin}")).await.map_err(|e| {
                tracing::warn!("musique, {chemin} : {e}");
                erreur(StatusCode::BAD_GATEWAY, "Le service de musique ne répond pas.")
            })
        }
    };
    Ok(Json(match quoi.as_str() {
        "listes" => listes(&lire("listes").await?),
        "albums" => albums(&lire("albums").await?, &lire("historique?limite=200").await?),
        "historique" => recents(&lire("historique?limite=60").await?),
        "file" => file(&lire("lecteur/file").await?),
        "voisins" => {
            let (f, l) = tokio::try_join!(lire("lecteur/file"), lire("lecteur"))?;
            voisins(&f, &l)
        }
        "position" => {
            let l = lire("lecteur").await?;
            json!({"titre": l["titre"]["id"], "lecture": l["etat"] == "lecture", "position_ms": l["position_ms"]})
        }
        _ => return Err(erreur(StatusCode::NOT_FOUND, "Adresse inconnue.")),
    }))
}

/// Texte ou lignes minutées. Rien n'est cherché tant que personne n'ouvre les paroles.
pub async fn paroles(State(m): State<Arc<Maison>>, Path(id): Path<i64>, h: HeaderMap, x: Extensions) -> Result<Json<Value>, Erreur> {
    let p = m.amont.relayer(Source::HomeRules, Method::GET, &format!("{API}/titres/{id}/paroles"), None, &Origine::lire(&h, &x), DELAI).await?;
    let lignes: Vec<_> = liste(&p, "lignes").iter().map(|l| json!({"ms": l["ms"], "texte": l["texte"]})).collect();
    Ok(Json(json!({"etat": p["etat"], "texte": p["texte"], "lignes": lignes, "decalage_ms": p["decalage_ms"].as_i64().unwrap_or(0)})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decalage {
    decalage_ms: i64,
}

pub async fn decaler(State(m): State<Arc<Maison>>, Path(id): Path<i64>, h: HeaderMap, x: Extensions, Json(d): Json<Decalage>) -> Result<Json<Value>, Erreur> {
    let corps = json!({"decalage_ms": d.decalage_ms});
    m.amont.relayer(Source::HomeRules, Method::POST, &format!("{API}/titres/{id}/paroles"), Some(&corps), &Origine::lire(&h, &x), DELAI).await.map(|_| Json(corps))
}

/// Ce que la suppression d'un morceau emporterait, à dire avant de confirmer.
pub async fn copies(State(m): State<Arc<Maison>>, Path(id): Path<i64>, h: HeaderMap, x: Extensions) -> Result<Json<Value>, Erreur> {
    let c = m.amont.relayer(Source::HomeRules, Method::GET, &format!("{API}/titres/{id}/copies"), None, &Origine::lire(&h, &x), DELAI).await?;
    let copies: Vec<_> = liste(&c, "copies").iter().map(|k| json!({"source": k["source"], "fichier": k["fichier"].is_string(), "octets": k["octets"]})).collect();
    Ok(Json(json!({"titre": c["titre"], "jours": c["jours"], "copies": copies})))
}

/// Met le morceau à la corbeille du service de musique ; `corbeille` sert à le remettre.
pub async fn supprimer(State(m): State<Arc<Maison>>, Path(id): Path<i64>, h: HeaderMap, x: Extensions) -> Result<Json<Value>, Erreur> {
    crate::radars::permis(&m)?;
    let r = m.amont.relayer(Source::HomeRules, Method::POST, &format!("{API}/titres/{id}/supprimer"), Some(&json!({})), &Origine::lire(&h, &x), DELAI).await?;
    Ok(Json(json!({"titre": r["titre"], "corbeille": r["corbeille"]})))
}

pub async fn remettre(State(m): State<Arc<Maison>>, Path(id): Path<i64>, h: HeaderMap, x: Extensions) -> Result<Json<Value>, Erreur> {
    crate::radars::permis(&m)?;
    m.amont.relayer(Source::HomeRules, Method::POST, &format!("{API}/corbeille/{id}/remettre"), Some(&json!({})), &Origine::lire(&h, &x), DELAI).await.map(|_| Json(json!({"remis": id})))
}

/// Un titre à mettre dans une liste existante, ou dans une nouvelle.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rangement {
    titre: i64,
    liste: Option<i64>,
    nom: Option<String>,
}

impl Rangement {
    /// Adresse et corps de la demande faite au service de musique.
    fn demande(&self) -> Option<(String, Value)> {
        match (self.liste, self.nom.as_deref().map(str::trim)) {
            (Some(id), None) => Some((format!("{API}/listes/{id}"), json!({"action": "ajouter", "titres": [self.titre]}))),
            (None, Some(nom)) if (1..=100).contains(&nom.chars().count()) => Some((format!("{API}/listes"), json!({"nom": nom, "titres": [self.titre]}))),
            _ => None,
        }
    }
}

pub async fn ranger(State(m): State<Arc<Maison>>, h: HeaderMap, x: Extensions, Json(r): Json<Rangement>) -> Result<Json<Value>, Erreur> {
    let (chemin, corps) = r.demande().ok_or_else(|| erreur(StatusCode::UNPROCESSABLE_ENTITY, "Choisissez une liste, ou donnez un nom de 100 lettres au plus."))?;
    let j = m.amont.relayer(Source::HomeRules, Method::POST, &chemin, Some(&corps), &Origine::lire(&h, &x), DELAI).await?;
    Ok(Json(json!({"ajoutes": j["ajoutes"]})))
}

fn liste<'a>(v: &'a Value, cle: &str) -> &'a [Value] {
    v[cle].as_array().map_or(&[], Vec::as_slice)
}

fn listes(l: &Value) -> Value {
    let auto: Vec<_> = liste(l, "auto").iter().map(|x| json!({"cle": x["cle"], "nom": x["nom"], "contenu": x["contenu"], "titres": x["titres"]})).collect();
    let miennes: Vec<_> = liste(l, "listes").iter().map(|x| json!({"id": x["id"], "nom": x["nom"], "titres": x["titres"]})).collect();
    json!({"auto": auto, "listes": miennes})
}

/// Les derniers albums écoutés d'abord, puis les autres dans leur ordre.
fn albums(tous: &Value, ecoutes: &Value) -> Value {
    let rang = |x: &Value| liste(ecoutes, "ecoutes").iter().position(|e| e["album"] == x["album"] && e["album"].is_string()).unwrap_or(usize::MAX);
    let mut l: Vec<&Value> = liste(tous, "albums").iter().collect();
    l.sort_by_key(|x| rang(x));
    l.iter().take(ALBUMS).map(|x| json!({"id": x["id"], "album": x["album"], "artiste": x["artiste"], "titres": x["titres"], "pochette_de": x["pochette_de"]})).collect()
}

/// File de l'enceinte ; `piste` et `adresse` se renvoient ensemble pour agir sur un titre.
fn file(f: &Value) -> Value {
    liste(f, "file").iter().map(|x| json!({"piste": x["piste"], "adresse": x["adresse"], "titre": x["titre"], "artiste": x["artiste"], "duree_ms": x["duree_ms"]})).collect()
}

/// Titres d'avant et d'après dans la file. En lecture aléatoire, l'enceinte ne dit pas ce qui vient ensuite.
fn voisins(f: &Value, l: &Value) -> Value {
    let piste = l["piste"].as_u64().filter(|p| *p > 0 && l["aleatoire"] != true);
    let element = |rang: Option<u64>| {
        let x = rang.and_then(|r| liste(f, "file").get(r as usize)).filter(|x| x["adresse"].is_string())?;
        Some(json!({"piste": x["piste"], "adresse": x["adresse"], "titre": x["titre"], "id": x["id"]}))
    };
    json!({"avant": element(piste.and_then(|p| p.checked_sub(2))), "apres": element(piste)})
}

/// Les derniers titres, chacun une fois.
fn recents(h: &Value) -> Value {
    let mut vus: Vec<i64> = vec![];
    liste(h, "ecoutes").iter().filter(|e| e["titre_id"].as_i64().is_some_and(|id| !vus.contains(&id) && { vus.push(id); true })).take(TITRES)
        .map(|e| json!({"titre_id": e["titre_id"], "titre": e["titre"], "artiste": e["artiste"], "debut_ts": e["debut_ts"].as_i64().map(|t| t * 1000)})).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listes_albums_et_derniers_titres() {
        let h = json!({"ecoutes": [{"titre_id": 4, "titre": "B", "artiste": null, "album": "Deux", "debut_ts": 100}, {"titre_id": 4, "titre": "B", "album": "Deux", "debut_ts": 90}, {"titre_id": null, "titre": "Perdu", "album": null, "debut_ts": 80}, {"titre_id": 2, "titre": "A", "album": "Trois", "debut_ts": 70}]});
        assert_eq!(recents(&h), json!([{"titre_id": 4, "titre": "B", "artiste": null, "debut_ts": 100_000}, {"titre_id": 2, "titre": "A", "artiste": null, "debut_ts": 70_000}]));
        let tous: Vec<_> = ["Un", "Deux", "Trois"].iter().enumerate().map(|(i, n)| json!({"id": i, "album": n, "artiste": null, "titres": 3, "pochette_de": null, "annee": 2000})).collect();
        let a = json!({"albums": tous});
        let ordre: Vec<_> = albums(&a, &h).as_array().unwrap().iter().map(|x| x["album"].as_str().unwrap().to_string()).collect();
        assert_eq!(ordre, ["Deux", "Trois", "Un"]);
        let l = listes(&json!({"auto": [{"cle": "mix", "nom": "Mix du jour", "contenu": "…", "titres": 40, "autre": 1}], "listes": [{"id": 1, "nom": "À moi", "titres": 0, "maj_ts": 5}]}));
        assert_eq!(l, json!({"auto": [{"cle": "mix", "nom": "Mix du jour", "contenu": "…", "titres": 40}], "listes": [{"id": 1, "nom": "À moi", "titres": 0}]}));
        assert_eq!((listes(&json!({})), recents(&Value::Null)), (json!({"auto": [], "listes": []}), json!([])));
    }

    #[test]
    fn file_et_rangement() {
        let f = file(&json!({"file": [{"piste": 1, "adresse": "x:1", "id": 7, "titre": "A", "artiste": null, "duree_ms": 1000}]}));
        assert_eq!(f, json!([{"piste": 1, "adresse": "x:1", "titre": "A", "artiste": null, "duree_ms": 1000}]));
        let r = |liste: Option<i64>, nom: Option<&str>| Rangement { titre: 7, liste, nom: nom.map(String::from) }.demande();
        assert_eq!(r(Some(3), None).unwrap(), (format!("{API}/listes/3"), json!({"action": "ajouter", "titres": [7]})));
        assert_eq!(r(None, Some(" Soir ")).unwrap(), (format!("{API}/listes"), json!({"nom": "Soir", "titres": [7]})));
        assert!([r(None, None), r(None, Some("  ")), r(Some(3), Some("Soir")), r(None, Some(&"a".repeat(101)))].iter().all(Option::is_none));
    }

    #[test]
    fn titres_voisins() {
        let f = json!({"file": (1..=3).map(|i| json!({"piste": i, "adresse": format!("x:{i}"), "id": if i == 3 { Value::Null } else { json!(i) }, "titre": format!("T{i}"), "duree_ms": 1})).collect::<Vec<_>>()});
        let v = |piste: Value, aleatoire: bool| voisins(&f, &json!({"piste": piste, "aleatoire": aleatoire}));
        assert_eq!(v(json!(2), false), json!({"avant": {"piste": 1, "adresse": "x:1", "titre": "T1", "id": 1}, "apres": {"piste": 3, "adresse": "x:3", "titre": "T3", "id": null}}));
        assert_eq!((&v(json!(1), false)["avant"], &v(json!(3), false)["apres"]), (&Value::Null, &Value::Null), "bouts de la file");
        let rien = json!({"avant": null, "apres": null});
        assert_eq!((v(json!(2), true), v(Value::Null, false), v(json!(0), false)), (rien.clone(), rien.clone(), rien));
    }

    #[test]
    fn evenements_du_flux() {
        let mut t = b"data: {\"etat\":\"pause\"}\n\n: \n\nevent: panne\ndata: injoi".to_vec();
        assert_eq!(prendre(&mut t).unwrap(), ("message".into(), "{\"etat\":\"pause\"}".into()));
        assert_eq!(prendre(&mut t).unwrap(), ("message".into(), String::new()), "signe de vie");
        assert!(prendre(&mut t).is_none(), "événement incomplet");
        t.extend_from_slice(b"gnable\n\n");
        assert_eq!((prendre(&mut t).unwrap(), t.len()), (("panne".into(), "injoignable".into()), 0));
    }
}
