//! The plumbing between the audio thread, a background worker and the editor.
//!
//! - While the host plays over stretches that haven't been scanned, the audio thread sends the
//!   pitch it tracks (per hop, keyed to the timeline) and the waveform's peaks through a
//!   lock-free ring to the **worker**, which files them in the [`TuneDoc`].
//! - Once a phrase has been scanned (the voice has stopped for a moment, or playback stopped),
//!   the worker cuts it into notes with the new-scan settings.
//! - Whenever the document changes, the worker renders the correction and hands it to the
//!   audio thread as an `Arc` (no allocation on the audio thread); tables the audio thread is
//!   done with come back to be freed.

use crate::doc::TuneDoc;
use breakers_pitch::ScaleStore;
use craft_tune::graph::Render;
use craft_tune::segment;
use nice_plug::prelude::AtomicF32;
use nice_plug_egui::RepaintNotifier;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Detection requests from the editor.
pub const REQ_NONE: u8 = 0;
pub const REQ_START: u8 = 1;
pub const REQ_CANCEL: u8 = 2;

/// A phrase counts as scanned once the voice has been silent this long after it (hops).
const PHRASE_GAP_HOPS: i64 = 50;

pub enum Capture {
    /// The tracked pitch (MIDI or NaN) of timeline sample `at`.
    Pitch { at: i64, pitch: f32 },
    /// Waveform peaks of the hop starting at timeline sample `at`.
    Peak { at: i64, lo: f32, hi: f32 },
    /// Scanning stopped (playback stopped or reached scanned material).
    Stop,
}

/// What the audio thread plays.
#[derive(Default)]
pub struct Published {
    pub render: Render,
    /// Hops that have been scanned (from `render.start`).
    pub scanned: Vec<bool>,
    /// Samples per hop.
    pub hop: u32,
}

impl Published {
    pub fn is_scanned(&self, hop: i64) -> bool {
        let i = hop - self.render.start;
        i >= 0 && (i as usize) < self.scanned.len() && self.scanned[i as usize]
    }
}

/// State shared between the audio thread, the worker and the editor.
pub struct Shared {
    pub playing: AtomicBool,
    pub playhead: AtomicI64,
    pub tempo: AtomicF32,
    pub sig_num: AtomicU8,
    pub sample_rate: AtomicF32,
    /// Samples per hop at the current rate.
    pub hop: AtomicUsize,
    pub latency: AtomicUsize,
    /// The audio thread is scanning right now.
    pub scanning: AtomicBool,
    /// A reference tone to play (Hz; NaN for none), from the piano roll.
    pub tone_hz: AtomicF32,
    /// Peak levels (dBFS) for the meters.
    pub in_peak: AtomicF32,
    pub out_peak: AtomicF32,
    pub key_request: AtomicU8,
    pub key_progress: AtomicF32,
    pub key_result: AtomicI32,
    pub received: AtomicU64,
    pub bus_id: u64,
    pub repaint: RepaintNotifier,
    /// The worker's latest render, for the editor's green curve.
    pub latest: Mutex<Option<Arc<Published>>>,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            playing: AtomicBool::new(false),
            playhead: AtomicI64::new(0),
            tempo: AtomicF32::new(120.0),
            sig_num: AtomicU8::new(4),
            sample_rate: AtomicF32::new(48_000.0),
            hop: AtomicUsize::new(144),
            latency: AtomicUsize::new(0),
            scanning: AtomicBool::new(false),
            tone_hz: AtomicF32::new(f32::NAN),
            in_peak: AtomicF32::new(-150.0),
            out_peak: AtomicF32::new(-150.0),
            key_request: AtomicU8::new(REQ_NONE),
            key_progress: AtomicF32::new(-1.0),
            key_result: AtomicI32::new(-1),
            received: AtomicU64::new(0),
            bus_id: breakers_pitch::bus::new_id(),
            repaint: RepaintNotifier::new(),
            latest: Mutex::new(None),
        }
    }
}

/// The background worker. Dropping it stops the thread.
pub struct Worker {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

struct WorkerState {
    doc: Arc<RwLock<TuneDoc>>,
    scale: ScaleStore,
    shared: Arc<Shared>,
    reference_hz: Arc<dyn Fn() -> f32 + Send + Sync>,
    captures: rtrb::Consumer<Capture>,
    publish: rtrb::Producer<Arc<Published>>,
    returned: rtrb::Consumer<Arc<Published>>,
    /// Scanned but not yet cut into notes: from this hop to the newest one.
    pending: Option<(i64, i64)>,
    rendered: u64,
    last_render: Instant,
    unsent: Option<Arc<Published>>,
}

impl Worker {
    pub fn spawn(doc: Arc<RwLock<TuneDoc>>, scale: ScaleStore, shared: Arc<Shared>, reference_hz: Arc<dyn Fn() -> f32 + Send + Sync>, captures: rtrb::Consumer<Capture>, publish: rtrb::Producer<Arc<Published>>, returned: rtrb::Consumer<Arc<Published>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let mut st = WorkerState { doc, scale, shared, reference_hz, captures, publish, returned, pending: None, rendered: 0, last_render: Instant::now(), unsent: None };
        let handle = std::thread::Builder::new()
            .name("B-Pitch worker".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    st.tick();
                    std::thread::sleep(Duration::from_millis(8));
                }
            })
            .ok();
        Self { stop, handle }
    }
}

impl WorkerState {
    fn tick(&mut self) {
        while let Ok(old) = self.returned.pop() {
            drop(old);
        }
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let hop = self.shared.hop.load(Ordering::Relaxed).max(1) as i64;
        let mut stopped = false;
        if !self.captures.is_empty() {
            let mut doc = self.doc.write().unwrap_or_else(|e| e.into_inner());
            if doc.hop == 0 || doc.track.is_empty() {
                doc.hop = hop as u32;
            }
            if doc.scan_ref_hz <= 0.0 {
                doc.scan_ref_hz = (self.reference_hz)();
            }
            let dhop = doc.hop.max(1) as i64;
            let mut changed = false;
            while let Ok(c) = self.captures.pop() {
                match c {
                    Capture::Pitch { at, pitch } => {
                        let h = at.div_euclid(dhop);
                        let i = h - doc.track.start;
                        let (lo, hi) = if !doc.track.is_empty() && i >= 0 && (i as usize) < doc.track.lo.len() { (doc.track.lo[i as usize], doc.track.hi[i as usize]) } else { (0.0, 0.0) };
                        doc.track.write(h, pitch.is_finite().then_some(pitch), lo, hi);
                        self.pending = Some(self.pending.map_or((h, h), |(a, b)| (a.min(h), b.max(h))));
                        changed = true;
                    }
                    Capture::Peak { at, lo, hi } => {
                        let h = at.div_euclid(dhop);
                        let p = doc.track.pitch_at(h);
                        let was = {
                            let i = h - doc.track.start;
                            !doc.track.is_empty() && i >= 0 && (i as usize) < doc.track.tracked.len() && doc.track.tracked[i as usize]
                        };
                        doc.track.write(h, p, lo, hi);
                        // Peaks alone don't mark a hop scanned
                        let i = (h - doc.track.start) as usize;
                        doc.track.tracked[i] = was;
                    }
                    Capture::Stop => stopped = true,
                }
            }
            if changed {
                doc.touch();
            }
        }
        self.segment(stopped);
        self.publish_render(sr);
    }

    /// Cuts finished phrases of the scan into notes.
    fn segment(&mut self, stopped: bool) {
        let Some((a, b)) = self.pending else { return };
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let mut doc = self.doc.write().unwrap_or_else(|e| e.into_inner());
        let hop_s = doc.hop_s(sr);
        // The phrase is finished where the voice has been silent for a while (or playback stopped)
        let upto = if stopped {
            Some(b + 1)
        } else {
            let t = &doc.track;
            let mut silent = 0;
            let mut found = None;
            let mut h = b;
            while h >= a {
                match t.pitch_at(h) {
                    None if t.tracked.get((h - t.start) as usize).copied().unwrap_or(false) => {
                        silent += 1;
                        if silent >= PHRASE_GAP_HOPS {
                            found = Some(h + silent);
                            break;
                        }
                    }
                    _ => silent = 0,
                }
                h -= 1;
            }
            found.map(|f| f.min(b + 1))
        };
        let Some(upto) = upto else { return };
        let grid = self.scale.get().grid();
        doc.segment_uncovered(&grid, a, upto, hop_s);
        self.pending = if upto > b { None } else { Some((upto, b)) };
    }

    fn publish_render(&mut self, sr: f32) {
        if let Some(p) = self.unsent.take() {
            if let Err(rtrb::PushError::Full(p)) = self.publish.push(p) {
                self.unsent = Some(p);
                return;
            }
        }
        let version = self.doc.read().unwrap_or_else(|e| e.into_inner()).version;
        if version == self.rendered {
            return;
        }
        // While scanning, a few renders a second are plenty
        if self.shared.scanning.load(Ordering::Relaxed) && self.last_render.elapsed() < Duration::from_millis(60) {
            return;
        }
        let published = {
            let doc = self.doc.read().unwrap_or_else(|e| e.into_inner());
            let hop_s = doc.hop_s(sr);
            let render = segment::render(&doc.track, &doc.notes, &doc.drawn, hop_s);
            Arc::new(Published { render, scanned: doc.track.tracked.clone(), hop: doc.hop.max(1) })
        };
        self.rendered = version;
        self.last_render = Instant::now();
        *self.shared.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(published.clone());
        if let Err(rtrb::PushError::Full(p)) = self.publish.push(published) {
            self.unsent = Some(p);
        }
        self.shared.repaint.request_repaint();
    }
}
