//! The modulator section: the modulator bar (click a modulator to edit it, drag it onto a
//! control to assign it) and the selected modulator's page.

use super::modslots::source_color;
use super::{knob, stepper, AMBER, DIM, INK};
use crate::modulation::{LfoSettings, INWARD, OUTWARD, PITCH_SPAN};
use crate::params::{BHarmonyParams, LfoKind, LfoShape, ModSource, SpreadMode, DRAW_POINTS};
use crate::Shared;
use breakers_kit::{LampButton, Panel};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, DragAndDrop, Id, LayerId, Order, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui};
use nice_plug::prelude::*;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;

/// Height of the bar and of the page under it (design units).
pub const BAR_H: f32 = 26.0;
pub const PAGE_H: f32 = 150.0;
const HISTORY: usize = 240;
const GRAPH: Color32 = Color32::from_rgb(20, 18, 30);

fn set<P: Param>(setter: &ParamSetter, p: &P, v: P::Plain) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

/// Rolling histories of the AM and PT modulators for their pages.
#[derive(Default)]
pub struct Histories {
    pub am: VecDeque<f32>,
    pub pt: VecDeque<f32>,
}

impl Histories {
    pub fn push(&mut self, shared: &Shared) {
        for (h, i) in [(&mut self.am, 6), (&mut self.pt, 7)] {
            h.push_back(shared.mod_values[i].load(Ordering::Relaxed));
            while h.len() > HISTORY {
                h.pop_front();
            }
        }
    }
}

/// The modulator bar. Returns a newly selected page and whether the section was opened or
/// closed.
pub fn bar(ui: &mut Ui, panel: &Panel, painter: &Painter, page: usize, open: bool, y: f32) -> (Option<usize>, bool) {
    let mut select = None;
    let mut toggle = false;
    panel.text(painter, 24.0, y + BAR_H * 0.5, Align2::LEFT_CENTER, "MODULATORS", panel.font(9.0), DIM);
    panel.text(painter, 110.0, y + BAR_H * 0.5, Align2::LEFT_CENTER, "drag onto a control to assign", panel.font(7.0), DIM);
    let ctx = ui.ctx().clone();
    for (i, src) in ModSource::BAR.into_iter().enumerate() {
        let r = panel.rect(330.0 + i as f32 * 58.0, y + 2.0, 50.0, BAR_H - 4.0);
        let resp = ui.allocate_rect(r, Sense::click_and_drag()).on_hover_text(match src {
            ModSource::A1 => "ADSR 1: triggered by incoming notes (also the Notes level)",
            ModSource::A2 => "ADSR 2: triggered by incoming notes",
            ModSource::Am => "Amplitude: follows the voice's level",
            ModSource::Pt => "Pitch: follows the voice's pitch",
            ModSource::Sp => "Spreader: a value of its own for every note",
            _ => "LFO or step sequencer",
        });
        let color = source_color(src);
        let sel = open && page == i;
        painter.rect_filled(r, CornerRadius::same((r.height() * 0.5) as u8), if sel { color } else { color.gamma_multiply(0.3) });
        painter.text(r.center(), Align2::CENTER_CENTER, src.label(), panel.font(10.0), if sel { Color32::from_gray(15) } else { color });
        if resp.clicked() {
            select = Some(i);
        }
        if resp.drag_started() {
            DragAndDrop::set_payload(&ctx, src);
        }
    }
    // The dragged modulator follows the pointer
    if let (Some(src), Some(pos)) = (DragAndDrop::payload::<ModSource>(&ctx), ctx.pointer_interact_pos()) {
        let fg = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("b_harmony_mod_drag")));
        let r = Rect::from_center_size(pos + vec2(0.0, -panel.len(14.0)), vec2(panel.len(40.0), panel.len(20.0)));
        fg.rect_filled(r, CornerRadius::same((r.height() * 0.5) as u8), source_color(*src));
        fg.text(r.center(), Align2::CENTER_CENTER, src.label(), panel.font(10.0), Color32::from_gray(15));
    }
    // Open/close
    let r = panel.rect(1100.0, y + 3.0, 40.0, BAR_H - 6.0);
    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(if open { "Hide the modulators" } else { "Show the modulators" });
    painter.rect_filled(r, CornerRadius::same(4), Color32::from_rgb(54, 46, 72));
    let c = r.center();
    let s = r.height() * 0.22;
    let pts = if open { vec![pos2(c.x - s, c.y - s * 0.5), pos2(c.x + s, c.y - s * 0.5), pos2(c.x, c.y + s * 0.6)] } else { vec![pos2(c.x - s, c.y + s * 0.5), pos2(c.x + s, c.y + s * 0.5), pos2(c.x, c.y - s * 0.6)] };
    painter.add(Shape::convex_polygon(pts, INK, Stroke::NONE));
    if resp.clicked() {
        toggle = true;
    }
    (select, toggle)
}

/// A two-way selector button.
fn choice(ui: &mut Ui, panel: &Panel, painter: &Painter, r: Rect, text: &str, on: bool, color: Color32) -> bool {
    let r = panel.rect(r.min.x, r.min.y, r.width(), r.height());
    let resp = ui.allocate_rect(r, Sense::click());
    painter.rect_filled(r, CornerRadius::same(3), if on { color } else { Color32::from_rgb(54, 46, 72) });
    painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(9.0), if on { Color32::from_gray(15) } else { DIM });
    resp.clicked()
}

fn button(ui: &mut Ui, panel: &Panel, painter: &Painter, r: Rect, text: &str, tip: &str) -> bool {
    let r = panel.rect(r.min.x, r.min.y, r.width(), r.height());
    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
    painter.rect_filled(r, CornerRadius::same(3), Color32::from_gray(if resp.hovered() { 80 } else { 56 }));
    painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(8.0), INK);
    resp.clicked()
}

fn graph_frame(painter: &Painter, r: Rect, color: Color32) {
    painter.rect_filled(r, CornerRadius::same(4), GRAPH);
    painter.line_segment([pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)], Stroke::new(1.0, Color32::from_gray(45)));
    for i in 1..4 {
        let x = r.left() + r.width() * i as f32 / 4.0;
        painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.0, Color32::from_gray(35)));
    }
    painter.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, color.gamma_multiply(0.4)), egui::StrokeKind::Inside);
}

/// Value (-1..1) to a y position in the graph (with a small margin).
fn y_in(r: Rect, v: f32) -> f32 {
    r.center().y - v.clamp(-1.0, 1.0) * (r.height() * 0.5 - 4.0)
}

fn value_of(r: Rect, y: f32) -> f32 {
    ((r.center().y - y) / (r.height() * 0.5 - 4.0)).clamp(-1.0, 1.0)
}

fn polyline(painter: &Painter, pts: Vec<Pos2>, color: Color32, width: f32) {
    painter.add(Shape::line(pts, Stroke::new(width, color)));
}

/// The selected modulator's page.
pub fn page(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BHarmonyParams, shared: &Shared, histories: &Histories, page: usize, y: f32) {
    let r = panel.rect(12.0, y, 1136.0, PAGE_H);
    painter.rect_filled(r, (8.0 * panel.scale) as u8, Color32::from_rgb(34, 31, 46));
    let src = ModSource::BAR[page.min(ModSource::BAR.len() - 1)];
    let color = source_color(src);
    let graph = panel.rect(224.0, y + 10.0, 420.0, PAGE_H - 20.0);
    match src {
        ModSource::M1 | ModSource::M2 | ModSource::M3 | ModSource::M4 => lfo_page(ui, panel, painter, setter, p, shared, page, y, graph, color),
        ModSource::A1 | ModSource::A2 => adsr_page(ui, panel, painter, setter, p, shared, src == ModSource::A2, y, graph, color),
        ModSource::Am => {
            panel.text(painter, 24.0, y + 20.0, Align2::LEFT_CENTER, "AM  AMPLITUDE", panel.font(11.0), color);
            panel.text(painter, 24.0, y + 42.0, Align2::LEFT_CENTER, "Follows the voice's level,", panel.font(8.0), DIM);
            panel.text(painter, 24.0, y + 56.0, Align2::LEFT_CENTER, "like an envelope follower.", panel.font(8.0), DIM);
            history_graph(painter, graph, &histories.am, color, true);
            knob(ui, panel, painter, setter, &p.am_attack, (720.0, y + 66.0), 46.0, "ATTACK", &[]);
            knob(ui, panel, painter, setter, &p.am_release, (810.0, y + 66.0), 46.0, "RELEASE", &[]);
            knob(ui, panel, painter, setter, &p.am_level, (920.0, y + 66.0), 50.0, "LEVEL", &["0", "2"]);
        }
        ModSource::Pt => {
            panel.text(painter, 24.0, y + 20.0, Align2::LEFT_CENTER, "PT  PITCH", panel.font(11.0), color);
            panel.text(painter, 24.0, y + 42.0, Align2::LEFT_CENTER, "Follows the voice's pitch: C3 is 0,", panel.font(8.0), DIM);
            panel.text(painter, 24.0, y + 56.0, Align2::LEFT_CENTER, "two octaves either way is full scale.", panel.font(8.0), DIM);
            panel.text(painter, 24.0, y + 70.0, Align2::LEFT_CENTER, "Offset moves the reference note.", panel.font(8.0), DIM);
            history_graph(painter, graph, &histories.pt, color, false);
            knob(ui, panel, painter, setter, &p.pt_smooth, (720.0, y + 66.0), 46.0, "SMOOTH", &[]);
            knob(ui, panel, painter, setter, &p.pt_offset, (810.0, y + 66.0), 46.0, "OFFSET", &["-1", "+1"]);
            knob(ui, panel, painter, setter, &p.pt_level, (920.0, y + 66.0), 50.0, "LEVEL", &["0", "2"]);
        }
        _ => {
            panel.text(painter, 24.0, y + 20.0, Align2::LEFT_CENTER, "SP  SPREADER", panel.font(11.0), color);
            panel.text(painter, 24.0, y + 40.0, Align2::LEFT_CENTER, "MODE", panel.font(7.0), DIM);
            stepper(ui, panel, setter, &p.sp_mode, Rect::from_min_size(pos2(24.0, y + 48.0), vec2(180.0, 22.0)), &p.sp_mode.to_string());
            panel.text(painter, 24.0, y + 82.0, Align2::LEFT_CENTER, "TRIGGER", panel.font(7.0), DIM);
            stepper(ui, panel, setter, &p.sp_trigger, Rect::from_min_size(pos2(24.0, y + 90.0), vec2(180.0, 22.0)), &p.sp_trigger.to_string());
            panel.text(painter, 24.0, y + 126.0, Align2::LEFT_CENTER, "Each note gets its own value", panel.font(7.5), DIM);
            spread_graph(painter, graph, p, color);
            knob(ui, panel, painter, setter, &p.sp_spread, (720.0, y + 66.0), 46.0, "SPREAD", &[]);
            knob(ui, panel, painter, setter, &p.sp_level, (810.0, y + 66.0), 46.0, "LEVEL", &[]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lfo_page(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BHarmonyParams, shared: &Shared, i: usize, y: f32, graph: Rect, color: Color32) {
    let l = p.lfo(i);
    let seq = l.kind.value() == LfoKind::Seq;
    if choice(ui, panel, painter, Rect::from_min_size(pos2(24.0, y + 10.0), vec2(56.0, 20.0)), "LFO", !seq, color) {
        set(setter, &l.kind, LfoKind::Lfo);
    }
    if choice(ui, panel, painter, Rect::from_min_size(pos2(84.0, y + 10.0), vec2(56.0, 20.0)), "SEQ", seq, color) {
        set(setter, &l.kind, LfoKind::Seq);
    }
    panel.text(painter, 150.0, y + 20.0, Align2::LEFT_CENTER, ModSource::BAR[i].label(), panel.font(12.0), color);
    panel.text(painter, 24.0, y + 40.0, Align2::LEFT_CENTER, "TRIGGER", panel.font(7.0), DIM);
    stepper(ui, panel, setter, &l.trigger, Rect::from_min_size(pos2(70.0, y + 32.0), vec2(134.0, 18.0)), &l.trigger.to_string());
    panel.text(painter, 24.0, y + 62.0, Align2::LEFT_CENTER, "MODE", panel.font(7.0), DIM);
    stepper(ui, panel, setter, &l.mode, Rect::from_min_size(pos2(70.0, y + 54.0), vec2(134.0, 18.0)), &l.mode.to_string());
    if seq {
        panel.text(painter, 24.0, y + 84.0, Align2::LEFT_CENTER, "STEPS", panel.font(7.0), DIM);
        stepper(ui, panel, setter, &l.steps, Rect::from_min_size(pos2(70.0, y + 76.0), vec2(134.0, 18.0)), &l.steps.to_string());
    } else {
        panel.text(painter, 24.0, y + 84.0, Align2::LEFT_CENTER, "SHAPE", panel.font(7.0), DIM);
        stepper(ui, panel, setter, &l.shape, Rect::from_min_size(pos2(70.0, y + 76.0), vec2(134.0, 18.0)), &l.shape.to_string());
    }
    if button(ui, panel, painter, Rect::from_min_size(pos2(24.0, y + 102.0), vec2(86.0, 18.0)), "CLEAR", if seq { "Set every step to 0" } else { "Flatten the shape (draw a new one)" }) {
        if seq {
            for s in &l.seq {
                set(setter, &s.step, 0);
            }
        } else {
            if let Ok(mut d) = p.drawn.write() {
                d[i] = [0.0; DRAW_POINTS];
            }
            set(setter, &l.shape, LfoShape::Custom);
        }
    }
    panel.text(painter, 118.0, y + 111.0, Align2::LEFT_CENTER, if seq { "click steps to set" } else { "draw on the graph" }, panel.font(7.0), DIM);
    panel.text(painter, 24.0, y + 132.0, Align2::LEFT_CENTER, if seq { "Steps: semitones at 100% on Pitch" } else { "" }, panel.font(7.0), DIM);

    // The graph: one cycle, with the playhead
    graph_frame(painter, graph, color);
    let drawn = p.drawn.read().map(|d| d[i]).unwrap_or([0.0; DRAW_POINTS]);
    let settings: LfoSettings = crate::lfo_settings(l, &drawn, 120.0);
    let resp = ui.allocate_rect(graph, Sense::click_and_drag()).on_hover_text(if seq { "Click or drag to set steps" } else { "Draw a shape" });
    if seq {
        let steps = settings.steps;
        let w = graph.width() / steps as f32;
        for k in 0..steps {
            let v = settings.seq[k] / PITCH_SPAN;
            let x = graph.left() + k as f32 * w;
            let bar = Rect::from_two_pos(pos2(x + 2.0, graph.center().y), pos2(x + w - 2.0, y_in(graph, v)));
            painter.rect_filled(bar, CornerRadius::same(2), color.gamma_multiply(0.7));
            if settings.seq[k] != 0.0 {
                painter.text(pos2(x + w * 0.5, if v > 0.0 { bar.top() - 7.0 } else { bar.bottom() + 7.0 }), Align2::CENTER_CENTER, format!("{:+}", settings.seq[k] as i32), egui::FontId::proportional(panel.len(7.5)), INK);
            }
        }
        if resp.is_pointer_button_down_on() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let k = (((pos.x - graph.left()) / w) as usize).min(steps - 1);
                let v = (value_of(graph, pos.y) * PITCH_SPAN).round() as i32;
                if l.seq[k].step.value() != v {
                    set(setter, &l.seq[k].step, v);
                }
            }
        }
    } else {
        // Random shapes are drawn with a fixed pattern
        let pts: Vec<Pos2> = (0..=160)
            .map(|k| {
                let u = k as f32 / 160.0;
                let cyc = (u * 4.0) as usize;
                let rand = [[0.6, -0.4], [-0.4, 0.9], [0.9, -0.8], [-0.8, 0.3]][cyc.min(3)];
                let v = match settings.shape {
                    LfoShape::SampleHold | LfoShape::SmoothRandom => settings.value_at((u * 4.0).fract(), rand),
                    _ => settings.value_at(u, [0.0; 2]),
                };
                pos2(graph.left() + u * graph.width(), y_in(graph, v))
            })
            .collect();
        polyline(painter, pts, color, panel.len(2.0));
        // Drawing turns the shape into a drawn one, starting from what was there
        if resp.drag_started() || resp.clicked() {
            if l.shape.value() != LfoShape::Custom {
                if let Ok(mut d) = p.drawn.write() {
                    for (k, v) in d[i].iter_mut().enumerate() {
                        *v = settings.value_at(k as f32 / DRAW_POINTS as f32, [0.0; 2]);
                    }
                }
                set(setter, &l.shape, LfoShape::Custom);
            }
        }
        if resp.is_pointer_button_down_on() {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let k = (((pos.x - graph.left()) / graph.width() * DRAW_POINTS as f32) as usize).min(DRAW_POINTS - 1);
                if let Ok(mut d) = p.drawn.write() {
                    d[i][k] = value_of(graph, pos.y);
                }
            }
        }
    }
    let u = shared.lfo_pos[i].load(Ordering::Relaxed).clamp(0.0, 1.0);
    let x = graph.left() + u * graph.width();
    painter.line_segment([pos2(x, graph.top()), pos2(x, graph.bottom())], Stroke::new(1.5, Color32::WHITE));
    let v = shared.mod_values[i].load(Ordering::Relaxed);
    painter.circle_filled(pos2(x, y_in(graph, v / settings.level.max(1e-3))), panel.len(3.0), Color32::WHITE);

    // Rate and the rest
    let ky = y + 62.0;
    if l.sync.value() {
        stepper(ui, panel, setter, &l.note, Rect::from_min_size(pos2(680.0, ky - 11.0), vec2(80.0, 22.0)), &l.note.to_string());
        panel.label(painter, 720.0, ky + 30.0, "RATE", 8.0, INK);
    } else {
        knob(ui, panel, painter, setter, &l.rate, (720.0, ky), 46.0, "RATE", &[]);
    }
    LampButton::new(&l.sync, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(700.0, y + 116.0, 40.0, 16.0)).on_hover_text("Rate in note values (a cycle, or a step in SEQ)");
    knob(ui, panel, painter, setter, &l.phase, (810.0, ky), 46.0, "PHASE", &[]);
    knob(ui, panel, painter, setter, &l.warp, (900.0, ky), 46.0, "WARP", &[]);
    knob(ui, panel, painter, setter, &l.smooth, (990.0, ky), 46.0, "SMOOTH", &[]);
    knob(ui, panel, painter, setter, &l.level, (1080.0, ky), 52.0, "LEVEL", &[]);
}

/// The envelope's shape: attack, decay, a held sustain and the release.
#[allow(clippy::too_many_arguments)]
fn adsr_page(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BHarmonyParams, shared: &Shared, two: bool, y: f32, graph: Rect, color: Color32) {
    let (a, d, s, r, ac, dc, rc) = if two {
        (&p.a2_attack, &p.a2_decay, &p.a2_sustain, &p.a2_release, &p.a2_attack_curve, &p.a2_decay_curve, &p.a2_release_curve)
    } else {
        (&p.a1_attack, &p.a1_decay, &p.a1_sustain, &p.a1_release, &p.a1_attack_curve, &p.a1_decay_curve, &p.a1_release_curve)
    };
    panel.text(painter, 24.0, y + 20.0, Align2::LEFT_CENTER, if two { "A2  ADSR 2" } else { "A1  ADSR 1" }, panel.font(11.0), color);
    panel.text(painter, 24.0, y + 42.0, Align2::LEFT_CENTER, "Triggered by incoming notes", panel.font(8.0), DIM);
    panel.text(painter, 24.0, y + 56.0, Align2::LEFT_CENTER, "(MIDI, the keyboard or generated).", panel.font(8.0), DIM);
    if !two {
        panel.text(painter, 24.0, y + 76.0, Align2::LEFT_CENTER, "Also shapes the Notes harmonies' level.", panel.font(8.0), DIM);
    }
    panel.text(painter, 24.0, y + 96.0, Align2::LEFT_CENTER, "Curves: 1 linear, below exponential,", panel.font(7.5), DIM);
    panel.text(painter, 24.0, y + 108.0, Align2::LEFT_CENTER, "above logarithmic.", panel.font(7.5), DIM);

    graph_frame(painter, graph, color);
    let bend = |t: f32, c: f32| if (c - 1.0).abs() < 1e-3 { t } else { t.clamp(0.0, 1.0).powf(1.0 / c) };
    // Times on a log-ish scale so short and long envelopes both read
    let span = |ms: f32| (ms.max(0.1).log10() + 1.5).max(0.2);
    let (ta, td, tr) = (span(a.value()), span(d.value()), span(r.value()));
    let hold = (ta + td + tr) * 0.35;
    let total = ta + td + hold + tr;
    let x_at = |t: f32| graph.left() + 4.0 + t / total * (graph.width() - 8.0);
    let level_y = |v: f32| graph.bottom() - 4.0 - v * (graph.height() - 8.0);
    let sus = s.value();
    let mut pts = Vec::new();
    for k in 0..=40 {
        let t = k as f32 / 40.0;
        pts.push(pos2(x_at(t * ta), level_y(bend(t, ac.value()))));
    }
    for k in 0..=40 {
        let t = k as f32 / 40.0;
        pts.push(pos2(x_at(ta + t * td), level_y(sus + (1.0 - sus) * bend(1.0 - t, dc.value()))));
    }
    pts.push(pos2(x_at(ta + td + hold), level_y(sus)));
    for k in 0..=40 {
        let t = k as f32 / 40.0;
        pts.push(pos2(x_at(ta + td + hold + t * tr), level_y(sus * bend(1.0 - t, rc.value()))));
    }
    polyline(painter, pts, color, panel.len(2.0));
    let live = shared.mod_values[if two { 5 } else { 4 }].load(Ordering::Relaxed);
    painter.circle_filled(pos2(graph.right() - 10.0, level_y(live)), panel.len(4.0), Color32::WHITE);

    let ky = y + 62.0;
    knob(ui, panel, painter, setter, a, (700.0, ky), 42.0, "ATTACK", &[]);
    knob(ui, panel, painter, setter, ac, (764.0, ky), 34.0, "CURVE", &[]);
    knob(ui, panel, painter, setter, d, (834.0, ky), 42.0, "DECAY", &[]);
    knob(ui, panel, painter, setter, dc, (898.0, ky), 34.0, "CURVE", &[]);
    knob(ui, panel, painter, setter, s, (962.0, ky), 42.0, "SUSTAIN", &[]);
    knob(ui, panel, painter, setter, r, (1032.0, ky), 42.0, "RELEASE", &[]);
    knob(ui, panel, painter, setter, rc, (1096.0, ky), 34.0, "CURVE", &[]);
}

fn history_graph(painter: &Painter, graph: Rect, h: &VecDeque<f32>, color: Color32, unipolar: bool) {
    graph_frame(painter, graph, color);
    if h.len() < 2 {
        return;
    }
    let pts: Vec<Pos2> = h
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let x = graph.left() + k as f32 / (HISTORY - 1) as f32 * graph.width();
            let y = if unipolar { graph.bottom() - 4.0 - (v / 2.0).clamp(0.0, 1.0) * (graph.height() - 8.0) } else { y_in(graph, *v) };
            pos2(x, y)
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(2.0, color)));
}

/// The spreader's positions for the first eight notes.
fn spread_graph(painter: &Painter, graph: Rect, p: &BHarmonyParams, color: Color32) {
    graph_frame(painter, graph, color);
    let scale = p.sp_spread.value() / 100.0 * p.sp_level.value();
    let values: [f32; 8] = match p.sp_mode.value() {
        SpreadMode::Outward => OUTWARD,
        SpreadMode::Inward => INWARD,
        SpreadMode::Random => [0.7, -0.3, 0.1, -0.9, 0.5, -0.6, 0.9, -0.1],
    };
    let w = graph.width() / 8.0;
    for (k, v) in values.iter().enumerate() {
        let x = graph.left() + (k as f32 + 0.5) * w;
        let yv = y_in(graph, v * scale);
        painter.line_segment([pos2(x, graph.center().y), pos2(x, yv)], Stroke::new(3.0, color.gamma_multiply(0.7)));
        painter.circle_filled(pos2(x, yv), 6.0, color);
        painter.text(pos2(x, graph.bottom() - 8.0), Align2::CENTER_CENTER, format!("{}", k + 1), egui::FontId::proportional(9.0), DIM);
    }
    if p.sp_mode.value() == SpreadMode::Random {
        painter.text(pos2(graph.center().x, graph.top() + 10.0), Align2::CENTER_CENTER, "random per note", egui::FontId::proportional(10.0), DIM);
    }
}
