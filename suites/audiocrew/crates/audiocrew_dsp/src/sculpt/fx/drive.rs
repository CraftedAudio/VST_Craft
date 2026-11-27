//! Drive: twelve distortion styles, run at twice the sample rate, with automatic gain
//! compensation (scaled by Accent), Grip (quiet parts quieter), Push (offset) and a Tone
//! filter mixed in as the drive rises.

use crate::sculpt::util::{db_to_gain, tanh, OnePole, Svf};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::OnceLock;

pub const STYLES: [&str; 12] = [
    "Soft Clip",
    "Smooth Clip",
    "Hard Clip",
    "Soft Square",
    "Hard Square",
    "Soft Rectify",
    "Hard Rectify",
    "Skew Fold",
    "Sine Fold",
    "Triangle Fold",
    "Saw Fold",
    "Extreme Fold",
];

/// The drive range of the lane (dB at the top of the graph).
pub const DRIVE_DB: f32 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveSet {
    pub style: u8,
    pub input_db: f32,
    pub output_db: f32,
    /// 0..1
    pub grip: f32,
    /// -1..1
    pub push: f32,
    /// -1..1
    pub accent: f32,
    /// -1 (low-pass) .. 1 (high-pass)
    pub tone: f32,
}

impl Default for DriveSet {
    fn default() -> Self {
        Self { style: 0, input_db: 0.0, output_db: 0.0, grip: 0.0, push: 0.0, accent: 0.0, tone: 0.0 }
    }
}

/// Uses Push as an offset (rectifiers and folds).
fn uses_push(style: u8) -> bool {
    style >= 5
}

#[inline]
fn fold_tri(x: f32) -> f32 {
    // Triangle fold with period 4: identity on -1..1
    let t = (x + 1.0).rem_euclid(4.0);
    if t < 2.0 {
        t - 1.0
    } else {
        3.0 - t
    }
}

/// The style's curve for an already driven input.
#[inline]
pub fn shape(style: u8, x: f32, push: f32) -> f32 {
    match style {
        0 => {
            if x >= 0.0 {
                tanh(x)
            } else {
                tanh(1.35 * x) / 1.35
            }
        }
        1 => x / (1.0 + x * x * x * x).sqrt().sqrt(),
        2 => x.clamp(-1.0, 1.0),
        3 => {
            let a = tanh(x).abs();
            a.sqrt().copysign(x) * 0.9 + 0.1 * tanh(x)
        }
        4 => {
            if x.abs() < 1e-6 {
                0.0
            } else {
                (0.3 + 0.7 * tanh(x.abs())).copysign(x)
            }
        }
        5 => {
            let v = x + push;
            tanh((v * v + 0.01).sqrt() - 0.1)
        }
        6 => (x + push).abs().min(1.0),
        7 => {
            let v = x + push;
            (FRAC_PI_2 * v + 0.45 * (PI * v).sin()).sin()
        }
        8 => (FRAC_PI_2 * (x + push)).sin(),
        9 => fold_tri(x + push),
        10 => {
            let v = x + push;
            (v + 1.0).rem_euclid(2.0) - 1.0
        }
        _ => {
            // Three folding stages; Push moves the two sides of the curve apart
            let v = x + if x >= 0.0 { push } else { -push };
            let a = fold_tri(1.3 * v);
            let b = fold_tri(1.6 * a + 0.2 * v);
            tanh(1.4 * fold_tri(1.2 * b))
        }
    }
}

/// Grip: quiet parts quieter (below full scale, the curve dips toward zero).
#[inline]
fn grip(x: f32, g: f32) -> f32 {
    if g <= 0.0 {
        return x;
    }
    let a = x.abs();
    if a >= 1.0 {
        x
    } else {
        a.powf(1.0 + 3.0 * g).copysign(x)
    }
}

/// The transfer curve as the display draws it: input -1..1 to output, at a lane value.
pub fn transfer(s: &DriveSet, m: f32, x: f32) -> f32 {
    let g = drive_gain(m);
    let push = if uses_push(s.style) { s.push } else { 0.0 };
    let y = shape(s.style, grip(x, s.grip) * g, push) - shape(s.style, 0.0, push);
    y * compensation(s.style, m, s.accent)
}

#[inline]
pub fn drive_gain(m: f32) -> f32 {
    db_to_gain(m.clamp(0.0, 1.0) * DRIVE_DB)
}

const COMP_POINTS: usize = 49;

/// Output gain that keeps a mid-level signal at about the same level at every drive.
fn comp_table() -> &'static [[f32; COMP_POINTS]; 12] {
    static TABLE: OnceLock<[[f32; COMP_POINTS]; 12]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [[1.0; COMP_POINTS]; 12];
        for (style, row) in t.iter_mut().enumerate() {
            for (i, v) in row.iter_mut().enumerate() {
                let g = db_to_gain(i as f32 / (COMP_POINTS - 1) as f32 * DRIVE_DB);
                let (mut sin, mut sout) = (0.0f32, 0.0f32);
                let n = 512;
                let dc = shape(style as u8, 0.0, 0.0);
                for k in 0..n {
                    let x = 0.25 * (std::f32::consts::TAU * k as f32 / n as f32).sin();
                    let y = shape(style as u8, x * g, 0.0) - dc;
                    sin += x * x;
                    sout += y * y;
                }
                *v = (sin / sout.max(1e-9)).sqrt().clamp(0.02, 8.0);
            }
        }
        t
    })
}

#[inline]
fn compensation(style: u8, m: f32, accent: f32) -> f32 {
    let t = comp_table();
    let f = m.clamp(0.0, 1.0) * (COMP_POINTS - 1) as f32;
    let i = (f as usize).min(COMP_POINTS - 2);
    let row = &t[style.min(11) as usize];
    let c = row[i] + (row[i + 1] - row[i]) * (f - i as f32);
    c.powf(1.0 - 0.6 * accent.clamp(-1.0, 1.0))
}

/// Latency of the oversampling (samples at the base rate).
pub fn latency() -> usize {
    latency_for_stages(1)
}

pub struct DriveBand {
    os: [Oversampler; 2],
    dc: [OnePole; 2],
    tone: [Svf; 2],
    tone_key: f32,
    /// The input peak (after the Input gain), for the meter.
    pub peak: f32,
}

impl DriveBand {
    pub fn new(sr: f32) -> Self {
        let mut os: [Oversampler; 2] = [Oversampler::default(), Oversampler::default()];
        for o in &mut os {
            o.set_stages(1);
        }
        let mut dc = [OnePole::default(); 2];
        for d in &mut dc {
            d.set(8.0, sr);
        }
        let _ = comp_table();
        Self { os, dc, tone: [Svf::default(); 2], tone_key: f32::NAN, peak: 0.0 }
    }

    pub fn reset(&mut self) {
        for o in &mut self.os {
            o.reset();
        }
        for d in &mut self.dc {
            d.z = 0.0;
        }
        for t in &mut self.tone {
            t.reset();
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], m: f32, s: &DriveSet, sr: f32) -> [f32; 2] {
        let input = db_to_gain(s.input_db);
        let g = drive_gain(m);
        let push = if uses_push(s.style) { s.push } else { 0.0 };
        let dc0 = shape(s.style, 0.0, push);
        let comp = compensation(s.style, m, s.accent) * db_to_gain(s.output_db);
        if s.tone != self.tone_key {
            self.tone_key = s.tone;
            let t = s.tone.abs();
            let hz = if s.tone < 0.0 { 20000.0 * (0.02f32).powf(t) } else { 20.0 * 250f32.powf(t) };
            for f in &mut self.tone {
                f.set(hz, 0.707, sr);
            }
        }
        let tone_mix = s.tone.abs().min(1.0) * m.clamp(0.0, 1.0).sqrt();
        let mut out = [0.0; 2];
        for c in 0..2 {
            let xi = x[c] * input;
            self.peak = self.peak.max(xi.abs());
            let up = self.os[c].upsample(xi);
            for v in up.iter_mut() {
                *v = shape(s.style, grip(*v, s.grip) * g, push) - dc0;
            }
            let mut y = self.os[c].downsample();
            if push != 0.0 {
                y -= self.dc[c].lp(y);
            }
            y *= comp;
            if tone_mix > 0.0 {
                let o = self.tone[c].process(y);
                let f = if s.tone < 0.0 { o.lp } else { o.hp };
                y += (f - y) * tone_mix;
            }
            out[c] = y;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_are_finite_and_bounded() {
        for style in 0..12u8 {
            for i in -400..=400 {
                let x = i as f32 / 20.0;
                let y = shape(style, x, 0.3);
                assert!(y.is_finite() && y.abs() <= 2.0, "style {style} x {x} y {y}");
            }
        }
    }

    #[test]
    fn compensation_holds_the_level() {
        let sr = 48000.0;
        for style in [0u8, 2, 8] {
            let mut d = DriveBand::new(sr);
            let s = DriveSet { style, ..DriveSet::default() };
            let (mut a, mut b) = (0.0, 0.0);
            for i in 0..9600 {
                let x = 0.25 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin();
                let y = d.process([x, x], 0.6, &s, sr);
                if i > 960 {
                    a += x * x;
                    b += y[0] * y[0];
                }
            }
            let db = 10.0 * (b / a).log10();
            assert!(db.abs() < 3.0, "style {style}: {db} dB");
        }
    }
}
