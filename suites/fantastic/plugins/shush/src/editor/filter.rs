//! The side chain filter: high-pass and low-pass handles over a live spectrum of the trigger.

use crate::params::{ShushParams, FILTER_MAX, FILTER_MIN};
use egui::{pos2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui};
use craft_dsp::units;
use craft_gui::spectrum::Analyzer;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::set_param;
use nice_plug::prelude::*;

const HANDLE_HIT: f32 = 8.0;
/// Spectrum floor in dB.
const FLOOR: f32 = -90.0;

fn x_of(rect: Rect, f: f32) -> f32 {
    let t = (f / FILTER_MIN).ln() / (FILTER_MAX / FILTER_MIN).ln();
    rect.left() + t * rect.width()
}

fn freq_of(rect: Rect, x: f32) -> f32 {
    let t = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    FILTER_MIN * (FILTER_MAX / FILTER_MIN).powf(t)
}

pub fn show(ui: &mut Ui, rect: Rect, setter: &ParamSetter, params: &ShushParams, analyzer: &Analyzer, sample_rate: f32) {
    let response = ui.interact(rect, ui.scope_id().with("sc_filter"), Sense::click_and_drag());
    let hp = params.hp_freq.value();
    let lp = params.lp_freq.value().max(hp);
    let (x_hp, x_lp) = (x_of(rect, hp), x_of(rect, lp));
    let grab_id = ui.scope_id().with("sc_filter_grab");

    // Which handle the pointer is on: 0 = high pass, 1 = low pass
    let nearest = |x: f32| -> Option<usize> {
        let (d_hp, d_lp) = ((x - x_hp).abs(), (x - x_lp).abs());
        if d_hp.min(d_lp) > HANDLE_HIT {
            None
        } else if d_hp <= d_lp {
            Some(0)
        } else {
            Some(1)
        }
    };
    let hovered = response.hover_pos().and_then(|p| nearest(p.x));
    let param = |h: usize| if h == 0 { &params.hp_freq } else { &params.lp_freq };

    if response.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).map(|p| p.x);
        if let Some(h) = origin.and_then(nearest) {
            setter.begin_set_parameter(param(h));
            ui.data_mut(|d| d.insert_temp(grab_id, h));
        }
    }
    if let (Some(h), Some(p)) = (ui.data(|d| d.get_temp::<usize>(grab_id)), response.interact_pointer_pos()) {
        if response.dragged() {
            let f = freq_of(rect, p.x);
            let f = if h == 0 { f.min(lp) } else { f.max(hp) };
            setter.set_parameter(param(h), f);
        }
    }
    if response.drag_stopped() {
        if let Some(h) = ui.data_mut(|d| d.remove_temp::<usize>(grab_id)) {
            setter.end_set_parameter(param(h));
        }
    }
    if response.clicked() && ui.input(|i| i.modifiers.command) {
        if let Some(h) = hovered {
            set_param(setter, param(h), param(h).default_plain_value());
        }
    }
    if let Some(h) = hovered {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.0 {
            let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
            let f = (param(h).value() * 2f32.powf(scroll * fine * 0.002)).clamp(FILTER_MIN, FILTER_MAX);
            set_param(setter, param(h), if h == 0 { f.min(lp) } else { f.max(hp) });
        }
    }

    // Painting
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    for f in [2000.0, 3000.0, 5000.0, 7000.0, 10_000.0, 15_000.0, 20_000.0] {
        let x = x_of(rect, f);
        painter.vline(x, rect.y_range(), Stroke::new(1.0, theme::GRID));
        painter.text(
            pos2(x + 2.0, rect.bottom() - 2.0),
            Align2::LEFT_BOTTOM,
            format!("{}k", f / 1000.0),
            FontId::proportional(9.0),
            theme::TEXT_DIM,
        );
    }

    // Spectrum of the (filtered) trigger signal: strong frequencies light up
    if analyzer.active {
        let columns = (rect.width() / 2.0) as usize;
        for k in 0..columns {
            let x0 = rect.left() + k as f32 * 2.0;
            let f0 = freq_of(rect, x0) as f64;
            let f1 = freq_of(rect, x0 + 2.0) as f64;
            let db = analyzer.level_at(f0, f1, sample_rate);
            let t = ((db - FLOOR) / -FLOOR).clamp(0.0, 1.0);
            if t <= 0.0 {
                continue;
            }
            let top = rect.bottom() - t * (rect.height() - 14.0);
            let color = with_alpha(theme::ACCENT, 0.15 + 0.75 * t * t);
            painter.rect_filled(Rect::from_min_max(pos2(x0, top), pos2(x0 + 1.5, rect.bottom())), 0.0, color);
        }
    }

    // Outside the trigger range is dimmed
    let dim = with_alpha(Color32::BLACK, 0.55);
    painter.rect_filled(Rect::from_min_max(rect.min, pos2(x_hp, rect.bottom())), CornerRadius::ZERO, dim);
    painter.rect_filled(Rect::from_min_max(pos2(x_lp, rect.top()), rect.max), CornerRadius::ZERO, dim);
    for (h, x, f) in [(0, x_hp, hp), (1, x_lp, lp)] {
        let hot = hovered == Some(h) || ui.data(|d| d.get_temp::<usize>(grab_id)) == Some(h);
        painter.vline(x, rect.y_range(), Stroke::new(if hot { 2.5 } else { 1.5 }, theme::ACCENT));
        let label = if h == 1 && f >= FILTER_MAX * 0.99 { "LP off".to_string() } else { units::format_freq(f as f64) };
        let align = if h == 0 { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
        let dx = if h == 0 { 4.0 } else { -4.0 };
        painter.text(pos2(x + dx, rect.top() + 3.0), align, label, FontId::proportional(10.5), theme::TEXT);
    }
    response.on_hover_text("Drag the lines to set the trigger range (wheel adjusts, Ctrl+click resets)");
}
