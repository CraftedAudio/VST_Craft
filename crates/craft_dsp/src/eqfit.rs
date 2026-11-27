//! Turning target curves into EQ bands: spectrum matching and curve sketching.
//!
//! Curves live on a fixed log-frequency grid from 20 Hz to 20 kHz.

use crate::filter::{design_band, BandDesign, Shape, Sos};

pub const GRID_POINTS: usize = 240;
pub const GRID_MIN: f64 = 20.0;
pub const GRID_MAX: f64 = 20_000.0;
/// Fits and sketches are designed at this rate; the plugin redesigns at its own rate.
pub const FIT_SAMPLE_RATE: f64 = 96_000.0;

pub fn grid_freq(i: usize) -> f64 {
    GRID_MIN * (GRID_MAX / GRID_MIN).powf(i as f64 / (GRID_POINTS - 1) as f64)
}

pub fn grid() -> Vec<f64> {
    (0..GRID_POINTS).map(grid_freq).collect()
}

/// Fractional grid index of a frequency.
fn grid_pos(freq: f64) -> f64 {
    (freq / GRID_MIN).ln() / (GRID_MAX / GRID_MIN).ln() * (GRID_POINTS - 1) as f64
}

/// Converts averaged FFT power bins (`fft_size / 2 + 1` of them) into dB on the grid, averaging
/// the power within 1/6 octave around each grid point.
pub fn power_to_grid(power: &[f32], sample_rate: f64, fft_size: usize) -> Vec<f32> {
    let bin_hz = sample_rate / fft_size as f64;
    let last = power.len().saturating_sub(1);
    grid()
        .iter()
        .map(|&f| {
            let lo = f * 2f64.powf(-1.0 / 12.0) / bin_hz;
            let hi = f * 2f64.powf(1.0 / 12.0) / bin_hz;
            let (a, b) = (lo.ceil() as usize, (hi.floor() as usize).min(last));
            let p = if b >= a && a <= last {
                power[a..=b].iter().map(|&x| x as f64).sum::<f64>() / (b - a + 1) as f64
            } else {
                // Fewer than one bin in range: interpolate
                let x = (f / bin_hz).min(last as f64);
                let i = x.floor() as usize;
                let t = x - i as f64;
                power[i] as f64 * (1.0 - t) + power[(i + 1).min(last)] as f64 * t
            };
            (10.0 * (p + 1e-20).log10()) as f32
        })
        .collect()
}

/// Moving average over `octaves` on the grid.
pub fn smooth(curve: &[f32], octaves: f64) -> Vec<f32> {
    let per_oct = (GRID_POINTS - 1) as f64 / (GRID_MAX / GRID_MIN).log2();
    let half = ((octaves * per_oct) / 2.0).round().max(0.0) as usize;
    (0..curve.len())
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half).min(curve.len() - 1);
            curve[a..=b].iter().sum::<f32>() / (b - a + 1) as f32
        })
        .collect()
}

/// The correction curve that turns `input` into `reference`: their difference with the overall
/// level difference removed, smoothed and limited. The level offset is the median difference
/// between 100 Hz and 10 kHz, so a localized tonal difference doesn't shift the whole curve.
pub fn match_target(input: &[f32], reference: &[f32]) -> Vec<f32> {
    let diff: Vec<f32> = reference.iter().zip(input).map(|(r, i)| r - i).collect();
    let (lo, hi) = (grid_pos(100.0) as usize, grid_pos(10_000.0) as usize);
    let mut mid: Vec<f32> = diff[lo..=hi].to_vec();
    mid.sort_unstable_by(f32::total_cmp);
    let offset = mid[mid.len() / 2];
    smooth(&diff, 1.0 / 6.0)
        .into_iter()
        .map(|d| (d - offset).clamp(-24.0, 24.0))
        .collect()
}

/// Magnitude response of one band on the grid, in dB.
pub fn response(design: &BandDesign) -> Vec<f32> {
    let mut sos = Sos::identity();
    design_band(design, FIT_SAMPLE_RATE, &mut sos);
    grid()
        .iter()
        .map(|&f| (20.0 * sos.magnitude(f, FIT_SAMPLE_RATE).max(1e-9).log10()) as f32)
        .collect()
}

pub fn sum_responses(designs: &[BandDesign]) -> Vec<f32> {
    let mut total = vec![0.0f32; GRID_POINTS];
    for d in designs {
        for (t, r) in total.iter_mut().zip(response(d)) {
            *t += r;
        }
    }
    total
}

/// Solves the small symmetric system `a x = b` in place (Gaussian elimination with pivoting).
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap_or(col);
        a.swap(col, pivot);
        b.swap(col, pivot);
        let d = a[col][col];
        if d.abs() < 1e-12 {
            continue;
        }
        for row in col + 1..n {
            let f = a[row][col] / d;
            for k in col..n {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = if a[row][row].abs() < 1e-12 {
            0.0
        } else {
            (b[row] - s) / a[row][row]
        };
    }
    x
}

const UNIT_DB: f64 = 6.0;
const MAX_FIT_GAIN: f64 = 24.0;

/// Fits up to `max_bands` bands to `target`. Element `n` of the result is the solution using
/// `n + 1` bands, so a "detail" control can pick any of them. Stops early once the curve is
/// matched within half a dB.
pub fn fit(target: &[f32], max_bands: usize) -> Vec<Vec<BandDesign>> {
    let freqs = grid();
    let lo_k = grid_pos(25.0) as usize;
    let hi_k = grid_pos(18_000.0) as usize;
    let mut kinds: Vec<BandDesign> = Vec::new();
    let mut units: Vec<Vec<f32>> = Vec::new();
    let mut gains: Vec<f64> = Vec::new();
    let mut results = Vec::new();

    for _ in 0..max_bands {
        let mut residual: Vec<f32> = target.to_vec();
        for (u, g) in units.iter().zip(&gains) {
            for (r, v) in residual.iter_mut().zip(u) {
                *r -= v * *g as f32;
            }
        }
        let sm = smooth(&residual, 1.0 / 3.0);
        let Some(k) = (lo_k..=hi_k).max_by(|&a, &b| sm[a].abs().total_cmp(&sm[b].abs())) else {
            break;
        };
        let peak = sm[k];
        if peak.abs() < 0.5 {
            break;
        }

        // Width of the error region at half its peak
        let half = peak.abs() / 2.0;
        let same = |i: usize| sm[i].signum() == peak.signum() && sm[i].abs() > half;
        let mut left = k;
        while left > 0 && same(left - 1) {
            left -= 1;
        }
        let mut right = k;
        while right < GRID_POINTS - 1 && same(right + 1) {
            right += 1;
        }

        let design = if left == 0 && freqs[k] < 250.0 {
            BandDesign {
                shape: Shape::LowShelf,
                freq: freqs[right],
                gain_db: 0.0,
                q: 1.0,
                slope_db: 12.0,
            }
        } else if right == GRID_POINTS - 1 && freqs[k] > 4000.0 {
            BandDesign {
                shape: Shape::HighShelf,
                freq: freqs[left],
                gain_db: 0.0,
                q: 1.0,
                slope_db: 12.0,
            }
        } else {
            let bw = (freqs[right] / freqs[left]).log2().max(0.15);
            BandDesign {
                shape: Shape::Bell,
                freq: freqs[k],
                gain_db: 0.0,
                q: q_for_bandwidth(bw).clamp(0.3, 10.0),
                slope_db: 12.0,
            }
        };

        let unit = response(&BandDesign {
            gain_db: UNIT_DB,
            ..design
        })
        .into_iter()
        .map(|v| v / UNIT_DB as f32)
        .collect();
        kinds.push(design);
        units.push(unit);

        // Least-squares gains for all bands (with a little regularization)
        let n = units.len();
        let mut a = vec![vec![0.0; n]; n];
        let mut b = vec![0.0; n];
        for i in 0..n {
            for j in 0..n {
                a[i][j] = units[i]
                    .iter()
                    .zip(&units[j])
                    .map(|(x, y)| (*x as f64) * (*y as f64))
                    .sum::<f64>();
            }
            a[i][i] += 1e-3;
            b[i] = units[i]
                .iter()
                .zip(target)
                .map(|(x, t)| (*x as f64) * (*t as f64))
                .sum();
        }
        gains = solve(a, b)
            .into_iter()
            .map(|g| g.clamp(-MAX_FIT_GAIN, MAX_FIT_GAIN))
            .collect();

        results.push(
            kinds
                .iter()
                .zip(&gains)
                .map(|(d, g)| BandDesign { gain_db: *g, ..*d })
                .collect(),
        );
    }
    results
}

/// Q of a 2nd-order bell whose half-gain points are `octaves` apart.
pub fn q_for_bandwidth(octaves: f64) -> f64 {
    let x = std::f64::consts::LN_2 / 2.0 * octaves;
    1.0 / (2.0 * x.sinh())
}

/// A point of a sketched curve.
#[derive(Debug, Clone, Copy)]
pub struct SketchPoint {
    pub freq: f64,
    pub db: f32,
}

/// The display the sketch was drawn in.
#[derive(Debug, Clone, Copy)]
pub struct SketchView {
    pub fmin: f64,
    pub fmax: f64,
    pub range_db: f32,
}

const SLOPES: [f64; 8] = [6.0, 12.0, 18.0, 24.0, 36.0, 48.0, 72.0, 96.0];

fn nearest_slope(db_per_oct: f64) -> f64 {
    *SLOPES
        .iter()
        .min_by(|a, b| (*a - db_per_oct).abs().total_cmp(&(*b - db_per_oct).abs()))
        .unwrap()
}

/// Frequency where the stroke crosses `level` between points `a` and `b` (searching from `a`).
fn crossing(points: &[SketchPoint], range: std::ops::RangeInclusive<usize>, level: f32) -> Option<f64> {
    let idx: Vec<usize> = range.collect();
    for w in idx.windows(2) {
        let (p, q) = (points[w[0]], points[w[1]]);
        if (p.db - level).signum() != (q.db - level).signum() {
            let t = ((level - p.db) / (q.db - p.db)) as f64;
            return Some(p.freq * (q.freq / p.freq).powf(t.clamp(0.0, 1.0)));
        }
    }
    None
}

/// Interprets a stroke drawn from left to right as EQ bands. Every excursion away from the 0 dB
/// line becomes one band: excursions that start at the left edge or end at the right edge become
/// shelves (or cuts when drawn all the way down), others become bells (or notches when deep and
/// narrow). The steepness of the stroke sets the Q or slope.
pub fn interpret_sketch(points: &[SketchPoint], view: &SketchView) -> Vec<BandDesign> {
    if points.len() < 2 {
        return Vec::new();
    }
    let span = (view.fmax / view.fmin).ln();
    let frac = |f: f64| (f / view.fmin).ln() / span;
    let near = (view.range_db * 0.08).max(0.6);
    let deep = -view.range_db * 0.85;
    let last = points.len() - 1;
    let starts_at_edge = frac(points[0].freq) < 0.06;
    let ends_at_edge = frac(points[last].freq) > 0.94;

    // Split into excursions away from 0 dB
    let mut segments = Vec::new();
    let mut start = None;
    for (i, p) in points.iter().enumerate() {
        let away = p.db.abs() > near;
        match (away, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                segments.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        segments.push((s, last));
    }

    let mut bands = Vec::new();
    for (a, b) in segments {
        let peak_i = (a..=b)
            .max_by(|&i, &j| points[i].db.abs().total_cmp(&points[j].db.abs()))
            .unwrap();
        let peak = points[peak_i];
        let at_left = a == 0 && starts_at_edge;
        let at_right = b == last && ends_at_edge;

        if at_left || at_right {
            let low = at_left && !(at_right && peak_i > (a + b) / 2);
            // The transition region is on the inside of the edge
            let inner = if low { peak_i..=b } else { a..=peak_i };
            if peak.db <= deep {
                // Cut filter: corner at -3 dB, slope from the steepness of the stroke
                let corner = crossing(points, inner.clone(), -3.0).unwrap_or(points[if low { b } else { a }].freq);
                let lower = crossing(points, inner, view.range_db * -0.6).unwrap_or(peak.freq);
                let octaves = (corner / lower).log2().abs().max(0.05);
                let steepness = (view.range_db as f64 * 0.6 - 3.0) / octaves;
                bands.push(BandDesign {
                    shape: if low { Shape::LowCut } else { Shape::HighCut },
                    freq: corner,
                    gain_db: 0.0,
                    q: 1.0,
                    slope_db: nearest_slope(steepness),
                });
            } else {
                // Shelf: plateau gain from the outer third, corner at half gain
                let outer: Vec<f32> = if low {
                    points[a..=a + (b - a) / 3].iter().map(|p| p.db).collect()
                } else {
                    points[b - (b - a) / 3..=b].iter().map(|p| p.db).collect()
                };
                let gain = outer.iter().sum::<f32>() / outer.len() as f32;
                let corner = crossing(points, inner, gain / 2.0)
                    .unwrap_or(points[if low { b } else { a }].freq);
                bands.push(BandDesign {
                    shape: if low { Shape::LowShelf } else { Shape::HighShelf },
                    freq: corner,
                    gain_db: gain as f64,
                    q: 1.0,
                    slope_db: 12.0,
                });
            }
            continue;
        }

        // Bell or notch, width from the half-gain points
        let half = peak.db / 2.0;
        let left = crossing(points, a.saturating_sub(1)..=peak_i, half).unwrap_or(points[a].freq);
        let right = crossing(points, peak_i..=(b + 1).min(last), half);
        let octaves = match right {
            Some(r) => (r / left).log2(),
            // Still being drawn: assume a symmetric shape
            None => 2.0 * (peak.freq / left).log2(),
        }
        .abs()
        .max(0.05);
        let q = q_for_bandwidth(octaves).clamp(0.2, 30.0);
        if peak.db <= deep && octaves < 0.5 {
            bands.push(BandDesign {
                shape: Shape::Notch,
                freq: peak.freq,
                gain_db: 0.0,
                q,
                slope_db: 12.0,
            });
        } else {
            bands.push(BandDesign {
                shape: Shape::Bell,
                freq: peak.freq,
                gain_db: peak.db as f64,
                q,
                slope_db: 12.0,
            });
        }
    }
    bands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bell(f: f64, g: f64, q: f64) -> BandDesign {
        BandDesign {
            shape: Shape::Bell,
            freq: f,
            gain_db: g,
            q,
            slope_db: 12.0,
        }
    }

    fn rms_error(a: &[f32], b: &[f32]) -> f32 {
        (a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>() / a.len() as f32).sqrt()
    }

    #[test]
    fn fit_recovers_known_curve() {
        let truth = [
            bell(120.0, 4.0, 0.8),
            bell(2500.0, -5.0, 1.5),
            BandDesign {
                shape: Shape::HighShelf,
                freq: 8000.0,
                gain_db: 3.0,
                q: 1.0,
                slope_db: 12.0,
            },
        ];
        let target = sum_responses(&truth);
        let fits = fit(&target, 8);
        let best = fits.last().unwrap();
        let err = rms_error(&sum_responses(best), &target);
        assert!(err < 0.5, "rms error {err} with {} bands", best.len());
        // More bands never make it worse
        let e1 = rms_error(&sum_responses(&fits[0]), &target);
        assert!(e1 >= err);
    }

    #[test]
    fn matching_ignores_overall_level() {
        let input: Vec<f32> = (0..GRID_POINTS).map(|i| -20.0 - i as f32 * 0.01).collect();
        let reference: Vec<f32> = input.iter().map(|v| v + 7.0).collect();
        let t = match_target(&input, &reference);
        assert!(t.iter().all(|v| v.abs() < 0.2));
    }

    #[test]
    fn power_to_grid_reads_flat_spectrum() {
        let power = vec![0.01f32; 4097];
        let g = power_to_grid(&power, 48_000.0, 8192);
        assert!(g.iter().all(|v| (v + 20.0).abs() < 0.01));
    }

    fn stroke(f: impl Fn(f64) -> f32) -> Vec<SketchPoint> {
        (0..200)
            .map(|i| {
                let freq = 10.0 * 3000f64.powf(i as f64 / 199.0);
                SketchPoint { freq, db: f(freq) }
            })
            .collect()
    }

    const VIEW: SketchView = SketchView {
        fmin: 10.0,
        fmax: 30_000.0,
        range_db: 12.0,
    };

    #[test]
    fn sketch_single_bump_is_a_bell() {
        let target = response(&bell(1000.0, 6.0, 1.0));
        let pts = stroke(|f| {
            let pos = grid_pos(f.clamp(GRID_MIN, GRID_MAX)).round() as usize;
            target[pos.min(GRID_POINTS - 1)]
        });
        let bands = interpret_sketch(&pts, &VIEW);
        assert_eq!(bands.len(), 1, "{bands:?}");
        let b = bands[0];
        assert_eq!(b.shape, Shape::Bell);
        assert!((b.freq / 1000.0).log2().abs() < 0.15, "{}", b.freq);
        assert!((b.gain_db - 6.0).abs() < 0.5);
        assert!((b.q - 1.0).abs() < 0.4, "q {}", b.q);
    }

    #[test]
    fn sketch_edges_become_cuts_and_shelves() {
        // Drawn up from the bottom at the left edge, a bump in the middle, and raised at the end
        let pts = stroke(|f| {
            if f < 60.0 {
                -12.0 * (1.0 - (f / 60.0).log2().clamp(-1.0, 0.0).abs() as f32).max(0.0) - 12.0 * ((60.0 / f).log2().clamp(0.0, 1.0) as f32)
            } else if (400.0..1600.0).contains(&f) {
                -4.0
            } else if f > 9000.0 {
                3.0
            } else {
                0.0
            }
        });
        let bands = interpret_sketch(&pts, &VIEW);
        let shapes: Vec<Shape> = bands.iter().map(|b| b.shape).collect();
        assert_eq!(shapes, vec![Shape::LowCut, Shape::Bell, Shape::HighShelf], "{bands:?}");
        assert!((bands[2].gain_db - 3.0).abs() < 0.3);
    }
}
