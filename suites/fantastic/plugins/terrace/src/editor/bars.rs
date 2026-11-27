//! Top bar, bottom bar with its popups, and the output meter.

use super::UiState;
use crate::params::TerraceParams;
use crate::shared::Shared;
use egui::{pos2, Align, Align2, ComboBox, CornerRadius, FontId, Layout, Rect, RichText, Stroke, Ui};
use craft_gui::history::History;
use craft_gui::presets::{PresetBrowser, PresetResponse};
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{enum_combo, param_toggle, toggle_button};
use craft_gui::Knob;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

pub fn top_bar(
    ui: &mut Ui,
    gui: &GuiContext,
    params: &TerraceParams,
    history: &mut History,
    presets: &mut PresetBrowser,
) -> PresetResponse {
    ui.label(RichText::new("TERRACE").color(theme::ACCENT).strong().size(15.0));
    ui.add_space(12.0);
    if ui.add_enabled(history.can_undo(), egui::Button::new("Undo")).clicked() {
        history.undo(gui);
    }
    if ui.add_enabled(history.can_redo(), egui::Button::new("Redo")).clicked() {
        history.redo(gui);
    }
    ui.add_space(8.0);
    let ab = if history.active_ab == 0 { "A/B: A" } else { "A/B: B" };
    if toggle_button(ui, history.active_ab == 1, ab, theme::ACTIVE)
        .on_hover_text("Switch between the A and B settings")
        .clicked()
    {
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
        let mut display = params.display.read().map(|d| *d).unwrap_or_default();
        let before = display;
        ComboBox::from_id_salt("display_range")
            .width(72.0)
            .selected_text(format!("±{} dB", display.range_db))
            .show_ui(ui, |ui| {
                for r in [3.0, 6.0, 12.0, 30.0] {
                    ui.selectable_value(&mut display.range_db, r, format!("±{r} dB"));
                }
            })
            .response
            .on_hover_text("Display range of the band curves");
        if display != before {
            if let Ok(mut d) = params.display.write() {
                *d = display;
            }
        }
    });
    response
}

fn popup_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(with_alpha(theme::PANEL, 0.98))
        .stroke(Stroke::new(1.0, theme::GRID_STRONG))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10))
}

pub fn bottom_bar(ui: &mut Ui, setter: &ParamSetter, params: &TerraceParams, shared: &Shared, st: &mut UiState) {
    ui.label(RichText::new("Dynamic Phase").size(12.0).color(theme::TEXT_DIM)).on_hover_text(
        "Processing mode: flat and zero latency until a band applies gain. \
         Linear Phase and Minimum Phase modes are planned.",
    );
    ui.add_space(8.0);
    ui.label(RichText::new("Oversampling").size(11.0).color(theme::TEXT_DIM));
    enum_combo(ui, "oversampling", setter, &params.oversampling, 52.0);
    param_toggle(ui, setter, &params.lookahead_on, "Lookahead", theme::ACTIVE)
        .on_hover_text("Enables the band lookahead settings (adds 20 ms latency)");
    let analyzer_btn = toggle_button(ui, st.show_analyzer, "Analyzer", theme::ACTIVE);
    if analyzer_btn.clicked() {
        st.show_analyzer = !st.show_analyzer;
    }
    if st.show_analyzer {
        analyzer_popup(ui, params, st, analyzer_btn.rect);
    }
    let latency_ms = shared.latency.load(Ordering::Relaxed) as f64 / shared.sample_rate() * 1000.0;
    ui.label(RichText::new(format!("{latency_ms:.1} ms")).size(10.0).color(theme::TEXT_DIM))
        .on_hover_text("Plugin latency");

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        param_toggle(ui, setter, &params.bypass, "Bypass", theme::WARN);
        let label = format!(
            "In {:+.1}  Out {:+.1}  Mix {:.0}%",
            params.input_level.value(),
            params.output_level.value(),
            params.mix.value()
        );
        let out_btn = toggle_button(ui, st.show_output, &label, theme::ACTIVE);
        if out_btn.clicked() {
            st.show_output = !st.show_output;
        }
        if st.show_output {
            output_popup(ui, setter, params, shared, st, out_btn.rect);
        }
    });
}

fn analyzer_popup(ui: &mut Ui, params: &TerraceParams, st: &mut UiState, anchor: Rect) {
    let mut a = params.analyzer.read().map(|a| *a).unwrap_or_default();
    let before = a;
    let area = egui::Area::new(egui::Id::unique("analyzer_popup"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(anchor.left(), anchor.top() - 6.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            popup_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (on, label) in [(&mut a.pre, "Pre"), (&mut a.post, "Post"), (&mut a.sidechain, "SC")] {
                        if toggle_button(ui, *on, label, theme::ACTIVE).clicked() {
                            *on = !*on;
                        }
                    }
                    if toggle_button(ui, a.freeze, "Freeze", theme::ACTIVE)
                        .on_hover_text("Hold the maximum spectrum")
                        .clicked()
                    {
                        a.freeze = !a.freeze;
                    }
                });
                egui::Grid::new("analyzer_grid").num_columns(2).show(ui, |ui| {
                    ui.label("Resolution");
                    let names = [(1024, "Low"), (2048, "Medium"), (4096, "High"), (8192, "Maximum")];
                    let current = names.iter().find(|n| n.0 == a.resolution).map_or("High", |n| n.1);
                    ComboBox::from_id_salt("an_res").selected_text(current).show_ui(ui, |ui| {
                        for (n, name) in names {
                            ui.selectable_value(&mut a.resolution, n, name);
                        }
                    });
                    ui.end_row();
                    ui.label("Speed");
                    let speeds = ["Very Slow", "Slow", "Medium", "Fast", "Very Fast"];
                    ComboBox::from_id_salt("an_speed")
                        .selected_text(speeds[a.speed.min(4)])
                        .show_ui(ui, |ui| {
                            for (k, name) in speeds.iter().enumerate() {
                                ui.selectable_value(&mut a.speed, k, *name);
                            }
                        });
                    ui.end_row();
                    ui.label("Tilt");
                    ComboBox::from_id_salt("an_tilt")
                        .selected_text(format!("{} dB/oct", a.tilt))
                        .show_ui(ui, |ui| {
                            for t in [0.0, 1.5, 3.0, 4.5, 6.0] {
                                ui.selectable_value(&mut a.tilt, t, format!("{t} dB/oct"));
                            }
                        });
                    ui.end_row();
                });
            });
        });
    st.overlays.push(area.response.rect);
    if a != before {
        if let Ok(mut s) = params.analyzer.write() {
            *s = a;
        }
    }
}

fn output_popup(ui: &mut Ui, setter: &ParamSetter, params: &TerraceParams, shared: &Shared, st: &mut UiState, anchor: Rect) {
    let stereo = shared.is_stereo();
    let area = egui::Area::new(egui::Id::unique("output_popup"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(anchor.right(), anchor.top() - 6.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            popup_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut input = Knob::new(&params.input_level, setter, "INPUT")
                        .bipolar()
                        .diameter(50.0)
                        .reverse_linked([&params.output_level]);
                    if stereo {
                        input = input.pan_ring(&params.input_pan);
                    }
                    ui.add(input).on_hover_text("Input level (ring: pan). Alt+drag moves the output the other way");
                    let mut output = Knob::new(&params.output_level, setter, "OUTPUT")
                        .bipolar()
                        .diameter(50.0)
                        .reverse_linked([&params.input_level]);
                    if stereo {
                        output = output.pan_ring(&params.output_pan);
                    }
                    ui.add(output).on_hover_text("Output level (ring: pan)");
                    ui.add(Knob::new(&params.mix, setter, "MIX").diameter(50.0))
                        .on_hover_text("Scales all dynamic and static gain changes: 0% is dry, 200% doubles them");
                });
            });
        });
    st.overlays.push(area.response.rect);
}

pub fn meter(ui: &mut Ui, rect: Rect, shared: &Shared, st: &mut UiState, dt: f32) {
    let channels = if shared.is_stereo() { 2 } else { 1 };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::DISPLAY_BG);

    let top_db = 6.0;
    let bottom_db = -60.0;
    let inner = rect.shrink2(egui::vec2(4.0, 10.0));
    let y_for = |db: f32| {
        let t = ((db - bottom_db) / (top_db - bottom_db)).clamp(0.0, 1.0);
        inner.bottom() - t * inner.height()
    };
    let bar_w = (inner.width() - 2.0) / channels as f32;

    for c in 0..channels {
        let peak = shared.output_peak[c].swap(0.0, Ordering::Relaxed);
        let db = 20.0 * (peak + 1e-9).log10();
        st.meter_level[c] = db.max(st.meter_level[c] - 40.0 * dt);
        st.meter_hold[c] = if db > st.meter_hold[c] { db } else { st.meter_hold[c] - 8.0 * dt };

        let x0 = inner.left() + c as f32 * (bar_w + 2.0);
        let bar = Rect::from_min_max(pos2(x0, inner.top()), pos2(x0 + bar_w, inner.bottom()));
        painter.rect_filled(bar, 1.0, theme::PANEL);
        let level = st.meter_level[c];
        let color = if level > 0.0 {
            theme::WARN
        } else if level > -6.0 {
            theme::ACCENT
        } else {
            theme::OK
        };
        let fill = Rect::from_min_max(pos2(bar.left(), y_for(level)), bar.max);
        painter.rect_filled(fill, 1.0, with_alpha(color, 0.85));
        painter.hline(bar.x_range(), y_for(st.meter_hold[c]), Stroke::new(1.5, theme::TEXT));
    }
    for db in [0.0, -12.0, -24.0, -48.0] {
        painter.hline(inner.x_range(), y_for(db), Stroke::new(1.0, with_alpha(theme::BG, 0.8)));
    }
    painter.text(
        pos2(rect.center().x, rect.top() + 2.0),
        Align2::CENTER_TOP,
        format!("{:.0}", st.meter_hold[..channels].iter().fold(-100.0f32, |m, &v| m.max(v)).max(-99.0)),
        FontId::proportional(9.0),
        theme::TEXT_DIM,
    );
}
