//! The USB lighting controller on Gigabyte motherboards (ITE 8297, 5702, 5711 and 8950).
//!
//! Nothing here is written to the controller's permanent memory. It keeps the lights it had saved.
use crate::effects::{Effect, Light, Rgb, rgb};
use std::fs::{File, OpenOptions};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    GUID_DEVINTERFACE_HID, HIDP_CAPS, HidD_FreePreparsedData, HidD_GetFeature, HidD_GetPreparsedData, HidD_SetFeature, HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::HANDLE;
use windows::core::PCWSTR;

const MODELS: [&str; 4] = ["vid_048d&pid_8297", "vid_048d&pid_5702", "vid_048d&pid_5711", "vid_048d&pid_8950"];
const REPORT: u8 = 0xCC;
/// The controller sends 32 colours down a strip unless its strip length is changed.
pub const STRIP: usize = 32;
type Packet = [u8; 64];

/// The controller's outputs behind one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Port {
    /// Lights that can each have their own colour. 0 is the first header.
    Strip(u8),
    /// Everything on these outputs shows one colour.
    Whole(&'static [u8]),
}

impl Port {
    fn outputs(self) -> Vec<u8> {
        match self {
            Port::Strip(n) => vec![5 + n],
            Port::Whole(all) => all.to_vec(),
        }
    }
}

/// Name, explanation and outputs. Which light sits where is only known for a board that was looked up.
pub fn places(board: Option<&str>) -> Vec<(&'static str, &'static str, Port)> {
    if board.is_some_and(|b| b.trim_end().ends_with("B760M GAMING DDR4")) {
        return vec![
            ("Fans and strips (D_LED)", "The 3-pin header, 5 V", Port::Strip(0)),
            ("RGB strip (LED_C1)", "The 4-pin header, 12 V", Port::Whole(&[1])),
            ("Motherboard", "The light by the PCIe slots", Port::Whole(&[3])),
        ];
    }
    vec![
        ("Fans and strips 1 (D_LED1)", "The first 3-pin header, 5 V", Port::Strip(0)),
        ("Fans and strips 2 (D_LED2)", "The second 3-pin header, 5 V", Port::Strip(1)),
        ("Motherboard and 12 V strips", "Everything else on the board", Port::Whole(&[0, 1, 2, 3, 4, 7])),
    ]
}

fn command(id: u8, value: u8) -> Packet {
    let mut p = [0; 64];
    (p[0], p[1], p[2]) = (REPORT, id, value);
    p
}

/// Whether the controller can do this by itself, so it goes on without the app.
pub fn built_in(l: &Light) -> bool {
    l.more.is_empty() && matches!(l.effect, Effect::Off | Effect::Steady | Effect::Breathing | Effect::Flashing | Effect::DoubleFlash | Effect::Cycle | Effect::Random)
}

fn effect(output: u8, l: &Light) -> Packet {
    let slow = 10 - u16::from(l.speed.clamp(1, 10));
    // kind, three times in ms (fade in, fade out, hold), three parameters
    let (kind, times, params) = match l.effect {
        Effect::Breathing => {
            let fade = if slow <= 6 { 400 + slow * 100 } else { 1000 + (slow - 6) * 200 };
            (2, [fade, fade, 200], [0, 0, 0])
        }
        Effect::Flashing => (3, [100, 100, 700 + slow * 200], [0, 0, 0]),
        Effect::DoubleFlash => (3, [100, 100, 700 + slow * 200], [0, 1, 2]),
        Effect::Cycle => {
            let step = 300 + slow * 100 + if slow > 8 { 1300 } else { 0 };
            (4, [step, step - 200, 0], [7, 0, 0])
        }
        Effect::Random => (8, [100, 0, 0], [1, 5, 0]),
        _ => (1, [0, 0, 0], [0, 0, 0]),
    };
    let [r, g, b] = if l.effect == Effect::Off { [0; 3] } else { rgb(&l.color).unwrap_or_default() };
    // The controller misbehaves when breathing is brighter than 100 of 255.
    let full = if l.effect == Effect::Breathing { 100 } else { 255 };

    let mut p = command(0x20 + output, 0);
    p[2..6].copy_from_slice(&(1u32 << output).to_le_bytes());
    p[11] = kind;
    p[12] = (u32::from(l.brightness.min(100)) * full / 100) as u8;
    p[14..17].copy_from_slice(&[b, g, r]);
    for (i, t) in times.iter().enumerate() {
        p[22 + i * 2..24 + i * 2].copy_from_slice(&t.to_le_bytes());
    }
    p[30..33].copy_from_slice(&params);
    p
}

/// `order` says at which byte red, green and blue go.
fn strip(header: u8, order: [usize; 3], colors: &[Rgb]) -> Vec<Packet> {
    colors
        .chunks(19)
        .enumerate()
        .map(|(n, part)| {
            let mut p = command(0x58 + header, 0);
            p[2..4].copy_from_slice(&((n * 19 * 3) as u16).to_le_bytes());
            p[4] = (part.len() * 3) as u8;
            for (i, c) in part.iter().enumerate() {
                (0..3).for_each(|k| p[5 + i * 3 + order[k]] = c[k]);
            }
            p
        })
        .collect()
}

/// The controller remembers in which order the strips on a header expect their colours.
fn order(about: &Packet, header: u8) -> [usize; 3] {
    let at = 44 + usize::from(header) * 4;
    let order = [2, 1, 0].map(|k| usize::from(about[at + k]));
    let mut sorted = order;
    sorted.sort();
    // Green first is what nearly every strip uses.
    if sorted == [0, 1, 2] { order } else { [1, 0, 2] }
}

pub struct Board {
    file: File,
    about: Packet,
    /// Headers that take colours from the app instead of running the controller's own effects, once that is known.
    direct: Option<u8>,
    changed: u8,
}

impl Board {
    pub fn open() -> Option<Self> {
        let file = interfaces()
            .iter()
            .filter(|p| MODELS.iter().any(|m| p.to_ascii_lowercase().contains(m)))
            .filter_map(|p| OpenOptions::new().read(true).write(true).share_mode(3).open(p).ok())
            .find(speaks)?;
        let mut b = Self { file, about: [0; 64], direct: None, changed: 0 };
        b.send(&command(0x60, 0)).ok()?;
        b.about[0] = REPORT;
        let done = unsafe { HidD_GetFeature(HANDLE(b.file.as_raw_handle()), b.about.as_mut_ptr().cast(), 64) };
        (done != 0).then_some(b)
    }

    pub fn name(&self) -> String {
        self.about[12..40].iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).filter(|c| (' '..='~').contains(c)).collect()
    }

    fn send(&self, p: &Packet) -> Result<(), String> {
        let done = unsafe { HidD_SetFeature(HANDLE(self.file.as_raw_handle()), p.as_ptr().cast(), p.len() as u32) };
        if done != 0 { Ok(()) } else { Err(format!("The lighting controller on the motherboard refused: {}", std::io::Error::last_os_error())) }
    }

    /// Before the first lights after opening.
    pub fn begin(&mut self) -> Result<(), String> {
        // Newer firmware can hand the lights to Windows, which would then ignore what comes next.
        if self.about[11] & 2 != 0 {
            self.send(&command(0x48, 0))?;
        }
        // Stop following the sound, in case another program left that on.
        self.send(&command(0x31, 0))
    }

    fn set_direct(&mut self, header: u8, on: bool) -> Result<(), String> {
        let now = self.direct.unwrap_or(0);
        let next = if on { now | 1 << header } else { now & !(1 << header) };
        if self.direct != Some(next) {
            self.send(&command(0x32, next))?;
            self.direct = Some(next);
        }
        Ok(())
    }

    /// Hands an effect to the controller, which then runs it alone.
    pub fn run(&mut self, port: Port, l: &Light) -> Result<(), String> {
        if let Port::Strip(header) = port {
            self.set_direct(header, false)?;
        }
        for output in port.outputs() {
            self.send(&effect(output, l))?;
            self.changed |= 1 << output;
        }
        Ok(())
    }

    pub fn show(&mut self, port: Port, colors: &[Rgb]) -> Result<(), String> {
        match port {
            Port::Strip(header) => {
                self.set_direct(header, true)?;
                strip(header, order(&self.about, header), colors).iter().try_for_each(|p| self.send(p))
            }
            Port::Whole(_) => {
                let [r, g, b] = colors.first().copied().unwrap_or_default();
                self.run(port, &Light { color: format!("#{r:02x}{g:02x}{b:02x}"), ..Default::default() })
            }
        }
    }

    /// Makes the effects handed over since the last time visible, all at once.
    pub fn finish(&mut self) -> Result<(), String> {
        match std::mem::take(&mut self.changed) {
            0 => Ok(()),
            changed => self.send(&command(0x28, changed)),
        }
    }
}

pub fn interfaces() -> Vec<String> {
    let mut size = 0;
    unsafe {
        if CM_Get_Device_Interface_List_SizeW(&mut size, &GUID_DEVINTERFACE_HID, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        let mut names = vec![0u16; size as usize];
        if CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_HID, PCWSTR::null(), &mut names, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        names.split(|&c| c == 0).filter(|n| !n.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

/// The controller has two doors. Only one of them takes lighting messages.
fn speaks(file: &File) -> bool {
    let (mut data, mut caps) = (PHIDP_PREPARSED_DATA::default(), HIDP_CAPS::default());
    unsafe {
        if HidD_GetPreparsedData(HANDLE(file.as_raw_handle()), &mut data) == 0 {
            return false;
        }
        let _ = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
    }
    (caps.UsagePage, caps.Usage, caps.FeatureReportByteLength) == (0xFF89, u16::from(REPORT), 64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(effect: Effect) -> Light {
        Light { effect, color: "#ff2100".into(), speed: 6, ..Default::default() }
    }

    #[test]
    fn a_steady_colour_lands_on_the_right_bytes() {
        let p = effect(5, &light(Effect::Steady));
        assert_eq!(p[..12], [0xCC, 0x25, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(p[12..18], [255, 0, 0x00, 0x21, 0xff, 0]);
        assert!(p[18..].iter().all(|&b| b == 0));
        assert_eq!(effect(5, &light(Effect::Off))[14..17], [0, 0, 0]);
    }

    #[test]
    fn effects_get_their_times_and_limits() {
        let p = effect(1, &light(Effect::Breathing));
        assert_eq!((p[1], p[2], p[11], p[12]), (0x21, 2, 2, 100));
        assert_eq!(p[22..28], [0x20, 3, 0x20, 3, 200, 0]);
        assert_eq!(effect(1, &light(Effect::DoubleFlash))[30..33], [0, 1, 2]);
        for speed in [0, 1, 10, 255] {
            for e in [Effect::Breathing, Effect::Flashing, Effect::Cycle] {
                effect(3, &Light { speed, ..light(e) });
            }
        }
        assert!(built_in(&light(Effect::Cycle)) && !built_in(&light(Effect::Rainbow)));
        assert!(!built_in(&Light { more: vec!["#000000".into()], ..light(Effect::Steady) }));
    }

    #[test]
    fn strip_colours_are_split_and_put_in_the_strips_own_order() {
        let mut colors = [[1, 2, 3]; STRIP];
        colors[19] = [7, 8, 9];
        let p = strip(1, [1, 0, 2], &colors);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0][..8], [0xCC, 0x59, 0, 0, 57, 2, 1, 3]);
        assert_eq!(p[1][..8], [0xCC, 0x59, 57, 0, 39, 8, 7, 9]);
        // This PC's answer: blue at 2, green at 0, red at 1.
        let mut about = [0; 64];
        about[44..48].copy_from_slice(&[2, 0, 1, 0]);
        assert_eq!(order(&about, 0), [1, 0, 2]);
        about[48..52].copy_from_slice(&[0, 1, 2, 0]);
        assert_eq!(order(&about, 1), [2, 1, 0]);
        assert_eq!(order(&[9; 64], 0), [1, 0, 2]);
    }
}
