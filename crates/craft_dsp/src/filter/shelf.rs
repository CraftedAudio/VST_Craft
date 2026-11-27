//! Gain-symmetric Butterworth shelving filters for dynamic (per-sample) gain changes.
//!
//! The designs are closed-form, so they are cheap enough to recompute whenever a gain changes.
//! At 0 dB they are exactly the identity, and `HS(1/g) = 1/HS(g)`, so a cut and an equal boost
//! at the same frequency cancel exactly.

use super::biquad::{Biquad, Sos};
use std::f64::consts::PI;

/// The prewarped bilinear constant `1 / tan(w/2)` for an edge at `freq` Hz.
pub fn prewarp(freq: f64, sample_rate: f64) -> f64 {
    let w = 2.0 * PI * freq.min(sample_rate * 0.49) / sample_rate;
    1.0 / (w / 2.0).tan()
}

/// Shelf order for a slope in dB/oct (one pole per 6 dB/oct, 1 to 8).
pub fn order_for_slope(slope_db: f64) -> usize {
    ((slope_db / 6.0).round() as usize).clamp(1, 8)
}

/// Appends an order-`n` high shelf with linear gain `g` above the prewarped edge `k` (see
/// [prewarp]). Poles and zeros lie on Butterworth angles at radii `g^(-1/2n)` and `g^(1/2n)`,
/// so the transition is monotonic with half the gain (in dB) at the edge frequency.
pub fn push_high_shelf(out: &mut Sos, k: f64, n: usize, g: f64) {
    // HS(g) = g * LS(1/g)
    let rz = (1.0 / g).powf(1.0 / (2 * n) as f64);
    let rp = 1.0 / rz;
    let k2 = k * k;
    for i in 0..n / 2 {
        let theta = PI * (2 * i + n + 1) as f64 / (2 * n) as f64;
        let sigma = -theta.cos();
        let quad = |r: f64| (k2 + 2.0 * r * sigma * k + r * r, 2.0 * (r * r - k2), k2 - 2.0 * r * sigma * k + r * r);
        let (b0, b1, b2) = quad(rz);
        let (a0, a1, a2) = quad(rp);
        out.push(Biquad {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        });
    }
    if n % 2 == 1 {
        let a0 = k + rp;
        out.push(Biquad {
            b0: (k + rz) / a0,
            b1: (rz - k) / a0,
            b2: 0.0,
            a1: (rp - k) / a0,
            a2: 0.0,
        });
    }
    out.scale(g);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_shelf_reaches_its_gain_and_inverts() {
        let sr = 48_000.0;
        let k = prewarp(4000.0, sr);
        for n in 1..=8 {
            let mut cut = Sos::identity();
            push_high_shelf(&mut cut, k, n, 0.25);
            let db = |s: &Sos, f: f64| 20.0 * s.magnitude(f, sr).log10();
            assert!(db(&cut, 20.0).abs() < 0.2, "order {n}");
            assert!((db(&cut, 4000.0) + 6.02).abs() < 0.05, "order {n}: {}", db(&cut, 4000.0));
            if n >= 2 {
                assert!((db(&cut, 20_000.0) + 12.04).abs() < 0.5, "order {n}");
            }
            // Boost by the same amount cancels it
            let mut both = cut;
            push_high_shelf(&mut both, k, n, 4.0);
            for f in [100.0, 3000.0, 4000.0, 9000.0] {
                assert!(db(&both, f).abs() < 1e-6);
            }
        }
    }
}
