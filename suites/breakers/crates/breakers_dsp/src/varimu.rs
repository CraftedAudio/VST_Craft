//! A variable-mu tube limiter of the 1950s.
//!
//! The gain is reduced by the tubes themselves, which gives an extremely soft knee: the
//! ratio starts near 1:1 and rises steadily the further the signal goes past the threshold.
//! The time constant switch sets fixed attack and release pairs; positions 5 and 6 release
//! automatically, quickly after single peaks and much more slowly after repeated peaks or
//! sustained loud passages.

use crate::coef;

/// (attack ms, release s) for positions 1-4; 5 and 6 are automatic.
const FIXED: [(f32, f32); 4] = [(0.2, 0.3), (0.2, 0.8), (0.4, 2.0), (0.4, 5.0)];

/// Attack and release behavior for a time constant position (1..6).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeConstant {
    pub attack_ms: f32,
    /// Release after a single peak.
    pub release_s: f32,
    /// Release after repeated peaks (automatic positions).
    pub multi_s: Option<f32>,
    /// Release after sustained high levels (position 6).
    pub sustained_s: Option<f32>,
}

pub fn time_constant(position: u8) -> TimeConstant {
    match position.clamp(1, 6) {
        p @ 1..=4 => {
            let (a, r) = FIXED[p as usize - 1];
            TimeConstant { attack_ms: a, release_s: r, multi_s: None, sustained_s: None }
        }
        5 => TimeConstant { attack_ms: 0.4, release_s: 2.0, multi_s: Some(10.0), sustained_s: None },
        _ => TimeConstant { attack_ms: 0.2, release_s: 0.8, multi_s: Some(10.0), sustained_s: Some(25.0) },
    }
}

/// Static gain reduction (dB, positive) `over` dB relative to the threshold: a very soft
/// knee whose ratio keeps rising with level.
pub fn curve(over: f32) -> f32 {
    // Smoothly rounded "over" (soft onset below the threshold)
    let o = 6.0 * (1.0 + (over / 6.0).exp()).ln();
    (o * o / (o + 12.0) - 1.4).max(0.0)
}

/// One gain-reduction channel.
pub struct VariMu {
    sr: f32,
    tc: TimeConstant,
    level: f32,
    single: f32,
    multi: f32,
    sustained: f32,
}

impl VariMu {
    pub fn new(sample_rate: f32) -> Self {
        Self { sr: sample_rate, tc: time_constant(1), level: 0.0, single: 0.0, multi: 0.0, sustained: 0.0 }
    }

    pub fn reset(&mut self) {
        self.level = 0.0;
        self.single = 0.0;
        self.multi = 0.0;
        self.sustained = 0.0;
    }

    pub fn set_time_constant(&mut self, position: u8) {
        self.tc = time_constant(position);
    }

    pub fn gain_reduction(&self) -> f32 {
        self.single.max(self.multi).max(self.sustained)
    }

    /// Feeds the detector's peak level (linear) with the threshold in dBFS; returns the gain
    /// reduction in dB (positive).
    #[inline]
    pub fn process(&mut self, peak: f32, threshold: f32) -> f32 {
        let sr = self.sr;
        let c = if peak > self.level { coef(0.05, sr) } else { coef(5.0, sr) };
        self.level += (peak - self.level) * c;
        let target = curve(20.0 * (self.level + 1e-9).log10() - threshold);
        let tc = self.tc;
        let release = |g: &mut f32, t: f32, s: f32| *g += (t - *g) * coef(s * 1000.0, sr);
        if target > self.single {
            self.single += (target - self.single) * coef(tc.attack_ms, sr);
        } else {
            release(&mut self.single, target, tc.release_s);
        }
        // Automatic release: repeated peaks charge a slower element...
        if let Some(multi_s) = tc.multi_s {
            let t = 0.7 * target;
            if t > self.multi {
                self.multi += (t - self.multi) * coef(400.0, sr);
            } else {
                release(&mut self.multi, t, multi_s);
            }
        } else {
            self.multi = 0.0;
        }
        // ...and sustained level an even slower one
        if let Some(sus_s) = tc.sustained_s {
            let t = 0.5 * target;
            if t > self.sustained {
                self.sustained += (t - self.sustained) * coef(3000.0, sr);
            } else {
                release(&mut self.sustained, t, sus_s);
            }
        } else {
            self.sustained = 0.0;
        }
        self.gain_reduction()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn the_knee_is_soft_and_the_ratio_rises() {
        assert!(curve(-12.0) < 0.1);
        let slope = |o: f32| curve(o + 1.0) - curve(o);
        assert!(slope(3.0) < slope(12.0) && slope(12.0) < slope(30.0));
        assert!(slope(3.0) < 0.5);
    }

    #[test]
    fn release_follows_the_time_constant() {
        let recover = |pos: u8, burst_s: f32| {
            let mut v = VariMu::new(SR);
            v.set_time_constant(pos);
            for _ in 0..(burst_s * SR) as usize {
                v.process(0.5, -30.0);
            }
            let g0 = v.gain_reduction();
            for _ in 0..(1.0 * SR) as usize {
                v.process(0.0, -30.0);
            }
            v.gain_reduction() / g0
        };
        // Position 1 lets go within a second; position 4 holds on
        assert!(recover(1, 1.0) < 0.1);
        assert!(recover(4, 1.0) > 0.7);
        // Automatic: a single short peak recovers faster than a long passage
        assert!(recover(5, 0.05) < recover(5, 3.0));
    }
}
