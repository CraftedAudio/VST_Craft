//! Floating Spectral ducking / carving panel anchored above the bottom bar.

use super::UiState;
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
) {
    let sp = &params.spectral;
    let enabled = sp.enabled.value();
    let stereo = shared.is_stereo();
    let peak_gr = shared.spectral_peak_gr_db.load(Ordering::Relaxed);

    let area = egui::Area::new(egui::Id::unique("spectral_popup"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(anchor.left(), anchor.top() - 6.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.97))
                .stroke(Stroke::new(1.0, with_alpha(SPECTRAL_COLOR, if enabled { 0.7 } else { 0.35 })))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    // Header row: On/Off, Title, GR readout, Delta, Close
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

                    // Routing row: Mode, Source, Order
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mode").size(11.0).color(theme::TEXT_DIM));
                        enum_combo(ui, "spec_mode", setter, &sp.mode, 108.0);
                        ui.add_space(6.0);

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

                        ui.add_space(6.0);
                        ui.label(RichText::new("Order").size(11.0).color(theme::TEXT_DIM));
                        let ord = sp.order.value();
                        if toggle_button(ui, ord == SpectralOrder::PreEq, "Pre-EQ", theme::ACTIVE)
                            .on_hover_text("Run Spectral carving before the 24 EQ bands")
                            .clicked()
                        {
                            set_param(setter, &sp.order, SpectralOrder::PreEq);
                        }
                        if toggle_button(ui, ord == SpectralOrder::PostEq, "Post-EQ", theme::ACTIVE)
                            .on_hover_text("Run Spectral carving after the 24 EQ bands")
                            .clicked()
                        {
                            set_param(setter, &sp.order, SpectralOrder::PostEq);
                        }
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

                    // Main DSP knobs
                    ui.horizontal(|ui| {
                        valued(ui, &sp.depth, |ui| {
                            ui.add(
                                Knob::new(&sp.depth, setter, "DEPTH")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("Overall carving depth (0 % is flat)");
                        });
                        valued(ui, &sp.sharpness, |ui| {
                            ui.add(
                                Knob::new(&sp.sharpness, setter, "SHARP")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("0 % = broad tonal carving; 100 % = surgical peak & harmonic ducking");
                        });
                        valued(ui, &sp.threshold, |ui| {
                            ui.add(
                                Knob::new(&sp.threshold, setter, "THRESH")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("Level above which the detector starts carving");
                        });
                        valued(ui, &sp.attack, |ui| {
                            ui.add(
                                Knob::new(&sp.attack, setter, "ATTACK")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("How fast carving responds to peaks");
                        });
                        valued(ui, &sp.release, |ui| {
                            ui.add(
                                Knob::new(&sp.release, setter, "RELEASE")
                                    .color(SPECTRAL_COLOR)
                                    .diameter(46.0),
                            )
                            .on_hover_text("How fast carving recovers after peaks drop");
                        });
                    });

                    ui.separator();

                    // Range & Stereo controls
                    ui.horizontal(|ui| {
                        valued(ui, &sp.low_cut, |ui| {
                            ui.add(
                                Knob::new(&sp.low_cut, setter, "LOW CUT")
                                    .color(theme::ACTIVE)
                                    .diameter(38.0),
                            )
                            .on_hover_text("Ignore frequencies below this cutoff");
                        });
                        valued(ui, &sp.high_cut, |ui| {
                            ui.add(
                                Knob::new(&sp.high_cut, setter, "HIGH CUT")
                                    .color(theme::ACTIVE)
                                    .diameter(38.0),
                            )
                            .on_hover_text("Ignore frequencies above this cutoff");
                        });

                        if stereo {
                            ui.separator();
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Stereo").size(11.0).color(theme::TEXT_DIM));
                                    enum_combo(ui, "spec_stmode", setter, &sp.stereo_mode, 64.0);
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Bal").size(11.0).color(theme::TEXT_DIM));
                                    param_slider(ui, setter, &sp.balance, 110.0, SPECTRAL_COLOR)
                                        .on_hover_text("Mid vs Side (or Left vs Right) carving balance");
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Link").size(11.0).color(theme::TEXT_DIM));
                                    param_slider(ui, setter, &sp.stereo_link, 110.0, theme::ACTIVE)
                                        .on_hover_text("Detector link between channels (100 % = linked)");
                                });
                            });
                        }
                    });
                });
        });

    st.overlays.push(area.response.rect);
}

/// A knob with its value written underneath, so the panel reads at a glance (the knob itself
/// shows its label, and the value only while hovered).
fn valued(ui: &mut Ui, param: &FloatParam, knob: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        knob(ui);
        let width = ui.min_rect().width();
        ui.add_sized(
            [width, 12.0],
            egui::Label::new(RichText::new(param.to_string()).size(10.0).color(theme::TEXT)),
        );
    });
}
