mod controller;
mod capture;
mod changes;
mod core_temp;
mod asrock_lights;
mod asus_lights;
mod assistant;
mod maker_lights;
mod msi_lights;
mod msi_more_lights;
mod autostart;
mod chime;
mod crypto;
mod db;
mod devices;
mod dirlist;
mod diagnose;
mod gear;
mod line;
mod firewall;
mod geo;
mod gigabyte_boards;
mod gpu;
mod inventory;
mod bluetooth_lights;
mod board_lights;
mod effects;
mod icons;
mod lights;
mod openrgb;
mod meter;
mod modules;
mod net;
mod news;
mod ports;
mod planes;
mod power;
mod programs;
mod report;
mod screen;
mod screen_usb;
mod security;
mod sensors;
mod settings;
mod signature;
mod space;
mod startup;
mod threats;
mod tokens;
mod update;
mod world;

use chrono::{Local, NaiveDate};
use db::{AppDays, Db, Destination, Device, Energy, EnergyPeriods, History, Point, Row, Stats};
use devices::Network;
use inventory::Inventory;
use geo::{Geo, Place};
use net::{AppRow, Bytes, Net};
use power::{Reading, Source};
use sensors::{App as MemoryApp, Cpu, DriveHealth, Gpu, Memory, Sample, Sensors, Volume};
use serde::Serialize;
use settings::Settings;
use security::{Alert, Event, Findings, Proc, Protection, Severity, Watcher};
use signature::Signature;
use std::collections::HashMap;
use std::net::IpAddr;
use threats::{Listed, Threats};
use world::World;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, Theme, Webview, WebviewWindow, WebviewWindowBuilder, WindowEvent};

const LIVE_MS: i64 = 5 * 60 * 1000;
const ROW_SECS: f64 = 10.0;

#[derive(Clone, Serialize)]
struct Extra {
    label: &'static str,
    reading: Reading,
}

#[derive(Clone, Serialize)]
struct Power {
    total: Reading,
    cpu_package: Reading,
    cpu_cores: Reading,
    gpu_board: Reading,
    /// Allowance for everything without a sensor, and supply losses. Only when the total is an estimate.
    allowance_w: Option<f64>,
    loss_w: Option<f64>,
    extras: Vec<Extra>,
    plug: Option<Result<f64, String>>,
}

#[derive(Clone, Serialize)]
struct Session {
    energy: Energy,
    min_w: Option<f64>,
    max_w: Option<f64>,
}

#[derive(Clone, Copy, Serialize)]
struct Traffic {
    down_bps: Option<f64>,
    up_bps: Option<f64>,
    session: Bytes,
}

#[derive(Clone, Serialize)]
struct Snapshot {
    t: i64,
    uptime: Option<u64>,
    cpu: Cpu,
    gpu: Option<Gpu>,
    memory: Memory,
    volumes: Vec<Volume>,
    drive_health: Vec<DriveHealth>,
    apps: Vec<MemoryApp>,
    power: Power,
    session: Session,
    traffic: Traffic,
    /// Alerts above "info" that nobody has marked as fine.
    alerts: usize,
    /// Set when readings could not be saved, so lost history is never silent.
    storage_error: Option<String>,
}

struct Core {
    db: Mutex<Db>,
    settings: Mutex<Settings>,
    latest: Mutex<Option<Snapshot>>,
    recent: Mutex<VecDeque<Point>>,
    plug: Mutex<Option<(Instant, Result<f64, String>)>>,
    inventory: OnceLock<Inventory>,
    net: Net,
    capture: capture::Capture,
    ports: ports::Scanner,
    scanning: Mutex<()>,
    geo: Geo,
    threats: Threats,
    world: World,
    core_temp: core_temp::Companion,
    screen: screen::Engine,
    lights: lights::Engine,
    /// The last scan of a drive, until the next one or the end of the app.
    space: Mutex<Option<Arc<space::Scan>>>,
    downloading: Mutex<()>,
    /// The report on screen, and the last file saved from one.
    report: Mutex<(Option<report::Report>, Option<PathBuf>)>,
    findings: Mutex<Findings>,
    alerts: AtomicUsize,
    /// Energy counted since the last saved row: estimated Wh, wall Wh, seconds.
    unsaved: Mutex<(f64, f64, f64)>,
    /// Raised by "delete history", so the sampler drops what it has not saved yet.
    reset: Mutex<bool>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Weighted average that skips missing values.
#[derive(Default)]
struct Mean(f64, f64);

impl Mean {
    fn add(&mut self, v: Option<f64>, secs: f64) {
        if let Some(v) = v {
            self.0 += v * secs;
            self.1 += secs;
        }
    }
    fn get(&self) -> Option<f64> {
        (self.1 > 0.0).then_some(self.0 / self.1)
    }
}

/// Collects samples until there is enough for one database row.
#[derive(Default)]
struct Pending {
    means: [Mean; 12],
    secs: f64,
    min_w: Option<f64>,
    max_w: Option<f64>,
    wall: bool,
    wh: f64,
}

fn lower(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    a.into_iter().chain(b).reduce(f64::min)
}
fn higher(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    a.into_iter().chain(b).reduce(f64::max)
}

impl Pending {
    fn add(&mut self, p: &Point, secs: f64, wall: bool) {
        let values = [
            p.total_w, p.cpu_w, p.gpu_w, p.cpu_pct, p.gpu_pct, p.ram_pct, p.gpu_temp, p.read_bps, p.write_bps,
            p.down_bps, p.up_bps, p.cpu_temp,
        ];
        for (m, v) in self.means.iter_mut().zip(values) {
            m.add(v, secs);
        }
        self.secs += secs;
        self.min_w = lower(self.min_w, p.total_w);
        self.max_w = higher(self.max_w, p.total_w);
        self.wall = wall;
        self.wh += p.total_w.map_or(0.0, |w| power::energy_wh(w, secs));
    }

    fn into_row(self, t: i64) -> Row {
        let [total_w, cpu_w, gpu_w, cpu_pct, gpu_pct, ram_pct, gpu_temp, read_bps, write_bps, down_bps, up_bps, cpu_temp] =
            self.means.map(|m| m.get());
        Row {
            point: Point { t, total_w, cpu_w, gpu_w, cpu_pct, gpu_pct, ram_pct, gpu_temp, read_bps, write_bps, down_bps, up_bps, cpu_temp },
            secs: self.secs,
            min_w: self.min_w,
            max_w: self.max_w,
            wall: self.wall,
            wh: self.wh,
        }
    }
}

fn measure(s: &Sample, cfg: &Settings, plug: Option<Result<f64, String>>) -> Power {
    let cpu_package = Reading::sensor(s.cpu_package_w, "Windows reports no CPU energy meter on this PC");
    let built_in = s.gpu.as_ref().is_some_and(|g| g.built_in);
    let gpu_board = Reading::sensor(s.gpu_board_w.filter(|_| !built_in), match &s.gpu {
        Some(g) if g.built_in => "Built into the processor, so its power is counted there",
        Some(_) => "The graphics driver doesn't report its power",
        None => "No graphics card is answering",
    });
    // Graphics inside the processor add nothing of their own.
    let nothing = Reading { value: Some(0.0), source: Source::Measured, reason: None };
    let estimate = power::estimate_total(&cpu_package, if built_in { &nothing } else { &gpu_board }, cfg.base_watts, cfg.psu_efficiency);
    let wall = plug.as_ref().and_then(|p| p.as_ref().ok()).copied();
    let (total, allowance_w, loss_w) = match wall {
        // A plug can truly read 0 W, for example when the PC is not the thing plugged into it.
        Some(w) => (Reading { value: Some(w), source: Source::Measured, reason: None }, None, None),
        None => {
            let loss = estimate.value.map(|t| t * (1.0 - cfg.psu_efficiency));
            let allowance = estimate.value.map(|_| cfg.base_watts);
            (estimate, allowance, loss)
        }
    };
    let extras = vec![
        Extra { label: "Memory (RAM)", reading: Reading::sensor(s.ram_w, "This CPU does not report memory power") },
        Extra { label: "CPU power limits (PL1, PL2)", reading: Reading::unavailable("Only readable with a kernel driver") },
        Extra {
            label: "GPU chip and video memory",
            reading: Reading::unavailable("Graphics drivers only give the power of the whole card"),
        },
        Extra { label: "Motherboard", reading: Reading::unavailable("Windows exposes no motherboard power sensor") },
        Extra { label: "Drives", reading: Reading::unavailable("Windows exposes no drive power reading") },
        Extra { label: "Fans", reading: Reading::unavailable("Windows exposes no fan power sensor") },
    ];
    Power {
        total,
        cpu_cores: Reading::sensor(s.cpu_cores_w, "This CPU does not report core power"),
        cpu_package,
        gpu_board,
        allowance_w,
        loss_w,
        extras,
        plug,
    }
}

impl Core {
    fn board(&self) -> Option<&str> {
        self.inventory.get_or_init(inventory::read).board.as_deref()
    }
}

fn sampler(app: AppHandle, core: Arc<Core>) {
    // Both take a moment, so they run side by side.
    let parts = core.clone();
    let reading = thread::spawn(move || parts.inventory.get_or_init(inventory::read).drives.iter().map(|d| d.number).collect());
    let mut sensors = match Sensors::new() {
        Ok(s) => s,
        Err(e) => return drop(app.emit("fatal", format!("Windows refused access to system information: {e}"))),
    };
    let mut pending = Pending::default();
    let mut session = Session { energy: Energy::new(0.0, 0.0, 0.0), min_w: None, max_w: None };
    let (mut est_wh, mut wall_wh, mut energy_secs) = (0.0, 0.0, 0.0);
    let mut storage_error = None;
    let mut last = Instant::now();
    let mut pruned: Option<Instant> = None;
    let mut first = true;
    let mut limits = chime::Watch::default();
    sensors.drives = reading.join().unwrap_or_default();

    loop {
        let cfg = lock(&core.settings).clone();
        let interval = cfg.refresh_ms as f64 / 1000.0;
        // The first numbers come sooner, just far enough apart for Windows to measure the load.
        let wait = if std::mem::take(&mut first) { 300 } else { cfg.refresh_ms };
        thread::sleep(Duration::from_millis(wait).saturating_sub(last.elapsed()));
        let elapsed = last.elapsed().as_secs_f64();
        let secs = power::covered_secs(elapsed, interval);
        last = Instant::now();
        // A gap this long means the PC slept, and its lights came back as the board has them saved.
        if elapsed > interval + 20.0 {
            core.lights.restart();
        }

        if std::mem::take(&mut *lock(&core.reset)) {
            pending = Pending::default();
            session = Session { energy: Energy::new(0.0, 0.0, 0.0), min_w: None, max_w: None };
            (est_wh, wall_wh, energy_secs) = (0.0, 0.0, 0.0);
            lock(&core.recent).clear();
            core.net.forget();
        }

        // Bytes are counted by Windows, so none are lost over a gap; only the speed needs a normal interval.
        let moved = core.net.tick(elapsed);
        let sample = sensors.sample();
        core.lights.feed(effects::Pc { heat: sample.cpu.temp, load: sample.cpu.usage / 100.0 });
        // An old plug reading is not a live one.
        let plug = (!cfg.plug_address.is_empty()).then(|| match &*lock(&core.plug) {
            Some((at, r)) if at.elapsed().as_secs() < 10 => r.clone(),
            _ => Err("Waiting for the plug".into()),
        });
        let power = measure(&sample, &cfg, plug);
        let wall = power.total.source == Source::Measured;
        let now = Local::now();
        let point = Point {
            t: now.timestamp_millis(),
            total_w: power.total.value,
            cpu_w: power.cpu_package.value,
            gpu_w: power.gpu_board.value,
            cpu_pct: Some(sample.cpu.usage),
            gpu_pct: sample.gpu.as_ref().and_then(|g| g.usage),
            ram_pct: Some(sample.memory.used as f64 / sample.memory.total.max(1) as f64 * 100.0),
            gpu_temp: sample.gpu.as_ref().and_then(|g| g.temp),
            read_bps: Some(sample.volumes.iter().map(|v| v.read_bps).sum()),
            write_bps: Some(sample.volumes.iter().map(|v| v.write_bps).sum()),
            down_bps: moved.map(|b| b.down as f64 / elapsed),
            up_bps: moved.map(|b| b.up as f64 / elapsed),
            cpu_temp: sample.cpu.temp,
        };

        // A row holds one kind of total, so measured and estimated energy never blend.
        let kind_changed = pending.secs > 0.0 && pending.wall != wall;
        if pending.secs >= ROW_SECS || kind_changed {
            let row = std::mem::take(&mut pending).into_row(point.t);
            let traffic = core.net.take_unsaved();
            let mut db = lock(&core.db);
            storage_error = db
                .insert(&row, now.date_naive())
                .and_then(|_| db.add_traffic(now.date_naive(), point.t, &traffic))
                .err()
                .map(|e| format!("Readings are not being saved: {e}"));
        }
        if secs > 0.0 {
            pending.add(&point, secs, wall);
            if let Some(w) = point.total_w {
                *(if wall { &mut wall_wh } else { &mut est_wh }) += power::energy_wh(w, secs);
                energy_secs += secs;
                session.energy = Energy::new(est_wh, wall_wh, energy_secs);
                session.min_w = lower(session.min_w, Some(w));
                session.max_w = higher(session.max_w, Some(w));
            }
        }
        *lock(&core.unsaved) = match (point.total_w, wall) {
            (None, _) => (0.0, 0.0, 0.0),
            (_, true) => (0.0, pending.wh, pending.secs),
            (_, false) => (pending.wh, 0.0, pending.secs),
        };
        if pruned.is_none_or(|p| p.elapsed().as_secs() > 3600) {
            pruned = Some(Instant::now());
            let _ = lock(&core.db).prune(point.t, cfg.retention_days);
        }
        {
            let mut recent = lock(&core.recent);
            while recent.front().is_some_and(|p| p.t < point.t - LIVE_MS) {
                recent.pop_front();
            }
            recent.push_back(point.clone());
        }

        let snapshot = Snapshot {
            t: point.t,
            uptime: sysinfo::System::uptime().ok(),
            cpu: sample.cpu,
            gpu: sample.gpu,
            memory: sample.memory,
            volumes: sample.volumes,
            drive_health: sample.drive_health,
            apps: sample.apps,
            power,
            session: session.clone(),
            traffic: Traffic { down_bps: point.down_bps, up_bps: point.up_bps, session: core.net.session() },
            alerts: core.alerts.load(Ordering::Relaxed),
            storage_error: storage_error.clone(),
        };
        let _ = app.emit("snapshot", &snapshot);
        if limits.look(&point, &snapshot.volumes, &cfg) && cfg.warn_sound {
            chime::ring();
        }
        *lock(&core.latest) = Some(snapshot);
    }
}

/// Separate from the sampler, so a slow plug never delays the other readings.
fn plug_poller(core: Arc<Core>) {
    loop {
        let address = lock(&core.settings).plug_address.clone();
        if !address.is_empty() {
            let result = meter::read(&address);
            if lock(&core.settings).plug_address == address {
                *lock(&core.plug) = Some((Instant::now(), result));
            }
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn count_alerts(core: &Core) {
    if let Ok(list) = lock(&core.db).alerts() {
        let open = list.iter().filter(|a| !a.dismissed && a.finding.severity > Severity::Info).count();
        core.alerts.store(open, Ordering::Relaxed);
    }
}

fn security_watch(core: Arc<Core>) {
    let Some(mut watcher) = Watcher::new() else { return };
    loop {
        // A round that fails is shown on the page and tried again.
        let problem = watcher.step(&core.net, &core.threats, &core.db, &core.findings).err();
        lock(&core.findings).problem = problem;
        count_alerts(&core);
        thread::sleep(Duration::from_secs(2));
    }
}

type Shared<'a> = State<'a, Arc<Core>>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
fn get_snapshot(core: Shared) -> Option<Snapshot> {
    lock(&core.latest).clone()
}

#[tauri::command]
fn get_inventory(core: Shared) -> Option<Inventory> {
    core.inventory.get().cloned()
}

#[tauri::command(async)]
fn get_history(core: Shared, range_ms: i64, end: Option<i64>) -> Result<History, String> {
    if end.is_none() && range_ms <= LIVE_MS {
        let points: Vec<Point> = lock(&core.recent).iter().cloned().collect();
        let watts: Vec<f64> = points.iter().filter_map(|p| p.total_w).collect();
        let interval = lock(&core.settings).refresh_ms as i64;
        let latest = lock(&core.latest);
        let measured = latest.as_ref().is_some_and(|s| s.power.total.source == Source::Measured);
        return Ok(History {
            bucket_ms: interval.max(2000),
            stats: Stats {
                min_w: watts.iter().copied().reduce(f64::min),
                max_w: watts.iter().copied().reduce(f64::max),
                avg_w: (!watts.is_empty()).then(|| watts.iter().sum::<f64>() / watts.len() as f64),
                secs: watts.len() as f64 * interval as f64 / 1000.0,
                measured,
            },
            points,
        });
    }
    let now = Local::now().timestamp_millis();
    lock(&core.db).history(now - range_ms, now).map_err(text)
}

#[tauri::command(async)]
fn get_energy(core: Shared) -> Result<EnergyPeriods, String> {
    let unsaved = *lock(&core.unsaved);
    lock(&core.db).energy(Local::now().date_naive(), unsaved).map_err(text)
}

#[derive(Serialize)]
struct BillDay {
    day: String,
    wh: f64,
    secs: f64,
    measured: bool,
}

#[tauri::command(async)]
fn get_bill(core: Shared) -> Result<Vec<BillDay>, String> {
    let (est, wall, now) = *lock(&core.unsaved);
    let today = Local::now().date_naive().to_string();
    let mut days: Vec<_> = lock(&core.db).energy_days().map_err(text)?.into_iter().map(|(day, wh, secs, measured)| BillDay { day, wh, secs, measured }).collect();
    if now > 0.0 {
        if days.last().is_none_or(|d| d.day != today) {
            days.push(BillDay { day: today, wh: 0.0, secs: 0.0, measured: wall > est });
        }
        let last = days.last_mut().expect("one was just added");
        last.wh += est + wall;
        last.secs += now;
    }
    Ok(days)
}

/// `head` is the names of the columns in the language of the page.
#[tauri::command(async)]
fn save_bill(app: AppHandle, core: Shared, head: Vec<String>) -> Result<String, String> {
    let (mark, price) = (report::decimal_mark(), lock(&core.settings).price_per_kwh);
    let number = |v: f64, digits: usize| format!("{v:.digits$}").replace('.', &mark);
    let mut table = head.iter().map(|h| cell(h)).collect::<Vec<_>>().join(";");
    for d in get_bill(core.clone())? {
        let kwh = d.wh / 1000.0;
        table += &format!("\r\n{};{};{};{}", d.day, number(d.secs / 3600.0, 2), number(kwh, 3), price.map_or(String::new(), |p| number(kwh * p, 2)));
    }
    let file = app.path().download_dir().map_err(text)?.join(format!("Ultimate Toolset bill, saved {}.csv", Local::now().format("%Y-%m-%d %H-%M-%S")));
    std::fs::write(&file, format!("\u{feff}{table}")).map_err(text)?;
    lock(&core.report).1 = Some(file.clone());
    Ok(file.display().to_string())
}

#[tauri::command]
fn get_settings(core: Shared) -> Settings {
    lock(&core.settings).clone()
}

#[tauri::command(async)]
fn save_settings(app: AppHandle, core: Shared, mut settings: Settings) -> Result<Settings, String> {
    settings.plug_address = settings.plug_address.trim().into();
    settings.validate()?;
    if settings.start_core_temp && !lock(&core.settings).start_core_temp {
        core.core_temp.start()?;
    }
    lock(&core.db).save_settings(&settings).map_err(text)?;
    let mut current = lock(&core.settings);
    if current.plug_address != settings.plug_address {
        *lock(&core.plug) = None;
    }
    let before = std::mem::replace(&mut *current, settings.clone());
    drop(current);
    if before.language != settings.language
        && let Some(tray) = app.tray_by_id("tray")
    {
        tray.set_menu(Some(tray_menu(&app, &settings.language).map_err(text)?)).map_err(text)?;
    }
    if before.lights != settings.lights {
        core.lights.want(settings.lights.clone());
    }
    if before.start_core_temp && !settings.start_core_temp {
        core.core_temp.stop();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_theme(Some(window_theme(&settings)));
    }
    Ok(settings)
}

/// The page's words don't reach the icon by the clock.
fn tray_menu(app: &AppHandle, language: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let (open, quit) = match language {
        "pl" => ("Otwórz Ultimate Toolset", "Zakończ"),
        "ru" => ("Открыть Ultimate Toolset", "Выйти"),
        _ => ("Open Ultimate Toolset", "Quit"),
    };
    Menu::with_items(app, &[&MenuItem::with_id(app, "open", open, true, None::<&str>)?, &MenuItem::with_id(app, "quit", quit, true, None::<&str>)?])
}

/// Searches for lights again. Changes none of them.
/// Only when the user presses the button. Nothing is paired or changed.
#[tauri::command(async)]
fn find_bluetooth_lights() -> Result<Vec<bluetooth_lights::Strip>, String> {
    bluetooth_lights::search()
}

#[tauri::command]
fn find_lights(core: Shared) {
    core.lights.look();
}

/// Other programs that may take the lights back.
#[tauri::command(async)]
fn light_rivals() -> Vec<&'static str> {
    programs::names().map(|all| lights::rivals(all.values().map(|p| p.1.as_str()))).unwrap_or_default()
}

/// Blinks one light for a few seconds, if the app controls them.
#[tauri::command]
fn test_light(core: Shared, id: String) {
    core.lights.test(id);
}

/// Only after the user agreed to it. The page switches it on afterwards.
#[tauri::command(async)]
fn setup_openrgb() -> Result<(), String> {
    openrgb::install()
}

#[tauri::command]
fn get_lights(core: Shared) -> lights::Status {
    core.lights.status()
}

/// A stretch of an effect for the preview: three bytes per light, frame after frame.
#[tauri::command(async)]
fn draw_light(core: Shared, light: effects::Light, lights: usize, from: f64, frames: usize) -> Result<tauri::ipc::Response, String> {
    light.validate()?;
    if !(1..=120).contains(&lights) || !(1..=250).contains(&frames) || !from.is_finite() {
        return Err("That is not a preview".into());
    }
    let pc = core.lights.pc();
    let all: Vec<u8> = (0..frames).flat_map(|f| effects::render(&light, lights, from + f as f64 / lights::FPS, pc)).flatten().collect();
    Ok(tauri::ipc::Response::new(all))
}

#[tauri::command(async)]
fn delete_history(core: Shared) -> Result<(), String> {
    lock(&core.db).clear().map_err(text)?;
    *lock(&core.reset) = true;
    Ok(())
}

#[tauri::command(async)]
fn test_plug(address: String) -> Result<f64, String> {
    meter::read(address.trim())
}

#[derive(Serialize)]
struct TrafficView {
    apps: Vec<AppRow>,
    problem: Option<String>,
}

#[tauri::command(async)]
fn get_traffic(core: Shared) -> TrafficView {
    TrafficView { apps: core.net.apps(), problem: core.net.problem.clone() }
}

#[derive(Serialize)]
struct TrafficHistory {
    total: Bytes,
    apps: Vec<AppDays>,
}

#[tauri::command(async)]
fn get_traffic_days(core: Shared, from: NaiveDate, to: NaiveDate) -> Result<TrafficHistory, String> {
    let (total, apps) = lock(&core.db).traffic(from, to).map_err(text)?;
    Ok(TrafficHistory { total, apps })
}

/// One CSV cell. A name that starts like a formula must not run as one in a spreadsheet.
fn cell(s: &str) -> String {
    let guard = if s.starts_with(['=', '+', '-', '@']) { "'" } else { "" };
    format!("\"{guard}{}\"", s.replace('"', "\"\""))
}

/// Saves a table of every day and app to Downloads and returns where.
#[tauri::command(async)]
fn export_traffic(app: AppHandle, core: Shared, from: NaiveDate, to: NaiveDate) -> Result<String, String> {
    let rows = lock(&core.db).traffic_days(from, to).map_err(text)?;
    if rows.is_empty() {
        return Err("Nothing was recorded on these days".into());
    }
    // The mark and semicolons let Excel open it properly in Polish and other European Windows.
    let mut csv = String::from("\u{feff}Day;App;Path;Downloaded bytes;Uploaded bytes\r\n");
    for (day, a) in rows {
        let path = a.path.filter(|p| *p != a.name).unwrap_or_default();
        let name = if a.name.is_empty() { "Whole PC" } else { &a.name };
        csv += &format!("{day};{};{};{};{}\r\n", cell(name), cell(&path), a.bytes.down, a.bytes.up);
    }
    let name = format!("Ultimate Toolset traffic {from} to {to}, saved {}.csv", Local::now().format("%H-%M-%S"));
    let file = app.path().download_dir().map_err(text)?.join(name);
    std::fs::write(&file, csv).map_err(text)?;
    Ok(file.display().to_string())
}

#[derive(Serialize)]
struct DeviceRow {
    #[serde(flatten)]
    device: Device,
    maker: Option<String>,
    private_mac: bool,
    router: bool,
}

#[derive(Serialize)]
struct DeviceView {
    networks: Vec<Network>,
    devices: Vec<DeviceRow>,
    last_scan: Option<i64>,
}

/// Sends nothing unless `scan` is set, which only the Devices page does.
#[tauri::command(async)]
fn get_devices(core: Shared, scan: bool) -> Result<DeviceView, String> {
    let networks = devices::networks();
    let found = if scan {
        let _one_at_a_time = core.scanning.try_lock().map_err(|_| "A scan is already running")?;
        devices::scan(&networks)?
    } else {
        // Once there is a scan to compare with, only devices that answer now count as here.
        let scanned = lock(&core.db).devices().map_err(text)?.1.is_some();
        devices::known(scanned)
    };
    let (list, last_scan) = {
        let mut db = lock(&core.db);
        db.save_devices(&found, Local::now().timestamp_millis(), scan).map_err(text)?;
        db.devices().map_err(text)?
    };
    let routers: Vec<&String> = networks.iter().flat_map(|n| n.gateways.iter().flatten()).collect();
    let devices = list
        .into_iter()
        .map(|device| DeviceRow {
            maker: devices::maker(&device.mac),
            private_mac: devices::is_private_mac(&device.mac),
            router: device.ips.iter().any(|ip| routers.contains(&ip)),
            device,
        })
        .collect();
    Ok(DeviceView { networks, devices, last_scan })
}

/// One app talking to one address, in one direction.
#[derive(Serialize)]
struct Link {
    #[serde(flatten)]
    to: Destination,
    ports: Vec<u16>,
    /// What the connections are doing now. Empty for past days.
    states: Vec<&'static str>,
    place: Option<Place>,
    listed: Option<Listed>,
}

#[derive(Serialize)]
struct Places {
    links: Vec<Link>,
    /// Smaller ones that were too many to send.
    left_out: u32,
    /// Connections that stay inside the home network.
    local: usize,
    region: Option<Place>,
    data: geo::Status,
    problem: Option<String>,
}

#[derive(serde::Deserialize)]
struct Period {
    from: NaiveDate,
    to: NaiveDate,
}

/// Open connections joined by app, address and direction. Also counts the ones that never reach the internet.
fn live_links(apps: Vec<AppRow>, host: impl Fn(IpAddr) -> Option<String>, now: i64) -> (Vec<(Destination, Vec<u16>, Vec<&'static str>)>, usize) {
    let (mut links, mut local) = (vec![], 0);
    for app in apps {
        let mut mine: std::collections::BTreeMap<(IpAddr, &str), (Destination, Vec<u16>, Vec<&'static str>)> = Default::default();
        for c in app.connections {
            if !geo::is_public(c.remote) {
                local += 1;
                continue;
            }
            let start = c.started.unwrap_or(now);
            let (to, ports, states) = mine.entry((c.remote, c.kind.text())).or_insert_with(|| {
                let to = Destination::new(&app.name, app.path.as_deref(), c.remote, c.kind, host(c.remote), start, now);
                (to, vec![], vec![])
            });
            to.count += 1;
            to.first = to.first.min(start);
            to.bytes.add(c.bytes.unwrap_or_default());
            // The far end's port says what is asked for; for a caller from outside it is this PC's own.
            let port = if c.kind == net::Kind::In { c.local_port } else { c.remote_port };
            if !ports.contains(&port) {
                ports.push(port);
            }
            if !states.contains(&c.state) {
                states.push(c.state);
            }
        }
        links.extend(mine.into_values());
    }
    (links, local)
}

/// Where the connections go: the open ones, or everything on the given days.
#[tauri::command(async)]
fn get_places(core: Shared, period: Option<Period>) -> Result<Places, String> {
    const MOST: u32 = 1500;
    let now = Local::now();
    let (links, left_out, local) = match period {
        None => {
            let (links, local) = live_links(core.net.apps(), |ip| core.net.host(ip), now.timestamp_millis());
            (links, 0, local)
        }
        Some(p) => {
            let (list, all) = lock(&core.db).destinations(p.from, p.to, MOST).map_err(text)?;
            let left_out = all - list.len() as u32;
            (list.into_iter().map(|d| (d, vec![], vec![])).collect(), left_out, 0)
        }
    };
    let links = links
        .into_iter()
        .map(|(to, ports, states)| {
            let ip: Option<IpAddr> = to.ip.parse().ok();
            Link { place: ip.and_then(|i| core.geo.place(i)), listed: ip.and_then(|i| core.threats.find(i)), to, ports, states }
        })
        .collect();
    let problem = core.net.problem.clone();
    Ok(Places { links, left_out, local, region: geo::windows_region(), data: core.geo.status(now.date_naive()), problem })
}

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    size: u64,
}

/// Runs only when the user presses a download button.
#[tauri::command(async)]
fn download_data(app: AppHandle, core: Shared, what: String) -> Result<(), String> {
    let _one_at_a_time = core.downloading.try_lock().map_err(|_| "A download is already running")?;
    match what.as_str() {
        "places" => core.geo.download(Local::now().date_naive(), &|done, size| drop(app.emit("download", Progress { done, size }))),
        "threats" => core.threats.download(),
        _ => Err("There is nothing to download by that name".into()),
    }
}

/// The newer version, if there is one.
#[tauri::command(async)]
fn check_update() -> Result<Option<String>, String> {
    Ok(update::find(&home_dir().map_err(text)?)?.map(|l| l.version))
}

/// Ends the app when it works. The installer opens the new version.
#[tauri::command(async)]
fn install_update(app: AppHandle, core: Shared) -> Result<(), String> {
    let _one_at_a_time = core.downloading.try_lock().map_err(|_| "A download is already running")?;
    let home = home_dir().map_err(text)?;
    let latest = update::find(&home)?.ok_or("This is already the newest version")?;
    let done = update::install(&home, &latest, || core.core_temp.stop());
    if done.is_err() && lock(&core.settings).start_core_temp {
        let _ = core.core_temp.start();
    }
    done?;
    app.exit(0);
    Ok(())
}

// OpenWorld. The interface calls these only for a layer that is on, or for a country or network the user picked.
#[tauri::command(async)]
fn get_layer(core: Shared, name: String) -> Result<world::Layer, String> {
    core.world.layer(&name)
}

#[tauri::command(async)]
fn get_country(core: Shared, number: String, ask: bool) -> Result<world::Layer, String> {
    core.world.country(&number, ask)
}

#[tauri::command(async)]
fn look_up(core: Shared, text: String) -> Result<serde_json::Value, String> {
    core.world.look_up(&text, |ip| core.geo.place(ip))
}

#[tauri::command(async)]
fn get_satellite(kind: String, day: NaiveDate, west: f64, north: f64, width: f64) -> Result<tauri::ipc::Response, String> {
    world::picture(&kind, day, west, north, width).map(tauri::ipc::Response::new)
}

#[tauri::command(async)]
fn get_rain(path: String, z: u32, x: u32, y: u32) -> Result<tauri::ipc::Response, String> {
    world::rain_tile(&path, z, x, y).map(tauri::ipc::Response::new)
}

#[derive(Serialize)]
struct StartupRow {
    #[serde(flatten)]
    entry: startup::Entry,
    signature: Signature,
}

#[derive(Serialize)]
struct SecurityView {
    alerts: Vec<Alert>,
    procs: Vec<Proc>,
    events: Vec<Event>,
    startup: Vec<StartupRow>,
    protection: Protection,
    checked: Option<i64>,
    threats: threats::Status,
    problem: Option<String>,
}

#[tauri::command(async)]
fn get_security(core: Shared) -> Result<SecurityView, String> {
    let alerts = lock(&core.db).alerts().map_err(text)?;
    let f = lock(&core.findings);
    Ok(SecurityView {
        alerts,
        procs: f.procs.clone(),
        events: f.events.iter().cloned().collect(),
        startup: f.startup.iter().cloned().map(|(entry, signature)| StartupRow { entry, signature }).collect(),
        protection: f.protection.clone(),
        checked: f.checked,
        threats: core.threats.status(),
        problem: f.problem.clone(),
    })
}

#[tauri::command(async)]
fn dismiss_alert(core: Shared, key: String, dismissed: bool) -> Result<(), String> {
    lock(&core.db).dismiss_alert(&key, dismissed).map_err(text)?;
    count_alerts(&core);
    Ok(())
}

#[tauri::command(async)]
fn dismiss_alerts(core: Shared, keys: Vec<String>) -> Result<(), String> {
    let done = keys.iter().try_for_each(|key| lock(&core.db).dismiss_alert(key, true)).map_err(text);
    count_alerts(&core);
    done
}

#[tauri::command(async)]
fn get_programs(core: Shared) -> Vec<programs::Running> {
    let procs = lock(&core.findings).procs.clone();
    programs::list(procs)
}

#[tauri::command(async)]
fn close_programs(which: Vec<programs::Which>, force: bool) -> programs::Closed {
    programs::close(&which, force)
}

/// Bare colour dots, so nothing has to be packed for the way to the page. Empty when the program has no icon.
#[tauri::command(async)]
fn get_icon(path: String) -> tauri::ipc::Response {
    tauri::ipc::Response::new(icons::of(&path).unwrap_or_default())
}

#[tauri::command(async)]
fn show_program(pid: u32) -> Result<(), String> {
    pick_out(Path::new(&net::process_path(pid).ok_or("Windows doesn't show where this program is")?))
}

/// Reads what Windows says about itself. Runs when the Diagnostics page is opened or the button is pressed.
#[tauri::command(async)]
fn get_diagnosis(core: Shared) -> Result<diagnose::Diagnosis, String> {
    diagnosis(&core)
}

fn diagnosis(core: &Core) -> Result<diagnose::Diagnosis, String> {
    let now = Local::now().timestamp_millis();
    let cpu = lock(&core.db).cpu(now - 3_600_000).map_err(text)?;
    let settings = lock(&core.settings).clone();
    let (protection, names) = {
        let f = lock(&core.findings);
        (f.protection.clone(), f.procs.iter().map(|p| (p.pid, p.name.clone())).collect::<std::collections::HashMap<_, _>>())
    };
    let latest = lock(&core.latest).clone();
    let known = diagnose::Known {
        uptime: latest.as_ref().and_then(|s| s.uptime),
        volumes: latest.iter().flat_map(|s| &s.volumes).filter(|v| v.total > 0).map(|v| (v.mount.clone(), v.free, (v.total - v.free) as f64 / v.total as f64 * 100.0)).collect(),
        lives: latest.iter().flat_map(|s| &s.drive_health).map(|d| (d.number, 100u8.saturating_sub(d.wear_pct))).collect(),
        warn_disk: settings.warn_disk_pct,
        warn_cpu_temp: settings.warn_cpu_temp,
        cpu,
        protection,
    };
    let mut d = diagnose::read(known, core.inventory.get(), now);
    for p in &mut d.ports {
        // Windows hides the path of its protected programs, but not their name.
        p.program = p.program.take().or_else(|| names.get(&p.pid).cloned());
    }
    Ok(d)
}

/// Pings the router, Cloudflare and Google, and looks up five names. Only when the user presses the button.
#[tauri::command(async)]
fn test_line() -> line::Test {
    line::test()
}

/// Knocks on ports of devices on the user's own home network. Refuses every other address.
#[tauri::command(async)]
fn start_ports(core: Shared, addresses: Vec<std::net::Ipv4Addr>, reach: ports::Reach) -> Result<(), String> {
    core.ports.start(addresses, reach)
}

#[tauri::command(async)]
fn stop_ports(core: Shared) {
    core.ports.stop();
}

#[tauri::command(async)]
fn get_ports(core: Shared) -> ports::View {
    core.ports.view()
}

/// Reads packets on this PC only. `contents` is set only after the user agreed to it in a dialog.
#[tauri::command(async)]
fn start_packets(core: Shared, contents: bool) -> Result<(), String> {
    core.capture.start(contents)
}

#[tauri::command(async)]
fn stop_packets(core: Shared) {
    core.capture.stop();
}

#[tauri::command(async)]
fn clear_packets(core: Shared) {
    core.capture.clear();
}

#[tauri::command(async)]
fn get_packets(core: Shared, filter: String) -> capture::View {
    core.capture.view(&core.net, &filter)
}

#[tauri::command(async)]
fn get_packet(core: Shared, n: u64) -> Option<capture::Detail> {
    core.capture.detail(n)
}

#[tauri::command(async)]
fn save_packets(app: AppHandle, core: Shared, filter: String) -> Result<String, String> {
    let made = core.capture.save(&filter)?;
    let file = app.path().download_dir().map_err(text)?.join(format!("Ultimate Toolset packets, {}.pcapng", Local::now().format("%Y-%m-%d %H-%M-%S")));
    std::fs::write(&file, made).map_err(text)?;
    Ok(file.display().to_string())
}

#[tauri::command(async)]
fn open_tool(name: String) -> Result<(), String> {
    diagnose::open(&name)
}

#[tauri::command(async)]
fn make_report(core: Shared, sections: Vec<String>, from: NaiveDate, to: NaiveDate) -> Result<report::Report, String> {
    let made = report::make(&core, &sections, from, to)?;
    lock(&core.report).0 = Some(made.clone());
    Ok(made)
}

/// Saves the report on screen to Downloads and returns where. `words` are its texts in the language of the page. JSON is
/// for other programs, so it stays as it is.
#[tauri::command(async)]
fn save_report(app: AppHandle, core: Shared, window: WebviewWindow, format: String, words: HashMap<String, String>) -> Result<String, String> {
    let say = |t: &str| words.get(t).cloned().unwrap_or_else(|| t.into());
    let made = lock(&core.report).0.clone().ok_or("Make a report first")?;
    let stem = format!("Ultimate Toolset report {} to {}, saved {}", made.from, made.to, Local::now().format("%H-%M-%S"));
    let file = app.path().download_dir().map_err(text)?.join(format!("{stem}.{format}"));
    match format.as_str() {
        "txt" => std::fs::write(&file, made.text(&say)).map_err(text)?,
        "csv" => std::fs::write(&file, made.csv(&say)).map_err(text)?,
        "json" => std::fs::write(&file, serde_json::to_vec_pretty(&made).map_err(text)?).map_err(text)?,
        "pdf" => report::pdf(&window, &file)?,
        _ => return Err("There is no such kind of file".into()),
    }
    lock(&core.report).1 = Some(file.clone());
    Ok(file.display().to_string())
}

/// Opens the folder with the last saved report picked out.
#[tauri::command(async)]
fn show_report(core: Shared) -> Result<(), String> {
    let file = lock(&core.report).1.clone().filter(|f| f.exists()).ok_or("That report is no longer there")?;
    pick_out(&file)
}

/// Opens Explorer with this file or folder picked out.
fn pick_out(file: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let explorer = std::path::Path::new(&std::env::var("SystemRoot").map_err(text)?).join("explorer.exe");
    std::process::Command::new(explorer).raw_arg(format!("/select,\"{}\"", file.display())).spawn().map(drop).map_err(text)
}

#[tauri::command(async)]
fn start_space(core: Shared, drive: String) -> Result<(), String> {
    let volume = lock(&core.latest).as_ref().and_then(|s| s.volumes.iter().find(|v| v.mount == drive).cloned()).ok_or("That drive is not there")?;
    let mut space = lock(&core.space);
    if let Some(old) = space.take() {
        old.stop();
    }
    *space = Some(space::Scan::start(&format!("{drive}\\"), volume.total.saturating_sub(volume.free)));
    Ok(())
}

#[tauri::command]
fn stop_space(core: Shared) {
    if let Some(s) = &*lock(&core.space) {
        s.stop();
    }
}

fn scan(core: &Core) -> Option<Arc<space::Scan>> {
    lock(&core.space).clone()
}

#[tauri::command(async)]
fn get_space(core: Shared, id: u32, parts: u64) -> Option<space::View> {
    scan(&core)?.view(id, parts)
}

#[tauri::command(async)]
fn list_space(core: Shared, id: u32, biggest: bool) -> Option<Vec<space::Block>> {
    let s = scan(&core)?;
    if biggest { s.biggest(id) } else { s.list(id) }
}

/// The name of the task. Test copies have their own.
fn task_name(app: &AppHandle) -> String {
    let id = &app.config().identifier;
    if id == "com.kanski.toolset" { "Ultimate Toolset".into() } else { format!("Ultimate Toolset ({id})") }
}

#[tauri::command(async)]
fn get_autostart(app: AppHandle) -> bool {
    autostart::is_on(&task_name(&app))
}

#[tauri::command(async)]
fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    autostart::set(&task_name(&app), on, &data_dir().map_err(text)?)
}

#[tauri::command(async)]
fn get_space_endings(core: Shared, id: u32) -> Option<Vec<space::Ending>> {
    scan(&core)?.endings(id)
}

#[tauri::command(async)]
fn get_space_path(core: Shared, dir: u32, file: Option<u32>) -> Result<String, String> {
    scan(&core).and_then(|s| s.path(dir, file)).ok_or("It is no longer there".into())
}

#[tauri::command(async)]
fn show_space(core: Shared, dir: u32, file: Option<u32>) -> Result<(), String> {
    let place = scan(&core).and_then(|s| s.place(dir, file)).ok_or("This belongs to Windows, or it is no longer there")?;
    pick_out(&place)
}

#[tauri::command(async)]
fn get_firewall() -> Result<firewall::View, String> {
    firewall::view()
}

#[tauri::command(async)]
fn switch_rule(id: String, on: bool) -> Result<(), String> {
    firewall::switch(&id, on)
}

/// Blocks an address when one is given, otherwise the program.
#[tauri::command(async)]
fn block(path: Option<String>, ip: Option<IpAddr>) -> Result<(), String> {
    match (ip, path) {
        (Some(ip), _) => firewall::block(firewall::Target::Address(ip)),
        (None, Some(path)) => firewall::block(firewall::Target::Program(path)),
        _ => Err("There is nothing to block".into()),
    }
}

#[tauri::command(async)]
fn delete_rule(name: String) -> Result<(), String> {
    firewall::delete(&name)
}

fn window_theme(s: &Settings) -> Theme {
    if s.is_light() { Theme::Light } else { Theme::Dark }
}

/// The web view is not told about minimising and would keep drawing at full speed, so it is switched off by hand.
fn pause_when_minimised(window: &WebviewWindow) {
    let w = window.clone();
    let paused = AtomicBool::new(false);
    window.on_window_event(move |event| {
        if let WindowEvent::Resized(_) = event {
            let minimised = w.is_minimized().unwrap_or(false);
            if paused.swap(minimised, Ordering::Relaxed) != minimised {
                let view: &Webview = w.as_ref();
                let _ = if minimised { view.hide() } else { view.show() };
            }
        }
    });
}

fn home_dir() -> std::io::Result<PathBuf> {
    Ok(std::env::current_exe()?.parent().ok_or(std::io::ErrorKind::NotFound)?.into())
}

/// Beside the program, so the data stays on the drive the user put the app on.
fn data_dir() -> std::io::Result<PathBuf> {
    let dir = home_dir()?.join("data");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The part that draws the window runs with ordinary rights even when the app is an administrator, and those can't write into
/// Program Files.
fn webview_dir(app: &AppHandle) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let beside = data_dir()?.join("webview");
    Ok(if in_program_files(&beside) { app.path().app_local_data_dir()?.join("webview") } else { beside })
}

fn in_program_files(dir: &Path) -> bool {
    let dir = dir.to_string_lossy().to_lowercase();
    ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"].iter().filter_map(|v| std::env::var(v).ok()).any(|p| dir.starts_with(&format!(r"{}\", p.to_lowercase())))
}

/// WebView2's newer drawing engine, Graphite, stops the window for up to 0.8 s whenever a page needs a glow or a shadow it hasn't
/// drawn before. The older one takes a third to a fifth of that. The rest is what Tauri sets by itself. Every window needs the same text,
/// because they share a folder.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SkiaGraphite --autoplay-policy=no-user-gesture-required";

fn build_window(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let theme = window_theme(&lock(&app.state::<Arc<Core>>().settings));
    let window = WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?.data_directory(webview_dir(app)?).additional_browser_args(BROWSER_ARGS).theme(Some(theme)).build()?;
    pause_when_minimised(&window);
    let app = app.clone();
    window.on_window_event(move |event| {
        // Then a cooler's screen still has a window of its own, so the app isn't told to end.
        if let WindowEvent::Destroyed = event
            && app.state::<Arc<Core>>().screen.is_on()
        {
            stay(&app);
        }
    });
    Ok(())
}

/// Only the icon by the clock is left.
fn stay(app: &AppHandle) {
    // Up to a hundred megabytes that only the page needs.
    if let Some(scan) = lock(&app.state::<Arc<Core>>().space).take() {
        scan.stop();
    }
    if let Some(tray) = app.tray_by_id("tray") {
        let _ = tray.set_visible(true);
    }
}

/// Brings the window to the front, or back if only the icon by the clock was left.
fn open_window(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else {
        // Building one from here would wait for the very thread it is on.
        let app = app.clone();
        thread::spawn(move || {
            if build_window(&app).is_ok()
                && let Some(tray) = app.tray_by_id("tray")
            {
                let _ = tray.set_visible(false);
            }
        });
        return;
    };
    let _ = w.unminimize();
    let _ = w.set_focus();
}

pub fn run() {
    tauri::Builder::default()
        // Two copies would count the same energy twice.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| open_window(app)))
        .setup(|app| {
            let dir = data_dir()?;
            update::tidy(&dir);
            let db = Db::open(&dir.join("kanski.db"))?;
            let settings = db.settings()?;
            // The live charts pick up where the last run stopped, if that was a moment ago.
            let now = Local::now().timestamp_millis();
            let recent = db.history(now - LIVE_MS, now)?.points.into();
            let core = Arc::new(Core {
                db: Mutex::new(db),
                settings: Mutex::new(settings),
                latest: Mutex::default(),
                recent: Mutex::new(recent),
                plug: Mutex::default(),
                inventory: OnceLock::new(),
                net: Net::start(),
                capture: Default::default(),
                ports: Default::default(),
                scanning: Mutex::default(),
                geo: Geo::new(dir.join("geo")),
                threats: Threats::new(dir.join("threats")),
                world: World::new(&dir),
                core_temp: Default::default(),
                screen: screen::Engine::open(&dir),
                lights: Default::default(),
                space: Mutex::default(),
                downloading: Mutex::default(),
                report: Mutex::default(),
                findings: Mutex::default(),
                alerts: AtomicUsize::new(0),
                unsaved: Mutex::default(),
                reset: Mutex::default(),
            });
            app.manage(core.clone());
            // Started by Windows, it waits by the clock and leaves the screen alone.
            let quiet = std::env::args().any(|a| a == autostart::QUIET);
            if !quiet {
                build_window(app.handle())?;
            }
            let menu = tray_menu(app.handle(), &lock(&core.settings).language)?;
            let tray = TrayIconBuilder::with_id("tray")
                .tooltip("Ultimate Toolset")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| if e.id() == "quit" { app.exit(0) } else { open_window(app) })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        open_window(tray.app_handle());
                    }
                });
            app.default_window_icon().cloned().into_iter().fold(tray, |t, icon| t.icon(icon)).build(app)?.set_visible(quiet)?;
            let (handle, for_plug, for_watch) = (app.handle().clone(), core.clone(), core.clone());
            if lock(&core.settings).start_core_temp {
                let core = core.clone();
                // Not installed is fine: the CPU card says what is missing.
                thread::spawn(move || drop(core.core_temp.start()));
            }
            core.lights.want(lock(&core.settings).lights.clone());
            screen::apply(app.handle());
            let for_lights = core.clone();
            core.lights.start(move || for_lights.board().map(String::from));
            let (for_tokens, tokens_app) = (core.clone(), app.handle().clone());
            thread::spawn(move || tokens::watch(tokens_app, for_tokens));
            if let Some(folder) = std::env::current_exe().ok().as_deref().and_then(std::path::Path::parent) {
                capture::remove_old_log(folder);
            }
            let for_changes = core.clone();
            thread::spawn(move || changes::watch(for_changes));
            let for_news = core.clone();
            thread::spawn(move || news::watch(move || lock(&for_news.settings).auto_news));
            thread::spawn(move || security_watch(for_watch));
            thread::spawn(move || sampler(handle, core));
            thread::spawn(move || plug_poller(for_plug));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            assistant::ask,
            assistant::stop_answer,
            assistant::get_assistant,
            assistant::get_readings,
            assistant::set_key,
            assistant::open_key_page,
            assistant::setup_ollama,
            assistant::start_ollama,
            assistant::load_model,
            assistant::stop_model,
            get_snapshot,
            get_inventory,
            get_history,
            get_energy,
            get_settings,
            get_autostart,
            set_autostart,
            start_space,
            stop_space,
            get_space,
            list_space,
            get_space_endings,
            get_space_path,
            show_space,
            test_line,
            find_lights,
            find_bluetooth_lights,
            get_lights,
            setup_openrgb,
            test_light,
            light_rivals,
            draw_light,
            save_settings,
            delete_history,
            test_plug,
            get_traffic,
            get_traffic_days,
            export_traffic,
            get_devices,
            get_places,
            download_data,
            check_update,
            install_update,
            get_layer,
            get_country,
            look_up,
            get_satellite,
            get_rain,
            get_security,
            dismiss_alert,
            dismiss_alerts,
            get_programs,
            close_programs,
            show_program,
            get_icon,
            get_bill,
            save_bill,
            start_ports,
            stop_ports,
            get_ports,
            start_packets,
            stop_packets,
            clear_packets,
            get_packets,
            get_packet,
            save_packets,
            news::get_news,
            changes::get_changes,
            changes::compare_change,
            tokens::get_tokens,
            tokens::add_chats,
            chime::play_chime,
            news::open_story,
            crypto::get_coins,
            crypto::get_coins_of,
            crypto::find_coins,
            crypto::get_coin_days,
            crypto::get_coin_market,
            screen::get_screen,
            screen::save_screen,
            screen::get_screen_view,
            screen::screen_frame,
            get_firewall,
            switch_rule,
            block,
            delete_rule,
            get_diagnosis,
            open_tool,
            make_report,
            save_report,
            show_report
        ])
        .build(tauri::generate_context!())
        .expect("Ultimate Toolset could not start")
        .run(|app, event| {
            // The window is gone, and with it most of the memory. Moving lights still need someone to move them.
            if let RunEvent::ExitRequested { code: None, api, .. } = &event {
                let core = app.state::<Arc<Core>>();
                if core.screen.is_on() || lock(&core.settings).keep_lights && core.lights.needs_app() {
                    api.prevent_exit();
                    stay(app);
                }
            }
            if let RunEvent::Exit = event {
                let core = app.state::<Arc<Core>>();
                core.capture.stop();
                core.lights.stop();
                core.core_temp.stop();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(w: Option<f64>) -> Point {
        Point { total_w: w, cpu_pct: Some(10.0), ..Default::default() }
    }

    #[test]
    fn pending_row_averages_and_adds_energy() {
        let mut p = Pending::default();
        p.add(&point(Some(100.0)), 9.0, false);
        p.add(&point(Some(200.0)), 1.0, false);
        p.add(&point(None), 5.0, false);
        let r = p.into_row(7);
        assert!((r.point.total_w.unwrap() - 110.0).abs() < 1e-9);
        assert_eq!((r.min_w, r.max_w, r.secs), (Some(100.0), Some(200.0), 15.0));
        assert!((r.wh - 1100.0 / 3600.0).abs() < 1e-9);
        assert_eq!(r.point.gpu_w, None);
    }

    #[test]
    fn report_cells_are_quoted_and_never_formulas() {
        assert_eq!(cell("a;\"b\".exe"), "\"a;\"\"b\"\".exe\"");
        assert_eq!(cell("=cmd()"), "\"'=cmd()\"");
    }

    #[test]
    fn live_links_join_by_app_address_and_direction() {
        let c = |remote: &str, kind, state, started| net::Connection {
            pid: 1, protocol: "TCP", kind, local_port: 5000, remote: remote.parse().unwrap(), remote_port: 443, state,
            started: Some(started), bytes: Some(Bytes { down: 10, up: 1 }),
        };
        use net::Kind::{In, Out};
        let app = AppRow {
            name: "a.exe".into(), path: None, down_bps: None, up_bps: None, total: None,
            connections: vec![c("8.8.8.8", Out, "Established", 50), c("8.8.8.8", Out, "Closing", 20), c("8.8.8.8", In, "Established", 90), c("192.168.1.1", Out, "Established", 1)],
        };
        let (links, local) = live_links(vec![app], |_| Some("dns.google".into()), 100);
        assert_eq!((links.len(), local), (2, 1));
        let (to, ports, states) = links.iter().find(|l| l.0.kind == "out").unwrap();
        assert_eq!((to.count, to.first, to.bytes, to.host.as_deref()), (2, 20, Bytes { down: 20, up: 2 }, Some("dns.google")));
        assert_eq!((ports.as_slice(), states.len()), ([443].as_slice(), 2));
        assert_eq!(links.iter().find(|l| l.0.kind == "in").unwrap().1, [5000]);
    }

    fn sample(cpu: Option<f64>) -> Sample {
        Sample {
            cpu: Cpu { usage: 1.0, cores: vec![], mhz: None, temp: None },
            gpu: None,
            memory: Memory { total: 1, used: 1, available: 0 },
            volumes: vec![],
            drive_health: vec![],
            apps: vec![],
            cpu_package_w: cpu,
            cpu_cores_w: None,
            ram_w: Some(0.0),
            gpu_board_w: Some(14.0),
        }
    }

    #[test]
    fn estimate_parts_add_up_to_the_total() {
        let p = measure(&sample(Some(16.0)), &Settings::default(), None);
        let parts = 16.0 + 14.0 + p.allowance_w.unwrap() + p.loss_w.unwrap();
        assert!((parts - p.total.value.unwrap()).abs() < 1e-9);
        assert_eq!(p.extras[0].reading.source, Source::Unavailable);
    }

    #[test]
    fn plug_replaces_the_estimate_and_a_failed_plug_does_not() {
        let cfg = Settings::default();
        let p = measure(&sample(None), &cfg, Some(Ok(88.0)));
        assert_eq!((p.total.value, p.total.source, p.allowance_w), (Some(88.0), Source::Measured, None));
        let p = measure(&sample(Some(16.0)), &cfg, Some(Err("No answer".into())));
        assert_eq!(p.total.source, Source::Estimated);
    }
}
