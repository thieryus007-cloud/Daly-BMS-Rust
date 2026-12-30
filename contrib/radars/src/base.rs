//! Base SQLite : la liste des radars et le temps passé par endroit. Une connexion, dans un fil à part.

use std::path::Path;
use std::sync::mpsc;

use anyhow::{Context, Result};
use rusqlite::Connection;
use tokio::sync::oneshot;

type Travail = Box<dyn FnOnce(&mut Connection) + Send>;

/// Migrations en avant seulement : l'ancien binaire lit la nouvelle base.
const MIGRATIONS: &[&str] = &["
CREATE TABLE radar(
  id TEXT PRIMARY KEY, modele TEXT NOT NULL, adresse TEXT NOT NULL UNIQUE, nom TEXT NOT NULL,
  absence_s INTEGER NOT NULL, quarts INTEGER NOT NULL, piece TEXT, cree_ts INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE passage(
  radar TEXT NOT NULL, heure INTEGER NOT NULL, x INTEGER NOT NULL, y INTEGER NOT NULL, secondes INTEGER NOT NULL,
  PRIMARY KEY (radar, heure, x, y)) WITHOUT ROWID;
"];

#[derive(Clone)]
pub struct Base(mpsc::Sender<Travail>);

impl Base {
    pub fn ouvrir(chemin: &Path) -> Result<Self> {
        Self::avec(Connection::open(chemin).with_context(|| format!("base {}", chemin.display()))?)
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
