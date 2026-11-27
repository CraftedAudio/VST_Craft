//! Dynamic Phase band splitting.
//!
//! Bands are freely placed, so the spectrum isn't divided by a crossover network. Each band's
//! signal is extracted with band-pass filtering and the processed result is
//! `y = x + sum((G_b - 1) * band_b(x))`. With every gain at unity the output is exactly the
//! input: no latency, no phase change. Phase shifts only appear where gain is actually applied.
//!
//! Neighboring bands that share a crossover ("snapped") are extracted complementarily: the lower
//! band takes `LP(x)` and the upper band takes `x - LP(x)`, so a fully snapped chain sums back to
//! the input exactly and equal gains on all bands give exactly that gain.

use crate::params::{MAX_FREQ, MIN_FREQ, NUM_BANDS};
use craft_dsp::filter::{design_band, shelf, BandDesign, BiquadState, Shape, Sos, MAX_SECTIONS};
#[cfg(test)]
use num_complex::Complex64;

/// Placement of one band, as given by its parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandEdges {
    pub lo: f64,
    pub hi: f64,
    pub slope_lo: f64,
    pub slope_hi: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// At the edge of the spectrum: no filter.
    Open,
    /// The band's own Butterworth filter.
    Own,
    /// Shared with the neighboring band.
    Snapped,
}

#[derive(Clone, Copy)]
pub struct BandLayout {
    pub lo: Edge,
    pub hi: Edge,
    hp: Sos,
    lp: Sos,
}

impl Default for BandLayout {
    fn default() -> Self {
        Self {
            lo: Edge::Open,
            hi: Edge::Open,
            hp: Sos::identity(),
            lp: Sos::identity(),
        }
    }
}

/// Crossovers closer than this ratio (in octaves) count as one shared crossover.
pub const SNAP_OCTAVES: f64 = 0.002;

/// The filter structure for the current band placement. Indexed by band slot.
#[derive(Clone, Copy, Default)]
pub struct Layout {
    /// Active band slots, sorted by frequency.
    pub order: [usize; NUM_BANDS],
    pub count: usize,
    pub bands: [BandLayout; NUM_BANDS],
}

pub fn is_open_lo(f: f64) -> bool {
    f <= MIN_FREQ as f64 * 1.001
}

pub fn is_open_hi(f: f64) -> bool {
    f >= MAX_FREQ as f64 * 0.999
}

pub fn snapped(hi: f64, lo: f64) -> bool {
    (hi / lo).log2().abs() < SNAP_OCTAVES
}

fn design(shape: Shape, freq: f64, slope: f64, sample_rate: f64) -> Sos {
    let mut sos = Sos::identity();
    design_band(
        &BandDesign {
            shape,
            freq,
            gain_db: 0.0,
            q: 1.0,
            slope_db: slope,
        },
        sample_rate,
        &mut sos,
    );
    sos
}

impl Layout {
    pub fn build(edges: &[Option<BandEdges>; NUM_BANDS], sample_rate: f64) -> Self {
        let mut layout = Layout::default();
        for (i, e) in edges.iter().enumerate() {
            if e.is_some() {
                layout.order[layout.count] = i;
                layout.count += 1;
            }
        }
        let key = |i: usize| edges[i].map_or(0.0, |e| e.lo.sqrt() * e.hi.sqrt());
        layout.order[..layout.count].sort_unstable_by(|&a, &b| key(a).total_cmp(&key(b)));

        for k in 0..layout.count {
            let i = layout.order[k];
            let Some(e) = edges[i] else { continue };
            let prev = (k > 0).then(|| edges[layout.order[k - 1]]).flatten();
            let next = (k + 1 < layout.count).then(|| edges[layout.order[k + 1]]).flatten();
            let b = &mut layout.bands[i];
            b.lo = if is_open_lo(e.lo) {
                Edge::Open
            } else if prev.is_some_and(|p| snapped(p.hi, e.lo)) {
                Edge::Snapped
            } else {
                Edge::Own
            };
            b.hi = if is_open_hi(e.hi) {
                Edge::Open
            } else if next.is_some_and(|n| snapped(e.hi, n.lo)) {
                Edge::Snapped
            } else {
                Edge::Own
            };
            if b.lo == Edge::Own {
                b.hp = design(Shape::LowCut, e.lo, e.slope_lo, sample_rate);
            }
            if b.hi != Edge::Open {
                b.lp = design(Shape::HighCut, e.hi, e.slope_hi, sample_rate);
            }
        }
        layout
    }

    /// Complex response of every band's extraction filter at `w` radians/sample.
    #[cfg(test)]
    pub fn responses(&self, w: f64) -> [Complex64; NUM_BANDS] {
        let one = Complex64::new(1.0, 0.0);
        let mut out = [Complex64::new(0.0, 0.0); NUM_BANDS];
        let mut residual = one;
        for &i in &self.order[..self.count] {
            let b = &self.bands[i];
            let input = if b.lo == Edge::Snapped { residual } else { one };
            let (mut band, next) = if b.hi == Edge::Open {
                (input, Complex64::new(0.0, 0.0))
            } else {
                let c = b.lp.response_at(w) * input;
                (c, input - c)
            };
            if b.lo == Edge::Own {
                band *= b.hp.response_at(w);
            }
            out[i] = band;
            residual = next;
        }
        out
    }
}

/// The gain filter of one band: a pair of gain-symmetric Butterworth shelves. It is exactly the
/// identity at 0 dB, minimum phase otherwise, with a monotonic transition at each crossover.
/// Because `HS(1/g) = 1/HS(g)`, two snapped bands with equal gain cancel exactly at their shared
/// crossover, so a fully snapped chain with one gain everywhere is a plain gain.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GainShape {
    /// `(1 / tan(w/2), order)` per edge; `None` for an open edge.
    lo: Option<(f64, usize)>,
    hi: Option<(f64, usize)>,
    /// The whole band lies above Nyquist.
    inaudible: bool,
}

impl GainShape {
    pub fn new(e: &BandEdges, sample_rate: f64) -> Self {
        let nyquist = sample_rate * 0.49;
        let edge = |f: f64, slope: f64| (shelf::prewarp(f, sample_rate), shelf::order_for_slope(slope));
        Self {
            lo: (!is_open_lo(e.lo) && e.lo < nyquist).then(|| edge(e.lo, e.slope_lo)),
            hi: (!is_open_hi(e.hi) && e.hi < nyquist).then(|| edge(e.hi, e.slope_hi)),
            inaudible: e.lo >= nyquist,
        }
    }

    /// Designs the band's filter for `gain_db` into `out`.
    pub fn design(&self, gain_db: f32, out: &mut Sos) {
        out.clear();
        if gain_db.abs() < 1e-4 || self.inaudible {
            return;
        }
        let g = 10f64.powf(gain_db as f64 / 20.0);
        match self.lo {
            Some((k, n)) => shelf::push_high_shelf(out, k, n, g),
            None => out.scale(g),
        }
        if let Some((k, n)) = self.hi {
            shelf::push_high_shelf(out, k, n, 1.0 / g);
        }
    }
}

/// Filter state for splitting one channel.
#[derive(Clone)]
pub struct Splitter {
    hp: [[BiquadState; MAX_SECTIONS]; NUM_BANDS],
    lp: [[BiquadState; MAX_SECTIONS]; NUM_BANDS],
}

impl Default for Splitter {
    fn default() -> Self {
        Self {
            hp: [[BiquadState::default(); MAX_SECTIONS]; NUM_BANDS],
            lp: [[BiquadState::default(); MAX_SECTIONS]; NUM_BANDS],
        }
    }
}

impl Splitter {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Clears one band's state (when it is created or its structure changes).
    pub fn reset_band(&mut self, i: usize) {
        self.hp[i] = [BiquadState::default(); MAX_SECTIONS];
        self.lp[i] = [BiquadState::default(); MAX_SECTIONS];
    }

    /// Writes each active band's signal to `out` (inactive bands are left untouched).
    #[inline]
    pub fn process(&mut self, layout: &Layout, x: f64, out: &mut [f64; NUM_BANDS]) {
        let mut residual = x;
        for &i in &layout.order[..layout.count] {
            let b = &layout.bands[i];
            let input = if b.lo == Edge::Snapped { residual } else { x };
            let (mut band, next) = if b.hi == Edge::Open {
                (input, 0.0)
            } else {
                let c = b.lp.process(&mut self.lp[i], input);
                (c, input - c)
            };
            if b.lo == Edge::Own {
                band = b.hp.process(&mut self.hp[i], band);
            }
            out[i] = band;
            residual = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn edges(lo: f64, hi: f64, slope: f64) -> Option<BandEdges> {
        Some(BandEdges {
            lo,
            hi,
            slope_lo: slope,
            slope_hi: slope,
        })
    }

    #[test]
    fn snapped_chain_sums_to_the_input() {
        let sr = 48_000.0;
        let mut e = [None; NUM_BANDS];
        e[2] = edges(MIN_FREQ as f64, 200.0, 24.0);
        e[0] = edges(200.0, 2000.0, 48.0);
        e[1] = edges(2000.0, MAX_FREQ as f64, 12.0);
        let layout = Layout::build(&e, sr);
        assert_eq!(layout.bands[0].lo, Edge::Snapped);
        assert_eq!(layout.bands[0].hi, Edge::Snapped);
        assert_eq!(layout.bands[2].lo, Edge::Open);
        for f in [30.0, 200.0, 1000.0, 2000.0, 9000.0] {
            let r = layout.responses(2.0 * PI * f / sr);
            let sum: Complex64 = r.iter().sum();
            assert!((sum - 1.0).norm() < 1e-9, "{f} Hz: {sum}");
        }

        // Time domain: the band signals add back up to the input sample by sample
        let mut s = Splitter::default();
        let mut out = [0.0; NUM_BANDS];
        for n in 0..2000 {
            let x = (n as f64 * 0.37).sin() + if n == 100 { 1.0 } else { 0.0 };
            s.process(&layout, x, &mut out);
            let sum: f64 = out.iter().sum();
            assert!((sum - x).abs() < 1e-9);
        }
    }

    #[test]
    fn gain_shape_is_a_clean_band_with_no_overshoot() {
        let sr = 48_000.0;
        for slope in [6.0, 12.0, 18.0, 24.0, 48.0] {
            for gain in [-24.0f32, -6.0, 6.0, 18.0] {
                let shape = GainShape::new(&edges(500.0, 4000.0, slope).unwrap(), sr);
                let mut sos = Sos::identity();
                shape.design(gain, &mut sos);
                let mag = |f: f64| 20.0 * sos.magnitude(f, sr).log10() as f32;
                // Inside the band: the gain; at the crossovers: about half of it; never beyond
                // (Gentle slopes cannot reach large gains inside a 3 octave band)
                if slope >= 18.0 || gain.abs() <= 6.0 {
                    assert!((mag(1414.0) - gain).abs() < 0.25 * gain.abs().max(4.0), "{slope} {gain}: {}", mag(1414.0));
                    assert!((mag(500.0) - gain / 2.0).abs() < 0.6, "{slope} {gain}: edge {}", mag(500.0));
                }
                assert!(mag(20.0).abs() < 0.3 * gain.abs().max(1.0) && mag(20_000.0).abs() < 1.0);
                for k in 0..200 {
                    let f = 20.0 * 1000f64.powf(k as f64 / 199.0);
                    let m = mag(f);
                    assert!(m * gain.signum() <= gain.abs() + 0.05 && m * gain.signum() >= -0.05, "{slope} {gain} {f}: {m}");
                }
            }
        }
        // 0 dB is exactly the identity
        let mut sos = Sos::identity();
        GainShape::new(&edges(500.0, 4000.0, 24.0).unwrap(), sr).design(0.0, &mut sos);
        assert!(sos.is_empty());
    }

    #[test]
    fn isolated_band_passes_its_range() {
        let sr = 48_000.0;
        let mut e = [None; NUM_BANDS];
        e[3] = edges(500.0, 2000.0, 24.0);
        let layout = Layout::build(&e, sr);
        let mag = |f: f64| 20.0 * layout.responses(2.0 * PI * f / sr)[3].norm().log10();
        assert!(mag(1000.0).abs() < 0.5, "{}", mag(1000.0));
        assert!(mag(100.0) < -40.0);
        assert!(mag(10_000.0) < -40.0);
        assert!((mag(500.0) + 3.0).abs() < 0.6);
    }
}
