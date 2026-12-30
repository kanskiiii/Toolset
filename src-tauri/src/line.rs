//! Finds out where a slow or broken connection breaks: at home, at the provider, or at the name server. Runs only when asked.
use crate::devices::networks;
use serde::Serialize;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho};

const PINGS: usize = 25;

#[derive(Clone, Debug, Serialize)]
pub struct Stop {
    pub name: &'static str,
    pub address: Option<String>,
    /// Milliseconds of each try. None when nothing came back.
    pub tries: Vec<Option<f64>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Test {
    pub stops: Vec<Stop>,
    pub good: bool,
    pub title: &'static str,
    pub detail: &'static str,
}

/// Asks one address if it is there. Windows measures whole milliseconds, so the time is taken here.
pub fn ping(to: Ipv4Addr, patience: u32) -> Option<f64> {
    reply(to, patience).map(|r| r.0)
}

/// How long the answer took, and how many steps it had left.
pub fn reply(to: Ipv4Addr, patience: u32) -> Option<(f64, u8)> {
    unsafe {
        let line = IcmpCreateFile().ok()?;
        let hello = [0u8; 32];
        // Room for the answer, what was sent, and an error message.
        let mut answer = [0u64; 32];
        let begun = Instant::now();
        let n = IcmpSendEcho(line, u32::from_ne_bytes(to.octets()), hello.as_ptr() as *const c_void, hello.len() as u16, None, answer.as_mut_ptr().cast(), size_of_val(&answer) as u32, patience);
        let took = begun.elapsed().as_secs_f64() * 1000.0;
        let back = *answer.as_ptr().cast::<ICMP_ECHO_REPLY>();
        let _ = IcmpCloseHandle(line);
        (n > 0 && back.Status == 0).then_some((took, back.Options.Ttl))
    }
}

fn pings(to: Ipv4Addr) -> Vec<Option<f64>> {
    (0..PINGS)
        .map(|_| {
            let begun = Instant::now();
            let took = ping(to, 900);
            thread::sleep(Duration::from_millis(160).saturating_sub(begun.elapsed()));
            took
        })
        .collect()
}

fn names() -> Vec<Option<f64>> {
    ["www.microsoft.com", "www.wikipedia.org", "github.com", "www.cloudflare.com", "store.steampowered.com"]
        .iter()
        .map(|name| {
            let begun = Instant::now();
            (*name, 443).to_socket_addrs().ok().filter(|a| a.len() > 0).map(|_| begun.elapsed().as_secs_f64() * 1000.0)
        })
        .collect()
}

pub fn test() -> Test {
    let router = networks().iter().flat_map(|n| n.gateways.clone().unwrap_or_default()).find_map(|g| match g.parse() {
        Ok(IpAddr::V4(v4)) => Some(v4),
        _ => None,
    });
    let stops = thread::scope(|s| {
        let home = s.spawn(|| router.map(pings).unwrap_or_default());
        let (first, second, names) = (s.spawn(|| pings(Ipv4Addr::new(1, 1, 1, 1))), s.spawn(|| pings(Ipv4Addr::new(8, 8, 8, 8))), s.spawn(names));
        let stop = |name, address, tries: thread::ScopedJoinHandle<Vec<Option<f64>>>| Stop { name, address, tries: tries.join().unwrap_or_default() };
        vec![
            stop("Your router", router.map(|r| r.to_string()), home),
            stop("Cloudflare", Some("1.1.1.1".into()), first),
            stop("Google", Some("8.8.8.8".into()), second),
            stop("Finding names (DNS)", None, names),
        ]
    });
    let (good, title, detail) = judge(&stops.iter().map(|s| s.tries.as_slice()).collect::<Vec<_>>());
    Test { stops, good, title, detail }
}

/// The share that was lost, the middle time, and how far the tries were apart from one to the next.
fn sum(tries: &[Option<f64>]) -> (f64, f64, f64) {
    let mut times: Vec<f64> = tries.iter().flatten().copied().collect();
    if times.is_empty() {
        return (1.0, 0.0, 0.0);
    }
    let uneven = times.windows(2).map(|w| (w[0] - w[1]).abs()).sum::<f64>() / (times.len() - 1).max(1) as f64;
    times.sort_by(f64::total_cmp);
    (1.0 - times.len() as f64 / tries.len() as f64, times[times.len() / 2], uneven)
}

fn judge(all: &[&[Option<f64>]]) -> (bool, &'static str, &'static str) {
    let [home, first, second, names] = [0, 1, 2, 3].map(|i| sum(all.get(i).copied().unwrap_or_default()));
    // Some answer only one of the two, so the better one counts.
    let out = if first.0 < second.0 || (first.0 == second.0 && first.2 <= second.2) { first } else { second };
    let silent = home.0 == 1.0;
    if out.0 == 1.0 && names.0 == 1.0 {
        return if silent {
            (false, "This PC isn't connected", "Not even your router answered. Check the cable or the Wi-Fi.")
        } else {
            (false, "Your router works, but the internet doesn't", "Restart the router. If that doesn't help, it is your provider's turn.")
        };
    }
    if names.0 > 0.3 {
        return (false, "Names of websites can't be found", "The connection works, but the name server doesn't. Restart the router, or set 1.1.1.1 as the DNS server in Windows' network settings.");
    }
    if !silent && (home.0 > 0.03 || home.1 > 15.0 || home.2 > 12.0) {
        return (false, "The trouble is between this PC and your router", "On Wi-Fi, move closer or use the 5 GHz network. On a cable, try another one.");
    }
    if out.0 > 0.03 && out.0 < 1.0 {
        return (false, "Something gets lost after your router", "Your home network is fine. If this stays for hours, tell your provider that packets are lost.");
    }
    if out.0 < 1.0 && (out.1 > 80.0 || out.2 > 20.0) {
        return (false, "The way to the internet is slow or uneven", "Your home network is fine. A running download can cause this. Pause it and test again.");
    }
    if names.1 > 150.0 {
        return (false, "Finding websites takes long", "Pages start loading late because of a slow name server. 1.1.1.1 or 8.8.8.8 as the DNS server is often faster.");
    }
    (true, "Your connection is steady", "Your router, the internet and the name server all answer quickly.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_the_place_that_breaks() {
        let fine = [Some(10.0); 25];
        let (near, gone, mut holes) = ([Some(0.5); 25], [None; 25], fine);
        (holes[3], holes[9]) = (None, None);
        let says = |home: &[Option<f64>], out: &[Option<f64>], names: &[Option<f64>]| judge(&[home, out, out, names]).1;
        assert!(judge(&[&near, &fine, &fine, &fine]).0);
        assert!(judge(&[&gone, &fine, &gone, &fine]).0, "a router may keep quiet, and so may one of the others");
        assert!(judge(&[&near, &gone, &gone, &fine]).0, "some networks block all pings");
        assert!(says(&gone, &gone, &gone).contains("isn't connected"));
        assert!(says(&near, &gone, &gone).contains("internet doesn't"));
        assert!(says(&holes, &holes, &fine).contains("between this PC"));
        assert!(says(&near, &holes, &fine).contains("after your router"));
        assert!(says(&near, &fine, &gone).contains("can't be found"));
        assert!(says(&near, &[Some(200.0); 25], &fine).contains("slow or uneven"));
        assert_eq!(sum(&[Some(1.0), Some(3.0), None, Some(2.0)]), (0.25, 2.0, 1.5));
    }

    #[test]
    #[ignore = "sends pings to the router, Cloudflare and Google"]
    fn this_line() {
        let t = test();
        t.stops.iter().for_each(|s| println!("{} {:?}", s.name, sum(&s.tries)));
        println!("{} {}", t.title, t.detail);
    }
}
