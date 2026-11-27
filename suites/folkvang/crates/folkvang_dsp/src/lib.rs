//! Folkvang Audio signal processing.
//!
//! - [`blocks`]: reverb building blocks (delay lines, allpasses, loop damping, modulators)
//! - [`vintage`]: the multi-mode "era" reverb used by EraVerb
//!
//! Everything is written from the public reverb literature (Schroeder allpass diffusers,
//! Moorer/Jot feedback delay networks with frequency-dependent loop gains, Dattorro-style
//! allpass-loop tanks), not from any product's code.

// Per-channel and per-line loops read clearest with explicit indices
#![allow(clippy::needless_range_loop)]

pub mod blocks;
pub mod vintage;
