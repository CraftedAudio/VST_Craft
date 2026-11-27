//! Graph mode's document: the tracked pitch, the correction objects, recorded MIDI, the time
//! warp and the audio captured for time correction, plus the editor's preferences.
//!
//! The document is saved with the project (pitch packed compactly). Audio captured with Track
//! Pitch & Time is written to WAV files under `Documents\Aldebaran Audio\VocalPitch Pro\
//! Captures` and only their paths are saved; a project moved to another computer needs that
//! folder too.

use aldebaran_dsp::graph::{Defaults, MidiNote, Object, PackedTrack, Track};
use aldebaran_dsp::warp::Warp;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Audio chunks are this long (samples).
pub const CHUNK: usize = 1 << 15;

static VERSIONS: AtomicU64 = AtomicU64::new(1);

/// A version number no other document state has had.
pub fn fresh_version() -> u64 {
    VERSIONS.fetch_add(1, Ordering::Relaxed)
}

/// Audio captured in one pass of Track Pitch & Time: from timeline sample `start`, in chunks.
#[derive(Debug, Clone, Default)]
pub struct Segment {
    pub start: i64,
    pub len: usize,
    pub channels: usize,
    pub chunks: [Vec<Arc<Vec<f32>>>; 2],
    /// The WAV file holding it (once written).
    pub file: Option<String>,
}

impl Segment {
    pub fn new(start: i64, channels: usize) -> Self {
        Self { start, len: 0, channels: channels.clamp(1, 2), chunks: [Vec::new(), Vec::new()], file: None }
    }

    pub fn end(&self) -> i64 {
        self.start + self.len as i64
    }

    /// Appends samples (per channel slices of equal length).
    pub fn append(&mut self, frames: &[[f32; 2]]) {
        for f in frames {
            let i = self.len;
            let (c, k) = (i / CHUNK, i % CHUNK);
            for ch in 0..self.channels {
                if self.chunks[ch].len() <= c {
                    self.chunks[ch].push(Arc::new(vec![0.0; CHUNK]));
                }
                Arc::make_mut(&mut self.chunks[ch][c])[k] = f[ch];
            }
            self.len += 1;
        }
    }

    #[inline]
    pub fn sample(&self, ch: usize, pos: i64) -> f32 {
        let i = pos - self.start;
        if i < 0 || i as usize >= self.len {
            return 0.0;
        }
        let i = i as usize;
        let ch = ch.min(self.channels - 1);
        self.chunks[ch][i / CHUNK][i % CHUNK]
    }
}

/// A capture file reference as saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureFile {
    pub path: String,
    pub start: i64,
}

/// What the editor shows and how Graph mode behaves (saved per instance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub auto_scroll: bool,
    pub page_scroll: bool,
    pub snap_to_note: bool,
    pub play_tone: bool,
    pub bars_beats: bool,
    pub show_wave_main: bool,
    pub show_wave_graph: bool,
    pub show_midi: bool,
    pub pitch_lanes: bool,
    pub show_input: bool,
    pub show_output: bool,
    pub cursor_line: bool,
    pub waveform_dual: bool,
    /// 0 notes, 1 curves, 2 curves from Auto mode, 3 nothing.
    pub after_tracking: u8,
    pub defaults: Defaults,
    pub tooltips: bool,
    pub detune_hz: bool,
    pub labels_all_keys: bool,
    pub info_bar: bool,
    pub density: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            auto_scroll: true,
            page_scroll: false,
            snap_to_note: true,
            play_tone: false,
            bars_beats: false,
            show_wave_main: true,
            show_wave_graph: true,
            show_midi: true,
            pitch_lanes: true,
            show_input: true,
            show_output: true,
            cursor_line: false,
            waveform_dual: false,
            after_tracking: 0,
            defaults: Defaults::default(),
            tooltips: false,
            detune_hz: true,
            labels_all_keys: true,
            info_bar: true,
            density: 0.5,
        }
    }
}

/// The saved form.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    hop: u32,
    track: PackedTrack,
    objects: Vec<Object>,
    midi: Vec<MidiNote>,
    warp: Warp,
    time_enabled: bool,
    captures: Vec<CaptureFile>,
    next_id: u64,
}

#[derive(Debug, Clone)]
pub struct GraphDoc {
    /// Samples per hop (fixed when the first pitch is tracked).
    pub hop: u32,
    pub track: Track,
    pub objects: Vec<Object>,
    pub midi: Vec<MidiNote>,
    pub warp: Warp,
    pub time_enabled: bool,
    pub segments: Vec<Segment>,
    /// Capture files not loaded yet (after a project load).
    pub pending_files: Vec<CaptureFile>,
    /// Capture files that couldn't be found (kept, so an import can bring them back).
    pub missing: Vec<CaptureFile>,
    pub next_id: u64,
    /// Changes whenever anything that affects the sound changes (and on every load).
    pub version: u64,
    /// Changes when the captured audio changes.
    pub audio_version: u64,
}

impl Default for GraphDoc {
    fn default() -> Self {
        Self {
            hop: 0,
            track: Track::default(),
            objects: Vec::new(),
            midi: Vec::new(),
            warp: Warp::default(),
            time_enabled: true,
            segments: Vec::new(),
            pending_files: Vec::new(),
            missing: Vec::new(),
            next_id: 0,
            version: fresh_version(),
            audio_version: fresh_version(),
        }
    }
}

impl GraphDoc {
    pub fn touch(&mut self) {
        self.version = fresh_version();
    }

    /// Clears what the Clear menu's item names.
    pub fn clear(&mut self, objects: bool, time: bool, all: bool) {
        if objects || all {
            self.objects.clear();
        }
        if time || all {
            self.warp = Warp::default();
        }
        if all {
            self.track = Track::default();
            self.midi.clear();
            self.segments.clear();
            self.pending_files.clear();
            self.missing.clear();
            self.audio_version = fresh_version();
        }
        self.touch();
    }
}

impl Serialize for GraphDoc {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut captures: Vec<CaptureFile> = self.segments.iter().filter_map(|g| g.file.clone().map(|path| CaptureFile { path, start: g.start })).collect();
        captures.extend(self.pending_files.iter().chain(&self.missing).cloned());
        Saved {
            hop: self.hop,
            track: self.track.pack(),
            objects: self.objects.clone(),
            midi: self.midi.clone(),
            warp: self.warp.clone(),
            time_enabled: self.time_enabled,
            captures,
            next_id: self.next_id,
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for GraphDoc {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = Saved::deserialize(d)?;
        Ok(GraphDoc {
            hop: s.hop,
            track: Track::unpack(&s.track),
            objects: s.objects,
            midi: s.midi,
            warp: s.warp,
            time_enabled: s.time_enabled,
            segments: Vec::new(),
            pending_files: s.captures,
            missing: Vec::new(),
            next_id: s.next_id,
            version: fresh_version(),
            audio_version: fresh_version(),
        })
    }
}

/// The folder capture files go in.
pub fn captures_dir() -> Option<PathBuf> {
    let base = craft_gui::presets::plugin_dir(crate::factory::PLUGIN)?;
    Some(base.join("Captures"))
}

/// Writes a segment to a new WAV file; returns its path.
pub fn write_wav(seg: &Segment, sr: f32) -> Option<String> {
    let dir = captures_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("capture_{stamp}_{}.wav", fresh_version()));
    let spec = hound::WavSpec { channels: seg.channels as u16, sample_rate: sr.round() as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&path, spec).ok()?;
    for i in 0..seg.len as i64 {
        for ch in 0..seg.channels {
            w.write_sample(seg.sample(ch, seg.start + i)).ok()?;
        }
    }
    w.finalize().ok()?;
    Some(path.to_string_lossy().into_owned())
}

/// Reads a capture file back into a segment (looking in the Captures folder when the saved
/// path is gone).
pub fn read_wav(file: &CaptureFile) -> Option<Segment> {
    let path = crate::captures::resolve(&file.path)?;
    let mut r = hound::WavReader::open(&path).ok()?;
    let spec = r.spec();
    let channels = spec.channels.clamp(1, 2) as usize;
    let mut seg = Segment::new(file.start, channels);
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().filter_map(Result::ok).map(|v| v as f32 * scale).collect()
        }
    };
    let src_ch = spec.channels as usize;
    let frames: Vec<[f32; 2]> = samples.chunks(src_ch).map(|f| [f[0], *f.get(1).unwrap_or(&f[0])]).collect();
    seg.append(&frames);
    seg.file = Some(path.to_string_lossy().into_owned());
    Some(seg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aldebaran_dsp::graph::Shape;

    #[test]
    fn a_document_survives_saving() {
        let mut d = GraphDoc { hop: 144, ..GraphDoc::default() };
        for i in 0..100 {
            d.track.write(500 + i, (i > 10).then_some(57.0 + i as f32 * 0.01), -0.2, 0.3);
        }
        d.objects.push(Object { id: 7, start: 520.0, end: 580.0, shape: Shape::Note { pitch: 57.0 }, retune_ms: 15.0, vibrato: -0.5, formant: 1.0 });
        d.warp = Warp { anchors: vec![(0.0, 0.0), (1000.0, 1200.0), (2000.0, 2000.0)] };
        d.pending_files.push(CaptureFile { path: "x.wav".into(), start: 72_000 });
        let json = serde_json::to_string(&d).unwrap();
        let back: GraphDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hop, 144);
        assert_eq!(back.objects, d.objects);
        assert_eq!(back.warp, d.warp);
        assert_eq!(back.track.pitch.len(), 100);
        assert_eq!(back.pending_files.len(), 1);
        assert_ne!(back.version, d.version);
    }

    #[test]
    fn segments_store_and_read_audio() {
        let mut s = Segment::new(1000, 2);
        let frames: Vec<[f32; 2]> = (0..(CHUNK + 10)).map(|i| [i as f32, -(i as f32)]).collect();
        s.append(&frames);
        assert_eq!(s.sample(0, 1000 + CHUNK as i64 + 3), (CHUNK + 3) as f32);
        assert_eq!(s.sample(1, 1005), -5.0);
        assert_eq!(s.sample(0, 999), 0.0);
    }
}
