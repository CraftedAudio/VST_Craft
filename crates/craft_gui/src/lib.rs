//! egui pieces shared by every plugin suite: suite identity, presets, undo/A-B history, the
//! spectrum analyzer, meter ballistics, window sizing, and the standard (flat, modern) widget set
//! and theme.
//! Suites with their own look (such as hardware-style panels) build their widgets in their kit
//! crate and still use the non-visual parts here.

pub mod history;
pub mod knob;
pub mod meter;
pub mod presets;
pub mod spectrum;
pub mod suite;
pub mod theme;
pub mod widgets;
pub mod window;

pub use knob::Knob;
