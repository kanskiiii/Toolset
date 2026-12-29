//! What fills a drive. Reads names and sizes only, when the user asks for it, and keeps them in memory.
//!
//! Nothing here may ever change a file. A test holds this file to that.
use crate::dirlist::list;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;
use std::{io, thread};

/// Files of one folder that are kept by name. The others are only counted, or a big drive would fill the memory.
const KEEP: usize = 200;
const LISTED: usize = 500;
const BIGGEST: usize = 100;
const ENDINGS_LISTED: usize = 120;
/// Half of what would be fastest, so the CPU stays cool.
const WORKERS: usize = 4;

const KINDS: usize = 10;
const OTHER: u8 = 9;
/// In the order the page names them.
const ENDINGS: [&str; KINDS - 1] = [
    "mp4 mkv avi mov wmv webm m4v mpg mpeg ts flv m2ts vob",
    "jpg jpeg png gif bmp webp tif tiff heic avif raw cr2 cr3 nef arw dng psd psb kra xcf svg ico tga exr hdr dds blend fbx",
    "mp3 flac wav ogg m4a aac wma opus aif aiff mid flp als",
    "pak ucas utoc vpk wad bsa ba2 rpf uasset umap ubulk uexp forge bnk wem pck assets ress bundle unity3d gcf big bdt sga cas archive nsp xci iso3 mpq casc rgssad",
    "exe dll sys msi msix appx ocx drv cpl mui node pyd winmd efi cat inf",
    "zip rar 7z gz tar xz bz2 zst cab iso img vhd vhdx vmdk vdi wim esd jar apk deb rpm nupkg tgz ova qcow2",
    "pdf doc docx xls xlsx ppt pptx txt odt ods odp rtf epub mobi csv md one pst ost",
    "js mjs ts tsx jsx json rs py c cc cpp h hpp cs java kt go rb php html css scss sql sh ps1 lua vue xml yaml yml toml map lib obj o pdb rlib rmeta a class pyc wasm ipynb",
    "dat bin db db3 sqlite sqlite3 ldb log log1 log2 etl tmp temp cache nvph toc idx blob edb hve bak old dmp mdmp trk sav save bundle_cache regtrans-ms blf",
];

fn kind(name: &str) -> u8 {
    let Some((_, end)) = name.rsplit_once('.').filter(|(_, e)| e.len() <= 7) else { return OTHER };
    let end = end.to_ascii_lowercase();
    ENDINGS.iter().position(|all| all.split(' ').any(|e| e == end)).map_or(OTHER, |k| k as u8)
}

/// What happens if the user removes something by hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Care {
    #[default]
    None,
    /// Belongs to Windows.
    Windows,
    /// Installed programs and their data. Uninstalling is the way.
    Programs,
}

/// For something directly on a drive.
fn care(name: &str) -> Care {
    let is = |all: &[&str]| all.iter().any(|n| n.eq_ignore_ascii_case(name));
    if is(&["Windows", "Windows.old", "Boot", "EFI", "Recovery", "System Volume Information", "$WinREAgent", "$SysReset", "$Windows.~BT", "$Windows.~WS", "Config.Msi", "Documents and Settings", "PerfLogs", "bootmgr", "BOOTNXT", "BOOTSECT.BAK", "pagefile.sys", "swapfile.sys", "hiberfil.sys", "DumpStack.log", "DumpStack.log.tmp"]) {
        Care::Windows
    } else if is(&["Program Files", "Program Files (x86)", "ProgramData", "WindowsApps", "WpSystem", "MSOCache", "XboxGames", "SteamLibrary", "Epic Games", "GOG Games", "Riot Games"]) {
        Care::Programs
    } else {
        Care::None
    }
}

struct File {
    name: Box<str>,
    /// On the drive.
    size: u64,
    length: u64,
    kind: u8,
}

#[derive(Default)]
struct Dir {
    parent: u32,
    name: Box<str>,
    /// These five are with everything inside.
    size: u64,
    length: u64,
    files: u64,
    folders: u64,
    kinds: [u64; KINDS],
    dirs: Vec<u32>,
    /// Largest first.
    kept: Vec<File>,
    /// How many more files there are here, their size and their length.
    rest: (u64, u64, u64),
    /// Size and number of the files directly in here by their ending.
    endings: Vec<(u32, u64, u32)>,
    care: Care,
}

/// One folder as Windows lists it.
#[derive(Default)]
struct Found {
    dirs: Vec<Box<str>>,
    /// With its number on the drive and its ending, worked out here so the other workers needn't wait for it.
    files: Vec<(File, u64, String)>,
}

fn read(path: &Path) -> io::Result<Found> {
    let mut f = Found::default();
    list(path, |e| {
        // OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS: the content is only in the cloud, and looking inside could download it.
        let away = e.attributes & (0x1000 | 0x4_0000 | 0x40_0000) != 0;
        if !e.dir {
            let (kind, end) = (kind(&e.name), ending(&e.name));
            f.files.push((File { size: if away { 0 } else { e.stored }, length: e.length, kind, name: e.name.into() }, e.id, end));
        } else if e.attributes & 0x4_0000 == 0 {
            f.dirs.push(e.name.into());
        }
    })?;
    Ok(f)
}

/// In small letters, or nothing for a name that has none worth listing.
fn ending(name: &str) -> String {
    name.rsplit_once('.').filter(|(start, e)| !start.is_empty() && (1..=10).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}

struct Tree {
    dirs: Vec<Dir>,
    todo: Vec<u32>,
    busy: usize,
    /// Folders Windows wouldn't open.
    closed: u64,
    /// Files met so far, to count one with several names only once.
    seen: HashSet<u64>,
    /// What the further names would have added.
    twice: u64,
    /// Numbers for the endings, so they needn't be kept as text in every folder.
    endings: HashMap<String, u32>,
    stop: bool,
    secs: Option<f64>,
    now: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Block {
    dir: u32,
    /// Its place in the folder. None for a folder and for the small files together.
    file: Option<u32>,
    name: String,
    /// On the drive, and the length of the files.
    size: u64,
    length: u64,
    files: u64,
    folders: u64,
    kind: u8,
    /// "folder", "file" or "small"
    what: &'static str,
    care: Care,
    inside: Vec<Block>,
    /// The folder it is in, only in the list of the biggest files.
    place: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Ending {
    /// Empty for files without one.
    ending: String,
    about: String,
    size: u64,
    files: u64,
}

#[derive(Serialize)]
pub struct View {
    drive: String,
    used: u64,
    root: Block,
    path: Vec<(u32, String)>,
    kinds: [u64; KINDS],
    scanned: u64,
    files: u64,
    folders: usize,
    closed: u64,
    twice: u64,
    secs: f64,
    done: bool,
    stopped: bool,
    now: String,
}

impl Tree {
    fn path(&self, mut id: u32) -> PathBuf {
        let mut names = vec![];
        while id != 0 {
            let d = &self.dirs[id as usize];
            names.push(&*d.name);
            id = d.parent;
        }
        let mut path = PathBuf::from(&*self.dirs[0].name);
        path.extend(names.iter().rev());
        path
    }

    fn take(&mut self, id: u32, found: io::Result<Found>) {
        let Ok(f) = found else {
            self.closed += 1;
            return;
        };
        // Steam can be in a folder of any name, and also deep in one that holds nothing else.
        if f.dirs.iter().any(|n| n.eq_ignore_ascii_case("steamapps")) {
            let mut at = id;
            while at != 0 && self.dirs[at as usize].care == Care::None {
                self.dirs[at as usize].care = Care::Programs;
                let above = &self.dirs[self.dirs[at as usize].parent as usize];
                if above.dirs.len() != 1 || !above.kept.is_empty() {
                    break;
                }
                at = self.dirs[at as usize].parent;
            }
        }
        let folders = f.dirs.len() as u64;
        for name in f.dirs {
            let next = self.dirs.len() as u32;
            let care = match self.dirs[id as usize].care {
                Care::None if id == 0 => care(&name),
                Care::None if name.eq_ignore_ascii_case("AppData") => Care::Programs,
                above => above,
            };
            self.dirs.push(Dir { parent: id, name, care, ..Default::default() });
            self.dirs[id as usize].dirs.push(next);
            self.todo.push(next);
        }
        let (mut size, mut length, mut kinds) = (0, 0, [0; KINDS]);
        let count = f.files.len() as u64;
        let mut endings: Vec<(u32, u64, u32)> = vec![];
        let mut kept = Vec::with_capacity(f.files.len());
        for (mut file, number, end) in f.files {
            if number != 0 && file.size > 0 && !self.seen.insert(number) {
                self.twice += file.size;
                file.size = 0;
            }
            size += file.size;
            length += file.length;
            kinds[file.kind as usize] += file.size;
            let next = self.endings.len() as u32;
            let e = *self.endings.entry(end).or_insert(next);
            match endings.iter_mut().find(|x| x.0 == e) {
                Some(x) => (x.1, x.2) = (x.1 + file.size, x.2 + 1),
                None => endings.push((e, file.size, 1)),
            }
            kept.push(file);
        }
        kept.sort_unstable_by_key(|k| std::cmp::Reverse((k.size, k.length)));
        let mut rest = (0, 0, 0);
        if kept.len() > KEEP {
            let small = kept.split_off(KEEP);
            rest = (small.len() as u64, small.iter().map(|s| s.size).sum(), small.iter().map(|s| s.length).sum());
        }
        kept.shrink_to_fit();
        endings.shrink_to_fit();
        let d = &mut self.dirs[id as usize];
        (d.kept, d.rest, d.endings) = (kept, rest, endings);
        // Every folder above grows too, so the page is right at any moment of the scan.
        let mut at = id as usize;
        loop {
            let d = &mut self.dirs[at];
            d.size += size;
            d.length += length;
            d.files += count;
            d.folders += folders;
            d.kinds.iter_mut().zip(kinds).for_each(|(a, b)| *a += b);
            if at == 0 {
                break;
            }
            at = d.parent as usize;
        }
    }

    fn folder(&self, id: u32) -> Block {
        let d = &self.dirs[id as usize];
        let kind = (0..KINDS).max_by_key(|&k| d.kinds[k]).unwrap_or(0) as u8;
        Block { dir: id, file: None, name: d.name.to_string(), size: d.size, length: d.length, files: d.files, folders: d.folders, kind, what: "folder", care: d.care, inside: vec![], place: None }
    }

    fn file(&self, dir: u32, i: usize) -> Block {
        let f = &self.dirs[dir as usize].kept[i];
        let care = if dir == 0 { care(&f.name) } else { self.dirs[dir as usize].care };
        Block { dir, file: Some(i as u32), name: f.name.to_string(), size: f.size, length: f.length, files: 1, folders: 0, kind: f.kind, what: "file", care, inside: vec![], place: None }
    }

    /// The content of a folder, largest first. What is smaller than `least`, or comes after `most`, becomes one block.
    fn content(&self, id: u32, least: u64, most: usize) -> Vec<Block> {
        let d = &self.dirs[id as usize];
        let mut all: Vec<Block> = d.dirs.iter().filter(|&&c| self.dirs[c as usize].size >= least).map(|&c| self.folder(c)).collect();
        all.extend((0..d.kept.len()).take_while(|&i| d.kept[i].size >= least).map(|i| self.file(id, i)));
        all.sort_by_key(|b| std::cmp::Reverse(b.size));
        all.truncate(most);
        let (size, length, files, folders) = all.iter().fold((0, 0, 0, 0), |(s, l, f, o), b| (s + b.size, l + b.length, f + b.files, o + b.folders + u64::from(b.what == "folder")));
        if d.files > files {
            let mut small = self.folder(id);
            (small.what, small.size, small.length, small.files, small.folders) = ("small", d.size - size, d.length - length, d.files - files, d.folders - folders);
            small.name = "Smaller files".into();
            all.push(small);
            all.sort_by_key(|b| std::cmp::Reverse(b.size));
        }
        all
    }

    fn nested(&self, id: u32, least: u64) -> Vec<Block> {
        let mut all = self.content(id, least, usize::MAX);
        for b in all.iter_mut().filter(|b| b.what == "folder") {
            b.inside = self.nested(b.dir, least);
        }
        all.retain(|b| b.size > 0);
        all
    }
}

pub struct Scan {
    drive: String,
    used: u64,
    began: Instant,
    tree: Mutex<Tree>,
    wake: Condvar,
}

impl Scan {
    /// `root` is a drive, like C:\
    pub fn start(root: &str, used: u64) -> Arc<Self> {
        // This form has no limit on the length of a path.
        let top = Dir { name: format!(r"\\?\{root}").into(), ..Default::default() };
        let tree = Tree { dirs: vec![top], todo: vec![0], busy: 0, closed: 0, seen: HashSet::new(), twice: 0, endings: HashMap::new(), stop: false, secs: None, now: String::new() };
        let scan = Arc::new(Self { drive: root.trim_end_matches('\\').into(), used, began: Instant::now(), tree: Mutex::new(tree), wake: Condvar::new() });
        for _ in 0..WORKERS {
            let scan = scan.clone();
            thread::spawn(move || scan.work());
        }
        scan
    }

    fn tree(&self) -> MutexGuard<'_, Tree> {
        self.tree.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn work(&self) {
        let mut t = self.tree();
        loop {
            if t.stop || (t.todo.is_empty() && t.busy == 0) {
                let secs = self.began.elapsed().as_secs_f64();
                t.secs.get_or_insert(secs);
                t.seen = HashSet::new();
                self.wake.notify_all();
                return;
            }
            let Some(id) = t.todo.pop() else {
                t = self.wake.wait(t).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            t.busy += 1;
            let path = t.path(id);
            drop(t);
            let found = read(&path);
            t = self.tree();
            t.busy -= 1;
            t.take(id, found);
            t.now = plain(&path);
            self.wake.notify_all();
        }
    }

    pub fn stop(&self) {
        self.tree().stop = true;
        self.wake.notify_all();
    }

    /// `parts`: a block smaller than one of so many parts of the folder is left out.
    pub fn view(&self, id: u32, parts: u64) -> Option<View> {
        let t = self.tree();
        let d = t.dirs.get(id as usize)?;
        let mut root = t.folder(id);
        root.inside = t.nested(id, (d.size / parts.clamp(100, 10_000)).max(1));
        let mut path = vec![];
        let mut at = id;
        while at != 0 {
            path.push((at, t.dirs[at as usize].name.to_string()));
            at = t.dirs[at as usize].parent;
        }
        path.push((0, self.drive.clone()));
        path.reverse();
        root.name = path.last()?.1.clone();
        Some(View {
            drive: self.drive.clone(),
            used: self.used,
            kinds: d.kinds,
            root,
            path,
            scanned: t.dirs[0].size,
            files: t.dirs[0].files,
            folders: t.dirs.len() - 1,
            closed: t.closed,
            twice: t.twice,
            secs: t.secs.unwrap_or_else(|| self.began.elapsed().as_secs_f64()),
            done: t.secs.is_some(),
            stopped: t.stop,
            now: t.now.clone(),
        })
    }

    pub fn list(&self, id: u32) -> Option<Vec<Block>> {
        let t = self.tree();
        t.dirs.get(id as usize)?;
        Some(t.content(id, 0, LISTED))
    }

    pub fn biggest(&self, id: u32) -> Option<Vec<Block>> {
        let t = self.tree();
        t.dirs.get(id as usize)?;
        let (mut found, mut todo): (Vec<(u64, u32, usize)>, _) = (vec![], vec![id]);
        while let Some(at) = todo.pop() {
            let d = &t.dirs[at as usize];
            found.extend(d.kept.iter().take(BIGGEST).enumerate().map(|(i, f)| (f.size, at, i)));
            todo.extend(&d.dirs);
            if found.len() > 50_000 {
                found.sort_unstable_by(|a, b| b.cmp(a));
                found.truncate(BIGGEST);
            }
        }
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.truncate(BIGGEST);
        Some(found.iter().map(|&(_, dir, i)| Block { place: Some(plain(&t.path(dir))), ..t.file(dir, i) }).collect())
    }

    pub fn path(&self, dir: u32, file: Option<u32>) -> Option<String> {
        let t = self.tree();
        let d = t.dirs.get(dir as usize)?;
        let mut path = t.path(dir);
        if let Some(i) = file {
            path.push(&*d.kept.get(i as usize)?.name);
        }
        Some(plain(&path))
    }

    /// The endings that take the most, for a folder with everything inside.
    pub fn endings(&self, id: u32) -> Option<Vec<Ending>> {
        let t = self.tree();
        t.dirs.get(id as usize)?;
        let mut sums = vec![(0u64, 0u64); t.endings.len()];
        let mut todo = vec![id];
        while let Some(at) = todo.pop() {
            let d = &t.dirs[at as usize];
            for &(e, size, files) in &d.endings {
                sums[e as usize].0 += size;
                sums[e as usize].1 += u64::from(files);
            }
            todo.extend(&d.dirs);
        }
        let mut all: Vec<Ending> = t.endings.iter().filter(|&(_, &i)| sums[i as usize].1 > 0).map(|(e, &i)| Ending { ending: e.clone(), about: String::new(), size: sums[i as usize].0, files: sums[i as usize].1 }).collect();
        drop(t);
        all.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.ending.cmp(&b.ending)));
        all.truncate(ENDINGS_LISTED);
        all.iter_mut().filter(|e| !e.ending.is_empty()).for_each(|e| e.about = crate::dirlist::describe(&e.ending));
        Some(all)
    }

    /// Where a block is, for Explorer. Nothing for what belongs to Windows.
    pub fn place(&self, dir: u32, file: Option<u32>) -> Option<PathBuf> {
        let t = self.tree();
        let d = t.dirs.get(dir as usize)?;
        if d.care == Care::Windows || file.is_some_and(|i| dir == 0 && d.kept.get(i as usize).is_some_and(|f| care(&f.name) == Care::Windows)) {
            return None;
        }
        drop(t);
        self.path(dir, file).map(PathBuf::from)
    }
}

fn plain(path: &Path) -> String {
    let path = path.to_string_lossy();
    path.strip_prefix(r"\\?\").unwrap_or(&path).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn finish(s: &Scan) {
        while s.tree().secs.is_none() {
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn files_are_sorted_by_kind() {
        for (name, k) in [("a.MP4", 0), ("b.c.png", 1), ("x.flac", 2), ("game.ucas", 3), ("a.dll", 4), ("b.zip", 5), ("c.pdf", 6), ("m.rs", 7), ("a.log", 8), ("noending", 9), (".gitignore", 9), ("ż.ółć", 9)] {
            assert_eq!(kind(name), k, "{name}");
        }
    }

    #[test]
    fn a_folder_adds_up_and_is_found_again() {
        let top = std::env::temp_dir().join(format!("space-test-{}", std::process::id()));
        fs::create_dir_all(top.join("in ż/deep")).unwrap();
        fs::write(top.join("big.mp4"), vec![0; 5000]).unwrap();
        fs::write(top.join("in ż/deep/ł.zip"), vec![0; 3000]).unwrap();
        for i in 0..KEEP + 50 {
            fs::write(top.join(format!("in ż/s{i}.txt")), [0; 4]).unwrap();
        }
        let s = Scan::start(&top.to_string_lossy(), 0);
        finish(&s);
        let v = s.view(0, 100).unwrap();
        let small = (KEEP + 50) as u64;
        assert_eq!((v.root.length, v.files, v.folders, v.root.folders, v.closed, v.done), (8000 + small * 4, small + 2, 2, 2, 0, true));
        assert!(v.kinds[0] >= 5000 && v.kinds[5] >= 3000);
        assert_eq!(v.kinds.iter().sum::<u64>(), v.scanned);
        let e = s.endings(0).unwrap();
        assert_eq!((e[0].ending.as_str(), e[0].files, e.len()), ("mp4", 1, 3));
        assert_eq!((e.iter().map(|e| e.size).sum::<u64>(), e.iter().map(|e| e.files).sum::<u64>()), (v.scanned, v.files));
        assert!(e.iter().all(|e| !e.about.is_empty()));
        // Nothing gets lost on any level, whatever is too small to be drawn.
        fn adds_up(b: &Block) {
            if b.what == "folder" {
                assert_eq!(b.inside.iter().map(|i| i.size).sum::<u64>(), b.size, "{}", b.name);
                if b.inside.iter().any(|i| i.what == "small") {
                    assert_eq!(b.inside.iter().map(|i| i.files).sum::<u64>(), b.files, "{}", b.name);
                }
                assert!(b.inside.is_sorted_by(|a, b| a.size >= b.size));
                b.inside.iter().for_each(adds_up);
            }
        }
        adds_up(&v.root);
        let inside = v.root.inside.iter().find(|b| b.what == "folder").unwrap().dir;
        assert_eq!(s.view(inside, 100).unwrap().path.last().unwrap().1, "in ż");
        assert!(s.list(inside).unwrap().iter().any(|b| b.what == "small" && b.files == 50));
        let big = s.biggest(0).unwrap();
        assert_eq!((big[0].name.as_str(), big[1].name.as_str(), big.len()), ("big.mp4", "ł.zip", BIGGEST));
        assert_eq!(s.place(big[1].dir, big[1].file).unwrap(), top.join(r"in ż\deep\ł.zip"));
        assert!(s.view(99, 100).is_none() && s.list(99).is_none() && s.biggest(99).is_none() && s.place(0, Some(99)).is_none());
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn this_page_can_never_change_a_file() {
        let code = include_str!("space.rs").split("#[cfg(test)]").next().unwrap();
        // It reaches the disk only through the module that can do nothing but look.
        for word in ["fs::", "{fs", "remove_", "OpenOptions", "File::", "Command", "unsafe", "use windows", "extern"] {
            assert!(!code.contains(word), "{word}");
        }
    }

    #[test]
    fn windows_and_programs_are_marked_all_the_way_down() {
        let top = std::env::temp_dir().join(format!("space-care-{}", std::process::id()));
        for d in ["Windows/System32", "Program Files/Game", "Users/me/AppData/Local", "Users/me/Videos", "Games/Windows", "odd_name/steam/steamapps/common", "Games/Mine/steamapps"] {
            fs::create_dir_all(top.join(d)).unwrap();
            fs::write(top.join(d).join("f.dat"), [0; 9]).unwrap();
        }
        fs::write(top.join("pagefile.sys"), [0; 9]).unwrap();
        let s = Scan::start(&top.to_string_lossy(), 0);
        finish(&s);
        let t = s.tree();
        let marked = |end: &str| (0..t.dirs.len() as u32).find(|&i| t.path(i).ends_with(end)).map(|i| (i, t.file(i, 0).care, t.folder(i).care)).unwrap();
        let (sys, a, b) = marked("Windows/System32");
        assert_eq!((a, b), (Care::Windows, Care::Windows));
        assert_eq!(marked("Program Files/Game").1, Care::Programs);
        assert_eq!(marked("AppData/Local").1, Care::Programs);
        let (videos, a, _) = marked("me/Videos");
        assert_eq!(a, Care::None);
        // A folder of that name elsewhere is the user's own.
        assert_eq!(marked("Games/Windows").1, Care::None);
        assert_eq!(marked("steamapps/common").1, Care::Programs);
        let at = |end: &str| (0..t.dirs.len() as u32).find(|&i| t.path(i).ends_with(end)).map(|i| t.folder(i).care).unwrap();
        assert_eq!((at("odd_name"), at("odd_name/steam"), at("Games/Mine"), at("Games")), (Care::Programs, Care::Programs, Care::Programs, Care::None));
        assert_eq!(t.file(0, 0).care, Care::Windows);
        drop(t);
        assert!(s.place(sys, None).is_none() && s.place(sys, Some(0)).is_none() && s.place(0, Some(0)).is_none());
        assert!(s.place(videos, Some(0)).is_some());
        // Copying a path is harmless, so it works everywhere.
        assert!(s.path(sys, Some(0)).unwrap().ends_with(r"\Windows\System32\f.dat"));
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn a_file_with_two_names_takes_its_space_once() {
        let top = std::env::temp_dir().join(format!("space-twice-{}", std::process::id()));
        fs::create_dir_all(top.join("b")).unwrap();
        fs::write(top.join("one.bin"), vec![7; 50_000]).unwrap();
        fs::hard_link(top.join("one.bin"), top.join("b/two.bin")).unwrap();
        let s = Scan::start(&top.to_string_lossy(), 0);
        finish(&s);
        let v = s.view(0, 100).unwrap();
        assert_eq!((v.root.length, v.files), (100_000, 2));
        assert!(v.scanned >= 50_000 && v.scanned < 80_000 && v.twice == v.scanned, "{} {}", v.scanned, v.twice);
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn a_missing_drive_ends_and_says_so() {
        let s = Scan::start(r"Q:\nothing\", 0);
        finish(&s);
        let v = s.view(0, 100).unwrap();
        assert_eq!((v.closed, v.files, v.root.inside.len()), (1, 0, 0));
    }

    #[test]
    #[ignore = "reads the real drive DRIVE, like C:\\"]
    fn real_drive_is_read() {
        let s = Scan::start(&std::env::var("DRIVE").unwrap(), 0);
        while s.tree().secs.is_none() && s.began.elapsed().as_secs() < 50 {
            thread::sleep(Duration::from_millis(100));
        }
        s.stop();
        let from = Instant::now();
        let v = s.view(0, 5000).unwrap();
        println!("twice {:.1} GB, length {:.1} GB", v.twice as f64 / 1e9, v.root.length as f64 / 1e9);
        println!("{} files, {} folders, {:.1} GB, {} closed, {:.1} s, done {}; view {} KB in {:?}", v.files, v.folders, v.scanned as f64 / 1e9, v.closed, v.secs, !v.now.is_empty() && s.tree().todo.is_empty(), serde_json::to_string(&v).unwrap().len() / 1000, from.elapsed());
        let from = Instant::now();
        s.biggest(0).unwrap();
        println!("biggest in {:?}", from.elapsed());
        let from = Instant::now();
        let e = s.endings(0).unwrap();
        println!("endings in {:?}", from.elapsed());
        e.iter().take(6).for_each(|e| println!("{:>8.1} GB .{} {}", e.size as f64 / 1e9, e.ending, e.about));
        v.root.inside.iter().take(8).for_each(|b| println!("{:>8.1} GB {}", b.size as f64 / 1e9, b.name));
    }
}
