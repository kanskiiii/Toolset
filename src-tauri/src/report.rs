//! Puts together a report from what the app already knows, and writes it as text, a table, JSON or PDF.
//! Everything stays on this PC. A report is only made, and only saved, when the user presses the button.
use crate::db::History;
use crate::{Core, diagnosis, devices, diagnose::State, lock, text};
use chrono::{Days, Local, NaiveDate, NaiveTime, TimeZone};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_2, ICoreWebView2_7, ICoreWebView2Environment6};
use webview2_com::PrintToPdfCompletedHandler;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL};
use webview_core::{HSTRING, Interface};
use windows::core::PCWSTR;

/// What people read, and the plain number behind it for tables and other programs.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cell {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Table {
    title: Option<&'static str>,
    /// Empty for a list of facts. A unit follows the name after a comma, for the plain numbers.
    columns: Vec<&'static str>,
    units: Vec<&'static str>,
    rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Section {
    id: String,
    title: &'static str,
    /// What is missing, or how to read it.
    note: Option<String>,
    tables: Vec<Table>,
    history: Option<History>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    computer: Option<String>,
    made: i64,
    pub from: NaiveDate,
    pub to: NaiveDate,
    sections: Vec<Section>,
}

fn words(s: impl Into<String>) -> Cell {
    Cell { text: s.into(), value: None }
}
fn maybe(s: Option<impl Into<String>>) -> Cell {
    s.map_or(words("–"), words)
}
fn number(v: Option<f64>, unit: &str, decimals: usize) -> Cell {
    v.map_or(words("–"), |v| Cell { text: format!("{v:.decimals$}{}{unit}", if unit == "%" { "" } else { " " }), value: Some(v) })
}
fn count(n: usize) -> Cell {
    Cell { text: n.to_string(), value: Some(n as f64) }
}
fn size(b: u64) -> Cell {
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024.0 && i < 4 {
        (v, i) = (v / 1024.0, i + 1);
    }
    let decimals = if i == 0 || v >= 100.0 { 0 } else { 1 };
    Cell { text: format!("{v:.decimals$} {}", ["B", "KB", "MB", "GB", "TB"][i]), value: Some(b as f64) }
}
fn time(ms: i64) -> Cell {
    maybe(Local.timestamp_millis_opt(ms).single().map(|t| t.format("%Y-%m-%d %H:%M").to_string()))
}
fn facts(rows: Vec<(&str, Cell)>) -> Table {
    Table { title: None, columns: vec![], units: vec![], rows: rows.into_iter().map(|(k, v)| vec![words(k), v]).collect() }
}
/// Columns are written as "Name" or "Name|unit".
fn table(title: &'static str, columns: &[&'static str], rows: Vec<Vec<Cell>>) -> Table {
    let split: Vec<_> = columns.iter().map(|c| c.split_once('|').unwrap_or((c, ""))).collect();
    Table { title: Some(title), columns: split.iter().map(|c| c.0).collect(), units: split.iter().map(|c| c.1).collect(), rows }
}

pub fn make(core: &Core, sections: &[String], from: NaiveDate, to: NaiveDate) -> Result<Report, String> {
    if to < from {
        return Err("The last day comes before the first".into());
    }
    let midnight = |d: NaiveDate| d.and_time(NaiveTime::MIN).and_local_timezone(Local).earliest().map_or(0, |t| t.timestamp_millis());
    let (start, end) = (midnight(from), midnight(to + Days::new(1)));
    let diagnosis = if sections.iter().any(|s| s == "diagnostics" || s == "apps") { Some(diagnosis(core)?) } else { None };
    let mut out = vec![];
    for id in sections {
        let mut s = Section { id: id.clone(), ..Default::default() };
        match id.as_str() {
            "hardware" => {
                s.title = "Hardware";
                let Some(i) = core.inventory.get() else { continue };
                let gpu = lock(&core.latest).as_ref().and_then(|l| l.gpu.as_ref().map(|g| g.name.clone()));
                s.tables.push(facts(vec![
                    ("Windows", maybe(i.windows.clone())),
                    ("Processor", maybe(i.cpu.clone())),
                    ("Cores and threads", words(format!("{} and {}", i.cores.map_or("–".into(), |c| c.to_string()), i.threads.map_or("–".into(), |c| c.to_string())))),
                    ("Graphics card", maybe(gpu)),
                    ("Memory", words(i.memory.join(", "))),
                    ("Motherboard", maybe(i.board.clone())),
                    ("BIOS", maybe(i.bios.clone())),
                ]));
                let latest = lock(&core.latest).clone();
                let life = |n| latest.as_ref()?.drive_health.iter().find(|h| h.number == n).map(|h| 100.0 - (h.wear_pct as f64).min(100.0));
                s.tables.push(table("Drives", &["Drive", "Kind", "Size|bytes", "Health", "Life left|%", "Letters"], i.drives.iter().map(|d| {
                    vec![words(&d.model), words(d.kind), size(d.size), maybe(d.health), number(life(d.number), "%", 0), words(d.letters.join(" "))]
                }).collect()));
                if let Some(l) = latest {
                    s.tables.push(table("Space", &["Letter", "Name", "Size|bytes", "Free|bytes"], l.volumes.iter().map(|v| vec![words(&v.mount), words(&v.label), size(v.total), size(v.free)]).collect()));
                }
            }
            "readings" => {
                s.title = "Power, temperature and load";
                let (summary, history) = {
                    let db = lock(&core.db);
                    (db.summary(start, end).map_err(text)?, db.history(start, end - 1).map_err(text)?)
                };
                let kwh = history.stats.avg_w.map(|w| w * history.stats.secs / 3_600_000.0);
                if history.points.is_empty() {
                    s.note = Some("Nothing was recorded on these days.".into());
                } else {
                    s.note = Some("Counts only the time the app was open. The highest value is an average over about 10 seconds.".into());
                    let price = { let c = lock(&core.settings); c.price_per_kwh.map(|p| (p, c.currency.clone())) };
                    let mut rows = vec![
                        ("Time recorded", number(Some(history.stats.secs / 3600.0), "hours", 1)),
                        ("Energy used", number(kwh, "kWh", 2)),
                        ("Whole-PC power is", words(if history.stats.measured { "measured by a smart plug" } else { "estimated, from the measured CPU and graphics card" })),
                    ];
                    if let (Some((p, currency)), Some(k)) = (price, kwh) {
                        rows.insert(2, ("Cost", number(Some(k * p), &serde_json::to_value(currency).ok().and_then(|c| c.as_str().map(String::from)).unwrap_or_default(), 2)));
                    }
                    s.tables.push(facts(rows));
                    // The order of the columns in the database.
                    let names = [("Whole PC", "W", 0), ("CPU power", "W", 0), ("Graphics card power", "W", 0), ("CPU load", "%", 0), ("Graphics card load", "%", 0), ("Memory used", "%", 0), ("Graphics card temperature", "°C", 0), ("", "", 0), ("", "", 0), ("", "", 0), ("", "", 0), ("CPU temperature", "°C", 0)];
                    s.tables.push(table("Average and highest", &["Reading", "Average", "Highest"], names.iter().zip(&summary).filter(|(n, v)| !n.0.is_empty() && v.0.is_some()).map(|((n, unit, d), (avg, max))| {
                        vec![words(*n), number(*avg, unit, *d), number(*max, unit, *d)]
                    }).collect()));
                    s.history = Some(history);
                }
            }
            "network" => {
                s.title = "Network setup";
                let list = |l: Option<Vec<String>>| words(l.unwrap_or_default().join(", "));
                s.tables = devices::networks().into_iter().map(|n| facts(vec![
                    ("Adapter", words(n.adapter)),
                    ("Addresses", list(n.addresses)),
                    ("Router", list(n.gateways)),
                    ("Name servers (DNS)", list(n.dns)),
                    ("Hardware address", maybe(n.mac)),
                ])).collect();
            }
            "devices" => {
                s.title = "Devices on the network";
                let (list, scan) = lock(&core.db).devices().map_err(text)?;
                s.note = Some(match scan {
                    Some(t) => format!("Last scan: {}.", time(t).text),
                    None => "No scan was run, so this is only what Windows noticed by itself.".into(),
                });
                s.tables.push(table("Every device seen", &["Name", "Maker", "Address", "Hardware address", "First seen", "Last seen"], list.into_iter().map(|d| {
                    let maker = if devices::is_private_mac(&d.mac) { Some("Hides its maker".into()) } else { devices::maker(&d.mac) };
                    vec![maybe(d.name), maybe(maker), words(d.ips.join(", ")), words(d.mac), time(d.first_seen), time(d.last_seen)]
                }).collect()));
            }
            "traffic" => {
                s.title = "Data used";
                let (total, apps, days) = {
                    let db = lock(&core.db);
                    let (total, apps) = db.traffic(from, to).map_err(text)?;
                    (total, apps, db.traffic_days(from, to).map_err(text)?)
                };
                s.note = Some("Counts only the time the app was open.".into());
                s.tables.push(facts(vec![("Downloaded", size(total.down)), ("Uploaded", size(total.up))]));
                s.tables.push(table("By app", &["App", "Downloaded|bytes", "Uploaded|bytes"], apps.into_iter().map(|a| vec![words(a.name), size(a.bytes.down), size(a.bytes.up)]).collect()));
                s.tables.push(table("By day", &["Day", "Downloaded|bytes", "Uploaded|bytes"], days.into_iter().filter(|d| d.1.name.is_empty()).map(|(day, a)| vec![words(day), size(a.bytes.down), size(a.bytes.up)]).collect()));
            }
            "places" => {
                s.title = "Where the data went";
                let (list, _) = lock(&core.db).destinations(from, to, 100_000).map_err(text)?;
                let (mut countries, mut companies): (HashMap<String, Sum>, HashMap<String, Sum>) = Default::default();
                for d in &list {
                    let place = d.ip.parse().ok().and_then(|ip| core.geo.place(ip)).unwrap_or_default();
                    countries.entry(place.country.unwrap_or_else(|| "Unknown".into())).or_default().add(d);
                    companies.entry(place.org.unwrap_or_else(|| "Unknown".into())).or_default().add(d);
                }
                s.note = Some(if core.geo.status(Local::now().date_naive()).made.is_none() {
                    "The place data isn't downloaded yet, so every place is unknown. The World map page can fetch it.".into()
                } else {
                    "Places come from the address of each server and can be wrong. Big companies answer from many places.".into()
                });
                s.tables = vec![Sum::table("By country", "Country", countries), Sum::table("By company", "Company", companies)];
            }
            "programs" => {
                s.title = "Running programs";
                let f = lock(&core.findings);
                s.note = f.checked.map(|t| format!("As they were at {}.", time(t).text));
                let mut list: Vec<_> = f.procs.iter().collect();
                list.sort_by_key(|p| std::cmp::Reverse(p.memory));
                s.tables.push(table("Biggest first", &["Program", "Number", "Memory|bytes", "Made by", "File"], list.iter().map(|p| {
                    let maker = p.signature.publisher.clone().unwrap_or_else(|| serde_json::to_value(p.signature.state).ok().and_then(|s| s.as_str().map(|s| if s == "unsigned" { "Not signed" } else { "Not checked" }.into())).unwrap_or_default());
                    vec![words(&p.name), count(p.pid as usize), size(p.memory), words(maker), maybe(p.path.clone())]
                }).collect()));
            }
            "alerts" => {
                s.title = "Security alerts";
                let mut list = lock(&core.db).alerts().map_err(text)?;
                list.retain(|a| a.last >= start && a.first < end);
                let p = lock(&core.findings).protection.clone();
                let state = |v: Option<bool>| words(match v { Some(true) => "On", Some(false) => "Off", None => "Windows doesn't say" });
                s.tables.push(facts(vec![("Antivirus", state(p.antivirus)), ("Firewall", state(p.firewall)), ("Asking before changes (UAC)", state(p.uac))]));
                if list.is_empty() {
                    s.note = Some("There were no alerts on these days.".into());
                } else {
                    s.tables.push(table("Alerts", &["Level", "What", "About", "Why", "First seen", "State"], list.into_iter().map(|a| {
                        vec![words(format!("{:?}", a.finding.severity)), words(a.finding.title), words(a.finding.subject), words(a.finding.why), time(a.first), words(if a.dismissed { "Marked as fine" } else { "Open" })]
                    }).collect()));
                }
            }
            "diagnostics" => {
                s.title = "Health check";
                let Some(d) = &diagnosis else { continue };
                s.note = Some("How things are now. Errors cover the last 7 days.".into());
                s.tables.push(table("Checks", &["Check", "Result", "What it found", "Details"], d.checks.iter().map(|c| {
                    let state = match c.state { State::Good => "Good", State::Look => "Worth a look", State::Bad => "Needs attention", State::Unknown => "Unknown" };
                    vec![words(c.name), words(state), words(&c.title), words(&c.detail)]
                }).collect()));
                let errors = d.errors.iter().flatten().map(|e| {
                    vec![words(&e.source), count(e.id as usize), count(e.count as usize), time(e.last), words(e.meaning.map_or(e.message.clone(), |m| e.about.as_ref().map_or(m.into(), |a| format!("{a}: {m}"))))]
                }).collect();
                s.tables.push(table("Windows errors", &["Source", "Number", "Times", "Last time", "What it means"], errors));
            }
            "apps" => {
                s.title = "Installed apps";
                let Some(d) = &diagnosis else { continue };
                s.tables.push(table("From A to Z", &["App", "Version", "Made by", "Installed"], d.apps.iter().map(|a| vec![words(&a.name), maybe(a.version.clone()), maybe(a.publisher.clone()), maybe(a.date.clone())]).collect()));
            }
            _ => return Err("There is no such part of a report".into()),
        }
        s.tables.retain(|t| !t.rows.is_empty());
        out.push(s);
    }
    Ok(Report { computer: core.inventory.get().and_then(|i| i.computer.clone()), made: Local::now().timestamp_millis(), from, to, sections: out })
}

#[derive(Default)]
struct Sum {
    down: u64,
    up: u64,
    servers: std::collections::HashSet<String>,
}

impl Sum {
    fn add(&mut self, d: &crate::db::Destination) {
        self.down += d.bytes.down;
        self.up += d.bytes.up;
        self.servers.insert(d.ip.clone());
    }
    fn table(title: &'static str, first: &'static str, all: HashMap<String, Sum>) -> Table {
        let mut all: Vec<_> = all.into_iter().collect();
        all.sort_by_key(|(name, s)| (std::cmp::Reverse(s.down + s.up), name.clone()));
        table(title, &[first, "Servers", "Downloaded|bytes", "Uploaded|bytes"], all.into_iter().map(|(n, s)| vec![words(n), count(s.servers.len()), size(s.down), size(s.up)]).collect())
    }
}

pub fn decimal_mark() -> String {
    let mut mark = [0u16; 8];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SDECIMAL, Some(&mut mark)) };
    if n > 1 { String::from_utf16_lossy(&mark[..n as usize - 1]) } else { ".".into() }
}

impl Report {
    /// `say` puts a text into the language of the page.
    pub fn text(&self, say: &dyn Fn(&str) -> String) -> String {
        let mut out = format!(
            "{}{}\r\n{}: {} – {}\r\n{}: {}\r\n",
            say("Ultimate Toolset report"), self.computer.as_ref().map(|c| format!(", {c}")).unwrap_or_default(), say("Days"), self.from, self.to, say("Made"), time(self.made).text
        );
        for s in &self.sections {
            let title = say(s.title);
            out += &format!("\r\n\r\n{title}\r\n{}\r\n", "=".repeat(title.chars().count()));
            out.extend(s.note.iter().map(|n| format!("{}\r\n", say(n))));
            for t in &s.tables {
                out += "\r\n";
                out.extend(t.title.iter().map(|n| format!("{}\r\n", say(n))));
                let head: Vec<String> = t.columns.iter().map(|c| say(c)).collect();
                let rows: Vec<Vec<String>> = std::iter::once(head).filter(|h| !h.is_empty()).chain(t.rows.iter().map(|r| r.iter().map(|c| say(&c.text)).collect())).collect();
                let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
                // One very long path must not push every other row aside.
                let width: Vec<usize> = (0..columns).map(|i| rows.iter().filter_map(|r| r.get(i)).map(|c| c.chars().count()).max().unwrap_or(0).min(44)).collect();
                for r in rows {
                    let line: String = r.iter().zip(&width).map(|(c, w)| format!("{c:<w$}  ")).collect();
                    out += line.trim_end();
                    out += "\r\n";
                }
            }
        }
        out
    }

    /// Every table under the other, with plain numbers a spreadsheet can add up.
    pub fn csv(&self, say: &dyn Fn(&str) -> String) -> String {
        self.csv_with(&decimal_mark(), say)
    }

    fn csv_with(&self, mark: &str, say: &dyn Fn(&str) -> String) -> String {
        let plain = |v: f64| if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v:.2}").replace('.', mark) };
        let mut out = String::from("\u{feff}");
        let mut line = |cells: Vec<String>| out += &format!("{}\r\n", cells.join(";"));
        for s in &self.sections {
            for t in &s.tables {
                line(vec![crate::cell(&t.title.map_or(say(s.title), |n| format!("{}: {}", say(s.title), say(n))))]);
                if !t.columns.is_empty() {
                    line(t.columns.iter().zip(&t.units).map(|(c, u)| crate::cell(&if u.is_empty() { say(c) } else { format!("{}, {}", say(c), say(u)) })).collect());
                }
                // A column without a unit of its own keeps it beside each number.
                for r in &t.rows {
                    line(r.iter().enumerate().map(|(i, c)| match c.value {
                        Some(v) if t.units.get(i).is_some_and(|u| !u.is_empty()) || c.text.parse::<f64>().is_ok() => plain(v),
                        _ => crate::cell(&say(&c.text)),
                    }).collect());
                }
                line(vec![]);
            }
            if let Some(h) = &s.history {
                line(vec![crate::cell(&format!("{}: {}", say(s.title), say("over time")))]);
                line(["Time", "Whole PC, W", "CPU, W", "Graphics card, W", "CPU load, %", "Graphics card load, %", "Memory used, %", "CPU, °C", "Graphics card, °C", "Download, bytes a second", "Upload, bytes a second"].map(|c| crate::cell(&say(c))).to_vec());
                for p in &h.points {
                    let values = [p.total_w, p.cpu_w, p.gpu_w, p.cpu_pct, p.gpu_pct, p.ram_pct, p.cpu_temp, p.gpu_temp, p.down_bps, p.up_bps];
                    line(std::iter::once(crate::cell(&time(p.t).text)).chain(values.map(|v| v.map_or(String::new(), plain))).collect());
                }
                line(vec![]);
            }
        }
        out
    }
}

/// Prints the report shown in the window. The style sheet leaves everything else off the paper.
pub fn pdf(window: &WebviewWindow, file: &Path) -> Result<(), String> {
    let (send, done) = std::sync::mpsc::channel::<Result<(), String>>();
    let to = HSTRING::from(file);
    window
        .with_webview(move |view| {
            let answer = send.clone();
            let print = || unsafe {
                let page: ICoreWebView2_7 = view.controller().CoreWebView2()?.cast()?;
                let settings = page.cast::<ICoreWebView2_2>()?.Environment()?.cast::<ICoreWebView2Environment6>()?.CreatePrintSettings()?;
                // A4, in inches.
                settings.SetPageWidth(8.27)?;
                settings.SetPageHeight(11.69)?;
                settings.SetMarginTop(0.5)?;
                settings.SetMarginBottom(0.5)?;
                settings.SetMarginLeft(0.45)?;
                settings.SetMarginRight(0.45)?;
                settings.SetShouldPrintBackgrounds(true)?;
                let handler = PrintToPdfCompletedHandler::create(Box::new(move |result, ok| {
                    let _ = answer.send(result.map_err(text).and_then(|_| if ok { Ok(()) } else { Err("The PDF could not be written".into()) }));
                    Ok(())
                }));
                page.PrintToPdf(&to, &settings, &handler)
            };
            if let Err(e) = print() {
                let _ = send.send(Err(text(e)));
            }
        })
        .map_err(text)?;
    done.recv_timeout(Duration::from_secs(60)).map_err(|_| "The PDF took too long".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        let day = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let traffic = Section { id: "traffic".into(), title: "Data used", tables: vec![table("By app", &["App", "Downloaded|bytes", "Share"], vec![vec![words("=a;\"b\""), size(1536), number(Some(12.5), "%", 1)], vec![words("c"), size(5), words("–")]])], ..Default::default() };
        Report { computer: Some("PC".into()), made: 0, from: day, to: day, sections: vec![traffic] }
    }

    #[test]
    fn a_table_opens_in_a_european_spreadsheet() {
        let csv = report().csv_with(",", &str::to_string);
        let polish = report().csv_with(",", &|t| if t == "App" { "Aplikacja".into() } else { t.into() });
        assert!(polish.contains("\"Aplikacja\";\"Downloaded, bytes\""), "{polish}");
        assert!(csv.contains("\"App\";\"Downloaded, bytes\";\"Share\"\r\n\"'=a;\"\"b\"\"\";1536;\"12.5%\"\r\n\"c\";5;\"–\"\r\n"), "{csv}");
    }

    #[test]
    fn text_lines_up() {
        let text = report().text(&str::to_string);
        assert!(text.contains("App     Downloaded  Share\r\n=a;\"b\"  1.5 KB      12.5%\r\nc       5 B         –\r\n"), "{text}");
    }

    #[test]
    fn json_keeps_the_plain_number() {
        let json = serde_json::to_value(report()).unwrap();
        assert_eq!(json["sections"][0]["tables"][0]["rows"][0][1], serde_json::json!({ "text": "1.5 KB", "value": 1536.0 }));
    }

    #[test]
    fn sizes_read_like_the_rest_of_the_app() {
        assert_eq!([0, 1023, 1024, 150 << 20, 3 << 40].map(|b| size(b).text), ["0 B", "1023 B", "1.0 KB", "150 MB", "3.0 TB"]);
    }
}
