//! A passive tube program equalizer of the 1950s: broad low shelves, a high bell with a
//! bandwidth control and a high shelf cut, with a tube makeup stage and transformers.
//!
//! The famous trick: the low boost and attenuation share a frequency switch but don't cancel.
//! The attenuation sits a little higher than the boost, so using both gives a deep low boost
//! with a dip just above it (a "resonant shelf").

use crate::analog::Color;
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};

pub const LOW_FREQS: [f32; 4] = [20.0, 30.0, 60.0, 100.0];
pub const HIGH_BOOST_FREQS: [f32; 7] = [3000.0, 4000.0, 5000.0, 8000.0, 10_000.0, 12_000.0, 16_000.0];
pub const HIGH_ATTEN_FREQS: [f32; 3] = [5000.0, 10_000.0, 20_000.0];

/// Maximum gains (dB) at the top of the 0-10 scales.
pub const LOW_BOOST_MAX: f32 = 18.0;
pub const LOW_ATTEN_MAX: f32 = 18.0;
pub const HIGH_BOOST_MAX: f32 = 20.0;
pub const HIGH_ATTEN_MAX: f32 = 18.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PassiveSettings {
    /// 0..10 each
    pub low_boost: f32,
    pub low_atten: f32,
    /// Index into [`LOW_FREQS`]
    pub low_freq: usize,
    pub high_boost: f32,
    /// 0 (sharp) .. 10 (broad)
    pub bandwidth: f32,
    /// Index into [`HIGH_BOOST_FREQS`]
    pub high_boost_freq: usize,
    pub high_atten: f32,
    /// Index into [`HIGH_ATTEN_FREQS`]
    pub high_atten_freq: usize,
    /// EQ in (the curves); the tube stage and transformers stay in either way.
    pub eq_in: bool,
}

impl Default for PassiveSettings {
    fn default() -> Self {
        Self { low_boost: 0.0, low_atten: 0.0, low_freq: 1, high_boost: 0.0, bandwidth: 0.0, high_boost_freq: 0, high_atten: 0.0, high_atten_freq: 2, eq_in: true }
    }
}

fn push(shape: Shape, freq: f32, gain: f32, q: f32, slope: f32, sr: f32, out: &mut Sos) {
    let mut s = Sos::default();
    design_band(&BandDesign { shape, freq: freq as f64, gain_db: gain as f64, q: q as f64, slope_db: slope as f64 }, sr as f64, &mut s);
    for b in s.sections() {
        out.push(*b);
    }
}

/// The equalizer curve (without the tube stage) as filter sections.
pub fn design(s: &PassiveSettings, sample_rate: f32, out: &mut Sos) {
    out.clear();
    let sr = sample_rate;
    // Transformers: a gentle top roll-off, and the slight upper-mid lift the unit shows with
    // everything at zero (stronger with the lower low-frequency settings)
    push(Shape::HighShelf, 16_000.0f32.min(sr * 0.4), -0.4, 0.6, 12.0, sr, out);
    let lift = 0.4 * (1.0 - s.low_freq.min(3) as f32 / 3.0);
    if lift > 0.01 {
        push(Shape::Bell, 6500.0, lift, 0.5, 12.0, sr, out);
    }
    if !s.eq_in {
        return;
    }
    let f = LOW_FREQS[s.low_freq.min(3)];
    let boost = (s.low_boost / 10.0).clamp(0.0, 1.0);
    let atten = (s.low_atten / 10.0).clamp(0.0, 1.0);
    if boost > 0.0 {
        // With the attenuation also in, the boost section works harder: the interaction
        // that leaves a deep low boost and a dip above it
        let gain = boost * LOW_BOOST_MAX + 0.6 * atten * LOW_ATTEN_MAX * (boost * 1.7).min(1.0);
        push(Shape::LowShelf, f, gain, 0.7, 12.0, sr, out);
    }
    if atten > 0.0 {
        push(Shape::LowShelf, f * 3.0, -atten * LOW_ATTEN_MAX, 0.8, 12.0, sr, out);
    }
    let hb = (s.high_boost / 10.0).clamp(0.0, 1.0);
    if hb > 0.0 {
        let fb = HIGH_BOOST_FREQS[s.high_boost_freq.min(6)].min(sr * 0.42);
        // Bandwidth 0 = sharp (Q 2.5) .. 10 = broad (Q 0.4)
        let q = 2.5 * (0.4f32 / 2.5).powf((s.bandwidth / 10.0).clamp(0.0, 1.0));
        push(Shape::Bell, fb, hb * HIGH_BOOST_MAX, q, 12.0, sr, out);
    }
    let ha = (s.high_atten / 10.0).clamp(0.0, 1.0);
    if ha > 0.0 {
        let fa = HIGH_ATTEN_FREQS[s.high_atten_freq.min(2)].min(sr * 0.42);
        push(Shape::HighShelf, fa, -ha * HIGH_ATTEN_MAX, 0.5, 12.0, sr, out);
    }
}

/// The whole unit for up to two channels: curve, tube makeup stage and transformers.
pub struct PassiveEq {
    sr: f32,
    settings: PassiveSettings,
    sos: Sos,
    states: [[BiquadState; 8]; 2],
    color: [Color; 2],
}

impl PassiveEq {
    pub fn new(sample_rate: f32) -> Self {
        let mut e = Self { sr: sample_rate, settings: PassiveSettings::default(), sos: Sos::default(), states: Default::default(), color: Default::default() };
        design(&e.settings, sample_rate, &mut e.sos);
        e
    }

    pub fn reset(&mut self) {
        self.states.iter_mut().flatten().for_each(BiquadState::reset);
        self.color.iter_mut().for_each(Color::reset);
    }

    pub fn set(&mut self, s: &PassiveSettings) {
        if *s != self.settings {
            design(s, self.sr, &mut self.sos);
            self.settings = *s;
        }
    }

    /// Magnitude response (dB) of the current curve at `freq`.
    pub fn response_db(&self, freq: f32) -> f32 {
        20.0 * (self.sos.magnitude(freq as f64, self.sr as f64) as f32).max(1e-6).log10()
    }

    #[inline]
    pub fn process(&mut self, x: [f32; 2], channels: usize) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        for c in 0..channels {
            let y = self.sos.process(&mut self.states[c], x[c] as f64) as f32;
            out[c] = self.color[c].process(y, 0.04, 0.5);
        }
        if channels == 1 {
            out[1] = out[0];
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(s: PassiveSettings, f: f32) -> f32 {
        let mut e = PassiveEq::new(48_000.0);
        e.set(&s);
        e.response_db(f)
    }

    #[test]
    fn flat_settings_are_nearly_flat() {
        let s = PassiveSettings::default();
        for f in [30.0, 100.0, 1000.0, 5000.0, 10_000.0] {
            assert!(response(s, f).abs() < 0.6, "{f} Hz: {}", response(s, f));
        }
    }

    #[test]
    fn boost_and_atten_together_make_a_boost_with_a_dip_above() {
        let s = PassiveSettings { low_boost: 10.0, low_atten: 10.0, low_freq: 2, ..PassiveSettings::default() };
        let curve: Vec<String> = [20.0, 30.0, 60.0, 100.0, 200.0, 400.0, 1000.0].iter().map(|&f| format!("{f}:{:.1}", response(s, f))).collect();
        eprintln!("{}", curve.join(" "));
        let low = response(s, 25.0);
        let dip = (100..800).step_by(20).map(|f| response(s, f as f32)).fold(f32::MAX, f32::min);
        assert!(low > 5.0, "low end {low}");
        assert!(dip < -2.0, "dip {dip}");
        // Alone, each does what it says
        assert!(response(PassiveSettings { low_boost: 10.0, low_freq: 2, ..PassiveSettings::default() }, 25.0) > 12.0);
        assert!(response(PassiveSettings { low_atten: 10.0, low_freq: 2, ..PassiveSettings::default() }, 25.0) < -12.0);
    }

    #[test]
    fn high_boost_bandwidth() {
        let sharp = PassiveSettings { high_boost: 10.0, high_boost_freq: 4, bandwidth: 0.0, ..PassiveSettings::default() };
        let broad = PassiveSettings { bandwidth: 10.0, ..sharp };
        assert!(response(sharp, 10_000.0) > 15.0);
        assert!(response(broad, 4_000.0) > response(sharp, 4_000.0) + 3.0);
    }
}
