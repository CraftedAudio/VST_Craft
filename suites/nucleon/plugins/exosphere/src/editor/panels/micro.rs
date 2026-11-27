//! The Microdynamics panel: crossover, the bands' gain traces, and Impact per band.

use nice_plug::prelude::Enum;
use super::super::common;
use super::super::plot;
use super::super::Ctx;
use super::{split, strip_ui};
use crate::params::ModuleKind;
use crate::shared::trace;
use egui::{pos2, vec2, Align2, FontId, Rect, RichText, Stroke, Ui};
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{combo, hslider, param_power, param_toggle, vslider, Knob};

const KIND: ModuleKind = ModuleKind::Microdynamics;

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        let p = &c.params.micro;
        param_toggle(ui, c.setter, &p.sync, "Sync", theme::ACCENT).on_hover_text("Envelope times in note values of the host tempo");
        param_toggle(ui, c.setter, &p.auto_gain, "Auto Gain", theme::ACCENT);
        param_toggle(ui, c.setter, &p.stereo_link, "Stereo Link", theme::ACCENT).on_hover_text("Shape the mid and apply the same gain to both channels");
        common::learn_button(ui, c, KIND);
        hslider(ui, c.setter, &p.amount, 170.0, "Amount", theme::ACCENT, false);
    });
    let p = &c.params.micro;
    let lane = common::lane(c, KIND);
    let bands = &p.lanes[lane].bands;
    let nb = p.xover.bands.value().clamp(1, 4) as usize;
    let (display, controls) = split(content, 178.0);
    let xover = Rect::from_min_max(display.min, pos2(display.max.x, display.top() + display.height() * 0.45));
    let traces = Rect::from_min_max(pos2(display.min.x, xover.max.y + 6.0), display.max);
    common::crossover(ui, xover, c, KIND, &p.xover, &|b| Some(&bands[b].on));

    // Gain traces of all bands (the one being adjusted brighter)
    let painter = ui.painter_at(traces);
    painter.rect_filled(traces, 4.0, theme::DISPLAY_BG);
    let cy = traces.center().y;
    painter.hline(traces.x_range(), cy, Stroke::new(1.0, theme::GRID_STRONG));
    let range = 8.0;
    let n = c.an.traces.len();
    let dx = traces.width() / super::super::analysis::TRACE_LEN as f32;
    let x0 = traces.right() - n as f32 * dx;
    let sel = c.ui.band[KIND.to_index()].unwrap_or(0);
    for b in 0..nb {
        let pts: Vec<egui::Pos2> = c.an.traces.iter().enumerate().map(|(i, t)| pos2(x0 + i as f32 * dx, cy - (t[trace::MICRO + lane * 4 + b] / range).clamp(-1.0, 1.0) * traces.height() * 0.46)).collect();
        let alpha = if b == sel { 1.0 } else { 0.45 };
        painter.add(egui::Shape::line(pts, Stroke::new(1.5, with_alpha(band_color(b), alpha))));
    }
    for (v, l) in [(range, "+8 dB"), (-range, "-8 dB")] {
        painter.text(pos2(traces.left() + 4.0, cy - v / range * traces.height() * 0.46), Align2::LEFT_CENTER, l, FontId::proportional(9.5), theme::TEXT_DIM);
    }
    let _ = plot::FMIN;

    let mut strip = strip_ui(ui, controls);
    let sync = p.sync.value();
    for b in 0..nb {
        let bp = &bands[b];
        let col = band_color(b);
        strip.vertical(|ui| {
            ui.horizontal(|ui| {
                param_power(ui, c.setter, &bp.on, 18.0);
                ui.label(RichText::new(format!("Band {}", b + 1)).color(col).strong());
            });
            ui.horizontal(|ui| {
                let r = vslider(ui, c.setter, &bp.impact, vec2(46.0, 126.0), col).on_hover_text("Positive: more open and punchy; negative: denser");
                if r.dragged() || r.hovered() {
                    c.ui.band[KIND.to_index()] = Some(b);
                }
                ui.vertical(|ui| {
                    ui.add_space(20.0);
                    if sync {
                        ui.label(RichText::new("ENVELOPE").size(10.0).color(theme::TEXT_DIM));
                        combo(ui, ("note", b, lane), c.setter, &bp.note, 64.0);
                    } else {
                        Knob::new(&bp.envelope, c.setter, "ENVELOPE").size(38.0).color(col).show(ui);
                    }
                });
            });
        });
        strip.add_space(6.0);
    }
    strip.vertical(|ui| {
        ui.label(RichText::new("Crossover").size(10.0).color(theme::TEXT_DIM));
        combo(ui, "imp_xtype", c.setter, &p.xover.kind, 120.0);
    });
}
