//! The Session Series big-vocal channel (S-BigVocal): fixed-frequency vocal tools on a few
//! knobs.
//!
//! Signal flow:
//!
//! input → LoCut, HiCut, MidDip → de-esser (6 kHz) → Compress → Lows / Presence / Air → three
//! parallel paths summed: the dry vocal, Focus, and Tube + Solid State saturation through their
//! own LoCut and HiCut → Mix with the input → output.
//!
//! - **LoCut** (18 dB/oct, 17 Hz to 1 kHz), **HiCut** (12 dB/oct, 21 kHz down to 1.2 kHz) and
//!   **MidDip** (a fixed 6.5 dB cut, 301 Hz to 1 kHz) each have an Off position past the end of
//!   their range.
//! - **De-esser**: a dynamic bell two octaves wide at 6 kHz; the amount lowers the threshold and
//!   raises the ratio.
//! - **Compress**: a smooth RMS leveler with a program-dependent release in series with a fast
//!   peak limiter. At 0 their thresholds sit at -24 and -12 dBFS, so a very loud vocal is leveled
//!   a little even there, as on the hardware-style units this is modeled on. Turning the knob up
//!   lowers them (by 16 and 14 dB) while the ratios rise (the leveler from
//!   1.15:1 to 5:1, the limiter from 1:1 to 20:1 with a little grit at the top): smooth optical
//!   leveling low on the knob, hard FET-style limiting at the top. Makeup grows with the knob.
//!   The level into the compressor is never changed by the knob; that is Input's job.
//! - **EQ**: Lows (shelf at 300 Hz), Presence (bell at 3 kHz) and Air (shelf at 15 kHz).
//! - **Focus**: a band at 1 kHz (Focus 1) or 2 kHz (Focus 2) compressed hard with a slow attack
//!   and a quick release and added back, so the front of each note is lifted in that band and the
//!   sustain much less. The amount scales the added band (50 is the house setting).
//! - **Saturation**: Tube (asymmetric, mostly even harmonics) and Solid State (symmetric, odd
//!   harmonics) run at twice the sample rate. Each is level-matched at a nominal vocal level and
//!   blended in parallel, more driven and louder as the knob goes up.
//!
//! The oversampler adds [`LATENCY`] samples; the dry and Focus paths and the Mix dry signal are
//! delayed to match, so the latency never changes.

use crate::florence::{band, high_pass1, high_pass2, high_shelf, low_pass2, low_shelf, peaking};
use crate::{coef, db_to_gain, gain_to_db, soft_knee};
use craft_dsp::dsp::DcBlocker;
use craft_dsp::filter::{Biquad, BiquadState};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};

/// LoCut range: at or below `LO_CUT_OFF_HZ` it is off.
pub const LO_CUT_MIN_HZ: f32 = 15.0;
pub const LO_CUT_OFF_HZ: f32 = 17.0;
pub const LO_CUT_MAX_HZ: f32 = 1000.0;
/// HiCut range: at or above `HI_CUT_OFF_HZ` it is off.
pub const HI_CUT_MIN_HZ: f32 = 1200.0;
pub const HI_CUT_OFF_HZ: f32 = 21000.0;
pub const HI_CUT_MAX_HZ: f32 = 24000.0;
/// MidDip range: below `MID_DIP_OFF_HZ` it is off.
pub const MID_DIP_MIN_HZ: f32 = 280.0;
pub const MID_DIP_OFF_HZ: f32 = 301.0;
pub const MID_DIP_MAX_HZ: f32 = 1000.0;
pub const MID_DIP_DB: f32 = -6.5;
const MID_DIP_Q: f64 = 1.4;

pub const DEESS_HZ: f64 = 6000.0;
const DEESS_BW_OCT: f64 = 2.0;
const DEESS_SC_HP_HZ: f64 = 3500.0;
const DEESS_MAX_DB: f32 = 20.0;

pub const LOWS_HZ: f64 = 300.0;
pub const PRESENCE_HZ: f64 = 3000.0;
pub const AIR_HZ: f64 = 15000.0;
/// EQ gain range (dB, either way).
pub const EQ_RANGE_DB: f32 = 12.0;

/// Focus centers (Focus 1, Focus 2).
pub const FOCUS_HZ: [f64; 2] = [1000.0, 2000.0];
const FOCUS_BW_OCT: f64 = 1.2;
const FOCUS_THRESHOLD_DB: f32 = -36.0;
const FOCUS_RATIO: f32 = 6.0;
const FOCUS_ATTACK_MS: f32 = 30.0;
const FOCUS_RELEASE_MS: f32 = 90.0;

/// The leveler (stage 1) and limiter (stage 2) of Compress. Their thresholds at Compress 0, and
/// how far the knob pulls them down at 100.
const LEVEL_THRESHOLD_DB: f32 = -24.0;
const LEVEL_THRESHOLD_TRAVEL_DB: f32 = 16.0;
const LEVEL_KNEE_DB: f32 = 12.0;
const LEVEL_ATTACK_MS: f32 = 10.0;
const LEVEL_RELEASE_FAST_MS: f32 = 70.0;
const LEVEL_ATTACK_SLOW_MS: f32 = 400.0;
const LEVEL_RELEASE_SLOW_MS: f32 = 1200.0;
/// Share of the slow (program-dependent) part of the leveler's reduction, at 0 and at 100: the
/// optical lag fades as the knob turns toward limiting.
const LEVEL_SLOW_SHARE: (f32, f32) = (0.35, 0.15);
const LIMIT_THRESHOLD_DB: f32 = -12.0;
const LIMIT_THRESHOLD_TRAVEL_DB: f32 = 14.0;
const LIMIT_KNEE_DB: f32 = 4.0;
const LIMIT_ATTACK_MS: f32 = 0.4;
/// Limiter release at 0 and at 100 (quicker when smashed).
const LIMIT_RELEASE_MS: (f32, f32) = (70.0, 45.0);
/// The nominal vocal the makeup is judged on (RMS level, peak), and how much of its reduction
/// the makeup gives back.
const MAKEUP_RMS_DB: f32 = -18.0;
const MAKEUP_PEAK_DB: f32 = -6.0;
const MAKEUP_SHARE: f32 = 0.8;

/// The nominal vocal level the saturators are level-matched at (sine peak).
const SAT_MATCH_PEAK: f32 = 0.25;
/// Blend weight of a saturator at full (it is level-matched, so this is its relative level).
const SAT_MAX_WEIGHT: f32 = 0.55;
/// How much the summed output is pulled down as saturation is blended in.
const SAT_COMPENSATION: f32 = 0.5;
/// Drive range (dB) of each saturator.
const TUBE_DRIVE_DB: (f32, f32) = (4.0, 26.0);
const SOLID_DRIVE_DB: (f32, f32) = (6.0, 36.0);
/// Where the tube curve's negative half levels off (the positive half stops at 1).
const TUBE_NEGATIVE_LIMIT: f32 = 10.0;
/// Makeup tables: drive from 0 to `TABLE_MAX_DB` in 1 dB steps.
const TABLE_MAX_DB: usize = 40;

/// Oversampling stages for the saturators (one: 2x).
const OS_STAGES: usize = 1;
/// The plugin's latency in samples (the saturators' oversampling).
pub const LATENCY: usize = 31;
const DELAY_LEN: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BigVocalSettings {
    pub input_db: f32,
    pub lo_cut_hz: f32,
    pub hi_cut_hz: f32,
    pub mid_dip_hz: f32,
    /// 0 (off) to 100.
    pub deesser: f32,
    /// 0 to 100.
    pub compress: f32,
    pub lows_db: f32,
    pub presence_db: f32,
    pub air_db: f32,
    /// 0 off, 1 (1 kHz) or 2 (2 kHz).
    pub focus: usize,
    /// 0 to 100 (50 is the house setting).
    pub focus_amount: f32,
    /// 0 (off) to 100.
    pub tube: f32,
    pub solid_state: f32,
    pub sat_lo_cut_hz: f32,
    pub sat_hi_cut_hz: f32,
    /// Wet share, 0 to 100.
    pub mix: f32,
    pub output_db: f32,
}

impl Default for BigVocalSettings {
    fn default() -> Self {
        Self {
            input_db: 0.0,
            lo_cut_hz: LO_CUT_MIN_HZ,
            hi_cut_hz: HI_CUT_MAX_HZ,
            mid_dip_hz: MID_DIP_MIN_HZ,
            deesser: 0.0,
            compress: 0.0,
            lows_db: 0.0,
            presence_db: 0.0,
            air_db: 0.0,
            focus: 0,
            focus_amount: 50.0,
            tube: 0.0,
            solid_state: 0.0,
            sat_lo_cut_hz: LO_CUT_MIN_HZ,
            sat_hi_cut_hz: HI_CUT_MAX_HZ,
            mix: 100.0,
            output_db: 0.0,
        }
    }
}

/// Peaks and reduction since the meters were last cleared.
#[derive(Debug, Clone, Copy, Default)]
pub struct BigVocalMeters {
    /// The input after the Input control, linear peak.
    pub input: [f32; 2],
    pub output: [f32; 2],
    /// Compressor and de-esser reduction (dB, positive).
    pub comp_gr: f32,
    pub deess_gr: f32,
}

// --- Filters ----------------------------------------------------------------------------------

/// A LoCut (18 dB/oct: a first-order and a Q 1 second-order section, Butterworth) and a HiCut
/// (12 dB/oct Butterworth), each with an Off position.
#[derive(Debug, Clone, Default)]
struct Cuts {
    lo_hz: f32,
    hi_hz: f32,
    lo: [Biquad; 2],
    hi: Biquad,
    lo_on: bool,
    hi_on: bool,
    lo_states: [[BiquadState; 2]; 2],
    hi_states: [BiquadState; 2],
}

impl Cuts {
    fn new() -> Self {
        Self { lo_hz: -1.0, hi_hz: -1.0, ..Default::default() }
    }

    fn set(&mut self, lo_hz: f32, hi_hz: f32, steep_lo: bool, sr: f32) {
        if lo_hz != self.lo_hz {
            self.lo_hz = lo_hz;
            let on = lo_hz > LO_CUT_OFF_HZ;
            if on && !self.lo_on {
                self.lo_states.iter_mut().flatten().for_each(|s| s.reset());
            }
            self.lo_on = on;
            if on {
                let f = lo_hz as f64;
                self.lo = if steep_lo {
                    [high_pass1(f, sr as f64), high_pass2(f, 1.0, sr as f64)]
                } else {
                    [Biquad::IDENTITY, high_pass2(f, std::f64::consts::FRAC_1_SQRT_2, sr as f64)]
                };
            }
        }
        if hi_hz != self.hi_hz {
            self.hi_hz = hi_hz;
            let on = hi_hz < HI_CUT_OFF_HZ;
            if on && !self.hi_on {
                self.hi_states.iter_mut().for_each(|s| s.reset());
            }
            self.hi_on = on;
            if on {
                self.hi = low_pass2((hi_hz as f64).min(sr as f64 * 0.45), std::f64::consts::FRAC_1_SQRT_2, sr as f64);
            }
        }
    }

    fn reset(&mut self) {
        self.lo_states.iter_mut().flatten().for_each(|s| s.reset());
        self.hi_states.iter_mut().for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut y = x;
        for c in 0..2 {
            if self.lo_on {
                y[c] = self.lo_states[0][c].process(&self.lo[0], y[c]);
                y[c] = self.lo_states[1][c].process(&self.lo[1], y[c]);
            }
            if self.hi_on {
                y[c] = self.hi_states[c].process(&self.hi, y[c]);
            }
        }
        y
    }
}

/// A peaking or shelving band whose gain glides (per block) and is skipped at 0 dB.
#[derive(Debug, Clone)]
struct Band {
    kind: BandKind,
    hz: f64,
    q: f64,
    gain_db: f32,
    coefs: Biquad,
    states: [BiquadState; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BandKind {
    LowShelf,
    Bell,
    HighShelf,
}

impl Band {
    fn new(kind: BandKind, hz: f64, q: f64) -> Self {
        Self { kind, hz, q, gain_db: 0.0, coefs: Biquad::IDENTITY, states: Default::default() }
    }

    /// Sets the gain (and, for the MidDip, the frequency).
    fn set(&mut self, gain_db: f32, hz: f64, sr: f32) {
        let gain_db = if gain_db.abs() < 0.005 { 0.0 } else { gain_db };
        if gain_db == self.gain_db && hz == self.hz {
            return;
        }
        if self.gain_db == 0.0 && gain_db != 0.0 {
            self.states.iter_mut().for_each(|s| s.reset());
        }
        self.gain_db = gain_db;
        self.hz = hz;
        let sr = sr as f64;
        let hz = hz.min(sr * 0.45);
        let g = gain_db as f64;
        self.coefs = match self.kind {
            BandKind::LowShelf => low_shelf(hz, g, self.q, sr),
            // Wider for small gains, like the classic proportional-Q equalizers
            BandKind::Bell => peaking(hz, g, self.q * (0.6 + 0.4 * (g.abs() / 12.0).min(1.0)), sr),
            BandKind::HighShelf => high_shelf(hz, g, self.q, sr),
        };
    }

    fn reset(&mut self) {
        self.states.iter_mut().for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f64; 2]) -> [f64; 2] {
        if self.gain_db == 0.0 {
            return x;
        }
        [self.states[0].process(&self.coefs, x[0]), self.states[1].process(&self.coefs, x[1])]
    }
}

// --- De-esser ---------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct DeEsser {
    bp: Biquad,
    /// The side chain: a high-pass ahead of the band, so loud low notes don't trigger it.
    sc_hp: Biquad,
    sc_hp_state: BiquadState,
    sc: BiquadState,
    band: [BiquadState; 2],
    env: f32,
    gr: f32,
    threshold: f32,
    ratio: f32,
    on: bool,
}

impl DeEsser {
    fn new(sr: f32) -> Self {
        Self {
            bp: band(DEESS_HZ, DEESS_BW_OCT, false, sr as f64),
            sc_hp: high_pass2(DEESS_SC_HP_HZ, std::f64::consts::FRAC_1_SQRT_2, sr as f64),
            sc_hp_state: BiquadState::default(),
            sc: BiquadState::default(),
            band: Default::default(),
            env: 0.0,
            gr: 0.0,
            threshold: 0.0,
            ratio: 1.0,
            on: false,
        }
    }

    fn set(&mut self, amount: f32) {
        let a = (amount / 100.0).clamp(0.0, 1.0);
        self.on = a > 0.0;
        // 1 → -10.4 dBFS at 2.1:1, 100 → -45 dBFS at 8:1
        self.threshold = -10.0 - 35.0 * a;
        self.ratio = 2.0 + 6.0 * a;
    }

    fn reset(&mut self) {
        self.sc.reset();
        self.sc_hp_state.reset();
        self.band.iter_mut().for_each(|s| s.reset());
        self.env = 0.0;
        self.gr = 0.0;
    }

    #[inline]
    fn process(&mut self, x: [f64; 2], sr: f32) -> [f64; 2] {
        let b = [self.band[0].process(&self.bp, x[0]), self.band[1].process(&self.bp, x[1])];
        let h = self.sc_hp_state.process(&self.sc_hp, 0.5 * (x[0] + x[1]));
        let s = self.sc.process(&self.bp, h) as f32;
        let a = s.abs();
        self.env += (a - self.env) * coef(if a > self.env { 0.5 } else { 40.0 }, sr);
        let target = if self.on { soft_knee(gain_to_db(self.env) - self.threshold, self.ratio, 6.0).min(DEESS_MAX_DB) } else { 0.0 };
        self.gr += (target - self.gr) * coef(if target > self.gr { 1.0 } else { 60.0 }, sr);
        if self.gr < 1e-4 {
            return x;
        }
        // Take the band out and put back what's left of it
        let g = db_to_gain(-self.gr) as f64 - 1.0;
        [x[0] + g * b[0], x[1] + g * b[1]]
    }
}

// --- Compressor -------------------------------------------------------------------------------

/// The leveler's and limiter's ratios for a Compress setting (0..1).
pub fn compress_ratios(a: f32) -> (f32, f32) {
    let a = a.clamp(0.0, 1.0);
    (1.15 + 3.85 * a.powf(1.6), 1.0 + 19.0 * a.powf(2.5))
}

/// The leveler's and limiter's thresholds (dBFS) for a Compress setting (0..1).
pub fn compress_thresholds(a: f32) -> (f32, f32) {
    let a = a.clamp(0.0, 1.0);
    (LEVEL_THRESHOLD_DB - LEVEL_THRESHOLD_TRAVEL_DB * a.powf(1.5), LIMIT_THRESHOLD_DB - LIMIT_THRESHOLD_TRAVEL_DB * a.powf(1.5))
}

#[derive(Debug, Clone, Default)]
struct Compressor {
    ms: f32,
    peak: f32,
    fast: f32,
    slow: f32,
    limit: f32,
    threshold1: f32,
    threshold2: f32,
    ratio1: f32,
    ratio2: f32,
    slow_share: f32,
    limit_release_ms: f32,
    makeup: f32,
    grit: f32,
}

impl Compressor {
    fn set(&mut self, amount: f32) {
        let a = (amount / 100.0).clamp(0.0, 1.0);
        let (t1, t2) = compress_thresholds(a);
        let (r1, r2) = compress_ratios(a);
        self.threshold1 = t1;
        self.threshold2 = t2;
        self.ratio1 = r1;
        self.ratio2 = r2;
        self.slow_share = LEVEL_SLOW_SHARE.0 + (LEVEL_SLOW_SHARE.1 - LEVEL_SLOW_SHARE.0) * a;
        self.limit_release_ms = LIMIT_RELEASE_MS.0 + (LIMIT_RELEASE_MS.1 - LIMIT_RELEASE_MS.0) * a;
        // The static reduction of the nominal vocal: leveled, then its peaks limited
        let gr1 = soft_knee(MAKEUP_RMS_DB - t1, r1, LEVEL_KNEE_DB);
        let gr2 = soft_knee(MAKEUP_PEAK_DB - gr1 - t2, r2, LIMIT_KNEE_DB);
        self.makeup = db_to_gain(MAKEUP_SHARE * a.sqrt() * (gr1 + gr2));
        self.grit = 2.0 * a.powi(3);
    }

    fn reset(&mut self) {
        *self = Self { ms: 0.0, peak: 0.0, fast: 0.0, slow: 0.0, limit: 0.0, ..self.clone() };
    }

    /// Returns the output and the total reduction (dB).
    #[inline]
    fn process(&mut self, x: [f64; 2], sr: f32) -> ([f64; 2], f32) {
        // Leveler: RMS (10 ms), a fast and a slow (program-dependent) part
        let e = (0.5 * (x[0] * x[0] + x[1] * x[1])) as f32;
        self.ms += (e - self.ms) * coef(10.0, sr);
        let level = 10.0 * (self.ms + 1e-20).log10() + 3.01;
        let target = soft_knee(level - self.threshold1, self.ratio1, LEVEL_KNEE_DB);
        self.fast += (target - self.fast) * coef(if target > self.fast { LEVEL_ATTACK_MS } else { LEVEL_RELEASE_FAST_MS }, sr);
        self.slow += (target - self.slow) * coef(if target > self.slow { LEVEL_ATTACK_SLOW_MS } else { LEVEL_RELEASE_SLOW_MS }, sr);
        let gr1 = (1.0 - self.slow_share) * self.fast + self.slow_share * self.slow;
        let g1 = db_to_gain(-gr1) as f64;
        let y = [x[0] * g1, x[1] * g1];
        // Limiter on the leveled signal
        let a = y[0].abs().max(y[1].abs()) as f32;
        self.peak = if a > self.peak { a } else { self.peak + (a - self.peak) * coef(5.0, sr) };
        let target = soft_knee(gain_to_db(self.peak) - self.threshold2, self.ratio2, LIMIT_KNEE_DB);
        self.limit += (target - self.limit) * coef(if target > self.limit { LIMIT_ATTACK_MS } else { self.limit_release_ms }, sr);
        let g = db_to_gain(-self.limit) as f64 * self.makeup as f64;
        let mut out = [y[0] * g, y[1] * g];
        if self.grit > 0.0 {
            let d = 1.0 + self.grit as f64;
            for v in &mut out {
                let s = *v * d;
                *v = s * (27.0 + s * s) / (27.0 + 9.0 * s * s) / d;
            }
        }
        (out, gr1 + self.limit)
    }
}

// --- Focus ------------------------------------------------------------------------------------

/// One Focus band: a band-pass, compressed with a slow attack and a quick release, added back.
#[derive(Debug, Clone)]
struct FocusBand {
    bp: Biquad,
    states: [BiquadState; 2],
    ms: f32,
    gr: f32,
    /// Added-band gain, gliding to its target.
    gain: f32,
}

impl FocusBand {
    fn new(hz: f64, sr: f32) -> Self {
        Self { bp: band(hz, FOCUS_BW_OCT, false, sr as f64), states: Default::default(), ms: 0.0, gr: 0.0, gain: 0.0 }
    }

    fn reset(&mut self) {
        self.states.iter_mut().for_each(|s| s.reset());
        self.ms = 0.0;
        self.gr = 0.0;
    }

    #[inline]
    fn process(&mut self, x: [f64; 2], target: f32, sr: f32) -> [f64; 2] {
        self.gain += (target - self.gain) * coef(20.0, sr);
        if self.gain < 1e-4 && target == 0.0 {
            self.gain = 0.0;
            return [0.0; 2];
        }
        let b = [self.states[0].process(&self.bp, x[0]), self.states[1].process(&self.bp, x[1])];
        let e = (0.5 * (b[0] * b[0] + b[1] * b[1])) as f32;
        self.ms += (e - self.ms) * coef(5.0, sr);
        let level = 10.0 * (self.ms + 1e-20).log10() + 3.01;
        let t = soft_knee(level - FOCUS_THRESHOLD_DB, FOCUS_RATIO, 6.0);
        self.gr += (t - self.gr) * coef(if t > self.gr { FOCUS_ATTACK_MS } else { FOCUS_RELEASE_MS }, sr);
        let g = (db_to_gain(-self.gr) * self.gain) as f64;
        [b[0] * g, b[1] * g]
    }
}

// --- Saturation -------------------------------------------------------------------------------

/// Mostly one-sided: the positive half flattens like a tube driven toward grid current, the
/// negative half only bends gently, so even harmonics lead even when driven hard.
#[inline]
fn tube_curve(x: f32) -> f32 {
    if x >= 0.0 {
        x.tanh()
    } else {
        x / (1.0 - x / TUBE_NEGATIVE_LIMIT)
    }
}

#[inline]
fn solid_curve(x: f32) -> f32 {
    x / (1.0 + x.abs().powf(2.5)).powf(0.4)
}

/// For drives 0..=TABLE_MAX_DB dB: the gain that brings a sine at the nominal level back to its
/// own RMS level after the curve.
fn makeup_table(curve: fn(f32) -> f32) -> [f32; TABLE_MAX_DB + 1] {
    std::array::from_fn(|db| {
        let d = db_to_gain(db as f32);
        let n = 256;
        let (mut sum_in, mut sum_out, mut mean) = (0.0f64, 0.0f64, 0.0f64);
        let out: Vec<f32> = (0..n).map(|i| curve(d * SAT_MATCH_PEAK * (std::f32::consts::TAU * i as f32 / n as f32).sin())).collect();
        out.iter().for_each(|v| mean += *v as f64 / n as f64);
        for (i, v) in out.iter().enumerate() {
            let x = SAT_MATCH_PEAK * (std::f32::consts::TAU * i as f32 / n as f32).sin();
            sum_in += (x * x) as f64;
            sum_out += (*v as f64 - mean).powi(2);
        }
        (sum_in / sum_out.max(1e-20)).sqrt() as f32
    })
}

fn lookup(table: &[f32; TABLE_MAX_DB + 1], db: f32) -> f32 {
    let p = db.clamp(0.0, TABLE_MAX_DB as f32);
    let i = (p as usize).min(TABLE_MAX_DB - 1);
    let t = p - i as f32;
    table[i] + (table[i + 1] - table[i]) * t
}

/// A saturator's drive and blend weight for a knob setting (0..100).
fn sat_drive(knob: f32, range: (f32, f32)) -> (f32, f32) {
    let k = (knob / 100.0).clamp(0.0, 1.0);
    (range.0 + (range.1 - range.0) * k, SAT_MAX_WEIGHT * k.sqrt())
}

#[derive(Clone)]
struct Saturation {
    os: [Oversampler; 2],
    dc: [DcBlocker; 2],
    tube_table: [f32; TABLE_MAX_DB + 1],
    solid_table: [f32; TABLE_MAX_DB + 1],
    /// Per block: drives (linear), the gains after the curves (makeup x weight).
    tube_drive: f32,
    tube_gain: f32,
    solid_drive: f32,
    solid_gain: f32,
    cuts: Cuts,
}

impl Saturation {
    fn new() -> Self {
        let mut os: [Oversampler; 2] = Default::default();
        os.iter_mut().for_each(|o| o.set_stages(OS_STAGES));
        Self {
            os,
            dc: [DcBlocker::new(0.9997), DcBlocker::new(0.9997)],
            tube_table: makeup_table(tube_curve),
            solid_table: makeup_table(solid_curve),
            tube_drive: 1.0,
            tube_gain: 0.0,
            solid_drive: 1.0,
            solid_gain: 0.0,
            cuts: Cuts::new(),
        }
    }

    /// Returns the total blend weight (for the output compensation).
    fn set(&mut self, s: &BigVocalSettings, sr: f32) -> f32 {
        let (td, tw) = sat_drive(s.tube, TUBE_DRIVE_DB);
        let (sd, sw) = sat_drive(s.solid_state, SOLID_DRIVE_DB);
        self.tube_drive = db_to_gain(td);
        self.tube_gain = if tw > 0.0 { tw * lookup(&self.tube_table, td) } else { 0.0 };
        self.solid_drive = db_to_gain(sd);
        self.solid_gain = if sw > 0.0 { sw * lookup(&self.solid_table, sd) } else { 0.0 };
        self.cuts.set(s.sat_lo_cut_hz, s.sat_hi_cut_hz, false, sr);
        tw + sw
    }

    fn reset(&mut self) {
        self.os.iter_mut().for_each(|o| o.reset());
        self.dc.iter_mut().for_each(|d| d.reset());
        self.cuts.reset();
    }

    #[inline]
    fn process(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut y = [0.0f64; 2];
        let (td, tg, sd, sg) = (self.tube_drive, self.tube_gain, self.solid_drive, self.solid_gain);
        for c in 0..2 {
            let os = &mut self.os[c];
            let dc = &mut self.dc[c];
            // The oversampler always runs, so the branch is ready the moment a knob comes up
            for v in os.upsample(x[c] as f32).iter_mut() {
                let mut out = 0.0;
                if tg > 0.0 {
                    out += tg * tube_curve(td * *v);
                }
                if sg > 0.0 {
                    out += sg * solid_curve(sd * *v);
                }
                *v = dc.process(out);
            }
            y[c] = os.downsample() as f64;
        }
        self.cuts.process(y)
    }
}

// --- Delay ------------------------------------------------------------------------------------

/// A fixed stereo delay of [`LATENCY`] samples.
#[derive(Debug, Clone)]
struct Delay {
    buf: [[f64; 2]; DELAY_LEN],
    pos: usize,
}

impl Delay {
    fn new() -> Self {
        Self { buf: [[0.0; 2]; DELAY_LEN], pos: 0 }
    }

    fn reset(&mut self) {
        self.buf = [[0.0; 2]; DELAY_LEN];
    }

    #[inline]
    fn process(&mut self, x: [f64; 2]) -> [f64; 2] {
        self.buf[self.pos] = x;
        let y = self.buf[(self.pos + DELAY_LEN - LATENCY) % DELAY_LEN];
        self.pos = (self.pos + 1) % DELAY_LEN;
        y
    }
}

// --- The chain --------------------------------------------------------------------------------

pub struct BigVocal {
    sr: f32,
    input: f32,
    output: f32,
    mix: f32,
    cuts: Cuts,
    mid_dip: Band,
    /// The MidDip's cut, gliding to -6.5 dB or 0 (Off), and its last frequency.
    dip_db: f32,
    dip_hz: f32,
    deesser: DeEsser,
    comp: Compressor,
    lows: Band,
    presence: Band,
    air: Band,
    focus: [FocusBand; 2],
    focus_targets: [f32; 2],
    sat: Saturation,
    sat_comp: f32,
    dry_delay: Delay,
    wet_delay: Delay,
}

impl BigVocal {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate;
        debug_assert_eq!(latency_for_stages(OS_STAGES), LATENCY);
        Self {
            sr,
            input: 1.0,
            output: 1.0,
            mix: 1.0,
            cuts: Cuts::new(),
            mid_dip: Band::new(BandKind::Bell, MID_DIP_MIN_HZ as f64, MID_DIP_Q),
            dip_db: 0.0,
            dip_hz: MID_DIP_OFF_HZ,
            deesser: DeEsser::new(sr),
            comp: Compressor::default(),
            lows: Band::new(BandKind::LowShelf, LOWS_HZ, 0.6),
            presence: Band::new(BandKind::Bell, PRESENCE_HZ, 1.0),
            air: Band::new(BandKind::HighShelf, AIR_HZ, 0.6),
            focus: [FocusBand::new(FOCUS_HZ[0], sr), FocusBand::new(FOCUS_HZ[1], sr)],
            focus_targets: [0.0; 2],
            sat: Saturation::new(),
            sat_comp: 1.0,
            dry_delay: Delay::new(),
            wet_delay: Delay::new(),
        }
    }

    /// Latency in samples (constant).
    pub fn latency(&self) -> usize {
        LATENCY
    }

    /// Applies new settings; call once per block of `n` samples (the MidDip's Off glides over
    /// about 20 ms).
    pub fn set(&mut self, s: &BigVocalSettings, n: usize) {
        let sr = self.sr;
        self.input = db_to_gain(s.input_db);
        self.output = db_to_gain(s.output_db);
        self.mix = (s.mix / 100.0).clamp(0.0, 1.0);
        self.cuts.set(s.lo_cut_hz, s.hi_cut_hz, true, sr);
        let dip_on = s.mid_dip_hz >= MID_DIP_OFF_HZ;
        if dip_on {
            self.dip_hz = s.mid_dip_hz;
        }
        let target = if dip_on { MID_DIP_DB } else { 0.0 };
        let k = 1.0 - (-(n as f32) / (0.02 * sr)).exp();
        self.dip_db += (target - self.dip_db) * k;
        if (self.dip_db - target).abs() < 0.01 {
            self.dip_db = target;
        }
        self.mid_dip.set(self.dip_db, self.dip_hz as f64, sr);
        self.deesser.set(s.deesser);
        self.comp.set(s.compress);
        self.lows.set(s.lows_db, LOWS_HZ, sr);
        self.presence.set(s.presence_db, PRESENCE_HZ, sr);
        self.air.set(s.air_db, AIR_HZ, sr);
        let amount = 2.0 * (s.focus_amount / 100.0).clamp(0.0, 1.0);
        self.focus_targets = [if s.focus == 1 { amount } else { 0.0 }, if s.focus == 2 { amount } else { 0.0 }];
        let weight = self.sat.set(s, sr);
        self.sat_comp = 1.0 / (1.0 + SAT_COMPENSATION * weight);
    }

    /// Jumps gliding values to their targets (after the first `set`).
    pub fn snap(&mut self) {
        for (f, t) in self.focus.iter_mut().zip(self.focus_targets) {
            f.gain = t;
        }
    }

    pub fn reset(&mut self) {
        self.cuts.reset();
        self.mid_dip.reset();
        self.deesser.reset();
        self.comp.reset();
        self.lows.reset();
        self.presence.reset();
        self.air.reset();
        self.focus.iter_mut().for_each(|f| f.reset());
        self.sat.reset();
        self.dry_delay.reset();
        self.wet_delay.reset();
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], meters: &mut BigVocalMeters) -> [f32; 2] {
        let sr = self.sr;
        let x = [(x[0] * self.input) as f64, (x[1] * self.input) as f64];
        for c in 0..2 {
            meters.input[c] = meters.input[c].max(x[c].abs() as f32);
        }
        let mut y = self.cuts.process(x);
        y = self.mid_dip.process(y);
        y = self.deesser.process(y, sr);
        meters.deess_gr = meters.deess_gr.max(self.deesser.gr);
        let (yc, gr) = self.comp.process(y, sr);
        meters.comp_gr = meters.comp_gr.max(gr);
        y = self.lows.process(yc);
        y = self.presence.process(y);
        y = self.air.process(y);

        // The parallel paths: saturation (oversampled, so it arrives LATENCY samples late) and
        // the dry vocal and Focus, delayed to match
        let sat = self.sat.process(y);
        let d = self.wet_delay.process(y);
        let mut wet = d;
        for (band, target) in self.focus.iter_mut().zip(self.focus_targets) {
            let f = band.process(d, target, sr);
            wet[0] += f[0];
            wet[1] += f[1];
        }
        let k = self.sat_comp as f64;
        let wet = [(wet[0] + sat[0]) * k, (wet[1] + sat[1]) * k];

        let dry = self.dry_delay.process(x);
        let m = self.mix as f64;
        let g = self.output as f64;
        let out = [((wet[0] * m + dry[0] * (1.0 - m)) * g) as f32, ((wet[1] * m + dry[1] * (1.0 - m)) * g) as f32];
        for c in 0..2 {
            meters.output[c] = meters.output[c].max(out[c].abs());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: f32 = 48_000.0;

    fn chain(s: &BigVocalSettings) -> BigVocal {
        let mut v = BigVocal::new(SR);
        v.set(s, 32);
        v.snap();
        // Let gliding values settle
        for _ in 0..200 {
            v.set(s, 32);
        }
        v
    }

    /// Steady-state gain (dB) of a sine at `freq` and peak `amp` (input and output RMS over the
    /// last half second of two seconds).
    fn gain_db(s: &BigVocalSettings, freq: f32, amp: f32) -> f32 {
        let mut v = chain(s);
        let mut m = BigVocalMeters::default();
        let n = (2.0 * SR) as usize;
        let (mut si, mut so) = (0.0f64, 0.0f64);
        for i in 0..n {
            let x = amp * (TAU * freq * i as f32 / SR).sin();
            let y = v.process([x, x], &mut m);
            if i > n * 3 / 4 {
                si += (x * x) as f64;
                so += (y[0] * y[0]) as f64;
            }
        }
        10.0 * (so / si).log10() as f32
    }

    #[test]
    fn neutral_settings_pass_the_signal_delayed_by_the_latency() {
        let mut v = chain(&BigVocalSettings::default());
        let mut m = BigVocalMeters::default();
        let input: Vec<f32> = (0..4000).map(|i| 0.03 * (TAU * 440.0 * i as f32 / SR).sin() + 0.01 * (TAU * 3100.0 * i as f32 / SR).sin()).collect();
        let out: Vec<f32> = input.iter().map(|&x| v.process([x, x], &mut m)[0]).collect();
        let err = (2000..4000).map(|i| (out[i] - input[i - LATENCY]).abs()).fold(0.0f32, f32::max);
        assert!(err < 2e-4, "{err}");
    }

    #[test]
    fn compress_at_zero_still_levels_a_very_loud_vocal() {
        let s = BigVocalSettings::default();
        // A quiet vocal passes; a very loud one gets a little reduction
        assert!(gain_db(&s, 300.0, 0.03).abs() < 0.1);
        let loud = gain_db(&s, 300.0, 0.9);
        assert!(loud < -1.0 && loud > -4.0, "{loud}");
    }

    #[test]
    fn compress_gets_harder_as_it_goes_up() {
        let at = |c: f32| gain_db(&BigVocalSettings { compress: c, ..Default::default() }, 300.0, 0.4);
        let (g0, g50, g100) = (at(0.0), at(50.0), at(100.0));
        // Makeup puts some level back, but the static curve flattens more and more
        let spread = |c: f32| {
            let s = BigVocalSettings { compress: c, ..Default::default() };
            gain_db(&s, 300.0, 0.1) - gain_db(&s, 300.0, 0.6)
        };
        assert!(spread(100.0) > spread(50.0) && spread(50.0) > spread(0.0), "{g0} {g50} {g100}");
        let (r1, r2) = compress_ratios(1.0);
        assert!((r1 - 5.0).abs() < 1e-4 && (r2 - 20.0).abs() < 1e-4);
    }

    /// Average compressor reduction (dB) over the last second of two, for a vocal-like tone: a
    /// 220 Hz note at `rms_db` with a syllable envelope (4 per second) that peaks 9 dB higher.
    fn vocal_gr(compress: f32, rms_db: f32) -> f32 {
        let mut v = chain(&BigVocalSettings { compress, ..Default::default() });
        let n = (2.0 * SR) as usize;
        let amp = db_to_gain(rms_db) * std::f32::consts::SQRT_2;
        let mut total = 0.0;
        for i in 0..n {
            let t = i as f32 / SR;
            let env = 0.45 + 0.55 * (0.5 - 0.5 * (TAU * 4.0 * t).cos()).powi(2);
            let x = amp * 1.6 * env * (TAU * 220.0 * t).sin();
            let mut m = BigVocalMeters::default();
            v.process([x, x], &mut m);
            if i >= n / 2 {
                total += m.comp_gr;
            }
        }
        total / (n / 2) as f32
    }

    #[test]
    fn compress_goes_from_subtle_to_smashed() {
        let gr: Vec<f32> = [0.0, 30.0, 50.0, 70.0, 100.0].iter().map(|&c| vocal_gr(c, -18.0)).collect();        // A lively vocal at a normal level: only its loudest syllables touched at 0 (the fixed
        // threshold), a few dB at 30, heavy at 70, crushed at 100
        assert!(gr[0] < 2.0, "{gr:?}");
        assert!(gr[1] > 2.0 && gr[1] < 6.0, "{gr:?}");
        assert!(gr[2] > 5.0 && gr[2] < 11.0, "{gr:?}");
        assert!(gr[3] > 9.0, "{gr:?}");
        assert!(gr[4] > 15.0, "{gr:?}");
        // A quiet take still gets smashed at the top
        assert!(vocal_gr(100.0, -26.0) > 9.0);
    }

    #[test]
    fn filters_and_their_off_positions() {
        let quiet = 0.03;
        let lo = BigVocalSettings { lo_cut_hz: 120.0, ..Default::default() };
        assert!(gain_db(&lo, 40.0, quiet) < -25.0);
        assert!(gain_db(&lo, 1000.0, quiet).abs() < 0.2);
        let hi = BigVocalSettings { hi_cut_hz: 2000.0, ..Default::default() };
        assert!(gain_db(&hi, 8000.0, quiet) < -20.0);
        assert!(gain_db(&hi, 200.0, quiet).abs() < 0.2);
        // Off: right at the ends nothing is cut
        let off = BigVocalSettings { lo_cut_hz: LO_CUT_MIN_HZ, hi_cut_hz: HI_CUT_MAX_HZ, ..Default::default() };
        assert!(gain_db(&off, 25.0, quiet).abs() < 0.1);
    }

    #[test]
    fn mid_dip_cuts_six_and_a_half_db() {
        let s = BigVocalSettings { mid_dip_hz: 500.0, ..Default::default() };
        let g = gain_db(&s, 500.0, 0.03);
        assert!((g - MID_DIP_DB).abs() < 0.2, "{g}");
        assert!(gain_db(&s, 4000.0, 0.03).abs() < 0.3);
    }

    #[test]
    fn eq_bands_sit_on_their_frequencies() {
        let p = BigVocalSettings { presence_db: 6.0, ..Default::default() };
        assert!((gain_db(&p, 3000.0, 0.02) - 6.0).abs() < 0.3);
        let l = BigVocalSettings { lows_db: 6.0, ..Default::default() };
        assert!((gain_db(&l, 80.0, 0.02) - 6.0).abs() < 0.5);
        let a = BigVocalSettings { air_db: 6.0, ..Default::default() };
        assert!(gain_db(&a, 1000.0, 0.02).abs() < 0.3);
        assert!(gain_db(&a, 18000.0, 0.02) > 4.0);
    }

    #[test]
    fn deesser_takes_down_sibilance_only() {
        // Against the same chain without it (Compress at 0 already levels these tones a little)
        let s = BigVocalSettings { deesser: 70.0, ..Default::default() };
        let base = BigVocalSettings::default();
        assert!(gain_db(&s, 6000.0, 0.3) - gain_db(&base, 6000.0, 0.3) < -6.0);
        assert!((gain_db(&s, 400.0, 0.3) - gain_db(&base, 400.0, 0.3)).abs() < 0.2);
        // Off at zero
        assert!(gain_db(&BigVocalSettings::default(), 6000.0, 0.05).abs() < 0.1);
    }

    #[test]
    fn focus_lifts_the_front_of_a_note_more_than_its_sustain() {
        let s = BigVocalSettings { focus: 1, ..Default::default() };
        let mut v = chain(&s);
        let mut m = BigVocalMeters::default();
        let level = |v: &mut BigVocal, m: &mut BigVocalMeters, from: usize, to: usize| {
            let mut e = 0.0f64;
            for i in from..to {
                let x = 0.1 * (TAU * 1000.0 * i as f32 / SR).sin();
                let y = v.process([x, x], m)[0];
                e += (y * y) as f64;
            }
            10.0 * (e / (to - from) as f64 / 0.005).log10() as f32
        };
        let front = level(&mut v, &mut m, 0, 480);
        let _ = level(&mut v, &mut m, 480, 24_000);
        let sustain = level(&mut v, &mut m, 24_000, 48_000);
        assert!(front > sustain + 2.0, "front {front}, sustain {sustain}");
        assert!(sustain > 0.5, "the band is still lifted a little: {sustain}");
        // Focus 2 sits an octave up: less lift at 1 kHz than Focus 1 has at its center
        let f2 = gain_db(&BigVocalSettings { focus: 2, ..Default::default() }, 2000.0, 0.1);
        let f2_at_1k = gain_db(&BigVocalSettings { focus: 2, ..Default::default() }, 1000.0, 0.1);
        let off = gain_db(&BigVocalSettings::default(), 2000.0, 0.1);
        assert!(f2 > off + 0.5 && f2 > f2_at_1k, "focus 2 at 2 kHz {f2}, at 1 kHz {f2_at_1k}, off {off}");
        // The amount scales the lift
        let none = gain_db(&BigVocalSettings { focus: 1, focus_amount: 0.0, ..Default::default() }, 1000.0, 0.1) - gain_db(&BigVocalSettings::default(), 1000.0, 0.1);
        assert!(none.abs() < 0.05, "{none}");
    }

    /// Harmonic levels (dB relative to the fundamental) of a 200 Hz tone.
    fn harmonics(s: &BigVocalSettings) -> (f32, f32) {
        let mut v = chain(s);
        let mut m = BigVocalMeters::default();
        let n = 48_000;
        let y: Vec<f32> = (0..n).map(|i| v.process([0.25 * (TAU * 200.0 * i as f32 / SR).sin(); 2], &mut m)[0]).collect();
        let tail = &y[n / 2..];
        let mag = |f: f32| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, v) in tail.iter().enumerate() {
                let p = (TAU * f * i as f32 / SR) as f64;
                re += *v as f64 * p.cos();
                im += *v as f64 * p.sin();
            }
            (re * re + im * im).sqrt()
        };
        let h1 = mag(200.0);
        (20.0 * (mag(400.0) / h1).log10() as f32, 20.0 * (mag(600.0) / h1).log10() as f32)
    }

    #[test]
    fn tube_adds_even_and_solid_state_odd_harmonics() {
        let (clean2, clean3) = harmonics(&BigVocalSettings::default());
        assert!(clean2 < -80.0 && clean3 < -80.0, "{clean2} {clean3}");
        let (t2, t3) = harmonics(&BigVocalSettings { tube: 60.0, ..Default::default() });
        assert!(t2 > -40.0 && t2 > t3, "tube: 2nd {t2}, 3rd {t3}");
        let (s2, s3) = harmonics(&BigVocalSettings { solid_state: 60.0, ..Default::default() });
        assert!(s3 > -40.0 && s3 > s2 + 20.0, "solid state: 2nd {s2}, 3rd {s3}");
        // More knob, more distortion
        let (_, s3_low) = harmonics(&BigVocalSettings { solid_state: 10.0, ..Default::default() });
        assert!(s3_low < s3 - 6.0, "{s3_low} vs {s3}");
    }

    #[test]
    fn saturation_filters_shape_only_the_saturation() {
        // With the saturation's HiCut low, a high tone gets little saturation added
        let high = |hi: f32| gain_db(&BigVocalSettings { tube: 100.0, sat_hi_cut_hz: hi, ..Default::default() }, 8000.0, 0.05);
        let open = high(HI_CUT_MAX_HZ);
        let cut = high(1200.0);
        assert!(open > cut + 1.0, "{open} {cut}");
    }

    #[test]
    fn mix_at_zero_is_the_input() {
        let s = BigVocalSettings { mix: 0.0, compress: 100.0, tube: 80.0, presence_db: 9.0, ..Default::default() };
        let mut v = chain(&s);
        let mut m = BigVocalMeters::default();
        let input: Vec<f32> = (0..3000).map(|i| 0.5 * (TAU * 300.0 * i as f32 / SR).sin()).collect();
        let out: Vec<f32> = input.iter().map(|&x| v.process([x, x], &mut m)[0]).collect();
        let err = (1000..3000).map(|i| (out[i] - input[i - LATENCY]).abs()).fold(0.0f32, f32::max);
        assert!(err < 1e-5, "{err}");
    }

    #[test]
    fn makeup_tables_match_the_nominal_level() {
        for curve in [tube_curve as fn(f32) -> f32, solid_curve] {
            let t = makeup_table(curve);
            assert!((t[0] - 1.0).abs() < 0.05, "{}", t[0]);
            assert!(t[30] < t[0]);
        }
    }
}
