//! A pitch doubler: up to six voices, each a copy of the input that is detuned while keeping its
//! duration, delayed, leveled and panned, with its own pitch modulation, an octave-down switch
//! and feedback. Low and high shelves color the voices; the direct signal passes untouched.
//!
//! Each voice is a two-tap splicing pitch shifter on its own delay line. The active tap drifts
//! through a window of delays at the rate the pitch ratio asks for; before it runs off the edge a
//! second tap starts at the point inside the window whose recent waveform best matches it, and
//! the two cross-fade. The window length is set by Range: one period of the lowest frequency the
//! voices should handle (80 Hz or 20 Hz), and half of it plus a millisecond is the voices'
//! inherent latency. With Align on, the direct signal is delayed by that latency (reported to the
//! host) so voice delays can reach 0; with it off nothing is delayed and voices can come no
//! sooner than the inherent latency.

use crate::db_to_gain;
use craft_dsp::dsp::DelayLine;
use craft_dsp::filter::Svf;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

/// Number of voices.
pub const VOICES: usize = 6;
pub const DELAY_MAX_MS: f32 = 100.0;
pub const DETUNE_MAX: f32 = 100.0;
pub const DEPTH_MAX: f32 = 200.0;
pub const RATE_MIN: f32 = 0.1;
pub const RATE_MAX: f32 = 400.0;
/// Voice and direct gain range (dB).
pub const GAIN_MIN_DB: f32 = -48.0;
/// Pan range (degrees each side).
pub const PAN_MAX: f32 = 45.0;
pub const SHELF_MAX_DB: f32 = 12.0;
pub const SHELF_MIN_DB: f32 = -88.0;
/// Frequency range of the shelves and the feedback high-pass.
pub const FREQ_MIN: f32 = 16.0;
pub const FREQ_MAX: f32 = 21357.0;
pub const MASTER_MIN_DB: f32 = -24.0;

/// The shortest delay a tap reads at (ms) below the window.
const FLOOR_MS: f32 = 1.0;
/// Cross-fades last this share of the window.
const FADE_SHARE: f64 = 0.3;
/// The span of waveform compared when choosing a splice point (ms).
const MATCH_MS: f32 = 2.5;
/// Glide time of delay changes (ms).
const DELAY_GLIDE_MS: f32 = 60.0;
/// Fade out and in around Range and Align changes (ms).
const SWITCH_FADE_MS: f32 = 8.0;

/// The lowest frequency the voices detune cleanly; sets their inherent latency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    Hz20,
    Hz80,
}

impl Range {
    /// The voices' inherent latency (ms).
    pub fn latency_ms(self) -> f32 {
        match self {
            Range::Hz20 => 24.0,
            Range::Hz80 => 7.0,
        }
    }

    /// The splicing window (ms).
    fn window_ms(self) -> f32 {
        2.0 * (self.latency_ms() - FLOOR_MS)
    }
}

/// Which input a voice takes from a stereo source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routing {
    Both,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceSettings {
    pub on: bool,
    pub gain_db: f32,
    /// Degrees, -45 (left) to +45 (right).
    pub pan: f32,
    /// Delay relative to the direct signal (ms).
    pub delay_ms: f32,
    /// Share of the voice fed back into its input, 0 to 1.
    pub feedback: f32,
    pub octave: bool,
    /// Cents.
    pub detune: f32,
    /// Cents; negative starts downward.
    pub depth: f32,
    pub rate_hz: f32,
    pub routing: Routing,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self { on: true, gain_db: -6.0, pan: 0.0, delay_ms: 10.0, feedback: 0.0, octave: false, detune: 0.0, depth: 0.0, rate_hz: 1.0, routing: Routing::Both }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShelfSettings {
    pub on: bool,
    pub gain_db: f32,
    pub freq: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoublerSettings {
    pub voices: [VoiceSettings; VOICES],
    pub direct_on: bool,
    pub direct_gain_db: f32,
    pub direct_pan: f32,
    pub align: bool,
    pub feedback_hp: f32,
    pub range: Range,
    pub low: ShelfSettings,
    pub high: ShelfSettings,
    pub master_db: f32,
}

impl Default for DoublerSettings {
    fn default() -> Self {
        Self {
            voices: [VoiceSettings::default(); VOICES],
            direct_on: true,
            direct_gain_db: 0.0,
            direct_pan: 0.0,
            align: false,
            feedback_hp: FREQ_MIN,
            range: Range::Hz80,
            low: ShelfSettings { on: true, gain_db: 0.0, freq: 101.0 },
            high: ShelfSettings { on: true, gain_db: 0.0, freq: 1306.0 },
            master_db: 0.0,
        }
    }
}

/// Peaks of the last block, and each voice's current detune.
#[derive(Debug, Clone, Copy, Default)]
pub struct DoublerMeters {
    pub output: [f32; 2],
    /// Cents, including modulation and the octave.
    pub cents: [f32; VOICES],
}

/// Constant-power pan: (left, right) gains for -45..+45 degrees, 0.707 each in the middle.
pub fn pan_gains(degrees: f32) -> [f32; 2] {
    let angle = (degrees.clamp(-PAN_MAX, PAN_MAX) / PAN_MAX + 1.0) * FRAC_PI_4;
    [angle.cos(), angle.sin()]
}

/// Balance for a stereo source: both sides at unity in the middle, the far side fading out.
fn balance_gains(degrees: f32) -> [f32; 2] {
    pan_gains(degrees).map(|g| (g * std::f32::consts::SQRT_2).min(1.0))
}

/// A gentle limit for the feedback path, so even 100 % can't run away to infinity.
#[inline]
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

#[inline]
fn hermite(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * t + c2) * t + c1) * t + x0
}

/// A circular buffer read at fractional delays.
struct Line {
    buf: Vec<f32>,
    mask: usize,
    /// Where the next sample goes.
    write: usize,
}

impl Line {
    fn new(capacity: usize) -> Self {
        let size = capacity.next_power_of_two();
        Self { buf: vec![0.0; size], mask: size - 1, write: 0 }
    }

    fn push(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }

    /// The sample `k` (whole) samples ago; 0 is the newest.
    #[inline]
    fn at(&self, k: usize) -> f32 {
        self.buf[(self.write.wrapping_sub(1 + k)) & self.mask]
    }

    /// The signal `delay` samples ago (at least 1).
    #[inline]
    fn read(&self, delay: f64) -> f32 {
        let d = delay.max(1.0);
        let k = d.floor();
        let t = (d - k) as f32;
        let k = k as usize;
        hermite(self.at(k - 1), self.at(k), self.at(k + 1), self.at(k + 2), t)
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// One voice: its delay line, the two shifter taps and the modulator.
struct Voice {
    line: Line,
    /// Tap offsets above the floor (samples) and which tap is playing.
    taps: [f64; 2],
    active: usize,
    /// Cross-fade progress (0..1) toward the active tap; 1 when not fading.
    fade: f64,
    /// Current base delay (samples), gliding toward the target.
    base: f64,
    phase: f32,
    feedback_hp: Svf,
    last: f32,
    /// Smoothed output gains (left, right, unpanned).
    gains: [f32; 3],
    cents: f32,
}

impl Voice {
    fn new(capacity: usize) -> Self {
        Self {
            line: Line::new(capacity),
            taps: [0.0; 2],
            active: 0,
            fade: 1.0,
            base: 0.0,
            phase: 0.0,
            feedback_hp: Svf::default(),
            last: 0.0,
            gains: [0.0; 3],
            cents: 0.0,
        }
    }
}

/// Coefficients of one shelf (RBJ, shelf slope 1).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Coefs {
    b: [f32; 3],
    a: [f32; 2],
}

const IDENTITY: Coefs = Coefs { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };

fn shelf_coefs(high: bool, s: &ShelfSettings, sample_rate: f32) -> Coefs {
    if !s.on || s.gain_db.abs() < 1e-3 {
        return IDENTITY;
    }
    let a = 10f64.powf(s.gain_db as f64 / 40.0);
    let w0 = 2.0 * std::f64::consts::PI * (s.freq as f64).clamp(1.0, sample_rate as f64 * 0.49) / sample_rate as f64;
    let (sin, cos) = w0.sin_cos();
    let alpha = sin / 2.0 * 2f64.sqrt();
    let sq = 2.0 * a.sqrt() * alpha;
    let sign = if high { -1.0 } else { 1.0 };
    let b0 = a * ((a + 1.0) - sign * (a - 1.0) * cos + sq);
    let b1 = sign * 2.0 * a * ((a - 1.0) - sign * (a + 1.0) * cos);
    let b2 = a * ((a + 1.0) - sign * (a - 1.0) * cos - sq);
    let a0 = (a + 1.0) + sign * (a - 1.0) * cos + sq;
    let a1 = -sign * 2.0 * ((a - 1.0) + sign * (a + 1.0) * cos);
    let a2 = (a + 1.0) + sign * (a - 1.0) * cos - sq;
    Coefs { b: [(b0 / a0) as f32, (b1 / a0) as f32, (b2 / a0) as f32], a: [(a1 / a0) as f32, (a2 / a0) as f32] }
}

/// The shelves' combined response (dB) at `freq`, for the display.
pub fn eq_response_db(low: &ShelfSettings, high: &ShelfSettings, freq: f32, sample_rate: f32) -> f32 {
    let w = 2.0 * std::f64::consts::PI * freq as f64 / sample_rate as f64;
    let mag = |c: &Coefs| {
        let (z1, z2) = (num(-w), num(-2.0 * w));
        let n = (c.b[0] as f64 + c.b[1] as f64 * z1.0 + c.b[2] as f64 * z2.0, c.b[1] as f64 * z1.1 + c.b[2] as f64 * z2.1);
        let d = (1.0 + c.a[0] as f64 * z1.0 + c.a[1] as f64 * z2.0, c.a[0] as f64 * z1.1 + c.a[1] as f64 * z2.1);
        ((n.0 * n.0 + n.1 * n.1) / (d.0 * d.0 + d.1 * d.1)).sqrt()
    };
    let total = mag(&shelf_coefs(false, low, sample_rate)) * mag(&shelf_coefs(true, high, sample_rate));
    (20.0 * total.max(1e-9).log10()) as f32
}

fn num(w: f64) -> (f64, f64) {
    (w.cos(), w.sin())
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    s1: f32,
    s2: f32,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, c: &Coefs, x: f32) -> f32 {
        let y = c.b[0] * x + self.s1;
        self.s1 = c.b[1] * x - c.a[0] * y + self.s2;
        self.s2 = c.b[2] * x - c.a[1] * y;
        y
    }
}

pub struct Doubler {
    sample_rate: f32,
    voices: Vec<Voice>,
    direct: [DelayLine; 2],
    settings: DoublerSettings,
    /// Range and Align in effect (they change behind a short fade).
    range: Range,
    align: bool,
    /// Output level during switch fades, and whether a fade-out is under way.
    switch_gain: f32,
    switching: bool,
    window: f64,
    floor: f64,
    coefs: [Coefs; 2],
    eq: [[BiquadState; 2]; 2],
    direct_gains: [f32; 2],
    master: f32,
    glide: f64,
    gain_coef: f32,
    match_buf: Vec<f32>,
}

impl Doubler {
    pub fn new(sample_rate: f32) -> Self {
        let capacity = ((DELAY_MAX_MS + FLOOR_MS + 1.25 * Range::Hz20.window_ms() + 2.0 * MATCH_MS + 2.0) * 0.001 * sample_rate) as usize + 8;
        let direct_capacity = (Range::Hz20.latency_ms() * 0.001 * sample_rate) as usize + 2;
        let mut d = Self {
            sample_rate,
            voices: (0..VOICES).map(|_| Voice::new(capacity)).collect(),
            direct: [DelayLine::new(direct_capacity), DelayLine::new(direct_capacity)],
            settings: DoublerSettings::default(),
            range: Range::Hz80,
            align: false,
            switch_gain: 1.0,
            switching: false,
            window: 0.0,
            floor: 0.0,
            coefs: [IDENTITY; 2],
            eq: Default::default(),
            direct_gains: [1.0; 2],
            master: 1.0,
            glide: 1.0 - (-1.0 / (DELAY_GLIDE_MS as f64 * 0.001 * sample_rate as f64)).exp(),
            gain_coef: 1.0 - (-1.0 / (0.005 * sample_rate)).exp(),
            match_buf: vec![0.0; (MATCH_MS * 0.001 * sample_rate) as usize + 1],
        };
        d.apply_switches(Range::Hz80, false);
        d
    }

    /// The latency reported to the host for these settings (samples).
    pub fn latency_for(range: Range, align: bool, sample_rate: f32) -> usize {
        if align {
            (range.latency_ms() * 0.001 * sample_rate).round() as usize
        } else {
            0
        }
    }

    /// The latency currently in effect (samples).
    pub fn latency(&self) -> usize {
        Self::latency_for(self.range, self.align, self.sample_rate)
    }

    fn inherent(&self) -> f64 {
        (self.range.latency_ms() * 0.001 * self.sample_rate).round() as f64
    }

    fn apply_switches(&mut self, range: Range, align: bool) {
        self.range = range;
        self.align = align;
        let ms = 0.001 * self.sample_rate as f64;
        self.window = range.window_ms() as f64 * ms;
        self.floor = self.inherent() - self.window / 2.0;
        let latency = self.latency();
        self.direct.iter_mut().for_each(|d| d.set_delay(latency));
        for i in 0..VOICES {
            let base = self.base_target(&self.settings.voices[i]);
            let window = self.window;
            let v = &mut self.voices[i];
            v.taps = [window / 2.0; 2];
            v.active = 0;
            v.fade = 1.0;
            v.base = base;
        }
    }

    /// Where a voice's base delay should be (samples): its total delay less the shifter's mean.
    fn base_target(&self, v: &VoiceSettings) -> f64 {
        let delay = v.delay_ms.clamp(0.0, DELAY_MAX_MS) as f64 * 0.001 * self.sample_rate as f64;
        let inherent = self.inherent();
        let total = if self.align { inherent + delay } else { delay.max(inherent) };
        total - inherent
    }

    /// Takes new settings. Returns the latency to report, which changes only after a Range or
    /// Align change has faded through.
    pub fn set(&mut self, s: &DoublerSettings) -> usize {
        self.settings = *s;
        if s.range != self.range || s.align != self.align {
            self.switching = true;
        }
        let sr = self.sample_rate;
        for v in &mut self.voices {
            v.feedback_hp.set(s.feedback_hp.clamp(FREQ_MIN, FREQ_MAX), std::f32::consts::FRAC_1_SQRT_2, sr);
        }
        self.coefs = [shelf_coefs(false, &s.low, sr), shelf_coefs(true, &s.high, sr)];
        self.latency()
    }

    /// Jumps every glide to its target (after loading settings while stopped).
    pub fn snap(&mut self) {
        if self.switching {
            self.switching = false;
            self.apply_switches(self.settings.range, self.settings.align);
        }
        let s = self.settings;
        for i in 0..VOICES {
            let base = self.base_target(&s.voices[i]);
            self.voices[i].base = base;
            self.voices[i].gains = voice_gains(&s.voices[i]);
        }
        self.direct_gains = direct_gains(&s, true, true);
        self.master = db_to_gain(s.master_db.clamp(MASTER_MIN_DB, 0.0));
        self.switch_gain = 1.0;
    }

    pub fn reset(&mut self) {
        for v in &mut self.voices {
            v.line.clear();
            v.feedback_hp.reset();
            v.last = 0.0;
            v.phase = 0.0;
        }
        self.direct.iter_mut().for_each(DelayLine::reset);
        self.eq = Default::default();
        self.snap();
    }

    /// Starts every voice's modulation together, at the top of its cycle's rising half.
    pub fn reset_modulation(&mut self) {
        self.voices.iter_mut().for_each(|v| v.phase = 0.0);
    }

    /// Processes one sample frame. `channels_in` is 1 or 2; with `stereo_out` false the result
    /// is in the first element (the second is a copy).
    pub fn process(&mut self, x: [f32; 2], channels_in: usize, stereo_out: bool, meters: &mut DoublerMeters) -> [f32; 2] {
        let s = self.settings;
        // Range and Align changes fade out, take effect, then fade back in
        let fade_step = 1.0 / (SWITCH_FADE_MS * 0.001 * self.sample_rate);
        if self.switching {
            self.switch_gain -= fade_step;
            if self.switch_gain <= 0.0 {
                self.switch_gain = 0.0;
                self.switching = false;
                self.apply_switches(s.range, s.align);
            }
        } else if self.switch_gain < 1.0 {
            self.switch_gain = (self.switch_gain + fade_step).min(1.0);
        }

        let stereo_in = channels_in > 1;
        let mono_in = if stereo_in { 0.5 * (x[0] + x[1]) } else { x[0] };
        let mut wet = [0.0f32; 2];
        let mut wet_mono = 0.0f32;
        let window = self.window;
        let floor = self.floor;
        let fade_len = (FADE_SHARE * window).max(1.0);
        let lo_limit = -(floor - 3.0).max(0.0);
        let hi_limit = 1.25 * window;
        let sr = self.sample_rate;
        for i in 0..VOICES {
            let vs = s.voices[i];
            let base_target = self.base_target(&vs);
            let v = &mut self.voices[i];
            let input = if !stereo_in {
                mono_in
            } else {
                match vs.routing {
                    Routing::Both => mono_in,
                    Routing::Left => x[0],
                    Routing::Right => x[1],
                }
            };
            let fb = if vs.feedback > 0.0 { soft(vs.feedback * v.feedback_hp.highpass(v.last)) } else { 0.0 };
            v.line.push(input + fb);

            // Pitch: detune plus modulation, an octave lower when asked
            let cents = vs.detune + vs.depth * (TAU * v.phase).sin();
            v.phase = (v.phase + vs.rate_hz.clamp(RATE_MIN, RATE_MAX) / sr).fract();
            let ratio = (cents / 1200.0).exp2() as f64 * if vs.octave { 0.5 } else { 1.0 };
            v.cents = cents - if vs.octave { 1200.0 } else { 0.0 };
            let drift = 1.0 - ratio;

            // Taps drift through the window; splice before the playing one leaves it
            v.taps[0] = (v.taps[0] + drift).clamp(lo_limit, hi_limit);
            v.taps[1] = (v.taps[1] + drift).clamp(lo_limit, hi_limit);
            if v.fade >= 1.0 {
                let ahead = v.taps[v.active] + drift * fade_len;
                if (drift > 0.0 && ahead >= window) || (drift < 0.0 && ahead <= 0.0) {
                    let from = v.taps[v.active];
                    let (lo, hi) = if drift > 0.0 { (0.1 * window, 0.5 * window) } else { (0.5 * window, 0.9 * window) };
                    let to = best_match(&v.line, &mut self.match_buf, v.base + floor, from, lo, hi);
                    v.active ^= 1;
                    v.taps[v.active] = to;
                    v.fade = 0.0;
                }
            }
            v.base += (base_target - v.base) * self.glide;
            let at = v.base + floor;
            let y = if v.fade < 1.0 {
                v.fade = (v.fade + 1.0 / fade_len).min(1.0);
                let t = (v.fade as f32) * FRAC_PI_2;
                let (new_w, old_w) = (t.sin().powi(2), t.cos().powi(2));
                v.line.read(at + v.taps[v.active]) * new_w + v.line.read(at + v.taps[v.active ^ 1]) * old_w
            } else {
                v.line.read(at + v.taps[v.active])
            };
            v.last = y;

            let target = voice_gains(&vs);
            for k in 0..3 {
                v.gains[k] += (target[k] - v.gains[k]) * self.gain_coef;
            }
            wet[0] += y * v.gains[0];
            wet[1] += y * v.gains[1];
            wet_mono += y * v.gains[2];
            meters.cents[i] = v.cents;
        }

        // Shelves on the voices
        let channels = if stereo_out { 2 } else { 1 };
        if !stereo_out {
            wet[0] = wet_mono;
        }
        for c in 0..channels {
            for (k, coefs) in self.coefs.iter().enumerate() {
                if *coefs != IDENTITY {
                    wet[c] = self.eq[k][c].process(coefs, wet[c]);
                }
            }
        }

        // The direct signal, delayed to line up with the voices when aligned
        let d = [self.direct[0].process(x[0]), self.direct[1].process(if stereo_in { x[1] } else { x[0] })];
        let target = direct_gains(&s, stereo_in, stereo_out);
        for c in 0..2 {
            self.direct_gains[c] += (target[c] - self.direct_gains[c]) * self.gain_coef;
        }
        let master_target = db_to_gain(s.master_db.clamp(MASTER_MIN_DB, 0.0)) * self.switch_gain;
        self.master += (master_target - self.master) * self.gain_coef;
        let y = if stereo_out {
            [(wet[0] + d[0] * self.direct_gains[0]) * self.master, (wet[1] + d[1] * self.direct_gains[1]) * self.master]
        } else {
            let direct = if stereo_in { 0.5 * (d[0] + d[1]) } else { d[0] };
            let m = (wet[0] + direct * self.direct_gains[0]) * self.master;
            [m, m]
        };
        meters.output[0] = meters.output[0].max(y[0].abs());
        meters.output[1] = meters.output[1].max(y[1].abs());
        y
    }
}

/// A voice's output gains: left, right and unpanned.
fn voice_gains(vs: &VoiceSettings) -> [f32; 3] {
    let g = if vs.on { db_to_gain(vs.gain_db.max(GAIN_MIN_DB)) } else { 0.0 };
    let p = pan_gains(vs.pan);
    [g * p[0], g * p[1], g]
}

/// The direct signal's gains: panned from a mono source, balanced from a stereo one.
fn direct_gains(s: &DoublerSettings, stereo_in: bool, stereo_out: bool) -> [f32; 2] {
    let g = if s.direct_on { db_to_gain(s.direct_gain_db.max(GAIN_MIN_DB)) } else { 0.0 };
    let pan = if stereo_in { balance_gains(s.direct_pan) } else { pan_gains(s.direct_pan) };
    if stereo_out {
        [g * pan[0], g * pan[1]]
    } else {
        [g, 0.0]
    }
}

/// The tap offset in `lo..=hi` whose recent waveform best matches the one at `from`, so the
/// splice joins like with like. `start` is the delay the offsets are measured from. The jump is
/// a whole number of samples, so the waveforms line up exactly.
fn best_match(line: &Line, scratch: &mut [f32], start: f64, from: f64, lo: f64, hi: f64) -> f64 {
    let n = scratch.len();
    let step = (n / 64).max(1);
    let reference = (start + from).round().max(1.0) as i64;
    let (j_lo, j_hi) = ((lo - from).ceil() as i64, (hi - from).floor() as i64);
    let mid = (j_lo + j_hi) / 2;
    let mut energy = 0.0f32;
    for (k, r) in scratch.iter_mut().enumerate() {
        *r = line.at(reference as usize + k);
        energy += *r * *r;
    }
    if energy < 1e-9 || j_lo > j_hi {
        return (from + mid as f64).clamp(lo, hi);
    }
    let score = |j: i64| {
        let at = (reference + j).max(1) as usize;
        let (mut dot, mut e) = (0.0f32, 0.0f32);
        let mut k = 0;
        while k < n {
            let b = line.at(at + k);
            dot += scratch[k] * b;
            e += b * b;
            k += step;
        }
        if e < 1e-12 {
            -1.0
        } else {
            dot / (e * energy / step as f32).sqrt()
        }
    };
    let coarse = (step as i64 * 2).max(1);
    let mut best = (mid, f32::MIN);
    let mut j = j_lo;
    while j <= j_hi {
        let c = score(j);
        if c > best.1 {
            best = (j, c);
        }
        j += coarse;
    }
    let center = best.0;
    for j in (center - coarse).max(j_lo)..=(center + coarse).min(j_hi) {
        let c = score(j);
        if c > best.1 {
            best = (j, c);
        }
    }
    from + best.0 as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn solo(voice: VoiceSettings) -> DoublerSettings {
        let mut s = DoublerSettings::default();
        s.direct_on = false;
        s.voices = [VoiceSettings { on: false, ..voice }; VOICES];
        s.voices[0] = VoiceSettings { on: true, gain_db: 0.0, ..voice };
        s
    }

    fn run(s: &DoublerSettings, input: impl Fn(usize) -> f32, len: usize) -> Vec<[f32; 2]> {
        let mut d = Doubler::new(SR);
        d.set(s);
        d.snap();
        let mut m = DoublerMeters::default();
        (0..len).map(|n| d.process([input(n), input(n)], 1, true, &mut m)).collect()
    }

    fn sine(f: f32) -> impl Fn(usize) -> f32 {
        move |n| 0.5 * (TAU * f * n as f32 / SR).sin()
    }

    /// The frequency of a signal from its upward zero crossings.
    fn frequency(x: &[f32]) -> f32 {
        let crossings: Vec<f32> = (1..x.len()).filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0).map(|i| i as f32 - x[i] / (x[i] - x[i - 1])).collect();
        (crossings.len() - 1) as f32 * SR / (crossings[crossings.len() - 1] - crossings[0])
    }

    fn mono(y: &[[f32; 2]]) -> Vec<f32> {
        y.iter().map(|v| v[0] + v[1]).collect()
    }

    #[test]
    fn an_undetuned_voice_is_a_pure_delay() {
        let s = solo(VoiceSettings { delay_ms: 20.0, pan: 0.0, ..Default::default() });
        let y = run(&s, |n| if n == 100 { 1.0 } else { 0.0 }, 4000);
        let peak = (0..y.len()).max_by(|&a, &b| y[a][0].abs().total_cmp(&y[b][0].abs())).unwrap();
        // Align off: 20 ms is past the 7 ms inherent latency, so the voice lands at 20 ms
        assert_eq!(peak, 100 + 960);
        assert!((y[peak][0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "{}", y[peak][0]);
    }

    #[test]
    fn delays_respect_align_and_range() {
        // Align off: the voice can't come sooner than the inherent latency
        let s = solo(VoiceSettings { delay_ms: 0.0, ..Default::default() });
        let y = run(&s, |n| if n == 100 { 1.0 } else { 0.0 }, 4000);
        let peak = (0..y.len()).max_by(|&a, &b| y[a][0].abs().total_cmp(&y[b][0].abs())).unwrap();
        assert_eq!(peak, 100 + 336);
        // Align on: the direct waits for the voices, and both show up at the latency
        let mut s = solo(VoiceSettings { delay_ms: 0.0, ..Default::default() });
        s.align = true;
        s.direct_on = true;
        s.range = Range::Hz20;
        let mut d = Doubler::new(SR);
        d.set(&s);
        d.snap();
        assert_eq!(d.latency(), 1152);
        assert_eq!(Doubler::latency_for(Range::Hz80, true, SR), 336);
        assert_eq!(Doubler::latency_for(Range::Hz20, false, SR), 0);
        let mut m = DoublerMeters::default();
        let y: Vec<_> = (0..3000).map(|n| d.process([(n == 10) as u8 as f32; 2], 1, true, &mut m)).collect();
        let first = y.iter().position(|v| v[0].abs() > 0.1).unwrap();
        assert_eq!(first, 10 + 1152);
    }

    #[test]
    fn detune_shifts_pitch_and_keeps_duration() {
        for (cents, octave) in [(100.0, false), (-100.0, false), (0.0, true), (-50.0, true)] {
            let s = solo(VoiceSettings { detune: cents, octave, ..Default::default() });
            let y = mono(&run(&s, sine(440.0), 96_000));
            let expected = 440.0 * (cents / 1200.0).exp2() * if octave { 0.5 } else { 1.0 };
            let f = frequency(&y[4800..]);
            assert!((f / expected - 1.0).abs() < 0.004, "{cents} {octave}: {f} vs {expected}");
            // No drop-outs: the level holds through splices
            let rms: Vec<f32> = y[4800..].chunks(960).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
            let (lo, hi) = rms.iter().fold((f32::MAX, 0.0f32), |(a, b), &r| (a.min(r), b.max(r)));
            assert!(lo > 0.5 * hi, "{cents} {octave}: rms {lo}..{hi}");
        }
    }

    #[test]
    fn small_detunes_stay_clean_on_a_pitched_note() {
        let s = solo(VoiceSettings { detune: 8.0, ..Default::default() });
        let y = mono(&run(&s, sine(220.0), 240_000));
        let rms: Vec<f32> = y[4800..].chunks(480).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
        let (lo, hi) = rms.iter().fold((f32::MAX, 0.0f32), |(a, b), &r| (a.min(r), b.max(r)));
        // Splices land in phase, so the level barely dips
        assert!(lo > 0.85 * hi, "rms {lo}..{hi}");
    }

    #[test]
    fn modulation_swings_around_the_detune() {
        let s = solo(VoiceSettings { detune: 10.0, depth: 10.0, rate_hz: 2.0, ..Default::default() });
        let mut d = Doubler::new(SR);
        d.set(&s);
        d.snap();
        let mut m = DoublerMeters::default();
        let mut seen = (f32::MAX, f32::MIN);
        for n in 0..48_000 {
            d.process([sine(440.0)(n); 2], 1, true, &mut m);
            if n == 1 {
                // Positive depth starts upward
                assert!(m.cents[0] > 10.0);
            }
            seen = (seen.0.min(m.cents[0]), seen.1.max(m.cents[0]));
        }
        assert!((seen.0 - 0.0).abs() < 0.1 && (seen.1 - 20.0).abs() < 0.1, "{seen:?}");
        d.reset_modulation();
        d.process([0.0; 2], 1, true, &mut m);
        assert!((m.cents[0] - 10.0).abs() < 0.01);
    }

    #[test]
    fn full_feedback_stays_bounded() {
        let s = solo(VoiceSettings { feedback: 1.0, detune: 30.0, delay_ms: 15.0, ..Default::default() });
        let y = run(&s, |n| if n < 4800 { sine(300.0)(n) } else { 0.0 }, 480_000);
        let peak = y.iter().fold(0.0f32, |a, v| a.max(v[0].abs()));
        assert!(peak.is_finite() && peak < 4.0, "{peak}");
        // The high-pass trims what goes round
        let mut s = solo(VoiceSettings { feedback: 0.5, delay_ms: 15.0, ..Default::default() });
        s.feedback_hp = 2000.0;
        let y = mono(&run(&s, sine(100.0), 48_000));
        let s0 = solo(VoiceSettings { feedback: 0.0, delay_ms: 15.0, ..Default::default() });
        let y0 = mono(&run(&s0, sine(100.0), 48_000));
        let rms = |x: &[f32]| (x[24_000..].iter().map(|v| v * v).sum::<f32>() / 24_000.0).sqrt();
        assert!((rms(&y) / rms(&y0) - 1.0).abs() < 0.05);
    }

    #[test]
    fn shelves_shape_only_the_voices() {
        let low = ShelfSettings { on: true, gain_db: 12.0, freq: 200.0 };
        let high = ShelfSettings { on: true, gain_db: -88.0, freq: 2000.0 };
        assert!((eq_response_db(&low, &high, 20.0, SR) - 12.0).abs() < 0.5);
        assert!(eq_response_db(&low, &high, 15_000.0, SR) < -60.0);
        let off = ShelfSettings { on: false, ..high };
        assert!(eq_response_db(&off, &off, 1000.0, SR).abs() < 1e-3);
        // The direct signal isn't touched
        let mut s = DoublerSettings::default();
        s.voices.iter_mut().for_each(|v| v.on = false);
        s.high = high;
        let y = run(&s, sine(6000.0), 9600);
        let peak = y[4800..].iter().fold(0.0f32, |a, v| a.max(v[0].abs()));
        assert!((peak - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "{peak}");
    }

    #[test]
    fn pan_and_balance_laws() {
        let c = pan_gains(0.0);
        assert!((c[0] - c[1]).abs() < 1e-6 && (c[0] * c[0] + c[1] * c[1] - 1.0).abs() < 1e-5);
        let l = pan_gains(-45.0);
        assert!((l[0] - 1.0).abs() < 1e-6 && l[1].abs() < 1e-6);
        assert!(balance_gains(0.0).iter().all(|g| (g - 1.0).abs() < 1e-6));
        let b = balance_gains(45.0);
        assert!(b[0].abs() < 1e-6 && (b[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn stereo_routing_picks_the_input() {
        let mut s = solo(VoiceSettings { routing: Routing::Right, pan: -45.0, ..Default::default() });
        s.voices[0].routing = Routing::Right;
        let mut d = Doubler::new(SR);
        d.set(&s);
        d.snap();
        let mut m = DoublerMeters::default();
        let mut out = 0.0f32;
        for n in 0..4800 {
            let y = d.process([0.0, sine(500.0)(n)], 2, true, &mut m);
            out = out.max(y[0].abs());
        }
        assert!(out > 0.4, "{out}");
    }

    #[test]
    #[ignore]
    fn cpu_report() {
        let mut s = DoublerSettings::default();
        for (i, v) in s.voices.iter_mut().enumerate() {
            *v = VoiceSettings { detune: 7.0 * (i as f32 - 2.5), depth: 5.0, rate_hz: 0.7, feedback: 0.2, octave: i == 5, ..Default::default() };
        }
        s.low.gain_db = 3.0;
        s.high.gain_db = -3.0;
        let mut d = Doubler::new(SR);
        d.set(&s);
        let mut m = DoublerMeters::default();
        let n = 48_000 * 10;
        let t = std::time::Instant::now();
        let mut acc = 0.0;
        for i in 0..n {
            let x = [sine(220.0)(i), sine(330.0)(i)];
            acc += d.process(x, 2, true, &mut m)[0];
        }
        let secs = t.elapsed().as_secs_f64();
        println!("6 voices: {:.2}% of a core ({acc})", secs / 10.0 * 100.0);
    }
}
