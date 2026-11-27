//! Panels of the adaptive spectral modules: Clarifier, Low Contrast, Mix Rebalance, Resonance
//! Tamer and Tonal Balancer.

use super::super::common::{self, lane_color};
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::dynamics::view_selector;
use super::{split, strip_ui};
use crate::modules::{BalanceModeParam, FocusModeParam, FocusParam, IntensityParam};
use crate::params::ModuleKind;
use crate::shared::trace;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Shape, Stroke, Ui};
use nice_plug::prelude::*;
use nucleon_dsp::spectral::{display_freq, DISPLAY_POINTS};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{all_values, combo, hslider, param_icon, param_toggle, segmented, Knob};

/// Two draggable action-region handles (and dragging between them moves both).
pub fn region(ui: &mut Ui, c: &Ctx, plot: &Plot, lo: &FloatParam, hi: &FloatParam, min: f32, max: f32, id: &str) {
    let painter = ui.painter_at(plot.rect);
    let (xl, xh) = (plot.x(lo.value() as f64), plot.x(hi.value() as f64));
    let shade = with_alpha(theme::BG, 0.55);
    painter.rect_filled(Rect::from_min_max(plot.rect.min, pos2(xl, plot.rect.bottom())), 0.0, shade);
    painter.rect_filled(Rect::from_min_max(pos2(xh, plot.rect.top()), plot.rect.max), 0.0, shade);
    for (x, p, which) in [(xl, lo, 0), (xh, hi, 1)] {
        let hit = Rect::from_min_max(pos2(x - 6.0, plot.rect.top()), pos2(x + 6.0, plot.rect.bottom()));
        let resp = ui.interact(hit, ui.scope_id().with((id, which)), Sense::drag());
        let hot = resp.hovered() || resp.dragged();
        painter.vline(x, plot.rect.y_range(), Stroke::new(if hot { 2.5 } else { 1.5 }, theme::GOLD));
        painter.text(pos2(x, plot.rect.bottom() - 12.0), Align2::CENTER_CENTER, plot::format_freq_short(p.value() as f64), FontId::proportional(10.0), theme::GOLD);
        if resp.drag_started() {
            c.setter.begin_set_parameter(p);
        }
        if resp.dragged() {
            if let Some(pt) = resp.interact_pointer_pos() {
                let f = (plot.freq(pt.x) as f32).clamp(min, max);
                let f = if which == 0 { f.min(hi.value() / 1.2) } else { f.max(lo.value() * 1.2) };
                c.setter.set_parameter(p, f);
            }
        }
        if resp.drag_stopped() {
            c.setter.end_set_parameter(p);
        }
    }
    // Between the handles: move both
    let mid = Rect::from_min_max(pos2(xl + 8.0, plot.rect.top() + 30.0), pos2(xh - 8.0, plot.rect.top() + 46.0));
    if mid.width() > 20.0 {
        let resp = ui.interact(mid, ui.scope_id().with((id, "both")), Sense::drag());
        if resp.hovered() || resp.dragged() {
            painter.rect_stroke(mid, 3.0, Stroke::new(1.0, with_alpha(theme::GOLD, 0.6)), egui::StrokeKind::Inside);
        }
        if resp.drag_started() {
            c.setter.begin_set_parameter(lo);
            c.setter.begin_set_parameter(hi);
        }
        if resp.dragged() {
            let ratio = (resp.drag_delta().x / plot.rect.width() * (plot::FMAX / plot::FMIN).ln() as f32).exp();
            let (l, h) = (lo.value() * ratio, hi.value() * ratio);
            if l >= min && h <= max {
                c.setter.set_parameter(lo, l);
                c.setter.set_parameter(hi, h);
            }
        }
        if resp.drag_stopped() {
            c.setter.end_set_parameter(lo);
            c.setter.end_set_parameter(hi);
        }
    }
}

fn difference_display(ui: &mut Ui, rect: Rect, c: &Ctx, curves: &[[f32; DISPLAY_POINTS]], range: f32) -> Plot {
    let plot = Plot::new(rect, range, -range);
    let painter = ui.painter_at(rect);
    plot::grid(&painter, &plot, if range > 8.0 { 3.0 } else { 2.0 }, true);
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.35), true);
    for (lane, cv) in curves.iter().enumerate() {
        let color = if curves.len() > 1 { lane_color(lane) } else { theme::ACCENT };
        // Filled difference from 0 dB
        let zero = plot.y(0.0);
        for i in 1..DISPLAY_POINTS {
            let (a, b) = (plot.pos(display_freq(i - 1) as f64, cv[i - 1]), plot.pos(display_freq(i) as f64, cv[i]));
            painter.add(Shape::convex_polygon(vec![a, b, pos2(b.x, zero), pos2(a.x, zero)], with_alpha(color, 0.2), Stroke::NONE));
        }
        plot::display_curve(&painter, &plot, cv, color, 2.0);
    }
    plot
}

fn lane_curves(c: &Ctx, kind: ModuleKind, pick: impl Fn(&crate::shared::Curves) -> [[f32; DISPLAY_POINTS]; 2]) -> Vec<[f32; DISPLAY_POINTS]> {
    let both = c.shared.curves.lock().map(|cv| pick(&cv)).unwrap_or([[0.0; DISPLAY_POINTS]; 2]);
    let two = c.params.lanes(kind).is_some_and(|l| l.mode_for(kind) != nucleon_dsp::channels::ChannelMode::Stereo);
    if two {
        both.to_vec()
    } else {
        vec![both[0]]
    }
}

pub fn clarity(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::Clarifier;
    let content = common::header(ui, rect, c, kind, |_, _| {});
    let p = &c.params.clarity;
    let lane = common::lane(c, kind);
    let (display, controls) = split(content, 130.0);
    let curves = lane_curves(c, kind, |cv| cv.clarity);
    let plot = difference_display(ui, display, c, &curves, 8.0);
    region(ui, c, &plot, &p.region_lo, &p.region_hi, 300.0, 20_000.0, "clr_region");
    let lp = &p.lanes[lane];
    let mut strip = strip_ui(ui, controls);
    let col = lane_color(lane);
    Knob::new(&lp.amount, c.setter, "AMOUNT").size(60.0).color(col).show(&mut strip);
    Knob::new(&lp.tilt, c.setter, "TILT").size(60.0).color(col).bipolar().show(&mut strip).on_hover_text("The balance it aims for: 0 is pink noise, +3 dB/oct white, -3 brown");
    Knob::new(&lp.attack, c.setter, "ATTACK").size(60.0).color(col).show(&mut strip);
    Knob::new(&lp.release, c.setter, "RELEASE").size(60.0).color(col).show(&mut strip);
    super::note(&mut strip, "Clarifier moves hundreds of bands toward a smooth, noise-like balance: masking resonances come down, buried detail comes up, at most 6 dB either way. The gold handles limit it to a frequency range.");
}

pub fn low_contrast(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::LowContrast;
    let content = common::header(ui, rect, c, kind, |ui, c| {
        param_icon(ui, c.setter, &c.params.low_contrast.region_solo, "S", theme::SOLO, 22.0).on_hover_text("Hear the input inside the region");
    });
    let p = &c.params.low_contrast;
    let lane = common::lane(c, kind);
    let (display, controls) = split(content, 130.0);
    let bands = c.shared.meters.lock().map(|m| m.low_contrast).unwrap_or([[(0.0, 0.0); 16]; 2]);
    let plot = Plot::new(display, 12.0, -12.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 3.0, true);
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.4), true);
    let two = c.params.lanes(kind).is_some_and(|l| l.mode_for(kind) != nucleon_dsp::channels::ChannelMode::Stereo);
    for l in 0..if two { 2 } else { 1 } {
        let pts: Vec<_> = bands[l].iter().filter(|(f, _)| *f > 0.0).map(|&(f, g)| plot.pos(f as f64, g)).collect();
        for pt in &pts {
            painter.circle_filled(*pt, 3.0, lane_color(l));
        }
        painter.add(Shape::line(pts, Stroke::new(2.0, lane_color(l))));
    }
    region(ui, c, &plot, &p.region_lo, &p.region_hi, 20.0, 300.0, "lef_region");
    let lp = &p.lanes[lane];
    let col = lane_color(lane);
    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.label(RichText::new("MODE").size(10.0).color(theme::TEXT_DIM));
        segmented(ui, c.setter, &lp.focus, &all_values::<FocusModeParam>(), col);
    });
    Knob::new(&lp.contrast, c.setter, "CONTRAST").size(60.0).color(col).bipolar().show(&mut strip);
    Knob::new(&lp.gain, c.setter, "GAIN").size(60.0).color(col).bipolar().show(&mut strip);
    super::note(&mut strip, "Positive contrast tightens the low end: quiet, out-of-focus content goes down and attacks come through. Negative contrast blurs it. Gain makes up the region's level.");
}

pub fn rebalance(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::MixRebalance;
    let content = common::header(ui, rect, c, kind, |_, _| {});
    let p = &c.params.rebalance;
    let (display, controls) = split(content, 110.0);
    let (focus, rest) = c.shared.curves.lock().map(|cv| (cv.rebalance_focus, cv.rebalance_rest)).unwrap_or(([-120.0; DISPLAY_POINTS], [-120.0; DISPLAY_POINTS]));
    let plot = Plot::new(display, -10.0, -100.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 10.0, true);
    let tilt = |i: usize, v: f32| v + c.view.spectrum_tilt * (display_freq(i) / 1000.0).log2();
    let draw = |vals: &[f32; DISPLAY_POINTS], color: Color32| {
        let pts: Vec<_> = vals.iter().enumerate().map(|(i, &v)| plot.pos(display_freq(i) as f64, tilt(i, v)).clamp(display.min, display.max)).collect();
        for w in pts.windows(2) {
            painter.add(Shape::convex_polygon(vec![w[0], w[1], pos2(w[1].x, display.bottom()), pos2(w[0].x, display.bottom())], with_alpha(color, 0.2), Stroke::NONE));
        }
        painter.add(Shape::line(pts, Stroke::new(1.6, color)));
    };
    draw(&rest, theme::TEXT_DIM);
    draw(&focus, theme::ACCENT);
    painter.text(pos2(display.left() + 10.0, display.top() + 14.0), Align2::LEFT_CENTER, format!("Cyan: {}   Gray: everything else", FocusParam::variants()[p.focus.value().to_index()]), FontId::proportional(11.0), theme::TEXT_DIM);
    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.label(RichText::new("FOCUS").size(10.0).color(theme::TEXT_DIM));
        segmented(ui, c.setter, &p.focus, &all_values::<FocusParam>(), theme::ACCENT);
    });
    strip.add_space(12.0);
    hslider(&mut strip, c.setter, &p.gain, 420.0, "Level", theme::ACCENT, true);
    super::note(&mut strip, "Raises or lowers one part of the finished mix. The separation works from the stereo image, harmony and register of the music.");
}

pub fn resonance(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::ResonanceTamer;
    let k = kind.to_index();
    let content = common::header(ui, rect, c, kind, |ui, c| {
        param_icon(ui, c.setter, &c.params.resonance.region_solo, "S", theme::SOLO, 22.0).on_hover_text("Hear the input inside the region");
        view_selector(ui, c, kind, &["Reduction", "Gain Trace"]);
    });
    let p = &c.params.resonance;
    let lane = common::lane(c, kind);
    let (display, controls) = split(content, 130.0);
    if c.ui.view[k] == 1 {
        let painter = ui.painter_at(display);
        painter.rect_filled(display, 4.0, theme::DISPLAY_BG);
        let n = c.an.traces.len();
        let dx = display.width() / super::super::analysis::TRACE_LEN as f32;
        let r = Rect::from_min_max(pos2(display.right() - n as f32 * dx, display.top()), display.max);
        plot::trace(&painter, r, c.an.traces.iter().map(|t| -t[trace::RESONANCE]), n, 6.0, theme::GOLD, true);
    } else {
        let curves = lane_curves(c, kind, |cv| cv.resonance);
        let plot = difference_display(ui, display, c, &curves, 12.0);
        region(ui, c, &plot, &p.region_lo, &p.region_hi, 20.0, 20_000.0, "spc_region");
    }
    let lp = &p.lanes[lane];
    let col = lane_color(lane);
    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.label(RichText::new("MODE").size(10.0).color(theme::TEXT_DIM));
        segmented(ui, c.setter, &lp.intensity, &all_values::<IntensityParam>(), col);
    });
    Knob::new(&lp.amount, c.setter, "AMOUNT").size(56.0).color(col).show(&mut strip);
    Knob::new(&lp.tone, c.setter, "TONE").size(56.0).color(col).bipolar().show(&mut strip).on_hover_text("Positive leaves more highs, negative tames them more");
    Knob::new(&lp.attack, c.setter, "ATTACK").size(56.0).color(col).show(&mut strip);
    Knob::new(&lp.release, c.setter, "RELEASE").size(56.0).color(col).show(&mut strip);
}

pub fn tonal(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let kind = ModuleKind::TonalBalancer;
    let content = common::header(ui, rect, c, kind, |ui, c| {
        combo(ui, "stb_target", c.setter, &c.params.tonal.target, 140.0);
        ui.label(RichText::new("Target").size(10.5).color(theme::TEXT_DIM));
    });
    let p = &c.params.tonal;
    let lane = common::lane(c, kind);
    let (display, controls) = split(content, 150.0);
    let plot = Plot::new(display, 12.0, -12.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 3.0, true);
    // The target tunnel (relative), the tracked spectrum against it and the correction
    let target = match p.target.value() {
        crate::modules::TargetParam::Navigator => {
            let s = c.params.session.read().map(|s| s.navigator_tonal.clone()).unwrap_or_default();
            if s.len() == 31 {
                std::array::from_fn(|i| s[i])
            } else {
                nucleon_dsp::targets::genres()[0].tonal
            }
        }
        t => nucleon_dsp::targets::genres()[t.to_index()].tonal,
    };
    let (curve, spectrum) = c.shared.curves.lock().map(|cv| (cv.tonal[lane], cv.tonal_spectrum[lane])).unwrap_or(([0.0; DISPLAY_POINTS], [-100.0; DISPLAY_POINTS]));
    let tunnel_pts = |sign: f32| -> Vec<egui::Pos2> {
        (0..=60)
            .map(|i| {
                let f = 20.0 * 1000f32.powf(i as f32 / 60.0);
                plot.pos(f as f64, sign * nucleon_dsp::targets::tunnel_db(f) * (1.0 - p.lanes[lane].sensitivity.value() / 100.0 * 0.8))
            })
            .collect()
    };
    let (up, down) = (tunnel_pts(1.0), tunnel_pts(-1.0));
    for i in 1..up.len() {
        painter.add(Shape::convex_polygon(vec![up[i - 1], up[i], down[i], down[i - 1]], with_alpha(theme::VIOLET, 0.18), Stroke::NONE));
    }
    // Spectrum minus target: the deviation (white)
    let dev: Vec<f32> = (0..DISPLAY_POINTS).map(|i| spectrum[i] - nucleon_dsp::targets::tonal_at(&target, display_freq(i))).collect();
    if spectrum[DISPLAY_POINTS / 2] > -90.0 {
        let mut smooth = dev.clone();
        for i in 1..DISPLAY_POINTS - 1 {
            smooth[i] = (dev[i - 1] + dev[i] + dev[i + 1]) / 3.0;
        }
        plot::display_curve(&painter, &plot, &smooth, Color32::WHITE, 1.6);
    }
    plot::display_curve(&painter, &plot, &curve, lane_color(lane), 2.2);
    painter.text(pos2(display.left() + 10.0, display.top() + 14.0), Align2::LEFT_CENTER, "Violet: the target's tunnel   White: your track against it   Cyan: the correction", FontId::proportional(10.5), theme::TEXT_DIM);

    let lp = &p.lanes[lane];
    let col = lane_color(lane);
    let mut strip = strip_ui(ui, controls);
    strip.vertical(|ui| {
        ui.label(RichText::new("MODE").size(10.0).color(theme::TEXT_DIM));
        segmented(ui, c.setter, &lp.mode, &all_values::<BalanceModeParam>(), col);
        param_toggle(ui, c.setter, &lp.tame, "Tame Transients", col);
    });
    Knob::new(&lp.amount, c.setter, "AMOUNT").size(48.0).color(col).show(&mut strip);
    Knob::new(&lp.speed, c.setter, "SPEED").size(48.0).color(col).show(&mut strip);
    Knob::new(&lp.smoothing, c.setter, "SMOOTHING").size(48.0).color(col).show(&mut strip);
    Knob::new(&lp.sensitivity, c.setter, "SENSITIVITY").size(48.0).color(col).show(&mut strip);
    strip.add_space(8.0);
    Knob::new(&lp.low, c.setter, "LOW").size(40.0).color(col).show(&mut strip);
    Knob::new(&lp.mid, c.setter, "MID").size(40.0).color(col).show(&mut strip);
    Knob::new(&lp.high, c.setter, "HIGH").size(40.0).color(col).show(&mut strip);
    let _ = vec2;
}
