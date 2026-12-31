//! Sauvegardes du Pi5 sur son NVMe (docs/dashboards/ecrans/11-systeme.md § 3). Ce service ne copie rien et n'a aucun droit
//! sur systemd : il lit les dossiers des copies, écrit une date pour demander une sauvegarde (une unité `.path` la
//! surveille) et le nombre de copies à garder, que le lanceur relit et borne (`scripts/santuario-sauvegarde.sh`).

use std::path::Path as Chemin;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::Sauvegardes as Lieux;
use crate::horloge::maintenant_ms;
use crate::releves::Maison;
use crate::web::{erreur, interne, Erreur};

struct Genre {
    cle: &'static str,
    nom: &'static str,
    contenu: &'static str,
    quand: &'static str,
    /// Dossier des copies, début et fin de leur nom ; ce qui est entre les deux est une date.
    dossier: &'static str,
    debut: &'static str,
    fin: &'static str,
    /// Copies gardées sans autre choix, et au plus. Mêmes valeurs dans `santuario-sauvegarde.sh`.
    garder: u8,
    max: u8,
    /// Une copie plus vieille est en retard.
    limite_h: i64,
}

const GENRES: [Genre; 3] = [
    Genre { cle: "reglages", nom: "Réglages et programmes", contenu: "Automatismes, alertes, écrans, comptes, programmes installés.", quand: "Chaque nuit, vers 3 h 45", dossier: "config", debut: "config-", fin: ".tar.zst", garder: 7, max: 30, limite_h: 30 },
    Genre { cle: "historique", nom: "Historique des mesures", contenu: "Toutes les mesures d’énergie, relues après la copie.", quand: "Chaque nuit, vers 4 h 15", dossier: "", debut: "metrics.redb.", fin: "", garder: 3, max: 7, limite_h: 30 },
    Genre { cle: "systeme", nom: "Image du système", contenu: "Le disque de démarrage entier, pour repartir sur un Pi5 neuf.", quand: "Le dimanche, vers 3 h", dossier: "sdcard", debut: "pi5-sdcard-", fin: ".img.zst", garder: 2, max: 4, limite_h: 8 * 24 },
];

/// Une demande que rien n'a suivie après ce délai n'a pas démarré.
const DEPART_MS: i64 = 30_000;

/// Date de fichier en ms.
fn date(m: &std::fs::Metadata) -> Option<i64> {
    m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_millis() as i64)
}

/// Les copies finies, la plus récente d'abord.
fn copies(l: &Lieux, g: &Genre) -> Vec<(i64, u64)> {
    let mut v: Vec<_> = std::fs::read_dir(l.copies.join(g.dossier)).into_iter().flatten().flatten().filter_map(|e| {
        let nom = e.file_name().into_string().ok()?;
        let milieu = nom.strip_prefix(g.debut)?.strip_suffix(g.fin)?;
        let m = e.metadata().ok().filter(|m| m.is_file() && !milieu.is_empty() && milieu.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'_' | b'-')))?;
        Some((date(&m)?, m.len()))
    }).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v
}

fn garder(l: &Lieux, g: &Genre) -> u8 {
    std::fs::read_to_string(l.demandes.join(format!("{}.garder", g.cle))).ok().and_then(|t| t.trim().parse().ok()).filter(|n| (1..=g.max).contains(n)).unwrap_or(g.garder)
}

fn etat(l: &Lieux, g: &Genre, maintenant: i64) -> Value {
    let copies = copies(l, g);
    let e: Value = std::fs::read(l.etats.join(g.cle).join("etat.json")).ok().and_then(|t| serde_json::from_str(&String::from_utf8_lossy(&t)).ok()).unwrap_or(Value::Null);
    let debut = e["debut"].as_i64().map_or(0, |s| s * 1000);
    let tourne = l.en_cours.join(format!("santuario-sauvegarde-{}", g.cle)).is_dir();
    // `debut` est à la seconde : une demande de la même seconde a été suivie.
    let demande = std::fs::metadata(l.demandes.join(format!("{}.demande", g.cle))).ok().and_then(|m| date(&m)).filter(|d| *d >= debut + 1000);
    let attend = demande.is_some_and(|d| maintenant - d < DEPART_MS);
    let echec = match () {
        _ if tourne || attend => None,
        _ if demande.is_some() => Some("la demande n’a pas été suivie".to_string()),
        _ if e["debut"].is_i64() && e["fin"].is_null() => Some("elle a été interrompue".into()),
        _ if e["ok"] == false => Some(e["message"].as_str().filter(|t| !t.is_empty()).unwrap_or("raison inconnue").into()),
        _ => None,
    };
    let retard = copies.first().is_none_or(|(ts, _)| maintenant - ts > g.limite_h * 3_600_000);
    json!({
        "cle": g.cle, "nom": g.nom, "contenu": g.contenu, "quand": g.quand, "garder": garder(l, g), "max": g.max,
        "en_cours": tourne || attend, "retard": retard, "echec": echec,
        "copies": copies.iter().map(|(ts, octets)| json!({"ts": ts, "octets": octets})).collect::<Vec<_>>(),
    })
}

/// `monte` : le dossier des copies se lit, donc le NVMe est là.
fn lire(l: &Lieux, maintenant: i64) -> Value {
    let monte = std::fs::read_dir(&l.copies).is_ok();
    json!({"monte": monte, "liste": if monte { GENRES.iter().map(|g| etat(l, g, maintenant)).collect::<Vec<_>>() } else { vec![] }})
}

/// Première chose à dire des sauvegardes ; rien si tout va bien.
pub fn phrase(s: &Value, maintenant: i64) -> Option<String> {
    let liste = s["liste"].as_array()?;
    let nom = |x: &Value| x["nom"].as_str().unwrap_or("").to_string();
    if let Some(x) = liste.iter().find(|x| x["echec"].is_string()) {
        return Some(format!("La sauvegarde « {} » a échoué.", nom(x)));
    }
    let x = liste.iter().find(|x| x["retard"] == true && x["en_cours"] != true)?;
    Some(match x["copies"][0]["ts"].as_i64().map(|ts| (maintenant - ts) / 86_400_000) {
        Some(j) => format!("La sauvegarde « {} » date de {j} jour{}.", nom(x), if j > 1 { "s" } else { "" }),
        None => format!("Aucune sauvegarde « {} ».", nom(x)),
    })
}

/// Un disque en panne peut bloquer une lecture : elle ne retient ni le service ni l'écran.
async fn relire(m: &Arc<Maison>) {
    let l = m.config.sauvegardes.clone();
    let lu = tokio::time::timeout(Duration::from_secs(5), tokio::task::spawn_blocking(move || lire(&l, maintenant_ms()))).await;
    m.recevoir("sauvegardes", lu.ok().and_then(Result::ok).unwrap_or_else(|| json!({"monte": false, "liste": []})));
    m.publier("systeme");
}

pub async fn tenir(m: Arc<Maison>) {
    if m.config.sauvegardes.copies.as_os_str().is_empty() {
        return;
    }
    let mut lu: Option<tokio::time::Instant> = None;
    loop {
        let cadence = Duration::from_secs(if m.magasin.affiche("systeme") { 2 } else { 300 });
        if lu.is_none_or(|t| t.elapsed() >= cadence) {
            relire(&m).await;
            lu = Some(tokio::time::Instant::now());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn genre(cle: &str) -> Result<&'static Genre, Erreur> {
    GENRES.iter().find(|g| g.cle == cle).ok_or_else(|| erreur(StatusCode::NOT_FOUND, "Sauvegarde inconnue."))
}

fn ecrire(dossier: &Chemin, nom: &str, texte: &str) -> Result<(), Erreur> {
    std::fs::create_dir_all(dossier).and_then(|()| std::fs::write(dossier.join(nom), texte)).map_err(|e| interne(e.into()))
}

/// « Sauvegarder maintenant ». Une seule à la fois : le disque sert aussi aux mesures.
pub async fn demander(State(m): State<Arc<Maison>>, Path(cle): Path<String>) -> Result<Json<Value>, Erreur> {
    crate::radars::permis(&m)?;
    let (g, l) = (genre(&cle)?, &m.config.sauvegardes);
    let s = lire(l, maintenant_ms());
    if s["monte"] != true {
        return Err(erreur(StatusCode::CONFLICT, "Le disque NVMe du Pi5 ne répond pas."));
    }
    if let Some(x) = s["liste"].as_array().into_iter().flatten().find(|x| x["en_cours"] == true) {
        return Err(erreur(StatusCode::CONFLICT, format!("« {} » est en cours : attendez sa fin.", x["nom"].as_str().unwrap_or(""))));
    }
    ecrire(&l.demandes, &format!("{}.demande", g.cle), &maintenant_ms().to_string())?;
    tracing::info!("sauvegarde « {} » demandée", g.nom);
    relire(&m).await;
    Ok(Json(json!({"demandee": g.cle})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rotation {
    garder: u8,
}

/// Nombre de copies gardées ; il sert à la sauvegarde suivante.
pub async fn regler(State(m): State<Arc<Maison>>, Path(cle): Path<String>, Json(r): Json<Rotation>) -> Result<Json<Value>, Erreur> {
    crate::radars::permis(&m)?;
    let g = genre(&cle)?;
    if !(1..=g.max).contains(&r.garder) {
        return Err(erreur(StatusCode::UNPROCESSABLE_ENTITY, format!("De 1 à {} copies.", g.max)));
    }
    ecrire(&m.config.sauvegardes.demandes, &format!("{}.garder", g.cle), &r.garder.to_string())?;
    tracing::info!("sauvegarde « {} » : {} copies gardées", g.nom, r.garder);
    relire(&m).await;
    Ok(Json(json!({"garder": r.garder})))
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;

    /// Dossiers d'essai, effacés à la fin.
    struct Essai(Lieux, std::path::PathBuf);
    impl Drop for Essai {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }
    fn essai(nom: &str) -> Essai {
        let d = std::env::temp_dir().join(format!("maison-sauvegardes-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let l = Lieux { copies: d.join("copies"), etats: d.join("etats"), en_cours: d.join("run"), demandes: d.join("demandes") };
        for x in ["copies/config", "copies/sdcard", "run", "demandes", "etats/historique", "etats/reglages", "etats/systeme"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        Essai(l, d)
    }
    fn poser(e: &Essai, chemin: &str, octets: usize, ts: i64) {
        std::fs::write(e.1.join(chemin), vec![0; octets]).unwrap();
        std::fs::File::options().write(true).open(e.1.join(chemin)).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_millis(ts as u64)).unwrap();
    }

    #[test]
    fn copies_rotation_et_retard() {
        let e = essai("copies");
        let t = 1_800_000_000_000;
        poser(&e, "copies/metrics.redb.20261230_042407", 30, t - 25 * H);
        poser(&e, "copies/metrics.redb.20261231_041654", 31, t - H);
        poser(&e, "copies/metrics.redb.20261231_051654.partial", 9, t);
        poser(&e, "copies/config/config-20261231-0345.tar.zst", 7, t - 31 * H);
        poser(&e, "copies/config/autre.tar.zst", 7, t);
        let s = lire(&e.0, t);
        let l = s["liste"].as_array().unwrap();
        assert_eq!((s["monte"].as_bool(), l.len()), (Some(true), 3));
        assert_eq!(l[1]["copies"], json!([{"ts": t - H, "octets": 31}, {"ts": t - 25 * H, "octets": 30}]), "la copie en train de se faire n'est pas montrée");
        assert_eq!(l.iter().map(|x| (x["garder"].as_u64().unwrap(), x["max"].as_u64().unwrap(), x["retard"].as_bool().unwrap())).collect::<Vec<_>>(), [(7, 30, true), (3, 7, false), (2, 4, true)]);
        assert_eq!(phrase(&s, t).unwrap(), "La sauvegarde « Réglages et programmes » date de 1 jour.");
        poser(&e, "copies/config/config-20261231-0445.tar.zst", 7, t);
        assert_eq!(phrase(&lire(&e.0, t), t).unwrap(), "Aucune sauvegarde « Image du système ».");
        poser(&e, "copies/sdcard/pi5-sdcard-20261213_030428.img.zst", 7, t - 18 * 24 * H);
        assert_eq!(phrase(&lire(&e.0, t), t).unwrap(), "La sauvegarde « Image du système » date de 18 jours.");
        poser(&e, "copies/sdcard/pi5-sdcard-20261230_030428.img.zst", 7, t - 7 * 24 * H);
        assert!(phrase(&lire(&e.0, t), t).is_none());
        // Un nombre hors bornes ou illisible ne change rien.
        for (texte, voulu) in [("5", 5), ("7\n", 7), ("8", 3), ("0", 3), ("$(rm)", 3)] {
            std::fs::write(e.0.demandes.join("historique.garder"), texte).unwrap();
            assert_eq!(lire(&e.0, t)["liste"][1]["garder"], voulu, "{texte}");
        }
        std::fs::remove_dir_all(&e.0.copies).unwrap();
        assert_eq!(lire(&e.0, t), json!({"monte": false, "liste": []}));
    }

    #[test]
    fn demande_course_et_echec() {
        let e = essai("etats");
        let t = 1_800_000_000_000;
        let voir = |t: i64| { let x = lire(&e.0, t)["liste"][1].clone(); (x["en_cours"].as_bool().unwrap(), x["echec"].as_str().map(String::from)) };
        let noter = |j: &str| std::fs::write(e.0.etats.join("historique/etat.json"), j).unwrap();
        assert_eq!(voir(t), (false, None), "jamais lancée d'ici");
        poser(&e, "demandes/historique.demande", 1, t);
        assert_eq!(voir(t + 1000), (true, None), "demandée, pas encore partie");
        assert_eq!(voir(t + 40_000).1.unwrap(), "la demande n’a pas été suivie");
        std::fs::create_dir(e.0.en_cours.join("santuario-sauvegarde-historique")).unwrap();
        noter(&format!("{{\"debut\":{},\"fin\":null,\"ok\":null,\"message\":\"\"}}", t / 1000));
        assert_eq!(voir(t + 60_000), (true, None));
        std::fs::remove_dir(e.0.en_cours.join("santuario-sauvegarde-historique")).unwrap();
        assert_eq!(voir(t + 60_000).1.unwrap(), "elle a été interrompue");
        noter(&format!("{{\"debut\":{},\"fin\":{},\"ok\":true,\"message\":\"\"}}", t / 1000, t / 1000 + 50));
        assert_eq!(voir(t + 60_000), (false, None));
        noter(&format!("{{\"debut\":{},\"fin\":{},\"ok\":false,\"message\":\"espace insuffisant\"}}", t / 1000, t / 1000 + 50));
        assert_eq!(voir(t + 60_000), (false, Some("espace insuffisant".into())));
        assert_eq!(phrase(&lire(&e.0, t), t).unwrap(), "La sauvegarde « Historique des mesures » a échoué.");
    }
}
