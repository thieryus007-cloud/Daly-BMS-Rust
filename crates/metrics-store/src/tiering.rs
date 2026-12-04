//! Tiering — compaction `raw → hourly → daily`. Plan §9.1.
//!
//! Trois opérations :
//! - [`compact_raw_to_hourly`] : groupe les points raw < cutoff par bucket
//!   horaire, écrit dans `TABLE_HOURLY`, supprime les raws compactés.
//! - [`compact_hourly_to_daily`] : agrège les `AggBucket` horaires < cutoff
//!   par bucket journalier dans `TABLE_DAILY`, supprime les hourlies
//!   compactés.
//! - [`spawn_maintenance`] : tâche tokio qui exécute périodiquement les deux
//!   compactions selon la `TierPolicy`.
//!
//! Une passe = une lecture (balayage de la table source, qui mémorise pour chaque
//! bucket la liste exacte des clés lues), puis des **lots atomiques** : chaque
//! transaction d'écriture fusionne quelques buckets dans la table cible ET supprime
//! leurs clés source. Un bucket n'est donc jamais écrit sans que ses points soient
//! purgés dans la même transaction (ni l'inverse) : arrêt, SIGKILL ou coupure entre
//! deux lots laissent une base cohérente, et la passe suivante reprend les points
//! restants sans jamais les compter deux fois (fusion R4).
//!
//! Arrêt du service : la lecture vérifie le drapeau d'arrêt toutes les
//! `STOP_CHECK_EVERY` entrées, l'écriture avant chaque lot. Avant, l'écriture puis
//! une purge séparée (nouveau balayage complet + ~100 commits sur la base de 12 Go)
//! allaient au bout : le runtime tokio attendait cette tâche bloquante plusieurs
//! minutes après « Arrêt gracieux terminé ».

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use tokio::task::JoinHandle;

use crate::encoding::{dec_skey, enc_skey, SKEY_LEN};
use crate::tables::{AggBucket, TABLE_DAILY, TABLE_HOURLY, TABLE_RAW};
use crate::TierPolicy;

pub const HOURLY_MS: i64 = 3_600_000;
pub const DAILY_MS: i64 = 86_400_000;

/// Builder mutable d'un bucket d'agrégation.
///
/// Accepte à la fois des points raw (`accumulate`) et des buckets
/// pré-agrégés (`merge_bucket`), ce qui permet de chaîner les compactions
/// `raw → hourly → daily` sans relire les raws après leur purge.
#[derive(Debug, Default)]
pub struct AggBucketBuilder {
    sum: f64,
    min: f64,
    max: f64,
    cnt: u32,
    first_ts: i64,
    first_val: f64,
    last_ts: i64,
    last_val: f64,
}

impl AggBucketBuilder {
    pub fn accumulate(&mut self, val: f64, ts: i64) {
        if self.cnt == 0 {
            self.min = val;
            self.max = val;
            self.first_ts = ts;
            self.first_val = val;
            self.last_ts = ts;
            self.last_val = val;
        } else {
            if val < self.min {
                self.min = val;
            }
            if val > self.max {
                self.max = val;
            }
            if ts < self.first_ts {
                self.first_ts = ts;
                self.first_val = val;
            }
            if ts > self.last_ts {
                self.last_ts = ts;
                self.last_val = val;
            }
        }
        self.sum += val;
        self.cnt += 1;
    }

    /// Absorbe un `AggBucket` déjà calculé positionné à `bucket_ts`.
    pub fn merge_bucket(&mut self, b: &AggBucket, bucket_ts: i64) {
        if self.cnt == 0 {
            self.min = b.min;
            self.max = b.max;
            self.first_ts = bucket_ts;
            self.first_val = b.first;
            self.last_ts = bucket_ts;
            self.last_val = b.last;
        } else {
            if b.min < self.min {
                self.min = b.min;
            }
            if b.max > self.max {
                self.max = b.max;
            }
            if bucket_ts < self.first_ts {
                self.first_ts = bucket_ts;
                self.first_val = b.first;
            }
            if bucket_ts > self.last_ts {
                self.last_ts = bucket_ts;
                self.last_val = b.last;
            }
        }
        self.sum += b.sum;
        self.cnt += b.cnt;
    }

    pub fn finalize(self) -> AggBucket {
        let cnt_f = self.cnt as f64;
        AggBucket {
            avg: if self.cnt > 0 { self.sum / cnt_f } else { 0.0 },
            min: self.min,
            max: self.max,
            sum: self.sum,
            first: self.first_val,
            last: self.last_val,
            cnt: self.cnt,
        }
    }
}

fn bucket_floor(ts_ms: i64, bucket_ms: i64) -> i64 {
    // Division Euclidienne pour que les ts négatifs (théoriques) tombent
    // sur le bord inférieur.
    ts_ms.div_euclid(bucket_ms) * bucket_ms
}

/// Statistiques retournées par les fonctions de compaction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompactionStats {
    pub buckets_written: usize,
    pub points_purged: usize,
}

/// Nombre d'entrées lues entre deux consultations du drapeau d'arrêt.
const STOP_CHECK_EVERY: usize = 4096;

/// `raw → hourly` : agrège tous les points raw `ts < cutoff_ms`.
pub fn compact_raw_to_hourly(db: &Database, cutoff_ms: i64) -> Result<CompactionStats> {
    let never = AtomicBool::new(false);
    Ok(compact_raw_to_hourly_until(db, cutoff_ms, &never)?.unwrap_or_default())
}

/// Comme [`compact_raw_to_hourly`], interruptible : `Ok(None)` si `stop` est levé
/// pendant la lecture (rien n'est modifié) ou entre deux lots d'écriture (les lots
/// déjà validés sont complets : buckets écrits ET points purgés ; le reste est
/// repris à la passe suivante).
pub fn compact_raw_to_hourly_until(
    db: &Database,
    cutoff_ms: i64,
    stop: &AtomicBool,
) -> Result<Option<CompactionStats>> {
    // Phase lecture — agrège en mémoire et mémorise les clés exactes lues.
    // R3 : seuls les points effectivement agrégés seront purgés ; un point
    // inséré pendant la passe survit pour la suivante.
    let mut pending = PendingBuckets::default();
    {
        let rtx = db.begin_read()?;
        let t_raw = rtx.open_table(TABLE_RAW)?;
        for (n, entry) in t_raw.iter()?.enumerate() {
            if n % STOP_CHECK_EVERY == 0 && stop.load(Ordering::Relaxed) {
                log_read_interrupted("raw→hourly", n);
                return Ok(None);
            }
            let (k, v) = entry?;
            let kb = k.value();
            let (sid, ts) = dec_skey(kb);
            if ts >= cutoff_ms {
                continue;
            }
            let p = pending.bucket(sid, bucket_floor(ts, HOURLY_MS));
            p.builder.accumulate(v.value(), ts);
            p.push_key(kb);
        }
    }
    let should_stop = || stop.load(Ordering::Relaxed);
    commit_in_batches(
        db,
        TABLE_RAW,
        TABLE_HOURLY,
        pending,
        PURGE_CHUNK,
        &should_stop,
        "raw→hourly",
    )
}

/// `hourly → daily` : agrège tous les buckets horaires `ts < cutoff_ms`.
pub fn compact_hourly_to_daily(db: &Database, cutoff_ms: i64) -> Result<CompactionStats> {
    let never = AtomicBool::new(false);
    Ok(compact_hourly_to_daily_until(db, cutoff_ms, &never)?.unwrap_or_default())
}

/// Comme [`compact_hourly_to_daily`], interruptible (mêmes garanties que
/// [`compact_raw_to_hourly_until`]).
pub fn compact_hourly_to_daily_until(
    db: &Database,
    cutoff_ms: i64,
    stop: &AtomicBool,
) -> Result<Option<CompactionStats>> {
    let mut pending = PendingBuckets::default();
    {
        let rtx = db.begin_read()?;
        let t_hour = rtx.open_table(TABLE_HOURLY)?;
        for (n, entry) in t_hour.iter()?.enumerate() {
            if n % STOP_CHECK_EVERY == 0 && stop.load(Ordering::Relaxed) {
                log_read_interrupted("hourly→daily", n);
                return Ok(None);
            }
            let (k, v) = entry?;
            let kb = k.value();
            let (sid, ts) = dec_skey(kb);
            if ts >= cutoff_ms {
                continue;
            }
            let hourly: AggBucket = bincode::deserialize(v.value())?;
            let p = pending.bucket(sid, bucket_floor(ts, DAILY_MS));
            p.builder.merge_bucket(&hourly, ts);
            p.push_key(kb);
        }
    }
    let should_stop = || stop.load(Ordering::Relaxed);
    commit_in_batches(
        db,
        TABLE_HOURLY,
        TABLE_DAILY,
        pending,
        PURGE_CHUNK,
        &should_stop,
        "hourly→daily",
    )
}

fn log_read_interrupted(label: &str, entries_read: usize) {
    tracing::info!(
        pass = label,
        entries_read,
        "compaction : arrêt demandé pendant la lecture — rien n'a été écrit"
    );
}

/// Nombre max de clés source supprimées par transaction d'écriture.
///
/// P3 : redb est mono-writer ; une transaction sur des millions de points
/// gèlerait l'ingestion pendant toute sa durée. Les lots bornés relâchent le
/// write-lock entre deux commits pour laisser le thread writer intercaler ses
/// batchs — et sont les points où un arrêt demandé est pris en compte.
const PURGE_CHUNK: usize = 10_000;

/// Bucket cible en attente d'écriture : agrégat + clés source exactes qui le
/// composent (supprimées dans la même transaction que l'écriture du bucket).
struct PendingBucket {
    sid: u32,
    bucket_ts: i64,
    builder: AggBucketBuilder,
    keys: Vec<[u8; SKEY_LEN]>,
}

impl PendingBucket {
    fn push_key(&mut self, kb: &[u8]) {
        let mut arr = [0u8; SKEY_LEN];
        arr.copy_from_slice(kb);
        self.keys.push(arr);
    }
}

/// Buckets en attente, dans l'ordre de première apparition (ordre des clés source).
#[derive(Default)]
struct PendingBuckets {
    list: Vec<PendingBucket>,
    index: HashMap<(u32, i64), usize>,
}

impl PendingBuckets {
    fn bucket(&mut self, sid: u32, bucket_ts: i64) -> &mut PendingBucket {
        let list = &mut self.list;
        let i = *self.index.entry((sid, bucket_ts)).or_insert_with(|| {
            list.push(PendingBucket {
                sid,
                bucket_ts,
                builder: AggBucketBuilder::default(),
                keys: Vec::new(),
            });
            list.len() - 1
        });
        &mut self.list[i]
    }
}

/// Écrit les buckets en attente par lots atomiques : chaque transaction fusionne
/// ses buckets dans `dst` (R4 : un bucket déjà présent est fusionné, pas écrasé)
/// et supprime de `src` les clés source correspondantes. `Ok(None)` si `stop` est
/// levé entre deux lots — les lots validés sont complets, rien n'est à moitié fait.
fn commit_in_batches<V: redb::Value + 'static>(
    db: &Database,
    src: TableDefinition<&'static [u8], V>,
    dst: TableDefinition<&'static [u8], &'static [u8]>,
    pending: PendingBuckets,
    max_keys: usize,
    should_stop: &dyn Fn() -> bool,
    label: &str,
) -> Result<Option<CompactionStats>> {
    let mut stats = CompactionStats::default();
    let mut rest = pending.list.into_iter().peekable();
    while rest.peek().is_some() {
        if should_stop() {
            tracing::info!(
                pass = label,
                buckets = stats.buckets_written,
                purged = stats.points_purged,
                "compaction : arrêt demandé entre deux lots — lots validés complets, reste repris à la passe suivante"
            );
            return Ok(None);
        }
        let mut batch = Vec::new();
        let mut batch_keys = 0;
        while let Some(p) = rest.peek() {
            if !batch.is_empty() && batch_keys + p.keys.len() > max_keys {
                break;
            }
            batch_keys += p.keys.len();
            batch.extend(rest.next());
        }
        let wtx = db.begin_write()?;
        let mut batch_stats = CompactionStats::default();
        {
            let mut t_dst = wtx.open_table(dst)?;
            let mut t_src = wtx.open_table(src)?;
            for p in batch {
                let key = enc_skey(p.sid, p.bucket_ts);
                let mut builder = p.builder;
                if let Some(existing) = t_dst.get(&key[..])? {
                    let prev: AggBucket = bincode::deserialize(existing.value())?;
                    drop(existing);
                    builder.merge_bucket(&prev, p.bucket_ts);
                }
                let bytes = bincode::serialize(&builder.finalize())?;
                t_dst.insert(&key[..], &bytes[..])?;
                batch_stats.buckets_written += 1;
                for k in &p.keys {
                    if t_src.remove(&k[..])?.is_some() {
                        batch_stats.points_purged += 1;
                    }
                }
            }
        }
        wtx.commit()?;
        stats.buckets_written += batch_stats.buckets_written;
        stats.points_purged += batch_stats.points_purged;
    }
    Ok(Some(stats))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Boucle de maintenance — exécute les deux compactions toutes les
/// `interval_hours` heures. S'arrête (sans démarrer de nouvelle passe, et en
/// interrompant la phase de lecture en cours) dès que `stop` est levé.
pub fn spawn_maintenance(
    db: Arc<Database>,
    policy: TierPolicy,
    interval_hours: u64,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let interval = Duration::from_secs(interval_hours.max(1) * 3600);
        // M4 : première passe peu après le démarrage (60 s, le temps que le
        // service finisse de booter) au lieu d'attendre un intervalle
        // complet — sinon un service qui redémarre plus souvent que
        // `interval_hours` ne compacterait jamais et la table raw croîtrait
        // sans borne.
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let now = now_ms();
            let cutoff_raw = now - policy.raw_retention_days as i64 * DAILY_MS;
            let cutoff_hourly = now - policy.hourly_retention_days as i64 * DAILY_MS;

            let (db_raw, stop_raw) = (db.clone(), stop.clone());
            let raw_res = tokio::task::spawn_blocking(move || {
                compact_raw_to_hourly_until(&db_raw, cutoff_raw, &stop_raw)
            })
            .await;
            match raw_res {
                Ok(Ok(Some(s))) => tracing::info!(
                    buckets = s.buckets_written,
                    purged = s.points_purged,
                    "compact raw→hourly OK"
                ),
                Ok(Ok(None)) => {
                    tracing::info!("compact raw→hourly interrompue (arrêt du service) — base cohérente");
                    return;
                }
                Ok(Err(e)) => tracing::error!(error = %e, "compact raw→hourly failed"),
                Err(e) => tracing::error!(error = %e, "spawn_blocking raw→hourly panicked"),
            }

            let (db_day, stop_day) = (db.clone(), stop.clone());
            let day_res = tokio::task::spawn_blocking(move || {
                compact_hourly_to_daily_until(&db_day, cutoff_hourly, &stop_day)
            })
            .await;
            match day_res {
                Ok(Ok(Some(s))) => tracing::info!(
                    buckets = s.buckets_written,
                    purged = s.points_purged,
                    "compact hourly→daily OK"
                ),
                Ok(Ok(None)) => {
                    tracing::info!("compact hourly→daily interrompue (arrêt du service) — base cohérente");
                    return;
                }
                Ok(Err(e)) => tracing::error!(error = %e, "compact hourly→daily failed"),
                Err(e) => tracing::error!(error = %e, "spawn_blocking hourly→daily panicked"),
            }

            tokio::time::sleep(interval).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_accumulate_basic() {
        let mut b = AggBucketBuilder::default();
        b.accumulate(10.0, 1000);
        b.accumulate(20.0, 1001);
        b.accumulate(15.0, 999);
        let a = b.finalize();
        assert_eq!(a.cnt, 3);
        assert_eq!(a.sum, 45.0);
        assert_eq!(a.avg, 15.0);
        assert_eq!(a.min, 10.0);
        assert_eq!(a.max, 20.0);
        assert_eq!(a.first, 15.0); // ts=999 le plus tôt
        assert_eq!(a.last, 20.0); // ts=1001 le plus tard
    }

    #[test]
    fn builder_merge_buckets() {
        let h1 = AggBucket {
            avg: 10.0,
            min: 5.0,
            max: 15.0,
            sum: 100.0,
            first: 5.0,
            last: 12.0,
            cnt: 10,
        };
        let h2 = AggBucket {
            avg: 20.0,
            min: 8.0,
            max: 30.0,
            sum: 200.0,
            first: 25.0,
            last: 30.0,
            cnt: 10,
        };
        let mut b = AggBucketBuilder::default();
        b.merge_bucket(&h1, 0);
        b.merge_bucket(&h2, HOURLY_MS);
        let a = b.finalize();
        assert_eq!(a.cnt, 20);
        assert_eq!(a.sum, 300.0);
        assert_eq!(a.avg, 15.0);
        assert_eq!(a.min, 5.0);
        assert_eq!(a.max, 30.0);
        assert_eq!(a.first, 5.0); // h1 (bucket_ts=0)
        assert_eq!(a.last, 30.0); // h2 (bucket_ts=HOURLY_MS)
    }

    #[test]
    fn bucket_floor_aligns_to_hour() {
        assert_eq!(bucket_floor(0, HOURLY_MS), 0);
        assert_eq!(bucket_floor(HOURLY_MS - 1, HOURLY_MS), 0);
        assert_eq!(bucket_floor(HOURLY_MS, HOURLY_MS), HOURLY_MS);
        assert_eq!(bucket_floor(HOURLY_MS + 1, HOURLY_MS), HOURLY_MS);
        assert_eq!(bucket_floor(3 * HOURLY_MS + 42, HOURLY_MS), 3 * HOURLY_MS);
    }

    fn hourly_bucket(db: &Database, sid: u32, b: i64) -> Option<AggBucket> {
        let rtx = db.begin_read().unwrap();
        let t = rtx.open_table(TABLE_HOURLY).unwrap();
        let v = t.get(&enc_skey(sid, b)[..]).unwrap()?;
        Some(bincode::deserialize(v.value()).unwrap())
    }

    fn raw_len(db: &Database) -> u64 {
        use redb::ReadableTableMetadata;
        let rtx = db.begin_read().unwrap();
        rtx.open_table(TABLE_RAW).unwrap().len().unwrap()
    }

    /// Arrêt entre deux lots (ou SIGKILL / coupure entre deux commits) : chaque lot
    /// validé a écrit ses buckets ET purgé ses points ; la passe suivante reprend le
    /// reste sans jamais compter un point deux fois.
    #[test]
    fn stop_between_batches_keeps_db_consistent_and_never_double_counts() {
        use std::cell::Cell;

        let path = std::env::temp_dir()
            .join(format!("tiering-stop-batches-{}.redb", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Database::create(&path).unwrap();

        // Ordre des clés : (1, h0) ×3, (1, h1) ×1, (2, h0) ×2.
        let points = [
            (1, 0, 10.0),
            (1, 1_000, 10.0),
            (1, 2_000, 10.0),
            (1, HOURLY_MS, 30.0),
            (2, 0, 20.0),
            (2, 1_000, 20.0),
        ];
        {
            let wtx = db.begin_write().unwrap();
            {
                let mut t = wtx.open_table(TABLE_RAW).unwrap();
                for (sid, ts, v) in points {
                    t.insert(&enc_skey(sid, ts)[..], v).unwrap();
                }
                wtx.open_table(TABLE_HOURLY).unwrap();
            }
            wtx.commit().unwrap();
        }
        let cutoff = 2 * HOURLY_MS;

        // Passe 1 : un bucket par lot, arrêt demandé avant le 2e lot.
        let mut pending = PendingBuckets::default();
        for (sid, ts, v) in points {
            let p = pending.bucket(sid, bucket_floor(ts, HOURLY_MS));
            p.builder.accumulate(v, ts);
            p.push_key(&enc_skey(sid, ts));
        }
        let calls = Cell::new(0);
        let stop_after_first = || {
            calls.set(calls.get() + 1);
            calls.get() > 1
        };
        let r = commit_in_batches(&db, TABLE_RAW, TABLE_HOURLY, pending, 1, &stop_after_first, "test")
            .unwrap();
        assert_eq!(r, None, "arrêt entre deux lots → Ok(None)");
        assert_eq!(hourly_bucket(&db, 1, 0).unwrap().cnt, 3, "1er lot validé : bucket écrit");
        assert!(hourly_bucket(&db, 1, HOURLY_MS).is_none(), "2e lot non commencé");
        assert_eq!(raw_len(&db), 3, "1er lot validé : ses 3 points purgés, les 3 autres intacts");

        // Passe 2 (complète) : reprend le reste, aucun double comptage.
        let s = compact_raw_to_hourly(&db, cutoff).unwrap();
        assert_eq!(s, CompactionStats { buckets_written: 2, points_purged: 3 });
        let b10 = hourly_bucket(&db, 1, 0).unwrap();
        assert_eq!(b10.cnt, 3, "bucket du 1er lot compté deux fois");
        assert!((b10.sum - 30.0).abs() < 1e-9);
        assert_eq!(hourly_bucket(&db, 1, HOURLY_MS).unwrap().cnt, 1);
        let b20 = hourly_bucket(&db, 2, 0).unwrap();
        assert_eq!(b20.cnt, 2);
        assert!((b20.sum - 40.0).abs() < 1e-9);
        assert_eq!(raw_len(&db), 0);

        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}
