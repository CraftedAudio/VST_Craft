//! An optical gain cell (electro-luminescent panel and photo cells), as in classic opto
//! compressors.
//!
//! What makes these units sound the way they do is the cell's memory:
//! - attack is moderate (about 10 ms) and smooth
//! - release has two stages: about half the gain reduction recovers quickly (tens of ms), the
//!   rest slowly, over half a second to several seconds
//! - the slow stage gets slower the longer and harder the cell has been lit, so sustained
//!   heavy compression takes seconds to let go, while short peaks recover fast
//!
//! The side chain has a HiFreq control that changes how the detector hears frequencies above
//! about 1 kHz.

use crate::{coef, gain_to_db, soft_knee};

/// How the HiFreq control works away from its flat position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiFreqMode {
    /// The detector hears less of the lows (tube unit): less compression, de-esser-like.
    CutLows,
    /// The detector hears more of the highs (solid-state unit): heavier compression on highs.
    BoostHighs,
}

/// Character of a particular unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OptoVoicing {
    pub attack_ms: f32,
    /// The fast part of the release.
    pub fast_release_ms: f32,
    /// The slow part of the release, fresh and after long, heavy compression.
    pub slow_release_s: (f32, f32),
    pub hi_freq: HiFreqMode,
}

/// The tube unit's cell.
pub const TUBE: OptoVoicing = OptoVoicing { attack_ms: 10.0, fast_release_ms: 60.0, slow_release_s: (0.5, 5.0), hi_freq: HiFreqMode::CutLows };
/// The solid-state unit's cell: a touch quicker.
pub const SOLID_STATE: OptoVoicing = OptoVoicing { attack_ms: 8.0, fast_release_ms: 50.0, slow_release_s: (0.4, 3.5), hi_freq: HiFreqMode::BoostHighs };

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OptoSettings {
    /// Threshold in dBFS (set from the Peak Reduction control).
    pub threshold: f32,
    /// Limit (about 100:1) instead of compress (about 3:1).
    pub limit: bool,
    /// HiFreq: 1 = flat, 0 = maximum emphasis.
    pub hi_freq: f32,
}

impl Default for OptoSettings {
    fn default() -> Self {
        Self { threshold: -20.0, limit: false, hi_freq: 1.0 }
    }
}

pub struct Opto {
    sr: f32,
    voicing: OptoVoicing,
    settings: OptoSettings,
    lp: [f32; 2],
    lp_coef: f32,
    level: f32,
    gr_fast: f32,
    gr_slow: f32,
    memory: f32,
}

impl Opto {
    pub fn new(sample_rate: f32, voicing: OptoVoicing) -> Self {
        Self {
            sr: sample_rate,
            voicing,
            settings: OptoSettings::default(),
            lp: [0.0; 2],
            lp_coef: 1.0 - (-std::f32::consts::TAU * 1000.0 / sample_rate).exp(),
            level: 0.0,
            gr_fast: 0.0,
            gr_slow: 0.0,
            memory: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.lp = [0.0; 2];
        self.level = 0.0;
        self.gr_fast = 0.0;
        self.gr_slow = 0.0;
        self.memory = 0.0;
    }

    pub fn set(&mut self, s: &OptoSettings) {
        self.settings = *s;
    }

    /// Current gain reduction in dB (positive).
    pub fn gain_reduction(&self) -> f32 {
        self.gr_fast.max(self.gr_slow)
    }

    /// Feeds one stereo frame of side chain signal and returns the gain reduction in dB
    /// (positive). Both channels share one detector.
    #[inline]
    pub fn process(&mut self, sc: [f32; 2]) -> f32 {
        let s = self.settings;
        let v = self.voicing;
        let emphasis = 1.0 - s.hi_freq.clamp(0.0, 1.0);
        let mut peak = 0.0f32;
        for c in 0..2 {
            self.lp[c] += (sc[c] - self.lp[c]) * self.lp_coef;
            let low = self.lp[c];
            let high = sc[c] - low;
            let heard = match v.hi_freq {
                HiFreqMode::CutLows => high + low * (1.0 - 0.8 * emphasis),
                HiFreqMode::BoostHighs => low + high * (1.0 + 3.0 * emphasis),
            };
            peak = peak.max(heard.abs());
        }
        // The panel's light: fast rise, ripple smoothed
        let c = if peak > self.level { coef(1.0, self.sr) } else { coef(30.0, self.sr) };
        self.level += (peak - self.level) * c;

        let (ratio, knee) = if s.limit { (100.0, 6.0) } else { (3.0, 10.0) };
        let target = soft_knee(gain_to_db(self.level) - s.threshold, ratio, knee);

        // Fast stage
        let c = if target > self.gr_fast { coef(v.attack_ms, self.sr) } else { coef(v.fast_release_ms, self.sr) };
        self.gr_fast += (target - self.gr_fast) * c;
        // Slow stage holds about half the reduction and lets go slowly, more slowly after
        // long, heavy compression
        let half = 0.5 * target;
        if half > self.gr_slow {
            self.gr_slow += (half - self.gr_slow) * coef(v.attack_ms * 15.0, self.sr);
        } else {
            let (fresh, worn) = v.slow_release_s;
            let tc = fresh + (worn - fresh) * self.memory;
            self.gr_slow += (half - self.gr_slow) * coef(tc * 1000.0, self.sr);
        }
        let m_target = (self.gr_slow / 8.0).clamp(0.0, 1.0);
        let mc = if m_target > self.memory { coef(2000.0, self.sr) } else { coef(6000.0, self.sr) };
        self.memory += (m_target - self.memory) * mc;
        self.gain_reduction()
    }
}

/// The color of a whole unit around its cell: amplifier harmonics, hum and noise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitCharacter {
    pub even: f32,
    pub odd: f32,
    /// Hum at 60 Hz (dBFS).
    pub hum_db: f32,
    pub noise_db: f32,
}

/// A complete opto unit: cell, output amplifier coloration, makeup gain and power supply.
pub struct OptoUnit {
    pub cell: Opto,
    character: UnitCharacter,
    color: [crate::analog::Color; 2],
    hum: crate::analog::Hum,
}

impl OptoUnit {
    pub fn new(sample_rate: f32, voicing: OptoVoicing, character: UnitCharacter) -> Self {
        Self { cell: Opto::new(sample_rate, voicing), character, color: Default::default(), hum: crate::analog::Hum::new(sample_rate, 0x5EED_0A2A) }
    }

    pub fn reset(&mut self) {
        self.cell.reset();
        self.color.iter_mut().for_each(crate::analog::Color::reset);
    }

    /// Processes one frame: returns the output and the gain reduction (dB, positive).
    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels: usize, makeup: f32, mains: crate::analog::Mains) -> ([f32; 2], f32) {
        let gr = self.cell.process(x);
        let cell_gain = crate::db_to_gain(-gr);
        let c = self.character;
        let n = self.hum.next(mains, c.hum_db, c.noise_db);
        let mut out = [0.0f32; 2];
        for ch in 0..channels {
            // The output amplifier colors the signal at its working level, after the cell
            out[ch] = self.color[ch].process(x[ch] * cell_gain, c.even, c.odd) * makeup + n;
        }
        if channels == 1 {
            out[1] = out[0];
        }
        (out, gr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn run(o: &mut Opto, amp: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * SR) as usize).map(|i| {
            let x = amp * (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin();
            o.process([x, x])
        }).collect()
    }

    #[test]
    fn compresses_about_three_to_one() {
        let mut o = Opto::new(SR, TUBE);
        o.set(&OptoSettings { threshold: -30.0, ..OptoSettings::default() });
        let gr = *run(&mut o, 0.5, 3.0).last().unwrap();
        // A -6 dBFS peak is 24 dB over: about 16 dB at 3:1
        assert!((gr - 16.0).abs() < 1.5, "{gr}");
        let mut o = Opto::new(SR, TUBE);
        o.set(&OptoSettings { threshold: -30.0, limit: true, ..OptoSettings::default() });
        let gr = *run(&mut o, 0.5, 3.0).last().unwrap();
        assert!(gr > 22.0, "{gr}");
    }

    #[test]
    fn release_is_two_stage_and_remembers() {
        let mut o = Opto::new(SR, TUBE);
        o.set(&OptoSettings { threshold: -30.0, ..OptoSettings::default() });
        let start = *run(&mut o, 0.5, 4.0).last().unwrap();
        let rel = run(&mut o, 0.0, 6.0);
        let at = |s: f32| rel[(s * SR) as usize];
        // About half recovers within 200 ms...
        assert!(at(0.2) < 0.62 * start && at(0.2) > 0.35 * start, "{} of {start}", at(0.2));
        // ...and the rest takes seconds
        assert!(at(1.0) > 0.15 * start, "{}", at(1.0));
        // A short burst recovers faster than a long one
        let mut short = Opto::new(SR, TUBE);
        short.set(&OptoSettings { threshold: -30.0, ..OptoSettings::default() });
        run(&mut short, 0.5, 0.3);
        let s0 = short.gain_reduction();
        let srel = run(&mut short, 0.0, 2.0);
        assert!(srel[SR as usize] / s0 < at(1.0) / start, "short {} long {}", srel[SR as usize] / s0, at(1.0) / start);
    }

    #[test]
    fn hi_freq_changes_sensitivity() {
        let gr = |voicing: OptoVoicing, hi_freq: f32, freq: f32| {
            let mut o = Opto::new(SR, voicing);
            o.set(&OptoSettings { threshold: -30.0, hi_freq, ..OptoSettings::default() });
            let mut last = 0.0;
            for i in 0..(2.0 * SR) as usize {
                let x = 0.3 * (std::f32::consts::TAU * freq * i as f32 / SR).sin();
                last = o.process([x, x]);
            }
            last
        };
        // Tube: away from flat, lows compress less
        assert!(gr(TUBE, 0.0, 100.0) < gr(TUBE, 1.0, 100.0) - 3.0);
        // Solid state: away from flat, highs compress more
        assert!(gr(SOLID_STATE, 0.0, 6000.0) > gr(SOLID_STATE, 1.0, 6000.0) + 3.0);
    }
}
