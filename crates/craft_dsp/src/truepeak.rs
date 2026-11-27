//! True peak (inter-sample peak) estimation by 4x polyphase interpolation, per ITU-R BS.1770.

const PHASES: usize = 4;
const TAPS_PER_PHASE: usize = 12;

/// Delay of the interpolated signal relative to the input, in base-rate samples.
pub const LATENCY: usize = TAPS_PER_PHASE / 2;

fn kaiser(n: usize, len: usize, beta: f64) -> f64 {
    fn i0(x: f64) -> f64 {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..40 {
            term *= (x / (2.0 * k as f64)).powi(2);
            sum += term;
        }
        sum
    }
    let r = 2.0 * n as f64 / (len - 1) as f64 - 1.0;
    i0(beta * (1.0 - r * r).max(0.0).sqrt()) / i0(beta)
}

fn design() -> [[f32; TAPS_PER_PHASE]; PHASES] {
    let len = PHASES * TAPS_PER_PHASE;
    let center = (len - 1) as f64 / 2.0;
    let mut h = [[0.0f32; TAPS_PER_PHASE]; PHASES];
    for m in 0..len {
        let x = (m as f64 - center) / PHASES as f64;
        let sinc = if x.abs() < 1e-12 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        };
        h[m % PHASES][m / PHASES] = (sinc * kaiser(m, len, 5.0)) as f32;
    }
    // Normalize every phase to unity DC gain
    for phase in &mut h {
        let sum: f32 = phase.iter().sum();
        phase.iter_mut().for_each(|v| *v /= sum);
    }
    h
}

/// Estimates the true peak of one channel.
#[derive(Clone)]
pub struct TruePeakDetector {
    taps: [[f32; TAPS_PER_PHASE]; PHASES],
    hist: [f32; TAPS_PER_PHASE * 2],
    pos: usize,
}

impl Default for TruePeakDetector {
    fn default() -> Self {
        Self {
            taps: design(),
            hist: [0.0; TAPS_PER_PHASE * 2],
            pos: 0,
        }
    }
}

impl TruePeakDetector {
    pub fn reset(&mut self) {
        self.hist = [0.0; TAPS_PER_PHASE * 2];
    }

    /// Pushes a sample and returns the largest absolute value of the four interpolated
    /// sub-samples (delayed by [`LATENCY`] samples).
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.pos = if self.pos == 0 { TAPS_PER_PHASE - 1 } else { self.pos - 1 };
        self.hist[self.pos] = x;
        self.hist[self.pos + TAPS_PER_PHASE] = x;
        let window = &self.hist[self.pos..self.pos + TAPS_PER_PHASE];
        let mut peak = 0.0f32;
        for phase in &self.taps {
            let y: f32 = window.iter().zip(phase).map(|(a, b)| a * b).sum();
            peak = peak.max(y.abs());
        }
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_inter_sample_peaks() {
        // A sine at fs/4 sampled 45 degrees off its peaks: samples read 0.707, true peak is 1.0
        let mut d = TruePeakDetector::default();
        let mut sample_peak = 0.0f32;
        let mut true_peak = 0.0f32;
        for n in 0..2000 {
            let x = (std::f32::consts::PI / 2.0 * n as f32 + std::f32::consts::PI / 4.0).sin();
            sample_peak = sample_peak.max(x.abs());
            let tp = d.process(x);
            if n > 100 {
                true_peak = true_peak.max(tp);
            }
        }
        assert!((sample_peak - 0.7071).abs() < 0.01);
        // Within 0.2 dB, like BS.1770's reference 48-tap interpolator
        assert!(true_peak > 0.977 && true_peak < 1.03, "{true_peak}");
    }
}
