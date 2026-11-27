//! Time correction: a map from output time to source time, edited with Point and Region moves,
//! and a streaming time stretcher that plays captured audio through it.
//!
//! The **warp** is piecewise linear: anchors (output sample, source sample) with straight
//! segments between them and no change outside them. A Point move drags one moment of a range
//! earlier or later, stretching the audio on one side and squeezing it on the other; a Region
//! move does the same with a whole stretch, keeping its inside timing. No segment may be
//! stretched or squeezed beyond 10:1.
//!
//! The **stretcher** (WSOLA) rebuilds the output from overlapping Hann-windowed grains of the
//! source. Each grain is taken near where the warp says, nudged to the position whose waveform
//! best continues the previous grain, so pitch and timbre are untouched. Where the warp is a
//! plain one-to-one copy the grains line up exactly and the audio comes out unchanged.

/// The most a stretch of audio may be expanded or compressed.
pub const MAX_RATIO: f64 = 10.0;

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Warp {
    /// (output sample, source sample), in output order.
    pub anchors: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarpError {
    /// A segment would be stretched or squeezed beyond [`MAX_RATIO`].
    Limit,
    /// The move goes outside its range, or the range is empty.
    Range,
}

impl Warp {
    pub fn is_identity(&self) -> bool {
        self.anchors.iter().all(|(o, s)| (o - s).abs() < 0.5)
    }

    /// The source time for output time `t`.
    pub fn map(&self, t: f64) -> f64 {
        let a = &self.anchors;
        if a.is_empty() || t <= a[0].0 {
            return t - a.first().map_or(0.0, |p| p.0 - p.1);
        }
        if t >= a[a.len() - 1].0 {
            let l = a[a.len() - 1];
            return t - (l.0 - l.1);
        }
        let i = a.partition_point(|p| p.0 <= t);
        let (o0, s0) = a[i - 1];
        let (o1, s1) = a[i];
        if o1 - o0 < 1e-9 {
            return s0;
        }
        s0 + (s1 - s0) * (t - o0) / (o1 - o0)
    }

    /// The output time where source time `s` plays (the warp is monotonic).
    pub fn unmap(&self, s: f64) -> f64 {
        let a = &self.anchors;
        if a.is_empty() || s <= a[0].1 {
            return s + a.first().map_or(0.0, |p| p.0 - p.1);
        }
        if s >= a[a.len() - 1].1 {
            let l = a[a.len() - 1];
            return s + (l.0 - l.1);
        }
        let i = a.partition_point(|p| p.1 <= s);
        let (o0, s0) = a[i - 1];
        let (o1, s1) = a[i];
        if s1 - s0 < 1e-9 {
            return o0;
        }
        o0 + (o1 - o0) * (s - s0) / (s1 - s0)
    }

    /// The local playback rate (source samples per output sample) at output time `t`.
    pub fn rate(&self, t: f64) -> f64 {
        self.map(t + 0.5) - self.map(t - 0.5)
    }

    /// Applies a remapping of output time inside `[a, b]`: `moves` are (new output time, old
    /// output time) pairs inside the range, in order; the range ends stay put.
    fn remap(&self, a: f64, b: f64, moves: &[(f64, f64)]) -> Result<Warp, WarpError> {
        if b - a < 2.0 {
            return Err(WarpError::Range);
        }
        let mut knots = vec![(a, a)];
        knots.extend_from_slice(moves);
        knots.push((b, b));
        if knots.windows(2).any(|w| w[1].0 <= w[0].0 || w[1].1 <= w[0].1) {
            return Err(WarpError::Range);
        }
        // Old output time -> new output time, piecewise linear through the knots
        let to_new = |old: f64| {
            let i = knots.partition_point(|k| k.1 <= old).clamp(1, knots.len() - 1);
            let (n0, o0) = knots[i - 1];
            let (n1, o1) = knots[i];
            n0 + (n1 - n0) * (old - o0) / (o1 - o0)
        };
        let mut anchors: Vec<(f64, f64)> = self.anchors.iter().filter(|p| p.0 < a || p.0 > b).copied().collect();
        // The old warp's inner anchors move with the remap; the knots carry their source times
        for &(o, s) in self.anchors.iter().filter(|p| p.0 > a && p.0 < b) {
            anchors.push((to_new(o), s));
        }
        for &(n, o) in &knots {
            anchors.push((n, self.map(o)));
        }
        anchors.sort_by(|x, y| x.0.total_cmp(&y.0));
        anchors.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-6);
        let w = Warp { anchors };
        if !w.within_limits() {
            return Err(WarpError::Limit);
        }
        Ok(w)
    }

    fn within_limits(&self) -> bool {
        self.anchors.windows(2).all(|p| {
            let (dout, dsrc) = (p[1].0 - p[0].0, p[1].1 - p[0].1);
            dout > 0.0 && dsrc > 0.0 && (dsrc / dout) <= MAX_RATIO + 1e-9 && (dout / dsrc) <= MAX_RATIO + 1e-9
        })
    }

    /// Point move: within `[a, b]`, what plays at output time `from` now plays at `to`.
    pub fn point_move(&self, a: f64, b: f64, from: f64, to: f64) -> Result<Warp, WarpError> {
        if !(from > a && from < b && to > a && to < b) {
            return Err(WarpError::Range);
        }
        self.remap(a, b, &[(to, from)])
    }

    /// Region move: within `[a, b]`, the region `[r0, r1]` moves by `delta` (its inside timing
    /// unchanged).
    pub fn region_move(&self, a: f64, b: f64, r0: f64, r1: f64, delta: f64) -> Result<Warp, WarpError> {
        if !(r0 > a && r1 < b && r1 > r0 && r0 + delta > a && r1 + delta < b) {
            return Err(WarpError::Range);
        }
        self.remap(a, b, &[(r0 + delta, r0), (r1 + delta, r1)])
    }

    /// Removes the anchors that do nothing (on a straight line with their neighbours).
    pub fn simplify(&mut self) {
        let mut i = 1;
        while i + 1 < self.anchors.len() {
            let (a, b, c) = (self.anchors[i - 1], self.anchors[i], self.anchors[i + 1]);
            let f = (b.0 - a.0) / (c.0 - a.0);
            if (a.1 + (c.1 - a.1) * f - b.1).abs() < 0.01 {
                self.anchors.remove(i);
            } else {
                i += 1;
            }
        }
        if self.is_identity() {
            self.anchors.clear();
        }
    }
}

/// Streaming WSOLA renderer for up to two channels.
pub struct Stretcher {
    n: usize,
    hs: usize,
    window: Vec<f32>,
    /// Overlap-add buffers (one grain's worth) per channel, and the output time of their start.
    acc: [Vec<f32>; 2],
    acc_start: i64,
    /// The next output time expected (a different one means a jump).
    next_t: i64,
    /// Source position of the last grain's start.
    prev_src: f64,
    scratch: Vec<f32>,
}

impl Stretcher {
    pub fn new(sr: f32) -> Self {
        let n = ((0.042 * sr) as usize).next_power_of_two().max(256);
        let hs = n / 2;
        // A periodic Hann at 50 % overlap adds up to exactly one
        let window = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
        Self { n, hs, window, acc: [vec![0.0; 2 * n], vec![0.0; 2 * n]], acc_start: i64::MIN, next_t: i64::MIN, prev_src: 0.0, scratch: vec![0.0; n] }
    }

    pub fn reset(&mut self) {
        self.next_t = i64::MIN;
        self.acc_start = i64::MIN;
    }

    /// The best grain start near `target` to follow a grain at `prev` (source positions).
    fn align<F: Fn(usize, i64) -> f32>(&mut self, target: f64, prev: f64, src: &F) -> f64 {
        let natural = prev + self.hs as f64;
        if (target - natural).abs() < 1.0 {
            return natural;
        }
        let half = self.n / 2;
        let reach = (self.hs / 2) as i64;
        // The continuation of the previous grain, decimated
        let step = 4usize;
        let base = natural.round() as i64;
        for (k, s) in self.scratch.iter_mut().enumerate().take(half / step) {
            *s = src(0, base + (k * step) as i64);
        }
        let corr = |at: i64, scratch: &[f32]| -> f32 {
            let (mut xy, mut yy) = (0.0f32, 1e-9f32);
            for (k, &x) in scratch.iter().enumerate().take(half / step) {
                let y = src(0, at + (k * step) as i64);
                xy += x * y;
                yy += y * y;
            }
            xy / yy.sqrt()
        };
        let t = target.round() as i64;
        let mut best = (t, f32::MIN);
        let mut d = -reach;
        while d <= reach {
            let c = corr(t + d, &self.scratch);
            if c > best.1 {
                best = (t + d, c);
            }
            d += step as i64;
        }
        let coarse = best.0;
        for d in -(step as i64)..=(step as i64) {
            let c = corr(coarse + d, &self.scratch);
            if c > best.1 {
                best = (coarse + d, c);
            }
        }
        best.0 as f64
    }

    /// Adds the grain that starts at output time `g`.
    fn grain<F: Fn(usize, i64) -> f32>(&mut self, g: i64, warp: &Warp, src: &F, channels: usize, fresh: bool) {
        let target = warp.map((g + self.n as i64 / 2) as f64) - (self.n / 2) as f64;
        let start = if fresh { target } else { self.align(target, self.prev_src, src) };
        self.prev_src = start;
        let s0 = start.round() as i64;
        let len = self.acc[0].len();
        for ch in 0..channels {
            for k in 0..self.n {
                let at = (g - self.acc_start) as usize + k;
                self.acc[ch][at % len] += src(ch, s0 + k as i64) * self.window[k];
            }
        }
    }

    /// The output sample(s) at output time `t` (call with consecutive times; a jump restarts).
    /// `src(ch, pos)` reads the source (0 outside it).
    pub fn render<F: Fn(usize, i64) -> f32>(&mut self, t: i64, warp: &Warp, src: &F, channels: usize) -> [f32; 2] {
        let channels = channels.clamp(1, 2);
        let hs = self.hs as i64;
        if t != self.next_t {
            // Start over: the grain before this one and the one containing it
            for a in &mut self.acc {
                a.fill(0.0);
            }
            let g = t.div_euclid(hs) * hs - hs;
            self.acc_start = g;
            self.grain(g, warp, src, channels, true);
            self.grain(g + hs, warp, src, channels, false);
            // What lies before `t` is never played: clear it so it can't come round again
            let len = self.acc[0].len();
            for pos in g..t {
                for a in &mut self.acc {
                    a[(pos - g) as usize % len] = 0.0;
                }
            }
        }
        self.next_t = t + 1;
        // A grain starts here
        if t.rem_euclid(hs) == 0 && t > self.acc_start + hs {
            self.grain(t, warp, src, channels, false);
        }
        let len = self.acc[0].len();
        let i = (t - self.acc_start) as usize % len;
        let mut out = [0.0f32; 2];
        for (ch, o) in out.iter_mut().enumerate().take(channels) {
            *o = self.acc[ch][i];
            self.acc[ch][i] = 0.0;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_and_region_moves() {
        let w = Warp::default();
        assert_eq!(w.map(123.0), 123.0);
        // Within 0..1000, what was at 400 now plays at 500
        let p = w.point_move(0.0, 1000.0, 400.0, 500.0).unwrap();
        assert!((p.map(500.0) - 400.0).abs() < 1e-6);
        assert!((p.map(250.0) - 200.0).abs() < 1e-6);
        assert!((p.map(1000.0) - 1000.0).abs() < 1e-6);
        assert!((p.map(2000.0) - 2000.0).abs() < 1e-6);
        assert!((p.unmap(400.0) - 500.0).abs() < 1e-6);
        // A region keeps its inside timing
        let r = w.region_move(0.0, 1000.0, 300.0, 500.0, -100.0).unwrap();
        assert!((r.map(200.0) - 300.0).abs() < 1e-6);
        assert!((r.map(300.0) - 400.0).abs() < 1e-6);
        assert!((r.rate(250.0) - 1.0).abs() < 1e-6);
        // Moves compose
        let rr = r.point_move(0.0, 1000.0, 300.0, 350.0).unwrap();
        assert!((rr.map(350.0) - 400.0).abs() < 1e-6);
    }

    #[test]
    fn the_ten_to_one_limit_holds() {
        let w = Warp::default();
        assert_eq!(w.point_move(0.0, 1000.0, 500.0, 10.0), Err(WarpError::Limit));
        assert!(w.point_move(0.0, 1000.0, 500.0, 100.0).is_ok());
        assert_eq!(w.point_move(0.0, 1000.0, 500.0, 1200.0), Err(WarpError::Range));
    }

    fn tone(i: i64) -> f32 {
        if i < 0 {
            0.0
        } else {
            (i as f32 * 0.031).sin() * 0.5 + (i as f32 * 0.0123).sin() * 0.3
        }
    }

    #[test]
    fn identity_plays_the_source_unchanged() {
        let mut s = Stretcher::new(48_000.0);
        let w = Warp::default();
        let src = |_: usize, i: i64| tone(i);
        let worst = (5000..20_000).map(|t| (s.render(t, &w, &src, 1)[0] - tone(t)).abs()).skip(10).fold(0.0f32, f32::max);
        assert!(worst < 1e-4, "{worst}");
    }

    #[test]
    fn a_stretch_keeps_the_pitch() {
        // Play 0..24000 over 0..48000 (half speed): the tone's period stays the same
        let w = Warp { anchors: vec![(0.0, 0.0), (48_000.0, 24_000.0)] };
        let mut s = Stretcher::new(48_000.0);
        let src = |_: usize, i: i64| (i as f32 * std::f32::consts::TAU * 220.0 / 48_000.0).sin() * (i >= 0) as u8 as f32;
        let out: Vec<f32> = (0..48_000).map(|t| s.render(t, &w, &src, 1)[0]).collect();
        // Zero crossings per second of output: about 440 (220 Hz)
        let crossings = out[4000..44_000].windows(2).filter(|p| p[0] <= 0.0 && p[1] > 0.0).count();
        let hz = crossings as f32 / (40_000.0 / 48_000.0);
        assert!((hz - 220.0).abs() < 6.0, "{hz}");
        let rms = (out[4000..44_000].iter().map(|v| v * v).sum::<f32>() / 40_000.0).sqrt();
        assert!(rms > 0.55 && rms < 0.85, "{rms}");
    }
}
