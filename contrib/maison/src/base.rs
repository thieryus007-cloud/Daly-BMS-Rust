//! Base SQLite du service : une connexion, dans un fil à part. Schéma : docs/dashboards/01-architecture.md § 17.

use std::path::Path;
use std::sync::mpsc;

use anyhow::{Context, Result};
use rusqlite::Connection;
use tokio::sync::oneshot;

type Travail = Box<dyn FnOnce(&mut Connection) + Send>;

/// Migrations en avant seulement : l'ancien binaire lit la nouvelle base.
const MIGRATIONS: &[&str] = &["
CREATE TABLE energie_jour(
  jour TEXT NOT NULL, cle TEXT NOT NULL, valeur REAL, calcule_ts INTEGER NOT NULL,
  PRIMARY KEY (jour, cle)) WITHOUT ROWID;
CREATE TABLE preference(
  cle TEXT PRIMARY KEY, valeur TEXT NOT NULL, version INTEGER NOT NULL, maj_ts INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE commande(
  id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, objet TEXT NOT NULL, cle TEXT NOT NULL, valeur TEXT NOT NULL,
  par TEXT NOT NULL, etat TEXT NOT NULL, message TEXT, delai_ms INTEGER);
CREATE INDEX commande_ts ON commande(ts);
", "
CREATE TABLE abonnement(
  id TEXT PRIMARY KEY, point TEXT NOT NULL, p256dh TEXT NOT NULL, auth TEXT NOT NULL, nom TEXT NOT NULL,
  cree_ts INTEGER NOT NULL, recu_ts INTEGER) WITHOUT ROWID;
CREATE TABLE annonce(
  cle TEXT PRIMARY KEY, depuis INTEGER NOT NULL, ts INTEGER NOT NULL) WITHOUT ROWID;
"];

#[derive(Clone)]
pub struct Base(mpsc::Sender<Travail>);

impl Base {
    pub fn ouvrir(chemin: &Path) -> Result<Self> {
        let c = Connection::open(chemin).with_context(|| format!("base {}", chemin.display()))?;
        Self::avec(c)
    }

    #[cfg(test)]
    pub fn memoire() -> Self {
        Self::avec(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn avec(mut c: Connection) -> Result<Self> {
        c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 3000;")?;
        let version: usize = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, m) in MIGRATIONS.iter().enumerate().skip(version) {
            let t = c.transaction()?;
            t.execute_batch(m)?;
            t.pragma_update(None, "user_version", i + 1)?;
            t.commit()?;
        }
        let (tx, rx) = mpsc::channel::<Travail>();
        std::thread::Builder::new().name("base".into()).spawn(move || rx.into_iter().for_each(|f| f(&mut c)))?;
        Ok(Self(tx))
    }

    pub async fn faire<R: Send + 'static>(&self, f: impl FnOnce(&mut Connection) -> rusqlite::Result<R> + Send + 'static) -> Result<R> {
        let (tx, rx) = oneshot::channel();
        self.0.send(Box::new(move |c| drop(tx.send(f(c))))).ok().context("base fermée")?;
        Ok(rx.await.context("base fermée")??)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn schema_et_reouverture() {
        let f = std::env::temp_dir().join(format!("maison-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&f);
        for tour in 0..2 {
            let b = Base::ouvrir(&f).unwrap();
            let n: i64 = b.faire(|c| c.query_row("SELECT count(*) FROM energie_jour", [], |r| r.get(0))).await.unwrap();
            assert_eq!(n, tour);
            b.faire(|c| c.execute("INSERT INTO energie_jour VALUES('2026-12-26','pv_kwh',NULL,1)", []).or(Ok(0))).await.unwrap();
        }
        let _ = std::fs::remove_file(&f);
    }
}
