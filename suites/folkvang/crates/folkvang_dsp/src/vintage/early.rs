//! Early reflections: a multi-tap delay per channel. In the wandering pattern each tap slowly
//! moves to new random times (crossfading between two read points, so there's no pitch change).

use super::modes::Early;
use crate::blocks::{Delay, Rng};

const TAPS: usize = 12;
/// Longest reflection at size scale 1, in ms (the patterns below are fractions of it).
const SPAN_MS: f32 = 90.0;
pub const MAX_SPAN_SCALE: f32 = 3.0;

/// Discrete pattern: a few strong reflections (time fraction, gain), per channel.
const DISCRETE: [[(f32, f32); 7]; 2] = [
    [(0.12, 0.95), (0.21, -0.8), (0.30, 0.72), (0.41, -0.62), (0.53, 0.55), (0.68, -0.45), (0.86, 0.36)],
    [(0.14, -0.9), (0.24, 0.82), (0.34, -0.7), (0.46, 0.6), (0.59, -0.52), (0.74, 0.42), (0.92, -0.33)],
];

#[derive(Debug, Clone, Copy, Default)]
struct Tap {
    /// Base time as a fraction of the span.
    base: f32,
    gain: f32,
    a: f32,
    b: f32,
}

pub struct EarlyReflections {
    lines: [Delay; 2],
    taps: [[Tap; TAPS]; 2],
    count: usize,
    rng: Rng,
    pattern: Early,
    fade: f32,
    span: f32,
    norm: f32,
    sample_rate: f32,
}

impl EarlyReflections {
    pub fn new(sample_rate: f32) -> Self {
        let max = (SPAN_MS * MAX_SPAN_SCALE * 1.3 / 1000.0 * sample_rate) as usize + 8;
        Self {
            lines: [Delay::new(max), Delay::new(max)],
            taps: [[Tap::default(); TAPS]; 2],
            count: 0,
            rng: Rng::new(0x51ed_270b),
            pattern: Early::None,
            fade: 0.0,
            span: 1000.0,
            norm: 1.0,
            sample_rate,
        }
    }

    /// Clears the lines and lays out the taps for a pattern.
    pub fn configure(&mut self, pattern: Early) {
        self.pattern = pattern;
        self.lines.iter_mut().for_each(Delay::reset);
        self.rng = Rng::new(0x51ed_270b);
        self.fade = 0.0;
        let mut energy = [0.0f32; 2];
        for c in 0..2 {
            match pattern {
                Early::None => self.count = 0,
                Early::Discrete => {
                    self.count = DISCRETE[c].len();
                    for (k, &(t, g)) in DISCRETE[c].iter().enumerate() {
                        self.taps[c][k] = Tap { base: t, gain: g, a: t, b: t };
                    }
                }
                Early::Wandering | Early::Dense => {
                    self.count = TAPS;
                    for k in 0..TAPS {
                        let slot = (k as f32 + 0.15 + 0.7 * self.rng.unit()) / TAPS as f32;
                        // Dense: geometric spacing (crowded early); wandering: even spread
                        let base = if pattern == Early::Dense { 0.03 + 0.97 * slot * slot } else { 0.04 + 0.92 * slot };
                        let sign = if self.rng.unit() < 0.5 { -1.0 } else { 1.0 };
                        let gain = sign * (-1.6 * base).exp() * (0.7 + 0.3 * self.rng.unit());
                        self.taps[c][k] = Tap { base, gain, a: base, b: base };
                    }
                }
            }
            energy[c] = self.taps[c][..self.count].iter().map(|t| t.gain * t.gain).sum();
        }
        self.norm = 1.0 / energy[0].max(energy[1]).max(1e-6).sqrt();
    }

    pub fn update(&mut self, scale: f32) {
        self.span = SPAN_MS * scale.clamp(0.05, MAX_SPAN_SCALE) / 1000.0 * self.sample_rate;
    }

    /// `rate` (Hz) and `amount` (0..1) set how fast and how far wandering taps move.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], rate: f32, amount: f32) -> [f32; 2] {
        if self.count == 0 {
            return [0.0; 2];
        }
        let wander = self.pattern == Early::Wandering;
        if wander {
            self.fade += rate.max(0.05) / self.sample_rate;
            if self.fade >= 1.0 {
                self.fade -= 1.0;
                let spread = 0.06 + 0.3 * amount;
                for c in 0..2 {
                    for t in &mut self.taps[c][..self.count] {
                        t.a = t.b;
                        t.b = (t.base * (1.0 + spread * self.rng.bipolar())).clamp(0.01, 1.25);
                    }
                }
            }
        }
        let f = self.fade;
        let xf = f * f * (3.0 - 2.0 * f);
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            self.lines[c].push(x[c]);
            let line = &self.lines[c];
            let mut acc = 0.0;
            for t in &self.taps[c][..self.count] {
                let v = if wander {
                    let va = line.tap_lin(1.0 + t.a * self.span);
                    let vb = line.tap_lin(1.0 + t.b * self.span);
                    va + (vb - va) * xf
                } else {
                    line.tap_lin(1.0 + t.base * self.span)
                };
                acc += t.gain * v;
            }
            out[c] = acc * self.norm;
        }
        out
    }
}
