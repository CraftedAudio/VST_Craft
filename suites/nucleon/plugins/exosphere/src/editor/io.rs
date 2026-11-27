//! The I/O panel: input and output meters with gains, loudness readouts, bypass, gain match,
//! mono and swap, and the Reference, Codec and Dither sections.

use super::{Ctx, Overlay};
use craft_gui::meter::Ballistics;
use egui::{pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{icon, param_power, param_toggle, toggle, value_box};
use std::sync::atomic::Ordering;

pub const METER_TYPES: [&str; 8] = ["Peak", "RMS", "Peak + RMS", "K-20", "K-14", "Momentary", "Short Term", "Integrated"];
pub const METER_SCALES: [&str; 2] = ["dB (linear)", "dB (non-linear)"];

#[derive(Default)]
pub struct Meters {
    pub input: [Ballistics; 2],
    pub output: [Ballistics; 2],
    pub in_rms: [f32; 2],
    pub out_rms: [f32; 2],
}

fn db(x: f32) -> f32 {
    20.0 * (x.abs() + 1e-9).log10()
}

/// Maps a level to a 0..1 meter position.
pub fn meter_pos(level_db: f32, scale: u8, range: f32) -> f32 {
    if scale == 1 {
        // Non-linear: more room near the top
        let t = ((level_db + range) / range).clamp(0.0, 1.0);
        t.sqrt()
    } else {
        ((level_db + range) / range).clamp(0.0, 1.0)
    }
}

fn bar(painter: &egui::Painter, r: Rect, level: f32, hold: f32, rms: Option<f32>, scale: u8, range: f32) {
    painter.rect_filled(r, 2.0, theme::DISPLAY_BG);
    let y = |d: f32| r.bottom() - meter_pos(d, scale, range) * r.height();
    let top = y(level);
    // Gradient-ish: cyan below -6, gold to 0, red over
    let segs: [(f32, f32, Color32); 3] = [(-200.0, -6.0, theme::ACCENT), (-6.0, 0.0, theme::GOLD), (0.0, 20.0, theme::WARN)];
    for (lo, hi, col) in segs {
        if level > lo {
            let a = y(hi.min(level));
            let b = y(lo);
            if b > a {
                painter.rect_filled(Rect::from_min_max(pos2(r.left(), a.max(top)), pos2(r.right(), b.min(r.bottom()))), 1.0, with_alpha(col, if rms.is_some() { 0.45 } else { 0.8 }));
            }
        }
    }
    if let Some(rms) = rms {
        let t = y(rms);
        painter.rect_filled(Rect::from_min_max(pos2(r.left(), t), r.max), 1.0, with_alpha(theme::ACCENT, 0.85));
    }
    painter.hline(r.x_range(), y(hold), Stroke::new(1.5, theme::TEXT));
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, theme::PANEL_LO);
    painter.vline(rect.left() + 0.5, rect.y_range(), Stroke::new(1.0, theme::GRID_STRONG));
    let s = c.shared;
    let dt = c.ui.dt;
    let view = &c.view;
    let mt = view.meter_type.min(7);
    let ms_source = view.meter_source_ms;

    // Update meter ballistics
    for side in 0..2 {
        let m = if side == 0 { &s.input } else { &s.output };
        let meters = if side == 0 { &mut c.ui.meters.input } else { &mut c.ui.meters.output };
        for ch in 0..2 {
            // Sample peaks, or true peaks when the options ask for them
            let sample = m.peak[ch].swap(0.0, Ordering::Relaxed);
            let tp = m.true_peak[ch].swap(0.0, Ordering::Relaxed);
            let v = if ms_source { m.mid_side[ch].swap(0.0, Ordering::Relaxed) } else if view.true_peak_meters { tp.max(sample) } else { sample };
            meters[ch].update(db(v), dt);
        }
    }
    for ch in 0..2 {
        c.ui.meters.in_rms[ch] = 10.0 * (s.input.mean_square[ch].load(Ordering::Relaxed) + 1e-20).log10();
        c.ui.meters.out_rms[ch] = 10.0 * (s.output.mean_square[ch].load(Ordering::Relaxed) + 1e-20).log10();
    }

    let inner = rect.shrink2(vec2(10.0, 8.0));
    let mut col = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Center)));
    let ui = &mut col;

    ui.horizontal(|ui| {
        ui.label(RichText::new("INPUT").size(10.0).color(theme::TEXT_DIM));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new("OUTPUT").size(10.0).color(theme::TEXT_DIM));
            if icon(ui, "I/O", c.ui.overlay == Overlay::MeterOptions, theme::ACCENT, 26.0).on_hover_text("Meter options").clicked() {
                c.ui.overlay = if c.ui.overlay == Overlay::MeterOptions { Overlay::None } else { Overlay::MeterOptions };
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(METER_TYPES[mt as usize]).size(9.5).color(theme::TEXT_FAINT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let lat = s.latency.load(Ordering::Relaxed);
            ui.label(RichText::new(format!("{:.1} ms", lat as f32 / c.sr * 1000.0)).size(9.5).color(theme::TEXT_FAINT)).on_hover_text("Latency of the current chain");
        });
    });

    // Meter area
    let meter_h = (inner.height() - 420.0).clamp(140.0, 420.0);
    let (area, _) = ui.allocate_exact_size(vec2(inner.width(), meter_h + 20.0), Sense::hover());
    let range = view.meter_range.clamp(24.0, 120.0);
    let loud = mt >= 5;
    let kofs = match mt {
        3 => 20.0,
        4 => 14.0,
        _ => 0.0,
    };
    let groups = [(area.left(), true), (area.center().x + 8.0, false)];
    for (x0, is_in) in groups {
        let m = if is_in { &s.input } else { &s.output };
        let b = if is_in { c.ui.meters.input } else { c.ui.meters.output };
        let rms = if is_in { c.ui.meters.in_rms } else { c.ui.meters.out_rms };
        let w = (area.width() / 2.0 - 30.0) / 2.0;
        // Readout
        let read = Rect::from_min_size(pos2(x0, area.top()), vec2(w * 2.0 + 2.0, 16.0));
        let clipped = m.clipped.load(Ordering::Relaxed);
        let value = if loud {
            match mt {
                5 => m.momentary.load(Ordering::Relaxed),
                6 => m.short_term.load(Ordering::Relaxed),
                _ => m.integrated.load(Ordering::Relaxed),
            }
        } else {
            b[0].max.max(b[1].max)
        };
        let resp = ui.interact(read, ui.scope_id().with(("readout", is_in)), Sense::click());
        painter.rect_filled(read, 2.0, if clipped { with_alpha(theme::WARN, 0.4) } else { theme::DISPLAY_BG });
        painter.text(read.center(), Align2::CENTER_CENTER, if value < -99.0 { "-inf".to_string() } else { format!("{value:.1}") }, FontId::monospace(10.5), if clipped { theme::WARN } else { theme::TEXT });
        if resp.on_hover_text("Click to reset").clicked() {
            m.clipped.store(false, Ordering::Relaxed);
            let bs = if is_in { &mut c.ui.meters.input } else { &mut c.ui.meters.output };
            bs.iter_mut().for_each(Ballistics::reset_max);
            s.reset_loudness.store(true, Ordering::Relaxed);
        }
        let bars_top = area.top() + 20.0;
        if loud {
            let v = value;
            let r = Rect::from_min_max(pos2(x0, bars_top), pos2(x0 + w * 2.0 + 2.0, area.bottom()));
            // Loudness scale -45 .. -5 LUFS
            let t = ((v + 45.0) / 40.0).clamp(0.0, 1.0);
            painter.rect_filled(r, 2.0, theme::DISPLAY_BG);
            painter.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - t * r.height()), r.max), 2.0, with_alpha(theme::VIOLET, 0.7));
        } else {
            for ch in 0..2 {
                let r = Rect::from_min_max(pos2(x0 + ch as f32 * (w + 2.0), bars_top), pos2(x0 + ch as f32 * (w + 2.0) + w, area.bottom()));
                let r_db = rms[ch] + 3.01 + kofs;
                let (level, rms_bar) = match mt {
                    0 => (b[ch].level, None),
                    1 => (r_db - kofs, None),
                    2 => (b[ch].level, Some(r_db)),
                    _ => (b[ch].level + kofs, Some(r_db)),
                };
                bar(&painter, r, level, b[ch].hold + kofs, rms_bar, view.meter_scale, range);
            }
        }
        // Scale ticks between the groups
        if is_in && !loud {
            let sx = area.center().x - 4.0;
            let mut d = 0.0;
            while d >= -range {
                let y = area.bottom() - meter_pos(d, view.meter_scale, range) * (area.bottom() - bars_top);
                painter.text(pos2(sx, y), Align2::CENTER_CENTER, format!("{}", d as i32), FontId::proportional(8.5), theme::TEXT_FAINT.gamma_multiply(1.6));
                d -= if range > 60.0 { 12.0 } else { 6.0 };
            }
        }
    }

    // Gains
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let w = (inner.width() - 30.0) / 4.0;
        value_box(ui, c.setter, &c.params.input_l, w);
        if c.params.input_link.value() {
            ui.add_space(w + 2.0);
        } else {
            value_box(ui, c.setter, &c.params.input_r, w);
        }
        value_box(ui, c.setter, &c.params.output_l, w);
        if !c.params.output_link.value() {
            value_box(ui, c.setter, &c.params.output_r, w);
        }
    });
    ui.horizontal(|ui| {
        param_toggle(ui, c.setter, &c.params.input_link, "Link In", theme::ACCENT);
        param_toggle(ui, c.setter, &c.params.output_link, "Link Out", theme::ACCENT);
    });

    // Loudness readouts of the output
    ui.add_space(4.0);
    egui::Frame::new().fill(theme::DISPLAY_BG).corner_radius(4).inner_margin(6).show(ui, |ui| {
        ui.set_width(inner.width() - 12.0);
        let o = &s.output;
        let row = |ui: &mut Ui, k: &str, v: f32, unit: &str| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(k).size(10.0).color(theme::TEXT_DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(if v < -99.0 { "-inf".to_string() } else { format!("{v:.1} {unit}") }).size(10.5).monospace().color(theme::TEXT));
                });
            });
        };
        row(ui, "Momentary", o.momentary.load(Ordering::Relaxed), "LUFS");
        row(ui, "Short Term", o.short_term.load(Ordering::Relaxed), "LUFS");
        row(ui, "Integrated", o.integrated.load(Ordering::Relaxed), "LUFS");
        row(ui, "Range", o.range.load(Ordering::Relaxed), "LU");
        let tp = c.ui.meters.output[0].max.max(c.ui.meters.output[1].max);
        row(ui, "Peak", tp, "dBFS");
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        param_toggle(ui, c.setter, &c.params.bypass, "Bypass", theme::WARN);
        let gm = s.gain_match_db.load(Ordering::Relaxed);
        let label = if c.params.gain_match.value() { format!("Match {gm:+.1}") } else { "Gain Match".into() };
        param_toggle(ui, c.setter, &c.params.gain_match, &label, theme::ACCENT).on_hover_text("Holds the output at the input's loudness, so you hear the processing, not the level");
    });
    ui.horizontal(|ui| {
        param_toggle(ui, c.setter, &c.params.mono, "Mono", theme::GOLD);
        param_toggle(ui, c.setter, &c.params.swap, "Swap L/R", theme::GOLD);
    });
    ui.add_space(6.0);
    for (power, name, overlay) in [(&c.params.reference_on, "Reference", Overlay::Reference), (&c.params.codec_on, "Codec", Overlay::Codec), (&c.params.dither_on, "Dither", Overlay::Dither)] {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, power, 22.0);
            let open = c.ui.overlay == overlay;
            let color: Color32 = if power.value() { theme::ACCENT } else { theme::TEXT_DIM };
            let r = toggle(ui, open, name, color);
            if r.clicked() {
                c.ui.overlay = if open { Overlay::None } else { overlay };
            }
        });
    }
}
