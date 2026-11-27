//! From an alignment to the source map: for every output frame, the (fractional) frame of the
//! take that plays there.
//!
//! The alignment's offset is cleaned up first: frames where both takes sound are trusted, the
//! gaps between them are bridged in a straight line, and the result is smoothed over about
//! 25 ms. The time tightness then scales the offset (0 leaves the take where it is, 1 lines it
//! up fully); changes in tightness (region edges, bypassed stretches) are eased over 60 ms. Sync
//! markers pin a moment of the take to a time, fading in and out over their borders. Finally the
//! map's speed is held between half and twice real time, so no edit can make the take jump or
//! run backward.

use super::align::Alignment;
use super::at_frame;

/// The slowest and fastest the take may be played (relative speed).
pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.0;

/// A sync marker in frames: the take's moment `src` plays at `at`, blending back to the plain
/// alignment over `left` and `right` frames either side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkerFrames {
    pub at: f32,
    pub src: f32,
    pub left: f32,
    pub right: f32,
}

/// The default border either side of a marker that has been moved `moved` frames: at least
/// 150 ms, and wide enough to keep the stretch gentle.
pub fn marker_border(moved: f32) -> f32 {
    (0.15 * super::FRAME_RATE).max(2.5 * moved.abs())
}

/// The alignment's offset with unreliable frames bridged and smoothed (frames).
pub fn smooth_offset(a: &Alignment) -> Vec<f32> {
    let n = a.frames();
    if n == 0 {
        return Vec::new();
    }
    // A 5-frame median of the trusted frames removes single-frame jitter
    let reliable: Vec<bool> = a.weight.iter().map(|w| *w >= 0.5).collect();
    let mut v = vec![f32::NAN; n];
    let mut window = Vec::with_capacity(5);
    for i in 0..n {
        if !reliable[i] {
            continue;
        }
        window.clear();
        for k in i.saturating_sub(2)..(i + 3).min(n) {
            if reliable[k] {
                window.push(a.offset[k]);
            }
        }
        window.sort_by(|x, y| x.total_cmp(y));
        v[i] = window[window.len() / 2];
    }
    // Bridge the gaps in a straight line (hold at the ends)
    let Some(first) = v.iter().position(|x| !x.is_nan()) else {
        // Nothing trusted: keep the alignment's own (overall) offset
        return a.offset.clone();
    };
    let mut prev = first;
    for i in 0..n {
        if !v[i].is_nan() {
            if i > prev + 1 {
                let (a0, a1) = (v[prev], v[i]);
                for k in prev + 1..i {
                    v[k] = a0 + (a1 - a0) * (k - prev) as f32 / (i - prev) as f32;
                }
            }
            prev = i;
        }
    }
    let (head, last) = (v[first], v[prev]);
    v[..first].fill(head);
    v[prev + 1..].fill(last);
    gaussian(&v, 2.0)
}

/// Gaussian smoothing with `sigma` frames (ends held).
fn gaussian(v: &[f32], sigma: f32) -> Vec<f32> {
    let radius = (sigma * 3.0).ceil() as i64;
    let kernel: Vec<f32> = (-radius..=radius).map(|k| (-(k * k) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = kernel.iter().sum();
    let n = v.len() as i64;
    (0..n)
        .map(|i| (-radius..=radius).zip(&kernel).map(|(k, w)| w * v[(i + k).clamp(0, n - 1) as usize]).sum::<f32>() / sum)
        .collect()
}

/// A moving average over `2 * radius + 1` frames (ends held).
fn moving_average(v: &[f32], radius: usize) -> Vec<f32> {
    let n = v.len();
    if n == 0 {
        return Vec::new();
    }
    let mut prefix = vec![0.0f64; n + 1];
    for (i, x) in v.iter().enumerate() {
        prefix[i + 1] = prefix[i] + *x as f64;
    }
    (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(radius), (i + radius + 1).min(n));
            // Pad by holding the end values, so the ends don't drift toward the middle
            let missing_left = radius.saturating_sub(i) as f64;
            let missing_right = (i + radius + 1).saturating_sub(n) as f64;
            let total = prefix[b] - prefix[a] + missing_left * v[0] as f64 + missing_right * v[n - 1] as f64;
            (total / (2 * radius + 1) as f64) as f32
        })
        .collect()
}

/// The source map: for each output frame, the take's frame that plays there. `offset` is the
/// smoothed offset ([`smooth_offset`]), `tightness` the time tightness per frame (0..1, already
/// 0 in bypassed stretches).
pub fn source_map(offset: &[f32], tightness: &[f32], markers: &[MarkerFrames]) -> Vec<f32> {
    let n = offset.len();
    let k = moving_average(&tightness[..n.min(tightness.len())], 6);
    let mut src: Vec<f32> = (0..n).map(|i| i as f32 + k.get(i).copied().unwrap_or(0.0) * offset[i]).collect();
    for m in markers {
        let delta = m.src - at_frame(&src, m.at);
        let from = (m.at - m.left).floor().max(0.0) as usize;
        let to = ((m.at + m.right).ceil().max(0.0) as usize).min(n);
        for (i, s) in src.iter_mut().enumerate().take(to).skip(from) {
            let x = i as f32;
            let w = if x <= m.at {
                if m.left <= 0.0 { 1.0 } else { 0.5 - 0.5 * (std::f32::consts::PI * (x - (m.at - m.left)) / m.left).cos() }
            } else if m.right <= 0.0 {
                0.0
            } else {
                0.5 + 0.5 * (std::f32::consts::PI * (x - m.at) / m.right).cos()
            };
            *s += w.clamp(0.0, 1.0) * delta;
        }
    }
    limit_speed(&src)
}

/// Holds the map's speed between [`MIN_SPEED`] and [`MAX_SPEED`]: the average of a forward and
/// a backward pass, so corrections spread both ways.
pub fn limit_speed(src: &[f32]) -> Vec<f32> {
    let n = src.len();
    if n < 2 {
        return src.to_vec();
    }
    let mut f = src.to_vec();
    for i in 1..n {
        f[i] = src[i].clamp(f[i - 1] + MIN_SPEED, f[i - 1] + MAX_SPEED);
    }
    let mut b = src.to_vec();
    for i in (0..n - 1).rev() {
        b[i] = src[i].clamp(b[i + 1] - MAX_SPEED, b[i + 1] - MIN_SPEED);
    }
    f.iter().zip(&b).map(|(x, y)| 0.5 * (x + y)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alignment(offset: Vec<f32>) -> Alignment {
        let n = offset.len();
        Alignment { offset, weight: vec![1.0; n] }
    }

    #[test]
    fn tightness_scales_the_correction() {
        let off = smooth_offset(&alignment(vec![10.0; 400]));
        let full = source_map(&off, &[1.0; 400], &[]);
        let half = source_map(&off, &[0.5; 400], &[]);
        let none = source_map(&off, &[0.0; 400], &[]);
        assert!((full[200] - 210.0).abs() < 1e-3);
        assert!((half[200] - 205.0).abs() < 1e-3);
        assert!((none[200] - 200.0).abs() < 1e-3);
    }

    #[test]
    fn untrusted_frames_are_bridged() {
        let mut a = alignment((0..400).map(|i| if i < 200 { 0.0 } else { 20.0 }).collect());
        // Rubbish in the middle, where neither take sounds
        for i in 150..250 {
            a.offset[i] = -80.0;
            a.weight[i] = 0.0;
        }
        let off = smooth_offset(&a);
        assert!(off[149].abs() < 0.5 && (off[250] - 20.0).abs() < 0.5);
        assert!((off[200] - 10.0).abs() < 1.0, "{}", off[200]);
    }

    #[test]
    fn a_marker_pins_the_take_and_fades_back() {
        let off = vec![0.0; 600];
        let m = MarkerFrames { at: 300.0, src: 320.0, left: 60.0, right: 60.0 };
        let src = source_map(&off, &[1.0; 600], &[m]);
        assert!((src[300] - 320.0).abs() < 0.5, "{}", src[300]);
        assert!((src[200] - 200.0).abs() < 1e-3 && (src[400] - 400.0).abs() < 1e-3);
    }

    #[test]
    fn the_speed_stays_in_bounds() {
        // A jump back by 40 frames would play the take backward
        let src: Vec<f32> = (0..400).map(|i| i as f32 - if i >= 200 { 40.0 } else { 0.0 }).collect();
        let out = limit_speed(&src);
        for w in out.windows(2) {
            let speed = w[1] - w[0];
            assert!((MIN_SPEED - 1e-3..=MAX_SPEED + 1e-3).contains(&speed), "{speed}");
        }
        assert!((out[0] - 0.0).abs() < 1e-3 && (out[399] - 359.0).abs() < 1e-3);
    }
}
