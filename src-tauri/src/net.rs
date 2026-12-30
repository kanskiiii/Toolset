//! Traffic: whole-PC totals from the network adapters, connections from Windows' own tables, and data per
//! app from Windows event tracing. Tracing gives sizes and addresses only, never contents.
use ferrisetw::{
    EventRecord,
    parser::Parser,
    provider::Provider,
    schema_locator::SchemaLocator,
    trace::{UserTrace, stop_trace_by_name},
};
use crate::geo::is_public;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use sysinfo::Networks;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetExtendedTcpTable, GetIfTable2, MIB_IF_TABLE2, MIB_TCP6ROW_OWNER_MODULE, MIB_TCPROW_OWNER_MODULE,
    TCP_TABLE_OWNER_MODULE_ALL,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

const SESSION: &str = "KanskiToolsetNetwork";
/// Microsoft-Windows-Kernel-Network
const PROVIDER: u128 = 0x7dd42a49_5329_4832_8dfd_43d979153a88;
/// A UDP exchange has no end, so it counts as active for this long after its last packet.
const UDP_ACTIVE_MS: i64 = 60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Bytes {
    pub down: u64,
    pub up: u64,
}

impl Bytes {
    pub fn add(&mut self, o: Bytes) {
        self.down += o.down;
        self.up += o.up;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Flow {
    pid: u32,
    tcp: bool,
    local_port: u16,
    remote: SocketAddr,
}

struct Seen {
    bytes: Bytes,
    first: i64,
    last: i64,
    kind: Kind,
}

/// UDP has no connections, so it has no direction either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Out,
    In,
    Udp,
}

impl Kind {
    pub fn text(self) -> &'static str {
        match self {
            Kind::Out => "out",
            Kind::In => "in",
            Kind::Udp => "udp",
        }
    }

    /// A program that waits for others on this port was called; otherwise it made the call.
    fn of(tcp: bool, local_port: u16, listening: &HashSet<u16>) -> Self {
        match (tcp, listening.contains(&local_port)) {
            (false, _) => Kind::Udp,
            (true, true) => Kind::In,
            (true, false) => Kind::Out,
        }
    }
}

#[derive(Default)]
struct Counters {
    flows: HashMap<Flow, Seen>,
    /// Since the last tick, with how many connections began.
    fresh: HashMap<(u32, Kind, IpAddr), (Bytes, u32)>,
    own: HashSet<IpAddr>,
    listening: HashSet<u16>,
}

impl Counters {
    fn record(&mut self, e: Event, now: i64) {
        let Some((local_port, remote)) = e.sides(&self.own) else { return };
        let bytes = if e.sent { Bytes { down: 0, up: e.size } } else { Bytes { down: e.size, up: 0 } };
        let flow = Flow { pid: e.pid, tcp: e.tcp, local_port, remote };
        let begins = e.opened || !self.flows.contains_key(&flow);
        if begins {
            let kind = match (e.opened, e.sent) {
                (true, true) => Kind::Out,
                (true, false) => Kind::In,
                // It was open before the app was.
                _ => Kind::of(e.tcp, local_port, &self.listening),
            };
            self.flows.insert(flow, Seen { bytes: Bytes::default(), first: now, last: now, kind });
        }
        let Some(seen) = self.flows.get_mut(&flow) else { return };
        seen.bytes.add(bytes);
        seen.last = now;
        let fresh = self.fresh.entry((e.pid, seen.kind, remote.ip())).or_default();
        fresh.0.add(bytes);
        fresh.1 += begins as u32;
    }
}

struct Event {
    pid: u32,
    size: u64,
    tcp: bool,
    sent: bool,
    /// A new TCP connection: made by this PC when `sent`, accepted from outside when not.
    opened: bool,
    source: SocketAddr,
    destination: SocketAddr,
}

impl Event {
    /// Which end is this PC's? Returns its port and the other end, or nothing for traffic that never leaves the PC.
    fn sides(&self, own: &HashSet<IpAddr>) -> Option<(u16, SocketAddr)> {
        let ours = |a: &SocketAddr| a.ip().is_loopback() || a.ip().is_unspecified() || own.contains(&a.ip());
        let (local, remote) = match (ours(&self.source), ours(&self.destination)) {
            (true, true) => return None,
            (true, false) => (self.source, self.destination),
            (false, true) => (self.destination, self.source),
            // Multicast: neither end is this PC's own address.
            (false, false) if self.sent => (self.source, self.destination),
            (false, false) => (self.destination, self.source),
        };
        Some((local.port(), remote))
    }
}

fn parse(record: &EventRecord, locator: &SchemaLocator) -> Option<Event> {
    let (tcp, sent, opened) = match record.event_id() {
        10 | 26 => (true, true, false),
        11 | 27 => (true, false, false),
        12 | 28 => (true, true, true),
        15 | 31 => (true, false, true),
        42 | 58 => (false, true, false),
        43 | 59 => (false, false, false),
        _ => return None,
    };
    let schema = locator.event_schema(record).ok()?;
    let p = Parser::create(record, &schema);
    let end = |ip: &str, port: &str| {
        Some(SocketAddr::new(p.try_parse::<IpAddr>(ip).ok()?, u16::from_be(p.try_parse(port).ok()?)))
    };
    Some(Event {
        pid: p.try_parse("PID").ok()?,
        size: if opened { 0 } else { p.try_parse::<u32>("size").ok()? as u64 },
        tcp,
        sent,
        opened,
        source: end("saddr", "sport")?,
        destination: end("daddr", "dport")?,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct Connection {
    pub pid: u32,
    pub protocol: &'static str,
    pub kind: Kind,
    pub local_port: u16,
    pub remote: IpAddr,
    pub remote_port: u16,
    pub state: &'static str,
    /// Milliseconds since 1970, when known.
    pub started: Option<i64>,
    pub bytes: Option<Bytes>,
}

#[derive(Clone, Debug, Default)]
struct AppTraffic {
    name: String,
    path: Option<String>,
    rate: Bytes,
    total: Bytes,
}

#[derive(Clone, Debug, Serialize)]
pub struct AppRow {
    pub name: String,
    pub path: Option<String>,
    pub down_bps: Option<u64>,
    pub up_bps: Option<u64>,
    pub total: Option<Bytes>,
    pub connections: Vec<Connection>,
}

/// Traffic to save: whole PC, then each app as (key, name, bytes).
#[derive(Default)]
pub struct Unsaved {
    pub total: Bytes,
    pub apps: HashMap<String, (String, Bytes)>,
    /// Each app's servers on the internet.
    pub places: HashMap<(String, IpAddr, Kind), Visit>,
}

pub struct Visit {
    pub name: String,
    pub host: Option<String>,
    pub bytes: Bytes,
    pub count: u32,
}

#[derive(Default)]
struct State {
    names: HashMap<u32, (String, Option<String>)>,
    apps: HashMap<String, AppTraffic>,
    adapters: Option<Bytes>,
    session: Bytes,
    unsaved: Unsaved,
    /// The names Windows last looked up for these addresses.
    hosts: HashMap<IpAddr, String>,
    ticks: u32,
}

pub struct Net {
    counters: Arc<Mutex<Counters>>,
    state: Mutex<State>,
    _trace: Option<UserTrace>,
    /// Why data per app is missing, if it is.
    pub problem: Option<String>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Net {
    pub fn start() -> Self {
        let counters = Arc::new(Mutex::new(Counters { own: own_addresses(), listening: listening(&tcp_connections()), ..Default::default() }));
        let sink = counters.clone();
        let provider = Provider::by_guid(PROVIDER)
            .add_callback(move |r: &EventRecord, l: &SchemaLocator| {
                if let Some(e) = parse(r, l) {
                    lock(&sink).record(e, now_ms());
                }
            })
            .build();
        // Windows keeps a trace running if the app was ever killed, which would block a new one.
        let _ = stop_trace_by_name(SESSION);
        let (trace, problem) = match UserTrace::new().named(SESSION.into()).enable(provider).start_and_process() {
            Ok(t) => (Some(t), None),
            Err(_) => (None, Some("Data per app needs Ultimate Toolset to run as administrator".to_string())),
        };
        Self { counters, state: Mutex::default(), _trace: trace, problem }
    }

    /// The real one would take the measuring away from the user's own running app.
    #[cfg(test)]
    pub fn untraced() -> Self {
        Self { counters: Arc::default(), state: Mutex::default(), _trace: None, problem: Some(String::new()) }
    }

    /// Call once per sample. Returns the whole PC's bytes since the last call; none on the first.
    pub fn tick(&self, secs: f64) -> Option<Bytes> {
        let mut s = lock(&self.state);
        let fresh = {
            let mut c = lock(&self.counters);
            s.ticks += 1;
            if s.ticks.is_multiple_of(30) {
                c.own = own_addresses();
                let rows = tcp_connections();
                c.listening = listening(&rows);
                let open: HashSet<Flow> = rows.iter().map(|r| r.flow).collect();
                let now = now_ms();
                c.flows.retain(|f, seen| now - seen.last < UDP_ACTIVE_MS || open.contains(f));
            }
            std::mem::take(&mut c.fresh)
        };
        for a in s.apps.values_mut() {
            a.rate = Bytes::default();
        }
        let mut owners: HashMap<u32, (String, Option<String>)> = HashMap::new();
        for ((pid, kind, ip), (bytes, count)) in fresh {
            let (name, path) = owners.entry(pid).or_insert_with(|| s.identify(pid)).clone();
            let key = path.clone().unwrap_or_else(|| name.clone());
            let app = s.apps.entry(key.clone()).or_default();
            app.total.add(bytes);
            app.rate.add(Bytes { down: (bytes.down as f64 / secs) as u64, up: (bytes.up as f64 / secs) as u64 });
            app.name.clone_from(&name);
            app.path = path;
            if is_public(ip) {
                let host = s.hosts.get(&ip).cloned();
                let new = Visit { name: name.clone(), host: None, bytes: Bytes::default(), count: 0 };
                let visit = s.unsaved.places.entry((key.clone(), ip, kind)).or_insert(new);
                visit.host = host.or(visit.host.take());
                visit.bytes.add(bytes);
                visit.count += count;
            }
            s.unsaved.apps.entry(key).or_insert((name, Bytes::default())).1.add(bytes);
        }
        let current = adapter_totals()?;
        let last = s.adapters.replace(current)?;
        // An adapter that is reset or unplugged starts again from zero.
        let delta = Bytes { down: current.down.saturating_sub(last.down), up: current.up.saturating_sub(last.up) };
        s.session.add(delta);
        s.unsaved.total.add(delta);
        Some(delta)
    }

    pub fn session(&self) -> Bytes {
        lock(&self.state).session
    }

    pub fn learn_hosts(&self, names: HashMap<IpAddr, String>) {
        let mut s = lock(&self.state);
        if s.hosts.len() > 20_000 {
            s.hosts.clear();
        }
        s.hosts.extend(names);
    }

    pub fn host(&self, ip: IpAddr) -> Option<String> {
        lock(&self.state).hosts.get(&ip).cloned()
    }

    pub fn take_unsaved(&self) -> Unsaved {
        std::mem::take(&mut lock(&self.state).unsaved)
    }

    pub fn forget(&self) {
        let mut s = lock(&self.state);
        (s.session, s.unsaved) = Default::default();
        s.apps.clear();
        lock(&self.counters).flows.clear();
    }

    /// Every app with an open connection or with traffic since the app started.
    pub fn apps(&self) -> Vec<AppRow> {
        let mut s = lock(&self.state);
        let tracing = self.problem.is_none();
        let mut rows: HashMap<String, AppRow> = s
            .apps
            .iter()
            .map(|(key, a)| {
                let row = AppRow {
                    name: a.name.clone(),
                    path: a.path.clone(),
                    down_bps: Some(a.rate.down),
                    up_bps: Some(a.rate.up),
                    total: Some(a.total),
                    connections: vec![],
                };
                (key.clone(), row)
            })
            .collect();

        let mut connections: Vec<Connection> = vec![];
        {
            let c = lock(&self.counters);
            let now = now_ms();
            let rows = tcp_connections();
            let listening = listening(&rows);
            for r in rows {
                if r.state == "Listening" || r.flow.pid == 0 || r.flow.remote.ip().is_loopback() {
                    continue;
                }
                let seen = c.flows.get(&r.flow);
                let bytes = tracing.then(|| seen.map(|f| f.bytes).unwrap_or_default());
                let kind = seen.map_or_else(|| Kind::of(true, r.flow.local_port, &listening), |f| f.kind);
                connections.push(connection(&r.flow, kind, r.state, r.started, bytes));
            }
            for (f, seen) in c.flows.iter().filter(|(f, seen)| !f.tcp && now - seen.last < UDP_ACTIVE_MS) {
                connections.push(connection(f, Kind::Udp, "Active", Some(seen.first), Some(seen.bytes)));
            }
        }
        for c in connections {
            let (name, path) = s.identify(c.pid);
            let zero = tracing.then_some(0);
            rows.entry(path.clone().unwrap_or_else(|| name.clone()))
                .or_insert_with(|| AppRow {
                    name,
                    path,
                    down_bps: zero,
                    up_bps: zero,
                    total: tracing.then(Bytes::default),
                    connections: vec![],
                })
                .connections
                .push(c);
        }
        rows.into_values().collect()
    }
}

fn connection(f: &Flow, kind: Kind, state: &'static str, started: Option<i64>, bytes: Option<Bytes>) -> Connection {
    Connection {
        pid: f.pid,
        protocol: if f.tcp { "TCP" } else { "UDP" },
        kind,
        local_port: f.local_port,
        remote: f.remote.ip(),
        remote_port: f.remote.port(),
        state,
        started,
        bytes,
    }
}

impl State {
    /// Asked again each time, because Windows reuses process numbers. The memory covers apps that just closed;
    /// the rest are processes Windows will not name.
    fn identify(&mut self, pid: u32) -> (String, Option<String>) {
        if pid == 0 || pid == 4 {
            return ("Windows".into(), None);
        }
        if let Some(path) = process_path(pid) {
            let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
            self.names.insert(pid, (name, Some(path)));
        }
        self.names.get(&pid).cloned().unwrap_or_else(|| ("Unknown app".into(), None))
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_FORMAT(0), PWSTR(buffer.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

pub fn own_addresses() -> HashSet<IpAddr> {
    let Ok(networks) = Networks::new_with_refreshed_list() else { return HashSet::new() };
    networks.iter().flat_map(|(_, n)| n.ip_networks().iter().map(|i| i.addr)).collect()
}

/// Real adapters only: virtual ones and filter layers repeat the same bytes.
fn adapter_totals() -> Option<Bytes> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).0 != 0 {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let mut sum = Bytes::default();
        for r in rows {
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            let (hardware, filter, connector) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
            if hardware && connector && !filter && r.OperStatus == IfOperStatusUp {
                sum.add(Bytes { down: r.InOctets, up: r.OutOctets });
            }
        }
        FreeMibTable(table as *const _);
        Some(sum)
    }
}

struct TcpRow {
    flow: Flow,
    local: IpAddr,
    state: &'static str,
    started: Option<i64>,
}

fn listening(rows: &[TcpRow]) -> HashSet<u16> {
    rows.iter().filter(|r| r.state == "Listening").map(|r| r.flow.local_port).collect()
}

/// A program that accepts connections from other devices.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Listener {
    pub pid: u32,
    pub port: u16,
}

pub fn open_ports() -> HashSet<Listener> {
    tcp_connections()
        .iter()
        .filter(|r| r.state == "Listening" && !r.local.is_loopback())
        .map(|r| Listener { pid: r.flow.pid, port: r.flow.local_port })
        .collect()
}

fn tcp_connections() -> Vec<TcpRow> {
    let v4 = tcp_table::<MIB_TCPROW_OWNER_MODULE>(2).into_iter().map(|r| {
        let remote = Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes()).into();
        let local = Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes()).into();
        tcp_row(r.dwOwningPid, (local, r.dwLocalPort), (remote, r.dwRemotePort), r.dwState, r.liCreateTimestamp)
    });
    let v6 = tcp_table::<MIB_TCP6ROW_OWNER_MODULE>(23).into_iter().map(|r| {
        let remote = Ipv6Addr::from(r.ucRemoteAddr).into();
        let local = Ipv6Addr::from(r.ucLocalAddr).into();
        tcp_row(r.dwOwningPid, (local, r.dwLocalPort), (remote, r.dwRemotePort), r.dwState, r.liCreateTimestamp)
    });
    v4.chain(v6).collect()
}

fn tcp_row(pid: u32, (local, local_port): (IpAddr, u32), (remote, port): (IpAddr, u32), state: u32, created: i64) -> TcpRow {
    // Ports arrive in network byte order in the low half.
    let port_of = |p: u32| u16::from_be(p as u16);
    TcpRow {
        local,
        flow: Flow { pid, tcp: true, local_port: port_of(local_port), remote: SocketAddr::new(remote, port_of(port)) },
        state: match state {
            2 => "Listening",
            3 | 4 => "Connecting",
            5 => "Established",
            _ => "Closing",
        },
        started: filetime_ms(created),
    }
}

/// Windows counts tenths of microseconds since 1601.
fn filetime_ms(t: i64) -> Option<i64> {
    (t > 0).then(|| t / 10_000 - 11_644_473_600_000)
}

fn tcp_table<T: Copy>(family: u32) -> Vec<T> {
    let mut size = 0u32;
    unsafe { GetExtendedTcpTable(None, &mut size, false, family, TCP_TABLE_OWNER_MODULE_ALL, 0) };
    // The table can grow between the two calls, so leave room and retry.
    for _ in 0..4 {
        size += 4096;
        let mut buffer = vec![0u64; size as usize / 8 + 1];
        let result = unsafe {
            let table = Some(buffer.as_mut_ptr() as *mut _);
            GetExtendedTcpTable(table, &mut size, false, family, TCP_TABLE_OWNER_MODULE_ALL, 0)
        };
        if result == 0 {
            let count = buffer[0] as u32 as usize;
            // Rows start at the first 8-byte boundary after the count, because they hold a 64-bit time.
            let room = (buffer.len() - 1) * 8 / size_of::<T>();
            let first = unsafe { buffer.as_ptr().add(1) } as *const T;
            return (0..count.min(room)).map(|i| unsafe { first.add(i).read_unaligned() }).collect();
        }
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(sent: bool, source: &str, destination: &str) -> Event {
        Event { pid: 7, size: 100, tcp: true, sent, opened: false, source: source.parse().unwrap(), destination: destination.parse().unwrap() }
    }

    fn counters() -> Counters {
        Counters { own: ["192.168.1.20".parse().unwrap()].into(), ..Default::default() }
    }

    #[test]
    fn both_directions_land_on_the_same_connection() {
        let mut c = counters();
        c.record(event(true, "192.168.1.20:5000", "1.2.3.4:443"), 10);
        c.record(event(false, "1.2.3.4:443", "192.168.1.20:5000"), 20);
        // Some Windows versions keep the PC as the source on received data.
        c.record(event(false, "192.168.1.20:5000", "1.2.3.4:443"), 30);
        assert_eq!(c.flows.len(), 1);
        let (flow, seen) = c.flows.iter().next().unwrap();
        assert_eq!((flow.local_port, flow.remote), (5000, "1.2.3.4:443".parse().unwrap()));
        assert_eq!((seen.bytes, seen.first, seen.last), (Bytes { down: 200, up: 100 }, 10, 30));
        assert_eq!(c.fresh[&(7, Kind::Out, "1.2.3.4".parse().unwrap())], (Bytes { down: 200, up: 100 }, 1));
    }

    #[test]
    fn traffic_inside_the_pc_is_not_counted() {
        let mut c = counters();
        c.record(event(true, "127.0.0.1:1", "127.0.0.1:2"), 1);
        c.record(event(true, "192.168.1.20:1", "192.168.1.20:2"), 1);
        assert!(c.flows.is_empty() && c.fresh.is_empty());
    }

    #[test]
    fn received_multicast_belongs_to_its_sender() {
        let mut c = counters();
        c.record(event(false, "192.168.1.9:5353", "224.0.0.251:5353"), 1);
        assert_eq!(c.flows.keys().next().unwrap().remote, "192.168.1.9:5353".parse().unwrap());
    }

    #[test]
    fn windows_times_and_ports_are_converted() {
        assert_eq!(filetime_ms(116_444_736_000_000_000), Some(0));
        assert_eq!(filetime_ms(0), None);
        let any = "1.1.1.1".parse().unwrap();
        assert_eq!(tcp_row(1, (any, 0xBB01), (any, 0x5000), 5, 0).flow.remote.port(), 80);
    }

    #[test]
    fn direction_comes_from_who_called() {
        let mut c = Counters { listening: [443].into(), ..counters() };
        let far: IpAddr = "1.2.3.4".parse().unwrap();
        let opened = |sent, from: &str, to: &str| Event { opened: true, size: 0, ..event(sent, from, to) };
        // Called from outside, even on a port that was not known to be waiting.
        c.record(opened(false, "192.168.1.20:8080", "1.2.3.4:50000"), 1);
        c.record(event(false, "192.168.1.20:8080", "1.2.3.4:50000"), 2);
        // Open before the app was: the waiting port gives it away.
        c.record(event(false, "192.168.1.20:443", "1.2.3.4:50001"), 3);
        c.record(opened(true, "192.168.1.20:6000", "1.2.3.4:443"), 4);
        // The same ports used again are a second connection.
        c.record(opened(true, "192.168.1.20:6000", "1.2.3.4:443"), 5);
        assert_eq!(c.fresh[&(7, Kind::In, far)], (Bytes { down: 200, up: 0 }, 2));
        assert_eq!(c.fresh[&(7, Kind::Out, far)], (Bytes::default(), 2));
        c.record(Event { tcp: false, ..event(false, "192.168.1.20:443", "1.2.3.4:5") }, 6);
        assert_eq!(c.fresh[&(7, Kind::Udp, far)].1, 1);
    }

    #[test]
    #[ignore = "reads this PC's real connections"]
    fn live() {
        let net = Net::start();
        println!("problem: {:?}", net.problem);
        for _ in 0..6 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            println!("whole PC: {:?}", net.tick(1.0));
        }
        let mut rows = net.apps();
        rows.sort_by_key(|r| std::cmp::Reverse(r.total.map(|t| t.down)));
        let apps: Bytes = rows.iter().filter_map(|r| r.total).fold(Bytes::default(), |mut a, b| { a.add(b); a });
        println!("session {:?}, sum of apps {apps:?}", net.session());
        for r in rows.iter().take(12) {
            let (tcp, udp) = r.connections.iter().partition::<Vec<_>, _>(|c| c.protocol == "TCP");
            println!("{} {:?} {} TCP {} UDP, oldest {:?}", r.name, r.total, tcp.len(), udp.len(), r.connections.iter().filter_map(|c| c.started).min());
        }
    }
}
