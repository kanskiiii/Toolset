//! Finds which doors the devices at home leave open, and what answers behind them. Only when the user asks, and only on
//! the user's own home network.
use crate::capture::service;
use crate::devices::{Network, networks, parallel};
use crate::line::reply;
use crate::lock;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// The ones home devices really use.
const COMMON: [u16; 105] = [
    21, 22, 23, 25, 53, 80, 81, 88, 110, 111, 113, 135, 139, 143, 179, 389, 443, 444, 445, 465, 515, 548, 554, 587, 631, 636, 873, 902, 990, 993, 995, 1080, 1194, 1400, 1433, 1521, 1723, 1883, 1900,
    2000, 2049, 2082, 2083, 2222, 2375, 3000, 3001, 3074, 3128, 3260, 3306, 3389, 3689, 4443, 4567, 5000, 5001, 5060, 5061, 5222, 5353, 5357, 5432, 5555, 5601, 5800, 5900, 5901, 5985, 6379, 6466, 6467, 7000, 7001, 7070, 7680, 8000,
    8001, 8002, 8006, 8008, 8009, 8060, 8080, 8081, 8083, 8088, 8096, 8123, 8200, 8291, 8443, 8554, 8834, 8883, 8888, 9000, 9090, 9100, 9443, 10000, 27017, 32400, 49152, 62078,
];
/// Only these are asked for a web page. A printer would print the question.
const WEB: [u16; 27] = [80, 81, 88, 3000, 3001, 5000, 5357, 5985, 7000, 7001, 8000, 8001, 8006, 8008, 8060, 8080, 8081, 8083, 8088, 8096, 8123, 8200, 8888, 9000, 9090, 10000, 32400];

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Common,
    First1024,
    All,
}

impl Reach {
    fn ports(self) -> Vec<u16> {
        match self {
            Reach::Common => COMMON.to_vec(),
            Reach::First1024 => (1..=1024).chain(COMMON.into_iter().filter(|p| *p > 1024)).collect(),
            Reach::All => (1..=65535).collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Open {
    port: u16,
    service: Option<&'static str>,
    /// What the program there says about itself.
    says: Option<String>,
    /// Why this one deserves a look.
    note: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Host {
    address: Ipv4Addr,
    ms: Option<f64>,
    /// A guess from how the device answers a ping.
    guess: Option<&'static str>,
    open: Vec<Open>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct View {
    running: bool,
    stopped: bool,
    done: usize,
    total: usize,
    hosts: Vec<Host>,
}

#[derive(Default)]
struct Scan {
    stop: AtomicBool,
    running: AtomicBool,
    done: AtomicUsize,
    total: usize,
    hosts: Mutex<Vec<Host>>,
}

#[derive(Default)]
pub struct Scanner(Mutex<Arc<Scan>>);

fn note(port: u16) -> Option<&'static str> {
    Some(match port {
        21 | 23 => "Sends passwords unencrypted. Turn it off if you don't use it.",
        445 | 139 => "Shares files with your home network. Fine if you share folders on purpose.",
        3389 | 5900 | 5901 | 5800 => "Lets someone control the screen from another device. Fine if you turned it on.",
        2375 | 5555 => "Gives full control, often without a password. Turn it off if you don't need it.",
        1883 | 6379 | 27017 => "Often has no password. Check its settings.",
        _ => return None,
    })
}

/// Devices send answers with a number that goes down by one at each step. At home it arrives as it was sent.
fn guess(ttl: u8) -> Option<&'static str> {
    match ttl {
        64 => Some("Probably Linux, Android or Apple"),
        128 => Some("Probably Windows"),
        255 => Some("Probably a router or a small device"),
        _ => None,
    }
}

/// Whether this address belongs to the user's own network.
fn ours(networks: &[Network], ip: Ipv4Addr) -> bool {
    networks.iter().filter_map(Network::home).any(|(own, mask)| ip.is_private() && u32::from(own) & u32::from(mask) == u32::from(ip) & u32::from(mask))
}

/// The first line that can be read, or which web server it is.
fn words(answer: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(answer);
    let line = if text.starts_with("HTTP/") {
        text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("server")).map(|(_, v)| v.trim().to_string())).unwrap_or_else(|| "A web page".into())
    } else {
        text.lines().next()?.to_string()
    };
    // Something that isn't text says nothing to a person.
    let clean: String = line.chars().filter(|c| !c.is_control() && *c != '\u{FFFD}').take(90).collect();
    let clean = clean.trim();
    (clean.len() >= 3 && clean.len() * 2 > line.len()).then(|| clean.to_string())
}

fn listen(mut line: TcpStream, port: u16) -> Option<String> {
    let mut answer = [0u8; 1024];
    line.set_read_timeout(Some(Duration::from_millis(700))).ok()?;
    if WEB.contains(&port) {
        line.set_write_timeout(Some(Duration::from_millis(700))).ok()?;
        line.write_all(b"HEAD / HTTP/1.0\r\n\r\n").ok()?;
    }
    let n = line.read(&mut answer).ok()?;
    words(&answer[..n])
}

fn look(scan: &Scan, address: Ipv4Addr, port: u16) {
    if scan.stop.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(line) = TcpStream::connect_timeout(&SocketAddr::from((address, port)), Duration::from_millis(450)) {
        let found = Open { port, service: service(port, false), says: listen(line, port), note: note(port) };
        if let Some(h) = lock(&scan.hosts).iter_mut().find(|h| h.address == address) {
            h.open.push(found);
            h.open.sort_by_key(|o| o.port);
        }
    }
    scan.done.fetch_add(1, Ordering::Relaxed);
}

impl Scanner {
    pub fn start(&self, addresses: Vec<Ipv4Addr>, reach: Reach) -> Result<(), String> {
        let networks = networks();
        if addresses.is_empty() || !addresses.iter().all(|&a| ours(&networks, a)) {
            return Err("Only devices on your own home network can be checked".into());
        }
        if reach == Reach::All && addresses.len() > 1 {
            return Err("All ports can be checked on one device at a time".into());
        }
        let mut now = lock(&self.0);
        if now.running.load(Ordering::Relaxed) {
            return Err("A check is already running".into());
        }
        let ports = reach.ports();
        // One port of every device after another, so no device gets everything at once.
        let doors: Vec<(Ipv4Addr, u16)> = ports.iter().flat_map(|&p| addresses.iter().map(move |&a| (a, p))).collect();
        let hosts = addresses.iter().map(|&address| Host { address, ms: None, guess: None, open: vec![] }).collect();
        let scan = Arc::new(Scan { running: true.into(), total: doors.len(), hosts: Mutex::new(hosts), ..Default::default() });
        *now = scan.clone();
        thread::spawn(move || {
            for (address, (ms, ttl)) in parallel(&addresses, 32, |&a| reply(a, 700)) {
                if let Some(h) = lock(&scan.hosts).iter_mut().find(|h| h.address == address) {
                    (h.ms, h.guess) = (Some(ms), guess(ttl));
                }
            }
            parallel(&doors, 192, |&(a, p)| -> Option<()> {
                look(&scan, a, p);
                None
            });
            scan.running.store(false, Ordering::Relaxed);
        });
        Ok(())
    }

    pub fn stop(&self) {
        lock(&self.0).stop.store(true, Ordering::Relaxed);
    }

    pub fn view(&self) -> View {
        let s = lock(&self.0).clone();
        let hosts = lock(&s.hosts).clone();
        View { running: s.running.load(Ordering::Relaxed), stopped: s.stop.load(Ordering::Relaxed), done: s.done.load(Ordering::Relaxed), total: s.total, hosts }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn only_the_own_network_is_checked() {
        let net = |ip: &str, gateway: Option<&str>| Network { adapter: "x".into(), mac: None, addresses: Some(vec![ip.into()]), masks: Some(vec!["255.255.255.0".into()]), gateways: gateway.map(|g| vec![g.into()]), dns: None };
        let home = [net("192.168.1.20", Some("192.168.1.1")), net("10.9.9.9", None)];
        let is = |ip: &str| ours(&home, ip.parse().unwrap());
        assert!(is("192.168.1.1") && is("192.168.1.20"));
        assert!(!is("192.168.2.1") && !is("8.8.8.8") && !is("10.9.9.1"));
        assert!(!ours(&[net("81.2.69.160", Some("81.2.69.1"))], "81.2.69.161".parse().unwrap()));
        assert!(Scanner::default().start(vec!["8.8.8.8".parse().unwrap()], Reach::Common).is_err());
    }

    #[test]
    fn answers_become_words() {
        assert_eq!(words(b"SSH-2.0-OpenSSH_9.6\r\n").as_deref(), Some("SSH-2.0-OpenSSH_9.6"));
        assert_eq!(words(b"HTTP/1.0 200 OK\r\nserver: nginx\r\n\r\n").as_deref(), Some("nginx"));
        assert_eq!(words(b"HTTP/1.0 200 OK\r\n\r\n").as_deref(), Some("A web page"));
        assert_eq!(words(&[0xFF, 0xFD, 1, 0xFF, 0xFB, 3]), None);
        assert_eq!(words(b""), None);
    }

    #[test]
    fn an_open_door_is_found_and_a_closed_one_is_not() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        thread::spawn(move || door.accept().unwrap().0.write_all(b"220 hello there\r\n"));
        let home = Ipv4Addr::LOCALHOST;
        let scan = Scan { total: 2, hosts: Mutex::new(vec![Host { address: home, ms: None, guess: None, open: vec![] }]), ..Default::default() };
        look(&scan, home, port);
        look(&scan, home, 1);
        let hosts = lock(&scan.hosts);
        assert_eq!((hosts[0].open.len(), hosts[0].open[0].port, hosts[0].open[0].says.as_deref()), (1, port, Some("220 hello there")));
        assert_eq!(scan.done.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn lists_have_no_repeats_and_printers_are_never_asked() {
        for r in [Reach::Common, Reach::First1024, Reach::All] {
            let (all, mut one) = (r.ports(), r.ports());
            one.sort();
            one.dedup();
            assert_eq!(all.len(), one.len());
        }
        assert!(!WEB.contains(&9100) && !WEB.contains(&515) && !WEB.contains(&631));
    }

    /// Checks this PC's own address only.
    #[test]
    #[ignore = "looks at this PC's own open ports"]
    fn this_pc() {
        let own = networks().iter().find_map(Network::home).unwrap().0;
        let s = Scanner::default();
        let begun = std::time::Instant::now();
        s.start(vec![own], Reach::First1024).unwrap();
        while s.view().running {
            thread::sleep(Duration::from_millis(100));
        }
        let v = s.view();
        println!("{} of {} in {:?}, ping {:?}, {:?}", v.done, v.total, begun.elapsed(), v.hosts[0].ms, v.hosts[0].guess);
        v.hosts[0].open.iter().for_each(|o| println!("{} {:?} {:?}", o.port, o.service, o.says));
    }
}
