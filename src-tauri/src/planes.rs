//! Which kind of plane an aircraft's radio code belongs to, and whether it is a military one.
//! Data: the Mictronics aircraft database (ODC-By 1.0) as tar1090 packs it, kept as one file on this PC.
use crate::world;
use flate2::read::GzDecoder;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const SOURCE: &str = "https://github.com/wiedehopf/tar1090-db/raw/refs/heads/csv/aircraft.csv.gz";
const FRESH: Duration = Duration::from_secs(30 * 86_400);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plane {
    /// "Boeing 737-800", or its short code when the file has no name for it.
    pub kind: Option<String>,
    /// What is painted on it.
    pub sign: Option<String>,
    pub military: bool,
}

pub struct Planes {
    file: PathBuf,
    /// One download at a time.
    busy: Mutex<()>,
}

/// "BOEING 737-800" is hard to read. Short words are mostly codes and stay.
fn calm(name: &str) -> String {
    let word = |w: &str| if w.len() > 3 && w.bytes().all(|b| b.is_ascii_uppercase()) { w[..1].to_string() + &w[1..].to_ascii_lowercase() } else { w.into() };
    name.split_whitespace().map(word).collect::<Vec<_>>().join(" ")
}

/// The planes with these codes. A line is code;sign;type;marks;name;year;owner. Owners can be people, so they stay in the file.
fn pick(csv: impl BufRead, codes: &HashSet<String>) -> io::Result<HashMap<String, Plane>> {
    let (mut found, mut names) = (HashMap::new(), HashMap::new());
    for line in csv.lines() {
        let line = line?;
        let mut parts = line.split(';');
        let mut next = || parts.next().unwrap_or("");
        let (code, sign, kind, marks, name) = (next(), next(), next(), next(), next());
        if !kind.is_empty() && !name.is_empty() && !names.contains_key(kind) {
            names.insert(kind.to_string(), name.to_string());
        }
        let code = code.to_ascii_lowercase();
        if codes.contains(&code) {
            found.insert(code, (sign.to_string(), kind.to_string(), marks.starts_with('1'), name.to_string()));
        }
    }
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    Ok(found.into_iter().map(|(code, (sign, kind, military, name))| {
        // Another plane of the same type often has the name.
        let name = some(name).or_else(|| names.get(&kind).cloned()).map(|n| calm(&n)).or(some(kind));
        (code, Plane { kind: name, sign: some(sign), military })
    }).collect())
}

fn read(file: &Path, codes: &HashSet<String>) -> io::Result<HashMap<String, Plane>> {
    pick(BufReader::with_capacity(1 << 16, GzDecoder::new(File::open(file)?).take(200 << 20)), codes)
}

impl Planes {
    pub fn new(dir: &Path) -> Self {
        Self { file: dir.join("planes.csv.gz"), busy: Mutex::default() }
    }

    /// Nothing when there is no file and it can't be had now. Planes are still shown then, without a name.
    pub fn about(&self, codes: &HashSet<String>) -> Option<HashMap<String, Plane>> {
        let _one = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let age = fs::metadata(&self.file).and_then(|m| m.modified()).ok().map(|t| SystemTime::now().duration_since(t).unwrap_or_default());
        if age.is_none_or(|a| a > FRESH) {
            // An old file is better than none.
            let _ = self.load();
        }
        read(&self.file, codes).ok()
    }

    fn load(&self) -> Result<(), String> {
        let bytes = world::fetch(SOURCE)?;
        // A file that ends too early or is something else never takes the place of a good one.
        let lines = BufReader::new(GzDecoder::new(&bytes[..]).take(200 << 20)).split(b'\n').try_fold(0, |n, l| l.map(|_| n + 1)).map_err(|e| e.to_string())?;
        if lines < 100_000 {
            return Err("The list of planes is too short".into());
        }
        let new = self.file.with_extension("new");
        fs::write(&new, bytes).and_then(|_| fs::rename(&new, &self.file)).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "AE0679;00-0174;C17;10;Boeing C-17A Globemaster III;;United States Air Force\n406A01;G-ABCD;B738;00;;2009;Some Person\n406A02;G-ABCE;B738;00;BOEING 737-800;;\n406A03;G-ABCF;XYZ;0001;;;\nABCDEF;;;0010;;;\nshort\n";

    #[test]
    fn planes_get_their_names() {
        let codes = ["ae0679", "406a01", "406a03", "abcdef", "ffffff"].map(String::from).into();
        let p = pick(FILE.as_bytes(), &codes).unwrap();
        assert_eq!(p.len(), 4);
        assert_eq!(p["ae0679"], Plane { kind: Some("Boeing C-17A Globemaster III".into()), sign: Some("00-0174".into()), military: true });
        // Named after the next plane of its type.
        assert_eq!((p["406a01"].kind.as_deref(), p["406a01"].military), (Some("Boeing 737-800"), false));
        assert_eq!(p["406a03"].kind.as_deref(), Some("XYZ"));
        assert_eq!(p["abcdef"], Plane::default());
        assert!(!format!("{p:?}").contains("Person"));
        assert_eq!(calm("AIRBUS HELICOPTERS EC-135/635"), "Airbus Helicopters EC-135/635");
    }
}
