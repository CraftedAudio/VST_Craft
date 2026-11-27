//! The master bus compressor of a large-format console of the late 1980s (G series): a
//! stereo VCA compressor with stepped attack, release and ratio, and an automatic release.
//!
//! Both channels share one detector. Gain reduction is smoothed in decibels, as a VCA
//! control voltage is, which keeps the action smooth and program-friendly ("glue"). The knee
//! is soft at 2:1 and firmer at higher ratios. Auto release combines a fast element, which
//! recovers quickly after short peaks, with a slow one that charges up under sustained
//! compression and lets go gradually.
//!
//! Levels are console levels: 0 dBu is -18 dBFS, and the threshold is set in dB around it.

use crate::coef;

/// Attack times (ms).
pub const ATTACKS_MS: [f32; 6] = [0.1, 0.3, 1.0, 3.0, 10.0, 30.0];
/// Fixed release times (s); the fifth position is Auto.
pub const RELEASES_S: [f32; 4] = [0.1, 0.3, 0.6, 1.2];
pub const RATIOS: [f32; 3] = [2.0, 4.0, 10.0];

/// dBu to dBFS (the console is aligned so that -18 dBFS = 0 dBu).
const DBU_TO_DBFS: f32 = -18.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusSettings {
    /// -15 .. +15 dB (relative to 0 dBu).
    pub threshold: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    /// None = Auto.
    pub release_s: Option<f32>,
    /// -5 .. +15 dB.
    pub makeup: f32,
}

impl Default for BusSettings {
    fn default() -> Self {
        Self { threshold: 0.0, ratio: 4.0, attack_ms: 10.0, release_s: None, makeup: 0.0 }
    }
}

/// The knee width for a ratio: soft at 2:1, firmer at 10:1.
pub fn knee(ratio: f32) -> f32 {
    16.0 / ratio.max(1.0) + 2.0
}

/// Static gain reduction (dB, positive) for a level `over` dB past the threshold.
pub fn curve(over: f32, ratio: f32) -> f32 {
    crate::soft_knee(over, ratio, knee(ratio))
}

/// The compressor (stereo linked; feed it the side chain's peak).
pub struct BusComp {
    sr: f32,
    pub settings: BusSettings,
    level: f32,
    gr: f32,
    /// The auto release's slow element.
    slow: f32,
}

impl BusComp {
    pub fn new(sample_rate: f32) -> Self {
        Self { sr: sample_rate, settings: BusSettings::default(), level: 0.0, gr: 0.0, slow: 0.0 }
    }

    pub fn reset(&mut self) {
        self.level = 0.0;
        self.gr = 0.0;
        self.slow = 0.0;
    }

    pub fn gain_reduction(&self) -> f32 {
        self.gr
    }

    /// Feeds the side chain's peak (linear, both channels) and returns the gain reduction in
    /// dB (positive). The gain to apply is `makeup - reduction`.
    #[inline]
    pub fn process(&mut self, peak: f32) -> f32 {
        let s = self.settings;
        let sr = self.sr;
        // A fast peak-hold detector (it follows the fastest attack; the timing is set below)
        let c = if peak > self.level { 1.0 } else { coef(4.0, sr) };
        self.level += (peak - self.level) * c;
        let level_dbu = 20.0 * (self.level + 1e-9).log10() - DBU_TO_DBFS;
        let target = curve(level_dbu - s.threshold, s.ratio);

        if target > self.gr {
            self.gr += (target - self.gr) * coef(s.attack_ms, sr);
        } else {
            match s.release_s {
                Some(r) => self.gr += (target - self.gr) * coef(r * 1000.0, sr),
                None => {
                    // Auto: the fast element lets go in about 0.1 s, but no further than the
                    // slow element, which charges under sustained compression and releases
                    // over about 1.5 s
                    let fast = self.gr + (target - self.gr) * coef(100.0, sr);
                    self.gr = fast.max(self.slow.min(self.gr));
                }
            }
        }
        if s.release_s.is_none() {
            let c = if self.gr > self.slow { coef(400.0, sr) } else { coef(1500.0, sr) };
            self.slow += (0.85 * self.gr - self.slow) * c;
        } else {
            self.slow = 0.0;
        }
        self.gr
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    /// A 0 dBu sine's peak, in dBFS terms (0 dBu = -18 dBFS RMS).
    fn dbu_peak(dbu: f32) -> f32 {
        10f32.powf((dbu + DBU_TO_DBFS) / 20.0) * std::f32::consts::SQRT_2
    }

    fn settle(c: &mut BusComp, dbu: f32, seconds: f32) -> f32 {
        let a = dbu_peak(dbu);
        let mut g = 0.0;
        for i in 0..(seconds * SR) as usize {
            g = c.process((a * (std::f32::consts::TAU * 200.0 * i as f32 / SR).sin()).abs());
        }
        g
    }

    #[test]
    fn ratios_set_the_slope() {
        // 15 dB over the threshold, well past the knee
        for (ratio, want) in [(2.0, 15.0 * 0.5), (4.0, 15.0 * 0.75), (10.0, 15.0 * 0.9)] {
            let mut c = BusComp::new(SR);
            c.settings = BusSettings { ratio, threshold: -10.0, attack_ms: 1.0, release_s: Some(0.1), ..BusSettings::default() };
            // The peak detector sees the sine's peak: 3 dB over its RMS level
            let gr = settle(&mut c, 5.0 - 3.0, 1.0);
            assert!((gr - want).abs() < 1.0, "{ratio}: {gr} vs {want}");
        }
    }

    #[test]
    fn below_the_knee_nothing_happens() {
        let mut c = BusComp::new(SR);
        c.settings = BusSettings { threshold: 10.0, ..BusSettings::default() };
        assert!(settle(&mut c, -10.0, 1.0) < 0.01);
    }

    #[test]
    fn attack_times_order_the_response() {
        let after = |attack_ms: f32| {
            let mut c = BusComp::new(SR);
            c.settings = BusSettings { attack_ms, threshold: -10.0, ratio: 10.0, release_s: Some(1.2), ..BusSettings::default() };
            settle(&mut c, 10.0, 0.005)
        };
        assert!(after(0.1) > after(3.0) && after(3.0) > after(30.0));
    }

    #[test]
    fn auto_release_depends_on_the_program() {
        // Recovery one fifth of a second after a burst: quick after a short peak, slow after a
        // long passage
        let recovered = |burst_s: f32| {
            let mut c = BusComp::new(SR);
            c.settings = BusSettings { threshold: -10.0, ratio: 4.0, attack_ms: 1.0, release_s: None, ..BusSettings::default() };
            let start = settle(&mut c, 10.0, burst_s);
            let after = settle(&mut c, -40.0, 0.2);
            after / start
        };
        let short = recovered(0.03);
        let long = recovered(3.0);
        assert!(short < 0.25, "short {short}");
        assert!(long > 0.4, "long {long}");
    }
}
