//! Analog-style saturation for the Subtle and Warm character modes.

use crate::params::Character;
use craft_dsp::dsp::DcBlocker;

/// Rational tanh approximation, accurate to within a few percent for |x| < 3.
#[inline]
fn soft_clip(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

#[derive(Default)]
pub struct CharacterStage {
    dc: [DcBlocker; 2],
}

impl CharacterStage {
    pub fn reset(&mut self) {
        self.dc.iter_mut().for_each(DcBlocker::reset);
    }

    #[inline]
    pub fn process(&mut self, mode: Character, channel: usize, x: f32) -> f32 {
        let (drive, even) = match mode {
            Character::Clean => return x,
            Character::Subtle => (1.25, 0.03),
            Character::Warm => (2.2, 0.08),
        };
        // Odd harmonics from symmetric soft clipping, plus a little asymmetry for even harmonics
        let y = soft_clip(x * drive) / drive + even * x * x;
        self.dc[channel.min(1)].process(y)
    }
}
