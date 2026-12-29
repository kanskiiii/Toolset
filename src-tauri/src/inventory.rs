//! Facts about the PC that do not change while the app runs, read once through WMI.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sysinfo::System;
use wmi::WMIConnection;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Inventory {
    pub computer: Option<String>,
    pub windows: Option<String>,
    pub cpu: Option<String>,
    pub cores: Option<usize>,
    pub threads: Option<u32>,
    pub board: Option<String>,
    pub bios: Option<String>,
    pub memory: Vec<String>,
    pub drives: Vec<Drive>,
    pub adapters: Vec<Adapter>,
    pub battery_pct: Option<u16>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Drive {
    pub number: u32,
    pub model: String,
    pub size: u64,
    pub kind: &'static str,
    pub health: Option<&'static str>,
    pub letters: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Adapter {
    pub name: String,
    pub mac: Option<String>,
    pub addresses: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Processor {
    name: String,
    number_of_logical_processors: u32,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Board {
    manufacturer: Option<String>,
    product: Option<String>,
}
#[derive(Deserialize)]
struct Bios {
    #[serde(rename = "SMBIOSBIOSVersion")]
    version: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Module {
    manufacturer: Option<String>,
    capacity: Option<u64>,
    configured_clock_speed: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PhysicalDisk {
    device_id: String,
    friendly_name: String,
    size: u64,
    media_type: Option<u16>,
    health_status: Option<u16>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Partition {
    disk_number: u32,
    drive_letter: Option<String>,
}
#[derive(Deserialize)]
struct NetConfig {
    #[serde(rename = "Description")]
    name: String,
    #[serde(rename = "MACAddress")]
    mac: Option<String>,
    #[serde(rename = "IPAddress")]
    ip: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Battery {
    estimated_charge_remaining: Option<u16>,
}

fn rows<T: DeserializeOwned>(c: Option<&WMIConnection>, query: &str) -> Vec<T> {
    // A class Windows refuses or lacks leaves that part of the page empty; the rest still works.
    c.and_then(|c| c.raw_query(query).map_err(|e| eprintln!("{query}: {e}")).ok()).unwrap_or_default()
}

pub fn query<T: DeserializeOwned>(query: &str) -> Vec<T> {
    rows(WMIConnection::new().ok().as_ref(), query)
}

pub fn read() -> Inventory {
    let main = WMIConnection::new().ok();
    let storage = WMIConnection::with_namespace_path(r"ROOT\Microsoft\Windows\Storage").ok();
    let (main, storage) = (main.as_ref(), storage.as_ref());

    let cpu = rows::<Processor>(main, "SELECT Name, NumberOfLogicalProcessors FROM Win32_Processor").into_iter().next();
    let partitions: Vec<Partition> = rows(storage, "SELECT DiskNumber, DriveLetter FROM MSFT_Partition");
    let mut drives: Vec<Drive> =
        rows::<PhysicalDisk>(storage, "SELECT DeviceId, FriendlyName, Size, MediaType, HealthStatus FROM MSFT_PhysicalDisk")
            .into_iter()
            .filter_map(|d| {
                let number = d.device_id.parse().ok()?;
                let mut letters: Vec<String> = partitions
                    .iter()
                    .filter(|p| p.disk_number == number)
                    .filter_map(|p| p.drive_letter.as_ref()?.chars().next().filter(char::is_ascii_alphabetic))
                    .map(|c| format!("{c}:"))
                    .collect();
                letters.sort();
                Some(Drive {
                    number,
                    model: d.friendly_name.trim().into(),
                    size: d.size,
                    kind: match d.media_type {
                        Some(3) => "Hard drive",
                        Some(4) => "SSD",
                        _ => "Drive",
                    },
                    health: match d.health_status {
                        Some(0) => Some("Healthy"),
                        Some(1) => Some("Warning"),
                        Some(2) => Some("Unhealthy"),
                        _ => None,
                    },
                    letters,
                })
            })
            .collect();
    drives.sort_by_key(|d| d.number);

    Inventory {
        computer: System::host_name().ok(),
        windows: System::long_os_version().ok(),
        cores: System::physical_core_count().ok(),
        threads: cpu.as_ref().map(|c| c.number_of_logical_processors),
        cpu: cpu.map(|c| c.name.trim().into()),
        board: rows::<Board>(main, "SELECT Manufacturer, Product FROM Win32_BaseBoard").into_iter().next().map(|b| {
            [b.manufacturer, b.product].into_iter().flatten().collect::<Vec<_>>().join(" ")
        }),
        bios: rows::<Bios>(main, "SELECT SMBIOSBIOSVersion FROM Win32_BIOS").into_iter().next().and_then(|b| b.version),
        memory: rows::<Module>(main, "SELECT Manufacturer, Capacity, ConfiguredClockSpeed FROM Win32_PhysicalMemory")
            .into_iter()
            .map(|m| {
                let mut parts = vec![];
                parts.extend(m.capacity.map(|c| format!("{} GB", c >> 30)));
                parts.extend(m.manufacturer.map(|n| n.trim().to_string()));
                parts.extend(m.configured_clock_speed.map(|s| format!("at {s} MT/s")));
                parts.join(" ")
            })
            .collect(),
        drives,
        adapters: rows::<NetConfig>(
            main,
            "SELECT Description, MACAddress, IPAddress FROM Win32_NetworkAdapterConfiguration WHERE IPEnabled = TRUE",
        )
        .into_iter()
        .map(|n| Adapter { name: n.name, mac: n.mac, addresses: n.ip.unwrap_or_default() })
        .collect(),
        battery_pct: rows::<Battery>(main, "SELECT EstimatedChargeRemaining FROM Win32_Battery")
            .into_iter()
            .next()
            .and_then(|b| b.estimated_charge_remaining),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "reads this PC's real hardware"]
    fn live() {
        println!("{:#?}", super::read());
    }
}
