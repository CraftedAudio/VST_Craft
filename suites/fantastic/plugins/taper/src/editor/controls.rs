//! The main compressor controls.

use super::UiState;
use crate::params::{CharacterMode, Routing, Style, TaperParams};
use crate::shared::Shared;
use egui::{Align, Layout, RichText, Ui};
use craft_gui::theme;
use craft_gui::widgets::{param_slider, param_toggle, set_param, toggle_button};
use craft_gui::Knob;
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

fn caption(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(10.0).color(theme::TEXT_DIM));
}

fn style_menu(ui: &mut Ui, setter: &ParamSetter, params: &TaperParams) {
    let current = params.style.value();
    egui::ComboBox::from_id_salt("style")
        .width(118.0)
        .selected_text(RichText::new(current.name()).strong())
        .show_ui(ui, |ui| {
            for (group, styles) in Style::GROUPS {
                ui.label(RichText::new(group).size(10.0).color(theme::TEXT_DIM));
                for &s in styles {
                    if ui
                        .selectable_label(s == current, s.name())
                        .on_hover_text(s.description())
                        .clicked()
                    {
                        set_param(setter, &params.style, s);
                    }
                }
            }
        })
        .response
        .on_hover_text(current.description());
}

fn character_panel(ui: &mut Ui, setter: &ParamSetter, params: &TaperParams, st: &mut UiState) {
    let mode = params.character.value();
    let label = match mode {
        CharacterMode::Off => "Character: Off".to_string(),
        m => format!("Character: {}", CharacterMode::variants()[m.to_index()]),
    };
    let button = toggle_button(ui, mode != CharacterMode::Off, &label, theme::ACCENT);
    if button.clicked() {
        st.show_character = !st.show_character;
    }
    // Mouse wheel cycles the modes, as in the manual
    if button.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 20.0 {
            let n = CharacterMode::variants().len() as i32;
            let next = (mode.to_index() as i32 + if scroll > 0.0 { 1 } else { -1 }).rem_euclid(n);
            set_param(setter, &params.character, CharacterMode::from_index(next as usize));
        }
    }
    if !st.show_character {
        return;
    }
    let area = egui::Area::new(egui::Id::unique("character_panel"))
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(button.rect.left_top() - egui::vec2(0.0, 4.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(RichText::new("ANALOG CHARACTER").size(10.0).color(theme::TEXT_DIM));
                ui.horizontal(|ui| {
                    for m in [CharacterMode::Off, CharacterMode::Tube, CharacterMode::Diode, CharacterMode::Bright] {
                        let name = CharacterMode::variants()[m.to_index()];
                        if toggle_button(ui, mode == m, name, theme::ACCENT).clicked() {
                            set_param(setter, &params.character, m);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    caption(ui, "Drive");
                    param_slider(ui, setter, &params.drive, 150.0, theme::ACCENT);
                });
                ui.horizontal(|ui| {
                    caption(ui, "Routing");
                    let r = params.routing.value();
                    if toggle_button(ui, r == Routing::Pre, "Pre", theme::ACTIVE)
                        .on_hover_text("Saturate before compression")
                        .clicked()
                    {
                        set_param(setter, &params.routing, Routing::Pre);
                    }
                    if toggle_button(ui, r == Routing::Post, "Post", theme::ACTIVE)
                        .on_hover_text("Saturate after compression (saturates remaining transients)")
                        .clicked()
                    {
                        set_param(setter, &params.routing, Routing::Post);
                    }
                });
            });
        });
    st.overlays.push(area.response.rect);
}

pub fn show(ui: &mut Ui, setter: &ParamSetter, params: &TaperParams, shared: &Shared, st: &mut UiState) {
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;

        // Style and character
        ui.vertical(|ui| {
            caption(ui, "STYLE");
            style_menu(ui, setter, params);
            ui.add_space(6.0);
            character_panel(ui, setter, params, st);
        });
        ui.separator();

        // Dynamics: threshold and ratio, knee and range
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        param_toggle(ui, setter, &params.auto_threshold, "AUTO", theme::ACCENT)
                            .on_hover_text("Level-independent threshold");
                        param_toggle(ui, setter, &params.audition_trigger, "Listen", theme::WARN)
                            .on_hover_text("Audition triggering: hear what is being compressed");
                    });
                    let det = shared.detector_db.load(Ordering::Relaxed);
                    let meter = ((det + 60.0) / 60.0).clamp(0.0, 1.0);
                    ui.add(
                        Knob::new(&params.threshold, setter, "THRESHOLD")
                            .meter((det > -100.0).then_some(meter))
                            .reverse_linked([&params.drive])
                            .diameter(58.0),
                    )
                    .on_hover_text("Alt+drag trades threshold for character drive");
                });
                ui.add(Knob::new(&params.ratio, setter, "RATIO").diameter(58.0));
            });
            ui.horizontal(|ui| {
                caption(ui, "Knee");
                param_slider(ui, setter, &params.knee, 70.0, theme::ACCENT);
                caption(ui, "Range");
                param_slider(ui, setter, &params.range, 70.0, theme::ACCENT);
            });
        });
        ui.separator();

        // Time
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.add(Knob::new(&params.attack, setter, "ATTACK").diameter(52.0));
                ui.vertical(|ui| {
                    param_toggle(ui, setter, &params.auto_release, "AUTO", theme::ACCENT)
                        .on_hover_text("Auto release: release adapts to the amount of gain reduction");
                    ui.add(Knob::new(&params.release, setter, "RELEASE").diameter(52.0));
                });
            });
            ui.horizontal(|ui| {
                caption(ui, "Lookahead");
                let enabled = params.max_lookahead.value().ms() > 0.0;
                ui.add_enabled_ui(enabled, |ui| {
                    param_slider(ui, setter, &params.lookahead, 70.0, theme::ACTIVE)
                        .on_disabled_hover_text("Set Maximum Lookahead in the bottom bar to enable");
                });
                caption(ui, "Hold");
                param_slider(ui, setter, &params.hold, 70.0, theme::ACTIVE);
            });
        });
        ui.separator();

        // Wet and dry
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let auto = params.auto_gain.value();
                    let label = if auto {
                        format!("AUTO {:+.1}", shared.auto_gain_db.load(Ordering::Relaxed))
                    } else {
                        "AUTO".to_string()
                    };
                    if toggle_button(ui, auto, &label, theme::ACCENT)
                        .on_hover_text("Automatic make-up gain (an estimate from the settings)")
                        .clicked()
                    {
                        set_param(setter, &params.auto_gain, !auto);
                    }
                    ui.add(
                        Knob::new(&params.wet_gain, setter, "WET GAIN")
                            .bipolar()
                            .pan_ring(&params.wet_pan)
                            .reverse_linked([&params.dry_gain])
                            .diameter(56.0),
                    )
                    .on_hover_text("Ring: mid/side balance. Alt+drag trades wet for dry.");
                });
                ui.add(Knob::new(&params.dry_gain, setter, "DRY GAIN").diameter(48.0))
                    .on_hover_text("Parallel compression: mix in the uncompressed signal");
            });
        });
    });
}
