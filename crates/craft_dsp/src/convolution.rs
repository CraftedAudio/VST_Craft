//! Zero-latency partitioned convolution for long impulse responses (FIR reverbs).
//!
//! The impulse response is split into a short head, convolved directly, and three tiers of
//! FFT partitions that get longer further into the response (128, 1024 and 8192 samples).
//! Each tier is a uniformly partitioned overlap-save convolver over its own stretch of the
//! response; a tier starting at least one block into the response hides its block latency,
//! so the whole convolver adds no latency. The long tiers spread their spectral work over the
//! following block instead of doing it all at once, which keeps the CPU load per audio block
//! even.
//!
//! Impulse responses are prepared off the audio thread ([`ConvolverIr::new`]) and swapped in
//! with [`Convolver::set_ir`]. A swap crossfades the outputs of the old and the new response
//! computed from the *same* input history, so the new response's tail includes everything
//! played before the change.

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// Taps convolved directly in the time domain.
pub const HEAD: usize = 128;
/// Samples over which a new impulse response is faded in.
pub const FADE: usize = 4096;

/// (block size, first tap, end tap) of each FFT tier.
const TIERS: [(usize, usize, usize); 3] = [(128, 128, 2048), (1024, 2048, 16384), (8192, 16384, usize::MAX)];

/// How a maximum impulse response length is partitioned.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    max_len: usize,
    tiers: Vec<TierSpec>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TierSpec {
    n: usize,
    start: usize,
    parts: usize,
}

impl Layout {
    pub fn new(max_len: usize) -> Self {
        let tiers = TIERS
            .iter()
            .filter(|&&(_, start, _)| start < max_len)
            .map(|&(n, start, end)| TierSpec { n, start, parts: (end.min(max_len) - start).div_ceil(n) })
            .collect();
        Self { max_len, tiers }
    }

    pub fn max_len(&self) -> usize {
        self.max_len
    }

    /// Samples a swap waits before fading, so that every tier has computed the new response
    /// for the samples being faded.
    fn swap_wait(&self) -> usize {
        self.tiers.iter().map(|t| t.start).max().unwrap_or(0)
    }
}

/// An impulse response prepared for a [`Convolver`] with the same [`Layout`].
pub struct ConvolverIr {
    head: Vec<f32>,
    /// Per tier: `parts` spectra of `n + 1` bins, back to back.
    spectra: Vec<Vec<Complex32>>,
    parts: Vec<usize>,
    len: usize,
    layout: Layout,
    /// Free for the caller, e.g. to tell which settings this response was made from.
    pub tag: u64,
}

impl ConvolverIr {
    /// Prepares `ir` (truncated to the layout's maximum length). Allocates and plans FFTs, so
    /// call it off the audio thread.
    pub fn new(ir: &[f32], layout: &Layout) -> Self {
        let ir = &ir[..ir.len().min(layout.max_len)];
        let mut head = vec![0.0; HEAD];
        head[..ir.len().min(HEAD)].copy_from_slice(&ir[..ir.len().min(HEAD)]);
        let mut planner = RealFftPlanner::<f32>::new();
        let mut spectra = Vec::new();
        let mut parts = Vec::new();
        for t in &layout.tiers {
            let fft = planner.plan_fft_forward(2 * t.n);
            let used = if ir.len() > t.start { (ir.len() - t.start).div_ceil(t.n).min(t.parts) } else { 0 };
            let mut tier = Vec::with_capacity(used * (t.n + 1));
            let mut buf = vec![0.0f32; 2 * t.n];
            let mut spec = vec![Complex32::default(); t.n + 1];
            // The inverse FFT is unnormalized: fold its 1/(2n) into the response
            let scale = 1.0 / (2 * t.n) as f32;
            for p in 0..used {
                buf.fill(0.0);
                let from = t.start + p * t.n;
                let to = (from + t.n).min(ir.len());
                for (b, &h) in buf.iter_mut().zip(&ir[from..to]) {
                    *b = h * scale;
                }
                fft.process(&mut buf, &mut spec).expect("fft sizes match");
                tier.extend_from_slice(&spec);
            }
            spectra.push(tier);
            parts.push(used);
        }
        Self { head, spectra, parts, len: ir.len(), layout: layout.clone(), tag: 0 }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

struct Tier {
    n: usize,
    start: usize,
    /// Spectral work is spread over the following block (needs `start >= 2n`).
    distributed: bool,
    fft: Arc<dyn RealToComplex<f32>>,
    ifft: Arc<dyn ComplexToReal<f32>>,
    /// The last 2n inputs: the previous block, then the block being filled.
    window: Vec<f32>,
    fill: usize,
    fft_buf: Vec<f32>,
    scratch_fwd: Vec<Complex32>,
    scratch_inv: Vec<Complex32>,
    /// Frequency-domain delay line: `cap` input spectra of n + 1 bins.
    fdl: Vec<Complex32>,
    cap: usize,
    head: usize,
    /// Accumulated output spectra for the current and the next response.
    acc_spec: [Vec<Complex32>; 2],
    out: Vec<f32>,
    // Distributed work in progress
    pending: bool,
    pending_block: u64,
    done: [usize; 2],
    period_pos: usize,
}

impl Tier {
    fn new(spec: TierSpec, planner: &mut RealFftPlanner<f32>) -> Self {
        let n = spec.n;
        let fft = planner.plan_fft_forward(2 * n);
        let ifft = planner.plan_fft_inverse(2 * n);
        let scratch_fwd = fft.make_scratch_vec();
        let scratch_inv = ifft.make_scratch_vec();
        Self {
            n,
            start: spec.start,
            distributed: spec.start >= 2 * n,
            fft,
            ifft,
            window: vec![0.0; 2 * n],
            fill: 0,
            fft_buf: vec![0.0; 2 * n],
            scratch_fwd,
            scratch_inv,
            fdl: vec![Complex32::default(); spec.parts.max(1) * (n + 1)],
            cap: spec.parts.max(1),
            head: 0,
            acc_spec: [vec![Complex32::default(); n + 1], vec![Complex32::default(); n + 1]],
            out: vec![0.0; 2 * n],
            pending: false,
            pending_block: 0,
            done: [0; 2],
            period_pos: 0,
        }
    }

    fn reset(&mut self) {
        self.window.fill(0.0);
        self.fill = 0;
        self.fdl.fill(Complex32::default());
        self.head = 0;
        self.pending = false;
        self.done = [0; 2];
        self.period_pos = 0;
        for a in &mut self.acc_spec {
            a.fill(Complex32::default());
        }
    }

    /// Multiply-accumulates partitions `from..to` of `ir` (slot `k`: 0 = current, 1 = next).
    fn mac(&mut self, k: usize, ir: &ConvolverIr, tier: usize, from: usize, to: usize) {
        let bins = self.n + 1;
        let spectra = &ir.spectra[tier];
        let acc = &mut self.acc_spec[k];
        for p in from..to {
            let slot = (self.head + self.cap - p) % self.cap;
            let x = &self.fdl[slot * bins..(slot + 1) * bins];
            let h = &spectra[p * bins..(p + 1) * bins];
            for ((a, x), h) in acc.iter_mut().zip(x).zip(h) {
                *a += x * h;
            }
        }
        self.done[k] = to;
    }

    /// Turns the accumulated spectrum for slot `k` into time-domain output and adds it to
    /// `ring` at the block's place.
    fn emit(&mut self, k: usize, block: u64, ring: &mut [f32]) {
        let mask = ring.len() - 1;
        self.ifft
            .process_with_scratch(&mut self.acc_spec[k], &mut self.out, &mut self.scratch_inv)
            .expect("fft sizes match");
        let base = block as usize + self.start;
        for (i, &y) in self.out[self.n..].iter().enumerate() {
            ring[(base + i) & mask] += y;
        }
        self.acc_spec[k].fill(Complex32::default());
        self.done[k] = 0;
    }
}

/// One channel of zero-latency convolution.
pub struct Convolver {
    layout: Layout,
    history: Vec<f32>,
    hist_pos: usize,
    tiers: Vec<Tier>,
    /// Output accumulators (rings) for the current and the next response.
    acc: [Vec<f32>; 2],
    now: u64,
    cur: Option<Box<ConvolverIr>>,
    next: Option<Box<ConvolverIr>>,
    queued: Option<Box<ConvolverIr>>,
    garbage: Option<Box<ConvolverIr>>,
    wait: usize,
    fade_pos: usize,
}

impl Convolver {
    /// Allocates everything for responses up to `layout.max_len()` samples.
    pub fn new(layout: Layout) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let tiers: Vec<Tier> = layout.tiers.iter().map(|&t| Tier::new(t, &mut planner)).collect();
        let reach = layout.tiers.iter().map(|t| t.start + 2 * t.n).max().unwrap_or(1);
        let ring = (reach + 1).next_power_of_two();
        Self {
            layout,
            history: vec![0.0; 2 * HEAD],
            hist_pos: 0,
            tiers,
            acc: [vec![0.0; ring], vec![0.0; ring]],
            now: 0,
            cur: None,
            next: None,
            queued: None,
            garbage: None,
            wait: 0,
            fade_pos: 0,
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Clears the input history (the response is kept).
    pub fn reset(&mut self) {
        self.history.fill(0.0);
        self.hist_pos = 0;
        self.tiers.iter_mut().for_each(Tier::reset);
        self.acc.iter_mut().for_each(|a| a.fill(0.0));
        if let Some(next) = self.next.take() {
            // No history to fade: switch straight away
            let old = self.cur.replace(next);
            self.garbage_or_return(old);
        }
        self.wait = 0;
        self.fade_pos = 0;
    }

    /// Whether a response is being faded in.
    pub fn is_swapping(&self) -> bool {
        self.next.is_some()
    }

    /// Installs a new response. The first one takes effect at once, later ones are crossfaded.
    /// Returns a response that was displaced without being used (a waiting one replaced by a
    /// newer one, or one made for a different layout), which the caller must drop off the
    /// audio thread.
    pub fn set_ir(&mut self, ir: Box<ConvolverIr>) -> Option<Box<ConvolverIr>> {
        if ir.layout != self.layout {
            return Some(ir);
        }
        if self.cur.is_none() {
            self.cur = Some(ir);
            return None;
        }
        if self.next.is_some() {
            return self.queued.replace(ir);
        }
        self.start_swap(ir);
        None
    }

    /// A response that finished fading out, to be dropped off the audio thread.
    pub fn take_garbage(&mut self) -> Option<Box<ConvolverIr>> {
        self.garbage.take()
    }

    fn garbage_or_return(&mut self, old: Option<Box<ConvolverIr>>) {
        // Only one slot: callers poll every block, and swaps take far longer than a block
        if old.is_some() {
            self.garbage = old;
        }
    }

    fn start_swap(&mut self, ir: Box<ConvolverIr>) {
        // Blocks whose spectral work is already under way catch up on the new response, so
        // its output is complete once the wait is over
        for (i, t) in self.tiers.iter_mut().enumerate() {
            if t.pending {
                let parts = ir.parts[i];
                t.mac(1, &ir, i, 0, parts);
            }
        }
        self.next = Some(ir);
        self.wait = self.layout.swap_wait();
        self.fade_pos = 0;
    }

    /// Processes one sample.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        // Direct head
        self.history[self.hist_pos] = x;
        self.history[self.hist_pos + HEAD] = x;
        let window = &self.history[self.hist_pos + 1..self.hist_pos + 1 + HEAD];
        self.hist_pos = (self.hist_pos + 1) % HEAD;
        let dot = |ir: &ConvolverIr| -> f32 {
            // window[HEAD - 1] is the newest sample
            ir.head.iter().zip(window.iter().rev()).map(|(h, x)| h * x).sum()
        };
        let mask = self.acc[0].len() - 1;
        let idx = self.now as usize & mask;
        let y_cur = self.cur.as_deref().map_or(0.0, dot) + self.acc[0][idx];
        let y_next = self.next.as_deref().map_or(0.0, dot) + self.acc[1][idx];
        self.acc[0][idx] = 0.0;
        self.acc[1][idx] = 0.0;

        let swapping = self.next.is_some();
        for (ti, t) in self.tiers.iter_mut().enumerate() {
            t.window[t.n + t.fill] = x;
            t.fill += 1;
            // Spread the pending block's work over this period
            if t.distributed && t.pending {
                t.period_pos += 1;
                for k in 0..2 {
                    let ir = if k == 0 { self.cur.as_deref() } else { self.next.as_deref() };
                    if let Some(ir) = ir {
                        let parts = ir.parts[ti];
                        let target = (parts * t.period_pos).div_ceil(t.n).min(parts);
                        if target > t.done[k] {
                            let from = t.done[k];
                            t.mac(k, ir, ti, from, target);
                        }
                    }
                }
            }
            if t.fill < t.n {
                continue;
            }
            // A block of input is complete
            let block = self.now + 1 - t.n as u64;
            if t.distributed && t.pending {
                for k in 0..2 {
                    let ir = if k == 0 { self.cur.as_deref() } else { self.next.as_deref() };
                    if let Some(ir) = ir {
                        let parts = ir.parts[ti];
                        let from = t.done[k];
                        t.mac(k, ir, ti, from, parts);
                        let pb = t.pending_block;
                        t.emit(k, pb, &mut self.acc[k]);
                    }
                }
                t.pending = false;
            }
            t.fft_buf.copy_from_slice(&t.window);
            t.head = (t.head + 1) % t.cap;
            let bins = t.n + 1;
            let slot = &mut t.fdl[t.head * bins..(t.head + 1) * bins];
            t.fft.process_with_scratch(&mut t.fft_buf, slot, &mut t.scratch_fwd).expect("fft sizes match");
            t.window.copy_within(t.n.., 0);
            t.fill = 0;
            if t.distributed {
                t.pending = true;
                t.pending_block = block;
                t.period_pos = 0;
                t.done = [0; 2];
            } else {
                for k in 0..2 {
                    let ir = if k == 0 { self.cur.as_deref() } else { self.next.as_deref() };
                    if let Some(ir) = ir {
                        let parts = ir.parts[ti];
                        t.mac(k, ir, ti, 0, parts);
                        t.emit(k, block, &mut self.acc[k]);
                    }
                }
            }
        }
        self.now += 1;

        if !swapping {
            return y_cur;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return y_cur;
        }
        let g = self.fade_pos as f32 / FADE as f32;
        let y = y_cur + (y_next - y_cur) * g;
        self.fade_pos += 1;
        if self.fade_pos >= FADE {
            self.finish_swap();
        }
        y
    }

    fn finish_swap(&mut self) {
        let next = self.next.take();
        let old = std::mem::replace(&mut self.cur, next);
        self.garbage_or_return(old);
        self.acc.swap(0, 1);
        self.acc[1].fill(0.0);
        for t in &mut self.tiers {
            t.acc_spec.swap(0, 1);
            t.acc_spec[1].fill(Complex32::default());
            t.done.swap(0, 1);
            t.done[1] = 0;
        }
        if let Some(q) = self.queued.take() {
            self.start_swap(q);
        }
    }

    /// Processes a block in place.
    pub fn process_block(&mut self, buf: &mut [f32]) {
        for x in buf {
            *x = self.process(*x);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut s = seed.wrapping_mul(747_796_405).wrapping_add(1);
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s as f32 / u32::MAX as f32) * 2.0 - 1.0
            })
            .collect()
    }

    fn direct(x: &[f32], h: &[f32]) -> Vec<f32> {
        (0..x.len())
            .map(|n| (0..h.len().min(n + 1)).map(|k| h[k] as f64 * x[n - k] as f64).sum::<f64>() as f32)
            .collect()
    }

    #[test]
    fn layout_covers_the_response() {
        let l = Layout::new(48_000 * 6);
        assert_eq!(l.tiers.len(), 3);
        assert_eq!(l.tiers[0].parts, 15);
        assert_eq!(l.tiers[1].parts, 14);
        assert!(l.tiers[2].start + l.tiers[2].parts * 8192 >= 48_000 * 6);
        assert_eq!(Layout::new(1000).tiers.len(), 1);
    }

    #[test]
    fn matches_direct_convolution_with_no_latency() {
        let h: Vec<f32> = noise(40_000, 1).iter().enumerate().map(|(i, v)| v * (-(i as f32) / 8000.0).exp()).collect();
        let x = noise(60_000, 2);
        let layout = Layout::new(48_000);
        let mut c = Convolver::new(layout.clone());
        assert!(c.set_ir(Box::new(ConvolverIr::new(&h, &layout))).is_none());
        let y: Vec<f32> = x.iter().map(|&s| c.process(s)).collect();
        let reference = direct(&x, &h);
        let err = y.iter().zip(&reference).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 2e-3, "max error {err}");
        // An impulse comes out on the same sample
        let mut c = Convolver::new(layout.clone());
        c.set_ir(Box::new(ConvolverIr::new(&[0.5, 0.25], &layout)));
        assert_eq!(c.process(1.0), 0.5);
        assert_eq!(c.process(0.0), 0.25);
    }

    #[test]
    fn a_swap_fades_to_the_new_response_over_the_whole_history() {
        let layout = Layout::new(30_000);
        let a: Vec<f32> = noise(25_000, 3).iter().enumerate().map(|(i, v)| v * (-(i as f32) / 5000.0).exp()).collect();
        let b: Vec<f32> = noise(28_000, 4).iter().enumerate().map(|(i, v)| 0.5 * v * (-(i as f32) / 6000.0).exp()).collect();
        let x = noise(80_000, 5);
        let mut c = Convolver::new(layout.clone());
        c.set_ir(Box::new(ConvolverIr::new(&a, &layout)));
        let swap_at = 30_000 + 37; // mid-block on purpose
        let mut y = Vec::new();
        for (n, &s) in x.iter().enumerate() {
            if n == swap_at {
                assert!(c.set_ir(Box::new(ConvolverIr::new(&b, &layout))).is_none());
            }
            y.push(c.process(s));
        }
        assert!(!c.is_swapping());
        assert!(c.take_garbage().is_some());
        let ya = direct(&x, &a);
        let yb = direct(&x, &b);
        let done = swap_at + layout.swap_wait() + FADE;
        let err_before = (0..swap_at).map(|n| (y[n] - ya[n]).abs()).fold(0.0f32, f32::max);
        let err_after = (done..x.len()).map(|n| (y[n] - yb[n]).abs()).fold(0.0f32, f32::max);
        assert!(err_before < 2e-3, "{err_before}");
        assert!(err_after < 2e-3, "{err_after}");
        // During the fade the output stays between the two responses' outputs
        for n in swap_at..done {
            let (lo, hi) = (ya[n].min(yb[n]) - 2e-3, ya[n].max(yb[n]) + 2e-3);
            assert!(y[n] >= lo && y[n] <= hi, "sample {n}");
        }
    }
}
