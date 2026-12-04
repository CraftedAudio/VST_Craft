//! The era ("color") stage around the reverb: band-limiting like early converters, an aperture
//! (presence) filter, fixed-point quantization of the audio path and of the modulation.

use super::modes::ModeDef;
use crate::blocks::step_for_bits;
use craft_dsp::filter::Svf;
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Seventies,
    Eighties,
    Now,
}

/// What a color does, for one mode.
#[derive(Debug, Clone, Copy)]
pub struct ColorSettings {
    /// Low pass on the wet input and output, and how many 12 dB/oct sections it has.
    pub bandwidth: Option<(f32, usize)>,
    /// Quantization of the wet input/output and inside the loop (0 = none).
    pub io_step: f32,
    pub loop_step: f32,
    pub mod_step: f32,
    pub mod_hold: u32,
    pub mod_jitter: f32,
    /// Aperture filter: a presence peak (frequency, gain in dB).
    pub aperture: Option<(f32, f32)>,
}

impl ColorSettings {
    pub fn new(color: Color, mode: &ModeDef) -> Self {
        let (bandwidth, io_bits, loop_bits, mod_step, mod_hold, mod_jitter, aperture) = match color {
            Color::Seventies => (Some((9_000.0, 2)), 12, 16, 1.0, 16, 0.0, Some((6_500.0, 2.0 + mode.aperture_db))),
            Color::Eighties => (Some((13_000.0, 1)), 16, 18, 0.125, 4, 0.04, Some((9_000.0, 1.0 + mode.aperture_db))),
            Color::Now => (None, 0, 0, 0.0, 1, 0.0, None),
        };
        // A mode's own converter word length applies in every color (the shorter one wins); like
        // the hardware, the loop itself runs with four more bits than the converters
        let shortest = |era: u32, extra: u32| match (era, mode.bits) {
            (0, 0) => 0,
            (0, m) => m + extra,
            (e, 0) => e,
            (e, m) => e.min(m + extra),
        };
        Self {
            bandwidth,
            io_step: step_for_bits(shortest(io_bits, 0)),
            loop_step: step_for_bits(shortest(loop_bits, 4)),
            mod_step,
            mod_hold,
            mod_jitter,
            aperture,
        }
    }
}

/// A peaking biquad (RBJ), in f32.
#[derive(Debug, Clone, Copy, Default)]
struct Peak {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Peak {
    fn set(&mut self, freq: f32, gain_db: f32, q: f32, sample_rate: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * freq.min(sample_rate * 0.45) / sample_rate;
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = -2.0 * w.cos() / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = self.b1;
        self.a2 = (1.0 - alpha / a) / a0;
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Band-limit, aperture and quantization for one side (input or output) of the wet path.
pub struct ColorFilter {
    lp: [[Svf; 2]; 2],
    sections: usize,
    peak: [Peak; 2],
    aperture: bool,
    step: f32,
    /// The output (DAC) side: quantize before the band-limiting filter.
    output: bool,
}

impl ColorFilter {
    pub fn new() -> Self {
        Self { lp: Default::default(), sections: 0, peak: Default::default(), aperture: false, step: 0.0, output: false }
    }

    pub fn reset(&mut self) {
        self.lp.iter_mut().flatten().for_each(Svf::reset);
        self.peak.iter_mut().for_each(Peak::reset);
    }

    /// `with_aperture` is set on the output side only.
    pub fn configure(&mut self, s: &ColorSettings, with_aperture: bool, sample_rate: f32) {
        self.sections = 0;
        if let Some((freq, sections)) = s.bandwidth {
            self.sections = sections.min(2);
            // Butterworth Qs for 2nd and 4th order
            let qs: &[f32] = if sections >= 2 { &[0.541, 1.307] } else { &[0.707] };
            for c in 0..2 {
                for (k, &q) in qs.iter().enumerate() {
                    self.lp[c][k].set(freq, q, sample_rate);
                }
            }
        }
        self.aperture = false;
        if let (true, Some((freq, db))) = (with_aperture, s.aperture) {
            self.aperture = db.abs() > 0.01;
            for p in &mut self.peak {
                p.set(freq, db, 0.8, sample_rate);
            }
        }
        self.step = s.io_step;
        self.output = with_aperture;
        self.reset();
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut y = x;
        for c in 0..2 {
            if self.aperture {
                y[c] = self.peak[c].process(y[c]);
            }
            // Converters round to the nearest step (outside the loop there's no limit cycle to
            // fear). An input converter band-limits first (anti-aliasing filter); an output
            // converter quantizes first and its reconstruction filter then removes the
            // quantization noise above the band, as the hardware's did.
            let q = |v: f32| if self.step > 0.0 { (v / self.step).round() * self.step } else { v };
            if self.output {
                y[c] = q(y[c]);
            }
            for k in 0..self.sections {
                y[c] = self.lp[c][k].lowpass(y[c]);
            }
            if !self.output {
                y[c] = q(y[c]);
            }
        }
        y
    }
}

impl Default for ColorFilter {
    fn default() -> Self {
        Self::new()
    }
}
