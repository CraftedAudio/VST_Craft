//! Echo: a tempo-synced (or free) stereo delay. The wave shapes what goes into the delay (Send)
//! and how much comes back around (Feedback); dry and wet levels are set apart, so the echoes
//! can rise without the dry signal dropping.

use crate::sculpt::util::{coef, OnePole, Ring};
use craft_dsp::tempo::{note_ms, NOTES};

pub const MAX_SECONDS: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EchoSet {
    pub sync: bool,
    /// Index into craft_dsp's note values.
    pub note: u8,
    pub time_ms: f32,
    pub ping_pong: bool,
    pub low_cut: f32,
    pub high_cut: f32,
    pub dry: f32,
    pub wet: f32,
}

impl Default for EchoSet {
    fn default() -> Self {
        let eighth_dotted = NOTES.iter().position(|n| n.0 == "1/8D").unwrap_or(11) as u8;
        Self { sync: true, note: eighth_dotted, time_ms: 375.0, ping_pong: true, low_cut: 120.0, high_cut: 8000.0, dry: 1.0, wet: 0.5 }
    }
}

pub struct EchoBuffers {
    pub rings: [Ring; 3],
    pub sr: f32,
}

impl EchoBuffers {
    pub fn new(sr: f32) -> Self {
        let n = (MAX_SECONDS * sr) as usize + 16;
        Self { rings: [Ring::new(n), Ring::new(n), Ring::new(n)], sr }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct EchoBand {
    delay: f32,
    lc: [OnePole; 2],
    hc: [OnePole; 2],
    key: (f32, f32),
}

impl EchoBand {
    pub fn reset(&mut self) {
        self.delay = 0.0;
        for f in self.lc.iter_mut().chain(self.hc.iter_mut()) {
            f.z = 0.0;
        }
    }

    /// The delay time in ms for the settings.
    pub fn time_ms(s: &EchoSet, bpm: f32) -> f32 {
        if s.sync {
            note_ms(s.note as i32, bpm)
        } else {
            s.time_ms
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, ring: &mut Ring, x: [f32; 2], send: f32, feedback: f32, s: &EchoSet, bpm: f32, sr: f32) -> [f32; 2] {
        if self.key != (s.low_cut, s.high_cut) {
            self.key = (s.low_cut, s.high_cut);
            for c in 0..2 {
                self.lc[c].set(s.low_cut, sr);
                self.hc[c].set(s.high_cut, sr);
            }
        }
        let target = (Self::time_ms(s, bpm) * 0.001 * sr).clamp(1.0, ring.capacity() as f32 - 8.0);
        if self.delay < 1.0 {
            self.delay = target;
        }
        // A tape-like glide when the time changes
        self.delay += (target - self.delay) * coef(0.08, sr);
        let y = [ring.read(0, self.delay), ring.read(1, self.delay)];
        let fb = (feedback.clamp(0.0, 1.0) * 0.97).min(0.97);
        let mut back = [0.0; 2];
        for c in 0..2 {
            let v = self.hc[c].lp(y[c]);
            back[c] = v - self.lc[c].lp(v);
        }
        let input = if s.ping_pong {
            let mono = 0.5 * (x[0] + x[1]) * send;
            [mono + fb * back[1], fb * back[0]]
        } else {
            [x[0] * send + fb * back[0], x[1] * send + fb * back[1]]
        };
        ring.push([input[0].clamp(-4.0, 4.0), input[1].clamp(-4.0, 4.0)]);
        [x[0] * s.dry + y[0] * s.wet, x[1] * s.dry + y[1] * s.wet]
    }
}
