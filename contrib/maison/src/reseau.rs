//! Accès au Pi5 par appareil connu (docs/dashboards/ecrans/11-systeme.md § 4). Ce service n'a aucun droit sur le pare-feu :
//! il lit l'état écrit par `santuario-pare-feu` (contrib/pare-feu) et pose un choix dans son dossier, que celui-ci relit,
//! vérifie et applique. Les appareils n'ont ici qu'un identifiant de circonstance, jamais leur adresse matérielle.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::Reseau as Lieux;
use crate::horloge::maintenant_ms;
use crate::releves::Maison;
use crate::web::{erreur, interne, Erreur};

const ESSAI_S: i64 = 600;
const JOUR: i64 = 86_400_000;
/// Au-delà, le relevé d'une minute n'arrive plus.
const MUET_MS: i64 = 300_000;
const NOM_MAX: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Observation,
    /// Fermé pour dix minutes : sans confirmation, tout se rouvre.
    Essai,
    Ferme,
}

/// Le choix fait à l'écran. Les noms ne servent qu'ici.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Politique {
    mode: Mode,
    /// Fin de l'essai, en secondes.
    jusqua: i64,
    connus: BTreeSet<String>,
    noms: BTreeMap<String, String>,
}

fn politique(l: &Lieux) -> Politique {
    std::fs::read(l.demandes.join("politique.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
}

fn poser(l: &Lieux, p: &Politique) -> Result<(), Erreur> {
    let (neuf, place) = (l.demandes.join("politique.neuf"), l.demandes.join("politique.json"));
    let texte = serde_json::to_vec(p).map_err(|e| interne(e.into()))?;
    std::fs::create_dir_all(&l.demandes).and_then(|()| std::fs::write(&neuf, texte)).and_then(|()| std::fs::rename(&neuf, &place)).map_err(|e| interne(e.into()))
}

fn etat(l: &Lieux) -> Value {
    std::fs::read(&l.etat).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or(Value::Null)
}

/// Ce que l'écran montre : l'état relevé, avec les noms et les choix pas encore appliqués.
fn lire(l: &Lieux, maintenant: i64) -> Value {
    let (e, p) = (etat(l), politique(l));
    let mut appareils: Vec<Value> = e["appareils"].as_array().into_iter().flatten().filter_map(|a| {
        let id = a["id"].as_str()?;
        let donne = p.noms.get(id).map(String::as_str);
        let nom = donne.or(a["nom_reseau"].as_str()).unwrap_or(if a["privee"] == true { "Téléphone ou ordinateur" } else { "Appareil sans nom" });
        Some(json!({
            "id": id, "nom": nom, "nomme": donne.is_some(), "connu": p.connus.contains(id), "adresse": a["adresse"], "present": a["present"] == true,
            "premier_ts": a["premier_ts"], "dernier_ts": a["dernier_ts"], "refuse_ts": a["refuse_ts"], "services": a["services"],
        }))
    }).collect();
    appareils.sort_by_key(|a| (a["connu"] == true, std::cmp::Reverse(a["dernier_ts"].as_i64())));
    json!({
        "marche": e["ts"].as_i64().is_some_and(|t| maintenant - t < MUET_MS), "ferme": e["ferme"] == true, "jusqua_ts": e["jusqua_ts"],
        "essai_expire": e["essai_expire"] == true, "erreur": e["erreur"], "attend": e["ferme"].is_boolean() && (e["ferme"] == true) != voulu(&p, maintenant), "appareils": appareils,
    })
}

fn voulu(p: &Politique, maintenant: i64) -> bool {
    !p.connus.is_empty() && (p.mode == Mode::Ferme || p.mode == Mode::Essai && maintenant < p.jusqua * 1000)
}

/// Inconnus refusés depuis un jour : (identifiant, nom, heure, ce qu'ils voulaient).
pub fn refuses(r: &Value, maintenant: i64) -> impl Iterator<Item = (&str, &str, i64, String)> {
    r["appareils"].as_array().into_iter().flatten().filter(|_| r["ferme"] == true).filter_map(move |a| {
        let ts = a["refuse_ts"].as_i64().filter(|t| a["connu"] != true && maintenant - t < JOUR)?;
        let services: Vec<_> = a["services"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        Some((a["id"].as_str()?, a["nom"].as_str()?, ts, services.join(", ")))
    })
}

async fn relire(m: &Arc<Maison>) {
    m.recevoir("reseau", lire(&m.config.reseau, maintenant_ms()));
    m.publier("systeme");
    m.publier("synthese");
}

pub async fn tenir(m: Arc<Maison>) {
    if m.config.reseau.etat.as_os_str().is_empty() {
        return;
    }
    let mut lu: Option<tokio::time::Instant> = None;
    loop {
        let cadence = Duration::from_secs(if m.magasin.affiche("systeme") { 2 } else { 30 });
        if lu.is_none_or(|t| t.elapsed() >= cadence) {
            relire(&m).await;
            lu = Some(tokio::time::Instant::now());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Par Tailscale, l'accès passe toujours ; de ce Pi5 aussi.
fn hors_filtre(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || (v.octets()[0] == 100 && v.octets()[1] & 0xc0 == 0x40),
        IpAddr::V6(v) => v.is_loopback() || v.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// Appareil d'où vient la demande.
fn demandeur<'a>(r: &'a Value, ip: IpAddr) -> Option<&'a Value> {
    let ip = ip.to_string();
    r["appareils"].as_array()?.iter().find(|a| a["adresse"] == ip.as_str())
}

/// Cet écran garderait-il son accès ?
fn garde_acces(r: &Value, ip: IpAddr) -> bool {
    hors_filtre(ip) || demandeur(r, ip).is_some_and(|a| a["connu"] == true)
}

pub async fn moi(State(m): State<Arc<Maison>>, ConnectInfo(x): ConnectInfo<SocketAddr>) -> Json<Value> {
    let (r, ip) = (lire(&m.config.reseau, maintenant_ms()), x.ip().to_canonical());
    Json(json!({"id": demandeur(&r, ip).map(|a| a["id"].clone()), "garde": garde_acces(&r, ip)}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choix {
    mode: Mode,
}

/// Ouvrir, fermer à l'essai, ou confirmer. Fermer ne part que d'un écran qui gardera son accès.
pub async fn choisir(State(m): State<Arc<Maison>>, ConnectInfo(x): ConnectInfo<SocketAddr>, Json(c): Json<Choix>) -> Result<Json<Value>, Erreur> {
    crate::radars::permis(&m)?;
    let (l, maintenant) = (&m.config.reseau, maintenant_ms());
    let (r, mut p) = (lire(l, maintenant), politique(l));
    if c.mode != Mode::Observation {
        if r["marche"] != true {
            return Err(erreur(StatusCode::CONFLICT, "Le relevé des appareils ne répond pas : rien n’est changé."));
        }
        if !garde_acces(&r, x.ip().to_canonical()) {
            return Err(erreur(StatusCode::CONFLICT, "Cet appareil n’est pas dans la liste des appareils connus : il perdrait l’accès. Ajoutez-le d’abord."));
        }
        if c.mode == Mode::Ferme && (r["ferme"] != true || p.mode == Mode::Observation) {
            return Err(erreur(StatusCode::CONFLICT, "Fermez d’abord à l’essai : c’est lui qui montre que tout marche encore."));
        }
    }
    p.mode = c.mode;
    p.jusqua = if c.mode == Mode::Essai { maintenant / 1000 + ESSAI_S } else { 0 };
    poser(l, &p)?;
    tracing::info!("accès au Pi5 : {:?}, {} appareil(s) connu(s)", p.mode, p.connus.len());
    relire(&m).await;
    Ok(Json(json!({"mode": p.mode})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fiche {
    connu: Option<bool>,
    nom: Option<String>,
}

/// Connu ou non, et son nom. Un nom vide rend celui du réseau.
pub async fn noter(State(m): State<Arc<Maison>>, ConnectInfo(x): ConnectInfo<SocketAddr>, Path(id): Path<String>, Json(f): Json<Fiche>) -> Result<Json<Value>, Erreur> {
    crate::radars::permis(&m)?;
    let l = &m.config.reseau;
    let (r, mut p) = (lire(l, maintenant_ms()), politique(l));
    if !r["appareils"].as_array().into_iter().flatten().any(|a| a["id"] == id.as_str()) {
        return Err(erreur(StatusCode::NOT_FOUND, "Appareil inconnu de ce relevé."));
    }
    if let Some(nom) = f.nom {
        let nom: String = nom.trim().chars().filter(|c| !c.is_control()).take(NOM_MAX).collect();
        if nom.is_empty() { p.noms.remove(&id); } else { p.noms.insert(id.clone(), nom); }
    }
    match f.connu {
        Some(true) => { p.connus.insert(id.clone()); }
        Some(false) => {
            let moi = demandeur(&r, x.ip().to_canonical()).is_some_and(|a| a["id"] == id.as_str());
            if r["ferme"] == true && moi {
                return Err(erreur(StatusCode::CONFLICT, "C’est l’appareil que vous utilisez : il perdrait l’accès."));
            }
            p.connus.remove(&id);
        }
        None => {}
    }
    poser(l, &p)?;
    relire(&m).await;
    Ok(Json(json!({"id": id})))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000_000;

    fn essai(nom: &str, etat: &Value) -> Lieux {
        let d = std::env::temp_dir().join(format!("maison-reseau-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("etat.json"), etat.to_string()).unwrap();
        Lieux { etat: d.join("etat.json"), demandes: d.join("demandes") }
    }
    fn appareil(id: &str, adresse: &str, dernier: i64, refuse: Option<i64>) -> Value {
        json!({"id": id, "connu": false, "adresse": adresse, "nom_reseau": null, "privee": id == "aa", "present": true, "premier_ts": 1, "dernier_ts": dernier, "refuse_ts": refuse, "services": ["Application"]})
    }

    #[test]
    fn noms_choix_et_ordre() {
        let l = essai("noms", &json!({"ts": T, "ferme": false, "jusqua_ts": null, "essai_expire": false, "erreur": null, "appareils": [appareil("aa", "192.0.2.7", 5, None), appareil("bb", "192.0.2.8", 9, None)]}));
        let r = lire(&l, T);
        assert_eq!(r["appareils"].as_array().unwrap().iter().map(|a| a["nom"].as_str().unwrap()).collect::<Vec<_>>(), ["Appareil sans nom", "Téléphone ou ordinateur"]);
        assert!(r["marche"] == true && lire(&l, T + MUET_MS)["marche"] == false);
        let mut p = Politique::default();
        p.connus.insert("bb".into());
        p.noms.insert("bb".into(), "iPad du salon".into());
        poser(&l, &p).unwrap();
        let r = lire(&l, T);
        assert_eq!((r["appareils"][1]["nom"].as_str(), r["appareils"][1]["connu"].as_bool(), r["attend"].as_bool()), (Some("iPad du salon"), Some(true), Some(false)), "un connu passe après les inconnus");
        p.mode = Mode::Essai;
        p.jusqua = T / 1000 + 1;
        poser(&l, &p).unwrap();
        assert_eq!((lire(&l, T)["attend"].as_bool(), lire(&l, T + 1000)["attend"].as_bool()), (Some(true), Some(false)), "demandé, pas encore appliqué ; l'essai fini ne demande plus rien");
        let ip = |t: &str| t.parse::<IpAddr>().unwrap();
        assert!(garde_acces(&r, ip("192.0.2.8")) && !garde_acces(&r, ip("192.0.2.7")) && !garde_acces(&r, ip("192.0.2.99")));
        assert!(garde_acces(&r, ip("100.69.1.1")) && garde_acces(&r, ip("127.0.0.1")) && !garde_acces(&r, ip("100.128.0.1")));
        std::fs::remove_dir_all(l.etat.parent().unwrap()).unwrap();
    }

    #[test]
    fn inconnus_refuses() {
        let voir = |ferme: bool| {
            let l = essai(if ferme { "ferme" } else { "ouvert" }, &json!({"ts": T, "ferme": ferme, "appareils": [appareil("aa", "192.0.2.7", 5, Some(T - 1000)), appareil("bb", "192.0.2.8", 9, Some(T - 2 * JOUR)), appareil("cc", "192.0.2.9", 9, None)]}));
            let r = lire(&l, T);
            let v: Vec<_> = refuses(&r, T).map(|(id, _, ts, s)| (id.to_string(), ts, s)).collect();
            std::fs::remove_dir_all(l.etat.parent().unwrap()).unwrap();
            v
        };
        assert_eq!(voir(true), [("aa".to_string(), T - 1000, "Application".to_string())]);
        assert!(voir(false).is_empty());
    }
}
