//! The Match EQ module: captures the long-term spectrum of a reference and of the track being
//! worked on, and applies the difference as a high-resolution linear-phase EQ.
//!
//! Snapshots are averaged power spectra (8192-point FFTs, so the match has thousands of
//! points), stored on a fixed log-frequency grid. The matched curve is their difference with
//! the overall level removed (a match changes tone, not loudness), smoothed by Smoothing,
//! scaled by Amount and faded out beyond the low and high cutoffs. The FIR is designed from
//! the curve on its own frequency grid, so narrow details survive.

use crate::channels::{ChannelMode, Router};
use crate::fir::{FirDesigner, PartitionedFir};
use crate::stft::Stft;
use crate::util::MAX_BLOCK;
use craft_dsp::eqfit::{grid_freq, match_target, power_to_grid, smooth, GRID_MAX, GRID_MIN, GRID_POINTS};
use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use std::sync::Arc;

pub const ANALYSIS_SIZE: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snapshot {
    Reference,
    ApplyTo,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchLane {
    /// 0..1
    pub amount: f32,
    /// 0..1 (0 = every detail, 1 = very broad).
    pub smoothing: f32,
    pub low_cut: f32,
    pub high_cut: f32,
}

impl Default for MatchLane {
    fn default() -> Self {
        Self { amount: 0.5, smoothing: 0.3, low_cut: 20.0, high_cut: 20_000.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchSettings {
    pub mode: ChannelMode,
    pub lanes: [MatchLane; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
    /// The snapshot being captured right now.
    pub capture: Option<Snapshot>,
}

impl Default for MatchSettings {
    fn default() -> Self {
        Self { mode: ChannelMode::Stereo, lanes: [MatchLane::default(); 2], lane_on: [true; 2], solo_lane: None, capture: None }
    }
}

/// A captured spectrum on the eqfit grid (dB), per lane.
pub type Curve = Vec<f32>;

/// The matched EQ curve (dB on the eqfit grid) for two snapshots and a lane's settings.
pub fn matched_curve(reference: &[f32], apply_to: &[f32], lane: &MatchLane) -> Vec<f32> {
    if reference.len() != GRID_POINTS || apply_to.len() != GRID_POINTS {
        return vec![0.0; GRID_POINTS];
    }
    let raw = match_target(apply_to, reference);
    let oct = 1.0 / 24.0 + lane.smoothing.clamp(0.0, 1.0) as f64 * 2.0;
    let smoothed = smooth(&raw, oct);
    let (lo, hi) = (lane.low_cut.min(lane.high_cut), lane.high_cut.max(lane.low_cut));
    smoothed
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let f = grid_freq(i) as f32;
            let w = crate::spectral::region_weight(f, lo, hi);
            v * lane.amount.clamp(0.0, 1.0) * w
        })
        .collect()
}

/// Value of a grid curve at any frequency.
pub fn curve_at(curve: &[f32], freq: f64) -> f32 {
    let f = freq.clamp(GRID_MIN, GRID_MAX);
    let pos = (f / GRID_MIN).ln() / (GRID_MAX / GRID_MIN).ln() * (GRID_POINTS - 1) as f64;
    let i = (pos.floor() as usize).min(GRID_POINTS - 2);
    let t = (pos - i as f64) as f32;
    curve[i] + (curve[i + 1] - curve[i]) * t
}

struct Capture {
    ring: Vec<f32>,
    pos: usize,
    count: usize,
    sum: Vec<f64>,
    frames: usize,
}

pub struct MatchEq {
    sr: f32,
    settings: MatchSettings,
    router: Router,
    fir: [PartitionedFir; 2],
    designer: FirDesigner,
    ir: Vec<f32>,
    fir_len: usize,
    /// The curve (dB, eqfit grid) each lane's FIR is built from.
    curves: [Vec<f32>; 2],
    pending: [bool; 2],
    // Snapshot analysis (per lane)
    fft: Arc<dyn RealToComplex<f32>>,
    frame: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    window: Vec<f32>,
    capture: [Capture; 2],
    capturing: Option<Snapshot>,
    /// The last finished snapshot: which one, and the averaged power spectrum per lane
    /// ([ANALYSIS_SIZE] / 2 + 1 bins; convert with [snapshot_curve] off the audio thread).
    pub finished: Option<Snapshot>,
    pub snapshot: [Vec<f32>; 2],
}

/// Converts a finished snapshot's power spectrum to a curve (allocates: not for the audio thread).
pub fn snapshot_curve(power: &[f32], sample_rate: f32) -> Curve {
    power_to_grid(power, sample_rate as f64, ANALYSIS_SIZE)
}

impl MatchEq {
    pub fn new(sample_rate: f32) -> Self {
        let fir_len = Stft::size_for(8192, sample_rate);
        let partition = Stft::size_for(512, sample_rate);
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(ANALYSIS_SIZE);
        let cap = || Capture { ring: vec![0.0; ANALYSIS_SIZE], pos: 0, count: 0, sum: vec![0.0; ANALYSIS_SIZE / 2 + 1], frames: 0 };
        Self {
            sr: sample_rate,
            settings: MatchSettings::default(),
            router: Router::new(sample_rate),
            fir: [PartitionedFir::new(partition, fir_len, 2), PartitionedFir::new(partition, fir_len, 2)],
            designer: FirDesigner::new(fir_len),
            ir: vec![0.0; fir_len],
            fir_len,
            curves: [vec![0.0; GRID_POINTS], vec![0.0; GRID_POINTS]],
            pending: [true; 2],
            scratch: fft.make_scratch_vec(),
            frame: vec![0.0; ANALYSIS_SIZE],
            spectrum: vec![Complex32::default(); ANALYSIS_SIZE / 2 + 1],
            window: (0..ANALYSIS_SIZE).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / ANALYSIS_SIZE as f32).cos()).collect(),
            fft,
            capture: [cap(), cap()],
            capturing: None,
            finished: None,
            snapshot: [vec![0.0; ANALYSIS_SIZE / 2 + 1], vec![0.0; ANALYSIS_SIZE / 2 + 1]],
        }
    }

    pub fn latency(&self) -> usize {
        self.fir_len / 2 + self.fir[0].partition()
    }

    pub fn reset(&mut self) {
        self.router.reset();
        self.fir.iter_mut().for_each(PartitionedFir::reset);
    }

    pub fn set(&mut self, s: &MatchSettings) {
        if s.mode != self.settings.mode {
            self.reset();
        }
        // Starting or stopping a capture
        if s.capture != self.capturing {
            if let Some(kind) = self.capturing {
                if self.capture[0].frames > 0 {
                    for lane in 0..2 {
                        let c = &self.capture[lane];
                        let frames = c.frames.max(1) as f64;
                        for (o, v) in self.snapshot[lane].iter_mut().zip(&c.sum) {
                            *o = (*v / frames) as f32;
                        }
                    }
                    self.finished = Some(kind);
                }
            }
            for c in &mut self.capture {
                c.sum.fill(0.0);
                c.frames = 0;
                c.count = 0;
            }
            self.capturing = s.capture;
        }
        self.settings = *s;
    }

    /// Sets the curve (dB on the eqfit grid) a lane applies.
    pub fn set_curve(&mut self, lane: usize, curve: &[f32]) {
        if curve.len() == GRID_POINTS && self.curves[lane] != curve {
            self.curves[lane].copy_from_slice(curve);
            self.pending[lane] = true;
        }
    }

    fn design(&mut self, lane: usize) -> bool {
        let bins = self.designer.bins();
        let bin_hz = self.sr as f64 / self.fir_len as f64;
        let on = self.settings.lane_on[lane];
        for k in 0..bins {
            let db = if on { curve_at(&self.curves[lane], (k as f64 * bin_hz).max(1.0)) } else { 0.0 };
            self.designer.spectrum[k] = Complex32::new(10f32.powf(db / 20.0), 0.0);
        }
        self.designer.to_time(true);
        self.ir.copy_from_slice(&self.designer.time);
        self.fir[lane].set_ir(&self.ir)
    }

    fn analyze(&mut self, lane: usize, l: &[f32], r: Option<&[f32]>) {
        let hop = ANALYSIS_SIZE / 2;
        for i in 0..l.len() {
            let c = &mut self.capture[lane];
            let x = match r {
                Some(r) => (l[i] + r[i]) * 0.5,
                None => l[i],
            };
            c.ring[c.pos] = x;
            c.pos = (c.pos + 1) % ANALYSIS_SIZE;
            c.count += 1;
            if c.count >= hop {
                c.count = 0;
                for j in 0..ANALYSIS_SIZE {
                    self.frame[j] = c.ring[(c.pos + j) % ANALYSIS_SIZE] * self.window[j];
                }
                let _ = self.fft.process_with_scratch(&mut self.frame, &mut self.spectrum, &mut self.scratch);
                let c = &mut self.capture[lane];
                let energy: f32 = self.spectrum.iter().map(|v| v.norm_sqr()).sum();
                // Silence doesn't count toward the average
                if energy > 1e-6 {
                    for (s, v) in c.sum.iter_mut().zip(&self.spectrum) {
                        *s += v.norm_sqr() as f64;
                    }
                    c.frames += 1;
                }
            }
        }
    }

    /// Frames averaged into the snapshot being captured (lane 0).
    pub fn capture_frames(&self) -> usize {
        self.capture[0].frames
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        for lane in 0..s.mode.lanes() {
            if self.capturing.is_some() {
                self.analyze_lane(lane, chans, n);
            }
            if self.pending[lane] && !self.fir[lane].is_busy() && self.design(lane) {
                self.pending[lane] = false;
            }
            let [a, b] = self.router.lane(lane);
            if chans == 2 {
                self.fir[lane].process(&mut [&mut a[..n], &mut b[..n]]);
            } else {
                self.fir[lane].process(&mut [&mut a[..n]]);
            }
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
    }

    /// Captures from the lane signal (copied to the stack so the analysis can borrow `self`).
    fn analyze_lane(&mut self, lane: usize, chans: usize, n: usize) {
        let mut tmp_l = [0.0f32; MAX_BLOCK];
        let mut tmp_r = [0.0f32; MAX_BLOCK];
        {
            let [a, b] = self.router.lane(lane);
            tmp_l[..n].copy_from_slice(&a[..n]);
            tmp_r[..n].copy_from_slice(&b[..n]);
        }
        if chans == 2 {
            self.analyze(lane, &tmp_l[..n], Some(&tmp_r[..n]));
        } else {
            self.analyze(lane, &tmp_l[..n], None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_a_brighter_reference_boosts_the_highs() {
        let sr = 48_000.0;
        let mut m = MatchEq::new(sr);
        let mut rng = crate::util::Rng::new(4);
        let noise = |rng: &mut crate::util::Rng, bright: bool, lp: &mut f32| {
            let w = rng.bipolar();
            *lp += (w - *lp) * 0.2;
            if bright { w * 0.3 } else { *lp * 0.3 }
        };
        let mut capture = |m: &mut MatchEq, kind: Snapshot, bright: bool| {
            m.set(&MatchSettings { capture: Some(kind), ..Default::default() });
            let mut lp = 0.0;
            for _ in 0..200 {
                let mut l: Vec<f32> = (0..MAX_BLOCK).map(|_| noise(&mut rng, bright, &mut lp)).collect();
                let mut r = l.clone();
                m.process(&mut l, &mut r);
            }
            m.set(&MatchSettings::default());
            assert_eq!(m.finished.take(), Some(kind));
            snapshot_curve(&m.snapshot[0], sr)
        };
        let reference = capture(&mut m, Snapshot::Reference, true);
        let apply = capture(&mut m, Snapshot::ApplyTo, false);
        let curve = matched_curve(&reference, &apply, &MatchLane { amount: 1.0, smoothing: 0.2, ..Default::default() });
        let at = |f: f64| curve_at(&curve, f);
        assert!(at(8000.0) > at(200.0) + 6.0, "8k {} vs 200 {}", at(8000.0), at(200.0));
    }
}
