//! The reduction graph: the depth curve with its nodes on top, the live cuts hanging from the
//! center line, and the measured spectrum behind them. The panel of the selected node sits at
//! the bottom.

use super::tip;
use crate::global::{on, GLOBAL};
use crate::params::{NodeParams, NodeShape, Slope, SmootherParams, View, MAX_FREQ, MAX_NODE_DEPTH, MIN_FREQ};
use crate::Shared;
use birchsound_dsp::curve::{DepthCurve, Node, NODES};
use birchsound_dsp::detect::tilt_weights;
use birchsound_dsp::grid::{band_at, band_hz, sample, Bands, BANDS};
use birchsound_kit::theme::{self, with_alpha};
use birchsound_kit::widgets::{self, Knob};
use egui::{pos2, vec2, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const RANGES: [f32; 7] = [3.0, 6.0, 9.0, 12.0, 18.0, 24.0, 40.0];
/// The depth curve's scale, from the center line to the top.
const CURVE_DB: f32 = 18.0;
const PANEL: Vec2 = vec2(640.0, 92.0);

/// Node values the editor just set. The host reports them back with its next audio block; the
/// graph draws these meanwhile, so nodes follow the mouse.
#[derive(Clone, Copy)]
struct Live {
    freq: f32,
    depth: f32,
    q: f32,
    shape: NodeShape,
    at: Instant,
}

enum Drag {
    Nodes { starts: Vec<(usize, Live)>, moved: Vec2, last: Pos2 },
    Select { from: Pos2, base: [bool; NODES] },
}

pub struct Graph {
    selected: [bool; NODES],
    primary: Option<usize>,
    live: [Option<Live>; NODES],
    /// Slots just filled or emptied, until the host reports it back.
    pending: [Option<(bool, Instant)>; NODES],
    drag: Option<Drag>,
    /// What the context menu was opened on: a node, or a place for a new one.
    menu: (Option<usize>, Pos2),
    curve: DepthCurve,
    curve_rate: f32,
    cuts: [Bands; 2],
    levels: Bands,
    /// Node panel values at the last frame, to move the other selected nodes along.
    followed: Option<(usize, [f32; 5])>,
    /// The node listened to with the headphones button.
    listening: Option<usize>,
    refresh: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Coords {
    rect: Rect,
    center: f32,
    range: f32,
}

impl Coords {
    fn x(&self, hz: f32) -> f32 {
        self.rect.left() + (hz / MIN_FREQ).ln() / (MAX_FREQ / MIN_FREQ).ln() * self.rect.width()
    }

    fn hz(&self, x: f32) -> f32 {
        MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0))
    }

    fn curve_y(&self, db: f32) -> f32 {
        self.center - db / CURVE_DB * (self.center - self.rect.top())
    }

    fn curve_db(&self, y: f32) -> f32 {
        (self.center - y) / (self.center - self.rect.top()) * CURVE_DB
    }

    /// `cut` in positive dB.
    fn cut_y(&self, cut: f32) -> f32 {
        self.center + (cut / self.range).min(1.0) * (self.rect.bottom() - self.center)
    }

    fn level_y(&self, db: f32) -> f32 {
        self.rect.top() + (-(db + 6.0) / 90.0).clamp(0.0, 1.0) * self.rect.height()
    }
}

/// Fills between two lines that share their x positions.
fn fill(painter: &Painter, a: &[Pos2], b: &[Pos2], color: Color32) {
    let mut mesh = Mesh::default();
    for (p, q) in a.iter().zip(b) {
        mesh.colored_vertex(*p, color);
        mesh.colored_vertex(*q, color);
    }
    for i in 0..a.len().saturating_sub(1) as u32 {
        mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
        mesh.add_triangle(2 * i + 1, 2 * i + 3, 2 * i + 2);
    }
    painter.add(Shape::mesh(mesh));
}

impl Graph {
    pub fn new(shared: &Shared) -> Self {
        let rate = shared.sample_rate.load(Ordering::Relaxed);
        let mut g = Self {
            selected: [false; NODES],
            primary: None,
            live: [None; NODES],
            pending: [None; NODES],
            drag: None,
            menu: (None, Pos2::ZERO),
            curve: DepthCurve::new(rate as f64),
            curve_rate: rate,
            cuts: [[0.0; BANDS]; 2],
            levels: [-160.0; BANDS],
            followed: None,
            listening: None,
            refresh: None,
        };
        // Debug builds: `FP_SELECT=<node number>` opens with that node selected (screenshots)
        if cfg!(debug_assertions) {
            if let Some(i) = std::env::var("FP_SELECT").ok().and_then(|v| v.parse::<usize>().ok()).filter(|i| (1..=NODES).contains(i)) {
                g.select_only(i - 1);
            }
        }
        g
    }

    pub fn closed(&mut self) {
        self.listening = None;
        self.drag = None;
    }

    /// All parameters are about to change (preset, undo, A/B).
    pub fn refresh(&mut self) {
        self.live = [None; NODES];
        self.pending = [None; NODES];
        self.followed = None;
        self.refresh = Some(Instant::now());
    }

    pub fn animating(&self) -> bool {
        self.drag.is_some()
            || self.live.iter().any(Option::is_some)
            || self.pending.iter().any(Option::is_some)
            || self.refresh.is_some_and(|t| t.elapsed() < Duration::from_millis(300))
            || self.levels.iter().any(|l| *l > -96.0)
            || self.cuts.iter().flatten().any(|c| *c > 0.01)
    }

    fn select_only(&mut self, i: usize) {
        self.selected = [false; NODES];
        self.selected[i] = true;
        self.primary = Some(i);
        self.followed = None;
    }

    fn used(&self, p: &SmootherParams, i: usize) -> bool {
        self.pending[i].map_or(p.nodes[i].used.value(), |v| v.0)
    }

    fn value(&self, n: &NodeParams, i: usize) -> Live {
        self.live[i].unwrap_or_else(|| Live { freq: n.freq.value(), depth: n.depth.value(), q: n.q.value(), shape: n.shape.value(), at: Instant::now() })
    }

    /// Drops held values once the host has caught up.
    fn expire(&mut self, p: &SmootherParams) {
        let dragging = matches!(self.drag, Some(Drag::Nodes { .. }));
        for i in 0..NODES {
            let n = &p.nodes[i];
            if let Some(l) = self.live[i] {
                let same = (l.freq / n.freq.value() - 1.0).abs() < 1e-3 && (l.depth - n.depth.value()).abs() < 0.06 && (l.q / n.q.value() - 1.0).abs() < 2e-2 && l.shape == n.shape.value();
                if !dragging && (same || l.at.elapsed() > Duration::from_millis(400)) {
                    self.live[i] = None;
                }
            }
            if let Some((used, at)) = self.pending[i] {
                if n.used.value() == used || at.elapsed() > Duration::from_millis(600) {
                    self.pending[i] = None;
                }
            }
            if !self.used(p, i) {
                self.selected[i] = false;
            }
        }
        if self.primary.is_some_and(|i| !self.selected[i]) {
            self.primary = (0..NODES).find(|&i| self.selected[i]);
        }
        if self.listening.is_some_and(|i| !self.used(p, i)) {
            self.listening = None;
        }
    }

    fn create(&mut self, setter: &ParamSetter, p: &SmootherParams, shape: NodeShape, freq: f32, depth: f32) {
        let Some(i) = (0..NODES).find(|&i| !self.used(p, i)) else { return };
        let n = &p.nodes[i];
        let depth = if shape.has_depth() && shape != NodeShape::BandPass { depth.clamp(-MAX_NODE_DEPTH, MAX_NODE_DEPTH) } else { 0.0 };
        let q = if shape == NodeShape::BandPass || shape == NodeShape::BandReject { 2.0 } else { 1.0 };
        widgets::set(setter, &n.shape, shape);
        widgets::set(setter, &n.freq, freq);
        widgets::set(setter, &n.depth, depth);
        widgets::set(setter, &n.q, q);
        widgets::set(setter, &n.slope, Slope::S24);
        widgets::set(setter, &n.focus, 0.0);
        widgets::set(setter, &n.max_cut, n.max_cut.default_plain_value());
        widgets::set(setter, &n.on, true);
        widgets::set(setter, &n.used, true);
        self.live[i] = Some(Live { freq, depth, q, shape, at: Instant::now() });
        self.pending[i] = Some((true, Instant::now()));
        self.select_only(i);
    }

    fn delete_selected(&mut self, setter: &ParamSetter, p: &SmootherParams) {
        for i in (0..NODES).filter(|&i| self.selected[i]) {
            widgets::set(setter, &p.nodes[i].used, false);
            self.pending[i] = Some((false, Instant::now()));
            self.live[i] = None;
        }
        self.selected = [false; NODES];
        self.primary = None;
    }

    fn toggle_selected(&self, setter: &ParamSetter, p: &SmootherParams, first: usize) {
        let v = !p.nodes[first].on.value();
        for i in (0..NODES).filter(|&i| self.selected[i] || i == first) {
            widgets::set(setter, &p.nodes[i].on, v);
        }
    }

    fn set_shape(&mut self, setter: &ParamSetter, p: &SmootherParams, shape: NodeShape) {
        for i in (0..NODES).filter(|&i| self.selected[i]) {
            widgets::set(setter, &p.nodes[i].shape, shape);
            let v = self.value(&p.nodes[i], i);
            self.live[i] = Some(Live { shape, at: Instant::now(), ..v });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, p: &SmootherParams, shared: &Shared, view: &mut View, tilt: Option<usize>, overlay: Option<Rect>, dt: f32, s: f32) {
        self.expire(p);
        let setter = &gui.param_setter();
        let scale = 18.0 * s;
        let c = Coords { rect: Rect::from_min_max(rect.min + vec2(0.0, scale), rect.max), center: rect.top() + scale + (rect.height() - scale) * 0.46, range: view.range };
        let resp = ui.interact(c.rect, ui.scope_id().with("graph"), Sense::click_and_drag());

        // Nodes as drawn: on screen, with values that follow the mouse
        let nodes: [Option<(Live, Pos2)>; NODES] = std::array::from_fn(|i| {
            self.used(p, i).then(|| {
                let v = self.value(&p.nodes[i], i);
                let y = if v.shape.has_depth() { c.curve_y(v.depth) } else { c.center };
                (v, pos2(c.x(v.freq), y))
            })
        });
        let covered = |at: Pos2| overlay.is_some_and(|o| o.contains(at));
        let near = |at: Pos2| {
            (0..NODES)
                .filter_map(|i| nodes[i].map(|(_, pos)| (i, pos.distance(at))))
                .filter(|(_, d)| *d < 13.0 * s)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|v| v.0)
        };
        let pointer = resp.hover_pos().filter(|at| !covered(*at));
        let hovered = pointer.and_then(near);
        self.input(ui, &resp, setter, p, &c, &nodes, hovered, &near, pointer, s);

        // Listening: the headphones button, or while dragging
        let mods = ui.input(|i| i.modifiers);
        let dragged = match &self.drag {
            Some(Drag::Nodes { starts, .. }) if mods.alt || on(&GLOBAL.listen_on_drag) => self.primary.or(starts.first().map(|v| v.0)),
            _ => None,
        };
        shared.listen.store(dragged.or(self.listening).map_or(-1, |i| i as i32), Ordering::Relaxed);

        // The depth curve, from the values on screen
        let rate = shared.sample_rate.load(Ordering::Relaxed);
        if rate != self.curve_rate {
            self.curve_rate = rate;
            self.curve = DepthCurve::new(rate as f64);
        }
        let now: [Node; NODES] = std::array::from_fn(|i| {
            let n = p.nodes[i].node();
            let v = self.value(&p.nodes[i], i);
            let q = if v.shape.has_slope() { 1.0 } else { v.q };
            Node { on: self.used(p, i) && p.nodes[i].on.value(), freq: v.freq, depth: v.depth, q, shape: v.shape.shape(), slope_db: if v.shape.has_slope() { p.nodes[i].slope.value().db() } else { 12.0 }, ..n }
        });
        self.curve.update(&now);

        self.follow(shared, p, dt);
        self.paint(ui, &c, p, shared, view, tilt, &nodes, hovered, s);
        if let Some(at) = pointer.filter(|_| on(&GLOBAL.frequency_at_cursor)) {
            let text = craft_dsp::units::format_freq(c.hz(at.x) as f64);
            ui.painter().text(at + vec2(12.0, -10.0) * s, Align2::LEFT_BOTTOM, text, FontId::proportional(12.0 * s), theme::TEXT);
        }
        if let Some(Drag::Select { from, .. }) = &self.drag {
            if let Some(at) = ui.input(|i| i.pointer.latest_pos()) {
                let r = Rect::from_two_pos(*from, at).intersect(c.rect);
                ui.painter().rect(r, 2.0, with_alpha(theme::LEAF, 0.15), Stroke::new(1.0, theme::LEAF_TEXT), StrokeKind::Inside);
            }
        }

        // Corner controls, then the node panel on top
        let corner = |x: f32, w: f32| Rect::from_min_size(pos2(c.rect.right() - (x + w) * s, c.rect.top() + 6.0 * s), vec2(w, 20.0) * s);
        let range = widgets::menu_button(ui, corner(6.0, 62.0), "range", &format!("-{:.0} dB", view.range), true, s);
        egui::Popup::menu(&range).show(|ui| {
            for r in RANGES {
                if ui.selectable_label(view.range == r, format!("-{r:.0} dB")).clicked() {
                    view.range = r;
                }
            }
        });
        widgets::with_tip(range, tip("Scale of the reduction below the center line"));
        let spectrum = widgets::button(ui, corner(73.0, 64.0), "spectrum", "Spectrum", view.spectrum, true, theme::LEAF_TEXT, s);
        if widgets::with_tip(spectrum, tip("Show the measured spectrum: filled before, line after the cuts")).clicked() {
            view.spectrum = !view.spectrum;
        }
        if let Some(i) = self.primary {
            self.panel(ui, &c, setter, p, i, s);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn input(&mut self, ui: &Ui, resp: &egui::Response, setter: &ParamSetter, p: &SmootherParams, c: &Coords, nodes: &[Option<(Live, Pos2)>; NODES], hovered: Option<usize>, near: &dyn Fn(Pos2) -> Option<usize>, pointer: Option<Pos2>, s: f32) {
        let (mods, latest, press) = ui.input(|i| (i.modifiers, i.pointer.latest_pos(), i.pointer.press_origin()));

        // Clicks
        if let (true, Some(at)) = (resp.double_clicked(), pointer) {
            match hovered {
                Some(i) => self.toggle_selected(setter, p, i),
                None => {
                    let hz = c.hz(at.x);
                    let shape = if mods.command {
                        NodeShape::BandPass
                    } else if hz < 40.0 {
                        NodeShape::LowCut
                    } else if hz > 13_000.0 {
                        NodeShape::HighCut
                    } else {
                        NodeShape::Bell
                    };
                    self.create(setter, p, shape, hz, c.curve_db(at.y));
                }
            }
        } else if let (true, Some(_)) = (resp.clicked(), pointer) {
            match hovered {
                Some(i) if mods.shift => {
                    self.selected[i] = !self.selected[i];
                    self.primary = if self.selected[i] { Some(i) } else { (0..NODES).find(|&k| self.selected[k]) };
                    self.followed = None;
                }
                Some(i) => self.select_only(i),
                None => {
                    self.selected = [false; NODES];
                    self.primary = None;
                }
            }
        }

        // Menu
        if resp.secondary_clicked() {
            self.menu = (hovered, pointer.unwrap_or(c.rect.center()));
            if let Some(i) = hovered.filter(|&i| !self.selected[i]) {
                self.select_only(i);
            }
        }
        let (node, at) = self.menu;
        resp.context_menu(|ui| match node {
            None => {
                ui.label(egui::RichText::new("New node").color(theme::MUTED));
                for shape in NodeShape::ALL {
                    if ui.button(shape.name()).clicked() {
                        self.create(setter, p, shape, c.hz(at.x), c.curve_db(at.y));
                        ui.close();
                    }
                }
            }
            Some(i) => {
                if ui.button(if p.nodes[i].on.value() { "Turn off" } else { "Turn on" }).clicked() {
                    self.toggle_selected(setter, p, i);
                    ui.close();
                }
                if ui.button("Delete").clicked() {
                    self.delete_selected(setter, p);
                    ui.close();
                }
                ui.separator();
                for shape in NodeShape::ALL {
                    if ui.selectable_label(p.nodes[i].shape.value() == shape, shape.name()).clicked() {
                        self.set_shape(setter, p, shape);
                        ui.close();
                    }
                }
            }
        });

        // Drags
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(from) = press {
                if let Some(i) = near(from) {
                    if !self.selected[i] {
                        self.select_only(i);
                    }
                    self.primary = Some(i);
                    let starts: Vec<_> = (0..NODES).filter(|&k| self.selected[k]).filter_map(|k| nodes[k].map(|v| (k, v.0))).collect();
                    for (k, _) in &starts {
                        let n = &p.nodes[*k];
                        setter.begin_set_parameter(&n.freq);
                        setter.begin_set_parameter(&n.depth);
                        setter.begin_set_parameter(&n.q);
                    }
                    self.drag = Some(Drag::Nodes { starts, moved: Vec2::ZERO, last: from });
                } else {
                    let base = if mods.shift { self.selected } else { [false; NODES] };
                    self.drag = Some(Drag::Select { from, base });
                }
            }
        }
        let ended = !ui.input(|i| i.pointer.primary_down());
        match (&mut self.drag, latest) {
            (Some(Drag::Nodes { starts, moved, last }), Some(at)) => {
                // Vertical movement goes to Q while Ctrl/Cmd is held, so it is tracked per frame
                let d = (at - *last) * if mods.shift { 0.15 } else { 1.0 };
                *last = at;
                moved.x += d.x;
                if !mods.command {
                    moved.y += d.y;
                }
                let ratio = (MAX_FREQ / MIN_FREQ).powf(moved.x / c.rect.width());
                let up = c.curve_db(c.center + moved.y);
                for (k, start) in starts.iter_mut() {
                    let n = &p.nodes[*k];
                    if mods.command && d.y != 0.0 {
                        start.q = (start.q * (-d.y / (55.0 * s)).exp2()).clamp(0.1, 20.0);
                        setter.set_parameter(&n.q, start.q);
                    }
                    let freq = (start.freq * ratio).clamp(MIN_FREQ, MAX_FREQ);
                    let depth = if start.shape.has_depth() { (start.depth + up).clamp(-MAX_NODE_DEPTH, MAX_NODE_DEPTH) } else { start.depth };
                    if d != Vec2::ZERO {
                        setter.set_parameter(&n.freq, freq);
                        setter.set_parameter(&n.depth, depth);
                    }
                    self.live[*k] = Some(Live { freq, depth, q: start.q, shape: start.shape, at: Instant::now() });
                }
            }
            (Some(Drag::Select { from, base }), Some(at)) => {
                let r = Rect::from_two_pos(*from, at);
                self.selected = std::array::from_fn(|i| base[i] || nodes[i].is_some_and(|(_, pos)| r.contains(pos)));
                self.primary = self.primary.filter(|&i| self.selected[i]).or_else(|| (0..NODES).find(|&i| self.selected[i]));
                self.followed = None;
            }
            _ => {}
        }
        if ended {
            if let Some(Drag::Nodes { starts, .. }) = self.drag.take() {
                for (k, _) in starts {
                    let n = &p.nodes[k];
                    setter.end_set_parameter(&n.freq);
                    setter.end_set_parameter(&n.depth);
                    setter.end_set_parameter(&n.q);
                }
            }
        }

        // Wheel on a node: Q or slope; with Ctrl/Cmd (which egui reports as zoom) stereo focus
        if let Some(i) = hovered {
            let (scroll, zoom, raw) = ui.input(|input| {
                // One slope step per notch, not per frame of the smoothed scroll
                let notch = input.events.iter().map(|e| if let egui::Event::MouseWheel { delta, .. } = e { delta.y } else { 0.0 }).sum::<f32>();
                (input.smooth_scroll_delta.y, input.zoom_delta(), notch)
            });
            let n = &p.nodes[i];
            let fine = if mods.shift { 0.2 } else { 1.0 };
            if zoom != 1.0 {
                widgets::set(setter, &n.focus, (n.focus.value() + zoom.ln() * 60.0 * fine).clamp(-100.0, 100.0));
            } else if n.shape.value().has_slope() {
                if raw != 0.0 {
                    let k = n.slope.value().to_index() as i32 + raw.signum() as i32;
                    widgets::set(setter, &n.slope, Slope::from_index(k.clamp(0, Slope::variants().len() as i32 - 1) as usize));
                }
            } else if scroll != 0.0 {
                let v = self.value(n, i);
                let q = (v.q * (scroll * fine / 160.0).exp2()).clamp(0.1, 20.0);
                widgets::set(setter, &n.q, q);
                self.live[i] = Some(Live { q, at: Instant::now(), ..v });
            }
        }
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if !typing && self.primary.is_some() && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
            self.delete_selected(setter, p);
        }
    }

    /// Smooths the published measurements for display.
    fn follow(&mut self, shared: &Shared, p: &SmootherParams, dt: f32) {
        let mix = p.mix.value() / 100.0;
        let a = 1.0 - (-dt / 0.03).exp();
        for (shown, from) in self.cuts.iter_mut().zip(&shared.cut_db) {
            for (v, from) in shown.iter_mut().zip(from) {
                // What the cut amounts to with the dry sound mixed in
                let gain = 1.0 - mix + mix * util::db_to_gain(-from.load(Ordering::Relaxed));
                *v += (-util::gain_to_db(gain) - *v) * a;
            }
        }
        for (b, v) in self.levels.iter_mut().enumerate() {
            let l = shared.level_db[0][b].load(Ordering::Relaxed).max(shared.level_db[1][b].load(Ordering::Relaxed));
            *v = if l > *v { *v + (l - *v) * (dt / 0.02).min(1.0) } else { (*v - 45.0 * dt).max(l) };
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&self, ui: &Ui, c: &Coords, p: &SmootherParams, shared: &Shared, view: &View, tilt: Option<usize>, nodes: &[Option<(Live, Pos2)>; NODES], hovered: Option<usize>, s: f32) {
        let r = c.rect;
        let small = FontId::proportional(11.0 * s);
        for (hz, text) in [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10_000.0, "10k")] {
            ui.painter().text(pos2(c.x(hz), r.top() - 9.0 * s), Align2::CENTER_CENTER, text, small.clone(), theme::MUTED);
        }
        let painter = ui.painter_at(r);
        painter.rect_filled(r, 8.0 * s, theme::PANEL);
        let below = Rect::from_min_max(pos2(r.left(), c.center), r.max);
        painter.rect_filled(below, 0.0, theme::mix(theme::PANEL, theme::LEAF, 0.13));
        let grid = Stroke::new(1.0, with_alpha(theme::BORDER, 0.6));
        for hz in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
            painter.vline(c.x(hz), r.y_range(), grid);
        }
        for k in 1..=3 {
            let cut = view.range * k as f32 / 3.0;
            let y = c.cut_y(cut);
            if k < 3 {
                painter.hline(r.x_range(), y, grid);
            }
            let at = pos2(r.right() - 6.0 * s, if k < 3 { y } else { y - 8.0 * s });
            painter.text(at, Align2::RIGHT_CENTER, format!("-{}", (cut * 10.0).round() / 10.0), small.clone(), theme::MUTED);
        }
        for db in [-12.0, -6.0, 6.0, 12.0] {
            if db > 0.0 {
                painter.hline(r.x_range(), c.curve_y(db), grid);
                painter.text(pos2(r.left() + 6.0 * s, c.curve_y(db)), Align2::LEFT_CENTER, format!("+{db:.0}"), small.clone(), theme::FAINT);
            }
        }

        let line = |f: &dyn Fn(usize) -> f32| -> Vec<Pos2> { (0..BANDS).map(|b| pos2(c.x(band_hz(b)), f(b))).collect() };
        let flat = line(&|_| c.center);

        if view.spectrum {
            let before = line(&|b| c.level_y(self.levels[b]));
            fill(&painter, &before, &line(&|_| r.bottom()), with_alpha(theme::FOREST, 0.08));
            let key = p.sidechain.value() && shared.sidechain_connected.load(Ordering::Relaxed);
            if !key {
                let after = line(&|b| c.level_y(self.levels[b] - self.cuts[0][b].min(self.cuts[1][b])));
                painter.add(Shape::line(after, Stroke::new(1.0 * s, with_alpha(theme::FOREST, 0.35))));
            } else {
                painter.text(r.left_top() + vec2(8.0, 25.0) * s, Align2::LEFT_TOP, "Side chain spectrum", small.clone(), theme::MUTED);
            }
        }

        // Limits: the area cuts can't reach
        let overall = p.overall_limit();
        let limit = |b: usize| self.curve.limit[0][b].min(self.curve.limit[1][b]).min(overall);
        if (0..BANDS).any(|b| limit(b) < view.range) {
            fill(&painter, &line(&|b| c.cut_y(limit(b))), &line(&|_| r.bottom()), with_alpha(theme::FOREST, 0.12));
        }

        // Where a tilt control works
        if let Some(side) = tilt {
            for (a, b) in (0..BANDS - 1).map(|b| (b, b + 1)) {
                let area = Rect::from_min_max(pos2(c.x(band_hz(a)), r.top()), pos2(c.x(band_hz(b)) + 0.5, r.bottom()));
                painter.rect_filled(area, 0.0, with_alpha(theme::LEAF, 0.28 * tilt_weights(band_hz(a))[side]));
            }
        }

        // The cuts: a shade per channel when they differ
        let split = self.cuts[0].iter().zip(&self.cuts[1]).any(|(a, b)| (a - b).abs() > 0.15);
        let held = p.freeze.value() && p.frozen.0.ready.load(Ordering::Relaxed);
        for (ch, color) in [(1, theme::BARK), (0, if held { theme::NODES[5] } else { theme::LEAF })] {
            if ch == 1 && !split {
                continue;
            }
            let cut = line(&|b| c.cut_y(self.cuts[ch][b]));
            fill(&painter, &flat, &cut, with_alpha(color, 0.5));
            painter.add(Shape::line(cut, Stroke::new(1.8 * s, if ch == 1 { color } else { theme::mix(color, theme::FOREST, 0.35) })));
        }
        painter.hline(r.x_range(), c.center, Stroke::new(1.0, with_alpha(theme::FOREST, 0.35)));

        // The selected node's own curve, then the depth curve
        if let Some(i) = self.primary {
            let own = line(&|b| c.curve_y(self.curve.shape(i)[b]).min(r.bottom() + 4.0));
            fill(&painter, &flat, &own, with_alpha(theme::NODES[i], 0.12));
        }
        let differs = self.curve.db[0] != self.curve.db[1];
        for (ch, color) in [(1, theme::BARK), (0, theme::FOREST)] {
            if ch == 1 && !differs {
                continue;
            }
            painter.add(Shape::line(line(&|b| c.curve_y(self.curve.db[ch][b]).min(r.bottom() + 20.0)), Stroke::new(2.4 * s, color)));
        }

        for i in 0..NODES {
            let Some((v, at)) = nodes[i] else { continue };
            let color = theme::NODES[i];
            let enabled = p.nodes[i].on.value();
            let radius = if self.selected[i] || hovered == Some(i) { 9.0 } else { 7.5 } * s;
            if self.selected[i] {
                painter.circle_filled(at, radius + 5.0 * s, with_alpha(color, 0.25));
            }
            if enabled {
                painter.circle_filled(at, radius, color);
                painter.circle_stroke(at, radius, Stroke::new(2.0 * s, theme::PANEL));
            } else {
                painter.circle_filled(at, radius, theme::PANEL);
                painter.circle_stroke(at, radius - s, Stroke::new(2.0 * s, color));
            }
            painter.text(at, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(10.5 * s), if enabled { theme::PANEL } else { color });
            if hovered == Some(i) {
                let mut text = craft_dsp::units::format_freq(v.freq as f64);
                if v.shape.has_depth() {
                    text += &format!("  {:+.1} dB", v.depth);
                }
                let cut = sample(&self.cuts[0], band_at(v.freq)).max(sample(&self.cuts[1], band_at(v.freq)));
                if cut > 0.05 {
                    text += &format!("  cut {cut:.1} dB");
                }
                let above = at.y > r.top() + 34.0 * s;
                let pos = at + vec2(0.0, if above { -16.0 } else { 16.0 } * s);
                let galley = painter.layout_no_wrap(text, FontId::proportional(11.5 * s), theme::CREAM);
                let anchor = if above { Align2::CENTER_BOTTOM } else { Align2::CENTER_TOP };
                let mut area = anchor.anchor_size(pos, galley.size());
                area = area.translate(vec2((r.left() + 6.0 - area.left()).max(0.0) + (r.right() - 6.0 - area.right()).min(0.0), 0.0));
                painter.rect_filled(area.expand2(vec2(6.0, 3.0) * s), 4.0 * s, theme::FOREST);
                painter.galley(area.min, galley, theme::CREAM);
            }
        }
        if nodes.iter().all(Option::is_none) && self.drag.is_none() {
            painter.text(pos2(r.center().x, r.top() + 40.0 * s), Align2::CENTER_CENTER, "Double-click to add a node", FontId::proportional(12.5 * s), theme::FAINT);
        }
        let most = self.cuts.iter().flatten().fold(0.0f32, |m, v| m.max(*v));
        let state = if held { "Frozen, deepest cut" } else { "Deepest cut" };
        painter.text(r.left_top() + vec2(8.0, 8.0) * s, Align2::LEFT_TOP, format!("{state} {most:.1} dB"), FontId::proportional(12.0 * s), theme::MUTED);
        painter.rect_stroke(r, 8.0 * s, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
    }

    fn panel(&mut self, ui: &mut Ui, c: &Coords, setter: &ParamSetter, p: &SmootherParams, i: usize, s: f32) {
        let s = s.min((c.rect.width() - 12.0) / PANEL.x);
        let size = PANEL * s;
        let rect = Rect::from_min_size(pos2(c.rect.center().x - size.x * 0.5, c.rect.bottom() - size.y - 8.0 * s), size);
        // Keeps clicks on the panel from reaching the graph
        ui.interact(rect, ui.scope_id().with("node_panel"), Sense::click_and_drag());
        let color = theme::NODES[i];
        ui.painter().rect(rect, 9.0 * s, theme::BG, Stroke::new(1.5 * s, color), StrokeKind::Inside);
        let n = &p.nodes[i];
        let v = self.value(n, i);
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y) * s, vec2(w, h) * s);

        let badge = at(10.0, 8.0, 22.0, 22.0);
        ui.painter().circle_filled(badge.center(), 11.0 * s, color);
        ui.painter().text(badge.center(), Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(13.0 * s), theme::PANEL);
        let on_button = widgets::button(ui, at(38.0, 8.0, 40.0, 22.0), "node_on", if n.on.value() { "On" } else { "Off" }, n.on.value(), true, theme::LEAF_TEXT, s);
        if widgets::with_tip(on_button, tip("Turn this node's effect on the depth curve on or off")).clicked() {
            self.toggle_selected(setter, p, i);
        }
        let listen = widgets::button(ui, at(10.0, 35.0, 68.0, 22.0), "node_listen", "Listen", self.listening == Some(i), true, theme::BARK, s);
        if widgets::with_tip(listen, tip("Hear this node's range on its own (what is removed there, or the sound itself: see Settings)")).clicked() {
            self.listening = if self.listening == Some(i) { None } else { Some(i) };
        } else if self.listening.is_some() {
            self.listening = Some(i);
        }
        let delete = widgets::button(ui, at(10.0, 62.0, 68.0, 22.0), "node_delete", "Delete", false, true, theme::WARN, s);
        if delete.clicked() {
            self.delete_selected(setter, p);
            return;
        }

        for (k, shape) in NodeShape::ALL.into_iter().enumerate() {
            let cell = at(90.0 + (k % 4) as f32 * 35.0, 14.0 + (k / 4) as f32 * 33.0, 32.0, 30.0);
            let resp = ui.interact(cell, ui.scope_id().with(("shape", k)), Sense::click());
            let on = v.shape == shape;
            let bg = if on { theme::FOREST } else if resp.hovered() { theme::mix(theme::PANEL_HI, theme::LEAF, 0.3) } else { theme::PANEL_HI };
            ui.painter().rect_filled(cell, 5.0 * s, bg);
            shape_icon(ui.painter(), cell.shrink(6.5 * s), shape, Stroke::new(2.0 * s, if on { theme::CREAM } else { theme::TEXT }));
            if resp.clicked() {
                self.set_shape(setter, p, shape);
            }
            if on_tips() {
                resp.on_hover_text(shape.name());
            }
        }

        let knob = |k: usize| at(238.0 + k as f32 * 79.0, 5.0, 76.0, 83.0);
        Knob::new(&n.freq, setter, "Freq").scale(s).show_at(ui, knob(0));
        Knob::new(&n.depth, setter, "Depth").scale(s).bipolar().enabled(v.shape.has_depth()).tip(tip("Raises or lowers how strongly this range is processed")).show_at(ui, knob(1));
        if v.shape.has_slope() {
            Knob::new(&n.slope, setter, "Slope").scale(s).show_at(ui, knob(2));
        } else {
            Knob::new(&n.q, setter, "Q").scale(s).show_at(ui, knob(2));
        }
        Knob::new(&n.focus, setter, "Focus").scale(s).bipolar().tip(tip("Which channel this node applies to: down for left or mid, up for right or side")).show_at(ui, knob(3));
        Knob::new(&n.max_cut, setter, "Max Cut").scale(s).tip(tip("The deepest cut allowed in this node's range")).show_at(ui, knob(4));

        // Several nodes selected: the others move by the same amount
        let values = |n: &NodeParams| [&n.freq, &n.depth, &n.q, &n.focus, &n.max_cut].map(|p| p.unmodulated_normalized_value());
        let now = values(n);
        if self.drag.is_none() && self.live[i].is_none() {
            if let Some((_, old)) = self.followed.filter(|f| f.0 == i) {
                for k in (0..NODES).filter(|&k| k != i && self.selected[k]) {
                    let o = &p.nodes[k];
                    for ((param, new), old) in [&o.freq, &o.depth, &o.q, &o.focus, &o.max_cut].into_iter().zip(now).zip(old) {
                        if (new - old).abs() > 1e-5 {
                            setter.begin_set_parameter(param);
                            setter.set_parameter_normalized(param, (param.unmodulated_normalized_value() + new - old).clamp(0.0, 1.0));
                            setter.end_set_parameter(param);
                        }
                    }
                }
            }
        }
        self.followed = Some((i, now));
    }
}

fn on_tips() -> bool {
    on(&GLOBAL.tooltips)
}

/// A small drawing of what a shape does to the curve.
fn shape_icon(painter: &Painter, r: Rect, shape: NodeShape, stroke: Stroke) {
    let f = |x: f32| -> f32 {
        let step = |x: f32, w: f32| 1.0 / (1.0 + (-x / w).exp());
        match shape {
            NodeShape::LowCut => step(x - 0.3, 0.07),
            NodeShape::HighCut => step(0.7 - x, 0.07),
            NodeShape::LowShelf => 0.25 + 0.6 * step(0.5 - x, 0.07),
            NodeShape::HighShelf => 0.25 + 0.6 * step(x - 0.5, 0.07),
            NodeShape::Bell => 0.15 + 0.8 * (-((x - 0.5) / 0.17).powi(2)).exp(),
            NodeShape::BandPass => step(x - 0.22, 0.05) * step(0.78 - x, 0.05),
            NodeShape::BandReject => 1.0 - (-((x - 0.5) / 0.13).powi(2)).exp(),
            NodeShape::Tilt => 0.1 + 0.8 * x,
        }
    };
    let points = (0..=24)
        .map(|k| {
            let x = k as f32 / 24.0;
            pos2(r.left() + x * r.width(), r.bottom() - f(x) * r.height())
        })
        .collect();
    painter.add(Shape::line(points, stroke));
}
