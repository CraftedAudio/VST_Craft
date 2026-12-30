//! The session every instance in the host shares: a registry inside the plugin library, so all
//! instances (one per drum track) see each other. Any instance's window edits any channel, and a
//! channel can use other channels' audio as bleed references for Leakage Suppression.
//!
//! - Each instance publishes its input into a [`Feed`] (a lock-free ring on the host's timeline)
//!   while the host plays; other instances read it at the same timeline positions.
//! - Each instance's audio thread writes what its detector sees into a [`Display`] ring, so any
//!   window can draw any channel.
//! - One loader thread loads instruments (WAV folders, one-shots, built-ins) for every instance,
//!   renders the pre-hit layers, and frees what the audio threads are done with.
//!
//! The VST3 and CLAP builds are separate libraries, so they keep separate sessions.

#![forbid(unsafe_code)]

use crate::library::{self, Instrument};
use crate::model::{AudioSettings, Channel, PreRender, Source, MAX_BLEED, PRE_LAYERS, SLOTS};
use crate::prehit::PreSample;
use atomic_float::AtomicF32;
use craft_rt::{handoff, latest, HandoffReceiver, HandoffSender, LatestReceiver, LatestSender, Owned};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock, Weak};
use std::time::Duration;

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

// ---------------------------------------------------------------------------------------------
// Settings

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The base directory of the browser (the sample library).
    pub library: String,
    /// Double-clicking an instrument in the browser loads it into the selected slot.
    pub double_click_load: bool,
    /// A single click in the browser plays the file or instrument.
    pub audition: bool,
    pub tooltips: bool,
    /// The Get Free Kits page was shown once.
    pub kits_seen: bool,
    /// Keep the archives Get Kits downloads (in the kits folder's `.downloads` folder).
    pub keep_kit_downloads: bool,
    /// Where Get Kits installs kits ("" until the user chooses: they're gigabytes, and the
    /// documents folder is often backed up).
    pub kits_folder: String,
    /// Get Kits writes a preset for each drum of a kit it installs.
    pub kit_presets: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library: default_library().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            double_click_load: true,
            audition: false,
            tooltips: true,
            kits_seen: false,
            keep_kit_downloads: false,
            kits_folder: String::new(),
            kit_presets: true,
        }
    }
}

pub fn default_library() -> Option<PathBuf> {
    crate::PLUGIN.dir().map(|d| d.join("Library"))
}

pub fn presets_dir() -> Option<PathBuf> {
    crate::PLUGIN.dir().map(|d| d.join("Presets"))
}

pub fn midi_dir() -> Option<PathBuf> {
    crate::PLUGIN.dir().map(|d| d.join("MIDI Capture"))
}

impl Settings {
    fn path() -> Option<PathBuf> {
        crate::PLUGIN.dir().map(|d| d.join("settings.json"))
    }

    pub fn load() -> Self {
        let s: Settings = Self::path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if let Some(lib) = default_library() {
            if s.library.is_empty() || PathBuf::from(&s.library) == lib {
                let _ = std::fs::create_dir_all(&lib);
            }
        }
        s
    }

    pub fn save(&self) {
        if let Some(p) = Self::path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(text) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, text);
            }
        }
    }

    pub fn library_dir(&self) -> Option<PathBuf> {
        (!self.library.is_empty()).then(|| PathBuf::from(&self.library))
    }

    /// Where kits are installed, once chosen.
    pub fn kits_dir(&self) -> Option<PathBuf> {
        (!self.kits_folder.is_empty()).then(|| PathBuf::from(&self.kits_folder))
    }

    /// The kits folder when it's outside the library (the browser shows it as its own root).
    pub fn separate_kits_dir(&self) -> Option<PathBuf> {
        let k = self.kits_dir()?;
        match self.library_dir() {
            Some(l) if k.starts_with(&l) => None,
            _ => Some(k),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Shared audio (bleed references)

/// Samples kept per feed (0.68 s at 48 kHz): enough for any latency difference between tracks.
pub const FEED_SIZE: usize = 1 << 15;
const TAG_BLOCK: usize = 256;
const MAX_FEEDS: usize = 64;

/// One track's input on the host's timeline, written by its audio thread and read by others.
pub struct Feed {
    data: Box<[AtomicU32]>,
    /// The block number (position / 256) each block of the ring holds.
    tags: Box<[AtomicI64]>,
    /// The timeline position after the last written sample.
    written: AtomicI64,
}

impl Feed {
    fn new() -> Self {
        Self {
            data: (0..FEED_SIZE).map(|_| AtomicU32::new(0)).collect(),
            tags: (0..FEED_SIZE / TAG_BLOCK).map(|_| AtomicI64::new(i64::MIN)).collect(),
            written: AtomicI64::new(i64::MIN),
        }
    }

    /// Writes samples at timeline position `pos` onward (audio thread).
    #[inline]
    pub fn write(&self, pos: i64, x: &[f32]) {
        for (k, v) in x.iter().enumerate() {
            let p = pos + k as i64;
            if k == 0 || p as usize % TAG_BLOCK == 0 {
                self.tags[(p as usize / TAG_BLOCK) % self.tags.len()].store(p.div_euclid(TAG_BLOCK as i64), Ordering::Release);
            }
            self.data[p as usize & (FEED_SIZE - 1)].store(v.to_bits(), Ordering::Relaxed);
        }
        self.written.store(pos + x.len() as i64, Ordering::Release);
    }

    /// The sample at timeline position `pos`, if it has been written in the current pass.
    #[inline]
    pub fn read(&self, pos: i64) -> Option<f32> {
        if pos < 0 {
            return None;
        }
        let w = self.written.load(Ordering::Acquire);
        if pos >= w || pos < w - FEED_SIZE as i64 + TAG_BLOCK as i64 {
            return None;
        }
        if self.tags[(pos as usize / TAG_BLOCK) % self.tags.len()].load(Ordering::Acquire) != pos.div_euclid(TAG_BLOCK as i64) {
            return None;
        }
        Some(f32::from_bits(self.data[pos as usize & (FEED_SIZE - 1)].load(Ordering::Relaxed)))
    }

    pub fn written(&self) -> i64 {
        self.written.load(Ordering::Acquire)
    }

    fn clear(&self) {
        self.written.store(i64::MIN, Ordering::Release);
        for t in self.tags.iter() {
            t.store(i64::MIN, Ordering::Relaxed);
        }
    }
}

static FEEDS: [OnceLock<Feed>; MAX_FEEDS] = [const { OnceLock::new() }; MAX_FEEDS];
static FEED_USED: [AtomicBool; MAX_FEEDS] = [const { AtomicBool::new(false) }; MAX_FEEDS];

/// A feed by index (allocated on first use and kept for the library's lifetime, so the audio
/// threads never free one).
pub fn feed(i: usize) -> &'static Feed {
    FEEDS[i % MAX_FEEDS].get_or_init(Feed::new)
}

fn claim_feed() -> usize {
    for i in 0..MAX_FEEDS {
        if FEED_USED[i].compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            let f = feed(i);
            f.clear();
            return i;
        }
    }
    // More than 64 instances: share the last one (their bleed references get mixed up)
    MAX_FEEDS - 1
}

// ---------------------------------------------------------------------------------------------
// Display

/// Samples per display column, and columns kept (about 5.5 s at 48 kHz).
pub const COL: usize = 64;
pub const COLS: usize = 4096;

pub const FLAG_HIT: u32 = 1;
pub const FLAG_BLIND: u32 = 2;
pub const FLAG_MIDI: u32 = 4;

/// What one channel's detector saw, column by column on the input's time (written by its audio
/// thread, read by any window).
pub struct Display {
    /// Peak of the input (after Input gain), f32 bits.
    pub level: Box<[AtomicU32]>,
    /// Peak of the suppressed detection envelope, f32 bits.
    pub suppressed: Box<[AtomicU32]>,
    pub flags: Box<[AtomicU32]>,
    /// The gate's lowest gain in the column, f32 bits (1 when the gate is off).
    pub gate: Box<[AtomicU32]>,
    /// One past the last complete analysis column, and one past the last complete gate column.
    pub head: AtomicU64,
    pub gate_head: AtomicU64,
}

impl Display {
    fn new() -> Self {
        let col = || (0..COLS).map(|_| AtomicU32::new(0)).collect::<Box<[AtomicU32]>>();
        Self { level: col(), suppressed: col(), flags: col(), gate: (0..COLS).map(|_| AtomicU32::new(1f32.to_bits())).collect(), head: AtomicU64::new(0), gate_head: AtomicU64::new(0) }
    }

    pub fn column(&self, c: u64) -> (f32, f32, u32, f32) {
        let i = c as usize % COLS;
        (
            f32::from_bits(self.level[i].load(Ordering::Relaxed)),
            f32::from_bits(self.suppressed[i].load(Ordering::Relaxed)),
            self.flags[i].load(Ordering::Relaxed),
            f32::from_bits(self.gate[i].load(Ordering::Relaxed)),
        )
    }
}

// ---------------------------------------------------------------------------------------------
// MIDI capture

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureEvent {
    /// Position of the hit's onset in quarter notes from the song start.
    pub beats: f64,
    /// The host's tempo then.
    pub tempo: f64,
    pub velocity: u8,
    pub note: u8,
    pub channel: u8,
}

// ---------------------------------------------------------------------------------------------
// Members

#[derive(Clone, Debug, PartialEq, Default)]
pub enum SlotStatus {
    #[default]
    Empty,
    Loading,
    Ready,
    /// The file or folder couldn't be found (its name).
    Missing(String),
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioConfig {
    pub settings: AudioSettings,
    /// Other tracks' feeds, resolved on the control side from the saved bleed ids.
    pub bleed_feeds: [usize; MAX_BLEED],
    pub bleed_count: usize,
}

pub type AudioInstrument = Option<Owned<Arc<Instrument>>>;
pub type AudioPreSample = Option<Owned<Arc<PreSample>>>;

/// Control-side ends of one instance's audio queues.
struct AudioOut {
    settings: LatestSender<AudioConfig>,
    instruments: [HandoffSender<AudioInstrument>; SLOTS],
    pre: [HandoffSender<AudioPreSample>; PRE_LAYERS],
    audition: HandoffSender<AudioInstrument>,
}

/// One instance's place in the session.
pub struct Member {
    /// The instance's saved channel (the same object as its persistent field).
    pub state: Arc<RwLock<Channel>>,
    /// A copy of the channel's uid for the audio threads.
    pub uid: AtomicU64,
    /// Bumped on every change of the channel's settings.
    pub rev: AtomicU64,
    pub feed: usize,
    pub display: Display,
    /// Meters (peaks since the editor last read them): input, suppressed envelope, output.
    pub in_peak: AtomicF32,
    pub sup_peak: AtomicF32,
    pub out_peak: AtomicF32,
    /// Instruments as shown by the editor. The audio thread owns its own copies, received
    /// through its resource handoffs.
    pub loaded: Mutex<[Option<Arc<Instrument>>; SLOTS]>,
    pub art: [AtomicUsize; SLOTS],
    pub inst_rev: AtomicU64,
    /// What each slot's load was asked for (to load each source once), and how it went.
    requested: Mutex<[Source; SLOTS]>,
    pub status: Mutex<[SlotStatus; SLOTS]>,
    /// Rendered pre-hit layers for the editor, and a version.
    pub pre_loaded: Mutex<[Option<Arc<PreSample>>; PRE_LAYERS]>,
    pub pre_rev: AtomicU64,
    /// What each pre-hit layer's render was asked for, and how it went.
    pre_requested: Mutex<[PreRender; PRE_LAYERS]>,
    pub pre_status: Mutex<[SlotStatus; PRE_LAYERS]>,
    /// The browser's audition sound as shown by the editor.
    pub audition: Mutex<Option<Arc<Instrument>>>,
    pub audition_rev: AtomicU64,
    /// A hit from the editor's pad: the velocity's bits (0 = none), taken by the audio thread.
    pub pad: AtomicU32,
    /// Captured MIDI.
    pub capture_rx: Mutex<rtrb::Consumer<CaptureEvent>>,
    pub captured: Mutex<Vec<CaptureEvent>>,
    /// Count of triggered hits (the MIDI capture light).
    pub hits: AtomicU64,
    pub host_name: Mutex<Option<String>>,
    /// From the audio thread: the latency (samples), how much other tracks' audio can be waited
    /// for (samples), the largest block seen, whether the host plays, whether a side chain is
    /// connected, and whether bleed references arrived too late recently.
    pub latency: AtomicU32,
    /// The part of the latency the pre-hit adds (samples).
    pub pre_latency: AtomicU32,
    pub wait: AtomicU32,
    pub block: AtomicU32,
    pub playing: AtomicBool,
    pub sidechain_connected: AtomicBool,
    pub late_reference: AtomicBool,
    pub sample_rate: AtomicF32,
    /// The instance's host parameters (shown read-only in other instances' windows).
    pub host_params: OnceLock<Arc<crate::params::GDrumTriggerParams>>,
    /// Control-side producers for the audio thread. The audio thread only sees the
    /// corresponding receivers in `AudioEnds`; it never locks this.
    audio_tx: Mutex<AudioOut>,
}

/// The audio thread's ends of a member's queues.
pub struct AudioEnds {
    pub settings: LatestReceiver<AudioConfig>,
    pub instruments: [HandoffReceiver<AudioInstrument>; SLOTS],
    pub pre: [HandoffReceiver<AudioPreSample>; PRE_LAYERS],
    pub audition: HandoffReceiver<AudioInstrument>,
    pub capture: rtrb::Producer<CaptureEvent>,
}

fn parallel_handoffs<T, const N: usize>(inbound: usize, returned: usize) -> ([HandoffSender<T>; N], [HandoffReceiver<T>; N]) {
    let pairs: [(HandoffSender<T>, HandoffReceiver<T>); N] = std::array::from_fn(|_| handoff(inbound, returned));
    let (tx, rx): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
    (
        tx.try_into().ok().expect("one sender per array slot"),
        rx.try_into().ok().expect("one receiver per array slot"),
    )
}

impl Member {
    /// Plays the channel's slots once, as a hit of this velocity (0..1), on the next block.
    pub fn pad_hit(&self, velocity: f32) {
        self.pad.store(velocity.clamp(0.01, 1.0).to_bits(), Ordering::Release);
    }

    pub fn channel(&self) -> Channel {
        read(&self.state).clone()
    }

    pub fn display_name(&self) -> String {
        let c = read(&self.state);
        if !c.name.is_empty() {
            return c.name.clone();
        }
        drop(c);
        lock(&self.host_name).clone().unwrap_or_else(|| "Track".into())
    }

    /// Moves captured MIDI from the audio thread's queue into the buffer.
    pub fn drain_capture(&self) {
        let mut rx = lock(&self.capture_rx);
        let mut buf = lock(&self.captured);
        while let Ok(e) = rx.pop() {
            buf.push(e);
        }
    }

    pub fn publish_settings(&self, config: AudioConfig) {
        lock(&self.audio_tx).settings.publish(config);
    }

    pub fn publish_instrument(&self, slot: usize, instrument: AudioInstrument) {
        lock(&self.audio_tx).instruments[slot].publish(instrument);
    }

    pub fn publish_pre(&self, layer: usize, sample: AudioPreSample) {
        lock(&self.audio_tx).pre[layer].publish(sample);
    }

    pub fn publish_audition(&self, instrument: AudioInstrument) {
        lock(&self.audio_tx).audition.publish(instrument);
    }

    /// Called by the loader loop on a non-audio thread: retry full queues and drop the
    /// resources the audio thread returned.
    pub fn flush_audio(&self) {
        let mut out = lock(&self.audio_tx);
        out.settings.flush();
        for instrument in &mut out.instruments {
            instrument.flush();
            instrument.drain_returned();
        }
        for sample in &mut out.pre {
            sample.flush();
            sample.drain_returned();
        }
        out.audition.flush();
        out.audition.drain_returned();
    }
}

// ---------------------------------------------------------------------------------------------
// The registry

#[derive(Clone)]
struct Snapshot {
    channels: Vec<Channel>,
}

#[derive(Default)]
struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

const UNDO_STEPS: usize = 100;

struct Job {
    member: Weak<Member>,
    slot: usize,
    source: Source,
    audition: bool,
    /// A pre-hit layer's render (`slot` is the layer).
    pre: Option<PreRender>,
}

pub struct Registry {
    pub members: RwLock<Vec<Arc<Member>>>,
    /// Bumped when instances join or leave.
    pub members_rev: AtomicU64,
    pub settings: RwLock<Settings>,
    history: Mutex<History>,
    pub sample_rate: AtomicF32,
    jobs: Mutex<VecDeque<Job>>,
    wake: Condvar,
    loader: Mutex<Option<std::thread::JoinHandle<()>>>,
    stop: AtomicBool,
    /// Instances in the session. Joining and leaving hold the `loader` lock while they change
    /// it, so the loader thread is started and stopped in order.
    instances: AtomicUsize,
    /// Loaded instruments by source and rate, so the same kit in several slots shares memory.
    cache: Mutex<Vec<(Source, u32, Weak<Instrument>)>>,
    /// Folders picked with Find Missing (searched for missing samples, after the library).
    pub search: Mutex<Vec<PathBuf>>,
    /// A Collect Samples run (any window shows its progress and applies its result).
    pub collect: Mutex<Option<Arc<crate::collect::Progress>>>,
}

static REGISTRY: OnceLock<Arc<Registry>> = OnceLock::new();

pub fn registry() -> Arc<Registry> {
    REGISTRY
        .get_or_init(|| {
            Arc::new(Registry {
                members: RwLock::new(Vec::new()),
                members_rev: AtomicU64::new(0),
                settings: RwLock::new(Settings::load()),
                history: Mutex::new(History::default()),
                sample_rate: AtomicF32::new(48_000.0),
                jobs: Mutex::new(VecDeque::new()),
                wake: Condvar::new(),
                loader: Mutex::new(None),
                stop: AtomicBool::new(false),
                instances: AtomicUsize::new(0),
                cache: Mutex::new(Vec::new()),
                search: Mutex::new(Vec::new()),
                collect: Mutex::new(None),
            })
        })
        .clone()
}

impl Registry {
    /// Adds an instance to the session.
    pub fn join(self: &Arc<Self>, state: Arc<RwLock<Channel>>) -> (Arc<Member>, AudioEnds) {
        let (settings_tx, settings_rx) = latest::<AudioConfig>(32);
        let (instruments_tx, instruments_rx) = parallel_handoffs::<AudioInstrument, SLOTS>(4, 8);
        let (pre_tx, pre_rx) = parallel_handoffs::<AudioPreSample, PRE_LAYERS>(2, 4);
        let (audition_tx, audition_rx) = handoff::<AudioInstrument>(2, 4);
        let (cap_p, cap_c) = rtrb::RingBuffer::new(4096);
        {
            let mut st = write(&state);
            if st.uid == 0 {
                st.uid = crate::model::new_id();
            }
        }
        let uid = read(&state).uid;
        let member = Arc::new(Member {
            state,
            uid: AtomicU64::new(uid),
            rev: AtomicU64::new(1),
            feed: claim_feed(),
            display: Display::new(),
            in_peak: AtomicF32::new(0.0),
            sup_peak: AtomicF32::new(0.0),
            out_peak: AtomicF32::new(0.0),
            loaded: Mutex::new(Default::default()),
            art: Default::default(),
            inst_rev: AtomicU64::new(0),
            requested: Mutex::new(Default::default()),
            status: Mutex::new(Default::default()),
            pre_loaded: Mutex::new(Default::default()),
            pre_rev: AtomicU64::new(0),
            pre_requested: Mutex::new(Default::default()),
            pre_status: Mutex::new(Default::default()),
            audition: Mutex::new(None),
            audition_rev: AtomicU64::new(0),
            pad: AtomicU32::new(0),
            capture_rx: Mutex::new(cap_c),
            captured: Mutex::new(Vec::new()),
            hits: AtomicU64::new(0),
            host_name: Mutex::new(None),
            latency: AtomicU32::new(0),
            pre_latency: AtomicU32::new(0),
            wait: AtomicU32::new(0),
            block: AtomicU32::new(0),
            playing: AtomicBool::new(false),
            sidechain_connected: AtomicBool::new(false),
            late_reference: AtomicBool::new(false),
            sample_rate: AtomicF32::new(self.sample_rate.load(Ordering::Relaxed)),
            host_params: OnceLock::new(),
            audio_tx: Mutex::new(AudioOut {
                settings: settings_tx,
                instruments: instruments_tx,
                pre: pre_tx,
                audition: audition_tx,
            }),
        });
        {
            let mut members = write(&self.members);
            let order = members.iter().map(|m| read(&m.state).order + 1).max().unwrap_or(0);
            let n = members.len();
            {
                let mut st = write(&member.state);
                st.order = order;
                if st.name.is_empty() {
                    st.name = format!("Drum {}", n + 1);
                }
            }
            members.push(member.clone());
        }
        self.members_rev.fetch_add(1, Ordering::AcqRel);
        self.publish_all_settings();
        {
            let mut loader = lock(&self.loader);
            if self.instances.fetch_add(1, Ordering::AcqRel) == 0 || loader.is_none() {
                self.start_loader(&mut loader);
            }
        }
        (
            member,
            AudioEnds {
                settings: settings_rx,
                instruments: instruments_rx,
                pre: pre_rx,
                audition: audition_rx,
                capture: cap_p,
            },
        )
    }

    /// Called when an instance's saved state was restored (its uid may have changed).
    pub fn restored(&self, member: &Arc<Member>) {
        let (uid, dup) = {
            let st = read(&member.state);
            let others = read(&self.members);
            (st.uid, others.iter().any(|m| !Arc::ptr_eq(m, member) && m.uid.load(Ordering::Relaxed) == st.uid))
        };
        if uid == 0 || dup {
            // A duplicated track (same saved state twice): give the copy its own identity
            write(&member.state).uid = crate::model::new_id();
        }
        write(&member.state).normalize();
        member.uid.store(read(&member.state).uid, Ordering::Relaxed);
        *lock(&member.requested) = Default::default();
        *lock(&member.pre_requested) = Default::default();
        self.touch(member);
        self.members_rev.fetch_add(1, Ordering::AcqRel);
        self.publish_all_settings();
    }

    pub fn leave(&self, member: &Arc<Member>) {
        write(&self.members).retain(|m| !Arc::ptr_eq(m, member));
        FEED_USED[member.feed].store(false, Ordering::Release);
        self.members_rev.fetch_add(1, Ordering::AcqRel);
        self.publish_all_settings();
        let mut loader = lock(&self.loader);
        if self.instances.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.stop_loader(&mut loader);
        }
    }

    /// The channels in list order.
    pub fn channels(&self) -> Vec<Arc<Member>> {
        let mut v: Vec<Arc<Member>> = read(&self.members).clone();
        v.sort_by_key(|m| read(&m.state).order);
        v
    }

    pub fn member(&self, uid: u64) -> Option<Arc<Member>> {
        read(&self.members).iter().find(|m| m.uid.load(Ordering::Relaxed) == uid).cloned()
    }

    /// Marks a channel's settings as changed and loads what its slots need.
    pub fn touch(&self, member: &Arc<Member>) {
        member.rev.fetch_add(1, Ordering::AcqRel);
        self.sync(member);
        self.publish_settings(member);
    }

    /// The audio-thread form of a channel: fixed-size settings plus the feed indices of
    /// its current bleed sources. Resolving those here keeps the member list off the audio
    /// thread.
    fn audio_config(&self, member: &Arc<Member>) -> AudioConfig {
        let settings = AudioSettings::from(&*read(&member.state));
        let mut config = AudioConfig { settings, bleed_feeds: [0; MAX_BLEED], bleed_count: 0 };
        let members = read(&self.members);
        for uid in &settings.bleed[..settings.bleed_count.min(MAX_BLEED)] {
            if let Some(other) = members.iter().find(|m| m.uid.load(Ordering::Relaxed) == *uid) {
                if other.feed != member.feed && config.bleed_count < MAX_BLEED {
                    config.bleed_feeds[config.bleed_count] = other.feed;
                    config.bleed_count += 1;
                }
            }
        }
        config
    }

    /// Queues this member's latest control state for its audio thread. Called only on
    /// control threads; the audio consumer drains the mailbox without a lock.
    pub fn publish_settings(&self, member: &Arc<Member>) {
        member.publish_settings(self.audio_config(member));
        self.wake.notify_all();
    }

    fn publish_all_settings(&self) {
        for member in self.channels() {
            self.publish_settings(&member);
        }
    }

    /// Changes a channel (no undo step; call [`Registry::checkpoint`] first for one).
    pub fn edit(&self, member: &Arc<Member>, f: impl FnOnce(&mut Channel)) {
        {
            let mut st = write(&member.state);
            f(&mut st);
            st.normalize();
        }
        self.touch(member);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { channels: self.channels().iter().map(|m| read(&m.state).clone()).collect() }
    }

    fn restore(&self, snap: &Snapshot) {
        for m in self.channels() {
            let uid = m.uid.load(Ordering::Relaxed);
            if let Some(c) = snap.channels.iter().find(|c| c.uid == uid) {
                *write(&m.state) = c.clone();
                self.touch(&m);
            }
        }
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

    pub fn save_settings(&self) {
        read(&self.settings).save();
    }

    // -----------------------------------------------------------------------------------------
    // Loading

    /// Asks for whatever a channel's slots need that isn't loaded (or asked for) yet.
    pub fn sync(&self, member: &Arc<Member>) {
        let slots: Vec<(Source, String)> = read(&member.state).slots.iter().map(|s| (s.source.clone(), s.articulation.clone())).collect();
        let mut requested = lock(&member.requested);
        let mut queued = false;
        for (i, (source, art)) in slots.into_iter().enumerate().take(SLOTS) {
            if requested[i] != source {
                requested[i] = source.clone();
                if source.is_empty() {
                    lock(&member.loaded)[i] = None;
                    lock(&member.status)[i] = SlotStatus::Empty;
                    member.inst_rev.fetch_add(1, Ordering::AcqRel);
                } else {
                    lock(&member.status)[i] = SlotStatus::Loading;
                    lock(&self.jobs).push_back(Job { member: Arc::downgrade(member), slot: i, source, audition: false, pre: None });
                    queued = true;
                }
            } else if let Some(inst) = lock(&member.loaded)[i].clone() {
                // Same source: the articulation may have changed
                let a = inst.articulation_index(&art);
                if member.art[i].swap(a, Ordering::AcqRel) != a {
                    member.inst_rev.fetch_add(1, Ordering::AcqRel);
                }
            }
        }
        drop(requested);
        // Pre-hit layers: rendered again whenever their source or shape changes
        let pre: Vec<PreRender> = read(&member.state).prehit.layers.iter().map(|l| l.render_key()).collect();
        let mut requested = lock(&member.pre_requested);
        for (k, key) in pre.into_iter().enumerate().take(PRE_LAYERS) {
            if requested[k] == key {
                continue;
            }
            let new_source = requested[k].source != key.source;
            requested[k] = key.clone();
            if key.source.is_empty() {
                lock(&member.pre_loaded)[k] = None;
                lock(&member.pre_status)[k] = SlotStatus::Empty;
                member.pre_rev.fetch_add(1, Ordering::AcqRel);
                continue;
            }
            if new_source {
                lock(&member.pre_status)[k] = SlotStatus::Loading;
            }
            let mut jobs = lock(&self.jobs);
            // An older render of this layer still waiting is replaced
            jobs.retain(|j| !(j.pre.is_some() && j.slot == k && j.member.ptr_eq(&Arc::downgrade(member))));
            jobs.push_back(Job { member: Arc::downgrade(member), slot: k, source: key.source.clone(), audition: false, pre: Some(key) });
            queued = true;
        }
        drop(requested);
        if queued {
            self.wake.notify_all();
        }
    }

    /// Loads a sound for the browser's audition and plays it once loaded.
    pub fn audition(&self, member: &Arc<Member>, source: Source) {
        lock(&self.jobs).push_back(Job { member: Arc::downgrade(member), slot: 0, source, audition: true, pre: None });
        self.wake.notify_all();
    }

    /// The sample rate changed: built-in drums are rendered again.
    pub fn set_sample_rate(&self, sr: f32) {
        if self.sample_rate.swap(sr, Ordering::AcqRel) == sr {
            return;
        }
        for m in self.channels() {
            m.sample_rate.store(sr, Ordering::Relaxed);
            {
                let mut req = lock(&m.requested);
                for r in req.iter_mut() {
                    if matches!(r, Source::Builtin { .. }) {
                        *r = Source::Empty;
                    }
                }
            }
            // Pre-hits are rendered at the session's rate
            *lock(&m.pre_requested) = Default::default();
            self.sync(&m);
        }
    }

    /// Where missing samples are looked for: the library, the folders picked with Find
    /// Missing, and the channels' collect folders.
    pub fn search_bases(&self) -> Vec<PathBuf> {
        let mut bases: Vec<PathBuf> = {
            let s = read(&self.settings);
            s.library_dir().into_iter().chain(s.separate_kits_dir()).collect()
        };
        bases.extend(lock(&self.search).iter().cloned());
        for m in read(&self.members).iter() {
            let d = read(&m.state).collect_dir.clone();
            if !d.is_empty() {
                bases.push(PathBuf::from(d));
            }
        }
        bases.dedup();
        bases
    }

    /// Adds a folder to search and tries every slot that couldn't load again.
    pub fn find_missing_in(&self, dir: PathBuf) -> usize {
        {
            let mut s = lock(&self.search);
            if !s.contains(&dir) {
                s.push(dir);
            }
        }
        let mut retried = 0;
        for m in self.channels() {
            {
                let status = lock(&m.status);
                let mut req = lock(&m.requested);
                for i in 0..SLOTS {
                    if matches!(status[i], SlotStatus::Missing(_) | SlotStatus::Error(_)) {
                        req[i] = Source::Empty;
                        retried += 1;
                    }
                }
                let status = lock(&m.pre_status).clone();
                let mut req = lock(&m.pre_requested);
                for k in 0..PRE_LAYERS {
                    if matches!(status[k], SlotStatus::Missing(_) | SlotStatus::Error(_)) {
                        req[k] = PreRender::default();
                        retried += 1;
                    }
                }
            }
            self.sync(&m);
        }
        retried
    }

    /// `new` holds the same samples as `old` (copied by Collect Samples): switching a slot to
    /// it reuses the loaded instrument instead of reading the files again.
    pub fn alias(&self, old: &Source, new: &Source) {
        let mut cache = lock(&self.cache);
        let found: Vec<(u32, Weak<Instrument>)> = cache.iter().filter(|(s, _, w)| s == old && w.strong_count() > 0).map(|(_, r, w)| (*r, w.clone())).collect();
        for (r, w) in found {
            cache.push((new.clone(), r, w));
        }
    }

    /// A cached instrument for a source, or a new one.
    fn get_instrument(&self, source: &Source) -> Result<(Arc<Instrument>, Option<Source>), String> {
        let sr = self.sample_rate.load(Ordering::Relaxed);
        let rate_key = if matches!(source, Source::Builtin { .. }) { sr as u32 } else { 0 };
        {
            let mut cache = lock(&self.cache);
            cache.retain(|(_, _, w)| w.strong_count() > 0);
            if let Some(inst) = cache.iter().find(|(s, r, _)| s == source && *r == rate_key).and_then(|(_, _, w)| w.upgrade()) {
                return Ok((inst, None));
            }
        }
        let loaded = library::load(source, sr, &self.search_bases())?;
        let inst = Arc::new(loaded.instrument);
        lock(&self.cache).push((loaded.found.clone().unwrap_or_else(|| source.clone()), rate_key, Arc::downgrade(&inst)));
        Ok((inst, loaded.found))
    }

    fn run_job(&self, job: Job) {
        let Some(member) = job.member.upgrade() else { return };
        if let Some(key) = job.pre {
            self.run_pre_job(&member, job.slot, key);
            return;
        }
        if job.audition {
            if let Ok((inst, _)) = self.get_instrument(&job.source) {
                let old = lock(&member.audition).replace(inst.clone());
                drop(old);
                member.audition_rev.fetch_add(1, Ordering::AcqRel);
                member.publish_audition(Some(Owned::new(inst)));
            }
            return;
        }
        // Skip loads that were replaced while waiting
        if lock(&member.requested)[job.slot] != job.source {
            return;
        }
        match self.get_instrument(&job.source) {
            Ok((inst, found)) => {
                if lock(&member.requested)[job.slot] != job.source {
                    return;
                }
                if let Some(found) = found {
                    // A moved file was found: the channel remembers its new place
                    lock(&member.requested)[job.slot] = found.clone();
                    let mut st = write(&member.state);
                    if st.slots[job.slot].source == job.source {
                        st.slots[job.slot].source = found;
                    }
                }
                let art = inst.articulation_index(&read(&member.state).slots[job.slot].articulation);
                member.art[job.slot].store(art, Ordering::Release);
                let old = lock(&member.loaded)[job.slot].replace(inst.clone());
                drop(old);
                lock(&member.status)[job.slot] = SlotStatus::Ready;
                member.inst_rev.fetch_add(1, Ordering::AcqRel);
                member.publish_instrument(job.slot, Some(Owned::new(inst)));
            }
            Err(e) => {
                lock(&member.status)[job.slot] = if let Some(name) = e.strip_prefix("Missing: ") { SlotStatus::Missing(name.to_owned()) } else { SlotStatus::Error(e) };
                lock(&member.loaded)[job.slot] = None;
                member.inst_rev.fetch_add(1, Ordering::AcqRel);
                member.publish_instrument(job.slot, None);
            }
        }
    }

    /// Renders a pre-hit layer from the loudest hit of its source.
    fn run_pre_job(&self, member: &Arc<Member>, k: usize, key: PreRender) {
        if lock(&member.pre_requested)[k] != key {
            return;
        }
        let result = self.get_instrument(&key.source).and_then(|(inst, found)| {
            let sample = inst.articulations.first().and_then(|a| a.layers.last()).and_then(|l| l.takes.first()).ok_or_else(|| "No samples".to_owned())?;
            let sr = self.sample_rate.load(Ordering::Relaxed);
            Ok((crate::prehit::render(&key, sample, sr), found))
        });
        let mut requested = lock(&member.pre_requested);
        if requested[k] != key {
            return;
        }
        match result {
            Ok((rendered, found)) => {
                if let Some(found) = found {
                    // A moved file was found: the channel remembers its new place
                    requested[k].source = found.clone();
                    let mut st = write(&member.state);
                    if st.prehit.layers[k].source == key.source {
                        st.prehit.layers[k].source = found;
                    }
                }
                drop(requested);
                let rendered = Arc::new(rendered);
                let old = lock(&member.pre_loaded)[k].replace(rendered.clone());
                drop(old);
                lock(&member.pre_status)[k] = SlotStatus::Ready;
                member.publish_pre(k, Some(Owned::new(rendered)));
            }
            Err(e) => {
                drop(requested);
                lock(&member.pre_status)[k] = if let Some(name) = e.strip_prefix("Missing: ") { SlotStatus::Missing(name.to_owned()) } else { SlotStatus::Error(e) };
                lock(&member.pre_loaded)[k] = None;
                member.publish_pre(k, None);
            }
        }
        member.pre_rev.fetch_add(1, Ordering::AcqRel);
    }

    /// Frees instruments the audio threads gave back, and collects captured MIDI.
    fn housekeeping(&self) {
        for m in read(&self.members).iter() {
            m.flush_audio();
            m.drain_capture();
        }
    }

    fn start_loader(self: &Arc<Self>, l: &mut Option<std::thread::JoinHandle<()>>) {
        if l.is_some() {
            return;
        }
        self.stop.store(false, Ordering::Release);
        let reg = self.clone();
        *l = std::thread::Builder::new()
            .name("G-DrumTrigger loader".into())
            .spawn(move || loop {
                if reg.stop.load(Ordering::Acquire) {
                    break;
                }
                let job = {
                    let mut jobs = lock(&reg.jobs);
                    if jobs.is_empty() {
                        jobs = reg.wake.wait_timeout(jobs, Duration::from_millis(300)).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
                    }
                    jobs.pop_front()
                };
                reg.housekeeping();
                if let Some(job) = job {
                    reg.run_job(job);
                }
            })
            .ok();
    }

    fn stop_loader(&self, l: &mut Option<std::thread::JoinHandle<()>>) {
        self.stop.store(true, Ordering::Release);
        self.wake.notify_all();
        if let Some(h) = l.take() {
            let _ = h.join();
        }
        lock(&self.jobs).clear();
        lock(&self.cache).clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_reads_back_only_the_current_pass() {
        let f = Feed::new();
        assert_eq!(f.read(10), None);
        let x: Vec<f32> = (0..1000).map(|i| i as f32).collect();
        f.write(5000, &x);
        assert_eq!(f.read(5000), Some(0.0));
        assert_eq!(f.read(5999), Some(999.0));
        assert_eq!(f.read(6000), None, "not written yet");
        // A jump back (the host located): older positions of the new pass only
        f.write(100, &x[..10]);
        assert_eq!(f.read(105), Some(5.0));
        assert_eq!(f.read(5500), None);
        // Far ahead: the ring has moved on
        f.write(100_000, &x);
        assert_eq!(f.read(100_000 - FEED_SIZE as i64), None);
    }

    #[test]
    fn audio_settings_use_a_latest_value_mailbox() {
        let reg = registry();
        let (member, mut ends) = reg.join(Arc::new(RwLock::new(Channel::default())));
        // Joining publishes the initial state. Clear it, then publish two edits before
        // the audio consumer runs: it should see only the newest one.
        assert!(ends.settings.take_latest().is_some());
        reg.edit(&member, |channel| channel.sidechain = true);
        reg.edit(&member, |channel| channel.listen_only = true);
        let config = ends.settings.take_latest().expect("the latest edit is waiting");
        assert!(config.settings.sidechain);
        assert!(config.settings.listen_only);
        assert!(ends.settings.take_latest().is_none());
        reg.leave(&member);
    }
}
