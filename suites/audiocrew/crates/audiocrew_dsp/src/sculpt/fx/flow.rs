//! Flow: flanger and phaser. Center sets the first comb peak (+) or notch (-) of the flanger,
//! or the frequency the phaser's allpass stages sit at; Feedback deepens both.

use crate::sculpt::util::{tan_pi, Ring};

pub const TYPES: [&str; 3] = ["Off", "Flanger", "Phaser"];
pub const STAGES: [u8; 4] = [4, 8, 12, 16];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlowSet {
    /// 0 = Off, 1 = Flanger, 2 = Phaser.
    pub kind: u8,
    /// Negative polarity (- mode).
    pub negative: bool,
    /// Index into [`STAGES`].
    pub stages: u8,
    /// Semitones: left up, right down.
    pub stereo: f32,
}

impl Default for FlowSet {
    fn default() -> Self {
        Self { kind: 1, negative: false, stages: 1, stereo: 0.0 }
    }
}

/// Center lane value to Hz: 40 Hz .. about 17.8 kHz.
#[inline]
pub fn center(m: f32) -> f32 {
    40.0 * 2f32.powf(8.8 * m.clamp(0.0, 1.0))
}

pub struct FlowBand {
    ring: Ring,
    fb: [f32; 2],
    ap: [[f32; 16]; 2],
    delay: [f32; 2],
}

impl FlowBand {
    pub fn new(sr: f32) -> Self {
        Self { ring: Ring::new((0.03 * sr) as usize + 8), fb: [0.0; 2], ap: [[0.0; 16]; 2], delay: [0.0; 2] }
    }

    pub fn reset(&mut self) {
        self.ring.reset();
        self.fb = [0.0; 2];
        self.ap = [[0.0; 16]; 2];
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], m_center: f32, m_fb: f32, s: &FlowSet, sr: f32) -> [f32; 2] {
        if s.kind == 0 {
            return x;
        }
        let sign = if s.negative { -1.0 } else { 1.0 };
        let fb = m_fb.clamp(0.0, 1.0) * 0.95 * sign;
        let base = center(m_center);
        let mut out = [0.0; 2];
        if s.kind == 1 {
            let max_d = self.ring.capacity() as f32 - 6.0;
            let mut write = [0.0; 2];
            for c in 0..2 {
                let st = if c == 0 { s.stereo } else { -s.stereo };
                let hz = base * 2f32.powf(st / 12.0);
                let target = (sr / hz).clamp(1.0, max_d);
                // A short glide keeps fast jumps from clicking
                self.delay[c] += (target - self.delay[c]) * 0.02;
                if self.delay[c] < 1.0 {
                    self.delay[c] = target;
                }
                let y = self.ring.read(c, self.delay[c]);
                write[c] = x[c] + fb * y;
                let comp = 1.0 - 0.5 * fb.abs();
                out[c] = 0.5 * (x[c] + sign * y) * comp;
            }
            self.ring.push([write[0].clamp(-4.0, 4.0), write[1].clamp(-4.0, 4.0)]);
        } else {
            let n = STAGES[s.stages.min(3) as usize] as usize;
            for c in 0..2 {
                let st = if c == 0 { s.stereo } else { -s.stereo };
                let hz = (base * 2f32.powf(st / 12.0)).min(sr * 0.45);
                let t = tan_pi(hz / sr);
                let a = (t - 1.0) / (t + 1.0);
                let mut v = x[c] + fb * self.fb[c];
                for k in 0..n {
                    // First-order allpass: y = a*v + s; s = v - a*y
                    let y = a * v + self.ap[c][k];
                    self.ap[c][k] = v - a * y;
                    v = y;
                }
                self.fb[c] = v.clamp(-4.0, 4.0);
                let comp = 1.0 - 0.5 * fb.abs();
                out[c] = 0.5 * (x[c] + sign * v) * comp;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_finite_with_full_feedback() {
        let sr = 48000.0;
        for kind in 1..3 {
            let mut f = FlowBand::new(sr);
            let s = FlowSet { kind, ..FlowSet::default() };
            for i in 0..48000 {
                let x = (i as f32 * 0.01).sin() * 0.5;
                let y = f.process([x, x], i as f32 / 48000.0, 1.0, &s, sr);
                assert!(y[0].is_finite() && y[0].abs() < 4.0);
            }
        }
    }
}
