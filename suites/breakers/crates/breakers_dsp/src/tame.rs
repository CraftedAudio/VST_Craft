//! The Session Series vocal smoother (S-Tame): three dynamic bands in series that take out
//! boxiness, harshness and sibilance only when they stick out, instead of carving the range out
//! with a static EQ.
//!
//! input gain → De-Box (200 Hz-1 kHz) → De-Harsh (1.2-3 kHz) → De-Ess (3.5-12 kHz) → output
//! gain.
//!
//! Each band isolates its range with a band-pass filter (0 dB at its center), measures that
//! range's level (both channels linked) and, above the threshold, lowers it by mixing the
//! band-pass back in negatively: `y = x + (g - 1) * band(x)`. At `g = 1` the stage is exactly
//! transparent, so a band that isn't working changes nothing, and the gain can move every sample
//! without redesigning a filter.
//!
//! - **Threshold** 0-100: 0 never attenuates; each step lowers the threshold 0.5 dB, down to
//!   -50 dBFS of band level at 100. The detection is absolute, so the input gain decides how hard
//!   the bands work.
//! - **Frequency** 0-100: the band's center, logarithmic across its range.
//! - **Listen** plays the band-pass of that stage (the range it's working on, unattenuated), and
//!   nothing after it. **Bypass** passes the stage through.

use crate::florence::band;
use crate::{coef, db_to_gain, soft_knee};
use craft_dsp::filter::{Biquad, BiquadState};

/// Threshold drop per step of the 0-100 control (dB).
pub const THRESHOLD_DB_PER_STEP: f32 = 0.5;
/// The attenuation meters read "pinned" past this (dB).
pub const METER_DB: f32 = 12.0;
const FADE_MS: f32 = 10.0;
const KNEE_DB: f32 = 6.0;

/// How each of the three bands behaves.
#[derive(Debug, Clone, Copy)]
pub struct BandShape {
    pub name: &'static str,
    /// Center frequency range (Hz) of the 0-100 control.
    pub low_hz: f32,
    pub high_hz: f32,
    /// Bandwidth of the band-pass (octaves between the -3 dB points).
    pub bandwidth: f64,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// The most a band takes out (dB).
    pub max_db: f32,
}

pub const BANDS: [BandShape; 3] = [
    // Low mids: slow and gentle, so the body of the voice stays
    BandShape { name: "De-Box",low_hz: 200.0, high_hz: 1000.0, bandwidth: 1.0, ratio: 3.0, attack_ms: 5.0, release_ms: 150.0, max_db: 15.0 },
    // Upper mids: quicker, for edgy notes and nasal peaks
    BandShape { name: "De-Harsh",low_hz: 1200.0, high_hz: 3000.0, bandwidth: 1.0, ratio: 4.0, attack_ms: 2.0, release_ms: 90.0, max_db: 15.0 },
    // Sibilance: fast and firm, released quickly so the next vowel is untouched
    BandShape { name: "De-Ess",low_hz: 3500.0, high_hz: 12_000.0, bandwidth: 1.5, ratio: 8.0, attack_ms: 0.5, release_ms: 60.0, max_db: 18.0 },
];

/// The center frequency (Hz) of a band for its 0-100 control.
pub fn band_center(band: usize, freq: f32) -> f32 {
    let s = &BANDS[band];
    s.low_hz * (s.high_hz / s.low_hz).powf((freq * 0.01).clamp(0.0, 1.0))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandSettings {
    /// 0-100.
    pub threshold: f32,
    /// 0-100.
    pub freq: f32,
    pub bypass: bool,
    pub listen: bool,
}

impl Default for BandSettings {
    fn default() -> Self {
        Self { threshold: 0.0, freq: 50.0, bypass: false, listen: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TameSettings {
    pub input_db: f32,
    pub output_db: f32,
    pub bands: [BandSettings; 3],
}

/// Peaks since the meters were last cleared.
#[derive(Debug, Clone, Copy, Default)]
pub struct TameMeters {
    /// After the input gain, and at the output, linear.
    pub input: [f32; 2],
    pub output: [f32; 2],
    /// Each band's attenuation (dB, positive).
    pub gr: [f32; 3],
}

/// A 0..1 value moving at a fixed rate.
#[derive(Debug, Clone, Copy)]
struct Fade {
    value: f32,
    target: f32,
}

impl Fade {
    fn new(v: f32) -> Self {
        Self { value: v, target: v }
    }

    #[inline]
    fn next(&mut self, step: f32) -> f32 {
        self.value += (self.target - self.value).clamp(-step, step);
        self.value
    }
}

#[derive(Debug, Clone)]
struct Stage {
    shape: BandShape,
    sr: f32,
    filter: Biquad,
    center: f32,
    states: [BiquadState; 2],
    env: f32,
    gr: f32,
    threshold: f32,
    active: bool,
    bypass: Fade,
    listen: Fade,
}

impl Stage {
    fn new(shape: BandShape, sr: f32) -> Self {
        let mut s = Self {
            shape,
            sr,
            filter: Biquad::IDENTITY,
            center: 0.0,
            states: Default::default(),
            env: 0.0,
            gr: 0.0,
            threshold: 0.0,
            active: false,
            bypass: Fade::new(0.0),
            listen: Fade::new(0.0),
        };
        s.tune(shape.low_hz);
        s
    }

    fn tune(&mut self, center: f32) {
        if (center - self.center).abs() > 0.01 {
            self.center = center;
            self.filter = band(center as f64, self.shape.bandwidth, false, self.sr as f64);
        }
    }

    fn set(&mut self, s: &BandSettings, center: f32) {
        self.tune(center);
        self.threshold = -s.threshold.clamp(0.0, 100.0) * THRESHOLD_DB_PER_STEP;
        self.active = s.threshold > 0.0;
        self.bypass.target = s.bypass as u8 as f32;
        self.listen.target = s.listen as u8 as f32;
    }

    fn snap(&mut self) {
        self.bypass.value = self.bypass.target;
        self.listen.value = self.listen.target;
    }

    fn reset(&mut self) {
        self.states.iter_mut().for_each(|s| s.reset());
        self.env = 0.0;
        self.gr = 0.0;
    }

    /// Processes one frame; returns the stage output and its band-pass (for Listen).
    #[inline]
    fn process(&mut self, x: [f32; 2], step: f32) -> ([f32; 2], [f32; 2]) {
        let b = [self.states[0].process(&self.filter, x[0] as f64) as f32, self.states[1].process(&self.filter, x[1] as f64) as f32];
        // Linked detection on the band's energy
        let p = (b[0] * b[0]).max(b[1] * b[1]);
        let rising = p > self.env;
        self.env += (p - self.env) * coef(if rising { self.shape.attack_ms } else { self.shape.release_ms }, self.sr);
        let level = 10.0 * (self.env + 1e-20).log10() + 3.01;
        let target = if self.active { soft_knee(level - self.threshold, self.shape.ratio, KNEE_DB).min(self.shape.max_db) } else { 0.0 };
        let ms = if target > self.gr { self.shape.attack_ms } else { self.shape.release_ms };
        self.gr += (target - self.gr) * coef(ms, self.sr);
        let bypass = self.bypass.next(step);
        self.listen.next(step);
        let g = 1.0 + (db_to_gain(-self.gr) - 1.0) * (1.0 - bypass);
        ([x[0] + (g - 1.0) * b[0], x[1] + (g - 1.0) * b[1]], b)
    }
}

pub struct Tame {
    stages: [Stage; 3],
    input: f32,
    output: f32,
    input_target: f32,
    output_target: f32,
    gain_k: f32,
    step: f32,
}

impl Tame {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            stages: std::array::from_fn(|i| Stage::new(BANDS[i], sample_rate)),
            input: 1.0,
            output: 1.0,
            input_target: 1.0,
            output_target: 1.0,
            gain_k: coef(15.0, sample_rate),
            step: 1.0 / (FADE_MS * 0.001 * sample_rate),
        }
    }

    /// No look-ahead: the latency is zero.
    pub fn latency(&self) -> usize {
        0
    }

    pub fn reset(&mut self) {
        self.stages.iter_mut().for_each(|s| s.reset());
    }

    pub fn set(&mut self, s: &TameSettings) {
        for (i, stage) in self.stages.iter_mut().enumerate() {
            stage.set(&s.bands[i], band_center(i, s.bands[i].freq));
        }
        self.input_target = db_to_gain(s.input_db);
        self.output_target = db_to_gain(s.output_db);
    }

    /// Jumps every fade and gain to its target (after loading a state).
    pub fn snap(&mut self) {
        self.stages.iter_mut().for_each(|s| s.snap());
        self.input = self.input_target;
        self.output = self.output_target;
    }

    pub fn process(&mut self, x: [f32; 2], meters: &mut TameMeters) -> [f32; 2] {
        self.input += (self.input_target - self.input) * self.gain_k;
        self.output += (self.output_target - self.output) * self.gain_k;
        let mut v = [x[0] * self.input, x[1] * self.input];
        meters.input[0] = meters.input[0].max(v[0].abs());
        meters.input[1] = meters.input[1].max(v[1].abs());
        // Listening to a band: its band-pass, and nothing after it
        let mut listened = [0.0f32; 2];
        let mut listen_total = 0.0f32;
        for (i, stage) in self.stages.iter_mut().enumerate() {
            let (y, b) = stage.process(v, self.step);
            let l = stage.listen.value * (1.0 - listen_total).max(0.0);
            listened[0] += b[0] * l;
            listened[1] += b[1] * l;
            listen_total += l;
            v = y;
            meters.gr[i] = meters.gr[i].max(stage.gr * (1.0 - stage.bypass.value));
        }
        let keep = (1.0 - listen_total).max(0.0);
        let out = [(v[0] * keep + listened[0]) * self.output, (v[1] * keep + listened[1]) * self.output];
        meters.output[0] = meters.output[0].max(out[0].abs());
        meters.output[1] = meters.output[1].max(out[1].abs());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gain_to_db;

    const SR: f32 = 48_000.0;

    fn run(s: TameSettings, f: f32, amp: f32) -> (f32, TameMeters) {
        let mut t = Tame::new(SR);
        t.set(&s);
        t.snap();
        let mut m = TameMeters::default();
        let (mut ei, mut eo) = (0.0f64, 0.0f64);
        for n in 0..(SR as usize) {
            if n == SR as usize / 2 {
                m = TameMeters::default();
            }
            let x = amp * (std::f32::consts::TAU * f * n as f32 / SR).sin();
            let y = t.process([x, x], &mut m);
            if n > SR as usize / 2 {
                ei += (x * x) as f64;
                eo += (y[0] * y[0]) as f64;
            }
        }
        ((eo / ei).sqrt() as f32, m)
    }

    fn with_band(i: usize, b: BandSettings) -> TameSettings {
        let mut s = TameSettings::default();
        s.bands[i] = b;
        s
    }

    #[test]
    fn zero_threshold_is_transparent() {
        for f in [300.0, 2000.0, 7000.0] {
            let (g, m) = run(TameSettings::default(), f, 0.5);
            assert!(gain_to_db(g).abs() < 0.01, "{f}: {}", gain_to_db(g));
            assert_eq!(m.gr, [0.0; 3]);
        }
    }

    #[test]
    fn each_band_tames_its_own_range_only() {
        let centers = [(0usize, 50.0f32), (1, 50.0), (2, 50.0)];
        for (i, freq) in centers {
            let c = band_center(i, freq);
            let s = with_band(i, BandSettings { threshold: 80.0, freq, ..Default::default() });
            let (at, m) = run(s, c, 0.3);
            assert!(gain_to_db(at) < -6.0, "band {i} at {c} Hz: {}", gain_to_db(at));
            assert!(m.gr[i] > 6.0);
            // Two octaves and more away it leaves the signal nearly alone
            let away = if i == 2 { c / 6.0 } else { c * 6.0 };
            let (g, _) = run(s, away, 0.3);
            assert!(gain_to_db(g) > -1.5, "band {i} at {away} Hz: {}", gain_to_db(g));
        }
    }

    #[test]
    fn quiet_material_is_left_alone_and_input_gain_drives_it() {
        let c = band_center(2, 50.0);
        let s = with_band(2, BandSettings { threshold: 40.0, freq: 50.0, ..Default::default() });
        let (quiet, _) = run(s, c, 0.003);
        assert!(gain_to_db(quiet) > -0.5);
        let (hot, _) = run(TameSettings { input_db: 18.0, ..s }, c, 0.05);
        assert!(gain_to_db(hot) - 18.0 < -3.0);
    }

    #[test]
    fn frequency_maps_across_each_range() {
        assert!((band_center(0, 0.0) - 200.0).abs() < 0.01 && (band_center(0, 100.0) - 1000.0).abs() < 0.1);
        assert!((band_center(1, 0.0) - 1200.0).abs() < 0.01 && (band_center(1, 100.0) - 3000.0).abs() < 0.1);
        assert!((band_center(2, 0.0) - 3500.0).abs() < 0.01 && (band_center(2, 100.0) - 12_000.0).abs() < 0.5);
    }

    #[test]
    fn bypass_and_listen() {
        let c = band_center(1, 50.0);
        let on = BandSettings { threshold: 90.0, freq: 50.0, ..Default::default() };
        let (g, m) = run(with_band(1, BandSettings { bypass: true, ..on }), c, 0.3);
        assert!(gain_to_db(g).abs() < 0.05 && m.gr[1] == 0.0);
        // Listening: the band's range comes through unattenuated, the rest is gone
        let (inside, _) = run(with_band(1, BandSettings { listen: true, ..on }), c, 0.3);
        let (outside, _) = run(with_band(1, BandSettings { listen: true, ..on }), 200.0, 0.3);
        assert!(gain_to_db(inside).abs() < 0.5, "{}", gain_to_db(inside));
        assert!(gain_to_db(outside) < -15.0, "{}", gain_to_db(outside));
    }
}
