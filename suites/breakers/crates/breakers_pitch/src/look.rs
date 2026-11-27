//! The studio look B-Pitch and B-Pitch RT share: a graphite rack in the family of the
//! Breakers mastering units, amber readouts, and a dark display screen for pitch.
//!
//! Pitch colors follow the classic tuner convention: the detected (sung) pitch is orange, the
//! corrected pitch green.

use breakers_kit::controls::SegmentDisplay;
use breakers_kit::{Faceplate, Finish, Panel};
use craft_tune::grid::Rule;
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};

pub const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(30, 31, 34), ink: Color32::from_rgb(214, 210, 200), accent: Color32::from_rgb(240, 170, 50), finish: Finish::Brushed, corner: 6.0 };
pub const INK: Color32 = FACEPLATE.ink;
pub const DIM: Color32 = Color32::from_rgb(130, 126, 118);
pub const AMBER: Color32 = Color32::from_rgb(250, 176, 52);
pub const RED: Color32 = Color32::from_rgb(255, 70, 46);
pub const INSET: Color32 = Color32::from_rgb(12, 12, 13);
/// The display screen.
pub const SCREEN: Color32 = Color32::from_rgb(11, 13, 16);
pub const SCREEN_LINE: Color32 = Color32::from_rgb(30, 34, 40);
pub const SCREEN_TEXT: Color32 = Color32::from_rgb(150, 156, 166);
/// Sung pitch, corrected pitch.
pub const DETECTED: Color32 = Color32::from_rgb(255, 150, 40);
pub const CORRECTED: Color32 = Color32::from_rgb(90, 222, 120);
/// Natural vibrato highlights.
pub const VIBRATO: Color32 = Color32::from_rgb(230, 60, 60);
/// Bypassed notes.
pub const BYPASS: Color32 = Color32::from_rgb(90, 160, 235);
pub const READOUT: SegmentDisplay = SegmentDisplay { on: AMBER, ghost: 0.07, background: Color32::from_rgb(10, 8, 6), digits: 5, slant: 0.0 };
pub const GREEN_READOUT: SegmentDisplay = SegmentDisplay { on: CORRECTED, ghost: 0.07, background: Color32::from_rgb(6, 10, 7), digits: 4, slant: 0.0 };

/// The mark for a rule, drawn in `r` (a key's rule cell).
pub fn rule_mark(painter: &Painter, r: Rect, rule: Rule, hot: bool) {
    let c = r.center();
    let s = r.width().min(r.height()) * 0.36;
    let dim = if hot { 1.0 } else { 0.85 };
    match rule {
        Rule::Legal => {
            painter.circle_filled(c, s * 0.75, CORRECTED.gamma_multiply(dim));
        }
        Rule::Illegal => {
            let k = s * 0.6;
            let st = Stroke::new((s * 0.32).max(1.0), RED.gamma_multiply(dim));
            painter.line_segment([c + vec2(-k, -k), c + vec2(k, k)], st);
            painter.line_segment([c + vec2(-k, k), c + vec2(k, -k)], st);
        }
        Rule::Up | Rule::Down => {
            let d = if rule == Rule::Up { -1.0 } else { 1.0 };
            let pts = vec![c + vec2(0.0, d * s), c + vec2(-s * 0.85, -d * s * 0.6), c + vec2(s * 0.85, -d * s * 0.6)];
            painter.add(Shape::convex_polygon(pts, AMBER.gamma_multiply(dim), Stroke::NONE));
        }
        Rule::Bypass => {
            painter.circle_stroke(c, s * 0.7, Stroke::new((s * 0.3).max(1.0), BYPASS.gamma_multiply(dim)));
        }
    }
}

/// A lamp button not bound to a parameter.
pub fn lamp(ui: &mut Ui, rect: Rect, text: &str, lit: bool, color: Color32) -> Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let painter = ui.painter();
    let s = rect.width().min(rect.height());
    let corner = CornerRadius::same((s * 0.12) as u8);
    painter.rect_filled(rect.translate(vec2(0.04, 0.07) * s), corner, Color32::from_black_alpha(110));
    painter.rect_filled(rect, corner, Color32::from_gray(35));
    let cap = rect.shrink(s * if resp.is_pointer_button_down_on() { 0.12 } else { 0.08 });
    painter.rect_filled(cap, corner, if lit { color } else { color.gamma_multiply(0.22) });
    if lit {
        painter.rect_stroke(cap.expand(s * 0.06), corner, Stroke::new(s * 0.12, color.gamma_multiply(0.22)), StrokeKind::Middle);
    }
    painter.rect_filled(Rect::from_min_size(cap.min, vec2(cap.width(), cap.height() * 0.45)).shrink(s * 0.04), corner, Color32::from_white_alpha(if lit { 50 } else { 18 }));
    painter.rect_stroke(cap, corner, Stroke::new(s * 0.03, Color32::from_black_alpha(140)), StrokeKind::Inside);
    let ink = if lit { Color32::from_gray(25) } else { Color32::from_gray(170) };
    painter.text(cap.center(), Align2::CENTER_CENTER, text, FontId::proportional((s * 0.36).clamp(7.0, 13.0)), ink);
    resp
}

/// A lettered display box (click and right-click). Returns its response.
pub fn text_box(ui: &mut Ui, r: Rect, text: &str, color: Color32, font: f32, tip: &str) -> Response {
    let resp = ui.allocate_rect(r, Sense::click());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(2), READOUT.background);
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::monospace(font), color);
    if resp.hovered() {
        painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.0, color.gamma_multiply(0.6)), StrokeKind::Outside);
    }
    resp
}

/// A label above a control, in faceplate ink.
pub fn caption(panel: &Panel, painter: &Painter, x: f32, y: f32, text: &str) {
    panel.text(painter, x, y, Align2::CENTER_CENTER, text, panel.font(8.5), INK);
}

/// A horizontal LED meter from `lo` to `hi` dB filling to `db`.
pub fn hbar(painter: &Painter, r: Rect, db: f32, lo: f32, hi: f32) {
    painter.rect_filled(r.expand(1.5), 2.0, INSET);
    let segments = 28;
    let w = r.width() / segments as f32;
    for k in 0..segments {
        let top = lo + (hi - lo) * (k + 1) as f32 / segments as f32;
        let lit = db >= top - (hi - lo) / segments as f32 * 0.5;
        let color = if k >= segments - 2 { RED } else { AMBER };
        let seg = Rect::from_min_size(Pos2::new(r.left() + k as f32 * w + 0.6, r.top()), vec2(w - 1.2, r.height()));
        painter.rect_filled(seg, 1.0, if lit { color } else { color.gamma_multiply(0.09) });
    }
}

/// A screen area: dark glass with a thin bezel.
pub fn screen(painter: &Painter, r: Rect, scale: f32) {
    painter.rect_filled(r.expand(3.0 * scale), CornerRadius::same((4.0 * scale) as u8), Color32::from_gray(8));
    painter.rect_filled(r, CornerRadius::same((2.0 * scale) as u8), SCREEN);
    painter.rect_stroke(r.expand(3.0 * scale), CornerRadius::same((4.0 * scale) as u8), Stroke::new(scale, Color32::from_black_alpha(180)), StrokeKind::Inside);
}
