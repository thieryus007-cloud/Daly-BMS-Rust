//! Journal SQLite des événements (WAL) et mémoire de déduplication de l'adaptateur.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use socle::evenement::{Evenement, TypeEvenement};

pub struct Stockage {
    conn: Connection,
}

/// Volume du journal : nombre d'événements, bornes (ms Unix), compte par type.
#[derive(Debug, serde::Serialize)]
pub struct EtatJournal {
    pub evenements: i64,
    pub plus_ancien: Option<i64>,
    pub plus_recent: Option<i64>,
    pub par_type: BTreeMap<String, i64>,
}

/// Filtre de lecture des événements.
#[derive(Debug, Default, Clone)]
pub struct Filtre {
    pub appareil: Option<String>,
    pub debut: Option<i64>,
    pub fin: Option<i64>,
    pub types: Vec<TypeEvenement>,
    pub sources: Vec<String>,
    pub limite: u32,
}

fn nom<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

impl Stockage {
    pub fn ouvrir(chemin: &Path) -> anyhow::Result<Self> {
        Self::avec(Connection::open(chemin)?)
    }

    #[cfg(test)]
    pub fn en_memoire() -> anyhow::Result<Self> {
        Self::avec(Connection::open_in_memory()?)
    }

    fn avec(conn: Connection) -> anyhow::Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS evenements (
                 source TEXT NOT NULL,
                 id TEXT NOT NULL,
                 ts INTEGER NOT NULL,
                 type TEXT NOT NULL,
                 appareil TEXT,
                 trace_id TEXT,
                 json TEXT NOT NULL,
                 PRIMARY KEY (source, id));
             CREATE INDEX IF NOT EXISTS evenements_ts ON evenements(ts);
             CREATE INDEX IF NOT EXISTS evenements_appareil_ts ON evenements(appareil, ts);
             CREATE INDEX IF NOT EXISTS evenements_trace ON evenements(trace_id);
             CREATE TABLE IF NOT EXISTS memoire (cle TEXT PRIMARY KEY, valeur TEXT NOT NULL);",
        )?;
        Ok(Self { conn })
    }

    /// Enregistre les événements ; un doublon (même source, même identifiant) est ignoré.
    pub fn ecrire(&mut self, evenements: &[Evenement]) -> anyhow::Result<usize> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        {
            let mut st = tx.prepare_cached(
                "INSERT OR IGNORE INTO evenements (source, id, ts, type, appareil, trace_id, json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for e in evenements {
                n += st.execute(params![
                    nom(&e.source),
                    e.id,
                    e.ts,
                    nom(&e.type_evenement),
                    e.appareil,
                    e.trace.as_ref().map(|t| t.id.as_str()),
                    serde_json::to_string(e)?,
                ])?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    pub fn memoire(&self) -> anyhow::Result<BTreeMap<String, String>> {
        let mut st = self.conn.prepare("SELECT cle, valeur FROM memoire")?;
        let lignes = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }

    pub fn memoriser(&mut self, entrees: &[(String, String)]) -> anyhow::Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare_cached("INSERT OR REPLACE INTO memoire (cle, valeur) VALUES (?1, ?2)")?;
            for (c, v) in entrees {
                st.execute(params![c, v])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Événements du filtre, du plus récent au plus ancien.
    pub fn lire(&self, f: &Filtre) -> anyhow::Result<Vec<Evenement>> {
        let mut sql = String::from("SELECT json FROM evenements WHERE 1=1");
        let mut p: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(a) = &f.appareil {
            sql.push_str(" AND appareil = ?");
            p.push(a.clone().into());
        }
        if let Some(d) = f.debut {
            sql.push_str(" AND ts >= ?");
            p.push(d.into());
        }
        if let Some(fin) = f.fin {
            sql.push_str(" AND ts < ?");
            p.push(fin.into());
        }
        if !f.types.is_empty() {
            sql.push_str(&format!(" AND type IN ({})", vec!["?"; f.types.len()].join(",")));
            p.extend(f.types.iter().map(|t| nom(t).into()));
        }
        if !f.sources.is_empty() {
            sql.push_str(&format!(" AND source IN ({})", vec!["?"; f.sources.len()].join(",")));
            p.extend(f.sources.iter().map(|s| s.clone().into()));
        }
        sql.push_str(" ORDER BY ts DESC, rowid DESC LIMIT ?");
        p.push(i64::from(f.limite.clamp(1, 5000)).into());
        let mut st = self.conn.prepare(&sql)?;
        let lignes = st.query_map(params_from_iter(p), |r| r.get::<_, String>(0))?;
        let mut sortie = Vec::new();
        for l in lignes {
            sortie.push(serde_json::from_str(&l?)?);
        }
        Ok(sortie)
    }

    /// Tous les événements des traces données.
    pub fn par_traces(&self, ids: &[String]) -> anyhow::Result<Vec<Evenement>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT json FROM evenements WHERE trace_id IN ({}) ORDER BY ts",
            vec!["?"; ids.len()].join(",")
        );
        let mut st = self.conn.prepare(&sql)?;
        let lignes = st.query_map(params_from_iter(ids.iter()), |r| r.get::<_, String>(0))?;
        let mut sortie = Vec::new();
        for l in lignes {
            sortie.push(serde_json::from_str(&l?)?);
        }
        Ok(sortie)
    }

    /// Identifiants des traces d'un appareil dans `[debut, fin[`.
    pub fn traces_de(&self, appareil: &str, debut: i64, fin: i64) -> anyhow::Result<Vec<String>> {
        let mut st = self.conn.prepare(
            "SELECT DISTINCT trace_id FROM evenements
             WHERE appareil = ?1 AND ts >= ?2 AND ts < ?3 AND trace_id IS NOT NULL",
        )?;
        let lignes = st.query_map(params![appareil, debut, fin], |r| r.get(0))?;
        Ok(lignes.collect::<Result<_, _>>()?)
    }

    /// Dernier événement d'un appareil à `instant` au plus tard, par type et éventuellement source.
    pub fn dernier(&self, appareil: &str, instant: i64, t: TypeEvenement, source: Option<&str>) -> anyhow::Result<Option<Evenement>> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT json FROM evenements
                 WHERE appareil = ?1 AND ts <= ?2 AND type = ?3 AND (?4 IS NULL OR source = ?4)
                 ORDER BY ts DESC, rowid DESC LIMIT 1",
                params![appareil, instant, nom(&t), source],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match json {
            Some(j) => Some(serde_json::from_str(&j)?),
            None => None,
        })
    }

    /// Supprime les événements plus anciens que `avant` (ms Unix).
    pub fn purger(&mut self, avant: i64) -> anyhow::Result<usize> {
        Ok(self.conn.execute("DELETE FROM evenements WHERE ts < ?1", params![avant])?)
    }

    /// Volume du journal.
    pub fn etat(&self) -> anyhow::Result<EtatJournal> {
        let (evenements, plus_ancien, plus_recent) =
            self.conn.query_row("SELECT COUNT(*), MIN(ts), MAX(ts) FROM evenements", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        let mut st = self.conn.prepare("SELECT type, COUNT(*) FROM evenements GROUP BY type")?;
        let par_type = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(EtatJournal { evenements, plus_ancien, plus_recent, par_type })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use socle::evenement::{Etape, RefTrace, Severite, SCHEMA};
    use socle::Service;

    fn ev(id: &str, ts: i64, t: TypeEvenement, trace: Option<&str>) -> Evenement {
        Evenement {
            schema: SCHEMA.into(),
            id: id.into(),
            ts,
            source: Service::Collecteur,
            type_evenement: t,
            severite: Severite::Info,
            appareil: Some("toshiba:Shorai-32".into()),
            point: None,
            message: "essai".into(),
            trace: trace.map(|id| RefTrace { id: id.into(), etape: Etape::Commande }),
            alarme: None,
            changement: None,
            donnees: None,
        }
    }

    #[test]
    fn ecriture_lecture_traces_purge() {
        let mut s = Stockage::en_memoire().unwrap();
        let evts = vec![
            ev("a", 1000, TypeEvenement::Note, None),
            ev("b", 2000, TypeEvenement::Commande, Some("trace-1")),
            ev("c", 2500, TypeEvenement::Relecture, Some("trace-1")),
        ];
        assert_eq!(s.ecrire(&evts).unwrap(), 3);
        assert_eq!(s.ecrire(&evts[..1]).unwrap(), 0, "doublon ignoré");
        let f = Filtre { appareil: Some("toshiba:Shorai-32".into()), limite: 10, ..Default::default() };
        let lus = s.lire(&f).unwrap();
        assert_eq!(lus.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["c", "b", "a"]);
        assert_eq!(lus[1], evts[1]);
        let f = Filtre { types: vec![TypeEvenement::Note], debut: Some(500), fin: Some(1500), limite: 10, ..Default::default() };
        assert_eq!(s.lire(&f).unwrap().len(), 1);
        assert_eq!(s.traces_de("toshiba:Shorai-32", 0, 3000).unwrap(), ["trace-1"]);
        assert_eq!(s.par_traces(&["trace-1".into()]).unwrap().len(), 2);
        assert_eq!(s.dernier("toshiba:Shorai-32", 2200, TypeEvenement::Commande, None).unwrap().unwrap().id, "b");
        assert!(s.dernier("toshiba:Shorai-32", 2200, TypeEvenement::Commande, Some("energy-manager")).unwrap().is_none());
        assert_eq!(s.purger(1500).unwrap(), 1);
        assert_eq!(s.etat().unwrap().evenements, 2);
        s.memoriser(&[("k".into(), "v".into())]).unwrap();
        assert_eq!(s.memoire().unwrap()["k"], "v");
    }
}
