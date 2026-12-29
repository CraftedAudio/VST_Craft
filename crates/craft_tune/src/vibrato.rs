//! Vibrato: telling it apart from note changes in a sung pitch line, and generating it.
//!
//! [`VibratoAnalyzer`] follows the note being sung (the *center*) under the pitch line. Pitch
//! movement around the center counts as vibrato; a move that goes too far, or stays away too
//! long, is a new note, and the center chases it quickly. The threshold decides how much
//! movement counts as vibrato: **Wide** keeps wide vibratos intact, **Narrow** treats smaller
//! moves as note changes so slides and scoops keep their shape.
//!
//! The center is two cascaded one-pole smoothers (less ripple from the vibrato for the same
//! lag than one), and the vibrato share fades out while the center chases, so a note change is
//! never scaled as if it were vibrato.
//!
//! [`VibratoGen`] makes a synthetic vibrato (pitch, loudness and brightness at once) that starts
//! a while into each note and fades in.

/// How much pitch movement counts as vibrato.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Threshold {
    Narrow,
    #[default]
    Wide,
}

struct Limits {
    /// The center chases at once beyond this (semitones)...
    far: f32,
    /// ...or after `wait_s` beyond this.
    near: f32,
    wait_s: f32,
    /// Chasing ends within this of the pitch.
    done: f32,
    /// Time constant of each smoother within a note, and while chasing (seconds).
    slow_s: f32,
    fast_s: f32,
}

impl Threshold {
    fn limits(self) -> Limits {
        match self {
            Threshold::Wide => Limits { far: 1.1, near: 0.65, wait_s: 0.11, done: 0.08, slow_s: 0.09, fast_s: 0.012 },
            Threshold::Narrow => Limits { far: 0.6, near: 0.35, wait_s: 0.06, done: 0.06, slow_s: 0.06, fast_s: 0.01 },
        }
    }
}

/// One analysis step's result.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VibratoState {
    /// The note being sung (MIDI, fractional).
    pub center: f32,
    /// The vibrato part of the pitch (semitones around the center); zero during note changes.
    pub vibrato: f32,
    /// Detected vibrato depth: the recent peak swing (cents).
    pub depth_cents: f32,
    /// The center is chasing a new note.
    pub chasing: bool,
}

pub struct VibratoAnalyzer {
    threshold: Threshold,
    voiced: bool,
    stage: f32,
    center: f32,
    chasing: bool,
    away_s: f32,
    /// 0..1: how much of `pitch - center` counts as vibrato.
    weight: f32,
    depth: f32,
    /// The previous step's pitch.
    last: f32,
    /// Where the pitch has stayed (within [`STEADY_SEMIS`]) and for how long.
    steady_at: f32,
    steady_s: f32,
}

/// A pitch change this large within one step is a leap to a new note (semitones).
const LEAP_SEMIS: f32 = 1.0;
/// Away from the center and still (within `STEADY_SEMIS`) this long, the pitch is on a new note
/// (seconds): longer than a wide vibrato stays at the end of its swing.
const STEADY_S: f32 = 0.04;
const STEADY_SEMIS: f32 = 0.15;

impl Default for VibratoAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl VibratoAnalyzer {
    pub fn new() -> Self {
        Self { threshold: Threshold::Wide, voiced: false, stage: 0.0, center: 0.0, chasing: false, away_s: 0.0, weight: 0.0, depth: 0.0, last: 0.0, steady_at: 0.0, steady_s: 0.0 }
    }

    pub fn set_threshold(&mut self, t: Threshold) {
        self.threshold = t;
    }

    pub fn reset(&mut self) {
        let t = self.threshold;
        *self = Self::new();
        self.threshold = t;
    }

    /// One step of `dt` seconds with the voice's pitch (MIDI), or None when unvoiced.
    pub fn step(&mut self, pitch: Option<f32>, dt: f32) -> VibratoState {
        let lim = self.threshold.limits();
        let Some(p) = pitch else {
            self.voiced = false;
            self.weight = 0.0;
            self.depth *= (-dt / 0.3).exp();
            return VibratoState { center: self.center, vibrato: 0.0, depth_cents: self.depth, chasing: false };
        };
        if !self.voiced {
            self.voiced = true;
            self.last = p;
            self.stage = p;
            self.center = p;
            self.chasing = false;
            self.away_s = 0.0;
            self.weight = 0.0;
        }
        // A leap within one step is a new note, never vibrato (which moves a few cents per
        // step): the center lands on it at once
        if (p - self.last).abs() > LEAP_SEMIS {
            self.stage = p;
            self.center = p;
            self.away_s = 0.0;
            self.weight = 0.0;
        }
        self.last = p;
        if (p - self.steady_at).abs() < STEADY_SEMIS {
            self.steady_s += dt;
        } else {
            self.steady_at = p;
            self.steady_s = 0.0;
        }
        let d = (p - self.center).abs();
        let was_chasing = self.chasing;
        if d > lim.far {
            self.chasing = true;
        } else if d > lim.near {
            self.away_s += dt;
            // A new note sits still; a vibrato only pauses at the top of its swing
            self.chasing |= self.away_s >= lim.wait_s || (self.steady_s >= STEADY_S && self.away_s >= STEADY_S);
        } else {
            self.away_s = 0.0;
        }
        if self.chasing && d < lim.done {
            self.chasing = false;
            self.away_s = 0.0;
        }
        let tau = if self.chasing { lim.fast_s } else { lim.slow_s };
        let a = 1.0 - (-dt / tau).exp();
        self.stage += (p - self.stage) * a;
        self.center += (self.stage - self.center) * a;
        // The vibrato share drops out as soon as a note change starts, and fades back in after
        if self.chasing && !was_chasing {
            self.weight = 0.0;
        } else {
            let target = if self.chasing { 0.0 } else { 1.0 };
            self.weight += (target - self.weight) * (1.0 - (-dt / 0.04).exp());
        }
        let vibrato = (p - self.center) * self.weight;
        let swing = vibrato.abs() * 100.0;
        self.depth = swing.max(self.depth * (-dt / 0.3).exp());
        VibratoState { center: self.center, vibrato, depth_cents: self.depth, chasing: self.chasing }
    }
}

/// Generated vibrato shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Sine,
    Square,
    Saw,
    Triangle,
    /// A falling ramp (the mirror of `Saw`).
    SawDown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GenSettings {
    pub on: bool,
    pub rate_hz: f32,
    pub shape: Shape,
    pub delay_s: f32,
    pub attack_s: f32,
    /// Random change of each cycle's length (seconds, either way).
    pub variation_s: f32,
    pub pitch_cents: f32,
    pub amp_db: f32,
    pub timbre_db: f32,
    /// Formant movement each cycle (semitones either way).
    pub formant_semis: f32,
    /// Random change of rate and depth from note to note (0..1).
    pub note_variation: f32,
}

impl Default for GenSettings {
    fn default() -> Self {
        Self { on: false, rate_hz: 5.5, shape: Shape::Sine, delay_s: 0.5, attack_s: 0.5, variation_s: 0.01, pitch_cents: 18.0, amp_db: 0.3, timbre_db: 4.2, formant_semis: 0.0, note_variation: 0.0 }
    }
}

/// The waveform at cycle position `u` (0..1), -1..1. Square and saw are slightly rounded so the
/// pitch never jumps (which would click).
pub fn shape_value(shape: Shape, u: f32) -> f32 {
    let u = u.rem_euclid(1.0);
    match shape {
        Shape::Sine => (std::f32::consts::TAU * u).sin(),
        // In phase with the sine: 0, up to 1 at a quarter, down to -1 at three quarters
        Shape::Triangle => 1.0 - 4.0 * ((u + 0.25).rem_euclid(1.0) - 0.5).abs(),
        Shape::Square => {
            let s = (std::f32::consts::TAU * u).sin();
            (s * 6.0).tanh() / 6f32.tanh()
        }
        Shape::Saw => {
            // A ramp up with a short (8 % of the cycle) fall back
            if u < 0.92 {
                -1.0 + 2.0 * u / 0.92
            } else {
                1.0 - 2.0 * (u - 0.92) / 0.08
            }
        }
        Shape::SawDown => -shape_value(Shape::Saw, u),
    }
}

/// One step of generated vibrato.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GenOut {
    /// Waveform value scaled by the onset envelope (-1..1).
    pub value: f32,
    pub pitch_semis: f32,
    pub amp_db: f32,
    /// Brightness boost (dB, 0..timbre).
    pub timbre_db: f32,
    /// Formant shift (semitones).
    pub formant_semis: f32,
}

pub struct VibratoGen {
    phase: f32,
    /// This cycle's length factor (from Variation).
    stretch: f32,
    note_s: f32,
    rng: u32,
    /// This note's rate and depth factors (from the note-to-note variation).
    note_rate: f32,
    note_depth: f32,
    /// A random draw is due at the next step (a note started).
    pending_draw: bool,
}

impl Default for VibratoGen {
    fn default() -> Self {
        Self::new()
    }
}

impl VibratoGen {
    pub fn new() -> Self {
        Self { phase: 0.0, stretch: 1.0, note_s: 0.0, rng: 0x1234_5678, note_rate: 1.0, note_depth: 1.0, pending_draw: false }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.stretch = 1.0;
        self.note_s = 0.0;
        self.note_rate = 1.0;
        self.note_depth = 1.0;
    }

    /// A new note started: the delay and attack start over (the phase starts at the top of a
    /// rising cycle).
    pub fn note_on(&mut self) {
        self.note_s = 0.0;
        self.phase = 0.0;
        self.pending_draw = true;
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    pub fn step(&mut self, s: &GenSettings, dt: f32, voiced: bool) -> GenOut {
        if !s.on || !voiced {
            self.note_s = 0.0;
            return GenOut::default();
        }
        if self.pending_draw {
            self.pending_draw = false;
            let (a, b) = (self.random(), self.random());
            self.note_rate = 1.0 + 0.25 * s.note_variation * a;
            self.note_depth = 1.0 + 0.4 * s.note_variation * b;
        }
        self.note_s += dt;
        let period = 1.0 / (s.rate_hz * self.note_rate).max(0.05);
        self.phase += dt / (period * self.stretch);
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            // Variation: each cycle is up to `variation_s` longer or shorter
            let r = self.random();
            self.stretch = ((period + r * s.variation_s) / period).clamp(0.5, 1.5);
        }
        let env = if self.note_s < s.delay_s {
            0.0
        } else if s.attack_s > 1e-4 {
            ((self.note_s - s.delay_s) / s.attack_s).min(1.0)
        } else {
            1.0
        };
        let v = shape_value(s.shape, self.phase) * env * self.note_depth;
        GenOut { value: v, pitch_semis: v * s.pitch_cents / 100.0, amp_db: v * s.amp_db, timbre_db: (v * 0.5 + 0.5) * s.timbre_db * env, formant_semis: v * s.formant_semis }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.003;

    fn run(f: impl Fn(f32) -> f32, threshold: Threshold, seconds: f32) -> Vec<VibratoState> {
        let mut a = VibratoAnalyzer::new();
        a.set_threshold(threshold);
        (0..(seconds / DT) as usize).map(|i| a.step(Some(f(i as f32 * DT)), DT)).collect()
    }

    #[test]
    fn vibrato_stays_vibrato_and_the_center_holds_the_note() {
        // 60 cents wide (±0.6 semitones would be far for Narrow) 5.5 Hz vibrato on A3
        let out = run(|t| 57.0 + 0.45 * (std::f32::consts::TAU * 5.5 * t).sin(), Threshold::Wide, 2.0);
        let tail = &out[out.len() / 2..];
        let worst = tail.iter().map(|s| (s.center - 57.0).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.08, "center ripple {worst}");
        assert!(tail.iter().all(|s| !s.chasing));
        let depth = tail.last().unwrap().depth_cents;
        assert!((depth - 45.0).abs() < 8.0, "{depth}");
    }

    #[test]
    fn narrow_counts_the_same_swing_as_note_changes_less_often_than_wide_keeps_it() {
        // A wide swing (±0.7 semitones): Wide keeps it as vibrato, Narrow chases it
        let f = |t: f32| 57.0 + 0.7 * (std::f32::consts::TAU * 5.0 * t).sin();
        let wide = run(f, Threshold::Wide, 2.0);
        let narrow = run(f, Threshold::Narrow, 2.0);
        let chased = |v: &[VibratoState]| v[v.len() / 2..].iter().filter(|s| s.chasing).count();
        assert!(chased(&wide) == 0, "{}", chased(&wide));
        assert!(chased(&narrow) > 0);
    }

    #[test]
    fn a_note_change_is_followed_and_not_counted_as_vibrato() {
        let out = run(|t| if t < 0.5 { 57.0 } else { 60.0 }, Threshold::Wide, 1.0);
        let after = &out[(0.62 / DT) as usize..];
        assert!(after.iter().all(|s| (s.center - 60.0).abs() < 0.1), "{:?}", after[0]);
        // Right after the jump the vibrato share is (nearly) zero
        let jump = &out[(0.5 / DT) as usize + 2..(0.55 / DT) as usize];
        assert!(jump.iter().all(|s| s.vibrato.abs() < 0.5), "{:?}", jump.iter().map(|s| s.vibrato).collect::<Vec<_>>());
    }

    #[test]
    fn a_leap_lands_the_center_at_once() {
        let out = run(|t| if t < 0.5 { 57.0 } else { 61.0 }, Threshold::Wide, 0.8);
        let i = (0.5 / DT).ceil() as usize;
        let first = out.iter().skip(i - 1).find(|s| (s.center - 57.0).abs() > 0.01).unwrap();
        assert!((first.center - 61.0).abs() < 1e-4, "{:?}", first);
    }

    #[test]
    fn generated_vibrato_waits_then_fades_in() {
        let mut g = VibratoGen::new();
        let s = GenSettings { on: true, delay_s: 0.2, attack_s: 0.2, variation_s: 0.0, ..GenSettings::default() };
        g.note_on();
        let out: Vec<GenOut> = (0..(1.0 / DT) as usize).map(|_| g.step(&s, DT, true)).collect();
        let peak = |a: f32, b: f32| out[(a / DT) as usize..(b / DT) as usize].iter().map(|o| o.pitch_semis.abs()).fold(0.0f32, f32::max);
        assert_eq!(peak(0.0, 0.19), 0.0);
        assert!(peak(0.2, 0.3) < peak(0.6, 1.0));
        assert!((peak(0.6, 1.0) - 0.18).abs() < 0.01, "{}", peak(0.6, 1.0));
    }

    #[test]
    fn shapes_span_minus_one_to_one() {
        for sh in [Shape::Sine, Shape::Square, Shape::Saw, Shape::Triangle] {
            let v: Vec<f32> = (0..1000).map(|i| shape_value(sh, i as f32 / 1000.0)).collect();
            let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
            assert!(lo < -0.98 && hi > 0.98 && lo >= -1.001 && hi <= 1.001, "{sh:?} {lo} {hi}");
        }
    }
}
