//! The scale settings, saved with the project.
//!
//! The editor (and the scale bus) edit it under a lock and bump a version; the audio thread
//! notices the new version and rebuilds its grid with a `try_lock`, so it never waits.
//!
//! A `ScaleStore` is a handle: clones share the same settings.

use craft_tune::grid::{Grid, ScaleState};
use nice_plug::params::persist::PersistentField;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
struct Inner {
    state: Mutex<ScaleState>,
    version: AtomicU64,
}

#[derive(Debug, Clone, Default)]
pub struct ScaleStore {
    inner: Arc<Inner>,
}

impl ScaleStore {
    pub fn new() -> Self {
        Self { inner: Arc::new(Inner { state: craft_dsp::sync::ready_mutex(ScaleState::default()), version: AtomicU64::new(1) }) }
    }

    /// A copy of the settings.
    pub fn get(&self) -> ScaleState {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Changes the settings.
    pub fn edit(&self, f: impl FnOnce(&mut ScaleState)) {
        let mut s = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
        drop(s);
        self.touch();
    }

    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::Acquire)
    }

    /// Marks the settings changed.
    pub fn touch(&self) {
        self.inner.version.fetch_add(1, Ordering::AcqRel);
    }

    /// Audio thread: the grid when the settings changed since `seen` and the lock is free
    /// (otherwise None, and it tries again next time).
    pub fn try_grid(&self, seen: &mut u64) -> Option<Grid> {
        let v = self.version();
        if v == *seen {
            return None;
        }
        let s = self.inner.state.try_lock().ok()?;
        *seen = v;
        Some(s.grid())
    }
}

impl<'a> PersistentField<'a, ScaleState> for ScaleStore {
    fn set(&self, new_value: ScaleState) {
        *self.inner.state.lock().unwrap_or_else(|e| e.into_inner()) = new_value;
        self.touch();
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&ScaleState) -> R,
    {
        f(&self.inner.state.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_tune::grid::Rule;

    #[test]
    fn edits_reach_the_audio_thread_once() {
        let s = ScaleStore::new();
        let handle = s.clone();
        let mut seen = 0;
        assert!(s.try_grid(&mut seen).is_some());
        assert!(s.try_grid(&mut seen).is_none());
        handle.edit(|st| st.set_rule(61, Rule::Bypass, true));
        let g = s.try_grid(&mut seen).unwrap();
        assert_eq!(g.rules[61], Rule::Bypass);
        PersistentField::set(&s, ScaleState::default());
        assert_eq!(s.try_grid(&mut seen).unwrap().rules[61], Rule::Legal);
    }
}
