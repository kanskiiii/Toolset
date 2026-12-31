//! The USB lighting controller on Gigabyte motherboards (ITE 8297, 5702, 5711 and 8950), and Gigabyte's own USB version of it.
//!
//! Nothing here is written to the controller's permanent memory. It keeps the lights it had saved.
use crate::effects::{Effect, Light, Rgb, rgb};
use crate::gigabyte_boards::BOARDS;
use std::fs::{File, OpenOptions};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    GUID_DEVINTERFACE_HID, HIDP_CAPS, HidD_FreePreparsedData, HidD_GetFeature, HidD_GetPreparsedData, HidD_GetSerialNumberString, HidD_SetFeature, HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, HANDLE};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::PCWSTR;

const MODELS: [(&str, u16); 5] =
    [("vid_048d&pid_8297", 0x8297), ("vid_048d&pid_5702", 0x5702), ("vid_048d&pid_5711", 0x5711), ("vid_048d&pid_8950", 0x8950), ("vid_0414&pid_a100", GIGABYTE_USB)];
const GIGABYTE_USB: u16 = 0xA100;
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
    fn outputs(self, chip: u16) -> Vec<u8> {
        match self {
            Port::Strip(n) if chip == 0x8950 => vec![2 + n],
            Port::Strip(n) => vec![5 + n],
            Port::Whole(all) => all.to_vec(),
        }
    }
}

/// Where the colours of a 3-pin header go, and its bit in the list of headers that take colours.
fn header(n: u8) -> (u8, u8) {
    [(0x58, 1), (0x59, 2), (0x62, 8), (0x63, 16)][usize::from(n.min(3))]
}

/// Name, explanation and outputs.
fn places(chip: u16, number: u8, model: Option<&str>) -> Vec<(String, String, Port)> {
    let strips = |names: &[&str]| {
        let one = names.len() == 1;
        (0..).zip(names).map(|(n, name)| {
            let (title, about) = [("Fans and strips 1", "The first 3-pin header, 5 V"), ("Fans and strips 2", "The second 3-pin header, 5 V"), ("Fans and strips 3", "The third 3-pin header, 5 V"), ("Fans and strips 4", "The fourth 3-pin header, 5 V")][n];
            let (title, about) = if one { ("Fans and strips", "The 3-pin header, 5 V") } else { (title, about) };
            (format!("{title} ({name})"), about.to_string(), Port::Strip(n as u8))
        }).collect::<Vec<_>>()
    };
    let model = model.unwrap_or_default().trim_end();
    let is = |name: &str| model.strip_suffix(name).is_some_and(|rest| rest.is_empty() || rest.ends_with(' '));
    let known = BOARDS
        .iter()
        .filter(|k| (k.chip, k.number) == (chip, number))
        .filter_map(|k| k.names.iter().filter(|n| is(n)).map(|n| n.len()).max().map(|len| (len, k)))
        .max_by_key(|k| k.0);
    if let Some((_, k)) = known {
        let mut all = strips(k.strips);
        all.extend(k.rgb.iter().map(|(output, name)| (format!("RGB strip ({name})"), "The 4-pin header, 12 V".into(), Port::Whole(std::slice::from_ref(output)))));
        if !k.board.is_empty() {
            all.push(("Motherboard".into(), "The lights on the board itself".into(), Port::Whole(k.board)));
        }
        return all;
    }
    // Nobody has looked this board up. Every output it could have gets the colour.
    let (names, rest): (&[&str], &'static [u8]) = match (chip, number) {
        (GIGABYTE_USB, _) => (&["D_LED"], &[]),
        (0x8950, _) => (&["ARGB_V2_1", "ARGB_V2_2"], &[]),
        (0x5711, 0) => (&["ARGB_V2_1", "ARGB_V2_2", "ARGB_V2_3", "ARGB_V2_4"], &[0, 1, 2, 3, 4, 9, 10]),
        (0x5711, _) => (&[], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
        (_, 0) => (&["D_LED1", "D_LED2"], &[0, 1, 2, 3, 4, 7]),
        _ => (&[], &[0, 1, 2, 3, 4, 5, 6, 7]),
    };
    let mut all = strips(names);
    if !rest.is_empty() {
        let name = if number == 0 { "Motherboard and 12 V strips" } else { "Motherboard" };
        all.push((name.into(), "Everything else on the board".into(), Port::Whole(rest)));
    }
    all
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

    let mut p = command(if output < 8 { 0x20 + output } else { 0x90 + output - 8 }, 0);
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
fn strip(n: u8, order: [usize; 3], colors: &[Rgb]) -> Vec<Packet> {
    colors
        .chunks(19)
        .enumerate()
        .map(|(i, part)| {
            let mut p = command(header(n).0, 0);
            p[2..4].copy_from_slice(&((i * 19 * 3) as u16).to_le_bytes());
            p[4] = (part.len() * 3) as u8;
            for (i, c) in part.iter().enumerate() {
                (0..3).for_each(|k| p[5 + i * 3 + order[k]] = c[k]);
            }
            p
        })
        .collect()
}

/// The controller remembers in which order the strips on a header expect their colours.
fn order(about: &Packet, more: &Packet, header: u8) -> [usize; 3] {
    let (about, at) = if header < 2 { (about, 44 + usize::from(header) * 4) } else { (more, usize::from(header - 2) * 4 + 4) };
    let order = [2, 1, 0].map(|k| usize::from(about[at + k]));
    let mut sorted = order;
    sorted.sort();
    // Green first is what nearly every strip uses.
    if sorted == [0, 1, 2] { order } else { [1, 0, 2] }
}

pub struct Board {
    file: File,
    chip: u16,
    about: Packet,
    /// What the controller with four headers says about the last two.
    more: Packet,
    /// Headers that take colours from the app instead of running the controller's own effects, once that is known.
    direct: Option<u8>,
    /// Another program may have changed it since.
    doubt: bool,
    changed: u16,
}

impl Board {
    /// The big boards carry two controllers.
    pub fn open_all() -> Vec<Self> {
        let open = |name: &String| {
            let low = name.to_ascii_lowercase();
            let chip = MODELS.iter().find(|m| low.contains(m.0))?.1;
            let file = OpenOptions::new().read(true).write(true).share_mode(3).open(name).ok().filter(speaks)?;
            let mut b = Self { file, chip, about: [0; 64], more: [0; 64], direct: None, doubt: false, changed: 0 };
            b.about = b.ask(0x60)?;
            if chip == 0x5711 {
                b.more = b.ask(0x61).unwrap_or([0; 64]);
            }
            b.begin().ok()?;
            Some(b)
        };
        interfaces().iter().filter_map(open).collect()
    }

    fn ask(&self, id: u8) -> Option<Packet> {
        self.send(&command(id, 0)).ok()?;
        let mut answer = [0; 64];
        answer[0] = REPORT;
        let done = unsafe { HidD_GetFeature(HANDLE(self.file.as_raw_handle()), answer.as_mut_ptr().cast(), 64) };
        (done != 0).then_some(answer)
    }

    pub fn places(&self, model: Option<&str>) -> Vec<(String, String, Port)> {
        places(self.chip, self.about[2], model)
    }

    pub fn name(&self) -> String {
        self.about[12..40].iter().take_while(|&&b| b != 0).map(|&b| char::from(b)).filter(|c| (' '..='~').contains(c)).collect()
    }

    fn send(&self, p: &Packet) -> Result<(), String> {
        let done = unsafe { HidD_SetFeature(HANDLE(self.file.as_raw_handle()), p.as_ptr().cast(), p.len() as u32) };
        if done != 0 { Ok(()) } else { Err(format!("The lighting controller on the motherboard refused: {}", std::io::Error::last_os_error())) }
    }

    /// Before the first lights after opening.
    fn begin(&self) -> Result<(), String> {
        // Newer firmware can hand the lights to Windows, which would then ignore what comes next.
        if self.about[11] & 2 != 0 {
            self.send(&command(0x48, 0))?;
        }
        // Stop following the sound, in case another program left that on.
        self.send(&command(0x31, 0))
    }

    fn set_direct(&mut self, n: u8, on: bool) -> Result<(), String> {
        let (now, bit) = (self.direct.unwrap_or(0), header(n).1);
        let next = if on { now | bit } else { now & !bit };
        if self.doubt || self.direct != Some(next) {
            self.send(&command(0x32, next))?;
            (self.direct, self.doubt) = (Some(next), false);
        }
        Ok(())
    }

    /// The next message says again who draws the lights, even if nothing seems to have changed.
    pub fn doubt(&mut self) {
        self.doubt = true;
    }

    /// Hands an effect to the controller, which then runs it alone.
    pub fn run(&mut self, port: Port, l: &Light) -> Result<(), String> {
        if let Port::Strip(header) = port {
            self.set_direct(header, false)?;
        }
        for output in port.outputs(self.chip) {
            let mut p = effect(output, l);
            // This one has a single output and wants to be told about all.
            if self.chip == GIGABYTE_USB {
                (p[1], p[2]) = (0x20, 0xFF);
            }
            self.send(&p)?;
            self.changed |= 1 << output;
        }
        Ok(())
    }

    pub fn show(&mut self, port: Port, colors: &[Rgb]) -> Result<(), String> {
        match port {
            Port::Strip(header) => {
                self.set_direct(header, true)?;
                strip(header, order(&self.about, &self.more, header), colors).iter().try_for_each(|p| self.send(p))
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
            _ if self.chip == GIGABYTE_USB => self.send(&command(0x28, 0xFF)),
            changed => {
                let mut p = command(0x28, 0);
                p[2..4].copy_from_slice(&changed.to_le_bytes());
                self.send(&p)
            }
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

/// What kind of messages a device takes, and how long they are.
pub fn caps(file: &File) -> Option<HIDP_CAPS> {
    let (mut data, mut caps) = (PHIDP_PREPARSED_DATA::default(), HIDP_CAPS::default());
    unsafe {
        if HidD_GetPreparsedData(HANDLE(file.as_raw_handle()), &mut data) == 0 {
            return None;
        }
        let _ = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
    }
    Some(caps)
}

pub fn serial(file: &File) -> Option<String> {
    let mut text = [0u16; 128];
    let done = unsafe { HidD_GetSerialNumberString(HANDLE(file.as_raw_handle()), text.as_mut_ptr().cast(), 256) };
    (done != 0).then(|| String::from_utf16_lossy(text.split(|&c| c == 0).next().unwrap_or_default()))
}

/// Reads settings and says how long they really are. The first byte of `data` tells which ones.
pub fn get_feature(file: &File, data: &mut [u8]) -> windows::core::Result<usize> {
    const IOCTL_HID_GET_FEATURE: u32 = 0xB0192;
    let (at, len, mut n) = (data.as_mut_ptr(), data.len() as u32, 0);
    unsafe { DeviceIoControl(HANDLE(file.as_raw_handle()), IOCTL_HID_GET_FEATURE, Some(at.cast()), len, Some(at.cast()), len, Some(&mut n), None)? };
    Ok(n as usize)
}

/// Windows wants every message as long as the device's longest one.
pub fn set_feature(file: &File, data: &[u8]) -> std::io::Result<()> {
    let mut long = data.to_vec();
    long.resize(data.len().max(caps(file).map_or(0, |c| usize::from(c.FeatureReportByteLength))), 0);
    let done = unsafe { HidD_SetFeature(HANDLE(file.as_raw_handle()), long.as_ptr().cast(), long.len() as u32) };
    if done != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// For devices that talk in messages instead of settings. Only such a file can give up waiting.
pub fn open_for_messages(name: &str) -> std::io::Result<File> {
    const OVERLAPPED_FLAG: u32 = 0x4000_0000;
    OpenOptions::new().read(true).write(true).share_mode(3).custom_flags(OVERLAPPED_FLAG).open(name)
}

/// Sends a message, unless it is empty, and waits for the answer, if one is wanted. Windows wants both as long as the device's longest ones.
pub fn exchange(file: &File, message: &[u8], answer: Option<&mut [u8]>) -> windows::core::Result<()> {
    /// An answer that takes longer isn't coming. Without a limit the lights of every other device would wait too.
    const PATIENCE_MS: u32 = 400;
    let device = HANDLE(file.as_raw_handle());
    let (out, back) = caps(file).map_or((0, 0), |c| (usize::from(c.OutputReportByteLength), usize::from(c.InputReportByteLength)));
    let mut message = message.to_vec();
    let send = !message.is_empty();
    message.resize(message.len().max(out), 0);
    unsafe {
        let event = CreateEventW(None, true, false, PCWSTR::null())?;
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
        // Whether it is already done or still going, the wait tells. A refusal comes at once.
        let begun = |r: windows::core::Result<()>| r.or_else(|e| if e.code() == ERROR_IO_PENDING.to_hresult() { Ok(()) } else { Err(e) });
        let mut o = OVERLAPPED { hEvent: event, ..Default::default() };
        let mut done = Ok(());
        if send {
            done = begun(WriteFile(device, Some(&message), None, Some(&mut o))).and_then(|_| wait(&mut o));
        }
        if let (Ok(()), Some(answer)) = (&done, answer) {
            o = OVERLAPPED { hEvent: event, ..Default::default() };
            let mut whole = vec![0; answer.len().max(back)];
            done = begun(ReadFile(device, Some(&mut whole), None, Some(&mut o))).and_then(|_| wait(&mut o));
            answer.copy_from_slice(&whole[..answer.len()]);
        }
        let _ = CloseHandle(event);
        done
    }
}

/// The controller has two doors. Only one of them takes lighting messages.
fn speaks(file: &File) -> bool {
    let Some(caps) = caps(file) else { return false };
    (caps.UsagePage, caps.Usage, caps.FeatureReportByteLength) == (0xFF89, u16::from(REPORT), 64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(effect: Effect) -> Light {
        Light { effect, color: "#ff2100".into(), speed: 6, ..Default::default() }
    }

    #[test]
    #[ignore = "reads from this PC's real board, changes nothing"]
    fn a_real_board_says_how_long_its_settings_are() {
        let name = interfaces().into_iter().find(|p| p.to_ascii_lowercase().contains("vid_048d&pid_5702") && OpenOptions::new().read(true).share_mode(3).open(p).is_ok_and(|f| speaks(&f))).unwrap();
        let file = OpenOptions::new().read(true).write(true).share_mode(3).open(name).unwrap();
        let mut all = [0; 1024];
        all[0] = REPORT;
        println!("{:?} {:?} {:02x?}", get_feature(&file, &mut all), serial(&file).map(|s| s.len()), &all[..16]);
        assert_eq!(caps(&file).unwrap().FeatureReportByteLength, 64);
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
        assert_eq!(order(&about, &[0; 64], 0), [1, 0, 2]);
        about[48..52].copy_from_slice(&[0, 1, 2, 0]);
        assert_eq!(order(&about, &[0; 64], 1), [2, 1, 0]);
        assert_eq!(order(&[9; 64], &about, 0), [1, 0, 2]);
        // The third and fourth header are told about apart.
        let mut more = [0; 64];
        more[8..11].copy_from_slice(&[1, 2, 0]);
        assert_eq!(order(&about, &more, 3), [0, 2, 1]);
        assert_eq!((strip(2, [1, 0, 2], &colors)[0][1], strip(3, [1, 0, 2], &colors)[0][1]), (0x62, 0x63));
    }

    #[test]
    fn a_board_gets_exactly_its_own_outputs() {
        let of = |chip, number, model: &str| places(chip, number, Some(model)).into_iter().map(|p| (p.0, p.2)).collect::<Vec<_>>();
        let me = of(0x5702, 0, "Gigabyte Technology Co., Ltd. B760M GAMING DDR4");
        assert_eq!(me, [("Fans and strips (D_LED)".into(), Port::Strip(0)), ("RGB strip (LED_C1)".into(), Port::Whole(&[1])), ("Motherboard".into(), Port::Whole(&[3]))]);
        // The longest name wins, and only a whole name counts.
        let three = |chip| places(chip, 0, Some("Gigabyte SOMETHING NEW")).len();
        assert_eq!((three(0x5702), three(0x5711), three(0x8950), three(GIGABYTE_USB)), (3, 5, 2, 1));
        for k in BOARDS {
            for name in k.names {
                let found = places(k.chip, k.number, Some(&format!("Gigabyte Technology Co., Ltd. {name}")));
                assert!(!found.is_empty(), "{name}");
                let mut outputs: Vec<u8> = found.iter().flat_map(|p| p.2.outputs(k.chip)).collect();
                let all = outputs.len();
                outputs.sort();
                outputs.dedup();
                assert!(outputs.len() == all && outputs.iter().all(|&o| o < 11), "{name}");
            }
        }
        assert_eq!(effect(9, &light(Effect::Steady))[1..6], [0x91, 0, 2, 0, 0]);
    }
}
