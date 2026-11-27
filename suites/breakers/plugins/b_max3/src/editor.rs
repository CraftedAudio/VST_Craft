//! The B-Max3 front panel: a black rack unit with amber meters, in the family of B-Max2.
//!
//! The rack: Threshold and Out Ceiling are triangles beside the input and output meters, with
//! a link handle between them that moves both together; the attenuation meter has a peak-hold
//! readout. On the right the master Release (knob and readout), the release behavior, the
//! Profile selector and the ADVANCED switch, then the requantizer.
//!
//! ADVANCED folds the multiband controls out under the rack: the gain/frequency graph (live
//! gain line, its smoothed ghost and the peak-hold line; band markers to drag, up/down for the
//! linked Gain and Priority, left/right to move the band; crossover markers along the bottom),
//! the four crossover readouts, Separation, and a strip per band with its meter, Gain, a
//! Gain/Priority link handle, Priority, Release and Solo.

use crate::params::{BMax3Params, BehaviorType, DitherType, Profile, ShapingType};
use crate::Shared;
use breakers_dsp::multimax::{self, BANDS, XOVER_MIN_RATIO, XOVER_RANGES};
use breakers_kit::controls::{DialScale, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::epaint::{Mesh, Vertex};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RACK: Vec2 = vec2(1000.0, 400.0);
/// The multiband section's height when folded out.
const ADV_H: f32 = 370.0;
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(24, 24, 26), ink: Color32::from_rgb(214, 210, 200), accent: Color32::from_rgb(240, 170, 50), finish: Finish::Brushed, corner: 6.0 };
const AMBER: Color32 = Color32::from_rgb(250, 176, 52);
const RED: Color32 = Color32::from_rgb(255, 70, 46);
const DIM: Color32 = Color32::from_rgb(130, 126, 118);
const INSET: Color32 = Color32::from_rgb(12, 12, 13);
const WELL: Color32 = Color32::from_rgb(18, 18, 20);
const READOUT: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(250, 176, 52), ghost: 0.07, background: Color32::from_rgb(10, 8, 6), digits: 5, slant: 0.0 };
/// One color per band (graph markers and strips).
const BAND_COLORS: [Color32; BANDS] = [
    Color32::from_rgb(232, 86, 64),
    Color32::from_rgb(112, 196, 80),
    Color32::from_rgb(178, 98, 226),
    Color32::from_rgb(232, 200, 72),
    Color32::from_rgb(70, 168, 228),
];
const GAIN_LINE: Color32 = Color32::from_rgb(255, 150, 40);
const GHOST: Color32 = Color32::from_rgb(70, 140, 190);
const PEAK_LINE: Color32 = Color32::from_rgb(40, 90, 150);

/// The rack's meters cover 30 dB.
const RANGE: f32 = 30.0;
const METER_TOP: f32 = 86.0;
const METER_H: f32 = 236.0;

/// The graph's ranges.
const FMIN: f32 = 16.0;
const FMAX: f32 = 20_000.0;
const DB_TOP: f32 = 12.0;
const DB_BOT: f32 = -24.0;
/// Band strip meters: band level relative to the threshold.
const BAND_TOP_DB: f32 = 6.0;
const BAND_BOT_DB: f32 = -24.0;

fn design(advanced: bool) -> Vec2 {
    vec2(RACK.x, RACK.y + if advanced { ADV_H } else { 0.0 })
}

pub fn default_state() -> Arc<EguiEditorState> {
    // Opens at the width that also fits the multiband section, since showing it keeps the width
    let scale = craft_gui::window::open_scale(design(true), TOOLBAR);
    craft_gui::window::editor_state(RACK * scale, TOOLBAR)
}

pub fn create(params: Arc<BMax3Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BMax3Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    // Debug builds only: open the multiband section at startup, for screenshots
    if cfg!(debug_assertions) && std::env::var_os("FP_ADVANCED").is_some() {
        params.advanced.store(true, Ordering::Relaxed);
    }
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Max3").with_resize_hint(hint),
        BMax3Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: [-150.0; 2],
            output: [-150.0; 2],
            att: 0.0,
            input_hold: -150.0,
            output_hold: -150.0,
            att_hold: 0.0,
            band_gr: [0.0; BANDS],
            ghost: [0.0; BANDS],
            peak_gr: [0.0; BANDS],
            band_level: [-150.0; BANDS],
            solo: 0,
            drag: None,
            last_frame: Instant::now(),
        },
    )
}

/// What a drag on the graph or a link handle moves.
#[derive(Debug, Clone, Copy, PartialEq)]
enum DragKind {
    /// A band marker; the axis is chosen by the first movement.
    Band(usize, Option<Axis>),
    Crossover(usize),
    /// The Threshold/Ceiling link handle.
    Levels,
    /// A band's Gain/Priority link handle.
    GainPriority(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    Vertical,
    Horizontal,
}

/// A drag in progress. `start` and `now` hold the dragged values: (gain, priority) for a band
/// or a link, the four crossovers for a crossover or a horizontal band drag. The display
/// draws `now` until the drag ends, since the host reports changes back a block later.
#[derive(Debug, Clone, Copy)]
struct Drag {
    kind: DragKind,
    origin: Pos2,
    start: [f32; 4],
    now: [f32; 4],
}

pub struct BMax3Editor {
    params: Arc<BMax3Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels (dBFS) with fall-back, and the attenuation (dB).
    input: [f32; 2],
    output: [f32; 2],
    att: f32,
    /// Peak holds for the readouts (click to reset).
    input_hold: f32,
    output_hold: f32,
    att_hold: f32,
    /// Per band reduction (dB): live with fall-back, the smoothed ghost and the peak hold.
    band_gr: [f32; BANDS],
    ghost: [f32; BANDS],
    peak_gr: [f32; BANDS],
    /// Per band level relative to the threshold (dB), with fall-back.
    band_level: [f32; BANDS],
    solo: u8,
    drag: Option<Drag>,
    last_frame: Instant,
}

impl NiceEguiApp for BMax3Editor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        // Solo is a monitoring aid: never leave a band soloed with nobody looking
        self.solo = 0;
        self.shared.solo.store(0, Ordering::Relaxed);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let active = self.read_meters(dt);
        let advanced = self.params.advanced.load(Ordering::Relaxed);
        let size = design(advanced);

        let params = self.params.clone();
        ResizableWindow::new("b_max3").min_size(size * 0.55 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(8));
            let whole = Panel::fit(area, size);
            let rack_area = Rect::from_min_max(whole.rect.min, whole.pos(RACK.x, RACK.y));
            self.rack(ui, &Panel::fit(rack_area, RACK), &setter, &params);
            if advanced {
                let adv_area = Rect::from_min_max(whole.pos(0.0, RACK.y), whole.rect.max);
                self.multiband(ui, &Panel::fit(adv_area, vec2(RACK.x, ADV_H)), &setter, &params);
            }
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, design(self.params.advanced.load(Ordering::Relaxed)), TOOLBAR);
        if active || self.undo.is_pending() || self.drag.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

// --- Drawing helpers ------------------------------------------------------------------------

/// The y position (design units) of a level `db` (0 at the top, -30 at the bottom).
fn meter_y(db: f32) -> f32 {
    METER_TOP + (-db / RANGE).clamp(0.0, 1.0) * METER_H
}

/// An LED-style bar meter filling up from the bottom to `db` (0 at the top).
fn level_bar(painter: &Painter, panel: &Panel, x: f32, w: f32, db: f32) {
    let segments = 30;
    let seg_h = METER_H / segments as f32;
    painter.rect_filled(panel.rect(x - 2.0, METER_TOP - 2.0, w + 4.0, METER_H + 4.0), 2.0, INSET);
    for k in 0..segments {
        let top_db = -(k as f32) * RANGE / segments as f32;
        let lit = db > top_db - RANGE / segments as f32;
        let color = if k == 0 { RED } else { AMBER };
        let r = panel.rect(x, METER_TOP + k as f32 * seg_h + 0.6, w, seg_h - 1.2);
        painter.rect_filled(r, 1.0, if lit { color } else { color.gamma_multiply(0.09) });
    }
}

/// The attenuation meter: lights downward from the top by `gr` dB.
fn attenuation_bar(painter: &Painter, panel: &Panel, x: f32, w: f32, gr: f32) {
    let segments = 30;
    let seg_h = METER_H / segments as f32;
    painter.rect_filled(panel.rect(x - 2.0, METER_TOP - 2.0, w + 4.0, METER_H + 4.0), 2.0, INSET);
    for k in 0..segments {
        let lit = gr > k as f32 * RANGE / segments as f32 + 0.05;
        let r = panel.rect(x, METER_TOP + k as f32 * seg_h + 0.6, w, seg_h - 1.2);
        painter.rect_filled(r, 1.0, if lit { RED } else { RED.gamma_multiply(0.09) });
    }
}

/// dB marks beside a meter.
fn scale(painter: &Painter, panel: &Panel, x: f32, labels_right: bool) {
    for db in (0..=30).step_by(3) {
        let y = meter_y(-(db as f32));
        let (a, b) = if labels_right { (x, x + 4.0) } else { (x - 4.0, x) };
        painter.line_segment([panel.pos(a, y), panel.pos(b, y)], Stroke::new(panel.len(1.0), DIM));
        if db % 6 == 0 {
            let align = if labels_right { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
            let tx = if labels_right { x + 7.0 } else { x - 7.0 };
            panel.text(painter, tx, y, align, &format!("{db}"), panel.font(8.0), DIM);
        }
    }
}

/// A draggable triangle setting a level parameter (0 .. -30 dB) beside a meter. `right` points
/// it right (sitting to the left of the meter).
#[allow(clippy::too_many_arguments)]
fn triangle(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, x: f32, right: bool, tip: &str) {
    let y = meter_y(param.value());
    let (w, h) = (16.0, 18.0);
    let hit = panel.rect(x - 4.0, METER_TOP - 10.0, w + 8.0, METER_H + 20.0);
    let resp = ui.allocate_rect(hit, Sense::click_and_drag()).on_hover_text(tip);
    if resp.drag_started() {
        setter.begin_set_parameter(param);
    }
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let design_y = (pos.y - panel.rect.top()) / panel.scale;
            let db = (-(design_y - METER_TOP) / METER_H * RANGE).clamp(-RANGE, 0.0);
            setter.set_parameter(param, (db * 10.0).round() / 10.0);
        }
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if resp.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, 0.0);
        setter.end_set_parameter(param);
    }
    let pts = if right {
        vec![panel.pos(x, y - h * 0.5), panel.pos(x + w, y), panel.pos(x, y + h * 0.5)]
    } else {
        vec![panel.pos(x + w, y - h * 0.5), panel.pos(x, y), panel.pos(x + w, y + h * 0.5)]
    };
    let color = if resp.hovered() || resp.dragged() { Color32::WHITE } else { FACEPLATE.ink };
    painter.add(Shape::convex_polygon(pts, color, Stroke::new(panel.len(1.0), Color32::from_black_alpha(160))));
}

/// A peak readout (click to reset). Returns true when clicked.
fn peak_readout(ui: &mut Ui, painter: &Painter, rect: Rect, db: f32, gr: bool) -> bool {
    let text = if gr {
        if db < 0.05 { "0.0".to_owned() } else { format!("-{db:.1}") }
    } else if db < -99.0 {
        "-INF".to_owned()
    } else {
        format!("{db:.1}")
    };
    let display = SegmentDisplay { digits: 5, on: if !gr && db > -0.05 { RED } else { AMBER }, ..READOUT };
    display.paint(painter, rect, &text);
    ui.allocate_rect(rect, Sense::click()).on_hover_text("Peak hold: click to reset").clicked()
}

/// A lettered display box that steps through choices: returns +1 on click, -1 on right-click.
fn cycle_box(ui: &mut Ui, panel: &Panel, painter: &Painter, x: f32, y: f32, w: f32, label: &str, text: &str, tip: &str) -> i32 {
    panel.text(painter, x, y, Align2::LEFT_CENTER, label, panel.font(8.0), FACEPLATE.ink);
    let r = panel.rect(x, y + 10.0, w, 26.0);
    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
    // Plain lettering: seven segments can't spell the names
    painter.rect_filled(r, CornerRadius::same(2), READOUT.background);
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::monospace(panel.len(12.0)), AMBER);
    if resp.hovered() {
        painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(panel.len(1.0), AMBER.gamma_multiply(0.6)), StrokeKind::Outside);
    }
    if resp.clicked() {
        1
    } else if resp.secondary_clicked() {
        -1
    } else {
        0
    }
}

/// A box stepping an enum parameter through its values.
#[allow(clippy::too_many_arguments)]
fn cycle<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, x: f32, y: f32, w: f32, label: &str, text: &str) {
    let delta = cycle_box(ui, panel, painter, x, y, w, label, text, "Click to step through the choices (right-click goes back)");
    if delta != 0 {
        let steps = param.step_count().unwrap_or(1).max(1) as i32;
        let index = (param.unmodulated_normalized_value() * steps as f32).round() as i32;
        let next = (index + delta).rem_euclid(steps + 1);
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, next as f32 / steps as f32);
        setter.end_set_parameter(param);
    }
}

/// A lamp button that isn't bound to a parameter.
fn lamp(ui: &mut Ui, rect: Rect, text: &str, lit: bool, color: Color32) -> Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let painter = ui.painter();
    let s = rect.width().min(rect.height());
    let corner = CornerRadius::same((s * 0.12) as u8);
    painter.rect_filled(rect.translate(vec2(0.04, 0.07) * s), corner, Color32::from_black_alpha(110));
    painter.rect_filled(rect, corner, Color32::from_gray(35));
    let cap = rect.shrink(s * if resp.is_pointer_button_down_on() { 0.12 } else { 0.08 });
    painter.rect_filled(cap, corner, if lit { color } else { color.gamma_multiply(0.22) });
    if lit {
        painter.rect_stroke(cap.expand(s * 0.06), corner, Stroke::new(s * 0.12, color.gamma_multiply(0.22)), StrokeKind::Middle);
    }
    painter.rect_filled(Rect::from_min_size(cap.min, vec2(cap.width(), cap.height() * 0.45)).shrink(s * 0.04), corner, Color32::from_white_alpha(if lit { 50 } else { 18 }));
    painter.rect_stroke(cap, corner, Stroke::new(s * 0.03, Color32::from_black_alpha(140)), StrokeKind::Inside);
    let ink = if lit { Color32::from_gray(25) } else { Color32::from_gray(170) };
    painter.text(cap.center(), Align2::CENTER_CENTER, text, FontId::proportional((s * 0.4).clamp(7.0, 13.0)), ink);
    resp
}

/// A small grip (two arrows) for a link handle.
fn grip(painter: &Painter, center: Pos2, size: f32, hot: bool, vertical: bool) {
    let r = Rect::from_center_size(center, vec2(size, size));
    painter.rect_filled(r, CornerRadius::same((size * 0.15) as u8), if hot { Color32::from_gray(90) } else { Color32::from_gray(58) });
    painter.rect_stroke(r, CornerRadius::same((size * 0.15) as u8), Stroke::new(size * 0.06, Color32::from_black_alpha(160)), StrokeKind::Inside);
    let ink = if hot { Color32::WHITE } else { FACEPLATE.ink };
    let a = size * 0.18;
    let d = size * 0.2;
    let tri = |c: Pos2, dir: Vec2| {
        let n = vec2(-dir.y, dir.x);
        Shape::convex_polygon(vec![c + dir * a, c - dir * a * 0.6 + n * a, c - dir * a * 0.6 - n * a], ink, Stroke::NONE)
    };
    if vertical {
        painter.add(tri(center - vec2(0.0, d), vec2(0.0, -1.0)));
        painter.add(tri(center + vec2(0.0, d), vec2(0.0, 1.0)));
    } else {
        painter.add(tri(center - vec2(d, 0.0), vec2(-1.0, 0.0)));
        painter.add(tri(center + vec2(d, 0.0), vec2(1.0, 0.0)));
    }
}

/// The display's approximation of the crossover low-pass `fc` at `f` (the filters are
/// linear phase, so the bands add up exactly; only the transition shape is approximated).
fn lowpass(f: f32, fc: f32, width: f32) -> f32 {
    let t = (f - fc) / width;
    if t <= -0.5 {
        1.0
    } else if t >= 0.5 {
        0.0
    } else {
        0.5 * (1.0 - (std::f32::consts::PI * t).sin())
    }
}

/// The combined response (dB) at `f` of bands at `band_db` with these crossovers.
fn response(f: f32, xovers: &[f32; 4], width: f32, band_db: &[f32; BANDS]) -> f32 {
    let lp: [f32; 4] = std::array::from_fn(|k| lowpass(f, xovers[k], width));
    let h = [lp[0], lp[1] - lp[0], lp[2] - lp[1], lp[3] - lp[2], 1.0 - lp[3]];
    let lin: f32 = (0..BANDS).map(|k| h[k] * 10f32.powf(band_db[k] / 20.0)).sum();
    20.0 * lin.max(1e-6).log10()
}

/// The frequency at the middle of band `k` (geometric).
fn band_center(k: usize, x: &[f32; 4]) -> f32 {
    let lo = if k == 0 { 25.0 } else { x[k - 1] };
    let hi = if k == BANDS - 1 { 18_000.0 } else { x[k] };
    (lo * hi).sqrt()
}

/// Limits for crossover `k` given its neighbors.
fn crossover_limits(k: usize, x: &[f32; 4]) -> (f32, f32) {
    let (lo, hi, _) = XOVER_RANGES[k];
    let lo = if k > 0 { lo.max(x[k - 1] * XOVER_MIN_RATIO) } else { lo };
    let hi = if k < 3 { hi.min(x[k + 1] / XOVER_MIN_RATIO) } else { hi };
    (lo, hi.max(lo))
}

fn set_now(setter: &ParamSetter, param: &FloatParam, value: f32) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

/// Writes a profile's settings.
fn apply_profile(setter: &ParamSetter, p: &BMax3Params, profile: Profile) {
    let d = profile.data();
    setter.begin_set_parameter(&p.profile);
    setter.set_parameter(&p.profile, profile);
    setter.end_set_parameter(&p.profile);
    for k in 0..4 {
        set_now(setter, p.crossover(k), d.crossovers[k]);
    }
    set_now(setter, &p.separation, d.separation);
    for k in 0..BANDS {
        set_now(setter, &p.band(k).priority, d.priority[k]);
        set_now(setter, &p.band(k).release, d.release[k]);
    }
    setter.begin_set_parameter(&p.behavior);
    setter.set_parameter(&p.behavior, d.behavior);
    setter.end_set_parameter(&p.behavior);
}

impl BMax3Editor {
    /// Reads the meters; returns whether anything is still moving.
    fn read_meters(&mut self, dt: f32) -> bool {
        let s = &self.shared;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        for c in 0..2 {
            let i = to_db(s.input_peak[c].swap(0.0, Ordering::Relaxed));
            let o = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            self.input[c] = i.max(self.input[c] - 24.0 * dt);
            self.output[c] = o.max(self.output[c] - 24.0 * dt);
            self.input_hold = self.input_hold.max(i);
            self.output_hold = self.output_hold.max(o);
        }
        let att = s.attenuation.swap(0.0, Ordering::Relaxed);
        self.att = att.max(self.att - 30.0 * dt);
        self.att_hold = self.att_hold.max(att);
        // The ghost follows the live line over about a second
        let follow = 1.0 - (-dt / 0.8).exp();
        for k in 0..BANDS {
            let gr = s.band_gr[k].swap(0.0, Ordering::Relaxed);
            self.band_gr[k] = gr.max(self.band_gr[k] - 30.0 * dt);
            self.ghost[k] += (self.band_gr[k] - self.ghost[k]) * follow;
            self.peak_gr[k] = self.peak_gr[k].max(gr);
            let level = to_db(s.band_level[k].swap(0.0, Ordering::Relaxed));
            self.band_level[k] = level.max(self.band_level[k] - 24.0 * dt);
        }
        self.input.iter().chain(&self.output).chain(&self.band_level).any(|l| *l > -100.0) || self.att > 0.01 || self.ghost.iter().zip(&self.band_gr).any(|(g, b)| (g - b).abs() > 0.01)
    }

    /// Gain and Priority of band `k` as shown (a drag in progress wins).
    fn shown_gain_priority(&self, p: &BMax3Params, k: usize) -> (f32, f32) {
        match self.drag {
            Some(d) if d.kind == DragKind::GainPriority(k) || matches!(d.kind, DragKind::Band(b, Some(Axis::Vertical)) if b == k) => (d.now[0], d.now[1]),
            _ => (p.band(k).gain.value(), p.band(k).priority.value()),
        }
    }

    /// The crossovers as shown (a drag in progress wins).
    fn shown_crossovers(&self, p: &BMax3Params) -> [f32; 4] {
        match self.drag {
            Some(d) if matches!(d.kind, DragKind::Crossover(_) | DragKind::Band(_, Some(Axis::Horizontal))) => d.now,
            _ => p.crossovers(),
        }
    }

    // --- The rack ---------------------------------------------------------------------------

    fn rack(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BMax3Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 500.0, 16.0, &crate::SERIES, 9.0, AMBER);
        panel.text(&painter, 28.0, 36.0, Align2::LEFT_CENTER, "B-MAX3", panel.font(22.0), ink);
        panel.text(&painter, 126.0, 40.0, Align2::LEFT_CENTER, "MULTIBAND PEAK MAXIMIZER", panel.font(9.0), AMBER);

        // The meter window
        painter.rect_filled(panel.rect(20.0, 56.0, 520.0, 330.0), (6.0 * panel.scale) as u8, WELL);

        // Threshold: the input meters with the threshold triangle on their left
        panel.label(&painter, 92.0, 70.0, "THRESHOLD", 9.0, ink);
        triangle(ui, panel, &painter, setter, &p.threshold, 38.0, true, "Threshold: drag down to limit and raise the level (double-click: 0 dB)");
        level_bar(&painter, panel, 62.0, 22.0, self.input[0]);
        level_bar(&painter, panel, 90.0, 22.0, self.input[1]);
        scale(&painter, panel, 118.0, true);
        if peak_readout(ui, &painter, panel.rect(36.0, 328.0, 96.0, 22.0), self.input_hold, false) {
            self.input_hold = -150.0;
        }
        SegmentReadout::new(&p.threshold, setter, READOUT).text(format!("{:.1}", p.threshold.value())).show(ui, panel.rect(36.0, 356.0, 96.0, 24.0)).on_hover_text("Threshold (drag)");

        // The link handle moves Threshold and Out Ceiling together
        self.levels_link(ui, panel, &painter, setter, p);

        // Out ceiling: the output meters with the ceiling triangle on their right
        panel.label(&painter, 254.0, 70.0, "OUT CEILING", 9.0, ink);
        scale(&painter, panel, 216.0, false);
        level_bar(&painter, panel, 224.0, 22.0, self.output[0]);
        level_bar(&painter, panel, 252.0, 22.0, self.output[1]);
        triangle(ui, panel, &painter, setter, &p.ceiling, 280.0, false, "Out Ceiling: the highest peak out (double-click: 0 dB)");
        if peak_readout(ui, &painter, panel.rect(206.0, 328.0, 96.0, 22.0), self.output_hold, false) {
            self.output_hold = -150.0;
        }
        SegmentReadout::new(&p.ceiling, setter, READOUT).text(format!("{:.1}", p.ceiling.value())).show(ui, panel.rect(206.0, 356.0, 96.0, 24.0)).on_hover_text("Out Ceiling (drag)");

        // Attenuation
        panel.label(&painter, 430.0, 70.0, "ATTEN", 9.0, ink);
        attenuation_bar(&painter, panel, 414.0, 32.0, self.att);
        scale(&painter, panel, 452.0, true);
        if peak_readout(ui, &painter, panel.rect(382.0, 328.0, 96.0, 22.0), self.att_hold, true) {
            self.att_hold = 0.0;
        }
        panel.label(&painter, 430.0, 368.0, "PEAK HOLD", 7.5, DIM);

        // Release, behavior, profile and the multiband switch
        painter.rect_filled(panel.rect(556.0, 56.0, 424.0, 150.0), (6.0 * panel.scale) as u8, WELL);
        panel.text(&painter, 570.0, 72.0, Align2::LEFT_CENTER, "RELEASE", panel.font(9.0), ink);
        let look = KnobLook::knurled().colors(Color32::from_gray(150), Color32::from_gray(190), Color32::from_gray(20));
        HwKnob::new(&p.release, setter).look(look).scale(DialScale::ticks(11, DIM).labels(&["0.1", "10"])).show(ui, panel.square(624.0, 142.0, 84.0)).on_hover_text("Master Release: scales every band's release");
        panel.text(&painter, 684.0, 82.0, Align2::LEFT_CENTER, "MASTER", panel.font(8.0), ink);
        SegmentReadout::new(&p.release, setter, SegmentDisplay { digits: 5, ..READOUT }).text(format!("{:.2}", p.release.value())).show(ui, panel.rect(684.0, 92.0, 104.0, 26.0)).on_hover_text("Master Release: a multiplier for the band releases (drag)");
        let behavior = match p.behavior.value() {
            BehaviorType::Arc => "ARC",
            BehaviorType::Warm => "WARM",
            BehaviorType::Scaled => "SCALED",
            BehaviorType::Aggressive => "AGGRESSIVE",
            BehaviorType::Manual => "MANUAL",
        };
        cycle(ui, panel, &painter, setter, &p.behavior, 684.0, 136.0, 104.0, "BEHAVIOR", behavior);

        // Profile: choosing one writes its settings
        let current = p.profile.value();
        let edited = !p.matches(current);
        let shown = if edited { format!("{}*", current.name().to_uppercase()) } else { current.name().to_uppercase() };
        let tip = format!("Profile: {}{}\nClick for the next profile, right-click for the previous", current.description(), if edited { "\n* settings changed since it was chosen" } else { "" });
        let delta = cycle_box(ui, panel, &painter, 812.0, 82.0, 152.0, "PROFILE", &shown, &tip);
        if delta != 0 {
            let n = Profile::ALL.len() as i32;
            let i = Profile::ALL.iter().position(|&x| x == current).unwrap_or(0) as i32;
            // A changed profile clicked forward is chosen again first
            let next = if edited && delta > 0 { i } else { (i + delta).rem_euclid(n) };
            apply_profile(setter, p, Profile::ALL[next as usize]);
        }
        let advanced = p.advanced.load(Ordering::Relaxed);
        if lamp(ui, panel.rect(812.0, 146.0, 152.0, 26.0), "ADVANCED", advanced, AMBER).on_hover_text("Fold the multiband controls out or away").clicked() {
            p.advanced.store(!advanced, Ordering::Relaxed);
        }

        // Requantizing
        painter.rect_filled(panel.rect(556.0, 216.0, 424.0, 170.0), (6.0 * panel.scale) as u8, WELL);
        panel.text(&painter, 570.0, 232.0, Align2::LEFT_CENTER, "REQUANTIZE", panel.font(9.0), ink);
        let q = format!("{} BIT", p.quantize.value().bits());
        cycle(ui, panel, &painter, setter, &p.quantize, 570.0, 254.0, 120.0, "QUANTIZE (BITS)", &q);
        let d = match p.dither.value() {
            DitherType::Type1 => "TYPE 1",
            DitherType::Type2 => "TYPE 2",
            DitherType::Off => "OFF",
        };
        cycle(ui, panel, &painter, setter, &p.dither, 706.0, 254.0, 120.0, "DITHER", d);
        let sh = match p.shaping.value() {
            ShapingType::Moderate => "MODERATE",
            ShapingType::Normal => "NORMAL",
            ShapingType::Ultra => "ULTRA",
            ShapingType::Off => "OFF",
        };
        cycle(ui, panel, &painter, setter, &p.shaping, 570.0, 312.0, 120.0, "SHAPING", sh);
        // The resolution indicator: lit while dither or shaping is in use
        let enhancing = p.dither.value() != DitherType::Off || p.shaping.value() != ShapingType::Off;
        painter.circle_filled(panel.pos(850.0, 268.0), panel.len(5.0), if enhancing { RED } else { RED.gamma_multiply(0.15) });
        panel.text(&painter, 862.0, 268.0, Align2::LEFT_CENTER, "RESOLUTION", panel.font(8.0), if enhancing { ink } else { DIM });
        LampButton::new(&p.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(864.0, 324.0, 96.0, 26.0));
        panel.text(&painter, 706.0, 338.0, Align2::LEFT_CENTER, "LAST IN THE CHAIN", panel.font(7.0), DIM);
    }

    /// The Threshold/Out Ceiling link: a slot between the meters with a grip at their average.
    fn levels_link(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BMax3Params) {
        let slot = panel.rect(160.0, METER_TOP - 2.0, 18.0, METER_H + 4.0);
        painter.rect_filled(slot, CornerRadius::same(2), INSET);
        let resp = ui.allocate_rect(slot.expand(panel.len(4.0)), Sense::click_and_drag()).on_hover_text("Link: drag to move Threshold and Out Ceiling together");
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if resp.is_pointer_button_down_on() && self.drag.is_none() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(origin) = pointer {
                setter.begin_set_parameter(&p.threshold);
                setter.begin_set_parameter(&p.ceiling);
                let v = [p.threshold.value(), p.ceiling.value(), 0.0, 0.0];
                self.drag = Some(Drag { kind: DragKind::Levels, origin, start: v, now: v });
            }
        }
        let (thr, ceil) = match self.drag {
            Some(d) if d.kind == DragKind::Levels => (d.now[0], d.now[1]),
            _ => (p.threshold.value(), p.ceiling.value()),
        };
        if let Some(d) = self.drag.as_mut().filter(|d| d.kind == DragKind::Levels) {
            if let Some(pos) = pointer {
                let delta = -(pos.y - d.origin.y) / (panel.scale * METER_H) * RANGE;
                // Both stay in range and keep their distance
                let lo = -RANGE - d.start[0].min(d.start[1]);
                let hi = -d.start[0].max(d.start[1]);
                let delta = (delta * 10.0).round() / 10.0;
                let delta = delta.clamp(lo, hi);
                d.now = [d.start[0] + delta, d.start[1] + delta, 0.0, 0.0];
                setter.set_parameter(&p.threshold, d.now[0]);
                setter.set_parameter(&p.ceiling, d.now[1]);
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                setter.end_set_parameter(&p.threshold);
                setter.end_set_parameter(&p.ceiling);
                self.drag = None;
            }
        }
        let hot = resp.hovered() || matches!(self.drag, Some(d) if d.kind == DragKind::Levels);
        let y = meter_y(0.5 * (thr + ceil));
        grip(painter, panel.pos(169.0, y), panel.len(18.0), hot, true);
    }

    // --- The multiband section --------------------------------------------------------------

    fn multiband(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BMax3Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        self.graph(ui, panel, &painter, setter, p);

        // Crossovers and Separation
        painter.rect_filled(panel.rect(20.0, 196.0, 960.0, 50.0), (6.0 * panel.scale) as u8, WELL);
        let names = ["LOW", "LOW MID", "HI MID", "HI"];
        for k in 0..4 {
            let x = 34.0 + k as f32 * 150.0;
            panel.text(&painter, x, 210.0, Align2::LEFT_CENTER, names[k], panel.font(8.0), ink);
            let param = p.crossover(k);
            let shown = self.shown_crossovers(p)[k];
            SegmentReadout::new(param, setter, READOUT).text(format!("{shown:.0}")).show(ui, panel.rect(x + 46.0, 200.0, 70.0, 22.0)).on_hover_text(format!("{} crossover (Hz, drag). New filters are made when it stops moving", names[k].to_lowercase()));
            panel.text(&painter, x + 120.0, 211.0, Align2::LEFT_CENTER, "Hz", panel.font(7.5), DIM);
            let (lo, hi, _) = XOVER_RANGES[k];
            panel.text(&painter, x + 46.0, 234.0, Align2::LEFT_CENTER, &format!("{lo:.0} - {hi:.0}"), panel.font(7.0), DIM);
        }
        panel.text(&painter, 640.0, 210.0, Align2::LEFT_CENTER, "SEPARATION", panel.font(8.0), ink);
        SegmentReadout::new(&p.separation, setter, SegmentDisplay { digits: 3, ..READOUT }).text(format!("{:.0}", p.separation.value())).show(ui, panel.rect(714.0, 200.0, 56.0, 22.0)).on_hover_text("Separation: 100 = each band limits on its own level, 0 = all bands move together (drag)");
        panel.text(&painter, 640.0, 234.0, Align2::LEFT_CENTER, "0 - 100", panel.font(7.0), DIM);
        panel.text(&painter, 800.0, 210.0, Align2::LEFT_CENTER, "LINEAR PHASE  80 ms", panel.font(7.5), DIM);
        panel.text(&painter, 800.0, 230.0, Align2::LEFT_CENTER, "DRAG MARKERS ON THE GRAPH", panel.font(7.0), DIM);

        // Band strips
        for k in 0..BANDS {
            self.band_strip(ui, panel, &painter, setter, p, k);
        }
    }

    fn graph(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BMax3Params) {
        let area = panel.rect(20.0, 14.0, 960.0, 174.0);
        painter.rect_filled(area, (4.0 * panel.scale) as u8, Color32::from_rgb(22, 26, 30));
        let plot = Rect::from_min_max(area.min + vec2(panel.len(26.0), panel.len(6.0)), area.max - vec2(panel.len(8.0), panel.len(18.0)));
        let (lmin, lmax) = (FMIN.ln(), FMAX.ln());
        let fx = |f: f32| plot.left() + (f.max(1.0).ln() - lmin) / (lmax - lmin) * plot.width();
        let xf = |x: f32| ((x - plot.left()) / plot.width() * (lmax - lmin) + lmin).exp();
        let dby = |db: f32| plot.top() + (DB_TOP - db.clamp(DB_BOT, DB_TOP)) / (DB_TOP - DB_BOT) * plot.height();
        let grid = Stroke::new(panel.len(1.0), Color32::from_white_alpha(14));
        for db in [12.0, 6.0, 0.0, -6.0, -12.0, -18.0, -24.0] {
            let y = dby(db);
            painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], if db == 0.0 { Stroke::new(panel.len(1.0), Color32::from_white_alpha(40)) } else { grid });
            painter.text(pos2(plot.left() - panel.len(4.0), y), Align2::RIGHT_CENTER, format!("{db:.0}"), panel.font(7.5), DIM);
        }
        for (f, label) in [(32.0, "32"), (64.0, "64"), (125.0, "125"), (250.0, "250"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (4000.0, "4k"), (8000.0, "8k"), (16000.0, "16k")] {
            let x = fx(f);
            painter.line_segment([pos2(x, plot.top()), pos2(x, plot.bottom())], grid);
            painter.text(pos2(x, plot.bottom() + panel.len(8.0)), Align2::CENTER_CENTER, label, panel.font(7.5), DIM);
        }

        let xovers = self.shown_crossovers(p);
        let sr = self.shared.sample_rate.load(Ordering::Relaxed).max(8000.0);
        let width = multimax::transition_hz(sr);
        let gains: [f32; BANDS] = std::array::from_fn(|k| self.shown_gain_priority(p, k).0);

        // Interaction first, so the drawing shows this frame's values
        let resp = ui.allocate_rect(area, Sense::click_and_drag());
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let marker = |k: usize, x: &[f32; 4], g: &[f32; BANDS]| pos2(fx(band_center(k, x)), dby(g[k]));
        let hit_r = panel.len(12.0);
        let xover_y = plot.bottom() - panel.len(7.0);
        let hit = |pos: Pos2| -> Option<DragKind> {
            let band = (0..BANDS).map(|k| (k, marker(k, &xovers, &gains).distance(pos))).filter(|(_, d)| *d < hit_r).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((k, _)) = band {
                return Some(DragKind::Band(k, None));
            }
            if pos.y > xover_y - panel.len(14.0) {
                let x = (0..4).map(|k| (k, (fx(xovers[k]) - pos.x).abs())).filter(|(_, d)| *d < panel.len(9.0)).min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((k, _)) = x {
                    return Some(DragKind::Crossover(k));
                }
            }
            None
        };
        let hovered = pointer.filter(|_| resp.hovered()).and_then(hit);
        if resp.double_clicked() {
            match pointer.and_then(hit) {
                Some(DragKind::Band(k, _)) => {
                    set_now(setter, &p.band(k).gain, 0.0);
                    set_now(setter, &p.band(k).priority, 0.0);
                }
                Some(DragKind::Crossover(k)) => set_now(setter, p.crossover(k), XOVER_RANGES[k].2),
                _ => self.peak_gr = [0.0; BANDS],
            }
        } else if resp.is_pointer_button_down_on() && self.drag.is_none() && ui.input(|i| i.pointer.primary_pressed()) {
            // Drags start on press, so a marker never misses a quick grab
            if let (Some(origin), Some(kind)) = (pointer, pointer.and_then(hit)) {
                let start = match kind {
                    DragKind::Band(k, _) => [p.band(k).gain.value(), p.band(k).priority.value(), 0.0, 0.0],
                    _ => xovers,
                };
                if let DragKind::Crossover(k) = kind {
                    setter.begin_set_parameter(p.crossover(k));
                }
                self.drag = Some(Drag { kind, origin, start, now: start });
            }
        }
        let mut finished = None;
        if let Some(d) = self.drag.as_mut().filter(|d| matches!(d.kind, DragKind::Band(..) | DragKind::Crossover(_))) {
            if let Some(pos) = pointer {
                let delta = pos - d.origin;
                if let DragKind::Band(k, None) = d.kind {
                    if delta.length() > panel.len(3.0) {
                        let axis = if delta.y.abs() >= delta.x.abs() { Axis::Vertical } else { Axis::Horizontal };
                        d.kind = DragKind::Band(k, Some(axis));
                        if axis == Axis::Vertical {
                            setter.begin_set_parameter(&p.band(k).gain);
                            setter.begin_set_parameter(&p.band(k).priority);
                        } else {
                            d.start = xovers;
                            d.now = xovers;
                            for j in [k.wrapping_sub(1), k].into_iter().filter(|&j| j < 4) {
                                setter.begin_set_parameter(p.crossover(j));
                            }
                        }
                    }
                }
                match d.kind {
                    DragKind::Band(k, Some(Axis::Vertical)) => {
                        let db = -delta.y / plot.height() * (DB_TOP - DB_BOT);
                        let lo = (-12.0 - d.start[0]).max(-12.0 - d.start[1]);
                        let hi = (12.0 - d.start[0]).min(12.0 - d.start[1]);
                        let db = ((db * 10.0).round() / 10.0).clamp(lo, hi);
                        d.now = [d.start[0] + db, d.start[1] + db, 0.0, 0.0];
                        setter.set_parameter(&p.band(k).gain, d.now[0]);
                        setter.set_parameter(&p.band(k).priority, d.now[1]);
                    }
                    DragKind::Band(k, Some(Axis::Horizontal)) => {
                        // Moves the band: both of its crossovers by the same ratio
                        let mut r = (delta.x / plot.width() * (lmax - lmin)).exp();
                        let mut x = d.start;
                        let moved: Vec<usize> = [k.wrapping_sub(1), k].into_iter().filter(|&j| j < 4).collect();
                        for &j in &moved {
                            let (lo, hi, _) = XOVER_RANGES[j];
                            r = r.clamp(lo / d.start[j], hi / d.start[j]);
                        }
                        for &j in &moved {
                            x[j] = (d.start[j] * r).round();
                        }
                        d.now = multimax::sanitize_crossovers(x);
                        for &j in &moved {
                            setter.set_parameter(p.crossover(j), d.now[j]);
                        }
                    }
                    DragKind::Crossover(k) => {
                        let (lo, hi) = crossover_limits(k, &d.start);
                        let f = xf(pos.x).clamp(lo, hi).round();
                        if d.now[k] != f {
                            d.now[k] = f;
                            setter.set_parameter(p.crossover(k), f);
                        }
                    }
                    _ => {}
                }
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                finished = Some(*d);
            }
        }
        if let Some(d) = finished {
            match d.kind {
                DragKind::Band(k, Some(Axis::Vertical)) => {
                    setter.end_set_parameter(&p.band(k).gain);
                    setter.end_set_parameter(&p.band(k).priority);
                }
                DragKind::Band(k, Some(Axis::Horizontal)) => {
                    for j in [k.wrapping_sub(1), k].into_iter().filter(|&j| j < 4) {
                        setter.end_set_parameter(p.crossover(j));
                    }
                }
                DragKind::Crossover(k) => setter.end_set_parameter(p.crossover(k)),
                _ => {}
            }
            self.drag = None;
        }

        // Curves: the peak hold, the ghost (with its shade) and the live gain line
        let xovers = self.shown_crossovers(p);
        let gains: [f32; BANDS] = std::array::from_fn(|k| self.shown_gain_priority(p, k).0);
        let n = 180;
        let curve = |reduction: &[f32; BANDS]| -> Vec<Pos2> {
            let band_db: [f32; BANDS] = std::array::from_fn(|k| gains[k] - reduction[k]);
            (0..=n)
                .map(|i| {
                    let x = plot.left() + plot.width() * i as f32 / n as f32;
                    pos2(x, dby(response(xf(x), &xovers, width, &band_db)))
                })
                .collect()
        };
        let peak = curve(&self.peak_gr);
        let ghost = curve(&self.ghost);
        let live = curve(&self.band_gr);
        let clip = ui.painter_at(plot);
        let mut mesh = Mesh::default();
        let shade = GHOST.gamma_multiply(0.35);
        for (i, (g, pk)) in ghost.iter().zip(&peak).enumerate() {
            mesh.vertices.push(Vertex { pos: *g, uv: egui::epaint::WHITE_UV, color: shade });
            mesh.vertices.push(Vertex { pos: *pk, uv: egui::epaint::WHITE_UV, color: shade });
            if i > 0 {
                let b = (2 * i) as u32;
                mesh.indices.extend_from_slice(&[b - 2, b - 1, b, b - 1, b + 1, b]);
            }
        }
        clip.add(Shape::mesh(mesh));
        clip.add(Shape::line(peak, Stroke::new(panel.len(1.6), PEAK_LINE)));
        clip.add(Shape::line(ghost, Stroke::new(panel.len(1.0), GHOST)));
        clip.add(Shape::line(live, Stroke::new(panel.len(1.8), GAIN_LINE)));

        // Crossover lines and markers
        for k in 0..4 {
            let x = fx(xovers[k]);
            let hot = hovered == Some(DragKind::Crossover(k)) || matches!(self.drag, Some(d) if d.kind == DragKind::Crossover(k));
            let mut y = plot.top();
            while y < plot.bottom() - panel.len(12.0) {
                clip.line_segment([pos2(x, y), pos2(x, (y + panel.len(3.0)).min(plot.bottom()))], Stroke::new(panel.len(1.0), Color32::from_white_alpha(if hot { 120 } else { 55 })));
                y += panel.len(6.0);
            }
            let s = panel.len(7.0);
            let tip = pos2(x, xover_y - s);
            let color = if hot { Color32::WHITE } else { Color32::from_rgb(232, 196, 170) };
            painter.add(Shape::convex_polygon(vec![tip, pos2(x + s, xover_y + s * 0.6), pos2(x - s, xover_y + s * 0.6)], color, Stroke::new(panel.len(1.0), Color32::from_black_alpha(160))));
        }
        // Band markers
        for k in 0..BANDS {
            let c = marker(k, &xovers, &gains);
            let hot = matches!(hovered, Some(DragKind::Band(b, _)) if b == k) || matches!(self.drag, Some(d) if matches!(d.kind, DragKind::Band(b, _) if b == k));
            let s = panel.len(if hot { 8.0 } else { 6.5 });
            let pts = vec![c + vec2(0.0, -s), c + vec2(s, 0.0), c + vec2(0.0, s), c + vec2(-s, 0.0)];
            painter.add(Shape::convex_polygon(pts, BAND_COLORS[k], Stroke::new(panel.len(if hot { 1.6 } else { 1.0 }), if hot { Color32::WHITE } else { Color32::from_black_alpha(180) })));
        }
        let tip = match hovered {
            Some(DragKind::Band(k, _)) => {
                let (g, pr) = self.shown_gain_priority(p, k);
                Some(format!("Band {}: gain {g:+.1} dB, priority {pr:+.1} dB\nDrag up/down: gain and priority together; left/right: move the band\nDouble-click: reset", k + 1))
            }
            Some(DragKind::Crossover(k)) => Some(format!("Crossover {}: {:.0} Hz (drag; double-click resets)", k + 1, xovers[k])),
            _ => None,
        };
        if let Some(tip) = tip {
            resp.on_hover_text(tip);
        } else {
            resp.on_hover_text("Orange: live gain. Blue: its smoothed trail and the deepest reduction (double-click to reset)");
        }
    }

    fn band_strip(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BMax3Params, k: usize) {
        let x0 = 20.0 + k as f32 * 194.0;
        let (y0, w, h) = (254.0, 184.0, 106.0);
        painter.rect_filled(panel.rect(x0, y0, w, h), (6.0 * panel.scale) as u8, WELL);
        let color = BAND_COLORS[k];
        let ink = FACEPLATE.ink;
        painter.circle_filled(panel.pos(x0 + 12.0, y0 + 13.0), panel.len(4.5), color);
        panel.text(painter, x0 + 22.0, y0 + 13.0, Align2::LEFT_CENTER, &format!("BAND {}", k + 1), panel.font(8.5), ink);
        let soloed = self.solo & (1 << k) != 0;
        if lamp(ui, panel.rect(x0 + w - 48.0, y0 + 4.0, 40.0, 18.0), "SOLO", soloed, Color32::from_rgb(250, 210, 60)).on_hover_text("Solo: hear this band alone (Ctrl+click: solo only this one)").clicked() {
            if ui.input(|i| i.modifiers.command) {
                self.solo = if self.solo == 1 << k { 0 } else { 1 << k };
            } else {
                self.solo ^= 1 << k;
            }
            self.shared.solo.store(self.solo, Ordering::Relaxed);
        }

        // Meter: band level against its relative threshold, and the reduction
        let (my, mh) = (y0 + 28.0, h - 36.0);
        let meter = panel.rect(x0 + 8.0, my, 10.0, mh);
        let gr_bar = panel.rect(x0 + 20.0, my, 6.0, mh);
        painter.rect_filled(meter.expand(panel.len(1.0)), 1.0, INSET);
        painter.rect_filled(gr_bar.expand(panel.len(1.0)), 1.0, INSET);
        let level_y = |db: f32| my + (BAND_TOP_DB - db.clamp(BAND_BOT_DB, BAND_TOP_DB)) / (BAND_TOP_DB - BAND_BOT_DB) * mh;
        let level = self.band_level[k];
        if level > BAND_BOT_DB {
            painter.rect_filled(Rect::from_min_max(panel.pos(x0 + 8.0, level_y(level)), panel.pos(x0 + 18.0, my + mh)), 0.0, color.gamma_multiply(0.85));
        }
        let gr = self.band_gr[k].min(BAND_TOP_DB - BAND_BOT_DB);
        if gr > 0.05 {
            painter.rect_filled(Rect::from_min_max(panel.pos(x0 + 20.0, my), panel.pos(x0 + 26.0, my + gr / (BAND_TOP_DB - BAND_BOT_DB) * mh)), 0.0, RED);
        }
        // The relative threshold: priority moves it, against the others
        let priorities: [f32; BANDS] = std::array::from_fn(|j| self.shown_gain_priority(p, j).1);
        let mean = priorities.iter().sum::<f32>() / BANDS as f32;
        let ty = level_y(priorities[k] - mean);
        painter.line_segment([panel.pos(x0 + 5.0, ty), panel.pos(x0 + 21.0, ty)], Stroke::new(panel.len(1.6), Color32::WHITE));
        let tip_rect = panel.rect(x0 + 6.0, my, 22.0, mh);
        ui.allocate_rect(tip_rect, Sense::hover()).on_hover_text(format!("Band {} level against its relative threshold (white line, moved by priority), and its reduction (red): {:.1} dB", k + 1, self.band_gr[k]));

        // Gain, the link handle, Priority
        let (gain, prio) = self.shown_gain_priority(p, k);
        let band = p.band(k);
        panel.text(painter, x0 + 34.0, y0 + 34.0, Align2::LEFT_CENTER, "GAIN", panel.font(7.5), ink);
        SegmentReadout::new(&band.gain, setter, SegmentDisplay { digits: 5, ..READOUT }).text(format!("{gain:.1}")).show(ui, panel.rect(x0 + 34.0, y0 + 42.0, 62.0, 22.0)).on_hover_text("Gain before the limiter (dB, drag)");
        panel.text(painter, x0 + 120.0, y0 + 34.0, Align2::LEFT_CENTER, "PRIORITY", panel.font(7.5), ink);
        SegmentReadout::new(&band.priority, setter, SegmentDisplay { digits: 5, ..READOUT }).text(format!("{prio:.1}")).show(ui, panel.rect(x0 + 118.0, y0 + 42.0, 62.0, 22.0)).on_hover_text("Priority: higher is turned down less while limiting, at the other bands' expense (dB, drag)");
        let link = panel.rect(x0 + 98.0, y0 + 42.0, 18.0, 22.0);
        let resp = ui.allocate_rect(link, Sense::click_and_drag()).on_hover_text("Link: drag to move Gain and Priority together (a gain boost that keeps its peaks)");
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if resp.is_pointer_button_down_on() && self.drag.is_none() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(origin) = pointer {
                setter.begin_set_parameter(&band.gain);
                setter.begin_set_parameter(&band.priority);
                let v = [band.gain.value(), band.priority.value(), 0.0, 0.0];
                self.drag = Some(Drag { kind: DragKind::GainPriority(k), origin, start: v, now: v });
            }
        }
        let mut done = false;
        if let Some(d) = self.drag.as_mut().filter(|d| d.kind == DragKind::GainPriority(k)) {
            if let Some(pos) = pointer {
                // 10 px per dB
                let db = -(pos.y - d.origin.y) / panel.len(10.0);
                let lo = (-12.0 - d.start[0]).max(-12.0 - d.start[1]);
                let hi = (12.0 - d.start[0]).min(12.0 - d.start[1]);
                let db = ((db * 10.0).round() / 10.0).clamp(lo, hi);
                d.now = [d.start[0] + db, d.start[1] + db, 0.0, 0.0];
                setter.set_parameter(&band.gain, d.now[0]);
                setter.set_parameter(&band.priority, d.now[1]);
            }
            done = !ui.input(|i| i.pointer.primary_down());
        }
        if done {
            setter.end_set_parameter(&band.gain);
            setter.end_set_parameter(&band.priority);
            self.drag = None;
        }
        let hot = resp.hovered() || matches!(self.drag, Some(d) if d.kind == DragKind::GainPriority(k));
        grip(painter, link.center(), panel.len(16.0), hot, true);

        // Release
        panel.text(painter, x0 + 34.0, y0 + 76.0, Align2::LEFT_CENTER, "RELEASE", panel.font(7.5), ink);
        let rel = band.release.value();
        let text = if rel < 10.0 { format!("{rel:.2}") } else if rel < 100.0 { format!("{rel:.1}") } else { format!("{rel:.0}") };
        SegmentReadout::new(&band.release, setter, SegmentDisplay { digits: 6, ..READOUT }).text(text).show(ui, panel.rect(x0 + 80.0, y0 + 70.0, 82.0, 22.0)).on_hover_text("Reference release (ms, drag); the release behavior adapts it to the program");
        panel.text(painter, x0 + 166.0, y0 + 81.0, Align2::LEFT_CENTER, "ms", panel.font(7.0), DIM);
    }
}
