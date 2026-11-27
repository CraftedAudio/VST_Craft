//! Breakers Audio: suite identity and the hardware-style UI kit.
//!
//! Breakers plugins are modeled on real hardware, so every plugin has its own front panel. This
//! crate holds what those panels share:
//!
//! - [`panel::Panel`] lays a panel out in fixed design coordinates (like a drawing of the unit's
//!   faceplate) and scales it to fit the window, keeping the aspect ratio
//! - [`panel::Faceplate`] paints the panel itself: finish, bevel, screws, silkscreen, sections
//! - [`skin`] loads PNG artwork (`include_bytes!`) for photo-real panels and filmstrip knobs
//! - [`controls`] are the hardware controls, all bound to plugin parameters: knobs (chicken-head,
//!   skirted, knurled or filmstrip), rotary selectors, toggle switches, lamp buttons, faders, VU
//!   meters with real needle ballistics, and LEDs
//! - [`classic`] holds what the Classics series shares (In/GR/Out VU meter, mains switch)
//! - [`florence`] holds what the Florence series shares (faceplate, wells, bar meters, level
//!   handles)
//! - [`toolbar`] is the software strip (presets, undo/redo, A/B) above a panel
//! - [`series`] names the product lines within the suite (each plugin shows its series badge)
//!
//! The non-visual parts of `craft_gui` (presets, undo/A-B history, meter ballistics) work with
//! these panels unchanged.

pub mod classic;
pub mod controls;
pub mod florence;
pub mod panel;
pub mod series;
pub mod session;
pub mod skin;
pub mod toolbar;

pub use controls::{Fader, HwKnob, KnobLook, KnobStyle, LampButton, Toggle, VuMeter};
pub use panel::{Faceplate, Finish, Panel};
pub use series::Series;

use craft_gui::suite::Suite;

pub const SUITE: Suite = Suite {
    name: "Breakers Audio",
    vendor: "Breakers Audio",
    url: "",
    email: "",
    folder: "Breakers Audio",
    clap_prefix: "com.breakersaudio",
};
