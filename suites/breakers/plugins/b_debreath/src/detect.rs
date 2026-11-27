//! Breath detection.
//!
//! Every hop (about 10 ms) the last ~40 ms of audio are analyzed for what makes a breath a
//! breath rather than voice:
//! - it is noise: a flat spectrum (spectral flatness) with no pitch (low autocorrelation in the
//!   voice pitch range)
//! - its energy sits in the middle of the spectrum (roughly 0.8-5 kHz) with little low end
//! - it is not a sibilant, whose noise is concentrated above 5 kHz
//!
//! These combine into the Breath rating (0-100). The Energy is the frame's RMS level; breaths
//! are much quieter than the voice around them.

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// One analysis result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Analysis {
    /// 0..100
    pub rating: f32,
    /// RMS level in dBFS.
    pub energy_db: f32,
}

pub struct Detector {
    sr: f32,
    n: usize,
    hop: usize,
    window: Vec<f32>,
    /// Autocorrelation of the window, to undo its taper in the pitch estimate.
    window_ac: Vec<f32>,
    ring: Vec<f32>,
    pos: usize,
    since_hop: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    ifft: Arc<dyn ComplexToReal<f32>>,
    frame: Vec<f32>,
    spectrum: Vec<Complex32>,
    power: Vec<f32>,
    ac: Vec<f32>,
    scratch_f: Vec<Complex32>,
    scratch_i: Vec<Complex32>,
    rating: f32,
    smooth: f32,
}

impl Detector {
    pub fn new(sample_rate: f32) -> Self {
        let n = ((0.04 * sample_rate) as usize).next_power_of_two().max(256);
        let hop = n / 4;
        let window: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
        let window_ac: Vec<f32> = (0..n).map(|l| (0..n - l).map(|i| window[i] * window[i + l]).sum()).collect();
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(2 * n);
        let ifft = planner.plan_fft_inverse(2 * n);
        let scratch_f = fft.make_scratch_vec();
        let scratch_i = ifft.make_scratch_vec();
        let hop_s = hop as f32 / sample_rate;
        Self {
            sr: sample_rate,
            n,
            hop,
            window,
            window_ac,
            ring: vec![0.0; n],
            pos: 0,
            since_hop: 0,
            fft,
            ifft,
            frame: vec![0.0; 2 * n],
            spectrum: vec![Complex32::default(); n + 1],
            power: vec![0.0; n + 1],
            ac: vec![0.0; 2 * n],
            scratch_f,
            scratch_i,
            rating: 0.0,
            smooth: 1.0 - (-hop_s / 0.015).exp(),
        }
    }

    /// Analysis frame length in samples.
    pub fn frame_len(&self) -> usize {
        self.n
    }

    pub fn hop(&self) -> usize {
        self.hop
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.pos = 0;
        self.since_hop = 0;
        self.rating = 0.0;
    }

    /// Feeds one (mono) sample; returns an analysis at the end of every hop.
    #[inline]
    pub fn push(&mut self, x: f32) -> Option<Analysis> {
        self.ring[self.pos] = x;
        self.pos = (self.pos + 1) % self.n;
        self.since_hop += 1;
        if self.since_hop < self.hop {
            return None;
        }
        self.since_hop = 0;
        Some(self.analyze())
    }

    fn band(&self, lo: f32, hi: f32) -> f32 {
        let bin = self.sr / (2 * self.n) as f32;
        let a = (lo / bin) as usize;
        let b = ((hi / bin) as usize).min(self.n);
        self.power[a..b].iter().sum()
    }

    fn analyze(&mut self) -> Analysis {
        let n = self.n;
        // Oldest sample first, windowed, zero padded to 2n (so the autocorrelation doesn't wrap)
        let mut energy = 0.0f32;
        for i in 0..n {
            let x = self.ring[(self.pos + i) % n];
            energy += x * x;
            self.frame[i] = x * self.window[i];
        }
        self.frame[n..].fill(0.0);
        let energy_db = 10.0 * (energy / n as f32 + 1e-12).log10();
        let _ = self.fft.process_with_scratch(&mut self.frame, &mut self.spectrum, &mut self.scratch_f);
        for (p, c) in self.power.iter_mut().zip(&self.spectrum) {
            *p = c.norm_sqr();
        }

        // Spectral features
        let total = self.band(80.0, 12_000.0) + 1e-20;
        let mid = self.band(800.0, 5_000.0) / total;
        let high = self.band(5_000.0, 12_000.0) / total;
        let low = self.band(80.0, 300.0) / total;
        let bin = self.sr / (2 * n) as f32;
        let (a, b) = ((300.0 / bin) as usize, ((8_000.0 / bin) as usize).min(n));
        let (mut log_sum, mut lin_sum) = (0.0f64, 0.0f64);
        for &p in &self.power[a..b] {
            let p = p as f64 + 1e-20;
            log_sum += p.ln();
            lin_sum += p;
        }
        let count = (b - a) as f64;
        let flatness = ((log_sum / count).exp() / (lin_sum / count)) as f32;

        // Pitch: the autocorrelation is the inverse FFT of the power spectrum
        for (c, &p) in self.spectrum.iter_mut().zip(&self.power) {
            *c = Complex32::new(p, 0.0);
        }
        let _ = self.ifft.process_with_scratch(&mut self.spectrum, &mut self.ac, &mut self.scratch_i);
        let r0 = self.ac[0].max(1e-20);
        let (lag_lo, lag_hi) = ((0.002 * self.sr) as usize, ((0.014 * self.sr) as usize).min(n * 3 / 4));
        let mut voicing = 0.0f32;
        for l in lag_lo..lag_hi {
            let v = (self.ac[l] / r0) / (self.window_ac[l] / self.window_ac[0]);
            voicing = voicing.max(v);
        }
        let voicing = voicing.min(1.0);

        let f = ((flatness - 0.08) / 0.30).clamp(0.0, 1.0);
        let u = ((0.75 - voicing) / 0.45).clamp(0.0, 1.0);
        let m = ((mid - 0.2) / 0.4).clamp(0.0, 1.0);
        let l = (1.0 - low / 0.3).clamp(0.0, 1.0);
        let sibilance = ((high - 0.6) / 0.25).clamp(0.0, 1.0);
        // Being noise (flat and unpitched) is what counts; the spectral shape refines it
        let mut raw = (0.5 * f + 0.5 * u) * (0.6 + 0.25 * m + 0.15 * l) * (1.0 - 0.7 * sibilance);
        // Near silence there is nothing to judge
        raw *= ((energy_db + 85.0) / 10.0).clamp(0.0, 1.0);
        self.rating += (100.0 * raw - self.rating) * self.smooth;
        Analysis { rating: self.rating, energy_db }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use craft_dsp::filter::Svf;

    pub const SR: f32 = 48_000.0;

    pub struct Noise(u32);

    impl Noise {
        pub fn new(seed: u32) -> Self {
            Self(seed.max(1))
        }

        pub fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
        }
    }

    /// A sung vowel: a 150 Hz pulse train through two formants.
    pub fn vowel(n: usize, amp: f32) -> Vec<f32> {
        let mut f1 = Svf::new(700.0, 5.0, SR);
        let mut f2 = Svf::new(1200.0, 6.0, SR);
        let mut lp = Svf::new(3000.0, 0.7, SR);
        let period = (SR / 150.0) as usize;
        let raw: Vec<f32> = (0..n).map(|i| if i % period == 0 { 1.0 } else { 0.0 }).map(|x| lp.lowpass(f1.process(x).band * 1.0 + f2.process(x).band * 0.6) + 0.02 * x).collect();
        normalize(raw, amp)
    }

    /// An inhale: band-limited noise.
    pub fn breath(n: usize, amp: f32, seed: u32) -> Vec<f32> {
        let mut noise = Noise::new(seed);
        let mut hp = Svf::new(700.0, 0.7, SR);
        let mut lp = Svf::new(4500.0, 0.7, SR);
        normalize((0..n).map(|_| lp.lowpass(hp.highpass(noise.next()))).collect(), amp)
    }

    /// An "s": noise above 5 kHz.
    pub fn sibilant(n: usize, amp: f32) -> Vec<f32> {
        let mut noise = Noise::new(99);
        let mut hp = Svf::new(6000.0, 0.7, SR);
        let mut hp2 = Svf::new(6000.0, 0.7, SR);
        normalize((0..n).map(|_| hp2.highpass(hp.highpass(noise.next()))).collect(), amp)
    }

    /// Scales to an RMS of `amp`.
    fn normalize(x: Vec<f32>, amp: f32) -> Vec<f32> {
        let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt().max(1e-12);
        x.into_iter().map(|v| v * amp / rms).collect()
    }

    fn mean_rating(x: &[f32]) -> f32 {
        let mut d = Detector::new(SR);
        let results: Vec<f32> = x.iter().filter_map(|&s| d.push(s)).map(|a| a.rating).collect();
        let tail = &results[results.len() / 2..];
        tail.iter().sum::<f32>() / tail.len() as f32
    }

    #[test]
    fn breaths_rate_high_voice_and_sibilants_low() {
        let n = 24_000;
        let v = mean_rating(&vowel(n, 0.2));
        let b = mean_rating(&breath(n, 0.01, 7));
        let s = mean_rating(&sibilant(n, 0.05));
        assert!(b > 60.0, "breath {b}");
        eprintln!("ratings: breath {b:.1}, vowel {v:.1}, sibilant {s:.1}");
        assert!(v < 15.0, "vowel {v}");
        assert!(s < 45.0, "sibilant {s}");
    }

    #[test]
    fn energy_is_rms() {
        let mut d = Detector::new(SR);
        let x = breath(24_000, 0.1, 3);
        let last = x.iter().filter_map(|&s| d.push(s)).last().unwrap();
        assert!((last.energy_db + 20.0).abs() < 1.5, "{}", last.energy_db);
    }
}
