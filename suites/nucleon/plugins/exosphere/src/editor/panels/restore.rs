//! The Peak Restore panel: the input waveform with the threshold, the gain trace, and the
//! controls.

use super::super::common;
use super::super::Ctx;
use super::{split, strip_ui};
use crate::params::ModuleKind;
use egui::{pos2, Align2, FontId, Rect, Sense, Shape, Stroke, Ui};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{set, toggle, Knob};
use std::sync::atomic::Ordering;
use std::time::Instant;

const KIND: ModuleKind = ModuleKind::PeakRestore;

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        let learning = c.shared.learn_restore.load(Ordering::Relaxed);
        if toggle(ui, learning, if learning { "Learning..." } else { "Learn Threshold" }, theme::VIOLET).on_hover_text("Play the loudest part: the threshold goes to its highest peak").clicked() {
            if learning {
                c.shared.learn_restore.store(false, Ordering::Relaxed);
            } else {
                c.shared.restore_peak.store(0.0, Ordering::Relaxed);
                c.shared.learn_restore.store(true, Ordering::Relaxed);
                c.ui.restore_learn = Some(Instant::now());
            }
        }
    });
    let p = &c.params.restore;
    // Learn: the highest peak over a few seconds of playback
    if let Some(t) = c.ui.restore_learn {
        if t.elapsed().as_secs_f32() > 4.0 {
            c.shared.learn_restore.store(false, Ordering::Relaxed);
            c.ui.restore_learn = None;
            let peak = c.shared.restore_peak.load(Ordering::Relaxed);
            if peak > -60.0 {
                set(c.setter, &p.threshold, peak.clamp(-24.0, 0.0));
                c.ui.flash(format!("Threshold set to {peak:.1} dBFS"));
            }
        }
    }
    let (display, controls) = split(content, 140.0);
    let painter = ui.painter_at(display);
    painter.rect_filled(display, 4.0, theme::DISPLAY_BG);
    let cy = display.center().y;
    let data = &c.an.restore;
    let n = data.len();
    let max_gain = data.iter().rev().take(1000).fold(0.0f32, |m, v| m.max(v[1]));
    if n > 2 {
        let dx = display.width() / (n - 1) as f32;
        for (i, v) in data.iter().enumerate() {
            let x = display.left() + i as f32 * dx;
            let h = v[0].abs().min(1.2) * display.height() * 0.42;
            painter.vline(x, (cy - h)..=(cy + h), Stroke::new(dx.max(1.0), with_alpha(theme::ACCENT, 0.55)));
        }
        let pts: Vec<_> = data.iter().enumerate().map(|(i, v)| pos2(display.left() + i as f32 * dx, display.bottom() - (v[1] / 12.0).clamp(0.0, 1.0) * display.height() * 0.45)).collect();
        painter.add(Shape::line(pts, Stroke::new(1.5, theme::GOLD)));
    }
    // Threshold, mirrored
    let thr = 10f32.powf(p.threshold.value() / 20.0);
    for sign in [-1.0f32, 1.0] {
        let y = cy - sign * thr * display.height() * 0.42;
        painter.hline(display.x_range(), y, Stroke::new(1.5, theme::TEXT));
        let hit = Rect::from_min_max(pos2(display.left(), y - 5.0), pos2(display.right(), y + 5.0));
        let resp = ui.interact(hit, ui.scope_id().with(("unl_thr", sign as i32)), Sense::drag());
        if resp.drag_started() {
            c.setter.begin_set_parameter(&p.threshold);
        }
        if resp.dragged() {
            if let Some(pt) = resp.interact_pointer_pos() {
                let a = ((cy - pt.y).abs() / (display.height() * 0.42)).max(1e-3);
                c.setter.set_parameter(&p.threshold, (20.0 * a.log10()).clamp(-24.0, 0.0));
            }
        }
        if resp.drag_stopped() {
            c.setter.end_set_parameter(&p.threshold);
        }
    }
    painter.text(pos2(display.right() - 10.0, display.top() + 14.0), Align2::RIGHT_CENTER, format!("+{max_gain:.1} dB"), FontId::monospace(13.0), theme::GOLD);
    painter.text(pos2(display.left() + 10.0, display.top() + 14.0), Align2::LEFT_CENTER, "Input waveform, the threshold where it was limited, and the restored gain (gold)", FontId::proportional(10.5), theme::TEXT_DIM);

    let mut strip = strip_ui(ui, controls);
    Knob::new(&p.amount, c.setter, "AMOUNT").size(56.0).color(theme::GOLD).show(&mut strip).on_hover_text("100 %: restore what was lost; above: exaggerate");
    Knob::new(&p.threshold, c.setter, "THRESHOLD").size(56.0).show(&mut strip);
    Knob::new(&p.input, c.setter, "INPUT").size(56.0).bipolar().show(&mut strip);
    Knob::new(&p.output, c.setter, "OUTPUT").size(56.0).bipolar().show(&mut strip);
    super::note(&mut strip, "Set the threshold where the source was limited (or use Learn), then raise Amount. The output can exceed 0 dBFS: follow with a limiter.");
}
