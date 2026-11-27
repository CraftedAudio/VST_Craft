//! The Harmony Player: up to four harmonies of the tuned voice, each on its own interval, with
//! its own formant, placement and level, blended through one EQ band and a stereo width.
//!
//! Each harmony's pitch is worked out from the corrected note (a scale interval that stays in
//! the key, or a fixed number of semitones) plus as much of the singer's own movement as
//! Naturalize lets through. The tuner shifts the voice to that pitch with its own grains (see
//! `Tuner`), so harmonies are made from the original voice in one step, never by shifting the
//! already shifted voice. This module decides the pitches and mixes the voices.

use crate::notes::step_in_scale;

pub const VOICES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IntervalMode {
    /// Degrees of the key and scale.
    #[default]
    Scale,
    /// Semitones.
    Fixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanMode {
    #[default]
    Pan,
    Width,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EqShape {
    #[default]
    HighPass,
    Band,
    LowPass,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceSettings {
    pub solo: bool,
    /// Scale degrees (-7..7) or semitones (-12..12), by the interval mode.
    pub interval: i32,
    /// 100 = the voice's own formants; lower is deeper, higher is higher.
    pub formant_pct: f32,
    /// -1 (left) .. 1 (right), Pan mode.
    pub pan: f32,
    /// 0 (mono) .. 1, Width mode.
    pub width: f32,
    pub level_db: f32,
    pub trigger: bool,
    pub latch: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self { solo: false, interval: 2, formant_pct: 100.0, pan: 0.0, width: 0.0, level_db: -6.0, trigger: false, latch: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HarmonySettings {
    pub on: bool,
    pub interval_mode: IntervalMode,
    pub pan_mode: PanMode,
    /// How much of the singer's vibrato and pitch movement the harmonies keep (0..1).
    pub naturalize: f32,
    pub transition_s: f32,
    /// Largest random detune per voice (cents).
    pub pitch_var_cents: f32,
    /// Largest random delay per voice (seconds).
    pub timing_var_s: f32,
    pub mute_input: bool,
    pub solo_input: bool,
    pub voices: [VoiceSettings; VOICES],
    pub envelope_on: bool,
    pub attack_s: f32,
    pub release_s: f32,
    pub eq_on: bool,
    pub eq_shape: EqShape,
    pub eq_freq: f32,
    /// 6, 12, 18 or 24 dB/octave (high and low pass).
    pub eq_slope_db: u32,
    pub eq_q: f32,
    pub eq_gain_db: f32,
    pub gate_on: bool,
    /// Gate on the side-chain input rather than the voice.
    pub gate_external: bool,
    pub gate_threshold_db: f32,
    /// 0 (mono) .. 1 (as placed) .. 2 (wider).
    pub width: f32,
    /// The key and scale for scale intervals (bit per pitch class).
    pub scale_mask: u16,
}

impl Default for HarmonySettings {
    fn default() -> Self {
        let mut voices = [VoiceSettings::default(); VOICES];
        for (v, (i, pan)) in voices.iter_mut().zip([(2, -0.5), (4, 0.5), (-3, -0.25), (7, 0.25)]) {
            v.interval = i;
            v.pan = pan;
        }
        Self {
            on: false,
            interval_mode: IntervalMode::Scale,
            pan_mode: PanMode::Pan,
            naturalize: 0.6,
            transition_s: 0.06,
            pitch_var_cents: 6.0,
            timing_var_s: 0.012,
            mute_input: false,
            solo_input: false,
            voices,
            envelope_on: true,
            attack_s: 0.05,
            release_s: 0.2,
            eq_on: false,
            eq_shape: EqShape::HighPass,
            eq_freq: 150.0,
            eq_slope_db: 12,
            eq_q: 0.7,
            eq_gain_db: 0.0,
            gate_on: false,
            gate_external: false,
            gate_threshold_db: -40.0,
            width: 1.0,
            scale_mask: 0xfff,
        }
    }
}

/// What the corrector is doing (one hop).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VoiceInfo {
    pub voiced: bool,
    /// The note the voice is tuned to, if any.
    pub note: Option<i32>,
    /// The corrected output pitch (MIDI).
    pub output: f32,
}

#[derive(Default, Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [[f32; 2]; 2],
}

impl Biquad {
    fn identity() -> Self {
        Self { b: [1.0, 0.0, 0.0], a: [0.0, 0.0], z: [[0.0; 2]; 2] }
    }

    fn set(&mut self, b: [f32; 3], a0: f32, a: [f32; 2]) {
        self.b = b.map(|x| x / a0);
        self.a = a.map(|x| x / a0);
    }

    fn lowpass(sr: f32, f: f32, q: f32) -> Self {
        let mut s = Self::identity();
        let w = std::f32::consts::TAU * f.min(sr * 0.45) / sr;
        let (sn, cs) = w.sin_cos();
        let al = sn / (2.0 * q);
        s.set([(1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0], 1.0 + al, [-2.0 * cs, 1.0 - al]);
        s
    }

    fn highpass(sr: f32, f: f32, q: f32) -> Self {
        let mut s = Self::identity();
        let w = std::f32::consts::TAU * f.min(sr * 0.45) / sr;
        let (sn, cs) = w.sin_cos();
        let al = sn / (2.0 * q);
        s.set([(1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0], 1.0 + al, [-2.0 * cs, 1.0 - al]);
        s
    }

    /// First-order sections (as biquads) for odd slopes.
    fn lowpass1(sr: f32, f: f32) -> Self {
        let mut s = Self::identity();
        let k = (std::f32::consts::PI * f.min(sr * 0.45) / sr).tan();
        s.set([k, k, 0.0], k + 1.0, [k - 1.0, 0.0]);
        s
    }

    fn highpass1(sr: f32, f: f32) -> Self {
        let mut s = Self::identity();
        let k = (std::f32::consts::PI * f.min(sr * 0.45) / sr).tan();
        s.set([1.0, -1.0, 0.0], k + 1.0, [k - 1.0, 0.0]);
        s
    }

    fn peak(sr: f32, f: f32, q: f32, gain_db: f32) -> Self {
        let mut s = Self::identity();
        let a = 10f32.powf(gain_db / 40.0);
        let w = std::f32::consts::TAU * f.min(sr * 0.45) / sr;
        let (sn, cs) = w.sin_cos();
        let al = sn / (2.0 * q.max(0.05));
        s.set([1.0 + al * a, -2.0 * cs, 1.0 - al * a], 1.0 + al / a, [-2.0 * cs, 1.0 - al / a]);
        s
    }

    #[inline]
    fn process(&mut self, ch: usize, x: f32) -> f32 {
        let z = &mut self.z[ch];
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Delay line for a voice's timing variation and width.
struct Delay {
    buf: Vec<f32>,
    pos: usize,
}

impl Delay {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(4)], pos: 0 }
    }

    fn push(&mut self, x: f32) {
        self.pos = (self.pos + 1) % self.buf.len();
        self.buf[self.pos] = x;
    }

    /// The sample `d` (fractional) samples ago.
    fn tap(&self, d: f32) -> f32 {
        let n = self.buf.len();
        let d = d.clamp(0.0, (n - 2) as f32);
        let i = d.floor() as usize;
        let f = d - i as f32;
        let a = self.buf[(self.pos + n - i) % n];
        let b = self.buf[(self.pos + n - i - 1) % n];
        a + (b - a) * f
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

struct VoiceState {
    /// The interval note (glided) and the note it's heading for.
    note: f32,
    goal: Option<i32>,
    detune: f32,
    delay_goal: f32,
    delay: f32,
    gain: f32,
    line: Delay,
    peak: f32,
}

pub struct Harmony {
    sr: f32,
    voices: Vec<VoiceState>,
    eq: [Biquad; 2],
    eq_key: (bool, EqShape, u32, u32, u32, u32),
    gate_env: f32,
    gate_gain: f32,
    rng: u32,
    /// Each voice's pitch for the shifter (MIDI), None while silent or unvoiced.
    pitches: [Option<f32>; VOICES],
}

/// Longest timing variation plus the widest width delay (seconds).
const MAX_DELAY_S: f32 = 0.08;
const WIDTH_DELAY_S: f32 = 0.014;

impl Harmony {
    pub fn new(sr: f32) -> Self {
        let len = (MAX_DELAY_S * sr) as usize + 4;
        Self {
            sr,
            voices: (0..VOICES)
                .map(|_| VoiceState { note: 0.0, goal: None, detune: 0.0, delay_goal: 0.0, delay: 0.0, gain: 0.0, line: Delay::new(len), peak: 0.0 })
                .collect(),
            eq: [Biquad::identity(); 2],
            eq_key: (false, EqShape::HighPass, 0, 0, 0, 0),
            gate_env: 0.0,
            gate_gain: 0.0,
            rng: 0x2545_f491,
            pitches: [None; VOICES],
        }
    }

    pub fn reset(&mut self) {
        for v in &mut self.voices {
            v.goal = None;
            v.gain = 0.0;
            v.line.clear();
            v.peak = 0.0;
        }
        self.eq = [Biquad::identity(); 2];
        self.eq_key.0 = !self.eq_key.0;
        self.gate_env = 0.0;
        self.gate_gain = 0.0;
        self.pitches = [None; VOICES];
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    /// Each voice's pitch for the shifter (MIDI), None while silent.
    pub fn pitches(&self) -> [Option<f32>; VOICES] {
        self.pitches
    }

    /// The formant factor of voice `v`.
    pub fn formant(s: &HarmonySettings, v: usize) -> f32 {
        (s.voices[v].formant_pct / 100.0).clamp(0.5, 2.0)
    }

    /// The loudest each voice has peaked since the last call (for clip lights), then resets.
    pub fn take_peaks(&mut self) -> [f32; VOICES] {
        std::array::from_fn(|v| std::mem::take(&mut self.voices[v].peak))
    }

    /// One hop (`dt` seconds): works out each voice's pitch from the corrector's state.
    pub fn hop(&mut self, s: &HarmonySettings, info: &VoiceInfo, dt: f32) {
        for v in 0..VOICES {
            let vs = s.voices[v];
            if !info.voiced {
                self.voices[v].goal = None;
                self.pitches[v] = None;
                continue;
            }
            let base = info.note.unwrap_or(info.output.round() as i32);
            let goal = match s.interval_mode {
                IntervalMode::Scale => step_in_scale(base, vs.interval, s.scale_mask),
                IntervalMode::Fixed => base + vs.interval,
            };
            let new_note = self.voices[v].goal != Some(goal);
            if new_note {
                let (a, b) = (self.random(), self.random());
                let st = &mut self.voices[v];
                let first = st.goal.is_none();
                st.goal = Some(goal);
                st.detune = a * s.pitch_var_cents / 100.0;
                st.delay_goal = (b * 0.5 + 0.5) * s.timing_var_s.min(MAX_DELAY_S - WIDTH_DELAY_S) * self.sr;
                if first || s.transition_s <= 1e-3 {
                    st.note = goal as f32;
                }
            }
            let st = &mut self.voices[v];
            if s.transition_s > 1e-3 {
                st.note += (goal as f32 - st.note) * (1.0 - (-dt / (s.transition_s / 3.0)).exp());
            } else {
                st.note = goal as f32;
            }
            let deviation = (info.output - base as f32) * s.naturalize;
            self.pitches[v] = Some(st.note + deviation + st.detune);
        }
    }

    /// Mixes one sample: `raw[v]` is voice `v` shifted to its pitch, `level` the gate's input
    /// (the voice, or the side chain). Returns the stereo harmony mix and the input's gain.
    pub fn mix(&mut self, s: &HarmonySettings, raw: &[f32; VOICES], level: f32) -> ([f32; 2], f32) {
        let sr = self.sr;
        // Gate
        let gate_open = if s.gate_on {
            let a = level.abs();
            let coef = if a > self.gate_env { 1.0 - (-1.0 / (0.002 * sr)).exp() } else { 1.0 - (-1.0 / (0.08 * sr)).exp() };
            self.gate_env += (a - self.gate_env) * coef;
            20.0 * (self.gate_env + 1e-9).log10() > s.gate_threshold_db
        } else {
            true
        };
        self.gate_gain += ((gate_open as u8 as f32) - self.gate_gain) * (1.0 - (-1.0 / (0.005 * sr)).exp());

        let any_solo = s.solo_input || s.voices.iter().any(|v| v.solo);
        let input_gain = if s.mute_input || (any_solo && !s.solo_input) { 0.0 } else { 1.0 };
        let mut out = [0.0f32; 2];
        for v in 0..VOICES {
            let vs = s.voices[v];
            let audible = !any_solo || vs.solo;
            let on = vs.trigger && audible && self.pitches[v].is_some();
            let st = &mut self.voices[v];
            let (attack, release) = if s.envelope_on && !vs.latch { (s.attack_s.max(0.001), s.release_s.max(0.001)) } else { (0.005, 0.005) };
            let tau = if on { attack / 3.0 } else { release / 3.0 };
            st.gain += ((on as u8 as f32) - st.gain) * (1.0 - (-1.0 / (tau * sr)).exp());
            st.delay += (st.delay_goal - st.delay) * (1.0 - (-1.0 / (0.05 * sr)).exp());
            st.line.push(raw[v]);
            let level = 10f32.powf(vs.level_db / 20.0) * st.gain * self.gate_gain;
            let x = st.line.tap(st.delay) * level;
            st.peak = st.peak.max(x.abs());
            match s.pan_mode {
                PanMode::Pan => {
                    let a = (vs.pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
                    out[0] += x * a.cos();
                    out[1] += x * a.sin();
                }
                PanMode::Width => {
                    let w = vs.width.clamp(0.0, 1.0);
                    let late = st.line.tap(st.delay + w * WIDTH_DELAY_S * sr) * level;
                    let g = std::f32::consts::FRAC_1_SQRT_2;
                    out[0] += x * g;
                    out[1] += ((1.0 - w) * x + w * late) * g;
                }
            }
        }
        // EQ band
        if s.eq_on {
            let key = (true, s.eq_shape, s.eq_freq.to_bits(), s.eq_slope_db, s.eq_q.to_bits(), s.eq_gain_db.to_bits());
            if key != self.eq_key {
                self.eq_key = key;
                self.design_eq(s);
            }
            for (ch, o) in out.iter_mut().enumerate() {
                *o = self.process_eq(ch, *o);
            }
        }
        // Width
        let mid = 0.5 * (out[0] + out[1]);
        let side = 0.5 * (out[0] - out[1]) * s.width.clamp(0.0, 2.0);
        ([mid + side, mid - side], input_gain)
    }

    /// The EQ is held as up to two cascaded sections (only one shape at a time).
    fn design_eq(&mut self, s: &HarmonySettings) {
        let sr = self.sr;
        let f = s.eq_freq.clamp(20.0, 20_000.0);
        let (a, b) = match s.eq_shape {
            EqShape::Band => (Biquad::peak(sr, f, s.eq_q, s.eq_gain_db), Biquad::identity()),
            EqShape::HighPass => match s.eq_slope_db {
                6 => (Biquad::highpass1(sr, f), Biquad::identity()),
                12 => (Biquad::highpass(sr, f, std::f32::consts::FRAC_1_SQRT_2), Biquad::identity()),
                18 => (Biquad::highpass(sr, f, 1.0), Biquad::highpass1(sr, f)),
                _ => (Biquad::highpass(sr, f, 0.541), Biquad::highpass(sr, f, 1.307)),
            },
            EqShape::LowPass => match s.eq_slope_db {
                6 => (Biquad::lowpass1(sr, f), Biquad::identity()),
                12 => (Biquad::lowpass(sr, f, std::f32::consts::FRAC_1_SQRT_2), Biquad::identity()),
                18 => (Biquad::lowpass(sr, f, 1.0), Biquad::lowpass1(sr, f)),
                _ => (Biquad::lowpass(sr, f, 0.541), Biquad::lowpass(sr, f, 1.307)),
            },
        };
        // Keep the filter memories (no click when a knob moves)
        let keep = [self.eq[0].z, self.eq[1].z];
        self.eq = [a, b];
        self.eq[0].z = keep[0];
        self.eq[1].z = keep[1];
    }

    fn process_eq(&mut self, ch: usize, x: f32) -> f32 {
        let y = self.eq[0].process(ch, x);
        self.eq[1].process(ch, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::Scale;

    #[test]
    fn scale_and_fixed_intervals() {
        let mut h = Harmony::new(48_000.0);
        let mut s = HarmonySettings { scale_mask: Scale::Major.mask(0), naturalize: 0.0, pitch_var_cents: 0.0, transition_s: 0.0, ..Default::default() };
        s.voices[0].interval = 2;
        s.voices[1].interval = -3;
        let info = VoiceInfo { voiced: true, note: Some(62), output: 62.0 };
        h.hop(&s, &info, 0.003);
        // A third above D in C major is F, a fourth below is A
        assert_eq!(h.pitches()[0], Some(65.0));
        assert_eq!(h.pitches()[1], Some(57.0));
        s.interval_mode = IntervalMode::Fixed;
        s.voices[0].interval = 4;
        h.hop(&s, &info, 0.003);
        assert_eq!(h.pitches()[0], Some(66.0));
    }

    #[test]
    fn naturalize_passes_the_singers_movement() {
        let mut h = Harmony::new(48_000.0);
        let s = HarmonySettings { scale_mask: 0xfff, naturalize: 0.5, pitch_var_cents: 0.0, transition_s: 0.0, ..Default::default() };
        h.hop(&s, &VoiceInfo { voiced: true, note: Some(60), output: 60.4 }, 0.003);
        let p = h.pitches()[0].unwrap();
        assert!((p - (62.0 + 0.2)).abs() < 1e-4, "{p}");
    }

    #[test]
    fn triggered_voices_fade_in_and_the_gate_closes_them() {
        let sr = 48_000.0;
        let mut h = Harmony::new(sr);
        let mut s = HarmonySettings { scale_mask: 0xfff, timing_var_s: 0.0, envelope_on: false, ..Default::default() };
        s.voices[0].trigger = true;
        s.voices[0].level_db = 0.0;
        s.voices[0].pan = 0.0;
        h.hop(&s, &VoiceInfo { voiced: true, note: Some(60), output: 60.0 }, 0.003);
        let mut last = [0.0; 2];
        for _ in 0..4800 {
            last = h.mix(&s, &[1.0, 0.0, 0.0, 0.0], 1.0).0;
        }
        assert!((last[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "{last:?}");
        // Gated on a quiet input: silent
        s.gate_on = true;
        s.gate_threshold_db = -20.0;
        for _ in 0..9600 {
            last = h.mix(&s, &[1.0, 0.0, 0.0, 0.0], 0.001).0;
        }
        assert!(last[0].abs() < 0.01, "{last:?}");
    }

    #[test]
    fn solo_and_mute_route_the_input() {
        let mut h = Harmony::new(48_000.0);
        let mut s = HarmonySettings::default();
        assert_eq!(h.mix(&s, &[0.0; 4], 0.0).1, 1.0);
        s.voices[1].solo = true;
        assert_eq!(h.mix(&s, &[0.0; 4], 0.0).1, 0.0);
        s.solo_input = true;
        assert_eq!(h.mix(&s, &[0.0; 4], 0.0).1, 1.0);
        s.mute_input = true;
        assert_eq!(h.mix(&s, &[0.0; 4], 0.0).1, 0.0);
    }
}
