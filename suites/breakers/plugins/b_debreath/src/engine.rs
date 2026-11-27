//! Breath removal: detection, look-ahead fades and the Voice/Breath split.
//!
//! The audio is delayed so that a detected breath can start fading out *before* it reaches the
//! output: the fade-out ends exactly where the breath begins, and the fade-in starts where it
//! ends. The Voice path is the source times the gain, the Breath path the source times one
//! minus the gain, so the two always add up to the original (room tone aside).

use crate::detect::{Analysis, Detector};
use crate::params::MAX_FADE_MS;

/// How far the rating may drop below the threshold before a breath ends.
const HYSTERESIS_RATING: f32 = 10.0;
/// How far the energy may rise above its threshold before a breath ends.
const HYSTERESIS_DB: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub breath_threshold: f32,
    pub energy_threshold: f32,
    pub fade_out_ms: f32,
    pub fade_in_ms: f32,
    /// Linear gain applied to breaths (0 = removed).
    pub reduction: f32,
    pub room_tone: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { breath_threshold: 50.0, energy_threshold: -30.0, fade_out_ms: 5.0, fade_in_ms: 5.0, reduction: 0.0, room_tone: false }
    }
}

/// One output frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Frame {
    pub voice: [f32; 2],
    pub breath: [f32; 2],
    /// The delayed source (for latency-compensated bypass).
    pub dry: [f32; 2],
    /// The current voice gain.
    pub gain: f32,
}

/// What the detector decided for one hop, for the displays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Decision {
    pub analysis: Analysis,
    pub breath: bool,
}

pub struct Engine {
    detector: Detector,
    sr: f32,
    latency: usize,
    delay: [Vec<f32>; 2],
    /// Breath flags by audio time.
    flags: Vec<bool>,
    mask: usize,
    t: usize,
    hot_until: Option<usize>,
    detecting: bool,
    gain: f32,
    settings: Settings,
    noise: u32,
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let detector = Detector::new(sample_rate);
        let max_fade = (MAX_FADE_MS * 0.001 * sample_rate).ceil() as usize;
        let latency = detector.frame_len() / 2 + detector.hop() + max_fade + 2;
        let len = (latency + detector.frame_len() + detector.hop()).next_power_of_two();
        Self {
            detector,
            sr: sample_rate,
            latency,
            delay: [vec![0.0; len], vec![0.0; len]],
            flags: vec![false; len],
            mask: len - 1,
            t: 0,
            hot_until: None,
            detecting: false,
            gain: 1.0,
            settings: Settings::default(),
            noise: 0x1357_9BDF,
        }
    }

    /// Delay added by the look-ahead, in samples.
    pub fn latency(&self) -> usize {
        self.latency
    }

    pub fn reset(&mut self) {
        self.detector.reset();
        self.delay.iter_mut().for_each(|d| d.fill(0.0));
        self.flags.fill(false);
        self.hot_until = None;
        self.detecting = false;
        self.gain = 1.0;
    }

    pub fn set(&mut self, s: &Settings) {
        self.settings = *s;
    }

    fn next_noise(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Processes one frame. Returns the output frame and, at the end of each analysis hop, the
    /// detector's decision.
    #[inline]
    pub fn process(&mut self, x: [f32; 2]) -> (Frame, Option<Decision>) {
        let s = self.settings;
        let t = self.t;
        let m = self.mask;
        self.delay[0][t & m] = x[0];
        self.delay[1][t & m] = x[1];

        // Detection: flag the hop of audio ending at the analysis frame's center
        let mut decision = None;
        if let Some(a) = self.detector.push(0.5 * (x[0] + x[1])) {
            // Hysteresis: once a breath is found it lasts until the rating falls clearly below
            // the threshold (or the level clearly above), so detection doesn't chatter
            let breath = if self.detecting {
                a.rating > s.breath_threshold - HYSTERESIS_RATING && a.energy_db < s.energy_threshold + HYSTERESIS_DB
            } else {
                a.rating > s.breath_threshold && a.energy_db < s.energy_threshold
            };
            self.detecting = breath;
            let center = t.wrapping_add(1).wrapping_sub(self.detector.frame_len() / 2);
            for k in 0..self.detector.hop() {
                self.flags[(center.wrapping_sub(k + 1)) & m] = breath;
            }
            decision = Some(Decision { analysis: a, breath });
        }

        // Output time, and the look-ahead that lets the fade-out finish as a breath begins
        let a = t.wrapping_sub(self.latency);
        let fade_out = ((s.fade_out_ms * 0.001 * self.sr) as usize).max(1);
        let fade_in = ((s.fade_in_ms * 0.001 * self.sr) as usize).max(1);
        let ahead = a.wrapping_add(fade_out);
        if self.flags[ahead & m] {
            self.hot_until = Some(ahead);
        }
        let in_breath = self.hot_until.is_some_and(|h| h.wrapping_sub(a) <= fade_out);
        let floor = s.reduction.clamp(0.0, 1.0);
        let span = (1.0 - floor).max(1e-6);
        if in_breath {
            self.gain = (self.gain - span / fade_out as f32).max(floor);
        } else {
            self.gain = (self.gain + span / fade_in as f32).min(1.0);
        }

        let d = [self.delay[0][a & m], self.delay[1][a & m]];
        let g = self.gain;
        let tone = if s.room_tone { self.next_noise() * 1.0e-4 * (1.0 - g) } else { 0.0 };
        self.t = t.wrapping_add(1);
        (Frame { voice: [d[0] * g + tone, d[1] * g + tone], breath: [d[0] * (1.0 - g), d[1] * (1.0 - g)], dry: d, gain: g }, decision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::tests::{breath, vowel, SR};

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    #[test]
    fn removes_a_breath_between_phrases_and_keeps_the_voice() {
        let n = 24_000;
        let mut input = vowel(n, 0.2);
        input.extend(breath(n * 3 / 4, 0.01, 11));
        input.extend(vowel(n, 0.2));
        let mut e = Engine::new(SR);
        e.set(&Settings::default());
        let latency = e.latency();
        input.extend(std::iter::repeat(0.0).take(latency));
        let mut voice = Vec::new();
        let mut breath_path = Vec::new();
        for &x in &input {
            let (f, _) = e.process([x, x]);
            voice.push(f.voice[0]);
            breath_path.push(f.breath[0]);
        }
        let voice = &voice[latency..];
        let breath_path = &breath_path[latency..];
        let src = &input[..voice.len()];
        // The paths always add up to the (delayed) input
        for i in 0..voice.len() {
            assert!((voice[i] + breath_path[i] - src[i]).abs() < 1e-6, "sum differs at {i}");
        }
        // The middle of the breath is gone (more than 40 dB down)...
        let b = n + n / 8..n + n * 5 / 8;
        let reduction = 20.0 * (rms(&voice[b.clone()]) / rms(&src[b])).log10();
        assert!(reduction < -40.0, "breath reduced by only {reduction} dB");
        // ...while the phrases on either side are untouched
        for r in [2_000..n - 2_000, n * 7 / 4 + 3_000..n * 11 / 4 - 2_000] {
            let change = 20.0 * (rms(&voice[r.clone()]) / rms(&src[r])).log10();
            assert!(change.abs() < 0.2, "voice changed by {change} dB");
        }
    }

    #[test]
    fn loud_noise_is_not_a_breath() {
        // Above the energy threshold nothing is reduced
        let x = breath(48_000, 0.3, 5);
        let mut e = Engine::new(SR);
        e.set(&Settings::default());
        let min_gain = x.iter().map(|&s| e.process([s, s]).0.gain).fold(1.0f32, f32::min);
        assert!(min_gain > 0.99, "{min_gain}");
    }
}
