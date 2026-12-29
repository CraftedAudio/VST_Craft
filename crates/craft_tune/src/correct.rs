//! Pitch correction: from the sung pitch to the pitch the voice should come out at.
//!
//! Each step picks the target note (the nearest note that isn't removed, held through small
//! moves across the midpoint so a voice between two notes doesn't flicker), measures the error
//! between the voice and that note, and moves the *correction* toward it:
//!
//! - **Retune Speed** is how long the correction takes to close the error (0 = at once). Only
//!   the error is slowed, never the interval between notes: a singer moving to the next note
//!   moves the output with them.
//! - **Humanize** slows the correction further during the sustained part of longer notes, so
//!   short notes snap into tune while long ones keep some natural drift.
//! - **Expression** narrows the zone around each note inside which correction applies: notes
//!   sung far from any target (bends, scoops, deliberate blue notes) pass through as sung.
//! - **Preserve Vibrato** measures the error from the note's center rather than the moving
//!   pitch, so even the fastest correction leaves the vibrato in place, and **Cut/Boost** scales
//!   the vibrato part.
//!
//! A voice sliding to another note crosses the notes between. Modern doesn't stop on those: while
//! the pitch moves fast enough to be past a note within [`PASSING_S`], the old one is held (for
//! up to [`PASSING_MAX_S`]), so hard tuning steps to the note being sung instead of climbing a
//! quick staircase. There's no look-ahead in this, so it works at every latency.
//!
//! The Classic algorithm measures the error from the moving pitch (vibrato and all, unless
//! Preserve is on) with a quicker target change and no Expression zone: the older, harder
//! character.

use crate::notes::{NoteState, Targets};
use crate::vibrato::VibratoState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Algorithm {
    #[default]
    Modern,
    Classic,
}

/// What picks the target note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Chooser {
    /// The note's center in Modern, the moving pitch in Classic.
    #[default]
    Auto,
    /// Always the center: a vibrato so wide it nears the next note still reads as one note.
    Center,
    /// Always the moving pitch.
    Pitch,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorrectSettings {
    pub algorithm: Algorithm,
    pub chooser: Chooser,
    pub retune_s: f32,
    /// 0..1
    pub humanize: f32,
    /// 0..1 (Modern only)
    pub expression: f32,
    pub preserve_vibrato: bool,
    /// Vibrato scale: -1 removes it, 0 keeps it, 1 doubles it.
    pub vibrato_amount: f32,
}

impl Default for CorrectSettings {
    fn default() -> Self {
        Self { algorithm: Algorithm::Modern, chooser: Chooser::Auto, retune_s: 0.02, humanize: 0.0, expression: 0.0, preserve_vibrato: true, vibrato_amount: 0.0 }
    }
}

/// The longest extra Retune Speed Humanize adds on sustained notes (seconds).
pub const HUMANIZE_MAX_S: f32 = 0.4;
/// Sustain starts this long into a note, and Humanize is fully in by `SUSTAIN_FULL_S`.
const SUSTAIN_S: f32 = 0.12;
const SUSTAIN_FULL_S: f32 = 0.3;
/// Unvoiced gaps shorter than this (consonants) keep the correction going.
const GAP_S: f32 = 0.15;
/// The Expression zone at 0 % would be a full semitone either side; it fades out over this
/// (cents) beyond its edge.
const ZONE_FADE_CENTS: f32 = 25.0;
/// A note the pitch will have left again this soon, at the speed it's moving, is only being
/// passed (seconds).
const PASSING_S: f32 = 0.02;
/// The old note is held no longer than this for notes being passed (seconds), and only while the
/// voice is this near it (semitones), so a long slide is still followed.
const PASSING_MAX_S: f32 = 0.03;
const PASSING_SEMIS: f32 = 3.0;
/// Smoothing of the pitch's speed (seconds).
const SPEED_SMOOTH_S: f32 = 0.004;
/// Below this Retune Speed, without vibrato to keep, the output is set to the exact pitch
/// rather than scaled from the voice's own cycles.
const EXACT_BELOW_S: f32 = 0.008;

/// One correction step.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Correction {
    pub voiced: bool,
    /// The target note, if one is being tuned to (None: unvoiced, no target, or bypassed).
    pub target: Option<i32>,
    /// The output pitch (MIDI, fractional).
    pub output: f32,
    /// The change from the sung pitch (semitones, positive = raised).
    pub change: f32,
    /// The output should sit exactly on `output` (hard tuning), rather than follow the voice's
    /// own cycles shifted by `change`.
    pub exact: bool,
    /// A new note started this step (for the generated vibrato).
    pub note_on: bool,
}

pub struct Corrector {
    target: Option<(i32, NoteState)>,
    /// A different note that has been nearer for `pending_s`.
    pending: Option<(i32, f32)>,
    correction: f32,
    note_s: f32,
    gap_s: f32,
    /// The last pitch and how fast it moves (semitones per second).
    last_pitch: f32,
    speed: f32,
    /// How long the old note has been held while passing others.
    passing_s: f32,
}

impl Default for Corrector {
    fn default() -> Self {
        Self::new()
    }
}

impl Corrector {
    pub fn new() -> Self {
        Self { target: None, pending: None, correction: 0.0, note_s: 0.0, gap_s: 1e3, last_pitch: 0.0, speed: 0.0, passing_s: 0.0 }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// One step of `dt` seconds. `pitch` is the voice's pitch (MIDI, None when unvoiced) and
    /// `vib` the vibrato analysis of the same moment.
    pub fn step(&mut self, pitch: Option<f32>, vib: &VibratoState, targets: &Targets, s: &CorrectSettings, dt: f32) -> Correction {
        let classic = s.algorithm == Algorithm::Classic;
        let Some(p) = pitch else {
            self.gap_s = (self.gap_s + dt).min(1e3);
            if self.gap_s > GAP_S {
                self.target = None;
                self.pending = None;
                self.correction = 0.0;
            }
            return Correction::default();
        };
        let starting = self.gap_s > GAP_S;
        // Back from a short gap (a consonant): the note is chosen afresh from where the voice
        // is now, not from a center still on the note before the gap (which tuned the first
        // 20 ms or so of a new note to the old one)
        let resumed = !starting && self.gap_s > 0.0;
        self.gap_s = 0.0;
        self.speed = if starting || resumed { 0.0 } else { self.speed + ((p - self.last_pitch) / dt - self.speed) * (dt / (dt + SPEED_SMOOTH_S)) };
        self.last_pitch = p;

        // The error is measured from the center when the vibrato is kept; the note is chosen by
        // the center in Modern (vibrato crossing the midpoint doesn't change it) and by the
        // moving pitch in Classic (its warble between notes is part of the sound)
        // While the voice is moving to a new note (the analysis is chasing it) there's no
        // vibrato to ride out: the note follows the pitch itself, without waiting, so hard
        // tuning lands on the new note as the singer does instead of trailing the center
        let reference = if s.preserve_vibrato && !vib.chasing { vib.center } else { p };
        let chooser = match s.chooser {
            _ if resumed => p,
            Chooser::Auto if classic => reference,
            _ if vib.chasing => p,
            Chooser::Auto | Chooser::Center => vib.center,
            Chooser::Pitch => p,
        };
        let mut note_on = starting;
        let mut nearest = targets.nearest(chooser);
        let mut passing = false;
        if let (false, false, Some((n, _)), Some((t, _))) = (classic, starting, nearest, self.target) {
            let state = targets.states[t as usize];
            let soon = targets.nearest(p + self.speed * PASSING_S).map(|(m, _)| m);
            passing = n != t && soon != Some(n) && state != NoteState::Removed && (p - t as f32).abs() < PASSING_SEMIS && self.passing_s + 0.5 * dt < PASSING_MAX_S;
            if passing {
                nearest = Some((t, state));
            }
        }
        self.passing_s = if passing { self.passing_s + dt } else { 0.0 };
        match nearest {
            None => {
                self.target = None;
                self.pending = None;
            }
            Some((n, state)) => {
                let current_valid = self.target.is_some_and(|(t, _)| targets.states[t as usize] != NoteState::Removed);
                let moved_on = resumed && self.target.is_some_and(|(t, _)| t != n && (chooser - t as f32).abs() - (chooser - n as f32).abs() > 0.12);
                if starting || !current_valid || moved_on {
                    note_on |= self.target.map(|(t, _)| t) != Some(n);
                    self.target = Some((n, state));
                    self.pending = None;
                } else if let Some((t, _)) = self.target {
                    // Keep the bypass/include state current
                    self.target = Some((t, targets.states[t as usize]));
                    if n != t {
                        let (hold, wait) = if classic || vib.chasing { (if classic { 0.04 } else { 0.12 }, 0.0) } else { (0.12, 0.025) };
                        let gain = (chooser - t as f32).abs() - (chooser - n as f32).abs();
                        if gain > hold {
                            let waited = match self.pending {
                                Some((q, w)) if q == n => w + dt,
                                _ => 0.0,
                            };
                            if waited + 0.5 * dt >= wait {
                                self.target = Some((n, state));
                                self.pending = None;
                                note_on = true;
                            } else {
                                self.pending = Some((n, waited));
                            }
                        } else {
                            self.pending = None;
                        }
                    } else {
                        self.pending = None;
                    }
                }
            }
        }
        if note_on {
            self.note_s = 0.0;
        } else {
            self.note_s += dt;
        }

        let tuned = self.target.filter(|(_, st)| *st == NoteState::Included).map(|(t, _)| t);
        let error = tuned.map_or(0.0, |t| t as f32 - reference);
        // Expression: correct only within a zone around the note
        let weight = if classic || s.expression <= 0.0 {
            1.0
        } else {
            let zone = 100.0 * (1.0 - s.expression);
            (1.0 - ((error.abs() * 100.0 - zone) / ZONE_FADE_CENTS)).clamp(0.0, 1.0)
        };
        let goal = error * weight;

        // Retune Speed, slowed further on sustained notes by Humanize
        let sustain = ((self.note_s - SUSTAIN_S) / (SUSTAIN_FULL_S - SUSTAIN_S)).clamp(0.0, 1.0);
        let speed = s.retune_s + s.humanize * HUMANIZE_MAX_S * sustain;
        // Mid-change (a new note pending, or the voice moving between notes) the error means
        // nothing yet: a gentle correction holds rather than pulling back toward the old note
        let moving = self.pending.is_some() || passing || vib.chasing;
        if speed <= 1e-4 {
            self.correction = goal;
        } else if moving && speed >= EXACT_BELOW_S {
            // hold
        } else {
            // About 95 % of the error is closed in the Retune Speed
            let tau = speed / 3.0;
            self.correction += (goal - self.correction) * (1.0 - (-dt / tau).exp());
        }
        let vibrato_change = s.vibrato_amount * vib.vibrato;
        let change = self.correction + vibrato_change;
        let exact = (speed < EXACT_BELOW_S && !s.preserve_vibrato) || s.vibrato_amount < -0.3;
        Correction { voiced: true, target: tuned, output: p + change, change, exact, note_on }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{Override, Scale};
    use crate::vibrato::VibratoAnalyzer;

    const DT: f32 = 0.003;

    fn run(f: impl Fn(f32) -> f32, s: &CorrectSettings, targets: &Targets, seconds: f32) -> Vec<Correction> {
        let mut a = VibratoAnalyzer::new();
        let mut c = Corrector::new();
        (0..(seconds / DT) as usize)
            .map(|i| {
                let p = f(i as f32 * DT);
                let v = a.step(Some(p), DT);
                c.step(Some(p), &v, targets, s, DT)
            })
            .collect()
    }

    fn chromatic() -> Targets {
        Targets::from_scale(0, Scale::Chromatic, |_| Override::Scale)
    }

    #[test]
    fn zero_speed_lands_on_the_note() {
        let s = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let out = run(|_| 57.3, &s, &chromatic(), 0.5);
        assert!(out[10..].iter().all(|c| (c.output - 57.0).abs() < 1e-4 && c.exact && c.target == Some(57)));
    }

    /// The notes hard tuning steps through, with how long each is held (seconds).
    fn steps(f: impl Fn(f32) -> f32, seconds: f32) -> Vec<(i32, f32)> {
        let s = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let mut out: Vec<(i32, f32)> = Vec::new();
        for n in run(f, &s, &chromatic(), seconds).iter().filter_map(|c| c.target) {
            match out.last_mut() {
                Some(l) if l.0 == n => l.1 += DT,
                _ => out.push((n, DT)),
            }
        }
        out
    }

    #[test]
    fn a_quick_slide_skips_the_notes_between() {
        // Down a tone and up a minor third, in 50 ms each
        for to in [60.0f32, 65.0] {
            let got = steps(|t| 62.0 + (to - 62.0) * ((t - 0.3) / 0.05).clamp(0.0, 1.0), 0.8);
            let notes: Vec<i32> = got.iter().map(|g| g.0).collect();
            assert_eq!(notes, [62, to as i32], "{got:?}");
            // and arrives with the voice, not after it (halfway through the slide is 0.325 s)
            assert!((0.3..0.36).contains(&got[0].1), "{got:?}");
        }
    }

    #[test]
    fn short_sung_notes_are_all_kept() {
        // A chromatic run, 80 ms a note with 20 ms between them
        let got = steps(|t| 60.0 + (t / 0.1).floor() + ((t % 0.1 - 0.08) / 0.02).clamp(0.0, 1.0), 0.8);
        let notes: Vec<i32> = got.iter().map(|g| g.0).collect();
        assert_eq!(notes[..8.min(notes.len())], [60, 61, 62, 63, 64, 65, 66, 67], "{got:?}");
        // (a new note takes up to 40 ms to tell from a vibrato swing, so they aren't all even)
        assert!(got[..8].iter().all(|g| g.1 > 0.045), "{got:?}");
    }

    #[test]
    fn a_long_slide_is_still_followed() {
        // An octave in 300 ms: never held more than a few semitones behind
        let s = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let out = run(|t| 55.0 + 12.0 * ((t - 0.2) / 0.3).clamp(0.0, 1.0), &s, &chromatic(), 0.8);
        let worst = out.iter().map(|c| c.change.abs()).fold(0.0f32, f32::max);
        assert!(worst < PASSING_SEMIS + 0.3, "{worst}");
    }

    #[test]
    fn retune_speed_sets_how_fast_the_error_closes() {
        let s = CorrectSettings { retune_s: 0.1, preserve_vibrato: false, ..Default::default() };
        let out = run(|_| 57.4, &s, &chromatic(), 0.5);
        let at = |t: f32| out[(t / DT) as usize].output;
        // Most of the way after the Retune Speed, all of it a while later
        assert!(at(0.03) > 57.1, "{}", at(0.03));
        assert!((at(0.1) - 57.0).abs() < 0.04, "{}", at(0.1));
        assert!((at(0.4) - 57.0).abs() < 0.002);
    }

    #[test]
    fn preserve_keeps_vibrato_under_hard_tuning_and_cut_removes_it() {
        let f = |t: f32| 57.25 + 0.4 * (std::f32::consts::TAU * 5.5 * t).sin();
        let keep = CorrectSettings { retune_s: 0.0, preserve_vibrato: true, ..Default::default() };
        let out = run(f, &keep, &chromatic(), 2.0);
        let tail = &out[out.len() / 2..];
        let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(c.output), b.max(c.output)));
        // Centered on the note, with the vibrato's swing
        assert!(((lo + hi) / 2.0 - 57.0).abs() < 0.08, "{lo}..{hi}");
        assert!(hi - lo > 0.65, "{lo}..{hi}");
        let cut = CorrectSettings { vibrato_amount: -1.0, ..keep };
        let out = run(f, &cut, &chromatic(), 2.0);
        let tail = &out[out.len() / 2..];
        let worst = tail.iter().map(|c| (c.output - 57.0).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.1, "{worst}");
    }

    #[test]
    fn without_preserve_hard_tuning_flattens_vibrato() {
        let f = |t: f32| 57.2 + 0.4 * (std::f32::consts::TAU * 5.5 * t).sin();
        let s = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let out = run(f, &s, &chromatic(), 1.0);
        assert!(out[100..].iter().all(|c| (c.output - 57.0).abs() < 1e-4));
    }

    #[test]
    fn expression_lets_far_notes_through() {
        // 45 cents flat of A3: corrected at 0 %, left alone at 80 % (a 20 cent zone)
        let base = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let all = run(|_| 56.55, &base, &chromatic(), 0.3);
        assert!((all.last().unwrap().output - 57.0).abs() < 1e-3);
        let flex = CorrectSettings { expression: 0.8, ..base };
        let free = run(|_| 56.55, &flex, &chromatic(), 0.3);
        assert!((free.last().unwrap().output - 56.55).abs() < 1e-3);
        // ...but a note 10 cents off is still pulled in
        let near = run(|_| 56.9, &flex, &chromatic(), 0.3);
        assert!((near.last().unwrap().output - 57.0).abs() < 1e-3);
    }

    #[test]
    fn humanize_relaxes_long_notes_only() {
        // A note sung 30 cents sharp that wavers slowly (2.5 Hz, ±15 cents)
        let f = |t: f32| 57.3 + 0.15 * (std::f32::consts::TAU * 2.5 * t).sin();
        let swing = |out: &[Correction], a: f32, b: f32| {
            let part = &out[(a / DT) as usize..(b / DT) as usize];
            let (lo, hi) = part.iter().fold((f32::MAX, f32::MIN), |(l, h), c| (l.min(c.output), h.max(c.output)));
            hi - lo
        };
        let hard = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let human = CorrectSettings { humanize: 1.0, ..hard };
        let plain = run(f, &hard, &chromatic(), 2.0);
        let relaxed = run(f, &human, &chromatic(), 2.0);
        // Without Humanize the whole note is flat on A; with it, the start still snaps in...
        assert!(swing(&plain, 0.5, 2.0) < 1e-3);
        assert!((relaxed[(0.05 / DT) as usize].output - 57.0).abs() < 1e-3);
        // ...and the sustain keeps some of its movement, still centered near the note
        let late = swing(&relaxed, 0.8, 2.0);
        assert!(late > 0.06, "{late}");
        let mean = relaxed[(0.8 / DT) as usize..].iter().map(|c| c.output).sum::<f32>() / relaxed[(0.8 / DT) as usize..].len() as f32;
        assert!((mean - 57.0).abs() < 0.05, "{mean}");
    }

    #[test]
    fn bypassed_and_removed_notes() {
        let t = Targets::from_scale(0, Scale::Major, |n| if n == 64 { Override::Bypassed } else { Override::Scale });
        let s = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        // Nearest to E (bypassed): left alone
        let byp = run(|_| 63.8, &s, &t, 0.3);
        assert!((byp.last().unwrap().output - 63.8).abs() < 1e-3);
        assert_eq!(byp.last().unwrap().target, None);
        // C# is removed in C major: 61.3 goes to D
        let rem = run(|_| 61.3, &s, &t, 0.3);
        assert!((rem.last().unwrap().output - 62.0).abs() < 1e-3);
    }

    #[test]
    fn a_voice_between_notes_does_not_flicker() {
        // Hovering around the midpoint between A and A#, with a small wobble
        let s = CorrectSettings { retune_s: 0.0, preserve_vibrato: false, ..Default::default() };
        let out = run(|t| 57.5 + 0.06 * (std::f32::consts::TAU * 7.0 * t).sin(), &s, &chromatic(), 1.0);
        let changes = out.windows(2).filter(|w| w[0].target != w[1].target).count();
        assert!(changes <= 1, "{changes}");
    }

    #[test]
    fn note_changes_follow_the_singer_at_any_speed() {
        // A clean step from A to C with a slow Retune Speed: the output steps with the voice
        let s = CorrectSettings { retune_s: 0.2, preserve_vibrato: false, ..Default::default() };
        let out = run(|t| if t < 0.5 { 57.0 } else { 60.0 }, &s, &chromatic(), 1.0);
        let after = out[(0.56 / DT) as usize].output;
        assert!((after - 60.0).abs() < 0.05, "{after}");
    }
}
