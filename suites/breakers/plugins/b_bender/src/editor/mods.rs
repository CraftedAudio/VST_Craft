//! The modulator section: the modulator bar (click a modulator to edit it, drag it onto a
//! control to assign it) and the selected modulator's page, with the shape tools (draw, erase,
//! browse) and the shape library.

use super::slots::{mod_knob, set, source_color};
use super::{knob, stepper, COPPER, DIM, INK};
use crate::modulation::{shape_value, SEMITONE_SPAN};
use crate::params::{BBenderParams, Dest, LfoKind, LfoParams, LfoShape, ModSource, DRAW_POINTS, STEPS};
use crate::shapes::{Library, FACTORY_SEQ};
use crate::Shared;
use breakers_kit::{LampButton, Panel};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, DragAndDrop, Id, LayerId, Order, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;

/// Height of the bar and of the page under it (design units).
pub const BAR_H: f32 = 28.0;
pub const PAGE_H: f32 = 228.0;
const HISTORY: usize = 240;
const GRAPH: Color32 = Color32::from_rgb(20, 18, 18);
const PAGE: Color32 = Color32::from_rgb(30, 27, 27);
const FACTORY_CELL: Color32 = Color32::from_rgb(150, 110, 210);
const USER_CELL: Color32 = Color32::from_rgb(90, 150, 240);
const CELLS: usize = 12;

/// The editor's state for the modulator section.
pub struct ModView {
    pub page: usize,
    /// Drawing on the graph is on.
    pub draw: bool,
    /// The library is open over the graph, and whether clicks delete user shapes.
    pub browse: bool,
    pub delete: bool,
    pub lib_page: usize,
    pub library: Library,
    pub status: Option<String>,
    am: VecDeque<f32>,
    pt: VecDeque<f32>,
}

impl Default for ModView {
    fn default() -> Self {
        Self { page: 0, draw: false, browse: false, delete: false, lib_page: 0, library: Library::load(), status: None, am: VecDeque::new(), pt: VecDeque::new() }
    }
}

impl ModView {
    /// Records the AM and PT modulators for their pages.
    pub fn push(&mut self, shared: &Shared) {
        for (h, i) in [(&mut self.am, 2), (&mut self.pt, 3)] {
            h.push_back(shared.mod_values[i].load(Ordering::Relaxed));
            while h.len() > HISTORY {
                h.pop_front();
            }
        }
    }
}

/// The modulator bar. Returns true when the open/close arrow was clicked.
pub fn bar(ui: &mut Ui, panel: &Panel, painter: &Painter, view: &mut ModView, open: bool, y: f32) -> bool {
    panel.text(painter, 24.0, y + BAR_H * 0.5, Align2::LEFT_CENTER, "MODULATORS", panel.font(9.0), DIM);
    panel.text(painter, 112.0, y + BAR_H * 0.5, Align2::LEFT_CENTER, "drag a label onto a control to assign it", panel.font(7.0), DIM);
    let ctx = ui.ctx().clone();
    for (i, src) in ModSource::BAR.into_iter().enumerate() {
        let r = panel.rect(330.0 + i as f32 * 66.0, y + 3.0, 58.0, BAR_H - 6.0);
        let tip = match src {
            ModSource::Am => "AM: follows the voice's level, like an envelope follower. Click to edit, drag onto a control to assign",
            ModSource::Pt => "PT: follows the voice's pitch. Click to edit, drag onto a control to assign",
            _ => "LFO or step sequencer. Click to edit, drag onto a control to assign",
        };
        let resp = ui.allocate_rect(r, Sense::click_and_drag()).on_hover_text(tip);
        let color = source_color(src);
        let sel = open && view.page == i;
        painter.rect_filled(r, CornerRadius::same((r.height() * 0.5) as u8), if sel { color } else { color.gamma_multiply(0.28) });
        painter.text(r.center(), Align2::CENTER_CENTER, src.label(), panel.font(10.5), if sel { Color32::from_gray(15) } else { color });
        if resp.clicked() {
            view.page = i;
            view.browse = false;
        }
        if resp.drag_started() {
            DragAndDrop::set_payload(&ctx, src);
        }
    }
    // The dragged label follows the pointer
    if let (Some(src), Some(pos)) = (DragAndDrop::payload::<ModSource>(&ctx), ctx.pointer_interact_pos()) {
        let fg = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("b_bender_mod_drag")));
        let r = Rect::from_center_size(pos + vec2(0.0, -panel.len(14.0)), vec2(panel.len(44.0), panel.len(20.0)));
        fg.rect_filled(r, CornerRadius::same((r.height() * 0.5) as u8), source_color(*src));
        fg.text(r.center(), Align2::CENTER_CENTER, src.label(), panel.font(10.0), Color32::from_gray(15));
    }
    let r = panel.rect(856.0, y + 4.0, 40.0, BAR_H - 8.0);
    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(if open { "Hide the modulators" } else { "Show the modulators" });
    painter.rect_filled(r, CornerRadius::same(4), Color32::from_rgb(62, 54, 50));
    let c = r.center();
    let s = r.height() * 0.22;
    let pts = if open { vec![pos2(c.x - s, c.y - s * 0.5), pos2(c.x + s, c.y - s * 0.5), pos2(c.x, c.y + s * 0.6)] } else { vec![pos2(c.x - s, c.y + s * 0.5), pos2(c.x + s, c.y + s * 0.5), pos2(c.x, c.y - s * 0.6)] };
    painter.add(Shape::convex_polygon(pts, INK, Stroke::NONE));
    resp.clicked()
}

/// A two-way selector button (design-space rect).
fn choice(ui: &mut Ui, panel: &Panel, painter: &Painter, r: Rect, text: &str, on: bool, color: Color32) -> bool {
    let r = panel.rect(r.min.x, r.min.y, r.width(), r.height());
    let resp = ui.allocate_rect(r, Sense::click());
    painter.rect_filled(r, CornerRadius::same(3), if on { color } else { Color32::from_rgb(58, 52, 50) });
    painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(9.0), if on { Color32::from_gray(15) } else { DIM });
    resp.clicked()
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Draw,
    Erase,
    Browse,
    Save,
    Delete,
}

/// A tool button with its icon. Returns true when clicked.
fn tool(ui: &mut Ui, panel: &Panel, painter: &Painter, y: f32, t: Tool, lit: bool, color: Color32, tip: &str) -> bool {
    let r = panel.rect(18.0, y, 30.0, 26.0);
    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
    painter.rect_filled(r, CornerRadius::same(4), if lit { color.gamma_multiply(0.35) } else if resp.hovered() { Color32::from_rgb(64, 58, 55) } else { Color32::from_rgb(46, 42, 40) });
    let c = r.center();
    let s = r.height() * 0.3;
    let ink = if lit { color } else { INK };
    let stroke = Stroke::new(panel.len(1.6), ink);
    match t {
        Tool::Draw => {
            // A pencil: a slanted body and its point
            painter.line_segment([c + vec2(s, -s), c + vec2(-s * 0.5, s * 0.5)], Stroke::new(panel.len(3.2), ink));
            painter.add(Shape::convex_polygon(vec![c + vec2(-s * 0.5, s * 0.5) + vec2(-1.5, -1.5), c + vec2(-s * 0.5, s * 0.5) + vec2(1.5, 1.5), c + vec2(-s, s)], ink, Stroke::NONE));
        }
        Tool::Erase => {
            let e = Rect::from_center_size(c, vec2(s * 1.8, s * 1.1));
            painter.rect_stroke(e, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.rect_filled(Rect::from_min_max(pos2(e.center().x, e.top()), e.max), CornerRadius::same(2), ink);
        }
        Tool::Browse => {
            let f = Rect::from_center_size(c + vec2(0.0, s * 0.15), vec2(s * 2.0, s * 1.4));
            painter.rect_filled(Rect::from_min_size(f.min - vec2(0.0, s * 0.35), vec2(s * 0.9, s * 0.5)), CornerRadius::same(1), ink);
            painter.rect_filled(f, CornerRadius::same(2), ink);
        }
        Tool::Save => {
            let d = Rect::from_center_size(c, vec2(s * 1.8, s * 1.8));
            painter.rect_filled(d, CornerRadius::same(2), ink);
            painter.rect_filled(Rect::from_center_size(d.center() + vec2(0.0, -s * 0.45), vec2(s * 1.0, s * 0.6)), CornerRadius::ZERO, PAGE);
        }
        Tool::Delete => {
            let b = Rect::from_center_size(c + vec2(0.0, s * 0.2), vec2(s * 1.3, s * 1.5));
            painter.rect_stroke(b, CornerRadius::same(1), stroke, StrokeKind::Middle);
            painter.line_segment([c + vec2(-s, -s * 0.75), c + vec2(s, -s * 0.75)], stroke);
        }
    }
    resp.clicked()
}

fn graph_frame(painter: &Painter, r: Rect, color: Color32) {
    painter.rect_filled(r, CornerRadius::same(4), GRAPH);
    painter.line_segment([pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)], Stroke::new(1.0, Color32::from_gray(48)));
    for i in 1..4 {
        let x = r.left() + r.width() * i as f32 / 4.0;
        painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.0, Color32::from_gray(36)));
    }
    painter.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, color.gamma_multiply(0.4)), StrokeKind::Inside);
}

/// Value (-1..1) to a y position in the graph (with a small margin).
fn y_in(r: Rect, v: f32) -> f32 {
    r.center().y - v.clamp(-1.0, 1.0) * (r.height() * 0.5 - 4.0)
}

fn value_of(r: Rect, y: f32) -> f32 {
    ((r.center().y - y) / (r.height() * 0.5 - 4.0)).clamp(-1.0, 1.0)
}

/// The points of an LFO's current shape (what Draw starts from and Save stores).
fn current_points(l: &LfoParams) -> [f32; DRAW_POINTS] {
    let drawn: [f32; DRAW_POINTS] = std::array::from_fn(|k| l.points[k].point.value());
    let shape = l.shape.value();
    if shape == LfoShape::Drawn {
        return drawn;
    }
    // Random shapes are stored with a fixed pattern
    std::array::from_fn(|k| {
        let u = k as f32 / DRAW_POINTS as f32;
        shape_value(shape, u, [0.6, -0.4], &drawn)
    })
}

fn set_points(setter: &ParamSetter, l: &LfoParams, points: &[f32; DRAW_POINTS]) {
    for (k, v) in points.iter().enumerate() {
        set(setter, &l.points[k].point, *v);
    }
    set(setter, &l.shape, LfoShape::Drawn);
}

/// The selected modulator's page.
pub fn page(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BBenderParams, shared: &Shared, view: &mut ModView, y: f32) {
    let r = panel.rect(12.0, y, 896.0, PAGE_H);
    painter.rect_filled(r, CornerRadius::same((8.0 * panel.scale) as u8), PAGE);
    let src = ModSource::BAR[view.page.min(3)];
    let color = source_color(src);
    let graph = panel.rect(60.0, y + 34.0, 410.0, 160.0);
    let live = |d: Dest| shared.live[d.index()].load(Ordering::Relaxed);
    match src {
        ModSource::M1 | ModSource::M2 => {
            let i = view.page;
            lfo_page(ui, panel, painter, setter, p, shared, view, i, y, graph, color);
            let l = p.lfo(i);
            let [rate, phase, warp, level] = Dest::lfo(i);
            let ky = y + 52.0;
            if l.sync.value() {
                mod_knob(ui, panel, painter, setter, p, rate, &l.note, (560.0, ky), 50.0, &format!("RATE {}", l.note), &[], live(rate));
            } else {
                mod_knob(ui, panel, painter, setter, p, rate, &l.rate, (560.0, ky), 50.0, "RATE", &[], live(rate));
            }
            LampButton::new(&l.sync, setter).lamp(COPPER).text("SYNC").show(ui, panel.rect(594.0, y + 16.0, 38.0, 16.0)).on_hover_text("Rate Sync: the rate in note values from the host's tempo (a cycle, or a step in SEQ). While the host plays, the modulator follows its song position");
            mod_knob(ui, panel, painter, setter, p, warp, &l.warp, (670.0, ky), 50.0, "WARP", &[], live(warp));
            mod_knob(ui, panel, painter, setter, p, phase, &l.phase, (560.0, y + 152.0), 50.0, "PHASE", &[], live(phase));
            knob(ui, panel, painter, setter, &l.smooth, (670.0, y + 152.0), 50.0, "SMOOTH", &[]);
            mod_knob(ui, panel, painter, setter, p, level, &l.level, (800.0, y + 100.0), 64.0, "LEVEL", &["0", "1"], live(level));
        }
        ModSource::Am => {
            panel.text(painter, 60.0, y + 18.0, Align2::LEFT_CENTER, "AM  AMPLITUDE", panel.font(11.0), color);
            panel.text(painter, 190.0, y + 18.0, Align2::LEFT_CENTER, "follows the voice's level, like an envelope follower", panel.font(7.5), DIM);
            history_graph(painter, graph, &view.am, color, true);
            mod_knob(ui, panel, painter, setter, p, Dest::AmAttack, &p.am_attack, (560.0, y + 52.0), 50.0, "ATTACK", &[], live(Dest::AmAttack));
            mod_knob(ui, panel, painter, setter, p, Dest::AmRelease, &p.am_release, (670.0, y + 52.0), 50.0, "RELEASE", &[], live(Dest::AmRelease));
            mod_knob(ui, panel, painter, setter, p, Dest::AmLevel, &p.am_level, (800.0, y + 100.0), 64.0, "LEVEL", &["0", "2"], live(Dest::AmLevel));
        }
        _ => {
            panel.text(painter, 60.0, y + 18.0, Align2::LEFT_CENTER, "PT  PITCH", panel.font(11.0), color);
            panel.text(painter, 160.0, y + 18.0, Align2::LEFT_CENTER, "follows the voice's pitch: C3 is 0, two octaves either way full scale", panel.font(7.5), DIM);
            history_graph(painter, graph, &view.pt, color, false);
            knob(ui, panel, painter, setter, &p.pt_smooth, (560.0, y + 52.0), 50.0, "SMOOTH", &[]);
            knob(ui, panel, painter, setter, &p.pt_offset, (670.0, y + 52.0), 50.0, "OFFSET", &["-1", "+1"]);
            mod_knob(ui, panel, painter, setter, p, Dest::PtLevel, &p.pt_level, (800.0, y + 100.0), 64.0, "LEVEL", &["0", "2"], live(Dest::PtLevel));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lfo_page(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BBenderParams, shared: &Shared, view: &mut ModView, i: usize, y: f32, graph: Rect, color: Color32) {
    let l = p.lfo(i);
    let seq = l.kind.value() == LfoKind::Seq;
    if choice(ui, panel, painter, Rect::from_min_size(pos2(60.0, y + 8.0), vec2(56.0, 20.0)), "LFO", !seq, color) {
        set(setter, &l.kind, LfoKind::Lfo);
    }
    if choice(ui, panel, painter, Rect::from_min_size(pos2(120.0, y + 8.0), vec2(56.0, 20.0)), "SEQ", seq, color) {
        set(setter, &l.kind, LfoKind::Seq);
    }
    panel.text(painter, 190.0, y + 18.0, Align2::LEFT_CENTER, ModSource::BAR[i].label(), panel.font(12.0), color);
    panel.text(painter, 218.0, y + 18.0, Align2::LEFT_CENTER, if seq { "Rate is the time of one step" } else { "Rate is the time of one cycle" }, panel.font(7.5), DIM);

    // Tools
    if tool(ui, panel, painter, y + 34.0, Tool::Draw, view.draw, color, "Draw: draw a shape on the graph with the mouse") {
        view.draw = !view.draw;
        view.browse = false;
    }
    if tool(ui, panel, painter, y + 64.0, Tool::Erase, false, color, "Erase: reset the shape to none (every step to 0 in SEQ)") {
        if seq {
            for s in &l.seq {
                set(setter, &s.step, 0);
            }
        } else {
            set(setter, &l.shape, LfoShape::None);
        }
    }
    if tool(ui, panel, painter, y + 94.0, Tool::Browse, view.browse, color, "Browse: the library of factory and saved shapes") {
        view.browse = !view.browse;
        view.delete = false;
        view.draw = false;
    }
    if view.browse {
        if tool(ui, panel, painter, y + 132.0, Tool::Save, false, color, "Save: add the current shape to the library") {
            if seq {
                let values: [i32; STEPS] = std::array::from_fn(|k| l.seq[k].step.value());
                view.library.add_seq(l.steps.value() as usize, &values);
            } else {
                view.library.add_lfo(&current_points(l));
            }
            view.status = view.library.save().err();
        }
        if tool(ui, panel, painter, y + 162.0, Tool::Delete, view.delete, Color32::from_rgb(255, 90, 70), "Delete: click this, then a saved (blue) shape to remove it. Factory shapes can't be deleted") {
            view.delete = !view.delete;
        }
    }

    if view.browse {
        browser(ui, panel, painter, setter, l, view, seq, graph);
    } else {
        shape_graph(ui, panel, painter, setter, l, shared, view, i, seq, graph, color);
    }

    // Under the graph
    let gy = y + 200.0;
    if seq {
        panel.text(painter, 60.0, gy + 9.0, Align2::LEFT_CENTER, "STEPS", panel.font(7.0), DIM);
        stepper(ui, panel, setter, &l.steps, Rect::from_min_size(pos2(92.0, gy), vec2(90.0, 18.0)), &l.steps.to_string());
    } else {
        panel.text(painter, 60.0, gy + 9.0, Align2::LEFT_CENTER, &format!("SHAPE  {}", l.shape), panel.font(7.5), DIM);
    }
    panel.text(painter, 270.0, gy + 9.0, Align2::LEFT_CENTER, "TRIGGER", panel.font(7.0), DIM);
    stepper(ui, panel, setter, &l.trigger, Rect::from_min_size(pos2(316.0, gy), vec2(110.0, 18.0)), &l.trigger.to_string());
    if let Some(msg) = &view.status {
        panel.text(painter, 60.0, gy + 22.0, Align2::LEFT_CENTER, &format!("Couldn't save the library: {msg}"), panel.font(7.0), Color32::from_rgb(255, 120, 90));
    }
}

#[allow(clippy::too_many_arguments)]
fn shape_graph(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, l: &LfoParams, shared: &Shared, view: &ModView, i: usize, seq: bool, graph: Rect, color: Color32) {
    graph_frame(painter, graph, color);
    let settings = crate::lfo_settings(l);
    let tip = if seq { "Drag a step up or down (whole semitones, -24 to +24)" } else if view.draw { "Draw the shape" } else { "Turn on Draw (the pencil) to draw a shape" };
    let resp = ui.allocate_rect(graph, Sense::click_and_drag()).on_hover_text(tip);
    if seq {
        let steps = settings.steps;
        let w = graph.width() / steps as f32;
        for k in 0..steps {
            let v = settings.seq[k] / 24.0;
            let x = graph.left() + k as f32 * w;
            let bar = Rect::from_two_pos(pos2(x + 2.0, graph.center().y), pos2(x + w - 2.0, y_in(graph, v)));
            painter.rect_filled(bar, CornerRadius::same(2), color.gamma_multiply(0.7));
            if settings.seq[k] != 0.0 {
                painter.text(pos2(x + w * 0.5, if v > 0.0 { bar.top() - 7.0 } else { bar.bottom() + 7.0 }), Align2::CENTER_CENTER, format!("{:+}", settings.seq[k] as i32), panel.font(7.5), INK);
            }
        }
        if resp.is_pointer_button_down_on() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let k = (((pos.x - graph.left()) / w).max(0.0) as usize).min(steps - 1);
                let v = (value_of(graph, pos.y) * 24.0).round() as i32;
                if l.seq[k].step.value() != v {
                    set(setter, &l.seq[k].step, v);
                }
            }
        }
        painter.text(pos2(graph.right() - 4.0, graph.top() + 8.0), Align2::RIGHT_CENTER, "+24", panel.font(6.5), DIM);
        painter.text(pos2(graph.right() - 4.0, graph.bottom() - 8.0), Align2::RIGHT_CENTER, "-24", panel.font(6.5), DIM);
    } else {
        let pts: Vec<Pos2> = (0..=160)
            .map(|k| {
                let u = k as f32 / 160.0;
                let cyc = (u * 4.0) as usize;
                let rand = [[0.6, -0.4], [-0.4, 0.9], [0.9, -0.8], [-0.8, 0.3]][cyc.min(3)];
                let v = match settings.shape {
                    LfoShape::SampleHold | LfoShape::SmoothRandom => settings.value_at((u * 4.0).fract(), rand),
                    _ => settings.value_at(u, [0.0; 2]),
                };
                pos2(graph.left() + u * graph.width(), y_in(graph, v))
            })
            .collect();
        let fill: Vec<Pos2> = pts.clone();
        for w in fill.windows(2) {
            let mid = graph.center().y;
            painter.add(Shape::convex_polygon(vec![w[0], w[1], pos2(w[1].x, mid), pos2(w[0].x, mid)], color.gamma_multiply(0.12), Stroke::NONE));
        }
        painter.add(Shape::line(pts, Stroke::new(panel.len(2.0), color)));
        if view.draw && resp.is_pointer_button_down_on() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                // Drawing turns the shape into a drawn one, starting from what was there
                if l.shape.value() != LfoShape::Drawn {
                    set_points(setter, l, &current_points(l));
                }
                let k = (((pos.x - graph.left()) / graph.width() * DRAW_POINTS as f32).max(0.0) as usize).min(DRAW_POINTS - 1);
                let v = value_of(graph, pos.y);
                if (l.points[k].point.value() - v).abs() > 1e-3 {
                    set(setter, &l.points[k].point, v);
                }
            }
        }
        painter.text(pos2(graph.right() - 4.0, graph.top() + 8.0), Align2::RIGHT_CENTER, "1", panel.font(6.5), DIM);
        painter.text(pos2(graph.right() - 4.0, graph.bottom() - 8.0), Align2::RIGHT_CENTER, "-1", panel.font(6.5), DIM);
    }
    // The playhead
    let u = shared.lfo_pos[i].load(Ordering::Relaxed).clamp(0.0, 1.0);
    let x = graph.left() + u * graph.width();
    painter.line_segment([pos2(x, graph.top()), pos2(x, graph.bottom())], Stroke::new(1.5, Color32::WHITE));
    let v = shared.mod_values[i].load(Ordering::Relaxed) / settings.level.max(1e-3);
    let v = if seq { v * SEMITONE_SPAN / 24.0 } else { v };
    painter.circle_filled(pos2(x, y_in(graph, v)), panel.len(3.0), Color32::WHITE);
}

/// The shape library over the graph: factory shapes (violet) and saved ones (blue).
#[allow(clippy::too_many_arguments)]
fn browser(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, l: &LfoParams, view: &mut ModView, seq: bool, graph: Rect) {
    painter.rect_filled(graph, CornerRadius::same(4), GRAPH);
    let factory = if seq { FACTORY_SEQ.len() } else { LfoShape::LIBRARY.len() };
    let user = if seq { view.library.seq.len() } else { view.library.lfo.len() };
    let total = factory + user;
    let pages = total.div_ceil(CELLS).max(1);
    view.lib_page = view.lib_page.min(pages - 1);
    let (cols, rows) = (6, 2);
    let pad = panel.len(4.0);
    let cw = (graph.width() - pad * (cols as f32 + 1.0)) / cols as f32;
    let ch = (graph.height() - panel.len(18.0) - pad * (rows as f32 + 1.0)) / rows as f32;
    let mut remove = None;
    for slot in 0..CELLS {
        let idx = view.lib_page * CELLS + slot;
        if idx >= total {
            break;
        }
        let (cx, cy) = (slot % cols, slot / cols);
        let cell = Rect::from_min_size(pos2(graph.left() + pad + cx as f32 * (cw + pad), graph.top() + pad + cy as f32 * (ch + pad)), vec2(cw, ch));
        let is_user = idx >= factory;
        let tint = if is_user { USER_CELL } else { FACTORY_CELL };
        let resp = ui.allocate_rect(cell, Sense::click());
        let hot = resp.hovered();
        painter.rect_filled(cell, CornerRadius::same(3), tint.gamma_multiply(if hot { 0.32 } else { 0.18 }));
        if view.delete && is_user && hot {
            painter.rect_stroke(cell, CornerRadius::same(3), Stroke::new(1.5, Color32::from_rgb(255, 90, 70)), StrokeKind::Inside);
        }
        let thumb = Rect::from_min_max(cell.min + vec2(4.0, 4.0), pos2(cell.right() - 4.0, cell.bottom() - panel.len(12.0)));
        let name;
        if seq {
            let (steps, values): (usize, [i32; STEPS]) = if is_user {
                let u = &view.library.seq[idx - factory];
                (u.steps.clamp(2, STEPS), u.values())
            } else {
                let f = &FACTORY_SEQ[idx];
                (f.steps, f.values.map(|v| v as i32))
            };
            name = if is_user { view.library.seq[idx - factory].name.clone() } else { FACTORY_SEQ[idx].name.to_owned() };
            let w = thumb.width() / steps as f32;
            for (k, v) in values.iter().take(steps).enumerate() {
                let x = thumb.left() + k as f32 * w;
                let top = thumb.center().y - *v as f32 / 24.0 * thumb.height() * 0.5;
                painter.rect_filled(Rect::from_two_pos(pos2(x + 1.0, thumb.center().y), pos2(x + w - 1.0, top)), CornerRadius::ZERO, tint);
            }
            if resp.clicked() {
                if view.delete {
                    if is_user {
                        remove = Some(idx - factory);
                    }
                } else {
                    set(setter, &l.steps, steps as i32);
                    for (k, v) in values.iter().enumerate() {
                        set(setter, &l.seq[k].step, *v);
                    }
                }
            }
        } else {
            let points = if is_user { view.library.lfo[idx - factory].points() } else { [0.0; DRAW_POINTS] };
            let shape = if is_user { LfoShape::Drawn } else { LfoShape::LIBRARY[idx] };
            name = if is_user { view.library.lfo[idx - factory].name.clone() } else { shape.name().to_owned() };
            let pts: Vec<Pos2> = (0..=40)
                .map(|k| {
                    let u = k as f32 / 40.0;
                    // Random shapes show a few cycles, each with its own values
                    let v = match shape {
                        LfoShape::SampleHold | LfoShape::SmoothRandom => {
                            let rand = [[0.6, -0.4], [-0.4, 0.9], [0.9, -0.8], [-0.8, 0.3]][((u * 4.0) as usize).min(3)];
                            shape_value(shape, (u * 4.0).fract(), rand, &points)
                        }
                        _ => shape_value(shape, u, [0.0; 2], &points),
                    };
                    pos2(thumb.left() + u * thumb.width(), thumb.center().y - v * thumb.height() * 0.45)
                })
                .collect();
            painter.add(Shape::line(pts, Stroke::new(1.5, tint)));
            if resp.clicked() {
                if view.delete {
                    if is_user {
                        remove = Some(idx - factory);
                    }
                } else if is_user {
                    set_points(setter, l, &points);
                } else {
                    set(setter, &l.shape, shape);
                }
            }
        }
        painter.text(pos2(cell.center().x, cell.bottom() - panel.len(6.0)), Align2::CENTER_CENTER, name, panel.font(6.5), INK);
    }
    if let Some(k) = remove {
        if seq {
            view.library.seq.remove(k);
        } else {
            view.library.lfo.remove(k);
        }
        view.status = view.library.save().err();
    }
    // Pages
    let foot = graph.bottom() - panel.len(9.0);
    painter.text(pos2(graph.left() + pad, foot), Align2::LEFT_CENTER, if view.delete { "click a saved shape to delete it" } else { "click a shape to load it" }, panel.font(6.5), DIM);
    if pages > 1 {
        painter.text(pos2(graph.center().x, foot), Align2::CENTER_CENTER, format!("{} / {}", view.lib_page + 1, pages), panel.font(7.0), INK);
        for (dx, step) in [(-30.0, -1i32), (30.0, 1)] {
            let r = Rect::from_center_size(pos2(graph.center().x + panel.len(dx), foot), vec2(panel.len(16.0), panel.len(14.0)));
            let resp = ui.allocate_rect(r, Sense::click());
            painter.text(r.center(), Align2::CENTER_CENTER, if step < 0 { "<" } else { ">" }, panel.font(9.0), if resp.hovered() { COPPER } else { INK });
            if resp.clicked() {
                view.lib_page = (view.lib_page as i32 + step).clamp(0, pages as i32 - 1) as usize;
            }
        }
    }
}

fn history_graph(painter: &Painter, graph: Rect, h: &VecDeque<f32>, color: Color32, unipolar: bool) {
    graph_frame(painter, graph, color);
    if h.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = h
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let x = graph.left() + k as f32 / (HISTORY - 1) as f32 * graph.width();
            let y = if unipolar { graph.bottom() - 4.0 - (v / 2.0).clamp(0.0, 1.0) * (graph.height() - 8.0) } else { y_in(graph, *v) };
            pos2(x, y)
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(2.0, color)));
}
