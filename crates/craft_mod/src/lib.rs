//! Drag-and-drop modulation, shared by every plugin suite.
//!
//! - [`patch`]: the user's sources (XLFO step sequencers, envelope generators, envelope
//!   followers, MIDI sources, XY controllers and sliders) and the slots connecting them to
//!   targets, as plain data saved with the project and in presets
//! - [`engine`]: the real-time side, a fixed-size compiled copy of the patch that the audio
//!   thread runs without allocating, and the live values the editor shows
//! - [`handle`]: the patch shared by plugin and editor; it also carries the patch through
//!   presets, undo and A/B (`craft_gui::presets::ExtraState`)
//! - [`ui`]: the editor: the source section, the drag-and-drop connections, the slot panels and
//!   the indicators next to modulated controls
//!
//! A plugin declares its targets as a static [`engine::TargetDef`] list (keys are normally its
//! parameter IDs), feeds [`engine::ModEngine`] its audio levels, MIDI and transport once per
//! block, and adds `offset(target)` to the normalized value of each target.

pub mod engine;
pub mod handle;
pub mod patch;
pub mod presets;
pub mod ui;

pub use engine::{Level, ModEngine, ModShared, TargetDef, TickInput, MAX_BAND_INPUTS};
pub use handle::ModHandle;
pub use patch::{Patch, Target, MAX_XY};
pub use ui::ModUi;
