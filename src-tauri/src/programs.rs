//! Closes running programs, politely or by force. What Windows can't live without is refused here, not only on the page.
use crate::core_temp::windows_of;
use crate::security::Proc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{GetProcessTimes, IsProcessCritical, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GW_OWNER, GetClassNameW, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};
use windows::core::BOOL;

/// Windows stops, signs out or goes black without these. `IsProcessCritical` knows some of them, but not all.
const WINDOWS: [&str; 16] = [
    "system", "registry", "secure system", "memory compression", "system idle process", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "dwm.exe",
    "fontdrvhost.exe", "sihost.exe",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    Windows,
    #[serde(rename = "self")]
    Own,
}

#[derive(Serialize)]
pub struct Running {
    #[serde(flatten)]
    proc: Proc,
    window: bool,
    keep: Option<Keep>,
}

/// A number alone isn't enough: Windows gives it to another program once this one is gone.
#[derive(Deserialize)]
pub struct Which {
    pid: u32,
    started: u64,
}

#[derive(Default, Serialize)]
pub struct Closed {
    closed: usize,
    asked: usize,
    problems: Vec<String>,
}

pub fn list(procs: Vec<Proc>) -> Vec<Running> {
    let open = with_windows();
    let own = own(&procs, std::process::id());
    procs
        .into_iter()
        .map(|proc| Running { window: open.contains(&proc.pid), keep: keep(&proc.name, proc.pid, &own), proc })
        .collect()
}

fn keep(name: &str, pid: u32, own: &HashSet<u32>) -> Option<Keep> {
    let name = name.to_lowercase();
    if own.contains(&pid) {
        Some(Keep::Own)
    } else {
        (pid <= 4 || WINDOWS.iter().any(|w| *w == name || w.strip_suffix(".exe") == Some(&name))).then_some(Keep::Windows)
    }
}

/// This app and everything it started, such as the part that draws its window.
fn own(procs: &[Proc], me: u32) -> HashSet<u32> {
    let parents: HashMap<u32, (u32, u64)> = procs.iter().filter_map(|p| Some((p.pid, (p.parent?, p.started)))).collect();
    let started: HashMap<u32, u64> = procs.iter().map(|p| (p.pid, p.started)).collect();
    let mine = |mut pid: u32| {
        // As deep as anything ever goes, so a circle of reused numbers ends too.
        for _ in 0..16 {
            if pid == me {
                return true;
            }
            match parents.get(&pid) {
                // A parent younger than its child only has the number of the real one.
                Some(&(parent, born)) if started.get(&parent).is_some_and(|&p| p <= born) => pid = parent,
                _ => return false,
            }
        }
        false
    };
    procs.iter().map(|p| p.pid).filter(|&p| mine(p)).chain([me]).collect()
}

/// Windows someone can see and close by hand.
fn real(window: HWND) -> bool {
    unsafe {
        let mut class = [0; 32];
        let n = GetClassNameW(window, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        // Closing the desktop or the taskbar asks to shut the PC down.
        IsWindowVisible(window).as_bool() && GetWindow(window, GW_OWNER).is_err() && GetWindowTextLengthW(window) > 0 && !["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class.as_str())
    }
}

fn with_windows() -> HashSet<u32> {
    extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        if real(window) {
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(window, Some(&mut pid));
                (*(list.0 as *mut HashSet<u32>)).insert(pid);
            }
        }
        true.into()
    }
    let mut all = HashSet::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all
}

const GONE: &str = "It is no longer running";

struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Process {
    fn open(which: &Which) -> Result<Self, String> {
        let p = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, which.pid) };
        let p = Self(p.map_err(|e| if e.code() == windows::Win32::Foundation::E_INVALIDARG { GONE.to_string() } else { "Windows doesn't allow closing it".into() })?);
        let [mut born, mut a, mut b, mut c] = [FILETIME::default(); 4];
        unsafe { GetProcessTimes(p.0, &mut born, &mut a, &mut b, &mut c) }.map_err(|e| e.message())?;
        // Counted in tenths of a microsecond from 1601.
        let born = ((u64::from(born.dwHighDateTime) << 32 | u64::from(born.dwLowDateTime)) / 10_000_000).saturating_sub(11_644_473_600);
        if born.abs_diff(which.started) > 1 { Err(GONE.into()) } else { Ok(p) }
    }

    fn critical(&self) -> bool {
        let mut yes = BOOL(0);
        // Not knowing counts as yes.
        unsafe { IsProcessCritical(self.0, &mut yes) }.is_err() || yes.as_bool()
    }

    fn ended(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
}

pub fn close(which: &[Which], force: bool) -> Closed {
    let mut done = Closed::default();
    let procs = match names() {
        Ok(all) => all,
        Err(e) => return Closed { problems: vec![e], ..done },
    };
    let own = own_now(&procs);
    let mut waiting = vec![];
    for w in which {
        let name = procs.get(&w.pid).map(|p| &p.1).ok_or(GONE.to_string());
        let result = name.and_then(|name| Ok((name, Process::open(w)?))).and_then(|(name, p)| match keep(name, w.pid, &own) {
            Some(Keep::Own) => Err("Ultimate Toolset can't close itself from here. Use its red button".into()),
            Some(Keep::Windows) => Err("Windows needs this one to work".into()),
            None if p.critical() => Err("Windows needs this one to work".into()),
            None if force => unsafe { TerminateProcess(p.0, 1) }.map(|_| p).map_err(|e| e.message()),
            None => {
                let windows: Vec<_> = windows_of(w.pid).into_iter().map(|w| w.0).filter(|&w| real(w)).collect();
                if windows.is_empty() {
                    return Err("It has no window to close".into());
                }
                windows.into_iter().try_for_each(|w| unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) }).map(|_| p).map_err(|e| e.message())
            }
        });
        match result {
            Ok(p) => waiting.push(p),
            Err(e) => done.problems.push(e),
        }
    }
    let begun = Instant::now();
    while !waiting.is_empty() && begun.elapsed() < Duration::from_secs(4) {
        let before = waiting.len();
        waiting.retain(|p| !p.ended(0));
        done.closed += before - waiting.len();
        sleep(Duration::from_millis(60));
    }
    done.asked = waiting.len();
    done.problems.sort();
    done.problems.dedup();
    done
}

/// Read again at the moment of closing: parent, name and start of everything that runs.
pub fn names() -> Result<HashMap<u32, (Option<u32>, String, u64)>, String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut s = System::new().map_err(|e| e.to_string())?;
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    Ok(s.processes().iter().map(|(pid, p)| (pid.as_u32(), (p.parent().map(|p| p.as_u32()), p.name().to_string_lossy().into_owned(), p.start_time()))).collect())
}

fn own_now(all: &HashMap<u32, (Option<u32>, String, u64)>) -> HashSet<u32> {
    let procs: Vec<_> = all.iter().map(|(&pid, (parent, name, started))| Proc::bare(pid, *parent, name, *started)).collect();
    own(&procs, std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn windows_and_this_app_are_kept() {
        let own = HashSet::from([10]);
        for name in ["csrss.exe", "CSRSS.EXE", "lsass", "svchost.exe", "Memory Compression", "Registry"] {
            assert_eq!(keep(name, 500, &own), Some(Keep::Windows), "{name}");
        }
        assert_eq!((keep("game.exe", 10, &own), keep("game.exe", 11, &own), keep("x", 4, &own)), (Some(Keep::Own), None, Some(Keep::Windows)));
        let p = |pid, parent, started| Proc::bare(pid, Some(parent), "x", started);
        // 4 says it came from 3, but 3 is younger and only has the same number.
        let all = [p(1, 0, 5), p(2, 1, 6), p(3, 2, 9), p(4, 3, 7), p(5, 6, 1), p(6, 5, 1)];
        assert_eq!(super::own(&all, 1), HashSet::from([1, 2, 3]));
    }

    #[test]
    fn only_the_program_that_was_meant_is_closed() {
        let mut child = Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        // Its parent is this test, so it would count as part of the app.
        let which = |started| Which { pid: child.id(), started };
        let started = names().unwrap()[&child.id()].2;
        assert_eq!(close(&[which(started)], true).problems.len(), 1);
        assert!(Process::open(&which(started - 60)).is_err());
        let p = Process::open(&which(started)).unwrap();
        assert!(!p.critical() && !p.ended(0));
        child.kill().unwrap();
        assert!(p.ended(2000));
        child.wait().unwrap();
    }
}
