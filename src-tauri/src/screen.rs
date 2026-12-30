//! Shows a design on the screen of a water cooler. The page `screen.html` draws it, and this passes it on in one of three ways:
//! over USB to the coolers whose language is known, in a window that fills a small monitor, or at an address on this PC that
//! NZXT CAM can show.
//!
//! What the USB screens expect is known from OpenLinkHub, lian-li-linux and thermalright-trcc-linux.
use crate::board_lights::{caps, exchange, interfaces, open_for_messages};
use crate::{Core, Shared, lock, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

/// Always the same, because the user types it into NZXT CAM once.
const PORT: u16 = 47_811;
const FRAME: Duration = Duration::from_millis(80);
/// Own pictures are kept inside the designs.
const MOST: usize = 60 << 20;

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    on: bool,
    to: String,
    turn: u16,
    /// Only how the page shows it.
    round: bool,
    design: String,
    own: Vec<Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self { on: false, to: String::new(), turn: 0, round: true, design: "reactor".into(), own: vec![] }
    }
}

impl Config {
    fn check(&self) -> Result<(), String> {
        let named = |v: &Value| v["id"].as_str().is_some_and(|id| id.len() < 40);
        if ![0, 90, 180, 270].contains(&self.turn) || self.own.len() > 40 || !self.own.iter().all(named) {
            return Err("This design can't be read".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Whether it hangs on the iCUE LINK hub's own USB line.
    Corsair { link: bool },
    LianLi,
    Thermalright,
}

const MODELS: [(&str, &str, Kind); 13] = [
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
];
/// Krakens with a screen. NZXT's own program shows pages on them.
const KRAKENS: [&str; 5] = ["vid_1e71&pid_3008", "vid_1e71&pid_300c", "vid_1e71&pid_300e", "vid_1e71&pid_3012", "vid_1e71&pid_3014"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Format {
    Jpeg,
    /// Two bytes for each dot, column after column.
    Rgb565,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    width: u32,
    height: u32,
    format: Format,
}
const SQUARE: Shape = Shape { width: 480, height: 480, format: Format::Jpeg };

struct Usb {
    file: File,
    kind: Kind,
    shape: Shape,
}

/// The cooler's screen among everything it calls itself. Only the one that takes pictures has long messages.
fn usb_screens() -> Vec<(String, &'static str, Kind)> {
    let mut all: Vec<_> = interfaces()
        .into_iter()
        .filter_map(|name| {
            let low = name.to_ascii_lowercase();
            let &(_, title, kind) = MODELS.iter().find(|m| low.contains(m.0))?;
            let long = if kind == Kind::Thermalright { 512 } else { 1024 };
            let file = open_for_messages(&name).ok()?;
            (caps(&file)?.OutputReportByteLength >= long).then_some((name, title, kind))
        })
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

const MAGIC: [u8; 4] = [0xDA, 0xDB, 0xDC, 0xDD];

/// What size a Thermalright screen says it has. Others exist, but their format isn't known well enough to send it.
fn thermalright(answer: &[u8]) -> Option<Shape> {
    if answer.get(..4)? != MAGIC {
        return None;
    }
    match answer.get(5)? {
        50..=53 | 58 => Some(Shape { width: 320, height: 240, format: Format::Rgb565 }),
        54 if answer[4] != 4 => Some(Shape { width: 360, height: 360, format: Format::Jpeg }),
        72 => Some(SQUARE),
        _ => None,
    }
}

impl Usb {
    fn open(name: &str, kind: Kind) -> Result<Self, String> {
        let file = open_for_messages(name).map_err(|_| "The screen doesn't answer. Close the cooler's own program, such as iCUE or L-Connect")?;
        let say = |m: &[u8], answer| exchange(&file, m, answer).map_err(|e| format!("The screen didn't accept a message: {}", e.message()));
        let mut shape = SQUARE;
        match kind {
            Kind::Corsair { .. } => {}
            // Pictures come from a program, full brightness, not turned, and how many each second.
            Kind::LianLi => lian_li(0x0C, &[1, 100, 0, 0, 0, 0, 0, 12]).iter().try_for_each(|m| say(m, None))?,
            Kind::Thermalright => {
                // Windows puts a number in front of every message.
                let (mut hello, mut answer) = ([0; 513], [0; 513]);
                hello[1..5].copy_from_slice(&MAGIC);
                hello[13] = 1;
                say(&hello, Some(&mut answer))?;
                shape = thermalright(&answer[1..]).ok_or("This Thermalright screen has a size the app doesn't know yet")?;
            }
        }
        Ok(Self { file, kind, shape })
    }

    fn show(&self, picture: &[u8]) -> Result<(), String> {
        let messages = match self.kind {
            Kind::Corsair { link } => corsair(link, picture),
            Kind::LianLi => lian_li(0x0E, picture),
            Kind::Thermalright => thermalright_picture(self.shape, picture),
        };
        messages.iter().try_for_each(|m| exchange(&self.file, m, None)).map_err(|e| format!("The screen stopped taking pictures: {}", e.message()))?;
        if self.kind == Kind::LianLi {
            // It says it is ready for the next one. Not every version does.
            let _ = exchange(&self.file, &[], Some(&mut [0; 64]));
        }
        Ok(())
    }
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

#[derive(Default)]
pub struct Engine {
    file: PathBuf,
    config: Mutex<Config>,
    /// Goes up with every change, which ends what runs for the one before.
    round: AtomicU64,
    /// Goes up when another design is to be shown.
    version: AtomicU64,
    usb: Mutex<Option<Usb>>,
    /// A picture was asked for and isn't here yet.
    waiting: AtomicBool,
    shape: Mutex<Option<Shape>>,
    problem: Mutex<Option<String>>,
}

impl Engine {
    pub fn open(dir: &Path) -> Self {
        let file = dir.join("screen.json");
        let config = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Config>(&b).ok()).filter(|c| c.check().is_ok()).unwrap_or_default();
        Self { file, config: Mutex::new(config), version: AtomicU64::new(1), ..Default::default() }
    }

    pub fn is_on(&self) -> bool {
        lock(&self.config).on
    }

    fn say(&self, problem: Option<String>) {
        *lock(&self.problem) = problem;
    }
}

#[derive(Serialize)]
pub struct Output {
    id: String,
    name: String,
    about: String,
    width: u32,
    height: u32,
    kind: &'static str,
}

fn outputs(app: &AppHandle) -> Vec<Output> {
    let usb = usb_screens().into_iter().map(|(id, name, kind)| Output {
        id,
        name: name.into(),
        about: "Over USB".into(),
        width: if kind == Kind::Thermalright { 320 } else { 480 },
        height: if kind == Kind::Thermalright { 240 } else { 480 },
        kind: "usb",
    });
    let mut all: Vec<_> = usb.collect();
    let first = app.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    for m in app.available_monitors().unwrap_or_default() {
        let Some(name) = m.name().filter(|n| Some(*n) != first.as_ref()) else { continue };
        let (width, height) = (m.size().width, m.size().height);
        all.push(Output { id: name.clone(), name: format!("Screen {}", name.trim_start_matches(r"\\.\DISPLAY")), about: format!("{width} × {height}, seen by Windows as a monitor"), width, height, kind: "monitor" });
    }
    all.push(Output { id: "web".into(), name: "NZXT Kraken".into(), about: "Through NZXT CAM".into(), width: 640, height: 640, kind: "web" });
    all
}

fn state(app: &AppHandle) -> Value {
    let engine = &app.state::<Arc<Core>>().screen;
    let config = lock(&engine.config).clone();
    let web = config.on && config.to == "web";
    json!({
        "outputs": outputs(app),
        "kraken": interfaces().iter().any(|n| KRAKENS.iter().any(|k| n.to_ascii_lowercase().contains(k))),
        "problem": *lock(&engine.problem),
        "address": web.then(|| format!("http://localhost:{PORT}/")),
        "config": config,
    })
}

#[tauri::command(async)]
pub fn get_screen(app: AppHandle) -> Value {
    state(&app)
}

#[tauri::command(async)]
pub fn save_screen(app: AppHandle, core: Shared, config: Config) -> Result<Value, String> {
    config.check()?;
    let bytes = serde_json::to_vec(&config).map_err(text)?;
    if bytes.len() > MOST {
        return Err("Your designs take more than 60 MB together. Delete one with a large picture".into());
    }
    let engine = &core.screen;
    let other_way = {
        let mut now = lock(&engine.config);
        // Written beside it first, so a crash can't leave half of it.
        let part = engine.file.with_extension("part");
        std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, &engine.file)).map_err(text)?;
        let other = (now.on, &now.to) != (config.on, &config.to);
        *now = config;
        engine.version.fetch_add(1, Relaxed);
        other
    };
    if other_way {
        apply(&app);
        // Long enough to know whether the screen answers.
        thread::sleep(Duration::from_millis(500));
    }
    Ok(state(&app))
}

/// What the page that draws needs. The design comes only when it has an older one.
fn view(core: &Core, have: u64) -> Value {
    let engine = &core.screen;
    let config = lock(&engine.config);
    let version = engine.version.load(Relaxed);
    let own = config.own.iter().find(|d| version != have && d["id"] == config.design.as_str());
    let shape = *lock(&engine.shape);
    let s = lock(&core.latest);
    let s = s.as_ref();
    let gpu = s.and_then(|s| s.gpu.as_ref());
    json!({
        "version": version, "design": config.design, "own": own, "turn": config.turn,
        "width": shape.map_or(0, |s| s.width), "height": shape.map_or(0, |s| s.height), "format": shape.map(|s| s.format),
        "values": {
            "cpu": s.map(|s| s.cpu.usage), "cpu_temp": s.and_then(|s| s.cpu.temp), "cpu_mhz": s.and_then(|s| s.cpu.mhz),
            "gpu": gpu.and_then(|g| g.usage), "gpu_temp": gpu.and_then(|g| g.temp), "gpu_mhz": gpu.and_then(|g| g.core_mhz), "fan": gpu.and_then(|g| g.fan_pct),
            "vram": gpu.and_then(|g| Some(g.vram_used? as f64 / g.vram_total.filter(|t| *t > 0)? as f64 * 100.0)),
            "ram": s.map(|s| s.memory.used as f64 / s.memory.total.max(1) as f64 * 100.0),
            "watts": s.and_then(|s| s.power.total.value), "down": s.and_then(|s| s.traffic.down_bps), "up": s.and_then(|s| s.traffic.up_bps),
        },
    })
}

#[tauri::command(async)]
pub fn get_screen_view(core: Shared, have: u64) -> Value {
    view(&core, have)
}

/// One finished picture for a screen on USB.
#[tauri::command(async)]
pub fn screen_frame(core: Shared, request: Request<'_>) -> Result<(), String> {
    let engine = &core.screen;
    let InvokeBody::Raw(picture) = request.body() else { return Err("Not a picture".into()) };
    let mut usb = lock(&engine.usb);
    let sent = match usb.as_ref() {
        Some(screen) if !picture.is_empty() => screen.show(picture),
        _ => Ok(()),
    };
    if let Err(e) = &sent {
        // The loop looks for it again.
        *usb = None;
        engine.say(Some(e.clone()));
    }
    engine.waiting.store(false, Relaxed);
    sent
}

/// Starts what the settings ask for and ends what ran before.
pub fn apply(app: &AppHandle) {
    let core = app.state::<Arc<Core>>();
    let round = core.screen.round.fetch_add(1, Relaxed) + 1;
    // Lets the address go.
    let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, PORT).into(), Duration::from_millis(50));
    core.screen.say(None);
    *lock(&core.screen.shape) = None;
    let config = lock(&core.screen.config).clone();
    let (app, core) = (app.clone(), core.inner().clone());
    // A window can't be made from the thread that all windows live on.
    thread::spawn(move || {
        for (label, w) in app.webview_windows() {
            if label.starts_with("screen") {
                let _ = w.destroy();
            }
        }
        *lock(&core.screen.usb) = None;
        if !config.on {
            return;
        }
        let ended = || core.screen.round.load(Relaxed) != round;
        let done = match config.to.as_str() {
            "web" => serve(&app, &core, &ended),
            to if to.starts_with(r"\\.\") => fill_monitor(&app, to, round),
            to => feed(&app, &core, to, round, &ended),
        };
        if let Err(e) = done
            && !ended()
        {
            core.screen.say(Some(e));
        }
    });
}

fn window<'a>(app: &'a AppHandle, round: u64, how: &str) -> Result<WebviewWindowBuilder<'a, tauri::Wry, AppHandle>, String> {
    let dir = crate::webview_dir(app).map_err(text)?;
    Ok(WebviewWindowBuilder::new(app, format!("screen-{round}"), WebviewUrl::App(format!("screen.html#{how}").into())).data_directory(dir).title("Ultimate Toolset screen").decorations(false).skip_taskbar(true).visible(false))
}

fn fill_monitor(app: &AppHandle, name: &str, round: u64) -> Result<(), String> {
    // It can take a while to wake up after the PC started.
    let find = || app.available_monitors().ok()?.into_iter().find(|m| m.name().is_some_and(|n| n == name));
    let m = (0..10)
        .find_map(|_| find().or_else(|| {
            thread::sleep(Duration::from_secs(1));
            None
        }))
        .ok_or("That screen isn't connected")?;
    if app.state::<Arc<Core>>().screen.round.load(Relaxed) != round {
        return Ok(());
    }
    let w = window(app, round, "monitor")?.focused(false).build().map_err(text)?;
    let (at, size) = (m.position(), m.size());
    w.set_position(PhysicalPosition::new(at.x, at.y)).and_then(|_| w.set_size(PhysicalSize::new(size.width, size.height))).and_then(|_| w.show()).map_err(text)
}

/// Asks the hidden page for one picture after the other. Asking from here keeps an even pace, which Windows doesn't give to
/// the timers of a page nobody sees.
fn feed(app: &AppHandle, core: &Core, id: &str, round: u64, ended: &dyn Fn() -> bool) -> Result<(), String> {
    let engine = &core.screen;
    let mut page = None;
    let mut asked = Instant::now();
    while !ended() {
        if lock(&engine.usb).is_none() {
            let found = usb_screens().into_iter().find(|s| s.0 == id).ok_or("The screen isn't connected".to_string());
            match found.and_then(|(name, _, kind)| Usb::open(&name, kind)) {
                Ok(usb) => {
                    *lock(&engine.shape) = Some(usb.shape);
                    *lock(&engine.usb) = Some(usb);
                    engine.waiting.store(false, Relaxed);
                    engine.say(None);
                }
                Err(e) => {
                    engine.say(Some(e));
                    thread::sleep(Duration::from_secs(4));
                    continue;
                }
            }
        }
        if page.is_none() {
            page = Some(window(app, round, "usb")?.inner_size(480.0, 480.0).build().map_err(text)?);
        }
        if !engine.waiting.swap(true, Relaxed) || asked.elapsed() > Duration::from_secs(3) {
            asked = Instant::now();
            if let Some(w) = &page
                && w.eval("window.frame ? window.frame() : 0").is_err()
            {
                page = None;
            }
        }
        thread::sleep(FRAME);
    }
    Ok(())
}

/// Hands the page to a program on this PC. Nothing else can reach it.
fn serve(app: &AppHandle, core: &Arc<Core>, ended: &dyn Fn() -> bool) -> Result<(), String> {
    let mut line = Err("".to_string());
    for _ in 0..20 {
        line = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).map_err(text);
        if line.is_ok() || ended() {
            break;
        }
        // The one before is still letting go.
        thread::sleep(Duration::from_millis(100));
    }
    let line = line.map_err(|e| format!("The address for NZXT CAM is taken by another program: {e}"))?;
    for visitor in line.incoming() {
        if ended() {
            break;
        }
        let (Ok(visitor), app, core) = (visitor, app.clone(), core.clone()) else { continue };
        thread::spawn(move || answer(visitor, &app, &core));
    }
    Ok(())
}

/// The path that was asked for. Only when it was asked by this PC's own name, so no website can read along through a
/// visitor's browser.
fn asked(head: &[String]) -> Option<&str> {
    let mut first = head.first()?.split(' ');
    let (Some("GET"), Some(path)) = (first.next(), first.next()) else { return None };
    let host = head.iter().find_map(|l| l.split_once(':').filter(|h| h.0.eq_ignore_ascii_case("host")))?.1.trim();
    [format!("localhost:{PORT}"), format!("127.0.0.1:{PORT}")].iter().any(|h| h == host).then_some(path)
}

fn answer(mut visitor: TcpStream, app: &AppHandle, core: &Core) {
    let _ = visitor.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = visitor.set_write_timeout(Some(Duration::from_secs(5)));
    let Ok(copy) = visitor.try_clone() else { return };
    let head: Vec<_> = BufReader::new(copy.take(16 << 10)).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
    let found = asked(&head).and_then(|path| {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        if path == "/view" {
            let have = query.strip_prefix("have=").and_then(|n| n.parse().ok()).unwrap_or(0);
            return Some((view(core, have).to_string().into_bytes(), "application/json".to_string()));
        }
        let file = if path == "/" { "/screen.html" } else { path };
        (file == "/screen.html" || file.starts_with("/assets/")).then(|| app.asset_resolver().get(file.into())).flatten().map(|a| (a.bytes, a.mime_type))
    });
    let (state, (bytes, kind)) = found.map_or(("404 Not Found", (vec![], "text/plain".into())), |f| ("200 OK", f));
    let head = format!(
        "HTTP/1.1 {state}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    let _ = visitor.write_all(head.as_bytes()).and_then(|_| visitor.write_all(&bytes));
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
        for all in [&c, &l] {
            assert!(all.iter().all(|m| m.len() == 1024));
        }
        let joined: Vec<u8> = c.iter().flat_map(|m| m[8..8 + usize::from(u16::from_le_bytes([m[6], m[7]]))].to_vec()).collect();
        assert_eq!(joined, picture);
        let small = Shape { width: 320, height: 240, format: Format::Rgb565 };
        let t = thermalright_picture(small, &vec![7; 320 * 240 * 2]);
        assert_eq!((&t[0][..21], t[0][21], t.len()), (&[0, 0xDA, 0xDB, 0xDC, 0xDD, 2, 0, 1, 0, 240, 0, 64, 1, 2, 0, 0, 0, 0, 0x58, 2, 0][..], 7, 301));
    }

    #[test]
    fn a_thermalright_screen_says_its_size() {
        let of = |sub, size| thermalright(&[0xDA, 0xDB, 0xDC, 0xDD, sub, size, 0]);
        assert_eq!(of(0, 58).map(|s| (s.width, s.format)), Some((320, Format::Rgb565)));
        assert_eq!(of(0, 72), Some(SQUARE));
        assert_eq!((of(4, 54), of(0, 128), thermalright(&[0; 20]), thermalright(&MAGIC)), (None, None, None, None));
    }

    #[test]
    fn only_this_pc_is_answered() {
        let ask = |lines: &[&str]| asked(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>()).map(String::from);
        assert_eq!(ask(&["GET /view?have=1 HTTP/1.1", "Accept: x", "Host: localhost:47811"]).as_deref(), Some("/view?have=1"));
        assert_eq!(ask(&["GET / HTTP/1.1", "host: 127.0.0.1:47811"]).as_deref(), Some("/"));
        assert_eq!((ask(&["GET / HTTP/1.1", "Host: evil.example:47811"]), ask(&["GET / HTTP/1.1"]), ask(&["POST / HTTP/1.1", "Host: localhost:47811"]), ask(&[])), (None, None, None, None));
    }
}
