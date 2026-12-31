//! Lighting controllers on boards from Lenovo (Legion), HP (Omen 25L, 30L and others) and JGINYUE. Nothing is saved to them.
use crate::board_lights::{caps, exchange, interfaces, open_for_messages, set_feature};
use crate::controller::{Controller, Place, repeat};
use crate::effects::Rgb;
use std::fs::File;
use std::thread::sleep;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Lenovo,
    Hp,
    Jginyue,
}

const LENOVO: [(&str, u8); 7] = [("CPU fan", 0x13), ("Rear fan", 0x11), ("Top lights", 0x12), ("Front fans 1", 0x10), ("Front fans 2", 0x14), ("Logo", 0x17), ("Ambient light", 0x18)];
const HP: [&str; 7] = ["Logo", "Light bar", "Front fan", "CPU cooler", "Bottom fan", "Middle fan", "Top fan"];
/// A JGINYUE header takes 100 lights in one message.
const LONGEST: usize = 100;
const STRIP: usize = 40;

/// Settings or a message, and its bytes.
#[derive(Debug, PartialEq)]
enum Send {
    Feature(Vec<u8>),
    Message(Vec<u8>),
}

fn filled(size: usize, at: &[(usize, &[u8])]) -> Vec<u8> {
    let mut p = vec![0; size];
    at.iter().for_each(|(i, bytes)| p[*i..i + bytes.len()].copy_from_slice(bytes));
    p
}

impl Kind {
    fn of(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        [("vid_17ef&pid_c955", Kind::Lenovo), ("vid_103c&pid_84fd", Kind::Hp), ("vid_0416&pid_a125", Kind::Jginyue)].into_iter().find(|k| name.contains(k.0)).map(|k| k.1)
    }

    fn places(self) -> Vec<Place> {
        match self {
            Kind::Lenovo => LENOVO.iter().map(|(name, _)| Place::new(name, "On the Lenovo lighting controller", 1)).collect(),
            Kind::Hp => HP.iter().map(|name| Place::new(name, "On the HP lighting controller", 1)).collect(),
            Kind::Jginyue => vec![
                Place::new("Fans and strips 1 (ARGB 1)", "The first 3-pin header, 5 V", STRIP),
                Place::new("Fans and strips 2 (ARGB 2)", "The second 3-pin header, 5 V", STRIP),
            ],
        }
    }

    /// Once, before the first colours.
    fn begin(self) -> Vec<Send> {
        match self {
            // Header, lights, usual colour order, direction, colours come from the app.
            Kind::Jginyue => [1, 2].map(|header| Send::Message(filled(16, &[(0, &[5, header, LONGEST as u8, 1, 0, 1])]))).into(),
            _ => vec![],
        }
    }

    fn show(self, place: usize, colors: &[Rgb]) -> Vec<Send> {
        let [r, g, b] = colors[0];
        match self {
            Kind::Lenovo => {
                // Steady, speed, full brightness.
                let light = [LENOVO[place].1, 1, 2, 4, r, g, b];
                vec![Send::Feature(filled(64, &[(0, &[0xCC]), (1, &light)])), Send::Feature(filled(64, &[(0, &[0xCC, 0x28, 6]), (33, &light)]))]
            }
            Kind::Hp => {
                let n = place as u8 + 1;
                // The steady colour of HP's own program. Mode 4 is its sound effect, and an Omen 25L stayed dark in it.
                vec![Send::Message(filled(58, &[(2, &[0x12, 1, 1, 1]), (8, &[r, g, b].repeat(place + 1)), (0x30, &[100, 2]), (0x36, &[n, 1])]))]
            }
            Kind::Jginyue => vec![Send::Feature(filled(302, &[(0, &[4, place as u8 + 1]), (2, &repeat(colors, LONGEST))]))],
        }
    }

    fn finish(self) -> Vec<Send> {
        match self {
            // The places stop copying each other, then all show what they were given.
            Kind::Lenovo => vec![Send::Feature(filled(64, &[(0, &[0xCC, 0x42])])), Send::Feature(filled(64, &[(0, &[0xCC, 0x2D, 255, 255])]))],
            _ => vec![],
        }
    }
}

/// HP made two versions of its controller. The longer messages have a number and their length in front.
fn long_form(message: &mut [u8]) {
    message[..2].copy_from_slice(&[1, 62]);
}

pub struct Maker {
    kind: Kind,
    file: File,
    /// The length of a message to the controller.
    size: u16,
    changed: bool,
}

impl Maker {
    pub fn open() -> Option<Self> {
        interfaces().iter().find_map(|name| {
            let kind = Kind::of(name)?;
            let file = open_for_messages(name).ok()?;
            // Lenovo's controller has more doors than one.
            if kind == Kind::Lenovo && caps(&file).is_none_or(|c| (c.UsagePage, c.Usage) != (0xFF89, 0xCC)) {
                return None;
            }
            let size = caps(&file).map_or(0, |c| c.OutputReportByteLength);
            let me = Self { kind, file, size, changed: false };
            me.send(kind.begin()).ok()?;
            Some(me)
        })
    }

    fn send(&self, all: Vec<Send>) -> Result<(), String> {
        all.into_iter()
            .try_for_each(|s| match s {
                Send::Feature(p) => set_feature(&self.file, &p).map_err(|e| e.to_string()),
                Send::Message(mut p) => {
                    if self.kind == Kind::Hp && self.size > 58 {
                        long_form(&mut p);
                    }
                    exchange(&self.file, &p, None).map_err(|e| e.message())?;
                    if self.kind == Kind::Hp {
                        // The makers of other programs for it had to pause too.
                        sleep(Duration::from_millis(20));
                    }
                    Ok(())
                }
            })
            .map_err(|e| format!("The lighting controller refused: {e}"))
    }
}

impl Controller for Maker {
    fn claim(&mut self) {
        let _ = self.send(self.kind.begin());
    }

    fn places(&self) -> Vec<Place> {
        self.kind.places()
    }

    fn show(&mut self, place: usize, colors: &[Rgb]) -> Result<(), String> {
        if colors.is_empty() || place >= self.places().len() {
            return Ok(());
        }
        self.changed = true;
        self.send(self.kind.show(place, colors))
    }

    fn about(&self) -> String {
        format!("Lighting controller: {:?}, messages of {} bytes\n", self.kind, self.size)
    }

    fn finish(&mut self) -> Result<(), String> {
        if std::mem::take(&mut self.changed) { self.send(self.kind.finish()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_have_their_shape() {
        assert_eq!(Kind::of(r"\\?\HID#VID_103C&PID_84FD#x"), Some(Kind::Hp));
        assert_eq!(Kind::of("vid_103c&pid_0001"), None);
        let bytes = |s: &Send| match s {
            Send::Feature(p) | Send::Message(p) => p.clone(),
        };
        for kind in [Kind::Lenovo, Kind::Hp, Kind::Jginyue] {
            for i in 0..kind.places().len() {
                assert!(!kind.show(i, &[[1, 2, 3]]).is_empty());
            }
        }
        let mut hp = bytes(&Kind::Hp.show(6, &[[1, 2, 3]])[0]);
        assert_eq!((&hp[..6], &hp[26..30], &hp[0x30..0x32], &hp[0x36..]), (&[0, 0, 0x12, 1, 1, 1][..], &[1, 2, 3, 0][..], &[100, 2][..], &[7, 1, 0, 0][..]));
        long_form(&mut hp);
        assert_eq!((hp.len(), &hp[..4]), (58, &[1, 62, 0x12, 1][..]));
        let lenovo = Kind::Lenovo.show(5, &[[1, 2, 3]]);
        assert_eq!((&bytes(&lenovo[0])[..8], &bytes(&lenovo[1])[33..40]), (&[0xCC, 0x17, 1, 2, 4, 1, 2, 3][..], &[0x17, 1, 2, 4, 1, 2, 3][..]));
        // 0x5E would save.
        assert!(Kind::Lenovo.finish().iter().all(|s| bytes(s)[1] != 0x5E));
        let strip = bytes(&Kind::Jginyue.show(1, &[[1, 2, 3], [4, 5, 6]])[0]);
        assert_eq!((strip.len(), &strip[..9], strip[301]), (302, &[4, 2, 1, 2, 3, 4, 5, 6, 1][..], 6));
    }
}
