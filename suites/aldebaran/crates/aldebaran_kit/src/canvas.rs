//! A fixed design size drawn at any window size: every position, length and font goes through
//! one uniform scale, centered in the window, so the whole panel grows and shrinks together.

use egui::{pos2, vec2, FontId, Pos2, Rect, Vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canvas {
    pub origin: Pos2,
    pub scale: f32,
}

impl Canvas {
    /// Fits a `design` size into `available`, centered.
    pub fn fit(available: Rect, design: Vec2) -> Self {
        let scale = (available.width() / design.x).min(available.height() / design.y).max(0.1);
        let size = design * scale;
        Self { origin: available.center() - size / 2.0, scale }
    }

    pub fn p(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    pub fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), vec2(w, h) * self.scale)
    }

    /// A design length in screen points.
    pub fn len(&self, v: f32) -> f32 {
        v * self.scale
    }

    pub fn font(&self, size: f32) -> FontId {
        FontId::proportional(size * self.scale)
    }

    pub fn mono(&self, size: f32) -> FontId {
        FontId::monospace(size * self.scale)
    }

    /// A screen position back in design coordinates.
    pub fn to_design(&self, p: Pos2) -> Pos2 {
        pos2((p.x - self.origin.x) / self.scale, (p.y - self.origin.y) / self.scale)
    }
}
