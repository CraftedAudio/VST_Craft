//! Reusable, allocation-free DSP building blocks.

/// First-order DC blocking filter: `y[n] = x[n] - x[n-1] + r * y[n-1]`.
#[derive(Debug, Clone, Copy)]
pub struct DcBlocker {
    r: f32,
    x1: f32,
    y1: f32,
}

impl DcBlocker {
    /// `r` close to 1.0 gives a lower cutoff; 0.995 is a sensible default.
    pub fn new(r: f32) -> Self {
        Self { r, x1: 0.0, y1: 0.0 }
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

impl Default for DcBlocker {
    fn default() -> Self {
        Self::new(0.995)
    }
}

/// One-pole coefficient for a time constant in seconds.
#[inline]
pub fn time_coef(seconds: f64, sample_rate: f64) -> f64 {
    if seconds <= 0.0 {
        1.0
    } else {
        1.0 - (-1.0 / (seconds * sample_rate)).exp()
    }
}

/// Peak envelope follower with separate attack and release times.
#[derive(Debug, Clone, Copy, Default)]
pub struct EnvelopeFollower {
    env: f64,
    attack: f64,
    release: f64,
}

impl EnvelopeFollower {
    pub fn set_times(&mut self, attack_s: f64, release_s: f64, sample_rate: f64) {
        self.attack = time_coef(attack_s, sample_rate);
        self.release = time_coef(release_s, sample_rate);
    }

    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        let rect = x.abs();
        let coef = if rect > self.env {
            self.attack
        } else {
            self.release
        };
        self.env += (rect - self.env) * coef;
        self.env
    }

    pub fn value(&self) -> f64 {
        self.env
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
    }
}

/// A fixed-capacity delay line. Allocates only on construction.
#[derive(Debug, Clone)]
pub struct DelayLine {
    buf: Vec<f32>,
    pos: usize,
    delay: usize,
}

impl DelayLine {
    pub fn new(capacity: usize) -> Self {
        Self {
            buf: vec![0.0; capacity.max(1) + 1],
            pos: 0,
            delay: 0,
        }
    }

    /// Sets the delay in samples (clamped to the capacity).
    pub fn set_delay(&mut self, samples: usize) {
        self.delay = samples.min(self.buf.len() - 1);
    }

    pub fn delay(&self) -> usize {
        self.delay
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let len = self.buf.len();
        self.buf[self.pos] = x;
        let out = self.buf[(self.pos + len - self.delay) % len];
        self.pos = (self.pos + 1) % len;
        out
    }

    pub fn reset(&mut self) {
        self.fill(0.0);
    }

    /// Fills the history with `value` (e.g. 1.0 for a line that carries gain values).
    pub fn fill(&mut self, value: f32) {
        self.buf.iter_mut().for_each(|v| *v = value);
    }
}

/// Minimum over the last `window` values, in O(1) amortized time. Allocates only on construction.
#[derive(Debug, Clone)]
pub struct SlidingMin {
    values: Vec<f32>,
    indices: Vec<u64>,
    head: usize,
    len: usize,
    count: u64,
    window: usize,
}

impl SlidingMin {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1) + 1;
        Self {
            values: vec![0.0; cap],
            indices: vec![0; cap],
            head: 0,
            len: 0,
            count: 0,
            window: 1,
        }
    }

    /// Sets the window length (clamped to the capacity).
    pub fn set_window(&mut self, window: usize) {
        self.window = window.clamp(1, self.values.len() - 1);
    }

    pub fn reset(&mut self) {
        self.len = 0;
        self.count = 0;
    }

    #[inline]
    pub fn push(&mut self, x: f32) -> f32 {
        let cap = self.values.len();
        // Drop larger values from the back: they can never be the minimum again
        while self.len > 0 {
            let back = (self.head + self.len - 1) % cap;
            if self.values[back] >= x {
                self.len -= 1;
            } else {
                break;
            }
        }
        let slot = (self.head + self.len) % cap;
        self.values[slot] = x;
        self.indices[slot] = self.count;
        self.len += 1;
        // Drop values that left the window from the front
        while self.indices[self.head] + (self.window as u64) <= self.count {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        self.count += 1;
        self.values[self.head]
    }
}

/// Moving average over the last `len` values. Allocates only on construction.
#[derive(Debug, Clone)]
pub struct BoxAverage {
    ring: Vec<f64>,
    pos: usize,
    len: usize,
    sum: f64,
}

impl BoxAverage {
    pub fn new(capacity: usize, fill: f32) -> Self {
        Self {
            ring: vec![fill as f64; capacity.max(1)],
            pos: 0,
            len: 1,
            sum: fill as f64,
        }
    }

    /// Sets the averaging length, recomputing the running sum from the history.
    pub fn set_len(&mut self, len: usize) {
        let len = len.clamp(1, self.ring.len());
        if len != self.len {
            self.len = len;
            let cap = self.ring.len();
            self.sum = (0..len).map(|i| self.ring[(self.pos + cap - 1 - i) % cap]).sum();
        }
    }

    pub fn reset(&mut self, fill: f32) {
        self.ring.iter_mut().for_each(|v| *v = fill as f64);
        self.sum = fill as f64 * self.len as f64;
    }

    #[inline]
    pub fn push(&mut self, x: f32) -> f32 {
        let cap = self.ring.len();
        let leaving = self.ring[(self.pos + cap - self.len) % cap];
        self.ring[self.pos] = x as f64;
        self.pos = (self.pos + 1) % cap;
        self.sum += x as f64 - leaving;
        (self.sum / self.len as f64) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_min_tracks_the_window() {
        let mut m = SlidingMin::new(16);
        m.set_window(3);
        let out: Vec<f32> = [5.0, 3.0, 4.0, 6.0, 7.0, 2.0, 8.0, 9.0, 9.0]
            .iter()
            .map(|&x| m.push(x))
            .collect();
        assert_eq!(out, vec![5.0, 3.0, 3.0, 3.0, 4.0, 2.0, 2.0, 2.0, 8.0]);
    }

    #[test]
    fn box_average_averages() {
        let mut b = BoxAverage::new(8, 0.0);
        b.set_len(4);
        let out: Vec<f32> = [4.0, 4.0, 4.0, 4.0, 0.0].iter().map(|&x| b.push(x)).collect();
        assert_eq!(out, vec![1.0, 2.0, 3.0, 4.0, 3.0]);
    }

    #[test]
    fn delay_line_delays() {
        let mut d = DelayLine::new(10);
        d.set_delay(3);
        let out: Vec<f32> = (1..=6).map(|i| d.process(i as f32)).collect();
        assert_eq!(out, vec![0.0, 0.0, 0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn dc_blocker_removes_constant_offset() {
        let mut dc = DcBlocker::default();
        let mut y = 0.0;
        for _ in 0..10_000 {
            y = dc.process(1.0);
        }
        assert!(y.abs() < 1e-3, "residual DC: {y}");
    }
}
