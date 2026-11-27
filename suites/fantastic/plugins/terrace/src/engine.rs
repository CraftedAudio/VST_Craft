//! The multiband dynamics engine, independent of the plugin API so it can be tested directly.

use crate::params::{MAX_LOOKAHEAD_MS, NUM_BANDS, RATIO_MAX};
use crate::split::{BandEdges, GainShape, Layout, Splitter};
use craft_dsp::dsp::{time_coef, DelayLine};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use craft_dsp::oversampling::{latency_for_stages, Oversampler};

const MAX_OS_FACTOR: usize = 4;

/// Everything the engine needs to know about one band, in plain units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandTarget {
    pub used: bool,
    pub bypass: bool,
    pub solo: bool,
    pub mute: bool,
    pub edges: BandEdges,
    pub threshold: f32,
    pub range: f32,
    pub expand: bool,
    pub ratio: f32,
    pub knee: f32,
    pub attack_pct: f32,
    pub release_pct: f32,
    pub lookahead_ms: f32,
    pub level_db: f32,
    /// -1 = mid only ... +1 = side only.
    pub pan: f32,
    pub sc_free: bool,
    pub sc_lo: f32,
    pub sc_hi: f32,
    pub sc_ext: bool,
    pub audition: bool,
    /// Stereo link, 0..2 (100% = 1).
    pub link: f32,
    pub link_side: bool,
}

impl Default for BandTarget {
    fn default() -> Self {
        Self {
            used: false,
            bypass: false,
            solo: false,
            mute: false,
            edges: BandEdges {
                lo: 200.0,
                hi: 2000.0,
                slope_lo: 12.0,
                slope_hi: 12.0,
            },
            threshold: -20.0,
            range: -12.0,
            expand: false,
            ratio: 2.0,
            knee: 12.0,
            attack_pct: 50.0,
            release_pct: 50.0,
            lookahead_ms: 5.0,
            level_db: 0.0,
            pan: 0.0,
            sc_free: false,
            sc_lo: 100.0,
            sc_hi: 1000.0,
            sc_ext: false,
            audition: false,
            link: 1.0,
            link_side: false,
        }
    }
}

/// Soft-knee "amount past the knee point" for a level `v` dB beyond the threshold.
#[inline]
fn knee_curve(v: f32, knee: f32) -> f32 {
    if knee > 0.0 && v.abs() * 2.0 <= knee {
        (v + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        v.max(0.0)
    }
}

/// Static gain change in dB for a detector level. The sign of `range` selects downward
/// (negative) or upward (positive) processing, and `expand` selects expansion.
pub fn gain_computer(level: f32, threshold: f32, ratio: f32, knee: f32, range: f32, expand: bool) -> f32 {
    if range.abs() < 1e-4 {
        return 0.0;
    }
    let over = level - threshold;
    let g = if expand {
        let e = ratio.max(1.0) - 1.0;
        if range < 0.0 {
            // Downward expansion: attenuate below the threshold
            -e * knee_curve(-over, knee)
        } else {
            // Upward expansion: boost above the threshold
            e * knee_curve(over, knee)
        }
    } else {
        let s = if ratio >= RATIO_MAX - 0.01 {
            1.0
        } else {
            1.0 - 1.0 / ratio.max(1.0)
        };
        if range < 0.0 {
            -s * knee_curve(over, knee)
        } else {
            // Upward compression: lift below the threshold, but never lift silence
            let fade = ((level + 80.0) / 20.0).clamp(0.0, 1.0);
            s * knee_curve(-over, knee) * fade
        }
    };
    if range < 0.0 {
        g.max(range)
    } else {
        g.min(range)
    }
}

/// Attack and release times in seconds. They depend on the band's center frequency: lower
/// bands need slower envelopes to avoid tracking individual waveform cycles.
pub fn band_times(attack_pct: f32, release_pct: f32, center: f32) -> (f32, f32, f32) {
    let k = (1000.0 / center.max(10.0)).sqrt().clamp(0.35, 3.0);
    let attack = 0.0001 * 1000f32.powf(attack_pct / 100.0) * k;
    let release = 0.01 * 250f32.powf(release_pct / 100.0) * k;
    let detector = (2.0 / center.max(10.0)).clamp(0.0005, 0.04);
    (attack, release, detector)
}

#[derive(Clone, Copy, Default)]
struct BandRun {
    active: bool,
    mute: bool,
    solo: bool,
    audition: bool,
    threshold: f32,
    range: f32,
    expand: bool,
    ratio: f32,
    knee: f32,
    attack: f32,
    release: f32,
    detector: f32,
    gain_delay: usize,
    static_mid: f32,
    static_side: f32,
    sc_free: bool,
    sc_ext: bool,
    link: f32,
    link_side: bool,
}

/// Peak values since the last [Engine::take_meters] call.
#[derive(Debug, Clone, Copy, Default)]
pub struct Meters {
    /// Largest dynamic gain change per band (dB, signed).
    pub gain_db: [f32; NUM_BANDS],
    /// Highest detector level per band (dB).
    pub detector_db: [f32; NUM_BANDS],
}

impl Meters {
    fn empty() -> Self {
        Self {
            gain_db: [0.0; NUM_BANDS],
            detector_db: [-150.0; NUM_BANDS],
        }
    }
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
    audio: [Splitter; 2],
    detect: [Splitter; 2],
    external: [Splitter; 2],
    free: [[[BiquadState; MAX_SECTIONS]; 2]; NUM_BANDS],

    layout: Layout,
    free_sos: [Sos; NUM_BANDS],
    targets: [BandTarget; NUM_BANDS],
    /// Edges the layout was last built from, and the smoothed edges used now.
    built_edges: [Option<BandEdges>; NUM_BANDS],
    edges: [BandEdges; NUM_BANDS],
    built_free: [(f32, f32); NUM_BANDS],
    run: [BandRun; NUM_BANDS],
    any_solo: bool,
    any_audition: bool,
    need_detect: bool,
    need_external: bool,
    /// Some band listens to the external side chain.
    need_sc: bool,
    /// The band signals of the audio itself are needed (solo, or detection without lookahead).
    need_band_audio: bool,

    /// Mean square detector per band: L, R, M, S.
    mean_square: [[f32; 4]; NUM_BANDS],
    /// Smoothed gain per band and processing channel, in dB.
    gain: [[f32; 2]; NUM_BANDS],
    gain_line: [[DelayLine; 2]; NUM_BANDS],
    /// Smoothed static mid and side levels per band, in dB.
    statics: [[f32; 2]; NUM_BANDS],
    static_coef: f32,
    /// Each band's gain filter shape, its designed filters per processing channel, their
    /// state, and the gains they were designed for.
    shapes: [GainShape; NUM_BANDS],
    gain_sos: [[Sos; 2]; NUM_BANDS],
    gain_state: [[[BiquadState; MAX_SECTIONS]; 2]; NUM_BANDS],
    designed: [[f32; 2]; NUM_BANDS],
    /// Whether the band currently filters in mid/side.
    domain_ms: [bool; NUM_BANDS],
    meters: Meters,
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
            audio: Default::default(),
            detect: Default::default(),
            external: Default::default(),
            free: [[[BiquadState::default(); MAX_SECTIONS]; 2]; NUM_BANDS],
            layout: Layout::default(),
            free_sos: [Sos::identity(); NUM_BANDS],
            targets: [BandTarget::default(); NUM_BANDS],
            built_edges: [None; NUM_BANDS],
            edges: [BandTarget::default().edges; NUM_BANDS],
            built_free: [(0.0, 0.0); NUM_BANDS],
            run: [BandRun::default(); NUM_BANDS],
            any_solo: false,
            any_audition: false,
            need_detect: false,
            need_external: false,
            need_sc: false,
            need_band_audio: false,
            mean_square: [[0.0; 4]; NUM_BANDS],
            gain: [[0.0; 2]; NUM_BANDS],
            gain_line: std::array::from_fn(|_| [DelayLine::new(os_cap), DelayLine::new(os_cap)]),
            statics: [[0.0; 2]; NUM_BANDS],
            static_coef: 0.0,
            shapes: [GainShape::default(); NUM_BANDS],
            gain_sos: [[Sos::identity(); 2]; NUM_BANDS],
            gain_state: [[[BiquadState::default(); MAX_SECTIONS]; 2]; NUM_BANDS],
            designed: [[f32::NAN; 2]; NUM_BANDS],
            domain_ms: [false; NUM_BANDS],
            meters: Meters::empty(),
        };
        engine.configure(0, false);
        engine
    }

    fn os_rate(&self) -> f32 {
        self.sample_rate * (1 << self.os_stages) as f32
    }

    #[cfg(test)]
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// Applies latency-affecting settings and returns the latency in samples.
    pub fn configure(&mut self, os_stages: usize, lookahead_on: bool) -> usize {
        let os_stages = os_stages.min(2);
        if os_stages != self.os_stages || lookahead_on != self.lookahead_on || self.latency == 0 {
            let rate_changed = os_stages != self.os_stages;
            self.os_stages = os_stages;
            self.lookahead_on = lookahead_on;
            for o in self.os.iter_mut().chain(self.os_sc.iter_mut()) {
                o.set_stages(os_stages);
            }
            let factor = 1 << os_stages;
            let audio_delay = if lookahead_on { self.max_lookahead * factor } else { 0 };
            for d in &mut self.audio_delay {
                d.set_delay(audio_delay);
            }
            self.latency = latency_for_stages(os_stages) + if lookahead_on { self.max_lookahead } else { 0 };
            for d in &mut self.dry_delay {
                d.set_delay(self.latency);
            }
            self.static_coef = time_coef(0.005, self.os_rate() as f64) as f32;
            if rate_changed {
                // Filters are designed for the processing rate
                self.built_edges = [None; NUM_BANDS];
                self.built_free = [(0.0, 0.0); NUM_BANDS];
                self.reset();
            }
        }
        self.latency
    }

    pub fn reset(&mut self) {
        for o in self.os.iter_mut().chain(self.os_sc.iter_mut()) {
            o.reset();
        }
        for d in self.audio_delay.iter_mut().chain(self.dry_delay.iter_mut()) {
            d.reset();
        }
        for s in self.audio.iter_mut().chain(self.detect.iter_mut()).chain(self.external.iter_mut()) {
            s.reset();
        }
        self.free = [[[BiquadState::default(); MAX_SECTIONS]; 2]; NUM_BANDS];
        self.mean_square = [[0.0; 4]; NUM_BANDS];
        self.gain = [[0.0; 2]; NUM_BANDS];
        self.gain_state = [[[BiquadState::default(); MAX_SECTIONS]; 2]; NUM_BANDS];
        self.designed = [[f32::NAN; 2]; NUM_BANDS];
        for lines in &mut self.gain_line {
            lines.iter_mut().for_each(DelayLine::reset);
        }
    }

    /// Takes the per-block settings. `block_len` is in base-rate samples and sets how far the
    /// crossovers glide towards their targets.
    pub fn set_targets(&mut self, targets: &[BandTarget; NUM_BANDS], block_len: usize) {
        let rate = self.os_rate() as f64;
        let factor = 1 << self.os_stages;
        let glide = 1.0 - (-(block_len as f64) / (0.02 * self.sample_rate as f64)).exp();
        let mut edges = [None; NUM_BANDS];

        for i in 0..NUM_BANDS {
            let t = &targets[i];
            let was_used = self.targets[i].used;
            self.targets[i] = *t;
            if !t.used {
                self.run[i].active = false;
                continue;
            }
            if !was_used {
                // A new band starts where it was placed, with fresh state
                self.edges[i] = t.edges;
                self.reset_band(i);
            } else {
                let e = &mut self.edges[i];
                let step = |cur: f64, target: f64| {
                    if (target / cur).log2().abs() < 1e-4 {
                        target
                    } else {
                        cur * (target / cur).powf(glide)
                    }
                };
                e.lo = step(e.lo, t.edges.lo);
                e.hi = step(e.hi, t.edges.hi);
                e.slope_lo = t.edges.slope_lo;
                e.slope_hi = t.edges.slope_hi;
            }
            edges[i] = Some(self.edges[i]);

            let center = crate::params::center_of(self.edges[i].lo as f32, self.edges[i].hi as f32);
            let (attack, release, detector) = band_times(t.attack_pct, t.release_pct, center);
            let c = |s: f32| time_coef(s as f64, rate) as f32;
            let la = (t.lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS) / 1000.0 * self.sample_rate).round() as usize;
            let pan_db = |k: f32| 20.0 * k.max(1e-4).log10();
            self.run[i] = BandRun {
                active: !t.bypass,
                mute: t.mute,
                solo: t.solo,
                audition: t.audition,
                threshold: t.threshold,
                range: t.range,
                expand: t.expand,
                ratio: t.ratio,
                knee: t.knee,
                attack: c(attack),
                release: c(release),
                detector: c(detector),
                gain_delay: if self.lookahead_on {
                    self.max_lookahead.saturating_sub(la) * factor
                } else {
                    0
                },
                static_mid: t.level_db + if t.pan > 0.0 { pan_db(1.0 - t.pan) } else { 0.0 },
                static_side: t.level_db + if t.pan < 0.0 { pan_db(1.0 + t.pan) } else { 0.0 },
                sc_free: t.sc_free,
                sc_ext: t.sc_ext,
                link: t.link.clamp(0.0, 2.0),
                link_side: t.link_side,
            };
            for line in &mut self.gain_line[i] {
                line.set_delay(self.run[i].gain_delay);
            }

            if t.sc_free && self.built_free[i] != (t.sc_lo, t.sc_hi) {
                self.built_free[i] = (t.sc_lo, t.sc_hi);
                let mut sos = Sos::identity();
                let mut part = Sos::identity();
                for (shape, freq) in [(Shape::LowCut, t.sc_lo), (Shape::HighCut, t.sc_hi.max(t.sc_lo))] {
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
                    part.sections().iter().for_each(|s| sos.push(*s));
                }
                self.free_sos[i] = sos;
            }
        }

        if edges != self.built_edges {
            let old = self.layout;
            self.layout = Layout::build(&edges, rate);
            for i in 0..NUM_BANDS {
                if edges[i] != self.built_edges[i] {
                    if let Some(e) = &edges[i] {
                        self.shapes[i] = GainShape::new(e, rate);
                    }
                    self.designed[i] = [f32::NAN; 2];
                }
            }
            // Bands whose filter structure changed start from a clean state
            for i in 0..NUM_BANDS {
                let (a, b) = (&old.bands[i], &self.layout.bands[i]);
                if a.lo != b.lo || a.hi != b.hi {
                    for s in self.audio.iter_mut().chain(self.detect.iter_mut()).chain(self.external.iter_mut()) {
                        s.reset_band(i);
                    }
                }
            }
            self.built_edges = edges;
        }

        let active = |r: &BandRun| r.active;
        self.any_solo = self.run.iter().any(|r| active(r) && r.solo);
        self.any_audition = self.run.iter().any(|r| active(r) && r.audition);
        self.need_detect = self.lookahead_on && self.run.iter().any(|r| active(r) && !r.sc_free && !r.sc_ext);
        self.need_external = self.run.iter().any(|r| active(r) && !r.sc_free && r.sc_ext);
        self.need_sc = self.run.iter().any(|r| active(r) && r.sc_ext);
        self.need_band_audio = self.any_solo
            || (!self.lookahead_on && self.run.iter().any(|r| active(r) && !r.sc_free && !r.sc_ext));
    }

    fn reset_band(&mut self, i: usize) {
        for s in self.audio.iter_mut().chain(self.detect.iter_mut()).chain(self.external.iter_mut()) {
            s.reset_band(i);
        }
        self.free[i] = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.mean_square[i] = [0.0; 4];
        self.gain[i] = [0.0; 2];
        self.gain_line[i].iter_mut().for_each(DelayLine::reset);
        self.gain_state[i] = [[BiquadState::default(); MAX_SECTIONS]; 2];
        self.designed[i] = [f32::NAN; 2];
        self.statics[i] = [self.targets[i].level_db; 2];
    }

    pub fn take_meters(&mut self) -> Meters {
        std::mem::replace(&mut self.meters, Meters::empty())
    }

    /// The input delayed by the plugin latency, for bypassing.
    #[inline]
    pub fn bypass_signal(&mut self, input: [f32; 2]) -> [f32; 2] {
        [self.dry_delay[0].process(input[0]), self.dry_delay[1].process(input[1])]
    }

    /// Processes one base-rate frame. `mix` is 0..2.
    #[inline]
    pub fn process(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>, mix: f32) -> [f32; 2] {
        let channels = if self.stereo { 2 } else { 1 };
        let sc = sidechain.unwrap_or([0.0; 2]);
        if self.os_stages == 0 {
            return self.process_core(input, sc, mix);
        }
        let factor = 1 << self.os_stages;
        let mut up = [[0.0f32; MAX_OS_FACTOR]; 2];
        let mut up_sc = [[0.0f32; MAX_OS_FACTOR]; 2];
        for c in 0..channels {
            up[c][..factor].copy_from_slice(self.os[c].upsample(input[c]));
            if self.need_sc {
                up_sc[c][..factor].copy_from_slice(self.os_sc[c].upsample(sc[c]));
            }
        }
        for k in 0..factor {
            let y = self.process_core([up[0][k], up[1][k]], [up_sc[0][k], up_sc[1][k]], mix);
            for c in 0..channels {
                up[c][k] = y[c];
            }
        }
        let mut out = [0.0; 2];
        for c in 0..channels {
            self.os[c].upsample_buffer().copy_from_slice(&up[c][..factor]);
            out[c] = self.os[c].downsample();
            if self.need_sc {
                let _ = self.os_sc[c].downsample();
            }
        }
        if channels == 1 {
            out[1] = out[0];
        }
        out
    }

    #[inline]
    fn process_core(&mut self, x: [f32; 2], sc: [f32; 2], mix: f32) -> [f32; 2] {
        let channels = if self.stereo { 2 } else { 1 };
        let layout = &self.layout;

        // Band signals of the (possibly delayed) audio, and of the detection sources
        let mut xd = [0.0f64; 2];
        let mut band = [[0.0f64; NUM_BANDS]; 2];
        let mut det_int = [[0.0f64; NUM_BANDS]; 2];
        let mut det_ext = [[0.0f64; NUM_BANDS]; 2];
        for c in 0..channels {
            xd[c] = self.audio_delay[c].process(x[c]) as f64;
            if self.need_band_audio {
                self.audio[c].process(layout, xd[c], &mut band[c]);
            }
            if self.need_detect {
                self.detect[c].process(layout, x[c] as f64, &mut det_int[c]);
            } else {
                det_int[c] = band[c];
            }
            if self.need_external {
                self.external[c].process(layout, sc[c] as f64, &mut det_ext[c]);
            }
        }

        // The bands' gain filters run in series on the (delayed) audio
        let mut y = xd;
        let mut solo = [0.0f64; 2];
        let mut audition = [0.0f64; 2];
        let static_coef = self.static_coef;

        for &i in &layout.order[..layout.count] {
            let r = self.run[i];
            if !r.active {
                continue;
            }

            // Trigger signal
            let mut s = [0.0f32; 2];
            for c in 0..channels {
                s[c] = if r.sc_free {
                    let src = if r.sc_ext { sc[c] } else { x[c] } as f64;
                    self.free_sos[i].process(&mut self.free[i][c], src) as f32
                } else if r.sc_ext {
                    det_ext[c][i] as f32
                } else {
                    det_int[c][i] as f32
                };
            }
            if !self.stereo {
                s[1] = s[0];
            }

            // Levels (mean square, calibrated so a sine reads its peak level)
            let ms = &mut self.mean_square[i];
            let mid = 0.5 * (s[0] + s[1]);
            let side = 0.5 * (s[0] - s[1]);
            for (m, v) in ms.iter_mut().zip([s[0], s[1], mid, side]) {
                *m += (v * v - *m) * r.detector;
            }
            let db = |m: f32| 10.0 * (2.0 * m + 1e-20).log10();
            let lvl = [db(ms[0]), db(ms[1])];
            let gc = |level: f32| gain_computer(level, r.threshold, r.ratio, r.knee, r.range, r.expand);

            // Target gains per processing channel, in L/R or M/S
            let linked = lvl[0].max(lvl[1]);
            let (targets, mid_side) = if !self.stereo {
                ([gc(lvl[0]), 0.0], false)
            } else if r.link <= 1.0 {
                let t = r.link;
                ([gc(lvl[0] + (linked - lvl[0]) * t), gc(lvl[1] + (linked - lvl[1]) * t)], false)
            } else {
                let t = r.link - 1.0;
                let g_link = gc(linked);
                if r.link_side {
                    let g_side = gc(db(ms[3]));
                    ([g_link * (1.0 - t), g_link + (g_side - g_link) * t], true)
                } else {
                    let g_mid = gc(db(ms[2]));
                    ([g_link + (g_mid - g_link) * t, g_link * (1.0 - t)], true)
                }
            };

            let mut g = [0.0f32; 2];
            for c in 0..2 {
                let cur = &mut self.gain[i][c];
                let coef = if targets[c].abs() > cur.abs() { r.attack } else { r.release };
                *cur += (targets[c] - *cur) * coef;
                g[c] = self.gain_line[i][c].process(*cur);
            }
            let meter_gain = if g[0].abs() >= g[1].abs() || !self.stereo { g[0] } else { g[1] };
            if meter_gain.abs() > self.meters.gain_db[i].abs() {
                self.meters.gain_db[i] = meter_gain;
            }
            self.meters.detector_db[i] = self.meters.detector_db[i].max(linked);

            let st = &mut self.statics[i];
            st[0] += (r.static_mid - st[0]) * static_coef;
            st[1] += (r.static_side - st[1]) * static_coef;

            // Total band gain per processing channel. Mid/side filtering is needed for mid/side
            // linking and for a mid/side output balance; otherwise the band filters L and R.
            let ms_domain = self.stereo && (mid_side || (st[0] - st[1]).abs() > 0.01);
            let mut total = if !self.stereo {
                [g[0] + st[0], 0.0]
            } else if ms_domain {
                let (dm, ds) = if mid_side { (g[0], g[1]) } else { (0.5 * (g[0] + g[1]), 0.5 * (g[0] + g[1])) };
                [dm + st[0], ds + st[1]]
            } else {
                [g[0] + st[0], g[1] + st[0]]
            };
            // Mix scales all gain changes, static and dynamic
            for t in &mut total {
                *t = if r.mute { -80.0 } else { (*t * mix).clamp(-80.0, 48.0) };
            }
            if ms_domain != self.domain_ms[i] {
                self.domain_ms[i] = ms_domain;
                self.designed[i] = [f32::NAN; 2];
            }
            for c in 0..channels {
                let designed = self.designed[i][c];
                if designed.is_nan() || (total[c] - designed).abs() >= 0.02 {
                    let was_empty = self.gain_sos[i][c].is_empty();
                    self.shapes[i].design(total[c], &mut self.gain_sos[i][c]);
                    if was_empty {
                        self.gain_state[i][c] = [BiquadState::default(); MAX_SECTIONS];
                    }
                    self.designed[i][c] = total[c];
                }
            }

            // Solo plays the band's own signal at its current gain
            if r.solo {
                let lin = |d: f32| 10f64.powf(d as f64 / 20.0);
                for c in 0..channels {
                    solo[c] += band[c][i] * lin(total[if ms_domain { 0 } else { c }]);
                }
            }
            if r.audition {
                for c in 0..channels {
                    audition[c] += s[c] as f64;
                }
            }

            let sos = &self.gain_sos[i];
            let state = &mut self.gain_state[i];
            if ms_domain {
                let m = sos[0].process(&mut state[0], 0.5 * (y[0] + y[1]));
                let s2 = sos[1].process(&mut state[1], 0.5 * (y[0] - y[1]));
                y = [m + s2, m - s2];
            } else {
                for c in 0..channels {
                    y[c] = sos[c].process(&mut state[c], y[c]);
                }
            }
        }

        let mut out = [0.0f32; 2];
        for c in 0..channels {
            out[c] = if self.any_audition {
                audition[c]
            } else if self.any_solo {
                solo[c]
            } else {
                y[c]
            } as f32;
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
    use crate::params::{MAX_FREQ, MIN_FREQ};

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, n: usize) -> impl Iterator<Item = f32> {
        (0..n).map(move |i| amp * (std::f32::consts::TAU * freq * i as f32 / SR).sin())
    }

    fn band(lo: f64, hi: f64) -> BandTarget {
        BandTarget {
            used: true,
            edges: BandEdges {
                lo,
                hi,
                slope_lo: 24.0,
                slope_hi: 24.0,
            },
            ..BandTarget::default()
        }
    }

    /// Runs a signal through and returns the peak of the second half of the output.
    fn run(engine: &mut Engine, targets: &[BandTarget; NUM_BANDS], input: impl Iterator<Item = f32>) -> f32 {
        let samples: Vec<f32> = input.collect();
        let mut peak = 0.0f32;
        for (k, chunk) in samples.chunks(32).enumerate() {
            engine.set_targets(targets, chunk.len());
            for &x in chunk {
                let y = engine.process([x, x], None, 1.0);
                if k * 32 > samples.len() / 2 {
                    peak = peak.max(y[0].abs());
                }
            }
        }
        peak
    }

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn gain_computer_covers_all_four_dynamics_types() {
        // Downward compression: 4:1 above -20
        assert!((gain_computer(-10.0, -20.0, 4.0, 0.0, -30.0, false) + 7.5).abs() < 1e-4);
        assert_eq!(gain_computer(-30.0, -20.0, 4.0, 0.0, -30.0, false), 0.0);
        // Range caps it
        assert!((gain_computer(0.0, -20.0, 4.0, 0.0, -6.0, false) + 6.0).abs() < 1e-4);
        // Upward compression lifts below the threshold
        assert!((gain_computer(-30.0, -20.0, 2.0, 0.0, 12.0, false) - 5.0).abs() < 1e-4);
        assert_eq!(gain_computer(-10.0, -20.0, 2.0, 0.0, 12.0, false), 0.0);
        // Downward expansion attenuates below the threshold
        assert!((gain_computer(-30.0, -20.0, 2.0, 0.0, -40.0, true) + 10.0).abs() < 1e-4);
        assert_eq!(gain_computer(-10.0, -20.0, 2.0, 0.0, -40.0, true), 0.0);
        // Upward expansion boosts above the threshold
        assert!((gain_computer(-15.0, -20.0, 2.0, 0.0, 12.0, true) - 5.0).abs() < 1e-4);
        assert_eq!(gain_computer(-25.0, -20.0, 2.0, 0.0, 12.0, true), 0.0);
        // Zero range does nothing
        assert_eq!(gain_computer(0.0, -20.0, 4.0, 0.0, 0.0, false), 0.0);
    }

    #[test]
    fn idle_bands_are_perfectly_transparent() {
        for lookahead in [false, true] {
            let mut e = Engine::new(SR, true);
            let latency = e.configure(0, lookahead);
            let mut t = [BandTarget::default(); NUM_BANDS];
            t[0] = BandTarget { range: 0.0, ..band(200.0, 2000.0) };
            t[1] = BandTarget { range: 0.0, ..band(2000.0, MAX_FREQ as f64) };
            t[2] = BandTarget { range: 0.0, ..band(40.0, 100.0) };
            let input: Vec<f32> = (0..4800).map(|i| ((i * 7919) % 1000) as f32 / 500.0 - 1.0).collect();
            let mut out = Vec::new();
            for chunk in input.chunks(32) {
                e.set_targets(&t, chunk.len());
                out.extend(chunk.iter().map(|&x| e.process([x, x], None, 1.0)[0]));
            }
            let err = (latency..input.len())
                .map(|i| (out[i] - input[i - latency]).abs())
                .fold(0.0f32, f32::max);
            assert!(err < 1e-5, "lookahead {lookahead}: error {err}");
        }
    }

    #[test]
    fn compression_only_affects_the_band() {
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        let mut t = [BandTarget::default(); NUM_BANDS];
        t[0] = BandTarget {
            threshold: -30.0,
            ratio: RATIO_MAX,
            range: -12.0,
            knee: 0.0,
            ..band(500.0, 2000.0)
        };
        // 6 kHz has a sample on every peak at 48 kHz, so sample peaks read true levels
        let outside = db(run(&mut e, &t, sine(6000.0, 0.5, 48_000)));
        e.reset();
        let inside = db(run(&mut e, &t, sine(1000.0, 0.5, 48_000)));
        assert!((inside - (db(0.5) - 12.0)).abs() < 1.0, "inside {inside}");
        assert!((outside - db(0.5)).abs() < 0.3, "outside {outside}");
    }

    #[test]
    fn equal_gains_on_a_snapped_chain_are_exact() {
        // Static level of -6 dB on every band of a full-spectrum split acts as plain gain
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        let mut t = [BandTarget::default(); NUM_BANDS];
        let edges = [MIN_FREQ as f64, 150.0, 1200.0, 6000.0, MAX_FREQ as f64];
        for k in 0..4 {
            t[k] = BandTarget {
                range: 0.0,
                level_db: -6.0,
                ..band(edges[k], edges[k + 1])
            };
        }
        for f in [60.0, 150.0, 1200.0, 3000.0, 6000.0] {
            e.reset();
            let out = db(run(&mut e, &t, sine(f, 0.5, 24_000)));
            assert!((out - (db(0.5) - 6.0)).abs() < 0.05, "{f} Hz: {out}");
        }
    }

    #[test]
    fn upward_expansion_and_mute_and_solo() {
        let mut e = Engine::new(SR, true);
        e.configure(0, false);
        let mut t = [BandTarget::default(); NUM_BANDS];
        t[0] = BandTarget {
            threshold: -30.0,
            ratio: 2.0,
            range: 6.0,
            expand: true,
            knee: 0.0,
            ..band(500.0, 2000.0)
        };
        let boosted = db(run(&mut e, &t, sine(1000.0, 0.1, 48_000)));
        assert!((boosted - (db(0.1) + 6.0)).abs() < 0.7, "{boosted}");

        // Muting removes the band's frequencies
        t[0].mute = true;
        e.reset();
        let muted = db(run(&mut e, &t, sine(1000.0, 0.1, 48_000)));
        assert!(muted < db(0.1) - 30.0, "{muted}");

        // Solo plays only the band
        t[0].mute = false;
        t[0].range = 0.0;
        t[0].solo = true;
        e.reset();
        let soloed_out = db(run(&mut e, &t, sine(6000.0, 0.1, 24_000)));
        assert!(soloed_out < db(0.1) - 30.0, "{soloed_out}");
    }

    #[test]
    fn oversampling_and_lookahead_keep_alignment() {
        let mut e = Engine::new(SR, true);
        let latency = e.configure(2, true);
        assert_eq!(latency, latency_for_stages(2) + 960);
        let mut t = [BandTarget::default(); NUM_BANDS];
        t[0] = BandTarget { range: 0.0, ..band(300.0, 3000.0) };
        let input: Vec<f32> = sine(997.0, 0.5, 8000).collect();
        let mut out = Vec::new();
        for chunk in input.chunks(32) {
            e.set_targets(&t, chunk.len());
            out.extend(chunk.iter().map(|&x| e.process([x, x], None, 1.0)[0]));
        }
        let err = (4000..input.len())
            .map(|i| (out[i] - input[i - latency]).abs())
            .fold(0.0f32, f32::max);
        assert!(err < 0.01, "error {err}");
    }

    #[test]
    fn lookahead_catches_transients() {
        // A burst after silence: with lookahead the gain is already down when it arrives
        let burst = |e: &mut Engine, la: f32| {
            let mut t = [BandTarget::default(); NUM_BANDS];
            t[0] = BandTarget {
                threshold: -30.0,
                ratio: RATIO_MAX,
                range: -20.0,
                knee: 0.0,
                attack_pct: 30.0,
                lookahead_ms: la,
                ..band(MIN_FREQ as f64, MAX_FREQ as f64)
            };
            let latency = e.latency();
            let mut first = 0.0f32;
            let n = 9600;
            for k in 0..n / 32 {
                e.set_targets(&t, 32);
                for j in 0..32 {
                    let i = k * 32 + j;
                    let x = if i >= 4800 { 0.5 * (i as f32 * 0.13).sin() } else { 0.0 };
                    let y = e.process([x, x], None, 1.0)[0];
                    if i >= 4800 + latency && i < 4800 + latency + 48 {
                        first = first.max(y.abs());
                    }
                }
            }
            first
        };
        let mut e = Engine::new(SR, true);
        e.configure(0, true);
        let with = burst(&mut e, 10.0);
        let mut e = Engine::new(SR, true);
        e.configure(0, true);
        let without = burst(&mut e, 0.0);
        assert!(with < without * 0.5, "with {with}, without {without}");
    }

    /// `cargo test --release -p terrace cpu_load -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cpu_load() {
        let edges = [MIN_FREQ as f64, 80.0, 250.0, 800.0, 2500.0, 7000.0, MAX_FREQ as f64];
        for (os, lookahead) in [(0, false), (0, true), (2, true)] {
            let mut e = Engine::new(SR, true);
            e.configure(os, lookahead);
            let t: [BandTarget; NUM_BANDS] = std::array::from_fn(|k| BandTarget {
                threshold: -30.0,
                ratio: 4.0,
                attack_pct: 20.0,
                release_pct: 30.0,
                ..band(edges[k], edges[k + 1])
            });
            let seconds = 10;
            let n = SR as usize * seconds;
            let start = std::time::Instant::now();
            let mut acc = 0.0f32;
            for k in 0..n / 32 {
                e.set_targets(&t, 32);
                for j in 0..32 {
                    let i = (k * 32 + j) as f32;
                    let x = 0.5 * (i * 0.01).sin() * (i * 0.0001).sin();
                    acc += e.process([x, -x], None, 1.0)[0];
                }
            }
            let elapsed = start.elapsed().as_secs_f64();
            eprintln!(
                "6 bands, {}x OS, lookahead {lookahead}: {:.2}% of one core ({acc})",
                1 << os,
                elapsed / seconds as f64 * 100.0
            );
        }
    }
}