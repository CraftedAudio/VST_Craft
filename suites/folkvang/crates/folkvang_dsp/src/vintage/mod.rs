//! A multi-mode "vintage" algorithmic reverb with era coloration.
//!
//! Signal flow of the wet path:
//!
//! ```text
//! input -> pre-delay -> color in (band-limit, quantize) -> tilt -> early diffusion
//!       -> onset (Attack) -> late network (+ early reflections) -> color out (aperture,
//!       band-limit, quantize) -> high/low cut -> ducking -> wet
//! ```
//!
//! Changing mode or color crossfades between two cores, so it never clicks: the new core
//! starts filling while the old one's tail fades out.

pub mod color;
pub mod early;
pub mod modes;
pub mod network;
pub mod nonlin;

use crate::blocks::{Allpass, Delay, OnePole};
use color::{Color, ColorFilter, ColorSettings};
use craft_dsp::filter::Svf;
use early::EarlyReflections;
use modes::{size_scale, Early, Kind, ModeDef, MODES};
use network::{NetSettings, Network};
use nonlin::Nonlinear;
use std::f32::consts::FRAC_PI_2;

pub const MAX_PREDELAY_MS: f32 = 500.0;

/// Wet level for steady noise at the default settings, in every mode (the per-mode
/// `ModeDef::gain` trims bring each mode to -4 dB; this lifts them all to about +1 dB, in line
/// with the suite's other reverbs).
pub const WET_LEVEL_DB: f32 = 1.0;
const WET_LIFT: f32 = 1.778_279_4; // +5 dB

/// Every setting of the reverb, in plain units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub mode: usize,
    pub color: Color,
    pub predelay_ms: f32,
    pub decay_s: f32,
    /// 0..1
    pub size: f32,
    /// 0..1
    pub attack: f32,
    /// 0..1
    pub early_diffusion: f32,
    /// 0..1
    pub late_diffusion: f32,
    pub bass_mult: f32,
    pub bass_freq: f32,
    /// <= 0 dB
    pub high_shelf_db: f32,
    pub high_freq: f32,
    pub mod_rate: f32,
    /// 0..1
    pub mod_depth: f32,
    pub high_cut: f32,
    pub low_cut: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: 0,
            color: Color::Now,
            predelay_ms: 20.0,
            decay_s: 2.0,
            size: 0.5,
            attack: 0.5,
            early_diffusion: 0.7,
            late_diffusion: 0.7,
            bass_mult: 1.0,
            bass_freq: 500.0,
            high_shelf_db: -6.0,
            high_freq: 4000.0,
            mod_rate: 0.8,
            mod_depth: 0.4,
            high_cut: 10_000.0,
            low_cut: 40.0,
        }
    }
}

/// The decay times (s) of the low band, the mids and the highs.
pub fn decay_times(s: &Settings, def: &ModeDef) -> (f32, f32, f32) {
    let mid = s.decay_s.max(0.05);
    let high = mid * 10f32.powf((s.high_shelf_db + def.hf_db).min(0.0) / 30.0);
    (mid * s.bass_mult, mid, high)
}

/// The geometric middle of a mode's size range.
fn mid_scale(def: &ModeDef) -> f32 {
    (def.size_range.0 * def.size_range.1).sqrt()
}

/// How long the Attack onset window is, in seconds.
pub fn onset_seconds(s: &Settings, def: &ModeDef) -> f32 {
    let scale = size_scale(def, s.size) / mid_scale(def);
    def.onset_ms / 1000.0 * s.attack.clamp(0.0, 1.0).powf(1.5) * scale.sqrt()
}

/// Early diffuser lengths in ms (left, right).
const DIFF_MS: [[f32; 6]; 2] = [[1.17, 1.73, 2.53, 3.71, 5.09, 7.43], [1.29, 1.91, 2.77, 3.97, 5.53, 7.97]];
const DIFF_MAX_SCALE: f32 = 1.8;

const ONSET_TAPS: usize = 12;
const ONSET_MAX_S: f32 = 0.75;

/// Spreads the input over the Attack window: front-heavy taps give an immediate onset, flat
/// taps an even build-up, rising taps a slow swell.
struct Onset {
    lines: [Delay; 2],
    frac: [[f32; ONSET_TAPS]; 2],
    w: [f32; ONSET_TAPS],
    window: f32,
    target: f32,
    glide: f32,
    sample_rate: f32,
}

impl Onset {
    fn new(sample_rate: f32) -> Self {
        let mut rng = crate::blocks::Rng::new(0x1b87_3593);
        let mut frac = [[0.0; ONSET_TAPS]; 2];
        for row in &mut frac {
            for (k, f) in row.iter_mut().enumerate() {
                *f = if k == 0 { 0.0 } else { ((k as f32 + 0.4 * rng.bipolar()) / (ONSET_TAPS - 1) as f32).min(1.0) };
            }
        }
        Self {
            lines: [Delay::new((ONSET_MAX_S * sample_rate) as usize + 8), Delay::new((ONSET_MAX_S * sample_rate) as usize + 8)],
            frac,
            w: [0.0; ONSET_TAPS],
            window: 0.0,
            target: 0.0,
            glide: 1.0 - (-1.0 / (0.05 * sample_rate)).exp(),
            sample_rate,
        }
    }

    fn reset(&mut self) {
        self.lines.iter_mut().for_each(Delay::reset);
        self.window = self.target;
    }

    fn update(&mut self, seconds: f32, attack: f32) {
        self.target = (seconds.min(ONSET_MAX_S - 0.01) * self.sample_rate).max(0.0);
        let k = -7.0 + 10.5 * attack.clamp(0.0, 1.0);
        let mut sum = 0.0;
        let mut energy = 0.0;
        for (j, w) in self.w.iter_mut().enumerate() {
            *w = (k * (j as f32 + 0.5) / ONSET_TAPS as f32).exp();
            sum += *w;
            energy += *w * *w;
        }
        // Taps close together add up coherently, spread-out taps (after diffusion) by energy
        let c = (seconds * 1000.0 / 15.0).clamp(0.0, 1.0);
        let norm = 1.0 / (sum.powf(1.0 - c) * energy.sqrt().powf(c));
        self.w.iter_mut().for_each(|w| *w *= norm);
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.window += (self.target - self.window) * self.glide;
        let mut out = [0.0; 2];
        for c in 0..2 {
            self.lines[c].push(x[c]);
            let line = &self.lines[c];
            out[c] = self.w.iter().zip(&self.frac[c]).map(|(w, f)| w * line.tap_lin(1.0 + f * self.window)).sum();
        }
        out
    }
}

/// One complete reverb for one mode and color.
struct Core {
    sample_rate: f32,
    mode: usize,
    color: Color,
    def: ModeDef,
    cin: ColorFilter,
    cout: ColorFilter,
    tilt: [OnePole; 2],
    tilt_gain: f32,
    diff: [[Allpass; 6]; 2],
    diff_len: [[f32; 6]; 2],
    diff_g: f32,
    onset: Onset,
    er: EarlyReflections,
    er_gain: f32,
    late_gain: f32,
    net: Network,
    nonlin: Nonlinear,
    er_rate: f32,
    er_amount: f32,
}

impl Core {
    fn new(sample_rate: f32) -> Self {
        let ms = |v: f32| (v * DIFF_MAX_SCALE / 1000.0 * sample_rate) as usize + 8;
        let mut tilt = [OnePole::default(); 2];
        tilt.iter_mut().for_each(|t| t.set(3_000.0, sample_rate));
        Self {
            sample_rate,
            mode: usize::MAX,
            color: Color::Now,
            def: MODES[0],
            cin: ColorFilter::new(),
            cout: ColorFilter::new(),
            tilt,
            tilt_gain: 1.0,
            diff: std::array::from_fn(|c| std::array::from_fn(|k| Allpass::new(ms(DIFF_MS[c][k])))),
            diff_len: [[1.0; 6]; 2],
            diff_g: 0.0,
            onset: Onset::new(sample_rate),
            er: EarlyReflections::new(sample_rate),
            er_gain: 0.0,
            late_gain: 1.0,
            net: Network::new(sample_rate),
            nonlin: Nonlinear::new(sample_rate),
            er_rate: 0.5,
            er_amount: 0.0,
        }
    }

    /// Switches to a mode and color and clears everything that mode uses.
    fn configure(&mut self, mode: usize, color: Color) {
        self.mode = mode.min(MODES.len() - 1);
        self.color = color;
        self.def = MODES[self.mode];
        let cs = ColorSettings::new(color, &self.def);
        self.cin.configure(&cs, false, self.sample_rate);
        self.cout.configure(&cs, true, self.sample_rate);
        self.tilt.iter_mut().for_each(OnePole::reset);
        self.tilt_gain = 10f32.powf(self.def.tilt_db / 20.0);
        self.diff.iter_mut().flatten().for_each(Allpass::reset);
        if self.def.kind == Kind::Nonlinear {
            self.nonlin.reset();
        } else {
            self.net.reset();
            self.onset.reset();
            self.er.configure(self.def.early);
        }
    }

    fn update(&mut self, s: &Settings) {
        let def = self.def;
        let sr = self.sample_rate;
        let scale = size_scale(&def, s.size);
        let cs = ColorSettings::new(self.color, &def);

        let diff_scale = (scale / mid_scale(&def)).sqrt().clamp(0.5, DIFF_MAX_SCALE);
        self.diff_g = s.early_diffusion.clamp(0.0, 1.0) * def.early_max;
        for c in 0..2 {
            for k in 0..6 {
                self.diff_len[c][k] = (DIFF_MS[c][k] * diff_scale / 1000.0 * sr).clamp(1.0, self.diff[c][k].max_len() - 1.0);
            }
        }

        if def.kind == Kind::Nonlinear {
            self.nonlin.update(scale, s.attack, s.late_diffusion.clamp(0.0, 1.0) * def.late_max);
            return;
        }

        let (t60_low, t60_mid, t60_high) = decay_times(s, &def);
        self.net.update(&NetSettings {
            kind: def.kind,
            scale,
            diffusion: s.late_diffusion.clamp(0.0, 1.0) * def.late_max,
            t60_low,
            t60_mid,
            t60_high,
            bass_freq: s.bass_freq,
            high_freq: s.high_freq,
            motion: def.motion,
            mod_rate: s.mod_rate * def.rate_mult,
            mod_depth: (s.mod_depth.clamp(0.0, 1.0) * def.mod_ms).min(network::MAX_MOD_MS) / 1000.0 * sr,
            mod_step: cs.mod_step,
            mod_hold: cs.mod_hold,
            mod_jitter: cs.mod_jitter,
            loop_step: cs.loop_step,
            saturation: def.saturation,
        });
        self.onset.update(onset_seconds(s, &def), s.attack);
        self.er.update(scale / mid_scale(&def));
        self.er_rate = s.mod_rate.clamp(0.05, 2.0);
        self.er_amount = s.mod_depth;
        if def.onset_ms <= 0.0 && def.early != Early::None {
            // Attack sets the early/late balance (equal power, both at unity in the middle)
            let a = s.attack.clamp(0.0, 1.0) * FRAC_PI_2;
            self.er_gain = def.er_level * (a.cos() * std::f32::consts::SQRT_2).min(1.0);
            self.late_gain = (a.sin() * std::f32::consts::SQRT_2).min(1.0);
        } else {
            self.er_gain = def.er_level;
            self.late_gain = 1.0;
        }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut x = self.cin.process(x);
        if self.tilt_gain != 1.0 {
            for c in 0..2 {
                let lo = self.tilt[c].process(x[c]);
                x[c] = lo + self.tilt_gain * (x[c] - lo);
            }
        }
        let stages = self.def.early_stages.min(6);
        let mut d = x;
        for c in 0..2 {
            for k in 0..stages {
                d[c] = self.diff[c][k].process(d[c], self.diff_len[c][k], self.diff_g);
            }
        }
        let y = if self.def.kind == Kind::Nonlinear {
            self.nonlin.process(d)
        } else {
            let o = if self.def.onset_ms > 0.0 { self.onset.process(d) } else { d };
            let er = self.er.process(x, self.er_rate, self.er_amount);
            let feed = self.def.er_feed;
            let t = self.net.process([o[0] + er[0] * feed, o[1] + er[1] * feed]);
            [t[0] * self.late_gain + er[0] * self.er_gain, t[1] * self.late_gain + er[1] * self.er_gain]
        };
        let y = self.cout.process(y);
        [y[0] * self.def.gain, y[1] * self.def.gain]
    }
}

/// The whole wet path.
pub struct Engine {
    sample_rate: f32,
    cores: [Core; 2],
    active: usize,
    fade: Option<f32>,
    fade_step: f32,
    pre: [Delay; 2],
    pre_len: f32,
    pre_target: f32,
    pre_glide: f32,
    hc: [Svf; 2],
    lc: [Svf; 2],
    duck_env: f32,
    duck_db: f32,
    settings: Settings,
    started: bool,
    /// The cores need their settings applied even if they didn't change.
    dirty: bool,
}

impl Engine {
    /// Allocates everything for `sample_rate`; call from the plugin's initialize.
    pub fn new(sample_rate: f32) -> Self {
        let pre_max = (MAX_PREDELAY_MS / 1000.0 * sample_rate) as usize + 8;
        let mut e = Self {
            sample_rate,
            cores: [Core::new(sample_rate), Core::new(sample_rate)],
            active: 0,
            fade: None,
            fade_step: 1.0 / (0.08 * sample_rate),
            pre: [Delay::new(pre_max), Delay::new(pre_max)],
            pre_len: 0.0,
            pre_target: 0.0,
            pre_glide: 1.0 - (-1.0 / (0.06 * sample_rate)).exp(),
            hc: [Svf::new(20_000.0, 0.707, sample_rate); 2],
            lc: [Svf::new(10.0, 0.707, sample_rate); 2],
            duck_env: 0.0,
            duck_db: 0.0,
            settings: Settings::default(),
            started: false,
            dirty: true,
        };
        let s = e.settings;
        e.cores[0].configure(s.mode, s.color);
        e.update(&s);
        e
    }

    /// Clears every tail (transport restart, reset).
    pub fn reset(&mut self) {
        let (mode, color) = (self.cores[self.active].mode, self.cores[self.active].color);
        self.fade = None;
        self.cores[self.active].configure(mode, color);
        self.pre.iter_mut().for_each(Delay::reset);
        self.hc.iter_mut().chain(&mut self.lc).for_each(Svf::reset);
        self.duck_env = 0.0;
        self.duck_db = 0.0;
        self.started = false;
        self.dirty = true;
        let s = self.settings;
        self.update(&s);
    }

    /// Applies new settings; call every few dozen samples.
    pub fn update(&mut self, s: &Settings) {
        let mut dirty = std::mem::take(&mut self.dirty) || *s != self.settings;
        self.settings = *s;
        let active = &self.cores[self.active];
        if self.fade.is_none() && (active.mode != s.mode || active.color != s.color) {
            if self.started {
                let other = 1 - self.active;
                self.cores[other].configure(s.mode, s.color);
                self.fade = Some(0.0);
            } else {
                // Nothing to fade from yet
                self.cores[self.active].configure(s.mode, s.color);
            }
            dirty = true;
        }
        if !dirty {
            return;
        }
        for core in &mut self.cores {
            if core.mode < MODES.len() {
                core.update(s);
            }
        }
        self.pre_target = (s.predelay_ms.clamp(0.0, MAX_PREDELAY_MS) / 1000.0 * self.sample_rate).min(self.pre[0].max_delay() - 2.0);
        if !self.started {
            self.pre_len = self.pre_target;
        }
        for f in &mut self.hc {
            f.set(s.high_cut, 0.707, self.sample_rate);
        }
        for f in &mut self.lc {
            f.set(s.low_cut, 0.707, self.sample_rate);
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Processes one stereo sample and returns the wet signal. `duck` (0..1) lowers the wet
    /// signal while the input plays, recovering over `duck_release` seconds.
    #[inline]
    pub fn process(&mut self, x: [f32; 2], duck: f32, duck_release: f32) -> [f32; 2] {
        self.started = true;
        self.pre_len += (self.pre_target - self.pre_len) * self.pre_glide;
        let mut p = [0.0; 2];
        for c in 0..2 {
            self.pre[c].push(x[c]);
            p[c] = self.pre[c].tap_lin(1.0 + self.pre_len);
        }
        let mut y = self.cores[self.active].process(p);
        if let Some(f) = self.fade {
            let other = 1 - self.active;
            let n = self.cores[other].process(p);
            let a = f * FRAC_PI_2;
            let (g_old, g_new) = (a.cos(), a.sin());
            for c in 0..2 {
                y[c] = y[c] * g_old + n[c] * g_new;
            }
            let f = f + self.fade_step;
            if f >= 1.0 {
                self.fade = None;
                self.active = other;
            } else {
                self.fade = Some(f);
            }
        }
        for c in 0..2 {
            y[c] = self.lc[c].highpass(self.hc[c].lowpass(y[c])) * WET_LIFT;
        }

        // Ducking: full from -50 dBFS up to 0 dBFS, up to 30 dB down at 100 %
        let peak = x[0].abs().max(x[1].abs());
        let attack = 1.0 - (-1.0 / (0.002 * self.sample_rate)).exp();
        let release = 1.0 - (-1.0 / (duck_release.max(0.01) * self.sample_rate)).exp();
        let k = if peak > self.duck_env { attack } else { release };
        self.duck_env += (peak - self.duck_env) * k;
        self.duck_db = 0.0;
        if duck > 1e-4 {
            let level = 20.0 * self.duck_env.max(1e-6).log10();
            let depth = ((level + 50.0) / 50.0).clamp(0.0, 1.0);
            self.duck_db = 30.0 * duck.clamp(0.0, 1.0) * depth;
            let g = 10f32.powf(-self.duck_db / 20.0);
            y[0] *= g;
            y[1] *= g;
        }
        y
    }

    /// How far the ducker lowered the latest wet sample, in dB (0 = not ducking).
    pub fn duck_reduction_db(&self) -> f32 {
        self.duck_db
    }

    /// The current input-to-reverb delay (pre-delay), in samples. The plugin has no latency.
    pub fn predelay_samples(&self) -> f32 {
        self.pre_len
    }
}

/// Equal-power dry/wet mix. Mix 0 returns the dry sample untouched; mix 1 has no dry at all.
#[inline]
pub fn mix(dry: f32, wet: f32, mix: f32) -> f32 {
    if mix <= 0.0 {
        dry
    } else if mix >= 1.0 {
        wet
    } else {
        let a = mix * FRAC_PI_2;
        dry * a.cos() + wet * a.sin()
    }
}

/// The reverb's envelope for the display: level in dB (0 = loudest) at `t` seconds after a
/// short sound, ignoring modulation and early reflection detail.
pub fn envelope_db(s: &Settings, t: f32) -> f32 {
    let def = &MODES[s.mode.min(MODES.len() - 1)];
    let pre = s.predelay_ms / 1000.0;
    let t = t - pre;
    if t < 0.0 {
        return -90.0;
    }
    if def.kind == Kind::Nonlinear {
        let len = size_scale(def, s.size);
        if t > len {
            return -90.0;
        }
        let k = -4.5 + 9.0 * s.attack.clamp(0.0, 1.0);
        let x = t / len;
        // exp(k x) normalized to its maximum, in dB
        let db = 20.0 * (k * x - k.max(0.0)) / std::f32::consts::LN_10;
        let fade_in = (x / 0.03).min(1.0);
        return db + 20.0 * fade_in.max(1e-4).log10();
    }
    let decay = -60.0 * t / s.decay_s.max(0.05);
    if def.onset_ms <= 0.0 {
        // Early reflections, then the tail
        let a = s.attack.clamp(0.0, 1.0);
        let er_span = 0.09 * size_scale(def, s.size) / mid_scale(def);
        let er = if t < er_span { 0.0 } else { -90.0 };
        let late_rise = (t / (er_span * 0.6 + 0.005)).min(1.0);
        let late = decay - 6.0 * (1.0 - a) + 20.0 * late_rise.max(1e-4).log10();
        let er = er - 12.0 * a;
        return late.max(er);
    }
    let w = onset_seconds(s, def).max(0.004);
    let k = -7.0 + 10.5 * s.attack.clamp(0.0, 1.0);
    // Energy arriving through the onset window: the integral of exp(k x)
    let x = (t / w).min(1.0);
    let build = if k.abs() < 1e-3 { x } else { ((k * x).exp() - 1.0) / ((k).exp() - 1.0) };
    decay + 10.0 * build.max(1e-6).log10()
}

/// How much time the display should show for these settings, in seconds.
pub fn envelope_span(s: &Settings) -> f32 {
    let def = &MODES[s.mode.min(MODES.len() - 1)];
    let pre = s.predelay_ms / 1000.0;
    let body = if def.kind == Kind::Nonlinear { size_scale(def, s.size) * 1.25 } else { s.decay_s.min(20.0) * 1.1 + onset_seconds(s, def) };
    (pre + body).max(0.1)
}

#[cfg(test)]
mod tests;
