//! Nonlinear mode: a dense tapped line without feedback, whose tap gains follow an envelope that
//! morphs from truncated (decaying, then cut) through gated (flat, then cut) to reverse (rising,
//! then cut). Allpasses after the taps smear them into a dense burst.

use crate::blocks::{Allpass, Delay, Rng};

const TAPS: usize = 48;
pub const MAX_SECONDS: f32 = 1.3;
const POST_MS: [[f32; 3]; 2] = [[3.1, 4.7, 6.3], [3.4, 5.1, 6.9]];

pub struct Nonlinear {
    lines: [Delay; 2],
    /// Tap positions (fraction of the length) and signs, per channel.
    pos: [[f32; TAPS]; 2],
    sign: [[f32; TAPS]; 2],
    gains: [f32; TAPS],
    post: [[Allpass; 3]; 2],
    post_len: [[f32; 3]; 2],
    len: f32,
    len_target: f32,
    glide: f32,
    sized: bool,
    diffusion: f32,
    sample_rate: f32,
}

impl Nonlinear {
    pub fn new(sample_rate: f32) -> Self {
        let max = (MAX_SECONDS * sample_rate) as usize + 8;
        let ms = |v: f32| (v / 1000.0 * sample_rate) as usize + 8;
        let mut rng = Rng::new(0x2545_f491);
        let mut pos = [[0.0; TAPS]; 2];
        let mut sign = [[0.0; TAPS]; 2];
        for c in 0..2 {
            for k in 0..TAPS {
                pos[c][k] = ((k as f32 + 0.1 + 0.8 * rng.unit()) / TAPS as f32).min(0.999);
                sign[c][k] = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
            }
        }
        Self {
            lines: [Delay::new(max), Delay::new(max)],
            pos,
            sign,
            gains: [0.0; TAPS],
            post: std::array::from_fn(|c| std::array::from_fn(|k| Allpass::new(ms(POST_MS[c][k])))),
            post_len: std::array::from_fn(|c| std::array::from_fn(|k| POST_MS[c][k] / 1000.0 * sample_rate)),
            len: 1000.0,
            len_target: 1000.0,
            glide: 1.0 - (-1.0 / (0.08 * sample_rate)).exp(),
            sized: false,
            diffusion: 0.5,
            sample_rate,
        }
    }

    pub fn reset(&mut self) {
        self.lines.iter_mut().for_each(Delay::reset);
        self.post.iter_mut().flatten().for_each(Allpass::reset);
        self.sized = false;
    }

    /// `seconds` is the burst length; `shape` 0 = truncated, 0.5 = gated, 1 = reverse.
    pub fn update(&mut self, seconds: f32, shape: f32, diffusion: f32) {
        self.len_target = (seconds.clamp(0.01, MAX_SECONDS - 0.01) * self.sample_rate).max(16.0);
        if !self.sized {
            self.len = self.len_target;
            self.sized = true;
        }
        self.diffusion = diffusion;
        let k = -4.5 + 9.0 * shape.clamp(0.0, 1.0);
        let mut energy = 0.0;
        for (j, g) in self.gains.iter_mut().enumerate() {
            let t = (j as f32 + 0.5) / TAPS as f32;
            // Soften the very first and last taps a little, so the cut isn't a click
            let edge = (t / 0.03).min(1.0) * ((1.0 - t) / 0.03).min(1.0);
            *g = (k * t).exp() * edge;
            energy += *g * *g;
        }
        // Equal energy whatever the shape, about the level of a reverb tail of similar length
        let norm = 0.9 / energy.max(1e-9).sqrt();
        self.gains.iter_mut().for_each(|g| *g *= norm);
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.len += (self.len_target - self.len) * self.glide;
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            self.lines[c].push(x[c]);
            let line = &self.lines[c];
            let mut acc = 0.0;
            for k in 0..TAPS {
                acc += self.gains[k] * self.sign[c][k] * line.tap_lin(1.0 + self.pos[c][k] * self.len);
            }
            for (ap, &len) in self.post[c].iter_mut().zip(&self.post_len[c]) {
                acc = ap.process(acc, len, self.diffusion);
            }
            out[c] = acc;
        }
        out
    }
}
