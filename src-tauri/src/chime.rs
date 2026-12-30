//! A soft chime when a reading passes one of the user's limits. It lives beside the measuring, so it also rings while the window is closed or a game is in front.
use crate::db::Point;
use crate::sensors::Volume;
use crate::settings::Settings;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::thread;
use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

/// As long as the warning in the window waits, so a short spike stays quiet.
const HELD_MS: i64 = 10_000;
/// A reading that dances around its limit rings once in this time.
const QUIET_MS: i64 = 5 * 60_000;

#[derive(Default)]
struct Limit {
    since: Option<i64>,
    /// It rang, or was already so when the app started.
    known: bool,
    rang: Option<i64>,
}

#[derive(Default)]
pub struct Watch {
    limits: HashMap<String, Limit>,
}

impl Watch {
    /// Whether to ring now.
    pub fn look(&mut self, p: &Point, volumes: &[Volume], cfg: &Settings) -> bool {
        let over = |v: Option<f64>, limit: f64| v.is_some_and(|v| v >= limit);
        let mut all = vec![
            ("cpu".to_string(), over(p.cpu_pct, cfg.warn_cpu_pct)),
            ("memory".into(), over(p.ram_pct, cfg.warn_ram_pct)),
            ("cpu heat".into(), over(p.cpu_temp, cfg.warn_cpu_temp)),
            ("gpu heat".into(), over(p.gpu_temp, cfg.warn_gpu_temp)),
            ("power".into(), over(p.total_w, cfg.warn_total_watts)),
        ];
        all.extend(volumes.iter().map(|v| (v.mount.clone(), v.total > 0 && over(Some((v.total - v.free) as f64 / v.total as f64 * 100.0), cfg.warn_disk_pct))));
        let mut ring = false;
        for (name, over) in all {
            // A drive that was full before is no news each time the app starts.
            let full = over && volumes.iter().any(|v| v.mount == name);
            let l = self.limits.entry(name).or_insert_with(|| Limit { known: full, ..Default::default() });
            if !over {
                (l.since, l.known) = (None, false);
            } else if p.t - *l.since.get_or_insert(p.t) >= HELD_MS && !l.known {
                l.known = true;
                if l.rang.is_none_or(|at| p.t - at >= QUIET_MS) {
                    l.rang = Some(p.t);
                    ring = true;
                }
            }
        }
        ring
    }
}

/// Two soft bell notes as a WAV file, made here so no sound file has to come along.
fn sound() -> Vec<u8> {
    const RATE: usize = 44_100;
    let samples: Vec<u8> = (0..RATE * 9 / 10)
        .flat_map(|i| {
            let t = i as f64 / RATE as f64;
            let note = |from: f64, hz: f64| {
                let t = t - from;
                if t < 0.0 { 0.0 } else { (t * 150.0).min(1.0) * (-t * 6.5).exp() * ((t * hz * std::f64::consts::TAU).sin() + 0.25 * (t * hz * 2.0 * std::f64::consts::TAU).sin()) }
            };
            // The very end fades to nothing, so it doesn't click.
            let v = (note(0.0, 659.3) + note(0.14, 987.8)) * 0.16 * ((0.9 - t) * 20.0).min(1.0);
            ((v * 32767.0) as i16).to_le_bytes()
        })
        .collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + samples.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend((RATE as u32).to_le_bytes());
    wav.extend((RATE as u32 * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend((samples.len() as u32).to_le_bytes());
    wav.extend(samples);
    wav
}

/// Returns at once. Without speakers nothing happens.
pub fn ring() {
    static SOUND: OnceLock<Vec<u8>> = OnceLock::new();
    thread::spawn(|| {
        let wav = SOUND.get_or_init(sound);
        // SAFETY: the sound lives as long as the program, and with SND_MEMORY the pointer is read as a WAV file, not as a name.
        let _ = unsafe { PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_NODEFAULT) };
    });
}

#[tauri::command]
pub fn play_chime() {
    ring();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64, cpu_temp: f64) -> Point {
        Point { t: secs * 1000, cpu_temp: Some(cpu_temp), ..Default::default() }
    }

    #[test]
    fn it_rings_once_for_each_limit_that_is_passed() {
        let (mut w, cfg) = (Watch::default(), Settings::default());
        let mut rings = |from: i64, to: i64, heat: f64| (from..to).filter(|&s| w.look(&at(s, heat), &[], &cfg)).collect::<Vec<_>>();
        assert!(rings(0, 60, 89.0).is_empty());
        // Nine seconds are a spike.
        assert!(rings(60, 69, 95.0).is_empty() && rings(69, 70, 50.0).is_empty());
        assert_eq!(rings(70, 200, 95.0), [80]);
        // Back again soon after stays quiet, later it rings.
        assert!(rings(200, 201, 50.0).is_empty() && rings(201, 300, 95.0).is_empty() && rings(300, 301, 50.0).is_empty());
        assert_eq!(rings(500, 600, 95.0), [510]);
    }

    #[test]
    fn a_drive_that_was_already_full_is_no_news() {
        let (mut w, cfg) = (Watch::default(), Settings::default());
        let drive = |mount: &str, free| Volume { mount: mount.into(), label: String::new(), total: 100, free, read_bps: 0.0, write_bps: 0.0 };
        let mut rings = |from: i64, to: i64, c, d| (from..to).filter(|&s| w.look(&at(s, 40.0), &[drive("C:", c), drive("D:", d)], &cfg)).count();
        assert_eq!(rings(0, 30, 5, 50), 0);
        assert_eq!(rings(30, 60, 5, 5), 1);
    }

    #[test]
    fn the_sound_is_a_whole_and_gentle_file() {
        let s = sound();
        assert_eq!((&s[..4], &s[8..16], &s[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes(s[4..8].try_into().unwrap()) as usize, s.len() - 8);
        assert_eq!(u32::from_le_bytes(s[40..44].try_into().unwrap()) as usize, s.len() - 44);
        let loudest = s[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
        assert!((3000..13_000).contains(&loudest), "{loudest}");
        assert!(s[s.len() - 2..] == [0, 0] || i16::from_le_bytes([s[s.len() - 2], s[s.len() - 1]]).abs() < 50);
    }
}
