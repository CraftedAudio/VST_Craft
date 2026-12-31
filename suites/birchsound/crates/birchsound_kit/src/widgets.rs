//! The birchsound widget set. Every widget is drawn into a rectangle the editor lays out, with a
//! scale factor, so editors can scale freely with the window.
//!
//! Parameter controls all work the same way: drag up/down to change (Shift for fine steps),
//! mouse wheel to nudge, double-click to type a value, Ctrl/Cmd+click to reset to the default.

use crate::theme::{self, mix, with_alpha};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::prelude::*;
use std::f32::consts::PI;

const START: f32 = PI * 0.75;
const SWEEP: f32 = PI * 1.5;

/// Sets a parameter as one complete gesture.
pub fn set<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

/// Drag, wheel, reset and text entry for a control bound to one parameter. `pixels` is the
/// vertical drag distance for the full range.
pub fn drag_param<P: Param>(ui: &mut Ui, response: &Response, setter: &ParamSetter, p: &P, pixels: f32) {
    let id = response.id.with("drag_start");
    let mods = ui.input(|i| i.modifiers);
    if response.drag_started() {
        setter.begin_set_parameter(p);
        ui.data_mut(|d| d.insert_temp(id, (p.unmodulated_normalized_value(), 0.0f32)));
    }
    if response.dragged() {
        if let Some((start, mut acc)) = ui.data(|d| d.get_temp::<(f32, f32)>(id)) {
            let speed = if mods.shift { 0.12 } else { 1.0 };
            acc += -response.drag_delta().y / pixels.max(1.0) * speed;
            setter.set_parameter_normalized(p, (start + acc).clamp(0.0, 1.0));
            ui.data_mut(|d| d.insert_temp(id, (start, acc)));
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(p);
    }
    if response.clicked() && (mods.command || mods.alt) {
        set(setter, p, p.default_plain_value());
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            let step = scroll.signum() * if mods.shift { 0.002 } else { 0.012 };
            let v = (p.unmodulated_normalized_value() + step).clamp(0.0, 1.0);
            setter.begin_set_parameter(p);
            setter.set_parameter_normalized(p, v);
            setter.end_set_parameter(p);
        }
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(response.rect));
    craft_gui::knob::value_entry(&mut child, response, &[p], setter);
}

fn arc(center: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let steps = (((a1 - a0) / SWEEP) * 56.0).ceil().max(2.0) as usize;
    (0..=steps).map(|i| center + r * Vec2::angled(a0 + (a1 - a0) * i as f32 / steps as f32)).collect()
}

/// A rotary knob with its label above and its value below, drawn into a given rectangle: a
/// forest-green cap with a birch pointer inside a leaf-green value arc.
pub struct Knob<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    label: &'a str,
    scale: f32,
    hero: bool,
    origin: Option<f32>,
    enabled: bool,
    tip: Option<&'a str>,
}

impl<'a, P: Param> Knob<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>, label: &'a str) -> Self {
        Self { param, setter, label, scale: 1.0, hero: false, origin: None, enabled: true, tip: None }
    }

    pub fn scale(mut self, s: f32) -> Self {
        self.scale = s;
        self
    }

    /// The large knob style (thicker arc, larger label and value).
    pub fn hero(mut self) -> Self {
        self.hero = true;
        self
    }

    /// The value arc starts from the middle of the range.
    pub fn bipolar(mut self) -> Self {
        self.origin = Some(0.5);
        self
    }

    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }

    pub fn tip(mut self, tip: Option<&'a str>) -> Self {
        self.tip = tip;
        self
    }

    pub fn show_at(self, ui: &mut Ui, rect: Rect) -> Response {
        let s = self.scale;
        let (label_font, value_font) = if self.hero { (15.0 * s, 15.0 * s) } else { (12.5 * s, 12.0 * s) };
        let label_h = label_font * 1.45;
        let value_h = value_font * 1.5;
        let body = Rect::from_min_max(pos2(rect.left(), rect.top() + label_h), pos2(rect.right(), rect.bottom() - value_h));
        let d = body.width().min(body.height());
        let center = body.center();
        let r = d / 2.0;
        let sense = if self.enabled { Sense::click_and_drag() } else { Sense::hover() };
        let response = ui.interact(Rect::from_center_size(center, vec2(d, d)), ui.scope_id().with(("bs_knob", self.param.name())), sense);
        if self.enabled {
            drag_param(ui, &response, self.setter, self.param, if self.hero { 260.0 } else { 200.0 });
        }
        let active = self.enabled && (response.hovered() || response.dragged());
        let painter = ui.painter();
        let arc_w = if self.hero { 9.0 * s } else { 4.5 * s };
        let track_r = r - arc_w * 0.5 - 1.0;
        painter.add(Shape::line(arc(center, track_r, START, START + SWEEP), Stroke::new(arc_w, theme::TRACK)));
        let from = START + SWEEP * self.origin.unwrap_or(0.0);
        let to = START + self.param.unmodulated_normalized_value() * SWEEP;
        if (to - from).abs() > 1e-3 {
            let color = if self.enabled { theme::LEAF } else { theme::FAINT };
            painter.add(Shape::line(arc(center, track_r, from, to), Stroke::new(arc_w, color)));
        }
        let body_r = track_r - arc_w * 0.5 - (if self.hero { 5.0 } else { 3.0 }) * s;
        let cap = if !self.enabled {
            theme::FAINT
        } else if active {
            mix(theme::FOREST, theme::LEAF, 0.18)
        } else {
            theme::FOREST
        };
        painter.circle_filled(center + vec2(0.0, 1.5 * s), body_r + 0.5 * s, with_alpha(theme::FOREST, 0.18));
        painter.circle_filled(center, body_r, cap);
        let dir = Vec2::angled(to);
        painter.line_segment([center + dir * body_r * 0.45, center + dir * body_r * 0.88], Stroke::new((if self.hero { 4.0 } else { 2.4 }) * s, theme::CREAM));
        let text = if self.enabled { theme::TEXT } else { theme::FAINT };
        painter.text(pos2(rect.center().x, rect.top() + label_h * 0.5), Align2::CENTER_CENTER, self.label, FontId::proportional(label_font), text);
        painter.text(pos2(rect.center().x, rect.bottom() - value_h * 0.5), Align2::CENTER_CENTER, self.param.to_string(), FontId::proportional(value_font), if active { theme::TEXT } else { theme::MUTED });
        with_tip(response, self.tip)
    }
}

pub fn with_tip(response: Response, tip: Option<&str>) -> Response {
    match tip {
        Some(t) => response.on_hover_text(t),
        None => response,
    }
}

/// A value in a box, changed like a knob. `bar` also shows the value as a fill, from the middle
/// when `bipolar`.
#[allow(clippy::too_many_arguments)]
pub fn field<P: Param>(ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &P, enabled: bool, bipolar: bool, tip: Option<&str>, s: f32) -> Response {
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let resp = ui.interact(rect, ui.scope_id().with(("bs_field", p.name())), sense);
    if enabled {
        drag_param(ui, &resp, setter, p, 200.0);
    }
    let rounding = CornerRadius::same((5.0 * s) as u8);
    let painter = ui.painter();
    let hot = enabled && (resp.hovered() || resp.dragged());
    painter.rect_filled(rect, rounding, if hot { mix(theme::PANEL, theme::LEAF, 0.12) } else { theme::PANEL });
    let v = p.unmodulated_normalized_value();
    let (a, b) = if bipolar { (0.5f32.min(v), 0.5f32.max(v)) } else { (0.0, v) };
    if enabled && b - a > 1e-3 {
        let fill = Rect::from_min_max(pos2(rect.left() + a * rect.width(), rect.bottom() - 3.0 * s), pos2(rect.left() + b * rect.width(), rect.bottom()));
        painter.rect_filled(fill, CornerRadius::same(1), theme::LEAF);
    }
    painter.rect_stroke(rect, rounding, Stroke::new(1.0, if hot { theme::LEAF } else { theme::BORDER }), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, p.to_string(), FontId::proportional(12.0 * s), if enabled { theme::TEXT } else { theme::FAINT });
    with_tip(resp, tip)
}

/// A heading between two rules, like a ring on a birch trunk.
pub fn heading(ui: &Ui, rect: Rect, text: &str, s: f32) {
    let painter = ui.painter();
    let t = painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.5 * s), theme::LEAF_TEXT);
    let stroke = Stroke::new(1.5 * s, theme::with_alpha(theme::LEAF_TEXT, 0.5));
    painter.hline(rect.left()..=t.left() - 5.0 * s, rect.center().y, stroke);
    painter.hline(t.right() + 5.0 * s..=rect.right(), rect.center().y, stroke);
}

pub fn label(ui: &Ui, at: Pos2, align: Align2, text: &str, size: f32, color: Color32) {
    ui.painter().text(at, align, text, FontId::proportional(size), color);
}

/// A row of choices; returns the index clicked, if it differs from `selected`.
pub fn segmented(ui: &mut Ui, rect: Rect, id: &str, labels: &[&str], tips: Option<&[&str]>, selected: usize, s: f32) -> Option<usize> {
    let w = rect.width() / labels.len().max(1) as f32;
    let mut clicked = None;
    let rounding = CornerRadius::same((rect.height() / 2.0) as u8);
    ui.painter().rect_filled(rect, rounding, theme::PANEL_HI);
    ui.painter().rect_stroke(rect, rounding, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
    for (i, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w, rect.height())).shrink(2.0 * s);
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        let resp = with_tip(resp, tips.and_then(|t| t.get(i).copied()));
        let on = i == selected;
        let painter = ui.painter();
        if on {
            painter.rect_filled(r, rounding, theme::FOREST);
        } else if resp.hovered() {
            painter.rect_filled(r, rounding, with_alpha(theme::LEAF, 0.25));
        }
        painter.text(r.center(), Align2::CENTER_CENTER, *label, FontId::proportional(13.0 * s), if on { theme::CREAM } else { theme::TEXT });
        if resp.clicked() && !on {
            clicked = Some(i);
        }
    }
    clicked
}

/// A text button; `on` fills it with `color`.
#[allow(clippy::too_many_arguments)]
pub fn button(ui: &mut Ui, rect: Rect, id: &str, text: &str, on: bool, enabled: bool, color: Color32, s: f32) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("bs_button", id)), if enabled { Sense::click() } else { Sense::hover() });
    let rounding = CornerRadius::same((6.0 * s) as u8);
    let fill = if on {
        color
    } else if enabled && resp.hovered() {
        mix(theme::PANEL_HI, theme::LEAF, 0.25)
    } else {
        theme::PANEL_HI
    };
    let painter = ui.painter();
    painter.rect_filled(rect, rounding, fill);
    painter.rect_stroke(rect, rounding, Stroke::new(1.0, if on { color } else { theme::BORDER }), StrokeKind::Inside);
    let ink = if !enabled {
        theme::FAINT
    } else if on {
        theme::CREAM
    } else {
        theme::TEXT
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0 * s), ink);
    resp
}

/// A button that opens a menu, with a small arrow after its text.
pub fn menu_button(ui: &mut Ui, rect: Rect, id: &str, text: &str, enabled: bool, s: f32) -> Response {
    let resp = button(ui, rect, id, "", false, enabled, theme::FOREST, s);
    let ink = if enabled { theme::TEXT } else { theme::FAINT };
    let painter = ui.painter();
    painter.text(rect.center() - vec2(6.0 * s, 0.0), Align2::CENTER_CENTER, text, FontId::proportional(12.0 * s), ink);
    let c = pos2(rect.right() - 11.0 * s, rect.center().y);
    let arrow = [vec2(-3.5, -2.0), vec2(3.5, -2.0), vec2(0.0, 2.5)].map(|v| c + v * s);
    painter.add(Shape::convex_polygon(arrow.to_vec(), ink, Stroke::NONE));
    resp
}

/// A button bound to a switch parameter.
#[allow(clippy::too_many_arguments)]
pub fn toggle(ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &BoolParam, text: &str, enabled: bool, color: Color32, tip: Option<&str>, s: f32) -> bool {
    let resp = with_tip(button(ui, rect, p.name(), text, p.value(), enabled, color, s), tip);
    if resp.clicked() {
        set(setter, p, !p.value());
    }
    resp.clicked()
}

/// A small padlock that is closed when `locked`.
pub fn lock(ui: &mut Ui, rect: Rect, id: &str, locked: &mut bool, tip: Option<&str>, s: f32) {
    let resp = with_tip(ui.interact(rect, ui.scope_id().with(id), Sense::click()), tip);
    if resp.clicked() {
        *locked = !*locked;
    }
    let ink = if *locked { theme::LEAF_TEXT } else if resp.hovered() { theme::MUTED } else { theme::FAINT };
    let c = rect.center() + vec2(0.0, 2.0 * s);
    let painter = ui.painter();
    painter.rect_filled(Rect::from_center_size(c + vec2(0.0, 2.0 * s), vec2(10.0, 7.5) * s), 1.5 * s, ink);
    let dx = if *locked { 0.0 } else { 3.5 * s };
    let bow: Vec<Pos2> = (0..=10)
        .map(|i| {
            let a = PI * (1.0 + i as f32 / 10.0);
            c + vec2(dx, -2.0 * s) + vec2(a.cos() * 3.2, a.sin() * 4.2) * s
        })
        .collect();
    painter.add(Shape::line(bow, Stroke::new(1.6 * s, ink)));
}

/// Fills between two lines that share their x positions.
pub fn fill(painter: &Painter, a: &[Pos2], b: &[Pos2], color: Color32) {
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
