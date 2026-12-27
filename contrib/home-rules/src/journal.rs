//! SQLite (`home-rules.db`) : journal des exécutions, versions des automatismes, variables,
//! minuteries et état des blocs à mémoire des programmes. Écritures peu nombreuses (quelques-unes
//! par minute ; états des blocs : une transaction par seconde au plus) : connexion unique sous
//! verrou, mode WAL.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub struct Journal {
    conn: Mutex<Connection>,
}

/// Versions gardées par automatisme.
const VERSIONS_GARDEES: i64 = 200;

pub fn maintenant_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Journal {
    pub fn ouvrir(chemin: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open(chemin)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS executions (
                 id INTEGER PRIMARY KEY,
                 ts INTEGER NOT NULL,
                 automatisme TEXT NOT NULL,
                 mode TEXT NOT NULL,
                 declencheur TEXT NOT NULL,
                 entree TEXT,
                 sortie TEXT,
                 actions TEXT NOT NULL,
                 note TEXT,
                 duree_us INTEGER,
                 erreur TEXT);
             CREATE INDEX IF NOT EXISTS executions_aut ON executions(automatisme, ts);
             CREATE TABLE IF NOT EXISTS versions (
                 id INTEGER PRIMARY KEY,
                 automatisme TEXT NOT NULL,
                 ts INTEGER NOT NULL,
                 origine TEXT NOT NULL,
                 contenu TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS versions_aut ON versions(automatisme, id);
             CREATE TABLE IF NOT EXISTS variables (cle TEXT PRIMARY KEY, valeurs TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS minuteries (
                 automatisme TEXT NOT NULL, id TEXT NOT NULL, echeance_ms INTEGER NOT NULL,
                 PRIMARY KEY (automatisme, id));
             CREATE TABLE IF NOT EXISTS etats_blocs (
                 programme TEXT NOT NULL, bloc TEXT NOT NULL, empreinte TEXT NOT NULL,
                 etat TEXT NOT NULL, ts INTEGER NOT NULL,
                 PRIMARY KEY (programme, bloc));",
        )?;
        // Colonne ajoutée avec les programmes Logic-Mesh : nœuds d'une table évaluée par un
        // bloc `DecisionTable`.
        let a_trace: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('executions') WHERE name = 'trace'")?
            .exists([])?;
        if !a_trace {
            conn.execute_batch("ALTER TABLE executions ADD COLUMN trace TEXT;")?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn c(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn execution(
        &self,
        automatisme: &str,
        mode: &str,
        declencheur: &Value,
        entree: Option<&Value>,
        sortie: Option<&Value>,
        actions: &Value,
        note: Option<&str>,
        duree_us: Option<u64>,
        erreur: Option<&str>,
    ) {
        self.execution_avec_trace(automatisme, mode, declencheur, entree, sortie, actions, note, duree_us, erreur, None);
    }

    /// `execution`, avec la trace (nœuds) d'une table évaluée par un bloc `DecisionTable`.
    #[allow(clippy::too_many_arguments)]
    pub fn execution_avec_trace(
        &self,
        automatisme: &str,
        mode: &str,
        declencheur: &Value,
        entree: Option<&Value>,
        sortie: Option<&Value>,
        actions: &Value,
        note: Option<&str>,
        duree_us: Option<u64>,
        erreur: Option<&str>,
        trace: Option<&Value>,
    ) {
        let r = self.c().execute(
            "INSERT INTO executions (ts, automatisme, mode, declencheur, entree, sortie, actions, note, duree_us, erreur, trace)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                maintenant_ms(),
                automatisme,
                mode,
                declencheur.to_string(),
                entree.map(Value::to_string),
                sortie.map(Value::to_string),
                actions.to_string(),
                note,
                duree_us.and_then(|d| i64::try_from(d).ok()),
                erreur,
                trace.map(Value::to_string),
            ],
        );
        if let Err(e) = r {
            tracing::warn!("journal : écriture impossible : {e}");
        }
    }

    /// Dernières exécutions (les plus récentes d'abord), dans `[debut, fin[` (ms Unix) si donnés ;
    /// `details` : avec entrée et sortie.
    pub fn executions(&self, automatisme: Option<&str>, periode: (Option<i64>, Option<i64>), limite: u32, details: bool) -> Vec<Value> {
        let c = self.c();
        let sql = "SELECT id, ts, automatisme, mode, declencheur, entree, sortie, actions, note, duree_us, erreur, trace
                   FROM executions WHERE (?1 IS NULL OR automatisme = ?1) AND (?3 IS NULL OR ts >= ?3)
                   AND (?4 IS NULL OR ts < ?4) ORDER BY id DESC LIMIT ?2";
        let Ok(mut st) = c.prepare(sql) else { return Vec::new() };
        let json_ou_null = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null);
        let lignes = st.query_map(params![automatisme, limite, periode.0, periode.1], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "ts": r.get::<_, i64>(1)?,
                "automatisme": r.get::<_, String>(2)?,
                "mode": r.get::<_, String>(3)?,
                "declencheur": json_ou_null(r.get(4)?),
                "entree": if details { json_ou_null(r.get(5)?) } else { Value::Null },
                "sortie": if details { json_ou_null(r.get(6)?) } else { Value::Null },
                "actions": json_ou_null(r.get(7)?),
                "note": r.get::<_, Option<String>>(8)?,
                "duree_us": r.get::<_, Option<i64>>(9)?,
                "erreur": r.get::<_, Option<String>>(10)?,
                "trace": if details { json_ou_null(r.get(11)?) } else { Value::Null },
            }))
        });
        lignes.map(|l| l.filter_map(Result::ok).collect()).unwrap_or_default()
    }

    /// Enregistre une version ; rien si elle est identique à la dernière.
    pub fn version(&self, automatisme: &str, contenu: &Value, origine: &str) -> anyhow::Result<Option<i64>> {
        let c = self.c();
        let texte = contenu.to_string();
        let derniere: Option<String> = c
            .query_row(
                "SELECT contenu FROM versions WHERE automatisme = ?1 ORDER BY id DESC LIMIT 1",
                params![automatisme],
                |r| r.get(0),
            )
            .optional()?;
        if derniere.as_deref() == Some(texte.as_str()) {
            return Ok(None);
        }
        c.execute(
            "INSERT INTO versions (automatisme, ts, origine, contenu) VALUES (?1, ?2, ?3, ?4)",
            params![automatisme, maintenant_ms(), origine, texte],
        )?;
        let id = c.last_insert_rowid();
        c.execute(
            "DELETE FROM versions WHERE automatisme = ?1 AND id NOT IN
               (SELECT id FROM versions WHERE automatisme = ?1 ORDER BY id DESC LIMIT ?2)",
            params![automatisme, VERSIONS_GARDEES],
        )?;
        Ok(Some(id))
    }

    pub fn versions(&self, automatisme: &str) -> Vec<Value> {
        let c = self.c();
        let Ok(mut st) = c.prepare(
            "SELECT id, ts, origine, length(contenu) FROM versions WHERE automatisme = ?1 ORDER BY id DESC",
        ) else {
            return Vec::new();
        };
        st.query_map(params![automatisme], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "origine": r.get::<_, String>(2)?, "taille": r.get::<_, i64>(3)?}))
        })
        .map(|l| l.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn version_contenu(&self, automatisme: &str, id: i64) -> Option<Value> {
        self.c()
            .query_row(
                "SELECT contenu FROM versions WHERE automatisme = ?1 AND id = ?2",
                params![automatisme, id],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    pub fn variables(&self) -> Vec<(String, Value)> {
        let c = self.c();
        let Ok(mut st) = c.prepare("SELECT cle, valeurs FROM variables") else { return Vec::new() };
        st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map(|l| {
                l.filter_map(Result::ok)
                    .filter_map(|(k, v)| serde_json::from_str(&v).ok().map(|v| (k, v)))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn ecrire_variables(&self, cle: &str, valeurs: &Value) {
        if let Err(e) = self.c().execute(
            "INSERT INTO variables (cle, valeurs) VALUES (?1, ?2)
             ON CONFLICT(cle) DO UPDATE SET valeurs = excluded.valeurs",
            params![cle, valeurs.to_string()],
        ) {
            tracing::warn!("variables « {cle} » non enregistrées : {e}");
        }
    }

    pub fn minuteries(&self) -> Vec<(String, String, i64)> {
        let c = self.c();
        let Ok(mut st) = c.prepare("SELECT automatisme, id, echeance_ms FROM minuteries") else { return Vec::new() };
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map(|l| l.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn ecrire_minuteries(&self, toutes: &[(String, String, i64)]) {
        let mut c = self.c();
        let r = (|| -> rusqlite::Result<()> {
            let tx = c.transaction()?;
            tx.execute("DELETE FROM minuteries", [])?;
            for (a, id, e) in toutes {
                tx.execute("INSERT INTO minuteries (automatisme, id, echeance_ms) VALUES (?1, ?2, ?3)", params![a, id, e])?;
            }
            tx.commit()
        })();
        if let Err(e) = r {
            tracing::warn!("minuteries non enregistrées : {e}");
        }
    }

    /// États des blocs à mémoire : (programme, bloc, empreinte du programme, état), une
    /// ligne par bloc remplacée à chaque écriture.
    pub fn ecrire_etats_blocs(&self, lignes: &[(String, String, String, Value)]) {
        let mut c = self.c();
        let r = (|| -> rusqlite::Result<()> {
            let tx = c.transaction()?;
            let ts = maintenant_ms();
            for (programme, bloc, empreinte, etat) in lignes {
                tx.execute(
                    "INSERT INTO etats_blocs (programme, bloc, empreinte, etat, ts) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT (programme, bloc) DO UPDATE SET empreinte = excluded.empreinte, etat = excluded.etat, ts = excluded.ts",
                    params![programme, bloc, empreinte, etat.to_string(), ts],
                )?;
            }
            tx.commit()
        })();
        if let Err(e) = r {
            tracing::warn!("états des blocs non enregistrés : {e}");
        }
    }

    /// États enregistrés des blocs d'un programme, pour cette empreinte seulement.
    pub fn etats_blocs(&self, programme: &str, empreinte: &str) -> Vec<(String, Value)> {
        let c = self.c();
        let Ok(mut st) = c.prepare("SELECT bloc, etat FROM etats_blocs WHERE programme = ?1 AND empreinte = ?2") else {
            return Vec::new();
        };
        st.query_map(params![programme, empreinte], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map(|l| l.filter_map(Result::ok).filter_map(|(b, e)| Some((b, serde_json::from_str(&e).ok()?))).collect())
            .unwrap_or_default()
    }

    /// Efface les états des blocs d'un programme (sauf ceux d'une empreinte donnée).
    pub fn effacer_etats_blocs(&self, programme: &str, sauf_empreinte: Option<&str>) {
        let r = match sauf_empreinte {
            Some(e) => self.c().execute("DELETE FROM etats_blocs WHERE programme = ?1 AND empreinte <> ?2", params![programme, e]),
            None => self.c().execute("DELETE FROM etats_blocs WHERE programme = ?1", params![programme]),
        };
        if let Err(e) = r {
            tracing::warn!("états des blocs de {programme} non effacés : {e}");
        }
    }

    /// Lignes résumées de `[debut, fin[` (ms Unix) pour les bilans, dans l'ordre : type du
    /// déclencheur, bloc d'un programme, écart (`sortie.ecart`, s'il est booléen), actions, erreur
    /// et note.
    pub fn lignes_bilan(&self, automatisme: Option<&str>, debut: i64, fin: i64) -> Vec<crate::bilan::Ligne> {
        let c = self.c();
        let sql = "SELECT ts, automatisme, json_extract(declencheur, '$.type'),
                          CASE json_type(sortie, '$.ecart') WHEN 'true' THEN 1 WHEN 'false' THEN 0 END,
                          actions, erreur, note, json_extract(declencheur, '$.bloc')
                   FROM executions WHERE (?1 IS NULL OR automatisme = ?1) AND ts >= ?2 AND ts < ?3 ORDER BY id";
        let Ok(mut st) = c.prepare(sql) else { return Vec::new() };
        let lignes = st.query_map(params![automatisme, debut, fin], |r| {
            let type_declencheur = r.get::<_, Option<String>>(2).ok().flatten();
            Ok(crate::bilan::Ligne {
                ts: r.get(0)?,
                automatisme: r.get(1)?,
                type_declencheur,
                bloc: r.get::<_, Option<String>>(7).ok().flatten(),
                ecart: r.get::<_, Option<i64>>(3)?.map(|e| e == 1),
                actions: r.get::<_, String>(4).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null),
                erreur: r.get(5)?,
                note: r.get(6)?,
            })
        });
        match lignes {
            Ok(l) => l.filter_map(Result::ok).collect(),
            Err(e) => {
                tracing::warn!("journal : bilan illisible : {e}");
                Vec::new()
            }
        }
    }

    pub fn purger(&self, jours: u32) {
        let limite = maintenant_ms() - i64::from(jours) * 86_400_000;
        if let Err(e) = self.c().execute("DELETE FROM executions WHERE ts < ?1", params![limite]) {
            tracing::warn!("purge du journal : {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_et_variables() {
        let j = Journal::ouvrir(Path::new(":memory:")).unwrap();
        assert_eq!(j.version("a", &json!({"x": 1}), "fichier").unwrap(), Some(1));
        assert_eq!(j.version("a", &json!({"x": 1}), "editeur").unwrap(), None);
        assert!(j.version("a", &json!({"x": 2}), "editeur").unwrap().is_some());
        assert_eq!(j.versions("a").len(), 2);
        assert_eq!(j.version_contenu("a", 1), Some(json!({"x": 1})));
        j.ecrire_variables("a", &json!({"n": 3}));
        assert_eq!(j.variables(), vec![("a".to_string(), json!({"n": 3}))]);
        j.ecrire_minuteries(&[("a".into(), "t".into(), 5)]);
        assert_eq!(j.minuteries(), vec![("a".to_string(), "t".to_string(), 5)]);
        j.execution("a", "observation", &json!({}), None, None, &json!([]), Some("n"), Some(3), None);
        assert_eq!(j.executions(Some("a"), (None, None), 10, false).len(), 1);
        let ts = j.executions(None, (None, None), 1, false)[0]["ts"].as_i64().unwrap();
        assert_eq!(j.executions(None, (Some(ts), Some(ts + 1)), 10, false).len(), 1);
        assert!(j.executions(None, (Some(ts + 1), None), 10, false).is_empty());
        assert!(j.executions(None, (None, Some(ts)), 10, false).is_empty());
    }

    #[test]
    fn etats_des_blocs() {
        let j = Journal::ouvrir(Path::new(":memory:")).unwrap();
        let l = |b: &str, emp: &str, v: Value| ("p".to_string(), b.to_string(), emp.to_string(), v);
        j.ecrire_etats_blocs(&[l("b1", "e1", json!({"genre": "bascule", "sortie": true})), l("b2", "e1", json!({"genre": "bande", "sortie": false}))]);
        j.ecrire_etats_blocs(&[l("b1", "e1", json!({"genre": "bascule", "sortie": false}))]);
        let mut e = j.etats_blocs("p", "e1");
        e.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(e, vec![("b1".to_string(), json!({"genre": "bascule", "sortie": false})), ("b2".to_string(), json!({"genre": "bande", "sortie": false}))]);
        assert!(j.etats_blocs("p", "e2").is_empty(), "autre version du programme");
        j.ecrire_etats_blocs(&[l("b3", "e2", json!({"genre": "bande", "sortie": true}))]);
        j.effacer_etats_blocs("p", Some("e2"));
        assert!(j.etats_blocs("p", "e1").is_empty());
        assert_eq!(j.etats_blocs("p", "e2").len(), 1);
        j.effacer_etats_blocs("p", None);
        assert!(j.etats_blocs("p", "e2").is_empty());
    }

    #[test]
    fn lignes_du_bilan() {
        let j = Journal::ouvrir(Path::new(":memory:")).unwrap();
        let avant = maintenant_ms();
        j.execution("ce", "actif", &json!({"type": "table"}), None, Some(&json!({"ecart": true, "note": "x"})), &json!([]), None, None, None);
        j.execution("ce", "actif", &json!({"type": "decision"}), None, Some(&json!({"valeur": "TURBO"})), &json!([]), Some("décision"), None, None);
        j.execution("l", "observation", &json!({"type": "etat"}), None, None, &json!([{"action": "on", "decision": "observation"}]), None, None, Some("e"));
        let l = j.lignes_bilan(None, avant, maintenant_ms() + 1);
        assert_eq!(l.len(), 3);
        assert_eq!((l[0].type_declencheur.as_deref(), l[0].ecart), (Some("table"), Some(true)));
        assert_eq!((l[1].type_declencheur.as_deref(), l[1].ecart, l[1].note.as_deref()), (Some("decision"), None, Some("décision")));
        assert_eq!((l[2].automatisme.as_str(), l[2].erreur.as_deref()), ("l", Some("e")));
        assert_eq!(l[2].actions[0]["decision"], "observation");
        assert_eq!(j.lignes_bilan(Some("l"), avant, maintenant_ms() + 1).len(), 1);
        assert!(j.lignes_bilan(None, maintenant_ms() + 1, maintenant_ms() + 2).is_empty());
    }
}
