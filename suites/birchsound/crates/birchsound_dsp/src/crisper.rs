//! The adaptive transient processor: analysis, detection, filtering and the output section.
//!
//! One analysis window measures the sound many times per window length; every measurement gives a
//! new filter, faded in within a fraction of a millisecond to a few milliseconds. The window
//! length is the trade between speed and resolution. The audio is delayed to the middle of the
//! window, so a change is in place when the transient arrives; in low latency mode it isn't
//! delayed, and the window leans toward the newest samples instead.

use crate::analysis::{scale_for, KMeter, Quality, Ramp, Window, LONG};
use crate::clip::Clipper;
use crate::curve::{focus_gains, listen_design, DepthCurve, Node, NODES};
use crate::db_to_gain;
use crate::fir::{rotate, Designer, History, VaryingFir};
use crate::grid::{Bands, BANDS};
use crate::power_db;
use crate::transient::{Detector, Frame, Shape, Tuning, LAG};
use craft_dsp::dsp::DelayLine;
use craft_dsp::filter::{design_band, Biquad, BiquadState, Sos, MAX_SECTIONS};
use craft_dsp::loudness::k_weighting;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Length {
    Short,
    #[default]
    Medium,
    Long,
}

impl Length {
    /// Analysis window and filter length at 44.1 and 48 kHz.
    fn sizes(self) -> (usize, usize) {
        match self {
            Length::Short => (256, 256),
            Length::Medium => (512, 1024),
            Length::Long => (1024, 2048),
        }
    }

    /// See [`Detector::new`]: longer windows show the harmonics more clearly.
    fn ridges(self) -> f32 {
        match self {
            Length::Short => 2.9,
            Length::Medium => 3.2,
            Length::Long => 4.6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub tuning: Tuning,
    pub boost: bool,
    pub depth: f32,
    pub mid_side: bool,
    /// 0..1.
    pub link: f32,
    /// -1 (left/mid) to 1 (right/side).
    pub focus: f32,
    pub trim_db: f32,
    pub auto_gain: bool,
    /// 0..1.
    pub mix: f32,
    pub out_db: f32,
    pub clip_safe: bool,
    pub delta: bool,
    pub bypass: bool,
    pub length: Length,
    pub quality: Quality,
    pub linear: bool,
    pub low_latency: bool,
    pub nodes: [Node; NODES],
    pub listen: Option<usize>,
    /// Listening to a node plays what is changed there, not the sound itself.
    pub listen_delta: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tuning: Tuning::default(),
            boost: false,
            depth: 5.0,
            mid_side: false,
            link: 1.0,
            focus: 0.0,
            trim_db: 0.0,
            auto_gain: false,
            mix: 1.0,
            out_db: 0.0,
            clip_safe: false,
            delta: false,
            bypass: false,
            length: Length::Medium,
            quality: Quality::Normal,
            linear: false,
            low_latency: false,
            nodes: [Node::default(); NODES],
            listen: None,
            listen_delta: true,
        }
    }
}

/// Everything that depends on the window length, prepared for each of them.
struct Stage {
    window: Window,
    designer: Designer,
    taps: Vec<f32>,
    firs: [VaryingFir; 2],
    detectors: [Detector; 2],
    /// Samples per measurement at Normal quality.
    block: usize,
}

impl Stage {
    fn new(length: Length, scale: usize, sample_rate: f32) -> Self {
        let (size, taps) = length.sizes();
        let (size, taps, block) = (size * scale, taps * scale, size * scale / LAG);
        Self {
            window: Window::new(size, sample_rate),
            designer: Designer::new(taps, sample_rate),
            taps: vec![0.0; taps],
            firs: std::array::from_fn(|_| VaryingFir::new(taps, block)),
            detectors: std::array::from_fn(|_| Detector::new(block as f32 / sample_rate, length.ridges())),
            block,
        }
    }
}

/// A node's listening filter.
#[derive(Default)]
struct Listen {
    node: Option<Node>,
    sos: Option<Sos>,
    states: [[BiquadState; MAX_SECTIONS]; 2],
}

/// Spectra of the input and the output for the display, measured only on request.
struct Display {
    window: Window,
    before: [History; 2],
    after: [History; 2],
    pub levels: [Bands; 2],
}

pub struct Crisper {
    sample_rate: f32,
    stages: [Stage; 3],
    heard: [History; 2],
    curve: DepthCurve,
    shape: Shape,
    applied: Box<[Bands; 2]>,
    /// The largest changes since the display last asked.
    seen: Box<[Bands; 2]>,
    display: Box<Display>,
    dry: [DelayLine; 2],
    /// Aligns the filter's input with the analysis.
    pre: [DelayLine; 2],
    pos: usize,
    hop: usize,
    /// Settings that change latency, as the buffers are set up for.
    layout: (Length, bool, bool),
    mid_side: bool,
    trim: f32,
    out: f32,
    mix: f32,
    bypass: Ramp,
    delta: Ramp,
    listening: Ramp,
    listening_delta: Ramp,
    clipping: Ramp,
    clippers: [Clipper; 2],
    clipped: f32,
    listen: Listen,
    k_filter: [Biquad; 2],
    k_dry: KMeter,
    k_wet: KMeter,
    auto_gain: f32,
}

impl Crisper {
    pub fn new(sample_rate: f32) -> Self {
        let scale = scale_for(sample_rate);
        let most = 2048 * scale;
        let shown = LONG * scale;
        let mut s = Self {
            sample_rate,
            stages: [Length::Short, Length::Medium, Length::Long].map(|l| Stage::new(l, scale, sample_rate)),
            heard: std::array::from_fn(|_| History::new(1024 * scale)),
            curve: DepthCurve::new(sample_rate as f64),
            shape: Shape::default(),
            applied: Box::new([[0.0; BANDS]; 2]),
            seen: Box::new([[0.0; BANDS]; 2]),
            display: Box::new(Display {
                window: Window::new(shown, sample_rate),
                before: std::array::from_fn(|_| History::new(shown)),
                after: std::array::from_fn(|_| History::new(shown)),
                levels: [[-160.0; BANDS]; 2],
            }),
            dry: std::array::from_fn(|_| DelayLine::new(most)),
            pre: std::array::from_fn(|_| DelayLine::new(most)),
            pos: 0,
            hop: 64 * scale,
            layout: Default::default(),
            mid_side: false,
            trim: 1.0,
            out: 1.0,
            mix: 1.0,
            bypass: Ramp::default(),
            delta: Ramp::default(),
            listening: Ramp::default(),
            listening_delta: Ramp::default(),
            clipping: Ramp::default(),
            clippers: Default::default(),
            clipped: 0.0,
            listen: Listen::default(),
            k_filter: k_weighting(sample_rate as f64),
            k_dry: KMeter::default(),
            k_wet: KMeter::default(),
            auto_gain: 1.0,
        };
        s.reset(&Settings::default());
        s
    }

    fn layout(s: &Settings) -> (Length, bool, bool) {
        (s.length, s.low_latency, s.linear && !s.low_latency)
    }

    /// The delays of the analysis and of the filter.
    fn delays(&self, (length, low, linear): (Length, bool, bool)) -> (usize, usize) {
        let st = &self.stages[length as usize];
        (if low { 0 } else { st.window.size / 2 }, if linear { st.taps.len() / 2 } else { 0 })
    }

    /// The delay these settings cause, in samples.
    pub fn latency(&self, s: &Settings) -> usize {
        let (analysis, filter) = self.delays(Self::layout(s));
        analysis + filter
    }

    /// Clears all signal state and jumps to the given settings.
    pub fn reset(&mut self, s: &Settings) {
        self.layout = Self::layout(s);
        let (analysis, filter) = self.delays(self.layout);
        for h in self.heard.iter_mut().chain(&mut self.display.before).chain(&mut self.display.after) {
            h.clear();
        }
        for (d, delay) in self.dry.iter_mut().zip([analysis + filter; 2]).chain(self.pre.iter_mut().zip([analysis; 2])) {
            d.reset();
            d.set_delay(delay);
        }
        let st = &mut self.stages[self.layout.0 as usize];
        st.firs.iter_mut().for_each(|f| f.reset(filter));
        st.detectors.iter_mut().for_each(Detector::reset);
        self.applied.iter_mut().chain(self.seen.iter_mut()).for_each(|a| a.fill(0.0));
        self.clippers.iter_mut().for_each(Clipper::reset);
        self.clipped = 0.0;
        self.pos = 0;
        self.mid_side = s.mid_side;
        (self.k_dry, self.k_wet, self.auto_gain) = (KMeter::default(), KMeter::default(), 1.0);
        (self.trim, self.out, self.mix) = (db_to_gain(s.trim_db), db_to_gain(s.out_db), s.mix);
        self.set_ramps(s);
        for r in [&mut self.bypass, &mut self.delta, &mut self.listening, &mut self.listening_delta, &mut self.clipping] {
            r.at = r.to;
        }
        self.listen = Listen::default();
    }

    fn set_ramps(&mut self, s: &Settings) {
        self.bypass.set(s.bypass);
        self.delta.set(s.delta);
        self.listening.set(s.listen.is_some_and(|i| i < NODES));
        self.listening_delta.set(s.listen_delta);
        self.clipping.set(s.clip_safe);
    }

    /// Processes audio in place; `right` is None for mono. Never allocates.
    pub fn process(&mut self, left: &mut [f32], mut right: Option<&mut [f32]>, s: &Settings) {
        if Self::layout(s) != self.layout {
            self.reset(s);
        }
        self.set_ramps(s);
        self.follow_listen(s);
        let stereo = right.is_some();
        let step = 1.0 / (0.015 * self.sample_rate);
        let glide = 1.0 - (-1.0 / (0.02 * self.sample_rate)).exp();
        let (trim_to, out_to) = (db_to_gain(s.trim_db), db_to_gain(s.out_db));
        let k_step = 1.0 - (-1.0 / (1.5 * self.sample_rate as f64)).exp();
        let stage = self.layout.0 as usize;
        for i in 0..left.len() {
            if self.pos == 0 {
                self.hop(s, stereo);
            }
            self.pos += 1;
            if self.pos == self.hop {
                self.pos = 0;
            }
            let l = left[i];
            let r = right.as_ref().map_or(l, |r| r[i]);
            self.heard[0].push(l);
            self.heard[1].push(r);
            let dry = [self.dry[0].process(l), self.dry[1].process(r)];
            let mut x = [self.pre[0].process(l), self.pre[1].process(r)];
            if stereo && self.mid_side {
                (x[0], x[1]) = rotate(x[0], x[1]);
            }
            let firs = &mut self.stages[stage].firs;
            let mut wet = [firs[0].process(x[0]), 0.0];
            if stereo {
                wet[1] = firs[1].process(x[1]);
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
            let clip = self.clipping.next(step);
            if s.auto_gain {
                self.k_dry.push(&self.k_filter, dry, k_step);
                self.k_wet.push(&self.k_filter, wet, k_step);
            }
            let gain = self.trim * self.auto_gain;
            let mut y = [0.0; 2];
            for c in 0..2 {
                let change = wet[c] - dry[c];
                let mixed = dry[c] + (wet[c] * gain - dry[c]) * self.mix;
                // Mix blends the dry sound with the change alone, too
                let soloed = dry[c] + (change - dry[c]) * self.mix;
                let mut v = (mixed + (soloed - mixed) * delta) * self.out;
                self.display.before[c].push(dry[c]);
                self.display.after[c].push(mixed);
                if listen > 0.0 {
                    let source = dry[c] + (change - dry[c]) * listen_delta;
                    let solo = self.listen.sos.as_ref().map_or(0.0, |sos| sos.process(&mut self.listen.states[c], source as f64) as f32);
                    v += (solo * self.out - v) * listen;
                }
                if clip > 0.0 {
                    let safe = self.clippers[c].process(v);
                    self.clipped = self.clipped.max(v.abs() / safe.abs().max(0.5));
                    v += (safe - v) * clip;
                }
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
    fn hop(&mut self, s: &Settings, stereo: bool) {
        let (length, low, linear) = self.layout;
        let st = &mut self.stages[length as usize];
        let hops_per_block = match s.quality {
            Quality::Normal => 1,
            Quality::High => 2,
            Quality::Ultra => 4,
        };
        self.hop = st.block / hops_per_block;
        let hop_s = self.hop as f32 / self.sample_rate;
        let channels = if stereo { 2 } else { 1 };
        if s.mid_side != self.mid_side {
            self.mid_side = s.mid_side;
            if stereo {
                let [a, b] = &mut st.firs;
                History::rotate(a.input_mut(), b.input_mut());
                let [a, b] = &mut st.detectors;
                Detector::merge(a, b);
            }
        }
        self.curve.update(&s.nodes);
        self.shape.update(&s.tuning, hop_s);

        let mut power = [[0.0; BANDS]; 2];
        let size = st.window.size;
        let (a, b) = (self.heard[0].latest(size), self.heard[1].latest(size));
        for (c, p) in power[..channels].iter_mut().enumerate() {
            if stereo && self.mid_side {
                st.window.measure(a, Some((b, c)), low, p);
            } else {
                st.window.measure([a, b][c], None, low, p);
            }
        }
        if stereo && s.link > 0.0 {
            let [p, q] = &mut power;
            for (x, y) in p.iter_mut().zip(q) {
                let m = 0.5 * (*x + *y);
                *x += (m - *x) * s.link;
                *y += (m - *y) * s.link;
            }
        }

        let focus = if stereo { focus_gains(s.focus) } else { [1.0; 2] };
        let mut designed = false;
        for c in 0..channels {
            let frame = Frame {
                power: &power[c],
                boost: s.boost,
                depth: s.depth,
                curve: &self.curve.db[c],
                turn: &self.curve.turn[c],
                amount: focus[c],
                hop_s,
                hops_per_block,
            };
            st.detectors[c].process(&frame, &s.tuning, &self.shape);
            let gain = &st.detectors[c].gain;
            for (m, g) in self.seen[c].iter_mut().zip(gain) {
                if g.abs() > m.abs() {
                    *m = *g;
                }
            }
            let same_as_first = c == 1 && *gain == self.applied[0];
            let changed = gain.iter().zip(&self.applied[c]).any(|(a, b)| (a - b).abs() > 0.003);
            if !changed {
                st.firs[c].begin(self.hop, None);
                continue;
            }
            if !(same_as_first && designed) {
                let cut = gain.map(|g| -g);
                st.designer.design(&cut, linear, &mut st.taps);
            }
            designed = true;
            self.applied[c] = *gain;
            st.firs[c].begin(self.hop, Some(&st.taps));
        }

        let target = match s.auto_gain {
            true if self.k_wet.power > 1e-9 && self.k_dry.power > 1e-9 => ((self.k_dry.power / self.k_wet.power).sqrt() as f32).clamp(0.25, 4.0),
            true => self.auto_gain,
            false => 1.0,
        };
        self.auto_gain += (target - self.auto_gain) * (hop_s / 0.15).min(1.0);
    }

    /// The changes in effect, in dB.
    pub fn gains(&self, channel: usize) -> &Bands {
        &self.applied[channel]
    }

    /// The largest changes since the last call, in dB. Changes can be shorter than a video frame.
    pub fn take_gains(&mut self, channel: usize) -> Bands {
        std::mem::replace(&mut self.seen[channel], self.applied[channel])
    }

    /// Measures the spectra before and after the processing, in dB: the louder of the channels.
    pub fn measure_display(&mut self) -> &[Bands; 2] {
        let d = &mut *self.display;
        for (sound, levels) in [&d.before, &d.after].into_iter().zip(&mut d.levels) {
            let mut p = [[0.0; BANDS]; 2];
            for (h, p) in sound.iter().zip(&mut p) {
                d.window.measure(h.all(), None, false, p);
            }
            for (l, (a, b)) in levels.iter_mut().zip(p[0].iter().zip(&p[1])) {
                *l = power_db(a.max(*b));
            }
        }
        &d.levels
    }

    /// How much the output clipper has taken off since the last call, in dB.
    pub fn take_clipped(&mut self) -> f32 {
        20.0 * std::mem::take(&mut self.clipped).max(1.0).log10()
    }

    pub fn auto_gain_db(&self) -> f32 {
        20.0 * self.auto_gain.log10()
    }
}

#[cfg(test)]
mod tests;
