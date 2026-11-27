//! Top bar, bottom bar and the level meters.

use super::UiState;
use crate::params::TaperParams;
use crate::shared::Shared;
use egui::{pos2, vec2, Align, Align2, ComboBox, FontId, Layout, Rect, RichText, Ui};
use craft_gui::history::History;
use craft_gui::presets::{PresetBrowser, PresetResponse};
use craft_gui::meter::{self, Ballistics, MeterScale};
use craft_gui::theme;
use craft_gui::widgets::{enum_combo, param_slider, param_toggle, toggle_button};
use craft_gui::Knob;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

pub fn top_bar(
    ui: &mut Ui,
    gui: &GuiContext,
    params: &TaperParams,
    history: &mut History,
    presets: &mut PresetBrowser,
) -> PresetResponse {
    ui.label(RichText::new("TAPER").color(theme::ACCENT).strong().size(15.0));
    ui.add_space(12.0);
    if ui.add_enabled(history.can_undo(), egui::Button::new("Undo")).clicked() {
        history.undo(gui);
    }
    if ui.add_enabled(history.can_redo(), egui::Button::new("Redo")).clicked() {
        history.redo(gui);
    }
    ui.add_space(8.0);
    let ab = if history.active_ab == 0 { "A/B: A" } else { "A/B: B" };
    if toggle_button(ui, history.active_ab == 1, ab, theme::ACTIVE).clicked() {
        history.toggle_ab(gui);
    }
    if ui
        .add_enabled(!history.states_equal(), egui::Button::new("Copy"))
        .on_hover_text("Copy the active state to the other slot")
        .clicked()
    {
        history.copy_to_other();
    }
    ui.add_space(16.0);
    let response = presets.ui(ui, gui, params);

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let mut d = params.display.read().map(|d| *d).unwrap_or_default();
        let before = d;
        if toggle_button(ui, d.show_input_meter, "Input Meter", theme::ACTIVE).clicked() {
            d.show_input_meter = !d.show_input_meter;
        }
        if toggle_button(ui, d.show_knee, "Knee", theme::ACTIVE)
            .on_hover_text("Show the knee (transfer curve) display")
            .clicked()
        {
            d.show_knee = !d.show_knee;
        }
        if d != before {
            if let Ok(mut s) = params.display.write() {
                *s = d;
            }
        }
    });
    response
}

pub fn bottom_bar(ui: &mut Ui, setter: &ParamSetter, params: &TaperParams, shared: &Shared, st: &mut UiState) {
    ui.label(RichText::new("Oversampling").size(11.0).color(theme::TEXT_DIM));
    enum_combo(ui, "oversampling", setter, &params.oversampling, 56.0);
    ui.add_space(6.0);
    ui.label(RichText::new("Max Lookahead").size(11.0).color(theme::TEXT_DIM));
    enum_combo(ui, "max_lookahead", setter, &params.max_lookahead, 64.0);
    let latency = shared.latency.load(Ordering::Relaxed);
    let sr = shared.sample_rate.load(Ordering::Relaxed);
    ui.label(
        RichText::new(if latency == 0 {
            "Zero latency".to_string()
        } else {
            format!("Latency {:.1} ms", latency as f32 / sr * 1000.0)
        })
        .size(11.0)
        .color(theme::TEXT_DIM),
    );

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        param_toggle(ui, setter, &params.bypass, "Bypass", theme::WARN);
        let out_btn = toggle_button(ui, st.show_output, "In / Out", theme::ACTIVE);
        if out_btn.clicked() {
            st.show_output = !st.show_output;
        }
        if st.show_output {
            output_popup(ui, setter, params, shared, st, out_btn.rect);
        }
        let mut d = params.display.read().map(|d| *d).unwrap_or_default();
        if toggle_button(ui, d.compact, "Compact", theme::ACTIVE)
            .on_hover_text("Hide the level and knee displays for a classic compressor layout")
            .clicked()
        {
            d.compact = !d.compact;
            if let Ok(mut s) = params.display.write() {
                *s = d;
            }
        }
    });
}

fn output_popup(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &TaperParams,
    shared: &Shared,
    st: &mut UiState,
    anchor: Rect,
) {
    let stereo = shared.is_stereo();
    let area = egui::Area::new(egui::Id::unique("taper_output"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(anchor.right(), anchor.top() - 6.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut input = Knob::new(&params.input_gain, setter, "INPUT")
                        .bipolar()
                        .reverse_linked([&params.output_gain])
                        .diameter(50.0);
                    let mut output = Knob::new(&params.output_gain, setter, "OUTPUT")
                        .bipolar()
                        .reverse_linked([&params.input_gain])
                        .diameter(50.0);
                    if stereo {
                        input = input.pan_ring(&params.input_pan);
                        output = output.pan_ring(&params.output_pan);
                    }
                    ui.add(input).on_hover_text("Alt+drag adjusts input and output in opposite directions");
                    ui.add(output);
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Mix").size(11.0).color(theme::TEXT_DIM));
                    param_slider(ui, setter, &params.mix, 150.0, theme::ACCENT)
                        .on_hover_text("Scales all gain changes; above 100 % exaggerates them");
                });
            });
        });
    st.overlays.push(area.response.rect);
}

/// Reads and resets the peaks published by the audio thread, and updates the ballistics.
pub fn update_meters(shared: &Shared, st: &mut UiState, dt: f32) {
    for c in 0..2 {
        let i = shared.input_peak[c].swap(0.0, Ordering::Relaxed);
        let o = shared.output_peak[c].swap(0.0, Ordering::Relaxed);
        st.input[c].update(20.0 * (i + 1e-9).log10(), dt);
        st.output[c].update(20.0 * (o + 1e-9).log10(), dt);
    }
    let g = shared.gain_change.swap(0.0, Ordering::Relaxed);
    st.gain_sign_up = g > 0.01;
    st.gain.update(g.abs(), dt);
    if st.gain.level < 0.0 {
        st.gain.level = 0.0;
    }
    if st.gain.hold < 0.0 {
        st.gain.hold = 0.0;
    }
}

pub fn meters(ui: &mut Ui, rect: Rect, params: &TaperParams, shared: &Shared, st: &mut UiState) {
    let display = params.display.read().map(|d| *d).unwrap_or_default();
    let scale = MeterScale {
        top_db: 0.0,
        range_db: display.meter_range,
    };
    let channels = if shared.is_stereo() { 2 } else { 1 };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::BG);

    let readout_h = 16.0;
    let label_h = 14.0;
    let scale_h = 24.0;
    let column = |k: usize, n: usize| {
        let w = (rect.width() - 8.0) / n as f32;
        let x0 = rect.left() + 4.0 + k as f32 * w;
        Rect::from_min_max(
            pos2(x0 + 2.0, rect.top() + readout_h),
            pos2(x0 + w - 2.0, rect.bottom() - label_h - scale_h),
        )
    };
    let n = if display.show_input_meter { 3 } else { 2 };
    let mut k = 0;
    let loud = |a: &[atomic_float::AtomicF32; 2]| [a[0].load(Ordering::Relaxed), a[1].load(Ordering::Relaxed)];

    let label = |ui: &mut Ui, r: Rect, text: &str, value: f32, id: &str| -> bool {
        ui.painter().text(
            pos2(r.center().x, r.bottom() + label_h / 2.0),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(10.0),
            theme::TEXT_DIM,
        );
        let readout = Rect::from_min_size(pos2(r.left(), rect.top()), vec2(r.width(), readout_h));
        meter::readout(ui, readout, value, id)
    };

    if display.show_input_meter {
        let r = column(k, n);
        meter::draw_level(&painter, r, scale, &st.input[..channels], &loud(&shared.input_loudness)[..channels]);
        let max = st.input[..channels].iter().fold(-150.0f32, |m, b| m.max(b.max));
        if label(ui, r, "IN", max, "in_readout") {
            st.input.iter_mut().for_each(Ballistics::reset_max);
        }
        k += 1;
    }
    let r = column(k, n);
    meter::draw_gain_reduction(&painter, r, scale.range_db, &st.gain);
    if label(ui, r, if st.gain_sign_up { "GAIN" } else { "GR" }, -st.gain.max, "gr_readout") {
        st.gain.reset_max();
    }
    k += 1;
    let r = column(k, n);
    meter::draw_level(&painter, r, scale, &st.output[..channels], &loud(&shared.output_loudness)[..channels]);
    let max = st.output[..channels].iter().fold(-150.0f32, |m, b| m.max(b.max));
    if label(ui, r, "OUT", max, "out_readout") {
        st.output.iter_mut().for_each(Ballistics::reset_max);
    }

    // Meter scale selector
    let scale_rect = Rect::from_min_max(pos2(rect.left() + 4.0, rect.bottom() - scale_h + 2.0), rect.max - vec2(4.0, 2.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(scale_rect));
    let mut range = display.meter_range;
    ComboBox::from_id_salt("meter_scale")
        .width(scale_rect.width() - 8.0)
        .selected_text(format!("{range:.0} dB"))
        .show_ui(&mut child, |ui| {
            for r in [9.0, 18.0, 30.0, 48.0, 60.0, 90.0] {
                ui.selectable_value(&mut range, r, format!("{r:.0} dB"));
            }
        })
        .response
        .on_hover_text("Scale of the meters and displays");
    if range != display.meter_range {
        if let Ok(mut d) = params.display.write() {
            d.meter_range = range;
        }
    }
}
