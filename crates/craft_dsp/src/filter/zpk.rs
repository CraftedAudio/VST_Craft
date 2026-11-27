//! Fixed-capacity pole/zero containers and the transforms used by the band designs.

use super::biquad::{Biquad, Sos, MAX_SECTIONS};
use num_complex::Complex64 as C;
use std::f64::consts::PI;

pub const MAX_ROOTS: usize = MAX_SECTIONS * 2;
const IMAG_EPS: f64 = 1e-9;

#[derive(Clone, Copy)]
pub struct Roots {
    data: [C; MAX_ROOTS],
    len: usize,
}

impl Roots {
    pub fn new() -> Self {
        Self {
            data: [C::new(0.0, 0.0); MAX_ROOTS],
            len: 0,
        }
    }

    pub fn push(&mut self, r: C) {
        if self.len < MAX_ROOTS {
            self.data[self.len] = r;
            self.len += 1;
        }
    }

    pub fn as_slice(&self) -> &[C] {
        &self.data[..self.len]
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn map(&self, f: impl Fn(C) -> C) -> Self {
        let mut out = Self::new();
        for &r in self.as_slice() {
            out.push(f(r));
        }
        out
    }

    /// Replaces every root `r` with the two roots of `s^2 - (r / q) s + 1 = 0` (lowpass to bandpass).
    pub fn lp_to_bp(&self, q: f64) -> Self {
        let mut out = Self::new();
        for &r in self.as_slice() {
            let half = r / (2.0 * q);
            let disc = (half * half - 1.0).sqrt();
            out.push(half + disc);
            out.push(half - disc);
        }
        out
    }

    /// Replaces every root `r` with the two roots of `s^2 - s / (q r) + 1 = 0` (lowpass to bandstop).
    pub fn lp_to_bs(&self, q: f64) -> Self {
        let mut out = Self::new();
        for &r in self.as_slice() {
            let half = 1.0 / (2.0 * q * r);
            let disc = (half * half - 1.0).sqrt();
            out.push(half + disc);
            out.push(half - disc);
        }
        out
    }
}

/// Butterworth lowpass prototype poles at unit cutoff. `q_scale` multiplies the Q of the
/// least-damped pole pair, which gives cut and shelf filters an adjustable resonance (1.0 keeps
/// the maximally flat response).
pub fn butterworth_poles(order: usize, q_scale: f64) -> Roots {
    let mut poles = Roots::new();
    let n = order.max(1);
    for k in 0..n {
        let theta = PI * (2 * k + 1) as f64 / (2 * n) as f64;
        let mut p = C::new(-theta.sin(), theta.cos());
        if p.im.abs() < IMAG_EPS {
            p.im = 0.0;
        }
        // The first and last poles form the least damped pair
        if n >= 2 && (k == 0 || k == n - 1) && (q_scale - 1.0).abs() > 1e-9 {
            let q = 1.0 / (2.0 * theta.sin()) * q_scale;
            let sigma = 1.0 / (2.0 * q);
            p = if sigma < 1.0 {
                C::new(-sigma, (1.0 - sigma * sigma).sqrt() * p.im.signum())
            } else {
                // Overdamped: split into two real poles
                let d = (sigma * sigma - 1.0).sqrt();
                C::new(-sigma + if k == 0 { d } else { -d }, 0.0)
            };
        }
        poles.push(p);
    }
    poles
}

/// Prewarped bilinear transform of analog roots normalized to `wc = 1` onto a digital filter with
/// that cutoff at `freq`. Missing zeros (relative to the pole count) are placed at Nyquist.
pub fn bilinear(zeros: &Roots, poles: &Roots, freq: f64, sample_rate: f64) -> (Roots, Roots) {
    let fs2 = 2.0 * sample_rate;
    let wa = fs2 * (PI * freq / sample_rate).tan();
    let map = |r: C| {
        let s = r * wa;
        (fs2 + s) / (fs2 - s)
    };

    let mut dz = zeros.map(map);
    let dp = poles.map(map);
    while dz.len() < dp.len() {
        dz.push(C::new(-1.0, 0.0));
    }
    (dz, dp)
}

/// Bilinear transform of one real analog root `-w` (rad/s), prewarped to its own frequency.
pub fn bilinear_real_at(freq: f64, sample_rate: f64) -> C {
    let fs2 = 2.0 * sample_rate;
    let wa = fs2 * (PI * freq.min(sample_rate * 0.499) / sample_rate).tan();
    C::new((fs2 - wa) / (fs2 + wa), 0.0)
}

/// A group of one or two conjugate/real roots turned into polynomial coefficients
/// `[1, c1, c2]` for `1 + c1 z^-1 + c2 z^-2`.
#[derive(Clone, Copy)]
struct Group {
    c1: f64,
    c2: f64,
    /// Sort key: angle of the dominant root.
    angle: f64,
}

fn group_roots(roots: &Roots, out: &mut [Group; MAX_SECTIONS]) -> usize {
    let mut used = [false; MAX_ROOTS];
    let r = roots.as_slice();
    let mut n = 0;

    // Complex conjugate pairs
    for i in 0..r.len() {
        if used[i] || r[i].im.abs() <= IMAG_EPS {
            continue;
        }
        used[i] = true;
        // Find its conjugate partner
        let mut best = None;
        let mut best_dist = f64::INFINITY;
        for j in 0..r.len() {
            if !used[j] {
                let d = (r[j] - r[i].conj()).norm();
                if d < best_dist {
                    best_dist = d;
                    best = Some(j);
                }
            }
        }
        if let Some(j) = best {
            used[j] = true;
        }
        if n < MAX_SECTIONS {
            out[n] = Group {
                c1: -2.0 * r[i].re,
                c2: r[i].norm_sqr(),
                angle: r[i].im.abs().atan2(r[i].re),
            };
            n += 1;
        }
    }

    // Real roots, paired two at a time
    let mut pending: Option<f64> = None;
    for i in 0..r.len() {
        if used[i] {
            continue;
        }
        let x = r[i].re;
        match pending.take() {
            None => pending = Some(x),
            Some(a) => {
                if n < MAX_SECTIONS {
                    out[n] = Group {
                        c1: -(a + x),
                        c2: a * x,
                        angle: if a.max(x) >= 0.0 { 0.0 } else { PI },
                    };
                    n += 1;
                }
            }
        }
    }
    if let Some(a) = pending {
        if n < MAX_SECTIONS {
            out[n] = Group {
                c1: -a,
                c2: 0.0,
                angle: if a >= 0.0 { 0.0 } else { PI },
            };
            n += 1;
        }
    }
    n
}

/// Converts digital zeros/poles into a cascade of biquads. The overall gain is left at whatever
/// the polynomials give; callers normalize it afterwards.
pub fn to_sos(zeros: &Roots, poles: &Roots, out: &mut Sos) {
    out.clear();
    let blank = Group {
        c1: 0.0,
        c2: 0.0,
        angle: 0.0,
    };
    let mut zg = [blank; MAX_SECTIONS];
    let mut pg = [blank; MAX_SECTIONS];
    let nz = group_roots(zeros, &mut zg);
    let np = group_roots(poles, &mut pg);

    // Deterministic order keeps sections stable while parameters are being modulated. Unstable
    // sorts never allocate, which matters on the audio thread.
    pg[..np].sort_unstable_by(|a, b| a.angle.total_cmp(&b.angle));
    zg[..nz].sort_unstable_by(|a, b| a.angle.total_cmp(&b.angle));

    let n = nz.max(np);
    for i in 0..n {
        let z = if i < nz { zg[i] } else { blank };
        let p = if i < np { pg[i] } else { blank };
        out.push(Biquad {
            b0: 1.0,
            b1: z.c1,
            b2: z.c2,
            a1: p.c1,
            a2: p.c2,
        });
    }
}
