//! The distortion engine, independent of the plugin API so it can be tested directly.

pub mod band;
pub mod crossover;
pub mod styles;

use crate::params::{Slope, MAX_BANDS, MAX_CROSSOVERS};
use band::{Band, BandSettings};
use crossover::{CrossoverBank, Splitter};
use craft_dsp::dsp::{time_coef, DelayLine};
use craft_dsp::oversampling::latency_for_stages;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub count: usize,
    pub bands: [BandSettings; MAX_BANDS],
    pub crossovers: [(f32, Slope); MAX_CROSSOVERS],
    /// Oversampling stages for the distortion (0, 3 or 5).
    pub stages: usize,
    pub unrestricted_feedback: bool,
    pub mid_side: bool,
    /// Global dry/wet, 0..1
    pub mix: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            count: 1,
            bands: [BandSettings::default(); MAX_BANDS],
            crossovers: [(120.0, Slope::S24), (600.0, Slope::S24), (2000.0, Slope::S24), (5000.0, Slope::S24), (10_000.0, Slope::S24)],
            stages: 0,
            unrestricted_feedback: false,
            mid_side: false,
            mix: 1.0,
        }
    }
}

pub struct Engine {
    stereo: bool,
    bank: CrossoverBank,
    split: [Splitter; 2],
    bands: Vec<Band>,
    dry: [DelayLine; 2],
    stages: usize,
    settings: Settings,
    activity: f32,
    activity_release: f32,
    /// Band input peaks and squared sums since [`Engine::take_band_levels`], for modulation
    /// sources that trigger on a band.
    band_peak: [f32; MAX_BANDS],
    band_sq: [f32; MAX_BANDS],
    band_n: u32,
    /// Play this band's input instead of the output (a source's Listen button).
    pub listen: Option<usize>,
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool) -> Self {
        let max_latency = latency_for_stages(5) + 1;
        let mut e = Self {
            stereo,
            bank: CrossoverBank::new(sample_rate as f64),
            split: Default::default(),
            bands: (0..MAX_BANDS).map(|_| Band::new(sample_rate)).collect(),
            dry: [DelayLine::new(max_latency), DelayLine::new(max_latency)],
            stages: usize::MAX,
            settings: Settings::default(),
            activity: 1.0,
            activity_release: time_coef(0.5, sample_rate as f64) as f32,
            band_peak: [0.0; MAX_BANDS],
            band_sq: [0.0; MAX_BANDS],
            band_n: 0,
            listen: None,
        };
        e.set(&Settings::default());
        e
    }

    pub fn latency(&self) -> usize {
        latency_for_stages(self.stages)
    }

    /// (peak, rms) of each band's input since the last call.
    pub fn take_band_levels(&mut self) -> [(f32, f32); MAX_BANDS] {
        let n = self.band_n.max(1) as f32;
        let out = std::array::from_fn(|k| (self.band_peak[k], (self.band_sq[k] / n).sqrt()));
        self.band_peak = [0.0; MAX_BANDS];
        self.band_sq = [0.0; MAX_BANDS];
        self.band_n = 0;
        out
    }

    pub fn reset(&mut self) {
        self.split = Default::default();
        self.bands.iter_mut().for_each(Band::reset);
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.activity = 1.0;
    }

    /// Takes the per-block settings. Returns the latency in samples.
    pub fn set(&mut self, s: &Settings) -> usize {
        if s.stages != self.stages {
            self.stages = s.stages;
            for b in &mut self.bands {
                b.set_stages(s.stages);
            }
            let latency = latency_for_stages(s.stages);
            self.dry.iter_mut().for_each(|d| d.set_delay(latency));
        }
        self.bank.set(s.count, &s.crossovers);
        for (band, bs) in self.bands.iter_mut().zip(&s.bands).take(s.count) {
            band.set(bs);
        }
        self.settings = *s;
        self.latency()
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let s = self.settings;
        let channels = if self.stereo { 2 } else { 1 };
        let x = if self.stereo { input } else { [input[0]; 2] };

        // Restricted feedback dies away once the input goes quiet
        let level = x[0].abs().max(x[1].abs());
        if s.unrestricted_feedback || level > 1e-4 {
            self.activity = 1.0;
        } else {
            self.activity -= self.activity * self.activity_release;
        }

        let a = if s.mid_side && self.stereo {
            [0.5 * (x[0] + x[1]) as f64, 0.5 * (x[0] - x[1]) as f64]
        } else {
            [x[0] as f64, x[1] as f64]
        };
        let mut split = [[0.0f64; MAX_BANDS]; 2];
        for c in 0..channels {
            self.bank.split(&mut self.split[c], a[c], &mut split[c]);
        }
        // Band input levels (in mid/side mode, of the mid and side signals)
        self.band_n += 1;
        for (k, (&l, &r)) in split[0].iter().zip(&split[1]).enumerate().take(s.count) {
            let (l, r) = (l as f32, if channels > 1 { r as f32 } else { 0.0 });
            self.band_peak[k] = self.band_peak[k].max(l.abs()).max(r.abs());
            self.band_sq[k] += 0.5 * (l * l + r * r) * if channels > 1 { 1.0 } else { 2.0 };
        }
        if let Some(k) = self.listen.filter(|&k| k < s.count) {
            let b = [split[0][k], split[1][k]];
            let y = if s.mid_side && self.stereo { [b[0] + b[1], b[0] - b[1]] } else { b };
            return if channels == 1 { [y[0] as f32; 2] } else { [y[0] as f32, y[1] as f32] };
        }
        let mut sum = [0.0f64; 2];
        for (k, band) in self.bands.iter_mut().enumerate().take(s.count) {
            let y = band.process([split[0][k], split[1][k]], channels, self.activity);
            sum[0] += y[0];
            sum[1] += y[1];
        }
        let wet = if s.mid_side && self.stereo { [sum[0] + sum[1], sum[0] - sum[1]] } else { sum };

        let mut out = [0.0f32; 2];
        for c in 0..channels {
            let dry = self.dry[c].process(x[c]);
            out[c] = dry * (1.0 - s.mix) + wet[c] as f32 * s.mix;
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
    use crate::params::Style;

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, i: usize) -> f32 {
        amp * (std::f32::consts::TAU * freq * i as f32 / SR).sin()
    }

    /// Amplitude of `freq` in `x` (single-bin DFT).
    fn level_at(x: &[f32], freq: f32) -> f32 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &v) in x.iter().enumerate() {
            let p = std::f64::consts::TAU * freq as f64 * i as f64 / SR as f64;
            re += v as f64 * p.cos();
            im += v as f64 * p.sin();
        }
        (2.0 * (re * re + im * im).sqrt() / x.len() as f64) as f32
    }

    fn db(x: f32) -> f32 {
        20.0 * x.max(1e-12).log10()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    fn one_band(style: Style, drive: f32) -> Settings {
        let mut s = Settings::default();
        s.bands[0] = BandSettings { style, drive, ..BandSettings::default() };
        s
    }

    /// Runs `n` samples and returns the left output after skipping the first half.
    fn run(e: &mut Engine, s: &Settings, n: usize, signal: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        for k in 0..n / 32 {
            e.set(s);
            for j in 0..32 {
                let x = signal(k * 32 + j);
                out.push(e.process([x, x])[0]);
            }
        }
        out.split_off(n / 2)
    }

    #[test]
    fn level_compensation_keeps_loudness_in_range() {
        for style in Style::all() {
            for drive in [0.0, 0.5, 1.0] {
                let mut e = Engine::new(SR, true);
                let out = run(&mut e, &one_band(style, drive), 24_000, |i| sine(220.0, 0.125, i));
                let change = db(rms(&out)) - db(0.125 / 2f32.sqrt());
                assert!(change.is_finite() && change.abs() < 9.0, "{style:?} at drive {drive}: {change:.1} dB");
            }
        }
    }

    #[test]
    fn styles_add_their_kind_of_harmonics() {
        let harmonics = |style: Style| {
            let mut e = Engine::new(SR, true);
            let out = run(&mut e, &one_band(style, 0.6), 48_000, |i| sine(200.0, 0.3, i));
            let f = db(level_at(&out, 200.0));
            (db(level_at(&out, 400.0)) - f, db(level_at(&out, 600.0)) - f)
        };
        let (h2, _) = harmonics(Style::WarmTube);
        assert!(h2 > -40.0, "tubes add even harmonics: {h2:.1} dB");
        let (h2, h3) = harmonics(Style::HeavySaturation);
        assert!(h3 > -30.0 && h2 < h3 - 20.0, "symmetric saturation is odd: h2 {h2:.1}, h3 {h3:.1}");
    }

    #[test]
    fn subtle_styles_at_zero_drive_are_nearly_clean() {
        for quality in [0, 3] {
            let mut e = Engine::new(SR, true);
            let mut s = one_band(Style::SubtleTube, 0.0);
            s.stages = quality;
            let out = run(&mut e, &s, 24_000, |i| sine(1000.0, 0.1, i));
            let f = level_at(&out, 1000.0);
            assert!((db(f) - db(0.1)).abs() < 1.0, "quality {quality}: {:.2} dB", db(f) - db(0.1));
            assert!(db(level_at(&out, 2000.0)) - db(f) < -50.0);
        }
    }

    #[test]
    fn high_quality_reduces_aliasing() {
        // A 7 kHz sine driven hard: harmonics above Nyquist fold back to non-harmonic frequencies
        let alias = |stages: usize| {
            let mut e = Engine::new(SR, true);
            let mut s = one_band(Style::HeavySaturation, 1.0);
            s.stages = stages;
            let out = run(&mut e, &s, 48_000, |i| sine(7000.0, 0.5, i));
            // 7 kHz * 5 = 35 kHz folds to 13 kHz; * 7 = 49 kHz folds to 1 kHz
            db(level_at(&out, 13_000.0)).max(db(level_at(&out, 1000.0)))
        };
        let off = alias(0);
        let good = alias(3);
        assert!(good < off - 20.0, "aliasing: off {off:.1} dB, good {good:.1} dB");
    }

    #[test]
    fn everything_stays_finite_and_bounded() {
        let noise = |i: usize| ((i as f32 * 12.9898).sin() * 43758.547).fract() * 2.0 - 1.0;
        for style in Style::all() {
            let mut s = Settings { count: 3, ..Settings::default() };
            for b in s.bands.iter_mut() {
                *b = BandSettings { style, drive: 1.0, feedback: 1.0, feedback_freq: 300.0, dynamics: 1.0, tone: [12.0; 4], level_db: 12.0, ..BandSettings::default() };
            }
            let mut e = Engine::new(SR, true);
            let out = run(&mut e, &s, 24_000, noise);
            let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak.is_finite() && peak < 40.0, "{style:?}: peak {peak}");
        }
    }

    #[test]
    fn restricted_feedback_dies_away_and_unrestricted_rings() {
        let tail = |unrestricted: bool| {
            let mut s = one_band(Style::HeavySaturation, 0.8);
            s.bands[0].feedback = 1.0;
            s.bands[0].feedback_freq = 500.0;
            s.unrestricted_feedback = unrestricted;
            let mut e = Engine::new(SR, true);
            let out = run(&mut e, &s, (4.0 * SR) as usize, |i| if i < 4800 { sine(500.0, 0.5, i) } else { 0.0 });
            rms(&out[out.len() - 4800..])
        };
        assert!(tail(false) < 1e-3, "restricted: {}", tail(false));
        assert!(tail(true) > 0.01, "unrestricted: {}", tail(true));
    }

    #[test]
    fn multiband_mute_solo_and_bypass() {
        let mut s = Settings { count: 2, ..Settings::default() };
        s.crossovers[0] = (1000.0, Slope::S24);
        s.bands[0] = BandSettings { style: Style::SubtleTube, drive: 0.0, ..BandSettings::default() };
        s.bands[1] = BandSettings { style: Style::SubtleTube, drive: 0.0, audible: false, ..BandSettings::default() };
        let mut e = Engine::new(SR, true);
        let out = run(&mut e, &s, 24_000, |i| sine(200.0, 0.1, i) + sine(6000.0, 0.1, i));
        assert!(db(level_at(&out, 6000.0)) < db(0.1) - 40.0, "muted high band");
        assert!((db(level_at(&out, 200.0)) - db(0.1)).abs() < 1.0);

        // A disabled band passes its input unchanged
        s.bands[1] = BandSettings { style: Style::Destroy, drive: 1.0, enabled: false, ..BandSettings::default() };
        let mut e = Engine::new(SR, true);
        let out = run(&mut e, &s, 24_000, |i| sine(6000.0, 0.1, i));
        assert!((db(level_at(&out, 6000.0)) - db(0.1)).abs() < 0.5);
    }

    #[test]
    fn global_mix_zero_is_the_delayed_input() {
        let mut s = one_band(Style::Destroy, 1.0);
        s.mix = 0.0;
        s.stages = 3;
        let mut e = Engine::new(SR, true);
        let latency = e.set(&s);
        let input: Vec<f32> = (0..2000).map(|i| sine(440.0, 0.5, i)).collect();
        let out: Vec<f32> = input.iter().map(|&x| e.process([x, x])[0]).collect();
        for i in latency..input.len() {
            assert!((out[i] - input[i - latency]).abs() < 1e-6);
        }
    }

    /// `cargo test --release -p kiln cpu_load -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cpu_load() {
        for (count, stages) in [(1, 0), (3, 0), (3, 3), (6, 3), (6, 5)] {
            let mut s = Settings { count, stages, ..Settings::default() };
            for b in s.bands.iter_mut() {
                *b = BandSettings { style: Style::BritishAmp, drive: 0.6, dynamics: 0.3, tone: [2.0; 4], ..BandSettings::default() };
            }
            let mut e = Engine::new(SR, true);
            let seconds = 3;
            let start = std::time::Instant::now();
            let mut acc = 0.0f32;
            for k in 0..(SR as usize * seconds) / 32 {
                e.set(&s);
                for j in 0..32 {
                    let x = 0.3 * ((k * 32 + j) as f32 * 0.01).sin();
                    acc += e.process([x, -x])[0];
                }
            }
            eprintln!("{count} bands, {}x: {:.1}% of one core ({acc})", 1 << stages, start.elapsed().as_secs_f64() / seconds as f64 * 100.0);
        }
    }
}