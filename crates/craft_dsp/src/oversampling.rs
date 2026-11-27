//! Cascaded half-band FIR oversampling (2x per stage, up to 32x).
//!
//! Tap counts are chosen so that every stage adds a whole number of base-rate samples of
//! latency. That keeps the reported latency exact, so dry/wet mixing stays phase aligned.

/// Taps for stage 1..=5. Stage `i` runs at `2^i` times the base rate and contributes
/// `(taps - 1) / 2^i` base samples of latency (up plus down).
const STAGE_TAPS: [usize; 5] = [63, 33, 17, 17, 33];
pub const MAX_STAGES: usize = 5;
pub const MAX_FACTOR: usize = 1 << MAX_STAGES;

fn kaiser(n: usize, len: usize, beta: f64) -> f64 {
    fn bessel_i0(x: f64) -> f64 {
        let mut sum = 1.0;
        let mut term = 1.0;
        for k in 1..50 {
            term *= (x / (2.0 * k as f64)).powi(2);
            sum += term;
        }
        sum
    }
    let r = 2.0 * n as f64 / (len - 1) as f64 - 1.0;
    bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / bessel_i0(beta)
}

/// Linear-phase low-pass at a quarter of the (high) sample rate.
fn halfband(len: usize) -> Vec<f32> {
    let center = (len - 1) as f64 / 2.0;
    let mut h: Vec<f64> = (0..len)
        .map(|n| {
            let x = n as f64 - center;
            let sinc = if x == 0.0 {
                0.5
            } else {
                (std::f64::consts::PI * x / 2.0).sin() / (std::f64::consts::PI * x)
            };
            sinc * kaiser(n, len, 8.0)
        })
        .collect();
    let sum: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= sum);
    h.into_iter().map(|v| v as f32).collect()
}

/// History with a doubled buffer so the newest-first window is always contiguous.
#[derive(Clone)]
struct History {
    buf: Vec<f32>,
    pos: usize,
    len: usize,
}

impl History {
    fn new(len: usize) -> Self {
        let len = len.max(1);
        Self {
            buf: vec![0.0; 2 * len],
            pos: 0,
            len,
        }
    }

    #[inline]
    fn push(&mut self, x: f32) {
        self.pos = if self.pos == 0 { self.len - 1 } else { self.pos - 1 };
        self.buf[self.pos] = x;
        self.buf[self.pos + self.len] = x;
    }

    /// Newest first.
    #[inline]
    fn window(&self) -> &[f32] {
        &self.buf[self.pos..self.pos + self.len]
    }

    fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
    }
}

/// The non-zero taps of one polyphase branch: (history offset, coefficient).
type Phase = Vec<(usize, f32)>;

/// One 2x stage as a polyphase half-band filter. Zero-stuffed samples (up) and discarded
/// samples (down) are never computed, and the half-band's zero taps are skipped, which is about
/// a quarter of the work of running the full FIR at the high rate, with identical results.
#[derive(Clone)]
struct Stage {
    /// Taps at even and odd indices.
    even: Phase,
    odd: Phase,
    up: History,
    down_even: History,
    down_odd: History,
}

impl Stage {
    fn new(taps: &[f32]) -> Self {
        let phase = |start: usize| -> Phase {
            taps.iter()
                .enumerate()
                .skip(start)
                .step_by(2)
                .filter(|(_, &c)| c.abs() > 1e-9)
                .map(|(i, &c)| (i / 2, c))
                .collect()
        };
        let span = taps.len().div_ceil(2) + 1;
        Self {
            even: phase(0),
            odd: phase(1),
            up: History::new(span),
            down_even: History::new(span),
            down_odd: History::new(span + 1),
        }
    }

    #[inline]
    fn dot(phase: &Phase, window: &[f32]) -> f32 {
        phase.iter().map(|&(j, c)| c * window[j]).sum()
    }

    /// One input sample in, two output samples out.
    #[inline]
    fn up(&mut self, x: f32) -> (f32, f32) {
        self.up.push(x * 2.0);
        let w = self.up.window();
        (Self::dot(&self.even, w), Self::dot(&self.odd, w))
    }

    /// Two input samples in (the even-phase sample first), one output sample out.
    #[inline]
    fn down(&mut self, a: f32, b: f32) -> f32 {
        self.down_even.push(a);
        let y = Self::dot(&self.even, self.down_even.window()) + Self::dot(&self.odd, self.down_odd.window());
        // The odd-phase sample only reaches the filter after this output
        self.down_odd.push(b);
        y
    }

    fn reset(&mut self) {
        self.up.reset();
        self.down_even.reset();
        self.down_odd.reset();
    }
}
/// One channel of oversampling. Call [`Oversampler::upsample()`], process the returned slice
/// at the high rate, then call [`Oversampler::downsample()`].
#[derive(Clone)]
pub struct Oversampler {
    stages: Vec<Stage>,
    active: usize,
    buf_a: [f32; MAX_FACTOR],
    buf_b: [f32; MAX_FACTOR],
}

impl Default for Oversampler {
    fn default() -> Self {
        Self {
            stages: STAGE_TAPS
                .iter()
                .map(|&t| Stage::new(&halfband(t)))
                .collect(),
            active: 0,
            buf_a: [0.0; MAX_FACTOR],
            buf_b: [0.0; MAX_FACTOR],
        }
    }
}

impl Oversampler {
    /// Sets the number of 2x stages (0 = off, 5 = 32x).
    pub fn set_stages(&mut self, stages: usize) {
        let stages = stages.min(MAX_STAGES);
        if stages != self.active {
            self.active = stages;
            self.reset();
        }
    }

    pub fn factor(&self) -> usize {
        1 << self.active
    }

    /// Latency in base-rate samples.
    pub fn latency(&self) -> usize {
        latency_for_stages(self.active)
    }

    pub fn reset(&mut self) {
        for s in &mut self.stages {
            s.reset();
        }
    }

    /// Returns `factor()` high-rate samples for one input sample.
    #[inline]
    pub fn upsample(&mut self, x: f32) -> &mut [f32] {
        self.buf_a[0] = x;
        let mut n = 1;
        for i in 0..self.active {
            let stage = &mut self.stages[i];
            for k in 0..n {
                let (a, b) = stage.up(self.buf_a[k]);
                self.buf_b[2 * k] = a;
                self.buf_b[2 * k + 1] = b;
            }
            n *= 2;
            self.buf_a[..n].copy_from_slice(&self.buf_b[..n]);
        }
        &mut self.buf_a[..n]
    }

    /// The high-rate buffer that [`Oversampler::downsample()`] reads, for writing processed
    /// samples back when they were copied out of [`Oversampler::upsample()`]'s slice.
    pub fn upsample_buffer(&mut self) -> &mut [f32] {
        let n = self.factor();
        &mut self.buf_a[..n]
    }

    /// Takes the processed high-rate samples (the slice returned by `upsample()`) back down.
    #[inline]
    pub fn downsample(&mut self) -> f32 {
        let mut n = self.factor();
        for i in (0..self.active).rev() {
            let stage = &mut self.stages[i];
            for k in 0..n / 2 {
                // Keep the even phase so input sample n lines up with output sample n + latency
                self.buf_b[k] = stage.down(self.buf_a[2 * k], self.buf_a[2 * k + 1]);
            }
            n /= 2;
            self.buf_a[..n].copy_from_slice(&self.buf_b[..n]);
        }
        self.buf_a[0]
    }
}

pub fn latency_for_stages(stages: usize) -> usize {
    (0..stages.min(MAX_STAGES))
        .map(|i| (STAGE_TAPS[i] - 1) >> (i + 1))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_audio_with_reported_latency() {
        for stages in 0..=MAX_STAGES {
            let mut os = Oversampler::default();
            os.set_stages(stages);
            let lat = os.latency();
            let n = 4000;
            let input: Vec<f32> = (0..n)
                .map(|i| (2.0 * std::f32::consts::PI * 997.0 * i as f32 / 48_000.0).sin())
                .collect();
            let output: Vec<f32> = input
                .iter()
                .map(|&x| {
                    os.upsample(x);
                    os.downsample()
                })
                .collect();
            let err = (2000..n)
                .map(|i| (output[i] - input[i - lat]).abs())
                .fold(0.0f32, f32::max);
            assert!(err < 0.01, "stages {stages}: latency {lat}, max error {err}");
        }
    }

    /// The original full-rate FIR implementation, as a reference for the polyphase version.
    struct ReferenceFir {
        taps: Vec<f32>,
        hist: Vec<f32>,
    }

    impl ReferenceFir {
        fn push(&mut self, x: f32) -> f32 {
            self.hist.insert(0, x);
            self.hist.truncate(self.taps.len());
            self.hist.iter().zip(&self.taps).map(|(a, b)| a * b).sum()
        }
    }

    #[test]
    fn polyphase_stages_match_the_full_fir() {
        for &n in &STAGE_TAPS {
            let taps = halfband(n);
            let mut stage = Stage::new(&taps);
            let mut up_ref = ReferenceFir { taps: taps.clone(), hist: vec![0.0; n] };
            let mut down_ref = ReferenceFir { taps: taps.clone(), hist: vec![0.0; n] };
            for i in 0..500 {
                let x = ((i * 7919) % 1000) as f32 / 500.0 - 1.0;
                let (a, b) = stage.up(x);
                let (ra, rb) = (up_ref.push(2.0 * x), up_ref.push(0.0));
                assert!((a - ra).abs() < 1e-5 && (b - rb).abs() < 1e-5, "up, {n} taps, sample {i}");
                let y = stage.down(x, -0.5 * x);
                let ry = down_ref.push(x);
                let _ = down_ref.push(-0.5 * x);
                assert!((y - ry).abs() < 1e-5, "down, {n} taps, sample {i}: {y} vs {ry}");
            }
        }
    }

    #[test]
    fn latencies_are_integer_samples() {
        assert_eq!(latency_for_stages(0), 0);
        assert_eq!(latency_for_stages(1), 31);
        assert_eq!(latency_for_stages(5), 31 + 8 + 2 + 1 + 1);
    }
}
