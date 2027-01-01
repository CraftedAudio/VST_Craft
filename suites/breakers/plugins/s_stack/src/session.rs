//! The session every instance in the host shares: a registry inside the plugin library, so all
//! instances (one per vocal track) see each other's tracks and captured audio. It holds a slot
//! per instance, the global settings, the undo history, the transport as the audio threads last
//! saw it, the sync status and notices for the editor. The engine thread ([`crate::engine`])
//! does the heavy work.
//!
//! The VST3 and CLAP builds are separate libraries, so they keep separate sessions.

use crate::capture::{Peaks, Rendered, Take};
use crate::model::{Globals, Role, TrackState, MAX_TRACKS};
use crate::settings::Settings;
use atomic_float::AtomicF32;
use craft_rt::{handoff, HandoffReceiver, HandoffSender, Owned};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::Instant;

/// Samples per packet from the audio thread to the engine.
pub const PACKET: usize = 256;
/// Packets the audio thread can queue (about 5 seconds at 48 kHz).
pub const FEED_PACKETS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Packet {
    pub pos: u64,
    pub len: u32,
    pub data: [f32; PACKET],
}

/// What the audio thread needs to know, kept up to date by the engine.
pub struct AudioControl {
    /// Output gain (level, mute and solo), linear.
    pub gain: AtomicF32,
    /// Play the aligned take where it's captured (a sync track that's on and following a REF).
    pub render: AtomicBool,
    pub capture: AtomicBool,
    /// How stereo input becomes mono: 0 average, 1 left, 2 right.
    pub stereo: AtomicU8,
}

/// Where the engine is with a track.
#[derive(Default)]
pub struct SlotInfo {
    /// Bumped whenever the captured audio settles after a change.
    pub take_rev: u64,
    /// The take changed since `take_rev` was last bumped.
    pub changed: bool,
    pub last_packet: Option<Instant>,
    /// The capture file is out of date.
    pub unsaved: bool,
    /// The capture file loaded (or tried) for this state, so it's only tried once.
    pub loaded_id: String,
    pub missing: bool,
    /// What the current render was made from (0: none).
    pub render_key: u64,
    /// The source map of the current render, for placing sync markers: the take's frame at each
    /// output frame (200 frames per second).
    pub map: Option<Arc<Vec<f32>>>,
}

pub struct Slot {
    /// The instance's own saved state (the same object as its persistent field).
    pub state: Arc<RwLock<TrackState>>,
    /// The instance's saved copy of the global settings (kept equal to the session's).
    pub globals: Arc<RwLock<Globals>>,
    pub take: RwLock<Take>,
    pub feed: Mutex<rtrb::Consumer<Packet>>,
    /// The engine's end of the handoff that sends renders to the audio thread and takes
    /// finished ones back for disposal.
    render_tx: Mutex<HandoffSender<Option<Owned<Arc<Rendered>>>>>,
    pub control: AudioControl,
    /// The captured take and the aligned output, for drawing.
    pub take_peaks: RwLock<Option<Arc<Peaks>>>,
    pub out_peaks: RwLock<Option<Arc<Peaks>>>,
    pub info: Mutex<SlotInfo>,
    /// The track's name in the host, when the host reports it.
    pub host_name: Mutex<Option<String>>,
    /// Counted among the session's tracks (false while over the limit).
    pub joined: AtomicBool,
    /// Which instance this is (for the editor's "this track" highlight).
    pub instance: u64,
}

impl Slot {
    /// Offer a finished render to the audio thread. `None` clears the render it is playing.
    /// The replaced render comes back through the same handoff to be dropped by the engine.
    pub fn publish_render(&self, rendered: Option<Arc<Rendered>>) {
        lock(&self.render_tx).publish(rendered.map(Owned::new));
    }

    /// Retry a full render queue and free the renders the audio thread returned.
    pub fn flush_render(&self) {
        let mut tx = lock(&self.render_tx);
        tx.flush();
        tx.drain_returned();
        tx.flush();
    }
}

/// The session's state as a whole.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    NoTracks,
    NotCaptured,
    Capturing,
    NoReference,
    Missing,
    Syncing(f32),
    InSync,
    Bypassed,
}

impl Status {
    pub fn text(&self) -> String {
        match self {
            Status::NoTracks => "ADD S-STACK TO YOUR VOCAL TRACKS".into(),
            Status::NotCaptured => "CAPTURE: PRESS PLAY IN THE HOST".into(),
            Status::Capturing => "CAPTURING".into(),
            Status::NoReference => "CHOOSE A REFERENCE (REF)".into(),
            Status::Missing => "MISSING AUDIO".into(),
            Status::Syncing(p) => format!("SYNCING {:.0}%", p * 100.0),
            Status::InSync => "IN SYNC".into(),
            Status::Bypassed => "BYPASSED".into(),
        }
    }
}

/// A message for the user. `key` identifies the kind, so it can be hidden for good.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub key: &'static str,
    pub text: String,
}

#[derive(Clone)]
pub struct Snapshot {
    tracks: Vec<TrackState>,
    globals: Globals,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

const UNDO_STEPS: usize = 100;

pub struct Registry {
    pub slots: RwLock<Vec<Arc<Slot>>>,
    pub globals: Arc<RwLock<Globals>>,
    pub history: Mutex<History>,
    pub playing: AtomicBool,
    pub position: AtomicI64,
    pub sample_rate: AtomicF32,
    pub status: Mutex<Status>,
    /// Progress of the current work (0..1), and whether any is running.
    pub busy: AtomicBool,
    /// Bumped with every edit; the engine waits for edits to pause before re-rendering.
    pub edit_gen: AtomicU64,
    pub settings: RwLock<Settings>,
    pub notices: Mutex<Vec<Notice>>,
    pub instances: AtomicUsize,
    pub engine: Mutex<Option<std::thread::JoinHandle<()>>>,
    pub stop: AtomicBool,
    pub wake: (Mutex<bool>, Condvar),
}

static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();

/// The session of this library.
pub fn registry() -> Arc<Registry> {
    REGISTRY
        .get_or_init(|| {
            Arc::new(Registry {
                slots: RwLock::new(Vec::new()),
                globals: Arc::new(RwLock::new(Globals::default())),
                history: Mutex::new(History::default()),
                playing: AtomicBool::new(false),
                position: AtomicI64::new(0),
                sample_rate: AtomicF32::new(48_000.0),
                status: Mutex::new(Status::NoTracks),
                busy: AtomicBool::new(false),
                edit_gen: AtomicU64::new(0),
                settings: RwLock::new(Settings::load()),
                notices: Mutex::new(Vec::new()),
                instances: AtomicUsize::new(0),
                engine: Mutex::new(None),
                stop: AtomicBool::new(false),
                wake: (Mutex::new(false), Condvar::new()),
            })
        })
        .clone()
}

/// Locks that recover from a panic elsewhere instead of spreading it.
pub fn read<T>(l: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

pub fn write<T>(l: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(|e| e.into_inner())
}

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The audio thread's ends of a slot's queues.
pub struct AudioEnds {
    pub feed: rtrb::Producer<Packet>,
    pub render: HandoffReceiver<Option<Owned<Arc<Rendered>>>>,
}

impl Registry {
    /// Adds an instance's track to the session. Over the track limit, the slot waits outside
    /// (its editor says so) until another track leaves.
    pub fn join(self: &Arc<Self>, state: Arc<RwLock<TrackState>>, globals: Arc<RwLock<Globals>>, instance: u64) -> (Arc<Slot>, AudioEnds) {
        let (feed_p, feed_c) = rtrb::RingBuffer::new(FEED_PACKETS);
        let (render_tx, render_rx) = handoff(2, 4);
        *write(&globals) = read(&self.globals).clone();
        let slot = Arc::new(Slot {
            state,
            globals,
            take: RwLock::new(Take::new(self.sample_rate.load(Ordering::Relaxed))),
            feed: Mutex::new(feed_c),
            render_tx: Mutex::new(render_tx),
            control: AudioControl { gain: AtomicF32::new(1.0), render: AtomicBool::new(false), capture: AtomicBool::new(true), stereo: AtomicU8::new(0) },
            take_peaks: RwLock::new(None),
            out_peaks: RwLock::new(None),
            info: Mutex::new(SlotInfo::default()),
            host_name: Mutex::new(None),
            joined: AtomicBool::new(false),
            instance,
        });
        {
            let mut slots = write(&self.slots);
            let joined = slots.iter().filter(|s| s.joined.load(Ordering::Relaxed)).count();
            {
                let mut st = write(&slot.state);
                if st.uid == 0 {
                    st.uid = crate::model::new_id();
                }
                st.order = slots.iter().map(|s| read(&s.state).order + 1).max().unwrap_or(0);
                st.name = format!("Track {}", slots.len() + 1);
                st.denoise = read(&self.settings).denoise;
                // With a single reference in the session, new tracks follow it
                let refs: Vec<u8> = slots.iter().filter_map(|s| {
                    let t = read(&s.state);
                    t.is_ref().then_some(t.group)
                }).collect();
                if refs.len() == 1 {
                    st.group = refs[0];
                }
            }
            slot.joined.store(joined < MAX_TRACKS, Ordering::Relaxed);
            slots.push(slot.clone());
        }
        if self.instances.fetch_add(1, Ordering::AcqRel) == 0 {
            self.start_engine();
        }
        self.touch();
        (slot, AudioEnds { feed: feed_p, render: render_rx })
    }

    /// Removes an instance's track. The last one out stops the engine (the library may be
    /// unloaded after that).
    pub fn leave(self: &Arc<Self>, slot: &Arc<Slot>) {
        {
            let mut slots = write(&self.slots);
            slots.retain(|s| !Arc::ptr_eq(s, slot));
            // A waiting track takes the free place
            let joined = slots.iter().filter(|s| s.joined.load(Ordering::Relaxed)).count();
            if joined < MAX_TRACKS {
                if let Some(s) = slots.iter().find(|s| !s.joined.load(Ordering::Relaxed)) {
                    s.joined.store(true, Ordering::Relaxed);
                }
            }
        }
        self.touch();
        if self.instances.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.stop_engine();
        }
    }

    fn start_engine(self: &Arc<Self>) {
        let mut engine = lock(&self.engine);
        if engine.is_some() {
            return;
        }
        self.stop.store(false, Ordering::Release);
        let reg = self.clone();
        *engine = std::thread::Builder::new().name("S-Stack engine".into()).spawn(move || crate::engine::run(reg)).ok();
    }

    fn stop_engine(&self) {
        self.stop.store(true, Ordering::Release);
        self.wake();
        let handle = lock(&self.engine).take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }

    pub fn wake(&self) {
        let (m, c) = &self.wake;
        *lock(m) = true;
        c.notify_all();
    }

    /// Marks an edit (the engine re-renders once edits pause).
    pub fn touch(&self) {
        self.edit_gen.fetch_add(1, Ordering::AcqRel);
        self.wake();
    }

    /// The tracks in the session, in view order.
    pub fn tracks(&self) -> Vec<Arc<Slot>> {
        let mut v: Vec<Arc<Slot>> = read(&self.slots).iter().filter(|s| s.joined.load(Ordering::Relaxed)).cloned().collect();
        v.sort_by_key(|s| read(&s.state).order);
        v
    }

    pub fn slot(&self, uid: u64) -> Option<Arc<Slot>> {
        read(&self.slots).iter().find(|s| read(&s.state).uid == uid).cloned()
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { tracks: self.tracks().iter().map(|s| read(&s.state).clone()).collect(), globals: read(&self.globals).clone() }
    }

    fn restore(&self, snap: &Snapshot) {
        for slot in self.tracks() {
            let uid = read(&slot.state).uid;
            if let Some(t) = snap.tracks.iter().find(|t| t.uid == uid) {
                // The capture belongs to the present, not to the undo step
                let mut st = write(&slot.state);
                let (id, start) = (st.capture_id.clone(), st.capture_start);
                *st = t.clone();
                st.capture_id = id;
                st.capture_start = start;
            }
        }
        let mut g = write(&self.globals);
        *g = snap.globals.clone();
        g.stamp = crate::model::now_ms();
        drop(g);
        self.touch();
    }

    /// Records the session before a change, for undo.
    pub fn checkpoint(&self) {
        let snap = self.snapshot();
        let mut h = lock(&self.history);
        h.undo.push(snap);
        if h.undo.len() > UNDO_STEPS {
            h.undo.remove(0);
        }
        h.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !lock(&self.history).undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !lock(&self.history).redo.is_empty()
    }

    pub fn undo(&self) {
        let now = self.snapshot();
        let prev = {
            let mut h = lock(&self.history);
            let p = h.undo.pop();
            if p.is_some() {
                h.redo.push(now);
            }
            p
        };
        if let Some(p) = prev {
            self.restore(&p);
        }
    }

    pub fn redo(&self) {
        let now = self.snapshot();
        let next = {
            let mut h = lock(&self.history);
            let n = h.redo.pop();
            if n.is_some() {
                h.undo.push(now);
            }
            n
        };
        if let Some(n) = next {
            self.restore(&n);
        }
    }

    /// Changes one track (no undo step; call [`Registry::checkpoint`] first for that).
    pub fn edit_track(&self, uid: u64, f: impl FnOnce(&mut TrackState)) {
        if let Some(slot) = self.slot(uid) {
            let mut st = write(&slot.state);
            f(&mut st);
            st.normalize();
        }
        self.touch();
    }

    pub fn edit_globals(&self, f: impl FnOnce(&mut Globals)) {
        {
            let mut g = write(&self.globals);
            f(&mut g);
            g.stamp = crate::model::now_ms();
        }
        self.touch();
    }

    /// Makes a track a REF of `group` or a sync track following `group` (0: none). A new REF
    /// takes every sync track that follows nothing.
    pub fn set_role(&self, uid: u64, role: Role, group: u8) {
        self.edit_track(uid, |t| {
            t.role = role;
            t.group = group;
        });
        if role == Role::Ref {
            for slot in self.tracks() {
                let mut st = write(&slot.state);
                if st.role == Role::Sync && st.group == 0 {
                    st.group = group;
                }
            }
        }
        self.touch();
    }

    /// Adds a notice unless the user hid that kind (or it's already showing).
    pub fn notify(&self, key: &'static str, text: impl Into<String>) {
        if read(&self.settings).hidden_errors.iter().any(|k| k == key) {
            return;
        }
        let text = text.into();
        let mut n = lock(&self.notices);
        if !n.iter().any(|x| x.key == key && x.text == text) {
            n.push(Notice { key, text });
        }
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    /// The playhead in seconds.
    pub fn playhead(&self) -> f64 {
        self.position.load(Ordering::Relaxed) as f64 / self.sample_rate.load(Ordering::Relaxed).max(1.0) as f64
    }

    pub fn save_settings(&self) {
        read(&self.settings).save();
    }
}
