//! Segment displays (LED or VFD style readouts).

use super::{drive, Axis};
use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

/// A seven-segment display with a decimal point per digit and a few extra glyphs (`/` is drawn
/// as a diagonal, so note values like `1/8d` read naturally).
#[derive(Debug, Clone, Copy)]
pub struct SegmentDisplay {
    /// Lit segment color.
    pub on: Color32,
    /// Brightness of unlit segments (0 = invisible), like the ghost segments of real displays.
    pub ghost: f32,
    pub background: Color32,
    /// Number of digit cells; text is right-aligned.
    pub digits: usize,
    /// Forward lean of the digits (0 = upright).
    pub slant: f32,
}

impl Default for SegmentDisplay {
    fn default() -> Self {
        Self { on: Color32::from_rgb(255, 72, 40), ghost: 0.07, background: Color32::from_rgb(18, 8, 6), digits: 4, slant: 0.08 }
    }
}

// Segment bits: a b c d e f g
const A: u8 = 1;
const B: u8 = 2;
const C: u8 = 4;
const D: u8 = 8;
const E: u8 = 16;
const F: u8 = 32;
const G: u8 = 64;

fn glyph(c: char) -> u8 {
    match c.to_ascii_lowercase() {
        '0' => A | B | C | D | E | F,
        '1' => B | C,
        '2' => A | B | D | E | G,
        '3' => A | B | C | D | G,
        '4' => B | C | F | G,
        '5' | 's' => A | C | D | F | G,
        '6' => A | C | D | E | F | G,
        '7' => A | B | C,
        '8' => A | B | C | D | E | F | G,
        '9' => A | B | C | D | F | G,
        'a' => A | B | C | E | F | G,
        'b' => C | D | E | F | G,
        'c' => D | E | G,
        'd' => B | C | D | E | G,
        'e' => A | D | E | F | G,
        'f' => A | E | F | G,
        'g' => A | C | D | E | F,
        'h' => C | E | F | G,
        'i' => E,
        'j' => B | C | D,
        'l' => D | E | F,
        'n' => C | E | G,
        'o' => C | D | E | G,
        'p' => A | B | E | F | G,
        'q' => A | B | C | F | G,
        'r' => E | G,
        't' => D | E | F | G,
        'u' => C | D | E,
        'y' => B | C | D | F | G,
        '-' => G,
        '_' => D,
        _ => 0,
    }
}

impl SegmentDisplay {
    /// Draws `text` into `rect` (background included).
    pub fn paint(&self, painter: &Painter, rect: Rect, text: &str) {
        painter.rect_filled(rect, CornerRadius::same((rect.height() * 0.06) as u8), self.background);
        painter.rect_stroke(rect, CornerRadius::same((rect.height() * 0.06) as u8), Stroke::new(rect.height() * 0.03, Color32::from_black_alpha(160)), StrokeKind::Inside);

        // Split into cells: a '.' lights the previous cell's decimal point
        let mut cells: Vec<(char, bool)> = Vec::new();
        for ch in text.chars() {
            if ch == '.' {
                match cells.last_mut() {
                    Some(last) if !last.1 => last.1 = true,
                    _ => cells.push((' ', true)),
                }
            } else {
                cells.push((ch, false));
            }
        }
        let skip = cells.len().saturating_sub(self.digits);
        let cells = &cells[skip..];
        let pad = self.digits - cells.len();

        let inner = rect.shrink2(vec2(rect.width() * 0.05, rect.height() * 0.14));
        let cell_w = inner.width() / self.digits as f32;
        let ghost = self.on.gamma_multiply(self.ghost);
        for i in 0..self.digits {
            let (ch, dot) = if i < pad { (' ', false) } else { cells[i - pad] };
            let cell = Rect::from_min_size(pos2(inner.left() + i as f32 * cell_w, inner.top()), vec2(cell_w, inner.height()));
            self.paint_cell(painter, cell, ch, dot, ghost);
        }
    }

    fn paint_cell(&self, painter: &Painter, cell: Rect, ch: char, dot: bool, ghost: Color32) {
        let w = cell.width() * 0.62;
        let h = cell.height();
        let t = w * 0.2;
        let origin = cell.left_top() + vec2(cell.width() * 0.12, 0.0);
        let slant = self.slant;
        // Design coordinates (x right, y down) to screen, leaning forward
        let p = |x: f32, y: f32| -> Pos2 { origin + vec2(x + (h - y) * slant, y) };
        let bits = glyph(ch);
        let half = h / 2.0;
        let gap = t * 0.15;
        let horizontal = |y: f32| vec![p(gap + t * 0.5, y), p(gap + t, y - t / 2.0), p(w - gap - t, y - t / 2.0), p(w - gap - t * 0.5, y), p(w - gap - t, y + t / 2.0), p(gap + t, y + t / 2.0)];
        let vertical = |x: f32, y0: f32, y1: f32| vec![p(x, y0 + gap + t * 0.5), p(x + t / 2.0, y0 + gap + t), p(x + t / 2.0, y1 - gap - t), p(x, y1 - gap - t * 0.5), p(x - t / 2.0, y1 - gap - t), p(x - t / 2.0, y0 + gap + t)];
        let segments = [
            (A, horizontal(t / 2.0)),
            (B, vertical(w - t / 2.0, t / 2.0, half)),
            (C, vertical(w - t / 2.0, half, h - t / 2.0)),
            (D, horizontal(h - t / 2.0)),
            (E, vertical(t / 2.0, half, h - t / 2.0)),
            (F, vertical(t / 2.0, t / 2.0, half)),
            (G, horizontal(half)),
        ];
        for (bit, pts) in segments {
            let lit = bits & bit != 0;
            if lit {
                // Soft glow behind lit segments
                let glow = pts.clone();
                painter.add(Shape::convex_polygon(glow, Color32::TRANSPARENT, Stroke::new(t * 0.8, self.on.gamma_multiply(0.12))));
            }
            painter.add(Shape::convex_polygon(pts, if lit { self.on } else { ghost }, Stroke::NONE));
        }
        if ch == '/' {
            painter.line_segment([p(t * 0.4, h - t * 0.4), p(w - t * 0.4, t * 0.4)], Stroke::new(t * 0.9, self.on));
        }
        let dp = p(w + t * 0.9, h - t / 2.0);
        painter.circle_filled(dp, t * 0.55, if dot { self.on } else { ghost });
    }
}

/// A segment display bound to a parameter: drag it vertically (or use the wheel, double-click
/// to type, Ctrl+click to reset) like a knob.
pub struct SegmentReadout<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    display: SegmentDisplay,
    text: Option<String>,
}

impl<'a, P: Param> SegmentReadout<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>, display: SegmentDisplay) -> Self {
        Self { param, setter, display, text: None }
    }

    /// Shows this text instead of the parameter's value.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let travel = match self.param.step_count() {
            Some(steps) if steps <= 40 => 14.0 * steps as f32,
            _ => 300.0,
        };
        drive(ui, &response, self.param, self.setter, Axis::Vertical, travel);
        let text = self.text.unwrap_or_else(|| self.param.normalized_value_to_string(self.param.unmodulated_normalized_value(), false));
        self.display.paint(ui.painter(), rect, &text);
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_have_glyphs() {
        for c in "0123456789-".chars() {
            assert_ne!(glyph(c), 0, "{c}");
        }
        assert_eq!(glyph('8'), 127);
        assert_eq!(glyph(' '), 0);
    }
}
