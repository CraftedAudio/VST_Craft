//! A state variable filter (topology-preserving transform, after Andrew Simper).
//!
//! Cheap to retune every sample, stable under fast modulation, and gives low, band and high
//! pass outputs at once. Use it for filters that move (feedback loops, sweeps, LFOs); use
//! [`super::design`] for static EQ curves.

use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, Default)]
pub struct Svf {
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    ic1: f32,
    ic2: f32,
}

/// All outputs of one step.
#[derive(Debug, Clone, Copy)]
pub struct SvfOut {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Svf {
    pub fn new(freq: f32, q: f32, sample_rate: f32) -> Self {
        let mut s = Self::default();
        s.set(freq, q, sample_rate);
        s
    }

    /// Sets the cutoff (clamped below Nyquist) and resonance (0.707 = Butterworth).
    pub fn set(&mut self, freq: f32, q: f32, sample_rate: f32) {
        let f = freq.clamp(1.0, sample_rate * 0.49);
        self.g = (PI * f / sample_rate).tan();
        self.k = 1.0 / q.max(0.05);
        self.a1 = 1.0 / (1.0 + self.g * (self.g + self.k));
        self.a2 = self.g * self.a1;
        self.a3 = self.g * self.a2;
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
        SvfOut { low: v2, band: v1, high: x - self.k * v1 - v2 }
    }

    #[inline]
    pub fn lowpass(&mut self, x: f32) -> f32 {
        self.process(x).low
    }

    #[inline]
    pub fn highpass(&mut self, x: f32) -> f32 {
        self.process(x).high
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_at(freq: f32, f_test: f32, high: bool) -> f32 {
        let sr = 48_000.0;
        let mut f = Svf::new(freq, std::f32::consts::FRAC_1_SQRT_2, sr);
        let mut peak = 0.0f32;
        for n in 0..48_000 {
            let x = (2.0 * PI * f_test * n as f32 / sr).sin();
            let y = if high { f.highpass(x) } else { f.lowpass(x) };
            if n > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        peak
    }

    #[test]
    fn butterworth_corners() {
        assert!((gain_at(1000.0, 1000.0, false) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
        assert!(gain_at(1000.0, 100.0, false) > 0.99);
        assert!(gain_at(1000.0, 10_000.0, false) < 0.02);
        assert!(gain_at(1000.0, 10_000.0, true) > 0.99);
        assert!(gain_at(1000.0, 100.0, true) < 0.02);
    }
}
