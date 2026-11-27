//! Long FIR filtering for linear-phase processing.
//!
//! [`PartitionedFir`] is a uniformly partitioned overlap-save convolver (a frequency-domain
//! delay line): latency is one partition, the cost is one FFT pair per partition plus one
//! complex multiply-add per bin and partition. A new impulse response can be swapped in at any
//! time from the audio thread without allocating; the outputs of the old and the new response
//! (computed from the same input history) are crossfaded over one partition.
//!
//! [`FirDesigner`] turns a designed frequency response into an impulse response.

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f32::consts::PI;
use std::sync::Arc;

pub struct PartitionedFir {
    p: usize,
    parts: usize,
    channels: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    /// Two response sets (current and incoming), each `parts * (p + 1)` bins.
    ir: [Vec<Complex32>; 2],
    active: usize,
    /// A new response is waiting to be faded in at the next partition.
    staged: bool,
    /// Per channel: the delay line of input spectra, `parts * (p + 1)` bins.
    fdl: Vec<Vec<Complex32>>,
    fdl_pos: usize,
    input: Vec<Vec<f32>>,
    output: Vec<Vec<f32>>,
    count: usize,
    time: Vec<f32>,
    spec: Vec<Complex32>,
    acc: Vec<Complex32>,
    acc_new: Vec<Complex32>,
    time_new: Vec<f32>,
    scratch_fwd: Vec<Complex32>,
    scratch_inv: Vec<Complex32>,
    /// The response is a plain unit impulse (the convolution can be skipped).
    identity: [bool; 2],
}

impl PartitionedFir {
    /// `partition` must be a power of two; `max_len` is the longest response (rounded up to whole
    /// partitions). Starts as a unit impulse.
    pub fn new(partition: usize, max_len: usize, channels: usize) -> Self {
        assert!(partition.is_power_of_two());
        let p = partition;
        let parts = max_len.div_ceil(p).max(1);
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(2 * p);
        let inv = planner.plan_fft_inverse(2 * p);
        let bins = p + 1;
        let mut s = Self {
            p,
            parts,
            channels,
            scratch_fwd: fwd.make_scratch_vec(),
            scratch_inv: inv.make_scratch_vec(),
            fwd,
            inv,
            ir: [vec![Complex32::default(); parts * bins], vec![Complex32::default(); parts * bins]],
            active: 0,
            staged: false,
            fdl: vec![vec![Complex32::default(); parts * bins]; channels],
            fdl_pos: 0,
            input: vec![vec![0.0; 2 * p]; channels],
            output: vec![vec![0.0; p]; channels],
            count: 0,
            time: vec![0.0; 2 * p],
            spec: vec![Complex32::default(); bins],
            acc: vec![Complex32::default(); bins],
            acc_new: vec![Complex32::default(); bins],
            time_new: vec![0.0; 2 * p],
            identity: [true, true],
        };
        let mut unit = vec![0.0f32; 1];
        unit[0] = 1.0;
        s.load(0, &unit);
        s
    }

    pub fn partition(&self) -> usize {
        self.p
    }

    pub fn max_len(&self) -> usize {
        self.parts * self.p
    }

    /// Delay added by the block processing (on top of the response's own delay).
    pub fn latency(&self) -> usize {
        self.p
    }

    pub fn reset(&mut self) {
        for c in 0..self.channels {
            self.fdl[c].fill(Complex32::default());
            self.input[c].fill(0.0);
            self.output[c].fill(0.0);
        }
        self.count = 0;
        if self.staged {
            self.active = 1 - self.active;
            self.staged = false;
        }
    }

    /// Whether a response swap is still pending (a new one can't be staged until it's done).
    pub fn is_busy(&self) -> bool {
        self.staged
    }

    fn load(&mut self, set: usize, ir: &[f32]) {
        let p = self.p;
        let bins = p + 1;
        let scale = 1.0 / (2 * p) as f32;
        let len = ir.len().min(self.parts * p);
        self.identity[set] = len >= 1 && ir[0] == 1.0 && ir[1..len].iter().all(|&v| v == 0.0);
        for k in 0..self.parts {
            let from = k * p;
            let dst = &mut self.ir[set][k * bins..(k + 1) * bins];
            if from >= len {
                dst.fill(Complex32::default());
                continue;
            }
            let to = (from + p).min(len);
            self.time.fill(0.0);
            for (t, &h) in self.time.iter_mut().zip(&ir[from..to]) {
                *t = h * scale;
            }
            let _ = self.fwd.process_with_scratch(&mut self.time, dst, &mut self.scratch_fwd);
        }
    }

    /// Stages a new impulse response, faded in over the next partition. Returns false (and
    /// changes nothing) while a previous swap is still in progress.
    pub fn set_ir(&mut self, ir: &[f32]) -> bool {
        if self.staged {
            return false;
        }
        let set = 1 - self.active;
        self.load(set, ir);
        self.staged = true;
        true
    }

    /// Replaces the response immediately (no crossfade), e.g. right after construction.
    pub fn set_ir_now(&mut self, ir: &[f32]) {
        let set = 1 - self.active;
        self.load(set, ir);
        self.active = set;
        self.staged = false;
    }

    /// Filters a block in place, one slice per channel (all the same length).
    pub fn process(&mut self, io: &mut [&mut [f32]]) {
        let len = io.first().map_or(0, |c| c.len());
        let chans = io.len().min(self.channels);
        let p = self.p;
        let mut i = 0;
        while i < len {
            let n = (p - self.count).min(len - i);
            for (c, ch) in io.iter_mut().enumerate().take(chans) {
                for j in 0..n {
                    let x = ch[i + j];
                    ch[i + j] = self.output[c][self.count + j];
                    self.input[c][p + self.count + j] = x;
                }
            }
            self.count += n;
            i += n;
            if self.count == p {
                self.count = 0;
                self.run_partition(chans);
            }
        }
    }

    fn convolve(ir: &[Complex32], fdl: &[Complex32], pos: usize, parts: usize, bins: usize, acc: &mut [Complex32]) {
        acc.fill(Complex32::default());
        for k in 0..parts {
            let slot = (pos + parts - k) % parts;
            let x = &fdl[slot * bins..(slot + 1) * bins];
            let h = &ir[k * bins..(k + 1) * bins];
            for ((a, xv), hv) in acc.iter_mut().zip(x).zip(h) {
                *a += xv * hv;
            }
        }
    }

    fn run_partition(&mut self, chans: usize) {
        let p = self.p;
        let bins = p + 1;
        let parts = self.parts;
        let pos = self.fdl_pos;
        let fading = self.staged;
        let (old, new) = (self.active, 1 - self.active);
        for c in 0..chans {
            self.time.copy_from_slice(&self.input[c]);
            let _ = self.fwd.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch_fwd);
            self.fdl[c][pos * bins..(pos + 1) * bins].copy_from_slice(&self.spec);

            Self::convolve(&self.ir[old], &self.fdl[c], pos, parts, bins, &mut self.acc);
            self.acc[0].im = 0.0;
            self.acc[p].im = 0.0;
            let _ = self.inv.process_with_scratch(&mut self.acc, &mut self.time, &mut self.scratch_inv);
            if fading {
                Self::convolve(&self.ir[new], &self.fdl[c], pos, parts, bins, &mut self.acc_new);
                self.acc_new[0].im = 0.0;
                self.acc_new[p].im = 0.0;
                let _ = self.inv.process_with_scratch(&mut self.acc_new, &mut self.time_new, &mut self.scratch_inv);
                for j in 0..p {
                    // Raised cosine fade from old to new
                    let w = 0.5 - 0.5 * (PI * (j as f32 + 0.5) / p as f32).cos();
                    self.output[c][j] = self.time[p + j] * (1.0 - w) + self.time_new[p + j] * w;
                }
            } else {
                self.output[c].copy_from_slice(&self.time[p..]);
            }
            // Slide: the current block becomes the previous one
            self.input[c].copy_within(p.., 0);
        }
        if fading {
            self.active = new;
            self.staged = false;
        }
        self.fdl_pos = (pos + 1) % parts;
    }
}

/// Turns frequency responses designed on an FFT grid into impulse responses.
pub struct FirDesigner {
    n: usize,
    inv: Arc<dyn ComplexToReal<f32>>,
    fwd: Arc<dyn RealToComplex<f32>>,
    scratch_inv: Vec<Complex32>,
    scratch_fwd: Vec<Complex32>,
    pub spectrum: Vec<Complex32>,
    pub time: Vec<f32>,
    window: Vec<f32>,
}

impl FirDesigner {
    /// `n` (a power of two) is the FFT size and the longest response.
    pub fn new(n: usize) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let inv = planner.plan_fft_inverse(n);
        let fwd = planner.plan_fft_forward(n);
        // Tapered ends (a Tukey window with 10 % cosine flanks) against truncation ripple
        let flank = n / 10;
        let window = (0..n)
            .map(|i| {
                let d = i.min(n - 1 - i);
                if d >= flank {
                    1.0
                } else {
                    0.5 - 0.5 * (PI * d as f32 / flank as f32).cos()
                }
            })
            .collect();
        Self {
            n,
            scratch_inv: inv.make_scratch_vec(),
            scratch_fwd: fwd.make_scratch_vec(),
            spectrum: vec![Complex32::default(); n / 2 + 1],
            time: vec![0.0; n],
            inv,
            fwd,
            window,
        }
    }

    pub fn n(&self) -> usize {
        self.n
    }

    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    /// Converts `self.spectrum` (a response for bins `0..=n/2`) into `self.time`. With
    /// `center`, the response is treated as zero phase: it's shifted to the middle of the
    /// buffer and tapered, so the result is a linear-phase filter with a delay of `n / 2`.
    /// Otherwise the response is used as it is (causal, e.g. minimum phase) and only the tail is
    /// tapered.
    pub fn to_time(&mut self, center: bool) {
        let n = self.n;
        if center {
            // Multiply by e^(-j pi k): a delay of n/2 samples
            for (k, c) in self.spectrum.iter_mut().enumerate() {
                if k % 2 == 1 {
                    *c = -*c;
                }
            }
        }
        self.spectrum[0].im = 0.0;
        self.spectrum[n / 2].im = 0.0;
        let _ = self.inv.process_with_scratch(&mut self.spectrum, &mut self.time, &mut self.scratch_inv);
        let scale = 1.0 / n as f32;
        if center {
            for (t, w) in self.time.iter_mut().zip(&self.window) {
                *t *= scale * w;
            }
        } else {
            let flank = n / 10;
            for (i, t) in self.time.iter_mut().enumerate() {
                let tail = n - 1 - i;
                let w = if tail >= flank { 1.0 } else { 0.5 - 0.5 * (PI * tail as f32 / flank as f32).cos() };
                *t *= scale * w;
            }
        }
    }

    /// The minimum-phase response with the magnitudes in `self.spectrum` (real parts, linear),
    /// written back into `self.spectrum`. Uses the real cepstrum (homomorphic folding).
    pub fn to_minimum_phase(&mut self) {
        let n = self.n;
        for c in self.spectrum.iter_mut() {
            *c = Complex32::new(c.norm().max(1e-9).ln(), 0.0);
        }
        let _ = self.inv.process_with_scratch(&mut self.spectrum, &mut self.time, &mut self.scratch_inv);
        let scale = 1.0 / n as f32;
        // Fold the cepstrum: keep c[0] and c[n/2], double the causal part, drop the rest
        for i in 0..n {
            let f = if i == 0 || i == n / 2 {
                1.0
            } else if i < n / 2 {
                2.0
            } else {
                0.0
            };
            self.time[i] *= scale * f;
        }
        let _ = self.fwd.process_with_scratch(&mut self.time, &mut self.spectrum, &mut self.scratch_fwd);
        for c in self.spectrum.iter_mut() {
            *c = c.exp();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direct(ir: &[f32], x: &[f32]) -> Vec<f32> {
        (0..x.len())
            .map(|n| ir.iter().enumerate().filter(|(k, _)| *k <= n).map(|(k, h)| h * x[n - k]).sum())
            .collect()
    }

    #[test]
    fn matches_direct_convolution() {
        let ir: Vec<f32> = (0..300).map(|i| ((i * 37) % 17) as f32 / 17.0 - 0.5).collect();
        let x: Vec<f32> = (0..2000).map(|i| ((i * 7919) % 1000) as f32 / 500.0 - 1.0).collect();
        let want = direct(&ir, &x);
        let mut f = PartitionedFir::new(64, 300, 1);
        f.set_ir_now(&ir);
        let mut y = x.clone();
        let mut start = 0;
        while start < y.len() {
            let end = (start + 50).min(y.len());
            f.process(&mut [&mut y[start..end]]);
            start = end;
        }
        let lat = f.latency();
        for n in 0..x.len() - lat {
            assert!((y[n + lat] - want[n]).abs() < 1e-3, "{n}: {} vs {}", y[n + lat], want[n]);
        }
    }

    #[test]
    fn swapping_responses_fades_without_jumps() {
        let mut f = PartitionedFir::new(64, 64, 1);
        let mut y = vec![1.0f32; 1000];
        f.process(&mut [&mut y[..300]]);
        assert!(f.set_ir(&[0.5]));
        f.process(&mut [&mut y[300..]]);
        // Steady DC: output goes from 1.0 to 0.5 smoothly
        for w in y[100..].windows(2) {
            assert!((w[1] - w[0]).abs() < 0.03, "{} {}", w[0], w[1]);
        }
        assert!((y[999] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn minimum_phase_keeps_magnitude() {
        let n = 1024;
        let mut d = FirDesigner::new(n);
        for (k, c) in d.spectrum.iter_mut().enumerate() {
            let f = k as f32 / (n / 2) as f32;
            *c = Complex32::new(1.0 + 3.0 * (-((f - 0.2) / 0.05).powi(2)).exp(), 0.0);
        }
        let want: Vec<f32> = d.spectrum.iter().map(|c| c.re).collect();
        d.to_minimum_phase();
        for (k, c) in d.spectrum.iter().enumerate() {
            assert!((c.norm() - want[k]).abs() < 0.02 * want[k], "{k}");
        }
    }
}
