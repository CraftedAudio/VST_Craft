//! DSP of the Nucleon Audio mastering modules, independent of the plugin framework so it can
//! be tested directly.
//!
//! Foundations: [`stft`] (spectral processing), [`fir`] (long linear-phase filters),
//! [`crossover`] (multiband splitting), [`channels`] (stereo, mid/side, left/right and
//! transient/sustain processing).

pub mod channels;
pub mod crossover;
pub mod fir;
pub mod stft;
pub mod util;
pub mod eq;
pub mod dyneq;
pub mod dynamics;
pub mod exciter;
pub mod imager;
pub mod impact;
pub mod maximizer;
pub mod bass;
pub mod spectral;
pub mod targets;
pub mod clarity;
pub mod shaper;
pub mod stabilizer;
pub mod lowfocus;
pub mod peak_restore;
pub mod separation;
pub mod matcheq;
pub mod retro;
pub mod codec;
pub mod dither;
pub mod vinyl;
