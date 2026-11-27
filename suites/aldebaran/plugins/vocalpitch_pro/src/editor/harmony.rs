//! The Harmony Player: the mixer row, four voice modules, Trigger All, and the envelope, EQ,
//! gate and width sections.

use super::Ctx;
use crate::params::{EqShapeParam, IntervalModeParam, PanModeParam, SlopeParam, HARMONY_VOICES};
use aldebaran_kit::draw::{knob, panel, param_pill, pill};
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::{drag_param, set};
use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

const VOICE_COLORS: [egui::Color32; 4] = [
    egui::Color32::from_rgb(0x6c, 0xb4, 0xf0),
    egui::Color32::from_rgb(0xf2, 0xc9, 0x6b),
    egui::Color32::from_rgb(0x9b, 0xd4, 0x8a),
    egui::Color32::from_rgb(0xd9, 0x8c, 0xe0),
];

/// A momentary-or-latching trigger: returns the new on state when it changes.
fn trigger(ui: &mut Ui, c: &Ctx, rect: Rect, id: &str, on: bool, latch: bool, color: egui::Color32) -> (egui::Response, Option<bool>) {
    let resp = ui.interact(rect, ui.scope_id().with(("trig", id)), Sense::click_and_drag());
    let mut change = None;
    if latch {
        if resp.clicked() {
            change = Some(!on);
        }
    } else {
        let down = resp.is_pointer_button_down_on();
        if down != on {
            change = Some(down);
        }
    }
    let painter = ui.painter();
    painter.rect_filled(rect, c.cv.len(6.0), if on { with_alpha(color, 0.55) } else if resp.hovered() { theme::PANEL_HI } else { theme::PANEL_LO });
    painter.rect_stroke(rect, c.cv.len(6.0), Stroke::new(1.0, if on { color } else { theme::GRID_STRONG }), egui::StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, if id == "all" { "Trigger All" } else { "Trigger" }, c.cv.font(12.0), if on { theme::BG } else { theme::TEXT_DIM });
    (resp, change)
}

pub fn show(ui: &mut Ui, c: &mut Ctx) {
    let cv = c.cv;
    let p = c.params;
    // Mixer row
    panel(ui, &cv, Rect::from_min_size(pos2(308.0, 128.0), vec2(564.0, 110.0)));
    let painter = ui.painter();
    painter.text(cv.p(322.0, 144.0), Align2::LEFT_CENTER, "Harmony Player", cv.font(13.0), theme::TEXT);
    painter.text(cv.p(322.0, 168.0), Align2::LEFT_CENTER, "Input", cv.font(10.0), theme::TEXT_DIM);
    let r = param_pill(ui, &cv, 322.0, 180.0, 56.0, 22.0, c.setter, &p.hp_mute_input, "Mute", theme::WARN, true);
    c.hint(&r, "Mute Input: hear only the harmonies.");
    let r = param_pill(ui, &cv, 322.0, 206.0, 56.0, 22.0, c.setter, &p.hp_solo_input, "Solo", theme::GOLD, true);
    c.hint(&r, "Solo Input: hear the tuned voice and any soloed harmonies only.");
    for (i, (m, text)) in [(IntervalModeParam::Scale, "Scale"), (IntervalModeParam::Fixed, "Fixed")].into_iter().enumerate() {
        let on = p.hp_interval_mode.value() == m;
        let r = pill(ui, &cv, 392.0, 156.0 + i as f32 * 26.0, 64.0, 22.0, on, text, theme::INPUT, true);
        if r.clicked() && !on {
            set(c.setter, &p.hp_interval_mode, m);
        }
        c.hint(&r, "Harmony Interval: Scale intervals stay in the key and scale; Fixed intervals are semitones, in key or not.");
    }
    let stereo = c.shared.stereo_out.load(Ordering::Relaxed);
    for (i, (m, text)) in [(PanModeParam::Pan, "L / R"), (PanModeParam::Width, "Width")].into_iter().enumerate() {
        let on = p.hp_pan_mode.value() == m;
        let r = pill(ui, &cv, 462.0, 156.0 + i as f32 * 26.0, 64.0, 22.0, on, text, theme::INPUT, stereo);
        if r.clicked() && !on {
            set(c.setter, &p.hp_pan_mode, m);
        }
        c.hint(&r, "Pan: place each harmony left or right (L / R), or spread each one wide (Width). Stereo tracks only.");
    }
    for (k, (param, label, help)) in [
        (&p.hp_naturalize, "Naturalize", "Naturalize: how much of the singer's vibrato and pitch movement the harmonies keep."),
        (&p.hp_transition, "Transition", "Transition Time: how long harmonies take to move to the next note in legato phrases."),
        (&p.hp_pitch_var, "Pitch Var", "Pitch Variation: the largest random detune of each harmony (different for each voice)."),
        (&p.hp_timing_var, "Timing Var", "Timing Variation: the largest random delay of each harmony (different for each voice)."),
    ]
    .into_iter()
    .enumerate()
    {
        let r = knob(ui, &cv, 580.0 + k as f32 * 74.0, 194.0, 20.0, param, c.setter, label, theme::INPUT, false, true);
        c.hint(&r, help);
    }

    // Voice modules
    let scale_mode = p.hp_interval_mode.value() == IntervalModeParam::Scale;
    let pan_mode = p.hp_pan_mode.value() == PanModeParam::Pan;
    for v in 0..HARMONY_VOICES {
        let vp = &p.voices[v];
        let (x, y) = (308.0 + (v % 2) as f32 * 286.0, 246.0 + (v / 2) as f32 * 200.0);
        let color = VOICE_COLORS[v];
        panel(ui, &cv, Rect::from_min_size(pos2(x, y), vec2(278.0, 192.0)));
        ui.painter().text(cv.p(x + 14.0, y + 16.0), Align2::LEFT_CENTER, format!("Voice {}", v + 1), cv.font(12.0), color);
        let r = param_pill(ui, &cv, x + 82.0, y + 6.0, 50.0, 20.0, c.setter, &vp.solo, "Solo", theme::GOLD, true);
        c.hint(&r, "Solo this harmony (more than one can be soloed).");
        let r = param_pill(ui, &cv, x + 138.0, y + 6.0, 54.0, 20.0, c.setter, &vp.latch, "Latch", theme::GOLD, true);
        c.hint(&r, "Trigger Latch: the Trigger turns the voice on and off. Off, the voice sounds only while Trigger is held (with the Envelope).");
        // Interval box: drag or wheel, double-click to type
        let ir = cv.r(x + 198.0, y + 4.0, 68.0, 24.0);
        let resp = ui.interact(ir, ui.scope_id().with(("interval", v)), Sense::click_and_drag());
        drag_param(ui, &resp, c.setter, &vp.interval, cv.len(160.0), false);
        let iv = if scale_mode { vp.interval.value().clamp(-7, 7) } else { vp.interval.value() };
        let text = if scale_mode { interval_name(iv) } else { format!("{iv:+} st") };
        let painter = ui.painter();
        painter.rect_filled(ir, cv.len(4.0), if resp.hovered() || resp.dragged() { theme::PANEL_HI } else { theme::DISPLAY_BG });
        painter.text(ir.center(), Align2::CENTER_CENTER, text, cv.font(11.0), color);
        c.hint(&resp, "Interval: steps of the scale (Scale mode, up to ±7) or semitones (Fixed mode, up to ±12). Drag or double-click to type.");
        let r = knob(ui, &cv, x + 44.0, y + 82.0, 20.0, &vp.formant, c.setter, "Formant", color, true, true);
        c.hint(&r, "Formant: below 100 deeper, above 100 higher (not the pitch). Small moves make a harmony sound more natural.");
        let r = if pan_mode {
            knob(ui, &cv, x + 112.0, y + 82.0, 20.0, &vp.pan, c.setter, "Pan", color, true, stereo)
        } else {
            knob(ui, &cv, x + 112.0, y + 82.0, 20.0, &vp.width, c.setter, "Width", color, false, stereo)
        };
        c.hint(&r, "Pan or Width of this harmony, by the Pan setting.");
        let r = knob(ui, &cv, x + 180.0, y + 82.0, 20.0, &vp.level, c.setter, "Level", color, false, true);
        c.hint(&r, "Level of this harmony. The light turns red if it clips; click it to reset.");
        // Clip light
        let peak = c.shared.harmony_peak[v].load(Ordering::Relaxed);
        let lr = cv.r(x + 238.0, y + 72.0, 18.0, 18.0);
        let lresp = ui.interact(lr, ui.scope_id().with(("clip", v)), Sense::click());
        ui.painter().circle_filled(lr.center(), lr.width() / 2.0, if peak > 1.0 { theme::WARN } else if peak > 0.05 { with_alpha(theme::OK, 0.7) } else { theme::PANEL_LO });
        if lresp.clicked() || peak <= 1.0 {
            c.shared.harmony_peak[v].store(0.0, Ordering::Relaxed);
        }
        let (resp, change) = trigger(ui, c, cv.r(x + 14.0, y + 136.0, 250.0, 44.0), &format!("v{v}"), vp.trigger.value(), vp.latch.value(), color);
        if let Some(on) = change {
            set(c.setter, &vp.trigger, on);
        }
        c.hint(&resp, "Trigger: bring this harmony in and out.");
    }
    // Trigger All
    let all_on = p.voices.iter().all(|v| v.trigger.value());
    let (resp, change) = trigger(ui, c, cv.r(308.0, 650.0, 470.0, 40.0), "all", all_on, p.hp_all_latch.value(), theme::INPUT);
    if let Some(on) = change {
        for v in &p.voices {
            if v.trigger.value() != on {
                set(c.setter, &v.trigger, on);
            }
        }
    }
    c.hint(&resp, "Trigger All: every harmony on or off at once.");
    let r = param_pill(ui, &cv, 786.0, 658.0, 86.0, 24.0, c.setter, &p.hp_all_latch, "Latch", theme::GOLD, true);
    c.hint(&r, "Trigger All Latch: on, Trigger All toggles; off, the harmonies sound only while it's held.");

    // Envelope, EQ, gate, width
    panel(ui, &cv, Rect::from_min_size(pos2(880.0, 128.0), vec2(312.0, 564.0)));
    let painter = ui.painter();
    painter.text(cv.p(896.0, 146.0), Align2::LEFT_CENTER, "Envelope", cv.font(12.0), theme::TEXT);
    let r = param_pill(ui, &cv, 1110.0, 136.0, 66.0, 20.0, c.setter, &p.hp_env_on, "On", theme::INPUT, true);
    c.hint(&r, "Envelope: attack and release for harmonies triggered by hand (with their Latch off).");
    let env = p.hp_env_on.value();
    let r = knob(ui, &cv, 960.0, 200.0, 22.0, &p.hp_attack, c.setter, "Attack", theme::INPUT, false, env);
    c.hint(&r, "Attack: how long a triggered harmony takes to fade in.");
    let r = knob(ui, &cv, 1100.0, 200.0, 22.0, &p.hp_release, c.setter, "Release", theme::INPUT, false, env);
    c.hint(&r, "Release: how long it takes to fade out.");

    let painter = ui.painter();
    painter.hline(cv.p(896.0, 0.0).x..=cv.p(1176.0, 0.0).x, cv.p(0.0, 252.0).y, Stroke::new(1.0, theme::GRID_STRONG));
    painter.text(cv.p(896.0, 270.0), Align2::LEFT_CENTER, "Equalizer", cv.font(12.0), theme::TEXT);
    let r = param_pill(ui, &cv, 1110.0, 260.0, 66.0, 20.0, c.setter, &p.hp_eq_on, "On", theme::INPUT, true);
    c.hint(&r, "One EQ band on the harmony mix.");
    let eq = p.hp_eq_on.value();
    for (i, s) in [EqShapeParam::HighPass, EqShapeParam::Band, EqShapeParam::LowPass].into_iter().enumerate() {
        let on = p.hp_eq_shape.value() == s;
        let r = pill(ui, &cv, 896.0 + i as f32 * 94.0, 286.0, 88.0, 22.0, on, EqShapeParam::variants()[i], theme::INPUT, eq);
        if r.clicked() && !on {
            set(c.setter, &p.hp_eq_shape, s);
        }
        c.hint(&r, "High Pass clears boominess, Band finds and cuts (or lifts) a resonance, Low Pass tames brightness.");
    }
    let band = p.hp_eq_shape.value() == EqShapeParam::Band;
    let r = knob(ui, &cv, 940.0, 360.0, 22.0, &p.hp_eq_freq, c.setter, "Frequency", theme::INPUT, false, eq);
    c.hint(&r, "The filter's frequency.");
    if band {
        let r = knob(ui, &cv, 1036.0, 360.0, 22.0, &p.hp_eq_q, c.setter, "Q", theme::INPUT, false, eq);
        c.hint(&r, "Q: higher is narrower.");
        let r = knob(ui, &cv, 1130.0, 360.0, 22.0, &p.hp_eq_level, c.setter, "Level", theme::INPUT, true, eq);
        c.hint(&r, "Level: cut or boost of the band.");
    } else {
        for (i, s) in [SlopeParam::S6, SlopeParam::S12, SlopeParam::S18, SlopeParam::S24].into_iter().enumerate() {
            let on = p.hp_eq_slope.value() == s;
            let r = pill(ui, &cv, 996.0 + (i % 2) as f32 * 92.0, 334.0 + (i / 2) as f32 * 28.0, 86.0, 22.0, on, SlopeParam::variants()[i], theme::INPUT, eq);
            if r.clicked() && !on {
                set(c.setter, &p.hp_eq_slope, s);
            }
            c.hint(&r, "Slope: how steeply the filter cuts, per octave.");
        }
    }

    let painter = ui.painter();
    painter.hline(cv.p(896.0, 0.0).x..=cv.p(1176.0, 0.0).x, cv.p(0.0, 418.0).y, Stroke::new(1.0, theme::GRID_STRONG));
    painter.text(cv.p(896.0, 436.0), Align2::LEFT_CENTER, "Gate", cv.font(12.0), theme::TEXT);
    let r = param_pill(ui, &cv, 1110.0, 426.0, 66.0, 20.0, c.setter, &p.hp_gate_on, "On", theme::INPUT, true);
    c.hint(&r, "Gate: harmonies come in only while the side chain is above the threshold.");
    let gate = p.hp_gate_on.value();
    for (i, (ext, text)) in [(false, "Int"), (true, "Ext")].into_iter().enumerate() {
        let on = p.hp_gate_ext.value() == ext;
        let r = pill(ui, &cv, 896.0 + i as f32 * 70.0, 452.0, 64.0, 22.0, on, text, theme::INPUT, gate);
        if r.clicked() && !on {
            set(c.setter, &p.hp_gate_ext, ext);
        }
        c.hint(&r, "Int listens to the lead vocal; Ext to the side-chain input (another track routed to the plugin).");
    }
    let r = knob(ui, &cv, 1110.0, 492.0, 22.0, &p.hp_gate_threshold, c.setter, "Threshold", theme::INPUT, false, gate);
    c.hint(&r, "Gate Threshold: the level that opens the gate.");

    let painter = ui.painter();
    painter.hline(cv.p(896.0, 0.0).x..=cv.p(1176.0, 0.0).x, cv.p(0.0, 548.0).y, Stroke::new(1.0, theme::GRID_STRONG));
    let r = knob(ui, &cv, 1036.0, 616.0, 28.0, &p.hp_width, c.setter, "Width", theme::INPUT, false, stereo);
    c.hint(&r, "Width of the whole harmony mix: left is mono, the middle as placed, right wider.");
}

/// A scale interval's name (in degrees).
fn interval_name(steps: i32) -> String {
    const UP: [&str; 8] = ["Unison", "2nd", "3rd", "4th", "5th", "6th", "7th", "Octave"];
    let i = steps.unsigned_abs() as usize;
    let name = UP[i.min(7)];
    match steps.signum() {
        1 => format!("{name} up"),
        -1 => format!("{name} down"),
        _ => name.to_owned(),
    }
}
