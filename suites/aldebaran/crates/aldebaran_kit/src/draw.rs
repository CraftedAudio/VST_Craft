//! Scaled drawing helpers for the editor: knobs, the Retune dial, pills, icons and drop-downs.
//! Positions and sizes are in design coordinates (see [`Canvas`]).

use crate::canvas::Canvas;
use crate::theme::{self, with_alpha};
use crate::widgets::drag_param;
use egui::{pos2, vec2, Align2, Color32, Id, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::prelude::*;
use std::f32::consts::PI;

const START: f32 = PI * 0.75;
const SWEEP: f32 = PI * 1.5;

pub fn arc(center: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let steps = (((a1 - a0) / SWEEP) * 48.0).ceil().max(2.0) as usize;
    (0..=steps).map(|i| center + r * Vec2::angled(a0 + (a1 - a0) * i as f32 / steps as f32)).collect()
}

/// A panel background.
pub fn panel(ui: &Ui, cv: &Canvas, r: Rect) {
    let rect = cv.r(r.min.x, r.min.y, r.width(), r.height());
    ui.painter().rect_filled(rect, cv.len(10.0), theme::PANEL);
    ui.painter().rect_stroke(rect, cv.len(10.0), Stroke::new(1.0, theme::GRID), StrokeKind::Inside);
}

/// A small caption.
pub fn caption(ui: &Ui, cv: &Canvas, x: f32, y: f32, text: &str, align: Align2) {
    ui.painter().text(cv.p(x, y), align, text, cv.font(10.5), theme::TEXT_DIM);
}

/// A rotary knob centered at (`x`, `y`) with `radius`; label above, value below.
#[allow(clippy::too_many_arguments)]
pub fn knob<P: Param>(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, radius: f32, p: &P, setter: &ParamSetter, label: &str, color: Color32, bipolar: bool, enabled: bool) -> Response {
    knob_text(ui, cv, x, y, radius, p, setter, label, color, bipolar, enabled, None)
}

/// A knob whose value is shown as `text` instead of the parameter's own formatting.
#[allow(clippy::too_many_arguments)]
pub fn knob_text<P: Param>(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, radius: f32, p: &P, setter: &ParamSetter, label: &str, color: Color32, bipolar: bool, enabled: bool, text: Option<String>) -> Response {
    let rect = cv.r(x - radius - 6.0, y - radius - 4.0, 2.0 * radius + 12.0, 2.0 * radius + 26.0);
    let response = ui.interact(rect, ui.scope_id().with(("knob", p.name())), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    if enabled {
        drag_param(ui, &response, setter, p, cv.len(200.0), false);
    }
    let painter = ui.painter();
    let c = cv.p(x, y);
    let r = cv.len(radius);
    let norm = p.unmodulated_normalized_value();
    let active = enabled && (response.hovered() || response.dragged());
    let col = if enabled { color } else { theme::TEXT_FAINT };
    painter.add(Shape::line(arc(c, r, START, START + SWEEP), Stroke::new(cv.len(3.5), theme::DISPLAY_BG)));
    let from = if bipolar { START + SWEEP * 0.5 } else { START };
    painter.add(Shape::line(arc(c, r, from, START + norm * SWEEP), Stroke::new(cv.len(3.5), col)));
    painter.circle_filled(c, r * 0.72, if active { theme::PANEL_HI } else { theme::mix(theme::PANEL_HI, theme::PANEL, 0.4) });
    painter.circle_stroke(c, r * 0.72, Stroke::new(1.0, theme::GRID_STRONG));
    let dir = Vec2::angled(START + norm * SWEEP);
    painter.line_segment([c + dir * r * 0.3, c + dir * r * 0.62], Stroke::new(cv.len(2.0), if enabled { theme::TEXT } else { theme::TEXT_FAINT }));
    if !label.is_empty() {
        painter.text(cv.p(x, y - radius - 10.0), Align2::CENTER_BOTTOM, label, cv.font(11.0), if enabled { theme::TEXT_DIM } else { theme::TEXT_FAINT });
    }
    painter.text(cv.p(x, y + radius + 11.0), Align2::CENTER_CENTER, text.unwrap_or_else(|| p.to_string()), cv.mono(11.0), if active { theme::TEXT } else if enabled { theme::TEXT_DIM } else { theme::TEXT_FAINT });
    response
}

/// The big Retune Speed dial: ticks, a glowing arc and the value in the middle.
#[allow(clippy::too_many_arguments)]
pub fn dial<P: Param>(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, radius: f32, p: &P, setter: &ParamSetter, color: Color32) -> Response {
    let rect = cv.r(x - radius, y - radius, 2.0 * radius, 2.0 * radius);
    let response = ui.interact(rect, ui.scope_id().with(("dial", p.name())), Sense::click_and_drag());
    drag_param(ui, &response, setter, p, cv.len(260.0), false);
    let painter = ui.painter();
    let c = cv.p(x, y);
    let r = cv.len(radius);
    let norm = p.unmodulated_normalized_value();
    let active = response.hovered() || response.dragged();
    // Ticks around the outside
    for i in 0..=40 {
        let a = START + SWEEP * i as f32 / 40.0;
        let lit = (i as f32 / 40.0) <= norm + 1e-4;
        let long = i % 5 == 0;
        let (r0, r1) = (r * if long { 0.86 } else { 0.9 }, r * 0.97);
        let col = if lit { with_alpha(color, if long { 0.95 } else { 0.7 }) } else { theme::GRID_STRONG };
        painter.line_segment([c + Vec2::angled(a) * r0, c + Vec2::angled(a) * r1], Stroke::new(cv.len(if long { 2.0 } else { 1.2 }), col));
    }
    painter.add(Shape::line(arc(c, r * 0.78, START, START + SWEEP), Stroke::new(cv.len(6.0), theme::DISPLAY_BG)));
    painter.add(Shape::line(arc(c, r * 0.78, START, START + norm * SWEEP), Stroke::new(cv.len(9.0), with_alpha(color, 0.18))));
    painter.add(Shape::line(arc(c, r * 0.78, START, START + norm * SWEEP), Stroke::new(cv.len(4.5), color)));
    painter.circle_filled(c, r * 0.62, if active { theme::PANEL_HI } else { theme::mix(theme::PANEL_HI, theme::PANEL, 0.3) });
    painter.circle_stroke(c, r * 0.62, Stroke::new(1.0, theme::GRID_STRONG));
    let dir = Vec2::angled(START + norm * SWEEP);
    painter.circle_filled(c + dir * r * 0.5, cv.len(4.0), color);
    let value = p.to_string();
    let (num, unit) = value.split_once(' ').unwrap_or((value.as_str(), ""));
    painter.text(c - vec2(0.0, cv.len(6.0)), Align2::CENTER_CENTER, num, cv.font(30.0), theme::TEXT);
    painter.text(c + vec2(0.0, cv.len(20.0)), Align2::CENTER_CENTER, unit, cv.font(12.0), theme::TEXT_DIM);
    response
}

/// A pill-shaped toggle in a design rect.
#[allow(clippy::too_many_arguments)]
pub fn pill(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, w: f32, h: f32, on: bool, text: &str, color: Color32, enabled: bool) -> Response {
    let rect = cv.r(x, y, w, h);
    let response = ui.interact(rect, ui.scope_id().with(("pill", text, x as i32, y as i32)), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    let fill = if !enabled {
        theme::PANEL_LO
    } else if on {
        with_alpha(color, 0.22)
    } else if response.hovered() {
        theme::PANEL_HI
    } else {
        theme::PANEL_LO
    };
    painter.rect_filled(rect, rect.height() / 2.0, fill);
    painter.rect_stroke(rect, rect.height() / 2.0, Stroke::new(1.0, if on && enabled { color } else { theme::GRID_STRONG }), StrokeKind::Inside);
    let tc = if !enabled {
        theme::TEXT_FAINT
    } else if on {
        color
    } else {
        theme::TEXT_DIM
    };
    if on {
        // A small lamp before the text
        let lamp = pos2(rect.left() + rect.height() * 0.55, rect.center().y);
        painter.circle_filled(lamp, cv.len(3.0), if enabled { color } else { theme::TEXT_FAINT });
        painter.text(rect.center() + vec2(rect.height() * 0.25, 0.0), Align2::CENTER_CENTER, text, cv.font(11.0), tc);
    } else {
        painter.text(rect.center(), Align2::CENTER_CENTER, text, cv.font(11.0), tc);
    }
    response
}

/// A pill bound to a boolean parameter.
#[allow(clippy::too_many_arguments)]
pub fn param_pill(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, w: f32, h: f32, setter: &ParamSetter, p: &BoolParam, text: &str, color: Color32, enabled: bool) -> Response {
    let on = p.value();
    let r = pill(ui, cv, x, y, w, h, on, text, color, enabled);
    if r.clicked() {
        crate::widgets::set(setter, p, !on);
    }
    r
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Undo,
    Redo,
    Help,
    Gear,
    Power,
    Link,
    Close,
    Reset,
    Bypass,
}

/// A round icon button.
#[allow(clippy::too_many_arguments)]
pub fn icon(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, size: f32, glyph: Glyph, on: bool, color: Color32, enabled: bool) -> Response {
    let rect = cv.r(x, y, size, size);
    let response = ui.interact(rect, ui.scope_id().with(("icon", x as i32, y as i32)), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    let c = rect.center();
    let hovered = enabled && response.hovered();
    if glyph != Glyph::Bypass {
        painter.circle_filled(c, rect.width() / 2.0, if on { with_alpha(color, 0.2) } else if hovered { theme::PANEL_HI } else { theme::PANEL_LO });
        painter.circle_stroke(c, rect.width() / 2.0, Stroke::new(1.0, if on { color } else { theme::GRID_STRONG }));
    }
    let col = if !enabled {
        theme::TEXT_FAINT
    } else if on {
        color
    } else if hovered {
        theme::TEXT
    } else {
        theme::TEXT_DIM
    };
    let s = rect.width() * 0.22;
    let st = Stroke::new(cv.len(1.5), col);
    match glyph {
        Glyph::Undo | Glyph::Redo => {
            let sign = if glyph == Glyph::Undo { 1.0 } else { -1.0 };
            let pts: Vec<Pos2> = (0..=16).map(|i| c + s * Vec2::angled(PI * (0.15 + 1.2 * i as f32 / 16.0)) * vec2(sign, 1.0) * 1.1).collect();
            let tip = pts[pts.len() - 1];
            painter.add(Shape::line(pts, st));
            painter.line_segment([tip, tip + vec2(sign * s * 0.7, -s * 0.15)], st);
            painter.line_segment([tip, tip + vec2(sign * s * 0.1, -s * 0.75)], st);
        }
        Glyph::Help => {
            painter.text(c, Align2::CENTER_CENTER, "?", cv.font(13.0), col);
        }
        Glyph::Gear => {
            painter.circle_stroke(c, s * 0.75, st);
            for k in 0..8 {
                let a = k as f32 * PI / 4.0;
                painter.line_segment([c + Vec2::angled(a) * s * 0.95, c + Vec2::angled(a) * s * 1.45], Stroke::new(cv.len(2.0), col));
            }
        }
        Glyph::Power => {
            painter.add(Shape::line(arc(c, s * 1.2, -PI * 0.5 + 0.7, PI * 1.5 - 0.7), st));
            painter.line_segment([c - vec2(0.0, s * 1.45), c - vec2(0.0, s * 0.35)], st);
        }
        Glyph::Link => {
            for dx in [-0.45, 0.45] {
                let r = Rect::from_center_size(c + vec2(dx * s * 1.4, 0.0), vec2(s * 1.6, s * 1.0));
                painter.rect_stroke(r, s * 0.5, st, StrokeKind::Middle);
            }
        }
        Glyph::Close => {
            painter.line_segment([c - vec2(s, s), c + vec2(s, s)], st);
            painter.line_segment([c - vec2(s, -s), c + vec2(s, -s)], st);
        }
        Glyph::Reset => {
            let pts: Vec<Pos2> = (0..=16).map(|i| c + s * 1.1 * Vec2::angled(PI * (-0.4 + 1.6 * i as f32 / 16.0))).collect();
            let tip = pts[0];
            painter.add(Shape::line(pts, st));
            painter.line_segment([tip, tip + vec2(s * 0.6, -s * 0.1)], st);
            painter.line_segment([tip, tip + vec2(0.0, -s * 0.7)], st);
        }
        Glyph::Bypass => {
            let fill = if on { color } else if hovered { theme::PANEL_HI } else { theme::PANEL_LO };
            painter.circle_filled(c, rect.width() / 2.0, fill);
            painter.circle_stroke(c, rect.width() / 2.0, Stroke::new(1.0, if on { color } else { theme::GRID_STRONG }));
            let lc = if on { theme::BG } else { col };
            painter.circle_stroke(c, s * 1.0, Stroke::new(cv.len(1.3), lc));
            painter.line_segment([c + vec2(-s * 0.7, s * 0.7), c + vec2(s * 0.7, -s * 0.7)], Stroke::new(cv.len(1.3), lc));
        }
    }
    response
}

/// A drop-down field: a caption above, the current value, and a list that opens below. Returns
/// the chosen index when one is picked. `open` is the editor's record of which list is open.
#[allow(clippy::too_many_arguments)]
pub fn dropdown(ui: &mut Ui, cv: &Canvas, id: &'static str, x: f32, y: f32, w: f32, caption_text: &str, items: &[&str], selected: usize, open: &mut Option<&'static str>, columns: usize) -> Option<usize> {
    let rect = cv.r(x, y, w, 38.0);
    let response = ui.interact(rect, Id::unique(("dropdown", id)), Sense::click());
    let painter = ui.painter();
    let is_open = *open == Some(id);
    painter.rect_filled(rect, cv.len(7.0), if response.hovered() || is_open { theme::PANEL_HI } else { theme::PANEL_LO });
    painter.rect_stroke(rect, cv.len(7.0), Stroke::new(1.0, if is_open { theme::ACCENT } else { theme::GRID_STRONG }), StrokeKind::Inside);
    painter.text(cv.p(x + 10.0, y + 11.0), Align2::LEFT_CENTER, caption_text, cv.font(9.5), theme::TEXT_DIM);
    painter.text(cv.p(x + 10.0, y + 26.0), Align2::LEFT_CENTER, items.get(selected).copied().unwrap_or(""), cv.font(12.5), theme::TEXT);
    // Chevron
    let ch = cv.p(x + w - 14.0, y + 19.0);
    let s = cv.len(4.0);
    painter.line_segment([ch + vec2(-s, -s * 0.5), ch + vec2(0.0, s * 0.5)], Stroke::new(cv.len(1.4), theme::TEXT_DIM));
    painter.line_segment([ch + vec2(s, -s * 0.5), ch + vec2(0.0, s * 0.5)], Stroke::new(cv.len(1.4), theme::TEXT_DIM));
    if response.clicked() {
        *open = if is_open { None } else { Some(id) };
    }
    if *open != Some(id) {
        return None;
    }
    let mut chosen = None;
    let rows = items.len().div_ceil(columns);
    let col_w = w.max(150.0);
    let row_h = 22.0;
    let list = Rect::from_min_size(pos2(rect.left(), rect.bottom() + cv.len(4.0)), vec2(cv.len(col_w * columns as f32 + 8.0), cv.len(row_h * rows as f32 + 8.0)));
    let area = egui::Area::new(Id::unique(("dropdown_list", id))).fixed_pos(list.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(list.size(), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(r, cv.len(7.0), theme::PANEL);
        painter.rect_stroke(r, cv.len(7.0), Stroke::new(1.0, theme::GRID_STRONG), StrokeKind::Inside);
        for (i, item) in items.iter().enumerate() {
            let (col, row) = (i / rows, i % rows);
            let ir = Rect::from_min_size(r.min + vec2(cv.len(4.0 + col as f32 * col_w), cv.len(4.0 + row as f32 * row_h)), vec2(cv.len(col_w), cv.len(row_h)));
            let resp = ui.interact(ir, Id::unique(("dropdown_item", id, i)), Sense::click());
            if i == selected || resp.hovered() {
                painter.rect_filled(ir.shrink(1.0), cv.len(5.0), if i == selected { with_alpha(theme::ACCENT, 0.22) } else { theme::PANEL_HI });
            }
            painter.text(ir.left_center() + vec2(cv.len(10.0), 0.0), Align2::LEFT_CENTER, *item, cv.font(12.0), if i == selected { theme::ACCENT } else { theme::TEXT });
            if resp.clicked() {
                chosen = Some(i);
            }
        }
    });
    let pressed_outside = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p) && !rect.contains(p));
    if chosen.is_some() || pressed_outside {
        *open = None;
    }
    chosen
}
