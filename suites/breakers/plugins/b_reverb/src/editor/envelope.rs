//! The main display: the decay envelope with early reflections and input echoes, and handles
//! for Build Up, the X point and Reverb Time.

use crate::engine::echo_taps;
use crate::ir::{balance_gains, er_model, tail_envelope, IrSettings};
use crate::params::BReverbParams;
use egui::{pos2, vec2, Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui};
use nice_plug::prelude::*;

pub const TOP_DB: f32 = 12.0;
pub const BOTTOM_DB: f32 = -120.0;

const WEDGE_TOP: Color32 = Color32::from_rgb(255, 150, 40);
const WEDGE_BOTTOM: Color32 = Color32::from_rgb(120, 50, 10);
const ER_COLOR: Color32 = Color32::from_rgb(255, 214, 90);
const ECHO_COLOR: Color32 = Color32::from_rgb(235, 235, 235);
const GRID: Color32 = Color32::from_gray(60);

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Buildup,
    X,
    End,
}

pub struct View {
    pub rect: Rect,
    /// Seconds across the display.
    pub zoom: f32,
    pub predelay: f32,
}

impl View {
    fn x(&self, t: f32) -> f32 {
        self.rect.left() + (t / self.zoom) * self.rect.width()
    }

    fn t(&self, x: f32) -> f32 {
        (x - self.rect.left()) / self.rect.width() * self.zoom
    }

    fn y(&self, db: f32) -> f32 {
        let f = (TOP_DB - db.clamp(BOTTOM_DB, TOP_DB)) / (TOP_DB - BOTTOM_DB);
        self.rect.top() + f * self.rect.height()
    }

    fn db(&self, y: f32) -> f32 {
        TOP_DB - (y - self.rect.top()) / self.rect.height() * (TOP_DB - BOTTOM_DB)
    }
}

fn nice_step(span: f32) -> f32 {
    for s in [0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0] {
        if span / s <= 6.0 {
            return s;
        }
    }
    5.0
}

/// Draws the display and handles dragging. Returns the new zoom (mouse wheel).
pub fn show(ui: &mut Ui, view: &View, setter: &ParamSetter, params: &BReverbParams, s: &IrSettings, bpm: f32) -> f32 {
    let rect = view.rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_rgb(12, 13, 16));

    // Time grid
    let step = nice_step(view.zoom);
    let mut t = 0.0;
    while t <= view.zoom + 1e-4 {
        let x = view.x(t);
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, GRID));
        painter.text(pos2(x + 3.0, rect.top() + 2.0), Align2::LEFT_TOP, format!("{t:.3}Sec"), FontId::proportional(10.0), Color32::from_gray(150));
        t += step;
    }
    for db in [0.0, -60.0] {
        let y = view.y(db);
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, GRID));
    }

    // Envelope wedge (mid band), starting after the pre-delay
    let (er_gain, tail_gain) = balance_gains(s.balance);
    let points = 240;
    let mut mesh = Mesh::default();
    let mut outline = Vec::with_capacity(points + 1);
    for i in 0..=points {
        let t = i as f32 / points as f32 * s.time;
        let a = tail_envelope(t, s.time, s) * tail_gain;
        let db = 20.0 * a.max(1e-7).log10();
        let x = view.x(view.predelay + t);
        let top = pos2(x, view.y(db));
        outline.push(top);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(top, WEDGE_TOP.gamma_multiply(0.85));
        mesh.colored_vertex(pos2(x, rect.bottom()), WEDGE_BOTTOM.gamma_multiply(0.6));
        if i > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base + 1, base);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::line(outline, Stroke::new(1.5, WEDGE_TOP)));

    // Early reflections
    for r in er_model(s.er_select, s.size) {
        let x = view.x(view.predelay + r.time_ms * 0.001);
        let db = 20.0 * (r.gain * er_gain * 1.6).max(1e-7).log10();
        painter.line_segment([pos2(x, view.y(db)), pos2(x, rect.bottom())], Stroke::new(3.0, ER_COLOR));
    }
    // Input echoes (discrete ones show at their own times)
    if params.ie_on.value() {
        let level = params.ie_discrete.value().max(params.ie_diffused.value());
        for &(beats, gain, _) in echo_taps(params.ie_type.value()) {
            let x = view.x(beats * 60.0 / bpm);
            let db = level + 20.0 * gain.log10();
            painter.line_segment([pos2(x, view.y(db)), pos2(x, rect.bottom())], Stroke::new(2.0, ECHO_COLOR));
        }
    }

    // Handles
    let mirror = |t: f32| if s.reverse { s.time - t } else { t };
    let handles = [
        (Handle::Buildup, pos2(view.x(view.predelay + s.buildup), view.y(0.0))),
        (Handle::X, pos2(view.x(view.predelay + mirror(s.x_time * s.time)), view.y(s.x_gain))),
        (Handle::End, pos2(view.x(view.predelay + s.time), view.y(BOTTOM_DB) - 6.0)),
    ];
    let id = ui.make_persistent_id("envelope_drag");
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let pointer = response.hover_pos();
    let nearest = |p: Pos2| handles.iter().filter(|(_, h)| h.distance(p) < 12.0).min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p))).map(|(k, _)| *k);
    if response.drag_started() {
        if let Some(h) = response.interact_pointer_pos().and_then(nearest) {
            match h {
                Handle::Buildup => setter.begin_set_parameter(&params.buildup),
                Handle::X => {
                    setter.begin_set_parameter(&params.x_time);
                    setter.begin_set_parameter(&params.x_gain);
                }
                Handle::End => setter.begin_set_parameter(&params.time),
            }
            ui.data_mut(|d| d.insert_temp(id, Some(h)));
        }
    }
    let dragging: Option<Handle> = ui.data(|d| d.get_temp(id)).flatten();
    if let (Some(h), Some(p)) = (dragging, response.interact_pointer_pos()) {
        if response.dragged() {
            let t = (view.t(p.x) - view.predelay).max(0.0);
            match h {
                Handle::Buildup => setter.set_parameter(&params.buildup, t.min(2.0)),
                Handle::X => {
                    let xt = (mirror(t) / s.time * 100.0).clamp(0.0, 100.0);
                    setter.set_parameter(&params.x_time, xt);
                    setter.set_parameter(&params.x_gain, view.db(p.y).clamp(-120.0, 12.0));
                }
                Handle::End => setter.set_parameter(&params.time, t.clamp(0.1, crate::params::MAX_TIME)),
            }
        }
    }
    if response.drag_stopped() {
        match dragging {
            Some(Handle::Buildup) => setter.end_set_parameter(&params.buildup),
            Some(Handle::X) => {
                setter.end_set_parameter(&params.x_time);
                setter.end_set_parameter(&params.x_gain);
            }
            Some(Handle::End) => setter.end_set_parameter(&params.time),
            None => {}
        }
        ui.data_mut(|d| d.insert_temp::<Option<Handle>>(id, None));
    }
    let hot = dragging.or_else(|| pointer.and_then(nearest));
    for (k, p) in handles {
        let active = hot == Some(k);
        painter.circle_filled(p, if active { 7.0 } else { 5.5 }, Color32::from_gray(235));
        painter.circle_stroke(p, if active { 7.0 } else { 5.5 }, Stroke::new(1.5, Color32::from_gray(30)));
    }
    if let Some(k) = hot {
        let text = match k {
            Handle::Buildup => format!("Build Up {:.3} s", s.buildup),
            Handle::X => format!("X {:.0} % / {:.1} dB", s.x_time * 100.0, s.x_gain),
            Handle::End => format!("Reverb Time {:.2} s", s.time),
        };
        painter.text(rect.right_top() + vec2(-6.0, 4.0), Align2::RIGHT_TOP, text, FontId::proportional(11.0), Color32::from_gray(230));
    }

    // Mouse wheel zooms
    let mut zoom = view.zoom;
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            zoom = (zoom * (1.0 - scroll * 0.004)).clamp(0.3, 12.0);
        }
    }
    zoom
}

/// A small picture of an ER pattern (reflection times and levels).
pub fn er_picture(ui: &Ui, rect: Rect, select: usize, size: f32) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_rgb(12, 13, 16));
    let refl = er_model(select, size);
    let span = refl.iter().map(|r| r.time_ms).fold(1.0f32, f32::max) * 1.1;
    let peak = refl.iter().map(|r| r.gain).fold(1e-6f32, f32::max);
    for r in refl {
        let x = rect.left() + 3.0 + r.time_ms / span * (rect.width() - 6.0);
        let h = (r.gain / peak) * (rect.height() - 4.0);
        painter.line_segment([pos2(x, rect.bottom() - 2.0), pos2(x, rect.bottom() - 2.0 - h)], Stroke::new(2.0, ER_COLOR));
    }
}
