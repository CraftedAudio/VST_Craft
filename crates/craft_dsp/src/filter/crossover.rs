//! Three-band Linkwitz-Riley (4th order) crossover whose bands sum back to a flat response.

use super::biquad::{BiquadState, Sos};
use super::design::{design_band, BandDesign, Shape};

fn lr4(shape: Shape, freq: f64, sample_rate: f64) -> Sos {
    // LR4 = two cascaded 2nd-order Butterworth sections
    let mut one = Sos::identity();
    design_band(
        &BandDesign {
            shape,
            freq,
            gain_db: 0.0,
            q: 1.0,
            slope_db: 12.0,
        },
        sample_rate,
        &mut one,
    );
    let mut out = Sos::identity();
    for _ in 0..2 {
        for s in one.sections() {
            out.push(*s);
        }
    }
    out
}

#[derive(Clone)]
struct Path {
    sos: Sos,
    state: [BiquadState; 4],
}

impl Path {
    fn new(sos: Sos) -> Self {
        Self {
            sos,
            state: Default::default(),
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.sos.process(&mut self.state, x)
    }
}

/// Splits one channel into low, mid and high bands.
#[derive(Clone)]
pub struct ThreeBandSplit {
    low: Path,
    low_phase: Path,
    rest: Path,
    mid: Path,
    high: Path,
}

impl ThreeBandSplit {
    pub fn new(low_mid: f64, mid_high: f64, sample_rate: f64) -> Self {
        let mut ap = Sos::identity();
        design_band(
            &BandDesign {
                shape: Shape::AllPass,
                freq: mid_high,
                gain_db: 0.0,
                q: 1.0,
                slope_db: 12.0,
            },
            sample_rate,
            &mut ap,
        );
        Self {
            low: Path::new(lr4(Shape::HighCut, low_mid, sample_rate)),
            // The low band gets the upper crossover's phase shift so all bands stay aligned
            low_phase: Path::new(ap),
            rest: Path::new(lr4(Shape::LowCut, low_mid, sample_rate)),
            mid: Path::new(lr4(Shape::HighCut, mid_high, sample_rate)),
            high: Path::new(lr4(Shape::LowCut, mid_high, sample_rate)),
        }
    }

    pub fn reset(&mut self) {
        for p in [&mut self.low, &mut self.low_phase, &mut self.rest, &mut self.mid, &mut self.high] {
            p.state = Default::default();
        }
    }

    /// Returns `[low, mid, high]`.
    #[inline]
    pub fn split(&mut self, x: f32) -> [f32; 3] {
        let x = x as f64;
        let low = self.low_phase.run(self.low.run(x));
        let rest = self.rest.run(x);
        [low as f32, self.mid.run(rest) as f32, self.high.run(rest) as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_sum_to_flat_magnitude() {
        let sr = 48_000.0;
        for freq in [40.0, 90.0, 500.0, 2500.0, 9000.0] {
            let mut split = ThreeBandSplit::new(90.0, 2500.0, sr);
            let n = 48_000;
            let mut peak_in = 0.0f32;
            let mut peak_out = 0.0f32;
            for i in 0..n {
                let x = (2.0 * std::f64::consts::PI * freq * i as f64 / sr).sin() as f32;
                let y: f32 = split.split(x).iter().sum();
                if i > n / 2 {
                    peak_in = peak_in.max(x.abs());
                    peak_out = peak_out.max(y.abs());
                }
            }
            let db = 20.0 * (peak_out / peak_in).log10();
            assert!(db.abs() < 0.1, "{freq} Hz: {db} dB");
        }
    }
}
