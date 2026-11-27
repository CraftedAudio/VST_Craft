//! Send Scale to All and Receive Key: passing a scale between instances.
//!
//! B-Pitch and B-Pitch RT are separate plugin files, so they share no memory even inside one
//! host. A sent scale is written to a small file in the temp folder; every instance watches the
//! file from a background thread and, if it receives keys, takes the root, scale, note rules
//! and tuning (keeping its own range). Instances in hosts that run plugins in separate processes
//! receive it the same way.

use craft_tune::grid::ScaleState;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ScaleStore;

#[derive(Serialize, Deserialize)]
struct Message {
    seq: u64,
    from: u64,
    state: ScaleState,
}

fn path() -> PathBuf {
    std::env::temp_dir().join("Breakers Audio").join("pitch-scale-bus.json")
}

fn now_ns() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

/// A number naming this instance on the bus.
pub fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    now_ns() ^ (std::process::id() as u64) << 40 ^ NEXT.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn read() -> Option<Message> {
    let text = std::fs::read_to_string(path()).ok()?;
    serde_json::from_str(&text).ok()
}

/// Sends `state` to every other instance (Send Scale to All).
pub fn send(from: u64, state: &ScaleState) -> std::io::Result<()> {
    let p = path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let msg = Message { seq: now_ns(), from, state: state.clone() };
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
    /// Counts scales received (the editor shows a note when it changes).
    pub received: Arc<AtomicU64>,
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
    /// Starts watching. `id` is this instance (its own sends are ignored); `receive` says
    /// whether it takes scales right now.
    pub fn spawn(id: u64, store: ScaleStore, receive: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let received = Arc::new(AtomicU64::new(0));
        let (flag, count) = (stop.clone(), received.clone());
        let handle = std::thread::Builder::new()
            .name("Breakers scale bus".into())
            .spawn(move || {
                // Only what's sent from now on counts
                let mut last = read().map_or(0, |m| m.seq);
                let mut stamp = std::fs::metadata(path()).and_then(|m| m.modified()).ok();
                while !flag.load(Ordering::Relaxed) {
                    std::thread::park_timeout(Duration::from_millis(300));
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
                    if m.from == id || !receive() {
                        continue;
                    }
                    store.edit(|s| {
                        let (lo, hi) = (s.lo, s.hi);
                        *s = m.state.clone();
                        s.set_range(lo, hi);
                    });
                    count.fetch_add(1, Ordering::Relaxed);
                }
            })
            .ok();
        Self { stop, handle, received }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_tune::grid::Rule;

    #[test]
    fn a_sent_scale_reaches_other_instances_that_receive() {
        let a = ScaleStore::new();
        let b = ScaleStore::new();
        a.edit(|s| s.set_range(40, 70));
        let on = Arc::new(AtomicBool::new(true));
        let flag = on.clone();
        let (ida, idb) = (new_id(), new_id());
        let _la = Listener::spawn(ida, a.clone(), Arc::new(|| true));
        let lb = Listener::spawn(idb, b.clone(), Arc::new(move || flag.load(Ordering::Relaxed)));
        std::thread::sleep(Duration::from_millis(400));
        let mut sent = ScaleState::from_preset(9, 3);
        sent.set_rule(61, Rule::Bypass, false);
        sent.set_range(10, 20);
        send(idb, &sent).unwrap();
        let t = std::time::Instant::now();
        while a.get().root != 9 && t.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let got = a.get();
        assert_eq!((got.root, got.preset, got.rule(61)), (9, 3, Rule::Bypass));
        // The receiver keeps its own range; the sender doesn't take its own scale
        assert_eq!((got.lo, got.hi), (40, 70));
        assert_eq!(b.get().root, 0);
        assert_eq!(lb.received.load(Ordering::Relaxed), 0);
    }
}
