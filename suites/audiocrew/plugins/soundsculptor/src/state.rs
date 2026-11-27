//! The patch as the plugin, its editor and presets share it.

use audiocrew_dsp::sculpt::shared::Handoff;
use audiocrew_dsp::sculpt::{compile, Patch};
use craft_gui::presets::ExtraState;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// Owns nothing the host saves itself: `patch` is the plugin's persisted field. Every change
/// is compiled and handed to the audio thread.
pub struct PatchHandle {
    pub patch: Arc<RwLock<Patch>>,
    pub handoff: Arc<Handoff>,
    version: AtomicU64,
}

impl PatchHandle {
    pub fn new(patch: Arc<RwLock<Patch>>) -> Self {
        let h = Self { patch, handoff: Arc::new(Handoff::default()), version: AtomicU64::new(1) };
        h.publish();
        h
    }

    pub fn snapshot(&self) -> Patch {
        self.patch.read().map(|p| p.clone()).unwrap_or_default()
    }

    /// Replaces the patch and hands it to the audio thread.
    pub fn set(&self, mut patch: Patch) {
        patch.sanitize();
        if let Ok(mut p) = self.patch.write() {
            *p = patch;
        }
        self.publish();
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    /// Compiles the current patch and hands it to the audio thread.
    pub fn publish(&self) {
        let compiled = self.patch.read().ok().map(|p| compile(&p));
        if let Some(c) = compiled {
            self.handoff.publish(c);
        }
    }

    /// After the host restored the patch behind the handle's back.
    pub fn changed_externally(&self) {
        if let Ok(mut p) = self.patch.write() {
            p.sanitize();
        }
        self.publish();
        self.version.fetch_add(1, Ordering::Relaxed);
    }
}

impl ExtraState for PatchHandle {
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

/// A handle for tests and the plugin's construction.
pub fn handle(patch: Arc<RwLock<Patch>>) -> Arc<PatchHandle> {
    Arc::new(PatchHandle::new(patch))
}
