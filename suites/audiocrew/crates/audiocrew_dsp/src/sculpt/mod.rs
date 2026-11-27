//! SoundSculptor's engine: a chain of effects ("modules") whose parameters are moved by drawn
//! LFO waves and envelope followers, each module split into up to three bands.
//!
//! - [`patch`]: the setup that isn't host parameters (chain, waves, timing, envelopes,
//!   palette, trigger setup), plain serde data.
//! - [`wave`]: drawn waves and their editing; [`presets`]: built-in waves and defaults.
//! - [`compile`]: the patch made ready for the audio thread.
//! - [`lfo`], [`env`], [`bands`], [`trigger`]: clocks and lanes, envelope followers, band
//!   splitting, transient detection.
//! - [`fx`]: the effects; [`noisegen`] and [`irgen`]: the built-in noises and responses.
//! - [`engine`]: runs it all; [`shared`]: what it shares with the editor and the loader.

pub mod bands;
pub mod compile;
pub mod controls;
pub mod engine;
pub mod env;
pub mod fx;
pub mod irgen;
pub mod lfo;
pub mod noisegen;
pub mod patch;
pub mod presets;
pub mod shared;
pub mod trigger;
pub mod util;
pub mod wave;

pub use compile::{compile, Compiled};
pub use controls::Controls;
pub use engine::{Engine, NoteOn, Transport};
pub use patch::{Kind, Patch};
