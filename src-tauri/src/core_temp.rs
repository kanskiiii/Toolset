//! CPU temperature from the Core Temp program, which shares its readings while it runs.
//! Windows itself offers no CPU temperature without a driver, and Core Temp brings its own.
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Memory::{FILE_MAP_READ, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile};
use windows::Win32::System::Threading::{
    CreateProcessW, OpenProcess, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, STARTF_USESHOWWINDOW, STARTUPINFOW,
    TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{IsUserAnAdmin, NIF_GUID, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SW_HIDE, ShowWindow, WM_CLOSE,
};
use windows::core::{BOOL, GUID, PCWSTR, w};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

/// Core Temp's published CORE_TEMP_SHARED_DATA: 256 loads, 128 maximum temperatures, core count, CPU count,
/// 256 temperatures, 4 speeds and voltages, a 100-byte name, then two flags.
const SIZE: usize = 2686;
const TJ_MAX: usize = 1024;
const CORES: usize = 1536;
const CPUS: usize = 1540;
const TEMPS: usize = 1544;
const FAHRENHEIT: usize = 2684;
const BELOW_MAX: usize = 2685;

/// The hottest core in °C, or nothing when Core Temp is not running.
pub fn hottest() -> Option<f64> {
    let data = shared(w!("Global\\CoreTempMappingObject")).or_else(|| shared(w!("CoreTempMappingObject")))?;
    parse(&data)
}

/// The newer layout begins the same and adds the power of each processor.
const SIZE_EX: usize = 3716;
const HAS_POWER: usize = 2687;
const VERSION: usize = 2688;
const POWER: usize = 3204;

/// What the processor draws, for PCs whose Windows has no energy meter for it.
pub fn watts() -> Option<f64> {
    let data = shared::<SIZE_EX>(w!("Global\\CoreTempMappingObjectEx")).or_else(|| shared(w!("CoreTempMappingObjectEx")))?;
    parse_watts(&data)
}

fn parse_watts(d: &[u8; SIZE_EX]) -> Option<f64> {
    let word = |at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
    let cpus = Some(word(CPUS) as usize).filter(|n| (1..=128).contains(n) && word(VERSION) >= 2 && d[HAS_POWER] == 1)?;
    let w: f64 = (0..cpus).map(|i| f32::from_bits(word(POWER + i * 4)) as f64).sum();
    (0.5..=2000.0).contains(&w).then_some(w)
}

fn shared<const SIZE: usize>(name: PCWSTR) -> Option<[u8; SIZE]> {
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, SIZE);
        let data = (!view.Value.is_null()).then(|| {
            let copy = std::ptr::read_volatile(view.Value as *const [u8; SIZE]);
            let _ = UnmapViewOfFile(view);
            copy
        });
        let _ = CloseHandle(mapping);
        data
    }
}

fn parse(d: &[u8; SIZE]) -> Option<f64> {
    let word = |at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
    let (cores, cpus) = (word(CORES) as usize, word(CPUS) as usize);
    let count = cores.checked_mul(cpus).filter(|n| (1..=256).contains(n) && cpus <= 128)?;
    (0..count)
        .map(|i| {
            let mut t = f32::from_bits(word(TEMPS + i * 4)) as f64;
            // Core Temp can be set to show the distance to the maximum, and Fahrenheit.
            if d[BELOW_MAX] != 0 {
                t = word(TJ_MAX + i / cores * 4) as f64 - t;
            }
            if d[FAHRENHEIT] != 0 { (t - 32.0) / 1.8 } else { t }
        })
        .filter(|t| (1.0..=125.0).contains(t))
        .reduce(f64::max)
}

/// The installed program. Only administrators can change this record or the folder it names.
fn installed() -> Option<PathBuf> {
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY].into_iter().find_map(|view| {
        let key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{086D343F-8E78-4AFC-81AC-D6D414AFD8AC}_is1";
        let folder: String = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(key, KEY_READ | view).ok()?.get_value("InstallLocation").ok()?;
        Some(Path::new(&folder).join("Core Temp.exe")).filter(|p| p.is_absolute() && p.is_file())
    })
}

/// Core Temp running out of sight for this app. A copy the user opened is never touched.
#[derive(Default)]
pub struct Companion(Mutex<Option<u32>>);

impl Companion {
    pub fn start(&self) -> Result<(), String> {
        let mut ours = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if ours.is_some_and(running) || hottest().is_some() {
            return Ok(());
        }
        let exe = installed().ok_or("Core Temp isn't installed. It is free from alcpu.com")?;
        if !unsafe { IsUserAnAdmin() }.as_bool() {
            return Err("Core Temp needs administrator rights".into());
        }
        clear_stuck(&exe);
        if hottest().is_some() {
            return Ok(());
        }
        let pid = launch(&exe)?;
        *ours = Some(pid);
        thread::spawn(move || keep_hidden(pid));
        Ok(())
    }

    /// Asks it to close, so it can put its driver away. Ends it if it doesn't.
    pub fn stop(&self) {
        if let Some(pid) = self.0.lock().unwrap_or_else(|e| e.into_inner()).take() {
            close(pid);
        }
    }
}

fn close(pid: u32) {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) else { return };
        // An open message box has to go before the program itself can.
        let mut ended = false;
        for _ in 0..8 {
            for (window, _) in windows_of(pid) {
                let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            ended = WaitForSingleObject(process, 300) == WAIT_OBJECT_0;
            if ended {
                break;
            }
        }
        if !ended {
            let _ = TerminateProcess(process, 0);
            WaitForSingleObject(process, 1000);
        }
        let _ = CloseHandle(process);
    }
}

const MAIN_WINDOW: PCWSTR = w!("CORETEMP");

/// Only one Core Temp can run, so a hidden one that gives no readings would keep a working one from starting.
/// It gets time to begin first. One whose window can be seen belongs to the user and stays.
fn clear_stuck(exe: &Path) {
    let begun = Instant::now();
    while hottest().is_none() {
        let mut pid = 0;
        let Ok(window) = (unsafe { FindWindowW(MAIN_WINDOW, None) }) else { return };
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        if unsafe { IsWindowVisible(window) }.as_bool() || !crate::net::process_path(pid).is_some_and(|p| p.eq_ignore_ascii_case(&exe.to_string_lossy())) {
            return;
        }
        if begun.elapsed() > Duration::from_secs(5) {
            return close(pid);
        }
        sleep(Duration::from_millis(200));
    }
}

fn running(pid: u32) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let ended = WaitForSingleObject(process, 0) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        !ended
    }
}

fn launch(exe: &Path) -> Result<u32, String> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (program, folder) = (wide(exe), wide(exe.parent().unwrap_or(exe)));
    let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_USESHOWWINDOW, wShowWindow: SW_HIDE.0 as u16, ..Default::default() };
    let mut made = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(PCWSTR(program.as_ptr()), None, None, None, false, PROCESS_CREATION_FLAGS(0), None, PCWSTR(folder.as_ptr()), &start, &mut made)
            .map_err(|e| format!("Core Temp didn't start: {}", e.message().trim_end_matches('.')))?;
        let _ = CloseHandle(made.hThread);
        let _ = CloseHandle(made.hProcess);
    }
    Ok(made.dwProcessId)
}

/// It shows its window by itself while starting, so that is hidden again. Its questions and errors stay visible.
fn keep_hidden(pid: u32) {
    let (begun, mut ready, mut turn) = (Instant::now(), None, 0);
    while begun.elapsed() < Duration::from_secs(30) && ready.is_none_or(|t: Instant| t.elapsed() < Duration::from_secs(4)) {
        for (window, visible) in windows_of(pid) {
            if visible && is_main(window) {
                let _ = unsafe { ShowWindow(window, SW_HIDE) };
            }
        }
        turn += 1;
        if turn % 20 == 0 {
            clear_tray();
        }
        if ready.is_none() && hottest().is_some() {
            ready = Some(Instant::now());
        }
        sleep(Duration::from_millis(15));
    }
    // The numbers come back when Windows restarts its taskbar.
    while running(pid) {
        clear_tray();
        sleep(Duration::from_secs(5));
    }
}

fn is_main(window: HWND) -> bool {
    let mut name = [0; 16];
    let n = unsafe { GetClassNameW(window, &mut name) } as usize;
    name[..n] == *unsafe { MAIN_WINDOW.as_wide() }
}

/// Takes its numbers away from beside the clock, one for each core. Windows remembers the id of every icon it has shown.
/// Its own settings stay as they are, so a copy the user opens still has them.
fn clear_tray() -> usize {
    let Ok(all) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\NotifyIconSettings") else { return 0 };
    all.enum_keys()
        .flatten()
        .filter_map(|key| {
            let icon = all.open_subkey(key).ok()?;
            let program: String = icon.get_value("ExecutablePath").ok()?;
            let id: String = icon.get_value("IconGuid").ok()?;
            program.ends_with(r"\Core Temp.exe").then_some(id)
        })
        .filter_map(|id| GUID::try_from(id.trim_matches(['{', '}'])).ok())
        .filter(|&id| {
            let icon = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, uFlags: NIF_GUID, guidItem: id, ..Default::default() };
            unsafe { Shell_NotifyIconW(NIM_DELETE, &icon) }.as_bool()
        })
        .count()
}

/// The top windows of a program, and whether each can be seen.
pub fn windows_of(pid: u32) -> Vec<(HWND, bool)> {
    extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        let (pid, found) = unsafe { &mut *(list.0 as *mut (u32, Vec<(HWND, bool)>)) };
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
        if owner == *pid {
            found.push((window, unsafe { IsWindowVisible(window) }.as_bool()));
        }
        true.into()
    }
    let mut state = (pid, Vec::new());
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut state as *mut _ as isize)) };
    state.1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(temps: &[f32], max: u32, fahrenheit: bool, below: bool) -> [u8; SIZE] {
        let mut d = [0; SIZE];
        let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(TJ_MAX, max);
        put(CORES, temps.len() as u32);
        put(CPUS, 1);
        temps.iter().enumerate().for_each(|(i, t)| put(TEMPS + i * 4, t.to_bits()));
        (d[FAHRENHEIT], d[BELOW_MAX]) = (fahrenheit as u8, below as u8);
        d
    }

    #[test]
    fn finds_the_hottest_core_in_every_display_mode() {
        assert_eq!(parse(&data(&[41.0, 57.0, 50.0], 100, false, false)), Some(57.0));
        assert_eq!(parse(&data(&[59.0, 43.0], 100, false, true)), Some(57.0));
        assert_eq!(parse(&data(&[122.0, 140.0], 212, true, false)), Some(60.0));
        assert_eq!(parse(&data(&[72.0, 90.0], 212, true, true)), Some(60.0));
    }

    #[test]
    fn empty_or_broken_data_gives_no_reading() {
        assert_eq!(parse(&[0; SIZE]), None);
        assert_eq!(parse(&[255; SIZE]), None);
        assert_eq!(parse(&data(&[0.0, f32::NAN, 900.0], 100, false, false)), None);
    }

    #[test]
    fn power_is_read_only_when_core_temp_offers_it() {
        let mut d = [0u8; SIZE_EX];
        assert_eq!(parse_watts(&d), None);
        (d[CPUS], d[HAS_POWER], d[VERSION]) = (1, 1, 2);
        assert_eq!(parse_watts(&d), None, "0 W is no reading");
        d[POWER..POWER + 4].copy_from_slice(&65.5f32.to_le_bytes());
        assert_eq!(parse_watts(&d), Some(65.5));
        d[VERSION] = 1;
        assert_eq!(parse_watts(&d), None);
        assert_eq!(parse_watts(&[255; SIZE_EX]), None);
    }

    #[test]
    #[ignore = "needs Core Temp running"]
    fn numbers_leave_the_tray() {
        println!("removed {}, still reads {:?}", clear_tray(), hottest());
        assert_eq!(clear_tray(), 0);
    }

    #[test]
    #[ignore = "needs Core Temp running"]
    fn live() {
        let d: [u8; SIZE] = shared(w!("Global\\CoreTempMappingObject")).or_else(|| shared(w!("CoreTempMappingObject"))).expect("Core Temp is not running");
        println!("power {:?}", watts());
        println!("{} | {} cores | hottest {:?}", String::from_utf8_lossy(&d[2584..2684]).trim_matches('\0'), d[CORES], parse(&d));
    }

    /// Needs Core Temp closed, and no administrator rights: without them its driver fails and it gets stuck on that message.
    #[test]
    #[ignore = "needs Core Temp installed"]
    fn a_stuck_copy_is_closed_and_its_error_can_be_seen() {
        assert!(!unsafe { IsUserAnAdmin() }.as_bool() && hottest().is_none());
        assert!(Companion::default().start().is_err(), "it must not start without administrator rights");
        unsafe { std::env::set_var("__COMPAT_LAYER", "RunAsInvoker") };
        let exe = installed().unwrap();
        let pid = launch(&exe).unwrap();
        thread::spawn(move || keep_hidden(pid));
        sleep(Duration::from_secs(4));
        let seen: Vec<bool> = windows_of(pid).iter().filter(|w| w.1).map(|w| is_main(w.0)).collect();
        clear_stuck(&exe);
        assert_eq!((seen, running(pid)), (vec![false], false));
    }

    /// Needs administrator rights and Core Temp closed. Writes what it saw beside the log given in TOOLSET_LOG.
    #[test]
    #[ignore]
    fn admin_core_temp_comes_and_goes_unseen() {
        assert_eq!(hottest(), None, "close Core Temp first");
        let (c, begun) = (Companion::default(), Instant::now());
        c.start().unwrap();
        let pid = c.0.lock().unwrap().unwrap();
        let (mut seen, mut temp) = (Vec::new(), None);
        while begun.elapsed() < Duration::from_secs(8) {
            if windows_of(pid).iter().any(|w| w.1) {
                seen.push(begun.elapsed().as_millis());
            }
            temp = temp.or_else(|| hottest().map(|t| (t, begun.elapsed().as_millis())));
            sleep(Duration::from_millis(5));
        }
        let names: Vec<_> = windows_of(pid)
            .into_iter()
            .map(|(w, visible)| {
                let mut b = [0u16; 128];
                let mut read = |f: unsafe fn(HWND, &mut [u16]) -> i32| {
                    let n = unsafe { f(w, &mut b) } as usize;
                    String::from_utf16_lossy(&b[..n])
                };
                (read(windows::Win32::UI::WindowsAndMessaging::GetWindowTextW), read(windows::Win32::UI::WindowsAndMessaging::GetClassNameW), visible)
            })
            .collect();
        let mut words: Vec<String> = Vec::new();
        for (w, _) in windows_of(pid).iter().filter(|w| w.1) {
            extern "system" fn each(w: HWND, list: LPARAM) -> BOOL {
                let mut b = [0u16; 600];
                let mut n = 0;
                let to = windows::Win32::UI::WindowsAndMessaging::SMTO_ABORTIFHUNG;
                unsafe { windows::Win32::UI::WindowsAndMessaging::SendMessageTimeoutW(w, 0x000D, WPARAM(600), LPARAM(b.as_mut_ptr() as isize), to, 500, Some(&mut n)) };
                unsafe { &mut *(list.0 as *mut Vec<String>) }.push(String::from_utf16_lossy(&b[..n.min(600)]));
                true.into()
            }
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::EnumChildWindows(Some(*w), Some(each), LPARAM(&mut words as *mut _ as isize)) };
        }
        let closing = Instant::now();
        c.stop();
        let report = format!("temperature {temp:?}\nseen {} times, first {:?}\nwindows {names:?}\nwords {words:?}\nclosed {} in {} ms\n", seen.len(), seen.first(), !running(pid), closing.elapsed().as_millis());
        std::fs::write(std::env::var("TOOLSET_LOG").unwrap(), &report).unwrap();
        assert!(temp.is_some() && !running(pid), "{report}");
    }
}
