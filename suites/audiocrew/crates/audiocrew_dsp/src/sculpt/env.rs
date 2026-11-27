//! Envelope followers: peak detection with a gate, attack, hold and release (optionally
//! adaptive), and a detection filter.

use super::patch::{Env, THRESHOLD_OFF};
use super::util::{coef, db_to_gain, Svf};

/// The detection filter: high-pass and low-pass around a frequency range.
#[derive(Debug, Clone, Copy, Default)]
pub struct DetectFilter {
    hp: Svf,
    lp: Svf,
    lo: f32,
    hi: f32,
    on: bool,
}

impl DetectFilter {
    /// Sets the range; below 21 Hz and above 19.9 kHz the ends are open.
    pub fn set(&mut self, lo: f32, hi: f32, sr: f32) {
        if lo != self.lo || hi != self.hi {
            self.lo = lo;
            self.hi = hi;
            self.hp.set(lo.max(10.0), 0.707, sr);
            self.lp.set(hi.min(sr * 0.45), 0.707, sr);
        }
        self.on = true;
    }

    pub fn off(&mut self) {
        self.on = false;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if !self.on {
            return x;
        }
        let mut y = x;
        if self.lo > 21.0 {
            y = self.hp.highpass(y);
        }
        if self.hi < 19900.0 {
            y = self.lp.lowpass(y);
        }
        y
    }

    pub fn reset(&mut self) {
        self.hp.reset();
        self.lp.reset();
    }
}

/// A peak envelope follower.
#[derive(Debug, Clone, Copy, Default)]
pub struct Follower {
    env: f32,
    slow: f32,
    hold: u32,
    /// Cached coefficients and the settings they were made for.
    key: [f32; 4],
    att: f32,
    rel: f32,
    rel_fast: f32,
    slow_att: f32,
    hold_n: u32,
    thr: f32,
}

impl Follower {
    pub fn reset(&mut self) {
        self.env = 0.0;
        self.slow = 0.0;
        self.hold = 0;
    }

    pub fn value(&self) -> f32 {
        self.env.max(self.slow)
    }

    fn update(&mut self, attack_ms: f32, hold_ms: f32, release_ms: f32, threshold_db: f32, sr: f32) {
        let key = [attack_ms, hold_ms, release_ms, threshold_db];
        if key != self.key {
            self.key = key;
            self.att = coef(attack_ms.max(0.01) * 0.001, sr);
            self.rel = coef(release_ms.max(1.0) * 0.001, sr);
            self.rel_fast = coef(release_ms.max(1.0) * 0.001 / 6.0, sr);
            self.slow_att = coef(0.04, sr);
            self.hold_n = (hold_ms.max(0.0) * 0.001 * sr) as u32;
            self.thr = if threshold_db <= THRESHOLD_OFF { 0.0 } else { db_to_gain(threshold_db) };
        }
    }

    /// Follows the detection signal `x` (already filtered). Returns the envelope (1 = 0 dBFS).
    #[inline]
    pub fn process(&mut self, x: f32, e: &Env, sr: f32) -> f32 {
        self.update(e.attack_ms, e.hold_ms, e.release_ms, e.threshold_db, sr);
        self.run(x.abs(), e.adaptive)
    }

    /// The same, with explicit times (the compressor's detector).
    #[inline]
    pub fn process_times(&mut self, x: f32, attack_ms: f32, hold_ms: f32, release_ms: f32, adaptive: bool, sr: f32) -> f32 {
        self.update(attack_ms, hold_ms, release_ms, THRESHOLD_OFF, sr);
        self.run(x.abs(), adaptive)
    }

    #[inline]
    fn run(&mut self, peak: f32, adaptive: bool) -> f32 {
        let peak = if peak < self.thr { 0.0 } else { peak };
        if peak > self.env {
            self.env += (peak - self.env) * self.att;
            self.hold = self.hold_n;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            let r = if adaptive { self.rel_fast } else { self.rel };
            self.env += (peak - self.env) * r;
        }
        if adaptive {
            // A slow companion that only sustained signals charge: transients release fast
            if peak > self.slow {
                self.slow += (peak.min(self.env) - self.slow) * self.slow_att;
            } else if self.hold == 0 {
                self.slow += (peak - self.slow) * self.rel;
            }
            self.env.max(self.slow)
        } else {
            self.slow = 0.0;
            self.env
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_and_releases() {
        let e = Env { attack_ms: 1.0, release_ms: 50.0, ..Env::default() };
        let mut f = Follower::default();
        let sr = 48000.0;
        let mut v = 0.0;
        for _ in 0..4800 {
            v = f.process(0.8, &e, sr);
        }
        assert!((v - 0.8).abs() < 0.01);
        for _ in 0..(0.05 * sr) as usize {
            v = f.process(0.0, &e, sr);
        }
        assert!(v < 0.8 * 0.4 && v > 0.8 * 0.3, "{v}");
    }

    #[test]
    fn gate_ignores_quiet_input() {
        let e = Env { threshold_db: -20.0, ..Env::default() };
        let mut f = Follower::default();
        for _ in 0..4800 {
            f.process(0.05, &e, 48000.0);
        }
        assert_eq!(f.value(), 0.0);
    }

    #[test]
    fn adaptive_releases_transients_faster() {
        let sr = 48000.0;
        let run = |adaptive: bool| {
            let e = Env { attack_ms: 0.1, release_ms: 300.0, adaptive, ..Env::default() };
            let mut f = Follower::default();
            for _ in 0..48 {
                f.process(1.0, &e, sr);
            }
            let mut v = 0.0;
            for _ in 0..4800 {
                v = f.process(0.0, &e, sr);
            }
            v
        };
        assert!(run(true) < run(false) * 0.5);
    }
}
