//! The Folkvang widget set. Every widget is drawn into a rectangle the editor lays out, with a
//! palette and a scale factor, so editors can scale freely with the window.
//!
//! Parameter controls all work the same way: drag up/down to change (Shift for fine steps),
//! mouse wheel to nudge, double-click to type a value, Ctrl/Cmd+click to reset to the default.

use crate::theme::{mix, with_alpha, Palette};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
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
    if response.clicked() && mods.command {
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

/// A rotary knob with its label above and its value below, drawn into a given rectangle.
pub struct Knob<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    label: &'a str,
    pal: &'a Palette,
    color: Color32,
    scale: f32,
    hero: bool,
    origin: Option<f32>,
    enabled: bool,
    tip: Option<&'a str>,
}

impl<'a, P: Param> Knob<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>, label: &'a str, pal: &'a Palette) -> Self {
        Self { param, setter, label, pal, color: pal.accent, scale: 1.0, hero: false, origin: None, enabled: true, tip: None }
    }

    pub fn color(mut self, c: Color32) -> Self {
        self.color = c;
        self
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
    pub fn bipolar(self) -> Self {
        self.bipolar_at(0.5)
    }

    /// The value arc starts from `origin` (a normalized position), e.g. 0 dB on an uneven range.
    pub fn bipolar_at(mut self, origin: f32) -> Self {
        self.origin = Some(origin.clamp(0.0, 1.0));
        self
    }

    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    pub fn show_at(self, ui: &mut Ui, rect: Rect) -> Response {
        let s = self.scale;
        let p = self.pal;
        let (label_font, value_font) = if self.hero { (15.0 * s, 14.0 * s) } else { (12.0 * s, 12.0 * s) };
        let label_h = label_font * 1.45;
        let value_h = value_font * 1.5;
        let body = Rect::from_min_max(pos2(rect.left(), rect.top() + label_h), pos2(rect.right(), rect.bottom() - value_h));
        let d = body.width().min(body.height());
        let center = body.center();
        let r = d / 2.0;
        let knob_rect = Rect::from_center_size(center, vec2(d, d));
        let response = ui.interact(knob_rect, ui.scope_id().with(("fv_knob", self.param.name())), if self.enabled { Sense::click_and_drag() } else { Sense::hover() });
        if self.enabled {
            drag_param(ui, &response, self.setter, self.param, if self.hero { 260.0 } else { 200.0 });
        }
        let active = self.enabled && (response.hovered() || response.dragged());
        let color = if self.enabled { self.color } else { p.faint };
        let norm = self.param.unmodulated_normalized_value();
        let painter = ui.painter();

        // Track, value arc and body
        let arc_w = if self.hero { 9.0 * s } else { 4.5 * s };
        let track_r = r - arc_w * 0.5 - 1.0;
        painter.add(Shape::line(arc(center, track_r, START, START + SWEEP), Stroke::new(arc_w, p.track)));
        let from = START + SWEEP * self.origin.unwrap_or(0.0);
        let to = START + norm * SWEEP;
        if (to - from).abs() > 1e-3 {
            painter.add(Shape::line(arc(center, track_r, from, to), Stroke::new(arc_w, color)));
        }
        let body_r = track_r - arc_w * 0.5 - (if self.hero { 7.0 } else { 3.5 }) * s;
        let fill = if active { mix(p.panel_hi, color, 0.10) } else { p.panel_hi };
        painter.circle_filled(center, body_r, fill);
        painter.circle_stroke(center, body_r, Stroke::new(1.0, if active { with_alpha(color, 0.8) } else { p.border }));
        if self.hero {
            // Faint rings inside the hero knob, like a tail fading out
            for k in 1..4 {
                let rr = body_r * (1.0 - k as f32 * 0.2);
                painter.circle_stroke(center, rr, Stroke::new(1.0, with_alpha(color, 0.10 + 0.05 * k as f32)));
            }
        }
        let dir = Vec2::angled(to);
        let pointer = if self.enabled { p.text } else { p.faint };
        painter.line_segment([center + dir * body_r * 0.35, center + dir * body_r * 0.92], Stroke::new((if self.hero { 3.5 } else { 2.2 }) * s, pointer));

        // Label above, value below
        let label_color = if self.enabled { if active { color } else { p.text } } else { p.faint };
        painter.text(pos2(rect.center().x, rect.top() + label_h * 0.5), Align2::CENTER_CENTER, self.label, FontId::proportional(label_font), label_color);
        painter.text(
            pos2(rect.center().x, rect.bottom() - value_h * 0.5),
            Align2::CENTER_CENTER,
            self.param.to_string(),
            FontId::proportional(value_font),
            if self.enabled { if active { p.text } else { p.muted } } else { p.faint },
        );
        match self.tip {
            Some(t) => response.on_hover_text(t),
            None => response,
        }
    }
}

/// A rounded group panel with its title on top. Returns the area below the title.
pub fn group(ui: &Ui, rect: Rect, title: &str, color: Color32, pal: &Palette, s: f32) -> Rect {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((10.0 * s) as u8), pal.panel);
    painter.rect_stroke(rect, CornerRadius::same((10.0 * s) as u8), Stroke::new(1.6 * s, with_alpha(color, 0.85)), StrokeKind::Inside);
    let title_h = 24.0 * s;
    painter.text(pos2(rect.center().x, rect.top() + title_h * 0.62), Align2::CENTER_CENTER, title, FontId::proportional(13.0 * s), color);
    Rect::from_min_max(pos2(rect.left(), rect.top() + title_h), rect.max)
}

/// A row of buttons; returns the index clicked, if it differs from `selected`.
#[allow(clippy::too_many_arguments)]
pub fn segmented(ui: &mut Ui, rect: Rect, id: &str, labels: &[&str], tips: &[&str], selected: usize, color: Color32, pal: &Palette, s: f32) -> Option<usize> {
    let n = labels.len().max(1);
    let w = rect.width() / n as f32;
    let mut clicked = None;
    let rounding = CornerRadius::same((6.0 * s) as u8);
    ui.painter().rect_filled(rect, rounding, pal.panel_hi);
    ui.painter().rect_stroke(rect, rounding, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    for (i, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w, rect.height())).shrink(2.0 * s);
        let mut resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        if let Some(t) = tips.get(i) {
            resp = resp.on_hover_text(*t);
        }
        let on = i == selected;
        let painter = ui.painter();
        if on {
            painter.rect_filled(r, CornerRadius::same((5.0 * s) as u8), color);
        } else if resp.hovered() {
            painter.rect_filled(r, CornerRadius::same((5.0 * s) as u8), with_alpha(color, 0.15));
        }
        let text = if on { pal.on_accent() } else if resp.hovered() { pal.text } else { pal.muted };
        painter.text(r.center(), Align2::CENTER_CENTER, *label, FontId::proportional(12.5 * s), text);
        if resp.clicked() && !on {
            clicked = Some(i);
        }
    }
    clicked
}

/// A small text button drawn into a rectangle.
#[allow(clippy::too_many_arguments)]
pub fn button(ui: &mut Ui, rect: Rect, id: &str, text: &str, on: bool, enabled: bool, pal: &Palette, s: f32) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("fv_button", id)), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    let rounding = CornerRadius::same((5.0 * s) as u8);
    let fill = if on {
        with_alpha(pal.accent, 0.25)
    } else if enabled && resp.hovered() {
        mix(pal.panel_hi, pal.accent, 0.12)
    } else {
        pal.panel_hi
    };
    painter.rect_filled(rect, rounding, fill);
    painter.rect_stroke(rect, rounding, Stroke::new(1.0, if on { pal.accent } else { pal.border }), StrokeKind::Inside);
    let color = if !enabled { pal.faint } else if on { pal.accent } else { pal.text };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.5 * s), color);
    resp
}
