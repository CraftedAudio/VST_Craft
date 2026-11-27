//! Reverb: convolution with an impulse response (built in or the user's own), with the send
//! into it and the volume out of it shaped by the lanes. Decay, Size and Gated reshape the
//! response off the audio thread; the new one crossfades in with the tail kept.

use crate::sculpt::util::Ring;
use craft_dsp::convolution::{Convolver, ConvolverIr, Layout};

/// The longest impulse response (seconds).
pub const MAX_SECONDS: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbSet {
    pub predelay_ms: f32,
    /// 0.05..1 of the response's length.
    pub decay: f32,
    pub gated: bool,
    /// 0..2 (1 = as recorded).
    pub width: f32,
    /// 0.5..2: the response resampled.
    pub size: f32,
    /// Clear the tail at hard points at zero in the Volume wave.
    pub clear: bool,
    pub dry: f32,
    pub wet: f32,
}

impl Default for ReverbSet {
    fn default() -> Self {
        Self { predelay_ms: 0.0, decay: 1.0, gated: false, width: 1.0, size: 1.0, clear: false, dry: 1.0, wet: 0.35 }
    }
}

/// The tag a response made for these settings carries (rebuilt when it changes).
pub fn ir_tag(source: u64, s: &ReverbSet, sr: f32) -> u64 {
    let q = |v: f32, steps: f32| (v * steps).round() as u64;
    let mut h = source ^ 0x9e37_79b9_7f4a_7c15;
    for v in [q(s.decay, 100.0), q(s.size, 100.0), s.gated as u64, sr as u64] {
        h ^= v;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn layout(sr: f32) -> Layout {
    Layout::new((MAX_SECONDS * sr) as usize)
}

/// The convolvers of one band (allocated off the audio thread, on first use).
pub struct ReverbUnit {
    pub conv: [Convolver; 2],
    pub sr: f32,
}

impl ReverbUnit {
    pub fn new(sr: f32) -> Self {
        let l = layout(sr);
        Self { conv: [Convolver::new(l.clone()), Convolver::new(l)], sr }
    }
}

/// A prepared stereo response. The audio thread takes the two responses out and leaves the
/// (empty) rest in its slot, so nothing is freed on the audio thread.
pub struct ReverbIr {
    pub ir: [Option<Box<ConvolverIr>>; 2],
    pub tag: u64,
}

pub struct ReverbBand {
    pre: Ring,
    /// The tag of the response in the convolvers (0 = none).
    pub tag: u64,
}

impl ReverbBand {
    pub fn new(sr: f32) -> Self {
        Self { pre: Ring::new((0.6 * sr) as usize), tag: 0 }
    }

    pub fn reset(&mut self) {
        self.pre.reset();
    }

    #[inline]
    pub fn process(&mut self, unit: Option<&mut ReverbUnit>, x: [f32; 2], send: f32, volume: f32, s: &ReverbSet, sr: f32) -> [f32; 2] {
        let dry = [x[0] * s.dry, x[1] * s.dry];
        let Some(u) = unit else { return dry };
        if self.tag == 0 {
            return dry;
        }
        self.pre.push([x[0] * send, x[1] * send]);
        let d = (s.predelay_ms * 0.001 * sr).clamp(0.0, self.pre.capacity() as f32 - 4.0) as usize;
        let wet = [u.conv[0].process(self.pre.tap(0, d)), u.conv[1].process(self.pre.tap(1, d))];
        let mid = 0.5 * (wet[0] + wet[1]);
        let side = 0.5 * (wet[0] - wet[1]) * s.width;
        let g = volume * s.wet;
        [dry[0] + (mid + side) * g, dry[1] + (mid - side) * g]
    }
}
