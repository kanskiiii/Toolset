//! Where an internet address probably is, looked up in files on this PC. No address is ever sent anywhere.
//! Data: DB-IP Lite (https://db-ip.com, CC BY 4.0), downloaded only when the user presses the button.
use chrono::{Datelike, Months, NaiveDate};
use maxminddb::{Mmap, Reader, geoip2};
use serde::Serialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, RwLock};
use std::time::Duration;
use windows::Win32::Globalization::{GEO_ISO_UN_NUMBER, GetGeoInfoEx, GetUserDefaultGeoName, SYSGEOTYPE};
use windows::core::HSTRING;

/// Networks that answer from many places at once, so the place in the data may not be the one that answered.
const SPREAD_OUT: [u32; 14] =
    [13335, 209242, 15169, 396982, 54113, 20940, 16625, 63949, 16509, 14618, 8075, 8068, 60068, 32934];

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Place {
    /// Two letters, such as PL.
    pub code: Option<String>,
    /// The ISO number, which the map shapes use.
    pub number: Option<String>,
    pub country: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub asn: Option<u32>,
    pub org: Option<String>,
    /// Run by a company with servers in many places.
    pub spread_out: bool,
}

/// Only addresses on the open internet have a place. Home, loopback and reserved ones never get one.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [x, y, z, _] = a.octets();
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_multicast() || a.is_documentation())
                && x != 0
                && x < 240
                && !(x == 100 && (64..128).contains(&y))
                && !(x == 192 && y == 0 && z == 0)
                && !(x == 198 && (18..20).contains(&y))
        }
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_public(IpAddr::V4(v4)),
            None => a.segments()[0] & 0xe000 == 0x2000 && !(a.segments()[0] == 0x2001 && a.segments()[1] == 0xdb8),
        },
    }
}

fn windows_geo(code: &str, what: SYSGEOTYPE) -> Option<String> {
    let mut buffer = [0u16; 128];
    let len = unsafe { GetGeoInfoEx(&HSTRING::from(code), what, Some(&mut buffer)) };
    (len > 1).then(|| String::from_utf16_lossy(&buffer[..len as usize - 1])).filter(|s| !s.is_empty())
}

pub fn number_of(code: &str) -> Option<String> {
    windows_geo(code, GEO_ISO_UN_NUMBER).and_then(|n| n.parse::<u16>().ok()).filter(|n| *n > 0).map(|n| format!("{n:03}"))
}

/// The country chosen in Windows' own region setting, used as "home" until the user picks a spot.
pub fn windows_region() -> Option<Place> {
    let mut buffer = [0u16; 16];
    let len = unsafe { GetUserDefaultGeoName(&mut buffer) };
    let code = (len > 1).then(|| String::from_utf16_lossy(&buffer[..len as usize - 1]))?;
    Some(Place { number: number_of(&code), code: Some(code), ..Default::default() })
}

struct Files {
    city: Reader<Mmap>,
    asn: Reader<Mmap>,
}

impl Files {
    fn open(dir: &Path) -> Result<Self, String> {
        let open = |name: &str| {
            // Safety: only this app writes these files, and it closes them before replacing them.
            unsafe { Reader::open_mmap(dir.join(name)) }.map_err(|e| format!("{name} could not be opened: {e}"))
        };
        Ok(Self { city: open("city.mmdb")?, asn: open("asn.mmdb")? })
    }

    fn place(&self, ip: IpAddr) -> Place {
        let mut p = Place::default();
        if let Ok(Some(c)) = self.city.lookup(ip).and_then(|r| r.decode::<geoip2::City>()) {
            let text = |s: Option<&str>| s.filter(|s| !s.is_empty()).map(String::from);
            // ZZ stands for "unknown" in this data.
            p.code = text(c.country.iso_code).filter(|c| c != "ZZ");
            if let Some(code) = &p.code {
                p.number = number_of(code);
                p.country = text(c.country.names.english).or_else(|| Some(code.clone()));
                p.region = text(c.subdivisions.first().and_then(|s| s.names.english));
                p.city = text(c.city.names.english);
                (p.lat, p.lon) = (c.location.latitude, c.location.longitude);
            }
        }
        if let Ok(Some(a)) = self.asn.lookup(ip).and_then(|r| r.decode::<geoip2::Asn>()) {
            p.asn = a.autonomous_system_number;
            p.org = a.autonomous_system_organization.map(String::from);
            p.spread_out = p.asn.is_some_and(|n| SPREAD_OUT.contains(&n));
        }
        p
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    /// When the installed data was made. None when there is none.
    pub made: Option<i64>,
    /// A newer month should be out.
    pub old: bool,
}

pub struct Geo {
    dir: PathBuf,
    files: RwLock<Option<Files>>,
    known: Mutex<HashMap<IpAddr, Option<Place>>>,
}

impl Geo {
    pub fn new(dir: PathBuf) -> Self {
        Self { files: RwLock::new(Files::open(&dir).ok()), dir, known: Mutex::default() }
    }

    pub fn status(&self, today: NaiveDate) -> Status {
        let files = self.files.read().unwrap_or_else(|e| e.into_inner());
        let made = files.as_ref().map(|f| f.city.metadata().build_epoch as i64);
        let month = |d: NaiveDate| (d.year(), d.month());
        let old = made
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .is_some_and(|t| month(t.date_naive()) < month(today));
        Status { made: made.map(|t| t * 1000), old }
    }

    /// None for addresses that are not on the open internet, or when there is no data yet.
    pub fn place(&self, ip: IpAddr) -> Option<Place> {
        if !is_public(ip) {
            return None;
        }
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        // Months of new addresses must not grow this without end.
        if known.len() > 50_000 {
            known.clear();
        }
        let files = self.files.read().unwrap_or_else(|e| e.into_inner());
        known.entry(ip).or_insert_with(|| files.as_ref().map(|f| f.place(ip))).clone()
    }

    /// Fetches this month's files, or last month's when they are not out yet.
    pub fn download(&self, today: NaiveDate, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
        let months = [today, today - Months::new(1)];
        let mut last = String::new();
        for month in months {
            match self.fetch_month(month, progress) {
                Ok(()) => return Ok(()),
                Err(Problem::Missing) => last = "DB-IP has no file for this month or the last one".into(),
                Err(Problem::Other(e)) => return Err(e),
            }
        }
        Err(last)
    }

    fn fetch_month(&self, month: NaiveDate, progress: &dyn Fn(u64, u64)) -> Result<(), Problem> {
        let new = self.dir.join("new");
        let _ = fs::remove_dir_all(&new);
        fs::create_dir_all(&new).map_err(other)?;
        // The company file is small, so the city file drives the progress shown.
        for (name, cap, shown) in [("asn", 100u64 << 20, false), ("city", 600 << 20, true)] {
            let url = format!("https://download.db-ip.com/free/dbip-{name}-lite-{}.mmdb.gz", month.format("%Y-%m"));
            let (body, size) = get(&url)?;
            let counted = Counted { inner: body, done: 0, size, progress: shown.then_some(progress) };
            unpack(counted, &new.join(format!("{name}.mmdb")), cap).map_err(other)?;
        }
        self.install(&new).map_err(Problem::Other)
    }

    /// Checks the new files before the old ones are replaced.
    fn install(&self, new: &Path) -> Result<(), String> {
        let test = Files::open(new)?;
        if test.place(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))).asn != Some(15169) {
            return Err("The downloaded location data gave wrong answers, so it was not used".into());
        }
        drop(test);
        let mut files = self.files.write().unwrap_or_else(|e| e.into_inner());
        *files = None;
        let moved: io::Result<()> =
            ["city.mmdb", "asn.mmdb"].iter().try_for_each(|n| fs::rename(new.join(n), self.dir.join(n)));
        *files = Files::open(&self.dir).ok();
        drop(files);
        self.known.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let _ = fs::remove_dir_all(new);
        moved.map_err(|e| format!("The new location data could not be saved: {e}"))
    }
}

pub enum Problem {
    Missing,
    Other(String),
}

fn other(e: impl std::fmt::Display) -> Problem {
    Problem::Other(e.to_string())
}

pub fn get(url: &str) -> Result<(impl Read + use<>, u64), Problem> {
    open(url, 900)
}

/// Talks to the internet, only over HTTPS.
pub fn agent() -> &'static ureq::Agent {
    // One for all, so the many small map pictures share connections.
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        // Windows' own certificate list: the library's bundled one is refused here.
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .https_only(true)
                .user_agent("desktop-app")
                .tls_config(tls)
                .timeout_connect(Some(Duration::from_secs(10)))
                .max_idle_connections_per_host(6)
                .build(),
        )
    });
    &AGENT
}

/// Opens a download over HTTPS and gives its size when known. Says nothing about the user or this PC.
pub fn open(url: &str, seconds: u64) -> Result<(impl Read + use<>, u64), Problem> {
    match agent().get(url).config().timeout_global(Some(Duration::from_secs(seconds))).build().call() {
        Ok(res) => {
            let size = res.body().content_length().unwrap_or(0);
            Ok((res.into_body().into_with_config().limit(200 << 20).reader(), size))
        }
        Err(ureq::Error::StatusCode(404)) => Err(Problem::Missing),
        Err(e) => Err(Problem::Other(format!("The download did not work: {e}"))),
    }
}

struct Counted<'a, R> {
    inner: R,
    done: u64,
    size: u64,
    progress: Option<&'a dyn Fn(u64, u64)>,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        let before = self.done >> 20;
        self.done += n as u64;
        if let Some(p) = self.progress.filter(|_| self.done >> 20 != before) {
            p(self.done, self.size);
        }
        Ok(n)
    }
}

/// `cap` stops a damaged or hostile file from filling the drive.
fn unpack(packed: impl Read, to: &Path, cap: u64) -> io::Result<()> {
    let mut out = BufWriter::new(File::create(to)?);
    let written = io::copy(&mut flate2::read::GzDecoder::new(packed).take(cap), &mut out)?;
    out.flush()?;
    if written >= cap { Err(io::Error::other("The file is larger than expected")) } else { Ok(()) }
}

/// The address range as (first 128 bits, prefix length). IPv4 sits inside IPv6 the standard way.
pub fn range(cidr: &str) -> Option<(u128, u32)> {
    let (ip, len) = cidr.split_once('/')?;
    let len: u32 = len.parse().ok()?;
    match ip.parse().ok()? {
        IpAddr::V4(a) if len <= 32 => Some((bits(IpAddr::V4(a)), len + 96)),
        IpAddr::V6(a) if len <= 128 => Some((bits(IpAddr::V6(a)), len)),
        _ => None,
    }
}

pub fn bits(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(a) => u128::from(a.to_ipv6_mapped()),
        IpAddr::V6(a) => u128::from(a as Ipv6Addr),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_internet_addresses_get_a_place() {
        for ip in ["8.8.8.8", "100.128.0.1", "198.20.0.1", "2a00:1450::1", "::ffff:8.8.8.8"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "192.168.1.1", "10.0.0.1", "172.31.0.1", "127.0.0.1", "169.254.1.1", "100.64.0.1", "224.0.0.251", "239.0.0.1",
            "255.255.255.255", "0.0.0.0", "192.0.2.1", "198.18.0.1", "::1", "fe80::1", "fd00::1", "ff02::1", "2001:db8::1",
            "::ffff:192.168.1.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn windows_knows_the_map_numbers() {
        assert_eq!(number_of("PL").as_deref(), Some("616"));
        assert_eq!(number_of("AU").as_deref(), Some("036"));
        assert_eq!(number_of("??"), None);
    }

    #[test]
    fn ranges_cover_both_kinds_of_address() {
        assert_eq!(range("1.2.0.0/16").unwrap().1, 112);
        assert_eq!(range("2a00::/16").unwrap(), (0x2a00u128 << 112, 16));
        assert!(range("1.2.3.4/33").is_none() && range("nonsense").is_none());
    }

    #[test]
    fn a_file_that_unpacks_too_large_is_refused() {
        let dir = std::env::temp_dir().join(format!("kanski-unpack-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        gz.write_all(&[7; 5000]).unwrap();
        let packed = gz.finish().unwrap();
        assert!(unpack(&packed[..], &dir.join("a"), 4000).is_err());
        unpack(&packed[..], &dir.join("b"), 6000).unwrap();
        assert_eq!(fs::read(dir.join("b")).unwrap(), [7; 5000]);
        assert!(unpack(&packed[..packed.len() / 2], &dir.join("c"), 6000).is_err(), "a cut-off download is an error");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_data_nothing_is_invented() {
        let g = Geo::new("Z:/nowhere".into());
        assert_eq!(g.place("8.8.8.8".parse().unwrap()), None);
        assert_eq!(g.status(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap()).made, None);
    }

    /// TOOLSET_GEO names a folder with city.mmdb and asn.mmdb.
    #[test]
    #[ignore = "needs the downloaded location data"]
    fn real_data() {
        let g = Geo::new(std::env::var("TOOLSET_GEO").unwrap().into());
        println!("{:?} region {:?}", g.status(chrono::Local::now().date_naive()), windows_region());
        for ip in ["8.8.8.8", "1.1.1.1", "193.0.6.139", "212.77.98.9", "2a00:1450:4016:809::200e", "203.0.113.5", "140.82.121.4"] {
            println!("{ip}: {:?}", g.place(ip.parse().unwrap()));
        }
        let t = std::time::Instant::now();
        let found = (0..20_000u32).filter(|i| g.place(IpAddr::V4(Ipv4Addr::from(0x0100_0000 + i * 150_000))).is_some_and(|p| p.lat.is_some())).count();
        println!("{found} of 20000 placed in {:?}", t.elapsed());
    }
}
