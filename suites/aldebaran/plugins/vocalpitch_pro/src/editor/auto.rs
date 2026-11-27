//! Auto mode: Retune Speed, Expression, Natural Vibrato and Humanize around the pitch display,
//! the Advanced panel (created vibrato; scale controls and MIDI functions) and the keyboard.
//! With the Harmony Player on, the correction controls move to a column on the left.

use super::{note_label, Ctx};
use crate::params::{KbEditParam, ScaleParam, VibShapeParam, FIRST_NOTE, KEYS};
use aldebaran_dsp::notes::{NoteState, Override};
use aldebaran_kit::draw::{arc, knob, panel, param_pill, pill};
use aldebaran_kit::theme::{self, mix, with_alpha};
use aldebaran_kit::widgets::set;
use egui::{pos2, vec2, Align2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;
use std::f32::consts::PI;
use std::sync::atomic::Ordering;

#[derive(Default)]
pub struct AutoState {
    pub advanced: bool,
    pub scale_tab: bool,
    /// The display is frozen (Hold): what it shows.
    held: Option<(f32, f32, f32)>,
    cents: f32,
    /// A key pressed with Latch off: the note and its edit before the press.
    pressed: Option<(i32, i32)>,
}

pub fn show(ui: &mut Ui, c: &mut Ctx, st: &mut AutoState) {
    let p = c.params;
    let harmony = p.harmony.value() && p.scale.value().harmony_ok();
    if harmony {
        super::harmony::show(ui, c);
        let cv = c.cv;
        panel(ui, &cv, Rect::from_min_size(pos2(8.0, 128.0), vec2(292.0, 564.0)));
        display(ui, c, st, 154.0, 262.0, 92.0);
        correction_knobs(ui, c, &[(80.0, 470.0, 30.0), (220.0, 470.0, 30.0), (80.0, 590.0, 30.0), (220.0, 590.0, 30.0)]);
    } else {
        let cv = c.cv;
        panel(ui, &cv, Rect::from_min_size(pos2(8.0, 128.0), vec2(1184.0, 564.0)));
        if st.advanced {
            display(ui, c, st, 600.0, 276.0, 112.0);
            correction_knobs(ui, c, &[(150.0, 262.0, 52.0), (338.0, 284.0, 36.0), (862.0, 284.0, 36.0), (1050.0, 262.0, 52.0)]);
            advanced(ui, c, st);
        } else {
            display(ui, c, st, 600.0, 396.0, 156.0);
            correction_knobs(ui, c, &[(150.0, 380.0, 72.0), (338.0, 420.0, 44.0), (862.0, 420.0, 44.0), (1050.0, 380.0, 72.0)]);
        }
        let label = if st.advanced { "Basic" } else { "Advanced" };
        let y = if st.advanced { 422.0 } else { 650.0 };
        let r = pill(ui, &cv, 540.0, y, 120.0, 24.0, st.advanced, label, theme::ACCENT, true);
        if r.clicked() {
            st.advanced = !st.advanced;
        }
        c.hint(&r, "Advanced: created vibrato, the scale controls and MIDI functions. Hidden settings keep working.");
    }
    keyboard(ui, c, st);
}

/// Retune Speed, Expression, Natural Vibrato, Humanize at the given (x, y, radius).
fn correction_knobs(ui: &mut Ui, c: &mut Ctx, at: &[(f32, f32, f32); 4]) {
    let cv = c.cv;
    let p = c.params;
    let modern = c.modern();
    let r = knob(ui, &cv, at[0].0, at[0].1, at[0].2, &p.retune, c.setter, "Retune Speed", theme::ACCENT, false, true);
    c.hint(&r, "Retune Speed: how fast the voice is pulled onto the note. 0 is instant (the hard-tuned effect); 10 to 50 ms sounds natural.");
    let r = knob(ui, &cv, at[1].0, at[1].1, at[1].2, &p.expression, c.setter, "Expression", theme::GOLD, false, modern);
    c.hint(&r, "Expression: correction applies only as the voice approaches the note. Higher lets more expressive movement through. Modern only.");
    let r = knob(ui, &cv, at[2].0, at[2].1, at[2].2, &p.natural_vibrato, c.setter, "Natural Vibrato", theme::GOLD, true, true);
    c.hint(&r, "Natural Vibrato: less (left) or more (right) of the vibrato already in the voice.");
    let r = knob(ui, &cv, at[3].0, at[3].1, at[3].2, &p.humanize, c.setter, "Humanize", theme::ACCENT, false, true);
    c.hint(&r, "Humanize: a slower Retune Speed on the sustained part of long notes, so short notes snap in tune and long ones stay natural.");
}

/// The note coming out, ringed by the pitch change meter (orange left: a sharp note lowered;
/// blue right: a flat note raised), with Hold underneath.
fn display(ui: &mut Ui, c: &mut Ctx, st: &mut AutoState, x: f32, y: f32, r: f32) {
    let cv = c.cv;
    let s = c.shared;
    let ro = Ordering::Relaxed;
    let live = (s.detected.load(ro), s.output.load(ro), s.change_cents.load(ro));
    let (detected, output, change) = st.held.unwrap_or(live);
    let _ = detected;
    let painter = ui.painter();
    let center = cv.p(x, y);
    let rad = cv.len(r);
    painter.circle_filled(center, rad, theme::DISPLAY_BG);
    painter.circle_stroke(center, rad, Stroke::new(1.0, theme::GRID_STRONG));
    // The meter: -100..+100 cents around the top
    let span = PI * 0.75;
    let top = -PI / 2.0;
    painter.add(Shape::line(arc(center, rad * 0.86, top - span, top + span), Stroke::new(cv.len(8.0), theme::PANEL_LO)));
    let want = if output.is_finite() { change.clamp(-100.0, 100.0) } else { 0.0 };
    if st.held.is_none() {
        st.cents += (want - st.cents) * (1.0 - (-c.dt / 0.03).exp());
    }
    let a = top + span * st.cents / 100.0;
    let col = if st.cents < 0.0 { theme::ACCENT } else { theme::INPUT };
    if st.cents.abs() > 0.5 {
        painter.add(Shape::line(arc(center, rad * 0.86, top, a), Stroke::new(cv.len(8.0), col)));
    }
    for k in -4..=4 {
        let ang = top + span * k as f32 / 4.0;
        let (r0, r1) = (rad * 0.76, rad * if k % 2 == 0 { 0.72 } else { 0.74 });
        painter.line_segment([center + egui::Vec2::angled(ang) * r0, center + egui::Vec2::angled(ang) * r1], Stroke::new(1.0, theme::TEXT_FAINT));
        if k % 2 == 0 {
            let label = if k == 0 { "0".to_owned() } else { format!("{:+}", k * 25) };
            painter.text(center + egui::Vec2::angled(ang) * rad * 0.62, Align2::CENTER_CENTER, label, cv.font(9.0 * r / 156.0 + 3.0), theme::TEXT_FAINT);
        }
    }
    // The note
    if output.is_finite() {
        let n = output.round() as i32;
        let (name, oct) = note_label(n, c.flats());
        painter.text(center + vec2(0.0, -rad * 0.02), Align2::CENTER_CENTER, name, cv.font(r * 0.5), theme::TEXT);
        painter.text(center + vec2(rad * 0.3, rad * 0.16), Align2::LEFT_CENTER, oct.to_string(), cv.font(r * 0.12 + 4.0), theme::TEXT_DIM);
    } else {
        painter.text(center, Align2::CENTER_CENTER, "–", cv.font(r * 0.3), theme::TEXT_FAINT);
    }
    // Hold
    let hr = Rect::from_center_size(center + vec2(0.0, rad * 0.62), vec2(cv.len(54.0), cv.len(20.0)));
    let resp = ui.interact(hr, ui.scope_id().with("hold"), Sense::click_and_drag());
    if resp.is_pointer_button_down_on() {
        st.held.get_or_insert(live);
    } else {
        st.held = None;
    }
    let painter = ui.painter();
    painter.rect_filled(hr, hr.height() / 2.0, if st.held.is_some() { with_alpha(theme::INPUT, 0.3) } else { theme::PANEL_LO });
    painter.text(hr.center(), Align2::CENTER_CENTER, "Hold", cv.font(10.0), if st.held.is_some() { theme::INPUT } else { theme::TEXT_DIM });
    c.hint(&resp, "Hold: press and hold to freeze the display and the detected note on the keyboard.");
}

fn advanced(ui: &mut Ui, c: &mut Ctx, st: &mut AutoState) {
    let cv = c.cv;
    let p = c.params;
    let painter = ui.painter();
    let area = cv.r(16.0, 454.0, 1168.0, 230.0);
    painter.rect_filled(area, cv.len(8.0), theme::PANEL_LO);
    for (i, text) in ["Vibrato", "Scale"].into_iter().enumerate() {
        let on = st.scale_tab == (i == 1);
        let r = pill(ui, &cv, 28.0 + i as f32 * 92.0, 462.0, 86.0, 22.0, on, text, theme::GOLD, true);
        if r.clicked() {
            st.scale_tab = i == 1;
        }
    }
    if !st.scale_tab {
        // Created vibrato
        ui.painter().text(cv.p(30.0, 506.0), Align2::LEFT_CENTER, "Shape", cv.font(10.5), theme::TEXT_DIM);
        for (i, s) in [VibShapeParam::Off, VibShapeParam::Sine, VibShapeParam::Sawtooth, VibShapeParam::Square].into_iter().enumerate() {
            let on = p.vib_shape.value() == s;
            let r = pill(ui, &cv, 30.0 + (i % 2) as f32 * 86.0, 520.0 + (i / 2) as f32 * 30.0, 80.0, 24.0, on, VibShapeParam::variants()[i], theme::GOLD, true);
            if r.clicked() && !on {
                set(c.setter, &p.vib_shape, s);
            }
            c.hint(&r, "Shape of the created vibrato: Sine is the most natural; Sawtooth rises and drops; Square jumps between top and bottom.");
        }
        let on = p.vib_shape.value() != VibShapeParam::Off;
        let knobs: [(&FloatParam, &str, &'static str); 7] = [
            (&p.vib_rate, "Rate", "Rate: the speed of the vibrato."),
            (&p.vib_delay, "Delay", "Delay: time from the start of a note to the start of the vibrato."),
            (&p.vib_onset, "Onset Rate", "Onset Rate: time from the vibrato's start to its full depth."),
            (&p.vib_variation, "Variation", "Variation: random changes of rate and depth from note to note."),
            (&p.vib_pitch, "Pitch Amount", "Pitch Amount: the width of the vibrato, in cents."),
            (&p.vib_amp, "Amplitude", "Amplitude Amount: how much the loudness moves (keep it well below the pitch movement for realism)."),
            (&p.vib_formant, "Formant", "Formant Amount: how much the formants move with the vibrato."),
        ];
        for (k, (param, label, help)) in knobs.into_iter().enumerate() {
            let r = knob(ui, &cv, 300.0 + k as f32 * 122.0, 580.0, 30.0, param, c.setter, label, theme::GOLD, false, on);
            c.hint(&r, help);
        }
        return;
    }

    // Scale controls: each degree of the scale with Bypass and Remove
    let scale = p.scale.value();
    let steps = scale.scale().steps();
    let key = p.key.value().to_index() as i32;
    let flats = c.flats();
    let x0 = 290.0;
    let col_w = (680.0 / steps.len() as f32).clamp(46.0, 62.0);
    ui.painter().text(cv.p(x0 - 14.0, 520.0), Align2::RIGHT_CENTER, "Cents", cv.font(10.0), theme::TEXT_FAINT);
    ui.painter().text(cv.p(x0 - 14.0, 552.0), Align2::RIGHT_CENTER, "Bypass", cv.font(10.0), theme::TEXT_FAINT);
    ui.painter().text(cv.p(x0 - 14.0, 584.0), Align2::RIGHT_CENTER, "Remove", cv.font(10.0), theme::TEXT_FAINT);
    for (k, &step) in steps.iter().enumerate() {
        let x = x0 + k as f32 * col_w;
        let (name, _) = note_label(key + step as i32, flats);
        let param = p.degree_param(step as usize);
        let state = param.value();
        ui.painter().text(cv.p(x + col_w / 2.0 - 3.0, 494.0), Align2::CENTER_CENTER, name, cv.font(12.0), if state == 2 { theme::TEXT_FAINT } else { theme::TEXT });
        ui.painter().text(cv.p(x + col_w / 2.0 - 3.0, 520.0), Align2::CENTER_CENTER, format!("{}", step as u32 * 100), cv.mono(10.0), theme::TEXT_DIM);
        let r = pill(ui, &cv, x, 541.0, col_w - 6.0, 22.0, state == 1, "", theme::ACCENT, true);
        if r.clicked() {
            set(c.setter, param, if state == 1 { 0 } else { 1 });
        }
        c.hint(&r, "Bypass this note in every octave: a voice nearest to it is left uncorrected.");
        let r = pill(ui, &cv, x, 573.0, col_w - 6.0, 22.0, state == 2, "", theme::TEXT_DIM, true);
        if r.clicked() {
            set(c.setter, param, if state == 2 { 0 } else { 2 });
        }
        c.hint(&r, "Remove this note in every octave: a voice near it goes to the next closest scale note.");
    }
    // Scale buttons
    let chromatic = scale == ScaleParam::Chromatic;
    let buttons: [(&str, bool); 5] = [("Set Major", chromatic), ("Set Minor", chromatic), ("Set All", true), ("Bypass All", true), ("Remove All", true)];
    for (i, (text, enabled)) in buttons.into_iter().enumerate() {
        let r = pill(ui, &cv, 30.0 + (i % 2) as f32 * 82.0, 496.0 + (i / 2) as f32 * 30.0, 78.0, 24.0, false, text, theme::ACCENT, enabled);
        if r.clicked() {
            for d in 0..12usize {
                let param = p.degree_param(d);
                let v = match i {
                    0 => if [0, 2, 4, 5, 7, 9, 11].contains(&d) { 0 } else { 2 },
                    1 => if [0, 2, 3, 5, 7, 8, 10].contains(&d) { 0 } else { 2 },
                    2 => 0,
                    3 => 1,
                    _ => 2,
                };
                if param.value() != v {
                    set(c.setter, param, v);
                }
            }
            if i == 2 {
                super::reset_keys(c.setter, p);
            }
        }
        c.hint(&r, "Set Major/Minor build a major or natural minor scale from Chromatic; Set All turns every note on; Bypass All and Remove All change every note of the scale.");
    }
    let r = param_pill(ui, &cv, 30.0, 628.0, 160.0, 24.0, c.setter, &p.ignore_vibrato, "Ignore Vibrato", theme::GOLD, true);
    c.hint(&r, "Ignore Vibrato: for vibrato so wide it nears the next note. The note is chosen from the vibrato's center, so it doesn't flip between two notes.");
    // MIDI functions
    ui.painter().text(cv.p(1000.0, 494.0), Align2::LEFT_CENTER, "MIDI", cv.font(11.0), theme::TEXT_DIM);
    let r = param_pill(ui, &cv, 1000.0, 510.0, 168.0, 24.0, c.setter, &p.midi_notes, "To Notes", theme::INPUT, true);
    c.hint(&r, "MIDI To Notes: the voice is tuned to the MIDI notes being held. With none held, it passes untuned.");
    let r = param_pill(ui, &cv, 1000.0, 542.0, 168.0, 24.0, c.setter, &p.midi_learn, "Learn Scale", theme::INPUT, true);
    c.hint(&r, "MIDI Learn Scale: clears the scale, then each MIDI note played is added to it. Turn it off to return to the Key and Scale.");
    let r = param_pill(ui, &cv, 1000.0, 574.0, 168.0, 24.0, c.setter, &p.midi_octaves, "All Octaves", theme::INPUT, true);
    c.hint(&r, "All Octaves: incoming MIDI notes count in every octave.");
}

fn is_white(n: i32) -> bool {
    matches!(n.rem_euclid(12), 0 | 2 | 4 | 5 | 7 | 9 | 11)
}

/// The keyboard along the bottom: each note's state, the input type's range, the detected note.
fn keyboard(ui: &mut Ui, c: &mut Ctx, st: &mut AutoState) {
    let cv = c.cv;
    let p = c.params;
    panel(ui, &cv, Rect::from_min_size(pos2(8.0, 700.0), vec2(1184.0, 74.0)));
    // Edit mode and latch
    for (i, (m, text)) in [(KbEditParam::Remove, "Remove"), (KbEditParam::Bypass, "Bypass")].into_iter().enumerate() {
        let on = p.kb_edit.value() == m;
        let r = pill(ui, &cv, 18.0, 708.0 + i as f32 * 28.0, 74.0, 24.0, on, text, if i == 0 { theme::TEXT_DIM } else { theme::ACCENT }, true);
        if r.clicked() && !on {
            set(c.setter, &p.kb_edit, m);
        }
        c.hint(&r, "Keyboard Edit: whether a click on a key toggles it between On and Removed, or On and Bypassed. Ctrl+click resets every key.");
    }
    let r = param_pill(ui, &cv, 98.0, 722.0, 66.0, 24.0, c.setter, &p.kb_latch, "Latch", theme::GOLD, true);
    c.hint(&r, "Latch: a key stays changed until clicked again. Off, it only changes while held down (Shift held does the same).");

    let x0 = 172.0;
    let whites = (FIRST_NOTE..FIRST_NOTE + KEYS as i32).filter(|&n| is_white(n)).count() as f32;
    let ww = (1184.0 - x0 - 4.0) / whites;
    let white_index = |n: i32| (FIRST_NOTE..n).filter(|&m| is_white(m)).count() as f32;
    let key_rect = |n: i32| -> Rect {
        if is_white(n) {
            cv.r(x0 + white_index(n) * ww, 706.0, ww, 62.0)
        } else {
            let w = ww * 0.6;
            cv.r(x0 + white_index(n) * ww - w / 2.0, 706.0, w, 38.0)
        }
    };
    let held = [c.shared.held[0].load(Ordering::Relaxed), c.shared.held[1].load(Ordering::Relaxed)];
    let learned = p.learned.read().map(|l| *l).unwrap_or([0; 2]);
    let targets = crate::targets(p, &held, &learned);
    let detected = st.held.map_or(c.shared.detected.load(Ordering::Relaxed), |h| h.0);
    let sung = detected.is_finite().then(|| detected.round() as i32);
    let (lo_hz, hi_hz) = p.input_type.value().range().hz();
    let lo = aldebaran_dsp::notes::hz_to_midi(lo_hz, 440.0);
    let hi = aldebaran_dsp::notes::hz_to_midi(hi_hz, 440.0);
    let flats = c.flats();

    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut under = None;
    for white in [false, true] {
        for n in FIRST_NOTE..FIRST_NOTE + KEYS as i32 {
            if is_white(n) == white && under.is_none() && pointer.is_some_and(|pp| key_rect(n).contains(pp)) {
                under = Some(n);
            }
        }
    }
    let painter = ui.painter();
    for white in [true, false] {
        for n in FIRST_NOTE..FIRST_NOTE + KEYS as i32 {
            if is_white(n) != white {
                continue;
            }
            let r = key_rect(n).shrink2(vec2(cv.len(0.6), 0.0));
            let state = targets.states[n as usize];
            let fill = match (white, state) {
                (true, NoteState::Included) => theme::TEXT,
                (true, NoteState::Removed) => mix(theme::PANEL_HI, theme::TEXT_FAINT, 0.5),
                (true, NoteState::Bypassed) => mix(theme::TEXT, theme::ACCENT, 0.6),
                (false, NoteState::Included) => theme::BG,
                (false, NoteState::Removed) => mix(theme::PANEL_HI, theme::TEXT_FAINT, 0.25),
                (false, NoteState::Bypassed) => mix(theme::BG, theme::ACCENT, 0.75),
            };
            let fill = if sung == Some(n) { mix(fill, theme::INPUT, 0.75) } else { fill };
            painter.rect_filled(r, cv.len(3.0), fill);
            painter.rect_stroke(r, cv.len(3.0), Stroke::new(1.0, theme::BG), StrokeKind::Inside);
            // The input type's range
            if (n as f32) >= lo.floor() && (n as f32) <= hi.ceil() {
                painter.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), cv.len(3.0))), 0.0, theme::INPUT);
            }
            if white && (n.rem_euclid(12) == 0) {
                let (name, oct) = note_label(n, flats);
                painter.text(pos2(r.center().x, r.bottom() - cv.len(8.0)), Align2::CENTER_CENTER, format!("{name}{oct}"), cv.font(8.0), if state == NoteState::Removed { theme::TEXT_DIM } else { theme::BG });
            }
        }
    }
    // Clicks
    let area = cv.r(x0, 706.0, 1184.0 - x0, 62.0);
    let resp = ui.interact(area, ui.scope_id().with("kb"), Sense::click_and_drag());
    c.hint(&resp, "Click a key to remove or bypass it (by Keyboard Edit), in that octave only. Blue: the note being sung, and the input type's range along the top.");
    let mods = ui.input(|i| i.modifiers);
    let midi_mode = p.midi_notes.value() || p.midi_learn.value();
    if midi_mode {
        return;
    }
    let edit_state = if p.kb_edit.value() == KbEditParam::Remove { NoteState::Removed } else { NoteState::Bypassed };
    let latch = p.kb_latch.value() && !mods.shift;
    let set_key = |n: i32, state: NoteState| {
        let i = (n - FIRST_NOTE) as usize;
        let scale_state = aldebaran_dsp::notes::Targets::from_scale_edits(p.key.value().to_index() as u8, p.scale.value().scale(), |pc| p.degree(pc), |_| Override::Scale).states[n as usize];
        let ov = if state == scale_state {
            Override::Scale
        } else {
            match state {
                NoteState::Included => Override::Included,
                NoteState::Removed => Override::Removed,
                NoteState::Bypassed => Override::Bypassed,
            }
        };
        if p.notes[i].state.value() != ov.index() {
            set(c.setter, &p.notes[i].state, ov.index());
        }
    };
    if resp.drag_started() || resp.clicked() || (resp.is_pointer_button_down_on() && st.pressed.is_none() && !latch) {
        if let Some(n) = under {
            if mods.command {
                super::reset_keys(c.setter, p);
            } else if latch {
                if resp.clicked() {
                    let now = targets.states[n as usize];
                    set_key(n, if now == edit_state { NoteState::Included } else { edit_state });
                }
            } else if st.pressed.is_none() {
                st.pressed = Some((n, p.notes[(n - FIRST_NOTE) as usize].state.value()));
                set_key(n, edit_state);
            }
        }
    }
    // Clutch: the key returns when released
    if !resp.is_pointer_button_down_on() {
        if let Some((n, prev)) = st.pressed.take() {
            let param = &p.notes[(n - FIRST_NOTE) as usize].state;
            if param.value() != prev {
                set(c.setter, param, prev);
            }
        }
    }
}
