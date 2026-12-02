//! The Session Series effects unit (S-Effects): six fader-controlled stages, each with three
//! "colors" and a clear (bypass or mute) position, built for an effects return or an insert.
//!
//! Signal flow:
//!
//! input → balance → sensitivity → EQ → Distortion → sensitivity undone → Direct
//!                                                                      + Reverb, Short Delay,
//!                                                                        Long Delay and Pitch
//!                                                                        returns → output.
//!
//! - **Sensitivity** sets how hard the distortion is driven (1.5 dB per step) and is taken back
//!   out after it, so it changes the grit, not the level.
//! - **EQ** runs in series. At zero every color is flat. Top: a high shelf at 5 kHz, 1 dB per
//!   step. Filter: + sweeps a resonant high-pass up (20 Hz to 2 kHz), - sweeps a resonant
//!   low-pass down (20 kHz to 400 Hz). Telephone: pushing the fader either way closes in a
//!   high-pass and a low-pass and raises a resonant midrange peak; + centers the band higher
//!   (a thin phone), - lower (a boxy radio).
//! - **Distortion** runs in series (2x oversampled with minimum-phase half-band filters, so no
//!   latency). Drive: warm, asymmetric tube-style; Crunch: mid-forward, harder clipping; Fuzz:
//!   heavy clipping with a rectified octave. Each step changes the drive 1.5 dB; zero is the
//!   house amount (light for Drive). Output level is matched across the range.
//! - **Reverb** (Room 1.1 s, Hall 2.6 s, Canyon 5.5 s with a long pre-delay): feedback delay
//!   networks on a filtered send.
//! - **Short Delay**: Slap (95 ms, fixed), Eighth (1/8 ping-pong) and Dot Eighth (dotted 1/8
//!   ping-pong), synced to the host tempo.
//! - **Long Delay**: Quarter, Half and Whole notes with tape wow and saturating, darkening
//!   repeats. Its send is gated by Send Long Delay (Hold feeds it, Off mutes the send, Throw is a
//!   momentary Hold); the repeats always ring out.
//! - **Pitch**: Tape Phase (a fixed and a swept tape copy, through-zero flanging), Chorus (three
//!   modulated voices a side) and Wide (detuned, delayed doubles panned left and right).
//! - **Direct** passes the processed (EQ and distortion) signal; off for an effects return.
//! - **Duck** lowers the reverb and delay returns while the input is loud.
//!
//! Effect faders add or take away 1 dB per step from the house level: at -10 the effect is
//! still in the mix, 10 dB down; only the clear color switches it off. Every color runs with
//! its own fade, so switching colors crossfades and effect tails ring out instead of being cut.

use crate::florence::{high_pass1, high_pass2, high_shelf, low_pass2, peaking};
use crate::vocals::{Doubler, Fade, Fdn, RoomShape, Selector, SendFilter, Voice, FADE_MS, NO_VOICE};
use crate::{coef, db_to_gain, gain_to_db};
use craft_dsp::filter::{Biquad, BiquadState};
use craft_dsp::halfband_iir::Oversampler2x;
use std::f32::consts::{PI, TAU};

/// Positions of a color selector: 0 is clear (bypass or mute), then the green, blue and red
/// colors.
pub const COLORS: usize = 4;
/// Input gain per sensitivity step (dB).
pub const SENS_DB_PER_STEP: f32 = 1.5;
/// Distortion drive per fader step (dB).
pub const DRIVE_DB_PER_STEP: f32 = 1.5;
/// The slap delay's fixed time (ms).
pub const SLAP_MS: f32 = 95.0;
/// Short delay times by color (in quarter notes; 0 is the fixed slap).
pub const SHORT_BEATS: [f32; 3] = [0.0, 0.5, 0.75];
/// Long delay times by color (in quarter notes).
pub const LONG_BEATS: [f32; 3] = [1.0, 2.0, 4.0];
/// The deepest ducking (dB), at Duck 100 % and a loud input.
pub const DUCK_MAX_DB: f32 = 18.0;
/// How fast the long delay's send opens and closes (ms).
const SEND_MS: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectSettings {
    /// Fader positions, -10 to +10.
    pub sens: f32,
    pub eq: f32,
    pub distortion: f32,
    pub reverb: f32,
    pub short_delay: f32,
    pub long_delay: f32,
    pub pitch: f32,
    /// Colors, 0 (clear) to 3.
    pub eq_color: usize,
    pub dist_color: usize,
    pub reverb_color: usize,
    pub short_color: usize,
    pub long_color: usize,
    pub pitch_color: usize,
    /// The long delay's send is open (Hold, or Throw while held).
    pub long_send: bool,
    /// Pass the processed signal (on for an insert, off for an effects return).
    pub direct: bool,
    /// Ducking depth, 0 to 1.
    pub duck: f32,
    /// Left/right offset (dB, + raises the right side); ignored for a mono source.
    pub balance_db: f32,
    pub output_db: f32,
    /// Host tempo for the delays.
    pub bpm: f32,
    /// A mono source (the right input is a copy of the left).
    pub mono_in: bool,
}

impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            sens: 0.0,
            eq: 0.0,
            distortion: 0.0,
            reverb: 0.0,
            short_delay: 0.0,
            long_delay: 0.0,
            pitch: 0.0,
            eq_color: 1,
            dist_color: 1,
            reverb_color: 1,
            short_color: 1,
            long_color: 1,
            pitch_color: 1,
            long_send: false,
            direct: true,
            duck: 0.0,
            balance_db: 0.0,
            output_db: 0.0,
            bpm: 120.0,
            mono_in: false,
        }
    }
}

/// Peaks and reduction since the meters were last cleared.
#[derive(Debug, Clone, Copy, Default)]
pub struct EffectMeters {
    /// The input after balance and sensitivity (what the sensitivity light judges), linear.
    pub input: [f32; 2],
    pub output: [f32; 2],
    /// Ducking of the reverb and delay returns (dB, positive).
    pub duck_gr: f32,
}

/// Gain of an effect return for a fader position: 1 dB per step around the house level.
pub fn fx_gain(fader: f32) -> f32 {
    db_to_gain(fader)
}

// --- EQ -------------------------------------------------------------------------------------

/// The most filter sections a color uses.
const EQ_STAGES: usize = 5;

/// Designs a color's filters for a fader amount (-10..10, not zero); returns how many it uses.
fn design_eq(color: usize, amount: f32, sr: f64, out: &mut [Biquad; EQ_STAGES]) -> usize {
    let a = amount as f64;
    let top = 0.45 * sr;
    match color {
        // Top: high shelf
        0 => {
            out[0] = high_shelf(5000.0, a, 0.7, sr);
            1
        }
        // Filter: a resonant 24 dB/oct high-pass (+) or low-pass (-)
        1 => {
            let t = (a / 10.0).clamp(-1.0, 1.0);
            let q = std::f64::consts::FRAC_1_SQRT_2 + 1.1 * t.abs();
            if t > 0.0 {
                let f = 20.0 * 100f64.powf(t);
                out[0] = high_pass2(f, 0.54, sr);
                out[1] = high_pass2(f, q, sr);
            } else {
                let f = (20_000.0 * 0.02f64.powf(-t)).min(top);
                out[0] = low_pass2(f, 0.54, sr);
                out[1] = low_pass2(f, q, sr);
            }
            2
        }
        // Telephone: the band closes in and a nasal peak rises as the fader moves away from 0
        _ => {
            let d = (a.abs() / 10.0).min(1.0);
            let (hp_end, lp_end, center) = if a > 0.0 { (550.0, 3200.0, 1500.0) } else { (280.0, 1800.0, 850.0) };
            let hp = 20.0 * (hp_end / 20.0f64).powf(d);
            let lp = (20_000.0 * (lp_end / 20_000.0f64).powf(d)).min(top);
            out[0] = high_pass2(hp, std::f64::consts::FRAC_1_SQRT_2, sr);
            out[1] = high_pass2(hp, std::f64::consts::FRAC_1_SQRT_2, sr);
            out[2] = low_pass2(lp, std::f64::consts::FRAC_1_SQRT_2, sr);
            out[3] = low_pass2(lp, std::f64::consts::FRAC_1_SQRT_2, sr);
            out[4] = peaking(center, 9.0 * d, 0.9 + 0.6 * d, sr);
            5
        }
    }
}

/// One filter set per color, each with its own amount that glides to the fader value when
/// selected and to 0 (flat) otherwise, so color changes don't click.
#[derive(Debug, Clone)]
struct EqColors {
    amounts: [f32; 3],
    filters: [[Biquad; EQ_STAGES]; 3],
    used: [usize; 3],
    states: [[[BiquadState; 2]; EQ_STAGES]; 3],
}

impl EqColors {
    fn new() -> Self {
        Self { amounts: [0.0; 3], filters: [[Biquad::IDENTITY; EQ_STAGES]; 3], used: [0; 3], states: Default::default() }
    }

    fn apply(&mut self, i: usize, a: f32, sr: f32) {
        if a == self.amounts[i] {
            return;
        }
        if a == 0.0 {
            self.used[i] = 0;
            self.states[i].iter_mut().flatten().for_each(|s| s.reset());
        } else {
            self.used[i] = design_eq(i, a, sr as f64, &mut self.filters[i]);
        }
        self.amounts[i] = a;
    }

    /// Moves the amounts toward their targets by `k` and redesigns the filters that changed.
    fn set(&mut self, fader: f32, color: usize, k: f32, sr: f32) {
        for i in 0..3 {
            let target = if color == i + 1 { fader } else { 0.0 };
            let a = self.amounts[i] + (target - self.amounts[i]) * k;
            let a = if (a - target).abs() < 0.002 { target } else { a };
            self.apply(i, a, sr);
        }
    }

    fn snap(&mut self, fader: f32, color: usize, sr: f32) {
        for i in 0..3 {
            self.apply(i, if color == i + 1 { fader } else { 0.0 }, sr);
        }
    }

    fn reset(&mut self) {
        self.states.iter_mut().flatten().flatten().for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f64; 2]) -> [f64; 2] {
        let mut y = x;
        for i in 0..3 {
            for j in 0..self.used[i] {
                for c in 0..2 {
                    y[c] = self.states[i][j][c].process(&self.filters[i][j], y[c]);
                }
            }
        }
        y
    }
}

// --- Distortion -----------------------------------------------------------------------------

/// Drive at fader 0 for Drive, Crunch and Fuzz (dB).
const DRIVE_BASE_DB: [f32; 3] = [6.0, 14.0, 22.0];
/// The level whose peak the makeup keeps constant.
const DRIVE_REF: f32 = 0.3;
const DRIVE_BIAS: f32 = 0.2;

/// The transfer curve of a distortion color.
#[inline]
fn shape(color: usize, v: f32) -> f32 {
    match color {
        // Drive: soft and asymmetric (even harmonics)
        0 => (v + DRIVE_BIAS).tanh() - DRIVE_BIAS.tanh(),
        // Crunch: a firmer knee
        1 => v / (1.0 + v * v * v * v).sqrt().sqrt(),
        // Fuzz: hard saturation plus a rectified octave
        _ => v.signum() * (1.0 - (-v.abs()).exp()) + 0.3 * v.tanh().abs(),
    }
}

/// Gain that brings a peak of `DRIVE_REF` back to the same peak after the curve.
fn drive_makeup(color: usize, gain: f32) -> f32 {
    let v = gain * DRIVE_REF;
    let odd = 0.5 * (shape(color, v) - shape(color, -v));
    DRIVE_REF / odd.max(1e-6)
}

#[derive(Clone)]
struct Distortion {
    sel: Selector,
    pre: [[Biquad; 2]; 3],
    post: [[Biquad; 2]; 3],
    /// Filter states by color, section and channel.
    pre_states: [[[BiquadState; 2]; 2]; 3],
    post_states: [[[BiquadState; 2]; 2]; 3],
    os: [[Oversampler2x; 2]; 3],
    /// The color isn't running (its states are cleared).
    idle: [bool; 3],
    gain: [f32; 3],
    makeup: [f32; 3],
}

impl Distortion {
    fn new(color: usize, sr: f32) -> Self {
        let sr = sr as f64;
        let id = Biquad::IDENTITY;
        Self {
            sel: Selector::new(color),
            pre: [[id, id], [high_pass2(180.0, 0.7, sr), peaking(1600.0, 6.0, 0.8, sr)], [high_pass2(140.0, 0.7, sr), peaking(900.0, 4.0, 0.7, sr)]],
            post: [
                [low_pass2(10_000.0f64.min(0.45 * sr), 0.7, sr), high_pass1(25.0, sr)],
                [low_pass2(7000.0, 0.7, sr), high_pass1(25.0, sr)],
                [low_pass2(5000.0, 0.7, sr), high_pass1(30.0, sr)],
            ],
            pre_states: Default::default(),
            post_states: Default::default(),
            os: Default::default(),
            idle: [true; 3],
            gain: [1.0; 3],
            makeup: [1.0; 3],
        }
    }

    fn set(&mut self, fader: f32, color: usize) {
        self.sel.select(color);
        for c in 0..3 {
            self.gain[c] = db_to_gain(DRIVE_BASE_DB[c] + fader * DRIVE_DB_PER_STEP);
            self.makeup[c] = drive_makeup(c, self.gain[c]);
        }
    }

    fn clear(&mut self, c: usize) {
        self.pre_states[c].iter_mut().flatten().for_each(|s| s.reset());
        self.post_states[c].iter_mut().flatten().for_each(|s| s.reset());
        self.os[c].iter_mut().for_each(|o| o.reset());
        self.idle[c] = true;
    }

    fn reset(&mut self) {
        for c in 0..3 {
            self.clear(c);
        }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], step: f32) -> [f32; 2] {
        let fades = self.sel.next(step);
        let mut y = [x[0] * fades[0], x[1] * fades[0]];
        for k in 0..3 {
            if fades[k + 1] == 0.0 {
                if !self.idle[k] {
                    self.clear(k);
                }
                continue;
            }
            self.idle[k] = false;
            for c in 0..2 {
                let mut v = x[c] as f64;
                for j in 0..2 {
                    v = self.pre_states[k][j][c].process(&self.pre[k][j], v);
                }
                let g = self.gain[k];
                let up = self.os[k][c].up(v as f32 * g);
                let d = self.os[k][c].down([shape(k, up[0]), shape(k, up[1])]) * self.makeup[k];
                let mut w = d as f64;
                for j in 0..2 {
                    w = self.post_states[k][j][c].process(&self.post[k][j], w);
                }
                y[c] += w as f32 * fades[k + 1];
            }
        }
        y
    }
}

// --- Reverb ---------------------------------------------------------------------------------

/// Room, Hall and Canyon.
const ROOMS: [RoomShape; 3] = [
    RoomShape { size: 0.7, t60: 1.1, damping_hz: 7000.0, predelay_ms: 10.0, send_hp: 200.0, send_lp: 9000.0, diffusion: 0.65, level_db: -13.0 },
    RoomShape { size: 1.35, t60: 2.6, damping_hz: 5500.0, predelay_ms: 28.0, send_hp: 220.0, send_lp: 8000.0, diffusion: 0.7, level_db: -16.0 },
    // Huge and sparse: a long pre-delay and dark, slowly decaying echoes
    RoomShape { size: 2.4, t60: 5.5, damping_hz: 3800.0, predelay_ms: 85.0, send_hp: 250.0, send_lp: 6000.0, diffusion: 0.45, level_db: -18.0 },
];

// --- Delays ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Spread {
    /// The same repeats on both sides.
    Mono,
    /// Repeats alternate sides (the first from the right if `start_right`).
    PingPong { start_right: bool },
    /// Left and right run separately, the right later by `offset_ms`.
    Wide { offset_ms: f32 },
}

#[derive(Debug, Clone, Copy)]
struct EchoShape {
    /// Time in quarter notes; 0 uses `fixed_ms`.
    beats: f32,
    fixed_ms: f32,
    feedback: f32,
    spread: Spread,
    send_hp: f32,
    send_lp: f32,
    /// Tape wow: depth (ms) and rate (Hz).
    wow_ms: f32,
    wow_hz: f32,
    /// Saturate the repeats (tape).
    tape: bool,
    level_db: f32,
}

/// Slap, Eighth and Dot Eighth.
const SHORT: [EchoShape; 3] = [
    EchoShape { beats: SHORT_BEATS[0], fixed_ms: SLAP_MS, feedback: 0.10, spread: Spread::Mono, send_hp: 280.0, send_lp: 5000.0, wow_ms: 0.0, wow_hz: 0.0, tape: false, level_db: -13.0 },
    EchoShape { beats: SHORT_BEATS[1], fixed_ms: 0.0, feedback: 0.28, spread: Spread::PingPong { start_right: false }, send_hp: 250.0, send_lp: 5500.0, wow_ms: 0.15, wow_hz: 0.7, tape: false, level_db: -16.0 },
    EchoShape { beats: SHORT_BEATS[2], fixed_ms: 0.0, feedback: 0.30, spread: Spread::PingPong { start_right: true }, send_hp: 250.0, send_lp: 5000.0, wow_ms: 0.15, wow_hz: 0.6, tape: false, level_db: -16.0 },
];

/// Quarter, Half and Whole: tape echoes.
const LONG: [EchoShape; 3] = [
    EchoShape { beats: LONG_BEATS[0], fixed_ms: 0.0, feedback: 0.38, spread: Spread::Wide { offset_ms: 11.0 }, send_hp: 220.0, send_lp: 4200.0, wow_ms: 0.8, wow_hz: 0.55, tape: true, level_db: -14.0 },
    EchoShape { beats: LONG_BEATS[1], fixed_ms: 0.0, feedback: 0.42, spread: Spread::PingPong { start_right: false }, send_hp: 220.0, send_lp: 3800.0, wow_ms: 0.9, wow_hz: 0.45, tape: true, level_db: -15.0 },
    EchoShape { beats: LONG_BEATS[2], fixed_ms: 0.0, feedback: 0.45, spread: Spread::Wide { offset_ms: 17.0 }, send_hp: 200.0, send_lp: 3500.0, wow_ms: 1.1, wow_hz: 0.35, tape: true, level_db: -16.0 },
];

/// The longest short and long delay times (s), for very slow tempos.
const SHORT_MAX_S: f32 = 1.6;
const LONG_MAX_S: f32 = 6.5;
/// Room left in a delay line for the wide offset and the wow.
const LINE_SPARE_MS: f32 = 25.0;

#[derive(Debug, Clone)]
struct Echo {
    shape: EchoShape,
    sr: f32,
    max_s: f32,
    buf: [Vec<f32>; 2],
    write: usize,
    /// Current delay time (samples), gliding to the tempo's.
    time: f32,
    send: SendFilter,
    tone: [f32; 2],
    tone_k: f32,
    lfo: f32,
    quiet: usize,
    asleep: bool,
}

impl Echo {
    fn new(shape: EchoShape, max_s: f32, sr: f32) -> Self {
        let cap = ((max_s + LINE_SPARE_MS * 0.001) * sr) as usize + 4;
        let mut e = Self {
            shape,
            sr,
            max_s,
            buf: [vec![0.0; cap], vec![0.0; cap]],
            write: 0,
            time: 0.0,
            send: SendFilter::new(shape.send_hp, shape.send_lp, sr),
            tone: [0.0; 2],
            tone_k: 1.0 - (-TAU * shape.send_lp / sr).exp(),
            lfo: 0.0,
            quiet: usize::MAX / 2,
            asleep: true,
        };
        e.time = e.target(120.0);
        e
    }

    fn target(&self, bpm: f32) -> f32 {
        let s = if self.shape.beats == 0.0 { self.shape.fixed_ms * 0.001 } else { self.shape.beats * 60.0 / bpm.clamp(20.0, 999.0) };
        s.min(self.max_s) * self.sr
    }

    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|b| b.fill(0.0));
        self.send.reset();
        self.tone = [0.0; 2];
    }

    fn reset(&mut self, bpm: f32) {
        self.clear();
        self.time = self.target(bpm);
        self.quiet = usize::MAX / 2;
        self.asleep = true;
    }

    #[inline]
    fn read(buf: &[f32], write: usize, delay: f32) -> f32 {
        let cap = buf.len();
        let pos = write as f32 + cap as f32 - delay.max(1.0);
        let i0 = pos as usize % cap;
        let frac = pos.fract();
        buf[i0] + (buf[(i0 + 1) % cap] - buf[i0]) * frac
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], bpm: f32) -> [f32; 2] {
        let target = self.target(bpm);
        self.time += (target - self.time) * coef(150.0, self.sr);
        if x[0] != 0.0 || x[1] != 0.0 {
            self.quiet = 0;
            if self.asleep {
                self.asleep = false;
                self.time = target;
            }
        } else if !self.asleep {
            self.quiet += 1;
            // Repeats fall 60 dB after this many delay times
            let repeats = (-3.0 / self.shape.feedback.log10()).max(1.0) + 1.0;
            let sides = if matches!(self.shape.spread, Spread::PingPong { .. }) { 2.0 } else { 1.0 };
            if self.quiet as f32 > self.time * repeats * sides + LINE_SPARE_MS * 0.001 * self.sr {
                self.asleep = true;
                self.clear();
            }
        }
        if self.asleep {
            return [0.0; 2];
        }
        let sh = self.shape;
        let wow = if sh.wow_ms > 0.0 {
            self.lfo += TAU * sh.wow_hz / self.sr;
            if self.lfo > TAU {
                self.lfo -= TAU;
            }
            // A little flutter on top of the wow
            sh.wow_ms * 0.001 * self.sr * (self.lfo.sin() + 0.15 * (self.lfo * 7.3).sin())
        } else {
            0.0
        };
        let offset = if let Spread::Wide { offset_ms } = sh.spread { offset_ms * 0.001 * self.sr } else { 0.0 };
        let r = [Self::read(&self.buf[0], self.write, self.time + wow), Self::read(&self.buf[1], self.write, self.time + offset + wow * 0.8)];
        for c in 0..2 {
            // Each repeat a little darker
            self.tone[c] += (r[c] - self.tone[c]) * self.tone_k;
        }
        let fb = |t: f32| {
            let v = sh.feedback * t;
            if sh.tape {
                (v * 1.4).tanh() / 1.4
            } else {
                v
            }
        };
        let s = [self.send.process(0, x[0]), self.send.process(1, x[1])];
        match sh.spread {
            Spread::Mono => {
                let mono = 0.5 * (s[0] + s[1]);
                let f = fb(0.5 * (self.tone[0] + self.tone[1]));
                self.buf[0][self.write] = mono + f;
                self.buf[1][self.write] = mono + f;
            }
            Spread::PingPong { start_right } => {
                let mono = 0.5 * (s[0] + s[1]);
                let (a, b) = if start_right { (1, 0) } else { (0, 1) };
                self.buf[a][self.write] = mono + fb(self.tone[b]);
                self.buf[b][self.write] = fb(self.tone[a]);
            }
            Spread::Wide { .. } => {
                for c in 0..2 {
                    self.buf[c][self.write] = s[c] + fb(self.tone[c]);
                }
            }
        }
        self.write = (self.write + 1) % self.buf[0].len();
        r
    }
}

// --- Pitch (modulation) ---------------------------------------------------------------------

/// Tape Phase: the fixed tape's delay and the swept tape's range around it (ms), and the sweep
/// rate (Hz).
const PHASE_FIXED_MS: f32 = 1.0;
const PHASE_SWEEP_MS: f32 = 0.95;
const PHASE_HZ: f32 = 0.18;
/// Chorus voices: base delay (ms), depth (ms) and rate (Hz).
const CHORUS: [(f32, f32, f32); 3] = [(7.0, 1.6, 0.55), (11.0, 2.0, 0.83), (15.5, 1.3, 0.71)];
/// Wide: a detuned double on each side (the other two colors' entries are unused).
const WIDE: [([Voice; 4], f32); 3] = [
    (
        [
            Voice { cents: 8.0, delay_ms: 10.0, side: 0, gain: 1.0, wobble: 1.0, wobble_hz: 0.21 },
            Voice { cents: -8.0, delay_ms: 15.0, side: 1, gain: 1.0, wobble: 1.0, wobble_hz: 0.27 },
            NO_VOICE,
            NO_VOICE,
        ],
        0.0,
    ),
    ([NO_VOICE; 4], 0.0),
    ([NO_VOICE; 4], 0.0),
];
/// House levels of Tape Phase, Chorus and Wide (dB).
const PITCH_LEVEL_DB: [f32; 3] = [-4.0, -8.0, -9.0];
const MOD_LINE_MS: f32 = 25.0;

#[derive(Clone)]
struct Modulation {
    sr: f32,
    buf: [Vec<f32>; 2],
    write: usize,
    phase_lfo: f32,
    chorus_lfo: [f32; 3],
    doubler: Doubler,
}

impl Modulation {
    fn new(sr: f32) -> Self {
        let cap = (MOD_LINE_MS * 0.001 * sr) as usize + 4;
        Self { sr, buf: [vec![0.0; cap], vec![0.0; cap]], write: 0, phase_lfo: 0.0, chorus_lfo: [0.0, 2.1, 4.2], doubler: Doubler::new(sr, &WIDE) }
    }

    fn reset(&mut self) {
        self.buf.iter_mut().for_each(|b| b.fill(0.0));
        self.doubler.reset();
    }

    /// Processes one sample; `mix` holds each color's level (0 skips it).
    #[inline]
    fn process(&mut self, x: [f32; 2], mix: [f32; 3]) -> [f32; 2] {
        let cap = self.buf[0].len();
        self.buf[0][self.write] = x[0];
        self.buf[1][self.write] = x[1];
        let ms = 0.001 * self.sr;
        let mut out = [0.0f32; 2];
        let step = |lfo: &mut f32, hz: f32, sr: f32| {
            *lfo += TAU * hz / sr;
            if *lfo > TAU {
                *lfo -= TAU;
            }
        };
        if mix[0] != 0.0 {
            step(&mut self.phase_lfo, PHASE_HZ, self.sr);
            for c in 0..2 {
                // The right side's sweep runs a quarter cycle behind
                let sweep = (self.phase_lfo - c as f32 * PI / 2.0).sin();
                let a = Echo::read(&self.buf[c], self.write, PHASE_FIXED_MS * ms);
                let b = Echo::read(&self.buf[c], self.write, (PHASE_FIXED_MS + PHASE_SWEEP_MS * sweep) * ms);
                out[c] += 0.5 * (a + b) * mix[0];
            }
        }
        if mix[1] != 0.0 {
            for (v, (base, depth, hz)) in CHORUS.iter().enumerate() {
                step(&mut self.chorus_lfo[v], *hz, self.sr);
                for c in 0..2 {
                    let m = (self.chorus_lfo[v] + c as f32 * 2.3).sin();
                    let s = Echo::read(&self.buf[c], self.write, (base + depth * m) * ms);
                    out[c] += s * 0.6 * mix[1];
                }
            }
        }
        if mix[2] != 0.0 {
            let d = self.doubler.process(x, [mix[2], 0.0, 0.0]);
            out[0] += d[0];
            out[1] += d[1];
        }
        self.write = (self.write + 1) % cap;
        out
    }
}

// --- Ducking --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
struct Ducker {
    env: f32,
    gr: f32,
}

impl Ducker {
    /// Reduction (dB) for the current input peak and depth (0..1).
    #[inline]
    fn process(&mut self, level: f32, depth: f32, sr: f32) -> f32 {
        let k = if level > self.env { coef(5.0, sr) } else { coef(250.0, sr) };
        self.env += (level - self.env) * k;
        let db = gain_to_db(self.env);
        let target = if depth <= 0.0 { 0.0 } else { depth * DUCK_MAX_DB * ((db + 36.0) / 30.0).clamp(0.0, 1.0) };
        let k = if target > self.gr { coef(10.0, sr) } else { coef(200.0, sr) };
        self.gr += (target - self.gr) * k;
        self.gr
    }
}

// --- The unit -------------------------------------------------------------------------------

pub struct Effects {
    sr: f32,
    settings: EffectSettings,
    eq: EqColors,
    dist: Distortion,
    rooms: [Fdn; 3],
    reverb_sel: Selector,
    short: [Echo; 3],
    short_sel: Selector,
    long: [Echo; 3],
    long_sel: Selector,
    long_send: Fade,
    modulation: Modulation,
    pitch_sel: Selector,
    direct: Fade,
    ducker: Ducker,
    /// Block-rate values (smoothed by the plugin's parameters).
    sens_gain: f32,
    balance: [f32; 2],
    /// Reverb, short delay, long delay and pitch return gains.
    returns: [f32; 4],
    /// House levels (linear) of each effect's colors.
    house: [[f32; 3]; 4],
    output_gain: f32,
    step: f32,
    send_step: f32,
}

impl Effects {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate;
        let s = EffectSettings::default();
        let mut e = Self {
            sr,
            settings: s,
            eq: EqColors::new(),
            dist: Distortion::new(s.dist_color, sr),
            rooms: std::array::from_fn(|i| Fdn::new(ROOMS[i], sr)),
            reverb_sel: Selector::new(s.reverb_color),
            short: std::array::from_fn(|i| Echo::new(SHORT[i], SHORT_MAX_S, sr)),
            short_sel: Selector::new(s.short_color),
            long: std::array::from_fn(|i| Echo::new(LONG[i], LONG_MAX_S, sr)),
            long_sel: Selector::new(s.long_color),
            long_send: Fade::new(s.long_send),
            modulation: Modulation::new(sr),
            pitch_sel: Selector::new(s.pitch_color),
            direct: Fade::new(s.direct),
            ducker: Ducker::default(),
            sens_gain: 1.0,
            balance: [1.0; 2],
            returns: [1.0; 4],
            house: [ROOMS.map(|r| db_to_gain(r.level_db)), SHORT.map(|e| db_to_gain(e.level_db)), LONG.map(|e| db_to_gain(e.level_db)), PITCH_LEVEL_DB.map(db_to_gain)],
            output_gain: 1.0,
            step: 1.0 / (FADE_MS * 0.001 * sr),
            send_step: 1.0 / (SEND_MS * 0.001 * sr),
        };
        e.set(s, 0);
        e.snap();
        e
    }

    /// Latency in samples (none: the oversampling uses minimum-phase filters).
    pub fn latency(&self) -> usize {
        0
    }

    pub fn reset(&mut self) {
        self.eq.reset();
        self.dist.reset();
        self.rooms.iter_mut().for_each(|r| r.reset());
        let bpm = self.settings.bpm;
        self.short.iter_mut().chain(self.long.iter_mut()).for_each(|e| e.reset(bpm));
        self.modulation.reset();
        self.ducker = Ducker::default();
        self.snap();
    }

    /// Jumps every crossfade and glide to its target (after loading a state).
    pub fn snap(&mut self) {
        let s = self.settings;
        self.eq.snap(s.eq, s.eq_color, self.sr);
        self.dist.sel.snap();
        self.reverb_sel.snap();
        self.short_sel.snap();
        self.long_sel.snap();
        self.pitch_sel.snap();
        self.long_send.value = self.long_send.target;
        self.direct.value = self.direct.target;
    }

    /// New settings for the next `block` samples.
    pub fn set(&mut self, s: EffectSettings, block: usize) {
        self.settings = s;
        let k = 1.0 - (-(block as f32) / (FADE_MS * 0.001 * self.sr)).exp();
        self.eq.set(s.eq, s.eq_color, k, self.sr);
        self.dist.set(s.distortion, s.dist_color);
        self.reverb_sel.select(s.reverb_color);
        self.short_sel.select(s.short_color);
        self.long_sel.select(s.long_color);
        self.pitch_sel.select(s.pitch_color);
        self.long_send.target = s.long_send as u8 as f32;
        self.direct.target = s.direct as u8 as f32;
        self.sens_gain = db_to_gain(s.sens * SENS_DB_PER_STEP);
        self.balance = if s.mono_in { [1.0; 2] } else { [db_to_gain(-s.balance_db / 2.0), db_to_gain(s.balance_db / 2.0)] };
        self.returns = [fx_gain(s.reverb), fx_gain(s.short_delay), fx_gain(s.long_delay), fx_gain(s.pitch)];
        self.output_gain = db_to_gain(s.output_db);
    }

    pub fn process(&mut self, x: [f32; 2], meters: &mut EffectMeters) -> [f32; 2] {
        let s = self.settings;
        let x = if s.mono_in { [x[0], x[0]] } else { x };
        let driven = [x[0] * self.balance[0] * self.sens_gain, x[1] * self.balance[1] * self.sens_gain];
        meters.input[0] = meters.input[0].max(driven[0].abs());
        meters.input[1] = meters.input[1].max(driven[1].abs());

        // The series stages: EQ, then distortion; then take the sensitivity back out
        let e = self.eq.process([driven[0] as f64, driven[1] as f64]);
        let d = self.dist.process([e[0] as f32, e[1] as f32], self.step);
        let undo = 1.0 / self.sens_gain;
        let dry = [d[0] * undo, d[1] * undo];

        let gr = self.ducker.process(dry[0].abs().max(dry[1].abs()), s.duck, self.sr);
        meters.duck_gr = meters.duck_gr.max(gr);
        let duck = db_to_gain(-gr);

        // Effects (the clear color stops a send; its tail rings out)
        let mut verb = [0.0f32; 2];
        let rf = self.reverb_sel.next(self.step);
        for k in 0..3 {
            let send = rf[k + 1] * self.house[0][k];
            let r = self.rooms[k].process([dry[0] * send, dry[1] * send]);
            verb[0] += r[0];
            verb[1] += r[1];
        }
        let mut short = [0.0f32; 2];
        let sf = self.short_sel.next(self.step);
        for k in 0..3 {
            let send = sf[k + 1] * self.house[1][k];
            let r = self.short[k].process([dry[0] * send, dry[1] * send], s.bpm);
            short[0] += r[0];
            short[1] += r[1];
        }
        let mut long = [0.0f32; 2];
        let lf = self.long_sel.next(self.step);
        let open = self.long_send.next(self.send_step);
        for k in 0..3 {
            let send = lf[k + 1] * self.house[2][k] * open;
            let r = self.long[k].process([dry[0] * send, dry[1] * send], s.bpm);
            long[0] += r[0];
            long[1] += r[1];
        }
        let pf = self.pitch_sel.next(self.step);
        let mix: [f32; 3] = std::array::from_fn(|k| pf[k + 1] * self.house[3][k]);
        let pitch = self.modulation.process(dry, mix);

        let direct = self.direct.next(self.step);
        let mut out = [0.0f32; 2];
        for c in 0..2 {
            let ducked = (verb[c] * self.returns[0] + short[c] * self.returns[1] + long[c] * self.returns[2]) * duck;
            out[c] = (dry[c] * direct + ducked + pitch[c] * self.returns[3]) * self.output_gain;
        }
        meters.output[0] = meters.output[0].max(out[0].abs());
        meters.output[1] = meters.output[1].max(out[1].abs());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// Direct only: EQ and distortion clear, every effect muted.
    fn quiet() -> EffectSettings {
        EffectSettings { eq_color: 0, dist_color: 0, reverb_color: 0, short_color: 0, long_color: 0, pitch_color: 0, ..Default::default() }
    }

    fn run(s: EffectSettings, n: usize, mut input: impl FnMut(usize) -> f32) -> Vec<[f32; 2]> {
        let mut e = Effects::new(SR);
        e.set(s, 32);
        e.snap();
        let mut m = EffectMeters::default();
        (0..n)
            .map(|i| {
                if i % 32 == 0 {
                    e.set(s, 32);
                }
                let x = input(i);
                e.process([x, x], &mut m)
            })
            .collect()
    }

    fn sine(freq: f32, amp: f32) -> impl FnMut(usize) -> f32 {
        move |n| amp * (TAU * freq * n as f32 / SR).sin()
    }

    /// RMS gain of the left output for a sine (after the first half second).
    fn sine_gain(s: EffectSettings, freq: f32, amp: f32) -> f32 {
        let y = run(s, SR as usize, sine(freq, amp));
        let half = SR as usize / 2;
        let eo: f64 = y[half..].iter().map(|v| (v[0] as f64).powi(2)).sum();
        let ei = (amp as f64).powi(2) / 2.0 * (y.len() - half) as f64;
        (eo / ei).sqrt() as f32
    }

    /// Amplitude of the `freq` component of a signal (by correlation).
    fn amplitude(y: &[f32], freq: f32) -> f32 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (n, v) in y.iter().enumerate() {
            let w = (TAU * freq * n as f32 / SR) as f64;
            re += *v as f64 * w.cos();
            im += *v as f64 * w.sin();
        }
        (2.0 * (re * re + im * im).sqrt() / y.len() as f64) as f32
    }

    /// Second plus third harmonic relative to the fundamental for a 200 Hz sine.
    fn harmonics(s: EffectSettings) -> f32 {
        let y: Vec<f32> = run(s, SR as usize, sine(200.0, 0.5)).iter().skip(SR as usize / 2).map(|v| v[0]).collect();
        (amplitude(&y, 400.0) + amplitude(&y, 600.0)) / amplitude(&y, 200.0)
    }

    #[test]
    fn direct_only_is_transparent() {
        let g = sine_gain(quiet(), 1000.0, 0.3);
        assert!(gain_to_db(g).abs() < 0.1, "{}", gain_to_db(g));
    }

    #[test]
    fn eq_colors_do_nothing_at_zero() {
        for color in 0..COLORS {
            for f in [100.0, 1000.0, 8000.0] {
                let g = sine_gain(EffectSettings { eq_color: color, ..quiet() }, f, 0.1);
                assert!(gain_to_db(g).abs() < 0.1, "color {color} at {f} Hz: {}", gain_to_db(g));
            }
        }
    }

    #[test]
    fn eq_colors_shape_the_tone() {
        let at = |eq: f32, color: usize, f: f32| gain_to_db(sine_gain(EffectSettings { eq, eq_color: color, ..quiet() }, f, 0.1));
        // Top: a high shelf
        assert!(at(10.0, 1, 10_000.0) > 8.0);
        assert!(at(-10.0, 1, 10_000.0) < -8.0);
        assert!(at(10.0, 1, 300.0).abs() < 0.5);
        // Filter: + thins, - darkens
        assert!(at(6.0, 2, 100.0) < -12.0);
        assert!(at(-6.0, 2, 8000.0) < -12.0);
        // Telephone: both ends go, the middle comes forward
        for eq in [10.0, -10.0] {
            let mid = at(eq, 3, if eq > 0.0 { 1500.0 } else { 850.0 });
            assert!(mid > 3.0, "{eq}: {mid}");
            assert!(at(eq, 3, 80.0) < mid - 20.0);
            assert!(at(eq, 3, 10_000.0) < mid - 20.0);
        }
        // and grows with the fader
        assert!(at(3.0, 3, 80.0) > at(8.0, 3, 80.0));
    }

    #[test]
    fn distortion_amount_follows_the_fader_and_keeps_the_level() {
        let clean = harmonics(quiet());
        assert!(clean < 1e-3, "{clean}");
        for color in 1..COLORS {
            let h: Vec<f32> = [-10.0, 0.0, 10.0].iter().map(|d| harmonics(EffectSettings { distortion: *d, dist_color: color, ..quiet() })).collect();
            assert!(h[0] < h[1] && h[1] < h[2], "color {color}: {h:?}");
            for d in [-10.0, 0.0, 10.0] {
                let g = gain_to_db(sine_gain(EffectSettings { distortion: d, dist_color: color, ..quiet() }, 200.0, 0.3));
                assert!(g.abs() < 5.0, "color {color} at {d}: {g} dB");
            }
        }
        // Drive at zero is light; Fuzz is not
        let drive = harmonics(EffectSettings { dist_color: 1, ..quiet() });
        assert!(drive > 0.005 && drive < 0.15, "{drive}");
        assert!(harmonics(EffectSettings { dist_color: 3, ..quiet() }) > 0.25);
    }

    fn first_peak(s: EffectSettings) -> usize {
        let y = run(EffectSettings { direct: false, ..s }, SR as usize * 3, |n| if n == 0 { 1.0 } else { 0.0 });
        let (mut best, mut at) = (0.0f32, 0usize);
        for (n, v) in y.iter().enumerate() {
            let a = v[0].abs().max(v[1].abs());
            if a > best * 1.05 && n > 100 {
                best = a;
                at = n;
            }
            if best > 0.0 && n > at + SR as usize / 20 {
                break;
            }
        }
        at
    }

    #[test]
    fn delays_follow_the_tempo_and_slap_does_not() {
        let ms = |n: usize| n as f32 / SR * 1000.0;
        for bpm in [90.0, 140.0] {
            let slap = first_peak(EffectSettings { short_color: 1, bpm, ..quiet() });
            assert!((ms(slap) - SLAP_MS).abs() < 3.0, "{}", ms(slap));
            let eighth = first_peak(EffectSettings { short_color: 2, bpm, ..quiet() });
            assert!((ms(eighth) - 30_000.0 / bpm).abs() < 5.0, "{}", ms(eighth));
            let dotted = first_peak(EffectSettings { short_color: 3, bpm, ..quiet() });
            assert!((ms(dotted) - 45_000.0 / bpm).abs() < 5.0, "{}", ms(dotted));
            let half = first_peak(EffectSettings { long_color: 2, long_send: true, bpm, ..quiet() });
            assert!((ms(half) - 120_000.0 / bpm).abs() < 5.0, "{}", ms(half));
        }
    }

    #[test]
    fn long_delay_send_is_gated() {
        let energy = |long_send: bool| -> f64 {
            let s = EffectSettings { long_color: 1, long_send, direct: false, ..quiet() };
            run(s, SR as usize, |n| if n < 4800 { 0.5 * (TAU * 300.0 * n as f32 / SR).sin() } else { 0.0 }).iter().map(|v| (v[0] as f64).powi(2)).sum()
        };
        assert!(energy(false) < 1e-12);
        assert!(energy(true) > 1e-3);

        // A throw: the send opens for a phrase, then closes and the repeats ring out
        let mut e = Effects::new(SR);
        let mut s = EffectSettings { long_color: 1, long_send: true, direct: false, ..quiet() };
        let mut m = EffectMeters::default();
        let mut after = 0.0f32;
        for n in 0..(SR as usize * 2) {
            if n == 2400 {
                s.long_send = false;
            }
            if n % 32 == 0 {
                e.set(s, 32);
            }
            let x = 0.5 * (TAU * 300.0 * n as f32 / SR).sin();
            let y = e.process([x, x], &mut m);
            // The quarter note at 120 BPM: the repeat of the thrown phrase arrives at 0.5 s;
            // after it the input kept playing but nothing new was sent
            if (30_000..36_000).contains(&n) {
                after = after.max(y[0].abs());
            }
        }
        assert!(after < 0.02, "{after}");
    }

    #[test]
    fn everything_clear_without_direct_is_silent() {
        let y = run(EffectSettings { direct: false, ..quiet() }, 9600, sine(440.0, 0.5));
        assert!(y.iter().skip(4800).all(|v| v[0].abs() < 1e-6 && v[1].abs() < 1e-6));
    }

    #[test]
    fn reverb_rings_and_canyon_is_the_longest() {
        let t = ROOMS.map(|r| r.t60);
        assert!(t[0] < t[1] && t[1] < t[2]);
        for color in 1..COLORS {
            let y = run(EffectSettings { reverb_color: color, direct: false, ..quiet() }, SR as usize, |n| if n < 480 { 0.5 } else { 0.0 });
            let tail = y[SR as usize / 2..].iter().fold(0.0f32, |a, v| a.max(v[0].abs()));
            assert!(tail > 1e-4, "color {color}: {tail}");
        }
    }

    #[test]
    fn pitch_colors_widen_a_mono_source() {
        for color in 1..COLORS {
            let y = run(EffectSettings { pitch_color: color, direct: false, ..quiet() }, SR as usize, sine(220.0, 0.3));
            let mut side = 0.0f64;
            let mut mid = 0.0f64;
            for v in &y {
                assert!(v[0].is_finite() && v[1].is_finite());
                side += ((v[0] - v[1]) as f64).powi(2);
                mid += ((v[0] + v[1]) as f64).powi(2);
            }
            assert!(mid > 1.0 && side > 0.01 * mid, "color {color}: mid {mid}, side {side}");
        }
    }

    #[test]
    fn duck_lowers_the_returns_while_the_input_plays() {
        let tail = |duck: f32| -> f32 {
            let s = EffectSettings { short_color: 2, duck, direct: false, ..quiet() };
            let y = run(s, SR as usize, sine(300.0, 0.5));
            y[SR as usize / 2..].iter().map(|v| v[0].abs()).fold(0.0, f32::max)
        };
        let (off, on) = (tail(0.0), tail(1.0));
        assert!(gain_to_db(on / off) < -10.0, "{off} {on}");
    }

    #[test]
    fn effects_stay_in_the_mix_at_the_bottom() {
        assert!((gain_to_db(fx_gain(-10.0)) + 10.0).abs() < 1e-3);
        assert!((fx_gain(0.0) - 1.0).abs() < 1e-6);
    }
}

