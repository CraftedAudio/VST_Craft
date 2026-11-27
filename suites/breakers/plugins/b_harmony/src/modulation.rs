//! The modulators: M1 to M4 (LFO or step sequencer), ADSR 1 and 2, AM (the voice's amplitude),
//! PT (the voice's pitch), SP (a value of its own for every note) and the MIDI sources.
//!
//! Every source gives a value around -1..1 (envelopes and the amplitude 0..1). A control's
//! modulation is the sum of its slots' values times their depths, applied in the control's
//! normalized range (100 % sweeps the whole range), except pitch, where 100 % is two octaves
//! each way.

use crate::notes::{Adsr, AdsrShape};
use crate::params::{LfoKind, LfoShape, ModSource, PlayMode, SpreadMode, SpreadTrigger, Trigger, DRAW_POINTS, LFOS, MOD_SLOTS, STEPS};

/// Samples between modulation updates.
pub const MOD_TICK: usize = 16;
/// Pitch modulation at 100 % depth, in semitones.
pub const PITCH_SPAN: f32 = 24.0;

/// One modulation slot: a source and a depth (-1..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub source: ModSource,
    pub depth: f32,
}

impl Default for Slot {
    fn default() -> Self {
        Self { source: ModSource::None, depth: 0.0 }
    }
}

/// The slots of one control.
pub type Slots = [Slot; MOD_SLOTS];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LfoSettings {
    pub kind: LfoKind,
    pub shape: LfoShape,
    pub trigger: Trigger,
    pub mode: PlayMode,
    pub steps: usize,
    /// Step values in semitones (-24..24).
    pub seq: [f32; STEPS],
    pub drawn: [f32; DRAW_POINTS],
    /// Seconds per cycle (LFO) or per step (sequencer).
    pub period_s: f32,
    /// The same in beats, for Synced.
    pub period_beats: f64,
    /// 0..1 of a cycle.
    pub phase: f32,
    pub warp: f32,
    pub smooth_s: f32,
    pub level: f32,
}

impl Default for LfoSettings {
    fn default() -> Self {
        Self {
            kind: LfoKind::Lfo,
            shape: LfoShape::Sine,
            trigger: Trigger::Free,
            mode: PlayMode::Loop,
            steps: 8,
            seq: [0.0; STEPS],
            drawn: [0.0; DRAW_POINTS],
            period_s: 0.5,
            period_beats: 1.0,
            phase: 0.0,
            warp: 1.0,
            smooth_s: 0.005,
            level: 1.0,
        }
    }
}

impl LfoSettings {
    fn cycle_s(&self) -> f64 {
        let steps = if self.kind == LfoKind::Seq { self.steps.max(1) as f64 } else { 1.0 };
        self.period_s.max(1e-3) as f64 * steps
    }

    fn cycle_beats(&self) -> f64 {
        let steps = if self.kind == LfoKind::Seq { self.steps.max(1) as f64 } else { 1.0 };
        self.period_beats.max(1e-6) * steps
    }

    /// The (unsmoothed, unscaled) value at cycle position `u` (0..1). `rand` are the random
    /// values at the start and end of the cycle.
    pub fn value_at(&self, u: f32, rand: [f32; 2]) -> f32 {
        if self.kind == LfoKind::Seq {
            let steps = self.steps.clamp(1, STEPS);
            let i = ((u * steps as f32) as usize).min(steps - 1);
            return self.seq[i] / PITCH_SPAN;
        }
        use std::f32::consts::{PI, TAU};
        match self.shape {
            LfoShape::Sine => (TAU * u).sin(),
            LfoShape::Triangle => {
                if u < 0.25 {
                    4.0 * u
                } else if u < 0.75 {
                    2.0 - 4.0 * u
                } else {
                    4.0 * u - 4.0
                }
            }
            LfoShape::SawUp => 2.0 * u - 1.0,
            LfoShape::SawDown => 1.0 - 2.0 * u,
            LfoShape::Square => if u < 0.5 { 1.0 } else { -1.0 },
            LfoShape::Pulse => if u < 0.25 { 1.0 } else { -1.0 },
            LfoShape::SampleHold => rand[1],
            LfoShape::SmoothRandom => rand[0] + (rand[1] - rand[0]) * (0.5 - 0.5 * (PI * u).cos()),
            LfoShape::Custom => {
                let x = u * DRAW_POINTS as f32;
                let i = (x as usize).min(DRAW_POINTS - 1);
                let f = x - i as f32;
                self.drawn[i] + (self.drawn[(i + 1) % DRAW_POINTS] - self.drawn[i]) * f
            }
        }
    }

    /// Warps a cycle position: below 1 starts slowly and speeds up, above 1 the opposite.
    pub fn warp(&self, u: f32) -> f32 {
        if (self.warp - 1.0).abs() < 1e-3 { u } else { u.clamp(0.0, 1.0).powf(1.0 / self.warp.max(0.01)) }
    }
}

/// A small random number generator (xorshift), -1..1.
#[derive(Debug, Clone, Copy)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    pub fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// The running state of one LFO/sequencer.
#[derive(Debug, Clone, Copy)]
pub struct LfoState {
    /// Position in cycles since the last reset.
    pos: f64,
    cycle: i64,
    rand: [f32; 2],
    rng: Rng,
    out: f32,
    /// The last cycle position, for the editor's playhead.
    pub u: f32,
}

impl LfoState {
    pub fn new(seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let rand = [rng.next(), rng.next()];
        Self { pos: 0.0, cycle: 0, rand, rng, out: 0.0, u: 0.0 }
    }

    pub fn reset(&mut self) {
        self.pos = 0.0;
        self.cycle = 0;
        self.rand = [self.rand[1], self.rng.next()];
    }

    /// Advances `dt` seconds and returns the modulator's value. `beats` is the host's
    /// position when the transport runs (for Synced).
    pub fn advance(&mut self, s: &LfoSettings, dt: f32, beats: Option<f64>) -> f32 {
        if s.mode != PlayMode::Hold {
            self.pos += dt as f64 / s.cycle_s();
        }
        if s.trigger == Trigger::Synced {
            if let Some(b) = beats {
                self.pos = b / s.cycle_beats();
            }
        }
        let x = match s.mode {
            PlayMode::OneShot => self.pos.min(0.999_999),
            PlayMode::Seesaw => {
                let y = self.pos.rem_euclid(2.0);
                if y < 1.0 { y } else { 2.0 - y }
            }
            _ => self.pos.rem_euclid(1.0),
        };
        let cycle = self.pos.floor() as i64;
        if cycle != self.cycle {
            self.cycle = cycle;
            self.rand = [self.rand[1], self.rng.next()];
        }
        let u = s.warp((x as f32 + s.phase).rem_euclid(1.0));
        self.u = u;
        let target = s.value_at(u, self.rand);
        let coef = 1.0 - (-dt / s.smooth_s.max(1e-4)).exp();
        self.out += (target - self.out) * coef;
        self.out * s.level
    }
}

/// All modulator settings for a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModSettings {
    pub lfo: [LfoSettings; LFOS],
    pub a2: AdsrShape,
    pub am_attack_s: f32,
    pub am_release_s: f32,
    pub am_level: f32,
    pub pt_smooth_s: f32,
    pub pt_offset: f32,
    pub pt_level: f32,
    pub sp_mode: SpreadMode,
    pub sp_trigger: SpreadTrigger,
    /// 0..1
    pub sp_spread: f32,
    pub sp_level: f32,
}

impl Default for ModSettings {
    fn default() -> Self {
        Self {
            lfo: [LfoSettings::default(); LFOS],
            a2: AdsrShape { attack: 100.0, decay: 400.0, sustain: 0.5, release: 400.0, curves: [1.0; 3] },
            am_attack_s: 0.01,
            am_release_s: 0.15,
            am_level: 1.0,
            pt_smooth_s: 0.02,
            pt_offset: 0.0,
            pt_level: 1.0,
            sp_mode: SpreadMode::Outward,
            sp_trigger: SpreadTrigger::Poly,
            sp_spread: 1.0,
            sp_level: 1.0,
        }
    }
}

/// Spreader positions by note order: Outward starts in the middle and moves out, Inward the
/// opposite.
pub const OUTWARD: [f32; 8] = [0.0, 0.5, -0.5, 1.0, -1.0, 0.75, -0.75, 0.25];
pub const INWARD: [f32; 8] = [1.0, -1.0, 0.75, -0.75, 0.5, -0.5, 0.25, 0.0];

/// The spreader's raw value (before spread and level) for the `k`th note.
pub fn spread_value(mode: SpreadMode, k: usize, rng: &mut Rng) -> f32 {
    match mode {
        SpreadMode::Outward => OUTWARD[k % 8],
        SpreadMode::Inward => INWARD[k % 8],
        SpreadMode::Random => rng.next(),
    }
}

/// Per-voice modulator state: what differs from note to note.
#[derive(Debug, Clone, Copy)]
pub struct VoiceMods {
    /// LFOs in Poly trigger mode.
    pub lfo: [LfoState; LFOS],
    pub lfo_out: [f32; LFOS],
    pub a2: Adsr,
    pub a2_out: f32,
    /// Velocity 0..1.
    pub velocity: f32,
    pub note: i32,
    /// The spreader's raw value.
    pub sp: f32,
}

impl VoiceMods {
    pub fn new(seed: u32) -> Self {
        Self {
            lfo: std::array::from_fn(|i| LfoState::new(seed.wrapping_mul(31).wrapping_add(i as u32 * 7919 + 1))),
            lfo_out: [0.0; LFOS],
            a2: Adsr::default(),
            a2_out: 0.0,
            velocity: 0.0,
            note: 60,
            sp: 0.0,
        }
    }

    /// A new note starts on this voice.
    pub fn start(&mut self, note: i32, velocity: f32) {
        self.note = note;
        self.velocity = velocity;
        self.a2.gate_on();
        for l in &mut self.lfo {
            l.reset();
        }
    }
}

/// The plugin-wide modulator state.
pub struct Modulators {
    pub settings: ModSettings,
    pub lfo: [LfoState; LFOS],
    pub lfo_out: [f32; LFOS],
    pub a1: Adsr,
    pub a1_out: f32,
    pub a2: Adsr,
    pub a2_out: f32,
    am_env: f32,
    pub am_out: f32,
    pt: Option<f32>,
    pub pt_out: f32,
    pub pitch_wheel: f32,
    pub mod_wheel: f32,
    pub aftertouch: f32,
    pub last_velocity: f32,
    pub last_note: i32,
    pub rng: Rng,
}

impl Default for Modulators {
    fn default() -> Self {
        Self::new()
    }
}

impl Modulators {
    pub fn new() -> Self {
        Self {
            settings: ModSettings::default(),
            lfo: std::array::from_fn(|i| LfoState::new(1234 + i as u32 * 101)),
            lfo_out: [0.0; LFOS],
            a1: Adsr::default(),
            a1_out: 0.0,
            a2: Adsr::default(),
            a2_out: 0.0,
            am_env: 0.0,
            am_out: 0.0,
            pt: None,
            pt_out: 0.0,
            pitch_wheel: 0.0,
            mod_wheel: 0.0,
            aftertouch: 0.0,
            last_velocity: 0.0,
            last_note: 60,
            rng: Rng::new(987_654_321),
        }
    }

    pub fn reset(&mut self) {
        let settings = self.settings;
        *self = Self::new();
        self.settings = settings;
    }

    /// Follows the input's amplitude (every sample).
    #[inline]
    pub fn follow(&mut self, x: f32, sr: f32) {
        let s = &self.settings;
        let a = x.abs();
        let t = if a > self.am_env { s.am_attack_s } else { s.am_release_s };
        self.am_env += (a - self.am_env) * (1.0 - (-1.0 / (t.max(1e-4) * sr)).exp());
    }

    /// A note started. `others` is whether other notes were already playing.
    pub fn note_started(&mut self, note: i32, velocity: f32, others: bool) {
        self.last_note = note;
        self.last_velocity = velocity;
        self.a1.gate_on();
        self.a2.gate_on();
        for (l, s) in self.lfo.iter_mut().zip(&self.settings.lfo) {
            let reset = match s.trigger {
                Trigger::Retrigger | Trigger::Poly => true,
                Trigger::Legato => !others,
                Trigger::Synced | Trigger::Free => false,
            };
            if reset {
                l.reset();
            }
        }
    }

    /// All notes have ended.
    pub fn notes_ended(&mut self) {
        self.a1.gate_off();
        self.a2.gate_off();
    }

    /// Advances the shared modulators by one tick.
    pub fn tick(&mut self, dt: f32, sr: f32, a1: &AdsrShape, detected: Option<f32>, beats: Option<f64>) {
        let s = self.settings;
        for i in 0..LFOS {
            self.lfo_out[i] = self.lfo[i].advance(&s.lfo[i], dt, beats);
        }
        let n = dt * sr;
        self.a1_out = self.a1.next(a1, sr, n);
        self.a2_out = self.a2.next(&s.a2, sr, n);
        let db = 20.0 * (self.am_env + 1e-9).log10();
        self.am_out = ((db + 60.0) / 60.0).clamp(0.0, 1.0) * s.am_level;
        if let Some(d) = detected {
            let coef = 1.0 - (-dt / s.pt_smooth_s.max(1e-4)).exp();
            let p = self.pt.get_or_insert(d);
            *p += (d - *p) * coef;
        }
        self.pt_out = ((self.pt.unwrap_or(60.0) - 60.0) / PITCH_SPAN + s.pt_offset) * s.pt_level;
    }

    /// Advances a voice's own modulators (Poly LFOs and ADSR 2) by one tick.
    pub fn tick_voice(&self, v: &mut VoiceMods, dt: f32, sr: f32, beats: Option<f64>) {
        let s = &self.settings;
        for i in 0..LFOS {
            if s.lfo[i].trigger == Trigger::Poly {
                v.lfo_out[i] = v.lfo[i].advance(&s.lfo[i], dt, beats);
            }
        }
        v.a2_out = v.a2.next(&s.a2, sr, dt * sr);
    }

    /// A source's value for a voice. `voice` is the note harmony's own state (None for fixed
    /// harmonies, which use the shared modulators); `a1` is the note's ADSR 1 level. `sp` is
    /// the spreader value of fixed harmonies.
    pub fn value(&self, source: ModSource, voice: Option<(&VoiceMods, f32)>, sp: f32) -> f32 {
        let s = &self.settings;
        let lfo = |i: usize| match voice {
            Some((v, _)) if s.lfo[i].trigger == Trigger::Poly => v.lfo_out[i],
            _ => self.lfo_out[i],
        };
        match source {
            ModSource::None => 0.0,
            ModSource::M1 => lfo(0),
            ModSource::M2 => lfo(1),
            ModSource::M3 => lfo(2),
            ModSource::M4 => lfo(3),
            ModSource::A1 => voice.map_or(self.a1_out, |(_, a1)| a1),
            ModSource::A2 => voice.map_or(self.a2_out, |(v, _)| v.a2_out),
            ModSource::Am => self.am_out,
            ModSource::Pt => self.pt_out,
            ModSource::Sp => voice.map_or(sp, |(v, _)| v.sp) * s.sp_spread * s.sp_level,
            ModSource::Velocity => voice.map_or(self.last_velocity, |(v, _)| v.velocity),
            ModSource::Keyboard => ((voice.map_or(self.last_note, |(v, _)| v.note) - 60) as f32 / PITCH_SPAN).clamp(-1.0, 1.0),
            ModSource::PitchWheel => self.pitch_wheel,
            ModSource::ModWheel => self.mod_wheel,
            ModSource::AfterTouch => self.aftertouch,
        }
    }

    /// The summed modulation of a control's slots.
    pub fn sum(&self, slots: &Slots, voice: Option<(&VoiceMods, f32)>, sp: f32) -> f32 {
        slots.iter().filter(|s| s.source != ModSource::None && s.depth != 0.0).map(|s| s.depth * self.value(s.source, voice, sp)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lfo_runs_at_its_rate() {
        let s = LfoSettings { period_s: 0.25, smooth_s: 1e-4, ..LfoSettings::default() };
        let mut l = LfoState::new(1);
        let dt = 0.001;
        // Count rising zero crossings over one second: four cycles
        let mut last = 0.0;
        let mut crossings = 0;
        for _ in 0..1000 {
            let v = l.advance(&s, dt, None);
            if last < 0.0 && v >= 0.0 {
                crossings += 1;
            }
            last = v;
        }
        assert!((3..=5).contains(&crossings), "{crossings}");
    }

    #[test]
    fn sequencer_steps_are_semitones() {
        let mut seq = [0.0; STEPS];
        seq[0] = 12.0;
        seq[1] = -7.0;
        let s = LfoSettings { kind: LfoKind::Seq, steps: 2, seq, ..LfoSettings::default() };
        assert_eq!(s.value_at(0.1, [0.0; 2]) * PITCH_SPAN, 12.0);
        assert_eq!(s.value_at(0.6, [0.0; 2]) * PITCH_SPAN, -7.0);
    }

    #[test]
    fn one_shot_stops_and_hold_stays() {
        let s = LfoSettings { shape: LfoShape::SawUp, mode: PlayMode::OneShot, period_s: 0.1, smooth_s: 1e-4, ..LfoSettings::default() };
        let mut l = LfoState::new(1);
        for _ in 0..500 {
            l.advance(&s, 0.001, None);
        }
        assert!(l.advance(&s, 0.001, None) > 0.99);
        let hold = LfoSettings { mode: PlayMode::Hold, phase: 0.25, ..LfoSettings::default() };
        let mut l = LfoState::new(1);
        for _ in 0..500 {
            l.advance(&hold, 0.001, None);
        }
        assert!((l.advance(&hold, 0.001, None) - 1.0).abs() < 0.01);
    }

    #[test]
    fn synced_follows_the_host() {
        let s = LfoSettings { shape: LfoShape::SawUp, trigger: Trigger::Synced, period_beats: 4.0, smooth_s: 1e-4, ..LfoSettings::default() };
        let mut l = LfoState::new(1);
        // Beat 2 of a one-bar cycle is halfway: the saw is at 0
        let v = l.advance(&s, 0.001, Some(2.0));
        assert!(v.abs() < 0.01, "{v}");
    }

    #[test]
    fn warp_keeps_the_ends() {
        let s = LfoSettings { warp: 4.0, ..LfoSettings::default() };
        assert!(s.warp(0.0).abs() < 1e-6 && (s.warp(1.0) - 1.0).abs() < 1e-6);
        assert!(s.warp(0.25) > 0.5);
    }
}
