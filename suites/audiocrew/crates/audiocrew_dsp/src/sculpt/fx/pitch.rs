//! Pitch: four ways to shift pitch.
//!
//! - Complex: overlapping windowed grains read at the new speed, centered on a fixed delay so
//!   timing stays put. Works on anything. At 0 semitones the input passes untouched.
//! - Vocals: pitch-synchronous grains (PSOLA) with formant control, for one voice.
//! - Drums: the same, tracking lower fundamentals, for drums and percussive sources.
//! - Vintage: two rotating read heads with no look-ahead, gritty and immediate.

use crate::sculpt::util::{coef, Ring};
use craft_dsp::pitch::Yin;
use craft_dsp::pitch_track::PitchTracker;
use craft_dsp::psola::{latency_with, Analysis, Shift, Voice};
use std::f32::consts::{PI, TAU};

pub const MODES: [&str; 4] = ["Complex", "Vocals", "Drums", "Vintage"];
pub const GRAINS: [&str; 3] = ["Short", "Medium", "Long"];
const GRAIN_S: [f32; 3] = [0.02, 0.04, 0.07];
const FORMANT_MIN: f32 = 0.5;
const FORMANT_MAX: f32 = 2.0;
const VOCAL_HZ: (f32, f32) = (70.0, 1100.0);
const DRUM_HZ: (f32, f32) = (40.0, 800.0);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PitchSet {
    pub mode: u8,
    pub grain: u8,
    /// Vintage grain (ms).
    pub vintage_ms: f32,
    pub formant_link: bool,
    /// 0..1
    pub density: f32,
}

impl Default for PitchSet {
    fn default() -> Self {
        Self { mode: 0, grain: 0, vintage_ms: 40.0, formant_link: false, density: 0.7 }
    }
}

/// The latency of a setting (samples).
pub fn latency(s: &PitchSet, sr: f32) -> usize {
    match s.mode {
        0 => (1.5 * GRAIN_S[s.grain.min(2) as usize] * sr).round() as usize,
        1 => latency_with(sr / VOCAL_HZ.0, FORMANT_MIN),
        2 => latency_with(sr / DRUM_HZ.0, FORMANT_MIN),
        _ => 0,
    }
}

/// Granular shifter (Complex).
struct Granular {
    ring: Ring,
    age: [f32; 2],
    start: [f32; 2],
    ratio: [f32; 2],
    len: f32,
}

impl Granular {
    fn new(sr: f32) -> Self {
        Self { ring: Ring::new((0.4 * sr) as usize), age: [0.0, 0.5], start: [0.0; 2], ratio: [1.0; 2], len: 0.0 }
    }

    fn reset(&mut self) {
        self.ring.reset();
        self.len = 0.0;
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], r: f32, len: f32, delay: f32) -> [f32; 2] {
        self.ring.push(x);
        if self.len != len {
            self.len = len;
            self.age = [0.0, 0.5 * len];
            self.start = [delay; 2];
            self.ratio = [1.0; 2];
        }
        let mut y = [0.0; 2];
        for k in 0..2 {
            if self.age[k] >= len {
                self.age[k] -= len;
                self.ratio[k] = r;
                self.start[k] = delay + (r - 1.0) * 0.5 * len;
            }
            let t = self.age[k];
            let d = (self.start[k] - (self.ratio[k] - 1.0) * t).clamp(0.0, self.ring.capacity() as f32 - 6.0);
            let w = 0.5 - 0.5 * (TAU * t / len).cos();
            for c in 0..2 {
                let v = if d < 1.0 { self.ring.read_linear(c, d) } else { self.ring.read(c, d) };
                y[c] += w * v;
            }
            self.age[k] += 1.0;
        }
        y
    }

    fn delayed(&self, c: usize, d: usize) -> f32 {
        self.ring.tap(c, d)
    }
}

/// PSOLA shifter for both channels, steered by one detector.
struct Psola {
    yin: Yin,
    tracker: PitchTracker,
    analysis: [Analysis; 2],
    voice: [Voice; 2],
    sr: f32,
}

impl Psola {
    fn new(sr: f32, hz: (f32, f32)) -> Self {
        let lat = latency_with(sr / hz.0, FORMANT_MIN);
        let hop = (0.003 * sr).round() as usize;
        let yin = Yin::with_hop(sr, hz.0, hz.1, Some(hop));
        let tracker = PitchTracker::new(yin.hop() as f32 / sr);
        let analysis = [Analysis::with_latency(sr, sr / hz.0, lat, FORMANT_MIN), Analysis::with_latency(sr, sr / hz.0, lat, FORMANT_MIN)];
        let voice = [Voice::new(&analysis[0]), Voice::new(&analysis[1])];
        Self { yin, tracker, analysis, voice, sr }
    }

    fn reset(&mut self) {
        self.yin.reset();
        self.tracker.reset();
        for a in &mut self.analysis {
            a.reset();
        }
        for v in &mut self.voice {
            v.reset();
        }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], r: f32, formant: f32) -> ([f32; 2], [f32; 2]) {
        let mono = 0.5 * (x[0] + x[1]);
        if let Some(d) = self.yin.push(mono) {
            let raw = d.freq.map(|f| 69.0 + 12.0 * (f / 440.0).log2());
            // How far back the reading describes (see `Yin::age`)
            let age = self.yin.age() as u64;
            let t = self.analysis[0].time();
            self.tracker.push_detection(raw, d.clarity, t.saturating_sub(age));
            let period = self.tracker.shifter_pitch().map(|m| self.sr / (440.0 * 2f32.powf((m - 69.0) / 12.0)));
            for a in &mut self.analysis {
                let at = a.time().saturating_sub(age);
                a.set_period_at(period, at);
            }
        }
        let mut y = [0.0; 2];
        let mut dry = [0.0; 2];
        for c in 0..2 {
            self.analysis[c].push(x[c]);
            y[c] = self.voice[c].process_shift(&self.analysis[c], Shift::Ratio(r), formant);
            dry[c] = self.analysis[c].delayed();
        }
        (y, dry)
    }
}

/// Two rotating read heads (Vintage).
struct Rotary {
    ring: Ring,
    phase: f32,
}

impl Rotary {
    fn new(sr: f32) -> Self {
        Self { ring: Ring::new((0.3 * sr) as usize), phase: 0.0 }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], r: f32, grain: f32) -> [f32; 2] {
        self.ring.push(x);
        self.phase = (self.phase + (1.0 - r) / grain.max(8.0)).rem_euclid(1.0);
        let p2 = (self.phase + 0.5).rem_euclid(1.0);
        let (w1, w2) = ((PI * self.phase).sin().powi(2), (PI * p2).sin().powi(2));
        let mut y = [0.0; 2];
        for c in 0..2 {
            y[c] = w1 * self.ring.read(c, 1.0 + self.phase * grain) + w2 * self.ring.read(c, 1.0 + p2 * grain);
        }
        y
    }
}

pub struct PitchBand {
    gran: Granular,
    vocal: Psola,
    drum: Psola,
    rotary: Rotary,
    mode: u8,
    /// Complex: 0 = passing the input untouched, 1 = shifting.
    wet: f32,
    rms_in: f32,
    rms_out: f32,
    fill: f32,
    sr: f32,
}

impl PitchBand {
    pub fn new(sr: f32) -> Self {
        Self { gran: Granular::new(sr), vocal: Psola::new(sr, VOCAL_HZ), drum: Psola::new(sr, DRUM_HZ), rotary: Rotary::new(sr), mode: 255, wet: 0.0, rms_in: 0.0, rms_out: 0.0, fill: 1.0, sr }
    }

    pub fn reset(&mut self) {
        self.gran.reset();
        self.vocal.reset();
        self.drum.reset();
        self.rotary.ring.reset();
        self.wet = 0.0;
        self.fill = 1.0;
    }

    /// `m_pitch` and `m_formant` are lane values (0.5 = no shift).
    #[inline]
    pub fn process(&mut self, x: [f32; 2], m_pitch: f32, m_formant: f32, s: &PitchSet) -> [f32; 2] {
        let sr = self.sr;
        if s.mode != self.mode {
            self.mode = s.mode;
            self.reset();
        }
        let st = super::semitones(m_pitch);
        let r = 2f32.powf(st / 12.0);
        match s.mode {
            0 => {
                let len = (GRAIN_S[s.grain.min(2) as usize] * sr).round();
                let delay = (1.5 * len).round();
                let y = self.gran.process(x, r, len, delay);
                let target = if st.abs() < 0.005 { 0.0 } else { 1.0 };
                let dry = [self.gran.delayed(0, delay as usize), self.gran.delayed(1, delay as usize)];
                self.wet += (target - self.wet) * coef(0.004, sr);
                if self.wet < 1e-4 && target == 0.0 {
                    self.wet = 0.0;
                    return dry;
                }
                [dry[0] + (y[0] - dry[0]) * self.wet, dry[1] + (y[1] - dry[1]) * self.wet]
            }
            1 | 2 => {
                let formant = if s.formant_link { r } else { 2f32.powf(super::semitones(m_formant).clamp(-12.0, 12.0) / 12.0) };
                let formant = formant.clamp(FORMANT_MIN, FORMANT_MAX);
                let p = if s.mode == 1 { &mut self.vocal } else { &mut self.drum };
                let (y, dry) = p.process(x, r, formant);
                // Density fills the gaps grains leave when the formant sits above the pitch
                let c = coef(0.02, sr);
                self.rms_in += ((dry[0] * dry[0] + dry[1] * dry[1]) - self.rms_in) * c;
                self.rms_out += ((y[0] * y[0] + y[1] * y[1]) - self.rms_out) * c;
                let want = if self.rms_out > 1e-9 { (self.rms_in / self.rms_out).sqrt().clamp(1.0, 3.0) } else { 1.0 };
                let target = want.powf(s.density.clamp(0.0, 1.0));
                self.fill += (target - self.fill) * coef(0.03, sr);
                [y[0] * self.fill, y[1] * self.fill]
            }
            _ => {
                let grain = (s.vintage_ms.clamp(5.0, 120.0) * 0.001 * sr).min(self.rotary.ring.capacity() as f32 - 8.0);
                self.rotary.process(x, r, grain)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freq_of(y: &[f32], sr: f32) -> f32 {
        // Zero crossings (rising) over the second half
        let half = &y[y.len() / 2..];
        let mut n = 0;
        for w in half.windows(2) {
            if w[0] < 0.0 && w[1] >= 0.0 {
                n += 1;
            }
        }
        n as f32 / (half.len() as f32 / sr)
    }

    #[test]
    #[ignore]
    fn print_latencies() {
        for mode in 0..4u8 {
            for grain in 0..3u8 {
                let s = PitchSet { mode, grain, ..PitchSet::default() };
                println!("mode {mode} grain {grain}: {:.1} ms", latency(&s, 48000.0) as f32 / 48.0);
            }
        }
    }

    #[test]
    fn complex_mode_shifts_an_octave() {
        let sr = 48000.0;
        let mut p = PitchBand::new(sr);
        let s = PitchSet::default();
        let up = 0.5 + 12.0 / 48.0;
        let mut out = Vec::new();
        for i in 0..48000 {
            let x = 0.5 * (TAU * 220.0 * i as f32 / sr).sin();
            out.push(p.process([x, x], up, 0.5, &s)[0]);
        }
        let f = freq_of(&out, sr);
        assert!((f - 440.0).abs() < 25.0, "{f}");
    }

    #[test]
    fn complex_at_zero_is_the_delayed_input() {
        let sr = 48000.0;
        let mut p = PitchBand::new(sr);
        let s = PitchSet::default();
        let d = latency(&s, sr);
        let mut xs = Vec::new();
        for i in 0..4000 {
            let x = (i as f32 * 0.37).sin();
            xs.push(x);
            let y = p.process([x, x], 0.5, 0.5, &s)[0];
            if i > d + 10 {
                assert!((y - xs[i - d]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn vintage_shifts_with_no_delay() {
        let sr = 48000.0;
        let mut p = PitchBand::new(sr);
        let s = PitchSet { mode: 3, ..PitchSet::default() };
        assert_eq!(latency(&s, sr), 0);
        let mut out = Vec::new();
        for i in 0..48000 {
            let x = 0.5 * (TAU * 220.0 * i as f32 / sr).sin();
            out.push(p.process([x, x], 0.5 + 7.0 / 48.0, 0.5, &s)[0]);
        }
        let f = freq_of(&out, sr);
        assert!((f - 329.6).abs() < 30.0, "{f}");
    }
}
