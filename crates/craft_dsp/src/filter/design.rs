//! Parametric EQ band designs for every supported shape and slope.

use super::biquad::Sos;
use super::zpk::{bilinear, bilinear_real_at, butterworth_poles, to_sos, Roots};
use num_complex::Complex64 as C;
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Bell,
    LowShelf,
    LowCut,
    HighShelf,
    HighCut,
    Notch,
    BandPass,
    TiltShelf,
    FlatTilt,
    AllPass,
}

impl Shape {
    /// Whether the gain parameter affects this shape.
    pub fn has_gain(self) -> bool {
        matches!(
            self,
            Shape::Bell | Shape::LowShelf | Shape::HighShelf | Shape::TiltShelf | Shape::FlatTilt
        )
    }

    /// Whether the Q parameter affects this shape at the given slope.
    pub fn has_q(self, slope_db: f64) -> bool {
        match self {
            Shape::FlatTilt => false,
            Shape::Bell | Shape::Notch | Shape::BandPass => true,
            _ => slope_db > 6.0 + 1e-6,
        }
    }

    /// Whether the band can be made dynamic.
    pub fn supports_dynamics(self) -> bool {
        self.has_gain()
    }

    /// Lowest slope this shape accepts, in dB/oct.
    pub fn min_slope(self) -> f64 {
        match self {
            Shape::Bell | Shape::Notch => 12.0,
            _ => 6.0,
        }
    }
}

/// Parameters for one EQ band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandDesign {
    pub shape: Shape,
    /// Center/corner frequency in Hz.
    pub freq: f64,
    /// Gain in dB (only used by shapes where [`Shape::has_gain()`] is true).
    pub gain_db: f64,
    /// Bandwidth/resonance. 1.0 is the default for every shape.
    pub q: f64,
    /// Slope in dB/oct.
    pub slope_db: f64,
}

impl Default for BandDesign {
    fn default() -> Self {
        Self {
            shape: Shape::Bell,
            freq: 1000.0,
            gain_db: 0.0,
            q: 1.0,
            slope_db: 12.0,
        }
    }
}

fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Scales `sos` so that its magnitude at angular frequency `w` equals `target`.
fn normalize(sos: &mut Sos, w: f64, target: f64) {
    let mag = sos.response_at(w).norm();
    if mag > 1e-30 && mag.is_finite() {
        sos.scale(target / mag);
    }
}

/// Designs a band into `out`. `sample_rate` is in Hz.
pub fn design_band(band: &BandDesign, sample_rate: f64, out: &mut Sos) {
    out.clear();
    let nyquist = sample_rate * 0.5;
    let shape = band.shape;
    let q = band.q.clamp(0.025, 100.0);
    let slope = band.slope_db.max(shape.min_slope());

    if shape.has_gain() && band.gain_db.abs() < 1e-4 {
        return;
    }
    // Cut filters above Nyquist have no audible effect
    if shape == Shape::HighCut && band.freq >= nyquist * 0.98 {
        return;
    }
    let freq = band.freq.clamp(1.0, nyquist * 0.98);
    let w0 = 2.0 * PI * freq / sample_rate;
    let g = db_to_gain(band.gain_db);

    // First-order based shapes use one pole per 6 dB/oct, the band shapes one pair per 12 dB/oct
    let n_pole = ((slope / 6.0).round() as usize).clamp(1, 16);
    let n_band = ((slope / 12.0).round() as usize).clamp(1, 8);

    let (zeros, poles, ref_w, ref_mag) = match shape {
        Shape::Bell => {
            let (z, p) = low_shelf_proto(n_band, g, 1.0);
            (z.lp_to_bp(q), p.lp_to_bp(q), 0.0, 1.0)
        }
        Shape::LowShelf => {
            let (z, p) = low_shelf_proto(n_pole, g, q);
            (z, p, 0.0, g)
        }
        Shape::HighShelf => {
            let (z, p) = low_shelf_proto(n_pole, g, q);
            (invert(&z), invert(&p), PI, g)
        }
        Shape::TiltShelf => {
            let (z, p) = low_shelf_proto(n_pole, g, q);
            (invert(&z), invert(&p), 0.0, 1.0 / g.sqrt())
        }
        Shape::LowCut => {
            let p = butterworth_poles(n_pole, q);
            let mut z = Roots::new();
            for _ in 0..p.len() {
                z.push(C::new(0.0, 0.0));
            }
            (z, invert(&p), PI, 1.0)
        }
        Shape::HighCut => (Roots::new(), butterworth_poles(n_pole, q), 0.0, 1.0),
        Shape::Notch => {
            let p = butterworth_poles(n_band, 1.0);
            let mut z = Roots::new();
            for _ in 0..p.len() {
                z.push(C::new(0.0, 1.0));
                z.push(C::new(0.0, -1.0));
            }
            (z, p.lp_to_bs(q), 0.0, 1.0)
        }
        Shape::BandPass => {
            let n = n_pole.min(8);
            let p = butterworth_poles(n, 1.0);
            let mut z = Roots::new();
            for _ in 0..n {
                z.push(C::new(0.0, 0.0));
            }
            (z, p.lp_to_bp(q), w0, 1.0)
        }
        Shape::AllPass => {
            let p = butterworth_poles(n_pole, q);
            let z = p.map(|r| -r.conj());
            (z, p, 0.0, 1.0)
        }
        Shape::FlatTilt => {
            flat_tilt(band.gain_db, freq, sample_rate, out);
            return;
        }
    };

    let (dz, dp) = bilinear(&zeros, &poles, freq, sample_rate);
    to_sos(&dz, &dp, out);
    normalize(out, ref_w, ref_mag);
}

fn invert(r: &Roots) -> Roots {
    r.map(|x| 1.0 / x)
}

/// Butterworth-style low shelf of order `n` with DC gain `g`, centered (in the log domain) on
/// unit frequency. Returns `(zeros, poles)`.
fn low_shelf_proto(n: usize, g: f64, q: f64) -> (Roots, Roots) {
    let proto = butterworth_poles(n, q);
    let nf = n as f64;
    let zr = g.powf(1.0 / (2.0 * nf));
    let pr = g.powf(-1.0 / (2.0 * nf));
    (proto.map(|r| r * zr), proto.map(|r| r * pr))
}

/// Constant dB/oct tilt through `pivot`, built from first-order shelves spaced one octave apart.
/// `gain_db` is the change from the pivot to five octaves above it.
fn flat_tilt(gain_db: f64, pivot: f64, sample_rate: f64, out: &mut Sos) {
    let slope_db_oct = (gain_db / 5.0).clamp(-5.9, 5.9);
    let alpha = slope_db_oct / (20.0 * 2f64.log10());
    let ratio = 2f64.powf(alpha.abs());

    let mut zeros = Roots::new();
    let mut poles = Roots::new();
    let top = sample_rate * 0.45;
    let mut f = 5.0;
    while f * ratio < top && zeros.len() < 15 {
        let (fz, fp) = if alpha >= 0.0 { (f, f * ratio) } else { (f * ratio, f) };
        zeros.push(bilinear_real_at(fz, sample_rate));
        poles.push(bilinear_real_at(fp, sample_rate));
        f *= 2.0;
    }

    to_sos(&zeros, &poles, out);
    normalize(out, 2.0 * PI * pivot / sample_rate, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 48_000.0;

    fn mag_db(b: &BandDesign, f: f64) -> f64 {
        let mut sos = Sos::default();
        design_band(b, FS, &mut sos);
        20.0 * sos.magnitude(f, FS).log10()
    }

    #[test]
    fn bell_hits_gain_at_center() {
        for slope in [12.0, 24.0, 48.0, 96.0] {
            let b = BandDesign {
                shape: Shape::Bell,
                freq: 1000.0,
                gain_db: 6.0,
                q: 1.0,
                slope_db: slope,
            };
            assert!((mag_db(&b, 1000.0) - 6.0).abs() < 0.05, "slope {slope}");
            assert!(mag_db(&b, 20.0).abs() < 0.2);
        }
    }

    #[test]
    fn shelves_reach_full_gain() {
        for slope in [6.0, 12.0, 24.0, 48.0] {
            let low = BandDesign {
                shape: Shape::LowShelf,
                freq: 500.0,
                gain_db: -9.0,
                q: 1.0,
                slope_db: slope,
            };
            assert!((mag_db(&low, 10.0) + 9.0).abs() < 0.3, "low slope {slope}");
            assert!(mag_db(&low, 15_000.0).abs() < 0.3);

            let high = BandDesign {
                shape: Shape::HighShelf,
                ..low
            };
            assert!((mag_db(&high, 23_000.0) + 9.0).abs() < 0.3, "high slope {slope}");
            assert!(mag_db(&high, 20.0).abs() < 0.3);
        }
    }

    #[test]
    fn cuts_are_3db_down_at_corner_and_steepen() {
        let mut b = BandDesign {
            shape: Shape::LowCut,
            freq: 100.0,
            gain_db: 0.0,
            q: 1.0,
            slope_db: 12.0,
        };
        assert!((mag_db(&b, 100.0) + 3.01).abs() < 0.1);
        assert!(mag_db(&b, 5_000.0).abs() < 0.05);
        let at_half_12 = mag_db(&b, 50.0);
        b.slope_db = 48.0;
        assert!((mag_db(&b, 100.0) + 3.01).abs() < 0.1);
        assert!(mag_db(&b, 50.0) < at_half_12 - 20.0);

        let hc = BandDesign {
            shape: Shape::HighCut,
            freq: 5000.0,
            slope_db: 24.0,
            ..b
        };
        assert!((mag_db(&hc, 5000.0) + 3.01).abs() < 0.1);
        assert!(mag_db(&hc, 100.0).abs() < 0.05);
    }

    #[test]
    fn notch_and_bandpass() {
        let n = BandDesign {
            shape: Shape::Notch,
            freq: 2000.0,
            gain_db: 0.0,
            q: 2.0,
            slope_db: 12.0,
        };
        assert!(mag_db(&n, 2000.0) < -60.0);
        assert!(mag_db(&n, 100.0).abs() < 0.1);

        let bp = BandDesign {
            shape: Shape::BandPass,
            ..n
        };
        assert!(mag_db(&bp, 2000.0).abs() < 0.05);
        assert!(mag_db(&bp, 100.0) < -20.0);
    }

    #[test]
    fn allpass_is_flat() {
        let b = BandDesign {
            shape: Shape::AllPass,
            freq: 800.0,
            gain_db: 0.0,
            q: 3.0,
            slope_db: 24.0,
        };
        for f in [20.0, 300.0, 800.0, 5000.0, 20_000.0] {
            assert!(mag_db(&b, f).abs() < 1e-6);
        }
    }

    #[test]
    fn tilts_pivot_around_center() {
        let t = BandDesign {
            shape: Shape::TiltShelf,
            freq: 1000.0,
            gain_db: 6.0,
            q: 1.0,
            slope_db: 12.0,
        };
        assert!((mag_db(&t, 20.0) + 3.0).abs() < 0.2);
        assert!((mag_db(&t, 20_000.0) - 3.0).abs() < 0.2);

        let flat = BandDesign {
            shape: Shape::FlatTilt,
            ..t
        };
        assert!(mag_db(&flat, 1000.0).abs() < 0.01);
        // 6 dB over 5 octaves = 1.2 dB/oct
        let up = mag_db(&flat, 4000.0);
        assert!((up - 2.4).abs() < 0.4, "{up}");
    }

    #[test]
    fn zero_gain_is_identity() {
        let b = BandDesign::default();
        let mut sos = Sos::default();
        design_band(&b, FS, &mut sos);
        assert!(sos.is_empty());
    }
}
