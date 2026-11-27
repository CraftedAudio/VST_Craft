//! Elliptic (Cauer) filter design: the steepest transition for a given order, with equiripple
//! passband and stopband.
//!
//! Follows the Landen-transformation method for Jacobi elliptic functions (Orfanidis, "Lecture
//! Notes on Elliptic Filter Design", 2006). The analog prototype has its passband edge at unit
//! frequency and is digitized with the pre-warped bilinear transform.

use super::biquad::Sos;
use super::zpk::{bilinear, to_sos, Roots};
use num_complex::Complex64 as C;
use std::f64::consts::PI;

const LANDEN_STEPS: usize = 10;
const J: C = C::new(0.0, 1.0);

/// Descending Landen moduli of `k`.
fn landen(k: f64) -> [f64; LANDEN_STEPS] {
    let mut v = [0.0; LANDEN_STEPS];
    let mut k = k;
    for item in v.iter_mut() {
        let kp = (1.0 - k * k).max(0.0).sqrt();
        k = (k / (1.0 + kp)).powi(2);
        *item = k;
    }
    v
}

/// Complete elliptic integral of the first kind, K(k).
fn ellipk(k: f64) -> f64 {
    if k >= 1.0 {
        return f64::INFINITY;
    }
    PI / 2.0 * landen(k).iter().map(|x| 1.0 + x).product::<f64>()
}

/// Jacobi cd(uK, k) for complex u.
fn cde(u: C, k: f64) -> C {
    let mut w = (u * PI / 2.0).cos();
    for &vn in landen(k).iter().rev() {
        w = (1.0 + vn) * w / (1.0 + vn * w * w);
    }
    w
}

/// Jacobi sn(uK, k) for complex u.
fn sne(u: C, k: f64) -> C {
    let mut w = (u * PI / 2.0).sin();
    for &vn in landen(k).iter().rev() {
        w = (1.0 + vn) * w / (1.0 + vn * w * w);
    }
    w
}

/// Symmetric remainder of `x` modulo `y`.
fn srem(x: f64, y: f64) -> f64 {
    x - y * (x / y).round()
}

/// Inverse of cd: u with cd(uK, k) = w.
fn acde(w: C, k: f64) -> C {
    let v = landen(k);
    let mut w = w;
    let mut prev = k;
    for &vn in v.iter() {
        w = w / (1.0 + (1.0 - w * w * prev * prev).sqrt()) * (2.0 / (1.0 + vn));
        prev = vn;
    }
    let u = w.acos() * (2.0 / PI);
    let r = ellipk((1.0 - k * k).sqrt()) / ellipk(k);
    C::new(srem(u.re, 4.0), srem(u.im, 2.0 * r))
}

/// Inverse of sn.
fn asne(w: C, k: f64) -> C {
    C::new(1.0, 0.0) - acde(w, k)
}

/// Solves the degree equation: the selectivity modulus for order `n` and modulus `k1`.
fn ellipdeg(n: usize, k1: f64) -> f64 {
    let k1p = (1.0 - k1 * k1).sqrt();
    let mut prod = 1.0;
    for i in 1..=n / 2 {
        let ui = (2 * i - 1) as f64 / n as f64;
        prod *= sne(C::new(ui, 0.0), k1p).re;
    }
    let kp = k1p.powi(n as i32) * prod.powi(4);
    (1.0 - kp * kp).max(0.0).sqrt()
}

/// Analog elliptic low-pass prototype (passband edge at 1 rad/s): zeros, poles and the DC gain
/// the response should have. `ripple_db` is the passband ripple, `atten_db` the stopband
/// attenuation.
pub fn prototype(order: usize, ripple_db: f64, atten_db: f64) -> (Roots, Roots, f64) {
    let n = order.clamp(1, 16);
    let ep = (10f64.powf(ripple_db / 10.0) - 1.0).sqrt();
    let es = (10f64.powf(atten_db / 10.0) - 1.0).sqrt();
    let k1 = ep / es;
    let k = ellipdeg(n, k1);
    let mut zeros = Roots::new();
    let mut poles = Roots::new();
    let v0 = -J * asne(J / ep, k1) / n as f64;
    for i in 1..=n / 2 {
        let ui = C::new((2 * i - 1) as f64 / n as f64, 0.0);
        let z = J / (cde(ui, k) * k);
        zeros.push(z);
        zeros.push(z.conj());
        let p = J * cde(ui - J * v0, k);
        poles.push(p);
        poles.push(p.conj());
    }
    if n % 2 == 1 {
        let p0 = J * sne(J * v0, k);
        poles.push(C::new(p0.re, 0.0));
    }
    // DC sits at the passband maximum for odd orders, at the ripple bottom for even ones
    let dc = if n % 2 == 1 { 1.0 } else { 1.0 / (1.0 + ep * ep).sqrt() };
    (zeros, poles, dc)
}

/// Designs an elliptic low-pass (`high_pass` false) or high-pass with its passband edge at `freq`.
pub fn design(order: usize, ripple_db: f64, atten_db: f64, freq: f64, high_pass: bool, sample_rate: f64, out: &mut Sos) {
    let (zeros, poles, dc) = prototype(order, ripple_db, atten_db);
    let (mut z, p) = if high_pass { (zeros.map(|r| 1.0 / r), poles.map(|r| 1.0 / r)) } else { (zeros, poles) };
    // Odd-order high-passes get their remaining zero at DC (the bilinear transform puts missing
    // zeros at Nyquist, which suits the low-pass)
    if high_pass {
        while z.len() < p.len() {
            z.push(C::new(0.0, 0.0));
        }
    }
    let (dz, dp) = bilinear(&z, &p, freq.clamp(1.0, sample_rate * 0.49), sample_rate);
    to_sos(&dz, &dp, out);
    let w = if high_pass { PI } else { 0.0 };
    let mag = out.response_at(w).norm();
    if mag > 1e-30 && mag.is_finite() {
        out.scale(dc / mag);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(s: &Sos, f: f64, sr: f64) -> f64 {
        20.0 * s.magnitude(f, sr).max(1e-12).log10()
    }

    #[test]
    fn lowpass_meets_its_specification() {
        let sr = 48_000.0;
        for order in [4, 5, 8] {
            let mut s = Sos::identity();
            design(order, 0.1, 80.0, 1000.0, false, sr, &mut s);
            for k in 1..100 {
                let f = 1000.0 * k as f64 / 100.0;
                let v = db(&s, f, sr);
                assert!(v <= 0.01 && v >= -0.12, "order {order} {f} Hz: {v}");
            }
            let edge = (1..400)
                .map(|k| 1000.0 * (1.0 + k as f64 * 0.02))
                .find(|&f| db(&s, f, sr) < -79.0)
                .expect("reaches the stopband");
            for k in 0..200 {
                let f = edge + k as f64 * 100.0;
                if f < sr * 0.49 {
                    assert!(db(&s, f, sr) < -79.0, "order {order} {f} Hz: {}", db(&s, f, sr));
                }
            }
            if order == 8 {
                // 80 dB down within about 0.5 octave of the passband edge
                assert!(edge < 1450.0, "transition too wide: {edge}");
            }
        }
    }

    #[test]
    fn highpass_mirrors() {
        let sr = 48_000.0;
        let mut s = Sos::identity();
        design(8, 0.1, 80.0, 200.0, true, sr, &mut s);
        assert!(db(&s, 2000.0, sr).abs() < 0.15, "{}", db(&s, 2000.0, sr));
        assert!(db(&s, 120.0, sr) < -60.0, "{}", db(&s, 120.0, sr));
    }
}
