//! Notes: the generator that turns the singing into notes, and the ADSR envelope.

use crate::music::Scale;

/// Turns the detected pitch into a stream of notes. A new note starts when the voice starts,
/// or when the pitch has stayed further than the tolerance (in cents) from the current note
/// for longer than the tolerance time.
#[derive(Debug, Clone, Default)]
pub struct NoteGenerator {
    note: Option<i32>,
    away_s: f32,
    silent_s: f32,
    /// A note about to start: its pitch and how long the voice has held it.
    onset: Option<(f32, f32)>,
}

/// How long a new voice has to hold its pitch before it starts a note (so breaths and
/// consonants don't trigger chords).
const ONSET_S: f32 = 0.02;

impl NoteGenerator {
    pub fn note(&self) -> Option<i32> {
        self.note
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feeds one detection (MIDI pitch, or None when unvoiced). `tolerance_cents` None is
    /// "Off" (only the note boundary counts).
    pub fn update(&mut self, pitch: Option<f32>, tolerance_cents: Option<f32>, tolerance_s: f32, hop_s: f32, scale: Option<&Scale>) {
        let snap = |p: f32| {
            let n = p.round() as i32;
            scale.map_or(n, |s| s.correct_note(n))
        };
        match pitch {
            None => {
                self.silent_s += hop_s;
                self.away_s = 0.0;
                self.onset = None;
                // Short gaps (consonants) keep the note
                if self.silent_s > 0.08 {
                    self.note = None;
                }
            }
            Some(p) => {
                self.silent_s = 0.0;
                match self.note {
                    None => match self.onset {
                        Some((q, held)) if (p - q).abs() < 0.5 => {
                            let held = held + hop_s;
                            if held >= ONSET_S {
                                self.note = Some(snap(p));
                                self.onset = None;
                            } else {
                                self.onset = Some((q, held));
                            }
                        }
                        _ => self.onset = Some((p, 0.0)),
                    },
                    Some(n) => {
                        let away = (p - n as f32).abs() * 100.0;
                        if away > tolerance_cents.unwrap_or(50.0) {
                            self.away_s += hop_s;
                            if self.away_s >= tolerance_s {
                                self.note = Some(snap(p));
                                self.away_s = 0.0;
                            }
                        } else {
                            self.away_s = 0.0;
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// ADSR settings: times in ms, sustain 0..1, and the attack, decay and release curves (1 is
/// linear, below 1 exponential, above 1 logarithmic).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdsrShape {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub curves: [f32; 3],
}

impl Default for AdsrShape {
    fn default() -> Self {
        Self { attack: 10.0, decay: 200.0, sustain: 1.0, release: 250.0, curves: [1.0; 3] }
    }
}

/// Shapes a stage's progress `t` (0..1). Rising stages start slowly with curves below 1 and
/// quickly above 1; falling stages (`1 - t` going in) the other way round, so "exponential"
/// falls quickly at first.
#[inline]
fn bend(t: f32, curve: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if (curve - 1.0).abs() < 1e-3 { t } else { t.powf(1.0 / curve) }
}

/// An ADSR envelope with curves.
#[derive(Debug, Clone, Copy)]
pub struct Adsr {
    stage: Stage,
    level: f32,
    /// Progress through the current stage (0..1).
    t: f32,
    /// The level when the stage began.
    from: f32,
}

impl Default for Adsr {
    fn default() -> Self {
        Self { stage: Stage::Idle, level: 0.0, t: 0.0, from: 0.0 }
    }
}

impl Adsr {
    /// Starts (or restarts, from the current level) the attack.
    pub fn gate_on(&mut self) {
        self.stage = Stage::Attack;
        self.t = 0.0;
        self.from = self.level;
    }

    pub fn gate_off(&mut self) {
        if self.stage != Stage::Idle && self.stage != Stage::Release {
            self.stage = Stage::Release;
            self.t = 0.0;
            self.from = self.level;
        }
    }

    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    pub fn is_releasing(&self) -> bool {
        self.stage == Stage::Release
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// Advances `samples` samples.
    #[inline]
    pub fn next(&mut self, s: &AdsrShape, sample_rate: f32, samples: f32) -> f32 {
        let step = |ms: f32| samples / (ms.max(0.1) * 0.001 * sample_rate);
        let sustain = s.sustain.clamp(0.0, 1.0);
        match self.stage {
            Stage::Idle => self.level = 0.0,
            Stage::Attack => {
                self.t += step(s.attack);
                self.level = self.from + (1.0 - self.from) * bend(self.t, s.curves[0]);
                if self.t >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                    self.t = 0.0;
                }
            }
            Stage::Decay => {
                self.t += step(s.decay);
                self.level = sustain + (1.0 - sustain) * bend(1.0 - self.t, s.curves[1]);
                if self.t >= 1.0 {
                    self.level = sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => self.level = sustain,
            Stage::Release => {
                self.t += step(s.release);
                self.level = self.from * bend(1.0 - self.t, s.curves[2]);
                if self.t >= 1.0 {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_waits_for_the_tolerance() {
        let mut g = NoteGenerator::default();
        let hop = 0.01;
        // A note starts once the voice has held its pitch for 20 ms
        g.update(Some(60.1), Some(50.0), 0.1, hop, None);
        g.update(Some(60.0), Some(50.0), 0.1, hop, None);
        assert_eq!(g.note(), None);
        g.update(Some(60.1), Some(50.0), 0.1, hop, None);
        assert_eq!(g.note(), Some(60));
        // Vibrato within 50 cents keeps the note
        for k in 0..20 {
            g.update(Some(60.0 + 0.3 * (k as f32).sin()), Some(50.0), 0.1, hop, None);
        }
        assert_eq!(g.note(), Some(60));
        // A real move to 62 needs 100 ms
        for _ in 0..5 {
            g.update(Some(62.0), Some(50.0), 0.1, hop, None);
        }
        assert_eq!(g.note(), Some(60));
        for _ in 0..6 {
            g.update(Some(62.0), Some(50.0), 0.1, hop, None);
        }
        assert_eq!(g.note(), Some(62));
        // Silence ends the note, short gaps don't
        for _ in 0..5 {
            g.update(None, Some(50.0), 0.1, hop, None);
        }
        assert_eq!(g.note(), Some(62));
        for _ in 0..10 {
            g.update(None, Some(50.0), 0.1, hop, None);
        }
        assert_eq!(g.note(), None);
    }

    #[test]
    fn generated_notes_follow_the_scale() {
        let mut g = NoteGenerator::default();
        let c_major = Scale::preset(0, 0);
        for _ in 0..3 {
            g.update(Some(61.0), Some(50.0), 0.05, 0.01, Some(&c_major));
        }
        assert_eq!(g.note(), Some(62));
    }

    #[test]
    fn adsr_shape() {
        let mut e = Adsr::default();
        e.gate_on();
        let sr = 1000.0;
        let s = AdsrShape { attack: 10.0, decay: 100.0, sustain: 0.5, release: 50.0, curves: [1.0; 3] };
        for _ in 0..10 {
            e.next(&s, sr, 1.0);
        }
        assert!((e.level() - 1.0).abs() < 1e-3);
        for _ in 0..200 {
            e.next(&s, sr, 1.0);
        }
        assert!((e.level() - 0.5).abs() < 1e-3);
        e.gate_off();
        for _ in 0..60 {
            e.next(&s, sr, 1.0);
        }
        assert!(e.is_idle());
    }

    #[test]
    fn adsr_curves() {
        let sr = 1000.0;
        let level_after = |curves: [f32; 3], ms: usize| {
            let mut e = Adsr::default();
            e.gate_on();
            let s = AdsrShape { attack: 100.0, curves, ..AdsrShape::default() };
            for _ in 0..ms {
                e.next(&s, sr, 1.0);
            }
            e.level()
        };
        // Halfway through the attack: linear is at half, logarithmic ahead, exponential behind
        assert!((level_after([1.0; 3], 50) - 0.5).abs() < 0.02);
        assert!(level_after([4.0, 1.0, 1.0], 50) > 0.75);
        assert!(level_after([0.25, 1.0, 1.0], 50) < 0.1);
    }
}
