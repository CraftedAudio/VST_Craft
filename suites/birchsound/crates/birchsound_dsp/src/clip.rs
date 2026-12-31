//! A soft clipper that catches peaks at the output without adding delay.
//!
//! Only what the clipper changes goes through the 2x oversampling, whose filters shift the phase a
//! little; it is added to the untouched signal. So nothing at all happens below the onset.

use craft_dsp::halfband_iir::Oversampler2x;

/// Nothing leaves louder than this (-0.3 dB).
pub const CEILING: f32 = 0.966;
/// Bending starts here (-3 dB).
const ONSET: f32 = 0.708;

/// The curve: straight up to the onset, then bending toward the ceiling.
#[inline]
pub fn bend(x: f32) -> f32 {
    let a = x.abs();
    if a <= ONSET {
        return x;
    }
    let room = CEILING - ONSET;
    (ONSET + room * ((a - ONSET) / room).tanh()).copysign(x)
}

#[derive(Default, Clone)]
pub struct Clipper {
    os: Oversampler2x,
}

impl Clipper {
    pub fn reset(&mut self) {
        self.os.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let change = self.os.up(x).map(|v| bend(v) - v);
        (x + self.os.down(change)).clamp(-CEILING, CEILING)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_sound_passes_untouched_and_loud_sound_stays_below_the_ceiling() {
        let mut c = Clipper::default();
        for i in 0..4000 {
            let s = (i as f32 * 0.21).sin();
            assert_eq!(c.process(0.6 * s), 0.6 * s);
        }
        let mut most = 0.0f32;
        for i in 0..4000 {
            most = most.max(c.process(3.0 * (i as f32 * 0.21).sin()).abs());
        }
        assert!((0.9..=CEILING).contains(&most), "{most}");
    }
}
