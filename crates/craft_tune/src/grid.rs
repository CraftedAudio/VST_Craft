//! The correction grid: every note's rule, its tuning in cents, and the range a voice is
//! corrected in.
//!
//! The grid has 12 notes per octave. Each note can be tuned away from equal temperament by a
//! number of cents (per scale degree), which is how microtonal and non-Western scales are
//! made: a maqam's half-flat third is the third degree tuned 50 cents down.
//!
//! Every note follows one of five **rules**:
//!
//! - **Legal**: a target.
//! - **Illegal**: not a target; a voice nearest to it goes to the nearest legal note.
//! - **Up** / **Down**: not a target; a voice nearest to it goes to the nearest legal note above
//!   or below.
//! - **Bypass**: a voice nearest to it is left alone. It still counts as a target for a voice
//!   coming from an illegal note.
//!
//! Notes outside the range are never corrected.

use crate::detect::VocalRange;
use crate::notes::{midi_to_hz, NOTE_NAMES};
use serde::{Deserialize, Serialize};

/// What happens to a voice nearest to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Rule {
    #[default]
    Legal,
    Illegal,
    Up,
    Down,
    Bypass,
}

impl Rule {
    pub const ALL: [Rule; 5] = [Rule::Legal, Rule::Illegal, Rule::Up, Rule::Down, Rule::Bypass];

    /// The rule after this one when a key is clicked.
    pub fn next(self) -> Rule {
        Rule::ALL[(self as usize + 1) % 5]
    }

    pub fn prev(self) -> Rule {
        Rule::ALL[(self as usize + 4) % 5]
    }

    /// A target (or a place an illegal note may go).
    pub fn is_target(self) -> bool {
        matches!(self, Rule::Legal | Rule::Bypass)
    }

    pub fn name(self) -> &'static str {
        match self {
            Rule::Legal => "Legal: corrects to this note",
            Rule::Illegal => "Illegal: corrects to the nearest legal note",
            Rule::Up => "Illegal, up: corrects to the nearest legal note above",
            Rule::Down => "Illegal, down: corrects to the nearest legal note below",
            Rule::Bypass => "Bypass: left as sung",
        }
    }
}

/// A scale in the menu: the degrees in it (semitones above the root) and the tuning of each
/// degree (cents away from equal temperament).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScalePreset {
    pub name: &'static str,
    pub group: &'static str,
    pub degrees: &'static [u8],
    pub cents: [f32; 12],
}

const ET: [f32; 12] = [0.0; 12];

/// Cents for the listed degrees, zero elsewhere.
const fn tuned(pairs: &[(usize, f32)]) -> [f32; 12] {
    let mut c = [0.0; 12];
    let mut i = 0;
    while i < pairs.len() {
        c[pairs[i].0] = pairs[i].1;
        i += 1;
    }
    c
}

const fn p(name: &'static str, group: &'static str, degrees: &'static [u8], cents: [f32; 12]) -> ScalePreset {
    ScalePreset { name, group, degrees, cents }
}

/// Index of the Chromatic scale (the default) and of User Scale (every note illegal).
pub const CHROMATIC: usize = 0;
pub const USER_SCALE: usize = 1;

/// The scales, in menu order.
pub const PRESETS: &[ScalePreset] = &[
    p("Chromatic", "Basic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], ET),
    p("User Scale", "Basic", &[], ET),
    p("Major", "Western", &[0, 2, 4, 5, 7, 9, 11], ET),
    p("Natural Minor", "Western", &[0, 2, 3, 5, 7, 8, 10], ET),
    p("Harmonic Minor", "Western", &[0, 2, 3, 5, 7, 8, 11], ET),
    p("Melodic Minor", "Western", &[0, 2, 3, 5, 7, 9, 11], ET),
    p("Dorian", "Western", &[0, 2, 3, 5, 7, 9, 10], ET),
    p("Phrygian", "Western", &[0, 1, 3, 5, 7, 8, 10], ET),
    p("Lydian", "Western", &[0, 2, 4, 6, 7, 9, 11], ET),
    p("Mixolydian", "Western", &[0, 2, 4, 5, 7, 9, 10], ET),
    p("Locrian", "Western", &[0, 1, 3, 5, 6, 8, 10], ET),
    p("Major Pentatonic", "Western", &[0, 2, 4, 7, 9], ET),
    p("Minor Pentatonic", "Western", &[0, 3, 5, 7, 10], ET),
    p("Blues", "Western", &[0, 3, 5, 6, 7, 10], ET),
    p("Major Blues", "Western", &[0, 2, 3, 4, 7, 9], ET),
    p("Bebop Dominant", "Western", &[0, 2, 4, 5, 7, 9, 10, 11], ET),
    p("Whole Tone", "Western", &[0, 2, 4, 6, 8, 10], ET),
    p("Diminished (half-whole)", "Western", &[0, 1, 3, 4, 6, 7, 9, 10], ET),
    p("Diminished (whole-half)", "Western", &[0, 2, 3, 5, 6, 8, 9, 11], ET),
    p("Augmented", "Western", &[0, 3, 4, 7, 8, 11], ET),
    p("Neapolitan Minor", "Western", &[0, 1, 3, 5, 7, 8, 11], ET),
    p("Neapolitan Major", "Western", &[0, 1, 3, 5, 7, 9, 11], ET),
    p("Hungarian Minor", "Western", &[0, 2, 3, 6, 7, 8, 11], ET),
    p("Enigmatic", "Western", &[0, 1, 4, 6, 8, 10, 11], ET),
    p("Prometheus", "Western", &[0, 2, 4, 6, 9, 10], ET),
    p("Just Major", "Tunings", &[0, 2, 4, 5, 7, 9, 11], tuned(&[(2, 3.9), (4, -13.7), (5, -2.0), (7, 2.0), (9, -15.6), (11, -11.7)])),
    p("Just Minor", "Tunings", &[0, 2, 3, 5, 7, 8, 10], tuned(&[(2, 3.9), (3, 15.6), (5, -2.0), (7, 2.0), (8, 13.7), (10, 17.6)])),
    p("Pythagorean Major", "Tunings", &[0, 2, 4, 5, 7, 9, 11], tuned(&[(2, 3.9), (4, 7.8), (5, -2.0), (7, 2.0), (9, 5.9), (11, 9.8)])),
    p("Hijaz", "Middle Eastern", &[0, 1, 4, 5, 7, 8, 10], ET),
    p("Nahawand", "Middle Eastern", &[0, 2, 3, 5, 7, 8, 11], ET),
    p("Kurd", "Middle Eastern", &[0, 1, 3, 5, 7, 8, 10], ET),
    p("Rast", "Middle Eastern", &[0, 2, 4, 5, 7, 9, 11], tuned(&[(4, -50.0), (11, -50.0)])),
    p("Bayati", "Middle Eastern", &[0, 2, 3, 5, 7, 8, 10], tuned(&[(2, -50.0)])),
    p("Saba", "Middle Eastern", &[0, 2, 3, 4, 7, 8, 10], tuned(&[(2, -50.0)])),
    p("Sikah", "Middle Eastern", &[0, 1, 3, 5, 7, 8, 10], tuned(&[(1, 50.0), (8, 50.0)])),
    p("Huzam", "Middle Eastern", &[0, 1, 3, 4, 7, 8, 10], tuned(&[(1, 50.0), (8, 50.0)])),
    p("Persian", "Middle Eastern", &[0, 1, 4, 5, 6, 8, 11], ET),
    p("Double Harmonic", "Middle Eastern", &[0, 1, 4, 5, 7, 8, 11], ET),
    p("Bhairav", "Indian", &[0, 1, 4, 5, 7, 8, 11], ET),
    p("Kafi", "Indian", &[0, 2, 3, 5, 7, 9, 10], ET),
    p("Todi", "Indian", &[0, 1, 3, 6, 7, 8, 11], ET),
    p("Purvi", "Indian", &[0, 1, 4, 6, 7, 8, 11], ET),
    p("Marwa", "Indian", &[0, 1, 4, 6, 7, 9, 11], ET),
    p("Hirajoshi", "East Asian", &[0, 2, 3, 7, 8], ET),
    p("In", "East Asian", &[0, 1, 5, 7, 8], ET),
    p("Yo", "East Asian", &[0, 2, 5, 7, 9], ET),
    p("Iwato", "East Asian", &[0, 1, 5, 6, 10], ET),
    p("Slendro", "Gamelan", &[0, 2, 5, 7, 10], tuned(&[(2, 40.0), (5, -20.0), (7, 20.0), (10, -40.0)])),
    p("Pelog", "Gamelan", &[0, 1, 3, 5, 7, 8, 10], tuned(&[(1, 20.0), (3, -30.0), (5, 40.0), (7, -30.0), (8, -15.0), (10, -50.0)])),
];

/// The default range (MIDI notes, inclusive): wide enough for any voice.
pub const DEFAULT_RANGE: (i32, i32) = (36, 96);

/// The editable scale: root, scale, per-degree rules and tuning, per-key rules and the range.
/// Degree arrays are indexed by semitones above the root, so changing the root moves the
/// whole scale, edits and all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleState {
    pub root: u8,
    pub preset: usize,
    pub degree_rules: [Rule; 12],
    pub degree_cents: [f32; 12],
    /// Per-key rules overriding the degree rule (MIDI note, rule).
    #[serde(default)]
    pub keys: Vec<(u8, Rule)>,
    pub lo: i32,
    pub hi: i32,
}

impl Default for ScaleState {
    fn default() -> Self {
        Self::from_preset(0, CHROMATIC)
    }
}

impl ScaleState {
    pub fn from_preset(root: u8, preset: usize) -> Self {
        let mut s = Self { root: root % 12, preset: 0, degree_rules: [Rule::Legal; 12], degree_cents: [0.0; 12], keys: Vec::new(), lo: DEFAULT_RANGE.0, hi: DEFAULT_RANGE.1 };
        s.set_preset(preset);
        s
    }

    pub fn scale(&self) -> &'static ScalePreset {
        &PRESETS[self.preset.min(PRESETS.len() - 1)]
    }

    /// Picks a scale: its rules and tuning replace any edits (the range stays).
    pub fn set_preset(&mut self, preset: usize) {
        let preset = preset.min(PRESETS.len() - 1);
        let sc = &PRESETS[preset];
        self.preset = preset;
        for d in 0..12 {
            self.degree_rules[d] = if sc.degrees.contains(&(d as u8)) { Rule::Legal } else { Rule::Illegal };
        }
        self.degree_cents = sc.cents;
        self.keys.clear();
    }

    /// Back to the scale as it comes (Reset Scale).
    pub fn reset_scale(&mut self) {
        self.set_preset(self.preset);
    }

    /// The scale has been edited (shown with an asterisk).
    pub fn modified(&self) -> bool {
        let mut fresh = self.clone();
        fresh.reset_scale();
        fresh.degree_rules != self.degree_rules || fresh.degree_cents != self.degree_cents || !self.keys.is_empty()
    }

    fn degree(&self, note: i32) -> usize {
        (note - self.root as i32).rem_euclid(12) as usize
    }

    pub fn rule(&self, note: i32) -> Rule {
        if let Some((_, r)) = self.keys.iter().find(|(n, _)| *n as i32 == note) {
            return *r;
        }
        self.degree_rules[self.degree(note)]
    }

    /// Sets a note's rule: in every octave (Group Octaves) or on this key only.
    pub fn set_rule(&mut self, note: i32, rule: Rule, all_octaves: bool) {
        if all_octaves {
            let d = self.degree(note);
            self.degree_rules[d] = rule;
            let root = self.root as i32;
            self.keys.retain(|(n, _)| (*n as i32 - root).rem_euclid(12) as usize != d);
        } else {
            let n = note.clamp(0, 127) as u8;
            self.keys.retain(|(k, _)| *k != n);
            if self.degree_rules[self.degree(note)] != rule {
                self.keys.push((n, rule));
            }
        }
    }

    /// A note's tuning (cents away from equal temperament).
    pub fn cents(&self, note: i32) -> f32 {
        self.degree_cents[self.degree(note)]
    }

    pub fn set_cents(&mut self, note: i32, cents: f32) {
        let d = self.degree(note);
        self.degree_cents[d] = cents.clamp(-100.0, 100.0);
    }

    pub fn set_range(&mut self, lo: i32, hi: i32) {
        let lo = lo.clamp(0, 126);
        self.lo = lo;
        self.hi = hi.clamp(lo + 1, 127);
    }

    /// The scale's name, with an asterisk when edited.
    pub fn label(&self) -> String {
        format!("{}{}", self.scale().name, if self.modified() { "*" } else { "" })
    }

    pub fn root_name(&self) -> &'static str {
        NOTE_NAMES[self.root as usize % 12]
    }

    pub fn grid(&self) -> Grid {
        let mut g = Grid { rules: [Rule::Illegal; 128], cents: [0.0; 12], lo: self.lo, hi: self.hi };
        for n in 0..128 {
            g.rules[n] = self.rule(n as i32);
        }
        for pc in 0..12 {
            g.cents[pc] = self.degree_cents[(pc as i32 - self.root as i32).rem_euclid(12) as usize];
        }
        g
    }
}

/// What a voice is corrected to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Resolve {
    /// Left as sung: out of range, a bypassed note, or no legal note anywhere.
    Leave,
    /// Corrected to grid note `note`, whose tuned pitch is `pitch` (MIDI, fractional).
    Note { note: i32, pitch: f32 },
}

/// The grid in the form the correction reads (built from a [`ScaleState`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub rules: [Rule; 128],
    /// Tuning per pitch class (0 = C), cents.
    pub cents: [f32; 12],
    pub lo: i32,
    pub hi: i32,
}

impl Default for Grid {
    fn default() -> Self {
        ScaleState::default().grid()
    }
}

impl Grid {
    /// The tuned pitch of grid note `n` (MIDI, fractional).
    pub fn pitch(&self, n: i32) -> f32 {
        n as f32 + self.cents[n.rem_euclid(12) as usize] / 100.0
    }

    fn rule(&self, n: i32) -> Rule {
        if (0..128).contains(&n) {
            self.rules[n as usize]
        } else {
            Rule::Illegal
        }
    }

    pub fn in_range(&self, pitch: f32) -> bool {
        pitch >= self.lo as f32 - 0.5 && pitch <= self.hi as f32 + 0.5
    }

    /// The grid note whose tuned pitch is nearest to `pitch`, whatever its rule.
    pub fn nearest_note(&self, pitch: f32) -> i32 {
        let c = pitch.round() as i32;
        (c - 2..=c + 2).min_by(|&a, &b| (self.pitch(a) - pitch).abs().total_cmp(&(self.pitch(b) - pitch).abs())).unwrap_or(c)
    }

    /// The nearest target (legal or bypassed) to `pitch` in direction `dir` (-1 down, +1 up,
    /// 0 either way), starting the search from note `from`.
    fn target_from(&self, pitch: f32, from: i32, dir: i32) -> Option<i32> {
        let found = |n: i32| (0..128).contains(&n) && self.rule(n).is_target();
        match dir {
            1 => (from + 1..128).find(|&n| found(n)),
            -1 => (0..from).rev().find(|&n| found(n)),
            _ => {
                let mut best: Option<i32> = None;
                for d in 1..128 {
                    for n in [from - d, from + d] {
                        if found(n) && best.is_none_or(|b| (self.pitch(n) - pitch).abs() < (self.pitch(b) - pitch).abs()) {
                            best = Some(n);
                        }
                    }
                    if best.is_some_and(|b| (self.pitch(b) - pitch).abs() < d as f32 - 1.0) {
                        break;
                    }
                }
                best
            }
        }
    }

    /// Where the rules send a voice sung at `pitch`.
    pub fn resolve(&self, pitch: f32) -> Resolve {
        if !self.in_range(pitch) {
            return Resolve::Leave;
        }
        let g = self.nearest_note(pitch);
        let to = match self.rule(g) {
            Rule::Legal => Some(g),
            Rule::Bypass => None,
            Rule::Illegal => self.target_from(pitch, g, 0),
            Rule::Up => self.target_from(pitch, g, 1).or_else(|| self.target_from(pitch, g, 0)),
            Rule::Down => self.target_from(pitch, g, -1).or_else(|| self.target_from(pitch, g, 0)),
        };
        match to {
            Some(n) => Resolve::Note { note: n, pitch: self.pitch(n) },
            None => Resolve::Leave,
        }
    }

    /// The narrowest detector range that holds the grid's range.
    pub fn vocal_range(&self, a4: f32) -> VocalRange {
        let lo = midi_to_hz(self.lo as f32 - 0.5, a4);
        let hi = midi_to_hz(self.hi as f32 + 0.5, a4);
        let fits = |r: VocalRange| {
            let (a, b) = r.hz();
            a <= lo && b >= hi
        };
        [VocalRange::Soprano, VocalRange::AltoTenor, VocalRange::BaritoneBass, VocalRange::BassInstrument, VocalRange::Instrument]
            .into_iter()
            .filter(|&r| fits(r))
            .min_by(|a, b| {
                let w = |r: VocalRange| (r.hz().1 / r.hz().0).ln();
                w(*a).total_cmp(&w(*b))
            })
            .unwrap_or(if hi <= VocalRange::BassInstrument.hz().1 { VocalRange::BassInstrument } else { VocalRange::Instrument })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn major(root: u8) -> ScaleState {
        ScaleState::from_preset(root, 2)
    }

    #[test]
    fn legal_and_illegal_notes() {
        let g = major(0).grid();
        assert_eq!(g.resolve(60.2), Resolve::Note { note: 60, pitch: 60.0 });
        // C# is illegal in C major: the nearer of C and D
        assert_eq!(g.resolve(61.3), Resolve::Note { note: 62, pitch: 62.0 });
        assert_eq!(g.resolve(60.7), Resolve::Note { note: 60, pitch: 60.0 });
    }

    #[test]
    fn up_and_down_rules() {
        let mut s = major(0);
        s.set_rule(61, Rule::Down, true);
        assert_eq!(s.grid().resolve(61.4), Resolve::Note { note: 60, pitch: 60.0 });
        s.set_rule(61, Rule::Up, true);
        assert_eq!(s.grid().resolve(60.6), Resolve::Note { note: 62, pitch: 62.0 });
        // In every octave
        assert_eq!(s.grid().resolve(73.0), Resolve::Note { note: 74, pitch: 74.0 });
    }

    #[test]
    fn bypassed_notes_are_left_alone_but_still_reached_from_illegal_ones() {
        let mut s = major(0);
        s.set_rule(62, Rule::Bypass, true);
        assert_eq!(s.grid().resolve(61.8), Resolve::Leave);
        // A few cents above the illegal C#: corrected to D, even though D is bypassed
        assert_eq!(s.grid().resolve(61.1), Resolve::Note { note: 62, pitch: 62.0 });
    }

    #[test]
    fn single_key_edits_and_group_octaves() {
        let mut s = major(0);
        s.set_rule(64, Rule::Illegal, false);
        assert_eq!(s.rule(64), Rule::Illegal);
        assert_eq!(s.rule(76), Rule::Legal);
        assert!(s.modified());
        s.reset_scale();
        assert!(!s.modified());
        assert_eq!(s.rule(64), Rule::Legal);
    }

    #[test]
    fn out_of_range_is_left_alone() {
        let mut s = major(0);
        s.set_range(48, 72);
        assert_eq!(s.grid().resolve(40.2), Resolve::Leave);
        assert!(matches!(s.grid().resolve(60.2), Resolve::Note { .. }));
    }

    #[test]
    fn tuned_degrees_move_the_targets() {
        // Rast on C: E is 50 cents flat
        let rast = PRESETS.iter().position(|p| p.name == "Rast").unwrap();
        let s = ScaleState::from_preset(0, rast);
        let g = s.grid();
        assert_eq!(g.resolve(63.6), Resolve::Note { note: 64, pitch: 63.5 });
        // The same scale on D moves the half-flat to F#
        let d = ScaleState::from_preset(2, rast).grid();
        assert!((d.pitch(66) - 65.5).abs() < 1e-6);
    }

    #[test]
    fn user_scale_starts_with_nothing_legal() {
        let s = ScaleState::from_preset(0, USER_SCALE);
        assert_eq!(s.grid().resolve(60.0), Resolve::Leave);
        let mut s = s;
        s.set_rule(67, Rule::Legal, true);
        assert_eq!(s.grid().resolve(64.0), Resolve::Note { note: 67, pitch: 67.0 });
    }

    #[test]
    fn the_detector_range_holds_the_keyboard_range() {
        let mut s = ScaleState::default();
        assert_eq!(s.grid().vocal_range(440.0), VocalRange::Instrument);
        s.set_range(50, 76);
        assert_eq!(s.grid().vocal_range(440.0), VocalRange::AltoTenor);
        s.set_range(30, 60);
        assert_eq!(s.grid().vocal_range(440.0), VocalRange::BassInstrument);
    }

    #[test]
    fn every_preset_is_well_formed() {
        for sc in PRESETS {
            assert!(sc.degrees.iter().all(|&d| d < 12), "{}", sc.name);
            assert!(sc.degrees.is_empty() || sc.degrees[0] == 0, "{}", sc.name);
            assert!(sc.cents.iter().all(|c| c.abs() <= 50.0), "{}", sc.name);
        }
    }
}
