//! Band-level editing operations shared by the display, the band panel and menus.

use crate::params::{BandParams, DynMode, Slope, TerraceParams, MAX_FREQ, MIN_FREQ, NUM_BANDS};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;

/// Narrowest band, in octaves.
pub const MIN_WIDTH_OCT: f32 = 1.0 / 6.0;
/// Width of a newly created band, in octaves.
pub const DEFAULT_WIDTH_OCT: f32 = 1.5;

/// The first unused band slot. `reserved` marks slots that were just claimed but whose `used`
/// flag hasn't round-tripped through the host yet.
pub fn first_free(params: &TerraceParams, reserved: &[bool; NUM_BANDS]) -> Option<usize> {
    (0..NUM_BANDS).find(|&i| !params.bands[i].used.value() && !reserved[i])
}

pub fn edges(params: &TerraceParams, i: usize) -> (f32, f32) {
    let b = &params.bands[i];
    (b.freq_lo.value(), b.freq_hi.value().max(b.freq_lo.value()))
}

/// Bands in use, sorted by frequency.
pub fn used_sorted(params: &TerraceParams) -> Vec<usize> {
    let mut v: Vec<usize> = (0..NUM_BANDS).filter(|&i| params.bands[i].used.value()).collect();
    v.sort_by(|&a, &b| params.bands[a].center().total_cmp(&params.bands[b].center()));
    v
}

/// The used bands directly below and above band `i`.
pub fn neighbors(params: &TerraceParams, i: usize) -> (Option<usize>, Option<usize>) {
    let order = used_sorted(params);
    match order.iter().position(|&j| j == i) {
        Some(k) => (
            k.checked_sub(1).map(|k| order[k]),
            order.get(k + 1).copied(),
        ),
        None => (None, None),
    }
}

/// How far band `i` may extend: from the band below's high edge to the band above's low edge.
pub fn limits(params: &TerraceParams, i: usize) -> (f32, f32) {
    let (below, above) = neighbors(params, i);
    (
        below.map_or(MIN_FREQ, |j| edges(params, j).1),
        above.map_or(MAX_FREQ, |j| edges(params, j).0),
    )
}

/// The empty stretch of spectrum around `freq`, or `None` if a band covers it.
pub fn gap_at(params: &TerraceParams, freq: f32) -> Option<(f32, f32)> {
    let mut lo = MIN_FREQ;
    let mut hi = MAX_FREQ;
    for i in used_sorted(params) {
        let (a, b) = edges(params, i);
        if freq >= a && freq <= b {
            return None;
        }
        if b <= freq {
            lo = lo.max(b);
        }
        if a >= freq {
            hi = hi.min(a);
        }
    }
    Some((lo, hi))
}

/// The band covering `freq`, if any.
pub fn band_at(params: &TerraceParams, freq: f32) -> Option<usize> {
    used_sorted(params).into_iter().find(|&i| {
        let (a, b) = edges(params, i);
        freq >= a && freq <= b
    })
}

fn reset_band(setter: &ParamSetter, b: &BandParams) {
    set_param(setter, &b.slope_lo, Slope::S12);
    set_param(setter, &b.slope_hi, Slope::S12);
    for p in [
        &b.threshold,
        &b.range,
        &b.attack,
        &b.release,
        &b.ratio,
        &b.knee,
        &b.lookahead,
        &b.level,
        &b.pan,
        &b.sc_lo,
        &b.sc_hi,
        &b.link,
    ] {
        set_param(setter, p, p.default_plain_value());
    }
    set_param(setter, &b.mode, DynMode::Compress);
    for p in [&b.bypass, &b.solo, &b.mute, &b.sc_free, &b.sc_ext, &b.audition, &b.link_side] {
        set_param(setter, p, false);
    }
}

/// Initializes a free band slot spanning `lo..hi`. Returns its index.
///
/// Parameter changes reach the plugin asynchronously, so callers must not read the new values
/// back from `params` in the same frame.
pub fn create(setter: &ParamSetter, params: &TerraceParams, reserved: &mut [bool; NUM_BANDS], lo: f32, hi: f32) -> Option<usize> {
    let i = first_free(params, reserved)?;
    reserved[i] = true;
    let b = &params.bands[i];
    reset_band(setter, b);
    set_param(setter, &b.freq_lo, lo);
    set_param(setter, &b.freq_hi, hi);
    set_param(setter, &b.used, true);
    Some(i)
}

/// Creates a band of the default width centered on `freq`, fitted into the free space there.
pub fn create_at(setter: &ParamSetter, params: &TerraceParams, reserved: &mut [bool; NUM_BANDS], freq: f32) -> Option<(usize, f32, f32)> {
    let (gap_lo, gap_hi) = gap_at(params, freq)?;
    if (gap_hi / gap_lo).log2() < MIN_WIDTH_OCT {
        return None;
    }
    let half = 2f32.powf(DEFAULT_WIDTH_OCT / 2.0);
    let mut lo = (freq / half).max(gap_lo);
    let mut hi = (freq * half).min(gap_hi);
    if (hi / lo).log2() < MIN_WIDTH_OCT {
        let mid = (lo * hi).sqrt();
        let h = 2f32.powf(MIN_WIDTH_OCT / 2.0);
        lo = (mid / h).max(gap_lo);
        hi = (lo * h * h).min(gap_hi);
    }
    let i = create(setter, params, reserved, lo, hi)?;
    Some((i, lo, hi))
}

pub fn delete(setter: &ParamSetter, params: &TerraceParams, i: usize) {
    let b = &params.bands[i];
    set_param(setter, &b.used, false);
    set_param(setter, &b.solo, false);
    set_param(setter, &b.audition, false);
}

/// A band's placement during a move: its edges and whether it is one of the bands being moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub lo: f32,
    pub hi: f32,
    pub moving: bool,
    /// Center frequency at the start of the drag, which fixes the bands' order.
    pub key: f32,
}

/// Makes room for moved bands: a band in the way is first squashed down to the
/// minimum width, then pushed along (and pushes the next one in turn). `bands` holds every band
/// at its position from the start of the drag, with the moving ones already at their new place;
/// the others are adjusted in place. Working from the start positions means dragging back
/// restores the neighbors.
pub fn make_room(bands: &mut [Placed], rightward: bool) {
    let min_w = 2f32.powf(MIN_WIDTH_OCT);
    let mut order: Vec<usize> = (0..bands.len()).collect();
    order.sort_by(|&a, &b| bands[a].key.total_cmp(&bands[b].key));
    if rightward {
        let mut barrier = MIN_FREQ;
        for i in order {
            let b = &mut bands[i];
            if !b.moving {
                b.lo = b.lo.max(barrier).min(MAX_FREQ / min_w);
                b.hi = b.hi.max(b.lo * min_w).min(MAX_FREQ);
            }
            barrier = barrier.max(b.hi);
        }
    } else {
        let mut barrier = MAX_FREQ;
        for i in order.into_iter().rev() {
            let b = &mut bands[i];
            if !b.moving {
                b.hi = b.hi.min(barrier).max(MIN_FREQ * min_w);
                b.lo = b.lo.min(b.hi / min_w).max(MIN_FREQ);
            }
            barrier = barrier.min(b.lo);
        }
    }
}

/// Inserts a new band at the crossover shared by `below` and `above`, taking space from both.
pub fn split(setter: &ParamSetter, params: &TerraceParams, reserved: &mut [bool; NUM_BANDS], below: usize, above: usize) -> Option<usize> {
    let (a_lo, c) = edges(params, below);
    let (_, b_hi) = edges(params, above);
    let room_below = (c / a_lo).log2() - MIN_WIDTH_OCT;
    let room_above = (b_hi / c).log2() - MIN_WIDTH_OCT;
    let half = room_below.min(room_above).min(0.5);
    if half < MIN_WIDTH_OCT / 2.0 {
        return None;
    }
    let lo = c / 2f32.powf(half);
    let hi = c * 2f32.powf(half);
    let i = create(setter, params, reserved, lo, hi)?;
    set_param(setter, &params.bands[below].freq_hi, lo);
    set_param(setter, &params.bands[above].freq_lo, hi);
    Some(i)
}

/// Separates two snapped bands, leaving a small gap between them.
pub fn unsnap(setter: &ParamSetter, params: &TerraceParams, below: usize, above: usize) {
    let (a_lo, c) = edges(params, below);
    let (_, b_hi) = edges(params, above);
    let step = 2f32.powf(1.0 / 12.0);
    if (c / step / a_lo).log2() >= MIN_WIDTH_OCT {
        set_param(setter, &params.bands[below].freq_hi, c / step);
    }
    if (b_hi / (c * step)).log2() >= MIN_WIDTH_OCT {
        set_param(setter, &params.bands[above].freq_lo, c * step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(lo: f32, hi: f32, moving: bool) -> Placed {
        Placed { lo, hi, moving, key: (lo * hi).sqrt() }
    }

    /// A moved band, keyed by where it started.
    fn moved(lo: f32, hi: f32, start: f32) -> Placed {
        Placed { lo, hi, moving: true, key: start }
    }

    fn close(a: f32, b: f32) -> bool {
        (a / b).log2().abs() < 1e-4
    }

    #[test]
    fn neighbors_are_squashed_then_pushed() {
        let min_w = 2f32.powf(MIN_WIDTH_OCT);
        // Band 0 moved from 100..200 to 300..600, into 400..1600, followed by 1600..3200
        let mut b = [moved(300.0, 600.0, 141.0), placed(400.0, 1600.0, false), placed(1600.0, 3200.0, false)];
        make_room(&mut b, true);
        assert!(close(b[1].lo, 600.0) && close(b[1].hi, 1600.0), "squashed: {:?}", b[1]);
        assert_eq!(b[2].lo, 1600.0);
        assert_eq!(b[2].hi, 3200.0);

        // Further: the squashed band is pushed and pushes the next one
        let mut b = [moved(1500.0, 3000.0, 141.0), placed(400.0, 1600.0, false), placed(1600.0, 3200.0, false)];
        make_room(&mut b, true);
        assert!(close(b[1].lo, 3000.0) && close(b[1].hi, 3000.0 * min_w), "{:?}", b[1]);
        assert!(close(b[2].lo, 3000.0 * min_w) && close(b[2].hi, 3000.0 * min_w * min_w), "{:?}", b[2]);
    }

    #[test]
    fn bands_out_of_the_way_stay_put_and_left_pushes_work() {
        let mut b = [placed(1000.0, 2000.0, true), placed(100.0, 200.0, false), placed(5000.0, 9000.0, false)];
        make_room(&mut b, true);
        assert_eq!((b[1].lo, b[1].hi), (100.0, 200.0));
        assert_eq!((b[2].lo, b[2].hi), (5000.0, 9000.0));

        // Moving left into a band that reaches down to the lowest frequency squashes it from above
        let mut b = [moved(150.0, 400.0, 1000.0), placed(MIN_FREQ, 300.0, false)];
        make_room(&mut b, false);
        assert_eq!(b[1].lo, MIN_FREQ);
        assert!(close(b[1].hi, 150.0), "{:?}", b[1]);
    }
}