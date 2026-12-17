//! The interactive EQ display.

use super::bands::{self, BandSlot, NewBand};
use super::coords::Coords;
use craft_gui::spectrum::Analyzer;
use super::{match_panel, panel, spectral_panel::SPECTRAL_COLOR, EditLayer, LayerState, UiState};
use craft_dsp::eqfit::{interpret_sketch, SketchPoint, SketchView};
use crate::engine::Route;
use crate::params::{
    EqParams, Placement, ShapeParam, SlopeParam, WeightPlacement, MAX_FREQ, MAX_GAIN, MIN_FREQ,
    NUM_BANDS,
};
use crate::shared::Shared;
use craft_dsp::filter::{design_band, BandDesign, Shape, Sos};
use craft_dsp::units;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::set_param;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Key, Mesh, Pos2, Rect, Response, Sense,
    Shape as EShape, Stroke, StrokeKind, Ui,
};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const NODE_RADIUS: f32 = 7.0;
/// The saturation drive ring around a node.
pub const SAT_COLOR: Color32 = Color32::from_rgb(0xff, 0x9a, 0x3c);
/// How far from a node's centre a click still grabs it (the nearest node wins).
const HIT_RADIUS: f32 = 16.0;
const SCALE_HEIGHT: f32 = 18.0;
/// How far from the curve a drag still creates a band there.
const CURVE_HIT: f32 = 12.0;
/// A pressed node starts moving once the mouse has moved this far, so plain clicks don't nudge it.
const DRAG_DEAD_ZONE: f32 = 2.0;
/// Holding Solo and moving the mouse this far starts moving the band, so a slightly shaky hold
/// only listens.
const SOLO_DRAG_DEAD_ZONE: f32 = 8.0;
/// How long the editor's own values are shown after the last change while the host catches up.
const LIVE_HOLD: Duration = Duration::from_millis(400);

/// Values the editor set for a band, shown until the host reports them back.
#[derive(Clone, Copy)]
pub struct Live {
    freq: f32,
    gain: f32,
    q: f32,
    at: Instant,
}

fn weight_route(placement: WeightPlacement, stereo: bool) -> Route {
    match (placement, stereo) {
        (WeightPlacement::Stereo, _) => Route::Both,
        (WeightPlacement::Mid, false) => Route::Both,
        (_, false) => Route::Off,
        (WeightPlacement::Left, true) => Route::Ch0,
        (WeightPlacement::Right, true) => Route::Ch1,
        (WeightPlacement::Mid, true) => Route::Mid,
        (WeightPlacement::Side, true) => Route::Side,
    }
}

/// A band's `(freq, gain, q)` as the display should show them for one layer.
fn values_in<B: BandSlot>(bands: &[B; NUM_BANDS], layer: &LayerState, i: usize) -> (f32, f32, f32) {
    match layer.live[i] {
        Some(l) => (l.freq, l.gain, l.q),
        None => {
            let b = &bands[i];
            (b.freq_p().value(), b.gain_p().value(), b.q_p().value())
        }
    }
}

fn values(params: &EqParams, st: &UiState, i: usize) -> (f32, f32, f32) {
    match st.edit_layer {
        EditLayer::Main => values_in(&params.bands, &st.main, i),
        EditLayer::Spectral => values_in(&params.spectral.bands, &st.weight, i),
    }
}

fn set_live(layer: &mut LayerState, i: usize, (freq, gain, q): (f32, f32, f32)) {
    layer.live[i] = Some(Live { freq, gain, q, at: Instant::now() });
}

/// Drops live values once the host has caught up or they have been held long enough.
fn expire_live_in<B: BandSlot>(bands: &[B; NUM_BANDS], layer: &mut LayerState, dragging: &[usize]) {
    for i in 0..NUM_BANDS {
        let Some(l) = layer.live[i] else { continue };
        if dragging.contains(&i) {
            continue;
        }
        let b = &bands[i];
        let caught_up = (b.freq_p().value() / l.freq - 1.0).abs() < 1e-4
            && (b.gain_p().value() - l.gain).abs() < 1e-3
            && (b.q_p().value() / l.q - 1.0).abs() < 1e-4;
        if caught_up || l.at.elapsed() > LIVE_HOLD {
            layer.live[i] = None;
        }
    }
}

fn expire_live(params: &EqParams, st: &mut UiState) {
    let mut main_dragging = Vec::new();
    let mut weight_dragging = Vec::new();
    if let Some(Drag { kind: DragKind::Bands(layer), starts, .. }) = &st.drag {
        let dst = match layer {
            EditLayer::Main => &mut main_dragging,
            EditLayer::Spectral => &mut weight_dragging,
        };
        dst.extend(starts.iter().map(|s| s.0));
    }
    expire_live_in(&params.bands, &mut st.main, &main_dragging);
    expire_live_in(&params.spectral.bands, &mut st.weight, &weight_dragging);
}

pub enum DragKind {
    /// The mouse went down on this node but hasn't moved past the dead zone yet.
    Pending(usize),
    Bands(EditLayer),
    Marquee { additive: bool, base: [bool; NUM_BANDS] },
    Scale { fmin: f64, fmax: f64, anchor: f64 },
    Sketch,
    SpectralRange { high: bool },
}

fn sketch_view(c: &Coords) -> SketchView {
    SketchView {
        fmin: c.fmin,
        fmax: c.fmax,
        range_db: c.db_range,
    }
}

/// Adds the pointer position to the stroke. Moving back to the left erases what was drawn there,
/// so earlier curves can be redrawn within the same gesture.
fn extend_sketch(points: &mut Vec<SketchPoint>, c: &Coords, p: Pos2) {
    let freq = c.freq(p.x.clamp(c.rect.left(), c.rect.right()));
    let db = c.db(p.y).clamp(-c.db_range, c.db_range);
    while points.last().is_some_and(|last| last.freq >= freq) {
        points.pop();
    }
    points.push(SketchPoint { freq, db });
}

fn draw_sketch(painter: &egui::Painter, c: &Coords, xs: &[f32], freqs: &[f64], st: &UiState, sr: f64) {
    let Some(points) = &st.sketch else { return };
    let stroke: Vec<Pos2> = points.iter().map(|p| c.pos(p.freq, p.db)).collect();
    painter.add(EShape::line(stroke, Stroke::new(2.0, with_alpha(Color32::WHITE, 0.6))));

    // Live preview of the bands the stroke turns into
    let designs = interpret_sketch(points, &sketch_view(c));
    let mut total = vec![0.0f32; freqs.len()];
    let mut db = Vec::new();
    for (k, d) in designs.iter().enumerate() {
        bands::response_db(d, sr, freqs, &mut db);
        let pts: Vec<Pos2> = xs.iter().zip(&db).map(|(&x, &v)| pos2(x, c.y(v))).collect();
        painter.add(EShape::dashed_line(
            &pts,
            Stroke::new(1.0, with_alpha(bands::color(k), 0.8)),
            4.0,
            3.0,
        ));
        for (t, v) in total.iter_mut().zip(&db) {
            *t += v;
        }
    }
    if !designs.is_empty() {
        let pts: Vec<Pos2> = xs.iter().zip(&total).map(|(&x, &v)| pos2(x, c.y(v))).collect();
        painter.add(EShape::line(pts, Stroke::new(2.0, with_alpha(theme::ACCENT, 0.9))));
    }
}

pub struct Drag {
    kind: DragKind,
    origin: Pos2,
    current: Pos2,
    /// (band, freq, gain, q) at the start of the drag.
    starts: Vec<(usize, f32, f32, f32)>,
    axis_lock: Option<bool>,
}

pub struct ValueEntry {
    layer: EditLayer,
    band: usize,
    freq: String,
    gain: String,
    q: String,
    pos: Pos2,
}

#[derive(Clone, Default)]
struct BandStaticCache {
    key: Option<(BandDesign, Option<BandDesign>, u64, u64, u64, u64)>,
    db: Vec<f32>,
    side_db: Vec<f32>,
}

#[derive(Clone, Default)]
struct BandDynCache {
    db: Vec<f32>,
    side_db: Vec<f32>,
}

/// Reusable GPU curve/mesh buffers and per-band response cache so steady frames allocate minimal memory.
#[derive(Default)]
pub struct DisplayCache {
    xs: Vec<f32>,
    freqs: Vec<f64>,
    grid_key: (u32, u32, u64, u64, u64),
    grid_gen: u64,
    band_static: [BandStaticCache; NUM_BANDS],
    band_dyn: [BandDynCache; NUM_BANDS],
    stereo_total: Vec<f32>,
    weight_static: [BandStaticCache; NUM_BANDS],
    weight_total: Vec<f32>,
    spectral_curve: Vec<f32>,
    spec_ys: Vec<f32>,
    preview_db: Vec<f32>,
    views: Vec<BandView>,
    weight_views: Vec<BandView>,
}

fn hq_hash_bands<B: BandSlot>(bands: &[B; NUM_BANDS], seed: u64, hq_hash: &mut u64) {
    for (i, b) in bands.iter().enumerate() {
        if !b.used_p().value() || !b.enabled_p().value() {
            continue;
        }
        let shape = b.shape_p().value().shape();
        let q = b.q_p().value();
        let slope = b.slope_p().value().db();
        if q > 2.5 || matches!(shape, Shape::Notch | Shape::BandPass) || slope >= 36.0 {
            let f_bits = (b.freq_p().value() * 100.0).round() as u64;
            let q_bits = (q * 10.0).round() as u64;
            let item = ((i as u64) ^ seed)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                ^ f_bits.rotate_left(17)
                ^ q_bits.rotate_left(37);
            *hq_hash ^= item;
        }
    }
}

fn push_hq_xs<B: BandSlot>(bands: &[B; NUM_BANDS], coords: &Coords, xs: &mut Vec<f32>) {
    let left = coords.rect.left();
    let right = coords.rect.right();
    for b in bands {
        if !b.used_p().value() || !b.enabled_p().value() {
            continue;
        }
        let shape = b.shape_p().value().shape();
        let q = b.q_p().value() as f64;
        let slope = b.slope_p().value().db();
        if q > 2.5 || matches!(shape, Shape::Notch | Shape::BandPass) || slope >= 36.0 {
            let f0 = b.freq_p().value() as f64;
            let half_oct = (0.5 / q.max(1.0)).clamp(0.03, 0.25);
            for k in -3..=3 {
                let f = f0 * 2f64.powf(k as f64 / 3.0 * half_oct);
                if f > coords.fmin && f < coords.fmax {
                    let x = coords.x(f);
                    if x > left + 0.2 && x < right - 0.2 {
                        xs.push(x);
                    }
                }
            }
        }
    }
}

impl DisplayCache {
    fn update_grid(&mut self, coords: &Coords, params: &EqParams) {
        let mut hq_hash = 0u64;
        hq_hash_bands(&params.bands, 0, &mut hq_hash);
        hq_hash_bands(&params.spectral.bands, 0x517cc1b7_2722_0a95, &mut hq_hash);
        let key = (
            coords.rect.left().to_bits(),
            coords.rect.width().to_bits(),
            coords.fmin.to_bits(),
            coords.fmax.to_bits(),
            hq_hash,
        );
        if self.grid_key == key && !self.xs.is_empty() {
            return;
        }
        self.grid_key = key;
        self.grid_gen = self.grid_gen.wrapping_add(1).max(1);

        let base_cols = (coords.rect.width().round() as usize).clamp(64, 1600);
        self.xs.clear();
        let left = coords.rect.left();
        let right = coords.rect.right();
        let width = coords.rect.width();
        for k in 0..base_cols {
            self.xs.push(left + width * k as f32 / (base_cols - 1) as f32);
        }

        // Extra samples clustered around narrow / steep bands so notches and peaks stay smooth.
        push_hq_xs(&params.bands, coords, &mut self.xs);
        push_hq_xs(&params.spectral.bands, coords, &mut self.xs);

        self.xs.sort_by(f32::total_cmp);
        self.xs.dedup_by(|b, a| (*b - *a).abs() < 0.15);
        if self.xs.last().is_some_and(|&x| (right - x).abs() > 0.2) {
            self.xs.push(right);
        }

        self.freqs.clear();
        self.freqs.extend(self.xs.iter().map(|&x| coords.freq(x)));
    }
}

/// Everything needed to draw and hit-test one band (curves live in `DisplayCache`).
struct BandView {
    index: usize,
    shape: Shape,
    route: Route,
    enabled: bool,
    node: Pos2,
    has_dyn: bool,
    dyn_range: f32,
    color: Color32,
    /// M/S Blend in stereo: whether a side curve exists and where its marker sits.
    has_side: bool,
    side_node: Option<Pos2>,
    /// Saturation: whether it's on, and how hard it is working (dB, see `Shared::sat_db`).
    saturating: bool,
    sat_db: f32,
}

/// Read-only view into one EQ layer's band list and response caches.
struct BandLayer<'a> {
    views: &'a [BandView],
    static_cache: &'a [BandStaticCache; NUM_BANDS],
    dyn_cache: Option<&'a [BandDynCache; NUM_BANDS]>,
}

impl BandView {
    fn static_db<'a>(&self, sc: &'a [BandStaticCache; NUM_BANDS]) -> &'a [f32] {
        &sc[self.index].db
    }

    fn dyn_db<'a>(&self, dc: Option<&'a [BandDynCache; NUM_BANDS]>) -> Option<&'a [f32]> {
        let dc = dc?;
        self.has_dyn.then_some(dc[self.index].db.as_slice())
    }

    fn effective_db<'a>(&self, layer: &BandLayer<'a>) -> &'a [f32] {
        match (self.has_dyn, layer.dyn_cache) {
            (true, Some(dc)) => &dc[self.index].db,
            _ => &layer.static_cache[self.index].db,
        }
    }

    fn side_effective_db<'a>(&self, layer: &BandLayer<'a>) -> Option<&'a [f32]> {
        if !self.has_side {
            return None;
        }
        Some(match (self.has_dyn, layer.dyn_cache) {
            (true, Some(dc)) => &dc[self.index].side_db,
            _ => &layer.static_cache[self.index].side_db,
        })
    }

    /// This band's contribution to the curve of `route` (Ch0, Ch1, Mid or Side).
    fn contribution<'a>(&self, route: Route, layer: &BandLayer<'a>) -> Option<&'a [f32]> {
        match (self.route, route) {
            (Route::Blend, Route::Mid) => Some(self.effective_db(layer)),
            (Route::Blend, Route::Side) => self.side_effective_db(layer),
            (r, want) if r == want => Some(self.effective_db(layer)),
            _ => None,
        }
    }
}

fn route_color(route: Route) -> Color32 {
    match route {
        Route::Ch0 => Color32::from_rgb(0xf0, 0xf0, 0xf0),
        Route::Ch1 => Color32::from_rgb(0xff, 0x5a, 0x5a),
        Route::Mid => Color32::from_rgb(0x5c, 0xd6, 0x7a),
        Route::Side => Color32::from_rgb(0x5a, 0x9c, 0xff),
        _ => theme::ACCENT,
    }
}

pub fn show(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    analyzers: &[Analyzer; 3],
    st: &mut UiState,
) {
    let full = ui.max_rect();
    if full.width() < 4.0 || full.height() < SCALE_HEIGHT + 4.0 {
        return;
    }
    let plot = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - SCALE_HEIGHT));
    let scale_rect = Rect::from_min_max(pos2(full.min.x, plot.max.y), full.max);

    let display = params.display.read().map(|d| *d).unwrap_or_default();
    let analyzer = params.analyzer.read().map(|a| *a).unwrap_or_default();
    let sr = shared.sample_rate();
    let stereo = shared.is_stereo();
    let mut coords = Coords {
        rect: plot,
        fmin: st.fmin,
        fmax: st.fmax,
        db_range: display.range_db,
        spec_range: analyzer.range_db,
    };

    let mut cache = std::mem::take(&mut st.display_cache);
    cache.update_grid(&coords, params);
    expire_live(params, st);
    build_views(params, shared, &coords, sr, stereo, st, &mut cache);
    build_weight_views(params, &coords, sr, stereo, st, &mut cache);

    if std::mem::take(&mut st.debug_open_match) {
        st.matching.set_open(shared, true);
    }
    // Floating panels first, so they own the mouse where they overlap the display
    panel::show(ui, setter, params, shared, st, &coords);
    match_panel::show(ui, setter, params, shared, st, &coords);
    {
        let views = std::mem::take(&mut cache.views);
        let weight_views = std::mem::take(&mut cache.weight_views);
        let active_views = match st.edit_layer {
            EditLayer::Main => &views,
            EditLayer::Spectral => &weight_views,
        };
        show_label(ui, setter, params, shared, st, active_views);
        let weight_banner = if st.edit_layer == EditLayer::Main {
            update_solo(ui, setter, params, shared, st);
            None
        } else {
            st.soloing = None;
            st.solo_press = None;
            shared.solo_band.store(-1, Ordering::Relaxed);
            Some(draw_weight_banner(ui, setter, params, st, plot))
        };
        show_value_entry(ui, setter, params, st);

        let response = ui.interact(plot, ui.scope_id().with("eq_display"), Sense::click_and_drag());
        let scale_response = ui.interact(scale_rect, ui.scope_id().with("freq_scale"), Sense::click_and_drag());

        let sketch_armed = st.edit_layer == EditLayer::Main
            && (st.sketch_mode || (display.auto_sketch && views.is_empty()));
        let active_views = match st.edit_layer {
            EditLayer::Main => &views,
            EditLayer::Spectral => &weight_views,
        };
        let mutated = handle_input(
            ui,
            setter,
            params,
            st,
            &coords,
            active_views,
            &cache,
            &response,
            stereo,
            sketch_armed,
        );
        let scaled = handle_scale(st, &coords, &scale_response);
        if scaled {
            coords.fmin = st.fmin;
            coords.fmax = st.fmax;
        }
        cache.views = views;
        cache.weight_views = weight_views;
        if mutated || scaled {
            cache.update_grid(&coords, params);
            build_views(params, shared, &coords, sr, stereo, st, &mut cache);
            build_weight_views(params, &coords, sr, stereo, st, &mut cache);
        }

        // Painting
        let painter = ui.painter_at(full);
        painter.rect_filled(full, 0.0, theme::DISPLAY_BG);
        draw_grid(&painter, &coords, scale_rect);
        draw_spectra(&painter, &coords, &mut cache, analyzers, &analyzer, sr);
        draw_spectral_curve(&painter, &coords, &mut cache, params, st);
        match st.edit_layer {
            EditLayer::Main => {
                let show_weight_ghost = params.spectral.weight_eq_enabled.value()
                    && cache.weight_views.iter().any(|v| v.enabled && v.route != Route::Off);
                if show_weight_ghost {
                    let wlayer = BandLayer {
                        views: &cache.weight_views,
                        static_cache: &cache.weight_static,
                        dyn_cache: None,
                    };
                    compute_stereo_total(&wlayer, cache.xs.len(), &mut cache.weight_total);
                    let pts: Vec<Pos2> = cache
                        .xs
                        .iter()
                        .zip(&cache.weight_total)
                        .map(|(&x, &d)| pos2(x, coords.y(d)))
                        .collect();
                    painter.extend(EShape::dashed_line(
                        &pts,
                        Stroke::new(1.3, with_alpha(SPECTRAL_COLOR, 0.55)),
                        5.0,
                        4.0,
                    ));
                }
                let mlayer = BandLayer {
                    views: &cache.views,
                    static_cache: &cache.band_static,
                    dyn_cache: Some(&cache.band_dyn),
                };
                draw_bands(&painter, &coords, &cache.xs, &mlayer, &st.main);
                let mut total = std::mem::take(&mut cache.stereo_total);
                draw_results(&painter, &coords, &mlayer, &cache.xs, theme::ACCENT, &mut total);
                cache.stereo_total = total;
                match_panel::draw_overlay(&painter, &coords, st, analyzer.tilt);
                if st.sketch.is_none() && !st.sketch_mode {
                    draw_preview(ui, &painter, &coords, &mut cache, params, st, &response, sr);
                }
                draw_sketch(&painter, &coords, &cache.xs, &cache.freqs, st, sr);
                draw_nodes(
                    &painter,
                    &coords,
                    Some((params, &st.smooth_dyn_gain)),
                    &cache.views,
                    &st.main,
                    st.soloing,
                );
                if sketch_armed && st.sketch.is_none() {
                    let hint = if st.sketch_mode {
                        "EQ SKETCH: draw a curve from left to right"
                    } else {
                        "Click to add a band, or drag from left to right to sketch a curve"
                    };
                    let y = plot.top() + if st.show_spectral { 30.0 } else { 14.0 };
                    painter.text(
                        pos2(plot.center().x, y),
                        Align2::CENTER_CENTER,
                        hint,
                        FontId::proportional(12.0),
                        with_alpha(theme::TEXT, 0.55),
                    );
                }
            }
            EditLayer::Spectral => {
                let mlayer = BandLayer {
                    views: &cache.views,
                    static_cache: &cache.band_static,
                    dyn_cache: Some(&cache.band_dyn),
                };
                if cache.views.iter().any(|v| v.enabled && v.route != Route::Off) {
                    compute_stereo_total(&mlayer, cache.xs.len(), &mut cache.stereo_total);
                    let pts: Vec<Pos2> = cache
                        .xs
                        .iter()
                        .zip(&cache.stereo_total)
                        .map(|(&x, &d)| pos2(x, coords.y(d)))
                        .collect();
                    painter.add(EShape::line(pts, Stroke::new(1.3, with_alpha(theme::ACCENT, 0.35))));
                }
                let wlayer = BandLayer {
                    views: &cache.weight_views,
                    static_cache: &cache.weight_static,
                    dyn_cache: None,
                };
                draw_bands(&painter, &coords, &cache.xs, &wlayer, &st.weight);
                let mut total = std::mem::take(&mut cache.weight_total);
                draw_results(&painter, &coords, &wlayer, &cache.xs, SPECTRAL_COLOR, &mut total);
                cache.weight_total = total;
                if st.sketch.is_none() && !st.sketch_mode {
                    draw_preview(ui, &painter, &coords, &mut cache, params, st, &response, sr);
                }
                draw_nodes(&painter, &coords, None, &cache.weight_views, &st.weight, None);
                if cache.weight_views.is_empty() {
                    let (x, y) = weight_banner
                        .map_or((plot.center().x, plot.top() + 14.0), |r| (r.center().x, r.bottom() + 10.0));
                    painter.text(
                        pos2(x, y),
                        Align2::CENTER_TOP,
                        "Double-click or click the 0 dB line to weight sensitivity (+ boost = more ducking)",
                        FontId::proportional(11.5),
                        with_alpha(SPECTRAL_COLOR, 0.65),
                    );
                }
            }
        }

        if let Some(Drag {
            kind: DragKind::Marquee { .. },
            origin,
            current,
            ..
        }) = &st.drag
        {
            let r = Rect::from_two_pos(*origin, *current);
            painter.rect_filled(r, 0.0, with_alpha(theme::ACTIVE, 0.12));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACTIVE), StrokeKind::Inside);
        }

        // Frequency readout under the mouse
        if let Some(p) = response.hover_pos().or(scale_response.hover_pos()) {
            if !st.over_overlay(p) {
                let f = coords.freq(p.x);
                let text = if display.show_piano {
                    units::format_note(f)
                } else {
                    units::format_freq(f)
                };
                painter.text(
                    pos2(p.x, scale_rect.center().y),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(11.0),
                    theme::TEXT,
                );
            }
        }
    }
    st.display_cache = cache;
}

fn eval_mix_curve(design: &BandDesign, mix: f64, sr: f64, freqs: &[f64], out: &mut Vec<f32>) {
    let mut sos = Sos::identity();
    design_band(design, sr, &mut sos);
    out.clear();
    let tau = std::f64::consts::TAU;
    for &f in freqs {
        let h = sos.response_at(tau * f / sr);
        let m = (h * mix + (1.0 - mix)).norm();
        out.push((20.0 * m.max(1e-9).log10()) as f32);
    }
}

fn build_views(
    params: &EqParams,
    shared: &Shared,
    coords: &Coords,
    sr: f64,
    stereo: bool,
    st: &UiState,
    cache: &mut DisplayCache,
) {
    let gain_scale = params.gain_scale.value() / 100.0;
    let freqs = &cache.freqs;
    let grid_gen = cache.grid_gen;
    let sr_bits = sr.to_bits();
    cache.views.clear();

    for i in 0..NUM_BANDS {
        if !params.bands[i].used.value() {
            continue;
        }
        let b = &params.bands[i];
        let shape = b.shape();
        let vals = values_in(&params.bands, &st.main, i);
        let dynamic = b.is_dynamic() && b.dyn_enabled.value();
        let live = st.smooth_dyn_gain[i];
        let moving = dynamic && live.abs() > 0.01;
        let is_ms_blend = b.placement.value() == Placement::MsBlend;

        let (has_side, side_node);
        if is_ms_blend {
            let base_static = BandDesign {
                shape,
                freq: vals.0 as f64,
                gain_db: vals.1 as f64 * gain_scale as f64,
                q: vals.2 as f64,
                slope_db: b.slope.value().db(),
            };
            let ms_blend = b.ms_blend.value() as f64;
            let ms_freq = b.ms_freq.value() as f64;
            let side_gain = b.ms_gain.value() as f64 * gain_scale as f64;
            let [mid_s, side_s] =
                crate::params::ms_blend_designs(&base_static, ms_blend, ms_freq, side_gain, b.gain_q.value());
            let key = (
                mid_s.0,
                Some(side_s.0),
                mid_s.1.to_bits(),
                side_s.1.to_bits(),
                sr_bits,
                grid_gen,
            );
            let sc = &mut cache.band_static[i];
            if sc.key != Some(key) {
                eval_mix_curve(&mid_s.0, mid_s.1, sr, freqs, &mut sc.db);
                eval_mix_curve(&side_s.0, side_s.1, sr, freqs, &mut sc.side_db);
                sc.key = Some(key);
            }

            if moving {
                let base_dyn = BandDesign {
                    gain_db: (vals.1 + live) as f64 * gain_scale as f64,
                    ..base_static
                };
                let [mid_d, side_d] =
                    crate::params::ms_blend_designs(&base_dyn, ms_blend, ms_freq, side_gain, b.gain_q.value());
                let dc = &mut cache.band_dyn[i];
                eval_mix_curve(&mid_d.0, mid_d.1, sr, freqs, &mut dc.db);
                eval_mix_curve(&side_d.0, side_d.1, sr, freqs, &mut dc.side_db);
            }

            let (_, sw) = crate::params::ms_weights(ms_blend);
            if bands::is_blend(params, i, stereo) {
                let side_f = (vals.0 as f64 * 2f64.powf(ms_freq))
                    .clamp(crate::params::MIN_FREQ as f64, crate::params::MAX_FREQ as f64);
                let side_g = if shape.has_gain() {
                    (vals.1 + b.ms_gain.value()) * gain_scale * sw as f32
                } else {
                    0.0
                };
                side_node = (sw > 0.001)
                    .then(|| coords.pos(side_f, side_g.clamp(-coords.db_range, coords.db_range)));
                has_side = true;
            } else {
                side_node = None;
                has_side = false;
            }
        } else {
            let static_d = bands::display_design(params, i, vals, 0.0);
            let key = (static_d, None, 0, 0, sr_bits, grid_gen);
            let sc = &mut cache.band_static[i];
            if sc.key != Some(key) {
                bands::response_db(&static_d, sr, freqs, &mut sc.db);
                sc.side_db.clear();
                sc.key = Some(key);
            }
            if moving {
                let dyn_d = bands::display_design(params, i, vals, live);
                bands::response_db(&dyn_d, sr, freqs, &mut cache.band_dyn[i].db);
            }
            has_side = false;
            side_node = None;
        }

        let node_db = if shape.has_gain() { vals.1 * gain_scale } else { 0.0 };
        cache.views.push(BandView {
            index: i,
            shape,
            route: Route::resolve(b.placement.value(), stereo),
            enabled: b.enabled.value(),
            node: coords.pos(vals.0 as f64, node_db.clamp(-coords.db_range, coords.db_range)),
            has_dyn: moving,
            dyn_range: if dynamic { b.dyn_range.value() } else { 0.0 },
            color: bands::color(i),
            has_side,
            side_node,
            saturating: b.sat_amount.value() > 0.0,
            sat_db: shared.sat_db[i].load(Ordering::Relaxed),
        });
    }
}

fn build_weight_views(
    params: &EqParams,
    coords: &Coords,
    sr: f64,
    stereo: bool,
    st: &UiState,
    cache: &mut DisplayCache,
) {
    let freqs = &cache.freqs;
    let grid_gen = cache.grid_gen;
    let sr_bits = sr.to_bits();
    cache.weight_views.clear();

    for i in 0..NUM_BANDS {
        let b = &params.spectral.bands[i];
        if !b.used.value() {
            continue;
        }
        let shape = b.shape();
        let vals = values_in(&params.spectral.bands, &st.weight, i);
        let static_d = bands::weight_display_design(params, i, vals);
        let key = (static_d, None, 0, 0, sr_bits, grid_gen);
        let sc = &mut cache.weight_static[i];
        if sc.key != Some(key) {
            bands::response_db(&static_d, sr, freqs, &mut sc.db);
            sc.side_db.clear();
            sc.key = Some(key);
        }

        let node_db = if shape.has_gain() { vals.1 } else { 0.0 };
        cache.weight_views.push(BandView {
            index: i,
            shape,
            route: weight_route(b.placement.value(), stereo),
            enabled: b.enabled.value(),
            node: coords.pos(vals.0 as f64, node_db.clamp(-coords.db_range, coords.db_range)),
            has_dyn: false,
            dyn_range: 0.0,
            color: bands::weight_color(i),
            has_side: false,
            side_node: None,
            saturating: false,
            sat_db: 0.0,
        });
    }
}

fn node_at(views: &[BandView], p: Pos2) -> Option<usize> {
    views
        .iter()
        .map(|v| (v.index, v.node.distance(p)))
        .filter(|&(_, d)| d <= HIT_RADIUS)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Returns `Some(false)` for `low_cut` or `Some(true)` for `high_cut` when hovering its line.
fn spectral_range_hit(coords: &Coords, params: &EqParams, st: &UiState, p: Pos2) -> Option<bool> {
    if !st.show_spectral || !coords.rect.contains(p) {
        return None;
    }
    let sp = &params.spectral;
    let x_lo = coords.x(sp.low_cut.value() as f64).clamp(coords.rect.left(), coords.rect.right());
    let x_hi = coords.x(sp.high_cut.value() as f64).clamp(coords.rect.left(), coords.rect.right());
    let d_lo = (p.x - x_lo).abs();
    let d_hi = (p.x - x_hi).abs();
    let hit_px = 8.0;
    match (d_lo <= hit_px, d_hi <= hit_px) {
        (true, true) => Some(d_hi < d_lo),
        (true, false) => Some(false),
        (false, true) => Some(true),
        (false, false) => None,
    }
}

/// Sum of all enabled stereo bands at column `k`.
fn stereo_total(layer: &BandLayer<'_>, k: usize) -> f32 {
    layer
        .views
        .iter()
        .filter(|v| v.enabled && v.route == Route::Both)
        .map(|v| v.effective_db(layer)[k])
        .sum()
}

fn compute_stereo_total(layer: &BandLayer<'_>, n: usize, out: &mut Vec<f32>) {
    out.resize(n, 0.0);
    for k in 0..n {
        out[k] = stereo_total(layer, k);
    }
}

/// Whether `p` is within `CURVE_HIT` of the drawn curve. Measures the distance to the curve's
/// segments, not just vertically, so steep slopes are as easy to hit as flat parts.
fn near_curve(layer: &BandLayer<'_>, cache: &DisplayCache, coords: &Coords, p: Pos2) -> bool {
    let xs = &cache.xs;
    if xs.len() < 2 {
        return false;
    }
    let k = xs.iter().position(|&x| x >= p.x).unwrap_or(xs.len() - 1);
    let at = |j: usize| pos2(xs[j], coords.y(stereo_total(layer, j)));
    let (lo, hi) = (k.saturating_sub(8), (k + 8).min(xs.len() - 1));
    (lo..hi).any(|j| {
        let (a, b) = (at(j), at(j + 1));
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
        (a + ab * t).distance(p) <= CURVE_HIT
    })
}

fn begin_drag_in<B: BandSlot>(
    setter: &ParamSetter,
    bands: &[B; NUM_BANDS],
    starts: &[(usize, f32, f32, f32)],
) {
    for &(i, ..) in starts {
        let b = &bands[i];
        setter.begin_set_parameter(b.freq_p());
        setter.begin_set_parameter(b.gain_p());
        setter.begin_set_parameter(b.q_p());
    }
}

fn end_drag_in<B: BandSlot>(
    setter: &ParamSetter,
    bands: &[B; NUM_BANDS],
    starts: &[(usize, f32, f32, f32)],
) {
    for &(i, ..) in starts {
        let b = &bands[i];
        setter.end_set_parameter(b.freq_p());
        setter.end_set_parameter(b.gain_p());
        setter.end_set_parameter(b.q_p());
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_drag_in<B: BandSlot>(
    setter: &ParamSetter,
    params: &EqParams,
    bands: &[B; NUM_BANDS],
    starts: &[(usize, f32, f32, f32)],
    octaves: f64,
    db: f32,
    delta_y: f32,
    lock_q: bool,
    live_updates: &mut Vec<(usize, (f32, f32, f32))>,
) {
    let mut max_gain = 0.0f32;
    for &(i, f0, g0, q0) in starts {
        let b = &bands[i];
        let shape = b.shape_p().value().shape();
        let freq = ((f0 as f64 * 2f64.powf(octaves)) as f32).clamp(MIN_FREQ, MAX_FREQ);
        let (mut gain, mut q) = (g0, q0);
        setter.set_parameter(b.freq_p(), freq);
        if shape.has_gain() && !lock_q {
            gain = (g0 + db).clamp(-MAX_GAIN, MAX_GAIN);
            setter.set_parameter(b.gain_p(), gain);
            max_gain = max_gain.max(gain.abs());
        } else if shape.has_q(b.slope_p().value().db()) {
            q = (q0 * 2f32.powf(-delta_y / 80.0)).clamp(0.025, 40.0);
            setter.set_parameter(b.q_p(), q);
        }
        live_updates.push((i, (freq, gain, q)));
    }
    auto_expand_range(params, max_gain);
}

/// Starts dragging the selected bands. `fresh` supplies the start values of a band created this
/// frame, whose parameters can't be read back yet.
fn begin_band_drag(
    setter: &ParamSetter,
    params: &EqParams,
    st: &mut UiState,
    origin: Pos2,
    fresh: Option<(usize, f32, f32, f32)>,
) {
    let layer = st.edit_layer;
    let starts: Vec<_> = st
        .active()
        .selection()
        .into_iter()
        .map(|i| match fresh {
            Some(f) if f.0 == i => f,
            _ => {
                let (f, g, q) = values(params, st, i);
                (i, f, g, q)
            }
        })
        .collect();
    match layer {
        EditLayer::Main => begin_drag_in(setter, &params.bands, &starts),
        EditLayer::Spectral => begin_drag_in(setter, &params.spectral.bands, &starts),
    }
    st.drag = Some(Drag {
        kind: DragKind::Bands(layer),
        origin,
        current: origin,
        starts,
        axis_lock: None,
    });
}

/// Creates a band at a display position. Returns `(index, freq, gain, q)` of the new band.
fn create_at(
    setter: &ParamSetter,
    params: &EqParams,
    st: &mut UiState,
    coords: &Coords,
    p: Pos2,
    dynamic: bool,
    with_gain: bool,
) -> Option<(usize, f32, f32, f32)> {
    let rect = coords.rect;
    let shape = bands::shape_for_position(
        (p.x - rect.left()) / rect.width(),
        (p.y - rect.top()) / rect.height(),
    );
    let db = if with_gain && shape.shape().has_gain() {
        coords.db(p.y).clamp(-MAX_GAIN, MAX_GAIN)
    } else {
        0.0
    };
    let freq = (coords.freq(p.x) as f32).clamp(MIN_FREQ, MAX_FREQ);
    match st.edit_layer {
        EditLayer::Main => {
            let (gain, dyn_range) =
                match (dynamic && shape.shape().supports_dynamics(), db.abs() > 0.5) {
                    (true, true) => (0.0, db),
                    (true, false) => (0.0, -6.0),
                    (false, _) => (db, 0.0),
                };
            let i = bands::create(
                setter,
                params,
                &mut st.main.reserved,
                NewBand {
                    shape,
                    freq,
                    gain,
                    q: 1.0,
                    slope: SlopeParam::S12,
                    dyn_range,
                    placement: Placement::Stereo,
                },
            )?;
            st.select_only(i);
            Some((i, freq, gain, 1.0))
        }
        EditLayer::Spectral => {
            let i = bands::create_weight(
                setter,
                params,
                &mut st.weight.reserved,
                NewBand {
                    shape,
                    freq,
                    gain: db,
                    q: 1.0,
                    slope: SlopeParam::S12,
                    dyn_range: 0.0,
                    placement: Placement::Stereo,
                },
            )?;
            st.select_only(i);
            Some((i, freq, db, 1.0))
        }
    }
}

fn select_or_add(layer: &mut LayerState, i: usize, mods: egui::Modifiers) {
    if !layer.selected[i] {
        if !(mods.shift || mods.command) {
            layer.selected = [false; NUM_BANDS];
        }
        layer.selected[i] = true;
    }
    layer.primary = Some(i);
}

fn sync_used<B: BandSlot>(bands: &[B; NUM_BANDS], layer: &mut LayerState) {
    for i in 0..NUM_BANDS {
        let used = bands[i].used_p().value();
        if used {
            layer.reserved[i] = false;
        } else if layer.prev_used[i] {
            layer.selected[i] = false;
        }
        layer.prev_used[i] = used;
    }
    if layer.primary.is_some_and(|i| !layer.selected[i]) {
        layer.primary = (0..NUM_BANDS).find(|&i| layer.selected[i]);
    }
}

fn select_range_in<B: BandSlot>(bands: &[B; NUM_BANDS], layer: &mut LayerState, to: usize) {
    let order = bands::used_by_freq_in(bands);
    let from = layer.primary.unwrap_or(to);
    let a = order.iter().position(|&i| i == from).unwrap_or(0);
    let b = order.iter().position(|&i| i == to).unwrap_or(0);
    let (a, b) = (a.min(b), a.max(b));
    for &i in &order[a..=b] {
        layer.selected[i] = true;
    }
    layer.primary = Some(to);
}

#[allow(clippy::too_many_arguments)]
fn handle_input(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    st: &mut UiState,
    coords: &Coords,
    views: &[BandView],
    cache: &DisplayCache,
    response: &Response,
    stereo: bool,
    sketch_armed: bool,
) -> bool {
    let mut mutated = false;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mods = ui.input(|i| i.modifiers);
    let over_overlay = pointer.is_some_and(|p| st.over_overlay(p));

    let idle = st.drag.as_ref().is_none_or(|d| matches!(d.kind, DragKind::Pending(_)));
    let hover = if idle && !over_overlay {
        pointer
            .filter(|p| coords.rect.contains(*p))
            .and_then(|p| node_at(views, p))
    } else {
        None
    };
    st.main.hover_band = None;
    st.weight.hover_band = None;
    st.active_mut().hover_band = hover;

    if matches!(st.drag.as_ref().map(|d| &d.kind), Some(DragKind::SpectralRange { .. }))
        || (idle
            && !over_overlay
            && hover.is_none()
            && pointer.is_some_and(|p| spectral_range_hit(coords, params, st, p).is_some()))
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }

    let (pressed, released, press_origin, latest) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            !i.pointer.primary_down(),
            i.pointer.press_origin(),
            i.pointer.latest_pos(),
        )
    });

    // Pressing a node grabs it at once, so it follows the mouse from the first pixel instead of
    // waiting for egui's drag threshold
    if pressed && st.drag.is_none() && response.contains_pointer() {
        let origin = press_origin.filter(|p| coords.rect.contains(*p) && !st.over_overlay(*p));
        if let Some((origin, i)) = origin.and_then(|o| node_at(views, o).map(|i| (o, i))) {
            st.drag = Some(Drag {
                kind: DragKind::Pending(i),
                origin,
                current: origin,
                starts: Vec::new(),
                axis_lock: None,
            });
        }
    }
    if let Some(Drag { kind: DragKind::Pending(i), origin, .. }) = st.drag {
        if released {
            // Just a click; the click handlers below deal with it
            st.drag = None;
        } else if latest.is_some_and(|p| p.distance(origin) > DRAG_DEAD_ZONE) {
            select_or_add(st.active_mut(), i, mods);
            begin_band_drag(setter, params, st, origin, None);
        }
    }

    // Drag start (from the press position, which is what decides what is being dragged)
    let origin = press_origin.or(pointer).unwrap_or(coords.rect.center());
    if response.drag_started() && st.drag.is_none() && !st.over_overlay(origin) {
        let curve_layer = match st.edit_layer {
            EditLayer::Main => BandLayer {
                views,
                static_cache: &cache.band_static,
                dyn_cache: Some(&cache.band_dyn),
            },
            EditLayer::Spectral => BandLayer {
                views,
                static_cache: &cache.weight_static,
                dyn_cache: None,
            },
        };
        if let Some(i) = node_at(views, origin) {
            select_or_add(st.active_mut(), i, mods);
            begin_band_drag(setter, params, st, origin, None);
        } else if sketch_armed {
            let mut points = Vec::new();
            extend_sketch(&mut points, coords, origin);
            st.sketch = Some(points);
            st.active_mut().deselect_all();
            st.drag = Some(Drag {
                kind: DragKind::Sketch,
                origin,
                current: origin,
                starts: Vec::new(),
                axis_lock: None,
            });
        } else if let Some(high) = spectral_range_hit(coords, params, st, origin) {
            let sp = &params.spectral;
            if high {
                setter.begin_set_parameter(&sp.high_cut);
            } else {
                setter.begin_set_parameter(&sp.low_cut);
            }
            st.drag = Some(Drag {
                kind: DragKind::SpectralRange { high },
                origin,
                current: origin,
                starts: Vec::new(),
                axis_lock: None,
            });
        } else if near_curve(&curve_layer, cache, coords, origin) {
            if let Some(fresh) = create_at(
                setter,
                params,
                st,
                coords,
                origin,
                st.edit_layer == EditLayer::Main && mods.alt,
                false,
            ) {
                begin_band_drag(setter, params, st, origin, Some(fresh));
                mutated = true;
            }
        } else {
            let additive = mods.command || mods.shift;
            st.drag = Some(Drag {
                kind: DragKind::Marquee {
                    additive,
                    base: st.active().selected,
                },
                origin,
                current: origin,
                starts: Vec::new(),
                axis_lock: None,
            });
        }
    }

    // Dragging
    let mut live_updates = Vec::new();
    let mut drag_layer = st.edit_layer;
    if let (Some(drag), Some(p)) = (st.drag.as_mut(), latest) {
        drag.current = p;
        match &drag.kind {
            DragKind::Pending(_) => {}
            DragKind::Bands(layer) => {
                drag_layer = *layer;
                let fine = if mods.shift { 0.15 } else { 1.0 };
                let mut delta = (p - drag.origin) * fine;
                if mods.alt {
                    if drag.axis_lock.is_none() && delta.length() > 4.0 {
                        drag.axis_lock = Some(delta.x.abs() > delta.y.abs());
                    }
                    match drag.axis_lock {
                        Some(true) => delta.y = 0.0,
                        Some(false) => delta.x = 0.0,
                        None => delta = vec2(0.0, 0.0),
                    }
                } else {
                    drag.axis_lock = None;
                }
                let octaves = delta.x as f64 * coords.octaves_per_px();
                let db = coords.db(coords.rect.center().y + delta.y);
                match layer {
                    EditLayer::Main => apply_drag_in(
                        setter,
                        params,
                        &params.bands,
                        &drag.starts,
                        octaves,
                        db,
                        delta.y,
                        mods.command,
                        &mut live_updates,
                    ),
                    EditLayer::Spectral => apply_drag_in(
                        setter,
                        params,
                        &params.spectral.bands,
                        &drag.starts,
                        octaves,
                        db,
                        delta.y,
                        mods.command,
                        &mut live_updates,
                    ),
                }
                mutated = true;
            }
            DragKind::SpectralRange { high } => {
                let sp = &params.spectral;
                let f = coords.freq(p.x.clamp(coords.rect.left(), coords.rect.right())) as f32;
                if *high {
                    let lo = sp.low_cut.value().clamp(20.0, 20_000.0);
                    setter.set_parameter(&sp.high_cut, f.clamp(lo, 20_000.0));
                } else {
                    let hi = sp.high_cut.value().clamp(20.0, 20_000.0);
                    setter.set_parameter(&sp.low_cut, f.clamp(20.0, hi));
                }
            }
            DragKind::Marquee { additive, base } => {
                let r = Rect::from_two_pos(drag.origin, p);
                let mut sel = if *additive { *base } else { [false; NUM_BANDS] };
                for v in views {
                    if r.contains(v.node) {
                        sel[v.index] = true;
                    }
                }
                let active = st.active_mut();
                active.selected = sel;
                active.primary = active
                    .primary
                    .filter(|&i| sel[i])
                    .or_else(|| (0..NUM_BANDS).find(|&i| sel[i]));
            }
            DragKind::Sketch => {
                if let Some(points) = st.sketch.as_mut() {
                    extend_sketch(points, coords, p);
                }
            }
            DragKind::Scale { .. } => {}
        }
    }

    for (i, v) in live_updates {
        let dst = match drag_layer {
            EditLayer::Main => &mut st.main,
            EditLayer::Spectral => &mut st.weight,
        };
        set_live(dst, i, v);
    }

    // Band drags can start before egui counts them as drags, so end them on the release itself
    let band_or_range_drag = matches!(
        st.drag,
        Some(Drag {
            kind: DragKind::Bands(_) | DragKind::SpectralRange { .. },
            ..
        })
    );
    if (response.drag_stopped() || (released && band_or_range_drag))
        && !matches!(st.drag.as_ref().map(|d| &d.kind), Some(DragKind::Scale { .. }))
    {
        if let Some(drag) = st.drag.take() {
            match drag.kind {
                DragKind::Bands(layer) => {
                    match layer {
                        EditLayer::Main => end_drag_in(setter, &params.bands, &drag.starts),
                        EditLayer::Spectral => end_drag_in(setter, &params.spectral.bands, &drag.starts),
                    }
                    mutated = true;
                }
                DragKind::SpectralRange { high } => {
                    let sp = &params.spectral;
                    if high {
                        setter.end_set_parameter(&sp.high_cut);
                    } else {
                        setter.end_set_parameter(&sp.low_cut);
                    }
                }
                DragKind::Sketch => {
                    if let Some(points) = st.sketch.take() {
                        let designs = interpret_sketch(&points, &sketch_view(coords));
                        let created = bands::create_many(setter, params, &mut st.main.reserved, &designs);
                        st.main.select_many(&created);
                        mutated = true;
                    }
                }
                _ => {}
            }
        }
    }

    // Clicks
    if response.clicked() && !over_overlay {
        if let Some(p) = response.interact_pointer_pos() {
            match node_at(views, p) {
                Some(i) => match st.edit_layer {
                    EditLayer::Main => {
                        if click_band_in(setter, &params.bands, &mut st.main, i, mods) {
                            mutated = true;
                        }
                    }
                    EditLayer::Spectral => {
                        if click_band_in(setter, &params.spectral.bands, &mut st.weight, i, mods) {
                            mutated = true;
                        }
                    }
                },
                None => {
                    if mods.command {
                        if create_at(
                            setter,
                            params,
                            st,
                            coords,
                            p,
                            st.edit_layer == EditLayer::Main && mods.alt,
                            true,
                        )
                        .is_some()
                        {
                            mutated = true;
                        }
                    } else {
                        st.active_mut().deselect_all();
                    }
                }
            }
        }
    }

    if response.double_clicked() && !over_overlay {
        if let Some(p) = response.interact_pointer_pos() {
            match node_at(views, p) {
                Some(i) => {
                    let (f, g, q) = values(params, st, i);
                    st.value_entry = Some(ValueEntry {
                        layer: st.edit_layer,
                        band: i,
                        freq: units::format_freq(f as f64),
                        gain: format!("{g:.2}"),
                        q: format!("{q:.3}"),
                        pos: p + vec2(14.0, -20.0),
                    });
                }
                None => {
                    if create_at(
                        setter,
                        params,
                        st,
                        coords,
                        p,
                        st.edit_layer == EditLayer::Main && mods.alt,
                        true,
                    )
                    .is_some()
                    {
                        mutated = true;
                    }
                }
            }
        }
    }

    // Right click: remember which band the menu is for
    if response.secondary_clicked() {
        st.context_band = response.interact_pointer_pos().and_then(|p| node_at(views, p));
        if let Some(i) = st.context_band {
            if !st.active().selected[i] {
                st.select_only(i);
            }
        }
    }
    response.context_menu(|ui| context_menu(ui, setter, params, st, stereo));

    // Mouse wheel
    let scroll = ui.input(|i| i.smooth_scroll_delta);
    let scroll = scroll.x + scroll.y;
    if scroll.abs() > 0.0 && response.hovered() && !over_overlay {
        let targets: Vec<usize> = match hover {
            Some(h) if st.active().selected[h] => st.active().selection(),
            Some(h) => vec![h],
            None => st.active().selection(),
        };
        let fine = if mods.shift { 0.2 } else { 1.0 };
        for i in targets {
            wheel_band(ui, setter, params, st, i, scroll * fine, mods);
            mutated = true;
        }
    }

    // Keyboard
    if !ui.ctx().egui_wants_keyboard_input() {
        let (delete, select_all, escape) = ui.input(|i| {
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.modifiers.command && i.key_pressed(Key::A),
                i.key_pressed(Key::Escape),
            )
        });
        if delete {
            let sel = st.active().selection();
            for i in sel {
                match st.edit_layer {
                    EditLayer::Main => bands::delete(setter, params, i),
                    EditLayer::Spectral => bands::delete_in(setter, &params.spectral.bands, i),
                }
                mutated = true;
            }
            st.active_mut().deselect_all();
        }
        if select_all {
            let active = st.active_mut();
            for v in views {
                active.selected[v.index] = true;
            }
            active.primary = active.primary.or(views.first().map(|v| v.index));
        }
        if escape {
            st.active_mut().deselect_all();
        }
    }

    // Track bands that appeared or disappeared since the last frame.
    sync_used(&params.bands, &mut st.main);
    sync_used(&params.spectral.bands, &mut st.weight);
    mutated
}

fn click_band_in<B: BandSlot>(
    setter: &ParamSetter,
    bands: &[B; NUM_BANDS],
    layer: &mut LayerState,
    i: usize,
    mods: egui::Modifiers,
) -> bool {
    let b = &bands[i];
    if mods.alt && mods.command {
        let next = (b.shape_p().value().to_index() + 1) % ShapeParam::ALL.len();
        set_param(setter, b.shape_p(), ShapeParam::ALL[next]);
        true
    } else if mods.alt && mods.shift {
        let next = (b.slope_p().value().to_index() + 1) % SlopeParam::ALL.len();
        set_param(setter, b.slope_p(), SlopeParam::ALL[next]);
        true
    } else if mods.alt {
        set_param(setter, b.enabled_p(), !b.enabled_p().value());
        true
    } else if mods.command {
        layer.selected[i] = !layer.selected[i];
        layer.primary = if layer.selected[i] {
            Some(i)
        } else {
            (0..NUM_BANDS).find(|&j| layer.selected[j])
        };
        false
    } else if mods.shift {
        select_range_in(bands, layer, i);
        false
    } else {
        layer.select_only(i);
        false
    }
}

fn auto_expand_range(params: &EqParams, gain: f32) {
    if let Ok(mut d) = params.display.write() {
        if gain > d.range_db {
            d.range_db = [3.0, 6.0, 12.0, 30.0]
                .into_iter()
                .find(|&r| r >= gain)
                .unwrap_or(30.0);
        }
    }
}

fn wheel_common<B: BandSlot>(
    ui: &Ui,
    setter: &ParamSetter,
    params: &EqParams,
    bands: &[B; NUM_BANDS],
    layer: &mut LayerState,
    layer_id: u8,
    i: usize,
    scroll: f32,
    mods: egui::Modifiers,
) {
    let b = &bands[i];
    let shape = b.shape_p().value().shape();
    let step_id = egui::Id::unique(("wheel_slope", layer_id, i));
    let (freq, gain, q) = values_in(bands, layer, i);

    if mods.command && shape.has_gain() {
        let gain = (gain + scroll * 0.02).clamp(-MAX_GAIN, MAX_GAIN);
        set_param(setter, b.gain_p(), gain);
        set_live(layer, i, (freq, gain, q));
        auto_expand_range(params, gain.abs());
    } else if matches!(shape, Shape::LowCut | Shape::HighCut) {
        let acc: f32 = ui.data(|d| d.get_temp(step_id).unwrap_or(0.0)) + scroll;
        let steps = (acc / 40.0).trunc() as i32;
        let rest = acc - steps as f32 * 40.0;
        ui.data_mut(|d| d.insert_temp(step_id, rest));
        if steps != 0 {
            let idx = (b.slope_p().value().to_index() as i32 + steps)
                .clamp(0, SlopeParam::ALL.len() as i32 - 1);
            set_param(setter, b.slope_p(), SlopeParam::ALL[idx as usize]);
        }
    } else if shape.has_q(b.slope_p().value().db()) {
        let q = (q * 2f32.powf(scroll * 0.004)).clamp(0.025, 40.0);
        set_param(setter, b.q_p(), q);
        set_live(layer, i, (freq, gain, q));
    }
}

fn wheel_band(
    ui: &Ui,
    setter: &ParamSetter,
    params: &EqParams,
    st: &mut UiState,
    i: usize,
    scroll: f32,
    mods: egui::Modifiers,
) {
    if st.edit_layer == EditLayer::Main {
        let b = &params.bands[i];
        let shape = b.shape();
        if mods.alt && mods.command && shape.supports_dynamics() {
            let d = scroll * 0.02;
            set_param(setter, &b.gain, (b.gain.value() - d).clamp(-MAX_GAIN, MAX_GAIN));
            set_param(setter, &b.dyn_range, (b.dyn_range.value() + d).clamp(-MAX_GAIN, MAX_GAIN));
            return;
        } else if mods.alt && shape.supports_dynamics() {
            set_param(
                setter,
                &b.dyn_range,
                (b.dyn_range.value() + scroll * 0.02).clamp(-MAX_GAIN, MAX_GAIN),
            );
            return;
        }
        wheel_common(ui, setter, params, &params.bands, &mut st.main, 0, i, scroll, mods);
    } else {
        wheel_common(ui, setter, params, &params.spectral.bands, &mut st.weight, 1, i, scroll, mods);
    }
}

/// Computes zoomed/panned `(fmin, fmax)` for a scale drag, working in `f64` with guaranteed `min <= max` bounds.
fn scale_range(fmin: f64, fmax: f64, anchor: f64, d: egui::Vec2, width: f32) -> (f64, f64) {
    let min_f = MIN_FREQ as f64;
    let max_f = MAX_FREQ as f64;
    let min_lo = min_f.log2();
    let max_hi = max_f.log2();
    let full_span = (max_hi - min_lo).max(1.0);

    let fmin = fmin.clamp(min_f, max_f);
    let fmax = fmax.clamp(fmin, max_f);
    let base_span = (fmax / fmin).log2();
    if !base_span.is_finite()
        || base_span <= 0.0
        || !anchor.is_finite()
        || anchor <= 0.0
        || !d.x.is_finite()
        || !d.y.is_finite()
    {
        return (min_f, max_f);
    }

    // Vertical drag zooms around the anchor, horizontal drag pans.
    let zoom = 2f64.powf((d.y as f64 / 80.0).clamp(-16.0, 16.0));
    let span = (base_span * zoom).clamp(1.0_f64.min(full_span), full_span);
    let anchor = anchor.clamp(fmin, fmax);
    let t = (anchor / fmin).log2() / base_span;
    let pan = -(d.x as f64) / (width as f64).max(1.0) * span;
    let max_lo = (max_hi - span).max(min_lo);
    let lo = (anchor.log2() - t * span + pan).clamp(min_lo, max_lo);
    let hi = (lo + span).clamp(lo, max_hi);
    let new_min = 2f64.powf(lo).clamp(min_f, max_f);
    let new_max = 2f64.powf(hi).clamp(new_min, max_f);
    (new_min, new_max)
}

fn handle_scale(st: &mut UiState, coords: &Coords, response: &Response) -> bool {
    let mut changed = false;
    if response.double_clicked() {
        st.fmin = MIN_FREQ as f64;
        st.fmax = MAX_FREQ as f64;
        return true;
    }
    if response.drag_started() {
        if let Some(p) = response.interact_pointer_pos() {
            st.drag = Some(Drag {
                kind: DragKind::Scale {
                    fmin: st.fmin,
                    fmax: st.fmax,
                    anchor: coords.freq(p.x),
                },
                origin: p,
                current: p,
                starts: Vec::new(),
                axis_lock: None,
            });
        }
    }
    if let (Some(drag), Some(p)) = (st.drag.as_mut(), response.interact_pointer_pos()) {
        if let DragKind::Scale { fmin, fmax, anchor } = drag.kind {
            drag.current = p;
            let (new_min, new_max) =
                scale_range(fmin, fmax, anchor, p - drag.origin, coords.rect.width());
            changed = (new_min - st.fmin).abs() > 1e-9 || (new_max - st.fmax).abs() > 1e-9;
            st.fmin = new_min;
            st.fmax = new_max;
        }
    }
    if (response.drag_stopped() || response.ctx.input(|i| !i.pointer.primary_down()))
        && matches!(st.drag.as_ref().map(|d| &d.kind), Some(DragKind::Scale { .. }))
    {
        st.drag = None;
    }
    changed
}

fn context_menu_common<B: BandSlot>(
    ui: &mut Ui,
    setter: &ParamSetter,
    bands: &[B; NUM_BANDS],
    targets: &[usize],
    i: usize,
    title: &str,
) {
    let b = &bands[i];
    ui.label(egui::RichText::new(title).strong());
    ui.separator();
    ui.menu_button("Shape", |ui| {
        for s in ShapeParam::ALL {
            if ui.selectable_label(b.shape_p().value() == s, s.name()).clicked() {
                for &t in targets {
                    set_param(setter, bands[t].shape_p(), s);
                }
                ui.close();
            }
        }
    });
    ui.menu_button("Slope", |ui| {
        let min_slope = b.shape_p().value().shape().min_slope();
        for s in SlopeParam::ALL {
            if s.db() < min_slope {
                continue;
            }
            if ui.selectable_label(b.slope_p().value() == s, s.name()).clicked() {
                for &t in targets {
                    set_param(setter, bands[t].slope_p(), s);
                }
                ui.close();
            }
        }
    });
}

fn context_menu(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    st: &mut UiState,
    stereo: bool,
) {
    let Some(i) = st.context_band else {
        match st.edit_layer {
            EditLayer::Main => {
                if ui.button("Select all bands").clicked() {
                    for j in 0..NUM_BANDS {
                        st.main.selected[j] = params.bands[j].used.value();
                    }
                    st.main.primary = (0..NUM_BANDS).find(|&j| st.main.selected[j]);
                    ui.close();
                }
                if ui.button("Delete all bands").clicked() {
                    bands::clear_all_in(setter, &params.bands);
                    st.main.deselect_all();
                    ui.close();
                }
                if ui.button("Reset zoom").clicked() {
                    st.fmin = MIN_FREQ as f64;
                    st.fmax = MAX_FREQ as f64;
                    ui.close();
                }
                ui.separator();
                if let Ok(mut d) = params.display.write() {
                    ui.checkbox(&mut d.auto_sketch, "Auto EQ Sketch (when there are no bands)");
                }
            }
            EditLayer::Spectral => {
                if ui.button("Select all weighting bands").clicked() {
                    for j in 0..NUM_BANDS {
                        st.weight.selected[j] = params.spectral.bands[j].used.value();
                    }
                    st.weight.primary = (0..NUM_BANDS).find(|&j| st.weight.selected[j]);
                    ui.close();
                }
                if ui.button("Copy Main EQ to Spectral Weighting").clicked() {
                    bands::copy_main_to_weight(setter, params);
                    st.weight.deselect_all();
                    ui.close();
                }
                if ui.button("Clear Spectral Weighting EQ").clicked() {
                    bands::clear_all_in(setter, &params.spectral.bands);
                    st.weight.deselect_all();
                    ui.close();
                }
                if ui.button("Reset zoom").clicked() {
                    st.fmin = MIN_FREQ as f64;
                    st.fmax = MAX_FREQ as f64;
                    ui.close();
                }
                ui.separator();
                if ui.button("Back to Main EQ").clicked() {
                    st.edit_layer = EditLayer::Main;
                    ui.close();
                }
            }
        }
        return;
    };

    if st.edit_layer == EditLayer::Spectral {
        let targets = st.weight.selection();
        let b = &params.spectral.bands[i];
        context_menu_common(
            ui,
            setter,
            &params.spectral.bands,
            &targets,
            i,
            &format!("Spectral Weight {}", i + 1),
        );
        if stereo {
            ui.menu_button("Channel Placement", |ui| {
                for p in WeightPlacement::ALL {
                    if ui.selectable_label(b.placement.value() == p, p.name()).clicked() {
                        for &t in &targets {
                            set_param(setter, &params.spectral.bands[t].placement, p);
                        }
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        let enabled = b.enabled.value();
        if ui.button(if enabled { "Disable" } else { "Enable" }).clicked() {
            for &t in &targets {
                set_param(setter, &params.spectral.bands[t].enabled, !enabled);
            }
            ui.close();
        }
        if stereo && ui.button("Split (L/R or M/S)").clicked() {
            for &t in &targets {
                bands::split_weight(setter, params, &mut st.weight.reserved, t);
            }
            ui.close();
        }
        if ui.button("Reset Placement").clicked() {
            for &t in &targets {
                set_param(
                    setter,
                    &params.spectral.bands[t].placement,
                    WeightPlacement::Stereo,
                );
            }
            ui.close();
        }
        ui.separator();
        if ui.button("Delete").clicked() {
            for &t in &targets {
                bands::delete_in(setter, &params.spectral.bands, t);
            }
            st.weight.deselect_all();
            ui.close();
        }
        return;
    }

    let targets = st.main.selection();
    let b = &params.bands[i];
    context_menu_common(ui, setter, &params.bands, &targets, i, &format!("Band {}", i + 1));
    if stereo {
        ui.menu_button("Stereo Placement", |ui| {
            for p in Placement::ALL {
                if ui.selectable_label(b.placement.value() == p, p.name()).clicked() {
                    for &t in &targets {
                        set_param(setter, &params.bands[t].placement, p);
                    }
                    ui.close();
                }
            }
        });
    }
    ui.separator();
    if b.shape().supports_dynamics() {
        if b.is_dynamic() {
            if ui.button("Clear Dynamics").clicked() {
                for &t in &targets {
                    set_param(setter, &params.bands[t].dyn_range, 0.0);
                }
                ui.close();
            }
        } else if ui.button("Make Dynamic").clicked() {
            for &t in &targets {
                set_param(setter, &params.bands[t].dyn_range, -6.0);
            }
            ui.close();
        }
    }
    let enabled = b.enabled.value();
    if ui
        .button(if enabled { "Disable" } else { "Enable" })
        .clicked()
    {
        for &t in &targets {
            set_param(setter, &params.bands[t].enabled, !enabled);
        }
        ui.close();
    }
    if stereo && ui.button("Split (L/R or M/S)").clicked() {
        for &t in &targets {
            bands::split(setter, params, &mut st.main.reserved, t);
        }
        ui.close();
    }
    if ui.button("Reset Placement").clicked() {
        for &t in &targets {
            set_param(setter, &params.bands[t].placement, Placement::Stereo);
        }
        ui.close();
    }
    ui.separator();
    if ui.button("Delete").clicked() {
        for &t in &targets {
            bands::delete(setter, params, t);
        }
        st.main.deselect_all();
        ui.close();
    }
}

fn fill_mesh(xs: &[f32], top: impl Fn(usize) -> f32, bottom: impl Fn(usize) -> f32, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for (k, &x) in xs.iter().enumerate() {
        mesh.colored_vertex(pos2(x, top(k)), color);
        mesh.colored_vertex(pos2(x, bottom(k)), color);
        if k > 0 {
            let i = (k * 2) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    mesh
}

fn draw_grid(painter: &egui::Painter, c: &Coords, scale_rect: Rect) {
    let r = c.rect;
    let font = FontId::proportional(10.0);
    let decades = [1.0, 10.0, 100.0, 1000.0, 10_000.0];
    for d in decades {
        for m in 1..10 {
            let f = d * m as f64;
            if f < c.fmin || f > c.fmax {
                continue;
            }
            let x = c.x(f);
            let strong = m == 1;
            painter.vline(x, r.y_range(), Stroke::new(1.0, if strong { theme::GRID_STRONG } else { theme::GRID }));
            if matches!(m, 1 | 2 | 5) && f >= 20.0 {
                let label = if f >= 1000.0 {
                    format!("{}k", f / 1000.0)
                } else {
                    format!("{f}")
                };
                painter.text(
                    pos2(x, scale_rect.center().y),
                    Align2::CENTER_CENTER,
                    label,
                    font.clone(),
                    theme::TEXT_DIM,
                );
            }
        }
    }

    let step = match c.db_range as i32 {
        3 => 1.0,
        6 => 2.0,
        12 => 3.0,
        _ => 6.0,
    };
    let mut db = -c.db_range;
    while db <= c.db_range + 0.01 {
        let y = c.y(db);
        let zero = db.abs() < 0.01;
        painter.hline(
            r.x_range(),
            y,
            Stroke::new(1.0, if zero { theme::GRID_STRONG } else { theme::GRID }),
        );
        painter.text(
            pos2(r.right() - 4.0, y - 1.0),
            Align2::RIGHT_BOTTOM,
            format!("{db:+.0}"),
            font.clone(),
            with_alpha(theme::ACCENT, 0.55),
        );
        db += step;
    }
    // Analyzer scale on the left
    let mut s = -10.0;
    while s > -c.spec_range {
        painter.text(
            pos2(r.left() + 4.0, c.spec_y(s)),
            Align2::LEFT_CENTER,
            format!("{s:.0}"),
            font.clone(),
            with_alpha(theme::TEXT_DIM, 0.6),
        );
        s -= if c.spec_range > 90.0 { 20.0 } else { 10.0 };
    }
}

fn draw_spectra(
    painter: &egui::Painter,
    c: &Coords,
    cache: &mut DisplayCache,
    analyzers: &[Analyzer; 3],
    settings: &crate::params::AnalyzerSettings,
    sr: f64,
) {
    let bottom = c.rect.bottom();
    let [pre, post, sc] = analyzers;
    let xs = &cache.xs;
    let freqs = &cache.freqs;

    let fill_spec = |ys: &mut Vec<f32>, a: &Analyzer| {
        ys.clear();
        for (k, &f) in freqs.iter().enumerate() {
            let hi = freqs.get(k + 1).copied().unwrap_or(f);
            ys.push(c.spec_y(a.level_at(f, hi, sr as f32)));
        }
    };

    if settings.pre && pre.active {
        fill_spec(&mut cache.spec_ys, pre);
        let ys = &cache.spec_ys;
        painter.add(fill_mesh(xs, |k| ys[k], |_| bottom, Color32::from_rgba_unmultiplied(70, 90, 130, 70)));
    }
    if settings.post && post.active {
        fill_spec(&mut cache.spec_ys, post);
        let ys = &cache.spec_ys;
        painter.add(fill_mesh(xs, |k| ys[k], |_| bottom, Color32::from_rgba_unmultiplied(150, 170, 210, 45)));
        let pts: Vec<Pos2> = xs.iter().zip(ys).map(|(&x, &y)| pos2(x, y)).collect();
        painter.add(EShape::line(pts, Stroke::new(1.0, Color32::from_rgba_unmultiplied(210, 220, 240, 150))));
    }
    if settings.sidechain && sc.active {
        fill_spec(&mut cache.spec_ys, sc);
        let ys = &cache.spec_ys;
        let pts: Vec<Pos2> = xs.iter().zip(ys).map(|(&x, &y)| pos2(x, y)).collect();
        painter.add(EShape::line(pts, Stroke::new(1.2, with_alpha(theme::WARN, 0.7))));
    }
}

/// Evaluates a monotone cubic Hermite spline (Fritsch-Carlson) over log-frequency ERB knots.
fn eval_monotone_spectral_spline(
    knots_f: &[f64; crate::spectral::SPECTRAL_BANDS],
    gr: &[f32; crate::spectral::SPECTRAL_BANDS],
    freqs: &[f64],
    out: &mut Vec<f32>,
) {
    const N: usize = crate::spectral::SPECTRAL_BANDS;
    let mut lx = [0.0f64; N];
    let mut h = [0.0f32; N - 1];
    let mut d = [0.0f32; N - 1];
    for i in 0..N {
        lx[i] = knots_f[i].ln();
    }
    for i in 0..(N - 1) {
        let step = (lx[i + 1] - lx[i]).max(1e-6) as f32;
        h[i] = step;
        d[i] = (gr[i + 1] - gr[i]) / step;
    }
    let mut m = [0.0f32; N];
    m[0] = d[0];
    m[N - 1] = d[N - 2];
    for i in 1..(N - 1) {
        if d[i - 1] * d[i] > 0.0 {
            m[i] = 2.0 * d[i - 1] * d[i] / (d[i - 1] + d[i]);
        }
    }

    out.clear();
    let mut j = 0usize;
    for &f in freqs {
        if f <= knots_f[0] {
            out.push(gr[0].min(0.0));
            continue;
        }
        if f >= knots_f[N - 1] {
            out.push(gr[N - 1].min(0.0));
            continue;
        }
        while j + 1 < N - 1 && knots_f[j + 1] < f {
            j += 1;
        }
        let hj = h[j];
        let t = ((f.ln() - lx[j]) as f32 / hj).clamp(0.0, 1.0);
        let t2 = t * t;
        let t3 = t2 * t;
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;
        let val = h00 * gr[j] + h10 * hj * m[j] + h01 * gr[j + 1] + h11 * hj * m[j + 1];
        out.push(val.min(0.0));
    }
}

fn draw_spectral_curve(
    painter: &egui::Painter,
    c: &Coords,
    cache: &mut DisplayCache,
    params: &EqParams,
    st: &UiState,
) {
    let sp = &params.spectral;
    if st.show_spectral {
        let dragging_lo = matches!(st.drag, Some(Drag { kind: DragKind::SpectralRange { high: false }, .. }));
        let dragging_hi = matches!(st.drag, Some(Drag { kind: DragKind::SpectralRange { high: true }, .. }));
        let draw_handle = |freq: f32, tag: &str, active: bool| {
            let x_min = (c.rect.left() + 1.0).min(c.rect.center().x);
            let x_max = (c.rect.right() - 1.0).max(c.rect.center().x);
            let x = c.x(freq as f64).clamp(x_min, x_max);
            let alpha = if active { 0.85 } else { 0.48 };
            let stroke = Stroke::new(if active { 1.6 } else { 1.0 }, with_alpha(SPECTRAL_COLOR, alpha));
            painter.extend(EShape::dashed_line(
                &[pos2(x, c.rect.top()), pos2(x, c.rect.bottom())],
                stroke,
                4.0,
                4.0,
            ));
            let label = if active {
                format!("{tag} {}", units::format_freq(freq as f64))
            } else {
                tag.to_string()
            };
            let pill_min = (c.rect.left() + 18.0).min(c.rect.center().x);
            let pill_max = (c.rect.right() - 18.0).max(c.rect.center().x);
            let pill_x = x.clamp(pill_min, pill_max);
            let pill = Rect::from_center_size(pos2(pill_x, c.rect.top() + 10.0), vec2(if active { 64.0 } else { 24.0 }, 14.0));
            painter.rect_filled(pill, CornerRadius::same(3), with_alpha(theme::PANEL, 0.88));
            painter.rect_stroke(pill, CornerRadius::same(3), Stroke::new(1.0, with_alpha(SPECTRAL_COLOR, alpha)), StrokeKind::Inside);
            painter.text(
                pill.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(9.0),
                with_alpha(SPECTRAL_COLOR, 0.95),
            );
        };
        draw_handle(sp.low_cut.value(), "LO", dragging_lo);
        draw_handle(sp.high_cut.value(), "HI", dragging_hi);
    }

    if !sp.enabled.value() {
        return;
    }

    let min_gr = st.smooth_spectral_gr.iter().fold(0.0f32, |m, &v| m.min(v));
    if min_gr >= -0.02 {
        return;
    }

    let band_f = crate::spectral::band_freqs();
    eval_monotone_spectral_spline(&band_f, &st.smooth_spectral_gr, &cache.freqs, &mut cache.spectral_curve);

    let zero = c.y(0.0);
    let curve_db = &cache.spectral_curve;
    let xs = &cache.xs;
    painter.add(gradient_mesh(
        xs,
        |k| c.y(curve_db[k]),
        c.rect,
        zero,
        (c.rect.height() * 0.18).max(40.0),
        with_alpha(SPECTRAL_COLOR, 0.55),
        with_alpha(SPECTRAL_COLOR, 0.10),
    ));
    let pts: Vec<Pos2> = xs
        .iter()
        .zip(curve_db)
        .map(|(&x, &db)| pos2(x, c.y(db).clamp(c.rect.top(), c.rect.bottom())))
        .collect();
    painter.add(EShape::line(pts, Stroke::new(1.8, with_alpha(SPECTRAL_COLOR, 0.92))));
}

/// Like `fill_mesh` between a curve and the 0 dB line, but the color fades from `edge` at the
/// curve to `base` within `fade` pixels and stays at `base` from there to the line. Each band
/// reads as a glow off its own curve, overlapping bands blend, and deep cuts don't flood the
/// display.
fn gradient_mesh(xs: &[f32], curve: impl Fn(usize) -> f32, rect: Rect, zero: f32, fade: f32, edge: Color32, base: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for (k, &x) in xs.iter().enumerate() {
        // Where the curve leaves the display (deep cuts), clamp it and drop the bright edge
        // so it doesn't draw a colored bar along the border.
        let raw = curve(k);
        let y = raw.clamp(rect.top(), rect.bottom());
        let top_color = if raw == y { edge } else { base };
        let mid = y + (zero - y).clamp(-fade, fade);
        mesh.colored_vertex(pos2(x, y), top_color);
        mesh.colored_vertex(pos2(x, mid), base);
        mesh.colored_vertex(pos2(x, zero), base);
        if k > 0 {
            let i = (k * 3) as u32;
            let j = i - 3;
            mesh.add_triangle(j, j + 1, i);
            mesh.add_triangle(j + 1, i, i + 1);
            mesh.add_triangle(j + 1, j + 2, i + 1);
            mesh.add_triangle(j + 2, i + 1, i + 2);
        }
    }
    mesh
}

fn draw_bands(
    painter: &egui::Painter,
    c: &Coords,
    xs: &[f32],
    layer: &BandLayer<'_>,
    layer_st: &LayerState,
) {
    let zero = c.y(0.0);
    let active: Vec<&BandView> = layer
        .views
        .iter()
        .filter(|v| v.enabled && v.route != Route::Off)
        .collect();
    let any_highlight = active
        .iter()
        .any(|v| layer_st.selected[v.index] || layer_st.hover_band == Some(v.index));
    // Fills first so every band's outline stays visible on top of the others' glow.
    for v in &active {
        let highlighted = layer_st.selected[v.index] || layer_st.hover_band == Some(v.index);
        let (edge, base) = match (highlighted, any_highlight) {
            (true, _) => (0.62, 0.14),
            (false, false) => (0.42, 0.06),
            (false, true) => (0.28, 0.04),
        };
        let db = v.static_db(layer.static_cache);
        painter.add(gradient_mesh(
            xs,
            |k| c.y(db[k]),
            c.rect,
            zero,
            (c.rect.height() * 0.18).max(40.0),
            with_alpha(v.color, edge),
            with_alpha(v.color, base),
        ));
        if let Some(dyn_db) = v.dyn_db(layer.dyn_cache) {
            painter.add(fill_mesh(xs, |k| c.y(dyn_db[k]), |k| c.y(db[k]), with_alpha(v.color, 0.45)));
        }
        // The side copy of an M/S Blend band: a fainter glow of the same color
        if let Some(side) = v.side_effective_db(layer) {
            painter.add(gradient_mesh(
                xs,
                |k| c.y(side[k]),
                c.rect,
                zero,
                (c.rect.height() * 0.18).max(40.0),
                with_alpha(v.color, edge * 0.6),
                with_alpha(v.color, base * 0.6),
            ));
        }
    }
    for v in &active {
        let highlighted = layer_st.selected[v.index] || layer_st.hover_band == Some(v.index);
        let pts: Vec<Pos2> = xs
            .iter()
            .zip(v.static_db(layer.static_cache))
            .map(|(&x, &d)| pos2(x, c.y(d)))
            .collect();
        let (width, alpha) = if highlighted { (1.8, 1.0) } else { (1.4, 0.8) };
        painter.add(EShape::line(pts, Stroke::new(width, with_alpha(v.color, alpha))));
        if let Some(side) = v.side_effective_db(layer) {
            let pts: Vec<Pos2> = xs.iter().zip(side).map(|(&x, &d)| pos2(x, c.y(d))).collect();
            painter.extend(EShape::dashed_line(&pts, Stroke::new(width, with_alpha(v.color, alpha)), 5.0, 4.0));
        }
    }
}

fn draw_results(
    painter: &egui::Painter,
    c: &Coords,
    layer: &BandLayer<'_>,
    xs: &[f32],
    accent: Color32,
    total_out: &mut Vec<f32>,
) {
    let n = xs.len();
    compute_stereo_total(layer, n, total_out);

    for route in [Route::Ch0, Route::Ch1, Route::Mid, Route::Side] {
        let members: Vec<&[f32]> = layer
            .views
            .iter()
            .filter(|v| v.enabled)
            .filter_map(|v| v.contribution(route, layer))
            .collect();
        if members.is_empty() {
            continue;
        }
        let pts: Vec<Pos2> = (0..n)
            .map(|k| {
                let db = total_out[k] + members.iter().map(|m| m[k]).sum::<f32>();
                pos2(xs[k], c.y(db))
            })
            .collect();
        painter.add(EShape::line(pts, Stroke::new(1.7, route_color(route))));
    }

    let pts: Vec<Pos2> = (0..n).map(|k| pos2(xs[k], c.y(total_out[k]))).collect();
    painter.add(EShape::line(pts, Stroke::new(2.2, accent)));
}

#[allow(clippy::too_many_arguments)]
fn draw_preview(
    ui: &Ui,
    painter: &egui::Painter,
    c: &Coords,
    cache: &mut DisplayCache,
    params: &EqParams,
    st: &UiState,
    response: &Response,
    sr: f64,
) {
    let Some(p) = response.hover_pos() else { return };
    if st.drag.is_some() || st.active().hover_band.is_some() || st.over_overlay(p) {
        return;
    }
    let has_free = match st.edit_layer {
        EditLayer::Main => bands::first_free_in(&params.bands, &st.main.reserved).is_some(),
        EditLayer::Spectral => bands::first_free_in(&params.spectral.bands, &st.weight.reserved).is_some(),
    };
    if !has_free || ui.input(|i| i.pointer.any_down()) {
        return;
    }
    let shape = bands::shape_for_position(
        (p.x - c.rect.left()) / c.rect.width(),
        (p.y - c.rect.top()) / c.rect.height(),
    );
    let design = craft_dsp::filter::BandDesign {
        shape: shape.shape(),
        freq: c.freq(p.x),
        gain_db: if shape.shape().has_gain() { c.db(p.y) as f64 } else { 0.0 },
        q: 1.0,
        slope_db: 12.0,
    };
    bands::response_db(&design, sr, &cache.freqs, &mut cache.preview_db);
    let pts: Vec<Pos2> = cache.xs.iter().zip(&cache.preview_db).map(|(&x, &d)| pos2(x, c.y(d))).collect();
    let preview_color = match st.edit_layer {
        EditLayer::Main => theme::TEXT,
        EditLayer::Spectral => SPECTRAL_COLOR,
    };
    let color = with_alpha(preview_color, 0.35);
    if st.active().selection().is_empty() {
        painter.add(EShape::line(pts, Stroke::new(1.0, color)));
    } else {
        painter.add(EShape::dashed_line(&pts, Stroke::new(1.0, color), 4.0, 4.0));
    }
}

fn draw_nodes(
    painter: &egui::Painter,
    c: &Coords,
    main_dyn: Option<(&EqParams, &[f32; NUM_BANDS])>,
    views: &[BandView],
    layer_st: &LayerState,
    soloing: Option<usize>,
) {
    let font = FontId::proportional(9.5);
    for v in views {
        let selected = layer_st.selected[v.index];
        let hovered = layer_st.hover_band == Some(v.index);
        let active = v.enabled && v.route != Route::Off;

        // Dynamic range indicator (Main EQ only)
        if let Some((params, smooth_dyn)) = main_dyn {
            if v.dyn_range != 0.0 {
                let gain = values_in(&params.bands, layer_st, v.index).1 * params.gain_scale.value() / 100.0;
                let top = c.y((gain + v.dyn_range).clamp(-c.db_range, c.db_range));
                painter.line_segment([v.node, pos2(v.node.x, top)], Stroke::new(3.0, with_alpha(theme::WARN, 0.7)));
                let live = smooth_dyn[v.index];
                let live_y = c.y((gain + live).clamp(-c.db_range, c.db_range));
                painter.line_segment([v.node, pos2(v.node.x, live_y)], Stroke::new(3.0, theme::ACCENT));
            }
        }

        let color = if active { v.color } else { theme::TEXT_DIM };
        let r = if hovered || selected { NODE_RADIUS + 1.5 } else { NODE_RADIUS };

        // M/S Blend: a small hollow "S" marker where the side copy sits (not draggable)
        if let (true, Some(s)) = (active, v.side_node) {
            if s.distance(v.node) > 3.0 {
                painter.line_segment([v.node, s], Stroke::new(1.0, with_alpha(v.color, 0.35)));
            }
            painter.circle_filled(s, NODE_RADIUS - 1.5, theme::DISPLAY_BG);
            painter.circle_stroke(s, NODE_RADIUS - 1.5, Stroke::new(1.3, v.color));
            painter.text(s, Align2::CENTER_CENTER, "S", FontId::proportional(8.5), v.color);
        }

        // Saturation drive ring: an arc that grows and brightens with how hard the band works
        if active && v.saturating {
            let t = ((v.sat_db + 60.0) / 50.0).clamp(0.0, 1.0);
            let ring = r + 4.0;
            painter.circle_stroke(v.node, ring, Stroke::new(1.0, with_alpha(SAT_COLOR, 0.25)));
            if t > 0.01 {
                let start = -std::f32::consts::FRAC_PI_2;
                let steps = 24;
                let pts: Vec<Pos2> = (0..=steps)
                    .map(|k| {
                        let a = start + std::f32::consts::TAU * t * k as f32 / steps as f32;
                        v.node + egui::vec2(a.cos(), a.sin()) * ring
                    })
                    .collect();
                painter.add(EShape::line(pts, Stroke::new(2.2, with_alpha(SAT_COLOR, 0.5 + 0.5 * t))));
            }
        }

        if active {
            painter.circle_filled(v.node, r, color);
        } else {
            painter.circle_filled(v.node, r, theme::DISPLAY_BG);
            painter.circle_stroke(v.node, r, Stroke::new(1.5, color));
        }
        if selected {
            painter.circle_stroke(v.node, r + 2.5, Stroke::new(1.5, theme::TEXT));
        }
        painter.text(
            v.node,
            Align2::CENTER_CENTER,
            format!("{}", v.index + 1),
            font.clone(),
            if active { Color32::BLACK } else { theme::TEXT_DIM },
        );
        if soloing == Some(v.index) {
            painter.circle_stroke(v.node, r + 6.0, Stroke::new(1.0, theme::ACTIVE));
        }
    }
}

fn draw_weight_banner(
    ui: &Ui,
    setter: &ParamSetter,
    params: &EqParams,
    st: &mut UiState,
    plot: Rect,
) -> Rect {
    let sp = &params.spectral;
    let weq_on = sp.weight_eq_enabled.value();
    let title = if weq_on {
        "SPECTRAL WEIGHTING EQ"
    } else {
        "SPECTRAL WEIGHTING EQ (OFF)"
    };
    let area = egui::Area::new(egui::Id::unique("spectral_weight_banner"))
        .anchor(Align2::CENTER_TOP, vec2(0.0, plot.top() + 8.0))
        .order(egui::Order::Middle)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.94))
                .stroke(Stroke::new(1.0, with_alpha(SPECTRAL_COLOR, if weq_on { 0.75 } else { 0.4 })))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(title)
                                .size(11.0)
                                .strong()
                                .color(if weq_on { SPECTRAL_COLOR } else { theme::WARN }),
                        );
                        if !weq_on
                            && ui
                                .add(egui::Button::new("Enable").small())
                                .on_hover_text("Turn Spectral Weighting EQ on")
                                .clicked()
                        {
                            set_param(setter, &sp.weight_eq_enabled, true);
                        }
                        if ui
                            .add(egui::Button::new("Done").small())
                            .on_hover_text("Return to editing Main EQ")
                            .clicked()
                        {
                            st.edit_layer = EditLayer::Main;
                            st.label = None;
                            st.value_entry = None;
                        }
                    });
                });
        });
    ui.ctx().move_to_top(area.response.layer_id);
    st.overlays.push(area.response.rect);
    area.response.rect
}

/// Keeps a Solo hold going until the mouse button comes up. Moving past `SOLO_DRAG_DEAD_ZONE`
/// while holding drags the band, measured from where the drag starts so it never jumps.
fn update_solo(ui: &Ui, setter: &ParamSetter, params: &EqParams, shared: &Shared, st: &mut UiState) {
    let Some(i) = st.soloing else { return };
    let (down, latest) = ui.input(|inp| (inp.pointer.primary_down(), inp.pointer.latest_pos()));
    if !down {
        st.soloing = None;
        st.solo_press = None;
        shared.solo_band.store(-1, Ordering::Relaxed);
        return;
    }
    if let (Some(press), Some(p)) = (st.solo_press, latest) {
        if st.drag.is_none() && p.distance(press) > SOLO_DRAG_DEAD_ZONE {
            st.solo_press = None;
            st.select_only(i);
            begin_band_drag(setter, params, st, p, None);
        }
    }
}

/// The hover label next to a band node: values plus solo (Main), bypass and delete buttons.
fn show_label(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    views: &[BandView],
) {
    match st.edit_layer {
        EditLayer::Main => show_label_in(ui, setter, params, shared, st, &params.bands, true, views),
        EditLayer::Spectral => {
            show_label_in(ui, setter, params, shared, st, &params.spectral.bands, false, views);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_label_in<B: BandSlot>(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    bands: &[B; NUM_BANDS],
    is_main: bool,
    views: &[BandView],
) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let keep = match (st.label, pointer) {
        (Some((i, rect)), Some(p)) => rect.expand(6.0).contains(p) || (is_main && st.soloing == Some(i)),
        _ => false,
    };
    let near = pointer
        .filter(|p| !st.over_overlay(*p))
        .and_then(|p| node_at(views, p));
    let band = (if is_main { st.soloing } else { None })
        .or(near)
        .or(st.active().hover_band)
        .or(if keep { st.label.map(|l| l.0) } else { None })
        .or(st.debug_label);
    let Some(i) = band else {
        st.label = None;
        return;
    };
    let Some(v) = views.iter().find(|v| v.index == i) else {
        st.label = None;
        return;
    };

    let b = &bands[i];
    let (freq, gain, q) = values_in(bands, st.active(), i);
    let display = params.display.read().map(|d| d.show_piano).unwrap_or(false);
    let freq_text = if display {
        format!("{} ({})", units::format_freq(freq as f64), units::format_note(freq as f64))
    } else {
        units::format_freq(freq as f64)
    };
    let mut parts = vec![freq_text];
    if v.shape.has_gain() {
        parts.push(format!("{gain:+.1} dB"));
    }
    if v.shape.has_q(b.slope_p().value().db()) {
        parts.push(format!("Q {q:.2}"));
    }
    if matches!(v.shape, Shape::LowCut | Shape::HighCut) {
        parts.push(b.slope_p().value().name().to_string());
    }
    if !is_main && shared.is_stereo() {
        parts.push(params.spectral.bands[i].placement.value().name().to_string());
    }

    let heading = if is_main {
        format!("{}  {}", i + 1, b.shape_p().value().name())
    } else {
        format!("W{}  {}", i + 1, b.shape_p().value().name())
    };
    let pos = v.node + vec2(14.0, -48.0);
    let area = egui::Area::new(egui::Id::unique("band_label"))
        .fixed_pos(pos)
        .order(egui::Order::Middle)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.94))
                .stroke(Stroke::new(1.0, with_alpha(v.color, 0.6)))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(heading).color(v.color).size(11.0));
                        if is_main {
                            let solo = ui.add(egui::Button::new("Solo").small().selected(st.soloing == Some(i)));
                            if solo.is_pointer_button_down_on() && st.soloing.is_none() {
                                st.soloing = Some(i);
                                st.solo_press = ui.input(|inp| inp.pointer.press_origin());
                                shared.solo_band.store(i as i32, Ordering::Relaxed);
                            }
                            if st.soloing.is_none() {
                                solo.on_hover_text(
                                    "Hold to listen to the frequencies this band affects; drag while holding to move the band",
                                );
                            }
                        }
                        let enabled = b.enabled_p().value();
                        if ui
                            .add(egui::Button::new(if enabled { "On" } else { "Off" }).small())
                            .on_hover_text("Enable/disable band")
                            .clicked()
                        {
                            set_param(setter, b.enabled_p(), !enabled);
                        }
                        if ui.add(egui::Button::new("×").small()).on_hover_text("Delete band").clicked() {
                            bands::delete_in(setter, bands, i);
                            st.active_mut().selected[i] = false;
                        }
                    });
                    ui.label(egui::RichText::new(parts.join("   ")).size(11.0).color(theme::TEXT));
                });
        });
    let rect = area.response.rect;
    st.label = Some((i, rect));
    st.overlays.push(rect);
}

fn apply_value_entry<B: BandSlot>(setter: &ParamSetter, b: &B, entry: &ValueEntry) {
    if let Some(f) = units::parse_freq(&entry.freq) {
        set_param(setter, b.freq_p(), (f as f32).clamp(MIN_FREQ, MAX_FREQ));
    }
    if let Some(g) = units::parse_db(&entry.gain) {
        set_param(setter, b.gain_p(), (g as f32).clamp(-MAX_GAIN, MAX_GAIN));
    }
    if let Ok(q) = entry.q.trim().parse::<f32>() {
        set_param(setter, b.q_p(), q.clamp(0.025, 40.0));
    }
}

fn show_value_entry(ui: &mut Ui, setter: &ParamSetter, params: &EqParams, st: &mut UiState) {
    let Some(entry) = st.value_entry.as_mut() else { return };
    let i = entry.band;
    let layer = entry.layer;
    let mut close = false;
    let area = egui::Area::new(egui::Id::unique("value_entry"))
        .fixed_pos(entry.pos)
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                egui::Grid::new("value_entry_grid").num_columns(2).show(ui, |ui| {
                    ui.label("Frequency");
                    let f = ui.add(egui::TextEdit::singleline(&mut entry.freq).desired_width(80.0));
                    ui.end_row();
                    ui.label("Gain");
                    let g = ui.add(egui::TextEdit::singleline(&mut entry.gain).desired_width(80.0));
                    ui.end_row();
                    ui.label("Q");
                    let q = ui.add(egui::TextEdit::singleline(&mut entry.q).desired_width(80.0));
                    ui.end_row();
                    if !(f.has_focus() || g.has_focus() || q.has_focus()) && ui.memory(|m| m.focused().is_none()) {
                        f.request_focus();
                    }
                });
                ui.label(egui::RichText::new("Enter to apply · Esc to cancel · notes like A4 work").size(10.0).color(theme::TEXT_DIM));
            });
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                match layer {
                    EditLayer::Main => apply_value_entry(setter, &params.bands[i], entry),
                    EditLayer::Spectral => apply_value_entry(setter, &params.spectral.bands[i], entry),
                }
                close = true;
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                close = true;
            }
        });
    ui.ctx().move_to_top(area.response.layer_id);
    st.overlays.push(area.response.rect);
    let clicked_outside = ui.input(|i| i.pointer.any_pressed())
        && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
    if close || clicked_outside {
        st.value_entry = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_range_never_panics_at_full_zoom_or_extremes() {
        let min_f = MIN_FREQ as f64;
        let max_f = MAX_FREQ as f64;
        for anchor in [min_f, 25.7, 1000.0, max_f] {
            for dy in [-800.0f32, -80.0, -1.0, 0.0, 1.0, 80.0, 800.0] {
                for dx in [-1200.0f32, -10.0, 0.0, 10.0, 1200.0] {
                    let (lo, hi) = scale_range(min_f, max_f, anchor, vec2(dx, dy), 950.0);
                    assert!(lo.is_finite() && hi.is_finite());
                    assert!(lo >= min_f - 1e-9 && hi <= max_f + 1e-9, "out of range: {lo}..{hi}");
                    assert!(hi > lo, "invalid span: {lo}..{hi}");
                }
            }
        }
    }

    #[test]
    fn scale_range_zooms_in_and_recovers_from_degenerate_inputs() {
        let (lo, hi) = scale_range(10.0, 30_000.0, 1000.0, vec2(0.0, -160.0), 950.0);
        assert!(lo > 10.0 && hi < 30_000.0 && lo < 1000.0 && hi > 1000.0);
        // Dragging back out past max span clamps cleanly back to full range.
        let (full_lo, full_hi) = scale_range(lo, hi, 1000.0, vec2(400.0, 1000.0), 950.0);
        assert!((full_lo - 10.0).abs() < 1e-6 && (full_hi - 30_000.0).abs() < 1e-3);
        // Zero width, NaN deltas, and zero span recover cleanly without panicking.
        assert_eq!(scale_range(1000.0, 1000.0, 1000.0, vec2(f32::NAN, 0.0), 0.0), (10.0, 30_000.0));
        let (w0_lo, w0_hi) = scale_range(10.0, 30_000.0, 25.7, vec2(5.0, 0.0), 0.0);
        assert!(w0_hi > w0_lo);
    }
}
