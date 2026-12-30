//! Coolers and small screens that hang on USB, and what each of them wants to hear.
//!
//! Known from OpenLinkHub, lian-li-linux, thermalright-trcc-linux, liquidctl, camless, deepcool-digital-linux, DeepRust, deepcool-lcd,
//! thermaltake-lcd-linux, hongtai-panel and turing-smart-screen-python. Only pictures and readings are sent. Nothing here touches
//! pumps, fans or a device's permanent memory.
use crate::board_lights::{caps, exchange, interfaces, open_for_messages, set_feature};
use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Devices::Communication::{COMMTIMEOUTS, DCB, GetCommState, SetCommState, SetCommTimeouts};
use windows::Win32::Devices::DeviceAndDriverInstallation::{CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS};
use windows::Win32::Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_GetProductString};
use windows::Win32::Devices::Usb::{PIPE_TRANSFER_TIMEOUT, WINUSB_INTERFACE_HANDLE, WinUsb_Free, WinUsb_Initialize, WinUsb_ReadPipe, WinUsb_SetPipePolicy, WinUsb_WritePipe};
use windows::Win32::Foundation::HANDLE;
use windows::core::{GUID, PCWSTR};
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Whether it hangs on the iCUE LINK hub's own USB line.
    Corsair { link: bool },
    LianLi,
    Thermalright,
    /// The larger ones, which take pictures over a line of their own.
    ThermalrightBulk,
    Thermaltake,
    Kraken(Picture),
    DeepCoolLm,
    LovingCool,
    /// A small screen for inside the case, sold under many names.
    CaseScreen,
    Digits(Digits),
}

impl Kind {
    pub fn numbers(self) -> bool {
        matches!(self, Kind::Digits(_))
    }
}

/// How a Kraken wants its pictures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picture {
    Q565,
    Bgr,
    Rgb565,
}

/// DeepCool's coolers with digits. The older ones get digits, the newer ones a list of readings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Digits {
    Ak,
    Ls,
    Ag,
    /// Two rows, for the processor and the graphics card.
    Ch,
    Ld,
    /// The number of its family.
    List(u8),
}

use Digits::*;
const HID: [(&str, &str, Kind); 43] = [
    ("vid_1b1c&pid_0c4e", "Corsair iCUE LINK LCD", Kind::Corsair { link: true }),
    ("vid_1b1c&pid_0c43", "Corsair XD5 LCD", Kind::Corsair { link: true }),
    ("vid_1b1c&pid_0c39", "Corsair Elite LCD", Kind::Corsair { link: false }),
    ("vid_1b1c&pid_0c33", "Corsair Elite LCD", Kind::Corsair { link: false }),
    ("vid_1b1c&pid_0c42", "Corsair XC7 LCD", Kind::Corsair { link: false }),
    ("vid_1b1c&pid_0c57", "Corsair Nautilus LCD", Kind::Corsair { link: false }),
    ("vid_1b1c&pid_0c55", "Corsair Nautilus LCD", Kind::Corsair { link: false }),
    ("vid_0416&pid_7391", "Lian Li Galahad II LCD", Kind::LianLi),
    ("vid_0416&pid_7395", "Lian Li Galahad II Vision", Kind::LianLi),
    ("vid_0416&pid_7398", "Lian Li HydroShift LCD", Kind::LianLi),
    ("vid_0416&pid_7399", "Lian Li HydroShift LCD", Kind::LianLi),
    ("vid_0416&pid_739a", "Lian Li HydroShift LCD", Kind::LianLi),
    ("vid_0416&pid_5302", "Thermalright screen", Kind::Thermalright),
    ("vid_264a&pid_2328", "Thermaltake LCD cooler", Kind::Thermaltake),
    ("vid_3633&pid_0001", "DeepCool AK400 Digital", Kind::Digits(Ak)),
    ("vid_3633&pid_0002", "DeepCool AK620 Digital", Kind::Digits(Ak)),
    ("vid_3633&pid_0003", "DeepCool AK500 Digital", Kind::Digits(Ak)),
    ("vid_3633&pid_0004", "DeepCool AK500S Digital", Kind::Digits(Ak)),
    ("vid_3633&pid_0005", "DeepCool CH Digital case", Kind::Digits(Ch)),
    ("vid_3633&pid_0007", "DeepCool Morpheus case", Kind::Digits(Ch)),
    ("vid_3633&pid_0015", "DeepCool CH Digital case", Kind::Digits(Ch)),
    ("vid_3633&pid_0006", "DeepCool LS Digital", Kind::Digits(Ls)),
    ("vid_3633&pid_0008", "DeepCool AG Digital", Kind::Digits(Ag)),
    ("vid_3633&pid_000a", "DeepCool LD Digital", Kind::Digits(Ld)),
    ("vid_3633&pid_000d", "DeepCool LQ Digital", Kind::Digits(List(8))),
    ("vid_3633&pid_000f", "DeepCool LQ Digital", Kind::Digits(List(8))),
    ("vid_3633&pid_001f", "DeepCool AK G2 Digital", Kind::Digits(List(8))),
    ("vid_3633&pid_0029", "DeepCool AK G2 Digital", Kind::Digits(List(8))),
    ("vid_3633&pid_002a", "DeepCool AK G2 Digital", Kind::Digits(List(8))),
    ("vid_3633&pid_002b", "DeepCool AK G2 Digital", Kind::Digits(List(8))),
    ("vid_3633&pid_002c", "DeepCool AK G2 Digital", Kind::Digits(List(8))),
    ("vid_3633&pid_0010", "DeepCool AK400 Digital Pro", Kind::Digits(List(2))),
    ("vid_3633&pid_0011", "DeepCool AK500 Digital Pro", Kind::Digits(List(4))),
    ("vid_3633&pid_0012", "DeepCool AK620 Digital Pro", Kind::Digits(List(4))),
    ("vid_3633&pid_0013", "DeepCool CH170 Digital case", Kind::Digits(List(6))),
    ("vid_3633&pid_0016", "DeepCool CH270 Digital case", Kind::Digits(List(6))),
    ("vid_3633&pid_001b", "DeepCool CH160 Digital case", Kind::Digits(List(6))),
    ("vid_3633&pid_001c", "DeepCool CH760 Digital case", Kind::Digits(List(6))),
    ("vid_3633&pid_0020", "DeepCool CH690 Digital case", Kind::Digits(List(6))),
    ("vid_1e71&pid_3012", "NZXT Kraken Elite", Kind::Kraken(Picture::Q565)),
    ("vid_1e71&pid_3014", "NZXT Kraken Plus", Kind::Kraken(Picture::Q565)),
    ("vid_1e71&pid_300c", "NZXT Kraken Elite 2023", Kind::Kraken(Picture::Bgr)),
    ("vid_1e71&pid_300e", "NZXT Kraken 2023", Kind::Kraken(Picture::Rgb565)),
];
/// These need a driver of the maker's program, which gives them a name of their own in Windows.
const BULK: [(&str, &str, Kind); 2] = [("vid_87ad&pid_70db", "Thermalright Vision", Kind::ThermalrightBulk), ("vid_3633&pid_0026", "DeepCool LM LCD", Kind::DeepCoolLm)];
const SERIAL: [(&str, &str, Kind); 2] = [("vid_33c3&pid_7791", "LovingCool screen", Kind::LovingCool), ("vid_1a86&pid_5722", "USB case screen", Kind::CaseScreen)];
/// Coolers with a screen nobody outside their maker can talk to yet.
const CLOSED: [(&str, &str); 11] = [
    ("vid_1e71&pid_3008", "NZXT Kraken Z"),
    ("vid_0db0&pid_b130", "MSI Coreliquid"),
    ("vid_0db0&pid_ca00", "MSI Coreliquid"),
    ("vid_0db0&pid_ca02", "MSI Coreliquid"),
    ("vid_0b05&pid_1988", "Asus Ryujin II"),
    ("vid_0b05&pid_1bcb", "Asus Ryujin III"),
    ("vid_0b05&pid_1aa2", "Asus Ryujin III"),
    ("vid_0b05&pid_1ade", "Asus Ryujin III"),
    ("vid_0b05&pid_1ada", "Asus Ryujin III"),
    ("vid_3633&pid_000c", "DeepCool LP"),
    ("vid_0416&pid_8001", "Thermalright Digital"),
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Jpeg,
    /// Two bytes for each dot, column after column.
    Rgb565,
    /// The same, row after row.
    Rows,
    /// Three bytes for each dot, blue first.
    Bgr,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    pub format: Format,
    /// How many bytes a JPEG may have.
    pub most: usize,
}

impl Shape {
    const fn new(width: u32, height: u32, format: Format) -> Self {
        Self { width, height, format, most: 440_000 }
    }
}
const SQUARE: Shape = Shape::new(480, 480, Format::Jpeg);

/// What a cooler with digits shows.
#[derive(Clone, Debug, Default)]
pub struct Numbers {
    pub usage: f64,
    pub temp: Option<f64>,
    pub mhz: f64,
    pub watts: Option<f64>,
    pub gpu_usage: f64,
    pub gpu_temp: Option<f64>,
    pub gpu_mhz: f64,
    pub gpu_watts: Option<f64>,
}

pub struct Found {
    pub id: String,
    pub name: &'static str,
    pub kind: Kind,
}

fn names_of(guid: &GUID) -> Vec<String> {
    let mut size = 0;
    unsafe {
        if CM_Get_Device_Interface_List_SizeW(&mut size, guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        let mut names = vec![0u16; size as usize];
        if CM_Get_Device_Interface_ListW(guid, PCWSTR::null(), &mut names, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        names.split(|&c| c == 0).filter(|n| !n.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

/// Doors that Windows' general USB driver opened. Each device chose its own number for them, which the registry knows.
fn bulk_names(part: &str) -> Vec<String> {
    let Ok(usb) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Enum\USB") else { return vec![] };
    let mut guids: Vec<GUID> = vec![];
    for device in usb.enum_keys().flatten().filter(|k| k.to_ascii_lowercase().starts_with(part)) {
        let Ok(key) = usb.open_subkey(&device) else { continue };
        for one in key.enum_keys().flatten() {
            let Ok(about) = key.open_subkey(format!(r"{one}\Device Parameters")) else { continue };
            let list: Vec<String> = about.get_value("DeviceInterfaceGUIDs").or_else(|_| about.get_value::<String, _>("DeviceInterfaceGUID").map(|g| vec![g])).unwrap_or_default();
            guids.extend(list.iter().filter_map(|g| GUID::try_from(g.trim_matches(['{', '}'])).ok()));
        }
    }
    guids.sort_by_key(GUID::to_u128);
    guids.dedup();
    guids.iter().flat_map(names_of).filter(|n| n.to_ascii_lowercase().contains(part)).collect()
}

const SERIAL_PORTS: GUID = GUID::from_u128(0x86e0d1e0_8089_11d0_9ce4_08003e301f73);

pub fn find() -> Vec<Found> {
    let mut all: Vec<Found> = vec![];
    for name in interfaces() {
        let low = name.to_ascii_lowercase();
        let Some(&(_, title, kind)) = HID.iter().find(|m| low.contains(m.0)) else { continue };
        // Among everything a cooler calls itself, only the one that takes pictures has long messages.
        let long = match kind {
            Kind::Digits(_) | Kind::Kraken(_) => 64,
            Kind::Thermalright => 512,
            _ => 1024,
        };
        let longest = || Some(caps(&open_for_messages(&name).ok()?)?.OutputReportByteLength);
        if longest().is_some_and(|n| n >= long) {
            all.push(Found { id: name, name: title, kind });
        }
    }
    for (part, title, kind) in BULK {
        all.extend(bulk_names(part).into_iter().map(|id| Found { id, name: title, kind }));
    }
    for id in names_of(&SERIAL_PORTS) {
        let low = id.to_ascii_lowercase();
        if let Some(&(_, title, kind)) = SERIAL.iter().find(|m| low.contains(m.0)) {
            all.push(Found { id, name: title, kind });
        }
    }
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

/// What is connected but can't be used.
pub fn closed() -> Vec<&'static str> {
    let names: Vec<_> = interfaces().iter().map(|n| n.to_ascii_lowercase()).collect();
    let mut all: Vec<_> = CLOSED.iter().filter(|c| names.iter().any(|n| n.contains(c.0))).map(|c| c.1).collect();
    all.dedup();
    all
}

/// Any Kraken with a screen, which NZXT's own program can show a page on.
pub fn kraken() -> bool {
    interfaces().iter().any(|n| ["3008", "300c", "300e", "3012", "3014"].iter().any(|p| n.to_ascii_lowercase().contains(&format!("vid_1e71&pid_{p}"))))
}

/// A line for large pieces, through Windows' general USB driver.
struct Bulk(WINUSB_INTERFACE_HANDLE, #[allow(dead_code, reason = "keeps the device open")] File);
// Only one thread at a time has it, and Windows doesn't mind which.
unsafe impl Send for Bulk {}

impl Drop for Bulk {
    fn drop(&mut self) {
        unsafe {
            let _ = WinUsb_Free(self.0);
        }
    }
}

impl Bulk {
    fn open(name: &str, pipes: &[u8]) -> Result<Self, String> {
        let file = open_for_messages(name).map_err(|_| BUSY)?;
        let mut line = WINUSB_INTERFACE_HANDLE::default();
        unsafe { WinUsb_Initialize(HANDLE(file.as_raw_handle()), &mut line) }.map_err(|_| BUSY)?;
        let me = Self(line, file);
        for &pipe in pipes {
            let patience = 1500u32;
            unsafe { WinUsb_SetPipePolicy(me.0, pipe, PIPE_TRANSFER_TIMEOUT, 4, (&raw const patience).cast()) }.map_err(refused)?;
        }
        Ok(me)
    }

    fn send(&self, pipe: u8, data: &[u8]) -> Result<(), String> {
        let mut n = 0;
        unsafe { WinUsb_WritePipe(self.0, pipe, data, Some(&mut n), None) }.map_err(refused)?;
        if n as usize == data.len() { Ok(()) } else { Err("The screen took only a part of the picture".into()) }
    }

    fn hear(&self, pipe: u8, answer: &mut [u8]) -> Result<usize, String> {
        let mut n = 0;
        unsafe { WinUsb_ReadPipe(self.0, pipe, Some(answer), Some(&mut n), None) }.map_err(refused)?;
        Ok(n as usize)
    }
}

const BUSY: &str = "The screen doesn't answer. Close the cooler's own program, such as iCUE, L-Connect or NZXT CAM";

fn refused(e: windows::core::Error) -> String {
    format!("The screen didn't accept a message: {}", e.message())
}

enum Line {
    Hid(File),
    Bulk(Bulk),
    Serial(File),
}

pub struct Usb {
    line: Line,
    /// Where a Kraken takes its orders, and where a Thermaltake keeps its settings.
    side: Option<File>,
    pub shape: Shape,
    kind: Kind,
    first: bool,
    /// The picture that is on it now, and when it last heard from the app.
    past: Vec<u8>,
    heard: Instant,
}

const MAGIC: [u8; 4] = [0xDA, 0xDB, 0xDC, 0xDD];
const BULK_MAGIC: [u8; 4] = [0x12, 0x34, 0x56, 0x78];

/// What size a Thermalright screen says it has. Others exist, but their format isn't known well enough to send it.
fn thermalright(answer: &[u8]) -> Option<Shape> {
    if answer.get(..4)? != MAGIC {
        return None;
    }
    match answer.get(5)? {
        50..=53 | 58 => Some(Shape::new(320, 240, Format::Rgb565)),
        54 if answer[4] != 4 => Some(Shape::new(360, 360, Format::Jpeg)),
        72 => Some(SQUARE),
        _ => None,
    }
}

/// The same for the larger ones.
fn thermalright_bulk(answer: &[u8]) -> Option<Shape> {
    let (width, height) = match *answer.get(24)? {
        // Nobody is there, or it wants another kind of picture.
        0 | 5 | 32 | 50 => return None,
        7 | 14 => (640, 480),
        9 | 11 | 20 => (854, 480),
        10 | 16 => (960, 540),
        12 => (800, 480),
        13 | 17 | 18 => (960, 320),
        15 | 63..=69 => return None,
        _ => (480, 480),
    };
    Some(Shape::new(width, height, Format::Jpeg))
}

fn plain(name: &str) -> Option<File> {
    OpenOptions::new().read(true).write(true).share_mode(3).open(name).ok()
}

fn product(file: &File) -> String {
    let mut text = [0u16; 128];
    unsafe { HidD_GetProductString(HANDLE(file.as_raw_handle()), text.as_mut_ptr().cast(), 256) };
    String::from_utf16_lossy(text.split(|&c| c == 0).next().unwrap_or_default())
}

fn serial_line(name: &str) -> Option<File> {
    let file = OpenOptions::new().read(true).write(true).open(name).ok()?;
    let port = HANDLE(file.as_raw_handle());
    unsafe {
        let mut how = DCB { DCBlength: size_of::<DCB>() as u32, ..Default::default() };
        GetCommState(port, &mut how).ok()?;
        (how.BaudRate, how.ByteSize) = (115_200, 8);
        // Binary, with the two lines that say someone is listening.
        how._bitfield = 1 | (1 << 4) | (1 << 12);
        SetCommState(port, &how).ok()?;
        SetCommTimeouts(port, &COMMTIMEOUTS { ReadIntervalTimeout: 60, ReadTotalTimeoutConstant: 400, WriteTotalTimeoutConstant: 4000, ..Default::default() }).ok()?;
    }
    Some(file)
}

impl Usb {
    pub fn open(found: &Found) -> Result<Self, String> {
        let name = &found.id;
        let hid = || open_for_messages(name).map_err(|_| BUSY.to_string());
        let say = |file: &File, m: &[u8], answer| exchange(file, m, answer).map_err(refused);
        let (mut shape, mut side) = (SQUARE, None);
        let line = match found.kind {
            Kind::Corsair { .. } => Line::Hid(hid()?),
            Kind::LianLi => {
                let file = hid()?;
                // Pictures come from a program, full brightness, not turned, and how many each second.
                lian_li(0x0C, &[1, 100, 0, 0, 0, 0, 0, 12]).iter().try_for_each(|m| say(&file, m, None))?;
                Line::Hid(file)
            }
            Kind::Thermalright => {
                let file = hid()?;
                // Windows puts a number in front of every message.
                let (mut hello, mut answer) = ([0; 513], [0; 513]);
                hello[1..5].copy_from_slice(&MAGIC);
                hello[13] = 1;
                say(&file, &hello, Some(&mut answer))?;
                shape = thermalright(&answer[1..]).ok_or(UNKNOWN_SIZE)?;
                Line::Hid(file)
            }
            Kind::ThermalrightBulk => {
                let line = Bulk::open(name, &[1, 0x81])?;
                let (mut hello, mut answer) = ([0; 64], [0; 1024]);
                hello[..4].copy_from_slice(&BULK_MAGIC);
                hello[56] = 1;
                line.send(1, &hello)?;
                line.hear(0x81, &mut answer)?;
                shape = thermalright_bulk(&answer).ok_or(UNKNOWN_SIZE)?;
                Line::Bulk(line)
            }
            Kind::Thermaltake => {
                let settings = plain(name).ok_or(BUSY)?;
                set_feature(&settings, &[3, 0x1A]).map_err(|e| e.to_string())?;
                thread::sleep(Duration::from_millis(50));
                ask_feature(&settings, 7);
                for _ in 0..3 {
                    set_feature(&settings, &[3, 0x0C, 0x64, 0, 0, 0, 0, 0xE0, 1, 0xE0, 1, 4, 5]).map_err(|e| e.to_string())?;
                    thread::sleep(Duration::from_millis(20));
                }
                side = Some(settings);
                Line::Hid(hid()?)
            }
            Kind::Kraken(picture) => {
                let orders = hid()?;
                let format = match picture {
                    Picture::Bgr => Format::Bgr,
                    _ => Format::Rows,
                };
                shape = Shape::new(640, 640, format);
                if picture != Picture::Q565 {
                    let version = kraken_says(&orders, &[0x10, 1]).ok_or(BUSY)?;
                    if version[0x11] < 2 {
                        return Err("This Kraken has old firmware. Update it once in NZXT CAM, then try again".into());
                    }
                }
                if picture == Picture::Rgb565 {
                    shape = Shape::new(240, 240, format);
                } else if let Some(about) = kraken_says(&orders, &[0x30, 1]) {
                    let of = |i: usize| u32::from(u16::from_le_bytes([about[i], about[i + 1]]));
                    if (200..=800).contains(&of(20)) && (200..=800).contains(&of(22)) {
                        (shape.width, shape.height) = (of(20), of(22));
                    }
                }
                let part = name.to_ascii_lowercase();
                let part = part.find("vid_").and_then(|i| part.get(i..i + 17)).unwrap_or_default();
                let door = bulk_names(part).into_iter().next().ok_or("Windows hasn't set up this Kraken's screen. Install NZXT CAM once, which brings its driver, then close it")?;
                side = Some(orders);
                Line::Bulk(Bulk::open(&door, &[2])?)
            }
            Kind::DeepCoolLm => {
                shape = Shape::new(320, 240, Format::Rows);
                let line = Bulk::open(name, &[1])?;
                line.send(1, &deepcool_lm(&[9]))?;
                Line::Bulk(line)
            }
            Kind::LovingCool => {
                let mut port = serial_line(name).ok_or(BUSY)?;
                shape = lovingcool_hello(&mut port)?;
                Line::Serial(port)
            }
            Kind::CaseScreen => {
                let mut port = serial_line(name).ok_or(BUSY)?;
                let mut answer = [0; 6];
                port.write_all(&[69; 6]).map_err(|_| BUSY)?;
                let n = port.read(&mut answer).unwrap_or(0);
                // The first one ever sold doesn't answer.
                let (width, height) = match (n, answer[0]) {
                    (6, 2) => (480, 800),
                    (6, 3) => (600, 1024),
                    _ => (320, 480),
                };
                shape = Shape::new(width, height, Format::Rows);
                port.write_all(&case_upright(width as u16, height as u16)).map_err(|_| BUSY)?;
                Line::Serial(port)
            }
            Kind::Digits(which) => {
                let file = hid()?;
                let hello: &[&[u8]] = match which {
                    Ak | Ls | Ch => &[&[16, 170]],
                    // Without zeros in front.
                    Ld => &[&[16, 104, 1, 1, 2, 3, 1, 112, 22], &[16, 104, 1, 1, 2, 2, 0, 110, 22]],
                    _ => &[],
                };
                // The SE models leave the first number away, which Windows writes as 0.
                let short = which == Ak && !product(&file).starts_with("AK");
                for m in hello {
                    let mut m = m.to_vec();
                    if short {
                        m[0] = 0;
                    }
                    say(&file, &m, None)?;
                }
                side = short.then(|| plain(name)).flatten();
                Line::Hid(file)
            }
        };
        Ok(Self { line, side, shape, kind: found.kind, first: true, past: vec![], heard: Instant::now() })
    }

    /// Whether it shows digits, and then whether it is no use without the processor's temperature.
    pub fn numbers(&self) -> Option<bool> {
        match self.kind {
            Kind::Digits(d) => Some(matches!(d, Ld | List(_))),
            _ => None,
        }
    }

    /// For the ones with digits. The older ones show one thing at a time, and `turn` decides which.
    pub fn tell(&mut self, n: &Numbers, turn: u32) -> Result<(), String> {
        let (Kind::Digits(which), Line::Hid(file)) = (self.kind, &self.line) else { return Ok(()) };
        let mut m = digits(which, n, turn);
        if which == Ak && self.side.is_some() {
            m[0] = 0;
        }
        exchange(file, &m, None).map_err(refused)
    }

    pub fn show(&mut self, picture: &[u8]) -> Result<(), String> {
        let first = std::mem::take(&mut self.first);
        match (self.kind, &mut self.line) {
            (Kind::Corsair { link }, Line::Hid(file)) => send_all(file, &corsair(link, picture)),
            (Kind::LianLi, Line::Hid(file)) => {
                send_all(file, &lian_li(0x0E, picture))?;
                // It says it is ready for the next one. Not every version does.
                let _ = exchange(file, &[], Some(&mut [0; 64]));
                Ok(())
            }
            (Kind::Thermalright, Line::Hid(file)) => send_all(file, &thermalright_picture(self.shape, picture)),
            (Kind::Thermaltake, Line::Hid(file)) => {
                if let (false, Some(settings)) = (first, &self.side) {
                    ask_feature(settings, 0x0F);
                    set_feature(settings, &[3, 0x0C, 0x64, 0xFF, 0xFF, 0xEA, 0xFF, 0xFF, 0xFF]).map_err(|e| e.to_string())?;
                    thread::sleep(Duration::from_millis(20));
                }
                send_all(file, &thermaltake(picture))
            }
            (Kind::ThermalrightBulk, Line::Bulk(line)) => {
                let all = thermalright_bulk_picture(self.shape, picture);
                all.chunks(16 << 10).try_for_each(|part| line.send(1, part))?;
                // Otherwise it waits for more.
                if all.len() % 512 == 0 { line.send(1, &[]) } else { Ok(()) }
            }
            (Kind::DeepCoolLm, Line::Bulk(line)) => {
                let mut head = vec![0, 1];
                head.extend((picture.len() as u32).to_le_bytes());
                head.extend([0x2C, 1]);
                line.send(1, &deepcool_lm(&head))?;
                line.send(1, picture)
            }
            (Kind::Kraken(how), Line::Bulk(line)) => {
                let orders = self.side.as_ref().ok_or("The screen is gone")?;
                let (code, data) = match how {
                    Picture::Q565 => (8, q565(self.shape.width as u16, self.shape.height as u16, picture)),
                    Picture::Bgr => (9, picture.to_vec()),
                    Picture::Rgb565 => (6, picture.chunks_exact(2).flat_map(|p| [p[1], p[0]]).collect()),
                };
                // The first one after a start only wakes it up.
                for _ in 0..if first { 2 } else { 1 } {
                    if kraken_says(orders, &[0x36, 1, 0, 1, code]).is_none() {
                        return Err("The Kraken didn't take the picture. Close NZXT CAM".into());
                    }
                    let mut head = vec![0x12, 0xFA, 1, 0xE8, 0xAB, 0xCD, 0xEF, 0x98, 0x76, 0x54, 0x32, 0x10, code, 0, 0, 0];
                    head.extend((data.len() as u32).to_le_bytes());
                    line.send(2, &head)?;
                    line.send(2, &data)?;
                    kraken_says(orders, &[0x36, 2]);
                }
                Ok(())
            }
            (Kind::LovingCool, Line::Serial(port)) => {
                if first || self.heard.elapsed() > Duration::from_millis(1400) {
                    self.heard = Instant::now();
                    port.write_all(&lovingcool(0x11, &[])).map_err(gone)?;
                }
                port.write_all(&lovingcool_picture(picture)).map_err(gone)
            }
            (Kind::CaseScreen, Line::Serial(port)) => {
                let row = self.shape.width as usize * 2;
                // The line is slow, so only the rows that changed are sent.
                if let Some((from, to)) = changed(&self.past, picture, row) {
                    port.write_all(&case_place(from as u16, self.shape.width as u16 - 1, to as u16)).map_err(gone)?;
                    port.write_all(&picture[from * row..(to + 1) * row]).map_err(gone)?;
                    self.past = picture.to_vec();
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

impl Drop for Usb {
    /// A Kraken goes back to the temperature of its water.
    fn drop(&mut self) {
        if let (Kind::Kraken(_), Some(orders)) = (self.kind, &self.side) {
            let _ = exchange(orders, &[0x38, 1, 2, 0], None);
        }
    }
}

const UNKNOWN_SIZE: &str = "This Thermalright screen has a size the app doesn't know yet";

fn gone(_: std::io::Error) -> String {
    "The screen stopped taking pictures".into()
}

fn send_all(file: &File, messages: &[Vec<u8>]) -> Result<(), String> {
    messages.iter().try_for_each(|m| exchange(file, m, None)).map_err(|e| format!("The screen stopped taking pictures: {}", e.message()))
}

/// Asks for settings only because the screen waits for the question.
fn ask_feature(file: &File, id: u8) {
    let mut all = vec![0u8; caps(file).map_or(64, |c| usize::from(c.FeatureReportByteLength)).max(64)];
    all[0] = id;
    unsafe { HidD_GetFeature(HANDLE(file.as_raw_handle()), all.as_mut_ptr().cast(), all.len() as u32) };
}

/// Sends an order and waits for its answer. Reports about the pump come in between.
fn kraken_says(orders: &File, order: &[u8]) -> Option<[u8; 64]> {
    let mut answer = [0; 64];
    let mut m = order.to_vec();
    m.resize(64, 0);
    for _ in 0..8 {
        exchange(orders, &m, Some(&mut answer)).ok()?;
        if answer[..2] == [order[0] + 1, order[1]] {
            return Some(answer);
        }
        if answer[0] == 0xFF && answer[14] == order[0] {
            return None;
        }
        m.clear();
    }
    None
}

fn corsair(link: bool, picture: &[u8]) -> Vec<Vec<u8>> {
    let parts = picture.chunks(1016);
    let last = parts.len() - 1;
    parts
        .enumerate()
        .map(|(i, part)| {
            let [low, high] = (part.len() as u16).to_le_bytes();
            let mut m = vec![2, 5, link as u8, (i == last) as u8, i as u8, 0, low, high];
            m.extend(part);
            m.resize(1024, 0);
            m
        })
        .collect()
}

fn thermaltake(picture: &[u8]) -> Vec<Vec<u8>> {
    let parts = picture.chunks(1016);
    let last = parts.len() - 1;
    parts
        .enumerate()
        .map(|(i, part)| {
            let mut m = vec![2, 9, 0, (i == last) as u8];
            m.extend((part.len() as u16).to_le_bytes());
            m.extend((i as u16).to_le_bytes());
            m.extend(part);
            m.resize(1024, 0);
            m
        })
        .collect()
}

fn lian_li(command: u8, data: &[u8]) -> Vec<Vec<u8>> {
    data.chunks(1013)
        .enumerate()
        .map(|(i, part)| {
            let mut m = vec![2, command];
            m.extend((data.len() as u32).to_be_bytes());
            m.extend(&(i as u32).to_be_bytes()[1..]);
            m.extend((part.len() as u16).to_be_bytes());
            m.extend(part);
            m.resize(1024, 0);
            m
        })
        .collect()
}

fn thermalright_picture(shape: Shape, picture: &[u8]) -> Vec<Vec<u8>> {
    let raw = shape.format == Format::Rgb565;
    // It counts a raw picture on its side.
    let (width, height) = if raw { (shape.height, shape.width) } else { (shape.width, shape.height) };
    let mut all = MAGIC.to_vec();
    all.extend([2, 0, raw as u8, 0]);
    all.extend((width as u16).to_le_bytes());
    all.extend((height as u16).to_le_bytes());
    all.extend([2, 0, 0, 0]);
    all.extend((picture.len() as u32).to_le_bytes());
    all.extend(picture);
    all.chunks(512)
        .map(|part| {
            let mut m = vec![0];
            m.extend(part);
            m.resize(513, 0);
            m
        })
        .collect()
}

fn thermalright_bulk_picture(shape: Shape, picture: &[u8]) -> Vec<u8> {
    let mut all = vec![0; 64];
    all[..4].copy_from_slice(&BULK_MAGIC);
    for (at, v) in [(4, 2), (8, shape.width), (12, shape.height), (56, 2), (60, picture.len() as u32)] {
        all[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    all.extend(picture);
    all
}

/// Its messages end with a check that is known as CRC-16/XMODEM.
fn deepcool_lm(payload: &[u8]) -> Vec<u8> {
    let crc = payload.iter().fold(0u16, |crc, &b| (0..8).fold(crc ^ (u16::from(b) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 }));
    let mut m = vec![0xAA];
    m.extend((payload.len() as u16).to_le_bytes());
    m.extend(payload);
    m.extend(crc.to_le_bytes());
    m
}

fn sum(data: &[u8]) -> [u8; 2] {
    data.iter().fold(0u16, |s, &b| s.wrapping_add(b.into())).to_le_bytes()
}

fn lovingcool(key: u8, payload: &[u8]) -> Vec<u8> {
    let mut m = vec![0x55, 0xAA];
    m.extend((payload.len() as u16 + 7).to_le_bytes());
    m.push(key);
    m.extend(payload);
    m.extend(sum(&m));
    m
}

fn lovingcool_picture(jpeg: &[u8]) -> Vec<u8> {
    let mut m = (jpeg.len() as u32).to_le_bytes().to_vec();
    m.extend(jpeg);
    m.extend(sum(&m));
    m
}

fn lovingcool_hello(port: &mut File) -> Result<Shape, String> {
    // Ends a picture that was left in the middle.
    port.write_all(&[0xFF, 0xD9, 0xFF, 0xD9, 0, 0, 0, 0]).map_err(|_| BUSY)?;
    thread::sleep(Duration::from_millis(300));
    port.write_all(&lovingcool(6, &[])).map_err(|_| BUSY)?;
    let mut all = vec![];
    for _ in 0..6 {
        let mut part = [0; 4096];
        match port.read(&mut part) {
            Ok(n) if n > 0 => all.extend(&part[..n]),
            _ if !all.is_empty() => break,
            _ => {}
        }
    }
    lovingcool_shape(&all).ok_or_else(|| "This LovingCool screen is older than the ones the app knows".into())
}

fn lovingcool_shape(answer: &[u8]) -> Option<Shape> {
    let about: serde_json::Value = serde_json::from_slice(answer.get(5..answer.len().checked_sub(2)?)?).ok()?;
    let about = about.get("data").unwrap_or(&about);
    let model = about["model"].as_str().unwrap_or_default().to_lowercase();
    let version: f64 = about["version"].as_str().unwrap_or_default().replace("Ver", "").trim().parse().unwrap_or(0.0);
    // Older ones and the smallest want their pictures another way.
    if version <= 2.8 || ["2.99", "txw813-st7789-2.8inch", "qspi"].iter().any(|m| model.contains(m)) {
        return None;
    }
    let of = |k: &str| about[k].as_u64().filter(|v| (100..=2000).contains(v)).unwrap_or(480) as u32;
    let (mut width, mut height) = (of("width"), of("height"));
    if matches!(about["angle"].as_u64(), Some(90 | 270)) {
        (width, height) = (height, width);
    }
    Some(Shape { width, height, format: Format::Jpeg, most: 78_000 })
}

/// Which rows the next bytes are for.
fn case_place(from: u16, right: u16, to: u16) -> [u8; 6] {
    [0, (from >> 4) as u8, (((from & 15) << 4) + (right >> 6)) as u8, (((right & 63) << 2) + (to >> 8)) as u8, to as u8, 197]
}

fn case_upright(width: u16, height: u16) -> [u8; 16] {
    let ([wh, wl], [hh, hl]) = (width.to_be_bytes(), height.to_be_bytes());
    [0, 0, 0, 0, 0, 121, 100, wh, wl, hh, hl, 0, 0, 0, 0, 0]
}

/// The first and the last row that differ.
fn changed(past: &[u8], now: &[u8], row: usize) -> Option<(usize, usize)> {
    if past.len() != now.len() {
        return Some((0, now.len() / row - 1));
    }
    let differs = |i: &usize| past[i * row..(i + 1) * row] != now[i * row..(i + 1) * row];
    let rows = now.len() / row;
    Some(((0..rows).find(differs)?, (0..rows).rfind(differs)?))
}

fn digits(which: Digits, n: &Numbers, turn: u32) -> Vec<u8> {
    let whole = |v: f64, most: f64| v.round().clamp(0.0, most) as u16;
    let three = |v: u16| [(v / 100) as u8, (v / 10 % 10) as u8, (v % 10) as u8];
    let bar = |usage: f64| (usage / 10.0).ceil().clamp(1.0, 10.0) as u8;
    let (usage, temp) = (whole(n.usage, 100.0), n.temp.map(|t| whole(t, 199.0)));
    let hot = temp.is_some_and(|t| t >= 90) as u8;
    let mut m = vec![16];
    // Without a temperature there is only the other reading.
    let warm = temp.filter(|_| turn.is_multiple_of(2));
    match which {
        Ak | Ls => {
            let other = if which == Ls { n.watts.map_or(usage, |w| whole(w, 999.0)) } else { usage };
            let [a, b, c] = three(warm.unwrap_or(other));
            m.extend([if warm.is_some() { 19 } else { 76 }, bar(n.usage), a, b, c, hot]);
        }
        Ag => {
            let [_, b, c] = three(warm.unwrap_or(usage).min(99));
            m.extend([if warm.is_some() { 19 } else { 76 }, 0, b, c, hot]);
        }
        Ch => {
            let gpu_warm = n.gpu_temp.map(|t| whole(t, 199.0)).filter(|_| turn.is_multiple_of(2));
            for (warm, usage) in [(warm, n.usage), (gpu_warm, n.gpu_usage)] {
                let [a, b, c] = three(warm.unwrap_or(whole(usage, 100.0)));
                m.extend([if warm.is_some() { 19 } else { 76 }, bar(usage), a, b, c]);
            }
        }
        Ld | List(_) => {
            let family = if let List(f) = which { f } else { 1 };
            let mut about = match family {
                4 => vec![1, 2, 8],
                6 => vec![1, if turn.is_multiple_of(2) { 2 } else { 4 }],
                8 => vec![1, 2],
                _ => vec![1, 2, 5],
            };
            about.extend(whole(n.watts.unwrap_or(0.0), 9999.0).to_be_bytes());
            about.push(0);
            about.extend((n.temp.unwrap_or(0.0) as f32).to_be_bytes());
            about.push(usage as u8);
            if family >= 4 {
                about.extend(whole(n.mhz, 65535.0).to_be_bytes());
            }
            if family == 6 {
                about.extend([0, 0]);
                about.extend(whole(n.gpu_watts.unwrap_or(0.0), 9999.0).to_be_bytes());
                about.extend((n.gpu_temp.unwrap_or(0.0) as f32).to_be_bytes());
                about.push(whole(n.gpu_usage, 100.0) as u8);
                about.extend(whole(n.gpu_mhz, 65535.0).to_be_bytes());
                about.resize(35, 0);
            }
            m.extend([104, 1, family, about.len() as u8]);
            m.extend(about);
            m.push(sum(&m[1..])[0]);
            m.push(22);
        }
    }
    m.resize(64, 0);
    m
}

/// A small picture format made for screens like this, see <https://docs.rs/q565>. `rows` has two bytes for each dot.
fn q565(width: u16, height: u16, rows: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rows.len() / 3);
    out.extend(b"q565");
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    let split = |p: u16| [(p >> 11) as i8, (p >> 5 & 63) as i8, (p & 31) as i8];
    // Differences go around at the end of what 5 and 6 bits can hold.
    let less = |a: i8, b: i8, bits: u32| (a.wrapping_sub(b) << (8 - bits)) >> (8 - bits);
    let (mut past, mut seen, mut run) = (0u16, [0u16; 64], 0u8);
    for p in rows.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])) {
        if p == past {
            run += 1;
            if run == 62 {
                out.push(0xC0 | (run - 1));
                run = 0;
            }
            continue;
        }
        if run > 0 {
            out.push(0xC0 | (run - 1));
            run = 0;
        }
        let at = usize::from((p as u8).wrapping_add((p >> 8) as u8) & 63);
        let ([r, g, b], [or, og, ob]) = (split(p), split(past));
        past = p;
        if seen[at] == p {
            out.push(at as u8);
            continue;
        }
        let (dr, dg, db) = (less(r, or, 5), less(g, og, 6), less(b, ob, 5));
        let small = -2..=1;
        if small.contains(&dr) && small.contains(&dg) && small.contains(&db) {
            out.push(0x40 | ((dr + 2) << 4 | (dg + 2) << 2 | (db + 2)) as u8);
            continue;
        }
        if (-16..=15).contains(&dg) && (-8..=7).contains(&(dr - dg)) && (-8..=7).contains(&(db - dg)) {
            out.extend([0x80 | (dg + 16) as u8, ((dr - dg + 8) as u8) << 4 | (db - dg + 8) as u8]);
        } else {
            out.push(0xFE);
            out.extend(p.to_le_bytes());
        }
        seen[at] = p;
    }
    if run > 0 {
        out.push(0xC0 | (run - 1));
    }
    out.push(0xFF);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_cut_into_messages() {
        let picture: Vec<u8> = (0..2500u32).map(|i| i as u8).collect();
        let c = corsair(true, &picture);
        assert_eq!((c.len(), &c[0][..8], &c[2][..8]), (3, &[2, 5, 1, 0, 0, 0, 0xF8, 3][..], &[2, 5, 1, 1, 2, 0, 0xD4, 1][..]));
        assert_eq!(corsair(false, &picture)[0][2], 0);
        let l = lian_li(0x0E, &picture);
        assert_eq!((l.len(), &l[0][..11], &l[2][..11]), (3, &[2, 0x0E, 0, 0, 9, 0xC4, 0, 0, 0, 3, 0xF5][..], &[2, 0x0E, 0, 0, 9, 0xC4, 0, 0, 2, 1, 0xDA][..]));
        let k = thermaltake(&picture);
        assert_eq!((&k[0][..8], &k[2][..8]), (&[2, 9, 0, 0, 0xF8, 3, 0, 0][..], &[2, 9, 0, 1, 0xD4, 1, 2, 0][..]));
        for all in [&c, &l, &k] {
            assert!(all.iter().all(|m| m.len() == 1024));
        }
        let joined: Vec<u8> = c.iter().flat_map(|m| m[8..8 + usize::from(u16::from_le_bytes([m[6], m[7]]))].to_vec()).collect();
        assert_eq!(joined, picture);
        let small = Shape::new(320, 240, Format::Rgb565);
        let t = thermalright_picture(small, &vec![7; 320 * 240 * 2]);
        assert_eq!((&t[0][..21], t[0][21], t.len()), (&[0, 0xDA, 0xDB, 0xDC, 0xDD, 2, 0, 1, 0, 240, 0, 64, 1, 2, 0, 0, 0, 0, 0x58, 2, 0][..], 7, 301));
        let b = thermalright_bulk_picture(SQUARE, &[9; 300]);
        assert_eq!((&b[..16], &b[56..65], b.len()), (&[0x12, 0x34, 0x56, 0x78, 2, 0, 0, 0, 0xE0, 1, 0, 0, 0xE0, 1, 0, 0][..], &[2, 0, 0, 0, 0x2C, 1, 0, 0, 9][..], 364));
    }

    #[test]
    fn screens_say_their_size() {
        let of = |sub, size| thermalright(&[0xDA, 0xDB, 0xDC, 0xDD, sub, size, 0]);
        assert_eq!(of(0, 58).map(|s| (s.width, s.format)), Some((320, Format::Rgb565)));
        assert_eq!(of(0, 72), Some(SQUARE));
        assert_eq!((of(4, 54), of(0, 128), thermalright(&[0; 20]), thermalright(&MAGIC)), (None, None, None, None));
        let large = |pm| { let mut a = [0; 64]; a[24] = pm; thermalright_bulk(&a).map(|s| s.width) };
        assert_eq!((large(0), large(4), large(9), large(32), thermalright_bulk(&[])), (None, Some(480), Some(854), None, None));
        let says = |json: &str| lovingcool_shape(&[&[0x55, 0xAA, 0, 0, 6], json.as_bytes(), &[0, 0]].concat()).map(|s| (s.width, s.height));
        assert_eq!(says(r#"{"cmd":"info","data":{"width":480,"height":800,"angle":90,"version":"Ver3.1","model":"TXW818-ST7701S-4.0inch"}}"#), Some((800, 480)));
        assert_eq!((says(r#"{"version":"2.5"}"#), says("x"), lovingcool_shape(&[1])), (None, None, None));
    }

    #[test]
    fn short_messages_carry_their_check() {
        assert_eq!(deepcool_lm(&[9]), [0xAA, 1, 0, 9, 0x29, 0x91]);
        assert_eq!(deepcool_lm(&[0, 1, 0, 0x58, 2, 0, 0x2C, 1]), [0xAA, 8, 0, 0, 1, 0, 0x58, 2, 0, 0x2C, 1, 0xBC, 0x11]);
        assert_eq!(lovingcool(0x11, &[]), [0x55, 0xAA, 7, 0, 0x11, 0x17, 1]);
        assert_eq!(case_place(3, 319, 479), [0, 0, 0x34, 0xFD, 0xDF, 197]);
    }

    #[test]
    fn digits_are_what_the_coolers_expect() {
        let n = Numbers { usage: 37.0, temp: Some(95.0), mhz: 4100.0, watts: Some(65.0), gpu_usage: 100.0, gpu_temp: Some(61.4), gpu_mhz: 2535.0, gpu_watts: Some(160.0) };
        assert_eq!(digits(Ak, &n, 0)[..7], [16, 19, 4, 0, 9, 5, 1]);
        assert_eq!(digits(Ak, &n, 1)[..7], [16, 76, 4, 0, 3, 7, 1]);
        assert_eq!(digits(Ls, &n, 1)[..7], [16, 76, 4, 0, 6, 5, 1]);
        assert_eq!(digits(Ag, &n, 0)[..6], [16, 19, 0, 9, 5, 1]);
        assert_eq!(digits(Ch, &n, 0)[..11], [16, 19, 4, 0, 9, 5, 19, 10, 0, 6, 1]);
        let cold = Numbers { temp: None, ..n.clone() };
        assert_eq!(digits(Ak, &cold, 0)[1], 76, "never a made-up temperature");
        for (which, len) in [(Ld, 11), (List(2), 11), (List(4), 13), (List(6), 35), (List(8), 12)] {
            let m = digits(which, &n, 0);
            assert_eq!((m.len(), usize::from(m[4])), (64, len), "{which:?}");
            let end = 5 + len;
            assert_eq!((m[end], m[end + 1]), (m[1..end].iter().fold(0u8, |s, b| s.wrapping_add(*b)), 22), "{which:?}");
        }
        assert_eq!(digits(List(8), &n, 0)[5..17], [1, 2, 0, 65, 0, 0x42, 0xBE, 0, 0, 37, 0x10, 0x04]);
        assert_eq!(digits(List(6), &n, 1)[19..28], [0, 160, 0x42, 0x75, 0x99, 0x9A, 100, 0x09, 0xE7]);
    }

    #[test]
    fn only_rows_that_changed_are_sent() {
        let past = vec![0; 40];
        let mut now = past.clone();
        assert_eq!(changed(&past, &now, 4), None);
        (now[9], now[22]) = (1, 1);
        assert_eq!((changed(&past, &now, 4), changed(&[], &now, 4)), (Some((2, 5)), Some((0, 9))));
    }

    /// Reads it back the way the format describes it.
    fn unpack(data: &[u8]) -> Vec<u8> {
        let (mut out, mut past, mut seen, mut i) = (vec![], 0u16, [0u16; 64], 8);
        let join = |p: u16, r: i32, g: i32, b: i32| {
            let c = |v: u16, d: i32, most: i32| ((i32::from(v) + d) & most) as u16;
            c(p >> 11, r, 31) << 11 | c(p >> 5 & 63, g, 63) << 5 | c(p & 31, b, 31)
        };
        loop {
            let b = data[i];
            i += 1;
            let mut keep = true;
            match b {
                0xFF => return out,
                0xFE => {
                    past = u16::from_le_bytes([data[i], data[i + 1]]);
                    i += 2;
                }
                0xC0.. => {
                    (0..(b & 63) + 1).for_each(|_| out.extend(past.to_le_bytes()));
                    continue;
                }
                0x80.. => {
                    let (g, n) = (i32::from(b & 31) - 16, data[i]);
                    i += 1;
                    past = join(past, g + i32::from(n >> 4) - 8, g, g + i32::from(n & 15) - 8);
                }
                0x40.. => {
                    past = join(past, i32::from(b >> 4 & 3) - 2, i32::from(b >> 2 & 3) - 2, i32::from(b & 3) - 2);
                    keep = false;
                }
                _ => {
                    past = seen[usize::from(b)];
                    keep = false;
                }
            }
            if keep {
                seen[usize::from((past as u8).wrapping_add((past >> 8) as u8) & 63)] = past;
            }
            out.extend(past.to_le_bytes());
        }
    }

    #[test]
    fn a_kraken_picture_can_be_read_back() {
        // Calm places, soft changes and wild dots, so that every kind of piece is used.
        let mut wild = 7u32;
        let rows: Vec<u8> = (0..64 * 64u32)
            .flat_map(|i| {
                wild = wild.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let p = match i / 1024 {
                    0 => 0,
                    1 => (i / 9 % 32) << 11 | (i / 5 % 64) << 5 | (i / 7 % 32),
                    2 => wild >> 16,
                    _ => [0xF800, 0x07E0, 0x1234][(i / 3 % 3) as usize],
                };
                (p as u16).to_le_bytes()
            })
            .collect();
        let packed = q565(64, 64, &rows);
        assert_eq!(&packed[..8], b"q565\x40\0\x40\0");
        assert!(unpack(&packed) == rows, "it changed on the way");
        assert!(packed.len() < rows.len());
    }

    #[test]
    #[ignore = "looks at this PC's USB devices, changes nothing"]
    fn looks_for_screens() {
        println!("{:?} closed {:?} kraken {}", find().iter().map(|f| (f.name, f.kind)).collect::<Vec<_>>(), closed(), kraken());
    }
}
