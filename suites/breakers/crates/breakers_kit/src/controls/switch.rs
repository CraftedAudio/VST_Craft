//! Toggle switches and lamp push buttons.

use super::{set_once, step_of, value_tip};
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::prelude::*;

/// A bat-handle toggle switch for a bool or a 2-3 position enum. The highest value is up (or
/// right). Clicking the upper half moves one position up, the lower half one down; a
/// two-position switch simply flips.
pub struct Toggle<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    horizontal: bool,
    inverted: bool,
}

impl<'a, P: Param> Toggle<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>) -> Self {
        Self { param, setter, horizontal: false, inverted: false }
    }

    /// Lever moves left/right.
    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }

    /// The highest value is down (or left).
    pub fn inverted(mut self) -> Self {
        self.inverted = true;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let response = ui.allocate_rect(rect, Sense::click());
        let (index, steps) = step_of(self.param);
        if response.clicked() {
            let modifiers = ui.input(|i| i.modifiers);
            let target = if modifiers.command {
                self.param.default_normalized_value()
            } else if steps == 1 {
                if index == 0 { 1.0 } else { 0.0 }
            } else {
                let pointer = response.interact_pointer_pos().unwrap_or(rect.center());
                let mut toward_max = if self.horizontal { pointer.x > rect.center().x } else { pointer.y < rect.center().y };
                if self.inverted {
                    toward_max = !toward_max;
                }
                let i = if toward_max { (index + 1).min(steps) } else { index.saturating_sub(1) };
                i as f32 / steps as f32
            };
            set_once(self.setter, self.param, target);
        }

        let painter = ui.painter_at(rect);
        let c = rect.center();
        let s = rect.width().min(rect.height()) / 2.0;
        // Hex nut and washer
        painter.circle_filled(c + vec2(0.05, 0.08) * s, s * 0.42, Color32::from_black_alpha(100));
        painter.circle_filled(c, s * 0.42, Color32::from_gray(120));
        let hex: Vec<Pos2> = (0..6).map(|i| c + Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_3 + 0.52) * s * 0.34).collect();
        painter.add(Shape::convex_polygon(hex, Color32::from_gray(175), Stroke::new(s * 0.03, Color32::from_gray(90))));
        painter.circle_filled(c, s * 0.14, Color32::from_gray(60));

        // Lever: -1 = toward the minimum, 0 = center, 1 = toward the maximum
        let t = if steps == 0 { 0.0 } else { index as f32 / steps as f32 * 2.0 - 1.0 };
        let mut along = if self.horizontal { vec2(1.0, 0.0) } else { vec2(0.0, -1.0) };
        if self.inverted {
            along = -along;
        }
        let tip = c + along * t * s * 0.9;
        if t.abs() < 0.01 {
            // Pointing at the viewer
            painter.circle_filled(c, s * 0.2, Color32::from_gray(215));
            painter.circle_filled(c - vec2(0.05, 0.06) * s, s * 0.08, Color32::from_white_alpha(140));
        } else {
            painter.line_segment([c + vec2(0.06, 0.1) * s, tip + vec2(0.06, 0.1) * s], Stroke::new(s * 0.2, Color32::from_black_alpha(90)));
            painter.line_segment([c, tip], Stroke::new(s * 0.18, Color32::from_gray(200)));
            painter.circle_filled(tip, s * 0.16, Color32::from_gray(225));
            painter.circle_filled(tip - vec2(0.04, 0.05) * s, s * 0.06, Color32::from_white_alpha(160));
        }
        value_tip(ui, &response, self.param);
        response
    }
}

/// A push button with a built-in lamp, lit while the parameter is on (any value above the
/// minimum). Clicking steps through the values, so a bool simply toggles.
pub struct LampButton<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    lamp: Color32,
    text: &'a str,
    round: bool,
    select: Option<usize>,
}

impl<'a, P: Param> LampButton<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>) -> Self {
        Self { param, setter, lamp: Color32::from_rgb(255, 70, 50), text: "", round: false, select: None }
    }

    pub fn lamp(mut self, color: Color32) -> Self {
        self.lamp = color;
        self
    }

    /// Text printed on the cap.
    pub fn text(mut self, text: &'a str) -> Self {
        self.text = text;
        self
    }

    /// Makes this one of a row of radio buttons: lit while the parameter is at position
    /// `index`, and clicking selects that position.
    pub fn selects(mut self, index: usize) -> Self {
        self.select = Some(index);
        self
    }

    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let response = ui.allocate_rect(rect, Sense::click());
        let (index, steps) = step_of(self.param);
        if response.clicked() {
            let target = if ui.input(|i| i.modifiers.command) {
                self.param.default_normalized_value()
            } else if let Some(i) = self.select {
                i.min(steps) as f32 / steps as f32
            } else {
                ((index + 1) % (steps + 1)) as f32 / steps as f32
            };
            set_once(self.setter, self.param, target);
        }
        let lit = match self.select {
            Some(i) => index == i,
            None => index > 0,
        };
        let pressed = response.is_pointer_button_down_on();

        let painter = ui.painter_at(rect.expand(rect.width() * 0.3));
        let s = rect.width().min(rect.height());
        let corner = if self.round { CornerRadius::same((s / 2.0).min(255.0) as u8) } else { CornerRadius::same((s * 0.12) as u8) };
        painter.rect_filled(rect.translate(vec2(0.04, 0.07) * s), corner, Color32::from_black_alpha(110));
        painter.rect_filled(rect, corner, Color32::from_gray(35));
        let cap = rect.shrink(s * if pressed { 0.12 } else { 0.08 });
        let cap_color = if lit { self.lamp } else { self.lamp.gamma_multiply(0.22) };
        painter.rect_filled(cap, corner, cap_color);
        if lit {
            for (grow, alpha) in [(0.12, 0.25), (0.25, 0.12)] {
                painter.rect_stroke(cap.expand(s * grow * 0.5), corner, Stroke::new(s * grow, self.lamp.gamma_multiply(alpha)), StrokeKind::Middle);
            }
        }
        painter.rect_filled(Rect::from_min_size(cap.min, vec2(cap.width(), cap.height() * 0.45)).shrink(s * 0.04), corner, Color32::from_white_alpha(if lit { 50 } else { 18 }));
        painter.rect_stroke(cap, corner, Stroke::new(s * 0.03, Color32::from_black_alpha(140)), StrokeKind::Inside);
        if !self.text.is_empty() {
            let ink = if lit { Color32::from_gray(25) } else { Color32::from_gray(170) };
            painter.text(cap.center(), Align2::CENTER_CENTER, self.text, FontId::proportional((s * 0.22).max(7.0)), ink);
        }
        value_tip(ui, &response, self.param);
        response
    }
}
