//! Time: the input goes into a buffer, and playback scrubs through it as the wave moves.
//!
//! The wave sets how far back playback reads: the top of the graph is now, the bottom the
//! Time Range back. The diagonal from top left to bottom right is the start of the current
//! cycle (with a Linked range): a wave running parallel to it holds playback still; steeper
//! plays in reverse. With Smooth steps, a jump crossfades from the old read point to the new.

use super::Ctx;
use crate::sculpt::util::Ring;

pub const RANGES: [&str; 8] = ["Linked", "1 Bar", "2 Bars", "4 Bars", "8 Bars", "2.5 ms", "10 ms", "20 ms"];

/// The longest stretch of audio kept (seconds).
pub const MAX_SECONDS: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeSet {
    /// Index into [`RANGES`].
    pub range: u8,
    /// Crossfade jumps.
    pub smooth_steps: bool,
}

impl Default for TimeSet {
    fn default() -> Self {
        Self { range: 0, smooth_steps: true }
    }
}

/// The buffers of all three bands, allocated off the audio thread when the module is first
/// used.
pub struct TimeBuffers {
    pub rings: [Ring; 3],
    pub sr: f32,
}

impl TimeBuffers {
    pub fn new(sr: f32) -> Self {
        let n = (MAX_SECONDS * sr) as usize + 16;
        Self { rings: [Ring::new(n), Ring::new(n), Ring::new(n)], sr }
    }
}

const FADE_S: f32 = 0.004;
const JUMP: f32 = 24.0;

#[derive(Debug, Clone, Copy, Default)]
pub struct TimeBand {
    offset: f32,
    old: f32,
    fade: f32,
    started: bool,
    /// The read offset and range (samples), for the display.
    pub shown_offset: f32,
    pub shown_range: f32,
}

impl TimeBand {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The range (samples) for the settings.
    pub fn range(s: &TimeSet, ctx: &Ctx) -> f32 {
        let bar = ctx.beats_per_bar * 60.0 / ctx.bpm.max(1.0) * ctx.sr;
        match s.range {
            0 => ctx.period,
            1 => bar,
            2 => 2.0 * bar,
            3 => 4.0 * bar,
            4 => 8.0 * bar,
            5 => 0.0025 * ctx.sr,
            6 => 0.010 * ctx.sr,
            _ => 0.020 * ctx.sr,
        }
    }

    #[inline]
    pub fn process(&mut self, ring: &mut Ring, x: [f32; 2], m: f32, s: &TimeSet, ctx: &Ctx) -> [f32; 2] {
        ring.push(x);
        let cap = ring.capacity() as f32 - 8.0;
        let range = Self::range(s, ctx).min(cap);
        let target = ((1.0 - m.clamp(0.0, 1.0)) * range).clamp(0.0, cap);
        if !self.started {
            self.started = true;
            self.offset = target;
        }
        // Playback normally moves one sample per sample: anything else is a jump
        if (target - self.offset).abs() > JUMP && s.smooth_steps {
            self.old = self.offset;
            self.fade = 1.0;
        }
        self.offset = target;
        self.shown_offset = target;
        self.shown_range = range;
        let read = |ring: &Ring, c: usize, d: f32| if d < 1.0 { ring.read_linear(c, d) } else { ring.read(c, d) };
        let mut y = [read(ring, 0, self.offset), read(ring, 1, self.offset)];
        if self.fade > 0.0 {
            let w = self.fade;
            for c in 0..2 {
                y[c] = y[c] * (1.0 - w) + read(ring, c, self.old) * w;
            }
            self.fade = (self.fade - 1.0 / (FADE_S * ctx.sr)).max(0.0);
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_of_the_graph_is_live() {
        let ctx = Ctx { sr: 48000.0, bpm: 120.0, beats_per_bar: 4.0, period: 96000.0 };
        let mut ring = Ring::new(4096);
        let mut t = TimeBand::default();
        for i in 0..100 {
            let x = i as f32;
            let y = t.process(&mut ring, [x, x], 1.0, &TimeSet::default(), &ctx);
            assert_eq!(y[0], x);
        }
    }

    #[test]
    fn bottom_reads_a_range_back() {
        let ctx = Ctx { sr: 48000.0, bpm: 120.0, beats_per_bar: 4.0, period: 100.0 };
        let mut ring = Ring::new(4096);
        let mut t = TimeBand::default();
        let mut last = 0.0;
        for i in 0..300 {
            let x = i as f32;
            last = t.process(&mut ring, [x, x], 0.0, &TimeSet { range: 0, smooth_steps: false }, &ctx)[0];
        }
        assert!((last - 199.0).abs() < 1e-3, "{last}");
    }
}
