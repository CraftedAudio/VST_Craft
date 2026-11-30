//! Minimum-phase 2x oversampling with polyphase IIR half-band filters (two parallel chains of
//! first-order all-pass sections).
//!
//! Unlike the linear-phase FIR stages in [`crate::oversampling`], these add no reported latency:
//! the cost is a frequency-dependent phase shift (a few samples of group delay in the passband,
//! more near Nyquist). That suits parallel paths whose output is added back to a dry signal that
//! must not be delayed, such as band-limited saturation.
//!
//! The coefficients come from the classic elliptic half-band design for this structure
//! (Valenzuela and Constantinides), computed at construction time.

use std::f64::consts::PI;

/// Number of all-pass coefficients. 10 gives about 90 dB of stopband rejection with a transition
/// band of 4 % of the high sample rate (passband to about 20 kHz at 48 kHz).
pub const NUM_COEFS: usize = 10;
const TRANSITION: f64 = 0.04;

/// All-pass coefficients for a half-band filter with `n` coefficients and the given transition
/// bandwidth (relative to the high sample rate, 0 < `transition` < 0.5).
pub fn design(n: usize, transition: f64) -> Vec<f64> {
    let order = n * 2 + 1;
    let (k, q) = transition_params(transition);
    (0..n).map(|i| coef(i, k, q, order)).collect()
}

fn transition_params(transition: f64) -> (f64, f64) {
    let mut k = ((1.0 - transition * 2.0) * PI / 4.0).tan();
    k *= k;
    let kksqrt = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - kksqrt) / (1.0 + kksqrt);
    let e2 = e * e;
    let e4 = e2 * e2;
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    (k, q)
}

fn coef(index: usize, k: f64, q: f64, order: usize) -> f64 {
    let c = (index + 1) as f64;
    let order = order as f64;

    let mut num = 0.0;
    let mut sign = 1.0;
    for i in 0.. {
        let term = q.powi((i * (i + 1)) as i32) * (((i * 2 + 1) as f64) * c * PI / order).sin() * sign;
        num += term;
        sign = -sign;
        if term.abs() <= 1e-100 || i > 100 {
            break;
        }
    }
    num *= q.powf(0.25);

    let mut den = 0.0;
    let mut sign = -1.0;
    for i in 1.. {
        let term = q.powi((i * i) as i32) * ((i as f64) * 2.0 * c * PI / order).cos() * sign;
        den += term;
        sign = -sign;
        if term.abs() <= 1e-100 || i > 100 {
            break;
        }
    }
    den += 0.5;

    let ww = num / den;
    let wwsq = ww * ww;
    let x = ((1.0 - wwsq * k) * (1.0 - wwsq / k)).sqrt() / (1.0 + wwsq);
    (1.0 - x) / (1.0 + x)
}

/// A cascade of first-order all-pass sections `y = a (x - y[n-1]) + x[n-1]`.
#[derive(Clone, Default)]
struct Path {
    coefs: Vec<f64>,
    x1: Vec<f64>,
    y1: Vec<f64>,
}

impl Path {
    fn new(coefs: Vec<f64>) -> Self {
        let n = coefs.len();
        Self {
            coefs,
            x1: vec![0.0; n],
            y1: vec![0.0; n],
        }
    }

    #[inline]
    fn process(&mut self, mut x: f64) -> f64 {
        for i in 0..self.coefs.len() {
            let y = self.coefs[i] * (x - self.y1[i]) + self.x1[i];
            self.x1[i] = x;
            self.y1[i] = y;
            x = y;
        }
        x
    }

    fn reset(&mut self) {
        self.x1.iter_mut().for_each(|v| *v = 0.0);
        self.y1.iter_mut().for_each(|v| *v = 0.0);
    }
}

fn paths() -> (Path, Path) {
    let c = design(NUM_COEFS, TRANSITION);
    let even = c.iter().step_by(2).copied().collect();
    let odd = c.iter().skip(1).step_by(2).copied().collect();
    (Path::new(even), Path::new(odd))
}

/// One channel of 2x up- and downsampling. Call [`Oversampler2x::up()`], process both samples
/// at the high rate, then pass them to [`Oversampler2x::down()`].
#[derive(Clone)]
pub struct Oversampler2x {
    up_a: Path,
    up_b: Path,
    down_a: Path,
    down_b: Path,
}

impl Default for Oversampler2x {
    fn default() -> Self {
        let (up_a, up_b) = paths();
        let (down_a, down_b) = paths();
        Self {
            up_a,
            up_b,
            down_a,
            down_b,
        }
    }
}

impl Oversampler2x {
    pub fn reset(&mut self) {
        for p in [&mut self.up_a, &mut self.up_b, &mut self.down_a, &mut self.down_b] {
            p.reset();
        }
    }

    /// One base-rate sample in, two high-rate samples out (in time order).
    #[inline]
    pub fn up(&mut self, x: f32) -> [f32; 2] {
        let x = x as f64;
        [self.up_a.process(x) as f32, self.up_b.process(x) as f32]
    }

    /// Two high-rate samples in (in time order), one base-rate sample out.
    #[inline]
    pub fn down(&mut self, s: [f32; 2]) -> f32 {
        (0.5 * (self.down_a.process(s[1] as f64) + self.down_b.process(s[0] as f64))) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Amplitude of the `freq` component of `x` (sampled at `fs`), by correlation.
    fn amplitude(x: &[f32], freq: f64, fs: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (n, &v) in x.iter().enumerate() {
            let ph = 2.0 * PI * freq * n as f64 / fs;
            re += v as f64 * ph.cos();
            im += v as f64 * ph.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len() as f64
    }

    fn db(x: f64) -> f64 {
        20.0 * x.max(1e-12).log10()
    }

    #[test]
    fn coefficients_are_stable_all_pass_values() {
        let c = design(NUM_COEFS, TRANSITION);
        assert_eq!(c.len(), NUM_COEFS);
        assert!(c.iter().all(|&a| a > 0.0 && a < 1.0), "{c:?}");
        assert!(c.windows(2).all(|w| w[0] < w[1]), "{c:?}");
    }

    #[test]
    fn upsampling_rejects_the_image() {
        let fs = 48_000.0;
        let f = 1000.0;
        let mut os = Oversampler2x::default();
        let n = 48_000;
        let mut hi = Vec::with_capacity(2 * n);
        for i in 0..n {
            let x = (2.0 * PI * f * i as f64 / fs).sin() as f32;
            hi.extend(os.up(x));
        }
        let hi = &hi[4000..];
        let wanted = amplitude(hi, f, 2.0 * fs);
        let image = amplitude(hi, fs - f, 2.0 * fs);
        assert!((db(wanted)).abs() < 0.05, "passband {}", db(wanted));
        assert!(db(image) < -80.0, "image {}", db(image));
    }

    #[test]
    fn downsampling_rejects_aliases_and_passes_the_band() {
        let fs = 48_000.0;
        for (f, expect_pass) in [(1000.0, true), (15_000.0, true), (30_000.0, false), (40_000.0, false)] {
            let mut os = Oversampler2x::default();
            let n = 48_000;
            let out: Vec<f32> = (0..n)
                .map(|i| {
                    let t = |k: usize| (2.0 * PI * f * k as f64 / (2.0 * fs)).sin() as f32;
                    os.down([t(2 * i), t(2 * i + 1)])
                })
                .collect();
            let out = &out[2000..];
            if expect_pass {
                let a = db(amplitude(out, f, fs));
                assert!(a.abs() < 0.05, "{f} Hz passband {a}");
            } else {
                let alias = fs * 2.0 - f;
                let rms = (out.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / out.len() as f64).sqrt();
                assert!(db(rms * 2f64.sqrt()) < -80.0, "{f} Hz (alias at {alias}) leaks {}", db(rms));
            }
        }
    }

    #[test]
    fn round_trip_is_flat_in_the_passband() {
        let fs = 48_000.0;
        for f in [50.0, 1000.0, 10_000.0, 18_000.0] {
            let mut os = Oversampler2x::default();
            let n = 48_000;
            let out: Vec<f32> = (0..n)
                .map(|i| {
                    let x = (2.0 * PI * f * i as f64 / fs).sin() as f32;
                    let hi = os.up(x);
                    os.down(hi)
                })
                .collect();
            let a = db(amplitude(&out[4000..], f, fs));
            assert!(a.abs() < 0.05, "{f} Hz: {a} dB");
        }
    }
}
