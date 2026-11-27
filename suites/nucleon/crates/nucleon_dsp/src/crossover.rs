//! Multiband crossovers (up to four bands) for the multiband modules.
//!
//! - **Analog**: a Linkwitz-Riley (24 dB/oct) tree. Lower bands pass through all-pass copies of
//!   the higher crossovers, so the bands sum to a flat magnitude (an all-pass overall).
//! - **Hybrid**: complementary subtraction around second-order Linkwitz-Riley low-passes. The
//!   bands add back up to exactly the input (no phase change at all), and the bands themselves
//!   show less than 1 dB of bump around each crossover.
//! - **Digital**: linear-phase FIR bands with raised-cosine transitions on a log-frequency axis.
//!   The bands add back up to the input delayed by [`Crossover::latency`]; the transition width
//!   follows the crossover Q.

use crate::fir::{FirDesigner, PartitionedFir};
use crate::util::MAX_BLOCK;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};
use realfft::num_complex::Complex32;

pub const MAX_BANDS: usize = 4;
pub const MIN_FREQ: f32 = 20.0;
pub const MAX_FREQ: f32 = 20_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossoverType {
    Analog,
    Digital,
    Hybrid,
}

/// Where the bands are split.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrossoverSettings {
    pub kind: CrossoverType,
    /// 1..=4
    pub bands: usize,
    /// Crossover frequencies (the first `bands - 1` are used), ascending.
    pub freqs: [f32; MAX_BANDS - 1],
    /// Transition steepness of the digital crossover (0.5 .. 4; higher is tighter).
    pub q: f32,
}

impl Default for CrossoverSettings {
    fn default() -> Self {
        Self { kind: CrossoverType::Analog, bands: 1, freqs: [120.0, 1000.0, 6000.0], q: 1.0 }
    }
}

impl CrossoverSettings {
    /// The used crossover frequencies, sorted and kept apart by at least a sixth of an octave.
    pub fn sorted(&self) -> ([f32; MAX_BANDS - 1], usize) {
        let n = self.bands.clamp(1, MAX_BANDS) - 1;
        let mut f = self.freqs;
        f[..n].sort_unstable_by(f32::total_cmp);
        for i in 0..n {
            f[i] = f[i].clamp(MIN_FREQ, MAX_FREQ);
            if i > 0 {
                f[i] = f[i].max(f[i - 1] * 2f32.powf(1.0 / 6.0));
            }
        }
        (f, n)
    }
}

fn design(shape: Shape, freq: f32, slope: f64, sr: f32) -> Sos {
    let mut sos = Sos::identity();
    design_band(&BandDesign { shape, freq: freq as f64, gain_db: 0.0, q: 1.0, slope_db: slope }, sr as f64, &mut sos);
    sos
}

/// A second-order Butterworth section applied twice: Linkwitz-Riley 24 dB/oct.
fn lr4(shape: Shape, freq: f32, sr: f32) -> Sos {
    let one = design(shape, freq, 12.0, sr);
    let mut out = Sos::identity();
    for _ in 0..2 {
        for s in one.sections() {
            out.push(*s);
        }
    }
    out
}

/// A first-order Butterworth section applied twice: Linkwitz-Riley 12 dB/oct.
fn lr2_low(freq: f32, sr: f32) -> Sos {
    let one = design(Shape::HighCut, freq, 6.0, sr);
    let mut out = Sos::identity();
    for _ in 0..2 {
        for s in one.sections() {
            out.push(*s);
        }
    }
    out
}

#[derive(Clone, Copy, Default)]
struct Filter {
    sos: Sos,
    state: [BiquadState; 4],
}

impl Filter {
    /// New coefficients, keeping the state (for gliding crossover changes).
    fn retune(&mut self, sos: Sos) {
        self.sos = sos;
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.sos.process(&mut self.state, x)
    }

    fn reset(&mut self) {
        self.state = Default::default();
    }
}

/// The IIR split of one channel.
#[derive(Clone, Copy, Default)]
struct IirSplit {
    low: [Filter; 3],
    high: [Filter; 3],
    /// `allpass[i][j]`: band i's copy of crossover j's phase (j > i).
    allpass: [[Filter; 3]; 3],
}

pub struct Crossover {
    sr: f32,
    settings: CrossoverSettings,
    designed: Option<CrossoverSettings>,
    iir: [IirSplit; 2],
    // Digital
    fir: Vec<PartitionedFir>,
    designer: FirDesigner,
    fir_len: usize,
    fir_dirty: bool,
    ir_scratch: Vec<f32>,
}

impl Crossover {
    pub fn new(sample_rate: f32) -> Self {
        let fir_len = crate::stft::Stft::size_for(8192, sample_rate);
        let partition = crate::stft::Stft::size_for(512, sample_rate);
        Self {
            sr: sample_rate,
            settings: CrossoverSettings::default(),
            designed: None,
            iir: Default::default(),
            fir: (0..MAX_BANDS).map(|_| PartitionedFir::new(partition, fir_len, 2)).collect(),
            designer: FirDesigner::new(fir_len),
            fir_len,
            fir_dirty: true,
            ir_scratch: vec![0.0; fir_len],
        }
    }

    /// Latency for a crossover type (zero for the IIR types).
    pub fn latency_for(&self, kind: CrossoverType) -> usize {
        match kind {
            CrossoverType::Digital => self.fir_len / 2 + self.fir[0].partition(),
            _ => 0,
        }
    }

    pub fn latency(&self) -> usize {
        self.latency_for(self.settings.kind)
    }

    pub fn settings(&self) -> &CrossoverSettings {
        &self.settings
    }

    pub fn bands(&self) -> usize {
        self.settings.bands.clamp(1, MAX_BANDS)
    }

    pub fn reset(&mut self) {
        for s in &mut self.iir {
            for f in s.low.iter_mut().chain(s.high.iter_mut()).chain(s.allpass.iter_mut().flatten()) {
                f.reset();
            }
        }
        self.fir.iter_mut().for_each(PartitionedFir::reset);
    }

    pub fn set(&mut self, s: &CrossoverSettings) {
        let kind_changed = s.kind != self.settings.kind || s.bands != self.settings.bands;
        self.settings = *s;
        if kind_changed {
            self.reset();
            self.designed = None;
        }
        if self.designed == Some(*s) {
            return;
        }
        let (f, n) = s.sorted();
        match s.kind {
            CrossoverType::Analog | CrossoverType::Hybrid => {
                for split in &mut self.iir {
                    for i in 0..n {
                        let (lo, hi) = if s.kind == CrossoverType::Analog {
                            (lr4(Shape::HighCut, f[i], self.sr), lr4(Shape::LowCut, f[i], self.sr))
                        } else {
                            (lr2_low(f[i], self.sr), Sos::identity())
                        };
                        split.low[i].retune(lo);
                        split.high[i].retune(hi);
                        for j in i + 1..n {
                            split.allpass[i][j].retune(design(Shape::AllPass, f[j], 12.0, self.sr));
                        }
                    }
                }
            }
            CrossoverType::Digital => self.fir_dirty = true,
        }
        self.designed = Some(*s);
    }

    /// The raised-cosine step of crossover `i` at `freq` (0 below, 1 above).
    fn step(freq: f32, xover: f32, q: f32) -> f32 {
        let width = (1.0 / q.clamp(0.25, 8.0)).clamp(0.1, 4.0);
        let t = ((freq.max(1.0) / xover).log2() / width).clamp(-0.5, 0.5);
        0.5 + 0.5 * (std::f32::consts::PI * t).sin()
    }

    /// Magnitude of band `b` at `freq` for display (the IIR types are shown by their nominal
    /// Linkwitz-Riley shape).
    pub fn band_response(&self, b: usize, freq: f32) -> f32 {
        let s = &self.settings;
        let (f, n) = s.sorted();
        if n == 0 {
            return 1.0;
        }
        let steps: Vec<f32> = (0..n)
            .map(|i| match s.kind {
                CrossoverType::Digital => Self::step(freq, f[i], s.q),
                _ => {
                    let r = (freq / f[i]).powi(4);
                    r / (1.0 + r)
                }
            })
            .collect();
        let lower = if b == 0 { 1.0 } else { steps[b - 1] };
        let upper = if b < n { steps[b] } else { 0.0 };
        (lower - upper).max(0.0)
    }

    fn design_fir(&mut self) {
        let (f, n) = self.settings.sorted();
        let q = self.settings.q;
        let bins = self.designer.bins();
        let bin_hz = self.sr / self.fir_len as f32;
        for b in 0..=n {
            for k in 0..bins {
                let freq = k as f32 * bin_hz;
                let lower = if b == 0 { 1.0 } else { Self::step(freq, f[b - 1], q) };
                let upper = if b < n { Self::step(freq, f[b], q) } else { 0.0 };
                self.designer.spectrum[k] = Complex32::new((lower - upper).max(0.0), 0.0);
            }
            self.designer.to_time(true);
            self.ir_scratch.copy_from_slice(&self.designer.time);
            if !self.fir[b].set_ir(&self.ir_scratch) {
                // Still fading a previous change: try again next block
                return;
            }
        }
        self.fir_dirty = false;
    }

    /// Splits a block into bands. `out[b]` receives band `b` (left, right); only the first
    /// [`Crossover::bands`] entries are written.
    pub fn split(&mut self, l: &[f32], r: &[f32], out: &mut [[Vec<f32>; 2]; MAX_BANDS]) {
        let len = l.len().min(MAX_BLOCK);
        let s = self.settings;
        let bands = self.bands();
        if bands == 1 {
            out[0][0][..len].copy_from_slice(&l[..len]);
            out[0][1][..len].copy_from_slice(&r[..len]);
            return;
        }
        match s.kind {
            CrossoverType::Analog => {
                for (c, input) in [l, r].iter().enumerate() {
                    let split = &mut self.iir[c];
                    for i in 0..len {
                        let mut rest = input[i] as f64;
                        for k in 0..bands - 1 {
                            let mut low = split.low[k].run(rest);
                            for j in k + 1..bands - 1 {
                                low = split.allpass[k][j].run(low);
                            }
                            out[k][c][i] = low as f32;
                            rest = split.high[k].run(rest);
                        }
                        out[bands - 1][c][i] = rest as f32;
                    }
                }
            }
            CrossoverType::Hybrid => {
                for (c, input) in [l, r].iter().enumerate() {
                    let split = &mut self.iir[c];
                    for i in 0..len {
                        let mut rest = input[i] as f64;
                        for k in 0..bands - 1 {
                            let low = split.low[k].run(rest);
                            out[k][c][i] = low as f32;
                            rest -= low;
                        }
                        out[bands - 1][c][i] = rest as f32;
                    }
                }
            }
            CrossoverType::Digital => {
                if self.fir_dirty {
                    self.design_fir();
                }
                for b in 0..bands {
                    let [ol, or] = &mut out[b];
                    ol[..len].copy_from_slice(&l[..len]);
                    or[..len].copy_from_slice(&r[..len]);
                    self.fir[b].process(&mut [&mut ol[..len], &mut or[..len]]);
                }
            }
        }
    }
}

/// Band buffers for [`Crossover::split`].
pub fn band_buffers() -> [[Vec<f32>; 2]; MAX_BANDS] {
    std::array::from_fn(|_| [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(kind: CrossoverType, freq: f32) -> (f32, Vec<f32>) {
        let sr = 48_000.0;
        let mut x = Crossover::new(sr);
        x.set(&CrossoverSettings { kind, bands: 4, freqs: [150.0, 1200.0, 7000.0], q: 1.0 });
        let mut bufs = band_buffers();
        let n = 48_000;
        let lat = x.latency();
        let input: Vec<f32> = (0..n).map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / sr).sin()).collect();
        let mut peak_sum = 0.0f32;
        let mut band_peak = vec![0.0f32; 4];
        let mut start = 0;
        while start < n {
            let end = (start + MAX_BLOCK).min(n);
            let blk = &input[start..end];
            x.split(blk, blk, &mut bufs);
            for i in 0..end - start {
                if start + i > n / 2 + lat {
                    let s: f32 = (0..4).map(|b| bufs[b][0][i]).sum();
                    peak_sum = peak_sum.max(s.abs());
                    for b in 0..4 {
                        band_peak[b] = band_peak[b].max(bufs[b][0][i].abs());
                    }
                }
            }
            start = end;
        }
        (20.0 * peak_sum.log10(), band_peak)
    }

    #[test]
    fn all_types_sum_flat() {
        for kind in [CrossoverType::Analog, CrossoverType::Hybrid, CrossoverType::Digital] {
            for f in [60.0, 150.0, 600.0, 1200.0, 3000.0, 7000.0, 12_000.0] {
                let (db, _) = run(kind, f);
                assert!(db.abs() < 0.15, "{kind:?} {f} Hz: {db}");
            }
        }
    }

    #[test]
    fn bands_separate() {
        for kind in [CrossoverType::Analog, CrossoverType::Digital] {
            let (_, bands) = run(kind, 3000.0);
            assert!(bands[2] > 0.9, "{kind:?} {bands:?}");
            assert!(bands[0] < 0.01, "{kind:?} {bands:?}");
        }
    }

    #[test]
    fn hybrid_is_exact() {
        let sr = 48_000.0;
        let mut x = Crossover::new(sr);
        x.set(&CrossoverSettings { kind: CrossoverType::Hybrid, bands: 3, freqs: [200.0, 2000.0, 0.0], q: 1.0 });
        let mut bufs = band_buffers();
        let input: Vec<f32> = (0..MAX_BLOCK).map(|i| ((i * 7919) % 1000) as f32 / 500.0 - 1.0).collect();
        for _ in 0..4 {
            x.split(&input, &input, &mut bufs);
            for i in 0..MAX_BLOCK {
                let s: f32 = (0..3).map(|b| bufs[b][0][i]).sum();
                assert!((s - input[i]).abs() < 1e-5);
            }
        }
    }
}
