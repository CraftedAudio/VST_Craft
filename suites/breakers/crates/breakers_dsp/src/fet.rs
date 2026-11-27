//! A FET compressor/limiter in the style of the classic 1960s units.
//!
//! - Attack and release are set on 1 (slowest) to 7 (fastest) scales: attack from about 0.8 ms
//!   down to 20 microseconds, release from about 1.1 s to 50 ms. The release is program
//!   dependent: deeper gain reduction recovers more slowly
//! - The threshold rises with the ratio (4:1 starts at -18 dBFS, 20:1 at -12 dBFS), so the
//!   lower ratios can compress *more*
//! - All mode (every ratio button pressed) over-compresses: past the threshold the output
//!   actually falls, with extra distortion from the FET's shifted bias
//! - Two revisions: an earlier one with more harmonic color and noise and slightly slower
//!   timing, and the later low-noise one

use crate::{coef, gain_to_db, soft_knee};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ratio {
    R4,
    R8,
    R12,
    R20,
    All,
}

impl Ratio {
    /// (ratio, threshold dBFS, knee dB)
    pub fn curve(self) -> (f32, f32, f32) {
        match self {
            Ratio::R4 => (4.0, -18.0, 6.0),
            Ratio::R8 => (8.0, -15.5, 5.0),
            Ratio::R12 => (12.0, -13.8, 4.0),
            Ratio::R20 => (20.0, -12.0, 3.0),
            Ratio::All => (60.0, -14.0, 2.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revision {
    /// The earlier revision: more color and noise, a little slower.
    Early,
    /// The later low-noise revision.
    LowNoise,
}

impl Revision {
    /// (timing scale, even harmonic, odd drive, noise dBFS)
    pub fn character(self) -> (f32, f32, f32, f32) {
        match self {
            Revision::Early => (1.15, 0.035, 1.3, -88.0),
            Revision::LowNoise => (1.0, 0.02, 1.1, -96.0),
        }
    }
}

/// Attack time in ms for the 1 (slow) .. 7 (fast) scale.
pub fn attack_ms(setting: f32) -> f32 {
    let t = ((setting - 1.0) / 6.0).clamp(0.0, 1.0);
    0.8 * (0.02f32 / 0.8).powf(t)
}

/// Release time in ms for the 1 (slow) .. 7 (fast) scale.
pub fn release_ms(setting: f32) -> f32 {
    let t = ((setting - 1.0) / 6.0).clamp(0.0, 1.0);
    1100.0 * (50.0f32 / 1100.0).powf(t)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FetSettings {
    pub ratio: Ratio,
    /// 1..7
    pub attack: f32,
    /// 1..7
    pub release: f32,
    pub revision: Revision,
}

impl Default for FetSettings {
    fn default() -> Self {
        Self { ratio: Ratio::R4, attack: 3.0, release: 4.0, revision: Revision::LowNoise }
    }
}

pub struct Fet {
    sr: f32,
    settings: FetSettings,
    att: f32,
    gr: f32,
}

impl Fet {
    pub fn new(sample_rate: f32) -> Self {
        let mut f = Self { sr: sample_rate, settings: FetSettings::default(), att: 0.0, gr: 0.0 };
        f.set(&FetSettings::default());
        f
    }

    pub fn reset(&mut self) {
        self.gr = 0.0;
    }

    pub fn set(&mut self, s: &FetSettings) {
        let (scale, ..) = s.revision.character();
        self.att = coef(attack_ms(s.attack) * scale, self.sr);
        self.settings = *s;
    }

    pub fn gain_reduction(&self) -> f32 {
        self.gr
    }

    /// Static gain reduction (dB, positive) for a level in dBFS.
    pub fn static_curve(&self, level_db: f32) -> f32 {
        let (ratio, threshold, knee) = self.settings.ratio.curve();
        let over = level_db - threshold;
        let mut gr = soft_knee(over, ratio, knee);
        if self.settings.ratio == Ratio::All && over > 0.0 {
            // Over-compression: louder input gives quieter output
            gr += 0.3 * over;
        }
        gr.min(40.0)
    }

    /// Feeds the (linked) peak level of the compressor's input and returns the gain
    /// reduction in dB (positive).
    #[inline]
    pub fn process(&mut self, peak: f32) -> f32 {
        let target = self.static_curve(gain_to_db(peak));
        if target > self.gr {
            self.gr += (target - self.gr) * self.att;
        } else {
            // Program-dependent release: deep reduction lets go more slowly
            let (scale, ..) = self.settings.revision.character();
            let ms = release_ms(self.settings.release) * scale * (1.0 + self.gr / 20.0);
            self.gr += (target - self.gr) * coef(ms, self.sr);
        }
        self.gr
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales() {
        assert!((attack_ms(1.0) - 0.8).abs() < 1e-4);
        assert!((attack_ms(7.0) - 0.02).abs() < 1e-5);
        assert!((release_ms(1.0) - 1100.0).abs() < 1e-2);
        assert!((release_ms(7.0) - 50.0).abs() < 1e-3);
    }

    #[test]
    fn thresholds_rise_with_the_ratio() {
        let mut f = Fet::new(48_000.0);
        let gr_at = |f: &mut Fet, ratio| {
            f.set(&FetSettings { ratio, ..FetSettings::default() });
            f.static_curve(-10.0)
        };
        // At -10 dBFS, 4:1 (threshold -18) reduces more than 20:1 (threshold -12)
        assert!(gr_at(&mut f, Ratio::R4) > gr_at(&mut f, Ratio::R20));
        // All mode over-compresses: output falls as input rises
        f.set(&FetSettings { ratio: Ratio::All, ..FetSettings::default() });
        let out = |f: &Fet, l: f32| l - f.static_curve(l);
        assert!(out(&f, -2.0) < out(&f, -8.0));
    }

    #[test]
    fn fast_attack_and_program_dependent_release() {
        let sr = 48_000.0;
        let mut f = Fet::new(sr);
        f.set(&FetSettings { attack: 7.0, release: 7.0, ..FetSettings::default() });
        // Within 1 ms most of the reduction is there
        for _ in 0..48 {
            f.process(1.0);
        }
        let target = f.static_curve(0.0);
        assert!(f.gain_reduction() > 0.9 * target);
        // Release from deep reduction is slower than from shallow reduction (relative)
        let recover = |level: f32| {
            let mut f = Fet::new(sr);
            f.set(&FetSettings { attack: 7.0, release: 4.0, ..FetSettings::default() });
            for _ in 0..48_000 {
                f.process(level);
            }
            let g0 = f.gain_reduction();
            for _ in 0..4_800 {
                f.process(0.0);
            }
            f.gain_reduction() / g0
        };
        assert!(recover(1.0) > recover(0.2));
    }
}
