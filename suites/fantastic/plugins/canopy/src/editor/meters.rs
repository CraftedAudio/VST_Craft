//! Gain reduction, output level and loudness meters.

use super::display::{level_y, scale_label, scale_steps};
use super::UiState;
use crate::params::{CanopyParams, DisplaySettings, MeterScale, TimeScale};
use crate::shared::Shared;
use egui::{pos2, vec2, Align2, Color32, ComboBox, FontId, Rect, RichText, Stroke, Ui};
use craft_gui::meter::{self, Ballistics};
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::toggle_button;
use std::sync::atomic::Ordering;

pub const LOUDNESS_WIDTH: f32 = 150.0;

pub fn update(shared: &Shared, st: &mut UiState, dt: f32) {
    if shared.reset_meters.swap(false, Ordering::Relaxed) {
        st.output.iter_mut().for_each(Ballistics::reset_max);
        st.gain.reset_max();
    }
    for c in 0..2 {
        let o = shared.output_peak[c].swap(0.0, Ordering::Relaxed);
        st.output[c].update(20.0 * (o + 1e-9).log10(), dt);
    }
    let g = shared.gain_change.swap(0.0, Ordering::Relaxed);
    st.gain.update(-g, dt);
    st.gain.level = st.gain.level.max(0.0);
    st.gain.hold = st.gain.hold.max(0.0);
}

fn readout_color(db: f32, ceiling_db: f32, true_peak: bool) -> Color32 {
    if db > 0.0 {
        theme::WARN
    } else if db > ceiling_db + 0.05 {
        theme::ACCENT
    } else if true_peak {
        theme::OK
    } else {
        theme::TEXT
    }
}

pub fn draw(ui: &mut Ui, rect: Rect, params: &CanopyParams, shared: &Shared, st: &mut UiState, d: &DisplaySettings) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::BG);
    let scale = d.meter_scale;
    let channels = if shared.is_stereo() { 2 } else { 1 };
    let top = rect.top() + 18.0;
    let bottom = rect.bottom() - 16.0;
    let loudness_w = if scale == MeterScale::Loudness { LOUDNESS_WIDTH } else { 0.0 };

    // Gain reduction meter
    let gr_rect = Rect::from_min_max(pos2(rect.left() + 4.0, top), pos2(rect.left() + 22.0, bottom));
    meter::draw_gain_reduction(&painter, gr_rect, scale.range_db(), &st.gain);
    let gr_readout = Rect::from_min_size(pos2(gr_rect.left() - 4.0, rect.top()), vec2(28.0, 16.0));
    if meter::readout(ui, gr_readout, -st.gain.max, "gr_max") {
        st.gain.reset_max();
    }

    // Output meter with scale labels
    let out_rect = Rect::from_min_max(pos2(gr_rect.right() + 6.0, top), pos2(rect.right() - loudness_w - 26.0, bottom));
    let momentary = shared.loudness.momentary.load(Ordering::Relaxed);
    let meter_scale = meter::MeterScale {
        top_db: 0.0,
        range_db: scale.range_db(),
    };
    meter::draw_level(&painter, out_rect, meter_scale, &st.output[..channels], &[momentary, momentary][..channels]);
    for db in scale_steps(scale) {
        let y = level_y(scale, out_rect, db);
        painter.text(
            pos2(out_rect.right() + 3.0, y),
            Align2::LEFT_CENTER,
            scale_label(scale, db),
            FontId::proportional(9.0),
            theme::TEXT_DIM,
        );
    }
    let max = st.output[..channels].iter().fold(-150.0f32, |m, b| m.max(b.max));
    let readout_rect = Rect::from_min_size(pos2(out_rect.left(), rect.top()), vec2(out_rect.width(), 16.0));
    let color = readout_color(max, params.output.value(), d.true_peak_metering);
    let response = ui.interact(readout_rect, ui.scope_id().with("out_max"), egui::Sense::click());
    painter.text(
        readout_rect.center(),
        Align2::CENTER_CENTER,
        if max < -99.0 { "-inf".to_string() } else { format!("{max:.1}") },
        FontId::proportional(10.5),
        color,
    );
    if response
        .on_hover_text(if d.true_peak_metering { "True peak (click to reset)" } else { "Sample peak (click to reset)" })
        .clicked()
    {
        st.output.iter_mut().for_each(Ballistics::reset_max);
    }
    painter.text(
        pos2(gr_rect.center().x, bottom + 8.0),
        Align2::CENTER_CENTER,
        "GR",
        FontId::proportional(9.5),
        theme::TEXT_DIM,
    );
    painter.text(
        pos2(out_rect.center().x, bottom + 8.0),
        Align2::CENTER_CENTER,
        if d.true_peak_metering { "OUT (TP)" } else { "OUT" },
        FontId::proportional(9.5),
        theme::TEXT_DIM,
    );

    if scale == MeterScale::Loudness {
        let lr = Rect::from_min_max(pos2(rect.right() - loudness_w, rect.top()), rect.max);
        loudness_panel(ui, lr, shared, d, params);
    }
}

fn loudness_panel(ui: &mut Ui, rect: Rect, shared: &Shared, d: &DisplaySettings, params: &CanopyParams) {
    let l = &shared.loudness;
    let values = [
        (TimeScale::Momentary, "M", l.momentary.load(Ordering::Relaxed)),
        (TimeScale::ShortTerm, "S", l.short_term.load(Ordering::Relaxed)),
        (TimeScale::Integrated, "I", l.integrated.load(Ordering::Relaxed)),
    ];
    let above = if d.loudness_wide { 18.0 } else { 9.0 };
    let below = if d.loudness_wide { 36.0 } else { 18.0 };
    let (lo, hi) = (d.loudness_target - below, d.loudness_target + above);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::PANEL);

    let bars_rect = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top() + 42.0), pos2(rect.right() - 30.0, rect.bottom() - 112.0));
    let y = |v: f32| bars_rect.bottom() - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * bars_rect.height();

    // The chosen time scale gets the wide bar
    let main = values.iter().find(|v| v.0 == d.time_scale).copied().unwrap_or(values[1]);
    let small: Vec<_> = values.iter().filter(|v| v.0 != d.time_scale).copied().collect();
    let main_rect = Rect::from_min_max(bars_rect.min, pos2(bars_rect.left() + bars_rect.width() * 0.6, bars_rect.bottom()));
    let bar = |r: Rect, v: f32, label: &str| {
        painter.rect_filled(r, 2.0, theme::DISPLAY_BG);
        if v > lo {
            let color = if v > d.loudness_target + 1.0 {
                theme::ACCENT
            } else if v > d.loudness_target - 1.0 {
                theme::OK
            } else {
                Color32::from_rgb(0x4f, 0x8c, 0xd8)
            };
            painter.rect_filled(Rect::from_min_max(pos2(r.left(), y(v)), r.max), 2.0, with_alpha(color, 0.85));
        }
        painter.text(pos2(r.center().x, r.bottom() + 8.0), Align2::CENTER_CENTER, label, FontId::proportional(9.5), theme::TEXT_DIM);
    };
    bar(main_rect, main.2, main.1);
    let sw = (bars_rect.width() * 0.4 - 6.0) / 2.0;
    for (k, s) in small.iter().enumerate() {
        let x0 = main_rect.right() + 4.0 + k as f32 * (sw + 2.0);
        bar(Rect::from_min_max(pos2(x0, bars_rect.top()), pos2(x0 + sw, bars_rect.bottom())), s.2, s.1);
    }
    // Target line and scale
    painter.hline(bars_rect.x_range(), y(d.loudness_target), Stroke::new(1.5, theme::TEXT));
    let mut v = hi;
    while v >= lo - 0.01 {
        painter.text(
            pos2(bars_rect.right() + 3.0, y(v)),
            Align2::LEFT_CENTER,
            format!("{v:.0}"),
            FontId::proportional(9.0),
            theme::TEXT_DIM,
        );
        v -= if d.loudness_wide { 9.0 } else { 3.0 };
    }

    // Readouts
    let fmt = |v: f32| if v < -99.0 { "-inf".to_string() } else { format!("{v:.1}") };
    painter.text(pos2(rect.center().x, rect.top() + 6.0), Align2::CENTER_TOP, format!("{} LUFS", fmt(main.2)), FontId::proportional(14.0), theme::TEXT);
    let max_label = match d.time_scale {
        TimeScale::Momentary => format!("Max M {}", fmt(l.max_momentary.load(Ordering::Relaxed))),
        _ => format!("Max S {}", fmt(l.max_short_term.load(Ordering::Relaxed))),
    };
    painter.text(pos2(rect.center().x, rect.top() + 22.0), Align2::CENTER_TOP, max_label, FontId::proportional(9.5), theme::TEXT_DIM);

    let mut controls = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left() + 6.0, rect.bottom() - 98.0), rect.max - vec2(4.0, 2.0))));
    controls.spacing_mut().item_spacing.y = 3.0;
    if d.time_scale == TimeScale::Integrated {
        controls.label(RichText::new(format!("LRA {:.1} LU", l.range.load(Ordering::Relaxed))).size(10.5));
    }
    let mut nd = *d;
    controls.horizontal(|ui| {
        ComboBox::from_id_salt("time_scale")
            .width(64.0)
            .selected_text(match nd.time_scale {
                TimeScale::Momentary => "Momentary",
                TimeScale::ShortTerm => "Short Term",
                TimeScale::Integrated => "Integrated",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut nd.time_scale, TimeScale::Momentary, "Momentary");
                ui.selectable_value(&mut nd.time_scale, TimeScale::ShortTerm, "Short Term");
                ui.selectable_value(&mut nd.time_scale, TimeScale::Integrated, "Integrated");
            });
    });
    controls.horizontal(|ui| {
        ComboBox::from_id_salt("target")
            .width(72.0)
            .selected_text(format!("{} LUFS", nd.loudness_target))
            .show_ui(ui, |ui| {
                for (t, name) in [(-9.0, "-9 (CD)"), (-14.0, "-14 (Streaming)"), (-16.0, "-16 (Podcast)"), (-23.0, "-23 (EBU R128)"), (-24.0, "-24 (ATSC A/85)")] {
                    ui.selectable_value(&mut nd.loudness_target, t, name);
                }
            })
            .response
            .on_hover_text("Loudness target");
        if toggle_button(ui, nd.loudness_wide, "+18", theme::ACTIVE).on_hover_text("Scale: +18 LU above target (else +9)").clicked() {
            nd.loudness_wide = !nd.loudness_wide;
        }
    });
    controls.horizontal(|ui| {
        let paused = shared.pause_loudness.load(Ordering::Relaxed);
        if toggle_button(ui, paused, if paused { "Resume" } else { "Pause" }, theme::ACCENT).clicked() {
            shared.pause_loudness.store(!paused, Ordering::Relaxed);
        }
        if toggle_button(ui, false, "Reset", theme::WARN).on_hover_text("Reset loudness and peak readings").clicked() {
            shared.reset_loudness.store(true, Ordering::Relaxed);
        }
    });
    let mut auto = shared.auto_reset.load(Ordering::Relaxed);
    if controls.checkbox(&mut auto, RichText::new("Auto-reset on play").size(10.0)).changed() {
        shared.auto_reset.store(auto, Ordering::Relaxed);
    }
    if nd != *d {
        if let Ok(mut s) = params.display.write() {
            *s = nd;
        }
    }
}
