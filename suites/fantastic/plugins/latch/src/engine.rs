//! The gate/expander engine, independent of the plugin API so it can be tested directly.

use crate::params::{Style, MAX_LOOKAHEAD_MS, MAX_UPWARD_RANGE, RATIO_MAX};
use craft_dsp::dsp::{time_coef, DelayLine};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};

const MAX_OS_FACTOR: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Attenuates below the threshold (gate/expander).
    Down,
    /// Amplifies above the threshold.
    Up,
    /// Attenuates while the side chain is above the threshold.
    Duck,
}

/// How a style detects and moves its gain.
#[derive(Debug, Clone, Copy)]
pub struct StyleModel {
    pub mode: Mode,
    /// RMS window for detection; 0 uses a peak detector.
    pub rms_ms: f32,
    /// The gate closes this far below the threshold, so it doesn't flutter.
    pub hysteresis_db: f32,
    pub knee_add: f32,
    pub attack_mult: f32,
    pub release_mult: f32,
    /// Extra smoothing of the gain, against flutter and distortion.
    pub smooth_ms: f32,
    /// How much a long open phase slows the release (0..1).
    pub program_dep: f32,
}

pub fn model(style: Style) -> StyleModel {
    let base = StyleModel {
        mode: Mode::Down,
        rms_ms: 0.0,
        hysteresis_db: 3.0,
        knee_add: 0.0,
        attack_mult: 1.0,
        release_mult: 1.0,
        smooth_ms: 0.0,
        program_dep: 0.0,
    };
    match style {
        Style::Classic => StyleModel { program_dep: 0.6, ..base },
        Style::Clean => StyleModel {
            rms_ms: 2.0,
            hysteresis_db: 4.0,
            smooth_ms: 2.0,
            ..base
        },
        Style::Vocal => StyleModel {
            rms_ms: 10.0,
            hysteresis_db: 6.0,
            knee_add: 6.0,
            attack_mult: 2.0,
            release_mult: 1.5,
            smooth_ms: 6.0,
            program_dep: 0.3,
            ..base
        },
        Style::Guitar => StyleModel {
            // Follows the decaying level closely instead of snapping shut
            rms_ms: 15.0,
            hysteresis_db: 2.0,
            knee_add: 6.0,
            release_mult: 0.5,
            smooth_ms: 3.0,
            ..base
        },
        Style::Upward => StyleModel {
            mode: Mode::Up,
            rms_ms: 5.0,
            hysteresis_db: 0.0,
            smooth_ms: 2.0,
            ..base
        },
        Style::Ducking => StyleModel {
            mode: Mode::Duck,
            rms_ms: 5.0,
            ..base
        },
    }
}

#[inline]
fn knee_curve(v: f32, knee: f32) -> f32 {
    if knee > 0.0 && v.abs() * 2.0 <= knee {
        (v + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        v.max(0.0)
    }
}

/// Static gain change in dB for a detector level.
pub fn static_gain(mode: Mode, level: f32, threshold: f32, ratio: f32, knee: f32, range: f32) -> f32 {
    let slope = if ratio >= RATIO_MAX - 0.01 { 1000.0 } else { ratio.max(1.0) - 1.0 };
    match mode {
        Mode::Down => (-slope * knee_curve(threshold - level, knee)).max(-range),
        Mode::Duck => (-slope * knee_curve(level - threshold, knee)).max(-range),
        Mode::Up => (slope * knee_curve(level - threshold, knee)).min(range.min(MAX_UPWARD_RANGE)),
    }
}

/// Everything the engine needs, in plain units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub style: Style,
    pub threshold: f32,
    pub ratio: f32,
    pub range: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub hold_ms: f32,
    pub knee: f32,
    pub lookahead_ms: f32,
    /// Expert options (ignored when `expert` is off).
    pub expert: bool,
    pub external: bool,
    pub audition: bool,
    pub hp: Option<f32>,
    pub lp: Option<f32>,
    pub sc_gain_db: [f32; 2],
    pub sc_mix: [f32; 2],
    pub wet_db: Option<f32>,
    pub wet_pan: f32,
    pub dry_db: Option<f32>,
    pub dry_pan: f32,
    pub mid_side: bool,
    /// A MIDI note is held: the detector sees a 0 dB signal.
    pub midi_on: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            style: Style::Classic,
            threshold: -40.0,
            ratio: 4.0,
            range: 40.0,
            attack_ms: 1.0,
            release_ms: 100.0,
            hold_ms: 10.0,
            knee: 0.0,
            lookahead_ms: 1.0,
            expert: false,
            external: false,
            audition: false,
            hp: None,
            lp: None,
            sc_gain_db: [0.0; 2],
            sc_mix: [0.0; 2],
            wet_db: Some(0.0),
            wet_pan: 0.0,
            dry_db: None,
            dry_pan: 0.0,
            mid_side: false,
            midi_on: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Meters {
    pub input: f32,
    pub output: f32,
    /// Largest gain change in dB (signed).
    pub gain_db: f32,
    pub detector_db: f32,
}

impl Meters {
    fn empty() -> Self {
        Self {
            input: 0.0,
            output: 0.0,
            gain_db: 0.0,
            detector_db: -150.0,
        }
    }
}

fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

pub struct Engine {
    sample_rate: f32,
    stereo: bool,
    os_stages: usize,
    lookahead_on: bool,
    max_lookahead: usize,
    latency: usize,
    os: [Oversampler; 2],
    os_sc: [Oversampler; 2],
    audio_delay: [DelayLine; 2],
    dry_delay: [DelayLine; 2],
    gain_delay: [DelayLine; 2],

    settings: Settings,
    model: StyleModel,
    filter: Sos,
    built_filter: (Option<f32>, Option<f32>, usize),
    filter_state: [[BiquadState; MAX_SECTIONS]; 2],
    rms_coef: f32,
    peak_decay: f32,
    attack: f32,
    release: f32,
    smooth: f32,
    hold_samples: u32,
    open_time_coef: f32,

    env: [f32; 2],
    open: [bool; 2],
    hold: [u32; 2],
    open_time: [f32; 2],
    gain: [f32; 2],
    smoothed: [f32; 2],
    meters: Meters,
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool) -> Self {
        let max_lookahead = (MAX_LOOKAHEAD_MS / 1000.0 * sample_rate).round() as usize;
        let os_cap = (max_lookahead + 1) * MAX_OS_FACTOR;
        let dry_cap = max_lookahead + latency_for_stages(2) + 1;
        let mut e = Self {
            sample_rate,
            stereo,
            os_stages: 0,
            lookahead_on: false,
            max_lookahead,
            latency: 0,
            os: Default::default(),
            os_sc: Default::default(),
            audio_delay: [DelayLine::new(os_cap), DelayLine::new(os_cap)],
            dry_delay: [DelayLine::new(dry_cap), DelayLine::new(dry_cap)],
            gain_delay: [DelayLine::new(os_cap), DelayLine::new(os_cap)],
            settings: Settings::default(),
            model: model(Style::Classic),
            filter: Sos::identity(),
            built_filter: (None, None, usize::MAX),
            filter_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            rms_coef: 1.0,
            peak_decay: 0.0,
            attack: 1.0,
            release: 1.0,
            smooth: 1.0,
            hold_samples: 0,
            open_time_coef: 0.0,
            env: [0.0; 2],
            open: [false; 2],
            hold: [0; 2],
            open_time: [0.0; 2],
            gain: [0.0; 2],
            smoothed: [0.0; 2],
            meters: Meters::empty(),
        };
        e.apply_latency();
        e.set(&Settings::default());
        e
    }

    fn rate(&self) -> f32 {
        self.sample_rate * (1 << self.os_stages) as f32
    }

    fn apply_latency(&mut self) {
        for o in self.os.iter_mut().chain(self.os_sc.iter_mut()) {
            o.set_stages(self.os_stages);
        }
        let factor = 1 << self.os_stages;
        let delay = if self.lookahead_on { self.max_lookahead * factor } else { 0 };
        self.audio_delay.iter_mut().for_each(|d| d.set_delay(delay));
        self.latency = latency_for_stages(self.os_stages) + if self.lookahead_on { self.max_lookahead } else { 0 };
        self.dry_delay.iter_mut().for_each(|d| d.set_delay(self.latency));
    }

    /// Applies latency-affecting settings and returns the latency in samples.
    pub fn configure(&mut self, os_stages: usize, lookahead_on: bool) -> usize {
        let os_stages = os_stages.min(2);
        if os_stages != self.os_stages || lookahead_on != self.lookahead_on {
            let rate_changed = os_stages != self.os_stages;
            self.os_stages = os_stages;
            self.lookahead_on = lookahead_on;
            self.apply_latency();
            if rate_changed {
                self.reset();
                let s = self.settings;
                self.set(&s);
            }
        }
        self.latency
    }

    pub fn reset(&mut self) {
        for o in self.os.iter_mut().chain(self.os_sc.iter_mut()) {
            o.reset();
        }
        for d in self.audio_delay.iter_mut().chain(self.dry_delay.iter_mut()).chain(self.gain_delay.iter_mut()) {
            d.reset();
        }
        self.filter_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.env = [0.0; 2];
        self.open = [false; 2];
        self.hold = [0; 2];
        self.open_time = [0.0; 2];
        self.gain = [0.0; 2];
        self.smoothed = [0.0; 2];
    }

    /// Takes the per-block settings.
    pub fn set(&mut self, s: &Settings) {
        let rate = self.rate();
        let r = rate as f64;
        let m = model(s.style);
        let (hp, lp) = if s.expert { (s.hp, s.lp) } else { (None, None) };
        if self.built_filter != (hp, lp, self.os_stages) {
            self.built_filter = (hp, lp, self.os_stages);
            let mut sos = Sos::identity();
            let mut part = Sos::identity();
            for (shape, f) in [(Shape::LowCut, hp), (Shape::HighCut, lp)] {
                if let Some(f) = f {
                    design_band(
                        &BandDesign {
                            shape,
                            freq: f as f64,
                            gain_db: 0.0,
                            q: 1.0,
                            slope_db: 48.0,
                        },
                        r,
                        &mut part,
                    );
                    part.sections().iter().for_each(|b| sos.push(*b));
                }
            }
            self.filter = sos;
        }
        let c = |ms: f32| time_coef(ms as f64 / 1000.0, r) as f32;
        self.rms_coef = if m.rms_ms > 0.0 { c(m.rms_ms) } else { 1.0 };
        self.peak_decay = 1.0 - c(8.0);
        self.attack = c(s.attack_ms * m.attack_mult);
        self.release = c(s.release_ms * m.release_mult);
        self.smooth = if m.smooth_ms > 0.0 { c(m.smooth_ms) } else { 1.0 };
        self.hold_samples = (s.hold_ms / 1000.0 * rate) as u32;
        self.open_time_coef = 1.0 / rate;
        let la = (s.lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS) / 1000.0 * self.sample_rate).round() as usize;
        let delay = if self.lookahead_on { (self.max_lookahead - la.min(self.max_lookahead)) << self.os_stages } else { 0 };
        self.gain_delay.iter_mut().for_each(|d| d.set_delay(delay));
        self.model = m;
        self.settings = *s;
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::replace(&mut self.meters, Meters::empty())
    }

    /// The input delayed by the plugin latency, for bypassing.
    #[inline]
    pub fn bypass_signal(&mut self, input: [f32; 2]) -> [f32; 2] {
        [self.dry_delay[0].process(input[0]), self.dry_delay[1].process(input[1])]
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>) -> [f32; 2] {
        let s = self.settings;
        let channels = if self.stereo { 2 } else { 1 };
        let x = if self.stereo { input } else { [input[0]; 2] };
        let sc_in = if s.expert && s.external { sidechain.unwrap_or([0.0; 2]) } else { x };
        let dry = [self.dry_delay[0].process(x[0]), self.dry_delay[1].process(x[1])];

        let wet = if self.os_stages == 0 {
            self.process_core(x, sc_in)
        } else {
            let factor = 1 << self.os_stages;
            let mut up = [[0.0f32; MAX_OS_FACTOR]; 2];
            let mut up_sc = [[0.0f32; MAX_OS_FACTOR]; 2];
            let separate_sc = s.expert && s.external;
            for c in 0..channels {
                up[c][..factor].copy_from_slice(self.os[c].upsample(x[c]));
                if separate_sc {
                    up_sc[c][..factor].copy_from_slice(self.os_sc[c].upsample(sc_in[c]));
                }
            }
            if channels == 1 {
                up[1] = up[0];
            }
            for k in 0..factor {
                let a = [up[0][k], up[1][k]];
                let b = if separate_sc { [up_sc[0][k], up_sc[1][k]] } else { a };
                let y = self.process_core(a, b);
                up[0][k] = y[0];
                up[1][k] = y[1];
            }
            let mut out = [0.0f32; 2];
            for c in 0..channels {
                self.os[c].upsample_buffer().copy_from_slice(&up[c][..factor]);
                out[c] = self.os[c].downsample();
                if separate_sc {
                    let _ = self.os_sc[c].downsample();
                }
            }
            out
        };

        // Wet and dry levels (expert)
        let mut out = wet;
        if s.expert {
            let to_ms = |v: [f32; 2]| if s.mid_side { [0.5 * (v[0] + v[1]), 0.5 * (v[0] - v[1])] } else { v };
            let from_ms = |v: [f32; 2]| if s.mid_side { [v[0] + v[1], v[0] - v[1]] } else { v };
            let gain = |db: Option<f32>| db.map_or(0.0, |d| 10f32.powf(d / 20.0));
            let (w, d) = (to_ms(wet), to_ms(dry));
            let (wb, db) = (balance(s.wet_pan), balance(s.dry_pan));
            let (wg, dg) = (gain(s.wet_db), gain(s.dry_db));
            let mut mix = [0.0f32; 2];
            for c in 0..2 {
                let (wk, dk) = if self.stereo { (wb[c], db[c]) } else { (1.0, 1.0) };
                mix[c] = w[c] * wg * wk + d[c] * dg * dk;
            }
            out = from_ms(mix);
        }
        self.meters.input = self.meters.input.max(x[0].abs().max(x[channels - 1].abs()));
        self.meters.output = self.meters.output.max(out[0].abs().max(out[channels - 1].abs()));
        if channels == 1 {
            out[1] = out[0];
        }
        out
    }

    #[inline]
    fn process_core(&mut self, x: [f32; 2], sc: [f32; 2]) -> [f32; 2] {
        let s = self.settings;
        let m = self.model;
        let stereo = self.stereo;
        let ms = |v: [f32; 2]| if s.mid_side && stereo { [0.5 * (v[0] + v[1]), 0.5 * (v[0] - v[1])] } else { v };
        let a = ms(x);
        let src = ms(sc);

        // The trigger signal for each detector
        let mut det = [0.0f32; 2];
        for c in 0..2 {
            let mixed = if !stereo {
                src[0]
            } else if s.expert {
                let mix = s.sc_mix[c];
                10f32.powf(s.sc_gain_db[c] / 20.0) * (src[0] * (1.0 - mix) * 0.5 + src[1] * (1.0 + mix) * 0.5)
            } else {
                // Fully linked: both detectors see the same signal
                0.5 * (src[0] + src[1])
            };
            det[c] = self.filter.process(&mut self.filter_state[c], mixed as f64) as f32;
        }
        if s.expert && s.audition {
            let out = if s.mid_side && stereo { [det[0] + det[1], det[0] - det[1]] } else { det };
            return out;
        }

        let (threshold, ratio, range) = (s.threshold, s.ratio, s.range);
        let knee = s.knee + m.knee_add;
        let mut g = [0.0f32; 2];
        for c in 0..2 {
            // Level detection: peak with a short decay, or RMS
            let level = if s.midi_on {
                0.0
            } else if m.rms_ms > 0.0 {
                self.env[c] += (det[c] * det[c] - self.env[c]) * self.rms_coef;
                10.0 * (2.0 * self.env[c] + 1e-20).log10()
            } else {
                self.env[c] = det[c].abs().max(self.env[c] * self.peak_decay);
                20.0 * (self.env[c] + 1e-10).log10()
            };
            self.meters.detector_db = self.meters.detector_db.max(level);

            // Open/closed state with hysteresis and hold
            let target = match m.mode {
                Mode::Up => static_gain(Mode::Up, level, threshold, ratio, knee, range),
                Mode::Down | Mode::Duck => {
                    if level >= threshold {
                        self.open[c] = true;
                        self.hold[c] = self.hold_samples;
                    } else if level < threshold - m.hysteresis_db {
                        if self.hold[c] > 0 {
                            self.hold[c] -= 1;
                        } else {
                            self.open[c] = false;
                        }
                    }
                    match (m.mode, self.open[c]) {
                        (Mode::Down, true) => 0.0,
                        (Mode::Down, false) => static_gain(Mode::Down, level, threshold, ratio, knee, range),
                        (_, true) => static_gain(Mode::Duck, level + m.hysteresis_db, threshold, ratio, knee, range),
                        (_, false) => 0.0,
                    }
                }
            };

            if self.open[c] {
                self.open_time[c] = (self.open_time[c] + self.open_time_coef).min(1.0);
            } else {
                self.open_time[c] *= 0.9999;
            }
            let opening = match m.mode {
                Mode::Duck => target < self.gain[c],
                _ => target > self.gain[c],
            };
            let coef = if opening {
                self.attack
            } else {
                // After a long open phase, close more slowly
                self.release / (1.0 + 2.0 * m.program_dep * self.open_time[c])
            };
            self.gain[c] += (target - self.gain[c]) * coef;
            self.smoothed[c] += (self.gain[c] - self.smoothed[c]) * self.smooth;
            g[c] = self.gain_delay[c].process(self.smoothed[c]);
        }
        let shown = if g[0].abs() >= g[1].abs() { g[0] } else { g[1] };
        if shown.abs() > self.meters.gain_db.abs() {
            self.meters.gain_db = shown;
        }

        let mut y = [0.0f32; 2];
        for c in 0..2 {
            let d = self.audio_delay[c].process(a[c]);
            y[c] = d * 10f32.powf(g[c] / 20.0);
        }
        if s.mid_side && stereo {
            [y[0] + y[1], y[0] - y[1]]
        } else {
            y
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, i: usize) -> f32 {
        amp * (std::f32::consts::TAU * freq * i as f32 / SR).sin()
    }

    fn db(x: f32) -> f32 {
        20.0 * x.max(1e-12).log10()
    }

    fn amp(db: f32) -> f32 {
        10f32.powf(db / 20.0)
    }

    /// Peak of the left output over the last quarter of `n` samples.
    fn run(e: &mut Engine, s: &Settings, n: usize, signal: impl Fn(usize) -> f32, sc: impl Fn(usize) -> Option<[f32; 2]>) -> f32 {
        let mut peak = 0.0f32;
        for k in 0..n / 32 {
            e.set(s);
            for j in 0..32 {
                let i = k * 32 + j;
                let x = signal(i);
                let y = e.process([x, x], sc(i))[0];
                if i > n * 3 / 4 {
                    peak = peak.max(y.abs());
                }
            }
        }
        peak
    }

    fn steady(s: &Settings, level_db: f32) -> f32 {
        let mut e = Engine::new(SR, true);
        db(run(&mut e, s, 48_000, |i| sine(1000.0, amp(level_db), i), |_| None))
    }

    #[test]
    fn static_curves() {
        assert_eq!(static_gain(Mode::Down, -30.0, -40.0, 4.0, 0.0, 40.0), 0.0);
        assert!((static_gain(Mode::Down, -45.0, -40.0, 3.0, 0.0, 40.0) + 10.0).abs() < 1e-4);
        assert!((static_gain(Mode::Down, -80.0, -40.0, 4.0, 0.0, 20.0) + 20.0).abs() < 1e-4);
        assert!((static_gain(Mode::Up, -10.0, -20.0, 1.5, 0.0, 40.0) - 5.0).abs() < 1e-4);
        assert!((static_gain(Mode::Duck, -10.0, -20.0, 100.0, 0.0, 12.0) + 12.0).abs() < 1e-4);
    }

    #[test]
    fn gate_passes_loud_and_reduces_quiet_signals() {
        let s = Settings { ratio: RATIO_MAX, range: 40.0, threshold: -40.0, ..Settings::default() };
        assert!((steady(&s, -20.0) + 20.0).abs() < 0.1, "open gate is transparent");
        let closed = steady(&s, -60.0);
        assert!((closed + 100.0).abs() < 0.5, "closed: {closed}");
        // Expander: 2:1, 6 dB under the threshold -> 6 dB extra reduction
        let s = Settings { ratio: 2.0, range: 40.0, threshold: -40.0, style: Style::Clean, ..Settings::default() };
        let out = steady(&s, -46.0);
        assert!((out + 52.0).abs() < 1.0, "expander: {out}");
    }

    #[test]
    fn hysteresis_keeps_an_open_gate_open() {
        // Opened by a loud signal, then 1 dB under the threshold: stays open
        let s = Settings { ratio: RATIO_MAX, threshold: -40.0, hold_ms: 0.0, ..Settings::default() };
        let mut e = Engine::new(SR, true);
        let out = run(&mut e, &s, 48_000, |i| sine(1000.0, amp(if i < 12_000 { -20.0 } else { -41.0 }), i), |_| None);
        assert!((db(out) + 41.0).abs() < 0.3, "{}", db(out));
        // Starting closed at the same level, it stays closed
        let mut e = Engine::new(SR, true);
        let out = run(&mut e, &s, 48_000, |i| sine(1000.0, amp(-41.0), i), |_| None);
        assert!(db(out) < -60.0);
    }

    #[test]
    fn hold_keeps_the_gate_open_after_the_signal_drops() {
        let s = Settings { ratio: RATIO_MAX, threshold: -40.0, hold_ms: 200.0, release_ms: 5.0, ..Settings::default() };
        let mut e = Engine::new(SR, true);
        let mut out = Vec::new();
        for k in 0..(0.6 * SR) as usize / 32 {
            e.set(&s);
            for j in 0..32 {
                let i = k * 32 + j;
                let x = sine(1000.0, amp(if i < 4800 { -20.0 } else { -70.0 }), i);
                out.push(e.process([x, x], None)[0]);
            }
        }
        let peak = |a: f32, b: f32| out[(a * SR) as usize..(b * SR) as usize].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((db(peak(0.15, 0.25)) + 70.0).abs() < 1.0, "held open: {}", db(peak(0.15, 0.25)));
        assert!(db(peak(0.45, 0.6)) < -100.0, "closed after the hold");
    }

    #[test]
    fn lookahead_opens_before_the_transient() {
        let first = |la: bool| {
            let s = Settings { ratio: RATIO_MAX, threshold: -40.0, attack_ms: 1.0, lookahead_ms: 5.0, ..Settings::default() };
            let mut e = Engine::new(SR, true);
            let latency = e.configure(0, la);
            let mut first = 0.0f32;
            for k in 0..9600 / 32 {
                e.set(&s);
                for j in 0..32 {
                    let i = k * 32 + j;
                    let x = if i >= 4800 { sine(1000.0, 0.5, i) } else { 0.0 };
                    let y = e.process([x, x], None)[0];
                    if i >= 4800 + latency && i < 4800 + latency + 24 {
                        first = first.max(y.abs());
                    }
                }
            }
            first
        };
        assert!(first(true) > 2.0 * first(false), "{} vs {}", first(true), first(false));
    }

    #[test]
    fn upward_and_ducking_styles() {
        let s = Settings { style: Style::Upward, threshold: -20.0, ratio: 1.5, range: 40.0, ..Settings::default() };
        let out = steady(&s, -10.0);
        assert!((out + 5.0).abs() < 0.7, "upward: {out}");

        // Ducking on an external side chain
        let s = Settings { style: Style::Ducking, threshold: -30.0, ratio: RATIO_MAX, range: 12.0, expert: true, external: true, ..Settings::default() };
        let mut e = Engine::new(SR, true);
        let loud_sc = run(&mut e, &s, 48_000, |i| sine(1000.0, 0.1, i), |i| Some([sine(300.0, 0.3, i); 2]));
        assert!((db(loud_sc) - (db(0.1) - 12.0)).abs() < 0.5, "ducked: {}", db(loud_sc));
        let mut e = Engine::new(SR, true);
        let quiet_sc = run(&mut e, &s, 48_000, |i| sine(1000.0, 0.1, i), |_| Some([0.0; 2]));
        assert!((db(quiet_sc) - db(0.1)).abs() < 0.1);
    }

    #[test]
    fn side_chain_filter_midi_and_dry() {
        // A high-passed side chain ignores the low note, so the gate stays closed
        let mut s = Settings { ratio: RATIO_MAX, threshold: -40.0, expert: true, hp: Some(2000.0), ..Settings::default() };
        let mut e = Engine::new(SR, true);
        let out = run(&mut e, &s, 48_000, |i| sine(100.0, 0.3, i), |_| None);
        assert!(db(out) < -30.0, "{}", db(out));

        // A held MIDI note opens it
        s.midi_on = true;
        let mut e = Engine::new(SR, true);
        let out = run(&mut e, &s, 48_000, |i| sine(100.0, 0.3, i), |_| None);
        assert!((db(out) - db(0.3)).abs() < 0.2);

        // Dry signal mixed in under a closed gate
        let s = Settings { ratio: RATIO_MAX, threshold: -10.0, expert: true, dry_db: Some(-6.0), ..Settings::default() };
        let mut e = Engine::new(SR, true);
        let out = run(&mut e, &s, 48_000, |i| sine(1000.0, 0.1, i), |_| None);
        assert!((db(out) - (db(0.1) - 6.0)).abs() < 0.3, "{}", db(out));
    }

    #[test]
    fn oversampling_keeps_alignment() {
        let s = Settings { threshold: -80.0, ..Settings::default() };
        let mut e = Engine::new(SR, true);
        let latency = e.configure(2, true);
        let input: Vec<f32> = (0..8000).map(|i| sine(997.0, 0.5, i)).collect();
        let mut out = Vec::new();
        for chunk in input.chunks(32) {
            e.set(&s);
            out.extend(chunk.iter().map(|&x| e.process([x, x], None)[0]));
        }
        let err = (4000..input.len()).map(|i| (out[i] - input[i - latency]).abs()).fold(0.0f32, f32::max);
        assert!(err < 0.01, "{err}");
    }
}
