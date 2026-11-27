//! The interactive multiband display.

use super::{bands, panel, UiState};
use crate::params::{DynMode, Slope, TerraceParams, MAX_FREQ, MAX_LEVEL, MAX_RANGE, MIN_FREQ, NUM_BANDS};
use crate::shared::Shared;
use crate::split::{BandEdges, Edge, GainShape, Layout};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Key, Mesh, Pos2, Rect, Response, Sense, Shape as EShape, Stroke,
    StrokeKind, Ui,
};
use craft_dsp::units;
use craft_gui::spectrum::Analyzer;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;
use craft_dsp::filter::Sos;

const DOT_RADIUS: f32 = 7.0;
const DOT_HIT: f32 = 10.0;
const EDGE_HIT: f32 = 5.0;
const RANGE_HIT: f32 = 5.0;
const SNAP_PX: f32 = 8.0;
const SCALE_HEIGHT: f32 = 18.0;
const SPEC_RANGE: f32 = 100.0;
const BUTTON: egui::Vec2 = egui::Vec2::new(18.0, 15.0);
const SLOPE_BUTTON: egui::Vec2 = egui::Vec2::new(24.0, 15.0);

/// Mapping between screen positions and frequency/gain.
#[derive(Clone, Copy)]
pub struct Coords {
    pub rect: Rect,
    pub fmin: f64,
    pub fmax: f64,
    pub db_range: f32,
}

impl Coords {
    pub fn x(&self, freq: f64) -> f32 {
        let t = (freq / self.fmin).ln() / (self.fmax / self.fmin).ln();
        self.rect.left() + t as f32 * self.rect.width()
    }

    pub fn freq(&self, x: f32) -> f64 {
        let t = ((x - self.rect.left()) / self.rect.width()) as f64;
        self.fmin * (self.fmax / self.fmin).powf(t)
    }

    fn half_height(&self) -> f32 {
        self.rect.height() / 2.0 - 16.0
    }

    pub fn y(&self, db: f32) -> f32 {
        self.rect.center().y - db / self.db_range * self.half_height()
    }

    pub fn db_per_px(&self) -> f32 {
        self.db_range / self.half_height()
    }

    fn spec_y(&self, db: f32) -> f32 {
        let t = (-db / SPEC_RANGE).clamp(0.0, 1.0);
        self.rect.top() + t * self.rect.height()
    }

    fn octaves_per_px(&self) -> f64 {
        (self.fmax / self.fmin).log2() / self.rect.width() as f64
    }
}

pub enum DragKind {
    /// Moving the selected bands: (band, lo, hi, level) at the start, plus the other bands'
    /// (band, lo, hi) start positions, which get pushed aside to make room.
    Dot { starts: Vec<(usize, f32, f32, f32)>, others: Vec<(usize, f32, f32)>, axis: Option<bool> },
    /// Moving one crossover; a snapped neighbor's edge moves along.
    Edge { band: usize, upper: bool, partner: Option<usize>, min: f32, max: f32, snap_lo: f32, snap_hi: f32 },
    /// Adjusting the range of the selected bands: (band, level, range).
    Range { starts: Vec<(usize, f32, f32)> },
    Marquee { additive: bool, base: [bool; NUM_BANDS] },
    Scale { fmin: f64, fmax: f64, anchor: f64 },
}

pub struct Drag {
    kind: DragKind,
    origin: Pos2,
    current: Pos2,
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Slope { band: usize, upper: bool },
    Solo(usize),
    Mute(usize),
    Split { below: usize, above: usize },
    Unsnap { below: usize, above: usize },
    Dot(usize),
    Edge { band: usize, upper: bool },
    Range(usize),
    Band(usize),
    None,
}

/// Everything needed to draw and hit-test one band.
struct BandView {
    index: usize,
    lo: f32,
    hi: f32,
    x_lo: f32,
    x_hi: f32,
    dot: Pos2,
    level: f32,
    range: f32,
    lo_edge: Edge,
    hi_edge: Edge,
    active: bool,
    color: Color32,
    static_db: Vec<f32>,
    range_db: Vec<f32>,
}

impl BandView {
    fn contains_x(&self, x: f32) -> bool {
        x >= self.x_lo && x <= self.x_hi
    }

    fn range_y(&self, c: &Coords) -> f32 {
        c.y((self.level + self.range).clamp(-c.db_range, c.db_range))
    }

    fn solo_rect(&self, c: &Coords) -> Rect {
        let cx = self.dot.x;
        Rect::from_min_size(pos2(cx - BUTTON.x - 1.0, c.rect.top() + 4.0), BUTTON)
    }

    fn mute_rect(&self, c: &Coords) -> Rect {
        let cx = self.dot.x;
        Rect::from_min_size(pos2(cx + 1.0, c.rect.top() + 4.0), BUTTON)
    }

    fn slope_rect(&self, c: &Coords, upper: bool) -> Option<Rect> {
        // Near the top: the band panel covers the bottom of the display
        let y = c.rect.top() + 44.0;
        if upper {
            (self.hi_edge != Edge::Open).then(|| Rect::from_min_size(pos2(self.x_hi - SLOPE_BUTTON.x - 3.0, y), SLOPE_BUTTON))
        } else {
            (self.lo_edge == Edge::Own).then(|| Rect::from_min_size(pos2(self.x_lo + 3.0, y), SLOPE_BUTTON))
        }
    }
}

fn db(x: f64) -> f32 {
    (20.0 * x.max(1e-9).log10()) as f32
}

pub fn show(ui: &mut Ui, setter: &ParamSetter, params: &TerraceParams, shared: &Shared, analyzers: &[Analyzer; 3], st: &mut UiState) {
    let full = ui.max_rect();
    let plot = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - SCALE_HEIGHT));
    let scale_rect = Rect::from_min_max(pos2(full.min.x, plot.max.y), full.max);
    let display = params.display.read().map(|d| *d).unwrap_or_default();
    let analyzer = params.analyzer.read().map(|a| *a).unwrap_or_default();
    let sr = shared.sample_rate();
    let coords = Coords {
        rect: plot,
        fmin: st.fmin,
        fmax: st.fmax,
        db_range: display.range_db,
    };

    // Curves on a grid of columns
    let columns = ((plot.width() / 2.0) as usize).max(32);
    let xs: Vec<f32> = (0..columns)
        .map(|k| plot.left() + plot.width() * k as f32 / (columns - 1) as f32)
        .collect();
    let freqs: Vec<f64> = xs.iter().map(|&x| coords.freq(x)).collect();
    let (views, overall) = build_views(params, st, &coords, &freqs, sr);

    // Floating panels first, so they own the mouse where they overlap the display
    panel::show(ui, setter, params, shared, st, &coords);

    let response = ui.interact(plot, ui.scope_id().with("mb_display"), Sense::click_and_drag());
    let scale_response = ui.interact(scale_rect, ui.scope_id().with("freq_scale"), Sense::click_and_drag());
    handle_input(ui, setter, params, st, &coords, &views, &response);
    handle_scale(st, &coords, &scale_response);

    let painter = ui.painter_at(full);
    painter.rect_filled(full, 0.0, theme::DISPLAY_BG);
    draw_grid(&painter, &coords, scale_rect);
    draw_spectra(&painter, &coords, &xs, &freqs, analyzers, &analyzer, sr);
    draw_bands(&painter, &coords, &xs, &views, st);
    let pts: Vec<Pos2> = xs
        .iter()
        .zip(&overall)
        .map(|(&x, &v)| pos2(x, coords.y(v.clamp(-coords.db_range * 1.2, coords.db_range * 1.2))))
        .collect();
    painter.add(EShape::line(pts, Stroke::new(2.4, theme::ACCENT)));
    draw_controls(&painter, &coords, params, &views, st, response.hover_pos());

    if views.is_empty() {
        painter.text(
            pos2(plot.center().x, plot.top() + 18.0),
            Align2::CENTER_CENTER,
            "Click anywhere to create a band",
            FontId::proportional(12.0),
            with_alpha(theme::TEXT, 0.55),
        );
    }

    if let Some(Drag {
        kind: DragKind::Marquee { .. },
        origin,
        current,
    }) = &st.drag
    {
        let r = Rect::from_two_pos(*origin, *current);
        painter.rect_filled(r, 0.0, with_alpha(theme::ACTIVE, 0.12));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACTIVE), StrokeKind::Inside);
    }

    // Frequency readout under the mouse
    if let Some(p) = response.hover_pos().or(scale_response.hover_pos()) {
        if !st.over_overlay(p) {
            painter.text(
                pos2(p.x, scale_rect.center().y),
                Align2::CENTER_CENTER,
                units::format_freq(coords.freq(p.x)),
                FontId::proportional(11.0),
                theme::TEXT,
            );
        }
    }
}

/// Band views plus the overall live response in dB per column.
fn build_views(params: &TerraceParams, st: &UiState, c: &Coords, freqs: &[f64], sr: f64) -> (Vec<BandView>, Vec<f32>) {
    let mut edges = [None; NUM_BANDS];
    for (i, e) in edges.iter_mut().enumerate() {
        let b = &params.bands[i];
        if b.used.value() {
            let (lo, hi) = bands::edges(params, i);
            *e = Some(BandEdges {
                lo: lo as f64,
                hi: hi as f64,
                slope_lo: b.slope_lo.value().db(),
                slope_hi: b.slope_hi.value().db(),
            });
        }
    }
    let layout = Layout::build(&edges, sr);
    let mut sos = Sos::identity();
    let mut curve = |shape: &GainShape, gain_db: f32| -> Vec<f32> {
        shape.design(gain_db, &mut sos);
        freqs.iter().map(|&f| db(sos.magnitude(f.min(sr * 0.499), sr))).collect()
    };

    let mut views = Vec::new();
    let mut overall = vec![0.0f32; freqs.len()];
    for &i in &layout.order[..layout.count] {
        let b = &params.bands[i];
        let (lo, hi) = bands::edges(params, i);
        let level = b.level.value();
        let range = b.range.value();
        let shape = GainShape::new(edges[i].as_ref().expect("used band"), sr);
        let static_db = curve(&shape, level);
        let range_db = curve(&shape, level + range);
        if !b.bypass.value() {
            let live = if b.mute.value() { -80.0 } else { level + st.live_db[i] };
            for (o, v) in overall.iter_mut().zip(curve(&shape, live)) {
                *o += v;
            }
        }
        let center = crate::params::center_of(lo, hi);
        views.push(BandView {
            index: i,
            lo,
            hi,
            x_lo: c.x(lo as f64),
            x_hi: c.x(hi as f64),
            dot: pos2(c.x(center as f64), c.y(level.clamp(-c.db_range, c.db_range))),
            level,
            range,
            lo_edge: layout.bands[i].lo,
            hi_edge: layout.bands[i].hi,
            active: !b.bypass.value(),
            color: super::band_color(i),
            static_db,
            range_db,
        });
    }

    (views, overall)

}

fn hit_test(c: &Coords, views: &[BandView], st: &UiState, p: Pos2) -> Hit {
    if !c.rect.contains(p) {
        return Hit::None;
    }
    let shown = |v: &BandView| st.selected[v.index] || st.hover_band == Some(v.index);
    for v in views.iter().filter(|v| shown(v)) {
        for upper in [false, true] {
            if v.slope_rect(c, upper).is_some_and(|r| r.contains(p)) {
                return Hit::Slope { band: v.index, upper };
            }
        }
        if v.solo_rect(c).contains(p) {
            return Hit::Solo(v.index);
        }
        if v.mute_rect(c).contains(p) {
            return Hit::Mute(v.index);
        }
    }
    // Split/unsnap buttons on a hovered shared crossover
    if let Some((below, above, x)) = snapped_near(c, views, p) {
        let (split, unsnap) = snap_buttons(c, x);
        if split.contains(p) {
            return Hit::Split { below, above };
        }
        if unsnap.contains(p) {
            return Hit::Unsnap { below, above };
        }
    }
    if let Some(v) = views
        .iter()
        .filter(|v| v.dot.distance(p) <= DOT_HIT)
        .min_by(|a, b| a.dot.distance(p).total_cmp(&b.dot.distance(p)))
    {
        return Hit::Dot(v.index);
    }
    for v in views {
        if v.hi_edge != Edge::Open && (p.x - v.x_hi).abs() <= EDGE_HIT {
            return Hit::Edge { band: v.index, upper: true };
        }
        // Open edges can be grabbed too (at the display border) to pull a band off it
        if v.lo_edge != Edge::Snapped && (p.x - v.x_lo).abs() <= EDGE_HIT {
            return Hit::Edge { band: v.index, upper: false };
        }
    }
    for v in views {
        if v.contains_x(p.x) && (p.y - v.range_y(c)).abs() <= RANGE_HIT && v.range.abs() > 0.01 {
            return Hit::Range(v.index);
        }
    }
    views
        .iter()
        .find(|v| v.contains_x(p.x))
        .map_or(Hit::None, |v| Hit::Band(v.index))
}

/// A shared crossover within reach of `p` (wider near the top, where its buttons are):
/// (band below, band above, crossover x).
fn snapped_near(c: &Coords, views: &[BandView], p: Pos2) -> Option<(usize, usize, f32)> {
    let reach = if p.y < c.rect.top() + 44.0 { 50.0 } else { 14.0 };
    views.iter().find_map(|v| {
        if v.hi_edge != Edge::Snapped || (p.x - v.x_hi).abs() > reach {
            return None;
        }
        views
            .iter()
            .find(|w| w.lo_edge == Edge::Snapped && (w.x_lo - v.x_hi).abs() < 1.0)
            .map(|w| (v.index, w.index, v.x_hi))
    })
}

fn snap_buttons(c: &Coords, x: f32) -> (Rect, Rect) {
    let y = c.rect.top() + 24.0;
    (
        Rect::from_min_size(pos2(x - 44.0, y), vec2(42.0, 15.0)),
        Rect::from_min_size(pos2(x + 2.0, y), vec2(46.0, 15.0)),
    )
}

fn begin_dot_drag(setter: &ParamSetter, params: &TerraceParams, st: &mut UiState, origin: Pos2, fresh: Option<(usize, f32, f32)>) {
    let starts: Vec<_> = st
        .selection()
        .into_iter()
        .map(|i| match fresh {
            Some((j, lo, hi)) if j == i => (i, lo, hi, 0.0),
            _ => {
                let (lo, hi) = bands::edges(params, i);
                (i, lo, hi, params.bands[i].level.value())
            }
        })
        .collect();
    let others: Vec<_> = bands::used_sorted(params)
        .into_iter()
        .filter(|&i| !st.selected[i])
        .map(|i| {
            let (lo, hi) = bands::edges(params, i);
            (i, lo, hi)
        })
        .collect();
    for &(i, ..) in &starts {
        let b = &params.bands[i];
        setter.begin_set_parameter(&b.freq_lo);
        setter.begin_set_parameter(&b.freq_hi);
        setter.begin_set_parameter(&b.level);
    }
    for &(i, ..) in &others {
        setter.begin_set_parameter(&params.bands[i].freq_lo);
        setter.begin_set_parameter(&params.bands[i].freq_hi);
    }
    st.drag = Some(Drag {
        kind: DragKind::Dot { starts, others, axis: None },
        origin,
        current: origin,
    });
}

fn begin_edge_drag(setter: &ParamSetter, params: &TerraceParams, st: &mut UiState, views: &[BandView], band: usize, upper: bool, origin: Pos2) {
    let min_w = 2f32.powf(bands::MIN_WIDTH_OCT);
    let (lo, hi) = bands::edges(params, band);
    let (below, above) = bands::neighbors(params, band);
    let partner = if upper {
        views
            .iter()
            .find(|v| v.index == band && v.hi_edge == Edge::Snapped)
            .and(above)
    } else {
        None
    };
    let (min, max, snap_lo, snap_hi) = if upper {
        let max = match partner {
            Some(j) => bands::edges(params, j).1 / min_w,
            None => above.map_or(MAX_FREQ, |j| bands::edges(params, j).0),
        };
        (lo * min_w, max, f32::NAN, if partner.is_some() { f32::NAN } else { max })
    } else {
        let min = below.map_or(MIN_FREQ, |j| bands::edges(params, j).1);
        (min, hi / min_w, min, f32::NAN)
    };
    let b = &params.bands[band];
    setter.begin_set_parameter(if upper { &b.freq_hi } else { &b.freq_lo });
    if let Some(j) = partner {
        setter.begin_set_parameter(&params.bands[j].freq_lo);
    }
    st.drag = Some(Drag {
        kind: DragKind::Edge {
            band,
            upper,
            partner,
            min,
            max,
            snap_lo,
            snap_hi,
        },
        origin,
        current: origin,
    });
}

fn auto_expand_range(params: &TerraceParams, db: f32) {
    if let Ok(mut d) = params.display.write() {
        if db.abs() > d.range_db {
            d.range_db = [3.0, 6.0, 12.0, 30.0].into_iter().find(|&r| r >= db.abs()).unwrap_or(30.0);
        }
    }
}

fn handle_input(ui: &mut Ui, setter: &ParamSetter, params: &TerraceParams, st: &mut UiState, c: &Coords, views: &[BandView], response: &Response) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mods = ui.input(|i| i.modifiers);
    let over_overlay = pointer.is_some_and(|p| st.over_overlay(p));

    if st.drag.is_none() {
        st.hover_band = if over_overlay {
            None
        } else {
            pointer.filter(|p| c.rect.contains(*p)).and_then(|p| match hit_test(c, views, st, p) {
                Hit::Dot(i) | Hit::Range(i) | Hit::Band(i) | Hit::Solo(i) | Hit::Mute(i) => Some(i),
                Hit::Slope { band, .. } | Hit::Edge { band, .. } => Some(band),
                _ => None,
            })
        };
    }

    // Drag start
    if response.drag_started() && !over_overlay {
        let origin = ui.input(|i| i.pointer.press_origin()).or(pointer).unwrap_or(c.rect.center());
        let select = |st: &mut UiState, i: usize| {
            if !st.selected[i] {
                if !(mods.shift || mods.command) {
                    st.selected = [false; NUM_BANDS];
                }
                st.selected[i] = true;
            }
            st.primary = Some(i);
        };
        match hit_test(c, views, st, origin) {
            Hit::Dot(i) | Hit::Band(i) => {
                select(st, i);
                begin_dot_drag(setter, params, st, origin, None);
            }
            Hit::Edge { band, upper } => {
                select(st, band);
                begin_edge_drag(setter, params, st, views, band, upper, origin);
            }
            Hit::Range(i) => {
                select(st, i);
                let starts: Vec<_> = st
                    .selection()
                    .into_iter()
                    .map(|j| (j, params.bands[j].level.value(), params.bands[j].range.value()))
                    .collect();
                for &(j, ..) in &starts {
                    setter.begin_set_parameter(&params.bands[j].range);
                }
                st.drag = Some(Drag {
                    kind: DragKind::Range { starts },
                    origin,
                    current: origin,
                });
            }
            Hit::None => {
                st.drag = Some(Drag {
                    kind: DragKind::Marquee {
                        additive: mods.command || mods.shift,
                        base: st.selected,
                    },
                    origin,
                    current: origin,
                });
            }
            _ => {}
        }
    }

    // Dragging
    if let (Some(drag), Some(p)) = (st.drag.as_mut(), response.interact_pointer_pos()) {
        drag.current = p;
        let fine = if mods.shift { 0.15 } else { 1.0 };
        match &mut drag.kind {
            DragKind::Dot { starts, others, axis } => {
                let mut delta = (p - drag.origin) * fine;
                // Constrained to one direction unless Alt is held
                if !mods.alt {
                    if axis.is_none() && delta.length() > 4.0 {
                        *axis = Some(delta.x.abs() > delta.y.abs());
                    }
                    match axis {
                        Some(true) => delta.y = 0.0,
                        Some(false) => delta.x = 0.0,
                        None => delta = vec2(0.0, 0.0),
                    }
                }
                let ratio = 2f32.powf((delta.x as f64 * c.octaves_per_px()) as f32);
                let ratio = clamp_move(starts, others, ratio, c);
                let d_db = -delta.y * c.db_per_px();
                let mut max_db = 0.0f32;
                let mut placed = Vec::with_capacity(NUM_BANDS);
                for &(i, lo0, hi0, level0) in starts.iter() {
                    let b = &params.bands[i];
                    let (lo, hi) = moved(lo0, hi0, ratio);
                    setter.set_parameter(&b.freq_lo, lo);
                    setter.set_parameter(&b.freq_hi, hi);
                    let level = (level0 + d_db).clamp(-MAX_LEVEL, MAX_LEVEL);
                    setter.set_parameter(&b.level, level);
                    max_db = max_db.max(level.abs());
                    placed.push(bands::Placed { lo, hi, moving: true, key: (lo0 * hi0).sqrt() });
                }
                // Neighbors in the way are squashed, then pushed along
                placed.extend(others.iter().map(|&(_, lo, hi)| bands::Placed { lo, hi, moving: false, key: (lo * hi).sqrt() }));
                bands::make_room(&mut placed, ratio >= 1.0);
                for (&(i, lo0, hi0), p) in others.iter().zip(&placed[starts.len()..]) {
                    let b = &params.bands[i];
                    // Restore the start value exactly once a band is no longer pushed
                    setter.set_parameter(&b.freq_lo, if close(p.lo, lo0) { lo0 } else { p.lo });
                    setter.set_parameter(&b.freq_hi, if close(p.hi, hi0) { hi0 } else { p.hi });
                }
                auto_expand_range(params, max_db);
            }
            DragKind::Edge {
                band,
                upper,
                partner,
                min,
                max,
                snap_lo,
                snap_hi,
            } => {
                let x = drag.origin.x + (p.x - drag.origin.x) * fine;
                let mut f = (c.freq(x) as f32).clamp(*min, *max);
                // Snap to the neighbor's edge or the display edges
                for target in [*snap_lo, *snap_hi, MIN_FREQ, MAX_FREQ] {
                    if target.is_finite() && (c.x(target as f64) - x).abs() <= SNAP_PX && target >= *min && target <= *max {
                        f = target;
                    }
                }
                let b = &params.bands[*band];
                setter.set_parameter(if *upper { &b.freq_hi } else { &b.freq_lo }, f);
                if let Some(j) = partner {
                    setter.set_parameter(&params.bands[*j].freq_lo, f);
                }
            }
            DragKind::Range { starts } => {
                let d_db = -(p.y - drag.origin.y) * fine * c.db_per_px();
                let mut max_db = 0.0f32;
                for &(i, level, range0) in starts.iter() {
                    let range = (range0 + d_db).clamp(-MAX_RANGE, MAX_RANGE);
                    setter.set_parameter(&params.bands[i].range, range);
                    max_db = max_db.max((level + range).abs());
                }
                auto_expand_range(params, max_db);
            }
            DragKind::Marquee { additive, base } => {
                let r = Rect::from_two_pos(drag.origin, p);
                let mut sel = if *additive { *base } else { [false; NUM_BANDS] };
                for v in views {
                    if r.x_range().intersects(egui::Rangef::new(v.x_lo, v.x_hi)) && r.height() > 2.0 {
                        sel[v.index] = true;
                    }
                }
                st.selected = sel;
                st.primary = st.primary.filter(|&i| sel[i]).or_else(|| (0..NUM_BANDS).find(|&i| sel[i]));
            }
            DragKind::Scale { .. } => {}
        }
    }

    if response.drag_stopped() {
        if let Some(drag) = st.drag.take() {
            match drag.kind {
                DragKind::Dot { starts, others, .. } => {
                    for (i, ..) in starts {
                        let b = &params.bands[i];
                        setter.end_set_parameter(&b.freq_lo);
                        setter.end_set_parameter(&b.freq_hi);
                        setter.end_set_parameter(&b.level);
                    }
                    for (i, ..) in others {
                        setter.end_set_parameter(&params.bands[i].freq_lo);
                        setter.end_set_parameter(&params.bands[i].freq_hi);
                    }
                }
                DragKind::Edge { band, upper, partner, .. } => {
                    let b = &params.bands[band];
                    setter.end_set_parameter(if upper { &b.freq_hi } else { &b.freq_lo });
                    if let Some(j) = partner {
                        setter.end_set_parameter(&params.bands[j].freq_lo);
                    }
                }
                DragKind::Range { starts } => {
                    for (i, ..) in starts {
                        setter.end_set_parameter(&params.bands[i].range);
                    }
                }
                _ => {}
            }
        }
    }

    // Clicks
    if response.clicked() && !over_overlay {
        if let Some(p) = response.interact_pointer_pos() {
            match hit_test(c, views, st, p) {
                Hit::Slope { band, upper } => step_slope(setter, params, views, band, upper, 1),
                Hit::Solo(i) => {
                    let on = !params.bands[i].solo.value();
                    if mods.command {
                        for v in views {
                            set_param(setter, &params.bands[v.index].solo, v.index == i);
                        }
                    } else {
                        set_param(setter, &params.bands[i].solo, on);
                    }
                }
                Hit::Mute(i) => {
                    let on = !params.bands[i].mute.value();
                    if mods.command {
                        for v in views {
                            set_param(setter, &params.bands[v.index].mute, v.index == i);
                        }
                    } else {
                        set_param(setter, &params.bands[i].mute, on);
                    }
                }
                Hit::Split { below, above } => {
                    if let Some(i) = bands::split(setter, params, &mut st.reserved, below, above) {
                        st.select_only(i);
                    }
                }
                Hit::Unsnap { below, above } => bands::unsnap(setter, params, below, above),
                Hit::Dot(i) | Hit::Band(i) | Hit::Range(i) | Hit::Edge { band: i, .. } => {
                    if mods.command {
                        st.selected[i] = !st.selected[i];
                        st.primary = if st.selected[i] { Some(i) } else { (0..NUM_BANDS).find(|&j| st.selected[j]) };
                    } else if mods.shift {
                        select_range(params, st, i);
                    } else {
                        st.select_only(i);
                    }
                }
                Hit::None => {
                    if views.is_empty() {
                        if let Some((i, ..)) = bands::create_at(setter, params, &mut st.reserved, c.freq(p.x) as f32) {
                            st.select_only(i);
                        }
                    } else {
                        st.deselect_all();
                    }
                }
            }
        }
    }

    if response.secondary_clicked() {
        if let Some(Hit::Slope { band, upper }) = response.interact_pointer_pos().map(|p| hit_test(c, views, st, p)) {
            step_slope(setter, params, views, band, upper, -1);
        } else if let Some(i) = response.interact_pointer_pos().and_then(|p| bands::band_at(params, c.freq(p.x) as f32)) {
            if !st.selected[i] {
                st.select_only(i);
            }
        }
    }

    if response.double_clicked() && !over_overlay {
        if let Some(p) = response.interact_pointer_pos() {
            if hit_test(c, views, st, p) == Hit::None && !views.is_empty() {
                if let Some((i, ..)) = bands::create_at(setter, params, &mut st.reserved, c.freq(p.x) as f32) {
                    st.select_only(i);
                }
            }
        }
    }

    response.context_menu(|ui| context_menu(ui, setter, params, st));

    // Mouse wheel: band width, or slope steps over a slope button
    let scroll = ui.input(|i| i.smooth_scroll_delta);
    let scroll = scroll.x + scroll.y;
    if scroll.abs() > 0.0 && response.hovered() && !over_overlay {
        if let Some(p) = pointer {
            let step_id = egui::Id::unique("terrace_slope_wheel");
            match hit_test(c, views, st, p) {
                Hit::Slope { band, upper } => {
                    let acc: f32 = ui.data(|d| d.get_temp(step_id).unwrap_or(0.0)) + scroll;
                    let steps = (acc / 40.0).trunc() as i32;
                    ui.data_mut(|d| d.insert_temp(step_id, acc - steps as f32 * 40.0));
                    if steps != 0 {
                        step_slope(setter, params, views, band, upper, steps);
                    }
                }
                Hit::Dot(i) | Hit::Band(i) | Hit::Range(i) => {
                    let fine = if mods.shift { 0.2 } else { 1.0 };
                    let targets = if st.selected[i] { st.selection() } else { vec![i] };
                    for j in targets {
                        widen(setter, params, j, 2f32.powf(scroll * fine * 0.003));
                    }
                }
                _ => {}
            }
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
            for i in st.selection() {
                bands::delete(setter, params, i);
            }
            st.deselect_all();
        }
        if select_all {
            for v in views {
                st.selected[v.index] = true;
            }
            st.primary = st.primary.or(views.first().map(|v| v.index));
        }
        if escape {
            st.deselect_all();
        }
    }

    // Track bands that appeared or disappeared since the last frame
    for i in 0..NUM_BANDS {
        let used = params.bands[i].used.value();
        if used {
            st.reserved[i] = false;
        } else if st.prev_used[i] {
            st.selected[i] = false;
        }
        st.prev_used[i] = used;
    }
    if st.primary.is_some_and(|i| !st.selected[i]) {
        st.primary = (0..NUM_BANDS).find(|&i| st.selected[i]);
    }
}

fn is_open_lo(f: f32) -> bool {
    crate::split::is_open_lo(f as f64)
}

fn is_open_hi(f: f32) -> bool {
    crate::split::is_open_hi(f as f64)
}

/// Edges after moving a band by `ratio`; edges at the spectrum boundaries stay there.
fn moved(lo: f32, hi: f32, ratio: f32) -> (f32, f32) {
    let new_lo = if is_open_lo(lo) { lo } else { lo * ratio };
    let new_hi = if is_open_hi(hi) { hi } else { hi * ratio };
    (new_lo, new_hi)
}

fn close(a: f32, b: f32) -> bool {
    (a / b).log2().abs() < 1e-5
}

/// Limits a move ratio so the moved bands stay inside the spectrum with room left for the
/// bands they push (each squashed to the minimum width) and don't get too narrow against an
/// open edge. A single moved band snaps onto a neighbor's edge when it comes close, before it
/// starts pushing.
fn clamp_move(starts: &[(usize, f32, f32, f32)], others: &[(usize, f32, f32)], ratio: f32, c: &Coords) -> f32 {
    let min_w = 2f32.powf(bands::MIN_WIDTH_OCT);
    let (mut r_min, mut r_max) = (0.0f32, f32::INFINITY);
    let mut snaps = Vec::new();
    for &(_, lo, hi, _) in starts {
        let center = (lo * hi).sqrt();
        let above = others.iter().filter(|o| (o.1 * o.2).sqrt() > center);
        let below = others.iter().filter(|o| (o.1 * o.2).sqrt() < center);
        let (k_above, k_below) = (above.clone().count() as i32, below.clone().count() as i32);
        if !is_open_lo(lo) {
            r_min = r_min.max(MIN_FREQ * min_w.powi(k_below) / lo);
            if let Some(o) = below.max_by(|a, b| a.2.total_cmp(&b.2)) {
                snaps.push(o.2 / lo);
            }
        } else {
            r_min = r_min.max(lo * min_w / hi);
        }
        if !is_open_hi(hi) {
            r_max = r_max.min(MAX_FREQ / min_w.powi(k_above) / hi);
            if let Some(o) = above.min_by(|a, b| a.1.total_cmp(&b.1)) {
                snaps.push(o.1 / hi);
            }
        } else {
            r_max = r_max.min(hi / min_w / lo);
        }
    }
    let mut r = ratio.clamp(r_min, r_max.max(r_min));
    if starts.len() == 1 {
        let px_per_oct = 1.0 / c.octaves_per_px() as f32;
        for s in snaps {
            if (r.log2() - s.log2()).abs() * px_per_oct <= SNAP_PX {
                r = s;
            }
        }
    }
    r
}
fn widen(setter: &ParamSetter, params: &TerraceParams, i: usize, factor: f32) {
    let (lo, hi) = bands::edges(params, i);
    let (floor, ceil) = bands::limits(params, i);
    let center = (lo * hi).sqrt();
    let half = ((hi / lo).sqrt() * factor).max(2f32.powf(bands::MIN_WIDTH_OCT / 2.0));
    let b = &params.bands[i];
    if !is_open_lo(lo) {
        set_param(setter, &b.freq_lo, (center / half).clamp(floor, center));
    }
    if !is_open_hi(hi) {
        set_param(setter, &b.freq_hi, (center * half).clamp(center, ceil));
    }
}

fn step_slope(setter: &ParamSetter, params: &TerraceParams, views: &[BandView], band: usize, upper: bool, steps: i32) {
    let b = &params.bands[band];
    let param = if upper { &b.slope_hi } else { &b.slope_lo };
    let n = Slope::ALL.len() as i32;
    let next = Slope::ALL[(param.value().to_index() as i32 + steps).rem_euclid(n) as usize];
    set_param(setter, param, next);
    // A shared crossover has one slope
    if upper {
        if let Some(v) = views.iter().find(|v| v.index == band) {
            if v.hi_edge == Edge::Snapped {
                if let Some(w) = views.iter().find(|w| w.lo_edge == Edge::Snapped && (w.x_lo - v.x_hi).abs() < 1.0) {
                    set_param(setter, &params.bands[w.index].slope_lo, next);
                }
            }
        }
    }
}

fn select_range(params: &TerraceParams, st: &mut UiState, to: usize) {
    let order = bands::used_sorted(params);
    let from = st.primary.unwrap_or(to);
    let a = order.iter().position(|&i| i == from).unwrap_or(0);
    let b = order.iter().position(|&i| i == to).unwrap_or(0);
    for &i in &order[a.min(b)..=a.max(b)] {
        st.selected[i] = true;
    }
    st.primary = Some(to);
}

fn handle_scale(st: &mut UiState, coords: &Coords, response: &Response) {
    if response.double_clicked() {
        st.fmin = MIN_FREQ as f64;
        st.fmax = MAX_FREQ as f64;
        return;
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
            });
        }
    }
    if let (Some(drag), Some(p)) = (st.drag.as_mut(), response.interact_pointer_pos()) {
        if let DragKind::Scale { fmin, fmax, anchor } = drag.kind {
            let d = p - drag.origin;
            // Vertical drag zooms around the anchor, horizontal drag pans
            let zoom = 2f64.powf(d.y as f64 / 80.0);
            let span = ((fmax / fmin).log2() * zoom).clamp(1.0, (MAX_FREQ / MIN_FREQ).log2() as f64);
            let t = (anchor / fmin).log2() / (fmax / fmin).log2();
            let pan = -(d.x as f64) / coords.rect.width() as f64 * span;
            let lo = (anchor.log2() - t * span + pan).clamp((MIN_FREQ as f64).log2(), (MAX_FREQ as f64).log2() - span);
            st.fmin = 2f64.powf(lo);
            st.fmax = 2f64.powf(lo + span);
        }
    }
    if response.drag_stopped() && matches!(st.drag.as_ref().map(|d| &d.kind), Some(DragKind::Scale { .. })) {
        st.drag = None;
    }
}

fn context_menu(ui: &mut Ui, setter: &ParamSetter, params: &TerraceParams, st: &mut UiState) {
    let targets = st.selection();
    if let Some(&i) = targets.first() {
        let b = &params.bands[i];
        ui.label(egui::RichText::new(if targets.len() > 1 { "Selected bands".to_string() } else { format!("Band {}", i + 1) }).strong());
        ui.separator();
        for (label, mode) in [("Compress", DynMode::Compress), ("Expand", DynMode::Expand)] {
            if ui.selectable_label(b.mode.value() == mode, label).clicked() {
                targets.iter().for_each(|&t| set_param(setter, &params.bands[t].mode, mode));
                ui.close();
            }
        }
        ui.separator();
        for (label, value) in [("Bypass", b.bypass.value()), ("Solo", b.solo.value()), ("Mute", b.mute.value())] {
            if ui.selectable_label(value, label).clicked() {
                for &t in &targets {
                    let tb = &params.bands[t];
                    let p = match label {
                        "Bypass" => &tb.bypass,
                        "Solo" => &tb.solo,
                        _ => &tb.mute,
                    };
                    set_param(setter, p, !value);
                }
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Delete").clicked() {
            targets.iter().for_each(|&t| bands::delete(setter, params, t));
            st.deselect_all();
            ui.close();
        }
        return;
    }
    if ui.button("Select all bands").clicked() {
        for j in 0..NUM_BANDS {
            st.selected[j] = params.bands[j].used.value();
        }
        st.primary = (0..NUM_BANDS).find(|&j| st.selected[j]);
        ui.close();
    }
    if ui.button("Delete all bands").clicked() {
        for j in 0..NUM_BANDS {
            if params.bands[j].used.value() {
                bands::delete(setter, params, j);
            }
        }
        st.deselect_all();
        ui.close();
    }
    if ui.button("Reset zoom").clicked() {
        st.fmin = MIN_FREQ as f64;
        st.fmax = MAX_FREQ as f64;
        ui.close();
    }
}

fn fill_mesh(xs: &[f32], top: impl Fn(usize) -> f32, bottom: impl Fn(usize) -> f32, color: Color32, keep: impl Fn(usize) -> bool) -> Mesh {
    let mut mesh = Mesh::default();
    let mut prev: Option<usize> = None;
    for (k, &x) in xs.iter().enumerate() {
        if !keep(k) {
            prev = None;
            continue;
        }
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, top(k)), color);
        mesh.colored_vertex(pos2(x, bottom(k)), color);
        if prev.is_some() {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
        prev = Some(k);
    }
    mesh
}

fn draw_grid(painter: &egui::Painter, c: &Coords, scale_rect: Rect) {
    let r = c.rect;
    let font = FontId::proportional(10.0);
    for d in [1.0, 10.0, 100.0, 1000.0, 10_000.0] {
        for m in 1..10 {
            let f = d * m as f64;
            if f < c.fmin || f > c.fmax {
                continue;
            }
            let x = c.x(f);
            painter.vline(x, r.y_range(), Stroke::new(1.0, if m == 1 { theme::GRID_STRONG } else { theme::GRID }));
            if matches!(m, 1 | 2 | 5) && f >= 20.0 {
                let label = if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") };
                painter.text(pos2(x, scale_rect.center().y), Align2::CENTER_CENTER, label, font.clone(), theme::TEXT_DIM);
            }
        }
    }
    let step = match c.db_range as i32 {
        3 => 1.0,
        6 => 2.0,
        12 => 3.0,
        _ => 6.0,
    };
    let mut d = -c.db_range;
    while d <= c.db_range + 0.01 {
        let y = c.y(d);
        let zero = d.abs() < 0.01;
        painter.hline(r.x_range(), y, Stroke::new(1.0, if zero { theme::GRID_STRONG } else { theme::GRID }));
        painter.text(pos2(r.right() - 4.0, y - 1.0), Align2::RIGHT_BOTTOM, format!("{d:+.0}"), font.clone(), with_alpha(theme::ACCENT, 0.55));
        d += step;
    }
    // Analyzer scale on the left
    let mut s = -20.0;
    while s > -SPEC_RANGE {
        painter.text(pos2(r.left() + 4.0, c.spec_y(s)), Align2::LEFT_CENTER, format!("{s:.0}"), font.clone(), with_alpha(theme::TEXT_DIM, 0.6));
        s -= 20.0;
    }
}

fn draw_spectra(
    painter: &egui::Painter,
    c: &Coords,
    xs: &[f32],
    freqs: &[f64],
    analyzers: &[Analyzer; 3],
    settings: &crate::params::AnalyzerSettings,
    sr: f64,
) {
    let bottom = c.rect.bottom();
    let curve = |a: &Analyzer| -> Vec<f32> {
        freqs
            .iter()
            .enumerate()
            .map(|(k, &f)| c.spec_y(a.level_at(f, freqs.get(k + 1).copied().unwrap_or(f), sr as f32)))
            .collect()
    };
    let [pre, post, sc] = analyzers;
    if settings.pre && pre.active {
        let ys = curve(pre);
        painter.add(fill_mesh(xs, |k| ys[k], |_| bottom, Color32::from_rgba_unmultiplied(70, 90, 130, 70), |_| true));
    }
    if settings.post && post.active {
        let ys = curve(post);
        painter.add(fill_mesh(xs, |k| ys[k], |_| bottom, Color32::from_rgba_unmultiplied(150, 170, 210, 40), |_| true));
        let pts: Vec<Pos2> = xs.iter().zip(&ys).map(|(&x, &y)| pos2(x, y)).collect();
        painter.add(EShape::line(pts, Stroke::new(1.0, Color32::from_rgba_unmultiplied(210, 220, 240, 140))));
    }
    if settings.sidechain && sc.active {
        let ys = curve(sc);
        let pts: Vec<Pos2> = xs.iter().zip(&ys).map(|(&x, &y)| pos2(x, y)).collect();
        painter.add(EShape::line(pts, Stroke::new(1.2, with_alpha(theme::WARN, 0.7))));
    }
}

fn draw_bands(painter: &egui::Painter, c: &Coords, xs: &[f32], views: &[BandView], st: &UiState) {
    let clamp = |v: f32| c.y(v.clamp(-c.db_range * 1.1, c.db_range * 1.1));
    let mut order: Vec<&BandView> = views.iter().collect();
    // Selected bands on top
    order.sort_by_key(|v| st.selected[v.index]);
    for v in order {
        let highlighted = st.selected[v.index] || st.hover_band == Some(v.index);
        let color = if v.active { v.color } else { theme::TEXT_DIM };
        // The band's potential dynamic range
        let spread = |k: usize| (v.static_db[k] - v.range_db[k]).abs() > 0.05;
        let alpha = if highlighted { 0.32 } else { 0.16 };
        painter.add(fill_mesh(xs, |k| clamp(v.range_db[k]), |k| clamp(v.static_db[k]), with_alpha(color, alpha), spread));
        // Static curve
        let pts: Vec<Pos2> = xs.iter().zip(&v.static_db).map(|(&x, &d)| pos2(x, clamp(d))).collect();
        painter.add(EShape::line(pts, Stroke::new(if highlighted { 1.4 } else { 0.8 }, with_alpha(color, 0.8))));
        // Band area tint
        if highlighted {
            let area = Rect::from_x_y_ranges(egui::Rangef::new(v.x_lo, v.x_hi), c.rect.y_range());
            painter.rect_filled(area, 0.0, with_alpha(color, 0.05));
        }
    }
}

fn draw_controls(painter: &egui::Painter, c: &Coords, params: &TerraceParams, views: &[BandView], st: &UiState, hover: Option<Pos2>) {
    let small = FontId::proportional(9.5);
    let hover_hit = hover.filter(|p| !st.over_overlay(*p)).map(|p| hit_test(c, views, st, p));
    for v in views {
        let selected = st.selected[v.index];
        let hovered = st.hover_band == Some(v.index);
        let color = if v.active { v.color } else { theme::TEXT_DIM };
        let b = &params.bands[v.index];

        // Crossover lines
        for (x, kind, upper) in [(v.x_lo, v.lo_edge, false), (v.x_hi, v.hi_edge, true)] {
            if kind == Edge::Open {
                continue;
            }
            let hot = hover_hit == Some(Hit::Edge { band: v.index, upper });
            let alpha = if hot { 0.95 } else if selected || hovered { 0.6 } else { 0.3 };
            painter.vline(x, c.rect.y_range(), Stroke::new(if hot { 2.0 } else { 1.0 }, with_alpha(color, alpha)));
        }

        // Range line
        if v.range.abs() > 0.01 && (selected || hovered) {
            let y = v.range_y(c);
            let hot = hover_hit == Some(Hit::Range(v.index));
            painter.add(EShape::dashed_line(
                &[pos2(v.x_lo, y), pos2(v.x_hi, y)],
                Stroke::new(if hot { 2.0 } else { 1.2 }, with_alpha(color, 0.9)),
                5.0,
                3.0,
            ));
        }

        // Live gain bar from the dot
        let live = st.live_db[v.index];
        if live.abs() > 0.05 {
            let y = c.y((v.level + live).clamp(-c.db_range, c.db_range));
            painter.line_segment([v.dot, pos2(v.dot.x, y)], Stroke::new(3.0, theme::ACCENT));
        }

        // Peak dot
        let r = if selected || hovered { DOT_RADIUS + 1.5 } else { DOT_RADIUS };
        if v.active {
            painter.circle_filled(v.dot, r, color);
        } else {
            painter.circle_filled(v.dot, r, theme::DISPLAY_BG);
            painter.circle_stroke(v.dot, r, Stroke::new(1.5, color));
        }
        if selected {
            painter.circle_stroke(v.dot, r + 2.5, Stroke::new(1.5, theme::TEXT));
        }
        painter.text(v.dot, Align2::CENTER_CENTER, format!("{}", v.index + 1), small.clone(), if v.active { Color32::BLACK } else { theme::TEXT_DIM });

        // Solo/mute buttons (always shown while active)
        let solo = b.solo.value();
        let mute = b.mute.value();
        if selected || hovered || solo || mute {
            for (rect, on, label, on_color) in [
                (v.solo_rect(c), solo, "S", theme::ACCENT),
                (v.mute_rect(c), mute, "M", theme::WARN),
            ] {
                painter.rect_filled(rect, CornerRadius::same(3), if on { with_alpha(on_color, 0.8) } else { with_alpha(theme::PANEL_HI, 0.9) });
                painter.text(rect.center(), Align2::CENTER_CENTER, label, small.clone(), if on { Color32::BLACK } else { theme::TEXT });
            }
        }

        // Slope buttons
        if selected || hovered {
            for upper in [false, true] {
                if let Some(rect) = v.slope_rect(c, upper) {
                    let slope = if upper { b.slope_hi.value() } else { b.slope_lo.value() };
                    let hot = hover_hit == Some(Hit::Slope { band: v.index, upper });
                    painter.rect_filled(rect, CornerRadius::same(3), if hot { theme::PANEL_HI } else { with_alpha(theme::PANEL, 0.9) });
                    painter.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, with_alpha(color, 0.7)), StrokeKind::Inside);
                    painter.text(rect.center(), Align2::CENTER_CENTER, slope.short(), small.clone(), theme::TEXT);
                }
            }
        }
    }

    // Split / unsnap buttons on a hovered shared crossover
    if let Some(p) = hover.filter(|p| c.rect.contains(*p) && !st.over_overlay(*p)) {
        if st.drag.is_none() {
            if let Some((_, _, x)) = snapped_near(c, views, p) {
                let (split, unsnap) = snap_buttons(c, x);
                for (rect, label) in [(split, "Split"), (unsnap, "Unsnap")] {
                    let hot = rect.contains(p);
                    painter.rect_filled(rect, CornerRadius::same(3), if hot { theme::PANEL_HI } else { with_alpha(theme::PANEL, 0.95) });
                    painter.text(rect.center(), Align2::CENTER_CENTER, label, small.clone(), theme::TEXT);
                }
            }
        }
    }

    // Value readout while hovering a band
    if let Some(i) = st.hover_band.or(st.drag.as_ref().and(st.primary)) {
        if let Some(v) = views.iter().find(|v| v.index == i) {
            let text = format!(
                "{} - {}   {:+.1} dB   range {:+.1} dB",
                if is_open_lo(v.lo) { "0 Hz".to_string() } else { units::format_freq(v.lo as f64) },
                if is_open_hi(v.hi) { "Max".to_string() } else { units::format_freq(v.hi as f64) },
                v.level,
                v.range
            );
            let pos = pos2(v.dot.x, (v.dot.y - 22.0).max(c.rect.top() + 32.0));
            let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), theme::TEXT);
            let rect = Rect::from_center_size(pos, galley.size() + vec2(10.0, 4.0));
            painter.rect_filled(rect, CornerRadius::same(4), with_alpha(theme::PANEL, 0.9));
            painter.galley(rect.center() - galley.size() / 2.0, galley, theme::TEXT);
        }
    }
}
