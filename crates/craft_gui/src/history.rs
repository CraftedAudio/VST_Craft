//! Undo/redo and A/B comparison based on parameter snapshots.
//!
//! Snapshots are restored by setting parameters through the host (rather than loading a full
//! plugin state), so the audio keeps running without being reset. Plugins with state outside
//! their parameters (see [`ExtraState`]) can have it captured and restored along with them.

use crate::presets::ExtraState;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use std::cell::RefCell;
use std::sync::Arc;

const MAX_UNDO: usize = 100;
/// Frames to wait after an interaction before recording, so values set through the host have
/// arrived (they are applied asynchronously).
const SETTLE_FRAMES: u8 = 8;

#[derive(Clone, PartialEq)]
pub struct Snapshot(Vec<f32>, Option<Arc<serde_json::Value>>);

pub struct History {
    ptrs: Vec<ParamPtr>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last: Option<Snapshot>,
    ab: [Option<Snapshot>; 2],
    pub active_ab: usize,
    /// Idle frames left before recording an undo state, or 0.
    pending: u8,
    extra: Option<Arc<dyn ExtraState>>,
    /// The extra state captured last, by version (capturing it every frame would be wasteful).
    extra_cache: RefCell<Option<(u64, Arc<serde_json::Value>)>>,
}

impl History {
    pub fn new(params: &dyn Params) -> Self {
        Self::excluding(params, &[])
    }

    /// Like [`History::new`], but leaves out parameters that move by themselves (such as a fader
    /// written by the plugin's own engine), so undo and A/B never touch them.
    pub fn excluding(params: &dyn Params, ids: &[&str]) -> Self {
        Self {
            ptrs: params.param_map().into_iter().filter(|(id, _, _)| !ids.contains(&id.as_str())).map(|(_, p, _)| p).collect(),
            undo: Vec::new(),
            redo: Vec::new(),
            last: None,
            ab: [None, None],
            active_ab: 0,
            pending: 0,
            extra: None,
            extra_cache: RefCell::new(None),
        }
    }

    /// Undo and A/B also cover `extra`.
    pub fn with_extra(mut self, extra: Arc<dyn ExtraState>) -> Self {
        self.extra = Some(extra);
        self
    }

    fn capture(&self) -> Snapshot {
        let extra = self.extra.as_ref().map(|x| {
            let version = x.version();
            let mut cache = self.extra_cache.borrow_mut();
            match cache.as_ref() {
                Some((v, value)) if *v == version => value.clone(),
                _ => {
                    let value = Arc::new(x.capture());
                    *cache = Some((version, value.clone()));
                    value
                }
            }
        });
        // SAFETY: The pointers come from the plugin's own `Params` object, which outlives the editor
        Snapshot(
            self.ptrs
                .iter()
                .map(|p| unsafe { p.unmodulated_normalized_value() })
                .collect(),
            extra,
        )
    }

    fn restore(&self, gui: &GuiContext, snap: &Snapshot) {
        let current = self.capture();
        for ((ptr, &value), &now) in self.ptrs.iter().zip(&snap.0).zip(&current.0) {
            if (value - now).abs() > f32::EPSILON {
                // SAFETY: See `capture()`
                unsafe {
                    gui.raw_begin_set_parameter(*ptr);
                    gui.raw_set_parameter_normalized(*ptr, value);
                    gui.raw_end_set_parameter(*ptr);
                }
            }
        }
        if let (Some(x), Some(value)) = (&self.extra, &snap.1) {
            if current.1.as_ref() != Some(value) {
                x.restore(Some(value));
            }
        }
    }

    /// Marks that the user just interacted with the GUI, so an undo state may be recorded once
    /// the resulting parameter changes have come back from the host.
    pub fn touch(&mut self) {
        self.pending = SETTLE_FRAMES;
    }

    /// Records an undo state if the parameters changed since the last one. Call once per frame
    /// while no gesture is in progress.
    pub fn commit_if_changed(&mut self) {
        if self.pending > 0 {
            self.pending -= 1;
            if self.pending > 0 {
                return;
            }
            let now = self.capture();
            if let Some(last) = &self.last {
                if *last != now {
                    self.undo.push(last.clone());
                    if self.undo.len() > MAX_UNDO {
                        self.undo.remove(0);
                    }
                    self.redo.clear();
                }
            }
            self.last = Some(now);
        } else {
            // Changes without GUI interaction (automation) don't create undo states
            self.last = Some(self.capture());
        }
    }

    /// Whether an undo state is waiting to be recorded (the editor keeps repainting until then).
    pub fn is_pending(&self) -> bool {
        self.pending > 0
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, gui: &GuiContext) {
        if let Some(snap) = self.undo.pop() {
            self.redo.push(self.capture());
            self.restore(gui, &snap);
            self.last = Some(snap);
        }
    }

    pub fn redo(&mut self, gui: &GuiContext) {
        if let Some(snap) = self.redo.pop() {
            self.undo.push(self.capture());
            self.restore(gui, &snap);
            self.last = Some(snap);
        }
    }

    /// Switches between the A and B states.
    pub fn toggle_ab(&mut self, gui: &GuiContext) {
        let current = self.capture();
        let other = 1 - self.active_ab;
        self.ab[self.active_ab] = Some(current.clone());
        if let Some(snap) = self.ab[other].clone() {
            self.undo.push(current);
            self.restore(gui, &snap);
            self.last = Some(snap);
        }
        self.active_ab = other;
    }

    /// Copies the active state to the inactive slot.
    pub fn copy_to_other(&mut self) {
        self.ab[1 - self.active_ab] = Some(self.capture());
    }

    pub fn states_equal(&self) -> bool {
        self.ab[1 - self.active_ab]
            .as_ref()
            .is_some_and(|s| *s == self.capture())
    }
}
