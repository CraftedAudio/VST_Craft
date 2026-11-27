//! Drawn LFO waves: points joined by straight or curved segments, with hard, medium or soft
//! corners, rendered into a table the audio thread reads.
//!
//! A wave spans one cycle, x from 0 to 1, values y from 0 (bottom of the graph) to 1 (top). The
//! first point sits at x = 0 and the last at x = 1; both can move up and down only. Two points
//! at the same x make a vertical step.

use super::util::Rng;
use serde::{Deserialize, Serialize};

/// Table size of a rendered wave.
pub const TABLE: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PointKind {
    /// A sharp corner. Precise, but steps can click.
    #[default]
    Hard,
    /// Slightly rounded, so steps don't click.
    Medium,
    /// A smooth curve through the point.
    Soft,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    /// Bend of the segment from this point to the next, -1..1 (0 = straight).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub curve: f32,
    #[serde(default, skip_serializing_if = "is_hard")]
    pub kind: PointKind,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

fn is_hard(k: &PointKind) -> bool {
    *k == PointKind::Hard
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y, curve: 0.0, kind: PointKind::Hard }
    }

    pub fn with_kind(mut self, k: PointKind) -> Self {
        self.kind = k;
        self
    }

    pub fn with_curve(mut self, c: f32) -> Self {
        self.curve = c;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wave {
    pub points: Vec<Point>,
}

impl Default for Wave {
    fn default() -> Self {
        Self::flat(1.0)
    }
}

/// The shape of a segment's bend: `t` in 0..1 to 0..1.
#[inline]
pub fn bend(t: f32, c: f32) -> f32 {
    if c.abs() < 1e-4 {
        return t;
    }
    let k = 1.0 + 7.0 * c.abs();
    if c > 0.0 {
        t.powf(k)
    } else {
        1.0 - (1.0 - t).powf(k)
    }
}

impl Wave {
    pub fn flat(y: f32) -> Self {
        Self { points: vec![Point::new(0.0, y), Point::new(1.0, y)] }
    }

    pub fn from_points(points: Vec<Point>) -> Self {
        let mut w = Self { points };
        w.sanitize();
        w
    }

    /// Keeps the points in order, in range, and pins the ends to x = 0 and x = 1.
    pub fn sanitize(&mut self) {
        let p = &mut self.points;
        for q in p.iter_mut() {
            q.x = if q.x.is_finite() { q.x.clamp(0.0, 1.0) } else { 0.0 };
            q.y = if q.y.is_finite() { q.y.clamp(0.0, 1.0) } else { 0.0 };
            q.curve = if q.curve.is_finite() { q.curve.clamp(-1.0, 1.0) } else { 0.0 };
        }
        p.sort_by(|a, b| a.x.total_cmp(&b.x));
        if p.is_empty() {
            *p = vec![Point::new(0.0, 1.0), Point::new(1.0, 1.0)];
        }
        if p[0].x > 0.0 {
            let y = p[0].y;
            p.insert(0, Point::new(0.0, y));
        }
        if p.last().unwrap().x < 1.0 {
            let y = p.last().unwrap().y;
            p.push(Point::new(1.0, y));
        }
        if p.len() < 2 {
            let y = p[0].y;
            p.push(Point::new(1.0, y));
        }
        // At most two points share an x (a step)
        let mut i = 2;
        while i < p.len() {
            if (p[i].x - p[i - 2].x).abs() < 1e-6 {
                p.remove(i - 1);
            } else {
                i += 1;
            }
        }
        let n = p.len();
        p[0].x = 0.0;
        p[n - 1].x = 1.0;
        p.truncate(512);
    }

    /// The straight (unrounded) wave at `x`, segment bends included.
    pub fn raw_at(&self, x: f32) -> f32 {
        let p = &self.points;
        let x = x.clamp(0.0, 1.0);
        // The last segment starting at or before x
        let i = match p.iter().rposition(|q| q.x <= x) {
            Some(i) => i.min(p.len() - 2),
            None => 0,
        };
        let (a, b) = (p[i], p[i + 1]);
        let w = b.x - a.x;
        if w <= 1e-7 {
            return b.y;
        }
        let t = ((x - a.x) / w).clamp(0.0, 1.0);
        a.y + (b.y - a.y) * bend(t, a.curve)
    }

    /// Renders the wave, corners rounded, into `out` (its length sets the resolution).
    pub fn render(&self, out: &mut [f32]) {
        let n = out.len();
        if n == 0 {
            return;
        }
        let p = &self.points;
        let at = |i: usize| i as f32 / n as f32;
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.raw_at(at(i));
        }
        let raw = out.to_vec();
        let sample = |x: f32| -> f32 {
            // Periodic lookup in the unrounded table
            let f = x.rem_euclid(1.0) * n as f32;
            let i = f.floor() as usize % n;
            let j = (i + 1) % n;
            let t = f - f.floor();
            raw[i] + (raw[j] - raw[i]) * t
        };
        // Distinct x positions with the points there (one, or two for a step)
        let mut k = 0;
        while k < p.len() {
            let x = p[k].x;
            let mut last = k;
            while last + 1 < p.len() && (p[last + 1].x - x).abs() < 1e-6 {
                last += 1;
            }
            let kind = if p[k].kind == PointKind::Soft || p[last].kind == PointKind::Soft {
                PointKind::Soft
            } else if p[k].kind == PointKind::Medium || p[last].kind == PointKind::Medium {
                PointKind::Medium
            } else {
                PointKind::Hard
            };
            // The ends are one corner (the wave loops): handle it once, at x = 0
            let is_end = k == 0 || last == p.len() - 1;
            if kind != PointKind::Hard && !(is_end && k != 0) {
                let (prev_x, next_x) = if is_end {
                    let before = p.iter().rev().find(|q| q.x < 1.0 - 1e-6).map_or(0.5, |q| q.x) - 1.0;
                    let after = p.iter().find(|q| q.x > 1e-6).map_or(0.5, |q| q.x);
                    (before, after)
                } else {
                    (p[k.saturating_sub(1)].x, p[(last + 1).min(p.len() - 1)].x)
                };
                let room = (x - prev_x).min(next_x - x).max(0.0);
                let r = match kind {
                    PointKind::Soft => 0.5 * room,
                    _ => (0.5 * room).min(0.006),
                };
                let r = r.max(1.5 / n as f32).min(0.5 * room.max(2.0 / n as f32));
                let (ya, yb) = (sample(x - r), sample(x + r));
                let step = last > k || (is_end && (p[0].y - p[p.len() - 1].y).abs() > 1e-6);
                let (yp0, yp1) = if is_end { (p[p.len() - 1].y, p[0].y) } else { (p[k].y, p[last].y) };
                let i0 = ((x - r) * n as f32).ceil() as i64;
                let i1 = ((x + r) * n as f32).floor() as i64;
                for i in i0..=i1 {
                    let s = ((i as f32 / n as f32 - (x - r)) / (2.0 * r)).clamp(0.0, 1.0);
                    let v = if step {
                        // Smooth step across the jump
                        let h = s * s * (3.0 - 2.0 * s);
                        ya + (yb - ya) * h
                    } else {
                        // Corner cut: quadratic Bezier through the corner's control point
                        let c = 0.5 * (yp0 + yp1);
                        (1.0 - s) * (1.0 - s) * ya + 2.0 * s * (1.0 - s) * c + s * s * yb
                    };
                    out[i.rem_euclid(n as i64) as usize] = v.clamp(0.0, 1.0);
                }
            }
            k = last + 1;
        }
    }

    /// The average value (as rendered), clipped after adding `shift`.
    pub fn average(&self, shift: f32) -> f32 {
        let mut t = vec![0.0; 256];
        self.render(&mut t);
        t.iter().map(|v| (v + shift).clamp(0.0, 1.0)).sum::<f32>() / t.len() as f32
    }

    pub fn min_max(&self) -> (f32, f32) {
        let mut t = vec![0.0; 256];
        self.render(&mut t);
        t.iter().fold((1.0f32, 0.0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
    }

    // ----- Editing -----

    /// Inserts a point, keeping the order. Returns its index.
    pub fn insert(&mut self, pt: Point) -> usize {
        let pt = Point { x: pt.x.clamp(0.0, 1.0), y: pt.y.clamp(0.0, 1.0), ..pt };
        let i = self.points.iter().position(|q| q.x > pt.x).unwrap_or(self.points.len() - 1).max(1);
        self.points.insert(i, pt);
        i
    }

    /// Removes a point (not the ends).
    pub fn remove(&mut self, i: usize) {
        if i > 0 && i + 1 < self.points.len() {
            self.points.remove(i);
        }
    }

    /// Moves point `i`, keeping it between its neighbors (ends move vertically only).
    pub fn move_point(&mut self, i: usize, x: f32, y: f32) {
        let n = self.points.len();
        if i >= n {
            return;
        }
        let y = y.clamp(0.0, 1.0);
        let x = if i == 0 {
            0.0
        } else if i == n - 1 {
            1.0
        } else {
            x.clamp(self.points[i - 1].x, self.points[i + 1].x)
        };
        self.points[i].x = x;
        self.points[i].y = y;
    }

    /// Replaces everything strictly between `x0` and `x1` with `pts` (sorted, inside the range).
    pub fn replace_range(&mut self, x0: f32, x1: f32, pts: &[Point]) {
        let (x0, x1) = (x0.min(x1), x0.max(x1));
        self.points.retain(|q| !(q.x > x0 + 1e-6 && q.x < x1 - 1e-6) || q.x <= 0.0 || q.x >= 1.0);
        // Points exactly on the edges are replaced by the new ones there
        if let Some(first) = pts.first() {
            if (first.x - x0).abs() < 1e-6 {
                self.points.retain(|q| (q.x - x0).abs() >= 1e-6 || q.x <= 0.0);
            }
        }
        if let Some(last) = pts.last() {
            if (last.x - x1).abs() < 1e-6 {
                self.points.retain(|q| (q.x - x1).abs() >= 1e-6 || q.x >= 1.0);
            }
        }
        for &p in pts {
            if p.x <= 0.0 {
                self.points[0].y = p.y;
                self.points[0].kind = p.kind;
                self.points[0].curve = p.curve;
            } else if p.x >= 1.0 {
                let n = self.points.len();
                self.points[n - 1].y = p.y;
            } else {
                // A point at the same x as an existing one becomes a step after it
                let i = self.points.iter().position(|q| q.x > p.x).unwrap_or(self.points.len() - 1).max(1);
                self.points.insert(i, p);
            }
        }
        self.sanitize();
    }

    /// Indices of the points selected by `sel` (or all).
    fn indices(&self, sel: Option<&[usize]>) -> Vec<usize> {
        match sel {
            Some(s) if !s.is_empty() => s.iter().copied().filter(|&i| i < self.points.len()).collect(),
            _ => (0..self.points.len()).collect(),
        }
    }

    /// Random positions and weights (vertical only with `keep_x`). With a grid, x snaps.
    pub fn randomize(&mut self, sel: Option<&[usize]>, keep_x: bool, grid: Option<u32>, rng: &mut Rng) {
        let idx = self.indices(sel);
        let lo = idx.iter().map(|&i| self.points[i].x).fold(1.0f32, f32::min);
        let hi = idx.iter().map(|&i| self.points[i].x).fold(0.0f32, f32::max);
        for &i in &idx {
            let edge = i == 0 || i == self.points.len() - 1 || (sel.is_some() && (self.points[i].x == lo || self.points[i].x == hi));
            let mut y = rng.unit();
            if let Some(g) = grid {
                y = (y * g as f32).round() / g as f32;
            }
            self.points[i].y = y;
            if !keep_x && !edge {
                let mut x = lo + (hi - lo) * rng.unit();
                if let Some(g) = grid {
                    x = (x * g as f32).round() / g as f32;
                }
                self.points[i].x = x;
            }
            self.points[i].kind = match rng.next_u32() % 3 {
                0 => PointKind::Hard,
                1 => PointKind::Medium,
                _ => PointKind::Soft,
            };
            self.points[i].curve = if rng.unit() < 0.3 { rng.bipolar() * 0.6 } else { 0.0 };
        }
        self.sanitize();
    }

    /// Repeats the wave (or the selection's range) `times` times in the same space.
    pub fn repeat(&mut self, times: usize, sel: Option<&[usize]>) {
        let times = times.max(1);
        let (x0, x1) = match sel {
            Some(s) if s.len() >= 2 => {
                let xs: Vec<f32> = s.iter().filter_map(|&i| self.points.get(i)).map(|p| p.x).collect();
                (xs.iter().copied().fold(1.0, f32::min), xs.iter().copied().fold(0.0, f32::max))
            }
            _ => (0.0, 1.0),
        };
        if x1 - x0 < 1e-4 {
            return;
        }
        let src: Vec<Point> = self.points.iter().filter(|p| p.x >= x0 - 1e-6 && p.x <= x1 + 1e-6).copied().collect();
        let w = (x1 - x0) / times as f32;
        let mut pts = Vec::new();
        for k in 0..times {
            for (j, p) in src.iter().enumerate() {
                if k > 0 && j == 0 && (src[0].y - src[src.len() - 1].y).abs() < 1e-6 {
                    continue;
                }
                pts.push(Point { x: x0 + k as f32 * w + (p.x - x0) / times as f32, ..*p });
            }
        }
        self.replace_range(x0, x1, &pts);
    }

    /// Moves the wave (or the selection) by `dx` of the cycle, wrapping the whole wave around.
    pub fn shift(&mut self, dx: f32, sel: Option<&[usize]>) {
        match sel {
            Some(s) if !s.is_empty() => {
                for &i in s {
                    if i > 0 && i + 1 < self.points.len() {
                        self.points[i].x = (self.points[i].x + dx).clamp(0.0, 1.0);
                    }
                }
                self.sanitize();
            }
            _ => {
                // Resample the whole wave, rotated, keeping its points
                let mut pts: Vec<Point> = Vec::new();
                for p in &self.points[..self.points.len() - 1] {
                    pts.push(Point { x: (p.x + dx).rem_euclid(1.0), ..*p });
                }
                pts.sort_by(|a, b| a.x.total_cmp(&b.x));
                let edge_y = self.raw_at((-dx).rem_euclid(1.0));
                let mut all = vec![Point::new(0.0, edge_y)];
                all.extend(pts.into_iter().filter(|p| p.x > 1e-6 && p.x < 1.0 - 1e-6));
                all.push(Point::new(1.0, edge_y));
                self.points = all;
                self.sanitize();
            }
        }
    }

    /// Reverses the wave (or the selection's range) in time.
    pub fn flip_h(&mut self, sel: Option<&[usize]>) {
        let idx = self.indices(sel);
        let lo = idx.iter().map(|&i| self.points[i].x).fold(1.0f32, f32::min);
        let hi = idx.iter().map(|&i| self.points[i].x).fold(0.0f32, f32::max);
        let mut pts: Vec<Point> = idx.iter().map(|&i| self.points[i]).collect();
        // A segment's bend belongs to its first point: after reversing, to the other end, mirrored
        let curves: Vec<f32> = pts.iter().map(|p| p.curve).collect();
        for (j, p) in pts.iter_mut().enumerate() {
            p.x = lo + hi - p.x;
            p.curve = if j > 0 { -curves[j - 1] } else { 0.0 };
        }
        pts.reverse();
        if sel.is_some() {
            self.replace_range(lo, hi, &pts);
        } else {
            self.points = pts;
            self.sanitize();
        }
    }

    /// Turns the wave (or the selection) upside down.
    pub fn flip_v(&mut self, sel: Option<&[usize]>) {
        for i in self.indices(sel) {
            self.points[i].y = 1.0 - self.points[i].y;
            self.points[i].curve = -self.points[i].curve;
        }
    }

    /// Scales the wave's values into `lo..hi` (keeping its shape).
    pub fn fit_to(&mut self, lo: f32, hi: f32) {
        let (a, b) = self.points.iter().fold((1.0f32, 0.0f32), |(l, h), p| (l.min(p.y), h.max(p.y)));
        let span = b - a;
        for p in &mut self.points {
            p.y = if span < 1e-6 { 0.5 * (lo + hi) } else { lo + (p.y - a) / span * (hi - lo) };
        }
    }

    /// Snaps the points (or the selected ones) to a grid of `cells` across and `rows` down.
    pub fn snap(&mut self, cells: u32, rows: u32, sel: Option<&[usize]>) {
        for i in self.indices(sel) {
            let p = &mut self.points[i];
            p.x = (p.x * cells as f32).round() / cells as f32;
            if rows > 0 {
                p.y = (p.y * rows as f32).round() / rows as f32;
            }
        }
        self.sanitize();
    }

    /// Sets the corner kind of every point (or the selected ones).
    pub fn set_kind(&mut self, kind: PointKind, sel: Option<&[usize]>) {
        for i in self.indices(sel) {
            self.points[i].kind = kind;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_wave_renders_flat() {
        let w = Wave::flat(0.3);
        let mut t = [0.0; 64];
        w.render(&mut t);
        assert!(t.iter().all(|&v| (v - 0.3).abs() < 1e-6));
    }

    #[test]
    fn ramp_and_steps() {
        let w = Wave::from_points(vec![Point::new(0.0, 0.0), Point::new(1.0, 1.0)]);
        let mut t = [0.0; 100];
        w.render(&mut t);
        assert!((t[50] - 0.5).abs() < 1e-5);
        // A hard step at 0.5
        let s = Wave::from_points(vec![Point::new(0.0, 1.0), Point::new(0.5, 1.0), Point::new(0.5, 0.0), Point::new(1.0, 0.0)]);
        s.render(&mut t);
        assert_eq!(t[49], 1.0);
        assert_eq!(t[50], 0.0);
    }

    #[test]
    fn medium_step_is_rounded_but_short() {
        let mut s = Wave::from_points(vec![Point::new(0.0, 1.0), Point::new(0.5, 1.0), Point::new(0.5, 0.0), Point::new(1.0, 0.0)]);
        s.set_kind(PointKind::Medium, None);
        let mut t = vec![0.0; TABLE];
        s.render(&mut t);
        let mid = TABLE / 2;
        assert!(t[mid] > 0.2 && t[mid] < 0.8, "{}", t[mid]);
        assert!(t[mid - 20] > 0.99 && t[mid + 20] < 0.01);
        // No jump larger than a fraction per table step
        let worst = t.windows(2).skip(mid - 30).take(60).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(worst < 0.2, "{worst}");
    }

    #[test]
    fn soft_points_make_a_smooth_curve() {
        let mut w = Wave::from_points(vec![Point::new(0.0, 0.5), Point::new(0.25, 1.0), Point::new(0.75, 0.0), Point::new(1.0, 0.5)]);
        w.set_kind(PointKind::Soft, None);
        let mut t = vec![0.0; TABLE];
        w.render(&mut t);
        // Second differences stay small everywhere (no corners)
        let worst = t.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max);
        assert!(worst < 2e-4, "{worst}");
    }

    #[test]
    fn editing_keeps_order_and_ends() {
        let mut w = Wave::flat(0.5);
        let i = w.insert(Point::new(0.3, 0.9));
        assert_eq!(i, 1);
        w.move_point(1, 2.0, 0.1);
        assert_eq!(w.points[1].x, 1.0);
        w.repeat(2, None);
        assert!(w.points.first().unwrap().x == 0.0 && w.points.last().unwrap().x == 1.0);
        w.flip_h(None);
        w.shift(0.25, None);
        let mut rng = Rng::new(7);
        w.randomize(None, false, Some(16), &mut rng);
        for p in w.points.windows(2) {
            assert!(p[0].x <= p[1].x);
        }
        assert_eq!(w.points[0].x, 0.0);
        assert_eq!(w.points.last().unwrap().x, 1.0);
    }

    #[test]
    fn average_clips() {
        let w = Wave::flat(0.8);
        assert!((w.average(0.5) - 1.0).abs() < 1e-6);
        assert!((w.average(-0.3) - 0.5).abs() < 1e-6);
    }
}
