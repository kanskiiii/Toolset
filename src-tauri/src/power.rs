//! Pure power and energy arithmetic. No sensor access here.
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Measured,
    Estimated,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reading {
    pub value: Option<f64>,
    pub source: Source,
    pub reason: Option<String>,
}

impl Reading {
    /// A powered part never draws exactly 0 W: Windows returns 0 for meters the hardware lacks.
    pub fn sensor(value: Option<f64>, reason: &str) -> Self {
        match value {
            Some(v) if v.is_finite() && v > 0.0 => Self { value, source: Source::Measured, reason: None },
            _ => Self::unavailable(reason),
        }
    }

    pub fn estimated(value: f64) -> Self {
        Self { value: Some(value), source: Source::Estimated, reason: None }
    }

    pub fn unavailable(reason: &str) -> Self {
        Self { value: None, source: Source::Unavailable, reason: Some(reason.into()) }
    }
}

/// (measured parts + allowance for everything else) / power supply efficiency.
pub fn estimate_total(cpu: &Reading, gpu: &Reading, base_w: f64, efficiency: f64) -> Reading {
    match (cpu.value, gpu.value) {
        (Some(c), Some(g)) => Reading::estimated((c + g + base_w) / efficiency),
        (None, _) => Reading::unavailable("Needs CPU power, which is not being reported"),
        (_, None) => Reading::unavailable("Needs GPU power, which is not being reported"),
    }
}

/// Seconds a sample may stand for. After sleep or a stall the draw is unknown, so it counts as nothing.
pub fn covered_secs(elapsed: f64, interval: f64) -> f64 {
    if elapsed > (interval * 3.0).max(10.0) { 0.0 } else { elapsed }
}

pub fn energy_wh(watts: f64, secs: f64) -> f64 {
    watts * secs / 3600.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(v: f64) -> Reading {
        Reading::sensor(Some(v), "x")
    }

    #[test]
    fn total_adds_allowance_and_supply_losses() {
        let t = estimate_total(&w(16.0), &w(14.0), 35.0, 0.88);
        assert_eq!(t.source, Source::Estimated);
        assert!((t.value.unwrap() - 73.8636).abs() < 0.001);
    }

    #[test]
    fn total_is_unavailable_without_cpu_or_gpu() {
        let none = Reading::unavailable("gone");
        for t in [estimate_total(&none, &w(1.0), 35.0, 0.88), estimate_total(&w(1.0), &none, 35.0, 0.88)] {
            assert_eq!((t.value, t.source), (None, Source::Unavailable));
            assert!(t.reason.is_some());
        }
    }

    #[test]
    fn zero_nan_and_missing_sensors_are_unavailable() {
        for v in [Some(0.0), Some(f64::NAN), Some(-3.0), None] {
            let r = Reading::sensor(v, "not reported");
            assert_eq!((r.value, r.reason.as_deref()), (None, Some("not reported")));
        }
    }

    #[test]
    fn energy_ignores_sleep() {
        assert!((energy_wh(100.0, covered_secs(1.0, 1.0)) - 0.027778).abs() < 1e-5);
        assert_eq!(energy_wh(100.0, covered_secs(3600.0, 1.0)), 0.0);
        assert_eq!(covered_secs(12.0, 5.0), 12.0);
    }
}
