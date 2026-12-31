//! The USB lighting controller on Asus motherboards (Aura), from about 2018 on.
//!
//! The app only sends colours for the lights as they are now. What Asus' own program saved stays in the controller.
use crate::board_lights::{exchange, interfaces, open_for_messages};
use crate::controller::{Controller, Place};
use crate::effects::Rgb;

/// These sit on boards and also light what is soldered on them.
const WHOLE_BOARD: [&str; 5] = ["18f3", "1939", "19af", "1aa6", "1bed"];
/// These only drive the 3-pin headers.
const HEADERS_ONLY: [&str; 4] = ["1867", "1872", "18a3", "18a5"];

const ID: u8 = 0xEC;
const DIRECT: u8 = 0xFF;
/// Lights in one message.
const PART: usize = 20;
/// As many as a header is given. The pattern for the first lights repeats, so fans in a row look alike.
const LONGEST: usize = 120;
pub const STRIP: usize = 32;
/// The number the lights on the board itself listen to. Headers count from 0.
const BOARD: u8 = 4;

type Message = [u8; 65];
/// Sends a message. With `true` it waits for the answer to it.
type Line = Box<dyn FnMut(&Message, bool) -> Result<Message, String> + Send>;

fn message(rest: &[u8]) -> Message {
    let mut m = [0; 65];
    m[0] = ID;
    m[1..=rest.len()].copy_from_slice(rest);
    m
}

struct Zone {
    name: &'static str,
    about: &'static str,
    number: u8,
    count: usize,
    lights: usize,
}

pub struct Asus {
    line: Line,
    zones: Vec<Zone>,
    /// Tell every channel that its colours come from the app.
    claims: Vec<Message>,
}

impl Asus {
    pub fn open() -> Option<Self> {
        interfaces().iter().find_map(|name| {
            let low = name.to_ascii_lowercase();
            let model = low.split("vid_0b05&pid_").nth(1)?.get(..4)?;
            let whole = WHOLE_BOARD.contains(&model);
            if !whole && !HEADERS_ONLY.contains(&model) {
                return None;
            }
            let file = open_for_messages(name).ok()?;
            let line = move |m: &Message, wants: bool| {
                let failed = |e: windows::core::Error| format!("The Asus lighting controller doesn't answer: {}", e.message());
                let mut answer = [0; 65];
                exchange(&file, m, wants.then_some(&mut answer[..])).map_err(failed)?;
                Ok(answer)
            };
            Self::ask(Box::new(line), whole).ok()
        })
    }

    /// Which lights there are, and that they listen to the app from now on.
    fn ask(mut line: Line, whole: bool) -> Result<Self, String> {
        let about = line(&message(&[0xB0]), true)?;
        if about[1] != 0x30 {
            return Err("The Asus lighting controller says nothing about its lights".into());
        }
        let (headers, on_board) = (about[4 + 2].min(4), if whole { usize::from(about[4 + 0x1B]).min(LONGEST) } else { 0 });
        const HEADERS: [(&str, &str); 4] = [
            ("Fans and strips 1 (ARGB 1)", "The first 3-pin header, 5 V"),
            ("Fans and strips 2 (ARGB 2)", "The second 3-pin header, 5 V"),
            ("Fans and strips 3 (ARGB 3)", "The third 3-pin header, 5 V"),
            ("Fans and strips 4 (ARGB 4)", "The fourth 3-pin header, 5 V"),
        ];
        let mut zones: Vec<Zone> = (0..headers).zip(HEADERS).map(|(number, (name, about))| Zone { name, about, number, count: LONGEST, lights: STRIP }).collect();
        if on_board > 0 {
            zones.push(Zone { name: "Motherboard and 12 V strips", about: "Everything else on the board", number: BOARD, count: on_board, lights: 1 });
        }
        if zones.is_empty() {
            return Err("The Asus lighting controller has no lights".into());
        }
        let claims: Vec<_> = if whole {
            // The simpler of its two languages. An answer may or may not come.
            let _ = line(&message(&[0x52, 0x53, 0x00, 0x01]), true);
            let mut channels = vec![];
            for channel in 0..16 {
                line(&message(&[0x31, channel]), false)?;
                match line(&message(&[0xB1]), true) {
                    Ok(a) if a[1] == 0x31 && a[2] == channel && a[3] != 0 => channels.push(channel),
                    _ => break,
                }
            }
            // Older firmware doesn't tell. It counts the headers and the board from 0.
            if channels.is_empty() {
                channels = (0..zones.len() as u8).collect();
            }
            channels.iter().map(|&c| message(&[0x35, c, 0, 0, DIRECT])).collect()
        } else {
            (0..headers).map(|c| message(&[0x3B, c, 0, DIRECT])).collect()
        };
        for m in &claims {
            line(m, false)?;
        }
        Ok(Self { line, zones, claims })
    }
}

impl Controller for Asus {
    fn claim(&mut self) {
        for m in &self.claims {
            let _ = (self.line)(m, false);
        }
    }

    fn places(&self) -> Vec<Place> {
        self.zones.iter().map(|z| Place::new(z.name, z.about, z.lights)).collect()
    }

    fn show(&mut self, zone: usize, colors: &[Rgb]) -> Result<(), String> {
        let (Some(z), false) = (self.zones.get(zone), colors.is_empty()) else { return Ok(()) };
        for m in parts(z, colors) {
            (self.line)(&m, false)?;
        }
        Ok(())
    }
}

fn parts(z: &Zone, colors: &[Rgb]) -> Vec<Message> {
    (0..z.count)
        .step_by(PART)
        .map(|first| {
            let n = PART.min(z.count - first);
            // The last part makes all of them visible at once.
            let last = if first + n == z.count { 0x80 } else { 0 };
            let mut m = message(&[0x40, z.number | last, first as u8, n as u8]);
            for i in 0..n {
                m[5 + i * 3..8 + i * 3].copy_from_slice(&colors[(first + i) % colors.len()]);
            }
            m
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn board(whole: bool, tells: bool) -> (Asus, Vec<Message>) {
        let sent = Arc::new(Mutex::new(vec![]));
        let heard = sent.clone();
        let line = move |m: &Message, _: bool| {
            let mut sent = heard.lock().unwrap();
            let before = sent.last().map_or(0, |m: &Message| m[2]);
            sent.push(*m);
            Ok(match m[1] {
                0xB0 => {
                    let mut a = message(&[0x30]);
                    (a[6], a[4 + 0x1B]) = (2, 5);
                    a
                }
                0xB1 if tells && before < 4 => message(&[0x31, before, 0x20]),
                _ => [0; 65],
            })
        };
        let b = Asus::ask(Box::new(line), whole).unwrap();
        let sent = sent.lock().unwrap().clone();
        (b, sent)
    }

    #[test]
    fn a_board_lists_its_headers_and_hands_over_every_channel() {
        let taken = |sent: &[Message]| sent.iter().filter(|m| m[1] == 0x35 || m[1] == 0x3B).map(|m| (m[1], m[2], m[4], m[5])).collect::<Vec<_>>();
        let (b, sent) = board(true, true);
        assert_eq!(b.zones.iter().map(|z| (z.number, z.count, z.lights)).collect::<Vec<_>>(), [(0, 120, 32), (1, 120, 32), (4, 5, 1)]);
        assert_eq!(taken(&sent), [(0x35, 0, 0, 255), (0x35, 1, 0, 255), (0x35, 2, 0, 255), (0x35, 3, 0, 255)]);
        assert_eq!(taken(&board(true, false).1).len(), 3);
        let (b, sent) = board(false, false);
        assert_eq!((b.zones.len(), taken(&sent)), (2, vec![(0x3B, 0, 255, 0), (0x3B, 1, 255, 0)]));
        // 0x3F would save to the controller.
        assert!(sent.iter().all(|m| m[1] != 0x3F));
        assert!(Asus::ask(Box::new(|_, _| Ok([0; 65])), true).is_err());
    }

    #[test]
    fn colours_are_split_and_the_last_part_shows_them() {
        let z = Zone { name: "", about: "", number: 1, count: LONGEST, lights: STRIP };
        let mut colors = [[1, 2, 3]; STRIP];
        colors[0] = [9, 8, 7];
        let p = parts(&z, &colors);
        assert_eq!(p.len(), 6);
        assert_eq!(p[0][..11], [ID, 0x40, 1, 0, 20, 9, 8, 7, 1, 2, 3]);
        // The pattern starts again after 32 lights.
        assert_eq!((p[1][3], p[1][5 + 12 * 3]), (20, 9));
        assert_eq!(p[5][..5], [ID, 0x40, 0x81, 100, 20]);
        let small = parts(&Zone { count: 5, number: BOARD, ..z }, &[[4, 5, 6]]);
        assert_eq!((small.len(), &small[0][..5], small[0][19]), (1, &[ID, 0x40, 0x84, 0, 5][..], 6));
        assert_eq!(small[0][20], 0);
    }
}
