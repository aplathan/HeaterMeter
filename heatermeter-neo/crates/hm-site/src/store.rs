//! Cooks and their samples in SQLite. All temperatures are Celsius.
//!
//! A cook starts when a pit or food probe gets hot and ends after an hour of
//! cold probes; a break shorter than six hours while hot is the same cook.
//! Everything goes through [`Store::feed`] in time order, live samples and the
//! ones fetched afterwards alike.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Pit or food probe above this: the grill is lit
const HOT: f64 = 45.0;
const COOLED: i64 = 3600;
const GAP: i64 = 6 * 3600;
/// The curve starts this long before the grill got hot
const PREROLL: i64 = 1800;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sample {
    pub t: i64,
    pub sp: Option<f64>,
    pub temps: [Option<f64>; 4],
    /// Output %, or minus the lid countdown
    pub out: Option<f64>,
    pub fan: Option<f64>,
    pub servo: Option<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Mark {
    pub id: i64,
    pub t: i64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Cook {
    /// What was done when, oldest first
    pub marks: Vec<Mark>,
    pub id: i64,
    pub name: String,
    pub notes: String,
    pub started: i64,
    pub last: i64,
    pub hidden: bool,
    /// Names to show: the device's own, or the ones given on the admin page
    pub probes: Vec<String>,
    /// Given names, empty = the device's own
    pub labels: Vec<String>,
    /// The device's own names
    pub device_probes: Vec<String>,
    /// Being recorded now
    pub current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct History {
    pub step: i64,
    pub time: Vec<i64>,
    pub sp: Vec<Option<f64>>,
    pub t0: Vec<Option<f64>>,
    pub t1: Vec<Option<f64>>,
    pub t2: Vec<Option<f64>>,
    pub t3: Vec<Option<f64>>,
    pub out: Vec<Option<f64>>,
    pub fan: Vec<Option<f64>>,
    pub servo: Vec<Option<f64>>,
    /// People watching the page; missing from the time before they were counted
    pub viewers: Vec<Option<i64>>,
}

struct Inner {
    conn: Connection,
    /// Cook being recorded
    current: Option<i64>,
    last_hot: i64,
    /// Time of the newest sample ever handled
    seen: i64,
    /// `seen` as it is in the database
    saved: i64,
    preroll: VecDeque<Sample>,
    pending: Vec<(i64, Sample)>,
    names: Vec<String>,
}

pub struct Store {
    inner: Mutex<Inner>,
    /// Long reads have their own connection and never hold up the recording
    reader: Option<Mutex<Connection>>,
}
pub type Res<T> = Result<T, rusqlite::Error>;

const SCHEMA: &str = "
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
PRAGMA busy_timeout=5000;
PRAGMA temp_store=MEMORY;
CREATE TABLE IF NOT EXISTS cooks(
  id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '',
  started INTEGER NOT NULL, last INTEGER NOT NULL, hidden INTEGER NOT NULL DEFAULT 0,
  probes TEXT NOT NULL DEFAULT '[]');
CREATE TABLE IF NOT EXISTS samples(
  cook INTEGER NOT NULL, t INTEGER NOT NULL, sp REAL, t0 REAL, t1 REAL, t2 REAL, t3 REAL,
  out REAL, fan REAL, servo REAL, PRIMARY KEY(cook, t)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS marks(
  id INTEGER PRIMARY KEY AUTOINCREMENT, cook INTEGER NOT NULL, t INTEGER NOT NULL, text TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS viewers(minute INTEGER PRIMARY KEY, n INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
";

/// The database has the place in this list: add new ones to the end. The looks
/// themselves are in web/src/site/themes.
pub const THEMES: [&str; 2] = ["perus", "kawaii"];

impl Store {
    pub fn open(path: &Path) -> Res<Store> {
        let mut st = Self::init(Connection::open(path)?)?;
        let ro = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        ro.busy_timeout(std::time::Duration::from_secs(5))?;
        // The container has no folder for temporary files, and sorting a long
        // cook would want one
        ro.pragma_update(None, "temp_store", "MEMORY")?;
        st.reader = Some(Mutex::new(ro));
        Ok(st)
    }

    #[cfg(test)]
    pub fn memory() -> Store {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(conn: Connection) -> Res<Store> {
        conn.execute_batch(SCHEMA)?;
        // added later
        let has: bool =
            conn.query_row("SELECT count(*) FROM pragma_table_info('cooks') WHERE name='labels'", [], |r| r.get(0))?;
        if !has {
            conn.execute_batch("ALTER TABLE cooks ADD COLUMN labels TEXT NOT NULL DEFAULT '[]'")?;
        }
        let meta = |k: &str| conn.query_row("SELECT value FROM meta WHERE key=?1", [k], |r| r.get(0)).optional();
        // a device clock that was ahead must not stop the recording
        let seen = meta("seen")?.unwrap_or(0i64).min(crate::now());
        let ended = meta("ended")?.unwrap_or(0i64);
        // A cook that was going on still is: it may be hidden, and it may be cooling
        let going: Option<(i64, i64)> = conn
            .query_row(
                "SELECT c.id, (SELECT max(t) FROM samples WHERE cook=c.id AND max(ifnull(t0,-99),ifnull(t1,-99),ifnull(t2,-99))>=?2)
                 FROM cooks c WHERE c.last>=?1 ORDER BY c.last DESC LIMIT 1",
                params![ended, HOT],
                |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))),
            )
            .optional()?
            .filter(|(_, hot)| seen - hot <= COOLED);
        Ok(Store {
            reader: None,
            inner: Mutex::new(Inner {
                conn,
                current: going.map(|g| g.0),
                last_hot: going.map_or(0, |g| g.1),
                seen,
                saved: 0,
                preroll: VecDeque::new(),
                pending: Vec::new(),
                names: Vec::new(),
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn seen(&self) -> i64 {
        self.lock().seen
    }

    pub fn set_names(&self, names: Vec<String>) -> Res<()> {
        let mut g = self.lock();
        if g.names != names {
            g.names = names;
            if let Some(id) = g.current {
                let json = serde_json::to_string(&g.names).unwrap_or_default();
                g.conn.execute("UPDATE cooks SET probes=?2 WHERE id=?1", params![id, json])?;
            }
        }
        Ok(())
    }

    /// Handle the next sample. Older or repeated ones are ignored.
    pub fn feed(&self, s: Sample) -> Res<()> {
        let mut g = self.lock();
        if s.t <= g.seen {
            return Ok(());
        }
        g.seen = s.t;
        let hot = s.temps[..3].iter().flatten().any(|t| *t >= HOT);
        if hot {
            if g.current.is_none() || s.t - g.last_hot > GAP {
                g.start(&s)?;
            }
            g.last_hot = s.t;
        }
        if g.current.is_some() && s.t - g.last_hot > COOLED {
            g.flush()?;
            g.current = None;
            g.last_hot = 0;
            // so that a cook lit soon after is a new one
            g.preroll.clear();
            g.conn.execute("INSERT OR REPLACE INTO meta VALUES('ended', ?1)", [s.t])?;
        }
        if let Some(id) = g.current {
            g.pending.push((id, s));
        } else {
            while g.preroll.front().is_some_and(|p| s.t - p.t > PREROLL) {
                g.preroll.pop_front();
            }
            g.preroll.push_back(s);
        }
        Ok(())
    }

    pub fn flush(&self) -> Res<()> {
        self.lock().flush()
    }

    /// How many watch the page now: the most of each minute is kept. A number
    /// only, nothing about who they are.
    pub fn count_viewers(&self, t: i64, n: usize) -> Res<()> {
        self.lock().conn.execute(
            "INSERT INTO viewers VALUES(?1,?2) ON CONFLICT(minute) DO UPDATE SET n=max(n,excluded.n)",
            params![t / 60, n as i64],
        )?;
        Ok(())
    }

    pub fn cooks(&self, hidden_too: bool) -> Res<Vec<Cook>> {
        let mut g = self.lock();
        g.flush()?;
        let cur = g.current;
        let mut st = g.conn.prepare_cached(
            "SELECT id,name,notes,started,last,hidden,probes,labels FROM cooks WHERE hidden<=?1 ORDER BY started DESC",
        )?;
        let rows = st.query_map([hidden_too], |r| {
            let id = r.get(0)?;
            let list = |i| r.get::<_, String>(i).map(|s| serde_json::from_str(&s).unwrap_or_default());
            let (device_probes, labels): (Vec<String>, Vec<String>) = (list(6)?, list(7)?);
            Ok(Cook {
                marks: Vec::new(),
                id,
                name: r.get(1)?,
                notes: r.get(2)?,
                started: r.get(3)?,
                last: r.get(4)?,
                hidden: r.get(5)?,
                probes: device_probes.iter().enumerate().map(|(i, n)| label(&labels, i, n)).collect(),
                labels,
                device_probes,
                current: cur == Some(id),
            })
        })?;
        let mut cooks: Vec<Cook> = rows.collect::<Res<_>>()?;
        let mut st = g.conn.prepare_cached("SELECT id,t,text FROM marks WHERE cook=?1 ORDER BY t,id")?;
        for c in &mut cooks {
            let rows = st.query_map([c.id], |r| Ok(Mark { id: r.get(0)?, t: r.get(1)?, text: r.get(2)? }))?;
            c.marks = rows.collect::<Res<_>>()?;
        }
        Ok(cooks)
    }

    /// False if there is no such cook, it was not going on at `t`, or it has
    /// too many marks.
    pub fn add_mark(&self, id: i64, t: i64, text: &str) -> Res<bool> {
        let mut g = self.lock();
        g.flush()?;
        let n = g.conn.execute(
            "INSERT INTO marks(cook,t,text) SELECT id,?2,?3 FROM cooks
             WHERE id=?1 AND ?2 BETWEEN started-60 AND last+120 AND (SELECT count(*) FROM marks WHERE cook=?1)<200",
            params![id, t, text],
        )?;
        Ok(n > 0)
    }

    pub fn delete_mark(&self, cook: i64, id: i64) -> Res<bool> {
        Ok(self.lock().conn.execute("DELETE FROM marks WHERE cook=?1 AND id=?2", [cook, id])? > 0)
    }

    /// Whether the cook going on now is hidden from the public, and its given
    /// probe names.
    pub fn current_view(&self) -> (bool, Vec<String>) {
        let g = self.lock();
        let Some(id) = g.current else { return (false, Vec::new()) };
        let row = g.conn.prepare_cached("SELECT hidden,labels FROM cooks WHERE id=?1").and_then(|mut st| {
            st.query_row([id], |r| Ok((r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default())))
        });
        // on an error rather hide than show
        row.unwrap_or((true, Vec::new()))
    }

    /// Probes not shown on the site, as chosen on the admin page.
    pub fn hidden_probes(&self) -> Vec<usize> {
        let q = "SELECT value FROM meta WHERE key='hide'";
        let bits: i64 = self.lock().conn.query_row(q, [], |r| r.get(0)).unwrap_or(0);
        (1..4).filter(|i| bits & (1 << i) != 0).collect()
    }

    /// The pit (0) is always shown.
    pub fn set_hidden_probes(&self, probes: &[usize]) -> Res<()> {
        let bits = probes.iter().filter(|i| (1..4).contains(*i)).fold(0i64, |b, i| b | (1 << i));
        self.lock().conn.execute("INSERT OR REPLACE INTO meta VALUES('hide', ?1)", [bits])?;
        Ok(())
    }

    /// Look of the whole site, as chosen on the admin page.
    pub fn theme(&self) -> &'static str {
        let q = "SELECT value FROM meta WHERE key='theme'";
        let n: i64 = self.lock().conn.query_row(q, [], |r| r.get(0)).unwrap_or(0);
        usize::try_from(n).ok().and_then(|n| THEMES.get(n)).unwrap_or(&THEMES[0])
    }

    /// False if there is no such theme.
    pub fn set_theme(&self, name: &str) -> Res<bool> {
        let Some(n) = THEMES.iter().position(|t| *t == name) else { return Ok(false) };
        self.lock().conn.execute("INSERT OR REPLACE INTO meta VALUES('theme', ?1)", [n as i64])?;
        Ok(true)
    }

    pub fn set_labels(&self, id: i64, labels: &[String]) -> Res<bool> {
        let json = serde_json::to_string(labels).unwrap_or_default();
        Ok(self.lock().conn.execute("UPDATE cooks SET labels=?2 WHERE id=?1", params![id, json])? > 0)
    }

    /// History of a cook, or `None` if there is no such (visible) cook.
    pub fn history(&self, id: i64, points: i64, hidden_too: bool) -> Res<Option<History>> {
        self.lock().flush()?;
        match &self.reader {
            Some(r) => read_history(&r.lock().unwrap_or_else(|e| e.into_inner()), id, points, hidden_too),
            None => read_history(&self.lock().conn, id, points, hidden_too),
        }
    }

    pub fn update(&self, id: i64, name: Option<&str>, notes: Option<&str>, hidden: Option<bool>) -> Res<bool> {
        let n = self.lock().conn.execute(
            "UPDATE cooks SET name=coalesce(?2,name), notes=coalesce(?3,notes), hidden=coalesce(?4,hidden) WHERE id=?1",
            params![id, name, notes, hidden],
        )?;
        Ok(n > 0)
    }

    /// Delete a finished cook. `None`: it is still going on.
    pub fn delete(&self, id: i64) -> Res<Option<bool>> {
        let mut g = self.lock();
        if g.current == Some(id) {
            return Ok(None);
        }
        let tx = g.conn.transaction()?;
        tx.execute("DELETE FROM samples WHERE cook=?1", [id])?;
        tx.execute("DELETE FROM marks WHERE cook=?1", [id])?;
        let n = tx.execute("DELETE FROM cooks WHERE id=?1", [id])?;
        tx.commit()?;
        Ok(Some(n > 0))
    }
}

fn read_history(conn: &Connection, id: i64, points: i64, hidden_too: bool) -> Res<Option<History>> {
    let span: Option<(i64, i64)> = conn
        .query_row("SELECT started,last FROM cooks WHERE id=?1 AND hidden<=?2", params![id, hidden_too], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let Some((a, b)) = span else { return Ok(None) };
    let step = if points <= 0 { 1 } else { ((b - a) / points + 1).max(1) };
    let mut h = History { step, ..Default::default() };
    let mut st = conn.prepare_cached(
        "SELECT (t/?2)*?2 b,avg(sp),avg(t0),avg(t1),avg(t2),avg(t3),avg(out),avg(fan),avg(servo)
             FROM samples WHERE cook=?1 GROUP BY b ORDER BY b",
    )?;
    let mut rows = st.query([id, step])?;
    while let Some(r) = rows.next()? {
        h.time.push(r.get(0)?);
        let cols = [&mut h.sp, &mut h.t0, &mut h.t1, &mut h.t2, &mut h.t3, &mut h.out, &mut h.fan, &mut h.servo];
        for (i, c) in cols.into_iter().enumerate() {
            // two decimals are plenty and keep the answer small
            c.push(r.get::<_, Option<f64>>(i + 1)?.map(|v| (v * 100.0).round() / 100.0));
        }
    }
    let mut st = conn.prepare_cached("SELECT minute,n FROM viewers WHERE minute BETWEEN ?1 AND ?2")?;
    let seen: HashMap<i64, i64> =
        st.query_map([a / 60 - 1, b / 60 + 1], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Res<_>>()?;
    h.viewers = h.time.iter().map(|t| seen.get(&(t / 60)).copied()).collect();
    Ok(Some(h))
}

/// The name to show for a probe.
pub fn label(labels: &[String], i: usize, device: &str) -> String {
    labels.get(i).filter(|l| !l.is_empty()).map_or(device, |l| l).to_string()
}

impl Inner {
    /// Start a cook, or go on with the last one after a restart or a break.
    fn start(&mut self, s: &Sample) -> Res<()> {
        self.flush()?;
        let ended: i64 =
            self.conn.query_row("SELECT value FROM meta WHERE key='ended'", [], |r| r.get(0)).optional()?.unwrap_or(0);
        let last: Option<(i64, i64)> = self
            .conn
            .query_row("SELECT id,last FROM cooks ORDER BY last DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let from = match last {
            Some((id, last)) if last >= ended && s.t - last <= GAP => {
                self.current = Some(id);
                last
            }
            _ => {
                let first = self.preroll.iter().find(|p| s.t - p.t <= PREROLL).map_or(s.t, |p| p.t);
                let json = serde_json::to_string(&self.names).unwrap_or_default();
                self.conn
                    .execute("INSERT INTO cooks(started,last,probes) VALUES(?1,?2,?3)", params![first, s.t, json])?;
                self.current = Some(self.conn.last_insert_rowid());
                0
            }
        };
        let id = self.current.unwrap_or_default();
        let pre = std::mem::take(&mut self.preroll);
        self.pending.extend(pre.into_iter().filter(|p| p.t > from && s.t - p.t <= PREROLL).map(|p| (id, p)));
        Ok(())
    }

    fn flush(&mut self) -> Res<()> {
        if self.pending.is_empty() && self.saved == self.seen {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        {
            let mut st = tx.prepare_cached("INSERT OR IGNORE INTO samples VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)")?;
            for (id, s) in &self.pending {
                let [a, b, c, d] = s.temps;
                st.execute(params![id, s.t, s.sp, a, b, c, d, s.out, s.fan, s.servo])?;
            }
            if let Some((id, s)) = self.pending.last() {
                tx.execute("UPDATE cooks SET last=max(last,?2) WHERE id=?1", params![id, s.t])?;
            }
            tx.execute("INSERT OR REPLACE INTO meta VALUES('seen', ?1)", [self.seen])?;
        }
        tx.commit()?;
        self.pending.clear();
        self.saved = self.seen;
        Ok(())
    }
}

/// Copy a live database into a new file and check the copy.
pub fn backup(from: &Path, to: &Path) -> Result<i64, String> {
    if to.exists() {
        return Err(format!("{} exists already", to.display()));
    }
    let run = || -> Res<(String, i64)> {
        let src = Connection::open_with_flags(from, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        src.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
        let c = Connection::open_with_flags(to, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok((
            c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?,
            c.query_row("SELECT count(*) FROM samples", [], |r| r.get(0))?,
        ))
    };
    match run().map_err(|e| e.to_string())? {
        (ok, n) if ok == "ok" => Ok(n),
        (bad, _) => Err(bad),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: i64, pit: f64) -> Sample {
        Sample { t, sp: Some(107.0), temps: [Some(pit), None, None, Some(60.0)], ..Default::default() }
    }

    fn feed(st: &Store, r: std::ops::Range<i64>, pit: f64) {
        for t in r {
            st.feed(s(t, pit)).unwrap();
        }
    }

    #[test]
    fn cooks_start_hot_and_end_cold() {
        let st = Store::memory();
        feed(&st, 10_000..13_000, 20.0);
        assert!(st.cooks(true).unwrap().is_empty(), "a hot ambient probe is not a cook");
        feed(&st, 13_000..14_000, 110.0);
        let c = st.cooks(true).unwrap();
        assert_eq!((c.len(), c[0].started, c[0].last, c[0].current), (1, 11_200, 13_999, true));
        assert_eq!(st.delete(c[0].id).unwrap(), None, "not while it goes on");
        feed(&st, 14_000..18_000, 20.0);
        assert!(!st.cooks(true).unwrap()[0].current);
        feed(&st, 18_000..18_100, 110.0);
        let c = st.cooks(true).unwrap();
        assert_eq!(c.len(), 2, "lit again is a new cook");
        assert!(c[0].started > c[1].last);
        assert_eq!(st.delete(c[1].id).unwrap(), Some(true));
        assert!(st.history(c[1].id, 0, true).unwrap().is_none());
    }

    #[test]
    fn restart_continues_and_ignores_known_samples() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("s.db");
        let st = Store::open(&db).unwrap();
        feed(&st, 1_000..2_000, 110.0);
        st.flush().unwrap();
        drop(st);
        let st = Store::open(&db).unwrap();
        assert_eq!(st.seen(), 1_999);
        feed(&st, 1_500..2_500, 110.0);
        let c = st.cooks(true).unwrap();
        assert_eq!((c.len(), c[0].last), (1, 2_499));
        assert_eq!(st.history(c[0].id, 0, false).unwrap().unwrap().time.len(), 1_500);
        assert!(st.history(c[0].id, 100, false).unwrap().unwrap().time.len() <= 101);
        feed(&st, 40_000..40_010, 110.0);
        assert_eq!(st.cooks(true).unwrap().len(), 2, "a long break is a new cook");
        let copy = dir.path().join("copy.db");
        assert_eq!(backup(&db, &copy).unwrap(), 1_510);
        assert!(backup(&db, &copy).is_err(), "never overwrites");
    }

    #[test]
    fn given_names() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("s.db");
        // a database from before the names could be changed
        let old = Connection::open(&db).unwrap();
        old.execute_batch(SCHEMA).unwrap();
        old.execute("INSERT INTO cooks(name,started,last,probes) VALUES('x',900,999,'[\"BGE\",\"Food\"]')", [])
            .unwrap();
        drop(old);
        let st = Store::open(&db).unwrap();
        assert_eq!(st.cooks(true).unwrap()[0].probes, ["BGE", "Food"]);
        assert!(st.set_labels(1, &["".into(), "Kinkku".into()]).unwrap());
        feed(&st, 1_000..1_010, 110.0);
        st.set_names(vec!["Pit".into(), "Probe".into()]).unwrap();
        let c = &Store::open(&db).unwrap().cooks(true).unwrap()[0];
        assert_eq!(
            (&c.probes[..], &c.device_probes[..]),
            (&["Pit".into(), "Kinkku".into()][..], &["Pit".into(), "Probe".into()][..])
        );
        assert_eq!(st.current_view().1, ["", "Kinkku"]);
        // the next cook starts with the device's own names
        feed(&st, 90_000..90_010, 110.0);
        assert_eq!(st.cooks(true).unwrap()[0].probes, ["Pit", "Probe"]);
    }

    #[test]
    fn restart_knows_the_cook_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("s.db");
        let st = Store::open(&db).unwrap();
        feed(&st, 1_000..2_000, 110.0);
        st.update(1, None, None, Some(true)).unwrap();
        feed(&st, 2_000..2_600, 30.0);
        st.flush().unwrap();
        drop(st);
        let st = Store::open(&db).unwrap();
        assert!(st.current_view().0, "hidden before the first sample");
        assert_eq!(st.delete(1).unwrap(), None);
        feed(&st, 2_600..3_000, 30.0);
        assert_eq!(st.cooks(true).unwrap()[0].last, 2_999, "cooling is stored");
        feed(&st, 3_000..6_000, 30.0);
        st.flush().unwrap();
        assert!(!Store::open(&db).unwrap().cooks(true).unwrap()[0].current, "ended stays ended");
    }

    #[test]
    fn viewers_in_the_history() {
        let st = Store::memory();
        feed(&st, 6000..6240, 100.0);
        for (t, n) in [(6061, 2), (6075, 5), (6110, 3), (6125, 0)] {
            st.count_viewers(t, n).unwrap();
        }
        let h = st.history(1, 0, false).unwrap().unwrap();
        let at = |t: i64| h.viewers[h.time.iter().position(|x| *x == t).unwrap()];
        assert_eq!(h.viewers.len(), h.time.len());
        assert_eq!((at(6050), at(6060), at(6119), at(6120), at(6200)), (None, Some(5), Some(5), Some(0), None));
    }

    #[test]
    fn hidden_cooks() {
        let st = Store::memory();
        feed(&st, 1_000..1_010, 110.0);
        let id = st.cooks(true).unwrap()[0].id;
        assert!(!st.current_view().0);
        assert!(st.update(id, Some("Pulled pork"), None, Some(true)).unwrap());
        assert!(st.current_view().0 && st.cooks(false).unwrap().is_empty());
        assert!(st.history(id, 0, false).unwrap().is_none() && st.history(id, 0, true).unwrap().is_some());
        assert_eq!(st.cooks(true).unwrap()[0].name, "Pulled pork");
        assert!(!st.update(99, Some("x"), None, None).unwrap());
    }
}
