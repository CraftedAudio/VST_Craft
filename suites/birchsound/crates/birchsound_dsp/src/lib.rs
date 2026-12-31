//! birchsound signal processing, free of nice-plug.
//!
//! - [`grid`]: the log-frequency band grid and variable-width smoothing across it.
//! - [`analysis`]: what the engines share: the spectrum measurement and small helpers.
//! - [`balance`]: evens out the tone around the trend of the input.
//! - [`curve`]: the depth curve (what the nodes on the graph do).
//! - [`detect`]: finds resonances and turns them into cuts.
//! - [`fir`]: zero-latency time-varying FIR filtering, minimum or linear phase.
//! - [`fuller`]: the complete adaptive tone shaper.
//! - [`smoother`]: the complete resonance suppressor.

pub mod analysis;
pub mod balance;
pub mod curve;
pub mod detect;
pub mod fir;
pub mod fuller;
pub mod grid;
pub mod smoother;

#[inline]
pub(crate) fn db_to_gain(db: f32) -> f32 {
    (db * (std::f32::consts::LN_10 / 20.0)).exp()
}

/// Power to dB, floored at -160 dB.
#[inline]
pub(crate) fn power_db(p: f32) -> f32 {
    10.0 * (p + 1e-16).log10()
}
