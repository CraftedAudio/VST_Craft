//! The Session Series channel strip: five reorderable modules and a master section.
//!
//! - **Pre**: high- and low-pass filters (6, 12, 18 or 24 dB/oct, resonance on the steeper
//!   ones), Thump (a wide low resonance) and Saturation (Odd, Even, Heavy or Crush), 4x
//!   oversampled and loudness-matched so the amount changes the color, not the level.
//! - **Gate**: gate (with a secondary close threshold) or 1:2 expander, floor, attack and
//!   release, side-chain high- and low-pass filters.
//! - **DS**: two dynamic bands. Each listens to its own frequency (low shelf, bell, narrow or
//!   high shelf detection) and turns that region down with the same shape when it stands out.
//!   The detection is half relative: a band that dominates the signal triggers sooner than the
//!   same band level inside a loud full-range signal, so de-essing follows the voice rather
//!   than the overall level.
//! - **EQ**: four bands. High and Low: resonant shelf, smooth shelf or parametric bell. Mid and
//!   Tone: wide, narrow or parametric bells; in Wide, Mid is one clean broad bell and Tone two
//!   overlapping bells a little apart (a narrower, smeared, coloring boost).
//! - **Comp**: VCA (feed-forward, peak sensing, hard knee), FET (feedback, peaky, adds odd
//!   harmonics with the reduction), Opt (feedback, averaging detector, slow program-dependent
//!   release with memory) or Soft (feed-forward, a 12 dB knee that starts at the threshold);
//!   side-chain low shelf, bell and high-pass; mix and output.
//!
//! Every module works in one of three stereo modes: Stereo (one detector for both sides),
//! Duo (left and right detected separately) or Mid/Side (mid and side processed and detected
//! separately). Each side has its own settings. The master section has input and output
//! gain with phase invert, a look-ahead brickwall limiter and the monitor modes.

use crate::florence::{band, high_pass1, high_pass2, high_shelf, low_pass1, low_pass2, low_shelf, peaking, response};
use crate::maximizer::{Limiter, LimiterSettings};
use crate::{coef, db_to_gain, gain_to_db};
use craft_dsp::filter::{Biquad, BiquadState};
use craft_dsp::oversampling::Oversampler;

/// Levels at or below this are treated as minus infinity (gate threshold, faders).
pub const MINUS_INF_DB: f32 = -90.0;
/// Ratios at or above this are infinity:1.
pub const RATIO_INF: f32 = 100.0;
/// Oversampling stages of the saturation (4x).
const SAT_STAGES: usize = 2;

// --- Common pieces --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StereoMode {
    #[default]
    Stereo,
    Duo,
    MidSide,
}

/// The five modules, in their default order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    Pre,
    Gate,
    Ds,
    Eq,
    Comp,
}

pub const MODULES: [Module; 5] = [Module::Pre, Module::Gate, Module::Ds, Module::Eq, Module::Comp];
/// The number of possible module orders.
pub const ORDERS: usize = 120;

/// The module order (indices into [`MODULES`]) for an order index (0 = the default order).
pub fn order_from_index(index: usize) -> [usize; 5] {
    // Without allocating: it runs on the audio thread
    let mut pool = [0, 1, 2, 3, 4];
    let mut len = 5;
    let mut rest = index % ORDERS;
    let mut out = [0; 5];
    let fact = [24, 6, 2, 1, 1];
    for (k, f) in fact.iter().enumerate() {
        let i = rest / f;
        rest %= f;
        out[k] = pool[i];
        pool.copy_within(i + 1..len, i);
        len -= 1;
    }
    out
}

/// The inverse of [`order_from_index`].
pub fn index_from_order(order: [usize; 5]) -> usize {
    let mut pool = [0, 1, 2, 3, 4];
    let mut len = 5;
    let fact = [24, 6, 2, 1, 1];
    let mut index = 0;
    for (k, m) in order.iter().enumerate() {
        let i = pool[..len].iter().position(|p| p == m).unwrap_or(0);
        index += i * fact[k];
        pool.copy_within(i + 1..len, i);
        len -= 1;
    }
    index
}

#[inline]
fn to_ms(x: [f32; 2]) -> [f32; 2] {
    [0.5 * (x[0] + x[1]), 0.5 * (x[0] - x[1])]
}

#[inline]
fn from_ms(x: [f32; 2]) -> [f32; 2] {
    [x[0] + x[1], x[0] - x[1]]
}

/// Up to four biquads in series.
#[derive(Debug, Clone, Copy)]
struct Cascade {
    b: [Biquad; 4],
    n: usize,
}

impl Cascade {
    const NONE: Self = Self { b: [Biquad::IDENTITY; 4], n: 0 };

    fn push(&mut self, b: Biquad) {
        if self.n < 4 {
            self.b[self.n] = b;
            self.n += 1;
        }
    }

    fn magnitude(&self, freq: f64, sr: f64) -> f64 {
        self.b[..self.n].iter().map(|b| response(b, freq, sr)).product()
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct CascadeState([BiquadState; 4]);

impl CascadeState {
    #[inline]
    fn run(&mut self, c: &Cascade, x: f32) -> f32 {
        let mut y = x as f64;
        for (b, s) in c.b[..c.n].iter().zip(self.0.iter_mut()) {
            y = s.process(b, y);
        }
        y as f32
    }
}

/// Where the side-chain signal of a dynamics module comes from for each side.
#[inline]
fn detector_inputs(mode: StereoMode, sc: [f32; 2]) -> [f32; 2] {
    match mode {
        StereoMode::Stereo => {
            let m = 0.5 * (sc[0] + sc[1]);
            [m, m]
        }
        _ => sc,
    }
}

// --- Pre ------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SatType {
    #[default]
    Odd,
    Even,
    Heavy,
    Crush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Slope {
    S6,
    #[default]
    S12,
    S18,
    S24,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreSide {
    pub sat_on: bool,
    pub sat_type: SatType,
    /// 0 .. 1.
    pub sat: f32,
    pub hp_on: bool,
    pub hp_freq: f32,
    pub hp_slope: Slope,
    /// 0.1 .. 4 (1 = maximally flat).
    pub hp_res: f32,
    pub lp_on: bool,
    pub lp_freq: f32,
    pub lp_slope: Slope,
    pub lp_res: f32,
    pub thump_on: bool,
    /// 2 or 4 dB.
    pub thump_db: f32,
}

impl Default for PreSide {
    fn default() -> Self {
        Self { sat_on: true, sat_type: SatType::Odd, sat: 0.0, hp_on: false, hp_freq: 20.0, hp_slope: Slope::S12, hp_res: 1.0, lp_on: false, lp_freq: 20_000.0, lp_slope: Slope::S12, lp_res: 1.0, thump_on: false, thump_db: 2.0 }
    }
}

/// A high- or low-pass filter of the given slope. Resonance scales the Q of the last section:
/// 1 is maximally flat, 0.1 droops into a soft knee, 4 peaks clearly at the corner.
fn cut_filter(high_pass: bool, freq: f32, slope: Slope, res: f32, sr: f64) -> Cascade {
    let f = freq as f64;
    let k = 0.7 + 0.3 * (res.clamp(0.1, 4.0) as f64).powf(1.6);
    let two = |q: f64| if high_pass { high_pass2(f, q, sr) } else { low_pass2(f, q, sr) };
    let one = || if high_pass { high_pass1(f, sr) } else { low_pass1(f, sr) };
    let mut c = Cascade::NONE;
    match slope {
        Slope::S6 => c.push(one()),
        Slope::S12 => c.push(two(std::f64::consts::FRAC_1_SQRT_2 * k)),
        Slope::S18 => {
            c.push(one());
            c.push(two(k));
        }
        Slope::S24 => {
            c.push(two(0.5412));
            c.push(two(1.3066 * k));
        }
    }
    c
}

/// Thump: a broad low resonance with a gentle dip above it, so it reads as body rather than EQ.
fn thump_filter(db: f32, sr: f64) -> Cascade {
    let mut c = Cascade::NONE;
    c.push(peaking(70.0, db as f64, 0.9, sr));
    c.push(peaking(190.0, -db as f64 / 3.0, 1.2, sr));
    c
}

/// The saturation curves, at the oversampled rate.
#[inline]
fn shape(kind: SatType, z: f32) -> f32 {
    match kind {
        SatType::Odd => z.tanh(),
        // A biased curve: strong second harmonic (the offset is removed afterwards)
        SatType::Even => (z + 0.6).tanh() - 0.6f32.tanh(),
        // A clipper with a rounded corner from 0.7 to full scale
        SatType::Heavy => {
            let a = z.abs();
            let y = if a < 0.7 {
                a
            } else if a < 1.3 {
                let t = a - 0.7;
                0.7 + t - t * t / 1.2
            } else {
                1.0
            };
            y.copysign(z)
        }
        // Pedal-style: asymmetric, the negative side clipping earlier
        SatType::Crush => {
            if z >= 0.0 {
                z.tanh()
            } else {
                0.75 * (z / 0.75).tanh()
            }
        }
    }
}

/// The drive into the curve for an amount (0 .. 1).
fn drive(kind: SatType, amount: f32) -> f32 {
    let a = amount.clamp(0.0, 1.0);
    match kind {
        SatType::Odd | SatType::Even => 0.25 * db_to_gain(30.0 * a),
        SatType::Heavy => db_to_gain(24.0 * a),
        SatType::Crush => db_to_gain(12.0 + 36.0 * a),
    }
}

#[derive(Clone, Default)]
struct PreChannel {
    filters: CascadeState,
    thump: CascadeState,
    os: Oversampler,
    /// Crush pre-emphasis and tone filter states (oversampled rate).
    emph: f32,
    tone: f32,
    /// DC blocker.
    x1: f32,
    y1: f32,
    /// Loudness matching: energies before and after, and the applied gain.
    in_ms: f32,
    out_ms: f32,
    gain: f32,
}

struct Pre {
    sr: f32,
    settings: [PreSide; 2],
    filters: [Cascade; 2],
    thump: [Cascade; 2],
    ch: [PreChannel; 2],
}

impl Pre {
    fn new(sr: f32) -> Self {
        let mut ch: [PreChannel; 2] = Default::default();
        for c in &mut ch {
            c.os.set_stages(SAT_STAGES);
            c.gain = 1.0;
        }
        let mut p = Self { sr, settings: [PreSide::default(); 2], filters: [Cascade::NONE; 2], thump: [Cascade::NONE; 2], ch };
        p.design();
        p
    }

    fn latency(&self) -> usize {
        self.ch[0].os.latency()
    }

    fn reset(&mut self) {
        for c in &mut self.ch {
            c.filters = Default::default();
            c.thump = Default::default();
            c.os.reset();
            c.emph = 0.0;
            c.tone = 0.0;
            c.x1 = 0.0;
            c.y1 = 0.0;
            c.in_ms = 0.0;
            c.out_ms = 0.0;
            c.gain = 1.0;
        }
    }

    fn set(&mut self, s: [PreSide; 2]) {
        if s != self.settings {
            self.settings = s;
            self.design();
        }
    }

    fn design(&mut self) {
        let sr = self.sr as f64;
        for k in 0..2 {
            let s = &self.settings[k];
            let mut c = Cascade::NONE;
            if s.hp_on {
                let h = cut_filter(true, s.hp_freq, s.hp_slope, s.hp_res, sr);
                h.b[..h.n].iter().for_each(|b| c.push(*b));
            }
            if s.lp_on {
                let l = cut_filter(false, s.lp_freq, s.lp_slope, s.lp_res, sr);
                l.b[..l.n].iter().for_each(|b| c.push(*b));
            }
            self.filters[k] = c;
            self.thump[k] = if s.thump_on { thump_filter(s.thump_db, sr) } else { Cascade::NONE };
        }
    }

    /// One frame (in the module's stereo domain). `on` false still runs the oversamplers, so
    /// the latency never changes.
    #[inline]
    fn process(&mut self, x: [f32; 2], on: bool) -> [f32; 2] {
        let mut y = [0.0; 2];
        let os_sr = self.sr * (1 << SAT_STAGES) as f32;
        let slow = coef(300.0, self.sr);
        let glide = coef(50.0, self.sr);
        for k in 0..2 {
            let s = self.settings[k];
            let c = &mut self.ch[k];
            let mut v = x[k];
            if on {
                v = c.filters.run(&self.filters[k], v);
                v = c.thump.run(&self.thump[k], v);
            }
            let sat = on && s.sat_on;
            let d = drive(s.sat_type, s.sat);
            let emph_c = 1.0 - (-std::f32::consts::TAU * 700.0 / os_sr).exp();
            let tone_c = 1.0 - (-std::f32::consts::TAU * 6000.0 / os_sr).exp();
            let pre = v;
            for z in c.os.upsample(v).iter_mut() {
                if sat {
                    let mut u = *z * d;
                    if s.sat_type == SatType::Crush {
                        // Pre-emphasis (+8 dB highs), the curve, then the tone filter
                        c.emph += (u - c.emph) * emph_c;
                        u += 1.5 * (u - c.emph);
                        let w = shape(SatType::Crush, u);
                        c.tone += (w - c.tone) * tone_c;
                        *z = c.tone;
                    } else {
                        *z = shape(s.sat_type, u);
                    }
                }
            }
            let mut out = c.os.downsample();
            if sat {
                // DC blocker, then match the loudness of what went in
                let b = out - c.x1 + (1.0 - std::f32::consts::TAU * 8.0 / self.sr) * c.y1;
                c.x1 = out;
                c.y1 = b;
                c.in_ms += (pre * pre - c.in_ms) * slow;
                c.out_ms += (b * b - c.out_ms) * slow;
                let target = if c.out_ms > 1e-12 { (c.in_ms / c.out_ms).sqrt().clamp(0.1, 4.0) } else { c.gain };
                c.gain += (target - c.gain) * glide;
                out = b * c.gain;
            }
            y[k] = out;
        }
        y
    }
}

// --- Gate -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateSide {
    pub expander: bool,
    /// dBFS; at or below [`MINUS_INF_DB`] the gate is open.
    pub threshold: f32,
    /// The most reduction, -60 .. 0 dB.
    pub floor: f32,
    /// Secondary close threshold (dBFS); 0 = close at the threshold. Only used below it.
    pub close: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// Side-chain filters (used when the module's filters are on).
    pub sc_hp: f32,
    pub sc_lp: f32,
}

impl Default for GateSide {
    fn default() -> Self {
        Self { expander: false, threshold: MINUS_INF_DB, floor: -60.0, close: 0.0, attack_ms: 1.0, release_ms: 150.0, sc_hp: 20.0, sc_lp: 15_000.0 }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct GateChannel {
    sc: CascadeState,
    env: f32,
    gain_db: f32,
    open: bool,
}

struct Gate {
    sr: f32,
    settings: [GateSide; 2],
    filters_on: bool,
    sc: [Cascade; 2],
    ch: [GateChannel; 2],
}

/// Below the threshold, how far the level must fall before the gate closes (no close
/// threshold set).
const GATE_HYSTERESIS_DB: f32 = 3.0;

impl Gate {
    fn new(sr: f32) -> Self {
        let mut g = Self { sr, settings: [GateSide::default(); 2], filters_on: false, sc: [Cascade::NONE; 2], ch: Default::default() };
        g.design();
        g
    }

    fn reset(&mut self) {
        self.ch = Default::default();
    }

    fn set(&mut self, s: [GateSide; 2], filters_on: bool) {
        if s != self.settings || filters_on != self.filters_on {
            self.settings = s;
            self.filters_on = filters_on;
            self.design();
        }
    }

    fn design(&mut self) {
        let sr = self.sr as f64;
        for k in 0..2 {
            let s = &self.settings[k];
            let mut c = Cascade::NONE;
            if self.filters_on {
                c.push(high_pass2(s.sc_hp as f64, std::f64::consts::FRAC_1_SQRT_2, sr));
                c.push(low_pass2(s.sc_lp as f64, std::f64::consts::FRAC_1_SQRT_2, sr));
            }
            self.sc[k] = c;
        }
    }

    /// Returns the output and the attenuation of each side (dB, positive) and the filtered
    /// side chain (for listening).
    #[inline]
    fn process(&mut self, x: [f32; 2], sc: [f32; 2], mode: StereoMode) -> ([f32; 2], [f32; 2], [f32; 2]) {
        let det = detector_inputs(mode, sc);
        let mut y = [0.0; 2];
        let mut atten = [0.0; 2];
        let mut listen = [0.0; 2];
        for k in 0..2 {
            let s = self.settings[k];
            let c = &mut self.ch[k];
            let v = c.sc.run(&self.sc[k], det[k]);
            listen[k] = v;
            let a = v.abs();
            c.env = if a > c.env { a } else { c.env + (a - c.env) * coef(8.0, self.sr) };
            let level = gain_to_db(c.env);
            let depth = -s.floor.clamp(-80.0, 0.0);
            let target = if s.threshold <= MINUS_INF_DB {
                0.0
            } else if s.expander {
                // 1:2 below the threshold with a 6 dB knee
                let under = s.threshold - level;
                let r = if under <= -3.0 { 0.0 } else if under >= 3.0 { under } else { (under + 3.0).powi(2) / 12.0 };
                r.min(depth)
            } else {
                let close = if s.close < -0.05 && s.close < s.threshold { s.close } else { s.threshold - GATE_HYSTERESIS_DB };
                if level > s.threshold {
                    c.open = true;
                } else if level < close {
                    c.open = false;
                }
                if c.open { 0.0 } else { depth }
            };
            let ms = if target < c.gain_db { s.attack_ms } else { s.release_ms };
            c.gain_db += (target - c.gain_db) * coef(ms.max(0.05), self.sr);
            atten[k] = c.gain_db;
            y[k] = x[k] * db_to_gain(-c.gain_db);
        }
        (y, atten, listen)
    }
}

// --- DS -------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DsShape {
    LowShelf,
    Bell,
    Notch,
    #[default]
    HighShelf,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DsBand {
    pub on: bool,
    pub shape: DsShape,
    pub freq: f32,
    /// -48 .. 0 dB.
    pub threshold: f32,
    pub listen: bool,
}

impl Default for DsBand {
    fn default() -> Self {
        Self { on: true, shape: DsShape::HighShelf, freq: 5000.0, threshold: 0.0, listen: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DsSide {
    pub bands: [DsBand; 2],
}

/// The most a DS band takes away, its ratio over the threshold and its timing.
const DS_MAX_DB: f32 = 18.0;
const DS_RATIO: f32 = 4.0;
const DS_ATTACK_MS: f32 = 1.0;
const DS_RELEASE_MS: f32 = 60.0;

#[derive(Debug, Clone, Copy, Default)]
struct DsChannel {
    det: [BiquadState; 2],
    apply: [BiquadState; 2],
    band_ms: [f32; 2],
    wide_ms: f32,
    gr: [f32; 2],
}

struct Ds {
    sr: f32,
    settings: [DsSide; 2],
    /// Detection and processing filters per side and band.
    det: [[Biquad; 2]; 2],
    apply: [[Biquad; 2]; 2],
    ch: [DsChannel; 2],
}

impl Ds {
    fn new(sr: f32) -> Self {
        let mut d = Self { sr, settings: [DsSide::default(); 2], det: [[Biquad::IDENTITY; 2]; 2], apply: [[Biquad::IDENTITY; 2]; 2], ch: Default::default() };
        d.design();
        d
    }

    fn reset(&mut self) {
        self.ch = Default::default();
    }

    fn set(&mut self, s: [DsSide; 2]) {
        if s != self.settings {
            self.settings = s;
            self.design();
        }
    }

    fn design(&mut self) {
        let sr = self.sr as f64;
        for k in 0..2 {
            for b in 0..2 {
                let s = self.settings[k].bands[b];
                let f = s.freq as f64;
                let (det, apply) = match s.shape {
                    DsShape::LowShelf => (low_pass2(f, std::f64::consts::FRAC_1_SQRT_2, sr), low_pass1(f, sr)),
                    DsShape::HighShelf => (high_pass2(f, std::f64::consts::FRAC_1_SQRT_2, sr), high_pass1(f, sr)),
                    DsShape::Bell => (band(f, 1.0, false, sr), band(f, 1.0, false, sr)),
                    DsShape::Notch => (band(f, 0.25, false, sr), band(f, 0.25, false, sr)),
                };
                self.det[k][b] = det;
                self.apply[k][b] = apply;
            }
        }
    }

    /// Returns the output, the reduction per band and side (dB) and the listen signal.
    #[inline]
    fn process(&mut self, x: [f32; 2], sc: [f32; 2], mode: StereoMode) -> ([f32; 2], [[f32; 2]; 2], Option<[f32; 2]>) {
        let det_in = detector_inputs(mode, sc);
        let mut y = x;
        let mut gr = [[0.0; 2]; 2];
        let mut listen: Option<[f32; 2]> = None;
        let (atk, rel, avg, wide) = (coef(DS_ATTACK_MS, self.sr), coef(DS_RELEASE_MS, self.sr), coef(5.0, self.sr), coef(20.0, self.sr));
        for k in 0..2 {
            let c = &mut self.ch[k];
            let v = det_in[k];
            c.wide_ms += (v * v - c.wide_ms) * wide;
            let wide_db = 10.0 * (c.wide_ms + 1e-20).log10() + 3.01;
            for b in 0..2 {
                let s = self.settings[k].bands[b];
                let d = c.det[b].process(&self.det[k][b], v as f64) as f32;
                if s.listen {
                    listen.get_or_insert([0.0; 2])[k] = d;
                }
                c.band_ms[b] += (d * d - c.band_ms[b]) * avg;
                let band_db = 10.0 * (c.band_ms[b] + 1e-20).log10() + 3.01;
                // Half relative: a band that stands out from the rest triggers sooner
                let level = band_db + 0.5 * (band_db - wide_db).min(0.0);
                let target = if s.on { crate::soft_knee(level - s.threshold, DS_RATIO, 6.0).min(DS_MAX_DB) } else { 0.0 };
                c.gr[b] += (target - c.gr[b]) * if target > c.gr[b] { atk } else { rel };
                gr[b][k] = c.gr[b];
                // Turn the region down: x + (g - 1) * region
                let region = c.apply[b].process(&self.apply[k][b], y[k] as f64) as f32;
                y[k] += (db_to_gain(-c.gr[b]) - 1.0) * region;
            }
        }
        (y, gr, listen)
    }
}

// --- EQ -------------------------------------------------------------------------------------

/// Filter types per band: High and Low 0 = resonant shelf, 1 = shelf, 2 = parametric; Mid and
/// Tone 0 = wide, 1 = narrow, 2 = parametric.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBand {
    pub on: bool,
    pub kind: u8,
    /// +/- 18 dB.
    pub gain: f32,
    pub freq: f32,
    /// 0.2 .. 10 (parametric only).
    pub q: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqSide {
    pub high: EqBand,
    pub mid: EqBand,
    pub tone: EqBand,
    pub low: EqBand,
}

impl Default for EqSide {
    fn default() -> Self {
        let b = |freq: f32| EqBand { on: true, kind: 1, gain: 0.0, freq, q: 1.0 };
        Self { high: b(8000.0), mid: EqBand { kind: 0, ..b(2000.0) }, tone: EqBand { kind: 0, ..b(500.0) }, low: b(100.0) }
    }
}

/// The bands of one side as filters.
fn eq_design(s: &EqSide, sr: f64) -> Cascade {
    let mut c = Cascade::NONE;
    let shelf = |b: &EqBand, high: bool, c: &mut Cascade| {
        if !b.on || b.gain.abs() < 1e-4 {
            return;
        }
        let (f, g, q) = (b.freq as f64, b.gain as f64, b.q.clamp(0.2, 10.0) as f64);
        c.push(match (b.kind, high) {
            (0, true) => high_shelf(f, g, 1.4, sr),
            (0, false) => low_shelf(f, g, 1.4, sr),
            (1, true) => high_shelf(f, g, 0.6, sr),
            (1, false) => low_shelf(f, g, 0.6, sr),
            _ => peaking(f, g, q, sr),
        });
    };
    let bell = |b: &EqBand, tone: bool, c: &mut Cascade| {
        if !b.on || b.gain.abs() < 1e-4 {
            return;
        }
        let (f, g, q) = (b.freq as f64, b.gain as f64, b.q.clamp(0.2, 10.0) as f64);
        match b.kind {
            0 if tone => {
                // Two overlapping bells a little apart: narrower than Mid, smeared on top
                c.push(peaking(f / 1.15, g / 2.0, 1.1, sr));
                c.push(peaking(f * 1.15, g / 2.0, 1.1, sr));
            }
            0 => c.push(peaking(f, g, 0.55, sr)),
            1 => c.push(peaking(f, g, 2.2, sr)),
            _ => c.push(peaking(f, g, q, sr)),
        }
    };
    shelf(&s.low, false, &mut c);
    bell(&s.tone, true, &mut c);
    bell(&s.mid, false, &mut c);
    shelf(&s.high, true, &mut c);
    c
}

/// The magnitude of an EQ side at `freq` (for displays).
pub fn eq_magnitude(s: &EqSide, freq: f64, sr: f64) -> f64 {
    eq_design(s, sr).magnitude(freq, sr)
}

/// The magnitude of Pre's filters and thump for one side at `freq` (for displays).
pub fn pre_magnitude(s: &PreSide, freq: f64, sr: f64) -> f64 {
    let mut m = 1.0;
    if s.hp_on {
        m *= cut_filter(true, s.hp_freq, s.hp_slope, s.hp_res, sr).magnitude(freq, sr);
    }
    if s.lp_on {
        m *= cut_filter(false, s.lp_freq, s.lp_slope, s.lp_res, sr).magnitude(freq, sr);
    }
    if s.thump_on {
        m *= thump_filter(s.thump_db, sr).magnitude(freq, sr);
    }
    m
}

struct Eq {
    sr: f32,
    settings: [EqSide; 2],
    filters: [Cascade; 2],
    ch: [CascadeState; 2],
}

impl Eq {
    fn new(sr: f32) -> Self {
        let mut e = Self { sr, settings: [EqSide::default(); 2], filters: [Cascade::NONE; 2], ch: Default::default() };
        e.design();
        e
    }

    fn reset(&mut self) {
        self.ch = Default::default();
    }

    fn set(&mut self, s: [EqSide; 2]) {
        if s != self.settings {
            self.settings = s;
            self.design();
        }
    }

    fn design(&mut self) {
        for k in 0..2 {
            self.filters[k] = eq_design(&self.settings[k], self.sr as f64);
        }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        [self.ch[0].run(&self.filters[0], x[0]), self.ch[1].run(&self.filters[1], x[1])]
    }
}

// --- Comp -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompKind {
    #[default]
    Vca,
    Fet,
    Opt,
    Soft,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompSide {
    pub kind: CompKind,
    /// -50 .. 0 dBFS.
    pub threshold: f32,
    /// 1 .. [`RATIO_INF`] (infinity).
    pub ratio: f32,
    /// 0.4 .. 150 ms.
    pub attack_ms: f32,
    /// 50 .. 5000 ms.
    pub release_ms: f32,
    /// 0 .. 1.
    pub mix: f32,
    /// +/- 12 dB.
    pub output_db: f32,
    pub ls_on: bool,
    pub ls_gain: f32,
    pub ls_freq: f32,
    pub bell_on: bool,
    pub bell_gain: f32,
    pub bell_freq: f32,
    pub hp_on: bool,
    pub hp_freq: f32,
    pub listen: bool,
}

impl Default for CompSide {
    fn default() -> Self {
        Self {
            kind: CompKind::Vca,
            threshold: 0.0,
            ratio: 4.0,
            attack_ms: 10.0,
            release_ms: 200.0,
            mix: 1.0,
            output_db: 0.0,
            ls_on: false,
            ls_gain: 0.0,
            ls_freq: 100.0,
            bell_on: false,
            bell_gain: 0.0,
            bell_freq: 1000.0,
            hp_on: false,
            hp_freq: 80.0,
            listen: false,
        }
    }
}

/// The slope (1 - 1/ratio) of a ratio, 1 for infinity.
fn comp_slope(ratio: f32) -> f32 {
    if ratio >= RATIO_INF { 1.0 } else { 1.0 - 1.0 / ratio.max(1.0) }
}

/// Static reduction (dB) `over` dB above the threshold for a compressor type.
fn comp_curve(kind: CompKind, over: f32, ratio: f32) -> f32 {
    let s = comp_slope(ratio);
    match kind {
        // A knee that only begins at the threshold and takes 12 dB to reach the ratio
        CompKind::Soft => {
            if over <= 0.0 {
                0.0
            } else if over < 12.0 {
                s * over * over / 24.0
            } else {
                s * (over - 6.0)
            }
        }
        CompKind::Opt => crate::soft_knee(over, 1.0 / (1.0 - s).max(1e-3), 6.0),
        _ => crate::soft_knee(over, 1.0 / (1.0 - s).max(1e-3), 2.0),
    }
}

#[derive(Debug, Clone, Copy)]
struct CompChannel {
    sc: CascadeState,
    env: f32,
    gr: f32,
    /// Opto memory: the slowly built-up reduction.
    memory: f32,
    /// The gain applied last (feedback types detect after it).
    gain: f32,
}

impl Default for CompChannel {
    fn default() -> Self {
        Self { sc: Default::default(), env: 0.0, gr: 0.0, memory: 0.0, gain: 1.0 }
    }
}

struct Comp {
    sr: f32,
    settings: [CompSide; 2],
    filters_on: bool,
    sc: [Cascade; 2],
    ch: [CompChannel; 2],
}

impl Comp {
    fn new(sr: f32) -> Self {
        let mut c = Self { sr, settings: [CompSide::default(); 2], filters_on: false, sc: [Cascade::NONE; 2], ch: Default::default() };
        c.design();
        c
    }

    fn reset(&mut self) {
        self.ch = Default::default();
    }

    fn set(&mut self, s: [CompSide; 2], filters_on: bool) {
        if s != self.settings || filters_on != self.filters_on {
            self.settings = s;
            self.filters_on = filters_on;
            self.design();
        }
    }

    fn design(&mut self) {
        let sr = self.sr as f64;
        for k in 0..2 {
            let s = &self.settings[k];
            let mut c = Cascade::NONE;
            if self.filters_on {
                if s.ls_on {
                    c.push(low_shelf(s.ls_freq as f64, s.ls_gain as f64, std::f64::consts::FRAC_1_SQRT_2, sr));
                }
                if s.bell_on {
                    c.push(peaking(s.bell_freq as f64, s.bell_gain as f64, 1.0, sr));
                }
                if s.hp_on {
                    c.push(high_pass2(s.hp_freq as f64, std::f64::consts::FRAC_1_SQRT_2, sr));
                }
            }
            self.sc[k] = c;
        }
    }

    /// Returns the output, the reduction of each side (dB) and the listen signal.
    #[inline]
    fn process(&mut self, x: [f32; 2], sc: [f32; 2], mode: StereoMode) -> ([f32; 2], [f32; 2], Option<[f32; 2]>) {
        let det = detector_inputs(mode, sc);
        let mut y = [0.0; 2];
        let mut gr_out = [0.0; 2];
        let mut listen: Option<[f32; 2]> = None;
        // In Stereo mode the feedback types share one gain for detection
        let shared_gain = 0.5 * (self.ch[0].gain + self.ch[1].gain);
        for k in 0..2 {
            let s = self.settings[k];
            let sr = self.sr;
            let c = &mut self.ch[k];
            let v = c.sc.run(&self.sc[k], det[k]);
            if s.listen {
                listen.get_or_insert([0.0; 2])[k] = v;
            }
            let feedback = matches!(s.kind, CompKind::Fet | CompKind::Opt);
            let fb_gain = if mode == StereoMode::Stereo { shared_gain } else { c.gain };
            let d = if feedback { v * fb_gain } else { v };
            let a = d.abs();
            // VCA and Soft sense peaks, FET peaks with a little hold, Opt an average
            match s.kind {
                CompKind::Opt => c.env += (a * a - c.env) * coef(10.0, sr),
                CompKind::Fet => c.env = if a > c.env { a } else { c.env + (a - c.env) * coef(4.0, sr) },
                _ => c.env = if a > c.env { a } else { c.env + (a - c.env) * coef(2.0, sr) },
            }
            let level = if s.kind == CompKind::Opt { 10.0 * (c.env + 1e-20).log10() + 3.01 } else { gain_to_db(c.env) };
            let over = level - s.threshold;
            let target = if feedback {
                // The detector sees the output, so the reduction is (ratio - 1) times how far
                // the output is over: in balance that's the set ratio
                let r = if s.ratio >= RATIO_INF { 30.0 } else { (s.ratio - 1.0).min(30.0) };
                let knee = if s.kind == CompKind::Opt { 6.0 } else { 3.0 };
                r * crate::soft_knee(over, 1e6, knee)
            } else {
                comp_curve(s.kind, over, s.ratio)
            };
            let attacking = target > c.gr;
            let ms = match (s.kind, attacking) {
                (CompKind::Opt, true) => s.attack_ms.max(5.0) * 1.5,
                (CompKind::Opt, false) => {
                    // Quick for the first few dB back, slower the longer it has worked
                    let base = if c.gr > c.memory + 3.0 { 60.0 } else { s.release_ms };
                    base * (1.0 + c.memory.min(12.0) / 6.0)
                }
                (_, true) => s.attack_ms,
                (_, false) => s.release_ms,
            };
            c.gr += (target - c.gr) * coef(ms.max(0.02), sr);
            c.gr = c.gr.max(0.0);
            let mc = if c.gr > c.memory { coef(2000.0, sr) } else { coef(4000.0, sr) };
            c.memory += (c.gr - c.memory) * mc;
            c.gain = db_to_gain(-c.gr);
            gr_out[k] = c.gr;
            let mut wet = x[k] * c.gain;
            if s.kind == CompKind::Fet {
                // FET color: odd harmonics that grow with the reduction
                let amt = (c.gr / 20.0).clamp(0.0, 1.0) * 0.25;
                wet += amt * ((wet * 2.0).tanh() * 0.5 - wet);
            }
            let out = db_to_gain(s.output_db);
            y[k] = (wet * s.mix + x[k] * (1.0 - s.mix)) * out;
        }
        (y, gr_out, listen)
    }
}

// --- The channel strip ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Monitor {
    #[default]
    Stereo,
    Mono,
    Left,
    Right,
    Mid,
    Side,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MasterSettings {
    /// Input and output gain per channel, [`MINUS_INF_DB`] .. +12 dB.
    pub input_db: [f32; 2],
    pub output_db: [f32; 2],
    pub phase: [bool; 2],
    pub limit_on: bool,
    /// -30 .. 0 dB: the limiter's threshold and ceiling.
    pub limit_db: f32,
    pub monitor: Monitor,
}

impl Default for MasterSettings {
    fn default() -> Self {
        Self { input_db: [0.0; 2], output_db: [0.0; 2], phase: [false; 2], limit_on: false, limit_db: 0.0, monitor: Monitor::Stereo }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelSettings {
    pub pre: [PreSide; 2],
    pub gate: [GateSide; 2],
    pub ds: [DsSide; 2],
    pub eq: [EqSide; 2],
    pub comp: [CompSide; 2],
    /// Per module (in [`MODULES`] order): on and stereo mode.
    pub on: [bool; 5],
    pub mode: [StereoMode; 5],
    /// The processing order (indices into [`MODULES`]).
    pub order: [usize; 5],
    pub gate_filters: bool,
    pub gate_ext: bool,
    pub ds_ext: bool,
    /// DS output level, +/- 12 dB.
    pub ds_output_db: f32,
    pub comp_filters: bool,
    pub comp_ext: bool,
    pub master: MasterSettings,
}

impl Default for ChannelSettings {
    fn default() -> Self {
        Self {
            pre: [PreSide::default(); 2],
            gate: [GateSide::default(); 2],
            ds: [DsSide::default(); 2],
            eq: [EqSide::default(); 2],
            comp: [CompSide::default(); 2],
            on: [false; 5],
            mode: [StereoMode::Stereo; 5],
            order: [0, 1, 2, 3, 4],
            gate_filters: false,
            gate_ext: false,
            ds_ext: false,
            ds_output_db: 0.0,
            comp_filters: false,
            comp_ext: false,
            master: MasterSettings::default(),
        }
    }
}

/// Meter values from one frame (reductions in dB, positive; levels linear).
#[derive(Debug, Clone, Copy, Default)]
pub struct ChannelMeters {
    pub gate: [f32; 2],
    /// Per DS band, per side.
    pub ds: [[f32; 2]; 2],
    pub comp: [f32; 2],
    pub limiter: f32,
    /// After the input gain, and at the output (after the monitor mode).
    pub input: [f32; 2],
    pub output: [f32; 2],
    /// A side chain is being listened to.
    pub listening: bool,
}

/// The whole strip.
pub struct Channel {
    pub settings: ChannelSettings,
    pre: Pre,
    gate: Gate,
    ds: Ds,
    eq: Eq,
    comp: Comp,
    limiter: Limiter,
    /// Delay matching the limiter while it's off.
    bypass: Vec<[f32; 2]>,
    bypass_pos: usize,
}

impl Channel {
    pub fn new(sample_rate: f32) -> Self {
        let limiter = Limiter::new(sample_rate);
        let len = limiter.latency();
        Self {
            settings: ChannelSettings::default(),
            pre: Pre::new(sample_rate),
            gate: Gate::new(sample_rate),
            ds: Ds::new(sample_rate),
            eq: Eq::new(sample_rate),
            comp: Comp::new(sample_rate),
            limiter,
            // Read one slot ahead of the write, so a ring of len + 1 delays by exactly len
            bypass: vec![[0.0; 2]; len + 1],
            bypass_pos: 0,
        }
    }

    /// Constant: the saturation's oversampling plus the limiter's look-ahead.
    pub fn latency(&self) -> usize {
        self.pre.latency() + self.limiter.latency()
    }

    pub fn reset(&mut self) {
        self.pre.reset();
        self.gate.reset();
        self.ds.reset();
        self.eq.reset();
        self.comp.reset();
        self.limiter.reset();
        self.bypass.iter_mut().for_each(|b| *b = [0.0; 2]);
    }

    /// Applies new settings (filters are redesigned only where something changed). Call once
    /// per block or every few dozen samples while parameters glide.
    pub fn set(&mut self, s: ChannelSettings) {
        self.settings = s;
        self.pre.set(s.pre);
        self.gate.set(s.gate, s.gate_filters);
        self.ds.set(s.ds);
        self.eq.set(s.eq);
        self.comp.set(s.comp, s.comp_filters);
    }

    /// One stereo frame (mono: pass the same sample twice). `ext` is the external side chain.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], ext: [f32; 2], meters: &mut ChannelMeters) -> [f32; 2] {
        let s = self.settings;
        let m = s.master;
        let mut v = [0.0; 2];
        for c in 0..2 {
            let g = if m.input_db[c] <= MINUS_INF_DB { 0.0 } else { db_to_gain(m.input_db[c]) };
            v[c] = x[c] * g * if m.phase[c] { -1.0 } else { 1.0 };
            meters.input[c] = meters.input[c].max(v[c].abs());
        }
        let mut listen: Option<[f32; 2]> = None;
        for &mi in &s.order {
            let module = MODULES[mi];
            let on = s.on[mi];
            let mode = s.mode[mi];
            let ms = mode == StereoMode::MidSide;
            let inp = if ms { to_ms(v) } else { v };
            let ext_on = match module {
                Module::Gate => s.gate_ext,
                Module::Ds => s.ds_ext,
                Module::Comp => s.comp_ext,
                _ => false,
            };
            let sc = if ext_on { if ms { to_ms(ext) } else { ext } } else { inp };
            let mut out = inp;
            let mut heard: Option<[f32; 2]> = None;
            match module {
                Module::Pre => out = self.pre.process(inp, on),
                Module::Gate if on => {
                    let (y, a, _) = self.gate.process(inp, sc, mode);
                    out = y;
                    meters.gate = [meters.gate[0].max(a[0]), meters.gate[1].max(a[1])];
                }
                Module::Ds if on => {
                    let (y, gr, l) = self.ds.process(inp, sc, mode);
                    let g = db_to_gain(s.ds_output_db);
                    out = [y[0] * g, y[1] * g];
                    for b in 0..2 {
                        meters.ds[b] = [meters.ds[b][0].max(gr[b][0]), meters.ds[b][1].max(gr[b][1])];
                    }
                    heard = l;
                }
                Module::Eq if on => out = self.eq.process(inp),
                Module::Comp if on => {
                    let (y, gr, l) = self.comp.process(inp, sc, mode);
                    out = y;
                    meters.comp = [meters.comp[0].max(gr[0]), meters.comp[1].max(gr[1])];
                    heard = l;
                }
                _ => {}
            }
            v = if ms { from_ms(out) } else { out };
            if listen.is_none() {
                listen = heard.map(|h| if ms { from_ms(h) } else { h });
            }
        }
        if let Some(l) = listen {
            v = l;
            meters.listening = true;
        }
        for c in 0..2 {
            let g = if m.output_db[c] <= MINUS_INF_DB { 0.0 } else { db_to_gain(m.output_db[c]) };
            v[c] *= g;
        }
        let limited = if m.limit_on {
            self.limiter.settings = LimiterSettings { threshold: m.limit_db, ceiling: m.limit_db, release_ms: 50.0, auto_release: true };
            let (y, gr) = self.limiter.process(v);
            meters.limiter = meters.limiter.max(gr);
            y
        } else {
            // Keep the limiter's delay so switching it changes nothing in time
            let len = self.bypass.len();
            let read = (self.bypass_pos + 1) % len;
            let y = self.bypass[read];
            self.bypass[self.bypass_pos] = v;
            self.bypass_pos = read;
            // Keep the limiter's own delay line flowing for a clean switch-on
            self.limiter.settings = LimiterSettings { threshold: 0.0, ceiling: 0.0, release_ms: 50.0, auto_release: true };
            let _ = self.limiter.process([v[0] * 1e-3, v[1] * 1e-3]);
            y
        };
        let out = match m.monitor {
            Monitor::Stereo => limited,
            Monitor::Mono | Monitor::Mid => {
                let mid = 0.5 * (limited[0] + limited[1]);
                [mid, mid]
            }
            Monitor::Side => {
                let side = 0.5 * (limited[0] - limited[1]);
                [side, side]
            }
            Monitor::Left => [limited[0], limited[0]],
            Monitor::Right => [limited[1], limited[1]],
        };
        meters.output = [meters.output[0].max(out[0].abs()), meters.output[1].max(out[1].abs())];
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn module_orders_round_trip() {
        assert_eq!(order_from_index(0), [0, 1, 2, 3, 4]);
        let mut seen = std::collections::HashSet::new();
        for i in 0..ORDERS {
            let o = order_from_index(i);
            assert_eq!(index_from_order(o), i);
            seen.insert(o);
        }
        assert_eq!(seen.len(), ORDERS);
    }

    /// Runs a sine through a strip and returns the output's steady peak.
    fn run(s: ChannelSettings, amp: f32, freq: f32) -> (f32, ChannelMeters) {
        let mut ch = Channel::new(SR);
        ch.set(s);
        let mut peak = 0.0f32;
        let mut m = ChannelMeters::default();
        for i in 0..(SR as usize) {
            let x = amp * (std::f32::consts::TAU * freq * i as f32 / SR).sin();
            let mut mm = ChannelMeters::default();
            let y = ch.process([x, x], [0.0; 2], &mut mm);
            if i > SR as usize / 2 {
                peak = peak.max(y[0].abs());
                m = mm;
            }
        }
        (peak, m)
    }

    /// Where an impulse comes out, with the limiter off and on, must match `latency()`.
    #[test]
    fn impulse_lands_at_reported_latency() {
        for limit_on in [false, true] {
            let mut ch = Channel::new(SR);
            let mut s = ChannelSettings::default();
            s.master.limit_on = limit_on;
            ch.set(s);
            let lat = ch.latency();
            let mut best = (0, 0.0f32);
            for i in 0..lat + 256 {
                let x = if i == 0 { 0.5 } else { 0.0 };
                let y = ch.process([x, x], [0.0; 2], &mut ChannelMeters::default());
                if y[0].abs() > best.1 {
                    best = (i, y[0].abs());
                }
            }
            assert_eq!(best.0, lat, "limiter on: {limit_on}");
        }
    }

    #[test]
    fn everything_off_is_transparent_and_latency_is_constant() {
        let (peak, _) = run(ChannelSettings::default(), 0.5, 440.0);
        assert!((peak - 0.5).abs() < 0.005, "{peak}");
        let mut ch = Channel::new(SR);
        let l = ch.latency();
        ch.set(ChannelSettings { on: [true; 5], ..Default::default() });
        assert_eq!(ch.latency(), l);
        // Mid/side conversion round trip in every module
        let s = ChannelSettings { on: [true; 5], mode: [StereoMode::MidSide; 5], ..Default::default() };
        let (peak, _) = run(s, 0.5, 440.0);
        assert!((peak - 0.5).abs() < 0.02, "{peak}");
    }

    #[test]
    fn eq_bands_reach_their_gain() {
        let mut s = EqSide::default();
        s.mid = EqBand { on: true, kind: 2, gain: 6.0, freq: 1000.0, q: 2.0 };
        let db = 20.0 * eq_magnitude(&s, 1000.0, SR as f64).log10();
        assert!((db - 6.0).abs() < 0.05, "{db}");
        // Tone's wide shape is narrower than Mid's at the same gain
        let mid = EqSide { mid: EqBand { kind: 0, ..s.mid }, ..EqSide::default() };
        let tone = EqSide { tone: EqBand { kind: 0, ..s.mid }, ..EqSide::default() };
        let at = |e: &EqSide, f: f64| 20.0 * eq_magnitude(e, f, SR as f64).log10();
        assert!(at(&tone, 4000.0) < at(&mid, 4000.0), "{} {}", at(&tone, 4000.0), at(&mid, 4000.0));
        // The resonant shelf overshoots, the smooth one doesn't
        let res = EqSide { high: EqBand { on: true, kind: 0, gain: 6.0, freq: 5000.0, q: 1.0 }, ..EqSide::default() };
        let smooth = EqSide { high: EqBand { kind: 1, ..res.high }, ..EqSide::default() };
        let max = |e: &EqSide| (100..200).map(|i| at(e, 100.0 * 1.04f64.powi(i))).fold(f64::MIN, f64::max);
        assert!(max(&res) > 6.3 && max(&smooth) < 6.1, "{} {}", max(&res), max(&smooth));
    }

    #[test]
    fn pre_filters_have_their_slopes() {
        let hp = |slope: Slope| PreSide { hp_on: true, hp_freq: 1000.0, hp_slope: slope, ..PreSide::default() };
        let db = |p: &PreSide, f: f64| 20.0 * pre_magnitude(p, f, SR as f64).log10();
        for (slope, expect) in [(Slope::S6, 6.0), (Slope::S12, 12.0), (Slope::S18, 18.0), (Slope::S24, 24.0)] {
            let p = hp(slope);
            let per_oct = db(&p, 100.0) - db(&p, 50.0);
            assert!((per_oct - expect).abs() < 0.8, "{slope:?} {per_oct}");
        }
        // Resonance peaks the corner
        let res = PreSide { hp_res: 4.0, ..hp(Slope::S24) };
        assert!(db(&res, 1100.0) > 3.0, "{}", db(&res, 1100.0));
    }

    #[test]
    fn saturation_keeps_the_loudness() {
        for kind in [SatType::Odd, SatType::Even, SatType::Heavy, SatType::Crush] {
            let mut s = ChannelSettings::default();
            s.on[0] = true;
            s.pre = [PreSide { sat_on: true, sat_type: kind, sat: 0.8, ..PreSide::default() }; 2];
            let (peak, _) = run(s, 0.25, 200.0);
            assert!(peak > 0.12 && peak < 0.5, "{kind:?} {peak}");
        }
    }

    #[test]
    fn gate_closes_to_its_floor() {
        let mut s = ChannelSettings::default();
        s.on[1] = true;
        s.gate = [GateSide { threshold: -30.0, floor: -40.0, ..GateSide::default() }; 2];
        let (quiet, m) = run(s, 0.01, 300.0);
        assert!(quiet < 0.01 * db_to_gain(-35.0), "{quiet}");
        assert!((m.gate[0] - 40.0).abs() < 1.0, "{:?}", m.gate);
        let (loud, _) = run(s, 0.3, 300.0);
        assert!((loud - 0.3).abs() < 0.01, "{loud}");
    }

    #[test]
    fn compressor_types_compress_toward_their_ratio() {
        for kind in [CompKind::Vca, CompKind::Fet, CompKind::Opt, CompKind::Soft] {
            let mut s = ChannelSettings::default();
            s.on[4] = true;
            s.comp = [CompSide { kind, threshold: -30.0, ratio: 4.0, attack_ms: 2.0, release_ms: 100.0, ..CompSide::default() }; 2];
            // 20 dB over: about 15 dB of reduction at 4:1 (less in Soft, whose knee costs 6 dB)
            let (_, m) = run(s, db_to_gain(-10.0), 300.0);
            let expect = if kind == CompKind::Soft { 10.5 } else { 15.0 };
            assert!((m.comp[0] - expect).abs() < 3.0, "{kind:?} {:?}", m.comp);
        }
    }

    #[test]
    fn ds_turns_down_only_what_stands_out() {
        let mut s = ChannelSettings::default();
        s.on[2] = true;
        s.ds = [DsSide { bands: [DsBand { threshold: -30.0, ..DsBand::default() }, DsBand { on: false, ..DsBand::default() }] }; 2];
        // A high tone (in the band) is reduced, a low one isn't
        let (_, hi) = run(s, 0.3, 8000.0);
        let (_, lo) = run(s, 0.3, 200.0);
        assert!(hi.ds[0][0] > 6.0 && lo.ds[0][0] < 1.0, "{:?} {:?}", hi.ds, lo.ds);
    }

    #[test]
    fn limiter_holds_its_ceiling() {
        let mut s = ChannelSettings::default();
        s.master.limit_on = true;
        s.master.limit_db = -6.0;
        let (peak, m) = run(s, 0.9, 300.0);
        // 0.9 (-0.9 dBFS) held at -6 dB: about 5 dB of limiting
        assert!(peak <= db_to_gain(-6.0) * 1.001 && m.limiter > 4.5, "{peak} {}", m.limiter);
    }
}
