//! FFT spectrum analysis on the GUI thread.

/// How an [Analyzer] computes and smooths its spectrum.
#[derive(Debug, Clone, Copy)]
pub struct AnalysisSettings {
    /// FFT size, 1024 to 8192.
    pub resolution: usize,
    /// Release speed index: 0 = very slow ... 4 = very fast.
    pub speed: usize,
    /// Spectrum tilt in dB/oct around 1 kHz.
    pub tilt: f32,
    /// Hold the maximum instead of decaying.
    pub freeze: bool,
}

use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use rtrb::Consumer;
use std::f32::consts::PI;
use std::sync::Arc;

const MAX_FFT: usize = 8192;
/// Release speeds in dB per second, from very slow to very fast.
const RELEASE_DB_PER_SEC: [f32; 5] = [12.0, 25.0, 50.0, 100.0, 200.0];
const FLOOR_DB: f32 = -150.0;

pub struct Analyzer {
    ring: Vec<f32>,
    write: usize,
    fresh: usize,
    size: usize,
    fft: Option<Arc<dyn RealToComplex<f32>>>,
    window: Vec<f32>,
    window_gain: f32,
    input: Vec<f32>,
    output: Vec<Complex32>,
    /// Smoothed level per FFT bin, in dB.
    pub bins: Vec<f32>,
    pub active: bool,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            ring: vec![0.0; MAX_FFT],
            write: 0,
            fresh: 0,
            size: 0,
            fft: None,
            window: Vec::new(),
            window_gain: 1.0,
            input: Vec::new(),
            output: Vec::new(),
            bins: Vec::new(),
            active: false,
        }
    }
}

impl Analyzer {
    fn configure(&mut self, size: usize) {
        if self.size == size {
            return;
        }
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(size);
        self.input = fft.make_input_vec();
        self.output = fft.make_output_vec();
        self.fft = Some(fft);
        self.window = (0..size)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / size as f32).cos())
            .collect();
        // Scale so a full-scale sine reads 0 dB
        self.window_gain = 2.0 / self.window.iter().sum::<f32>();
        self.bins = vec![FLOOR_DB; size / 2 + 1];
        self.size = size;
    }

    /// Drains newly produced samples.
    pub fn feed(&mut self, consumer: &mut Consumer<f32>) {
        let available = consumer.slots();
        if let Ok(chunk) = consumer.read_chunk(available) {
            for x in chunk {
                self.ring[self.write] = x;
                self.write = (self.write + 1) % MAX_FFT;
                self.fresh += 1;
            }
        }
        self.active = self.fresh > 0 || self.active;
    }

    /// Computes a new spectrum if there is new audio, applying release smoothing over `dt`.
    pub fn update(&mut self, settings: &AnalysisSettings, sample_rate: f32, dt: f32) {
        self.configure(settings.resolution.clamp(1024, MAX_FFT));
        let release = RELEASE_DB_PER_SEC[settings.speed.min(4)] * dt;

        if self.fresh == 0 {
            if !settings.freeze {
                self.bins.iter_mut().for_each(|b| *b = (*b - release).max(FLOOR_DB));
            }
            return;
        }
        self.fresh = 0;

        let n = self.size;
        let start = (self.write + MAX_FFT - n) % MAX_FFT;
        for i in 0..n {
            self.input[i] = self.ring[(start + i) % MAX_FFT] * self.window[i];
        }
        let Some(fft) = &self.fft else { return };
        if fft.process(&mut self.input, &mut self.output).is_err() {
            return;
        }

        let bin_hz = sample_rate / n as f32;
        for (k, (bin, c)) in self.bins.iter_mut().zip(&self.output).enumerate() {
            let mag = c.norm() * self.window_gain;
            let freq = (k as f32 * bin_hz).max(1.0);
            let db = 20.0 * (mag + 1e-12).log10() + settings.tilt * (freq / 1000.0).log2();
            *bin = if settings.freeze {
                bin.max(db)
            } else {
                db.max(*bin - release)
            };
        }
    }

    /// Whether the spectrum has fully decayed, so no more animation frames are needed.
    pub fn is_idle(&self) -> bool {
        self.fresh == 0 && self.bins.iter().all(|&b| b <= FLOOR_DB + 0.5)
    }

    /// Level at `freq`, interpolating between bins for low frequencies and taking the maximum
    /// over `[freq, freq_hi]` where many bins share one pixel.
    pub fn level_at(&self, freq: f64, freq_hi: f64, sample_rate: f32) -> f32 {
        if self.bins.len() < 2 {
            return FLOOR_DB;
        }
        let bin_hz = sample_rate as f64 / self.size as f64;
        let last = (self.bins.len() - 1) as f64;
        let a = (freq / bin_hz).clamp(0.0, last);
        let b = (freq_hi / bin_hz).clamp(0.0, last);
        if b - a > 1.0 {
            self.bins[a.ceil() as usize..=b.floor() as usize]
                .iter()
                .fold(FLOOR_DB, |m, &v| m.max(v))
        } else {
            let i = a.floor() as usize;
            let t = (a - i as f64) as f32;
            let next = self.bins[(i + 1).min(self.bins.len() - 1)];
            self.bins[i] * (1.0 - t) + next * t
        }
    }
}
