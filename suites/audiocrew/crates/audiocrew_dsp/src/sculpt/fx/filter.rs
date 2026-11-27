//! Filter: low-pass, high-pass, band-pass, notch and peak, 6/12/24 dB, in two flavors:
//! Clean (transparent) and Warm (saturation in the resonance loop, optional self-oscillation).
//! Cutoff is retuned every sample, so it survives audio-rate modulation.

use crate::sculpt::util::{tan_pi, tanh};

pub const SHAPES: [&str; 5] = ["Low-pass", "High-pass", "Band-pass", "Notch", "Peak"];
pub const SLOPE_NAMES: [&str; 3] = ["6 dB", "12 dB", "24 dB"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterSet {
    pub shape: u8,
    pub warm: bool,
    /// 0 = 6 dB, 1 = 12 dB, 2 = 24 dB.
    pub slope: u8,
    /// Semitones: left up, right down.
    pub stereo: f32,
    /// Warm: saturation in the resonance loop, 0..1.
    pub dist: f32,
    /// Warm: keep the resonance below self-oscillation.
    pub safe: bool,
    /// Warm: hard clipping in the loop.
    pub hard: bool,
}

impl Default for FilterSet {
    fn default() -> Self {
        Self { shape: 0, warm: false, slope: 1, stereo: 0.0, dist: 0.3, safe: true, hard: false }
    }
}

/// Lane value to cutoff: 20.6 Hz .. 21.1 kHz.
#[inline]
pub fn cutoff(m: f32) -> f32 {
    20.6 * 2f32.powf(10.0 * m.clamp(0.0, 1.0))
}

/// Resonance lane value to Q.
#[inline]
pub fn q_of(m: f32) -> f32 {
    0.5 * 50f32.powf(m.clamp(0.0, 1.0))
}

/// Above this resonance value, Warm filters may self-oscillate (with Safe off).
pub const OSC_ZONE: f32 = 0.85;

/// One two-pole stage.
#[derive(Debug, Clone, Copy, Default)]
struct Stage {
    ic1: f32,
    ic2: f32,
}

impl Stage {
    /// Returns (lp, bp, hp). `sat` applies to the band-pass state when Some(drive, hard).
    #[inline]
    fn run(&mut self, x: f32, g: f32, k: f32, sat: Option<(f32, bool)>) -> (f32, f32, f32) {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        if let Some((drive, hard)) = sat {
            let s = self.ic1 * drive;
            self.ic1 = if hard { s.clamp(-1.0, 1.0) } else { tanh(s) } / drive;
        }
        if !self.ic1.is_finite() || !self.ic2.is_finite() {
            self.ic1 = 0.0;
            self.ic2 = 0.0;
        }
        (v2, v1, x - k * v1 - v2)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FilterBand {
    st: [[Stage; 2]; 2],
    one: [f32; 2],
}

impl FilterBand {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], m_cut: f32, m_res: f32, s: &FilterSet, sr: f32) -> [f32; 2] {
        let base = cutoff(m_cut);
        let mut out = [0.0; 2];
        let res = m_res.clamp(0.0, 1.0);
        for c in 0..2 {
            let st = if c == 0 { s.stereo } else { -s.stereo };
            let hz = (base * 2f32.powf(st / 12.0)).clamp(10.0, sr * 0.49);
            let g = tan_pi(hz / sr);
            out[c] = self.run(c, x[c], g, res, s);
        }
        out
    }

    #[inline]
    fn run(&mut self, c: usize, x: f32, g: f32, res: f32, s: &FilterSet) -> f32 {
        let shape = s.shape.min(4);
        // 6 dB low/high-pass: one pole (TPT), no resonance
        if s.slope == 0 && shape <= 1 {
            let v = (x - self.one[c]) * g / (1.0 + g);
            let lp = v + self.one[c];
            self.one[c] = lp + v;
            return if shape == 0 { lp } else { x - lp };
        }
        let q = q_of(res);
        let warm = s.warm && shape != 3;
        let mut k = 1.0 / q;
        if warm {
            // The top of the range reaches (and past Safe, crosses) self-oscillation
            let min_k = if s.safe { 0.06 } else { -0.02 };
            k = (1.0 / q).max(min_k);
            if !s.safe && res > OSC_ZONE {
                k = 0.06 - (res - OSC_ZONE) / (1.0 - OSC_ZONE) * 0.08;
            }
        }
        let sat = if warm { Some((1.0 + 6.0 * s.dist, s.hard)) } else { None };
        let pre = if warm { 1.0 + 0.5 * s.dist } else { 1.0 };
        let xin = x * pre;
        let y = match shape {
            0 | 1 => {
                if s.slope == 2 {
                    // Two stages: Butterworth-ish first, resonance on the second
                    let (lp1, _, hp1) = self.st[c][0].run(xin, g, 1.848, sat);
                    let (lp2, _, hp2) = self.st[c][1].run(if shape == 0 { lp1 } else { hp1 }, g, k, sat);
                    if shape == 0 {
                        lp2
                    } else {
                        hp2
                    }
                } else {
                    let (lp, _, hp) = self.st[c][0].run(xin, g, k, sat);
                    if shape == 0 {
                        lp
                    } else {
                        hp
                    }
                }
            }
            2 => {
                let (_, bp, _) = self.st[c][0].run(xin, g, k, sat);
                let mut y = bp * k.max(0.02);
                if s.slope == 2 {
                    let (_, bp2, _) = self.st[c][1].run(y, g, k, sat);
                    y = bp2 * k.max(0.02);
                }
                y
            }
            3 => {
                // Resonance widens the cut
                let kn = 0.4 + 6.0 * res;
                let (lp, _, hp) = self.st[c][0].run(xin, g, kn, None);
                let mut y = lp + hp;
                if s.slope == 2 {
                    let (lp2, _, hp2) = self.st[c][1].run(y, g, kn, None);
                    y = lp2 + hp2;
                }
                y
            }
            _ => {
                // Peak: boost around the cutoff, more with resonance
                let gain = 2.0 + 3.0 * res;
                let kp = 1.0 / (0.7 + 6.0 * res);
                let (_, bp, _) = self.st[c][0].run(xin, g, kp, sat);
                let mut y = xin + (gain - 1.0) * kp * bp;
                if s.slope == 2 {
                    let (_, bp2, _) = self.st[c][1].run(y, g, kp, sat);
                    y += (gain - 1.0) * 0.5 * kp * bp2;
                }
                y
            }
        };
        let y = y / pre;
        if warm && !s.safe {
            // Self-oscillation stays within bounds
            tanh(y * 0.8) / 0.8
        } else {
            y
        }
    }
}

/// The magnitude response (dB) of a setting at `hz`, for the display (Clean approximation).
pub fn response_db(s: &FilterSet, m_cut: f32, m_res: f32, hz: f32, sr: f32) -> f32 {
    use std::f32::consts::PI;
    let fc = cutoff(m_cut).min(sr * 0.49);
    let w = (2.0 * PI * hz / sr).min(PI * 0.999);
    let wc = 2.0 * (PI * fc / sr).tan();
    // Analog prototype at the bilinear-warped frequency
    let s_ = 2.0 * (w / 2.0).tan() / wc;
    let q = q_of(m_res);
    let mag2 = |num: (f32, f32), den: (f32, f32)| (num.0 * num.0 + num.1 * num.1) / (den.0 * den.0 + den.1 * den.1).max(1e-20);
    // H(jW) for second-order sections with W = s_
    let wv = s_;
    let k = 1.0 / q;
    let den = (1.0 - wv * wv, k * wv);
    let shape = s.shape.min(4);
    let h2 = match (shape, s.slope) {
        (0, 0) => 1.0 / (1.0 + wv * wv),
        (1, 0) => wv * wv / (1.0 + wv * wv),
        (0, _) => mag2((1.0, 0.0), den),
        (1, _) => mag2((-wv * wv, 0.0), den),
        (2, _) => mag2((0.0, k * wv), den),
        (3, _) => {
            let kn = 0.4 + 6.0 * m_res;
            mag2((1.0 - wv * wv, 0.0), (1.0 - wv * wv, kn * wv))
        }
        _ => {
            let gain = 2.0 + 3.0 * m_res;
            let kp = 1.0 / (0.7 + 6.0 * m_res);
            mag2((1.0 - wv * wv, kp * wv * gain), (1.0 - wv * wv, kp * wv))
        }
    };
    let h2 = if s.slope == 2 && shape <= 1 {
        let b = mag2(if shape == 0 { (1.0, 0.0) } else { (-wv * wv, 0.0) }, (1.0 - wv * wv, 1.848 * wv));
        h2 * b
    } else if s.slope == 2 {
        h2 * h2
    } else {
        h2
    };
    10.0 * h2.max(1e-12).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(shape: u8, slope: u8, warm: bool, freq: f32, m_cut: f32) -> f32 {
        let sr = 48000.0;
        let mut f = FilterBand::default();
        let s = FilterSet { shape, slope, warm, ..FilterSet::default() };
        let mut peak = 0.0f32;
        for i in 0..24000 {
            let x = 0.5 * (std::f32::consts::TAU * freq * i as f32 / sr).sin();
            let y = f.process([x, x], m_cut, 0.1, &s, sr);
            assert!(y[0].is_finite());
            if i > 12000 {
                peak = peak.max(y[0].abs());
            }
        }
        20.0 * (peak / 0.5).log10()
    }

    #[test]
    fn low_pass_cuts_highs() {
        let m = (1000.0f32 / 20.6).log2() / 10.0; // 1 kHz
        for slope in 0..3 {
            for warm in [false, true] {
                assert!(level(0, slope, warm, 100.0, m).abs() < 2.0);
                let att = level(0, slope, warm, 8000.0, m);
                assert!(att < -12.0, "slope {slope} warm {warm}: {att}");
            }
        }
        assert!(level(1, 1, false, 100.0, m) < -20.0);
    }

    #[test]
    fn self_oscillation_stays_bounded() {
        let sr = 48000.0;
        let mut f = FilterBand::default();
        let s = FilterSet { warm: true, safe: false, ..FilterSet::default() };
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let y = f.process([x, x], 0.6, 1.0, &s, sr);
            peak = peak.max(y[0].abs());
        }
        assert!(peak.is_finite() && peak < 2.0, "{peak}");
    }
}
