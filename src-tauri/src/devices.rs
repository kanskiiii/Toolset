//! Devices on the user's own home network. Nothing is sent unless the user asks for a scan.
use crate::inventory;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIpNetTable2, MIB_IPNET_TABLE2, SendARP};
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, GetNameInfoW, IN_ADDR, IN_ADDR_0, SOCKADDR, SOCKADDR_IN, WSADATA, WSAStartup, socklen_t,
};

pub type Mac = [u8; 6];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Network {
    #[serde(rename(deserialize = "Description"))]
    pub adapter: String,
    #[serde(rename(deserialize = "MACAddress"))]
    pub mac: Option<String>,
    #[serde(rename(deserialize = "IPAddress"), default)]
    pub addresses: Option<Vec<String>>,
    #[serde(rename(deserialize = "IPSubnet"), default)]
    pub masks: Option<Vec<String>>,
    #[serde(rename(deserialize = "DefaultIPGateway"), default)]
    pub gateways: Option<Vec<String>>,
    #[serde(rename(deserialize = "DNSServerSearchOrder"), default)]
    pub dns: Option<Vec<String>>,
}

pub fn networks() -> Vec<Network> {
    inventory::query(
        "SELECT Description, MACAddress, IPAddress, IPSubnet, DefaultIPGateway, DNSServerSearchOrder
         FROM Win32_NetworkAdapterConfiguration WHERE IPEnabled = TRUE",
    )
}

impl Network {
    /// This PC's private address and mask, if the adapter leads to a router. Host-only adapters have none.
    pub fn home(&self) -> Option<(Ipv4Addr, Ipv4Addr)> {
        self.gateways.as_ref().filter(|g| !g.is_empty())?;
        self.addresses.iter().flatten().zip(self.masks.iter().flatten()).find_map(|(ip, mask)| {
            let ip: Ipv4Addr = ip.parse().ok()?;
            ip.is_private().then_some((ip, mask.parse().ok()?))
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub mac: Mac,
    pub ips: Vec<IpAddr>,
    pub name: Option<String>,
}

pub fn mac_text(m: &Mac) -> String {
    m.map(|b| format!("{b:02X}")).join(":")
}

/// Who made it, from the public IEEE list. Phones often use a made-up address, which has no maker.
pub fn maker(mac: &str) -> Option<String> {
    let first = u8::from_str_radix(mac.get(..2)?, 16).ok()?;
    if first & 2 != 0 {
        return None;
    }
    oui_data::lookup(mac).map(|d| d.organization().to_string())
}

pub fn is_private_mac(mac: &str) -> bool {
    mac.get(..2).and_then(|h| u8::from_str_radix(h, 16).ok()).is_some_and(|b| b & 2 != 0)
}

/// Addresses to ask. A network of more than 1,022 addresses is cut to the 254 around this PC.
fn hosts(ip: Ipv4Addr, mask: Ipv4Addr) -> Vec<Ipv4Addr> {
    let ip = u32::from(ip);
    let mask = if u32::from(mask) < 0xFFFF_FC00 { 0xFFFF_FF00 } else { u32::from(mask) };
    let (first, last) = (ip & mask, ip | !mask);
    (first.saturating_add(1)..last).filter(|&h| h != ip).map(Ipv4Addr::from).collect()
}

/// What Windows already knows, without sending anything. It remembers devices that have left as "stale", so
/// `reachable_only` leaves those out.
pub fn known(reachable_only: bool) -> Vec<Found> {
    let mut by_mac: HashMap<Mac, Vec<IpAddr>> = HashMap::new();
    let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIpNetTable2(AF_UNSPEC, &mut table).0 != 0 {
            return vec![];
        }
        for r in std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) {
            let mac: Mac = r.PhysicalAddress[..6].try_into().unwrap();
            // 2 probe, 3 delay, 4 stale, 5 reachable. The rest are failed, unfinished or fixed entries.
            let live = if reachable_only { r.State.0 == 5 } else { (2..=5).contains(&r.State.0) };
            if !live || r.PhysicalAddressLength != 6 || mac == [0; 6] || mac[0] & 1 != 0 {
                continue;
            }
            let ip = match r.Address.si_family {
                AF_INET => IpAddr::V4(Ipv4Addr::from(r.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes())),
                AF_INET6 => IpAddr::V6(Ipv6Addr::from(r.Address.Ipv6.sin6_addr.u.Byte)),
                _ => continue,
            };
            by_mac.entry(mac).or_default().push(ip);
        }
        FreeMibTable(table as *const _);
    }
    collect(by_mac)
}

fn collect(by_mac: HashMap<Mac, Vec<IpAddr>>) -> Vec<Found> {
    by_mac
        .into_iter()
        .map(|(mac, mut ips)| {
            ips.sort();
            ips.dedup();
            Found { mac, ips, name: None }
        })
        .collect()
}

/// Asks every address on the home network for its hardware address, then the router for names.
pub fn scan(networks: &[Network]) -> Result<Vec<Found>, String> {
    let targets: Vec<Ipv4Addr> = networks.iter().filter_map(Network::home).flat_map(|(ip, mask)| hosts(ip, mask)).collect();
    if targets.is_empty() {
        return Err("No home network with a router was found".into());
    }
    let mut by_mac: HashMap<Mac, Vec<IpAddr>> = HashMap::new();
    for (ip, mac) in parallel(&targets, 128, |ip| arp(*ip)) {
        by_mac.entry(mac).or_default().push(ip.into());
    }
    if by_mac.is_empty() {
        return Err("Nothing answered, not even the router. Is this PC connected?".into());
    }
    // Windows knows the IPv6 addresses of devices it has talked to.
    for k in known(false) {
        if let Some(ips) = by_mac.get_mut(&k.mac) {
            ips.extend(k.ips);
        }
    }
    let mut found = collect(by_mac);
    unsafe { WSAStartup(0x0202, &mut WSADATA::default()) };
    let v4s: Vec<Ipv4Addr> = found.iter().filter_map(first_v4).collect();
    let names: HashMap<Ipv4Addr, String> = parallel(&v4s, 32, |ip| host_name(*ip)).into_iter().collect();
    for f in &mut found {
        f.name = first_v4(f).and_then(|ip| names.get(&ip).cloned());
    }
    Ok(found)
}

fn first_v4(f: &Found) -> Option<Ipv4Addr> {
    f.ips.iter().find_map(|ip| match ip {
        IpAddr::V4(v) => Some(*v),
        IpAddr::V6(_) => None,
    })
}

pub fn parallel<T: Copy + Sync + Send, R: Send>(items: &[T], threads: usize, work: impl Fn(&T) -> Option<R> + Sync) -> Vec<(T, R)> {
    let next = AtomicUsize::new(0);
    let out = Mutex::new(vec![]);
    thread::scope(|s| {
        for _ in 0..threads.min(items.len()) {
            s.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some(r) = work(item) {
                        out.lock().unwrap().push((*item, r));
                    }
                }
            });
        }
    });
    out.into_inner().unwrap()
}

fn arp(ip: Ipv4Addr) -> Option<Mac> {
    let mut mac = [0u8; 8];
    let mut len = mac.len() as u32;
    let result = unsafe { SendARP(u32::from_ne_bytes(ip.octets()), 0, mac.as_mut_ptr() as *mut _, &mut len) };
    let mac: Mac = mac[..6].try_into().unwrap();
    (result == 0 && len == 6 && mac != [0; 6]).then_some(mac)
}

fn host_name(ip: Ipv4Addr) -> Option<String> {
    let address = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes(ip.octets()) } },
        ..Default::default()
    };
    let mut name = [0u16; 1025];
    const NAME_REQUIRED: i32 = 8;
    let size = size_of::<SOCKADDR_IN>() as i32;
    let result = unsafe {
        GetNameInfoW(&address as *const _ as *const SOCKADDR, socklen_t(size), Some(&mut name), None, NAME_REQUIRED)
    };
    let end = name.iter().position(|&c| c == 0)?;
    // Some routers answer with the address itself, which is not a name.
    Some(String::from_utf16_lossy(&name[..end])).filter(|n| result == 0 && !n.is_empty() && *n != ip.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn asks_the_whole_home_network_but_not_itself() {
        let h = hosts(ip("192.168.1.20"), ip("255.255.255.0"));
        assert_eq!((h.len(), h[0], h[252]), (253, ip("192.168.1.1"), ip("192.168.1.254")));
        assert!(!h.contains(&ip("192.168.1.20")));
        assert_eq!(hosts(ip("10.0.0.5"), ip("255.255.252.0")).len(), 1021);
    }

    #[test]
    fn huge_and_tiny_networks_stay_sensible() {
        let h = hosts(ip("10.7.8.9"), ip("255.0.0.0"));
        assert_eq!((h.len(), h[0]), (253, ip("10.7.8.1")));
        assert!(hosts(ip("192.168.1.1"), ip("255.255.255.255")).is_empty());
        assert_eq!(hosts(ip("192.168.1.1"), ip("255.255.255.252")), [ip("192.168.1.2")]);
    }

    #[test]
    fn only_private_networks_with_a_router_are_scanned() {
        let net = |address: &str, gateway: Option<&str>| Network {
            adapter: "x".into(),
            mac: None,
            addresses: Some(vec!["fe80::1".into(), address.into()]),
            masks: Some(vec!["64".into(), "255.255.255.0".into()]),
            gateways: gateway.map(|g| vec![g.into()]),
            dns: None,
        };
        assert!(net("192.168.1.20", Some("192.168.1.1")).home().is_some());
        assert!(net("192.168.56.1", None).home().is_none());
        assert!(net("81.2.69.160", Some("81.2.69.1")).home().is_none());
    }

    #[test]
    fn makers_come_from_the_public_list() {
        assert!(maker("B8:27:EB:00:00:01").unwrap().contains("Raspberry"));
        assert_eq!(maker("DA:A1:19:00:00:01"), None);
        assert!(is_private_mac("DA:A1:19:00:00:01") && !is_private_mac("B8:27:EB:00:00:01"));
    }

    /// Reads what Windows already knows. Sends nothing.
    #[test]
    #[ignore = "reads this PC's real network"]
    fn live() {
        println!("{:#?}", networks());
        println!("{} devices known without scanning", known(false).len());
    }

    /// Asks only this PC's router, through the same steps as a full scan.
    #[test]
    #[ignore = "sends one request to this PC's real router"]
    fn router_live() {
        let mut net = networks().into_iter().find(|n| n.home().is_some()).expect("a home network");
        let router: Ipv4Addr = net.gateways.as_ref().unwrap()[0].parse().unwrap();
        net.addresses = Some(vec![Ipv4Addr::from(u32::from(router) ^ 3).to_string()]);
        net.masks = Some(vec!["255.255.255.252".into()]);
        assert!(net.home().map(|(ip, mask)| hosts(ip, mask)).unwrap().contains(&router));
        let found = scan(&[net]).unwrap();
        println!("{:?}", found.iter().map(|f| (&f.ips, &f.name, maker(&mac_text(&f.mac)))).collect::<Vec<_>>());
    }
}
