//! Mot de passe d'écriture des BMS : choisi sur la page « Paramétrages BMS », gardé sur le Pi5 seulement
//! (`/var/lib/daly-bms/mot-de-passe-ecriture`, lisible du seul compte du service ; `bms-clock-sync.sh` le lit aussi).
//! Sans ce fichier, celui de l'application Daly.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

const USINE: &str = "12345678";
/// Après tant d'échecs de suite, plus aucun essai pendant `REPOS`.
const ESSAIS: u32 = 5;
const REPOS: Duration = Duration::from_secs(60);

static ECHECS: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));

fn fichier() -> PathBuf {
    // systemd donne la liste des dossiers du service, séparés par « : ».
    let d = std::env::var("STATE_DIRECTORY").ok().and_then(|d| d.split(':').next().map(str::to_string)).filter(|d| !d.is_empty());
    Path::new(d.as_deref().unwrap_or("/var/lib/daly-bms")).join("mot-de-passe-ecriture")
}

fn lire(f: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(f) {
        Ok(t) => Ok(t.trim_end_matches(['\r', '\n']).to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(USINE.into()),
        Err(e) => Err(e),
    }
}

/// Même durée quel que soit l'endroit où les deux diffèrent.
fn egal(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn juger(f: &Path, donne: &str, echecs: &mut (u32, Option<Instant>), maintenant: Instant) -> Result<(), (StatusCode, &'static str)> {
    if echecs.1.is_some_and(|t| maintenant < t) {
        return Err((StatusCode::TOO_MANY_REQUESTS, "Trop d'essais : attendez une minute"));
    }
    let bon = lire(f).map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Mot de passe d'écriture illisible sur le Pi5"))?;
    if egal(&bon, donne) {
        *echecs = (0, None);
        return Ok(());
    }
    echecs.0 += 1;
    if echecs.0 >= ESSAIS {
        *echecs = (0, Some(maintenant + REPOS));
    }
    Err((StatusCode::FORBIDDEN, "Mot de passe incorrect"))
}

fn refus((code, texte): (StatusCode, &'static str)) -> Response {
    (code, Json(json!({ "error": texte }))).into_response()
}

/// À appeler avant toute écriture vers un BMS.
pub fn verifier(donne: &str) -> Result<(), Response> {
    let mut e = ECHECS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    juger(&fichier(), donne, &mut e, Instant::now()).map_err(refus)
}

/// Le mot de passe d'usine est-il encore en service ?
pub fn d_usine() -> bool {
    lire(&fichier()).is_ok_and(|m| m == USINE)
}

#[derive(Deserialize)]
pub struct Changement {
    ancien: String,
    nouveau: String,
}

/// Ce que `bms-clock-sync.sh` peut mettre tel quel dans une chaîne JSON.
fn acceptable(m: &str) -> bool {
    (8..=64).contains(&m.len()) && m != USINE && m.bytes().all(|b| (b'!'..=b'~').contains(&b) && !matches!(b, b'"' | b'\\'))
}

fn ecrire(f: &Path, m: &str) -> std::io::Result<()> {
    use std::io::Write;
    let neuf = f.with_extension("neuf");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut s = o.open(&neuf)?;
    s.write_all(m.as_bytes())?;
    s.sync_all()?;
    std::fs::rename(&neuf, f)
}

/// POST /api/v1/bms/write-password — `{ "ancien": "…", "nouveau": "…" }`
pub async fn changer(Json(c): Json<Changement>) -> Response {
    if let Err(r) = verifier(&c.ancien) {
        return r;
    }
    if !acceptable(&c.nouveau) {
        return refus((StatusCode::UNPROCESSABLE_ENTITY, "De 8 à 64 caractères sans espace, accent, guillemet ni barre inverse, et pas celui d'usine"));
    }
    if let Err(e) = ecrire(&fichier(), &c.nouveau) {
        tracing::error!("mot de passe d'écriture non enregistré : {e}");
        return refus((StatusCode::INTERNAL_SERVER_ERROR, "Le mot de passe n'a pas pu être enregistré : l'ancien reste en service"));
    }
    tracing::info!("mot de passe d'écriture des BMS changé");
    Json(json!({ "ok": true })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usine_changement_et_essais_rates() {
        let (f, t, mut e) = (std::env::temp_dir().join(format!("mot-de-passe-essai-{}", std::process::id())), Instant::now(), (0, None));
        let _ = std::fs::remove_file(&f);
        assert!(juger(&f, USINE, &mut e, t).is_ok(), "sans fichier : celui d'usine");
        ecrire(&f, "Soleil-2027!").unwrap();
        assert_eq!(juger(&f, USINE, &mut e, t).unwrap_err().0, StatusCode::FORBIDDEN);
        assert!(juger(&f, "Soleil-2027!", &mut e, t).is_ok());
        assert_eq!(e, (0, None), "un succès efface les échecs");
        for _ in 0..ESSAIS {
            assert_eq!(juger(&f, "non", &mut e, t).unwrap_err().0, StatusCode::FORBIDDEN);
        }
        assert_eq!(juger(&f, "Soleil-2027!", &mut e, t).unwrap_err().0, StatusCode::TOO_MANY_REQUESTS, "même le bon attend");
        assert!(juger(&f, "Soleil-2027!", &mut e, t + REPOS).is_ok());
        std::fs::remove_file(&f).unwrap();
    }

    #[test]
    fn mots_acceptes() {
        assert!(acceptable("Soleil-2027!") && acceptable("a$b'c`d%"));
        for m in ["court", USINE, "deux mots", "guil\"lemet", "barre\\barre", "étéétéété", &"x".repeat(65)] {
            assert!(!acceptable(m), "{m}");
        }
    }
}
