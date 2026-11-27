//! The patch as the plugin and its editor share it.

use crate::engine::{ModShared, TargetDef};
use crate::patch::Patch;
use craft_gui::presets::ExtraState;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// Owns nothing the host saves itself: `patch` is the plugin's persisted field, so projects
/// restore it, and the handle publishes it to the audio thread whenever it changes.
pub struct ModHandle {
    pub patch: Arc<RwLock<Patch>>,
    pub shared: Arc<ModShared>,
    pub targets: &'static [TargetDef],
    version: AtomicU64,
}

impl ModHandle {
    pub fn new(patch: Arc<RwLock<Patch>>, targets: &'static [TargetDef]) -> Self {
        let h = Self { patch, shared: Arc::new(ModShared::default()), targets, version: AtomicU64::new(1) };
        h.publish();
        h
    }

    pub fn snapshot(&self) -> Patch {
        self.patch.read().map(|p| p.clone()).unwrap_or_default()
    }

    /// Replaces the patch and hands it to the audio thread.
    pub fn set(&self, patch: Patch) {
        if let Ok(mut p) = self.patch.write() {
            *p = patch;
        }
        self.publish();
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    /// Hands the current patch to the audio thread again (after the host restored a project).
    pub fn publish(&self) {
        if let Ok(p) = self.patch.read() {
            self.shared.publish(&p, self.targets);
        }
    }

    /// Call after the patch changed behind the handle's back (a host state load).
    pub fn changed_externally(&self) {
        self.publish();
        self.version.fetch_add(1, Ordering::Relaxed);
    }
}

impl ExtraState for ModHandle {
    fn capture(&self) -> serde_json::Value {
        serde_json::to_value(self.snapshot()).unwrap_or(serde_json::Value::Null)
    }

    fn restore(&self, value: Option<&serde_json::Value>) {
        let patch = value.and_then(|v| serde_json::from_value::<Patch>(v.clone()).ok()).unwrap_or_default();
        self.set(patch);
    }

    fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }
}
