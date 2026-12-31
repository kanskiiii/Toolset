//! Shows single packets as they pass this PC's network adapters, through Windows' own Packet Monitor. It runs only while the
//! page is open and only after the user presses the button. Contents are cut off unless the user asks for them.
//! Everything stays in memory until the user saves it.
use crate::lock;
use crate::net::{Net, own_addresses};
use ferrisetw::{EventRecord, parser::Parser, provider::Provider, schema_locator::SchemaLocator, trace::{UserTrace, stop_trace_by_name}};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SESSION: &str = "KanskiToolsetPackets";
/// Microsoft-Windows-PktMon
const PROVIDER: u128 = 0x4d4f80d9_c8bd_4d73_bb5b_19c90402c5ac;
const MOST: usize = 30_000;
const MOST_BYTES: usize = 64 << 20;
const SHOWN: usize = 300;
/// Long enough for the headers of every usual packet.
const HEADERS: u32 = 128;
const CONTENTS: u32 = 2048;
/// Nobody looks at the page any more, for example because the window was closed to the clock.
const ALONE: Duration = Duration::from_secs(45);

/// What the first bytes of a packet are. The numbers are the ones Windows uses.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Link {
    Ethernet,
    Wifi,
    Ip,
}

#[derive(Clone, Debug)]
struct Packet {
    n: u64,
    /// Microseconds since 1970.
    at: i64,
    size: u32,
    link: Link,
    dropped: bool,
    out: bool,
    head: Head,
    /// What the port is usually for.
    service: Option<&'static str>,
    info: String,
    app: Option<Arc<str>>,
    host: Option<Arc<str>>,
    data: Vec<u8>,
}

/// Where everything is inside a packet.
#[derive(Clone, Debug, Default, PartialEq)]
struct Head {
    protocol: &'static str,
    from: Option<IpAddr>,
    to: Option<IpAddr>,
    from_port: Option<u16>,
    to_port: Option<u16>,
    ip: usize,
    /// Where TCP, UDP and the like begin.
    inner: usize,
    /// Where the contents begin.
    body: usize,
    /// How long the packet says it is from `ip` on.
    long: usize,
}

fn two(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?))
}
fn four(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}
fn v4(d: &[u8], at: usize) -> Option<IpAddr> {
    Some(Ipv4Addr::from(<[u8; 4]>::try_from(d.get(at..at + 4)?).ok()?).into())
}
fn v6(d: &[u8], at: usize) -> Option<IpAddr> {
    Some(Ipv6Addr::from(<[u8; 16]>::try_from(d.get(at..at + 16)?).ok()?).into())
}

/// The kind of what is inside, and where it begins.
fn unwrap(link: Link, d: &[u8]) -> Option<(u16, usize)> {
    match link {
        Link::Ethernet => {
            let (mut kind, mut at) = (two(d, 12)?, 14);
            // Marks of a virtual network come before the real kind.
            while matches!(kind, 0x8100 | 0x88A8) {
                (kind, at) = (two(d, at + 2)?, at + 4);
            }
            Some((kind, at))
        }
        Link::Wifi => {
            let (kind, way) = (*d.first()?, *d.get(1)?);
            // Only frames that carry data, and not the empty ones.
            if kind & 0x0C != 0x08 || kind & 0x40 != 0 {
                return None;
            }
            let at = 24 + if way & 3 == 3 { 6 } else { 0 } + if kind & 0x80 != 0 { 2 } else { 0 };
            (d.get(at..at + 3)? == [0xAA, 0xAA, 3]).then_some((two(d, at + 6)?, at + 8))
        }
        Link::Ip => Some((if d.first()? >> 4 == 6 { 0x86DD } else { 0x0800 }, 0)),
    }
}

fn head(link: Link, d: &[u8]) -> Head {
    let nothing = || Head { protocol: "Other", inner: d.len(), body: d.len(), ..Default::default() };
    let Some((kind, ip)) = unwrap(link, d) else { return nothing() };
    let known = || match kind {
        0x0806 => Some(Head { protocol: "ARP", from: v4(d, ip + 14), to: v4(d, ip + 24), ip, inner: ip, body: d.len(), long: 28, ..Default::default() }),
        0x0800 => {
            let inner = ip + usize::from(d.get(ip)? & 15) * 4;
            // Only the first piece of a cut packet has ports.
            let first = two(d, ip + 6)? & 0x1FFF == 0;
            // Zero when the adapter fills it in later.
            let long = usize::from(two(d, ip + 2)?);
            Some(inside(d, Head { from: v4(d, ip + 12), to: v4(d, ip + 16), ip, inner, long, ..Default::default() }, *d.get(ip + 9)?, first))
        }
        0x86DD => {
            let (mut next, mut inner, mut first) = (*d.get(ip + 6)?, ip + 40, true);
            while let 0 | 43 | 44 | 60 = next {
                let long = if next == 44 { 8 } else { usize::from(*d.get(inner + 1)?) * 8 + 8 };
                first &= next != 44 || two(d, inner + 2)? >> 3 == 0;
                (next, inner) = (*d.get(inner)?, inner + long);
            }
            Some(inside(d, Head { from: v6(d, ip + 8), to: v6(d, ip + 24), ip, inner, long: usize::from(two(d, ip + 4)?) + 40, ..Default::default() }, next, first))
        }
        _ => None,
    };
    known().unwrap_or_else(nothing)
}

fn inside(d: &[u8], mut h: Head, kind: u8, first: bool) -> Head {
    let at = h.inner;
    (h.protocol, h.body) = match kind {
        6 if first => ("TCP", at + d.get(at + 12).map_or(20, |b| usize::from(b >> 4) * 4).max(20)),
        17 if first => ("UDP", at + 8),
        6 => ("TCP", at),
        17 => ("UDP", at),
        1 => ("ICMP", at + 8),
        58 => ("ICMPv6", at + 8),
        2 => ("IGMP", at + 8),
        _ => ("Other", at),
    };
    if first && matches!(kind, 6 | 17) {
        (h.from_port, h.to_port) = (two(d, at), two(d, at + 2));
    }
    h
}

/// What usually answers on a port. A program can use any port for anything, so this is only the usual meaning.
pub fn service(port: u16, udp: bool) -> Option<&'static str> {
    Some(match port {
        21 => "FTP",
        22 => "SSH",
        23 => "Telnet",
        25 | 465 | 587 => "SMTP",
        53 => "DNS",
        67 | 68 | 546 | 547 => "DHCP",
        80 | 8080 => "HTTP",
        110 | 995 => "POP3",
        123 => "NTP",
        135 => "RPC",
        137..=139 => "NetBIOS",
        143 | 993 => "IMAP",
        161 | 162 => "SNMP",
        389 | 636 => "LDAP",
        443 | 8443 if udp => "QUIC",
        443 | 8443 => "HTTPS",
        445 => "SMB",
        554 => "RTSP",
        631 => "IPP",
        853 => "DNS",
        1194 => "OpenVPN",
        1433 => "SQL-Server",
        1883 | 8883 => "MQTT",
        1900 => "SSDP",
        2049 => "NFS",
        3306 => "MySQL",
        3389 => "RDP",
        3478..=3481 => "STUN",
        3702 => "WS-Discovery",
        5060 | 5061 => "SIP",
        5222 | 5223 | 5228 => "Push",
        5353 => "mDNS",
        5355 => "LLMNR",
        5432 => "PostgreSQL",
        5900 => "VNC",
        6379 => "Redis",
        8008 | 8009 => "Chromecast",
        9100 => "Printer",
        27017 => "MongoDB",
        27015..=27050 => "Steam",
        32400 => "Plex",
        51820 => "WireGuard",
        _ => return None,
    })
}

const FLAGS: [(u8, &str); 8] = [(2, "SYN"), (16, "ACK"), (8, "PSH"), (1, "FIN"), (4, "RST"), (32, "URG"), (64, "ECE"), (128, "CWR")];

fn flags(d: &[u8], h: &Head) -> Option<String> {
    let b = *d.get(h.inner + 13)?;
    Some(FLAGS.iter().filter(|f| b & f.0 != 0).map(|f| f.1).collect::<Vec<_>>().join(" "))
}

/// How much the packet carries besides its headers.
fn carries(h: &Head, size: u32) -> usize {
    // Without a length of its own, for example when the adapter splits it up later, the whole size counts.
    let end = if h.long > 0 && h.protocol != "ARP" { h.ip + h.long } else { size as usize };
    end.max(h.body) - h.body
}

/// The name a DNS message asks about.
fn asked(d: &[u8]) -> Option<String> {
    let (mut at, mut out) = (12, String::new());
    if two(d, 4)? == 0 {
        return None;
    }
    loop {
        let long = usize::from(*d.get(at)?);
        if long == 0 {
            break;
        }
        // Names in a question are never shortened.
        if long > 63 || out.len() > 253 {
            return None;
        }
        if !out.is_empty() {
            out.push('.');
        }
        out.extend(d.get(at + 1..at + 1 + long)?.iter().map(|&b| if b.is_ascii_graphic() { char::from(b) } else { '?' }));
        at += long + 1;
    }
    (!out.is_empty()).then_some(out)
}

/// The site a browser wants, which it says openly at the start of an encrypted connection.
fn greeted(d: &[u8]) -> Option<String> {
    if d.first()? != &22 || d.get(5)? != &1 {
        return None;
    }
    let mut at = 43;
    at += 1 + usize::from(*d.get(at)?);
    at += 2 + usize::from(two(d, at)?);
    at += 1 + usize::from(*d.get(at)?);
    let end = at + 2 + usize::from(two(d, at)?);
    at += 2;
    while at + 4 <= end {
        let (kind, long) = (two(d, at)?, usize::from(two(d, at + 2)?));
        if kind == 0 {
            let name = d.get(at + 9..at + 9 + usize::from(two(d, at + 7)?))?;
            return name.iter().all(u8::is_ascii_graphic).then(|| String::from_utf8_lossy(name).into_owned());
        }
        at += 4 + long;
    }
    None
}

fn info(d: &[u8], h: &Head, size: u32) -> String {
    let body = d.get(h.body..).unwrap_or_default();
    let more = carries(h, size);
    match h.protocol {
        "TCP" => {
            let mut t = flags(d, h).unwrap_or_default();
            if let Some(name) = greeted(body) {
                t = format!("Hello to {name}");
            } else if more > 0 {
                t += &format!(", {more} bytes");
            }
            t
        }
        "UDP" => match [h.from_port, h.to_port].iter().flatten().any(|p| [53, 5353, 5355].contains(p)).then(|| asked(body)).flatten() {
            Some(name) if body[2] & 0x80 == 0 => format!("Asks for {name}"),
            Some(name) => format!("Answer about {name}"),
            None => format!("{more} bytes"),
        },
        "ICMP" | "ICMPv6" => match (h.protocol, d.get(h.inner)) {
            ("ICMP", Some(8)) | (_, Some(128)) => "Ping".into(),
            ("ICMP", Some(0)) | (_, Some(129)) => "Answer to a ping".into(),
            ("ICMP", Some(3)) | ("ICMPv6", Some(1)) => "Can't be reached".into(),
            ("ICMP", Some(11)) | ("ICMPv6", Some(3)) => "Took too many steps".into(),
            (_, Some(133..=137)) => "Neighbours finding each other".into(),
            (_, Some(k)) => format!("Type {k}"),
            _ => String::new(),
        },
        "ARP" => match two(d, h.ip + 6) {
            Some(1) => "Who has this address?".into(),
            _ => "I have this address".into(),
        },
        _ => String::new(),
    }
}

fn packet(link: Link, mut data: Vec<u8>, size: u32, contents: bool, own: &HashSet<IpAddr>) -> Packet {
    let head = head(link, &data);
    if !contents {
        data.truncate(head.body);
    }
    let udp = head.protocol == "UDP";
    // The lower port is nearly always the one with a meaning.
    let mut ports: Vec<u16> = [head.from_port, head.to_port].into_iter().flatten().collect();
    ports.sort();
    Packet {
        n: 0,
        at: 0,
        size,
        link,
        dropped: false,
        out: head.from.is_some_and(|a| own.contains(&a)),
        service: ports.iter().find_map(|&p| service(p, udp)),
        info: info(&data, &head, size),
        app: None,
        host: None,
        head,
        data,
    }
}

impl Packet {
    /// The other end's address.
    fn other(&self) -> Option<IpAddr> {
        if self.out { self.head.to } else { self.head.from }
    }
    fn own_port(&self) -> Option<u16> {
        if self.out { self.head.from_port } else { self.head.to_port }
    }
}

// ---- Filters

#[derive(Clone, Debug, PartialEq)]
enum Test {
    Protocol(String),
    Out(bool),
    Dropped,
    Ip(Vec<String>),
    Port(Vec<u16>),
    App(Vec<String>),
    Host(Vec<String>),
    Larger(u32),
    Smaller(u32),
    Text(String),
}

/// Words that all have to fit. "!" before one turns it around.
fn filter(text: &str) -> Result<Vec<(bool, Test)>, String> {
    let one = |word: &str| -> Result<(bool, Test), String> {
        let (yes, word) = word.strip_prefix('!').map_or((true, word), |w| (false, w));
        let low = word.to_lowercase();
        let number = |t: &str| t.parse::<u32>().map_err(|_| format!("\"{t}\" isn't a number"));
        let test = if let Some(n) = low.strip_prefix("size>") {
            Test::Larger(number(n)?)
        } else if let Some(n) = low.strip_prefix("size<") {
            Test::Smaller(number(n)?)
        } else if let Some((key, value)) = low.split_once(':').filter(|(k, _)| k.len() > 1 && k.chars().all(|c| c.is_ascii_alphabetic()) && u16::from_str_radix(k, 16).is_err()) {
            let values: Vec<String> = value.split(',').filter(|v| !v.is_empty()).map(String::from).collect();
            if values.is_empty() {
                return Err(format!("Something is missing after \"{key}:\""));
            }
            match key {
                "port" => Test::Port(values.iter().map(|v| v.parse().map_err(|_| format!("\"{v}\" isn't a port"))).collect::<Result<_, _>>()?),
                "ip" => Test::Ip(values),
                "app" => Test::App(values),
                "host" => Test::Host(values),
                "proto" => Test::Protocol(values[0].clone()),
                _ => return Err(format!("\"{key}:\" isn't known. Use ip:, port:, app:, host: or proto:")),
            }
        } else {
            match low.as_str() {
                "" => return Err("Something is missing after \"!\"".into()),
                "in" => Test::Out(false),
                "out" => Test::Out(true),
                "dropped" => Test::Dropped,
                "tcp" | "udp" | "icmp" | "icmpv6" | "arp" | "igmp" | "dns" | "http" | "https" | "quic" | "mdns" => Test::Protocol(low),
                _ => Test::Text(low),
            }
        };
        Ok((yes, test))
    };
    text.split_whitespace().map(one).collect()
}

fn has(text: Option<&str>, all: &[String]) -> bool {
    text.is_some_and(|t| {
        // Words of a filter are split at spaces, so a name with spaces is written with "_".
        let t = t.to_lowercase().replace(' ', "_");
        all.iter().any(|a| t.contains(a.as_str()))
    })
}

fn fits(p: &Packet, tests: &[(bool, Test)]) -> bool {
    let ip = |all: &[String]| {
        [p.head.from, p.head.to].iter().flatten().any(|a| {
            let t = a.to_string();
            // "192.168." is a whole network, "1.2.3.4" is one address.
            all.iter().any(|v| t == *v || (v.ends_with(['.', ':']) && t.starts_with(v.as_str())))
        })
    };
    tests.iter().all(|(yes, t)| {
        *yes == match t {
            Test::Protocol(n) => p.head.protocol.eq_ignore_ascii_case(n) || p.service.is_some_and(|s| s.eq_ignore_ascii_case(n)),
            Test::Out(out) => p.out == *out,
            Test::Dropped => p.dropped,
            Test::Ip(all) => ip(all),
            Test::Port(all) => [p.head.from_port, p.head.to_port].iter().flatten().any(|x| all.contains(x)),
            Test::App(all) => has(p.app.as_deref(), all),
            Test::Host(all) => has(p.host.as_deref(), all),
            Test::Larger(n) => p.size > *n,
            Test::Smaller(n) => p.size < *n,
            Test::Text(t) => {
                let one = std::slice::from_ref(t);
                has(p.app.as_deref(), one) || has(p.host.as_deref(), one) || has(Some(&p.info), one) || has(p.service, one) || [p.head.from, p.head.to].iter().flatten().any(|a| a.to_string().contains(t.as_str()))
            }
        }
    })
}

// ---- Capturing

#[derive(Default)]
struct Kept {
    packets: VecDeque<Packet>,
    bytes: usize,
    seen: u64,
    own: HashSet<IpAddr>,
    contents: bool,
    /// Windows can show one packet at more than one layer of an adapter.
    recent: VecDeque<(u64, u16)>,
}

impl Kept {
    fn new_to_us(&mut self, id: (u64, u16)) -> bool {
        // Looked at from the end, because a repeat comes right after the first.
        if self.recent.iter().rev().take(64).any(|r| *r == id) {
            return false;
        }
        if self.recent.len() >= 64 {
            self.recent.pop_front();
        }
        self.recent.push_back(id);
        true
    }

    fn add(&mut self, mut p: Packet) {
        self.seen += 1;
        p.n = self.seen;
        self.bytes += p.data.len();
        self.packets.push_back(p);
        while self.packets.len() > MOST || self.bytes > MOST_BYTES {
            let Some(old) = self.packets.pop_front() else { break };
            self.bytes -= old.data.len();
        }
    }
}

fn hear(kept: &Mutex<Kept>, r: &EventRecord, l: &SchemaLocator) -> Option<()> {
    let dropped = match r.event_id() {
        160 => false,
        170 => true,
        _ => return None,
    };
    let schema = l.event_schema(r).ok()?;
    let p = Parser::create(r, &schema);
    let link = match p.try_parse::<u16>("PacketType").ok()? {
        1 => Link::Ethernet,
        2 => Link::Wifi,
        3 => Link::Ip,
        _ => return None,
    };
    let id = (p.try_parse::<u64>("PktGroupId").ok()?, p.try_parse::<u16>("PktNumber").ok()?);
    let size = u32::from(p.try_parse::<u16>("OriginalPayloadSize").ok()?);
    let data = p.try_parse::<Vec<u8>>("Payload").ok()?;
    let mut k = lock(kept);
    if !dropped && !k.new_to_us(id) {
        return None;
    }
    let mut packet = packet(link, data, size, k.contents, &k.own);
    // Tenths of microseconds since 1601.
    packet.at = r.raw_timestamp() / 10 - 11_644_473_600_000_000;
    packet.dropped = dropped;
    k.add(packet);
    Some(())
}

struct Running {
    _trace: UserTrace,
    monitor: Child,
}

#[derive(Default)]
struct State {
    running: Option<Running>,
    looked: Option<Instant>,
    problem: Option<String>,
    /// Which program uses a port of this PC. Kept, because short connections are gone when they are looked up.
    owners: HashMap<(bool, u16), Arc<str>>,
}

#[derive(Clone, Default)]
pub struct Capture {
    kept: Arc<Mutex<Kept>>,
    state: Arc<Mutex<State>>,
}

/// Versions 0.7 to 0.10 left Windows' own log of the packets beside the app, up to 512 MB of it.
pub fn remove_old_log(folder: &std::path::Path) {
    let _ = std::fs::remove_file(folder.join("PktMon.etl"));
}

fn pktmon() -> Result<Command, String> {
    let file = std::path::Path::new(&std::env::var("SystemRoot").map_err(|e| e.to_string())?).join(r"System32\PktMon.exe");
    if !file.exists() {
        return Err("This version of Windows has no Packet Monitor. It came with Windows 10 version 1809".into());
    }
    let mut c = Command::new(file);
    const NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    Ok(c)
}

impl Capture {
    pub fn start(&self, contents: bool) -> Result<(), String> {
        let mut s = lock(&self.state);
        if s.running.is_some() {
            return Ok(());
        }
        // Left behind only if the app was ended by force while it captured. Someone else's capture is never stopped.
        if stop_trace_by_name(SESSION).is_ok() {
            let _ = pktmon()?.arg("stop").status();
        }
        *lock(&self.kept) = Kept { own: own_addresses(), contents, ..Default::default() };
        let sink = self.kept.clone();
        let provider = Provider::by_guid(PROVIDER).any(0x10).add_callback(move |r: &EventRecord, l: &SchemaLocator| {
            let _ = hear(&sink, r, l);
        }).build();
        let trace = UserTrace::new().named(SESSION.into()).enable(provider).start_and_process().map_err(|_| "Reading packets needs Ultimate Toolset to run as administrator")?;
        let size = if contents { CONTENTS } else { HEADERS }.to_string();
        // "real-time" is said to write no file, but it does, so that file goes nowhere.
        let mut monitor = pktmon()?
            .args(["start", "--capture", "--comp", "nics", "--pkt-size", &size, "--flags", "0x10", "--log-mode", "real-time", "--file-size", "1", "--file-name", "NUL"])
            .spawn()
            .map_err(|e| format!("Windows' Packet Monitor didn't start: {e}"))?;
        thread::sleep(Duration::from_millis(600));
        if monitor.try_wait().ok().flatten().is_some() {
            return Err("Windows' Packet Monitor didn't start. Another program may be using it, or this Windows is older than version 2004".into());
        }
        (s.running, s.problem, s.looked) = (Some(Running { _trace: trace, monitor }), None, Some(Instant::now()));
        drop(s);
        let me = self.clone();
        thread::spawn(move || me.watch());
        Ok(())
    }

    fn watch(&self) {
        loop {
            thread::sleep(Duration::from_millis(500));
            let mut s = lock(&self.state);
            let alone = s.looked.is_none_or(|l| l.elapsed() > ALONE);
            let Some(r) = s.running.as_mut() else { return };
            let ended = r.monitor.try_wait().ok().flatten().is_some();
            if ended {
                s.problem = Some("Windows' Packet Monitor stopped by itself".into());
            }
            if ended || alone {
                drop(s);
                return self.stop();
            }
        }
    }

    pub fn stop(&self) {
        let Some(mut r) = lock(&self.state).running.take() else { return };
        let _ = r.monitor.kill();
        let _ = r.monitor.wait();
        // The driver would go on without this.
        if let Ok(mut c) = pktmon() {
            let _ = c.arg("stop").status();
        }
    }

    pub fn clear(&self) {
        let mut k = lock(&self.kept);
        (k.packets, k.bytes, k.seen) = Default::default();
    }

    /// Says which program and which name belongs to the newest packets.
    fn label(&self, net: &Net) {
        let mut s = lock(&self.state);
        s.looked = Some(Instant::now());
        if s.running.is_none() {
            return;
        }
        for app in net.apps() {
            let name: Arc<str> = app.name.into();
            for c in app.connections {
                s.owners.insert((c.protocol == "TCP", c.local_port), name.clone());
            }
        }
        let mut names: HashMap<IpAddr, Option<Arc<str>>> = HashMap::new();
        let mut k = lock(&self.kept);
        let since = k.packets.back().map_or(0, |p| p.at) - 4_000_000;
        for p in k.packets.iter_mut().rev().take_while(|p| p.at > since) {
            if p.app.is_none() && matches!(p.head.protocol, "TCP" | "UDP") {
                p.app = p.own_port().and_then(|port| s.owners.get(&(p.head.protocol == "TCP", port)).cloned());
            }
            if p.host.is_none() {
                p.host = p.other().and_then(|a| names.entry(a).or_insert_with(|| net.host(a).map(Into::into)).clone());
            }
        }
    }

    pub fn view(&self, net: &Net, text: &str) -> View {
        self.label(net);
        let (tests, wrong) = match filter(text) {
            Ok(t) => (t, None),
            Err(e) => (vec![], Some(e)),
        };
        let (running, problem) = {
            let s = lock(&self.state);
            (s.running.is_some(), s.problem.clone())
        };
        let k = lock(&self.kept);
        let mut v = View { running, problem, wrong, contents: k.contents, seen: k.seen, kept: k.packets.len(), pace: vec![0; 60], ..Default::default() };
        let now = if running { chrono::Utc::now().timestamp_micros() } else { k.packets.back().map_or(0, |p| p.at) };
        let mut kinds: HashMap<&str, (u32, u64)> = HashMap::new();
        let mut ends: HashMap<IpAddr, End> = HashMap::new();
        for p in k.packets.iter().rev().filter(|p| fits(p, &tests)) {
            v.fitting += 1;
            v.bytes += u64::from(p.size);
            if v.list.len() < SHOWN {
                v.list.push(Row::from(p));
            }
            let ago = (now - p.at).max(0) / 1_000_000;
            if ago < 60 {
                v.pace[59 - ago as usize] += 1;
            }
            let kind = kinds.entry(p.service.unwrap_or(p.head.protocol)).or_default();
            (kind.0, kind.1) = (kind.0 + 1, kind.1 + u64::from(p.size));
            if let Some(a) = p.other() {
                let e = ends.entry(a).or_insert_with(|| End { address: a, host: None, app: None, count: 0, bytes: 0 });
                (e.count, e.bytes) = (e.count + 1, e.bytes + u64::from(p.size));
                if e.host.is_none() {
                    e.host.clone_from(&p.host);
                }
                if e.app.is_none() {
                    e.app.clone_from(&p.app);
                }
            }
        }
        v.kinds = kinds.into_iter().map(|(name, (count, bytes))| Kind { name, count, bytes }).collect();
        v.kinds.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(b.name)));
        v.ends = ends.into_values().collect();
        v.ends.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.address.cmp(&b.address)));
        v.ends.truncate(8);
        v
    }

    pub fn detail(&self, n: u64) -> Option<Detail> {
        let k = lock(&self.kept);
        let first = k.packets.front()?.n;
        let p = k.packets.get(usize::try_from(n.checked_sub(first)?).ok()?)?;
        Some(Detail { row: Row::from(p), layers: layers(p), bytes: p.data.clone(), cut: (p.size as usize).saturating_sub(p.data.len()) })
    }

    /// In the format Wireshark opens.
    pub fn save(&self, text: &str) -> Result<Vec<u8>, String> {
        let tests = filter(text)?;
        let k = lock(&self.kept);
        let fitting: Vec<&Packet> = k.packets.iter().filter(|p| fits(p, &tests)).collect();
        if fitting.is_empty() { Err("There are no packets to save".into()) } else { Ok(pcapng(&fitting)) }
    }
}

fn pcapng(all: &[&Packet]) -> Vec<u8> {
    let mut out = vec![];
    let mut block = |kind: u32, body: &[u8]| {
        let long = (12 + body.len()) as u32;
        out.extend(kind.to_le_bytes());
        out.extend(long.to_le_bytes());
        out.extend(body);
        out.extend(long.to_le_bytes());
    };
    let mut start = vec![];
    start.extend(0x1A2B_3C4Du32.to_le_bytes());
    start.extend([1, 0, 0, 0]);
    start.extend([0xFF; 8]);
    block(0x0A0D_0D0A, &start);
    // One "adapter" for each kind of packet, in the order of `Link`: Ethernet, Wi-Fi, bare IP.
    for link in [1u16, 105, 101] {
        let mut b = link.to_le_bytes().to_vec();
        b.extend([0; 6]);
        block(1, &b);
    }
    for p in all {
        let mut b = vec![];
        b.extend((p.link as u32).to_le_bytes());
        b.extend(((p.at >> 32) as u32).to_le_bytes());
        b.extend((p.at as u32).to_le_bytes());
        b.extend((p.data.len() as u32).to_le_bytes());
        b.extend(p.size.max(p.data.len() as u32).to_le_bytes());
        b.extend(&p.data);
        b.resize(b.len().next_multiple_of(4), 0);
        block(6, &b);
    }
    out
}

fn layers(p: &Packet) -> Vec<Layer> {
    let (d, h) = (&p.data[..], &p.head);
    let mac = |at: usize| d.get(at..at + 6).map(|m| crate::devices::mac_text(m.try_into().unwrap()));
    let mut out = vec![];
    let mut add = |name: &str, rows: Vec<(&'static str, Option<String>)>| {
        out.push(Layer { name: name.into(), rows: rows.into_iter().filter_map(|(k, v)| Some((k, v?))).collect() });
    };
    match p.link {
        Link::Ethernet => add("Ethernet", vec![("From", mac(6)), ("To", mac(0)), ("Carries", two(d, 12).map(|k| format!("0x{k:04X}")))]),
        Link::Wifi => add("Wi-Fi", vec![("Receiver", mac(4)), ("Sender", mac(10))]),
        Link::Ip => {}
    }
    let from_to = |k: &'static str, a: Option<IpAddr>| (k, a.map(|a| a.to_string()));
    match h.from {
        Some(IpAddr::V4(_)) if h.protocol != "ARP" => add("IPv4", vec![
            from_to("From", h.from),
            from_to("To", h.to),
            ("Steps left", d.get(h.ip + 8).map(u8::to_string)),
            ("Length", two(d, h.ip + 2).map(|v| v.to_string())),
            ("Number", two(d, h.ip + 4).map(|v| v.to_string())),
            ("May be split", two(d, h.ip + 6).map(|f| if f & 0x4000 == 0 { "Yes" } else { "No" }.into())),
        ]),
        Some(IpAddr::V6(_)) => add("IPv6", vec![from_to("From", h.from), from_to("To", h.to), ("Steps left", d.get(h.ip + 7).map(u8::to_string)), ("Length", two(d, h.ip + 4).map(|v| v.to_string()))]),
        _ => {}
    }
    let at = h.inner;
    let ports = [("From port", h.from_port.map(|v| v.to_string())), ("To port", h.to_port.map(|v| v.to_string()))];
    match h.protocol {
        "TCP" => add("TCP", ports.into_iter().chain([
            ("Flags", flags(d, h)),
            ("Sequence", four(d, at + 4).map(|v| v.to_string())),
            ("Confirms", four(d, at + 8).map(|v| v.to_string())),
            ("Window", two(d, at + 14).map(|v| v.to_string())),
            ("Carries", Some(format!("{} bytes", carries(h, p.size)))),
        ]).collect()),
        "UDP" => add("UDP", ports.into_iter().chain([("Carries", Some(format!("{} bytes", carries(h, p.size))))]).collect()),
        "ICMP" | "ICMPv6" => add(h.protocol, vec![("Type", d.get(at).map(u8::to_string)), ("Code", d.get(at + 1).map(u8::to_string)), ("Meaning", Some(p.info.clone()))]),
        "ARP" => add("ARP", vec![("Meaning", Some(p.info.clone())), ("From", mac(h.ip + 8)), from_to("Address", h.from), from_to("About", h.to)]),
        _ => {}
    }
    out
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    n: u64,
    at: i64,
    out: bool,
    protocol: &'static str,
    service: Option<&'static str>,
    from: Option<IpAddr>,
    from_port: Option<u16>,
    to: Option<IpAddr>,
    to_port: Option<u16>,
    app: Option<Arc<str>>,
    host: Option<Arc<str>>,
    size: u32,
    info: String,
    dropped: bool,
}

impl From<&Packet> for Row {
    fn from(p: &Packet) -> Self {
        let h = &p.head;
        Self { n: p.n, at: p.at, out: p.out, protocol: h.protocol, service: p.service, from: h.from, from_port: h.from_port, to: h.to, to_port: h.to_port, app: p.app.clone(), host: p.host.clone(), size: p.size, info: p.info.clone(), dropped: p.dropped }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Kind {
    name: &'static str,
    count: u32,
    bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct End {
    address: IpAddr,
    host: Option<Arc<str>>,
    app: Option<Arc<str>>,
    count: u32,
    bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct View {
    running: bool,
    problem: Option<String>,
    /// What is wrong with the filter. Everything is shown then.
    wrong: Option<String>,
    contents: bool,
    /// Since the start. Only the newest are kept.
    seen: u64,
    kept: usize,
    fitting: usize,
    bytes: u64,
    /// Packets in each of the last 60 seconds.
    pace: Vec<u32>,
    list: Vec<Row>,
    kinds: Vec<Kind>,
    ends: Vec<End>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Layer {
    name: String,
    rows: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Detail {
    row: Row,
    layers: Vec<Layer>,
    bytes: Vec<u8>,
    /// How many bytes were left out.
    cut: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(kind: u16, rest: &[u8]) -> Vec<u8> {
        let mut d = vec![2, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0, 2];
        d.extend(kind.to_be_bytes());
        d.extend(rest);
        d
    }
    fn ipv4(protocol: u8, inner: &[u8]) -> Vec<u8> {
        let mut d = vec![0x45, 0];
        d.extend((20 + inner.len() as u16).to_be_bytes());
        d.extend([0, 7, 0x40, 0, 64, protocol, 0, 0, 192, 168, 1, 20, 1, 2, 3, 4]);
        d.extend(inner);
        frame(0x0800, &d)
    }
    fn tcp(from: u16, to: u16, flags: u8, body: &[u8]) -> Vec<u8> {
        let mut d = from.to_be_bytes().to_vec();
        d.extend(to.to_be_bytes());
        d.extend([0, 0, 0, 9, 0, 0, 0, 3, 0x50, flags, 1, 0, 0, 0, 0, 0]);
        d.extend(body);
        d
    }
    fn dns(name: &[&str]) -> Vec<u8> {
        let mut body = vec![0, 1, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        name.iter().for_each(|p| { body.push(p.len() as u8); body.extend(p.bytes()) });
        body.extend([0, 0, 1, 0, 1]);
        let mut d = vec![0xC0, 0, 0, 53];
        d.extend((8 + body.len() as u16).to_be_bytes());
        d.extend([0, 0]);
        d.extend(body);
        d
    }
    fn own() -> HashSet<IpAddr> {
        ["192.168.1.20".parse().unwrap()].into()
    }
    fn read(d: &[u8], contents: bool) -> Packet {
        packet(Link::Ethernet, d.to_vec(), d.len() as u32, contents, &own())
    }

    #[test]
    fn a_tcp_packet_is_taken_apart() {
        let p = read(&ipv4(6, &tcp(50000, 443, 0x18, b"secret")), false);
        assert_eq!((p.head.protocol, p.service, p.out), ("TCP", Some("HTTPS"), true));
        assert_eq!((p.head.from_port, p.head.to_port), (Some(50000), Some(443)));
        assert_eq!(p.info, "ACK PSH, 6 bytes");
        let names: Vec<_> = layers(&p).into_iter().map(|l| l.name).collect();
        assert_eq!(names, ["Ethernet", "IPv4", "TCP"]);
    }

    #[test]
    fn contents_are_dropped_unless_asked_for() {
        let d = ipv4(6, &tcp(50000, 80, 0x18, b"password=1"));
        assert!(!String::from_utf8_lossy(&read(&d, false).data).contains("password"));
        assert_eq!(read(&d, false).data.len(), 54);
        assert!(String::from_utf8_lossy(&read(&d, true).data).contains("password"));
        let d = ipv4(17, &dns(&["example", "com"]));
        assert_eq!(read(&d, false).info, "29 bytes");
        assert_eq!(read(&d, true).info, "Asks for example.com");
    }

    #[test]
    fn names_are_read_from_the_start_of_an_encrypted_connection() {
        let mut body = vec![22, 3, 1, 0, 0, 1, 0, 0, 0, 3, 3];
        body.extend([0; 32]);
        body.extend([0, 0, 2, 0x13, 1, 1, 0, 0, 14, 0, 0, 0, 10, 0, 8, 0, 0, 5]);
        body.extend(b"a.com");
        assert_eq!(greeted(&body).as_deref(), Some("a.com"));
        (0..body.len()).for_each(|n| drop(greeted(&body[..n])));
        assert_eq!(read(&ipv4(6, &tcp(50000, 443, 0x18, &body)), true).info, "Hello to a.com");
    }

    #[test]
    fn other_kinds_and_wifi_are_read() {
        let arp = frame(0x0806, &[0, 1, 8, 0, 6, 4, 0, 1, 2, 0, 0, 0, 0, 2, 192, 168, 1, 20, 0, 0, 0, 0, 0, 0, 192, 168, 1, 1]);
        let p = read(&arp, false);
        assert_eq!((p.head.protocol, p.head.to), ("ARP", Some("192.168.1.1".parse().unwrap())));
        assert_eq!(p.data.len(), arp.len());
        let plain = ipv4(1, &[8, 0, 0, 0, 0, 1, 0, 1]);
        assert_eq!(read(&plain, false).info, "Ping");
        let mut wifi = vec![0x88, 1];
        wifi.extend([0; 24]);
        wifi.extend([0xAA, 0xAA, 3, 0, 0, 0]);
        wifi.extend(&plain[12..]);
        let p = packet(Link::Wifi, wifi.clone(), wifi.len() as u32, false, &own());
        assert_eq!((p.head.protocol, p.out), ("ICMP", true));
        let mut six = vec![0x60, 0, 0, 0, 0, 16, 0, 64];
        six.extend([0; 32]);
        six.extend([17, 0, 0, 0, 0, 0, 0, 0, 0x14, 0xE9, 0x14, 0xE9, 0, 8, 0, 0]);
        let p = packet(Link::Ip, six, 56, false, &own());
        assert_eq!((p.head.protocol, p.service, p.head.to_port), ("UDP", Some("mDNS"), Some(5353)));
    }

    #[test]
    fn broken_packets_do_no_harm() {
        for d in [ipv4(6, &tcp(1, 2, 0xFF, b"abc")), ipv4(17, &dns(&["a", "b"])), frame(0x8100, &[0, 1, 0x81, 0]), vec![0xFF; 90]] {
            for n in 0..d.len() {
                for link in [Link::Ethernet, Link::Wifi, Link::Ip] {
                    for contents in [true, false] {
                        layers(&packet(link, d[..n].to_vec(), n as u32, contents, &own()));
                    }
                }
            }
        }
    }

    #[test]
    fn filters_find_what_they_say() {
        let mut p = read(&ipv4(6, &tcp(50000, 443, 2, b"")), false);
        p.app = Some("My chrome.exe".into());
        let yes = |t: &str| fits(&p, &filter(t).unwrap());
        for t in ["", "tcp", "https out", "port:443", "port:80,443", "ip:1.2.3.4", "ip:192.168.", "app:chrome tcp !udp", "app:my_chrome", "size>50", "size<55", "syn", "CHROME", "!app:discord", "1.2.3"] {
            assert!(yes(t), "{t}");
        }
        for t in ["udp", "in", "port:44", "ip:1.2.3", "!tcp", "size>54", "tcp udp", "host:a"] {
            assert!(!yes(t), "{t}");
        }
        for t in ["port:x", "port:", "colour:red", "size>big", "!"] {
            assert!(filter(t).is_err(), "{t}");
        }
        // An address isn't mistaken for a key.
        assert_eq!(filter("fe80::1").unwrap(), [(true, Test::Text("fe80::1".into()))]);
    }

    #[test]
    fn only_the_newest_are_kept_and_repeats_are_left_out() {
        let mut k = Kept::default();
        assert!(k.new_to_us((1, 0)) && !k.new_to_us((1, 0)) && k.new_to_us((1, 1)));
        let p = read(&ipv4(1, &[8; 8]), false);
        (0..MOST + 5).for_each(|_| k.add(p.clone()));
        assert_eq!((k.packets.len(), k.packets[0].n, k.seen), (MOST, 6, MOST as u64 + 5));
        assert_eq!(k.bytes, k.packets.iter().map(|p| p.data.len()).sum::<usize>());
    }

    #[test]
    fn saved_files_are_made_of_whole_blocks() {
        let p = read(&ipv4(6, &tcp(1, 2, 2, b"abc")), true);
        let f = pcapng(&[&p, &p]);
        let (mut at, mut kinds) = (0, vec![]);
        while at < f.len() {
            let part = |i: usize| u32::from_le_bytes(f[at + i..at + i + 4].try_into().unwrap());
            let long = part(4) as usize;
            assert!(long.is_multiple_of(4) && part(long - 4) as usize == long);
            kinds.push(part(0));
            at += long;
        }
        assert_eq!(kinds, [0x0A0D_0D0A, 1, 1, 1, 6, 6]);
    }

    /// Needs administrator rights. Saves nothing and prints no addresses.
    #[test]
    #[ignore = "reads headers of this PC's real packets for six seconds"]
    fn real_packets() {
        let (net, c) = (Net::untraced(), Capture::default());
        let started = c.start(false);
        let mut say = format!("start: {started:?}\n");
        for _ in 0..6 {
            thread::sleep(Duration::from_secs(1));
            c.view(&net, "");
        }
        let v = c.view(&net, "");
        say += &format!("running {} problem {:?} seen {} kept {} pace {:?}\n", v.running, v.problem, v.seen, v.kept, v.pace);
        v.kinds.iter().for_each(|k| say += &format!("{} {} {}\n", k.name, k.count, k.bytes));
        let k = lock(&c.kept);
        say += &format!("with app {}, out {}, longest {}\n", k.packets.iter().filter(|p| p.app.is_some()).count(), k.packets.iter().filter(|p| p.out).count(), k.packets.iter().map(|p| p.data.len()).max().unwrap_or(0));
        say += &format!("clock off by {} ms\n", chrono::Utc::now().timestamp_millis() - k.packets.back().map_or(0, |p| p.at / 1000));
        drop(k);
        c.stop();
        let seen = lock(&c.kept).seen;
        thread::sleep(Duration::from_secs(1));
        say += &format!("after stop: {} more\n", lock(&c.kept).seen - seen);
        std::fs::write(std::env::var("SAY").unwrap(), say).unwrap();
        assert!(!std::path::Path::new("PktMon.etl").exists(), "no packets may land on the drive");
    }

    #[test]
    fn only_the_old_log_goes() {
        let dir = std::env::temp_dir().join(format!("old-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["PktMon.etl", "kept.etl"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        remove_old_log(&dir);
        remove_old_log(&dir);
        assert_eq!((dir.join("PktMon.etl").exists(), dir.join("kept.etl").exists()), (false, true));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
