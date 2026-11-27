//! Matching a take against a reference.
//!
//! First the take's overall lag is found by correlating where the two takes are active (up to
//! two seconds either way). Then dynamic time warping runs in a band around that lag, comparing
//! the mel spectra (each take's average tone taken out, so different mics and singers still
//! match), levels and level changes. Steps may stretch the take to between half and twice its
//! speed. The result is, for every frame of the timeline, how far ahead (positive) or behind the
//! take is, and how much that frame can be trusted (both takes sounding).

use super::analysis::{Features, MEL_BANDS};

/// How far the warp may move a frame from the take's overall lag (seconds).
pub const MAX_SHIFT_S: f32 = 0.6;
/// How far the overall lag is searched (seconds).
const LAG_SEARCH_S: f32 = 2.0;

/// Cost of a frame where only one take sounds, and where neither does.
const COST_ONE: f32 = 1.0;
const COST_NONE: f32 = 0.05;

#[derive(Debug, Clone, Default)]
pub struct Alignment {
    /// For each timeline frame, the take's frame that lines up with it minus the frame.
    pub offset: Vec<f32>,
    /// 1 where the offset is reliable: both takes sound and one of them changes (an onset, an
    /// end, a new vowel or consonant). Inside a held note any position matches equally well, so
    /// those frames are 0 and get bridged.
    pub weight: Vec<f32>,
}

impl Alignment {
    pub fn frames(&self) -> usize {
        self.offset.len()
    }
}

/// Mel vectors with the take's average tone removed and scaled to unit length, the level
/// relative to the take's median and its change over 10 ms.
struct Prepared {
    mel: Vec<[f32; MEL_BANDS]>,
    level: Vec<f32>,
    rise: Vec<f32>,
    active: Vec<bool>,
    landmark: Vec<bool>,
}

fn prepare(f: &Features) -> Prepared {
    let n = f.frames();
    let mut mean = [0.0f32; MEL_BANDS];
    let mut count = 0;
    let mut levels = Vec::new();
    for k in 0..n {
        if f.active[k] {
            for (m, v) in mean.iter_mut().zip(&f.mel[k]) {
                *m += v;
            }
            count += 1;
            levels.push(f.level_db[k]);
        }
    }
    if count > 0 {
        mean.iter_mut().for_each(|m| *m /= count as f32);
    }
    levels.sort_by(|a, b| a.total_cmp(b));
    let median = levels.get(levels.len() / 2).copied().unwrap_or(-40.0);
    let mel: Vec<[f32; MEL_BANDS]> = f
        .mel
        .iter()
        .map(|m| {
            let mut v = [0.0f32; MEL_BANDS];
            for ((o, x), mu) in v.iter_mut().zip(m).zip(&mean) {
                *o = x - mu;
            }
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 1e-6 {
                v.iter_mut().for_each(|x| *x /= norm);
            }
            v
        })
        .collect();
    let level: Vec<f32> = f.level_db.iter().map(|l| (l - median).clamp(-40.0, 20.0)).collect();
    let rise: Vec<f32> = (0..n).map(|k| level[k] - level[k.saturating_sub(2)]).collect();
    // Landmarks: where the sound changes (spectrum or level), or starts and stops
    let mut change = vec![false; n];
    for k in 2..n {
        if !f.active[k] && !f.active[k - 2] {
            continue;
        }
        let dot: f32 = mel[k].iter().zip(&mel[k - 2]).map(|(a, b)| a * b).sum::<f32>();
        change[k] = f.active[k] != f.active[k - 2] || 1.0 - dot > 0.08 || rise[k].abs() > 4.0;
    }
    let landmark = (0..n).map(|k| change[k.saturating_sub(2)..(k + 3).min(n)].iter().any(|c| *c)).collect();
    Prepared { mel, level, rise, active: f.active.clone(), landmark }
}

fn cost(r: &Prepared, i: usize, t: &Prepared, j: i64) -> f32 {
    let ra = r.active[i];
    let ta = j >= 0 && (j as usize) < t.active.len() && t.active[j as usize];
    match (ra, ta) {
        (false, false) => COST_NONE,
        (true, false) | (false, true) => COST_ONE,
        (true, true) => {
            let j = j as usize;
            let dot: f32 = r.mel[i].iter().zip(&t.mel[j]).map(|(a, b)| a * b).sum();
            let level = ((r.level[i] - t.level[j]).abs() * 0.015).min(0.3);
            let rise = ((r.rise[i] - t.rise[j]).abs() * 0.02).min(0.4);
            (1.0 - dot) + level + rise
        }
    }
}

/// The take's overall lag in frames: the shift that best lines up the active stretches.
fn overall_lag(r: &[bool], t: &[bool], max: i64) -> i64 {
    let mean = |a: &[bool]| a.iter().filter(|v| **v).count() as f32 / a.len().max(1) as f32;
    let (mr, mt) = (mean(r), mean(t));
    let mut best = (0i64, f32::MIN);
    // From the smallest shift outward, so ties go to the smaller lag
    for step in 0..=2 * max {
        let lag = if step % 2 == 0 { step / 2 } else { -(step + 1) / 2 };
        let mut sum = 0.0;
        for (i, rv) in r.iter().enumerate() {
            let j = i as i64 + lag;
            let tv = j >= 0 && (j as usize) < t.len() && t[j as usize];
            sum += (*rv as u8 as f32 - mr) * (tv as u8 as f32 - mt);
        }
        if sum > best.1 + 1e-3 {
            best = (lag, sum);
        }
    }
    best.0
}

/// Aligns `take` to `reference` (both analyzed at the same rate).
pub fn align(reference: &Features, take: &Features) -> Alignment {
    let n = reference.frames().max(take.frames());
    if n == 0 {
        return Alignment::default();
    }
    let r = prepare(reference);
    let t = prepare(take);
    let mut r_active = r.active.clone();
    r_active.resize(n, false);
    let band = (MAX_SHIFT_S * super::FRAME_RATE) as i64;
    let lag = overall_lag(&r_active, &t.active, (LAG_SEARCH_S * super::FRAME_RATE) as i64);

    // Only the stretch where either take sounds (plus the band) needs warping
    let first = r.active.iter().position(|a| *a).into_iter().chain(t.active.iter().position(|a| *a).map(|j| (j as i64 - lag).max(0) as usize)).min();
    let last = r.active.iter().rposition(|a| *a).into_iter().chain(t.active.iter().rposition(|a| *a).map(|j| (j as i64 - lag).max(0) as usize)).max();
    let (Some(first), Some(last)) = (first, last) else {
        return Alignment { offset: vec![lag as f32; n], weight: vec![0.0; n] };
    };
    let lo = first.saturating_sub(band as usize + 40);
    let hi = (last + band as usize + 40).min(n - 1).min(r.active.len().saturating_sub(1)).max(lo);
    let rows = hi - lo + 1;
    let w = (2 * band + 1) as usize;

    let mut d = vec![f32::INFINITY; rows * w];
    let mut back = vec![0u8; rows * w];
    for row in 0..rows {
        let i = lo + row;
        for o in 0..w {
            let j = i as i64 + lag - band + o as i64;
            let c = cost(&r, i, &t, j);
            if row == 0 {
                d[o] = c;
                continue;
            }
            let mut best = d[(row - 1) * w + o] + c;
            let mut how = 0u8;
            if o >= 1 {
                let v = d[(row - 1) * w + o - 1] + 1.5 * c;
                if v < best {
                    best = v;
                    how = 1;
                }
            }
            if row >= 2 && o + 1 < w {
                let v = d[(row - 2) * w + o + 1] + 1.5 * c;
                if v < best {
                    best = v;
                    how = 2;
                }
            }
            d[row * w + o] = best;
            back[row * w + o] = how;
        }
    }

    // Trace back from the best end
    let mut offsets = vec![f32::NAN; rows];
    let mut row = rows - 1;
    let mut o = (0..w).min_by(|a, b| d[row * w + a].total_cmp(&d[row * w + b])).unwrap_or(band as usize);
    loop {
        offsets[row] = (lag - band + o as i64) as f32;
        if row == 0 {
            break;
        }
        match back[row * w + o] {
            0 => row -= 1,
            1 => {
                row -= 1;
                o -= 1;
            }
            _ => {
                // Skipped a row: it sits halfway (the take moved one frame over two)
                offsets[row - 1] = (lag - band + o as i64) as f32 + 0.5;
                row = row.saturating_sub(2);
                o += 1;
            }
        }
    }

    let mut offset = vec![0.0f32; n];
    let mut weight = vec![0.0f32; n];
    for (i, v) in offset.iter_mut().enumerate() {
        let row = i.clamp(lo, hi) - lo;
        *v = if offsets[row].is_nan() { lag as f32 } else { offsets[row] };
        let j = (i as f32 + *v).round() as i64;
        let in_take = j >= 0 && (j as usize) < t.active.len();
        let take_active = in_take && t.active[j as usize];
        let landmark = r.landmark.get(i).copied().unwrap_or(false) || (in_take && t.landmark[j as usize]);
        weight[i] = (r_active[i] && take_active && landmark && (lo..=hi).contains(&i)) as u8 as f32;
    }
    Alignment { offset, weight }
}

#[cfg(test)]
mod tests {
    use super::super::analysis::tests::{phrase, SR};
    use super::super::FRAME_RATE;
    use super::*;

    /// The (smoothed) offset in seconds the alignment finds `at` seconds into the reference.
    fn offset_at(a: &Alignment, at: f32) -> f32 {
        let smooth = super::super::warp::smooth_offset(a);
        smooth[(at * FRAME_RATE) as usize] / FRAME_RATE
    }

    #[test]
    fn finds_a_late_take() {
        let reference = Features::analyze(&phrase(0.2, 1.0, 0.0, 3.5), SR);
        let take = Features::analyze(&phrase(0.27, 1.0, 0.0, 3.5), SR);
        let a = align(&reference, &take);
        for at in [0.5, 1.4, 2.4] {
            let got = offset_at(&a, at);
            assert!((got - 0.07).abs() < 0.012, "{at}: {got}");
        }
    }

    #[test]
    fn follows_a_take_that_drags() {
        // The take starts on time and drags by 8%: at reference time t it's at 0.2 + 1.08 (t - 0.2)
        let reference = Features::analyze(&phrase(0.2, 1.0, 0.0, 3.5), SR);
        let take = Features::analyze(&phrase(0.2, 1.08, 0.0, 3.5), SR);
        let a = align(&reference, &take);
        for at in [0.4, 1.2, 2.3] {
            let want = 0.08 * (at - 0.2);
            let got = offset_at(&a, at);
            assert!((got - want).abs() < 0.02, "{at}: {got} vs {want}");
        }
    }

    #[test]
    fn matches_a_harmony_by_its_rhythm() {
        // A take a fifth up, early by 50 ms
        let reference = Features::analyze(&phrase(0.3, 1.0, 0.0, 3.5), SR);
        let take = Features::analyze(&phrase(0.25, 1.0, 700.0, 3.5), SR);
        let a = align(&reference, &take);
        for at in [0.6, 1.5] {
            let got = offset_at(&a, at);
            assert!((got + 0.05).abs() < 0.015, "{at}: {got}");
        }
    }
}
