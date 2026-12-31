//! The depth curve: up to eight nodes that raise or lower how strongly each frequency is
//! processed, in dB of depth. Ordinary EQ shapes add up; band-pass nodes are alternatives to each
//! other (a frequency counts when any of them passes it).

use crate::grid::{band_hz, Bands, BANDS};
use craft_dsp::filter::{design_band, BandDesign, Shape, Sos};
use std::f64::consts::PI;

pub const NODES: usize = 8;
/// The lowest value of the curve: no processing.
pub const FLOOR_DB: f32 = -60.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node {
    pub on: bool,
    pub shape: Shape,
    pub freq: f32,
    /// How much the node raises or lowers the depth, in dB.
    pub depth: f32,
    pub q: f32,
    pub slope_db: f32,
    /// -1 = first channel (left/mid) only, 1 = second channel (right/side) only.
    pub focus: f32,
    /// Deepest cut allowed in the node's range, in dB.
    pub max_cut: Option<f32>,
    /// Works in the opposite direction in the node's range (cut instead of boost, or back).
    pub flip: bool,
}

impl Default for Node {
    fn default() -> Self {
        Self { on: false, shape: Shape::Bell, freq: 1000.0, depth: 0.0, q: 1.0, slope_db: 12.0, focus: 0.0, max_cut: None, flip: false }
    }
}

/// How much of a control each channel gets for a focus of -1..1.
pub fn focus_gains(focus: f32) -> [f32; 2] {
    [1.0 - focus.max(0.0), 1.0 + focus.min(0.0)]
}

fn response(design: &BandDesign, sample_rate: f64, mut f: impl FnMut(usize, f32)) {
    let mut sos = Sos::identity();
    design_band(design, sample_rate, &mut sos);
    for b in 0..BANDS {
        let w = (2.0 * PI * band_hz(b) as f64 / sample_rate).min(PI);
        f(b, sos.response_at(w).norm() as f32);
    }
}

/// The curve and the per-node cut limits, recomputed only when a node changes.
pub struct DepthCurve {
    sample_rate: f64,
    nodes: [Node; NODES],
    /// Each node's own curve in dB.
    shapes: Box<[Bands; NODES]>,
    /// How strongly each frequency belongs to a node's range (0..1), for its cut limit.
    ranges: Box<[Bands; NODES]>,
    /// The complete curve per channel, in dB.
    pub db: [Bands; 2],
    /// The deepest cut the nodes allow per channel, in dB.
    pub limit: [Bands; 2],
    /// The direction per channel: 1 as usual, -1 where a node flips it, and in between.
    pub turn: [Bands; 2],
}

impl DepthCurve {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            nodes: [Node::default(); NODES],
            shapes: Box::new([[0.0; BANDS]; NODES]),
            ranges: Box::new([[0.0; BANDS]; NODES]),
            db: [[0.0; BANDS]; 2],
            limit: [[f32::INFINITY; BANDS]; 2],
            turn: [[1.0; BANDS]; 2],
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        *self = Self::new(sample_rate);
    }

    /// Updates the curve. Returns whether anything changed. Never allocates.
    pub fn update(&mut self, nodes: &[Node; NODES]) -> bool {
        if *nodes == self.nodes {
            return false;
        }
        for (i, n) in nodes.iter().enumerate() {
            if n.on && *n != self.nodes[i] {
                let design = BandDesign { shape: n.shape, freq: n.freq as f64, gain_db: n.depth as f64, q: n.q as f64, slope_db: n.slope_db as f64 };
                let offset = if n.shape == Shape::BandPass { n.depth } else { 0.0 };
                let shape = &mut self.shapes[i];
                response(&design, self.sample_rate, |b, m| shape[b] = (20.0 * (m + 1e-6).log10() + offset).max(FLOOR_DB));
                let range = &mut self.ranges[i];
                match n.shape {
                    Shape::Bell | Shape::LowShelf | Shape::HighShelf => {
                        let probe = BandDesign { gain_db: 12.0, ..design };
                        response(&probe, self.sample_rate, |b, m| range[b] = (20.0 * (m + 1e-6).log10() / 12.0).clamp(0.0, 1.0));
                    }
                    Shape::TiltShelf | Shape::FlatTilt | Shape::AllPass => range.fill(1.0),
                    // The range these let through
                    _ => response(&design, self.sample_rate, |b, m| range[b] = m.clamp(0.0, 1.0)),
                }
            }
        }
        self.nodes = *nodes;
        for c in 0..2 {
            let mut pass = [f32::NEG_INFINITY; BANDS];
            let mut any_pass = false;
            self.db[c].fill(0.0);
            self.limit[c].fill(f32::INFINITY);
            self.turn[c].fill(1.0);
            for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.on) {
                let amount = focus_gains(n.focus)[c];
                if amount <= 0.0 {
                    continue;
                }
                for b in 0..BANDS {
                    let v = self.shapes[i][b] * amount;
                    if n.shape == Shape::BandPass {
                        any_pass = true;
                        pass[b] = pass[b].max(v);
                    } else {
                        self.db[c][b] += v;
                    }
                    if n.flip {
                        self.turn[c][b] = self.turn[c][b].min(1.0 - 2.0 * self.ranges[i][b] * amount);
                    }
                    if let Some(limit) = n.max_cut {
                        self.limit[c][b] = self.limit[c][b].min(limit / (self.ranges[i][b] * amount).max(1e-3));
                    }
                }
            }
            for (v, p) in self.db[c].iter_mut().zip(&pass) {
                if any_pass {
                    *v += p;
                }
                *v = v.clamp(FLOOR_DB, 40.0);
            }
        }
        true
    }

    /// A node's own curve in dB, as last computed.
    pub fn shape(&self, i: usize) -> &Bands {
        &self.shapes[i]
    }
}

/// The filter that isolates a node's range, for listening to it.
pub fn listen_design(n: &Node) -> BandDesign {
    let (shape, q, slope_db) = match n.shape {
        Shape::LowCut | Shape::LowShelf => (Shape::HighCut, 1.0, 24.0),
        Shape::HighCut | Shape::HighShelf => (Shape::LowCut, 1.0, 24.0),
        Shape::TiltShelf | Shape::FlatTilt => (Shape::BandPass, 0.5, 12.0),
        _ => (Shape::BandPass, n.q.max(0.3) as f64, 12.0),
    };
    BandDesign { shape, freq: n.freq as f64, gain_db: 0.0, q, slope_db }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{band_at, sample};

    fn curve(nodes: &[Node]) -> DepthCurve {
        let mut all = [Node::default(); NODES];
        all[..nodes.len()].copy_from_slice(nodes);
        let mut c = DepthCurve::new(48_000.0);
        c.update(&all);
        c
    }

    #[test]
    fn bell_raises_its_range_and_focus_picks_the_channel() {
        let c = curve(&[Node { on: true, freq: 4000.0, depth: 6.0, focus: -1.0, max_cut: Some(3.0), ..Default::default() }]);
        assert!((sample(&c.db[0], band_at(4000.0)) - 6.0).abs() < 0.1);
        assert!(sample(&c.db[0], band_at(100.0)).abs() < 0.2);
        assert!(c.db[1].iter().all(|v| *v == 0.0));
        assert!((sample(&c.limit[0], band_at(4000.0)) - 3.0).abs() < 0.1);
        assert!(sample(&c.limit[0], band_at(100.0)) > 40.0);
        assert!(c.limit[1].iter().all(|v| v.is_infinite()));
    }

    #[test]
    fn band_passes_are_alternatives() {
        let bp = |freq| Node { on: true, shape: Shape::BandPass, freq, q: 4.0, ..Default::default() };
        let c = curve(&[bp(300.0), bp(5000.0)]);
        for f in [300.0, 5000.0] {
            assert!(sample(&c.db[0], band_at(f)).abs() < 0.3, "{f}");
        }
        assert!(sample(&c.db[0], band_at(1200.0)) < -12.0);
    }
}
