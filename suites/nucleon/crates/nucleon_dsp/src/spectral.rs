//! Helpers for the adaptive spectral modules: log-spaced bands over STFT bins, smoothing on
//! the band axis, and action-region weighting.

/// Log-spaced bands over the bins of an FFT, for analysis on a perceptual frequency axis and
/// interpolation back to bins.
#[derive(Debug, Clone)]
pub struct BandMap {
    pub centers: Vec<f32>,
    /// Inclusive bin range whose power each band averages.
    ranges: Vec<(usize, usize)>,
    /// For every bin: (lower band index, interpolation fraction toward the next band).
    lerp: Vec<(usize, f32)>,
    per_octave: f32,
}

impl BandMap {
    pub fn new(bins: usize, bin_hz: f32, fmin: f32, fmax: f32, per_octave: f32) -> Self {
        let octaves = (fmax / fmin).log2();
        let count = (octaves * per_octave).ceil() as usize + 1;
        let centers: Vec<f32> = (0..count).map(|i| fmin * 2f32.powf(i as f32 / per_octave)).collect();
        let half = 2f32.powf(0.5 / per_octave);
        let last = bins - 1;
        let ranges = centers
            .iter()
            .map(|&c| {
                let lo = ((c / half) / bin_hz).ceil() as usize;
                let hi = ((c * half) / bin_hz).floor() as usize;
                let center = ((c / bin_hz).round() as usize).min(last);
                if hi >= lo && lo <= last {
                    (lo.min(last), hi.min(last))
                } else {
                    (center, center)
                }
            })
            .collect();
        let lerp = (0..bins)
            .map(|k| {
                let f = (k as f32 * bin_hz).max(fmin);
                let pos = ((f / fmin).log2() * per_octave).clamp(0.0, (count - 1) as f32);
                let i = (pos.floor() as usize).min(count - 1);
                (i, pos - i as f32)
            })
            .collect();
        Self { centers, ranges, lerp, per_octave }
    }

    pub fn len(&self) -> usize {
        self.centers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.centers.is_empty()
    }

    pub fn per_octave(&self) -> f32 {
        self.per_octave
    }

    /// Mean power of the bins in each band.
    pub fn bands_from_bins(&self, power: &[f32], out: &mut [f32]) {
        for (o, &(lo, hi)) in out.iter_mut().zip(&self.ranges) {
            let sum: f32 = power[lo..=hi].iter().sum();
            *o = sum / (hi - lo + 1) as f32;
        }
    }

    /// Interpolates band values back onto bins.
    pub fn bins_from_bands(&self, bands: &[f32], out: &mut [f32]) {
        let last = bands.len() - 1;
        for (o, &(i, t)) in out.iter_mut().zip(&self.lerp) {
            let a = bands[i];
            let b = bands[(i + 1).min(last)];
            *o = a + (b - a) * t;
        }
    }

    /// Moving average over `octaves` on the band axis (from `src` into `dst`).
    pub fn smooth(&self, src: &[f32], dst: &mut [f32], octaves: f32) {
        let half = ((octaves * self.per_octave) / 2.0).round().max(0.0) as usize;
        let n = src.len();
        for i in 0..n {
            let a = i.saturating_sub(half);
            let b = (i + half).min(n - 1);
            dst[i] = src[a..=b].iter().sum::<f32>() / (b - a + 1) as f32;
        }
    }
}

/// Weight (0..1) of a frequency inside an action region, with third-octave tapers at the edges.
#[inline]
pub fn region_weight(f: f32, lo: f32, hi: f32) -> f32 {
    let taper = 1.0 / 3.0;
    let below = ((f.max(1.0) / lo).log2() / taper + 1.0).clamp(0.0, 1.0);
    let above = ((hi / f.max(1.0)).log2() / taper + 1.0).clamp(0.0, 1.0);
    below.min(above)
}

/// The weights of a spectrum on a fixed set of display points (log spaced 20 Hz..20 kHz).
pub const DISPLAY_POINTS: usize = 128;

pub fn display_freq(i: usize) -> f32 {
    20.0 * 1000f32.powf(i as f32 / (DISPLAY_POINTS - 1) as f32)
}

/// Samples band values (interpolated on log frequency) at the display points.
pub fn to_display(map: &BandMap, bands: &[f32], out: &mut [f32; DISPLAY_POINTS]) {
    let fmin = map.centers[0];
    let last = bands.len() - 1;
    for (i, o) in out.iter_mut().enumerate() {
        let pos = ((display_freq(i) / fmin).log2() * map.per_octave).clamp(0.0, last as f32);
        let k = (pos.floor() as usize).min(last);
        let t = pos - k as f32;
        *o = bands[k] + (bands[(k + 1).min(last)] - bands[k]) * t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_of_a_flat_curve() {
        let map = BandMap::new(1025, 48_000.0 / 2048.0, 20.0, 20_000.0, 12.0);
        let power = vec![0.5f32; 1025];
        let mut bands = vec![0.0; map.len()];
        map.bands_from_bins(&power, &mut bands);
        assert!(bands.iter().all(|&b| (b - 0.5).abs() < 1e-6));
        let mut back = vec![0.0; 1025];
        map.bins_from_bands(&bands, &mut back);
        assert!(back.iter().all(|&b| (b - 0.5).abs() < 1e-6));
    }

    #[test]
    fn region_tapers() {
        assert_eq!(region_weight(1000.0, 300.0, 20_000.0), 1.0);
        assert_eq!(region_weight(100.0, 300.0, 20_000.0), 0.0);
        assert!(region_weight(260.0, 300.0, 20_000.0) > 0.0);
    }
}
