//! PowerDown's engine: tape stops, dives and rhythmic repitching.
//!
//! Everything is a read head moving through a buffer of the input at a variable speed (1 =
//! normal, 0 = stopped, negative = backwards). The modes decide where the head restarts:
//!
//! - Classic: the head simply slows, so pitch and time fall together; when the speed comes back
//!   to 100 % it jumps (crossfaded) back to the live signal.
//! - Modern: the input is cut into segments (a note grid or transients) and each segment
//!   starts at its own place on the timeline, so the pitch drops but the timing holds.
//! - Loop: a slice of the input is captured when Pitch leaves 100 % and repeats, synced (each
//!   repeat starts in time) or free (each repeat plays through, so the timing drifts).
//! - Backspin: the head runs backwards, like a record pulled back.
//!
//! Heads are absolute positions in the input (sample index, fractional). Output is delayed by
//! the latency (0, 2 or 12 ms), which lets Modern and Loop crossfade before a cut point.
//!
//! It only works while the host plays; when stopped, the (latency-delayed) input passes.

use crate::sculpt::patch::TriggerSetup;
use crate::sculpt::trigger::TransientDetector;
use crate::sculpt::util::{coef, hermite, tanh, OnePole, Ring, Rng, Svf};

/// A length: name, value, and whether the value counts bars (else quarter notes).
pub type Len = (&'static str, f64, bool);

/// Stop, Start and Backspin lengths, shortest first.
pub const LENGTHS: [Len; 18] = [
    ("Instant", 0.0, false),
    ("1/32", 0.125, false),
    ("1/16 T", 1.0 / 6.0, false),
    ("1/16", 0.25, false),
    ("1/8 T", 1.0 / 3.0, false),
    ("1/16 D", 0.375, false),
    ("1/8", 0.5, false),
    ("1/4 T", 2.0 / 3.0, false),
    ("1/8 D", 0.75, false),
    ("1/4", 1.0, false),
    ("1/2 T", 4.0 / 3.0, false),
    ("1/4 D", 1.5, false),
    ("1/2", 2.0, false),
    ("1/2 D", 3.0, false),
    ("1 Bar", 1.0, true),
    ("2 Bars", 2.0, true),
    ("4 Bars", 4.0, true),
    ("8 Bars", 8.0, true),
];
pub const LEN_INSTANT: usize = 0;
pub const LEN_QUARTER: usize = 9;

/// Modern mode's segment lengths; the last is Auto (cut at transients).
pub const SEGMENTS: [Len; 7] = [
    ("1/32", 0.125, false),
    ("1/16", 0.25, false),
    ("1/8", 0.5, false),
    ("1/4", 1.0, false),
    ("1/2", 2.0, false),
    ("1 Bar", 1.0, true),
    ("Auto", 0.0, false),
];
pub const SEG_AUTO: usize = 6;

/// Loop mode's slice lengths.
pub const LOOPS: [Len; 8] = [
    ("1/32", 0.125, false),
    ("1/16 T", 1.0 / 6.0, false),
    ("1/16", 0.25, false),
    ("1/8 T", 1.0 / 3.0, false),
    ("1/8", 0.5, false),
    ("1/4", 1.0, false),
    ("1/2", 2.0, false),
    ("1 Bar", 1.0, true),
];

/// The longest stretch of input kept (seconds).
pub const MAX_SECONDS: f32 = 40.0;

/// Below this the Loop mode's Pitch runs at full speed (0.99 to 1 is the stutter zone).
pub const STUTTER: f32 = 0.99;

const AUTO_MIN_S: f64 = 0.03;
const AUTO_MAX_S: f64 = 0.75;
const CUT_XF_S: f64 = 0.002;
const JUMP_XF_S: f64 = 0.01;

/// The length in quarter notes.
pub fn beats(len: Len, beats_per_bar: f64) -> f64 {
    if len.2 {
        len.1 * beats_per_bar
    } else {
        len.1
    }
}

/// The exponent Shape (-1..1) puts on the Pitch control: below 1 the speed holds up and drops
/// late (sharper stops), above 1 it falls early (gradual).
pub fn shape_exponent(shape: f32) -> f32 {
    2f32.powf(shape.clamp(-1.0, 1.0) * 2.0)
}

/// The playback speed (0..1) for a Pitch position (0..1).
pub fn speed_of(pitch: f32, shape: f32) -> f32 {
    let p = pitch.clamp(0.0, 1.0);
    if p >= 1.0 {
        1.0
    } else {
        p.powf(shape_exponent(shape))
    }
}

/// The Pitch position giving a speed (the inverse of [`speed_of`]).
pub fn pitch_of(speed: f32, shape: f32) -> f32 {
    speed.clamp(0.0, 1.0).powf(1.0 / shape_exponent(shape))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// -1..1
    pub shape: f32,
    /// 0 = Classic, 1 = Modern, 2 = Loop.
    pub mode: u8,
    pub segment: usize,
    pub loop_index: usize,
    pub free: bool,
    pub spin: bool,
    pub spin_len: usize,
    /// Backwards speed at full spin (1..4).
    pub spin_speed: f32,
    /// 0..1
    pub mix: f32,
    pub low_cut: f32,
    pub tape: f32,
    /// Always use the largest latency (12 ms).
    pub reserve: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { shape: 0.0, mode: 0, segment: 1, loop_index: 4, free: false, spin: false, spin_len: 6, spin_speed: 2.0, mix: 1.0, low_cut: 0.0, tape: 0.0, reserve: false }
    }
}

impl Settings {
    /// The latency in seconds.
    pub fn latency_s(&self) -> f32 {
        if self.reserve {
            0.012
        } else {
            match self.mode {
                0 => 0.0,
                1 if self.segment == SEG_AUTO => 0.012,
                _ => 0.002,
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Transport {
    pub playing: bool,
    /// Song position (quarter notes) of this sample, while playing.
    pub beats: f64,
    pub bpm: f64,
    pub beats_per_bar: f64,
}

/// A head waiting to take over at a cut (Modern): its position, the samples to wait, the crossfade.
#[derive(Debug, Clone, Copy)]
struct Pending {
    pos: f64,
    wait: u32,
    xf: u32,
}

pub struct Engine {
    sr: f32,
    ring: Ring,
    n: u64,
    lat: usize,
    cur: f64,
    old: f64,
    xf_left: u32,
    xf_len: u32,
    pending: Option<Pending>,
    playing: bool,
    prev_beats: f64,
    since_cut: f64,
    det: TransientDetector,
    trig: TriggerSetup,
    loop_on: bool,
    loop_start: f64,
    loop_since: f64,
    spin_on: bool,
    spin_t: f64,
    engaged: f32,
    gain: f32,
    limit_gain: f32,
    wow: f32,
    wow_target: f32,
    rng: Rng,
    lp: [OnePole; 2],
    hp: [Svf; 2],
    lp_hz: f32,
    hp_hz: f32,
    tick: u32,
    // Display
    /// The speed this sample (negative while spinning back).
    pub speed: f32,
    /// Position in the bar (0..1).
    pub bar_phase: f32,
    pub is_playing: bool,
    pub loop_active: bool,
    /// The looped slice: start in the bar (0..1) and length (bars).
    pub loop_section: (f32, f32),
    /// A cut or slice restart happened this sample.
    pub marker: bool,
    /// The buffer ran out (Pitch held low too long): the output is silenced.
    pub limit: bool,
    /// How much of the effect is heard (0 when the Pitch is at 100 % and nothing is held).
    pub engaged_amount: f32,
}

impl Engine {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            ring: Ring::new((MAX_SECONDS * sr) as usize + 16),
            n: 0,
            lat: 0,
            cur: 0.0,
            old: 0.0,
            xf_left: 0,
            xf_len: 1,
            pending: None,
            playing: false,
            prev_beats: 0.0,
            since_cut: 0.0,
            det: TransientDetector::new(sr),
            trig: TriggerSetup { algorithm: 1, threshold_db: -45.0, detail: 0.5, ..TriggerSetup::default() },
            loop_on: false,
            loop_start: 0.0,
            loop_since: 0.0,
            spin_on: false,
            spin_t: 0.0,
            engaged: 0.0,
            gain: 1.0,
            limit_gain: 1.0,
            wow: 0.0,
            wow_target: 0.0,
            rng: Rng::new(0x7a3d),
            lp: [OnePole::default(); 2],
            hp: [Svf::default(); 2],
            lp_hz: 0.0,
            hp_hz: 0.0,
            tick: 0,
            speed: 1.0,
            bar_phase: 0.0,
            is_playing: false,
            loop_active: false,
            loop_section: (0.0, 0.0),
            marker: false,
            limit: false,
            engaged_amount: 0.0,
        }
    }

    /// The latency in samples for these settings.
    pub fn latency_samples(&self, s: &Settings) -> usize {
        (s.latency_s() * self.sr).round() as usize
    }

    pub fn reset(&mut self) {
        self.ring.reset();
        self.det.reset();
        self.idle();
        for f in &mut self.lp {
            f.z = 0.0;
        }
        for f in &mut self.hp {
            f.reset();
        }
    }

    fn idle(&mut self) {
        self.playing = false;
        self.pending = None;
        self.xf_left = 0;
        self.loop_on = false;
        self.spin_on = false;
        self.engaged = 0.0;
        self.limit = false;
        self.limit_gain = 1.0;
    }

    #[inline]
    fn read(&self, pos: f64) -> [f32; 2] {
        let d = ((self.n - 1) as f64 - pos).max(0.0);
        let i = d.floor();
        let f = (d - i) as f32;
        let i = i as usize;
        let mut out = [0.0; 2];
        for (c, o) in out.iter_mut().enumerate() {
            *o = if i < 1 {
                let a = self.ring.tap(c, i);
                a + (self.ring.tap(c, i + 1) - a) * f
            } else {
                hermite(self.ring.tap(c, i - 1), self.ring.tap(c, i), self.ring.tap(c, i + 1), self.ring.tap(c, i + 2), f)
            };
        }
        out
    }

    /// Moves the head to `to`, crossfading from where it is.
    fn jump(&mut self, to: f64, seconds: f64) {
        if self.xf_left == 0 || self.xf_left < self.xf_len / 2 {
            self.old = self.cur;
        }
        self.cur = to;
        self.xf_len = ((seconds * self.sr as f64) as u32).max(1);
        self.xf_left = self.xf_len;
        self.pending = None;
    }

    /// One sample. `pitch` is the Pitch control (0..1), already smoothed.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], pitch: f32, s: &Settings, t: &Transport) -> [f32; 2] {
        let sr = self.sr as f64;
        let lat = self.latency_samples(s);
        self.ring.push(x);
        self.n += 1;
        let newest = (self.n - 1) as f64;
        let live = newest - lat as f64;
        if lat != self.lat {
            // The latency changed: the heads restart from the live signal
            self.lat = lat;
            self.cur = live;
            self.xf_left = 0;
            self.pending = None;
        }
        let dry = self.read(live);
        self.marker = false;
        self.is_playing = t.playing;
        let auto = s.mode == 1 && s.segment == SEG_AUTO;
        let hit = auto && self.det.process(0.5 * (x[0] + x[1]), &self.trig);

        if !t.playing {
            if self.playing {
                self.idle();
            }
            self.cur = live;
            self.speed = 1.0;
            self.loop_active = false;
            self.engaged_amount = 0.0;
            return dry;
        }
        let bpb = if t.beats_per_bar > 0.0 { t.beats_per_bar } else { 4.0 };
        let spb = 60.0 / t.bpm.max(1.0) * sr;
        if !self.playing {
            self.playing = true;
            self.cur = live;
            self.xf_left = 0;
            self.prev_beats = t.beats;
            self.since_cut = 0.0;
        }
        self.bar_phase = (t.beats / bpb).rem_euclid(1.0) as f32;

        // The speed
        if s.spin && !self.spin_on {
            self.spin_on = true;
            self.spin_t = 0.0;
            self.loop_on = false;
            self.pending = None;
        } else if !s.spin && self.spin_on {
            self.spin_on = false;
            self.jump(live, JUMP_XF_S);
        }
        let mut speed = if self.spin_on {
            let len = beats(LENGTHS[s.spin_len.min(LENGTHS.len() - 1)], bpb) * spb;
            let f = if len < 1.0 { 1.0 } else { (self.spin_t / len).min(1.0) as f32 };
            self.spin_t += 1.0;
            let curve = 1.0 - (1.0 - f).powf(shape_exponent(s.shape));
            1.0 - (1.0 + s.spin_speed) * curve
        } else {
            let p = if s.mode == 2 { (pitch / STUTTER).min(1.0) } else { pitch };
            speed_of(p, s.shape)
        };
        let full = speed >= 0.99999;
        let displaced = (live - self.cur).abs() > 0.5;

        // Where the head goes
        if !self.spin_on {
            match s.mode {
                0 => {
                    self.loop_on = false;
                    self.pending = None;
                    if full && self.xf_left == 0 {
                        if displaced {
                            self.jump(live, JUMP_XF_S);
                        } else {
                            self.cur = live;
                        }
                    }
                }
                1 => {
                    self.loop_on = false;
                    self.since_cut += 1.0;
                    let cut = if auto {
                        (hit && self.since_cut > AUTO_MIN_S * sr) || self.since_cut > AUTO_MAX_S * sr
                    } else {
                        let g = beats(SEGMENTS[s.segment.min(SEGMENTS.len() - 1)], bpb);
                        (t.beats / g).floor() != (self.prev_beats / g).floor()
                    };
                    if full && self.pending.is_none() && self.xf_left == 0 {
                        if displaced {
                            self.jump(live, JUMP_XF_S);
                        } else {
                            self.cur = live;
                        }
                    } else if cut {
                        self.marker = true;
                        self.since_cut = 0.0;
                        let lag = if auto { self.det.lag().min(lat) } else { 0 };
                        let k = (lat - lag) as f64;
                        let at = newest - lag as f64;
                        let xf = ((CUT_XF_S * sr).min(k).max(1.0)) as u32;
                        let pos = at - k * speed as f64;
                        self.pending = Some(Pending { pos, wait: (k as u32).saturating_sub(xf), xf });
                    }
                }
                _ => {
                    let active = pitch < 0.99995;
                    let len = beats(LOOPS[s.loop_index.min(LOOPS.len() - 1)], bpb) * spb;
                    if active && !self.loop_on {
                        self.loop_on = true;
                        self.loop_start = live;
                        self.loop_since = 0.0;
                        if displaced || self.xf_left > 0 {
                            self.jump(live, CUT_XF_S);
                        } else {
                            self.cur = live;
                        }
                        self.marker = true;
                        let start_beats = t.beats - lat as f64 / spb;
                        self.loop_section = (((start_beats / bpb).rem_euclid(1.0)) as f32, (len / spb / bpb) as f32);
                    } else if !active && self.loop_on {
                        self.loop_on = false;
                        self.jump(live, CUT_XF_S * 2.0);
                    } else if !active && displaced && self.xf_left == 0 {
                        self.jump(live, JUMP_XF_S);
                    } else if !active && self.xf_left == 0 {
                        self.cur = live;
                    }
                    if self.loop_on {
                        self.loop_since += 1.0;
                        if !s.free {
                            if self.loop_since >= len {
                                self.loop_since -= len;
                                let start = self.loop_start;
                                self.jump(start, CUT_XF_S);
                                self.marker = true;
                            }
                        } else if self.cur + speed as f64 >= self.loop_start + len {
                            let to = self.loop_start + (self.cur + speed as f64 - self.loop_start - len);
                            self.jump(to - speed as f64, CUT_XF_S);
                            self.marker = true;
                        }
                    }
                }
            }
        }
        self.prev_beats = t.beats;
        self.loop_active = self.loop_on;

        let engaged = self.spin_on || self.loop_on || !full || self.xf_left > 0 || self.pending.is_some() || (live - self.cur).abs() > 0.5;
        self.engaged += ((engaged as u8 as f32) - self.engaged) * coef(0.004, self.sr);
        self.engaged_amount = self.engaged;

        // Tape wow, only while slowed
        if s.tape > 0.0 && engaged {
            if self.rng.unit() < 1.5 / self.sr {
                self.wow_target = self.rng.bipolar();
            }
            self.wow += (self.wow_target - self.wow) * coef(0.2, self.sr);
            if !full {
                speed *= 1.0 + s.tape * 0.006 * self.wow;
            }
        }
        self.speed = speed;

        // Advance the heads (never past the live signal)
        let sp = speed as f64;
        self.cur = (self.cur + sp).min(live);
        if self.xf_left > 0 {
            self.old = (self.old + sp).min(live);
        }
        if let Some(mut p) = self.pending {
            p.pos = (p.pos + sp).min(live);
            if p.wait == 0 {
                self.old = self.cur;
                self.cur = p.pos;
                self.xf_len = p.xf.max(1);
                self.xf_left = self.xf_len;
                self.pending = None;
            } else {
                p.wait -= 1;
                self.pending = Some(p);
            }
        }

        // The buffer limit
        let cap = self.ring.capacity() as f64 - sr * 0.5;
        if newest - self.cur > cap {
            self.cur = newest - cap;
            self.limit = true;
        } else if newest - self.cur < cap * 0.9 {
            self.limit = false;
        }
        if self.xf_left > 0 && newest - self.old > cap {
            self.old = newest - cap;
        }
        let lg = if self.limit { 0.0 } else { 1.0 };
        self.limit_gain += (lg - self.limit_gain) * coef(0.05, self.sr);

        // Read
        let mut wet = self.read(self.cur);
        if self.xf_left > 0 {
            let o = self.read(self.old);
            let w = 0.5 - 0.5 * (std::f32::consts::PI * (1.0 - self.xf_left as f32 / self.xf_len as f32)).cos();
            for c in 0..2 {
                wet[c] = o[c] + (wet[c] - o[c]) * w;
            }
            self.xf_left -= 1;
        }
        // Fades to silence as the speed reaches zero (no frozen DC)
        let g = (speed.abs() / 0.04).min(1.0);
        self.gain += (g - self.gain) * coef(0.002, self.sr);
        let g = self.gain * self.limit_gain;

        // Low cut that rises as the speed falls, and the tape color
        self.tick = self.tick.wrapping_add(1);
        let a = speed.abs().min(1.0);
        if self.tick & 15 == 0 {
            if s.low_cut > 0.0 {
                let hz = 20.0 * 2f32.powf(s.low_cut * 6.0 * (1.0 - a));
                if (hz / self.hp_hz.max(1.0) - 1.0).abs() > 0.01 {
                    self.hp_hz = hz;
                    for f in &mut self.hp {
                        f.set(hz, 0.707, self.sr);
                    }
                }
            }
            if s.tape > 0.0 {
                let hz = (20000.0 * a.max(0.01).powf(1.3 * s.tape)).clamp(200.0, self.sr * 0.45);
                if (hz / self.lp_hz.max(1.0) - 1.0).abs() > 0.01 {
                    self.lp_hz = hz;
                    for f in &mut self.lp {
                        f.set(hz, self.sr);
                    }
                }
            }
        }
        for c in 0..2 {
            let mut y = wet[c] * g;
            if s.low_cut > 0.0 {
                y = self.hp[c].highpass(y);
            }
            if s.tape > 0.0 {
                let drive = 1.0 + 0.8 * s.tape;
                y = tanh(self.lp[c].lp(y) * drive) / drive;
            }
            wet[c] = y;
        }

        let m = s.mix.clamp(0.0, 1.0) * self.engaged;
        [dry[0] + (wet[0] - dry[0]) * m, dry[1] + (wet[1] - dry[1]) * m]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48000.0;

    fn tr(i: usize) -> Transport {
        Transport { playing: true, beats: i as f64 / SR as f64 * 2.0, bpm: 120.0, beats_per_bar: 4.0 }
    }

    fn run(s: &Settings, seconds: f32, pitch: impl Fn(usize) -> f32, x: impl Fn(usize) -> f32) -> (Vec<f32>, Engine) {
        let mut e = Engine::new(SR);
        let mut out = Vec::new();
        for i in 0..(seconds * SR) as usize {
            let v = x(i);
            out.push(e.process([v, v], pitch(i), s, &tr(i))[0]);
        }
        (out, e)
    }

    fn crossings(y: &[f32]) -> usize {
        y.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count()
    }

    fn noise(i: usize) -> f32 {
        let mut r = (i as u32).wrapping_mul(2654435761) ^ 0x9e37;
        r ^= r >> 15;
        r = r.wrapping_mul(0x2c1b3c6d);
        r ^= r >> 12;
        (r as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    #[test]
    fn full_pitch_is_the_delayed_input() {
        for mode in 0..3u8 {
            for segment in [1, SEG_AUTO] {
                let s = Settings { mode, segment, ..Settings::default() };
                let (y, e) = run(&s, 0.5, |_| 1.0, noise);
                let lat = e.latency_samples(&s);
                for i in 1000..2000 {
                    assert!((y[i] - noise(i - lat)).abs() < 1e-6, "mode {mode}: {i}");
                }
            }
        }
    }

    #[test]
    fn classic_half_speed_halves_the_pitch() {
        let s = Settings::default();
        let (y, _) = run(&s, 2.0, |_| 0.5, |i| (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin());
        let n = crossings(&y[(1.0 * SR) as usize..(2.0 * SR) as usize]);
        assert!((n as i32 - 500).abs() <= 3, "{n}");
    }

    #[test]
    fn modern_drops_the_pitch_but_keeps_time() {
        let s = Settings { mode: 1, segment: 2, ..Settings::default() };
        let (y, e) = run(&s, 3.0, |_| 0.5, |i| (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin());
        let n = crossings(&y[(1.0 * SR) as usize..(2.0 * SR) as usize]);
        assert!((n as i32 - 500).abs() <= 12, "{n}");
        // The head stays within one segment of the live signal
        assert!(e.cur > (e.n as f64) - 0.26 * SR as f64, "{}", e.n as f64 - e.cur);
    }

    #[test]
    fn loop_stutter_repeats_the_slice() {
        // Pitch at 0.99: slices of an eighth (0.25 s) repeat at full speed
        let s = Settings { mode: 2, loop_index: 4, ..Settings::default() };
        let start = 24000;
        let (y, _) = run(&s, 2.0, |i| if i >= start { 0.99 } else { 1.0 }, noise);
        let len = 12000;
        for k in [1000usize, 5000, 9000] {
            let a = y[start + len + k];
            let b = y[start + 3 * len + k];
            assert!((a - b).abs() < 1e-4, "{k}: {a} vs {b}");
        }
    }

    #[test]
    fn free_loop_drifts_with_the_pitch() {
        let s = Settings { mode: 2, loop_index: 4, free: true, ..Settings::default() };
        let start = 24000;
        let (_, e) = run(&s, 2.0, |i| if i >= start { 0.5 } else { 1.0 }, noise);
        assert!(e.loop_active);
    }

    #[test]
    fn backspin_runs_backwards() {
        let s = Settings { spin: true, spin_len: LEN_INSTANT, spin_speed: 2.0, ..Settings::default() };
        let mut e = Engine::new(SR);
        for i in 0..24000 {
            e.process([0.0; 2], 1.0, &Settings::default(), &tr(i));
        }
        let p0 = e.cur;
        for i in 24000..25000 {
            e.process([0.0; 2], 1.0, &s, &tr(i));
        }
        assert!((e.speed + 2.0).abs() < 1e-6);
        assert!(e.cur < p0 - 1900.0, "{}", p0 - e.cur);
    }

    #[test]
    fn stopped_transport_passes_the_input() {
        let mut e = Engine::new(SR);
        let s = Settings::default();
        let t = Transport { playing: false, bpm: 120.0, beats_per_bar: 4.0, ..Transport::default() };
        let y = e.process([0.3, -0.2], 0.0, &s, &t);
        assert_eq!(y, [0.3, -0.2]);
    }

    #[test]
    fn holding_low_pitch_hits_the_buffer_limit() {
        let sr = 4000.0;
        let mut e = Engine::new(sr);
        let s = Settings::default();
        let mut last = 1.0;
        for i in 0..(sr as usize * 90) {
            let t = Transport { playing: true, beats: i as f64 / sr as f64 * 2.0, bpm: 120.0, beats_per_bar: 4.0 };
            last = e.process([noise(i); 2], 0.1, &s, &t)[0];
        }
        assert!(e.limit);
        assert!(last.abs() < 1e-3);
        // Back to 100 %: the limit clears
        for i in 0..4000 {
            let t = Transport { playing: true, beats: 100.0 + i as f64 / sr as f64 * 2.0, bpm: 120.0, beats_per_bar: 4.0 };
            e.process([0.0; 2], 1.0, &s, &t);
        }
        assert!(!e.limit);
    }

    /// `cargo test -p audiocrew_dsp --release stop::tests::print_cpu -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_cpu() {
        for (name, s, pitch) in [
            ("classic", Settings { tape: 0.5, low_cut: 0.5, ..Settings::default() }, 0.5),
            ("modern auto", Settings { mode: 1, segment: SEG_AUTO, tape: 0.5, low_cut: 0.5, ..Settings::default() }, 0.5),
            ("loop", Settings { mode: 2, tape: 0.5, low_cut: 0.5, ..Settings::default() }, 0.5),
        ] {
            let secs = 10.0;
            let t0 = std::time::Instant::now();
            let (y, _) = run(&s, secs, |_| pitch, noise);
            let el = t0.elapsed().as_secs_f64();
            std::hint::black_box(y);
            println!("{name}: {:.2} % of one core", el / secs as f64 * 100.0);
        }
    }

    #[test]
    fn shape_mapping_inverts() {
        for shape in [-1.0, -0.3, 0.0, 0.5, 1.0] {
            for p in [0.1, 0.5, 0.9] {
                assert!((pitch_of(speed_of(p, shape), shape) - p).abs() < 1e-4);
            }
        }
        assert!(speed_of(0.5, -1.0) > 0.5 && speed_of(0.5, 1.0) < 0.5);
    }
}
