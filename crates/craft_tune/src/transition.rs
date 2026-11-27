//! Pitch correction with separate speeds for holding a note and for moving between notes.
//!
//! Each step finds where the grid sends the voice ([`Grid::resolve`]) and moves a *correction*
//! (semitones added to the voice) toward the gap between the voice and that target:
//!
//! - **Speed** is how long the correction takes to close the gap within a note: fast flattens
//!   the voice onto the note, slow keeps more of its drift.
//! - **Note Transition** is how fast the correction moves once the target has changed to a new
//!   note (and while the voice is moving there): fast jumps from note to note, slow lets the
//!   singer's own glide through.
//! - **Tolerance** holds the current target through small excursions. With both settings off
//!   the target changes as soon as the voice is nearer another note (50 cents in a chromatic
//!   grid). **Cents** widens that: the voice must go that many cents further. **Time** lets the
//!   target change once the voice has stayed nearer the other note that long. With both on,
//!   either one changes the target.
//! - **Vibrato** on measures the gap from the note's center, so the vibrato is never corrected
//!   away, and **Depth** scales it (0 flattens, 200 % doubles). Off, the moving pitch itself is
//!   corrected and vibrato counts as pitch error.
//! - **Ratio** applies part of the correction.
//!
//! A forced target (a MIDI note being played) replaces the grid's choice.

use crate::correct::Correction;
use crate::grid::{Grid, Resolve};
use crate::vibrato::VibratoState;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionSettings {
    /// Correction on (off: the voice passes as sung; the target is still found).
    pub on: bool,
    pub speed_s: f32,
    pub transition_s: f32,
    /// Extra cents beyond the halfway point before the target changes (0 = off).
    pub tol_cents: f32,
    /// Time the voice must stay nearer another note before the target changes (0 = off).
    pub tol_s: f32,
    pub vibrato: bool,
    /// 0..2: the natural vibrato's depth (1 = as sung).
    pub vibrato_depth: f32,
    /// Time from a note's start for the Depth change to take full effect.
    pub vibrato_attack_s: f32,
    /// 0..1: how much of the correction is applied.
    pub ratio: f32,
}

impl Default for TransitionSettings {
    fn default() -> Self {
        Self { on: true, speed_s: 0.015, transition_s: 0.12, tol_cents: 0.0, tol_s: 0.0, vibrato: true, vibrato_depth: 1.0, vibrato_attack_s: 0.0, ratio: 1.0 }
    }
}

/// Unvoiced gaps shorter than this (consonants) keep the target and correction.
const GAP_S: f32 = 0.15;
/// A little hysteresis at the halfway point so a voice hovering there doesn't flicker (cents).
const HYSTERESIS_CENTS: f32 = 3.0;
/// Below this Speed, with nothing of the voice's movement kept, the output sits exactly on the
/// note (the cleanest hard tuning).
const EXACT_BELOW_S: f32 = 0.008;
/// The shortest time constant (seconds): 0.1 ms settings are effectively instant.
const MIN_TAU: f32 = 1e-4;

#[derive(Debug, Clone, Default)]
pub struct TransitionCorrector {
    /// The target note and its tuned pitch.
    target: Option<(i32, f32)>,
    /// Time the voice has been nearer a different target.
    away_s: f32,
    correction: f32,
    /// Time since the target changed from one note to another (large: no change yet).
    since_switch_s: f32,
    note_s: f32,
    gap_s: f32,
    /// A target held earlier in this phrase (a change is a transition, not a note start).
    phrase: bool,
}

impl TransitionCorrector {
    pub fn new() -> Self {
        Self { gap_s: 1e3, since_switch_s: 1e3, ..Default::default() }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// The target being tuned to (note, tuned pitch).
    pub fn target(&self) -> Option<(i32, f32)> {
        self.target
    }

    /// One step of `dt` seconds. `pitch` is the voice (MIDI, None when unvoiced), `vib` its
    /// vibrato analysis, `force` a target pitch that replaces the grid's (MIDI note, pitch).
    pub fn step(&mut self, pitch: Option<f32>, vib: &VibratoState, grid: &Grid, s: &TransitionSettings, force: Option<(i32, f32)>, dt: f32) -> Correction {
        let Some(p) = pitch else {
            self.gap_s = (self.gap_s + dt).min(1e3);
            if self.gap_s > GAP_S {
                self.target = None;
                self.correction = 0.0;
                self.away_s = 0.0;
                self.phrase = false;
                self.since_switch_s = 1e3;
            }
            return Correction::default();
        };
        let starting = self.gap_s > GAP_S;
        self.gap_s = 0.0;
        // With Vibrato on, the note is judged by its center, so the swing never changes it
        let keep_vibrato = s.vibrato && !vib.chasing;
        let reference = if keep_vibrato { vib.center } else { p };

        let mut note_on = starting;
        let candidate = match force {
            Some(f) if grid.in_range(p) => Some(f),
            Some(_) => None,
            None => match grid.resolve(reference) {
                Resolve::Note { note, pitch } => Some((note, pitch)),
                Resolve::Leave => None,
            },
        };
        let same = |a: Option<(i32, f32)>, b: Option<(i32, f32)>| a.map(|t| t.0) == b.map(|t| t.0);
        if starting || force.is_some() || self.target.is_none() {
            if !same(candidate, self.target) {
                if self.target.is_some() && !starting {
                    self.since_switch_s = 0.0;
                }
                note_on |= candidate.is_some();
                self.target = candidate;
            }
            self.away_s = 0.0;
        } else if same(candidate, self.target) {
            self.away_s = 0.0;
        } else {
            let (_, tp) = self.target.unwrap_or((0, reference));
            let dir = (reference - tp).signum();
            // The voice taken back toward the current target by `cents`: still elsewhere?
            let beyond = |cents: f32| match grid.resolve(reference - dir * cents / 100.0) {
                Resolve::Note { note, .. } => Some(note) != self.target.map(|t| t.0),
                Resolve::Leave => candidate.is_none(),
            };
            let past_base = beyond(HYSTERESIS_CENTS);
            if past_base {
                self.away_s += dt;
            } else {
                self.away_s = 0.0;
            }
            let switch = match (s.tol_cents > 0.0, s.tol_s > 0.0) {
                (false, false) => past_base,
                (true, false) => beyond(s.tol_cents.max(HYSTERESIS_CENTS)),
                (false, true) => past_base && self.away_s + 0.5 * dt >= s.tol_s,
                (true, true) => beyond(s.tol_cents.max(HYSTERESIS_CENTS)) || (past_base && self.away_s + 0.5 * dt >= s.tol_s),
            };
            if switch {
                if self.target.is_some() && candidate.is_some() {
                    self.since_switch_s = 0.0;
                }
                self.target = candidate;
                self.away_s = 0.0;
                note_on = candidate.is_some();
            }
        }
        if note_on {
            self.note_s = 0.0;
        } else {
            self.note_s += dt;
        }
        self.since_switch_s = (self.since_switch_s + dt).min(1e3);
        self.phrase |= self.target.is_some();

        // The gap to close, and how fast: Note Transition after a change of note (and while
        // the voice is still moving there), Speed otherwise
        let goal = match self.target {
            Some((_, tp)) if s.on => (tp - reference) * s.ratio.clamp(0.0, 1.0),
            _ => 0.0,
        };
        let trans = s.transition_s.max(MIN_TAU);
        let w = if self.since_switch_s < trans || (vib.chasing && self.phrase && !starting) {
            1.0
        } else {
            (-(self.since_switch_s - trans) / (0.3 * trans)).exp()
        };
        let speed = s.speed_s.max(MIN_TAU);
        let time = (speed.ln() + (trans.ln() - speed.ln()) * w).exp();
        // About 95 % of the gap is closed in the set time
        let tau = time / 3.0;
        if starting && self.target.is_some() && speed <= 0.002 {
            self.correction = goal;
        } else {
            self.correction += (goal - self.correction) * (1.0 - (-dt / tau).exp());
        }

        // The vibrato's depth (Vibrato on only), coming in over the attack from the note start
        let depth_change = if keep_vibrato && s.on {
            let env = if s.vibrato_attack_s > 1e-4 { (self.note_s / s.vibrato_attack_s).min(1.0) } else { 1.0 };
            (s.vibrato_depth - 1.0) * env * vib.vibrato
        } else {
            0.0
        };
        let change = self.correction + depth_change;
        let hard = s.on && s.ratio >= 0.999 && time < EXACT_BELOW_S && (!s.vibrato || s.vibrato_depth < 0.02);
        let exact = hard && self.target.is_some();
        let output = match (exact, self.target) {
            (true, Some((_, tp))) => tp,
            _ => p + change,
        };
        Correction { voiced: true, target: self.target.map(|t| t.0), output, change: output - p, exact, note_on }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Rule, ScaleState};
    use crate::vibrato::VibratoAnalyzer;

    const DT: f32 = 0.003;

    fn run(f: impl Fn(f32) -> f32, s: &TransitionSettings, grid: &Grid, seconds: f32) -> Vec<Correction> {
        let mut a = VibratoAnalyzer::new();
        let mut c = TransitionCorrector::new();
        (0..(seconds / DT) as usize)
            .map(|i| {
                let p = f(i as f32 * DT);
                let v = a.step(Some(p), DT);
                c.step(Some(p), &v, grid, s, None, DT)
            })
            .collect()
    }

    fn chromatic() -> Grid {
        Grid::default()
    }

    fn hard() -> TransitionSettings {
        TransitionSettings { speed_s: 0.0001, transition_s: 0.0001, vibrato: false, ..Default::default() }
    }

    #[test]
    fn hard_settings_land_on_the_note() {
        let out = run(|_| 57.3, &hard(), &chromatic(), 0.3);
        assert!(out[5..].iter().all(|c| (c.output - 57.0).abs() < 1e-4 && c.exact), "{:?}", out[5]);
    }

    #[test]
    fn speed_sets_how_fast_a_note_is_pulled_in() {
        let s = TransitionSettings { speed_s: 0.1, vibrato: false, ..Default::default() };
        let out = run(|_| 57.4, &s, &chromatic(), 0.6);
        let at = |t: f32| out[(t / DT) as usize].output;
        assert!(at(0.02) > 57.15, "{}", at(0.02));
        assert!((at(0.1) - 57.0).abs() < 0.04, "{}", at(0.1));
        assert!((at(0.5) - 57.0).abs() < 0.003);
    }

    #[test]
    fn note_transition_lets_a_glide_through_or_quantizes_it() {
        // A slow glide from A to B over 300 ms, then held
        let glide = |t: f32| if t < 0.3 { 57.0 } else if t < 0.6 { 57.0 + 2.0 * (t - 0.3) / 0.3 } else { 59.0 };
        let mid = |out: &[Correction]| out[(0.45 / DT) as usize].output;
        // Fast transition: the output is on A or B, never between
        let fast = run(glide, &TransitionSettings { speed_s: 0.001, transition_s: 0.001, vibrato: false, ..Default::default() }, &chromatic(), 1.0);
        let m = mid(&fast);
        assert!((m - 57.0).abs() < 0.05 || (m - 58.0).abs() < 0.05 || (m - 59.0).abs() < 0.05, "{m}");
        // Slow transition: the glide comes through
        let slow = run(glide, &TransitionSettings { speed_s: 0.001, transition_s: 0.8, vibrato: false, ..Default::default() }, &chromatic(), 1.0);
        let m = mid(&slow);
        let off_note = (m - m.round()).abs();
        assert!(off_note > 0.15, "{m}");
        // Both end on B
        assert!((fast.last().unwrap().output - 59.0).abs() < 0.01);
        assert!((slow.last().unwrap().output - 59.0).abs() < 0.05, "{}", slow.last().unwrap().output);
    }

    #[test]
    fn tolerance_cents_holds_the_note_further() {
        // Holding A, then 55 cents sharp of it: past the halfway point, short of 50 + 10
        let f = |t: f32| if t < 0.2 { 57.0 } else { 57.55 };
        let plain = run(f, &hard(), &chromatic(), 0.5);
        assert_eq!(plain.last().unwrap().target, Some(58));
        let tol = run(f, &TransitionSettings { tol_cents: 10.0, ..hard() }, &chromatic(), 0.5);
        assert_eq!(tol.last().unwrap().target, Some(57));
        // ...and lets go further out
        let far = run(|t| if t < 0.2 { 57.0 } else { 57.65 }, &TransitionSettings { tol_cents: 10.0, ..hard() }, &chromatic(), 0.5);
        assert_eq!(far.last().unwrap().target, Some(58));
    }

    #[test]
    fn tolerance_time_ignores_short_excursions() {
        // A 60 ms trip to A# and back
        let f = |t: f32| if (0.3..0.36).contains(&t) { 58.0 } else { 57.0 };
        let tol = run(f, &TransitionSettings { tol_s: 0.1, ..hard() }, &chromatic(), 0.6);
        assert!(tol.iter().all(|c| c.target == Some(57)));
        let plain = run(f, &hard(), &chromatic(), 0.6);
        assert!(plain.iter().any(|c| c.target == Some(58)));
        // A longer stay does change it
        let stay = run(|t| if t < 0.3 { 57.0 } else { 58.0 }, &TransitionSettings { tol_s: 0.1, ..hard() }, &chromatic(), 0.6);
        assert_eq!(stay.last().unwrap().target, Some(58));
        let changed = stay.iter().position(|c| c.target == Some(58)).unwrap() as f32 * DT;
        assert!((0.39..0.42).contains(&changed), "{changed}");
    }

    #[test]
    fn vibrato_on_keeps_the_vibrato_and_depth_scales_it() {
        let f = |t: f32| 57.25 + 0.4 * (std::f32::consts::TAU * 5.5 * t).sin();
        let swing = |out: &[Correction]| {
            let tail = &out[out.len() / 2..];
            let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(c.output), b.max(c.output)));
            ((lo + hi) / 2.0, hi - lo)
        };
        let keep = TransitionSettings { speed_s: 0.001, ..Default::default() };
        let (mid, width) = swing(&run(f, &keep, &chromatic(), 2.0));
        assert!((mid - 57.0).abs() < 0.08 && width > 0.65, "{mid} {width}");
        let (_, half) = swing(&run(f, &TransitionSettings { vibrato_depth: 0.5, ..keep }, &chromatic(), 2.0));
        assert!((half / width - 0.5).abs() < 0.12, "{half} {width}");
        let (_, flat) = swing(&run(f, &TransitionSettings { vibrato_depth: 0.0, ..keep }, &chromatic(), 2.0));
        assert!(flat < 0.12, "{flat}");
        // Vibrato off with hard settings flattens a vibrato that stays nearest one note...
        let (_, off) = swing(&run(|t| 57.1 + 0.3 * (std::f32::consts::TAU * 5.5 * t).sin(), &hard(), &chromatic(), 2.0));
        assert!(off < 1e-3, "{off}");
        // ...and quantizes one that crosses to the next note (each pitch is corrected on its own)
        let (_, steps) = swing(&run(f, &hard(), &chromatic(), 2.0));
        assert!((steps - 1.0).abs() < 1e-3, "{steps}");
    }

    #[test]
    fn ratio_applies_part_of_the_correction() {
        // 40 cents above A at 50 %: 20 cents down
        let out = run(|_| 57.4, &TransitionSettings { ratio: 0.5, ..hard() }, &chromatic(), 0.3);
        let c = out.last().unwrap();
        assert!((c.change + 0.2).abs() < 1e-3, "{}", c.change);
    }

    #[test]
    fn correction_off_passes_the_voice() {
        let out = run(|_| 57.4, &TransitionSettings { on: false, ..hard() }, &chromatic(), 0.3);
        assert!(out.iter().all(|c| c.change.abs() < 1e-6));
        assert_eq!(out.last().unwrap().target, Some(57));
    }

    #[test]
    fn bypassed_notes_and_range() {
        let mut s = ScaleState::from_preset(0, 2);
        s.set_rule(64, Rule::Bypass, true);
        s.set_range(48, 80);
        let g = s.grid();
        let byp = run(|_| 63.8, &hard(), &g, 0.3);
        assert!((byp.last().unwrap().output - 63.8).abs() < 1e-4);
        let low = run(|_| 40.3, &hard(), &g, 0.3);
        assert!((low.last().unwrap().output - 40.3).abs() < 1e-4);
    }

    #[test]
    fn a_forced_target_replaces_the_grid() {
        let mut a = VibratoAnalyzer::new();
        let mut c = TransitionCorrector::new();
        let g = chromatic();
        let mut last = Correction::default();
        for _ in 0..100 {
            let v = a.step(Some(57.2), DT);
            last = c.step(Some(57.2), &v, &g, &hard(), Some((60, 60.0)), DT);
        }
        assert!((last.output - 60.0).abs() < 1e-3);
        assert_eq!(last.target, Some(60));
    }

    #[test]
    fn microtonal_targets() {
        let rast = crate::grid::PRESETS.iter().position(|p| p.name == "Rast").unwrap();
        let g = ScaleState::from_preset(0, rast).grid();
        let out = run(|_| 63.7, &hard(), &g, 0.3);
        assert!((out.last().unwrap().output - 63.5).abs() < 1e-4, "{}", out.last().unwrap().output);
    }
}
