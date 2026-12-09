//! Band-level editing operations shared by the display, the band panel and menus.

use crate::params::{
    BandParams, EqParams, Placement, SatType, ShapeParam, SlopeParam, SpectralBandParams,
    WeightPlacement, MAX_FREQ, MIN_FREQ, NUM_BANDS, THRESHOLD_AUTO,
};
use craft_dsp::filter::{design_band, BandDesign, Sos};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;

/// Common parameter interface shared by Main EQ bands (`BandParams`) and Spectral Weighting EQ
/// bands (`SpectralBandParams`).
pub trait BandSlot {
    fn used_p(&self) -> &BoolParam;
    fn enabled_p(&self) -> &BoolParam;
    fn shape_p(&self) -> &EnumParam<ShapeParam>;
    fn slope_p(&self) -> &EnumParam<SlopeParam>;
    fn freq_p(&self) -> &FloatParam;
    fn gain_p(&self) -> &FloatParam;
    fn q_p(&self) -> &FloatParam;
}

impl BandSlot for BandParams {
    fn used_p(&self) -> &BoolParam { &self.used }
    fn enabled_p(&self) -> &BoolParam { &self.enabled }
    fn shape_p(&self) -> &EnumParam<ShapeParam> { &self.shape }
    fn slope_p(&self) -> &EnumParam<SlopeParam> { &self.slope }
    fn freq_p(&self) -> &FloatParam { &self.freq }
    fn gain_p(&self) -> &FloatParam { &self.gain }
    fn q_p(&self) -> &FloatParam { &self.q }
}

impl BandSlot for SpectralBandParams {
    fn used_p(&self) -> &BoolParam { &self.used }
    fn enabled_p(&self) -> &BoolParam { &self.enabled }
    fn shape_p(&self) -> &EnumParam<ShapeParam> { &self.shape }
    fn slope_p(&self) -> &EnumParam<SlopeParam> { &self.slope }
    fn freq_p(&self) -> &FloatParam { &self.freq }
    fn gain_p(&self) -> &FloatParam { &self.gain }
    fn q_p(&self) -> &FloatParam { &self.q }
}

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

/// Cyan-family hues for Spectral Weighting EQ bands so they stay distinct from Main EQ bands.
pub fn weight_color(index: usize) -> egui::Color32 {
    use egui::Color32 as C;
    const HUES: [C; 8] = [
        C::from_rgb(0x38, 0xc9, 0xd8), // spectral cyan
        C::from_rgb(0x52, 0xb7, 0xff), // azure
        C::from_rgb(0x2e, 0xd8, 0xb8), // seafoam
        C::from_rgb(0x6b, 0x9b, 0xff), // periwinkle
        C::from_rgb(0x45, 0xe0, 0xe8), // ice cyan
        C::from_rgb(0x4a, 0xd6, 0x98), // mint teal
        C::from_rgb(0x70, 0xc4, 0xf8), // sky
        C::from_rgb(0x2c, 0xb8, 0xc8), // deep cyan
    ];
    HUES[index % HUES.len()]
}

/// First unused slot in any 24-band array. `reserved` marks slots claimed this frame.
pub fn first_free_in<B: BandSlot>(bands: &[B; NUM_BANDS], reserved: &[bool; NUM_BANDS]) -> Option<usize> {
    (0..NUM_BANDS).find(|&i| !bands[i].used_p().value() && !reserved[i])
}

/// Indices of in-use slots, sorted by frequency.
pub fn used_by_freq_in<B: BandSlot>(bands: &[B; NUM_BANDS]) -> Vec<usize> {
    let mut v: Vec<usize> = (0..NUM_BANDS)
        .filter(|&i| bands[i].used_p().value())
        .collect();
    v.sort_by(|&a, &b| {
        bands[a]
            .freq_p()
            .value()
            .total_cmp(&bands[b].freq_p().value())
    });
    v
}

/// The first unused band slot. `reserved` marks slots that were just claimed but whose `used`
/// flag hasn't round-tripped through the host yet.
pub fn first_free(params: &EqParams, reserved: &[bool; NUM_BANDS]) -> Option<usize> {
    first_free_in(&params.bands, reserved)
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

pub fn delete_in<B: BandSlot>(setter: &ParamSetter, bands: &[B; NUM_BANDS], i: usize) {
    set_param(setter, bands[i].used_p(), false);
}

pub fn clear_all_in<B: BandSlot>(setter: &ParamSetter, bands: &[B; NUM_BANDS]) {
    for b in bands {
        if b.used_p().value() {
            set_param(setter, b.used_p(), false);
        }
    }
}

pub fn delete(setter: &ParamSetter, params: &EqParams, i: usize) {
    delete_in(setter, &params.bands, i);
}

fn copy_common<A: BandSlot, B: BandSlot>(setter: &ParamSetter, src: &A, dst: &B) {
    set_param(setter, dst.enabled_p(), src.enabled_p().value());
    set_param(setter, dst.shape_p(), src.shape_p().value());
    set_param(setter, dst.slope_p(), src.slope_p().value());
    set_param(setter, dst.freq_p(), src.freq_p().value());
    set_param(setter, dst.gain_p(), src.gain_p().value());
    set_param(setter, dst.q_p(), src.q_p().value());
}

/// Copies every setting of band `from` into band `to`.
fn copy_band(setter: &ParamSetter, params: &EqParams, from: usize, to: usize) {
    let (a, b) = (&params.bands[from], &params.bands[to]);
    copy_common(setter, a, b);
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

/// Creates a new Spectral Weighting EQ band in the first free slot.
pub fn create_weight(
    setter: &ParamSetter,
    params: &EqParams,
    reserved: &mut [bool; NUM_BANDS],
    new: NewBand,
) -> Option<usize> {
    let i = first_free_in(&params.spectral.bands, reserved)?;
    reserved[i] = true;
    let b = &params.spectral.bands[i];
    set_param(setter, &b.enabled, true);
    set_param(setter, &b.shape, new.shape);
    set_param(setter, &b.freq, new.freq.clamp(MIN_FREQ, MAX_FREQ));
    set_param(setter, &b.gain, new.gain);
    set_param(setter, &b.q, new.q);
    set_param(setter, &b.slope, new.slope);
    set_param(setter, &b.placement, WeightPlacement::from_placement(new.placement));
    set_param(setter, &b.used, true);
    Some(i)
}

/// Splits a Spectral Weighting EQ band into an L/R or M/S pair.
pub fn split_weight(
    setter: &ParamSetter,
    params: &EqParams,
    reserved: &mut [bool; NUM_BANDS],
    i: usize,
) -> Option<usize> {
    let j = first_free_in(&params.spectral.bands, reserved)?;
    reserved[j] = true;
    let (first, second) = if params.spectral.bands[i].placement.value().is_mid_side() {
        (WeightPlacement::Mid, WeightPlacement::Side)
    } else {
        (WeightPlacement::Left, WeightPlacement::Right)
    };
    copy_common(setter, &params.spectral.bands[i], &params.spectral.bands[j]);
    set_param(setter, &params.spectral.bands[i].placement, first);
    set_param(setter, &params.spectral.bands[j].placement, second);
    set_param(setter, &params.spectral.bands[j].used, true);
    Some(j)
}

/// Copies the Main EQ curve's 24 bands into the Spectral Weighting EQ slots.
pub fn copy_main_to_weight(setter: &ParamSetter, params: &EqParams) {
    for (src, dst) in params.bands.iter().zip(&params.spectral.bands) {
        if src.used.value() {
            copy_common(setter, src, dst);
            set_param(
                setter,
                &dst.placement,
                WeightPlacement::from_placement(src.placement.value()),
            );
            set_param(setter, &dst.used, true);
        } else if dst.used.value() {
            set_param(setter, &dst.used, false);
        }
    }
}

/// Static design for one Spectral Weighting EQ band.
pub fn weight_display_design(
    params: &EqParams,
    i: usize,
    (freq, gain, q): (f32, f32, f32),
) -> BandDesign {
    let b = &params.spectral.bands[i];
    BandDesign {
        shape: b.shape(),
        freq: freq as f64,
        gain_db: gain as f64,
        q: q as f64,
        slope_db: b.slope.value().db(),
    }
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
