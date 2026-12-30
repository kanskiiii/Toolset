//! The USB lighting controller on newer ASRock motherboards (Polychrome RGB).
//!
//! Its permanent memory is never written, so after the PC was off it shows what ASRock's own program saved. The one setting that
//! can change is how many lights hang on the 3-pin outputs, and only when the user asks for it.
use crate::board_lights::interfaces;
use crate::effects::{Effect, Light, Rgb, rgb};
use std::fs::{File, OpenOptions};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::PCWSTR;

const MODELS: [&str; 2] = ["vid_26ce&pid_01a2", "vid_26ce&pid_01a6"];
const OVERLAPPED_FLAG: u32 = 0x4000_0000;
/// An answer that takes longer isn't coming. Without a limit the lights of every other device would wait too.
const PATIENCE_MS: u32 = 400;

const SHOW: u8 = 0x10;
const READ_SETTING: u8 = 0x14;
const WRITE_SETTING: u8 = 0x15;
const PRESENT: u8 = 1;
const LIGHT_COUNTS: u8 = 2;
const SWAPPED: u8 = 3;
const NOT_THERE: u8 = 0x1E;
const MOST_LIGHTS: u8 = 100;

const ZONES: [(&str, &str); 8] = [
    ("RGB strip 1 (RGB1)", "The first 4-pin header, 12 V"),
    ("RGB strip 2 (RGB2)", "The second 4-pin header, 12 V"),
    ("Fans and strips 1 (ARGB1)", "The first 3-pin header, 5 V"),
    ("Fans and strips 2 (ARGB2)", "The second 3-pin header, 5 V"),
    ("Motherboard, chipset", "The light on the chipset's cover"),
    ("Motherboard, back panel", "The light by the USB ports"),
    ("Motherboard, edge", "The lights on the board itself"),
    ("Fans and strips 3 (ARGB3) or audio", "The third 3-pin header, or the light by the sound chip"),
];

/// The report's number, which is 0, and 64 bytes.
type Message = [u8; 65];
type Line = Box<dyn FnMut(&Message) -> Result<Message, String> + Send>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    number: u8,
    /// Red and green change places on most outputs.
    red_first: bool,
}

pub struct Asrock {
    line: Line,
    pub zones: Vec<Zone>,
    /// As the board had them. Eight outputs, in the order of ZONES.
    counts: [u8; 8],
    masks: [u8; 2],
    stretched: bool,
}

impl Zone {
    pub fn name(self) -> (&'static str, &'static str) {
        ZONES[usize::from(self.number)]
    }

    pub fn id(self) -> String {
        format!("asrock:{}", self.number)
    }

    /// The 3-pin outputs, where every light can have its own colour.
    pub fn has_single_lights(self) -> bool {
        matches!(self.number, 2 | 3 | 7)
    }

    /// Whether the controller can do this by itself, so it goes on without the app.
    pub fn built_in(self, l: &Light) -> bool {
        crate::board_lights::built_in(l) || (l.effect == Effect::Rainbow && l.more.is_empty() && self.has_single_lights())
    }

    fn message(self, l: &Light) -> Message {
        let mode = match l.effect {
            Effect::Off => 0x00,
            Effect::Breathing => 0x02,
            Effect::Flashing | Effect::DoubleFlash => 0x03,
            Effect::Cycle => 0x04,
            Effect::Random => 0x05,
            Effect::Rainbow => 0x0E,
            _ => 0x01,
        };
        let [r, g, b] = rgb(&l.color).unwrap_or_default().map(|c| (u32::from(c) * u32::from(l.brightness.min(100)) / 100) as u8);
        let mut m = [0; 65];
        (m[1], m[3], m[4]) = (SHOW, self.number, mode);
        m[5..8].copy_from_slice(&if self.red_first { [r, g, b] } else { [g, r, b] });
        // 0 is the fastest.
        m[8] = (10 - l.speed.clamp(1, 10)) * 28;
        m[9] = 0xFF;
        m
    }
}

impl Asrock {
    pub fn open() -> Option<Self> {
        interfaces().iter().filter(|p| MODELS.iter().any(|m| p.to_ascii_lowercase().contains(m))).find_map(|p| {
            let file = OpenOptions::new().read(true).write(true).share_mode(3).custom_flags(OVERLAPPED_FLAG).open(p).ok()?;
            Self::ask(Box::new(move |m| talk(&file, m))).ok()
        })
    }

    /// Which outputs this board has.
    fn ask(mut line: Line) -> Result<Self, String> {
        let mut setting = |id| {
            let mut m = [0; 65];
            (m[1], m[3]) = (READ_SETTING, id);
            line(&m).map(|a| <[u8; 8]>::try_from(&a[5..13]).unwrap_or_default())
        };
        let (counts, swapped, present) = (setting(LIGHT_COUNTS)?, setting(SWAPPED)?[0], setting(PRESENT)?[0]);
        let zones: Vec<Zone> = (0..8u8)
            .filter(|&n| present >> n & 1 == 1 && counts[usize::from(n)] != NOT_THERE)
            .map(|number| Zone { number, red_first: swapped >> number & 1 == 1 })
            .collect();
        if zones.is_empty() { Err("The ASRock lighting controller has no outputs".into()) } else { Ok(Self { line, zones, counts, masks: [present, swapped], stretched: false }) }
    }

    pub fn about(&self) -> String {
        format!("ASRock outputs: lights {:?}, present {:#010b}, swapped {:#010b}, full length {}", self.counts, self.masks[0], self.masks[1], self.stretched)
    }

    /// A board whose 3-pin outputs are set to no lights sends them nothing. Forgotten when the PC loses power.
    pub fn stretch(&mut self, on: bool) -> Result<(), String> {
        if on == self.stretched {
            return Ok(());
        }
        let mut counts = self.counts;
        for z in self.zones.iter().filter(|z| on && z.has_single_lights()) {
            counts[usize::from(z.number)] = MOST_LIGHTS;
        }
        let mut m = [0; 65];
        (m[1], m[3]) = (WRITE_SETTING, LIGHT_COUNTS);
        m[4..12].copy_from_slice(&counts);
        (self.line)(&m)?;
        self.stretched = on;
        Ok(())
    }

    pub fn run(&mut self, zone: Zone, l: &Light) -> Result<(), String> {
        (self.line)(&zone.message(l)).map(drop)
    }

    /// The whole output takes the first colour.
    // shortcut: one colour per output, extend to single lights once someone with such a board can try it.
    pub fn show(&mut self, zone: Zone, colors: &[Rgb]) -> Result<(), String> {
        let [r, g, b] = colors.first().copied().unwrap_or_default();
        self.run(zone, &Light { color: format!("#{r:02x}{g:02x}{b:02x}"), effect: Effect::Steady, brightness: 100, ..Default::default() })
    }
}

/// Sends a message and waits for its answer, which begins with the report's number too.
fn talk(file: &File, m: &Message) -> Result<Message, String> {
    let device = HANDLE(file.as_raw_handle());
    let mut answer = [0; 65];
    let failed = |e: windows::core::Error| format!("The ASRock lighting controller doesn't answer: {}", e.message());
    unsafe {
        let event = CreateEventW(None, true, false, PCWSTR::null()).map_err(failed)?;
        let wait = |o: &mut OVERLAPPED| {
            let mut n = 0;
            let done = GetOverlappedResultEx(device, o, &mut n, PATIENCE_MS, false);
            if done.is_err() {
                // Windows may still write into the buffer until this has ended.
                let _ = CancelIoEx(device, Some(o));
                let _ = GetOverlappedResult(device, o, &mut n, true);
            }
            done
        };
        // Whether it is already done or still going, the wait tells.
        let mut o = OVERLAPPED { hEvent: event, ..Default::default() };
        let _ = WriteFile(device, Some(m), None, Some(&mut o));
        let mut done = wait(&mut o);
        if done.is_ok() {
            o = OVERLAPPED { hEvent: event, ..Default::default() };
            let _ = ReadFile(device, Some(&mut answer), None, Some(&mut o));
            done = wait(&mut o);
        }
        let _ = CloseHandle(event);
        done.map_err(failed)?;
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// Answers like a board with one 4-pin header, two 3-pin headers and a light on the chipset.
    fn board() -> (Asrock, Arc<Mutex<Vec<Message>>>) {
        let sent = Arc::new(Mutex::new(vec![]));
        let heard = sent.clone();
        let line = move |m: &Message| {
            heard.lock().unwrap().push(*m);
            let mut a = [0; 65];
            match m[3] {
                LIGHT_COUNTS => a[5..13].copy_from_slice(&[1, NOT_THERE, 80, 80, 6, NOT_THERE, 0, NOT_THERE]),
                SWAPPED => a[5] = 0b1_0000,
                _ => a[5] = 0b1_1111,
            }
            Ok(a)
        };
        (Asrock::ask(Box::new(line)).unwrap(), sent)
    }

    #[test]
    fn only_outputs_the_board_has_are_listed() {
        let (b, sent) = board();
        assert_eq!(b.zones.iter().map(|z| z.id()).collect::<Vec<_>>(), ["asrock:0", "asrock:2", "asrock:3", "asrock:4"]);
        // Finding out changes nothing: only questions were sent.
        assert!(sent.lock().unwrap().iter().all(|m| m[1] == READ_SETTING));
        assert!(Asrock::ask(Box::new(|_| Ok([0; 65]))).is_err());
        assert!(Asrock::ask(Box::new(|_| Err("gone".into()))).is_err());
    }

    #[test]
    fn colours_and_effects_land_on_the_right_bytes() {
        let (mut b, sent) = board();
        let l = Light { effect: Effect::Breathing, color: "#ff2100".into(), speed: 10, brightness: 100, ..Default::default() };
        let (strip, chipset) = (b.zones[1], b.zones[3]);
        b.run(strip, &l).unwrap();
        b.run(chipset, &Light { effect: Effect::Steady, brightness: 50, speed: 1, ..l.clone() }).unwrap();
        b.show(strip, &[[1, 2, 3], [9, 9, 9]]).unwrap();
        let sent = sent.lock().unwrap();
        assert_eq!(sent[3][..11], [0, 0x10, 0, 2, 2, 0x21, 0xFF, 0, 0, 0xFF, 0]);
        assert_eq!(sent[4][..11], [0, 0x10, 0, 4, 1, 127, 16, 0, 252, 0xFF, 0]);
        assert_eq!(sent[5][3..8], [2, 1, 2, 1, 3]);
        // 0x12 would save to the controller, 0x15 would change its settings.
        assert!(sent.iter().all(|m| m[1] == SHOW || m[1] == READ_SETTING));
    }

    #[test]
    fn the_length_changes_only_when_asked_and_goes_back() {
        let (mut b, sent) = board();
        b.stretch(false).unwrap();
        assert_eq!(sent.lock().unwrap().len(), 3);
        for on in [true, true, false] {
            b.stretch(on).unwrap();
        }
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 5);
        assert_eq!(sent[3][..13], [0, 0x15, 0, 2, 1, NOT_THERE, 100, 100, 6, NOT_THERE, 0, NOT_THERE, 0]);
        assert_eq!(sent[4][4..12], [1, NOT_THERE, 80, 80, 6, NOT_THERE, 0, NOT_THERE]);
    }

    #[test]
    fn a_rainbow_needs_lights_with_their_own_colours() {
        let (b, _) = board();
        let l = Light { effect: Effect::Rainbow, ..Default::default() };
        assert!(b.zones[1].built_in(&l) && !b.zones[0].built_in(&l) && !b.zones[3].built_in(&l));
        assert!(!b.zones[1].built_in(&Light { more: vec!["#000000".into()], ..l }));
    }
}
