//! Windows Defender Firewall. Reading is free; every change comes from a confirmed click in the app.
use serde::Serialize;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::net::IpAddr;
use std::path::Path;
use std::sync::Once;
use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, NET_FW_ACTION_ALLOW, NET_FW_ACTION_BLOCK, NET_FW_PROFILE_TYPE2, NET_FW_RULE_DIR_IN, NET_FW_RULE_DIR_OUT,
    NetFwPolicy2, NetFwRule,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::core::{BSTR, HSTRING, Interface};

/// Marks the rules this app made, the only ones it may delete.
const GROUP: &str = "Ultimate Toolset";
const PROFILES: [(&str, i32); 3] = [("Private networks", 2), ("Public networks", 4), ("Work domain", 1)];
const ALL_PROFILES: i32 = 0x7fff_ffff;

#[derive(Clone, Debug, Serialize)]
pub struct Profile {
    pub name: &'static str,
    pub on: bool,
    /// The network the PC is on now.
    pub active: bool,
    pub blocks_incoming: bool,
    pub blocks_outgoing: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rule {
    /// Everything about the rule except whether it is on, since names repeat.
    pub id: String,
    pub name: String,
    pub app: Option<String>,
    pub incoming: bool,
    pub blocks: bool,
    pub on: bool,
    pub protocol: String,
    pub ports: String,
    pub addresses: String,
    pub profiles: String,
    pub ours: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Blocked {
    pub time: String,
    pub protocol: String,
    pub from: String,
    pub to: String,
    pub port: String,
    pub incoming: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct View {
    pub profiles: Vec<Profile>,
    pub rules: Vec<Rule>,
    /// None when Windows keeps no record.
    pub blocked: Option<Vec<Blocked>>,
}

fn said(e: windows::core::Error) -> String {
    if e.code().0 as u32 == 0x8007_0005 {
        "Windows only lets an administrator change the firewall".into()
    } else {
        format!("Windows Firewall answered: {}", e.message())
    }
}

fn policy() -> Result<INetFwPolicy2, String> {
    static COM: Once = Once::new();
    unsafe {
        // For good, not for this thread: Windows would take COM away when the thread ends, also from others in the middle of a question.
        COM.call_once(|| drop(CoIncrementMTAUsage()));
        CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER).map_err(said)
    }
}

fn each_rule(policy: &INetFwPolicy2) -> Result<Vec<INetFwRule>, String> {
    unsafe {
        let all: IEnumVARIANT = policy.Rules().and_then(|r| r._NewEnum()).and_then(|e| e.cast()).map_err(said)?;
        let mut rules = vec![];
        loop {
            let mut item = [VARIANT::default()];
            let mut got = 0;
            if all.Next(&mut item, &mut got).is_err() || got == 0 {
                return Ok(rules);
            }
            let [item] = item;
            if let Ok(rule) = windows::Win32::System::Com::IDispatch::try_from(&item).and_then(|d| d.cast()) {
                rules.push(rule);
            }
        }
    }
}

fn string(s: BSTR) -> String {
    String::from_utf16_lossy(&s)
}

/// Some names only point at a text inside an app. Windows turns those into words.
fn readable(name: &str) -> String {
    if !name.starts_with('@') {
        return name.into();
    }
    let mut text = [0u16; 512];
    match unsafe { SHLoadIndirectString(&HSTRING::from(name), &mut text, None) } {
        Ok(()) => String::from_utf16_lossy(&text).trim_end_matches('\0').to_string(),
        // The app is gone, but its package name is still readable.
        Err(_) => name.trim_start_matches(['@', '{']).split(['_', '?']).next().unwrap_or(name).into(),
    }
}

fn protocol_name(n: i32) -> String {
    match n {
        1 | 58 => "ICMP".into(),
        2 => "IGMP".into(),
        6 => "TCP".into(),
        17 => "UDP".into(),
        256 => "Any".into(),
        n => format!("No. {n}"),
    }
}

fn profile_names(bits: i32) -> String {
    if bits & 7 == 7 {
        return "All networks".into();
    }
    let on: Vec<&str> =
        [("Private", 2), ("Public", 4), ("Domain", 1)].iter().filter(|(_, b)| bits & b != 0).map(|(n, _)| *n).collect();
    on.join(", ")
}

fn describe(r: &INetFwRule) -> windows::core::Result<Rule> {
    let any = |s: BSTR| {
        let s = string(s);
        if s.is_empty() || s == "*" { "Any".to_string() } else { s }
    };
    unsafe {
        let incoming = r.Direction()? == NET_FW_RULE_DIR_IN;
        // Kinds of traffic without ports make Windows answer with an error here.
        let ports = if incoming { r.LocalPorts() } else { r.RemotePorts() };
        let mut rule = Rule {
            id: String::new(),
            name: string(r.Name()?),
            app: r.ApplicationName().ok().map(string).filter(|a| !a.is_empty()),
            incoming,
            blocks: r.Action()? == NET_FW_ACTION_BLOCK,
            on: r.Enabled()?.as_bool(),
            protocol: protocol_name(r.Protocol()?),
            ports: ports.map(any).unwrap_or_else(|_| "Any".into()),
            addresses: r.RemoteAddresses().map(any).map(|a| a.replace("/255.255.255.255", "")).unwrap_or_else(|_| "Any".into()),
            profiles: profile_names(r.Profiles()?),
            ours: r.Grouping().is_ok_and(|g| g == GROUP),
        };
        let service = r.ServiceName().map(string).unwrap_or_default();
        rule.id = format!(
            "{}|{:?}|{incoming}|{}|{}|{}|{}|{}|{service}",
            rule.name, rule.app, rule.blocks, rule.protocol, rule.ports, rule.addresses, rule.profiles
        );
        rule.name = readable(&rule.name);
        Ok(rule)
    }
}

pub fn view() -> Result<View, String> {
    let policy = policy()?;
    let current = unsafe { policy.CurrentProfileTypes() }.unwrap_or(0);
    let profiles = PROFILES
        .iter()
        .map(|&(name, bit)| unsafe {
            let p = NET_FW_PROFILE_TYPE2(bit);
            Ok(Profile {
                name,
                on: policy.get_FirewallEnabled(p)?.as_bool(),
                active: current & bit != 0,
                blocks_incoming: policy.get_DefaultInboundAction(p)? == NET_FW_ACTION_BLOCK,
                blocks_outgoing: policy.get_DefaultOutboundAction(p)? != NET_FW_ACTION_ALLOW,
            })
        })
        .collect::<windows::core::Result<_>>()
        .map_err(said)?;
    let mut rules: Vec<Rule> = each_rule(&policy)?.iter().filter_map(|r| describe(r).ok()).collect();
    rules.sort_by_key(|r| (!r.ours, r.name.to_lowercase()));
    Ok(View { profiles, rules, blocked: blocked() })
}

/// Whether Windows' own firewall guards every network that is connected now.
pub fn is_on() -> bool {
    let Ok(policy) = policy() else { return false };
    let current = unsafe { policy.CurrentProfileTypes() }.unwrap_or(0);
    let on = |bit: i32| unsafe { policy.get_FirewallEnabled(NET_FW_PROFILE_TYPE2(bit)) }.is_ok_and(|v| v.as_bool());
    current != 0 && [1, 2, 4].into_iter().filter(|bit| current & bit != 0).all(on)
}

/// Turns exactly the rule the user confirmed on or off.
pub fn switch(id: &str, on: bool) -> Result<(), String> {
    let rules = each_rule(&policy()?)?;
    let rule = rules
        .iter()
        .find(|r| describe(r).is_ok_and(|d| d.id == id && d.on != on))
        .ok_or("This rule has changed. Look at the list again.")?;
    unsafe { rule.SetEnabled(VARIANT_BOOL::from(on)) }.map_err(said)
}

pub enum Target {
    Program(String),
    Address(IpAddr),
}

/// Blocks a program or an address in both directions.
pub fn block(target: Target) -> Result<(), String> {
    let policy = policy()?;
    let all = unsafe { policy.Rules() }.map_err(said)?;
    let name = match &target {
        Target::Program(path) => {
            let p = Path::new(path);
            if !p.is_absolute() || !p.is_file() {
                return Err("This program's file is not there any more".into());
            }
            if part_of_windows(path) {
                return Err("This is part of Windows. Blocking it could cut off your internet, so it isn't offered here.".into());
            }
            p.file_name().unwrap_or_default().to_string_lossy().to_string()
        }
        Target::Address(ip) if crate::geo::is_public(*ip) => ip.to_string(),
        Target::Address(_) => return Err("Only addresses on the internet can be blocked here".into()),
    };
    for incoming in [false, true] {
        let make = || -> windows::core::Result<()> {
            unsafe {
                let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
                rule.SetName(&BSTR::from(format!("Ultimate Toolset: block {name}")))?;
                rule.SetDescription(&BSTR::from("Made in Ultimate Toolset when you pressed Block. You can delete it there."))?;
                rule.SetGrouping(&BSTR::from(GROUP))?;
                match &target {
                    Target::Program(path) => rule.SetApplicationName(&BSTR::from(path.as_str()))?,
                    Target::Address(ip) => rule.SetRemoteAddresses(&BSTR::from(ip.to_string()))?,
                }
                rule.SetDirection(if incoming { NET_FW_RULE_DIR_IN } else { NET_FW_RULE_DIR_OUT })?;
                rule.SetAction(NET_FW_ACTION_BLOCK)?;
                rule.SetProfiles(ALL_PROFILES)?;
                rule.SetEnabled(VARIANT_TRUE)?;
                all.Add(&rule)
            }
        };
        make().map_err(said)?;
    }
    Ok(())
}

/// Windows deletes by name, so this first makes sure that name belongs only to this app's rules.
pub fn delete(name: &str) -> Result<(), String> {
    let policy = policy()?;
    let same: Vec<Rule> = each_rule(&policy)?.iter().filter_map(|r| describe(r).ok()).filter(|r| r.name == name).collect();
    if same.is_empty() || !same.iter().all(|r| r.ours) {
        return Err("Only rules made in Ultimate Toolset can be deleted here".into());
    }
    let all = unsafe { policy.Rules() }.map_err(said)?;
    for _ in same {
        unsafe { all.Remove(&BSTR::from(name)) }.map_err(said)?;
    }
    Ok(())
}

pub fn part_of_windows(path: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    path.to_lowercase().starts_with(&format!(r"{root}\"))
}

fn parse_log(text: &str) -> Vec<Blocked> {
    text.lines()
        .rev()
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            (f.len() >= 8 && f[2] == "DROP").then(|| Blocked {
                time: format!("{} {}", f[0], f[1]),
                protocol: f[3].into(),
                from: f[4].into(),
                to: f[5].into(),
                port: f[7].into(),
                incoming: !f.contains(&"SEND"),
            })
        })
        .take(200)
        .collect()
}

fn blocked() -> Option<Vec<Blocked>> {
    let root = std::env::var("SystemRoot").ok()?;
    let mut file = fs::File::open(format!(r"{root}\System32\LogFiles\Firewall\pfirewall.log")).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(256 * 1024))).ok()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).ok()?;
    (size > 0).then(|| parse_log(&String::from_utf8_lossy(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_profiles_and_rules() {
        let v = view().unwrap();
        assert_eq!(v.profiles.len(), 3);
        assert!(v.rules.len() > 50, "{}", v.rules.len());
        assert!(v.rules.iter().all(|r| !r.name.starts_with('@')));
        assert!(v.rules.iter().any(|r| r.incoming) && v.rules.iter().any(|r| !r.incoming));
        println!("{:?}\n{:?}\nblocked {:?}", v.profiles, v.rules[0], v.blocked.map(|b| b.len()));
        let ids: std::collections::HashSet<_> = v.rules.iter().map(|r| &r.id).collect();
        println!("{} rules, {} different", v.rules.len(), ids.len());
    }

    #[test]
    fn never_blocks_windows_or_home_addresses() {
        let cmd = format!(r"{}\System32\cmd.exe", std::env::var("SystemRoot").unwrap());
        assert!(block(Target::Program(cmd)).unwrap_err().contains("part of Windows"));
        assert!(block(Target::Program(r"C:\not\there.exe".into())).is_err());
        assert!(block(Target::Address("192.168.1.1".parse().unwrap())).is_err());
    }

    #[test]
    fn only_deletes_its_own_rules() {
        let other = view().unwrap().rules.into_iter().find(|r| !r.ours).unwrap();
        assert!(delete(&other.name).unwrap_err().contains("Only rules made"));
        assert!(switch("no such rule", false).is_err());
    }

    #[test]
    fn blocked_traffic_is_read_newest_first() {
        let log = "#Version: 1.5\n#Fields: date time action protocol src-ip dst-ip src-port dst-port size tcpflags tcpsyn tcpack tcpwin icmptype icmpcode info path pid\n\
2026-12-29 10:00:00 DROP TCP 1.2.3.4 192.168.1.20 50000 445 60 S 1 0 1 - - - RECEIVE 4\n\
2026-12-29 10:00:01 ALLOW UDP 192.168.1.20 1.1.1.1 5000 53 0 - - - - - - - SEND 9\n\
2026-12-29 10:00:02 DROP UDP 192.168.1.20 5.5.5.5 5001 99 0 - - - - - - - SEND 9\n";
        let b = parse_log(log);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].to.as_str(), b[0].port.as_str(), b[0].incoming), ("5.5.5.5", "99", false));
        assert_eq!((b[1].from.as_str(), b[1].port.as_str(), b[1].incoming), ("1.2.3.4", "445", true));
    }

    /// Changes the real firewall for a few seconds, so it needs administrator rights and is never run by itself.
    #[test]
    #[ignore]
    fn admin_blocks_one_address_and_removes_it_again() {
        let reach = |ip: &str| std::net::TcpStream::connect_timeout(&format!("{ip}:443").parse().unwrap(), std::time::Duration::from_secs(4)).map(|_| ()).map_err(|e| e.to_string());
        let ours = || view().map(|v| v.rules.into_iter().filter(|r| r.name == "Ultimate Toolset: block 9.9.9.9").collect::<Vec<_>>());
        let all_on = |on| ours().and_then(|l| l.iter().try_for_each(|r| switch(&r.id, on)));
        assert!(ours().unwrap().is_empty(), "a rule for 9.9.9.9 is already there, so it is left alone");
        let before = reach("9.9.9.9");
        let made = block(Target::Address("9.9.9.9".parse().unwrap()));
        let rules = ours();
        let (blocked, other) = (reach("9.9.9.9"), reach("149.112.112.112"));
        let (off, while_off) = (all_on(false), reach("9.9.9.9"));
        let (on, while_on) = (all_on(true), reach("9.9.9.9"));
        // Removed before anything is judged, so a failure can't leave the rule behind.
        let removed = delete("Ultimate Toolset: block 9.9.9.9");
        let (left, after) = (ours(), reach("9.9.9.9"));
        println!("before {before:?}\nmade {made:?}\nrules {rules:?}\nblocked {blocked:?}\nanother address {other:?}\nswitched off {off:?} {while_off:?}\nswitched on {on:?} {while_on:?}\nremoved {removed:?}\nleft {left:?}\nafter {after:?}");
        assert!(before.is_ok() && made.is_ok() && rules.unwrap().len() == 2);
        assert!(blocked.is_err() && other.is_ok());
        assert!(off.is_ok() && while_off.is_ok() && on.is_ok() && while_on.is_err());
        assert!(removed.is_ok() && left.unwrap().is_empty() && after.is_ok());
    }
}
