//! A mastering peak maximizer: a look-ahead brickwall limiter with automatic release, and a
//! requantizer with dither and noise shaping for the final word length.
//!
//! Limiting: the input is raised by the threshold (a threshold of -6 dB is 6 dB of gain) and
//! limited to full scale, then scaled to the output ceiling, so everything below the
//! threshold changes level by `ceiling - threshold` and nothing goes past the ceiling. The
//! gain needed for every sample is held at its minimum over the look-ahead window and then
//! averaged over the same window: the gain is guaranteed to be down to what a peak needs by
//! the time it arrives, and it gets there along a smooth curve, so there's no overshoot and
//! no clipping. Release is fixed, or automatic: quick for short peaks, slower when the level
//! itself sits above the threshold (where quick release would distort).
//!
//! Requantizing: type1 adds wide-band triangular dither of two steps peak to peak (no
//! distortion or noise modulation, about 5 dB more noise than truncation); type2 a narrow-band
//! (high-passed) dither at half the amplitude, about 6 dB quieter but with a trace of
//! low-level distortion, and nothing at all on digital silence. Noise shaping is ninth-order
//! error feedback in three strengths, with about 9, 15 and 23 dB of noise gain toward Nyquist
//! at 44.1 kHz, lowering the noise where the ear is most sensitive by about 7, 10 and 16 dB.

use crate::{coef, db_to_gain};

/// Look-ahead (and the attack's length).
pub const LOOKAHEAD_MS: f32 = 1.5;
/// The longest look-ahead buffer (at 384 kHz).
const MAX_LOOKAHEAD: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimiterSettings {
    /// 0 .. -30 dB.
    pub threshold: f32,
    /// 0 .. -30 dB.
    pub ceiling: f32,
    /// Fixed release (ms), used when `auto_release` is off.
    pub release_ms: f32,
    pub auto_release: bool,
}

impl Default for LimiterSettings {
    fn default() -> Self {
        Self { threshold: 0.0, ceiling: 0.0, release_ms: 100.0, auto_release: true }
    }
}

/// A stereo-linked look-ahead brickwall limiter.
pub struct Limiter {
    sr: f32,
    pub settings: LimiterSettings,
    len: usize,
    /// Delayed audio, both channels.
    delay: [[f32; MAX_LOOKAHEAD]; 2],
    /// Released gain per sample, for the minimum over the window.
    gains: [f32; MAX_LOOKAHEAD],
    /// The window minimum, for the moving average.
    held: [f32; MAX_LOOKAHEAD],
    pos: usize,
    sum: f64,
    /// The released gain (linear) and the sustained reduction (dB) for automatic release.
    env: f32,
    sustained: f32,
    /// Samples until the moving average is recomputed from scratch (bounds drift).
    refresh: usize,
}

impl Limiter {
    pub fn new(sample_rate: f32) -> Self {
        let len = ((LOOKAHEAD_MS * 0.001 * sample_rate).round() as usize).clamp(1, MAX_LOOKAHEAD);
        Self {
            sr: sample_rate,
            settings: LimiterSettings::default(),
            len,
            delay: [[0.0; MAX_LOOKAHEAD]; 2],
            gains: [1.0; MAX_LOOKAHEAD],
            held: [1.0; MAX_LOOKAHEAD],
            pos: 0,
            sum: len as f64,
            env: 1.0,
            sustained: 0.0,
            refresh: 0,
        }
    }

    /// Latency in samples (the look-ahead).
    pub fn latency(&self) -> usize {
        self.len
    }

    pub fn reset(&mut self) {
        self.delay = [[0.0; MAX_LOOKAHEAD]; 2];
        self.gains = [1.0; MAX_LOOKAHEAD];
        self.held = [1.0; MAX_LOOKAHEAD];
        self.sum = self.len as f64;
        self.env = 1.0;
        self.sustained = 0.0;
    }

    /// Processes one stereo frame (mono: pass the same sample twice). Returns the output and
    /// the gain reduction in dB (positive) applied to it.
    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> ([f32; 2], f32) {
        let s = self.settings;
        let sr = self.sr;
        let n = self.len;
        let drive = db_to_gain(-s.threshold);
        let a = [x[0] * drive, x[1] * drive];
        let peak = a[0].abs().max(a[1].abs());
        // The gain this sample needs to stay at full scale
        let need = if peak > 1.0 { 1.0 / peak } else { 1.0 };

        // Release (attack is the look-ahead's job: falls are immediate here)
        if need < self.env {
            self.env = need;
        } else {
            let gr = -crate::gain_to_db(self.env);
            let release_ms = if s.auto_release {
                // Quick while the reduction is above the sustained level (peaks), slow down
                // where the level itself is over the threshold
                if gr > self.sustained + 0.5 { 8.0 } else { 120.0 + 30.0 * self.sustained.min(12.0) }
            } else {
                s.release_ms
            };
            let up = -crate::gain_to_db(need);
            let next = gr + (up - gr) * coef(release_ms, sr);
            self.env = db_to_gain(-next);
        }
        let gr_now = -crate::gain_to_db(self.env);
        let c = if gr_now > self.sustained { coef(150.0, sr) } else { coef(600.0, sr) };
        self.sustained += (gr_now - self.sustained) * c;

        // Minimum over the window, then the moving average over the same window
        self.gains[self.pos] = self.env;
        let mut min = 1.0f32;
        for k in 0..n {
            min = min.min(self.gains[(self.pos + MAX_LOOKAHEAD - k) % MAX_LOOKAHEAD]);
        }
        let old = self.held[(self.pos + MAX_LOOKAHEAD - n) % MAX_LOOKAHEAD];
        self.held[self.pos] = min;
        self.sum += min as f64 - old as f64;
        if self.refresh == 0 {
            self.sum = (0..n).map(|k| self.held[(self.pos + MAX_LOOKAHEAD - k) % MAX_LOOKAHEAD] as f64).sum();
            self.refresh = 4096;
        }
        self.refresh -= 1;
        let gain = (self.sum / n as f64) as f32;

        // The audio, delayed by the look-ahead
        let out_pos = (self.pos + MAX_LOOKAHEAD - n) % MAX_LOOKAHEAD;
        let delayed = [self.delay[0][out_pos], self.delay[1][out_pos]];
        self.delay[0][self.pos] = a[0];
        self.delay[1][self.pos] = a[1];
        self.pos = (self.pos + 1) % MAX_LOOKAHEAD;

        // Scale to the ceiling. The clamp only catches rounding (the gain never lets a peak
        // through), so the ceiling is absolute
        let ceiling = db_to_gain(s.ceiling);
        let out = [(delayed[0] * gain).clamp(-1.0, 1.0) * ceiling, (delayed[1] * gain).clamp(-1.0, 1.0) * ceiling];
        (out, -crate::gain_to_db(gain))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dither {
    Off,
    /// Wide-band triangular dither: no distortion.
    Type1,
    /// Narrow-band dither: quieter, a trace of distortion, silent on digital black.
    Type2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shaping {
    Off,
    Moderate,
    Normal,
    Ultra,
}

impl Shaping {
    /// Error-feedback coefficients (the noise transfer is 1 - sum c[k] z^-(k+1)).
    fn coefficients(self) -> &'static [f32] {
        match self {
            Shaping::Off => &[],
            Shaping::Moderate => &[0.93922, -0.51099, 0.23245, -0.09596, 0.03002, -0.00769, 0.00174, -0.00030, 0.00002],
            Shaping::Normal => &[1.46844, -1.24907, 0.88838, -0.57341, 0.28043, -0.11227, 0.03971, -0.01074, 0.00097],
            Shaping::Ultra => &[2.10659, -2.57059, 2.62283, -2.42862, 1.70389, -0.97863, 0.49655, -0.19263, 0.02504],
        }
    }
}

/// Samples of digital silence before type2 dither switches off.
const BLACK_SAMPLES: u32 = 64;

/// Requantizes one channel to a word length with dither and noise shaping.
#[derive(Debug, Clone)]
pub struct Requantizer {
    errors: [f32; 9],
    pos: usize,
    rng: u32,
    last_uniform: f32,
    silent: u32,
}

impl Requantizer {
    pub fn new(seed: u32) -> Self {
        Self { errors: [0.0; 9], pos: 0, rng: seed.max(1), last_uniform: 0.5, silent: 0 }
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
        self.rng as f32 / u32::MAX as f32
    }

    /// Quantizes `x` to `bits` (16 to 24).
    #[inline]
    pub fn process(&mut self, x: f32, bits: u32, dither: Dither, shaping: Shaping) -> f32 {
        // Double precision: a 24-bit step is below f32's resolution near full scale
        let scale = (1u64 << (bits.clamp(8, 24) - 1)) as f64;
        // Type2 is "auto-blacking": digital silence stays silent
        self.silent = if x == 0.0 { self.silent.saturating_add(1) } else { 0 };
        if dither == Dither::Type2 && self.silent > BLACK_SAMPLES {
            self.errors = [0.0; 9];
            return 0.0;
        }
        let mut fb = 0.0f32;
        for (k, c) in shaping.coefficients().iter().enumerate() {
            fb += c * self.errors[(self.pos + 9 - k) % 9];
        }
        let v = x as f64 - fb as f64;
        let d = match dither {
            Dither::Off => 0.0,
            Dither::Type1 => self.uniform() - self.uniform(),
            Dither::Type2 => {
                let u = self.uniform();
                let hp = 0.5 * (u - self.last_uniform);
                self.last_uniform = u;
                hp
            }
        } as f64;
        let y = ((v * scale + d).round() / scale).clamp(-1.0, 1.0 - 1.0 / scale);
        // Keep the loop stable if the signal clips
        let lsb = (1.0 / scale) as f32;
        let e = ((y - v) as f32).clamp(-4.0 * lsb, 4.0 * lsb);
        self.pos = (self.pos + 1) % 9;
        self.errors[self.pos] = e;
        y as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// A burst of a loud tone with sharp transients, peaking at +6 dBFS.
    fn signal(i: usize) -> f32 {
        let t = i as f32 / SR;
        let env = if (t * 4.0).fract() < 0.05 { 2.0 } else { 0.5 };
        env * (std::f32::consts::TAU * 330.0 * t).sin() + 0.3 * ((i * 7919) % 13) as f32 / 13.0 - 0.15
    }

    #[test]
    fn the_ceiling_is_never_exceeded() {
        for (threshold, ceiling, auto) in [(-6.0, 0.0, true), (-12.0, -0.3, true), (-3.0, -1.0, false), (0.0, -6.0, true)] {
            let mut l = Limiter::new(SR);
            l.settings = LimiterSettings { threshold, ceiling, release_ms: 10.0, auto_release: auto };
            let limit = db_to_gain(ceiling) * 1.000_01;
            for i in 0..SR as usize * 2 {
                let x = signal(i);
                let (y, _) = l.process([x, -x]);
                assert!(y[0].abs() <= limit && y[1].abs() <= limit, "{threshold}/{ceiling}: {} at {i}", y[0]);
            }
        }
    }

    #[test]
    fn below_the_threshold_the_gain_is_ceiling_minus_threshold() {
        let mut l = Limiter::new(SR);
        l.settings = LimiterSettings { threshold: -6.0, ceiling: -1.0, ..LimiterSettings::default() };
        // A quiet tone (peaks at -20 dBFS): never limited, raised by 5 dB, delayed by the
        // look-ahead
        let x = |i: usize| 0.1 * (i as f32 * 0.05).sin();
        let mut max_err = 0.0f32;
        for i in 0..10_000 {
            let (y, gr) = l.process([x(i), x(i)]);
            if i > l.latency() {
                max_err = max_err.max((y[0] - x(i - l.latency()) * db_to_gain(5.0)).abs());
                assert!(gr < 1e-4);
            }
        }
        assert!(max_err < 1e-5, "{max_err}");
    }

    #[test]
    fn auto_release_recovers_quickly_after_a_short_peak() {
        // A single peak 10 dB over, then quiet: the reduction is mostly gone after 50 ms
        let mut l = Limiter::new(SR);
        l.settings = LimiterSettings { threshold: 0.0, ..LimiterSettings::default() };
        for i in 0..48 {
            l.process([if i == 10 { 3.16 } else { 0.0 }; 2]);
        }
        let mut gr = 0.0;
        for _ in 0..(0.05 * SR) as usize {
            gr = l.process([0.01; 2]).1;
        }
        assert!(gr < 1.0, "{gr}");
    }

    #[test]
    fn requantized_output_lands_on_the_grid() {
        for bits in [16u32, 20, 24] {
            for (dither, shaping) in [(Dither::Type1, Shaping::Normal), (Dither::Type2, Shaping::Ultra), (Dither::Off, Shaping::Off)] {
                let mut q = Requantizer::new(3);
                let scale = (1u64 << (bits - 1)) as f64;
                for n in 0..2000 {
                    let x = 0.3 * (n as f32 * 0.01).sin();
                    let y = q.process(x, bits, dither, shaping) as f64;
                    let steps = y * scale;
                    assert!((steps - steps.round()).abs() < 1e-3, "{bits} {dither:?}");
                    assert!((y - x as f64).abs() < 100.0 / scale, "{bits} {dither:?} {shaping:?}");
                }
            }
        }
    }

    /// Noise power (dB relative to one step squared) of quantizing a quiet tone.
    fn noise_db(dither: Dither) -> f32 {
        let mut q = Requantizer::new(11);
        let scale = 32768.0f32;
        let mut sum = 0.0f64;
        let n = 200_000;
        for i in 0..n {
            let x = 0.001 * (i as f32 * 0.0137).sin();
            let e = (q.process(x, 16, dither, Shaping::Off) - x) * scale;
            sum += (e * e) as f64;
        }
        10.0 * (sum / n as f64).log10() as f32
    }

    #[test]
    fn dither_types_trade_noise_for_distortion() {
        let off = noise_db(Dither::Off);
        let t1 = noise_db(Dither::Type1);
        let t2 = noise_db(Dither::Type2);
        // Type1 adds about 5 dB over plain rounding; type2 is several dB quieter than type1
        assert!((t1 - off - 4.8).abs() < 1.0, "type1 {t1} vs off {off}");
        assert!(t1 - t2 > 2.5, "type2 {t2} vs type1 {t1}");
    }

    #[test]
    fn type2_is_silent_on_digital_black() {
        let mut q = Requantizer::new(5);
        let mut last = 1.0;
        for _ in 0..1000 {
            last = q.process(0.0, 16, Dither::Type2, Shaping::Ultra);
        }
        assert_eq!(last, 0.0);
        let mut q = Requantizer::new(5);
        let mut nonzero = false;
        for _ in 0..1000 {
            nonzero |= q.process(0.0, 16, Dither::Type1, Shaping::Normal) != 0.0;
        }
        assert!(nonzero, "type1 keeps dithering silence");
    }
}
