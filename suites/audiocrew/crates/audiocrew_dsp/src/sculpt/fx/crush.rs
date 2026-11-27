//! Crush: bit depth and sample rate reduction.
//!
//! Bits sweeps from 16 bits at the top of the graph to 1 at the bottom; at the very top the
//! bit stage is bypassed. Resample sweeps from 44.1 kHz down to 8.82 Hz; at the very top the
//! signal passes at full resolution, whatever the project's rate.

use crate::sculpt::util::{OnePole, Rng, Svf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrushSet {
    /// -1..1 offset before quantizing.
    pub push: f32,
    /// 0..1
    pub dither: f32,
    /// 0..1 random variation of the rate.
    pub jitter: f32,
    pub prefilter: bool,
    /// 0..1: 1 = no treble damping.
    pub treble: f32,
}

impl Default for CrushSet {
    fn default() -> Self {
        Self { push: 0.0, dither: 0.0, jitter: 0.0, prefilter: true, treble: 1.0 }
    }
}

#[inline]
pub fn bits(m: f32) -> f32 {
    1.0 + 15.0 * m.clamp(0.0, 1.0)
}

#[inline]
pub fn rate(m: f32) -> f32 {
    8.82 * 5000f32.powf(m.clamp(0.0, 1.0))
}

pub struct CrushBand {
    hold: [f32; 2],
    phase: f32,
    rng: Rng,
    pre: [[Svf; 2]; 2],
    pre_hz: f32,
    treble: [OnePole; 2],
    treble_hz: f32,
}

impl CrushBand {
    pub fn new(seed: u32) -> Self {
        Self { hold: [0.0; 2], phase: 1.0, rng: Rng::new(seed), pre: [[Svf::default(); 2]; 2], pre_hz: 0.0, treble: [OnePole::default(); 2], treble_hz: 0.0 }
    }

    pub fn reset(&mut self) {
        self.hold = [0.0; 2];
        self.phase = 1.0;
        for f in self.pre.iter_mut().flatten() {
            f.reset();
        }
        for t in &mut self.treble {
            t.z = 0.0;
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], m_bits: f32, m_rate: f32, s: &CrushSet, sr: f32) -> [f32; 2] {
        let mut y = x;
        // Sample rate
        let full_rate = m_rate >= 0.999;
        if !full_rate {
            let r = rate(m_rate).min(sr);
            if s.prefilter {
                let hz = (0.45 * r).clamp(20.0, sr * 0.45);
                if (hz - self.pre_hz).abs() > 0.5 {
                    self.pre_hz = hz;
                    for c in 0..2 {
                        self.pre[c][0].set(hz, 0.54, sr);
                        self.pre[c][1].set(hz, 1.31, sr);
                    }
                }
                for c in 0..2 {
                    let [a, b] = &mut self.pre[c];
                    y[c] = b.lowpass(a.lowpass(y[c]));
                }
            }
            let jit = 1.0 + s.jitter * 0.5 * self.rng.bipolar();
            self.phase += r * jit / sr;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
                self.hold = y;
            }
            y = self.hold;
        } else {
            self.phase = 1.0;
        }
        // Bit depth
        if m_bits < 0.999 {
            let levels = 2f32.powf(bits(m_bits) - 1.0);
            let dc = s.push * 0.5 / levels.max(1.0) * 4.0;
            for c in 0..2 {
                let d = if s.dither > 0.0 { s.dither * (self.rng.unit() - self.rng.unit()) } else { 0.0 };
                let v = ((y[c] + dc) * levels + d).round() / levels - dc;
                y[c] = v.clamp(-1.5, 1.5);
            }
        }
        // Treble damping grows as the resolution drops
        if s.treble < 1.0 {
            let lofi = (1.0 - m_bits).max(1.0 - m_rate).clamp(0.0, 1.0);
            let amount = lofi * (1.0 - s.treble);
            let hz = (20000.0 * (0.03f32).powf(amount)).min(sr * 0.45);
            if (hz - self.treble_hz).abs() > 1.0 {
                self.treble_hz = hz;
                for t in &mut self.treble {
                    t.set(hz, sr);
                }
            }
            for c in 0..2 {
                y[c] = self.treble[c].lp(y[c]);
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_of_both_lanes_passes_untouched() {
        let mut c = CrushBand::new(1);
        let s = CrushSet::default();
        let y = c.process([0.3, -0.2], 1.0, 1.0, &s, 96000.0);
        assert_eq!(y, [0.3, -0.2]);
    }

    #[test]
    fn one_bit_is_coarse() {
        let mut c = CrushBand::new(1);
        let s = CrushSet::default();
        let y = c.process([0.3, -0.7], 0.0, 1.0, &s, 48000.0);
        assert!(y[0] == 0.0 || y[0].abs() == 1.0);
        assert!(y[1] == 0.0 || y[1].abs() == 1.0);
    }
}
