use crate::changes::Event;
use crate::devices::{Found, mac_text};
use crate::net::{Bytes, Kind, Unsaved};
use crate::security::{Alert, Finding};
use crate::power::Source;
use crate::settings::Settings;
use crate::tokens::{Call, Mark, Used};
use chrono::{Datelike, Days, Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::Serialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;

/// Averages over a short stretch, usually ten seconds. `None` means the sensor gave nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Point {
    /// Milliseconds since 1970.
    pub t: i64,
    pub total_w: Option<f64>,
    pub cpu_w: Option<f64>,
    pub gpu_w: Option<f64>,
    pub cpu_pct: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub ram_pct: Option<f64>,
    pub gpu_temp: Option<f64>,
    pub read_bps: Option<f64>,
    pub write_bps: Option<f64>,
    pub down_bps: Option<f64>,
    pub up_bps: Option<f64>,
    pub cpu_temp: Option<f64>,
}

pub struct Row {
    pub point: Point,
    pub secs: f64,
    pub min_w: Option<f64>,
    pub max_w: Option<f64>,
    pub wall: bool,
    pub wh: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub min_w: Option<f64>,
    pub avg_w: Option<f64>,
    pub max_w: Option<f64>,
    pub secs: f64,
    /// True when every second of it came from a wall meter.
    pub measured: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct History {
    pub bucket_ms: i64,
    pub points: Vec<Point>,
    pub stats: Stats,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Energy {
    pub wh: f64,
    pub secs: f64,
    pub source: Source,
}

impl Energy {
    pub fn new(est_wh: f64, wall_wh: f64, secs: f64) -> Self {
        let source = match (secs > 0.0, est_wh > 0.0) {
            (false, _) => Source::Unavailable,
            (true, true) => Source::Estimated,
            (true, false) => Source::Measured,
        };
        Self { wh: est_wh + wall_wh, secs, source }
    }
}

#[derive(Debug, Serialize)]
pub struct EnergyPeriods {
    pub today: Energy,
    pub week: Energy,
    pub month: Energy,
}

pub struct Db(Connection);

const COLUMNS: [&str; 12] = [
    "total_w", "cpu_w", "gpu_w", "cpu_pct", "gpu_pct", "ram_pct", "gpu_temp", "read_bps", "write_bps", "down_bps",
    "up_bps", "cpu_temp",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppDays {
    pub name: String,
    pub path: Option<String>,
    pub bytes: Bytes,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Device {
    pub mac: String,
    pub ips: Vec<String>,
    pub name: Option<String>,
    pub first_seen: i64,
    pub last_seen: i64,
    /// Seen in the five minutes before the latest scan, or since. A sleeping phone doesn't answer every time.
    pub here: bool,
    /// First seen in the day before the latest scan. The first scan ever has nothing to compare with.
    pub new: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Destination {
    pub name: String,
    pub path: Option<String>,
    pub ip: String,
    pub kind: String,
    pub host: Option<String>,
    pub bytes: Bytes,
    pub count: u32,
    pub first: i64,
    pub last: i64,
    #[serde(skip)]
    all: u32,
}

impl Destination {
    pub fn new(name: &str, path: Option<&str>, ip: IpAddr, kind: Kind, host: Option<String>, first: i64, last: i64) -> Self {
        let bytes = Bytes::default();
        Self { name: name.into(), path: path.map(Into::into), ip: ip.to_string(), kind: kind.text().into(), host, bytes, count: 0, first, last, all: 0 }
    }
}

pub struct Upload {
    pub name: String,
    pub path: Option<String>,
    pub today: u64,
    pub usual: u64,
    pub days: u32,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(c: Connection) -> Result<Self> {
        c.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS samples (
                 ts INTEGER PRIMARY KEY, secs REAL NOT NULL, wall INTEGER NOT NULL,
                 min_w REAL, max_w REAL,
                 total_w REAL, cpu_w REAL, gpu_w REAL, cpu_pct REAL, gpu_pct REAL,
                 ram_pct REAL, gpu_temp REAL, read_bps REAL, write_bps REAL);
             CREATE TABLE IF NOT EXISTS energy_daily (
                 day TEXT PRIMARY KEY, est_wh REAL NOT NULL, wall_wh REAL NOT NULL, secs REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS traffic_daily (
                 day TEXT NOT NULL, app TEXT NOT NULL, name TEXT NOT NULL, down INTEGER NOT NULL, up INTEGER NOT NULL,
                 PRIMARY KEY (day, app));
             CREATE TABLE IF NOT EXISTS destinations (
                 day TEXT NOT NULL, app TEXT NOT NULL, name TEXT NOT NULL, ip TEXT NOT NULL, kind TEXT NOT NULL, host TEXT,
                 down INTEGER NOT NULL, up INTEGER NOT NULL, count INTEGER NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL,
                 PRIMARY KEY (day, app, ip, kind));
             CREATE INDEX IF NOT EXISTS destinations_ip ON destinations (ip, app, kind);
             CREATE TABLE IF NOT EXISTS baseline (kind TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (kind, key));
             CREATE TABLE IF NOT EXISTS alerts (
                 key TEXT PRIMARY KEY, first INTEGER NOT NULL, last INTEGER NOT NULL, dismissed INTEGER NOT NULL, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS devices (
                 mac TEXT PRIMARY KEY, ips TEXT NOT NULL, name TEXT, first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS changes (key TEXT PRIMARY KEY, t INTEGER NOT NULL, json TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS scans (ts INTEGER PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS ai_files (path TEXT PRIMARY KEY, at INTEGER NOT NULL, model TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS ai_calls (
                 id TEXT PRIMARY KEY, day TEXT NOT NULL, tool TEXT NOT NULL, model TEXT NOT NULL, input INTEGER NOT NULL, write5 INTEGER NOT NULL,
                 write1 INTEGER NOT NULL, read INTEGER NOT NULL, output INTEGER NOT NULL, fast INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);",
        )?;
        // Version 0.1 had no traffic columns.
        if c.prepare("SELECT down_bps FROM samples").is_err() {
            c.execute_batch("ALTER TABLE samples ADD COLUMN down_bps REAL; ALTER TABLE samples ADD COLUMN up_bps REAL;")?;
        }
        if c.prepare("SELECT cpu_temp FROM samples").is_err() {
            c.execute_batch("ALTER TABLE samples ADD COLUMN cpu_temp REAL;")?;
        }
        Ok(Self(c))
    }

    pub fn insert(&mut self, r: &Row, day: NaiveDate) -> Result<()> {
        let p = &r.point;
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO samples VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
            params![
                p.t, r.secs, r.wall, r.min_w, r.max_w, p.total_w, p.cpu_w, p.gpu_w, p.cpu_pct, p.gpu_pct,
                p.ram_pct, p.gpu_temp, p.read_bps, p.write_bps, p.down_bps, p.up_bps, p.cpu_temp
            ],
        )?;
        if p.total_w.is_some() {
            let (est, wall) = if r.wall { (0.0, r.wh) } else { (r.wh, 0.0) };
            tx.execute(
                "INSERT INTO energy_daily VALUES (?1,?2,?3,?4) ON CONFLICT(day) DO UPDATE SET
                 est_wh = est_wh + excluded.est_wh, wall_wh = wall_wh + excluded.wall_wh, secs = secs + excluded.secs",
                params![day.to_string(), est, wall, r.secs],
            )?;
        }
        tx.commit()
    }

    /// About 300 points, each weighted by the time it covers.
    pub fn history(&self, from: i64, to: i64) -> Result<History> {
        let bucket = ((to - from) / 300).max(10_000);
        let averages = COLUMNS
            .map(|c| format!("sum({c} * secs) / sum(CASE WHEN {c} IS NOT NULL THEN secs END)"))
            .join(", ");
        let points = self
            .0
            .prepare(&format!(
                "SELECT ts / ?3 * ?3 AS b, {averages} FROM samples WHERE ts >= ?1 AND ts <= ?2 GROUP BY b ORDER BY b"
            ))?
            .query_map([from, to, bucket], |r| {
                Ok(Point {
                    t: r.get(0)?,
                    total_w: r.get(1)?,
                    cpu_w: r.get(2)?,
                    gpu_w: r.get(3)?,
                    cpu_pct: r.get(4)?,
                    gpu_pct: r.get(5)?,
                    ram_pct: r.get(6)?,
                    gpu_temp: r.get(7)?,
                    read_bps: r.get(8)?,
                    write_bps: r.get(9)?,
                    down_bps: r.get(10)?,
                    up_bps: r.get(11)?,
                    cpu_temp: r.get(12)?,
                })
            })?
            .collect::<Result<_>>()?;
        let stats = self.0.query_row(
            "SELECT min(min_w), sum(total_w * secs) / sum(secs), max(max_w), coalesce(sum(secs), 0), coalesce(min(wall), 0)
             FROM samples WHERE ts >= ?1 AND ts <= ?2 AND total_w IS NOT NULL",
            [from, to],
            |r| Ok(Stats { min_w: r.get(0)?, avg_w: r.get(1)?, max_w: r.get(2)?, secs: r.get(3)?, measured: r.get(4)? }),
        )?;
        Ok(History { bucket_ms: bucket, points, stats })
    }

    /// Average and highest saved value of every column, in the order of `COLUMNS`.
    pub fn summary(&self, from: i64, to: i64) -> Result<Vec<(Option<f64>, Option<f64>)>> {
        let columns = COLUMNS.map(|c| format!("sum({c} * secs) / sum(CASE WHEN {c} IS NOT NULL THEN secs END), max({c})")).join(", ");
        self.0.query_row(&format!("SELECT {columns} FROM samples WHERE ts >= ?1 AND ts < ?2"), [from, to], |r| {
            (0..COLUMNS.len()).map(|i| Ok((r.get(i * 2)?, r.get(i * 2 + 1)?))).collect()
        })
    }

    /// The average before and after a change, over moments when the PC was equally busy. Otherwise a day of games
    /// would look like a fault. None when the two sides have too little in common. `gap` is from, start, end, to.
    pub fn same_load(&self, column: &str, load: &str, gap: (i64, i64, i64, i64)) -> Result<Option<(f64, f64)>> {
        let bands: Vec<(f64, f64, f64, f64)> = self
            .0
            .prepare(&format!(
                "SELECT total(secs) FILTER (WHERE ts < ?2), total({column} * secs) FILTER (WHERE ts < ?2),
                 total(secs) FILTER (WHERE ts >= ?3), total({column} * secs) FILTER (WHERE ts >= ?3)
                 FROM samples WHERE ts >= ?1 AND ts < ?4 AND {column} IS NOT NULL AND {load} IS NOT NULL GROUP BY min(CAST({load} / 10 AS INTEGER), 9)"
            ))?
            .query_map([gap.0, gap.1, gap.2, gap.3], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_>>()?;
        let (mut weight, mut before, mut after) = (0.0, 0.0, 0.0);
        for (b, b_sum, a, a_sum) in bands.into_iter().filter(|(b, _, a, _)| b.min(*a) >= 300.0) {
            let w = b.min(a);
            weight += w;
            before += b_sum / b * w;
            after += a_sum / a * w;
        }
        Ok((weight >= 1800.0).then(|| (before / weight, after / weight)))
    }

    /// The same for moments when nothing much was going on, which shows what new background programs add.
    pub fn quiet(&self, column: &str, gap: (i64, i64, i64, i64)) -> Result<Option<(f64, f64)>> {
        let side = |from: i64, to: i64| {
            self.0.query_row(
                &format!("SELECT total({column} * secs), total(secs) FROM samples WHERE ts >= ?1 AND ts < ?2 AND {column} IS NOT NULL AND cpu_pct < 30 AND coalesce(gpu_pct, 0) < 15"),
                [from, to],
                |r| Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?)),
            )
        };
        let (b, a) = (side(gap.0, gap.1)?, side(gap.2, gap.3)?);
        Ok((b.1.min(a.1) >= 1800.0).then(|| (b.0 / b.1, a.0 / a.1)))
    }

    /// What is already there stays as it was first noted. Everything from before `oldest` goes.
    pub fn add_events(&mut self, found: &[Event], oldest: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        for e in found {
            let json = serde_json::to_string(e).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
            tx.execute("INSERT OR IGNORE INTO changes VALUES (?1,?2,?3)", params![e.key, e.t, json])?;
        }
        tx.execute("DELETE FROM changes WHERE t < ?1", [oldest])?;
        tx.commit()
    }

    /// Newest first.
    pub fn events(&self, from: i64) -> Result<Vec<Event>> {
        let rows = self.0.prepare("SELECT json FROM changes WHERE t >= ?1 ORDER BY t DESC, key")?.query_map([from], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>>>()?;
        Ok(rows.iter().filter_map(|j| serde_json::from_str(j).ok()).collect())
    }

    /// Average CPU temperature and load, over the moments that have both.
    pub fn cpu(&self, from: i64) -> Result<Option<(f64, f64)>> {
        self.0.query_row(
            "SELECT sum(cpu_temp * secs) / sum(secs), sum(cpu_pct * secs) / sum(secs) FROM samples WHERE ts >= ?1 AND cpu_temp IS NOT NULL AND cpu_pct IS NOT NULL",
            [from],
            |r| Ok(r.get::<_, Option<f64>>(0)?.zip(r.get(1)?)),
        )
    }

    /// `unsaved` is the estimated Wh, wall Wh and seconds not yet written to a row.
    pub fn energy(&self, today: NaiveDate, unsaved: (f64, f64, f64)) -> Result<EnergyPeriods> {
        let since = |day: NaiveDate| {
            self.0.query_row(
                "SELECT coalesce(sum(est_wh), 0), coalesce(sum(wall_wh), 0), coalesce(sum(secs), 0)
                 FROM energy_daily WHERE day >= ?1 AND day <= ?2",
                [day.to_string(), today.to_string()],
                |r| {
                    let (est, wall, secs) = unsaved;
                    Ok(Energy::new(r.get::<_, f64>(0)? + est, r.get::<_, f64>(1)? + wall, r.get::<_, f64>(2)? + secs))
                },
            )
        };
        Ok(EnergyPeriods {
            today: since(today)?,
            week: since(today - Days::new(today.weekday().num_days_from_monday() as u64))?,
            month: since(today - Days::new(today.day0() as u64))?,
        })
    }

    pub fn add_traffic(&mut self, day: NaiveDate, now: i64, t: &Unsaved) -> Result<()> {
        let tx = self.0.transaction()?;
        {
            let mut add = tx.prepare(
                "INSERT INTO traffic_daily VALUES (?1,?2,?3,?4,?5) ON CONFLICT(day, app) DO UPDATE SET
                 down = down + excluded.down, up = up + excluded.up",
            )?;
            let day = day.to_string();
            // The whole PC is kept under an empty app name.
            add.execute(params![day, "", "", t.total.down as i64, t.total.up as i64])?;
            for (key, (name, b)) in &t.apps {
                add.execute(params![day, key, name, b.down as i64, b.up as i64])?;
            }
            let mut add = tx.prepare(
                "INSERT INTO destinations VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10) ON CONFLICT(day, app, ip, kind) DO UPDATE SET
                 host = coalesce(excluded.host, host), down = down + excluded.down, up = up + excluded.up,
                 count = count + excluded.count, last = excluded.last",
            )?;
            for ((app, ip, kind), v) in &t.places {
                add.execute(params![day, app, v.name, ip.to_string(), kind.text(), v.host, v.bytes.down as i64, v.bytes.up as i64, v.count, now])?;
            }
        }
        tx.commit()
    }

    /// Every day and app, for the report. The whole PC has an empty app.
    pub fn traffic_days(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<(String, AppDays)>> {
        self.0
            .prepare("SELECT day, app, name, down, up FROM traffic_daily WHERE day BETWEEN ?1 AND ?2 ORDER BY day, app <> '', down + up DESC")?
            .query_map([from.to_string(), to.to_string()], |r| {
                let bytes = Bytes { down: r.get::<_, i64>(3)? as u64, up: r.get::<_, i64>(4)? as u64 };
                Ok((r.get(0)?, AppDays { path: r.get(1)?, name: r.get(2)?, bytes }))
            })?
            .collect()
    }

    /// Whole PC and each app over these days, biggest first.
    pub fn traffic(&self, from: NaiveDate, to: NaiveDate) -> Result<(Bytes, Vec<AppDays>)> {
        let mut apps: Vec<AppDays> = self
            .0
            .prepare("SELECT app, name, sum(down), sum(up) FROM traffic_daily WHERE day BETWEEN ?1 AND ?2 GROUP BY app ORDER BY sum(down) + sum(up) DESC")?
            .query_map([from.to_string(), to.to_string()], |r| {
                let key: String = r.get(0)?;
                let bytes = Bytes { down: r.get::<_, i64>(2)? as u64, up: r.get::<_, i64>(3)? as u64 };
                Ok(AppDays { name: r.get(1)?, path: Some(key), bytes })
            })?
            .collect::<Result<_>>()?;
        let whole = apps.iter().position(|a| a.path.as_deref() == Some("")).map(|i| apps.remove(i).bytes);
        for a in &mut apps {
            a.path.take_if(|p| *p == a.name);
        }
        Ok((whole.unwrap_or_default(), apps))
    }

    /// Servers contacted over these days, biggest first, and how many there are in all.
    pub fn destinations(&self, from: NaiveDate, to: NaiveDate, limit: u32) -> Result<(Vec<Destination>, u32)> {
        let list: Vec<Destination> = self
            .0
            .prepare(
                "SELECT app, name, ip, kind, max(host), sum(down), sum(up), sum(count),
                     (SELECT min(first) FROM destinations e WHERE e.ip = d.ip AND e.app = d.app AND e.kind = d.kind), max(last), count(*) OVER ()
                 FROM destinations d WHERE day BETWEEN ?1 AND ?2 GROUP BY app, ip, kind ORDER BY sum(down) + sum(up) DESC LIMIT ?3",
            )?
            .query_map(params![from.to_string(), to.to_string(), limit], |r| {
                let app: String = r.get(0)?;
                let name: String = r.get(1)?;
                Ok(Destination {
                    path: Some(app).filter(|a| *a != name),
                    name,
                    ip: r.get(2)?,
                    kind: r.get(3)?,
                    host: r.get(4)?,
                    bytes: Bytes { down: r.get::<_, i64>(5)? as u64, up: r.get::<_, i64>(6)? as u64 },
                    count: r.get(7)?,
                    first: r.get(8)?,
                    last: r.get(9)?,
                    all: r.get(10)?,
                })
            })?
            .collect::<Result<_>>()?;
        let all = list.first().map_or(0, |d| d.all);
        Ok((list, all))
    }

    /// Data sent today by each app, and its average on the earlier days it was used.
    pub fn uploads(&self, today: NaiveDate) -> Result<Vec<Upload>> {
        self.0
            .prepare(
                "SELECT app, name, sum(CASE WHEN day = ?1 THEN up ELSE 0 END), avg(CASE WHEN day < ?1 THEN up END), sum(day < ?1)
                 FROM traffic_daily WHERE app <> '' GROUP BY app",
            )?
            .query_map([today.to_string()], |r| {
                let (app, name): (String, String) = (r.get(0)?, r.get(1)?);
                Ok(Upload {
                    path: Some(app).filter(|a| *a != name),
                    name,
                    today: r.get::<_, i64>(2)? as u64,
                    usual: r.get::<_, Option<f64>>(3)?.unwrap_or(0.0) as u64,
                    days: r.get(4)?,
                })
            })?
            .collect()
    }

    /// What was there last time, by key. Empty before the first look.
    pub fn baseline(&self, kind: &str) -> Result<HashMap<String, String>> {
        self.0
            .prepare("SELECT key, value FROM baseline WHERE kind = ?1")?
            .query_map([kind], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }

    pub fn save_baseline(&mut self, kind: &str, now: &HashMap<String, String>) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM baseline WHERE kind = ?1", [kind])?;
        for (key, value) in now {
            tx.execute("INSERT INTO baseline VALUES (?1,?2,?3)", params![kind, key, value])?;
        }
        tx.commit()
    }

    /// An alert the user marked as fine stays that way, even when it is found again.
    pub fn save_alerts(&mut self, now: i64, found: &[Finding]) -> Result<()> {
        let tx = self.0.transaction()?;
        for f in found {
            let json = serde_json::to_string(f).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
            tx.execute(
                "INSERT INTO alerts VALUES (?1,?2,?2,0,?3) ON CONFLICT(key) DO UPDATE SET last = excluded.last, json = excluded.json",
                params![f.key, now, json],
            )?;
        }
        tx.commit()
    }

    pub fn delete_alert(&mut self, key: &str) -> Result<()> {
        self.0.execute("DELETE FROM alerts WHERE key = ?1", [key]).map(drop)
    }

    pub fn alerts(&self) -> Result<Vec<Alert>> {
        let rows: Vec<(i64, i64, bool, String)> = self
            .0
            .prepare("SELECT first, last, dismissed, json FROM alerts ORDER BY first DESC")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_>>()?;
        // A row from another version that no longer reads is left out rather than breaking the page.
        Ok(rows
            .into_iter()
            .filter_map(|(first, last, dismissed, json)| Some(Alert { finding: serde_json::from_str(&json).ok()?, first, last, dismissed }))
            .collect())
    }

    pub fn dismiss_alert(&self, key: &str, dismissed: bool) -> Result<()> {
        self.0.execute("UPDATE alerts SET dismissed = ?2 WHERE key = ?1", params![key, dismissed]).map(drop)
    }

    /// Every day with recorded energy: the day, watt hours, seconds, and whether a smart plug measured it.
    pub fn energy_days(&self) -> Result<Vec<(String, f64, f64, bool)>> {
        self.0
            .prepare("SELECT day, est_wh + wall_wh, secs, wall_wh > est_wh FROM energy_daily ORDER BY day")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect()
    }

    pub fn save_devices(&mut self, found: &[Found], now: i64, scan: bool) -> Result<()> {
        let tx = self.0.transaction()?;
        // Between scans Windows may know only some of a device's addresses, so the scanned ones are kept.
        let replace: bool = scan || !tx.query_row("SELECT EXISTS (SELECT 1 FROM scans)", [], |r| r.get(0))?;
        if scan {
            tx.execute("INSERT OR REPLACE INTO scans VALUES (?1)", [now])?;
            // Only the first and the latest are ever needed.
            tx.execute("DELETE FROM scans WHERE ts <> (SELECT min(ts) FROM scans) AND ts <> ?1", [now])?;
        }
        for f in found {
            let ips = f.ips.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
            // Without a scan there is no name to learn, so a known one is kept.
            tx.execute(
                "INSERT INTO devices VALUES (?1,?2,?3,?4,?4) ON CONFLICT(mac) DO UPDATE SET
                 ips = CASE WHEN ?5 THEN excluded.ips ELSE ips END, name = coalesce(excluded.name, name), last_seen = excluded.last_seen",
                params![mac_text(&f.mac), ips, f.name, now, replace],
            )?;
        }
        tx.commit()
    }

    /// All devices ever seen, and when the latest scan was.
    pub fn devices(&self) -> Result<(Vec<Device>, Option<i64>)> {
        const MINUTE: i64 = 60_000;
        let (first, latest): (Option<i64>, Option<i64>) = self.0.query_row("SELECT min(ts), max(ts) FROM scans", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let devices = self
            .0
            .prepare("SELECT mac, ips, name, first_seen, last_seen FROM devices ORDER BY first_seen")?
            .query_map([], |r| {
                let (first_seen, last_seen): (i64, i64) = (r.get(3)?, r.get(4)?);
                Ok(Device {
                    mac: r.get(0)?,
                    ips: r.get::<_, String>(1)?.split_whitespace().map(String::from).collect(),
                    name: r.get(2)?,
                    first_seen,
                    last_seen,
                    here: latest.is_none_or(|t| last_seen >= t - 5 * MINUTE),
                    new: first.zip(latest).is_some_and(|(first, latest)| first_seen > first && first_seen > latest - 1440 * MINUTE),
                })
            })?
            .collect::<Result<_>>()?;
        Ok((devices, latest))
    }

    /// Removes old samples and traffic days. Daily energy totals stay until the user deletes the history.
    pub fn prune(&self, now: i64, days: u32) -> Result<()> {
        self.0.execute("DELETE FROM samples WHERE ts < ?1", [now - days as i64 * 86_400_000])?;
        let first = Local::now().date_naive() - Days::new(days as u64);
        self.0.execute("DELETE FROM alerts WHERE last < ?1 AND dismissed = 0", [now - days as i64 * 86_400_000])?;
        self.0.execute("DELETE FROM destinations WHERE day < ?1", [first.to_string()])?;
        self.0.execute("DELETE FROM traffic_daily WHERE day < ?1", [first.to_string()]).map(drop)
    }

    pub fn ai_marks(&self) -> Result<HashMap<String, Mark>> {
        self.0.prepare("SELECT path, at, model FROM ai_files")?.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?.collect()
    }

    /// Saves both or neither, so nothing is skipped after a crash.
    pub fn save_ai(&mut self, calls: &[Call], file: Option<(&str, &Mark)>) -> Result<()> {
        let tx = self.0.transaction()?;
        {
            // An answer is noted several times while it grows. The longest is the whole one.
            let mut add = tx.prepare(
                "INSERT INTO ai_calls VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(id) DO UPDATE SET
                 input = excluded.input, write5 = excluded.write5, write1 = excluded.write1, read = excluded.read, output = excluded.output
                 WHERE excluded.output > output",
            )?;
            for c in calls {
                add.execute(params![c.id, c.day, c.tool, c.model, c.input, c.write5, c.write1, c.read, c.output, c.fast])?;
            }
        }
        if let Some((path, (at, model))) = file {
            tx.execute("INSERT OR REPLACE INTO ai_files VALUES (?1,?2,?3)", params![path, at, model])?;
        }
        tx.commit()
    }

    /// By day, tool and model, and apart where the price differs.
    pub fn ai_used(&self) -> Result<Vec<Used>> {
        self.0
            .prepare(
                "SELECT day, tool, model, fast, (input + write5 + write1 + read > 100000) + (input + write5 + write1 + read > 272000) AS long,
                 count(*), sum(input), sum(write5), sum(write1), sum(read), sum(output) FROM ai_calls GROUP BY 1, 2, 3, 4, 5 ORDER BY 1, 2, 3",
            )?
            .query_map([], |r| {
                Ok(Used { day: r.get(0)?, tool: r.get(1)?, model: r.get(2)?, fast: r.get(3)?, long: r.get(4)?, calls: r.get(5)?, input: r.get(6)?, write5: r.get(7)?, write1: r.get(8)?, read: r.get(9)?, output: r.get(10)?, cost: None })
            })?
            .collect()
    }

    pub fn clear(&self) -> Result<()> {
        self.0.execute_batch("DELETE FROM samples; DELETE FROM ai_files; DELETE FROM ai_calls; DELETE FROM energy_daily; DELETE FROM traffic_daily; DELETE FROM destinations; DELETE FROM baseline; DELETE FROM alerts; DELETE FROM changes; DELETE FROM devices; DELETE FROM scans; VACUUM;")
    }

    pub fn settings(&self) -> Result<Settings> {
        let json: Option<String> =
            self.0.query_row("SELECT json FROM settings WHERE id = 1", [], |r| r.get(0)).optional()?;
        Ok(json
            .and_then(|j| serde_json::from_str::<Settings>(&j).ok())
            .filter(|s| s.validate().is_ok())
            .unwrap_or_default())
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let json = serde_json::to_string(s).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
        self.0.execute("INSERT OR REPLACE INTO settings VALUES (1, ?1)", [json]).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Visit;

    const NONE: (f64, f64, f64) = (0.0, 0.0, 0.0);

    fn db() -> Db {
        Db::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn row(t: i64, secs: f64, w: Option<f64>, wall: bool, wh: f64) -> Row {
        Row { point: Point { t, total_w: w, ..Default::default() }, secs, min_w: w.map(|w| w - 5.0), max_w: w.map(|w| w + 50.0), wall, wh }
    }

    #[test]
    fn averages_by_time_and_keeps_extremes() {
        let mut d = db();
        d.insert(&row(1000, 9.0, Some(100.0), false, 1.0), day("2026-12-29")).unwrap();
        d.insert(&row(1005, 1.0, Some(200.0), false, 1.0), day("2026-12-29")).unwrap();
        let h = d.history(900, 1100).unwrap();
        assert_eq!(h.points.len(), 1);
        assert!((h.points[0].total_w.unwrap() - 110.0).abs() < 1e-9);
        assert_eq!((h.stats.min_w, h.stats.max_w), (Some(95.0), Some(250.0)));
        assert!((h.stats.avg_w.unwrap() - 110.0).abs() < 1e-9);
        assert!(!h.stats.measured);
    }

    #[test]
    fn empty_period_has_no_points_and_no_numbers() {
        let h = db().history(0, 3600).unwrap();
        assert!(h.points.is_empty());
        assert_eq!(h.stats, Stats::default());
        assert_eq!(db().energy(day("2026-12-29"), NONE).unwrap().today.source, Source::Unavailable);
    }

    #[test]
    fn missing_sensor_stays_missing() {
        let mut d = db();
        d.insert(&row(1000, 10.0, None, false, 0.0), day("2026-12-29")).unwrap();
        assert_eq!(d.history(0, 2000).unwrap().points[0].total_w, None);
        assert_eq!(d.energy(day("2026-12-29"), NONE).unwrap().today.secs, 0.0);
    }

    #[test]
    fn energy_periods_follow_the_calendar() {
        let mut d = db();
        // 2026-12-29 is a Tuesday: the week starts on the 28th.
        for (i, (on, wh)) in [("2026-11-30", 1.0), ("2026-12-01", 2.0), ("2026-12-27", 4.0), ("2026-12-28", 8.0), ("2026-12-29", 16.0)]
            .into_iter()
            .enumerate()
        {
            d.insert(&row(i as i64, 10.0, Some(50.0), true, wh), day(on)).unwrap();
        }
        let e = d.energy(day("2026-12-29"), NONE).unwrap();
        assert_eq!((e.today.wh, e.week.wh, e.month.wh), (16.0, 24.0, 30.0));
        let live = d.energy(day("2026-12-29"), (0.0, 0.5, 3.0)).unwrap();
        assert_eq!((live.today.wh, live.today.secs, live.month.wh), (16.5, 13.0, 30.5));
        assert_eq!(e.month.source, Source::Measured);
        d.insert(&row(99, 10.0, Some(50.0), false, 1.0), day("2026-12-29")).unwrap();
        assert_eq!(d.energy(day("2026-12-29"), NONE).unwrap().today.source, Source::Estimated);
    }

    #[test]
    fn prune_keeps_energy_and_clear_removes_all() {
        let mut d = db();
        let now = 100 * 86_400_000;
        d.insert(&row(0, 10.0, Some(50.0), false, 3.0), day("2026-12-29")).unwrap();
        d.insert(&row(now, 10.0, Some(50.0), false, 3.0), day("2026-12-29")).unwrap();
        d.prune(now, 7).unwrap();
        assert_eq!(d.history(0, now).unwrap().stats.secs, 10.0);
        assert_eq!(d.energy(day("2026-12-29"), NONE).unwrap().today.wh, 6.0);
        d.clear().unwrap();
        assert!(d.history(0, now).unwrap().points.is_empty());
        assert_eq!(d.energy(day("2026-12-29"), NONE).unwrap().today.wh, 0.0);
    }

    #[test]
    fn traffic_adds_up_by_app_and_day() {
        let mut d = db();
        let some = |down, up| Unsaved {
            total: Bytes { down: down * 2, up },
            apps: [(r"C:\a.exe".to_string(), ("a.exe".to_string(), Bytes { down, up })), ("Windows".into(), ("Windows".into(), Bytes { down: 1, up: 0 }))].into(),
            ..Default::default()
        };
        d.add_traffic(day("2026-12-28"), 1, &some(100, 5)).unwrap();
        d.add_traffic(day("2026-12-29"), 2, &some(10, 1)).unwrap();
        d.add_traffic(day("2026-12-29"), 3, &some(10, 1)).unwrap();
        let (whole, apps) = d.traffic(day("2026-12-29"), day("2026-12-29")).unwrap();
        assert_eq!(whole, Bytes { down: 40, up: 2 });
        assert_eq!(apps[0], AppDays { name: "a.exe".into(), path: Some(r"C:\a.exe".into()), bytes: Bytes { down: 20, up: 2 } });
        assert_eq!((apps.len(), apps[1].path.clone()), (2, None));
        assert_eq!(d.traffic(day("2026-12-01"), day("2026-12-31")).unwrap().0.down, 240);
        assert_eq!(d.traffic(day("2026-12-01"), day("2026-12-28")).unwrap().0.down, 200);
        assert_eq!(d.traffic(day("2027-01-01"), day("2027-01-02")).unwrap(), (Bytes::default(), vec![]));
        let days = d.traffic_days(day("2026-12-28"), day("2026-12-29")).unwrap();
        assert_eq!(days.iter().map(|(d, a)| (&d[8..], a.name.as_str(), a.bytes.down)).collect::<Vec<_>>(),
            [("28", "", 200), ("28", "a.exe", 100), ("28", "Windows", 1), ("29", "", 40), ("29", "a.exe", 20), ("29", "Windows", 2)]);
    }

    #[test]
    fn destinations_add_up_and_remember_the_first_time() {
        let mut d = db();
        let visit = |ip: &str, host: Option<&str>, down| Unsaved {
            places: [((r"C:\a.exe".to_string(), ip.parse().unwrap(), Kind::Out), Visit { name: "a.exe".into(), host: host.map(Into::into), bytes: Bytes { down, up: 1 }, count: 1 })].into(),
            ..Default::default()
        };
        d.add_traffic(day("2026-12-20"), 100, &visit("1.1.1.1", None, 5)).unwrap();
        d.add_traffic(day("2026-12-29"), 200, &visit("1.1.1.1", Some("one.one"), 5)).unwrap();
        d.add_traffic(day("2026-12-29"), 300, &visit("1.1.1.1", None, 5)).unwrap();
        d.add_traffic(day("2026-12-29"), 300, &visit("8.8.8.8", None, 1)).unwrap();
        let (list, all) = d.destinations(day("2026-12-29"), day("2026-12-29"), 1).unwrap();
        assert_eq!((list.len(), all), (1, 2), "the rest is counted, not hidden");
        let x = &list[0];
        assert_eq!((x.ip.as_str(), x.kind.as_str(), x.host.as_deref(), x.count), ("1.1.1.1", "out", Some("one.one"), 2));
        assert_eq!((x.bytes, x.first, x.last), (Bytes { down: 10, up: 2 }, 100, 300));
        d.clear().unwrap();
        assert_eq!(d.destinations(day("2026-12-01"), day("2026-12-31"), 9).unwrap(), (vec![], 0));
    }

    #[test]
    fn a_dismissed_alert_stays_dismissed() {
        let mut d = db();
        let f = Finding { key: "k".into(), ..Default::default() };
        d.save_alerts(1, std::slice::from_ref(&f)).unwrap();
        d.dismiss_alert("k", true).unwrap();
        d.save_alerts(2, &[f]).unwrap();
        let a = d.alerts().unwrap();
        assert_eq!((a.len(), a[0].first, a[0].last, a[0].dismissed), (1, 1, 2, true));
        d.delete_alert("k").unwrap();
        assert!(d.alerts().unwrap().is_empty());
    }

    #[test]
    fn devices_are_new_here_or_gone() {
        const MIN: i64 = 60_000;
        let mut d = db();
        let dev = |n: u8, name: Option<&str>| Found { mac: [0, 0, 0, 0, 0, n], ips: vec!["192.168.1.2".parse().unwrap()], name: name.map(Into::into) };
        d.save_devices(&[dev(1, None)], 50 * MIN, false).unwrap();
        assert!(d.devices().unwrap().0[0].here, "before any scan, what Windows knows is here");
        d.save_devices(&[dev(1, Some("tv")), dev(2, None)], 100 * MIN, true).unwrap();
        assert!(d.devices().unwrap().0.iter().all(|x| !x.new), "the first scan has nothing to compare with");
        d.save_devices(&[dev(1, None), dev(3, None)], 200 * MIN, true).unwrap();
        let (list, latest) = d.devices().unwrap();
        assert_eq!(latest, Some(200 * MIN));
        assert_eq!(list.iter().map(|x| (x.here, x.new)).collect::<Vec<_>>(), [(true, false), (false, false), (true, true)]);
        assert_eq!(list[0].name.as_deref(), Some("tv"));
        d.save_devices(&[dev(2, None)], 250 * MIN, false).unwrap();
        assert!(d.devices().unwrap().0[1].here, "seen again without a scan");
        let partial = Found { ips: vec!["fe80::1".parse().unwrap()], ..dev(1, None) };
        d.save_devices(&[partial], 260 * MIN, false).unwrap();
        assert_eq!(d.devices().unwrap().0[0].ips, ["192.168.1.2"], "the scanned address is kept between scans");
        d.save_devices(&[dev(1, None)], 262 * MIN, true).unwrap();
        assert!(!d.devices().unwrap().0[1].here, "last seen twelve minutes before");
        d.save_devices(&[dev(3, None)], 264 * MIN, true).unwrap();
        let list = d.devices().unwrap().0;
        assert!(list[0].here, "one missed scan is not enough to be gone");
        assert!(list[2].new, "still new after more scans on the same day");
        d.save_devices(&[dev(3, None)], (200 + 1441) * MIN, true).unwrap();
        assert!(!d.devices().unwrap().0[2].new, "not new a day later");
    }

    #[test]
    fn a_version_0_1_database_is_upgraded_with_its_data() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE samples (ts INTEGER PRIMARY KEY, secs REAL NOT NULL, wall INTEGER NOT NULL, min_w REAL, max_w REAL,
                 total_w REAL, cpu_w REAL, gpu_w REAL, cpu_pct REAL, gpu_pct REAL, ram_pct REAL, gpu_temp REAL, read_bps REAL, write_bps REAL);
             INSERT INTO samples (ts, secs, wall, total_w) VALUES (1000, 10, 0, 90);",
        )
        .unwrap();
        let mut d = Db::init(c).unwrap();
        d.insert(&row(20_000, 10.0, Some(50.0), false, 1.0), day("2026-12-29")).unwrap();
        let points = d.history(0, 30_000).unwrap().points;
        assert_eq!(points.iter().map(|p| (p.total_w, p.down_bps)).collect::<Vec<_>>(), [(Some(90.0), None), (Some(50.0), None)]);
    }

    #[test]
    fn settings_round_trip_and_survive_damage() {
        let d = db();
        let s = Settings { price_per_kwh: Some(1.15), ..Default::default() };
        d.save_settings(&s).unwrap();
        assert_eq!(d.settings().unwrap(), s);
        d.0.execute("UPDATE settings SET json = '{\"psu_efficiency\":0}'", []).unwrap();
        assert_eq!(d.settings().unwrap(), Settings::default());
    }
}
