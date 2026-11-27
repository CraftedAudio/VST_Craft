//! Painted controls in the G-DrumTrigger look (graphite panels, teal light), laid out in the
//! panel's design units. Most work on plain values (the channel settings aren't host
//! parameters); [`param_knob`] drives a host parameter.
//!
//! Knobs: drag up and down (Ctrl or Shift for fine control), double-click or Alt+click resets,
//! the wheel steps, and double-clicking the value box lets you type a value.

use breakers_kit::Panel;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::prelude::*;

pub const BG: Color32 = Color32::from_rgb(17, 19, 22);
pub const PANEL: Color32 = Color32::from_rgb(33, 37, 42);
pub const INSET: Color32 = Color32::from_rgb(12, 14, 16);
pub const TEXT: Color32 = Color32::from_rgb(222, 226, 230);
pub const LABEL: Color32 = Color32::from_rgb(160, 168, 178);
pub const DIM: Color32 = Color32::from_rgb(98, 106, 116);
pub const TEAL: Color32 = Color32::from_rgb(45, 200, 180);
pub const TEAL_DEEP: Color32 = Color32::from_rgb(15, 118, 110);
pub const BLUE: Color32 = Color32::from_rgb(96, 176, 255);
pub const DEEP_BLUE: Color32 = Color32::from_rgb(34, 66, 112);
pub const RED: Color32 = Color32::from_rgb(255, 82, 82);
pub const ORANGE: Color32 = Color32::from_rgb(255, 150, 60);
pub const YELLOW: Color32 = Color32::from_rgb(255, 214, 80);
pub const GREEN: Color32 = Color32::from_rgb(110, 220, 120);
pub const BUTTON: Color32 = Color32::from_rgb(52, 57, 64);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(66, 72, 80);

/// A color with a new alpha (0..1).
pub fn alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Mixes `a` toward `b` by `t`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Whether tooltips are on (the settings).
pub fn tips_on() -> bool {
    crate::session::read(&crate::session::registry().settings).tooltips
}

pub fn tip(resp: Response, text: &str) -> Response {
    if text.is_empty() || !tips_on() {
        resp
    } else {
        resp.on_hover_text(text)
    }
}

/// What a value control did this frame.
#[derive(Default, Clone, Copy)]
pub struct Change {
    /// A drag began (record an undo step).
    pub started: bool,
    pub changed: bool,
    /// A one-off change (click, wheel, reset, typed value): record an undo step first.
    pub discrete: bool,
}

/// A knob's range and mapping.
#[derive(Clone, Copy)]
pub struct Spec {
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// Logarithmic travel (frequencies, times).
    pub log: bool,
}

impl Spec {
    pub const fn lin(min: f32, max: f32, default: f32) -> Self {
        Self { min, max, default, log: false }
    }

    pub const fn log(min: f32, max: f32, default: f32) -> Self {
        Self { min, max, default, log: true }
    }

    pub fn norm(&self, v: f32) -> f32 {
        let v = v.clamp(self.min, self.max);
        if self.log {
            let lo = self.min.max(1e-4);
            ((v.max(lo) / lo).ln() / (self.max / lo).ln()).clamp(0.0, 1.0)
        } else {
            (v - self.min) / (self.max - self.min)
        }
    }

    pub fn value(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if self.log {
            let lo = self.min.max(1e-4);
            lo * (self.max / lo).powf(t)
        } else {
            self.min + t * (self.max - self.min)
        }
    }
}

/// Parses a typed value: plain numbers, with "k" for thousands and units ignored ("1.2 kHz",
/// "250ms", "-6 dB"); seconds can be typed for a value shown in seconds.
pub fn parse_value(text: &str) -> Option<f32> {
    let t = text.trim().to_lowercase().replace(',', ".");
    let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+').collect();
    let mut v: f32 = num.parse().ok()?;
    let rest = t[num.len()..].trim();
    if rest.starts_with('k') {
        v *= 1000.0;
    }
    Some(v)
}

fn arc(c: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let a0 = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    (0..=24).map(|i| c + Vec2::angled(a0 + (from + (to - from) * i as f32 / 24.0) * sweep) * r).collect()
}

/// Draws a knob face showing `t` (0..1), centered on `c` with radius `r` (screen units).
pub fn knob_face(painter: &Painter, c: Pos2, r: f32, t: f32, enabled: bool, bipolar: bool) {
    let track = Stroke::new(r * 0.16, INSET);
    painter.add(Shape::line(arc(c, r * 1.08, 0.0, 1.0), track));
    let color = if enabled { TEAL } else { DIM };
    let (a, b) = if bipolar { (0.5f32.min(t), 0.5f32.max(t)) } else { (0.0, t) };
    if b - a > 0.002 {
        painter.add(Shape::line(arc(c, r * 1.08, a, b), Stroke::new(r * 0.16, color)));
    }
    painter.circle_filled(c + vec2(0.0, r * 0.08), r * 0.86, Color32::from_black_alpha(120));
    painter.circle_filled(c, r * 0.82, Color32::from_rgb(58, 63, 70));
    painter.circle_filled(c - vec2(r * 0.1, r * 0.14), r * 0.6, Color32::from_rgb(72, 78, 86));
    painter.circle_stroke(c, r * 0.82, Stroke::new(1.0, Color32::from_black_alpha(160)));
    let d = Vec2::angled(std::f32::consts::PI * 0.75 + t * std::f32::consts::PI * 1.5);
    painter.line_segment([c + d * r * 0.25, c + d * r * 0.74], Stroke::new((r * 0.13).max(1.5), if enabled { TEXT } else { DIM }));
}

/// A value box that turns into a text field on double-click. Returns a typed value.
fn value_box(ui: &mut Ui, rect: Rect, id: Id, text: &str, enabled: bool, font: f32) -> Option<f32> {
    let edit_id = id.with("edit");
    let mut editing: Option<String> = ui.data(|d| d.get_temp(edit_id));
    let painter = ui.painter().clone();
    painter.rect_filled(rect, CornerRadius::same(3), INSET);
    painter.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, Color32::from_white_alpha(14)), StrokeKind::Inside);
    if let Some(buf) = editing.as_mut() {
        let te = egui::TextEdit::singleline(buf).font(FontId::proportional(font)).frame(egui::Frame::NONE).desired_width(rect.width());
        let resp = ui.put(rect.shrink(1.0), te);
        if !resp.has_focus() && !resp.lost_focus() {
            resp.request_focus();
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut out = None;
        if escape {
            ui.data_mut(|d| d.remove::<String>(edit_id));
        } else if enter || resp.lost_focus() {
            out = parse_value(buf);
            ui.data_mut(|d| d.remove::<String>(edit_id));
        } else {
            let b = buf.clone();
            ui.data_mut(|d| d.insert_temp(edit_id, b));
        }
        return out;
    }
    let resp = ui.interact(rect, id.with("box"), Sense::click());
    painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(font), if enabled { TEXT } else { DIM });
    if enabled && resp.double_clicked() {
        let start: String = text.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
        ui.data_mut(|d| d.insert_temp(edit_id, start));
    }
    None
}

/// A knob on a plain value: `label` above, the value box below. Design coordinates: centered
/// on (`cx`, `cy`), radius `r`.
#[allow(clippy::too_many_arguments)]
pub fn knob(ui: &mut Ui, p: &Panel, cx: f32, cy: f32, r: f32, label: &str, value: &mut f32, spec: Spec, fmt: &dyn Fn(f32) -> String, enabled: bool, tip_text: &str) -> Change {
    let c = p.pos(cx, cy);
    let rs = p.len(r);
    let id = ui.scope_id().with(("knob", label, (cx * 10.0) as i32, (cy * 10.0) as i32));
    let rect = Rect::from_center_size(c, Vec2::splat(rs * 2.3));
    let resp = tip(ui.interact(rect, id, if enabled { Sense::click_and_drag() } else { Sense::hover() }), tip_text);
    let mut ch = Change::default();
    if enabled {
        if resp.drag_started() {
            ch.started = true;
        }
        if resp.dragged() {
            let fine = ui.input(|i| i.modifiers.command || i.modifiers.shift);
            let dt = -resp.drag_delta().y / p.len(180.0) * if fine { 0.12 } else { 1.0 };
            let t = spec.norm(*value) + dt;
            let v = spec.value(t);
            if v != *value {
                *value = v;
                ch.changed = true;
            }
        }
        let alt_click = resp.clicked() && ui.input(|i| i.modifiers.alt);
        if (resp.double_clicked() || alt_click) && *value != spec.default {
            *value = spec.default;
            ch.changed = true;
            ch.discrete = true;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.5 {
                let v = spec.value(spec.norm(*value) + scroll.signum() * 0.01);
                if v != *value {
                    *value = v;
                    ch.changed = true;
                    ch.discrete = true;
                }
            }
        }
    }
    let painter = ui.painter().clone();
    knob_face(&painter, c, rs, spec.norm(*value), enabled, spec.min < 0.0 && spec.max > 0.0 && !spec.log);
    painter.text(p.pos(cx, cy - r - 9.0), Align2::CENTER_CENTER, label, p.font(9.0), if enabled { LABEL } else { DIM });
    // Smaller knobs (the slot strips) get narrower value boxes and smaller text
    let bw = (r * 3.2).clamp(36.0, 62.0);
    let vb = p.rect(cx - bw / 2.0, cy + r + 4.0, bw, 15.0);
    let text = fmt(*value);
    if let Some(v) = value_box(ui, vb, id, &text, enabled, p.len((r * 0.62).clamp(8.0, 9.5))) {
        let v = v.clamp(spec.min, spec.max);
        if v != *value {
            *value = v;
            ch.changed = true;
            ch.discrete = true;
        }
    }
    ch
}

/// A knob on a host parameter (begin/set/end gestures, so hosts record automation). Without
/// a setter it only shows the value.
#[allow(clippy::too_many_arguments)]
pub fn param_knob(ui: &mut Ui, p: &Panel, cx: f32, cy: f32, r: f32, label: &str, param: &FloatParam, setter: Option<&ParamSetter>, tip_text: &str) {
    let c = p.pos(cx, cy);
    let rs = p.len(r);
    let id = ui.scope_id().with(("pknob", label));
    let rect = Rect::from_center_size(c, Vec2::splat(rs * 2.3));
    let enabled = setter.is_some();
    let resp = tip(ui.interact(rect, id, if enabled { Sense::click_and_drag() } else { Sense::hover() }), tip_text);
    if let Some(s) = setter {
        if resp.drag_started() {
            s.begin_set_parameter(param);
        }
        if resp.dragged() {
            let fine = ui.input(|i| i.modifiers.command || i.modifiers.shift);
            let dt = -resp.drag_delta().y / p.len(180.0) * if fine { 0.12 } else { 1.0 };
            s.set_parameter_normalized(param, (param.unmodulated_normalized_value() + dt).clamp(0.0, 1.0));
        }
        if resp.drag_stopped() {
            s.end_set_parameter(param);
        }
        let alt_click = resp.clicked() && ui.input(|i| i.modifiers.alt);
        if resp.double_clicked() || alt_click {
            s.begin_set_parameter(param);
            s.set_parameter(param, param.default_plain_value());
            s.end_set_parameter(param);
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.5 {
                s.begin_set_parameter(param);
                s.set_parameter_normalized(param, (param.unmodulated_normalized_value() + scroll.signum() * 0.01).clamp(0.0, 1.0));
                s.end_set_parameter(param);
            }
        }
    }
    let painter = ui.painter().clone();
    let bipolar = param.preview_plain(0.0) < 0.0 && param.preview_plain(1.0) > 0.0;
    knob_face(&painter, c, rs, param.unmodulated_normalized_value(), enabled, bipolar);
    painter.text(p.pos(cx, cy - r - 9.0), Align2::CENTER_CENTER, label, p.font(9.0), if enabled { LABEL } else { DIM });
    let vb = p.rect(cx - 30.0, cy + r + 4.0, 60.0, 15.0);
    let text = param.normalized_value_to_string(param.unmodulated_normalized_value(), true);
    if let (Some(v), Some(s)) = (value_box(ui, vb, id, &text, enabled, p.len(9.5)), setter) {
        s.begin_set_parameter(param);
        s.set_parameter(param, v.clamp(param.preview_plain(0.0), param.preview_plain(1.0)));
        s.end_set_parameter(param);
    }
}

/// A flat button (screen rect); `lit` fills it with `color`.
pub fn button(ui: &mut Ui, rect: Rect, text: &str, lit: bool, color: Color32, font: f32, tip_text: &str) -> Response {
    let id = ui.scope_id().with(("btn", text, (rect.min.x * 4.0) as i32, (rect.min.y * 4.0) as i32));
    let resp = tip(ui.interact(rect, id, Sense::click_and_drag()), tip_text);
    let painter = ui.painter();
    let c = CornerRadius::same(3);
    let fill = if lit { color } else if resp.hovered() { BUTTON_HOVER } else { BUTTON };
    painter.rect_filled(rect.expand(1.0), c, Color32::from_rgb(8, 9, 10));
    painter.rect_filled(rect, c, fill);
    if !lit {
        painter.rect_filled(Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + 1.0)), 0.0, Color32::from_white_alpha(18));
    }
    let ink = if lit { Color32::from_rgb(10, 22, 22) } else { LABEL };
    if !text.is_empty() {
        painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(font), ink);
    }
    resp
}

/// A small light.
pub fn led(painter: &Painter, c: Pos2, r: f32, color: Color32, on: f32) {
    let on = on.clamp(0.0, 1.0);
    if on > 0.0 {
        painter.circle_filled(c, r * 2.2, alpha(color, 0.18 * on));
    }
    painter.circle_filled(c, r, mix(Color32::from_rgb(40, 42, 44), color, on));
    painter.circle_stroke(c, r, Stroke::new(1.0, Color32::from_black_alpha(150)));
}

/// A vertical bar meter from -60 to 0 dBFS (screen rect), peak level `db`.
pub fn meter(painter: &Painter, rect: Rect, db: f32, color: Color32) {
    painter.rect_filled(rect, CornerRadius::same(2), INSET);
    let t = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    if t > 0.0 {
        let top = rect.bottom() - rect.height() * t;
        let bar = Rect::from_min_max(pos2(rect.left() + 1.0, top), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
        let c = if db > -0.5 { RED } else if db > -6.0 { YELLOW } else { color };
        painter.rect_filled(bar, CornerRadius::same(1), c);
    }
    for mark in [-6.0f32, -12.0, -24.0, -48.0] {
        let y = rect.bottom() - rect.height() * (mark + 60.0) / 60.0;
        painter.line_segment([pos2(rect.left(), y), pos2(rect.left() + 2.0, y)], Stroke::new(1.0, DIM));
    }
}

/// A panel section in design units: a raised plate with its title.
pub fn section(painter: &Painter, p: &Panel, x: f32, y: f32, w: f32, h: f32, title: &str) {
    let r = p.rect(x, y, w, h);
    painter.rect_filled(r, CornerRadius::same(p.len(5.0) as u8), PANEL);
    painter.rect_stroke(r, CornerRadius::same(p.len(5.0) as u8), Stroke::new(1.0, Color32::from_black_alpha(160)), StrokeKind::Inside);
    painter.line_segment([r.left_top() + vec2(p.len(5.0), 1.0), r.right_top() + vec2(-p.len(5.0), 1.0)], Stroke::new(1.0, Color32::from_white_alpha(16)));
    if !title.is_empty() {
        painter.text(p.pos(x + 9.0, y + 10.0), Align2::LEFT_CENTER, title, p.font(9.5), TEAL);
    }
}

/// Formats milliseconds ("0.50 ms", "35 ms", "1.20 s").
pub fn fmt_ms(ms: f32) -> String {
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else if ms >= 10.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.2} ms")
    }
}

pub fn fmt_hz(hz: f32) -> String {
    if hz >= 1000.0 { format!("{:.1} kHz", hz / 1000.0) } else { format!("{hz:.0} Hz") }
}
