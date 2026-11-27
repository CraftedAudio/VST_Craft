//! A tube-powered quarter-inch tape machine.
//!
//! Record path: input tube stage → pre-emphasis → tape saturation (Flux sets how hard the
//! head drives the tape, Bias how cleanly it records) → de-emphasis → head bump and high
//! frequency loss for the tape speed → wow and flutter → output tube stage → hiss. Because the
//! highs are boosted before the tape and cut after it, they saturate first, as on real tape.
//! Input monitoring hears only the input tube stage.

use crate::analog::Color;
use crate::coef;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// 7.5 ips: more low end, less top, darker hiss.
    Low,
    /// 15 ips: fuller range, a little less low end.
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bias {
    Nominal,
    /// 3 dB over the recommendation: cleaner, slightly darker.
    Over,
}

/// The reference flux (0 dB on the reference machine), nWb/m.
pub const REFERENCE_FLUX: f32 = 185.0;
/// Constant delay of the transport (the center of the wow and flutter modulation), seconds.
pub const TRANSPORT_DELAY_S: f32 = 0.003;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TapeSettings {
    pub speed: Speed,
    pub bias: Bias,
    /// nWb/m
    pub flux: f32,
    /// 0..100 (50 = as modeled)
    pub wow_flutter: f32,
    /// Hiss level relative to the modeled machine in dB, or None for off.
    pub noise_db: Option<f32>,
    /// Hear only the input stage (Input) instead of the tape (Repro).
    pub input_monitor: bool,
}

impl Default for TapeSettings {
    fn default() -> Self {
        Self { speed: Speed::High, bias: Bias::Over, flux: REFERENCE_FLUX, wow_flutter: 50.0, noise_db: None, input_monitor: false }
    }
}

fn design(shape: Shape, freq: f64, gain_db: f64, q: f64, slope: f64, sr: f64, out: &mut Sos) {
    let mut s = Sos::default();
    design_band(&BandDesign { shape, freq, gain_db, q, slope_db: slope }, sr, &mut s);
    for b in s.sections() {
        out.push(*b);
    }
}

struct Channel {
    input: Color,
    output: Color,
    pre: [BiquadState; 4],
    de: [BiquadState; 4],
    tone: [BiquadState; 8],
    delay: Vec<f32>,
    hiss_hp: [BiquadState; 2],
}

/// The tape machine (up to two channels).
pub struct Tape {
    sr: f32,
    settings: TapeSettings,
    pre: Sos,
    de: Sos,
    tone: Sos,
    hiss: Sos,
    ch: [Channel; 2],
    mask: usize,
    write: usize,
    wow: f32,
    flutter: f32,
    drift: f32,
    noise: u32,
}

impl Tape {
    pub fn new(sample_rate: f32) -> Self {
        let len = ((TRANSPORT_DELAY_S * 3.0 * sample_rate) as usize).next_power_of_two();
        let channel = || Channel {
            input: Color::default(),
            output: Color::default(),
            pre: Default::default(),
            de: Default::default(),
            tone: Default::default(),
            delay: vec![0.0; len],
            hiss_hp: Default::default(),
        };
        let mut t = Self {
            sr: sample_rate,
            settings: TapeSettings::default(),
            pre: Sos::default(),
            de: Sos::default(),
            tone: Sos::default(),
            hiss: Sos::default(),
            ch: [channel(), channel()],
            mask: len - 1,
            write: 0,
            wow: 0.0,
            flutter: 0.0,
            drift: 0.0,
            noise: 0x7A9E_1234,
        };
        t.design(&TapeSettings::default());
        t
    }

    /// Latency added by the transport, in samples.
    pub fn latency(&self) -> usize {
        (TRANSPORT_DELAY_S * self.sr) as usize
    }

    pub fn reset(&mut self) {
        for c in &mut self.ch {
            c.input.reset();
            c.output.reset();
            c.pre.iter_mut().chain(c.de.iter_mut()).chain(c.tone.iter_mut()).chain(c.hiss_hp.iter_mut()).for_each(BiquadState::reset);
            c.delay.fill(0.0);
        }
    }

    fn design(&mut self, s: &TapeSettings) {
        let sr = self.sr as f64;
        // Emphasis corner by speed (equalization time constants of the era)
        let emphasis = match s.speed {
            Speed::High => 4500.0,
            Speed::Low => 2270.0,
        };
        self.pre.clear();
        self.de.clear();
        design(Shape::HighShelf, emphasis, 10.0, 0.7, 12.0, sr, &mut self.pre);
        design(Shape::HighShelf, emphasis, -10.0, 0.7, 12.0, sr, &mut self.de);
        // Head bump, low cut and high frequency loss by speed; bias shades the top
        self.tone.clear();
        let bias_top = match s.bias {
            Bias::Nominal => 0.5,
            Bias::Over => -1.5,
        };
        match s.speed {
            Speed::High => {
                design(Shape::LowCut, 22.0, 0.0, 0.7, 12.0, sr, &mut self.tone);
                design(Shape::Bell, 75.0, 1.2, 1.0, 12.0, sr, &mut self.tone);
                design(Shape::HighCut, 19_000.0_f64.min(sr * 0.45), 0.0, 0.7, 12.0, sr, &mut self.tone);
            }
            Speed::Low => {
                design(Shape::LowCut, 15.0, 0.0, 0.7, 12.0, sr, &mut self.tone);
                design(Shape::Bell, 50.0, 2.2, 1.1, 12.0, sr, &mut self.tone);
                design(Shape::HighCut, 11_000.0, 0.0, 0.6, 12.0, sr, &mut self.tone);
            }
        }
        design(Shape::HighShelf, 8000.0, bias_top, 0.7, 12.0, sr, &mut self.tone);
        // Hiss: an octave higher at 15 ips
        self.hiss.clear();
        let hiss_corner = match s.speed {
            Speed::High => 2000.0,
            Speed::Low => 1000.0,
        };
        design(Shape::HighShelf, hiss_corner, 9.0, 0.7, 12.0, sr, &mut self.hiss);
        self.settings = *s;
    }

    pub fn set(&mut self, s: &TapeSettings) {
        let filters_change = s.speed != self.settings.speed || s.bias != self.settings.bias;
        if filters_change {
            self.design(s);
        } else {
            self.settings = *s;
        }
    }

    fn white(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Processes one frame.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels: usize) -> [f32; 2] {
        let s = self.settings;
        let sr = self.sr;
        // Transport: slow wow, faster flutter, a little random drift (shared by both channels)
        let amount = s.wow_flutter / 50.0;
        self.wow = (self.wow + 0.8 / sr).fract();
        self.flutter = (self.flutter + 7.3 / sr).fract();
        let r = self.white();
        self.drift += (r * 0.02 - self.drift) * coef(200.0, sr);
        let deviation_s = amount * (0.00012 * (self.wow * TAU).sin() + 0.000008 * (self.flutter * TAU).sin() + 0.0004 * self.drift);
        let delay = (TRANSPORT_DELAY_S + deviation_s) * sr;
        let gain_flutter = 1.0 + amount * 0.004 * (self.flutter * TAU * 1.7).sin();

        // Tape drive: Flux scales the level at the head; bias changes how cleanly it records
        let drive = s.flux / REFERENCE_FLUX * 2.0 * match s.bias {
            Bias::Nominal => 1.15,
            Bias::Over => 0.85,
        };
        let even = match s.bias {
            Bias::Nominal => 0.06,
            Bias::Over => 0.03,
        };
        let hiss_level = s.noise_db.map(|db| 10f32.powf((db - 80.0) / 20.0));
        let hiss_white = if hiss_level.is_some() { [self.white(), self.white()] } else { [0.0; 2] };

        let w = self.write;
        let mask = self.mask;
        let mut out = [0.0f32; 2];
        for c in 0..channels {
            let ch = &mut self.ch[c];
            let tubed = ch.input.process(x[c], 0.05, 0.6);
            let y = if s.input_monitor {
                tubed
            } else {
                let pre = self.pre.process(&mut ch.pre, tubed as f64) as f32;
                let v = pre * drive;
                let v2 = v * v;
                let sat = ((v * (27.0 + v2) / (27.0 + 9.0 * v2)).clamp(-1.0, 1.0) + even * v2.min(1.0)) / drive;
                let de = self.de.process(&mut ch.de, sat as f64);
                self.tone.process(&mut ch.tone, de) as f32
            };
            // Transport delay (modulated in Repro)
            ch.delay[w] = y;
            let d = if s.input_monitor { TRANSPORT_DELAY_S * sr } else { delay };
            let pos = w as f32 - d;
            let i = pos.floor();
            let f = pos - i;
            let i = i as isize as usize;
            let a = ch.delay[i & mask];
            let b = ch.delay[i.wrapping_add(1) & mask];
            let mut v = (a + (b - a) * f) * if s.input_monitor { 1.0 } else { gain_flutter };
            v = ch.output.process(v, 0.03, 0.5);
            if let Some(level) = hiss_level {
                let h = self.hiss.process(&mut ch.hiss_hp, hiss_white[c] as f64) as f32;
                // Modulation noise rides on the signal a little
                v += h * level * (1.0 + 4.0 * v.abs());
            }
            out[c] = v;
        }
        self.write = (w + 1) & mask;
        if channels == 1 {
            out[1] = out[0];
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn tone_gain(t: &mut Tape, freq: f32, amp: f32) -> f32 {
        t.reset();
        let n = 48_000;
        let mut acc = 0.0;
        for i in 0..n {
            let x = amp * (TAU * freq * i as f32 / SR).sin();
            let y = t.process([x, x], 1)[0];
            if i > n / 2 {
                acc += y * y;
            }
        }
        let rms = (acc / (n / 2) as f32).sqrt();
        20.0 * (rms / (amp / 2f32.sqrt())).log10()
    }

    #[test]
    fn about_unity_at_reference_level() {
        let mut t = Tape::new(SR);
        t.set(&TapeSettings { wow_flutter: 0.0, ..TapeSettings::default() });
        let g = tone_gain(&mut t, 1000.0, 0.18);
        assert!(g.abs() < 1.0, "{g}");
    }

    #[test]
    fn low_speed_has_more_bump_and_less_top() {
        let mut hi = Tape::new(SR);
        hi.set(&TapeSettings { speed: Speed::High, wow_flutter: 0.0, ..TapeSettings::default() });
        let mut lo = Tape::new(SR);
        lo.set(&TapeSettings { speed: Speed::Low, wow_flutter: 0.0, ..TapeSettings::default() });
        assert!(tone_gain(&mut lo, 50.0, 0.05) > tone_gain(&mut hi, 50.0, 0.05) + 0.5);
        assert!(tone_gain(&mut lo, 14_000.0, 0.02) < tone_gain(&mut hi, 14_000.0, 0.02) - 3.0);
    }

    #[test]
    fn more_flux_saturates_more() {
        let thd = |flux: f32| {
            let mut t = Tape::new(SR);
            t.set(&TapeSettings { flux, wow_flutter: 0.0, ..TapeSettings::default() });
            // Distortion shows as lost level at the fundamental for a loud tone
            tone_gain(&mut t, 500.0, 0.7)
        };
        assert!(thd(1020.0) < thd(185.0) - 1.0);
    }
}
