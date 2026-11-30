//! Band-level editing operations shared by the display, the band panel and menus.

use crate::params::{
    BandParams, EqParams, Placement, SatType, ShapeParam, SlopeParam, MAX_FREQ, MIN_FREQ, NUM_BANDS,
    THRESHOLD_AUTO,
};
use craft_dsp::filter::{design_band, BandDesign, Sos};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;

/// Each band's color. Neighbouring slots jump around the hue circle so adjacent bands stay
/// distinct where their fills overlap, and yellow is left out because it is the result curve.
pub fn color(index: usize) -> egui::Color32 {
    use egui::Color32 as C;
    const HUES: [C; 12] = [
        C::from_rgb(0xff, 0x5a, 0x5f), // coral red
        C::from_rgb(0x3f, 0xa9, 0xf5), // sky blue
        C::from_rgb(0xa0, 0x6b, 0xff), // violet
        C::from_rgb(0x2e, 0xd3, 0x8a), // green
        C::from_rgb(0xe4, 0x5c, 0xd8), // magenta
        C::from_rgb(0x1f, 0xd1, 0xc4), // teal
        C::from_rgb(0xff, 0x86, 0x3d), // orange
        C::from_rgb(0x5b, 0x6c, 0xff), // indigo
        C::from_rgb(0x8f, 0xd1, 0x4f), // lime
        C::from_rgb(0xff, 0x6b, 0xa8), // pink
        C::from_rgb(0x4f, 0xd8, 0xff), // cyan
        C::from_rgb(0xc0, 0x7c, 0xff), // lilac
    ];
    HUES[index % HUES.len()]
}

/// The first unused band slot. `reserved` marks slots that were just claimed but whose `used`
/// flag hasn't round-tripped through the host yet.
pub fn first_free(params: &EqParams, reserved: &[bool; NUM_BANDS]) -> Option<usize> {
    (0..NUM_BANDS).find(|&i| !params.bands[i].used.value() && !reserved[i])
}

/// Indices of bands that are in use, sorted by frequency (the order shown in the display).
pub fn used_by_freq(params: &EqParams) -> Vec<usize> {
    let mut v: Vec<usize> = (0..NUM_BANDS)
        .filter(|&i| params.bands[i].used.value())
        .collect();
    v.sort_by(|&a, &b| {
        params.bands[a]
            .freq
            .value()
            .total_cmp(&params.bands[b].freq.value())
    });
    v
}

pub struct NewBand {
    pub shape: ShapeParam,
    pub freq: f32,
    pub gain: f32,
    pub q: f32,
    pub slope: SlopeParam,
    pub dyn_range: f32,
    pub placement: Placement,
}

impl NewBand {
    /// A stereo, non-dynamic band from a fitted or sketched design.
    pub fn from_design(d: &BandDesign) -> Self {
        Self {
            shape: ShapeParam::from_shape(d.shape),
            freq: d.freq as f32,
            gain: (d.gain_db as f32).clamp(-crate::params::MAX_GAIN, crate::params::MAX_GAIN),
            q: (d.q as f32).clamp(0.025, 40.0),
            slope: SlopeParam::from_db(d.slope_db),
            dyn_range: 0.0,
            placement: Placement::Stereo,
        }
    }
}

/// Creates one band per design (as many as there are free slots). Returns the new indices.
pub fn create_many(
    setter: &ParamSetter,
    params: &EqParams,
    reserved: &mut [bool; NUM_BANDS],
    designs: &[BandDesign],
) -> Vec<usize> {
    designs
        .iter()
        .filter_map(|d| create(setter, params, reserved, NewBand::from_design(d)))
        .collect()
}

/// Initializes a free band slot with fresh settings. Returns its index.
///
/// Parameter changes reach the plugin asynchronously, so callers must not read the new values
/// back from `params` in the same frame.
pub fn create(
    setter: &ParamSetter,
    params: &EqParams,
    reserved: &mut [bool; NUM_BANDS],
    new: NewBand,
) -> Option<usize> {
    let i = first_free(params, reserved)?;
    reserved[i] = true;
    let b = &params.bands[i];
    reset_band(setter, b);
    set_param(setter, &b.shape, new.shape);
    set_param(setter, &b.freq, new.freq.clamp(MIN_FREQ, MAX_FREQ));
    set_param(setter, &b.gain, new.gain);
    set_param(setter, &b.q, new.q);
    set_param(setter, &b.slope, new.slope);
    set_param(setter, &b.dyn_range, new.dyn_range);
    set_param(setter, &b.placement, new.placement);
    set_param(setter, &b.used, true);
    Some(i)
}

fn reset_band(setter: &ParamSetter, b: &BandParams) {
    set_param(setter, &b.enabled, true);
    set_param(setter, &b.gain_q, false);
    set_param(setter, &b.dyn_enabled, true);
    set_param(setter, &b.dyn_custom, false);
    set_param(setter, &b.threshold, THRESHOLD_AUTO);
    set_param(setter, &b.attack, 50.0);
    set_param(setter, &b.release, 50.0);
    set_param(setter, &b.sidechain, false);
    set_param(setter, &b.sat_type, SatType::Tape);
    set_param(setter, &b.sat_amount, 0.0);
    set_param(setter, &b.ms_blend, 0.0);
    set_param(setter, &b.ms_freq, 0.0);
    set_param(setter, &b.ms_gain, 0.0);
}

pub fn delete(setter: &ParamSetter, params: &EqParams, i: usize) {
    set_param(setter, &params.bands[i].used, false);
}

/// Copies every setting of band `from` into band `to`.
fn copy_band(setter: &ParamSetter, params: &EqParams, from: usize, to: usize) {
    let (a, b) = (&params.bands[from], &params.bands[to]);
    set_param(setter, &b.enabled, a.enabled.value());
    set_param(setter, &b.shape, a.shape.value());
    set_param(setter, &b.slope, a.slope.value());
    set_param(setter, &b.freq, a.freq.value());
    set_param(setter, &b.gain, a.gain.value());
    set_param(setter, &b.q, a.q.value());
    set_param(setter, &b.placement, a.placement.value());
    set_param(setter, &b.gain_q, a.gain_q.value());
    set_param(setter, &b.dyn_range, a.dyn_range.value());
    set_param(setter, &b.dyn_enabled, a.dyn_enabled.value());
    set_param(setter, &b.dyn_custom, a.dyn_custom.value());
    set_param(setter, &b.threshold, a.threshold.value());
    set_param(setter, &b.attack, a.attack.value());
    set_param(setter, &b.release, a.release.value());
    set_param(setter, &b.sidechain, a.sidechain.value());
    set_param(setter, &b.sat_type, a.sat_type.value());
    set_param(setter, &b.sat_amount, a.sat_amount.value());
    set_param(setter, &b.ms_blend, a.ms_blend.value());
    set_param(setter, &b.ms_freq, a.ms_freq.value());
    set_param(setter, &b.ms_gain, a.ms_gain.value());
    set_param(setter, &b.used, true);
}

/// Splits a band into an L/R (or M/S) pair. Returns the index of the new band.
pub fn split(
    setter: &ParamSetter,
    params: &EqParams,
    reserved: &mut [bool; NUM_BANDS],
    i: usize,
) -> Option<usize> {
    let j = first_free(params, reserved)?;
    reserved[j] = true;
    let (first, second) = if params.bands[i].placement.value().is_mid_side() {
        (Placement::Mid, Placement::Side)
    } else {
        (Placement::Left, Placement::Right)
    };
    copy_band(setter, params, i, j);
    set_param(setter, &params.bands[i].placement, first);
    set_param(setter, &params.bands[j].placement, second);
    Some(j)
}

/// Shape for a band created at a position in the display, as fractions of the display size.
pub fn shape_for_position(x_frac: f32, y_frac: f32) -> ShapeParam {
    if x_frac < 0.04 {
        ShapeParam::LowCut
    } else if x_frac > 0.96 {
        ShapeParam::HighCut
    } else if x_frac < 0.10 {
        ShapeParam::LowShelf
    } else if x_frac > 0.90 {
        ShapeParam::HighShelf
    } else if y_frac > 0.88 {
        ShapeParam::Notch
    } else {
        ShapeParam::Bell
    }
}

/// The static design for a band as shown in the display, with the band's frequency, gain and Q
/// given as `(freq, gain, q)` (the editor may know newer values than the host has reported back).
pub fn display_design(
    params: &EqParams,
    i: usize,
    (freq, gain, q): (f32, f32, f32),
    extra_gain: f32,
) -> BandDesign {
    let gain_scale = params.gain_scale.value() as f64 / 100.0;
    let b = &params.bands[i];
    let shape = b.shape();
    let gain_db = (gain + extra_gain) as f64 * gain_scale;
    BandDesign {
        shape,
        freq: freq as f64,
        gain_db,
        q: crate::params::effective_q(q as f64, gain_db, shape, b.gain_q.value()),
        slope_db: b.slope.value().db(),
    }
}

/// Whether band `i` is an M/S Blend band in this channel layout (mono plays only its mid copy).
pub fn is_blend(params: &EqParams, i: usize, stereo: bool) -> bool {
    stereo && params.bands[i].placement.value() == Placement::MsBlend
}

/// The response of each copy of an M/S Blend band, mid then side, in dB. `extra_gain` is the
/// live dynamic offset. In mono only the mid copy exists; the side curve is then empty.
pub fn blend_curves(
    params: &EqParams,
    i: usize,
    (freq, gain, q): (f32, f32, f32),
    extra_gain: f32,
    sample_rate: f64,
    freqs: &[f64],
) -> [Vec<f32>; 2] {
    let gain_scale = params.gain_scale.value() as f64 / 100.0;
    let b = &params.bands[i];
    let base = BandDesign {
        shape: b.shape(),
        freq: freq as f64,
        gain_db: (gain + extra_gain) as f64 * gain_scale,
        q: q as f64,
        slope_db: b.slope.value().db(),
    };
    let copies = crate::params::ms_blend_designs(
        &base,
        b.ms_blend.value() as f64,
        b.ms_freq.value() as f64,
        b.ms_gain.value() as f64 * gain_scale,
        b.gain_q.value(),
    );
    copies.map(|(d, mix)| {
        let mut sos = Sos::identity();
        design_band(&d, sample_rate, &mut sos);
        freqs
            .iter()
            .map(|&f| {
                let h = sos.response_at(2.0 * std::f64::consts::PI * f / sample_rate);
                // Faded by mixing with the dry signal: |1 - mix + mix * H|
                let m = (h * mix + (1.0 - mix)).norm();
                (20.0 * m.max(1e-9).log10()) as f32
            })
            .collect()
    })
}

/// Magnitude response in dB at each frequency.
pub fn response_db(design: &BandDesign, sample_rate: f64, freqs: &[f64], out: &mut Vec<f32>) {
    let mut sos = Sos::identity();
    design_band(design, sample_rate, &mut sos);
    out.clear();
    out.extend(
        freqs
            .iter()
            .map(|&f| (20.0 * sos.magnitude(f, sample_rate).max(1e-9).log10()) as f32),
    );
}
