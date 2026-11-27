//! Small helpers shared by the effects.

use std::f32::consts::PI;

/// A fast xorshift generator (deterministic, allocation-free).
#[derive(Debug, Clone, Copy)]
pub struct Rng(pub u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut s = self.0;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.0 = s;
        s
    }

    /// Uniform in [0, 1).
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Uniform in [-1, 1).
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

#[inline]
pub fn gain_to_db(g: f32) -> f32 {
    20.0 * g.max(1e-9).log10()
}

/// One-pole smoothing coefficient for a time constant (seconds).
#[inline]
pub fn coef(seconds: f32, sr: f32) -> f32 {
    if seconds <= 0.0 {
        1.0
    } else {
        1.0 - (-1.0 / (seconds * sr)).exp()
    }
}

/// tanh, accurate to about 1e-4 and much faster.
#[inline]
pub fn tanh(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let x2 = x * x;
    let a = x * (135135.0 + x2 * (17325.0 + x2 * (378.0 + x2)));
    let b = 135135.0 + x2 * (62370.0 + x2 * (3150.0 + x2 * 28.0));
    a / b
}

/// 4-point cubic Hermite interpolation at fraction `f` between `x0` and `x1`.
#[inline]
pub fn hermite(xm: f32, x0: f32, x1: f32, x2: f32, f: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm);
    let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
    ((c3 * f + c2) * f + c1) * f + x0
}

/// Frequency of a MIDI note.
#[inline]
pub fn midi_hz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

/// A stereo ring buffer with fractional reads.
#[derive(Clone)]
pub struct Ring {
    buf: [Vec<f32>; 2],
    mask: usize,
    pos: usize,
}

impl Ring {
    /// Holds at least `len` samples per channel.
    pub fn new(len: usize) -> Self {
        let n = len.max(4).next_power_of_two();
        Self { buf: [vec![0.0; n], vec![0.0; n]], mask: n - 1, pos: 0 }
    }

    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    pub fn reset(&mut self) {
        self.buf[0].fill(0.0);
        self.buf[1].fill(0.0);
    }

    #[inline]
    pub fn push(&mut self, x: [f32; 2]) {
        self.pos = (self.pos + 1) & self.mask;
        self.buf[0][self.pos] = x[0];
        self.buf[1][self.pos] = x[1];
    }

    /// The sample `delay` samples back (0 = the newest).
    #[inline]
    pub fn tap(&self, c: usize, delay: usize) -> f32 {
        self.buf[c][self.pos.wrapping_sub(delay) & self.mask]
    }

    /// A fractional delay (cubic). `delay` must be at least 1 and below the capacity minus 3.
    #[inline]
    pub fn read(&self, c: usize, delay: f32) -> f32 {
        let d = delay.max(1.0);
        let i = d.floor();
        let f = d - i;
        let i = i as usize;
        let b = &self.buf[c];
        let at = |k: usize| b[self.pos.wrapping_sub(k) & self.mask];
        // Reading backwards in time: sample i is older than i - 1
        hermite(at(i - 1), at(i), at(i + 1), at(i + 2), f)
    }

    /// A fractional delay (linear), cheaper for long modulated reads.
    #[inline]
    pub fn read_linear(&self, c: usize, delay: f32) -> f32 {
        let d = delay.max(0.0);
        let i = d.floor();
        let f = d - i;
        let i = i as usize;
        let b = &self.buf[c];
        let a = b[self.pos.wrapping_sub(i) & self.mask];
        let n = b[self.pos.wrapping_sub(i + 1) & self.mask];
        a + (n - a) * f
    }
}

/// One-pole filters (lowpass and the complementary highpass).
#[derive(Debug, Clone, Copy, Default)]
pub struct OnePole {
    pub z: f32,
    pub a: f32,
}

impl OnePole {
    pub fn set(&mut self, hz: f32, sr: f32) {
        self.a = 1.0 - (-2.0 * PI * hz.clamp(1.0, sr * 0.49) / sr).exp();
    }

    #[inline]
    pub fn lp(&mut self, x: f32) -> f32 {
        self.z += (x - self.z) * self.a;
        self.z
    }

    #[inline]
    pub fn hp(&mut self, x: f32) -> f32 {
        x - self.lp(x)
    }
}

/// A topology-preserving state variable filter with every output at once. Cheap to retune.
#[derive(Debug, Clone, Copy, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct SvfOut {
    pub lp: f32,
    pub bp: f32,
    pub hp: f32,
}

impl Svf {
    pub fn new(hz: f32, q: f32, sr: f32) -> Self {
        let mut s = Self::default();
        s.set(hz, q, sr);
        s
    }

    #[inline]
    pub fn set(&mut self, hz: f32, q: f32, sr: f32) {
        let g = (PI * hz.clamp(5.0, sr * 0.49) / sr).tan();
        self.set_g(g, 1.0 / q.max(0.05));
    }

    /// Sets the prewarped gain `g = tan(pi f / sr)` and damping `k = 1 / Q` directly.
    #[inline]
    pub fn set_g(&mut self, g: f32, k: f32) {
        self.g = g;
        self.k = k;
        self.a1 = 1.0 / (1.0 + g * (g + k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> SvfOut {
        let v3 = x - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        SvfOut { lp: v2, bp: v1, hp: x - self.k * v1 - v2 }
    }

    #[inline]
    pub fn lowpass(&mut self, x: f32) -> f32 {
        self.process(x).lp
    }

    #[inline]
    pub fn highpass(&mut self, x: f32) -> f32 {
        self.process(x).hp
    }

    /// Allpass: lp - k*bp + hp.
    #[inline]
    pub fn allpass(&mut self, x: f32) -> f32 {
        let o = self.process(x);
        o.lp - self.k * o.bp + o.hp
    }

    pub fn k(&self) -> f32 {
        self.k
    }

    pub fn state_is_finite(&self) -> bool {
        self.ic1.is_finite() && self.ic2.is_finite()
    }
}

/// A fast approximation of tan(pi * x) for x in [0, 0.49], used to retune filters every sample.
#[inline]
pub fn tan_pi(x: f32) -> f32 {
    // [5/4] Pade approximant; its pole sits almost exactly at pi/2
    let a = PI * x.clamp(0.0, 0.497);
    let a2 = a * a;
    a * (945.0 - 105.0 * a2 + a2 * a2) / (945.0 - 420.0 * a2 + 15.0 * a2 * a2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_tan_is_close() {
        for i in 1..490 {
            let x = i as f32 / 1000.0;
            let exact = (PI * x).tan();
            let approx = tan_pi(x);
            assert!((approx - exact).abs() / exact < 0.01, "x={x} {approx} vs {exact}");
        }
    }

    #[test]
    fn fast_tanh_is_close() {
        for i in -60..60 {
            let x = i as f32 / 10.0;
            assert!((tanh(x) - x.tanh()).abs() < 2e-3, "{x}");
        }
    }

    #[test]
    fn ring_reads_back() {
        let mut r = Ring::new(64);
        for i in 0..40 {
            r.push([i as f32, -(i as f32)]);
        }
        assert_eq!(r.tap(0, 0), 39.0);
        assert_eq!(r.tap(1, 5), -34.0);
        assert!((r.read(0, 5.5) - 33.5).abs() < 1e-4);
        assert!((r.read_linear(0, 2.25) - 36.75).abs() < 1e-4);
    }
}
