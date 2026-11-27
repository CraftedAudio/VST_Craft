//! The bottom sections (transpose and formant; vibrato) and the expanded vibrato panel with the
//! vibrato generator.

use super::draw::{caption, icon, knob, panel, param_pill, pill, Glyph};
use super::{raise_flag, Ctx};
use crate::params::{ShapeParam, ThresholdParam};
use aldebaran_dsp::vibrato::{shape_value, Shape};
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::set;
use egui::{pos2, vec2, Align2, Pos2, Rect, Shape as EShape, Stroke, Ui};
use nice_plug::prelude::*;
use std::sync::atomic::Ordering;

/// Depth (cents) up to which vibrato reads as "narrow"; the meter colors follow.
const NARROW_CENTS: f32 = 35.0;
const METER_MAX_CENTS: f32 = 100.0;

/// Moves Transpose and Formant together when Link is on, keeping their ratio (or moving both
/// by the same amount when one of them is at zero).
fn linked_change(c: &Ctx, before: (i32, f32)) {
    let p = c.params;
    if !p.link.value() {
        return;
    }
    let (t, f) = (p.transpose.value(), p.formant.value());
    if t != before.0 {
        let new_f = if before.0 != 0 && before.1 != 0.0 { before.1 * t as f32 / before.0 as f32 } else { before.1 + (t - before.0) as f32 };
        set(c.setter, &p.formant, new_f.clamp(-12.0, 12.0));
    } else if (f - before.1).abs() > 1e-4 {
        let new_t = if before.0 != 0 && before.1 != 0.0 { (before.0 as f32 * f / before.1).round() } else { before.0 as f32 + (f - before.1).round() };
        set(c.setter, &p.transpose, (new_t as i32).clamp(-24, 24));
    }
}

pub fn footer(ui: &mut Ui, c: &mut Ctx) {
    let cv = c.cv;
    let p = c.params;
    let modern = c.modern();

    // Transpose and formant
    panel(ui, &cv, Rect::from_min_size(pos2(16.0, 488.0), vec2(334.0, 116.0)));
    ui.painter().text(cv.p(30.0, 504.0), Align2::LEFT_CENTER, "Transpose & Formant", cv.font(12.0), theme::TEXT);
    if !modern {
        ui.painter().text(cv.p(336.0, 504.0), Align2::RIGHT_CENTER, "Modern only", cv.font(10.0), theme::TEXT_FAINT);
    }
    let before = (p.transpose.value(), p.formant.value());
    let r = knob(ui, &cv, 96.0, 564.0, 22.0, &p.transpose, c.setter, "Transpose", theme::ACCENT, true, modern);
    c.hint(&r, "Transpose: moves the whole voice up or down in semitones after it's tuned. The target notes don't change.");
    let r = icon(ui, &cv, 162.0, 553.0, 22.0, Glyph::Link, p.link.value(), theme::GOLD, modern);
    if r.clicked() {
        set(c.setter, &p.link, !p.link.value());
    }
    c.hint(&r, "Link: Transpose and Formant move together, keeping their ratio.");
    let r = knob(ui, &cv, 250.0, 564.0, 22.0, &p.formant, c.setter, "Formant", theme::ACCENT, true, modern);
    c.hint(&r, "Formant: the voice's character without changing its pitch. Up is brighter and smaller, down deeper and larger. Use it with Transpose to keep a shifted voice natural, or to push it further.");
    linked_change(c, before);

    // Vibrato
    panel(ui, &cv, Rect::from_min_size(pos2(358.0, 488.0), vec2(342.0, 116.0)));
    ui.painter().text(cv.p(372.0, 504.0), Align2::LEFT_CENTER, "Vibrato", cv.font(12.0), theme::TEXT);
    let r = param_pill(ui, &cv, 372.0, 520.0, 104.0, 24.0, c.setter, &p.preserve, "Preserve", theme::ACCENT, true);
    c.hint(&r, "Preserve Vibrato: correction follows the center of the singer's vibrato, so even a fast Retune Speed leaves the vibrato in place.");
    for (i, (t, text)) in [(ThresholdParam::Narrow, "Narrow"), (ThresholdParam::Wide, "Wide")].into_iter().enumerate() {
        let on = p.vib_threshold.value() == t;
        let r = pill(ui, &cv, 372.0 + i as f32 * 54.0, 556.0, 50.0, 20.0, on, text, threshold_color(t), true);
        if r.clicked() && !on {
            set(c.setter, &p.vib_threshold, t);
        }
        c.hint(&r, "Vibrato Threshold: Wide counts more pitch movement as vibrato (keeps wide vibratos); Narrow counts less, so slides and scoops keep their shape.");
    }
    mini_meter(ui, c, Rect::from_min_size(pos2(372.0, 586.0), vec2(104.0, 6.0)));
    let r = knob(ui, &cv, 546.0, 564.0, 22.0, &p.vib_amount, c.setter, "Cut/Boost", theme::GOLD, true, true);
    c.hint(&r, "Vibrato Cut/Boost: less or more of the singer's own vibrato. -100 % removes it, +100 % doubles it.");
    let gen_on = p.vfx_on.value();
    let r = pill(ui, &cv, 600.0, 520.0, 88.0, 24.0, gen_on, "Generator", theme::GOLD, true);
    if r.clicked() {
        set(c.setter, &p.vfx_on, !gen_on);
    }
    c.hint(&r, "Vibrato Generator: adds a synthesized vibrato. Open the vibrato panel to shape it.");
    let r = pill(ui, &cv, 600.0, 556.0, 88.0, 24.0, false, "More...", theme::ACCENT, true);
    if r.clicked() {
        raise_flag(ui, "open_vibrato");
    }
    c.hint(&r, "Open the vibrato panel: detection, threshold and the vibrato generator.");
}

fn threshold_color(t: ThresholdParam) -> egui::Color32 {
    match t {
        ThresholdParam::Narrow => theme::INPUT,
        ThresholdParam::Wide => theme::GOLD,
    }
}

/// The detected vibrato depth as a row of dashes, colored narrow (blue) then wide (gold).
fn dashes(ui: &Ui, c: &Ctx, r: Rect, count: usize) {
    let cv = c.cv;
    let depth = c.shared.vibrato_depth.load(Ordering::Relaxed);
    let painter = ui.painter();
    let lit = (depth / METER_MAX_CENTS * count as f32).round() as usize;
    let narrow_end = (NARROW_CENTS / METER_MAX_CENTS * count as f32).round() as usize;
    let rect = cv.r(r.min.x, r.min.y, r.width(), r.height());
    let w = rect.width() / count as f32;
    for i in 0..count {
        let base = if i < narrow_end { theme::INPUT } else { theme::GOLD };
        let col = if i < lit { base } else { with_alpha(base, 0.15) };
        let d = Rect::from_min_size(pos2(rect.left() + i as f32 * w + w * 0.15, rect.top()), vec2(w * 0.7, rect.height()));
        painter.rect_filled(d, 1.0, col);
    }
}

fn mini_meter(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    dashes(ui, c, r, 12);
    let resp = ui.interact(c.cv.r(r.min.x, r.min.y - 4.0, r.width(), r.height() + 8.0), ui.scope_id().with("vib_mini"), egui::Sense::hover());
    c.hint(&resp, "Detected vibrato depth (before Cut/Boost). Blue is narrow vibrato, gold wide: pick the Threshold that matches.");
}

/// The generated vibrato's shape over two cycles, with its delay and attack.
fn preview(ui: &Ui, c: &Ctx, r: Rect) {
    let cv = c.cv;
    let p = c.params;
    let rect = cv.r(r.min.x, r.min.y, r.width(), r.height());
    let painter = ui.painter();
    painter.rect_filled(rect, cv.len(6.0), theme::DISPLAY_BG);
    painter.hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::GRID));
    let on = p.vfx_on.value();
    let shape: Shape = p.vfx_shape.value().shape();
    let rate = p.vfx_rate.value();
    let (delay, attack) = (p.vfx_delay.value() * 0.001, p.vfx_attack.value() * 0.001);
    let span = (delay + attack + 4.0 / rate).max(1.0);
    let n = 200;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let t = span * i as f32 / n as f32;
            let env = if t < delay { 0.0 } else if attack > 1e-3 { ((t - delay) / attack).min(1.0) } else { 1.0 };
            let v = shape_value(shape, (t - delay).max(0.0) * rate) * env;
            pos2(rect.left() + rect.width() * i as f32 / n as f32, rect.center().y - v * rect.height() * 0.38)
        })
        .collect();
    painter.add(EShape::line(pts, Stroke::new(cv.len(1.8), if on { theme::GOLD } else { theme::TEXT_FAINT })));
}

pub fn expanded(ui: &mut Ui, c: &mut Ctx) {
    let cv = c.cv;
    let p = c.params;
    let painter = ui.painter();
    let area = cv.r(16.0, 308.0, 684.0, 296.0);
    painter.rect_filled(area, cv.len(10.0), theme::PANEL);
    painter.rect_stroke(area, cv.len(10.0), Stroke::new(1.0, with_alpha(theme::GOLD, 0.5)), egui::StrokeKind::Inside);
    painter.text(cv.p(32.0, 328.0), Align2::LEFT_CENTER, "Vibrato", cv.font(14.0), theme::TEXT);
    let r = icon(ui, &cv, 668.0, 316.0, 22.0, Glyph::Close, false, theme::ACCENT, true);
    if r.clicked() {
        raise_flag(ui, "close_vibrato");
    }
    c.hint(&r, "Close the vibrato panel.");

    // Detection
    caption(ui, &cv, 32.0, 352.0, "Detected depth", Align2::LEFT_CENTER);
    dashes(ui, c, Rect::from_min_size(pos2(130.0, 349.0), vec2(300.0, 6.0)), 30);
    let depth = c.shared.vibrato_depth.load(Ordering::Relaxed);
    ui.painter().text(cv.p(440.0, 352.0), Align2::LEFT_CENTER, format!("{depth:.0} c"), cv.mono(10.5), theme::TEXT_DIM);
    caption(ui, &cv, 32.0, 380.0, "Threshold", Align2::LEFT_CENTER);
    for (i, (t, text)) in [(ThresholdParam::Narrow, "Narrow"), (ThresholdParam::Wide, "Wide")].into_iter().enumerate() {
        let on = p.vib_threshold.value() == t;
        let r = pill(ui, &cv, 100.0 + i as f32 * 70.0, 369.0, 64.0, 22.0, on, text, threshold_color(t), true);
        if r.clicked() && !on {
            set(c.setter, &p.vib_threshold, t);
        }
        c.hint(&r, "Vibrato Threshold: Wide counts more pitch movement as vibrato (keeps wide vibratos); Narrow counts less, so slides and scoops keep their shape. It affects Preserve and Cut/Boost.");
    }
    let r = param_pill(ui, &cv, 32.0, 400.0, 104.0, 24.0, c.setter, &p.preserve, "Preserve", theme::ACCENT, true);
    c.hint(&r, "Preserve Vibrato: correction follows the center of the singer's vibrato.");
    let note = if p.preserve.value() { "Correction follows the center of sung vibrato" } else { "Vibrato is corrected like any other movement" };
    ui.painter().text(cv.p(146.0, 412.0), Align2::LEFT_CENTER, note, cv.font(10.5), theme::TEXT_DIM);
    let r = knob(ui, &cv, 560.0, 392.0, 26.0, &p.vib_amount, c.setter, "Cut/Boost", theme::GOLD, true, true);
    c.hint(&r, "Vibrato Cut/Boost: less or more of the singer's own vibrato. -100 % removes it, +100 % doubles it.");
    ui.painter().hline(cv.p(32.0, 0.0).x..=cv.p(684.0, 0.0).x, cv.p(0.0, 438.0).y, Stroke::new(1.0, theme::GRID_STRONG));

    // Generator
    let r = param_pill(ui, &cv, 32.0, 450.0, 110.0, 24.0, c.setter, &p.vfx_on, "Generator", theme::GOLD, true);
    c.hint(&r, "Vibrato Generator: adds a synthesized vibrato of pitch, loudness and brightness, starting a while into each note.");
    preview(ui, c, Rect::from_min_size(pos2(152.0, 448.0), vec2(270.0, 28.0)));
    let on = p.vfx_on.value();
    let r = knob(ui, &cv, 60.0, 550.0, 20.0, &p.vfx_rate, c.setter, "Rate", theme::GOLD, false, on);
    c.hint(&r, "Rate: the speed of the generated vibrato.");
    shape_buttons(ui, c, on);
    caption(ui, &cv, 130.0, 490.0, "Timing", Align2::LEFT_CENTER);
    for (k, (param, label, help)) in [
        (&p.vfx_delay, "Delay", "Delay: how long into a note before the generated vibrato starts (singers often start a note straight)."),
        (&p.vfx_attack, "Attack", "Attack: how long the generated vibrato takes to reach full depth after the delay."),
        (&p.vfx_variation, "Variation", "Variation: random change in the length of each cycle, for a more human vibrato."),
    ]
    .into_iter()
    .enumerate()
    {
        let r = knob(ui, &cv, 160.0 + k as f32 * 76.0, 550.0, 20.0, param, c.setter, label, theme::GOLD, false, on);
        c.hint(&r, help);
    }
    caption(ui, &cv, 382.0, 490.0, "Depth", Align2::LEFT_CENTER);
    for (k, (param, label, help)) in [
        (&p.vfx_pitch, "Pitch", "Pitch: how far the pitch rises and falls each cycle, in cents."),
        (&p.vfx_amp, "Amplitude", "Amplitude: how much the loudness moves each cycle, in dB."),
        (&p.vfx_timbre, "Timbre", "Timbre: how much brighter the voice gets on each cycle (a lift around 1.5 kHz), in dB."),
    ]
    .into_iter()
    .enumerate()
    {
        let r = knob(ui, &cv, 414.0 + k as f32 * 82.0, 550.0, 20.0, param, c.setter, label, theme::GOLD, false, on);
        c.hint(&r, help);
    }
}

/// Sine, Square, Saw and Triangle as small drawn buttons.
fn shape_buttons(ui: &mut Ui, c: &mut Ctx, enabled: bool) {
    let cv = c.cv;
    let p = c.params;
    for (i, s) in [ShapeParam::Sine, ShapeParam::Square, ShapeParam::Saw, ShapeParam::Triangle].into_iter().enumerate() {
        let x = 436.0 + i as f32 * 62.0;
        let rect = cv.r(x, 446.0, 56.0, 32.0);
        let resp = ui.interact(rect, ui.scope_id().with(("shape", i)), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
        let sel = p.vfx_shape.value() == s;
        let painter = ui.painter();
        painter.rect_filled(rect, cv.len(6.0), if sel { with_alpha(theme::GOLD, 0.18) } else if resp.hovered() && enabled { theme::PANEL_HI } else { theme::PANEL_LO });
        painter.rect_stroke(rect, cv.len(6.0), Stroke::new(1.0, if sel { theme::GOLD } else { theme::GRID_STRONG }), egui::StrokeKind::Inside);
        let col = if !enabled { theme::TEXT_FAINT } else if sel { theme::GOLD } else { theme::TEXT_DIM };
        let g = Rect::from_center_size(rect.center() - vec2(0.0, cv.len(4.0)), vec2(rect.width() * 0.55, rect.height() * 0.4));
        let pts: Vec<Pos2> = (0..=40).map(|k| {
            let u = k as f32 / 40.0;
            pos2(g.left() + g.width() * u, g.center().y - shape_value(s.shape(), u) * g.height() / 2.0)
        }).collect();
        painter.add(EShape::line(pts, Stroke::new(cv.len(1.4), col)));
        painter.text(pos2(rect.center().x, rect.bottom() - cv.len(7.0)), Align2::CENTER_CENTER, ShapeParam::variants()[s.to_index()], cv.font(8.5), col);
        if resp.clicked() && !sel {
            set(c.setter, &p.vfx_shape, s);
        }
        c.hint(&resp, "Shape: Sine is the most natural; Square flips between top and bottom like a trill; Saw ramps one way and resets; Triangle rises and falls in straight lines.");
    }
}
