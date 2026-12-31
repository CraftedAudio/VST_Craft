//! What the engines share: the spectrum measurement, the learned curve, and small helpers.

use crate::fir::{rotate, History};
use crate::grid::{band_hz, BandMap, Bands, BANDS, PER_OCTAVE};
use atomic_float::AtomicF32;
use craft_dsp::filter::{Biquad, BiquadState};
use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use std::f32::consts::PI;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Sizes at 44.1 and 48 kHz; they scale with the sample rate.
pub const LONG: usize = 4096;
const SHORT: usize = 1024;
pub const TAPS: usize = 2048;
pub const MAX_HOP: usize = 256;
/// How far ahead of the audio the short window looks, for the attack.
const LOOK_AHEAD: usize = 512;

/// How many times longer all sizes are at this sample rate.
pub fn scale_for(sample_rate: f32) -> usize {
    ((sample_rate / 50_000.0).ceil().max(1.0) as usize).next_power_of_two()
}

pub fn hop_len(quality: Quality, scale: usize) -> usize {
    scale * MAX_HOP / match quality {
        Quality::Normal => 1,
        Quality::High => 2,
        Quality::Ultra => 4,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    #[default]
    Normal,
    High,
    Ultra,
}

/// A learned curve, in dB per band and channel: cuts for Smoother (positive), corrections for
/// Fuller (signed). Written by the audio thread or by loading a project, without locks.
pub struct FrozenCurve {
    pub cuts: [[AtomicF32; BANDS]; 2],
    /// The Depth or Amount setting the curve was learned at, which scales it from there.
    pub depth: AtomicF32,
    pub ready: AtomicBool,
}

impl Default for FrozenCurve {
    fn default() -> Self {
        Self { cuts: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(0.0))), depth: AtomicF32::new(5.0), ready: AtomicBool::new(false) }
    }
}

/// Moves toward its target in equal steps over 15 ms.
#[derive(Default, Clone, Copy)]
pub struct Ramp {
    pub at: f32,
    pub to: f32,
}

impl Ramp {
    #[inline]
    pub fn next(&mut self, step: f32) -> f32 {
        self.at += (self.to - self.at).clamp(-step, step);
        self.at
    }

    pub fn set(&mut self, on: bool) {
        self.to = on as u8 as f32;
    }
}

pub(crate) struct Window {
    pub size: usize,
    even: Vec<f32>,
    skewed: Vec<f32>,
    even_norm: f32,
    skewed_norm: f32,
    fft: Arc<dyn RealToComplex<f32>>,
    map: BandMap,
    time: Vec<f32>,
    spec: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Window {
    pub fn new(size: usize, sample_rate: f32) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size);
        // Raised cosines: symmetric, and one that peaks at 7/8 of its length
        let window = |peak: f32| -> Vec<f32> {
            (0..size)
                .map(|i| {
                    let x = (i as f32 + 0.5) / size as f32;
                    let d = if x < peak { (peak - x) / peak } else { (x - peak) / (1.0 - peak) };
                    0.5 + 0.5 * (PI * d).cos()
                })
                .collect()
        };
        let norm = |w: &[f32]| (2.0 / w.iter().sum::<f32>()).powi(2);
        let (even, skewed) = (window(0.5), window(0.875));
        Self {
            size,
            even_norm: norm(&even),
            skewed_norm: norm(&skewed),
            even,
            skewed,
            map: BandMap::new(size, sample_rate),
            time: vec![0.0; size],
            spec: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
        }
    }

    /// Band powers of `x`, or of a channel of the mid/side pair made from two inputs.
    pub fn measure(&mut self, a: &[f32], other: Option<(&[f32], usize)>, skewed: bool, out: &mut Bands) {
        let (w, norm) = if skewed { (&self.skewed, self.skewed_norm) } else { (&self.even, self.even_norm) };
        match other {
            None => {
                for ((t, x), w) in self.time.iter_mut().zip(a).zip(w) {
                    *t = x * w;
                }
            }
            Some((b, side)) => {
                for (((t, x), y), w) in self.time.iter_mut().zip(a).zip(b).zip(w) {
                    let (m, s) = rotate(*x, *y);
                    *t = w * if side == 1 { s } else { m };
                }
            }
        }
        let _ = self.fft.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch);
        self.map.apply(&self.spec, norm, out);
    }
}

/// Measures band powers with a long window for resolution in the lows and a short one for speed in
/// the highs.
pub struct Analyzer {
    scale: usize,
    long: Window,
    short: Window,
    /// Crossfade from the long to the short window, per band.
    blend: Bands,
    /// Turns band powers into power per 1/24 octave. Low bands are as wide as an FFT bin, which
    /// makes noise read too loud there; for the balance of a sound that has to be undone.
    pub density: Bands,
}

impl Analyzer {
    pub fn new(sample_rate: f32) -> Self {
        let scale = scale_for(sample_rate);
        let blend: Bands = std::array::from_fn(|b| ((band_hz(b) / 1200.0).log2() / 1.6).clamp(0.0, 1.0));
        let width = |b: usize, size: usize| (band_hz(b) * ((1.0 / PER_OCTAVE).exp2() - 1.0) * (size * scale) as f32 / sample_rate).min(1.0);
        Self {
            density: std::array::from_fn(|b| width(b, LONG) + (width(b, SHORT) - width(b, LONG)) * blend[b]),
            blend,
            scale,
            long: Window::new(LONG * scale, sample_rate),
            short: Window::new(SHORT * scale, sample_rate),
        }
    }

    /// Fills `power` and `quick` (the short window alone, for onsets) from the latest audio.
    /// `low` uses the skewed windows of the low latency mode; `link` (0..1) averages the channels.
    #[allow(clippy::too_many_arguments)]
    pub fn measure(&mut self, heard: &[History; 2], stereo: bool, ms: bool, low: bool, link: f32, power: &mut [Bands; 2], quick: &mut [Bands; 2]) {
        let (long, short) = (self.long.size, self.short.size);
        // The end of the short window: centered a little ahead of the audio being filtered
        let end = if low { long } else { long / 2 + (LOOK_AHEAD + SHORT / 2) * self.scale };
        for c in 0..if stereo { 2 } else { 1 } {
            let own = heard[c].all();
            let (a, b) = (heard[0].all(), heard[1].all());
            let mut p = [0.0; BANDS];
            if ms {
                self.long.measure(a, Some((b, c)), low, &mut p);
                self.short.measure(&a[end - short..end], Some((&b[end - short..end], c)), low, &mut quick[c]);
            } else {
                self.long.measure(own, None, low, &mut p);
                self.short.measure(&own[end - short..end], None, low, &mut quick[c]);
            }
            for b in 0..BANDS {
                power[c][b] = p[b] + (quick[c][b] - p[b]) * self.blend[b];
            }
        }
        if stereo && link > 0.0 {
            for [a, b] in [power, quick] {
                for (x, y) in a.iter_mut().zip(b.iter_mut()) {
                    let m = 0.5 * (*x + *y);
                    *x += (m - *x) * link;
                    *y += (m - *y) * link;
                }
            }
        }
    }
}

/// Follows the K-weighted power of a stereo signal.
#[derive(Default, Clone, Copy)]
pub struct KMeter {
    states: [[BiquadState; 2]; 2],
    pub power: f64,
}

impl KMeter {
    #[inline]
    pub fn push(&mut self, filter: &[Biquad; 2], x: [f32; 2], step: f64) {
        let mut p = 0.0;
        for (st, x) in self.states.iter_mut().zip(x) {
            let y = st[0].process(&filter[0], x as f64);
            p += st[1].process(&filter[1], y).powi(2);
        }
        self.power += (p - self.power) * step;
    }
}
