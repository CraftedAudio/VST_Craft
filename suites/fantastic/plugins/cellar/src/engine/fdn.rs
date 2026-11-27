//! The late reverb: a 16-line feedback delay network.
//!
//! Lines are mixed through a normalized Hadamard matrix (lossless, maximally diffusing). Each
//! line has a fractional, modulated delay and an octave graphic EQ that sets its loss per
//! frequency. The EQ's dB values scale with the line's length, so every frequency decays at the
//! rate the decay curve asks for, independent of which lines it travels through.

use super::curve::DecayCurve;
use craft_dsp::filter::{Biquad, BiquadState};
use std::f64::consts::PI;

pub const LINES: usize = 16;
/// Octave bands of the per-line decay EQ, 31.25 Hz to 16 kHz.
pub const BANDS: usize = 10;
const BAND_Q: f64 = 1.41;

/// Line lengths in ms for a room of size 1.0. Spread roughly geometrically, mutually prime-ish
/// in samples, so the modes don't line up.
const BASE_MS: [f32; LINES] = [
    29.1, 31.9, 34.7, 37.3, 40.9, 43.1, 47.3, 50.9, 55.7, 59.3, 64.1, 68.9, 74.3, 80.1, 86.3, 93.7,
];

/// Output tap signs for the left and right channels (orthogonal patterns).
pub const OUT_L: [f32; LINES] = [1., -1., 1., 1., -1., 1., -1., -1., 1., 1., -1., 1., -1., 1., 1., -1.];
pub const OUT_R: [f32; LINES] = [1., 1., -1., 1., 1., -1., -1., 1., -1., 1., 1., -1., -1., -1., 1., 1.];

pub fn band_freq(k: usize) -> f64 {
    31.25 * 2f64.powi(k as i32)
}

/// RBJ peaking filter at a fixed center frequency.
#[derive(Clone, Copy)]
struct PeakProto {
    cos: f64,
    alpha: f64,
    active: bool,
}

impl PeakProto {
    fn new(freq: f64, sample_rate: f64) -> Self {
        let w = 2.0 * PI * freq / sample_rate;
        Self {
            cos: w.cos(),
            alpha: w.sin() / (2.0 * BAND_Q),
            active: freq < sample_rate * 0.45,
        }
    }

    fn design(&self, gain_db: f64) -> Biquad {
        if !self.active || gain_db.abs() < 1e-6 {
            return Biquad::IDENTITY;
        }
        let a = 10f64.powf(gain_db / 40.0);
        let a0 = 1.0 + self.alpha / a;
        Biquad {
            b0: (1.0 + self.alpha * a) / a0,
            b1: -2.0 * self.cos / a0,
            b2: (1.0 - self.alpha * a) / a0,
            a1: -2.0 * self.cos / a0,
            a2: (1.0 - self.alpha / a) / a0,
        }
    }
}

/// Solves `m x = b` in place (Gauss-Jordan with partial pivoting).
fn invert(mut m: [[f64; BANDS]; BANDS]) -> [[f64; BANDS]; BANDS] {
    let mut inv = [[0.0; BANDS]; BANDS];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for col in 0..BANDS {
        let pivot = (col..BANDS).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs())).unwrap_or(col);
        m.swap(col, pivot);
        inv.swap(col, pivot);
        let p = m[col][col];
        if p.abs() < 1e-12 {
            continue;
        }
        for k in 0..BANDS {
            m[col][k] /= p;
            inv[col][k] /= p;
        }
        for r in 0..BANDS {
            if r != col {
                let f = m[r][col];
                if f != 0.0 {
                    for k in 0..BANDS {
                        m[r][k] -= f * m[col][k];
                        inv[r][k] -= f * inv[col][k];
                    }
                }
            }
        }
    }
    inv
}

struct Line {
    buf: Vec<f32>,
    len_target: f32,
    len: f32,
    designed_len: f32,
    phase: f32,
    rate: f32,
    eq: [Biquad; BANDS],
    state: [BiquadState; BANDS],
    gain: f64,
}

pub struct Fdn {
    lines: Vec<Line>,
    mask: usize,
    pos: usize,
    sample_rate: f64,
    protos: [PeakProto; BANDS],
    /// Maps target dB at the band centers to filter gains, accounting for band overlap.
    interaction_inv: [[f64; BANDS]; BANDS],
    /// Loss in dB per sample: broadband part and per-band filter gains per sample.
    loss_mean: f64,
    loss_bands: [f64; BANDS],
    curve_changed: bool,
    glide: f32,
    /// Lengths jump to their target on the first `set_size` instead of gliding there.
    sized: bool,
    pub mod_depth: f32,
    pub drive: f32,
    pub freeze: bool,
}

impl Fdn {
    pub fn new(sample_rate: f64) -> Self {
        let max_len = (BASE_MS[LINES - 1] as f64 * 1.7 / 1000.0 * sample_rate) as usize + 512;
        let cap = max_len.next_power_of_two();
        let protos: [PeakProto; BANDS] = std::array::from_fn(|k| PeakProto::new(band_freq(k), sample_rate));
        // Interaction matrix: response (dB per dB of gain) of band k at the center of band j
        let proto_db = 12.0;
        let mut m = [[0.0; BANDS]; BANDS];
        for (k, p) in protos.iter().enumerate() {
            let bq = p.design(proto_db);
            for (j, row) in m.iter_mut().enumerate() {
                let w = 2.0 * PI * band_freq(j).min(sample_rate * 0.45) / sample_rate;
                let zinv = num_complex::Complex64::from_polar(1.0, -w);
                row[k] = 20.0 * bq.response(zinv).norm().log10() / proto_db;
            }
        }
        for (k, p) in protos.iter().enumerate() {
            if !p.active {
                for (j, row) in m.iter_mut().enumerate() {
                    row[k] = if j == k { 1.0 } else { 0.0 };
                }
            }
        }
        let lines = (0..LINES)
            .map(|i| Line {
                buf: vec![0.0; cap],
                len_target: 1000.0,
                len: 1000.0,
                designed_len: 0.0,
                phase: i as f32 * 0.7,
                rate: (2.0 * std::f32::consts::PI * (0.23 + 0.071 * i as f32)) / sample_rate as f32,
                eq: [Biquad::IDENTITY; BANDS],
                state: [BiquadState::default(); BANDS],
                gain: 1.0,
            })
            .collect();
        Self {
            lines,
            mask: cap - 1,
            pos: 0,
            sample_rate,
            protos,
            interaction_inv: invert(m),
            loss_mean: 0.0,
            loss_bands: [0.0; BANDS],
            curve_changed: true,
            glide: 1.0 / (0.3 * sample_rate as f32),
            sized: false,
            mod_depth: 0.0,
            drive: 0.0,
            freeze: false,
        }
    }

    pub fn reset(&mut self) {
        for l in &mut self.lines {
            l.buf.iter_mut().for_each(|v| *v = 0.0);
            l.state = [BiquadState::default(); BANDS];
            l.len = l.len_target;
        }
    }

    /// Sets the line lengths for a room size. Lengths glide, so changing it doesn't click.
    pub fn set_size(&mut self, size: f32, plate: bool) {
        let max = (self.mask as f32) - 64.0;
        for (i, l) in self.lines.iter_mut().enumerate() {
            // Plates are small, dense and evenly spread
            let ms = if plate {
                (8.0 + 0.45 * BASE_MS[i]) * size.sqrt()
            } else {
                BASE_MS[i] * size
            };
            l.len_target = (ms / 1000.0 * self.sample_rate as f32).clamp(8.0 + self.mod_depth, max - self.mod_depth);
            if !self.sized {
                l.len = l.len_target;
            }
        }
        self.sized = true;
    }

    /// Mean line length in seconds.
    pub fn mean_length_s(&self) -> f64 {
        self.lines.iter().map(|l| l.len_target as f64).sum::<f64>() / LINES as f64 / self.sample_rate
    }

    /// Sets the decay curve the lines' losses follow.
    pub fn set_curve(&mut self, curve: &DecayCurve) {
        let mut d = [0.0; BANDS];
        for (k, v) in d.iter_mut().enumerate() {
            *v = -60.0 / (curve.t60(band_freq(k)) * self.sample_rate);
        }
        let active = self.protos.iter().filter(|p| p.active).count().max(1);
        let mean = d.iter().zip(&self.protos).filter(|(_, p)| p.active).map(|(v, _)| v).sum::<f64>() / active as f64;
        let dev: [f64; BANDS] = std::array::from_fn(|k| if self.protos[k].active { d[k] - mean } else { 0.0 });
        for k in 0..BANDS {
            self.loss_bands[k] = (0..BANDS).map(|j| self.interaction_inv[k][j] * dev[j]).sum();
        }
        self.loss_mean = mean;
        self.curve_changed = true;
    }

    /// Redesigns line EQs whose length changed noticeably, or all after a curve change.
    pub fn update(&mut self) {
        let all = std::mem::take(&mut self.curve_changed);
        for l in &mut self.lines {
            if all || (l.len - l.designed_len).abs() > 0.004 * l.len {
                l.designed_len = l.len;
                let n = l.len as f64;
                l.gain = 10f64.powf(self.loss_mean * n / 20.0);
                for k in 0..BANDS {
                    l.eq[k] = self.protos[k].design(self.loss_bands[k] * n);
                }
            }
        }
    }

    /// Feeds one sample into every line and returns the lines' outputs.
    #[inline]
    pub fn process(&mut self, input: &[f32; LINES]) -> [f32; LINES] {
        let mask = self.mask;
        let mut y = [0.0f32; LINES];
        for (i, l) in self.lines.iter_mut().enumerate() {
            l.len += (l.len_target - l.len) * self.glide;
            l.phase += l.rate;
            if l.phase > std::f32::consts::TAU {
                l.phase -= std::f32::consts::TAU;
            }
            let delay = l.len + self.mod_depth * l.phase.sin();
            // Cubic Hermite interpolation between the samples around `pos - delay` (integer and
            // fractional parts kept apart, so precision doesn't degrade as `pos` grows)
            let whole = delay.floor();
            let t = 1.0 - (delay - whole);
            let i0 = self.pos.wrapping_sub(whole as usize + 1);
            let s = |k: usize| l.buf[k & mask];
            let (xm1, x0, x1, x2) = (s(i0.wrapping_sub(1)), s(i0), s(i0.wrapping_add(1)), s(i0.wrapping_add(2)));
            let c1 = 0.5 * (x1 - xm1);
            let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
            let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
            let mut v = (((c3 * t + c2) * t + c1) * t + x0) as f64;
            if !self.freeze {
                for (st, bq) in l.state.iter_mut().zip(&l.eq) {
                    v = st.process(bq, v);
                }
                v *= l.gain;
            }
            y[i] = v as f32;
        }

        // Fast Walsh-Hadamard transform, normalized to stay lossless
        let mut f = y;
        let mut h = 1;
        while h < LINES {
            for start in (0..LINES).step_by(h * 2) {
                for k in start..start + h {
                    let (a, b) = (f[k], f[k + h]);
                    f[k] = a + b;
                    f[k + h] = a - b;
                }
            }
            h *= 2;
        }
        let k = 1.0 + 4.0 * self.drive;
        for (i, l) in self.lines.iter_mut().enumerate() {
            let mut v = f[i] * 0.25;
            if self.drive > 0.0 {
                v = (v * k).tanh() / k;
            }
            l.buf[self.pos & mask] = v + if self.freeze { 0.0 } else { input[i] };
        }
        self.pos = self.pos.wrapping_add(1);
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::curve::{CurveSettings, DecayCurve};

    #[test]
    fn line_losses_match_the_decay_curve() {
        let sr = 48_000.0;
        let mut fdn = Fdn::new(sr);
        fdn.set_size(0.8, false);
        let curve = DecayCurve::new(&CurveSettings::default(), sr);
        fdn.set_curve(&curve);
        fdn.update();
        for l in [&fdn.lines[0], &fdn.lines[LINES - 1]] {
            for k in 0..BANDS {
                let f = band_freq(k);
                let w = 2.0 * PI * f / sr;
                let zinv = num_complex::Complex64::from_polar(1.0, -w);
                let mag: f64 = l.eq.iter().map(|b| b.response(zinv).norm()).product::<f64>() * l.gain;
                let got = 20.0 * mag.log10();
                let want = -60.0 * l.len as f64 / (curve.t60(f) * sr);
                assert!((got - want).abs() < 0.1 * want.abs().max(0.5), "{f} Hz, len {}: {got:.3} dB vs {want:.3} dB", l.len);
            }
        }
    }
}