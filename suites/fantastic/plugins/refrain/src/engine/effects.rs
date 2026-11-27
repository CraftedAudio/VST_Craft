//! The effects that color the delay: drive and the loop's saturation, Lo-Fi, Diffuse,
//! Dynamics, Pitch, and the tape character (wow and flutter, age).

use super::delay::DelayLine;
use std::f32::consts::{PI, TAU};

#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// The saturation inside the feedback loop. Transparent at normal levels; as the level rises
/// (feedback over 100%, or Drive) it rounds off peaks and keeps the loop bounded.
#[inline]
pub fn loop_saturate(x: f32) -> f32 {
    const KNEE: f32 = 0.6;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        let over = (a - KNEE) / (1.6 - KNEE);
        (KNEE + (1.6 - KNEE) * soft_clip(over * 1.4) / 1.4).copysign(x)
    }
}

/// Drive: input gain into the loop (up to +24 dB) and the partial compensation on the output.
pub fn drive_gains(amount: f32) -> (f32, f32) {
    let g = 10f32.powf(amount.clamp(0.0, 1.0) * 24.0 / 20.0);
    (g, g.powf(-0.6))
}

/// Sample rate and bit depth reduction, tuned so low amounts only add a vintage edge.
pub struct LoFi {
    phase: f32,
    hold: [f32; 2],
    smooth: [f32; 2],
    sample_rate: f32,
}

impl LoFi {
    pub fn new(sample_rate: f32) -> Self {
        Self { phase: 1.0, hold: [0.0; 2], smooth: [0.0; 2], sample_rate }
    }

    pub fn reset(&mut self) {
        self.phase = 1.0;
        self.hold = [0.0; 2];
        self.smooth = [0.0; 2];
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], amount: f32) -> [f32; 2] {
        if amount <= 1e-4 {
            return x;
        }
        let a = amount.clamp(0.0, 1.0);
        // From 32 kHz (a hint of band limiting) down to about 1.5 kHz, 14 bits down to 3
        let rate = 32_000.0 * 2f32.powf(-a * 4.4);
        let bits = 14.0 - 11.0 * a;
        let steps = 2f32.powf(bits - 1.0);
        self.phase += rate / self.sample_rate;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
            for (h, v) in self.hold.iter_mut().zip(x) {
                *h = (v * steps).round() / steps;
            }
        }
        // A gentle low pass softens the steps at low amounts
        let cutoff = (rate * 0.45).min(0.45 * self.sample_rate);
        let k = 1.0 - (-TAU * cutoff / self.sample_rate).exp();
        let soft = 1.0 - a.min(0.6) / 0.6;
        std::array::from_fn(|c| {
            self.smooth[c] += (self.hold[c] - self.smooth[c]) * k;
            self.hold[c] + (self.smooth[c] - self.hold[c]) * (0.3 + 0.7 * soft)
        })
    }
}

/// A chain of modulated allpass filters that blurs transients and, turned up, smears the
/// repeats into a reverb-like wash.
pub struct Diffuser {
    lines: [[DelayLine; 4]; 2],
    base: [[f32; 4]; 2],
    lfo: f32,
    sample_rate: f32,
}

const DIFFUSE_MS: [[f32; 4]; 2] = [[3.1, 5.3, 8.9, 13.7], [3.7, 6.1, 9.7, 14.9]];

impl Diffuser {
    pub fn new(sample_rate: f32) -> Self {
        let max = (0.02 * sample_rate) as usize + 8;
        let lines = std::array::from_fn(|_| std::array::from_fn(|_| DelayLine::new(max)));
        let base = DIFFUSE_MS.map(|ch| ch.map(|ms| ms * 0.001 * sample_rate));
        Self { lines, base, lfo: 0.0, sample_rate }
    }

    pub fn reset(&mut self) {
        for ch in &mut self.lines {
            for l in ch {
                l.reset();
            }
        }
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], amount: f32) -> [f32; 2] {
        if amount <= 1e-4 {
            return x;
        }
        let a = amount.clamp(0.0, 1.0);
        let g = 0.4 + 0.32 * a;
        let size = 0.25 + 0.75 * a;
        let mix = (a * 2.0).min(1.0);
        self.lfo = (self.lfo + 0.37 / self.sample_rate).fract();
        let mut out = [0.0; 2];
        for c in 0..2 {
            let mut v = x[c];
            for k in 0..4 {
                let wobble = 1.0 + 0.03 * (TAU * (self.lfo + 0.25 * k as f32 + 0.5 * c as f32)).sin();
                let d = (self.base[c][k] * size * wobble).max(2.0);
                let delayed = self.lines[c][k].read(d);
                let w = v - g * delayed;
                self.lines[c][k].push(w);
                v = delayed + g * w;
            }
            out[c] = x[c] + (v - x[c]) * mix;
        }
        out
    }
}

/// Gating (negative amounts) or pumping compression (positive) of the delay's input.
pub struct Dynamics {
    env: f32,
    gain_db: f32,
    sample_rate: f32,
}

impl Dynamics {
    pub fn new(sample_rate: f32) -> Self {
        Self { env: 0.0, gain_db: 0.0, sample_rate }
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.gain_db = 0.0;
    }

    fn coef(&self, seconds: f32) -> f32 {
        1.0 - (-1.0 / (seconds * self.sample_rate)).exp()
    }

    /// The gain for this sample, from the input's peak level.
    #[inline]
    pub fn gain(&mut self, peak: f32, amount: f32) -> f32 {
        if amount.abs() <= 1e-4 {
            self.gain_db = 0.0;
            return 1.0;
        }
        let a = amount.clamp(-1.0, 1.0);
        let k = if peak > self.env { self.coef(0.0005) } else { self.coef(0.06) };
        self.env += (peak - self.env) * k;
        let level = 20.0 * self.env.max(1e-6).log10();
        let (target, release) = if a < 0.0 {
            // Expansion turning into gating
            let m = -a;
            let threshold = -60.0 + 45.0 * m;
            let ratio = 1.0 + 9.0 * m;
            let t = if level < threshold { ((level - threshold) * (ratio - 1.0)).max(-70.0) } else { 0.0 };
            (t, 0.08)
        } else {
            let threshold = -6.0 - 34.0 * a;
            let ratio = 2.0 + 18.0 * a;
            let reduction = if level > threshold { (threshold - level) * (1.0 - 1.0 / ratio) } else { 0.0 };
            // Partial make-up, so the pumping is heard rather than just a level drop
            let makeup = -threshold * (1.0 - 1.0 / ratio) * 0.45;
            (reduction + makeup, 0.25)
        };
        let k = if target < self.gain_db { self.coef(if a < 0.0 { 0.002 } else { 0.004 }) } else { self.coef(release) };
        self.gain_db += (target - self.gain_db) * k;
        10f32.powf(self.gain_db / 20.0)
    }
}

/// Granular pitch shifting: two read heads sweep through a short window and crossfade, so the
/// pitch changes without changing the length.
pub struct PitchShifter {
    lines: [DelayLine; 2],
    phase: [f32; 2],
    window: f32,
}

/// The window length in seconds; the shifter's latency is half of it.
pub const PITCH_WINDOW: f32 = 0.04;

impl PitchShifter {
    pub fn new(sample_rate: f32) -> Self {
        let window = PITCH_WINDOW * sample_rate;
        Self { lines: std::array::from_fn(|_| DelayLine::new(window as usize + 16)), phase: [0.0, 0.0], window }
    }

    /// The delay the shifter adds, in samples.
    pub fn latency(&self) -> f32 {
        0.5 * self.window
    }

    pub fn reset(&mut self) {
        for l in &mut self.lines {
            l.reset();
        }
        self.phase = [0.0; 2];
    }

    /// `semitones` per channel.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], semitones: [f32; 2]) -> [f32; 2] {
        let mut out = [0.0; 2];
        for c in 0..2 {
            self.lines[c].push(x[c]);
            let ratio = 2f32.powf(semitones[c] / 12.0);
            self.phase[c] = (self.phase[c] + (1.0 - ratio) / self.window).rem_euclid(1.0);
            let mut y = 0.0;
            for h in 0..2 {
                let ph = (self.phase[c] + 0.5 * h as f32).fract();
                let w = (PI * ph).sin();
                y += w * w * self.lines[c].read(1.0 + ph * self.window);
            }
            out[c] = y;
        }
        out
    }
}

/// Wow (slow, drifting) and flutter (fast) of a tape transport, as delay offsets in samples.
pub struct Wobble {
    wow: f32,
    flutter: f32,
    drift: f32,
    drift_target: f32,
    rng: u32,
    timer: f32,
    sample_rate: f32,
}

impl Wobble {
    pub fn new(sample_rate: f32) -> Self {
        Self { wow: 0.0, flutter: 0.0, drift: 0.0, drift_target: 0.0, rng: 0x1234_5678, timer: 0.0, sample_rate }
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Advances one sample; returns the offset of each channel.
    #[inline]
    pub fn step(&mut self, amount: f32) -> [f32; 2] {
        if amount <= 1e-4 {
            return [0.0; 2];
        }
        let sr = self.sample_rate;
        self.wow = (self.wow + 0.55 / sr).fract();
        self.flutter = (self.flutter + 6.8 / sr).fract();
        self.timer -= 1.0 / sr;
        if self.timer <= 0.0 {
            self.timer = 0.7;
            self.drift_target = self.random();
        }
        self.drift += (self.drift_target - self.drift) * (1.0 / (0.4 * sr));
        let a = amount.clamp(0.0, 1.0);
        let wow_depth = 0.0035 * sr * a * a;
        let flutter_depth = 0.00018 * sr * a;
        let mut out = [0.0; 2];
        for (c, o) in out.iter_mut().enumerate() {
            let w = (TAU * (self.wow + 0.13 * c as f32)).sin() * 0.7 + self.drift * 0.3;
            let f = (TAU * (self.flutter + 0.31 * c as f32)).sin();
            *o = wow_depth * (1.0 + w) + flutter_depth * (1.0 + f);
        }
        out
    }
}

/// An aging tape echo inside the loop: a head bump, high frequency loss, a little extra
/// saturation, and hiss.
pub struct Age {
    lp: [f32; 2],
    bump: [[f32; 2]; 2],
    rng: u32,
    sample_rate: f32,
}

impl Age {
    pub fn new(sample_rate: f32) -> Self {
        Self { lp: [0.0; 2], bump: [[0.0; 2]; 2], rng: 0x9e37_79b9, sample_rate }
    }

    pub fn reset(&mut self) {
        self.lp = [0.0; 2];
        self.bump = [[0.0; 2]; 2];
    }

    fn noise(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], amount: f32) -> [f32; 2] {
        if amount <= 1e-4 {
            return x;
        }
        let a = amount.clamp(0.0, 1.0);
        let sr = self.sample_rate;
        let cutoff = 16_000.0 * 2f32.powf(-a * 2.3);
        let k = 1.0 - (-TAU * cutoff.min(0.45 * sr) / sr).exp();
        // Head bump: a bell around 90 Hz, up to +3 dB
        let g = (PI * 90.0 / sr).tan();
        let gain = 10f32.powf(3.0 * a / 40.0);
        let bk = 1.0 / (1.2 * gain);
        let m1 = (1.0 / 1.2) * (gain * gain - 1.0) / gain;
        let a1 = 1.0 / (1.0 + g * (g + bk));
        let a2 = g * a1;
        let a3 = g * a2;
        let hiss = 10f32.powf((-84.0 + 26.0 * a) / 20.0);
        let mut out = [0.0; 2];
        for c in 0..2 {
            let st = &mut self.bump[c];
            let (ic1, ic2) = (st[0], st[1]);
            let v3 = x[c] - ic2;
            let v1 = a1 * ic1 + a2 * v3;
            let v2 = ic2 + a2 * ic1 + a3 * v3;
            st[0] = 2.0 * v1 - ic1;
            st[1] = 2.0 * v2 - ic2;
            let bumped = x[c] + m1 * v1;
            self.lp[c] += (bumped - self.lp[c]) * k;
            let sat = self.lp[c] + (soft_clip(self.lp[c] * (1.0 + a)) / (1.0 + a) - self.lp[c]) * a;
            out[c] = sat + hiss * self.noise();
        }
        out
    }
}

/// Lowers the wet signal while the input plays.
pub struct Ducker {
    env: f32,
    sample_rate: f32,
}

impl Ducker {
    pub fn new(sample_rate: f32) -> Self {
        Self { env: 0.0, sample_rate }
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
    }

    /// The wet gain for this sample. `release` in seconds.
    #[inline]
    pub fn gain(&mut self, peak: f32, amount: f32, release: f32) -> f32 {
        let attack = 1.0 - (-1.0 / (0.002 * self.sample_rate)).exp();
        let rel = 1.0 - (-1.0 / (release.max(0.01) * self.sample_rate)).exp();
        let k = if peak > self.env { attack } else { rel };
        self.env += (peak - self.env) * k;
        if amount <= 1e-4 {
            return 1.0;
        }
        let level = 20.0 * self.env.max(1e-6).log10();
        // Full ducking from -50 dBFS up to 0 dBFS; up to 30 dB down at 100%
        let depth = ((level + 50.0) / 50.0).clamp(0.0, 1.0);
        10f32.powf(-30.0 * amount.clamp(0.0, 1.0) * depth / 20.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_shifter_moves_the_frequency() {
        let sr = 48_000.0;
        let mut p = PitchShifter::new(sr);
        let f = 440.0;
        let mut zero = 0;
        let mut last = 0.0;
        let n = 48_000;
        for i in 0..n {
            let x = (TAU * f * i as f32 / sr).sin();
            let y = p.process([x, x], [12.0, 12.0])[0];
            if i > 4800 && last <= 0.0 && y > 0.0 {
                zero += 1;
            }
            last = y;
        }
        let measured = zero as f32 / ((n - 4800) as f32 / sr);
        assert!((measured / f - 2.0).abs() < 0.05, "{measured}");
    }

    #[test]
    fn loop_saturation_is_transparent_then_bounded() {
        assert_eq!(loop_saturate(0.3), 0.3);
        assert!(loop_saturate(10.0) < 1.6);
        assert!(loop_saturate(1.0) > 0.9);
    }

    #[test]
    fn dynamics_gate_and_compress() {
        let mut d = Dynamics::new(48_000.0);
        let mut g = 1.0;
        for _ in 0..48_000 {
            g = d.gain(0.001, -1.0);
        }
        assert!(g < 0.01, "a quiet signal is gated: {g}");
        let mut d = Dynamics::new(48_000.0);
        for _ in 0..48_000 {
            g = d.gain(0.9, 1.0);
        }
        assert!(g < 0.5, "a loud signal is compressed: {g}");
    }
}
