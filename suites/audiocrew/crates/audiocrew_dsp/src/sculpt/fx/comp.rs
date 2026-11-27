//! Compressor: threshold, ratio, attack, hold, release (optionally adaptive) and make-up, with
//! a detector that can listen to a frequency range or the side chain.

use crate::sculpt::env::Follower;
use crate::sculpt::util::{coef, db_to_gain, gain_to_db};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompSet {
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub hold_ms: f32,
    pub release_ms: f32,
    pub adaptive: bool,
    pub makeup_db: f32,
    pub auto_makeup: bool,
}

impl Default for CompSet {
    fn default() -> Self {
        Self { threshold_db: -18.0, ratio: 2.0, attack_ms: 10.0, hold_ms: 0.0, release_ms: 150.0, adaptive: false, makeup_db: 0.0, auto_makeup: true }
    }
}

/// The make-up gain Auto adds (dB).
pub fn auto_makeup_db(s: &CompSet) -> f32 {
    ((-s.threshold_db).max(0.0) * (1.0 - 1.0 / s.ratio.max(1.0)) * 0.5).min(24.0)
}

const KNEE_DB: f32 = 3.0;

#[inline]
pub fn gain_reduction_db(level_db: f32, s: &CompSet) -> f32 {
    let slope = 1.0 - 1.0 / s.ratio.max(1.0);
    let over = level_db - s.threshold_db;
    if over <= -KNEE_DB {
        0.0
    } else if over >= KNEE_DB {
        over * slope
    } else {
        let t = over + KNEE_DB;
        slope * t * t / (4.0 * KNEE_DB)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CompBand {
    det: Follower,
    gr: f32,
    /// The latest gain reduction (dB, positive), for the meter.
    pub shown_gr: f32,
}

impl CompBand {
    pub fn reset(&mut self) {
        self.det.reset();
        self.gr = 0.0;
    }

    /// `det` is the detector's input (the band itself, filtered, or the side chain).
    #[inline]
    pub fn process(&mut self, x: [f32; 2], det: f32, s: &CompSet, sr: f32) -> [f32; 2] {
        // The follower's attack is quick; the GR smoothing below gives the musical times
        let env = self.det.process_times(det, 0.05, s.hold_ms, s.release_ms * 0.25, s.adaptive, sr);
        let target = gain_reduction_db(gain_to_db(env), s);
        let c = if target > self.gr { coef(s.attack_ms.max(0.01) * 0.001, sr) } else { coef(s.release_ms.max(1.0) * 0.001, sr) };
        self.gr += (target - self.gr) * c;
        self.shown_gr = self.shown_gr.max(self.gr);
        let makeup = s.makeup_db + if s.auto_makeup { auto_makeup_db(s) } else { 0.0 };
        let g = db_to_gain(makeup - self.gr);
        [x[0] * g, x[1] * g]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_holds_above_threshold() {
        let s = CompSet { threshold_db: -20.0, ratio: 4.0, ..CompSet::default() };
        assert!((gain_reduction_db(0.0, &s) - 15.0).abs() < 1e-4);
        assert_eq!(gain_reduction_db(-40.0, &s), 0.0);
    }

    #[test]
    fn compresses_a_loud_tone() {
        let sr = 48000.0;
        let s = CompSet { threshold_db: -20.0, ratio: 4.0, auto_makeup: false, ..CompSet::default() };
        let mut c = CompBand::default();
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let x = 0.9 * (std::f32::consts::TAU * 200.0 * i as f32 / sr).sin();
            let y = c.process([x, x], x, &s, sr);
            if i > 40000 {
                peak = peak.max(y[0].abs());
            }
        }
        assert!(peak < 0.3, "{peak}");
    }
}
