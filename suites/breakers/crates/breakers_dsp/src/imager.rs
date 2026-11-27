//! The Core Series stereo image processor (B-Stereo): width, asymmetry, rotation and a phase-compensated
//! bass shuffler, built on the classic mid/side techniques.
//!
//! Signal flow, in this order:
//!
//! input mode (L/R, or M/S decoded to L/R) → polarity → swap → Width → Asymmetry → Rotation
//!   → Shuffle (with Bass Trim) → Gain
//!
//! Width, Asymmetry and Rotation are a single 2 x 2 matrix, so mono sounds stay uncolored:
//!
//! - **Width** scales the side signal: 0 is mono, 1 unchanged, above 1 the edges move beyond
//!   the speakers.
//! - **Asymmetry** is a balance control followed by the rotation that puts the centre back in
//!   the middle: `M' = M - sin(a) S`, `S' = cos(a) S`. Centre sounds are untouched; negative
//!   values favour the left side, positive the right, and +/-90 degrees folds the favoured side
//!   into the centre and removes the other.
//! - **Rotation** turns the whole image, keeping every level: a sound at pan angle `p` (0 left,
//!   45 degrees centre, 90 right) moves to `p + r`. Positive is to the right. Sounds rotated
//!   past an edge come back in antiphase on the other side.
//!
//! The shuffler widens the bass: mid and side are each split by the same Linkwitz-Riley
//! crossover, and the side's lows are raised by the Shuffle factor. The crossover's two bands
//! are always in phase, so mid and side keep identical phase responses (the phase compensation)
//! and the image doesn't smear; the whole output passes through the same allpass. Mono sounds
//! (no side signal) are untouched by shuffling. Bass Trim adjusts the lows of both.

use crate::db_to_gain;
use crate::florence::{high_pass2, low_pass2};
use craft_dsp::filter::{Biquad, BiquadState};
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_4};

pub const WIDTH_MAX: f32 = 3.0;
pub const ASYMMETRY_MAX: f32 = 90.0;
pub const ROTATION_MAX: f32 = 45.0;
pub const SHUFFLE_MAX: f32 = 3.0;
pub const SHUFFLE_HZ_MIN: f32 = 350.0;
pub const SHUFFLE_HZ_MAX: f32 = 1400.0;
pub const BASS_TRIM_MAX: f32 = 6.0;
pub const GAIN_MIN: f32 = -24.0;

/// Switch changes (input mode, polarity, swap) crossfade over this long (ms).
const SWITCH_MS: f32 = 10.0;
/// Recompute the crossover this often (samples).
const CHUNK: usize = 32;

/// A 2 x 2 matrix: `[l, r] = [[a, b], [c, d]] x [in0, in1]`.
pub type Matrix = [[f32; 2]; 2];

pub const IDENTITY: Matrix = [[1.0, 0.0], [0.0, 1.0]];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImagerSettings {
    /// Inputs carry M (first) and S (second) instead of L and R.
    pub ms_input: bool,
    /// Polarity of each input (L and R, or M and S in M/S mode).
    pub invert: [bool; 2],
    /// Swap the inputs (L and R, or M and S in M/S mode).
    pub swap: bool,
    pub width: f32,
    /// Degrees, -90 to 90.
    pub asymmetry: f32,
    /// Degrees, -45 to 45.
    pub rotation: f32,
    /// Bass width factor, 1 (off) to 3.
    pub shuffle: f32,
    /// The frequency below which Shuffle widens (Hz).
    pub shuffle_hz: f32,
    pub bass_trim_db: f32,
    pub gain_db: f32,
}

impl Default for ImagerSettings {
    fn default() -> Self {
        Self { ms_input: false, invert: [false; 2], swap: false, width: 1.0, asymmetry: 0.0, rotation: 0.0, shuffle: 1.0, shuffle_hz: 650.0, bass_trim_db: 0.0, gain_db: 0.0 }
    }
}

fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    [
        [a[0][0] * b[0][0] + a[0][1] * b[1][0], a[0][0] * b[0][1] + a[0][1] * b[1][1]],
        [a[1][0] * b[0][0] + a[1][1] * b[1][0], a[1][0] * b[0][1] + a[1][1] * b[1][1]],
    ]
}

#[inline]
fn apply(m: &Matrix, x: [f32; 2]) -> [f32; 2] {
    [m[0][0] * x[0] + m[0][1] * x[1], m[1][0] * x[0] + m[1][1] * x[1]]
}

/// L/R to M/S (M = (L + R) / 2, S = (L - R) / 2) and back (L = M + S, R = M - S).
const TO_MS: Matrix = [[0.5, 0.5], [0.5, -0.5]];
const FROM_MS: Matrix = [[1.0, 1.0], [1.0, -1.0]];

/// The input stage: polarity and swap act on the raw inputs, then M/S inputs are decoded.
pub fn input_matrix(ms_input: bool, invert: [bool; 2], swap: bool) -> Matrix {
    let p = [if invert[0] { -1.0 } else { 1.0 }, if invert[1] { -1.0 } else { 1.0 }];
    let fix = if swap { [[0.0, p[1]], [p[0], 0.0]] } else { [[p[0], 0.0], [0.0, p[1]]] };
    if ms_input { mul(&FROM_MS, &fix) } else { fix }
}

/// Width, then Asymmetry, then Rotation, as one L/R to L/R matrix.
pub fn image_matrix(width: f32, asymmetry_deg: f32, rotation_deg: f32) -> Matrix {
    let a = asymmetry_deg.clamp(-ASYMMETRY_MAX, ASYMMETRY_MAX).to_radians();
    let w = width.clamp(0.0, WIDTH_MAX);
    // In M/S: width scales S; asymmetry mixes S into M and narrows S
    let ms: Matrix = [[1.0, -a.sin() * w], [0.0, a.cos() * w]];
    let r = rotation_deg.clamp(-ROTATION_MAX, ROTATION_MAX).to_radians();
    let (s, c) = r.sin_cos();
    let rot: Matrix = [[c, -s], [s, c]];
    mul(&rot, &mul(&FROM_MS, &mul(&ms, &TO_MS)))
}

/// Where the original left, centre and right sounds end up (no shuffling): for each, the
/// direction (radians from straight ahead, negative to the left; past +/-90 degrees is
/// antiphase) and level (dB, 0 for an unchanged sound).
pub fn vectors(width: f32, asymmetry_deg: f32, rotation_deg: f32, gain_db: f32) -> [(f32, f32); 3] {
    let m = image_matrix(width, asymmetry_deg, rotation_deg);
    let g = db_to_gain(gain_db);
    // Sources of unit power: hard left, centre (equal power), hard right
    let sources = [[1.0, 0.0], [FRAC_1_SQRT_2, FRAC_1_SQRT_2], [0.0, 1.0]];
    sources.map(|src| {
        let [l, r] = apply(&m, src);
        let (l, r) = (l * g, r * g);
        let (mid, side) = (0.5 * (l + r), 0.5 * (l - r));
        // Straight ahead for M only, 45 degrees for a hard-panned sound, 90 for pure S
        let angle = (-side).atan2(mid);
        (angle, 10.0 * (l * l + r * r + 1e-12).log10())
    })
}

/// A fourth-order Linkwitz-Riley split of one signal into in-phase low and high bands.
#[derive(Debug, Clone, Default)]
struct Crossover {
    lp: [BiquadState; 2],
    hp: [BiquadState; 2],
}

impl Crossover {
    #[inline]
    fn split(&mut self, lp: &Biquad, hp: &Biquad, x: f32) -> (f32, f32) {
        let x = x as f64;
        let lo = self.lp[0].process(lp, x);
        let lo = self.lp[1].process(lp, lo);
        let hi = self.hp[0].process(hp, x);
        let hi = self.hp[1].process(hp, hi);
        (lo as f32, hi as f32)
    }

    fn reset(&mut self) {
        self.lp.iter_mut().chain(self.hp.iter_mut()).for_each(|s| s.reset());
    }
}

/// A value gliding linearly to its target.
#[derive(Debug, Clone, Copy)]
struct Glide {
    value: f32,
    target: f32,
}

impl Glide {
    fn new(v: f32) -> Self {
        Self { value: v, target: v }
    }

    #[inline]
    fn next(&mut self, step: f32) -> f32 {
        self.value += (self.target - self.value).clamp(-step, step);
        self.value
    }
}

pub struct Imager {
    sr: f32,
    settings: ImagerSettings,
    /// The input and image matrices, crossfaded entry by entry.
    input: [[Glide; 2]; 2],
    image: [[Glide; 2]; 2],
    shuffle: Glide,
    trim: Glide,
    gain: Glide,
    switch_step: f32,
    param_step: f32,
    lp: Biquad,
    hp: Biquad,
    xover_hz: f32,
    mid: Crossover,
    side: Crossover,
    countdown: usize,
}

impl Imager {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sr: sample_rate,
            settings: ImagerSettings::default(),
            input: IDENTITY.map(|row| row.map(Glide::new)),
            image: IDENTITY.map(|row| row.map(Glide::new)),
            shuffle: Glide::new(1.0),
            trim: Glide::new(1.0),
            gain: Glide::new(1.0),
            switch_step: 1.0 / (SWITCH_MS * 0.001 * sample_rate),
            // Continuous controls are already smoothed by the host side; this only removes
            // zipper noise between updates
            param_step: 1.0 / (0.002 * sample_rate),
            lp: Biquad::IDENTITY,
            hp: Biquad::IDENTITY,
            xover_hz: 0.0,
            mid: Crossover::default(),
            side: Crossover::default(),
            countdown: 0,
        };
        s.set(&ImagerSettings::default());
        s.snap();
        s
    }

    /// No look-ahead: the imager has no latency.
    pub fn latency(&self) -> usize {
        0
    }

    pub fn set(&mut self, s: &ImagerSettings) {
        self.settings = *s;
        let input = input_matrix(s.ms_input, s.invert, s.swap);
        let image = image_matrix(s.width, s.asymmetry, s.rotation);
        for r in 0..2 {
            for c in 0..2 {
                self.input[r][c].target = input[r][c];
                self.image[r][c].target = image[r][c];
            }
        }
        let shuffle = s.shuffle.clamp(1.0, SHUFFLE_MAX);
        self.shuffle.target = shuffle;
        self.trim.target = db_to_gain(s.bass_trim_db.clamp(-BASS_TRIM_MAX, BASS_TRIM_MAX));
        self.gain.target = db_to_gain(s.gain_db.clamp(GAIN_MIN, 0.0));
    }

    /// Jump straight to the current settings (after loading state, or a reset).
    pub fn snap(&mut self) {
        for g in self.input.iter_mut().chain(self.image.iter_mut()).flatten() {
            g.value = g.target;
        }
        for g in [&mut self.shuffle, &mut self.trim, &mut self.gain] {
            g.value = g.target;
        }
        self.update_crossover();
    }

    pub fn reset(&mut self) {
        self.mid.reset();
        self.side.reset();
        self.snap();
    }

    fn update_crossover(&mut self) {
        let hz = self.settings.shuffle_hz.clamp(SHUFFLE_HZ_MIN, SHUFFLE_HZ_MAX);
        if hz != self.xover_hz {
            self.xover_hz = hz;
            self.lp = low_pass2(hz as f64, FRAC_1_SQRT_2 as f64, self.sr as f64);
            self.hp = high_pass2(hz as f64, FRAC_1_SQRT_2 as f64, self.sr as f64);
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        if self.countdown == 0 {
            self.countdown = CHUNK;
            self.update_crossover();
        }
        self.countdown -= 1;

        let (sw, pw) = (self.switch_step, self.param_step);
        let input = [[self.input[0][0].next(sw), self.input[0][1].next(sw)], [self.input[1][0].next(sw), self.input[1][1].next(sw)]];
        let image = [[self.image[0][0].next(pw), self.image[0][1].next(pw)], [self.image[1][0].next(pw), self.image[1][1].next(pw)]];
        let [l, r] = apply(&image, apply(&input, x));

        // The shuffler: identical crossovers on mid and side, the side's lows raised
        let shuffle = self.shuffle.next(pw);
        let trim = self.trim.next(pw);
        let (m_lo, m_hi) = self.mid.split(&self.lp, &self.hp, 0.5 * (l + r));
        let (s_lo, s_hi) = self.side.split(&self.lp, &self.hp, 0.5 * (l - r));
        let m = m_lo * trim + m_hi;
        let s = s_lo * trim * shuffle + s_hi;

        let g = self.gain.next(pw * 0.25);
        [(m + s) * g, (m - s) * g]
    }
}

/// The correlation between the channels (-1 to +1), averaged over about 300 ms.
#[derive(Debug, Clone)]
pub struct Correlation {
    k: f32,
    lr: f32,
    ll: f32,
    rr: f32,
}

impl Correlation {
    pub fn new(sample_rate: f32) -> Self {
        Self { k: crate::coef(300.0, sample_rate), lr: 0.0, ll: 0.0, rr: 0.0 }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) {
        self.lr += (x[0] * x[1] - self.lr) * self.k;
        self.ll += (x[0] * x[0] - self.ll) * self.k;
        self.rr += (x[1] * x[1] - self.rr) * self.k;
    }

    /// +1 for identical channels, 0 for unrelated ones, -1 for opposite polarity. Silence
    /// reads +1 (nothing to cancel).
    pub fn value(&self) -> f32 {
        let d = (self.ll * self.rr).sqrt();
        if d < 1e-10 { 1.0 } else { (self.lr / d).clamp(-1.0, 1.0) }
    }

    pub fn reset(&mut self) {
        self.lr = 0.0;
        self.ll = 0.0;
        self.rr = 0.0;
    }
}

/// The pan angle (0 left, pi/4 centre, pi/2 right) of a pair of in-phase gains.
pub fn pan_angle(l: f32, r: f32) -> f32 {
    r.atan2(l)
}

/// Gains for a sound at pan angle `p` (equal power).
pub fn pan_gains(p: f32) -> [f32; 2] {
    [p.cos(), p.sin()]
}

/// The pan angle of the centre.
pub const CENTRE: f32 = FRAC_PI_4;

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{PI, TAU};

    const SR: f32 = 48_000.0;

    fn close(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    fn matrix_close(a: &Matrix, b: &Matrix) -> bool {
        (0..2).all(|r| (0..2).all(|c| close(a[r][c], b[r][c], 1e-5)))
    }

    #[test]
    fn neutral_settings_are_identity() {
        assert!(matrix_close(&image_matrix(1.0, 0.0, 0.0), &IDENTITY));
        assert!(matrix_close(&input_matrix(false, [false; 2], false), &IDENTITY));
    }

    #[test]
    fn width_zero_is_mono_and_leaves_the_centre() {
        let m = image_matrix(0.0, 0.0, 0.0);
        let [l, r] = apply(&m, [1.0, 0.0]);
        assert!(close(l, r, 1e-6) && close(l, 0.5, 1e-6));
        // Centre sounds don't change at any width
        for w in [0.0, 0.5, 2.0, 3.0] {
            let [l, r] = apply(&image_matrix(w, 0.0, 0.0), [1.0, 1.0]);
            assert!(close(l, 1.0, 1e-6) && close(r, 1.0, 1e-6), "{w}");
        }
        // Above 1 the edges move past the speakers: a hard-left sound gains an antiphase right
        let [l, r] = apply(&image_matrix(2.0, 0.0, 0.0), [1.0, 0.0]);
        assert!(l > 1.0 && r < 0.0);
    }

    #[test]
    fn asymmetry_rebalances_the_sides_and_keeps_the_centre() {
        let m = image_matrix(1.0, -30.0, 0.0);
        let [cl, cr] = apply(&m, [1.0, 1.0]);
        assert!(close(cl, 1.0, 1e-6) && close(cr, 1.0, 1e-6));
        let power = |x: [f32; 2]| x[0] * x[0] + x[1] * x[1];
        let left = power(apply(&m, [1.0, 0.0]));
        let right = power(apply(&m, [0.0, 1.0]));
        assert!(left > 1.0 && right < 1.0, "{left} {right}");
        // And it changes the mono balance too
        let mono = |x: [f32; 2]| x[0] + x[1];
        assert!(mono(apply(&m, [1.0, 0.0])) > mono(apply(&m, [0.0, 1.0])));
    }

    #[test]
    fn rotation_pans_without_changing_levels() {
        // A centre sound (dual mono) rotated 45 degrees right lands hard right
        let [l, r] = apply(&image_matrix(1.0, 0.0, 45.0), pan_gains(CENTRE));
        assert!(close(l, 0.0, 1e-6) && close(r, 1.0, 1e-6));
        // Every source keeps its power and moves by the rotation
        for p in [0.0, 0.3, CENTRE, 1.2] {
            let [l, r] = apply(&image_matrix(1.0, 0.0, -20.0), pan_gains(p));
            assert!(close(l * l + r * r, 1.0, 1e-5));
            assert!(close(pan_angle(l, r), p - 20f32.to_radians(), 1e-5), "{p}");
        }
    }

    #[test]
    fn ms_input_decodes_and_its_switches_behave_as_described() {
        // M only decodes to the centre, S only to opposite-polarity sides
        assert_eq!(apply(&input_matrix(true, [false; 2], false), [0.5, 0.0]), [0.5, 0.5]);
        assert_eq!(apply(&input_matrix(true, [false; 2], false), [0.0, 0.5]), [0.5, -0.5]);
        let lr = apply(&input_matrix(true, [false; 2], false), [0.6, 0.2]);
        // One polarity button in M/S mode swaps left and right
        let flipped = apply(&input_matrix(true, [true, false], false), [0.6, 0.2]);
        assert!(close(flipped[0], -lr[1], 1e-6) && close(flipped[1], -lr[0], 1e-6));
        // Swap in M/S mode leaves left and right in place, one of them inverted
        let swapped = apply(&input_matrix(true, [false; 2], true), [0.6, 0.2]);
        assert!(close(swapped[0], lr[0], 1e-6) && close(swapped[1], -lr[1], 1e-6));
    }

    #[test]
    fn vectors_show_positions_and_levels() {
        let v = vectors(1.0, 0.0, 0.0, 0.0);
        assert!(close(v[0].0, -FRAC_PI_4, 1e-5) && close(v[1].0, 0.0, 1e-5) && close(v[2].0, FRAC_PI_4, 1e-5));
        assert!(v.iter().all(|(_, db)| close(*db, 0.0, 1e-3)));
        // Gain lowers them all; wider pushes the sides out and up
        assert!(vectors(1.0, 0.0, 0.0, -6.0).iter().all(|(_, db)| close(*db, -6.0, 1e-2)));
        let wide = vectors(2.0, 0.0, 0.0, 0.0);
        assert!(wide[0].0 < -FRAC_PI_4 && wide[0].1 > 0.0 && close(wide[1].1, 0.0, 1e-3));
        // Rotating right turns all three right
        let rot = vectors(1.0, 0.0, 20.0, 0.0);
        assert!(rot.iter().zip(v.iter()).all(|(a, b)| a.0 > b.0));
    }

    /// Steady-state gain (output amplitude / input amplitude) of a sine through the imager.
    fn run(s: &ImagerSettings, freq: f32, input: [f32; 2]) -> ([f32; 2], Vec<[f32; 2]>) {
        let mut im = Imager::new(SR);
        im.set(s);
        im.snap();
        let n = (SR * 0.5) as usize;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let v = (TAU * freq * i as f32 / SR).sin();
            out.push(im.process([v * input[0], v * input[1]]));
        }
        let tail = &out[n / 2..];
        let peak = |c: usize| tail.iter().map(|y| y[c].abs()).fold(0.0, f32::max);
        ([peak(0), peak(1)], out)
    }

    #[test]
    fn neutral_imager_is_flat_and_mono_stays_uncolored() {
        let s = ImagerSettings::default();
        for f in [60.0, 650.0, 5000.0] {
            let (g, _) = run(&s, f, [1.0, 0.3]);
            assert!(close(g[0], 1.0, 0.01) && close(g[1], 0.3, 0.01), "{f}: {g:?}");
        }
        // Shuffling doesn't touch dual mono
        let s = ImagerSettings { shuffle: 3.0, ..ImagerSettings::default() };
        for f in [60.0, 650.0, 5000.0] {
            let (g, _) = run(&s, f, [1.0, 1.0]);
            assert!(close(g[0], 1.0, 0.01) && close(g[1], 1.0, 0.01), "{f}: {g:?}");
        }
    }

    #[test]
    fn shuffle_widens_the_bass_in_phase() {
        let s = ImagerSettings { shuffle: 2.0, shuffle_hz: 650.0, ..ImagerSettings::default() };
        let ms = |y: &[[f32; 2]]| {
            let tail = &y[y.len() / 2..];
            let m: Vec<f32> = tail.iter().map(|v| 0.5 * (v[0] + v[1])).collect();
            let s: Vec<f32> = tail.iter().map(|v| 0.5 * (v[0] - v[1])).collect();
            let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
            let dot: f32 = m.iter().zip(&s).map(|(a, b)| a * b).sum::<f32>() / m.len() as f32;
            (rms(&m), rms(&s), dot / (rms(&m) * rms(&s)))
        };
        // A hard-left sound: M = S at the input
        let (_, low) = run(&s, 80.0, [1.0, 0.0]);
        let (m, sd, corr) = ms(&low);
        assert!(close(sd / m, 2.0, 0.05), "low S/M {}", sd / m);
        // Phase compensated: mid and side stay in phase
        assert!(corr > 0.999, "{corr}");
        let (_, high) = run(&s, 6000.0, [1.0, 0.0]);
        let (m, sd, corr) = ms(&high);
        assert!(close(sd / m, 1.0, 0.03) && corr > 0.999, "high S/M {} {corr}", sd / m);
    }

    #[test]
    fn bass_trim_and_gain() {
        let base = run(&ImagerSettings::default(), 60.0, [1.0, 1.0]).0[0];
        let trimmed = run(&ImagerSettings { bass_trim_db: 6.0, ..ImagerSettings::default() }, 60.0, [1.0, 1.0]).0[0];
        assert!(close(trimmed / base, 2.0, 0.05), "{}", trimmed / base);
        let quiet = run(&ImagerSettings { gain_db: -12.0, ..ImagerSettings::default() }, 1000.0, [1.0, 1.0]).0[0];
        assert!(close(quiet, 0.251, 0.01), "{quiet}");
    }

    #[test]
    fn switches_crossfade_without_jumps() {
        let mut im = Imager::new(SR);
        let mut last = [0.0f32; 2];
        let mut worst = 0.0f32;
        for i in 0..4800 {
            if i == 2400 {
                im.set(&ImagerSettings { invert: [true, false], swap: true, ..ImagerSettings::default() });
            }
            let v = 0.5 * (TAU * 100.0 * i as f32 / SR).sin();
            let y = im.process([v, v]);
            if i > 10 {
                worst = worst.max((y[0] - last[0]).abs()).max((y[1] - last[1]).abs());
            }
            last = y;
        }
        // A 100 Hz sine at 0.5 moves at most ~0.0066 per sample; a hard switch would jump ~1
        assert!(worst < 0.02, "{worst}");
    }

    #[test]
    fn correlation_reads_phase() {
        let mut c = Correlation::new(SR);
        for i in 0..24_000 {
            let v = (TAU * 300.0 * i as f32 / SR).sin();
            c.process([v, v]);
        }
        assert!(close(c.value(), 1.0, 0.01));
        c.reset();
        for i in 0..24_000 {
            let v = (TAU * 300.0 * i as f32 / SR).sin();
            c.process([v, -v]);
        }
        assert!(close(c.value(), -1.0, 0.01));
        c.reset();
        for i in 0..24_000 {
            let t = i as f32 / SR;
            c.process([(TAU * 300.0 * t).sin(), (TAU * 300.0 * t + PI / 2.0).sin()]);
        }
        assert!(c.value().abs() < 0.05);
    }
}
