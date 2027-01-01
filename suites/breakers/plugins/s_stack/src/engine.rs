//! The engine thread: one per library while any instance is open. Every 20 ms (or when woken)
//! it
//!
//! - moves captured audio from the audio threads into the takes, and notices when a take has
//!   settled after a change (then saves its capture file, a little later)
//! - loads capture files when a project is opened, and reports missing ones
//! - keeps each track's audio settings (gain, mute, solo, what to play) up to date
//! - works out the session's status
//! - once edits pause for 150 ms, (re)renders every sync track whose inputs changed: analysis,
//!   alignment, source map, pitch correction and rendering, on worker threads, using cached
//!   analyses and alignments where nothing they depend on changed
//!
//! Renders replace the old ones whole, so playback never hears a half-finished render.

use crate::capture::{Peaks, Rendered};
use crate::model::{Algorithm, Denoise, Globals, PitchMode, Role, Span, TrackState};
use crate::session::{lock, read, write, Registry, Slot, Status, PACKET};
use breakers_dsp::stack::analysis::Features;
use breakers_dsp::stack::{align, hop_for, pitch, render, warp, FRAME_RATE};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A take counts as settled this long after its last change arrived.
const SETTLE: Duration = Duration::from_millis(400);
/// Capture files are written this long after a take settles.
const SAVE_AFTER: Duration = Duration::from_millis(1500);
/// Renders start once edits have paused this long.
const EDIT_PAUSE: Duration = Duration::from_millis(150);
/// Rendering reaches this far past either end of a take (seconds): far enough for any shift.
const RENDER_MARGIN_S: f64 = 3.0;

pub fn run(reg: Arc<Registry>) {
    let mut engine = Engine::new(reg.clone());
    while !reg.stop.load(Ordering::Acquire) {
        {
            let (m, c) = &reg.wake;
            let mut woken = lock(m);
            if !*woken {
                woken = c.wait_timeout(woken, Duration::from_millis(20)).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
            }
            *woken = false;
        }
        engine.tick();
    }
    engine.shutdown();
}

#[derive(Default)]
struct Caches {
    features: Mutex<HashMap<(u64, u64, bool), Arc<Features>>>,
    offsets: Mutex<HashMap<u64, Arc<Vec<f32>>>>,
}

/// One sync track to render.
struct Task {
    slot: Arc<Slot>,
    reference: Arc<Slot>,
    key: u64,
    state: TrackState,
    ref_state: TrackState,
    globals: Globals,
    take_rev: u64,
    ref_rev: u64,
}

struct Runner {
    handle: std::thread::JoinHandle<()>,
    cancel: Arc<AtomicBool>,
    keys: Vec<(u64, u64)>,
}

struct Engine {
    reg: Arc<Registry>,
    caches: Arc<Caches>,
    runner: Option<Runner>,
    progress: Arc<(AtomicUsize, AtomicUsize)>,
    last_gen: u64,
    gen_changed: Instant,
    packets: Vec<crate::session::Packet>,
    /// Sync tracks waiting for a render.
    pending: usize,
}

impl Engine {
    fn new(reg: Arc<Registry>) -> Self {
        Self {
            reg,
            caches: Arc::new(Caches::default()),
            runner: None,
            progress: Arc::new((AtomicUsize::new(0), AtomicUsize::new(0))),
            last_gen: u64::MAX,
            gen_changed: Instant::now(),
            packets: Vec::with_capacity(crate::session::FEED_PACKETS),
            pending: 0,
        }
    }

    fn tick(&mut self) {
        let slots: Vec<Arc<Slot>> = read(&self.reg.slots).clone();
        let now = Instant::now();
        for slot in &slots {
            self.drain(slot, now);
        }
        self.fix_duplicates(&slots);
        self.sync_globals(&slots);
        for slot in &slots {
            self.settle(slot, now);
            self.load(slot);
            self.follow_host_name(slot);
        }
        self.update_controls();
        self.schedule(now);
        self.update_status(now);
    }

    /// Moves queued audio into the take.
    fn drain(&mut self, slot: &Arc<Slot>, now: Instant) {
        // Renders the audio thread let go of are freed here; retry a full handoff first.
        slot.flush_render();
        self.packets.clear();
        {
            let mut feed = lock(&slot.feed);
            while let Ok(p) = feed.pop() {
                self.packets.push(p);
            }
        }
        if self.packets.is_empty() {
            return;
        }
        let mut changed = false;
        {
            let mut take = write(&slot.take);
            for p in &self.packets {
                changed |= take.write(p.pos as usize, &p.data[..(p.len as usize).min(PACKET)]);
            }
        }
        let mut info = lock(&slot.info);
        info.last_packet = Some(now);
        if changed {
            info.changed = true;
            let mut st = write(&slot.state);
            if st.capture_id.is_empty() {
                st.capture_id = format!("{:016x}", crate::model::new_id());
                info.loaded_id = st.capture_id.clone();
                info.missing = false;
            }
        }
    }

    /// Two tracks with the same id (a duplicated host track): the second gets its own id and a
    /// copy of the capture file.
    fn fix_duplicates(&self, slots: &[Arc<Slot>]) {
        let mut seen: Vec<u64> = Vec::new();
        for slot in slots {
            let mut st = write(&slot.state);
            if seen.contains(&st.uid) {
                st.uid = crate::model::new_id();
                if !st.capture_id.is_empty() {
                    let new_id = format!("{:016x}", crate::model::new_id());
                    if let Some(dir) = crate::settings::captures_dir() {
                        let _ = std::fs::copy(dir.join(format!("{}.wav", st.capture_id)), dir.join(format!("{new_id}.wav")));
                    }
                    st.capture_id = new_id;
                }
            }
            seen.push(st.uid);
        }
    }

    /// Every instance saves a copy of the global settings. A newer copy (a project just opened)
    /// becomes the session's; otherwise the copies follow the session.
    fn sync_globals(&self, slots: &[Arc<Slot>]) {
        let newest = slots.iter().map(|s| read(&s.globals).clone()).max_by_key(|g| g.stamp);
        if let Some(g) = newest {
            if g.stamp > read(&self.reg.globals).stamp {
                *write(&self.reg.globals) = g;
                self.reg.touch();
            }
        }
        let current = read(&self.reg.globals).clone();
        for s in slots {
            if *read(&s.globals) != current {
                *write(&s.globals) = current.clone();
            }
        }
    }

    /// Bumps the take's revision once changes stop, then saves the capture file.
    fn settle(&self, slot: &Arc<Slot>, now: Instant) {
        let mut info = lock(&slot.info);
        let quiet = info.last_packet.is_none_or(|t| now.duration_since(t) > SETTLE);
        if info.changed && quiet {
            info.changed = false;
            info.take_rev += 1;
            info.unsaved = true;
            drop(info);
            update_take_peaks(slot);
            self.reg.touch();
            info = lock(&slot.info);
        }
        let idle = info.last_packet.is_none_or(|t| now.duration_since(t) > SAVE_AFTER);
        if info.unsaved && !info.changed && idle {
            info.unsaved = false;
            drop(info);
            save_take(&self.reg, slot);
        }
    }

    /// Loads the capture file a (re)loaded state points to.
    fn load(&self, slot: &Arc<Slot>) {
        let (id, start) = {
            let st = read(&slot.state);
            (st.capture_id.clone(), st.capture_start)
        };
        let mut info = lock(&slot.info);
        if id.is_empty() || info.loaded_id == id {
            return;
        }
        info.loaded_id = id.clone();
        let path = capture_path(&id);
        let rate = self.reg.sample_rate.load(Ordering::Relaxed);
        match path.as_ref().map(|p| crate::capture::Take::load(p, start, rate)) {
            Some(Ok(take)) => {
                *write(&slot.take) = take;
                info.missing = false;
                info.take_rev += 1;
                info.changed = false;
                info.unsaved = false;
                drop(info);
                update_take_peaks(slot);
                self.reg.touch();
            }
            _ => {
                info.missing = true;
                drop(info);
                let name = read(&slot.state).name.clone();
                self.reg.notify("missing", format!("Missing audio: the capture of \"{name}\" wasn't found. Play the track to capture it again, or import the captured audio (settings menu)."));
            }
        }
    }

    fn follow_host_name(&self, slot: &Arc<Slot>) {
        let name = lock(&slot.host_name).clone();
        if let Some(name) = name {
            let mut st = write(&slot.state);
            if !st.name_edited && !name.is_empty() && st.name != name {
                st.name = name;
            }
        }
    }

    /// Gain, mute, solo and what each audio thread plays.
    fn update_controls(&self) {
        let tracks = self.reg.tracks();
        let states: Vec<TrackState> = tracks.iter().map(|s| read(&s.state).clone()).collect();
        let globals = read(&self.reg.globals).clone();
        let stereo = read(&self.reg.settings).stereo as u8;
        let any_solo = states.iter().any(|t| t.solo);
        for (slot, t) in tracks.iter().zip(&states) {
            let audible = !t.mute && (!any_solo || t.solo);
            let gain = if audible { 10f32.powf(t.level_db / 20.0) } else { 0.0 };
            let has_ref = states.iter().any(|r| r.is_ref() && r.group == t.group);
            let c = &slot.control;
            c.gain.store(gain, Ordering::Relaxed);
            c.render.store(t.role == Role::Sync && t.group > 0 && t.on && has_ref && !globals.bypass, Ordering::Relaxed);
            c.capture.store(t.capture, Ordering::Relaxed);
            c.stereo.store(stereo, Ordering::Relaxed);
        }
        // Over the limit: pass the input through untouched
        for slot in read(&self.reg.slots).iter().filter(|s| !s.joined.load(Ordering::Relaxed)) {
            slot.control.render.store(false, Ordering::Relaxed);
            slot.control.capture.store(false, Ordering::Relaxed);
            slot.control.gain.store(1.0, Ordering::Relaxed);
        }
    }

    /// Starts (or cancels) rendering.
    fn schedule(&mut self, now: Instant) {
        if self.runner.as_ref().is_some_and(|r| r.handle.is_finished()) {
            if let Some(r) = self.runner.take() {
                let _ = r.handle.join();
            }
            self.reg.busy.store(false, Ordering::Relaxed);
        }
        let gen = self.reg.edit_gen.load(Ordering::Acquire);
        if gen != self.last_gen {
            self.last_gen = gen;
            self.gen_changed = now;
        }
        let tasks = self.tasks();
        self.pending = tasks.len();
        if let Some(r) = &self.runner {
            // Anything it works on that's out of date: stop it, and start over when it's done
            let stale = r.keys.iter().any(|(uid, key)| !tasks.iter().any(|t| read(&t.slot.state).uid == *uid && t.key == *key));
            if stale {
                r.cancel.store(true, Ordering::Relaxed);
            }
            return;
        }
        if tasks.is_empty() || now.duration_since(self.gen_changed) < EDIT_PAUSE {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let keys = tasks.iter().map(|t| (t.state.uid, t.key)).collect();
        self.progress.0.store(0, Ordering::Relaxed);
        self.progress.1.store(tasks.len(), Ordering::Relaxed);
        self.reg.busy.store(true, Ordering::Relaxed);
        let (caches, progress, c, reg) = (self.caches.clone(), self.progress.clone(), cancel.clone(), self.reg.clone());
        let handle = std::thread::Builder::new()
            .name("S-Stack render".into())
            .spawn(move || run_tasks(reg, tasks, caches, progress, c))
            .expect("render thread");
        self.runner = Some(Runner { handle, cancel, keys });
    }

    /// The sync tracks whose render is out of date. Tracks that shouldn't play a render lose
    /// theirs here.
    fn tasks(&self) -> Vec<Task> {
        let tracks = self.reg.tracks();
        let globals = read(&self.reg.globals).clone();
        let mut tasks = Vec::new();
        for slot in &tracks {
            let st = read(&slot.state).clone();
            let info_rev = lock(&slot.info).take_rev;
            let reference = tracks.iter().find(|r| {
                let rs = read(&r.state);
                rs.is_ref() && rs.group == st.group
            });
            let wanted = st.role == Role::Sync && st.group > 0 && !read(&slot.take).is_empty();
            let Some(reference) = reference.filter(|_| wanted) else {
                // Nothing to render: drop any old render
                let mut info = lock(&slot.info);
                if info.render_key != 0 {
                    info.render_key = 0;
                    info.map = None;
                    drop(info);
                    slot.publish_render(None);
                    *write(&slot.out_peaks) = None;
                }
                continue;
            };
            if read(&reference.take).is_empty() {
                continue;
            }
            let ref_state = read(&reference.state).clone();
            let ref_rev = lock(&reference.info).take_rev;
            let key = render_key(&st, &ref_state, &globals, info_rev, ref_rev);
            if lock(&slot.info).render_key != key {
                tasks.push(Task { slot: slot.clone(), reference: reference.clone(), key, state: st, ref_state, globals: globals.clone(), take_rev: info_rev, ref_rev });
            }
        }
        tasks
    }

    fn update_status(&self, now: Instant) {
        let tracks = self.reg.tracks();
        let globals = read(&self.reg.globals).clone();
        let status = if tracks.is_empty() {
            Status::NoTracks
        } else if globals.bypass {
            Status::Bypassed
        } else if tracks.iter().any(|s| lock(&s.info).missing) {
            Status::Missing
        } else if tracks.iter().any(|s| lock(&s.info).last_packet.is_some_and(|t| now.duration_since(t) < SETTLE * 2)) && self.reg.playing.load(Ordering::Relaxed) {
            Status::Capturing
        } else if tracks.iter().all(|s| read(&s.take).is_empty()) {
            Status::NotCaptured
        } else if !tracks.iter().any(|s| read(&s.state).is_ref()) {
            Status::NoReference
        } else if self.runner.is_some() {
            let (done, total) = (self.progress.0.load(Ordering::Relaxed), self.progress.1.load(Ordering::Relaxed).max(1));
            Status::Syncing(done as f32 / total as f32)
        } else if self.pending > 0 {
            Status::Syncing(0.0)
        } else {
            Status::InSync
        };
        *lock(&self.reg.status) = status;
    }

    fn shutdown(&mut self) {
        if let Some(r) = self.runner.take() {
            r.cancel.store(true, Ordering::Relaxed);
            let _ = r.handle.join();
        }
        let slots: Vec<Arc<Slot>> = read(&self.reg.slots).clone();
        for slot in &slots {
            let unsaved = {
                let info = lock(&slot.info);
                info.unsaved || info.changed
            };
            if unsaved {
                save_take(&self.reg, slot);
            }
        }
    }
}

/// What a render depends on, as a number.
fn render_key(st: &TrackState, reference: &TrackState, globals: &Globals, rev: u64, ref_rev: u64) -> u64 {
    // Only what changes the sound counts (not names, view, monitoring)
    let mut t = st.clone();
    t.name.clear();
    t.name_edited = false;
    t.order = 0;
    t.visible = true;
    t.solo = false;
    t.mute = false;
    t.level_db = 0.0;
    t.overlay = false;
    t.capture = false;
    t.height = 0.0;
    t.wave_zoom = 0.0;
    t.on = true;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&t).unwrap_or_default().hash(&mut h);
    serde_json::to_string(&reference.ignore).unwrap_or_default().hash(&mut h);
    reference.denoise.hash(&mut h);
    reference.uid.hash(&mut h);
    (globals.time_on, globals.time.to_bits(), globals.pitch_on, globals.pitch.to_bits()).hash(&mut h);
    (rev, ref_rev).hash(&mut h);
    h.finish().max(1)
}

pub fn capture_path(id: &str) -> Option<PathBuf> {
    crate::settings::captures_dir().map(|d| d.join(format!("{id}.wav")))
}

fn update_take_peaks(slot: &Arc<Slot>) {
    let take = read(&slot.take);
    let peaks = take.extent().map(|(a, b)| {
        let v = take.to_vec(b);
        Arc::new(Peaks::new(&v[a..b], a))
    });
    drop(take);
    *write(&slot.take_peaks) = peaks;
}

fn save_take(reg: &Registry, slot: &Arc<Slot>) {
    let id = read(&slot.state).capture_id.clone();
    let Some(path) = capture_path(&id).filter(|_| !id.is_empty()) else { return };
    let result = read(&slot.take).save(&path).map(|start| start as f64 / reg.sample_rate.load(Ordering::Relaxed).max(1.0) as f64);
    match result {
        Ok(start) => write(&slot.state).capture_start = start,
        Err(e) => reg.notify("save", format!("Couldn't save captured audio ({e}).")),
    }
}

/// Runs a batch of renders on worker threads.
fn run_tasks(reg: Arc<Registry>, tasks: Vec<Task>, caches: Arc<Caches>, progress: Arc<(AtomicUsize, AtomicUsize)>, cancel: Arc<AtomicBool>) {
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 8).min(tasks.len().max(1));
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(task) = tasks.get(i) else { break };
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                render_task(&reg, task, &caches, &cancel);
                progress.0.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    // Forget analyses of takes that have moved on
    let current: Vec<(u64, u64)> = reg.tracks().iter().map(|s| (read(&s.state).uid, lock(&s.info).take_rev)).collect();
    lock(&caches.features).retain(|(uid, rev, _), _| current.contains(&(*uid, *rev)));
    let mut offsets = lock(&caches.offsets);
    if offsets.len() > 64 {
        offsets.clear();
    }
}

/// The take's audio from timeline sample 0 to `end`.
fn audio(slot: &Slot, end: usize) -> Vec<f32> {
    read(&slot.take).to_vec(end)
}

fn features(caches: &Caches, slot: &Slot, uid: u64, rev: u64, end: usize, rate: f32) -> Arc<Features> {
    if let Some(f) = lock(&caches.features).get(&(uid, rev, false)) {
        return f.clone();
    }
    let f = Arc::new(Features::analyze(&audio(slot, end), rate));
    lock(&caches.features).insert((uid, rev, false), f.clone());
    f
}

fn render_task(reg: &Registry, task: &Task, caches: &Caches, cancel: &AtomicBool) {
    let rate = reg.sample_rate.load(Ordering::Relaxed);
    let hop = hop_for(rate);
    let margin = (RENDER_MARGIN_S * rate as f64) as usize;
    let (Some((t0, t1)), Some((_, r1))) = (read(&task.slot.take).extent(), read(&task.reference.take).extent()) else { return };
    let end = t1.max(r1) + margin;

    // Analyses (cached per take revision), the reference cleaned of noise if wanted, and with its
    // ignored stretches taken out
    let reference = features(caches, &task.reference, task.ref_state.uid, task.ref_rev, end, rate);
    let take = features(caches, &task.slot, task.state.uid, task.take_rev, end, rate);
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let denoise = match task.ref_state.denoise {
        Denoise::On => true,
        Denoise::Off => false,
        Denoise::Auto => reference.noisy(),
    };
    let reference = if denoise {
        let key = (task.ref_state.uid, task.ref_rev, true);
        let cached = lock(&caches.features).get(&key).cloned();
        cached.unwrap_or_else(|| {
            let d = Arc::new(reference.denoised());
            lock(&caches.features).insert(key, d.clone());
            d
        })
    } else {
        reference
    };
    let reference = if task.ref_state.ignore.is_empty() {
        reference
    } else {
        let mut r = (*reference).clone();
        for s in &task.ref_state.ignore {
            r.silence((s.start * FRAME_RATE as f64).floor().max(0.0) as usize, (s.end * FRAME_RATE as f64).ceil().max(0.0) as usize);
        }
        Arc::new(r)
    };

    // The alignment (cached on everything it depends on)
    let align_key = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (task.ref_state.uid, task.ref_rev, denoise, task.state.uid, task.take_rev).hash(&mut h);
        serde_json::to_string(&task.ref_state.ignore).unwrap_or_default().hash(&mut h);
        h.finish()
    };
    let cached = lock(&caches.offsets).get(&align_key).cloned();
    let offset = match cached {
        Some(o) => o,
        None => {
            let a = align::align(&reference, &take);
            let o = Arc::new(warp::smooth_offset(&a));
            lock(&caches.offsets).insert(align_key, o.clone());
            o
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return;
    }

    // Per-frame settings from the global, track and region controls
    let n = offset.len();
    let curves = Curves::new(&task.state, &task.globals, n);
    let markers: Vec<warp::MarkerFrames> = task
        .state
        .markers
        .iter()
        .map(|m| {
            let f = FRAME_RATE as f64;
            warp::MarkerFrames { at: (m.at * f) as f32, src: (m.src * f) as f32, left: (m.left * f) as f32, right: (m.right * f) as f32 }
        })
        .collect();
    let src = warp::source_map(&offset, &curves.time, &markers);
    let take_f0 = pitch::take_f0_out(&take.f0, &src);
    let correction = pitch::correction(&pitch::PitchInput {
        reference_f0: &reference.f0,
        take_f0: &take_f0,
        tightness: &curves.pitch,
        ignore_vibrato: task.state.pitch_mode == PitchMode::IgnoreVibrato,
    });
    let cents: Vec<f32> = correction.iter().zip(&curves.transpose).map(|(c, t)| c + t).collect();
    let audio = audio(&task.slot, end);
    let from = t0.saturating_sub(margin);
    let to = (t1 + margin).min(n * hop).min(audio.len());
    if to <= from {
        return;
    }
    let job = render::Job { take: &audio, sample_rate: rate, hop, src: &src, algorithm_b: &curves.algorithm_b, cents: &cents, formant: &curves.formant, f0: &take_f0, from, to };
    let data = render::render(&job, &|| cancel.load(Ordering::Relaxed));
    if cancel.load(Ordering::Relaxed) {
        return;
    }

    // Hand it over
    let covered = read(&task.slot.take).coverage().to_vec();
    let peaks = Arc::new(Peaks::new(&data, from));
    task.slot.publish_render(Some(Arc::new(Rendered { start: from, data, covered })));
    *write(&task.slot.out_peaks) = Some(peaks);
    let mut info = lock(&task.slot.info);
    info.render_key = task.key;
    info.map = Some(Arc::new(src));
}

/// The per-frame curves a sync track renders with.
struct Curves {
    time: Vec<f32>,
    pitch: Vec<f32>,
    transpose: Vec<f32>,
    formant: Vec<f32>,
    algorithm_b: Vec<bool>,
}

impl Curves {
    fn new(t: &TrackState, g: &Globals, n: usize) -> Self {
        let global_time = if g.time_on { g.time / 100.0 } else { 0.0 };
        let global_pitch = if g.pitch_on { g.pitch / 100.0 } else { 0.0 };
        let track_time = if t.time_on { t.time / 100.0 } else { 0.0 };
        let track_pitch = if t.pitch_on { t.pitch / 100.0 } else { 0.0 };
        let mut c = Curves { time: vec![0.0; n], pitch: vec![0.0; n], transpose: vec![0.0; n], formant: vec![0.0; n], algorithm_b: vec![false; n] };
        for i in 0..n {
            let at = i as f64 / FRAME_RATE as f64;
            let r = t.regions[t.region_index(at).min(t.regions.len() - 1)];
            let bypassed = t.bypass.iter().any(|s: &Span| s.contains(at));
            if !bypassed {
                c.time[i] = global_time * track_time * r.time / 100.0;
                c.pitch[i] = global_pitch * track_pitch * r.pitch / 100.0;
                c.transpose[i] = t.transpose + r.transpose;
                c.formant[i] = (t.formant + r.formant) / 100.0;
            }
            c.algorithm_b[i] = r.warp.unwrap_or(t.warp) == Algorithm::B;
        }
        c
    }
}

/// Copies the session's capture files to `dest` (saving any that are out of date first).
pub fn export_captures(reg: &Registry, dest: &std::path::Path) -> Result<usize, String> {
    let mut n = 0;
    for slot in reg.tracks() {
        if lock(&slot.info).unsaved {
            save_take(reg, &slot);
        }
        let id = read(&slot.state).capture_id.clone();
        if let Some(src) = capture_path(&id).filter(|p| !id.is_empty() && p.exists()) {
            std::fs::copy(&src, dest.join(format!("{id}.wav"))).map_err(|e| e.to_string())?;
            n += 1;
        }
    }
    Ok(n)
}

/// Copies capture files this session is missing from `src` into the capture folder.
pub fn import_captures(reg: &Registry, src: &std::path::Path) -> Result<usize, String> {
    let dir = crate::settings::captures_dir().ok_or("no Documents folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut n = 0;
    for slot in reg.tracks() {
        let id = read(&slot.state).capture_id.clone();
        let from = src.join(format!("{id}.wav"));
        if !id.is_empty() && from.exists() {
            std::fs::copy(&from, dir.join(format!("{id}.wav"))).map_err(|e| e.to_string())?;
            // Load it again
            lock(&slot.info).loaded_id.clear();
            n += 1;
        }
    }
    lock(&reg.notices).retain(|x| x.key != "missing");
    reg.touch();
    Ok(n)
}

/// Deletes captured audio that no open track uses. Returns how many files went.
pub fn clear_captures(reg: &Registry) -> usize {
    let used: Vec<String> = read(&reg.slots).iter().map(|s| read(&s.state).capture_id.clone()).collect();
    let Some(dir) = crate::settings::captures_dir() else { return 0 };
    let mut n = 0;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let p = e.path();
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
            if p.extension().is_some_and(|x| x == "wav") && !used.contains(&stem) && std::fs::remove_file(&p).is_ok() {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Region;

    #[test]
    fn tightness_multiplies_and_bypass_clears() {
        let mut t = TrackState { time: 50.0, ..Default::default() };
        t.split_at(1.0);
        t.regions[1] = Region { time: 50.0, ..Default::default() };
        t.bypass.push(Span::new(2.0, 2.5));
        let g = Globals { time: 80.0, ..Default::default() };
        let c = Curves::new(&t, &g, 800);
        assert!((c.time[100] - 0.4).abs() < 1e-6, "{}", c.time[100]);
        assert!((c.time[300] - 0.2).abs() < 1e-6, "{}", c.time[300]);
        assert_eq!(c.time[450], 0.0);
        assert_eq!(c.pitch[450], 0.0);
    }

    /// The whole path: two instances join, their audio threads send captured audio, the engine
    /// settles the takes, saves them, renders the sync track, and the render plays the double on
    /// the lead's timing.
    #[test]
    fn captured_takes_get_synced() {
        use crate::session::{registry, Packet, PACKET};
        let dir = std::env::temp_dir().join(format!("s_stack_engine_{}", std::process::id()));
        std::env::set_var("S_STACK_CAPTURES", &dir);
        let reg = registry();
        reg.sample_rate.store(48_000.0, Ordering::Relaxed);
        let new_track = || (Arc::new(std::sync::RwLock::new(TrackState::default())), Arc::new(std::sync::RwLock::new(Globals::default())));
        let (lead_state, lead_globals) = new_track();
        let (dbl_state, dbl_globals) = new_track();
        let (lead, mut lead_ends) = reg.join(lead_state, lead_globals, 1);
        let (dbl, mut dbl_ends) = reg.join(dbl_state, dbl_globals, 2);
        let lead_uid = read(&lead.state).uid;
        reg.set_role(lead_uid, Role::Ref, 1);
        assert_eq!(read(&dbl.state).group, 1, "the sync track follows the new REF");

        // A melody, and the same melody sung 60 ms late
        let melody = |delay: f32| -> Vec<f32> {
            let mut out = vec![0.0f32; 48_000 * 4];
            for (k, (start, len)) in [(0.3, 0.4), (0.9, 0.5), (1.6, 0.3), (2.2, 0.9)].iter().enumerate() {
                let f = [196.0, 220.0, 247.0, 196.0][k];
                let a = ((start + delay) * 48_000.0) as usize;
                for i in 0..(len * 48_000.0) as usize {
                    let t = i as f32 / 48_000.0;
                    let env = (t / 0.02).min(1.0) * ((len - t) / 0.03).clamp(0.0, 1.0);
                    out[a + i] = 0.3 * env * (1..12).map(|h| (std::f32::consts::TAU * f * h as f32 * t).sin() / h as f32).sum::<f32>();
                }
            }
            out
        };
        let (a, b) = (melody(0.0), melody(0.06));
        for (ends, audio) in [(&mut lead_ends, &a), (&mut dbl_ends, &b)] {
            for (n, chunk) in audio.chunks(PACKET).enumerate() {
                let mut p = Packet { pos: (n * PACKET) as u64, len: chunk.len() as u32, data: [0.0; PACKET] };
                p.data[..chunk.len()].copy_from_slice(chunk);
                while ends.feed.push(p).is_err() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
        reg.wake();

        // Wait for the render
        let t0 = Instant::now();
        let mut current = None;
        while t0.elapsed() < Duration::from_secs(60) {
            dbl_ends.render.install_latest(&mut current);
            if current.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let rendered = current.flatten().map(craft_rt::Owned::into_inner).expect("a render");
        // The double's notes now start where the lead's do
        let onset = |x: &dyn Fn(usize) -> f32, from: usize| (from..from + 9600).find(|&i| x(i).abs() > 0.02).unwrap_or(0);
        for start in [0.3f32, 0.9, 1.6, 2.2] {
            let from = ((start - 0.1) * 48_000.0) as usize;
            let want = onset(&|i| a[i], from);
            let got = onset(&|i| rendered.sample(i).unwrap_or(0.0), from);
            assert!((got as i64 - want as i64).abs() < 480, "note at {start}: {got} vs {want}");
        }
        // Both captures were saved
        let t1 = Instant::now();
        while !(capture_path(&read(&dbl.state).capture_id).is_some_and(|p| p.exists()) && capture_path(&read(&lead.state).capture_id).is_some_and(|p| p.exists())) && t1.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(capture_path(&read(&dbl.state).capture_id).unwrap().exists());
        // The render is published before the engine finishes the job that produced it.
        let t2 = Instant::now();
        while *lock(&reg.status) != Status::InSync && t2.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*lock(&reg.status), Status::InSync);
        reg.leave(&lead);
        reg.leave(&dbl);
        assert!(lock(&reg.engine).is_none(), "the last one out stops the engine");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn monitoring_doesnt_change_the_render_key() {
        let t = TrackState::default();
        let r = TrackState { role: Role::Ref, group: 1, ..Default::default() };
        let g = Globals::default();
        let k = render_key(&t, &r, &g, 1, 1);
        let quiet = TrackState { mute: true, level_db: -6.0, name: "x".into(), ..t.clone() };
        assert_eq!(k, render_key(&quiet, &r, &g, 1, 1));
        let tighter = TrackState { time: 50.0, ..t };
        assert_ne!(k, render_key(&tighter, &r, &g, 1, 1));
    }
}
