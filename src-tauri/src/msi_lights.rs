//! The USB lighting controller on MSI motherboards (Mystic Light), for the boards whose settings are 185 bytes long.
//!
//! Only boards other people have already lit this way are touched. The last byte of the settings would save them to the
//! controller's permanent memory, and it always stays 0.
use crate::board_lights::{exchange, get_feature, interfaces, open_for_messages, serial, set_feature};
use crate::controller::{Controller, Place};
use crate::effects::Rgb;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;

const SETTINGS: usize = 185;
/// The colours of every light on the board in one message.
const COLORS: usize = 5 + 240 * 3;
pub const STRIP: usize = 40;
/// The third fan output takes more, and shows the same pattern again after the first lights.
const LONG_STRIP: usize = 120;

/// Where the settings hold the effect of the lights on the board, and the one that means single colours from a program.
const LEAD: usize = 74;
const LISTENS: u8 = 0x25;

const RGB1: u8 = 1;
const RGB2: u8 = 2;
const FANS1: u8 = 4;
const FANS2: u8 = 8;
const FANS3: u8 = 16;
const COVER1: u8 = 32;
const COVER2: u8 = 64;
const BOARD: u8 = 128;

/// Product number, lights on the board, on its first and second cover, 4-pin headers, outputs, and whether every light can have its
/// own colour.
#[rustfmt::skip]
const BOARDS: &[(u16, usize, usize, usize, usize, u8, bool)] = &[
    (0x7B93, 6, 1, 0, 1, 189, false), (0x7C34, 0, 1, 1, 1, 125, false), (0x7C35, 0, 1, 0, 1, 61, false), (0x7C36, 6, 1, 0, 1, 189, false), (0x7C37, 6, 0, 0, 2, 143, false),
    (0x7C56, 6, 0, 0, 1, 141, true), (0x7C59, 0, 8, 0, 1, 61, false), (0x7C60, 6, 0, 0, 1, 29, true), (0x7C67, 6, 0, 0, 1, 5, true), (0x7C71, 6, 6, 0, 1, 189, true),
    (0x7C73, 6, 4, 0, 1, 189, true), (0x7C75, 6, 0, 0, 1, 141, true), (0x7C76, 6, 0, 0, 2, 143, false), (0x7C77, 0, 0, 0, 0, 12, true), (0x7C79, 6, 0, 0, 2, 143, true),
    (0x7C80, 6, 0, 0, 2, 143, true), (0x7C02, 6, 0, 0, 2, 143, true), (0x7C81, 6, 0, 0, 2, 143, true), (0x7C82, 6, 0, 0, 1, 5, true), (0x7C83, 6, 0, 0, 1, 5, false),
    (0x7C84, 6, 0, 0, 2, 143, false), (0x7C86, 6, 0, 0, 1, 5, false), (0x7C87, 6, 0, 0, 2, 15, true), (0x7C90, 6, 4, 0, 1, 189, true), (0x7C91, 6, 0, 0, 2, 143, true),
    (0x7C92, 6, 0, 0, 0, 4, true), (0x7C94, 6, 0, 0, 1, 13, true), (0x7C95, 6, 0, 0, 2, 143, true), (0x7C98, 6, 0, 0, 1, 5, true), (0x7D03, 0, 15, 18, 1, 125, true),
    (0x7D06, 4, 4, 0, 1, 189, true), (0x7D07, 4, 5, 0, 2, 175, true), (0x7D08, 6, 0, 0, 2, 143, true), (0x7D09, 6, 0, 0, 2, 13, true), (0x7D13, 6, 0, 0, 1, 29, true),
    (0x7D14, 6, 0, 0, 1, 5, true), (0x7D15, 6, 0, 0, 2, 143, true), (0x7D17, 6, 0, 0, 2, 13, true), (0x7D18, 6, 0, 0, 2, 5, true), (0x7D19, 6, 0, 0, 2, 5, true),
    (0x7D20, 6, 0, 0, 2, 5, true), (0x7D25, 6, 0, 0, 2, 13, true), (0x7D27, 6, 0, 0, 2, 29, true), (0x7D28, 6, 0, 0, 1, 29, true), (0x7D29, 6, 0, 0, 0, 4, true),
    (0x7D30, 6, 6, 0, 2, 189, true), (0x7D31, 4, 8, 0, 2, 189, true), (0x7D32, 1, 0, 0, 1, 29, true), (0x7D33, 6, 0, 0, 2, 5, true), (0x7D36, 6, 0, 0, 2, 5, true),
    (0x7D37, 6, 0, 0, 2, 13, true), (0x7D38, 0, 0, 0, 1, 29, true), (0x7D40, 0, 0, 0, 1, 5, true), (0x7D41, 6, 0, 0, 2, 15, true), (0x7D42, 6, 0, 0, 2, 13, true),
    (0x7D43, 0, 0, 0, 2, 13, true), (0x7D46, 0, 1, 1, 0, 13, true), (0x7D50, 6, 12, 0, 1, 189, true), (0x7D51, 6, 0, 0, 2, 29, true), (0x7D52, 6, 14, 0, 1, 189, true),
    (0x7D53, 6, 0, 0, 2, 143, true), (0x7D54, 6, 0, 0, 2, 143, true), (0x7D59, 0, 0, 0, 2, 13, true), (0x7D67, 0, 0, 0, 1, 13, true), (0x7D69, 9, 2, 4, 1, 253, true),
    (0x7D70, 0, 6, 0, 1, 61, true), (0x7D73, 1, 0, 0, 0, 4, true), (0x7D74, 0, 6, 0, 1, 61, true), (0x7D75, 0, 0, 0, 2, 15, true), (0x7D76, 0, 0, 0, 2, 15, true),
    (0x7D77, 0, 0, 0, 2, 15, true), (0x7D78, 0, 0, 0, 2, 15, true), (0x7D86, 0, 18, 4, 1, 125, true), (0x7D88, 0, 0, 0, 1, 1, true), (0x7D89, 0, 6, 0, 1, 61, true),
    (0x7D90, 0, 0, 0, 1, 13, true), (0x7D91, 1, 0, 0, 1, 29, true), (0x7D93, 6, 0, 0, 1, 141, true), (0x7D96, 0, 0, 0, 2, 15, true), (0x7D97, 6, 0, 0, 2, 13, true),
    (0x7D98, 0, 0, 0, 1, 13, true), (0x7D99, 6, 0, 0, 1, 13, true), (0x7E01, 0, 0, 0, 1, 13, true), (0x7E03, 6, 0, 0, 0, 4, true), (0x7E06, 0, 0, 0, 2, 13, true),
    (0x7E07, 0, 0, 0, 2, 29, true), (0x7E09, 0, 0, 0, 0, 28, true), (0x7E10, 0, 6, 0, 2, 47, true), (0x7E12, 0, 0, 0, 2, 15, true), (0x0076, 0, 0, 0, 2, 15, true),
    (0x7E16, 0, 0, 0, 2, 15, true), (0x7E24, 0, 0, 0, 2, 15, true), (0x7E25, 1, 0, 0, 1, 29, true), (0x7E26, 0, 0, 0, 2, 15, true), (0x7E27, 0, 0, 0, 2, 15, true),
    (0x7E28, 6, 0, 0, 2, 255, false), (0x7E30, 0, 0, 0, 2, 15, true),
];

/// Where each output's 10 bytes begin in the settings, for boards that take one colour per output.
fn places(output: u8, new: bool) -> &'static [usize] {
    match output {
        RGB1 => &[1],
        // Boards from the 500 series on keep the second header elsewhere.
        RGB2 if new => &[134],
        RGB2 => &[174],
        FANS1 => &[31],
        FANS2 => &[42],
        FANS3 => &[53],
        COVER1 => &[11],
        COVER2 => &[21],
        _ => &[74, 84, 94, 104, 114, 124],
    }
}

/// Name, explanation, outputs, and which of the lights in the big message.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    name: &'static str,
    about: &'static str,
    outputs: u8,
    first: usize,
    count: usize,
    lights: usize,
}

fn zones(board: &(u16, usize, usize, usize, usize, u8, bool)) -> Vec<Zone> {
    let &(_, on_board, cover1, cover2, headers, outputs, single) = board;
    let strips = on_board + cover1 + cover2;
    let fans = strips + headers;
    [
        ("Fans and strips 1 (JRAINBOW1)", "The first 3-pin header, 5 V", FANS1, fans, STRIP),
        ("Fans and strips 2 (JRAINBOW2)", "The second 3-pin header, 5 V", FANS2, fans + STRIP, STRIP),
        ("Fans and strips 3 (JRAINBOW3 or JCORSAIR)", "The third 3-pin header, 5 V", FANS3, fans + 2 * STRIP, LONG_STRIP),
        ("RGB strip 1 (JRGB1)", "The first 4-pin header, 12 V", RGB1, strips, 1),
        ("RGB strip 2 (JRGB2)", "The second 4-pin header, 12 V", RGB2, strips + 1, 1),
        ("Motherboard", "The lights on the board itself", outputs & (COVER1 | COVER2 | BOARD), 0, strips),
    ]
    .into_iter()
    .filter(|z| outputs & z.2 != 0)
    .map(|(name, about, outputs, first, count)| Zone { name, about, outputs, first, count, lights: if single && count >= STRIP { STRIP } else { 1 } })
    .collect()
}

/// Every output with the same settings: a steady colour, full brightness, a colour of our own.
fn plain() -> [u8; SETTINGS] {
    let mut p = [0; SETTINGS];
    p[0] = 0x52;
    let ten = [1, 11, 21, 31, 42, 64, 74, 84, 94, 104, 114, 124, 134, 144, 154, 164, 174];
    for at in ten {
        (p[at], p[at + 4], p[at + 8]) = (1, 10 << 2, 0x80);
    }
    // How many lights hang on the fan outputs.
    (p[41], p[52]) = (100, 100);
    (p[53], p[57]) = (1, 10 << 2);
    p
}

/// Tells the controller that the colours come from the app from now on, for all outputs in one message.
fn single_lights() -> [u8; SETTINGS] {
    let mut p = plain();
    (p[5], p[15], p[25], p[178]) = (0x08, 0x2A, 0x2A, 0x2A);
    (p[35], p[46], p[41], p[52]) = (0x29, 0x29, STRIP as u8, STRIP as u8);
    (p[57], p[61], p[63]) = (0x29, 0x82, LONG_STRIP as u8);
    // The lights on the board lead, and every other output follows them.
    (p[LEAD], p[78], p[82]) = (LISTENS, 0x29 | 0x80, 0xBF);
    p
}

fn no_colors() -> [u8; COLORS] {
    let mut p = [0; COLORS];
    p[..3].copy_from_slice(&[0x53, 0x25, 0x06]);
    p
}

pub struct Msi {
    file: File,
    zones: Vec<Zone>,
    single: bool,
    new: bool,
    /// The big message with every light's colour, or the settings where an output has one colour.
    colors: [u8; COLORS],
    settings: [u8; SETTINGS],
    begun: bool,
    /// The effect the board had before it was told to listen, and after.
    effects: Option<[Option<u8>; 2]>,
    changed: bool,
}

/// The board behind a device's name. Newer ones share one number and tell their own at the start of the serial number.
fn known(name: &str, serial: impl FnOnce() -> Option<String>) -> Option<&'static (u16, usize, usize, usize, usize, u8, bool)> {
    let name = name.to_ascii_lowercase();
    let own = match name.split("vid_1462&pid_").nth(1) {
        Some(rest) => rest.get(..4)?.to_string(),
        None if name.contains("vid_0db0&pid_0076") => serial()?.get(..4)?.to_string(),
        None => return None,
    };
    let pid = u16::from_str_radix(&own, 16).ok()?;
    BOARDS.iter().find(|b| b.0 == pid)
}

impl Msi {
    /// Also says why a board was left alone, for someone who helps.
    pub fn open() -> (Option<Self>, String) {
        let mut why = String::new();
        for name in interfaces() {
            let open = || OpenOptions::new().read(true).write(true).share_mode(3).open(&name).ok();
            let Some(board) = known(&name, || serial(&open()?)) else { continue };
            let Some(file) = open() else { continue };
            // Another size means another language, and a board that got the wrong one has been damaged before.
            let mut now = [0; 1024];
            now[0] = 0x52;
            let size = get_feature(&file, &mut now).unwrap_or(0);
            // Windows counts the first byte for some devices and not for others.
            if !(SETTINGS - 1..=SETTINGS + 1).contains(&size) {
                why += &format!("MSI settings: {size} bytes\n");
                continue;
            }
            let version = version(&name);
            why = format!("MSI controller: {}\n", version.map_or("no version".into(), |v| format!("{}.{}", v >> 4, v & 15)));
            // The first firmware of this board doesn't understand colours for single lights.
            if board.0 == 0x7C56 && version.is_none_or(|v| v < 6) {
                why += "MSI controller too old for this app\n";
                continue;
            }
            let me = Self {
                file,
                zones: zones(board),
                single: board.6,
                new: board.0 >= 0x7D03,
                colors: no_colors(),
                settings: plain(),
                begun: false,
                effects: None,
                changed: false,
            };
            return (Some(me), why);
        }
        (None, why)
    }

    /// What the lights on the board show now, as the controller tells it.
    fn effect(&self) -> Option<u8> {
        let mut now = [0; 1024];
        now[0] = 0x52;
        get_feature(&self.file, &mut now).ok().map(|_| now[LEAD])
    }
}

impl Controller for Msi {
    fn places(&self) -> Vec<Place> {
        self.zones.iter().map(|z| Place::new(z.name, z.about, z.lights)).collect()
    }

    fn about(&self) -> String {
        let text = |e: Option<u8>| e.map_or("no answer".into(), |e| if e == LISTENS { "listens to the app".into() } else { format!("effect {e}") });
        self.effects.map(|[before, after]| format!("MSI lights before: {}, after: {}\n", text(before), text(after))).unwrap_or_default()
    }

    fn claim(&mut self) {
        self.begun = false;
    }

    /// Kept until `finish`, because one message holds every output.
    fn show(&mut self, zone: usize, colors: &[Rgb]) -> Result<(), String> {
        if let (Some(z), false) = (self.zones.get(zone), colors.is_empty()) {
            paint(z, self.single, self.new, colors, &mut self.colors, &mut self.settings);
            self.changed = true;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        if !self.changed {
            return Ok(());
        }
        let refused = |e| format!("The lighting controller on the MSI board refused: {e}");
        if self.single {
            let before = (!self.begun).then(|| self.effect());
            if !self.begun {
                set_feature(&self.file, &single_lights()).map_err(refused)?;
                self.begun = true;
            }
            set_feature(&self.file, &self.colors).map_err(refused)?;
            if let Some(before) = before {
                self.effects = Some([before, self.effect()]);
            }
        } else {
            set_feature(&self.file, &self.settings).map_err(refused)?;
        }
        self.changed = false;
        Ok(())
    }
}

fn paint(z: &Zone, single: bool, new: bool, colors: &[Rgb], all: &mut [u8; COLORS], settings: &mut [u8; SETTINGS]) {
    if single {
        for i in 0..z.count {
            let at = 5 + (z.first + i) * 3;
            all[at..at + 3].copy_from_slice(&colors[i % colors.len()]);
        }
        return;
    }
    for output in (0..8).map(|b| 1 << b).filter(|b| z.outputs & b != 0) {
        for &at in places(output, new) {
            settings[at + 1..at + 4].copy_from_slice(&colors[0]);
            // The Corsair output has no second colour. Its bytes mean something else.
            if output != FANS3 {
                settings[at + 5..at + 8].copy_from_slice(&colors[0]);
            }
        }
    }
}

fn version(name: &str) -> Option<u8> {
    let file = open_for_messages(name).ok()?;
    let mut ask = [0xCC; 64];
    (ask[0], ask[1]) = (0x01, 0xB0);
    let mut answer = [0; 64];
    exchange(&file, &ask, Some(&mut answer)).ok()?;
    (answer[2] != 0).then_some(answer[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    const B550: &str = r"\\?\HID#VID_1462&PID_7C56#7&1&0&0000#{4d1e55b2}";

    #[test]
    fn a_b550_a_pro_is_known_and_strangers_are_not() {
        let b = known(B550, || None).unwrap();
        assert_eq!(b, &(0x7C56, 6, 0, 0, 1, RGB1 | FANS1 | FANS2 | BOARD, true));
        assert_eq!(zones(b).iter().map(|z| (z.first, z.count, z.lights)).collect::<Vec<_>>(), [(7, 40, 40), (47, 40, 40), (6, 1, 1), (0, 6, 1)]);
        for stranger in [r"\\?\HID#VID_1462&PID_3EA4#x", r"\\?\HID#VID_046D&PID_7C56#x", "vid_1462&pid_", "vid_0db0&pid_0076"] {
            assert!(known(stranger, || Some("".into())).is_none());
        }
        assert_eq!(known("VID_0DB0&PID_0076", || Some("7E1201".into())).map(|b| b.0), Some(0x7E12));
    }

    #[test]
    fn every_board_fits_into_its_messages() {
        for b in BOARDS {
            for z in zones(b) {
                assert!(z.first + z.count <= 240 && z.outputs != 0, "{b:x?}");
                assert!(z.lights == 1 || b.6);
                let (mut all, mut settings) = (no_colors(), plain());
                paint(&z, b.6, b.0 >= 0x7D03, &[[9, 8, 7]; STRIP], &mut all, &mut settings);
                // Nothing may ever be saved.
                assert_eq!((settings[SETTINGS - 1], settings[0], &all[..5]), (0, 0x52, &[0x53, 0x25, 6, 0, 0][..]));
            }
        }
        assert_eq!((single_lights()[SETTINGS - 1], plain()[SETTINGS - 1]), (0, 0));
    }

    #[test]
    fn colours_land_on_the_right_bytes() {
        let z = zones(known(B550, || None).unwrap());
        let (mut all, mut settings) = (no_colors(), plain());
        let mut colors = [[1, 2, 3]; STRIP];
        colors[39] = [7, 8, 9];
        paint(&z[0], true, false, &colors, &mut all, &mut settings);
        paint(&z[3], true, false, &[[4, 5, 6]], &mut all, &mut settings);
        assert_eq!(all[5..8], [4, 5, 6]);
        assert_eq!(all[20..29], [4, 5, 6, 0, 0, 0, 1, 2, 3]);
        assert_eq!(all[5 + 46 * 3..5 + 48 * 3], [7, 8, 9, 0, 0, 0]);
        assert_eq!(settings, plain());
        // One colour per output: the second 4-pin header sits elsewhere on newer boards.
        let rgb2 = Zone { outputs: RGB2, ..z[2].clone() };
        paint(&rgb2, false, false, &[[4, 5, 6]], &mut all, &mut settings);
        assert_eq!(settings[174..184], [1, 4, 5, 6, 40, 4, 5, 6, 0x80, 0]);
        paint(&rgb2, false, true, &[[4, 5, 6]], &mut all, &mut settings);
        assert_eq!(settings[134..144], [1, 4, 5, 6, 40, 4, 5, 6, 0x80, 0]);
    }

    #[test]
    fn the_board_leads_when_every_light_has_its_colour() {
        let p = single_lights();
        assert_eq!(p[74..84], [0x25, 0, 0, 0, 0xA9, 0, 0, 0, 0xBF, 0]);
        assert_eq!(p[31..42], [1, 0, 0, 0, 0x29, 0, 0, 0, 0x80, 0, 40]);
        assert_eq!(p[53..64], [1, 0, 0, 0, 0x29, 0, 0, 0, 0x82, 0, 120]);
    }
}
