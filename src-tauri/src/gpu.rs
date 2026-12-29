//! Graphics cards that don't have NVIDIA's driver. Windows itself gives the load, memory, temperature and clocks of any brand,
//! and AMD's driver adds power, fan and more exact values.
use crate::sensors::{Counters, Gpu};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::collections::HashMap;
use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_NODE_PERFDATA, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter,
    D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_NODEPERFDATA, KMTQUERYADAPTERINFOTYPE,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIFactory6};
use windows::Win32::System::Com::CoTaskMemAlloc;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{s, w};

const AMD: u32 = 0x1002;
const BRANDS: [u32; 3] = [AMD, 0x8086, 0x10DE];

pub struct Card {
    name: String,
    vram: u64,
    adapter: u32,
    luid: String,
    counters: Counters,
    amd: Option<Amd>,
}

impl Card {
    /// The strongest card Windows knows. Virtual displays are left out.
    // shortcut: one card only, extend when someone wants two side by side.
    pub fn find() -> Option<Self> {
        let factory: IDXGIFactory6 = unsafe { CreateDXGIFactory1() }.ok()?;
        let d = (0..16)
            .map_while(|i| unsafe { factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) }.ok())
            .filter_map(|a| unsafe { a.GetDesc1() }.ok())
            .find(|d| BRANDS.contains(&d.VendorId))?;
        let name = String::from_utf16_lossy(&d.Description).trim_matches(['\0', ' ']).to_string();
        let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: d.AdapterLuid, hAdapter: 0 };
        let adapter = if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) }.is_ok() { open.hAdapter } else { 0 };
        Some(Self {
            amd: (d.VendorId == AMD).then(|| Amd::open(&name)).flatten(),
            name,
            vram: d.DedicatedVideoMemory as u64,
            adapter,
            luid: format!("luid_0x{:08x}_0x{:08x}_", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart),
            counters: Counters::new(&[r"\GPU Engine(*)\Utilization Percentage", r"\GPU Adapter Memory(*)\Dedicated Usage"]),
        })
    }

    /// The readings and the power of the card.
    pub fn read(&self) -> (Gpu, Option<f64>) {
        self.counters.collect();
        let used = self.counters.each(1).into_iter().find(|(n, _)| n.to_lowercase().starts_with(&self.luid)).map(|(_, v)| v as u64);
        let whole: Option<D3DKMT_ADAPTER_PERFDATA> = self.ask(KMTQAITYPE_ADAPTERPERFDATA);
        let engine: Option<D3DKMT_NODE_PERFDATA> = self.ask(KMTQAITYPE_NODEPERFDATA);
        let some = |v: u32| (v > 0).then_some(v);
        let mhz = |hz: u64| some((hz / 1_000_000) as u32);
        let own = self.amd.as_ref().and_then(Amd::read).unwrap_or_default();
        let gpu = Gpu {
            name: self.name.clone(),
            usage: own.usage.or_else(|| busiest(&self.counters.each(0), &self.luid)),
            vram_used: used,
            vram_total: (self.vram > 0).then_some(self.vram),
            // Windows gives tenths of a degree.
            temp: own.temp.or_else(|| whole.and_then(|p| some(p.Temperature)).map(|t| t as f64 / 10.0)),
            core_mhz: own.core_mhz.or_else(|| engine.and_then(|e| mhz(e.Frequency))),
            memory_mhz: own.memory_mhz.or_else(|| whole.and_then(|p| mhz(p.MemoryFrequency))),
            fan_pct: own.fan_pct,
            fan_rpm: own.fan_rpm.or_else(|| whole.and_then(|p| some(p.FanRPM))),
            limit_w: None,
            built_in: self.amd.as_ref().is_some_and(|a| a.built_in),
        };
        (gpu, own.watts)
    }

    fn ask<T: Default>(&self, what: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
        // Zeros ask for the first card in a pair and its first engine, the one that draws.
        let mut answer = T::default();
        let mut q = D3DKMT_QUERYADAPTERINFO { hAdapter: self.adapter, Type: what, pPrivateDriverData: &mut answer as *mut T as *mut c_void, PrivateDriverDataSize: size_of::<T>() as u32 };
        (self.adapter != 0 && unsafe { D3DKMTQueryAdapterInfo(&mut q) }.is_ok()).then_some(answer)
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        if self.adapter != 0 {
            let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.adapter }) };
        }
    }
}

/// Load the way Task Manager counts it: every program's share of one engine added up, then the busiest engine.
fn busiest(shares: &[(String, f64)], luid: &str) -> Option<f64> {
    let mut engines: HashMap<String, f64> = HashMap::new();
    for (name, share) in shares {
        let name = name.to_lowercase();
        if let Some((_, engine)) = name.split_once(luid) {
            *engines.entry(engine.into()).or_default() += share;
        }
    }
    engines.into_values().reduce(f64::max).map(|v| v.min(100.0))
}

#[derive(Debug, Default, PartialEq)]
struct Own {
    usage: Option<f64>,
    temp: Option<f64>,
    core_mhz: Option<u32>,
    memory_mhz: Option<u32>,
    fan_pct: Option<u32>,
    fan_rpm: Option<u32>,
    watts: Option<f64>,
}

/// AMD's driver library (ADL), laid out as in its public headers. It is only asked, never told to change anything.
struct Amd {
    context: *mut c_void,
    card: c_int,
    built_in: bool,
    log: ReadLog,
}

type Create = unsafe extern "C" fn(unsafe extern "system" fn(c_int) -> *mut c_void, c_int, *mut *mut c_void) -> c_int;
type Count = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type Infos = unsafe extern "C" fn(*mut c_void, *mut Info, c_int) -> c_int;
type Family = unsafe extern "C" fn(*mut c_void, c_int, *mut c_int, *mut c_int) -> c_int;
type ReadLog = unsafe extern "C" fn(*mut c_void, c_int, *mut Log) -> c_int;

#[repr(C)]
#[derive(Clone)]
struct Info {
    size: c_int,
    index: c_int,
    udid: [c_char; 256],
    place: [c_int; 3],
    vendor: c_int,
    name: [c_char; 256],
    display: [c_char; 256],
    present: c_int,
    exist: c_int,
    paths: [[c_char; 256]; 3],
    os_index: c_int,
}

const SENSORS: usize = 256;

#[repr(C)]
struct Log {
    size: c_int,
    /// Whether the card has the sensor, then its value.
    sensors: [[c_int; 2]; SENSORS],
    /// Room to spare, should a later driver write more.
    spare: [c_int; 512],
}

unsafe extern "system" fn give_memory(size: c_int) -> *mut c_void {
    unsafe { CoTaskMemAlloc(size.max(0) as usize) }
}

impl Amd {
    fn open(name: &str) -> Option<Self> {
        unsafe {
            let library = LoadLibraryExW(w!("atiadlxx.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            macro_rules! function {
                ($name:literal, $kind:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $kind>(GetProcAddress(library, s!($name))?)
                };
            }
            let create = function!("ADL2_Main_Control_Create", Create);
            let count = function!("ADL2_Adapter_NumberOfAdapters_Get", Count);
            let infos = function!("ADL2_Adapter_AdapterInfo_Get", Infos);
            let log = function!("ADL2_New_QueryPMLogData_Get", ReadLog);
            let family = GetProcAddress(library, s!("ADL2_Adapter_ASICFamilyType_Get")).map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Family>(f));

            let mut context = std::ptr::null_mut();
            let mut n = 0;
            // The driver keeps the context until the app ends, as there is one card for the whole run.
            if create(give_memory, 1, &mut context) != 0 || count(context, &mut n) != 0 || !(1..=256).contains(&n) {
                return None;
            }
            let mut list = vec![std::mem::zeroed::<Info>(); n as usize];
            if infos(context, list.as_mut_ptr(), (size_of::<Info>() * list.len()) as c_int) != 0 {
                return None;
            }
            // A card is listed once for each of its outputs, and any of them answers.
            let card = list
                .iter()
                .filter(|i| i.name.contains(&0) && CStr::from_ptr(i.name.as_ptr()).to_string_lossy().trim() == name)
                .map(|i| i.index)
                .find(|&i| Self { context, card: i, built_in: false, log }.read().is_some())?;
            let (mut kind, mut valid) = (0, 0);
            const BUILT_IN: c_int = 2 | 32;
            let built_in = family.is_some_and(|f| f(context, card, &mut kind, &mut valid) == 0 && kind & valid & BUILT_IN != 0);
            Some(Self { context, card, built_in, log })
        }
    }

    fn read(&self) -> Option<Own> {
        let mut log = Box::new(unsafe { std::mem::zeroed::<Log>() });
        (unsafe { (self.log)(self.context, self.card, &mut *log) } == 0).then(|| own(&log.sensors))
    }
}

/// The numbers are AMD's ADLSensorType.
fn own(sensors: &[[c_int; 2]; SENSORS]) -> Own {
    let get = |i: usize, most: c_int| Some(sensors[i]).filter(|s| s[0] != 0 && (0..=most).contains(&s[1])).map(|s| s[1] as u32);
    let real = |i, most| get(i, most).filter(|&v| v > 0);
    Own {
        usage: get(19, 100).map(f64::from),
        temp: real(8, 150).map(f64::from),
        core_mhz: real(1, 10_000),
        memory_mhz: real(2, 20_000),
        fan_pct: get(15, 100),
        fan_rpm: get(14, 20_000),
        // The whole board where the card measures that, otherwise what its chip uses.
        watts: real(73, 2000).or_else(|| real(23, 2000)).map(f64::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_is_the_busiest_engine() {
        let l = "luid_0x00000000_0x0000d7cf_";
        let shares = [("pid_1_luid_0x00000000_0x0000D7CF_phys_0_eng_0_engtype_3D", 30.0), ("pid_2_luid_0x00000000_0x0000D7CF_phys_0_eng_0_engtype_3D", 25.0), ("pid_1_luid_0x00000000_0x0000D7CF_phys_0_eng_4_engtype_Copy", 40.0), ("pid_1_luid_0x00000000_0x0000F419_phys_0_eng_0_engtype_3D", 90.0)]
            .map(|(n, v)| (n.to_string(), v));
        assert_eq!(busiest(&shares, l), Some(55.0));
        assert_eq!(busiest(&shares[..0], l), None);
    }

    #[test]
    fn amd_values_come_from_the_right_places() {
        let mut s = [[0; 2]; SENSORS];
        assert_eq!(own(&s), Own::default());
        for (i, v) in [(1, 2400), (2, 2000), (8, 61), (14, 0), (15, 0), (19, 97), (23, 186)] {
            s[i] = [1, v];
        }
        let all = Own { usage: Some(97.0), temp: Some(61.0), core_mhz: Some(2400), memory_mhz: Some(2000), fan_pct: Some(0), fan_rpm: Some(0), watts: Some(186.0) };
        assert_eq!(own(&s), all);
        s[73] = [1, 230];
        s[8] = [1, 65535];
        assert_eq!(own(&s), Own { watts: Some(230.0), temp: None, ..all });
    }

    #[test]
    fn amd_records_are_as_large_as_in_its_headers() {
        assert_eq!(size_of::<Info>(), 1572);
        assert_eq!((std::mem::offset_of!(Info, name), std::mem::offset_of!(Info, present), std::mem::offset_of!(Log, sensors)), (280, 792, 4));
    }

    /// Compare with nvidia-smi or Task Manager.
    #[test]
    #[ignore = "reads this PC's real graphics card"]
    fn live() {
        let card = Card::find().unwrap();
        println!("AMD library: {}", card.amd.is_some());
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            println!("{:?}", card.read());
        }
    }
}
