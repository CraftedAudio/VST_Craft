//! A state variable filter (topology-preserving transform, after Andrew Simper).
//!
//! Source: A. Simper, "Linear Trapezoidal Integrated SVF" (technical paper, 2013), which
//! derives the low, band and high pass outputs and the bell response used by [`SvfBell`].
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

    /// Bandpass output normalized to 0 dB gain at the center frequency.
    #[inline]
    pub fn bandpass_unit(&mut self, x: f32) -> f32 {
        self.process(x).band * self.k
    }
}

/// A peaking / bell state variable filter (topology-preserving transform, after Andrew Simper).
///
/// Safe to modulate frequency, Q and gain every block or sample without zipper noise or
/// instability.
#[derive(Debug, Clone, Copy)]
pub struct SvfBell {
    a1: f32,
    a2: f32,
    a3: f32,
    m1: f32,
    ic1: f32,
    ic2: f32,
}

impl Default for SvfBell {
    fn default() -> Self {
        Self {
            a1: 1.0,
            a2: 0.0,
            a3: 0.0,
            m1: 0.0,
            ic1: 0.0,
            ic2: 0.0,
        }
    }
}

impl SvfBell {
    pub fn new(freq: f32, q: f32, gain_db: f32, sample_rate: f32) -> Self {
        let mut s = Self::default();
        s.set(freq, q, gain_db, sample_rate);
        s
    }

    /// Sets the center frequency, Q, and gain in dB.
    pub fn set(&mut self, freq: f32, q: f32, gain_db: f32, sample_rate: f32) {
        let f = freq.clamp(1.0, sample_rate * 0.49);
        let g = (PI * f / sample_rate).tan();
        let a = 10f32.powf(gain_db / 40.0);
        let k = 1.0 / (q.max(0.05) * a);
        self.a1 = 1.0 / (1.0 + g * (g + k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
        self.m1 = k * (a * a - 1.0);
    }

    /// Sets the filter to unity gain (0 dB).
    pub fn set_flat(&mut self) {
        self.m1 = 0.0;
    }

    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let v3 = x - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        x + self.m1 * v1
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

    #[test]
    fn svf_bell_zero_db_is_bit_flat() {
        let sr = 48_000.0;
        let mut bell = SvfBell::new(1000.0, 2.0, 0.0, sr);
        for n in 0..4096 {
            let x = (2.0 * PI * 440.0 * n as f32 / sr).sin() * 0.75;
            let y = bell.process(x);
            assert_eq!(x, y, "0 dB SvfBell should be bit-flat");
        }
        bell.set(1000.0, 2.0, -12.0, sr);
        bell.set_flat();
        for n in 0..512 {
            let x = (2.0 * PI * 440.0 * n as f32 / sr).sin() * 0.5;
            assert_eq!(bell.process(x), x);
        }
    }

    #[test]
    fn svf_bell_cut_and_boost_accuracy() {
        let sr = 48_000.0;
        let measure_db = |freq: f32, q: f32, gain_db: f32, f_test: f32| -> f32 {
            let mut bell = SvfBell::new(freq, q, gain_db, sr);
            let mut peak = 0.0f32;
            for n in 0..48_000 {
                let x = (2.0 * PI * f_test * n as f32 / sr).sin();
                let y = bell.process(x);
                if n > 24_000 {
                    peak = peak.max(y.abs());
                }
            }
            20.0 * (peak + 1e-12).log10()
        };

        let cut = measure_db(1000.0, 2.0, -12.0, 1000.0);
        assert!((cut + 12.0).abs() < 0.15, "cut={cut}");
        let boost = measure_db(1000.0, 2.0, 6.0, 1000.0);
        assert!((boost - 6.0).abs() < 0.15, "boost={boost}");
        let low = measure_db(1000.0, 2.0, -12.0, 100.0);
        assert!(low.abs() < 0.25, "low={low}");
        let high = measure_db(1000.0, 2.0, -12.0, 10_000.0);
        assert!(high.abs() < 0.25, "high={high}");
    }

    #[test]
    fn svf_bandpass_unit_has_unity_center_gain() {
        let sr = 48_000.0;
        let mut f = Svf::new(1500.0, 4.0, sr);
        let mut peak = 0.0f32;
        for n in 0..48_000 {
            let x = (2.0 * PI * 1500.0 * n as f32 / sr).sin();
            let y = f.bandpass_unit(x);
            if n > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        assert!((peak - 1.0).abs() < 0.02, "peak={peak}");
    }

    #[test]
    fn svf_bell_fast_modulation_is_stable() {
        let sr = 48_000.0;
        let mut bell = SvfBell::new(1000.0, 4.0, -6.0, sr);
        for n in 0..48_000 {
            let freq = 200.0 + 4000.0 * (0.5 + 0.5 * (2.0 * PI * 7.0 * n as f32 / sr).sin());
            let gain = -24.0 * (0.5 + 0.5 * (2.0 * PI * 13.0 * n as f32 / sr).sin());
            bell.set(freq, 6.0, gain, sr);
            let x = (2.0 * PI * 440.0 * n as f32 / sr).sin() * 0.5;
            let y = bell.process(x);
            assert!(y.is_finite() && y.abs() < 2.0, "unstable output {y} at {n}");
        }
    }
}
