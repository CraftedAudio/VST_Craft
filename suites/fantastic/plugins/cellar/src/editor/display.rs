//! The interactive reverb display: the blue Decay Rate EQ curve, the yellow Post EQ curve, the
//! spectrum analyzer with its decay visualization, and the output meter.

use crate::engine::curve::DecayCurve;
use crate::engine::post::{self, PostBand};
use crate::params::{
    AnalyzerMode, CellarParams, CutSlope, DecayShape, Placement, PostShape, MAX_FREQ, MAX_POST_GAIN, MAX_RATE_OCT, MIN_FREQ,
    NUM_DECAY_BANDS, NUM_POST_BANDS,
};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Key, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};
use craft_dsp::filter::Sos;
use craft_dsp::units;
use craft_gui::spectrum::Analyzer;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;
use std::collections::VecDeque;

pub const DECAY_COLOR: Color32 = Color32::from_rgb(0x5a, 0xa8, 0xff);
pub const POST_COLOR: Color32 = theme::ACCENT;
const DOT_RADIUS: f32 = 6.5;
const DOT_HIT: f32 = 10.0;
const CURVE_HIT: f32 = 7.0;
const SCALE_HEIGHT: f32 = 18.0;
const SPEC_RANGE: f32 = 90.0;
const SNAPSHOT_INTERVAL: f32 = 0.1;
const SNAPSHOTS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandRef {
    Decay(usize),
    Post(usize),
}

enum DragKind {
    /// (band, freq, value, q) at the start; value is the rate in octaves or the gain in dB.
    Bands(Vec<(BandRef, f32, f32, f32)>),
    Marquee { additive: bool, decay: [bool; NUM_DECAY_BANDS], post: [bool; NUM_POST_BANDS] },
}

struct Drag {
    kind: DragKind,
    origin: Pos2,
    current: Pos2,
    axis: Option<bool>,
}

pub struct DisplayState {
    pub sel_decay: [bool; NUM_DECAY_BANDS],
    pub sel_post: [bool; NUM_POST_BANDS],
    hover: Option<BandRef>,
    drag: Option<Drag>,
    reserved_decay: [bool; NUM_DECAY_BANDS],
    reserved_post: [bool; NUM_POST_BANDS],
    prev_decay: [bool; NUM_DECAY_BANDS],
    prev_post: [bool; NUM_POST_BANDS],
    label: Option<(BandRef, Rect)>,
    context: Option<BandRef>,
    /// Wet spectrum snapshots (newest first) with their age, for the decay visualization.
    snapshots: VecDeque<(f32, Vec<f32>)>,
    snapshot_timer: f32,
    /// Screen areas covered by popups this frame; the display ignores the mouse there.
    pub overlays: Vec<Rect>,
}

impl Default for DisplayState {
    fn default() -> Self {
        Self {
            sel_decay: [false; NUM_DECAY_BANDS],
            sel_post: [false; NUM_POST_BANDS],
            hover: None,
            drag: None,
            reserved_decay: [false; NUM_DECAY_BANDS],
            reserved_post: [false; NUM_POST_BANDS],
            prev_decay: [false; NUM_DECAY_BANDS],
            prev_post: [false; NUM_POST_BANDS],
            label: None,
            context: None,
            snapshots: VecDeque::new(),
            snapshot_timer: 0.0,
            overlays: Vec::new(),
        }
    }
}

impl DisplayState {
    fn selected(&self, b: BandRef) -> bool {
        match b {
            BandRef::Decay(i) => self.sel_decay[i],
            BandRef::Post(i) => self.sel_post[i],
        }
    }

    fn set_selected(&mut self, b: BandRef, on: bool) {
        match b {
            BandRef::Decay(i) => self.sel_decay[i] = on,
            BandRef::Post(i) => self.sel_post[i] = on,
        }
    }

    fn select_only(&mut self, b: BandRef) {
        self.deselect_all();
        self.set_selected(b, true);
    }

    fn deselect_all(&mut self) {
        self.sel_decay = [false; NUM_DECAY_BANDS];
        self.sel_post = [false; NUM_POST_BANDS];
    }

    fn selection(&self) -> Vec<BandRef> {
        let d = (0..NUM_DECAY_BANDS).filter(|&i| self.sel_decay[i]).map(BandRef::Decay);
        let p = (0..NUM_POST_BANDS).filter(|&i| self.sel_post[i]).map(BandRef::Post);
        d.chain(p).collect()
    }

    pub fn is_busy(&self) -> bool {
        self.drag.is_some()
    }

    fn over_overlay(&self, p: Pos2) -> bool {
        self.overlays.iter().any(|r| r.contains(p))
    }
}

#[derive(Clone, Copy)]
struct Coords {
    rect: Rect,
    post_range: f32,
}

impl Coords {
    fn x(&self, f: f64) -> f32 {
        let t = (f / MIN_FREQ as f64).ln() / (MAX_FREQ as f64 / MIN_FREQ as f64).ln();
        self.rect.left() + t as f32 * self.rect.width()
    }

    fn freq(&self, x: f32) -> f64 {
        let t = ((x - self.rect.left()) / self.rect.width()) as f64;
        MIN_FREQ as f64 * (MAX_FREQ as f64 / MIN_FREQ as f64).powf(t)
    }

    fn half(&self) -> f32 {
        self.rect.height() / 2.0 - 14.0
    }

    fn y_rate(&self, oct: f32) -> f32 {
        self.rect.center().y - oct / MAX_RATE_OCT * self.half()
    }

    fn y_post(&self, db: f32) -> f32 {
        self.rect.center().y - db / self.post_range * self.half()
    }

    fn rate_per_px(&self) -> f32 {
        MAX_RATE_OCT / self.half()
    }

    fn db_per_px(&self) -> f32 {
        self.post_range / self.half()
    }

    fn spec_y(&self, db: f32) -> f32 {
        self.rect.top() + (-db / SPEC_RANGE).clamp(0.0, 1.0) * self.rect.height()
    }

    fn octaves_per_px(&self) -> f64 {
        (MAX_FREQ as f64 / MIN_FREQ as f64).log2() / self.rect.width() as f64
    }
}

/// Everything about one band needed for drawing and hit testing.
struct BandView {
    band: BandRef,
    dot: Pos2,
    enabled: bool,
    /// The band's own curve in its display units per column.
    curve: Vec<f32>,
}

fn decay_sos(params: &CellarParams, i: usize, sr: f64) -> Sos {
    let b = &params.decay_bands[i];
    let mut sos = Sos::identity();
    craft_dsp::filter::design_band(
        &craft_dsp::filter::BandDesign {
            shape: b.shape.value().shape(),
            freq: b.freq.value() as f64,
            gain_db: 20.0 * 2f64.log10() * b.rate.value() as f64,
            q: b.q.value() as f64,
            slope_db: 12.0,
        },
        sr,
        &mut sos,
    );
    sos
}

fn post_band(params: &CellarParams, i: usize) -> PostBand {
    let b = &params.post_bands[i];
    PostBand {
        shape: b.shape.value(),
        freq: b.freq.value(),
        gain: b.gain.value(),
        q: b.q.value(),
        slope: b.slope.value().db(),
        placement: b.placement.value(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &CellarParams,
    st: &mut DisplayState,
    analyzers: &[Analyzer; 3],
    curve: &DecayCurve,
    sr: f64,
    dt: f32,
) {
    let full = ui.max_rect();
    let plot = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - SCALE_HEIGHT));
    let scale_rect = Rect::from_min_max(pos2(full.min.x, plot.max.y), full.max);
    let display = params.display.read().map(|d| *d).unwrap_or_default();
    let c = Coords {
        rect: plot,
        post_range: display.post_range_db,
    };
    let columns = ((plot.width() / 2.0) as usize).max(32);
    let xs: Vec<f32> = (0..columns).map(|k| plot.left() + plot.width() * k as f32 / (columns - 1) as f32).collect();
    let freqs: Vec<f64> = xs.iter().map(|&x| c.freq(x)).collect();

    // Band views and the two overall curves
    let mut views = Vec::new();
    let mut decay_total = vec![0.0f32; columns];
    for i in (0..NUM_DECAY_BANDS).filter(|&i| params.decay_bands[i].used.value()) {
        let b = &params.decay_bands[i];
        let sos = decay_sos(params, i, sr);
        let curve: Vec<f32> = freqs.iter().map(|&f| sos.magnitude(f.min(sr * 0.49), sr).max(1.0 / 16.0).log2() as f32).collect();
        let enabled = b.enabled.value();
        if enabled {
            for (t, v) in decay_total.iter_mut().zip(&curve) {
                *t += v;
            }
        }
        let rate = if b.shape.value() == DecayShape::Notch { -MAX_RATE_OCT } else { b.rate.value() };
        views.push(BandView {
            band: BandRef::Decay(i),
            dot: pos2(c.x(b.freq.value() as f64), c.y_rate(rate.clamp(-MAX_RATE_OCT, MAX_RATE_OCT))),
            enabled,
            curve,
        });
    }
    let mut post_total = vec![0.0f32; columns];
    for i in (0..NUM_POST_BANDS).filter(|&i| params.post_bands[i].used.value()) {
        let b = &params.post_bands[i];
        let mut sos = Sos::identity();
        post::design(&post_band(params, i), sr, &mut sos);
        let curve: Vec<f32> = freqs.iter().map(|&f| (20.0 * sos.magnitude(f.min(sr * 0.49), sr).max(1e-6).log10()) as f32).collect();
        let enabled = b.enabled.value();
        if enabled {
            for (t, v) in post_total.iter_mut().zip(&curve) {
                *t += v;
            }
        }
        let gain = if b.shape.value().is_cut() { 0.0 } else { b.gain.value() };
        views.push(BandView {
            band: BandRef::Post(i),
            dot: pos2(c.x(b.freq.value() as f64), c.y_post(gain.clamp(-c.post_range, c.post_range))),
            enabled,
            curve,
        });
    }

    show_label(ui, setter, params, st, &views);
    let response = ui.interact(plot, ui.scope_id().with("reverb_display"), Sense::click_and_drag());
    handle_input(ui, setter, params, st, &c, &xs, &views, &decay_total, &post_total, &response);

    // Decay visualization: periodic snapshots of the wet spectrum
    let (_, output, wet) = (&analyzers[0], &analyzers[1], &analyzers[2]);
    for s in st.snapshots.iter_mut() {
        s.0 += dt;
    }
    st.snapshots.retain(|s| s.0 < SNAPSHOT_INTERVAL * SNAPSHOTS as f32);
    st.snapshot_timer += dt;
    if st.snapshot_timer >= SNAPSHOT_INTERVAL && wet.active && display.analyzer == AnalyzerMode::ReverbPost {
        st.snapshot_timer = 0.0;
        let levels = freqs
            .iter()
            .enumerate()
            .map(|(k, &f)| wet.level_at(f, freqs.get(k + 1).copied().unwrap_or(f), sr as f32))
            .collect();
        st.snapshots.push_front((0.0, levels));
    }

    // Painting
    let painter = ui.painter_at(full);
    painter.rect_filled(full, 0.0, theme::DISPLAY_BG);
    draw_grid(&painter, &c, scale_rect, st);
    match display.analyzer {
        AnalyzerMode::ReverbPost => {
            let t60: Vec<f64> = freqs.iter().map(|&f| curve.t60(f)).collect();
            for (age, levels) in st.snapshots.iter().rev() {
                if levels.len() != columns {
                    continue;
                }
                let alpha = (1.0 - age / (SNAPSHOT_INTERVAL * SNAPSHOTS as f32)).powi(2) * 0.22;
                let ys: Vec<f32> = (0..columns).map(|k| c.spec_y(levels[k] - 60.0 * age / t60[k] as f32)).collect();
                painter.add(fill(&xs, |k| ys[k], |_| plot.bottom(), with_alpha(theme::ACCENT, alpha)));
            }
            spectrum_line(&painter, &c, &xs, &freqs, output, sr, Color32::from_rgba_unmultiplied(230, 235, 245, 170));
        }
        AnalyzerMode::PrePost => {
            let input = &analyzers[0];
            if input.active {
                let ys: Vec<f32> = freqs
                    .iter()
                    .enumerate()
                    .map(|(k, &f)| c.spec_y(input.level_at(f, freqs.get(k + 1).copied().unwrap_or(f), sr as f32)))
                    .collect();
                painter.add(fill(&xs, |k| ys[k], |_| plot.bottom(), Color32::from_rgba_unmultiplied(70, 90, 130, 80)));
            }
            spectrum_line(&painter, &c, &xs, &freqs, output, sr, Color32::from_rgba_unmultiplied(230, 235, 245, 170));
        }
        AnalyzerMode::Off => {}
    }

    // Selected and hovered band shapes
    for v in &views {
        if !(st.selected(v.band) || st.hover == Some(v.band)) {
            continue;
        }
        let (color, mid, y): (Color32, f32, Box<dyn Fn(f32) -> f32>) = match v.band {
            BandRef::Decay(_) => (DECAY_COLOR, c.y_rate(0.0), Box::new(|o| c.y_rate(o.clamp(-MAX_RATE_OCT * 1.1, MAX_RATE_OCT * 1.1)))),
            BandRef::Post(_) => (POST_COLOR, c.y_post(0.0), Box::new(|d| c.y_post(d.clamp(-c.post_range * 1.1, c.post_range * 1.1)))),
        };
        painter.add(fill(&xs, |k| y(v.curve[k]), |_| mid, with_alpha(color, 0.18)));
    }

    // The two curves
    let line = |vals: &[f32], f: &dyn Fn(f32) -> f32| -> Vec<Pos2> { xs.iter().zip(vals).map(|(&x, &v)| pos2(x, f(v))).collect() };
    // Blue drawn wider underneath, so both stay visible where the curves overlap
    painter.add(Shape::line(line(&decay_total, &|o| c.y_rate(o.clamp(-MAX_RATE_OCT * 1.1, MAX_RATE_OCT * 1.1))), Stroke::new(3.5, DECAY_COLOR)));
    painter.add(Shape::line(line(&post_total, &|d| c.y_post(d.clamp(-c.post_range * 1.1, c.post_range * 1.1))), Stroke::new(1.6, POST_COLOR)));

    // Dots
    for v in &views {
        let color = match v.band {
            BandRef::Decay(_) => DECAY_COLOR,
            BandRef::Post(_) => POST_COLOR,
        };
        let color = if v.enabled { color } else { theme::TEXT_DIM };
        let selected = st.selected(v.band);
        let r = if selected || st.hover == Some(v.band) { DOT_RADIUS + 1.5 } else { DOT_RADIUS };
        if v.enabled {
            painter.circle_filled(v.dot, r, color);
        } else {
            painter.circle_filled(v.dot, r, theme::DISPLAY_BG);
            painter.circle_stroke(v.dot, r, Stroke::new(1.5, color));
        }
        if selected {
            painter.circle_stroke(v.dot, r + 2.5, Stroke::new(1.5, theme::TEXT));
        }
        let n = match v.band {
            BandRef::Decay(i) | BandRef::Post(i) => i + 1,
        };
        painter.text(v.dot, Align2::CENTER_CENTER, n.to_string(), FontId::proportional(9.0), if v.enabled { Color32::BLACK } else { theme::TEXT_DIM });
    }

    if views.is_empty() {
        painter.text(
            pos2(plot.center().x, plot.top() + 16.0),
            Align2::CENTER_CENTER,
            "Drag the blue line to shape the decay time, the yellow line to EQ the reverb",
            FontId::proportional(12.0),
            with_alpha(theme::TEXT, 0.55),
        );
    }

    if let Some(Drag { kind: DragKind::Marquee { .. }, origin, current, .. }) = &st.drag {
        let r = Rect::from_two_pos(*origin, *current);
        painter.rect_filled(r, 0.0, with_alpha(theme::ACTIVE, 0.12));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, theme::ACTIVE), StrokeKind::Inside);
    }

    if let Some(p) = response.hover_pos() {
        if !st.over_overlay(p) {
            painter.text(
                pos2(p.x, scale_rect.center().y),
                Align2::CENTER_CENTER,
                format!("{}  RT60 {}", units::format_freq(c.freq(p.x)), crate::engine::rooms::format_time(curve.t60(c.freq(p.x)) as f32)),
                FontId::proportional(11.0),
                theme::TEXT,
            );
        }
    }
}

fn fill(xs: &[f32], top: impl Fn(usize) -> f32, bottom: impl Fn(usize) -> f32, color: Color32) -> Mesh {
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

fn spectrum_line(painter: &egui::Painter, c: &Coords, xs: &[f32], freqs: &[f64], a: &Analyzer, sr: f64, color: Color32) {
    if !a.active {
        return;
    }
    let pts: Vec<Pos2> = freqs
        .iter()
        .enumerate()
        .map(|(k, &f)| pos2(xs[k], c.spec_y(a.level_at(f, freqs.get(k + 1).copied().unwrap_or(f), sr as f32))))
        .collect();
    painter.add(Shape::line(pts, Stroke::new(1.0, color)));
}

fn draw_grid(painter: &egui::Painter, c: &Coords, scale_rect: Rect, st: &DisplayState) {
    let r = c.rect;
    let font = FontId::proportional(10.0);
    for d in [10.0, 100.0, 1000.0, 10_000.0] {
        for m in 1..10 {
            let f = d * m as f64;
            if f < MIN_FREQ as f64 || f > MAX_FREQ as f64 {
                continue;
            }
            let x = c.x(f);
            painter.vline(x, r.y_range(), Stroke::new(1.0, if m == 1 { theme::GRID_STRONG } else { theme::GRID }));
            if matches!(m, 1 | 2 | 5) {
                let label = if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") };
                painter.text(pos2(x, scale_rect.center().y), Align2::CENTER_CENTER, label, font.clone(), theme::TEXT_DIM);
            }
        }
    }
    painter.hline(r.x_range(), c.y_rate(0.0), Stroke::new(1.0, theme::GRID_STRONG));
    // Decay rate scale on the left (lit while working with decay bands), Post EQ on the right
    let decay_active = st.sel_decay.iter().any(|&s| s) || matches!(st.hover, Some(BandRef::Decay(_)));
    let post_active = st.sel_post.iter().any(|&s| s) || matches!(st.hover, Some(BandRef::Post(_)));
    for oct in [-2.0f32, -1.0, 0.0, 1.0, 2.0] {
        let y = c.y_rate(oct);
        if oct != 0.0 {
            painter.hline(r.x_range(), y, Stroke::new(1.0, theme::GRID));
        }
        painter.text(
            pos2(r.left() + 4.0, y),
            Align2::LEFT_CENTER,
            format!("{:.0}%", 100.0 * 2f32.powf(oct)),
            font.clone(),
            with_alpha(DECAY_COLOR, if decay_active { 0.95 } else { 0.5 }),
        );
    }
    let step = c.post_range / 3.0;
    for k in -3..=3 {
        let db = k as f32 * step;
        painter.text(
            pos2(r.right() - 4.0, c.y_post(db)),
            Align2::RIGHT_CENTER,
            format!("{db:+.0}"),
            font.clone(),
            with_alpha(POST_COLOR, if post_active { 0.95 } else { 0.5 }),
        );
    }
}

fn hit_dot(views: &[BandView], p: Pos2) -> Option<BandRef> {
    views
        .iter()
        .filter(|v| v.dot.distance(p) <= DOT_HIT)
        .min_by(|a, b| a.dot.distance(p).total_cmp(&b.dot.distance(p)))
        .map(|v| v.band)
}

fn column(xs: &[f32], x: f32) -> usize {
    xs.iter().position(|&v| v >= x).unwrap_or(xs.len() - 1)
}

/// The start values of a band for dragging: (freq, value, q).
fn band_values(params: &CellarParams, b: BandRef) -> (f32, f32, f32) {
    match b {
        BandRef::Decay(i) => {
            let p = &params.decay_bands[i];
            (p.freq.value(), p.rate.value(), p.q.value())
        }
        BandRef::Post(i) => {
            let p = &params.post_bands[i];
            (p.freq.value(), p.gain.value(), p.q.value())
        }
    }
}

fn band_params(params: &CellarParams, b: BandRef) -> (&FloatParam, &FloatParam, &FloatParam) {
    match b {
        BandRef::Decay(i) => {
            let p = &params.decay_bands[i];
            (&p.freq, &p.rate, &p.q)
        }
        BandRef::Post(i) => {
            let p = &params.post_bands[i];
            (&p.freq, &p.gain, &p.q)
        }
    }
}

fn begin_drag(setter: &ParamSetter, params: &CellarParams, st: &mut DisplayState, origin: Pos2, fresh: Option<(BandRef, f32, f32, f32)>) {
    let starts: Vec<_> = st
        .selection()
        .into_iter()
        .map(|b| match fresh {
            Some(f) if f.0 == b => f,
            _ => {
                let (f, v, q) = band_values(params, b);
                (b, f, v, q)
            }
        })
        .collect();
    for &(b, ..) in &starts {
        let (f, v, q) = band_params(params, b);
        setter.begin_set_parameter(f);
        setter.begin_set_parameter(v);
        setter.begin_set_parameter(q);
    }
    st.drag = Some(Drag {
        kind: DragKind::Bands(starts),
        origin,
        current: origin,
        axis: None,
    });
}

fn create_decay(setter: &ParamSetter, params: &CellarParams, st: &mut DisplayState, shape: DecayShape, freq: f32, rate: f32) -> Option<usize> {
    let i = (0..NUM_DECAY_BANDS).find(|&i| !params.decay_bands[i].used.value() && !st.reserved_decay[i])?;
    st.reserved_decay[i] = true;
    let b = &params.decay_bands[i];
    set_param(setter, &b.enabled, true);
    set_param(setter, &b.shape, shape);
    set_param(setter, &b.freq, freq.clamp(MIN_FREQ, MAX_FREQ));
    set_param(setter, &b.rate, rate);
    set_param(setter, &b.q, 1.0);
    set_param(setter, &b.used, true);
    Some(i)
}

fn create_post(setter: &ParamSetter, params: &CellarParams, st: &mut DisplayState, shape: PostShape, freq: f32, gain: f32) -> Option<usize> {
    let i = (0..NUM_POST_BANDS).find(|&i| !params.post_bands[i].used.value() && !st.reserved_post[i])?;
    st.reserved_post[i] = true;
    let b = &params.post_bands[i];
    set_param(setter, &b.enabled, true);
    set_param(setter, &b.shape, shape);
    set_param(setter, &b.freq, freq.clamp(MIN_FREQ, MAX_FREQ));
    set_param(setter, &b.gain, gain);
    set_param(setter, &b.q, 1.0);
    set_param(setter, &b.slope, CutSlope::S24);
    set_param(setter, &b.placement, Placement::Stereo);
    set_param(setter, &b.used, true);
    Some(i)
}

fn delete(setter: &ParamSetter, params: &CellarParams, b: BandRef) {
    match b {
        BandRef::Decay(i) => set_param(setter, &params.decay_bands[i].used, false),
        BandRef::Post(i) => set_param(setter, &params.post_bands[i].used, false),
    }
}

fn toggle_enabled(setter: &ParamSetter, params: &CellarParams, b: BandRef) {
    let p = match b {
        BandRef::Decay(i) => &params.decay_bands[i].enabled,
        BandRef::Post(i) => &params.post_bands[i].enabled,
    };
    set_param(setter, p, !p.value());
}

fn cycle_shape(setter: &ParamSetter, params: &CellarParams, b: BandRef) {
    match b {
        BandRef::Decay(i) => {
            let p = &params.decay_bands[i].shape;
            set_param(setter, p, DecayShape::ALL[(p.value().to_index() + 1) % DecayShape::ALL.len()]);
        }
        BandRef::Post(i) => {
            let p = &params.post_bands[i].shape;
            set_param(setter, p, PostShape::ALL[(p.value().to_index() + 1) % PostShape::ALL.len()]);
        }
    }
}

fn cycle_slope(setter: &ParamSetter, params: &CellarParams, b: BandRef) {
    if let BandRef::Post(i) = b {
        let p = &params.post_bands[i].slope;
        set_param(setter, p, CutSlope::ALL[(p.value().to_index() + 1) % CutSlope::ALL.len()]);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_input(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &CellarParams,
    st: &mut DisplayState,
    c: &Coords,
    xs: &[f32],
    views: &[BandView],
    decay_total: &[f32],
    post_total: &[f32],
    response: &Response,
) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mods = ui.input(|i| i.modifiers);
    let over_overlay = pointer.is_some_and(|p| st.over_overlay(p));
    if st.drag.is_none() {
        st.hover = if over_overlay { None } else { pointer.filter(|p| c.rect.contains(*p)).and_then(|p| hit_dot(views, p)) };
    }
    let near_decay = |p: Pos2| (c.y_rate(decay_total[column(xs, p.x)].clamp(-MAX_RATE_OCT, MAX_RATE_OCT)) - p.y).abs() <= CURVE_HIT;
    let near_post = |p: Pos2| (c.y_post(post_total[column(xs, p.x)].clamp(-c.post_range, c.post_range)) - p.y).abs() <= CURVE_HIT;
    let edge_shape = |x: f32| {
        let t = (x - c.rect.left()) / c.rect.width();
        if t < 0.08 {
            Some(false)
        } else if t > 0.92 {
            Some(true)
        } else {
            None
        }
    };

    if response.drag_started() && !over_overlay {
        let origin = ui.input(|i| i.pointer.press_origin()).or(pointer).unwrap_or(c.rect.center());
        let freq = c.freq(origin.x) as f32;
        if let Some(b) = hit_dot(views, origin) {
            if !st.selected(b) {
                if !(mods.shift || mods.command) {
                    st.deselect_all();
                }
                st.set_selected(b, true);
            }
            begin_drag(setter, params, st, origin, None);
        } else if near_decay(origin) {
            let shape = match edge_shape(origin.x) {
                Some(false) => DecayShape::LowShelf,
                Some(true) => DecayShape::HighShelf,
                None => DecayShape::Bell,
            };
            if let Some(i) = create_decay(setter, params, st, shape, freq, 0.0) {
                st.select_only(BandRef::Decay(i));
                begin_drag(setter, params, st, origin, Some((BandRef::Decay(i), freq, 0.0, 1.0)));
            }
        } else if near_post(origin) {
            let shape = match edge_shape(origin.x) {
                Some(false) => PostShape::LowShelf,
                Some(true) => PostShape::HighShelf,
                None => PostShape::Bell,
            };
            if let Some(i) = create_post(setter, params, st, shape, freq, 0.0) {
                st.select_only(BandRef::Post(i));
                begin_drag(setter, params, st, origin, Some((BandRef::Post(i), freq, 0.0, 1.0)));
            }
        } else {
            st.drag = Some(Drag {
                kind: DragKind::Marquee {
                    additive: mods.command || mods.shift,
                    decay: st.sel_decay,
                    post: st.sel_post,
                },
                origin,
                current: origin,
                axis: None,
            });
        }
    }

    if let (Some(drag), Some(p)) = (st.drag.as_mut(), response.interact_pointer_pos()) {
        drag.current = p;
        match &drag.kind {
            DragKind::Bands(starts) => {
                let fine = if mods.shift { 0.15 } else { 1.0 };
                let mut d = (p - drag.origin) * fine;
                if mods.alt {
                    if drag.axis.is_none() && d.length() > 4.0 {
                        drag.axis = Some(d.x.abs() > d.y.abs());
                    }
                    match drag.axis {
                        Some(true) => d.y = 0.0,
                        Some(false) => d.x = 0.0,
                        None => d = vec2(0.0, 0.0),
                    }
                }
                let ratio = 2f32.powf((d.x as f64 * c.octaves_per_px()) as f32);
                for &(b, f0, v0, q0) in starts {
                    let (fp, vp, qp) = band_params(params, b);
                    setter.set_parameter(fp, (f0 * ratio).clamp(MIN_FREQ, MAX_FREQ));
                    if mods.command {
                        setter.set_parameter(qp, (q0 * 2f32.powf(-d.y / 80.0)).clamp(0.1, 20.0));
                    } else {
                        let v = match b {
                            BandRef::Decay(_) => (v0 - d.y * c.rate_per_px()).clamp(-MAX_RATE_OCT, MAX_RATE_OCT),
                            BandRef::Post(_) => (v0 - d.y * c.db_per_px()).clamp(-MAX_POST_GAIN, MAX_POST_GAIN),
                        };
                        setter.set_parameter(vp, v);
                        if let BandRef::Post(_) = b {
                            if let Ok(mut s) = params.display.write() {
                                if v.abs() > s.post_range_db {
                                    s.post_range_db = [9.0, 18.0, 30.0].into_iter().find(|&r| r >= v.abs()).unwrap_or(30.0);
                                }
                            }
                        }
                    }
                }
            }
            DragKind::Marquee { additive, decay, post } => {
                let r = Rect::from_two_pos(drag.origin, p);
                let (mut sd, mut sp) = if *additive { (*decay, *post) } else { ([false; NUM_DECAY_BANDS], [false; NUM_POST_BANDS]) };
                for v in views {
                    if r.contains(v.dot) {
                        match v.band {
                            BandRef::Decay(i) => sd[i] = true,
                            BandRef::Post(i) => sp[i] = true,
                        }
                    }
                }
                st.sel_decay = sd;
                st.sel_post = sp;
            }
        }
    }

    if response.drag_stopped() {
        if let Some(Drag { kind: DragKind::Bands(starts), .. }) = st.drag.take() {
            for (b, ..) in starts {
                let (f, v, q) = band_params(params, b);
                setter.end_set_parameter(f);
                setter.end_set_parameter(v);
                setter.end_set_parameter(q);
            }
        }
    }

    if response.clicked() && !over_overlay {
        if let Some(p) = response.interact_pointer_pos() {
            match hit_dot(views, p) {
                Some(b) => {
                    if mods.alt && mods.command {
                        cycle_shape(setter, params, b);
                    } else if mods.alt && mods.shift {
                        cycle_slope(setter, params, b);
                    } else if mods.alt {
                        toggle_enabled(setter, params, b);
                    } else if mods.command {
                        st.set_selected(b, !st.selected(b));
                    } else {
                        st.select_only(b);
                    }
                }
                None if mods.command => {
                    // Ctrl+click: a decay notch near the bottom, otherwise a Post EQ band
                    let freq = c.freq(p.x) as f32;
                    if p.y > c.rect.bottom() - c.rect.height() * 0.15 {
                        if let Some(i) = create_decay(setter, params, st, DecayShape::Notch, freq, 0.0) {
                            st.select_only(BandRef::Decay(i));
                        }
                    } else if let Some(i) = create_post(setter, params, st, PostShape::Bell, freq, (-(p.y - c.rect.center().y) * c.db_per_px()).clamp(-MAX_POST_GAIN, MAX_POST_GAIN)) {
                        st.select_only(BandRef::Post(i));
                    }
                }
                None => st.deselect_all(),
            }
        }
    }

    if response.double_clicked() && !over_overlay {
        if let Some(p) = response.interact_pointer_pos() {
            if hit_dot(views, p).is_none() {
                let freq = c.freq(p.x) as f32;
                let created = if p.y > c.rect.bottom() - c.rect.height() * 0.15 {
                    create_decay(setter, params, st, DecayShape::Notch, freq, 0.0).map(BandRef::Decay)
                } else {
                    let shape = match edge_shape(p.x) {
                        Some(false) => PostShape::LowCut,
                        Some(true) => PostShape::HighCut,
                        None => PostShape::Bell,
                    };
                    let gain = if shape.is_cut() { 0.0 } else { (-(p.y - c.rect.center().y) * c.db_per_px()).clamp(-MAX_POST_GAIN, MAX_POST_GAIN) };
                    create_post(setter, params, st, shape, freq, gain).map(BandRef::Post)
                };
                if let Some(b) = created {
                    st.select_only(b);
                }
            }
        }
    }

    if response.secondary_clicked() {
        st.context = response.interact_pointer_pos().and_then(|p| hit_dot(views, p));
        if let Some(b) = st.context {
            if !st.selected(b) {
                st.select_only(b);
            }
        }
    }
    response.context_menu(|ui| context_menu(ui, setter, params, st));

    // Mouse wheel: Q of the hovered band (or the selection)
    let scroll = ui.input(|i| i.smooth_scroll_delta);
    let scroll = scroll.x + scroll.y;
    if scroll.abs() > 0.0 && response.hovered() && !over_overlay {
        let targets = match st.hover {
            Some(h) if st.selected(h) => st.selection(),
            Some(h) => vec![h],
            None => st.selection(),
        };
        let fine = if mods.shift { 0.2 } else { 1.0 };
        for b in targets {
            let (_, _, q) = band_params(params, b);
            set_param(setter, q, (q.value() * 2f32.powf(scroll * fine * 0.004)).clamp(0.1, 20.0));
        }
    }

    if !ui.ctx().egui_wants_keyboard_input() {
        let (del, all, esc) = ui.input(|i| {
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.modifiers.command && i.key_pressed(Key::A),
                i.key_pressed(Key::Escape),
            )
        });
        if del {
            for b in st.selection() {
                delete(setter, params, b);
            }
            st.deselect_all();
        }
        if all {
            for v in views {
                st.set_selected(v.band, true);
            }
        }
        if esc {
            st.deselect_all();
        }
    }

    // Track bands that appeared or disappeared since the last frame
    for i in 0..NUM_DECAY_BANDS {
        let used = params.decay_bands[i].used.value();
        if used {
            st.reserved_decay[i] = false;
        } else if st.prev_decay[i] {
            st.sel_decay[i] = false;
        }
        st.prev_decay[i] = used;
    }
    for i in 0..NUM_POST_BANDS {
        let used = params.post_bands[i].used.value();
        if used {
            st.reserved_post[i] = false;
        } else if st.prev_post[i] {
            st.sel_post[i] = false;
        }
        st.prev_post[i] = used;
    }
}

fn context_menu(ui: &mut Ui, setter: &ParamSetter, params: &CellarParams, st: &mut DisplayState) {
    let Some(b) = st.context else {
        if ui.button("Delete all bands").clicked() {
            for i in 0..NUM_DECAY_BANDS {
                set_param(setter, &params.decay_bands[i].used, false);
            }
            for i in 0..NUM_POST_BANDS {
                set_param(setter, &params.post_bands[i].used, false);
            }
            st.deselect_all();
            ui.close();
        }
        return;
    };
    let targets = st.selection();
    match b {
        BandRef::Decay(i) => {
            ui.label(egui::RichText::new(format!("Decay Rate band {}", i + 1)).strong().color(DECAY_COLOR));
            ui.separator();
            let current = params.decay_bands[i].shape.value();
            for s in DecayShape::ALL {
                if ui.selectable_label(current == s, s.name()).clicked() {
                    for t in &targets {
                        if let BandRef::Decay(j) = t {
                            set_param(setter, &params.decay_bands[*j].shape, s);
                        }
                    }
                    ui.close();
                }
            }
        }
        BandRef::Post(i) => {
            ui.label(egui::RichText::new(format!("Post EQ band {}", i + 1)).strong().color(POST_COLOR));
            ui.separator();
            let p = &params.post_bands[i];
            ui.menu_button("Shape", |ui| {
                for s in PostShape::ALL {
                    if ui.selectable_label(p.shape.value() == s, s.name()).clicked() {
                        for t in &targets {
                            if let BandRef::Post(j) = t {
                                set_param(setter, &params.post_bands[*j].shape, s);
                            }
                        }
                        ui.close();
                    }
                }
            });
            if p.shape.value().is_cut() {
                ui.menu_button("Slope", |ui| {
                    for s in CutSlope::ALL {
                        if ui.selectable_label(p.slope.value() == s, CutSlope::variants()[s.to_index()]).clicked() {
                            set_param(setter, &p.slope, s);
                            ui.close();
                        }
                    }
                });
            }
            ui.menu_button("Stereo Placement", |ui| {
                for s in Placement::ALL {
                    if ui.selectable_label(p.placement.value() == s, s.name()).clicked() {
                        for t in &targets {
                            if let BandRef::Post(j) = t {
                                set_param(setter, &params.post_bands[*j].placement, s);
                            }
                        }
                        ui.close();
                    }
                }
            });
        }
    }
    ui.separator();
    if ui.button("Enable / Disable").clicked() {
        for t in &targets {
            toggle_enabled(setter, params, *t);
        }
        ui.close();
    }
    if ui.button("Delete").clicked() {
        for t in &targets {
            delete(setter, params, *t);
        }
        st.deselect_all();
        ui.close();
    }
}

/// The parameter value display next to the band under the mouse.
fn show_label(ui: &mut Ui, setter: &ParamSetter, params: &CellarParams, st: &mut DisplayState, views: &[BandView]) {
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let keep = match (st.label, pointer) {
        (Some((_, rect)), Some(p)) => rect.expand(6.0).contains(p),
        _ => false,
    };
    let Some(band) = st.hover.or(if keep { st.label.map(|l| l.0) } else { None }) else {
        st.label = None;
        return;
    };
    let Some(v) = views.iter().find(|v| v.band == band) else {
        st.label = None;
        return;
    };
    let (title, color, values, enabled) = match band {
        BandRef::Decay(i) => {
            let b = &params.decay_bands[i];
            let mut values = vec![b.shape.value().name().to_string(), units::format_freq(b.freq.value() as f64)];
            if b.shape.value() != DecayShape::Notch {
                values.push(format!("Decay {}", b.rate));
            }
            values.push(format!("Q {:.2}", b.q.value()));
            (format!("Decay {}", i + 1), DECAY_COLOR, values, b.enabled.value())
        }
        BandRef::Post(i) => {
            let b = &params.post_bands[i];
            let shape = b.shape.value();
            let mut values = vec![shape.name().to_string(), units::format_freq(b.freq.value() as f64)];
            if shape.is_cut() {
                values.push(CutSlope::variants()[b.slope.value().to_index()].to_string());
            } else {
                values.push(format!("{:+.1} dB", b.gain.value()));
                values.push(format!("Q {:.2}", b.q.value()));
            }
            if b.placement.value() != Placement::Stereo {
                values.push(b.placement.value().name().to_string());
            }
            (format!("Post {}", i + 1), POST_COLOR, values, b.enabled.value())
        }
    };
    let area = egui::Area::new(egui::Id::unique("cellar_band_label"))
        .fixed_pos(v.dot + vec2(14.0, -50.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.95))
                .stroke(Stroke::new(1.0, with_alpha(color, 0.6)))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(if enabled { "On" } else { "Off" }).small()).on_hover_text("Enable/disable band").clicked() {
                            toggle_enabled(setter, params, band);
                        }
                        ui.label(egui::RichText::new(title).color(color).size(11.0));
                        if ui.add(egui::Button::new("Shape").small()).on_hover_text("Next shape").clicked() {
                            cycle_shape(setter, params, band);
                        }
                        if ui.add(egui::Button::new("×").small()).on_hover_text("Delete band").clicked() {
                            delete(setter, params, band);
                            st.set_selected(band, false);
                        }
                    });
                    ui.label(egui::RichText::new(values.join("   ")).size(11.0));
                });
        });
    st.label = Some((band, area.response.rect));
    st.overlays.push(area.response.rect);
}
