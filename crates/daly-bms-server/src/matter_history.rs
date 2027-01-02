//! Historique des appareils Matter, comme l'historique et le journal d'activité de Home
//! Assistant : changements d'état (disponibilité, marche/arrêt, présence, contact, serrure),
//! appuis de boutons et mesures, dans une base SQLite gardée `[matter] history_days` jours
//! (10 par défaut, comme HA) — fenêtre de détail de la page /dashboard/matter.
//!
//! Alimenté par les messages MQTT de la passerelle (`node/<id>/state`, `node/<id>/event`).
//! Les écritures passent par un fil dédié (jamais de SQLite sur la boucle MQTT) ; l'API lit
//! la base en lecture seule (WAL).
//!
//! États : une ligne à chaque changement. Mesures : au plus une ligne par minute et par
//! mesure ; une valeur arrivée avant la minute est gardée en attente et écrite à son heure
//! dès que la minute est passée, la dernière valeur n'est donc jamais perdue.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Map, Value};
use tracing::{info, warn};

use crate::matter::PREFIX;

/// États enregistrés à chaque changement.
const STATES: [&str; 9] = ["available", "on", "occupied", "contact_closed", "lock_state", "smoke", "co", "leak", "freeze"];
/// Mesures enregistrées au plus une fois par minute.
const MEASURES: [&str; 8] = ["brightness_pct", "temperature_c", "humidity_pct", "pressure_hpa", "illuminance_lx", "power_w", "co2_ppm", "pm25_ugm3"];
const MEASURE_INTERVAL_MS: i64 = 60_000;
/// Appui de bouton (texte JSON : touche, événement, nombre d'appuis).
const PRESS: &str = "press";
const PURGE_EVERY_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Debug, PartialEq)]
enum HVal {
    Num(f64),
    Txt(String),
}

fn known_field(name: &str) -> Option<&'static str> {
    STATES.iter().chain(MEASURES.iter()).find(|f| **f == name).copied()
}

/// Champs suivis présents dans un état publié par la passerelle.
fn extract(state: &Value) -> Vec<(&'static str, HVal)> {
    let num = |b: bool| HVal::Num(if b { 1.0 } else { 0.0 });
    let mut out = Vec::new();
    if let Some(b) = state.get("available").and_then(Value::as_bool) {
        out.push(("available", num(b)));
    }
    let Some(v) = state.get("values").filter(|v| v.is_object()) else { return out };
    for f in ["on", "occupied", "contact_closed", "smoke", "co", "leak", "freeze"] {
        if let Some(b) = v.get(f).and_then(Value::as_bool) {
            out.push((f, num(b)));
        }
    }
    if let Some(s) = v.get("lock_state").and_then(Value::as_str) {
        out.push(("lock_state", HVal::Txt(s.to_owned())));
    }
    for f in MEASURES {
        if let Some(x) = v.get(f).and_then(Value::as_f64) {
            out.push((f, HVal::Num(x)));
        }
    }
    out
}

fn init_db(db: &Connection) -> rusqlite::Result<()> {
    db.busy_timeout(Duration::from_secs(5))?;
    let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        warn!(mode = %mode, "historique Matter : WAL indisponible — mode conservé");
    }
    db.execute_batch(
        "PRAGMA synchronous=NORMAL;
         CREATE TABLE IF NOT EXISTS matter_history (
             node_id INTEGER NOT NULL,
             ts_ms   INTEGER NOT NULL,
             field   TEXT    NOT NULL,
             num     REAL,
             txt     TEXT
         );
         CREATE INDEX IF NOT EXISTS matter_history_node_ts ON matter_history (node_id, ts_ms);",
    )
}

enum Msg {
    State(u64, Value),
    Event(u64, Value),
}

type Key = (u64, &'static str);

/// Partie écriture (fil dédié) ; `now_ms` en paramètre pour les tests.
struct Recorder {
    db: Connection,
    days: u32,
    /// Dernière valeur écrite par (nœud, champ).
    last: HashMap<Key, (i64, HVal)>,
    /// Mesure arrivée avant la fin de sa minute, écrite dès que la minute est passée.
    pending: HashMap<Key, (i64, HVal)>,
    last_purge_ms: i64,
}

impl Recorder {
    fn new(db: Connection, days: u32) -> rusqlite::Result<Self> {
        init_db(&db)?;
        let mut last = HashMap::new();
        {
            // Colonnes nues avec MAX() : SQLite renvoie la ligne du maximum.
            let mut st = db.prepare(
                "SELECT node_id, field, num, txt, MAX(ts_ms) FROM matter_history
                 WHERE field != 'press' GROUP BY node_id, field",
            )?;
            let rows = st.query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<f64>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, i64>(4)?))
            })?;
            for row in rows {
                let (node, field, n, t, ts) = row?;
                let (Ok(node), Some(field)) = (u64::try_from(node), known_field(&field)) else { continue };
                let v = match (n, t) {
                    (_, Some(t)) => HVal::Txt(t),
                    (Some(n), None) => HVal::Num(n),
                    (None, None) => continue,
                };
                last.insert((node, field), (ts, v));
            }
        }
        Ok(Self { db, days, last, pending: HashMap::new(), last_purge_ms: 0 })
    }

    fn insert(&mut self, node: u64, field: &'static str, ts: i64, v: &HVal) -> rusqlite::Result<()> {
        let (n, t) = match v {
            HVal::Num(x) => (Some(*x), None),
            HVal::Txt(s) => (None, Some(s.as_str())),
        };
        #[allow(clippy::cast_possible_wrap)]
        self.db.execute(
            "INSERT INTO matter_history (node_id, ts_ms, field, num, txt) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![node as i64, ts, field, n, t],
        )?;
        self.last.insert((node, field), (ts, v.clone()));
        Ok(())
    }

    fn on_state(&mut self, node: u64, state: &Value, now: i64) -> rusqlite::Result<()> {
        for (field, v) in extract(state) {
            let key = (node, field);
            let last = self.last.get(&key).cloned();
            if last.as_ref().is_some_and(|(_, l)| *l == v) {
                // Revenue à la valeur écrite : l'attente n'a plus d'objet.
                self.pending.remove(&key);
                continue;
            }
            let measure = MEASURES.contains(&field);
            if measure && last.as_ref().is_some_and(|(ts, _)| now - ts < MEASURE_INTERVAL_MS) {
                self.pending.insert(key, (now, v));
                continue;
            }
            self.pending.remove(&key);
            self.insert(node, field, now, &v)?;
        }
        Ok(())
    }

    fn on_event(&mut self, node: u64, ev: &Value, now: i64) -> rusqlite::Result<()> {
        #[allow(clippy::cast_possible_wrap)]
        let ts = ev.get("at").and_then(Value::as_u64).map_or(now, |s| s as i64 * 1000);
        let txt = json!({
            "ep": ev.get("endpoint"),
            "event": ev.get("event"),
            "presses": ev.get("presses"),
        })
        .to_string();
        #[allow(clippy::cast_possible_wrap)]
        self.db.execute(
            "INSERT INTO matter_history (node_id, ts_ms, field, num, txt) VALUES (?1, ?2, 'press', NULL, ?3)",
            params![node as i64, ts, txt],
        )?;
        Ok(())
    }

    /// Écrit les mesures en attente dont la minute est passée, purge une fois par heure.
    fn tick(&mut self, now: i64) -> rusqlite::Result<()> {
        let due: Vec<Key> = self
            .pending
            .iter()
            .filter(|(k, _)| self.last.get(*k).is_none_or(|(ts, _)| now - ts >= MEASURE_INTERVAL_MS))
            .map(|(k, _)| *k)
            .collect();
        for key in due {
            if let Some((ts, v)) = self.pending.remove(&key) {
                self.insert(key.0, key.1, ts, &v)?;
            }
        }
        if now - self.last_purge_ms >= PURGE_EVERY_MS {
            self.last_purge_ms = now;
            let n = self
                .db
                .execute("DELETE FROM matter_history WHERE ts_ms < ?1", params![now - i64::from(self.days) * DAY_MS])?;
            if n > 0 {
                info!(lignes = n, "historique Matter : purge des valeurs de plus de {} jours", self.days);
            }
        }
        Ok(())
    }

    fn run(mut self, rx: &mpsc::Receiver<Msg>) {
        loop {
            let msg = match rx.recv_timeout(Duration::from_secs(15)) {
                Ok(m) => Some(m),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let now = chrono::Utc::now().timestamp_millis();
            let r = match msg {
                Some(Msg::State(n, v)) => self.on_state(n, &v, now),
                Some(Msg::Event(n, v)) => self.on_event(n, &v, now),
                None => Ok(()),
            }
            .and_then(|()| self.tick(now));
            if let Err(e) = r {
                warn!("historique Matter : écriture impossible : {e}");
            }
        }
    }
}

/// Historique Matter : envoi des messages au fil d'écriture, lecture pour l'API.
pub struct MatterHistory {
    tx: mpsc::Sender<Msg>,
    path: String,
    days: u32,
}

impl MatterHistory {
    /// Ouvre (crée) la base et démarre le fil d'écriture.
    ///
    /// # Errors
    /// Base impossible à ouvrir ou à initialiser.
    pub fn open(path: &str, days: u32) -> anyhow::Result<Arc<Self>> {
        if let Some(parent) = Path::new(path).parent() {
            std::fs::create_dir_all(parent)?;
        }
        let rec = Recorder::new(Connection::open(path)?, days.max(1))?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().name("matter-history".into()).spawn(move || rec.run(&rx))?;
        Ok(Arc::new(Self { tx, path: path.to_owned(), days: days.max(1) }))
    }

    #[must_use]
    pub fn days(&self) -> u32 {
        self.days
    }

    /// Message MQTT reçu (boucle MQTT, sans attente : simple envoi au fil d'écriture).
    pub fn on_message(&self, topic: &str, payload: &[u8], retained: bool) {
        let Some(rest) = topic.strip_prefix(PREFIX) else { return };
        let parts: Vec<&str> = rest.split('/').collect();
        let msg = match parts.as_slice() {
            ["node", id, "state"] if !payload.is_empty() => {
                let (Ok(id), Ok(v)) = (id.parse::<u64>(), serde_json::from_slice::<Value>(payload)) else { return };
                Msg::State(id, v)
            }
            ["node", id, "event"] if !retained => {
                let (Ok(id), Ok(v)) = (id.parse::<u64>(), serde_json::from_slice::<Value>(payload)) else { return };
                Msg::Event(id, v)
            }
            _ => return,
        };
        let _ = self.tx.send(msg);
    }

    /// Historique d'un nœud entre `from_ms` et `to_ms` (bloquant : `spawn_blocking`).
    ///
    /// # Errors
    /// Base illisible.
    pub fn query(&self, node: u64, from_ms: i64, to_ms: i64) -> rusqlite::Result<Value> {
        query(&self.path, node, from_ms, to_ms)
    }
}

fn row_value(num: Option<f64>, txt: Option<String>) -> Value {
    match (num, txt) {
        (_, Some(t)) => json!(t),
        (Some(n), None) => json!(n),
        (None, None) => Value::Null,
    }
}

/// `{"series": {champ: {"start": valeur avant la fenêtre, "points": [[ms, valeur]…]}},
///   "presses": [[ms, {"ep", "event", "presses"}]…]}`
fn query(path: &str, node: u64, from_ms: i64, to_ms: i64) -> rusqlite::Result<Value> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(Duration::from_secs(5))?;
    #[allow(clippy::cast_possible_wrap)]
    let node_i = node as i64;
    let mut series: Map<String, Value> = Map::new();
    {
        let mut st = db.prepare(
            "SELECT field, num, txt, MAX(ts_ms) FROM matter_history
             WHERE node_id = ?1 AND ts_ms < ?2 AND field != 'press' GROUP BY field",
        )?;
        let rows = st.query_map(params![node_i, from_ms], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<f64>>(1)?, r.get::<_, Option<String>>(2)?))
        })?;
        for row in rows {
            let (f, n, t) = row?;
            series.insert(f, json!({ "start": row_value(n, t), "points": [] }));
        }
    }
    let mut presses = Vec::new();
    {
        let mut st = db.prepare(
            "SELECT ts_ms, field, num, txt FROM matter_history
             WHERE node_id = ?1 AND ts_ms >= ?2 AND ts_ms <= ?3 ORDER BY ts_ms, rowid",
        )?;
        let rows = st.query_map(params![node_i, from_ms, to_ms], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<f64>>(2)?, r.get::<_, Option<String>>(3)?))
        })?;
        for row in rows {
            let (ts, f, n, t) = row?;
            if f == PRESS {
                let ev = t.and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
                presses.push(json!([ts, ev]));
                continue;
            }
            let s = series.entry(f).or_insert_with(|| json!({ "start": null, "points": [] }));
            if let Some(p) = s["points"].as_array_mut() {
                p.push(json!([ts, row_value(n, t)]));
            }
        }
    }
    Ok(json!({ "node_id": node, "from": from_ms, "to": to_ms, "series": series, "presses": presses }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TmpDb(std::path::PathBuf);
    impl TmpDb {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            Self(std::env::temp_dir().join(format!("matter-history-{tag}-{}-{nanos}.db", std::process::id())))
        }
        fn path(&self) -> &str {
            self.0.to_str().unwrap()
        }
    }
    impl Drop for TmpDb {
        fn drop(&mut self) {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", self.0.display()));
            }
        }
    }

    fn state(available: bool, values: Value) -> Value {
        json!({ "available": available, "values": values })
    }

    #[test]
    fn states_are_recorded_on_change_only() {
        let tmp = TmpDb::new("states");
        let mut r = Recorder::new(Connection::open(tmp.path()).unwrap(), 10).unwrap();
        let t0 = 1_000_000_000_000;
        r.on_state(2, &state(true, json!({ "on": true })), t0).unwrap();
        r.on_state(2, &state(true, json!({ "on": true })), t0 + 1000).unwrap();
        r.on_state(2, &state(true, json!({ "on": false })), t0 + 2000).unwrap();
        r.on_state(2, &state(false, json!({ "on": false })), t0 + 3000).unwrap();
        r.on_state(7, &state(true, json!({ "lock_state": "locked" })), t0 + 4000).unwrap();
        let q = query(tmp.path(), 2, t0 - 1, t0 + 10_000).unwrap();
        assert_eq!(q["series"]["on"]["points"], json!([[t0, 1.0], [t0 + 2000, 0.0]]));
        assert_eq!(q["series"]["available"]["points"], json!([[t0, 1.0], [t0 + 3000, 0.0]]));
        let q = query(tmp.path(), 7, t0, t0 + 10_000).unwrap();
        assert_eq!(q["series"]["lock_state"]["points"], json!([[t0 + 4000, "locked"]]));

        // Détecteurs : l'alarme et sa fin ; une mesure de CO₂.
        r.on_state(9, &state(true, json!({ "smoke": false, "testing": true })), t0).unwrap();
        r.on_state(9, &state(true, json!({ "smoke": true, "co2_ppm": 900.0 })), t0 + 1000).unwrap();
        let q = query(tmp.path(), 9, t0 - 1, t0 + 10_000).unwrap();
        assert_eq!(q["series"]["smoke"]["points"], json!([[t0, 0.0], [t0 + 1000, 1.0]]));
        assert_eq!(q["series"]["co2_ppm"]["points"], json!([[t0 + 1000, 900.0]]));
        assert!(q["series"].get("testing").is_none());

        // Valeur avant la fenêtre : « start ».
        let q = query(tmp.path(), 2, t0 + 2500, t0 + 10_000).unwrap();
        assert_eq!(q["series"]["on"]["start"], json!(0.0));
        assert_eq!(q["series"]["on"]["points"], json!([]));

        // Redémarrage : la dernière valeur est relue, un état inchangé n'est pas réécrit.
        drop(r);
        let mut r = Recorder::new(Connection::open(tmp.path()).unwrap(), 10).unwrap();
        r.on_state(2, &state(false, json!({ "on": false })), t0 + 5000).unwrap();
        let q = query(tmp.path(), 2, t0 - 1, t0 + 10_000).unwrap();
        assert_eq!(q["series"]["on"]["points"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn measures_are_throttled_but_the_last_value_is_kept() {
        let tmp = TmpDb::new("measures");
        let mut r = Recorder::new(Connection::open(tmp.path()).unwrap(), 10).unwrap();
        let t0 = 1_000_000_000_000;
        r.on_state(20, &state(true, json!({ "temperature_c": 17.0 })), t0).unwrap();
        r.on_state(20, &state(true, json!({ "temperature_c": 17.1 })), t0 + 10_000).unwrap();
        r.on_state(20, &state(true, json!({ "temperature_c": 17.2 })), t0 + 20_000).unwrap();
        r.tick(t0 + 30_000).unwrap();
        let pts = |tmp: &TmpDb| query(tmp.path(), 20, t0 - 1, t0 + 600_000).unwrap()["series"]["temperature_c"]["points"].clone();
        assert_eq!(pts(&tmp), json!([[t0, 17.0]]), "moins d'une minute : en attente");
        r.tick(t0 + 61_000).unwrap();
        assert_eq!(pts(&tmp), json!([[t0, 17.0], [t0 + 20_000, 17.2]]), "écrite à son heure");
        // Revenue à la valeur écrite avant la minute : rien à écrire.
        r.on_state(20, &state(true, json!({ "temperature_c": 17.3 })), t0 + 30_000 + 1000).unwrap();
        r.on_state(20, &state(true, json!({ "temperature_c": 17.2 })), t0 + 30_000 + 2000).unwrap();
        r.tick(t0 + 200_000).unwrap();
        assert_eq!(pts(&tmp).as_array().unwrap().len(), 2);
    }

    #[test]
    fn presses_and_purge() {
        let tmp = TmpDb::new("presses");
        let mut r = Recorder::new(Connection::open(tmp.path()).unwrap(), 10).unwrap();
        let now = 2_000_000_000_000;
        r.on_event(5, &json!({ "endpoint": 2, "event": "multi_press_complete", "presses": 2, "at": 1_999_999_999 }), now).unwrap();
        r.on_state(5, &state(true, json!({ "on": true })), now - 11 * DAY_MS).unwrap();
        let q = query(tmp.path(), 5, now - 60_000, now).unwrap();
        assert_eq!(q["presses"], json!([[1_999_999_999_000_i64, { "ep": 2, "event": "multi_press_complete", "presses": 2 }]]));
        r.tick(now).unwrap();
        let q = query(tmp.path(), 5, 0, now).unwrap();
        assert!(q["series"].get("on").is_none(), "plus de 10 jours : purgé");
    }

    #[test]
    fn mqtt_messages_reach_the_recorder() {
        let tmp = TmpDb::new("mqtt");
        let h = MatterHistory::open(tmp.path(), 10).unwrap();
        h.on_message("santuario/matter/node/3/state", br#"{"available":true,"values":{"on":true,"power_w":4.7}}"#, true);
        h.on_message("santuario/matter/node/3/state", b"", false);
        h.on_message("santuario/matter/node/x/state", br#"{"available":true}"#, false);
        h.on_message("santuario/matter/node/3/event", br#"{"event":"x"}"#, true);
        let now = chrono::Utc::now().timestamp_millis();
        for _ in 0..50 {
            let q = h.query(3, now - 60_000, now + 60_000).unwrap();
            if q["series"].get("power_w").is_some() {
                assert_eq!(q["series"]["on"]["points"][0][1], json!(1.0));
                assert!(q["presses"].as_array().unwrap().is_empty(), "événement retenu ignoré");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("message non enregistré");
    }
}
