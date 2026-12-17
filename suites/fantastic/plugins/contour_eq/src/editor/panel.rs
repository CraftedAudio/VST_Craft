//! Floating band controls shown under the selected bands.

use super::bands::{self, BandSlot};
use super::coords::Coords;
use super::display::SAT_COLOR;
use super::spectral_panel::SPECTRAL_COLOR;
use super::{EditLayer, LayerState, UiState};
use crate::params::{
    BandParams, EqParams, Placement, SatType, ShapeParam, SlopeParam, SpectralBandParams,
    WeightPlacement, NUM_BANDS, THRESHOLD_AUTO,
};
use crate::shared::Shared;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{param_slider, set_param, toggle_button};
use craft_gui::Knob;
use egui::{pos2, Align2, Color32, ComboBox, CornerRadius, Stroke, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

/// Sets a value on every targeted band slot.
fn set_all_in<B: BandSlot, P: Param>(
    setter: &ParamSetter,
    bands: &[B; NUM_BANDS],
    targets: &[usize],
    field: impl Fn(&B) -> &P,
    value: P::Plain,
) where
    P::Plain: Copy,
{
    for &t in targets {
        set_param(setter, field(&bands[t]), value);
    }
}

/// Sets a value on every targeted main band.
fn set_all<P: Param>(
    setter: &ParamSetter,
    params: &EqParams,
    targets: &[usize],
    field: impl Fn(&BandParams) -> &P,
    value: P::Plain,
) where
    P::Plain: Copy,
{
    set_all_in(setter, &params.bands, targets, field, value);
}

#[allow(clippy::too_many_arguments)]
fn show_common_band_controls<'p, B: BandSlot>(
    ui: &mut Ui,
    setter: &ParamSetter,
    slots: &'p [B; NUM_BANDS],
    layer: &mut LayerState,
    i: usize,
    targets: &[usize],
    others: &[usize],
    color: Color32,
    title: &str,
    gain_ring: Option<(Vec<&'p FloatParam>, Option<f32>)>,
    gain_q_ui: Option<(&'static str, bool, &mut bool)>,
) {
    let b = &slots[i];
    let shape = b.shape_p().value().shape();

    // Enable, shape, slope
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            let on = b.enabled_p().value();
            if toggle_button(ui, on, if on { "ON" } else { "OFF" }, theme::OK)
                .on_hover_text("Enable/bypass the selected bands")
                .clicked()
            {
                set_all_in(setter, slots, targets, |p| p.enabled_p(), !on);
            }
            ui.label(egui::RichText::new(title).color(color).strong());
        });
        ComboBox::from_id_salt("shape")
            .width(104.0)
            .selected_text(b.shape_p().value().name())
            .show_ui(ui, |ui| {
                for s in ShapeParam::ALL {
                    if ui.selectable_label(b.shape_p().value() == s, s.name()).clicked() {
                        set_all_in(setter, slots, targets, |p| p.shape_p(), s);
                    }
                }
            });
        ComboBox::from_id_salt("slope")
            .width(104.0)
            .selected_text(b.slope_p().value().name())
            .show_ui(ui, |ui| {
                for s in SlopeParam::ALL {
                    if s.db() < shape.min_slope() {
                        continue;
                    }
                    if ui.selectable_label(b.slope_p().value() == s, s.name()).clicked() {
                        set_all_in(setter, slots, targets, |p| p.slope_p(), s);
                    }
                }
            });
    });
    ui.separator();

    ui.add(
        Knob::new(b.freq_p(), setter, "FREQ")
            .linked(others.iter().map(|&t| slots[t].freq_p()))
            .color(color)
            .diameter(50.0),
    );
    let mut gain_knob = Knob::new(b.gain_p(), setter, "GAIN")
        .linked(others.iter().map(|&t| slots[t].gain_p()))
        .color(color)
        .bipolar()
        .diameter(56.0)
        .enabled(shape.has_gain());
    if let Some((ring_params, ring_live)) = gain_ring {
        gain_knob = gain_knob.ring(ring_params, ring_live);
    }
    let gain_resp = ui.add(gain_knob);
    if gain_q_ui.is_some() {
        gain_resp.on_hover_text("Drag the outer ring (or Alt+wheel) to set the dynamic range");
    }
    ui.add(
        Knob::new(b.q_p(), setter, "Q")
            .linked(others.iter().map(|&t| slots[t].q_p()))
            .color(color)
            .diameter(50.0)
            .enabled(shape.has_q(b.slope_p().value().db())),
    );
    ui.separator();

    // Navigation, optional gain-Q, delete
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            let order = bands::used_by_freq_in(slots);
            let pos = order.iter().position(|&o| o == i).unwrap_or(0);
            if ui.small_button("<").on_hover_text("Previous band").clicked() && pos > 0 {
                layer.select_only(order[pos - 1]);
            }
            if ui.small_button(">").on_hover_text("Next band").clicked() && pos + 1 < order.len() {
                layer.select_only(order[pos + 1]);
            }
        });
        if let Some((hover, gq, toggle_gq)) = gain_q_ui {
            if toggle_button(ui, gq, "Gain-Q", theme::ACTIVE)
                .on_hover_text(hover)
                .clicked()
            {
                *toggle_gq = true;
            }
        }
        if toggle_button(ui, false, "Delete", theme::WARN).clicked() {
            for &t in targets {
                bands::delete_in(setter, slots, t);
            }
            layer.deselect_all();
        }
    });
}

pub fn show(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    coords: &Coords,
) {
    match st.edit_layer {
        EditLayer::Main => show_main(ui, setter, params, shared, st, coords),
        EditLayer::Spectral => show_weight(ui, setter, params, shared, st, coords),
    }
}

fn show_main(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    coords: &Coords,
) {
    let Some(i) = st.main.primary else { return };
    if !params.bands[i].used.value() {
        return;
    }
    let targets = st.main.selection();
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
        .order(egui::Order::Middle)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.96))
                .stroke(Stroke::new(1.0, with_alpha(color, 0.5)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    let mut toggle_gq = false;
                    let gq = b.gain_q.value();
                    let live = shared.dyn_gain_db[i].load(Ordering::Relaxed);
                    ui.horizontal(|ui| {
                        let gain_ring = shape.supports_dynamics().then(|| {
                            (
                                targets.iter().map(|&t| &params.bands[t].dyn_range).collect(),
                                b.is_dynamic().then_some(live),
                            )
                        });
                        show_common_band_controls(
                            ui,
                            setter,
                            &params.bands,
                            &mut st.main,
                            i,
                            &targets,
                            &others,
                            color,
                            &format!("Band {}", i + 1),
                            gain_ring,
                            Some(("Analog-style gain/Q interaction (bell only)", gq, &mut toggle_gq)),
                        );
                        if toggle_gq {
                            set_all(setter, params, &targets, |p| &p.gain_q, !gq);
                        }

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
                                        bands::split(setter, params, &mut st.main.reserved, t);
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

fn show_weight(
    ui: &mut Ui,
    setter: &ParamSetter,
    params: &EqParams,
    shared: &Shared,
    st: &mut UiState,
    coords: &Coords,
) {
    let Some(i) = st.weight.primary else { return };
    if !params.spectral.bands[i].used.value() {
        return;
    }
    let targets = st.weight.selection();
    let b = &params.spectral.bands[i];
    let others: Vec<usize> = targets.iter().copied().filter(|&t| t != i).collect();
    let color = SPECTRAL_COLOR;
    let stereo = shared.is_stereo();

    let x = coords.x(b.freq.value() as f64);
    let anchor = pos2(x, coords.rect.bottom() - 6.0);
    let bounds = coords.rect.shrink(6.0);

    let area = egui::Area::new(egui::Id::unique("weight_band_panel"))
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(anchor)
        .constrain_to(bounds)
        .order(egui::Order::Middle)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.96))
                .stroke(Stroke::new(1.0, with_alpha(color, 0.55)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        show_common_band_controls(
                            ui,
                            setter,
                            &params.spectral.bands,
                            &mut st.weight,
                            i,
                            &targets,
                            &others,
                            color,
                            &format!("Weight {}", i + 1),
                            None,
                            None,
                        );
                        if stereo {
                            ui.separator();
                            ui.vertical(|ui| {
                                ComboBox::from_id_salt("weight_placement")
                                    .width(74.0)
                                    .selected_text(b.placement.value().name())
                                    .show_ui(ui, |ui| {
                                        for p in WeightPlacement::ALL {
                                            if ui.selectable_label(b.placement.value() == p, p.name()).clicked() {
                                                set_all_in(
                                                    setter,
                                                    &params.spectral.bands,
                                                    &targets,
                                                    |x: &SpectralBandParams| &x.placement,
                                                    p,
                                                );
                                            }
                                        }
                                    });
                                if toggle_button(ui, false, "Split", theme::ACTIVE)
                                    .on_hover_text("Split into a Left/Right (or Mid/Side) weighting pair")
                                    .clicked()
                                {
                                    for &t in &targets {
                                        bands::split_weight(setter, params, &mut st.weight.reserved, t);
                                    }
                                }
                            });
                        }
                    });
                });
        });
    st.overlays.push(area.response.rect);
}
