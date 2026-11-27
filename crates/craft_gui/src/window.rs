//! Plugin window sizing: the default size, capped so large panels still fit on the screen, and
//! the remembered size.
//!
//! Every editor builds its state with [`editor_state`]. The default size is the full design
//! size unless that is larger than [`MAX_OPEN`], in which case it's scaled down to fit, keeping
//! the proportions.
//!
//! [`remember`] makes windows open at the size the user last gave them:
//! - each instance keeps its own size in the project (the [`Remembered`] field in its
//!   parameters), so a project reopens with every window as it was;
//! - an instance without one (newly added, or from an older project) opens at the size last
//!   chosen for that plugin anywhere, kept in `Documents/<suite>/<plugin>/Window.json`;
//! - double-clicking the resize corner puts a window back to its default size.
//!
//! Sizes are logical pixels, so display scaling doesn't change them.

use crate::suite::PluginId;
use egui::{vec2, Vec2};
use nice_plug::editor::dpi::LogicalSize;
use nice_plug::params::persist::PersistentField;
use nice_plug_egui::{EguiEditorState, WindowMemory};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The largest window a plugin opens at, in logical pixels (toolbar included). At 125 % display
/// scaling this is 1300 x 875 screen pixels, which fits a 1920 x 1080 screen with the host's
/// window frame.
pub const MAX_OPEN: Vec2 = vec2(1040.0, 700.0);

/// The opening scale of a panel of `design` size with `fixed_height` stacked on it (a toolbar
/// that doesn't scale): 1, or less if the window would be larger than [`MAX_OPEN`].
pub fn open_scale(design: Vec2, fixed_height: f32) -> f32 {
    (MAX_OPEN.x / design.x).min((MAX_OPEN.y - fixed_height) / design.y).min(1.0)
}

/// The opening window size of a panel of `design` size with `fixed_height` stacked on it.
pub fn open_size(design: Vec2, fixed_height: f32) -> Vec2 {
    let scale = open_scale(design, fixed_height);
    vec2((design.x * scale).round(), (design.y * scale).round() + fixed_height)
}

/// The editor state for a panel of `design` size with `fixed_height` stacked on it: opens at
/// [`open_size`] until [`remember`] gives it a memory.
pub fn editor_state(design: Vec2, fixed_height: f32) -> Arc<EguiEditorState> {
    let size = open_size(design, fixed_height);
    EguiEditorState::reset_on_open(LogicalSize::new(size.x as f64, size.y as f64), 1.0)
}

/// One instance's window size, saved with the project. Put it in the plugin's parameters as
/// `#[persist = "editor-size"] pub window: craft_gui::window::Remembered` and pass it to
/// [`remember`]. (Not "window-size": a first test build saved grown sizes under that key, and
/// projects saved with it should open at the default size.)
#[derive(Debug, Clone, Default)]
pub struct Remembered(Arc<Mutex<Option<WindowSize>>>);

/// A remembered window size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
}

impl Remembered {
    pub fn get(&self) -> Option<WindowSize> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set(&self, size: Option<WindowSize>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = size;
    }
}

impl<'a> PersistentField<'a, Option<WindowSize>> for Remembered {
    fn set(&self, new_value: Option<WindowSize>) {
        Remembered::set(self, new_value.filter(WindowSize::plausible));
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Option<WindowSize>) -> R,
    {
        f(&self.get())
    }
}

impl WindowSize {
    /// Whether this could be a real window (not a damaged or nonsense value).
    fn plausible(&self) -> bool {
        let ok = |v: f32| v.is_finite() && (100.0..=20_000.0).contains(&v);
        ok(self.width) && ok(self.height)
    }
}

/// Makes `state`'s windows open at the remembered size (see the module docs) and returns it, for
/// passing to the editor. `instance` is the plugin's [`Remembered`] parameter field.
pub fn remember(state: &Arc<EguiEditorState>, instance: &Remembered, plugin: PluginId) -> Arc<EguiEditorState> {
    state.remember_with(Arc::new(Memory { instance: instance.clone(), plugin, changed: AtomicBool::new(false), min: None }));
    state.clone()
}

/// Like [`remember`], but a remembered size smaller than `min` opens at `min` (for an editor
/// that grew, so sizes saved before still fit its layout).
pub fn remember_at_least(state: &Arc<EguiEditorState>, instance: &Remembered, plugin: PluginId, min: Vec2) -> Arc<EguiEditorState> {
    state.remember_with(Arc::new(Memory { instance: instance.clone(), plugin, changed: AtomicBool::new(false), min: Some(min) }));
    state.clone()
}

/// The last size chosen for a plugin, shared by its new instances.
fn last_size_file(plugin: PluginId) -> Option<PathBuf> {
    crate::presets::plugin_dir(plugin).map(|d| d.join("Window.json"))
}

fn load_last_size(plugin: PluginId) -> Option<WindowSize> {
    let text = std::fs::read_to_string(last_size_file(plugin)?).ok()?;
    serde_json::from_str::<WindowSize>(text.trim_start_matches('\u{feff}')).ok().filter(WindowSize::plausible)
}

fn save_last_size(plugin: PluginId, size: WindowSize) {
    // Unit tests never write to the user's Documents folder
    if cfg!(test) {
        return;
    }
    let Some(path) = last_size_file(plugin) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&size) {
        let _ = std::fs::write(path, text);
    }
}

#[derive(Debug)]
struct Memory {
    instance: Remembered,
    plugin: PluginId,
    /// Whether the user resized the window since it opened.
    changed: AtomicBool,
    /// The smallest size a remembered one opens at.
    min: Option<Vec2>,
}

impl WindowMemory for Memory {
    fn recall(&self) -> Option<(f32, f32)> {
        let min = self.min.unwrap_or(Vec2::ZERO);
        self.instance.get().or_else(|| load_last_size(self.plugin)).map(|s| (s.width.max(min.x), s.height.max(min.y)))
    }

    /// Only called for sizes the user chose (the resize corner, or a reset), never for resizes by
    /// the host, so a host that resizes windows by its own scale can't make them grow.
    fn store(&self, width: f32, height: f32) {
        let size = WindowSize { width: width.round(), height: height.round() };
        if size.plausible() {
            self.instance.set(Some(size));
            self.changed.store(true, Ordering::Relaxed);
            save_last_size(self.plugin, size);
        }
    }

    fn closed(&self, width: f32, height: f32) {
        let size = WindowSize { width: width.round(), height: height.round() };
        if self.instance.get().is_none() && size.plausible() {
            // Keep the size this instance opened at, whatever later instances choose.
            self.instance.set(Some(size));
        }
        self.changed.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_SUITE: crate::suite::Suite =
        crate::suite::Suite { name: "Test", vendor: "Test", url: "", email: "", folder: "craft_gui window test (never written)", clap_prefix: "test" };

    fn memory(instance: &Remembered) -> Memory {
        Memory { instance: instance.clone(), plugin: PluginId::new(&TEST_SUITE, "Test"), changed: AtomicBool::new(false), min: None }
    }

    #[test]
    fn a_minimum_raises_small_remembered_sizes() {
        let inst = Remembered::default();
        inst.set(Some(WindowSize { width: 860.0, height: 520.0 }));
        let m = Memory { min: Some(vec2(900.0, 660.0)), ..memory(&inst) };
        assert_eq!(m.recall(), Some((900.0, 660.0)));
    }

    #[test]
    fn the_saved_size_survives_a_project_round_trip_and_bad_values_are_ignored() {
        let a = Remembered::default();
        a.set(Some(WindowSize { width: 1234.0, height: 777.0 }));
        let json = a.map(|v| serde_json::to_string(v).unwrap());
        let b = Remembered::default();
        PersistentField::set(&b, serde_json::from_str::<Option<WindowSize>>(&json).unwrap());
        assert_eq!(b.get(), Some(WindowSize { width: 1234.0, height: 777.0 }));

        PersistentField::set(&b, Some(WindowSize { width: f32::NAN, height: 500.0 }));
        assert_eq!(b.get(), None);
        PersistentField::set(&b, Some(WindowSize { width: 5.0, height: 500.0 }));
        assert_eq!(b.get(), None);
    }

    #[test]
    fn an_instance_reopens_at_its_own_size() {
        let inst = Remembered::default();
        let m = memory(&inst);
        m.store(900.4, 600.6);
        assert_eq!(m.recall(), Some((900.0, 601.0)));
        assert!(m.changed.load(Ordering::Relaxed));
        // The instance memory is the project field
        assert_eq!(inst.get(), Some(WindowSize { width: 900.0, height: 601.0 }));
    }

    #[test]
    fn closing_keeps_the_size_an_instance_opened_at() {
        let inst = Remembered::default();
        let m = memory(&inst);
        m.closed(1040.0, 700.0);
        assert_eq!(inst.get(), Some(WindowSize { width: 1040.0, height: 700.0 }));
        // A size it already has isn't replaced by closing
        m.closed(500.0, 400.0);
        assert_eq!(inst.get(), Some(WindowSize { width: 1040.0, height: 700.0 }));
    }

    #[test]
    fn small_panels_open_at_full_size() {
        assert_eq!(open_size(vec2(900.0, 400.0), 30.0), vec2(900.0, 430.0));
    }

    #[test]
    fn large_panels_fit_the_cap_and_keep_their_shape() {
        let design = vec2(1200.0, 880.0);
        let size = open_size(design, 30.0);
        assert!(size.x <= MAX_OPEN.x && size.y <= MAX_OPEN.y);
        assert_eq!(size.y, MAX_OPEN.y);
        let aspect = size.x / (size.y - 30.0);
        assert!((aspect - design.x / design.y).abs() < 0.01);

        let wide = open_size(vec2(1240.0, 600.0), 30.0);
        assert_eq!(wide.x, MAX_OPEN.x);
        assert!(wide.y < MAX_OPEN.y);
    }
}
