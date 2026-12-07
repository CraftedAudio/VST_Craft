//! Filter design and processing.
//!
//! Filters are designed as analog prototypes in pole/zero form, transformed to the requested
//! shape, digitized with a pre-warped bilinear transform and finally split into cascaded biquad
//! sections. Everything here is allocation-free so it can run on the audio thread.

mod biquad;
mod crossover;
mod design;
pub mod elliptic;
pub mod shelf;
mod svf;
pub mod zpk;

pub use biquad::{Biquad, BiquadState, Sos, MAX_SECTIONS};
pub use crossover::ThreeBandSplit;
pub use design::{design_band, BandDesign, Shape};
pub use svf::{Svf, SvfBell, SvfOut};
