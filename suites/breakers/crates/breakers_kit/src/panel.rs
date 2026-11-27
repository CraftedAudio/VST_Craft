//! The front panel: fixed design coordinates scaled to the window, and faceplate painting.
//!
//! Lay a panel out the way the hardware is drawn: pick a design size (for example 1000 x 360
//! for a 2U rack unit) and place everything in those units. [`Panel::fit`] scales the design to
//! the window, keeping its aspect ratio and centering it, so resizing the window zooms the whole
//! unit instead of rearranging it.
//!
//! ```ignore
//! let panel = Panel::fit(ui.max_rect(), vec2(1000.0, 360.0));
//! let painter = ui.painter();
//! panel.backdrop(painter, Color32::BLACK);
//! FACEPLATE.paint(painter, &panel);
//! panel.screws(painter, 18.0, 6.0);
//! panel.label(painter, 120.0, 60.0, "INPUT", 11.0, FACEPLATE.ink);
//! HwKnob::new(&params.input, &setter).show(ui, panel.square(120.0, 110.0, 70.0));
//! ```

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

/// A panel placed in the window: design coordinates map to screen coordinates.
#[derive(Debug, Clone, Copy)]
pub struct Panel {
    /// The panel's area on screen.
    pub rect: Rect,
    /// Screen points per design unit.
    pub scale: f32,
    /// The design size the panel is laid out in.
    pub design: Vec2,
}

impl Panel {
    /// Fits a panel of `design` size into `available`, centered, keeping the aspect ratio.
    pub fn fit(available: Rect, design: Vec2) -> Self {
        let scale = (available.width() / design.x).min(available.height() / design.y).max(1e-3);
        let size = design * scale;
        Self { rect: Rect::from_center_size(available.center(), size), scale, design }
    }

    /// A design-space point on screen.
    pub fn pos(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + vec2(x, y) * self.scale
    }

    /// A design-space rectangle on screen (top-left corner and size).
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pos(x, y), vec2(w, h) * self.scale)
    }

    /// A square of side `size` centered on a design-space point (the usual knob footprint).
    pub fn square(&self, cx: f32, cy: f32, size: f32) -> Rect {
        Rect::from_center_size(self.pos(cx, cy), Vec2::splat(size * self.scale))
    }

    /// A design-space length on screen.
    pub fn len(&self, v: f32) -> f32 {
        v * self.scale
    }

    /// A proportional font of design size `size`.
    pub fn font(&self, size: f32) -> FontId {
        FontId::proportional(size * self.scale)
    }

    /// Fills the window area around the panel (the letterbox).
    pub fn backdrop(&self, painter: &Painter, color: Color32) {
        painter.rect_filled(painter.clip_rect(), 0.0, color);
    }

    /// Silkscreen text centered on a design-space point.
    pub fn label(&self, painter: &Painter, x: f32, y: f32, text: &str, size: f32, color: Color32) {
        painter.text(self.pos(x, y), Align2::CENTER_CENTER, text, self.font(size), color);
    }

    /// Silkscreen text with explicit alignment.
    pub fn text(&self, painter: &Painter, x: f32, y: f32, align: Align2, text: &str, font: FontId, color: Color32) {
        painter.text(self.pos(x, y), align, text, font, color);
    }

    /// A printed line between two design-space points.
    pub fn line(&self, painter: &Painter, from: (f32, f32), to: (f32, f32), width: f32, color: Color32) {
        painter.line_segment([self.pos(from.0, from.1), self.pos(to.0, to.1)], Stroke::new(self.len(width), color));
    }

    /// A printed section outline with its title set into the top edge.
    pub fn section(&self, painter: &Painter, area: Rect, title: &str, size: f32, color: Color32, background: Color32) {
        let r = self.rect(area.min.x, area.min.y, area.width(), area.height());
        painter.rect_stroke(r, CornerRadius::same(self.len(4.0) as u8), Stroke::new(self.len(1.0), color), StrokeKind::Inside);
        if !title.is_empty() {
            let galley = painter.layout_no_wrap(title.to_owned(), self.font(size), color);
            let pad = self.len(5.0);
            let at = pos2(r.center().x - galley.size().x / 2.0, r.top() - galley.size().y / 2.0);
            painter.rect_filled(Rect::from_min_size(at - vec2(pad, 0.0), galley.size() + vec2(2.0 * pad, 0.0)), 0.0, background);
            painter.galley(at, galley, color);
        }
    }

    /// A screw head at a design-space point (`radius` in design units).
    pub fn screw(&self, painter: &Painter, x: f32, y: f32, radius: f32) {
        let c = self.pos(x, y);
        let r = self.len(radius);
        painter.circle_filled(c + vec2(r * 0.12, r * 0.18), r * 1.08, Color32::from_black_alpha(90));
        painter.circle_filled(c, r, Color32::from_gray(150));
        painter.circle_filled(c - vec2(r * 0.2, r * 0.25), r * 0.7, Color32::from_gray(185));
        painter.circle_stroke(c, r, Stroke::new(self.len(0.6), Color32::from_gray(80)));
        // Phillips slot, turned a little so a row of screws doesn't look stamped
        let a = (x * 0.37 + y * 0.11).sin() * 0.6;
        for d in [Vec2::angled(a), Vec2::angled(a + std::f32::consts::FRAC_PI_2)] {
            painter.line_segment([c - d * r * 0.6, c + d * r * 0.6], Stroke::new(r * 0.22, Color32::from_gray(70)));
        }
    }

    /// Screws in the four corners, `inset` design units from the edges.
    pub fn screws(&self, painter: &Painter, inset: f32, radius: f32) {
        let (w, h) = (self.design.x, self.design.y);
        for (x, y) in [(inset, inset), (w - inset, inset), (inset, h - inset), (w - inset, h - inset)] {
            self.screw(painter, x, y, radius);
        }
    }
}

/// Snaps the plugin window back to the panel's proportions after the user resizes it, keeping
/// the new width. `design` is the panel's design size and `extra_height` anything of fixed
/// height stacked with it (such as a toolbar). Call it once per frame. Each window size is only
/// corrected once, so hosts that refuse the resize aren't asked again and again.
pub fn keep_aspect(ui: &egui::Ui, design: Vec2, extra_height: f32) {
    if ui.input(|i| i.pointer.any_down()) {
        return;
    }
    let size = ui.ctx().content_rect().size();
    let want = vec2(size.x, (size.x * design.y / design.x + extra_height).round());
    if (want.y - size.y).abs() < 2.0 {
        return;
    }
    let id = egui::Id::unique("breakers_keep_aspect");
    if ui.ctx().data(|d| d.get_temp::<Vec2>(id)) == Some(size) {
        return;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, size));
    ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
}

/// The surface finish of a faceplate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Finish {
    /// Plain paint or anodizing.
    Flat,
    /// Brushed aluminum: fine horizontal grain.
    Brushed,
    /// Satin: a soft top-to-bottom sheen.
    Satin,
}

/// How a faceplate looks.
#[derive(Debug, Clone, Copy)]
pub struct Faceplate {
    pub base: Color32,
    /// Silkscreen (label) color.
    pub ink: Color32,
    /// Accent ink, e.g. red markings or section titles.
    pub accent: Color32,
    pub finish: Finish,
    /// Corner radius in design units.
    pub corner: f32,
}

impl Faceplate {
    /// Paints the faceplate over the whole panel.
    pub fn paint(&self, painter: &Painter, panel: &Panel) {
        self.paint_area(painter, panel, Rect::from_min_size(Pos2::ZERO, panel.design));
    }

    /// Paints the faceplate over a design-space area (for units with several plates or a
    /// recessed sub-panel).
    pub fn paint_area(&self, painter: &Painter, panel: &Panel, area: Rect) {
        let r = panel.rect(area.min.x, area.min.y, area.width(), area.height());
        let corner = CornerRadius::same(panel.len(self.corner).min(255.0) as u8);
        painter.rect_filled(r, corner, self.base);
        match self.finish {
            Finish::Flat => {}
            Finish::Satin => {
                let top = Color32::from_white_alpha(28);
                let bottom = Color32::from_black_alpha(40);
                painter.add(vertical_gradient(r.shrink(panel.len(self.corner) * 0.3), top, bottom));
            }
            Finish::Brushed => {
                // Grain lines with pseudo-random brightness, about one per screen point and a half
                let spacing = 1.0f32.max(panel.len(0.6));
                let lines = (r.height() / spacing) as usize;
                let inset = panel.len(self.corner) * 0.3;
                for i in 0..lines {
                    let y = r.top() + (i as f32 + 0.5) * spacing;
                    let h = hash(i as u32);
                    let color = if h > 0.5 {
                        Color32::from_white_alpha(((h - 0.5) * 18.0) as u8)
                    } else {
                        Color32::from_black_alpha(((0.5 - h) * 18.0) as u8)
                    };
                    painter.line_segment([pos2(r.left() + inset, y), pos2(r.right() - inset, y)], Stroke::new(spacing * 0.6, color));
                }
            }
        }
        // Bevel: light top/left edge, dark bottom/right
        let w = panel.len(1.5);
        painter.rect_stroke(r, corner, Stroke::new(w, Color32::from_black_alpha(140)), StrokeKind::Inside);
        let hi = Stroke::new(w, Color32::from_white_alpha(40));
        let rr = r.shrink(w);
        painter.line_segment([rr.left_top() + vec2(panel.len(self.corner), 0.0), rr.right_top() - vec2(panel.len(self.corner), 0.0)], hi);
        painter.line_segment([rr.left_top() + vec2(0.0, panel.len(self.corner)), rr.left_bottom() - vec2(0.0, panel.len(self.corner))], hi);
    }
}

/// A rectangle shaded from `top` to `bottom`.
pub fn vertical_gradient(r: Rect, top: Color32, bottom: Color32) -> Shape {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    Shape::mesh(mesh)
}

/// A stable pseudo-random value in 0..1.
pub(crate) fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_the_aspect_ratio_and_centers_the_panel() {
        let p = Panel::fit(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 300.0)), vec2(800.0, 400.0));
        assert!((p.scale - 0.75).abs() < 1e-6);
        assert!((p.rect.width() - 600.0).abs() < 1e-3 && (p.rect.height() - 300.0).abs() < 1e-3);
        assert!((p.rect.center().x - 600.0).abs() < 1e-3);
        let r = p.rect(400.0, 200.0, 40.0, 20.0);
        assert!((r.min.x - 600.0).abs() < 1e-3 && (r.width() - 30.0).abs() < 1e-3);
    }
}
