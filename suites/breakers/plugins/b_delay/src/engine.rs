//! The delay engine: two delay lines with a filtered, saturating feedback loop.
//!
//! - Delay time changes glide like a tape machine changing motor speed: the read point moves
//!   smoothly to the new time, so the pitch bends while it moves and returns to normal once
//!   it arrives
//! - A triangle LFO modulates the delay time (chorus, flanging, vibrato and, at audio rates,
//!   frequency modulation)
//! - The feedback path runs through LoFi, the high and low pass filters and the analog stage,
//!   so every repeat is colored a little more. A soft limiter in the loop lets feedback above
//!   100 % build up without running away
//! - Ping pong cross-feeds the two lines so repeats bounce between the channels

use crate::params::Analog;
use craft_dsp::dsp::DcBlocker;
use craft_dsp::filter::Svf;
use std::f32::consts::TAU;

/// The longest delay plus modulation, with room to spare.
const MAX_SECONDS: f32 = 3.62;
/// Longest modulation excursion.
const MAX_EXCURSION_S: f32 = 0.010;
/// Time constant of the tape-style glide.
const GLIDE_S: f32 = 0.12;
/// Fastest glide, in samples of delay change per sample (a pitch change of at most 75 %).
const MAX_GLIDE_RATE: f32 = 0.75;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub delay_ms: f32,
    /// 0..2
    pub feedback: f32,
    /// 0..1
    pub depth: f32,
    pub rate_hz: f32,
    pub ping_pong: bool,
    pub phase: [bool; 2],
    pub hp: Option<f32>,
    pub lp: Option<f32>,
    pub analog: Analog,
    pub lofi: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            delay_ms: 250.0,
            feedback: 0.6,
            depth: 0.0,
            rate_hz: 0.1,
            ping_pong: false,
            phase: [false; 2],
            hp: None,
            lp: None,
            analog: Analog::Two,
            lofi: false,
        }
    }
}

/// Analog character per mode: (drive, tone low pass Hz, noise dBFS, hum dBFS).
fn analog_profile(mode: Analog) -> Option<(f32, f32, f32, f32)> {
    match mode {
        Analog::Off => None,
        Analog::One => Some((1.15, 18_000.0, -110.0, -200.0)),
        Analog::Two => Some((1.5, 13_000.0, -100.0, -200.0)),
        Analog::Three => Some((2.0, 9_500.0, -92.0, -88.0)),
        Analog::Four => Some((3.0, 6_500.0, -86.0, -80.0)),
    }
}

/// Soft limiter for the feedback loop: linear up to 0.8, then easing toward 1.2.
#[inline]
fn loop_limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        let t = (a - 0.8) / 0.4;
        // tanh approximation (Padé), accurate enough for a saturation curve
        let t2 = t * t;
        let th = (t * (27.0 + t2) / (27.0 + 9.0 * t2)).clamp(-1.0, 1.0);
        x.signum() * (0.8 + 0.4 * th)
    }
}

/// Gentle asymmetric saturation, unity gain for small signals.
#[inline]
fn saturate(x: f32, drive: f32) -> f32 {
    let v = x * drive;
    let v2 = v * v;
    let shaped = v * (27.0 + v2) / (27.0 + 9.0 * v2);
    (shaped.clamp(-1.0, 1.0) + 0.04 * v2.min(1.0)) / drive
}

/// Hermite interpolation between `y0` and `y1` (`ym1` and `y2` are the outer neighbors).
#[inline]
fn hermite(ym1: f32, y0: f32, y1: f32, y2: f32, t: f32) -> f32 {
    let c1 = 0.5 * (y1 - ym1);
    let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
    let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
    ((c3 * t + c2) * t + c1) * t + y0
}

struct Line {
    buf: Vec<f32>,
    hp: Svf,
    lp: Svf,
    lofi: [Svf; 2],
    tone: Svf,
    dc: DcBlocker,
}

impl Line {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len], hp: Svf::default(), lp: Svf::default(), lofi: [Svf::default(); 2], tone: Svf::default(), dc: DcBlocker::new(0.9995) }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.hp.reset();
        self.lp.reset();
        self.lofi.iter_mut().for_each(Svf::reset);
        self.tone.reset();
        self.dc.reset();
    }
}

pub struct Engine {
    sample_rate: f32,
    lines: [Line; 2],
    mask: usize,
    write: usize,
    /// Current (gliding) delay in samples (f64: tiny glide steps vanish in f32 at long delays).
    delay: f64,
    lfo: f32,
    settings: Settings,
    noise: u32,
    hum: f32,
    stereo: bool,
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool) -> Self {
        let len = ((MAX_SECONDS * sample_rate) as usize).next_power_of_two();
        let mut e = Self {
            sample_rate,
            lines: [Line::new(len), Line::new(len)],
            mask: len - 1,
            write: 0,
            delay: 0.0,
            lfo: 0.0,
            settings: Settings::default(),
            noise: 0x1234_5678,
            hum: 0.0,
            stereo,
        };
        e.set(&Settings::default());
        e.delay = e.target_delay();
        e
    }

    pub fn reset(&mut self) {
        self.lines.iter_mut().for_each(Line::reset);
        self.delay = self.target_delay();
        self.lfo = 0.0;
    }

    fn target_delay(&self) -> f64 {
        self.settings.delay_ms as f64 * 0.001 * self.sample_rate as f64
    }

    /// Applies new settings (call once per block).
    pub fn set(&mut self, s: &Settings) {
        let sr = self.sample_rate;
        for line in &mut self.lines {
            line.hp.set(s.hp.unwrap_or(10.0), std::f32::consts::FRAC_1_SQRT_2, sr);
            line.lp.set(s.lp.unwrap_or(20_000.0), std::f32::consts::FRAC_1_SQRT_2, sr);
            // LoFi: the band limit of an early digital delay running at a reduced sample rate
            line.lofi[0].set(5_500.0, 0.54, sr);
            line.lofi[1].set(5_500.0, 1.31, sr);
            if let Some((_, tone, _, _)) = analog_profile(s.analog) {
                line.tone.set(tone, 0.6, sr);
            }
        }
        self.settings = *s;
    }

    fn next_noise(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    #[inline]
    fn read(&self, line: usize, delay: f32) -> f32 {
        let pos = self.write as f32 - delay;
        let i = pos.floor();
        let t = pos - i;
        let i = i as isize as usize;
        let b = &self.lines[line].buf;
        let m = self.mask;
        hermite(b[i.wrapping_sub(1) & m], b[i & m], b[i.wrapping_add(1) & m], b[i.wrapping_add(2) & m], t)
    }

    /// Processes one sample frame and returns the wet signal. `input` is (left, right); with a
    /// mono input both are the same.
    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let s = self.settings;
        let sr = self.sample_rate;

        // Tape-style glide toward the target time
        let target = self.target_delay();
        let coef = 1.0 - (-1.0 / (GLIDE_S as f64 * sr as f64)).exp();
        let step = ((target - self.delay) * coef).clamp(-MAX_GLIDE_RATE as f64, MAX_GLIDE_RATE as f64);
        self.delay += step;
        if (target - self.delay).abs() < 1e-3 {
            self.delay = target;
        }

        // Triangle LFO on the delay time
        self.lfo += s.rate_hz / sr;
        if self.lfo >= 1.0 {
            self.lfo -= self.lfo.floor();
        }
        let tri = 1.0 - 4.0 * (self.lfo - 0.5).abs();
        let delay = self.delay as f32;
        let excursion = s.depth * (0.5 * delay).min(MAX_EXCURSION_S * sr);
        let d = (delay + excursion * tri).max(3.0);

        let profile = analog_profile(s.analog);
        let mut wet = [0.0f32; 2];
        let lines = if self.stereo { 2 } else { 1 };
        for (c, w) in wet.iter_mut().enumerate().take(lines) {
            let mut y = self.read(c, d);
            let line = &mut self.lines[c];
            if s.lofi {
                let first = line.lofi[0].lowpass(y);
                y = line.lofi[1].lowpass(first);
                y = (y * 2048.0).round() / 2048.0;
            }
            if s.hp.is_some() {
                y = line.hp.highpass(y);
            }
            if s.lp.is_some() {
                y = line.lp.lowpass(y);
            }
            if let Some((drive, _, _, _)) = profile {
                y = line.dc.process(saturate(line.tone.lowpass(y), drive));
            }
            *w = y;
        }

        // Feed the lines
        let fb = s.feedback;
        if self.stereo && s.ping_pong {
            let mono = 0.5 * (input[0] + input[1]);
            let w = self.write;
            self.lines[0].buf[w] = mono + loop_limit(fb * wet[1]);
            self.lines[1].buf[w] = loop_limit(fb * wet[0]);
        } else {
            for c in 0..lines {
                let w = self.write;
                self.lines[c].buf[w] = input[c] + loop_limit(fb * wet[c]);
            }
        }
        self.write = (self.write + 1) & self.mask;

        if !self.stereo {
            wet[1] = wet[0];
        }
        // Analog noise and hum on the output
        if let Some((_, _, noise_db, hum_db)) = profile {
            let n = self.next_noise() * 10f32.powf(noise_db / 20.0);
            self.hum += 50.0 / sr;
            if self.hum >= 1.0 {
                self.hum -= 1.0;
            }
            let ph = self.hum * TAU;
            let h = (ph.sin() + 0.4 * (3.0 * ph).sin()) * 10f32.powf(hum_db / 20.0);
            wet[0] += n + h;
            wet[1] += n + h;
        }
        for c in 0..2 {
            if s.phase[c] {
                wet[c] = -wet[c];
            }
        }
        wet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn settings() -> Settings {
        Settings { analog: Analog::Off, feedback: 0.0, ..Settings::default() }
    }

    fn impulse_response(e: &mut Engine, n: usize) -> Vec<[f32; 2]> {
        (0..n).map(|i| e.process(if i == 0 { [1.0, 1.0] } else { [0.0, 0.0] })).collect()
    }

    fn peak_at(out: &[[f32; 2]], c: usize) -> usize {
        out.iter().enumerate().max_by(|a, b| a.1[c].abs().total_cmp(&b.1[c].abs())).unwrap().0
    }

    #[test]
    fn delays_by_the_set_time() {
        let mut e = Engine::new(SR, true);
        e.set(&Settings { delay_ms: 250.0, ..settings() });
        e.reset();
        let out = impulse_response(&mut e, 20_000);
        assert_eq!(peak_at(&out, 0), 12_000);
        assert!((out[12_000][0] - 1.0).abs() < 1e-3);
    }

    #[test]
    fn feedback_repeats_decay_and_ping_pong_alternates() {
        let mut e = Engine::new(SR, true);
        e.set(&Settings { delay_ms: 100.0, feedback: 0.5, ping_pong: true, ..settings() });
        e.reset();
        let out = impulse_response(&mut e, 4 * 4800 + 10);
        // First repeat on the left only, the second on the right, ...
        assert!(out[4800][0].abs() > 0.4 && out[4800][1].abs() < 1e-3);
        assert!(out[9600][1].abs() > 0.2 && out[9600][0].abs() < 1e-3);
        assert!((out[9600][1] / out[4800][0] - 0.5).abs() < 0.02);
    }

    #[test]
    fn feedback_over_100_builds_up_but_stays_bounded() {
        let mut e = Engine::new(SR, true);
        e.set(&Settings { delay_ms: 20.0, feedback: 2.0, ..settings() });
        e.reset();
        let mut peak = 0.0f32;
        for i in 0..SR as usize * 5 {
            let x = if i < 2000 { 0.1 * (i as f32 * 0.05).sin() } else { 0.0 };
            let y = e.process([x, x]);
            peak = peak.max(y[0].abs());
        }
        assert!(peak > 0.9, "builds up: {peak}");
        assert!(peak < 1.5, "bounded: {peak}");
    }

    #[test]
    fn changing_the_time_glides_like_tape() {
        let mut e = Engine::new(SR, false);
        e.set(&Settings { delay_ms: 100.0, ..settings() });
        e.reset();
        e.set(&Settings { delay_ms: 600.0, ..settings() });
        let start = e.delay;
        for _ in 0..(0.05 * SR) as usize {
            e.process([0.0; 2]);
        }
        // Moving, but not jumping and never faster than the pitch limit
        assert!(e.delay > start + 100.0 && e.delay < 600.0 * 48.0);
        assert!(e.delay - start <= (0.05 * SR * MAX_GLIDE_RATE + 1.0) as f64);
        for _ in 0..SR as usize * 4 {
            e.process([0.0; 2]);
        }
        assert!((e.delay - 600.0 * 48.0).abs() < 1e-2);
    }

    #[test]
    fn filters_and_lofi_darken_the_repeats() {
        let tone = |s: Settings| {
            let mut e = Engine::new(SR, false);
            e.set(&s);
            e.reset();
            let mut energy = 0.0;
            for i in 0..SR as usize {
                let x = (TAU * 9000.0 * i as f32 / SR).sin() * 0.5;
                let y = e.process([x, x])[0];
                if i > 24_000 {
                    energy += y * y;
                }
            }
            energy
        };
        let base = Settings { delay_ms: 10.0, ..settings() };
        let clean = tone(base);
        assert!(tone(Settings { lp: Some(2000.0), ..base }) < clean * 0.05);
        assert!(tone(Settings { lofi: true, ..base }) < clean * 0.2);
        assert!(tone(Settings { analog: Analog::Four, ..base }) < clean * 0.9);
    }
}
