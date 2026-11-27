//! Small painted controls in the Session Series look (dark strips, amber light), working on
//! plain values rather than parameters: the session's settings aren't host parameters.

use breakers_kit::session as ss;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};

pub const BG: Color32 = ss::BG;
pub const STRIP: Color32 = ss::STRIP;
pub const STRIP_DARK: Color32 = ss::STRIP_DARK;
pub const TEXT: Color32 = ss::TEXT;
pub const LABEL: Color32 = ss::LABEL;
pub const DIM: Color32 = ss::DIM;
pub const AMBER: Color32 = ss::AMBER;
pub const RED: Color32 = ss::RED;
pub const YELLOW: Color32 = ss::YELLOW;
pub const LANE: Color32 = Color32::from_rgb(24, 25, 29);
pub const BUTTON: Color32 = Color32::from_rgb(50, 51, 56);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(64, 65, 71);

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

/// A color with a new alpha.
pub fn alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// `c` darkened toward black by `t` (0..1).
pub fn shade(c: Color32, t: f32) -> Color32 {
    let k = 1.0 - t.clamp(0.0, 1.0);
    Color32::from_rgb((c.r() as f32 * k) as u8, (c.g() as f32 * k) as u8, (c.b() as f32 * k) as u8)
}

/// A flat button; `lit` fills it with `color`. Returns the click response.
pub fn button(ui: &mut Ui, rect: Rect, text: &str, lit: bool, color: Color32, tip: &str) -> Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let p = ui.painter();
    let c = CornerRadius::same(3);
    let fill = if lit {
        color
    } else if resp.hovered() {
        BUTTON_HOVER
    } else {
        BUTTON
    };
    p.rect_filled(rect.expand(1.0), c, Color32::from_rgb(8, 8, 10));
    p.rect_filled(rect, c, fill);
    if !lit {
        p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + 1.0)), 0.0, Color32::from_white_alpha(16));
    }
    let ink = if lit { Color32::from_rgb(28, 18, 10) } else { LABEL };
    if !text.is_empty() {
        p.text(rect.center(), Align2::CENTER_CENTER, text, font((rect.height() * 0.52).min(12.0)), ink);
    }
    tip_if(resp, tip)
}

/// Symbols drawn as shapes (the built-in font has no arrows).
#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Undo,
    Redo,
    Left,
    Right,
    Up,
    Down,
    Menu,
    Close,
}

/// Draws a glyph centered in `rect`.
pub fn glyph(p: &Painter, rect: Rect, g: Glyph, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.32;
    let stroke = Stroke::new(1.6, color);
    let tri = |pts: [Vec2; 3]| Shape::convex_polygon(pts.iter().map(|v| c + *v * s).collect(), color, Stroke::NONE);
    match g {
        Glyph::Left => {
            p.add(tri([vec2(-0.8, 0.0), vec2(0.6, -0.8), vec2(0.6, 0.8)]));
        }
        Glyph::Right => {
            p.add(tri([vec2(0.8, 0.0), vec2(-0.6, -0.8), vec2(-0.6, 0.8)]));
        }
        Glyph::Up => {
            p.add(tri([vec2(0.0, -0.6), vec2(-0.8, 0.5), vec2(0.8, 0.5)]));
        }
        Glyph::Down => {
            p.add(tri([vec2(0.0, 0.6), vec2(-0.8, -0.5), vec2(0.8, -0.5)]));
        }
        Glyph::Menu => {
            for k in -1..=1 {
                let y = c.y + k as f32 * s * 0.65;
                p.line_segment([pos2(c.x - s, y), pos2(c.x + s, y)], stroke);
            }
        }
        Glyph::Close => {
            p.line_segment([c + vec2(-s, -s) * 0.7, c + vec2(s, s) * 0.7], stroke);
            p.line_segment([c + vec2(-s, s) * 0.7, c + vec2(s, -s) * 0.7], stroke);
        }
        Glyph::Undo | Glyph::Redo => {
            // A curved arrow: an arc with a head at its start
            let dir = if g == Glyph::Undo { 1.0 } else { -1.0 };
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.15 - 1.3 * i as f32 / 16.0);
                    c + vec2(dir * a.cos(), -a.sin() * 0.85 + 0.35) * s
                })
                .collect();
            let head = pts[0];
            p.add(Shape::line(pts, stroke));
            p.add(Shape::convex_polygon(vec![head + vec2(-dir * 0.55, -0.15) * s, head + vec2(dir * 0.45, -0.35) * s, head + vec2(0.0, 0.7) * s], color, Stroke::NONE));
        }
    }
}

/// A [`button`] with a glyph instead of text.
pub fn glyph_button(ui: &mut Ui, rect: Rect, g: Glyph, lit: bool, color: Color32, tip: &str) -> Response {
    let resp = button(ui, rect, "", lit, color, tip);
    glyph(ui.painter(), rect, g, if lit { Color32::from_rgb(28, 18, 10) } else { LABEL });
    resp
}

/// Adds a tooltip when tooltips are on.
pub fn tip_if(resp: Response, tip: &str) -> Response {
    if tip.is_empty() || !crate::session::read(&crate::session::registry().settings).tooltips {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// What a value control did this frame.
#[derive(Default, Clone, Copy)]
pub struct Change {
    /// A drag began (record an undo step).
    pub started: bool,
    pub changed: bool,
    /// A discrete change (click, wheel, reset): record an undo step before applying.
    pub discrete: bool,
}

/// A horizontal bar slider over `lo..hi` with the value printed on it. Drag to change (Shift
/// for fine), Ctrl+click or double-click resets to `default`, the wheel steps.
#[allow(clippy::too_many_arguments)]
pub fn bar(ui: &mut Ui, rect: Rect, value: &mut f32, lo: f32, hi: f32, default: f32, color: Color32, enabled: bool, text: &str, tip: &str) -> Change {
    let id = ui.next_auto_id();
    let resp = tip_if(ui.allocate_rect(rect, Sense::click_and_drag()), tip);
    let mut ch = Change::default();
    let span = hi - lo;
    if resp.drag_started() {
        ch.started = true;
        ui.data_mut(|d| d.insert_temp(id, *value));
    }
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let dx = resp.drag_delta().x * if fine { 0.15 } else { 1.0 };
        let v = (*value + dx / rect.width() * span).clamp(lo, hi);
        if v != *value {
            *value = v;
            ch.changed = true;
        }
    }
    let reset = resp.double_clicked() || (resp.clicked() && ui.input(|i| i.modifiers.command));
    if reset && *value != default {
        ch.discrete = true;
        *value = default;
        ch.changed = true;
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            let v = (*value + scroll.signum() * span * 0.01).clamp(lo, hi);
            if v != *value {
                ch.discrete = true;
                *value = v;
                ch.changed = true;
            }
        }
    }
    let p = ui.painter();
    let c = CornerRadius::same(3);
    p.rect_filled(rect, c, Color32::from_rgb(10, 10, 12));
    let t = ((*value - lo) / span).clamp(0.0, 1.0);
    let fill = Rect::from_min_max(rect.min, pos2(rect.min.x + rect.width() * t, rect.max.y));
    let col = if enabled { color } else { shade(color, 0.7) };
    p.rect_filled(fill, c, alpha(col, if enabled { 0.85 } else { 0.5 }));
    p.rect_stroke(rect, c, Stroke::new(1.0, Color32::from_white_alpha(14)), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font((rect.height() * 0.7).min(11.0)), if enabled { TEXT } else { DIM });
    ch
}

/// A knob for a 0..100 value, centered on `c` with radius `r`: drag up/down, Ctrl+click or
/// double-click for `default`, the wheel steps.
pub fn knob(ui: &mut Ui, c: Pos2, r: f32, value: &mut f32, default: f32, enabled: bool, tip: &str) -> Change {
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.2));
    let resp = tip_if(ui.allocate_rect(rect, Sense::click_and_drag()), tip);
    let mut ch = Change::default();
    if resp.drag_started() {
        ch.started = true;
    }
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let v = (*value - resp.drag_delta().y * if fine { 0.1 } else { 0.5 }).clamp(0.0, 100.0);
        if v != *value {
            *value = v;
            ch.changed = true;
        }
    }
    if (resp.double_clicked() || (resp.clicked() && ui.input(|i| i.modifiers.command))) && *value != default {
        ch.discrete = true;
        *value = default;
        ch.changed = true;
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            ch.discrete = true;
            *value = (*value + scroll.signum()).clamp(0.0, 100.0);
            ch.changed = true;
        }
    }
    let p = ui.painter();
    let sweep = std::f32::consts::PI * 1.5;
    let a0 = std::f32::consts::PI * 0.75;
    let arc = |from: f32, to: f32, rad: f32| -> Vec<Pos2> { (0..=24).map(|i| c + Vec2::angled(a0 + (from + (to - from) * i as f32 / 24.0) * sweep) * rad).collect() };
    p.add(Shape::line(arc(0.0, 1.0, r * 1.05), Stroke::new(2.5, Color32::from_rgb(10, 10, 12))));
    let t = *value / 100.0;
    if t > 0.0 {
        p.add(Shape::line(arc(0.0, t, r * 1.05), Stroke::new(2.5, if enabled { AMBER } else { DIM })));
    }
    p.circle_filled(c, r * 0.78, Color32::from_rgb(200, 202, 206));
    p.circle_filled(c - vec2(r * 0.12, r * 0.15), r * 0.55, Color32::from_rgb(226, 228, 232));
    let d = Vec2::angled(a0 + t * sweep);
    p.line_segment([c + d * r * 0.2, c + d * r * 0.72], Stroke::new(2.0, Color32::from_rgb(24, 24, 26)));
    ch
}

/// A segmented choice (one lit). Returns the index clicked.
pub fn segments(ui: &mut Ui, rect: Rect, labels: &[&str], current: usize, color: Color32, tip: &str) -> Option<usize> {
    let w = rect.width() / labels.len() as f32;
    let mut clicked = None;
    for (i, l) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w - 1.0, rect.height()));
        if button(ui, r, l, i == current, color, tip).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// The power symbol.
pub fn power_icon(p: &Painter, c: Pos2, r: f32, color: Color32) {
    let pts: Vec<Pos2> = (0..=20).map(|i| c + Vec2::angled(-std::f32::consts::FRAC_PI_2 + 0.6 + i as f32 / 20.0 * (std::f32::consts::TAU - 1.2)) * r).collect();
    p.add(Shape::line(pts, Stroke::new(1.6, color)));
    p.line_segment([c - vec2(0.0, r * 1.15), c - vec2(0.0, r * 0.3)], Stroke::new(1.6, color));
}

/// An eye (shown) or a crossed eye (hidden).
pub fn eye_icon(p: &Painter, c: Pos2, r: f32, open: bool, color: Color32) {
    let top: Vec<Pos2> = (0..=12).map(|i| {
        let t = i as f32 / 12.0;
        pos2(c.x - r + 2.0 * r * t, c.y - (t * std::f32::consts::PI).sin() * r * 0.55)
    }).collect();
    let bottom: Vec<Pos2> = top.iter().map(|q| pos2(q.x, 2.0 * c.y - q.y)).collect();
    p.add(Shape::line(top, Stroke::new(1.3, color)));
    p.add(Shape::line(bottom, Stroke::new(1.3, color)));
    p.circle_filled(c, r * 0.28, color);
    if !open {
        p.line_segment([c + vec2(-r, r * 0.8), c + vec2(r, -r * 0.8)], Stroke::new(1.5, color));
    }
}

/// A speaker (the level control).
pub fn speaker_icon(p: &Painter, c: Pos2, r: f32, color: Color32) {
    let body = vec![c + vec2(-r, -r * 0.35), c + vec2(-r * 0.4, -r * 0.35), c + vec2(r * 0.15, -r * 0.85), c + vec2(r * 0.15, r * 0.85), c + vec2(-r * 0.4, r * 0.35), c + vec2(-r, r * 0.35)];
    p.add(Shape::convex_polygon(body, color, Stroke::NONE));
    p.add(Shape::line((0..=8).map(|i| c + vec2(r * 0.25, 0.0) + Vec2::angled(-0.7 + 1.4 * i as f32 / 8.0) * r * 0.7).collect(), Stroke::new(1.2, color)));
}

/// A small waveform (the overlay control).
pub fn wave_icon(p: &Painter, rect: Rect, color: Color32) {
    let pts: Vec<Pos2> = (0..=28)
        .map(|i| {
            let t = i as f32 / 28.0;
            let env = (t * std::f32::consts::PI).sin();
            pos2(rect.left() + t * rect.width(), rect.center().y + (t * 37.0).sin() * env * rect.height() * 0.45)
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(1.3, color)));
}

/// Three dots stacked (the region menus' handles).
pub fn dots(p: &Painter, c: Pos2, color: Color32) {
    for k in -1..=1 {
        p.circle_filled(c + vec2(0.0, k as f32 * 3.5), 1.4, color);
    }
}

/// Text in a dark box.
pub fn readout(p: &Painter, rect: Rect, text: &str, color: Color32, size: f32) {
    p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(8, 8, 10));
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, Color32::from_white_alpha(18)), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font(size), color);
}

/// Hatching inside a rect (ignored stretches).
pub fn hatch(p: &Painter, rect: Rect, color: Color32) {
    let step = 8.0;
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        let a = pos2(x, rect.bottom());
        let b = pos2(x + rect.height(), rect.top());
        // Clip the segment to the rect
        let clip = |q: Pos2| -> Pos2 {
            if q.x < rect.left() {
                pos2(rect.left(), q.y - (rect.left() - q.x))
            } else if q.x > rect.right() {
                pos2(rect.right(), q.y + (q.x - rect.right()))
            } else {
                q
            }
        };
        let (a, b) = (clip(a), clip(b));
        if a.x <= b.x {
            p.line_segment([a, b], Stroke::new(1.0, color));
        }
        x += step;
    }
}
