//! Health checks for how the parts are set up: things that work, but below what they can do. Reads only.
use crate::diagnose::{Check, Driver, State, events};
use crate::inventory::query;
use serde::Deserialize;
use std::collections::BTreeMap;
use windows::Win32::Graphics::Gdi::{DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayDevicesW, EnumDisplaySettingsW};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::core::PCWSTR;
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

fn check(name: &'static str, state: State, title: impl Into<String>, detail: impl Into<String>, tool: Option<&'static str>) -> Check {
    Check { name, state, title: title.into(), detail: detail.into(), tool: tool.filter(|_| state != State::Good) }
}

pub fn read(drivers: &[Driver], now: i64) -> Vec<Check> {
    std::thread::scope(|s| {
        let memory = s.spawn(|| memory(&query("SELECT Speed, ConfiguredClockSpeed, PartNumber FROM Win32_PhysicalMemory")));
        let (faults, starts) = (s.spawn(faults), s.spawn(starts));
        let mut out = vec![];
        out.extend(memory.join().ok().flatten());
        out.extend(screens(&modes()));
        out.extend(graphics(drivers, now));
        out.extend(faults.join().ok().flatten());
        out.extend(starts.join().ok().flatten());
        out.extend(cable(&cables()));
        out.extend(plan());
        out.extend(secure_boot());
        out
    })
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Stick {
    speed: Option<u32>,
    configured_clock_speed: Option<u32>,
    part_number: Option<String>,
}

/// Makers write the speed into the name of the module, as in CMK16GX4M2B3200C16. Windows often knows only the slow start speed.
fn named_speed(part: &str) -> Option<u32> {
    const SPEEDS: [u32; 27] = [
        2400, 2666, 2800, 2933, 3000, 3200, 3333, 3466, 3600, 3733, 3800, 4000, 4133, 4266, 4400, 4600, 4800, 5200, 5600, 6000, 6200, 6400, 6600, 6800, 7200, 7600, 8000,
    ];
    if let Some(kingston) = part.trim().strip_prefix("KF") {
        return kingston.get(1..3)?.parse::<u32>().ok().and_then(|n| SPEEDS.into_iter().find(|s| s / 100 == n));
    }
    part.split(|c: char| !c.is_ascii_digit()).filter(|n| n.len() == 4).filter_map(|n| n.parse().ok()).find(|n| SPEEDS.contains(n))
}

fn memory(sticks: &[Stick]) -> Option<Check> {
    let runs = sticks.iter().filter_map(|s| s.configured_clock_speed).filter(|&s| s > 0).min()?;
    // The slowest one decides for all of them.
    let can = sticks.iter().filter_map(|s| s.part_number.as_deref().and_then(named_speed).max(s.speed)).min().unwrap_or(runs);
    // Some boards tell half of it, because memory works twice in every beat.
    let runs = if runs * 2 <= can + 60 { runs * 2 } else { runs };
    Some(if runs + 60 < can {
        check(
            "Memory speed",
            State::Look,
            format!("Your memory runs at {runs}, but can do {can}"),
            "A setting in the BIOS makes it faster for free. It is called XMP on Intel boards, and EXPO or DOCP on AMD ones. Games gain the most.",
            None,
        )
    } else if sticks.len() == 1 {
        check("Memory speed", State::Look, "Only one memory stick is in the PC", format!("It runs at its full {runs}, but two equal sticks work side by side and move twice as much."), None)
    } else {
        check("Memory speed", State::Good, "Your memory runs at full speed", format!("{} sticks at {runs} MT/s.", sticks.len()), None)
    })
}

struct Mode {
    width: u32,
    height: u32,
    now: u32,
    best: u32,
}

fn modes() -> Vec<Mode> {
    let mut out = vec![];
    for n in 0.. {
        let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), n, &mut device, 0) }.as_bool() {
            return out;
        }
        if !device.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
            continue;
        }
        let read = |which| {
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            unsafe { EnumDisplaySettingsW(PCWSTR(device.DeviceName.as_ptr()), which, &mut mode) }.as_bool().then_some(mode)
        };
        let Some(now) = read(ENUM_CURRENT_SETTINGS) else { continue };
        let best = (0..).map_while(|i| read(ENUM_DISPLAY_SETTINGS_MODE(i))).filter(|m| (m.dmPelsWidth, m.dmPelsHeight) == (now.dmPelsWidth, now.dmPelsHeight)).map(|m| m.dmDisplayFrequency).max();
        out.push(Mode { width: now.dmPelsWidth, height: now.dmPelsHeight, now: now.dmDisplayFrequency, best: best.unwrap_or(0) });
    }
    out
}

fn screens(all: &[Mode]) -> Option<Check> {
    let slow: Vec<_> = all.iter().filter(|m| m.now > 1 && m.now + 4 < m.best).collect();
    let about = |m: &Mode| format!("{} × {} at {} Hz", m.width, m.height, m.now);
    Some(match slow.first() {
        _ if all.is_empty() => return None,
        Some(m) => check(
            "Monitor speed",
            State::Look,
            format!("A monitor runs at {} Hz, but can do {}", m.now, m.best),
            format!("{} × {}. Pick the higher number in Windows' display settings, and everything moves smoother.", m.width, m.height),
            Some("display"),
        ),
        None => check("Monitor speed", State::Good, "Every monitor runs at its full speed", all.iter().map(about).collect::<Vec<_>>().join(", "), None),
    })
}

fn graphics(drivers: &[Driver], now: i64) -> Option<Check> {
    let today = chrono::DateTime::from_timestamp_millis(now)?.date_naive();
    let is_card = |d: &&Driver| ["NVIDIA GeForce", "NVIDIA RTX", "AMD Radeon", "Radeon", "Intel(R) Arc"].iter().any(|n| d.name.starts_with(n)) && !d.name.contains("Audio");
    let (card, date) = drivers.iter().filter(is_card).filter_map(|d| Some((d, d.date.as_deref()?.parse::<chrono::NaiveDate>().ok()?))).max_by_key(|d| d.1)?;
    let days = (today - date).num_days();
    Some(if days > 270 {
        check("Graphics driver", State::Look, format!("The graphics driver is {} months old", days / 30), format!("{}, from {date}. The maker's site has a newer one, which often fixes trouble in new games.", card.name), None)
    } else {
        check("Graphics driver", State::Good, "The graphics driver is recent", format!("{}, from {date}.", card.name), None)
    })
}

/// Windows notes when a part had to correct itself, long before something breaks.
fn faults() -> Option<Check> {
    let ask = r#"<QueryList><Query Id="0"><Select Path="System">*[System[Provider[@Name='Microsoft-Windows-WHEA-Logger'] and (Level=1 or Level=2 or Level=3) and TimeCreated[timediff(@SystemTime) &lt;= 2592000000]]]</Select></Query></QueryList>"#;
    let (mut fatal, mut fixed) = (0, 0);
    events(None, ask, 2000, |xml, _| if xml.contains("<Level>3<") { fixed += 1 } else { fatal += 1 })?;
    Some(match (fatal, fixed) {
        (0, 0) => check("Hardware errors", State::Good, "No part reported an error", "In the last 30 days.", None),
        (0, n) => check("Hardware errors", State::Look, format!("Parts corrected {n} errors by themselves"), "In the last 30 days. A few are harmless. Many point to overclocking, a loose graphics card or cable, or memory that runs too fast.", Some("events")),
        (n, _) => check("Hardware errors", State::Bad, format!("A part reported {n} serious errors"), "In the last 30 days. Undo any overclocking first, also of the memory. Then check that the processor and memory sit well and stay cool.", Some("events")),
    })
}

/// One value of an event, by its name.
fn value<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    ['\'', '"'].iter().find_map(|q| xml.split_once(&format!("<Data Name={q}{name}{q}>"))).and_then(|(_, rest)| rest.split('<').next()).filter(|v| !v.is_empty())
}

fn starts() -> Option<Check> {
    let ask = "*[System[(EventID=100 or EventID=101) and TimeCreated[timediff(@SystemTime) <= 2592000000]]]";
    let (mut times, mut slow): (Vec<u32>, BTreeMap<String, u32>) = (vec![], BTreeMap::new());
    events(Some("Microsoft-Windows-Diagnostics-Performance/Operational"), ask, 300, |xml, _| {
        if xml.contains(">100</EventID>") {
            times.extend(value(xml, "BootTime").and_then(|v| v.parse::<u32>().ok()));
        } else if let (Some(name), Some(ms)) = (value(xml, "FriendlyName").or(value(xml, "Name")), value(xml, "DegradationTime").and_then(|v| v.parse::<u32>().ok())) {
            let most = slow.entry(name.trim().to_string()).or_default();
            *most = ms.max(*most);
        }
    })?;
    times.truncate(5);
    started(&mut times, &slow)
}

fn started(times: &mut [u32], slow: &BTreeMap<String, u32>) -> Option<Check> {
    times.sort_unstable();
    let usual = f64::from(*times.get(times.len() / 2)?) / 1000.0;
    let mut late: Vec<_> = slow.iter().filter(|s| *s.1 >= 2000).collect();
    late.sort_by_key(|s| std::cmp::Reverse(s.1));
    let late: Vec<_> = late.iter().take(4).map(|(n, ms)| format!("{n} ({:.0} s)", f64::from(**ms) / 1000.0)).collect();
    let about = if late.is_empty() { "Until everything has settled after signing in.".into() } else { format!("Until everything has settled. These took longer than usual: {}.", late.join(", ")) };
    Some(check("Starting up", if usual > 90.0 { State::Look } else { State::Good }, format!("Windows needs {usual:.0} seconds to start"), about, Some("startup")))
}

fn cables() -> Vec<u64> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).0 != 0 {
            return vec![];
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        const CABLE: u32 = 6;
        // Real ones only: the flags say hardware, no filter, and a connector.
        let real = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 7 == 5 && r.Type == CABLE && r.OperStatus == IfOperStatusUp);
        let speeds = real.map(|r| r.ReceiveLinkSpeed).filter(|&s| s > 0 && s < u64::MAX).collect();
        FreeMibTable(table as *const _);
        speeds
    }
}

fn cable(speeds: &[u64]) -> Option<Check> {
    let slowest = *speeds.iter().min()?;
    Some(if slowest <= 100_000_000 {
        check("Network cable", State::Look, format!("The network cable runs at only {} Mbit/s", slowest / 1_000_000), "Most routers and PCs can do ten times that. A damaged or very old cable is the usual cause. Try another one.", None)
    } else {
        check("Network cable", State::Good, "The network cable runs at full speed", format!("{} Gbit/s", slowest as f64 / 1e9), None)
    })
}

fn plan() -> Option<Check> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes").ok()?;
    let active: String = key.get_value("ActivePowerScheme").ok()?;
    Some(match active.to_ascii_lowercase().as_str() {
        "a1841308-3541-4fab-bc81-b71556f20b4a" => check("Power plan", State::Look, "Windows is set to save power", "The processor then stays slow on purpose. Balanced is right for most PCs.", Some("power")),
        "381b4222-f694-41f0-9685-ff5bb260df2e" => check("Power plan", State::Good, "The power plan is Balanced", "It is fast when needed and saves power when not.", None),
        "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c" => check("Power plan", State::Good, "The power plan is High performance", "Fast all the time, for a little more power and heat.", None),
        _ => check("Power plan", State::Good, "The power plan isn't slowing the PC down", "It is one that a program or you added.", None),
    })
}

fn secure_boot() -> Option<Check> {
    let state = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State").ok()?;
    Some(match state.get_value::<u32, _>("UEFISecureBootEnabled").ok()? {
        0 => check("Secure Boot", State::Look, "Secure Boot is off", "It stops harmful programs that start before Windows. Some games, such as Battlefield 6 and Valorant, don't start without it. The switch is in the BIOS.", None),
        _ => check("Secure Boot", State::Good, "Secure Boot is on", "Nothing can sneak in before Windows starts, and games that ask for it work.", None),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_judged_by_its_own_name() {
        for (part, speed) in [("CMK16GX4M2B3200C16", Some(3200)), ("F4-3600C16-8GVKC", Some(3600)), ("KF432C16BB/8", Some(3200)), ("KF556C36-16", Some(5600)), ("M378A1K43", None), ("KF", None), ("", None)] {
            assert_eq!(named_speed(part), speed, "{part}");
        }
        let stick = |speed, runs, part: &str| Stick { speed: Some(speed), configured_clock_speed: Some(runs), part_number: Some(part.into()) };
        let state = |sticks: &[Stick]| memory(sticks).map(|c| c.state);
        assert_eq!(state(&[stick(2133, 2133, "F4-3600C16"), stick(2133, 2133, "F4-3600C16")]), Some(State::Look));
        assert_eq!(state(&[stick(3200, 3200, "X"), stick(3200, 3200, "X")]), Some(State::Good));
        assert_eq!(state(&[stick(3200, 1600, "X"), stick(3200, 1600, "X")]), Some(State::Good), "half is the same speed");
        assert_eq!(state(&[stick(3200, 3200, "X")]), Some(State::Look), "one alone");
        assert_eq!((state(&[]), state(&[Stick::default()])), (None, None));
    }

    #[test]
    fn slow_parts_are_told_from_fine_ones() {
        let mode = |now, best| Mode { width: 2560, height: 1440, now, best };
        assert_eq!(screens(&[mode(144, 144), mode(60, 165)]).unwrap().state, State::Look);
        assert_eq!(screens(&[mode(59, 60)]).unwrap().state, State::Good);
        assert!(screens(&[]).is_none() && cable(&[]).is_none());
        assert_eq!((cable(&[100_000_000]).unwrap().state, cable(&[2_500_000_000]).unwrap().state), (State::Look, State::Good));
        let driver = |name: &str, date: &str| Driver { name: name.into(), maker: None, version: None, date: Some(date.into()), signed: None };
        let old = [driver("NVIDIA GeForce RTX 4060 Ti", "2025-06-01"), driver("NVIDIA High Definition Audio", "2026-12-01")];
        assert_eq!(graphics(&old, 1798570800000).unwrap().state, State::Look);
        assert_eq!(graphics(&[driver("AMD Radeon RX 7800 XT", "2026-11-02")], 1798570800000).unwrap().state, State::Good);
        assert!(graphics(&[], 1798570800000).is_none());
    }

    #[test]
    fn a_start_is_the_usual_one() {
        assert_eq!(value("<Data Name='BootTime'>41000</Data><Data Name='Name'></Data>", "BootTime"), Some("41000"));
        assert_eq!(value("<Data Name='Name'></Data>", "Name"), None);
        let slow = BTreeMap::from([("Updater".to_string(), 9000), ("Small".to_string(), 100)]);
        let c = started(&mut [200_000, 41_000, 39_000], &slow).unwrap();
        assert!(c.state == State::Good && c.title.contains("41 seconds") && c.detail.contains("Updater (9 s)") && !c.detail.contains("Small"));
        assert!(started(&mut [], &slow).is_none());
    }

    #[test]
    #[ignore = "reads this PC"]
    fn this_pc() {
        read(&[], chrono::Utc::now().timestamp_millis()).iter().for_each(|c| println!("{:?} {}: {} | {}", c.state, c.name, c.title, c.detail));
    }
}
