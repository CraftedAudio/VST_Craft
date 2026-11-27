//! Small widgets for values inside the patch (not host parameters).

use crate::engine::{log_denorm, log_norm};
use crate::patch::{Kind, RATE_MAX, RATE_MIN, OFFSET_MAX, OFFSET_MIN, THRESHOLD_MIN, TIME_MAX, TIME_MIN};
use craft_gui::theme::{self, with_alpha};
use egui::{pos2, vec2, Align2, Color32, FontId, Id, Pos2, Response, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::PI;

/// Source colors, by kind (each instance gets a slightly different shade).
pub fn source_color(kind: Kind, nth: usize) -> Color32 {
    let base = match kind {
        Kind::Xlfo => Color32::from_rgb(0xff, 0x7a, 0x45),
        Kind::Eg => Color32::from_rgb(0x4c, 0xd6, 0x7a),
        Kind::Ef => Color32::from_rgb(0x48, 0xc6, 0xef),
        Kind::Midi => Color32::from_rgb(0xc5, 0x7c, 0xf5),
        Kind::Xy => Color32::from_rgb(0xff, 0x6b, 0xa8),
    };
    let shade = [1.0, 0.82, 1.12, 0.7][nth % 4];
    let [r, g, b, _] = base.to_array();
    let f = |c: u8| ((c as f32 * shade).min(255.0)) as u8;
    Color32::from_rgb(f(r), f(g), f(b))
}

/// The color used when several kinds of source modulate one target.
pub const MIXED: Color32 = theme::ACCENT;

#[derive(Clone, Copy)]
pub enum Map {
    Lin(f32, f32),
    Log(f32, f32),
    /// Envelope times: logarithmic, with 0 at the bottom.
    Time,
}

impl Map {
    pub fn norm(self, v: f32) -> f32 {
        match self {
            Map::Lin(a, b) => ((v - a) / (b - a)).clamp(0.0, 1.0),
            Map::Log(a, b) => log_norm(v, a, b),
            Map::Time => log_norm(v.max(TIME_MIN), TIME_MIN, TIME_MAX),
        }
    }

    pub fn plain(self, n: f32) -> f32 {
        match self {
            Map::Lin(a, b) => a + (b - a) * n.clamp(0.0, 1.0),
            Map::Log(a, b) => log_denorm(n, a, b),
            Map::Time => {
                let v = log_denorm(n, TIME_MIN, TIME_MAX);
                if v <= TIME_MIN * 1.01 {
                    0.0
                } else {
                    v
                }
            }
        }
    }
}

/// How a value is shown, entered and reset.
#[derive(Clone, Copy)]
pub struct Spec {
    pub map: Map,
    pub default: f32,
    pub fmt: fn(f32) -> String,
    pub parse: fn(&str) -> Option<f32>,
    pub bipolar: bool,
}

fn num(s: &str) -> Option<f32> {
    s.trim().trim_end_matches('%').trim().parse().ok()
}

pub fn fmt_time(v: f32) -> String {
    if v <= 0.0 {
        "0 ms".into()
    } else if v < 1.0 {
        format!("{:.1} ms", v * 1000.0)
    } else {
        format!("{v:.2} s")
    }
}

pub fn parse_time(s: &str) -> Option<f32> {
    let s = s.trim().to_lowercase();
    if let Some(ms) = s.strip_suffix("ms") {
        return ms.trim().parse::<f32>().ok().map(|v| v / 1000.0);
    }
    if let Some(sec) = s.strip_suffix('s') {
        return sec.trim().parse().ok();
    }
    // Plain numbers are milliseconds
    s.parse::<f32>().ok().map(|v| v / 1000.0)
}

pub fn fmt_hz(v: f32) -> String {
    if v < 10.0 {
        format!("{v:.2} Hz")
    } else {
        format!("{v:.1} Hz")
    }
}

fn parse_hz(s: &str) -> Option<f32> {
    let s = s.trim().to_lowercase();
    s.trim_end_matches("hz").trim().parse().ok()
}

fn fmt_offset(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

fn parse_offset(s: &str) -> Option<f32> {
    let t = s.trim().to_lowercase();
    match t.as_str() {
        "d" | "dotted" => Some(1.5),
        "t" | "triplet" => Some(2.0 / 3.0),
        _ => num(&t).map(|v| v / 100.0),
    }
}

fn fmt_pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

fn parse_pct(s: &str) -> Option<f32> {
    num(s).map(|v| v / 100.0)
}

fn fmt_db(v: f32) -> String {
    format!("{v:.1} dB")
}

fn parse_db(s: &str) -> Option<f32> {
    s.trim().to_lowercase().trim_end_matches("db").trim().parse().ok()
}

pub const RATE: Spec = Spec { map: Map::Log(RATE_MIN, RATE_MAX), default: 1.0, fmt: fmt_hz, parse: parse_hz, bipolar: false };
pub const OFFSET: Spec = Spec { map: Map::Log(OFFSET_MIN, OFFSET_MAX), default: 1.0, fmt: fmt_offset, parse: parse_offset, bipolar: true };
pub const BIPOLAR: Spec = Spec { map: Map::Lin(-1.0, 1.0), default: 0.0, fmt: fmt_pct, parse: parse_pct, bipolar: true };
pub const UNIT: Spec = Spec { map: Map::Lin(0.0, 1.0), default: 0.5, fmt: fmt_pct, parse: parse_pct, bipolar: false };
pub const THRESHOLD: Spec = Spec { map: Map::Lin(THRESHOLD_MIN, 0.0), default: -30.0, fmt: fmt_db, parse: parse_db, bipolar: false };
pub const GAIN: Spec = Spec { map: Map::Lin(-24.0, 24.0), default: 0.0, fmt: fmt_db, parse: parse_db, bipolar: true };
pub const TIME: Spec = Spec { map: Map::Time, default: 0.1, fmt: fmt_time, parse: parse_time, bipolar: false };

const START: f32 = PI * 0.75;
const SWEEP: f32 = PI * 1.5;

fn angle(n: f32) -> f32 {
    START + n.clamp(0.0, 1.0) * SWEEP
}

pub fn arc(center: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let steps = (((a1 - a0) / SWEEP) * 40.0).ceil().max(2.0) as usize;
    (0..=steps).map(|i| center + r * Vec2::angled(a0 + (a1 - a0) * i as f32 / steps as f32)).collect()
}

/// A small knob for a value in the patch. Drag vertically (Shift: fine), mouse wheel,
/// double-click to type, Ctrl+click to reset. `live` is the current modulation (normalized).
#[allow(clippy::too_many_arguments)]
pub fn knob(ui: &mut Ui, _id: Id, value: &mut f32, spec: Spec, label: &str, diameter: f32, color: Color32, live: Option<(f32, Color32)>) -> Response {
    let size = vec2(diameter + 20.0, diameter + 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let response = response.on_hover_cursor(egui::CursorIcon::ResizeVertical);
    let center = pos2(rect.center().x, rect.top() + 4.0 + diameter / 2.0);
    let radius = diameter / 2.0;
    let mods = ui.input(|i| i.modifiers);
    let mut norm = spec.map.norm(*value);
    if response.dragged() {
        let speed = if mods.shift { 0.0008 } else { 0.005 };
        norm = (norm - response.drag_delta().y * speed).clamp(0.0, 1.0);
        *value = spec.map.plain(norm);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            norm = (norm + scroll.signum() * if mods.shift { 0.004 } else { 0.02 }).clamp(0.0, 1.0);
            *value = spec.map.plain(norm);
        }
    }
    if response.clicked() && mods.command {
        *value = spec.default;
        norm = spec.map.norm(*value);
    }
    entry(ui, &response, value, spec);

    let p = ui.painter();
    let active = response.hovered() || response.dragged();
    p.circle_filled(center, radius * 0.7, theme::PANEL_HI);
    p.circle_stroke(center, radius * 0.7, Stroke::new(1.0, if active { with_alpha(color, 0.7) } else { theme::GRID_STRONG }));
    let tr = radius * 0.86;
    p.add(Shape::line(arc(center, tr, START, START + SWEEP), Stroke::new(2.5, theme::DISPLAY_BG)));
    let from = if spec.bipolar { angle(0.5) } else { START };
    p.add(Shape::line(arc(center, tr, from, angle(norm)), Stroke::new(2.5, color)));
    if let Some((off, c)) = live {
        let to = (norm + off).clamp(0.0, 1.0);
        if (to - norm).abs() > 1e-3 {
            p.add(Shape::line(arc(center, radius + 2.0, angle(norm), angle(to)), Stroke::new(2.0, c)));
        }
        p.circle_filled(center + (radius + 2.0) * Vec2::angled(angle(to)), 2.0, c);
    }
    let dir = Vec2::angled(angle(norm));
    p.line_segment([center + dir * radius * 0.2, center + dir * radius * 0.62], Stroke::new(1.8, theme::TEXT));
    let text = if active { (spec.fmt)(*value) } else { label.to_string() };
    p.text(pos2(center.x, rect.bottom() - 8.0), Align2::CENTER_CENTER, text, FontId::proportional(9.5), if active { theme::TEXT } else { theme::TEXT_DIM });
    response
}

/// Double-click text entry for a patch value.
pub fn entry(ui: &mut Ui, response: &Response, value: &mut f32, spec: Spec) {
    let open_id = response.id.with("open");
    let text_id = response.id.with("text");
    if response.double_clicked() {
        ui.data_mut(|d| {
            d.insert_temp(open_id, true);
            d.insert_temp(text_id, (spec.fmt)(*value));
        });
    }
    if !ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false)) {
        return;
    }
    let mut text: String = ui.data(|d| d.get_temp(text_id)).unwrap_or_default();
    let mut close = false;
    egui::Area::new(response.id.with("area"))
        .fixed_pos(response.rect.center_bottom() - vec2(40.0, 8.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut text).desired_width(80.0).font(FontId::monospace(11.0)));
            edit.request_focus();
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(v) = (spec.parse)(&text) {
                    *value = spec.map.plain(spec.map.norm(v));
                }
                close = true;
            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) || edit.lost_focus() {
                close = true;
            }
        });
    ui.data_mut(|d| {
        if close {
            d.insert_temp(open_id, false);
        } else {
            d.insert_temp(text_id, text);
        }
    });
}

/// A compact horizontal value: drag sideways, double-click to type, Ctrl+click to reset.
pub fn drag_value(ui: &mut Ui, value: &mut f32, spec: Spec, width: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let mods = ui.input(|i| i.modifiers);
    let mut norm = spec.map.norm(*value);
    if response.dragged() {
        norm = (norm + response.drag_delta().x / rect.width() * if mods.shift { 0.15 } else { 1.0 }).clamp(0.0, 1.0);
        *value = spec.map.plain(norm);
    }
    if response.clicked() && mods.command {
        *value = spec.default;
        norm = spec.map.norm(*value);
    }
    entry(ui, &response, value, spec);
    let p = ui.painter();
    p.rect_filled(rect, 3.0, theme::DISPLAY_BG);
    let mut fill = rect;
    if spec.bipolar {
        let mid = rect.left() + rect.width() * spec.map.norm(0.0);
        let x = rect.left() + rect.width() * norm;
        fill.min.x = mid.min(x);
        fill.max.x = mid.max(x);
    } else {
        fill.set_width(rect.width() * norm);
    }
    p.rect_filled(fill, 3.0, with_alpha(color, 0.45));
    p.text(rect.center(), Align2::CENTER_CENTER, (spec.fmt)(*value), FontId::proportional(10.5), theme::TEXT);
    response
}

/// A flat selectable text button.
pub fn pill(ui: &mut Ui, on: bool, text: &str, color: Color32) -> Response {
    craft_gui::widgets::toggle_button(ui, on, text, color)
}
