//! Audio Crew signal processing, free of nice-plug so it builds and tests quickly.
//!
//! - [`sculpt`]: SoundSculptor's engine, a chain of effects whose parameters are moved by drawn
//!   LFO waves and envelope followers, each effect split into up to three bands.

#![allow(clippy::needless_range_loop)]

pub mod drag;
pub mod sculpt;
pub mod stop;
