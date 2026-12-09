//! Floating Spectral ducking / carving panel anchored above the bottom bar.

use super::{bands, EditLayer, UiState};
use crate::params::{EqParams, SpectralMode, SpectralOrder, SpectralSource};
use crate::shared::Shared;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{enum_combo, param_slider, param_toggle, set_param, toggle_button};
use craft_gui::Knob;
use egui::{pos2, Align2, Color32, CornerRadius, Rect, RichText, Stroke, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

pub const SPECTRAL_COLOR: Color32 = Color32::from_rgb(0x38, 0xc9, 0xd8);

pub fn show(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    anchor: Rect,
    keep_open_rects: &[Rect],
) {
    const PANEL_WIDTH: f32 = 516.0;
    let sp = &params.spectral;
    let enabled = sp.enabled.value();
    let stereo = shared.is_stereo();
    let peak_gr = shared.spectral_peak_gr_db.load(Ordering::Relaxed);
    let popup_was_open = egui::Popup::is_any_open(ui.ctx());

    let area = egui::Area::new(egui::Id::unique("spectral_popup"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(anchor.left(), anchor.top() - 6.0))
        .constrain(true)
        .order(egui::Order::Middle)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.97))
                .stroke(Stroke::new(1.0, with_alpha(SPECTRAL_COLOR, if enabled { 0.7 } else { 0.35 })))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(PANEL_WIDTH);

                    // Header row: On/Off, Title, GR readout, Listen, Delta, Close
                    ui.horizontal(|ui| {
                        let on_label = if enabled { "ON" } else { "OFF" };
                        param_toggle(ui, setter, &sp.enabled, on_label, SPECTRAL_COLOR)
                            .on_hover_text("Enable or bypass the Spectral carving stage");
                        ui.label(
                            RichText::new("SPECTRAL")
                                .color(SPECTRAL_COLOR)
                                .strong()
                                .size(13.0),
                        );
                        ui.add_space(6.0);
                        let gr_text = if enabled && peak_gr < -0.05 {
                            format!("{peak_gr:.1} dB")
                        } else {
                            "0.0 dB".to_string()
                        };
                        ui.label(
                            RichText::new(gr_text)
                                .size(11.0)
                                .color(if enabled && peak_gr < -0.05 {
                                    SPECTRAL_COLOR
                                } else {
                                    theme::TEXT_DIM
                                }),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(egui::Button::new("×").small())
                                .on_hover_text("Close Spectral panel")
                                .clicked()
                            {
                                st.show_spectral = false;
                            }
                            param_toggle(ui, setter, &sp.delta, "Delta", theme::WARN)
                                .on_hover_text("Audition only the frequencies being carved away");
                            param_toggle(ui, setter, &sp.listen, "Listen", theme::ACTIVE)
                                .on_hover_text("Audition the Spectral detector input (side chain or internal)");
                        });
                    });

                    ui.separator();

                    // Routing row: Mode, Source, Order (flush right)
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mode").size(11.0).color(theme::TEXT_DIM));
                        enum_combo(ui, "spec_mode", setter, &sp.mode, 108.0);
                        ui.add_space(12.0);

                        ui.label(RichText::new("Source").size(11.0).color(theme::TEXT_DIM));
                        let src = sp.source.value();
                        if toggle_button(
                            ui,
                            src == SpectralSource::SideChain,
                            "Side Chain",
                            SPECTRAL_COLOR,
                        )
                        .on_hover_text("Duck the main signal using the external side chain input")
                        .clicked()
                        {
                            set_param(setter, &sp.source, SpectralSource::SideChain);
                        }
                        if toggle_button(
                            ui,
                            src == SpectralSource::Internal,
                            "Internal",
                            SPECTRAL_COLOR,
                        )
                        .on_hover_text("Self-suppress resonances using the main input signal")
                        .clicked()
                        {
                            set_param(setter, &sp.source, SpectralSource::Internal);
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let ord = sp.order.value();
                            if toggle_button(ui, ord == SpectralOrder::PostEq, "Post-EQ", theme::ACTIVE)
                                .on_hover_text("Run Spectral carving after the 24 EQ bands")
                                .clicked()
                            {
                                set_param(setter, &sp.order, SpectralOrder::PostEq);
                            }
                            if toggle_button(ui, ord == SpectralOrder::PreEq, "Pre-EQ", theme::ACTIVE)
                                .on_hover_text("Run Spectral carving before the 24 EQ bands")
                                .clicked()
                            {
                                set_param(setter, &sp.order, SpectralOrder::PreEq);
                            }
                            ui.label(RichText::new("Order").size(11.0).color(theme::TEXT_DIM));
                        });
                    });

                    if enabled
                        && sp.source.value() == SpectralSource::SideChain
                        && !shared.spectral_sc_present.load(Ordering::Relaxed)
                    {
                        ui.label(
                            RichText::new("Waiting for side chain input (route an auxiliary side chain bus in your DAW)")
                                .size(10.0)
                                .color(theme::WARN),
                        );
                    }
                    if sp.mode.value() == SpectralMode::LinearPhase {
                        let lat = shared.spectral_latency.load(Ordering::Relaxed);
                        ui.label(
                            RichText::new(format!("Linear Phase FIR ({lat} samples PDC)"))
                                .size(10.0)
                                .color(theme::TEXT_DIM),
                        );
                    }

                    ui.add_space(4.0);

                    // Main DSP knobs evenly spaced across PANEL_WIDTH
                    ui.columns(5, |cols| {
                        valued(&mut cols[0], &sp.depth, |ui| {
                            ui.add(
                                Knob::new(&sp.depth, setter, "DEPTH")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("Overall carving depth (0 % is flat)");
                        });
                        valued(&mut cols[1], &sp.sharpness, |ui| {
                            ui.add(
                                Knob::new(&sp.sharpness, setter, "SHARP")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("0 % = broad tonal carving; 100 % = surgical peak & harmonic ducking");
                        });
                        valued(&mut cols[2], &sp.threshold, |ui| {
                            ui.add(
                                Knob::new(&sp.threshold, setter, "THRESH")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("Level above which the detector starts carving");
                        });
                        valued(&mut cols[3], &sp.attack, |ui| {
                            ui.add(
                                Knob::new(&sp.attack, setter, "ATTACK")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("How fast carving responds to peaks");
                        });
                        valued(&mut cols[4], &sp.release, |ui| {
                            ui.add(
                                Knob::new(&sp.release, setter, "RELEASE")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("How fast carving recovers after peaks drop");
                        });
                    });

                    ui.separator();

                    // Weighting EQ row: enable & edit layer left; copy & clear flush right
                    ui.horizontal(|ui| {
                        param_toggle(ui, setter, &sp.weight_eq_enabled, "Weight EQ", SPECTRAL_COLOR)
                            .on_hover_text("Enable or bypass the 24-band Spectral detector weighting curve");
                        let editing_weight = st.edit_layer == EditLayer::Spectral;
                        if toggle_button(
                            ui,
                            editing_weight,
                            if editing_weight { "Editing Weight EQ" } else { "Edit Curve" },
                            SPECTRAL_COLOR,
                        )
                        .on_hover_text("Switch the EQ display to edit the 24-band Spectral Weighting EQ")
                        .clicked()
                        {
                            st.edit_layer = if editing_weight {
                                EditLayer::Main
                            } else {
                                EditLayer::Spectral
                            };
                            st.label = None;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button("Clear")
                                .on_hover_text("Remove all Spectral Weighting EQ bands")
                                .clicked()
                            {
                                bands::clear_all_in(setter, &params.spectral.bands);
                                st.weight.deselect_all();
                            }
                            if ui
                                .button("Copy Main")
                                .on_hover_text("Copy Main EQ bands into Spectral Weighting EQ")
                                .clicked()
                            {
                                bands::copy_main_to_weight(setter, params);
                            }
                        });
                    });

                    ui.separator();

                    // Range & Stereo controls
                    if stereo {
                        const RANGE_GROUP_W: f32 = 148.0;
                        const RANGE_GROUP_H: f32 = 82.0;
                        const LABEL_COL_W: f32 = 46.0;
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(RANGE_GROUP_W, RANGE_GROUP_H),
                                egui::Layout::top_down(egui::Align::Center),
                                |ui| {
                                    ui.columns(2, |cols| {
                                        valued(&mut cols[0], &sp.low_cut, |ui| {
                                            ui.add(
                                                Knob::new(&sp.low_cut, setter, "LOW CUT")
                                                    .color(theme::ACTIVE)
                                                    .diameter(38.0),
                                            )
                                            .on_hover_text("Ignore frequencies below this cutoff");
                                        });
                                        valued(&mut cols[1], &sp.high_cut, |ui| {
                                            ui.add(
                                                Knob::new(&sp.high_cut, setter, "HIGH CUT")
                                                    .color(theme::ACTIVE)
                                                    .diameter(38.0),
                                            )
                                            .on_hover_text("Ignore frequencies above this cutoff");
                                        });
                                    });
                                },
                            );

                            ui.separator();
                            ui.add_space(4.0);

                            let right_w = ui.available_width();
                            let slider_w = (right_w - LABEL_COL_W - 8.0).max(120.0);
                            ui.vertical(|ui| {
                                ui.add_space(6.0);
                                egui::Grid::new("spectral_stereo_grid")
                                    .num_columns(2)
                                    .min_col_width(LABEL_COL_W)
                                    .spacing([8.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Stereo").size(11.0).color(theme::TEXT_DIM));
                                        enum_combo(ui, "spec_stmode", setter, &sp.stereo_mode, 96.0);
                                        ui.end_row();

                                        ui.label(RichText::new("Bal").size(11.0).color(theme::TEXT_DIM));
                                        param_slider(ui, setter, &sp.balance, slider_w, SPECTRAL_COLOR)
                                            .on_hover_text("Mid vs Side (or Left vs Right) carving balance");
                                        ui.end_row();

                                        ui.label(RichText::new("Link").size(11.0).color(theme::TEXT_DIM));
                                        param_slider(ui, setter, &sp.stereo_link, slider_w, theme::ACTIVE)
                                            .on_hover_text("Detector link between channels (100 % = linked)");
                                        ui.end_row();
                                    });
                            });
                        });
                    } else {
                        ui.columns(2, |cols| {
                            valued(&mut cols[0], &sp.low_cut, |ui| {
                                ui.add(
                                    Knob::new(&sp.low_cut, setter, "LOW CUT")
                                        .color(theme::ACTIVE)
                                        .diameter(38.0),
                                )
                                .on_hover_text("Ignore frequencies below this cutoff");
                            });
                            valued(&mut cols[1], &sp.high_cut, |ui| {
                                ui.add(
                                    Knob::new(&sp.high_cut, setter, "HIGH CUT")
                                        .color(theme::ACTIVE)
                                        .diameter(38.0),
                                )
                                .on_hover_text("Ignore frequencies above this cutoff");
                            });
                        });
                    }
                });
        });

    let rect = area.response.rect;
    st.overlays.push(rect);

    let popup_is_open = egui::Popup::is_any_open(ui.ctx());
    let clicked_outside = !popup_was_open
        && !popup_is_open
        && ui.input(|i| i.pointer.any_pressed())
        && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
            let over_foreground = ui
                .ctx()
                .layer_id_at(p)
                .is_some_and(|l| l.order == egui::Order::Foreground);
            !rect.contains(p)
                && !over_foreground
                && !keep_open_rects.iter().any(|r| r.contains(p))
        });
    if clicked_outside {
        st.show_spectral = false;
    }
}

/// A knob with its value written underneath, so the panel reads at a glance (the knob itself
/// shows its label, and the value only while hovered).
fn valued(ui: &mut Ui, param: &FloatParam, knob: impl FnOnce(&mut Ui)) {
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        knob(ui);
        ui.label(RichText::new(param.to_string()).size(10.0).color(theme::TEXT));
    });
}
