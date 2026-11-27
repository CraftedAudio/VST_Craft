//! Hardware knobs: chicken-head, skirted, knurled aluminum, or rendered filmstrips.

use super::{drive, value_tip, Axis};
use crate::skin::Filmstrip;
use egui::{vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};
use nice_plug::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

/// The usual hardware sweep: 300 degrees, with the gap at the bottom.
pub const DEFAULT_SWEEP: f32 = PI * 5.0 / 3.0;

/// The pointer angle for a normalized value (0 = straight up is the middle of the sweep).
pub fn dial_angle(norm: f32, sweep: f32) -> f32 {
    -FRAC_PI_2 + (norm.clamp(0.0, 1.0) - 0.5) * sweep
}

/// The knob's construction.
#[derive(Clone)]
pub enum KnobStyle {
    /// A pointer-shaped bakelite knob, typical of selectors and vintage gear.
    ChickenHead,
    /// A cap over a wider skirt carrying the indicator line.
    Skirted,
    /// A knurled aluminum knob with an indicator dot.
    Knurled,
    /// Rendered artwork.
    Filmstrip(Filmstrip),
}

/// The knob's style and colors.
#[derive(Clone)]
pub struct KnobLook {
    pub style: KnobStyle,
    pub body: Color32,
    pub cap: Color32,
    /// Indicator line or dot.
    pub mark: Color32,
}

impl KnobLook {
    pub fn chicken_head() -> Self {
        Self { style: KnobStyle::ChickenHead, body: Color32::from_gray(22), cap: Color32::from_gray(32), mark: Color32::from_gray(235) }
    }

    pub fn skirted() -> Self {
        Self { style: KnobStyle::Skirted, body: Color32::from_gray(25), cap: Color32::from_gray(45), mark: Color32::from_gray(240) }
    }

    pub fn knurled() -> Self {
        Self { style: KnobStyle::Knurled, body: Color32::from_gray(165), cap: Color32::from_gray(200), mark: Color32::from_gray(20) }
    }

    pub fn filmstrip(strip: Filmstrip) -> Self {
        Self { style: KnobStyle::Filmstrip(strip), body: Color32::WHITE, cap: Color32::WHITE, mark: Color32::WHITE }
    }

    pub fn colors(mut self, body: Color32, cap: Color32, mark: Color32) -> Self {
        self.body = body;
        self.cap = cap;
        self.mark = mark;
        self
    }
}

impl Default for KnobLook {
    fn default() -> Self {
        Self::skirted()
    }
}

/// Printed marks around a knob.
#[derive(Clone)]
pub struct DialScale<'a> {
    /// Number of tick marks (0 for none). Stepped knobs with `ticks == 0` get one per position.
    pub ticks: usize,
    /// Labels spread evenly over the sweep. Empty with `step_labels` uses the parameter's own
    /// value names (for selectors).
    pub labels: &'a [&'a str],
    pub step_labels: bool,
    pub color: Color32,
}

impl<'a> DialScale<'a> {
    pub fn ticks(ticks: usize, color: Color32) -> Self {
        Self { ticks, labels: &[], step_labels: false, color }
    }

    pub fn labels(mut self, labels: &'a [&'a str]) -> Self {
        self.labels = labels;
        self
    }

    /// Labels each position of a stepped parameter with its value name.
    pub fn step_labels(mut self) -> Self {
        self.step_labels = true;
        self
    }
}

/// A knob bound to any parameter. Size and placement come from the rect passed to
/// [`HwKnob::show`]; with a [`DialScale`] the knob shrinks to leave room for the markings.
pub struct HwKnob<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    look: KnobLook,
    sweep: f32,
    scale: Option<DialScale<'a>>,
    enabled: bool,
}

impl<'a, P: Param> HwKnob<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>) -> Self {
        Self { param, setter, look: KnobLook::default(), sweep: DEFAULT_SWEEP, scale: None, enabled: true }
    }

    pub fn look(mut self, look: KnobLook) -> Self {
        self.look = look;
        self
    }

    /// Total rotation in radians (default 300 degrees).
    pub fn sweep(mut self, sweep: f32) -> Self {
        self.sweep = sweep;
        self
    }

    pub fn scale(mut self, scale: DialScale<'a>) -> Self {
        self.scale = Some(scale);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let sense = if self.enabled { Sense::click_and_drag() } else { Sense::hover() };
        let response = ui.allocate_rect(rect, sense);
        let half = rect.width().min(rect.height()) / 2.0;
        let radius = if self.scale.is_some() { half * 0.68 } else { half * 0.95 };
        if self.enabled {
            // Stepped selectors move a position per ~30 points; continuous knobs take ~250
            let travel = match self.param.step_count() {
                Some(steps) if steps <= 24 => 30.0 * steps as f32,
                _ => 250.0,
            };
            drive(ui, &response, self.param, self.setter, Axis::Vertical, travel);
        }

        // Room for scale labels outside the footprint
        let painter = ui.painter_at(rect.expand(half * 0.8));
        let center = rect.center();
        if let Some(scale) = &self.scale {
            self.paint_scale(&painter, scale, center, radius);
        }
        let angle = dial_angle(self.param.unmodulated_normalized_value(), self.sweep);
        paint_knob(&painter, &self.look, center, radius, angle, self.param.unmodulated_normalized_value());
        if !self.enabled {
            painter.circle_filled(center, radius, Color32::from_black_alpha(90));
        }
        value_tip(ui, &response, self.param);
        response
    }

    fn paint_scale(&self, painter: &Painter, scale: &DialScale, center: Pos2, radius: f32) {
        let steps = self.param.step_count().filter(|&s| s <= 24);
        let ticks = if scale.ticks == 0 { steps.map_or(0, |s| s + 1) } else { scale.ticks };
        let stroke = Stroke::new((radius * 0.04).max(1.0), scale.color);
        for i in 0..ticks {
            let t = if ticks > 1 { i as f32 / (ticks - 1) as f32 } else { 0.5 };
            let dir = Vec2::angled(dial_angle(t, self.sweep));
            painter.line_segment([center + dir * radius * 1.08, center + dir * radius * 1.2], stroke);
        }
        let font = FontId::proportional((radius * 0.3).max(7.0));
        let place = |t: f32, text: &str| {
            let dir = Vec2::angled(dial_angle(t, self.sweep));
            painter.text(center + dir * radius * 1.4, Align2::CENTER_CENTER, text, font.clone(), scale.color);
        };
        if !scale.labels.is_empty() {
            let n = scale.labels.len();
            for (i, text) in scale.labels.iter().enumerate() {
                place(if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 }, text);
            }
        } else if scale.step_labels {
            if let Some(steps) = steps {
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    place(t, &self.param.normalized_value_to_string(t, false));
                }
            }
        }
    }
}

/// Draws a knob turned to `angle`. `norm` picks the filmstrip frame.
pub fn paint_knob(painter: &Painter, look: &KnobLook, c: Pos2, r: f32, angle: f32, norm: f32) {
    let dir = Vec2::angled(angle);
    let n = vec2(-dir.y, dir.x);
    let shadow = Color32::from_black_alpha(110);
    let gloss = Color32::from_white_alpha(22);
    match &look.style {
        KnobStyle::Filmstrip(strip) => {
            strip.paint(painter, Rect::from_center_size(c, Vec2::splat(2.0 * r)), norm);
        }
        KnobStyle::ChickenHead => {
            painter.circle_filled(c + vec2(0.06, 0.1) * r, r * 0.6, shadow);
            painter.circle_filled(c, r * 0.58, look.body);
            let tip = c + dir * r;
            let tail = c - dir * r * 0.55;
            let outline = vec![
                tip + n * r * 0.12,
                c + n * r * 0.3,
                tail + n * r * 0.22,
                tail - n * r * 0.22,
                c - n * r * 0.3,
                tip - n * r * 0.12,
            ];
            let shadow_pts = outline.iter().map(|p| *p + vec2(0.06, 0.1) * r).collect();
            painter.add(Shape::convex_polygon(shadow_pts, shadow, Stroke::NONE));
            painter.add(Shape::convex_polygon(outline, look.cap, Stroke::new(r * 0.03, Color32::from_black_alpha(160))));
            painter.circle_filled(c - vec2(0.12, 0.16) * r, r * 0.22, gloss);
            painter.line_segment([c + dir * r * 0.1, tip - dir * r * 0.1], Stroke::new(r * 0.08, look.mark));
        }
        KnobStyle::Skirted => {
            painter.circle_filled(c + vec2(0.06, 0.1) * r, r * 1.02, shadow);
            painter.circle_filled(c, r, look.body);
            painter.circle_stroke(c, r, Stroke::new(r * 0.03, Color32::from_black_alpha(150)));
            painter.line_segment([c + dir * r * 0.64, c + dir * r * 0.95], Stroke::new(r * 0.08, look.mark));
            painter.circle_filled(c + vec2(0.03, 0.05) * r, r * 0.62, Color32::from_black_alpha(90));
            painter.circle_filled(c, r * 0.6, look.cap);
            painter.circle_stroke(c, r * 0.6, Stroke::new(r * 0.025, Color32::from_white_alpha(30)));
            painter.circle_filled(c - vec2(0.14, 0.18) * r, r * 0.3, gloss);
        }
        KnobStyle::Knurled => {
            painter.circle_filled(c + vec2(0.06, 0.1) * r, r * 1.02, shadow);
            painter.circle_filled(c, r, look.body);
            // Knurling turns with the knob
            let ridges = 36;
            for i in 0..ridges {
                let d = Vec2::angled(angle + i as f32 * std::f32::consts::TAU / ridges as f32);
                let shade = if i % 2 == 0 { Color32::from_black_alpha(70) } else { Color32::from_white_alpha(40) };
                painter.line_segment([c + d * r * 0.86, c + d * r * 0.99], Stroke::new(r * 0.05, shade));
            }
            painter.circle_filled(c, r * 0.84, look.cap);
            painter.circle_stroke(c, r * 0.84, Stroke::new(r * 0.03, Color32::from_black_alpha(80)));
            painter.circle_filled(c - vec2(0.18, 0.22) * r, r * 0.45, Color32::from_white_alpha(30));
            painter.circle_filled(c + dir * r * 0.62, r * 0.09, look.mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sweep_is_centered_on_top() {
        assert!((dial_angle(0.5, DEFAULT_SWEEP) + FRAC_PI_2).abs() < 1e-6);
        // Minimum at about 7 o'clock, maximum at about 5 o'clock (screen y points down)
        assert!(Vec2::angled(dial_angle(0.0, DEFAULT_SWEEP)).x < 0.0 && Vec2::angled(dial_angle(0.0, DEFAULT_SWEEP)).y > 0.0);
        assert!(Vec2::angled(dial_angle(1.0, DEFAULT_SWEEP)).x > 0.0 && Vec2::angled(dial_angle(1.0, DEFAULT_SWEEP)).y > 0.0);
    }
}
