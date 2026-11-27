//! The Bass Shaper panel: balance and punch with sweet-spot meters, the bass oscilloscope with
//! its threshold lines, Sustain Power and Peak Control.

use super::super::common;
use super::super::Ctx;
use crate::params::ModuleKind;
use egui::{pos2, vec2, Align2, FontId, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder};
use nice_plug::prelude::*;
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{hslider, param_icon, param_power, value_box, Knob};

const KIND: ModuleKind = ModuleKind::BassShaper;

/// A horizontal "sweet spot" meter: a ball over a track with a target zone.
fn sweet_spot(ui: &mut Ui, value: f32, lo: f32, hi: f32, zone: (f32, f32), left: &str, right: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(260.0), 34.0), Sense::hover());
    let painter = ui.painter();
    let track = Rect::from_min_max(pos2(r.left(), r.top() + 6.0), pos2(r.right(), r.top() + 18.0));
    painter.rect_filled(track, 6.0, theme::DISPLAY_BG);
    let x = |v: f32| track.left() + ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * track.width();
    painter.rect_filled(Rect::from_min_max(pos2(x(zone.0), track.top()), pos2(x(zone.1), track.bottom())), 6.0, with_alpha(theme::OK, 0.25));
    let inside = value >= zone.0 && value <= zone.1;
    painter.circle_filled(pos2(x(value), track.center().y), 6.0, if inside { theme::OK } else { theme::GOLD });
    painter.text(pos2(track.left(), r.bottom() - 6.0), Align2::LEFT_CENTER, left, FontId::proportional(9.5), theme::TEXT_FAINT.gamma_multiply(1.5));
    painter.text(pos2(track.right(), r.bottom() - 6.0), Align2::RIGHT_CENTER, right, FontId::proportional(9.5), theme::TEXT_FAINT.gamma_multiply(1.5));
}

/// A horizontal threshold line on the scope, mirrored above and below the center, draggable.
fn threshold_line(ui: &mut Ui, c: &Ctx, scope: Rect, p: &FloatParam, zoom: f32, dashed: bool, id: &str) {
    let cy = scope.center().y;
    let amp = 10f32.powf(p.value() / 20.0) * zoom;
    let painter = ui.painter_at(scope);
    for sign in [-1.0, 1.0] {
        let y = cy - sign * amp * scope.height() * 0.5;
        if (scope.top()..=scope.bottom()).contains(&y) {
            if dashed {
                let mut x = scope.left();
                while x < scope.right() {
                    painter.hline(x..=(x + 6.0).min(scope.right()), y, Stroke::new(1.5, theme::TEXT));
                    x += 11.0;
                }
            } else {
                painter.hline(scope.x_range(), y, Stroke::new(1.5, theme::TEXT));
            }
            let hit = Rect::from_min_max(pos2(scope.left(), y - 5.0), pos2(scope.right(), y + 5.0));
            let resp = ui.interact(hit, ui.scope_id().with((id, sign as i32)), Sense::drag());
            if resp.drag_started() {
                c.setter.begin_set_parameter(p);
            }
            if resp.dragged() {
                if let Some(pt) = resp.interact_pointer_pos() {
                    let a = ((cy - pt.y).abs() / (scope.height() * 0.5) / zoom).max(1e-4);
                    c.setter.set_parameter(p, 20.0 * a.log10());
                }
            }
            if resp.drag_stopped() {
                c.setter.end_set_parameter(p);
            }
        }
    }
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        let p = &c.params.bass;
        let mut zoom = c.view.zoom_bass;
        if ui.add(egui::Slider::new(&mut zoom, 1.0..=8.0).logarithmic(true).text("Zoom")).changed() {
            c.update_view(|v| v.zoom_bass = zoom);
        }
        param_icon(ui, c.setter, &p.bass_solo, "S", theme::SOLO, 22.0).on_hover_text("Hear only the bass below the cutoff");
        value_box(ui, c.setter, &p.cutoff, 80.0).on_hover_text("Cutoff: everything below is the bass");
        ui.label(RichText::new("Cutoff").size(10.5).color(theme::TEXT_DIM));
    });
    let p = &c.params.bass;
    let meter = c.shared.meters.lock().map(|m| m.bass).unwrap_or_default();
    let col_w = 280.0;
    let left = Rect::from_min_max(content.min, pos2(content.left() + col_w, content.max.y));
    let right = Rect::from_min_max(pos2(content.right() - col_w, content.top()), content.max);
    let scope = Rect::from_min_max(pos2(left.right() + 8.0, content.top()), pos2(right.left() - 8.0, content.bottom()));

    // Balance and Punch
    let mut lui = ui.new_child(UiBuilder::new().max_rect(left));
    nucleon_kit::widgets::section(&mut lui, "BALANCE", |ui| {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.balance_on, 20.0);
            ui.label(RichText::new("Bass against the rest").size(10.5).color(theme::TEXT_DIM));
        });
        sweet_spot(ui, meter.balance_db, -18.0, 12.0, (-6.0, 0.0), "lacking bass", "too much bass");
        hslider(ui, c.setter, &p.balance, 250.0, "Balance", theme::ACCENT, true);
    });
    lui.add_space(8.0);
    nucleon_kit::widgets::section(&mut lui, "PUNCH", |ui| {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.punch_on, 20.0);
            ui.label(RichText::new("Crest factor of the low end").size(10.5).color(theme::TEXT_DIM));
        });
        sweet_spot(ui, meter.crest_db, 3.0, 21.0, (8.0, 13.0), "over-compressed", "too dynamic");
        hslider(ui, c.setter, &p.punch, 250.0, "Punch", theme::ACCENT, true);
    });

    // Oscilloscope
    let zoom = c.view.zoom_bass;
    let painter = ui.painter_at(scope);
    painter.rect_filled(scope, 4.0, theme::DISPLAY_BG);
    let cy = scope.center().y;
    painter.hline(scope.x_range(), cy, Stroke::new(1.0, theme::GRID_STRONG));
    let wave = &c.an.bass_scope;
    if wave.len() > 2 {
        let dx = scope.width() / (wave.len() - 1) as f32;
        let pts: Vec<_> = wave.iter().enumerate().map(|(i, &v)| pos2(scope.left() + i as f32 * dx, (cy - v * zoom * scope.height() * 0.5).clamp(scope.top(), scope.bottom()))).collect();
        painter.add(Shape::line(pts, Stroke::new(1.3, theme::ACCENT)));
    }
    if p.sustain_on.value() {
        threshold_line(ui, c, scope, &p.sustain_threshold, zoom, true, "sus");
    }
    if p.peak_on.value() {
        threshold_line(ui, c, scope, &p.peak_threshold, zoom, false, "peak");
    }
    painter.text(pos2(scope.left() + 8.0, scope.top() + 12.0), Align2::LEFT_CENTER, "Bass below the cutoff. Dashed: Sustain Power threshold; solid: Peak Control threshold (drag)", FontId::proportional(10.0), theme::TEXT_DIM);

    // Sustain Power and Peak Control
    let mut rui = ui.new_child(UiBuilder::new().max_rect(right));
    nucleon_kit::widgets::section(&mut rui, "SUSTAIN POWER", |ui| {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.sustain_on, 20.0);
            ui.label(RichText::new(format!("+{:.1} dB", meter.sustain_gain_db)).monospace().color(theme::OK));
        });
        ui.horizontal(|ui| {
            Knob::new(&p.sustain_threshold, c.setter, "THRESHOLD").size(42.0).show(ui);
            Knob::new(&p.sustain_amount, c.setter, "AMOUNT").size(42.0).show(ui);
        });
        hslider(ui, c.setter, &p.sustain_character, 250.0, "Dirty / Clean", theme::GOLD, false);
    });
    rui.add_space(8.0);
    nucleon_kit::widgets::section(&mut rui, "PEAK CONTROL", |ui| {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.peak_on, 20.0);
            ui.label(RichText::new(format!("-{:.1} dB", meter.peak_reduction_db)).monospace().color(theme::GOLD));
        });
        Knob::new(&p.peak_threshold, c.setter, "THRESHOLD").size(42.0).show(ui);
        hslider(ui, c.setter, &p.peak_character, 250.0, "Dirty / Clean", theme::GOLD, false);
    });
}
