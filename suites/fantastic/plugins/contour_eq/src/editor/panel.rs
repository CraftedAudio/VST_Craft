//! Floating band controls shown under the selected bands.

use super::bands;
use super::coords::Coords;
use super::display::SAT_COLOR;
use super::UiState;
use crate::params::{BandParams, EqParams, Placement, SatType, ShapeParam, SlopeParam, THRESHOLD_AUTO};
use crate::shared::Shared;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{param_slider, set_param, toggle_button};
use craft_gui::Knob;
use egui::{pos2, Align2, ComboBox, CornerRadius, Stroke, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

/// Sets a value on every targeted band.
fn set_all<P: Param>(
    setter: &ParamSetter,
    params: &EqParams,
    targets: &[usize],
    field: impl Fn(&BandParams) -> &P,
    value: P::Plain,
) where
    P::Plain: Copy,
{
    for &t in targets {
        set_param(setter, field(&params.bands[t]), value);
    }
}

pub fn show(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    coords: &Coords,
) {
    let Some(i) = st.primary else { return };
    if !params.bands[i].used.value() {
        return;
    }
    let targets = st.selection();
    let b = &params.bands[i];
    let others: Vec<usize> = targets.iter().copied().filter(|&t| t != i).collect();
    let color = bands::color(i);
    let shape = b.shape();
    let stereo = shared.is_stereo();

    let x = coords.x(b.freq.value() as f64);
    let anchor = pos2(x, coords.rect.bottom() - 6.0);
    let bounds = coords.rect.shrink(6.0);

    let area = egui::Area::new(egui::Id::unique("band_panel"))
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(anchor)
        .constrain_to(bounds)
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.96))
                .stroke(Stroke::new(1.0, with_alpha(color, 0.5)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Enable, shape, slope
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let on = b.enabled.value();
                                if toggle_button(ui, on, if on { "ON" } else { "OFF" }, theme::OK)
                                    .on_hover_text("Enable/bypass the selected bands")
                                    .clicked()
                                {
                                    set_all(setter, params, &targets, |p| &p.enabled, !on);
                                }
                                ui.label(
                                    egui::RichText::new(format!("Band {}", i + 1))
                                        .color(color)
                                        .strong(),
                                );
                            });
                            ComboBox::from_id_salt("shape")
                                .width(104.0)
                                .selected_text(b.shape.value().name())
                                .show_ui(ui, |ui| {
                                    for s in ShapeParam::ALL {
                                        if ui.selectable_label(b.shape.value() == s, s.name()).clicked() {
                                            set_all(setter, params, &targets, |p| &p.shape, s);
                                        }
                                    }
                                });
                            ComboBox::from_id_salt("slope")
                                .width(104.0)
                                .selected_text(b.slope.value().name())
                                .show_ui(ui, |ui| {
                                    for s in SlopeParam::ALL {
                                        if s.db() < shape.min_slope() {
                                            continue;
                                        }
                                        if ui.selectable_label(b.slope.value() == s, s.name()).clicked() {
                                            set_all(setter, params, &targets, |p| &p.slope, s);
                                        }
                                    }
                                });
                        });
                        ui.separator();

                        ui.add(
                            Knob::new(&b.freq, setter, "FREQ")
                                .linked(others.iter().map(|&t| &params.bands[t].freq))
                                .color(color)
                                .diameter(50.0),
                        );
                        let live = shared.dyn_gain_db[i].load(Ordering::Relaxed);
                        let mut gain_knob = Knob::new(&b.gain, setter, "GAIN")
                            .linked(others.iter().map(|&t| &params.bands[t].gain))
                            .color(color)
                            .bipolar()
                            .diameter(56.0)
                            .enabled(shape.has_gain());
                        if shape.supports_dynamics() {
                            gain_knob = gain_knob.ring(
                                targets.iter().map(|&t| &params.bands[t].dyn_range),
                                b.is_dynamic().then_some(live),
                            );
                        }
                        ui.add(gain_knob).on_hover_text(
                            "Drag the outer ring (or Alt+wheel) to set the dynamic range",
                        );
                        ui.add(
                            Knob::new(&b.q, setter, "Q")
                                .linked(others.iter().map(|&t| &params.bands[t].q))
                                .color(color)
                                .diameter(50.0)
                                .enabled(shape.has_q(b.slope.value().db())),
                        );
                        ui.separator();

                        // Navigation, gain-Q, delete
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let order = bands::used_by_freq(params);
                                let pos = order.iter().position(|&o| o == i).unwrap_or(0);
                                if ui.small_button("<").on_hover_text("Previous band").clicked() && pos > 0 {
                                    st.select_only(order[pos - 1]);
                                }
                                if ui.small_button(">").on_hover_text("Next band").clicked()
                                    && pos + 1 < order.len()
                                {
                                    st.select_only(order[pos + 1]);
                                }
                            });
                            let gq = b.gain_q.value();
                            if toggle_button(ui, gq, "Gain-Q", theme::ACTIVE)
                                .on_hover_text("Analog-style gain/Q interaction (bell only)")
                                .clicked()
                            {
                                set_all(setter, params, &targets, |p| &p.gain_q, !gq);
                            }
                            if toggle_button(ui, false, "Delete", theme::WARN).clicked() {
                                for &t in &targets {
                                    bands::delete(setter, params, t);
                                }
                                st.deselect_all();
                            }
                        });

                        if stereo {
                            ui.separator();
                            ui.vertical(|ui| {
                                ComboBox::from_id_salt("placement")
                                    .width(74.0)
                                    .selected_text(b.placement.value().name())
                                    .show_ui(ui, |ui| {
                                        for p in Placement::ALL {
                                            if ui.selectable_label(b.placement.value() == p, p.name()).clicked() {
                                                set_all(setter, params, &targets, |x| &x.placement, p);
                                            }
                                        }
                                    });
                                if toggle_button(ui, false, "Split", theme::ACTIVE)
                                    .on_hover_text("Split into a Left/Right (or Mid/Side) pair")
                                    .clicked()
                                {
                                    for &t in &targets {
                                        bands::split(setter, params, &mut st.reserved, t);
                                    }
                                }
                            });
                        }

                        if shape.supports_dynamics() {
                            ui.separator();
                            ui.vertical(|ui| {
                                let dynamic = b.is_dynamic();
                                if toggle_button(ui, dynamic, "Dynamic", theme::ACCENT)
                                    .on_hover_text("Make the band dynamic / clear dynamics")
                                    .clicked()
                                {
                                    let v = if dynamic { 0.0 } else { -6.0 };
                                    set_all(setter, params, &targets, |p| &p.dyn_range, v);
                                }
                                if dynamic {
                                    let on = b.dyn_enabled.value();
                                    if toggle_button(ui, on, "Dyn On", theme::OK)
                                        .on_hover_text("Bypass the dynamic behavior")
                                        .clicked()
                                    {
                                        set_all(setter, params, &targets, |p| &p.dyn_enabled, !on);
                                    }
                                    let custom = b.dyn_custom.value();
                                    if toggle_button(ui, custom, if custom { "<< Auto" } else { "Custom >>" }, theme::ACTIVE)
                                        .on_hover_text("Customize threshold, attack, release and side chain")
                                        .clicked()
                                    {
                                        set_all(setter, params, &targets, |p| &p.dyn_custom, !custom);
                                    }
                                }
                            });
                        }

                        // Saturation: type and amount
                        ui.separator();
                        ui.vertical(|ui| {
                            ComboBox::from_id_salt("sat_type")
                                .width(84.0)
                                .selected_text(b.sat_type.value().name())
                                .show_ui(ui, |ui| {
                                    for t in SatType::ALL {
                                        if ui.selectable_label(b.sat_type.value() == t, t.name()).clicked() {
                                            set_all(setter, params, &targets, |p| &p.sat_type, t);
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "Saturation color for this band's frequency region.\n\
                                     Tape: soft, rounds peaks. Tube: warm, even harmonics.\n\
                                     Transistor: harder, brighter. Sheen: transformer-style, airy top.",
                                );
                            let level = shared.sat_db[i].load(Ordering::Relaxed);
                            let drive = (b.sat_amount.value() > 0.0).then(|| ((level + 60.0) / 50.0).clamp(0.0, 1.0));
                            ui.add(
                                Knob::new(&b.sat_amount, setter, "SATURATE")
                                    .linked(others.iter().map(|&t| &params.bands[t].sat_amount))
                                    .color(SAT_COLOR)
                                    .diameter(36.0)
                                    .meter(drive),
                            )
                            .on_hover_text("Saturates only this band's region; 0 % is off");
                        });
                    });

                    // M/S Blend: fade between mid and side and offset the side copy
                    if stereo && b.placement.value() == Placement::MsBlend {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("M/S BLEND").size(11.0).color(theme::TEXT_DIM));
                            ui.add(
                                Knob::new(&b.ms_blend, setter, "MID / SIDE")
                                    .linked(others.iter().map(|&t| &params.bands[t].ms_blend))
                                    .color(color)
                                    .diameter(40.0)
                                    .bipolar(),
                            )
                            .on_hover_text("Left: mid only. Center: both in full. Right: side only");
                            ui.add(
                                Knob::new(&b.ms_freq, setter, "SIDE FREQ")
                                    .linked(others.iter().map(|&t| &params.bands[t].ms_freq))
                                    .color(color)
                                    .diameter(40.0)
                                    .bipolar(),
                            )
                            .on_hover_text("Moves the side copy up or down, in octaves from the band frequency");
                            ui.add(
                                Knob::new(&b.ms_gain, setter, "SIDE GAIN")
                                    .linked(others.iter().map(|&t| &params.bands[t].ms_gain))
                                    .color(color)
                                    .diameter(40.0)
                                    .bipolar()
                                    .enabled(shape.has_gain()),
                            )
                            .on_hover_text("Gives the side copy more or less gain than the band");
                        });
                    }

                    if shape.supports_dynamics() && b.is_dynamic() && b.dyn_custom.value() {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Threshold").size(11.0).color(theme::TEXT_DIM));
                            let r = param_slider(ui, setter, &b.threshold, 150.0, theme::WARN);
                            // Mark the current detector level on the slider
                            let level = shared.detector_db[i].load(Ordering::Relaxed);
                            let t = ((level + 60.0) / (60.0 - THRESHOLD_AUTO.abs())).clamp(0.0, 1.0);
                            let x = r.rect.left() + t * r.rect.width();
                            ui.painter().vline(x, r.rect.y_range(), Stroke::new(2.0, theme::ACCENT));

                            let sc = b.sidechain.value();
                            if toggle_button(ui, sc, "Ext SC", theme::ACTIVE)
                                .on_hover_text("Trigger from the external side chain input")
                                .clicked()
                            {
                                set_all(setter, params, &targets, |p| &p.sidechain, !sc);
                            }
                            ui.add(
                                Knob::new(&b.attack, setter, "ATTACK")
                                    .linked(others.iter().map(|&t| &params.bands[t].attack))
                                    .diameter(34.0)
                                    .bipolar(),
                            );
                            ui.add(
                                Knob::new(&b.release, setter, "RELEASE")
                                    .linked(others.iter().map(|&t| &params.bands[t].release))
                                    .diameter(34.0)
                                    .bipolar(),
                            );
                        });
                    }
                });
        });
    st.overlays.push(area.response.rect);
}
