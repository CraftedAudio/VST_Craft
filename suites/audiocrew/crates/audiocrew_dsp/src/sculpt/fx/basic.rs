//! Volume, Pan and Width.

use crate::sculpt::util::{coef, db_to_gain, Ring};

// ----- Volume -----

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolumeSet {
    pub trim_db: f32,
}

impl Default for VolumeSet {
    fn default() -> Self {
        Self { trim_db: 0.0 }
    }
}

/// The graph is linear in amplitude: the top is 0 dB, the middle -6 dB, the bottom silence.
#[inline]
pub fn volume(x: [f32; 2], m: f32, s: &VolumeSet) -> [f32; 2] {
    let g = m * db_to_gain(s.trim_db);
    [x[0] * g, x[1] * g]
}

// ----- Pan -----

/// Pan laws.
pub const PAN_LAWS: [&str; 5] = ["Balance 3 dB", "Balance 4.5 dB", "Balance 6 dB", "Balance 0 dB", "Combined"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanSet {
    pub law: u8,
    /// 0 = all level panning, 1 = all Haas.
    pub haas: f32,
    pub range_ms: f32,
}

impl Default for PanSet {
    fn default() -> Self {
        Self { law: 0, haas: 0.0, range_ms: 2.0 }
    }
}

pub struct PanBand {
    ring: Ring,
    delay: [f32; 2],
}

impl PanBand {
    pub fn new(sr: f32) -> Self {
        Self { ring: Ring::new((0.045 * sr) as usize + 8), delay: [0.0; 2] }
    }

    pub fn reset(&mut self) {
        self.ring.reset();
        self.delay = [0.0; 2];
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], m: f32, s: &PanSet, sr: f32) -> [f32; 2] {
        let p = (2.0 * m - 1.0).clamp(-1.0, 1.0);
        let level = p * (1.0 - s.haas);
        let (l, r) = (x[0], x[1]);
        let (mut yl, mut yr) = if s.law == 4 {
            if level >= 0.0 {
                (l * (1.0 - level), r + l * level)
            } else {
                (l - r * level, r * (1.0 + level))
            }
        } else {
            let boost_db = [3.0, 4.5, 6.0, 0.0][s.law.min(3) as usize];
            let a = level.abs();
            let boost = db_to_gain(boost_db * a);
            if level >= 0.0 {
                (l * (1.0 - a), r * boost)
            } else {
                (l * boost, r * (1.0 - a))
            }
        };
        // Haas: delay the far channel
        let haas = p * s.haas;
        let max_d = (s.range_ms.clamp(0.0, 40.0) * 0.001 * sr).min(self.ring.capacity() as f32 - 6.0);
        let target = [haas.max(0.0) * max_d, (-haas).max(0.0) * max_d];
        let c = coef(0.005, sr);
        self.ring.push([yl, yr]);
        for ch in 0..2 {
            self.delay[ch] += (target[ch] - self.delay[ch]) * c;
        }
        if self.delay[0] > 0.01 || self.delay[1] > 0.01 {
            yl = if self.delay[0] > 0.01 { self.ring.read_linear(0, self.delay[0]) } else { yl };
            yr = if self.delay[1] > 0.01 { self.ring.read_linear(1, self.delay[1]) } else { yr };
        }
        [yl, yr]
    }
}

// ----- Width -----

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidthSet {
    pub gain_db: f32,
}

impl Default for WidthSet {
    fn default() -> Self {
        Self { gain_db: 0.0 }
    }
}

/// 0 = mono, 0.5 = as it was, 1 = twice the side signal. Only the side changes.
#[inline]
pub fn width(x: [f32; 2], m: f32, s: &WidthSet) -> [f32; 2] {
    let w = 2.0 * m.clamp(0.0, 1.0);
    let mid = 0.5 * (x[0] + x[1]);
    let side = 0.5 * (x[0] - x[1]) * w;
    let g = db_to_gain(s.gain_db);
    [(mid + side) * g, (mid - side) * g]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_graph_is_linear() {
        let y = volume([1.0, 1.0], 0.5, &VolumeSet::default());
        assert!((y[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn width_keeps_the_mid() {
        let y = width([1.0, 0.2], 0.0, &WidthSet::default());
        assert!((y[0] - 0.6).abs() < 1e-6 && (y[1] - 0.6).abs() < 1e-6);
        let y = width([1.0, 0.2], 0.5, &WidthSet::default());
        assert!((y[0] - 1.0).abs() < 1e-6 && (y[1] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn hard_pan_right() {
        let mut p = PanBand::new(48000.0);
        let y = p.process([1.0, 1.0], 1.0, &PanSet::default(), 48000.0);
        assert!(y[0].abs() < 1e-6);
        assert!((y[1] - db_to_gain(3.0)).abs() < 1e-4);
        let c = p.process([1.0, 1.0], 1.0, &PanSet { law: 4, ..PanSet::default() }, 48000.0);
        assert!(c[0].abs() < 1e-6 && (c[1] - 2.0).abs() < 1e-6);
    }
}
