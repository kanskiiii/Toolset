//! Live readings: Windows performance counters, sysinfo and the graphics card's driver.
use crate::gpu::Card;
use nvml_wrapper::{
    Nvml,
    enum_wrappers::device::{Clock, TemperatureSensor},
};
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Instant;
use sysinfo::{Disks, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeLogPage, PropertyStandardQuery, ProtocolTypeNvme,
    StorageDeviceProtocolSpecificProperty,
};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::{HSTRING, PCWSTR};

/// A set of Windows performance counters, added by English name so any Windows language works.
pub struct Counters {
    query: PDH_HQUERY,
    handles: Vec<Option<PDH_HCOUNTER>>,
}

impl Counters {
    pub fn new(paths: &[&str]) -> Self {
        let mut query = PDH_HQUERY::default();
        unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
        let handles = paths
            .iter()
            .map(|p| {
                let mut h = PDH_HCOUNTER::default();
                (unsafe { PdhAddEnglishCounterW(query, &HSTRING::from(*p), 0, &mut h) } == 0).then_some(h)
            })
            .collect();
        unsafe { PdhCollectQueryData(query) };
        Self { query, handles }
    }

    pub fn collect(&self) {
        unsafe { PdhCollectQueryData(self.query) };
    }

    /// Everything a counter with a star in its path found, by name.
    pub fn each(&self, counter: usize) -> Vec<(String, f64)> {
        let Some(h) = self.handles[counter] else { return vec![] };
        let (mut bytes, mut count) = (0u32, 0u32);
        unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut bytes, &mut count, None) };
        // The names lie behind the items in the same memory, so it is sized in bytes and rounded up.
        let mut items: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::with_capacity((bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()));
        if bytes == 0 || unsafe { PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items.as_mut_ptr())) } != 0 {
            return vec![];
        }
        unsafe { items.set_len(count as usize) };
        items.iter().filter(|i| i.FmtValue.CStatus <= 1).map(|i| unsafe { (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue) }).collect()
    }

    fn read(&self) -> Vec<Option<f64>> {
        let collected = unsafe { PdhCollectQueryData(self.query) } == 0;
        self.handles
            .iter()
            .map(|h| {
                let mut v = PDH_FMT_COUNTERVALUE::default();
                let ok = unsafe { PdhGetFormattedCounterValue((*h)?, PDH_FMT_DOUBLE, None, &mut v) } == 0;
                (collected && ok && v.CStatus <= 1).then_some(unsafe { v.Anonymous.doubleValue })
            })
            .collect()
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Cpu {
    pub usage: f64,
    pub cores: Vec<f64>,
    pub mhz: Option<f64>,
    /// Hottest core, only while Core Temp runs.
    pub temp: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Gpu {
    pub name: String,
    pub usage: Option<f64>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub temp: Option<f64>,
    pub core_mhz: Option<u32>,
    pub memory_mhz: Option<u32>,
    pub fan_pct: Option<u32>,
    pub fan_rpm: Option<u32>,
    pub limit_w: Option<f64>,
    /// Part of the processor, whose power already counts it.
    pub built_in: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Memory {
    pub total: u64,
    pub used: u64,
    pub available: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Volume {
    pub mount: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub read_bps: f64,
    pub write_bps: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct App {
    pub name: String,
    pub count: usize,
    pub memory: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DriveHealth {
    pub number: u32,
    pub temp: f64,
    /// Share of the drive's rated life used so far. Can pass 100.
    pub wear_pct: u8,
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub cpu: Cpu,
    pub gpu: Option<Gpu>,
    pub memory: Memory,
    pub volumes: Vec<Volume>,
    pub drive_health: Vec<DriveHealth>,
    pub apps: Vec<App>,
    pub cpu_package_w: Option<f64>,
    pub cpu_cores_w: Option<f64>,
    pub ram_w: Option<f64>,
    pub gpu_board_w: Option<f64>,
}

pub struct Sensors {
    counters: Counters,
    system: System,
    disks: Disks,
    nvml: Option<Nvml>,
    /// Only looked for when NVIDIA's driver isn't there.
    card: Option<Card>,
    pub drives: Vec<u32>,
    drive_health: Vec<DriveHealth>,
    apps: Vec<App>,
    slow_at: Option<Instant>,
    disks_at: Instant,
}

const COUNTERS: [&str; 8] = [
    r"\Energy Meter(RAPL_Package0_PKG)\Power",
    r"\Energy Meter(RAPL_Package0_PP0)\Power",
    r"\Energy Meter(RAPL_Package0_DRAM)\Power",
    r"\Processor Information(_Total)\Processor Frequency",
    r"\Processor Information(_Total)\% Processor Performance",
    // The names some AMD processors use instead.
    r"\Energy Meter(Current Socket Energy)\Power",
    r"\Energy Meter(Apu Energy)\Power",
    r"\Energy Meter(VDDCR_VDD Energy)\Power",
];

impl Sensors {
    /// `drives` are the physical drive numbers whose health log should be read.
    /// `drives` starts empty.
    pub fn new() -> Result<Self, String> {
        let mut system = System::new().map_err(|e| e.to_string())?;
        system.refresh_cpu_usage();
        let nvml = Nvml::init().ok().filter(|n| n.device_count().is_ok_and(|n| n > 0));
        Ok(Self {
            counters: Counters::new(&COUNTERS),
            system,
            disks: Disks::new_with_refreshed_list().map_err(|e| e.to_string())?,
            card: if nvml.is_none() { Card::find() } else { None },
            nvml,
            drives: vec![],
            drive_health: vec![],
            apps: vec![],
            slow_at: None,
            disks_at: Instant::now(),
        })
    }

    pub fn sample(&mut self) -> Sample {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        // Walking every process is the expensive part, and memory use changes slowly.
        if self.slow_at.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            self.slow_at = Some(Instant::now());
            self.apps = self.top_apps();
            self.drive_health = self.drives.iter().filter_map(|&n| drive_health(n)).collect();
        }

        let c = self.counters.read();
        let watts = |i: usize| c[i].map(|mw| mw / 1000.0);
        let (gpu, gpu_board_w) = self.gpu();

        self.disks.refresh(true);
        let secs = self.disks_at.elapsed().as_secs_f64().max(0.001);
        self.disks_at = Instant::now();

        Sample {
            cpu: Cpu {
                usage: self.system.global_cpu_usage() as f64,
                cores: self.system.cpus().iter().map(|c| c.usage() as f64).collect(),
                mhz: c[3].zip(c[4]).map(|(base, pct)| base * pct / 100.0),
                temp: crate::core_temp::hottest(),
            },
            gpu,
            memory: Memory {
                total: self.system.total_memory(),
                used: self.system.used_memory(),
                available: self.system.available_memory(),
            },
            volumes: self
                .disks
                .iter()
                .map(|d| Volume {
                    mount: d.mount_point().to_string_lossy().trim_end_matches('\\').into(),
                    label: d.name().to_string_lossy().into(),
                    total: d.total_space(),
                    free: d.available_space(),
                    read_bps: d.usage().read_bytes as f64 / secs,
                    write_bps: d.usage().written_bytes as f64 / secs,
                })
                .collect(),
            drive_health: self.drive_health.clone(),
            apps: self.apps.clone(),
            cpu_package_w: watts(0).or(watts(5)).or(watts(6)).or_else(crate::core_temp::watts),
            cpu_cores_w: watts(1).or(watts(7)),
            ram_w: watts(2),
            gpu_board_w,
        }
    }

    // shortcut: one card only, NVIDIA's first, extend when someone wants two side by side.
    fn gpu(&self) -> (Option<Gpu>, Option<f64>) {
        let Some(d) = self.nvml.as_ref().and_then(|n| n.device_by_index(0).ok()) else { return self.card.as_ref().map(Card::read).map_or((None, None), |(g, w)| (Some(g), w)) };
        let memory = d.memory_info().ok();
        let gpu = Gpu {
            name: d.name().unwrap_or_else(|_| "NVIDIA GPU".into()),
            usage: d.utilization_rates().ok().map(|u| u.gpu as f64),
            vram_used: memory.as_ref().map(|m| m.used),
            vram_total: memory.as_ref().map(|m| m.total),
            temp: d.temperature(TemperatureSensor::Gpu).ok().map(f64::from),
            core_mhz: d.clock_info(Clock::Graphics).ok(),
            memory_mhz: d.clock_info(Clock::Memory).ok(),
            fan_pct: d.fan_speed(0).ok(),
            fan_rpm: None,
            limit_w: d.enforced_power_limit().ok().map(|mw| mw as f64 / 1000.0),
            built_in: false,
        };
        (Some(gpu), d.power_usage().ok().map(|mw| mw as f64 / 1000.0))
    }

    fn top_apps(&mut self) -> Vec<App> {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_memory(),
        );
        let mut by_name: HashMap<String, (usize, u64)> = HashMap::new();
        for p in self.system.processes().values() {
            let e = by_name.entry(p.name().to_string_lossy().into_owned()).or_default();
            e.0 += 1;
            e.1 += p.memory();
        }
        let mut apps: Vec<App> =
            by_name.into_iter().map(|(name, (count, memory))| App { name, count, memory }).collect();
        apps.sort_by_key(|a| std::cmp::Reverse(a.memory));
        apps.truncate(8);
        apps
    }
}

/// Reads an NVMe drive's own health log. Opened without read or write access, so no admin is needed.
/// Drives that are not NVMe do not answer and are left out.
fn drive_health(number: u32) -> Option<DriveHealth> {
    const LOG_BYTES: u32 = 512;
    // STORAGE_PROPERTY_QUERY (8 bytes) followed by STORAGE_PROTOCOL_SPECIFIC_DATA (40 bytes) and the log.
    const LOG_AT: usize = 48;
    let mut buffer = [0u32; (LOG_AT + LOG_BYTES as usize) / 4];
    buffer[..8].copy_from_slice(&[
        StorageDeviceProtocolSpecificProperty.0 as u32,
        PropertyStandardQuery.0 as u32,
        ProtocolTypeNvme.0 as u32,
        NVMeDataTypeLogPage.0 as u32,
        2,  // the SMART / health log page
        0,  // whole drive
        40, // where the log starts, counted from the protocol data
        LOG_BYTES,
    ]);
    let size = size_of_val(&buffer) as u32;
    let mut got = 0u32;
    unsafe {
        let drive = CreateFileW(
            &HSTRING::from(format!(r"\\.\PhysicalDrive{number}")),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        let result = DeviceIoControl(
            drive,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(buffer.as_ptr() as *const c_void),
            size,
            Some(buffer.as_mut_ptr() as *mut c_void),
            size,
            Some(&mut got),
            None,
        );
        let _ = CloseHandle(drive);
        result.ok()?;
    }
    let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_ne_bytes()).collect();
    (got as usize >= bytes.len()).then(|| parse_health(number, &bytes[LOG_AT..])).flatten()
}

fn parse_health(number: u32, log: &[u8]) -> Option<DriveHealth> {
    let kelvin = u16::from_le_bytes([*log.get(1)?, *log.get(2)?]);
    // An all-zero log means the drive filled nothing in.
    (kelvin > 0).then(|| DriveHealth { number, temp: kelvin as f64 - 273.0, wear_pct: log.get(5).copied().unwrap_or(0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_log_is_read_from_the_right_bytes() {
        let mut log = [0u8; 512];
        assert_eq!(parse_health(1, &log), None);
        (log[1], log[2], log[5]) = (0x3a, 0x01, 7);
        assert_eq!(parse_health(1, &log), Some(DriveHealth { number: 1, temp: 41.0, wear_pct: 7 }));
    }

    /// Run by hand and compare with nvidia-smi and Task Manager:
    /// `cargo test live -- --ignored --nocapture`
    #[test]
    #[ignore = "reads this PC's real sensors"]
    fn live() {
        let mut s = Sensors { drives: vec![0, 1], ..Sensors::new().unwrap() };
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            println!("{:#?}", s.sample());
        }
    }
}
