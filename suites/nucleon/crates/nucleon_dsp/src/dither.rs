//! Final word-length reduction: dither, noise shaping, and the meters that go with it.
//!
//! - **Amount**: triangular dither of 2 LSB peak to peak (Strong) and gentler amounts that
//!   trade a lower noise floor for a trace of quantization distortion; Off truncates (rounds).
//! - **Harmonic Suppression** (with Amount Off): instead of random noise, a deterministic tone at
//!   half the sample rate, half an LSB high, moves the rounding pattern off the music, so the
//!   error no longer forms harmonics of it. It adds no noise floor.
//! - **Noise Shaping** (continuous, Off to Max): ninth-order error feedback that moves the noise
//!   toward the top of the spectrum, where the ear is least sensitive, by up to about 14 dB.
//! - **Limit Peaks**: keeps the shaped noise from piling up into spurious peaks.
//! - **Auto-Blanking**: after 0.7 s of digital silence the output is silent too.
//!
//! [`BitMeter`] shows which bits of the output are in use; [`DcMeter`] the DC offset of the
//! input; [`DcFilter`] removes it.

/// Error-feedback coefficients of the strongest shaping (the noise transfer is
/// `1 - sum c[k] z^-(k+1)`), psychoacoustically weighted for 44.1/48 kHz.
const SHAPING: [f32; 9] = [2.10659, -2.57059, 2.62283, -2.42862, 1.70389, -0.97863, 0.49655, -0.19263, 0.02504];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DitherAmount {
    Off,
    Low,
    #[default]
    Medium,
    Strong,
}

impl DitherAmount {
    /// TPDF amplitude in LSB (each of the two uniform sources spans +/- this).
    fn amplitude(self) -> f32 {
        match self {
            DitherAmount::Off => 0.0,
            DitherAmount::Low => 0.35,
            DitherAmount::Medium => 0.7,
            DitherAmount::Strong => 1.0,
        }
    }
}

pub const BIT_DEPTHS: [u32; 5] = [24, 20, 16, 12, 8];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DitherSettings {
    pub bits: u32,
    pub amount: DitherAmount,
    pub auto_blank: bool,
    pub harmonic_suppression: bool,
    pub limit_peaks: bool,
    /// 0 (off) .. 1 (max).
    pub shaping: f32,
}

impl Default for DitherSettings {
    fn default() -> Self {
        Self { bits: 16, amount: DitherAmount::Medium, auto_blank: true, harmonic_suppression: false, limit_peaks: true, shaping: 0.5 }
    }
}

/// One channel of dithered requantization.
#[derive(Debug, Clone)]
pub struct Ditherer {
    errors: [f32; 9],
    pos: usize,
    rng: u32,
    silent: u32,
    blank_after: u32,
    toggle: bool,
}

impl Ditherer {
    pub fn new(seed: u32, sample_rate: f32) -> Self {
        Self { errors: [0.0; 9], pos: 0, rng: seed.max(1), silent: 0, blank_after: (0.7 * sample_rate) as u32, toggle: false }
    }

    pub fn reset(&mut self) {
        self.errors = [0.0; 9];
        self.silent = 0;
    }

    #[inline]
    fn uniform(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    #[inline]
    pub fn process(&mut self, x: f32, s: &DitherSettings) -> f32 {
        let bits = s.bits.clamp(8, 24);
        let scale = (1u64 << (bits - 1)) as f64;
        self.silent = if x == 0.0 { self.silent.saturating_add(1) } else { 0 };
        if s.auto_blank && self.silent > self.blank_after {
            self.errors = [0.0; 9];
            return 0.0;
        }
        let shaping = s.shaping.clamp(0.0, 1.0);
        let mut fb = 0.0f32;
        if shaping > 0.0 {
            for (k, c) in SHAPING.iter().enumerate() {
                fb += c * shaping * self.errors[(self.pos + 9 - k) % 9];
            }
        }
        let v = x as f64 - fb as f64;
        let amp = s.amount.amplitude();
        let d = if amp > 0.0 {
            ((self.uniform() - 0.5) + (self.uniform() - 0.5)) * 2.0 * amp
        } else if s.harmonic_suppression {
            self.toggle = !self.toggle;
            if self.toggle { 0.25 } else { -0.25 }
        } else {
            0.0
        } as f64;
        let y = ((v * scale + d).round() / scale).clamp(-1.0, 1.0 - 1.0 / scale);
        let lsb = (1.0 / scale) as f32;
        // Keep the loop stable when clipping, and the shaped noise from building large peaks
        let limit = if s.limit_peaks { 2.0 } else { 4.0 };
        let e = ((y - v) as f32).clamp(-limit * lsb, limit * lsb);
        self.pos = (self.pos + 1) % 9;
        self.errors[self.pos] = e;
        y as f32
    }
}

/// Which of the 24 bits (in a 24-bit view of the output) have been used.
#[derive(Debug, Clone, Copy, Default)]
pub struct BitMeter {
    /// Bits used in the last block, per channel (bit 23 = MSB).
    pub now: [u32; 2],
    /// Bits used since the last reset.
    pub held: [u32; 2],
    last: [i32; 2],
}

impl BitMeter {
    #[inline]
    pub fn push(&mut self, ch: usize, x: f32) {
        let v = ((x.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32).unsigned_abs();
        // A bit counts as used when it changes
        let changed = v ^ self.last[ch] as u32;
        self.last[ch] = v as i32;
        self.now[ch] |= changed | v;
        self.held[ch] |= changed | v;
    }

    pub fn end_block(&mut self) -> [u32; 2] {
        let n = self.now;
        self.now = [0; 2];
        n
    }

    pub fn reset(&mut self) {
        self.held = [0; 2];
    }
}

/// Long-term mean of each channel, in dBFS (and sign).
#[derive(Debug, Clone, Copy, Default)]
pub struct DcMeter {
    mean: [f64; 2],
}

impl DcMeter {
    #[inline]
    pub fn push(&mut self, x: [f32; 2], coef: f64) {
        for c in 0..2 {
            self.mean[c] += (x[c] as f64 - self.mean[c]) * coef;
        }
    }

    pub fn offset(&self) -> [f32; 2] {
        [self.mean[0] as f32, self.mean[1] as f32]
    }

    pub fn reset(&mut self) {
        self.mean = [0.0; 2];
    }
}

/// A 1 Hz high-pass for removing DC offset.
#[derive(Debug, Clone, Copy)]
pub struct DcFilter {
    r: f64,
    x1: [f64; 2],
    y1: [f64; 2],
}

impl DcFilter {
    pub fn new(sample_rate: f32) -> Self {
        Self { r: 1.0 - 2.0 * std::f64::consts::PI * 1.0 / sample_rate as f64, x1: [0.0; 2], y1: [0.0; 2] }
    }

    pub fn reset(&mut self) {
        self.x1 = [0.0; 2];
        self.y1 = [0.0; 2];
    }

    #[inline]
    pub fn process(&mut self, c: usize, x: f32) -> f32 {
        let y = x as f64 - self.x1[c] + self.r * self.y1[c];
        self.x1[c] = x as f64;
        self.y1[c] = y;
        y as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lands_on_the_grid() {
        let mut d = Ditherer::new(3, 48_000.0);
        for bits in BIT_DEPTHS {
            for amount in [DitherAmount::Off, DitherAmount::Low, DitherAmount::Medium, DitherAmount::Strong] {
                let s = DitherSettings { bits, amount, shaping: 0.7, ..Default::default() };
                let scale = (1u64 << (bits - 1)) as f64;
                for n in 0..2000 {
                    let x = 0.3 * (n as f32 * 0.01).sin();
                    let y = d.process(x, &s) as f64;
                    assert!((y * scale - (y * scale).round()).abs() < 1e-3, "{bits} {amount:?}");
                }
            }
        }
    }

    #[test]
    fn auto_blanking_silences_digital_black() {
        let mut d = Ditherer::new(3, 48_000.0);
        let s = DitherSettings::default();
        let mut last = 1.0;
        for _ in 0..48_000 {
            last = d.process(0.0, &s);
        }
        assert_eq!(last, 0.0);
    }

    #[test]
    fn dc_filter_removes_offset() {
        let mut f = DcFilter::new(48_000.0);
        let mut y = 1.0;
        for _ in 0..48_000 * 3 {
            y = f.process(0, 0.2 + 0.0);
        }
        assert!(y.abs() < 0.01, "{y}");
    }
}
