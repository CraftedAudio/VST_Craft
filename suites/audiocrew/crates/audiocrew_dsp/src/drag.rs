//! DragTime's engine: tape-style slowdown in host-synced loops.
//!
//! Each loop (synced to the song position) plays back the start of its own input at a fraction
//! of the speed: at 2x, the first half of the loop stretched over the whole loop, an octave
//! lower. The read point trails the write point by `p * (1 - 1/ratio)` samples, `p` samples into
//! the loop, so nothing needs look-ahead.
//!
//! - Smooth, clockwise (Sustain, then Swell): at each loop start the previous loop's read
//!   point keeps going and crossfades into the new one.
//! - Smooth, anticlockwise (Perc, then FX): just before each loop start the dry signal fades
//!   in, so the new loop (which starts on the live input) keeps its transient.
//! - Band Split: only a frequency range is slowed; the rest passes (phase-aligned).
//! - Power with Fade In and Fade Out, quantized to the beat or bar on request.
//! - Tape: wow, and a low-pass that darkens as the slowdown grows.
//!
//! It only works while the host plays; when stopped, the input passes untouched.

use crate::sculpt::bands::Splitter;
use crate::sculpt::util::{coef, tanh, OnePole, Ring, Rng};

pub const LOOPS: [(&str, f64); 9] = [
    ("1/16", 1.0 / 16.0),
    ("1/8 T", 1.0 / 12.0),
    ("1/8", 1.0 / 8.0),
    ("1/4", 1.0 / 4.0),
    ("1/2", 1.0 / 2.0),
    ("1 Bar", 1.0),
    ("2 Bars", 2.0),
    ("4 Bars", 4.0),
    ("8 Bars", 8.0),
];
pub const LOOP_1_BAR: usize = 5;

pub const MODES: [(&str, f64); 5] = [("1.5x", 1.5), ("2x", 2.0), ("3x", 3.0), ("4x", 4.0), ("8x", 8.0)];

/// Fade lengths: Instant, Fast (5 ms), then bars.
pub const FADES: [(&str, f64); 11] = [
    ("Instant", 0.0),
    ("Fast", -1.0),
    ("1/16", 1.0 / 16.0),
    ("1/8", 1.0 / 8.0),
    ("1/4", 1.0 / 4.0),
    ("1/2", 1.0 / 2.0),
    ("1 Bar", 1.0),
    ("2 Bars", 2.0),
    ("4 Bars", 4.0),
    ("8 Bars", 8.0),
    ("16 Bars", 16.0),
];
pub const FADE_FAST: usize = 1;
const FAST_S: f64 = 0.005;

/// The longest stretch of input kept (seconds): 8 bars at 40 BPM.
pub const MAX_SECONDS: f32 = 48.0;

/// Smooth control (-100..100) to milliseconds: 100 = 1 s, the default 4.4 ms at about 11.4.
pub fn smooth_ms(v: f32) -> f32 {
    1000.0 * (v.abs() / 100.0).powf(2.5)
}

/// The Smooth control's label.
pub fn smooth_label(v: f32) -> &'static str {
    let ms = smooth_ms(v);
    if ms < 0.05 {
        "Off"
    } else if v > 0.0 {
        if ms <= 25.0 { "Sust." } else { "Swell" }
    } else if ms <= 25.0 {
        "Perc."
    } else {
        "FX"
    }
}

/// The Smooth value for a time in ms (positive side).
pub fn smooth_value(ms: f32) -> f32 {
    100.0 * (ms / 1000.0).powf(0.4)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub power: bool,
    pub loop_index: usize,
    pub mode_index: usize,
    /// -100..100 (see [`smooth_ms`]).
    pub smooth: f32,
    /// Band Split edges (Hz); at 20 Hz and 20 kHz the band is the whole range.
    pub lo_hz: f32,
    pub hi_hz: f32,
    pub solo: bool,
    pub fade_in: usize,
    pub fade_out: usize,
    /// 0..1
    pub mix: f32,
    /// 0 = Off, 1 = Beat, 2 = Bar.
    pub quantize: u8,
    /// 0..1
    pub tape: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            power: true,
            loop_index: LOOP_1_BAR,
            mode_index: 1,
            smooth: smooth_value(4.4),
            lo_hz: 20.0,
            hi_hz: 20000.0,
            solo: false,
            fade_in: FADE_FAST,
            fade_out: FADE_FAST,
            mix: 1.0,
            quantize: 0,
            tape: 0.0,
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

pub struct Engine {
    sr: f32,
    ring: Ring,
    split: Splitter,
    /// Samples written since the transport started.
    n: u64,
    cycle: i64,
    /// The previous loop's read point (delay) and how fast it grows, while crossfading.
    old_delay: f64,
    old_rate: f64,
    since_start: f64,
    playing: bool,
    /// The read point lies in audio recorded since playback started (crossfaded).
    valid: f32,
    /// Fade position: 0 = dry, 1 = full effect.
    pub amount: f32,
    /// Power as it is applied (after quantizing).
    pub power: bool,
    prev_beats: f64,
    wow: f32,
    wow_target: f32,
    rng: Rng,
    lp: [OnePole; 2],
    lp_hz: f32,
    // Display
    pub phase: f32,
    pub is_playing: bool,
}

impl Engine {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            ring: Ring::new((MAX_SECONDS * sr) as usize + 16),
            split: Splitter::default(),
            n: 0,
            cycle: i64::MIN,
            old_delay: 0.0,
            old_rate: 0.0,
            since_start: f64::MAX,
            playing: false,
            valid: 0.0,
            amount: 1.0,
            power: true,
            prev_beats: 0.0,
            wow: 0.0,
            wow_target: 0.0,
            rng: Rng::new(0x51ab),
            lp: [OnePole::default(); 2],
            lp_hz: 0.0,
            phase: 0.0,
            is_playing: false,
        }
    }

    /// Starts in the given power state with no fade (plugin start, preset loads).
    pub fn set_power_now(&mut self, on: bool) {
        self.power = on;
        self.amount = if on { 1.0 } else { 0.0 };
    }

    pub fn reset(&mut self) {
        self.split.reset();
        self.cycle = i64::MIN;
        self.since_start = f64::MAX;
        self.playing = false;
        self.valid = 0.0;
        for f in &mut self.lp {
            f.z = 0.0;
        }
    }

    /// The loop length in samples.
    pub fn loop_samples(s: &Settings, t: &Transport, sr: f32) -> f64 {
        let bpb = if t.beats_per_bar > 0.0 { t.beats_per_bar } else { 4.0 };
        LOOPS[s.loop_index.min(LOOPS.len() - 1)].1 * bpb * 60.0 / t.bpm.max(1.0) * sr as f64
    }

    fn fade_samples(i: usize, t: &Transport, sr: f32) -> f64 {
        let bpb = if t.beats_per_bar > 0.0 { t.beats_per_bar } else { 4.0 };
        match FADES[i.min(FADES.len() - 1)].1 {
            x if x < 0.0 => FAST_S * sr as f64,
            x => x * bpb * 60.0 / t.bpm.max(1.0) * sr as f64,
        }
    }

    /// Sets the band split (call per block).
    pub fn set_band(&mut self, s: &Settings) {
        let lo = if s.lo_hz > 21.0 { s.lo_hz } else { 0.0 };
        let hi = if s.hi_hz < 19900.0 { s.hi_hz } else { 0.0 };
        self.split.set([lo, hi], [24, 24], self.sr);
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], s: &Settings, t: &Transport) -> [f32; 2] {
        let sr = self.sr;
        // Power, quantized to the beat or bar while playing
        if s.power != self.power {
            let apply = match s.quantize {
                0 => true,
                _ if !t.playing => true,
                q => {
                    let grid = if q == 1 { 1.0 } else if t.beats_per_bar > 0.0 { t.beats_per_bar } else { 4.0 };
                    (t.beats / grid).floor() != (self.prev_beats / grid).floor()
                }
            };
            if apply {
                self.power = s.power;
            }
        }
        self.prev_beats = t.beats;
        let fade_len = Self::fade_samples(if self.power { s.fade_in } else { s.fade_out }, t, sr);
        if fade_len <= 0.0 {
            self.amount = if self.power { 1.0 } else { 0.0 };
        } else {
            let step = (1.0 / fade_len) as f32;
            self.amount = if self.power { (self.amount + step).min(1.0) } else { (self.amount - step).max(0.0) };
        }

        let bands = if self.split.is_split() { self.split.split(x) } else { [[0.0; 2], x, [0.0; 2]] };
        let mid = bands[1];
        self.ring.push(mid);
        self.is_playing = t.playing;
        if !t.playing {
            self.playing = false;
            self.n = 0;
            self.cycle = i64::MIN;
            self.valid = 0.0;
            self.phase = 0.0;
            return x;
        }
        if !self.playing {
            self.playing = true;
            self.n = 0;
            self.valid = 0.0;
        }
        self.n += 1;

        let ratio = MODES[s.mode_index.min(MODES.len() - 1)].1;
        let slow = 1.0 - 1.0 / ratio;
        let len = Self::loop_samples(s, t, sr).max(1.0);
        let bpb = if t.beats_per_bar > 0.0 { t.beats_per_bar } else { 4.0 };
        let loop_beats = LOOPS[s.loop_index.min(LOOPS.len() - 1)].1 * bpb;
        let cycle = (t.beats / loop_beats).floor() as i64;
        let p = ((t.beats - cycle as f64 * loop_beats) / loop_beats).clamp(0.0, 1.0) * len;
        self.phase = (p / len) as f32;
        let cap = self.ring.capacity() as f64 - 8.0;
        if cycle != self.cycle {
            if self.cycle != i64::MIN {
                // The old read point carries on, slowed, while the new loop fades in
                self.old_delay = (self.old_delay_now(len, slow)).min(cap);
                self.old_rate = slow;
                self.since_start = 0.0;
            } else {
                self.since_start = f64::MAX;
            }
            self.cycle = cycle;
        }

        // Tape wow: a slow random drift of the read point
        if s.tape > 0.0 {
            if self.rng.unit() < 1.2 / sr {
                self.wow_target = self.rng.bipolar();
            }
            self.wow += (self.wow_target - self.wow) * coef(0.25, sr);
        }
        let wow = s.tape * self.wow * 0.0025 * sr * ratio as f32 / 2.0;
        let delay = (p * slow + wow.max(0.0) as f64).min(cap);
        let read = |ring: &Ring, d: f64| -> [f32; 2] {
            let d = d as f32;
            if d < 1.0 {
                [ring.read_linear(0, d), ring.read_linear(1, d)]
            } else {
                [ring.read(0, d), ring.read(1, d)]
            }
        };
        let mut wet = read(&self.ring, delay);
        // Audio from before playback started isn't part of this take: play the input there
        let valid_target = if delay <= self.n as f64 { 1.0 } else { 0.0 };
        self.valid += (valid_target - self.valid) * coef(0.003, sr);
        if self.valid < 0.999 {
            for c in 0..2 {
                wet[c] = mid[c] + (wet[c] - mid[c]) * self.valid;
            }
        }

        // Smooth
        let ms = smooth_ms(s.smooth) as f64;
        let f = (ms * 0.001 * sr as f64).min(len * 0.5);
        if f >= 1.0 {
            if s.smooth > 0.0 {
                if self.since_start < f {
                    let w = (0.5 - 0.5 * (std::f64::consts::PI * self.since_start / f).cos()) as f32;
                    let od = (self.old_delay + self.since_start * self.old_rate).min(cap);
                    let old = read(&self.ring, od);
                    for c in 0..2 {
                        wet[c] = old[c] + (wet[c] - old[c]) * w;
                    }
                }
            } else {
                let remaining = len - p;
                if remaining < f {
                    let w = (0.5 - 0.5 * (std::f64::consts::PI * (1.0 - remaining / f)).cos()) as f32;
                    for c in 0..2 {
                        wet[c] += (mid[c] - wet[c]) * w;
                    }
                }
            }
        }
        if self.since_start < f64::MAX {
            self.since_start += 1.0;
        }

        // Tape color: darker the slower it plays
        if s.tape > 0.0 {
            let hz = (20000.0 * (ratio as f32).powf(-1.3 * s.tape)).min(sr * 0.45);
            if (hz - self.lp_hz).abs() > 1.0 {
                self.lp_hz = hz;
                for l in &mut self.lp {
                    l.set(hz, sr);
                }
            }
            let drive = 1.0 + 0.8 * s.tape;
            for c in 0..2 {
                let y = self.lp[c].lp(wet[c]);
                wet[c] = tanh(y * drive) / drive;
            }
        }

        // Mix and the power fade
        let dry_aligned = [bands[0][0] + mid[0] + bands[2][0], bands[0][1] + mid[1] + bands[2][1]];
        let processed = if s.solo { wet } else { [bands[0][0] + wet[0] + bands[2][0], bands[0][1] + wet[1] + bands[2][1]] };
        let dry = if self.split.is_split() || s.solo { dry_aligned } else { x };
        let g = s.mix.clamp(0.0, 1.0) * self.amount;
        if s.solo && self.amount > 0.0 {
            // Band Solo: only the slowed band, blended with the dry signal by Mix
            let m = s.mix.clamp(0.0, 1.0);
            let solo = [x[0] * (1.0 - m) + wet[0] * m, x[1] * (1.0 - m) + wet[1] * m];
            let a = self.amount;
            return [x[0] + (solo[0] - x[0]) * a, x[1] + (solo[1] - x[1]) * a];
        }
        [dry[0] + (processed[0] - dry[0]) * g, dry[1] + (processed[1] - dry[1]) * g]
    }

    fn old_delay_now(&self, len: f64, slow: f64) -> f64 {
        // At the end of a loop the read point is `len * slow` behind
        len * slow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(settings: &Settings, seconds: f32, f: impl Fn(usize) -> f32) -> Vec<f32> {
        let sr = 48000.0;
        let mut e = Engine::new(sr);
        e.set_band(settings);
        let mut out = Vec::new();
        for i in 0..(seconds * sr) as usize {
            let t = Transport { playing: true, beats: i as f64 / sr as f64 * 2.0, bpm: 120.0, beats_per_bar: 4.0 };
            let x = f(i);
            out.push(e.process([x, x], settings, &t)[0]);
        }
        out
    }

    #[test]
    fn half_speed_plays_the_first_half_of_each_loop() {
        // A ramp as input: half speed reads input sample p/2 of each loop
        let s = Settings { smooth: 0.0, ..Settings::default() };
        let y = run(&s, 5.0, |i| i as f32 / 1e6);
        let len = 96000;
        for p in [1000usize, 30000, 90000] {
            let i = len + p;
            let expect = (len + p / 2) as f32 / 1e6;
            assert!((y[i] - expect).abs() < 1e-5, "p {p}: {} vs {expect}", y[i]);
        }
    }

    #[test]
    fn modes_drop_the_pitch() {
        let sr = 48000.0;
        for (mi, ratio) in [(1usize, 2.0f32), (2, 3.0), (3, 4.0)] {
            let s = Settings { mode_index: mi, loop_index: 7, ..Settings::default() };
            let y = run(&s, 6.0, |i| (std::f32::consts::TAU * 880.0 * i as f32 / sr).sin());
            // Zero crossings in a stretch well inside the second loop
            let seg = &y[(4.2 * sr) as usize..(5.2 * sr) as usize];
            let n = seg.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32;
            assert!((n - 880.0 / ratio).abs() < 6.0, "ratio {ratio}: {n}");
        }
    }

    #[test]
    fn stopped_transport_passes_the_input() {
        let mut e = Engine::new(48000.0);
        let s = Settings::default();
        let t = Transport { playing: false, bpm: 120.0, beats_per_bar: 4.0, ..Transport::default() };
        assert_eq!(e.process([0.3, -0.2], &s, &t), [0.3, -0.2]);
    }

    #[test]
    fn fades_follow_power() {
        let sr = 48000.0;
        let mut e = Engine::new(sr);
        let mut s = Settings { fade_out: 6, ..Settings::default() }; // fade out over a bar
        e.set_power_now(true);
        s.power = false;
        for i in 0..48000 {
            let t = Transport { playing: true, beats: i as f64 / 24000.0, bpm: 120.0, beats_per_bar: 4.0 };
            e.process([0.0; 2], &s, &t);
        }
        // Half a bar of a one-bar fade
        assert!((e.amount - 0.5).abs() < 0.01, "{}", e.amount);
    }

    #[test]
    fn quantized_power_waits_for_the_bar() {
        let sr = 48000.0;
        let mut e = Engine::new(sr);
        e.set_power_now(false);
        let s = Settings { power: true, quantize: 2, fade_in: 0, ..Settings::default() };
        let mut switched_at = None;
        for i in 0..(3.0 * sr) as usize {
            let beats = 1.0 + i as f64 / 24000.0;
            let t = Transport { playing: true, beats, bpm: 120.0, beats_per_bar: 4.0 };
            e.process([0.0; 2], &s, &t);
            if e.power && switched_at.is_none() {
                switched_at = Some(beats);
            }
        }
        assert!((switched_at.unwrap() - 4.0).abs() < 1e-3);
    }

    #[test]
    fn full_band_split_leaves_the_rest_alone() {
        // Only above 2 kHz is slowed: a 100 Hz tone passes at its own pitch
        let sr = 48000.0;
        let s = Settings { lo_hz: 2000.0, ..Settings::default() };
        let y = run(&s, 4.0, |i| (std::f32::consts::TAU * 100.0 * i as f32 / sr).sin());
        let seg = &y[(2.5 * sr) as usize..(3.5 * sr) as usize];
        let n = seg.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((n as i32 - 100).abs() <= 2, "{n}");
    }

    #[test]
    fn smooth_labels() {
        assert_eq!(smooth_label(0.0), "Off");
        assert_eq!(smooth_label(smooth_value(4.4)), "Sust.");
        assert_eq!(smooth_label(80.0), "Swell");
        assert_eq!(smooth_label(-10.0), "Perc.");
        assert_eq!(smooth_label(-80.0), "FX");
        assert!((smooth_ms(smooth_value(4.4)) - 4.4).abs() < 0.01);
    }
}
