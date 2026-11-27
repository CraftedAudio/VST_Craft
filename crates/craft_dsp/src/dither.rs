//! Word-length reduction with TPDF dither and error-feedback noise shaping.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseShaping {
    /// Gentle first-order shaping: a few dB lower overall noise, more above 6 kHz.
    Basic,
    /// Three-tap shaping: lower overall noise, more noise above 10 kHz.
    Optimized,
    /// Nine-tap psychoacoustically weighted shaping (designed for 44.1 kHz).
    Weighted,
}

impl NoiseShaping {
    fn coefficients(self) -> &'static [f32] {
        match self {
            NoiseShaping::Basic => &[1.0],
            NoiseShaping::Optimized => &[1.623, -0.982, 0.109],
            NoiseShaping::Weighted => &[2.412, -3.370, 3.937, -4.174, 3.353, -2.205, 1.281, -0.569, 0.0847],
        }
    }
}

const MAX_TAPS: usize = 9;

/// Dithers and quantizes one channel. Allocation-free.
#[derive(Debug, Clone)]
pub struct Ditherer {
    errors: [f32; MAX_TAPS],
    pos: usize,
    rng: u32,
}

impl Ditherer {
    pub fn new(seed: u32) -> Self {
        Self {
            errors: [0.0; MAX_TAPS],
            pos: 0,
            rng: seed.max(1),
        }
    }

    pub fn reset(&mut self) {
        self.errors = [0.0; MAX_TAPS];
    }

    #[inline]
    fn uniform(&mut self) -> f32 {
        // xorshift32
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32
    }

    /// Quantizes `x` to `bits` (e.g. 16) with 2 LSB peak-to-peak TPDF dither.
    #[inline]
    pub fn process(&mut self, x: f32, bits: u32, shaping: NoiseShaping) -> f32 {
        let scale = (1u64 << (bits - 1)) as f32;
        let lsb = 1.0 / scale;
        let coefs = shaping.coefficients();

        // Error feedback: subtract filtered past quantization errors
        let mut fb = 0.0f32;
        for (i, c) in coefs.iter().enumerate() {
            fb += c * self.errors[(self.pos + MAX_TAPS - i) % MAX_TAPS];
        }
        let v = x - fb;
        let dither = (self.uniform() - self.uniform()) * lsb;
        let y = ((v + dither) * scale).round() / scale;

        // Keep the loop stable if the signal clips hard
        let e = (y - v).clamp(-4.0 * lsb, 4.0 * lsb);
        self.pos = (self.pos + 1) % MAX_TAPS;
        self.errors[self.pos] = e;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_lands_on_the_target_grid() {
        let mut d = Ditherer::new(7);
        for shaping in [NoiseShaping::Basic, NoiseShaping::Optimized, NoiseShaping::Weighted] {
            for n in 0..1000 {
                let x = 0.3 * (n as f32 * 0.01).sin();
                let y = d.process(x, 16, shaping);
                let steps = y * 32768.0;
                assert!((steps - steps.round()).abs() < 1e-3);
                assert!((y - x).abs() < 0.01, "{shaping:?}: error too large");
            }
        }
    }
}
