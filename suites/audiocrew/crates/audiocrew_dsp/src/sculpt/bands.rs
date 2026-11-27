//! Splitting a module's input into up to three bands that sum back to the input (flat in
//! magnitude; with the 12 and 24 dB slopes, through an allpass).
//!
//! - 6 dB: one-pole low-pass and its complement (sums exactly).
//! - 12 dB: second-order Linkwitz-Riley (Q 0.5), high band inverted; sums to a first-order
//!   allpass.
//! - 24 dB: fourth-order Linkwitz-Riley; sums to a second-order allpass.
//!
//! With both splits, the low band goes through the high split's allpass so all three line up.

use super::util::{OnePole, Svf};

#[derive(Debug, Clone, Copy, Default)]
struct Split {
    slope: u8,
    freq: f32,
    one: [OnePole; 2],
    a: [Svf; 2],
    b: [Svf; 2],
    c: [Svf; 2],
    d: [Svf; 2],
    ap1: [OnePole; 2],
    ap2: [Svf; 2],
}

impl Split {
    fn set(&mut self, freq: f32, slope: u8, sr: f32) {
        if freq == self.freq && slope == self.slope {
            return;
        }
        if slope != self.slope {
            *self = Self::default();
        }
        self.freq = freq;
        self.slope = slope;
        for c in 0..2 {
            self.one[c].set(freq, sr);
            self.ap1[c].set(freq, sr);
            match slope {
                12 => {
                    self.a[c].set(freq, 0.5, sr);
                }
                _ => {
                    for f in [&mut self.a[c], &mut self.b[c], &mut self.c[c], &mut self.d[c]] {
                        f.set(freq, std::f32::consts::FRAC_1_SQRT_2, sr);
                    }
                    self.ap2[c].set(freq, std::f32::consts::FRAC_1_SQRT_2, sr);
                }
            }
        }
    }

    /// (low, high) for channel `c`.
    #[inline]
    fn split(&mut self, c: usize, x: f32) -> (f32, f32) {
        match self.slope {
            6 => {
                let lo = self.one[c].lp(x);
                (lo, x - lo)
            }
            12 => {
                let o = self.a[c].process(x);
                (o.lp, -o.hp)
            }
            _ => {
                let lo = self.b[c].lowpass(self.a[c].lowpass(x));
                let hi = self.d[c].highpass(self.c[c].highpass(x));
                (lo, hi)
            }
        }
    }

    /// The allpass a signal needs to line up with a signal split here.
    #[inline]
    fn allpass(&mut self, c: usize, x: f32) -> f32 {
        match self.slope {
            6 => x,
            12 => {
                let lp = self.ap1[c].lp(x);
                2.0 * lp - x
            }
            _ => self.ap2[c].allpass(x),
        }
    }
}

/// The three-band splitter of one module.
#[derive(Debug, Clone, Copy, Default)]
pub struct Splitter {
    lo: Split,
    hi: Split,
    has_lo: bool,
    has_hi: bool,
}

impl Splitter {
    /// `split` = [low/mid, mid/high] in Hz (0 = none); `slope` in dB per octave.
    pub fn set(&mut self, split: [f32; 2], slope: [u8; 2], sr: f32) {
        let (mut lo, mut hi) = (split[0], split[1]);
        if lo > 0.0 && hi > 0.0 && lo > hi * 0.9 {
            lo = hi * 0.9;
        }
        lo = if lo > 0.0 { lo.clamp(20.0, sr * 0.45) } else { 0.0 };
        hi = if hi > 0.0 { hi.clamp(25.0, sr * 0.45) } else { 0.0 };
        self.has_lo = lo > 0.0;
        self.has_hi = hi > 0.0;
        if self.has_lo {
            self.lo.set(lo, slope[0], sr);
        }
        if self.has_hi {
            self.hi.set(hi, slope[1], sr);
        }
    }

    pub fn reset(&mut self) {
        *self = Self { has_lo: self.has_lo, has_hi: self.has_hi, ..Self::default() };
    }

    pub fn is_split(&self) -> bool {
        self.has_lo || self.has_hi
    }

    /// Splits one stereo frame into [low, mid, high].
    #[inline]
    pub fn split(&mut self, x: [f32; 2]) -> [[f32; 2]; 3] {
        let mut out = [[0.0; 2]; 3];
        for c in 0..2 {
            let (low, rest) = if self.has_lo { self.lo.split(c, x[c]) } else { (0.0, x[c]) };
            let (mid, high) = if self.has_hi { self.hi.split(c, rest) } else { (rest, 0.0) };
            let low = if self.has_lo && self.has_hi { self.hi.allpass(c, low) } else { low };
            out[0][c] = low;
            out[1][c] = mid;
            out[2][c] = high;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bands of a sine sum back to a sine of the same level.
    fn sum_level(freq: f32, slopes: [u8; 2]) -> f32 {
        let sr = 48000.0;
        let mut s = Splitter::default();
        s.set([200.0, 3000.0], slopes, sr);
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let x = (std::f32::consts::TAU * freq * i as f32 / sr).sin();
            let b = s.split([x, x]);
            let y = b[0][0] + b[1][0] + b[2][0];
            if i > 24000 {
                peak = peak.max(y.abs());
            }
        }
        peak
    }

    #[test]
    fn bands_sum_flat() {
        for slopes in [[6, 6], [12, 12], [24, 24], [6, 24], [24, 12]] {
            for f in [50.0, 200.0, 700.0, 3000.0, 9000.0] {
                let l = sum_level(f, slopes);
                assert!((l - 1.0).abs() < 0.02, "{slopes:?} {f} Hz: {l}");
            }
        }
    }
}
