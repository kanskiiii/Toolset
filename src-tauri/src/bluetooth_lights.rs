//! Light strips and fan boxes that listen to a phone over Bluetooth. They are looked for only when the user asks.
//!
//! What they expect is known from the open projects elkbledom, led-ble and Triones. They have one colour for all their lights.
use crate::effects::Rgb;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEScanningMode};
use windows::Devices::Bluetooth::GenericAttributeProfile::{GattCharacteristic, GattCommunicationStatus, GattWriteOption};
use windows::Devices::Bluetooth::{BluetoothAdapter, BluetoothCacheMode, BluetoothLEDevice};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::DataWriter;
use windows::core::GUID;

/// One the user picked from the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Strip {
    /// Twelve hex digits.
    pub address: String,
    pub name: String,
}

impl Strip {
    pub fn validate(&self) -> Result<(), String> {
        let fine = self.address.len() == 12 && self.number().is_some() && !self.name.is_empty() && self.name.len() <= 100;
        fine.then_some(()).ok_or_else(|| "This isn't a Bluetooth light".into())
    }

    fn number(&self) -> Option<u64> {
        u64::from_str_radix(&self.address, 16).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Speech {
    Elk,
    Triones,
}

/// Where the known kinds take their orders: the group, and the place in it.
const DOORS: [(u32, u32, Speech); 3] = [(0xFFF0, 0xFFF3, Speech::Elk), (0xFFD5, 0xFFD9, Speech::Triones), (0xFFE5, 0xFFE9, Speech::Triones)];

fn uuid(short: u32) -> GUID {
    GUID::from_values(short, 0, 0x1000, [0x80, 0, 0, 0x80, 0x5F, 0x9B, 0x34, 0xFB])
}

fn known(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["elk-", "elk_", "melk", "bledom", "ledble", "triones", "ledblue", "dream~", "qhm-"].iter().any(|k| name.starts_with(k))
}

fn wake(speech: Speech) -> &'static [u8] {
    match speech {
        Speech::Elk => &[0x7E, 0, 4, 0xF0, 0, 1, 0xFF, 0, 0xEF],
        Speech::Triones => &[0xCC, 0x23, 0x33],
    }
}

fn color(speech: Speech, [r, g, b]: Rgb) -> Vec<u8> {
    match speech {
        Speech::Elk => vec![0x7E, 0, 5, 3, r, g, b, 0, 0xEF],
        Speech::Triones => vec![0x56, r, g, b, 0, 0xF0, 0xAA],
    }
}

/// Listens for a few seconds to what is around.
pub fn search() -> Result<Vec<Strip>, String> {
    let said = |e: windows::core::Error| format!("Bluetooth didn't work: {}", e.message());
    let there = BluetoothAdapter::GetDefaultAsync().and_then(|a| a.join()).is_ok_and(|a| a.IsLowEnergySupported().unwrap_or(false));
    if !there {
        return Err("This PC has no Bluetooth, or it is switched off. A small USB Bluetooth stick adds it".into());
    }
    let heard = Arc::new(Mutex::new(BTreeMap::new()));
    let ears = BluetoothLEAdvertisementWatcher::new().map_err(said)?;
    ears.SetScanningMode(BluetoothLEScanningMode::Active).map_err(said)?;
    let into = heard.clone();
    ears.Received(&TypedEventHandler::<BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementReceivedEventArgs>::new(move |_, about| {
        if let Some(about) = about.as_ref() {
            let name = String::from_utf16_lossy(&about.Advertisement()?.LocalName()?);
            if known(&name) {
                into.lock().unwrap_or_else(|e| e.into_inner()).insert(about.BluetoothAddress()?, name.chars().take(40).collect::<String>());
            }
        }
        Ok(())
    }))
    .map_err(said)?;
    ears.Start().map_err(said)?;
    thread::sleep(Duration::from_secs(7));
    let _ = ears.Stop();
    let heard = heard.lock().unwrap_or_else(|e| e.into_inner());
    Ok(heard.iter().map(|(address, name)| Strip { address: format!("{address:012X}"), name: name.clone() }).collect())
}

struct Door {
    speech: Speech,
    place: GattCharacteristic,
    /// The connection lasts as long as this.
    _device: BluetoothLEDevice,
}

impl Door {
    fn open(address: u64) -> windows::core::Result<Option<Self>> {
        let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)?.join()?;
        for (group, place, speech) in DOORS {
            let groups = device.GetGattServicesForUuidWithCacheModeAsync(uuid(group), BluetoothCacheMode::Uncached)?.join()?;
            if groups.Status()? != GattCommunicationStatus::Success {
                continue;
            }
            for group in groups.Services()? {
                let places = group.GetCharacteristicsForUuidWithCacheModeAsync(uuid(place), BluetoothCacheMode::Uncached)?.join()?;
                if places.Status()? == GattCommunicationStatus::Success
                    && let Some(place) = places.Characteristics()?.into_iter().next()
                {
                    return Ok(Some(Self { speech, place, _device: device }));
                }
            }
        }
        Ok(None)
    }

    fn say(&self, message: &[u8]) -> windows::core::Result<bool> {
        let paper = DataWriter::new()?;
        paper.WriteBytes(message)?;
        let status = self.place.WriteValueWithOptionAsync(&paper.DetachBuffer()?, GattWriteOption::WriteWithoutResponse)?.join()?;
        Ok(status == GattCommunicationStatus::Success)
    }
}

#[derive(Default)]
struct Mail {
    color: Option<Rgb>,
    news: bool,
    quit: bool,
    ready: bool,
}

/// Has a thread of its own, because an answer over the air can take seconds. Only the newest colour is kept for it.
pub struct Air(Arc<(Mutex<Mail>, Condvar)>);

fn lock(m: &Mutex<Mail>) -> MutexGuard<'_, Mail> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Air {
    pub fn new(strip: &Strip) -> Option<Self> {
        let address = strip.number()?;
        let mail = Arc::new((Mutex::new(Mail::default()), Condvar::new()));
        let mine = mail.clone();
        thread::spawn(move || deliver(address, &mine));
        Some(Self(mail))
    }

    pub fn show(&self, color: Rgb) {
        let mut m = lock(&self.0.0);
        (m.color, m.news) = (Some(color), true);
        self.0.1.notify_all();
    }

    pub fn ready(&self) -> bool {
        lock(&self.0.0).ready
    }
}

impl Drop for Air {
    fn drop(&mut self) {
        lock(&self.0.0).quit = true;
        self.0.1.notify_all();
    }
}

fn deliver(address: u64, mail: &(Mutex<Mail>, Condvar)) {
    let mut door: Option<Door> = None;
    let mut last = Instant::now();
    loop {
        let (color_now, quit) = {
            let mut m = mail.1.wait_while(lock(&mail.0), |m| !m.news && !m.quit).unwrap_or_else(|e| e.into_inner());
            m.news = false;
            (m.color, m.quit)
        };
        // The last colour is still sent, so nothing stays in the middle of an effect. A box that is away isn't waited for.
        if quit && door.is_none() {
            return;
        }
        if door.is_none() {
            door = Door::open(address).ok().flatten().filter(|d| d.say(wake(d.speech)).unwrap_or(false));
        }
        let sent = match (&door, color_now) {
            (Some(d), Some(c)) => d.say(&color(d.speech, c)).unwrap_or(false),
            _ => false,
        };
        if quit {
            return;
        }
        let mut m = lock(&mail.0);
        m.ready = sent;
        if !sent {
            door = None;
            // Tried again after a while, also when no new colour comes.
            m = mail.1.wait_timeout_while(m, Duration::from_secs(6), |m| !m.quit).unwrap_or_else(|e| e.into_inner()).0;
            m.news = true;
        }
        drop(m);
        // Eight colours each second are about as many as these take.
        thread::sleep(Duration::from_millis(125).saturating_sub(last.elapsed()));
        last = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lights_are_listed_and_kept() {
        assert!(known("ELK-BLEDOM   ") && known("Triones-A1") && known("MELK-OA10"));
        assert!(!known("Someone's phone") && !known(""));
        let of = |address: &str, name: &str| Strip { address: address.into(), name: name.into() }.validate().is_ok();
        assert!(of("BE16FA0012AB", "ELK-BLEDOM"));
        assert!(!of("BE16", "x") && !of("ZZ16FA0012AB", "x") && !of("BE16FA0012AB", ""));
    }

    #[test]
    fn colours_are_said_their_way() {
        assert_eq!(color(Speech::Elk, [1, 2, 3]), [0x7E, 0, 5, 3, 1, 2, 3, 0, 0xEF]);
        assert_eq!(color(Speech::Triones, [1, 2, 3]), [0x56, 1, 2, 3, 0, 0xF0, 0xAA]);
        assert_eq!(format!("{:?}", uuid(0xFFF3)).to_lowercase(), "0000fff3-0000-1000-8000-00805f9b34fb");
    }

    #[test]
    #[ignore = "listens for Bluetooth lights for some seconds, changes nothing"]
    fn listens() {
        println!("{:?}", search());
    }
}
