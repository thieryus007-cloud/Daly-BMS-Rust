//! Notifications du téléphone : une alarme critique part vers chaque appareil abonné, une seule fois
//! (docs/dashboards/ecrans/13-plus-recherche-telephone.md § 5). Telegram, tenu par le moteur d'alarmes, ne change pas.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::horloge::maintenant_ms;
use crate::releves::Maison;
use crate::sujets::{a_traiter, registre};
use crate::web::{erreur, interne, Erreur};
use crate::webpush::{Destinataire, Envoi, Expediteur};

const TIC: Duration = Duration::from_secs(2);
/// Une alarme qui va et vient ne prévient pas plus souvent.
const REPOS_MS: i64 = 30 * 60_000;
const GARDE_MS: i64 = 30 * 86_400_000;
const APPAREILS_MAX: i64 = 12;
const ESSAI_MS: i64 = 5_000;
const ATTENTES_S: [u64; 3] = [0, 10, 60];

#[derive(Default)]
pub struct Notifications {
    expediteur: OnceLock<Expediteur>,
    essai: Mutex<i64>,
}
type Etat = State<Arc<Maison>>;

fn pret(m: &Maison) -> Result<&Expediteur, Erreur> {
    m.notifications.expediteur.get().ok_or_else(|| erreur(StatusCode::SERVICE_UNAVAILABLE, "Les notifications ne sont pas en service."))
}

/// À côté de la base, dans le seul dossier où ce service écrit. Sans clé, tout le reste marche.
pub fn preparer(m: &Maison) {
    match Expediteur::ouvrir(&m.config.donnees.fichier.with_file_name("notifications.cle"), &m.config.notifications.contact) {
        Ok(x) => drop(m.notifications.expediteur.set(x)),
        Err(e) => tracing::error!("notifications : {e:#}"),
    }
}

// ── Appareils abonnés ────────────────────────────────────────────────────

/// Un abonnement tel que le navigateur le donne.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Abonnement {
    point: String,
    p256dh: String,
    auth: String,
}

/// « Chrome (Android) ». Une application posée sur l'écran d'accueil d'un iPhone ne nomme pas de navigateur.
fn nom(ua: &str) -> String {
    let n = socle::origine::navigateur(ua);
    if n.contains('/') || n.is_empty() {
        return ["iPhone", "iPad"].into_iter().find(|x| ua.contains(x)).unwrap_or("Appareil").into();
    }
    n
}

fn identifiant(point: &str) -> String {
    B64.encode(&ring::digest::digest(&ring::digest::SHA256, point.as_bytes()).as_ref()[..12])
}

/// L'adresse d'un abonnement ne sort jamais : elle suffirait pour écrire à l'appareil.
pub async fn lister(State(m): Etat) -> Result<Json<Value>, Erreur> {
    let l = m.base.faire(|c| {
        let mut r = c.prepare("SELECT id, nom, cree_ts, recu_ts FROM abonnement ORDER BY cree_ts")?;
        let l = r.query_map([], |l| Ok(json!({"id": l.get::<_, String>(0)?, "nom": l.get::<_, String>(1)?, "cree_ts": l.get::<_, i64>(2)?, "recu_ts": l.get::<_, Option<i64>>(3)?})))?;
        l.collect::<rusqlite::Result<Vec<_>>>()
    }).await.map_err(interne)?;
    Ok(Json(json!({"cle": m.notifications.expediteur.get().map(Expediteur::publique), "appareils": l})))
}

/// Répété sans effet : une page le redit à chaque ouverture, au cas où le service l'aurait oublié.
pub async fn abonner(State(m): Etat, h: HeaderMap, Json(a): Json<Abonnement>) -> Result<Json<Value>, Erreur> {
    pret(&m)?;
    let nom = nom(h.get(header::USER_AGENT).and_then(|x| x.to_str().ok()).unwrap_or(""));
    Destinataire::lire(&a.point, &a.p256dh, &a.auth, &m.config.notifications.hotes).map_err(|_| erreur(StatusCode::UNPROCESSABLE_ENTITY, "Ce navigateur n’est pas pris en charge."))?;
    let (id, ts) = (identifiant(&a.point), maintenant_ms());
    let cle = id.clone();
    let fait = m.base.faire(move |c| {
        let n: i64 = c.query_row("SELECT count(*) FROM abonnement WHERE id <> ?1", [&cle], |r| r.get(0))?;
        if n >= APPAREILS_MAX {
            return Ok(false);
        }
        c.execute("INSERT INTO abonnement(id, point, p256dh, auth, nom, cree_ts) VALUES(?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(id) DO UPDATE SET p256dh = excluded.p256dh, auth = excluded.auth, nom = excluded.nom", params![cle, a.point, a.p256dh, a.auth, nom, ts])?;
        Ok(true)
    }).await.map_err(interne)?;
    if fait { Ok(Json(json!({"id": id}))) } else { Err(erreur(StatusCode::CONFLICT, "Douze appareils au plus : en retirer un d’abord.")) }
}

async fn oublier(m: &Maison, id: String) -> anyhow::Result<bool> {
    m.base.faire(move |c| c.execute("DELETE FROM abonnement WHERE id = ?1", [id])).await.map(|n| n > 0)
}

pub async fn desabonner(State(m): Etat, Path(id): Path<String>) -> Result<StatusCode, Erreur> {
    oublier(&m, id).await.map_err(interne)?;
    Ok(StatusCode::NO_CONTENT)
}

struct Appareil {
    id: String,
    nom: String,
    vers: Destinataire,
}

/// Les abonnés, relus et contrôlés à chaque envoi ; un seul si `id` est donné.
async fn appareils(m: &Maison, id: Option<String>) -> anyhow::Result<Vec<Appareil>> {
    let l = m.base.faire(move |c| {
        let mut r = c.prepare("SELECT id, nom, point, p256dh, auth FROM abonnement WHERE ?1 IS NULL OR id = ?1")?;
        let l = r.query_map([id], |l| Ok((l.get::<_, String>(0)?, l.get::<_, String>(1)?, [l.get::<_, String>(2)?, l.get(3)?, l.get(4)?])))?;
        l.collect::<rusqlite::Result<Vec<_>>>()
    }).await?;
    Ok(l.into_iter().filter_map(|(id, nom, [point, cle, secret])| Some(Appareil { id, nom, vers: Destinataire::lire(&point, &cle, &secret, &m.config.notifications.hotes).ok()? })).collect())
}

async fn envoyer(m: &Maison, x: &Expediteur, a: &Appareil, message: &Value) -> anyhow::Result<Envoi> {
    let r = x.envoyer(&a.vers, message.to_string().as_bytes()).await;
    let id = a.id.clone();
    match &r {
        Envoi::Pris => drop(m.base.faire(move |c| c.execute("UPDATE abonnement SET recu_ts = ?1 WHERE id = ?2", params![maintenant_ms(), id])).await?),
        Envoi::Fini => {
            tracing::info!("notifications : « {} » n'est plus abonné, retiré", a.nom);
            oublier(m, id).await?;
        }
        Envoi::Refuse(e) => tracing::warn!("notifications : « {} » : {e}", a.nom),
    }
    Ok(r)
}

pub async fn essayer(State(m): Etat, Path(id): Path<String>) -> Result<StatusCode, Erreur> {
    let x = pret(&m)?;
    {
        let (mut dernier, ts) = (m.notifications.essai.lock().unwrap(), maintenant_ms());
        if ts - *dernier < ESSAI_MS {
            return Err(erreur(StatusCode::TOO_MANY_REQUESTS, "Un essai vient de partir."));
        }
        *dernier = ts;
    }
    let absent = || erreur(StatusCode::NOT_FOUND, "Cet appareil n’est plus abonné.");
    let l = appareils(&m, Some(id)).await.map_err(interne)?;
    let message = json!({"titre": "Essai", "corps": "Les notifications de la maison arrivent sur cet appareil.", "chemin": "/telephone", "marque": "essai"});
    match envoyer(&m, x, l.first().ok_or_else(absent)?, &message).await.map_err(interne)? {
        Envoi::Pris => Ok(StatusCode::NO_CONTENT),
        Envoi::Fini => Err(absent()),
        Envoi::Refuse(e) => Err(erreur(StatusCode::BAD_GATEWAY, format!("L’essai n’est pas parti : {e}."))),
    }
}

// ── Alarmes critiques ────────────────────────────────────────────────────

/// Note l'annonce et dit s'il faut la faire. Gardée en base : un redémarrage ne répète rien.
async fn a_annoncer(m: &Maison, cle: String, depuis: i64) -> anyhow::Result<bool> {
    let ts = maintenant_ms();
    m.base.faire(move |c| {
        let t = c.transaction()?;
        let place = t.query_row("SELECT depuis, ts FROM annonce WHERE cle = ?1", [&cle], |l| Ok((l.get::<_, i64>(0)?, l.get::<_, i64>(1)?))).optional()?;
        if place.is_some_and(|(d, fait)| d == depuis || ts - fait < REPOS_MS) {
            return Ok(false);
        }
        t.execute("INSERT OR REPLACE INTO annonce VALUES(?1, ?2, ?3)", params![cle, depuis, ts])?;
        t.execute("DELETE FROM annonce WHERE ts < ?1", [ts - GARDE_MS])?;
        t.commit()?;
        Ok(true)
    }).await
}

/// Un appareil éteint ou un service en panne ne retarde pas les autres.
async fn livrer(m: Arc<Maison>, a: Appareil, message: Value) {
    for s in ATTENTES_S {
        tokio::time::sleep(Duration::from_secs(s)).await;
        let Some(x) = m.notifications.expediteur.get() else { return };
        match envoyer(&m, x, &a, &message).await {
            Ok(Envoi::Refuse(_)) => {}
            Ok(_) => return,
            Err(e) => return tracing::error!("notifications : {e:#}"),
        }
    }
}

async fn annoncer(m: &Arc<Maison>, dites: &mut HashMap<String, i64>) -> anyhow::Result<()> {
    let a = m.amonts();
    let Some(r) = a_traiter::critique(&a).then(|| registre::construire(&a, &m.config)).flatten() else { return Ok(()) };
    for c in a_traiter::critiques(&a, &r) {
        if dites.get(&c.cle) == Some(&c.depuis) || !a_annoncer(m, c.cle.clone(), c.depuis).await? {
            continue;
        }
        dites.insert(c.cle.clone(), c.depuis);
        let l = appareils(m, None).await?;
        tracing::info!("alarme critique annoncée à {} appareil(s)", l.len());
        let corps: Vec<&str> = [c.titre.as_str(), &c.detail].into_iter().filter(|x| !x.is_empty()).collect();
        let message = json!({"titre": "Alarme critique", "corps": corps.join(" · ").chars().take(300).collect::<String>(), "chemin": "/alarmes", "marque": c.cle});
        for x in l {
            tokio::spawn(livrer(m.clone(), x, message.clone()));
        }
    }
    Ok(())
}

pub async fn tenir(m: Arc<Maison>) {
    let (mut tic, mut dites) = (tokio::time::interval(TIC), HashMap::new());
    tic.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tic.tick().await;
        if let Err(e) = annoncer(&m, &mut dites).await {
            tracing::error!("notifications : {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::Base;

    #[test]
    fn noms_d_appareils() {
        assert_eq!([nom("Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 Chrome/143.0 Mobile Safari/537.36"), nom("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148"), nom("")], ["Chrome (Android)", "iPhone", "Appareil"]);
    }

    #[tokio::test]
    async fn une_alarme_ne_previent_qu_une_fois() {
        let m = Maison::nouvelle(crate::config::essai(), Base::memoire()).await.unwrap();
        let ts = maintenant_ms();
        assert!(a_annoncer(&m, "soc:1".into(), ts).await.unwrap());
        assert!(!a_annoncer(&m, "soc:1".into(), ts).await.unwrap(), "la même");
        assert!(!a_annoncer(&m, "soc:1".into(), ts + 60_000).await.unwrap(), "revenue aussitôt : trop tôt");
        assert!(a_annoncer(&m, "soc:2".into(), ts).await.unwrap(), "une autre batterie");
        m.base.faire(move |c| c.execute("UPDATE annonce SET ts = ts - ?1", [REPOS_MS])).await.unwrap();
        assert!(!a_annoncer(&m, "soc:1".into(), ts).await.unwrap(), "la même, une demi-heure plus tard");
        assert!(a_annoncer(&m, "soc:1".into(), ts + 60_000).await.unwrap(), "revenue, une demi-heure plus tard");
    }
}
