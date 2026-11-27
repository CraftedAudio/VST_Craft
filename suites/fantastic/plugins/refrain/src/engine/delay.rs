//! Delay buffers and the two ways of reading them when the time changes.
//!
//! - **Tape**: the read position glides to the new time, so the pitch bends while it moves,
//!   like a tape echo whose motor speed changes.
//! - **Stretch**: reading always runs at normal speed; a new time is reached by crossfading to a
//!   second read head, in short grains while the time keeps moving, so the pitch stays put.

/// A circular buffer with 4-point (Hermite) interpolated reads.
pub struct DelayLine {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl DelayLine {
    pub fn new(max_samples: usize) -> Self {
        let len = (max_samples + 8).next_power_of_two();
        Self { buf: vec![0.0; len], mask: len - 1, pos: 0 }
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.pos = (self.pos + 1) & self.mask;
        self.buf[self.pos] = x;
    }

    /// The sample `delay` samples ago (fractional; 0 is the newest).
    #[inline]
    pub fn read(&self, delay: f32) -> f32 {
        let d = delay.clamp(1.0, (self.buf.len() - 4) as f32);
        let i = d as usize;
        let f = d - i as f32;
        let at = |k: usize| self.buf[(self.pos.wrapping_sub(k)) & self.mask];
        let (y0, y1, y2, y3) = (at(i.saturating_sub(1)), at(i), at(i + 1), at(i + 2));
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * f + c2) * f + c1) * f + y1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMode {
    Tape,
    Stretch,
}

/// Where one channel reads, and how it follows time changes.
#[derive(Debug, Clone, Copy)]
pub struct Reader {
    /// Tape: the current (gliding) delay. Stretch: head A's delay.
    pub a: f32,
    /// Stretch: head B's delay, and how far the crossfade from A to B has come.
    pub b: f32,
    pub fade: f32,
    fading: bool,
    fade_step: f32,
}

impl Reader {
    pub fn new(delay: f32) -> Self {
        Self { a: delay, b: delay, fade: 0.0, fading: false, fade_step: 0.0 }
    }

    pub fn jump(&mut self, delay: f32) {
        *self = Self::new(delay);
    }

    /// Advances by one sample towards `target` (samples). Returns the heads and their weights:
    /// `[(delay, weight); 2]`.
    #[inline]
    pub fn step(&mut self, target: f32, mode: ReadMode, sample_rate: f32) -> [(f32, f32); 2] {
        match mode {
            ReadMode::Tape => {
                // A critically smooth glide, with the pitch change limited to about an octave
                let diff = target - self.a;
                let max = 0.5;
                let mut step = (diff * (6.0 / sample_rate)).clamp(-max, max);
                // Near the end, a minimum speed (tiny steps would vanish in single precision)
                if step.abs() < 1e-3 {
                    step = diff.clamp(-1e-3, 1e-3);
                }
                self.a += step;
                self.fading = false;
                [(self.a, 1.0), (self.a, 0.0)]
            }
            ReadMode::Stretch => {
                if !self.fading && (target - self.a).abs() > 0.5 {
                    // A grain: 30 ms, or shorter for short delays
                    let len = (0.03 * sample_rate).min(0.5 * target.max(self.a)).max(32.0);
                    self.b = target;
                    self.fade = 0.0;
                    self.fade_step = 1.0 / len;
                    self.fading = true;
                }
                if self.fading {
                    self.fade += self.fade_step;
                    if self.fade >= 1.0 {
                        self.a = self.b;
                        self.fade = 0.0;
                        self.fading = false;
                    }
                }
                let w = self.fade;
                // Equal power
                let (ga, gb) = ((w * std::f32::consts::FRAC_PI_2).cos(), (w * std::f32::consts::FRAC_PI_2).sin());
                [(self.a, ga), (self.b, gb)]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolated_reads_hit_samples_and_midpoints() {
        let mut d = DelayLine::new(64);
        for i in 0..20 {
            d.push(i as f32);
        }
        assert!((d.read(1.0) - 18.0).abs() < 1e-5);
        assert!((d.read(4.5) - 14.5).abs() < 1e-4);
    }

    #[test]
    fn stretch_never_reads_between_the_old_and_new_time() {
        let mut r = Reader::new(1000.0);
        for _ in 0..4000 {
            let heads = r.step(3000.0, ReadMode::Stretch, 48_000.0);
            for (d, w) in heads {
                if w > 1e-3 {
                    assert!(d == 1000.0 || d == 3000.0, "{d}");
                }
            }
        }
        assert_eq!(r.a, 3000.0);
    }

    #[test]
    fn tape_glides() {
        let mut r = Reader::new(1000.0);
        let first = r.step(2000.0, ReadMode::Tape, 48_000.0)[0].0;
        assert!(first > 1000.0 && first < 1001.0);
        for _ in 0..3 * 48_000 {
            r.step(2000.0, ReadMode::Tape, 48_000.0);
        }
        assert!((r.a - 2000.0).abs() < 0.01);
    }
}
