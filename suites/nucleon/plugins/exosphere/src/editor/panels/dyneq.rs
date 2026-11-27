//! The Dynamic EQ panel: nodes that show their static and live gain, with a HUD for the
//! filter, the threshold (over the node's input level) and the timing.

use nice_plug::prelude::Enum;
use super::super::common::{self, lane_color};
use super::super::plot::{self, Plot};
use super::super::Ctx;
use super::nodes::{self, Node};
use super::{split, strip_ui};
use crate::modules::{DynNodeParams, DynShapeParam};
use crate::params::ModuleKind;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui};
use nucleon_dsp::dyneq::{design, node_gain, DynNode};
use nucleon_kit::theme::{self, band_color, with_alpha};
use nucleon_kit::widgets::{combo, icon, param_power, param_toggle, set, toggle, Knob};

const KIND: ModuleKind = ModuleKind::DynamicEq;

/// Response of a node set at the given gains.
fn curve(nodes: &[(DynNode, f32)], sr: f64, f: f64) -> f32 {
    let mut sos = craft_dsp::filter::Sos::identity();
    let mut total = 0.0;
    for (n, g) in nodes.iter().filter(|(n, _)| n.on) {
        design(n, *g, sr * 16.0, &mut sos);
        total += 20.0 * sos.magnitude(f, sr * 16.0).max(1e-9).log10();
    }
    total as f32
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let k = KIND.to_index();
    let content = common::header(ui, rect, c, KIND, |ui, c| {
        param_toggle(ui, c.setter, &c.params.dyneq.digital, "Digital", theme::VIOLET).on_hover_text("Linear-phase processing (adds latency)");
    });
    let p = &c.params.dyneq;
    let lane = common::lane(c, KIND);
    let ln = &p.lanes[lane].nodes;
    let meters = c.shared.meters.lock().map(|m| m.dyneq[lane]).unwrap_or_default();
    let (display, controls) = split(content, 150.0);

    let plot = Plot::new(display, 16.0, -24.0);
    let painter = ui.painter_at(display);
    plot::grid(&painter, &plot, 4.0, true);
    plot::spectrum(&painter, &plot, &c.an.output, &c.an.output.bins, c.sr, c.view.spectrum_tilt, 0.0, -96.0, with_alpha(theme::TEXT_DIM, 0.55), true);
    let sr = c.sr as f64;
    let nodes: Vec<DynNode> = ln.iter().map(|n| n.node()).collect();
    let statics: Vec<(DynNode, f32)> = nodes.iter().map(|n| (*n, n.gain + n.offset)).collect();
    let live: Vec<(DynNode, f32)> = nodes.iter().zip(&meters).map(|(n, m)| (*n, m.gain_db)).collect();
    plot::curve(&painter, &plot, |f| curve(&statics, sr, f), with_alpha(theme::TEXT_DIM, 0.6), 1.2);
    plot::curve(&painter, &plot, |f| curve(&live, sr, f), Color32::WHITE, 2.0);
    if let Some(b) = c.ui.band[k].filter(|&b| b < 6 && ln[b].on.value()) {
        let one = [live[b]];
        plot::curve_fill(&painter, &plot, |f| curve(&one, sr, f), with_alpha(band_color(b), 0.2));
    }
    // Live position and direction of each node
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.on) {
        let x = plot.x(n.freq as f64);
        let live_y = plot.y(meters[i].gain_db);
        painter.circle_stroke(pos2(x, live_y), 4.0, Stroke::new(1.5, band_color(i)));
        let up = n.direction == nucleon_dsp::dyneq::DynDirection::Up;
        let y = plot.y(n.gain);
        let arrow_y = if up { y - 16.0 } else { y + 16.0 };
        let r = Rect::from_center_size(pos2(x, arrow_y), vec2(14.0, 12.0));
        let resp = ui.interact(r, ui.scope_id().with(("dir", i)), Sense::click());
        painter.text(r.center(), Align2::CENTER_CENTER, if up { "▲" } else { "▼" }, FontId::proportional(10.0), if resp.hovered() { theme::TEXT } else { band_color(i) });
        if resp.on_hover_text("Direction when the threshold is crossed (click to flip)").clicked() {
            set(c.setter, &ln[i].up, !up);
        }
    }
    let list: Vec<Node> = ln
        .iter()
        .enumerate()
        .map(|(i, n)| Node { on: &n.on, freq: &n.freq, gain: Some(&n.gain), q: Some(&n.q), color: band_color(i), draw_db: None, label: format!("{}", i + 1) })
        .collect();
    let mut sel = c.ui.band[k];
    let ev = nodes::edit(ui, &plot, c, &list, &mut sel, c.view.alt_solo_q);
    c.ui.band[k] = sel;
    if let Some((f, g)) = ev.add {
        if let Some(i) = ln.iter().position(|n| !n.on.value()) {
            let n = &ln[i];
            let shape = if f < 100.0 { DynShapeParam::GentleLow } else if f > 8000.0 { DynShapeParam::GentleHigh } else { DynShapeParam::ProportionalQ };
            set(c.setter, &n.shape, shape);
            set(c.setter, &n.freq, f);
            set(c.setter, &n.gain, g.clamp(-30.0, 15.0));
            set(c.setter, &n.on, true);
            c.ui.band[k] = Some(i);
        } else {
            c.ui.flash("All six nodes are in use");
        }
    }
    if let Some(i) = ev.remove {
        set(c.setter, &ln[i].on, false);
    }
    let mut audition = ev.audition;
    if c.ui.view[k] == 2 {
        if let Some(b) = c.ui.band[k] {
            audition = Some((ln[b].freq.value(), ln[b].q.value().max(0.5)));
        }
    }
    c.shared.audition[2].set(audition);
    if nodes.iter().all(|n| !n.on) {
        painter.text(display.center(), Align2::CENTER_CENTER, "Double-click to add a node", FontId::proportional(13.0), theme::TEXT_DIM);
    }

    let mut strip = strip_ui(ui, controls);
    if let Some(b) = c.ui.band[k].filter(|&b| b < 6) {
        hud(&mut strip, c, &ln[b], b, meters[b], lane);
    } else {
        super::note(&mut strip, "Select a node, or double-click to add one. Each node moves its gain when its frequency region crosses the threshold.");
    }
    let _ = node_gain;
}

fn hud(ui: &mut Ui, c: &mut Ctx, n: &DynNodeParams, index: usize, meter: nucleon_dsp::dyneq::NodeMeter, lane: usize) {
    let k = KIND.to_index();
    let color = band_color(index);
    ui.vertical(|ui| {
        ui.label(RichText::new(format!("Node {}", index + 1)).strong().color(color));
        ui.horizontal(|ui| {
            param_power(ui, c.setter, &n.on, 22.0);
            let solo = c.ui.view[k] == 2;
            if icon(ui, "S", solo, theme::SOLO, 22.0).on_hover_text("Listen to this node's region").clicked() {
                c.ui.view[k] = if solo { 0 } else { 2 };
            }
            if icon(ui, "×", false, theme::WARN, 22.0).clicked() {
                set(c.setter, &n.on, false);
                c.ui.band[k] = None;
            }
        });
        combo(ui, (k, index, "dshape"), c.setter, &n.shape, 130.0);
        let up = n.up.value();
        ui.horizontal(|ui| {
            if toggle(ui, up, "Up", color).clicked() && !up {
                set(c.setter, &n.up, true);
            }
            if toggle(ui, !up, "Down", color).clicked() && up {
                set(c.setter, &n.up, false);
            }
        });
    });
    ui.add_space(10.0);
    Knob::new(&n.freq, c.setter, "FREQ").color(color).size(46.0).show(ui);
    Knob::new(&n.gain, c.setter, "GAIN").color(color).size(46.0).bipolar().show(ui);
    Knob::new(&n.q, c.setter, "Q").color(color).size(46.0).show(ui);
    ui.add_space(10.0);
    // Threshold over the node's input level
    ui.vertical(|ui| {
        ui.label(RichText::new("THRESHOLD").size(10.0).color(theme::TEXT_DIM));
        let (r, _) = ui.allocate_exact_size(vec2(44.0, 96.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(r, 3.0, theme::DISPLAY_BG);
        let y = |db: f32| r.bottom() - ((db + 60.0) / 60.0).clamp(0.0, 1.0) * r.height();
        let lvl = Rect::from_min_max(pos2(r.left() + 4.0, y(meter.level_db)), pos2(r.left() + 14.0, r.bottom()));
        painter.rect_filled(lvl, 1.0, with_alpha(theme::TEXT_DIM, 0.7));
        let g = meter.gain_db - n.offset.value();
        let gy = r.center().y;
        let gr = Rect::from_min_max(pos2(r.left() + 18.0, gy.min(gy - g * 3.0)), pos2(r.left() + 26.0, gy.max(gy - g * 3.0)));
        painter.rect_filled(gr, 1.0, color);
        let ty = y(n.threshold.value());
        painter.hline((r.left() + 2.0)..=(r.right() - 2.0), ty, Stroke::new(2.0, lane_color(lane)));
        let resp = ui.interact(r, ui.scope_id().with(("thr", index)), Sense::click_and_drag());
        nucleon_kit::widgets::drag_param(ui, &resp, c.setter, &n.threshold, r.height(), false);
        ui.label(RichText::new(n.threshold.to_string()).size(10.5));
        ui.label(RichText::new(format!("{:+.1} dB", meter.gain_db)).size(10.5).color(color));
    });
    ui.add_space(10.0);
    ui.vertical(|ui| {
        param_toggle(ui, c.setter, &n.auto_scale, "Auto Scale", theme::ACCENT).on_hover_text("Timing follows the node frequency");
        ui.horizontal(|ui| {
            let manual = !n.auto_scale.value();
            Knob::new(&n.attack, c.setter, "ATTACK").size(38.0).enabled(manual).show(ui);
            Knob::new(&n.release, c.setter, "RELEASE").size(38.0).enabled(manual).show(ui);
            Knob::new(&n.offset, c.setter, "OFFSET").size(38.0).bipolar().show(ui);
        });
    });
}
