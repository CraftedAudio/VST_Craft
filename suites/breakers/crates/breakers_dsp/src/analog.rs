//! Mains hum, noise floor and the harmonic coloration of amplifier stages.

use craft_dsp::dsp::DcBlocker;
use std::f32::consts::TAU;

/// The power supply being modeled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mains {
    Off,
    Hz50,
    Hz60,
}

/// Hum and hiss of a unit's power supply and electronics.
pub struct Hum {
    sample_rate: f32,
    phase: f32,
    noise: u32,
}

impl Hum {
    pub fn new(sample_rate: f32, seed: u32) -> Self {
        Self { sample_rate, phase: 0.0, noise: seed.max(1) }
    }

    /// The next sample of hum plus noise. `hum_db` is the hum level at 60 Hz (50 Hz supplies
    /// hum about 2 dB louder); `noise_db` the noise floor.
    #[inline]
    pub fn next(&mut self, mains: Mains, hum_db: f32, noise_db: f32) -> f32 {
        let (freq, level) = match mains {
            Mains::Off => return 0.0,
            Mains::Hz50 => (50.0, hum_db + 2.0),
            Mains::Hz60 => (60.0, hum_db),
        };
        self.phase += freq / self.sample_rate;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let p = self.phase * TAU;
        // Rectifier buzz: a strong second harmonic over the fundamental
        let hum = (p.sin() + 0.6 * (2.0 * p).sin() + 0.25 * (3.0 * p).sin()) * 10f32.powf(level / 20.0) / 1.4;
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        let white = (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
        hum + white * 1.73 * 10f32.powf(noise_db / 20.0)
    }
}

/// Harmonic coloration of an amplifier stage: `even` adds second harmonic (tubes, transformers),
/// `odd` soft symmetric saturation (transistors). Both are unity gain for small signals, and
/// the result is DC-free.
pub struct Color {
    dc: DcBlocker,
}

impl Default for Color {
    fn default() -> Self {
        Self { dc: DcBlocker::new(0.9995) }
    }
}

impl Color {
    /// A stage running at `factor` times the base rate, with the same DC cutoff.
    pub fn oversampled(factor: usize) -> Self {
        Self { dc: DcBlocker::new(0.9995f32.powf(1.0 / factor.max(1) as f32)) }
    }

    pub fn reset(&mut self) {
        self.dc.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32, even: f32, odd: f32) -> f32 {
        let mut y = x;
        if odd > 0.0 {
            let v = x * odd;
            let v2 = v * v;
            y = (v * (27.0 + v2) / (27.0 + 9.0 * v2)).clamp(-1.0, 1.0) / odd;
        }
        if even > 0.0 {
            y += even * y * y;
        }
        self.dc.process(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hum_levels() {
        let rms = |mains| {
            let mut h = Hum::new(48_000.0, 1);
            let x: Vec<f32> = (0..48_000).map(|_| h.next(mains, -80.0, -200.0)).collect();
            10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).log10()
        };
        assert_eq!(rms(Mains::Off), f32::NEG_INFINITY);
        let (h50, h60) = (rms(Mains::Hz50), rms(Mains::Hz60));
        assert!((h60 + 83.0).abs() < 2.0, "{h60}");
        assert!((h50 - h60 - 2.0).abs() < 0.3);
    }

    #[test]
    fn color_is_transparent_at_low_levels() {
        let mut c = Color::default();
        let mut err = 0.0f32;
        for i in 0..48_000 {
            let x = 0.001 * (i as f32 * 0.01).sin();
            let y = c.process(x, 0.08, 1.0);
            if i > 24_000 {
                err = err.max((y - x).abs());
            }
        }
        assert!(err < 1e-4, "{err}");
    }
}
