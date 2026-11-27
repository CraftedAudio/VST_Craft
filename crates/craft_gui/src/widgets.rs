//! Small parameter-aware helpers and buttons.

use crate::theme;
use nice_plug::prelude::*;
use egui::{self, Color32, CornerRadius, Rect, Response, Sense, Stroke, Ui, Vec2};

/// Sets a parameter as one complete automation gesture.
pub fn set_param<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

/// A flat toggle button. Returns the response; `clicked()` means the user toggled it.
pub fn toggle_button(ui: &mut Ui, on: bool, text: &str, on_color: Color32) -> Response {
    let font = egui::FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, theme::TEXT);
    let size = galley.size() + Vec2::new(16.0, 8.0);
    let (rect, response) = ui.allocate_exact_size(size.max(Vec2::new(24.0, 20.0)), Sense::click());

    let fill = if on {
        theme::with_alpha(on_color, 0.28)
    } else if response.hovered() {
        theme::PANEL_HI
    } else {
        theme::PANEL
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    if on {
        painter.hline(
            rect.x_range().shrink(4.0),
            rect.top() + 1.0,
            Stroke::new(2.0, on_color),
        );
    }
    let color = if on { on_color } else { theme::TEXT_DIM };
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    response
}

/// A toggle bound to a boolean parameter.
pub fn param_toggle(
    ui: &mut Ui,
    setter: &ParamSetter,
    param: &BoolParam,
    text: &str,
    on_color: Color32,
) -> Response {
    let on = param.value();
    let response = toggle_button(ui, on, text, on_color);
    if response.clicked() {
        set_param(setter, param, !on);
    }
    response
}

/// A drop-down for an enum parameter.
pub fn enum_combo<T: Enum + PartialEq + Copy + 'static>(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    setter: &ParamSetter,
    param: &EnumParam<T>,
    width: f32,
) {
    let current = param.value();
    let names = T::variants();
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .selected_text(names[current.to_index()])
        .show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                let v = T::from_index(i);
                if ui.selectable_label(v == current, *name).clicked() && v != current {
                    set_param(setter, param, v);
                }
            }
        });
}

/// A tall vertical slider (e.g. a limiter's gain). Drag or use the mouse wheel to adjust (Shift
/// for fine control), double-click to type a value, Ctrl/Cmd+click to reset. Parameters passed
/// as `reverse` move the opposite way while Alt is held.
pub fn vertical_slider(
    ui: &mut Ui,
    setter: &ParamSetter,
    param: &FloatParam,
    reverse: &[&FloatParam],
    size: Vec2,
    color: Color32,
    label: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let mods = ui.input(|i| i.modifiers);
    let norm = param.unmodulated_normalized_value();
    let bar = Rect::from_min_max(
        egui::pos2(rect.left() + 6.0, rect.top() + 18.0),
        egui::pos2(rect.right() - 6.0, rect.bottom() - 20.0),
    );

    let start_id = response.id.with("vs_start");
    if response.drag_started() {
        setter.begin_set_parameter(param);
        reverse.iter().for_each(|p| setter.begin_set_parameter(*p));
        let starts: Vec<f32> = std::iter::once(norm)
            .chain(reverse.iter().map(|p| p.unmodulated_normalized_value()))
            .collect();
        ui.data_mut(|d| d.insert_temp(start_id, (starts, 0.0f32)));
    }
    if response.dragged() {
        let (starts, mut acc): (Vec<f32>, f32) = ui.data(|d| d.get_temp(start_id)).unwrap_or_default();
        if !starts.is_empty() {
            let speed = if mods.shift { 0.15 } else { 1.0 };
            acc -= response.drag_delta().y / bar.height() * speed;
            setter.set_parameter_normalized(param, (starts[0] + acc).clamp(0.0, 1.0));
            if mods.alt {
                for (p, s) in reverse.iter().zip(&starts[1..]) {
                    setter.set_parameter_normalized(*p, (s - acc).clamp(0.0, 1.0));
                }
            }
            ui.data_mut(|d| d.insert_temp(start_id, (starts, acc)));
        }
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
        reverse.iter().for_each(|p| setter.end_set_parameter(*p));
    }
    if response.clicked() && mods.command {
        set_param(setter, param, param.default_plain_value());
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            let step = scroll.signum() * if mods.shift { 0.002 } else { 0.01 };
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, (norm + step).clamp(0.0, 1.0));
            setter.end_set_parameter(param);
        }
    }

    let painter = ui.painter();
    painter.rect_filled(bar, CornerRadius::same(4), theme::DISPLAY_BG);
    let fill_top = bar.bottom() - norm * bar.height();
    let fill = Rect::from_min_max(egui::pos2(bar.left(), fill_top), bar.max);
    painter.rect_filled(fill, CornerRadius::same(4), theme::with_alpha(color, 0.75));
    painter.hline(bar.x_range(), fill_top, Stroke::new(2.0, theme::TEXT));
    painter.text(
        egui::pos2(rect.center().x, rect.top() + 8.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.5),
        theme::TEXT_DIM,
    );
    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - 9.0),
        egui::Align2::CENTER_CENTER,
        param.to_string(),
        egui::FontId::proportional(11.0),
        theme::TEXT,
    );

    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    crate::knob::value_entry(&mut child, &response, &[param], setter);
    response
}

/// A small horizontal slider for a float parameter with drag, Shift for fine control and
/// Ctrl+click to reset.
pub fn param_slider(
    ui: &mut Ui,
    setter: &ParamSetter,
    param: &FloatParam,
    width: f32,
    color: Color32,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::click_and_drag());
    let norm = param.unmodulated_normalized_value();

    if response.drag_started() {
        setter.begin_set_parameter(param);
    }
    if response.dragged() {
        let speed = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
        let delta = response.drag_delta().x / rect.width() * speed;
        setter.set_parameter_normalized(param, (norm + delta).clamp(0.0, 1.0));
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if response.clicked() && ui.input(|i| i.modifiers.command) {
        set_param(setter, param, param.default_plain_value());
    }

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), theme::DISPLAY_BG);
    let mut fill = rect;
    fill.set_width(rect.width() * norm);
    painter.rect_filled(fill, CornerRadius::same(3), theme::with_alpha(color, 0.45));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        param.to_string(),
        egui::FontId::proportional(11.0),
        theme::TEXT,
    );
    response.on_hover_text(param.name())
}
