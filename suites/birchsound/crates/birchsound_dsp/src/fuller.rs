//! The adaptive tone shaper: analysis, correction, filtering and the output section.
//!
//! The analysis and the filters are the ones of [`crate::smoother`]. The correction comes from
//! [`crate::balance`] and goes both ways. Normal and High quality use mixed-phase filters whose
//! delay fits inside the analysis delay; low latency mode uses minimum phase and no delay at all.

use crate::analysis::{hop_len, scale_for, Analyzer, FrozenCurve, KMeter, Quality, Ramp, LONG, MAX_HOP, TAPS};
use crate::balance::{strength, Balancer, Frame, Shape, Tuning, HIGHEST_HZ, LOWEST_HZ, MAX_DB, TONES};
use crate::curve::focus_gains;
use crate::db_to_gain;
use crate::fir::{rotate, Designer, History, VaryingFir};
use crate::grid::{smooth, Bands, BANDS};
use craft_dsp::dsp::DelayLine;
use craft_dsp::filter::{design_band, BandDesign, Biquad, BiquadState, Shape as FilterShape, Sos, MAX_SECTIONS};
use craft_dsp::loudness::{k_weighting, lufs};
use std::sync::atomic::Ordering;

/// Delay of the mixed-phase filters; their broad curves start this long before the sound.
const FILTER_DELAY: usize = 512;
/// The loudness squashing is laid out for.
pub const SQUASH_LUFS: f32 = -18.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Normal,
    /// Finer analysis, updated twice as often.
    High,
    LowLatency,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub amount: f32,
    pub tuning: Tuning,
    pub mode: Mode,
    pub mid_side: bool,
    /// 0..1.
    pub link: f32,
    /// -1 (left/mid) to 1 (right/side).
    pub focus: f32,
    pub calibration_db: f32,
    pub wet_trim_db: f32,
    pub auto_gain: bool,
    /// 0..1.
    pub mix: f32,
    pub out_db: f32,
    /// In Hz; None when off.
    pub low_cut: Option<f32>,
    pub high_cut: Option<f32>,
    pub max_boost: Option<f32>,
    pub max_cut: Option<f32>,
    /// 0..1.
    pub noise_guard: f32,
    pub protect_transients: f32,
    pub delta: bool,
    pub bypass: bool,
    pub sidechain: bool,
    pub sidechain_listen: bool,
    /// Hear only the area of one tone control.
    pub listen: Option<usize>,
    pub freeze: bool,
    /// Collect the average correction; it is stored when this goes back to false.
    pub learn: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            amount: 5.0,
            tuning: Tuning::default(),
            mode: Mode::Normal,
            mid_side: false,
            link: 1.0,
            focus: 0.0,
            calibration_db: 0.0,
            wet_trim_db: 0.0,
            auto_gain: false,
            mix: 1.0,
            out_db: 0.0,
            low_cut: None,
            high_cut: None,
            max_boost: None,
            max_cut: None,
            noise_guard: 0.3,
            protect_transients: 0.0,
            delta: false,
            bypass: false,
            sidechain: false,
            sidechain_listen: false,
            listen: None,
            freeze: false,
            learn: false,
        }
    }
}

/// A stereo filter that fades in and out and glides to new frequencies.
struct Edge {
    shape: FilterShape,
    q: f64,
    slope_db: f64,
    hz: f32,
    designed: f32,
    on: Ramp,
    sos: Sos,
    states: [[BiquadState; MAX_SECTIONS]; 2],
}

impl Edge {
    fn new(shape: FilterShape, q: f64, slope_db: f64) -> Self {
        Self { shape, q, slope_db, hz: 1000.0, designed: 0.0, on: Ramp::default(), sos: Sos::identity(), states: Default::default() }
    }

    /// Called every hop.
    fn follow(&mut self, hz: Option<f32>, sample_rate: f32) {
        self.on.set(hz.is_some());
        let Some(hz) = hz else { return };
        if self.on.at == 0.0 {
            self.states = Default::default();
            self.hz = hz;
        } else {
            self.hz *= (hz / self.hz).powf(0.35);
        }
        if (self.hz / self.designed.max(1e-3)).ln().abs() > 1e-4 {
            self.designed = self.hz;
            design_band(&BandDesign { shape: self.shape, freq: self.hz as f64, gain_db: 0.0, q: self.q, slope_db: self.slope_db }, sample_rate as f64, &mut self.sos);
        }
    }

    #[inline]
    fn process(&mut self, x: [f32; 2], step: f32) -> [f32; 2] {
        let on = self.on.next(step);
        if on == 0.0 {
            return x;
        }
        std::array::from_fn(|c| {
            let y = self.sos.process(&mut self.states[c], x[c] as f64) as f32;
            x[c] + (y - x[c]) * on
        })
    }
}

pub struct Fuller {
    sample_rate: f32,
    scale: usize,
    analyzer: Analyzer,
    heard: [History; 2],
    shape: Shape,
    balancers: Box<[Balancer; 2]>,
    designer: Designer,
    taps: Vec<f32>,
    firs: [VaryingFir; 2],
    applied: Box<[Bands; 2]>,
    /// Splits the correction into broad moves and detail.
    broad_width: Bands,
    dry: [DelayLine; 2],
    key: [DelayLine; 2],
    pre: [DelayLine; 2],
    pos: usize,
    hop: usize,
    low: bool,
    mid_side: bool,
    trim: f32,
    out: f32,
    mix: f32,
    bypass: Ramp,
    delta: Ramp,
    key_listening: Ramp,
    listen: Edge,
    low_cut: Edge,
    high_cut: Edge,
    k_filter: [Biquad; 2],
    k_dry: KMeter,
    k_wet: KMeter,
    k_heard: KMeter,
    /// Slow averages of the three, for the Set buttons.
    slow: [f64; 3],
    auto_gain: f32,
    learned: Box<[[f64; BANDS]; 2]>,
    learned_weight: f64,
    learning: bool,
}

impl Fuller {
    pub fn new(sample_rate: f32) -> Self {
        let scale = scale_for(sample_rate);
        let taps = TAPS * scale;
        let most = LONG / 2 * scale;
        let mut s = Self {
            sample_rate,
            scale,
            analyzer: Analyzer::new(sample_rate),
            heard: std::array::from_fn(|_| History::new(LONG * scale)),
            shape: Shape::default(),
            balancers: Box::default(),
            designer: Designer::new(taps, sample_rate),
            taps: vec![0.0; taps],
            firs: std::array::from_fn(|_| VaryingFir::new(taps, MAX_HOP * scale)),
            applied: Box::new([[0.0; BANDS]; 2]),
            broad_width: [2.0; BANDS],
            dry: std::array::from_fn(|_| DelayLine::new(most)),
            key: std::array::from_fn(|_| DelayLine::new(most)),
            pre: std::array::from_fn(|_| DelayLine::new(most)),
            pos: 0,
            hop: MAX_HOP * scale,
            low: false,
            mid_side: false,
            trim: 1.0,
            out: 1.0,
            mix: 1.0,
            bypass: Ramp::default(),
            delta: Ramp::default(),
            key_listening: Ramp::default(),
            listen: Edge::new(FilterShape::BandPass, 0.7, 24.0),
            low_cut: Edge::new(FilterShape::LowCut, 1.0, 18.0),
            high_cut: Edge::new(FilterShape::HighCut, 1.0, 18.0),
            k_filter: k_weighting(sample_rate as f64),
            k_dry: KMeter::default(),
            k_wet: KMeter::default(),
            k_heard: KMeter::default(),
            slow: [0.0; 3],
            auto_gain: 1.0,
            learned: Box::new([[0.0; BANDS]; 2]),
            learned_weight: 0.0,
            learning: false,
        };
        s.reset(&Settings::default());
        s
    }

    /// The delay these settings cause, in samples.
    pub fn latency(&self, s: &Settings) -> usize {
        if s.mode == Mode::LowLatency {
            0
        } else {
            LONG / 2 * self.scale
        }
    }

    /// Clears all signal state and jumps to the given settings.
    pub fn reset(&mut self, s: &Settings) {
        self.low = s.mode == Mode::LowLatency;
        let total = self.latency(s);
        let filter = if self.low { 0 } else { FILTER_DELAY * self.scale };
        for h in &mut self.heard {
            h.clear();
        }
        for d in self.dry.iter_mut().chain(&mut self.key) {
            d.reset();
            d.set_delay(total);
        }
        for d in &mut self.pre {
            d.reset();
            d.set_delay(total - filter);
        }
        for f in &mut self.firs {
            f.reset(filter);
        }
        *self.balancers = Default::default();
        self.applied.iter_mut().for_each(|a| a.fill(0.0));
        self.pos = 0;
        self.mid_side = s.mid_side;
        (self.k_dry, self.k_wet, self.k_heard) = Default::default();
        (self.slow, self.auto_gain) = ([0.0; 3], 1.0);
        (self.trim, self.out, self.mix) = (db_to_gain(s.wet_trim_db), db_to_gain(s.out_db), s.mix);
        self.set_ramps(s);
        for e in [&mut self.listen, &mut self.low_cut, &mut self.high_cut] {
            e.on.at = 0.0;
        }
        self.follow_filters(s);
        for r in [&mut self.bypass, &mut self.delta, &mut self.key_listening, &mut self.listen.on, &mut self.low_cut.on, &mut self.high_cut.on] {
            r.at = r.to;
        }
    }

    fn set_ramps(&mut self, s: &Settings) {
        self.bypass.set(s.bypass);
        self.delta.set(s.delta);
        self.key_listening.set(s.sidechain && s.sidechain_listen);
    }

    fn follow_filters(&mut self, s: &Settings) {
        self.low_cut.follow(s.low_cut.filter(|hz| *hz > LOWEST_HZ), self.sample_rate);
        self.high_cut.follow(s.high_cut.filter(|hz| *hz < HIGHEST_HZ), self.sample_rate);
        self.listen.follow(s.listen.filter(|i| *i < TONES).map(|i| s.tuning.tones[i].hz), self.sample_rate);
    }

    /// Processes audio in place; `right` is None for mono. `key` is the side chain, if connected.
    /// Never allocates.
    pub fn process(&mut self, left: &mut [f32], mut right: Option<&mut [f32]>, key: Option<[&[f32]; 2]>, s: &Settings, frozen: &FrozenCurve) {
        if (s.mode == Mode::LowLatency) != self.low {
            self.reset(s);
        }
        self.set_ramps(s);
        let stereo = right.is_some();
        let step = 1.0 / (0.015 * self.sample_rate);
        let glide = 1.0 - (-1.0 / (0.02 * self.sample_rate)).exp();
        let (trim_to, out_to) = (db_to_gain(s.wet_trim_db), db_to_gain(s.out_db));
        let k_step = 1.0 - (-1.0 / (0.4 * self.sample_rate as f64)).exp();
        let use_key = s.sidechain && key.is_some();
        for i in 0..left.len() {
            if self.pos == 0 {
                self.follow_filters(s);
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
            self.k_heard.push(&self.k_filter, heard, k_step);
            self.k_dry.push(&self.k_filter, dry, k_step);
            self.k_wet.push(&self.k_filter, wet, k_step);

            self.trim += (trim_to - self.trim) * glide;
            self.out += (out_to - self.out) * glide;
            self.mix += (s.mix - self.mix) * glide;
            let (bypass, delta) = (self.bypass.next(step), self.delta.next(step));
            let key_listen = self.key_listening.next(step);
            let gain = self.trim * self.auto_gain;
            let mut y: [f32; 2] = std::array::from_fn(|c| {
                let mixed = dry[c] + (wet[c] * gain - dry[c]) * self.mix;
                // The change in tone only: a change in level alone isn't worth hearing
                let change = (wet[c] - dry[c]) * self.mix;
                mixed + (change - mixed) * delta
            });
            y = self.low_cut.process(y, step);
            y = self.high_cut.process(y, step);
            y = self.listen.process(y, step);
            for c in 0..2 {
                y[c] *= self.out;
                y[c] += (key_out[c] - y[c]) * key_listen;
                y[c] += (dry[c] - y[c]) * bypass;
            }
            left[i] = y[0];
            if let Some(r) = right.as_mut() {
                r[i] = y[1];
            }
        }
    }

    /// Measures the latest audio and prepares the filters for the next hop.
    fn hop(&mut self, s: &Settings, stereo: bool, frozen: &FrozenCurve) {
        self.hop = hop_len(if s.mode == Mode::High { Quality::High } else { Quality::Normal }, self.scale);
        let hop_s = self.hop as f32 / self.sample_rate;
        let channels = if stereo { 2 } else { 1 };
        if s.mid_side != self.mid_side {
            self.mid_side = s.mid_side;
            if stereo {
                let [a, b] = &mut self.firs;
                History::rotate(a.input_mut(), b.input_mut());
                let [a, b] = &mut *self.balancers;
                Balancer::merge(a, b);
            }
        }
        self.shape.update(&Tuning { fine: s.mode == Mode::High, ..s.tuning }, hop_s);

        let mut power = [[0.0; BANDS]; 2];
        let mut quick = [[0.0; BANDS]; 2];
        self.analyzer.measure(&self.heard, stereo, stereo && self.mid_side, self.low, s.link, &mut power, &mut quick);
        for p in &mut power {
            p.iter_mut().zip(&self.analyzer.density).for_each(|(p, d)| *p *= d);
        }
        let focus = if stereo { focus_gains(s.focus) } else { [1.0; 2] };
        for c in 0..channels {
            let frame = Frame {
                power: &power[c],
                quick: &quick[c],
                channel: c,
                amount: s.amount,
                calibration: s.calibration_db,
                focus: focus[c],
                noise_guard: s.noise_guard,
                transients: s.protect_transients,
                hop_s,
            };
            self.balancers[c].process(&frame, &self.shape);
        }
        self.learn(s, channels, frozen);

        let hold = s.freeze && frozen.ready.load(Ordering::Acquire);
        let hold_scale = (strength(s.amount) / strength(frozen.depth.load(Ordering::Relaxed)).max(0.02)).min(20.0);
        let (most, least) = (s.max_boost.unwrap_or(MAX_DB).clamp(0.0, MAX_DB), -s.max_cut.unwrap_or(MAX_DB).clamp(0.0, MAX_DB));
        let mut designed = false;
        for c in 0..channels {
            let mut gain = self.balancers[c].gain;
            if hold {
                for (b, v) in gain.iter_mut().enumerate() {
                    let to = frozen.cuts[c][b].load(Ordering::Relaxed) * hold_scale;
                    // Glide there, so switching to the held curve doesn't jump
                    *v = self.applied[c][b] + (to - self.applied[c][b]) * (hop_s / 0.03).min(1.0);
                }
            }
            gain.iter_mut().for_each(|v| *v = v.clamp(least, most));
            let same_as_first = c == 1 && gain == self.applied[0];
            let changed = gain.iter().zip(&self.applied[c]).any(|(a, b)| (a - b).abs() > 0.003);
            if !changed {
                self.firs[c].begin(self.hop, None);
                continue;
            }
            if !(same_as_first && designed) {
                let mut detail = gain;
                if self.low {
                    detail.iter_mut().for_each(|v| *v = -*v);
                    self.designer.design(&detail, false, &mut self.taps);
                } else {
                    smooth(&mut detail, &self.broad_width);
                    detail.iter_mut().zip(&gain).for_each(|(d, g)| *d = g - *d);
                    self.designer.design_mixed(&gain, &detail, FILTER_DELAY * self.scale, &mut self.taps);
                }
            }
            designed = true;
            self.applied[c] = gain;
            self.firs[c].begin(self.hop, Some(&self.taps));
        }

        // Loudness; pauses don't count
        let slow = 1.0 - (-hop_s as f64 / 1.5).exp();
        let now = [self.k_dry.power, self.k_wet.power, self.k_heard.power];
        if now[0] > 1e-7 {
            for (s, p) in self.slow.iter_mut().zip(now) {
                *s = if *s == 0.0 { p } else { *s + (p - *s) * slow };
            }
        }
        let target = match s.auto_gain {
            true if now[0] > 1e-7 && now[1] > 1e-9 => ((now[0] / now[1]).sqrt() as f32).clamp(0.25, 4.0),
            true => self.auto_gain,
            false => 1.0,
        };
        self.auto_gain += (target - self.auto_gain) * (hop_s / 0.15).min(1.0);
    }

    fn learn(&mut self, s: &Settings, channels: usize, frozen: &FrozenCurve) {
        if s.learn {
            if !self.learning {
                self.learned.iter_mut().for_each(|l| l.fill(0.0));
                self.learned_weight = 0.0;
            }
            self.learning = true;
            // Pauses don't count
            let loudest = self.balancers[..channels].iter().flat_map(|d| &d.level_db).fold(-160.0f32, |m, v| m.max(*v));
            if loudest > -60.0 {
                self.learned_weight += 1.0;
                for (sum, d) in self.learned.iter_mut().zip(self.balancers.iter()) {
                    for (s, g) in sum.iter_mut().zip(&d.gain) {
                        *s += *g as f64;
                    }
                }
            }
        } else if self.learning {
            self.learning = false;
            if self.learned_weight > 0.0 {
                for c in 0..2 {
                    for (to, v) in frozen.cuts[c].iter().zip(&self.learned[c.min(channels - 1)]) {
                        to.store((v / self.learned_weight) as f32, Ordering::Relaxed);
                    }
                }
                frozen.depth.store(s.amount, Ordering::Relaxed);
                frozen.ready.store(true, Ordering::Release);
            }
        }
    }

    /// The correction in effect, in dB.
    pub fn gains(&self, channel: usize) -> &Bands {
        &self.applied[channel]
    }

    /// The measured level per band in dB (of the side chain when it is in use).
    pub fn levels(&self, channel: usize) -> &Bands {
        &self.balancers[channel].level_db
    }

    /// The trend of the input: its level in the middle of the band grid and dB per octave.
    pub fn trend(&self, channel: usize) -> (f32, f32) {
        self.balancers[channel].trend()
    }

    /// Average gain change by squashing, in dB.
    pub fn squashed(&self, channel: usize) -> f32 {
        self.balancers[channel].squashed
    }

    pub fn auto_gain_db(&self) -> f32 {
        20.0 * self.auto_gain.log10()
    }

    /// The squash calibration that suits the loudness of the last few seconds.
    pub fn suggested_calibration(&self) -> Option<f32> {
        (self.slow[2] > 1e-7).then(|| SQUASH_LUFS - lufs(self.slow[2]))
    }

    /// The wet trim that makes up for the change in loudness over the last few seconds.
    pub fn suggested_trim(&self) -> Option<f32> {
        (self.slow[0] > 1e-7 && self.slow[1] > 1e-9).then(|| (10.0 * (self.slow[0] / self.slow[1]).log10()) as f32)
    }
}

#[cfg(test)]
mod tests;
