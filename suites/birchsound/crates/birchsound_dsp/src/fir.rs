//! Time-varying FIR filtering without latency.
//!
//! A new filter arrives every hop and is cross-faded in over that hop. The first hop's worth of
//! taps runs directly in the time domain; the rest is computed by overlap-save FFT convolution one
//! hop ahead of when it is needed, so the result is exact and nothing is delayed (the partitioning
//! of W. G. Gardner, "Efficient Convolution without Input-Output Delay", JAES 43(3), 1995).
//!
//! Minimum-phase filters are made from the magnitude through the folded real cepstrum
//! (A. V. Oppenheim and R. W. Schafer, "Discrete-Time Signal Processing", the chapter on the
//! cepstrum and homomorphic deconvolution).

use crate::grid::{band_at, Bands, BANDS};
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f32::consts::{LN_10, PI};
use std::sync::Arc;

/// The latest `len` samples, always readable as one slice.
pub struct History {
    buf: Vec<f32>,
    len: usize,
    at: usize,
}

impl History {
    pub fn new(len: usize) -> Self {
        Self { buf: vec![0.0; 2 * len], len, at: 0 }
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.buf[self.at] = x;
        self.buf[self.at + self.len] = x;
        self.at += 1;
        if self.at == self.len {
            self.at = 0;
        }
    }

    /// The whole history, oldest first.
    #[inline]
    pub fn all(&self) -> &[f32] {
        &self.buf[self.at..self.at + self.len]
    }

    /// The latest `n` samples, oldest first.
    #[inline]
    pub fn latest(&self, n: usize) -> &[f32] {
        &self.buf[self.at + self.len - n..self.at + self.len]
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
        self.at = 0;
    }

    /// Replaces two histories by their mid and side (or back: it is its own inverse).
    pub fn rotate(a: &mut History, b: &mut History) {
        debug_assert_eq!(a.at, b.at);
        for (x, y) in a.buf.iter_mut().zip(&mut b.buf) {
            (*x, *y) = rotate(*x, *y);
        }
    }
}

/// Left/right to mid/side and back, keeping power.
#[inline]
pub fn rotate(l: f32, r: f32) -> (f32, f32) {
    ((l + r) * std::f32::consts::FRAC_1_SQRT_2, (l - r) * std::f32::consts::FRAC_1_SQRT_2)
}

/// Sum of products, laid out so the compiler can vectorize it.
#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let (a16, a_rest) = a.as_chunks::<16>();
    let (b16, b_rest) = b.as_chunks::<16>();
    let mut acc = [0.0f32; 16];
    for (x, y) in a16.iter().zip(b16) {
        for i in 0..16 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum::<f32>()
}

/// Turns cuts per band into filter taps.
pub struct Designer {
    taps: usize,
    fft: usize,
    /// Fractional band index of each bin.
    bin_band: Vec<(u16, f32)>,
    taper: Vec<f32>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    forward: Arc<dyn RealToComplex<f32>>,
    spec: Vec<Complex32>,
    time: Vec<f32>,
    scratch_i: Vec<Complex32>,
    scratch_f: Vec<Complex32>,
}

impl Designer {
    pub fn new(taps: usize, sample_rate: f32) -> Self {
        // Twice the length: keeps the cepstrum of narrow, deep cuts from wrapping around
        let fft = 2 * taps;
        let mut planner = RealFftPlanner::<f32>::new();
        let (forward, inverse) = (planner.plan_fft_forward(fft), planner.plan_fft_inverse(fft));
        let bin_band = (0..=fft / 2)
            .map(|k| {
                let x = band_at(k as f32 * sample_rate / fft as f32).clamp(0.0, (BANDS - 1) as f32);
                let i = (x as usize).min(BANDS - 2);
                (i as u16, x - i as f32)
            })
            .collect();
        let fade = taps / 4;
        let taper = (0..fade).map(|i| 0.5 + 0.5 * (PI * (i as f32 + 0.5) / fade as f32).cos()).collect();
        Self {
            taps,
            fft,
            bin_band,
            taper,
            spec: vec![Complex32::default(); fft / 2 + 1],
            time: vec![0.0; fft],
            scratch_i: inverse.make_scratch_vec(),
            scratch_f: forward.make_scratch_vec(),
            inverse,
            forward,
        }
    }

    /// From the real cepstrum in `time` to the log spectrum of the minimum-phase filter in `spec`.
    fn fold(&mut self) {
        let n = self.fft;
        let scale = 1.0 / n as f32;
        for (i, c) in self.time.iter_mut().enumerate() {
            *c *= match i {
                0 => scale,
                _ if i < n / 2 => 2.0 * scale,
                _ if i == n / 2 => scale,
                _ => 0.0,
            };
        }
        let _ = self.forward.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch_f);
    }

    /// A filter between linear and minimum phase: the broad part of the curve gets no phase shift,
    /// so it sums cleanly with the dry sound, and `detail` (a part of `gain`) gets a minimum-phase
    /// response, so it doesn't ring ahead of the sound. Both are in dB. The filter is delayed by
    /// `delay` samples.
    pub fn design_mixed(&mut self, gain: &Bands, detail: &Bands, delay: usize, out: &mut [f32]) {
        let n = self.fft;
        let to_ln = LN_10 / 20.0;
        for (s, &(i, t)) in self.spec.iter_mut().zip(&self.bin_band) {
            let i = i as usize;
            *s = Complex32::new((detail[i] + (detail[i + 1] - detail[i]) * t) * to_ln, 0.0);
        }
        let _ = self.inverse.process_with_scratch(&mut self.spec, &mut self.time, &mut self.scratch_i);
        self.fold();
        for (k, (s, &(i, t))) in self.spec.iter_mut().zip(&self.bin_band).enumerate() {
            let i = i as usize;
            let m = ((gain[i] + (gain[i + 1] - gain[i]) * t) * to_ln).exp();
            // Reduced to one turn first, to keep f32 accurate
            let turn = (k * delay % n) as f32 / n as f32;
            let (sin, cos) = (s.im - 2.0 * PI * turn).sin_cos();
            *s = Complex32::new(m * cos, m * sin);
        }
        self.spec[0].im = 0.0;
        self.spec[n / 2].im = 0.0;
        let _ = self.inverse.process_with_scratch(&mut self.spec, &mut self.time, &mut self.scratch_i);
        let scale = 1.0 / n as f32;
        for (o, x) in out.iter_mut().zip(&self.time) {
            *o = x * scale;
        }
        let start = self.taps - self.taper.len();
        for (o, w) in out[start..].iter_mut().zip(&self.taper) {
            *o *= w;
        }
        let rise = delay / 2;
        for (i, o) in out[..rise].iter_mut().enumerate() {
            *o *= 0.5 - 0.5 * (PI * (i as f32 + 0.5) / rise as f32).cos();
        }
    }

    /// `cut` is in positive dB. With `linear`, the filter is symmetric around `taps / 2`.
    pub fn design(&mut self, cut: &Bands, linear: bool, out: &mut [f32]) {
        let n = self.fft;
        let to_ln = -LN_10 / 20.0;
        for (s, &(i, t)) in self.spec.iter_mut().zip(&self.bin_band) {
            let i = i as usize;
            let ln = (cut[i] + (cut[i + 1] - cut[i]) * t) * to_ln;
            *s = Complex32::new(if linear { ln.exp() } else { ln }, 0.0);
        }
        let scale = 1.0 / n as f32;
        let _ = self.inverse.process_with_scratch(&mut self.spec, &mut self.time, &mut self.scratch_i);
        if linear {
            let half = self.taps / 2;
            for (i, o) in out.iter_mut().enumerate() {
                let d = i as isize - half as isize;
                let w = 0.5 + 0.5 * (PI * d as f32 / half as f32).cos();
                *o = self.time[d.rem_euclid(n as isize) as usize] * scale * w;
            }
            return;
        }
        self.fold();
        for s in &mut self.spec {
            let m = s.re.exp();
            let (sin, cos) = s.im.sin_cos();
            *s = Complex32::new(m * cos, m * sin);
        }
        self.spec[0].im = 0.0;
        self.spec[n / 2].im = 0.0;
        let _ = self.inverse.process_with_scratch(&mut self.spec, &mut self.time, &mut self.scratch_i);
        for (o, x) in out.iter_mut().zip(&self.time) {
            *o = x * scale;
        }
        let start = self.taps - self.taper.len();
        for (o, w) in out[start..].iter_mut().zip(&self.taper) {
            *o *= w;
        }
    }
}

struct Filter {
    taps: Vec<f32>,
    /// The first `hop` taps, reversed.
    head: Vec<f32>,
    /// Spectrum of the remaining taps.
    tail: Vec<Complex32>,
    /// The tail's output for the current hop.
    ahead: Vec<f32>,
}

pub struct VaryingFir {
    len: usize,
    hop: usize,
    pos: usize,
    input: History,
    new: Filter,
    old: Filter,
    /// No filter change in this hop: only `new` runs.
    steady: bool,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    spec_in: Vec<Complex32>,
    spec: Vec<Complex32>,
    time: Vec<f32>,
    scratch_f: Vec<Complex32>,
    scratch_i: Vec<Complex32>,
}

impl VaryingFir {
    pub fn new(len: usize, max_hop: usize) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let (forward, inverse) = (planner.plan_fft_forward(len), planner.plan_fft_inverse(len));
        let filter = || Filter { taps: vec![0.0; len], head: vec![0.0; max_hop], tail: vec![Complex32::default(); len / 2 + 1], ahead: vec![0.0; max_hop] };
        let mut s = Self {
            len,
            hop: max_hop,
            pos: 0,
            input: History::new(len),
            new: filter(),
            old: filter(),
            steady: true,
            spec_in: vec![Complex32::default(); len / 2 + 1],
            spec: vec![Complex32::default(); len / 2 + 1],
            time: vec![0.0; len],
            scratch_f: forward.make_scratch_vec(),
            scratch_i: inverse.make_scratch_vec(),
            forward,
            inverse,
        };
        s.new.taps[0] = 1.0;
        s.prepare_new();
        s
    }

    pub fn input_mut(&mut self) -> &mut History {
        &mut self.input
    }

    /// Clears the signal and sets the filter to a pure delay of `delay` samples.
    pub fn reset(&mut self, delay: usize) {
        self.input.clear();
        self.pos = 0;
        self.steady = true;
        self.new.taps.fill(0.0);
        self.new.taps[delay] = 1.0;
        self.prepare_new();
        self.new.ahead.fill(0.0);
        self.old.ahead.fill(0.0);
    }

    fn prepare_new(&mut self) {
        let hop = self.hop;
        let f = &mut self.new;
        for (h, t) in f.head[..hop].iter_mut().zip(f.taps[..hop].iter().rev()) {
            *h = *t;
        }
        let scale = 1.0 / self.len as f32;
        for (t, x) in self.time.iter_mut().zip(f.taps[hop..].iter().map(|x| x * scale).chain(std::iter::repeat(0.0))) {
            *t = x;
        }
        let _ = self.forward.process_with_scratch(&mut self.time, &mut f.tail, &mut self.scratch_f);
    }

    /// Starts a hop. `taps` is the filter to fade to, or None to keep the current one.
    pub fn begin(&mut self, hop: usize, taps: Option<&[f32]>) {
        if hop != self.hop {
            self.hop = hop;
            self.prepare_new();
        }
        self.pos = 0;
        self.steady = taps.is_none();
        if let Some(taps) = taps {
            std::mem::swap(&mut self.new, &mut self.old);
            self.new.taps.copy_from_slice(taps);
            self.prepare_new();
        }
        self.time.copy_from_slice(self.input.all());
        let _ = self.forward.process_with_scratch(&mut self.time, &mut self.spec_in, &mut self.scratch_f);
        let both = !self.steady;
        for f in [Some(&mut self.new), both.then_some(&mut self.old)].into_iter().flatten() {
            for ((s, x), h) in self.spec.iter_mut().zip(&self.spec_in).zip(&f.tail) {
                *s = x * h;
            }
            self.spec[0].im = 0.0;
            self.spec[self.len / 2].im = 0.0;
            let _ = self.inverse.process_with_scratch(&mut self.spec, &mut self.time, &mut self.scratch_i);
            f.ahead[..hop].copy_from_slice(&self.time[self.len - hop..]);
        }
    }

    /// Filters one sample. Call [`VaryingFir::begin`] every `hop` samples.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.input.push(x);
        let (hop, i) = (self.hop, self.pos);
        self.pos += 1;
        let recent = self.input.latest(hop);
        let new = dot(&self.new.head[..hop], recent) + self.new.ahead[i];
        if self.steady {
            return new;
        }
        let old = dot(&self.old.head[..hop], recent) + self.old.ahead[i];
        old + (new - old) * (i + 1) as f32 / hop as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize) -> Vec<f32> {
        let mut s = 1u32;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                s as f32 / u32::MAX as f32 - 0.5
            })
            .collect()
    }

    #[test]
    fn matches_direct_convolution_at_every_hop() {
        let taps: Vec<f32> = noise(512).iter().enumerate().map(|(i, x)| x * (-(i as f32) / 100.0).exp()).collect();
        let x = noise(4096);
        for hop in [32, 64, 128] {
            let mut fir = VaryingFir::new(512, 128);
            let mut worst = 0.0f32;
            for (n, v) in x.iter().enumerate() {
                if n % hop == 0 {
                    fir.begin(hop, (n == 0).then_some(&taps[..]));
                }
                let y = fir.process(*v);
                if n >= hop {
                    let want: f32 = (0..512.min(n + 1)).map(|k| taps[k] * x[n - k]).sum();
                    worst = worst.max((y - want).abs());
                }
            }
            assert!(worst < 1e-4, "hop {hop}: {worst}");
        }
    }

    #[test]
    fn filters_have_the_requested_response() {
        let sr = 48_000.0;
        let mut cut = [0.0; BANDS];
        let center = band_at(3000.0);
        for (b, c) in cut.iter_mut().enumerate() {
            *c = 18.0 * (-((b as f32 - center) / 5.0).powi(2)).exp();
        }
        for linear in [false, true] {
            let mut d = Designer::new(2048, sr);
            let mut h = vec![0.0; 2048];
            d.design(&cut, linear, &mut h);
            let mag = |f: f32| {
                let w = 2.0 * PI * f / sr;
                let (re, im) = h.iter().enumerate().fold((0.0, 0.0), |(re, im), (n, x)| (re + x * (w * n as f32).cos(), im - x * (w * n as f32).sin()));
                10.0 * (re * re + im * im).log10()
            };
            assert!((mag(3000.0) + 18.0).abs() < 0.7, "{linear} {}", mag(3000.0));
            assert!(mag(500.0).abs() < 0.1 && mag(12_000.0).abs() < 0.1);
            // Minimum phase: the energy comes first, so no added delay
            let first: f32 = h[..32].iter().map(|x| x * x).sum();
            let all: f32 = h.iter().map(|x| x * x).sum();
            assert_eq!(first / all > 0.95, !linear);
        }
    }
}
