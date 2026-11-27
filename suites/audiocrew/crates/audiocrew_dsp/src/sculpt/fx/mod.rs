//! The effects. Each has a settings struct (from host parameters, not modulated), and a state
//! per band that processes one stereo frame with its lanes' values (0..1).

pub mod basic;
pub mod comp;
pub mod crush;
pub mod drive;
pub mod echo;
pub mod filter;
pub mod flow;
pub mod noise;
pub mod pitch;
pub mod reverb;
pub mod time;

/// What every effect may need besides its own settings.
#[derive(Debug, Clone, Copy)]
pub struct Ctx {
    pub sr: f32,
    pub bpm: f32,
    pub beats_per_bar: f32,
    /// The band's LFO cycle (samples).
    pub period: f32,
}

/// A lane value (0..1) as semitones, +-24 around the middle.
#[inline]
pub fn semitones(m: f32) -> f32 {
    (m - 0.5) * 48.0
}
