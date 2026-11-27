//! Reverb building blocks. Nothing here allocates after construction.

use std::f32::consts::TAU;

/// A small deterministic random generator (xorshift32), so renders are repeatable.
#[derive(Debug, Clone, Copy)]
pub struct Rng(u32);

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

    /// Uniform in 0..1.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Uniform in -1..1.
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// A circular delay line with a power-of-two buffer. Read taps before pushing the new sample:
/// `tap(n)` is the sample pushed `n` pushes ago (`n >= 1`).
#[derive(Debug, Clone)]
pub struct Delay {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Delay {
    /// A line that can delay by at least `max` samples (plus room for interpolation).
    pub fn new(max: usize) -> Self {
        let cap = (max + 4).next_power_of_two();
        Self { buf: vec![0.0; cap], mask: cap - 1, pos: 0 }
    }

    /// The longest delay `tap_frac` can read.
    pub fn max_delay(&self) -> f32 {
        (self.mask - 3) as f32
    }

    pub fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.buf[self.pos & self.mask] = x;
        self.pos = self.pos.wrapping_add(1);
    }

    #[inline]
    pub fn tap(&self, n: usize) -> f32 {
        self.buf[self.pos.wrapping_sub(n) & self.mask]
    }

    /// A fractional tap with cubic (Hermite) interpolation; `d >= 1`.
    #[inline]
    pub fn tap_frac(&self, d: f32) -> f32 {
        let d = d.clamp(1.0, self.max_delay());
        let whole = d.floor();
        let t = d - whole;
        let i = whole as usize;
        // Samples around the read point, newest first: x0 is at delay i, x1 at i + 1
        let xm1 = self.tap(i - 1 + usize::from(i == 1));
        let x0 = self.tap(i);
        let x1 = self.tap(i + 1);
        let x2 = self.tap(i + 2);
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * t + c2) * t + c1) * t + x0
    }

    /// A fractional tap with linear interpolation (cheaper, for static or slow taps).
    #[inline]
    pub fn tap_lin(&self, d: f32) -> f32 {
        let d = d.clamp(1.0, self.max_delay());
        let whole = d.floor();
        let t = d - whole;
        let i = whole as usize;
        let a = self.tap(i);
        a + (self.tap(i + 1) - a) * t
    }
}

/// A Schroeder allpass: `w = x + g w[n-M]`, `y = w[n-M] - g w`. Its length can be fractional and
/// can move (for modulated diffusion).
#[derive(Debug, Clone)]
pub struct Allpass {
    line: Delay,
}

impl Allpass {
    pub fn new(max: usize) -> Self {
        Self { line: Delay::new(max) }
    }

    pub fn reset(&mut self) {
        self.line.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32, len: f32, g: f32) -> f32 {
        let wd = self.line.tap_lin(len);
        let w = x + g * wd;
        self.line.push(w);
        wd - g * w
    }

    pub fn max_len(&self) -> f32 {
        self.line.max_delay()
    }
}

/// A one-pole low pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct OnePole {
    z: f32,
    a: f32,
}

impl OnePole {
    pub fn set(&mut self, freq: f32, sample_rate: f32) {
        self.a = 1.0 - (-TAU * freq.clamp(1.0, sample_rate * 0.49) / sample_rate).exp();
    }

    pub fn reset(&mut self) {
        self.z = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.z += self.a * (x - self.z);
        self.z
    }
}

/// The loss of one loop pass: a broadband gain with a low shelf (bass decay multiplier) and a
/// high shelf (high frequency damping). Each shelf splits the signal into exactly complementary
/// one-pole bands, so the gain at any frequency stays between the band gains and the loop can't
/// gain energy.
#[derive(Debug, Clone, Copy, Default)]
pub struct Damper {
    low: OnePole,
    high: OnePole,
    gain: f32,
    low_ratio: f32,
    high_ratio: f32,
}

impl Damper {
    pub fn reset(&mut self) {
        self.low.reset();
        self.high.reset();
    }

    /// `len` is the loop length this damper is responsible for, in samples; `t60` the decay times
    /// in seconds of the low band, the mids and the highs. `mid_boost_db` makes up for a loss
    /// elsewhere in the loop that only affects the mids and highs (never above unity gain).
    #[allow(clippy::too_many_arguments)]
    pub fn design(&mut self, len: f32, t60_low: f32, t60_mid: f32, t60_high: f32, bass_freq: f32, high_freq: f32, mid_boost_db: f32, sample_rate: f32) {
        let per_pass = |t60: f32, boost_db: f32| (10f32.powf((-60.0 * len / (t60.max(0.01) * sample_rate) + boost_db) / 20.0)).min(0.99997);
        let g_low = per_pass(t60_low, 0.0);
        let g_mid = per_pass(t60_mid, mid_boost_db);
        let g_high = per_pass(t60_high, mid_boost_db);
        self.gain = g_mid;
        self.low_ratio = g_low / g_mid.max(1e-9);
        self.high_ratio = g_high / g_mid.max(1e-9);
        self.low.set(bass_freq, sample_rate);
        self.high.set(high_freq, sample_rate);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let lo = self.low.process(x);
        let y = self.low_ratio * lo + (x - lo);
        let lo2 = self.high.process(y);
        (lo2 + self.high_ratio * (y - lo2)) * self.gain
    }
}

/// A fast sine for modulation (about 0.1 % error), for a phase in 0..TAU.
#[inline]
pub fn fast_sin(phase: f32) -> f32 {
    // Map to -PI..PI, then a parabola with one correction step
    let x = if phase > std::f32::consts::PI { phase - TAU } else { phase };
    const B: f32 = 4.0 / std::f32::consts::PI;
    const C: f32 = -4.0 / (std::f32::consts::PI * std::f32::consts::PI);
    let y = B * x + C * x * x.abs();
    0.225 * (y * y.abs() - y) + y
}

/// Advances a phase in 0..TAU.
#[inline]
pub fn advance(phase: &mut f32, inc: f32) {
    *phase += inc;
    while *phase >= TAU {
        *phase -= TAU;
    }
}

/// Fixed-point style quantization toward zero, as old converters and integer DSPs did. Rounding
/// toward zero (rather than to nearest) can only remove energy, so loops can't get stuck in
/// limit cycles.
#[inline]
pub fn quantize(x: f32, step: f32) -> f32 {
    if step <= 0.0 {
        x
    } else {
        (x / step).trunc() * step
    }
}

/// The quantization step of a signed fixed-point format with `bits` bits (full scale = 1.0).
pub fn step_for_bits(bits: u32) -> f32 {
    if bits == 0 {
        0.0
    } else {
        1.0 / (1u32 << (bits - 1)) as f32
    }
}

/// Gentle tape-like saturation: linear for small signals, rounding off near full scale.
#[inline]
pub fn saturate(x: f32, amount: f32) -> f32 {
    if amount <= 0.0 {
        return x;
    }
    let k = 1.0 + 3.0 * amount;
    // Rational tanh approximation (exact slope at zero, saturates at +-1)
    let v = (x * k).clamp(-3.0, 3.0);
    let v2 = v * v;
    v * (27.0 + v2) / (27.0 + 9.0 * v2) / k
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_taps_line_up() {
        let mut d = Delay::new(64);
        for i in 0..40 {
            d.push(i as f32);
        }
        assert_eq!(d.tap(1), 39.0);
        assert_eq!(d.tap(10), 30.0);
        assert!((d.tap_frac(10.5) - 29.5).abs() < 1e-4);
        assert!((d.tap_lin(3.25) - 36.75).abs() < 1e-4);
    }

    #[test]
    fn damper_never_gains() {
        let sr = 48_000.0;
        let mut d = Damper::default();
        d.design(3000.0, 8.0, 2.0, 0.3, 300.0, 4000.0, 0.0, sr);
        for f in [30.0f32, 200.0, 1000.0, 5000.0, 15000.0] {
            let mut peak = 0.0f32;
            for n in 0..20_000 {
                let y = d.process((TAU * f * n as f32 / sr).sin());
                if n > 10_000 {
                    peak = peak.max(y.abs());
                }
            }
            assert!(peak < 1.0, "{f} Hz: {peak}");
        }
    }

    #[test]
    fn quantize_moves_toward_zero() {
        let s = step_for_bits(8);
        assert_eq!(quantize(0.3 * s, s), 0.0);
        assert_eq!(quantize(-1.7 * s, s), -s);
    }
}
