//! The Guild Series dual-stage tube saturator.
//!
//! Signal flow, per channel:
//!
//! Sensitivity -> Bass Relief cut -> Tone Pre -> [oversampled: Beauty -> Beast -> Transformer]
//! -> Bass Relief restore -> 1 / Sensitivity -> Tone Post -> Mix with the dry signal -> Out
//!
//! - **Beauty** is a triode-like stage biased off center: its curve is lopsided, so it adds
//!   mostly even harmonics.
//! - **Beast** is a balanced stage that adds mostly odd harmonics. Type A rounds off gently
//!   (strong low-order harmonics that fall away quickly); Type B has a much harder knee and a
//!   slight bias (a denser, brighter spread of upper harmonics with a little even content).
//! - Both stages sag: a fast envelope of how far the stage is driven lowers its gain on loud
//!   passages, the "tube compression". Each stage is level-matched at the reference level
//!   ([`crate::REFERENCE_DBFS`] RMS), so its knob changes the color more than the loudness.
//! - The **Transformer** adds the color that is present even with both knobs at 0: a gentle
//!   squeeze of peaks, a little even-order bend and core saturation of the low end. Switching
//!   it off (with both knobs at 0) leaves the engine clean.
//! - **Bass Relief** cuts the lows (a 350 Hz shelf) ahead of the tubes and restores them with
//!   the exact inverse shelf afterwards, so the bass keeps its level but distorts less.
//! - **Sensitivity** sets the level into the tubes and is undone at the end of the chain, so it
//!   changes how hard they work, not the output level.
//! - The **THD** reading compares the Beauty/Beast output with the best-fitting scaled copy of
//!   their input; what's left over is the distortion they add (harmonics and the sag's
//!   modulation), relative to what's left of the original.
//! - The tubes run oversampled (1x to 8x, at most 384 kHz inside), which adds the oversampler's
//!   latency ([`latency_for`]); the dry path is delayed to match.

use crate::db_to_gain;
use crate::florence::{high_shelf, low_shelf};
use craft_dsp::dsp::{DcBlocker, DelayLine};
use craft_dsp::filter::{Biquad, BiquadState};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};

pub const SENSITIVITY_RANGE_DB: f32 = 12.0;
pub const RELIEF_HZ: f64 = 350.0;
/// The shelf cut at Bass Relief 100.
pub const RELIEF_MAX_DB: f32 = 18.0;
pub const TONE_HZ: f64 = 10_000.0;
pub const TONE_RANGE_DB: f32 = 9.0;
pub const OUT_RANGE_DB: f32 = 18.0;

/// The Sensitivity light, by peak level into the tubes (dBFS): off below green, then green,
/// yellow and red from these levels up.
pub const LED_GREEN_DB: f32 = -40.0;
pub const LED_YELLOW_DB: f32 = -18.0;
pub const LED_RED_DB: f32 = -3.0;

/// Up to 8x (three 2x stages), and never above this rate inside.
pub const MAX_STAGES: usize = 3;
const MAX_INTERNAL_RATE: f32 = 384_000.0;

/// Gain into the curves (whose knees sit around 1.0) at knob 0 and 10, in dB. The reference
/// level peaks at -15 dBFS, so the low end of each knob stays gentle.
const BEAUTY_DRIVE_DB: (f32, f32) = (-12.0, 24.0);
const BEAST_DRIVE_DB: (f32, f32) = (-12.0, 36.0);
/// Where the Beauty curve's lower half levels off (its upper half flattens at 1), its bias and
/// the bias's tanh.
const BEAUTY_CUTOFF: f32 = 3.0;
const BEAUTY_BIAS: f32 = 0.3;
const BEAUTY_BIAS_TANH: f32 = 0.291_313;
/// Bias and knee hardness of Beast Type B.
const TYPE_B_BIAS: f32 = 0.05;
const TYPE_B_KNEE: f32 = 4.0;
/// How much each stage sags once it's driven past the knee.
const BEAUTY_SAG: f32 = 0.12;
const BEAST_SAG: f32 = 0.2;
const SAG_ATTACK_MS: f32 = 3.0;
const SAG_RELEASE_MS: f32 = 90.0;
/// Transformer: core saturation of the lows below about 100 Hz, even-order bend and peak
/// squeeze.
const FLUX_HZ: f32 = 100.0;
const FLUX_DRIVE: f32 = 1.5;
const TRANSFORMER_EVEN: f32 = 0.03;
const TRANSFORMER_SQUEEZE: f32 = 0.7;
const THD_MS: f32 = 80.0;
/// Level-matching tables cover drives from TABLE_MIN_DB in 1 dB steps.
const TABLE_MIN_DB: f32 = -24.0;
const TABLE_LEN: usize = 73;
type Table = [f32; TABLE_LEN];

/// The usable number of 2x stages at a sample rate for a requested number.
pub fn stages_for(requested: usize, sample_rate: f32) -> usize {
    let mut stages = requested.min(MAX_STAGES);
    while stages > 0 && sample_rate * (1 << stages) as f32 > MAX_INTERNAL_RATE * 1.001 {
        stages -= 1;
    }
    stages
}

/// The latency (samples) for a requested number of 2x stages at a sample rate.
pub fn latency_for(requested: usize, sample_rate: f32) -> usize {
    latency_for_stages(stages_for(requested, sample_rate))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TubesSettings {
    pub sensitivity_db: f32,
    /// 0..10
    pub beauty: f32,
    /// 0..10
    pub beast: f32,
    /// Beast Type B (else Type A).
    pub type_b: bool,
    /// 0..100
    pub bass_relief: f32,
    pub transformer: bool,
    pub tone_pre_db: f32,
    pub tone_post_db: f32,
    /// Wet share, 0..100 %.
    pub mix: f32,
    pub out_db: f32,
    /// Requested 2x oversampling stages (0 = off, 3 = 8x).
    pub upsample: usize,
}

impl Default for TubesSettings {
    fn default() -> Self {
        Self { sensitivity_db: 0.0, beauty: 0.0, beast: 0.0, type_b: false, bass_relief: 0.0, transformer: true, tone_pre_db: 0.0, tone_post_db: 0.0, mix: 100.0, out_db: 0.0, upsample: 1 }
    }
}

/// Peaks over a block.
#[derive(Debug, Clone, Copy, Default)]
pub struct TubesMeters {
    /// Peak level into the tubes (after Sensitivity), linear.
    pub input: f32,
    /// Output peak, linear.
    pub output: f32,
}

// --- Curves -------------------------------------------------------------------------------------

/// A triode: the top flattens soon (grid current), the bottom only much later (cutoff).
#[inline]
fn triode(u: f32) -> f32 {
    if u >= 0.0 {
        u.tanh()
    } else {
        BEAUTY_CUTOFF * (u / BEAUTY_CUTOFF).tanh()
    }
}

/// The triode biased toward its top, so even quiet signals see a curved (even-harmonic)
/// response and loud ones stay lopsided however hard they're driven. Zero and slope 1 at the
/// origin.
#[inline]
fn beauty_curve(x: f32) -> f32 {
    const T: f32 = BEAUTY_BIAS_TANH;
    (triode(x + BEAUTY_BIAS) - T) / (1.0 - T * T)
}

/// Balanced and round: strong 3rd harmonic, the upper ones falling away quickly.
#[inline]
fn type_a_curve(x: f32) -> f32 {
    x.tanh()
}

#[inline]
fn hard_knee(x: f32) -> f32 {
    x / (1.0 + x.abs().powf(TYPE_B_KNEE)).powf(1.0 / TYPE_B_KNEE)
}

/// A hard knee with a slight bias: dense upper odd harmonics and a touch of even ones.
#[inline]
fn type_b_curve(x: f32) -> f32 {
    let slope = (1.0 + TYPE_B_BIAS.powf(TYPE_B_KNEE)).powf(-1.0 - 1.0 / TYPE_B_KNEE);
    (hard_knee(x + TYPE_B_BIAS) - hard_knee(TYPE_B_BIAS)) / slope
}

/// For drives from TABLE_MIN_DB in 1 dB steps: the gain that brings a sine at the reference
/// level back to its own RMS level (ignoring DC) after the curve.
fn makeup_table(curve: fn(f32) -> f32) -> Table {
    let peak = db_to_gain(crate::REFERENCE_DBFS) * std::f32::consts::SQRT_2;
    std::array::from_fn(|i| {
        let d = db_to_gain(TABLE_MIN_DB + i as f32);
        let n = 512;
        let x: Vec<f32> = (0..n).map(|i| peak * (std::f32::consts::TAU * i as f32 / n as f32).sin()).collect();
        let y: Vec<f32> = x.iter().map(|&v| curve(d * v)).collect();
        let mean = y.iter().sum::<f32>() / n as f32;
        let rms_in = (x.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt();
        let rms_out = (y.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n as f32).sqrt();
        rms_in / rms_out.max(1e-12)
    })
}

fn lookup(table: &Table, db: f32) -> f32 {
    let p = (db - TABLE_MIN_DB).clamp(0.0, (TABLE_LEN - 1) as f32);
    let i = (p as usize).min(TABLE_LEN - 2);
    table[i] + (table[i + 1] - table[i]) * (p - i as f32)
}

fn one_pole(ms: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (ms * 0.001 * rate)).exp()
}

// --- Stages -------------------------------------------------------------------------------------

/// One saturating stage of one channel.
#[derive(Debug, Clone, Copy)]
struct Stage {
    /// Linear drive into the curve, gain after it, and the share of the stage in the signal
    /// (fades the stage in over the first step of its knob).
    drive: f32,
    gain: f32,
    weight: f32,
    sag: f32,
    env: f32,
    attack: f32,
    release: f32,
}

impl Stage {
    fn new(sag: f32) -> Self {
        Self { drive: 1.0, gain: 1.0, weight: 0.0, sag, env: 0.0, attack: 1.0, release: 1.0 }
    }

    fn set_rate(&mut self, rate: f32) {
        self.attack = one_pole(SAG_ATTACK_MS, rate);
        self.release = one_pole(SAG_RELEASE_MS, rate);
    }

    /// `knob` 0..10, `range` the drive at 0 and 10.
    fn set(&mut self, knob: f32, range: (f32, f32), table: &Table) {
        let k = knob.clamp(0.0, 10.0);
        let db = range.0 + (range.1 - range.0) * k / 10.0;
        self.drive = db_to_gain(db);
        self.gain = lookup(table, db);
        let t = k.min(1.0);
        self.weight = t * t * (3.0 - 2.0 * t);
        if self.weight == 0.0 {
            self.env = 0.0;
        }
    }

    #[inline]
    fn process(&mut self, x: f32, curve: fn(f32) -> f32) -> f32 {
        if self.weight == 0.0 {
            return x;
        }
        let level = (self.drive * x).abs();
        let c = if level > self.env { self.attack } else { self.release };
        self.env += (level - self.env) * c;
        let sag = 1.0 + self.sag * (self.env - 0.5).max(0.0);
        // The gain after the curve is set for the full drive, so a sagging stage comes out
        // quieter (compresses) rather than louder
        let y = curve(self.drive / sag * x) * self.gain;
        x + self.weight * (y - x)
    }

    fn reset(&mut self) {
        self.env = 0.0;
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Transformer {
    low: f32,
    coef: f32,
}

impl Transformer {
    fn set_rate(&mut self, rate: f32) {
        self.coef = 1.0 - (-std::f32::consts::TAU * FLUX_HZ / rate).exp();
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.low += (x - self.low) * self.coef;
        let core = x - self.low + (self.low * FLUX_DRIVE).tanh() / FLUX_DRIVE;
        let bent = core + TRANSFORMER_EVEN * core * core;
        (bent * TRANSFORMER_SQUEEZE).tanh() / TRANSFORMER_SQUEEZE
    }

    fn reset(&mut self) {
        self.low = 0.0;
    }
}

/// Running statistics of a stage pair's input and output, for the THD reading.
#[derive(Debug, Clone, Copy, Default)]
struct Thd {
    mx: f64,
    my: f64,
    xx: f64,
    xy: f64,
    yy: f64,
    k: f64,
}

impl Thd {
    #[inline]
    fn push(&mut self, x: f32, y: f32) {
        let (x, y, k) = (x as f64, y as f64, self.k);
        self.mx += (x - self.mx) * k;
        self.my += (y - self.my) * k;
        self.xx += (x * x - self.xx) * k;
        self.xy += (x * y - self.xy) * k;
        self.yy += (y * y - self.yy) * k;
    }

    /// Distortion relative to the undistorted part (0.01 = 1 %).
    fn value(&self) -> f32 {
        let var_x = self.xx - self.mx * self.mx;
        let var_y = self.yy - self.my * self.my;
        if var_x < 1e-10 || var_y < 1e-10 {
            return 0.0;
        }
        let cov = self.xy - self.mx * self.my;
        let fundamental = cov * cov / var_x;
        let rest = (var_y - fundamental).max(0.0);
        (rest / fundamental.max(1e-20)).sqrt() as f32
    }

    fn reset(&mut self) {
        let k = self.k;
        *self = Self { k, ..Self::default() };
    }
}

/// A shelf (or any biquad) on both channels that is skipped while it's flat.
#[derive(Debug, Clone, Copy)]
struct Shelf {
    coefs: Biquad,
    states: [BiquadState; 2],
    db: f32,
}

impl Shelf {
    fn new() -> Self {
        Self { coefs: Biquad::IDENTITY, states: Default::default(), db: 0.0 }
    }

    fn set(&mut self, db: f32, design: impl Fn(f64) -> Biquad) {
        let db = if db.abs() < 0.01 { 0.0 } else { db };
        if db == self.db {
            return;
        }
        if self.db == 0.0 {
            self.states.iter_mut().for_each(BiquadState::reset);
        }
        self.db = db;
        self.coefs = if db == 0.0 { Biquad::IDENTITY } else { design(db as f64) };
    }

    #[inline]
    fn process(&mut self, c: usize, x: f64) -> f64 {
        if self.db == 0.0 {
            x
        } else {
            self.states[c].process(&self.coefs, x)
        }
    }

    fn reset(&mut self) {
        self.states.iter_mut().for_each(BiquadState::reset);
    }
}

// --- The engine ---------------------------------------------------------------------------------

pub struct Tubes {
    sr: f32,
    stages: usize,
    os: [Oversampler; 2],
    beauty: [Stage; 2],
    beast: [Stage; 2],
    type_b: bool,
    transformer_on: bool,
    transformer: [Transformer; 2],
    dc: [DcBlocker; 2],
    thd: [Thd; 2],
    relief_cut: Shelf,
    relief_restore: Shelf,
    tone_pre: Shelf,
    tone_post: Shelf,
    sensitivity: f32,
    mix: f32,
    out: f32,
    dry: [DelayLine; 2],
    last_dry: [f32; 2],
    beauty_table: Table,
    type_a_table: Table,
    type_b_table: Table,
}

impl Tubes {
    pub fn new(sample_rate: f32) -> Self {
        let mut t = Self {
            sr: sample_rate,
            stages: usize::MAX,
            os: Default::default(),
            beauty: [Stage::new(BEAUTY_SAG); 2],
            beast: [Stage::new(BEAST_SAG); 2],
            type_b: false,
            transformer_on: true,
            transformer: Default::default(),
            dc: [DcBlocker::new(0.999); 2],
            thd: Default::default(),
            relief_cut: Shelf::new(),
            relief_restore: Shelf::new(),
            tone_pre: Shelf::new(),
            tone_post: Shelf::new(),
            sensitivity: 1.0,
            mix: 1.0,
            out: 1.0,
            dry: [DelayLine::new(64), DelayLine::new(64)],
            last_dry: [0.0; 2],
            beauty_table: makeup_table(beauty_curve),
            type_a_table: makeup_table(type_a_curve),
            type_b_table: makeup_table(type_b_curve),
        };
        t.set_stages(1);
        t
    }

    fn set_stages(&mut self, requested: usize) {
        let stages = stages_for(requested, self.sr);
        if stages == self.stages {
            return;
        }
        self.stages = stages;
        let rate = self.sr * (1 << stages) as f32;
        for c in 0..2 {
            self.os[c].set_stages(stages);
            self.beauty[c].set_rate(rate);
            self.beast[c].set_rate(rate);
            self.transformer[c].set_rate(rate);
            // About 3 Hz
            self.dc[c] = DcBlocker::new((-std::f32::consts::TAU * 3.0 / rate).exp());
            self.thd[c].k = one_pole(THD_MS, rate) as f64;
            self.thd[c].reset();
            self.dry[c].set_delay(latency_for_stages(stages));
        }
    }

    /// The current latency in samples.
    pub fn latency(&self) -> usize {
        latency_for_stages(self.stages)
    }

    /// The oversampling factor in use (1, 2, 4 or 8).
    pub fn factor(&self) -> usize {
        1 << self.stages
    }

    /// Applies new settings (call once per block). Returns the latency, which changes with the
    /// oversampling.
    pub fn set(&mut self, s: &TubesSettings) -> usize {
        self.set_stages(s.upsample);
        let sr = self.sr as f64;
        self.sensitivity = db_to_gain(s.sensitivity_db.clamp(-SENSITIVITY_RANGE_DB, SENSITIVITY_RANGE_DB));
        self.out = db_to_gain(s.out_db);
        self.mix = (s.mix / 100.0).clamp(0.0, 1.0);
        let relief = RELIEF_MAX_DB * (s.bass_relief / 100.0).clamp(0.0, 1.0);
        let q = std::f64::consts::FRAC_1_SQRT_2;
        self.relief_cut.set(-relief, |g| low_shelf(RELIEF_HZ, g, q, sr));
        self.relief_restore.set(relief, |g| low_shelf(RELIEF_HZ, g, q, sr));
        self.tone_pre.set(s.tone_pre_db, |g| high_shelf(TONE_HZ, g, q, sr));
        self.tone_post.set(s.tone_post_db, |g| high_shelf(TONE_HZ, g, q, sr));
        self.type_b = s.type_b;
        if s.transformer && !self.transformer_on {
            self.transformer.iter_mut().for_each(Transformer::reset);
        }
        self.transformer_on = s.transformer;
        let beast_table = if s.type_b { &self.type_b_table } else { &self.type_a_table };
        for c in 0..2 {
            self.beauty[c].set(s.beauty, BEAUTY_DRIVE_DB, &self.beauty_table);
            self.beast[c].set(s.beast, BEAST_DRIVE_DB, beast_table);
        }
        self.latency()
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.os[c].reset();
            self.beauty[c].reset();
            self.beast[c].reset();
            self.transformer[c].reset();
            self.dc[c].reset();
            self.thd[c].reset();
            self.dry[c].reset();
        }
        self.last_dry = [0.0; 2];
        for f in [&mut self.relief_cut, &mut self.relief_restore, &mut self.tone_pre, &mut self.tone_post] {
            f.reset();
        }
    }

    /// The distortion the Beauty and Beast stages are adding (0.01 = 1 %), the larger of the
    /// two channels.
    pub fn thd(&self) -> f32 {
        self.thd[0].value().max(self.thd[1].value())
    }

    /// The input sample from [`Tubes::latency`] samples ago (lined up with the output, for a
    /// bypass crossfade).
    pub fn last_dry(&self) -> [f32; 2] {
        self.last_dry
    }

    /// Processes one sample frame; only the first `channels` (1 or 2) are used.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels: usize, meters: &mut TubesMeters) -> [f32; 2] {
        let curve = if self.type_b { type_b_curve } else { type_a_curve };
        let mut out = [0.0; 2];
        for c in 0..channels.min(2) {
            let dry = self.dry[c].process(x[c]);
            self.last_dry[c] = dry;
            let mut v = (x[c] * self.sensitivity) as f64;
            meters.input = meters.input.max(v.abs() as f32);
            v = self.relief_cut.process(c, v);
            v = self.tone_pre.process(c, v);

            let (beauty, beast, transformer, dc, thd) = (&mut self.beauty[c], &mut self.beast[c], &mut self.transformer[c], &mut self.dc[c], &mut self.thd[c]);
            for s in self.os[c].upsample(v as f32).iter_mut() {
                let a = *s;
                let y = beast.process(beauty.process(a, beauty_curve), curve);
                thd.push(a, y);
                let y = if self.transformer_on { transformer.process(y) } else { y };
                *s = dc.process(y);
            }
            let mut w = self.os[c].downsample() as f64;

            w = self.relief_restore.process(c, w);
            w = self.tone_post.process(c, w) / self.sensitivity as f64;
            let y = (w as f32 * self.mix + dry * (1.0 - self.mix)) * self.out;
            meters.output = meters.output.max(y.abs());
            out[c] = y;
        }
        out
    }
}

// --- The single-stage box -----------------------------------------------------------------------

/// Sensitivity switch positions of [`MiniTube`] (dB into the tube, undone at the output).
pub const MINI_SENSITIVITY_DB: [f32; 3] = [-6.0, 0.0, 6.0];
/// Drive into the triode at knob 0 and 10 (dB). The bottom of the range still bends the curve a
/// little, so the box is never completely clean.
const MINI_DRIVE_DB: (f32, f32) = (-6.0, 30.0);
/// How much of the level-matching gain is applied: below 1, more drive comes out louder, as it
/// does through a real tube stage.
const MINI_MAKEUP_SHARE: f32 = 0.75;
const MINI_SAG: f32 = 0.18;
/// The cathode follower after the triode only rounds off the very top, the ragged edge of a
/// fully driven stage.
const FOLLOWER_HEADROOM: f32 = 0.5;
/// Fixed 2x oversampling.
const MINI_STAGES: usize = 1;
/// The plugin latency (the oversampler's).
pub const MINI_LATENCY: usize = 31;

#[inline]
fn follower(x: f32) -> f32 {
    (x * FOLLOWER_HEADROOM).tanh() / FOLLOWER_HEADROOM
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MiniTubeSettings {
    /// 0 = Soft, 1 = Normal, 2 = High.
    pub sensitivity: usize,
    /// 0..10
    pub drive: f32,
    pub out_db: f32,
}

impl Default for MiniTubeSettings {
    fn default() -> Self {
        Self { sensitivity: 1, drive: 3.0, out_db: 0.0 }
    }
}

/// A one-knob tube stage: a biased triode (mostly even harmonics, odd ones joining as it is
/// driven to its limits) into a cathode follower and a transformer, always in circuit, 2x
/// oversampled. Unlike [`Tubes`], Drive isn't level-matched: more drive is louder.
pub struct MiniTube {
    os: [Oversampler; 2],
    triode: [Stage; 2],
    transformer: [Transformer; 2],
    dc: [DcBlocker; 2],
    thd: [Thd; 2],
    sensitivity: f32,
    out: f32,
    dry: [DelayLine; 2],
    last_dry: [f32; 2],
    table: Table,
}

impl MiniTube {
    pub fn new(sample_rate: f32) -> Self {
        debug_assert_eq!(latency_for_stages(MINI_STAGES), MINI_LATENCY);
        let rate = sample_rate * (1 << MINI_STAGES) as f32;
        let mut t = Self {
            os: Default::default(),
            triode: [Stage::new(MINI_SAG); 2],
            transformer: Default::default(),
            dc: [DcBlocker::new((-std::f32::consts::TAU * 3.0 / rate).exp()); 2],
            thd: Default::default(),
            sensitivity: 1.0,
            out: 1.0,
            dry: [DelayLine::new(64), DelayLine::new(64)],
            last_dry: [0.0; 2],
            table: makeup_table(beauty_curve),
        };
        for c in 0..2 {
            t.os[c].set_stages(MINI_STAGES);
            t.triode[c].set_rate(rate);
            t.transformer[c].set_rate(rate);
            t.thd[c].k = one_pole(THD_MS, rate) as f64;
            t.dry[c].set_delay(MINI_LATENCY);
        }
        t.set(&MiniTubeSettings::default());
        t
    }

    pub fn latency(&self) -> usize {
        MINI_LATENCY
    }

    pub fn set(&mut self, s: &MiniTubeSettings) {
        self.sensitivity = db_to_gain(MINI_SENSITIVITY_DB[s.sensitivity.min(2)]);
        self.out = db_to_gain(s.out_db);
        let k = s.drive.clamp(0.0, 10.0) / 10.0;
        let db = MINI_DRIVE_DB.0 + (MINI_DRIVE_DB.1 - MINI_DRIVE_DB.0) * k;
        let gain = lookup(&self.table, db).powf(MINI_MAKEUP_SHARE);
        for st in &mut self.triode {
            st.drive = db_to_gain(db);
            st.gain = gain;
            st.weight = 1.0;
        }
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.os[c].reset();
            self.triode[c].reset();
            self.transformer[c].reset();
            self.dc[c].reset();
            self.thd[c].reset();
            self.dry[c].reset();
        }
        self.last_dry = [0.0; 2];
    }

    /// The distortion the tube is adding (0.01 = 1 %), the larger of the two channels.
    pub fn thd(&self) -> f32 {
        self.thd[0].value().max(self.thd[1].value())
    }

    /// The input sample lined up with the output (for a bypass crossfade).
    pub fn last_dry(&self) -> [f32; 2] {
        self.last_dry
    }

    /// Processes one sample frame; only the first `channels` (1 or 2) are used. `meters.input`
    /// is the level after the Sensitivity switch.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels: usize, meters: &mut TubesMeters) -> [f32; 2] {
        let mut out = [0.0; 2];
        for c in 0..channels.min(2) {
            self.last_dry[c] = self.dry[c].process(x[c]);
            let v = x[c] * self.sensitivity;
            meters.input = meters.input.max(v.abs());
            let (triode, transformer, dc, thd) = (&mut self.triode[c], &mut self.transformer[c], &mut self.dc[c], &mut self.thd[c]);
            for s in self.os[c].upsample(v).iter_mut() {
                let a = *s;
                let y = follower(triode.process(a, beauty_curve));
                thd.push(a, y);
                *s = dc.process(transformer.process(y));
            }
            let y = self.os[c].downsample() / self.sensitivity * self.out;
            meters.output = meters.output.max(y.abs());
            out[c] = y;
        }
        out
    }
}

#[cfg(test)]
mod mini_tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;
    const REF_PEAK: f32 = 0.178;

    fn run(s: &MiniTubeSettings, peak: f32) -> (Vec<f32>, MiniTube) {
        let mut t = MiniTube::new(SR);
        t.set(s);
        let mut m = TubesMeters::default();
        let y = (0..19200).map(|i| t.process([peak * (TAU * 500.0 * i as f32 / SR).sin(); 2], 1, &mut m)[0]).collect();
        (y, t)
    }

    fn rms(y: &[f32]) -> f32 {
        let tail = &y[y.len() / 2..];
        (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt()
    }

    fn harmonic(y: &[f32], h: usize) -> f32 {
        let tail = &y[y.len() / 2..];
        let w = TAU * 500.0 * h as f32 / SR;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in tail.iter().enumerate() {
            re += (*v * (w * i as f32).cos()) as f64;
            im += (*v * (w * i as f32).sin()) as f64;
        }
        (2.0 * (re * re + im * im).sqrt() / tail.len() as f64) as f32
    }

    #[test]
    fn never_quite_clean_and_ragged_at_the_top() {
        let thd = |drive| run(&MiniTubeSettings { drive, ..Default::default() }, REF_PEAK).1.thd();
        let (lo, mid, hi) = (thd(0.0), thd(5.0), thd(10.0));
        assert!(lo > 0.001 && lo < 0.02, "drive 0: {lo}");
        assert!(lo < mid && mid < hi && hi > 0.2, "{lo} {mid} {hi}");
    }

    #[test]
    fn gentle_settings_lean_even_and_full_drive_adds_odd() {
        let (y, _) = run(&MiniTubeSettings { drive: 3.0, ..Default::default() }, REF_PEAK);
        assert!(harmonic(&y, 2) > 2.0 * harmonic(&y, 3), "h2 {} h3 {}", harmonic(&y, 2), harmonic(&y, 3));
        let (y, _) = run(&MiniTubeSettings { drive: 10.0, ..Default::default() }, REF_PEAK);
        assert!(harmonic(&y, 3) > 0.05 * harmonic(&y, 1), "h3 {} h1 {}", harmonic(&y, 3), harmonic(&y, 1));
    }

    #[test]
    fn more_drive_is_louder_but_not_wildly() {
        let level = |drive| rms(&run(&MiniTubeSettings { drive, ..Default::default() }, REF_PEAK).0);
        let db = 20.0 * (level(10.0) / level(0.0)).log10();
        assert!((3.0..12.0).contains(&db), "drive 0 -> 10: {db} dB");
    }

    #[test]
    fn sensitivity_changes_the_saturation_not_the_level_of_a_clean_signal() {
        // A quiet signal stays in the linear part of the curve, so only the compensation shows
        let level = |sensitivity| rms(&run(&MiniTubeSettings { sensitivity, drive: 2.0, ..Default::default() }, 0.002).0);
        let db = 20.0 * (level(2) / level(0)).log10();
        assert!(db.abs() < 0.1, "quiet level change {db} dB");
        let thd = |sensitivity| run(&MiniTubeSettings { sensitivity, drive: 5.0, ..Default::default() }, REF_PEAK).1.thd();
        assert!(thd(2) > 1.5 * thd(0), "THD soft {} high {}", thd(0), thd(2));
    }

    #[test]
    #[ignore]
    fn mini_calibration_report() {
        let base = rms(&run(&MiniTubeSettings { drive: 0.0, ..Default::default() }, REF_PEAK).0);
        for k in [0.0, 1.0, 2.0, 3.0, 5.0, 7.0, 10.0] {
            let (y, t) = run(&MiniTubeSettings { drive: k, ..Default::default() }, REF_PEAK);
            println!("drive {k}: THD {:.2} %, level {:+.1} dB, h2 {:.4} h3 {:.4}", 100.0 * t.thd(), 20.0 * (rms(&y) / base).log10(), harmonic(&y, 2), harmonic(&y, 3));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, peak: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| peak * (TAU * freq * i as f32 / SR).sin()).collect()
    }

    fn run(s: &TubesSettings, input: &[f32]) -> (Vec<f32>, Tubes) {
        let mut t = Tubes::new(SR);
        t.set(s);
        let mut m = TubesMeters::default();
        let out = input.iter().map(|&x| t.process([x, x], 1, &mut m)[0]).collect();
        (out, t)
    }

    /// Amplitude of harmonic `h` of `freq` over the second half of `y`.
    fn harmonic(y: &[f32], freq: f32, h: usize) -> f32 {
        let tail = &y[y.len() / 2..];
        let w = TAU * freq * h as f32 / SR;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in tail.iter().enumerate() {
            re += (*v * (w * i as f32).cos()) as f64;
            im += (*v * (w * i as f32).sin()) as f64;
        }
        (2.0 * (re * re + im * im).sqrt() / tail.len() as f64) as f32
    }

    fn rms(y: &[f32]) -> f32 {
        let tail = &y[y.len() / 2..];
        (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt()
    }

    fn clean() -> TubesSettings {
        TubesSettings { transformer: false, ..TubesSettings::default() }
    }

    const REF_PEAK: f32 = 0.178;

    #[test]
    fn clean_settings_pass_the_signal_with_the_reported_latency() {
        for up in 0..=3 {
            for relief in [0.0, 100.0] {
                let s = TubesSettings { upsample: up, bass_relief: relief, sensitivity_db: 7.0, ..clean() };
                let x = sine(200.0, 0.5, 9600);
                let (y, t) = run(&s, &x);
                let lat = t.latency();
                let err = (4800..9600).map(|i| (y[i] - x[i - lat]).abs()).fold(0.0f32, f32::max);
                assert!(err < 0.01, "upsample {up}, relief {relief}: latency {lat}, error {err}");
            }
        }
    }

    #[test]
    fn beauty_is_mostly_even_and_beast_mostly_odd() {
        let x = sine(500.0, REF_PEAK, 19200);
        let (y, _) = run(&TubesSettings { beauty: 6.0, ..clean() }, &x);
        let (h2, h3) = (harmonic(&y, 500.0, 2), harmonic(&y, 500.0, 3));
        assert!(h2 > 2.0 * h3 && h2 > 0.01 * REF_PEAK, "Beauty: h2 {h2}, h3 {h3}");
        for type_b in [false, true] {
            let (y, _) = run(&TubesSettings { beast: 6.0, type_b, ..clean() }, &x);
            let (h2, h3) = (harmonic(&y, 500.0, 2), harmonic(&y, 500.0, 3));
            assert!(h3 > 3.0 * h2 && h3 > 0.02 * REF_PEAK, "Beast {type_b}: h2 {h2}, h3 {h3}");
        }
    }

    #[test]
    fn type_b_has_more_upper_harmonics() {
        let x = sine(300.0, REF_PEAK, 19200);
        let upper = |type_b| {
            let (y, _) = run(&TubesSettings { beast: 4.0, type_b, ..clean() }, &x);
            (7..=11).step_by(2).map(|h| harmonic(&y, 300.0, h)).sum::<f32>() / harmonic(&y, 300.0, 3)
        };
        let (a, b) = (upper(false), upper(true));
        assert!(b > 1.5 * a, "upper/3rd: A {a}, B {b}");
    }

    #[test]
    fn knobs_change_color_more_than_level() {
        let x = sine(500.0, REF_PEAK, 19200);
        let base = rms(&run(&clean(), &x).0);
        for s in [TubesSettings { beauty: 10.0, ..clean() }, TubesSettings { beast: 10.0, ..clean() }, TubesSettings { beast: 10.0, type_b: true, ..clean() }] {
            let level = rms(&run(&s, &x).0);
            let db = 20.0 * (level / base).log10();
            assert!(db.abs() < 3.0, "{s:?}: {db} dB");
        }
    }

    #[test]
    fn sensitivity_drives_harder_without_getting_louder() {
        let x = sine(500.0, REF_PEAK, 19200);
        let at = |db| {
            let (y, t) = run(&TubesSettings { beauty: 5.0, beast: 3.0, sensitivity_db: db, ..TubesSettings::default() }, &x);
            (rms(&y), t.thd())
        };
        let (lo, hi) = (at(-12.0), at(12.0));
        assert!(hi.1 > 3.0 * lo.1, "THD {} -> {}", lo.1, hi.1);
        // 24 dB more drive: the tubes squeeze the hotter signal, but the compensation keeps the
        // output within a fraction of that
        let db = 20.0 * (hi.0 / lo.0).log10();
        assert!(db.abs() < 10.0, "level change {db} dB");
        // And with clean settings it's exact
        let clean_at = |db| rms(&run(&TubesSettings { sensitivity_db: db, ..clean() }, &x).0);
        let db = 20.0 * (clean_at(12.0) / clean_at(-12.0)).log10();
        assert!(db.abs() < 0.01, "clean level change {db} dB");
    }

    #[test]
    fn the_transformer_colors_even_at_zero() {
        let x = sine(60.0, 0.5, 48000);
        let (on, _) = run(&TubesSettings::default(), &x);
        let (off, _) = run(&clean(), &x);
        let rel = |y: &[f32]| (harmonic(y, 60.0, 2) + harmonic(y, 60.0, 3)) / harmonic(y, 60.0, 1);
        assert!(rel(&on) > 0.002, "transformer on: {}", rel(&on));
        assert!(rel(&off) < 1e-4, "transformer off: {}", rel(&off));
    }

    #[test]
    fn bass_relief_keeps_the_lows_cleaner() {
        let x = sine(80.0, 0.3, 48000);
        let dist = |relief| {
            let (y, _) = run(&TubesSettings { beast: 6.0, bass_relief: relief, ..clean() }, &x);
            (harmonic(&y, 80.0, 3) / harmonic(&y, 80.0, 1), harmonic(&y, 80.0, 1))
        };
        let (none, full) = (dist(0.0), dist(100.0));
        assert!(full.0 < 0.5 * none.0, "3rd harmonic: {} -> {}", none.0, full.0);
    }

    #[test]
    fn tone_shelves_lift_the_highs() {
        let x = sine(15_000.0, 0.05, 9600);
        let lift = |pre, post| rms(&run(&TubesSettings { tone_pre_db: pre, tone_post_db: post, ..clean() }, &x).0) / rms(&run(&clean(), &x).0);
        let pre = 20.0 * lift(9.0, 0.0).log10();
        let both = 20.0 * lift(9.0, -9.0).log10();
        assert!(pre > 5.0, "pre shelf {pre} dB");
        assert!(both.abs() < 0.2, "pre and post cancel: {both} dB");
    }

    #[test]
    fn thd_reads_zero_when_clean_and_rises_with_the_knobs() {
        let x = sine(500.0, REF_PEAK, 19200);
        let thd = |s: TubesSettings| run(&s, &x).1.thd();
        assert!(thd(clean()) < 1e-3, "{}", thd(clean()));
        let (a, b, c) = (thd(TubesSettings { beast: 2.0, ..clean() }), thd(TubesSettings { beast: 5.0, ..clean() }), thd(TubesSettings { beast: 10.0, ..clean() }));
        assert!(a < b && b < c && c > 0.1, "{a} {b} {c}");
    }

    #[test]
    fn mix_blends_with_the_aligned_dry_signal() {
        let x = sine(500.0, REF_PEAK, 19200);
        let (y, _) = run(&TubesSettings { beast: 10.0, mix: 0.0, upsample: 2, ..TubesSettings::default() }, &x);
        let (d, t) = run(&clean(), &x);
        let lat = t.latency();
        assert_eq!(lat, latency_for(1, SR));
        let lat2 = latency_for(2, SR);
        let err = (9600..19200).map(|i| (y[i] - x[i - lat2]).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-6, "dry error {err}");
        assert!(d.len() == y.len());
    }

    #[test]
    #[ignore]
    fn calibration_report() {
        let x = sine(500.0, REF_PEAK, 19200);
        let quiet = sine(500.0, REF_PEAK * 0.03, 19200);
        let base = rms(&run(&clean(), &x).0);
        for (name, f) in [("beauty", 0usize), ("beast A", 1), ("beast B", 2)] {
            for k in [0.0, 1.0, 2.0, 4.0, 6.0, 8.0, 10.0] {
                let s = match f {
                    0 => TubesSettings { beauty: k, ..TubesSettings::default() },
                    1 => TubesSettings { beast: k, ..TubesSettings::default() },
                    _ => TubesSettings { beast: k, type_b: true, ..TubesSettings::default() },
                };
                let (y, t) = run(&s, &x);
                let (yq, _) = run(&s, &quiet);
                println!("{name} {k}: THD {:.2} %, level {:+.1} dB, quiet gain {:+.1} dB", 100.0 * t.thd(), 20.0 * (rms(&y) / base).log10(), 20.0 * (rms(&yq) / (base * 0.03)).log10());
            }
        }
    }

    #[test]
    fn upsampling_is_capped_by_the_sample_rate() {
        assert_eq!(stages_for(3, 44_100.0), 3);
        assert_eq!(stages_for(3, 48_000.0), 3);
        assert_eq!(stages_for(3, 96_000.0), 2);
        assert_eq!(stages_for(3, 192_000.0), 1);
        assert_eq!(stages_for(1, 192_000.0), 1);
        assert_eq!(stages_for(0, 44_100.0), 0);
    }
}
