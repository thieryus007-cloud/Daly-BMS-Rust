//! Historique des états sans série dans daly-bms-server (objets Matter et BLE ; clés des objets
//! de la configuration que le registre décrit sans série, moyennes glissantes exclues), des
//! appuis de boutons et des plans, pour le rejeu des automatismes (`rejeu.rs`). Fichier `historique.db` à côté de
//! `home-rules.db` : il peut être effacé sans rien perdre d'autre.
//!
//! Seuls les changements sont gardés : seuil par grandeur pour les nombres, et une valeur qui
//! bouge sous le seuil est quand même notée au plus tard tous les quarts d'heure. Conservation :
//! `[historique] jours` (14 par défaut) ; la dernière valeur de chaque clé est toujours gardée,
//! pour connaître l'état au début d'une période.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, params_from_iter, Connection};
use serde_json::{json, Value};

/// Clés de la vue d'un objet qui ne sont pas des états (identité, lieu, âge, diagnostic radio).
const CLES_IGNOREES: &[&str] = &[
    "id", "nom", "genre", "lieu", "etage", "age_s", "updated_at", "last_seen", "name", "mac", "rssi", "reboot_count",
    "color_x", "color_y", "color_mode", "label", "vendor_id", "product_id",
];

/// Une valeur qui bouge sous le seuil est notée au plus tard après ce délai.
const RAFRAICHIR_MS: i64 = 900_000;

/// Lignes lues au plus pour un rejeu.
pub const LIGNES_MAX: usize = 500_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Ligne {
    pub ts: i64,
    pub objet: String,
    pub cle: String,
    pub valeur: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppuiNote {
    pub ts: i64,
    pub objet: String,
    pub appui: Value,
}

/// Écart minimal pour noter un nombre (`ancien` : dernière valeur notée).
fn seuil(cle: &str, ancien: f64) -> f64 {
    let relatif = |p: f64, min: f64| (ancien.abs() * p).max(min);
    match cle {
        "power_w" => relatif(0.05, 2.0),
        "illuminance_lx" => relatif(0.10, 2.0),
        "temperature_c" | "current_temp" => 0.2,
        "humidity_pct" | "battery_pct" | "brightness_pct" | "level" => 1.0,
        "voltage_v" => 1.0,
        "current_a" => 0.05,
        "energy_kwh" => 0.01,
        "frequency_hz" => 0.1,
        "battery_v" => 0.05,
        "time_to_go_s" | "autonomie_s" => relatif(0.05, 60.0),
        _ => relatif(0.01, 1e-9),
    }
}

/// Filtre des changements, tenu par le runtime (un seul fil).
#[derive(Default)]
pub struct Filtre {
    derniers: HashMap<(String, String), (Value, i64)>,
}

impl Filtre {
    /// Ajoute à `sortie` les clés de `vue` qui ont changé depuis la dernière valeur notée.
    pub fn noter(&mut self, objet: &str, vue: &Value, ts: i64, sortie: &mut Vec<Ligne>) {
        let Some(m) = vue.as_object() else { return };
        for (cle, v) in m {
            if CLES_IGNOREES.contains(&cle.as_str()) {
                continue;
            }
            let k = (objet.to_string(), cle.clone());
            let garder = match self.derniers.get(&k) {
                None => true,
                Some((ancien, t)) => match (ancien.as_f64(), v.as_f64()) {
                    (Some(a), Some(b)) => {
                        let ecart = (b - a).abs();
                        ecart >= seuil(cle, a) || (ecart > 0.0 && ts - t >= RAFRAICHIR_MS)
                    }
                    _ => ancien != v,
                },
            };
            if garder {
                self.derniers.insert(k, (v.clone(), ts));
                sortie.push(Ligne { ts, objet: objet.to_string(), cle: cle.clone(), valeur: v.clone() });
            }
        }
    }
}

pub struct Historique {
    conn: Mutex<Connection>,
}

fn ligne(ts: i64, objet: String, cle: String, texte: &str) -> Ligne {
    Ligne { ts, objet, cle, valeur: serde_json::from_str(texte).unwrap_or(Value::Null) }
}

fn marques(n: usize) -> String {
    vec!["?"; n].join(",")
}

impl Historique {
    pub fn ouvrir(chemin: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open(chemin)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS etats (
                 ts INTEGER NOT NULL, objet TEXT NOT NULL, cle TEXT NOT NULL, valeur TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS etats_objet_ts ON etats(objet, ts);
             CREATE TABLE IF NOT EXISTS appuis (ts INTEGER NOT NULL, objet TEXT NOT NULL, appui TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS appuis_objet_ts ON appuis(objet, ts);",
        )?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn c(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Une transaction par appel (le runtime vide ses tampons toutes les secondes).
    pub fn ecrire(&self, etats: &[Ligne], appuis: &[AppuiNote]) {
        if etats.is_empty() && appuis.is_empty() {
            return;
        }
        let mut c = self.c();
        let r = (|| -> rusqlite::Result<()> {
            let t = c.transaction()?;
            {
                let mut s = t.prepare_cached("INSERT INTO etats (ts, objet, cle, valeur) VALUES (?1, ?2, ?3, ?4)")?;
                for l in etats {
                    s.execute(params![l.ts, l.objet, l.cle, l.valeur.to_string()])?;
                }
                let mut s = t.prepare_cached("INSERT INTO appuis (ts, objet, appui) VALUES (?1, ?2, ?3)")?;
                for a in appuis {
                    s.execute(params![a.ts, a.objet, a.appui.to_string()])?;
                }
            }
            t.commit()
        })();
        if let Err(e) = r {
            tracing::warn!("historique : écriture impossible : {e}");
        }
    }

    /// État de chaque clé des `objets` juste avant `debut`, puis les changements de
    /// `[debut, fin[` (au plus `max` lignes, dans l'ordre).
    pub fn etats(&self, objets: &[String], debut: i64, fin: i64, max: usize) -> rusqlite::Result<(Vec<Ligne>, Vec<Ligne>)> {
        if objets.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let c = self.c();
        let liste = marques(objets.len());
        // SQLite : avec MAX(), les autres colonnes sont celles de la ligne retenue.
        let mut s = c.prepare(&format!(
            "SELECT MAX(ts), objet, cle, valeur FROM etats WHERE ts < ? AND objet IN ({liste}) GROUP BY objet, cle"
        ))?;
        let mut p: Vec<rusqlite::types::Value> = vec![debut.into()];
        p.extend(objets.iter().map(|o| o.clone().into()));
        let initial = s
            .query_map(params_from_iter(p.iter()), |r| Ok(ligne(r.get(0)?, r.get(1)?, r.get(2)?, &r.get::<_, String>(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut s = c.prepare(&format!(
            "SELECT ts, objet, cle, valeur FROM etats WHERE ts >= ? AND ts < ? AND objet IN ({liste}) ORDER BY ts, rowid LIMIT ?"
        ))?;
        let mut p: Vec<rusqlite::types::Value> = vec![debut.into(), fin.into()];
        p.extend(objets.iter().map(|o| o.clone().into()));
        p.push(i64::try_from(max).unwrap_or(i64::MAX).into());
        let changements = s
            .query_map(params_from_iter(p.iter()), |r| Ok(ligne(r.get(0)?, r.get(1)?, r.get(2)?, &r.get::<_, String>(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((initial, changements))
    }

    pub fn appuis(&self, objets: &[String], debut: i64, fin: i64, max: usize) -> rusqlite::Result<Vec<AppuiNote>> {
        if objets.is_empty() {
            return Ok(Vec::new());
        }
        let c = self.c();
        let mut s = c.prepare(&format!(
            "SELECT ts, objet, appui FROM appuis WHERE ts >= ? AND ts < ? AND objet IN ({}) ORDER BY ts, rowid LIMIT ?",
            marques(objets.len())
        ))?;
        let mut p: Vec<rusqlite::types::Value> = vec![debut.into(), fin.into()];
        p.extend(objets.iter().map(|o| o.clone().into()));
        p.push(i64::try_from(max).unwrap_or(i64::MAX).into());
        let v = s
            .query_map(params_from_iter(p.iter()), |r| {
                let t: String = r.get(2)?;
                Ok(AppuiNote { ts: r.get(0)?, objet: r.get(1)?, appui: serde_json::from_str(&t).unwrap_or(Value::Null) })
            })?
            .collect();
        v
    }

    /// Plus ancienne valeur gardée (ms), ou `None` si l'historique est vide.
    pub fn depuis(&self) -> Option<i64> {
        self.c().query_row("SELECT MIN(ts) FROM etats", [], |r| r.get::<_, Option<i64>>(0)).ok().flatten()
    }

    /// Lignes pour l'API (`/api/historique`), les plus récentes d'abord.
    pub fn lire(&self, objet: &str, cle: Option<&str>, debut: i64, fin: i64, limite: u32) -> Vec<Value> {
        let c = self.c();
        let r = (|| -> rusqlite::Result<Vec<Value>> {
            let mut s = c.prepare(
                "SELECT ts, cle, valeur FROM etats WHERE objet = ?1 AND (?2 IS NULL OR cle = ?2) AND ts >= ?3 AND ts < ?4
                 ORDER BY ts DESC, rowid DESC LIMIT ?5",
            )?;
            let v = s
                .query_map(params![objet, cle, debut, fin, limite], |r| {
                    let t: String = r.get(2)?;
                    Ok(json!({"ts": r.get::<_, i64>(0)?, "cle": r.get::<_, String>(1)?, "valeur": serde_json::from_str::<Value>(&t).unwrap_or(Value::Null)}))
                })?
                .collect();
            v
        })();
        r.unwrap_or_else(|e| {
            tracing::warn!("historique : lecture impossible : {e}");
            Vec::new()
        })
    }

    /// Efface ce qui a plus de `jours` jours, sauf la dernière valeur de chaque clé.
    pub fn purger(&self, jours: u32) {
        let limite = crate::journal::maintenant_ms() - i64::from(jours) * 86_400_000;
        let c = self.c();
        let r = c
            .execute(
                "DELETE FROM etats WHERE ts < ?1
                   AND rowid NOT IN (SELECT MAX(rowid) FROM etats WHERE ts < ?1 GROUP BY objet, cle)",
                params![limite],
            )
            .and_then(|_| c.execute("DELETE FROM appuis WHERE ts < ?1", params![limite]));
        if let Err(e) = r {
            tracing::warn!("historique : purge impossible : {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtre_seuils_et_rafraichissement() {
        let mut f = Filtre::default();
        let mut s = Vec::new();
        let vue = |p: f64, on: bool| json!({"id": "matter:3", "nom": "Lave-linge", "age_s": 4, "power_w": p, "on": on, "disponible": true});
        f.noter("matter:3", &vue(0.3, true), 0, &mut s);
        assert_eq!(s.len(), 3, "première vue : toutes les clés d'état, sans identité ni âge : {s:?}");
        s.clear();
        f.noter("matter:3", &vue(1.5, true), 10_000, &mut s);
        assert!(s.is_empty(), "1,2 W de plus : sous le seuil de 2 W");
        f.noter("matter:3", &vue(80.0, true), 20_000, &mut s);
        assert_eq!(s.iter().map(|l| (l.cle.as_str(), l.valeur.as_f64())).collect::<Vec<_>>(), vec![("power_w", Some(80.0))]);
        s.clear();
        f.noter("matter:3", &vue(82.0, true), 30_000, &mut s);
        assert!(s.is_empty(), "2 W sur 80 W : sous 5 %");
        f.noter("matter:3", &vue(82.0, false), 40_000, &mut s);
        assert_eq!(s.len(), 1, "booléen changé : noté");
        s.clear();
        f.noter("matter:3", &vue(82.5, false), 20_000 + RAFRAICHIR_MS, &mut s);
        assert_eq!(s.len(), 1, "valeur qui bouge sous le seuil : notée après un quart d'heure");
    }

    #[test]
    fn ecriture_lecture_et_purge() {
        let h = Historique::ouvrir(Path::new(":memory:")).unwrap();
        let maintenant = crate::journal::maintenant_ms();
        let jour = 86_400_000;
        let l = |ts: i64, cle: &str, v: Value| Ligne { ts, objet: "matter:11".into(), cle: cle.into(), valeur: v };
        h.ecrire(
            &[
                l(maintenant - 20 * jour, "occupied", json!(false)),
                l(maintenant - 19 * jour, "occupied", json!(true)),
                l(maintenant - 2 * jour, "occupied", json!(false)),
                l(maintenant - jour, "illuminance_lx", json!(12.0)),
            ],
            &[AppuiNote { ts: maintenant - jour, objet: "matter:5".into(), appui: json!({"bouton": 1, "geste": "appui"}) }],
        );
        let (initial, chg) = h.etats(&["matter:11".into()], maintenant - 3 * jour, maintenant, 100).unwrap();
        assert_eq!(initial.len(), 1, "{initial:?}");
        assert_eq!(initial[0].valeur, json!(true), "état au début de la période : dernière valeur avant");
        assert_eq!(chg.len(), 2);
        assert_eq!(h.appuis(&["matter:5".into()], maintenant - 3 * jour, maintenant, 10).unwrap().len(), 1);
        h.purger(14);
        let (initial, _) = h.etats(&["matter:11".into()], maintenant - 3 * jour, maintenant, 100).unwrap();
        assert_eq!(initial[0].valeur, json!(true), "la dernière valeur avant la limite est gardée");
        assert_eq!(h.lire("matter:11", Some("occupied"), 0, maintenant + 1, 10).len(), 2, "la plus vieille est effacée");
        assert!(h.depuis().is_some());
    }
}
