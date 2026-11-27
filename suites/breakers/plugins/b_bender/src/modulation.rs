//! The modulators: M1 and M2 (LFO or step sequencer), AM (the voice's amplitude) and PT (the
//! voice's pitch).
//!
//! Every source gives a value around -1..1 (the amplitude 0..level). A control's modulation is
//! the sum of its slots' values times their depths. On Pitch and Formant 100 % moves 12
//! semitones per unit of the source, so a sequencer step of +7 at 100 % is a fifth; on every
//! other control 100 % sweeps half the control's range each way.

use crate::params::{LfoKind, LfoShape, ModSource, Trigger, DRAW_POINTS, LFOS, MOD_SLOTS, STEPS};

/// Samples between modulation updates.
pub const MOD_TICK: usize = 16;
/// Semitones per unit of modulation on Pitch and Formant at 100 %.
pub const SEMITONE_SPAN: f32 = 12.0;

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
    pub steps: usize,
    /// Step values in semitones (-24..24).
    pub seq: [f32; STEPS],
    pub drawn: [f32; DRAW_POINTS],
    /// Seconds per cycle (LFO) or per step (sequencer).
    pub period_s: f32,
    /// The same in beats, when synced to the host.
    pub period_beats: Option<f64>,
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
            steps: 8,
            seq: [0.0; STEPS],
            drawn: [0.0; DRAW_POINTS],
            period_s: 0.5,
            period_beats: None,
            phase: 0.0,
            warp: 1.0,
            smooth_s: 0.005,
            level: 1.0,
        }
    }
}

impl LfoSettings {
    fn steps(&self) -> f64 {
        if self.kind == LfoKind::Seq { self.steps.max(1) as f64 } else { 1.0 }
    }

    /// The (unsmoothed, unscaled) value at cycle position `u` (0..1). `rand` are the random
    /// values at the start and end of the cycle.
    pub fn value_at(&self, u: f32, rand: [f32; 2]) -> f32 {
        if self.kind == LfoKind::Seq {
            let steps = self.steps.clamp(1, STEPS);
            let i = ((u * steps as f32) as usize).min(steps - 1);
            return self.seq[i] / SEMITONE_SPAN;
        }
        shape_value(self.shape, u, rand, &self.drawn)
    }

    /// Warps a cycle position: below 1 starts slowly and speeds up, above 1 the opposite.
    pub fn warp(&self, u: f32) -> f32 {
        if (self.warp - 1.0).abs() < 1e-3 { u } else { u.clamp(0.0, 1.0).powf(1.0 / self.warp.max(0.01)) }
    }
}

/// A shape's value at cycle position `u` (0..1).
pub fn shape_value(shape: LfoShape, u: f32, rand: [f32; 2], drawn: &[f32; DRAW_POINTS]) -> f32 {
    use std::f32::consts::{PI, TAU};
    match shape {
        LfoShape::None => 0.0,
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
        LfoShape::Stairs => ((u * 4.0).floor().min(3.0) / 3.0) * 2.0 - 1.0,
        LfoShape::Bounce => 2.0 * (PI * u).sin().abs() - 1.0,
        LfoShape::RampHold => if u < 0.5 { 4.0 * u - 1.0 } else { 1.0 },
        LfoShape::SampleHold => rand[1],
        LfoShape::SmoothRandom => rand[0] + (rand[1] - rand[0]) * (0.5 - 0.5 * (PI * u).cos()),
        LfoShape::Drawn => {
            let x = u * DRAW_POINTS as f32;
            let i = (x as usize).min(DRAW_POINTS - 1);
            let f = x - i as f32;
            drawn[i] + (drawn[(i + 1) % DRAW_POINTS] - drawn[i]) * f
        }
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

    /// Advances `dt` seconds and returns the modulator's value. `beats` is the host's position
    /// while the transport runs: a synced modulator follows it.
    pub fn advance(&mut self, s: &LfoSettings, dt: f32, beats: Option<f64>) -> f32 {
        let steps = s.steps();
        match (s.period_beats, beats) {
            (Some(pb), Some(b)) => self.pos = b / (pb.max(1e-6) * steps),
            _ => self.pos += dt as f64 / (s.period_s.max(1e-3) as f64 * steps),
        }
        let cycle = self.pos.floor() as i64;
        if cycle != self.cycle {
            self.cycle = cycle;
            self.rand = [self.rand[1], self.rng.next()];
        }
        let u = s.warp((self.pos.rem_euclid(1.0) as f32 + s.phase).rem_euclid(1.0));
        self.u = u;
        let target = s.value_at(u, self.rand);
        let coef = 1.0 - (-dt / s.smooth_s.max(1e-4)).exp();
        self.out += (target - self.out) * coef;
        self.out * s.level
    }
}

/// The modulators' own settings for a tick, after their own modulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModSettings {
    pub lfo: [LfoSettings; LFOS],
    pub am_attack_s: f32,
    pub am_release_s: f32,
    pub am_level: f32,
    pub pt_smooth_s: f32,
    pub pt_offset: f32,
    pub pt_level: f32,
}

impl Default for ModSettings {
    fn default() -> Self {
        Self { lfo: [LfoSettings::default(); LFOS], am_attack_s: 0.01, am_release_s: 0.15, am_level: 1.0, pt_smooth_s: 0.02, pt_offset: 0.0, pt_level: 1.0 }
    }
}

/// The modulators' running state.
pub struct Modulators {
    pub lfo: [LfoState; LFOS],
    pub lfo_out: [f32; LFOS],
    am_env: f32,
    pub am_out: f32,
    pt: Option<f32>,
    pub pt_out: f32,
}

impl Default for Modulators {
    fn default() -> Self {
        Self::new()
    }
}

impl Modulators {
    pub fn new() -> Self {
        Self { lfo: std::array::from_fn(|i| LfoState::new(1234 + i as u32 * 101)), lfo_out: [0.0; LFOS], am_env: 0.0, am_out: 0.0, pt: None, pt_out: 0.0 }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Follows the input's amplitude (every sample).
    #[inline]
    pub fn follow(&mut self, x: f32, attack_s: f32, release_s: f32, sr: f32) {
        let a = x.abs();
        let t = if a > self.am_env { attack_s } else { release_s };
        self.am_env += (a - self.am_env) * (1.0 - (-1.0 / (t.max(1e-4) * sr)).exp());
    }

    /// The voice started after a pause: retriggered modulators start their cycle again.
    pub fn voice_started(&mut self, s: &ModSettings) {
        for (l, ls) in self.lfo.iter_mut().zip(&s.lfo) {
            if ls.trigger == Trigger::Retrigger {
                l.reset();
            }
        }
    }

    /// Advances every modulator by one tick. `detected` is the voice's pitch (MIDI note).
    pub fn tick(&mut self, s: &ModSettings, dt: f32, detected: Option<f32>, beats: Option<f64>) {
        for i in 0..LFOS {
            self.lfo_out[i] = self.lfo[i].advance(&s.lfo[i], dt, beats);
        }
        let db = 20.0 * (self.am_env + 1e-9).log10();
        self.am_out = ((db + 60.0) / 60.0).clamp(0.0, 1.0) * s.am_level;
        if let Some(d) = detected {
            let coef = 1.0 - (-dt / s.pt_smooth_s.max(1e-4)).exp();
            let p = self.pt.get_or_insert(d);
            *p += (d - *p) * coef;
        }
        // C3 (MIDI 60) is 0, two octaves either way full scale
        self.pt_out = ((self.pt.unwrap_or(60.0) - 60.0) / 24.0 + s.pt_offset) * s.pt_level;
    }

    pub fn value(&self, source: ModSource) -> f32 {
        match source {
            ModSource::None => 0.0,
            ModSource::M1 => self.lfo_out[0],
            ModSource::M2 => self.lfo_out[1],
            ModSource::Am => self.am_out,
            ModSource::Pt => self.pt_out,
        }
    }

    /// The summed modulation of a control's slots.
    pub fn sum(&self, slots: &Slots) -> f32 {
        slots.iter().filter(|s| s.source != ModSource::None && s.depth != 0.0).map(|s| s.depth * self.value(s.source)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lfo_runs_at_its_rate() {
        let s = LfoSettings { period_s: 0.25, smooth_s: 1e-4, ..LfoSettings::default() };
        let mut l = LfoState::new(1);
        let mut last = 0.0;
        let mut crossings = 0;
        for _ in 0..1000 {
            let v = l.advance(&s, 0.001, None);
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
        assert_eq!(s.value_at(0.1, [0.0; 2]) * SEMITONE_SPAN, 12.0);
        assert_eq!(s.value_at(0.6, [0.0; 2]) * SEMITONE_SPAN, -7.0);
    }

    #[test]
    fn synced_follows_the_host() {
        let s = LfoSettings { shape: LfoShape::SawUp, period_beats: Some(4.0), smooth_s: 1e-4, ..LfoSettings::default() };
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

    #[test]
    fn shapes_stay_in_range() {
        let drawn = [0.3; DRAW_POINTS];
        for shape in [LfoShape::Sine, LfoShape::Triangle, LfoShape::SawUp, LfoShape::SawDown, LfoShape::Square, LfoShape::Pulse, LfoShape::Stairs, LfoShape::Bounce, LfoShape::RampHold, LfoShape::Drawn] {
            for k in 0..=100 {
                let v = shape_value(shape, k as f32 / 100.0, [0.0; 2], &drawn);
                assert!((-1.0..=1.0).contains(&v), "{shape:?} {v}");
            }
        }
    }
}
