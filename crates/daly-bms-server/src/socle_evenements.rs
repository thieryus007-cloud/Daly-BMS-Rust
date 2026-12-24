//! Événements natifs du socle publiés par daly-bms-server sur
//! `santuario/socle/evenements/daly-bms-server` (`docs/contrats-socle.md` § 5) : chaque
//! changement des règles Toshiba et chaque commande envoyée par l'API, avec leur origine
//! (page, adresse, navigateur). Le collecteur (`contrib/collecteur`) les apparie à la
//! configuration retenue et aux commandes vues sur MQTT : le changement reçoit son diff, la
//! commande sa relecture.
//!
//! La publication part en tâche de fond après l'action réussie : un broker injoignable ne
//! retarde ni ne fait échouer la réponse HTTP. Un événement qui ne respecte pas le contrat
//! (`Evenement::valider`) n'est pas publié.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::{REFERER, USER_AGENT};
use axum::http::request::Parts;
use serde_json::{json, Value};
use socle::evenement::{
    Auteur, Changement, DomaineChangement, Etape, EtatRegle, Evenement, RefTrace, Severite, TypeEvenement, SCHEMA,
};
use socle::Service;

use crate::state::AppState;
use crate::toshiba_rules::UnitMode;

pub const SUJET: &str = "santuario/socle/evenements/daly-bms-server";

static N: AtomicU64 = AtomicU64::new(0);

fn suivant() -> u64 {
    N.fetch_add(1, Ordering::Relaxed) + 1
}

/// Origine d'un appel de l'API : page (en-tête `Referer`), adresse et navigateur.
/// L'extraction n'échoue jamais.
#[derive(Debug, Clone)]
pub struct Origine(pub String);

impl std::fmt::Display for Origine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Origine {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let ip = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip().to_string());
        let ua = parts.headers.get(USER_AGENT).and_then(|v| v.to_str().ok());
        let page = parts.headers.get(REFERER).and_then(|v| v.to_str().ok());
        Ok(Origine(decrire(page, ip.as_deref(), ua)))
    }
}

/// « page /dashboard/toshiba, 192.0.2.10, Firefox (Windows) » ; « API, … » sans page.
pub fn decrire(referer: Option<&str>, ip: Option<&str>, ua: Option<&str>) -> String {
    let mut morceaux = vec![match referer.map(chemin).filter(|p| !p.is_empty()) {
        Some(p) => format!("page {p}"),
        None => "API".to_string(),
    }];
    if let Some(ip) = ip {
        morceaux.push(ip.to_string());
    }
    if let Some(ua) = ua.map(str::trim).filter(|u| !u.is_empty()) {
        morceaux.push(navigateur(ua));
    }
    morceaux.join(", ")
}

/// Chemin d'une URL, sans hôte, requête ni fragment.
fn chemin(url: &str) -> String {
    let reste = url.split_once("://").map_or(url, |(_, r)| r);
    let chemin = reste.find('/').map_or("/", |i| &reste[i..]);
    chemin.split(['?', '#']).next().unwrap_or("/").chars().take(120).collect()
}

/// Navigateur et système, d'après l'en-tête `User-Agent`.
fn navigateur(ua: &str) -> String {
    let nav = if ua.contains("Firefox/") {
        "Firefox"
    } else if ua.contains("Edg/") {
        "Edge"
    } else if ua.contains("OPR/") {
        "Opera"
    } else if ua.contains("Chrome/") {
        "Chrome"
    } else if ua.contains("Safari/") {
        "Safari"
    } else if ua.starts_with("curl/") {
        "curl"
    } else if ua.to_ascii_lowercase().contains("python") {
        "Python"
    } else {
        return ua.chars().take(40).collect();
    };
    let systeme = if ua.contains("Android") {
        "Android"
    } else if ua.contains("iPhone") || ua.contains("iPad") {
        "iOS"
    } else if ua.contains("Windows") {
        "Windows"
    } else if ua.contains("Mac OS X") {
        "macOS"
    } else if ua.contains("Linux") {
        "Linux"
    } else {
        ""
    };
    if systeme.is_empty() {
        nav.to_string()
    } else {
        format!("{nav} ({systeme})")
    }
}

/// État de la règle qui correspond à un mode d'unité.
pub fn etat_regle(mode: UnitMode) -> EtatRegle {
    match mode {
        UnitMode::Auto => EtatRegle::Actif,
        UnitMode::Observe => EtatRegle::Observation,
        UnitMode::Manual => EtatRegle::Inactif,
    }
}

/// Changement de la configuration des règles Toshiba. `cible` : `toshiba:<unité>` ou
/// `toshiba:budget` (réglages communs).
pub fn changement_regle(cible: &str, auteur: Auteur, par: &str, resume: String, etat_apres: Option<EtatRegle>) -> Evenement {
    let ts = chrono::Utc::now().timestamp_millis();
    Evenement {
        schema: SCHEMA.into(),
        id: format!("daly-{ts}-{}", suivant()),
        ts,
        source: Service::DalyBmsServer,
        type_evenement: TypeEvenement::Changement,
        severite: if etat_apres == Some(EtatRegle::Inactif) { Severite::Avertissement } else { Severite::Info },
        appareil: Some(cible.to_string()),
        point: None,
        message: resume.clone(),
        trace: None,
        alarme: None,
        changement: Some(Changement {
            domaine: DomaineChangement::Configuration,
            cible: cible.to_string(),
            auteur,
            par: Some(par.to_string()),
            version_avant: None,
            // Remplacée par l'empreinte de la configuration quand le collecteur apparie.
            version_apres: format!("daly-{ts}"),
            resume,
            etat_apres,
            diff: None,
            retour: None,
        }),
        donnees: None,
    }
}

/// Commande envoyée à une unité Toshiba par l'API (`charge` : JSON publié tel quel).
pub fn commande_toshiba(node: &str, charge: Value, origine: &Origine) -> Evenement {
    let ts = chrono::Utc::now().timestamp_millis();
    // Point : la seule grandeur commandée, nommée comme dans l'état relu.
    let point = charge.as_object().filter(|o| o.len() == 1).and_then(|o| o.keys().next()).map(|k| {
        let k = if k == "power_level" { "pwr_level" } else { k.as_str() };
        format!("toshiba:{node}/{k}")
    });
    Evenement {
        schema: SCHEMA.into(),
        id: format!("daly-{ts}-{}", suivant()),
        ts,
        source: Service::DalyBmsServer,
        type_evenement: TypeEvenement::Commande,
        severite: Severite::Info,
        appareil: Some(format!("toshiba:{node}")),
        point,
        message: format!("Commande {charge} ({origine})"),
        trace: Some(RefTrace { id: format!("daly-{ts}-{}", suivant()), etape: Etape::Commande }),
        alarme: None,
        changement: None,
        donnees: Some(json!({ "charge": charge, "origine": origine.0 })),
    }
}

/// Publie les événements en tâche de fond (QoS 1, non retenus).
pub fn publier(state: &AppState, evenements: Vec<Evenement>) {
    if evenements.is_empty() {
        return;
    }
    let host = state.config.mqtt.host.clone();
    let port = state.config.mqtt.port;
    tokio::spawn(async move {
        for e in evenements {
            let problemes = e.valider();
            if !problemes.is_empty() {
                tracing::warn!("[Socle] événement {} non publié (contrat) : {problemes:?}", e.id);
                continue;
            }
            let Ok(json) = serde_json::to_string(&e) else { continue };
            if let Err(err) = crate::toshiba::publish_confirmed(&host, port, SUJET, json).await {
                tracing::warn!("[Socle] événement {} non publié : {err}", e.id);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origine_lisible() {
        let ua_firefox = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";
        assert_eq!(
            decrire(Some("http://192.0.2.1:8080/dashboard/toshiba?x=1#y"), Some("192.0.2.10"), Some(ua_firefox)),
            "page /dashboard/toshiba, 192.0.2.10, Firefox (Windows)"
        );
        let ua_android = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36";
        assert_eq!(decrire(None, Some("192.0.2.11"), Some(ua_android)), "API, 192.0.2.11, Chrome (Android)");
        assert_eq!(decrire(None, None, Some("curl/8.5.0")), "API, curl");
        assert_eq!(decrire(None, None, None), "API");
    }

    #[test]
    fn evenements_conformes_au_contrat() {
        let c = changement_regle(
            "toshiba:Shorai-32",
            Auteur::Utilisateur,
            "page /dashboard/toshiba, 192.0.2.10, Firefox (Windows)",
            "Shorai-32 : mode manual".into(),
            Some(etat_regle(UnitMode::Manual)),
        );
        assert!(c.valider().is_empty(), "{:?}", c.valider());
        assert_eq!(c.severite, Severite::Avertissement);
        let b = changement_regle("toshiba:budget", Auteur::Service, "daly-bms-server", "Règles Toshiba : réglages communs modifiés".into(), None);
        assert!(b.valider().is_empty(), "{:?}", b.valider());
        let o = Origine("API, 192.0.2.10".into());
        let cmd = commande_toshiba("Shorai-32", json!({"power": false}), &o);
        assert!(cmd.valider().is_empty(), "{:?}", cmd.valider());
        assert_eq!(cmd.point.as_deref(), Some("toshiba:Shorai-32/power"));
        let cmd = commande_toshiba("Shorai-31", json!({"power_level": 50}), &o);
        assert_eq!(cmd.point.as_deref(), Some("toshiba:Shorai-31/pwr_level"));
        let cmd = commande_toshiba("Shorai-31", json!({"power": true, "mode": "heat"}), &o);
        assert_eq!(cmd.point, None);
        assert_ne!(cmd.id, cmd.trace.as_ref().unwrap().id);
    }
}
