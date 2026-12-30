//! Watches programs, startup entries, open ports and important settings, and explains what stands out.
//! Being unknown or unsigned is never called harmful by itself.
use crate::db::Db;
use crate::firewall::part_of_windows;
use crate::net::{self, Kind, Net};
use crate::signature::{self, Signature, State};
use crate::threats::Threats;
use crate::{devices, startup};
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::SecurityCenter::{
    WSC_SECURITY_PROVIDER_ANTIVIRUS, WSC_SECURITY_PROVIDER_FIREWALL, WSC_SECURITY_PROVIDER_HEALTH, WSC_SECURITY_PROVIDER_HEALTH_POOR,
};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Info,
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub key: String,
    pub severity: Severity,
    pub title: String,
    pub why: String,
    /// The program or device it is about.
    pub subject: String,
    pub evidence: Vec<String>,
    pub next: String,
    /// Set when the firewall could block it.
    pub path: Option<String>,
    pub ip: Option<IpAddr>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Alert {
    #[serde(flatten)]
    pub finding: Finding,
    pub first: i64,
    pub last: i64,
    pub dismissed: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Proc {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub path: Option<String>,
    /// Share of the whole CPU.
    pub cpu: f64,
    pub memory: u64,
    /// Seconds since 1970.
    pub started: u64,
    pub signature: Signature,
    pub ports: Vec<u16>,
}

impl Proc {
    /// Only what the running list itself says.
    pub fn bare(pid: u32, parent: Option<u32>, name: &str, started: u64) -> Self {
        Self { pid, parent, name: name.into(), started, ..Default::default() }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub t: i64,
    pub started: bool,
    pub pid: u32,
    pub name: String,
    pub path: Option<String>,
    pub parent: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Protection {
    /// None when Windows does not say.
    pub antivirus: Option<bool>,
    pub antivirus_names: Vec<String>,
    pub firewall: Option<bool>,
    pub uac: Option<bool>,
}

#[derive(Default)]
pub struct Findings {
    pub procs: Vec<Proc>,
    pub events: VecDeque<Event>,
    pub startup: Vec<(startup::Entry, Signature)>,
    pub protection: Protection,
    pub checked: Option<i64>,
    pub problem: Option<String>,
}

const WINDOWS_ONLY: [&str; 13] = [
    "svchost.exe", "lsass.exe", "csrss.exe", "winlogon.exe", "services.exe", "smss.exe", "wininit.exe", "taskhostw.exe", "dwm.exe",
    "spoolsv.exe", "explorer.exe", "sihost.exe", "runtimebroker.exe",
];
const DOCUMENT_APPS: [&str; 7] =
    ["winword.exe", "excel.exe", "powerpnt.exe", "outlook.exe", "onenote.exe", "acrord32.exe", "acrobat.exe"];
const COMMAND_TOOLS: [&str; 8] =
    ["powershell.exe", "pwsh.exe", "cmd.exe", "wscript.exe", "cscript.exe", "mshta.exe", "rundll32.exe", "regsvr32.exe"];

fn odd_folder(path: &str) -> Option<&'static str> {
    let p = path.to_lowercase();
    [
        (r"\appdata\local\temp\", "the temporary files folder"),
        (r"\windows\temp\", "Windows' temporary files folder"),
        (r"\$recycle.bin\", "the Recycle Bin"),
        (r"\users\public\", "the shared Public folder"),
    ]
    .iter()
    .find(|(part, _)| p.contains(part))
    .map(|(_, name)| *name)
}

/// Folders where a program can be put without administrator rights.
fn user_folder(path: &str) -> bool {
    path.to_lowercase().contains(r"\users\")
}

fn signer(s: &Signature) -> String {
    match (s.state, &s.publisher) {
        (State::Signed, Some(p)) => format!("Signed by {p}"),
        (State::Signed, None) => "Signed".into(),
        (State::Unsigned, _) => "Not signed, so Windows can't tell who made it".into(),
        (State::Changed, _) => "The file no longer matches its signature".into(),
        (State::Untrusted, Some(p)) => format!("Signed by {p}, but Windows doesn't accept the certificate"),
        (State::Untrusted, None) => "Signed with a certificate Windows doesn't accept".into(),
        (State::Unknown, _) => "Signature not checked".into(),
    }
}

/// What one program shows by itself.
fn judge(p: &Proc, parent: Option<&Proc>) -> Vec<Finding> {
    let Some(path) = &p.path else { return vec![] };
    let mut found = vec![];
    let lower = p.name.to_lowercase();
    let unsigned = p.signature.state == State::Unsigned;
    let base = || Finding {
        subject: p.name.clone(),
        evidence: vec![format!("File: {path}"), signer(&p.signature)],
        path: Some(path.clone()),
        ..Default::default()
    };
    let microsoft = p.signature.state == State::Signed && p.signature.publisher.as_deref().is_some_and(|p| p.starts_with("Microsoft"));
    if WINDOWS_ONLY.contains(&lower.as_str()) && !part_of_windows(path) && !microsoft && p.signature.state != State::Unknown {
        found.push(Finding {
            key: format!("name|{path}"),
            severity: Severity::High,
            title: format!("{} is running from the wrong place", p.name),
            why: "This name belongs to a part of Windows that only runs from the Windows folder. Harmful programs sometimes borrow such names to blend in.".into(),
            next: "Scan the file with your antivirus. If you don't recognise the folder, block it in the firewall until you know more.".into(),
            ..base()
        });
    }
    if p.signature.state == State::Changed {
        found.push(Finding {
            key: format!("changed|{path}"),
            severity: Severity::Medium,
            title: format!("{} was changed after it was signed", p.name),
            why: "The file is not exactly what its maker released. Game mods and patches do this, and so does malware.".into(),
            next: "If you modded this program, mark it as fine. If not, scan it and install it again from its official site.".into(),
            ..base()
        });
    }
    if let Some(folder) = odd_folder(path).filter(|_| unsigned) {
        found.push(Finding {
            key: format!("folder|{path}"),
            severity: Severity::Low,
            title: format!("{} runs from an unusual folder", p.name),
            why: format!("It runs from {folder} and isn't signed. Installers do this for a short while; most programs that stay don't."),
            next: "If you just installed or updated something, this is probably it. If not, scan the file with your antivirus.".into(),
            ..base()
        });
    }
    if let Some(parent) = parent.filter(|x| DOCUMENT_APPS.contains(&x.name.to_lowercase().as_str()) && COMMAND_TOOLS.contains(&lower.as_str())) {
        let mut f = Finding {
            key: format!("parent|{}|{path}", parent.name),
            severity: Severity::Medium,
            title: format!("{} started {}", parent.name, p.name),
            why: "A document program rarely needs a command tool. Harmful documents use this to run commands.".into(),
            next: "If you didn't run a macro or add-in yourself, close the document and scan it with your antivirus.".into(),
            ..base()
        };
        f.evidence.push(format!("Started by {} (process {})", parent.name, parent.pid));
        // Blocking a part of Windows is not on offer.
        f.path = None;
        found.push(f);
    }
    if unsigned && !p.ports.is_empty() {
        let mut f = Finding {
            key: format!("port|{path}"),
            severity: Severity::Low,
            title: format!("{} waits for connections from other devices", p.name),
            why: "It isn't signed and has a port open that isn't limited to this PC. Games, servers and developer tools do this normally. The firewall may still block it.".into(),
            next: "If you don't share anything with this program, block it in the firewall.".into(),
            ..base()
        };
        f.evidence.push(format!("Open ports: {}", p.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", ")));
        found.push(f);
    }
    found
}

/// A connection to an address on the threat list.
fn judge_address(name: &str, path: Option<&str>, signature: &Signature, ip: IpAddr, kind: Kind, listed: &crate::threats::Listed) -> Finding {
    let called = kind != Kind::In;
    let severity = match (called, signature.state) {
        (false, _) => Severity::Medium,
        (true, State::Unsigned | State::Changed) => Severity::Critical,
        _ => Severity::High,
    };
    Finding {
        key: format!("listed|{}|{ip}|{}", path.unwrap_or(name), kind.text()),
        severity,
        title: if called { format!("{name} exchanged data with a listed address") } else { format!("A listed address connected to {name}") },
        why: "Spamhaus lists this address range as run by criminals or taken over by them. File sharing and scans from outside can also touch such addresses, so this alone doesn't prove an infection.".into(),
        subject: name.into(),
        evidence: vec![
            format!("Address {ip}, inside {} (Spamhaus record {})", listed.range, listed.record),
            path.map_or_else(|| "File unknown".into(), |p| format!("File: {p}")),
            signer(signature),
        ],
        next: "Block the address, then scan the PC with your antivirus. If you don't know the program, close it as well.".into(),
        path: path.map(String::from),
        ip: Some(ip),
    }
}

fn judge_startup(e: &startup::Entry, s: &Signature, before: Option<&String>) -> Finding {
    let severity = match s.state {
        State::Signed => Severity::Info,
        State::Unsigned | State::Changed => Severity::Medium,
        _ => Severity::Low,
    };
    let mut evidence = vec![format!("Where: {}", e.place), format!("Runs: {}", e.command), signer(s)];
    if let Some(b) = before {
        evidence.push(format!("Before: {b}"));
    }
    Finding {
        key: format!("startup|{}|{}", e.key(), e.command),
        severity,
        title: if before.is_some() { format!("{} now starts something else", e.name) } else { format!("{} was added to startup", e.name) },
        why: "It will run by itself whenever Windows starts or you sign in. Programs you install often do this, and so does unwanted software.".into(),
        subject: e.name.clone(),
        evidence,
        next: "If you just installed or updated it, mark it as fine. If you don't want it, turn it off in Task Manager under Startup apps.".into(),
        path: None,
        ip: None,
    }
}

fn setting(key: &str) -> (&'static str, Severity, &'static str) {
    match key {
        "hosts" => ("The hosts file changed", Severity::Medium, "This file can send a website's name to a different server. Ad blockers edit it, and so does malware."),
        "proxy" => ("The proxy setting changed", Severity::Medium, "A proxy passes your web traffic through another computer. Some VPN and work tools set one."),
        "remote desktop" => ("Remote Desktop was switched", Severity::Medium, "When it is on, this PC can be controlled from another computer."),
        _ => ("The DNS servers changed", Severity::Low, "DNS servers turn website names into addresses. They also change when you switch network or use a VPN."),
    }
}

fn shown(v: &str) -> String {
    let short: String = v.chars().take(300).collect();
    if v.is_empty() { "nothing".into() } else if short.len() < v.len() { format!("{short}…") } else { short }
}

/// `before` is empty only before the very first look, which has nothing to compare with.
fn judge_settings(before: &HashMap<String, String>, now: &HashMap<String, String>) -> Vec<Finding> {
    let mut found: Vec<Finding> = now
        .iter()
        .filter_map(|(k, v)| Some((k, v, before.get(k).filter(|b| *b != v)?)))
        .map(|(k, v, old)| {
            let (title, severity, why) = setting(k);
            Finding {
                key: format!("setting|{k}|{v}"),
                severity,
                title: title.into(),
                why: why.into(),
                subject: "Windows".into(),
                evidence: vec![format!("Before: {}", shown(old)), format!("Now: {}", shown(v))],
                next: "If you or a program you trust changed this, mark it as fine. If not, change it back and scan the PC.".into(),
                ..Default::default()
            }
        })
        .collect();
    found.sort_by(|a, b| a.key.cmp(&b.key));
    found
}

fn judge_protection(p: &Protection) -> Vec<Finding> {
    let off = |key: &str, title: &str, why: &str, next: &str| Finding {
        key: format!("protection|{key}"),
        severity: Severity::High,
        title: title.into(),
        why: why.into(),
        subject: "Windows".into(),
        evidence: vec!["Reported by Windows".into()],
        next: next.into(),
        ..Default::default()
    };
    let mut found = vec![];
    if p.antivirus == Some(false) {
        found.push(off("antivirus", "Antivirus needs attention", "Windows says your antivirus is off or out of date, so harmful files may not be stopped.", "Open Windows Security and turn protection on or update it."));
    }
    if p.firewall == Some(false) {
        found.push(off("firewall", "The firewall is off", "Without it, other devices on the network can reach programs on this PC.", "Open Windows Security, then Firewall & network protection, and turn it on."));
    }
    if p.uac == Some(false) {
        found.push(off("uac", "Windows doesn't ask before big changes", "User Account Control is off, so any program can change Windows without you seeing a question.", "Turn it on in Control Panel, under Change User Account Control settings."));
    }
    found
}

type Health = unsafe extern "system" fn(u32, *mut WSC_SECURITY_PROVIDER_HEALTH) -> windows::core::HRESULT;

/// Windows Server has no Security Center. Linked the usual way, its missing file would stop the whole app from starting.
fn security_center() -> Option<Health> {
    static ASK: std::sync::OnceLock<Option<Health>> = std::sync::OnceLock::new();
    *ASK.get_or_init(|| unsafe {
        let file = LoadLibraryExW(windows::core::w!("wscapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let ask = GetProcAddress(file, windows::core::s!("WscGetSecurityProviderHealth"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Health>(ask))
    })
}

fn healthy(provider: u32) -> Option<bool> {
    let mut health = WSC_SECURITY_PROVIDER_HEALTH::default();
    unsafe { security_center()?(provider, &mut health) }.ok().ok()?;
    match health.0 {
        0 => Some(true),
        h if h == WSC_SECURITY_PROVIDER_HEALTH_POOR.0 => Some(false),
        // Not monitored, or resting while another product works.
        _ => None,
    }
}

/// Windows also says "off" while it starts and its Security Center hasn't heard from anyone yet, so that counts only when
/// nothing proves otherwise and it stays that way.
fn certain(says: Option<bool>, proof: impl FnOnce() -> bool, off_since: &mut Option<Instant>) -> Option<bool> {
    const LONG_ENOUGH: Duration = Duration::from_secs(5 * 60);
    if says != Some(false) || proof() {
        *off_since = None;
        return says.map(|_| true);
    }
    (off_since.get_or_insert_with(Instant::now).elapsed() >= LONG_ENOUGH).then_some(false)
}

#[derive(Deserialize)]
struct Defender {
    #[serde(rename = "RealTimeProtectionEnabled")]
    on: bool,
    #[serde(rename = "AntivirusSignatureAge")]
    days_old: u32,
}

fn defender_works() -> bool {
    wmi::WMIConnection::with_namespace_path(r"ROOT\Microsoft\Windows\Defender")
        .and_then(|c| c.raw_query::<Defender>("SELECT RealTimeProtectionEnabled, AntivirusSignatureAge FROM MSFT_MpComputerStatus"))
        .is_ok_and(|l| l.first().is_some_and(|d| d.on && d.days_old < 7))
}

#[derive(Deserialize)]
struct Product {
    #[serde(rename = "displayName")]
    name: String,
    #[serde(rename = "pathToSignedProductExe")]
    path: Option<String>,
}

/// An antivirus that was removed can stay on Windows' list for years.
fn still_there(p: &Product) -> bool {
    p.path.as_deref().is_none_or(|p| !p.contains(r":\") || std::path::Path::new(p.trim_matches('"')).exists())
}

/// `off_since` is for the antivirus and the firewall.
fn protection(off_since: &mut [Option<Instant>; 2]) -> Protection {
    let names = wmi::WMIConnection::with_namespace_path(r"ROOT\SecurityCenter2")
        .and_then(|c| c.raw_query::<Product>("SELECT displayName, pathToSignedProductExe FROM AntiVirusProduct"))
        .map(|l| l.into_iter().filter(still_there).map(|p| p.name).collect())
        .unwrap_or_default();
    let uac: Option<u32> = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System")
        .and_then(|k| k.get_value("EnableLUA"))
        .ok();
    Protection {
        antivirus: certain(healthy(WSC_SECURITY_PROVIDER_ANTIVIRUS.0 as u32), defender_works, &mut off_since[0]),
        antivirus_names: names,
        firewall: certain(healthy(WSC_SECURITY_PROVIDER_FIREWALL.0 as u32), crate::firewall::is_on, &mut off_since[1]),
        uac: uac.map(|v| v != 0),
    }
}

/// Settings worth noticing when they change. A value that cannot be read is left out, so it never looks like a change.
fn settings_now() -> HashMap<String, String> {
    let mut now = HashMap::new();
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    if let Ok(text) = std::fs::read(format!(r"{root}\System32\drivers\etc\hosts")) {
        let text = String::from_utf8_lossy(&text);
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
        now.insert("hosts".into(), lines.join("; "));
    }
    if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings") {
        let on = k.get_value::<u32, _>("ProxyEnable").unwrap_or(0) != 0;
        let text = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
        let manual = if on { text("ProxyServer") } else { String::new() };
        now.insert("proxy".into(), [manual, text("AutoConfigURL")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; "));
    }
    if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\Terminal Server") {
        if let Ok(denied) = k.get_value::<u32, _>("fDenyTSConnections") {
            now.insert("remote desktop".into(), if denied == 0 { "on" } else { "off" }.into());
        }
    }
    let mut dns: Vec<String> = devices::networks()
        .into_iter()
        .filter(|n| n.gateways.as_ref().is_some_and(|g| !g.is_empty()))
        .flat_map(|n| n.dns.unwrap_or_default())
        .collect();
    dns.sort();
    dns.dedup();
    // Offline there are none, which is not a change of servers.
    if !dns.is_empty() {
        now.insert("dns".into(), dns.join(", "));
    }
    now
}

#[derive(Deserialize)]
struct Cached {
    #[serde(rename = "Entry")]
    entry: Option<String>,
    #[serde(rename = "Data")]
    data: Option<String>,
}

/// Names Windows already looked up for other programs. Reading them asks nobody anything.
fn host_names() -> HashMap<IpAddr, String> {
    wmi::WMIConnection::with_namespace_path(r"ROOT\StandardCimv2")
        .and_then(|c| c.raw_query::<Cached>("SELECT Entry, Data FROM MSFT_DNSClientCache WHERE Type = 1 OR Type = 28"))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| Some((c.data?.parse().ok()?, c.entry?.trim_end_matches('.').to_string())))
        .collect()
}

/// An alert is only told once, so it never goes out before the file was looked at.
fn checked(s: &Signature, path: Option<&str>) -> Signature {
    match path {
        Some(p) if s.state == State::Unknown => signature::check(p),
        _ => s.clone(),
    }
}

struct Every(Duration, Option<Instant>);

impl Every {
    fn due(&mut self) -> bool {
        let due = self.1.is_none_or(|t| t.elapsed() >= self.0);
        if due {
            self.1 = Some(Instant::now());
        }
        due
    }
}

pub struct Watcher {
    system: System,
    signatures: HashMap<String, (Option<SystemTime>, Signature)>,
    /// Process number and start time, because Windows reuses the numbers.
    seen: Option<HashMap<(u32, u64), (String, Option<String>)>>,
    /// When each alert was last written, so the same one isn't saved every round.
    saved: HashMap<String, Instant>,
    names: Every,
    addresses: Every,
    slow: Every,
    off_since: [Option<Instant>; 2],
}

impl Watcher {
    pub fn new() -> Option<Self> {
        let every = |s| Every(Duration::from_secs(s), None);
        Some(Self { system: System::new().ok()?, signatures: HashMap::new(), seen: None, saved: HashMap::new(), names: every(20), addresses: every(10), slow: every(60), off_since: [None; 2] })
    }

    /// `fresh` looks at the file again, which a new start of the program calls for.
    fn signature(&mut self, path: &str, fresh: bool, until: Instant) -> Signature {
        if let Some((_, s)) = self.signatures.get(path).filter(|_| !fresh) {
            return s.clone();
        }
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((m, s)) = self.signatures.get(path) {
            if *m == modified {
                return s.clone();
            }
        }
        // Large files take a moment to check, so the first round is spread out.
        if Instant::now() > until {
            return Signature::default();
        }
        let s = signature::check(path);
        self.signatures.insert(path.into(), (modified, s.clone()));
        s
    }

    fn programs(&mut self, now: i64, out: &Mutex<Findings>) -> Vec<Proc> {
        let what = ProcessRefreshKind::nothing().with_cpu().with_memory().with_exe(UpdateKind::OnlyIfNotSet);
        self.system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
        let mut ports: HashMap<u32, Vec<u16>> = HashMap::new();
        for l in net::open_ports() {
            ports.entry(l.pid).or_default().push(l.port);
        }
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let mut procs: Vec<Proc> = self
            .system
            .processes()
            .iter()
            .filter(|(pid, _)| pid.as_u32() != 0)
            .map(|(pid, p)| {
                let pid = pid.as_u32();
                let mut open = ports.remove(&pid).unwrap_or_default();
                open.sort();
                Proc {
                    pid,
                    parent: p.parent().map(|x| x.as_u32()),
                    name: p.name().to_string_lossy().to_string(),
                    path: p.exe().map(|e| e.display().to_string()).filter(|e| !e.is_empty()).or_else(|| net::process_path(pid)),
                    cpu: p.cpu_usage() as f64 / threads,
                    memory: p.memory(),
                    started: p.start_time(),
                    ports: open,
                    signature: Signature::default(),
                }
            })
            .collect();
        let until = Instant::now() + Duration::from_millis(400);
        for p in &mut procs {
            let new = self.seen.as_ref().is_some_and(|s| !s.contains_key(&(p.pid, p.started)));
            if let Some(path) = &p.path {
                p.signature = self.signature(path, new, until);
            }
        }
        let current: HashMap<(u32, u64), (String, Option<String>)> =
            procs.iter().map(|p| ((p.pid, p.started), (p.name.clone(), p.path.clone()))).collect();
        if let Some(before) = self.seen.replace(current.clone()) {
            let name_of = |pid: u32| procs.iter().find(|p| p.pid == pid).map(|p| p.name.clone());
            let event = |started, pid, (name, path): &(String, Option<String>), parent| Event { t: now, started, pid, name: name.clone(), path: path.clone(), parent };
            let ended = before.iter().filter(|(k, _)| !current.contains_key(k)).map(|(k, v)| event(false, k.0, v, None));
            let started = procs.iter().filter(|p| !before.contains_key(&(p.pid, p.started))).map(|p| {
                event(true, p.pid, &(p.name.clone(), p.path.clone()), p.parent.and_then(name_of))
            });
            let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
            for e in ended.chain(started).collect::<Vec<_>>() {
                o.events.push_front(e);
            }
            o.events.truncate(400);
        }
        procs
    }

    pub fn step(&mut self, net: &Net, threats: &Threats, db: &Mutex<Db>, out: &Mutex<Findings>) -> Result<(), String> {
        fn text(e: impl std::fmt::Display) -> String {
            e.to_string()
        }
        let db = || db.lock().unwrap_or_else(|e| e.into_inner());
        let now = Local::now();
        let (t, today) = (now.timestamp_millis(), now.date_naive());
        if self.names.due() {
            net.learn_hosts(host_names());
        }
        let procs = self.programs(t, out);
        let mut found: Vec<Finding> = procs
            .iter()
            .flat_map(|p| judge(p, p.parent.and_then(|id| procs.iter().find(|x| x.pid == id && x.started <= p.started))))
            .collect();
        if self.addresses.due() {
            found.extend(self.connections(net, threats));
        }
        if self.slow.due() {
            // Checked a little at a time together with the programs, so the first list may take a few rounds.
            let until = Instant::now() + Duration::from_millis(1500);
            let entries: Vec<(startup::Entry, Signature)> = startup::read()
                .into_iter()
                .map(|e| {
                    let s = e.path.clone().map(|p| self.signature(&p, true, until)).unwrap_or_default();
                    (e, s)
                })
                .collect();
            let protection = protection(&mut self.off_since);
            // Also forgets that it was marked as fine, so the next time it is really off isn't kept quiet.
            for (key, on) in [("protection|antivirus", protection.antivirus), ("protection|firewall", protection.firewall), ("protection|uac", protection.uac)] {
                if on == Some(true) {
                    db().delete_alert(key).map_err(text)?;
                    self.saved.remove(key);
                }
            }
            let settings = settings_now();
            found.extend(judge_protection(&protection));
            found.extend(self.changes(&mut db(), &entries, &settings, &procs).map_err(text)?);
            found.extend(unusual_uploads(&db(), today).map_err(text)?);
            found.extend(new_devices(&db()).map_err(text)?);
            let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
            (o.startup, o.protection) = (entries, protection);
        }
        self.saved.retain(|_, at| at.elapsed().as_secs() < 60);
        found.retain(|f| !self.saved.contains_key(&f.key));
        db().save_alerts(t, &found).map_err(text)?;
        self.saved.extend(found.into_iter().map(|f| (f.key, Instant::now())));
        let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
        (o.procs, o.checked) = (procs, Some(t));
        Ok(())
    }

    fn connections(&mut self, net: &Net, threats: &Threats) -> Vec<Finding> {
        let mut found = vec![];
        let until = Instant::now() + Duration::from_millis(300);
        for app in net.apps() {
            let internet: HashSet<(IpAddr, Kind)> =
                app.connections.iter().filter(|c| crate::geo::is_public(c.remote)).map(|c| (c.remote, c.kind)).collect();
            if internet.is_empty() {
                continue;
            }
            let signature = app.path.as_deref().map(|p| self.signature(p, false, until)).unwrap_or_default();
            for (ip, kind) in &internet {
                if let Some(listed) = threats.find(*ip) {
                    found.push(judge_address(&app.name, app.path.as_deref(), &signature, *ip, *kind, &listed));
                }
            }
            if let Some(path) = app.path.as_ref().filter(|p| signature.state == State::Unsigned && user_folder(p)) {
                found.push(Finding {
                    key: format!("internet|{path}"),
                    severity: Severity::Info,
                    title: format!("{} uses the internet and isn't signed", app.name),
                    why: "Many small and home-made programs aren't signed. It's worth knowing which of them go online.".into(),
                    subject: app.name.clone(),
                    evidence: vec![format!("File: {path}"), signer(&signature), format!("Servers contacted now: {}", internet.len())],
                    next: "If you know this program, mark it as fine. If not, look up its folder and scan it.".into(),
                    path: Some(path.clone()),
                    ip: None,
                });
            }
        }
        found
    }

    /// Compares with the last look, also from before the app was closed, and then remembers this one.
    fn changes(&self, db: &mut Db, entries: &[(startup::Entry, Signature)], settings: &HashMap<String, String>, procs: &[Proc]) -> rusqlite::Result<Vec<Finding>> {
        let mut found = vec![];
        let before = db.baseline("startup")?;
        let now: HashMap<String, String> = entries.iter().map(|(e, _)| (e.key(), e.command.clone())).collect();
        if !before.is_empty() {
            for (e, s) in entries.iter().filter(|(e, _)| !e.windows && before.get(&e.key()) != Some(&e.command)) {
                found.push(judge_startup(e, &checked(s, e.path.as_deref()), before.get(&e.key())));
            }
        }
        // Without administrator rights tasks can't be read; an unread list must not replace a full one.
        if before != now && !now.is_empty() {
            db.save_baseline("startup", &now)?;
        }

        let before = db.baseline("settings")?;
        found.extend(judge_settings(&before, settings));
        let mut merged = before.clone();
        merged.extend(settings.clone());
        if merged != before {
            db.save_baseline("settings", &merged)?;
        }

        let before = db.baseline("ports")?;
        let mut known = before.clone();
        for p in procs.iter().filter(|p| !p.ports.is_empty()) {
            let Some(path) = p.path.as_ref().filter(|p| !part_of_windows(p)) else { continue };
            let ports = p.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
            if known.insert(path.clone(), ports.clone()).is_some() || before.is_empty() {
                continue;
            }
            // An unsigned one already has its own alert.
            let signature = checked(&p.signature, Some(path));
            if signature.state == State::Signed {
                found.push(Finding {
                    key: format!("listens|{path}"),
                    severity: Severity::Info,
                    title: format!("{} began waiting for connections", p.name),
                    why: "It opened a port that other devices could reach, which it hadn't done while Ultimate Toolset was open before.".into(),
                    subject: p.name.clone(),
                    evidence: vec![format!("File: {path}"), signer(&signature), format!("Open ports: {ports}")],
                    next: "Normal for games, sharing and calls. If you don't need it, block it in the firewall.".into(),
                    path: Some(path.clone()),
                    ip: None,
                });
            }
        }
        if known.len() != before.len() {
            db.save_baseline("ports", &known)?;
        }
        Ok(found)
    }
}

/// Far more sent today than on the days before. Needs three earlier days to compare with.
fn unusual_uploads(db: &Db, today: NaiveDate) -> rusqlite::Result<Vec<Finding>> {
    const LEAST: u64 = 500 << 20;
    let mb = |b: u64| format!("{} MB", b >> 20);
    Ok(db
        .uploads(today)?
        .into_iter()
        .filter(|u| u.days >= 3 && u.today >= LEAST && u.today > 10 * u.usual)
        .map(|u| Finding {
            key: format!("upload|{today}|{}", u.path.as_deref().unwrap_or(&u.name)),
            severity: Severity::Low,
            title: format!("{} sent much more than usual", u.name),
            why: "It uploaded over ten times its daily average. Backups, streams and file sharing do this too.".into(),
            subject: u.name.clone(),
            evidence: vec![format!("Sent today: {}", mb(u.today)), format!("Usual day: {}", mb(u.usual))],
            next: "If you know what it was sending, mark it as fine. If not, see on the World map where it went.".into(),
            path: u.path,
            ip: None,
        })
        .collect())
}

fn new_devices(db: &Db) -> rusqlite::Result<Vec<Finding>> {
    Ok(db
        .devices()?
        .0
        .into_iter()
        .filter(|d| d.new)
        .map(|d| {
            let name = d.name.clone().or_else(|| devices::maker(&d.mac)).unwrap_or_else(|| "Unknown device".into());
            Finding {
                key: format!("device|{}", d.mac),
                severity: Severity::Info,
                title: format!("New on your network: {name}"),
                why: "It was first seen in the last day.".into(),
                subject: name,
                evidence: vec![format!("Hardware address {}", d.mac), format!("Address {}", d.ips.join(", "))],
                next: "If it isn't yours or a guest's, change your Wi-Fi password.".into(),
                ..Default::default()
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(state: State, by: &str) -> Signature {
        Signature { state, publisher: Some(by.into()).filter(|s: &String| !s.is_empty()) }
    }
    fn proc(name: &str, path: &str, signature: Signature) -> Proc {
        Proc { pid: 5, name: name.into(), path: Some(path.into()), signature, ..Default::default() }
    }
    fn levels(f: &[Finding]) -> Vec<Severity> {
        f.iter().map(|f| f.severity).collect()
    }

    #[test]
    fn ordinary_programs_raise_nothing() {
        for p in [
            proc("svchost.exe", r"C:\Windows\System32\svchost.exe", signed(State::Signed, "Microsoft Windows")),
            proc("game.exe", r"D:\Games\game.exe", signed(State::Unsigned, "")),
            proc("setup.exe", r"C:\Users\a\AppData\Local\Temp\setup.exe", signed(State::Signed, "Valve Corp.")),
            proc("svchost.exe", r"D:\x\svchost.exe", Signature::default()),
        ] {
            assert_eq!(judge(&p, None), vec![], "{}", p.name);
        }
    }

    #[test]
    fn borrowed_names_changed_files_and_odd_folders_stand_out() {
        let unsigned = || signed(State::Unsigned, "");
        assert_eq!(levels(&judge(&proc("SvcHost.exe", r"D:\x\svchost.exe", unsigned()), None)), [Severity::High]);
        assert_eq!(levels(&judge(&proc("a.exe", r"D:\a.exe", signed(State::Changed, "A")), None)), [Severity::Medium]);
        let temp = proc("a.exe", r"C:\Users\a\AppData\Local\Temp\a.exe", unsigned());
        assert_eq!(levels(&judge(&temp, None)), [Severity::Low]);
        let open = Proc { ports: vec![8080], ..proc("a.exe", r"D:\a.exe", unsigned()) };
        assert!(judge(&open, None)[0].evidence.iter().any(|e| e.contains("8080")));
        let word = proc("WINWORD.EXE", r"C:\Office\WINWORD.EXE", signed(State::Signed, "Microsoft Corporation"));
        let shell = proc("powershell.exe", r"C:\Windows\System32\powershell.exe", signed(State::Signed, "Microsoft Windows"));
        let found = judge(&shell, Some(&word));
        assert_eq!((levels(&found), found[0].path.clone()), (vec![Severity::Medium], None));
        assert_eq!(judge(&shell, Some(&shell)), vec![]);
    }

    #[test]
    fn a_listed_address_is_worse_when_the_program_called_it() {
        let listed = crate::threats::Listed { range: "1.10.16.0/20".into(), record: "SBL1".into() };
        let level = |s, k| judge_address("a.exe", Some(r"D:\a.exe"), &signed(s, ""), "1.10.16.1".parse().unwrap(), k, &listed).severity;
        assert_eq!(level(State::Unsigned, Kind::Out), Severity::Critical);
        assert_eq!(level(State::Signed, Kind::Out), Severity::High);
        assert_eq!(level(State::Unsigned, Kind::In), Severity::Medium);
    }

    #[test]
    fn settings_only_count_when_they_change() {
        let map = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<HashMap<_, _>>();
        assert!(judge_settings(&map(&[]), &map(&[("hosts", "1.1.1.1 a")])).is_empty(), "the first look");
        assert!(judge_settings(&map(&[("hosts", ""), ("dns", "1.1.1.1")]), &map(&[("hosts", "")])).is_empty(), "offline");
        let f = judge_settings(&map(&[("hosts", ""), ("proxy", "")]), &map(&[("hosts", "6.6.6.6 bank.pl"), ("proxy", "")]));
        assert_eq!((f.len(), f[0].severity), (1, Severity::Medium));
        assert_eq!(f[0].evidence, ["Before: nothing", "Now: 6.6.6.6 bank.pl"]);
    }

    #[test]
    fn protection_counts_as_off_only_when_it_stays_off() {
        let mut since = None;
        assert_eq!(certain(Some(false), || false, &mut since), None);
        assert!(since.is_some());
        assert_eq!(certain(Some(false), || true, &mut since), Some(true));
        assert_eq!(since, None);
        since = Instant::now().checked_sub(Duration::from_secs(301));
        assert_eq!(certain(Some(false), || false, &mut since), Some(false));
        assert_eq!(certain(None, || false, &mut since), None);
        assert_eq!(since, None);
        assert_eq!(certain(Some(true), || false, &mut since), Some(true));
    }

    #[test]
    #[ignore = "needs this PC's own protection to be on"]
    fn windows_proves_its_own_protection() {
        assert!(defender_works() && crate::firewall::is_on());
    }

    #[test]
    fn protection_that_is_unknown_is_not_reported_as_off() {
        assert!(judge_protection(&Protection::default()).is_empty());
        let p = Protection { antivirus: Some(false), firewall: Some(true), uac: Some(false), ..Default::default() };
        assert_eq!(judge_protection(&p).len(), 2);
    }

    #[test]
    fn startup_changes_are_found_after_the_first_look() {
        let mut db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let w = Watcher::new().unwrap();
        let entry = |command: &str| startup::Entry { name: "A".into(), place: "Service", command: command.into(), path: None, on: true, windows: false };
        let look = |db: &mut Db, e: Vec<(startup::Entry, Signature)>| w.changes(db, &e, &HashMap::new(), &[]).unwrap();
        assert!(look(&mut db, vec![(entry("a"), Signature::default())]).is_empty());
        assert!(look(&mut db, vec![(entry("a"), Signature::default())]).is_empty());
        let f = look(&mut db, vec![(entry("b"), signed(State::Unsigned, ""))]);
        assert_eq!((f.len(), f[0].severity, f[0].title.contains("something else")), (1, Severity::Medium, true));
        assert!(look(&mut db, vec![(entry("b"), signed(State::Unsigned, ""))]).is_empty(), "told once");
    }

    #[test]
    #[ignore = "looks at this PC"]
    fn live() {
        let db = Mutex::new(Db::open(std::path::Path::new(":memory:")).unwrap());
        let (net, out) = (Net::start(), Mutex::new(Findings::default()));
        let threats = Threats::new(std::env::var("TOOLSET_DROP").unwrap_or_default().into());
        let mut w = Watcher::new().unwrap();
        for _ in 0..12 {
            let t = Instant::now();
            w.step(&net, &threats, &db, &out).unwrap();
            print!("{:?} ", t.elapsed());
            std::thread::sleep(Duration::from_millis(1000));
        }
        let o = out.lock().unwrap();
        let count = |s| o.procs.iter().filter(|p| p.signature.state == s).count();
        println!("\n{} programs: {} signed, {} unsigned, {} changed, {} untrusted, {} unknown", o.procs.len(), count(State::Signed), count(State::Unsigned), count(State::Changed), count(State::Untrusted), count(State::Unknown));
        println!("unknown: {:?}", o.procs.iter().filter(|p| p.signature.state == State::Unknown).map(|p| (&p.name, &p.path)).take(12).collect::<Vec<_>>());
        println!("{:?}\nsettings {:?}\nstartup {} events {}", o.protection, settings_now().keys(), o.startup.len(), o.events.len());
        println!("hosts known: {}", host_names().len());
        for a in db.lock().unwrap().alerts().unwrap() {
            println!("[{:?}] {} | {:?}", a.finding.severity, a.finding.title, a.finding.evidence);
        }
    }
}
