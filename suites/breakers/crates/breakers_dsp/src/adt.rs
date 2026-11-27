//! Artificial double tracking with two tape machines.
//!
//! The selected input (left, right or their average) is recorded once and played back by:
//!
//! - the **source machine** (SRC), at a fixed delay: the plugin latency in normal mode, so the
//!   doubles can play ahead of it, or almost nothing in Live mode;
//! - one or two **ADT machines**, whose delay relative to the source is the ADT position plus
//!   the Varispeed and the LFO. The delay doesn't jump to a new value: it follows like a
//!   capstan motor with inertia (a critically damped glide), so moving it bends the pitch the
//!   way riding a real varispeed did.
//!
//! Every machine has its own slow wow and fast flutter, and every path its own tape stage
//! (pre-emphasis, saturation set by Drive, de-emphasis, a little head loss). Each path is then
//! leveled, optionally muted or inverted (for phasing), and panned with a constant-power law
//! that is unity at the sides, so a source and a double panned hard left and right come out at
//! the input level.

use crate::db_to_gain;
use crate::florence::high_shelf;
use craft_dsp::dsp::DcBlocker;
use craft_dsp::filter::{Biquad, BiquadState};

/// How far the doubles can play ahead of the source in normal mode: the plugin latency.
pub const MAX_ADVANCE_MS: f32 = 40.0;
/// The ADT position (the head on the ruler) covers +/- this much.
pub const POSITION_RANGE_MS: f32 = 40.0;
/// The widest Varispeed and LFO ranges (+/- ms).
pub const MAX_RANGE_MS: f32 = 20.0;
/// The source plays this many samples late in both modes, so its wow and flutter always have
/// room to move.
const SRC_OFFSET: usize = 2;
/// The latest a double can play, relative to the source.
const MAX_DELAY_MS: f32 = POSITION_RANGE_MS + 2.0 * MAX_RANGE_MS;
/// Drive (0..30) is dB of gain into the tape, less this.
const DRIVE_OFFSET_DB: f32 = 12.0;
const EMPHASIS_HZ: f64 = 3000.0;
const EMPHASIS_DB: f64 = 6.0;
const HEAD_LOSS_HZ: f32 = 17_000.0;
/// The ADT motor: natural frequency of its glide toward a new delay.
const MOTOR_HZ: f32 = 2.2;
/// Wow and flutter: (rate Hz, depth ms) for each machine, slightly different on each.
const WOW: [(f32, f32); 3] = [(0.43, 0.025), (0.57, 0.06), (0.51, 0.06)];
const FLUTTER: [(f32, f32); 3] = [(6.1, 0.006), (7.3, 0.012), (6.7, 0.012)];
/// Gain at or below this is off.
pub const LEVEL_OFF_DB: f32 = -80.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputSource {
    Left,
    Both,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfoShape {
    Sine,
    Triangle,
    ReverseSine,
    ReverseTriangle,
    Random,
}

/// One output channel strip (SRC, ADT or ADT 2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strip {
    /// -1 (hard left) to 1 (hard right).
    pub pan: f32,
    /// 0..30
    pub drive: f32,
    pub mute: bool,
    pub invert: bool,
    /// dB; at or below [`LEVEL_OFF_DB`] the strip is silent.
    pub level_db: f32,
}

impl Default for Strip {
    fn default() -> Self {
        Self { pan: 0.0, drive: 5.0, mute: false, invert: false, level_db: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdtSettings {
    pub input: InputSource,
    /// Live mode: no latency, the doubles can only play after the source (negative positions
    /// are used as positive ones).
    pub live: bool,
    /// The second double.
    pub adt2: bool,
    /// ADT and ADT 2 positions, ms (negative = ahead of the source).
    pub position_ms: [f32; 2],
    /// -1..1 of the Varispeed range.
    pub varispeed: f32,
    pub varispeed_range_ms: f32,
    pub lfo_on: bool,
    pub lfo_range_ms: f32,
    pub lfo_hz: f32,
    pub lfo_shape: LfoShape,
    /// SRC, ADT, ADT 2.
    pub strips: [Strip; 3],
}

impl Default for AdtSettings {
    fn default() -> Self {
        Self {
            input: InputSource::Both,
            live: false,
            adt2: false,
            position_ms: [12.0, -14.0],
            varispeed: 0.0,
            varispeed_range_ms: 10.0,
            lfo_on: true,
            lfo_range_ms: 3.0,
            lfo_hz: 0.6,
            lfo_shape: LfoShape::Random,
            strips: [Strip { pan: -0.5, ..Strip::default() }, Strip { pan: 0.5, ..Strip::default() }, Strip::default()],
        }
    }
}

/// Peaks over a block, linear.
#[derive(Debug, Clone, Copy, Default)]
pub struct AdtMeters {
    pub input: [f32; 2],
    pub output: [f32; 2],
}

/// A small deterministic random generator (xorshift).
#[derive(Debug, Clone, Copy)]
struct Rng(u32);

impl Rng {
    /// -1..1
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

/// Wow and flutter of one machine, in ms. Each is a sine whose rate wanders a little, so the
/// two machines never lock together.
#[derive(Debug, Clone, Copy)]
struct Transport {
    wow: (f32, f32),
    flutter: (f32, f32),
    phases: [f32; 2],
    drift: f32,
    rng: Rng,
}

impl Transport {
    fn new(machine: usize) -> Self {
        Self { wow: WOW[machine], flutter: FLUTTER[machine], phases: [0.3 * machine as f32, 0.7 * machine as f32], drift: 0.0, rng: Rng(0x9E37_79B9 ^ (machine as u32 * 7919 + 1)) }
    }

    #[inline]
    fn next(&mut self, sr: f32) -> f32 {
        // Rate drift: a slow random walk of +/- 25 %
        self.drift = (self.drift + 0.0005 * self.rng.next()).clamp(-0.25, 0.25);
        let rate = 1.0 + self.drift;
        self.phases[0] = (self.phases[0] + self.wow.0 * rate / sr).fract();
        self.phases[1] = (self.phases[1] + self.flutter.0 * rate / sr).fract();
        let tau = std::f32::consts::TAU;
        self.wow.1 * (tau * self.phases[0]).sin() + self.flutter.1 * (tau * self.phases[1]).sin()
    }
}

/// The capstan motor of an ADT machine: the delay glides to its target with inertia.
#[derive(Debug, Clone, Copy, Default)]
struct Motor {
    delay_ms: f32,
    speed: f32,
}

impl Motor {
    #[inline]
    fn next(&mut self, target: f32, w: f32, dt: f32) -> f32 {
        let accel = w * w * (target - self.delay_ms) - 2.0 * w * self.speed;
        self.speed += accel * dt;
        self.delay_ms += self.speed * dt;
        self.delay_ms
    }
}

/// One path's tape stage.
#[derive(Debug, Clone, Copy)]
struct TapeStage {
    pre: Biquad,
    post: Biquad,
    states: [BiquadState; 2],
    lp: f32,
    lp_coef: f32,
    dc: DcBlocker,
    drive: f32,
}

#[inline]
fn tape_curve(x: f32) -> f32 {
    // Soft and slightly lopsided (the tape's hysteresis favors one polarity a little)
    let y = x / (1.0 + x.abs().powf(2.2)).powf(1.0 / 2.2);
    y + 0.04 * y * y
}

impl TapeStage {
    fn new(sr: f32) -> Self {
        let srd = sr as f64;
        Self {
            pre: high_shelf(EMPHASIS_HZ, EMPHASIS_DB, 0.7, srd),
            post: high_shelf(EMPHASIS_HZ, -EMPHASIS_DB, 0.7, srd),
            states: Default::default(),
            lp: 0.0,
            lp_coef: 1.0 - (-std::f32::consts::TAU * HEAD_LOSS_HZ.min(0.45 * sr) / sr).exp(),
            dc: DcBlocker::new((-std::f32::consts::TAU * 5.0 / sr).exp()),
            drive: 1.0,
        }
    }

    fn set(&mut self, drive: f32) {
        self.drive = db_to_gain(drive.clamp(0.0, 30.0) - DRIVE_OFFSET_DB);
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let e = self.states[0].process(&self.pre, x as f64) as f32;
        let s = tape_curve(e * self.drive) / self.drive;
        let d = self.states[1].process(&self.post, s as f64) as f32;
        self.lp += (d - self.lp) * self.lp_coef;
        self.dc.process(self.lp)
    }

    fn reset(&mut self) {
        self.states.iter_mut().for_each(BiquadState::reset);
        self.lp = 0.0;
        self.dc.reset();
    }
}

/// The LFO: a value in -1..1 for each double (ADT 2 runs half a cycle apart, with its own random
/// stream).
#[derive(Debug, Clone, Copy)]
struct Lfo {
    phase: f32,
    random: [[f32; 2]; 2],
    rng: Rng,
}

impl Lfo {
    fn new() -> Self {
        let mut rng = Rng(0x2545_F491);
        let random = [[rng.next(), rng.next()], [rng.next(), rng.next()]];
        Self { phase: 0.0, random, rng }
    }

    /// Advances by `cycles`; a new random target is drawn each time a cycle ends.
    #[inline]
    fn advance(&mut self, cycles: f32) {
        self.set_phase(self.phase + cycles);
    }

    fn set_phase(&mut self, phase: f32) {
        let wrapped = phase.rem_euclid(1.0);
        // A wrap (forward, or a jump back when following the transport) starts a new segment
        if phase >= 1.0 || wrapped + 0.5 < self.phase {
            for r in &mut self.random {
                r[0] = r[1];
                r[1] = self.rng.next();
            }
        }
        self.phase = wrapped;
    }

    #[inline]
    fn value(&self, shape: LfoShape, which: usize) -> f32 {
        let p = (self.phase + 0.5 * which as f32).fract();
        let tri = 1.0 - 4.0 * (p - 0.25).rem_euclid(1.0).min(1.0 - (p - 0.25).rem_euclid(1.0)).abs();
        let sine = (std::f32::consts::TAU * p).sin();
        match shape {
            LfoShape::Sine => sine,
            LfoShape::Triangle => tri,
            LfoShape::ReverseSine => -sine,
            LfoShape::ReverseTriangle => -tri,
            LfoShape::Random => {
                let [a, b] = self.random[which];
                let t = 0.5 - 0.5 * (std::f32::consts::PI * self.phase).cos();
                a + (b - a) * t
            }
        }
    }
}

/// A strip's per-channel gains, gliding over about 10 ms.
#[derive(Debug, Clone, Copy, Default)]
struct Gains {
    current: [f32; 3],
    target: [f32; 3],
}

impl Gains {
    /// Targets: left, right and the unpanned gain (for mono output).
    fn set(&mut self, strip: &Strip, on: bool) {
        let g = if !on || strip.mute || strip.level_db <= LEVEL_OFF_DB { 0.0 } else { db_to_gain(strip.level_db) };
        let g = if strip.invert { -g } else { g };
        let angle = (strip.pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        self.target = [g * angle.cos(), g * angle.sin(), g];
    }

    #[inline]
    fn next(&mut self, k: f32) -> [f32; 3] {
        for i in 0..3 {
            self.current[i] += (self.target[i] - self.current[i]) * k;
        }
        self.current
    }
}

pub struct Adt {
    sr: f32,
    live: bool,
    adt2: bool,
    /// Normal mode's source delay, samples (the latency without the source offset).
    advance: usize,
    buf: Vec<f32>,
    pos: usize,
    transports: [Transport; 3],
    motors: [Motor; 2],
    targets: [f32; 2],
    tapes: [TapeStage; 3],
    lfo: Lfo,
    lfo_step: f32,
    gains: [Gains; 3],
    gain_coef: f32,
    input: InputSource,
    settings: AdtSettings,
    /// The doubles' current delays relative to the source (ms), for the display.
    offsets: [f32; 2],
}

impl Adt {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate;
        let advance = (MAX_ADVANCE_MS * 0.001 * sr).round() as usize;
        let len = advance + ((MAX_DELAY_MS + 2.0) * 0.001 * sr) as usize + SRC_OFFSET + 8;
        let mut adt = Self {
            sr,
            live: false,
            adt2: false,
            advance,
            buf: vec![0.0; len],
            pos: 0,
            transports: [Transport::new(0), Transport::new(1), Transport::new(2)],
            motors: Default::default(),
            targets: [0.0; 2],
            tapes: [TapeStage::new(sr); 3],
            lfo: Lfo::new(),
            lfo_step: 0.0,
            gains: Default::default(),
            gain_coef: 1.0 - (-1.0 / (0.01 * sr)).exp(),
            input: InputSource::Both,
            settings: AdtSettings::default(),
            offsets: [0.0; 2],
        };
        let s = AdtSettings::default();
        adt.set(&s);
        adt.snap();
        adt
    }

    /// The latency for a mode, samples.
    pub fn latency_for(live: bool, sample_rate: f32) -> usize {
        SRC_OFFSET + if live { 0 } else { (MAX_ADVANCE_MS * 0.001 * sample_rate).round() as usize }
    }

    pub fn latency(&self) -> usize {
        SRC_OFFSET + if self.live { 0 } else { self.advance }
    }

    /// The doubles' delays relative to the source right now (ms; negative = ahead), including
    /// the motor glide but not wow and flutter.
    pub fn offsets_ms(&self) -> [f32; 2] {
        self.offsets
    }

    /// The delay range a double can reach in a mode (ms).
    pub fn delay_limits(live: bool) -> (f32, f32) {
        (if live { 0.0 } else { -MAX_ADVANCE_MS }, MAX_DELAY_MS)
    }

    /// Where a double's delay is headed, ms (before the motor glide).
    fn target(s: &AdtSettings, which: usize, lfo: f32) -> f32 {
        let position = if s.live { s.position_ms[which].abs() } else { s.position_ms[which] };
        let vari = s.varispeed.clamp(-1.0, 1.0) * s.varispeed_range_ms.clamp(1.0, MAX_RANGE_MS);
        let mod_ms = if s.lfo_on { lfo * s.lfo_range_ms.clamp(1.0, MAX_RANGE_MS) } else { 0.0 };
        let (lo, hi) = Self::delay_limits(s.live);
        (position.clamp(-POSITION_RANGE_MS, POSITION_RANGE_MS) + vari + mod_ms).clamp(lo, hi)
    }

    /// Applies new settings (once per block). Returns the latency, which changes with Live.
    pub fn set(&mut self, s: &AdtSettings) -> usize {
        if s.live != self.live {
            self.live = s.live;
            // The source jumps to its new delay; let the doubles start from where they belong
            for (m, &t) in self.motors.iter_mut().zip(&self.targets) {
                m.delay_ms = t.max(Self::delay_limits(s.live).0);
                m.speed = 0.0;
            }
        }
        if s.adt2 && !self.adt2 {
            self.motors[1] = Motor { delay_ms: self.targets[1], speed: 0.0 };
        }
        self.adt2 = s.adt2;
        self.input = s.input;
        self.lfo_step = s.lfo_hz.max(0.0) / self.sr;
        for (which, target) in self.targets.iter_mut().enumerate() {
            *target = Self::target(s, which, self.lfo.value(s.lfo_shape, which));
        }
        for i in 0..3 {
            self.tapes[i].set(s.strips[i].drive);
            self.gains[i].set(&s.strips[i], i < 2 || s.adt2);
        }
        self.settings = *s;
        self.latency()
    }

    /// Sets the LFO phase (0..1 of a cycle), to follow the host transport when synced.
    pub fn set_lfo_phase(&mut self, phase: f32) {
        self.lfo.set_phase(phase);
    }

    /// Jumps the motors and gains to their targets.
    pub fn snap(&mut self) {
        for (m, &t) in self.motors.iter_mut().zip(&self.targets) {
            *m = Motor { delay_ms: t, speed: 0.0 };
        }
        for g in &mut self.gains {
            g.current = g.target;
        }
        self.offsets = self.targets;
    }

    pub fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.tapes.iter_mut().for_each(TapeStage::reset);
        self.snap();
    }

    /// Reads the tape `delay` samples back (cubic interpolation).
    #[inline]
    fn read(&self, delay: f32) -> f32 {
        let len = self.buf.len();
        let d = delay.clamp(1.0, (len - 4) as f32);
        let i = d.floor() as usize;
        let t = d - i as f32;
        let at = |k: usize| self.buf[(self.pos + len - k) % len];
        let (y0, y1, y2, y3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * t + c2) * t + c1) * t + y1
    }

    /// Processes one frame. `channels_in` 1 or 2; `stereo_out` false sums the strips without
    /// panning; `mono_monitor` folds a stereo output to mono.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels_in: usize, stereo_out: bool, mono_monitor: bool, meters: &mut AdtMeters) -> [f32; 2] {
        meters.input[0] = meters.input[0].max(x[0].abs());
        meters.input[1] = meters.input[1].max(x[if channels_in > 1 { 1 } else { 0 }].abs());
        let mono = if channels_in < 2 {
            x[0]
        } else {
            match self.input {
                InputSource::Left => x[0],
                InputSource::Right => x[1],
                InputSource::Both => 0.5 * (x[0] + x[1]),
            }
        };
        let len = self.buf.len();
        self.pos = (self.pos + 1) % len;
        self.buf[self.pos] = mono;

        // The LFO moves the targets continuously; the motors glide after them
        self.lfo.advance(self.lfo_step);
        let s = self.settings;
        let sr = self.sr;
        let ms = 0.001 * sr;
        let w = std::f32::consts::TAU * MOTOR_HZ;
        let dt = 1.0 / sr;
        let doubles = if self.adt2 { 2 } else { 1 };
        let src_delay = (if self.live { 0.0 } else { self.advance as f32 }) + SRC_OFFSET as f32;
        let mut paths = [0.0f32; 3];
        let wow = self.transports[0].next(sr);
        paths[0] = self.read(src_delay + wow.max(-0.9 / ms) * ms);
        for k in 0..doubles {
            let lfo = if s.lfo_on { self.lfo.value(s.lfo_shape, k) } else { 0.0 };
            self.targets[k] = Self::target(&s, k, lfo);
            let d = self.motors[k].next(self.targets[k], w, dt);
            self.offsets[k] = d;
            let wow = self.transports[k + 1].next(sr);
            paths[k + 1] = self.read(src_delay + (d + wow) * ms);
        }

        let mut out = [0.0f32; 2];
        let k = self.gain_coef;
        for i in 0..3 {
            let g = self.gains[i].next(k);
            if g == [0.0; 3] {
                continue;
            }
            let v = self.tapes[i].process(paths[i]);
            if stereo_out {
                out[0] += v * g[0];
                out[1] += v * g[1];
            } else {
                out[0] += v * g[2];
            }
        }
        if !stereo_out {
            out[1] = out[0];
        } else if mono_monitor {
            let m = std::f32::consts::FRAC_1_SQRT_2 * (out[0] + out[1]);
            out = [m, m];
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

    /// Noise bursts (so a delay shows up clearly in a cross-correlation).
    fn signal(n: usize) -> Vec<f32> {
        let mut rng = Rng(12345);
        (0..n).map(|i| if (i / 2400) % 2 == 0 { 0.3 * rng.next() } else { 0.0 }).collect()
    }

    fn settings() -> AdtSettings {
        let clean = Strip { drive: 0.0, ..Strip::default() };
        AdtSettings {
            lfo_on: false,
            strips: [Strip { pan: -1.0, ..clean }, Strip { pan: 1.0, ..clean }, Strip { pan: 0.0, ..clean }],
            ..AdtSettings::default()
        }
    }

    fn run(s: &AdtSettings, x: &[f32]) -> (Vec<[f32; 2]>, Adt) {
        let mut adt = Adt::new(SR);
        adt.set(s);
        adt.snap();
        let mut m = AdtMeters::default();
        let y = x.iter().map(|&v| adt.process([v, v], 1, true, false, &mut m)).collect();
        (y, adt)
    }

    /// The lag (samples) at which `y` best matches `x`.
    fn lag(x: &[f32], y: &[f32], max: usize) -> usize {
        (0..max)
            .max_by(|&a, &b| {
                let c = |l: usize| (l..x.len()).map(|i| x[i - l] * y[i]).sum::<f32>();
                c(a).partial_cmp(&c(b)).unwrap()
            })
            .unwrap()
    }

    #[test]
    fn source_plays_at_the_latency_and_the_double_at_its_position() {
        let x = signal(24_000);
        for (live, pos) in [(false, 10.0), (false, -12.0), (true, 15.0), (true, -15.0)] {
            let s = AdtSettings { live, position_ms: [pos, 0.0], ..settings() };
            let (y, adt) = run(&s, &x);
            let left: Vec<f32> = y.iter().map(|v| v[0]).collect();
            let right: Vec<f32> = y.iter().map(|v| v[1]).collect();
            let latency = adt.latency();
            assert_eq!(latency, Adt::latency_for(live, SR));
            let src = lag(&x, &left, 6000) as i32;
            assert!((src - latency as i32).abs() <= 1, "live {live}: source at {src}, latency {latency}");
            let expect = if live { pos.abs() } else { pos };
            let dbl = lag(&x, &right, 6000) as f32;
            let rel = (dbl - latency as f32) / (0.001 * SR);
            assert!((rel - expect).abs() < 0.15, "live {live}, position {pos}: double at {rel} ms");
        }
    }

    #[test]
    fn hard_panned_paths_come_out_at_the_input_level() {
        let x: Vec<f32> = (0..24_000).map(|i| 0.1 * (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin()).collect();
        let (y, _) = run(&settings(), &x);
        for c in 0..2 {
            let rms = (y[12_000..].iter().map(|v| v[c] * v[c]).sum::<f32>() / 12_000.0).sqrt();
            let db = 20.0 * (rms / (0.1 / 2f32.sqrt())).log10();
            assert!(db.abs() < 0.5, "channel {c}: {db} dB");
        }
    }

    #[test]
    fn the_varispeed_glides_like_a_motor() {
        let mut adt = Adt::new(SR);
        let mut s = settings();
        adt.set(&s);
        adt.snap();
        s.varispeed = 1.0;
        adt.set(&s);
        let mut m = AdtMeters::default();
        let start = adt.offsets_ms()[0];
        let target = start + s.varispeed_range_ms;
        let mut reached = None;
        let mut max_step = 0.0f32;
        let mut last = start;
        for i in 0..48_000 {
            adt.process([0.0; 2], 1, true, false, &mut m);
            let d = adt.offsets_ms()[0];
            max_step = max_step.max((d - last).abs());
            last = d;
            if reached.is_none() && d > start + 0.9 * (target - start) {
                reached = Some(i);
            }
        }
        let reached = reached.expect("never got there") as f32 / SR;
        assert!((0.15..0.6).contains(&reached), "90 % after {reached} s");
        // The speed change stays a pitch bend, not a jump (under about 1.5 semitones here)
        assert!(max_step * 0.001 * SR < 0.1, "fastest change {max_step} ms per sample");
        assert!((last - target).abs() < 0.05);
    }

    #[test]
    fn the_lfo_stays_within_its_range() {
        for shape in [LfoShape::Sine, LfoShape::Triangle, LfoShape::ReverseSine, LfoShape::ReverseTriangle, LfoShape::Random] {
            let s = AdtSettings { lfo_on: true, lfo_shape: shape, lfo_range_ms: 5.0, lfo_hz: 2.0, adt2: true, position_ms: [12.0, -12.0], ..settings() };
            let mut adt = Adt::new(SR);
            adt.set(&s);
            adt.snap();
            let mut m = AdtMeters::default();
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            for i in 0..96_000 {
                if i % 32 == 0 {
                    adt.set(&s);
                }
                adt.process([0.0; 2], 1, true, false, &mut m);
                for k in 0..2 {
                    lo[k] = lo[k].min(adt.offsets_ms()[k]);
                    hi[k] = hi[k].max(adt.offsets_ms()[k]);
                }
            }
            for k in 0..2 {
                let p = s.position_ms[k];
                assert!(lo[k] > p - 5.3 && hi[k] < p + 5.3, "{shape:?} {k}: {} .. {}", lo[k], hi[k]);
                assert!(hi[k] - lo[k] > 2.0, "{shape:?} {k}: hardly moves ({} .. {})", lo[k], hi[k]);
            }
        }
    }

    #[test]
    fn inverting_one_path_at_zero_offset_cancels_the_lows() {
        let x: Vec<f32> = (0..48_000).map(|i| 0.1 * (std::f32::consts::TAU * 150.0 * i as f32 / SR).sin()).collect();
        let centered = |invert| {
            let clean = Strip { drive: 0.0, ..Strip::default() };
            let s = AdtSettings { position_ms: [0.0, 0.0], strips: [clean, Strip { invert, ..clean }, clean], ..settings() };
            let (y, _) = run(&s, &x);
            (y[24_000..].iter().map(|v| v[0] * v[0]).sum::<f32>() / 24_000.0).sqrt()
        };
        let db = 20.0 * (centered(true) / centered(false)).log10();
        assert!(db < -20.0, "phasing null only {db} dB");
    }

    #[test]
    fn drive_saturates_loud_signals() {
        let x: Vec<f32> = (0..24_000).map(|i| 0.7 * (std::f32::consts::TAU * 200.0 * i as f32 / SR).sin()).collect();
        let peak = |drive| {
            let st = Strip { drive, pan: -1.0, ..Strip::default() };
            let s = AdtSettings { strips: [st, Strip { mute: true, ..st }, st], ..settings() };
            run(&s, &x).0[12_000..].iter().map(|v| v[0].abs()).fold(0.0f32, f32::max)
        };
        let (clean, hot) = (peak(0.0), peak(30.0));
        assert!(clean > 0.6 && hot < 0.75 * clean, "peaks {clean} -> {hot}");
    }
}
