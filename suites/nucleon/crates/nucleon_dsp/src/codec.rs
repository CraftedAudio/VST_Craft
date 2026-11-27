//! The Codec Monitor: hears a master the way a lossy perceptual coder at a constant bit rate
//! would deliver it.
//!
//! It is a working transform coder (encode and decode in one): a modified discrete cosine
//! transform with a sine window, a masking estimate per scale-factor band (band energies spread
//! across neighboring bands, under an absolute threshold), a bit budget from the bit rate that
//! is handed out where noise is least masked, uniform quantization per band, and the low-pass
//! that encoders apply at lower rates. Mid and side are coded separately (joint stereo). The
//! difference to the original ("artifacts") can be soloed.

use crate::util::{db_to_gain, MAX_BLOCK};
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use std::f32::consts::PI;
use std::sync::Arc;

/// Coefficients per frame (the hop).
const N: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CodecFormat {
    /// An older-generation coder: less efficient, lower low-pass.
    #[default]
    Mp3Style,
    /// A newer-generation coder: about a third more efficient.
    AacStyle,
}

pub const BIT_RATES: [u32; 8] = [96, 112, 128, 160, 192, 224, 256, 320];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodecSettings {
    pub format: CodecFormat,
    /// kbit/s, stereo.
    pub bit_rate: u32,
    pub solo_artifacts: bool,
}

impl Default for CodecSettings {
    fn default() -> Self {
        Self { format: CodecFormat::Mp3Style, bit_rate: 128, solo_artifacts: false }
    }
}

/// The low-pass a coder applies at a bit rate (Hz).
pub fn cutoff(format: CodecFormat, bit_rate: u32) -> f32 {
    let base = match bit_rate {
        0..=96 => 15_000.0,
        97..=112 => 15_500.0,
        113..=128 => 16_000.0,
        129..=160 => 17_000.0,
        161..=192 => 18_500.0,
        193..=224 => 19_000.0,
        225..=256 => 19_500.0,
        _ => 20_000.0,
    };
    match format {
        CodecFormat::Mp3Style => base,
        CodecFormat::AacStyle => (base + 1000.0f32).min(20_000.0),
    }
}

/// A DCT-IV of length `N` through an `N/2`-point complex FFT.
struct DctIv {
    fft: Arc<dyn Fft<f32>>,
    pre: Vec<Complex32>,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl DctIv {
    fn new(n: usize) -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n / 2);
        let pre = (0..n / 2).map(|k| Complex32::from_polar(1.0, -PI * (8 * k + 1) as f32 / (8 * n) as f32)).collect();
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        Self { fft, pre, buf: vec![Complex32::default(); n / 2], scratch }
    }

    /// `out[k] = sum v[n] cos(pi/N (n + 1/2)(k + 1/2))`.
    fn run(&mut self, v: &[f32], out: &mut [f32]) {
        let n = v.len();
        let h = n / 2;
        for k in 0..h {
            self.buf[k] = Complex32::new(v[2 * k], v[n - 1 - 2 * k]) * self.pre[k];
        }
        self.fft.process_with_scratch(&mut self.buf, &mut self.scratch);
        for k in 0..h {
            let y = self.buf[k] * self.pre[k];
            out[2 * k] = y.re;
            out[n - 1 - 2 * k] = -y.im;
        }
    }
}

/// Scale-factor band edges (coefficient indices) for N = 1024 at 48 kHz, roughly a
/// critical-band spacing.
fn band_edges(sample_rate: f32) -> Vec<usize> {
    let hz_per_bin = sample_rate / (2.0 * N as f32);
    let mut edges = vec![0usize];
    let mut f = 0.0f32;
    while edges.last().copied().unwrap_or(0) < N {
        // Bandwidth of a critical band around f (Zwicker's approximation), at least 4 bins
        let bw = (25.0 + 75.0 * (1.0 + 1.4 * (f / 1000.0).powi(2)).powf(0.69)).max(4.0 * hz_per_bin);
        f += bw;
        let e = ((f / hz_per_bin).round() as usize).clamp(edges.last().unwrap() + 4, N);
        edges.push(e);
    }
    edges
}

/// Threshold in quiet (dB SPL-ish, mapped so that -96 dBFS sits around 0 dB).
fn absolute_threshold_db(f: f32) -> f32 {
    let k = (f.max(20.0)) / 1000.0;
    3.64 * k.powf(-0.8) - 6.5 * (-0.6 * (k - 3.3).powi(2)).exp() + 1e-3 * k.powi(4) - 96.0
}

struct Channel {
    input: Vec<f32>,
    overlap: Vec<f32>,
    out: Vec<f32>,
}

pub struct CodecMonitor {
    sr: f32,
    settings: CodecSettings,
    dct: DctIv,
    window: Vec<f32>,
    edges: Vec<usize>,
    ath: Vec<f32>,
    ch: [Channel; 2],
    dry: [Vec<f32>; 2],
    count: usize,
    fold: Vec<f32>,
    coef: [Vec<f32>; 2],
    time: Vec<f32>,
    energy: Vec<f32>,
    mask: Vec<f32>,
    bits: Vec<u8>,
    dry_pos: usize,
}

impl CodecMonitor {
    pub fn new(sample_rate: f32) -> Self {
        let window = (0..2 * N).map(|i| (PI * (i as f32 + 0.5) / (2 * N) as f32).sin()).collect();
        let edges = band_edges(sample_rate);
        let hz_per_bin = sample_rate / (2.0 * N as f32);
        let ath = edges.windows(2).map(|w| absolute_threshold_db(((w[0] + w[1]) as f32 * 0.5) * hz_per_bin)).collect();
        let bands = edges.len() - 1;
        let ch = || Channel { input: vec![0.0; 2 * N], overlap: vec![0.0; N], out: vec![0.0; N] };
        Self {
            sr: sample_rate,
            settings: CodecSettings::default(),
            dct: DctIv::new(N),
            window,
            ath,
            edges,
            ch: [ch(), ch()],
            dry: [vec![0.0; 3 * N], vec![0.0; 3 * N]],
            count: 0,
            fold: vec![0.0; N],
            coef: [vec![0.0; N], vec![0.0; N]],
            time: vec![0.0; N],
            energy: vec![0.0; bands],
            mask: vec![0.0; bands],
            bits: vec![0; bands],
            dry_pos: 0,
        }
    }

    pub fn latency(&self) -> usize {
        2 * N
    }

    pub fn reset(&mut self) {
        for c in &mut self.ch {
            c.input.fill(0.0);
            c.overlap.fill(0.0);
            c.out.fill(0.0);
        }
        self.dry.iter_mut().for_each(|d| d.fill(0.0));
        self.count = 0;
    }

    pub fn set(&mut self, s: &CodecSettings) {
        self.settings = *s;
    }

    /// MDCT of the windowed 2N-sample frame in `self.ch[c].input` into `self.coef[c]`.
    fn forward(&mut self, c: usize) {
        let x = &self.ch[c].input;
        let w = &self.window;
        let h = N / 2;
        for n in 0..h {
            let a = 3 * h - 1 - n;
            let b = 3 * h + n;
            self.fold[n] = -x[a] * w[a] - x[b] * w[b];
            let p = n;
            let q = N - 1 - n;
            self.fold[h + n] = x[p] * w[p] - x[q] * w[q];
        }
        let (fold, coef) = (&self.fold, &mut self.coef[c]);
        self.dct.run(fold, coef);
    }

    /// Inverse MDCT of `self.coef[c]`, windowed and overlap-added into the channel's output.
    fn inverse(&mut self, c: usize) {
        self.dct.run(&self.coef[c], &mut self.time);
        // DCT-IV twice is N/2 times the identity
        let scale = 2.0 / N as f32;
        let h = N / 2;
        let w = &self.window;
        let ch = &mut self.ch[c];
        // Unfold the N-point result into 2N samples (time-domain aliasing)
        let y = |n: usize| -> f32 {
            if n < h {
                self.time[h + n]
            } else if n < N {
                -self.time[N + h - 1 - n]
            } else if n < N + h {
                -self.time[N + h - 1 - n]
            } else {
                -self.time[n - N - h]
            }
        };
        for n in 0..N {
            ch.out[n] = ch.overlap[n] + y(n) * w[n] * scale;
        }
        for n in 0..N {
            ch.overlap[n] = y(N + n) * w[N + n] * scale;
        }
    }

    /// Masking estimate and bit allocation for both channels; quantizes the coefficients.
    fn code(&mut self) {
        let s = self.settings;
        let bands = self.edges.len() - 1;
        let hz_per_bin = self.sr / (2.0 * N as f32);
        let cut_bin = ((cutoff(s.format, s.bit_rate) / hz_per_bin) as usize).min(N);
        let efficiency = match s.format {
            CodecFormat::Mp3Style => 1.0,
            CodecFormat::AacStyle => 1.35,
        };
        let frame_bits = s.bit_rate as f32 * 1000.0 * N as f32 / self.sr * efficiency;
        // Side information: about 5 bits per band and channel
        let mut budget = (frame_bits - 10.0 * bands as f32).max(0.0) as i64;
        // The window's gain into the coefficients: a full-scale sine reads about N/2
        let ref_power = (N as f32 / 2.0).powi(2);

        // Per channel: band energies (dB re full scale) and masking thresholds
        let mut energy = [[0.0f32; 64]; 2];
        let mut mask = [[0.0f32; 64]; 2];
        let nb = bands.min(64);
        for c in 0..2 {
            for b in 0..nb {
                let (lo, hi) = (self.edges[b], self.edges[b + 1]);
                let e: f32 = self.coef[c][lo..hi].iter().map(|v| v * v).sum::<f32>() / (hi - lo) as f32;
                energy[c][b] = 10.0 * (e / ref_power + 1e-20).log10();
            }
            for b in 0..nb {
                // Spreading: 25 dB per band toward lower bands, 12 dB toward higher ones, and a
                // 14 dB offset for tonal maskers
                let mut m = f32::NEG_INFINITY;
                for j in 0..nb {
                    let d = b as f32 - j as f32;
                    let spread = if d >= 0.0 { -12.0 * d } else { 25.0 * d };
                    m = m.max(energy[c][j] + spread);
                }
                mask[c][b] = (m - 14.0).max(self.ath[b]);
            }
        }
        // Bits per coefficient per band: start at zero, give bits where noise is least masked,
        // and keep spending the budget once everything is masked (more headroom at high rates)
        let mut bits = [[0u8; 64]; 2];
        loop {
            let mut best: Option<(usize, usize, f32)> = None;
            for c in 0..2 {
                for b in 0..nb {
                    if self.edges[b] >= cut_bin || bits[c][b] >= 15 {
                        continue;
                    }
                    // Noise with `bits` bits: about 6 dB less per bit, starting at the band level
                    let noise = energy[c][b] - 6.02 * bits[c][b] as f32 + if bits[c][b] == 0 { 0.0 } else { 1.76 };
                    let ratio = noise - mask[c][b];
                    if energy[c][b] > -140.0 && best.is_none_or(|(_, _, r)| ratio > r) {
                        best = Some((c, b, ratio));
                    }
                }
            }
            let Some((c, b, _)) = best else { break };
            let width = (self.edges[b + 1].min(cut_bin) - self.edges[b]) as i64;
            if width > budget {
                break;
            }
            budget -= width;
            bits[c][b] += 1;
        }
        // Quantize
        for c in 0..2 {
            for b in 0..nb {
                let (lo, hi) = (self.edges[b], self.edges[b + 1]);
                let coef = &mut self.coef[c][lo..hi];
                if lo >= cut_bin || bits[c][b] == 0 {
                    coef.fill(0.0);
                    continue;
                }
                let peak = coef.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                let levels = (1u32 << bits[c][b]) as f32;
                let step = 2.0 * peak / levels;
                if step <= 0.0 {
                    continue;
                }
                for (k, v) in coef.iter_mut().enumerate() {
                    *v = if lo + k >= cut_bin { 0.0 } else { (*v / step).round() * step };
                }
            }
            self.bits[..nb].copy_from_slice(&bits[c][..nb]);
        }
        self.energy[..nb].copy_from_slice(&energy[0][..nb]);
        self.mask[..nb].copy_from_slice(&mask[0][..nb]);
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let solo = self.settings.solo_artifacts;
        let dlen = self.dry[0].len();
        for i in 0..n {
            // Mid and side into the frame buffers
            let (m, s) = ((l[i] + r[i]) * 0.5, (l[i] - r[i]) * 0.5);
            let pos = N + self.count;
            self.ch[0].input[pos] = m;
            self.ch[1].input[pos] = s;
            // Dry path, delayed to match
            self.dry[0][self.dry_pos] = l[i];
            self.dry[1][self.dry_pos] = r[i];
            let rd = (self.dry_pos + dlen - self.latency()) % dlen;
            let dry = [self.dry[0][rd], self.dry[1][rd]];
            self.dry_pos = (self.dry_pos + 1) % dlen;
            let (dm, ds) = (self.ch[0].out[self.count], self.ch[1].out[self.count]);
            let (ol, or) = (dm + ds, dm - ds);
            if solo {
                l[i] = dry[0] - ol;
                r[i] = dry[1] - or;
            } else {
                l[i] = ol;
                r[i] = or;
            }
            self.count += 1;
            if self.count == N {
                self.count = 0;
                for c in 0..2 {
                    self.forward(c);
                }
                self.code();
                for c in 0..2 {
                    self.inverse(c);
                    self.ch[c].input.copy_within(N.., 0);
                }
            }
        }
    }

    /// Gain of the artifacts relative to full scale, for meters (not used in processing).
    pub fn level_db(gain: f32) -> f32 {
        20.0 * db_to_gain(gain).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dct_iv_matches_the_definition() {
        let n = 16;
        let v: Vec<f32> = (0..n).map(|i| ((i * 7) % 5) as f32 - 2.0).collect();
        let mut d = DctIv::new(n);
        let mut fast = vec![0.0; n];
        d.run(&v, &mut fast);
        for k in 0..n {
            let slow: f32 = (0..n).map(|i| v[i] * (PI / n as f32 * (i as f32 + 0.5) * (k as f32 + 0.5)).cos()).sum();
            assert!((fast[k] - slow).abs() < 1e-3, "{k}: {} vs {slow}", fast[k]);
        }
    }

    #[test]
    fn transform_reconstructs_perfectly() {
        let mut c = CodecMonitor::new(48_000.0);
        let x: Vec<f32> = (0..N * 8).map(|i| ((i * 7919) % 1000) as f32 / 500.0 - 1.0).collect();
        let mut out = Vec::new();
        for f in 0..8 {
            // Slide in N new samples, transform, inverse, collect N finished samples
            c.ch[0].input.copy_within(N.., 0);
            c.ch[0].input[N..].copy_from_slice(&x[f * N..(f + 1) * N]);
            c.forward(0);
            c.inverse(0);
            out.extend_from_slice(&c.ch[0].out);
        }
        // Output frame f holds input samples (f - 1) * N .. f * N
        for i in N..6 * N {
            assert!((out[i + N] - x[i]).abs() < 1e-3, "{i}: {} vs {}", out[i + N], x[i]);
        }
    }

    fn run(c: &mut CodecMonitor, x: &[f32]) -> Vec<f32> {
        let (mut l, mut r) = (x.to_vec(), x.to_vec());
        for k in 0..x.len() / MAX_BLOCK {
            let rg = k * MAX_BLOCK..(k + 1) * MAX_BLOCK;
            c.process(&mut l[rg.clone()], &mut r[rg]);
        }
        l
    }

    #[test]
    fn high_bit_rates_are_close_low_ones_lose_detail() {
        let sr = 48_000.0;
        let total = 48_000;
        let mut rng = crate::util::Rng::new(2);
        let x: Vec<f32> = (0..total).map(|i| 0.3 * (2.0 * PI * 440.0 * i as f32 / sr).sin() + 0.05 * rng.bipolar()).collect();
        let err = |rate: u32| {
            let mut c = CodecMonitor::new(sr);
            c.set(&CodecSettings { bit_rate: rate, ..Default::default() });
            let y = run(&mut c, &x);
            let lat = c.latency();
            let n = total - lat - 4096;
            let e: f32 = (4096..4096 + n - 1000).map(|i| (y[i + lat] - x[i]).powi(2)).sum::<f32>() / n as f32;
            let p: f32 = x.iter().map(|v| v * v).sum::<f32>() / total as f32;
            10.0 * (e / p).log10()
        };
        let hi = err(320);
        let lo = err(96);
        // The tone survives: the error stays well below the signal; lower rates do worse
        assert!(hi < -15.0, "320 kbit/s: {hi} dB");
        assert!(lo > hi, "96 {lo} vs 320 {hi}");
    }
}
