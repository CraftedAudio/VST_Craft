//! Parsing and formatting of user-facing values: frequencies (including note names), gains and
//! percentages.

const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// MIDI note number (C4 = 60, A4 = 440 Hz) for a frequency, as a fractional value.
pub fn freq_to_midi(freq: f64) -> f64 {
    69.0 + 12.0 * (freq / 440.0).log2()
}

pub fn midi_to_freq(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}

/// Formats a frequency as a note name with cents offset, e.g. `"A4 +3"`.
pub fn format_note(freq: f64) -> String {
    let midi = freq_to_midi(freq);
    let nearest = midi.round();
    let cents = ((midi - nearest) * 100.0).round() as i32;
    let idx = (nearest as i64).rem_euclid(12) as usize;
    let octave = (nearest as i64).div_euclid(12) - 1;
    if cents == 0 {
        format!("{}{}", NOTE_NAMES[idx], octave)
    } else {
        format!("{}{} {:+}", NOTE_NAMES[idx], octave, cents)
    }
}

/// Formats a frequency compactly: `"85.3 Hz"`, `"1.25 kHz"`.
pub fn format_freq(freq: f64) -> String {
    if freq >= 10_000.0 {
        format!("{:.1} kHz", freq / 1000.0)
    } else if freq >= 1000.0 {
        format!("{:.2} kHz", freq / 1000.0)
    } else if freq >= 100.0 {
        format!("{:.0} Hz", freq)
    } else {
        format!("{:.1} Hz", freq)
    }
}

/// Parses a note like `"A4"`, `"C#3+13"`, `"Db5 -20"` into a frequency.
fn parse_note(s: &str) -> Option<f64> {
    let mut chars = s.chars().peekable();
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
    let mut semitone = base as i64;
    match chars.peek() {
        Some('#') => {
            semitone += 1;
            chars.next();
        }
        Some('b') => {
            semitone -= 1;
            chars.next();
        }
        _ => {}
    }
    let rest: String = chars.collect();
    let rest = rest.trim();

    // Octave: optional minus sign followed by digits
    let octave_end = rest
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && c == '-')))
        .map(|(i, _)| i)
        .unwrap_or(rest.len());
    let octave: i64 = rest[..octave_end].parse().ok()?;
    let cents_str = rest[octave_end..].trim().replace(' ', "");
    let cents: f64 = if cents_str.is_empty() {
        0.0
    } else {
        cents_str.parse().ok()?
    };

    let midi = (octave + 1) * 12 + semitone;
    Some(midi_to_freq(midi as f64 + cents / 100.0))
}

/// Parses `"1k"`, `"2.5 kHz"`, `"440"`, `"440hz"` or a note name into Hz.
pub fn parse_freq(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if t.chars().next()?.is_ascii_alphabetic() {
        return parse_note(t);
    }
    let lower = t.to_ascii_lowercase().replace(' ', "");
    let lower = lower.trim_end_matches("hz");
    let (num, mult) = match lower.strip_suffix('k') {
        Some(n) => (n, 1000.0),
        None => (lower, 1.0),
    };
    num.parse::<f64>().ok().map(|v| v * mult)
}

/// Parses `"-3"`, `"+4.5 dB"` or a ratio like `"2x"` (= +6.02 dB) into dB.
pub fn parse_db(s: &str) -> Option<f64> {
    let lower = s.trim().to_ascii_lowercase().replace(' ', "");
    if let Some(ratio) = lower.strip_suffix('x') {
        let r: f64 = ratio.parse().ok()?;
        return (r > 0.0).then(|| 20.0 * r.log10());
    }
    lower.trim_end_matches("db").parse().ok()
}

/// Parses `"50%"` into `0.5`.
pub fn parse_percent(s: &str) -> Option<f64> {
    s.trim()
        .strip_suffix('%')
        .and_then(|n| n.trim().parse::<f64>().ok())
        .map(|v| v / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 0.01)
    }

    #[test]
    fn frequencies() {
        assert!(close(parse_freq("1k"), 1000.0));
        assert!(close(parse_freq("2.5 kHz"), 2500.0));
        assert!(close(parse_freq("440hz"), 440.0));
        assert!(close(parse_freq("A4"), 440.0));
        assert!(close(parse_freq("C4"), 261.626));
        assert!(close(parse_freq("A4+100"), 466.164));
        assert!(close(parse_freq("C#3+13"), midi_to_freq(49.13)));
        assert!(close(parse_freq("Db5 -20"), midi_to_freq(72.8)));
        assert!(parse_freq("H4").is_none());
    }

    #[test]
    fn gains_and_percent() {
        assert!(close(parse_db("2x"), 6.0206));
        assert!(close(parse_db("-3 dB"), -3.0));
        assert!(close(parse_percent("50%"), 0.5));
    }

    #[test]
    fn note_formatting() {
        assert_eq!(format_note(440.0), "A4");
        assert_eq!(format_note(261.626), "C4");
        assert_eq!(format_note(midi_to_freq(69.03)), "A4 +3");
    }
}
