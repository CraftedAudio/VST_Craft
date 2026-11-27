//! The Maximizer panel.

use nice_plug::prelude::Enum;
use super::super::common;
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::dynamics::view_selector;
use super::{split, strip_ui};
use crate::modules::{MaxModeParam, SoftClipParam};
use crate::params::ModuleKind;
use crate::shared::trace;
use egui::{pos2, vec2, Align2, FontId, Rect, RichText, Stroke, Ui};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{all_values, combo, param_power, param_toggle, segmented, set, toggle, value_box, vslider, Knob};
use std::sync::atomic::Ordering;

const KIND: ModuleKind = ModuleKind::Maximizer;
const LEARN_SECONDS: f32 = 5.0;

fn mode_text(m: MaxModeParam) -> &'static str {
    match m {
        MaxModeParam::LowLatency => "The shortest look-ahead: for tracking and live use.",
        MaxModeParam::Adaptive1 => "Fast on transients, patient on steady bass: clean all-round limiting.",
        MaxModeParam::Adaptive2 => "Like Adaptive I with a quicker attack, so transients stay sharper.",
        MaxModeParam::Adaptive3 => "Release limited by a distortion estimate: the most aggressive single-band mode.",
        MaxModeParam::Spectral => "Spreads the reduction over eight bands by what makes the peaks: less pumping.",
        MaxModeParam::Multiband => "Four bands with their own timing, combined: the loudest, cleanest results.",
    }
}

fn character_text(v: f32) -> &'static str {
    match v {
        v if v < 1.0 => "Clipping",
        v if v < 3.0 => "Very fast",
        v if v < 5.0 => "Fast",
        v if v < 7.0 => "Medium",
        v if v < 9.0 => "Slow",
        _ => "Very slow",
    }
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let k = KIND.to_index();
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        let p = &c.params.maximizer;
        value_box(ui, c.setter, &p.target_lufs, 86.0).on_hover_text("Loudness Learn Input Gain aims for");
        let learning = c.shared.learn_max.load(Ordering::Relaxed);
        if toggle(ui, learning, if learning { "Learning..." } else { "Learn Input Gain" }, theme::VIOLET).on_hover_text("Plays five seconds and sets the gain for the target loudness").clicked() {
            c.shared.learn_max.store(!learning, Ordering::Relaxed);
        }
        ui.add_space(6.0);
        view_selector(ui, c, KIND, &["Reduction", "Spectrum", "Gain Trace"]);
    });
    let p = &c.params.maximizer;

    // Learn: done after a few seconds of audio
    if c.shared.learn_max.load(Ordering::Relaxed) && c.shared.learn_max_seconds.load(Ordering::Relaxed) >= LEARN_SECONDS {
        let measured = c.shared.learn_max_lufs.load(Ordering::Relaxed);
        c.shared.learn_max.store(false, Ordering::Relaxed);
        if measured > -70.0 {
            let gain = (p.gain.value() + p.target_lufs.value() - measured).clamp(0.0, 30.0);
            set(c.setter, &p.gain, gain);
            c.ui.flash(format!("Gain set to {gain:.1} dB for {:.1} LUFS", p.target_lufs.value()));
        } else {
            c.ui.flash("Learn heard no audio: start playback and try again");
        }
    }

    // Gain/Output link: one moves, the other follows the other way
    let (g, o) = (p.gain.value(), p.ceiling.value());
    let (lg, lo) = c.ui.max_link.unwrap_or((g, o));
    if p.link.value() {
        if (g - lg).abs() > 1e-4 {
            set(c.setter, &p.ceiling, (o - (g - lg)).clamp(-20.0, 0.0));
        } else if (o - lo).abs() > 1e-4 {
            set(c.setter, &p.gain, (g - (o - lo)).clamp(0.0, 30.0));
        }
    }
    c.ui.max_link = Some((p.gain.value(), p.ceiling.value()));
    // Stereo independence link
    if p.independence_link.value() && (p.independence_transient.value() - p.independence_sustain.value()).abs() > 1e-3 {
        let (lt, _) = c.ui.ind_link.unwrap_or((p.independence_transient.value(), p.independence_sustain.value()));
        if (p.independence_transient.value() - lt).abs() > 1e-4 {
            set(c.setter, &p.independence_sustain, p.independence_transient.value());
        } else {
            set(c.setter, &p.independence_transient, p.independence_sustain.value());
        }
    }
    c.ui.ind_link = Some((p.independence_transient.value(), p.independence_sustain.value()));

    let (top, controls) = split(content, 200.0);
    let meter = Rect::from_min_max(pos2(top.max.x - 90.0, top.min.y), top.max);
    let display = Rect::from_min_max(top.min, pos2(meter.min.x - 8.0, top.max.y));
    let painter = ui.painter_at(top);
    match c.ui.view[k] {
        1 => {
            let plot = Plot::new(display, 0.0, -96.0);
            plot::grid(&painter, &plot, 12.0, true);
            plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, theme::ACCENT, true);
        }
        _ => {
            painter.rect_filled(display, 4.0, theme::DISPLAY_BG);
            super::dynamics::gr_trace(&painter, display, c, trace::MAX_GR_L, theme::GOLD, 18.0);
            // Upward compression boost from the bottom
            let values: Vec<f32> = c.an.traces.iter().map(|t| t[trace::MAX_BOOST]).collect();
            let n = values.len();
            let dx = display.width() / super::super::analysis::TRACE_LEN as f32;
            let r = Rect::from_min_max(pos2(display.right() - n as f32 * dx, display.top()), display.max);
            plot::trace(&painter, r, values.into_iter(), n, 18.0, theme::OK, false);
            // The output level line
            painter.text(pos2(display.left() + 8.0, display.bottom() - 10.0), Align2::LEFT_CENTER, "Gold: gain reduction   Green: upward compression", FontId::proportional(10.0), theme::TEXT_DIM);
        }
    }
    // Reduction meters
    painter.rect_filled(meter, 4.0, theme::DISPLAY_BG);
    let red = c.shared.meters.lock().map(|m| m.max_reduction).unwrap_or_default();
    for ch in 0..2 {
        let bar = Rect::from_min_max(pos2(meter.left() + 14.0 + ch as f32 * 32.0, meter.top() + 24.0), pos2(meter.left() + 40.0 + ch as f32 * 32.0, meter.bottom() - 26.0));
        painter.rect_filled(bar, 2.0, theme::PANEL_LO);
        let t = (red[ch] / 18.0).clamp(0.0, 1.0);
        painter.rect_filled(Rect::from_min_max(bar.min, pos2(bar.right(), bar.top() + t * bar.height())), 2.0, theme::GOLD);
        painter.text(pos2(bar.center().x, meter.top() + 12.0), Align2::CENTER_CENTER, ["L", "R"][ch], FontId::proportional(10.0), theme::TEXT_DIM);
    }
    painter.text(pos2(meter.center().x, meter.bottom() - 12.0), Align2::CENTER_CENTER, format!("-{:.1} dB", red[0].max(red[1])), FontId::monospace(11.0), theme::TEXT);
    for d in [3.0, 6.0, 12.0] {
        let y = meter.top() + 24.0 + d / 18.0 * (meter.height() - 50.0);
        painter.hline((meter.left() + 10.0)..=(meter.right() - 10.0), y, Stroke::new(1.0, with_alpha(theme::GRID_STRONG, 0.6)));
    }

    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.set_width(210.0);
        ui.label(RichText::new("MODE").size(10.0).color(theme::TEXT_DIM));
        combo(ui, "max_mode", c.setter, &p.mode, 150.0);
        match p.mode.value() {
            MaxModeParam::Adaptive3 => {
                combo(ui, "max_style3", c.setter, &p.style3, 150.0);
            }
            MaxModeParam::Spectral => {
                combo(ui, "max_style4", c.setter, &p.style4, 150.0);
            }
            _ => {}
        }
        ui.label(RichText::new(mode_text(p.mode.value())).size(10.5).color(theme::TEXT_DIM));
        ui.add_space(4.0);
        param_toggle(ui, c.setter, &p.true_peak, "True Peak", theme::ACCENT).on_hover_text("Limit the peaks between samples too (what a converter will produce)");
    });
    strip.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("GAIN").size(10.0).color(theme::TEXT_DIM));
                vslider(ui, c.setter, &p.gain, vec2(50.0, 140.0), theme::ACCENT);
            });
            ui.vertical(|ui| {
                ui.label(RichText::new("OUTPUT").size(10.0).color(theme::TEXT_DIM));
                vslider(ui, c.setter, &p.ceiling, vec2(50.0, 140.0), theme::GOLD);
            });
        });
        param_toggle(ui, c.setter, &p.link, "Link", theme::TEXT_DIM).on_hover_text("Gain up, output down by the same amount: compare without the loudness difference");
    });
    strip.vertical(|ui| {
        Knob::new(&p.character, c.setter, "CHARACTER").size(54.0).color(theme::VIOLET).show(ui);
        ui.label(RichText::new(character_text(p.character.value())).size(11.0).color(theme::VIOLET));
    });
    strip.add_space(8.0);
    nucleon_kit::widgets::section(&mut strip, "UPWARD", |ui| {
        Knob::new(&p.upward, c.setter, "LIFT").size(40.0).color(theme::OK).show(ui);
    });
    nucleon_kit::widgets::section(&mut strip, "SOFT CLIP", |ui| {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.soft_clip, 20.0);
            Knob::new(&p.soft_clip_amount, c.setter, "AMOUNT").size(38.0).enabled(p.soft_clip.value()).show(ui);
        });
        segmented(ui, c.setter, &p.soft_clip_mode, &all_values::<SoftClipParam>(), theme::ACCENT);
    });
    nucleon_kit::widgets::section(&mut strip, "TRANSIENTS", |ui| {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.transient, 20.0);
            Knob::new(&p.transient_amount, c.setter, "EMPHASIS").size(38.0).enabled(p.transient.value()).show(ui);
        });
    });
    nucleon_kit::widgets::section(&mut strip, "STEREO INDEPENDENCE", |ui| {
        ui.horizontal(|ui| {
            Knob::new(&p.independence_transient, c.setter, "TRANSIENT").size(38.0).show(ui);
            Knob::new(&p.independence_sustain, c.setter, "SUSTAIN").size(38.0).show(ui);
        });
        param_toggle(ui, c.setter, &p.independence_link, "Link", theme::TEXT_DIM);
    });
}
