//! The Stereo Width panel: crossover, correlation trace or width spectrum, the vectorscope, and
//! the width, Stereoize and Recover Sides controls.

use nice_plug::prelude::Enum;
use super::super::common;
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::dynamics::view_selector;
use super::{split, strip_ui};
use crate::modules::StereoizeParam;
use crate::params::ModuleKind;
use egui::{pos2, vec2, Align2, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui};
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{all_values, combo, hslider, param_icon, param_power, param_toggle, segmented, toggle, vslider, Knob};

const KIND: ModuleKind = ModuleKind::StereoWidth;

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let k = KIND.to_index();
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        hslider(ui, c.setter, &c.params.width.amount, 180.0, "Amount", theme::ACCENT, false).on_hover_text("Scales every band's width");
        common::learn_button(ui, c, KIND);
        ui.add_space(6.0);
        view_selector(ui, c, KIND, &["Width Spectrum", "Correlation", "Crossover"]);
    });
    let p = &c.params.width;
    let lane = common::lane(c, KIND);
    let bands = &p.lanes[lane].bands;
    let nb = p.xover.bands.value().clamp(1, 4) as usize;
    let (top, controls) = split(content, 176.0);
    let scope_w = top.height().min(top.width() * 0.34);
    let display = Rect::from_min_max(top.min, pos2(top.max.x - scope_w - 8.0, top.max.y));
    let scope = Rect::from_min_max(pos2(display.max.x + 8.0, top.min.y), top.max);

    match c.ui.view[k] {
        0 => width_spectrum(ui, display, c),
        1 => correlation_trace(ui, display, c),
        _ => {
            let xr = common::crossover(ui, display, c, KIND, &p.xover, &|b| Some(&bands[b].on));
            let painter = ui.painter_at(display);
            for (b, r) in xr.bands.iter().enumerate() {
                if let Some(r) = r {
                    let w = bands[b].width.value() * p.amount.value() / 100.0;
                    painter.text(pos2(r.center().x, r.center().y), Align2::CENTER_CENTER, format!("{w:+.0}"), FontId::proportional(18.0), with_alpha(band_color(b), 0.8));
                }
            }
        }
    }
    vectorscope(ui, scope, c);

    let mut strip = strip_ui(ui, controls);
    for b in 0..nb {
        strip.vertical(|ui| {
            ui.horizontal(|ui| {
                param_power(ui, c.setter, &bands[b].on, 18.0);
                ui.label(RichText::new(format!("{}", b + 1)).color(band_color(b)).strong());
            });
            vslider(ui, c.setter, &bands[b].width, vec2(48.0, 128.0), band_color(b));
        });
    }
    strip.add_space(10.0);
    nucleon_kit::widgets::section(&mut strip, "STEREOIZE", |ui| {
        let active = c.params.width.lanes.iter().flat_map(|l| l.bands.iter()).any(|b| b.width.value() > 0.0);
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.stereoize, 20.0);
            segmented(ui, c.setter, &p.stereoize_mode, &all_values::<StereoizeParam>(), theme::ACCENT);
        });
        Knob::new(&p.stereoize_amount, c.setter, "AMOUNT").size(40.0).enabled(active).show(ui);
        if !active {
            ui.label(RichText::new("Widen a band to use").size(10.0).color(theme::TEXT_FAINT));
        }
    });
    nucleon_kit::widgets::section(&mut strip, "RECOVER SIDES", |ui| {
        let active = c.params.width.lanes.iter().flat_map(|l| l.bands.iter()).any(|b| b.width.value() < 0.0);
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.recover, 20.0);
            param_icon(ui, c.setter, &p.recover_solo, "S", theme::SOLO, 20.0).on_hover_text("Hear only what is recovered");
        });
        Knob::new(&p.recover_gain, c.setter, "GAIN").size(40.0).bipolar().enabled(active).show(ui);
        if !active {
            ui.label(RichText::new("Narrow a band to use").size(10.0).color(theme::TEXT_FAINT));
        }
    });
    strip.vertical(|ui| {
        param_toggle(ui, c.setter, &p.prevent_antiphase, "Prevent Antiphase", theme::GOLD).on_hover_text("Never widen a band so far that its channels go out of phase");
        ui.label(RichText::new("Crossover").size(10.0).color(theme::TEXT_DIM));
        combo(ui, "img_xtype", c.setter, &p.xover.kind, 120.0);
    });
}

fn width_spectrum(ui: &mut Ui, rect: Rect, c: &Ctx) {
    let painter = ui.painter_at(rect);
    let plot = Plot::new(rect, 1.0, -1.0);
    plot::grid(&painter, &plot, 0.0, false);
    let mid = &c.an.mid;
    let side = &c.an.side;
    let cy = rect.center().y;
    let mut x = rect.left();
    while x < rect.right() {
        let (f0, f1) = (plot.freq(x), plot.freq(x + 3.0));
        let m = mid.level(&mid.bins, f0, f1, c.sr);
        let s = side.level(&side.bins, f0, f1, c.sr);
        // Width: side relative to mid, drawn mirrored; level brightens it
        let w = ((s - m + 30.0) / 36.0).clamp(0.0, 1.0);
        let level = ((m.max(s) + 90.0) / 70.0).clamp(0.0, 1.0);
        let h = w * rect.height() * 0.45;
        painter.vline(x, (cy - h)..=(cy + h), Stroke::new(3.0, with_alpha(theme::ACCENT, 0.15 + 0.6 * level)));
        x += 3.0;
    }
    painter.hline(rect.x_range(), cy, Stroke::new(1.0, theme::GRID_STRONG));
    painter.text(pos2(rect.left() + 8.0, rect.top() + 12.0), Align2::LEFT_CENTER, "Width per frequency (a mono signal is a flat line)", FontId::proportional(10.5), theme::TEXT_DIM);
}

fn correlation_trace(ui: &mut Ui, rect: Rect, c: &Ctx) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    let cy = rect.center().y;
    painter.hline(rect.x_range(), cy, Stroke::new(1.0, theme::GRID_STRONG));
    let h = &c.an.correlation_history;
    let n = h.len().max(2);
    let dx = rect.width() / super::super::analysis::TRACE_LEN as f32;
    let x0 = rect.right() - n as f32 * dx;
    for (i, &v) in h.iter().enumerate() {
        let x = x0 + i as f32 * dx;
        let y = cy - v * rect.height() * 0.46;
        painter.vline(x, (cy.min(y))..=(cy.max(y)), Stroke::new(dx.max(1.0), if v < 0.0 { theme::WARN } else { with_alpha(egui::Color32::WHITE, 0.7) }));
    }
    for (v, l) in [(1.0, "+1"), (0.0, "0"), (-1.0, "-1")] {
        painter.text(pos2(rect.left() + 4.0, cy - v * rect.height() * 0.46), Align2::LEFT_CENTER, l, FontId::proportional(10.0), theme::TEXT_DIM);
    }
}

fn vectorscope(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let mode = c.ui.scope_mode;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    let meter_w = 14.0;
    let scope = Rect::from_min_max(rect.min + vec2(6.0, 28.0), rect.max - vec2(meter_w + 10.0, 26.0));
    let size = scope.width().min(scope.height());
    let center = pos2(scope.center().x, if mode == 2 { scope.center().y } else { scope.top() + size * 0.9 });
    let radius = size * 0.85;
    // Safe lines
    if mode == 2 {
        painter.line_segment([center - vec2(0.0, size * 0.48), center + vec2(0.0, size * 0.48)], Stroke::new(1.0, theme::GRID_STRONG));
        painter.line_segment([center - vec2(size * 0.48, 0.0), center + vec2(size * 0.48, 0.0)], Stroke::new(1.0, theme::GRID));
    } else {
        for a in [-45.0f32, 45.0] {
            let d = egui::Vec2::angled((a - 90.0).to_radians());
            painter.line_segment([center, center + d * radius], Stroke::new(1.0, theme::GRID_STRONG));
        }
        painter.line_segment([center - vec2(radius, 0.0), center + vec2(radius, 0.0)], Stroke::new(1.0, theme::GRID));
    }
    let pts: Vec<[f32; 2]> = c.an.scope.iter().copied().collect();
    let peak = pts.iter().fold(1e-3f32, |m, p| m.max(p[0].abs()).max(p[1].abs()));
    let gain = (0.7 / peak).min(8.0);
    match mode {
        1 => {
            // Polar level: rays of averaged energy by angle
            let mut bins = [0.0f32; 36];
            for p in &pts {
                let (m, s) = ((p[0] + p[1]) * 0.5, (p[0] - p[1]) * 0.5);
                let amp = (m * m + s * s).sqrt();
                if amp < 1e-5 {
                    continue;
                }
                let ang = s.atan2(m.abs());
                let i = (((ang + std::f32::consts::FRAC_PI_2) / std::f32::consts::PI) * 35.0).round().clamp(0.0, 35.0) as usize;
                bins[i] += amp;
            }
            let max = bins.iter().fold(1e-6f32, |m, &v| m.max(v));
            for (i, &v) in bins.iter().enumerate() {
                let ang = i as f32 / 35.0 * std::f32::consts::PI - std::f32::consts::FRAC_PI_2;
                let d = egui::Vec2::angled(ang - std::f32::consts::FRAC_PI_2);
                let len = v / max * radius;
                let out = (ang.abs() > std::f32::consts::FRAC_PI_4) as u8;
                painter.line_segment([center, center + d * len], Stroke::new(2.0, if out == 1 { theme::WARN } else { theme::ACCENT }));
            }
        }
        _ => {
            let shapes: Vec<Shape> = pts
                .iter()
                .map(|p| {
                    let (l, r) = (p[0] * gain, p[1] * gain);
                    let pos: Pos2 = if mode == 2 {
                        center + vec2((l - r) * 0.5, -(l + r) * 0.5) * size * 0.5
                    } else {
                        let (m, s) = ((l + r) * 0.5, (l - r) * 0.5);
                        center + vec2(s, -m.abs()) * radius
                    };
                    Shape::circle_filled(pos, 1.0, with_alpha(theme::ACCENT, 0.45))
                })
                .collect();
            painter.extend(shapes);
        }
    }
    // Correlation bar
    let bar = Rect::from_min_max(pos2(rect.right() - meter_w - 6.0, scope.top()), pos2(rect.right() - 6.0, scope.bottom()));
    painter.rect_filled(bar, 2.0, theme::PANEL_LO);
    let cy = bar.center().y;
    let corr = c.an.correlation;
    let y = cy - corr * bar.height() * 0.5;
    painter.rect_filled(Rect::from_min_max(pos2(bar.left(), y.min(cy)), pos2(bar.right(), y.max(cy))), 1.0, if corr < 0.0 { theme::WARN } else { theme::OK });
    painter.text(pos2(bar.center().x, bar.top() - 8.0), Align2::CENTER_CENTER, "+1", FontId::proportional(9.0), theme::TEXT_DIM);
    painter.text(pos2(bar.center().x, bar.bottom() + 8.0), Align2::CENTER_CENTER, "-1", FontId::proportional(9.0), theme::TEXT_DIM);
    // Balance
    let bal = Rect::from_min_max(pos2(scope.left(), rect.bottom() - 16.0), pos2(scope.right(), rect.bottom() - 8.0));
    painter.rect_filled(bal, 2.0, theme::PANEL_LO);
    let bx = bal.center().x + c.an.balance * bal.width() * 0.5;
    painter.vline(bal.center().x, bal.y_range(), Stroke::new(1.0, theme::GRID_STRONG));
    painter.rect_filled(Rect::from_center_size(pos2(bx, bal.center().y), vec2(4.0, bal.height())), 1.0, theme::TEXT);
    painter.text(pos2(bal.left(), bal.top() - 6.0), Align2::LEFT_CENTER, "L", FontId::proportional(9.0), theme::TEXT_DIM);
    painter.text(pos2(bal.right(), bal.top() - 6.0), Align2::RIGHT_CENTER, "R", FontId::proportional(9.0), theme::TEXT_DIM);

    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.min + vec2(6.0, 4.0), vec2(rect.width() - 12.0, 22.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    row.spacing_mut().item_spacing.x = 2.0;
    for (i, name) in ["Polar", "Level", "Lissajous"].iter().enumerate() {
        if toggle(&mut row, mode == i as u8, name, theme::ACCENT).clicked() {
            c.ui.scope_mode = i as u8;
        }
    }
    let r = ui.interact(scope, ui.scope_id().with("scope_click"), Sense::click());
    if r.clicked() {
        c.an.scope.clear();
    }
}
