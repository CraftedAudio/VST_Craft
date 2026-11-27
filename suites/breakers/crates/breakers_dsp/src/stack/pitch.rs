//! Pitch matching: how far (in cents) each output frame of a take is moved toward the
//! reference's pitch.
//!
//! Where both takes are voiced, the difference is taken to the nearest octave (so octave
//! doubles match too). Differences beyond a minor third are taken as a different note (a
//! harmony part) and left alone. The pitch tightness then decides how much of the difference is
//! removed; it is weighted for smooth results:
//!
//! - from 100 % down to 50 %, the take is pulled to within a growing tolerance of the reference,
//!   up to a quarter tone (50 cents) at 50 %
//! - from 50 % down to 0 %, that correction fades out to none
//!
//! With vibrato ignored, frames where either take has vibrato (a 3.5 to 9 Hz wobble of more than
//! about 12 cents) are left alone. Unvoiced frames carry the correction of the voiced frames
//! around them, and the result is smoothed over about 15 ms.

use super::at_frame;

/// Differences up to this (cents) are corrected fully; beyond [`REACH_END`] not at all.
const REACH: f32 = 300.0;
const REACH_END: f32 = 450.0;
/// The tolerance at 50 % pitch tightness (cents).
const QUARTER_TONE: f32 = 50.0;

/// The correction (cents) for a difference `delta` (reference minus take) at tightness `t`.
pub fn pull(delta: f32, t: f32) -> f32 {
    let shrink = |x: f32, tol: f32| x.signum() * (x.abs() - tol).max(0.0);
    let t = t.clamp(0.0, 1.0);
    if t >= 0.5 {
        shrink(delta, (1.0 - t) / 0.5 * QUARTER_TONE)
    } else {
        t / 0.5 * shrink(delta, QUARTER_TONE)
    }
}

/// The take's pitch (Hz, 0 unvoiced) at each output frame, read through the source map.
pub fn take_f0_out(take_f0: &[f32], src: &[f32]) -> Vec<f32> {
    src.iter()
        .map(|s| {
            let k = s.round();
            if k < 0.0 || k as usize >= take_f0.len() {
                return 0.0;
            }
            let (a, b) = (s.floor().max(0.0) as usize, (s.ceil().max(0.0) as usize).min(take_f0.len() - 1));
            if take_f0[a] > 0.0 && take_f0[b] > 0.0 {
                at_frame(take_f0, *s)
            } else {
                take_f0[k as usize]
            }
        })
        .collect()
}

/// How much vibrato (0..1) each frame of a pitch track has.
pub fn vibrato(f0: &[f32]) -> Vec<f32> {
    let n = f0.len();
    let cents: Vec<f32> = f0.iter().map(|f| if *f > 0.0 { 1200.0 * (f / 100.0).log2() } else { f32::NAN }).collect();
    // The wobble around a 155 ms average of the voiced frames
    let mut residual = vec![f32::NAN; n];
    for i in 0..n {
        if cents[i].is_nan() {
            continue;
        }
        let (a, b) = (i.saturating_sub(15), (i + 16).min(n));
        let (sum, count) = cents[a..b].iter().filter(|c| !c.is_nan()).fold((0.0, 0), |(s, c), v| (s + v, c + 1));
        residual[i] = cents[i] - sum / count as f32;
    }
    let mut amount = vec![0.0f32; n];
    let half = 30;
    for i in 0..n {
        let (a, b) = (i.saturating_sub(half), (i + half).min(n));
        let window = &residual[a..b];
        let voiced: Vec<f32> = window.iter().copied().filter(|r| !r.is_nan()).collect();
        if voiced.len() < (b - a) * 3 / 4 {
            continue;
        }
        let rms = (voiced.iter().map(|r| r * r).sum::<f32>() / voiced.len() as f32).sqrt();
        let crossings = voiced.windows(2).filter(|w| (w[0] > 0.0) != (w[1] > 0.0)).count();
        let rate = crossings as f32 / 2.0 / ((b - a) as f32 / super::FRAME_RATE);
        if rms > 12.0 && (3.5..9.0).contains(&rate) {
            amount[i] = 1.0;
        }
    }
    // Ease in and out over 50 ms
    let mut out = vec![0.0; n];
    for i in 0..n {
        let (a, b) = (i.saturating_sub(5), (i + 6).min(n));
        out[i] = amount[a..b].iter().sum::<f32>() / (b - a) as f32;
    }
    out
}

/// What the correction is computed from.
pub struct PitchInput<'a> {
    /// The reference's pitch at each output frame (Hz, 0 unvoiced or ignored).
    pub reference_f0: &'a [f32],
    /// The take's pitch at each output frame ([`take_f0_out`]).
    pub take_f0: &'a [f32],
    /// Pitch tightness per output frame (0..1; 0 where pitch sync is off or bypassed).
    pub tightness: &'a [f32],
    /// Leave frames with vibrato alone.
    pub ignore_vibrato: bool,
}

/// The correction in cents for each output frame.
pub fn correction(p: &PitchInput) -> Vec<f32> {
    let n = p.take_f0.len();
    let vib = if p.ignore_vibrato {
        let (a, b) = (vibrato(p.reference_f0), vibrato(p.take_f0));
        a.iter().zip(&b).map(|(x, y)| x.max(*y)).collect()
    } else {
        vec![0.0; n]
    };
    let mut c = vec![f32::NAN; n];
    for i in 0..n {
        let (fr, ft) = (p.reference_f0.get(i).copied().unwrap_or(0.0), p.take_f0[i]);
        if fr <= 0.0 || ft <= 0.0 {
            continue;
        }
        let mut delta = 1200.0 * (fr / ft).log2();
        delta -= 1200.0 * (delta / 1200.0).round();
        let reach = ((REACH_END - delta.abs()) / (REACH_END - REACH)).clamp(0.0, 1.0);
        let t = p.tightness.get(i).copied().unwrap_or(0.0);
        c[i] = pull(delta, t) * reach * (1.0 - vib[i]);
    }
    // Unvoiced frames carry their neighbors' correction (it only matters where there's pitch)
    let Some(first) = c.iter().position(|x| !x.is_nan()) else {
        return vec![0.0; n];
    };
    let mut prev = first;
    for i in first + 1..n {
        if !c[i].is_nan() {
            for k in prev + 1..i {
                c[k] = c[prev] + (c[i] - c[prev]) * (k - prev) as f32 / (i - prev) as f32;
            }
            prev = i;
        }
    }
    let (head, tail) = (c[first], c[prev]);
    c[..first].fill(head);
    c[prev + 1..].fill(tail);
    // Smooth over about 15 ms
    let mut out = vec![0.0; n];
    for i in 0..n {
        let (a, b) = (i.saturating_sub(3), (i + 4).min(n));
        out[i] = c[a..b].iter().sum::<f32>() / (b - a) as f32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tightness_curve() {
        assert!((pull(30.0, 1.0) - 30.0).abs() < 1e-4);
        assert!((pull(-30.0, 1.0) + 30.0).abs() < 1e-4);
        // At 75 % a 25 cent tolerance stays
        assert!((pull(40.0, 0.75) - 15.0).abs() < 1e-3);
        // At 50 % anything inside a quarter tone stays
        assert_eq!(pull(45.0, 0.5), 0.0);
        assert!((pull(80.0, 0.5) - 30.0).abs() < 1e-3);
        assert!((pull(80.0, 0.25) - 15.0).abs() < 1e-3);
        assert_eq!(pull(80.0, 0.0), 0.0);
    }

    #[test]
    fn pulls_a_flat_take_and_leaves_a_harmony_alone() {
        let n = 200;
        let reference = vec![220.0; n];
        let flat = vec![220.0 * 2f32.powf(-30.0 / 1200.0); n];
        let fifth = vec![330.0; n];
        let octave = vec![440.0 * 2f32.powf(20.0 / 1200.0); n];
        let tight = vec![1.0; n];
        let run = |take: &[f32]| correction(&PitchInput { reference_f0: &reference, take_f0: take, tightness: &tight, ignore_vibrato: false })[100];
        assert!((run(&flat) - 30.0).abs() < 0.5);
        assert!(run(&fifth).abs() < 0.5);
        // An octave double 20 cents sharp is brought in
        assert!((run(&octave) + 20.0).abs() < 0.5);
    }

    #[test]
    fn finds_vibrato() {
        let n = 400;
        let f0: Vec<f32> = (0..n).map(|i| 220.0 * 2f32.powf(40.0 * (std::f32::consts::TAU * 5.5 * i as f32 / super::super::FRAME_RATE).sin() / 1200.0)).collect();
        let v = vibrato(&f0);
        assert!(v[200] > 0.9);
        assert!(vibrato(&vec![220.0; n])[200] < 0.1);
    }
}
