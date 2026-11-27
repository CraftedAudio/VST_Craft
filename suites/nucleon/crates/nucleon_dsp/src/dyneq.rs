//! The Dynamic EQ module: six nodes per channel set whose gain moves with the level of the
//! frequency region they work on.
//!
//! Each node listens to its own region (a band-pass around a bell, a low-pass under a low
//! shelf, a high-pass over a high shelf). Above the threshold the node moves:
//!
//! | Mode | Positive gain                | Negative gain                 |
//! |------|------------------------------|-------------------------------|
//! | Up   | from 0 dB toward the gain    | from the gain toward 0 dB     |
//! | Down | from the gain toward 0 dB    | from 0 dB toward the gain     |
//!
//! The move is complete [`FULL_RANGE_DB`] above the threshold (with a soft knee). The Offset
//! adds a static gain. **Analog** mode filters with minimum-phase IIR bands updated every few
//! samples; **Digital** mode applies the same curve as a zero-phase spectral gain (linear phase,
//! with the STFT's latency).

use crate::channels::{ChannelMode, Router};
use crate::stft::Stft;
use crate::util::{block_coef, gain_to_db, MAX_BLOCK};
use craft_dsp::filter::shelf::{prewarp, push_high_shelf};
use craft_dsp::filter::{design_band, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
use std::f64::consts::PI;

pub const NODES: usize = 6;
pub const FULL_RANGE_DB: f32 = 12.0;
const KNEE_DB: f32 = 6.0;
const SUB: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DynShape {
    #[default]
    Bell,
    ProportionalQ,
    BandShelf,
    GentleLow,
    GentleHigh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DynDirection {
    Up,
    #[default]
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynNode {
    pub on: bool,
    pub shape: DynShape,
    pub freq: f32,
    /// The node's target gain (-30..15 dB).
    pub gain: f32,
    pub q: f32,
    pub threshold: f32,
    pub direction: DynDirection,
    /// Attack and release follow the node frequency.
    pub auto_scale: bool,
    pub attack_ms: f32,
    pub release_ms: f32,
    /// Static gain added on top.
    pub offset: f32,
}

impl Default for DynNode {
    fn default() -> Self {
        Self {
            on: false,
            shape: DynShape::Bell,
            freq: 1000.0,
            gain: 0.0,
            q: 1.0,
            threshold: -20.0,
            direction: DynDirection::Down,
            auto_scale: true,
            attack_ms: 10.0,
            release_ms: 100.0,
            offset: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynEqSettings {
    pub mode: ChannelMode,
    pub digital: bool,
    pub lanes: [[DynNode; NODES]; 2],
    pub lane_on: [bool; 2],
    pub solo_lane: Option<usize>,
    pub solo: Option<(f32, f32)>,
}

impl Default for DynEqSettings {
    fn default() -> Self {
        Self { mode: ChannelMode::Stereo, digital: false, lanes: [[DynNode::default(); NODES]; 2], lane_on: [true; 2], solo_lane: None, solo: None }
    }
}

/// The dynamic share (0..1) for a detector level.
fn amount(level_db: f32, threshold: f32) -> f32 {
    let over = level_db - threshold;
    let soft = if over <= -KNEE_DB / 2.0 {
        0.0
    } else if over < KNEE_DB / 2.0 {
        (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB)
    } else {
        over
    };
    (soft / FULL_RANGE_DB).clamp(0.0, 1.0)
}

/// The gain a node applies for a dynamic share `a`.
pub fn node_gain(n: &DynNode, a: f32) -> f32 {
    let g = n.gain;
    let dynamic = match (n.direction, g >= 0.0) {
        (DynDirection::Up, true) | (DynDirection::Down, false) => g * a,
        _ => g * (1.0 - a),
    };
    dynamic + n.offset
}

/// Designs a node's filter for an applied gain.
pub fn design(n: &DynNode, gain_db: f32, sr: f64, out: &mut Sos) {
    out.clear();
    if gain_db.abs() < 1e-3 {
        return;
    }
    let f = (n.freq as f64).clamp(10.0, sr * 0.49);
    let q = n.q.clamp(0.1, 30.0) as f64;
    let g = gain_db as f64;
    let mut push = |shape: Shape, q: f64, slope: f64| {
        let mut s = Sos::identity();
        design_band(&BandDesign { shape, freq: f, gain_db: g, q, slope_db: slope }, sr, &mut s);
        for b in s.sections() {
            out.push(*b);
        }
    };
    match n.shape {
        DynShape::Bell => push(Shape::Bell, q, 12.0),
        DynShape::ProportionalQ => push(Shape::Bell, crate::eq::proportional_q(q as f32, gain_db) as f64, 12.0),
        DynShape::GentleLow => push(Shape::LowShelf, 1.0, 6.0),
        DynShape::GentleHigh => push(Shape::HighShelf, 1.0, 6.0),
        DynShape::BandShelf => {
            let half = (2.0 / q).clamp(0.3, 8.0) / 2.0;
            let lin = 10f64.powf(g / 20.0);
            push_high_shelf(out, prewarp(f / 2f64.powf(half), sr), 2, lin);
            let hi = f * 2f64.powf(half);
            if hi < sr * 0.49 {
                push_high_shelf(out, prewarp(hi, sr), 2, 1.0 / lin);
            }
        }
    }
}

/// The detection filter for a node's region.
fn detector_design(n: &DynNode, sr: f64) -> Sos {
    let mut s = Sos::identity();
    let f = (n.freq as f64).clamp(20.0, sr * 0.45);
    let (shape, q) = match n.shape {
        DynShape::GentleLow => (Shape::HighCut, 1.0),
        DynShape::GentleHigh => (Shape::LowCut, 1.0),
        _ => (Shape::BandPass, (n.q as f64).clamp(0.5, 8.0)),
    };
    design_band(&BandDesign { shape, freq: f, gain_db: 0.0, q, slope_db: 12.0 }, sr, &mut s);
    s
}

/// Attack and release times in ms (Auto Scale: slower for lower frequencies).
fn times(n: &DynNode) -> (f32, f32) {
    if n.auto_scale {
        let attack = (2000.0 / n.freq.max(20.0)).clamp(1.0, 40.0);
        (attack, (attack * 10.0).clamp(30.0, 500.0))
    } else {
        (n.attack_ms.max(0.1), n.release_ms.max(1.0))
    }
}

#[derive(Clone, Copy)]
struct NodeState {
    det_sos: Sos,
    det_key: Option<(DynShape, u32, u32)>,
    det_state: [[BiquadState; 4]; 2],
    env: f32,
    share: f32,
    applied: f32,
    designed: Option<(DynShape, u32, u32, u32)>,
    sos: Sos,
    state: [[BiquadState; MAX_SECTIONS]; 2],
}

impl Default for NodeState {
    fn default() -> Self {
        Self {
            det_sos: Sos::identity(),
            det_key: None,
            det_state: Default::default(),
            env: 0.0,
            share: 0.0,
            applied: 0.0,
            designed: None,
            sos: Sos::identity(),
            state: [[BiquadState::default(); MAX_SECTIONS]; 2],
        }
    }
}

/// Live values for the node HUD.
#[derive(Debug, Clone, Copy, Default)]
pub struct NodeMeter {
    pub level_db: f32,
    /// Gain the node applies right now.
    pub gain_db: f32,
}

pub struct DynamicEq {
    sr: f32,
    settings: DynEqSettings,
    router: Router,
    nodes: [[NodeState; NODES]; 2],
    stft: [Stft; 2],
    gains: [Vec<f32>; 2],
    pub meters: [[NodeMeter; NODES]; 2],
    solo: Option<(f32, f32)>,
    solo_sos: Sos,
    solo_state: [[BiquadState; 4]; 2],
}

impl DynamicEq {
    pub fn new(sample_rate: f32) -> Self {
        let n = Stft::size_for(2048, sample_rate);
        Self {
            sr: sample_rate,
            settings: DynEqSettings::default(),
            router: Router::new(sample_rate),
            nodes: [[NodeState::default(); NODES]; 2],
            stft: [Stft::new(n, 2), Stft::new(n, 2)],
            gains: [vec![1.0; n / 2 + 1], vec![1.0; n / 2 + 1]],
            meters: [[NodeMeter::default(); NODES]; 2],
            solo: None,
            solo_sos: Sos::identity(),
            solo_state: Default::default(),
        }
    }

    pub fn digital_latency(&self) -> usize {
        self.stft[0].latency()
    }

    pub fn latency(&self) -> usize {
        if self.settings.digital {
            self.digital_latency()
        } else {
            0
        }
    }

    pub fn reset(&mut self) {
        self.router.reset();
        for lane in &mut self.nodes {
            for n in lane.iter_mut() {
                *n = NodeState::default();
            }
        }
        self.stft.iter_mut().for_each(Stft::reset);
        self.solo_state = Default::default();
    }

    pub fn set(&mut self, s: &DynEqSettings) {
        let mut s = *s;
        for lane in 0..2 {
            if !s.lane_on[lane] {
                s.lanes[lane].iter_mut().for_each(|n| n.on = false);
            }
        }
        if s.digital != self.settings.digital || s.mode != self.settings.mode {
            self.reset();
        }
        if s.solo != self.solo {
            self.solo = s.solo;
            if let Some((f, q)) = s.solo {
                design_band(&BandDesign { shape: Shape::BandPass, freq: f as f64, gain_db: 0.0, q: q as f64, slope_db: 12.0 }, self.sr as f64, &mut self.solo_sos);
            }
        }
        self.settings = s;
    }

    /// Runs the detectors of a lane over `start..start + n` and updates the node gains.
    fn detect(&mut self, lane: usize, chans: usize, start: usize, n: usize) {
        let sr = self.sr;
        let nodes = self.settings.lanes[lane];
        let [a, b] = self.router.lane(lane);
        for (k, node) in nodes.iter().enumerate() {
            let st = &mut self.nodes[lane][k];
            if !node.on {
                st.applied = 0.0;
                st.share = 0.0;
                self.meters[lane][k] = NodeMeter { level_db: -120.0, gain_db: 0.0 };
                continue;
            }
            let key = (node.shape, node.freq.to_bits(), node.q.to_bits());
            if st.det_key != Some(key) {
                st.det_sos = detector_design(node, sr as f64);
                st.det_key = Some(key);
            }
            let (attack, release) = times(node);
            let ca = block_coef(attack * 0.25, sr, 1);
            let cr = block_coef(release * 0.25, sr, 1);
            let [s0, s1] = &mut st.det_state;
            for i in start..start + n {
                let mut x = st.det_sos.process(s0, a[i] as f64).abs() as f32;
                if chans == 2 {
                    x = x.max(st.det_sos.process(s1, b[i] as f64).abs() as f32);
                }
                let c = if x > st.env { ca } else { cr };
                st.env += (x - st.env) * c;
            }
            // +3 dB: band-limited sines read their peak like the input meters
            let level = gain_to_db(st.env * std::f32::consts::SQRT_2) - 3.0;
            let target = amount(level, node.threshold);
            let c = if target > st.share { block_coef(attack, sr, n) } else { block_coef(release, sr, n) };
            st.share += (target - st.share) * c;
            st.applied = node_gain(node, st.share);
            self.meters[lane][k] = NodeMeter { level_db: level, gain_db: st.applied };
        }
    }

    fn filter_analog(&mut self, lane: usize, chans: usize, start: usize, n: usize) {
        let sr = self.sr as f64;
        let nodes = self.settings.lanes[lane];
        let [a, b] = self.router.lane(lane);
        for (k, node) in nodes.iter().enumerate() {
            let st = &mut self.nodes[lane][k];
            if !node.on {
                continue;
            }
            let key = (node.shape, node.freq.to_bits(), node.q.to_bits(), st.applied.to_bits());
            if st.designed != Some(key) {
                if st.designed.is_some_and(|d| d.0 != node.shape) {
                    st.state = [[BiquadState::default(); MAX_SECTIONS]; 2];
                }
                design(node, st.applied, sr, &mut st.sos);
                st.designed = Some(key);
            }
            if st.sos.is_empty() {
                continue;
            }
            let [s0, s1] = &mut st.state;
            for x in a[start..start + n].iter_mut() {
                *x = st.sos.process(s0, *x as f64) as f32;
            }
            if chans == 2 {
                for x in b[start..start + n].iter_mut() {
                    *x = st.sos.process(s1, *x as f64) as f32;
                }
            }
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(MAX_BLOCK);
        let s = self.settings;
        self.router.split(s.mode, &l[..n], &r[..n]);
        let chans = s.mode.lane_channels();
        for lane in 0..s.mode.lanes() {
            if s.digital {
                // Detect over the whole block, then apply the curve as a spectral gain
                self.detect(lane, chans, 0, n);
                let sr = self.sr as f64;
                let nodes = s.lanes[lane];
                let applied: [f32; NODES] = std::array::from_fn(|k| self.nodes[lane][k].applied);
                let gains = &mut self.gains[lane];
                let stft = &mut self.stft[lane];
                let bin_hz = sr / stft.n() as f64;
                let [a, b] = self.router.lane(lane);
                let mut sos = Sos::identity();
                let mut io: [&mut [f32]; 2] = [&mut a[..n], &mut b[..n]];
                let io = &mut io[..chans];
                stft.process(io, |spec| {
                    gains.fill(1.0);
                    for (k, node) in nodes.iter().enumerate() {
                        if !node.on || applied[k].abs() < 1e-3 {
                            continue;
                        }
                        // Designed at 16x the rate, so the curve keeps its analog shape
                        design(node, applied[k], sr * 16.0, &mut sos);
                        for (j, g) in gains.iter_mut().enumerate() {
                            let w = 2.0 * PI * (j as f64 * bin_hz).max(1.0) / (sr * 16.0);
                            *g *= sos.response_at(w).norm() as f32;
                        }
                    }
                    for ch in spec.iter_mut() {
                        for (c, g) in ch.iter_mut().zip(gains.iter()) {
                            *c *= *g;
                        }
                    }
                });
            } else {
                let mut start = 0;
                while start < n {
                    let m = SUB.min(n - start);
                    self.detect(lane, chans, start, m);
                    self.filter_analog(lane, chans, start, m);
                    start += m;
                }
            }
        }
        self.router.merge(&mut l[..n], &mut r[..n], s.solo_lane);
        if self.solo.is_some() {
            let [s0, s1] = &mut self.solo_state;
            for i in 0..n {
                l[i] = self.solo_sos.process(s0, l[i] as f64) as f32;
                r[i] = self.solo_sos.process(s1, r[i] as f64) as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn run(eq: &mut DynamicEq, freq: f32, amp: f32) -> f32 {
        eq.reset();
        let total = 48_000 * 2;
        let lat = eq.latency();
        let input: Vec<f32> = (0..total).map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / SR).sin()).collect();
        let (mut l, mut r) = (input.clone(), input.clone());
        let mut start = 0;
        while start < total {
            let end = (start + MAX_BLOCK).min(total);
            eq.process(&mut l[start..end], &mut r[start..end]);
            start = end;
        }
        let from = total - 12_000;
        let po = l[from..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let pi = input[from - lat..total - lat].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        20.0 * (po / pi).log10()
    }

    #[test]
    fn down_cut_only_acts_on_loud_signals() {
        for digital in [false, true] {
            let mut eq = DynamicEq::new(SR);
            let mut s = DynEqSettings { digital, ..Default::default() };
            s.lanes[0][0] = DynNode { on: true, freq: 2000.0, gain: -9.0, q: 1.0, threshold: -30.0, ..Default::default() };
            eq.set(&s);
            let loud = run(&mut eq, 2000.0, 0.5);
            let quiet = run(&mut eq, 2000.0, 0.003);
            assert!(loud < -7.0, "digital {digital}: loud {loud}");
            assert!(quiet.abs() < 0.3, "digital {digital}: quiet {quiet}");
        }
    }

    #[test]
    fn up_boost_lifts_loud_signals() {
        let mut eq = DynamicEq::new(SR);
        let mut s = DynEqSettings::default();
        s.lanes[0][0] = DynNode { on: true, freq: 200.0, gain: 6.0, threshold: -30.0, direction: DynDirection::Up, ..Default::default() };
        eq.set(&s);
        assert!(run(&mut eq, 200.0, 0.5) > 5.0);
        assert!(run(&mut eq, 200.0, 0.002).abs() < 0.3);
    }

    #[test]
    fn gain_table() {
        let n = DynNode { gain: -6.0, offset: 1.0, direction: DynDirection::Up, ..Default::default() };
        assert_eq!(node_gain(&n, 0.0), -5.0);
        assert_eq!(node_gain(&n, 1.0), 1.0);
        let n = DynNode { gain: 6.0, direction: DynDirection::Down, ..Default::default() };
        assert_eq!(node_gain(&n, 0.0), 6.0);
        assert_eq!(node_gain(&n, 1.0), 0.0);
    }
}
