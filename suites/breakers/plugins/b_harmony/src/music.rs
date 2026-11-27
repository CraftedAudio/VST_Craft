//! Keys, scales, chord maps and note names.
//!
//! Note names follow the convention where middle C (MIDI 60) is C3.

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// "C3" for MIDI 60.
pub fn note_name(midi: i32) -> String {
    format!("{}{}", NOTE_NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 2)
}

/// Parses "C3", "F#2", "Bb4" (middle C = C3).
pub fn parse_note(s: &str) -> Option<i32> {
    let s = s.trim();
    let mut chars = s.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = chars.collect();
    let (accidental, octave) = if let Some(r) = rest.strip_prefix('#') {
        (1, r)
    } else if let Some(r) = rest.strip_prefix('b') {
        (-1, r)
    } else {
        (0, rest.as_str())
    };
    let octave: i32 = octave.trim().parse().ok()?;
    Some(base + accidental + (octave + 2) * 12)
}

/// Scale presets as semitone sets from the key.
pub const SCALES: &[(&str, &[u8])] = &[
    ("Major", &[0, 2, 4, 5, 7, 9, 11]),
    ("Natural Minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
    ("Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("Phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    ("Lydian", &[0, 2, 4, 6, 7, 9, 11]),
    ("Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    ("Locrian", &[0, 1, 3, 5, 6, 8, 10]),
    ("Major Pentatonic", &[0, 2, 4, 7, 9]),
    ("Minor Pentatonic", &[0, 3, 5, 7, 10]),
    ("Blues", &[0, 3, 5, 6, 7, 10]),
    ("Chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
];

/// What the custom scale does with each note: keep it, or move it to the next legal note
/// above or below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteRule {
    Legal,
    Up,
    Down,
}

/// A musical scale in a key, ready to correct notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    /// Rule per pitch class (relative to C, already transposed to the key).
    rules: [NoteRule; 12],
    legal: [bool; 12],
}

impl Scale {
    pub const CHROMATIC: Scale = Scale { rules: [NoteRule::Legal; 12], legal: [true; 12] };

    /// A preset scale in a key: illegal notes go to the nearest legal note (up on ties).
    pub fn preset(key: usize, scale: usize) -> Self {
        let set = SCALES[scale.min(SCALES.len() - 1)].1;
        let mut legal = [false; 12];
        for &s in set {
            legal[(key + s as usize) % 12] = true;
        }
        let mut rules = [NoteRule::Legal; 12];
        for pc in 0..12 {
            if legal[pc] {
                continue;
            }
            let up = (1..12).find(|d| legal[(pc + d) % 12]).unwrap_or(1);
            let down = (1..12).find(|d| legal[(pc + 12 - d) % 12]).unwrap_or(1);
            rules[pc] = if up <= down { NoteRule::Up } else { NoteRule::Down };
        }
        Self { rules, legal }
    }

    /// A custom scale: `rules` per scale degree relative to the key.
    pub fn custom(key: usize, rules_from_key: [NoteRule; 12]) -> Self {
        let mut rules = [NoteRule::Legal; 12];
        for (i, r) in rules_from_key.iter().enumerate() {
            rules[(key + i) % 12] = *r;
        }
        let mut legal = [false; 12];
        for pc in 0..12 {
            legal[pc] = rules[pc] == NoteRule::Legal;
        }
        if !legal.iter().any(|l| *l) {
            return Self::CHROMATIC;
        }
        Self { rules, legal }
    }

    /// What happens to a pitch class (0 = C).
    pub fn rule(&self, pitch_class: usize) -> NoteRule {
        self.rules[pitch_class % 12]
    }

    pub fn is_legal(&self, note: i32) -> bool {
        self.legal[note.rem_euclid(12) as usize]
    }

    /// The legal note for an (integer) note.
    pub fn correct_note(&self, note: i32) -> i32 {
        let mut n = note;
        for _ in 0..12 {
            match self.rules[n.rem_euclid(12) as usize] {
                NoteRule::Legal => return n,
                NoteRule::Up => n += 1,
                NoteRule::Down => n -= 1,
            }
        }
        note
    }

    /// The legal note nearest to a continuous pitch (MIDI, fractional).
    pub fn quantize(&self, pitch: f32) -> f32 {
        let below = pitch.floor() as i32;
        let candidates = [below - 1, below, below + 1, below + 2];
        candidates
            .iter()
            .filter(|n| self.is_legal(**n))
            .min_by(|a, b| (**a as f32 - pitch).abs().total_cmp(&(**b as f32 - pitch).abs()))
            .map(|n| *n as f32)
            .unwrap_or_else(|| self.correct_note(pitch.round() as i32) as f32)
    }

    /// Moves a note by `steps` scale degrees (diatonic interval).
    pub fn step(&self, note: i32, steps: i32) -> i32 {
        let mut n = self.correct_note(note);
        let dir = steps.signum();
        for _ in 0..steps.abs() {
            n += dir;
            while !self.is_legal(n) {
                n += dir;
            }
        }
        n
    }
}

/// An interval in a chord map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Interval {
    /// Scale degrees (follows the key and scale).
    Steps(i8),
    /// Semitones (fixed quality).
    Semis(i8),
}

use Interval::{Semis, Steps};

/// Chord maps: harmonies (the same intervals for every note) and chords (from a single note).
pub const CHORD_MAPS: &[(&str, &[Interval])] = &[
    ("Single Note", &[Steps(0)]),
    // Harmonies
    ("3rd Above", &[Steps(2)]),
    ("3rd Below", &[Steps(-2)]),
    ("5th Above", &[Steps(4)]),
    ("6th Below", &[Steps(-5)]),
    ("Octave Up", &[Steps(7)]),
    ("Octave Down", &[Steps(-7)]),
    ("Octaves", &[Steps(-7), Steps(7)]),
    ("3rd & 5th Above", &[Steps(2), Steps(4)]),
    ("3rds Around", &[Steps(-2), Steps(2)]),
    ("Stacked 3rds", &[Steps(2), Steps(4), Steps(6)]),
    ("Parallel 4ths", &[Semis(5)]),
    ("Parallel 5ths", &[Semis(7)]),
    // Chords
    ("1-3-5", &[Steps(0), Steps(2), Steps(4)]),
    ("1-3-5-8", &[Steps(0), Steps(2), Steps(4), Steps(7)]),
    ("1-3-5-7", &[Steps(0), Steps(2), Steps(4), Steps(6)]),
    ("1-9", &[Steps(0), Steps(8)]),
    ("1-3-5-9", &[Steps(0), Steps(2), Steps(4), Steps(8)]),
    ("Power (1-5-8)", &[Steps(0), Steps(4), Steps(7)]),
    ("Sus2 (1-2-5)", &[Steps(0), Steps(1), Steps(4)]),
    ("Sus4 (1-4-5)", &[Steps(0), Steps(3), Steps(4)]),
    ("Open (1-5-10)", &[Steps(0), Steps(4), Steps(9)]),
    ("Dreamy (1-5-9)", &[Steps(0), Steps(4), Steps(8)]),
    ("Choir", &[Steps(-7), Steps(0), Steps(2), Steps(4)]),
    ("Wide Choir", &[Steps(-7), Steps(-3), Steps(0), Steps(2), Steps(4), Steps(7)]),
    ("Gospel", &[Steps(0), Steps(2), Steps(4), Steps(5), Steps(7)]),
    ("Dark Below", &[Steps(0), Steps(-2), Steps(-4)]),
    ("Major Triad", &[Semis(0), Semis(4), Semis(7)]),
    ("Minor Triad", &[Semis(0), Semis(3), Semis(7)]),
];

/// The notes a chord map triggers for one incoming note, written to `out` (no allocation);
/// returns how many. Without a key and scale, scale degrees count in a major scale built on
/// the incoming note.
pub fn map_note_into(note: i32, map: usize, scale: Option<&Scale>, out: &mut [i32; 8]) -> usize {
    let fallback = Scale::preset(note.rem_euclid(12) as usize, 0);
    let scale = scale.unwrap_or(&fallback);
    let mut n = 0;
    for i in CHORD_MAPS[map.min(CHORD_MAPS.len() - 1)].1.iter().take(8) {
        let v = match *i {
            Steps(s) => scale.step(note, s as i32),
            Semis(s) => note + s as i32,
        };
        if !out[..n].contains(&v) {
            out[n] = v;
            n += 1;
        }
    }
    out[..n].sort_unstable();
    n
}

/// [`map_note_into`] as a vector (for the editor and tests).
pub fn map_note(note: i32, map: usize, scale: Option<&Scale>) -> Vec<i32> {
    let mut out = [0; 8];
    let n = map_note_into(note, map, scale, &mut out);
    out[..n].to_vec()
}

/// Note values for synced times, in quarter notes: 1/64 triplet to 4 bars.
pub const SYNC_NOTES: &[(&str, f32)] = &[
    ("1/64T", 1.0 / 24.0),
    ("1/64", 1.0 / 16.0),
    ("1/32T", 1.0 / 12.0),
    ("1/32", 1.0 / 8.0),
    ("1/16T", 1.0 / 6.0),
    ("1/16", 1.0 / 4.0),
    ("1/8T", 1.0 / 3.0),
    ("1/8", 1.0 / 2.0),
    ("1/4T", 2.0 / 3.0),
    ("1/4", 1.0),
    ("1/2T", 4.0 / 3.0),
    ("1/2", 2.0),
    ("1 Bar", 4.0),
    ("2 Bars", 8.0),
    ("4 Bars", 16.0),
];

/// Index of "1 Bar" (the longest synced delay and glide).
pub const ONE_BAR: usize = 12;

pub fn sync_ms(index: i32, bpm: f32) -> f32 {
    SYNC_NOTES[index.clamp(0, SYNC_NOTES.len() as i32 - 1) as usize].1 * 60_000.0 / bpm.max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(note_name(60), "C3");
        assert_eq!(note_name(43), "G1");
        assert_eq!(parse_note("C3"), Some(60));
        assert_eq!(parse_note("F#2"), Some(54));
        assert_eq!(parse_note("Bb4"), Some(82));
    }

    #[test]
    fn scales_correct_and_step() {
        let d_major = Scale::preset(2, 0);
        assert!(d_major.is_legal(66)); // F#
        assert!(!d_major.is_legal(65)); // F
        assert_eq!(d_major.correct_note(65), 66);
        assert_eq!(d_major.quantize(65.4), 66.0);
        // A 3rd above D is F#, above E is G
        assert_eq!(d_major.step(62, 2), 66);
        assert_eq!(d_major.step(64, 2), 67);
        assert_eq!(d_major.step(62, -7), 50);
        // Custom: only C and G legal, everything else pushed down
        let mut rules = [NoteRule::Down; 12];
        rules[0] = NoteRule::Legal;
        rules[7] = NoteRule::Legal;
        let custom = Scale::custom(0, rules);
        assert_eq!(custom.correct_note(65), 60);
        assert_eq!(custom.correct_note(71), 67);
    }

    #[test]
    fn chord_maps() {
        let c_major = Scale::preset(0, 0);
        assert_eq!(map_note(60, 13, Some(&c_major)), vec![60, 64, 67]);
        // On D the diatonic triad is minor
        assert_eq!(map_note(62, 13, Some(&c_major)), vec![62, 65, 69]);
        // Without a scale, a major triad on the note
        assert_eq!(map_note(62, 13, None), vec![62, 66, 69]);
        assert_eq!(map_note(60, CHORD_MAPS.len() - 1, Some(&c_major)), vec![60, 63, 67]);
    }
}
