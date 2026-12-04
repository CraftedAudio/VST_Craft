//! The late reverb: eight delay lines, each with two in-loop allpasses (late diffusion) and a
//! loss filter, mixed through a lossless matrix.
//!
//! - **Ring**: line `i` feeds line `i + 1`, plus a rotation between opposite points of the ring.
//!   One long loop through every line: echoes arrive sparse and thicken as they pass through
//!   more allpasses (the classic hall/plate build-up).
//! - **Dense**: a normalized 8x8 Hadamard matrix, so every line feeds every other at once.
//!
//! Each line's loss is designed from its own loop length (delay plus allpasses), so the decay
//! time is the same whatever the size or diffusion (Jot's method).

use super::modes::{Kind, Motion};
use crate::blocks::{advance, fast_sin, quantize, saturate, Allpass, Damper, Delay, Rng};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const LINES: usize = 8;

/// Line lengths in ms at size scale 1.
const RING_MS: [f32; LINES] = [61.7, 73.3, 89.9, 103.1, 67.9, 79.7, 95.3, 109.7];
const DENSE_MS: [f32; LINES] = [31.3, 37.9, 43.7, 50.3, 56.9, 63.1, 71.3, 79.9];
/// In-loop allpass lengths in ms at size scale 1.
const AP_MS: [[f32; 2]; LINES] = [
    [4.71, 9.13],
    [5.37, 10.27],
    [6.13, 11.09],
    [6.89, 12.37],
    [4.97, 9.71],
    [5.79, 10.81],
    [6.53, 11.63],
    [7.21, 12.91],
];
/// Where the inner output taps sit, as fractions of a line's length.
const INNER: [f32; 2] = [0.41, 0.73];

/// Output sign patterns (orthogonal, so a mono input gives a decorrelated stereo tail).
const OUT_L: [f32; LINES] = [1., -1., 1., 1., -1., 1., -1., -1.];
const OUT_R: [f32; LINES] = [1., 1., -1., 1., 1., -1., -1., -1.];
const INNER_L: [f32; LINES] = [-1., 1., 1., -1., 1., 1., -1., 1.];
const INNER_R: [f32; LINES] = [1., -1., 1., 1., -1., -1., 1., 1.];

/// Longest settings the buffers are sized for.
pub const MAX_SCALE: f32 = 3.0;
pub const MAX_MOD_MS: f32 = 8.0;
/// Average loss per pass of the random-tap crossfade, in dB (measured).
const RANDOM_LOSS_DB: f32 = 0.78;

/// What one block of processing needs to know.
#[derive(Debug, Clone, Copy)]
pub struct NetSettings {
    pub kind: Kind,
    /// Line-length scale.
    pub scale: f32,
    /// In-loop allpass gain.
    pub diffusion: f32,
    pub t60_low: f32,
    pub t60_mid: f32,
    pub t60_high: f32,
    pub bass_freq: f32,
    pub high_freq: f32,
    pub motion: Motion,
    pub mod_rate: f32,
    /// Modulation depth in samples.
    pub mod_depth: f32,
    /// Modulation is rounded to this many samples (0 = smooth) ...
    pub mod_step: f32,
    /// ... and held for this many samples, like a slow control processor.
    pub mod_hold: u32,
    /// Noise on the modulation, as a fraction of the depth.
    pub mod_jitter: f32,
    /// Quantization step inside the loop (0 = none).
    pub loop_step: f32,
    pub saturation: f32,
}

/// The bandwidth of the modulation jitter (Eighties color).
const JITTER_HZ: f32 = 30.0;

/// One line's modulator.
#[derive(Debug, Clone, Copy)]
struct LineMod {
    rng: Rng,
    seed: u32,
    phase: [f32; 3],
    spread: f32,
    // Random: crossfade between two tap offsets
    off_a: f32,
    off_b: f32,
    xfade: f32,
    // Chaotic: smoothed random walk
    target: f32,
    walk1: f32,
    walk2: f32,
    timer: f32,
    hold: u32,
    held: (f32, f32, f32),
    // Jitter: low-passed noise for each tap offset
    jitter: (f32, f32),
}

impl LineMod {
    fn new(i: usize) -> Self {
        let seed = 0x9e37_79b9u32.wrapping_mul(i as u32 + 1) ^ 0x5bd1_e995;
        let mut m = Self {
            rng: Rng::new(seed),
            seed,
            phase: [0.0; 3],
            // Each line runs at its own rate, spread over about +-20 %
            spread: 0.82 + 0.052 * i as f32,
            off_a: 0.0,
            off_b: 0.0,
            xfade: 0.0,
            target: 0.0,
            walk1: 0.0,
            walk2: 0.0,
            timer: 0.0,
            hold: 0,
            held: (0.0, 0.0, 0.0),
            jitter: (0.0, 0.0),
        };
        m.reset();
        m
    }

    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        for p in &mut self.phase {
            *p = self.rng.unit() * TAU;
        }
        self.off_a = self.rng.bipolar();
        self.off_b = self.rng.bipolar();
        self.xfade = self.rng.unit();
        self.target = self.rng.bipolar();
        self.walk1 = self.target;
        self.walk2 = self.target;
        self.timer = self.rng.unit();
        self.hold = 0;
        self.held = (0.0, 0.0, 0.0);
        self.jitter = (0.0, 0.0);
    }

    /// Returns two tap offsets (in samples) and the crossfade between them.
    #[inline]
    fn next(&mut self, s: &NetSettings, sample_rate: f32) -> (f32, f32, f32) {
        let rate = s.mod_rate * self.spread;
        let inc = TAU * rate / sample_rate;
        let (mut a, mut b, mut x) = match s.motion {
            Motion::Chorus => {
                advance(&mut self.phase[0], inc);
                (fast_sin(self.phase[0]), 0.0, 0.0)
            }
            Motion::Ensemble => {
                advance(&mut self.phase[0], inc);
                advance(&mut self.phase[1], inc * 1.73);
                advance(&mut self.phase[2], inc * 2.91);
                (0.55 * fast_sin(self.phase[0]) + 0.3 * fast_sin(self.phase[1]) + 0.15 * fast_sin(self.phase[2]), 0.0, 0.0)
            }
            Motion::Random => {
                self.xfade += rate / sample_rate;
                if self.xfade >= 1.0 {
                    self.xfade -= 1.0;
                    self.off_a = self.off_b;
                    self.off_b = self.rng.bipolar();
                }
                let t = self.xfade;
                (self.off_a, self.off_b, t * t * (3.0 - 2.0 * t))
            }
            Motion::Chaotic => {
                // Wow: a random walk to a new point every cycle, smoothed by two one-poles
                self.timer += rate / sample_rate;
                if self.timer >= 1.0 {
                    self.timer -= 1.0;
                    self.target = (self.target * 0.35 + self.rng.bipolar()).clamp(-1.0, 1.0);
                }
                // One-pole coefficient at 1.5x the rate (small-angle form of 1 - e^-w)
                let w = TAU * rate * 1.5 / sample_rate;
                let k = w / (1.0 + w);
                self.walk1 += (self.target - self.walk1) * k;
                self.walk2 += (self.walk1 - self.walk2) * k;
                // Flutter: faster and smaller
                advance(&mut self.phase[0], inc * 7.3);
                (0.85 * self.walk2 + 0.15 * fast_sin(self.phase[0]), 0.0, 0.0)
            }
        };
        let d = s.mod_depth;
        a *= d;
        b *= d;
        if s.mod_jitter > 0.0 {
            // Wander, not white noise: a new random offset every sample moves the read point
            // sample to sample, which is phase noise and comes out as hiss on the highs. The
            // noise is low passed at JITTER_HZ and scaled back to the same RMS.
            let k = (TAU * JITTER_HZ / sample_rate).min(1.0);
            let norm = ((2.0 - k) / k).sqrt();
            self.jitter.0 += (self.rng.bipolar() - self.jitter.0) * k;
            self.jitter.1 += (self.rng.bipolar() - self.jitter.1) * k;
            a += s.mod_jitter * d * norm * self.jitter.0;
            b += s.mod_jitter * d * norm * self.jitter.1;
        }
        if s.mod_hold > 1 {
            if self.hold == 0 {
                self.held = (a, b, x);
            }
            self.hold = (self.hold + 1) % s.mod_hold;
            (a, b, x) = self.held;
        }
        if s.mod_step > 0.0 {
            a = (a / s.mod_step).round() * s.mod_step;
            b = (b / s.mod_step).round() * s.mod_step;
            x = (x * 8.0).round() / 8.0;
        }
        (a, b, x)
    }
}

struct Line {
    delay: Delay,
    ap: [Allpass; 2],
    damper: Damper,
    len: f32,
    len_target: f32,
    ap_len: [f32; 2],
    m: LineMod,
}

pub struct Network {
    lines: Vec<Line>,
    sample_rate: f32,
    glide: f32,
    sized: bool,
    s: NetSettings,
    /// Rotation between opposite points of the ring.
    cos: f32,
    sin: f32,
}

impl Network {
    pub fn new(sample_rate: f32) -> Self {
        let ms_to = |ms: f32| (ms / 1000.0 * sample_rate).ceil() as usize;
        let max_line = ms_to(RING_MS[LINES - 1].max(DENSE_MS[LINES - 1]) * MAX_SCALE + 2.0 * MAX_MOD_MS) + 16;
        let lines = (0..LINES)
            .map(|i| Line {
                delay: Delay::new(max_line),
                ap: [Allpass::new(ms_to(AP_MS[i][0] * MAX_SCALE) + 8), Allpass::new(ms_to(AP_MS[i][1] * MAX_SCALE) + 8)],
                damper: Damper::default(),
                len: 1000.0,
                len_target: 1000.0,
                ap_len: [100.0, 200.0],
                m: LineMod::new(i),
            })
            .collect();
        Self {
            lines,
            sample_rate,
            glide: 1.0 - (-1.0 / (0.12 * sample_rate)).exp(),
            sized: false,
            s: NetSettings {
                kind: Kind::Dense,
                scale: 1.0,
                diffusion: 0.5,
                t60_low: 2.0,
                t60_mid: 2.0,
                t60_high: 1.0,
                bass_freq: 300.0,
                high_freq: 4000.0,
                motion: Motion::Chorus,
                mod_rate: 1.0,
                mod_depth: 0.0,
                mod_step: 0.0,
                mod_hold: 1,
                mod_jitter: 0.0,
                loop_step: 0.0,
                saturation: 0.0,
            },
            cos: 1.0,
            sin: 0.0,
        }
    }

    pub fn reset(&mut self) {
        for l in &mut self.lines {
            l.delay.reset();
            l.ap.iter_mut().for_each(Allpass::reset);
            l.damper.reset();
            l.m.reset();
            l.len = l.len_target;
        }
        self.sized = false;
    }

    /// Applies new settings. Lengths glide to their new values, so Size changes don't click.
    pub fn update(&mut self, s: &NetSettings) {
        self.s = *s;
        let sr = self.sample_rate;
        let (base, twist) = match s.kind {
            Kind::Ring { twist } => (&RING_MS, twist),
            _ => (&DENSE_MS, 0.0),
        };
        self.cos = (twist * FRAC_PI_2).cos();
        self.sin = (twist * FRAC_PI_2).sin();
        let scale = s.scale.clamp(0.02, MAX_SCALE);
        // Crossfading between two uncorrelated taps loses energy on every pass (mids and highs;
        // the bass stays correlated over the small offsets), so the loop makes up for it
        let depth_ms = s.mod_depth / sr * 1000.0;
        let comp_db = if s.motion == Motion::Random { RANDOM_LOSS_DB * (depth_ms / 0.6).min(1.0) } else { 0.0 };
        for (i, l) in self.lines.iter_mut().enumerate() {
            let max = l.delay.max_delay() - s.mod_depth - 8.0;
            l.len_target = (base[i] * scale / 1000.0 * sr).clamp(s.mod_depth + 8.0, max);
            for k in 0..2 {
                l.ap_len[k] = (AP_MS[i][k] * scale / 1000.0 * sr).clamp(2.0, l.ap[k].max_len() - 2.0);
            }
            if !self.sized {
                l.len = l.len_target;
            }
            let loop_len = l.len_target + l.ap_len[0] + l.ap_len[1];
            l.damper.design(loop_len, s.t60_low, s.t60_mid, s.t60_high, s.bass_freq, s.high_freq, comp_db, sr);
        }
        self.sized = true;
    }

    /// Feeds one stereo sample in and returns the stereo output.
    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let s = self.s;
        let sr = self.sample_rate;
        let mut y = [0.0f32; LINES];
        let mut out = [0.0f32; 2];
        for (i, l) in self.lines.iter_mut().enumerate() {
            l.len += (l.len_target - l.len) * self.glide;
            let (a, b, x) = l.m.next(&s, sr);
            let v = if s.motion == Motion::Random {
                let va = l.delay.tap_frac(l.len + a);
                let vb = l.delay.tap_frac(l.len + b);
                va + (vb - va) * x
            } else {
                l.delay.tap_frac(l.len + a)
            };
            y[i] = v;
            let t1 = l.delay.tap_lin(l.len * INNER[0]);
            let t2 = l.delay.tap_lin(l.len * INNER[1]);
            out[0] += OUT_L[i] * v + 0.5 * INNER_L[i] * (t1 - t2);
            out[1] += OUT_R[i] * v + 0.5 * INNER_R[i] * (t1 + t2);
        }

        // Mix through the matrix (lossless)
        let f = match s.kind {
            Kind::Ring { .. } => {
                let mut p = [0.0f32; LINES];
                for i in 0..LINES {
                    p[i] = y[(i + LINES - 1) % LINES];
                }
                for i in 0..LINES / 2 {
                    let (a, b) = (p[i], p[i + LINES / 2]);
                    p[i] = self.cos * a - self.sin * b;
                    p[i + LINES / 2] = self.sin * a + self.cos * b;
                }
                p
            }
            _ => {
                let mut f = y;
                let mut h = 1;
                while h < LINES {
                    for start in (0..LINES).step_by(h * 2) {
                        for k in start..start + h {
                            let (a, b) = (f[k], f[k + h]);
                            f[k] = a + b;
                            f[k + h] = a - b;
                        }
                    }
                    h *= 2;
                }
                let norm = 1.0 / (LINES as f32).sqrt();
                f.iter_mut().for_each(|v| *v *= norm);
                f
            }
        };

        // Inject the input, diffuse, apply the loss and write the lines
        let g = s.diffusion;
        for (i, l) in self.lines.iter_mut().enumerate() {
            let inj = if i % 2 == 0 { input[0] } else { input[1] };
            let sign = if i % 4 < 2 { 0.5 } else { -0.5 };
            let mut u = f[i] + inj * sign;
            u = l.ap[0].process(u, l.ap_len[0], g);
            u = l.ap[1].process(u, l.ap_len[1], -g);
            u = l.damper.process(u);
            if s.saturation > 0.0 {
                u = saturate(u, s.saturation);
            }
            if s.loop_step > 0.0 {
                u = quantize(u, s.loop_step);
            }
            l.delay.push(u);
        }
        let norm = 0.3;
        [out[0] * norm, out[1] * norm]
    }
}
