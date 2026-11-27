//! The main graph: harmonies as markers, pan across and level up and down; and the tabs.

use crate::music::note_name;
use crate::params::{BHarmonyParams, VoiceParams, LEVEL_OFF, VOICES};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

pub const VOICE_COLORS: [Color32; VOICES] = [
    Color32::from_rgb(255, 176, 92),
    Color32::from_rgb(250, 128, 114),
    Color32::from_rgb(240, 200, 90),
    Color32::from_rgb(200, 150, 255),
    Color32::from_rgb(140, 200, 120),
    Color32::from_rgb(255, 150, 200),
    Color32::from_rgb(130, 180, 255),
    Color32::from_rgb(220, 220, 150),
];
pub const NOTE_COLOR: Color32 = Color32::from_rgb(80, 210, 200);

/// A sounding note harmony: note, envelope level, modulated pan (-1..1) and level (dB).
#[derive(Debug, Clone, Copy)]
pub struct NoteMarker {
    pub note: i32,
    pub level: f32,
    pub pan: f32,
    pub level_db: f32,
}
const TOP_DB: f32 = 6.0;

/// The label of a fixed harmony: a note name when flattened, otherwise the interval.
pub fn voice_label(v: &VoiceParams) -> String {
    if v.flatten.value() {
        return note_name(v.flat_note.value());
    }
    let pitch = v.pitch.value() as f32 + v.fine.value() / 100.0;
    if pitch.abs() < 0.005 {
        "U".into()
    } else if v.fine.value().abs() < 0.5 {
        format!("{:+}", v.pitch.value())
    } else {
        format!("{pitch:+.2}")
    }
}

fn x_of(rect: Rect, pan: f32) -> f32 {
    rect.center().x + pan / 100.0 * (rect.width() * 0.5 - 24.0)
}

fn pan_of(rect: Rect, x: f32) -> f32 {
    ((x - rect.center().x) / (rect.width() * 0.5 - 24.0) * 100.0).clamp(-100.0, 100.0)
}

fn y_of(rect: Rect, db: f32) -> f32 {
    let t = ((TOP_DB - db.max(LEVEL_OFF)) / (TOP_DB - LEVEL_OFF)).clamp(0.0, 1.0);
    rect.top() + 24.0 + t.powf(0.6) * (rect.height() - 48.0)
}

fn db_of(rect: Rect, y: f32) -> f32 {
    let t = ((y - rect.top() - 24.0) / (rect.height() - 48.0)).clamp(0.0, 1.0);
    TOP_DB - t.powf(1.0 / 0.6) * (TOP_DB - LEVEL_OFF)
}

fn set<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

/// Makes harmony `i` exist at a position with default settings.
pub fn create(setter: &ParamSetter, p: &BHarmonyParams, i: usize, pan: f32, level: f32, flatten: bool) {
    let v = &p.voices[i];
    set(setter, &v.pitch, 0);
    set(setter, &v.fine, 0.0);
    set(setter, &v.flatten, flatten);
    set(setter, &v.flat_note, 60);
    set(setter, &v.on, true);
    set(setter, &v.solo, false);
    set(setter, &v.pan, pan);
    set(setter, &v.level, level);
    super::modslots::clear_all(setter, v);
    set(setter, &v.active, true);
}

pub fn delete(setter: &ParamSetter, p: &BHarmonyParams, i: usize) {
    set(setter, &p.voices[i].active, false);
    set(setter, &p.voices[i].solo, false);
}

/// The tabs above the graph. Returns a newly selected tab (None = Notes panel).
pub fn tabs(ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &BHarmonyParams, selected: Option<usize>) -> Option<Option<usize>> {
    let painter = ui.painter_at(rect);
    let mut result = None;
    let w = 64.0;
    let notes_rect = Rect::from_min_size(rect.min, vec2(w, rect.height()));
    let tab = |r: Rect, text: &str, color: Color32, sel: bool, filled: bool| {
        let fill = if filled { color.gamma_multiply(if sel { 1.0 } else { 0.55 }) } else { Color32::from_gray(44) };
        painter.rect_filled(r, CornerRadius::same(9), fill);
        if sel {
            painter.rect_stroke(r, CornerRadius::same(9), Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
        }
        painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.0), if filled { Color32::from_gray(20) } else { Color32::from_gray(120) });
    };
    tab(notes_rect, "NOTES", NOTE_COLOR, selected.is_none(), true);
    if ui.allocate_rect(notes_rect, Sense::click()).clicked() {
        result = Some(None);
    }
    for i in 0..VOICES {
        let r = Rect::from_min_size(pos2(rect.left() + (w + 6.0) * (i as f32 + 1.0), rect.top()), vec2(w, rect.height()));
        let v = &p.voices[i];
        let active = v.active.value();
        tab(r, &if active { voice_label(v) } else { String::new() }, VOICE_COLORS[i], selected == Some(i), active);
        if ui.allocate_rect(r, Sense::click()).clicked() {
            if !active {
                create(setter, p, i, 0.0, 0.0, false);
            }
            result = Some(Some(i));
        }
    }
    result
}

/// The graph itself. `note_voices` are the playing note harmonies; `live` the modulated controls
/// (normalized, NaN when not modulated) of harmonies 1-8 and Notes. Returns a newly selected
/// harmony.
pub fn show(ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &BHarmonyParams, selected: Option<usize>, note_voices: &[NoteMarker], live: &[[f32; 7]; VOICES + 1]) -> Option<Option<usize>> {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(20, 18, 30));
    // Grid: level lines and the pan arcs
    for db in [0.0f32, -6.0, -12.0, -24.0] {
        let y = y_of(rect, db);
        painter.line_segment([pos2(rect.left() + 30.0, y), pos2(rect.right() - 30.0, y)], Stroke::new(1.0, Color32::from_gray(40)));
        painter.text(pos2(rect.left() + 8.0, y), Align2::LEFT_CENTER, format!("{}", db as i32), FontId::proportional(9.0), Color32::from_gray(110));
    }
    painter.line_segment([pos2(rect.center().x, rect.top() + 12.0), pos2(rect.center().x, rect.bottom() - 12.0)], Stroke::new(1.0, Color32::from_rgb(110, 60, 80)));
    painter.text(pos2(rect.left() + 10.0, rect.bottom() - 12.0), Align2::LEFT_CENTER, "L", FontId::proportional(12.0), Color32::from_gray(110));
    painter.text(pos2(rect.right() - 10.0, rect.bottom() - 12.0), Align2::RIGHT_CENTER, "R", FontId::proportional(12.0), Color32::from_gray(110));

    let mut result = None;
    // Background: click to add (Ctrl+click for a flattened harmony)
    let bg = ui.allocate_rect(rect, Sense::click());
    if bg.clicked() {
        if let (Some(pos), Some(free)) = (bg.interact_pointer_pos(), (0..VOICES).find(|i| !p.voices[*i].active.value())) {
            let flatten = ui.input(|i| i.modifiers.command);
            create(setter, p, free, pan_of(rect, pos.x), db_of(rect, pos.y), flatten);
            result = Some(Some(free));
        }
    }

    // Note harmonies at their modulated pan and level (spread a little when they would overlap)
    let count = note_voices.len().max(1) as f32;
    let pan_modulated = live[VOICES][5].is_finite();
    for (k, m) in note_voices.iter().enumerate() {
        let (note, level) = (m.note, m.level);
        let nudge = if pan_modulated { 0.0 } else { (k as f32 - (count - 1.0) / 2.0) * 34.0 };
        let x = x_of(rect, m.pan * 100.0) + nudge;
        let db = m.level_db + 20.0 * level.max(1e-3).log10();
        let c = pos2(x, y_of(rect, db));
        painter.circle_filled(c, 17.0, NOTE_COLOR.gamma_multiply(0.85));
        painter.text(c, Align2::CENTER_CENTER, note_name(note), FontId::proportional(11.0), Color32::from_gray(15));
    }

    // Fixed harmonies
    for i in 0..VOICES {
        let v = &p.voices[i];
        if !v.active.value() {
            continue;
        }
        let c = pos2(x_of(rect, v.pan.value()), y_of(rect, v.level.value()));
        let r = Rect::from_center_size(c, vec2(38.0, 38.0));
        let id = ui.make_persistent_id(("harmony_marker", i));
        let resp = ui.interact(r, id, Sense::click_and_drag());
        if resp.drag_started() {
            setter.begin_set_parameter(&v.pan);
            setter.begin_set_parameter(&v.level);
            result = Some(Some(i));
        }
        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                setter.set_parameter(&v.pan, pan_of(rect, pos.x));
                setter.set_parameter(&v.level, db_of(rect, pos.y));
            }
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(&v.pan);
            setter.end_set_parameter(&v.level);
        }
        if resp.clicked() {
            result = Some(Some(i));
        }
        if resp.secondary_clicked() {
            delete(setter, p, i);
            result = Some(None);
        }
        if resp.hovered() {
            let scroll = ui.input(|inp| inp.smooth_scroll_delta);
            if scroll.y.abs() > 0.5 {
                if v.flatten.value() {
                    set(setter, &v.flat_note, (v.flat_note.value() + scroll.y.signum() as i32).clamp(36, 84));
                } else {
                    set(setter, &v.pitch, (v.pitch.value() + scroll.y.signum() as i32).clamp(-24, 24));
                }
            }
            if scroll.x.abs() > 0.5 {
                set(setter, &v.formant, (v.formant.value() + scroll.x.signum() * 0.5).clamp(-12.0, 12.0));
            }
        }
        // Double-click: type the pitch (or the note when flattened)
        let mut entry = ui.new_child(egui::UiBuilder::new().max_rect(r));
        if v.flatten.value() {
            craft_gui::knob::value_entry(&mut entry, &resp, &[&v.flat_note], setter);
        } else {
            craft_gui::knob::value_entry(&mut entry, &resp, &[&v.pitch], setter);
        }

        let color = if v.on.value() { VOICE_COLORS[i] } else { Color32::from_gray(90) };
        // Ghost marker: where modulation moves the harmony right now
        let (lp, ll) = (live[i][5], live[i][6]);
        if lp.is_finite() || ll.is_finite() {
            let pan = if lp.is_finite() { v.pan.preview_plain(lp) } else { v.pan.value() };
            let db = if ll.is_finite() { v.level.preview_plain(ll) } else { v.level.value() };
            let g = pos2(x_of(rect, pan), y_of(rect, db));
            painter.circle_filled(g, 16.0, color.gamma_multiply(0.3));
            painter.circle_stroke(g, 16.0, Stroke::new(1.0, color.gamma_multiply(0.6)));
        }
        let sel = selected == Some(i);
        painter.circle_filled(c + vec2(2.0, 3.0), 19.0, Color32::from_black_alpha(90));
        painter.circle_filled(c, 18.0, color);
        if sel {
            painter.circle_stroke(c, 21.0, Stroke::new(2.0, Color32::WHITE));
        }
        painter.text(c, Align2::CENTER_CENTER, voice_label(v), FontId::proportional(12.0), Color32::from_gray(15));
        if v.solo.value() {
            painter.text(c + vec2(15.0, -15.0), Align2::CENTER_CENTER, "S", FontId::proportional(9.0), Color32::WHITE);
        }
    }
    painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.5, Color32::from_black_alpha(160)), StrokeKind::Inside);
    result
}
