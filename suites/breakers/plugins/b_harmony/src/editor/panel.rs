//! The harmony panel: the selected harmony's controls (or the Notes panel's, with ADSR 1).

use super::graph::{delete, VOICE_COLORS, NOTE_COLOR};
use super::modslots::{clear_all, mod_knob};
use super::{knob, stepper, AMBER, DIM, INK};
use crate::params::{BHarmonyParams, Dest, FilterType, VoiceParams};
use breakers_kit::{LampButton, Panel};
use egui::{pos2, vec2, Align2, Color32, Rect, Ui};
use nice_plug::prelude::*;

fn reset_notes(setter: &ParamSetter, v: &VoiceParams) {
    let defaults = VoiceParams::default();
    macro_rules! reset {
        ($($f:ident),*) => {$(
            setter.begin_set_parameter(&v.$f);
            setter.set_parameter_normalized(&v.$f, defaults.$f.default_normalized_value());
            setter.end_set_parameter(&v.$f);
        )*};
    }
    reset!(on, solo, pitch, fine, correct, formant, delay, delay_sync, delay_note, feedback, filter, cutoff, pan, level);
    clear_all(setter, v);
}

/// Draws the panel for harmony `selected` (None = Notes). Returns true when the harmony was
/// deleted.
pub fn show(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BHarmonyParams, selected: Option<usize>, area: Rect, live: &[f32; 7]) -> bool {
    let painter = ui.painter_at(panel.rect);
    let (v, title, color) = match selected {
        Some(i) => (&p.voices[i], format!("HARMONY {}", i + 1), VOICE_COLORS[i]),
        None => (&p.notes, "NOTES".to_owned(), NOTE_COLOR),
    };
    let x0 = area.min.x;
    let y0 = area.min.y;
    let r = panel.rect(x0, y0, area.width(), area.height());
    painter.rect_filled(r, (8.0 * panel.scale) as u8, Color32::from_rgb(40, 36, 54));

    // Header: on, title, solo, delete/reset
    LampButton::new(&v.on, setter).lamp(Color32::from_rgb(120, 230, 200)).text("ON").round().show(ui, panel.rect(x0 + 10.0, y0 + 10.0, 30.0, 22.0));
    painter.rect_filled(panel.rect(x0 + 48.0, y0 + 10.0, 120.0, 22.0), (11.0 * panel.scale) as u8, color);
    panel.text(&painter, x0 + 108.0, y0 + 21.0, Align2::CENTER_CENTER, &title, panel.font(10.0), Color32::from_gray(20));
    LampButton::new(&v.solo, setter).lamp(Color32::from_rgb(250, 210, 80)).text("S").round().show(ui, panel.rect(x0 + 176.0, y0 + 10.0, 24.0, 22.0));
    let x_rect = panel.rect(x0 + 208.0, y0 + 10.0, 24.0, 22.0);
    let x_resp = ui.allocate_rect(x_rect, egui::Sense::click()).on_hover_text(if selected.is_some() { "Delete this harmony" } else { "Reset the Notes panel" });
    painter.rect_filled(x_rect, (4.0 * panel.scale) as u8, Color32::from_gray(if x_resp.hovered() { 80 } else { 56 }));
    painter.text(x_rect.center(), Align2::CENTER_CENTER, "X", panel.font(10.0), INK);
    let mut deleted = false;
    if x_resp.clicked() {
        match selected {
            Some(i) => {
                delete(setter, p, i);
                deleted = true;
            }
            None => reset_notes(setter, v),
        }
    }

    // Pitch, correction, flatten
    LampButton::new(&v.correct, setter).lamp(AMBER).text("KEY").show(ui, panel.rect(x0 + 12.0, y0 + 46.0, 44.0, 20.0)).on_hover_text("Correct this harmony to the key and scale (after pitch and modulation)");
    mod_knob(ui, panel, &painter, setter, v, Dest::Pitch, &v.pitch, (x0 + 120.0, y0 + 74.0), 56.0, "PITCH", &["-24", "+24"], live[0]);
    if selected.is_some() {
        LampButton::new(&v.flatten, setter).lamp(AMBER).text("FLATTEN").show(ui, panel.rect(x0 + 176.0, y0 + 46.0, 60.0, 20.0)).on_hover_text("Play a fixed note instead of an interval");
        stepper(ui, panel, setter, &v.flat_note, Rect::from_min_size(pos2(x0 + 176.0, y0 + 72.0), vec2(60.0, 22.0)), &crate::music::note_name(v.flat_note.value()));
    }
    knob(ui, panel, &painter, setter, &v.fine, (x0 + 48.0, y0 + 162.0), 40.0, "FINE", &[]);
    mod_knob(ui, panel, &painter, setter, v, Dest::Formant, &v.formant, (x0 + 130.0, y0 + 160.0), 46.0, "FORMANT", &[], live[1]);

    // Delay, feedback, filter
    let row = y0 + 248.0;
    if v.delay_sync.value() {
        stepper(ui, panel, setter, &v.delay_note, Rect::from_min_size(pos2(x0 + 14.0, row - 10.0), vec2(72.0, 20.0)), &v.delay_note.to_string());
        panel.label(&painter, x0 + 50.0, row + 22.0, "DELAY", 8.0, INK);
    } else {
        mod_knob(ui, panel, &painter, setter, v, Dest::Delay, &v.delay, (x0 + 50.0, row), 38.0, "DELAY", &[], live[2]);
    }
    LampButton::new(&v.delay_sync, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(x0 + 6.0, row - 40.0, 34.0, 14.0)).on_hover_text("Delay in note values");
    mod_knob(ui, panel, &painter, setter, v, Dest::Feedback, &v.feedback, (x0 + 125.0, row), 38.0, "FEEDBACK", &[], live[3]);
    mod_knob(ui, panel, &painter, setter, v, Dest::Cutoff, &v.cutoff, (x0 + 200.0, row), 38.0, "FILTER", &[], live[4]);
    let ftext = match v.filter.value() {
        FilterType::LowPass => "LPF",
        FilterType::HighPass => "HPF",
        FilterType::BandPass => "BPF",
    };
    LampButton::new(&v.filter, setter).lamp(Color32::from_rgb(120, 200, 230)).text(ftext).show(ui, panel.rect(x0 + 206.0, row - 40.0, 36.0, 14.0)).on_hover_text("Filter type: click to cycle");

    // Pan and level
    let row = y0 + 340.0;
    mod_knob(ui, panel, &painter, setter, v, Dest::Pan, &v.pan, (x0 + 70.0, row), 50.0, "PAN", &["L", "R"], live[5]);
    mod_knob(ui, panel, &painter, setter, v, Dest::Level, &v.level, (x0 + 170.0, row), 50.0, "LEVEL", &[], live[6]);
    if selected.is_none() {
        panel.text(&painter, x0 + 125.0, row + 54.0, Align2::CENTER_CENTER, "LEVEL FOLLOWS ADSR 1 (A1)", panel.font(7.0), DIM);
    }
    deleted
}