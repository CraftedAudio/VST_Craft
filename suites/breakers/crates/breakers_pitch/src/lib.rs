//! Shared by the Breakers vocal tuners, B-Pitch and B-Pitch RT:
//!
//! - [`store::ScaleStore`]: the root, scale, note rules, tuning and range, saved with the
//!   project and read by the audio thread without blocking.
//! - [`bus`]: Send Scale to All and Receive Key between instances of both plugins.
//! - [`look`]: the studio look both front panels share (palette, rule marks, lamps, boxes).

pub mod bus;
pub mod look;
pub mod store;

pub use store::ScaleStore;

/// Maps a detected key (from `craft_tune::detect::KeyDetector`) to a scale preset index.
pub fn preset_for_detected(scale: craft_tune::notes::Scale) -> usize {
    let name = match scale {
        craft_tune::notes::Scale::Minor => "Natural Minor",
        _ => "Major",
    };
    craft_tune::grid::PRESETS.iter().position(|p| p.name == name).unwrap_or(craft_tune::grid::CHROMATIC)
}
