//! The stage: where every singer stands, for each choir size, and which choir it is (the seed).
//! Saved with the project.
//!
//! Each choir size keeps its own arrangement, so a 32-voice layout survives a look at the choir
//! of 8. The layout buttons arrange a size from scratch; dragging singers makes it Custom.

use craft_tune::choir::{Place, MAX_SINGERS, SECTIONS};
use serde::{Deserialize, Serialize};

pub const SIZES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Layout {
    /// Curved rows around the conductor (the ends come forward).
    #[default]
    Arc,
    /// Straight, staggered rows.
    Rows,
    /// One line across the front.
    Line,
    /// A loose crowd.
    Cluster,
    /// Arranged by hand.
    Custom,
}

impl Layout {
    pub const BUTTONS: [Layout; 4] = [Layout::Arc, Layout::Rows, Layout::Line, Layout::Cluster];

    pub fn name(self) -> &'static str {
        match self {
            Layout::Arc => "Arc",
            Layout::Rows => "Rows",
            Layout::Line => "Line",
            Layout::Cluster => "Cluster",
            Layout::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub x: f32,
    pub depth: f32,
    pub section: u8,
}

impl From<Spot> for Place {
    fn from(s: Spot) -> Self {
        Place { x: s.x.clamp(-1.0, 1.0), depth: s.depth.clamp(0.0, 1.0), section: s.section.min(SECTIONS as u8 - 1) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Arrangement {
    pub layout: Layout,
    pub spots: Vec<Spot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stage {
    /// Which choir: Re-roll picks another.
    pub seed: u32,
    /// One arrangement per choir size (4, 8, 16, 32).
    pub sizes: Vec<Arrangement>,
}

impl Default for Stage {
    fn default() -> Self {
        Self { seed: 1, sizes: (0..SIZES).map(|i| Arrangement { layout: Layout::Arc, spots: arrange(Layout::Arc, 4 << i, 1) }).collect() }
    }
}

impl Stage {
    /// The arrangement of a choir size (index 0..4), repaired if the saved one is short.
    pub fn arrangement(&mut self, size: usize) -> &mut Arrangement {
        let size = size.min(SIZES - 1);
        while self.sizes.len() < SIZES {
            let i = self.sizes.len();
            self.sizes.push(Arrangement { layout: Layout::Arc, spots: arrange(Layout::Arc, 4 << i, self.seed) });
        }
        let a = &mut self.sizes[size];
        let n = 4 << size;
        if a.spots.len() < n {
            *a = Arrangement { layout: Layout::Arc, spots: arrange(Layout::Arc, n, self.seed) };
        }
        a
    }

    /// The places of a choir size's singers, for the engine (the singers it doesn't use stand
    /// where the next size up has them).
    pub fn places(&self, size: usize) -> [Place; MAX_SINGERS] {
        let size = size.min(SIZES - 1);
        let mut out = craft_tune::choir::default_places();
        if let Some(a) = self.sizes.get(size) {
            for (o, s) in out.iter_mut().zip(&a.spots) {
                *o = (*s).into();
            }
        }
        out
    }

    pub fn set_layout(&mut self, size: usize, layout: Layout) {
        let seed = self.seed;
        let a = self.arrangement(size);
        a.layout = layout;
        if layout != Layout::Custom {
            a.spots = arrange(layout, 4 << size.min(SIZES - 1), seed);
        }
    }
}

/// How many rows a layout uses for `n` singers.
fn rows_for(n: usize) -> usize {
    match n {
        0..=4 => 1,
        5..=16 => 2,
        _ => 3,
    }
}

/// The sections of `rows` rows, front to back (two rows are the front and back sections).
fn row_section(row: usize, rows: usize) -> u8 {
    match rows {
        1 => 0,
        2 => [0, 2][row.min(1)],
        _ => row.min(2) as u8,
    }
}

/// How many of `n` singers stand in each row (the back rows get any extra).
fn row_counts(n: usize, rows: usize) -> Vec<usize> {
    (0..rows).map(|r| n / rows + (r >= rows - n % rows && !n.is_multiple_of(rows)) as usize).collect()
}

/// Spots for `n` singers in a layout. Singer 0 onward fill the front row first.
pub fn arrange(layout: Layout, n: usize, seed: u32) -> Vec<Spot> {
    let n = n.clamp(1, MAX_SINGERS);
    match layout {
        Layout::Arc | Layout::Rows | Layout::Custom => {
            let rows = if layout == Layout::Arc && n == 4 { 1 } else { rows_for(n).max(if layout == Layout::Rows && n == 4 { 2 } else { 1 }) };
            let depths: &[f32] = match rows {
                1 => &[0.35],
                2 => &[0.3, 0.75],
                _ => &[0.22, 0.55, 0.88],
            };
            let mut out = Vec::with_capacity(n);
            for (r, &count) in row_counts(n, rows).iter().enumerate() {
                let width = 0.72 + 0.12 * r as f32;
                for k in 0..count {
                    // Across the row, the outer singers a little in from the edges
                    let u = if count == 1 { 0.0 } else { -1.0 + 2.0 * (k as f32 + 0.5) / count as f32 };
                    let (x, depth) = if layout == Layout::Arc {
                        let a = u * 1.15;
                        (a.sin() / 1.15f32.sin() * width, depths[r] - 0.2 * (1.0 - a.cos()) / (1.0 - 1.15f32.cos()))
                    } else {
                        // Staggered: every other row shifted half a place
                        let stagger = if r % 2 == 1 && count > 1 { 0.5 / count as f32 } else { 0.0 };
                        ((u + stagger) * width, depths[r])
                    };
                    out.push(Spot { x: x.clamp(-1.0, 1.0), depth: depth.clamp(0.0, 1.0), section: row_section(r, rows) });
                }
            }
            out
        }
        Layout::Line => (0..n)
            .map(|k| {
                let u = if n == 1 { 0.0 } else { -1.0 + 2.0 * (k as f32 + 0.5) / n as f32 };
                Spot { x: u * 0.95, depth: 0.25, section: 0 }
            })
            .collect(),
        Layout::Cluster => cluster(n, seed),
    }
}

/// A loose crowd: points in an oval, each chosen as the farthest of a few candidates from
/// those already placed (so no two singers stand on top of each other).
fn cluster(n: usize, seed: u32) -> Vec<Spot> {
    let mut state = seed.wrapping_mul(0x9e37_79b9) | 1;
    let mut rand = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(n);
    for _ in 0..n {
        let mut best = (0.0, 0.5);
        let mut best_d = -1.0;
        for _ in 0..12 {
            // Uniform in the oval
            let (a, r) = (rand() * std::f32::consts::TAU, rand().sqrt());
            let p = (0.78 * r * a.cos(), 0.5 + 0.36 * r * a.sin());
            let d = pts.iter().map(|q| (p.0 - q.0).powi(2) + (2.0 * (p.1 - q.1)).powi(2)).fold(f32::MAX, f32::min);
            if d > best_d {
                best_d = d;
                best = p;
            }
        }
        pts.push(best);
    }
    // Front singers first, and sections by depth
    pts.sort_by(|a, b| a.1.total_cmp(&b.1));
    pts.iter()
        .map(|&(x, depth)| Spot { x, depth, section: if depth < 0.4 { 0 } else if depth < 0.6 { 1 } else { 2 } })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layout_places_every_singer_on_the_stage() {
        for layout in Layout::BUTTONS {
            for n in [4, 8, 16, 32] {
                let spots = arrange(layout, n, 5);
                assert_eq!(spots.len(), n, "{layout:?} {n}");
                for s in &spots {
                    assert!((-1.0..=1.0).contains(&s.x) && (0.0..=1.0).contains(&s.depth) && (s.section as usize) < SECTIONS, "{layout:?} {n} {s:?}");
                }
                // Not all in one spot: they spread across
                let (lo, hi) = spots.iter().fold((1.0f32, -1.0f32), |(lo, hi), s| (lo.min(s.x), hi.max(s.x)));
                assert!(hi - lo > 0.8, "{layout:?} {n}: {lo}..{hi}");
            }
        }
    }

    #[test]
    fn rows_fill_the_sections_front_to_back() {
        let spots = arrange(Layout::Rows, 32, 1);
        for sec in 0..3u8 {
            assert!(spots.iter().filter(|s| s.section == sec).count() >= 10, "{sec}");
        }
        let two = arrange(Layout::Rows, 8, 1);
        assert_eq!(two.iter().filter(|s| s.section == 0).count(), 4);
        assert_eq!(two.iter().filter(|s| s.section == 2).count(), 4);
        assert_eq!(row_counts(10, 3), vec![3, 3, 4]);
    }

    #[test]
    fn a_short_or_missing_arrangement_is_repaired() {
        let mut stage = Stage { seed: 1, sizes: vec![] };
        assert_eq!(stage.arrangement(3).spots.len(), 32);
        assert_eq!(stage.sizes.len(), SIZES);
        let json = serde_json::to_string(&Stage::default()).unwrap();
        let back: Stage = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Stage::default());
        // Old or foreign data loads as the default
        let partial: Stage = serde_json::from_str("{\"seed\": 9}").unwrap();
        assert_eq!(partial.seed, 9);
    }
}
