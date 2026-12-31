//! What changed on this PC and when, next to when something crashed. It reads Windows' own lists and logs, and keeps
//! what it found, because Windows forgets removed programs and old log entries.
use crate::db::Db;
use crate::diagnose::{self, Installed};
use crate::{Core, lock, startup};
use chrono::{Days, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::State;
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

const DAY: i64 = 86_400_000;
const KEEP: i64 = 365 * DAY;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Keeps the same thing from being noted twice.
    pub key: String,
    pub t: i64,
    /// Windows only wrote down the day.
    pub day_only: bool,
    /// The app noticed it at `t`. It happened some time after this.
    pub since: Option<i64>,
    /// program, driver, update, startup, or crash for what went wrong.
    pub kind: String,
    pub what: String,
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

fn event(kind: &str, what: &str, t: i64, name: &str) -> Event {
    Event { key: format!("{kind}|{what}|{name}|{t}"), t, day_only: false, since: None, kind: kind.into(), what: what.into(), name: name.into(), from: None, to: None }
}

fn midnight(day: NaiveDate) -> Option<i64> {
    Local.from_local_datetime(&day.and_hms_opt(0, 0, 0)?).earliest().map(|t| t.timestamp_millis())
}

/// A name without its version numbers and ids, which change with every update.
fn bare(name: &str) -> String {
    let mut depth = 0;
    let kept: String = name
        .chars()
        .filter(|c| {
            depth += (*c == '{') as i32;
            let keep = depth == 0 && !c.is_ascii_digit() && *c != '.';
            depth -= (*c == '}' && depth > 0) as i32;
            keep
        })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// What Windows says about the programs it has now. Many installers write a new day with every update.
fn dated(apps: &[Installed]) -> Vec<Event> {
    apps.iter()
        .filter_map(|a| {
            let day = a.date.as_ref()?.parse::<NaiveDate>().ok()?;
            let exact = a.touched.filter(|t| Local.timestamp_millis_opt(*t).single().is_some_and(|d| d.date_naive() == day));
            Some(Event { day_only: exact.is_none(), to: a.version.clone(), ..event("program", "dated", exact.or(midnight(day))?, &a.name) })
        })
        .collect()
}

/// Every program with its version and when its entry was written. Windows lists some twice under one name.
fn versions(apps: &[Installed]) -> HashMap<String, (String, Option<i64>)> {
    let mut all: Vec<&Installed> = apps.iter().collect();
    all.sort_by_key(|a| &a.version);
    let mut out: HashMap<String, (String, Option<i64>)> = HashMap::new();
    for a in all {
        let (version, touched) = out.entry(a.name.clone()).or_default();
        if let Some(v) = &a.version {
            *version += if version.is_empty() { "" } else { ", " };
            *version += v;
        }
        *touched = (*touched).max(a.touched);
    }
    out
}

/// Programs that came, went or got another version since the app last looked.
fn programs(before: &HashMap<String, String>, here: &HashMap<String, (String, Option<i64>)>, last: i64, now: i64) -> Vec<Event> {
    let version = |v: &str| Some(v.to_string()).filter(|v| !v.is_empty());
    let mut gone: Vec<(&String, &String)> = before.iter().filter(|(n, _)| !here.contains_key(*n)).collect();
    let mut out = vec![];
    for (name, (new, touched)) in here {
        let (what, from) = match before.get(name) {
            Some(old) if old == new => continue,
            Some(old) => ("updated", version(old)),
            // Some carry the version in their name, so an update looks like one program leaving and another coming.
            None => match gone.iter().position(|(n, _)| bare(n) == bare(name)) {
                Some(i) => ("updated", version(gone.remove(i).1)),
                None => ("installed", None),
            },
        };
        let exact = touched.filter(|t| (last..=now).contains(t));
        out.push(Event { since: exact.is_none().then_some(last), from, to: version(new), ..event("program", what, exact.unwrap_or(now), name) });
    }
    out.extend(gone.into_iter().map(|(name, v)| Event { since: Some(last), from: version(v), ..event("program", "removed", now, name) }));
    out
}

/// Two entries that differ only by a version number are the same one.
fn starts(entries: &[startup::Entry]) -> HashMap<String, String> {
    entries.iter().filter(|e| !e.windows).map(|e| (format!("{}|{}", e.place, bare(&e.name)), format!("{}|{}|{}", e.on as u8, bare(&e.command), e.name))).collect()
}

fn started(before: &HashMap<String, String>, here: &HashMap<String, String>, last: i64, now: i64) -> Vec<Event> {
    let split = |v: &str| {
        let mut parts = v.splitn(3, '|');
        let on = parts.next() == Some("1");
        (on, parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string())
    };
    let note = |what: &str, name: &str| Event { since: Some(last), ..event("startup", what, now, name) };
    let mut out: Vec<Event> = here
        .iter()
        .filter_map(|(key, v)| {
            let (on, command, name) = split(v);
            let what = match before.get(key).map(|b| split(b)) {
                None => "added",
                Some((was, _, _)) if was != on => if on { "on" } else { "off" },
                Some((_, old, _)) if old != command => "changed",
                Some(_) => return None,
            };
            Some(note(what, &name))
        })
        .collect();
    out.extend(before.iter().filter(|(k, _)| !here.contains_key(*k)).map(|(_, v)| note("removed", &split(v).2)));
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn field(xml: &str, name: &str) -> Option<String> {
    let at = xml.find(&format!("Name='{name}'>")).or_else(|| xml.find(&format!("Name=\"{name}\">")))?;
    xml[at..].split_once('>')?.1.split('<').next().map(unescape).filter(|v| !v.is_empty())
}

struct Package {
    id: String,
    t: i64,
    device: String,
    maker: String,
    version: Option<String>,
}

/// One driver put on one device, from the log of devices. Drivers that come with Windows are left out.
fn package(xml: &str) -> Option<Package> {
    if field(xml, "DriverInbox")? != "false" || field(xml, "Status").is_some_and(|s| !matches!(s.trim_start_matches("0x").trim_start_matches('0'), "")) {
        return None;
    }
    // Extensions only add settings to a driver that is listed anyway.
    if field(xml, "ClassGuid")?.eq_ignore_ascii_case("{e2f84ce7-8efa-411c-aa69-97454ca4cb57}") {
        return None;
    }
    Some(Package { id: field(xml, "DriverPackageId")?, t: diagnose::entry(xml)?.t, device: field(xml, "DeviceInstanceId")?, maker: field(xml, "DriverProvider")?, version: field(xml, "DriverVersion") })
}

/// A driver counts from the first time it was seen. The log repeats it each time the device is plugged in.
fn drivers(mut list: Vec<Package>, added: impl Fn(&str) -> Option<i64>, name: impl Fn(&str) -> Option<String>) -> Vec<Event> {
    list.sort_by_key(|p| p.t);
    let mut seen: HashMap<String, Event> = HashMap::new();
    let mut versions: HashMap<String, String> = HashMap::new();
    for p in list {
        if let Some(e) = seen.get_mut(&p.id) {
            if let Some(n) = name(&p.device) {
                e.name = n;
            }
            continue;
        }
        // The same driver file with another number is an update.
        let file = p.id.split(".inf_").next().unwrap_or(&p.id);
        // Without the device its name is gone too, but its maker and file still say something.
        let called = name(&p.device).unwrap_or_else(|| format!("{} ({file})", p.maker));
        let from = p.version.clone().and_then(|v| versions.insert(format!("{}|{file}", p.maker), v)).filter(|old| Some(old) != p.version.as_ref());
        // An old log entry may be gone, but the day Windows stored the driver isn't.
        let t = added(&p.id).map_or(p.t, |a| a.min(p.t));
        let e = Event { key: format!("driver|{}", p.id), to: p.version, ..event("driver", if from.is_some() { "updated" } else { "installed" }, t, &called) };
        seen.insert(p.id, Event { from, ..e });
    }
    seen.into_values().collect()
}

fn device_name(id: &str) -> Option<String> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(format!(r"SYSTEM\CurrentControlSet\Enum\{id}")).ok()?;
    let text = key.get_value::<String, _>("FriendlyName").or_else(|_| key.get_value("DeviceDesc")).ok()?;
    // Windows writes "@file.inf,%word%;The name".
    Some(text.rsplit(';').next().unwrap_or(&text).trim().to_string()).filter(|n| !n.is_empty() && !n.starts_with('@'))
}

fn stored(package: &str) -> Option<i64> {
    let root = std::env::var("SystemRoot").ok()?;
    let made = std::fs::metadata(std::path::Path::new(&root).join(r"System32\DriverStore\FileRepository").join(package)).ok()?.created().ok()?;
    Some(made.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
}

fn kb(text: &str) -> Option<&str> {
    let at = text.find("KB")?;
    let digits = text[at + 2..].bytes().take_while(u8::is_ascii_digit).count();
    (digits >= 5).then(|| &text[at..at + 2 + digits])
}

/// From Windows Update, with the name people see there. Virus lists come several times a day and say nothing here.
fn update(xml: &str) -> Option<Event> {
    let title = field(xml, "updateTitle")?;
    let id = kb(&title).filter(|id| *id != "KB2267602")?;
    Some(Event { key: format!("update|{id}"), ..event("update", "installed", diagnose::entry(xml)?.t, &title) })
}

/// From Windows' own installer, which also knows the updates that came another way.
fn installed(xml: &str) -> Option<Event> {
    let inside = |tag: &str| Some(xml.split_once(&format!("<{tag}>"))?.1.split('<').next()?.trim().to_string());
    let (name, state, error) = (inside("PackageIdentifier")?, inside("IntendedPackageState")?, inside("ErrorCode")?);
    // 5112 is "installed", the other numbers are steps on the way there or back.
    (state == "5112" && error == "0x0" && kb(&name) == Some(&name)).then_some(())?;
    Some(Event { key: format!("update|{name}"), ..event("update", "installed", diagnose::entry(xml)?.t, &name) })
}

fn crash(xml: &str) -> Option<Event> {
    let e = diagnose::entry(xml)?;
    let blue = |code: &str| event("crash", "blue", e.t, diagnose::stop(code).unwrap_or("Windows crashed with a blue screen."));
    Some(match (e.source.as_str(), e.id) {
        ("Application Error", 1000) => event("crash", "program", e.t, e.about.as_deref()?),
        ("Application Hang", 1002) => event("crash", "hang", e.t, e.about.as_deref()?),
        ("Microsoft-Windows-Kernel-Power", 41) => match field(xml, "BugcheckCode").and_then(|c| c.parse::<u32>().ok()) {
            Some(code) if code != 0 => blue(&format!("0x{code:08x}")),
            _ => event("crash", "power", e.t, "The PC went off without shutting down."),
        },
        ("Microsoft-Windows-WER-SystemErrorReporting", 1001) => blue(&e.said),
        _ => return None,
    })
}

/// Windows notes a blue screen twice, moments apart.
fn once(mut list: Vec<Event>) -> Vec<Event> {
    list.sort_by_key(|e| e.t);
    let mut last = i64::MIN / 2;
    list.retain(|e| e.what != "blue" || e.t - std::mem::replace(&mut last, e.t) > 600_000);
    list
}

/// Since when crashes are known, for one log. A log that lost entries since the last look starts over.
fn known_from(before: &HashMap<String, String>, log: &str, oldest: i64) -> i64 {
    let number = |k: &str| before.get(k).and_then(|v| v.parse::<i64>().ok());
    match (number(log), number("read")) {
        (Some(from), Some(read)) if oldest <= read => from.min(oldest),
        _ => oldest,
    }
}

/// Reads everything once. Gives the names of logs that Windows refused.
fn refresh(db: &Mutex<Db>, now: i64) -> rusqlite::Result<Vec<&'static str>> {
    let mut refused = vec![];
    let mut read = |name: &'static str, log: &str, ask: &str, each: &mut dyn FnMut(&str)| {
        // shortcut: the newest 20,000 of each, raise it if a PC ever logs more in a year.
        if diagnose::events(Some(log), ask, 20_000, |xml, _| each(xml)).is_none() {
            refused.push(name);
        }
    };
    let (mut packages, mut found, mut crashes) = (vec![], vec![], vec![]);
    read("Drivers", "Microsoft-Windows-Kernel-PnP/Configuration", "*[System[EventID=400]]", &mut |x| packages.extend(package(x)));
    read("Windows updates", "System", "*[System[Provider[@Name='Microsoft-Windows-WindowsUpdateClient'] and EventID=19]]", &mut |x| found.extend(update(x)));
    read("Windows updates", "Setup", "*[System[EventID=2]]", &mut |x| found.extend(installed(x)));
    read("Crashes", "System", "*[System[(Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41) or (Provider[@Name='Microsoft-Windows-WER-SystemErrorReporting'] and EventID=1001)]]", &mut |x| crashes.extend(crash(x)));
    read("Crashes", "Application", "*[System[(Provider[@Name='Application Error'] and EventID=1000) or (Provider[@Name='Application Hang'] and EventID=1002)]]", &mut |x| crashes.extend(crash(x)));
    refused.dedup();
    found.extend(drivers(packages, stored, device_name));
    found.extend(once(crashes));
    found.extend(diagnose::updates().into_iter().filter_map(|u| Some(Event { key: format!("update|{}", u.id), day_only: true, ..event("update", "installed", midnight(u.date?.parse().ok()?)?, &u.id) })));
    let (apps, entries) = (diagnose::apps(), starts(&startup::read()));
    let oldest = [("system", diagnose::oldest("System")), ("application", diagnose::oldest("Application"))];

    let mut db = lock(db);
    let seen = db.baseline("changes-read")?;
    let last = seen.get("read").and_then(|v| v.parse().ok());
    // The first look has nothing to compare with. An empty list means Windows refused, not that everything is gone.
    if !apps.is_empty() {
        let here = versions(&apps);
        let before = db.baseline("changes-programs")?;
        match last.filter(|_| !before.is_empty()) {
            Some(last) => found.extend(programs(&before, &here, last, now)),
            None => found.extend(dated(&apps)),
        }
        db.save_baseline("changes-programs", &here.into_iter().map(|(name, (version, _))| (name, version)).collect())?;
    }
    if !entries.is_empty() {
        let before = db.baseline("changes-startup")?;
        if let Some(last) = last.filter(|_| !before.is_empty()) {
            found.extend(started(&before, &entries, last, now));
        }
        db.save_baseline("changes-startup", &entries)?;
    }
    found.retain(|e| e.t > now - KEEP && e.t <= now + DAY);
    db.add_events(&found, now - KEEP)?;
    let mut mark: HashMap<String, String> = oldest.into_iter().filter_map(|(log, t)| Some((log.into(), known_from(&seen, log, t?).to_string()))).collect();
    mark.insert("read".into(), now.to_string());
    mark.insert("first".into(), seen.get("first").cloned().unwrap_or_else(|| now.to_string()));
    db.save_baseline("changes-read", &mark)?;
    Ok(refused)
}

static BUSY: AtomicBool = AtomicBool::new(false);
static DONE: Mutex<Option<Instant>> = Mutex::new(None);
static SAID: Mutex<Result<Vec<&'static str>, String>> = Mutex::new(Ok(vec![]));

fn start(core: Arc<Core>) {
    if lock(&DONE).is_none_or(|d| d.elapsed() > Duration::from_secs(60)) && !BUSY.swap(true, Ordering::Relaxed) {
        std::thread::spawn(move || {
            let said = refresh(&core.db, Local::now().timestamp_millis()).map_err(|e| e.to_string());
            *lock(&SAID) = said;
            *lock(&DONE) = Some(Instant::now());
            BUSY.store(false, Ordering::Relaxed);
        });
    }
}

/// Windows doesn't note when a program is removed or a startup entry comes, so the app looks for itself now and then.
pub fn watch(core: Arc<Core>) {
    // The start of the app itself comes first.
    std::thread::sleep(Duration::from_secs(45));
    loop {
        start(core.clone());
        std::thread::sleep(Duration::from_secs(3600));
    }
}

#[derive(Serialize)]
pub struct Timeline {
    busy: bool,
    error: Option<String>,
    refused: Vec<&'static str>,
    /// Since when removed programs and startup entries are noticed.
    first: Option<i64>,
    events: Vec<Event>,
}

/// What is known now. A new look is there the next time the page asks.
#[tauri::command(async)]
pub fn get_changes(core: State<Arc<Core>>, from: i64) -> Result<Timeline, String> {
    start(core.inner().clone());
    let busy = BUSY.load(Ordering::Relaxed);
    let said = lock(&SAID).clone();
    let db = lock(&core.db);
    let events = db.events(from).map_err(|e| e.to_string())?;
    let first = db.baseline("changes-read").map_err(|e| e.to_string())?.get("first").and_then(|v| v.parse().ok());
    Ok(Timeline { busy, error: said.as_ref().err().cloned(), refused: said.unwrap_or_default(), first, events })
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Row {
    name: &'static str,
    unit: &'static str,
    before: Option<f64>,
    after: Option<f64>,
    /// better, worse, same, or unknown when too little was recorded on one side.
    verdict: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Compared {
    before_days: f64,
    after_days: f64,
    rows: Vec<Row>,
    /// Other changes close to this one, which could be the reason just as well.
    others: usize,
}

fn judged(name: &'static str, unit: &'static str, sides: Option<(f64, f64)>, step: f64) -> Row {
    let verdict = match sides {
        None => "unknown",
        Some((b, a)) if a - b >= step => "worse",
        Some((b, a)) if b - a >= step => "better",
        Some(_) => "same",
    };
    Row { name, unit, before: sides.map(|s| s.0), after: sides.map(|s| s.1), verdict }
}

/// Crashes per day. One crash can be chance, so it takes two and a clear difference.
fn crashes(name: &'static str, before: (usize, f64), after: (usize, f64)) -> Row {
    if before.1 < 1.0 || after.1 < 1.0 {
        return Row { name, unit: "crashes", before: None, after: None, verdict: "unknown" };
    }
    let (b, a) = (before.0 as f64 / before.1, after.0 as f64 / after.1);
    let verdict = if after.0 >= 2 && a >= 2.0 * b { "worse" } else if before.0 >= 2 && b >= 2.0 * a { "better" } else { "same" };
    Row { name, unit: "crashes", before: Some(b), after: Some(a), verdict }
}

fn compare(db: &Db, key: &str, now: i64) -> rusqlite::Result<Option<Compared>> {
    let events = db.events(0)?;
    let Some(e) = events.iter().find(|e| e.key == key) else { return Ok(None) };
    // The time in which it happened belongs to neither side.
    let next_day = || Local.timestamp_millis_opt(e.t).single().and_then(|d| midnight(d.date_naive() + Days::new(1))).unwrap_or(e.t + DAY);
    let (start, end) = (e.since.unwrap_or(e.t), if e.day_only { next_day() } else { e.t });
    let (from, to) = (start - 7 * DAY, now.min(end + 7 * DAY).max(end));
    let gap = (from, start, end, to);
    let seen = db.baseline("changes-read")?;
    let count = |log: &str, pc: bool| {
        let known = seen.get(log).and_then(|v| v.parse::<i64>().ok()).unwrap_or(now);
        let side = |a: i64, b: i64| {
            let a = a.max(known);
            (events.iter().filter(|e| e.kind == "crash" && matches!(e.what.as_str(), "blue" | "power") == pc && (a..b).contains(&e.t)).count(), (b - a).max(0) as f64 / DAY as f64)
        };
        (side(from, start), side(end, to))
    };
    let (programs, pc) = (count("application", false), count("system", true));
    Ok(Some(Compared {
        before_days: (start - from) as f64 / DAY as f64,
        after_days: (to - end) as f64 / DAY as f64,
        rows: vec![
            judged("CPU temperature", "degrees", db.same_load("cpu_temp", "cpu_pct", gap)?, 3.0),
            judged("Graphics card temperature", "degrees", db.same_load("gpu_temp", "gpu_pct", gap)?, 3.0),
            judged("Processor use while quiet", "percent", db.quiet("cpu_pct", gap)?, 4.0),
            judged("Memory use while quiet", "percent", db.quiet("ram_pct", gap)?, 6.0),
            judged("Power while quiet", "watts", db.quiet("total_w", gap)?, 6.0),
            crashes("Program crashes per day", programs.0, programs.1),
            crashes("PC crashes per day", pc.0, pc.1),
        ],
        others: events.iter().filter(|o| o.key != e.key && o.kind != "crash" && (start - DAY..=end + DAY).contains(&o.t)).count(),
    }))
}

#[tauri::command(async)]
pub fn compare_change(core: State<Arc<Core>>, key: String) -> Result<Compared, String> {
    compare(&lock(&core.db), &key, Local::now().timestamp_millis()).map_err(|e| e.to_string())?.ok_or_else(|| "This change is no longer in the list".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Point, Row as Saved};

    fn app(name: &str, version: &str, touched: Option<i64>) -> Installed {
        Installed { name: name.into(), version: Some(version.into()), publisher: None, date: None, size: None, touched }
    }
    fn map(list: &[(&str, &str)]) -> HashMap<String, String> {
        list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn programs_come_go_and_get_new_versions() {
        let before = map(&[("Same", "1"), ("Twice", "1, 2"), ("Newer", "1"), ("Tool 1.2", "1.2"), ("Gone", "3")]);
        let apps = [app("Twice", "2", None), app("Twice", "1", None), app("Same", "1", None), app("Newer", "2", Some(150)), app("Tool 1.3", "1.3", None), app("Fresh", "1", Some(5))];
        let mut found: Vec<_> = programs(&before, &versions(&apps), 100, 200).into_iter().map(|e| (e.name, e.what, e.from, e.to, e.t, e.since)).collect();
        found.sort();
        let s = |v: &str| Some(v.to_string());
        assert_eq!(found, [
            ("Fresh".into(), "installed".into(), None, s("1"), 200, Some(100)),
            ("Gone".into(), "removed".into(), s("3"), None, 200, Some(100)),
            ("Newer".into(), "updated".into(), s("1"), s("2"), 150, None),
            ("Tool 1.3".into(), "updated".into(), s("1.2"), s("1.3"), 200, Some(100)),
        ]);
    }

    #[test]
    fn startup_entries_ignore_new_version_numbers() {
        let entry = |name: &str, command: &str, on| startup::Entry { name: name.into(), place: "Task", command: command.into(), path: None, on, windows: false };
        let before = starts(&[entry("Updater131.0{A-1}", r"C:\a\131.0\u.exe", true), entry("Chat", "c.exe", true), entry("Old", "o.exe", true)]);
        let here = starts(&[entry("Updater132.5{B-2}", r"C:\a\132.5\u.exe", true), entry("Chat", "c.exe", false), entry("New", "n.exe", true)]);
        let mut found: Vec<_> = started(&before, &here, 1, 2).into_iter().map(|e| (e.name, e.what)).collect();
        found.sort();
        assert_eq!(found, [("Chat".into(), "off".into()), ("New".into(), "added".into()), ("Old".to_string(), "removed".to_string())]);
    }

    fn xml(source: &str, id: u32, time: &str, data: &str) -> String {
        format!("<Event><System><Provider Name='{source}' Guid='{{a}}'/><EventID>{id}</EventID><TimeCreated SystemTime='2026-12-{time}Z'/></System><EventData>{data}</EventData></Event>")
    }

    #[test]
    fn a_driver_counts_once_and_knows_its_older_version() {
        let one = |time, package: &str, version: &str| {
            let data = format!("<Data Name='DeviceInstanceId'>PCI\\A&amp;B</Data><Data Name='ClassGuid'>{{x}}</Data><Data Name='DriverVersion'>{version}</Data><Data Name='DriverProvider'>Maker</Data><Data Name='DriverInbox'>false</Data><Data Name='Status'>0x0</Data><Data Name='DriverPackageId'>{package}</Data>");
            package_of(&xml("Microsoft-Windows-Kernel-PnP", 400, time, &data))
        };
        fn package_of(x: &str) -> Package {
            package(x).unwrap()
        }
        let list = vec![one("20T10:00:00", "gpu.inf_b", "2"), one("01T10:00:00", "gpu.inf_a", "1"), one("25T10:00:00", "gpu.inf_b", "2")];
        assert_eq!(list[0].device, "PCI\\A&B");
        let first = list[1].t;
        let mut found = drivers(list, |id| (id == "gpu.inf_a").then_some(first - 5), |_| Some("Card".into()));
        found.sort_by_key(|e| e.t);
        assert_eq!(found.iter().map(|e| (e.what.as_str(), e.from.as_deref(), e.to.as_deref())).collect::<Vec<_>>(), [("installed", None, Some("1")), ("updated", Some("1"), Some("2"))]);
        assert_eq!((found[0].t, found[0].name.as_str()), (first - 5, "Card"));
        assert!(package(&xml("x", 400, "01T10:00:00", "<Data Name='DriverInbox'>true</Data>")).is_none());
    }

    #[test]
    fn updates_leave_out_virus_lists_and_store_apps() {
        let title = |t: &str| update(&xml("Microsoft-Windows-WindowsUpdateClient", 19, "01T10:00:00", &format!("<Data Name='updateTitle'>{t}</Data>")));
        assert_eq!(title("Security update (KB5031234) (26200.1)").unwrap().key, "update|KB5031234");
        assert!(title("Defender KB2267602 (1.2)").is_none() && title("9PLM9XGG6VKS-Some.App").is_none());
        let setup = |state: &str| installed(&xml("Microsoft-Windows-Servicing", 2, "01T10:00:00", &format!("<PackageIdentifier>KB5031234</PackageIdentifier><IntendedPackageState>{state}</IntendedPackageState><ErrorCode>0x0</ErrorCode>")));
        assert!(setup("5112").is_some() && setup("5064").is_none());
    }

    #[test]
    fn a_blue_screen_is_one_crash() {
        let power = |time, code: &str| crash(&xml("Microsoft-Windows-Kernel-Power", 41, time, &format!("<Data Name='BugcheckCode'>{code}</Data>"))).unwrap();
        let report = crash(&xml("Microsoft-Windows-WER-SystemErrorReporting", 1001, "01T10:00:40", "<Data Name='param1'>0x00000050 (0x1)</Data>")).unwrap();
        let list = once(vec![report, power("01T10:00:00", "80"), power("02T10:00:00", "0")]);
        assert_eq!(list.iter().map(|e| e.what.as_str()).collect::<Vec<_>>(), ["blue", "power"]);
        assert!(list[0].name.contains("memory"));
    }

    #[test]
    fn crashes_are_only_counted_where_the_log_reaches() {
        assert_eq!(known_from(&map(&[]), "system", 500), 500);
        assert_eq!(known_from(&map(&[("system", "100"), ("read", "900")]), "system", 500), 100);
        assert_eq!(known_from(&map(&[("system", "100"), ("read", "400")]), "system", 500), 500);
        assert_eq!(crashes("x", (1, 7.0), (5, 5.0)).verdict, "worse");
        assert_eq!(crashes("x", (0, 7.0), (1, 5.0)).verdict, "same");
        assert_eq!(crashes("x", (4, 7.0), (0, 0.5)).verdict, "unknown");
    }

    #[test]
    fn more_gaming_alone_does_not_make_a_change_look_bad() {
        let mut db = Db::memory();
        let split = 1_700_000_000_000;
        let day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let row = |t, load, temp| Saved { point: Point { t, cpu_pct: Some(load), cpu_temp: Some(temp), ..Default::default() }, secs: 600.0, min_w: None, max_w: None, wall: false, wh: 0.0 };
        let mut save = |t: i64, load: f64, temp: f64| db.insert(&row(t, load, temp), day).unwrap();
        // Before: mostly idle. After: mostly busy, but as warm as before at the same load.
        for i in 1..=20 {
            save(split - i * 600_000, if i > 16 { 85.0 } else { 5.0 }, if i > 16 { 80.0 } else { 40.0 });
            save(split + i * 600_000, if i > 4 { 85.0 } else { 5.0 }, if i > 4 { 80.0 } else { 40.0 });
        }
        db.add_events(&[Event { key: "k".into(), ..event("program", "installed", split, "App") }, event("program", "installed", split + 5, "Other")], 0).unwrap();
        let now = split + 2 * DAY;
        let same = compare(&db, "k", now).unwrap().unwrap();
        assert_eq!((same.rows[0].verdict, same.rows[1].verdict, same.others), ("same", "unknown", 1));
        for i in 1..=20 {
            db.insert(&row(split + i * 600_000, 5.0, 48.0), day).unwrap();
        }
        assert_eq!(compare(&db, "k", now).unwrap().unwrap().rows[0].verdict, "worse");
        assert!(compare(&db, "none", now).unwrap().is_none());
    }

    #[test]
    #[ignore = "reads this PC's own logs and only prints how much it found"]
    fn reads_this_pc() {
        let db = Mutex::new(Db::memory());
        let t = Instant::now();
        let refused = refresh(&db, Local::now().timestamp_millis()).unwrap();
        println!("{:?}, refused {refused:?}", t.elapsed());
        let events = lock(&db).events(0).unwrap();
        for e in events.iter().filter(|e| e.kind != "crash").take(60) {
            println!("{} {} {} {} | {:?} -> {:?}{}", Local.timestamp_millis_opt(e.t).unwrap().format("%m-%d %H:%M"), e.kind, e.what, e.name, e.from, e.to, if e.day_only { " (day)" } else { "" });
        }
        println!("{} crashes", events.iter().filter(|e| e.kind == "crash").count());
        assert!(refresh(&db, Local::now().timestamp_millis()).is_ok());
        assert_eq!(lock(&db).events(0).unwrap().len(), events.len(), "a second look right after finds nothing new");
    }
}
