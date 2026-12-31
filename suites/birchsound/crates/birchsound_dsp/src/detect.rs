//! Finding resonances and turning them into cuts.
//!
//! The starting point is the resonance measure of M. Grachten, E. Deruty and A. Tanguy,
//! "Auto-adaptive Resonance Equalization using Dilated Residual Networks" (ISMIR 2019), section 2:
//! on a log-frequency scale, a resonance is what sticks out above a smoothed copy of the spectrum.
//! That measure ignores level, which is what the Soft mode needs; the Hard mode also requires the
//! resonance to be louder than a threshold. The two resolutions, the ballistics, and both
//! protection features are our own additions. The onset measure behind Protect Transients is the
//! usual rise in band energy (J. P. Bello et al., "A Tutorial on Onset Detection in Music
//! Signals", IEEE Trans. Speech and Audio Processing 13(5), 2005).

use crate::grid::{band_at, band_hz, sample, smooth, Bands, BANDS, PER_OCTAVE};
use crate::power_db;

/// The deepest cut possible.
pub const MAX_CUT_DB: f32 = 40.0;
/// Bands per onset detection group.
const GROUP: usize = 24;
const GROUPS: usize = BANDS / GROUP;

/// Everything that shapes the detection, each on a 0..10 scale unless noted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    pub hard: bool,
    pub detail: f32,
    pub attack: f32,
    pub release: f32,
    /// Offsets for the lows and the highs, -10..10.
    pub detail_tilt: [f32; 2],
    pub attack_tilt: [f32; 2],
    pub release_tilt: [f32; 2],
}

impl Default for Tuning {
    fn default() -> Self {
        Self { hard: false, detail: 5.0, attack: 5.0, release: 3.0, detail_tilt: [0.0; 2], attack_tilt: [0.0; 2], release_tilt: [0.0; 2] }
    }
}

/// How much the low and the high tilt controls affect a frequency (0..1): gentle shelves that are
/// complete below about 350 Hz and above about 2.5 kHz.
pub fn tilt_weights(hz: f32) -> [f32; 2] {
    [1.0 / (1.0 + (hz / 560.0).powi(4)), 1.0 / (1.0 + (1700.0 / hz).powi(4))]
}

fn tilted(v: f32, tilt: [f32; 2], hz: f32) -> f32 {
    let w = tilt_weights(hz);
    (v + tilt[0] * w[0] + tilt[1] * w[1]).clamp(0.0, 10.0)
}

pub fn attack_seconds(v: f32, hz: f32) -> f32 {
    0.001 * (v * 0.75).exp2() * (1000.0 / hz).powf(0.35)
}

pub fn release_seconds(v: f32, hz: f32) -> f32 {
    0.010 * (v * 0.7).exp2() * (1000.0 / hz).powf(0.35)
}

/// Per-band values derived from [`Tuning`], recomputed when it changes.
pub struct Shape {
    key: Option<(Tuning, f32)>,
    /// Width of a resonance and of its surroundings, in octaves.
    fine: Bands,
    coarse: Bands,
    /// Per-hop smoothing factors.
    level: Bands,
    attack: Bands,
    release: Bands,
}

impl Default for Shape {
    fn default() -> Self {
        Self { key: None, fine: [0.1; BANDS], coarse: [1.0; BANDS], level: [1.0; BANDS], attack: [1.0; BANDS], release: [1.0; BANDS] }
    }
}

impl Shape {
    /// `hop_s` is the time between frames.
    pub fn update(&mut self, t: &Tuning, hop_s: f32) {
        if self.key == Some((*t, hop_s)) {
            return;
        }
        self.key = Some((*t, hop_s));
        for b in 0..BANDS {
            let hz = band_hz(b);
            let detail = tilted(t.detail, t.detail_tilt, hz);
            self.fine[b] = 0.7 * (-0.45 * detail).exp2();
            self.coarse[b] = 3.0 * (-0.2 * detail).exp2();
            let step = |seconds: f32| 1.0 - (-hop_s / seconds.max(1e-5)).exp();
            // Averaging keeps the random ripple of noisy sounds from passing for resonances. Soft
            // mode averages longer, more so for narrow cuts; Hard mode stays quick
            let average = if t.hard { 0.005 } else { 0.012 * (0.6 + 0.14 * detail) };
            self.level[b] = step(average * (1000.0 / hz).powf(0.3).clamp(0.5, 3.0));
            self.attack[b] = step(attack_seconds(tilted(t.attack, t.attack_tilt, hz), hz));
            self.release[b] = step(release_seconds(tilted(t.release, t.release_tilt, hz), hz));
        }
    }
}

/// Zero below `-w`, `x` above `w`, smooth in between.
#[inline]
pub(crate) fn knee(x: f32, w: f32) -> f32 {
    if x <= -w {
        0.0
    } else if x >= w {
        x
    } else {
        (x + w) * (x + w) / (4.0 * w)
    }
}

/// Compresses large values: a pure tone sticks out of near silence by tens of dB, and cutting it by
/// as much would only turn it down.
#[inline]
fn strong(x: f32) -> f32 {
    10.0 * (x / 10.0).ln_1p()
}

/// How far each band sticks out of its surroundings, in dB (negative in dips).
fn prominence(power: &Bands, coarse: &Bands, level_db: &mut Bands, out: &mut Bands) {
    // Averaging amplitudes rather than dB: silence between harmonics doesn't count as a level
    let mut around = [0.0; BANDS];
    for ((a, l), p) in around.iter_mut().zip(level_db.iter_mut()).zip(power) {
        *a = p.max(0.0).sqrt();
        *l = power_db(*p);
    }
    smooth(&mut around, coarse);
    for ((o, l), a) in out.iter_mut().zip(level_db.iter()).zip(&around) {
        *o = l - power_db(a * a);
    }
}

pub struct Frame<'a> {
    /// Power per band, not averaged.
    pub power: &'a Bands,
    /// Power per band from the short window only, for onsets.
    pub quick: &'a Bands,
    /// Depth 0..10.
    pub depth: f32,
    /// Depth curve in dB.
    pub curve: &'a Bands,
    /// Scales the cuts (stereo focus).
    pub amount: f32,
    /// Fundamental frequency and how much to protect its harmonics (0..1).
    pub harmonics: Option<(f32, f32)>,
    /// Protect Transients, 0..1.
    pub transients: f32,
    pub hop_s: f32,
}

/// Finds hits: sudden rises of the energy around each octave.
#[derive(Default)]
pub struct Onsets {
    slow: [f32; GROUPS],
    onset: [f32; GROUPS],
}

impl Onsets {
    pub fn track(&mut self, quick: &Bands, hop_s: f32) {
        let mut groups = [0.0f32; GROUPS];
        for (g, p) in groups.iter_mut().zip(quick.as_chunks::<GROUP>().0) {
            *g = p.iter().sum();
        }
        let follow = 1.0 - (-hop_s / 0.08).exp();
        let fall = (-hop_s / 0.04).exp();
        for g in 0..GROUPS {
            // With its neighbors: a single octave of noise fluctuates too much
            let e = groups[g] + 0.5 * (groups[g.saturating_sub(1)] + groups[(g + 1).min(GROUPS - 1)]);
            let rise = power_db(e + 1e-9) - power_db(self.slow[g] + 1e-9);
            self.slow[g] += (e - self.slow[g]) * follow;
            self.onset[g] = ((rise - 5.0) / 7.0).clamp(0.0, 1.0).max(self.onset[g] * fall);
        }
    }

    /// 0..1 for a band: how much of a hit is in progress there.
    pub fn at(&self, b: usize) -> f32 {
        let x = ((b as f32 - 0.5 * PER_OCTAVE) / GROUP as f32).clamp(0.0, (GROUPS - 1) as f32);
        let i = (x as usize).min(GROUPS - 2);
        self.onset[i] + (self.onset[i + 1] - self.onset[i]) * (x - i as f32)
    }
}

/// The state of one channel's detection.
pub struct Detector {
    level: Bands,
    held: Bands,
    onsets: Onsets,
    /// The measured level per band in dB, for display.
    pub level_db: Bands,
    /// The resulting cut per band, in positive dB, before any limit.
    pub cut: Bands,
}

impl Default for Detector {
    fn default() -> Self {
        Self { level: [0.0; BANDS], held: [0.0; BANDS], onsets: Onsets::default(), level_db: [-160.0; BANDS], cut: [0.0; BANDS] }
    }
}

impl Detector {
    pub fn process(&mut self, f: &Frame, shape: &Shape) {
        let hard = shape.key.is_some_and(|k| k.0.hard);
        for ((l, p), a) in self.level.iter_mut().zip(f.power).zip(&shape.level) {
            *l += (p - *l) * a;
        }
        let mut fine = self.level;
        smooth(&mut fine, &shape.fine);
        let mut excess = [0.0; BANDS];
        prominence(&fine, &shape.coarse, &mut self.level_db, &mut excess);
        if let Some((f0, amount)) = f.harmonics.filter(|h| h.1 > 0.0 && h.0 > 0.0) {
            self.spare_harmonics(f0, amount, &shape.coarse, &mut excess);
        }

        self.onsets.track(f.quick, f.hop_s);
        for b in 0..BANDS {
            let relax = if f.transients > 0.0 { 1.0 - f.transients * self.onsets.at(b) } else { 1.0 };
            let level = self.level_db[b];
            let depth = (f.depth * (f.curve[b] * (std::f32::consts::LN_10 / 20.0)).exp()).min(15.0);
            // Fade out near silence, so the noise floor is left alone
            let audible = ((level + 96.0) / 12.0).clamp(0.0, 1.0);
            let wanted = if hard {
                // The threshold falls as Depth rises, and the resonance has to be above it
                let over = knee(level + f.curve[b] + 22.0 + 6.0 * f.depth, 4.0);
                strong(knee(excess[b] - 1.0, 1.5).min(over)) * (0.6 + 0.12 * depth) * depth.min(1.0)
            } else {
                let threshold = (4.5 - 0.4 * depth).max(1.0);
                strong(knee(excess[b] - threshold, 2.5)) * 1.1 * (depth / 5.0).powf(1.25)
            };
            let target = (wanted * audible * f.amount).min(MAX_CUT_DB);
            let held = &mut self.held[b];
            let a = if target > *held { shape.attack[b] } else { shape.release[b] };
            *held += (target - *held) * a;
            if *held < 1e-3 && target == 0.0 {
                *held = 0.0;
            }
            self.cut[b] = *held * relax;
        }
    }

    /// Judges harmonics against the harmonics next to them instead of against the gaps between:
    /// only one that is louder than its neighbors is still a resonance. A build-up over several
    /// harmonics keeps counting through the envelope over them.
    fn spare_harmonics(&self, f0: f32, amount: f32, coarse: &Bands, excess: &mut Bands) {
        let mut width = [0.0; BANDS];
        for (b, w) in width.iter_mut().enumerate() {
            let hz = band_hz(b);
            *w = (2.0 * ((hz + 1.2 * f0) / (hz - 1.2 * f0).max(0.35 * hz)).log2()).min(3.0);
        }
        let mut envelope = self.level;
        smooth(&mut envelope, &width);
        let (mut unused, mut broad) = ([0.0; BANDS], [0.0; BANDS]);
        let mut wide = *coarse;
        for (c, w) in wide.iter_mut().zip(&width) {
            *c = c.max(2.0 * w);
        }
        prominence(&envelope, &wide, &mut unused, &mut broad);
        for b in 0..BANDS {
            let hz = band_hz(b);
            let near = |d: f32| sample(&self.level_db, band_at(hz + d * f0));
            // The lowest harmonics have no neighbors below and are naturally louder
            let (expected, slack) = if hz > 2.5 * f0 {
                (0.25 * (near(-2.0) + near(-1.0) + near(1.0) + near(2.0)), 1.0)
            } else if hz > 1.5 * f0 {
                (0.5 * (near(-1.0) + near(1.0)), 2.0)
            } else {
                (near(1.0), 8.0)
            };
            let alone = self.level_db[b] - expected - slack;
            let spared = excess[b].min(alone.max(broad[b]));
            excess[b] += (spared - excess[b]) * amount;
        }
    }

    /// Averages the state of two channels, for when their meaning changes.
    pub fn merge(a: &mut Self, b: &mut Self) {
        for (x, y) in a.held.iter_mut().chain(&mut a.level).zip(b.held.iter_mut().chain(&mut b.level)) {
            let m = 0.5 * (*x + *y);
            (*x, *y) = (m, m);
        }
    }
}
