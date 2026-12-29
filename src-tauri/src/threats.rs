//! Spamhaus DROP: address ranges run by criminals. Compared on this PC; downloaded only when the user asks.
use crate::geo::{self, Problem, bits, range};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

const FILES: [&str; 2] = ["drop_v4.json", "drop_v6.json"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Listed {
    pub range: String,
    /// Spamhaus' own record number.
    pub record: String,
}

#[derive(Default)]
struct List {
    ranges: Vec<(u128, u32, Listed)>,
    made: Option<i64>,
}

#[derive(Deserialize)]
struct Line {
    cidr: Option<String>,
    sblid: Option<String>,
    timestamp: Option<i64>,
    records: Option<usize>,
}

/// One JSON object per line; the last one says how many there should be.
fn parse(text: &str) -> Result<List, String> {
    let mut list = List::default();
    let mut expected = None;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let line: Line = serde_json::from_str(line).map_err(|e| format!("The threat list is damaged: {e}"))?;
        if let Some(cidr) = line.cidr {
            let (first, len) = range(&cidr).ok_or_else(|| format!("The threat list has an unreadable range: {cidr}"))?;
            list.ranges.push((first, len, Listed { range: cidr, record: line.sblid.unwrap_or_default() }));
        } else {
            (list.made, expected) = (line.timestamp.map(|t| t * 1000), line.records);
        }
    }
    if expected != Some(list.ranges.len()) || list.ranges.is_empty() {
        return Err("The threat list is incomplete".into());
    }
    Ok(list)
}

fn load(dir: &Path) -> Result<List, String> {
    let mut all = List::default();
    for name in FILES {
        let one = parse(&fs::read_to_string(dir.join(name)).map_err(|e| e.to_string())?)?;
        all.ranges.extend(one.ranges);
        all.made = all.made.max(one.made);
    }
    Ok(all)
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub made: Option<i64>,
    pub ranges: usize,
}

pub struct Threats {
    dir: PathBuf,
    list: RwLock<List>,
}

impl Threats {
    pub fn new(dir: PathBuf) -> Self {
        Self { list: RwLock::new(load(&dir).unwrap_or_default()), dir }
    }

    pub fn status(&self) -> Status {
        let l = self.list.read().unwrap_or_else(|e| e.into_inner());
        Status { made: l.made, ranges: l.ranges.len() }
    }

    pub fn find(&self, ip: IpAddr) -> Option<Listed> {
        let ip = bits(ip);
        let l = self.list.read().unwrap_or_else(|e| e.into_inner());
        l.ranges.iter().find(|(first, len, _)| (ip ^ first).checked_shr(128 - len).unwrap_or(0) == 0).map(|r| r.2.clone())
    }

    pub fn download(&self) -> Result<(), String> {
        let new = self.dir.join("new");
        fs::create_dir_all(&new).map_err(|e| e.to_string())?;
        for name in FILES {
            let (body, _) = geo::get(&format!("https://www.spamhaus.org/drop/{name}")).map_err(|e| match e {
                Problem::Missing => "Spamhaus no longer offers this list here".to_string(),
                Problem::Other(e) => e,
            })?;
            let mut text = String::new();
            body.take(20 << 20).read_to_string(&mut text).map_err(|e| e.to_string())?;
            fs::write(new.join(name), text).map_err(|e| e.to_string())?;
        }
        // Only a complete list replaces the old one.
        let list = load(&new)?;
        for name in FILES {
            fs::rename(new.join(name), self.dir.join(name)).map_err(|e| e.to_string())?;
        }
        let _ = fs::remove_dir(new);
        *self.list.write().unwrap_or_else(|e| e.into_inner()) = list;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{"cidr":"1.10.16.0/20","sblid":"SBL1","rir":"apnic"}
{"cidr":"2a06:e480::/29","sblid":"SBL2","rir":"ripencc"}
{"type":"metadata","timestamp":1798378004,"size":1,"records":2,"copyright":"c","terms":"t"}"#;

    #[test]
    fn finds_only_addresses_inside_a_range() {
        let t = Threats { dir: PathBuf::new(), list: RwLock::new(parse(LIST).unwrap()) };
        let find = |ip: &str| t.find(ip.parse().unwrap()).map(|l| l.record);
        assert_eq!(find("1.10.16.0").as_deref(), Some("SBL1"));
        assert_eq!(find("1.10.31.255").as_deref(), Some("SBL1"));
        assert_eq!(find("2a06:e487:ffff::1").as_deref(), Some("SBL2"));
        assert_eq!((find("1.10.32.0"), find("1.10.15.255"), find("2a06:e488::"), find("8.8.8.8")), (None, None, None, None));
        assert_eq!(t.status().made, Some(1_798_378_004_000));
    }

    #[test]
    fn a_cut_off_or_damaged_list_is_refused() {
        assert!(parse(&LIST[..60]).is_err());
        assert!(parse(LIST.lines().next().unwrap()).is_err());
        assert!(parse(&LIST.replace("/20", "/99")).is_err());
        assert!(parse("").is_err());
    }

    #[test]
    #[ignore = "needs the downloaded list in TOOLSET_DROP"]
    fn real_data() {
        let t = Threats::new(std::env::var("TOOLSET_DROP").unwrap().into());
        println!("{:?} {:?} {:?}", t.status(), t.find("1.10.16.5".parse().unwrap()), t.find("8.8.8.8".parse().unwrap()));
    }
}
