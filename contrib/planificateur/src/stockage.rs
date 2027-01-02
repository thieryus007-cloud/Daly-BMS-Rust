//! SQLite du planificateur : quarts d'heure réels (au-delà des 7 jours de daly-bms-server),
//! météo, prévision de la veille (note du lendemain), qualité, comptes rendus d'ombre, état.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::modele::Bande;
use crate::sources::{PasMeteo, Rayonnement};

pub struct Stockage {
    c: Connection,
}

/// Note d'un jour pour une série : prévision de la veille contre réel.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Qualite {
    pub jour: String,
    pub serie: String,
    /// Erreur absolue moyenne (W) sur les quarts d'heure notés.
    pub mae_w: f64,
    /// Biais moyen, prévu − réel (W).
    pub biais_w: f64,
    pub quarts: usize,
    pub prevue_kwh: f64,
    pub reelle_kwh: f64,
}

impl Stockage {
    pub fn ouvrir(chemin: &Path) -> anyhow::Result<Self> {
        if let Some(d) = chemin.parent() {
            if !d.as_os_str().is_empty() {
                std::fs::create_dir_all(d)?;
            }
        }
        let c = Connection::open(chemin)?;
        Self::preparer(c)
    }

    #[cfg(test)]
    pub fn memoire() -> anyhow::Result<Self> {
        Self::preparer(Connection::open_in_memory()?)
    }

    fn preparer(c: Connection) -> anyhow::Result<Self> {
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS reel (serie TEXT NOT NULL, ts INTEGER NOT NULL, valeur REAL NOT NULL, PRIMARY KEY (serie, ts)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS meteo (ts INTEGER PRIMARY KEY, ghi REAL, dni REAL, dhi REAL, t2m REAL, vent REAL, maj INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS annee (ts INTEGER PRIMARY KEY, ghi REAL, dni REAL, dhi REAL, t2m REAL, vent REAL);
             CREATE TABLE IF NOT EXISTS observe (ts INTEGER PRIMARY KEY, ghi REAL NOT NULL, dni REAL NOT NULL, dhi REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS veille (jour TEXT NOT NULL, serie TEXT NOT NULL, ts INTEGER NOT NULL, p10 REAL, p50 REAL, p90 REAL, PRIMARY KEY (jour, serie, ts)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS qualite (jour TEXT NOT NULL, serie TEXT NOT NULL, mae_w REAL, biais_w REAL, quarts INTEGER, prevue_kwh REAL, reelle_kwh REAL, PRIMARY KEY (jour, serie)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS jour (serie TEXT NOT NULL, jour TEXT NOT NULL, valeur REAL NOT NULL, PRIMARY KEY (serie, jour)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS ombre (jour TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS etat (cle TEXT PRIMARY KEY, valeur TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS seuils (ts INTEGER PRIMARY KEY, soc_min_pct REAL NOT NULL, irradiance_min_wm2 REAL NOT NULL, source TEXT NOT NULL);",
        )?;
        Ok(Self { c })
    }

    pub fn ecrire_reels(&mut self, serie: &str, v: &BTreeMap<i64, f64>) -> anyhow::Result<()> {
        let t = self.c.transaction()?;
        {
            let mut st = t.prepare_cached("INSERT OR REPLACE INTO reel (serie, ts, valeur) VALUES (?1, ?2, ?3)")?;
            for (ts, x) in v {
                st.execute(params![serie, ts, x])?;
            }
        }
        t.commit()?;
        Ok(())
    }

    /// Quarts d'heure réels d'une série, fins de quart dans ]debut, fin].
    pub fn reels(&self, serie: &str, debut: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, f64>> {
        let mut st = self.c.prepare_cached("SELECT ts, valeur FROM reel WHERE serie = ?1 AND ts > ?2 AND ts <= ?3 ORDER BY ts")?;
        let r = st.query_map(params![serie, debut, fin], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(r)
    }

    /// Une valeur par jour (`derives.rs`), gardée sans limite : une cinquantaine de nombres par jour.
    pub fn ecrire_jours(&mut self, serie: &str, v: &BTreeMap<NaiveDate, f64>) -> anyhow::Result<()> {
        let t = self.c.transaction()?;
        for (j, x) in v.iter().filter(|(_, x)| x.is_finite()) {
            t.prepare_cached("INSERT OR REPLACE INTO jour (serie, jour, valeur) VALUES (?1, ?2, ?3)")?.execute(params![serie, j.to_string(), x])?;
        }
        t.commit()?;
        Ok(())
    }

    pub fn jours(&self, serie: &str) -> anyhow::Result<BTreeMap<NaiveDate, f64>> {
        let mut st = self.c.prepare_cached("SELECT jour, valeur FROM jour WHERE serie = ?1")?;
        let r = st.query_map([serie], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(r.into_iter().filter_map(|(j, x)| Some((j.parse().ok()?, x))).collect())
    }

    pub fn dernier_reel(&self, serie: &str) -> anyhow::Result<Option<i64>> {
        Ok(self.c.query_row("SELECT MAX(ts) FROM reel WHERE serie = ?1", [serie], |r| r.get(0)).optional()?.flatten())
    }

    pub fn premier_reel(&self) -> anyhow::Result<Option<i64>> {
        Ok(self.c.query_row("SELECT MIN(ts) FROM reel", [], |r| r.get(0)).optional()?.flatten())
    }

    pub fn ecrire_meteo(&mut self, m: &[PasMeteo], maj: i64) -> anyhow::Result<()> {
        let t = self.c.transaction()?;
        {
            let mut st = t.prepare_cached("INSERT OR REPLACE INTO meteo (ts, ghi, dni, dhi, t2m, vent, maj) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
            for p in m {
                st.execute(params![p.ts, p.ghi, p.dni, p.dhi, p.t2m, p.vent, maj])?;
            }
        }
        t.commit()?;
        Ok(())
    }

    /// Météo des douze derniers mois, remplacée d'un bloc.
    pub fn ecrire_annee(&mut self, m: &[PasMeteo]) -> anyhow::Result<()> {
        let t = self.c.transaction()?;
        t.execute("DELETE FROM annee", [])?;
        {
            let mut st = t.prepare_cached("INSERT OR REPLACE INTO annee (ts, ghi, dni, dhi, t2m, vent) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
            for p in m {
                st.execute(params![p.ts, p.ghi, p.dni, p.dhi, p.t2m, p.vent])?;
            }
        }
        t.commit()?;
        Ok(())
    }

    pub fn annee(&self) -> anyhow::Result<Vec<PasMeteo>> {
        let mut st = self.c.prepare_cached("SELECT ts, ghi, dni, dhi, t2m, vent FROM annee ORDER BY ts")?;
        let r = st
            .query_map([], |r| Ok(PasMeteo { ts: r.get(0)?, ghi: r.get(1)?, dni: r.get(2)?, dhi: r.get(3)?, t2m: r.get(4)?, vent: r.get(5)? }))?
            .collect::<Result<_, _>>()?;
        Ok(r)
    }

    pub fn meteo(&self, debut: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, PasMeteo>> {
        let mut st = self.c.prepare_cached("SELECT ts, ghi, dni, dhi, t2m, vent FROM meteo WHERE ts > ?1 AND ts <= ?2 ORDER BY ts")?;
        let r = st
            .query_map(params![debut, fin], |r| {
                Ok((r.get(0)?, PasMeteo { ts: r.get(0)?, ghi: r.get(1)?, dni: r.get(2)?, dhi: r.get(3)?, t2m: r.get(4)?, vent: r.get(5)? }))
            })?
            .collect::<Result<_, _>>()?;
        Ok(r)
    }

    pub fn ecrire_observe(&mut self, r: &[Rayonnement]) -> anyhow::Result<()> {
        let t = self.c.transaction()?;
        {
            let mut st = t.prepare_cached("INSERT OR REPLACE INTO observe (ts, ghi, dni, dhi) VALUES (?1, ?2, ?3, ?4)")?;
            for p in r {
                st.execute(params![p.ts, p.ghi, p.dni, p.dhi])?;
            }
        }
        t.commit()?;
        Ok(())
    }

    /// Dernier quart d'heure vu par satellite.
    pub fn dernier_observe(&self) -> anyhow::Result<Option<i64>> {
        Ok(self.c.query_row("SELECT MAX(ts) FROM observe", [], |r| r.get(0)).optional()?.flatten())
    }

    /// Météo de ]debut, fin] telle qu'elle a été : rayonnement du satellite là où il est connu,
    /// celui des modèles ailleurs.
    pub fn meteo_observee(&self, debut: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, PasMeteo>> {
        let mut m = self.meteo(debut, fin)?;
        let mut st = self.c.prepare_cached("SELECT ts, ghi, dni, dhi FROM observe WHERE ts > ?1 AND ts <= ?2")?;
        let vus = st.query_map(params![debut, fin], |r| Ok(Rayonnement { ts: r.get(0)?, ghi: r.get(1)?, dni: r.get(2)?, dhi: r.get(3)? }))?;
        for r in vus {
            let r = r?;
            if let Some(p) = m.get_mut(&r.ts) {
                (p.ghi, p.dni, p.dhi) = (r.ghi, r.dni, r.dhi);
            }
        }
        Ok(m)
    }

    /// Archive la prévision d'un jour (une seule fois : la première archivée est gardée).
    pub fn archiver_veille(&mut self, jour: &str, serie: &str, v: &[(i64, Bande)]) -> anyhow::Result<()> {
        let t = self.c.transaction()?;
        {
            let mut st = t.prepare_cached("INSERT OR IGNORE INTO veille (jour, serie, ts, p10, p50, p90) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
            for (ts, b) in v {
                st.execute(params![jour, serie, ts, b.p10, b.p50, b.p90])?;
            }
        }
        t.commit()?;
        Ok(())
    }

    pub fn a_veille(&self, jour: &str) -> anyhow::Result<bool> {
        Ok(self.c.query_row("SELECT EXISTS (SELECT 1 FROM veille WHERE jour = ?1)", [jour], |r| r.get(0))?)
    }

    pub fn veille(&self, serie: &str, debut: i64, fin: i64) -> anyhow::Result<BTreeMap<i64, Bande>> {
        let mut st = self.c.prepare_cached("SELECT ts, p10, p50, p90 FROM veille WHERE serie = ?1 AND ts > ?2 AND ts <= ?3 ORDER BY ts")?;
        let r = st
            .query_map(params![serie, debut, fin], |r| Ok((r.get(0)?, Bande { p10: r.get(1)?, p50: r.get(2)?, p90: r.get(3)? })))?
            .collect::<Result<_, _>>()?;
        Ok(r)
    }

    pub fn jours_veille(&self) -> anyhow::Result<usize> {
        Ok(self.c.query_row("SELECT COUNT(DISTINCT jour) FROM veille", [], |r| r.get::<_, i64>(0))? as usize)
    }

    pub fn ecrire_qualite(&mut self, q: &[Qualite]) -> anyhow::Result<()> {
        let t = self.c.transaction()?;
        {
            let mut st = t.prepare_cached(
                "INSERT OR REPLACE INTO qualite (jour, serie, mae_w, biais_w, quarts, prevue_kwh, reelle_kwh) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for x in q {
                st.execute(params![x.jour, x.serie, x.mae_w, x.biais_w, x.quarts as i64, x.prevue_kwh, x.reelle_kwh])?;
            }
        }
        t.commit()?;
        Ok(())
    }

    /// Notes des `jours` derniers jours notés, plus récents d'abord.
    pub fn qualite(&self, jours: usize) -> anyhow::Result<Vec<Qualite>> {
        let mut st = self.c.prepare_cached(
            "SELECT jour, serie, mae_w, biais_w, quarts, prevue_kwh, reelle_kwh FROM qualite
             WHERE jour IN (SELECT DISTINCT jour FROM qualite ORDER BY jour DESC LIMIT ?1) ORDER BY jour DESC, serie",
        )?;
        let r = st
            .query_map([jours as i64], |r| {
                Ok(Qualite {
                    jour: r.get(0)?,
                    serie: r.get(1)?,
                    mae_w: r.get(2)?,
                    biais_w: r.get(3)?,
                    quarts: r.get::<_, i64>(4)? as usize,
                    prevue_kwh: r.get(5)?,
                    reelle_kwh: r.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(r)
    }

    pub fn ecrire_ombre(&mut self, jour: &str, json: &serde_json::Value) -> anyhow::Result<()> {
        self.c.execute("INSERT OR REPLACE INTO ombre (jour, json) VALUES (?1, ?2)", params![jour, json.to_string()])?;
        Ok(())
    }

    pub fn ombres(&self, jours: usize) -> anyhow::Result<Vec<serde_json::Value>> {
        let mut st = self.c.prepare_cached("SELECT json FROM ombre ORDER BY jour DESC LIMIT ?1")?;
        let r = st
            .query_map([jours as i64], |r| r.get::<_, String>(0))?
            .filter_map(|x| x.ok().and_then(|s| serde_json::from_str(&s).ok()))
            .collect();
        Ok(r)
    }

    pub fn etat(&self, cle: &str) -> anyhow::Result<Option<String>> {
        Ok(self.c.query_row("SELECT valeur FROM etat WHERE cle = ?1", [cle], |r| r.get(0)).optional()?)
    }

    pub fn ecrire_etat(&mut self, cle: &str, valeur: &str) -> anyhow::Result<()> {
        self.c.execute("INSERT OR REPLACE INTO etat (cle, valeur) VALUES (?1, ?2)", params![cle, valeur])?;
        Ok(())
    }

    /// Seuils de la règle du chauffe-eau en service depuis `ts` : une ligne seulement s'ils
    /// changent (vrai si écrite). Jamais purgés : une ligne par changement.
    pub fn ecrire_seuils(&mut self, ts: i64, soc_min_pct: f64, irradiance_min_wm2: f64, source: &str) -> anyhow::Result<bool> {
        let dernier: Option<(f64, f64)> = self
            .c
            .query_row("SELECT soc_min_pct, irradiance_min_wm2 FROM seuils ORDER BY ts DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if dernier == Some((soc_min_pct, irradiance_min_wm2)) {
            return Ok(false);
        }
        self.c.execute(
            "INSERT OR REPLACE INTO seuils (ts, soc_min_pct, irradiance_min_wm2, source) VALUES (?1, ?2, ?3, ?4)",
            params![ts, soc_min_pct, irradiance_min_wm2, source],
        )?;
        Ok(true)
    }

    /// Seuils en vigueur sur ]debut, fin] : `(depuis_ts, soc_min_pct, irradiance_min_wm2)`, le
    /// dernier d'avant `debut` compris, par heure croissante.
    pub fn seuils(&self, debut: i64, fin: i64) -> anyhow::Result<Vec<(i64, f64, f64)>> {
        let mut st = self.c.prepare_cached(
            "SELECT ts, soc_min_pct, irradiance_min_wm2 FROM seuils
             WHERE ts >= COALESCE((SELECT MAX(ts) FROM seuils WHERE ts <= ?1), ?1) AND ts <= ?2 ORDER BY ts",
        )?;
        let r = st.query_map(params![debut, fin], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(r)
    }

    /// Supprime ce qui est plus ancien que `avant` (secondes) ; jours au format AAAA-MM-JJ.
    pub fn purger(&mut self, avant: i64, jour_avant: &str) -> anyhow::Result<usize> {
        let mut n = self.c.execute("DELETE FROM reel WHERE ts <= ?1", [avant])?;
        n += self.c.execute("DELETE FROM meteo WHERE ts <= ?1", [avant])?;
        n += self.c.execute("DELETE FROM observe WHERE ts <= ?1", [avant])?;
        n += self.c.execute("DELETE FROM veille WHERE jour < ?1", [jour_avant])?;
        n += self.c.execute("DELETE FROM etat WHERE cle LIKE 'plan_veille:%' AND cle < ?1", [format!("plan_veille:{jour_avant}")])?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour() {
        let mut s = Stockage::memoire().unwrap();
        let v: BTreeMap<i64, f64> = [(900, 1.0), (1800, 2.0), (2700, 3.0)].into();
        s.ecrire_reels("pv:a", &v).unwrap();
        assert_eq!(s.reels("pv:a", 900, 2700).unwrap().len(), 2);
        assert_eq!(s.dernier_reel("pv:a").unwrap(), Some(2700));
        assert_eq!(s.dernier_reel("pv:b").unwrap(), None);
        let b = Bande { p10: 1.0, p50: 2.0, p90: 3.0 };
        s.archiver_veille("2026-12-25", "pv", &[(900, b)]).unwrap();
        s.archiver_veille("2026-12-25", "pv", &[(900, Bande::default())]).unwrap();
        assert_eq!(s.veille("pv", 0, 900).unwrap()[&900], b, "la première archive est gardée");
        assert!(s.a_veille("2026-12-25").unwrap() && !s.a_veille("2026-12-26").unwrap());
        let q = Qualite { jour: "2026-12-25".into(), serie: "pv".into(), mae_w: 10.0, biais_w: -2.0, quarts: 30, prevue_kwh: 5.0, reelle_kwh: 5.5 };
        s.ecrire_qualite(std::slice::from_ref(&q)).unwrap();
        assert_eq!(s.qualite(14).unwrap(), vec![q]);
        s.ecrire_etat("plan_veille:2026-12-01", "{}").unwrap();
        s.ecrire_etat("modeles", "[]").unwrap();
        assert!(s.purger(900, "2026-12-25").unwrap() >= 2);
        assert!(s.etat("plan_veille:2026-12-01").unwrap().is_none() && s.etat("modeles").unwrap().is_some());
        assert_eq!(s.reels("pv:a", 0, 9999).unwrap().len(), 2);
        let j = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        s.ecrire_jours("froid:8", &[(j(1), 0.36), (j(2), f64::NAN)].into()).unwrap();
        s.ecrire_jours("froid:8", &[(j(1), 0.37)].into()).unwrap();
        assert_eq!(s.jours("froid:8").unwrap(), [(j(1), 0.37)].into());
    }

    #[test]
    fn rayonnement_du_satellite_prefere() {
        let mut s = Stockage::memoire().unwrap();
        let p = |ts| PasMeteo { ts, ghi: 100.0, dni: 10.0, dhi: 90.0, t2m: 7.0, vent: 2.0 };
        s.ecrire_meteo(&[p(900), p(1800)], 0).unwrap();
        assert_eq!(s.dernier_observe().unwrap(), None);
        s.ecrire_observe(&[Rayonnement { ts: 900, ghi: 300.0, dni: 200.0, dhi: 80.0 }, Rayonnement { ts: 2700, ghi: 1.0, dni: 0.0, dhi: 1.0 }]).unwrap();
        let m = s.meteo_observee(0, 9999).unwrap();
        assert_eq!(m.len(), 2, "sans température, un quart d'heure vu par satellite ne sert pas");
        assert_eq!(m[&900], PasMeteo { ghi: 300.0, dni: 200.0, dhi: 80.0, ..p(900) });
        assert_eq!(m[&1800], p(1800));
        assert_eq!(s.meteo(0, 9999).unwrap()[&900], p(900), "la prévision reste intacte");
        assert_eq!(s.dernier_observe().unwrap(), Some(2700));
        s.purger(900, "2026-01-01").unwrap();
        assert_eq!(s.meteo_observee(0, 9999).unwrap().len(), 1);
    }

    #[test]
    fn seuils_dates() {
        let mut s = Stockage::memoire().unwrap();
        assert!(s.seuils(0, 9999).unwrap().is_empty());
        assert!(s.ecrire_seuils(100, 90.0, 200.0, "configuration").unwrap());
        assert!(!s.ecrire_seuils(200, 90.0, 200.0, "home-rules").unwrap(), "mêmes valeurs : pas de ligne");
        assert!(s.ecrire_seuils(5000, 95.0, 200.0, "home-rules").unwrap());
        assert!(s.ecrire_seuils(20_000, 95.0, 250.0, "home-rules").unwrap());
        // ]1000, 10000] : celui en vigueur au début (100), puis le changement de 5000.
        assert_eq!(s.seuils(1000, 10_000).unwrap(), vec![(100, 90.0, 200.0), (5000, 95.0, 200.0)]);
        assert_eq!(s.seuils(5000, 6000).unwrap(), vec![(5000, 95.0, 200.0)]);
        assert_eq!(s.seuils(0, 50).unwrap(), vec![]);
        assert!(s.purger(30_000, "2027-01-01").is_ok());
        assert_eq!(s.seuils(25_000, 30_000).unwrap(), vec![(20_000, 95.0, 250.0)], "jamais purgés");
    }
}
