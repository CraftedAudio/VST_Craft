//! The log-frequency band grid everything is measured on: 24 bands per octave from 20 Hz, and
//! smoothing across it with a width that may differ per band.

use realfft::num_complex::Complex32;

pub const BANDS: usize = 240;
pub const PER_OCTAVE: f32 = 24.0;
pub const MIN_HZ: f32 = 20.0;

pub type Bands = [f32; BANDS];

/// Center frequency of a band.
#[inline]
pub fn band_hz(b: usize) -> f32 {
    MIN_HZ * (b as f32 / PER_OCTAVE).exp2()
}

/// Fractional band index of a frequency (not clamped).
#[inline]
pub fn band_at(hz: f32) -> f32 {
    (hz.max(1e-3) / MIN_HZ).log2() * PER_OCTAVE
}

/// Linear interpolation between bands, holding the end values.
#[inline]
pub fn sample(v: &Bands, at: f32) -> f32 {
    let x = at.clamp(0.0, (BANDS - 1) as f32);
    let i = (x as usize).min(BANDS - 2);
    let t = x - i as f32;
    v[i] + (v[i + 1] - v[i]) * t
}

/// Sums FFT bin powers into bands with triangular weights that peak at 1. A band is never
/// narrower than a bin, so low bands interpolate between bins and a sine reads about the same
/// level everywhere. Pink noise reads flat.
pub struct BandMap {
    first: Vec<u32>,
    start: Vec<u32>,
    weights: Vec<f32>,
}

impl BandMap {
    pub fn new(fft: usize, sample_rate: f32) -> Self {
        let bin_hz = sample_rate / fft as f32;
        let bins = fft / 2 + 1;
        let step = (1.0 / PER_OCTAVE).exp2();
        let (mut first, mut start, mut weights) = (Vec::new(), vec![0u32], Vec::new());
        for b in 0..BANDS {
            let c = band_hz(b) / bin_hz;
            let half = (c * (step - 1.0)).max(1.0);
            let lo = (c - half).ceil().max(0.0) as usize;
            let hi = ((c + half).floor() as usize).min(bins - 1);
            first.push(lo as u32);
            for k in lo..=hi.max(lo).min(bins - 1) {
                if lo < bins {
                    weights.push((1.0 - (k as f32 - c).abs() / half).max(0.0));
                }
            }
            start.push(weights.len() as u32);
        }
        Self { first, start, weights }
    }

    /// `norm` scales bin power so a full-scale sine reads 1.
    pub fn apply(&self, spectrum: &[Complex32], norm: f32, out: &mut Bands) {
        for (b, o) in out.iter_mut().enumerate() {
            let w = &self.weights[self.start[b] as usize..self.start[b + 1] as usize];
            let first = self.first[b] as usize;
            let sum: f32 = if w.is_empty() { 0.0 } else { w.iter().zip(&spectrum[first..]).map(|(w, x)| w * x.norm_sqr()).sum() };
            *o = sum * norm;
        }
    }
}

/// Averages `v` over a window of `octaves[b]` around each band (two box passes, so the kernel is
/// close to a triangle). Windows are cut off at the ends of the grid.
pub fn smooth(v: &mut Bands, octaves: &Bands) {
    for _ in 0..2 {
        // f64: a loud low band must not swamp quiet high ones in the running sum
        let mut sum = [0.0f64; BANDS + 1];
        for b in 0..BANDS {
            sum[b + 1] = sum[b] + v[b] as f64;
        }
        let at = |x: f32| {
            let x = x.clamp(0.0, BANDS as f32);
            let i = (x as usize).min(BANDS - 1);
            sum[i] + (sum[i + 1] - sum[i]) * (x - i as f32) as f64
        };
        for b in 0..BANDS {
            // Two passes of a half-width box reach about the full width
            let half = (octaves[b] * PER_OCTAVE * 0.25).max(0.5);
            let (lo, hi) = ((b as f32 + 0.5 - half).max(0.0), (b as f32 + 0.5 + half).min(BANDS as f32));
            v[b] = ((at(hi) - at(lo)) / (hi - lo) as f64) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothing_keeps_constants_and_the_average() {
        let mut v = [3.0; BANDS];
        smooth(&mut v, &[1.7; BANDS]);
        assert!(v.iter().all(|x| (x - 3.0).abs() < 1e-4));
        let mut v = [0.0; BANDS];
        v[100] = 1.0;
        smooth(&mut v, &[0.5; BANDS]);
        assert!((v.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        assert!(v[100] > v[104] && v[104] > v[110]);
    }

    #[test]
    fn frequencies_round_trip() {
        for b in [0, 57, 239] {
            assert!((band_at(band_hz(b)) - b as f32).abs() < 1e-2);
        }
        assert!(band_hz(BANDS - 1) < 20_000.0);
    }
}
