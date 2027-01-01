//! DSP building blocks shared by every plugin suite in the workspace. Kept free of plugin and
//! GUI frameworks so it builds and tests quickly.

pub mod convolution;
pub mod dither;
pub mod dsp;
pub mod eqfit;
pub mod filter;
pub mod halfband_iir;
pub mod loudness;
pub mod oversampling;
pub mod pitch;
pub mod pitch_track;
pub mod psola;
pub mod sync;
pub mod tempo;
pub mod truepeak;
pub mod units;
