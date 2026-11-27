//! Analysis on the editor thread, fed by the audio thread's streams: spectra, vectorscope,
//! correlation, traces, scopes, the long-term tonal balance, and the navigator's capture.

use crate::shared::{Streams, TraceFrame};
use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;

const MAX_FFT: usize = 8192;
const FLOOR: f32 = -150.0;

/// A smoothed FFT spectrum of a mono signal.
pub struct Spectrum {
    ring: Vec<f32>,
    write: usize,
    fresh: usize,
    size: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    gain: f32,
    input: Vec<f32>,
    output: Vec<Complex32>,
    /// Smoothed level per bin (dB).
    pub bins: Vec<f32>,
    /// Peak hold per bin (dB).
    pub peak: Vec<f32>,
    peak_age: Vec<f32>,
    /// Long-term average power per bin.
    pub average: Vec<f32>,
}

impl Spectrum {
    pub fn new(size: usize) -> Self {
        let size = size.clamp(1024, MAX_FFT);
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(size);
        let window: Vec<f32> = (0..size).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / size as f32).cos()).collect();
        let gain = 2.0 / window.iter().sum::<f32>();
        Self {
            ring: vec![0.0; MAX_FFT],
            write: 0,
            fresh: 0,
            size,
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            fft,
            window,
            gain,
            bins: vec![FLOOR; size / 2 + 1],
            peak: vec![FLOOR; size / 2 + 1],
            peak_age: vec![0.0; size / 2 + 1],
            average: vec![0.0; size / 2 + 1],
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.ring[self.write] = x;
        self.write = (self.write + 1) % MAX_FFT;
        self.fresh += 1;
    }

    /// Recomputes when new audio arrived. `release_db_s` sets how fast the display falls,
    /// `avg_coef` how fast the long-term average follows (0..1 per update).
    pub fn update(&mut self, dt: f32, release_db_s: f32, hold_s: f32, avg_coef: f32) {
        let release = release_db_s * dt;
        if self.fresh == 0 {
            self.bins.iter_mut().for_each(|b| *b = (*b - release).max(FLOOR));
            return;
        }
        self.fresh = 0;
        let n = self.size;
        let start = (self.write + MAX_FFT - n) % MAX_FFT;
        for i in 0..n {
            self.input[i] = self.ring[(start + i) % MAX_FFT] * self.window[i];
        }
        if self.fft.process(&mut self.input, &mut self.output).is_err() {
            return;
        }
        for k in 0..self.bins.len() {
            let p = (self.output[k].norm() * self.gain).powi(2);
            let db = 10.0 * (p + 1e-24).log10();
            self.bins[k] = db.max(self.bins[k] - release);
            self.average[k] += (p - self.average[k]) * avg_coef;
            if db >= self.peak[k] {
                self.peak[k] = db;
                self.peak_age[k] = 0.0;
            } else {
                self.peak_age[k] += dt;
                if self.peak_age[k] > hold_s {
                    self.peak[k] = (self.peak[k] - 20.0 * dt).max(db);
                }
            }
        }
    }

    pub fn is_idle(&self) -> bool {
        self.fresh == 0 && self.bins.iter().all(|&b| b <= FLOOR + 1.0)
    }

    /// Level (dB) between two frequencies: the maximum over the bins, interpolated when
    /// narrower than a bin.
    pub fn level(&self, data: &[f32], f0: f64, f1: f64, sr: f32) -> f32 {
        let bin_hz = sr as f64 / self.size as f64;
        let last = (data.len() - 1) as f64;
        let a = (f0 / bin_hz).clamp(0.0, last);
        let b = (f1 / bin_hz).clamp(0.0, last);
        if b - a > 1.0 {
            data[a.ceil() as usize..=b.floor() as usize].iter().fold(FLOOR, |m, &v| m.max(v))
        } else {
            let i = a.floor() as usize;
            let t = (a - i as f64) as f32;
            data[i] * (1.0 - t) + data[(i + 1).min(data.len() - 1)] * t
        }
    }
}

/// Everything the displays read.
pub struct Analysis {
    pub input: Spectrum,
    pub output: Spectrum,
    pub mid: Spectrum,
    pub side: Spectrum,
    pub harmonics: Spectrum,
    pub scope: VecDeque<[f32; 2]>,
    pub correlation: f32,
    pub balance: f32,
    pub correlation_history: VecDeque<f32>,
    pub traces: VecDeque<TraceFrame>,
    pub bass_scope: VecDeque<f32>,
    pub restore: VecDeque<[f32; 2]>,
    pub capture: Option<(Vec<f32>, Vec<f32>)>,
    corr_acc: [f64; 3],
    corr_count: usize,
    bass_decim: usize,
    restore_decim: usize,
}

pub const TRACE_LEN: usize = 1400;
pub const SCOPE_POINTS: usize = 2048;

impl Default for Analysis {
    fn default() -> Self {
        Self::new(4096)
    }
}

impl Analysis {
    pub fn new(resolution: usize) -> Self {
        Self {
            input: Spectrum::new(resolution),
            output: Spectrum::new(resolution),
            mid: Spectrum::new(4096),
            side: Spectrum::new(4096),
            harmonics: Spectrum::new(4096),
            scope: VecDeque::with_capacity(SCOPE_POINTS),
            correlation: 1.0,
            balance: 0.0,
            correlation_history: VecDeque::with_capacity(TRACE_LEN),
            traces: VecDeque::with_capacity(TRACE_LEN),
            bass_scope: VecDeque::with_capacity(4096),
            restore: VecDeque::with_capacity(4096),
            capture: None,
            corr_acc: [0.0; 3],
            corr_count: 0,
            bass_decim: 0,
            restore_decim: 0,
        }
    }

    /// Drains the streams.
    pub fn pull(&mut self, s: &mut Streams, sr: f32) {
        let n = s.input.slots();
        if let Ok(chunk) = s.input.read_chunk(n) {
            for [l, r] in chunk {
                self.input.push((l + r) * 0.5);
            }
        }
        let n = s.output.slots();
        if let Ok(chunk) = s.output.read_chunk(n) {
            for [l, r] in chunk {
                self.output.push((l + r) * 0.5);
                self.mid.push((l + r) * 0.5);
                self.side.push((l - r) * 0.5);
                if self.scope.len() == SCOPE_POINTS {
                    self.scope.pop_front();
                }
                self.scope.push_back([l, r]);
                self.corr_acc[0] += (l * r) as f64;
                self.corr_acc[1] += (l * l) as f64;
                self.corr_acc[2] += (r * r) as f64;
                self.corr_count += 1;
                // About 100 correlation values a second
                if self.corr_count >= (sr / 100.0) as usize {
                    let [lr, ll, rr] = self.corr_acc;
                    let c = if ll * rr > 1e-14 { (lr / (ll * rr).sqrt()) as f32 } else { 1.0 };
                    self.correlation += (c - self.correlation) * 0.2;
                    let bal = if ll + rr > 1e-14 { ((rr - ll) / (ll + rr)) as f32 } else { 0.0 };
                    self.balance += (bal - self.balance) * 0.2;
                    if self.correlation_history.len() == TRACE_LEN {
                        self.correlation_history.pop_front();
                    }
                    self.correlation_history.push_back(c);
                    self.corr_acc = [0.0; 3];
                    self.corr_count = 0;
                }
            }
        }
        let n = s.harmonics.slots();
        if let Ok(chunk) = s.harmonics.read_chunk(n) {
            for x in chunk {
                self.harmonics.push(x);
            }
        }
        let n = s.traces.slots();
        if let Ok(chunk) = s.traces.read_chunk(n) {
            for f in chunk {
                if self.traces.len() == TRACE_LEN {
                    self.traces.pop_front();
                }
                self.traces.push_back(f);
            }
        }
        // Scopes: decimated so a few seconds fit
        let n = s.scope.slots();
        if let Ok(chunk) = s.scope.read_chunk(n) {
            let bass_every = (sr / 4000.0).max(1.0) as usize;
            let restore_every = (sr / 1000.0).max(1.0) as usize;
            for [a, b] in chunk {
                self.bass_decim += 1;
                if self.bass_decim >= bass_every {
                    self.bass_decim = 0;
                    if self.bass_scope.len() == 4000 {
                        self.bass_scope.pop_front();
                    }
                    self.bass_scope.push_back(a);
                }
                self.restore_decim += 1;
                if self.restore_decim >= restore_every {
                    self.restore_decim = 0;
                    if self.restore.len() == 3000 {
                        self.restore.pop_front();
                    }
                    self.restore.push_back([a, b]);
                }
            }
        }
        let n = s.capture.slots();
        if let Ok(chunk) = s.capture.read_chunk(n) {
            if let Some((l, r)) = &mut self.capture {
                for [a, b] in chunk {
                    l.push(a);
                    r.push(b);
                }
            } else {
                chunk.commit_all();
            }
        }
    }

    pub fn update(&mut self, dt: f32, speed: u8) {
        let release = [10.0, 24.0, 48.0, 96.0, 200.0][(speed as usize).min(4)];
        self.input.update(dt, release, 1.5, 0.01);
        self.output.update(dt, release, 1.5, 0.01);
        self.mid.update(dt, release, 1.0, 0.02);
        self.side.update(dt, release, 1.0, 0.02);
        self.harmonics.update(dt, release, 1.0, 0.02);
    }

    pub fn is_idle(&self) -> bool {
        self.output.is_idle() && self.input.is_idle()
    }

    /// The output's long-term tonal balance in third octaves (normalized like the targets).
    pub fn tonal_balance(&self, sr: f32) -> [f32; 31] {
        let s = &self.output;
        let bin_hz = sr / s.size() as f32;
        let mut t = [0.0f32; 31];
        for (i, &f) in nucleon_dsp::targets::THIRD_OCTAVES.iter().enumerate() {
            let (lo, hi) = (f / 2f32.powf(1.0 / 6.0), f * 2f32.powf(1.0 / 6.0));
            let a = ((lo / bin_hz).ceil() as usize).max(1);
            let b = ((hi / bin_hz).floor() as usize).min(s.average.len() - 1);
            let p: f32 = if b >= a { s.average[a..=b].iter().sum() } else { s.average[(f / bin_hz) as usize % s.average.len()] * ((hi - lo) / bin_hz) };
            t[i] = 10.0 * (p + 1e-20).log10();
        }
        nucleon_dsp::targets::normalize(&mut t);
        t
    }
}
