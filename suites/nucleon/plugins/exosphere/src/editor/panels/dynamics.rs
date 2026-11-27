//! The Dynamics panel: crossover, gain reduction trace and detection filter views, the band
//! controls (limiter and compressor) and the transfer curve.

use nice_plug::prelude::Enum;
use super::super::common::{self, band_tabs, lane_color};
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::{split, strip_ui};
use crate::modules::{DetFilterParam, DynBandParams};
use crate::params::ModuleKind;
use crate::shared::trace;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Shape, Stroke, Ui};
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{all_values, combo, param_icon, param_toggle, segmented, toggle, value_box, Knob};

const KIND: ModuleKind = ModuleKind::Dynamics;
pub const VIEWS: [&str; 3] = ["Crossover", "Gain Trace", "Detection Filter"];

pub fn view_selector(ui: &mut Ui, c: &mut Ctx, kind: ModuleKind, views: &[&str]) {
    let k = kind.to_index();
    for (i, v) in views.iter().enumerate() {
        if toggle(ui, (c.ui.view[k] as usize).min(views.len() - 1) == i, v, theme::TEXT_DIM).clicked() {
            c.ui.view[k] = i as u8;
        }
    }
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let k = KIND.to_index();
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        let p = &c.params.dynamics;
        param_toggle(ui, c.setter, &p.adaptive, "Adaptive Release", theme::ACCENT);
        param_toggle(ui, c.setter, &p.auto_gain, "Auto Gain", theme::ACCENT);
        common::learn_button(ui, c, KIND);
        ui.add_space(6.0);
        // Views are listed right to left
        let views: Vec<&str> = VIEWS.iter().rev().copied().collect();
        for (j, v) in views.iter().enumerate() {
            let i = VIEWS.len() - 1 - j;
            if toggle(ui, c.ui.view[k] as usize == i, v, theme::TEXT_DIM).clicked() {
                c.ui.view[k] = i as u8;
            }
        }
    });
    let p = &c.params.dynamics;
    let lane = common::lane(c, KIND);
    let bands_p = &p.lanes[lane].bands;
    let nb = p.xover.bands.value().clamp(1, 4) as usize;
    let sel = c.ui.band[k].unwrap_or(0).min(nb - 1);
    let meters = c.shared.meters.lock().map(|m| m.dynamics[lane]).unwrap_or_default();
    let (display, controls) = split(content, 196.0);

    match c.ui.view[k] {
        1 => {
            let painter = ui.painter_at(display);
            painter.rect_filled(display, 4.0, theme::DISPLAY_BG);
            gr_trace(&painter, display, c, trace::DYNAMICS + lane * 4 + sel, band_color(sel), 24.0);
        }
        2 => detection_view(ui, display, c),
        _ => {
            let xr = common::crossover(ui, display, c, KIND, &p.xover, &|b| Some(&bands_p[b].on));
            // Gain change lines per band
            let painter = ui.painter_at(display);
            for (b, r) in xr.bands.iter().enumerate() {
                if let Some(r) = r {
                    let g = meters[b].gain_db;
                    let y = r.center().y - g * 6.0;
                    painter.hline((r.left() + 8.0)..=(r.right() - 8.0), y, Stroke::new(2.5, band_color(b)));
                    painter.text(pos2(r.center().x, y - 6.0), Align2::CENTER_BOTTOM, format!("{g:+.1} dB"), FontId::proportional(10.5), theme::TEXT);
                }
            }
        }
    }

    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        band_tabs(ui, c, KIND, nb, false);
        ui.add_space(4.0);
        ui.horizontal(|ui| band_controls(ui, c, &bands_p[sel], sel, lane, meters[sel]));
    });
    strip.add_space(10.0);
    strip.vertical(|ui| {
        ui.label(RichText::new("Detection").size(10.0).color(theme::TEXT_DIM));
        combo(ui, "dyn_detect", c.setter, &p.detection, 110.0);
        ui.add_space(4.0);
        ui.label(RichText::new("Look-Ahead").size(10.0).color(theme::TEXT_DIM));
        value_box(ui, c.setter, &p.lookahead, 110.0);
        ui.label(RichText::new("Crossover").size(10.0).color(theme::TEXT_DIM));
        combo(ui, "dyn_xtype", c.setter, &p.xover.kind, 110.0);
        Knob::new(&p.global_gain, c.setter, "GLOBAL GAIN").size(38.0).bipolar().show(ui);
    });
}

fn band_controls(ui: &mut Ui, c: &mut Ctx, b: &DynBandParams, index: usize, lane: usize, meter: nucleon_dsp::dynamics::BandMeter) {
    let color = band_color(index);
    nucleon_kit::widgets::section(ui, "LIMITER", |ui| {
        ui.horizontal(|ui| {
            Knob::new(&b.limit_threshold, c.setter, "THRESH").size(38.0).color(color).show(ui);
            Knob::new(&b.limit_ratio, c.setter, "RATIO").size(38.0).color(color).show(ui);
            Knob::new(&b.limit_attack, c.setter, "ATTACK").size(38.0).color(color).show(ui);
            Knob::new(&b.limit_release, c.setter, "RELEASE").size(38.0).color(color).show(ui);
            Knob::new(&b.limit_knee, c.setter, "KNEE").size(38.0).color(color).show(ui);
        });
    });
    nucleon_kit::widgets::section(ui, "COMPRESSOR", |ui| {
        ui.horizontal(|ui| {
            Knob::new(&b.comp_threshold, c.setter, "THRESH").size(38.0).color(color).show(ui);
            Knob::new(&b.comp_ratio, c.setter, "RATIO").size(38.0).color(color).show(ui);
            Knob::new(&b.comp_attack, c.setter, "ATTACK").size(38.0).color(color).show(ui);
            Knob::new(&b.comp_release, c.setter, "RELEASE").size(38.0).color(color).show(ui);
            Knob::new(&b.comp_knee, c.setter, "KNEE").size(38.0).color(color).show(ui);
        });
    });
    ui.vertical(|ui| {
        Knob::new(&b.parallel, c.setter, "PARALLEL").size(38.0).color(color).show(ui);
        Knob::new(&b.gain, c.setter, "GAIN").size(38.0).color(color).bipolar().show(ui);
    });
    // Transfer curve with the live level
    let (r, _) = ui.allocate_exact_size(vec2(120.0, 120.0), Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 4.0, theme::DISPLAY_BG);
    let band = b.band();
    let map = |db: f32| ((db + 60.0) / 66.0).clamp(0.0, 1.0);
    painter.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.0, theme::GRID_STRONG));
    let pts: Vec<_> = (0..=60)
        .map(|i| {
            let inp = -60.0 + i as f32 * 1.1;
            let out = nucleon_dsp::dynamics::static_curve(&band, inp);
            pos2(r.left() + map(inp) * r.width(), r.bottom() - map(out) * r.height())
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(2.0, color)));
    let lvl = meter.level_db.max(-60.0);
    painter.circle_filled(pos2(r.left() + map(lvl) * r.width(), r.bottom() - map(nucleon_dsp::dynamics::static_curve(&band, lvl)) * r.height()), 4.0, lane_color(lane));
    let _ = Color32::WHITE;
}

/// A scrolling gain trace (oldest left) over the input level.
pub fn gr_trace(painter: &egui::Painter, rect: Rect, c: &Ctx, index: usize, color: Color32, range: f32) {
    let n = c.an.traces.len();
    // Input level as a faint waveform envelope
    let lvl = c.an.traces.iter().map(|t| ((t[trace::IN_PEAK] + 60.0) / 60.0).clamp(0.0, 1.0));
    let dx = rect.width() / super::super::analysis::TRACE_LEN as f32;
    let x0 = rect.right() - n as f32 * dx;
    for (i, v) in lvl.enumerate() {
        let x = x0 + i as f32 * dx;
        let h = v * rect.height() * 0.5;
        painter.vline(x, (rect.center().y - h)..=(rect.center().y + h), Stroke::new(dx.max(1.0), with_alpha(theme::TEXT_DIM, 0.25)));
    }
    let values: Vec<f32> = c.an.traces.iter().map(|t| t[index].abs()).collect();
    let r = Rect::from_min_max(pos2(x0, rect.top()), rect.max);
    plot::trace(painter, r, values.into_iter(), n, range, color, true);
    for d in [3.0, 6.0, 12.0, 18.0] {
        if d < range {
            let y = rect.top() + d / range * rect.height();
            painter.hline(rect.x_range(), y, Stroke::new(1.0, theme::GRID));
            painter.text(pos2(rect.left() + 4.0, y), Align2::LEFT_BOTTOM, format!("-{d:.0}"), FontId::proportional(9.5), theme::TEXT_FAINT.gamma_multiply(1.5));
        }
    }
    let _ = Plot::new;
}

fn detection_view(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let p = &c.params.dynamics;
    let plot = Plot::new(rect, 12.0, -24.0);
    let painter = ui.painter_at(rect);
    plot::grid(&painter, &plot, 6.0, true);
    plot::spectrum(&painter, &plot, &c.an.input, &c.an.input.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.5), true);
    let mut sos = craft_dsp::filter::Sos::identity();
    let sr = c.sr as f64;
    match p.filter.value() {
        DetFilterParam::None => {}
        DetFilterParam::HighPass => craft_dsp::filter::design_band(&craft_dsp::filter::BandDesign { shape: craft_dsp::filter::Shape::LowCut, freq: p.filter_freq.value() as f64, gain_db: 0.0, q: 1.0, slope_db: p.filter_slope.value().db() as f64 }, sr, &mut sos),
        DetFilterParam::Tilt => craft_dsp::filter::design_band(&craft_dsp::filter::BandDesign { shape: craft_dsp::filter::Shape::FlatTilt, freq: 1000.0, gain_db: (p.tilt.value() * 5.0) as f64, q: 1.0, slope_db: 6.0 }, sr, &mut sos),
    }
    plot::curve(&painter, &plot, |f| (20.0 * sos.magnitude(f, sr).max(1e-9).log10()) as f32, theme::GOLD, 2.0);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.min + vec2(10.0, 8.0), vec2(rect.width() - 20.0, 26.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    segmented(&mut row, c.setter, &p.filter, &all_values::<DetFilterParam>(), theme::GOLD);
    match p.filter.value() {
        DetFilterParam::HighPass => {
            value_box(&mut row, c.setter, &p.filter_freq, 80.0);
            combo(&mut row, "dyn_dslope", c.setter, &p.filter_slope, 90.0);
        }
        DetFilterParam::Tilt => {
            value_box(&mut row, c.setter, &p.tilt, 90.0);
        }
        DetFilterParam::None => {}
    }
    param_icon(&mut row, c.setter, &p.filter_solo, "S", theme::SOLO, 22.0).on_hover_text("Hear what the detector hears");
    row.label(RichText::new("The detector hears the signal through this filter").size(10.5).color(theme::TEXT_DIM));
}
