//! Panels of the Retro modules: compressor, passive EQ, limiter and tape.

use super::super::common::{self, lane_color};
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::dynamics::{gr_trace, view_selector};
use super::{split, strip_ui};
use nice_plug::prelude::Enum;
use crate::modules::{CompCharacterParam, LimCharacterParam, TapeSpeedParam};
use crate::params::ModuleKind;
use crate::shared::trace;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{all_values, combo, param_icon, param_power, param_toggle, segmented, set, Knob};

const AMBER: Color32 = Color32::from_rgb(0xe8, 0xa8, 0x4a);

/// A vertical threshold meter: input level, gain reduction and the threshold (draggable).
fn threshold_meter(ui: &mut Ui, c: &Ctx, p: &nice_plug::prelude::FloatParam, input_db: f32, reduction_db: f32, id: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(46.0, 120.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 3.0, theme::DISPLAY_BG);
    let y = |db: f32| r.bottom() - ((db + 48.0) / 48.0).clamp(0.0, 1.0) * r.height();
    painter.rect_filled(Rect::from_min_max(pos2(r.left() + 4.0, y(input_db)), pos2(r.left() + 16.0, r.bottom())), 1.0, with_alpha(theme::TEXT_DIM, 0.7));
    let t = (reduction_db / 24.0).clamp(0.0, 1.0);
    painter.rect_filled(Rect::from_min_max(pos2(r.left() + 20.0, r.top()), pos2(r.left() + 30.0, r.top() + t * r.height())), 1.0, AMBER);
    painter.hline((r.left() + 2.0)..=(r.right() - 2.0), y(p.value()), Stroke::new(2.0, theme::TEXT));
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click_and_drag());
    nucleon_kit::widgets::drag_param(ui, &resp, c.setter, p, r.height(), false);
    ui.painter().text(pos2(r.center().x, r.bottom() + 8.0), Align2::CENTER_CENTER, format!("-{reduction_db:.1}"), FontId::monospace(10.0), AMBER);
}

pub fn compressor(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::RetroCompressor;
    let k = kind.to_index();
    let content = common::header(ui, rect, c, kind, |ui, c| {
        view_selector(ui, c, kind, &["Gain Trace", "Detector Filter"]);
    });
    let p = &c.params.retro_comp;
    let lane = common::lane(c, kind);
    let meters = c.shared.meters.lock().map(|m| m.retro_comp).unwrap_or_default();
    let (display, controls) = split(content, 170.0);
    if c.ui.view[k] == 1 {
        let plot = Plot::new(display, 12.0, -12.0);
        let painter = ui.painter_at(display);
        plot::grid(&painter, &plot, 3.0, true);
        plot::spectrum(&painter, &plot, &c.an.input, &c.an.input.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.4), true);
        let mut sos = craft_dsp::filter::Sos::identity();
        p.settings().filter.design(c.sr, &mut sos);
        let sr = c.sr as f64;
        plot::curve(&painter, &plot, |f| (20.0 * sos.magnitude(f, sr).max(1e-9).log10()) as f32, AMBER, 2.0);
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(display.min + vec2(8.0, 6.0), vec2(display.width() - 16.0, 26.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        param_icon(&mut row, c.setter, &p.filter_solo, "S", theme::SOLO, 22.0).on_hover_text("Hear what drives the compressor");
        row.label(RichText::new("The compressor's detector hears the signal through this filter").size(10.5).color(theme::TEXT_DIM));
    } else {
        let painter = ui.painter_at(display);
        painter.rect_filled(display, 4.0, theme::DISPLAY_BG);
        gr_trace(&painter, display, c, trace::RETRO_COMP, AMBER, 24.0);
    }
    let lp = &p.lanes[lane];
    let col = lane_color(lane);
    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.label(RichText::new("MODE").size(10.0).color(theme::TEXT_DIM));
        segmented(ui, c.setter, &lp.character, &all_values::<CompCharacterParam>(), AMBER);
        param_toggle(ui, c.setter, &lp.auto_gain, "Auto Gain", col);
    });
    threshold_meter(&mut strip, c, &lp.threshold, meters[lane].input_db, meters[lane].reduction_db, "vcm_thr");
    Knob::new(&lp.ratio, c.setter, "RATIO").size(48.0).color(AMBER).show(&mut strip);
    Knob::new(&lp.attack, c.setter, "ATTACK").size(48.0).color(AMBER).show(&mut strip);
    Knob::new(&lp.release, c.setter, "RELEASE").size(48.0).color(AMBER).show(&mut strip);
    Knob::new(&lp.gain, c.setter, "GAIN").size(48.0).color(AMBER).bipolar().show(&mut strip);
    strip.add_space(8.0);
    nucleon_kit::widgets::section(&mut strip, "DETECTOR FILTER", |ui| {
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.hp_on, 18.0);
            ui.label(RichText::new("High-pass").size(10.5));
            nucleon_kit::widgets::value_box(ui, c.setter, &p.hp_freq, 70.0);
        });
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.bell_on, 18.0);
            ui.label(RichText::new("Bell").size(10.5));
            nucleon_kit::widgets::value_box(ui, c.setter, &p.bell_freq, 64.0);
            nucleon_kit::widgets::value_box(ui, c.setter, &p.bell_gain, 64.0);
        });
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &p.shelf_on, 18.0);
            ui.label(RichText::new("Shelf").size(10.5));
            nucleon_kit::widgets::value_box(ui, c.setter, &p.shelf_freq, 64.0);
            nucleon_kit::widgets::value_box(ui, c.setter, &p.shelf_gain, 64.0);
        });
    });
}

pub fn eq(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::RetroEq;
    let content = common::header(ui, rect, c, kind, |_, _| {});
    let p = &c.params.retro_eq;
    let lane = common::lane(c, kind);
    let (display, controls) = split(content, 240.0);
    let plot = Plot::new(display, 18.0, -18.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 6.0, true);
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.4), true);
    let mut sos = craft_dsp::filter::Sos::identity();
    let sr = c.sr as f64;
    let two = c.params.lanes(kind).is_some_and(|l| l.mode_for(kind) != nucleon_dsp::channels::ChannelMode::Stereo);
    for l in 0..if two { 2 } else { 1 } {
        nucleon_dsp::retro::retro_eq_design(&p.lane(l), c.sr, &mut sos);
        let s = sos;
        plot::curve(&painter, &plot, |f| (20.0 * s.magnitude(f, sr).max(1e-9).log10()) as f32, if l == lane { Color32::WHITE } else { with_alpha(lane_color(l), 0.5) }, if l == lane { 2.2 } else { 1.2 });
    }
    // A faceplate: the program section above, the mid section below
    let lp = &p.lanes[lane];
    painter.rect_filled(controls, 6.0, Color32::from_rgb(0x1c, 0x24, 0x30));
    let mut col_ui = ui.new_child(egui::UiBuilder::new().max_rect(controls.shrink2(vec2(14.0, 8.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    let ui = &mut col_ui;
    ui.label(RichText::new("PROGRAM").size(10.0).strong().color(AMBER));
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new("LOW FREQ").size(9.5).color(theme::TEXT_DIM));
            combo(ui, ("veq_lowf", lane), c.setter, &lp.low_freq, 74.0);
        });
        Knob::new(&lp.low_boost, c.setter, "BOOST").size(40.0).color(AMBER).show(ui);
        Knob::new(&lp.low_cut, c.setter, "ATTEN").size(40.0).color(AMBER).show(ui);
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("HIGH FREQ").size(9.5).color(theme::TEXT_DIM));
            combo(ui, ("veq_hbf", lane), c.setter, &lp.high_boost_freq, 74.0);
        });
        Knob::new(&lp.high_boost, c.setter, "BOOST").size(40.0).color(AMBER).show(ui);
        Knob::new(&lp.high_bandwidth, c.setter, "BANDWIDTH").size(40.0).color(AMBER).show(ui);
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("ATTEN SEL").size(9.5).color(theme::TEXT_DIM));
            combo(ui, ("veq_hcf", lane), c.setter, &lp.high_cut_freq, 74.0);
        });
        Knob::new(&lp.high_cut, c.setter, "ATTEN").size(40.0).color(AMBER).show(ui);
    });
    ui.separator();
    ui.label(RichText::new("MIDRANGE").size(10.0).strong().color(AMBER));
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new("LOW-MID").size(9.5).color(theme::TEXT_DIM));
            combo(ui, ("veq_lmf", lane), c.setter, &lp.low_mid_freq, 74.0);
        });
        Knob::new(&lp.low_mid, c.setter, "BOOST").size(40.0).color(AMBER).show(ui);
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("MID").size(9.5).color(theme::TEXT_DIM));
            combo(ui, ("veq_mf", lane), c.setter, &lp.mid_freq, 74.0);
        });
        Knob::new(&lp.mid_cut, c.setter, "CUT").size(40.0).color(AMBER).show(ui);
        ui.add_space(14.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("HIGH-MID").size(9.5).color(theme::TEXT_DIM));
            combo(ui, ("veq_hmf", lane), c.setter, &lp.high_mid_freq, 74.0);
        });
        Knob::new(&lp.high_mid, c.setter, "BOOST").size(40.0).color(AMBER).show(ui);
    });
    let _ = strip_ui;
}

pub fn limiter(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::RetroLimiter;
    let k = kind.to_index();
    let content = common::header(ui, rect, c, kind, |ui, c| {
        view_selector(ui, c, kind, &["Gain Trace", "Spectrum"]);
    });
    let p = &c.params.retro_lim;
    // Threshold and ceiling link: both move by the same amount
    let (t, o) = (p.threshold.value(), p.ceiling.value());
    if let (true, Some((lt, lo))) = (p.link.value(), c.ui.rlim_link) {
        if (t - lt).abs() > 1e-4 {
            set(c.setter, &p.ceiling, (o + (t - lt)).clamp(-30.0, 0.0));
        } else if (o - lo).abs() > 1e-4 {
            set(c.setter, &p.threshold, (t + (o - lo)).clamp(-30.0, 0.0));
        }
    }
    c.ui.rlim_link = Some((p.threshold.value(), p.ceiling.value()));
    let input = c.shared.meters.lock().map(|m| m.retro_lim_input).unwrap_or(-150.0);
    let reduction = c.an.traces.back().map_or(0.0, |t| t[trace::RETRO_LIM]);
    let (display, controls) = split(content, 170.0);
    let painter = ui.painter_at(display);
    if c.ui.view[k] == 1 {
        let plot = Plot::new(display, 0.0, -96.0);
        plot::grid(&painter, &plot, 12.0, true);
        plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, AMBER, true);
    } else {
        painter.rect_filled(display, 4.0, theme::DISPLAY_BG);
        gr_trace(&painter, display, c, trace::RETRO_LIM, AMBER, 18.0);
    }
    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.label(RichText::new("MODE").size(10.0).color(theme::TEXT_DIM));
        segmented(ui, c.setter, &p.character, &all_values::<LimCharacterParam>(), AMBER);
        ui.label(
            RichText::new(match p.character.value() {
                LimCharacterParam::Analog => "Fast attack, program release: a thick, tight low end",
                LimCharacterParam::Tube => "Feedback limiting with tube color: smooth and full",
                LimCharacterParam::Modern => "The tube curve followed by a precise modern limiter",
            })
            .size(10.5)
            .color(theme::TEXT_DIM),
        );
        param_toggle(ui, c.setter, &p.true_peak, "True Peak", theme::ACCENT);
        param_toggle(ui, c.setter, &p.link, "Link Threshold/Ceiling", theme::TEXT_DIM);
    });
    threshold_meter(&mut strip, c, &p.threshold, input, reduction, "vlm_thr");
    Knob::new(&p.threshold, c.setter, "THRESHOLD").size(52.0).color(AMBER).show(&mut strip);
    Knob::new(&p.ceiling, c.setter, "CEILING").size(52.0).color(AMBER).show(&mut strip);
    Knob::new(&p.speed, c.setter, "CHARACTER").size(52.0).color(AMBER).show(&mut strip).on_hover_text("Attack and release from fast (0) to slow (10)");
}

pub fn tape(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::RetroTape;
    let content = common::header(ui, rect, c, kind, |_, _| {});
    let p = &c.params.retro_tape;
    let (display, controls) = split(content, 150.0);
    let plot = Plot::new(display, 0.0, -96.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 12.0, true);
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, AMBER, true);
    // Two reels turning while audio plays
    let playing = !c.an.output.is_idle();
    let t = if playing { c.ui.tape_phase + c.ui.dt * 3.0 } else { c.ui.tape_phase };
    c.ui.tape_phase = t % std::f32::consts::TAU;
    for (i, x) in [display.left() + 70.0, display.left() + 190.0].iter().enumerate() {
        let center = pos2(*x, display.top() + 70.0);
        painter.circle_stroke(center, 44.0, Stroke::new(2.0, with_alpha(AMBER, 0.6)));
        painter.circle_filled(center, 10.0, with_alpha(AMBER, 0.6));
        for s in 0..3 {
            let a = t * if i == 0 { 1.0 } else { 1.0 } + s as f32 * std::f32::consts::TAU / 3.0;
            painter.line_segment([center + egui::Vec2::angled(a) * 12.0, center + egui::Vec2::angled(a) * 40.0], Stroke::new(3.0, with_alpha(AMBER, 0.45)));
        }
    }
    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.label(RichText::new("SPEED").size(10.0).color(theme::TEXT_DIM));
        segmented(ui, c.setter, &p.speed, &all_values::<TapeSpeedParam>(), AMBER);
    });
    Knob::new(&p.drive, c.setter, "INPUT DRIVE").size(54.0).color(AMBER).bipolar().show(&mut strip);
    Knob::new(&p.bias, c.setter, "BIAS").size(54.0).color(AMBER).bipolar().show(&mut strip);
    Knob::new(&p.harmonics, c.setter, "HARMONICS").size(54.0).color(AMBER).show(&mut strip);
    Knob::new(&p.low_emphasis, c.setter, "LOW EMPHASIS").size(54.0).color(AMBER).show(&mut strip);
    Knob::new(&p.high_emphasis, c.setter, "HIGH EMPHASIS").size(54.0).color(AMBER).show(&mut strip).on_hover_text("4 is close to flat");
}
