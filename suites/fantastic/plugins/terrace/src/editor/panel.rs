//! The floating band controls shown below the selected bands.

use super::display::Coords;
use super::{bands, UiState};
use crate::params::{BandParams, DynMode, TerraceParams};
use crate::shared::Shared;
use egui::{pos2, Align, Align2, CornerRadius, Layout, RichText, Stroke, Ui};
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{set_param, toggle_button};
use craft_gui::Knob;
use nice_plug::prelude::*;

const WIDTH: f32 = 640.0;
const KNOB: f32 = 46.0;
const SMALL_KNOB: f32 = 36.0;

pub fn show(ui: &mut Ui, setter: &ParamSetter, params: &TerraceParams, shared: &Shared, st: &mut UiState, coords: &Coords) {
    let selection: Vec<usize> = st.selection().into_iter().filter(|&i| params.bands[i].used.value()).collect();
    let Some(primary) = st.primary.filter(|p| selection.contains(p)).or(selection.first().copied()) else {
        return;
    };
    let others: Vec<usize> = selection.iter().copied().filter(|&i| i != primary).collect();
    let b = &params.bands[primary];
    let group = |f: fn(&BandParams) -> &FloatParam| -> Vec<&FloatParam> { others.iter().map(|&i| f(&params.bands[i])).collect() };
    let expert = params.expert.value();
    let stereo = shared.is_stereo();
    let color = if selection.len() > 1 { theme::ACCENT } else { super::band_color(primary) };

    let center = crate::params::center_of(b.freq_lo.value(), b.freq_hi.value());
    let rect = coords.rect;
    let x = (coords.x(center as f64) - WIDTH / 2.0).clamp(rect.left() + 6.0, (rect.right() - WIDTH - 6.0).max(rect.left() + 6.0));

    let area = egui::Area::new(egui::Id::unique("band_panel"))
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(x, rect.bottom() - 6.0))
        .order(egui::Order::Middle)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.96))
                .stroke(Stroke::new(1.0, with_alpha(color, 0.6)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 20.0);
                    // Header
                    ui.horizontal(|ui| {
                        let bypassed = b.bypass.value();
                        if toggle_button(ui, bypassed, "Bypass", theme::WARN).on_hover_text("Bypass the selected bands").clicked() {
                            selection.iter().for_each(|&i| set_param(setter, &params.bands[i].bypass, !bypassed));
                        }
                        let title = if selection.len() > 1 {
                            format!("{} bands", selection.len())
                        } else {
                            format!("Band {}", primary + 1)
                        };
                        ui.label(RichText::new(title).color(color).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("×").on_hover_text("Delete the selected bands").clicked() {
                                selection.iter().for_each(|&i| bands::delete(setter, params, i));
                                st.deselect_all();
                            }
                            if toggle_button(ui, expert, "Expert", theme::ACTIVE)
                                .on_hover_text("Side chain triggering and stereo linking options for all bands")
                                .clicked()
                            {
                                set_param(setter, &params.expert, !expert);
                            }
                        });
                    });

                    // Main controls
                    ui.horizontal(|ui| {
                        let detector = st.detector_db[primary];
                        let ring = (detector > -100.0).then(|| b.threshold.preview_normalized(detector));
                        ui.add(
                            Knob::new(&b.threshold, setter, "THRESHOLD")
                                .linked(group(|p| &p.threshold))
                                .meter(ring)
                                .diameter(KNOB)
                                .color(color),
                        )
                        .on_hover_text("Inner ring: the level of the trigger signal");
                        ui.add(Knob::new(&b.range, setter, "RANGE").linked(group(|p| &p.range)).bipolar().diameter(KNOB).color(color))
                            .on_hover_text("Maximum gain change. Negative: downward, positive: upward processing");
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            let mode = b.mode.value();
                            for (label, m) in [("Compress", DynMode::Compress), ("Expand", DynMode::Expand)] {
                                if toggle_button(ui, mode == m, label, color).clicked() {
                                    selection.iter().for_each(|&i| set_param(setter, &params.bands[i].mode, m));
                                }
                            }
                        });
                        ui.add(Knob::new(&b.attack, setter, "ATTACK").linked(group(|p| &p.attack)).diameter(KNOB).color(color))
                            .on_hover_text("Program and frequency dependent; lower bands react more slowly");
                        ui.add(Knob::new(&b.release, setter, "RELEASE").linked(group(|p| &p.release)).diameter(KNOB).color(color));
                        ui.add(Knob::new(&b.ratio, setter, "RATIO").linked(group(|p| &p.ratio)).diameter(SMALL_KNOB).color(color));
                        ui.add(Knob::new(&b.knee, setter, "KNEE").linked(group(|p| &p.knee)).diameter(SMALL_KNOB).color(color));
                        ui.add(
                            Knob::new(&b.lookahead, setter, "LOOKAHEAD")
                                .linked(group(|p| &p.lookahead))
                                .diameter(SMALL_KNOB)
                                .color(color)
                                .enabled(params.lookahead_on.value()),
                        )
                        .on_hover_text("Enable Lookahead in the bottom bar to use this");
                        let mut level = Knob::new(&b.level, setter, "OUTPUT").linked(group(|p| &p.level)).bipolar().diameter(KNOB).color(color);
                        if stereo {
                            level = level.pan_ring(&b.pan);
                        }
                        ui.add(level).on_hover_text("Band output level (the peak dot). Ring: mid/side balance");
                    });

                    if expert {
                        ui.separator();
                        ui.horizontal(|ui| {
                            let free = b.sc_free.value();
                            for (label, on) in [("Band", false), ("Free", true)] {
                                if toggle_button(ui, free == on, label, theme::ACTIVE)
                                    .on_hover_text("Trigger on the band itself, or on a freely chosen frequency range")
                                    .clicked()
                                {
                                    selection.iter().for_each(|&i| set_param(setter, &params.bands[i].sc_free, on));
                                }
                            }
                            ui.add_space(4.0);
                            let ext = b.sc_ext.value();
                            for (label, on) in [("In", false), ("Ext", true)] {
                                if toggle_button(ui, ext == on, label, theme::ACTIVE)
                                    .on_hover_text("Internal input or the external side chain")
                                    .clicked()
                                {
                                    selection.iter().for_each(|&i| set_param(setter, &params.bands[i].sc_ext, on));
                                }
                            }
                            ui.add_space(4.0);
                            let audition = b.audition.value();
                            let r = toggle_button(ui, audition, "Audition", theme::ACCENT)
                                .on_hover_text("Listen to the trigger signal");
                            if r.clicked() {
                                selection.iter().for_each(|&i| set_param(setter, &params.bands[i].audition, !audition));
                            }
                            if free {
                                ui.add(Knob::new(&b.sc_lo, setter, "SC LOW").linked(group(|p| &p.sc_lo)).diameter(SMALL_KNOB));
                                ui.add(Knob::new(&b.sc_hi, setter, "SC HIGH").linked(group(|p| &p.sc_hi)).diameter(SMALL_KNOB));
                            }
                            if stereo {
                                ui.add(Knob::new(&b.link, setter, "STEREO LINK").linked(group(|p| &p.link)).diameter(SMALL_KNOB))
                                    .on_hover_text("0-100%: unlinked to fully linked. Beyond 100%: mid-only or side-only processing");
                                let side = b.link_side.value();
                                if toggle_button(ui, side, if side { "Side" } else { "Mid" }, theme::ACTIVE)
                                    .on_hover_text("Which signal is processed when Stereo Link is above 100%")
                                    .clicked()
                                {
                                    selection.iter().for_each(|&i| set_param(setter, &params.bands[i].link_side, !side));
                                }
                            }
                        });
                    }
                });
        });
    st.overlays.push(area.response.rect);
}
