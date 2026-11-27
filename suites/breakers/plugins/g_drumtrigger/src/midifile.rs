//! Standard MIDI files for MIDI Capture: one track, the captured hits as short notes placed on
//! the song's beats from bar 1, so the file lines up when dropped at the start of the song.

use crate::session::CaptureEvent;
use std::path::{Path, PathBuf};

/// Ticks per quarter note.
pub const PPQ: u32 = 960;
/// Captured notes are this long (a 32nd note).
const NOTE_TICKS: u32 = PPQ / 8;

fn var_len(mut v: u32, out: &mut Vec<u8>) {
    let mut bytes = [0u8; 5];
    let mut n = 0;
    loop {
        bytes[n] = (v & 0x7F) as u8;
        n += 1;
        v >>= 7;
        if v == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(bytes[i] | if i > 0 { 0x80 } else { 0 });
    }
}

/// The file's bytes (format 0).
pub fn encode(events: &[CaptureEvent], name: &str) -> Vec<u8> {
    let mut sorted: Vec<CaptureEvent> = events.to_vec();
    sorted.sort_by(|a, b| a.beats.total_cmp(&b.beats));
    // (tick, order, bytes): note offs sort before note ons at the same tick
    let mut msgs: Vec<(u32, u8, [u8; 3])> = Vec::new();
    for e in &sorted {
        let tick = (e.beats * PPQ as f64).round().max(0.0) as u32;
        let ch = e.channel.clamp(1, 16) - 1;
        msgs.push((tick, 1, [0x90 | ch, e.note & 0x7F, e.velocity.clamp(1, 127)]));
        msgs.push((tick + NOTE_TICKS, 0, [0x80 | ch, e.note & 0x7F, 0]));
    }
    msgs.sort_by_key(|m| (m.0, m.1));
    let mut track = Vec::new();
    // Track name
    let name = name.as_bytes();
    track.extend_from_slice(&[0x00, 0xFF, 0x03]);
    var_len(name.len() as u32, &mut track);
    track.extend_from_slice(name);
    // Tempo (the first captured hit's)
    let tempo = sorted.first().map_or(120.0, |e| e.tempo).clamp(20.0, 400.0);
    let us = (60_000_000.0 / tempo).round() as u32;
    track.extend_from_slice(&[0x00, 0xFF, 0x51, 0x03, (us >> 16) as u8, (us >> 8) as u8, us as u8]);
    let mut last = 0;
    for (tick, _, bytes) in msgs {
        var_len(tick - last, &mut track);
        track.extend_from_slice(&bytes);
        last = tick;
    }
    track.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&(PPQ as u16).to_be_bytes());
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(track.len() as u32).to_be_bytes());
    out.extend_from_slice(&track);
    out
}

/// A file name without characters Windows refuses.
pub fn safe_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.').to_owned();
    if t.is_empty() { "Drum".into() } else { t }
}

/// Writes the capture as `<dir>/G-DrumTrigger <name>.mid` and returns the path.
pub fn save(events: &[CaptureEvent], name: &str, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("G-DrumTrigger {}.mid", safe_name(name)));
    std::fs::write(&path, encode(events, name))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_valid_file() {
        let ev = |beats: f64, v: u8| CaptureEvent { beats, tempo: 100.0, velocity: v, note: 38, channel: 10 };
        let bytes = encode(&[ev(1.0, 100), ev(0.0, 64), ev(2.5, 127)], "Snare");
        assert_eq!(&bytes[..4], b"MThd");
        assert_eq!(u16::from_be_bytes([bytes[12], bytes[13]]), PPQ as u16);
        let len = u32::from_be_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]) as usize;
        assert_eq!(bytes.len(), 22 + len);
        // Tempo 100 BPM = 600000 us
        let t = bytes.windows(3).position(|w| w == [0xFF, 0x51, 0x03]).unwrap();
        assert_eq!(u32::from_be_bytes([0, bytes[t + 3], bytes[t + 4], bytes[t + 5]]), 600_000);
        // The first note on is at tick 0 on channel 10 with velocity 64
        let on = bytes.windows(3).position(|w| w == [0x99, 38, 64]).unwrap();
        assert_eq!(bytes[on - 1], 0);
        assert!(bytes.ends_with(&[0x00, 0xFF, 0x2F, 0x00]));
        let mut v = Vec::new();
        var_len(PPQ, &mut v);
        assert_eq!(v, vec![0x87, 0x40]);
    }
}
