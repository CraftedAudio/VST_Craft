//! Panel parts for S-Channel in the Session Series: dark module strips, amber-lit buttons,
//! silver knobs on black skirts, LED meter columns and console faders.
//!
//! Every control takes a list of parameters: the first is shown, and all of them move together
//! (continuous controls by the same normalized amount, so offsets between linked sides are
//! kept; switches to the same value). A `focus` flag draws a highlight ring.

use crate::controls::value_tip;
use crate::panel::Panel;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::prelude::*;

pub const BG: Color32 = Color32::from_rgb(12, 12, 14);
pub const STRIP: Color32 = Color32::from_rgb(30, 31, 34);
pub const STRIP_DARK: Color32 = Color32::from_rgb(22, 23, 26);
pub const TEXT: Color32 = Color32::from_rgb(222, 222, 222);
pub const LABEL: Color32 = Color32::from_rgb(178, 178, 182);
pub const DIM: Color32 = Color32::from_rgb(110, 110, 116);
pub const AMBER: Color32 = Color32::from_rgb(244, 146, 60);
pub const AMBER_FILL: Color32 = Color32::from_rgb(236, 150, 92);
pub const BLUE: Color32 = Color32::from_rgb(60, 168, 255);
pub const RED: Color32 = Color32::from_rgb(230, 50, 46);
pub const YELLOW: Color32 = Color32::from_rgb(250, 214, 60);
pub const FOCUS: Color32 = Color32::from_rgb(250, 214, 60);
const BUTTON: Color32 = Color32::from_rgb(54, 55, 59);
const BUTTON_HOVER: Color32 = Color32::from_rgb(66, 67, 72);

/// A module strip background (design-space rect).
pub fn strip(painter: &Painter, panel: &Panel, area: Rect) {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let c = CornerRadius::same(panel.len(4.0) as u8);
    painter.rect_filled(r.expand(panel.len(1.5)), c, Color32::from_rgb(6, 6, 8));
    painter.rect_filled(r, c, STRIP);
    painter.rect_stroke(r, c, Stroke::new(panel.len(1.0), Color32::from_white_alpha(10)), StrokeKind::Inside);
}

/// A recessed or raised plate inside a strip.
pub fn plate(painter: &Painter, panel: &Panel, area: Rect, color: Color32, corner: f32) {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let c = CornerRadius::same(panel.len(corner) as u8);
    painter.rect_filled(r.translate(vec2(0.0, panel.len(1.5))), c, Color32::from_black_alpha(90));
    painter.rect_filled(r, c, color);
}

/// A section title with rules either side (design-space center).
pub fn section(painter: &Painter, panel: &Panel, x0: f32, x1: f32, y: f32, text: &str) {
    let font = panel.font(10.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), LABEL);
    let half = galley.size().x / 2.0 / panel.scale + 5.0;
    let cx = (x0 + x1) / 2.0;
    panel.line(painter, (x0, y), (cx - half, y), 1.0, DIM);
    panel.line(painter, (cx + half, y), (x1, y), 1.0, DIM);
    panel.text(painter, cx, y, Align2::CENTER_CENTER, text, font, LABEL);
}

/// How a lit button looks: filled amber (switches) or amber text (selectors and module names).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    Fill,
    Text,
}

/// Paints a button and returns its click response.
#[allow(clippy::too_many_arguments)]
pub fn button(ui: &mut Ui, panel: &Panel, painter: &Painter, area: Rect, text: &str, lit: bool, look: Look, focus: bool, size: f32) -> Response {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let resp = ui.allocate_rect(r, Sense::click());
    let c = CornerRadius::same(panel.len(3.0) as u8);
    painter.rect_filled(r.expand(panel.len(1.0)), c, Color32::from_rgb(8, 8, 10));
    let (fill, ink) = match (lit, look) {
        (true, Look::Fill) => (AMBER_FILL, Color32::from_rgb(40, 22, 10)),
        (true, Look::Text) => (if resp.hovered() { BUTTON_HOVER } else { STRIP_DARK }, AMBER),
        (false, _) => (if resp.hovered() { BUTTON_HOVER } else { BUTTON }, LABEL),
    };
    painter.rect_filled(r, c, fill);
    if lit && look == Look::Fill {
        // A soft glow and a lighter top edge
        painter.rect_filled(r.expand(panel.len(2.0)), CornerRadius::same(panel.len(5.0) as u8), AMBER.gamma_multiply(0.12));
        painter.rect_filled(r, c, fill);
        painter.rect_filled(Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + r.height() * 0.4)), c, Color32::from_white_alpha(28));
    } else {
        painter.rect_filled(Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + panel.len(1.0))), 0.0, Color32::from_white_alpha(18));
    }
    if focus {
        painter.rect_stroke(r.expand(panel.len(2.5)), c, Stroke::new(panel.len(1.5), FOCUS), StrokeKind::Outside);
    }
    if !text.is_empty() {
        painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(size), ink);
    }
    resp
}

/// A switch for one or more linked boolean parameters (all set to the opposite of the first).
#[allow(clippy::too_many_arguments)]
pub fn toggle(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, params: &[&BoolParam], area: Rect, text: &str, look: Look, focus: bool) -> Response {
    let on = params[0].value();
    let resp = button(ui, panel, painter, area, text, on, look, focus, (area.height() * 0.5).min(11.0));
    if resp.clicked() {
        let target = if ui.input(|i| i.modifiers.command) { params[0].default_plain_value() } else { !on };
        for p in params {
            setter.begin_set_parameter(*p);
            setter.set_parameter(*p, target);
            setter.end_set_parameter(*p);
        }
    }
    resp
}

/// One position of a selector: lit when the first parameter has `value`, click sets them all.
#[allow(clippy::too_many_arguments)]
pub fn choose<E: Enum + PartialEq + Copy + 'static>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, params: &[&EnumParam<E>], value: E, area: Rect, text: &str, look: Look, focus: bool) -> Response {
    let lit = params[0].value() == value;
    let resp = button(ui, panel, painter, area, text, lit, look, focus, (area.height() * 0.5).min(11.0));
    if resp.clicked() {
        for p in params {
            setter.begin_set_parameter(*p);
            setter.set_parameter(*p, value);
            setter.end_set_parameter(*p);
        }
    }
    resp
}

/// [`choose`] for an integer parameter, with an icon instead of text when `icon` is given.
#[allow(clippy::too_many_arguments)]
pub fn choose_int(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, params: &[&IntParam], value: i32, area: Rect, text: &str, icon: Option<Icon>, focus: bool) -> Response {
    let lit = params[0].value() == value;
    let resp = button(ui, panel, painter, area, if icon.is_some() { "" } else { text }, lit, Look::Text, focus, (area.height() * 0.5).min(11.0));
    if let Some(i) = icon {
        icon_shape(painter, panel, area.shrink2(vec2(area.width() * 0.2, area.height() * 0.25)), i, if lit { AMBER } else { LABEL });
    }
    if resp.clicked() {
        for p in params {
            setter.begin_set_parameter(*p);
            setter.set_parameter(*p, value);
            setter.end_set_parameter(*p);
        }
    }
    resp.on_hover_text(text)
}

/// Small filter-shape icons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Icon {
    HighPass,
    LowPass,
    LowShelf,
    HighShelf,
    LowResShelf,
    HighResShelf,
    WideBell,
    NarrowBell,
    WideCut,
    NarrowCut,
}

/// Draws an icon inside a design-space rect.
pub fn icon_shape(painter: &Painter, panel: &Panel, area: Rect, icon: Icon, color: Color32) {
    let n = 24;
    let f = |t: f32| -> f32 {
        // y in 0 (bottom) .. 1 (top) for t in 0..1
        let s = |x: f32| 1.0 / (1.0 + (-x).exp());
        match icon {
            Icon::HighPass => s((t - 0.35) * 14.0) * 0.75,
            Icon::LowPass => s((0.65 - t) * 14.0) * 0.75,
            Icon::LowShelf => 0.3 + 0.5 * s((0.5 - t) * 12.0),
            Icon::HighShelf => 0.3 + 0.5 * s((t - 0.5) * 12.0),
            Icon::LowResShelf => 0.3 + 0.5 * s((0.5 - t) * 12.0) + 0.12 * (-(t - 0.32).powi(2) * 120.0).exp() - 0.12 * (-(t - 0.68).powi(2) * 120.0).exp(),
            Icon::HighResShelf => 0.3 + 0.5 * s((t - 0.5) * 12.0) - 0.12 * (-(t - 0.32).powi(2) * 120.0).exp() + 0.12 * (-(t - 0.68).powi(2) * 120.0).exp(),
            Icon::WideBell => 0.25 + 0.55 * (-(t - 0.5).powi(2) * 18.0).exp(),
            Icon::NarrowBell => 0.25 + 0.55 * (-(t - 0.5).powi(2) * 90.0).exp(),
            Icon::WideCut => 0.75 - 0.5 * (-(t - 0.5).powi(2) * 18.0).exp(),
            Icon::NarrowCut => 0.75 - 0.55 * (-(t - 0.5).powi(2) * 90.0).exp(),
        }
    };
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            panel.pos(area.left() + t * area.width(), area.bottom() - f(t) * area.height())
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(panel.len(1.6), color)));
}

#[derive(Clone)]
struct LinkDrag {
    start: Vec<f32>,
    acc: f32,
}

/// Drag (relative, Shift for fine), mouse wheel, Ctrl+click for the defaults and double-click
/// to type, for linked continuous parameters. `travel` is the drag distance in points that
/// covers the whole range.
pub fn drive_linked(ui: &mut Ui, resp: &Response, params: &[&FloatParam], setter: &ParamSetter, travel: f32) {
    let id = resp.id.with("session_link_drag");
    let mods = ui.input(|i| i.modifiers);
    if resp.drag_started() {
        params.iter().for_each(|p| setter.begin_set_parameter(*p));
        ui.data_mut(|d| d.insert_temp(id, LinkDrag { start: params.iter().map(|p| p.unmodulated_normalized_value()).collect(), acc: 0.0 }));
    }
    if resp.dragged() {
        if let Some(mut st) = ui.data(|d| d.get_temp::<LinkDrag>(id)) {
            let speed = if mods.shift { 0.15 } else { 1.0 } / travel.max(1.0);
            st.acc += -resp.drag_delta().y * speed;
            for (p, s) in params.iter().zip(&st.start) {
                setter.set_parameter_normalized(*p, (s + st.acc).clamp(0.0, 1.0));
            }
            ui.data_mut(|d| d.insert_temp(id, st));
        }
    }
    if resp.drag_stopped() {
        params.iter().for_each(|p| setter.end_set_parameter(*p));
    }
    if resp.clicked() && mods.command {
        for p in params {
            setter.begin_set_parameter(*p);
            setter.set_parameter_normalized(*p, p.default_normalized_value());
            setter.end_set_parameter(*p);
        }
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            let step = scroll.signum() * if mods.shift { 0.003 } else { 0.02 };
            for p in params {
                setter.begin_set_parameter(*p);
                setter.set_parameter_normalized(*p, (p.unmodulated_normalized_value() + step).clamp(0.0, 1.0));
                setter.end_set_parameter(*p);
            }
        }
    }
    let mut entry = ui.new_child(egui::UiBuilder::new().max_rect(resp.rect));
    craft_gui::knob::value_entry(&mut entry, resp, params, setter);
}

/// The sweep of the knobs (300 degrees, gap at the bottom).
const SWEEP: f32 = std::f32::consts::PI * 5.0 / 3.0;

fn angle(norm: f32) -> f32 {
    -std::f32::consts::FRAC_PI_2 + (norm.clamp(0.0, 1.0) - 0.5) * SWEEP
}

/// A knob: a ribbed black skirt with a silver cap and a dark pointer, centered on (x, y) in
/// design units with radius `r`. `min` and `max` are printed at the ends of the sweep.
#[allow(clippy::too_many_arguments)]
pub fn knob(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, params: &[&FloatParam], x: f32, y: f32, r: f32, min: &str, max: &str, focus: bool, tip: &str) -> Response {
    let c = panel.pos(x, y);
    let rr = panel.len(r);
    let resp = ui.allocate_rect(Rect::from_center_size(c, Vec2::splat(rr * 2.3)), Sense::click_and_drag());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    drive_linked(ui, &resp, params, setter, 250.0);
    let norm = params[0].unmodulated_normalized_value();
    let a = angle(norm);
    // Scale dots
    for i in 0..=10 {
        let d = Vec2::angled(angle(i as f32 / 10.0));
        painter.circle_filled(c + d * rr * 1.18, panel.len(0.9), DIM);
    }
    let font = panel.font((r * 0.32).clamp(7.0, 10.0));
    if !min.is_empty() {
        painter.text(c + Vec2::angled(angle(0.0)) * rr * 1.38 + vec2(0.0, rr * 0.05), Align2::CENTER_CENTER, min, font.clone(), LABEL);
    }
    if !max.is_empty() {
        painter.text(c + Vec2::angled(angle(1.0)) * rr * 1.38 + vec2(0.0, rr * 0.05), Align2::CENTER_CENTER, max, font, LABEL);
    }
    // Skirt with ribs, then the cap
    painter.circle_filled(c + vec2(rr * 0.06, rr * 0.12), rr * 1.02, Color32::from_black_alpha(140));
    painter.circle_filled(c, rr, Color32::from_rgb(20, 20, 22));
    for i in 0..24 {
        let d = Vec2::angled(a + i as f32 * std::f32::consts::TAU / 24.0);
        painter.line_segment([c + d * rr * 0.82, c + d * rr * 0.98], Stroke::new(panel.len(1.2), Color32::from_gray(44)));
    }
    let cap = rr * 0.72;
    painter.circle_filled(c, cap, Color32::from_rgb(200, 202, 206));
    painter.circle_filled(c - vec2(cap * 0.18, cap * 0.22), cap * 0.75, Color32::from_rgb(226, 228, 232));
    painter.circle_filled(c - vec2(cap * 0.3, cap * 0.36), cap * 0.35, Color32::from_white_alpha(120));
    painter.circle_stroke(c, cap, Stroke::new(panel.len(1.0), Color32::from_black_alpha(90)));
    let d = Vec2::angled(a);
    painter.line_segment([c + d * cap * 0.35, c + d * rr * 0.96], Stroke::new(panel.len((r * 0.09).max(1.6)), Color32::from_rgb(24, 24, 26)));
    if focus {
        painter.circle_stroke(c, rr * 1.3, Stroke::new(panel.len(1.6), FOCUS));
    }
    value_tip(ui, &resp, params[0]);
    resp
}

/// A vertical column of round LEDs, one per mark (label, threshold), top to bottom; a LED
/// lights when `value` reaches its threshold. Labels sit to the right.
#[allow(clippy::too_many_arguments)]
pub fn leds(painter: &Painter, panel: &Panel, x: f32, y0: f32, dy: f32, marks: &[(&str, f32)], value: f32, color: Color32) {
    for (i, (label, threshold)) in marks.iter().enumerate() {
        let y = y0 + i as f32 * dy;
        crate::controls::led(painter, panel.pos(x, y), panel.len(3.6), color, if value >= *threshold { 1.0 } else { 0.0 });
        panel.text(painter, x + 8.0, y, Align2::LEFT_CENTER, label, panel.font(8.5), LABEL);
    }
}

/// A console fader in a design-space rect, for linked parameters.
pub fn fader(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, params: &[&FloatParam], area: Rect, tip: &str) -> Response {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let resp = ui.allocate_rect(r, Sense::click_and_drag()).on_hover_text(tip);
    let cap_h = r.width() * 1.25;
    let travel = r.height() - cap_h;
    drive_linked(ui, &resp, params, setter, travel);
    // Slot and ticks
    let slot = Rect::from_center_size(r.center(), vec2(panel.len(3.0), travel));
    painter.rect_filled(slot, CornerRadius::same(2), Color32::from_rgb(4, 4, 6));
    let norm = params[0].unmodulated_normalized_value();
    let y = r.bottom() - cap_h / 2.0 - norm * travel;
    let cap = Rect::from_center_size(pos2(r.center().x, y), vec2(r.width(), cap_h));
    let cc = CornerRadius::same(panel.len(2.0) as u8);
    painter.rect_filled(cap.translate(vec2(panel.len(1.5), panel.len(2.5))), cc, Color32::from_black_alpha(130));
    painter.rect_filled(cap, cc, Color32::from_rgb(188, 190, 194));
    // Ridges
    let n = 7;
    for i in 0..n {
        let t = (i as f32 + 0.5) / n as f32;
        let yy = cap.top() + t * cap.height();
        let shade = if i % 2 == 0 { Color32::from_white_alpha(120) } else { Color32::from_black_alpha(50) };
        painter.line_segment([pos2(cap.left() + panel.len(1.0), yy), pos2(cap.right() - panel.len(1.0), yy)], Stroke::new(panel.len(1.0), shade));
    }
    painter.line_segment([pos2(cap.left(), y), pos2(cap.right(), y)], Stroke::new(panel.len(1.5), Color32::from_rgb(30, 30, 32)));
    value_tip(ui, &resp, params[0]);
    resp
}

/// A vertical LED meter of round dots (design-space center x, top and bottom), lit up to
/// `level_db` on a scale from 0 at the top down to `-90`, with marks at `marks`.
pub fn dot_meter(painter: &Painter, panel: &Panel, x: f32, top: f32, bottom: f32, level_db: f32, clip: bool) {
    // dB per dot: dense near the top
    let dots: [f32; 14] = [0.0, -1.0, -3.0, -6.0, -9.0, -12.0, -18.0, -24.0, -30.0, -36.0, -42.0, -54.0, -66.0, -90.0];
    let n = dots.len();
    for (i, db) in dots.iter().enumerate() {
        let y = top + (i as f32 + 0.5) / n as f32 * (bottom - top);
        let lit = level_db >= *db;
        let color = if i == 0 { RED } else { BLUE };
        let on = if i == 0 { clip } else { lit };
        crate::controls::led(painter, panel.pos(x, y), panel.len(3.3), color, if on { 1.0 } else { 0.0 });
    }
}

/// The dB marks printed next to a [`dot_meter`] (same positions).
pub fn dot_meter_labels(painter: &Painter, panel: &Panel, x: f32, top: f32, bottom: f32) {
    let labels = ["", "-1", "", "-6", "", "-12", "", "-24", "", "-36", "-42", "", "-66", "-90"];
    let n = labels.len();
    for (i, l) in labels.iter().enumerate() {
        if !l.is_empty() {
            let y = top + (i as f32 + 0.5) / n as f32 * (bottom - top);
            panel.text(painter, x, y, Align2::CENTER_CENTER, l, panel.font(8.0), LABEL);
        }
    }
}

/// A small window icon (the expand button).
pub fn window_icon(painter: &Painter, panel: &Panel, area: Rect, color: Color32) {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    painter.rect_stroke(r.shrink(panel.len(2.0)).translate(vec2(panel.len(2.0), -panel.len(1.0))), 1.0, Stroke::new(panel.len(1.2), color), StrokeKind::Inside);
    painter.rect_filled(r.shrink(panel.len(2.0)).translate(vec2(-panel.len(1.0), panel.len(2.0))), 1.0, STRIP);
    painter.rect_stroke(r.shrink(panel.len(2.0)).translate(vec2(-panel.len(1.0), panel.len(2.0))), 1.0, Stroke::new(panel.len(1.2), color), StrokeKind::Inside);
}

/// Left and right arrows (the reorder handle).
pub fn arrows(painter: &Painter, panel: &Panel, x: f32, y: f32, color: Color32) {
    let tri = |dir: f32| {
        let cx = x + dir * 6.0;
        vec![panel.pos(cx + dir * 4.0, y), panel.pos(cx - dir * 3.0, y - 5.0), panel.pos(cx - dir * 3.0, y + 5.0)]
    };
    painter.add(Shape::convex_polygon(tri(-1.0), color, Stroke::NONE));
    painter.add(Shape::convex_polygon(tri(1.0), color, Stroke::NONE));
}

/// Text in a small dark readout box (design-space center).
pub fn readout(painter: &Painter, panel: &Panel, x: f32, y: f32, w: f32, text: &str) {
    let r = Rect::from_center_size(panel.pos(x, y), vec2(panel.len(w), panel.len(18.0)));
    painter.rect_filled(r, CornerRadius::same(panel.len(2.0) as u8), Color32::from_rgb(8, 8, 10));
    painter.rect_stroke(r, CornerRadius::same(panel.len(2.0) as u8), Stroke::new(panel.len(1.0), Color32::from_white_alpha(14)), StrokeKind::Inside);
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(panel.len(11.0)), TEXT);
}
