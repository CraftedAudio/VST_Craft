//! Shellac: a record player and the record on it.
//!
//! Signal flow:
//!
//! input gain → Wear (groove distortion, mostly on the treble, and treble loss) → the platter
//! (Warp and Spindown read the signal back at a varying speed) → + dust and scratches →
//! Decade (the player's band limits and color, also on the dust and scratches) → + mechanical
//! and electrical noise → Lo-fi (a vintage 12-bit, 26 kHz sampler) → mono → output gain.
//!
//! - **The platter** turns at the RPM setting. It doesn't change the pitch; it sets how often
//!   the warp comes around, how fast dust crackles and how often a scratch repeats. The music is
//!   written into a buffer and read back at the platter's speed: Warp moves the read point back
//!   and forth once a rotation in one of five shapes (a pitch wobble), Spindown slows the
//!   platter to a stop (linear deceleration, 1.6 s) and spins it back up (0.6 s), resuming where
//!   it stopped and then crossfading to the live signal.
//! - The read point always sits [`Platter::latency`] samples behind (room for the deepest warp),
//!   which the plugin reports to the host.
//! - **Dust**: random clicks and a fine crackle, their rate following the platter speed.
//!   **Scratches**: up to six marks at fixed places on the record, each popping once a rotation
//!   for a few rotations before the needle moves past it.

use crate::util::{db_to_gain, Ramp, Rng};
use craft_dsp::filter::{Biquad, BiquadState};
use std::f64::consts::PI;

/// The decades, oldest first.
pub const DECADES: [&str; 6] = ["1930", "1950", "1960", "1970", "1980", "2000"];
/// Warp shapes.
pub const WARP_MODELS: [&str; 5] = ["Bowl", "Saddle", "Edge", "Dimple", "Ripple"];
/// At or below this, the mechanical and electrical noise are off.
pub const NOISE_OFF_DB: f32 = -48.0;
/// The deepest warp moves the read point this far (s): about 3 % pitch deviation at 33 RPM for
/// the Bowl shape.
const WARP_DEPTH_S: f32 = 0.0086;
const SPIN_DOWN_S: f32 = 1.6;
const SPIN_UP_S: f32 = 0.6;
/// How far behind the live signal the platter may fall (s).
const MAX_LAG_S: f32 = 3.0;
const CATCH_UP_MS: f32 = 80.0;
/// The vintage sampler.
const LOFI_RATE: f32 = 26_040.0;
const LOFI_BITS: f32 = 12.0;
const FADE_MS: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VinylSettings {
    pub input_db: f32,
    pub output_db: f32,
    /// Index into [`DECADES`].
    pub decade: usize,
    pub rpm: f32,
    pub spindown: bool,
    pub lofi: bool,
    /// 0..1.
    pub wear: f32,
    pub mechanical_db: f32,
    pub electrical_db: f32,
    /// 0..1, with their gains in dB.
    pub dust: f32,
    pub dust_db: f32,
    pub scratch: f32,
    pub scratch_db: f32,
    pub warp: f32,
    /// Index into [`WARP_MODELS`].
    pub warp_model: usize,
    pub mono: bool,
}

impl Default for VinylSettings {
    fn default() -> Self {
        Self {
            input_db: 0.0,
            output_db: 0.0,
            decade: 3,
            rpm: 100.0 / 3.0,
            spindown: false,
            lofi: false,
            wear: 0.0,
            mechanical_db: NOISE_OFF_DB,
            electrical_db: NOISE_OFF_DB,
            dust: 0.0,
            dust_db: 0.0,
            scratch: 0.0,
            scratch_db: 0.0,
            warp: 0.0,
            warp_model: 0,
            mono: false,
        }
    }
}

/// Peaks since the meters were last cleared, and the platter's state for the display.
#[derive(Debug, Clone, Copy, Default)]
pub struct VinylMeters {
    pub input: [f32; 2],
    pub output: [f32; 2],
    /// Rotations (fractional part: the platter's angle) and speed (0..1).
    pub phase: f32,
    pub speed: f32,
}

// --- Filters --------------------------------------------------------------------------------

fn norm(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Biquad {
    Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
}

fn w0(freq: f64, sr: f64) -> f64 {
    2.0 * PI * freq.clamp(5.0, sr * 0.45) / sr
}

fn low_pass(freq: f64, q: f64, sr: f64) -> Biquad {
    let w = w0(freq, sr);
    let (c, alpha) = (w.cos(), w.sin() / (2.0 * q));
    norm((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
}

fn high_pass(freq: f64, q: f64, sr: f64) -> Biquad {
    let w = w0(freq, sr);
    let (c, alpha) = (w.cos(), w.sin() / (2.0 * q));
    norm((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
}

fn peaking(freq: f64, gain_db: f64, q: f64, sr: f64) -> Biquad {
    let a = 10f64.powf(gain_db / 40.0);
    let w = w0(freq, sr);
    let alpha = w.sin() / (2.0 * q);
    let c = w.cos();
    norm(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a)
}

/// A one-pole filter coefficient for a corner frequency.
fn pole(freq: f32, sr: f32) -> f32 {
    1.0 - (-std::f32::consts::TAU * freq / sr).exp()
}

/// The playback chain of a decade: band limits and a resonance. Only the frequency response
/// changes; the stereo image is left alone (the Mono switch sums it).
#[derive(Debug, Clone, Copy)]
struct DecadeShape {
    /// High-pass and low-pass corners and how many second-order sections each has.
    hp: f64,
    hp_sections: usize,
    lp: f64,
    lp_sections: usize,
    /// A bell (frequency, dB, Q), 0 dB for none.
    bell: (f64, f64, f64),
}

const DECADE_SHAPES: [DecadeShape; 6] = [
    // 1930: a shellac 78 on a gramophone: thin, muffled, honky
    DecadeShape { hp: 180.0, hp_sections: 2, lp: 4000.0, lp_sections: 2, bell: (1800.0, 5.0, 1.4) },
    // 1950: early microgroove, a forward midrange
    DecadeShape { hp: 90.0, hp_sections: 2, lp: 6500.0, lp_sections: 2, bell: (1500.0, 3.0, 1.0) },
    // 1960: wider, still band limited
    DecadeShape { hp: 55.0, hp_sections: 1, lp: 9000.0, lp_sections: 2, bell: (1200.0, 2.0, 0.8) },
    // 1970: a good home system: warm low end, gentle top
    DecadeShape { hp: 35.0, hp_sections: 1, lp: 12000.0, lp_sections: 1, bell: (120.0, 1.5, 0.7) },
    // 1980: hi-fi, a little softness on top
    DecadeShape { hp: 25.0, hp_sections: 1, lp: 15000.0, lp_sections: 1, bell: (100.0, 0.8, 0.7) },
    // 2000: very subtle
    DecadeShape { hp: 12.0, hp_sections: 1, lp: 19000.0, lp_sections: 1, bell: (0.0, 0.0, 1.0) },
];

const MAX_SECTIONS: usize = 5;

#[derive(Debug, Clone)]
struct DecadeBank {
    sections: [Biquad; MAX_SECTIONS],
    count: usize,
    states: [[BiquadState; MAX_SECTIONS]; 2],
}

impl DecadeBank {
    fn new(s: &DecadeShape, sr: f64) -> Self {
        let mut sections = [Biquad::IDENTITY; MAX_SECTIONS];
        let mut count = 0;
        // Butterworth Qs for 2nd and 4th order
        let qs: &[f64] = if s.hp_sections == 1 { &[0.7071] } else { &[0.5412, 1.3066] };
        for q in qs {
            sections[count] = high_pass(s.hp, *q, sr);
            count += 1;
        }
        let qs: &[f64] = if s.lp_sections == 1 { &[0.7071] } else { &[0.5412, 1.3066] };
        for q in qs {
            sections[count] = low_pass(s.lp, *q, sr);
            count += 1;
        }
        if s.bell.1 != 0.0 {
            sections[count] = peaking(s.bell.0, s.bell.1, s.bell.2, sr);
            count += 1;
        }
        Self { sections, count, states: Default::default() }
    }

    fn reset(&mut self) {
        self.states.iter_mut().flatten().for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut y = [x[0] as f64, x[1] as f64];
        for c in 0..2 {
            for k in 0..self.count {
                y[c] = self.states[c][k].process(&self.sections[k], y[c]);
            }
        }
        [y[0] as f32, y[1] as f32]
    }
}

// --- Wear -----------------------------------------------------------------------------------

/// Groove wear: the flattened groove distorts (more on the treble, where the stylus has to
/// move fastest) and loses its top end.
#[derive(Debug, Clone)]
struct Wear {
    split_k: f32,
    split: [f32; 2],
    lp: Biquad,
    lp_states: [BiquadState; 2],
    amount: f32,
}

impl Wear {
    fn new(sr: f32) -> Self {
        Self { split_k: pole(2000.0, sr), split: [0.0; 2], lp: Biquad::IDENTITY, lp_states: Default::default(), amount: 0.0 }
    }

    fn set(&mut self, amount: f32, sr: f32) {
        if (amount - self.amount).abs() > 1e-4 || (amount == 0.0) != (self.amount == 0.0) {
            self.amount = amount;
            // 20 kHz unworn to about 3.6 kHz fully worn
            let fc = 20_000.0 * 0.18f64.powf(amount as f64);
            self.lp = if amount <= 0.0 { Biquad::IDENTITY } else { low_pass(fc, 0.6, sr as f64) };
        }
    }

    fn reset(&mut self) {
        self.split = [0.0; 2];
        self.lp_states.iter_mut().for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let w = self.amount;
        if w <= 0.0 {
            return x;
        }
        let k_hi = 1.0 + 10.0 * w * w;
        let drive = 1.0 + 3.0 * w;
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            self.split[c] += (x[c] - self.split[c]) * self.split_k;
            let lo = self.split[c];
            let hi = (x[c] - lo) * k_hi;
            let v = lo + hi.tanh() / k_hi;
            // A little asymmetry: the groove wall wears unevenly
            let t = (v * drive).tanh();
            let s = (t + 0.06 * w * t * t) / drive;
            y[c] = self.lp_states[c].process(&self.lp, s as f64) as f32;
        }
        y
    }
}

// --- The platter ----------------------------------------------------------------------------

/// The warp shape: the read offset (-1..1) at an angle (rotations, 0..1).
pub fn warp_shape(model: usize, phase: f32) -> f32 {
    use std::f32::consts::TAU;
    let bump = |center: f32, width: f32| {
        let d = (phase - center + 0.5).rem_euclid(1.0) - 0.5;
        if d.abs() < width / 2.0 { 0.5 * (1.0 + (TAU * d / width).cos()) } else { 0.0 }
    };
    match model {
        0 => (TAU * phase).sin(),
        1 => (2.0 * TAU * phase).sin(),
        2 => 2.0 * bump(0.25, 0.3) - 1.0,
        3 => 0.35 * (2.0 * bump(0.6, 0.07) - 1.0),
        _ => 0.8 * (TAU * phase).sin() + 0.2 * (5.0 * TAU * phase).sin(),
    }
}

/// The platter: a buffer read back at the platter's speed, with warp.
#[derive(Debug, Clone)]
struct Platter {
    sr: f32,
    buf: [Vec<f32>; 2],
    write: u64,
    /// Read position (absolute sample index, before warp).
    pos: f64,
    base: usize,
    speed: f32,
    phase: f64,
    warp_depth: Ramp,
    /// Crossfade from the lagging read to the live one after a spin-up (1 = all lagging).
    catch_up: f32,
    catch_pos: f64,
}

impl Platter {
    fn new(sr: f32) -> Self {
        let base = (WARP_DEPTH_S * sr).ceil() as usize + 4;
        let cap = (MAX_LAG_S * sr) as usize + base + 8;
        Self {
            sr,
            buf: [vec![0.0; cap], vec![0.0; cap]],
            write: 0,
            // One step before the first read point (the position advances before each read)
            pos: -(base as f64) - 1.0,
            base,
            speed: 1.0,
            phase: 0.0,
            warp_depth: Ramp::new(0.0),
            catch_up: 0.0,
            catch_pos: 0.0,
        }
    }

    /// Samples the output trails the input by (room for the warp).
    fn latency(&self) -> usize {
        self.base
    }

    fn reset(&mut self, stopped: bool) {
        self.buf.iter_mut().for_each(|b| b.fill(0.0));
        self.write = 0;
        self.pos = -(self.base as f64) - 1.0;
        self.speed = if stopped { 0.0 } else { 1.0 };
        self.catch_up = 0.0;
    }

    /// Four-point Hermite read at an absolute (fractional) position.
    #[inline]
    fn read(&self, c: usize, at: f64) -> f32 {
        let cap = self.buf[0].len() as i64;
        let i = at.floor() as i64;
        let f = (at - at.floor()) as f32;
        let s = |k: i64| self.buf[c][((i + k).rem_euclid(cap)) as usize];
        let (xm1, x0, x1, x2) = (s(-1), s(0), s(1), s(2));
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], s: &VinylSettings) -> ([f32; 2], f32) {
        let cap = self.buf[0].len();
        let w = (self.write % cap as u64) as usize;
        self.buf[0][w] = x[0];
        self.buf[1][w] = x[1];

        // Platter speed: linear deceleration to a stop, a quicker spin-up
        if s.spindown {
            self.speed = (self.speed - 1.0 / (SPIN_DOWN_S * self.sr)).max(0.0);
        } else {
            self.speed = (self.speed + 1.0 / (SPIN_UP_S * self.sr)).min(1.0);
        }
        self.pos += self.speed as f64;
        let live = self.write as f64 - self.base as f64;
        let max_lag = (MAX_LAG_S * self.sr) as f64;
        if live - self.pos > max_lag {
            // Stopped for a long time: the needle sits in silence, keep the buffer in range
            self.pos = live - max_lag;
        }
        // Back at full speed but behind: crossfade to the live signal
        if self.speed >= 1.0 && self.catch_up == 0.0 && live - self.pos > 0.5 {
            self.catch_up = 1.0;
            self.catch_pos = self.pos - 1.0;
            self.pos = live;
        }

        // Warp: the read point moves back and forth once a rotation
        self.phase += self.speed as f64 * s.rpm as f64 / 60.0 / self.sr as f64;
        if self.phase > 1e6 {
            self.phase -= 1e6;
        }
        let depth = self.warp_depth.next();
        let offset = if depth > 0.0 { depth * warp_shape(s.warp_model, self.phase.fract() as f32) } else { 0.0 } as f64;

        let mut y = [self.read(0, self.pos - offset), self.read(1, self.pos - offset)];
        if self.catch_up > 0.0 {
            self.catch_pos += 1.0;
            let g = self.catch_up;
            for (c, v) in y.iter_mut().enumerate() {
                let old = self.read(c, self.catch_pos - offset);
                *v = *v * (1.0 - g) + old * g;
            }
            self.catch_up = (self.catch_up - 1.0 / (CATCH_UP_MS * 0.001 * self.sr)).max(0.0);
        }
        self.write += 1;
        // Near a standstill the sound fades out (the stylus barely moves)
        let level = (self.speed / 0.2).min(1.0);
        let level = level * level * (3.0 - 2.0 * level);
        ([y[0] * level, y[1] * level], level)
    }
}

// --- Dust and scratches ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
struct Click {
    amp: f32,
    decay: f32,
    env: f32,
    pan: [f32; 2],
    left: u32,
}

const CLICKS: usize = 24;

/// A pool of decaying noise clicks.
#[derive(Debug, Clone)]
struct ClickPool {
    clicks: [Click; CLICKS],
    rng: Rng,
}

impl ClickPool {
    fn new(seed: u32) -> Self {
        Self { clicks: [Click::default(); CLICKS], rng: Rng::new(seed) }
    }

    fn reset(&mut self) {
        self.clicks = [Click::default(); CLICKS];
    }

    /// Starts a click: peak amplitude, length (samples), pan 0..1 (left to right).
    fn trigger(&mut self, amp: f32, length: f32, pan: f32) {
        // Reuse a free voice, or the quietest one
        let mut best = 0;
        let mut quietest = f32::MAX;
        for (i, c) in self.clicks.iter().enumerate() {
            let level = if c.left == 0 { -1.0 } else { c.amp * c.env };
            if level < quietest {
                quietest = level;
                best = i;
            }
        }
        let a = std::f32::consts::FRAC_PI_2 * pan.clamp(0.0, 1.0);
        self.clicks[best] = Click { amp, decay: (-4.0 / length.max(1.0)).exp(), env: 1.0, pan: [a.cos(), a.sin()], left: (length * 1.5) as u32 + 1 };
    }

    #[inline]
    fn process(&mut self) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        for c in &mut self.clicks {
            if c.left == 0 {
                continue;
            }
            c.left -= 1;
            let v = c.amp * c.env * self.rng.bipolar();
            c.env *= c.decay;
            out[0] += v * c.pan[0];
            out[1] += v * c.pan[1];
        }
        out
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Scratch {
    angle: f32,
    rotations_left: u32,
    amp: f32,
    pan: f32,
}

const SCRATCHES: usize = 6;

#[derive(Debug, Clone)]
struct Surface {
    sr: f32,
    rng: Rng,
    dust: ClickPool,
    scratch_clicks: ClickPool,
    scratches: [Scratch; SCRATCHES],
    /// The dust bus is brightened (crackle is mostly treble), the scratch bus keeps its thump.
    dust_hp: [f32; 2],
    dust_hp_k: f32,
    scratch_lp: [f32; 2],
    scratch_lp_k: f32,
}

impl Surface {
    fn new(sr: f32) -> Self {
        Self {
            sr,
            rng: Rng::new(0x5eed_1234),
            dust: ClickPool::new(0x0d05_7001),
            scratch_clicks: ClickPool::new(0x5c2a_7c41),
            scratches: [Scratch::default(); SCRATCHES],
            dust_hp: [0.0; 2],
            dust_hp_k: pole(900.0, sr),
            scratch_lp: [0.0; 2],
            scratch_lp_k: pole(5000.0, sr),
        }
    }

    fn reset(&mut self) {
        self.dust.reset();
        self.scratch_clicks.reset();
        self.scratches = [Scratch::default(); SCRATCHES];
        self.dust_hp = [0.0; 2];
        self.scratch_lp = [0.0; 2];
    }

    /// One sample. `angle0..angle1` is the stretch of record under the needle this sample.
    #[inline]
    fn process(&mut self, s: &VinylSettings, speed: f32, angle0: f32, angle1: f32, wrapped: bool) -> [f32; 2] {
        let rpm_scale = s.rpm / (100.0 / 3.0);
        // Dust: random clicks, more of them (and a finer crackle) with more dust
        if s.dust > 0.0 && speed > 0.0 {
            let rate = s.dust * s.dust * 350.0 * rpm_scale * speed;
            if self.rng.uniform() < rate / self.sr {
                let db = -42.0 + 30.0 * self.rng.uniform().powf(2.5);
                let len = (0.08 + 1.2 * self.rng.uniform().powi(3)) * 0.001 * self.sr;
                self.dust.trigger(db_to_gain(db), len, 0.5 + 0.4 * self.rng.bipolar());
            }
            let fine = s.dust * 1600.0 * rpm_scale * speed;
            if self.rng.uniform() < fine / self.sr {
                let db = -60.0 + 12.0 * self.rng.uniform();
                self.dust.trigger(db_to_gain(db), 0.05 * 0.001 * self.sr, self.rng.uniform());
            }
        }
        // Scratches: marks at fixed angles; a new one appears now and then, and each pops for
        // a few rotations
        if wrapped {
            let target = (s.scratch * SCRATCHES as f32).ceil() as usize;
            let active = self.scratches.iter().filter(|x| x.rotations_left > 0).count();
            for sc in &mut self.scratches {
                if sc.rotations_left > 0 {
                    sc.rotations_left -= 1;
                }
            }
            if active < target && self.rng.uniform() < 0.25 + 0.6 * s.scratch {
                if let Some(free) = self.scratches.iter_mut().find(|x| x.rotations_left == 0) {
                    *free = Scratch {
                        angle: self.rng.uniform(),
                        rotations_left: 3 + (self.rng.uniform() * 10.0) as u32,
                        amp: db_to_gain(-26.0 + 16.0 * self.rng.uniform()),
                        pan: 0.5 + 0.3 * self.rng.bipolar(),
                    };
                }
            }
        }
        if s.scratch > 0.0 && speed > 0.0 {
            for sc in &self.scratches {
                let crossed = if angle1 >= angle0 { sc.angle > angle0 && sc.angle <= angle1 } else { sc.angle > angle0 || sc.angle <= angle1 };
                if sc.rotations_left > 0 && crossed {
                    let len = (1.5 + 2.5 * self.rng.uniform()) * 0.001 * self.sr;
                    self.scratch_clicks.trigger(sc.amp * speed, len, sc.pan);
                }
            }
        }

        let d = self.dust.process();
        let sc = self.scratch_clicks.process();
        let mut out = [0.0f32; 2];
        let (dg, sg) = (db_to_gain(s.dust_db), db_to_gain(s.scratch_db));
        for c in 0..2 {
            self.dust_hp[c] += (d[c] - self.dust_hp[c]) * self.dust_hp_k;
            self.scratch_lp[c] += (sc[c] - self.scratch_lp[c]) * self.scratch_lp_k;
            out[c] = (d[c] - self.dust_hp[c]) * dg + self.scratch_lp[c] * sg * 2.0;
        }
        out
    }
}

// --- Mechanical and electrical noise --------------------------------------------------------

#[derive(Debug, Clone)]
struct Noise {
    sr: f32,
    rng: Rng,
    rumble: [[f32; 2]; 2],
    rumble_k: f32,
    hiss_lp: [f32; 2],
    hiss_k: f32,
    hum_phase: f64,
    tick: ClickPool,
}

impl Noise {
    fn new(sr: f32) -> Self {
        Self {
            sr,
            rng: Rng::new(0x4e01_5e00),
            rumble: [[0.0; 2]; 2],
            rumble_k: pole(28.0, sr),
            hiss_lp: [0.0; 2],
            hiss_k: pole(2500.0, sr),
            hum_phase: 0.0,
            tick: ClickPool::new(0x71c4_0001),
        }
    }

    fn reset(&mut self) {
        self.rumble = [[0.0; 2]; 2];
        self.hiss_lp = [0.0; 2];
        self.tick.reset();
    }

    #[inline]
    fn process(&mut self, s: &VinylSettings, speed: f32, wrapped: bool) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        if s.mechanical_db > NOISE_OFF_DB {
            // Motor and bearing rumble (low-passed noise, mostly common to both channels), and
            // a soft tick from the platter once a rotation
            let g = db_to_gain(s.mechanical_db) * speed;
            let common = self.rng.bipolar();
            for c in 0..2 {
                let n = 0.8 * common + 0.2 * self.rng.bipolar();
                self.rumble[c][0] += (n - self.rumble[c][0]) * self.rumble_k;
                self.rumble[c][1] += (self.rumble[c][0] - self.rumble[c][1]) * self.rumble_k;
            }
            if wrapped {
                self.tick.trigger(db_to_gain(-44.0), 0.004 * self.sr, 0.5);
            }
            let t = self.tick.process();
            for c in 0..2 {
                out[c] += (self.rumble[c][1] * 1.1 + t[c]) * g;
            }
        }
        if s.electrical_db > NOISE_OFF_DB {
            // Mains hum (60 Hz and its harmonics) and preamp hiss
            let g = db_to_gain(s.electrical_db);
            self.hum_phase = (self.hum_phase + 60.0 / self.sr as f64).fract();
            let p = self.hum_phase * 2.0 * PI;
            let hum = (0.6 * p.sin() + 0.3 * (2.0 * p).sin() + 0.14 * (3.0 * p).sin() + 0.06 * (5.0 * p).sin()) as f32 * 0.016;
            for c in 0..2 {
                let n = self.rng.bipolar();
                self.hiss_lp[c] += (n - self.hiss_lp[c]) * self.hiss_k;
                out[c] += (hum + (n - self.hiss_lp[c]) * 0.0035) * g;
            }
        }
        out
    }
}

// --- Lo-fi ----------------------------------------------------------------------------------

/// A vintage sampler: 26 kHz sample-and-hold without an anti-alias filter, 12 bits, and a
/// gentle output filter.
#[derive(Debug, Clone)]
struct Sampler {
    step: f32,
    phase: f32,
    held: [f32; 2],
    out_lp: Biquad,
    states: [BiquadState; 2],
}

impl Sampler {
    fn new(sr: f32) -> Self {
        Self { step: LOFI_RATE / sr, phase: 0.0, held: [0.0; 2], out_lp: low_pass(12_000.0, 0.7071, sr as f64), states: Default::default() }
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.held = [0.0; 2];
        self.states.iter_mut().for_each(|s| s.reset());
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            let q = 2f32.powf(LOFI_BITS - 1.0);
            for c in 0..2 {
                self.held[c] = (x[c].clamp(-1.0, 1.0) * q).round() / q;
            }
        }
        [self.states[0].process(&self.out_lp, self.held[0] as f64) as f32, self.states[1].process(&self.out_lp, self.held[1] as f64) as f32]
    }
}

// --- The chain ------------------------------------------------------------------------------

pub struct Vinyl {
    sr: f32,
    settings: VinylSettings,
    wear: Wear,
    platter: Platter,
    surface: Surface,
    banks: Vec<DecadeBank>,
    decade_fades: [Ramp; 6],
    noise: Noise,
    sampler: Sampler,
    lofi_mix: Ramp,
    input: Ramp,
    output: Ramp,
    mono: Ramp,
    fade_samples: u32,
}

impl Vinyl {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate;
        let s = VinylSettings::default();
        let fade_samples = (FADE_MS * 0.001 * sr) as u32;
        Self {
            sr,
            settings: s,
            wear: Wear::new(sr),
            platter: Platter::new(sr),
            surface: Surface::new(sr),
            banks: DECADE_SHAPES.iter().map(|d| DecadeBank::new(d, sr as f64)).collect(),
            decade_fades: std::array::from_fn(|i| Ramp::new((i == s.decade) as u8 as f32)),
            noise: Noise::new(sr),
            sampler: Sampler::new(sr),
            lofi_mix: Ramp::new(0.0),
            input: Ramp::new(1.0),
            output: Ramp::new(1.0),
            mono: Ramp::new(0.0),
            fade_samples,
        }
    }

    /// The fixed latency (samples): the platter's read point trails the input by this much.
    pub fn latency(&self) -> usize {
        self.platter.latency()
    }

    pub fn reset(&mut self) {
        self.wear.reset();
        self.platter.reset(self.settings.spindown);
        self.surface.reset();
        self.banks.iter_mut().for_each(|b| b.reset());
        self.noise.reset();
        self.sampler.reset();
        self.snap();
    }

    /// Jumps every glide to its target (after loading a state).
    pub fn snap(&mut self) {
        let s = self.settings;
        for (i, f) in self.decade_fades.iter_mut().enumerate() {
            f.jump((i == s.decade) as u8 as f32);
        }
        self.lofi_mix.jump(s.lofi as u8 as f32);
        self.input.jump(db_to_gain(s.input_db));
        self.output.jump(db_to_gain(s.output_db));
        self.mono.jump(s.mono as u8 as f32);
        self.platter.warp_depth.jump(self.warp_depth(&s));
    }

    fn warp_depth(&self, s: &VinylSettings) -> f32 {
        s.warp.clamp(0.0, 1.0) * WARP_DEPTH_S * self.sr
    }

    /// New settings for the next `block` samples.
    pub fn set(&mut self, s: VinylSettings, block: usize) {
        self.settings = s;
        let n = self.fade_samples;
        for (i, f) in self.decade_fades.iter_mut().enumerate() {
            f.set((i == s.decade) as u8 as f32, n);
        }
        self.lofi_mix.set(s.lofi as u8 as f32, n);
        self.input.set(db_to_gain(s.input_db), block as u32);
        self.output.set(db_to_gain(s.output_db), block as u32);
        self.mono.set(s.mono as u8 as f32, n);
        let depth = self.warp_depth(&s);
        self.platter.warp_depth.set(depth, block as u32);
        self.wear.set(s.wear, self.sr);
    }

    pub fn process(&mut self, x: [f32; 2], meters: &mut VinylMeters) -> [f32; 2] {
        let s = self.settings;
        let g_in = self.input.next();
        let x = [x[0] * g_in, x[1] * g_in];
        meters.input[0] = meters.input[0].max(x[0].abs());
        meters.input[1] = meters.input[1].max(x[1].abs());

        let worn = self.wear.process(x);
        let angle0 = self.platter.phase.fract() as f32;
        let (played, _) = self.platter.process(worn, &s);
        let angle1 = self.platter.phase.fract() as f32;
        let wrapped = angle1 < angle0;
        let speed = self.platter.speed;

        let surface = self.surface.process(&s, speed, angle0, angle1, wrapped);
        let v = [played[0] + surface[0], played[1] + surface[1]];

        // The decade's playback chain (crossfaded when it changes)
        let mut y = [0.0f32; 2];
        for (bank, fade) in self.banks.iter_mut().zip(self.decade_fades.iter_mut()) {
            let f = fade.next();
            if f > 0.0 {
                let o = bank.process(v);
                y[0] += o[0] * f;
                y[1] += o[1] * f;
            } else {
                bank.reset();
            }
        }

        let n = self.noise.process(&s, speed, wrapped);
        y[0] += n[0];
        y[1] += n[1];

        let lofi = self.lofi_mix.next();
        if lofi > 0.0 {
            let l = self.sampler.process(y);
            y = [y[0] + (l[0] - y[0]) * lofi, y[1] + (l[1] - y[1]) * lofi];
        }

        let m = self.mono.next();
        if m > 0.0 {
            let mid = 0.5 * (y[0] + y[1]);
            y = [y[0] + (mid - y[0]) * m, y[1] + (mid - y[1]) * m];
        }

        let g_out = self.output.next();
        let out = [y[0] * g_out, y[1] * g_out];
        meters.output[0] = meters.output[0].max(out[0].abs());
        meters.output[1] = meters.output[1].max(out[1].abs());
        meters.phase = self.platter.phase.fract() as f32;
        meters.speed = speed;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn run(s: VinylSettings, seconds: f32, input: impl Fn(usize) -> f32) -> (Vec<[f32; 2]>, Vinyl) {
        let mut v = Vinyl::new(SR);
        v.set(s, 32);
        v.snap();
        let mut m = VinylMeters::default();
        let n = (seconds * SR) as usize;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            if i % 32 == 0 {
                v.set(s, 32);
            }
            let x = input(i);
            out.push(v.process([x, x], &mut m));
        }
        (out, v)
    }

    fn rms(x: &[[f32; 2]], c: usize) -> f32 {
        (x.iter().map(|v| (v[c] * v[c]) as f64).sum::<f64>() / x.len() as f64).sqrt() as f32
    }

    fn sine(f: f32, a: f32) -> impl Fn(usize) -> f32 {
        move |i| a * (std::f32::consts::TAU * f * i as f32 / SR).sin()
    }

    #[test]
    fn modern_decade_is_transparent_and_latency_is_fixed() {
        let s = VinylSettings { decade: 5, ..Default::default() };
        let (out, v) = run(s, 0.5, sine(1000.0, 0.3));
        let lat = v.latency();
        assert!(lat > 0 && lat < (0.012 * SR) as usize, "{lat}");
        // Output matches the input delayed by the latency
        let i = 20_000;
        let expected = 0.3 * (std::f32::consts::TAU * 1000.0 * (i - lat) as f32 / SR).sin();
        assert!((out[i][0] - expected).abs() < 0.01, "{} vs {}", out[i][0], expected);
    }

    #[test]
    fn older_decades_narrow_the_band() {
        let hi = |decade| {
            let (out, _) = run(VinylSettings { decade, ..Default::default() }, 0.5, sine(8000.0, 0.3));
            rms(&out[12_000..], 0)
        };
        assert!(hi(0) < hi(3) && hi(3) < hi(5));
        assert!(hi(0) < 0.01);
    }

    #[test]
    fn decades_keep_the_stereo_image() {
        // An out-of-phase signal survives every decade; only Mono sums it
        for decade in 0..DECADES.len() {
            let s = VinylSettings { decade, ..Default::default() };
            let mut v = Vinyl::new(SR);
            v.set(s, 32);
            v.snap();
            let mut m = VinylMeters::default();
            let mut side = 0.0f32;
            for i in 0..24_000 {
                let x = (std::f32::consts::TAU * 1500.0 * i as f32 / SR).sin() * 0.3;
                let y = v.process([x, -x], &mut m);
                side = side.max((y[0] - y[1]).abs());
            }
            assert!(side > 0.3, "decade {decade}: {side}");
        }
    }

    #[test]
    fn warp_wobbles_the_pitch_once_a_rotation() {
        // Zero crossings per window of a 1 kHz tone vary with warp, not without it
        let spread = |warp: f32| {
            let s = VinylSettings { decade: 5, warp, ..Default::default() };
            let (out, _) = run(s, 4.0, sine(1000.0, 0.3));
            let win = (0.1 * SR) as usize;
            let counts: Vec<usize> = out[24_000..].chunks(win).map(|w| w.windows(2).filter(|p| p[0][0] <= 0.0 && p[1][0] > 0.0).count()).collect();
            *counts.iter().max().unwrap() as i32 - *counts.iter().min().unwrap() as i32
        };
        assert!(spread(0.0) <= 1);
        assert!(spread(1.0) >= 4, "{}", spread(1.0));
    }

    #[test]
    fn spindown_stops_and_resumes() {
        let mut v = Vinyl::new(SR);
        let mut s = VinylSettings { decade: 5, ..Default::default() };
        let mut m = VinylMeters::default();
        let tone = sine(440.0, 0.3);
        let mut quiet_tail = 0.0f32;
        for i in 0..(5.0 * SR) as usize {
            if i % 32 == 0 {
                s.spindown = (SR as usize..(3.0 * SR) as usize).contains(&i);
                v.set(s, 32);
            }
            let y = v.process([tone(i), tone(i)], &mut m);
            // Stopped between 2.7 and 3.0 s
            if i > (2.7 * SR) as usize && i < (3.0 * SR) as usize {
                quiet_tail = quiet_tail.max(y[0].abs());
            }
        }
        assert!(quiet_tail < 1e-3, "{quiet_tail}");
        // Back at speed and caught up with the live signal
        assert!(m.speed >= 1.0);
        // (the write index has already moved on to the next sample)
        let live = v.platter.write as f64 - 1.0 - v.platter.base as f64;
        assert!((live - v.platter.pos).abs() < 0.5 && v.platter.catch_up == 0.0);
    }

    #[test]
    fn dust_and_scratches_follow_their_amounts() {
        let crackle = |dust: f32, scratch: f32| {
            let s = VinylSettings { decade: 5, dust, scratch, ..Default::default() };
            let (out, _) = run(s, 6.0, |_| 0.0);
            rms(&out, 0)
        };
        assert_eq!(crackle(0.0, 0.0), 0.0);
        let light = crackle(0.3, 0.0);
        let heavy = crackle(1.0, 0.0);
        assert!(light > 0.0 && heavy > light * 2.0, "{light} {heavy}");
        assert!(crackle(0.0, 1.0) > 0.0);
    }

    #[test]
    fn wear_softens_the_top_and_distorts_loud_signals() {
        let level = |wear: f32, f: f32, a: f32| {
            let (out, _) = run(VinylSettings { decade: 5, wear, ..Default::default() }, 0.5, sine(f, a));
            rms(&out[12_000..], 0)
        };
        assert!(level(1.0, 10_000.0, 0.3) < level(0.0, 10_000.0, 0.3) * 0.3);
        // Loud signals lose a little level through the worn groove
        assert!(level(1.0, 300.0, 0.9) < level(0.0, 300.0, 0.9));
    }

    #[test]
    fn noise_is_off_at_the_bottom_and_quiet_when_on() {
        let s = VinylSettings { decade: 5, mechanical_db: NOISE_OFF_DB, electrical_db: NOISE_OFF_DB, ..Default::default() };
        let (out, _) = run(s, 1.0, |_| 0.0);
        assert_eq!(rms(&out, 0), 0.0);
        let s = VinylSettings { decade: 5, mechanical_db: 0.0, electrical_db: 0.0, ..Default::default() };
        let (out, _) = run(s, 2.0, |_| 0.0);
        let db = 20.0 * rms(&out[48_000..], 0).log10();
        assert!(db < -24.0 && db > -50.0, "{db}");
    }

    #[test]
    fn lofi_and_mono() {
        let s = VinylSettings { decade: 5, lofi: true, mono: true, ..Default::default() };
        let mut v = Vinyl::new(SR);
        v.set(s, 32);
        v.snap();
        let mut m = VinylMeters::default();
        for i in 0..24_000 {
            let x = (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin() * 0.5;
            let y = v.process([x, 0.0], &mut m);
            assert!((y[0] - y[1]).abs() < 1e-6 && y[0].is_finite());
        }
    }
}
