//! A console-style fader.

use super::{drive, value_tip, Axis};
use egui::{pos2, vec2, Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui};
use nice_plug::prelude::*;

/// A vertical (or horizontal) fader with a slot and a ridged cap.
pub struct Fader<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    horizontal: bool,
    cap: Color32,
    ticks: usize,
    tick_color: Color32,
}

impl<'a, P: Param> Fader<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>) -> Self {
        Self { param, setter, horizontal: false, cap: Color32::from_gray(205), ticks: 0, tick_color: Color32::from_gray(200) }
    }

    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }

    pub fn cap(mut self, color: Color32) -> Self {
        self.cap = color;
        self
    }

    /// Printed tick marks beside the slot.
    pub fn ticks(mut self, count: usize, color: Color32) -> Self {
        self.ticks = count;
        self.tick_color = color;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        // Work in "along" (travel) and "across" coordinates so both orientations share the code
        let (length, width) = if self.horizontal { (rect.width(), rect.height()) } else { (rect.height(), rect.width()) };
        let cap_len = (width * 0.55).min(length * 0.18);
        let travel = length - cap_len;
        drive(ui, &response, self.param, self.setter, if self.horizontal { Axis::Horizontal } else { Axis::Vertical }, travel);

        let at = |along: f32, across: f32| {
            if self.horizontal {
                pos2(rect.left() + along, rect.top() + across)
            } else {
                pos2(rect.left() + across, rect.bottom() - along)
            }
        };
        let painter = ui.painter_at(rect.expand(4.0));
        let mid = width / 2.0;
        for i in 0..self.ticks {
            let along = cap_len / 2.0 + travel * i as f32 / (self.ticks.max(2) - 1) as f32;
            for side in [-1.0, 1.0] {
                painter.line_segment([at(along, mid + side * width * 0.22), at(along, mid + side * width * 0.42)], Stroke::new(1.0, self.tick_color));
            }
        }
        // Slot
        let slot = Rect::from_two_pos(at(cap_len / 2.0, mid - width * 0.05), at(length - cap_len / 2.0, mid + width * 0.05));
        painter.rect_filled(slot, CornerRadius::same(2), Color32::from_gray(10));
        // Cap
        let pos = cap_len / 2.0 + travel * self.param.unmodulated_normalized_value();
        let cap = Rect::from_two_pos(at(pos - cap_len / 2.0, mid - width * 0.3), at(pos + cap_len / 2.0, mid + width * 0.3));
        painter.rect_filled(cap.translate(vec2(1.5, 2.5)), CornerRadius::same(3), Color32::from_black_alpha(110));
        painter.rect_filled(cap, CornerRadius::same(3), self.cap);
        for k in [-0.3f32, 0.0, 0.3] {
            let line = [at(pos + k * cap_len, mid - width * 0.27), at(pos + k * cap_len, mid + width * 0.27)];
            let color = if k == 0.0 { Color32::from_gray(20) } else { Color32::from_black_alpha(70) };
            painter.line_segment(line, Stroke::new(if k == 0.0 { 2.0 } else { 1.0 }, color));
        }
        value_tip(ui, &response, self.param);
        response
    }
}
