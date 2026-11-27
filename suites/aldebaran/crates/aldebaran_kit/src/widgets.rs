//! The Aldebaran widget set: parameter-bound knobs, sliders, buttons and selectors.
//!
//! Every parameter control works the same way: drag to change (Shift for fine steps), mouse
//! wheel to nudge, double-click to type a value, Ctrl/Cmd+click to reset to the default.

use crate::theme::{self, with_alpha};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};
use nice_plug::prelude::*;
use std::f32::consts::PI;

const START: f32 = PI * 0.75;
const SWEEP: f32 = PI * 1.5;

/// Sets a parameter as one complete gesture.
pub fn set<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

/// Shared drag/wheel/reset/entry handling for a widget bound to one parameter. `axis` is the
/// pixels for the full range (vertical drag for knobs, horizontal or vertical for sliders).
pub fn drag_param<P: Param>(ui: &mut Ui, response: &Response, setter: &ParamSetter, p: &P, pixels: f32, horizontal: bool) {
    let id = response.id.with("drag_start");
    let mods = ui.input(|i| i.modifiers);
    if response.drag_started() {
        setter.begin_set_parameter(p);
        ui.data_mut(|d| d.insert_temp(id, (p.unmodulated_normalized_value(), 0.0f32)));
    }
    if response.dragged() {
        if let Some((start, mut acc)) = ui.data(|d| d.get_temp::<(f32, f32)>(id)) {
            let speed = if mods.shift { 0.12 } else { 1.0 };
            let delta = if horizontal { response.drag_delta().x } else { -response.drag_delta().y };
            acc += delta / pixels.max(1.0) * speed;
            setter.set_parameter_normalized(p, (start + acc).clamp(0.0, 1.0));
            ui.data_mut(|d| d.insert_temp(id, (start, acc)));
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(p);
    }
    if response.clicked() && mods.command {
        set(setter, p, p.default_plain_value());
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            let step = scroll.signum() * if mods.shift { 0.002 } else { 0.012 };
            let v = (p.unmodulated_normalized_value() + step).clamp(0.0, 1.0);
            setter.begin_set_parameter(p);
            setter.set_parameter_normalized(p, v);
            setter.end_set_parameter(p);
        }
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(response.rect));
    craft_gui::knob::value_entry(&mut child, response, &[p], setter);
}

fn arc(center: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let steps = (((a1 - a0) / SWEEP) * 40.0).ceil().max(2.0) as usize;
    (0..=steps).map(|i| center + r * Vec2::angled(a0 + (a1 - a0) * i as f32 / steps as f32)).collect()
}

/// A rotary knob. Bipolar knobs draw their arc from the middle.
pub struct Knob<'a, P: Param> {
    param: &'a P,
    setter: &'a ParamSetter<'a>,
    label: &'a str,
    size: f32,
    color: Color32,
    bipolar: bool,
    enabled: bool,
    /// Scale for the drawn value (e.g. an Amount control that scales the knob), 0..1.
    scaled: Option<f32>,
}

impl<'a, P: Param> Knob<'a, P> {
    pub fn new(param: &'a P, setter: &'a ParamSetter<'a>, label: &'a str) -> Self {
        Self { param, setter, label, size: 44.0, color: theme::ACCENT, bipolar: false, enabled: true, scaled: None }
    }

    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }

    pub fn color(mut self, c: Color32) -> Self {
        self.color = c;
        self
    }

    pub fn bipolar(mut self) -> Self {
        self.bipolar = true;
        self
    }

    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }

    pub fn scaled(mut self, s: f32) -> Self {
        self.scaled = Some(s);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let size = vec2(self.size + 18.0, self.size + 32.0);
        let (rect, response) = ui.allocate_exact_size(size, if self.enabled { Sense::click_and_drag() } else { Sense::hover() });
        if self.enabled {
            drag_param(ui, &response, self.setter, self.param, 180.0, false);
        }
        let painter = ui.painter();
        let c = pos2(rect.center().x, rect.top() + 4.0 + self.size / 2.0);
        let r = self.size / 2.0;
        let norm = self.param.unmodulated_normalized_value();
        let active = response.hovered() || response.dragged();
        let color = if self.enabled { self.color } else { theme::TEXT_FAINT };
        painter.circle_filled(c, r * 0.68, theme::PANEL_HI);
        painter.circle_stroke(c, r * 0.68, Stroke::new(1.0, if active { with_alpha(color, 0.8) } else { theme::GRID_STRONG }));
        painter.add(Shape::line(arc(c, r * 0.88, START, START + SWEEP), Stroke::new(3.0, theme::DISPLAY_BG)));
        let from = if self.bipolar { START + SWEEP * 0.5 } else { START };
        let shown = match self.scaled {
            Some(s) if self.bipolar => 0.5 + (norm - 0.5) * s,
            Some(s) => norm * s,
            None => norm,
        };
        if self.scaled.is_some() {
            painter.add(Shape::line(arc(c, r * 0.88, from, START + norm * SWEEP), Stroke::new(3.0, with_alpha(color, 0.3))));
        }
        painter.add(Shape::line(arc(c, r * 0.88, from, START + shown * SWEEP), Stroke::new(3.0, color)));
        let dir = Vec2::angled(START + norm * SWEEP);
        painter.line_segment([c + dir * r * 0.22, c + dir * r * 0.62], Stroke::new(2.0, if self.enabled { theme::TEXT } else { theme::TEXT_FAINT }));
        painter.text(pos2(c.x, rect.bottom() - 21.0), Align2::CENTER_CENTER, self.param.to_string(), FontId::proportional(11.0), if active { theme::TEXT } else { theme::TEXT_DIM });
        painter.text(pos2(c.x, rect.bottom() - 7.0), Align2::CENTER_CENTER, self.label, FontId::proportional(10.0), theme::TEXT_FAINT.gamma_multiply(1.6));
        response.on_hover_text(self.param.name())
    }
}

/// A horizontal slider with its value written on it. Bipolar sliders fill from the middle.
pub fn hslider<P: Param>(ui: &mut Ui, setter: &ParamSetter, p: &P, width: f32, label: &str, color: Color32, bipolar: bool) -> Response {
    let h = 20.0;
    let label_w = if label.is_empty() { 0.0 } else { 86.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let bar = Rect::from_min_max(pos2(rect.left() + label_w, rect.top() + 2.0), pos2(rect.right(), rect.bottom() - 2.0));
    let response = ui.interact(bar, ui.scope_id().with(p.name()), Sense::click_and_drag());
    drag_param(ui, &response, setter, p, bar.width(), true);
    let painter = ui.painter();
    if label_w > 0.0 {
        painter.text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(11.0), theme::TEXT_DIM);
    }
    painter.rect_filled(bar, CornerRadius::same(3), theme::DISPLAY_BG);
    let norm = p.unmodulated_normalized_value();
    let (a, b) = if bipolar { (0.5f32.min(norm), 0.5f32.max(norm)) } else { (0.0, norm) };
    let fill = Rect::from_min_max(pos2(bar.left() + a * bar.width(), bar.top()), pos2(bar.left() + b * bar.width(), bar.bottom()));
    painter.rect_filled(fill, CornerRadius::same(3), with_alpha(color, if response.hovered() || response.dragged() { 0.65 } else { 0.45 }));
    painter.vline(bar.left() + norm * bar.width(), bar.y_range(), Stroke::new(2.0, color));
    painter.text(bar.center(), Align2::CENTER_CENTER, p.to_string(), FontId::proportional(11.0), theme::TEXT);
    response.on_hover_text(p.name())
}

/// A vertical fader with the value underneath.
pub fn vslider<P: Param>(ui: &mut Ui, setter: &ParamSetter, p: &P, size: Vec2, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(rect.center().x - 3.0, rect.top() + 4.0), pos2(rect.center().x + 3.0, rect.bottom() - 18.0));
    drag_param(ui, &response, setter, p, track.height(), false);
    let painter = ui.painter();
    painter.rect_filled(track, CornerRadius::same(3), theme::DISPLAY_BG);
    let norm = p.unmodulated_normalized_value();
    let y = track.bottom() - norm * track.height();
    painter.rect_filled(Rect::from_min_max(pos2(track.left(), y), track.max), CornerRadius::same(3), with_alpha(color, 0.5));
    let handle = Rect::from_center_size(pos2(track.center().x, y), vec2(rect.width() - 4.0, 8.0));
    painter.rect_filled(handle, CornerRadius::same(2), if response.hovered() || response.dragged() { theme::TEXT } else { theme::TEXT_DIM });
    painter.text(pos2(rect.center().x, rect.bottom() - 7.0), Align2::CENTER_CENTER, p.to_string(), FontId::proportional(10.0), theme::TEXT);
    response.on_hover_text(p.name())
}

/// A pill button that shows its state; `clicked()` means the user toggled it.
pub fn toggle(ui: &mut Ui, on: bool, text: &str, color: Color32) -> Response {
    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, theme::TEXT);
    let size = (galley.size() + vec2(16.0, 8.0)).max(vec2(26.0, 22.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let fill = if on { with_alpha(color, 0.25) } else if response.hovered() { theme::PANEL_HI } else { theme::PANEL_LO };
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    painter.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, if on { color } else { theme::GRID_STRONG }), egui::StrokeKind::Inside);
    painter.galley(rect.center() - galley.size() / 2.0, galley, if on { color } else { theme::TEXT_DIM });
    response
}

/// A toggle bound to a boolean parameter.
pub fn param_toggle(ui: &mut Ui, setter: &ParamSetter, p: &BoolParam, text: &str, color: Color32) -> Response {
    let on = p.value();
    let r = toggle(ui, on, text, color);
    if r.clicked() {
        set(setter, p, !on);
    }
    r.on_hover_text(p.name())
}

/// A small round power button.
pub fn power(ui: &mut Ui, on: bool, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let painter = ui.painter();
    let c = rect.center();
    let r = size * 0.36;
    let color = if on { theme::ACCENT } else if response.hovered() { theme::TEXT_DIM } else { theme::TEXT_FAINT };
    painter.add(Shape::line(arc(c, r, -PI * 0.5 + 0.7, PI * 1.5 - 0.7), Stroke::new(1.6, color)));
    painter.line_segment([c - vec2(0.0, r * 1.15), c - vec2(0.0, r * 0.25)], Stroke::new(1.6, color));
    response
}

pub fn param_power(ui: &mut Ui, setter: &ParamSetter, p: &BoolParam, size: f32) -> Response {
    let on = p.value();
    let r = power(ui, on, size);
    if r.clicked() {
        set(setter, p, !on);
    }
    r.on_hover_text(p.name())
}

/// A small square button with a symbol (S, Δ, ×, +, ...).
pub fn icon(ui: &mut Ui, text: &str, on: bool, color: Color32, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let painter = ui.painter();
    let fill = if on { with_alpha(color, 0.3) } else if response.hovered() { theme::PANEL_HI } else { Color32::TRANSPARENT };
    painter.rect_filled(rect, CornerRadius::same(3), fill);
    if on || response.hovered() {
        painter.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, if on { color } else { theme::GRID_STRONG }), egui::StrokeKind::Inside);
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(size * 0.62), if on { color } else { theme::TEXT_DIM });
    response
}

pub fn param_icon(ui: &mut Ui, setter: &ParamSetter, p: &BoolParam, text: &str, color: Color32, size: f32) -> Response {
    let on = p.value();
    let r = icon(ui, text, on, color, size);
    if r.clicked() {
        set(setter, p, !on);
    }
    r.on_hover_text(p.name())
}

/// A row of buttons, one per enum value (or a subset of them).
pub fn segmented<E: Enum + PartialEq + Copy + 'static>(ui: &mut Ui, setter: &ParamSetter, p: &EnumParam<E>, options: &[E], color: Color32) -> bool {
    let cur = p.value();
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for &o in options {
            let name = E::variants()[o.to_index()];
            if toggle(ui, o == cur, name, color).clicked() && o != cur {
                set(setter, p, o);
                changed = true;
            }
        }
    });
    changed
}

/// All values of an enum, for [`segmented`].
pub fn all_values<E: Enum>() -> Vec<E> {
    (0..E::variants().len()).map(E::from_index).collect()
}

/// A drop-down for an enum parameter.
pub fn combo<E: Enum + PartialEq + Copy + 'static>(ui: &mut Ui, id: impl egui::AsIdSalt, setter: &ParamSetter, p: &EnumParam<E>, width: f32) -> bool {
    let cur = p.value();
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(width).selected_text(E::variants()[cur.to_index()]).show_ui(ui, |ui| {
        for (i, name) in E::variants().iter().enumerate() {
            let v = E::from_index(i);
            if ui.selectable_label(v == cur, *name).clicked() && v != cur {
                set(setter, p, v);
                changed = true;
            }
        }
    });
    changed
}

/// A numeric box: drag horizontally or vertically to change, double-click to type.
pub fn value_box<P: Param>(ui: &mut Ui, setter: &ParamSetter, p: &P, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click_and_drag());
    drag_param(ui, &response, setter, p, 300.0, false);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), if response.hovered() || response.dragged() { theme::PANEL_HI } else { theme::DISPLAY_BG });
    painter.text(rect.center(), Align2::CENTER_CENTER, p.to_string(), FontId::monospace(11.0), theme::TEXT);
    response.on_hover_text(p.name())
}

/// A labelled value box.
pub fn labelled_box<P: Param>(ui: &mut Ui, setter: &ParamSetter, p: &P, label: &str, width: f32) -> Response {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).size(10.0).color(theme::TEXT_DIM));
        value_box(ui, setter, p, width)
    })
    .inner
}

/// A titled panel frame.
pub fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::PANEL)
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .stroke(Stroke::new(1.0, theme::GRID))
        .show(ui, |ui| {
            // Title above the content, also inside a horizontal strip
            ui.vertical(|ui| {
                if !title.is_empty() {
                    ui.label(egui::RichText::new(title).size(11.0).strong().color(theme::TEXT_DIM));
                    ui.add_space(2.0);
                }
                add(ui)
            })
            .inner
        })
        .inner
}

/// Small caption text.
pub fn caption(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text.into()).size(10.5).color(theme::TEXT_DIM));
}
