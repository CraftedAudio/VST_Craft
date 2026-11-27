//! The Aldebaran mark: the "A" of a constellation (the V of the Hyades with its crossbar) in a
//! navy disc, with the orange star at its foot.

use crate::theme::{self, with_alpha};
use egui::{vec2, Color32, Painter, Pos2, Stroke};

const DISC: Color32 = Color32::from_rgb(0x1c, 0x22, 0x50);
const LINE: Color32 = Color32::from_rgb(0x92, 0x94, 0xa2);

/// Draws the mark centered at `c` with disc radius `r`.
pub fn draw(painter: &Painter, c: Pos2, r: f32) {
    painter.circle_filled(c, r, DISC);
    let at = |x: f32, y: f32| c + vec2(x, y) * r;
    let top = at(0.0, -0.583);
    let left = at(-0.292, 0.083);
    let right = at(0.292, 0.083);
    let foot = at(0.5, 0.542);
    let star = at(-0.5, 0.542);
    let line = Stroke::new((r * 0.047).max(1.0), LINE);
    for (a, b) in [(top, left), (left, star), (top, right), (right, foot), (left, right)] {
        painter.line_segment([a, b], line);
    }
    let dot = (r * 0.068).max(1.2);
    for p in [top, left, right, foot] {
        painter.circle_filled(p, dot, Color32::WHITE);
    }
    painter.circle_filled(star, r * 0.27, with_alpha(theme::ACCENT, 0.25));
    painter.circle_filled(star, r * 0.156, theme::ACCENT);
}
