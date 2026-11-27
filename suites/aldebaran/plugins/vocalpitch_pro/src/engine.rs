//! The plumbing between the audio thread, a background worker and the editor.
//!
//! - While tracking, the audio thread sends what it hears (pitch per hop, waveform peaks, the
//!   audio itself for Pitch & Time, MIDI notes) through a lock-free ring to the **worker**, which
//!   files it in the [`GraphDoc`].
//! - Whenever the document changes, the worker renders the objects into a correction table and
//!   hands it (with the time warp) to the audio thread as an `Arc`, with no allocation on the
//!   audio thread. Tables the audio thread is done with come back to the worker to be freed.
//! - When a Pitch & Time pass ends, the worker writes its audio to a WAV file; after a project
//!   loads, it reads those files back.

use crate::graph_doc::{read_wav, write_wav, GraphDoc, Segment};
use aldebaran_dsp::graph::{render, MidiNote, Render};
use aldebaran_dsp::tuner::TRACE_LEN;
use aldebaran_dsp::warp::Warp;
use atomic_float::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Tracking states.
pub const TRACK_OFF: u8 = 0;
pub const TRACK_PITCH: u8 = 1;
pub const TRACK_PITCH_TIME: u8 = 2;

/// Detection requests from the editor.
pub const REQ_NONE: u8 = 0;
pub const REQ_START: u8 = 1;
pub const REQ_CANCEL: u8 = 2;
pub const RANGE_NOTHING: i32 = -2;

/// Frames of audio per capture message.
pub const AUDIO_FRAMES: usize = 64;

pub enum Capture {
    /// The tracked pitch (MIDI or NaN) of timeline sample `at`.
    Pitch { at: i64, pitch: f32 },
    /// Waveform peaks of the hop starting at timeline sample `at`.
    Peak { at: i64, lo: f32, hi: f32 },
    /// Audio frames from timeline sample `at`.
    Audio { at: i64, len: usize, channels: usize, frames: [[f32; 2]; AUDIO_FRAMES] },
    Midi { at: i64, note: u8, on: bool },
    /// A tracking pass ended.
    Stop,
}

/// What the audio thread plays in graph mode.
#[derive(Default)]
pub struct Published {
    pub render: Render,
    pub warp: Warp,
    pub time_enabled: bool,
    /// Samples per hop.
    pub hop: u32,
    pub segments: Vec<Segment>,
}

/// State shared between the audio thread, the worker and the editor.
pub struct Shared {
    pub detected: AtomicF32,
    pub output: AtomicF32,
    pub target: AtomicF32,
    pub change_cents: AtomicF32,
    pub vibrato_depth: AtomicF32,
    pub trace: [AtomicF32; TRACE_LEN],
    pub trace_pos: AtomicUsize,
    pub held: [AtomicU64; 2],
    pub latency_ms: AtomicF32,
    pub latency: AtomicUsize,
    pub mono: AtomicBool,
    pub stereo_out: AtomicBool,
    pub sample_rate: AtomicF32,
    pub key_request: AtomicU8,
    pub key_progress: AtomicF32,
    pub key_result: AtomicI32,
    pub range_request: AtomicU8,
    pub range_progress: AtomicF32,
    pub range_result: AtomicI32,
    /// Graph mode: the transport.
    pub playing: AtomicBool,
    pub playhead: AtomicI64,
    pub tempo: AtomicF32,
    pub sig_num: AtomicU8,
    /// Tracking requested by the editor (TRACK_*).
    pub tracking: AtomicU8,
    /// A tone to play while a note is dragged (Hz; NaN for none).
    pub tone_hz: AtomicF32,
    /// Harmony voices' loudest level since the editor last looked.
    pub harmony_peak: [AtomicF32; 4],
    /// Time correction ran past the 10:1 limit (shown briefly).
    pub repaint: RepaintNotifier,
    /// The worker's latest render, for the editor's green curve.
    pub latest: Mutex<Option<Arc<Published>>>,
    /// Samples per hop at the current rate.
    pub hop: AtomicUsize,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            detected: AtomicF32::new(f32::NAN),
            output: AtomicF32::new(f32::NAN),
            target: AtomicF32::new(f32::NAN),
            change_cents: AtomicF32::new(0.0),
            vibrato_depth: AtomicF32::new(0.0),
            trace: std::array::from_fn(|_| AtomicF32::new(0.0)),
            trace_pos: AtomicUsize::new(0),
            held: [AtomicU64::new(0), AtomicU64::new(0)],
            latency_ms: AtomicF32::new(0.0),
            latency: AtomicUsize::new(0),
            mono: AtomicBool::new(false),
            stereo_out: AtomicBool::new(true),
            sample_rate: AtomicF32::new(48_000.0),
            key_request: AtomicU8::new(REQ_NONE),
            key_progress: AtomicF32::new(-1.0),
            key_result: AtomicI32::new(-1),
            range_request: AtomicU8::new(REQ_NONE),
            range_progress: AtomicF32::new(-1.0),
            range_result: AtomicI32::new(-1),
            playing: AtomicBool::new(false),
            playhead: AtomicI64::new(0),
            tempo: AtomicF32::new(120.0),
            sig_num: AtomicU8::new(4),
            tracking: AtomicU8::new(TRACK_OFF),
            tone_hz: AtomicF32::new(f32::NAN),
            harmony_peak: std::array::from_fn(|_| AtomicF32::new(0.0)),
            repaint: RepaintNotifier::new(),
            latest: Mutex::new(None),
            hop: AtomicUsize::new(144),
        }
    }
}

/// The background worker. Dropping it stops the thread.
pub struct Worker {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    id: u64,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        crate::captures::unregister(self.id);
    }
}

struct WorkerState {
    doc: Arc<RwLock<GraphDoc>>,
    shared: Arc<Shared>,
    captures: rtrb::Consumer<Capture>,
    publish: rtrb::Producer<Arc<Published>>,
    returned: rtrb::Consumer<Arc<Published>>,
    /// The segment being captured.
    open: Option<Segment>,
    open_notes: [Option<f64>; 128],
    rendered: u64,
    audio_seen: u64,
    /// A table that couldn't be sent yet.
    unsent: Option<Arc<Published>>,
    /// This instance's key in the register of capture files in use.
    id: u64,
    /// The files last registered, and when the files were last checked to be on disk.
    registered: Vec<String>,
    checked: std::time::Instant,
}

impl Worker {
    pub fn spawn(doc: Arc<RwLock<GraphDoc>>, shared: Arc<Shared>, captures: rtrb::Consumer<Capture>, publish: rtrb::Producer<Arc<Published>>, returned: rtrb::Consumer<Arc<Published>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let id = crate::graph_doc::fresh_version();
        let mut st = WorkerState {
            doc,
            shared,
            captures,
            publish,
            returned,
            open: None,
            open_notes: [None; 128],
            rendered: 0,
            audio_seen: 0,
            unsent: None,
            id,
            registered: Vec::new(),
            checked: std::time::Instant::now(),
        };
        let handle = std::thread::Builder::new()
            .name("VocalPitch Pro worker".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    st.tick();
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
            })
            .ok();
        Self { stop, handle, id }
    }
}

/// Files a captured segment, dropping older ones it covers completely (the newest audio is the
/// one played, so they'd only take up memory; their files become unused).
fn add_segment(doc: &mut GraphDoc, seg: Segment) {
    if seg.len == 0 {
        return;
    }
    doc.segments.retain(|s| s.start < seg.start || s.end() > seg.end());
    doc.segments.push(seg);
}

impl WorkerState {
    fn tick(&mut self) {
        // Free what the audio thread has finished with
        while let Ok(old) = self.returned.pop() {
            drop(old);
        }
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let hop = self.shared.hop.load(Ordering::Relaxed).max(1) as i64;
        let mut changed = false;
        let mut stopped = false;
        if !self.captures.is_empty() {
            let mut doc = self.doc.write().unwrap_or_else(|e| e.into_inner());
            if doc.hop == 0 || doc.track.is_empty() {
                doc.hop = hop as u32;
            }
            let dhop = doc.hop.max(1) as i64;
            while let Ok(c) = self.captures.pop() {
                match c {
                    Capture::Pitch { at, pitch } => {
                        let h = at.div_euclid(dhop);
                        let i = h - doc.track.start;
                        let (lo, hi) = if !doc.track.is_empty() && i >= 0 && (i as usize) < doc.track.lo.len() { (doc.track.lo[i as usize], doc.track.hi[i as usize]) } else { (0.0, 0.0) };
                        doc.track.write(h, pitch.is_finite().then_some(pitch), lo, hi);
                        changed = true;
                    }
                    Capture::Peak { at, lo, hi } => {
                        let h = at.div_euclid(dhop);
                        let p = doc.track.pitch_at(h);
                        doc.track.write(h, p, lo, hi);
                    }
                    Capture::Audio { at, len, channels, frames } => {
                        let seg = self.open.get_or_insert_with(|| Segment::new(at, channels));
                        // A jump in the timeline starts a new segment
                        if at != seg.end() {
                            if let Some(done) = self.open.take() {
                                add_segment(&mut doc, done);
                            }
                            self.open = Some(Segment::new(at, channels));
                        }
                        if let Some(seg) = self.open.as_mut() {
                            seg.append(&frames[..len]);
                        }
                    }
                    Capture::Midi { at, note, on } => {
                        let t = at as f64 / dhop as f64;
                        let n = note as usize & 127;
                        if on {
                            self.open_notes[n] = Some(t);
                        } else if let Some(start) = self.open_notes[n].take() {
                            doc.midi.push(MidiNote { start, end: t, note });
                        }
                    }
                    Capture::Stop => stopped = true,
                }
            }
            if stopped {
                // Close the pass: notes still held end here, the audio becomes a segment
                if let Some(seg) = self.open.take() {
                    if seg.len > 0 {
                        add_segment(&mut doc, seg);
                        doc.audio_version = crate::graph_doc::fresh_version();
                    }
                }
                self.open_notes = [None; 128];
            }
            if changed || stopped {
                doc.touch();
            }
        }
        // Write new captures to disk, read saved ones back
        self.files(sr);
        self.publish_render();
    }

    fn files(&mut self, sr: f32) {
        let (unsaved, pending) = {
            let doc = self.doc.read().unwrap_or_else(|e| e.into_inner());
            (doc.segments.iter().any(|s| s.file.is_none()), !doc.pending_files.is_empty())
        };
        if unsaved && self.shared.tracking.load(Ordering::Relaxed) == TRACK_OFF {
            let segs: Vec<(usize, Segment)> = {
                let doc = self.doc.read().unwrap_or_else(|e| e.into_inner());
                doc.segments.iter().enumerate().filter(|(_, s)| s.file.is_none()).map(|(i, s)| (i, s.clone())).collect()
            };
            for (i, seg) in segs {
                let path = write_wav(&seg, sr).unwrap_or_default();
                let mut doc = self.doc.write().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = doc.segments.get_mut(i) {
                    s.file = Some(path);
                }
            }
        }
        if pending {
            let files = {
                let mut doc = self.doc.write().unwrap_or_else(|e| e.into_inner());
                std::mem::take(&mut doc.pending_files)
            };
            let mut loaded = Vec::new();
            let mut missing = Vec::new();
            for f in files {
                match read_wav(&f) {
                    Some(seg) => loaded.push(seg),
                    None => missing.push(f),
                }
            }
            let mut doc = self.doc.write().unwrap_or_else(|e| e.into_inner());
            doc.segments.extend(loaded);
            doc.missing.extend(missing);
            doc.audio_version = crate::graph_doc::fresh_version();
            doc.touch();
        }
        // Every couple of seconds: a file deleted while it's still in use is written again
        // (the audio is still in memory)
        if self.checked.elapsed().as_secs_f32() > 2.0 {
            self.checked = std::time::Instant::now();
            let gone: Vec<usize> = {
                let doc = self.doc.read().unwrap_or_else(|e| e.into_inner());
                doc.segments.iter().enumerate().filter(|(_, s)| s.file.as_ref().is_some_and(|f| !std::path::Path::new(f).is_file())).map(|(i, _)| i).collect()
            };
            if !gone.is_empty() {
                let mut doc = self.doc.write().unwrap_or_else(|e| e.into_inner());
                for i in gone {
                    if let Some(s) = doc.segments.get_mut(i) {
                        s.file = None;
                    }
                }
            }
        }
        let files = crate::captures::doc_files(&self.doc.read().unwrap_or_else(|e| e.into_inner()));
        if files != self.registered {
            crate::captures::register(self.id, &files);
            self.registered = files;
        }
    }

    fn publish_render(&mut self) {
        if let Some(p) = self.unsent.take() {
            if let Err(rtrb::PushError::Full(p)) = self.publish.push(p) {
                self.unsent = Some(p);
                return;
            }
        }
        let (version, audio) = {
            let doc = self.doc.read().unwrap_or_else(|e| e.into_inner());
            (doc.version, doc.audio_version)
        };
        if version == self.rendered && audio == self.audio_seen {
            return;
        }
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let published = {
            let doc = self.doc.read().unwrap_or_else(|e| e.into_inner());
            let hop_s = doc.hop.max(1) as f32 / sr;
            Arc::new(Published { render: render(&doc.track, &doc.objects, hop_s), warp: doc.warp.clone(), time_enabled: doc.time_enabled, hop: doc.hop.max(1), segments: doc.segments.clone() })
        };
        self.rendered = version;
        self.audio_seen = audio;
        *self.shared.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(published.clone());
        if let Err(rtrb::PushError::Full(p)) = self.publish.push(published) {
            self.unsent = Some(p);
        }
        self.shared.repaint.request_repaint();
    }
}
