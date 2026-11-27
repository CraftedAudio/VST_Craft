//! The worker thread: Listen mode's analysis of the audio the audio thread passes on, File
//! mode's jobs, and sends to the tuners.

use crate::params::{Detected, KeySenseParams, Mode};
use aldebaran_kit::keybus::{self, KeyMessage};
use atomic_float::AtomicF32;
use craft_tune::beat::TempoAnalyzer;
use craft_tune::songkey::{KeyAnalyzer, ANALYSIS_RATE};
use nice_plug_egui::RepaintNotifier;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Listen mode shows a key after this much audio with notes in it (seconds)...
pub const KEY_AFTER_S: f32 = 5.0;
/// ...a tempo after this much (once the beat is clear enough)...
pub const TEMPO_AFTER_S: f32 = 6.0;
/// ...and is done after this much, or after this much if no tempo has been found yet.
pub const LISTEN_S: f32 = 30.0;
pub const LISTEN_MAX_S: f32 = 60.0;
/// The ring from the audio thread holds this many analysis-rate samples (about 5 seconds).
pub const RING: usize = 1 << 16;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// State shared between the audio thread, the worker and the editor.
pub struct Shared {
    /// The rate of the audio passed to the worker (Hz).
    pub analysis_rate: AtomicF32,
    /// The worker wants the audio: Listen mode, listening.
    pub capture: AtomicBool,
    /// A Listen pass is under way (it waits for the transport, then listens).
    pub listening: AtomicBool,
    /// The editor asks for a new Listen pass.
    pub restart: AtomicBool,
    /// The host's transport is playing.
    pub playing: AtomicBool,
    /// Seconds of notes heard in this Listen pass.
    pub heard_s: AtomicF32,
    /// The input level (RMS) while listening, for the activity light.
    pub level: AtomicF32,
    /// File mode: the file to analyze, the job's progress (0..1, negative when idle) and a
    /// way to stop it.
    pub file_request: Mutex<Option<PathBuf>>,
    pub file_progress: AtomicF32,
    file_result: Mutex<Option<Result<(Detected, String), String>>>,
    file_cancel: Mutex<Arc<AtomicBool>>,
    /// Send to Tuners was pressed (or its automation rose).
    pub send_request: AtomicBool,
    /// The Key / Scale parameter moved (automation, a host's generic editor): Manual mode.
    pub key_touched: AtomicBool,
    /// The keyboard's note to sound (MIDI) and a count that rises with every press.
    pub audition_note: AtomicI32,
    pub audition_seq: AtomicU32,
    /// The last key sent, and when.
    pub last_sent: Mutex<Option<(KeyMessage, Instant)>>,
    /// A message for the editor (errors, nothing to send), and when it was raised.
    pub notice: Mutex<Option<(String, Instant)>>,
    pub repaint: RepaintNotifier,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            analysis_rate: AtomicF32::new(ANALYSIS_RATE),
            capture: AtomicBool::new(false),
            listening: AtomicBool::new(true),
            restart: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            heard_s: AtomicF32::new(0.0),
            level: AtomicF32::new(0.0),
            file_request: Mutex::new(None),
            file_progress: AtomicF32::new(-1.0),
            file_result: Mutex::new(None),
            file_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            send_request: AtomicBool::new(false),
            key_touched: AtomicBool::new(false),
            audition_note: AtomicI32::new(-1),
            audition_seq: AtomicU32::new(0),
            last_sent: Mutex::new(None),
            notice: Mutex::new(None),
            repaint: RepaintNotifier::new(),
        }
    }

    pub fn notify(&self, text: impl Into<String>) {
        *lock(&self.notice) = Some((text.into(), Instant::now()));
        self.repaint.request_repaint();
    }

    /// The notice to show now, if one was raised in the last few seconds.
    pub fn current_notice(&self) -> Option<String> {
        lock(&self.notice).as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(4)).map(|(t, _)| t.clone())
    }

    pub fn last_sent(&self) -> Option<(KeyMessage, Instant)> {
        *lock(&self.last_sent)
    }

    pub fn analyzing_file(&self) -> bool {
        self.file_progress.load(Ordering::Relaxed) >= 0.0
    }

    /// Asks for a file to be analyzed (File mode).
    pub fn open_file(&self, path: PathBuf) {
        *lock(&self.file_request) = Some(path);
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

/// The worker thread. Dropping it stops the thread.
pub struct Worker {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        // The thread cancels any file job as it ends
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

impl Worker {
    pub fn spawn(params: Arc<KeySenseParams>, shared: Arc<Shared>, ring: rtrb::Consumer<f32>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::Builder::new()
            .name("KeySense analysis".into())
            .spawn(move || Analysis::new(params, shared, ring).run(&flag))
            .ok();
        Self { stop, handle }
    }
}

struct Analysis {
    params: Arc<KeySenseParams>,
    shared: Arc<Shared>,
    ring: rtrb::Consumer<f32>,
    rate: f32,
    key: KeyAnalyzer,
    tempo: TempoAnalyzer,
    buf: Vec<f32>,
    /// Audio analyzed since the results were last worked out (samples).
    since_update: usize,
    bus_id: u64,
}

impl Analysis {
    fn new(params: Arc<KeySenseParams>, shared: Arc<Shared>, ring: rtrb::Consumer<f32>) -> Self {
        let rate = shared.analysis_rate.load(Ordering::Relaxed);
        Self { params, shared, ring, rate, key: KeyAnalyzer::new(rate), tempo: TempoAnalyzer::new(rate), buf: vec![0.0; RING], since_update: 0, bus_id: keybus::new_id() }
    }

    fn run(mut self, stop: &AtomicBool) {
        while !stop.load(Ordering::Relaxed) {
            std::thread::park_timeout(Duration::from_millis(20));
            self.tick();
        }
        lock(&self.shared.file_cancel).store(true, Ordering::Relaxed);
    }

    fn tick(&mut self) {
        let s = self.shared.clone();
        let r = Ordering::Relaxed;
        let rate = s.analysis_rate.load(r);
        if rate != self.rate {
            self.rate = rate;
            self.key = KeyAnalyzer::new(rate);
            self.tempo = TempoAnalyzer::new(rate);
            self.since_update = 0;
        }
        if s.restart.swap(false, r) {
            self.start_listening();
        }
        if s.key_touched.swap(false, r) {
            self.edit(|ss| ss.mode = Mode::Manual);
        }

        // The audio passed on since the last tick
        let listening = s.listening.load(r);
        let available = self.ring.slots();
        if available > 0 {
            if let Ok(chunk) = self.ring.read_chunk(available) {
                let (a, b) = chunk.as_slices();
                let n = a.len() + b.len();
                self.buf[..a.len()].copy_from_slice(a);
                self.buf[a.len()..n].copy_from_slice(b);
                chunk.commit_all();
                if listening {
                    self.key.push(&self.buf[..n]);
                    self.tempo.push(&self.buf[..n]);
                    self.since_update += n;
                }
            }
        }
        if listening && self.since_update as f32 >= 0.5 * self.rate {
            self.since_update = 0;
            self.update_listen();
        }

        let mode = self.params.session.read().map(|ss| ss.mode).unwrap_or_default();
        s.capture.store(mode == Mode::Listen && s.listening.load(r), r);

        self.files();
        if s.send_request.swap(false, r) {
            self.send();
        }
    }

    fn edit(&self, f: impl FnOnce(&mut crate::params::Session)) {
        if let Ok(mut ss) = self.params.session.write() {
            f(&mut ss);
        }
        self.shared.repaint.request_repaint();
    }

    fn start_listening(&mut self) {
        // Drop what's waiting from before
        let n = self.ring.slots();
        if let Ok(chunk) = self.ring.read_chunk(n) {
            chunk.commit_all();
        }
        self.key.reset();
        self.tempo.reset();
        self.since_update = 0;
        self.shared.heard_s.store(0.0, Ordering::Relaxed);
        self.edit(|ss| {
            ss.mode = Mode::Listen;
            ss.listen = None;
            ss.swapped = false;
            ss.tempo_scale = 0;
        });
        self.shared.listening.store(true, Ordering::Relaxed);
    }

    /// Works out the key and tempo heard so far.
    fn update_listen(&mut self) {
        let heard = self.key.heard_s();
        self.shared.heard_s.store(heard, Ordering::Relaxed);
        // Steadied: once found, the tempo holds through weak passages
        let bpm = if self.tempo.heard_s() >= TEMPO_AFTER_S { self.tempo.update() } else { None };
        if heard >= KEY_AFTER_S {
            if let Some(k) = self.key.result() {
                let d = Detected::from_song(&k, bpm);
                self.edit(|ss| ss.listen = Some(d));
            }
        }
        if heard >= LISTEN_MAX_S || (heard >= LISTEN_S && bpm.is_some()) {
            self.shared.listening.store(false, Ordering::Relaxed);
        }
        self.shared.repaint.request_repaint();
    }

    fn files(&mut self) {
        let s = self.shared.clone();
        if let Some(path) = lock(&s.file_request).take() {
            // A new file stops the one before
            let cancel = Arc::new(AtomicBool::new(false));
            let old = std::mem::replace(&mut *lock(&s.file_cancel), cancel.clone());
            old.store(true, Ordering::Relaxed);
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            s.file_progress.store(0.0, Ordering::Relaxed);
            self.edit(|ss| ss.mode = Mode::File);
            let job = Arc::downgrade(&s);
            let _ = std::thread::Builder::new().name("KeySense file".into()).spawn(move || {
                let progress = |p: f32| {
                    if let Some(s) = job.upgrade() {
                        s.file_progress.store(p, Ordering::Relaxed);
                        s.repaint.request_repaint();
                    }
                };
                let result = crate::file::analyze(&path, &progress, &cancel);
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(s) = job.upgrade() {
                    *lock(&s.file_result) = Some(result.map(|d| (d, name)));
                }
            });
        }
        let done = lock(&s.file_result).take();
        if let Some(result) = done {
            s.file_progress.store(-1.0, Ordering::Relaxed);
            match result {
                Ok((d, name)) => self.edit(|ss| {
                    ss.mode = Mode::File;
                    ss.file = Some(d);
                    ss.file_name = Some(name);
                    ss.swapped = false;
                    ss.tempo_scale = 0;
                }),
                Err(e) => s.notify(e),
            }
        }
    }

    fn send(&mut self) {
        let s = &self.shared;
        let message = self.params.session.read().ok().and_then(|ss| ss.message(self.params.key.value(), self.params.tuning.value()));
        let Some(m) = message else {
            s.notify("Nothing to send yet: let Listen hear the song, analyze a file, or choose a key.");
            return;
        };
        // The editor's button and the parameter's rise both ask; send once
        if let Some((last, at)) = s.last_sent() {
            if last == m && at.elapsed() < Duration::from_millis(400) {
                return;
            }
        }
        match keybus::send(self.bus_id, m) {
            Ok(()) => *lock(&s.last_sent) = Some((m, Instant::now())),
            Err(e) => s.notify(format!("Couldn't send the key: {e}")),
        }
        s.repaint.request_repaint();
    }
}
