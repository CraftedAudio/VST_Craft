//! The Vintage Series mastering transfer console: five modules in a chain, modeled on the
//! modular transfer desks of the early seventies.
//!
//! - **Input**: input gain, a tape playback equalizer (the difference between the two tape
//!   equalization standards at 7.5 and 15 ips), polarity per side, L/R transpose, balance and a
//!   90 degree phase shift of one side against the other.
//! - **Tone**: four bands, each with five fixed frequencies and five shapes (low shelf, blunt,
//!   medium and sharp bells, high shelf), with a band solo.
//! - **Limiter**: three gain curves on a fixed threshold (Original: a soft diode compressor
//!   with program-dependent recovery and grit; Modern: a clean RMS compressor that reaches
//!   down into the quiet parts; Limit: the diode stage's hard knee), six recovery times, a
//!   Ratio that scales the whole reduction curve, automatic and manual make-up, mix, and
//!   side-chain high-pass, bell and low-pass filters with a listen switch.
//! - **Filter**: stepped high-pass and low-pass, and a presence bell with eight frequencies.
//! - **Output**: a sum/difference spreader, output levels and the monitor modes.
//!
//! Tone, Limiter and Filter can run in any order. Every module except Output works in
//! Stereo, Duo (left and right separately; the Limiter detects each side on its own) or
//! Mid/Side, with its own settings for each side.
//!
//! In normal mode the chain runs at twice the sample rate below 88.2 kHz, and the side-chain
//! filters are linear phase (a zero-phase FIR run by a partitioned FFT convolver, with the
//! audio delayed to match). Live mode runs at the base rate with minimum-phase side-chain
//! filters and no latency.

use crate::florence::{band, high_pass2, high_shelf, low_pass2, low_shelf, peaking};
use crate::{coef, db_to_gain, gain_to_db, REFERENCE_DBFS};
use craft_dsp::dsp::DcBlocker;
use craft_dsp::filter::{Biquad, BiquadState};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};
use num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f64::consts::PI;
use std::sync::Arc;

// --- Common pieces --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StereoMode {
    #[default]
    Stereo,
    Duo,
    MidSide,
}

/// The reorderable modules: Tone, Limiter and Filter (indices 0, 1 and 2).
pub const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

/// The index into [`ORDERS`] of an order (0 for anything invalid).
pub fn order_index(order: [usize; 3]) -> usize {
    ORDERS.iter().position(|o| *o == order).unwrap_or(0)
}

#[inline]
fn to_ms(x: [f32; 2]) -> [f32; 2] {
    [0.5 * (x[0] + x[1]), 0.5 * (x[0] - x[1])]
}

#[inline]
fn from_ms(x: [f32; 2]) -> [f32; 2] {
    [x[0] + x[1], x[0] - x[1]]
}

/// A first-order analog section (b1 s + b0) / (a1 s + a0) through the bilinear transform.
fn analog1(b1: f64, b0: f64, a1: f64, a0: f64, sr: f64) -> Biquad {
    let k = 2.0 * sr;
    let d = a1 * k + a0;
    Biquad { b0: (b1 * k + b0) / d, b1: (b0 - b1 * k) / d, b2: 0.0, a1: (a0 - a1 * k) / d, a2: 0.0 }
}

/// Up to `N` biquads in series.
#[derive(Debug, Clone, Copy)]
struct Chain<const N: usize> {
    b: [Biquad; N],
    n: usize,
}

impl<const N: usize> Chain<N> {
    const NONE: Self = Self { b: [Biquad::IDENTITY; N], n: 0 };

    fn push(&mut self, b: Biquad) {
        if self.n < N {
            self.b[self.n] = b;
            self.n += 1;
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ChainState<const N: usize>([BiquadState; N]);

impl<const N: usize> Default for ChainState<N> {
    fn default() -> Self {
        Self([BiquadState::default(); N])
    }
}

impl<const N: usize> ChainState<N> {
    #[inline]
    fn run(&mut self, c: &Chain<N>, x: f32) -> f32 {
        let mut y = x as f64;
        for (b, s) in c.b[..c.n].iter().zip(self.0.iter_mut()) {
            y = s.process(b, y);
        }
        y as f32
    }
}

/// The Q of each section of an 8th order Butterworth filter (48 dB/oct).
const BUTTERWORTH8_Q: [f64; 4] = [0.509_795_6, 0.601_344_9, 0.899_976_2, 2.562_915_4];

// --- Input ----------------------------------------------------------------------------------

/// Tape playback equalization: the difference between the two standards when a tape made to
/// one is played on a machine set to the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TapeEq {
    /// NAB tape on an IEC machine, 7.5 ips: more bass, a little darker.
    NabIec75,
    /// NAB tape on an IEC machine, 15 ips: more bass, brighter.
    NabIec15,
    #[default]
    Flat,
    /// IEC tape on a NAB machine, 15 ips: less bass, darker.
    IecNab15,
    /// IEC tape on a NAB machine, 7.5 ips: less bass, a little brighter.
    IecNab75,
}

/// The low-frequency difference of the tape equalization: a shelf below 50 Hz.
const TAPE_LF_HZ: f64 = 50.0;
const TAPE_LF_DB: f64 = 4.0;

/// The two first-order sections of a tape equalization difference.
fn tape_filters(t: TapeEq, sr: f64) -> [Biquad; 2] {
    // Treble: the record pre-emphasis of one standard against the playback de-emphasis of the
    // other, (1 + s tau_rec) / (1 + s tau_play)
    let (rec, play, bass_up) = match t {
        TapeEq::Flat => return [Biquad::IDENTITY; 2],
        TapeEq::NabIec75 => (50e-6, 70e-6, true),
        TapeEq::NabIec15 => (50e-6, 35e-6, true),
        TapeEq::IecNab15 => (35e-6, 50e-6, false),
        TapeEq::IecNab75 => (70e-6, 50e-6, false),
    };
    let treble = analog1(rec, 1.0, play, 1.0, sr);
    let w1 = 2.0 * PI * TAPE_LF_HZ;
    let w2 = w1 / 10f64.powf(TAPE_LF_DB / 20.0);
    let bass = if bass_up { analog1(1.0, w1, 1.0, w2, sr) } else { analog1(1.0, w2, 1.0, w1, sr) };
    [treble, bass]
}

/// The 90 degree phase shift between the two sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PhaseShift {
    #[default]
    Stereo,
    /// The left side leads the right by 90 degrees.
    Left90,
    /// The right side leads the left by 90 degrees.
    Right90,
}

/// Two allpass chains whose outputs stay about 90 degrees apart over the audio band (the
/// classic polyphase design; each section works on z^-2).
const HILBERT: [[f64; 4]; 2] = [[0.692_387_8, 0.936_065_432_295_9, 0.988_229_522_686, 0.998_748_845_273_7], [0.402_192_116_242_6, 0.856_171_088_242, 0.972_290_954_565_1, 0.995_288_479_127_8]];

#[derive(Debug, Clone, Copy, Default)]
struct Allpass {
    /// Per section: x[n-1], x[n-2], y[n-1], y[n-2].
    s: [[f64; 4]; 4],
    /// One extra sample of delay (the first chain).
    z: f64,
}

impl Allpass {
    #[inline]
    fn run(&mut self, chain: usize, x: f32) -> f32 {
        let mut v = x as f64;
        for (k, a) in HILBERT[chain].iter().enumerate() {
            let s = &mut self.s[k];
            let c = a * a;
            let y = c * (v + s[3]) - s[1];
            s[1] = s[0];
            s[0] = v;
            s[3] = s[2];
            s[2] = y;
            v = y;
        }
        if chain == 0 {
            std::mem::replace(&mut self.z, v) as f32
        } else {
            v as f32
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputSide {
    /// -24 .. +24 dB.
    pub gain_db: f32,
    pub tape: TapeEq,
    /// Polarity flip.
    pub pole: bool,
}

impl Default for InputSide {
    fn default() -> Self {
        Self { gain_db: 0.0, tape: TapeEq::Flat, pole: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct InputSettings {
    pub on: bool,
    pub mode: StereoMode,
    pub sides: [InputSide; 2],
    /// Swap left and right.
    pub transpose: bool,
    /// -5 .. +5 dB: the right side up and the left down by half of it each.
    pub balance_db: f32,
    pub phase: PhaseShift,
}

struct Input {
    sr: f64,
    tapes: [TapeEq; 2],
    tape: [Chain<2>; 2],
    st: [ChainState<2>; 2],
    allpass: [Allpass; 2],
}

impl Input {
    fn new(sr: f64) -> Self {
        Self { sr, tapes: [TapeEq::Flat; 2], tape: [Chain::NONE; 2], st: Default::default(), allpass: Default::default() }
    }

    fn reset(&mut self) {
        self.st = Default::default();
        self.allpass = Default::default();
    }

    fn set(&mut self, s: &InputSettings) {
        for k in 0..2 {
            if s.sides[k].tape != self.tapes[k] {
                self.tapes[k] = s.sides[k].tape;
                let mut c = Chain::NONE;
                if s.sides[k].tape != TapeEq::Flat {
                    for b in tape_filters(s.sides[k].tape, self.sr) {
                        c.push(b);
                    }
                }
                self.tape[k] = c;
            }
        }
    }

    #[inline]
    fn process(&mut self, s: &InputSettings, mut v: [f32; 2]) -> [f32; 2] {
        if s.transpose {
            v.swap(0, 1);
        }
        let half = db_to_gain(0.5 * s.balance_db);
        v = [v[0] / half, v[1] * half];
        let ms = s.mode == StereoMode::MidSide;
        let mut w = if ms { to_ms(v) } else { v };
        for k in 0..2 {
            let side = &s.sides[k];
            let g = db_to_gain(side.gain_db) * if side.pole { -1.0 } else { 1.0 };
            w[k] = self.st[k].run(&self.tape[k], w[k] * g);
        }
        v = if ms { from_ms(w) } else { w };
        match s.phase {
            PhaseShift::Stereo => v,
            // The second chain leads the first (with its extra sample) by 90 degrees
            PhaseShift::Left90 => [self.allpass[0].run(1, v[0]), self.allpass[1].run(0, v[1])],
            PhaseShift::Right90 => [self.allpass[0].run(0, v[0]), self.allpass[1].run(1, v[1])],
        }
    }
}

// --- Tone -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    LowShelf,
    /// A very wide bell.
    Blunt,
    /// A moderately wide bell.
    #[default]
    Medium,
    /// A narrow bell.
    Sharp,
    HighShelf,
}

/// The five frequencies of each band (Hz), lowest band first.
pub const TONE_FREQS: [[f32; 5]; 4] = [
    [32.0, 45.0, 64.0, 91.0, 128.0],
    [181.0, 256.0, 362.0, 512.0, 724.0],
    [1020.0, 1450.0, 2050.0, 2600.0, 3250.0],
    [4100.0, 5800.0, 8100.0, 11_000.0, 16_000.0],
];

const Q_BLUNT: f64 = 0.35;
const Q_MEDIUM: f64 = 0.8;
const Q_SHARP: f64 = 2.4;
const Q_SHELF: f64 = 0.55;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneBand {
    pub on: bool,
    /// 0 .. 4, into the band's row of [`TONE_FREQS`].
    pub freq: usize,
    /// -10 .. +10 dB.
    pub gain_db: f32,
    pub shape: Shape,
    /// Hear only this band's region.
    pub solo: bool,
}

impl Default for ToneBand {
    fn default() -> Self {
        Self { on: true, freq: 2, gain_db: 0.0, shape: Shape::Medium, solo: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ToneSide {
    pub bands: [ToneBand; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ToneSettings {
    pub on: bool,
    pub mode: StereoMode,
    pub sides: [ToneSide; 2],
}

/// A band's equalizer biquad.
fn tone_band(band: usize, b: &ToneBand, sr: f64) -> Biquad {
    if !b.on || b.gain_db.abs() < 1e-4 {
        return Biquad::IDENTITY;
    }
    let f = TONE_FREQS[band.min(3)][b.freq.min(4)] as f64;
    let g = b.gain_db as f64;
    match b.shape {
        Shape::LowShelf => low_shelf(f, g, Q_SHELF, sr),
        Shape::HighShelf => high_shelf(f, g, Q_SHELF, sr),
        Shape::Blunt => peaking(f, g, Q_BLUNT, sr),
        Shape::Medium => peaking(f, g, Q_MEDIUM, sr),
        Shape::Sharp => peaking(f, g, Q_SHARP, sr),
    }
}

/// What a band's solo lets through: the region the band works on.
fn solo_filter(band_index: usize, b: &ToneBand, sr: f64) -> Biquad {
    let f = TONE_FREQS[band_index.min(3)][b.freq.min(4)] as f64;
    let bw = |q: f64| 2.0 / std::f64::consts::LN_2 * (1.0 / (2.0 * q)).asinh();
    match b.shape {
        Shape::LowShelf => low_pass2(f, std::f64::consts::FRAC_1_SQRT_2, sr),
        Shape::HighShelf => high_pass2(f, std::f64::consts::FRAC_1_SQRT_2, sr),
        Shape::Blunt => band(f, bw(Q_BLUNT), false, sr),
        Shape::Medium => band(f, bw(Q_MEDIUM), false, sr),
        Shape::Sharp => band(f, bw(Q_SHARP), false, sr),
    }
}

/// The magnitude of one side's tone settings at `freq` (for the display).
pub fn tone_magnitude(side: &ToneSide, freq: f64, sr: f64) -> f64 {
    side.bands.iter().enumerate().map(|(i, b)| crate::florence::response(&tone_band(i, b, sr), freq, sr)).product()
}

struct Tone {
    sr: f64,
    sides: [ToneSide; 2],
    eq: [Chain<4>; 2],
    solo: [Chain<4>; 2],
    /// Which bands are soloed, per side.
    soloed: [[bool; 4]; 2],
    st: [ChainState<4>; 2],
    solo_st: [[BiquadState; 4]; 2],
}

impl Tone {
    fn new(sr: f64) -> Self {
        let mut t = Self {
            sr,
            sides: [ToneSide::default(); 2],
            eq: [Chain::NONE; 2],
            solo: [Chain::NONE; 2],
            soloed: [[false; 4]; 2],
            st: Default::default(),
            solo_st: Default::default(),
        };
        t.design();
        t
    }

    fn reset(&mut self) {
        self.st = Default::default();
        self.solo_st = Default::default();
    }

    fn set(&mut self, s: &ToneSettings) {
        if s.sides != self.sides {
            self.sides = s.sides;
            self.design();
        }
    }

    fn design(&mut self) {
        for k in 0..2 {
            let mut eq = Chain::NONE;
            let mut solo = Chain::NONE;
            for (i, b) in self.sides[k].bands.iter().enumerate() {
                eq.push(tone_band(i, b, self.sr));
                solo.push(if b.solo { solo_filter(i, b, self.sr) } else { Biquad::IDENTITY });
                self.soloed[k][i] = b.solo;
            }
            self.eq[k] = eq;
            self.solo[k] = solo;
        }
    }

    /// Returns the output and whether a side is soloing.
    #[inline]
    fn process(&mut self, x: [f32; 2]) -> ([f32; 2], bool) {
        let mut y = [0.0; 2];
        let mut soloing = false;
        for k in 0..2 {
            y[k] = self.st[k].run(&self.eq[k], x[k]);
            if self.soloed[k].iter().any(|s| *s) {
                soloing = true;
                let mut sum = 0.0;
                for i in 0..4 {
                    if self.soloed[k][i] {
                        sum += self.solo_st[k][i].process(&self.solo[k].b[i], x[k] as f64);
                    }
                }
                y[k] = sum as f32;
            }
        }
        (y, soloing)
    }
}

// --- Limiter --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LimiterType {
    /// The diode compressor: a wide soft knee, program-dependent recovery and some grit.
    #[default]
    Original,
    /// A clean RMS compressor with a low threshold and a very wide knee.
    Modern,
    /// The diode stage's limiting mode: a hard knee (transients still get through).
    Limit,
}

/// Threshold (dBFS), knee width (dB) and slope (1 - 1/ratio) of each type at Ratio 100.
fn curve_shape(kind: LimiterType) -> (f32, f32, f32) {
    match kind {
        LimiterType::Original => (-30.0, 20.0, 2.0 / 3.0),
        LimiterType::Modern => (-40.0, 30.0, 0.5),
        LimiterType::Limit => (-20.0, 3.0, 0.95),
    }
}

/// The gain reduction (dB, positive) at Ratio 100 for a detected level.
pub fn limiter_curve(kind: LimiterType, level_db: f32) -> f32 {
    let (t, k, s) = curve_shape(kind);
    let over = level_db - t;
    if over <= -k / 2.0 {
        0.0
    } else if over < k / 2.0 {
        s * (over + k / 2.0).powi(2) / (2.0 * k)
    } else {
        s * over
    }
}

/// The automatic make-up gain (dB): what a sine at the reference level (0 VU) loses, so it
/// comes out about as loud as it went in.
pub fn auto_makeup(kind: LimiterType, ratio: f32) -> f32 {
    limiter_curve(kind, REFERENCE_DBFS + 3.01) * ratio.clamp(1.0, 100.0) / 100.0
}

/// Attack and recovery (ms) of the six Recovery positions.
const DIODE_TIMES: [(f32, f32); 6] = [(0.2, 40.0), (0.5, 90.0), (1.0, 180.0), (2.0, 350.0), (4.0, 700.0), (8.0, 1400.0)];
const MODERN_TIMES: [(f32, f32); 6] = [(0.5, 50.0), (1.0, 100.0), (3.0, 200.0), (6.0, 400.0), (12.0, 800.0), (25.0, 1600.0)];
/// The Modern detector's RMS window.
const MODERN_RMS_MS: f32 = 5.0;

pub const SC_HP_RANGE: (f32, f32) = (25.0, 1000.0);
pub const SC_BELL_RANGE: (f32, f32) = (100.0, 12_000.0);
pub const SC_LP_RANGE: (f32, f32) = (1000.0, 22_000.0);
const SC_BELL_Q: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimiterSide {
    /// 1 .. 6.
    pub recovery: u8,
    /// -12 .. +12 dB, on the compressed signal only.
    pub makeup_db: f32,
    /// 1 .. 100: how much of the reduction curve applies.
    pub ratio: f32,
    /// 0 .. 1.
    pub mix: f32,
    pub hp_on: bool,
    pub hp_freq: f32,
    pub bell_on: bool,
    pub bell_freq: f32,
    /// -40 .. +40 dB.
    pub bell_db: f32,
    pub lp_on: bool,
    pub lp_freq: f32,
    /// Hear the (filtered) side chain.
    pub listen: bool,
}

impl Default for LimiterSide {
    fn default() -> Self {
        Self {
            recovery: 3,
            makeup_db: 0.0,
            ratio: 50.0,
            mix: 1.0,
            hp_on: false,
            hp_freq: 150.0,
            bell_on: false,
            bell_freq: 1000.0,
            bell_db: 0.0,
            lp_on: false,
            lp_freq: 12_000.0,
            listen: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LimiterSettings {
    pub on: bool,
    pub mode: StereoMode,
    pub kind: LimiterType,
    /// The side-chain filters' master switch.
    pub sc_on: bool,
    pub sides: [LimiterSide; 2],
}

/// The side-chain filter settings that shape the FIR or IIR design.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ScFilter {
    hp: Option<f32>,
    bell: Option<(f32, f32)>,
    lp: Option<f32>,
}

impl ScFilter {
    const FLAT: Self = Self { hp: None, bell: None, lp: None };

    fn from(s: &LimiterSide, master: bool) -> Self {
        if !master {
            return Self::FLAT;
        }
        Self {
            hp: s.hp_on.then_some(s.hp_freq.clamp(SC_HP_RANGE.0, SC_HP_RANGE.1)),
            bell: (s.bell_on && s.bell_db.abs() > 1e-3).then_some((s.bell_freq.clamp(SC_BELL_RANGE.0, SC_BELL_RANGE.1), s.bell_db)),
            lp: s.lp_on.then_some(s.lp_freq.clamp(SC_LP_RANGE.0, SC_LP_RANGE.1)),
        }
    }

    /// The analog magnitude at `f` Hz.
    fn magnitude(&self, f: f64) -> f64 {
        let mut m = 1.0;
        if let Some(fc) = self.hp {
            m /= (1.0 + (fc as f64 / f.max(1e-6)).powi(16)).sqrt();
        }
        if let Some(fc) = self.lp {
            m /= (1.0 + (f / fc as f64).powi(16)).sqrt();
        }
        if let Some((fc, db)) = self.bell {
            let a = 10f64.powf(db as f64 / 40.0);
            let w = f / fc as f64;
            let re = (1.0 - w * w).powi(2);
            let num = re + (w * a / SC_BELL_Q).powi(2);
            let den = re + (w / (a * SC_BELL_Q)).powi(2);
            m *= (num / den.max(1e-300)).sqrt();
        }
        m
    }

    /// The minimum-phase version for Live mode.
    fn iir(&self, sr: f64) -> Chain<9> {
        let mut c = Chain::NONE;
        if let Some(fc) = self.hp {
            BUTTERWORTH8_Q.iter().for_each(|q| c.push(high_pass2(fc as f64, *q, sr)));
        }
        if let Some((fc, db)) = self.bell {
            c.push(peaking(fc as f64, db as f64, SC_BELL_Q, sr));
        }
        if let Some(fc) = self.lp {
            BUTTERWORTH8_Q.iter().for_each(|q| c.push(low_pass2(fc as f64, *q, sr)));
        }
        c
    }
}

/// A linear-phase side-chain filter: a zero-phase FIR (centered, so it delays by half its
/// length) run by a uniformly partitioned overlap-save convolver. Redesigns happen at block
/// boundaries without allocating.
struct ScFir {
    sr: f64,
    b: usize,
    parts: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    design_inv: Arc<dyn ComplexToReal<f32>>,
    input: Vec<f32>,
    fill: usize,
    out: Vec<f32>,
    fdl: Vec<Vec<Complex32>>,
    fdl_pos: usize,
    h: Vec<Vec<Complex32>>,
    acc: Vec<Complex32>,
    time: Vec<f32>,
    scratch_f: Vec<Complex32>,
    scratch_i: Vec<Complex32>,
    design_spec: Vec<Complex32>,
    design_time: Vec<f32>,
    design_scratch: Vec<Complex32>,
    window: Vec<f32>,
    current: Option<ScFilter>,
    wanted: ScFilter,
}

impl ScFir {
    /// A filter of `taps` (a power of two) taps in blocks of `taps / 16`.
    fn new(taps: usize, sr: f64) -> Self {
        let b = taps / 16;
        let parts = 16;
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(2 * b);
        let inv = planner.plan_fft_inverse(2 * b);
        let design_inv = planner.plan_fft_inverse(taps);
        let z = Complex32::new(0.0, 0.0);
        // Blackman, symmetric around the filter's center tap
        let window = (0..taps)
            .map(|i| {
                let t = 2.0 * std::f32::consts::PI * (i as f32 - (taps / 2) as f32) / taps as f32;
                0.42 + 0.5 * t.cos() + 0.08 * (2.0 * t).cos()
            })
            .collect();
        let mut s = Self {
            sr,
            b,
            parts,
            scratch_f: vec![z; fwd.get_scratch_len()],
            scratch_i: vec![z; inv.get_scratch_len()],
            design_scratch: vec![z; design_inv.get_scratch_len()],
            fwd,
            inv,
            design_inv,
            input: vec![0.0; 2 * b],
            fill: 0,
            out: vec![0.0; b],
            fdl: vec![vec![z; b + 1]; parts],
            fdl_pos: 0,
            h: vec![vec![z; b + 1]; parts],
            acc: vec![z; b + 1],
            time: vec![0.0; 2 * b],
            design_spec: vec![z; taps / 2 + 1],
            design_time: vec![0.0; taps],
            window,
            current: None,
            wanted: ScFilter::FLAT,
        };
        s.design();
        s
    }

    fn taps(&self) -> usize {
        self.b * self.parts
    }

    /// The delay from input to output: one block plus half the filter.
    fn delay(&self) -> usize {
        self.b + self.taps() / 2
    }

    fn reset(&mut self) {
        let z = Complex32::new(0.0, 0.0);
        self.input.iter_mut().for_each(|v| *v = 0.0);
        self.out.iter_mut().for_each(|v| *v = 0.0);
        self.fdl.iter_mut().for_each(|f| f.iter_mut().for_each(|v| *v = z));
        self.fill = 0;
    }

    fn design(&mut self) {
        let n = self.taps();
        let f = self.wanted;
        for (k, v) in self.design_spec.iter_mut().enumerate() {
            *v = Complex32::new(f.magnitude(k as f64 * self.sr / n as f64) as f32, 0.0);
        }
        let _ = self.design_inv.process_with_scratch(&mut self.design_spec, &mut self.design_time, &mut self.design_scratch);
        // Zero phase is symmetric around 0: center it, window it and scale (the inverse FFT
        // is unnormalized; the convolver's round trip adds 1 / 2b)
        let half = n / 2;
        let scale = 1.0 / (n as f32 * 2.0 * self.b as f32);
        self.design_time.rotate_right(half);
        for (v, w) in self.design_time.iter_mut().zip(&self.window) {
            *v *= w * scale;
        }
        for p in 0..self.parts {
            self.time[..self.b].copy_from_slice(&self.design_time[p * self.b..(p + 1) * self.b]);
            self.time[self.b..].iter_mut().for_each(|v| *v = 0.0);
            let _ = self.fwd.process_with_scratch(&mut self.time, &mut self.h[p], &mut self.scratch_f);
        }
        self.current = Some(f);
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.out[self.fill];
        self.input[self.b + self.fill] = x;
        self.fill += 1;
        if self.fill == self.b {
            self.fill = 0;
            self.block();
        }
        y
    }

    fn block(&mut self) {
        if self.current != Some(self.wanted) {
            self.design();
        }
        let b = self.b;
        self.time.copy_from_slice(&self.input);
        let pos = self.fdl_pos;
        let _ = self.fwd.process_with_scratch(&mut self.time, &mut self.fdl[pos], &mut self.scratch_f);
        let z = Complex32::new(0.0, 0.0);
        self.acc.iter_mut().for_each(|v| *v = z);
        for p in 0..self.parts {
            let slot = (pos + self.parts - p) % self.parts;
            for ((a, x), h) in self.acc.iter_mut().zip(&self.fdl[slot]).zip(&self.h[p]) {
                *a += x * h;
            }
        }
        // The DC and Nyquist bins must be real for the inverse transform
        self.acc[0].im = 0.0;
        self.acc[b].im = 0.0;
        let _ = self.inv.process_with_scratch(&mut self.acc, &mut self.time, &mut self.scratch_i);
        self.out.copy_from_slice(&self.time[b..]);
        self.input.copy_within(b.., 0);
        self.fdl_pos = (pos + 1) % self.parts;
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct LimChannel {
    /// Peak detectors (linear): fast and slow (the diode types' program memory).
    env: f32,
    slow: f32,
    /// Mean square (Modern).
    ms: f32,
    /// The reduction now (dB).
    gr: f32,
}

/// A plain delay for the audio path (the side-chain FIR's delay).
struct Delay {
    buf: Vec<[f32; 2]>,
    pos: usize,
    len: usize,
}

impl Delay {
    fn new(capacity: usize) -> Self {
        Self { buf: vec![[0.0; 2]; capacity + 1], pos: 0, len: 0 }
    }

    fn set_len(&mut self, len: usize) {
        self.len = len.min(self.buf.len() - 1);
    }

    fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = [0.0; 2]);
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        if self.len == 0 {
            return x;
        }
        let n = self.buf.len();
        self.buf[self.pos] = x;
        let read = (self.pos + n - self.len) % n;
        self.pos = (self.pos + 1) % n;
        self.buf[read]
    }
}

struct Limiter {
    sr: f32,
    live: bool,
    settings: LimiterSettings,
    fir: [ScFir; 2],
    iir: [Chain<9>; 2],
    iir_st: [ChainState<9>; 2],
    iir_for: [Option<ScFilter>; 2],
    delay: Delay,
    ch: [LimChannel; 2],
    dc: [DcBlocker; 2],
}

impl Limiter {
    fn new(sr: f32, taps: usize) -> Self {
        let fir = [ScFir::new(taps, sr as f64), ScFir::new(taps, sr as f64)];
        let delay = Delay::new(fir[0].delay());
        Self {
            sr,
            live: true,
            settings: LimiterSettings::default(),
            fir,
            iir: [Chain::NONE; 2],
            iir_st: Default::default(),
            iir_for: [None; 2],
            delay,
            ch: Default::default(),
            dc: [DcBlocker::new(0.9995); 2],
        }
    }

    /// The audio delay in this mode.
    fn delay(&self) -> usize {
        if self.live { 0 } else { self.fir[0].delay() }
    }

    fn set_live(&mut self, live: bool) {
        if live != self.live {
            self.live = live;
            self.delay.set_len(self.delay());
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.fir.iter_mut().for_each(ScFir::reset);
        self.iir_st = Default::default();
        self.delay.reset();
        self.ch = Default::default();
        self.dc.iter_mut().for_each(DcBlocker::reset);
    }

    fn set(&mut self, s: &LimiterSettings) {
        self.settings = *s;
        for k in 0..2 {
            let f = ScFilter::from(&s.sides[k], s.sc_on);
            self.fir[k].wanted = f;
            if self.iir_for[k] != Some(f) {
                self.iir_for[k] = Some(f);
                self.iir[k] = f.iir(self.sr as f64);
            }
        }
    }

    /// Returns the output, the reduction per side (dB) and the side chain if listened to.
    #[inline]
    fn process(&mut self, x: [f32; 2]) -> ([f32; 2], [f32; 2], Option<[f32; 2]>) {
        let s = self.settings;
        let dry = self.delay.process(x);
        if !s.on {
            return (dry, [0.0; 2], None);
        }
        let ms = s.mode == StereoMode::MidSide;
        let inp = if ms { to_ms(x) } else { x };
        let dry_m = if ms { to_ms(dry) } else { dry };
        let det_in = if s.mode == StereoMode::Stereo {
            let m = 0.5 * (inp[0] + inp[1]);
            [m, m]
        } else {
            inp
        };
        let mut sc = [0.0; 2];
        for k in 0..2 {
            sc[k] = if self.live { self.iir_st[k].run(&self.iir[k], det_in[k]) } else { self.fir[k].process(det_in[k]) };
        }
        let mut y = [0.0; 2];
        let mut gr = [0.0; 2];
        let mut listen = None;
        for k in 0..2 {
            let side = s.sides[k];
            let c = &mut self.ch[k];
            let a = sc[k].abs();
            let rec = (side.recovery.clamp(1, 6) - 1) as usize;
            let ratio = side.ratio.clamp(1.0, 100.0) / 100.0;
            match s.kind {
                LimiterType::Modern => {
                    let (att, rel) = MODERN_TIMES[rec];
                    c.ms += (a * a - c.ms) * coef(MODERN_RMS_MS, self.sr);
                    let level = 10.0 * (c.ms + 1e-20).log10() + 3.01;
                    let target = limiter_curve(s.kind, level) * ratio;
                    let t = if target > c.gr { att } else { rel };
                    c.gr += (target - c.gr) * coef(t, self.sr);
                }
                _ => {
                    let (att, rel) = DIODE_TIMES[rec];
                    c.env += (a - c.env) * coef(if a > c.env { att } else { rel }, self.sr);
                    // A slow detector that holds on to sustained loudness: long passages
                    // recover more slowly than single peaks
                    c.slow += (a - c.slow) * coef(if a > c.slow { att * 8.0 } else { rel * 5.0 }, self.sr);
                    let level = gain_to_db(c.env.max(c.slow * 0.7));
                    c.gr = limiter_curve(s.kind, level) * ratio;
                }
            }
            c.gr = c.gr.max(0.0);
            gr[k] = c.gr;
            let mut wet = dry_m[k] * db_to_gain(-c.gr);
            if s.kind != LimiterType::Modern {
                // The diode stage's grit: an asymmetric curve that grows with the reduction
                let amount = (c.gr / 24.0).min(1.0) * if s.kind == LimiterType::Limit { 0.3 } else { 0.2 };
                if amount > 0.0 {
                    let z = wet * 2.5;
                    let bent = ((z + 0.15).tanh() - 0.15f32.tanh()) / 2.5;
                    wet += amount * (bent - wet);
                }
                wet = self.dc[k].process(wet);
            }
            let makeup = db_to_gain(auto_makeup(s.kind, side.ratio) + side.makeup_db);
            y[k] = dry_m[k] * (1.0 - side.mix) + wet * makeup * side.mix;
            if side.listen {
                listen.get_or_insert([0.0; 2])[k] = sc[k];
            }
        }
        let out = if ms { from_ms(y) } else { y };
        let listen = listen.map(|l| if ms { from_ms(l) } else { l });
        (out, gr, listen)
    }
}

// --- Filter ---------------------------------------------------------------------------------

/// High-pass positions: off ("Low") and four frequencies.
pub const FILTER_HP: [Option<f32>; 5] = [None, Some(40.0), Some(63.0), Some(80.0), Some(110.0)];
/// Low-pass positions: five frequencies and off ("High").
pub const FILTER_LP: [Option<f32>; 6] = [Some(8000.0), Some(10_000.0), Some(12_000.0), Some(15_000.0), Some(20_000.0), None];
/// The presence bell's frequencies.
pub const PRESENCE_FREQS: [f32; 8] = [500.0, 800.0, 1200.0, 1800.0, 2800.0, 4200.0, 6500.0, 10_000.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterSide {
    /// Index into [`FILTER_HP`].
    pub hp: usize,
    /// Index into [`PRESENCE_FREQS`].
    pub presence: usize,
    /// -10 .. +10 dB.
    pub presence_db: f32,
    /// Index into [`FILTER_LP`].
    pub lp: usize,
}

impl Default for FilterSide {
    fn default() -> Self {
        Self { hp: 0, presence: 4, presence_db: 0.0, lp: 5 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FilterSettings {
    pub on: bool,
    pub mode: StereoMode,
    pub sides: [FilterSide; 2],
}

/// One side's filter module as biquads: an 18 dB/oct high-pass, the bell and a 12 dB/oct
/// low-pass.
fn filter_design(s: &FilterSide, sr: f64) -> Chain<4> {
    let mut c = Chain::NONE;
    if let Some(f) = FILTER_HP[s.hp.min(4)] {
        c.push(crate::florence::high_pass1(f as f64, sr));
        c.push(high_pass2(f as f64, 1.0, sr));
    }
    if s.presence_db.abs() > 1e-4 {
        c.push(peaking(PRESENCE_FREQS[s.presence.min(7)] as f64, s.presence_db as f64, Q_MEDIUM, sr));
    }
    if let Some(f) = FILTER_LP[s.lp.min(5)] {
        c.push(low_pass2(f as f64, std::f64::consts::FRAC_1_SQRT_2, sr));
    }
    c
}

/// The magnitude of one side's filter settings at `freq` (for the display).
pub fn filter_magnitude(s: &FilterSide, freq: f64, sr: f64) -> f64 {
    let c = filter_design(s, sr);
    c.b[..c.n].iter().map(|b| crate::florence::response(b, freq, sr)).product()
}

struct Filter {
    sr: f64,
    sides: [FilterSide; 2],
    c: [Chain<4>; 2],
    st: [ChainState<4>; 2],
}

impl Filter {
    fn new(sr: f64) -> Self {
        let d = FilterSide::default();
        Self { sr, sides: [d; 2], c: [filter_design(&d, sr); 2], st: Default::default() }
    }

    fn reset(&mut self) {
        self.st = Default::default();
    }

    fn set(&mut self, s: &FilterSettings) {
        for k in 0..2 {
            if s.sides[k] != self.sides[k] {
                self.sides[k] = s.sides[k];
                self.c[k] = filter_design(&s.sides[k], self.sr);
            }
        }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        [self.st[0].run(&self.c[0], x[0]), self.st[1].run(&self.c[1], x[1])]
    }
}

// --- Output ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Monitor {
    /// The left channel, on the left only.
    Left,
    #[default]
    Stereo,
    /// The right channel, on the right only.
    Right,
    /// (L + R) / 2 on both.
    Mid,
    /// A power-preserving mono sum on both.
    Mono,
    /// (L - R) / 2 on both.
    Side,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputSettings {
    /// -5 .. +5 dB: the side signal against the mid.
    pub spread_db: f32,
    pub monitor: Monitor,
    /// -24 .. +12 dB per channel.
    pub level_db: [f32; 2],
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self { spread_db: 0.0, monitor: Monitor::Stereo, level_db: [0.0; 2] }
    }
}

// --- The console ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransferSettings {
    pub input: InputSettings,
    pub tone: ToneSettings,
    pub limiter: LimiterSettings,
    pub filter: FilterSettings,
    /// Processing order of Tone (0), Limiter (1) and Filter (2).
    pub order: [usize; 3],
    pub output: OutputSettings,
    /// One channel: side 1 drives both and the stereo-only controls do nothing.
    pub mono: bool,
}

/// Meter values from one frame (levels linear, reductions in dB).
#[derive(Debug, Clone, Copy, Default)]
pub struct TransferMeters {
    /// Peaks after the Input module and at the output.
    pub input: [f32; 2],
    pub output: [f32; 2],
    pub gr: [f32; 2],
    /// The latest sample after the Input module and before the monitor modes (for VU and
    /// correlation readings).
    pub input_now: [f32; 2],
    pub output_now: [f32; 2],
    /// A band solo or side-chain listen replaced the output.
    pub listening: bool,
}

/// The oversampling stages for normal mode at a sample rate.
fn stages_for(live: bool, sr: f32) -> usize {
    if live || sr >= 88_200.0 { 0 } else { 1 }
}

/// The side-chain FIR length for a processing rate: about 85 ms, a power of two.
fn fir_taps(inner_sr: f32) -> usize {
    ((0.085 * inner_sr) as usize).next_power_of_two().max(2048)
}

pub struct Transfer {
    sr: f32,
    live: bool,
    settings: TransferSettings,
    os: [Oversampler; 2],
    input: Input,
    tone: Tone,
    limiter: Limiter,
    filter: Filter,
}

impl Transfer {
    /// A console in normal mode.
    pub fn new(sample_rate: f32) -> Self {
        let stages = stages_for(false, sample_rate);
        let inner = sample_rate * (1 << stages) as f32;
        let mut os = [Oversampler::default(), Oversampler::default()];
        os.iter_mut().for_each(|o| o.set_stages(stages));
        let mut limiter = Limiter::new(inner, fir_taps(inner));
        limiter.set_live(false);
        Self {
            sr: sample_rate,
            live: false,
            settings: TransferSettings::default(),
            os,
            input: Input::new(inner as f64),
            tone: Tone::new(inner as f64),
            limiter,
            filter: Filter::new(inner as f64),
        }
    }

    /// The latency (base-rate samples) of a mode at a sample rate.
    pub fn latency_for(live: bool, sample_rate: f32) -> usize {
        if live {
            return 0;
        }
        let stages = stages_for(false, sample_rate);
        let factor = 1 << stages;
        let inner = sample_rate * factor as f32;
        let taps = fir_taps(inner);
        latency_for_stages(stages) + (taps / 16 + taps / 2) / factor
    }

    pub fn latency(&self) -> usize {
        Self::latency_for(self.live, self.sr)
    }

    pub fn live(&self) -> bool {
        self.live
    }

    /// Switches between normal and Live mode (resets the processing). Returns the new latency.
    pub fn set_live(&mut self, live: bool) -> usize {
        if live != self.live {
            self.live = live;
            let stages = stages_for(live, self.sr);
            let inner = self.sr as f64 * (1 << stages) as f64;
            self.os.iter_mut().for_each(|o| o.set_stages(stages));
            self.input = Input::new(inner);
            self.tone = Tone::new(inner);
            self.filter = Filter::new(inner);
            // The FIRs keep their normal-mode size; Live mode doesn't use them
            self.limiter.sr = inner as f32;
            self.limiter.iir_for = [None; 2];
            self.limiter.set_live(live);
            self.set(self.settings);
            self.reset();
        }
        self.latency()
    }

    pub fn reset(&mut self) {
        self.os.iter_mut().for_each(Oversampler::reset);
        self.input.reset();
        self.tone.reset();
        self.limiter.reset();
        self.filter.reset();
    }

    /// Applies new settings (filters are redesigned only where something changed). Call once
    /// per block or every few dozen samples while parameters glide.
    pub fn set(&mut self, mut s: TransferSettings) {
        if s.mono {
            s.input.sides[1] = s.input.sides[0];
            s.tone.sides[1] = s.tone.sides[0];
            s.limiter.sides[1] = s.limiter.sides[0];
            s.filter.sides[1] = s.filter.sides[0];
            s.input.mode = StereoMode::Stereo;
            s.tone.mode = StereoMode::Stereo;
            s.limiter.mode = StereoMode::Stereo;
            s.filter.mode = StereoMode::Stereo;
            s.input.transpose = false;
            s.input.balance_db = 0.0;
            s.input.phase = PhaseShift::Stereo;
            s.output.spread_db = 0.0;
            s.output.monitor = Monitor::Stereo;
            s.output.level_db[1] = s.output.level_db[0];
        }
        self.settings = s;
        self.input.set(&s.input);
        self.tone.set(&s.tone);
        self.limiter.set(&s.limiter);
        self.filter.set(&s.filter);
    }

    /// One frame at the processing rate through Input and the three reorderable modules.
    #[inline]
    fn chain(&mut self, mut v: [f32; 2], meters: &mut TransferMeters) -> [f32; 2] {
        let s = self.settings;
        if s.input.on {
            v = self.input.process(&s.input, v);
        }
        meters.input = [meters.input[0].max(v[0].abs()), meters.input[1].max(v[1].abs())];
        meters.input_now = v;
        let mut listen: Option<[f32; 2]> = None;
        for &m in &s.order {
            match m {
                0 if s.tone.on => {
                    let ms = s.tone.mode == StereoMode::MidSide;
                    let (y, solo) = self.tone.process(if ms { to_ms(v) } else { v });
                    v = if ms { from_ms(y) } else { y };
                    if solo && listen.is_none() {
                        listen = Some(v);
                    }
                }
                1 => {
                    // Runs even when off, to keep the side-chain FIR's delay
                    let (y, gr, l) = self.limiter.process(v);
                    v = y;
                    meters.gr = [meters.gr[0].max(gr[0]), meters.gr[1].max(gr[1])];
                    if listen.is_none() {
                        listen = l;
                    }
                }
                2 if s.filter.on => {
                    let ms = s.filter.mode == StereoMode::MidSide;
                    let y = self.filter.process(if ms { to_ms(v) } else { v });
                    v = if ms { from_ms(y) } else { y };
                }
                _ => {}
            }
        }
        if let Some(l) = listen {
            meters.listening = true;
            l
        } else {
            v
        }
    }

    /// One stereo frame (mono: pass the same sample twice).
    #[inline]
    pub fn process(&mut self, x: [f32; 2], meters: &mut TransferMeters) -> [f32; 2] {
        let factor = self.os[0].factor();
        let mut buf = [[0.0f32; 2]; craft_dsp::oversampling::MAX_FACTOR];
        for c in 0..2 {
            for (i, v) in self.os[c].upsample(x[c]).iter().enumerate() {
                buf[i][c] = *v;
            }
        }
        for frame in buf.iter_mut().take(factor) {
            *frame = self.chain(*frame, meters);
        }
        let mut v = [0.0; 2];
        for c in 0..2 {
            for (i, o) in self.os[c].upsample_buffer().iter_mut().enumerate() {
                *o = buf[i][c];
            }
            v[c] = self.os[c].downsample();
        }

        // Output module
        let o = self.settings.output;
        if o.spread_db.abs() > 1e-4 {
            let m = 0.5 * (v[0] + v[1]) * db_to_gain(-0.5 * o.spread_db);
            let sd = 0.5 * (v[0] - v[1]) * db_to_gain(0.5 * o.spread_db);
            v = [m + sd, m - sd];
        }
        v = [v[0] * db_to_gain(o.level_db[0]), v[1] * db_to_gain(o.level_db[1])];
        meters.output_now = v;
        let out = match o.monitor {
            Monitor::Stereo => v,
            Monitor::Left => [v[0], 0.0],
            Monitor::Right => [0.0, v[1]],
            Monitor::Mid => {
                let m = 0.5 * (v[0] + v[1]);
                [m, m]
            }
            Monitor::Mono => {
                let m = std::f32::consts::FRAC_1_SQRT_2 * (v[0] + v[1]);
                [m, m]
            }
            Monitor::Side => {
                let d = 0.5 * (v[0] - v[1]);
                [d, d]
            }
        };
        meters.output = [meters.output[0].max(out[0].abs()), meters.output[1].max(out[1].abs())];
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine(f: f32, amp: f32) -> impl Fn(usize) -> f32 {
        move |i| amp * (2.0 * std::f32::consts::PI * f * i as f32 / SR).sin()
    }

    /// Runs `n` frames of a signal and returns the output.
    fn run(t: &mut Transfer, n: usize, x: impl Fn(usize) -> [f32; 2]) -> Vec<[f32; 2]> {
        let mut m = TransferMeters::default();
        (0..n).map(|i| t.process(x(i), &mut m)).collect()
    }

    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn everything_off_passes_audio_at_the_reported_latency() {
        for live in [false, true] {
            let mut t = Transfer::new(SR);
            t.set_live(live);
            t.set(TransferSettings { order: [0, 1, 2], ..Default::default() });
            let lat = t.latency();
            let n = lat + 4000;
            let y = run(&mut t, n, |i| if i == 100 { [1.0, -0.5] } else { [0.0; 2] });
            let (peak_at, peak) = y.iter().enumerate().fold((0, 0.0f32), |(pi, pv), (i, v)| if v[0].abs() > pv { (i, v[0].abs()) } else { (pi, pv) });
            assert_eq!(peak_at, 100 + lat, "live {live}");
            assert!(peak > 0.8, "live {live}: {peak}");
            assert!((y[100 + lat][1] / y[100 + lat][0] + 0.5).abs() < 0.05);
        }
        assert!(Transfer::latency_for(false, 48_000.0) > 2000);
        assert_eq!(Transfer::latency_for(true, 48_000.0), 0);
    }

    #[test]
    fn the_phase_switch_puts_the_sides_90_degrees_apart() {
        // (Frequencies with a whole number of samples in a quarter period)
        for f in [100.0f32, 1000.0, 6000.0] {
            let mut t = Transfer::new(SR);
            t.set_live(true);
            let mut s = TransferSettings { order: [0, 1, 2], ..Default::default() };
            s.input.on = true;
            s.input.phase = PhaseShift::Left90;
            t.set(s);
            let x = sine(f, 0.5);
            let y = run(&mut t, 48_000, |i| [x(i), x(i)]);
            let tail = &y[24_000..];
            // L leads R by a quarter period: L now matches R a quarter period later
            let q = (SR / f / 4.0).round() as usize;
            let l: Vec<f32> = tail[..tail.len() - q].iter().map(|v| v[0]).collect();
            let r: Vec<f32> = tail[q..].iter().map(|v| v[1]).collect();
            let corr = l.iter().zip(&r).map(|(a, b)| a * b).sum::<f32>() / (rms(&l) * rms(&r) * l.len() as f32);
            assert!(corr > 0.97, "{f} Hz: {corr}");
            assert!((rms(&l) / rms(&r) - 1.0).abs() < 0.02);
        }
    }

    #[test]
    fn tape_eq_shelves_by_the_standards_difference() {
        let sr = 96_000.0;
        let hf = |t: TapeEq| {
            let [a, b] = tape_filters(t, sr);
            20.0 * (crate::florence::response(&a, 18_000.0, sr) * crate::florence::response(&b, 18_000.0, sr)).log10()
        };
        let lf = |t: TapeEq| {
            let [a, b] = tape_filters(t, sr);
            20.0 * (crate::florence::response(&a, 15.0, sr) * crate::florence::response(&b, 15.0, sr)).log10()
        };
        assert!(hf(TapeEq::NabIec15) > 2.0 && hf(TapeEq::NabIec75) < -1.5, "{} {}", hf(TapeEq::NabIec15), hf(TapeEq::NabIec75));
        assert!((hf(TapeEq::NabIec15) + hf(TapeEq::IecNab15)).abs() < 0.05);
        assert!(lf(TapeEq::NabIec15) > 2.5 && lf(TapeEq::IecNab75) < -2.5);
    }

    #[test]
    fn ratio_scales_the_reduction_curve() {
        // The spec's example: at Ratio 100, -12 dBFS comes out at -24; at 50, at -18
        assert!((limiter_curve(LimiterType::Original, -12.0) - 12.0).abs() < 0.01);
        assert!((limiter_curve(LimiterType::Original, -12.0) * 0.5 - 6.0).abs() < 0.01);
        assert_eq!(limiter_curve(LimiterType::Limit, -40.0), 0.0);
        // The Limit knee is much harder than Original's
        // (Original already works 4 dB below its threshold; Limit doesn't)
        let below = |k| limiter_curve(k, curve_shape(k).0 - 4.0);
        assert!(below(LimiterType::Limit) == 0.0 && below(LimiterType::Original) > 0.5);
    }

    fn limiter_out(kind: LimiterType, ratio: f32, amp: f32, live: bool) -> (f32, f32) {
        let mut t = Transfer::new(SR);
        t.set_live(live);
        let mut s = TransferSettings { order: [0, 1, 2], ..Default::default() };
        s.limiter.on = true;
        s.limiter.kind = kind;
        s.limiter.sides = [LimiterSide { ratio, ..Default::default() }; 2];
        t.set(s);
        let x = sine(1000.0, amp);
        let y = run(&mut t, 96_000, |i| [x(i), x(i)]);
        let out: Vec<f32> = y[48_000..].iter().map(|v| v[0]).collect();
        let mut m = TransferMeters::default();
        t.process([x(0), x(0)], &mut m);
        (20.0 * (rms(&out) / (amp / 2f32.sqrt())).log10(), m.gr[0])
    }

    #[test]
    fn auto_makeup_keeps_the_reference_level() {
        let amp = db_to_gain(REFERENCE_DBFS + 3.01);
        for kind in [LimiterType::Original, LimiterType::Modern, LimiterType::Limit] {
            for live in [false, true] {
                let (gain, gr) = limiter_out(kind, 100.0, amp, live);
                assert!(gain.abs() < 1.5, "{kind:?} live {live}: {gain} dB (GR {gr})");
            }
        }
        // Louder than the reference is turned down, and the more the higher the Ratio
        let loud = db_to_gain(-6.0);
        let (g50, _) = limiter_out(LimiterType::Original, 50.0, loud, true);
        let (g100, gr) = limiter_out(LimiterType::Original, 100.0, loud, true);
        assert!(g100 < g50 && g50 < 0.0 && gr > 6.0, "{g50} {g100} {gr}");
    }

    #[test]
    fn the_side_chain_fir_has_the_designed_response() {
        let mut fir = ScFir::new(8192, 96_000.0);
        fir.wanted = ScFilter { hp: Some(200.0), bell: None, lp: None };
        let gain_at = |fir: &mut ScFir, f: f32| {
            fir.reset();
            let n = 96_000;
            let y: Vec<f32> = (0..n).map(|i| fir.process((2.0 * std::f32::consts::PI * f * i as f32 / 96_000.0).sin())).collect();
            20.0 * (rms(&y[n / 2..]) / std::f32::consts::FRAC_1_SQRT_2).log10()
        };
        assert!(gain_at(&mut fir, 2000.0).abs() < 0.3);
        assert!((gain_at(&mut fir, 200.0) + 3.0).abs() < 0.6);
        assert!(gain_at(&mut fir, 100.0) < -40.0);
        // Linear phase: an impulse comes out symmetric around the filter's center
        fir.wanted = ScFilter { hp: None, bell: Some((1000.0, 12.0)), lp: None };
        fir.reset();
        let y: Vec<f32> = (0..20_000).map(|i| fir.process(if i == 0 { 1.0 } else { 0.0 })).collect();
        let c = fir.delay();
        for d in [1, 5, 40, 200] {
            assert!((y[c - d] - y[c + d]).abs() < 1e-4 * y[c].abs().max(1.0), "{d}");
        }
    }

    #[test]
    fn tone_bands_shape_the_response() {
        let sr = 96_000.0;
        let mut side = ToneSide::default();
        side.bands[1] = ToneBand { on: true, freq: 2, gain_db: 6.0, shape: Shape::Sharp, solo: false };
        let at = |f: f64, s: &ToneSide| 20.0 * tone_magnitude(s, f, sr).log10();
        assert!((at(362.0, &side) - 6.0).abs() < 0.05);
        assert!(at(1500.0, &side) < 0.5);
        side.bands[1].shape = Shape::Blunt;
        assert!(at(1500.0, &side) > 1.0);
        side.bands[1].on = false;
        assert!(at(362.0, &side).abs() < 1e-6);
    }

    #[test]
    fn stereo_limiting_moves_both_sides_together_and_duo_does_not() {
        for (mode, same) in [(StereoMode::Stereo, true), (StereoMode::Duo, false)] {
            let mut t = Transfer::new(SR);
            t.set_live(true);
            let mut s = TransferSettings { order: [0, 1, 2], ..Default::default() };
            s.limiter.on = true;
            s.limiter.mode = mode;
            s.limiter.sides = [LimiterSide { ratio: 100.0, ..Default::default() }; 2];
            t.set(s);
            let x = sine(1000.0, 0.5);
            let mut m = TransferMeters::default();
            for i in 0..24_000 {
                m.gr = [0.0; 2];
                t.process([x(i), x(i) * 0.05], &mut m);
            }
            assert_eq!((m.gr[0] - m.gr[1]).abs() < 0.01, same, "{mode:?}: {:?}", m.gr);
        }
    }

    /// Prints the processing time of everything on (`cargo test --release -- --ignored`).
    #[test]
    #[ignore]
    fn cpu_report() {
        for live in [false, true] {
            let mut t = Transfer::new(SR);
            t.set_live(live);
            let mut s = TransferSettings { order: [0, 1, 2], ..Default::default() };
            s.input.on = true;
            s.input.sides = [InputSide { tape: TapeEq::NabIec15, ..Default::default() }; 2];
            s.input.phase = PhaseShift::Left90;
            s.tone.on = true;
            s.tone.mode = StereoMode::MidSide;
            s.tone.sides[0].bands[1].gain_db = 2.0;
            s.limiter = LimiterSettings { on: true, mode: StereoMode::Duo, kind: LimiterType::Original, sc_on: true, sides: [LimiterSide { hp_on: true, bell_on: true, bell_db: 6.0, lp_on: true, ..Default::default() }; 2] };
            s.filter.on = true;
            s.filter.sides = [FilterSide { hp: 2, presence_db: 2.0, lp: 2, ..Default::default() }; 2];
            t.set(s);
            let x = sine(440.0, 0.3);
            let n = 10 * SR as usize;
            let start = std::time::Instant::now();
            let y = run(&mut t, n, |i| [x(i), -x(i)]);
            let secs = start.elapsed().as_secs_f32();
            println!("live {live}: {:.2} % of one core ({})", secs / 10.0 * 100.0, y[n - 1][0]);
        }
    }

    #[test]
    fn the_spreader_and_monitor_modes() {
        let mut t = Transfer::new(SR);
        t.set_live(true);
        let mut s = TransferSettings { order: [0, 1, 2], ..Default::default() };
        s.output.spread_db = 5.0;
        t.set(s);
        let y = run(&mut t, 10, |_| [1.0, 0.0]);
        let (m, sd) = (0.5 * (y[9][0] + y[9][1]), 0.5 * (y[9][0] - y[9][1]));
        assert!((20.0 * (sd / m).log10() - 5.0).abs() < 0.01);
        s.output.spread_db = 0.0;
        s.output.monitor = Monitor::Left;
        t.set(s);
        let y = run(&mut t, 10, |_| [0.6, 0.3]);
        assert!((y[9][0] - 0.6).abs() < 1e-5 && y[9][1] == 0.0);
        s.output.monitor = Monitor::Side;
        t.set(s);
        let y = run(&mut t, 10, |_| [0.6, 0.2]);
        assert!((y[9][0] - 0.2).abs() < 1e-5 && (y[9][1] - 0.2).abs() < 1e-5);
    }
}
