//! Controls for values that live in the patch (not host parameters): knobs, sliders, toggles,
//! menus and small icon buttons. They work like the parameter controls: drag (Shift for fine),
//! wheel, double-click to reset.

use audiocrew_kit::theme::{mix, with_alpha, Palette};
use audiocrew_kit::widgets::arc;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Id, Order, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};
use std::f32::consts::PI;

const START: f32 = PI * 0.75;
const SWEEP: f32 = PI * 1.5;

/// How a patch value maps to the control's travel.
#[derive(Clone, Copy)]
pub enum Map {
    Lin(f32, f32),
    /// Logarithmic (both ends positive).
    Log(f32, f32),
}

impl Map {
    pub fn norm(self, v: f32) -> f32 {
        match self {
            Map::Lin(a, b) => ((v - a) / (b - a)).clamp(0.0, 1.0),
            Map::Log(a, b) => ((v.max(a).ln() - a.ln()) / (b.ln() - a.ln())).clamp(0.0, 1.0),
        }
    }

    pub fn value(self, n: f32) -> f32 {
        let n = n.clamp(0.0, 1.0);
        match self {
            Map::Lin(a, b) => a + (b - a) * n,
            Map::Log(a, b) => (a.ln() + (b.ln() - a.ln()) * n).exp(),
        }
    }
}

/// Drag/wheel/double-click handling for a value. Returns true when it changed.
pub fn drag_value(ui: &Ui, resp: &Response, v: &mut f32, map: Map, default: f32, pixels: f32, horizontal: bool) -> bool {
    let before = *v;
    let fine = ui.input(|i| i.modifiers.shift);
    if resp.dragged() {
        let d = if horizontal { resp.drag_delta().x } else { -resp.drag_delta().y };
        let n = map.norm(*v) + d / pixels * if fine { 0.12 } else { 1.0 };
        *v = map.value(n);
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            let n = map.norm(*v) + scroll.signum() * if fine { 0.002 } else { 0.012 };
            *v = map.value(n);
        }
    }
    if resp.double_clicked() || (resp.clicked() && ui.input(|i| i.modifiers.command)) {
        *v = default;
    }
    *v != before
}

/// A small knob for a patch value with its label above and value below.
#[allow(clippy::too_many_arguments)]
pub fn knob(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, v: &mut f32, map: Map, default: f32, text: &str, color: Color32, pal: &Palette, s: f32, bipolar: bool, enabled: bool) -> Response {
    let font = 11.0 * s;
    let label_h = font * 1.4;
    let value_h = font * 1.45;
    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + label_h), pos2(rect.right(), rect.bottom() - value_h));
    let d = body.width().min(body.height());
    let center = body.center();
    let knob_rect = Rect::from_center_size(center, vec2(d, d));
    let resp = ui.interact(knob_rect, ui.scope_id().with(("pknob", id)), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    if enabled {
        drag_value(ui, &resp, v, map, default, 180.0, false);
    }
    let active = enabled && (resp.hovered() || resp.dragged());
    let color = if enabled { color } else { pal.faint };
    let painter = ui.painter();
    let r = d / 2.0;
    let w = 3.5 * s;
    let tr = r - w * 0.5 - 1.0;
    painter.add(Shape::line(arc(center, tr, START, START + SWEEP), Stroke::new(w, pal.track)));
    let n = map.norm(*v);
    let from = START + if bipolar { SWEEP * 0.5 } else { 0.0 };
    let to = START + n * SWEEP;
    if (to - from).abs() > 1e-3 {
        painter.add(Shape::line(arc(center, tr, from, to), Stroke::new(w, color)));
    }
    let br = tr - w * 0.5 - 2.5 * s;
    painter.circle_filled(center, br, if active { mix(pal.panel_hi, color, 0.1) } else { pal.panel_hi });
    painter.circle_stroke(center, br, Stroke::new(1.0, if active { with_alpha(color, 0.8) } else { pal.border }));
    let dir = egui::Vec2::angled(to);
    painter.line_segment([center + dir * br * 0.3, center + dir * br * 0.9], Stroke::new(1.8 * s, if enabled { pal.text } else { pal.faint }));
    painter.text(pos2(rect.center().x, rect.top() + label_h * 0.5), Align2::CENTER_CENTER, label, FontId::proportional(font), if active { color } else if enabled { pal.muted } else { pal.faint });
    painter.text(pos2(rect.center().x, rect.bottom() - value_h * 0.5), Align2::CENTER_CENTER, text, FontId::proportional(font), if enabled { pal.text } else { pal.faint });
    resp
}

/// A compact horizontal slider for a patch value: label left, value right, bar below.
#[allow(clippy::too_many_arguments)]
pub fn slider(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, label: &str, v: &mut f32, map: Map, default: f32, text: &str, color: Color32, pal: &Palette, s: f32, bipolar: bool) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("pslider", id)), Sense::click_and_drag());
    drag_value(ui, &resp, v, map, default, rect.width().max(80.0) * 1.3, true);
    let active = resp.hovered() || resp.dragged();
    let painter = ui.painter();
    let font = FontId::proportional(10.5 * s);
    painter.text(pos2(rect.left() + 2.0 * s, rect.top() + 6.5 * s), Align2::LEFT_CENTER, label, font.clone(), if active { pal.text } else { pal.muted });
    painter.text(pos2(rect.right() - 2.0 * s, rect.top() + 6.5 * s), Align2::RIGHT_CENTER, text, font, pal.text);
    let bar = Rect::from_min_max(pos2(rect.left() + 2.0 * s, rect.bottom() - 5.0 * s), pos2(rect.right() - 2.0 * s, rect.bottom() - 1.5 * s));
    let cr = CornerRadius::same((2.0 * s) as u8);
    painter.rect_filled(bar, cr, pal.track);
    let n = map.norm(*v);
    let (a, b) = if bipolar { (0.5f32.min(n), 0.5f32.max(n)) } else { (0.0, n) };
    let fill = Rect::from_min_max(pos2(bar.left() + bar.width() * a, bar.top()), pos2(bar.left() + bar.width() * b, bar.bottom()));
    painter.rect_filled(fill, cr, color);
    resp
}

/// A toggle button (on = lit in `color`).
#[allow(clippy::too_many_arguments)]
pub fn toggle(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, text: &str, on: &mut bool, color: Color32, pal: &Palette, s: f32) -> Response {
    let resp = chip(ui, rect, id, text, *on, color, pal, s);
    if resp.clicked() {
        *on = !*on;
    }
    resp
}

/// A button that looks lit when `on`.
#[allow(clippy::too_many_arguments)]
pub fn chip(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, text: &str, on: bool, color: Color32, pal: &Palette, s: f32) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("chip", id)), Sense::click());
    let painter = ui.painter();
    let cr = CornerRadius::same((4.0 * s) as u8);
    let fill = if on { with_alpha(color, 0.28) } else if resp.hovered() { mix(pal.panel_hi, color, 0.12) } else { pal.panel_hi };
    painter.rect_filled(rect, cr, fill);
    painter.rect_stroke(rect, cr, Stroke::new(1.0, if on { color } else { pal.border }), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.5 * s), if on { color } else if resp.hovered() { pal.text } else { pal.muted });
    resp
}

/// Icons drawn with lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Pointer,
    Snap,
    SelectAll,
    Line,
    Arc,
    SCurve,
    Delete,
    Random,
    Double,
    Left,
    Right,
    Undo,
    Redo,
    More,
    Power,
    Plus,
    Close,
    Cog,
    Menu,
    Help,
    Arrow,
    Store,
    Solo,
}

pub fn draw_icon(painter: &egui::Painter, r: Rect, icon: Icon, color: Color32, s: f32) {
    let c = r.center();
    let h = r.height().min(r.width()) * 0.32;
    let st = Stroke::new(1.5 * s, color);
    let p = |x: f32, y: f32| pos2(c.x + x * h, c.y + y * h);
    match icon {
        Icon::Pointer => {
            painter.add(Shape::convex_polygon(vec![p(-0.6, -1.0), p(0.7, 0.25), p(0.05, 0.3), p(-0.3, 1.0)], color, Stroke::NONE));
        }
        Icon::Snap => {
            for i in -1..=1 {
                let f = i as f32 * 0.6;
                painter.line_segment([p(f, -1.0), p(f, 1.0)], Stroke::new(1.0 * s, color));
                painter.line_segment([p(-1.0, f), p(1.0, f)], Stroke::new(1.0 * s, color));
            }
        }
        Icon::SelectAll => {
            let rr = Rect::from_center_size(c, egui::vec2(1.8 * h, 1.6 * h));
            painter.rect_stroke(rr, CornerRadius::ZERO, Stroke::new(1.0 * s, color), StrokeKind::Inside);
            painter.circle_filled(p(-0.5, 0.3), 1.8 * s, color);
            painter.circle_filled(p(0.4, -0.3), 1.8 * s, color);
        }
        Icon::Line => {
            painter.line_segment([p(-1.0, 0.8), p(1.0, -0.8)], st);
        }
        Icon::Arc => {
            let pts: Vec<Pos2> = (0..=16).map(|i| {
                let t = i as f32 / 16.0;
                p(-1.0 + 2.0 * t, 0.8 - 1.6 * (1.0 - (1.0 - t) * (1.0 - t)))
            }).collect();
            painter.add(Shape::line(pts, st));
        }
        Icon::SCurve => {
            let pts: Vec<Pos2> = (0..=16).map(|i| {
                let t = i as f32 / 16.0;
                let y = t * t * (3.0 - 2.0 * t);
                p(-1.0 + 2.0 * t, 0.8 - 1.6 * y)
            }).collect();
            painter.add(Shape::line(pts, st));
        }
        Icon::Delete => {
            painter.line_segment([p(-0.7, -0.7), p(0.7, 0.7)], st);
            painter.line_segment([p(0.7, -0.7), p(-0.7, 0.7)], st);
        }
        Icon::Random => {
            let rr = Rect::from_center_size(c, egui::vec2(1.7 * h, 1.7 * h));
            painter.rect_stroke(rr, CornerRadius::same(2), Stroke::new(1.2 * s, color), StrokeKind::Inside);
            for (x, y) in [(-0.4, -0.4), (0.4, 0.4), (0.0, 0.0)] {
                painter.circle_filled(p(x, y), 1.4 * s, color);
            }
        }
        Icon::Double => {
            painter.text(c, Align2::CENTER_CENTER, "2x", FontId::proportional(10.0 * s), color);
        }
        Icon::Left | Icon::Right => {
            let d = if icon == Icon::Left { -1.0 } else { 1.0 };
            painter.add(Shape::line(vec![p(-0.4 * d, -0.8), p(0.5 * d, 0.0), p(-0.4 * d, 0.8)], st));
        }
        Icon::Undo | Icon::Redo => {
            let d = if icon == Icon::Undo { 1.0 } else { -1.0 };
            let pts: Vec<Pos2> = (0..=12).map(|i| {
                let a = PI * (0.1 + 0.9 * i as f32 / 12.0);
                p(d * 0.7 * a.cos(), 0.2 - 0.7 * a.sin())
            }).collect();
            let end = pts[pts.len() - 1];
            painter.add(Shape::line(pts, st));
            painter.line_segment([end, end + egui::vec2(0.0, 0.5 * h)], st);
            painter.line_segment([end, end + egui::vec2(d * 0.5 * h, 0.1 * h)], st);
        }
        Icon::More => {
            for x in [-0.6, 0.0, 0.6] {
                painter.circle_filled(p(x, 0.0), 1.6 * s, color);
            }
        }
        Icon::Power => {
            let pts: Vec<Pos2> = (0..=20).map(|i| {
                let a = -PI * 0.5 + PI * 0.2 + (PI * 1.6) * i as f32 / 20.0;
                p(0.8 * a.cos(), 0.8 * a.sin())
            }).collect();
            painter.add(Shape::line(pts, st));
            painter.line_segment([p(0.0, -1.0), p(0.0, -0.1)], st);
        }
        Icon::Plus => {
            painter.line_segment([p(-0.8, 0.0), p(0.8, 0.0)], st);
            painter.line_segment([p(0.0, -0.8), p(0.0, 0.8)], st);
        }
        Icon::Close => {
            painter.line_segment([p(-0.6, -0.6), p(0.6, 0.6)], st);
            painter.line_segment([p(0.6, -0.6), p(-0.6, 0.6)], st);
        }
        Icon::Cog => {
            painter.circle_stroke(c, 0.55 * h, st);
            for k in 0..8 {
                let a = k as f32 * PI / 4.0;
                painter.line_segment([c + egui::Vec2::angled(a) * 0.6 * h, c + egui::Vec2::angled(a) * 1.0 * h], st);
            }
        }
        Icon::Menu => {
            for y in [-0.6, 0.0, 0.6] {
                painter.line_segment([p(-0.8, y), p(0.8, y)], st);
            }
        }
        Icon::Help => {
            painter.text(c, Align2::CENTER_CENTER, "?", FontId::proportional(13.0 * s), color);
        }
        Icon::Arrow => {
            painter.add(Shape::line(vec![p(-0.7, -0.3), p(0.0, 0.4), p(0.7, -0.3)], st));
        }
        Icon::Store => {
            painter.line_segment([p(0.0, -0.9), p(0.0, 0.5)], st);
            painter.add(Shape::line(vec![p(-0.5, 0.0), p(0.0, 0.5), p(0.5, 0.0)], st));
            painter.line_segment([p(-0.8, 0.9), p(0.8, 0.9)], st);
        }
        Icon::Solo => {
            painter.text(c, Align2::CENTER_CENTER, "S", FontId::proportional(10.0 * s), color);
        }
    }
}

/// A square icon button.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, icon: Icon, on: bool, color: Color32, pal: &Palette, s: f32) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("icon", id)), Sense::click());
    let painter = ui.painter();
    let cr = CornerRadius::same((4.0 * s) as u8);
    if on {
        painter.rect_filled(rect, cr, with_alpha(color, 0.25));
        painter.rect_stroke(rect, cr, Stroke::new(1.0, color), StrokeKind::Inside);
    } else if resp.hovered() {
        painter.rect_filled(rect, cr, mix(pal.panel_hi, color, 0.15));
    }
    draw_icon(painter, rect, icon, if on { color } else if resp.hovered() { pal.text } else { pal.muted }, s);
    resp
}

/// A drop-down: a button showing `text`; while open, `contents` fills a popup below it.
/// Returns true while the popup is open.
#[allow(clippy::too_many_arguments)]
pub fn dropdown(ui: &mut Ui, rect: Rect, id: &str, text: &str, color: Color32, pal: &Palette, s: f32, width: f32, contents: impl FnOnce(&mut Ui) -> bool) -> Response {
    let popup_id = Id::unique(("dropdown", id));
    let resp = ui.interact(rect, ui.scope_id().with(("dropdown", id)), Sense::click());
    let painter = ui.painter();
    let cr = CornerRadius::same((4.0 * s) as u8);
    painter.rect_filled(rect, cr, if resp.hovered() { mix(pal.panel_hi, color, 0.12) } else { pal.panel_hi });
    painter.rect_stroke(rect, cr, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    painter.text(pos2(rect.left() + 6.0 * s, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(11.0 * s), pal.text);
    draw_icon(painter, Rect::from_center_size(pos2(rect.right() - 8.0 * s, rect.center().y), egui::vec2(10.0 * s, 10.0 * s)), Icon::Arrow, pal.muted, s * 0.8);
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(popup_id).unwrap_or(false));
    if resp.clicked() {
        open = !open;
    }
    if open {
        let area = egui::Area::new(popup_id).order(Order::Foreground).fixed_pos(rect.left_bottom() + egui::vec2(0.0, 2.0)).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(width);
                ui.set_max_width(width.max(rect.width()));
                egui::ScrollArea::vertical().max_height(420.0 * s).show(ui, contents)
            })
        });
        let chosen = area.inner.inner.inner;
        let clicked_outside = ui.input(|i| i.pointer.any_pressed()) && !area.response.rect.contains(ui.input(|i| i.pointer.interact_pos().unwrap_or_default())) && !resp.clicked();
        if chosen || clicked_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(popup_id, open));
    resp
}

/// One line in a popup list. Returns true when clicked.
pub fn menu_item(ui: &mut Ui, text: &str, selected: bool, color: Color32) -> bool {
    let rt = if selected { egui::RichText::new(text).color(color) } else { egui::RichText::new(text) };
    ui.add(egui::Button::selectable(selected, rt).frame(false)).clicked()
}

/// A small value box dragged sideways (for numbers like Hz rates).
#[allow(clippy::too_many_arguments)]
pub fn value_box(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, v: &mut f32, map: Map, default: f32, text: &str, pal: &Palette, s: f32) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(("vbox", id)), Sense::click_and_drag());
    drag_value(ui, &resp, v, map, default, 300.0, true);
    let painter = ui.painter();
    let cr = CornerRadius::same((4.0 * s) as u8);
    painter.rect_filled(rect, cr, if resp.hovered() || resp.dragged() { pal.panel_hi } else { pal.display });
    painter.rect_stroke(rect, cr, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.0 * s), pal.text);
    resp
}
