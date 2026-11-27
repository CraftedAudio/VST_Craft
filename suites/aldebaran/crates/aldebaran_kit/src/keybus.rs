//! The key bus: KeySense sends a key, scale and (optionally) reference tuning, and every
//! Aldebaran tuner set to receive keys takes it.
//!
//! The plugins are separate files, so they share no memory even inside one host, and some hosts
//! run each plugin in its own process. A sent key is written to a small file in the temp folder;
//! every receiving instance watches the file from a background thread.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The scale of a sent key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BusScale {
    Major,
    Minor,
    Chromatic,
}

/// What a send carries.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KeyMessage {
    /// Pitch class of the key (0 = C).
    pub root: u8,
    pub scale: BusScale,
    /// The reference to tune to (A4 in Hz), if the sender includes tuning.
    pub a4: Option<f32>,
}

impl KeyMessage {
    /// The reference as cents from A = 440 Hz, if one is included.
    pub fn detune_cents(&self) -> Option<f32> {
        self.a4.map(|a| 1200.0 * (a / 440.0).log2())
    }

    /// "A Minor", "C# Major", "Chromatic".
    pub fn label(&self) -> String {
        const NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
        let root = NAMES[self.root as usize % 12];
        match self.scale {
            BusScale::Major => format!("{root} Major"),
            BusScale::Minor => format!("{root} Minor"),
            BusScale::Chromatic => "Chromatic".to_owned(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    seq: u64,
    from: u64,
    key: KeyMessage,
}

fn path() -> PathBuf {
    std::env::temp_dir().join("Aldebaran Audio").join("key-bus.json")
}

fn now_ns() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

/// A number naming this instance on the bus.
pub fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    now_ns() ^ ((std::process::id() as u64) << 40) ^ NEXT.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn read() -> Option<Envelope> {
    let text = std::fs::read_to_string(path()).ok()?;
    serde_json::from_str(&text).ok()
}

/// Sends a key to every receiving tuner.
pub fn send(from: u64, key: KeyMessage) -> std::io::Result<()> {
    let p = path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let msg = Envelope { seq: now_ns(), from, key };
    let text = serde_json::to_string(&msg).map_err(std::io::Error::other)?;
    // Written whole and then renamed, so a reader never sees half a message
    let tmp = p.with_extension(format!("{from:x}.tmp"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &p).or_else(|_| {
        let _ = std::fs::remove_file(&p);
        std::fs::rename(&tmp, &p)
    })
}

/// Watches the bus for one instance. Dropping it stops the thread.
pub struct Listener {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

impl Listener {
    /// Starts watching; `on_key` runs on the watcher's thread for every key sent from now on
    /// by another instance.
    pub fn spawn(id: u64, on_key: impl Fn(KeyMessage) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::Builder::new()
            .name("Aldebaran key bus".into())
            .spawn(move || {
                // Only what's sent from now on counts
                let mut last = read().map_or(0, |m| m.seq);
                let mut stamp = std::fs::metadata(path()).and_then(|m| m.modified()).ok();
                while !flag.load(Ordering::Relaxed) {
                    std::thread::park_timeout(Duration::from_millis(200));
                    let now = std::fs::metadata(path()).and_then(|m| m.modified()).ok();
                    if now == stamp {
                        continue;
                    }
                    stamp = now;
                    let Some(m) = read() else { continue };
                    if m.seq <= last {
                        continue;
                    }
                    last = m.seq;
                    if m.from != id {
                        on_key(m.key);
                    }
                }
            })
            .ok();
        Self { stop, handle }
    }
}

/// A tuner's side of the bus: takes keys from the watcher thread and hands them to the GUI
/// thread, where they're set as parameters.
///
/// Parameters can only be set (with the host told) through the editor's GUI context, which
/// exists once the editor has been opened. Until then a received key is set directly in the
/// parameters: the tuner uses it and saves it with the project, though the host's own display
/// of those parameters may lag until it next reads them.
pub struct KeyReceiver {
    /// Whether this instance takes keys (saved with the project).
    pub enabled: Arc<AtomicBool>,
    inbox: std::sync::Mutex<Option<KeyMessage>>,
    gui: std::sync::Mutex<Option<nice_plug::context::gui::GuiContext>>,
    listener: std::sync::Mutex<Option<Listener>>,
    /// Keys taken so far, and the last one (the editor shows a note when it changes).
    pub received: AtomicU64,
    last: std::sync::Mutex<Option<KeyMessage>>,
}

impl KeyReceiver {
    pub fn new(enabled: Arc<AtomicBool>) -> Arc<Self> {
        Arc::new(Self {
            enabled,
            inbox: Default::default(),
            gui: Default::default(),
            listener: Default::default(),
            received: AtomicU64::new(0),
            last: Default::default(),
        })
    }

    /// Starts watching the bus (once). `wake` asks for [`KeyReceiver::take`] to run on the
    /// GUI thread: the plugin's `AsyncExecutor::execute_gui` with its receive task.
    pub fn start(self: &Arc<Self>, wake: impl Fn() + Send + 'static) {
        let mut listener = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        if listener.is_some() {
            return;
        }
        let me = Arc::downgrade(self);
        *listener = Some(Listener::spawn(new_id(), move |key| {
            let Some(me) = me.upgrade() else { return };
            if !me.enabled.load(Ordering::Relaxed) {
                return;
            }
            *me.inbox.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
            wake();
        }));
    }

    /// The editor's GUI context, kept for setting received keys after the window closes.
    pub fn set_gui(&self, gui: nice_plug::context::gui::GuiContext) {
        *self.gui.lock().unwrap_or_else(|e| e.into_inner()) = Some(gui);
    }

    /// The key waiting to be applied, if any, with the GUI context to apply it through.
    /// Call on the GUI thread.
    pub fn take(&self) -> Option<(KeyMessage, Option<nice_plug::context::gui::GuiContext>)> {
        let key = self.inbox.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
        self.received.fetch_add(1, Ordering::Relaxed);
        Some((key, self.gui.lock().unwrap_or_else(|e| e.into_inner()).clone()))
    }

    /// The last key taken.
    pub fn last(&self) -> Option<KeyMessage> {
        *self.last.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Sets a parameter from a received key: through the GUI context if there is one (so the host
/// hears of it), otherwise directly.
pub fn set_received<P: nice_plug::prelude::Param>(gui: Option<&nice_plug::context::gui::GuiContext>, p: &P, v: P::Plain) {
    match gui {
        Some(g) => {
            let s = g.param_setter();
            s.begin_set_parameter(p);
            s.set_parameter(p, v);
            s.end_set_parameter(p);
        }
        // SAFETY: parameter values are atomics; this runs on the GUI thread, as hosts do when
        // they set a value while the plugin isn't processing
        None => unsafe {
            p.as_ptr()._internal_set_normalized_value(p.preview_normalized(v));
        },
    }
}

/// Sets a tuner's Key, Scale and (if the key carries tuning) Detune from a received key. The
/// scale parameter needs "Chromatic", "Major" and "Minor" variants; Detune is in cents.
pub fn apply_key<K, S>(gui: Option<&nice_plug::context::gui::GuiContext>, key: &nice_plug::prelude::EnumParam<K>, scale: &nice_plug::prelude::EnumParam<S>, detune: &nice_plug::prelude::FloatParam, m: &KeyMessage)
where
    K: nice_plug::prelude::Enum + PartialEq + 'static,
    S: nice_plug::prelude::Enum + PartialEq + 'static,
{
    let name = match m.scale {
        BusScale::Major => "Major",
        BusScale::Minor => "Minor",
        BusScale::Chromatic => "Chromatic",
    };
    set_received(gui, key, K::from_index(m.root as usize % 12));
    if let Some(i) = S::variants().iter().position(|v| *v == name) {
        set_received(gui, scale, S::from_index(i));
    }
    if let Some(cents) = m.detune_cents() {
        set_received(gui, detune, (cents * 10.0).round().clamp(-1000.0, 1000.0) / 10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn a_sent_key_reaches_other_instances_but_not_the_sender() {
        let got_a = Arc::new(Mutex::new(Vec::new()));
        let got_b = Arc::new(Mutex::new(Vec::new()));
        let (ida, idb) = (new_id(), new_id());
        let (ga, gb) = (got_a.clone(), got_b.clone());
        let _la = Listener::spawn(ida, move |k| ga.lock().unwrap().push(k));
        let _lb = Listener::spawn(idb, move |k| gb.lock().unwrap().push(k));
        std::thread::sleep(Duration::from_millis(300));
        let key = KeyMessage { root: 9, scale: BusScale::Minor, a4: Some(442.0) };
        send(idb, key).unwrap();
        let t = std::time::Instant::now();
        while got_a.lock().unwrap().is_empty() && t.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(got_a.lock().unwrap().as_slice(), &[key]);
        assert!(got_b.lock().unwrap().is_empty());
        assert_eq!(key.label(), "A Minor");
        assert!((key.detune_cents().unwrap() - 7.85).abs() < 0.01);
    }
}
