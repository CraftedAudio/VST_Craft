//! The de-essing engine, independent of the plugin API so it can be tested directly.

use crate::params::{FILTER_MAX, MAX_LOOKAHEAD_MS, THRESHOLD_MIN};
use craft_dsp::dsp::{time_coef, DelayLine};
use craft_dsp::filter::{design_band, shelf, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};

const MAX_OS_FACTOR: usize = 4;
/// Order of the split band shelf (24 dB/oct).
const SPLIT_ORDER: usize = 4;
/// The split shelf sits a little below the high-pass frequency, so the reduction is complete
/// where the sibilance is.
const SPLIT_RATIO: f64 = 0.8;

/// The user's settings, in plain units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub threshold: f32,
    pub range: f32,
    pub single_vocal: bool,
    pub hp: f32,
    pub lp: f32,
    pub split: bool,
    pub external: bool,
    pub audition_trigger: bool,
    pub audition_sidechain: bool,
    /// Stereo link, 0..2 (100% = 1).
    pub link: f32,
    pub link_side: bool,
    pub lookahead_ms: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            threshold: -30.0,
            range: 6.0,
            single_vocal: true,
            hp: 6000.0,
            lp: FILTER_MAX,
            split: false,
            external: false,
            audition_trigger: false,
            audition_sidechain: false,
            link: 1.0,
            link_side: false,
            lookahead_ms: 5.0,
        }
    }
}

/// Gain reduction in dB (positive) for a trigger level. Range limits it smoothly: the reduction
/// follows the overshoot at first and approaches Range for large overshoots.
pub fn reduction(level: f32, threshold: f32, range: f32) -> f32 {
    if range <= 0.0 || level < -100.0 {
        return 0.0;
    }
    let over = if threshold <= THRESHOLD_MIN + 0.05 { 200.0 } else { level - threshold };
    if over <= 0.0 {
        0.0
    } else {
        range * (1.0 - (-over / range).exp())
    }
}

/// Single Vocal detection: how sibilant a sound is, from how much of its energy lies in the
/// trigger band. Sibilants have most of their energy there; vowels only weak upper harmonics.
pub fn sibilance(trigger_db: f32, full_db: f32) -> f32 {
    if trigger_db < -70.0 {
        return 0.0;
    }
    let t = ((trigger_db - full_db + 15.0) / 12.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Meters {
    /// Largest gain reduction in dB (positive).
    pub reduction_db: f32,
    /// Highest trigger level in dB.
    pub detector_db: f32,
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

    settings: Settings,
    built_filter: (f32, f32),
    trigger_sos: Sos,
    trigger_state: [[BiquadState; MAX_SECTIONS]; 2],
    attack: f32,
    release: f32,
    /// Release of the level envelopes (fast, so a sibilant's trigger ends with it).
    env_release: f32,
    split_k: f64,
    /// Peak envelopes of the trigger signal and of the full source: L, R, M, S.
    env_trigger: [f32; 4],
    env_full: [f32; 4],
    /// Smoothed gain reduction per processing channel (dB, positive).
    gain: [f32; 2],
    gain_line: [DelayLine; 2],
    shelf_sos: [Sos; 2],
    shelf_state: [[BiquadState; MAX_SECTIONS]; 2],
    designed: [f32; 2],
    mid_side: bool,

    meters: Meters,
    /// The most recent trigger signal sample (mono), for the side chain analyzer.
    pub trigger_out: f32,
}

impl Engine {
    pub fn new(sample_rate: f32, stereo: bool) -> Self {
        let max_lookahead = (MAX_LOOKAHEAD_MS / 1000.0 * sample_rate).round() as usize;
        let os_cap = (max_lookahead + 1) * MAX_OS_FACTOR;
        let dry_cap = max_lookahead + latency_for_stages(2) + 1;
        let mut engine = Self {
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
            settings: Settings::default(),
            built_filter: (0.0, 0.0),
            trigger_sos: Sos::identity(),
            trigger_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            attack: 1.0,
            release: 0.0,
            env_release: 0.0,
            split_k: 1.0,
            env_trigger: [0.0; 4],
            env_full: [0.0; 4],
            gain: [0.0; 2],
            gain_line: [DelayLine::new(os_cap), DelayLine::new(os_cap)],
            shelf_sos: [Sos::identity(); 2],
            shelf_state: [[BiquadState::default(); MAX_SECTIONS]; 2],
            designed: [f32::NAN; 2],
            mid_side: false,
            meters: Meters {
                reduction_db: 0.0,
                detector_db: -150.0,
            },
            trigger_out: 0.0,
        };
        engine.apply_latency();
        engine.set(&Settings::default());
        engine
    }

    fn os_rate(&self) -> f64 {
        self.sample_rate as f64 * (1 << self.os_stages) as f64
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
                self.built_filter = (0.0, 0.0);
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
        for d in self.audio_delay.iter_mut().chain(self.dry_delay.iter_mut()).chain(self.gain_line.iter_mut()) {
            d.reset();
        }
        self.trigger_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.shelf_state = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.designed = [f32::NAN; 2];
        self.env_trigger = [0.0; 4];
        self.env_full = [0.0; 4];
        self.gain = [0.0; 2];
    }

    /// Takes the per-block settings.
    pub fn set(&mut self, s: &Settings) {
        let rate = self.os_rate();
        let lp = s.lp.max(s.hp);
        if self.built_filter != (s.hp, lp) {
            self.built_filter = (s.hp, lp);
            let mut sos = Sos::identity();
            let mut part = Sos::identity();
            let mut add = |shape: Shape, freq: f32| {
                design_band(
                    &BandDesign {
                        shape,
                        freq: freq as f64,
                        gain_db: 0.0,
                        q: 1.0,
                        slope_db: 24.0,
                    },
                    rate,
                    &mut part,
                );
                part.sections().iter().for_each(|b| sos.push(*b));
            };
            add(Shape::LowCut, s.hp);
            if lp < FILTER_MAX * 0.99 {
                add(Shape::HighCut, lp);
            }
            self.trigger_sos = sos;
            self.split_k = shelf::prewarp(s.hp as f64 * SPLIT_RATIO, rate);
            self.designed = [f32::NAN; 2];
        }
        let lookahead = if self.lookahead_on { s.lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS) } else { 0.0 };
        // With lookahead the gain eases in over part of the lookahead time instead of jumping
        let attack_s = (lookahead / 1000.0 / 4.0).max(0.0002);
        self.attack = time_coef(attack_s as f64, rate) as f32;
        self.release = time_coef(0.030, rate) as f32;
        self.env_release = time_coef(0.008, rate) as f32;
        let la = (lookahead / 1000.0 * self.sample_rate).round() as usize;
        let delay = if self.lookahead_on {
            (self.max_lookahead - la.min(self.max_lookahead)) << self.os_stages
        } else {
            0
        };
        self.gain_line.iter_mut().for_each(|d| d.set_delay(delay));
        self.settings = *s;
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::replace(
            &mut self.meters,
            Meters {
                reduction_db: 0.0,
                detector_db: -150.0,
            },
        )
    }

    /// The input delayed by the plugin latency, for bypassing.
    #[inline]
    pub fn bypass_signal(&mut self, input: [f32; 2]) -> [f32; 2] {
        [self.dry_delay[0].process(input[0]), self.dry_delay[1].process(input[1])]
    }

    #[inline]
    pub fn process(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>) -> [f32; 2] {
        let channels = if self.stereo { 2 } else { 1 };
        let sc = sidechain.unwrap_or([0.0; 2]);
        if self.os_stages == 0 {
            return self.process_core(input, sc);
        }
        let factor = 1 << self.os_stages;
        let external = self.settings.external;
        let mut up = [[0.0f32; MAX_OS_FACTOR]; 2];
        let mut up_sc = [[0.0f32; MAX_OS_FACTOR]; 2];
        for c in 0..channels {
            up[c][..factor].copy_from_slice(self.os[c].upsample(input[c]));
            if external {
                up_sc[c][..factor].copy_from_slice(self.os_sc[c].upsample(sc[c]));
            }
        }
        for k in 0..factor {
            let y = self.process_core([up[0][k], up[1][k]], [up_sc[0][k], up_sc[1][k]]);
            for c in 0..channels {
                up[c][k] = y[c];
            }
        }
        let mut out = [0.0; 2];
        for c in 0..channels {
            self.os[c].upsample_buffer().copy_from_slice(&up[c][..factor]);
            out[c] = self.os[c].downsample();
            if external {
                let _ = self.os_sc[c].downsample();
            }
        }
        if channels == 1 {
            out[1] = out[0];
        }
        out
    }

    #[inline]
    fn process_core(&mut self, x: [f32; 2], sc: [f32; 2]) -> [f32; 2] {
        let s = self.settings;
        let channels = if self.stereo { 2 } else { 1 };

        // Trigger signal: the filtered side chain source
        let mut src = if s.external { sc } else { x };
        let mut trig = [0.0f32; 2];
        for c in 0..channels {
            trig[c] = self.trigger_sos.process(&mut self.trigger_state[c], src[c] as f64) as f32;
        }
        if !self.stereo {
            trig[1] = trig[0];
            src[1] = src[0];
        }

        // Envelopes: instant attack, short release
        let release = self.env_release;
        let follow = |env: &mut f32, v: f32| {
            let v = v.abs();
            *env = if v > *env { v } else { *env + (v - *env) * release };
        };
        let quad = |v: [f32; 2]| [v[0], v[1], 0.5 * (v[0] + v[1]), 0.5 * (v[0] - v[1])];
        for (env, v) in self.env_trigger.iter_mut().zip(quad(trig)) {
            follow(env, v);
        }
        for (env, v) in self.env_full.iter_mut().zip(quad(src)) {
            follow(env, v);
        }
        let db = |e: f32| 20.0 * (e + 1e-10).log10();
        let level = |k: usize| db(self.env_trigger[k]);
        let weight = |k: usize| if s.single_vocal { sibilance(level(k), db(self.env_full[k])) } else { 1.0 };
        let target = |lvl: f32, w: f32| reduction(lvl, s.threshold, s.range) * w;

        // Target reduction per processing channel, in L/R or M/S
        let (lvl0, lvl1) = (level(0), level(1));
        let loud = if lvl1 > lvl0 && self.stereo { 1 } else { 0 };
        let (linked_lvl, linked_w) = (level(loud), weight(loud));
        let (targets, mid_side) = if !self.stereo {
            ([target(lvl0, weight(0)), 0.0], false)
        } else if s.link <= 1.0 {
            let t = s.link;
            let per = |c: usize| {
                let lvl = level(c) + (linked_lvl - level(c)) * t;
                let w = weight(c) + (linked_w - weight(c)) * t;
                target(lvl, w)
            };
            ([per(0), per(1)], false)
        } else {
            let t = s.link - 1.0;
            let linked = target(linked_lvl, linked_w);
            if s.link_side {
                let side = target(level(3), weight(3));
                ([linked * (1.0 - t), linked + (side - linked) * t], true)
            } else {
                let mid = target(level(2), weight(2));
                ([linked + (mid - linked) * t, linked * (1.0 - t)], true)
            }
        };
        self.meters.detector_db = self.meters.detector_db.max(linked_lvl);

        let mut g = [0.0f32; 2];
        for c in 0..2 {
            let cur = &mut self.gain[c];
            let coef = if targets[c] > *cur { self.attack } else { self.release };
            *cur += (targets[c] - *cur) * coef;
            g[c] = self.gain_line[c].process(*cur);
        }
        let shown = if self.stereo { g[0].max(g[1]) } else { g[0] };
        self.meters.reduction_db = self.meters.reduction_db.max(shown);

        // Audio
        let mut xd = [0.0f64; 2];
        for c in 0..channels {
            xd[c] = self.audio_delay[c].process(x[c]) as f64;
        }
        if mid_side != self.mid_side {
            self.mid_side = mid_side;
            self.designed = [f32::NAN; 2];
        }
        let (a, b) = if mid_side { (0.5 * (xd[0] + xd[1]), 0.5 * (xd[0] - xd[1])) } else { (xd[0], xd[1]) };
        let mut ab = [a, b];
        for c in 0..channels {
            ab[c] = if s.split {
                if self.designed[c].is_nan() || (g[c] - self.designed[c]).abs() >= 0.02 {
                    self.shelf_sos[c].clear();
                    if g[c] > 1e-4 {
                        let gain = 10f64.powf(-g[c] as f64 / 20.0);
                        shelf::push_high_shelf(&mut self.shelf_sos[c], self.split_k, SPLIT_ORDER, gain);
                    }
                    if self.designed[c].is_nan() || self.designed[c] <= 1e-4 {
                        self.shelf_state[c] = [BiquadState::default(); MAX_SECTIONS];
                    }
                    self.designed[c] = g[c];
                }
                self.shelf_sos[c].process(&mut self.shelf_state[c], ab[c])
            } else {
                ab[c] * 10f64.powf(-g[c] as f64 / 20.0)
            };
        }
        let y = if mid_side { [ab[0] + ab[1], ab[0] - ab[1]] } else { ab };

        let trig_out = if mid_side {
            let (m, sd) = (0.5 * (trig[0] + trig[1]), 0.5 * (trig[0] - trig[1]));
            if s.link_side { [sd, -sd] } else { [m, m] }
        } else {
            trig
        };
        self.trigger_out = if self.stereo { 0.5 * (trig_out[0] + trig_out[1]) } else { trig_out[0] };

        let mut out = [0.0f32; 2];
        for c in 0..channels {
            out[c] = if s.audition_sidechain {
                trig_out[c]
            } else if s.audition_trigger {
                (xd[c] - y[c]) as f32
            } else {
                y[c] as f32
            };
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

    const SR: f32 = 48_000.0;

    fn tone(freq: f32, amp: f32, i: usize) -> f32 {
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
        20.0 * x.max(1e-9).log10()
    }

    /// Runs `n` samples of `signal` and returns the second half of the output.
    fn run(e: &mut Engine, s: &Settings, n: usize, signal: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        for k in 0..n / 32 {
            e.set(s);
            for j in 0..32 {
                let x = signal(k * 32 + j);
                out.push(e.process([x, x], None)[0]);
            }
        }
        out.split_off(n / 2)
    }

    #[test]
    fn reduction_and_sibilance_curves() {
        assert_eq!(reduction(-40.0, -30.0, 6.0), 0.0);
        let small = reduction(-29.0, -30.0, 6.0);
        assert!(small > 0.8 && small < 1.0, "{small}");
        assert!((reduction(0.0, -30.0, 6.0) - 6.0).abs() < 0.05, "approaches the range");
        assert!((reduction(-50.0, THRESHOLD_MIN, 6.0) - 6.0).abs() < 1e-3, "-inf threshold: full range");
        assert_eq!(reduction(0.0, -30.0, 0.0), 0.0);
        assert_eq!(sibilance(-20.0, -21.0), 1.0);
        assert_eq!(sibilance(-40.0, -10.0), 0.0);
    }

    #[test]
    fn quiet_audio_passes_unchanged_after_the_latency() {
        for (os, lookahead) in [(0, false), (0, true), (2, true)] {
            let mut e = Engine::new(SR, true);
            let latency = e.configure(os, lookahead);
            let s = Settings { threshold: -10.0, ..Settings::default() };
            let input: Vec<f32> = (0..8000).map(|i| tone(997.0, 0.3, i) + tone(9000.0, 0.01, i)).collect();
            let mut out = Vec::new();
            for chunk in input.chunks(32) {
                e.set(&s);
                out.extend(chunk.iter().map(|&x| e.process([x, x], None)[0]));
            }
            let tol = if os == 0 { 1e-6 } else { 0.01 };
            let err = (4000..input.len()).map(|i| (out[i] - input[i - latency]).abs()).fold(0.0f32, f32::max);
            assert!(err < tol, "os {os} lookahead {lookahead}: {err}");
        }
    }

    #[test]
    fn allround_reduces_sibilant_frequencies_only() {
        let s = Settings {
            single_vocal: false,
            threshold: -30.0,
            range: 6.0,
            ..Settings::default()
        };
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        let high = run(&mut e, &s, 24_000, |i| tone(8000.0, 0.5, i));
        let reduced = db(level_at(&high, 8000.0)) - db(0.5);
        assert!(reduced < -5.0 && reduced > -6.5, "{reduced}");

        e.reset();
        let low = run(&mut e, &s, 24_000, |i| tone(1000.0, 0.5, i));
        assert!((db(level_at(&low, 1000.0)) - db(0.5)).abs() < 0.05);
    }

    #[test]
    fn single_vocal_ignores_bright_vowels() {
        let s = Settings {
            single_vocal: true,
            threshold: -40.0,
            range: 10.0,
            ..Settings::default()
        };
        // A sibilant: energy concentrated up high
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        let sib = run(&mut e, &s, 24_000, |i| tone(8000.0, 0.1, i));
        assert!(db(level_at(&sib, 8000.0)) - db(0.1) < -8.0);

        // A vowel with upper harmonics 26 dB below its body: left alone
        e.reset();
        let vowel = run(&mut e, &s, 24_000, |i| tone(500.0, 0.5, i) + tone(8000.0, 0.025, i));
        assert!((db(level_at(&vowel, 8000.0)) - db(0.025)).abs() < 0.5, "{}", db(level_at(&vowel, 8000.0)) - db(0.025));

        // Allround mode would have reduced it
        e.reset();
        let all = run(&mut e, &Settings { single_vocal: false, ..s }, 24_000, |i| tone(500.0, 0.5, i) + tone(8000.0, 0.025, i));
        assert!(db(level_at(&all, 8000.0)) - db(0.025) < -3.0);
    }

    #[test]
    fn split_band_leaves_low_frequencies_alone() {
        let base = Settings {
            single_vocal: false,
            threshold: -40.0,
            range: 12.0,
            ..Settings::default()
        };
        let mix = |i: usize| tone(400.0, 0.3, i) + tone(10_000.0, 0.3, i);
        for split in [false, true] {
            let mut e = Engine::new(SR, true);
            e.configure(0, false);
            let out = run(&mut e, &Settings { split, ..base }, 24_000, mix);
            let low = db(level_at(&out, 400.0)) - db(0.3);
            let high = db(level_at(&out, 10_000.0)) - db(0.3);
            assert!(high < -9.0, "split {split}: high {high}");
            if split {
                assert!(low.abs() < 0.2, "low {low}");
            } else {
                assert!((low - high).abs() < 0.2, "wide band: low {low} high {high}");
            }
        }
    }

    #[test]
    fn audition_modes() {
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        // Audition triggering: only the removed part, so silence when nothing is reduced
        let s = Settings { audition_trigger: true, threshold: 0.0, ..Settings::default() };
        let out = run(&mut e, &s, 9600, |i| tone(1000.0, 0.5, i));
        assert!(out.iter().all(|v| v.abs() < 1e-6));
        // Audition side chain: the high-passed trigger, so 1 kHz is gone and 9 kHz remains
        e.reset();
        let s = Settings { audition_sidechain: true, ..Settings::default() };
        let out = run(&mut e, &s, 24_000, |i| tone(1000.0, 0.5, i) + tone(9000.0, 0.5, i));
        assert!(db(level_at(&out, 1000.0)) < -50.0);
        assert!(db(level_at(&out, 9000.0)) > db(0.5) - 1.0);
    }
}
