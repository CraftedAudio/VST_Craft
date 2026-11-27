//! The Florence Series processing: a smooth program compressor with automatic release, a
//! gate/expander, side-chain filters, a four-band channel equalizer, and the vocal processor
//! built from them.
//!
//! - [`Compressor`]: a log-domain compressor on an energy (mean-square) detector with a soft
//!   knee. Ratios below 1:1 expand upward above the threshold. In **Vox** mode an 18 dB soft knee
//!   centered on the threshold runs from 1:1 (9 dB below) through 2:1 (at the threshold) to a
//!   brick wall (9 dB over), see [`vox_curve`]. Automatic release (ARC) recovers
//!   quickly from short peaks and slowly where the level itself sits over the threshold.
//! - [`Expander`]: below the threshold, either a gentle 1:2 downward expander with a soft knee
//!   or a gate with hysteresis, never going further down than the floor.
//! - [`ScFilter`]: high-pass, low-pass, band-pass or band-reject filters for the side chains.
//! - [`ChannelEq`]: four bands in double precision. Bells are asymmetric (a cut is about twice
//!   as narrow as the same boost), shelves come as analog (a gentle dip or bump outside the
//!   shelf) or resonant (pronounced overshoot set by Q), and the outer bands offer third-order
//!   high- and low-pass filters whose Q softens the knee (18 dB/oct at Q 1).
//! - [`Vox`]: gate, then the vocal compressor with automatic makeup, then a look-ahead limiter
//!   whose ceiling is the output gain.
//! - [`ProgramCompressor`]: the classic five-control compressor/expander on the vocal
//!   compressor's detector and 18 dB centered knee (ratios 0.5:1 to 50:1), its release shaped by automatic release and by the Electro or Opto
//!   behavior, an optional Warm character, makeup gain, a dry/wet mix, output trim and a
//!   0 dBFS look-ahead limiter.
//! - [`rotate`] and [`pan`]: stereo image rotation and mono-to-stereo panning.

use crate::maximizer::{Limiter, LimiterSettings};
use crate::{coef, db_to_gain};
use craft_dsp::filter::{Biquad, BiquadState};
use std::f64::consts::PI;

/// Levels at or below this are treated as minus infinity (gate threshold and floor).
pub const MINUS_INF_DB: f32 = -90.0;

// --- Filter design (cookbook biquads, double precision) ------------------------------------

fn norm(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Biquad {
    Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
}

fn w0(freq: f64, sr: f64) -> f64 {
    2.0 * PI * freq.clamp(5.0, sr * 0.49) / sr
}

pub(crate) fn peaking(freq: f64, gain_db: f64, q: f64, sr: f64) -> Biquad {
    let a = 10f64.powf(gain_db / 40.0);
    let w = w0(freq, sr);
    let alpha = w.sin() / (2.0 * q.max(0.01));
    let c = w.cos();
    norm(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a)
}

pub(crate) fn low_shelf(freq: f64, gain_db: f64, q: f64, sr: f64) -> Biquad {
    let a = 10f64.powf(gain_db / 40.0);
    let w = w0(freq, sr);
    let (c, alpha) = (w.cos(), w.sin() / (2.0 * q.max(0.01)));
    let s = 2.0 * a.sqrt() * alpha;
    norm(
        a * ((a + 1.0) - (a - 1.0) * c + s),
        2.0 * a * ((a - 1.0) - (a + 1.0) * c),
        a * ((a + 1.0) - (a - 1.0) * c - s),
        (a + 1.0) + (a - 1.0) * c + s,
        -2.0 * ((a - 1.0) + (a + 1.0) * c),
        (a + 1.0) + (a - 1.0) * c - s,
    )
}

pub(crate) fn high_shelf(freq: f64, gain_db: f64, q: f64, sr: f64) -> Biquad {
    let a = 10f64.powf(gain_db / 40.0);
    let w = w0(freq, sr);
    let (c, alpha) = (w.cos(), w.sin() / (2.0 * q.max(0.01)));
    let s = 2.0 * a.sqrt() * alpha;
    norm(
        a * ((a + 1.0) + (a - 1.0) * c + s),
        -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
        a * ((a + 1.0) + (a - 1.0) * c - s),
        (a + 1.0) - (a - 1.0) * c + s,
        2.0 * ((a - 1.0) - (a + 1.0) * c),
        (a + 1.0) - (a - 1.0) * c - s,
    )
}

pub(crate) fn high_pass2(freq: f64, q: f64, sr: f64) -> Biquad {
    let w = w0(freq, sr);
    let (c, alpha) = (w.cos(), w.sin() / (2.0 * q.max(0.01)));
    norm((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
}

pub(crate) fn low_pass2(freq: f64, q: f64, sr: f64) -> Biquad {
    let w = w0(freq, sr);
    let (c, alpha) = (w.cos(), w.sin() / (2.0 * q.max(0.01)));
    norm((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
}

pub(crate) fn high_pass1(freq: f64, sr: f64) -> Biquad {
    let k = (PI * freq.clamp(5.0, sr * 0.49) / sr).tan();
    let b0 = 1.0 / (1.0 + k);
    Biquad { b0, b1: -b0, b2: 0.0, a1: (k - 1.0) / (k + 1.0), a2: 0.0 }
}

pub(crate) fn low_pass1(freq: f64, sr: f64) -> Biquad {
    let k = (PI * freq.clamp(5.0, sr * 0.49) / sr).tan();
    let b0 = k / (1.0 + k);
    Biquad { b0, b1: b0, b2: 0.0, a1: (k - 1.0) / (k + 1.0), a2: 0.0 }
}

/// Band-pass (0 dB at the center) or band-reject with a bandwidth in octaves between the
/// -3 dB points.
pub(crate) fn band(freq: f64, bw_oct: f64, reject: bool, sr: f64) -> Biquad {
    let w = w0(freq, sr);
    let alpha = w.sin() * ((2f64.ln() / 2.0) * bw_oct.max(0.01) * w / w.sin()).sinh();
    let c = w.cos();
    if reject {
        norm(1.0, -2.0 * c, 1.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
    } else {
        norm(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
    }
}

pub(crate) fn response(b: &Biquad, freq: f64, sr: f64) -> f64 {
    // |H(e^jw)| from the real and imaginary parts of numerator and denominator
    let w = 2.0 * PI * freq / sr;
    let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
    let (nr, ni) = (b.b0 + b.b1 * c1 + b.b2 * c2, -(b.b1 * s1 + b.b2 * s2));
    let (dr, di) = (1.0 + b.a1 * c1 + b.a2 * c2, -(b.a1 * s1 + b.a2 * s2));
    ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-300)).sqrt()
}

// --- The channel equalizer ------------------------------------------------------------------

/// The filter types the bands offer. Which ones a band has is given by [`BandKind::allowed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandKind {
    Bell,
    LowShelf,
    LowResShelf,
    HighPass,
    HighShelf,
    HighResShelf,
    LowPass,
}

impl BandKind {
    /// The types of band `index` (0..4): the low bands have low shelves (and band 1 the
    /// high-pass), the high bands high shelves (and band 4 the low-pass).
    pub fn allowed(index: usize) -> &'static [BandKind] {
        use BandKind::*;
        match index {
            0 => &[Bell, LowShelf, LowResShelf, HighPass],
            1 => &[Bell, LowShelf, LowResShelf],
            2 => &[Bell, HighShelf, HighResShelf],
            _ => &[Bell, HighShelf, HighResShelf, LowPass],
        }
    }

    pub fn has_gain(self) -> bool {
        !matches!(self, BandKind::HighPass | BandKind::LowPass)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandSettings {
    pub on: bool,
    pub kind: BandKind,
    /// 16 Hz .. 21.4 kHz.
    pub freq: f64,
    /// +/- 18 dB.
    pub gain_db: f64,
    pub q: f64,
}

/// Up to two sections per band (the cuts are first order plus second order).
#[derive(Debug, Clone, Copy)]
pub struct BandFilter {
    sections: [Biquad; 2],
    len: usize,
}

impl BandFilter {
    pub fn design(s: &BandSettings, sr: f64) -> Self {
        let mut f = Self { sections: [Biquad::IDENTITY; 2], len: 0 };
        if !s.on {
            return f;
        }
        let q = s.q.clamp(0.1, 20.0);
        let g = s.gain_db.clamp(-18.0, 18.0);
        let mut push = |b: Biquad| {
            f.sections[f.len] = b;
            f.len += 1;
        };
        match s.kind {
            BandKind::Bell => {
                if g.abs() > 1e-4 {
                    // Cuts narrow toward twice the Q by -6 dB, so a cut is sharp and a boost broad
                    let q = if g < 0.0 { q * 2f64.powf((-g / 6.0).min(1.0)) } else { q };
                    push(peaking(s.freq, g, q, sr));
                }
            }
            // Analog shelves: Q sets the slope, with a gentle dip or bump outside the shelf
            BandKind::LowShelf if g.abs() > 1e-4 => push(low_shelf(s.freq, g, q * 0.85, sr)),
            BandKind::HighShelf if g.abs() > 1e-4 => push(high_shelf(s.freq, g, q * 0.85, sr)),
            // Resonant shelves: the same, pushed into clear overshoot on both sides
            BandKind::LowResShelf if g.abs() > 1e-4 => push(low_shelf(s.freq, g, 1.0 + 1.6 * q, sr)),
            BandKind::HighResShelf if g.abs() > 1e-4 => push(high_shelf(s.freq, g, 1.0 + 1.6 * q, sr)),
            // Third order: Butterworth (18 dB/oct, -3 dB at the frequency) at Q 1; lower Q
            // softens the knee toward about 10 dB/oct over the first octave
            BandKind::HighPass => {
                push(high_pass1(s.freq, sr));
                push(high_pass2(s.freq, q, sr));
            }
            BandKind::LowPass => {
                push(low_pass1(s.freq, sr));
                push(low_pass2(s.freq, q, sr));
            }
            _ => {}
        }
        f
    }

    /// Magnitude at `freq`.
    pub fn magnitude(&self, freq: f64, sr: f64) -> f64 {
        self.sections[..self.len].iter().map(|b| response(b, freq, sr)).product()
    }
}

/// The four-band equalizer for one channel.
#[derive(Debug, Clone, Default)]
pub struct ChannelEq {
    filters: [Option<BandFilter>; 4],
    states: [[BiquadState; 2]; 4],
}

impl ChannelEq {
    pub fn set(&mut self, filters: &[BandFilter; 4]) {
        for (k, f) in filters.iter().enumerate() {
            self.filters[k] = Some(*f);
        }
    }

    pub fn reset(&mut self) {
        self.states = Default::default();
    }

    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        let mut y = x;
        for (f, st) in self.filters.iter().zip(self.states.iter_mut()) {
            if let Some(f) = f {
                for (b, s) in f.sections[..f.len].iter().zip(st.iter_mut()) {
                    y = s.process(b, y);
                }
            }
        }
        y
    }
}

// --- Side-chain filters ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScKind {
    HighPass,
    LowPass,
    BandPass,
    BandReject,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScSettings {
    pub on: bool,
    pub kind: ScKind,
    pub freq: f64,
    /// Band-pass and band-reject width in octaves (0.1 .. 8).
    pub bw: f64,
}

/// A side-chain filter (mono).
#[derive(Debug, Clone, Default)]
pub struct ScFilter {
    coefs: Option<Biquad>,
    state: BiquadState,
    designed: Option<(ScKind, f64, f64, f64)>,
}

impl ScFilter {
    pub fn design(s: &ScSettings, sr: f64) -> Option<Biquad> {
        if !s.on {
            return None;
        }
        Some(match s.kind {
            ScKind::HighPass => high_pass2(s.freq, std::f64::consts::FRAC_1_SQRT_2, sr),
            ScKind::LowPass => low_pass2(s.freq, std::f64::consts::FRAC_1_SQRT_2, sr),
            ScKind::BandPass => band(s.freq, s.bw, false, sr),
            ScKind::BandReject => band(s.freq, s.bw, true, sr),
        })
    }

    /// Updates the coefficients when the settings changed.
    pub fn set(&mut self, s: &ScSettings, sr: f64) {
        let key = (s.kind, s.freq, s.bw, if s.on { 1.0 } else { 0.0 });
        if self.designed != Some(key) {
            self.designed = Some(key);
            self.coefs = Self::design(s, sr);
        }
    }

    pub fn reset(&mut self) {
        self.state.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        match &self.coefs {
            Some(b) => self.state.process(b, x),
            None => x,
        }
    }

    /// Magnitude of a design at `freq` (1 when the filter is off).
    pub fn magnitude(s: &ScSettings, freq: f64, sr: f64) -> f64 {
        Self::design(s, sr).map_or(1.0, |b| response(&b, freq, sr))
    }
}

// --- The compressor -------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompSettings {
    /// dBFS.
    pub threshold: f32,
    /// 0.5 .. 50 (below 1: upward expansion above the threshold). Ignored in Vox mode.
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// Automatic release.
    pub arc: bool,
    /// The ratio follows the threshold.
    pub vox: bool,
}

impl Default for CompSettings {
    fn default() -> Self {
        Self { threshold: 0.0, ratio: 1.0, attack_ms: 16.0, release_ms: 160.0, arc: true, vox: false }
    }
}

/// The width of the vocal curve's soft knee (dB), centered on the threshold.
pub const VOX_KNEE_DB: f32 = 18.0;

/// How far into the knee (dB) a signal `over` dB above the threshold is: 0 at the knee's
/// start, 9 dB below the threshold.
fn vox_knee_pos(over: f32) -> f32 {
    over + VOX_KNEE_DB / 2.0
}

/// The vocal curve's gain reduction (dB) for a signal `over` dB above the threshold (negative
/// below it). An 18 dB soft knee centered on the threshold whose ratio runs from 1:1 to
/// infinity: the slope (1 - 1/ratio) grows evenly through the knee, which makes it the classic
/// quadratic knee with an infinite final ratio.
///
/// - from 9 dB below the threshold it starts at 1:1 (1.01:1 a fifth of a dB in), 1.2:1 at
///   6 dB below and 1.5:1 at 3 dB below;
/// - at the threshold it is 2:1, 3 dB over 3:1, 6 dB over 6:1;
/// - from 9 dB over it is infinity:1: everything louder comes out at the threshold, a hard
///   ceiling. The control decides how far a vocal reaches into this one fixed shape.
pub fn vox_curve(over: f32) -> f32 {
    let k = vox_knee_pos(over);
    if k <= 0.0 {
        0.0
    } else if k <= VOX_KNEE_DB {
        k * k / (2.0 * VOX_KNEE_DB)
    } else {
        // Half the knee's width, then one dB of reduction per dB past it
        VOX_KNEE_DB / 2.0 + (k - VOX_KNEE_DB)
    }
}

/// The vocal curve's local ratio `over` dB above the threshold (infinite from 9 dB over).
pub fn vox_local_ratio(over: f32) -> f32 {
    let s = (vox_knee_pos(over) / VOX_KNEE_DB).clamp(0.0, 1.0);
    if s >= 1.0 { f32::INFINITY } else { 1.0 / (1.0 - s) }
}

/// Static gain change (dB, positive = reduction) `over` dB above the threshold, with a soft
/// knee. Negative results (ratios under 1) are boosts.
fn curve(over: f32, ratio: f32, knee: f32) -> f32 {
    let slope = 1.0 - 1.0 / ratio.max(0.05);
    if over <= -knee / 2.0 {
        0.0
    } else if over >= knee / 2.0 {
        over * slope
    } else {
        slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
    }
}

/// A smooth program compressor. Feed it the side-chain sample; it returns the gain change in
/// dB (positive = reduction).
#[derive(Debug, Clone)]
pub struct Compressor {
    sr: f32,
    pub settings: CompSettings,
    /// Mean square of the detector input.
    ms: f32,
    /// Current reduction (dB) and its slow average (for automatic release).
    gr: f32,
    sustained: f32,
}

/// The RMS detector's averaging time: about the ear's own loudness integration, long enough to
/// ride over the cycles of low notes (so the gain doesn't ripple with them), short enough to
/// follow syllables.
const ENERGY_MS: f32 = 45.0;
const KNEE_DB: f32 = 6.0;
/// The most an expansion ratio may raise the level.
const MAX_BOOST_DB: f32 = 12.0;

impl Compressor {
    pub fn new(sample_rate: f32) -> Self {
        Self { sr: sample_rate, settings: CompSettings::default(), ms: 0.0, gr: 0.0, sustained: 0.0 }
    }

    pub fn reset(&mut self) {
        self.ms = 0.0;
        self.gr = 0.0;
        self.sustained = 0.0;
    }

    /// The detector's level (dBFS of the energy).
    pub fn energy_db(&self) -> f32 {
        10.0 * (self.ms + 1e-20).log10() + 3.01
    }

    #[inline]
    pub fn process(&mut self, sc: f32) -> f32 {
        let s = self.settings;
        self.ms += (sc * sc - self.ms) * coef(ENERGY_MS, self.sr);
        // +3 dB: a sine's energy reads at its peak level
        let level = self.energy_db();
        let target = if s.vox { vox_curve(level - s.threshold) } else { curve(level - s.threshold, s.ratio, KNEE_DB) }.clamp(-MAX_BOOST_DB, 80.0);
        // In dB, the attack follows rises in reduction (and falls in boost)
        let attacking = if target >= 0.0 { target > self.gr } else { target < self.gr };
        let ms = if attacking {
            s.attack_ms
        } else if s.arc {
            // Quick recovery after short peaks, slow when the level itself sits over the
            // threshold, where quick release would pump and distort
            if self.gr > self.sustained + 1.5 { 40.0 } else { 180.0 + 45.0 * self.sustained.clamp(0.0, 16.0) }
        } else {
            s.release_ms
        };
        self.gr += (target - self.gr) * coef(ms.max(0.02), self.sr);
        // The sustained level builds slowly, so short peaks don't count as sustained
        let c = if self.gr > self.sustained { coef(600.0, self.sr) } else { coef(1200.0, self.sr) };
        self.sustained += (self.gr - self.sustained) * c;
        self.gr
    }
}

// --- The gate/expander ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpanderSettings {
    /// dBFS; at or below [`MINUS_INF_DB`] the section passes everything.
    pub threshold: f32,
    /// The most reduction (as a level, dB): at or below [`MINUS_INF_DB`] it closes completely.
    pub floor: f32,
    pub release_ms: f32,
    /// Gate (hysteresis, closes to the floor) instead of the soft 1:2 expander.
    pub gate: bool,
}

impl Default for ExpanderSettings {
    fn default() -> Self {
        Self { threshold: MINUS_INF_DB, floor: MINUS_INF_DB, release_ms: 250.0, gate: false }
    }
}

/// How much below its threshold the gate closes again (dB).
const HYSTERESIS_DB: f32 = 4.0;
/// Opening time.
const OPEN_MS: f32 = 0.5;
/// The deepest the section goes when the floor is minus infinity.
const FULL_CLOSE_DB: f32 = 100.0;

#[derive(Debug, Clone)]
pub struct Expander {
    sr: f32,
    pub settings: ExpanderSettings,
    env: f32,
    gain: f32,
    open: bool,
}

impl Expander {
    pub fn new(sample_rate: f32) -> Self {
        Self { sr: sample_rate, settings: ExpanderSettings::default(), env: 0.0, gain: 1.0, open: true }
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.gain = 1.0;
        self.open = true;
    }

    /// The detector level (dBFS): a fast peak envelope.
    pub fn level_db(&self) -> f32 {
        20.0 * (self.env + 1e-10).log10()
    }

    /// Feed the side-chain sample; returns the gain (linear, 0..1) to apply.
    #[inline]
    pub fn process(&mut self, sc: f32) -> f32 {
        let s = self.settings;
        let a = sc.abs();
        self.env = if a > self.env { a } else { self.env + (a - self.env) * coef(12.0, self.sr) };
        if s.threshold <= MINUS_INF_DB {
            self.gain += (1.0 - self.gain) * coef(OPEN_MS, self.sr);
            return self.gain;
        }
        let depth = if s.floor <= MINUS_INF_DB { FULL_CLOSE_DB } else { -s.floor.min(0.0) };
        let level = self.level_db();
        let reduction = if s.gate {
            if level > s.threshold {
                self.open = true;
            } else if level < s.threshold - HYSTERESIS_DB {
                self.open = false;
            }
            if self.open { 0.0 } else { depth }
        } else {
            // 1:2 downward expansion with a 10 dB soft knee
            curve(s.threshold - level, 2.0, 10.0).min(depth)
        };
        let target = db_to_gain(-reduction);
        let ms = if target > self.gain { OPEN_MS } else { s.release_ms };
        self.gain += (target - self.gain) * coef(ms, self.sr);
        self.gain
    }
}

// --- The vocal processor --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoxSettings {
    /// Gate threshold, dBFS (minus infinity .. 0).
    pub gate: f32,
    /// Compression, 0 .. -36 dB.
    pub comp: f32,
    /// Output ceiling, 0 .. -36 dB.
    pub gain: f32,
}

impl Default for VoxSettings {
    fn default() -> Self {
        Self { gate: MINUS_INF_DB, comp: 0.0, gain: 0.0 }
    }
}

/// The automatic makeup of the vocal compressor (dB) for a compression setting, the average of
/// two measures: 83 % of how far the control is down (the loudness lift a listener expects),
/// and what the curve takes from a full-scale signal less 1 dB of headroom. Lowering the
/// control raises the level; the limiter holds the peaks.
pub fn vox_makeup(comp: f32) -> f32 {
    let t = comp.min(0.0);
    let proportional = 0.83 * -t;
    let matched = (vox_curve(-t) - 1.0).max(0.0);
    0.5 * (proportional + matched)
}

/// Meter values from one sample of [`Vox::process`].
#[derive(Debug, Clone, Copy, Default)]
pub struct VoxMeters {
    /// The input energy (dBFS), the gate's reference.
    pub energy_db: f32,
    /// Gate plus compressor reduction (dB, positive).
    pub reduction_db: f32,
}

/// Gate, vocal compressor and output limiter.
pub struct Vox {
    gate: Expander,
    comp: Compressor,
    limiter: Limiter,
    pub settings: VoxSettings,
}

impl Vox {
    pub fn new(sample_rate: f32) -> Self {
        let mut comp = Compressor::new(sample_rate);
        comp.settings = CompSettings { attack_ms: 3.0, arc: true, vox: true, ..CompSettings::default() };
        let mut gate = Expander::new(sample_rate);
        gate.settings = ExpanderSettings { floor: -60.0, release_ms: 120.0, ..ExpanderSettings::default() };
        Self { gate, comp, limiter: Limiter::new(sample_rate), settings: VoxSettings::default() }
    }

    pub fn latency(&self) -> usize {
        self.limiter.latency()
    }

    pub fn reset(&mut self) {
        self.gate.reset();
        self.comp.reset();
        self.limiter.reset();
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> ([f32; 2], VoxMeters) {
        let s = self.settings;
        let mono = 0.5 * (x[0] + x[1]);
        self.gate.settings.threshold = s.gate;
        let g = self.gate.process(mono);
        // Compression follows the gate
        self.comp.settings.threshold = s.comp;
        let gr = self.comp.process(mono * g);
        let gain = g * db_to_gain(vox_makeup(s.comp) - gr);
        self.limiter.settings = LimiterSettings { threshold: 0.0, ceiling: s.gain, release_ms: 50.0, auto_release: true };
        let (y, _) = self.limiter.process([x[0] * gain, x[1] * gain]);
        let gate_db = -crate::gain_to_db(g.max(1e-6));
        (y, VoxMeters { energy_db: self.gate.level_db(), reduction_db: gr.max(0.0) + gate_db })
    }
}

// --- The program compressor -----------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgramSettings {
    /// dBFS (0 .. -60).
    pub threshold: f32,
    /// 0.5 .. 50 (below 1: upward expansion above the threshold).
    pub ratio: f32,
    /// 0.5 .. 5000 ms.
    pub attack_ms: f32,
    /// Fixed release, or the scale automatic release works around.
    pub release_ms: f32,
    /// Makeup gain of the compressed signal, +/- 30 dB.
    pub gain_db: f32,
    /// Compressed signal in the output, 0 .. 1 (parallel compression below 1).
    pub mix: f32,
    /// Output trim after the mix, +/- 18 dB (before the output limiter).
    pub trim_db: f32,
    /// Automatic release.
    pub arc: bool,
    /// Opto behavior (release slows toward 0 dB of reduction) instead of Electro (speeds up).
    pub opto: bool,
    /// Warm character: low harmonics that grow with the reduction.
    pub warm: bool,
}

impl Default for ProgramSettings {
    fn default() -> Self {
        Self { threshold: 0.0, ratio: 2.0, attack_ms: 16.0, release_ms: 160.0, gain_db: 0.0, mix: 1.0, trim_db: 0.0, arc: true, opto: false, warm: true }
    }
}

/// Meter values from one frame of [`ProgramCompressor::process`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ProgramMeters {
    /// The compressor's gain change (dB): negative when compressing, positive when expanding.
    pub gain_db: f32,
    /// The output limiter's reduction (dB, positive).
    pub limiter_db: f32,
}

/// Where the behaviors turn around: below this much reduction Electro speeds the release up
/// and Opto slows it down; above it, the other way around.
const BEHAVIOR_TURN_DB: f32 = 3.0;
/// The most an expansion ratio may raise the level.
const PROGRAM_MAX_BOOST_DB: f32 = 24.0;
/// Warm: the low band that is saturated, and how much of its harmonics are added at full
/// reduction (12 dB and more).
const WARM_HZ: f32 = 180.0;
const WARM_MAX: f32 = 0.35;

/// How much a behavior scales the release at `gr` dB of reduction (or boost). Electro: from a
/// fifth of the release at 0 dB to the set release at 3 dB, then slower like a leveler (up to
/// three times). Opto: the inverse, three times slower at 0 dB, the set release at 3 dB, then
/// quicker (down to about a third).
pub fn behavior_scale(gr: f32, opto: bool) -> f32 {
    let g = gr.abs();
    let t = (g / BEHAVIOR_TURN_DB).min(1.0);
    let over = (g - BEHAVIOR_TURN_DB).max(0.0);
    if opto {
        if g <= BEHAVIOR_TURN_DB { 1.0 + 2.0 * (1.0 - t) } else { (1.0 / (1.0 + 0.2 * over)).max(0.35) }
    } else if g <= BEHAVIOR_TURN_DB {
        0.2 + 0.8 * t
    } else {
        (1.0 + 0.2 * over).min(3.0)
    }
}

/// The Warm character for one channel: a low band saturated gently (second and third
/// harmonics), the harmonics added in proportion to the reduction.
#[derive(Debug, Clone, Default)]
struct Warmth {
    lp: f32,
    /// DC blocker (the second harmonic's offset).
    x1: f32,
    y1: f32,
}

impl Warmth {
    #[inline]
    fn process(&mut self, x: f32, amount: f32, lp_coef: f32, dc_coef: f32) -> f32 {
        self.lp += (x - self.lp) * lp_coef;
        let l = self.lp;
        let h = 0.7 * l * l - 0.3 * l * l * l;
        let y = h - self.x1 + dc_coef * self.y1;
        self.x1 = h;
        self.y1 = y;
        x + amount * y
    }
}

/// A classic program compressor and expander in the same two stages as [`Vox`]: the RMS
/// detector (45 ms) and the vocal curve's 18 dB soft knee centered on the threshold, whose
/// ratio grows evenly through the knee, here to the set ratio instead of infinity (at 50:1 it
/// is practically the vocal curve; below 1:1 the same knee bends into expansion). Fixed or
/// automatic release shaped by the Electro or Opto behavior, the Warm character, then makeup
/// gain, the mix with the dry signal and the output trim into a look-ahead limiter at 0 dBFS.
pub struct ProgramCompressor {
    sr: f32,
    pub settings: ProgramSettings,
    ms: f32,
    gr: f32,
    sustained: f32,
    warmth: [Warmth; 2],
    limiter: Limiter,
}

impl ProgramCompressor {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            settings: ProgramSettings::default(),
            ms: 0.0,
            gr: 0.0,
            sustained: 0.0,
            warmth: Default::default(),
            limiter: Limiter::new(sample_rate),
        }
    }

    pub fn latency(&self) -> usize {
        self.limiter.latency()
    }

    pub fn reset(&mut self) {
        self.ms = 0.0;
        self.gr = 0.0;
        self.sustained = 0.0;
        self.warmth = Default::default();
        self.limiter.reset();
    }

    /// The detector level (dBFS of the energy; a sine reads at its peak level).
    pub fn level_db(&self) -> f32 {
        10.0 * (self.ms + 1e-20).log10() + 3.01
    }

    /// The release time (ms) for the current state.
    fn release_ms(&self) -> f32 {
        let s = self.settings;
        let mag = self.gr.abs();
        let mut ms = s.release_ms;
        if s.arc {
            // Quick recovery from peaks above the sustained reduction, slower as the sustained
            // reduction itself grows
            ms *= if mag > self.sustained + 1.5 { 0.25 } else { 1.0 + 0.08 * self.sustained.min(16.0) };
        }
        (ms * behavior_scale(mag, s.opto)).max(1.0)
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> ([f32; 2], ProgramMeters) {
        let s = self.settings;
        let sr = self.sr;
        self.ms += (0.5 * (x[0] * x[0] + x[1] * x[1]) - self.ms) * coef(ENERGY_MS, sr);
        let target = curve(self.level_db() - s.threshold, s.ratio, VOX_KNEE_DB).clamp(-PROGRAM_MAX_BOOST_DB, 80.0);
        let attacking = if target >= 0.0 { target > self.gr } else { target < self.gr };
        let ms = if attacking { s.attack_ms.max(0.02) } else { self.release_ms() };
        self.gr += (target - self.gr) * coef(ms, sr);
        let mag = self.gr.abs();
        let c = if mag > self.sustained { coef(600.0, sr) } else { coef(1200.0, sr) };
        self.sustained += (mag - self.sustained) * c;

        let g = db_to_gain(-self.gr);
        let mut y = [x[0] * g, x[1] * g];
        if s.warm {
            let amount = WARM_MAX * (self.gr / 12.0).clamp(0.0, 1.0);
            let lp = coef(1000.0 / (std::f32::consts::TAU * WARM_HZ), sr);
            let dc = 1.0 - std::f32::consts::TAU * 10.0 / sr;
            for (c, w) in self.warmth.iter_mut().enumerate() {
                y[c] = w.process(y[c], amount, lp, dc);
            }
        }
        // Makeup on the compressed signal, the mix with the dry one, the trim, the limiter
        let (wet, dry) = (db_to_gain(s.gain_db) * s.mix.clamp(0.0, 1.0), 1.0 - s.mix.clamp(0.0, 1.0));
        let trim = db_to_gain(s.trim_db);
        let mixed = [(y[0] * wet + x[0] * dry) * trim, (y[1] * wet + x[1] * dry) * trim];
        self.limiter.settings = LimiterSettings { threshold: 0.0, ceiling: 0.0, release_ms: 50.0, auto_release: true };
        let (out, lim) = self.limiter.process(mixed);
        (out, ProgramMeters { gain_db: -self.gr, limiter_db: lim })
    }
}

// --- Stereo image ---------------------------------------------------------------------------

/// Rotates a stereo image by `degrees` (-45 .. 45; positive moves it right) while keeping its
/// width: the channels are a vector that is turned, not a balance control.
#[inline]
pub fn rotate(x: [f64; 2], degrees: f64) -> [f64; 2] {
    let t = (-degrees).to_radians();
    let (s, c) = t.sin_cos();
    [x[0] * c + x[1] * s, -x[0] * s + x[1] * c]
}

/// Constant-power pan of a mono signal (-45 .. 45 degrees, 0 = center at -3 dB per side).
#[inline]
pub fn pan(x: f64, degrees: f64) -> [f64; 2] {
    let t = (degrees.clamp(-45.0, 45.0) + 45.0).to_radians();
    [x * t.cos(), x * t.sin()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    fn mag_db(s: &BandSettings, f: f64) -> f64 {
        20.0 * BandFilter::design(s, SR).magnitude(f, SR).log10()
    }

    #[test]
    fn bells_are_asymmetric() {
        let boost = BandSettings { on: true, kind: BandKind::Bell, freq: 1000.0, gain_db: 12.0, q: 1.0 };
        let cut = BandSettings { gain_db: -12.0, ..boost };
        assert!((mag_db(&boost, 1000.0) - 12.0).abs() < 0.05);
        assert!((mag_db(&cut, 1000.0) + 12.0).abs() < 0.05);
        // An octave away, the cut has recovered much further than the boost
        assert!(mag_db(&boost, 2000.0) > -mag_db(&cut, 2000.0) + 1.5, "{} {}", mag_db(&boost, 2000.0), mag_db(&cut, 2000.0));
    }

    #[test]
    fn cuts_are_third_order() {
        let hp = BandSettings { on: true, kind: BandKind::HighPass, freq: 100.0, gain_db: 0.0, q: 1.0 };
        assert!((mag_db(&hp, 100.0) + 3.01).abs() < 0.1, "{}", mag_db(&hp, 100.0));
        // 18 dB/oct well below the corner
        let slope = mag_db(&hp, 20.0) - mag_db(&hp, 10.0);
        assert!((slope - 18.0).abs() < 0.5, "{slope}");
        assert!(mag_db(&hp, 5000.0).abs() < 0.05);
        // Lower Q: a softer knee (less cut half an octave below)
        let soft = BandSettings { q: 0.4, ..hp };
        assert!(mag_db(&soft, 70.0) > mag_db(&hp, 70.0) - 0.1 - 10.0);
        let lp = BandSettings { kind: BandKind::LowPass, freq: 8000.0, ..hp };
        assert!((mag_db(&lp, 8000.0) + 3.01).abs() < 0.15);
        assert!(mag_db(&lp, 100.0).abs() < 0.05);
    }

    #[test]
    fn shelves_reach_gain_and_resonant_ones_overshoot() {
        let ls = BandSettings { on: true, kind: BandKind::LowShelf, freq: 200.0, gain_db: 6.0, q: 1.0 };
        assert!((mag_db(&ls, 20.0) - 6.0).abs() < 0.2);
        assert!(mag_db(&ls, 10_000.0).abs() < 0.2);
        let res = BandSettings { kind: BandKind::LowResShelf, ..ls };
        assert!((mag_db(&res, 20.0) - 6.0).abs() < 0.3);
        // The dip just above the shelf
        let dip = (300..2000).step_by(20).map(|f| mag_db(&res, f as f64)).fold(f64::MAX, f64::min);
        assert!(dip < -1.0, "{dip}");
        let hs = BandSettings { kind: BandKind::HighShelf, freq: 5000.0, gain_db: -6.0, ..ls };
        assert!((mag_db(&hs, 20_000.0) + 6.0).abs() < 0.6, "{}", mag_db(&hs, 20_000.0));
    }

    #[test]
    fn side_chain_filters() {
        let bp = ScSettings { on: true, kind: ScKind::BandPass, freq: 1000.0, bw: 1.0 };
        let db = |s: &ScSettings, f: f64| 20.0 * ScFilter::magnitude(s, f, SR).log10();
        assert!(db(&bp, 1000.0).abs() < 0.05);
        // -3 dB half an octave either side
        assert!((db(&bp, 1000.0 * 2f64.sqrt()) + 3.0).abs() < 0.3, "{}", db(&bp, 1414.0));
        let br = ScSettings { kind: ScKind::BandReject, ..bp };
        assert!(db(&br, 1000.0) < -40.0);
        let hp = ScSettings { kind: ScKind::HighPass, ..bp };
        assert!(db(&hp, 100.0) < -35.0);
    }

    /// Steady reduction for a sine of `level` dBFS.
    fn steady_gr(settings: CompSettings, level: f32) -> f32 {
        let mut c = Compressor::new(48_000.0);
        c.settings = settings;
        let a = db_to_gain(level);
        let mut gr = 0.0;
        for i in 0..48_000 * 2 {
            gr = c.process(a * (i as f32 * 0.07).sin());
        }
        gr
    }

    #[test]
    fn compressor_follows_its_curve() {
        let s = CompSettings { threshold: -20.0, ratio: 4.0, arc: false, ..CompSettings::default() };
        // 10 dB over at 4:1: 7.5 dB of reduction (within ripple)
        let gr = steady_gr(s, -10.0);
        assert!((gr - 7.5).abs() < 0.6, "{gr}");
        assert!(steady_gr(s, -40.0).abs() < 0.05);
        // Under 1:1 the level above the threshold goes up
        let up = steady_gr(CompSettings { ratio: 0.5, ..s }, -15.0);
        assert!(up < -3.0, "{up}");
        // Vox mode: deeper thresholds compress harder
        let v1 = steady_gr(CompSettings { vox: true, threshold: -10.0, ..s }, -6.0);
        let v2 = steady_gr(CompSettings { vox: true, threshold: -30.0, ..s }, -6.0);
        assert!(v2 > v1 * 2.0, "{v1} {v2}");
    }

    #[test]
    fn automatic_release_is_quick_after_a_peak() {
        // 50 ms of heavy compression, then 300 ms of silence (the RMS detector itself needs a
        // few of its 45 ms time constants to fall): automatic release has recovered most of it,
        // a slow fixed release hasn't
        let after = |arc: bool| {
            let mut c = Compressor::new(48_000.0);
            c.settings = CompSettings { threshold: -30.0, ratio: 8.0, attack_ms: 1.0, release_ms: 1000.0, arc, ..CompSettings::default() };
            let mut peak = 0.0f32;
            for i in 0..2400 {
                peak = peak.max(c.process(0.8 * (i as f32 * 0.1).sin()));
            }
            let mut gr = 0.0;
            for _ in 0..14_400 {
                gr = c.process(0.0);
            }
            (peak, gr)
        };
        let (peak, auto) = after(true);
        let (_, fixed) = after(false);
        assert!(auto < peak * 0.3 && auto < fixed * 0.4, "{peak} {auto} {fixed}");
    }

    #[test]
    fn gate_closes_to_its_floor_and_opens() {
        let mut g = Expander::new(48_000.0);
        g.settings = ExpanderSettings { threshold: -30.0, floor: -20.0, release_ms: 50.0, gate: true };
        let mut gain = 1.0;
        for i in 0..48_000 {
            gain = g.process(0.001 * (i as f32 * 0.1).sin());
        }
        assert!((crate::gain_to_db(gain) + 20.0).abs() < 0.2, "{gain}");
        for i in 0..480 {
            gain = g.process(0.5 * (i as f32 * 0.1).sin());
        }
        assert!(gain > 0.99, "{gain}");
        // Off below minus infinity
        g.settings.threshold = MINUS_INF_DB;
        for _ in 0..4800 {
            gain = g.process(0.0);
        }
        assert!(gain > 0.999);
    }

    #[test]
    fn vox_never_exceeds_its_ceiling_and_lowering_comp_raises_quiet_parts() {
        for (comp, gain) in [(0.0, 0.0), (-12.0, -3.0), (-30.0, -6.0)] {
            let mut v = Vox::new(48_000.0);
            v.settings = VoxSettings { gate: MINUS_INF_DB, comp, gain };
            let ceiling = db_to_gain(gain) * 1.0001;
            for i in 0..48_000 {
                let t = i as f32 / 48_000.0;
                let env = if (t * 3.0).fract() < 0.1 { 1.4 } else { 0.1 };
                let (y, _) = v.process([env * (t * 1400.0).sin(); 2]);
                assert!(y[0].abs() <= ceiling, "{comp} {gain}: {}", y[0]);
            }
        }
        assert!(vox_makeup(-24.0) > vox_makeup(-6.0) + 8.0);
    }

    #[test]
    fn vox_ratio_starts_at_one_and_tightens() {
        // Nothing until 9 dB below the threshold, then practically 1:1
        assert_eq!(vox_curve(-9.5), 0.0);
        assert!(vox_local_ratio(-8.8) < 1.012, "{}", vox_local_ratio(-8.8));
        // Through the knee: 1.5:1 3 dB below, 2:1 at the threshold, 3:1 3 dB over
        assert!((vox_local_ratio(-3.0) - 1.5).abs() < 1e-4);
        assert!((vox_local_ratio(0.0) - 2.0).abs() < 1e-4);
        assert!((vox_local_ratio(3.0) - 3.0).abs() < 1e-4);
        // From 9 dB over: a brick wall
        assert!(vox_local_ratio(9.0).is_infinite() && vox_local_ratio(20.0).is_infinite());
        // Bends continuously
        let r: Vec<f32> = [-8.0, -5.0, -1.0, 2.0, 5.0, 8.0].iter().map(|&o| vox_local_ratio(o)).collect();
        assert!(r.windows(2).all(|w| w[1] > w[0]), "{r:?}");
        // Past the knee the output stays at the threshold: a hard ceiling
        for over in [9.0f32, 12.0, 30.0] {
            assert!((over - vox_curve(over)).abs() < 1e-4, "{over}");
        }
        // Continuous at both ends of the knee
        assert!(vox_curve(-8.999) < 1e-4 && (vox_curve(9.0) - vox_curve(8.999)).abs() < 0.01);
    }

    /// Steady compressor gain change (dB, negative = reduction) for a sine of `level` dBFS.
    fn program_gain(settings: ProgramSettings, level: f32) -> f32 {
        let mut c = ProgramCompressor::new(48_000.0);
        c.settings = settings;
        let a = db_to_gain(level);
        let mut g = 0.0;
        for i in 0..48_000 * 2 {
            let x = a * (i as f32 * 0.07).sin();
            g = c.process([x, x]).1.gain_db;
        }
        g
    }

    #[test]
    fn program_compressor_follows_its_knee_and_ratio() {
        let s = ProgramSettings { threshold: -30.0, ratio: 4.0, arc: false, warm: false, gain_db: -40.0, ..ProgramSettings::default() };
        // The vocal curve's knee: nothing until 9 dB below the threshold, 9 dB in at 4:1 it
        // has taken 0.75 * 81 / 36 dB, then the set ratio from 9 dB over
        assert!(program_gain(s, -40.0).abs() < 0.05);
        let at = program_gain(s, -30.0);
        assert!((at + 1.69).abs() < 0.4, "{at}");
        let over = program_gain(s, -20.0);
        assert!((over + 7.5).abs() < 0.6, "{over}");
        // Expansion ratios raise the level above the threshold
        let up = program_gain(ProgramSettings { ratio: 0.5, ..s }, -24.0);
        assert!(up > 4.0, "{up}");
    }

    #[test]
    fn program_behaviors_mirror_each_other() {
        // Electro speeds the release up toward 0 dB, Opto slows it down; both are the set
        // release at 3 dB, and turn the other way above it
        assert!(behavior_scale(0.0, false) < 0.3 && behavior_scale(0.0, true) > 2.5);
        for opto in [false, true] {
            assert!((behavior_scale(3.0, opto) - 1.0).abs() < 1e-5);
            assert!((behavior_scale(3.001, opto) - 1.0).abs() < 0.01);
        }
        assert!(behavior_scale(10.0, false) > 1.5 && behavior_scale(10.0, true) < 0.6);
    }

    #[test]
    fn program_curve_is_the_vocal_curve_with_a_set_ratio() {
        // The vocal curve is this knee with an infinite ratio; at 50:1 they nearly agree
        for over in [-12.0f32, -6.0, 0.0, 6.0, 12.0, 24.0] {
            assert!((curve(over, f32::INFINITY, VOX_KNEE_DB) - vox_curve(over)).abs() < 1e-4, "{over}");
            assert!((curve(over, 50.0, VOX_KNEE_DB) - vox_curve(over)).abs() <= 0.02 * vox_curve(over) + 1e-4, "{over}");
        }
    }

    #[test]
    fn program_output_never_passes_full_scale() {
        let mut c = ProgramCompressor::new(48_000.0);
        c.settings = ProgramSettings { threshold: -10.0, ratio: 2.0, gain_db: 18.0, ..ProgramSettings::default() };
        let mut limited = 0.0f32;
        for i in 0..48_000 {
            let x = 0.9 * (i as f32 * 0.05).sin();
            let (y, m) = c.process([x, -x]);
            assert!(y[0].abs() <= 1.0001 && y[1].abs() <= 1.0001, "{y:?}");
            limited = limited.max(m.limiter_db);
        }
        assert!(limited > 3.0, "{limited}");
    }

    #[test]
    fn rotation_keeps_energy_and_pan_is_constant_power() {
        let y = rotate([0.3, -0.7], 30.0);
        assert!(((y[0] * y[0] + y[1] * y[1]) - (0.09 + 0.49)).abs() < 1e-12);
        // A centered source moves right
        let c = rotate([1.0, 1.0], 45.0);
        assert!(c[0].abs() < 1e-12 && c[1] > 1.4);
        let p = pan(1.0, 0.0);
        assert!((p[0] - p[1]).abs() < 1e-12 && (p[0] * p[0] + p[1] * p[1] - 1.0).abs() < 1e-12);
    }
}
