//! Vocal tuning, shared by every suite's pitch-correction plugins: notes and scales, vibrato
//! analysis, pitch correction, key and range detection, the real-time tuner built from them, and
//! the graph-mode rendering of a tracked performance.
//!
//! The pieces are kept separate so graphical, non-real-time editors can reuse the analysis and
//! correction on captured performances.

pub mod beat;
pub mod choir;
pub mod correct;
pub mod detect;
pub mod doubler;
pub mod graph;
pub mod grid;
pub mod harmony;
pub mod notes;
pub mod room;
pub mod segment;
pub mod songkey;
pub mod transition;
pub mod tuner;
pub mod vibrato;
pub mod warp;
