//! A rotary knob for float parameters.
//!
//! - Drag vertically to adjust, hold Shift for fine adjustments
//! - Mouse wheel adjusts the value (Alt+wheel adjusts the ring, if any)
//! - Double-click to type a value (the parameter's own parser is used, so "1k", "A4", "2x" and
//!   "50%" all work where the parameter supports them)
//! - Ctrl+click (Cmd+click on macOS) resets to the default
//!
//! A knob can drive several parameters at once ("linked"), which keeps their relative offsets.
//! It can also show a second parameter as an outer ring: either relative to the knob value (for
//! dynamic EQ range) or absolute around the top (for panning). Reverse-linked parameters move in
//! the opposite direction while Alt is held during a drag, and an optional level meter arc can
//! be drawn inside the knob.

use crate::theme;
use nice_plug::prelude::*;
use egui::{
    self, pos2, vec2, Align2, Color32, FontId, Key, Pos2, Response, Sense, Shape, Stroke,
    TextEdit, Ui, Vec2, Widget,
};
use std::f32::consts::PI;

const START_ANGLE: f32 = PI * 0.75;
const SWEEP: f32 = PI * 1.5;
const DRAG_SPEED: f32 = 0.005;
const FINE_FACTOR: f32 = 0.15;
const WHEEL_STEP: f32 = 0.02;

#[derive(Clone, Copy, PartialEq, Default)]
enum Target {
    #[default]
    Main,
    Ring,
}

#[derive(Clone, Default)]
struct DragState {
    target: Option<Target>,
    start: Vec<f32>,
    reverse_start: Vec<f32>,
    accumulated: f32,
}

pub struct Knob<'a> {
    params: Vec<&'a FloatParam>,
    ring: Vec<&'a FloatParam>,
    ring_live: Option<f32>,
    ring_absolute: bool,
    reverse: Vec<&'a FloatParam>,
    meter: Option<f32>,
    modulation: Option<(f32, Color32)>,
    setter: &'a ParamSetter<'a>,
    label: &'a str,
    diameter: f32,
    color: Color32,
    bipolar: bool,
    enabled: bool,
}

impl<'a> Knob<'a> {
    pub fn new(param: &'a FloatParam, setter: &'a ParamSetter<'a>, label: &'a str) -> Self {
        Self {
            params: vec![param],
            ring: Vec::new(),
            ring_live: None,
            ring_absolute: false,
            reverse: Vec::new(),
            meter: None,
            modulation: None,
            setter,
            label,
            diameter: 46.0,
            color: theme::ACCENT,
            bipolar: false,
            enabled: true,
        }
    }

    /// An outer ring for an independent bipolar parameter (e.g. pan), drawn from the top.
    pub fn pan_ring(mut self, param: &'a FloatParam) -> Self {
        self.ring = vec![param];
        self.ring_absolute = true;
        self
    }

    /// Parameters that move the opposite way while Alt is held during a drag.
    pub fn reverse_linked(mut self, others: impl IntoIterator<Item = &'a FloatParam>) -> Self {
        self.reverse.extend(others);
        self
    }

    /// Draws a level meter arc (normalized 0..1 on the knob's scale) inside the knob.
    pub fn meter(mut self, norm: Option<f32>) -> Self {
        self.meter = norm;
        self
    }

    /// Shows live modulation: an arc from the knob's value to the modulated value (`offset` is
    /// normalized), in the modulating source's color.
    pub fn modulation(mut self, live: Option<(f32, Color32)>) -> Self {
        self.modulation = live;
        self
    }

    /// Additional parameters that move together with the main one.
    pub fn linked(mut self, others: impl IntoIterator<Item = &'a FloatParam>) -> Self {
        self.params.extend(others);
        self
    }

    /// An outer ring controlling another parameter in the same units as this one (e.g. dynamic
    /// range around a gain knob). `live` is an optional current modulation amount in plain units.
    pub fn ring(
        mut self,
        params: impl IntoIterator<Item = &'a FloatParam>,
        live: Option<f32>,
    ) -> Self {
        self.ring.extend(params);
        self.ring_live = live;
        self
    }

    pub fn diameter(mut self, d: f32) -> Self {
        self.diameter = d;
        self
    }

    pub fn color(mut self, c: Color32) -> Self {
        self.color = c;
        self
    }

    /// Draw the value arc from the center instead of from the minimum.
    pub fn bipolar(mut self) -> Self {
        self.bipolar = true;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn set_group(&self, group: &[&FloatParam], start: &[f32], delta: f32) {
        for (p, s) in group.iter().zip(start) {
            self.setter
                .set_parameter_normalized(*p, (s + delta).clamp(0.0, 1.0));
        }
    }

    fn gesture(&self, group: &[&FloatParam], f: impl FnOnce()) {
        group.iter().for_each(|p| self.setter.begin_set_parameter(*p));
        f();
        group.iter().for_each(|p| self.setter.end_set_parameter(*p));
    }

    fn group(&self, target: Target) -> &[&'a FloatParam] {
        match target {
            Target::Main => &self.params,
            Target::Ring => &self.ring,
        }
    }

    fn handle_input(&self, ui: &Ui, response: &Response, center: Pos2, radius: f32) {
        let drag_id = response.id.with("drag");
        let modifiers = ui.input(|i| i.modifiers);

        // Pick what we're dragging when the gesture starts
        if response.drag_started() {
            let on_ring = !self.ring.is_empty()
                && response
                    .interact_pointer_pos()
                    .is_some_and(|p| p.distance(center) > radius * 0.8);
            let target = if on_ring { Target::Ring } else { Target::Main };
            let group = self.group(target);
            group.iter().for_each(|p| self.setter.begin_set_parameter(*p));
            let reverse: &[&FloatParam] = if target == Target::Main { &self.reverse } else { &[] };
            reverse.iter().for_each(|p| self.setter.begin_set_parameter(*p));
            let state = DragState {
                target: Some(target),
                start: group
                    .iter()
                    .map(|p| p.unmodulated_normalized_value())
                    .collect(),
                reverse_start: reverse
                    .iter()
                    .map(|p| p.unmodulated_normalized_value())
                    .collect(),
                accumulated: 0.0,
            };
            ui.data_mut(|d| d.insert_temp(drag_id, state));
        }

        if response.dragged() {
            let mut state: DragState = ui.data(|d| d.get_temp(drag_id)).unwrap_or_default();
            if let Some(target) = state.target {
                let speed = if modifiers.shift {
                    DRAG_SPEED * FINE_FACTOR
                } else {
                    DRAG_SPEED
                };
                state.accumulated -= response.drag_delta().y * speed;
                self.set_group(self.group(target), &state.start, state.accumulated);
                if modifiers.alt && !state.reverse_start.is_empty() {
                    self.set_group(&self.reverse, &state.reverse_start, -state.accumulated);
                }
                ui.data_mut(|d| d.insert_temp(drag_id, state));
            }
        }

        if response.drag_stopped() {
            let state: DragState = ui.data(|d| d.get_temp(drag_id)).unwrap_or_default();
            if let Some(target) = state.target {
                self.group(target)
                    .iter()
                    .for_each(|p| self.setter.end_set_parameter(*p));
                if target == Target::Main {
                    self.reverse
                        .iter()
                        .for_each(|p| self.setter.end_set_parameter(*p));
                }
            }
            ui.data_mut(|d| d.remove::<DragState>(drag_id));
        }

        // Ctrl/Cmd+click resets
        if response.clicked() && modifiers.command {
            let group = self.group(Target::Main);
            self.gesture(group, || {
                for p in group {
                    self.setter.set_parameter(*p, p.default_plain_value());
                }
            });
        }

        // Mouse wheel
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                let target = if modifiers.alt && !self.ring.is_empty() {
                    Target::Ring
                } else {
                    Target::Main
                };
                let group = self.group(target);
                let step = scroll.signum()
                    * WHEEL_STEP
                    * if modifiers.shift { FINE_FACTOR } else { 1.0 };
                let start: Vec<f32> = group
                    .iter()
                    .map(|p| p.unmodulated_normalized_value())
                    .collect();
                self.gesture(group, || self.set_group(group, &start, step));
            }
        }
    }

    fn text_entry(&self, ui: &mut Ui, response: &Response) {
        value_entry(ui, response, &self.params, self.setter);
    }
}

/// Double-click text entry for a widget controlling `params` (the first one is shown and
/// parsed; the others move by the same normalized amount). Shared with other widget sets, so it
/// works with any parameter type.
pub fn value_entry<P: Param>(ui: &mut Ui, response: &Response, params: &[&P], setter: &ParamSetter) {
    let open_id = response.id.with("entry_open");
    let text_id = response.id.with("entry_text");
    let edit_id = response.id.with("entry_edit");
    let main = params[0];
    let mut just_opened = false;

    if response.double_clicked() {
        ui.data_mut(|d| {
            d.insert_temp(open_id, true);
            d.insert_temp(text_id, main.to_string());
        });
        just_opened = true;
    }
    if !ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false)) {
        return;
    }

    let parent_layer = ui.layer_id();
    let mut text: String = ui.data(|d| d.get_temp(text_id)).unwrap_or_default();
    let mut close = false;
    let pos = response.rect.center_bottom() - vec2(45.0, 10.0);
    let area = egui::Area::new(response.id.with("entry_area"))
        .fixed_pos(pos)
        .constrain(true)
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::same(3))
                .show(ui, |ui| {
                    let output = TextEdit::singleline(&mut text)
                        .id(edit_id)
                        .desired_width(90.0)
                        .font(FontId::monospace(12.0))
                        .show(ui);
                    let edit = output.response;
                    if just_opened {
                        edit.request_focus();
                        let mut state = output.state;
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(text.chars().count()),
                        )));
                        state.store(ui.ctx(), edit_id);
                    }
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        let parsed = craft_dsp::units::parse_percent(&text)
                            .map(|v| v as f32)
                            .or_else(|| main.string_to_normalized_value(&text));
                        if let Some(norm) = parsed {
                            let delta = norm - main.unmodulated_normalized_value();
                            for p in params {
                                let start = p.unmodulated_normalized_value();
                                setter.begin_set_parameter(*p);
                                setter.set_parameter_normalized(*p, (start + delta).clamp(0.0, 1.0));
                                setter.end_set_parameter(*p);
                            }
                        }
                        close = true;
                    } else if ui.input(|i| i.key_pressed(Key::Escape))
                        || (!just_opened && edit.lost_focus())
                    {
                        close = true;
                    }
                });
        });

    if parent_layer.order == egui::Order::Foreground {
        ui.ctx().set_sublayer(parent_layer, area.response.layer_id);
    }
    ui.ctx().move_to_top(area.response.layer_id);

    if !just_opened
        && ui.input(|i| i.pointer.any_pressed())
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !area.response.rect.contains(p))
    {
        close = true;
    }

    ui.data_mut(|d| {
        if close {
            d.insert_temp(open_id, false);
        } else {
            d.insert_temp(text_id, text);
        }
    });
}

fn angle_for(norm: f32) -> f32 {
    START_ANGLE + norm.clamp(0.0, 1.0) * SWEEP
}

fn arc_points(center: Pos2, radius: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let steps = (((a1 - a0) / SWEEP) * 48.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            center + radius * Vec2::angled(a)
        })
        .collect()
}

impl Widget for Knob<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let size = vec2(self.diameter + 16.0, self.diameter + 30.0);
        let sense = if self.enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(size, sense);
        let center = pos2(rect.center().x, rect.top() + 8.0 + self.diameter / 2.0);
        let radius = self.diameter / 2.0;

        if self.enabled {
            self.handle_input(ui, &response, center, radius);
        }

        let main = self.params[0];
        let norm = main.unmodulated_normalized_value();
        let painter = ui.painter();
        let active = response.hovered() || response.dragged();
        let color = if self.enabled {
            self.color
        } else {
            theme::TEXT_DIM
        };

        // Body
        painter.circle_filled(center, radius * 0.72, theme::PANEL_HI);
        painter.circle_stroke(
            center,
            radius * 0.72,
            Stroke::new(1.0, if active { theme::with_alpha(color, 0.7) } else { theme::GRID_STRONG }),
        );

        // Track and value arc
        let track_r = radius * 0.86;
        painter.add(Shape::line(
            arc_points(center, track_r, START_ANGLE, START_ANGLE + SWEEP),
            Stroke::new(3.0, theme::DISPLAY_BG),
        ));
        let from = if self.bipolar { angle_for(0.5) } else { START_ANGLE };
        painter.add(Shape::line(
            arc_points(center, track_r, from, angle_for(norm)),
            Stroke::new(3.0, color),
        ));

        // Level meter inside the track
        if let Some(m) = self.meter {
            if m > 0.0 {
                painter.add(Shape::line(
                    arc_points(center, track_r - 5.0, START_ANGLE, angle_for(m)),
                    Stroke::new(2.0, theme::with_alpha(theme::OK, 0.8)),
                ));
            }
        }

        if self.ring_absolute {
            // Independent bipolar ring (e.g. pan), drawn from the top
            if let Some(ring) = self.ring.first() {
                let ring_norm = ring.unmodulated_normalized_value();
                let ring_r = radius + 3.0;
                painter.add(Shape::line(
                    arc_points(center, ring_r, START_ANGLE, START_ANGLE + SWEEP),
                    Stroke::new(2.0, theme::DISPLAY_BG),
                ));
                if (ring_norm - 0.5).abs() > 1e-3 {
                    painter.add(Shape::line(
                        arc_points(center, ring_r, angle_for(0.5), angle_for(ring_norm)),
                        Stroke::new(3.0, theme::ACTIVE),
                    ));
                }
            }
        } else if let Some(ring) = self.ring.first() {
            // Ring (e.g. dynamic range) drawn relative to the current value
            let range = main.preview_plain(1.0) - main.preview_plain(0.0);
            let ring_r = radius + 3.0;
            let ring_norm = norm + ring.modulated_plain_value() / range;
            if (ring_norm - norm).abs() > 1e-4 {
                painter.add(Shape::line(
                    arc_points(center, ring_r, angle_for(norm), angle_for(ring_norm)),
                    Stroke::new(3.0, theme::with_alpha(theme::WARN, 0.85)),
                ));
            }
            if let Some(live) = self.ring_live {
                let live_norm = norm + live / range;
                if (live_norm - norm).abs() > 1e-4 {
                    painter.add(Shape::line(
                        arc_points(center, ring_r, angle_for(norm), angle_for(live_norm)),
                        Stroke::new(3.0, theme::ACCENT),
                    ));
                }
            }
        }

        // Live modulation, just outside the track (outside the ring, if there is one)
        if let Some((offset, mod_color)) = self.modulation {
            let r = if self.ring.is_empty() { radius + 2.5 } else { radius + 7.0 };
            let to = (norm + offset).clamp(0.0, 1.0);
            if (to - norm).abs() > 1e-3 {
                painter.add(Shape::line(arc_points(center, r, angle_for(norm), angle_for(to)), Stroke::new(2.5, mod_color)));
            }
            painter.circle_filled(center + r * Vec2::angled(angle_for(to)), 2.5, mod_color);
        }

        // Pointer
        let dir = Vec2::angled(angle_for(norm));
        painter.line_segment(
            [center + dir * radius * 0.25, center + dir * radius * 0.66],
            Stroke::new(2.0, if self.enabled { theme::TEXT } else { theme::TEXT_DIM }),
        );

        // Label, or the value while interacting
        let text = if active && self.enabled {
            main.to_string()
        } else {
            self.label.to_owned()
        };
        painter.text(
            pos2(center.x, rect.bottom() - 9.0),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(11.0),
            if active { theme::TEXT } else { theme::TEXT_DIM },
        );

        let mut ui_for_entry = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        self.text_entry(&mut ui_for_entry, &response);

        response
    }
}
