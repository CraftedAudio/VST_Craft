//! Notes, keys and scales, and the set of notes a voice may be tuned to.
//!
//! Notes are MIDI numbers; names follow the convention where middle C (MIDI 60) is C3.
//!
//! Every note is in one of three states: **Included** (a tuning target), **Removed** (not a
//! target: a voice near it goes to the nearest note that isn't removed) or **Bypassed** (a voice
//! nearest to it is left alone). A key and scale give each note a default state; per-note edits
//! override it.

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
/// Flat spellings, for keys that read better that way.
pub const FLAT_NAMES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];

/// The note's name and octave (middle C, MIDI 60, is C3).
pub fn note_name(midi: i32) -> String {
    format!("{}{}", NOTE_NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 2)
}

/// Hz to a (fractional) MIDI note, with A4 (MIDI 69) at `a4` Hz.
pub fn hz_to_midi(hz: f32, a4: f32) -> f32 {
    69.0 + 12.0 * (hz / a4).log2()
}

pub fn midi_to_hz(midi: f32, a4: f32) -> f32 {
    a4 * ((midi - 69.0) / 12.0).exp2()
}

/// The reference pitch for a detune in cents (0 = 440 Hz).
pub fn a4_for_detune(cents: f32) -> f32 {
    440.0 * (cents / 1200.0).exp2()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoteState {
    #[default]
    Included,
    Removed,
    Bypassed,
}

/// The scales, in menu order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scale {
    #[default]
    Chromatic,
    Major,
    Minor,
    HarmonicMinor,
    MelodicMinor,
    Blues,
    PentatonicMajor,
    PentatonicMinor,
    Diminished,
    WholeTone,
    Dorian,
    Phrygian,
    Lydian,
    Mixolydian,
    Locrian,
}

impl Scale {
    pub const ALL: [Scale; 15] = [
        Scale::Chromatic,
        Scale::Major,
        Scale::Minor,
        Scale::HarmonicMinor,
        Scale::MelodicMinor,
        Scale::Blues,
        Scale::PentatonicMajor,
        Scale::PentatonicMinor,
        Scale::Diminished,
        Scale::WholeTone,
        Scale::Dorian,
        Scale::Phrygian,
        Scale::Lydian,
        Scale::Mixolydian,
        Scale::Locrian,
    ];

    /// Semitones above the key that belong to the scale.
    pub fn steps(self) -> &'static [u8] {
        match self {
            Scale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Scale::MelodicMinor => &[0, 2, 3, 5, 7, 9, 11],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
            Scale::PentatonicMajor => &[0, 2, 4, 7, 9],
            Scale::PentatonicMinor => &[0, 3, 5, 7, 10],
            // Half step, whole step, ...
            Scale::Diminished => &[0, 1, 3, 4, 6, 7, 9, 10],
            Scale::WholeTone => &[0, 2, 4, 6, 8, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Scale::Lydian => &[0, 2, 4, 6, 7, 9, 11],
            Scale::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Scale::Locrian => &[0, 1, 3, 5, 6, 8, 10],
        }
    }

    /// Bit `n` set when pitch class `n` (0 = C) is in the scale on `key` (0 = C).
    pub fn mask(self, key: u8) -> u16 {
        self.steps().iter().fold(0u16, |m, &s| m | 1 << ((key as u16 + s as u16) % 12))
    }

    /// Whether flat spellings suit this key and scale (the key signature has flats).
    pub fn prefers_flats(self, key: u8) -> bool {
        // The major key whose signature this scale shares
        let relative_major = match self {
            Scale::Minor | Scale::HarmonicMinor | Scale::MelodicMinor | Scale::Blues | Scale::PentatonicMinor => (key + 3) % 12,
            Scale::Dorian => (key + 10) % 12,
            Scale::Phrygian => (key + 8) % 12,
            Scale::Lydian => (key + 7) % 12,
            Scale::Mixolydian => (key + 5) % 12,
            Scale::Locrian => (key + 1) % 12,
            _ => key,
        };
        matches!(relative_major, 1 | 3 | 5 | 8 | 10)
    }
}

/// Per-note overrides of the scale (as stored in the plugin's note parameters).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Override {
    /// The scale decides.
    #[default]
    Scale,
    Included,
    Removed,
    Bypassed,
}

impl Override {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Override::Included,
            2 => Override::Removed,
            3 => Override::Bypassed,
            _ => Override::Scale,
        }
    }

    pub fn index(self) -> i32 {
        self as i32
    }
}

/// The state of every MIDI note.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Targets {
    pub states: [NoteState; 128],
}

impl Default for Targets {
    fn default() -> Self {
        Self { states: [NoteState::Included; 128] }
    }
}

impl Targets {
    /// From a key and scale, with per-note overrides (`overrides(note)`).
    pub fn from_scale(key: u8, scale: Scale, overrides: impl Fn(i32) -> Override) -> Self {
        let mask = scale.mask(key);
        let mut states = [NoteState::Removed; 128];
        for (n, s) in states.iter_mut().enumerate() {
            let in_scale = mask & (1 << (n % 12)) != 0;
            *s = match overrides(n as i32) {
                Override::Scale if in_scale => NoteState::Included,
                Override::Scale => NoteState::Removed,
                Override::Included => NoteState::Included,
                Override::Removed => NoteState::Removed,
                Override::Bypassed => NoteState::Bypassed,
            };
        }
        Self { states }
    }

    /// Only the given notes are targets (MIDI notes held). With `all_octaves`, a held note
    /// makes its pitch class a target in every octave.
    pub fn from_held(held: &[u64; 2], all_octaves: bool) -> Self {
        let is_held = |n: usize| held[n / 64] & (1 << (n % 64)) != 0;
        let mut classes = 0u16;
        if all_octaves {
            for n in 0..128 {
                if is_held(n) {
                    classes |= 1 << (n % 12);
                }
            }
        }
        let mut states = [NoteState::Removed; 128];
        for (n, s) in states.iter_mut().enumerate() {
            if is_held(n) || classes & (1 << (n % 12)) != 0 {
                *s = NoteState::Included;
            }
        }
        Self { states }
    }

    /// From a key and scale with two layers of edits: per scale degree (`degree(pc)`, applies to
    /// every octave of a scale note: Included, Bypassed or Removed) and per key (`keys(note)`,
    /// overrides both).
    pub fn from_scale_edits(key: u8, scale: Scale, degree: impl Fn(u8) -> NoteState, keys: impl Fn(i32) -> Override) -> Self {
        let mask = scale.mask(key);
        let mut states = [NoteState::Removed; 128];
        for (n, s) in states.iter_mut().enumerate() {
            let pc = (n % 12) as u8;
            let base = if mask & (1 << pc) != 0 { degree(pc) } else { NoteState::Removed };
            *s = match keys(n as i32) {
                Override::Scale => base,
                Override::Included => NoteState::Included,
                Override::Removed => NoteState::Removed,
                Override::Bypassed => NoteState::Bypassed,
            };
        }
        Self { states }
    }

    pub fn any_target(&self) -> bool {
        self.states.iter().any(|s| *s != NoteState::Removed)
    }

    /// The note nearest to `pitch` that isn't removed, and its state. None if every note is
    /// removed. Ties go to the lower note.
    pub fn nearest(&self, pitch: f32) -> Option<(i32, NoteState)> {
        let center = pitch.round().clamp(0.0, 127.0) as i32;
        let mut best: Option<(i32, f32)> = None;
        for d in 0..128 {
            for n in [center - d, center + d] {
                if !(0..128).contains(&n) || self.states[n as usize] == NoteState::Removed {
                    continue;
                }
                let dist = (pitch - n as f32).abs();
                if best.is_none_or(|(b, bd)| dist < bd - 1e-6 || ((dist - bd).abs() <= 1e-6 && n < b)) {
                    best = Some((n, dist));
                }
            }
            // Nothing further away can be nearer
            if let Some((_, bd)) = best {
                if (d as f32) > bd + 1.0 {
                    break;
                }
            }
        }
        best.map(|(n, _)| (n, self.states[n as usize]))
    }
}

/// `note` moved by `steps` degrees of the scale in `mask` (bit per pitch class). A note outside
/// the scale first goes to the nearest scale note below. An empty mask moves by semitones.
pub fn step_in_scale(note: i32, steps: i32, mask: u16) -> i32 {
    if mask == 0 {
        return note + steps;
    }
    let in_scale = |n: i32| mask & (1 << n.rem_euclid(12)) != 0;
    let mut n = note;
    while !in_scale(n) {
        n -= 1;
    }
    let dir = steps.signum();
    for _ in 0..steps.abs() {
        n += dir;
        while !in_scale(n) {
            n += dir;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_the_scale() {
        let c_major = Scale::Major.mask(0);
        // A third above C is E, a third above D is F, a fifth below C is F
        assert_eq!(step_in_scale(60, 2, c_major), 64);
        assert_eq!(step_in_scale(62, 2, c_major), 65);
        assert_eq!(step_in_scale(60, -4, c_major), 53);
        assert_eq!(step_in_scale(60, 7, c_major), 72);
        assert_eq!(step_in_scale(61, 0, c_major), 60);
        assert_eq!(step_in_scale(60, 4, 0), 64);
    }

    #[test]
    fn degree_and_key_edits_layer() {
        // C major with E bypassed in every octave, and one G removed on the keyboard
        let t = Targets::from_scale_edits(0, Scale::Major, |pc| if pc == 4 { NoteState::Bypassed } else { NoteState::Included }, |n| if n == 67 { Override::Removed } else { Override::Scale });
        assert_eq!(t.states[64], NoteState::Bypassed);
        assert_eq!(t.states[76], NoteState::Bypassed);
        assert_eq!(t.states[67], NoteState::Removed);
        assert_eq!(t.states[79], NoteState::Included);
        assert_eq!(t.states[61], NoteState::Removed);
    }

    #[test]
    fn names_put_middle_c_on_c3() {
        assert_eq!(note_name(60), "C3");
        assert_eq!(note_name(69), "A3");
        assert_eq!(note_name(0), "C-2");
    }

    #[test]
    fn scales_on_a_key() {
        // B flat major: Bb C D Eb F G A
        let m = Scale::Major.mask(10);
        let want = [10, 0, 2, 3, 5, 7, 9].iter().fold(0u16, |a, &n| a | 1 << n);
        assert_eq!(m, want);
        assert!(Scale::Major.prefers_flats(10));
        assert!(!Scale::Major.prefers_flats(7));
        for s in Scale::ALL {
            assert!(s.steps().contains(&0), "{s:?}");
        }
    }

    #[test]
    fn the_nearest_note_skips_removed_ones() {
        let t = Targets::from_scale(0, Scale::Major, |_| Override::Scale);
        // C# (61) is removed in C major: 61.2 goes to the nearer of C and D
        assert_eq!(t.nearest(61.2), Some((62, NoteState::Included)));
        assert_eq!(t.nearest(60.9), Some((60, NoteState::Included)));
        // A bypassed note wins when it's nearest
        let b = Targets::from_scale(0, Scale::Major, |n| if n == 64 { Override::Bypassed } else { Override::Scale });
        assert_eq!(b.nearest(63.8), Some((64, NoteState::Bypassed)));
    }

    #[test]
    fn held_notes_are_the_only_targets() {
        let mut held = [0u64; 2];
        held[0] |= 1 << 62;
        let t = Targets::from_held(&held, false);
        assert_eq!(t.nearest(50.0), Some((62, NoteState::Included)));
        let all = Targets::from_held(&held, true);
        assert_eq!(all.nearest(50.0), Some((50, NoteState::Included)));
        assert!(!Targets::from_held(&[0, 0], true).any_target());
    }
}
