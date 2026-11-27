//! Transient detection for the Audio trigger mode.
//!
//! - Drums: one wide band, a fast envelope against a slow one. Tight, for percussive material.
//! - General: three bands, the rise of each summed (a cheap spectral flux).
//! - Complex: five bands and a lower bar, for full mixes.
//!
//! Detail lowers the bar and shortens the time before the next transient can count.

use super::env::DetectFilter;
use super::patch::TriggerSetup;
use super::util::{coef, db_to_gain, Svf};

const MAX_BANDS: usize = 5;

#[derive(Debug, Clone, Copy, Default)]
pub struct TransientDetector {
    filter: DetectFilter,
    bands: [Svf; MAX_BANDS],
    fast: [f32; MAX_BANDS],
    slow: [f32; MAX_BANDS],
    level: f32,
    wait: u32,
    armed: bool,
    algorithm: u8,
    sr: f32,
    c_fast_a: f32,
    c_fast_r: f32,
    c_slow_a: f32,
    c_slow_r: f32,
    c_level: f32,
}

const CENTERS: [[f32; MAX_BANDS]; 3] = [[0.0; MAX_BANDS], [120.0, 900.0, 6000.0, 0.0, 0.0], [80.0, 300.0, 1200.0, 4000.0, 10000.0]];

impl TransientDetector {
    pub fn new(sr: f32) -> Self {
        let mut d = Self { sr, ..Self::default() };
        d.c_fast_a = coef(0.0005, sr);
        d.c_fast_r = coef(0.012, sr);
        d.c_slow_a = coef(0.02, sr);
        d.c_slow_r = coef(0.12, sr);
        d.c_level = coef(0.005, sr);
        d.algorithm = 255;
        d.armed = true;
        d
    }

    pub fn reset(&mut self) {
        self.fast = [0.0; MAX_BANDS];
        self.slow = [0.0; MAX_BANDS];
        self.level = 0.0;
        self.wait = 0;
        self.armed = true;
        self.filter.reset();
    }

    /// The detector's own lag behind a transient (samples).
    pub fn lag(&self) -> usize {
        (0.0015 * self.sr) as usize
    }

    /// Feeds one (mono) sample. Returns true on a transient.
    #[inline]
    pub fn process(&mut self, x: f32, s: &TriggerSetup) -> bool {
        let sr = self.sr;
        if s.algorithm != self.algorithm {
            self.algorithm = s.algorithm.min(2);
            for (i, b) in self.bands.iter_mut().enumerate() {
                let c = CENTERS[self.algorithm as usize][i];
                if c > 0.0 {
                    b.set(c, 0.9, sr);
                }
            }
        }
        self.filter.set(s.lo_hz, s.hi_hz, sr);
        let x = self.filter.process(x);
        self.level += (x.abs() - self.level) * self.c_level;
        if self.wait > 0 {
            self.wait -= 1;
        }
        let n = match self.algorithm {
            0 => 1,
            1 => 3,
            _ => 5,
        };
        let mut rise = 0.0;
        for i in 0..n {
            let v = if self.algorithm == 0 { x.abs() } else { self.bands[i].process(x).bp.abs() };
            let fast = &mut self.fast[i];
            *fast += (v - *fast) * if v > *fast { self.c_fast_a } else { self.c_fast_r };
            let slow = &mut self.slow[i];
            *slow += (v - *slow) * if v > *slow { self.c_slow_a } else { self.c_slow_r };
            rise += ((self.fast[i] + 1e-5) / (self.slow[i] + 1e-5)).ln().max(0.0);
        }
        let detail = s.detail.clamp(0.0, 1.0);
        let bar = match self.algorithm {
            0 => 1.2 - 0.7 * detail,
            1 => 2.2 - 1.4 * detail,
            _ => 2.8 - 2.0 * detail,
        };
        let refractory = match self.algorithm {
            0 => 0.06 - 0.035 * detail,
            1 => 0.05 - 0.03 * detail,
            _ => 0.04 - 0.025 * detail,
        };
        // Re-arm only once the rise has fallen back (one trigger per onset)
        if rise < 0.5 * bar {
            self.armed = true;
        }
        if self.armed && self.wait == 0 && rise > bar && self.fast.iter().take(n).copied().fold(0.0, f32::max) > db_to_gain(s.threshold_db) * 0.5 {
            self.wait = (refractory * sr) as u32;
            self.armed = false;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sculpt::util::Rng;

    #[test]
    fn finds_drum_hits() {
        let sr = 48000.0;
        for algorithm in 0..3 {
            let mut d = TransientDetector::new(sr);
            let s = TriggerSetup { algorithm, ..TriggerSetup::default() };
            let mut rng = Rng::new(3);
            let mut hits = Vec::new();
            for i in 0..(2.0 * sr) as usize {
                let t = (i % 12000) as f32 / sr;
                let x = 0.6 * rng.bipolar() * (-t * 40.0).exp() + 0.5 * (std::f32::consts::TAU * 70.0 * t).sin() * (-t * 15.0).exp();
                if d.process(x, &s) {
                    hits.push(i);
                }
            }
            assert_eq!(hits.len(), 8, "algorithm {algorithm}: {hits:?}");
            for (k, h) in hits.iter().enumerate() {
                assert!(h - k * 12000 < 600, "algorithm {algorithm}: {hits:?}");
            }
        }
    }
}
