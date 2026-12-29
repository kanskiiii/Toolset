//! Programs that Windows starts by itself: registry entries, startup folders, services and scheduled tasks.
use crate::firewall::part_of_windows;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub name: String,
    pub place: &'static str,
    pub command: String,
    pub path: Option<String>,
    pub on: bool,
    /// The file belongs to Windows itself.
    pub windows: bool,
}

impl Entry {
    fn new(name: String, place: &'static str, command: String, on: bool) -> Self {
        let path = program_in(&command);
        Self { name, place, windows: path.as_deref().is_some_and(part_of_windows), command, path, on }
    }

    pub fn key(&self) -> String {
        format!("{}|{}", self.place, self.name)
    }
}

/// %NAME% becomes its value. An unknown name stays as it is.
fn expand(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out += before;
        match after.split_once('%') {
            Some((name, tail)) if !name.is_empty() && !name.contains(' ') => {
                out += &std::env::var(name).unwrap_or_else(|_| format!("%{name}%"));
                rest = tail;
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

/// The program file in a command line, with or without quotes around it.
fn program_in(command: &str) -> Option<String> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut line = expand(command.trim());
    if let Some(rest) = line.strip_prefix(r"\??\") {
        line = rest.into();
    }
    // Windows accepts these short forms for its own services.
    for short in [r"\SystemRoot\", r"System32\", r"system32\"] {
        if let Some(rest) = line.strip_prefix(short) {
            let folder = if short.starts_with('\\') { String::new() } else { r"System32\".into() };
            line = format!(r"{root}\{folder}{rest}");
        }
    }
    if let Some(quoted) = line.strip_prefix('"') {
        return quoted.split('"').next().filter(|p| !p.is_empty()).map(String::from);
    }
    // Without quotes a path may hold spaces, so the shortest start that is a real file wins.
    let ends = line.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).chain([line.len()]);
    for end in ends {
        for candidate in [line[..end].to_string(), format!("{}.exe", &line[..end])] {
            if Path::new(&candidate).is_absolute() && Path::new(&candidate).is_file() {
                return Some(candidate);
            }
        }
    }
    // The file is gone, so the best guess is everything up to its ending.
    if let Some(end) = line.to_ascii_lowercase().find(".exe").filter(|_| line.get(1..3) == Some(":\\")) {
        return Some(line[..end + 4].to_string());
    }
    let first = line.split(' ').next()?;
    [format!(r"{root}\System32\{first}"), format!(r"{root}\System32\{first}.exe"), format!(r"{root}\{first}")]
        .into_iter()
        .find(|p| Path::new(p).is_file())
        .or_else(|| Path::new(first).is_absolute().then(|| first.to_string()))
}

/// Task Manager keeps its on and off switch here: an odd first byte means off.
fn approved(root: &RegKey, folder: &str, name: &str) -> bool {
    root.open_subkey(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{folder}"))
        .and_then(|k| k.get_raw_value(name))
        .map_or(true, |v| v.bytes.first().is_none_or(|b| b & 1 == 0))
}

fn registry(list: &mut Vec<Entry>) {
    let (user, all) = (RegKey::predef(HKEY_CURRENT_USER), RegKey::predef(HKEY_LOCAL_MACHINE));
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let places = [
        (&user, run.to_string(), "Run", "Your sign-in"),
        (&user, format!("{run}Once"), "", "Your next sign-in"),
        (&all, run.to_string(), "Run", "Every sign-in"),
        (&all, format!("{run}Once"), "", "Next sign-in"),
        (&all, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run".into(), "Run32", "Every sign-in, 32-bit"),
    ];
    for (root, path, folder, place) in places {
        let Ok(key) = root.open_subkey(path) else { continue };
        for (name, _) in key.enum_values().flatten() {
            if let Ok(command) = key.get_value::<String, _>(&name) {
                let on = folder.is_empty() || approved(root, folder, &name);
                list.push(Entry::new(name, place, command, on));
            }
        }
    }
}

fn folders(list: &mut Vec<Entry>) {
    let tail = r"Microsoft\Windows\Start Menu\Programs\Startup";
    let (user, all) = (RegKey::predef(HKEY_CURRENT_USER), RegKey::predef(HKEY_LOCAL_MACHINE));
    for (base, root, place) in [("APPDATA", user, "Your startup folder"), ("ProgramData", all, "Everyone's startup folder")] {
        let Ok(base) = std::env::var(base) else { continue };
        for file in fs::read_dir(Path::new(&base).join(tail)).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().to_string();
            if name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let on = approved(&root, "StartupFolder", &name);
            let full = file.path().display().to_string();
            list.push(Entry { name, place, path: Some(full.clone()), command: full, on, windows: false });
        }
    }
}

fn services(list: &mut Vec<Entry>) {
    let Ok(all) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Services") else { return };
    for name in all.enum_keys().flatten() {
        let Ok(key) = all.open_subkey(&name) else { continue };
        let number = |n: &str| key.get_value::<u32, _>(n).unwrap_or(0);
        // Starts by itself, and is a program rather than a driver.
        if number("Start") != 2 || number("Type") & 0x30 == 0 {
            continue;
        }
        let Ok(image) = key.get_value::<String, _>("ImagePath") else { continue };
        // Services that share a Windows host are really the file named here.
        let library = key.open_subkey("Parameters").and_then(|p| p.get_value::<String, _>("ServiceDll")).ok();
        list.push(Entry::new(name, "Service", library.unwrap_or(image), true));
    }
}

fn text_of(bytes: &[u8]) -> String {
    match bytes {
        [0xff, 0xfe, rest @ ..] => {
            String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        }
        _ => String::from_utf8_lossy(bytes).into(),
    }
}

/// The command of a task that runs when the PC starts or someone signs in, and whether it is on.
fn task(xml: &str) -> Option<(String, bool)> {
    if !xml.contains("<LogonTrigger") && !xml.contains("<BootTrigger") {
        return None;
    }
    let inside = |text: &str, tag: &str| {
        Some(text.split_once(&format!("<{tag}>"))?.1.split_once(&format!("</{tag}>"))?.0.trim().to_string())
    };
    let plain = |s: String| s.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&apos;", "'").replace("&amp;", "&");
    let command = plain(inside(xml, "Command")?);
    let quoted = if command.starts_with('"') { command } else { format!("\"{command}\"") };
    let line = match inside(xml, "Arguments") {
        Some(a) => format!("{quoted} {}", plain(a)),
        None => quoted,
    };
    let settings = xml.split_once("<Settings>").map_or("", |s| s.1);
    Some((line, inside(settings, "Enabled").as_deref() != Some("false")))
}

fn tasks(list: &mut Vec<Entry>) {
    let Ok(root) = std::env::var("SystemRoot") else { return };
    let base = PathBuf::from(format!(r"{root}\System32\Tasks"));
    let mut folders = vec![base.clone()];
    while let Some(folder) = folders.pop() {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = file.path();
            if path.is_dir() {
                folders.push(path);
            } else if let Some((line, on)) = fs::read(&path).ok().and_then(|b| task(&text_of(&b))) {
                let name = path.strip_prefix(&base).unwrap_or(&path).display().to_string();
                let mut e = Entry::new(name, "Scheduled task", line, on);
                // A bare file name in quotes still means Windows' own folder.
                if e.path.as_deref().is_some_and(|p| !Path::new(p).is_absolute()) {
                    e.path = e.path.as_deref().and_then(program_in);
                    e.windows = e.path.as_deref().is_some_and(part_of_windows);
                }
                list.push(e);
            }
        }
    }
}

pub fn read() -> Vec<Entry> {
    let mut list = vec![];
    registry(&mut list);
    folders(&mut list);
    services(&mut list);
    tasks(&mut list);
    list.sort_by_key(|e| (e.windows, e.name.to_lowercase()));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program_in_a_command() {
        let root = std::env::var("SystemRoot").unwrap();
        let cmd = format!(r"{root}\System32\cmd.exe");
        let same = |a: Option<String>| a.unwrap().eq_ignore_ascii_case(&cmd);
        assert!(same(program_in(&format!("\"{cmd}\" /c x"))));
        assert!(same(program_in(&format!("{cmd} /c x"))));
        assert!(same(program_in(r"%SystemRoot%\System32\cmd.exe /c")));
        assert!(same(program_in(r"\SystemRoot\System32\cmd.exe")));
        assert!(same(program_in(r"system32\cmd.exe -k")));
        assert!(same(program_in("cmd /c x")));
        assert_eq!(program_in("\"C:\\My App\\a b.exe\" -x").unwrap(), r"C:\My App\a b.exe");
        assert_eq!(program_in(r"C:\Gone Folder\my app.exe --x").unwrap(), r"C:\Gone Folder\my app.exe");
        assert_eq!(expand("50% of %NOT_A_NAME% x"), "50% of %NOT_A_NAME% x");
    }

    #[test]
    fn only_tasks_that_start_by_themselves_count() {
        let xml = |trigger: &str, on: &str| {
            format!("<Task><Triggers><{trigger}><Enabled>true</Enabled></{trigger}></Triggers><Settings><Enabled>{on}</Enabled></Settings><Actions><Exec><Command>C:\\A &amp; B\\a.exe</Command><Arguments>-x</Arguments></Exec></Actions></Task>")
        };
        assert_eq!(task(&xml("LogonTrigger", "true")), Some(("\"C:\\A & B\\a.exe\" -x".into(), true)));
        assert_eq!(task(&xml("BootTrigger", "false")).unwrap().1, false);
        assert_eq!(task(&xml("CalendarTrigger", "true")), None);
        let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain("<a>ż".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(text_of(&utf16), "<a>ż");
    }

    #[test]
    #[ignore = "lists what starts on this PC"]
    fn live() {
        let all = read();
        for e in all.iter().filter(|e| !e.windows) {
            println!("{} | {} | on {} | {:?}", e.place, e.name, e.on, e.path);
        }
        println!("{} in all, {} without a file: {:?}", all.len(), all.iter().filter(|e| e.path.is_none()).count(), all.iter().filter(|e| e.path.is_none()).map(|e| &e.command).take(8).collect::<Vec<_>>());
    }
}
