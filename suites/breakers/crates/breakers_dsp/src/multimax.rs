//! A five-band mastering peak maximizer with one central limiter for all bands.
//!
//! **Band split.** Four linear-phase low-pass FIRs (Kaiser-windowed sinc) split the input into
//! five bands: band 1 is the first low-pass, bands 2 to 4 are the differences of neighboring
//! low-passes, band 5 is the delayed input minus the last low-pass. The bands telescope, so
//! they always add back up to the input delayed by the filters' half length, whatever the
//! crossover frequencies: until limiting starts the whole process is a pure delay. The FIRs run
//! as uniformly partitioned overlap-save convolution. When the crossovers change, the new
//! filters are designed one per block (no CPU spike) once the frequencies have stopped moving,
//! then crossfaded in over one block from the same input history, so moving a crossover
//! doesn't click.
//!
//! **The limiting mixer.** One limiter decides the gain of every band, so that the *sum* of the
//! bands stays under full scale. For each sample it takes the gain a wide-band limiter would
//! need (`G`), and spreads that reduction across the bands by their share of the peak: each
//! band's detector level, blended toward equal shares as Separation goes down (at 0 every band
//! sees the same detector and they all move together, like a wide-band limiter). A band's
//! reduction is proportional to its share and inversely to its Priority, scaled so that the
//! share-weighted gain equals `G`: loud bands give way, quiet ones are left alone, and raising
//! one band's Priority moves its reduction onto the others. If the signed sum still peaks over
//! full scale (bands out of phase), all targets are scaled down to fit.
//!
//! Each band's gain then releases on its own: its reference release blended (geometrically)
//! with an adaptive release (quick for short peaks, slower where the band sits above its
//! threshold for a while), by an amount per band set by the release behavior. The attack is
//! the look-ahead: each band's gain is held at its minimum over the look-ahead window and
//! averaged over the same window, so it is down to what a peak needs when the peak arrives.
//!
//! **Brickwall.** A short wide-band look-ahead limiter after the mixer catches whatever the
//! band distribution left over (rare and small), then scales to the output ceiling: nothing
//! ever passes the ceiling.
//!
//! The total latency is fixed at [`LATENCY_MS`].

use crate::maximizer::{Limiter, LimiterSettings};
use crate::{coef, db_to_gain, gain_to_db};
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f64::consts::PI;
use std::sync::Arc;

pub const BANDS: usize = 5;
/// The whole process's delay.
pub const LATENCY_MS: f32 = 80.0;
/// The band limiter's look-ahead (its attack).
pub const LOOKAHEAD_MS: f32 = 5.0;
/// The crossover ranges (Hz) and defaults.
pub const XOVER_RANGES: [(f32, f32, f32); 4] = [(40.0, 350.0, 80.0), (150.0, 3000.0, 320.0), (1022.0, 4757.0, 1278.0), (4000.0, 16000.0, 5113.0)];
/// Neighboring crossovers stay at least this ratio apart.
pub const XOVER_MIN_RATIO: f32 = 1.2;
const KAISER_BETA: f64 = 8.0;
/// The crossovers must stop moving this long before new filters are made.
const SETTLE_MS: f32 = 30.0;
/// The longest look-ahead window (5 ms at 384 kHz).
const CAP: usize = 2048;
/// No band is ever turned down further than this.
const FLOOR: f32 = 0.01;

/// Keeps crossovers in their ranges, ascending and apart.
pub fn sanitize_crossovers(f: [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for k in 0..4 {
        let (lo, hi, _) = XOVER_RANGES[k];
        out[k] = f[k].clamp(lo, hi);
        if k > 0 {
            out[k] = out[k].max(out[k - 1] * XOVER_MIN_RATIO);
        }
    }
    out
}

/// The width (Hz) of a crossover's transition between the stop band and the pass band.
pub fn transition_hz(sample_rate: f32) -> f32 {
    let taps = (2 * half_length(sample_rate) + 1) as f32;
    // Kaiser estimate for about 80 dB of stop-band rejection at this beta
    sample_rate * 72.0 / (2.285 * std::f32::consts::TAU * taps)
}

/// Overlap-save block size for a sample rate (about 5 ms).
fn block_size(sample_rate: f32) -> usize {
    ((sample_rate / 187.5).round() as usize).next_power_of_two().clamp(128, 2048)
}

fn window_len(sample_rate: f32) -> usize {
    ((LOOKAHEAD_MS * 0.001 * sample_rate).round() as usize).clamp(2, CAP - 1)
}

/// The filters' half length, chosen so the total latency is [`LATENCY_MS`].
fn half_length(sample_rate: f32) -> usize {
    let total = (LATENCY_MS * 0.001 * sample_rate).round() as usize;
    let safety = Limiter::new(sample_rate).latency();
    total.saturating_sub(block_size(sample_rate) + window_len(sample_rate) - 1 + safety).max(64)
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..60 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-15 {
            break;
        }
    }
    sum
}

/// The linear-phase five-band splitter (stereo).
pub struct Splitter {
    sr: f32,
    block: usize,
    half: usize,
    taps: usize,
    parts: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    ifft: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f64>,
    /// Per channel: the previous block, then the one being filled.
    input: [Vec<f32>; 2],
    /// Per channel: input spectra, newest at `head`.
    fdl: [Vec<Complex32>; 2],
    head: usize,
    /// Per channel: the input for the delayed direct path.
    direct: [Vec<f32>; 2],
    direct_pos: usize,
    /// Two filter sets (current and next): 4 low-passes x parts spectra of block + 1 bins.
    sets: [Vec<Complex32>; 2],
    cur: usize,
    /// Per channel: the block being played, 4 low-passes then the direct path.
    out: [[Vec<f32>; 5]; 2],
    pos: usize,
    time: Vec<f32>,
    spec: Vec<Complex32>,
    acc: Vec<Complex32>,
    acc_next: Vec<Complex32>,
    scratch_fwd: Vec<Complex32>,
    scratch_inv: Vec<Complex32>,
    design: Vec<f32>,
    /// Crossovers in use, being built, and wanted.
    applied: [f32; 4],
    building: [f32; 4],
    target: [f32; 4],
    /// Blocks since `target` last changed.
    age: usize,
    settle_blocks: usize,
    /// The next low-pass to design into the spare set.
    next_filter: Option<usize>,
    fading: bool,
}

impl Splitter {
    pub fn new(sample_rate: f32, crossovers: [f32; 4]) -> Self {
        let block = block_size(sample_rate);
        let half = half_length(sample_rate);
        let taps = 2 * half + 1;
        let parts = taps.div_ceil(block);
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(2 * block);
        let ifft = planner.plan_fft_inverse(2 * block);
        let bins = block + 1;
        let i0b = bessel_i0(KAISER_BETA);
        let window = (0..taps)
            .map(|m| {
                let r = (m as f64 - half as f64) / half as f64;
                bessel_i0(KAISER_BETA * (1.0 - r * r).max(0.0).sqrt()) / i0b
            })
            .collect();
        let crossovers = sanitize_crossovers(crossovers);
        let mut s = Self {
            sr: sample_rate,
            block,
            half,
            taps,
            parts,
            scratch_fwd: fft.make_scratch_vec(),
            scratch_inv: ifft.make_scratch_vec(),
            fft,
            ifft,
            window,
            input: [vec![0.0; 2 * block], vec![0.0; 2 * block]],
            fdl: [vec![Complex32::default(); parts * bins], vec![Complex32::default(); parts * bins]],
            head: 0,
            direct: [vec![0.0; half + 1], vec![0.0; half + 1]],
            direct_pos: 0,
            sets: [vec![Complex32::default(); 4 * parts * bins], vec![Complex32::default(); 4 * parts * bins]],
            cur: 0,
            out: std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; block])),
            pos: 0,
            time: vec![0.0; 2 * block],
            spec: vec![Complex32::default(); bins],
            acc: vec![Complex32::default(); bins],
            acc_next: vec![Complex32::default(); bins],
            design: vec![0.0; taps],
            applied: crossovers,
            building: crossovers,
            target: crossovers,
            age: 0,
            settle_blocks: ((SETTLE_MS * 0.001 * sample_rate) as usize).div_ceil(block),
            next_filter: None,
            fading: false,
        };
        for k in 0..4 {
            s.design_filter(0, k, crossovers[k]);
        }
        s
    }

    /// Latency in samples.
    pub fn latency(&self) -> usize {
        self.half + self.block
    }

    /// The crossovers being heard.
    pub fn crossovers(&self) -> [f32; 4] {
        self.applied
    }

    /// Asks for new crossovers. They take effect once they stop changing.
    pub fn set_crossovers(&mut self, f: [f32; 4]) {
        let f = sanitize_crossovers(f);
        if f != self.target {
            self.target = f;
            self.age = 0;
        }
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.input[c].fill(0.0);
            self.fdl[c].fill(Complex32::default());
            self.direct[c].fill(0.0);
            self.out[c].iter_mut().for_each(|o| o.fill(0.0));
        }
        self.pos = 0;
        self.direct_pos = 0;
        // Nothing to fade from: finish any pending filters at once
        if self.next_filter.is_some() || self.fading || self.target != self.applied {
            let spare = 1 - self.cur;
            let f = self.target;
            for k in 0..4 {
                self.design_filter(spare, k, f[k]);
            }
            self.cur = spare;
            self.applied = f;
            self.next_filter = None;
            self.fading = false;
        }
    }

    /// Designs low-pass `k` at `fc` into filter set `set`.
    fn design_filter(&mut self, set: usize, k: usize, fc: f32) {
        let w = 2.0 * fc as f64 / self.sr as f64;
        let mut sum = 0.0f64;
        for m in 0..self.taps {
            let t = m as f64 - self.half as f64;
            let s = if t == 0.0 { w } else { (PI * w * t).sin() / (PI * t) };
            let v = s * self.window[m];
            self.design[m] = v as f32;
            sum += v;
        }
        // Unity at DC, and the inverse FFT's 1/(2B) folded in
        let scale = (1.0 / sum) as f32 / (2 * self.block) as f32;
        let bins = self.block + 1;
        for p in 0..self.parts {
            self.time.fill(0.0);
            let from = p * self.block;
            let to = (from + self.block).min(self.taps);
            for (t, &h) in self.time.iter_mut().zip(&self.design[from..to]) {
                *t = h * scale;
            }
            let _ = self.fft.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch_fwd);
            let at = (k * self.parts + p) * bins;
            self.sets[set][at..at + bins].copy_from_slice(&self.spec);
        }
    }

    /// Splits one stereo frame. Returns the five bands of each channel, delayed by
    /// [`Splitter::latency`].
    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [[f32; BANDS]; 2] {
        let b = self.block;
        let i = self.pos;
        let mut bands = [[0.0; BANDS]; 2];
        for c in 0..2 {
            self.input[c][b + i] = x[c];
            let o = &self.out[c];
            let lp = [o[0][i], o[1][i], o[2][i], o[3][i]];
            bands[c] = [lp[0], lp[1] - lp[0], lp[2] - lp[1], lp[3] - lp[2], o[4][i] - lp[3]];
        }
        self.pos += 1;
        if self.pos == b {
            self.pos = 0;
            self.run_block();
        }
        bands
    }

    fn run_block(&mut self) {
        let b = self.block;
        let bins = b + 1;
        let parts = self.parts;
        self.head = (self.head + 1) % parts;
        let spare = 1 - self.cur;
        let fading = self.fading;
        for c in 0..2 {
            self.time.copy_from_slice(&self.input[c]);
            let _ = self.fft.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch_fwd);
            self.fdl[c][self.head * bins..(self.head + 1) * bins].copy_from_slice(&self.spec);
            self.input[c].copy_within(b.., 0);

            for k in 0..4 {
                self.acc.fill(Complex32::default());
                if fading {
                    self.acc_next.fill(Complex32::default());
                }
                for p in 0..parts {
                    let slot = (self.head + parts - p) % parts;
                    let xs = &self.fdl[c][slot * bins..(slot + 1) * bins];
                    let at = (k * parts + p) * bins;
                    let h = &self.sets[self.cur][at..at + bins];
                    for ((a, x), h) in self.acc.iter_mut().zip(xs).zip(h) {
                        *a += x * h;
                    }
                    if fading {
                        let h = &self.sets[spare][at..at + bins];
                        for ((a, x), h) in self.acc_next.iter_mut().zip(xs).zip(h) {
                            *a += x * h;
                        }
                    }
                }
                self.acc[0].im = 0.0;
                self.acc[b].im = 0.0;
                let _ = self.ifft.process_with_scratch(&mut self.acc, &mut self.time, &mut self.scratch_inv);
                self.out[c][k].copy_from_slice(&self.time[b..]);
                if fading {
                    self.acc_next[0].im = 0.0;
                    self.acc_next[b].im = 0.0;
                    let _ = self.ifft.process_with_scratch(&mut self.acc_next, &mut self.time, &mut self.scratch_inv);
                    for (j, (o, &n)) in self.out[c][k].iter_mut().zip(&self.time[b..]).enumerate() {
                        let w = (j + 1) as f32 / b as f32;
                        *o += (n - *o) * w;
                    }
                }
            }

            // The direct path: the block's input delayed by the filters' half length
            let len = self.half + 1;
            let mut wp = self.direct_pos;
            for j in 0..b {
                self.direct[c][wp] = self.input[c][j];
                self.out[c][4][j] = self.direct[c][(wp + 1) % len];
                wp = (wp + 1) % len;
            }
        }
        self.direct_pos = (self.direct_pos + b) % (self.half + 1);

        // Crossover changes: fade finished, design the next filter, or start a new set
        if fading {
            self.cur = spare;
            self.applied = self.building;
            self.fading = false;
        } else if let Some(k) = self.next_filter {
            let f = self.building[k];
            self.design_filter(spare, k, f);
            self.next_filter = if k + 1 < 4 { Some(k + 1) } else { None };
            self.fading = k + 1 == 4;
        } else if self.target != self.applied && self.age >= self.settle_blocks {
            self.building = self.target;
            self.next_filter = Some(0);
        }
        self.age = self.age.saturating_add(1);
    }
}

/// How the band gains release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behavior {
    /// The general-purpose blend of reference and adaptive release.
    Arc,
    /// More adaptive in the low bands, closer to the reference values up high.
    Warm,
    /// More adaptive in the high bands, closer to the reference values down low.
    Scaled,
    /// Strongly adaptive with quicker recovery: the loudest, best on drum-led material.
    Aggressive,
    /// Minimal adaptation: each band releases at its reference value.
    Manual,
}

impl Behavior {
    /// How much each band's release is adaptive (0 = the reference value only).
    fn amounts(self) -> [f32; BANDS] {
        match self {
            Behavior::Arc => [0.7; BANDS],
            Behavior::Warm => [0.95, 0.85, 0.65, 0.4, 0.2],
            Behavior::Scaled => [0.2, 0.4, 0.65, 0.85, 0.95],
            Behavior::Aggressive => [0.85; BANDS],
            Behavior::Manual => [0.1; BANDS],
        }
    }

    /// Scales the adaptive release times.
    fn speed(self) -> f32 {
        if self == Behavior::Aggressive {
            0.5
        } else {
            1.0
        }
    }
}

/// Adaptive release per band (ms): for short peaks, and for sustained reduction.
const FAST_MS: [f32; BANDS] = [30.0, 12.0, 5.0, 2.5, 1.5];
const SLOW_MS: [f32; BANDS] = [300.0, 180.0, 120.0, 90.0, 70.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// 0 .. -30 dB: the input is raised by minus this and limited to full scale.
    pub threshold: f32,
    /// 0 .. -30 dB.
    pub ceiling: f32,
    pub crossovers: [f32; 4],
    /// 0 .. 1.
    pub separation: f32,
    /// Per band gain before the limiter (dB).
    pub gain: [f32; BANDS],
    /// Per band priority (dB, -12 .. 12).
    pub priority: [f32; BANDS],
    /// Per band reference release (ms).
    pub release: [f32; BANDS],
    /// Scales every band's reference release.
    pub master_release: f32,
    pub behavior: Behavior,
    /// Bit k: only the soloed bands are heard (0 = all).
    pub solo: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            threshold: 0.0,
            ceiling: 0.0,
            crossovers: XOVER_RANGES.map(|r| r.2),
            separation: 1.0,
            gain: [0.0; BANDS],
            priority: [0.0; BANDS],
            release: [80.0, 40.0, 20.0, 10.0, 6.0],
            master_release: 1.0,
            behavior: Behavior::Arc,
            solo: 0,
        }
    }
}

/// A sliding-window minimum (monotonic queue).
struct MinWindow {
    idx: Vec<u64>,
    val: Vec<f32>,
    head: usize,
    len: usize,
}

impl MinWindow {
    fn new() -> Self {
        Self { idx: vec![0; CAP], val: vec![1.0; CAP], head: 0, len: 0 }
    }

    fn reset(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    /// Adds sample `n` and returns the minimum of the last `w` samples.
    #[inline]
    fn push(&mut self, n: u64, v: f32, w: usize) -> f32 {
        while self.len > 0 {
            let back = (self.head + self.len - 1) % CAP;
            if self.val[back] >= v {
                self.len -= 1;
            } else {
                break;
            }
        }
        let slot = (self.head + self.len) % CAP;
        self.idx[slot] = n;
        self.val[slot] = v;
        self.len += 1;
        while self.idx[self.head] + w as u64 <= n {
            self.head = (self.head + 1) % CAP;
            self.len -= 1;
        }
        self.val[self.head]
    }
}

/// One band's gain computer.
struct BandGain {
    /// Detector level (linear) for the band's share.
    det: f32,
    /// Released gain (linear) and the sustained reduction (dB).
    env: f32,
    sustained: f32,
    min: MinWindow,
    held: Vec<f32>,
    sum: f64,
    /// The band's audio (both channels), for the look-ahead delay.
    delay: [Vec<f32>; 2],
}

impl BandGain {
    fn new() -> Self {
        Self { det: 0.0, env: 1.0, sustained: 0.0, min: MinWindow::new(), held: vec![1.0; CAP], sum: 0.0, delay: [vec![0.0; CAP], vec![0.0; CAP]] }
    }
}

/// What the meters show, for the last sample.
#[derive(Debug, Clone, Copy, Default)]
pub struct Meter {
    /// Overall attenuation (dB, positive).
    pub attenuation: f32,
    /// Per band reduction (dB, positive).
    pub band_gr: [f32; BANDS],
    /// Per band level going into the limiter, relative to the threshold (linear, 1 = at it).
    pub band_level: [f32; BANDS],
}

/// The whole stereo processor: split, per band gain, limiting mixer, brickwall.
pub struct MultiMax {
    sr: f32,
    pub settings: Settings,
    splitter: Splitter,
    bands: Vec<BandGain>,
    w: usize,
    n: u64,
    refresh: usize,
    safety: Limiter,
    /// Detector release coefficient.
    det_rel: f32,
    /// Shares at the look-ahead's input, delayed to match the audio (for the meter).
    shares: Vec<[f32; BANDS]>,
    pub meter: Meter,
}

impl MultiMax {
    pub fn new(sample_rate: f32) -> Self {
        let settings = Settings::default();
        let w = window_len(sample_rate);
        let mut s = Self {
            sr: sample_rate,
            settings,
            splitter: Splitter::new(sample_rate, settings.crossovers),
            bands: (0..BANDS).map(|_| BandGain::new()).collect(),
            w,
            n: 0,
            refresh: 0,
            safety: Limiter::new(sample_rate),
            det_rel: 1.0 - coef(30.0, sample_rate),
            shares: vec![[1.0 / BANDS as f32; BANDS]; CAP],
            meter: Meter::default(),
        };
        s.reset();
        s
    }

    /// Latency in samples (about [`LATENCY_MS`]).
    pub fn latency(&self) -> usize {
        self.splitter.latency() + self.w - 1 + self.safety.latency()
    }

    /// The crossovers being heard (they follow the settings once they stop changing).
    pub fn crossovers(&self) -> [f32; 4] {
        self.splitter.crossovers()
    }

    pub fn reset(&mut self) {
        self.splitter.set_crossovers(self.settings.crossovers);
        self.splitter.reset();
        for b in &mut self.bands {
            b.det = 0.0;
            b.env = 1.0;
            b.sustained = 0.0;
            b.min.reset();
            b.held.fill(1.0);
            b.sum = self.w as f64;
            b.delay.iter_mut().for_each(|d| d.fill(0.0));
        }
        self.shares.fill([1.0 / BANDS as f32; BANDS]);
        self.n = 0;
        self.refresh = 0;
        self.safety.reset();
        self.meter = Meter::default();
    }

    /// Processes one stereo frame (mono: pass the same sample twice).
    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let s = self.settings;
        self.splitter.set_crossovers(s.crossovers);
        let split = self.splitter.process(x);
        let drive = db_to_gain(-s.threshold);
        let mut b = [[0.0f32; BANDS]; 2];
        for k in 0..BANDS {
            let g = db_to_gain(s.gain[k]) * drive;
            b[0][k] = split[0][k] * g;
            b[1][k] = split[1][k] * g;
        }

        // Detectors and shares
        let mut total = 0.0;
        for k in 0..BANDS {
            let level = b[0][k].abs().max(b[1][k].abs());
            let band = &mut self.bands[k];
            band.det = if level > band.det { level } else { band.det * self.det_rel };
            total += band.det;
            self.meter.band_level[k] = level;
        }
        let sep = s.separation.clamp(0.0, 1.0);
        let even = 1.0 / BANDS as f32;
        let mut share = [even; BANDS];
        if total > 1e-9 {
            for k in 0..BANDS {
                share[k] = sep * self.bands[k].det / total + (1.0 - sep) * even;
            }
        }

        // The wide-band gain needed now, distributed across the bands
        let sum = [b[0].iter().sum::<f32>(), b[1].iter().sum::<f32>()];
        let peak = sum[0].abs().max(sum[1].abs());
        let mut target = [1.0f32; BANDS];
        if peak > 1.0 {
            // Band k is turned down by rho * weight[k] (in nepers): each band gives up its
            // share of the reduction in dB. Newton's method finds the smallest rho that brings
            // each channel's sum back to full scale
            // Priority is a power ratio: +12 dB takes a sixteenth of the share
            let mut weight: [f32; BANDS] = std::array::from_fn(|k| share[k] * db_to_gain(-2.0 * s.priority[k]));
            let wmax = weight.iter().fold(0.0f32, |a, &w| a.max(w)).max(1e-9);
            weight.iter_mut().for_each(|w| *w /= wmax);
            let max_rho = -FLOOR.ln();
            let mut rho = 0.0f32;
            let mut solvable = true;
            for c in 0..2 {
                if sum[c].abs() <= 1.0 {
                    continue;
                }
                let sign = sum[c].signum();
                let mut r = rho;
                for _ in 0..6 {
                    let mut f = -1.0;
                    let mut df = 0.0;
                    for k in 0..BANDS {
                        let v = sign * b[c][k] * (-r * weight[k]).exp();
                        f += v;
                        df -= weight[k] * v;
                    }
                    if f <= 1e-4 {
                        break;
                    }
                    if df >= -1e-6 {
                        solvable = false;
                        break;
                    }
                    r = (r - f / df).min(max_rho);
                }
                rho = rho.max(r);
            }
            if solvable {
                for k in 0..BANDS {
                    target[k] = (-rho * weight[k]).exp().max(FLOOR);
                }
            } else {
                // Turning the weighted bands down wouldn't lower this peak: act wide-band
                target = [1.0 / peak; BANDS];
            }
            // The signed sum with these gains must fit (a band can hit the floor)
            let y0: f32 = (0..BANDS).map(|k| target[k] * b[0][k]).sum();
            let y1: f32 = (0..BANDS).map(|k| target[k] * b[1][k]).sum();
            let over = y0.abs().max(y1.abs());
            if over > 1.0 {
                target.iter_mut().for_each(|t| *t = (*t / over).max(FLOOR * 0.1));
            }
        }

        // Release, look-ahead smoothing and the delayed band audio
        let amounts = s.behavior.amounts();
        let speed = s.behavior.speed();
        let w = self.w;
        let n = self.n;
        let slot = (n as usize) % CAP;
        let out_slot = (n as usize + CAP - (w - 1)) % CAP;
        let old_slot = (n as usize + CAP - w) % CAP;
        let refresh = self.refresh == 0;
        let mut y = [0.0f32; 2];
        let mut weighted = 0.0;
        self.shares[slot] = share;
        let out_share = self.shares[out_slot];
        for k in 0..BANDS {
            let band = &mut self.bands[k];
            let t = target[k];
            if t < band.env {
                band.env = t;
            } else {
                let gr = -gain_to_db(band.env);
                let adaptive = if gr > band.sustained + 0.5 { FAST_MS[k] } else { SLOW_MS[k] + 20.0 * band.sustained.min(12.0) } * speed;
                let manual = (s.release[k] * s.master_release).clamp(0.01, 50_000.0);
                let a = amounts[k];
                let ms = (manual.ln() * (1.0 - a) + adaptive.ln() * a).exp();
                let up = -gain_to_db(t);
                band.env = db_to_gain(-(gr + (up - gr) * coef(ms, self.sr)));
            }
            let gr_now = -gain_to_db(band.env);
            let c = if gr_now > band.sustained { coef(150.0, self.sr) } else { coef(600.0, self.sr) };
            band.sustained += (gr_now - band.sustained) * c;

            let min = band.min.push(n, band.env, w);
            let old = band.held[old_slot];
            band.held[slot] = min;
            band.sum += min as f64 - old as f64;
            if refresh {
                band.sum = (0..w).map(|j| band.held[(slot + CAP - j) % CAP] as f64).sum();
            }
            let gain = (band.sum / w as f64) as f32;

            band.delay[0][slot] = b[0][k];
            band.delay[1][slot] = b[1][k];
            let audible = s.solo == 0 || s.solo & (1 << k) != 0;
            if audible {
                y[0] += band.delay[0][out_slot] * gain;
                y[1] += band.delay[1][out_slot] * gain;
            }
            weighted += out_share[k] * gain;
            self.meter.band_gr[k] = -gain_to_db(gain);
        }
        self.refresh = if refresh { 4096 } else { self.refresh - 1 };
        self.n += 1;

        self.safety.settings = LimiterSettings { threshold: 0.0, ceiling: s.ceiling, release_ms: 50.0, auto_release: true };
        let (out, safety_gr) = self.safety.process(y);
        self.meter.attenuation = -gain_to_db(weighted) + safety_gr;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn noise(state: &mut u32) -> f32 {
        *state ^= *state << 13;
        *state ^= *state >> 17;
        *state ^= *state << 5;
        *state as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// `cargo test -p breakers_dsp --release multimax::tests::speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        let mut m = MultiMax::new(SR);
        m.settings.threshold = -8.0;
        let mut rng = 4u32;
        let n = SR as usize * 10;
        let t = std::time::Instant::now();
        let mut acc = 0.0;
        for i in 0..n {
            acc += m.process(loud(i, &mut rng))[0];
        }
        let secs = t.elapsed().as_secs_f64();
        println!("10 s of stereo at 48 kHz in {secs:.3} s: {:.2} % of one core ({acc})", secs / 10.0 * 100.0);
    }

    #[test]
    fn latency_is_eighty_ms() {
        for sr in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let m = MultiMax::new(sr);
            let want = (0.08 * sr).round() as usize;
            assert!(m.latency().abs_diff(want) <= 1, "{sr}: {} vs {want}", m.latency());
        }
    }

    #[test]
    fn below_the_threshold_it_is_a_pure_delay() {
        let mut m = MultiMax::new(SR);
        m.settings.threshold = -3.0;
        m.settings.ceiling = -3.0;
        let lat = m.latency();
        let mut rng = 7u32;
        let input: Vec<f32> = (0..SR as usize).map(|_| 0.2 * noise(&mut rng)).collect();
        let mut max_err = 0.0f32;
        for (i, &x) in input.iter().enumerate() {
            let y = m.process([x, -x]);
            if i >= lat {
                max_err = max_err.max((y[0] - input[i - lat]).abs()).max((y[1] + input[i - lat]).abs());
            }
        }
        assert!(max_err < 2e-5, "{max_err}");
    }

    #[test]
    fn crossover_changes_stay_transparent() {
        let mut m = MultiMax::new(SR);
        let lat = m.latency();
        let mut rng = 3u32;
        let input: Vec<f32> = (0..SR as usize * 2).map(|_| 0.1 * noise(&mut rng)).collect();
        let mut max_err = 0.0f32;
        for (i, &x) in input.iter().enumerate() {
            if i == 10_000 {
                m.settings.crossovers = [200.0, 900.0, 3000.0, 9000.0];
            }
            let y = m.process([x, x]);
            if i >= lat {
                max_err = max_err.max((y[0] - input[i - lat]).abs());
            }
        }
        assert_eq!(m.crossovers(), [200.0, 900.0, 3000.0, 9000.0]);
        assert!(max_err < 2e-5, "{max_err}");
    }

    fn loud(i: usize, rng: &mut u32) -> [f32; 2] {
        let t = i as f32 / SR;
        let beat = (t * 2.0).fract();
        let kick = 1.6 * (-beat * 10.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin();
        let hat = 0.1 * (-((t * 8.0).fract()) * 30.0).exp() * noise(rng);
        let mid = 0.12 * (std::f32::consts::TAU * 700.0 * t).sin();
        [kick + hat + mid, kick - hat + mid]
    }

    #[test]
    fn the_ceiling_is_never_exceeded() {
        for (threshold, ceiling, sep, behavior) in [(-6.0, 0.0, 1.0, Behavior::Arc), (-12.0, -0.3, 0.5, Behavior::Aggressive), (-3.0, -1.0, 0.0, Behavior::Manual), (-18.0, -0.1, 1.0, Behavior::Warm)] {
            let mut m = MultiMax::new(SR);
            m.settings.threshold = threshold;
            m.settings.ceiling = ceiling;
            m.settings.separation = sep;
            m.settings.behavior = behavior;
            m.settings.gain = [3.0, 0.0, -2.0, 4.0, 6.0];
            m.settings.priority = [-6.0, 0.0, 3.0, 12.0, -12.0];
            let limit = db_to_gain(ceiling) * 1.000_01;
            let mut rng = 1u32;
            for i in 0..SR as usize * 2 {
                let y = m.process(loud(i, &mut rng));
                assert!(y[0].abs() <= limit && y[1].abs() <= limit, "{threshold}/{ceiling}: {} at {i}", y[0]);
            }
        }
    }

    /// Average reduction per band over a loud bass-led signal.
    fn band_reduction(separation: f32, priority: [f32; BANDS]) -> [f32; BANDS] {
        let mut m = MultiMax::new(SR);
        m.settings.threshold = -8.0;
        m.settings.separation = separation;
        m.settings.priority = priority;
        let mut rng = 9u32;
        let mut sum = [0.0f32; BANDS];
        let n = SR as usize * 2;
        for i in 0..n {
            m.process(loud(i, &mut rng));
            for k in 0..BANDS {
                sum[k] += m.meter.band_gr[k];
            }
        }
        sum.map(|s| s / n as f32)
    }

    #[test]
    fn the_band_with_the_peaks_gives_way() {
        let gr = band_reduction(1.0, [0.0; BANDS]);
        // The kick (band 1) carries the peaks: it takes far more reduction than the top
        assert!(gr[0] > 2.0 * gr[4] && gr[0] > 1.0, "{gr:?}");
        // With no separation all bands are turned down together (they still release at their
        // own speeds)
        let flat = band_reduction(0.0, [0.0; BANDS]);
        assert!(flat[4] > 0.4 * flat[0], "{flat:?}");
    }

    #[test]
    fn priority_moves_reduction_onto_other_bands() {
        let plain = band_reduction(1.0, [0.0; BANDS]);
        let favored = band_reduction(1.0, [12.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(favored[0] < plain[0] * 0.7, "{plain:?} vs {favored:?}");
        assert!(favored[2] > plain[2], "{plain:?} vs {favored:?}");
    }
}
