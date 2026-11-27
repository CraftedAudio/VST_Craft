//! Modulatable knobs: the knob with its modulation arcs and live position, and the four
//! modulation slots under it. Modulators are dropped onto a knob from the modulator bar;
//! right-click a slot for the assignment menu, drag it up or down for the depth.

use super::knob;
use crate::params::{BBenderParams, Dest, ModSource, MOD_SLOTS};
use breakers_kit::controls::dial_angle;
use breakers_kit::Panel;
use egui::{pos2, Align2, Color32, CornerRadius, DragAndDrop, Painter, Pos2, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

const SWEEP: f32 = std::f32::consts::PI * 5.0 / 3.0;
/// The frame shown around controls that accept a dragged modulator.
pub const DROP: Color32 = Color32::from_rgb(110, 186, 255);
/// The depth given to a new assignment (percent).
const NEW_DEPTH: f32 = 25.0;

pub fn source_color(s: ModSource) -> Color32 {
    match s {
        ModSource::None => Color32::from_gray(60),
        ModSource::M1 => Color32::from_rgb(140, 156, 255),
        ModSource::M2 => Color32::from_rgb(86, 208, 228),
        ModSource::Am => Color32::from_rgb(246, 180, 70),
        ModSource::Pt => Color32::from_rgb(134, 220, 120),
    }
}

pub(crate) fn set<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

/// Assigns `source` to the first free slot of a control (unless it's assigned already).
pub fn assign(setter: &ParamSetter, p: &BBenderParams, dest: Dest, source: ModSource) {
    let slots = &p.mods(dest).slots;
    if slots.iter().any(|s| s.src.value() == source) {
        return;
    }
    if let Some(s) = slots.iter().find(|s| s.src.value() == ModSource::None) {
        set(setter, &s.src, source);
        set(setter, &s.amt, NEW_DEPTH);
    }
}

fn arc(painter: &Painter, c: Pos2, r: f32, from: f32, to: f32, stroke: Stroke) {
    let n = ((to - from).abs() / 0.08).ceil().max(2.0) as usize;
    let pts: Vec<Pos2> = (0..=n).map(|i| c + egui::Vec2::angled(from + (to - from) * i as f32 / n as f32) * r).collect();
    painter.add(Shape::line(pts, stroke));
}

/// A knob for a modulatable control: `param` is what the knob turns (a synced rate turns its
/// note value), `live` the modulated position (normalized; NaN when not modulated).
#[allow(clippy::too_many_arguments)]
pub fn mod_knob<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BBenderParams, dest: Dest, param: &P, at: (f32, f32), size: f32, label: &str, ends: &[&str], live: f32) -> egui::Response {
    let response = knob(ui, panel, painter, setter, param, at, size, label, ends);
    let kr = panel.square(at.0, at.1, size);
    let c = kr.center();
    let r = kr.width() * 0.5 * 0.68;
    let base = param.unmodulated_normalized_value();
    let slots = &p.mods(dest).slots;

    // Depth arcs, one ring per assigned slot: 100 % reaches half the knob
    let mut ring = 0;
    for s in slots.iter() {
        let src = s.src.value();
        if src == ModSource::None || s.amt.value() == 0.0 {
            continue;
        }
        let to = (base + s.amt.value() / 100.0 * 0.5).clamp(0.0, 1.0);
        arc(painter, c, r * (1.12 + 0.09 * ring as f32), dial_angle(base, SWEEP), dial_angle(to, SWEEP), Stroke::new(panel.len(2.2), source_color(src)));
        ring += 1;
    }
    // Where the modulation has the control now
    if live.is_finite() {
        painter.circle_filled(c + egui::Vec2::angled(dial_angle(live, SWEEP)) * r * (1.2 + 0.09 * ring as f32), panel.len(2.8), Color32::WHITE);
    }

    // The slots
    let sy = at.1 + size * 0.5 + 14.0;
    let (w, gap) = (15.0, 3.0);
    let x0 = at.0 - (MOD_SLOTS as f32 * w + (MOD_SLOTS - 1) as f32 * gap) * 0.5;
    let mut area = kr;
    for (k, s) in slots.iter().enumerate() {
        let src = s.src.value();
        let rect = panel.rect(x0 + k as f32 * (w + gap), sy, w, 10.0);
        area = area.union(rect);
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let fill = if src == ModSource::None { Color32::from_rgb(56, 50, 48) } else { source_color(src).gamma_multiply(0.8) };
        painter.rect_filled(rect, CornerRadius::same(2), fill);
        if resp.hovered() {
            painter.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);
        }
        if src != ModSource::None {
            painter.text(rect.center(), Align2::CENTER_CENTER, src.label(), panel.font(6.5), Color32::from_gray(15));
            if resp.drag_started() {
                setter.begin_set_parameter(&s.amt);
            }
            if resp.dragged() {
                let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
                let d = (s.amt.value() - resp.drag_delta().y / panel.scale * 0.5 * fine).clamp(-100.0, 100.0);
                setter.set_parameter(&s.amt, d);
            }
            if resp.drag_stopped() {
                setter.end_set_parameter(&s.amt);
            }
            if resp.double_clicked() {
                set(setter, &s.amt, 0.0);
            }
            if resp.hovered() || resp.dragged() {
                painter.text(pos2(c.x, kr.top() - panel.len(6.0)), Align2::CENTER_BOTTOM, format!("{} {:+.0}%", src.label(), s.amt.value()), panel.font(8.5), source_color(src));
            }
        }
        let resp = resp.on_hover_text("Modulation slot. Drag up/down: depth (Shift: fine). Double-click: zero. Right-click: assign or remove");
        resp.context_menu(|ui| {
            let taken: Vec<ModSource> = slots.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, o)| o.src.value()).collect();
            for choice in [ModSource::None, ModSource::M1, ModSource::M2, ModSource::Am, ModSource::Pt] {
                let enabled = choice == ModSource::None || !taken.contains(&choice);
                let name = if choice == ModSource::None { "None" } else { choice.label() };
                if ui.add_enabled(enabled, egui::Button::new(name).selected(src == choice)).clicked() {
                    set(setter, &s.src, choice);
                    if choice == ModSource::None {
                        set(setter, &s.amt, 0.0);
                    } else if s.amt.value() == 0.0 {
                        set(setter, &s.amt, NEW_DEPTH);
                    }
                    ui.close();
                }
            }
        });
    }

    // Dropping a modulator from the bar
    let ctx = ui.ctx().clone();
    if DragAndDrop::has_payload_of_type::<ModSource>(&ctx) {
        let frame = area.expand(panel.len(5.0));
        let over = ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| frame.contains(p));
        painter.rect_stroke(frame, CornerRadius::same((6.0 * panel.scale) as u8), Stroke::new(if over { 2.5 } else { 1.2 }, if over { Color32::from_rgb(255, 214, 90) } else { DROP }), StrokeKind::Outside);
        if over && ui.input(|i| i.pointer.any_released()) {
            if let Some(src) = DragAndDrop::take_payload::<ModSource>(&ctx) {
                assign(setter, p, dest, *src);
            }
        }
    }
    response
}
