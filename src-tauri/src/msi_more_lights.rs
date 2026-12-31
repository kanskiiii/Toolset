//! MSI motherboards from before and after the ones in `msi_lights`. Their USB controllers speak other languages.
//!
//! As there, only boards other people have already lit are touched, and nothing is ever saved to the controller.
use crate::board_lights::{caps, exchange, get_feature, interfaces, open_for_messages, set_feature};
use crate::controller::{Controller, Place, repeat};
use crate::effects::Rgb;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::thread::sleep;
use std::time::Duration;

fn open(name: &str) -> Option<File> {
    OpenOptions::new().read(true).write(true).share_mode(3).open(name).ok()
}

/// The four characters after MS- that every MSI board has in its name.
fn code(model: Option<&str>, name: &str) -> Option<u16> {
    let hex = |s: &str| u16::from_str_radix(s.get(..4)?, 16).ok();
    let name = name.to_ascii_lowercase();
    let usb = name.split("vid_1462&pid_").nth(1).and_then(hex);
    if usb.is_none() && !name.contains("vid_0db0&pid_0076") {
        return None;
    }
    model.and_then(|m| m.split("(MS-").nth(1)).and_then(hex).or(usb)
}

// ---- 2018 and 2019: one colour for each output, all in one message that ends with the byte for saving.

const BIG: usize = 162;
const SMALL: usize = 112;
/// Lights on the board, and whether it has a second 4-pin header, a second 3-pin header, a Corsair header and a first 4-pin header.
const OLD: [(u16, usize, bool, bool, bool, bool); 10] = [
    (0x1720, 10, true, false, true, true),
    (0x7B12, 10, true, false, true, true),
    (0x7B16, 7, false, false, true, true),
    (0x7B17, 10, true, false, true, true),
    (0x7B18, 6, true, false, false, true),
    (0x7B50, 6, true, true, false, true),
    (0x7B85, 7, true, false, true, true),
    (0x7B92, 10, true, false, true, true),
    (0x7D04, 7, false, false, true, true),
    (0xB926, 3, false, false, false, false),
];

pub struct Old {
    file: File,
    settings: Vec<u8>,
    places: Vec<(Place, Vec<usize>)>,
    changed: bool,
}

fn old_places(board: &(u16, usize, bool, bool, bool, bool), size: usize) -> Vec<(Place, Vec<usize>)> {
    let &(_, on_board, rgb2, rainbow2, corsair, rgb1) = board;
    let big = size == BIG;
    let on_board = on_board.min(if big { 10 } else { 6 });
    let on_board = std::iter::once(41).chain((0..on_board).map(|i| 51 + i * 10)).collect();
    [
        (true, "Fans and strips 1 (JRAINBOW1)", "The first 3-pin header, 5 V", vec![11]),
        // The board's tenth light gave its place to this header.
        (rainbow2 && big, "Fans and strips 2 (JRAINBOW2)", "The second 3-pin header, 5 V", vec![141]),
        (corsair, "Corsair fans (JCORSAIR)", "The header for Corsair fans", vec![21, 31]),
        (rgb1, "RGB strip 1 (JRGB1)", "The first 4-pin header, 12 V", vec![1]),
        (rgb2 && big, "RGB strip 2 (JRGB2)", "The second 4-pin header, 12 V", vec![151]),
        (true, "Motherboard", "The lights on the board itself", on_board),
    ]
    .into_iter()
    .filter(|p| p.0)
    .map(|(_, name, about, at)| (Place::new(name, about, 1), at))
    .collect()
}

fn old_paint(settings: &mut [u8], at: usize, [r, g, b]: Rgb) {
    // Steady, colour, full brightness, second colour, a colour of our own.
    settings[at..at + 10].copy_from_slice(&[1, r, g, b, 10 << 2, r, g, b, 0x80, 0]);
}

impl Old {
    pub fn open(model: Option<&str>) -> Option<Self> {
        interfaces().iter().find_map(|name| {
            let code = code(model, name)?;
            let board = OLD.iter().find(|b| b.0 == code)?;
            let file = open(name)?;
            let mut settings = vec![0; 1024];
            settings[0] = 0x52;
            let n = get_feature(&file, &mut settings).ok()?;
            // Windows counts the first byte for some devices and not for others.
            let size = [BIG, SMALL].into_iter().find(|s| (s - 1..=s + 1).contains(&n))?;
            settings.truncate(size);
            settings[0] = 0x52;
            settings[size - 1] = 0;
            Some(Self { file, places: old_places(board, size), settings, changed: false })
        })
    }
}

impl Controller for Old {
    fn places(&self) -> Vec<Place> {
        self.places.iter().map(|p| p.0.clone()).collect()
    }

    fn show(&mut self, place: usize, colors: &[Rgb]) -> Result<(), String> {
        if let (Some((_, at)), Some(&color)) = (self.places.get(place), colors.first()) {
            at.iter().for_each(|&at| old_paint(&mut self.settings, at, color));
            self.changed = true;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        if std::mem::take(&mut self.changed) {
            set_feature(&self.file, &self.settings).map_err(|e| format!("The lighting controller on the MSI board refused: {e}"))?;
        }
        Ok(())
    }
}

// ---- From 2024 on: every light has its own colour, in one message for each output.

/// The MS numbers of the boards whose controller speaks this.
#[rustfmt::skip]
const NEW: [u16; 32] = [
    0x7C91, 0x7E20, 0x7E32, 0x7E34, 0x7E41, 0x7E47, 0x7E49, 0x7E50, 0x7E51, 0x7E53, 0x7E56, 0x7E57, 0x7E59, 0x7E61, 0x7E62, 0x7E66, 0x7E70, 0x7E71,
    0x7E75, 0x7E76, 0x7E78, 0x7E79, 0x7E80, 0x7E81, 0x7E82, 0x7E83, 0x7E84, 0x7E85, 0x7E86, 0x7E87, 0x7E89, 0x7E97,
];

const COLORS: usize = 7 + 720;
const SETUP: usize = 290;
/// The pattern repeats after this many lights, so fans in a row look alike.
const STRIP: usize = 40;
const LONGEST: usize = 120;

/// One output: its row in the settings, the two bytes that name it in a message, its lights.
#[derive(Clone, Debug, PartialEq)]
struct Output {
    place: Place,
    row: usize,
    id: [u8; 2],
    count: usize,
}

fn new_outputs(code: u16, model: &str) -> Vec<Output> {
    // The Edge boards share their number with boards that have no light on the cover.
    let (cover1, cover2) = match code {
        0x7E85 => (6, 2),
        0x7E59 | 0x7E62 if model.contains("EDGE TI") => (10, 0),
        _ => (0, 0),
    };
    let long = if code == 0x7E85 { STRIP } else { LONGEST };
    [
        ("Fans and strips 1 (JARGB1)", "The first 3-pin header, 5 V", 0, [4, 0], long),
        ("Fans and strips 2 (JARGB2)", "The second 3-pin header, 5 V", 1, [4, 1], long),
        ("Fans and strips 3 (JARGB3)", "The third 3-pin header, 5 V", 2, [4, 2], long),
        ("Fans (JAF)", "MSI's own header for fans", 3, [8, 0], LONGEST),
        ("RGB strip (JRGB1)", "The 4-pin header, 12 V", 9, [2, 0], usize::from(code == 0x7E83)),
        ("Cover 1", "The light on the cover", 4, [6, 0], cover1),
        ("Cover 2", "The second light on the cover", 6, [3, 2], cover2),
    ]
    .into_iter()
    .filter(|o| o.4 > 0)
    .map(|(name, about, row, id, count)| Output { place: Place::new(name, about, count.min(STRIP)), row, id, count })
    .collect()
}

/// Tells the controller that colours come from the app. The last byte would save that, and stays 0.
fn new_setup(outputs: &[Output], together: bool) -> [u8; SETUP] {
    let mut p = [0; SETUP];
    p[0] = 0x50;
    for row in 0..18 {
        let at = 1 + row * 16;
        let count = outputs.iter().find(|o| o.row == row).map(|o| o.count);
        p[at + 15] = if row < 4 { count.unwrap_or(LONGEST) as u8 } else { 0x1E };
        // The last row stands for everything together.
        if count.is_none() && row != 17 {
            continue;
        }
        p[at..at + 14].copy_from_slice(&[9, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 3]);
        let alone = matches!(row, 0..=2 | 6) && !together || row == 3;
        p[at + 14] = if alone { 0x15 } else { 0x95 };
    }
    p
}

fn new_colors(id: [u8; 2], colors: &[u8]) -> [u8; COLORS] {
    let mut p = [0; COLORS];
    p[..7].copy_from_slice(&[0x51, 9, id[0], id[1], 0, 0, (colors.len() / 3) as u8]);
    p[7..7 + colors.len()].copy_from_slice(colors);
    p
}

/// This board shows its covers and headers through one message. Its fan header stays apart.
const TOGETHER: u16 = 0x7E85;

fn new_messages(outputs: &[Output], colors: &[Vec<u8>], changed: &[bool], together: bool) -> Vec<[u8; COLORS]> {
    let alone = |o: &Output| !together || o.row == 3;
    let mut all: Vec<_> = (0..outputs.len()).filter(|&i| changed[i] && alone(&outputs[i])).map(|i| new_colors(outputs[i].id, &colors[i])).collect();
    let mut joined: Vec<usize> = (0..outputs.len()).filter(|&i| !alone(&outputs[i])).collect();
    if joined.iter().any(|&i| changed[i]) {
        joined.sort_by_key(|&i| [4, 6, 0, 1, 2].iter().position(|&r| r == outputs[i].row));
        all.push(new_colors([6, 0], &joined.iter().flat_map(|&i| colors[i].clone()).collect::<Vec<_>>()));
    }
    all
}

pub struct New {
    file: File,
    outputs: Vec<Output>,
    together: bool,
    colors: Vec<Vec<u8>>,
    changed: Vec<bool>,
}

impl New {
    pub fn open(model: Option<&str>) -> Option<Self> {
        interfaces().iter().find_map(|name| {
            let code = code(model, name).filter(|c| NEW.contains(c))?;
            let file = open(name)?;
            // Another size means another language.
            if usize::from(caps(&file)?.FeatureReportByteLength) < COLORS {
                return None;
            }
            // Without this the controller doesn't take what follows.
            let mut now = [0; 1024];
            now[0] = 0x50;
            let _ = get_feature(&file, &mut now);
            let outputs = new_outputs(code, model.unwrap_or_default());
            Self::wake(name);
            let together = code == TOGETHER;
            set_feature(&file, &new_setup(&outputs, together)).ok()?;
            sleep(Duration::from_millis(20));
            let colors = outputs.iter().map(|o| vec![0; o.count * 3]).collect();
            Some(Self { file, changed: vec![false; outputs.len()], together, colors, outputs })
        })
    }

    /// The lights may be switched off as a whole, and the headers may wait for fans with a newer language.
    fn wake(name: &str) {
        let Ok(line) = open_for_messages(name) else { return };
        let ask = |id: u8, at: &[(usize, u8)]| {
            let (mut m, mut answer) = ([0; 64], [0; 64]);
            (m[0], m[1]) = (1, id);
            at.iter().for_each(|&(i, v)| m[i] = v);
            exchange(&line, &m, Some(&mut answer)).ok().map(|_| answer)
        };
        if ask(0xBA, &[]).is_some_and(|a| a[1] == 0x5A && a[6] == 0) {
            ask(0xBB, &[(6, 1)]);
        }
        for header in 0..4 {
            ask(0x84, &[(6, header)]);
        }
    }
}

impl Controller for New {
    fn claim(&mut self) {
        // If it refuses, the colours that follow say so.
        let _ = set_feature(&self.file, &new_setup(&self.outputs, self.together));
        sleep(Duration::from_millis(20));
    }

    fn places(&self) -> Vec<Place> {
        self.outputs.iter().map(|o| o.place.clone()).collect()
    }

    fn show(&mut self, place: usize, colors: &[Rgb]) -> Result<(), String> {
        if let (Some(o), false) = (self.outputs.get(place), colors.is_empty()) {
            self.colors[place] = repeat(colors, o.count);
            self.changed[place] = true;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        for m in new_messages(&self.outputs, &self.colors, &self.changed, self.together) {
            set_feature(&self.file, &m).map_err(|e| format!("The lighting controller on the MSI board refused: {e}"))?;
        }
        self.changed.fill(false);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_is_known_by_its_number() {
        let new = r"\\?\HID#VID_0DB0&PID_0076#x";
        assert_eq!(code(Some("Micro-Star MAG X870 TOMAHAWK WIFI (MS-7E51)"), new), Some(0x7E51));
        assert_eq!((code(None, new), code(Some("Z390 (MS-7B18)"), "vid_046d&pid_7b18")), (None, None));
        assert_eq!((code(None, r"HID#VID_1462&PID_7B18#x"), code(None, "vid_1462&pid_")), (Some(0x7B18), None));
    }

    #[test]
    fn old_boards_never_write_outside_their_outputs() {
        for board in &OLD {
            for size in [BIG, SMALL] {
                let mut used = vec![];
                for (_, places) in old_places(board, size) {
                    for at in places {
                        let mut s = vec![0; size];
                        old_paint(&mut s, at, [1, 2, 3]);
                        assert_eq!((s[0], s[size - 1]), (0, 0));
                        used.push(at);
                    }
                }
                let all = used.len();
                used.sort();
                used.dedup();
                assert_eq!(used.len(), all, "{board:x?}");
            }
        }
        assert_eq!(old_places(&OLD[4], BIG).len(), 4);
        assert_eq!(old_places(&OLD[9], BIG).len(), 2);
    }

    #[test]
    fn new_boards_hand_their_headers_over_and_save_nothing() {
        let o = new_outputs(0x7E51, "MAG X870 TOMAHAWK WIFI");
        assert_eq!(o.iter().map(|o| (o.row, o.count)).collect::<Vec<_>>(), [(0, 120), (1, 120), (2, 120), (3, 120)]);
        let p = new_setup(&o, false);
        assert_eq!(p[..17], [0x50, 9, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 3, 0x15, 120]);
        assert_eq!(p[65..81], [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x1E]);
        assert_eq!((p[273], p[287], p[288], p[289]), (9, 0x95, 0x1E, 0));
        assert_eq!(new_outputs(0x7E59, "MPG X870E EDGE TI WIFI (MS-7E59)").len(), 5);
        assert_eq!(new_outputs(0x7E59, "MAG X870E TOMAHAWK WIFI (MS-7E59)").len(), 4);
    }

    #[test]
    fn colours_go_to_each_header_or_to_all_in_one() {
        let send = |code: u16| {
            let o = new_outputs(code, "");
            let colors: Vec<_> = o.iter().enumerate().map(|(i, o)| repeat(&[[i as u8; 3]], o.count)).collect();
            new_messages(&o, &colors, &vec![true; o.len()], code == TOGETHER)
        };
        let m = send(0x7E51);
        assert_eq!(m.iter().map(|m| (m[2], m[3], m[6], m[7])).collect::<Vec<_>>(), [(4, 0, 120, 0), (4, 1, 120, 1), (4, 2, 120, 2), (8, 0, 120, 3)]);
        let m = send(TOGETHER);
        assert_eq!(m.iter().map(|m| (m[2], m[6])).collect::<Vec<_>>(), [(8, 120), (6, 128)]);
        // The covers come first, then the three headers.
        assert_eq!([0, 6, 8, 48, 88].map(|i| m[1][7 + i * 3]), [4, 5, 0, 1, 2]);
        assert!(new_messages(&new_outputs(0x7E51, ""), &vec![vec![]; 4], &[false; 4], false).is_empty());
    }
}
