use num_complex::Complex64;
use std::f64::consts::PI;

/// Maximum number of second-order sections in one filter (order 32).
pub const MAX_SECTIONS: usize = 16;

/// Normalized biquad coefficients (`a0 == 1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Biquad {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Biquad {
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// Complex response at `z^-1`.
    #[inline]
    pub fn response(&self, zinv: Complex64) -> Complex64 {
        let zinv2 = zinv * zinv;
        let num = self.b0 + zinv * self.b1 + zinv2 * self.b2;
        let den = 1.0 + zinv * self.a1 + zinv2 * self.a2;
        num / den
    }
}

impl Default for Biquad {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// Transposed direct form II state for one biquad section.
#[derive(Debug, Clone, Copy, Default)]
pub struct BiquadState {
    s1: f64,
    s2: f64,
}

impl BiquadState {
    #[inline]
    pub fn process(&mut self, c: &Biquad, x: f64) -> f64 {
        let y = c.b0 * x + self.s1;
        self.s1 = c.b1 * x - c.a1 * y + self.s2;
        self.s2 = c.b2 * x - c.a2 * y;
        y
    }

    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }
}

/// A cascade of second-order sections.
#[derive(Debug, Clone, Copy)]
pub struct Sos {
    sections: [Biquad; MAX_SECTIONS],
    len: usize,
}

impl Default for Sos {
    fn default() -> Self {
        Self::identity()
    }
}

impl Sos {
    pub const fn identity() -> Self {
        Self {
            sections: [Biquad::IDENTITY; MAX_SECTIONS],
            len: 0,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn push(&mut self, section: Biquad) {
        if self.len < MAX_SECTIONS {
            self.sections[self.len] = section;
            self.len += 1;
        }
    }

    pub fn sections(&self) -> &[Biquad] {
        &self.sections[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Multiplies the overall gain of the cascade.
    pub fn scale(&mut self, k: f64) {
        if self.len == 0 {
            self.push(Biquad::IDENTITY);
        }
        let s = &mut self.sections[0];
        s.b0 *= k;
        s.b1 *= k;
        s.b2 *= k;
    }

    /// Complex response at normalized angular frequency `w` (radians/sample).
    pub fn response_at(&self, w: f64) -> Complex64 {
        let zinv = Complex64::from_polar(1.0, -w);
        self.sections()
            .iter()
            .fold(Complex64::new(1.0, 0.0), |acc, s| acc * s.response(zinv))
    }

    /// Magnitude response at `freq` Hz.
    pub fn magnitude(&self, freq: f64, sample_rate: f64) -> f64 {
        self.response_at(2.0 * PI * freq / sample_rate).norm()
    }

    /// Process one sample through the cascade using the given per-section states.
    #[inline]
    pub fn process(&self, states: &mut [BiquadState], x: f64) -> f64 {
        let mut y = x;
        for (s, c) in states.iter_mut().zip(self.sections()) {
            y = s.process(c, y);
        }
        y
    }
}
