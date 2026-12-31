//! What Windows knows about itself, and a health check made from it. Reads only, and only when asked.
use crate::gear;
use crate::inventory::{Inventory, query};
use crate::net;
use crate::security::Protection;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use windows::Win32::NetworkManagement::IpHelper::{ConvertInterfaceLuidToAlias, FreeMibTable, GetIpForwardTable2, MIB_IPFORWARD_TABLE2};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_INET};
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EvtClose, EvtFormatMessage, EvtFormatMessageEvent, EvtNext, EvtOpenPublisherMetadata, EvtQuery, EvtQueryChannelPath,
    EvtQueryForwardDirection, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml,
};
use windows::core::{HSTRING, PCWSTR};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

const DAY: i64 = 86_400_000;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Windows {
    pub name: Option<String>,
    pub version: Option<String>,
    pub build: Option<String>,
    pub installed: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Good,
    Look,
    Bad,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub state: State,
    pub title: String,
    pub detail: String,
    /// The Windows tool that can fix it, by its name in `open`.
    pub tool: Option<&'static str>,
}

/// The same error, however often it happened.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub source: String,
    pub id: u32,
    pub count: u32,
    pub first: i64,
    pub last: i64,
    pub message: String,
    /// The program it names, when it is about one.
    pub about: Option<String>,
    pub meaning: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Installed {
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub date: Option<String>,
    pub size: Option<u64>,
    /// When Windows last wrote to its entry.
    #[serde(skip)]
    pub touched: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Service {
    pub name: String,
    pub id: String,
    pub running: bool,
    pub start: &'static str,
    pub path: Option<String>,
    pub failed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Driver {
    pub name: String,
    pub maker: Option<String>,
    pub version: Option<String>,
    pub date: Option<String>,
    pub signed: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Update {
    pub id: String,
    pub kind: String,
    pub date: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Port {
    pub port: u16,
    pub pid: u32,
    pub program: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Route {
    pub to: String,
    pub via: Option<String>,
    pub adapter: String,
    pub metric: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Diagnosis {
    pub at: i64,
    pub windows: Windows,
    pub checks: Vec<Check>,
    /// None when Windows refused the event log.
    pub errors: Option<Vec<Problem>>,
    pub apps: Vec<Installed>,
    pub services: Vec<Service>,
    pub drivers: Vec<Driver>,
    pub updates: Vec<Update>,
    pub ports: Vec<Port>,
    pub routes: Vec<Route>,
    /// Name and value. Anything that looks like a password or key is left out.
    pub variables: Vec<(String, String)>,
    /// Devices Windows has trouble with.
    pub broken: Vec<String>,
}

/// What the rest of the app already measures.
#[derive(Default)]
pub struct Known {
    pub uptime: Option<u64>,
    /// Drive letter, bytes free, share used.
    pub volumes: Vec<(String, u64, f64)>,
    pub warn_disk: f64,
    pub warn_cpu_temp: f64,
    /// Averages of the last hour: temperature and load.
    pub cpu: Option<(f64, f64)>,
    pub protection: Protection,
    /// Drive number and life left in percent.
    pub lives: Vec<(u32, u8)>,
}

pub fn read(known: Known, inventory: Option<&Inventory>, now: i64) -> Diagnosis {
    let restart = restart_waiting();
    let mut d = std::thread::scope(|s| {
        let (errors, services, drivers) = (s.spawn(move || errors(now)), s.spawn(services), s.spawn(drivers));
        let (updates, broken) = (s.spawn(updates), s.spawn(broken));
        Diagnosis {
            at: now,
            windows: windows(),
            apps: apps(),
            ports: ports(),
            routes: routes(),
            variables: variables(),
            errors: errors.join().ok().flatten(),
            services: services.join().unwrap_or_default(),
            drivers: drivers.join().unwrap_or_default(),
            updates: updates.join().unwrap_or_default(),
            broken: broken.join().unwrap_or_default(),
            checks: vec![],
        }
    });
    d.checks = checks(&d, &known, inventory, restart, now);
    d.checks.extend(gear::read(&d.drivers, now));
    d
}

fn times(n: u32) -> String {
    if n == 1 { "once".into() } else { format!("{n} times") }
}

fn checks(d: &Diagnosis, k: &Known, inventory: Option<&Inventory>, restart: bool, now: i64) -> Vec<Check> {
    use State::*;
    let mut out = vec![];
    let mut add = |name, state, title: String, detail: String, tool| out.push(Check { name, state, title, detail, tool });

    match k.cpu {
        None => add("Cooling", Unknown, "No CPU temperature".into(), "Core Temp isn't giving a reading, so this can't be checked.".into(), None),
        Some((t, load)) => {
            let now = format!("The CPU averaged {t:.0} °C at {load:.0}% load over the last hour the app was open.");
            if t >= k.warn_cpu_temp {
                add("Cooling", Bad, "The CPU is too hot".into(), format!("{now} Check that the fan turns and the cooler sits tight."), None)
            } else if t >= 70.0 && load < 40.0 {
                add("Cooling", Look, "The CPU runs hot for so little work".into(), format!("{now} Dust, old paste or a small cooler are the usual causes."), None)
            } else {
                add("Cooling", Good, "The CPU stays cool enough".into(), now, None)
            }
        }
    }

    let full: Vec<_> = k.volumes.iter().filter(|v| v.2 >= k.warn_disk - 10.0).collect();
    let gb = |b: u64| format!("{:.0} GB", b as f64 / (1u64 << 30) as f64);
    match full.iter().max_by(|a, b| a.2.total_cmp(&b.2)) {
        _ if k.volumes.is_empty() => add("Drive space", Unknown, "Drive space isn't known yet".into(), String::new(), None),
        None => add("Drive space", Good, "Every drive has room".into(), k.volumes.iter().map(|v| format!("{} {} free", v.0, gb(v.1))).collect::<Vec<_>>().join(", "), None),
        Some(worst) => add(
            "Drive space",
            if worst.2 >= k.warn_disk { Bad } else { Look },
            format!("{} is getting full", full.iter().map(|v| v.0.as_str()).collect::<Vec<_>>().join(" and ")),
            full.iter().map(|v| format!("{} is {:.0}% full, with {} left", v.0, v.2, gb(v.1))).collect::<Vec<_>>().join(". "),
            Some("storage"),
        ),
    }

    let ill: Vec<_> = inventory.iter().flat_map(|i| &i.drives).filter(|d| d.health.is_some_and(|h| h != "Healthy")).map(|d| d.model.clone()).collect();
    let worn: Vec<_> = k.lives.iter().filter(|l| l.1 < 20).collect();
    if !ill.is_empty() || !worn.is_empty() {
        add("Drive health", Bad, "A drive may be failing".into(), format!("{}Back up what matters to you now.", if ill.is_empty() { "A drive has under 20% of its life left. ".into() } else { format!("Windows reports trouble with {}. ", ill.join(", ")) }), None)
    } else if inventory.is_none_or(|i| i.drives.iter().all(|d| d.health.is_none())) {
        add("Drive health", Unknown, "Windows doesn't say how the drives are".into(), String::new(), None)
    } else {
        let least = k.lives.iter().map(|l| l.1).min();
        add("Drive health", Good, "The drives are healthy".into(), least.map_or("Windows reports no trouble.".into(), |l| format!("Windows reports no trouble. The most worn one has {l}% of its life left.")), None)
    }

    if let Some(errors) = &d.errors {
        let total = |f: &dyn Fn(&Problem) -> bool| errors.iter().filter(|e| f(e)).fold((0, 0), |(n, last), e| (n + e.count, last.max(e.last)));
        let blue = total(&|e| e.id == 1001 && (e.source.contains("WER-SystemErrorReporting") || e.source == "BugCheck"));
        let off = total(&|e| e.id == 41 && e.source.contains("Kernel-Power"));
        if blue.0 > 0 {
            add("Sudden stops", Bad, format!("Windows crashed with a blue screen {}", times(blue.0)), "In the last 7 days. The Errors tab has the details. Faulty drivers, memory and heat are the usual causes.".into(), Some("events"))
        } else if off.0 > 0 {
            add("Sudden stops", Look, format!("The PC went off without shutting down {}", times(off.0)), "In the last 7 days. A power cut, holding the power button, overheating or a crash can all do this.".into(), Some("events"))
        } else {
            add("Sudden stops", Good, "No blue screens or sudden power losses".into(), "In the last 7 days.".into(), None)
        }

        let disk = total(&|e| (e.source == "disk" && [7, 11, 51, 52, 153].contains(&e.id)) || (e.source.to_lowercase().contains("ntfs") && [55, 98, 137].contains(&e.id)));
        if disk.0 > 0 {
            add("Drive errors", Bad, format!("Windows had trouble with a drive {}", times(disk.0)), "In the last 7 days. Back up what matters to you, then look at the Errors tab.".into(), Some("events"))
        } else {
            add("Drive errors", Good, "No drive errors".into(), "In the last 7 days.".into(), None)
        }

        let mut crashed: Vec<_> = errors.iter().filter(|e| e.source == "Application Error").filter_map(|e| Some((e.about.as_deref()?, e.count))).collect();
        crashed.sort_by_key(|c| std::cmp::Reverse(c.1));
        let often: Vec<_> = crashed.iter().filter(|c| c.1 >= 3).map(|c| format!("{} ({})", c.0, times(c.1))).collect();
        if often.is_empty() {
            add("App crashes", Good, "No app keeps crashing".into(), if crashed.is_empty() { "None crashed in the last 7 days.".into() } else { format!("{} crashed once or twice in the last 7 days.", crashed.iter().map(|c| c.0).collect::<Vec<_>>().join(", ")) }, None)
        } else {
            add("App crashes", Look, "An app keeps crashing".into(), format!("In the last 7 days: {}. Updating or reinstalling it often helps.", often.join(", ")), Some("apps"))
        }
    } else {
        add("Sudden stops", Unknown, "The event log could not be read".into(), "Crashes and errors can't be checked without it.".into(), Some("events"))
    }

    if d.services.is_empty() {
        add("Services", Unknown, "Windows didn't list its services".into(), String::new(), None)
    } else {
        let failed: Vec<_> = d.services.iter().filter(|s| s.failed).map(|s| s.name.as_str()).collect();
        if failed.is_empty() {
            add("Services", Good, "Every automatic service started".into(), format!("{} of {} are running.", d.services.iter().filter(|s| s.running).count(), d.services.len()), None)
        } else {
            add("Services", Look, format!("{} automatic {} stopped with an error", failed.len(), if failed.len() == 1 { "service" } else { "services" }), failed.join(", "), Some("services"))
        }
    }

    if d.broken.is_empty() {
        add("Devices", Good, "Every device works".into(), "Windows reports no driver trouble.".into(), None)
    } else {
        add("Devices", Look, "Windows has trouble with a device".into(), d.broken.join(", "), Some("devices"))
    }

    if restart {
        add("Updates", Look, "Windows is waiting for a restart".into(), "An update finishes installing when you restart.".into(), Some("update"))
    } else {
        let newest = d.updates.iter().filter_map(|u| u.date.as_deref()).max().and_then(|t| t.parse::<chrono::NaiveDate>().ok());
        let days = newest.and_then(|t| Some((chrono::DateTime::from_timestamp_millis(now)?.date_naive() - t).num_days()));
        match (newest, days) {
            (Some(t), Some(n)) if n > 45 => add("Updates", Look, format!("The newest update is {n} days old"), format!("Windows lists nothing newer than {t}. Windows Update shows if something is waiting."), Some("update")),
            (Some(t), _) => add("Updates", Good, "Updates are recent".into(), format!("The newest update is from {t}."), None),
            _ => add("Updates", Unknown, "Windows didn't list its updates".into(), String::new(), Some("update")),
        }
    }

    let p = &k.protection;
    match (p.antivirus, p.firewall) {
        (Some(true), Some(true)) => add("Protection", Good, "Antivirus and firewall are on".into(), p.antivirus_names.join(", "), None),
        (Some(false), _) => add("Protection", Bad, "No antivirus is on and up to date".into(), "Windows Security can turn one on.".into(), Some("security")),
        (_, Some(false)) => add("Protection", Bad, "The firewall is off".into(), "Windows Security can turn it on.".into(), Some("security")),
        _ => add("Protection", Unknown, "Windows doesn't say if you are protected".into(), String::new(), Some("security")),
    }

    if let Some(up) = k.uptime {
        let days = up / 86_400;
        if days >= 14 {
            add("Time since restart", Look, format!("On for {days} days without a restart"), "A restart often clears slowness and lets updates finish.".into(), None)
        } else {
            add("Time since restart", Good, "Restarted recently".into(), if days == 0 { "Less than a day ago.".into() } else { format!("{days} days ago.") }, None)
        }
    }
    out
}

/// Opens one of Windows' own tools. Changes nothing by itself.
pub fn open(tool: &str) -> Result<(), String> {
    let (program, what) = match tool {
        "storage" => ("explorer.exe", "ms-settings:storagesense"),
        "apps" => ("explorer.exe", "ms-settings:appsfeatures"),
        "update" => ("explorer.exe", "ms-settings:windowsupdate"),
        "security" => ("explorer.exe", "windowsdefender:"),
        "events" => ("mmc.exe", "eventvwr.msc"),
        "services" => ("mmc.exe", "services.msc"),
        "devices" => ("mmc.exe", "devmgmt.msc"),
        "display" => ("explorer.exe", "ms-settings:display-advanced"),
        "power" => ("explorer.exe", "ms-settings:powersleep"),
        "startup" => ("explorer.exe", "ms-settings:startupapps"),
        _ => return Err("There is no tool by that name".into()),
    };
    let windows = std::env::var("SystemRoot").map_err(|e| e.to_string())?;
    let folder = if program == "mmc.exe" { format!(r"{windows}\System32\") } else { format!(r"{windows}\") };
    std::process::Command::new(format!("{folder}{program}")).arg(what).spawn().map(drop).map_err(|e| format!("Windows didn't open it: {e}"))
}

fn machine(path: &str, view: u32) -> Option<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ | view).ok()
}

fn windows() -> Windows {
    let Some(k) = machine(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_WOW64_64KEY) else { return Windows::default() };
    let text = |n| k.get_value::<String, _>(n).ok();
    let build = text("CurrentBuild");
    // Windows 11 still calls itself 10 here.
    let new = build.as_ref().and_then(|b| b.parse::<u32>().ok()).is_some_and(|b| b >= 22000);
    Windows {
        name: text("ProductName").map(|n| if new { n.replace("Windows 10", "Windows 11") } else { n }),
        version: text("DisplayVersion"),
        build: build.map(|b| k.get_value::<u32, _>("UBR").map_or(b.clone(), |u| format!("{b}.{u}"))),
        installed: k.get_value::<u32, _>("InstallDate").ok().map(|t| t as i64 * 1000),
    }
}

fn restart_waiting() -> bool {
    [r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending", r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired"]
        .iter()
        .any(|p| machine(p, KEY_WOW64_64KEY).is_some())
}

pub fn apps() -> Vec<Installed> {
    let path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let lists = [machine(path, KEY_WOW64_64KEY), machine(path, KEY_WOW64_32KEY), RegKey::predef(HKEY_CURRENT_USER).open_subkey(path).ok()];
    let mut seen = HashSet::new();
    let mut out: Vec<Installed> = lists
        .iter()
        .flatten()
        .flat_map(|list| list.enum_keys().flatten().filter_map(|k| list.open_subkey(k).ok()))
        .filter_map(|k| {
            let text = |n| k.get_value::<String, _>(n).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            // Windows hides these from its own list too.
            if k.get_value::<u32, _>("SystemComponent").is_ok_and(|v| v == 1) || text("ParentKeyName").is_some() {
                return None;
            }
            Some(Installed {
                name: text("DisplayName")?,
                version: text("DisplayVersion"),
                publisher: text("Publisher"),
                date: text("InstallDate").and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%Y%m%d").ok()).map(|d| d.to_string()),
                size: k.get_value::<u32, _>("EstimatedSize").ok().filter(|s| *s > 0).map(|kb| kb as u64 * 1024),
                touched: k.query_info().ok().map(|i| ((i.last_write_time.dwHighDateTime as i64) << 32 | i.last_write_time.dwLowDateTime as i64) / 10_000 - 11_644_473_600_000),
            })
        })
        .filter(|a| seen.insert((a.name.clone(), a.version.clone())))
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ServiceRow {
    name: String,
    display_name: Option<String>,
    state: Option<String>,
    start_mode: Option<String>,
    path_name: Option<String>,
    exit_code: Option<u32>,
}

fn services() -> Vec<Service> {
    let mut out: Vec<Service> = query::<ServiceRow>("SELECT Name, DisplayName, State, StartMode, PathName, ExitCode FROM Win32_Service").into_iter().map(service).collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

fn service(r: ServiceRow) -> Service {
    let running = r.state.as_deref() == Some("Running");
    let auto = r.start_mode.as_deref() == Some("Auto");
    Service {
        name: r.display_name.unwrap_or_else(|| r.name.clone()),
        id: r.name,
        running,
        start: match r.start_mode.as_deref() {
            Some("Auto") => "Automatic",
            Some("Manual") => "When needed",
            Some("Disabled") => "Off",
            _ => "Other",
        },
        path: r.path_name,
        // 1077 means it hasn't been started since Windows did, which is normal for one that waits for something.
        failed: auto && r.state.as_deref() == Some("Stopped") && r.exit_code.is_some_and(|c| c != 0 && c != 1077),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DriverRow {
    device_name: Option<String>,
    driver_provider_name: Option<String>,
    driver_version: Option<String>,
    driver_date: Option<String>,
    is_signed: Option<bool>,
}

fn drivers() -> Vec<Driver> {
    let mut out: Vec<Driver> = query::<DriverRow>("SELECT DeviceName, DriverProviderName, DriverVersion, DriverDate, IsSigned FROM Win32_PnPSignedDriver")
        .into_iter()
        .filter_map(|r| {
            Some(Driver {
                name: r.device_name?,
                maker: r.driver_provider_name,
                version: r.driver_version,
                date: r.driver_date.and_then(|d| Some(format!("{}-{}-{}", d.get(0..4)?, d.get(4..6)?, d.get(6..8)?))),
                signed: r.is_signed,
            })
        })
        .collect();
    // Windows' own drivers all carry the same old date, so the ones worth reading come first.
    out.sort_by_key(|d| (d.maker.as_deref() == Some("Microsoft"), d.name.to_lowercase(), d.version.clone()));
    out.dedup_by(|a, b| a.name == b.name && a.version == b.version);
    out
}

#[derive(Deserialize)]
struct UpdateRow {
    #[serde(rename = "HotFixID")]
    id: Option<String>,
    #[serde(rename = "Description")]
    kind: Option<String>,
    #[serde(rename = "InstalledOn")]
    date: Option<String>,
}

pub fn updates() -> Vec<Update> {
    let mut out: Vec<Update> = query::<UpdateRow>("SELECT HotFixID, Description, InstalledOn FROM Win32_QuickFixEngineering")
        .into_iter()
        // Windows writes the day the American way here, whatever the language.
        .filter_map(|r| Some(Update { id: r.id?, kind: r.kind.unwrap_or_default(), date: r.date.and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%m/%d/%Y").ok()).map(|d| d.to_string()) }))
        .collect();
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}

fn broken() -> Vec<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Row {
        name: Option<String>,
        config_manager_error_code: Option<u32>,
    }
    // 22 is a device the user turned off, 45 one that isn't plugged in.
    query::<Row>("SELECT Name, ConfigManagerErrorCode FROM Win32_PnPEntity WHERE ConfigManagerErrorCode <> 0")
        .into_iter()
        .filter(|r| !matches!(r.config_manager_error_code, None | Some(22 | 45)))
        .map(|r| r.name.unwrap_or_else(|| "Unknown device".into()))
        .collect()
}

fn secret(name: &str, value: &str) -> bool {
    let (name, value) = (name.to_lowercase(), value.trim());
    ["key", "token", "secret", "pass", "pwd", "auth", "credential", "cookie", "session", "private", "dsn", "connection"].iter().any(|w| name.contains(w))
        || ["sk-", "ghp_", "gho_", "github_pat_", "glpat-", "xox", "AKIA", "eyJ", "-----BEGIN"].iter().any(|w| value.starts_with(w))
        || value.split_once("://").is_some_and(|(_, rest)| rest.split('/').next().is_some_and(|host| host.contains('@')))
}

fn variables() -> Vec<(String, String)> {
    let text = |s: std::ffi::OsString| s.to_string_lossy().into_owned();
    let mut out: Vec<_> = std::env::vars_os().map(|(n, v)| (text(n), text(v))).collect();
    for (n, v) in &mut out {
        if secret(n, v) {
            *v = "Hidden, it may be a password or key".into();
        }
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

fn ports() -> Vec<Port> {
    let mut out: Vec<Port> = net::open_ports()
        .into_iter()
        .map(|l| {
            let path = net::process_path(l.pid);
            Port { port: l.port, pid: l.pid, program: if l.pid == 4 { Some("Windows itself".into()) } else { path.map(|p| p.rsplit('\\').next().unwrap_or(&p).to_string()) } }
        })
        .collect();
    out.sort_by_key(|p| (p.port, p.pid));
    out
}

fn ip(a: &SOCKADDR_INET) -> Option<std::net::IpAddr> {
    unsafe {
        match a.si_family {
            AF_INET => Some(std::net::Ipv4Addr::from(a.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()).into()),
            AF_INET6 => Some(std::net::Ipv6Addr::from(a.Ipv6.sin6_addr.u.Byte).into()),
            _ => None,
        }
    }
}

fn routes() -> Vec<Route> {
    let mut out = vec![];
    unsafe {
        let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        if GetIpForwardTable2(AF_UNSPEC, &mut table).is_err() || table.is_null() {
            return out;
        }
        for r in std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) {
            let Some(to) = ip(&r.DestinationPrefix.Prefix) else { continue };
            // Each adapter also has these for itself and for group messages, which say nothing about the way out.
            if to.is_loopback() || to.is_multicast() || to == std::net::IpAddr::from([255, 255, 255, 255]) {
                continue;
            }
            let mut name = [0u16; 257];
            let _ = ConvertInterfaceLuidToAlias(&r.InterfaceLuid, &mut name);
            let end = name.iter().position(|c| *c == 0).unwrap_or(0);
            out.push(Route {
                to: format!("{to}/{}", r.DestinationPrefix.PrefixLength),
                via: ip(&r.NextHop).filter(|v| !v.is_unspecified()).map(|v| v.to_string()),
                adapter: String::from_utf16_lossy(&name[..end]),
                metric: r.Metric,
            });
        }
        FreeMibTable(table as *const _);
    }
    // The way to the internet first.
    out.sort_by_key(|r| (!r.to.ends_with("/0"), r.to.contains(':'), r.to.clone(), r.metric));
    out
}

struct Handle(EVT_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { EvtClose(self.0) };
    }
}

pub struct Entry {
    pub source: String,
    pub id: u32,
    pub t: i64,
    pub about: Option<String>,
    /// What the program wrote, for when Windows has no sentence to put it in.
    pub said: String,
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The few facts needed from one event, as Windows writes it.
pub fn entry(xml: &str) -> Option<Entry> {
    let attribute = |tag: &str, name: &str| {
        let tag = &xml[xml.find(&format!("<{tag} "))?..];
        let tag = &tag[..tag.find('>')?];
        let at = tag.find(&format!(" {name}="))? + name.len() + 2;
        let quote = tag[at..].chars().next()?;
        tag[at + 1..].split(quote).next().map(unescape)
    };
    let id = &xml[xml.find("<EventID")?..];
    let id = id[id.find('>')? + 1..].split('<').next()?.trim().parse().ok()?;
    let source = attribute("Provider", "Name")?;
    let data: Vec<String> = xml.split("<Data").skip(1).filter_map(|d| Some(unescape(d.split_once('>')?.1.split('<').next()?.trim()))).filter(|d| !d.is_empty()).collect();
    // A crash names the program first. A service can come after the time it was given.
    let about = matches!(source.as_str(), "Application Error" | "Application Hang" | "Service Control Manager")
        .then(|| data.iter().find(|d| d.contains(char::is_alphabetic)).cloned())
        .flatten();
    Some(Entry { t: chrono::DateTime::parse_from_rfc3339(&attribute("TimeCreated", "SystemTime")?).ok()?.timestamp_millis(), source, id, about, said: data.join(" ").chars().take(600).collect() })
}

fn meaning(source: &str, id: u32) -> Option<&'static str> {
    Some(match (source, id) {
        ("Microsoft-Windows-DistributedCOM", _) => "Parts of Windows couldn't start or reach each other in time. Common, and usually harmless.",
        ("Service Control Manager", 7000 | 7009 | 7011) => "A service didn't start, or took too long.",
        ("Service Control Manager", 7023 | 7024) => "A service stopped with an error.",
        ("Service Control Manager", 7031 | 7034) => "A service crashed. Windows usually starts it again.",
        ("Application Error", _) => "A program crashed.",
        ("Application Hang", _) => "A program stopped answering and was closed.",
        ("Microsoft-Windows-Kernel-Power", 41) => "The PC went off without shutting down.",
        ("EventLog", 6008) => "The last time, the PC wasn't shut down properly.",
        ("Microsoft-Windows-WER-SystemErrorReporting" | "BugCheck", 1001) => "Windows crashed with a blue screen.",
        ("disk", _) => "A drive had trouble reading or writing.",
        ("Volsnap", _) => "Windows dropped a restore point, often because the drive ran out of room for it.",
        ("VSS", _) => "The service that makes restore points and backups had trouble.",
        ("Microsoft-Windows-WindowsUpdateClient", _) => "A Windows update didn't install.",
        ("Schannel", _) => "A secure connection failed. Usually the other side's fault.",
        _ => return None,
    })
}

/// What a blue screen was about, from the number it leaves in the log.
pub fn stop(said: &str) -> Option<&'static str> {
    let code = u32::from_str_radix(said.split_once("0x")?.1.get(..8)?, 16).ok()?;
    Some(match code {
        0x0A | 0xD1 => "Blue screen: a driver touched memory that wasn't its own. A recently added driver is the usual cause.",
        0x1A | 0x50 | 0x4E | 0x12B => "Blue screen: something was wrong in memory. Test the memory, and turn XMP off for a while.",
        0x1E | 0x3B | 0x7E | 0x8E => "Blue screen: a driver or a part of Windows failed. Update the graphics and board drivers first.",
        0x24 => "Blue screen: a drive's file system is damaged. Back up what matters, then check the drive.",
        0x7A | 0x77 => "Blue screen: Windows couldn't read from the drive. Check its cable and health.",
        0x7B => "Blue screen: Windows couldn't reach the drive it starts from.",
        0x9F => "Blue screen: a driver didn't wake up or go to sleep properly.",
        0x101 | 0x124 => "Blue screen: the hardware itself reported a fault. Heat, overclocking and power are the usual causes.",
        0x116 | 0x117 | 0x119 | 0x141 => "Blue screen: the graphics card stopped answering. Its driver, heat or power are the usual causes.",
        0x133 => "Blue screen: a driver took too long. Update the drive's and network card's drivers.",
        0x139 => "Blue screen: Windows found its own memory damaged, often by a driver.",
        0x154 => "Blue screen: the part of Windows that compresses memory failed. A failing drive or memory is the usual cause.",
        0xEF => "Blue screen: a process Windows can't live without ended.",
        _ => return None,
    })
}

/// Hands over each event that fits, newest first, as Windows writes it. None when Windows refuses the log.
pub fn events(log: Option<&str>, ask: &str, most: usize, each: impl FnMut(&str, EVT_HANDLE)) -> Option<()> {
    walk(log, ask, most, EvtQueryReverseDirection.0, each)
}

/// How far back a log goes.
pub fn oldest(log: &str) -> Option<i64> {
    let mut t = None;
    walk(Some(log), "*", 1, EvtQueryForwardDirection.0, |xml, _| t = t.or_else(|| entry(xml).map(|e| e.t)))?;
    t
}

fn walk(log: Option<&str>, ask: &str, most: usize, direction: u32, mut each: impl FnMut(&str, EVT_HANDLE)) -> Option<()> {
    unsafe {
        let log = log.map(HSTRING::from);
        let log = log.as_ref().map_or(PCWSTR::null(), |l| PCWSTR(l.as_ptr()));
        let found = Handle(EvtQuery(None, log, &HSTRING::from(ask), EvtQueryChannelPath.0 | direction).ok()?);
        let mut text = vec![0u16; 40_000];
        let mut read = 0;
        while read < most {
            let mut batch = [0isize; 64];
            let mut count = 0;
            if EvtNext(found.0, &mut batch, 2000, 0, &mut count).is_err() {
                break;
            }
            for h in &batch[..count as usize] {
                read += 1;
                let event = Handle(EVT_HANDLE(*h));
                let (mut used, mut parts) = (0, 0);
                if EvtRender(None, event.0, EvtRenderEventXml.0, (text.len() * 2) as u32, Some(text.as_mut_ptr() as *mut _), &mut used, &mut parts).is_ok() {
                    each(&String::from_utf16_lossy(&text[..(used as usize / 2).saturating_sub(1)]), event.0);
                }
            }
        }
    }
    Some(())
}

/// Errors and critical events of the last seven days, newest first.
fn errors(now: i64) -> Option<Vec<Problem>> {
    let pick = format!("*[System[(Level=1 or Level=2) and TimeCreated[timediff(@SystemTime) &lt;= {}]]]", 7 * DAY);
    let ask = format!(r#"<QueryList><Query Id="0"><Select Path="System">{pick}</Select><Select Path="Application">{pick}</Select></Query></QueryList>"#);
    let mut groups: HashMap<(String, u32, Option<String>), Problem> = HashMap::new();
    // shortcut: the newest 5,000 only, raise it if a PC ever logs more in a week.
    events(None, &ask, 5000, |xml, event| {
        let Some(e) = entry(xml).filter(|e| e.t <= now + DAY) else { return };
        let group = groups.entry((e.source.clone(), e.id, e.about.clone())).or_insert_with(|| {
            let message = unsafe { message(&e.source, event) }.unwrap_or(e.said);
            Problem {
                meaning: meaning(&e.source, e.id).map(|m| if m.contains("blue screen") { stop(&message).unwrap_or(m) } else { m }),
                message,
                source: e.source,
                id: e.id,
                count: 0,
                first: e.t,
                last: e.t,
                about: e.about,
            }
        });
        group.count += 1;
        (group.first, group.last) = (group.first.min(e.t), group.last.max(e.t));
    })?;
    let mut out: Vec<_> = groups.into_values().collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.last));
    Some(out)
}

unsafe fn message(source: &str, event: EVT_HANDLE) -> Option<String> {
    unsafe {
        let words = Handle(EvtOpenPublisherMetadata(None, &HSTRING::from(source), PCWSTR::null(), 0, 0).ok()?);
        let mut text = vec![0u16; 8192];
        let mut used = 0;
        EvtFormatMessage(Some(words.0), Some(event), 0, None, EvtFormatMessageEvent.0, Some(&mut text), &mut used).ok()?;
        let end = text.iter().position(|c| *c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&text[..end]).split_whitespace().collect::<Vec<_>>().join(" ")).filter(|m| !m.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_gives_its_source_time_and_program() {
        let xml = r#"<Event xmlns='x'><System><Provider Name='Application Error' Guid='{a}'/><EventID Qualifiers='0'>1000</EventID><Level>2</Level><TimeCreated SystemTime='2026-12-29T19:00:00.1234567Z'/></System><EventData><Data Name='AppName'>a &amp; b.exe</Data><Data>1</Data></EventData></Event>"#;
        let e = entry(xml).unwrap();
        assert_eq!((e.source.as_str(), e.id, e.about.as_deref()), ("Application Error", 1000, Some("a & b.exe")));
        assert_eq!(e.t, 1798570800123);
        assert!(entry("<Event>").is_none());
        let service = xml.replace("Application Error", "Service Control Manager").replace("a &amp; b.exe", "30000").replace("<Data>1<", "<Data>Updater<");
        assert_eq!(entry(&service).unwrap().about.as_deref(), Some("Updater"));
    }

    #[test]
    fn a_blue_screen_says_what_it_was_about() {
        assert!(stop("The bugcheck was: 0x00000116 (0xffff).").unwrap().contains("graphics card"));
        assert!(stop("0x0000009f").is_some() && stop("0xdeadbeef").is_none() && stop("nothing").is_none() && stop("0x1").is_none());
    }

    #[test]
    fn secrets_in_variables_are_hidden() {
        for (n, v) in [("OPENAI_API_KEY", "x"), ("DB_PASSWORD", "x"), ("A", "sk-123"), ("PROXY", "http://me:word@host/x"), ("GH_TOKEN", "x")] {
            assert!(secret(n, v), "{n}");
        }
        assert!(!secret("Path", "C:/Windows") && !secret("HOME_PAGE", "https://example.org/@me"));
    }

    #[test]
    fn a_waiting_service_has_not_failed() {
        let row = |state: &str, mode: &str, code| service(ServiceRow { name: "a".into(), display_name: None, state: Some(state.into()), start_mode: Some(mode.into()), path_name: None, exit_code: Some(code) }).failed;
        assert!(row("Stopped", "Auto", 1053));
        assert!(!row("Stopped", "Auto", 0) && !row("Stopped", "Auto", 1077) && !row("Stopped", "Manual", 1053) && !row("Running", "Auto", 5));
    }

    fn state(d: &Diagnosis, k: &Known, restart: bool, name: &str) -> State {
        checks(d, k, None, restart, 1798570800000).into_iter().find(|c| c.name == name).unwrap().state
    }

    #[test]
    fn checks_judge_only_what_is_known() {
        let problem = |source: &str, id, count, about: Option<&str>| Problem { source: source.into(), id, count, first: 0, last: 0, message: String::new(), about: about.map(Into::into), meaning: None };
        let update = |date: &str| Update { id: "KB1".into(), kind: "Update".into(), date: Some(date.into()) };
        let mut k = Known { warn_disk: 90.0, warn_cpu_temp: 90.0, ..Default::default() };
        let mut d = Diagnosis::default();
        for name in ["Cooling", "Drive space", "Drive health", "Sudden stops", "Services", "Updates", "Protection"] {
            assert_eq!(state(&d, &k, false, name), State::Unknown, "{name}");
        }
        (k.cpu, k.volumes) = (Some((80.0, 19.0)), vec![("C:".into(), 1 << 30, 50.0), ("E:".into(), 1 << 30, 81.0)]);
        d.errors = Some(vec![problem("Application Error", 1000, 5, Some("a.exe")), problem("Microsoft-Windows-Kernel-Power", 41, 1, None)]);
        d.updates = vec![update("2026-08-17")];
        for name in ["Cooling", "Drive space", "App crashes", "Sudden stops", "Updates"] {
            assert_eq!(state(&d, &k, false, name), State::Look, "{name}");
        }
        (k.cpu, k.volumes[1].2) = (Some((80.0, 90.0)), 95.0);
        d.updates.push(update("2026-12-10"));
        assert_eq!((state(&d, &k, false, "Cooling"), state(&d, &k, false, "Drive space")), (State::Good, State::Bad));
        assert_eq!((state(&d, &k, false, "Updates"), state(&d, &k, true, "Updates")), (State::Good, State::Look));
        d.errors = Some(vec![problem("Microsoft-Windows-WER-SystemErrorReporting", 1001, 1, None), problem("disk", 7, 1, None)]);
        assert_eq!((state(&d, &k, false, "Sudden stops"), state(&d, &k, false, "Drive errors")), (State::Bad, State::Bad));
    }

    #[test]
    #[ignore = "reads this PC"]
    fn live() {
        let begun = std::time::Instant::now();
        let d = read(Known { warn_disk: 90.0, warn_cpu_temp: 90.0, ..Default::default() }, None, chrono::Utc::now().timestamp_millis());
        println!("{} ms, {:?}", begun.elapsed().as_millis(), d.windows);
        println!("apps {}, services {}, drivers {}, updates {:?}, ports {}, broken {:?}", d.apps.len(), d.services.len(), d.drivers.len(), d.updates, d.ports.len(), d.broken);
        d.checks.iter().for_each(|c| println!("{:?} {}: {}", c.state, c.title, c.detail));
        d.errors.unwrap().iter().take(12).for_each(|e| println!("{}x {} {} {:?} | {}", e.count, e.source, e.id, e.about, e.message.chars().take(110).collect::<String>()));
        d.routes.iter().take(6).for_each(|r| println!("{r:?}"));
        println!("{:?}\n{:?}\n{:?}", d.apps.first(), d.drivers.first(), d.ports.iter().take(4).collect::<Vec<_>>());
    }
}
