//! The resonance suppressor: analysis, detection, filtering and the output section.
//!
//! The signal is measured with two windows at once, a long one for resolution in the lows and a
//! short one for speed in the highs. In the normal modes the audio is delayed so that it lines up
//! with the middle of the long window. In low latency mode it isn't delayed at all: the windows
//! are skewed toward the newest samples instead (asymmetric analysis windows, as in D. Mauler and
//! R. Martin, "A Low Delay, Variable Resolution, Perfect Reconstruction Spectral
//! Analysis-Synthesis System for Speech Enhancement", EUSIPCO 2007), and the cuts arrive later.

use crate::curve::{focus_gains, listen_design, DepthCurve, Node, NODES};
use crate::db_to_gain;
use crate::detect::{Detector, Frame, Shape, Tuning, MAX_CUT_DB};
use crate::fir::{rotate, Designer, History, VaryingFir};
use crate::grid::{band_hz, BandMap, Bands, BANDS};
use atomic_float::AtomicF32;
use craft_dsp::dsp::DelayLine;
use craft_dsp::filter::{design_band, Biquad, BiquadState, Sos, MAX_SECTIONS};
use craft_dsp::loudness::k_weighting;
use craft_dsp::pitch::Yin;
use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Sizes at 44.1 and 48 kHz; they scale with the sample rate.
const LONG: usize = 4096;
const SHORT: usize = 1024;
const TAPS: usize = 2048;
const MAX_HOP: usize = 256;
/// How far ahead of the audio the short window looks, for the attack.
const LOOK_AHEAD: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    #[default]
    Normal,
    High,
    Ultra,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub tuning: Tuning,
    pub depth: f32,
    pub mid_side: bool,
    /// 0..1.
    pub link: f32,
    /// -1 (left/mid) to 1 (right/side).
    pub focus: f32,
    pub max_cut: Option<f32>,
    pub wet_trim_db: f32,
    /// 0..1.
    pub mix: f32,
    pub out_db: f32,
    pub delta: bool,
    pub bypass: bool,
    pub quality: Quality,
    pub linear: bool,
    pub low_latency: bool,
    pub sidechain: bool,
    pub sidechain_listen: bool,
    pub nodes: [Node; NODES],
    pub listen: Option<usize>,
    /// Listening to a node plays what is removed there, not the sound itself.
    pub listen_delta: bool,
    /// 0..1.
    pub protect_harmonics: f32,
    pub protect_transients: f32,
    pub auto_gain: bool,
    /// Hold the learned curve instead of reacting.
    pub freeze: bool,
    /// Collect the average cuts; they are stored when this goes back to false.
    pub learn: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tuning: Tuning::default(),
            depth: 5.0,
            mid_side: false,
            link: 1.0,
            focus: 0.0,
            max_cut: None,
            wet_trim_db: 0.0,
            mix: 1.0,
            out_db: 0.0,
            delta: false,
            bypass: false,
            quality: Quality::Normal,
            linear: false,
            low_latency: false,
            sidechain: false,
            sidechain_listen: false,
            nodes: [Node::default(); NODES],
            listen: None,
            listen_delta: true,
            protect_harmonics: 0.0,
            protect_transients: 0.0,
            auto_gain: false,
            freeze: false,
            learn: false,
        }
    }
}

/// A learned set of cuts. Written by the audio thread or by loading a project, without locks.
pub struct FrozenCurve {
    pub cuts: [[AtomicF32; BANDS]; 2],
    /// The Depth setting the curve was learned at; Depth scales it from there.
    pub depth: AtomicF32,
    pub ready: AtomicBool,
}

impl Default for FrozenCurve {
    fn default() -> Self {
        Self { cuts: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(0.0))), depth: AtomicF32::new(5.0), ready: AtomicBool::new(false) }
    }
}

/// Moves toward its target in equal steps over 15 ms.
#[derive(Default, Clone, Copy)]
struct Ramp {
    at: f32,
    to: f32,
}

impl Ramp {
    #[inline]
    fn next(&mut self, step: f32) -> f32 {
        self.at += (self.to - self.at).clamp(-step, step);
        self.at
    }

    fn set(&mut self, on: bool) {
        self.to = on as u8 as f32;
    }
}

struct Window {
    size: usize,
    even: Vec<f32>,
    skewed: Vec<f32>,
    even_norm: f32,
    skewed_norm: f32,
    fft: Arc<dyn RealToComplex<f32>>,
    map: BandMap,
    time: Vec<f32>,
    spec: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Window {
    fn new(size: usize, sample_rate: f32) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size);
        // Raised cosines: symmetric, and one that peaks at 7/8 of its length
        let window = |peak: f32| -> Vec<f32> {
            (0..size)
                .map(|i| {
                    let x = (i as f32 + 0.5) / size as f32;
                    let d = if x < peak { (peak - x) / peak } else { (x - peak) / (1.0 - peak) };
                    0.5 + 0.5 * (PI * d).cos()
                })
                .collect()
        };
        let norm = |w: &[f32]| (2.0 / w.iter().sum::<f32>()).powi(2);
        let (even, skewed) = (window(0.5), window(0.875));
        Self {
            size,
            even_norm: norm(&even),
            skewed_norm: norm(&skewed),
            even,
            skewed,
            map: BandMap::new(size, sample_rate),
            time: vec![0.0; size],
            spec: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
        }
    }

    /// Band powers of `x`, or of a channel of the mid/side pair made from two inputs.
    fn measure(&mut self, a: &[f32], other: Option<(&[f32], usize)>, skewed: bool, out: &mut Bands) {
        let (w, norm) = if skewed { (&self.skewed, self.skewed_norm) } else { (&self.even, self.even_norm) };
        match other {
            None => {
                for ((t, x), w) in self.time.iter_mut().zip(a).zip(w) {
                    *t = x * w;
                }
            }
            Some((b, side)) => {
                for (((t, x), y), w) in self.time.iter_mut().zip(a).zip(b).zip(w) {
                    let (m, s) = rotate(*x, *y);
                    *t = w * if side == 1 { s } else { m };
                }
            }
        }
        let _ = self.fft.process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch);
        self.map.apply(&self.spec, norm, out);
    }
}

#[derive(Default, Clone, Copy)]
struct KMeter {
    states: [[BiquadState; 2]; 2],
    power: f64,
}

/// A node's listening filter.
#[derive(Default)]
struct Listen {
    node: Option<Node>,
    sos: Option<Sos>,
    states: [[BiquadState; MAX_SECTIONS]; 2],
}

pub struct Smoother {
    sample_rate: f32,
    scale: usize,
    long: Window,
    short: Window,
    /// Crossfade from the long to the short window, per band.
    blend: Bands,
    heard: [History; 2],
    curve: DepthCurve,
    shape: Shape,
    detectors: Box<[Detector; 2]>,
    designer: Designer,
    taps: Vec<f32>,
    firs: [VaryingFir; 2],
    applied: Box<[Bands; 2]>,
    dry: [DelayLine; 2],
    key: [DelayLine; 2],
    /// Aligns the filter's input with the analysis.
    pre: [DelayLine; 2],
    yin: Yin,
    pitch: Option<f32>,
    pitch_trust: f32,
    pos: usize,
    hop: usize,
    /// Settings that change latency, as the buffers are set up for.
    layout: (bool, bool),
    mid_side: bool,
    trim: f32,
    out: f32,
    mix: f32,
    bypass: Ramp,
    delta: Ramp,
    listening: Ramp,
    listening_delta: Ramp,
    key_listening: Ramp,
    listen: Listen,
    k_filter: [Biquad; 2],
    k_dry: KMeter,
    k_wet: KMeter,
    auto_gain: f32,
    learned: Box<[[f64; BANDS]; 2]>,
    learned_weight: f64,
    learning: bool,
    /// Counts processed hops, so the caller knows when there is something new to show.
    pub hops: u64,
}

impl Smoother {
    pub fn new(sample_rate: f32) -> Self {
        let scale = ((sample_rate / 50_000.0).ceil().max(1.0) as usize).next_power_of_two();
        let taps = TAPS * scale;
        let most = (TAPS / 2 + LONG / 2) * scale;
        let hz = |b| band_hz(b);
        let mut s = Self {
            sample_rate,
            scale,
            long: Window::new(LONG * scale, sample_rate),
            short: Window::new(SHORT * scale, sample_rate),
            blend: std::array::from_fn(|b| ((hz(b) / 1200.0).log2() / 1.6).clamp(0.0, 1.0)),
            heard: std::array::from_fn(|_| History::new(LONG * scale)),
            curve: DepthCurve::new(sample_rate as f64),
            shape: Shape::default(),
            detectors: Box::default(),
            designer: Designer::new(taps, sample_rate),
            taps: vec![0.0; taps],
            firs: std::array::from_fn(|_| VaryingFir::new(taps, MAX_HOP * scale)),
            applied: Box::new([[0.0; BANDS]; 2]),
            dry: std::array::from_fn(|_| DelayLine::new(most)),
            key: std::array::from_fn(|_| DelayLine::new(most)),
            pre: std::array::from_fn(|_| DelayLine::new(most)),
            yin: Yin::with_hop(sample_rate, 60.0, 1200.0, Some(MAX_HOP * scale)),
            pitch: None,
            pitch_trust: 0.0,
            pos: 0,
            hop: MAX_HOP * scale,
            layout: (false, false),
            mid_side: false,
            trim: 1.0,
            out: 1.0,
            mix: 1.0,
            bypass: Ramp::default(),
            delta: Ramp::default(),
            listening: Ramp::default(),
            listening_delta: Ramp::default(),
            key_listening: Ramp::default(),
            listen: Listen::default(),
            k_filter: k_weighting(sample_rate as f64),
            k_dry: KMeter::default(),
            k_wet: KMeter::default(),
            auto_gain: 1.0,
            learned: Box::new([[0.0; BANDS]; 2]),
            learned_weight: 0.0,
            learning: false,
            hops: 0,
        };
        s.reset(&Settings::default());
        s
    }

    fn layout(s: &Settings) -> (bool, bool) {
        (s.low_latency, s.linear && !s.low_latency)
    }

    /// The delay these settings cause, in samples.
    pub fn latency(&self, s: &Settings) -> usize {
        let (low, linear) = Self::layout(s);
        self.scale * (if low { 0 } else { LONG / 2 } + if linear { TAPS / 2 } else { 0 })
    }

    /// Clears all signal state and jumps to the given settings.
    pub fn reset(&mut self, s: &Settings) {
        self.layout = Self::layout(s);
        let total = self.latency(s);
        let filter = if self.layout.1 { TAPS / 2 * self.scale } else { 0 };
        for h in &mut self.heard {
            h.clear();
        }
        for (d, delay) in self.dry.iter_mut().zip([total; 2]).chain(self.key.iter_mut().zip([total; 2])).chain(self.pre.iter_mut().zip([total - filter; 2])) {
            d.reset();
            d.set_delay(delay);
        }
        for f in &mut self.firs {
            f.reset(filter);
        }
        for d in self.detectors.iter_mut() {
            *d = Detector::default();
        }
        for a in self.applied.iter_mut() {
            a.fill(0.0);
        }
        self.yin.reset();
        self.pitch = None;
        self.pitch_trust = 0.0;
        self.pos = 0;
        self.mid_side = s.mid_side;
        (self.k_dry, self.k_wet, self.auto_gain) = (KMeter::default(), KMeter::default(), 1.0);
        (self.trim, self.out, self.mix) = (db_to_gain(s.wet_trim_db), db_to_gain(s.out_db), s.mix);
        self.set_ramps(s);
        for r in [&mut self.bypass, &mut self.delta, &mut self.listening, &mut self.listening_delta, &mut self.key_listening] {
            r.at = r.to;
        }
        self.listen = Listen::default();
    }

    fn set_ramps(&mut self, s: &Settings) {
        self.bypass.set(s.bypass);
        self.delta.set(s.delta);
        self.listening.set(s.listen.is_some_and(|i| i < NODES));
        self.listening_delta.set(s.listen_delta);
        self.key_listening.set(s.sidechain && s.sidechain_listen);
    }

    /// Processes audio in place; `right` is None for mono. `key` is the side chain, if connected.
    /// Never allocates.
    pub fn process(&mut self, left: &mut [f32], mut right: Option<&mut [f32]>, key: Option<[&[f32]; 2]>, s: &Settings, frozen: &FrozenCurve) {
        if Self::layout(s) != self.layout {
            self.reset(s);
        }
        self.set_ramps(s);
        self.follow_listen(s);
        let stereo = right.is_some();
        let step = 1.0 / (0.015 * self.sample_rate);
        let glide = 1.0 - (-1.0 / (0.02 * self.sample_rate)).exp();
        let (trim_to, out_to) = (db_to_gain(s.wet_trim_db), db_to_gain(s.out_db));
        let k_step = 1.0 - (-1.0 / (0.8 * self.sample_rate as f64)).exp();
        let use_key = s.sidechain && key.is_some();
        for i in 0..left.len() {
            if self.pos == 0 {
                self.hop(s, stereo, frozen);
            }
            self.pos += 1;
            if self.pos == self.hop {
                self.pos = 0;
            }
            let l = left[i];
            let r = right.as_ref().map_or(l, |r| r[i]);
            let k = key.map_or([0.0; 2], |k| [k[0][i], k[1][i]]);
            let heard = if use_key { k } else { [l, r] };
            self.heard[0].push(heard[0]);
            self.heard[1].push(heard[1]);
            if s.protect_harmonics > 0.0 {
                if let Some(d) = self.yin.push(0.5 * (heard[0] + heard[1])) {
                    if let Some(f) = d.freq {
                        self.pitch = Some(f);
                    }
                    self.pitch_trust = if d.freq.is_some() { ((d.clarity - 0.6) / 0.25).clamp(0.0, 1.0) } else { 0.0 };
                }
            }

            let dry = [self.dry[0].process(l), self.dry[1].process(r)];
            let key_out = [self.key[0].process(k[0]), self.key[1].process(k[1])];
            let mut x = [self.pre[0].process(l), self.pre[1].process(r)];
            if stereo && self.mid_side {
                (x[0], x[1]) = rotate(x[0], x[1]);
            }
            let mut wet = [self.firs[0].process(x[0]), 0.0];
            if stereo {
                wet[1] = self.firs[1].process(x[1]);
                if self.mid_side {
                    (wet[0], wet[1]) = rotate(wet[0], wet[1]);
                }
            } else {
                wet[1] = wet[0];
            }

            self.trim += (trim_to - self.trim) * glide;
            self.out += (out_to - self.out) * glide;
            self.mix += (s.mix - self.mix) * glide;
            let (bypass, delta) = (self.bypass.next(step), self.delta.next(step));
            let (listen, listen_delta) = (self.listening.next(step), self.listening_delta.next(step));
            let key_listen = self.key_listening.next(step);
            if s.auto_gain {
                for (m, v) in [(&mut self.k_dry, &dry), (&mut self.k_wet, &wet)] {
                    let mut p = 0.0;
                    for (st, x) in m.states.iter_mut().zip(v) {
                        let y = st[0].process(&self.k_filter[0], *x as f64);
                        p += st[1].process(&self.k_filter[1], y).powi(2);
                    }
                    m.power += (p - m.power) * k_step;
                }
            }
            let gain = self.trim * self.auto_gain;
            let mut y = [0.0; 2];
            for c in 0..2 {
                let removed = (dry[c] - wet[c]) * self.mix;
                let mixed = dry[c] + (wet[c] * gain - dry[c]) * self.mix;
                let mut v = (mixed + (removed - mixed) * delta) * self.out;
                if listen > 0.0 {
                    let source = dry[c] + (removed - dry[c]) * listen_delta;
                    let solo = self.listen.sos.as_ref().map_or(0.0, |sos| sos.process(&mut self.listen.states[c], source as f64) as f32);
                    v += (solo * self.out - v) * listen;
                }
                v += (key_out[c] - v) * key_listen;
                y[c] = v + (dry[c] - v) * bypass;
            }
            left[i] = y[0];
            if let Some(r) = right.as_mut() {
                r[i] = y[1];
            }
        }
    }

    fn follow_listen(&mut self, s: &Settings) {
        let Some(n) = s.listen.and_then(|i| s.nodes.get(i)) else { return };
        if self.listen.node != Some(*n) {
            self.listen.node = Some(*n);
            let mut sos = Sos::identity();
            design_band(&listen_design(n), self.sample_rate as f64, &mut sos);
            self.listen.sos = Some(sos);
            if self.listening.at == 0.0 {
                self.listen.states = [[BiquadState::default(); MAX_SECTIONS]; 2];
            }
        }
    }

    /// Measures the latest audio and prepares the filters for the next hop.
    fn hop(&mut self, s: &Settings, stereo: bool, frozen: &FrozenCurve) {
        self.hops += 1;
        let (low, linear) = self.layout;
        let quality = if low { Quality::Normal } else { s.quality };
        self.hop = self.scale * MAX_HOP / match quality {
            Quality::Normal => 1,
            Quality::High => 2,
            Quality::Ultra => 4,
        };
        let hop_s = self.hop as f32 / self.sample_rate;
        let channels = if stereo { 2 } else { 1 };
        if s.mid_side != self.mid_side {
            self.mid_side = s.mid_side;
            if stereo {
                let [a, b] = &mut self.firs;
                History::rotate(a.input_mut(), b.input_mut());
                let [a, b] = &mut *self.detectors;
                Detector::merge(a, b);
            }
        }
        self.curve.update(&s.nodes);
        self.shape.update(&s.tuning, hop_s);

        // Power per band and channel
        let mut power = [[0.0; BANDS]; 2];
        let mut quick = [[0.0; BANDS]; 2];
        let ms = stereo && self.mid_side;
        let (long, short) = (self.long.size, self.short.size);
        // The end of the short window: centered a little ahead of the audio being filtered
        let end = if low { long } else { long / 2 + (LOOK_AHEAD + SHORT / 2) * self.scale };
        for c in 0..channels {
            let own = self.heard[c].all();
            let (a, b) = (self.heard[0].all(), self.heard[1].all());
            let mut p = [0.0; BANDS];
            if ms {
                self.long.measure(a, Some((b, c)), low, &mut p);
                self.short.measure(&a[end - short..end], Some((&b[end - short..end], c)), low, &mut quick[c]);
            } else {
                self.long.measure(own, None, low, &mut p);
                self.short.measure(&own[end - short..end], None, low, &mut quick[c]);
            }
            for b in 0..BANDS {
                power[c][b] = p[b] + (quick[c][b] - p[b]) * self.blend[b];
            }
        }
        if stereo && s.link > 0.0 {
            for v in [&mut power, &mut quick] {
                let [a, b] = v;
                for (x, y) in a.iter_mut().zip(b.iter_mut()) {
                    let m = 0.5 * (*x + *y);
                    *x += (m - *x) * s.link;
                    *y += (m - *y) * s.link;
                }
            }
        }

        let focus = if stereo { focus_gains(s.focus) } else { [1.0; 2] };
        let harmonics = self.pitch.map(|f| (f, s.protect_harmonics * self.pitch_trust));
        for c in 0..channels {
            let frame = Frame {
                power: &power[c],
                quick: &quick[c],
                depth: s.depth,
                curve: &self.curve.db[c],
                amount: focus[c],
                harmonics,
                transients: s.protect_transients,
                hop_s,
            };
            self.detectors[c].process(&frame, &self.shape);
        }
        self.learn(s, channels, frozen);

        // Cuts, limits and filters
        let hold = s.freeze && frozen.ready.load(Ordering::Acquire);
        let hold_scale = s.depth / frozen.depth.load(Ordering::Relaxed).max(0.1);
        let mut designed = false;
        for c in 0..channels {
            let mut cut = self.detectors[c].cut;
            if hold {
                for (b, v) in cut.iter_mut().enumerate() {
                    let to = frozen.cuts[c][b].load(Ordering::Relaxed) * hold_scale;
                    // Glide there, so switching to the held curve doesn't jump
                    *v = self.applied[c][b] + (to - self.applied[c][b]) * (hop_s / 0.03).min(1.0);
                }
            }
            let most = s.max_cut.unwrap_or(MAX_CUT_DB).min(MAX_CUT_DB);
            for (v, limit) in cut.iter_mut().zip(&self.curve.limit[c]) {
                *v = v.min(most).min(*limit);
            }
            let same_as_first = c == 1 && cut == self.applied[0];
            let changed = cut.iter().zip(&self.applied[c]).any(|(a, b)| (a - b).abs() > 0.003);
            if !changed {
                self.firs[c].begin(self.hop, None);
                continue;
            }
            if !(same_as_first && designed) {
                self.designer.design(&cut, linear, &mut self.taps);
            }
            designed = true;
            self.applied[c] = cut;
            self.firs[c].begin(self.hop, Some(&self.taps));
        }

        let target = if s.auto_gain && self.k_wet.power > 1e-9 && self.k_dry.power > 1e-9 {
            ((self.k_dry.power / self.k_wet.power).sqrt() as f32).clamp(1.0, 4.0)
        } else if s.auto_gain {
            self.auto_gain
        } else {
            1.0
        };
        self.auto_gain += (target - self.auto_gain) * (hop_s / 0.1).min(1.0);
    }

    fn learn(&mut self, s: &Settings, channels: usize, frozen: &FrozenCurve) {
        if s.learn {
            if !self.learning {
                self.learned.iter_mut().for_each(|l| l.fill(0.0));
                self.learned_weight = 0.0;
            }
            self.learning = true;
            // Pauses don't count
            let loudest = self.detectors[..channels].iter().flat_map(|d| &d.level_db).fold(-160.0f32, |m, v| m.max(*v));
            if loudest > -60.0 {
                self.learned_weight += 1.0;
                for (sum, d) in self.learned.iter_mut().zip(self.detectors.iter()) {
                    for (s, c) in sum.iter_mut().zip(&d.cut) {
                        *s += *c as f64;
                    }
                }
            }
        } else if self.learning {
            self.learning = false;
            if self.learned_weight > 0.0 {
                for c in 0..2 {
                    let from = c.min(channels - 1);
                    for (to, v) in frozen.cuts[c].iter().zip(&self.learned[from]) {
                        to.store((v / self.learned_weight) as f32, Ordering::Relaxed);
                    }
                }
                frozen.depth.store(s.depth, Ordering::Relaxed);
                frozen.ready.store(true, Ordering::Release);
            }
        }
    }

    /// The cuts in effect, in positive dB.
    pub fn cuts(&self, channel: usize) -> &Bands {
        &self.applied[channel]
    }

    /// The measured level per band in dB (of the side chain when it is in use).
    pub fn levels(&self, channel: usize) -> &Bands {
        &self.detectors[channel].level_db
    }

    pub fn auto_gain_db(&self) -> f32 {
        20.0 * self.auto_gain.log10()
    }

    pub fn pitch(&self) -> Option<f32> {
        self.pitch.filter(|_| self.pitch_trust > 0.0)
    }
}

#[cfg(test)]
mod tests;
