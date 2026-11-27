//! Note values for tempo-synced times (delays, releases, LFOs).

/// Note values with their length in quarter notes, from 1/64 to 2/1 (T = triplet, D = dotted).
pub const NOTES: &[(&str, f32)] = &[
    ("1/64", 1.0 / 16.0),
    ("1/32T", 1.0 / 12.0),
    ("1/64D", 3.0 / 32.0),
    ("1/32", 1.0 / 8.0),
    ("1/16T", 1.0 / 6.0),
    ("1/32D", 3.0 / 16.0),
    ("1/16", 1.0 / 4.0),
    ("1/8T", 1.0 / 3.0),
    ("1/16D", 3.0 / 8.0),
    ("1/8", 1.0 / 2.0),
    ("1/4T", 2.0 / 3.0),
    ("1/8D", 3.0 / 4.0),
    ("1/4", 1.0),
    ("1/2T", 4.0 / 3.0),
    ("1/4D", 3.0 / 2.0),
    ("1/2", 2.0),
    ("1/1T", 8.0 / 3.0),
    ("1/2D", 3.0),
    ("1/1", 4.0),
    ("1/1D", 6.0),
    ("2/1", 8.0),
];

/// Index of a note value by name (case-insensitive), e.g. "1/8D".
pub fn note_index(name: &str) -> Option<usize> {
    NOTES.iter().position(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
}

/// Milliseconds for the note value at `index` at `bpm`.
pub fn note_ms(index: i32, bpm: f32) -> f32 {
    let beats = NOTES[index.clamp(0, NOTES.len() as i32 - 1) as usize].1;
    beats * 60_000.0 / bpm.max(1.0)
}

/// The note value closest to `ms` at `bpm` (compared in octaves).
pub fn nearest_note(ms: f32, bpm: f32) -> i32 {
    let beats = (ms * bpm / 60_000.0).max(1e-6);
    let mut best = (0, f32::MAX);
    for (i, &(_, b)) in NOTES.iter().enumerate() {
        let d = (b / beats).log2().abs();
        if d < best.1 {
            best = (i as i32, d);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(note_index("1/8d"), Some(11));
        assert!((note_ms(12, 120.0) - 500.0).abs() < 1e-3);
        assert_eq!(nearest_note(500.0, 120.0), 12);
        assert_eq!(nearest_note(380.0, 120.0), 11);
    }
}
