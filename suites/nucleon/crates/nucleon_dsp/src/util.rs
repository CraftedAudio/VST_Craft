//! Small helpers shared by the modules.

/// Largest block any module is handed at once. Hosts' buffers are split into pieces this long.
pub const MAX_BLOCK: usize = 256;

#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db * 0.05)
}

#[inline]
pub fn gain_to_db(g: f32) -> f32 {
    20.0 * (g.abs() + 1e-12).log10()
}

/// One-pole smoothing coefficient for a time constant in milliseconds.
#[inline]
pub fn coef(ms: f32, sample_rate: f32) -> f32 {
    if ms <= 0.0 {
        1.0
    } else {
        1.0 - (-1.0 / (ms * 0.001 * sample_rate)).exp()
    }
}

/// The same per block of `n` samples (the coefficient that covers `n` steps at once).
#[inline]
pub fn block_coef(ms: f32, sample_rate: f32, n: usize) -> f32 {
    if ms <= 0.0 {
        1.0
    } else {
        1.0 - (-(n as f32) / (ms * 0.001 * sample_rate)).exp()
    }
}

/// A value that glides linearly to its target over a fixed time, for clickless gain changes.
#[derive(Debug, Clone, Copy)]
pub struct Ramp {
    pub value: f32,
    target: f32,
    step: f32,
    left: u32,
}

impl Ramp {
    pub fn new(value: f32) -> Self {
        Self { value, target: value, step: 0.0, left: 0 }
    }

    /// Glides to `target` over `samples` samples.
    pub fn set(&mut self, target: f32, samples: u32) {
        if (target - self.target).abs() < 1e-9 && self.left == 0 {
            return;
        }
        self.target = target;
        if samples == 0 {
            self.value = target;
            self.left = 0;
        } else {
            self.step = (target - self.value) / samples as f32;
            self.left = samples;
        }
    }

    pub fn jump(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.left = 0;
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        if self.left > 0 {
            self.left -= 1;
            self.value = if self.left == 0 { self.target } else { self.value + self.step };
        }
        self.value
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_moving(&self) -> bool {
        self.left > 0
    }
}

/// xorshift32 noise.
#[derive(Debug, Clone, Copy)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// Uniform in 0..1.
    #[inline]
    pub fn uniform(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Uniform in -1..1.
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.uniform() * 2.0 - 1.0
    }
}

/// A fixed delay for a block-processed pair of channels (delay compensation of dry paths).
#[derive(Debug, Clone)]
pub struct BlockDelay {
    buf: [Vec<f32>; 2],
    pos: usize,
    delay: usize,
}

impl BlockDelay {
    pub fn new(capacity: usize) -> Self {
        let n = capacity + 1;
        Self { buf: [vec![0.0; n], vec![0.0; n]], pos: 0, delay: 0 }
    }

    pub fn set_delay(&mut self, samples: usize) {
        let samples = samples.min(self.buf[0].len() - 1);
        if samples != self.delay {
            self.delay = samples;
            self.reset();
        }
    }

    pub fn delay(&self) -> usize {
        self.delay
    }

    pub fn reset(&mut self) {
        self.buf.iter_mut().for_each(|b| b.fill(0.0));
    }

    /// Delays one frame.
    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.delay == 0 {
            return (l, r);
        }
        let len = self.buf[0].len();
        self.buf[0][self.pos] = l;
        self.buf[1][self.pos] = r;
        let read = (self.pos + len - self.delay) % len;
        self.pos = (self.pos + 1) % len;
        (self.buf[0][read], self.buf[1][read])
    }

    /// Delays a block in place.
    pub fn process_block(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.delay == 0 {
            return;
        }
        for i in 0..l.len() {
            let (a, b) = self.process(l[i], r[i]);
            l[i] = a;
            r[i] = b;
        }
    }
}

/// Soft saturation that is transparent below about -6 dBFS and never exceeds 1.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a < 0.5 {
        x
    } else {
        // 0.5 + 0.5 * tanh((a - 0.5) / 0.5): continuous in value and slope at 0.5
        x.signum() * (0.5 + 0.5 * ((a - 0.5) * 2.0).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_reaches_target() {
        let mut r = Ramp::new(0.0);
        r.set(1.0, 4);
        let v: Vec<f32> = (0..6).map(|_| r.next()).collect();
        assert_eq!(v, vec![0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn block_delay_delays() {
        let mut d = BlockDelay::new(8);
        d.set_delay(3);
        let out: Vec<f32> = (1..=6).map(|i| d.process(i as f32, 0.0).0).collect();
        assert_eq!(out, vec![0.0, 0.0, 0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn soft_clip_is_bounded_and_continuous() {
        assert!((soft_clip(0.3) - 0.3).abs() < 1e-7);
        assert!(soft_clip(100.0) <= 1.0);
        assert!((soft_clip(0.5001) - soft_clip(0.4999)).abs() < 1e-3);
    }
}
