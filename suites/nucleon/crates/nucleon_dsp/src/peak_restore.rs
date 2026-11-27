//! The Peak Restore module: gives heavily limited audio its transients back.
//!
//! A limiter leaves its traces at a level: everything that crossed the threshold was flattened
//! to just under it. Peak Restore looks ahead for attacks (a fast envelope jumping above a slow
//! one) that reach that level, estimates how much they lost from how hard the envelope is
//! pinned against the threshold, and lifts them back by that amount, rising just before the
//! attack and falling over the next tens of milliseconds the way the original peak would
//! have. At Amount 100 % the estimate is applied as is; up to 200 % exaggerates it. The output
//! can exceed full scale on purpose: it is meant to feed further mastering.

use crate::util::{coef, db_to_gain, gain_to_db, MAX_BLOCK};
use craft_dsp::dsp::DelayLine;

const LOOKAHEAD_MS: f32 = 3.0;
/// The most a peak is restored by, dB.
pub const MAX_RESTORE_DB: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeakRestoreSettings {
    /// 0..2
    pub amount: f32,
    pub input_gain: f32,
    pub output_gain: f32,
    /// dBFS where the source was limited.
    pub threshold: f32,
}

impl Default for PeakRestoreSettings {
    fn default() -> Self {
        Self { amount: 1.0, input_gain: 0.0, output_gain: 0.0, threshold: -1.0 }
    }
}

pub struct PeakRestore {
    settings: PeakRestoreSettings,
    delay: [DelayLine; 2],
    lookahead: usize,
    fast: f32,
    slow: f32,
    pinned: f32,
    gain_db: f32,
    c_fast_a: f32,
    c_fast_r: f32,
    c_slow: f32,
    c_pin: f32,
    c_rise: f32,
    c_fall: f32,
    /// The input after the input gain, for the waveform display (mono, this block).
    pub waveform: Vec<f32>,
    /// Gain applied per sample this block, dB.
    pub gain_trace: Vec<f32>,
    /// Highest input sample peak seen (for Learn Threshold), linear.
    pub peak_seen: f32,
}

impl PeakRestore {
    pub fn new(sample_rate: f32) -> Self {
        let lookahead = ((LOOKAHEAD_MS * 0.001 * sample_rate).round() as usize).max(1);
        let mut d = [DelayLine::new(lookahead + 1), DelayLine::new(lookahead + 1)];
        d.iter_mut().for_each(|l| l.set_delay(lookahead));
        Self {
            settings: PeakRestoreSettings::default(),
            delay: d,
            lookahead,
            fast: 0.0,
            slow: 0.0,
            pinned: 0.0,
            gain_db: 0.0,
            c_fast_a: coef(0.2, sample_rate),
            c_fast_r: coef(8.0, sample_rate),
            c_slow: coef(60.0, sample_rate),
            c_pin: coef(40.0, sample_rate),
            c_rise: coef(LOOKAHEAD_MS * 0.5, sample_rate),
            c_fall: coef(35.0, sample_rate),
            waveform: vec![0.0; MAX_BLOCK],
            gain_trace: vec![0.0; MAX_BLOCK],
            peak_seen: 0.0,
        }
    }

    pub fn latency(&self) -> usize {
        self.lookahead
    }

    pub fn reset(&mut self) {
        self.delay.iter_mut().for_each(DelayLine::reset);
        self.fast = 0.0;
        self.slow = 0.0;
        self.pinned = 0.0;
        self.gain_db = 0.0;
    }

    pub fn set(&mut self, s: &PeakRestoreSettings) {
        self.settings = *s;
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let gin = db_to_gain(s.input_gain);
        let gout = db_to_gain(s.output_gain);
        let thr = s.threshold.min(0.0);
        for i in 0..n {
            let x = [l[i] * gin, r[i] * gin];
            let pk = x[0].abs().max(x[1].abs());
            self.peak_seen = self.peak_seen.max(pk);
            self.waveform[i] = (x[0] + x[1]) * 0.5;
            let cf = if pk > self.fast { self.c_fast_a } else { self.c_fast_r };
            self.fast += (pk - self.fast) * cf;
            self.slow += (self.fast - self.slow) * self.c_slow;
            let level = gain_to_db(self.fast + 1e-9);
            // How pinned the signal is against the threshold: near it and barely moving above it
            let near = ((level - (thr - 3.0)) / 3.0).clamp(0.0, 1.0);
            self.pinned += (near - self.pinned) * self.c_pin;
            let jump = (level - gain_to_db(self.slow + 1e-9)).max(0.0);
            // The attack's estimated loss: proportional to the jump into the flattened zone
            let loss = if near > 0.0 { (jump * 1.5 + 2.0 * self.pinned) * near } else { 0.0 };
            let target = (loss * s.amount.clamp(0.0, 2.0)).min(MAX_RESTORE_DB);
            let c = if target > self.gain_db { self.c_rise } else { self.c_fall };
            self.gain_db += (target - self.gain_db) * c;
            let g = db_to_gain(self.gain_db) * gout;
            self.gain_trace[i] = self.gain_db;
            l[i] = self.delay[0].process(x[0]) * g;
            r[i] = self.delay[1].process(x[1]) * g;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_crushed_hits_and_leaves_quiet_audio() {
        let sr = 48_000.0;
        let mut u = PeakRestore::new(sr);
        u.set(&PeakRestoreSettings { threshold: -1.0, ..Default::default() });
        // Hits flattened at -1 dBFS on top of a quiet bed
        let total = 48_000;
        let ceiling = db_to_gain(-1.0);
        let x: Vec<f32> = (0..total)
            .map(|i| {
                let t = (i % 12_000) as f32 / sr;
                let hit = if t < 0.03 { 4.0 * (i as f32 * 0.2).sin() } else { 0.0 };
                (hit + 0.05 * (i as f32 * 0.07).sin()).clamp(-ceiling, ceiling)
            })
            .collect();
        let (mut l, mut r) = (x.clone(), x.clone());
        for k in 0..total / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            u.process(&mut l[rg.clone()], &mut r[rg]);
        }
        let hit_peak = l[24_000..24_000 + 1600].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(gain_to_db(hit_peak) > 1.0, "{}", gain_to_db(hit_peak));
        // Between the hits the quiet bed passes unchanged
        let bed: f32 = l[30_000..34_000].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((bed - 0.05).abs() < 0.01, "{bed}");
    }
}
