//! What each light shows at a given moment. The page's preview and the real lights both come from here.
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

pub type Rgb = [u8; 3];
type Mix = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Off,
    Steady,
    Breathing,
    Flashing,
    DoubleFlash,
    Heartbeat,
    Cycle,
    Random,
    Spin,
    Rainbow,
    Flow,
    Waves,
    Comet,
    Chase,
    Wipe,
    Twinkle,
    Fire,
    Temperature,
    Load,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    pub effect: Effect,
    /// #rrggbb
    pub color: String,
    /// Further colours to mix with the first, up to five.
    pub more: Vec<String>,
    /// Percent.
    pub brightness: u8,
    /// 1 is the slowest, 10 the fastest.
    pub speed: u8,
    /// After how many lights a pattern starts again.
    pub length: u8,
    pub reverse: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self { effect: Effect::Steady, color: "#7a3cff".into(), more: vec![], brightness: 100, speed: 5, length: 16, reverse: false }
    }
}

impl Light {
    pub fn validate(&self) -> Result<(), String> {
        if self.more.len() > 5 || std::iter::once(&self.color).chain(&self.more).any(|c| rgb(c).is_none()) {
            return Err("Pick up to six colours that look like #7a3cff".into());
        }
        if self.brightness > 100 || !(1..=10).contains(&self.speed) || !(2..=120).contains(&self.length) {
            return Err("Brightness goes up to 100, speed from 1 to 10 and length from 2 to 120".into());
        }
        Ok(())
    }

    pub fn moves(&self) -> bool {
        !matches!(self.effect, Effect::Off | Effect::Steady)
    }
}

/// What the PC is doing, for the effects that follow it.
#[derive(Clone, Copy, Default)]
pub struct Pc {
    pub heat: Option<f64>,
    /// 0 to 1
    pub load: f64,
}

pub fn rgb(color: &str) -> Option<Rgb> {
    let hex = color.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn hue(turn: f64) -> Mix {
    [0.0, 1.0 / 3.0, 2.0 / 3.0].map(|at| {
        let away = (turn - at).rem_euclid(1.0);
        (2.0 - 6.0 * away.min(1.0 - away)).clamp(0.0, 1.0)
    })
}

/// Hue, saturation and brightness, each from 0 to 1.
fn hsv(c: Mix) -> Mix {
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let span = max - min;
    if span < 1e-9 {
        return [0.0, 0.0, max];
    }
    let sixth = if max == c[0] {
        (c[1] - c[2]) / span
    } else if max == c[1] {
        2.0 + (c[2] - c[0]) / span
    } else {
        4.0 + (c[0] - c[1]) / span
    };
    [(sixth / 6.0).rem_euclid(1.0), span / max, max]
}

/// Goes the short way round the colour wheel. Mixing red, green and blue directly turns grey halfway.
fn blend(a: Mix, b: Mix, at: f64) -> Mix {
    let (mut a, mut b) = (hsv(a), hsv(b));
    // White and black have no hue of their own.
    if a[1] == 0.0 {
        a[0] = b[0];
    } else if b[1] == 0.0 {
        b[0] = a[0];
    }
    let way = (b[0] - a[0] + 0.5).rem_euclid(1.0) - 0.5;
    let to = |i: usize| a[i] + (b[i] - a[i]) * at;
    let (s, v) = (to(1), to(2));
    hue(a[0] + way * at).map(|c| v * (1.0 - s + s * c))
}

fn dim(c: Mix, level: f64) -> Mix {
    c.map(|v| v * level)
}

/// A place between the first colour (0) and the last (1).
fn between(colors: &[Mix], at: f64) -> Mix {
    let at = at.clamp(0.0, 1.0) * (colors.len() - 1) as f64;
    let i = (at as usize).min(colors.len().saturating_sub(2));
    blend(colors[i], colors[(i + 1).min(colors.len() - 1)], at - i as f64)
}

/// The same in a circle, so the last colour runs back into the first.
fn around(colors: &[Mix], turn: f64) -> Mix {
    let at = turn.rem_euclid(1.0) * colors.len() as f64;
    let i = at as usize % colors.len();
    blend(colors[i], colors[(i + 1) % colors.len()], at.fract())
}

/// Always the same number from 0 to 1 for the same input.
fn chance(a: i64, b: i64) -> f64 {
    let mut z = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

pub fn render(l: &Light, lights: usize, secs: f64, pc: Pc) -> Vec<Rgb> {
    let colors: Vec<Mix> = std::iter::once(&l.color).chain(&l.more).filter_map(|c| rgb(c)).map(|c| c.map(|v| f64::from(v) / 255.0)).collect();
    let colors = if colors.is_empty() { vec![[1.0; 3]] } else { colors };
    let one = colors.len() == 1;
    let pick = |n: f64| colors[(n as i64).rem_euclid(colors.len() as i64) as usize];
    let turn = secs * 0.06 * f64::from(l.speed).powf(1.2);
    let (part, whole) = (turn.fract(), turn.floor());
    let length = usize::from(l.length.max(1));
    let warm: [Mix; 4] = [[0.0, 0.35, 1.0], [0.0, 1.0, 0.35], [1.0, 0.75, 0.0], [1.0, 0.0, 0.0]];
    let wave = |turn: f64| 0.5 + 0.5 * (turn * TAU).cos();

    let show = |i: usize| -> Mix {
        let i = if l.reverse { length - 1 - i % length } else { i % length };
        let x = i as f64 / length as f64;
        match l.effect {
            Effect::Off => [0.0; 3],
            Effect::Steady => if one { colors[0] } else { around(&colors, x) },
            Effect::Breathing => dim(pick((turn + 0.5).floor()), 0.03 + 0.97 * wave(turn).powi(2)),
            Effect::Flashing => dim(pick(whole), f64::from(part < 0.3)),
            Effect::DoubleFlash => dim(pick(whole), f64::from(part < 0.12 || (0.24..0.36).contains(&part))),
            Effect::Heartbeat => {
                let second = if part > 0.22 { 0.7 * ((0.22 - part) * 9.0).exp() } else { 0.0 };
                dim(pick(whole), (0.05 + (-part * 9.0).exp().max(second)).min(1.0))
            }
            Effect::Cycle => if one { hue(turn * 0.4) } else { around(&colors, turn * 0.4) },
            Effect::Random => if one { hue(chance((turn * 2.0) as i64, 7)) } else { pick(chance((turn * 2.0) as i64, 7) * 997.0) },
            Effect::Spin => {
                // One colour alone shares the circle with darkness.
                let parts = if one { vec![colors[0], [0.0; 3]] } else { colors.clone() };
                let n = parts.len() as f64;
                let at = (x - turn).rem_euclid(1.0) * n;
                // The edge is one light wide, so it glides from light to light instead of jumping.
                let edge = (n / length as f64).min(1.0);
                let (now, next) = (at as usize % parts.len(), (at as usize + 1) % parts.len());
                blend(parts[now], parts[next], ((at.fract() - 1.0 + edge) / edge).max(0.0))
            }
            Effect::Rainbow => hue(x - turn),
            Effect::Flow => if one { dim(colors[0], 0.08 + 0.92 * wave(x - turn).powi(2)) } else { around(&colors, x - turn) },
            Effect::Waves => {
                let height = 0.5 + 0.27 * ((x + turn * 0.5) * TAU).sin() + 0.23 * ((x * 2.0 - turn * 0.35 + 0.3) * TAU).sin();
                if one { dim(colors[0], 0.06 + 0.94 * height.powi(2)) } else { between(&colors, height) }
            }
            Effect::Comet => {
                let behind = (turn - x).rem_euclid(1.0) / 0.6;
                dim(between(&colors, behind), (1.0 - behind).max(0.0).powi(2))
            }
            Effect::Chase => {
                let at = i as i64 - (turn * 8.0) as i64;
                if at.rem_euclid(4) == 0 { pick(at.div_euclid(4) as f64) } else { [0.0; 3] }
            }
            Effect::Wipe => {
                // One colour alone takes turns with darkness.
                let nth = if x <= part { whole } else { whole - 1.0 };
                if one { dim(colors[0], f64::from(nth.rem_euclid(2.0) == 0.0)) } else { pick(nth) }
            }
            Effect::Twinkle => {
                let own = chance(i as i64, 1);
                let phase = turn * (0.6 + 0.9 * own) + own * 10.0;
                dim(pick((phase + 0.5).floor() + i as f64), 0.02 + 0.98 * wave(phase).powi(4))
            }
            Effect::Fire => {
                let time = turn * 5.0 + chance(i as i64, 3);
                let (a, b) = (chance(i as i64, time as i64), chance(i as i64, time as i64 + 1));
                let height = 0.25 + 0.75 * (a + (b - a) * time.fract());
                let flames: [Mix; 3] = [[1.0, 0.04, 0.0], [1.0, 0.22, 0.0], [1.0, 0.55, 0.05]];
                dim(if one { between(&flames, height) } else { between(&colors, height) }, height)
            }
            Effect::Temperature => pc.heat.map_or([0.25; 3], |h| between(&warm, (h - 35.0) / 55.0)),
            Effect::Load if lights == 1 => between(&warm[1..], pc.load),
            Effect::Load => if x < pc.load.max(0.01) { between(&warm[1..], x) } else { [0.0, 0.015, 0.03] },
        }
    };
    let bright = f64::from(l.brightness) / 100.0 * 255.0;
    (0..lights).map(|i| show(i).map(|v| (v * bright).round().clamp(0.0, 255.0) as u8)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Effect; 19] = [
        Effect::Off, Effect::Steady, Effect::Breathing, Effect::Flashing, Effect::DoubleFlash, Effect::Heartbeat, Effect::Cycle, Effect::Random, Effect::Spin, Effect::Rainbow,
        Effect::Flow, Effect::Waves, Effect::Comet, Effect::Chase, Effect::Wipe, Effect::Twinkle, Effect::Fire, Effect::Temperature, Effect::Load,
    ];
    fn light(effect: Effect, more: &[&str]) -> Light {
        Light { effect, color: "#ff0000".into(), more: more.iter().map(|c| c.to_string()).collect(), ..Default::default() }
    }
    const PC: Pc = Pc { heat: Some(60.0), load: 0.5 };

    #[test]
    fn every_effect_draws_every_light_and_moves_only_when_it_says_so() {
        for e in ALL {
            for more in [&[][..], &["#00ff00", "#0000ff"]] {
                let l = Light { speed: 10, ..light(e, more) };
                let frames: Vec<_> = (0..200).map(|k| render(&l, 32, k as f64 * 0.05, PC)).collect();
                assert!(frames.iter().all(|f| f.len() == 32));
                let follows_pc = matches!(e, Effect::Temperature | Effect::Load);
                assert_eq!(frames.iter().any(|f| f != &frames[0]), l.moves() && !follows_pc, "{e:?}");
                assert_eq!(frames[0].iter().any(|c| c != &[0; 3]), e != Effect::Off, "{e:?} starts visible");
                // Days later, with one light, and backwards it must still draw.
                render(&Light { reverse: true, length: 2, ..l.clone() }, 1, 1e6, Pc::default());
            }
        }
    }

    #[test]
    fn colours_and_brightness_come_out_exact() {
        assert_eq!(render(&light(Effect::Steady, &[]), 2, 9.0, PC), [[255, 0, 0]; 2]);
        assert_eq!(render(&Light { brightness: 50, ..light(Effect::Steady, &[]) }, 1, 0.0, PC), [[128, 0, 0]]);
        let two = Light { length: 4, ..light(Effect::Steady, &["#0000ff"]) };
        assert_eq!(render(&two, 5, 0.0, PC), [[255, 0, 0], [255, 0, 255], [0, 0, 255], [255, 0, 255], [255, 0, 0]]);
        let mix = |a, b| blend(a, b, 0.5).map(|v| (v * 100.0).round());
        assert_eq!(mix([1.0; 3], [1.0, 0.0, 0.0]), [100.0, 50.0, 50.0]);
        assert_eq!(mix([0.0; 3], [0.0, 0.0, 1.0])[2], 50.0);
        assert_eq!(mix([1.0; 3], [0.0; 3]), [50.0; 3]);
        assert_eq!([0.0, 1.0 / 3.0, 2.0 / 3.0].map(|t| hue(t).map(|v| (v * 255.0).round() as u8)), [[255, 0, 0], [0, 255, 0], [0, 0, 255]]);
    }

    #[test]
    fn spin_shows_both_colours_all_the_time_and_goes_round() {
        let l = Light { speed: 10, ..light(Effect::Spin, &["#0000ff"]) };
        let start = render(&l, 16, 0.0, PC);
        assert_eq!((start[0], start[8]), ([255, 0, 0], [0, 0, 255]));
        let frames: Vec<_> = (0..100).map(|k| render(&l, 16, k as f64 * 0.04, PC)).collect();
        assert!(frames.iter().all(|f| [[255, 0, 0], [0, 0, 255]].iter().all(|c| f.iter().filter(|x| x == &c).count() >= 6)));
        assert!(frames.iter().any(|f| f[0] == [0, 0, 255]), "the first light gets the other colour");
        let alone = render(&light(Effect::Spin, &[]), 16, 0.0, PC);
        assert_eq!((alone[0], alone[8]), ([255, 0, 0], [0; 3]));
    }

    #[test]
    fn the_pc_effects_follow_the_pc() {
        let t = |heat| render(&light(Effect::Temperature, &[]), 1, 0.0, Pc { heat, load: 0.0 })[0];
        assert_eq!((t(Some(20.0)), t(Some(95.0)), t(None)), ([0, 89, 255], [255, 0, 0], [64; 3]));
        let lit = |load| render(&light(Effect::Load, &[]), 16, 0.0, Pc { heat: None, load }).iter().filter(|c| c[0].max(c[1]) > 20).count();
        assert_eq!((lit(0.0), lit(0.5), lit(1.0)), (1, 8, 16));
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(Light::default().validate().is_ok());
        for bad in [
            Light { color: "red".into(), ..Default::default() },
            Light { more: vec!["#+12345".into()], ..Default::default() },
            Light { more: vec!["#000000".into(); 6], ..Default::default() },
            Light { brightness: 101, ..Default::default() },
            Light { speed: 0, ..Default::default() },
            Light { length: 1, ..Default::default() },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
    }
}
