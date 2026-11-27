//! Noise: a looping noise recording (built in or the user's own) mixed into the signal, its
//! level and pitch shaped by the lanes, band-limited by a high-pass / low-pass pair.

use crate::sculpt::util::{db_to_gain, Svf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseSet {
    pub trim_db: f32,
    pub hp_hz: f32,
    pub lp_hz: f32,
    pub mono: bool,
    /// Mute the input: only the noise is heard.
    pub only: bool,
}

impl Default for NoiseSet {
    fn default() -> Self {
        Self { trim_db: 0.0, hp_hz: 120.0, lp_hz: 20000.0, mono: false, only: false }
    }
}

/// A loaded noise: a stereo loop at its own sample rate.
pub struct NoiseBuf {
    pub data: [Vec<f32>; 2],
    pub sr: f32,
    pub tag: u64,
}

/// Level lane value to gain: silence at the bottom, 0 dB at the top.
#[inline]
pub fn level(m: f32) -> f32 {
    let m = m.clamp(0.0, 1.0);
    m * m
}

#[derive(Debug, Clone, Copy, Default)]
pub struct NoiseBand {
    pos: f64,
    hp: [Svf; 2],
    lp: [Svf; 2],
    key: (f32, f32),
    /// The noise level (after the lane), for the display.
    pub shown_level: f32,
}

impl NoiseBand {
    pub fn reset(&mut self) {
        for f in self.hp.iter_mut().chain(self.lp.iter_mut()) {
            f.reset();
        }
    }

    #[inline]
    pub fn process(&mut self, buf: Option<&NoiseBuf>, x: [f32; 2], m_level: f32, m_pitch: f32, s: &NoiseSet, sr: f32) -> [f32; 2] {
        let input = if s.only { [0.0; 2] } else { x };
        let Some(b) = buf else { return input };
        let n = b.data[0].len();
        if n < 4 {
            return input;
        }
        if self.key != (s.hp_hz, s.lp_hz) {
            self.key = (s.hp_hz, s.lp_hz);
            for c in 0..2 {
                self.hp[c].set(s.hp_hz.max(10.0), 0.707, sr);
                self.lp[c].set(s.lp_hz.min(sr * 0.45), 0.707, sr);
            }
        }
        let step = 2f64.powf(super::semitones(m_pitch) as f64 / 12.0) * b.sr as f64 / sr as f64;
        self.pos = (self.pos + step).rem_euclid(n as f64);
        let i = self.pos as usize;
        let j = (i + 1) % n;
        let f = (self.pos - i as f64) as f32;
        let g = level(m_level) * db_to_gain(s.trim_db);
        self.shown_level = g;
        let mut y = input;
        for c in 0..2 {
            let src = if s.mono { 0 } else { c };
            let d = &b.data[src.min(1)];
            let mut v = d[i] + (d[j] - d[i]) * f;
            if s.hp_hz > 21.0 {
                v = self.hp[c].highpass(v);
            }
            if s.lp_hz < 19900.0 {
                v = self.lp[c].lowpass(v);
            }
            y[c] += v * g;
        }
        y
    }
}
