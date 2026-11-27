//! The Session Series delay and reverb console (S-Space): four delays feeding four reverbs
//! through a routing matrix, each processor on its own fader strip.
//!
//! Signal flow:
//!
//! input gain → delays (Tape, Throw, Slap, Crowd) → output filters → fader → mute
//!   → to the mix (Out, with its own level) and/or to any reverbs (A to D, each with a send
//!     level) → reverbs (Plate, Room, Hall, Space) → output filters → fader → mute → the mix.
//!
//! The wet mix is blended with the dry signal (Mix) and trimmed (Output).
//!
//! - A reverb that no delay is routed to gets the dry input. Once any delay is routed to it,
//!   it hears only the delays sent to it, so the delay and reverb run in series.
//! - Mute switches a processor off entirely, sends included. Solo only decides what reaches the
//!   mix, so a soloed reverb is still fed by its delays.
//! - **Tape** and **Throw**: two taps (Tap 1 left, Tap 2 right), each with its own time (or
//!   note value) and feedback, and Offset pivoting them apart by up to 20 %. Repeats run through
//!   a band-limited, saturating, lossy loop, so they degrade and fall away quickly. Tape is fat
//!   and warm with a low thump; Throw is the same loop with a mid-focused curve that cuts
//!   through. Throw's input can be opened only while its trigger is held.
//! - **Slap**: one tape echo; the tape speed (7.5, 15 or 30 ips) picks its EQ curve.
//! - **Crowd**: a short smear into twelve taps, each later, quieter, darker and panned wider,
//!   spread from Tight (5 to 45 ms) to Wide (12 to 240 ms): a thickening, not a rhythm.
//! - **Plate**, **Room**, **Hall** and **Space**: eight-line feedback delay networks with
//!   separate low, mid and high decay times (RT Low and RT High scale the reverb time). Space
//!   adds early reflections and Decay, which cuts the tail short, up to a gated reverb.
//! - **MOD** (every processor): one knob, four depth zones, the rate rising through each zone.
//!   Delays modulate their tap times; reverbs their delay lines plus a chorus on the tail.
//!
//! Processors that have gone quiet sleep until their input returns.

use crate::florence::{high_pass2, high_shelf, low_pass2, low_shelf, peaking};
use crate::{coef, db_to_gain};
use craft_dsp::filter::{Biquad, BiquadState};
use craft_dsp::tempo::NOTES;
use std::f32::consts::TAU;

/// Tape, Throw, Slap and Crowd.
pub const DELAYS: usize = 4;
/// Plate, Room, Hall and Space (A to D).
pub const REVERBS: usize = 4;
/// Fader and send levels at or below this are off (shown as -inf).
pub const OFF_DB: f32 = -60.0;
pub const MAX_DELAY_MS: f32 = 5000.0;
pub const MAX_PREDELAY_MS: f32 = 1000.0;
/// Offset pivots the taps apart by up to this much.
pub const MAX_OFFSET: f32 = 0.2;
/// Slap tape speeds (inches per second).
pub const SLAP_IPS: [f32; 3] = [7.5, 15.0, 30.0];
/// The distance between the record and play heads (inches) that sets each speed's slap time.
const HEAD_GAP_IN: f32 = 2.5;
pub const CROWD_TAPS: usize = 12;
/// Space's Decay range: the low end leaves the tail alone, the top gates it.
pub const DECAY_MIN: f32 = 0.04;
pub const DECAY_MAX: f32 = 3.5;
/// Signals below this count as silence.
const SILENT: f32 = 1e-9;
/// Tails below this have died away.
const TAIL_FLOOR: f32 = 1e-6;
/// Mute, solo and routing changes fade over this long (ms).
const SWITCH_MS: f32 = 10.0;
/// Modulation depth at the top zone: delay taps (ms) and the reverb chorus (ms).
const DELAY_MOD_MS: f32 = 2.5;
const CHORUS_MOD_MS: f32 = 3.0;

/// The slap time of a tape speed (ms).
pub fn slap_ms(vso: usize) -> f32 {
    HEAD_GAP_IN / SLAP_IPS[vso.min(2)] * 1000.0
}

/// The depth (0 to 1) and rate (Hz) of a MOD knob position (0 to 100): four zones of rising
/// depth, the rate going from slow to fast within each zone. 0 is off.
pub fn mod_shape(knob: f32) -> (f32, f32) {
    if knob <= 0.0 {
        return (0.0, 0.0);
    }
    let k = knob.min(100.0);
    let zone = ((k / 25.0).ceil() as usize).clamp(1, 4);
    let t = (k - 25.0 * (zone - 1) as f32) / 25.0;
    (zone as f32 / 4.0, 0.1 * 60f32.powf(t))
}

/// The gain of a fader or send level (off at the bottom).
pub fn level_gain(db: f32) -> f32 {
    if db <= OFF_DB + 0.05 { 0.0 } else { db_to_gain(db) }
}

/// The tap times (ms) of a pair after Offset: Tap 1 lengthened, Tap 2 shortened.
pub fn offset_times(t1: f32, t2: f32, offset: f32) -> [f32; 2] {
    let o = offset.clamp(0.0, MAX_OFFSET);
    [(t1 * (1.0 + o)).clamp(1.0, MAX_DELAY_MS), (t2 * (1.0 - o)).clamp(1.0, MAX_DELAY_MS)]
}

// --- Settings -------------------------------------------------------------------------------

/// The controls every processor strip has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StripSettings {
    pub fader_db: f32,
    pub hp_hz: f32,
    pub lp_hz: f32,
    pub solo: bool,
    pub mute: bool,
    /// MOD knob, 0 to 100.
    pub modulation: f32,
}

impl Default for StripSettings {
    fn default() -> Self {
        Self { fader_db: OFF_DB, hp_hz: 20.0, lp_hz: 20_000.0, solo: false, mute: false, modulation: 0.0 }
    }
}

/// Where a delay goes: any of the reverbs (each with a send level) and/or the mix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteSettings {
    pub to: [bool; REVERBS],
    pub send_db: [f32; REVERBS],
    pub out: bool,
    pub out_db: f32,
}

impl Default for RouteSettings {
    fn default() -> Self {
        Self { to: [false; REVERBS], send_db: [0.0; REVERBS], out: true, out_db: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TapSettings {
    pub ms: f32,
    pub sync: bool,
    /// Index into [`NOTES`].
    pub note: usize,
    /// 0 to 1.
    pub feedback: f32,
}

impl TapSettings {
    fn time_ms(&self, bpm: f32) -> f32 {
        if self.sync {
            NOTES[self.note.min(NOTES.len() - 1)].1 * 60_000.0 / bpm.clamp(20.0, 999.0)
        } else {
            self.ms
        }
        .clamp(1.0, MAX_DELAY_MS)
    }
}

impl Default for TapSettings {
    fn default() -> Self {
        Self { ms: 250.0, sync: false, note: 12, feedback: 0.2 }
    }
}

/// Tape and Throw.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EchoSettings {
    pub taps: [TapSettings; 2],
    /// 0 to [`MAX_OFFSET`].
    pub offset: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlapSettings {
    pub tap: TapSettings,
    /// Tape speed index into [`SLAP_IPS`] (picks the EQ curve).
    pub vso: usize,
}

impl Default for SlapSettings {
    fn default() -> Self {
        Self { tap: TapSettings { ms: slap_ms(1), feedback: 0.15, ..Default::default() }, vso: 1 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbSettings {
    pub predelay_ms: f32,
    pub time_s: f32,
    /// Low and high decay times relative to the reverb time.
    pub rt_low: f32,
    pub rt_high: f32,
    /// Space only: [`DECAY_MIN`] (natural) to [`DECAY_MAX`] (gated).
    pub decay: f32,
}

impl Default for ReverbSettings {
    fn default() -> Self {
        Self { predelay_ms: 10.0, time_s: 2.0, rt_low: 1.0, rt_high: 0.6, decay: DECAY_MIN }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpaceSettings {
    pub input_db: f32,
    pub output_db: f32,
    /// Wet/dry, 0 to 1.
    pub mix: f32,
    pub bpm: f32,
    /// Tape, Throw, Slap, Crowd.
    pub delay_strips: [StripSettings; DELAYS],
    pub routes: [RouteSettings; DELAYS],
    pub tape: EchoSettings,
    pub throw: EchoSettings,
    /// Throw's input opens only while `throw_trigger` is held.
    pub throw_gated: bool,
    pub throw_trigger: bool,
    pub slap: SlapSettings,
    /// Crowd: 0 (Tight) to 1 (Wide).
    pub crowd_width: f32,
    /// Plate, Room, Hall, Space.
    pub reverb_strips: [StripSettings; REVERBS],
    pub reverbs: [ReverbSettings; REVERBS],
    /// A mono source (the right input is ignored).
    pub mono_in: bool,
}

impl Default for SpaceSettings {
    fn default() -> Self {
        Self {
            input_db: 0.0,
            output_db: 0.0,
            mix: 1.0,
            bpm: 120.0,
            delay_strips: [StripSettings::default(); DELAYS],
            routes: [RouteSettings::default(); DELAYS],
            tape: EchoSettings::default(),
            throw: EchoSettings::default(),
            throw_gated: false,
            throw_trigger: false,
            slap: SlapSettings::default(),
            crowd_width: 0.5,
            reverb_strips: [StripSettings::default(); REVERBS],
            reverbs: [ReverbSettings::default(); REVERBS],
            mono_in: false,
        }
    }
}

/// Peaks since the meters were last read.
#[derive(Debug, Clone, Copy, Default)]
pub struct SpaceMeters {
    /// After the input gain, linear.
    pub input: [f32; 2],
    pub output: [f32; 2],
    /// Each processor's output after its fader (delays, then reverbs), linear.
    pub strips: [f32; DELAYS + REVERBS],
}

// --- Building blocks ------------------------------------------------------------------------

/// A delay line read at fractional delays.
#[derive(Debug, Clone)]
struct Line {
    buf: Vec<f32>,
    write: usize,
}

impl Line {
    fn new(cap: usize) -> Self {
        Self { buf: vec![0.0; cap.max(4)], write: 0 }
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    #[inline]
    fn push(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write += 1;
        if self.write == self.buf.len() {
            self.write = 0;
        }
    }

    /// The signal `d` samples ago (1 is the newest sample), linearly interpolated.
    #[inline]
    fn read(&self, d: f32) -> f32 {
        let cap = self.buf.len();
        let d = d.clamp(1.0, (cap - 2) as f32);
        let di = d as usize;
        let frac = d - di as f32;
        let a = self.buf[(self.write + cap - di) % cap];
        let b = self.buf[(self.write + cap - di - 1) % cap];
        a + (b - a) * frac
    }
}

#[derive(Debug, Clone)]
struct Allpass {
    buf: Vec<f32>,
    pos: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], pos: 0 }
    }

    #[inline]
    fn process(&mut self, x: f32, g: f32) -> f32 {
        let d = self.buf[self.pos];
        let v = x + g * d;
        self.buf[self.pos] = v;
        self.pos = (self.pos + 1) % self.buf.len();
        d - g * v
    }
}

fn one_pole_k(hz: f32, sr: f32) -> f32 {
    1.0 - (-TAU * hz.min(sr * 0.45) / sr).exp()
}

/// A sine LFO.
#[derive(Debug, Clone, Copy, Default)]
struct Lfo {
    phase: f32,
    step: f32,
}

impl Lfo {
    fn set_rate(&mut self, hz: f32, sr: f32) {
        self.step = hz / sr;
    }

    #[inline]
    fn next(&mut self) -> f32 {
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        self.phase
    }
}

#[inline]
fn sine(phase: f32) -> f32 {
    (TAU * phase).sin()
}

/// A value gliding to its target at a fixed rate per sample (switches and routing).
#[derive(Debug, Clone, Copy, Default)]
struct Ramp {
    value: f32,
    target: f32,
}

impl Ramp {
    #[inline]
    fn next(&mut self, k: f32) -> f32 {
        self.value += (self.target - self.value) * k;
        if (self.value - self.target).abs() < 1e-5 {
            self.value = self.target;
        }
        self.value
    }

    fn snap(&mut self) {
        self.value = self.target;
    }
}

/// A processor's output high-pass and low-pass (12 dB/octave each; off at the ends).
#[derive(Debug, Clone)]
struct StripFilter {
    hp_hz: f32,
    lp_hz: f32,
    hp: Option<Biquad>,
    lp: Option<Biquad>,
    hp_state: [BiquadState; 2],
    lp_state: [BiquadState; 2],
}

impl StripFilter {
    fn new() -> Self {
        Self { hp_hz: 0.0, lp_hz: 0.0, hp: None, lp: None, hp_state: Default::default(), lp_state: Default::default() }
    }

    fn set(&mut self, hp_hz: f32, lp_hz: f32, sr: f32) {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        if (hp_hz - self.hp_hz).abs() > self.hp_hz * 0.002 {
            self.hp_hz = hp_hz;
            self.hp = (hp_hz > 20.5).then(|| high_pass2(hp_hz as f64, q, sr as f64));
        }
        if (lp_hz - self.lp_hz).abs() > self.lp_hz * 0.002 {
            self.lp_hz = lp_hz;
            self.lp = (lp_hz < 19_900.0 && lp_hz < sr * 0.45).then(|| low_pass2(lp_hz as f64, q, sr as f64));
        }
    }

    fn reset(&mut self) {
        self.hp_state.iter_mut().chain(self.lp_state.iter_mut()).for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut y = x;
        if let Some(hp) = &self.hp {
            for c in 0..2 {
                y[c] = self.hp_state[c].process(hp, y[c] as f64) as f32;
            }
        }
        if let Some(lp) = &self.lp {
            for c in 0..2 {
                y[c] = self.lp_state[c].process(lp, y[c] as f64) as f32;
            }
        }
        y
    }
}

/// Puts a processor to sleep once its input is silent and its output has died away for longer
/// than everything it can still hold.
#[derive(Debug, Clone, Copy)]
struct Sleep {
    quiet: usize,
    asleep: bool,
}

impl Sleep {
    fn new() -> Self {
        Self { quiet: 0, asleep: true }
    }

    /// Returns true when the processor should be cleared and put to sleep.
    #[inline]
    fn update(&mut self, input: f32, output: f32, memory: usize) -> bool {
        if input.abs() > SILENT || output.abs() > TAIL_FLOOR {
            self.quiet = 0;
            false
        } else {
            self.quiet += 1;
            if self.quiet > memory {
                self.asleep = true;
                return true;
            }
            false
        }
    }
}

// --- Tape and Throw -------------------------------------------------------------------------

/// The sound of an echo's repeat loop.
#[derive(Debug, Clone, Copy)]
struct EchoVoice {
    loop_hp: f32,
    loop_lp: f32,
    drive: f32,
    /// Tape loss on each pass round the loop, so the repeats fall away even at high feedback.
    loss: f32,
    /// A bell on the output: Tape's low thump, Throw's mid push.
    bell_hz: f64,
    bell_db: f64,
    bell_q: f64,
}

// The same warm, saturated tape loop; Throw is band-passed and pushed in the mids to cut through.
const TAPE_VOICE: EchoVoice = EchoVoice { loop_hp: 80.0, loop_lp: 3200.0, drive: 1.8, loss: 0.8, bell_hz: 140.0, bell_db: 4.5, bell_q: 0.8 };
const THROW_VOICE: EchoVoice = EchoVoice { loop_hp: 280.0, loop_lp: 4200.0, drive: 1.7, loss: 0.82, bell_hz: 1300.0, bell_db: 4.0, bell_q: 0.8 };

/// A two-tap echo: Tap 1 on the left, Tap 2 on the right, each with its own loop.
#[derive(Debug, Clone)]
struct Echo {
    voice: EchoVoice,
    sr: f32,
    lines: [Line; 2],
    time: [f32; 2],
    target: [f32; 2],
    feedback: [f32; 2],
    hp_lp: [f32; 2],
    lp: [f32; 2],
    hp_k: f32,
    lp_k: f32,
    bell: Biquad,
    bell_state: [BiquadState; 2],
    lfo: Lfo,
    depth: f32,
    gate: Ramp,
    glide_k: f32,
    sleep: Sleep,
}

impl Echo {
    fn new(voice: EchoVoice, sr: f32) -> Self {
        let cap = ((MAX_DELAY_MS + DELAY_MOD_MS + 10.0) * 0.001 * sr) as usize;
        Self {
            voice,
            sr,
            lines: [Line::new(cap), Line::new(cap)],
            time: [0.25 * sr; 2],
            target: [0.25 * sr; 2],
            feedback: [0.0; 2],
            hp_lp: [0.0; 2],
            lp: [0.0; 2],
            hp_k: one_pole_k(voice.loop_hp, sr),
            lp_k: one_pole_k(voice.loop_lp, sr),
            bell: peaking(voice.bell_hz, voice.bell_db, voice.bell_q, sr as f64),
            bell_state: Default::default(),
            lfo: Lfo::default(),
            depth: 0.0,
            gate: Ramp { value: 1.0, target: 1.0 },
            glide_k: coef(120.0, sr),
            sleep: Sleep::new(),
        }
    }

    fn set(&mut self, s: &EchoSettings, bpm: f32, modulation: f32, open: bool) {
        let t = offset_times(s.taps[0].time_ms(bpm), s.taps[1].time_ms(bpm), s.offset);
        self.target = t.map(|ms| ms * 0.001 * self.sr);
        self.feedback = [s.taps[0].feedback.clamp(0.0, 1.0), s.taps[1].feedback.clamp(0.0, 1.0)];
        let (depth, rate) = mod_shape(modulation);
        self.depth = depth * DELAY_MOD_MS * 0.001 * self.sr;
        self.lfo.set_rate(rate, self.sr);
        self.gate.target = open as u8 as f32;
    }

    fn snap(&mut self) {
        self.time = self.target;
        self.gate.snap();
    }

    fn clear(&mut self) {
        self.lines.iter_mut().for_each(Line::clear);
        self.hp_lp = [0.0; 2];
        self.lp = [0.0; 2];
        self.bell_state.iter_mut().for_each(|s| s.reset());
    }

    fn reset(&mut self) {
        self.clear();
        self.sleep = Sleep::new();
        self.snap();
    }

    #[inline]
    fn process(&mut self, x: f32, gate_k: f32) -> [f32; 2] {
        let x = x * self.gate.next(gate_k);
        if self.sleep.asleep {
            if x.abs() <= SILENT {
                return [0.0; 2];
            }
            self.sleep.asleep = false;
            self.time = self.target;
        }
        let phase = self.lfo.next();
        let v = self.voice;
        let mut out = [0.0f32; 2];
        let mut loudest = 0.0f32;
        for c in 0..2 {
            self.time[c] += (self.target[c] - self.time[c]) * self.glide_k;
            let m = if self.depth > 0.0 { self.depth * (1.0 + sine(phase + c as f32 * 0.25)) * 0.5 } else { 0.0 };
            let r = self.lines[c].read(self.time[c] + m);
            // The loop: band-limited, saturated and lossy, so each repeat is darker and softer
            let w = x + self.feedback[c] * v.loss * r;
            self.hp_lp[c] += (w - self.hp_lp[c]) * self.hp_k;
            self.lp[c] += (w - self.hp_lp[c] - self.lp[c]) * self.lp_k;
            self.lines[c].push((self.lp[c] * v.drive).tanh() / v.drive);
            out[c] = self.bell_state[c].process(&self.bell, r as f64) as f32;
            loudest = loudest.max(r.abs());
        }
        let memory = (self.time[0].max(self.time[1]) + self.depth) as usize + 64;
        if self.sleep.update(x, loudest, memory) {
            self.clear();
        }
        out
    }
}

// --- Slap -----------------------------------------------------------------------------------

/// A tape speed's EQ curve: loop band limits and drive, and the head bump on the output.
#[derive(Debug, Clone, Copy)]
struct SlapVoice {
    loop_hp: f32,
    loop_lp: f32,
    drive: f32,
    bump_hz: f64,
    bump_db: f64,
}

const SLAP_VOICES: [SlapVoice; 3] = [
    SlapVoice { loop_hp: 40.0, loop_lp: 4000.0, drive: 1.7, bump_hz: 60.0, bump_db: 3.0 },
    SlapVoice { loop_hp: 35.0, loop_lp: 9000.0, drive: 1.35, bump_hz: 90.0, bump_db: 2.0 },
    SlapVoice { loop_hp: 50.0, loop_lp: 14000.0, drive: 1.15, bump_hz: 140.0, bump_db: 1.5 },
];

#[derive(Debug, Clone)]
struct Slap {
    sr: f32,
    vso: usize,
    line: Line,
    time: f32,
    target: f32,
    feedback: f32,
    hp_lp: f32,
    lp: f32,
    hp_k: f32,
    lp_k: f32,
    drive: f32,
    bump: Biquad,
    bump_state: BiquadState,
    lfo: Lfo,
    depth: f32,
    glide_k: f32,
    sleep: Sleep,
}

impl Slap {
    fn new(sr: f32) -> Self {
        let cap = ((MAX_DELAY_MS + DELAY_MOD_MS + 10.0) * 0.001 * sr) as usize;
        let mut s = Self {
            sr,
            vso: usize::MAX,
            line: Line::new(cap),
            time: 0.1 * sr,
            target: 0.1 * sr,
            feedback: 0.0,
            hp_lp: 0.0,
            lp: 0.0,
            hp_k: 0.0,
            lp_k: 0.0,
            drive: 1.0,
            bump: Biquad::IDENTITY,
            bump_state: BiquadState::default(),
            lfo: Lfo::default(),
            depth: 0.0,
            glide_k: coef(120.0, sr),
            sleep: Sleep::new(),
        };
        s.voice(1);
        s
    }

    fn voice(&mut self, vso: usize) {
        if vso == self.vso {
            return;
        }
        self.vso = vso;
        let v = SLAP_VOICES[vso.min(2)];
        self.hp_k = one_pole_k(v.loop_hp, self.sr);
        self.lp_k = one_pole_k(v.loop_lp, self.sr);
        self.drive = v.drive;
        self.bump = peaking(v.bump_hz, v.bump_db, 0.9, self.sr as f64);
    }

    fn set(&mut self, s: &SlapSettings, bpm: f32, modulation: f32) {
        self.voice(s.vso);
        self.target = s.tap.time_ms(bpm) * 0.001 * self.sr;
        self.feedback = s.tap.feedback.clamp(0.0, 1.0);
        let (depth, rate) = mod_shape(modulation);
        self.depth = depth * DELAY_MOD_MS * 0.001 * self.sr;
        self.lfo.set_rate(rate, self.sr);
    }

    fn clear(&mut self) {
        self.line.clear();
        self.hp_lp = 0.0;
        self.lp = 0.0;
        self.bump_state.reset();
    }

    fn reset(&mut self) {
        self.clear();
        self.sleep = Sleep::new();
        self.time = self.target;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        if self.sleep.asleep {
            if x.abs() <= SILENT {
                return 0.0;
            }
            self.sleep.asleep = false;
            self.time = self.target;
        }
        self.time += (self.target - self.time) * self.glide_k;
        let phase = self.lfo.next();
        let m = if self.depth > 0.0 { self.depth * (1.0 + sine(phase)) * 0.5 } else { 0.0 };
        let r = self.line.read(self.time + m);
        let w = x + self.feedback * r;
        self.hp_lp += (w - self.hp_lp) * self.hp_k;
        self.lp += (w - self.hp_lp - self.lp) * self.lp_k;
        self.line.push((self.lp * self.drive).tanh() / self.drive);
        let y = self.bump_state.process(&self.bump, r as f64) as f32;
        if self.sleep.update(x, r, (self.time + self.depth) as usize + 64) {
            self.clear();
        }
        y
    }
}

// --- Crowd ----------------------------------------------------------------------------------

/// First and last tap times (ms) at Tight and at Wide: short enough to thicken, not repeat.
const CROWD_FIRST_MS: [f32; 2] = [5.0, 12.0];
const CROWD_LAST_MS: [f32; 2] = [45.0, 240.0];
/// The input smear (ms) that blurs the taps together.
const CROWD_BLUR_MS: [f32; 2] = [1.7, 2.9];
const CROWD_BLUR_G: f32 = 0.55;

#[derive(Debug, Clone)]
struct Crowd {
    sr: f32,
    blur: [Allpass; 2],
    line: Line,
    /// Tap times (samples), gains, pans (left and right gains) and darkening filters.
    times: [f32; CROWD_TAPS],
    gains: [f32; CROWD_TAPS],
    pans: [[f32; 2]; CROWD_TAPS],
    lp_k: [f32; CROWD_TAPS],
    lp: [f32; CROWD_TAPS],
    lfo: Lfo,
    depth: f32,
    sleep: Sleep,
}

impl Crowd {
    fn new(sr: f32) -> Self {
        let cap = ((CROWD_LAST_MS[1] + DELAY_MOD_MS + 10.0) * 0.001 * sr) as usize;
        let n = CROWD_TAPS as f32 - 1.0;
        let raw: [f32; CROWD_TAPS] = std::array::from_fn(|k| (-2.2 * k as f32 / n).exp());
        let norm = 1.0 / raw.iter().map(|g| g * g).sum::<f32>().sqrt();
        let mut c = Self {
            sr,
            blur: CROWD_BLUR_MS.map(|ms| Allpass::new((ms * 0.001 * sr) as usize)),
            line: Line::new(cap),
            times: [0.0; CROWD_TAPS],
            gains: raw.map(|g| g * norm * 1.4),
            pans: std::array::from_fn(|k| {
                // Alternating sides, spreading wider as the taps get later
                let spread = 0.35 + 0.65 * k as f32 / n;
                let p = if k % 2 == 0 { -spread } else { spread };
                let a = (p + 1.0) * std::f32::consts::FRAC_PI_4;
                [a.cos(), a.sin()]
            }),
            lp_k: std::array::from_fn(|k| one_pole_k(6000.0 * (1800.0f32 / 6000.0).powf(k as f32 / n), sr)),
            lp: [0.0; CROWD_TAPS],
            lfo: Lfo::default(),
            depth: 0.0,
            sleep: Sleep::new(),
        };
        c.set(0.5, 0.0);
        c
    }

    fn set(&mut self, width: f32, modulation: f32) {
        let w = width.clamp(0.0, 1.0);
        let first = CROWD_FIRST_MS[0] + (CROWD_FIRST_MS[1] - CROWD_FIRST_MS[0]) * w;
        let last = CROWD_LAST_MS[0] + (CROWD_LAST_MS[1] - CROWD_LAST_MS[0]) * w;
        let ratio = (last / first).powf(1.0 / (CROWD_TAPS as f32 - 1.0));
        for k in 0..CROWD_TAPS {
            self.times[k] = first * ratio.powi(k as i32) * 0.001 * self.sr;
        }
        let (depth, rate) = mod_shape(modulation);
        self.depth = depth * DELAY_MOD_MS * 0.001 * self.sr;
        self.lfo.set_rate(rate, self.sr);
    }

    fn clear(&mut self) {
        self.blur.iter_mut().for_each(|a| a.buf.fill(0.0));
        self.line.clear();
        self.lp = [0.0; CROWD_TAPS];
    }

    fn reset(&mut self) {
        self.clear();
        self.sleep = Sleep::new();
    }

    #[inline]
    fn process(&mut self, x: f32) -> [f32; 2] {
        if self.sleep.asleep {
            if x.abs() <= SILENT {
                return [0.0; 2];
            }
            self.sleep.asleep = false;
        }
        let smeared = self.blur.iter_mut().fold(x, |s, a| a.process(s, CROWD_BLUR_G));
        self.line.push(smeared);
        let phase = self.lfo.next();
        let mut out = [0.0f32; 2];
        let mut loudest = 0.0f32;
        for k in 0..CROWD_TAPS {
            let m = if self.depth > 0.0 { self.depth * (1.0 + sine(phase + k as f32 * 0.13)) * 0.5 } else { 0.0 };
            let r = self.line.read(self.times[k] + m);
            self.lp[k] += (r - self.lp[k]) * self.lp_k[k];
            let s = self.lp[k] * self.gains[k];
            out[0] += s * self.pans[k][0];
            out[1] += s * self.pans[k][1];
            loudest = loudest.max(r.abs());
        }
        if self.sleep.update(x, loudest, (self.times[CROWD_TAPS - 1] + self.depth) as usize + 64) {
            self.clear();
        }
        out
    }
}

// --- Reverbs --------------------------------------------------------------------------------

const FDN_LINES: usize = 8;
/// Line lengths at 48 kHz and size 1 (samples).
const FDN_LENGTHS: [f32; FDN_LINES] = [1433.0, 1601.0, 1867.0, 2053.0, 2251.0, 2399.0, 2617.0, 2797.0];
const FDN_SIGNS_L: [f32; FDN_LINES] = [1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0];
const FDN_SIGNS_R: [f32; FDN_LINES] = [1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0];
/// Input diffuser delays (ms) for the left and right sides.
const DIFFUSERS: [[f32; 4]; 2] = [[4.77, 3.59, 12.73, 9.31], [4.91, 3.71, 12.97, 9.53]];
/// The decay bands' crossovers (Hz).
const LOW_HZ: f32 = 250.0;
const HIGH_HZ: f32 = 4000.0;
/// Always-on line modulation (samples at 48 kHz), and the most the MOD knob adds.
const LINE_MOD: f32 = 1.5;
const LINE_MOD_MAX: f32 = 10.0;
/// How non-linear Space is with Decay at the bottom (1 at the top).
const GATE_MIN: f32 = 0.3;
/// Keeps Hall's build taps at about unity in total power.
const BUILD_NORM: f32 = 0.55;
/// Early reflections: (ms, gain, side). Room's are close and hard, a lively live room;
/// Space's are a burst ahead of its held tail.
const ROOM_EARLY: &[(f32, f32, usize)] = &[(2.3, 0.8, 0), (3.9, 0.75, 1), (5.6, 0.7, 1), (7.4, 0.66, 0), (9.8, 0.6, 0), (12.1, 0.55, 1), (15.3, 0.5, 0), (18.6, 0.45, 1), (22.0, 0.4, 0), (26.5, 0.35, 1)];
const SPACE_EARLY: &[(f32, f32, usize)] = &[(7.5, 0.7, 0), (11.9, 0.62, 1), (18.8, 0.55, 0), (24.6, 0.5, 1), (32.6, 0.42, 0), (41.7, 0.36, 1), (50.6, 0.3, 0), (62.5, 0.25, 1)];
/// Hall's build: the tail is fed through taps (ms, gain) that rise in level, so it swells in
/// after the note rather than starting at full strength.
const HALL_BUILD: &[(f32, f32)] = &[(0.0, 0.12), (24.0, 0.22), (52.0, 0.34), (85.0, 0.48), (124.0, 0.64), (170.0, 0.82), (225.0, 1.0)];

#[derive(Debug, Clone, Copy)]
struct VerbShape {
    size: f32,
    diffusion: f32,
    /// Return level at the fader's 0 dB.
    level_db: f32,
    early: &'static [(f32, f32, usize)],
    early_gain: f32,
    build: &'static [(f32, f32)],
    /// Soft saturation on the return (0 for none): Room's grit.
    grit: f32,
    /// Space: non-linear, held and then cut.
    gated: bool,
}

/// Plate, Room, Hall and Space.
const SHAPES: [VerbShape; REVERBS] = [
    // Dense, bright, smooth and instant: small and heavily diffused, no reflections
    VerbShape { size: 0.62, diffusion: 0.82, level_db: -3.0, early: &[], early_gain: 0.0, build: &[], grit: 0.0, gated: false },
    // Tight, natural and reflective, with a little grit
    VerbShape { size: 0.42, diffusion: 0.55, level_db: -4.0, early: ROOM_EARLY, early_gain: 0.7, build: &[], grit: 1.6, gated: false },
    // Deep, vast and warm, swelling in
    VerbShape { size: 1.5, diffusion: 0.75, level_db: 2.0, early: &[], early_gain: 0.0, build: HALL_BUILD, grit: 0.0, gated: false },
    // Explosive and artificial: a burst, a full tail, then the cut
    VerbShape { size: 1.05, diffusion: 0.8, level_db: -4.0, early: SPACE_EARLY, early_gain: 0.6, build: &[], grit: 0.0, gated: true },
];

/// Each reverb's own EQ curve on its output.
fn shape_eq(kind: usize, sr: f64) -> [Biquad; 2] {
    match kind {
        // Plate: no mud, a bright, glossy top
        0 => [high_pass2(180.0, 0.7, sr), high_shelf(5000.0, 3.0, 0.7, sr)],
        // Room: clean lows and the hard upper mids of a reflective room
        1 => [high_pass2(120.0, 0.7, sr), peaking(2500.0, 2.0, 0.8, sr)],
        // Hall: soft top, warm bottom
        2 => [low_shelf(220.0, 1.5, 0.7, sr), low_pass2(6000.0, 0.7, sr)],
        // Space: lean bottom, aggressive upper mids
        _ => [high_pass2(150.0, 0.7, sr), peaking(3000.0, 2.5, 0.8, sr)],
    }
}

#[derive(Debug, Clone)]
struct Reverb {
    shape: VerbShape,
    sr: f32,
    lines: Vec<Line>,
    len: [f32; FDN_LINES],
    /// Low, mid and high feedback gains per line.
    gains: [[f32; 3]; FDN_LINES],
    lo: [f32; FDN_LINES],
    hi: [f32; FDN_LINES],
    lo_k: f32,
    hi_k: f32,
    pre: [Line; 2],
    pre_d: f32,
    pre_target: f32,
    diffusers: [Vec<Allpass>; 2],
    early: Option<Line>,
    build: Option<Line>,
    line_lfo: Lfo,
    line_mod: f32,
    chorus: [Line; 2],
    chorus_lfo: Lfo,
    chorus_depth: f32,
    chorus_mix: Ramp,
    eq: [Biquad; 2],
    eq_state: [[BiquadState; 2]; 2],
    level: f32,
    /// Cached so the gains are only recomputed when something changes.
    decay_key: (f32, f32, f32),
    /// Space's gate: 0 (off) to 1 (fully gated), hold (samples), follower and gain.
    gate_amount: f32,
    gate_hold: usize,
    gate_release_k: f32,
    gate_env: f32,
    gate_since: usize,
    gate_gain: f32,
    gate_env_k: f32,
    gate_open_k: f32,
    sleep: Sleep,
    sleep_after: usize,
}

impl Reverb {
    fn new(kind: usize, sr: f32) -> Self {
        let shape = SHAPES[kind];
        let scale = shape.size * sr / 48_000.0;
        let len: [f32; FDN_LINES] = std::array::from_fn(|i| (FDN_LENGTHS[i] * scale).round());
        let mod_cap = ((LINE_MOD + LINE_MOD_MAX) * sr / 48_000.0) as usize * 2 + 8;
        let pre_cap = ((MAX_PREDELAY_MS + 5.0) * 0.001 * sr) as usize;
        let chorus_cap = ((7.0 + CHORUS_MOD_MS + 2.0) * 0.001 * sr) as usize;
        Self {
            shape,
            sr,
            lines: len.iter().map(|l| Line::new(*l as usize + mod_cap)).collect(),
            len,
            gains: [[0.0; 3]; FDN_LINES],
            lo: [0.0; FDN_LINES],
            hi: [0.0; FDN_LINES],
            lo_k: one_pole_k(LOW_HZ, sr),
            hi_k: one_pole_k(HIGH_HZ, sr),
            pre: [Line::new(pre_cap), Line::new(pre_cap)],
            pre_d: 1.0,
            pre_target: 1.0,
            diffusers: std::array::from_fn(|c| DIFFUSERS[c].iter().map(|ms| Allpass::new((ms * 0.001 * sr * shape.size.sqrt()) as usize)).collect()),
            early: shape.early.last().map(|e| Line::new(((e.0 + 5.0) * 0.001 * sr) as usize)),
            build: shape.build.last().map(|b| Line::new(((b.0 + 5.0) * 0.001 * sr) as usize)),
            line_lfo: Lfo::default(),
            line_mod: LINE_MOD,
            chorus: [Line::new(chorus_cap), Line::new(chorus_cap)],
            chorus_lfo: Lfo::default(),
            chorus_depth: 0.0,
            chorus_mix: Ramp::default(),
            eq: shape_eq(kind, sr as f64),
            eq_state: Default::default(),
            level: db_to_gain(shape.level_db),
            decay_key: (0.0, 0.0, 0.0),
            gate_amount: 0.0,
            gate_hold: 0,
            gate_release_k: 0.0,
            gate_env: 0.0,
            gate_since: usize::MAX / 2,
            gate_gain: 1.0,
            gate_env_k: coef(30.0, sr),
            gate_open_k: coef(2.0, sr),
            sleep: Sleep::new(),
            sleep_after: 0,
        }
    }

    fn set(&mut self, s: &ReverbSettings, modulation: f32) {
        let time = s.time_s.clamp(0.1, 20.0);
        self.pre_target = (s.predelay_ms.clamp(0.0, MAX_PREDELAY_MS) * 0.001 * self.sr).max(1.0);

        // Space is non-linear: the tail is held near full and then cut. Decay moves the cut
        // sooner and makes it harder, from a long hold with a soft end to an abrupt gate; the
        // network rings longer so the tail stays full until the cut
        self.gate_amount = if self.shape.gated { GATE_MIN + (1.0 - GATE_MIN) * ((s.decay - DECAY_MIN) / (DECAY_MAX - DECAY_MIN)).clamp(0.0, 1.0) } else { 0.0 };
        let hold = 1.0 - 0.85 * self.gate_amount;
        // Under 10 dB of natural decay across the hold
        let stretch = if self.shape.gated { (6.0 * hold).max(1.0) } else { 1.0 };
        self.gate_hold = (time * hold * self.sr) as usize;
        self.gate_release_k = coef(10.0 + (1.0 - self.gate_amount) * 400.0, self.sr);

        let key = (time * stretch, s.rt_low.clamp(0.1, 10.0), s.rt_high.clamp(0.1, 10.0));
        if key != self.decay_key {
            self.decay_key = key;
            let (t, lo, hi) = key;
            for i in 0..FDN_LINES {
                let g = |mult: f32| 10f32.powf(-3.0 * self.len[i] / (t * mult * self.sr));
                self.gains[i] = [g(lo), g(1.0), g(hi)];
            }
            let longest = t * lo.max(hi).max(1.0);
            self.sleep_after = ((longest * 1.1 + 0.2) * self.sr) as usize + (MAX_PREDELAY_MS * 0.001 * self.sr) as usize;
        }

        let (depth, rate) = mod_shape(modulation);
        self.line_mod = (LINE_MOD + LINE_MOD_MAX * depth) * self.sr / 48_000.0;
        self.line_lfo.set_rate(if depth > 0.0 { rate } else { 0.5 }, self.sr);
        self.chorus_depth = depth * CHORUS_MOD_MS * 0.001 * self.sr;
        self.chorus_lfo.set_rate(rate, self.sr);
        self.chorus_mix.target = if depth > 0.0 { 0.5 } else { 0.0 };
    }

    fn snap(&mut self) {
        self.pre_d = self.pre_target;
        self.chorus_mix.snap();
    }

    fn clear(&mut self) {
        self.lines.iter_mut().for_each(Line::clear);
        self.pre.iter_mut().for_each(Line::clear);
        self.chorus.iter_mut().for_each(Line::clear);
        if let Some(e) = &mut self.early {
            e.clear();
        }
        if let Some(b) = &mut self.build {
            b.clear();
        }
        for d in self.diffusers.iter_mut().flatten() {
            d.buf.fill(0.0);
        }
        self.lo = [0.0; FDN_LINES];
        self.hi = [0.0; FDN_LINES];
        self.eq_state.iter_mut().flatten().for_each(|s| s.reset());
        self.gate_env = 0.0;
        self.gate_since = usize::MAX / 2;
        self.gate_gain = 1.0;
    }

    fn reset(&mut self) {
        self.clear();
        self.sleep = Sleep::new();
        self.snap();
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], glide_k: f32, switch_k: f32) -> [f32; 2] {
        let loud_in = x[0].abs().max(x[1].abs());
        if self.sleep.asleep {
            if loud_in <= SILENT {
                return [0.0; 2];
            }
            self.sleep.asleep = false;
            self.pre_d = self.pre_target;
        }
        self.pre_d += (self.pre_target - self.pre_d) * glide_k;

        // Pre-delay and diffusion
        let mut inp = [0.0f32; 2];
        let mut pre = [0.0f32; 2];
        for c in 0..2 {
            self.pre[c].push(x[c]);
            let mut v = self.pre[c].read(self.pre_d);
            pre[c] = v;
            for d in &mut self.diffusers[c] {
                v = d.process(v, self.shape.diffusion);
            }
            inp[c] = v;
        }
        // Hall's build: the diffused input through rising taps
        if let Some(b) = &mut self.build {
            b.push(0.5 * (inp[0] + inp[1]));
            let side = inp[0] - inp[1];
            let mut s = 0.0;
            for (ms, g) in self.shape.build {
                s += b.read((ms * 0.001 * self.sr).max(1.0)) * g;
            }
            s *= BUILD_NORM;
            inp = [s + 0.5 * side * BUILD_NORM, s - 0.5 * side * BUILD_NORM];
        }

        // The network: modulated lines, three decay bands, Householder feedback
        let phase = self.line_lfo.next();
        let mut v = [0.0f32; FDN_LINES];
        let mut tail = [0.0f32; 2];
        for i in 0..FDN_LINES {
            let s = self.lines[i].read(self.len[i] + self.line_mod * (1.0 + sine(phase + i as f32 * 0.125)));
            tail[0] += s * FDN_SIGNS_L[i];
            tail[1] += s * FDN_SIGNS_R[i];
            self.lo[i] += (s - self.lo[i]) * self.lo_k;
            self.hi[i] += (s - self.hi[i]) * self.hi_k;
            let g = self.gains[i];
            v[i] = self.lo[i] * g[0] + (self.hi[i] - self.lo[i]) * g[1] + (s - self.hi[i]) * g[2];
        }
        let sum: f32 = v.iter().sum::<f32>() * (2.0 / FDN_LINES as f32);
        for i in 0..FDN_LINES {
            self.lines[i].push(v[i] - sum + inp[i % 2] * 0.5);
        }
        let norm = 1.0 / (FDN_LINES as f32).sqrt();
        let mut y = [tail[0] * norm, tail[1] * norm];

        // Room and Space: early reflections ahead of the tail
        if let Some(er) = &mut self.early {
            er.push(0.5 * (pre[0] + pre[1]));
            for &(ms, g, side) in self.shape.early {
                y[side] += er.read(ms * 0.001 * self.sr) * g * self.shape.early_gain;
            }
        }

        // Chorus on the tail (MOD): a modulated copy blended in, opposite phases left and right
        let mix = self.chorus_mix.next(switch_k);
        let cphase = self.chorus_lfo.next();
        let base = 7.0 * 0.001 * self.sr;
        for c in 0..2 {
            self.chorus[c].push(y[c]);
            if mix > 0.0 {
                let d = base + self.chorus_depth * sine(cphase + c as f32 * 0.5);
                y[c] = y[c] * (1.0 - mix) + self.chorus[c].read(d) * mix;
            }
        }

        // The type's EQ curve and level
        for c in 0..2 {
            let mut s = y[c] as f64;
            for (b, st) in self.eq.iter().zip(self.eq_state.iter_mut()) {
                s = st[c].process(b, s);
            }
            y[c] = s as f32 * self.level;
            if self.shape.grit > 0.0 {
                y[c] = (y[c] * self.shape.grit).tanh() / self.shape.grit;
            }
        }

        // Space's Decay gate, keyed by the reverb's input
        if self.gate_amount > 0.0 {
            self.gate_env += (loud_in - self.gate_env) * if loud_in > self.gate_env { 1.0 } else { self.gate_env_k };
            if self.gate_env > 1e-3 {
                self.gate_since = 0;
            } else {
                self.gate_since = self.gate_since.saturating_add(1);
            }
            let (target, k) = if self.gate_since < self.gate_hold { (1.0, self.gate_open_k) } else { (0.0, self.gate_release_k) };
            self.gate_gain += (target - self.gate_gain) * k;
            y[0] *= self.gate_gain;
            y[1] *= self.gate_gain;
        }

        let loud_out = tail[0].abs().max(tail[1].abs());
        if self.sleep.update(loud_in, loud_out, self.sleep_after) {
            self.clear();
        }
        y
    }
}

// --- The console ----------------------------------------------------------------------------

pub struct Space {
    sr: f32,
    settings: SpaceSettings,
    tape: Echo,
    throw: Echo,
    slap: Slap,
    crowd: Crowd,
    reverbs: [Reverb; REVERBS],
    filters: [StripFilter; DELAYS + REVERBS],
    /// Fader gains (block rate, from smoothed parameters).
    faders: [f32; DELAYS + REVERBS],
    /// Mute (off silences everything, sends included) and solo (what reaches the mix).
    on: [Ramp; DELAYS + REVERBS],
    audible: [Ramp; DELAYS + REVERBS],
    sends: [[Ramp; REVERBS]; DELAYS],
    outs: [Ramp; DELAYS],
    /// 1 while a reverb has no delay routed to it (it then hears the dry input).
    dry_feed: [Ramp; REVERBS],
    wet_lp: Biquad,
    wet_state: [BiquadState; 2],
    input_gain: f32,
    output_gain: f32,
    mix: f32,
    switch_k: f32,
    glide_k: f32,
}

impl Space {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate;
        let mut s = Self {
            sr,
            settings: SpaceSettings::default(),
            tape: Echo::new(TAPE_VOICE, sr),
            throw: Echo::new(THROW_VOICE, sr),
            slap: Slap::new(sr),
            crowd: Crowd::new(sr),
            reverbs: std::array::from_fn(|k| Reverb::new(k, sr)),
            filters: std::array::from_fn(|_| StripFilter::new()),
            faders: [0.0; DELAYS + REVERBS],
            on: Default::default(),
            audible: Default::default(),
            sends: Default::default(),
            outs: Default::default(),
            dry_feed: Default::default(),
            // The wet path is band-limited like a 44.1 kHz unit
            wet_lp: low_pass2(20_000f64.min(sr as f64 * 0.45), std::f64::consts::FRAC_1_SQRT_2, sr as f64),
            wet_state: Default::default(),
            input_gain: 1.0,
            output_gain: 1.0,
            mix: 1.0,
            switch_k: coef(SWITCH_MS, sr),
            glide_k: coef(150.0, sr),
        };
        s.set(&SpaceSettings::default());
        s.snap();
        s
    }

    /// Latency in samples (none: everything runs in real time).
    pub fn latency(&self) -> usize {
        0
    }

    pub fn reset(&mut self) {
        self.tape.reset();
        self.throw.reset();
        self.slap.reset();
        self.crowd.reset();
        self.reverbs.iter_mut().for_each(Reverb::reset);
        self.filters.iter_mut().for_each(StripFilter::reset);
        self.wet_state.iter_mut().for_each(|s| s.reset());
        self.snap();
    }

    /// Jumps every fade and glide to its target (after loading a state).
    pub fn snap(&mut self) {
        self.tape.snap();
        self.throw.snap();
        self.slap.time = self.slap.target;
        self.reverbs.iter_mut().for_each(Reverb::snap);
        for r in self.on.iter_mut().chain(self.audible.iter_mut()).chain(self.outs.iter_mut()).chain(self.dry_feed.iter_mut()).chain(self.sends.iter_mut().flatten()) {
            r.snap();
        }
    }

    /// New settings for the next block.
    pub fn set(&mut self, s: &SpaceSettings) {
        self.settings = *s;
        let bpm = s.bpm;
        let ds = &s.delay_strips;
        self.tape.set(&s.tape, bpm, ds[0].modulation, true);
        self.throw.set(&s.throw, bpm, ds[1].modulation, !s.throw_gated || s.throw_trigger);
        self.slap.set(&s.slap, bpm, ds[2].modulation);
        self.crowd.set(s.crowd_width, ds[3].modulation);
        for k in 0..REVERBS {
            self.reverbs[k].set(&s.reverbs[k], s.reverb_strips[k].modulation);
        }

        let strips: [&StripSettings; DELAYS + REVERBS] = std::array::from_fn(|i| if i < DELAYS { &s.delay_strips[i] } else { &s.reverb_strips[i - DELAYS] });
        let any_solo = strips.iter().any(|st| st.solo);
        for (i, st) in strips.iter().enumerate() {
            self.filters[i].set(st.hp_hz, st.lp_hz, self.sr);
            self.faders[i] = level_gain(st.fader_db);
            self.on[i].target = !st.mute as u8 as f32;
            self.audible[i].target = (!any_solo || st.solo) as u8 as f32;
        }
        for d in 0..DELAYS {
            let r = &s.routes[d];
            self.outs[d].target = if r.out { level_gain(r.out_db) } else { 0.0 };
            for k in 0..REVERBS {
                self.sends[d][k].target = if r.to[k] { level_gain(r.send_db[k]) } else { 0.0 };
            }
        }
        for k in 0..REVERBS {
            let fed = s.routes.iter().any(|r| r.to[k]);
            self.dry_feed[k].target = !fed as u8 as f32;
        }
        self.input_gain = db_to_gain(s.input_db);
        self.output_gain = db_to_gain(s.output_db);
        self.mix = s.mix.clamp(0.0, 1.0);
    }

    /// Whether a reverb is fed only by delays (and so hears nothing from the dry input).
    pub fn fed_by_delays(s: &SpaceSettings, reverb: usize) -> bool {
        s.routes.iter().any(|r| r.to[reverb])
    }

    pub fn process(&mut self, x: [f32; 2], meters: &mut SpaceMeters) -> [f32; 2] {
        let k = self.switch_k;
        let x = if self.settings.mono_in { [x[0], x[0]] } else { x };
        let x = [x[0] * self.input_gain, x[1] * self.input_gain];
        meters.input[0] = meters.input[0].max(x[0].abs());
        meters.input[1] = meters.input[1].max(x[1].abs());
        let mono = 0.5 * (x[0] + x[1]);

        // The delays
        let slap = self.slap.process(mono);
        let raw = [self.tape.process(mono, k), self.throw.process(mono, k), [slap, slap], self.crowd.process(mono)];
        let mut delays = [[0.0f32; 2]; DELAYS];
        let mut wet = [0.0f32; 2];
        for d in 0..DELAYS {
            let y = self.filters[d].process(raw[d]);
            let g = self.faders[d] * self.on[d].next(k);
            delays[d] = [y[0] * g, y[1] * g];
            meters.strips[d] = meters.strips[d].max(delays[d][0].abs().max(delays[d][1].abs()));
            let out = self.outs[d].next(k) * self.audible[d].next(k);
            wet[0] += delays[d][0] * out;
            wet[1] += delays[d][1] * out;
        }

        // The reverbs: the dry input unless delays are routed to them
        for r in 0..REVERBS {
            let dry = self.dry_feed[r].next(k);
            let mut feed = [x[0] * dry, x[1] * dry];
            for d in 0..DELAYS {
                let send = self.sends[d][r].next(k);
                feed[0] += delays[d][0] * send;
                feed[1] += delays[d][1] * send;
            }
            let i = DELAYS + r;
            let y = self.filters[i].process(self.reverbs[r].process(feed, self.glide_k, k));
            let g = self.faders[i] * self.on[i].next(k);
            let y = [y[0] * g, y[1] * g];
            meters.strips[i] = meters.strips[i].max(y[0].abs().max(y[1].abs()));
            let a = self.audible[i].next(k);
            wet[0] += y[0] * a;
            wet[1] += y[1] * a;
        }

        let mut out = [0.0f32; 2];
        for c in 0..2 {
            let w = self.wet_state[c].process(&self.wet_lp, wet[c] as f64) as f32;
            out[c] = (x[c] * (1.0 - self.mix) + w * self.mix) * self.output_gain;
        }
        meters.output[0] = meters.output[0].max(out[0].abs());
        meters.output[1] = meters.output[1].max(out[1].abs());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gain_to_db;

    const SR: f32 = 48_000.0;

    /// Everything off, 100 % wet.
    fn silent() -> SpaceSettings {
        SpaceSettings::default()
    }

    fn run(s: &SpaceSettings, input: impl Fn(usize) -> [f32; 2], len: usize) -> Vec<[f32; 2]> {
        let mut sp = Space::new(SR);
        sp.set(s);
        sp.snap();
        let mut m = SpaceMeters::default();
        (0..len)
            .map(|n| {
                if n % 32 == 0 {
                    sp.set(s);
                }
                let y = sp.process(input(n), &mut m);
                assert!(y[0].is_finite() && y[1].is_finite());
                y
            })
            .collect()
    }

    fn impulse(n: usize) -> [f32; 2] {
        if n == 0 { [1.0, 1.0] } else { [0.0, 0.0] }
    }

    /// The sample index of the loudest output after `skip` on a channel.
    fn peak_at(out: &[[f32; 2]], c: usize, skip: usize) -> usize {
        (skip..out.len()).max_by(|a, b| out[*a][c].abs().total_cmp(&out[*b][c].abs())).unwrap()
    }

    #[test]
    fn mod_knob_zones() {
        assert_eq!(mod_shape(0.0), (0.0, 0.0));
        let (d1, slow) = mod_shape(1.0);
        let (_, fast) = mod_shape(25.0);
        let (d2, slow2) = mod_shape(26.0);
        let (d4, _) = mod_shape(100.0);
        assert!(d1 == 0.25 && d2 == 0.5 && d4 == 1.0);
        assert!(slow < 0.2 && fast > 5.0 && slow2 < 0.2);
    }

    #[test]
    fn offset_pivots_the_taps() {
        let t = offset_times(100.0, 200.0, 0.2);
        assert!((t[0] - 120.0).abs() < 1e-3 && (t[1] - 160.0).abs() < 1e-3, "{t:?}");
        assert!((slap_ms(1) - 166.67).abs() < 0.1);
    }

    #[test]
    fn everything_off_is_silent_and_dry_mix_is_transparent() {
        let out = run(&silent(), |n| [(n as f32 * 0.05).sin() * 0.3; 2], 4800);
        assert!(out.iter().all(|y| y[0] == 0.0 && y[1] == 0.0));
        let s = SpaceSettings { mix: 0.0, ..silent() };
        let out = run(&s, |n| [(n as f32 * 0.05).sin() * 0.3; 2], 4800);
        for (n, y) in out.iter().enumerate() {
            assert!((y[0] - (n as f32 * 0.05).sin() * 0.3).abs() < 1e-6);
        }
    }

    #[test]
    fn tape_taps_land_left_and_right() {
        let mut s = silent();
        s.delay_strips[0].fader_db = 0.0;
        s.tape.taps = [TapSettings { ms: 100.0, feedback: 0.0, ..Default::default() }, TapSettings { ms: 200.0, feedback: 0.0, ..Default::default() }];
        let out = run(&s, impulse, SR as usize / 2);
        let l = peak_at(&out, 0, 10);
        let r = peak_at(&out, 1, 10);
        assert!(l.abs_diff(4800) < 20 && r.abs_diff(9600) < 20, "{l} {r}");

        // Synced to the tempo: a quarter note at 120 BPM
        s.tape.taps[0] = TapSettings { sync: true, note: 12, feedback: 0.0, ..Default::default() };
        let out = run(&s, impulse, SR as usize);
        assert!(peak_at(&out, 0, 10).abs_diff(24_000) < 20);
    }

    #[test]
    fn feedback_repeats_and_full_feedback_stays_bounded() {
        let mut s = silent();
        s.delay_strips[2].fader_db = 0.0;
        s.slap.tap = TapSettings { ms: 50.0, feedback: 0.5, ..Default::default() };
        let out = run(&s, impulse, SR as usize / 4);
        let at = |n: usize| (n - 30..n + 30).map(|i| out[i][0].abs()).fold(0.0, f32::max);
        assert!(at(2400) > 0.1 && at(4800) > 0.01 && at(4800) < at(2400), "{} {}", at(2400), at(4800));

        s.slap.tap.feedback = 1.0;
        let out = run(&s, |n| [if n < 2000 { 0.9 } else { 0.0 }; 2], SR as usize * 3);
        assert!(out.iter().all(|y| y[0].abs() < 2.0));
    }

    #[test]
    fn throw_only_echoes_while_triggered() {
        let mut s = silent();
        s.delay_strips[1].fader_db = 0.0;
        s.throw.taps = [TapSettings { ms: 50.0, feedback: 0.0, ..Default::default() }; 2];
        s.throw_gated = true;
        let tone = |n: usize| [0.3 * (n as f32 * 0.07).sin(); 2];
        let out = run(&s, tone, SR as usize / 4);
        assert!(out.iter().all(|y| y[0].abs() < 1e-6));
        s.throw_trigger = true;
        let out = run(&s, tone, SR as usize / 4);
        assert!(out[SR as usize / 8][0].abs() > 0.0 || out.iter().any(|y| y[0].abs() > 0.05));
    }

    #[test]
    fn crowd_spreads_wider_with_width() {
        let mut s = silent();
        s.delay_strips[3].fader_db = 0.0;
        let last_echo = |s: &SpaceSettings| {
            let out = run(s, impulse, SR as usize);
            (0..out.len()).rev().find(|n| out[*n][0].abs().max(out[*n][1].abs()) > 1e-3).unwrap()
        };
        s.crowd_width = 0.0;
        let tight = last_echo(&s);
        s.crowd_width = 1.0;
        let wide = last_echo(&s);
        // Thickening, never a distinct repeat: even Wide ends within a quarter second or so
        assert!(tight < (0.1 * SR) as usize && wide > (0.2 * SR) as usize && wide < (0.3 * SR) as usize, "{tight} {wide}");
    }

    /// Time (s) for the reverb's output envelope to fall `db` below its peak.
    fn decay_time(s: &SpaceSettings, db: f32) -> f32 {
        let out = run(s, |n| if n < 480 { [0.5, 0.5] } else { [0.0, 0.0] }, SR as usize * 6);
        // 50 ms windows; the last one above the floor (the early tail is sparse)
        let win = 2400;
        let env: Vec<f32> = out.chunks(win).map(|c| c.iter().map(|y| y[0] * y[0] + y[1] * y[1]).sum::<f32>()).collect();
        let peak = env.iter().cloned().fold(0.0, f32::max);
        let p = env.iter().position(|e| *e == peak).unwrap();
        let floor = peak * 10f32.powf(-db / 10.0);
        let end = (p..env.len()).rev().find(|i| env[*i] >= floor).map_or(p, |i| i + 1);
        (end - p) as f32 * win as f32 / SR
    }

    #[test]
    fn reverb_time_sets_the_tail_and_decay_gates_it() {
        let mut s = silent();
        s.reverb_strips[2].fader_db = 0.0;
        s.reverbs[2] = ReverbSettings { predelay_ms: 0.0, time_s: 1.0, rt_low: 1.0, rt_high: 1.0, decay: DECAY_MIN };
        let short = decay_time(&s, 30.0);
        s.reverbs[2].time_s = 3.0;
        let long = decay_time(&s, 30.0);
        // -30 dB is half the reverb time, plus the diffusers' smear and the window
        assert!((0.4..1.0).contains(&short) && (1.4..2.4).contains(&long) && long > short * 2.0, "{short} {long}");

        let mut s = silent();
        s.reverb_strips[3].fader_db = 0.0;
        s.reverbs[3] = ReverbSettings { predelay_ms: 0.0, time_s: 3.0, rt_low: 1.0, rt_high: 1.0, decay: DECAY_MIN };
        let natural = decay_time(&s, 40.0);
        s.reverbs[3].decay = DECAY_MAX;
        let gated = decay_time(&s, 40.0);
        assert!(gated < 1.0 && natural > gated * 2.0, "{gated} {natural}");
    }

    /// 50 ms window energies of a reverb's response to a 10 ms burst.
    fn envelope(r: usize, time_s: f32, decay: f32) -> Vec<f32> {
        let mut s = silent();
        s.reverb_strips[r].fader_db = 0.0;
        s.reverbs[r] = ReverbSettings { predelay_ms: 0.0, time_s, rt_low: 1.0, rt_high: 1.0, decay };
        let out = run(&s, |n| if n < 480 { [0.5, 0.5] } else { [0.0, 0.0] }, SR as usize * 4);
        out.chunks(2400).map(|c| c.iter().map(|y| y[0] * y[0] + y[1] * y[1]).sum::<f32>()).collect()
    }

    fn peak_window(env: &[f32]) -> usize {
        let peak = env.iter().cloned().fold(0.0, f32::max);
        env.iter().position(|e| *e == peak).unwrap()
    }

    #[test]
    fn reverb_characters() {
        // Plate and Room are instant; Hall swells in over a couple of windows
        let plate = envelope(0, 2.0, DECAY_MIN);
        let room = envelope(1, 1.0, DECAY_MIN);
        let hall = envelope(2, 2.0, DECAY_MIN);
        assert!(peak_window(&plate) <= 1 && peak_window(&room) <= 1, "{} {}", peak_window(&plate), peak_window(&room));
        assert!(peak_window(&hall) >= 3 && hall[0] < hall[peak_window(&hall)] * 0.5, "{:?}", &hall[..6]);

        // Space holds near full, then is cut, even with Decay at the bottom
        let space = envelope(3, 2.0, DECAY_MIN);
        let p = space[peak_window(&space)];
        let db = |e: f32| 10.0 * (e / p).log10();
        assert!(db(space[20]) > -10.0, "1.0 s: {} dB", db(space[20]));
        assert!(db(space[50]) < -40.0, "2.5 s: {} dB", db(space[50]));
    }

    #[test]
    fn reverb_levels_are_sensible() {
        // Noise in, each reverb at 0 dB with a 2 s time: within a few dB of the input
        let mut levels = Vec::new();
        for r in 0..REVERBS {
            let mut s = silent();
            s.reverb_strips[r].fader_db = 0.0;
            s.reverbs[r] = ReverbSettings { predelay_ms: 0.0, time_s: 2.0, rt_low: 1.0, rt_high: 1.0, decay: DECAY_MIN };
            let noise = |n: usize| {
                let v = ((n as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0) * 0.6 - 0.3;
                [v, v]
            };
            let out = run(&s, noise, SR as usize * 3);
            let (mut ei, mut eo) = (0.0f64, 0.0f64);
            for n in SR as usize * 2..out.len() {
                ei += noise(n)[0].powi(2) as f64;
                eo += (out[n][0].powi(2) + out[n][1].powi(2)) as f64 / 2.0;
            }
            levels.push(gain_to_db((eo / ei).sqrt() as f32));
        }
        assert!(levels.iter().all(|db| (-9.0..3.0).contains(db)), "{levels:?}");
    }

    #[test]
    fn routed_reverbs_hear_only_their_delays() {
        // Plate fed by Slap only: with the slap muted, the plate is silent
        let mut s = silent();
        s.reverb_strips[0].fader_db = 0.0;
        s.delay_strips[2].fader_db = 0.0;
        s.delay_strips[2].mute = true;
        s.routes[2] = RouteSettings { to: [true, false, false, false], out: false, ..Default::default() };
        let out = run(&s, impulse, SR as usize / 2);
        assert!(out.iter().all(|y| y[0].abs() < 1e-9));

        // Unmuted: the plate's tail starts after the slap
        s.delay_strips[2].mute = false;
        s.slap.tap = TapSettings { ms: 100.0, feedback: 0.0, ..Default::default() };
        s.reverbs[0].predelay_ms = 0.0;
        let out = run(&s, impulse, SR as usize / 2);
        let first = out.iter().position(|y| y[0].abs() > 1e-4).unwrap();
        assert!(first >= 4790, "{first}");

        // Unrouted, the plate hears the dry input right away
        s.routes[2].to = [false; REVERBS];
        let out = run(&s, impulse, SR as usize / 2);
        let first = out.iter().position(|y| y[0].abs() > 1e-4).unwrap();
        assert!(first < 2000, "{first}");
    }

    #[test]
    fn solo_keeps_only_the_soloed_processor() {
        let mut s = silent();
        s.delay_strips[0].fader_db = 0.0;
        s.tape.taps = [TapSettings { ms: 50.0, feedback: 0.0, ..Default::default() }; 2];
        s.reverb_strips[1].fader_db = 0.0;
        s.reverb_strips[1].solo = true;
        s.reverbs[1].predelay_ms = 200.0;
        let out = run(&s, impulse, SR as usize / 8);
        // The tape echo at 50 ms is gone; the room starts after 200 ms
        assert!(out.iter().all(|y| y[0].abs() < 1e-6));
    }

    #[test]
    fn quiet_processors_sleep_and_wake() {
        let mut s = silent();
        s.delay_strips[0].fader_db = 0.0;
        s.reverb_strips[0].fader_db = 0.0;
        s.reverbs[0].time_s = 0.5;
        let mut sp = Space::new(SR);
        sp.set(&s);
        sp.snap();
        let mut m = SpaceMeters::default();
        for n in 0..SR as usize * 4 {
            sp.process(impulse(n), &mut m);
        }
        assert!(sp.tape.sleep.asleep && sp.reverbs[0].sleep.asleep);
        sp.process([0.5, 0.5], &mut m);
        assert!(!sp.tape.sleep.asleep && !sp.reverbs[0].sleep.asleep);
    }
}
