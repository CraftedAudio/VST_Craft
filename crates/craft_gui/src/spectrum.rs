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
    scratch: Vec<Complex32>,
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
            scratch: Vec::new(),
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
        self.scratch = fft.make_scratch_vec();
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

    /// Computes a new spectrum if there is new audio, applying attack/release smoothing over `dt`.
    pub fn update(&mut self, settings: &AnalysisSettings, sample_rate: f32, dt: f32) {
        self.configure(settings.resolution.clamp(1024, MAX_FFT));
        let release = RELEASE_DB_PER_SEC[settings.speed.min(4)] * dt;

        if self.fresh == 0 {
            if !settings.freeze {
                for b in &mut self.bins {
                    *b = (*b - release).max(FLOOR_DB);
                }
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
        if fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
            .is_err()
        {
            return;
        }

        let alpha_att = if dt <= 0.0 {
            1.0
        } else {
            1.0 - (-dt.min(0.1) / 0.015).exp()
        };
        let bin_hz = sample_rate / n as f32;
        for (k, (bin, c)) in self.bins.iter_mut().zip(&self.output).enumerate() {
            let mag = c.norm() * self.window_gain;
            let freq = (k as f32 * bin_hz).max(1.0);
            let db = 20.0 * (mag + 1e-12).log10() + settings.tilt * (freq / 1000.0).log2();
            *bin = if settings.freeze {
                bin.max(db)
            } else if db > *bin {
                let floor = (*bin).max(db - 36.0);
                floor + (db - floor) * alpha_att
            } else {
                db.max(*bin - release)
            };
        }
    }

    /// Whether the spectrum has fully decayed, so no more animation frames are needed.
    pub fn is_idle(&self) -> bool {
        self.fresh == 0 && self.bins.iter().all(|&b| b <= FLOOR_DB + 0.5)
    }

    /// Monotone cubic Hermite interpolation across bins at continuous bin index `c`.
    fn cubic_bin_db(&self, c: f64) -> f32 {
        let len = self.bins.len();
        let i = (c.floor() as usize).min(len - 2);
        let t = (c - i as f64).clamp(0.0, 1.0) as f32;
        let y0 = self.bins[i.saturating_sub(1)];
        let y1 = self.bins[i];
        let y2 = self.bins[i + 1];
        let y3 = self.bins[(i + 2).min(len - 1)];

        let d0 = y1 - y0;
        let d1 = y2 - y1;
        let d2 = y3 - y2;
        let m1 = if i == 0 {
            d1
        } else if d0 * d1 > 0.0 {
            2.0 * d0 * d1 / (d0 + d1)
        } else {
            0.0
        };
        let m2 = if i + 2 >= len {
            d1
        } else if d1 * d2 > 0.0 {
            2.0 * d1 * d2 / (d1 + d2)
        } else {
            0.0
        };

        let t2 = t * t;
        let t3 = t2 * t;
        let val = (2.0 * t3 - 3.0 * t2 + 1.0) * y1
            + (t3 - 2.0 * t2 + t) * m1
            + (-2.0 * t3 + 3.0 * t2) * y2
            + (t3 - t2) * m2;
        val.max(FLOOR_DB)
    }

    /// Raised-cosine tapered peak in dB above the continuous edge baseline so peaks have smooth
    /// rounded shoulders while preserving exact `0 dB` sine peaks and flat broadband response.
    fn tapered_peak_db(&self, c: f64, hw: f64) -> f32 {
        let hw = hw.max(1.0);
        let last = (self.bins.len() - 1) as f64;
        let base = self
            .cubic_bin_db((c - hw).max(0.0))
            .min(self.cubic_bin_db((c + hw).min(last)));
        let k_lo = (c - hw).floor().max(0.0) as usize;
        let k_hi = ((c + hw).ceil() as usize).min(self.bins.len() - 1);
        let skirt = (hw - 0.5).max(0.5);
        let mut peak_above = 0.0f32;
        for k in k_lo..=k_hi {
            let d = (k as f64 - c).abs();
            let w = if d <= 0.5 {
                1.0
            } else if d >= hw {
                0.0
            } else {
                let u = ((d - 0.5) / skirt).clamp(0.0, 1.0) as f32;
                0.5 + 0.5 * (PI * u).cos()
            };
            peak_above = peak_above.max((self.bins[k] - base).max(0.0) * w);
        }
        (base + peak_above).max(FLOOR_DB)
    }

    /// Smooth level at `[freq, freq_hi]`: monotone cubic across sparse low bins, raised-cosine
    /// tapered peak where multiple bins fall inside a pixel, blended cleanly across the transition.
    pub fn level_at(&self, freq: f64, freq_hi: f64, sample_rate: f32) -> f32 {
        if self.bins.len() < 2 {
            return FLOOR_DB;
        }
        let bin_hz = sample_rate as f64 / self.size as f64;
        let last = (self.bins.len() - 1) as f64;
        let a = (freq / bin_hz).clamp(0.0, last);
        let b = (freq_hi / bin_hz).clamp(0.0, last);
        let c = 0.5 * (a + b);
        let hw = (0.5 * (b - a)).max(0.025 * c);

        if hw <= 0.8 {
            self.cubic_bin_db(c)
        } else if hw >= 1.6 {
            self.tapered_peak_db(c, hw)
        } else {
            let mix = ((hw - 0.8) / 0.8) as f32;
            let c_db = self.cubic_bin_db(c);
            let t_db = self.tapered_peak_db(c, hw);
            c_db + (t_db - c_db) * mix
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;

    fn analyze_sine(freq: f32, sr: f32) -> Analyzer {
        let mut a = Analyzer::default();
        let (mut p, mut c) = RingBuffer::new(16384);
        let settings = AnalysisSettings {
            resolution: 4096,
            speed: 2,
            tilt: 0.0,
            freeze: true,
        };
        for frame in 0..8 {
            for n in 0..1024 {
                let i = frame * 1024 + n;
                let s = (2.0 * PI * freq * i as f32 / sr).sin();
                let _ = p.push(s);
            }
            a.feed(&mut c);
            a.update(&settings, sr, 0.02);
        }
        a
    }

    #[test]
    fn sine_reads_near_zero_db_low_and_high() {
        let sr = 48_000.0;
        let low = analyze_sine(100.0, sr);
        let low_db = low.level_at(99.0, 101.0, sr);
        // 100 Hz falls halfway between bins 8 and 9 (~ -1.4 dB Hann scalloping loss).
        assert!(low_db > -1.8 && low_db < 0.2, "100 Hz full-scale sine read {low_db} dB");

        let high = analyze_sine(10_000.0, sr);
        let high_db = high.level_at(9_900.0, 10_100.0, sr);
        assert!(high_db > -1.8 && high_db < 0.2, "10 kHz full-scale sine read {high_db} dB");
    }

    #[test]
    fn flat_spectrum_stays_flat_across_frequency() {
        let mut a = Analyzer::default();
        a.configure(4096);
        a.bins.fill(-20.0);
        let sr = 48_000.0;
        for k in 0..400 {
            let f0 = 20.0 * (20_000.0f64 / 20.0).powf(k as f64 / 400.0);
            let f1 = 20.0 * (20_000.0f64 / 20.0).powf((k + 1) as f64 / 400.0);
            let db = a.level_at(f0, f1, sr);
            assert!((db + 20.0).abs() < 0.1, "at {f0:.1} Hz read {db} dB");
        }
    }

    #[test]
    fn level_at_is_continuous_across_bin_boundaries() {
        let sr = 48_000.0;
        let mut a = Analyzer::default();
        a.configure(4096);
        // Realistic broadband floor with a sharp narrow resonance peak at bin 213 (~2.5 kHz)
        for (k, b) in a.bins.iter_mut().enumerate() {
            let peak = if (k as isize - 213).abs() <= 1 {
                12.0 * (1.0 - (k as f32 - 213.0).abs() * 0.4)
            } else {
                0.0
            };
            *b = -30.0 + peak;
        }
        let cols = 950;
        let mut prev = a.level_at(20.0, 20.3, sr);
        let mut max_step = 0.0f32;
        for k in 1..cols {
            let f0 = 20.0 * (20_000.0f64 / 20.0).powf(k as f64 / cols as f64);
            let f1 = 20.0 * (20_000.0f64 / 20.0).powf((k + 1) as f64 / cols as f64);
            let cur = a.level_at(f0, f1, sr);
            if f0 > 1200.0 && f0 < 5000.0 {
                max_step = max_step.max((cur - prev).abs());
            }
            prev = cur;
        }
        assert!(max_step < 5.5, "abrupt bin step near 2.5 kHz: {max_step} dB/px");
    }
}
