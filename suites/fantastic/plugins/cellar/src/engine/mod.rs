//! The reverb engine, independent of the plugin API so it can be tested directly.
//!
//! Signal flow: predelay -> input tone -> early reflections, and (after a distance-dependent
//! extra delay) diffusion -> feedback delay network. The wet signal then gets stereo width,
//! the Post EQ, ducking and auto gate, and is mixed with the dry signal.

pub mod curve;
pub mod early;
pub mod fdn;
pub mod post;
pub mod rooms;

use crate::params::{Style, NUM_POST_BANDS};
use curve::{CurveSettings, DecayCurve};
use early::{Diffuser, EarlyReflections, FracDelay};
use fdn::{Fdn, LINES, OUT_L, OUT_R};
use craft_dsp::dsp::time_coef;
use post::{PostBand, PostEq};

/// Everything the engine needs, in plain units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub curve: CurveSettings,
    pub predelay_ms: f32,
    /// 0..1 for all of these
    pub character: f32,
    pub thickness: f32,
    pub distance: f32,
    /// 0..1.5 (1.0 = 100%)
    pub width: f32,
    pub ducking: f32,
    /// Auto gate hold time in ms, or `None` when off.
    pub gate_ms: Option<f32>,
    pub freeze: bool,
    pub mix: f32,
    pub post: [Option<PostBand>; NUM_POST_BANDS],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            curve: CurveSettings::default(),
            predelay_ms: 0.0,
            character: 0.25,
            thickness: 0.5,
            distance: 0.3,
            width: 1.0,
            ducking: 0.0,
            gate_ms: None,
            freeze: false,
            mix: 1.0,
            post: [None; NUM_POST_BANDS],
        }
    }
}

/// Input injection signs for the left and right inputs (orthogonal to each other).
const IN_L: [f32; LINES] = [1., 1., 1., -1., 1., -1., -1., 1., 1., -1., 1., 1., -1., 1., -1., -1.];
const IN_R: [f32; LINES] = [1., -1., 1., 1., -1., -1., 1., 1., -1., 1., 1., -1., 1., 1., -1., 1.];

pub struct Engine {
    sample_rate: f32,
    stereo: bool,
    settings: Settings,
    curve_settings: Option<CurveSettings>,

    predelay: [FracDelay; 2],
    tail_delay: [FracDelay; 2],
    tone: [f32; 2],
    tone_coef: f32,
    early: EarlyReflections,
    diffuser: [Diffuser; 2],
    diffusion: f32,
    fdn: Fdn,
    post: PostEq,

    early_gain: f32,
    late_gain: f32,
    late_gain_target: f32,
    gain_coef: f32,

    // Ducking and auto gate
    duck_env: f32,
    duck_attack: f32,
    duck_release: f32,
    gate_env: f32,
    gate_peak: f32,
    gate_hold: usize,
    gate_gain: f32,
    gate_attack: f32,
    gate_release: f32,
    gate_peak_fall: f32,

    /// The latest wet sample (mono), for the analyzer.
    pub wet_out: f32,
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool) -> Self {
        let sr = sample_rate as f64;
        let max_pre = (crate::params::MAX_PREDELAY_MS / 1000.0 * sample_rate) as usize + 8;
        let glide = 0.08 * sample_rate;
        let mut engine = Self {
            sample_rate,
            stereo,
            settings: Settings::default(),
            curve_settings: None,
            predelay: [FracDelay::new(max_pre, glide), FracDelay::new(max_pre, glide)],
            tail_delay: [FracDelay::new((0.05 * sample_rate) as usize, glide), FracDelay::new((0.05 * sample_rate) as usize, glide)],
            tone: [0.0; 2],
            tone_coef: 1.0,
            early: EarlyReflections::new(sample_rate),
            diffuser: [Diffuser::new(sample_rate, 0.0), Diffuser::new(sample_rate, 0.53)],
            diffusion: 0.6,
            fdn: Fdn::new(sr),
            post: PostEq::new(sr),
            early_gain: 0.0,
            late_gain: 0.0,
            late_gain_target: 0.0,
            gain_coef: time_coef(0.05, sr) as f32,
            duck_env: 0.0,
            duck_attack: time_coef(0.005, sr) as f32,
            duck_release: time_coef(0.3, sr) as f32,
            gate_env: 0.0,
            gate_peak: 0.0,
            gate_hold: 0,
            gate_gain: 1.0,
            gate_attack: time_coef(0.002, sr) as f32,
            gate_release: time_coef(0.06, sr) as f32,
            gate_peak_fall: 10f32.powf(-3.0 / 20.0 / sample_rate),
            wet_out: 0.0,
        };
        engine.set(&Settings::default());
        engine.late_gain = engine.late_gain_target;
        engine
    }

    pub fn reset(&mut self) {
        self.predelay.iter_mut().chain(self.tail_delay.iter_mut()).for_each(FracDelay::reset);
        self.early.reset();
        self.diffuser.iter_mut().for_each(Diffuser::reset);
        self.fdn.reset();
        self.post.reset();
        self.tone = [0.0; 2];
        self.duck_env = 0.0;
        self.gate_env = 0.0;
        self.gate_peak = 0.0;
        self.gate_hold = 0;
        self.gate_gain = 1.0;
    }

    /// The decay curve currently in use.
    pub fn curve(&self) -> DecayCurve {
        DecayCurve::new(&self.settings.curve, self.sample_rate as f64)
    }

    /// Takes the per-block settings.
    pub fn set(&mut self, s: &Settings) {
        let sr = self.sample_rate;
        let room = rooms::at(s.curve.space);
        let style = s.curve.style;
        let plate = style == Style::Plate;

        // Late reverb: size, modulation, loss per frequency
        let character = s.character.clamp(0.0, 1.0);
        let vintage = if style == Style::Vintage { 2.0 } else { 1.0 };
        self.fdn.mod_depth = character * character * (1.5 + 30.0 * room.size.min(1.2)) * vintage * sr / 48_000.0;
        self.fdn.drive = ((s.thickness - 0.5) * 2.0).max(0.0);
        self.fdn.freeze = s.freeze;
        self.fdn.set_size(room.size, plate);
        let curve = DecayCurve::new(&s.curve, sr as f64);
        if self.curve_settings != Some(s.curve) {
            self.curve_settings = Some(s.curve);
            self.fdn.set_curve(&curve);
        }
        self.fdn.update();

        // Level: a longer decay builds up more energy. Normalize only part of that away, so the
        // tail stays clearly audible and longer spaces still ring louder, like real rooms
        let t60 = curve.t60(1000.0) as f32;
        self.late_gain_target = (1.25 * (13.8 * self.fdn.mean_length_s() as f32 / t60).powf(0.25)).min(2.5);

        // Diffusion: thicker and further away is denser; plates are very dense
        let base = if plate { 0.75 } else { room.diffusion };
        let vintage_diff = if style == Style::Vintage { 0.85 } else { 1.0 };
        self.diffusion = (base * (0.75 + 0.35 * s.thickness + 0.1 * s.distance) * vintage_diff).clamp(0.3, 0.82);

        // Early reflections: louder and brighter up close, most pronounced at 50% Character
        let bump = 1.0 - (2.0 * character - 1.0).abs();
        // Kept well below the tail: loud discrete reflections sound like comb filtering
        self.early_gain = if plate { 0.0 } else { 0.45 * room.early * (1.0 - 0.75 * s.distance) * (0.7 + 0.6 * bump) };
        let er_cut = 16_000.0 * 2f32.powf(-1.5 * s.distance) * if style == Style::Vintage { 0.6 } else { 1.0 };
        self.early.set(
            (0.006 + 0.07 * room.size) * sr,
            time_coef(1.0 / (std::f64::consts::TAU * er_cut.min(0.45 * sr) as f64), sr as f64) as f32,
        );

        // Input tone: distance and the vintage style darken what enters the tank
        let cut = 18_000.0 * 2f32.powf(-1.8 * s.distance) * if style == Style::Vintage { 0.5 } else { 1.0 };
        self.tone_coef = time_coef(1.0 / (std::f64::consts::TAU * cut.min(0.45 * sr) as f64), sr as f64) as f32;

        // Brightness also tilts the reverb's tone
        let tilt = (s.curve.brightness - 0.5) * 8.0;
        self.post.set(&s.post, tilt);
        self.settings = *s;
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let s = self.settings;
        let sr = self.sample_rate;
        let x = if self.stereo { input } else { [input[0]; 2] };

        // Width on the input side: up to 50% the channels are cross-fed into each other, from
        // 50% to 100% they become independent again
        let cross = if s.width <= 0.5 { 1.0 } else { (2.0 * (1.0 - s.width)).clamp(0.0, 1.0) };
        let feed = [x[0] * (1.0 - 0.5 * cross) + x[1] * 0.5 * cross, x[1] * (1.0 - 0.5 * cross) + x[0] * 0.5 * cross];

        let pre = s.predelay_ms / 1000.0 * sr;
        let mut a = [0.0f32; 2];
        for c in 0..2 {
            let d = self.predelay[c].process(feed[c], pre);
            self.tone[c] += (d - self.tone[c]) * self.tone_coef;
            a[c] = self.tone[c];
        }
        let er = self.early.process(a);

        // The tail starts a little later the further away you are
        let room = rooms::at(s.curve.space);
        let tail_pre = s.distance * 0.02 * room.size.min(1.5) * sr;
        let mut inject = [0.0f32; LINES];
        let mut late_in = [0.0f32; 2];
        for c in 0..2 {
            let d = self.tail_delay[c].process(a[c], tail_pre);
            late_in[c] = self.diffuser[c].process(d, self.diffusion);
        }
        for i in 0..LINES {
            inject[i] = 0.25 * (IN_L[i] * late_in[0] + IN_R[i] * late_in[1]);
        }
        let y = self.fdn.process(&inject);
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for i in 0..LINES {
            l += OUT_L[i] * y[i];
            r += OUT_R[i] * y[i];
        }
        self.late_gain += (self.late_gain_target - self.late_gain) * self.gain_coef;
        let g = 0.25 * self.late_gain;
        let mut wet = [l * g + er[0] * self.early_gain, r * g + er[1] * self.early_gain];

        // Width on the output side: from mono, to full stereo, to an emphasized side signal
        let side_gain = if s.width < 0.5 { 2.0 * s.width } else { s.width.clamp(1.0, 1.5) };
        let (m, sd) = (0.5 * (wet[0] + wet[1]), 0.5 * (wet[0] - wet[1]) * side_gain);
        wet = [m + sd, m - sd];
        if !self.stereo {
            wet = [m, m];
        }
        wet = self.post.process(wet, self.stereo);

        // Ducking: the reverb steps back while the input is loud
        let level = x[0].abs().max(x[1].abs());
        let coef = if level > self.duck_env { self.duck_attack } else { self.duck_release };
        self.duck_env += (level - self.duck_env) * coef;
        if s.ducking > 0.0 {
            let env_db = 20.0 * (self.duck_env + 1e-9).log10();
            let duck_db = s.ducking * 30.0 * ((env_db + 45.0) / 35.0).clamp(0.0, 1.0);
            let k = 10f32.powf(-duck_db / 20.0);
            wet = [wet[0] * k, wet[1] * k];
        }

        // Auto gate: opens on input activity, closes after the hold time
        if let Some(hold_ms) = s.gate_ms {
            let coef = if level > self.gate_env { 0.5 } else { self.gate_release };
            self.gate_env += (level - self.gate_env) * coef;
            self.gate_peak = (self.gate_peak * self.gate_peak_fall).max(self.gate_env);
            let threshold = (self.gate_peak * 0.03).max(1e-3);
            if self.gate_env > threshold {
                self.gate_hold = (hold_ms / 1000.0 * sr) as usize;
            } else {
                self.gate_hold = self.gate_hold.saturating_sub(1);
            }
            let target = if self.gate_hold > 0 { 1.0 } else { 0.0 };
            let c = if target > self.gate_gain { self.gate_attack } else { self.gate_release };
            self.gate_gain += (target - self.gate_gain) * c;
            wet = [wet[0] * self.gate_gain, wet[1] * self.gate_gain];
        } else {
            self.gate_gain = 1.0;
        }

        self.wet_out = 0.5 * (wet[0] + wet[1]);
        // Dry stays at full level up to 50% mix, the wet signal reaches full level at 50%
        let dry_k = (2.0 * (1.0 - s.mix)).min(1.0);
        let wet_k = (2.0 * s.mix).min(1.0);
        let out = [x[0] * dry_k + wet[0] * wet_k, x[1] * dry_k + wet[1] * wet_k];
        if self.stereo {
            out
        } else {
            [out[0]; 2]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::curve::DecayBand;
    use crate::params::{DecayShape, Placement, PostShape};
    use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos};

    const SR: f32 = 48_000.0;

    /// Impulse response of the wet signal (left channel).
    fn impulse_response(s: &Settings, seconds: f32) -> Vec<f32> {
        let mut e = Engine::new(SR, true);
        let n = (seconds * SR) as usize;
        let mut out = Vec::with_capacity(n);
        for k in 0..n / 32 {
            e.set(s);
            for j in 0..32 {
                let x = if k == 0 && j == 0 { 1.0 } else { 0.0 };
                out.push(e.process([x, x])[0]);
            }
        }
        out
    }

    /// RT60 at `freq` from an impulse response: octave band filter, Schroeder backward
    /// integration, slope between -10 and -40 dB (the tail, after the faster early decay that
    /// the early reflections cause).
    fn rt60(ir: &[f32], freq: f64) -> f64 {
        let mut sos = Sos::identity();
        design_band(
            &BandDesign {
                shape: Shape::BandPass,
                freq,
                gain_db: 0.0,
                q: 1.41,
                slope_db: 12.0,
            },
            SR as f64,
            &mut sos,
        );
        let mut st = [BiquadState::default(); 16];
        let band: Vec<f64> = ir.iter().map(|&x| sos.process(&mut st, x as f64)).collect();
        let mut edc = vec![0.0; band.len()];
        let mut acc = 0.0;
        for i in (0..band.len()).rev() {
            acc += band[i] * band[i];
            edc[i] = acc;
        }
        let db: Vec<f64> = edc.iter().map(|&e| 10.0 * (e / edc[0]).log10()).collect();
        let t10 = db.iter().position(|&d| d < -10.0).unwrap_or(0);
        let t40 = db.iter().position(|&d| d < -40.0).unwrap_or(db.len() - 1);
        2.0 * (t40 - t10) as f64 / SR as f64
    }

    fn base() -> Settings {
        Settings {
            character: 0.0,
            mix: 0.5,
            curve: CurveSettings { space: 0.6, ..CurveSettings::default() },
            ..Settings::default()
        }
    }

    #[test]
    fn measured_decay_time_follows_the_curve() {
        let s = base();
        let ir = impulse_response(&s, 6.0);
        let curve = DecayCurve::new(&s.curve, SR as f64);
        for f in [250.0, 1000.0, 4000.0] {
            let measured = rt60(&ir, f);
            let expected = curve.t60(f);
            assert!((measured / expected - 1.0).abs() < 0.1, "{f} Hz: measured {measured:.2} s, expected {expected:.2} s");
        }
    }

    #[test]
    fn decay_rate_eq_band_lengthens_its_frequencies() {
        let mut s = base();
        let plain = impulse_response(&s, 8.0);
        s.curve.bands[0] = Some(DecayBand {
            shape: DecayShape::Bell,
            freq: 1000.0,
            rate_oct: 1.0,
            q: 0.7,
        });
        let boosted = impulse_response(&s, 8.0);
        let r1k = rt60(&boosted, 1000.0) / rt60(&plain, 1000.0);
        let r125 = rt60(&boosted, 125.0) / rt60(&plain, 125.0);
        assert!(r1k > 1.6 && r1k < 2.4, "1 kHz ratio {r1k}");
        assert!((r125 - 1.0).abs() < 0.2, "125 Hz ratio {r125}");
    }

    #[test]
    fn stable_and_finite_everywhere() {
        let noise = |i: usize| ((i as f32 * 12.9898).sin() * 43758.547).fract() * 2.0 - 1.0;
        for style in [Style::Modern, Style::Vintage, Style::Plate] {
            for space in [0.0, 0.5, 1.0] {
                let s = Settings {
                    curve: CurveSettings { space, style, decay_rate: 4.0, ..CurveSettings::default() },
                    character: 1.0,
                    thickness: 1.0,
                    mix: 1.0,
                    ..Settings::default()
                };
                let mut e = Engine::new(SR, true);
                let mut peak = 0.0f32;
                for k in 0..(4.0 * SR) as usize / 32 {
                    e.set(&s);
                    for j in 0..32 {
                        let x = 0.5 * noise(k * 32 + j);
                        let y = e.process([x, -x]);
                        assert!(y[0].is_finite() && y[1].is_finite());
                        peak = peak.max(y[0].abs());
                    }
                }
                assert!(peak < 8.0, "{style:?} space {space}: peak {peak}");
            }
        }
    }

    #[test]
    fn freeze_sustains_the_tank() {
        let mut s = base();
        let mut e = Engine::new(SR, true);
        let energy = |e: &mut Engine, s: &Settings, n: usize, input: bool| {
            let mut sum = 0.0f64;
            for k in 0..n / 32 {
                e.set(s);
                for j in 0..32 {
                    let x = if input { ((k * 32 + j) as f32 * 0.37).sin() * 0.3 } else { 0.0 };
                    let y = e.process([x, x]);
                    sum += (y[0] as f64).powi(2);
                }
            }
            sum
        };
        s.mix = 1.0;
        energy(&mut e, &s, 24_000, true);
        s.freeze = true;
        let first = energy(&mut e, &s, 48_000, false);
        let later = energy(&mut e, &s, 48_000, false);
        let change_db = 10.0 * (later / first).log10();
        assert!(change_db.abs() < 1.5, "frozen tank changed by {change_db} dB");
    }

    #[test]
    fn mix_width_and_post_eq() {
        // Mix 0 is the dry signal exactly
        let mut e = Engine::new(SR, true);
        let s = Settings { mix: 0.0, ..base() };
        for i in 0..4800 {
            if i % 32 == 0 {
                e.set(&s);
            }
            let x = (i as f32 * 0.05).sin();
            let y = e.process([x, 0.5 * x]);
            assert_eq!(y, [x, 0.5 * x]);
        }

        // Width 0 makes the reverb mono
        let mut e = Engine::new(SR, true);
        let s = Settings { width: 0.0, mix: 1.0, ..base() };
        for i in 0..9600 {
            if i % 32 == 0 {
                e.set(&s);
            }
            let x = if i == 0 { 1.0 } else { 0.0 };
            let y = e.process([x, 0.0]);
            assert!((y[0] - y[1]).abs() < 1e-6);
        }

        // A Post EQ low cut removes the reverb's low end
        let mut s = Settings { mix: 1.0, ..base() };
        let lows = |s: &Settings| {
            let ir = impulse_response(s, 2.0);
            let mut sos = Sos::identity();
            design_band(&BandDesign { shape: Shape::LowCut, freq: 150.0, slope_db: 24.0, ..BandDesign::default() }, SR as f64, &mut sos);
            let mut lp = Sos::identity();
            design_band(&BandDesign { shape: Shape::HighCut, freq: 150.0, slope_db: 24.0, ..BandDesign::default() }, SR as f64, &mut lp);
            let mut st = [BiquadState::default(); 16];
            ir.iter().map(|&x| lp.process(&mut st, x as f64).powi(2)).sum::<f64>()
        };
        let before = lows(&s);
        s.post[0] = Some(PostBand {
            shape: PostShape::LowCut,
            freq: 1000.0,
            gain: 0.0,
            q: 1.0,
            slope: 24.0,
            placement: Placement::Stereo,
        });
        let after = lows(&s);
        assert!(10.0 * (after / before).log10() < -20.0);
    }

    #[test]
    fn ducking_lowers_the_reverb_while_the_input_plays() {
        let run = |ducking: f32| {
            let mut e = Engine::new(SR, true);
            let s = Settings { ducking, mix: 1.0, ..base() };
            let mut sum = 0.0f64;
            for k in 0..48_000 / 32 {
                e.set(&s);
                for j in 0..32 {
                    let x = 0.5 * ((k * 32 + j) as f32 * 0.1).sin();
                    let y = e.process([x, x]);
                    if k > 750 {
                        sum += ((y[0] - x * 0.0) as f64).powi(2);
                    }
                }
            }
            sum
        };
        let dry_run = run(0.0);
        let ducked = run(1.0);
        assert!(10.0 * (ducked / dry_run).log10() < -10.0);
    }

    #[test]
    fn the_tail_is_clearly_audible_and_dominates_the_early_reflections() {
        for space in [0.3, 0.5, 0.8] {
            let s = Settings { mix: 1.0, curve: CurveSettings { space, ..CurveSettings::default() }, ..Settings::default() };
            let ir = impulse_response(&s, 3.0);
            let db = |x: &[f32]| 10.0 * x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>().log10();
            let (early, late) = (db(&ir[..2400]), db(&ir[2400..]));
            assert!(late > -14.0, "space {space}: tail {late:.1} dB is too quiet");
            assert!(late > early + 3.0, "space {space}: early {early:.1} dB vs tail {late:.1} dB");
        }
    }

    /// `cargo test --release -p cellar cpu_load -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cpu_load() {
        let s = Settings {
            character: 0.6,
            thickness: 0.8,
            ducking: 0.3,
            gate_ms: Some(300.0),
            ..base()
        };
        let mut e = Engine::new(SR, true);
        let seconds = 10;
        let start = std::time::Instant::now();
        let mut acc = 0.0f32;
        for k in 0..(SR as usize * seconds) / 32 {
            e.set(&s);
            for j in 0..32 {
                let x = 0.3 * ((k * 32 + j) as f32 * 0.01).sin();
                acc += e.process([x, -x])[0];
            }
        }
        eprintln!("{:.2}% of one core ({acc})", start.elapsed().as_secs_f64() / seconds as f64 * 100.0);
    }

    /// Prints wet levels, early vs late energy and tail periodicity for a few spaces:
    /// `cargo test --release -p cellar diagnose -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn diagnose_levels() {
        let noise = |i: usize| ((i as f32 * 12.9898).sin() * 43758.547).fract() * 2.0 - 1.0;
        for space in [0.2, 0.5, 0.8] {
            let s = Settings { mix: 1.0, curve: CurveSettings { space, ..CurveSettings::default() }, ..Settings::default() };
            // Wet level for steady noise
            let mut e = Engine::new(SR, true);
            let (mut win, mut wout) = (0.0f64, 0.0f64);
            for k in 0..(4.0 * SR) as usize / 32 {
                e.set(&s);
                for j in 0..32 {
                    let x = 0.3 * noise(k * 32 + j);
                    let y = e.process([x, x]);
                    if k > 3000 {
                        win += (x as f64).powi(2);
                        wout += (y[0] as f64).powi(2);
                    }
                }
            }
            // Impulse response: early vs late energy, and peak
            let ir = impulse_response(&s, 3.0);
            let e50: f64 = ir[..2400].iter().map(|v| (*v as f64).powi(2)).sum();
            let late: f64 = ir[2400..].iter().map(|v| (*v as f64).powi(2)).sum();
            let peak = ir.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            // Periodicity of the tail: the strongest normalized autocorrelation at 1-100 ms
            let seg = &ir[(0.2 * SR) as usize..(0.7 * SR) as usize];
            let e0: f64 = seg.iter().map(|v| (*v as f64).powi(2)).sum();
            let mut worst = (0.0f64, 0usize);
            for lag in (SR as usize / 1000)..(SR as usize / 10) {
                let r: f64 = seg[..seg.len() - lag].iter().zip(&seg[lag..]).map(|(a, b)| (*a as f64) * (*b as f64)).sum::<f64>() / e0;
                if r.abs() > worst.0 {
                    worst = (r.abs(), lag);
                }
            }
            eprintln!("  tail autocorrelation peak {:.3} at {:.1} ms", worst.0, worst.1 as f32 / SR * 1000.0);
            eprintln!(
                "space {space}: wet/dry {:.1} dB, early(0-50ms) {:.1} dB, late {:.1} dB, ir peak {peak:.3}, late_gain {:.3}",
                10.0 * (wout / win).log10(),
                10.0 * e50.log10(),
                10.0 * late.log10(),
                e.late_gain
            );
        }
    }
}