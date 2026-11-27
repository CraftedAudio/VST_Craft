//! Modulatable knobs: the knob with its modulation arcs and live position, and the four
//! modulation slots under it. Modulators are dropped onto the knob from the modulator bar;
//! right-click a slot for the assignment menu, drag it up or down for the depth.

use super::knob;
use crate::params::{Dest, ModSource, VoiceParams, MOD_SLOTS};
use breakers_kit::controls::dial_angle;
use breakers_kit::Panel;
use egui::{pos2, Align2, Color32, CornerRadius, Painter, Pos2, Sense, Shape, Stroke, StrokeKind, Ui};
use egui::DragAndDrop;
use nice_plug::prelude::*;

const SWEEP: f32 = std::f32::consts::PI * 5.0 / 3.0;
/// The frame shown around controls that accept a dragged modulator.
pub const DROP: Color32 = Color32::from_rgb(90, 170, 255);
/// Depth given to a new assignment.
const NEW_DEPTH: f32 = 25.0;

pub fn source_color(s: ModSource) -> Color32 {
    match s {
        ModSource::None => Color32::from_gray(60),
        ModSource::M1 => Color32::from_rgb(176, 126, 255),
        ModSource::M2 => Color32::from_rgb(150, 110, 240),
        ModSource::M3 => Color32::from_rgb(196, 140, 250),
        ModSource::M4 => Color32::from_rgb(130, 120, 230),
        ModSource::A1 => Color32::from_rgb(240, 100, 150),
        ModSource::A2 => Color32::from_rgb(220, 80, 120),
        ModSource::Am => Color32::from_rgb(240, 170, 70),
        ModSource::Pt => Color32::from_rgb(220, 196, 90),
        ModSource::Sp => Color32::from_rgb(90, 200, 130),
        _ => Color32::from_rgb(110, 170, 240),
    }
}

fn set<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

/// Assigns `source` to the first free slot of a control (if it isn't assigned already).
pub fn assign(setter: &ParamSetter, v: &VoiceParams, dest: Dest, source: ModSource) {
    if (0..MOD_SLOTS).any(|k| v.mods[k].get(dest).0.value() == source) {
        return;
    }
    if let Some(k) = (0..MOD_SLOTS).find(|k| v.mods[*k].get(dest).0.value() == ModSource::None) {
        let (src, amt) = v.mods[k].get(dest);
        set(setter, src, source);
        set(setter, amt, NEW_DEPTH);
    }
}

/// Clears every modulation slot of a harmony.
pub fn clear_all(setter: &ParamSetter, v: &VoiceParams) {
    for slot in &v.mods {
        for d in crate::params::DESTS {
            let (src, amt) = slot.get(d);
            if src.value() != ModSource::None {
                set(setter, src, ModSource::None);
            }
            if amt.value() != 0.0 {
                set(setter, amt, 0.0);
            }
        }
    }
}

fn arc(painter: &Painter, c: Pos2, r: f32, from: f32, to: f32, stroke: Stroke) {
    let n = ((to - from).abs() / 0.08).ceil().max(2.0) as usize;
    let pts: Vec<Pos2> = (0..=n).map(|i| c + egui::Vec2::angled(from + (to - from) * i as f32 / n as f32) * r).collect();
    painter.add(Shape::line(pts, stroke));
}

/// A knob for a modulatable control. `live` is the modulated position (normalized; NaN when
/// not modulated). For Pitch, 100 % depth spans half the knob (two octaves each way).
#[allow(clippy::too_many_arguments)]
pub fn mod_knob<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, v: &VoiceParams, dest: Dest, param: &P, at: (f32, f32), size: f32, label: &str, ends: &[&str], live: f32) {
    knob(ui, panel, painter, setter, param, at, size, label, ends);
    let kr = panel.square(at.0, at.1, size);
    let c = kr.center();
    let r = kr.width() * 0.5 * 0.68;
    let base = param.unmodulated_normalized_value();
    let scale = if dest == Dest::Pitch { 0.5 } else { 1.0 };

    // Depth arcs, one ring per assigned slot
    let mut ring = 0;
    for k in 0..MOD_SLOTS {
        let (src, amt) = v.mods[k].get(dest);
        let s = src.value();
        if s == ModSource::None || amt.value() == 0.0 {
            continue;
        }
        let to = (base + amt.value() / 100.0 * scale).clamp(0.0, 1.0);
        arc(painter, c, r * (0.92 - 0.1 * ring as f32), dial_angle(base, SWEEP), dial_angle(to, SWEEP), Stroke::new(panel.len(2.0), source_color(s)));
        ring += 1;
    }
    // The live, modulated position
    if live.is_finite() {
        painter.circle_filled(c + egui::Vec2::angled(dial_angle(live, SWEEP)) * r * 1.32, panel.len(2.6), Color32::WHITE);
    }

    // The slots
    let sy = at.1 + size * 0.5 + 13.0;
    let (w, gap) = (13.0, 2.0);
    let x0 = at.0 - (MOD_SLOTS as f32 * w + (MOD_SLOTS - 1) as f32 * gap) * 0.5;
    let mut area = kr;
    for k in 0..MOD_SLOTS {
        let (src, amt) = v.mods[k].get(dest);
        let s = src.value();
        let rect = panel.rect(x0 + k as f32 * (w + gap), sy, w, 9.0);
        area = area.union(rect);
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let fill = if s == ModSource::None { Color32::from_rgb(52, 46, 68) } else { source_color(s).gamma_multiply(0.75) };
        painter.rect_filled(rect, CornerRadius::same(2), fill);
        if resp.hovered() {
            painter.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);
        }
        if s != ModSource::None {
            painter.text(rect.center(), Align2::CENTER_CENTER, s.label(), panel.font(6.5), Color32::from_gray(15));
            // Drag for the depth
            if resp.drag_started() {
                setter.begin_set_parameter(amt);
            }
            if resp.dragged() {
                let d = (amt.value() - resp.drag_delta().y / panel.scale * 0.5).clamp(-100.0, 100.0);
                setter.set_parameter(amt, d);
            }
            if resp.drag_stopped() {
                setter.end_set_parameter(amt);
            }
            if resp.double_clicked() {
                set(setter, amt, 0.0);
            }
            if resp.hovered() || resp.dragged() {
                // The depth above the knob, as on the hardware-style original
                painter.text(pos2(c.x, kr.top() - panel.len(4.0)), Align2::CENTER_BOTTOM, format!("{} {:+.0}%", s.label(), amt.value()), panel.font(8.0), source_color(s));
            }
        }
        let resp = resp.on_hover_text("Drag up/down: depth. Double-click: zero. Right-click: assign");
        resp.context_menu(|ui| {
            let taken: Vec<ModSource> = (0..MOD_SLOTS).filter(|j| *j != k).map(|j| v.mods[j].get(dest).0.value()).collect();
            let pick = |ui: &mut Ui, choice: ModSource| {
                let enabled = choice == ModSource::None || !taken.contains(&choice);
                if ui.add_enabled(enabled, egui::Button::new(choice.name()).selected(s == choice)).clicked() {
                    set(setter, src, choice);
                    if choice == ModSource::None {
                        set(setter, amt, 0.0);
                    } else if amt.value() == 0.0 {
                        set(setter, amt, NEW_DEPTH);
                    }
                    ui.close();
                }
            };
            pick(ui, ModSource::None);
            ui.separator();
            for m in ModSource::BAR {
                pick(ui, m);
            }
            ui.separator();
            for m in ModSource::MIDI {
                pick(ui, m);
            }
        });
    }

    // Dropping a modulator from the bar
    let ctx = ui.ctx().clone();
    if DragAndDrop::has_payload_of_type::<ModSource>(&ctx) {
        let frame = area.expand(panel.len(4.0));
        let over = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| frame.contains(p));
        painter.rect_stroke(frame, CornerRadius::same((5.0 * panel.scale) as u8), Stroke::new(if over { 2.5 } else { 1.2 }, DROP), StrokeKind::Outside);
        if over && ui.input(|i| i.pointer.any_released()) {
            if let Some(src) = DragAndDrop::take_payload::<ModSource>(&ctx) {
                assign(setter, v, dest, *src);
            }
        }
    }
}
