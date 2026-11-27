//! The EQ graph and the time filter graph.

use crate::ir::{IrSettings, TimeFilter};
use crate::params::BReverbParams;
use craft_dsp::filter::{design_band, BandDesign, Shape, Sos};
use egui::{pos2, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape as EShape, Stroke, Ui};
use nice_plug::prelude::*;

const F_MIN: f32 = 16.0;
const F_MAX: f32 = 20_000.0;
const BG: Color32 = Color32::from_rgb(12, 13, 16);
const GRID: Color32 = Color32::from_gray(52);
pub const BAND_COLORS: [Color32; 5] = [
    Color32::from_rgb(200, 200, 200), // ER filter
    Color32::from_rgb(230, 140, 60),
    Color32::from_rgb(235, 205, 70),
    Color32::from_rgb(120, 200, 110),
    Color32::from_rgb(90, 180, 230),
];

fn fx(rect: Rect, f: f32) -> f32 {
    rect.left() + (f / F_MIN).ln() / (F_MAX / F_MIN).ln() * rect.width()
}

fn xf(rect: Rect, x: f32) -> f32 {
    F_MIN * (F_MAX / F_MIN).powf(((x - rect.left()) / rect.width()).clamp(0.0, 1.0))
}

fn freq_grid(ui: &Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, BG);
    for (f, label) in [(62.0, "62"), (250.0, "250"), (1000.0, "1K"), (4000.0, "4K"), (16000.0, "16K")] {
        let x = fx(rect, f);
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, GRID));
        painter.text(pos2(x + 2.0, rect.bottom() - 2.0), Align2::LEFT_BOTTOM, label, FontId::proportional(9.0), Color32::from_gray(140));
    }
}

/// Drags one point bound to two parameters (x and y). Returns whether it is hovered.
#[allow(clippy::too_many_arguments)]
fn drag_point<X: Param, Y: Param>(ui: &mut Ui, response: &Response, id: egui::Id, at: Pos2, x: &X, y: &Y, setter: &ParamSetter, to_values: impl Fn(Pos2) -> (X::Plain, Y::Plain)) -> bool {
    let key = id.with("dragging");
    let near = |p: Pos2| p.distance(at) < 10.0;
    if response.drag_started() && response.interact_pointer_pos().is_some_and(near) {
        setter.begin_set_parameter(x);
        setter.begin_set_parameter(y);
        ui.data_mut(|d| d.insert_temp(key, true));
    }
    let dragging = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if dragging {
        if let Some(p) = response.interact_pointer_pos() {
            let (vx, vy) = to_values(p);
            setter.set_parameter(x, vx);
            setter.set_parameter(y, vy);
        }
        if response.drag_stopped() {
            setter.end_set_parameter(x);
            setter.end_set_parameter(y);
            ui.data_mut(|d| d.insert_temp(key, false));
        }
    }
    dragging || response.hover_pos().is_some_and(near)
}

fn response_db(sos: &Sos, f: f32) -> f32 {
    20.0 * (sos.magnitude(f as f64, 48_000.0) as f32).max(1e-6).log10()
}

/// The reverb EQ (tail) and ER filter curves, with draggable band points.
pub fn eq_graph(ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &BReverbParams, s: &IrSettings) {
    const TOP: f32 = 15.0;
    const BOTTOM: f32 = -45.0;
    let y_of = |db: f32| rect.top() + (TOP - db.clamp(BOTTOM, TOP)) / (TOP - BOTTOM) * rect.height();
    let db_of = |y: f32| TOP - (y - rect.top()) / rect.height() * (TOP - BOTTOM);
    freq_grid(ui, rect);
    let painter = ui.painter_at(rect);
    painter.line_segment([pos2(rect.left(), y_of(0.0)), pos2(rect.right(), y_of(0.0))], Stroke::new(1.0, Color32::from_gray(80)));
    painter.text(rect.left_top() + egui::vec2(4.0, 2.0), Align2::LEFT_TOP, "EQ REVERB", FontId::proportional(10.0), Color32::from_gray(170));

    let design = |shape: Shape, freq: f32, gain: f32, q: f32| {
        let mut sos = Sos::default();
        design_band(&BandDesign { shape, freq: freq as f64, gain_db: gain as f64, q: q as f64, slope_db: 12.0 }, 48_000.0, &mut sos);
        sos
    };
    let shapes = [Shape::LowShelf, Shape::Bell, Shape::Bell, Shape::HighShelf];
    let bands: Vec<Sos> = s.eq.iter().zip(shapes).filter(|(b, _)| b.on).map(|(b, sh)| design(sh, b.freq, b.gain, if sh == Shape::Bell { b.q } else { 1.0 })).collect();
    let er = design(Shape::HighShelf, s.er_freq, s.er_gain, 1.0);
    let n = 160;
    let freqs: Vec<f32> = (0..=n).map(|i| xf(rect, rect.left() + i as f32 / n as f32 * rect.width())).collect();
    let er_curve: Vec<Pos2> = freqs.iter().map(|&f| pos2(fx(rect, f), y_of(response_db(&er, f)))).collect();
    painter.add(EShape::dashed_line(&er_curve, Stroke::new(1.0, BAND_COLORS[0]), 4.0, 3.0));
    let curve: Vec<Pos2> = freqs.iter().map(|&f| pos2(fx(rect, f), y_of(bands.iter().map(|b| response_db(b, f)).sum()))).collect();
    painter.add(EShape::line(curve, Stroke::new(2.0, Color32::from_rgb(80, 200, 230))));

    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let to = |pt: Pos2| (xf(rect, pt.x), db_of(pt.y));
    // Points: ER filter, then the four bands (only enabled bands can be dragged)
    let er_at = pos2(fx(rect, s.er_freq), y_of(s.er_gain));
    let mut hot = drag_point(ui, &response, response.id.with(0), er_at, &p.er_freq, &p.er_gain, setter, |pt| {
        let (f, g) = to(pt);
        (f.clamp(1000.0, 14_000.0), g.clamp(-80.0, 12.0))
    });
    draw_point(&painter, er_at, BAND_COLORS[0], hot);
    let points: [(&BoolParam, &FloatParam, &FloatParam, f32, f32, f32, f32); 4] = [
        (&p.ls_on, &p.ls_freq, &p.ls_gain, 20.0, 1000.0, -80.0, 12.0),
        (&p.lb_on, &p.lb_freq, &p.lb_gain, 60.0, 4000.0, -24.0, 12.0),
        (&p.hb_on, &p.hb_freq, &p.hb_gain, 1000.0, 15_000.0, -24.0, 12.0),
        (&p.hs_on, &p.hs_freq, &p.hs_gain, 2000.0, 16_000.0, -80.0, 12.0),
    ];
    for (i, (on, f, g, fmin, fmax, gmin, gmax)) in points.into_iter().enumerate() {
        if !on.value() {
            continue;
        }
        let at = pos2(fx(rect, f.value()), y_of(g.value()));
        let h = !hot && drag_point(ui, &response, response.id.with(i + 1), at, f, g, setter, |pt| {
            let (fr, gn) = to(pt);
            (fr.clamp(fmin, fmax), gn.clamp(gmin, gmax))
        });
        hot |= h;
        draw_point(&painter, at, BAND_COLORS[i + 1], h);
    }
}

fn draw_point(painter: &egui::Painter, at: Pos2, color: Color32, hot: bool) {
    let at = pos2(at.x, at.y.clamp(painter.clip_rect().top() + 5.0, painter.clip_rect().bottom() - 5.0));
    painter.circle_filled(at, if hot { 6.5 } else { 5.0 }, color);
    painter.circle_stroke(at, if hot { 6.5 } else { 5.0 }, Stroke::new(1.0, Color32::from_gray(20)));
}

/// The time filter graph: decay ratio against frequency (Damping), or the sweep of the
/// resonant filter over the reverb time (Envelope, LFO).
pub fn time_filter_graph(ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &BReverbParams, s: &IrSettings) {
    let painter = ui.painter_at(rect);
    match s.time_filter {
        TimeFilter::Damping { lf_cutoff, lf_ratio, hf_cutoff, hf_ratio } => {
            freq_grid(ui, rect);
            let painter = ui.painter_at(rect);
            let y_of = |r: f32| rect.bottom() - (r.clamp(0.0, 2.1) / 2.1) * rect.height();
            let r_of = |y: f32| (rect.bottom() - y) / rect.height() * 2.1;
            painter.line_segment([pos2(rect.left(), y_of(1.0)), pos2(rect.right(), y_of(1.0))], Stroke::new(1.0, Color32::from_gray(80)));
            painter.text(rect.left_top() + egui::vec2(4.0, 2.0), Align2::LEFT_TOP, "DAMPING", FontId::proportional(10.0), Color32::from_gray(170));
            // Ratio per frequency, blended over half an octave around each cutoff
            let ratio_at = |f: f32| {
                let blend = |f: f32, fc: f32| (((f / fc).log2() * 2.0).clamp(-1.0, 1.0) + 1.0) * 0.5;
                let lo = 1.0 + (lf_ratio - 1.0) * (1.0 - blend(f, lf_cutoff));
                lo + (hf_ratio - 1.0) * blend(f, hf_cutoff)
            };
            let curve: Vec<Pos2> = (0..=160).map(|i| {
                let x = rect.left() + i as f32 / 160.0 * rect.width();
                pos2(x, y_of(ratio_at(xf(rect, x))))
            }).collect();
            painter.add(EShape::line(curve, Stroke::new(2.0, Color32::from_rgb(80, 200, 230))));
            let response = ui.allocate_rect(rect, Sense::click_and_drag());
            let lf_at = pos2(fx(rect, lf_cutoff), y_of(lf_ratio));
            let hf_at = pos2(fx(rect, hf_cutoff), y_of(hf_ratio));
            let lf_hot = drag_point(ui, &response, response.id.with("lf"), lf_at, &p.lf_cutoff, &p.lf_ratio, setter, |pt| (xf(rect, pt.x).clamp(50.0, 1600.0), r_of(pt.y).clamp(0.1, 2.0)));
            let hf_hot = !lf_hot && drag_point(ui, &response, response.id.with("hf"), hf_at, &p.hf_cutoff, &p.hf_ratio, setter, |pt| (xf(rect, pt.x).clamp(1000.0, 15_000.0), r_of(pt.y).clamp(0.1, 2.0)));
            draw_point(&painter, lf_at, Color32::WHITE, lf_hot);
            draw_point(&painter, hf_at, Color32::WHITE, hf_hot);
        }
        TimeFilter::Envelope { reso, attack, decay } => {
            sweep_frame(&painter, rect, "TIME FREQ", reso.f1, reso.f2);
            let (from, to) = if reso.flip { (reso.f2, reso.f1) } else { (reso.f1, reso.f2) };
            let pts: Vec<Pos2> = (0..=200).map(|i| {
                let t = i as f32 / 200.0;
                let pos = if t < attack { t / attack.max(1e-6) } else if t < attack + decay { 1.0 - (t - attack) / decay.max(1e-6) } else { 0.0 };
                pos2(rect.left() + t * rect.width(), sweep_y(rect, from * (to / from).powf(pos.clamp(0.0, 1.0))))
            }).collect();
            painter.add(EShape::line(pts, Stroke::new(2.0, Color32::from_rgb(80, 200, 230))));
            for (t, label) in [(attack, "ATK"), (attack + decay, "REL")] {
                let x = rect.left() + t.min(1.0) * rect.width();
                painter.line_segment([pos2(x, rect.top() + 14.0), pos2(x, rect.bottom())], Stroke::new(2.0, Color32::from_rgb(240, 160, 50)));
                painter.text(pos2(x + 3.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(9.0), Color32::from_gray(200));
            }
        }
        TimeFilter::Lfo { reso, rate_hz } => {
            sweep_frame(&painter, rect, &format!("RATE {rate_hz:.2} Hz"), reso.f1, reso.f2);
            let (from, to) = if reso.flip { (reso.f2, reso.f1) } else { (reso.f1, reso.f2) };
            let span = s.time.min(4.0);
            let pts: Vec<Pos2> = (0..=240).map(|i| {
                let t = i as f32 / 240.0 * span;
                let pos = 0.5 - 0.5 * (std::f32::consts::TAU * rate_hz * t).cos();
                pos2(rect.left() + i as f32 / 240.0 * rect.width(), sweep_y(rect, from * (to / from).powf(pos)))
            }).collect();
            painter.add(EShape::line(pts, Stroke::new(2.0, Color32::from_rgb(80, 200, 230))));
        }
    }
}

fn sweep_y(rect: Rect, f: f32) -> f32 {
    let t = (f / 100.0).ln() / (15_000.0f32 / 100.0).ln();
    rect.bottom() - t.clamp(0.0, 1.0) * rect.height()
}

fn sweep_frame(painter: &egui::Painter, rect: Rect, title: &str, f1: f32, f2: f32) {
    painter.rect_filled(rect, 2.0, BG);
    for f in [1000.0, 10_000.0] {
        let y = sweep_y(rect, f);
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, GRID));
    }
    painter.text(rect.center_top() + egui::vec2(0.0, 2.0), Align2::CENTER_TOP, title, FontId::proportional(10.0), Color32::from_gray(170));
    painter.text(pos2(rect.left() + 3.0, sweep_y(rect, f2) - 1.0), Align2::LEFT_BOTTOM, format!("F2 {}", craft_dsp::units::format_freq(f2 as f64)), FontId::proportional(9.0), Color32::from_gray(200));
    painter.text(pos2(rect.left() + 3.0, sweep_y(rect, f1) - 1.0), Align2::LEFT_BOTTOM, format!("F1 {}", craft_dsp::units::format_freq(f1 as f64)), FontId::proportional(9.0), Color32::from_gray(200));
}
