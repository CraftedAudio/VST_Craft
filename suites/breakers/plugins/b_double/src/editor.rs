//! The B-Double front panel: three graphs across the top (pan and gain on a half circle, delay
//! against detune, and the voice shelves), the direct and master controls under them, a strip
//! per voice, and the output section with the master fader, peak meters and the clip light.
//!
//! Markers on the graphs drag their parameters: a voice's dot on the half circle sets its pan
//! (direction) and gain (distance from the center); on the delay graph its delay (across) and
//! detune (up and down); the L and H markers set the shelves' frequency and gain. Double-click a
//! marker to switch its voice or shelf on or off.

use crate::params::{BDoubleParams, Range, Routing, VoiceParams};
use crate::Shared;
use breakers_dsp::doubler::{eq_response_db, ShelfSettings, DELAY_MAX_MS, DETUNE_MAX, FREQ_MAX, FREQ_MIN, GAIN_MIN_DB, PAN_MAX, SHELF_MAX_DB, SHELF_MIN_DB, VOICES};
use breakers_kit::controls::{drive, led, led_ladder, set_once, value_tip, Axis, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Fader, Faceplate, Finish, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: Vec2 = vec2(1080.0, 640.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(38, 34, 46), ink: Color32::from_rgb(226, 222, 234), accent: MINT, finish: Finish::Brushed, corner: 6.0 };
const MINT: Color32 = Color32::from_rgb(120, 226, 196);
const DIM: Color32 = Color32::from_rgb(132, 126, 148);
const WELL: Color32 = Color32::from_rgb(21, 19, 28);
const SCREEN: Color32 = Color32::from_rgb(11, 10, 17);
const GRID: Color32 = Color32::from_rgb(48, 44, 66);
const AMBER: Color32 = Color32::from_rgb(250, 176, 52);
const RED: Color32 = Color32::from_rgb(255, 70, 52);
const READOUT: SegmentDisplay = SegmentDisplay { on: MINT, ghost: 0.06, background: Color32::from_rgb(9, 9, 14), digits: 5, slant: 0.0 };

/// Each voice's color, on its strip and its markers.
const VOICE_COLORS: [Color32; VOICES] = [
    Color32::from_rgb(255, 122, 92),
    Color32::from_rgb(247, 190, 72),
    Color32::from_rgb(150, 216, 96),
    Color32::from_rgb(72, 206, 214),
    Color32::from_rgb(132, 150, 255),
    Color32::from_rgb(226, 118, 214),
];
const DIRECT_COLOR: Color32 = Color32::from_rgb(236, 236, 240);

/// The pan graph: origin of the half circle and its radius (0 dB at the rim, -48 dB at the center).
const PAN_ORIGIN: (f32, f32) = (184.0, 268.0);
const PAN_RADIUS: f32 = 160.0;
/// The delay graph's plot area: delay across, detune up and down.
const DELAY_PLOT: (f32, f32, f32, f32) = (394.0, 76.0, 300.0, 180.0);
/// The shelf graph's plot area and its dB scale.
const EQ_PLOT: (f32, f32, f32, f32) = (752.0, 76.0, 290.0, 164.0);
const EQ_TOP_DB: f32 = 12.0;
const EQ_SPAN_DB: f32 = 36.0;

/// Voice strips: the first row's center and the spacing.
const ROW_Y: f32 = 412.0;
const ROW_DY: f32 = 38.0;
/// Output meters: top, height and the range they cover.
const METER_TOP: f32 = 404.0;
const METER_H: f32 = 180.0;
const METER_RANGE: f32 = 48.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BDoubleParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BDoubleEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Double").with_resize_hint(hint),
        BDoubleEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            level: [-150.0; 2],
            hold: [-150.0; 2],
            clip: false,
            cents: [0.0; VOICES],
            reset_down: false,
            last_frame: Instant::now(),
        },
    )
}

pub struct BDoubleEditor {
    params: Arc<BDoubleParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Output meter levels (dBFS) with fall-back, and the peak holds (click to reset).
    level: [f32; 2],
    hold: [f32; 2],
    clip: bool,
    cents: [f32; VOICES],
    /// Whether the Mod Reset button was held last frame.
    reset_down: bool,
    last_frame: Instant,
}

impl NiceEguiApp for BDoubleEditor {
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

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let s = &self.shared;
        for c in 0..2 {
            let db = 20.0 * (s.output_peak[c].swap(0.0, Ordering::Relaxed) + 1e-9).log10();
            self.level[c] = db.max(self.level[c] - 24.0 * dt);
            self.hold[c] = self.hold[c].max(db);
        }
        if s.clipped.swap(false, Ordering::Relaxed) {
            self.clip = true;
        }
        for (k, c) in self.cents.iter_mut().enumerate() {
            *c = s.cents[k].load(Ordering::Relaxed);
        }
        let active = self.level.iter().any(|l| *l > -100.0);

        let params = self.params.clone();
        ResizableWindow::new("b_double").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(8));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

/// A dark well behind a group of controls.
fn well(painter: &Painter, panel: &Panel, x: f32, y: f32, w: f32, h: f32) {
    painter.rect_filled(panel.rect(x, y, w, h), CornerRadius::same((6.0 * panel.scale) as u8), WELL);
}

/// A graph's screen with a bevel.
fn screen(painter: &Painter, panel: &Panel, r: Rect) {
    painter.rect_filled(r, CornerRadius::same((4.0 * panel.scale) as u8), SCREEN);
    painter.rect_stroke(r, CornerRadius::same((4.0 * panel.scale) as u8), Stroke::new(panel.len(1.5), Color32::from_black_alpha(200)), StrokeKind::Inside);
}

/// The design-space position of a screen point.
fn design(panel: &Panel, p: Pos2) -> Pos2 {
    pos2((p.x - panel.rect.min.x) / panel.scale, (p.y - panel.rect.min.y) / panel.scale)
}

fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = ((to - from).abs() * 12.0).ceil().max(2.0) as usize;
    (0..=n).map(|i| center + Vec2::angled(from + (to - from) * i as f32 / n as f32) * radius).collect()
}

/// A knob with a colored value ring. Bipolar knobs light the ring from the middle.
#[allow(clippy::too_many_arguments)]
fn ring_knob(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, param: &FloatParam, cx: f32, cy: f32, size: f32, color: Color32, bipolar: bool, tip: &str) -> Response {
    let rect = panel.square(cx, cy, size);
    let resp = ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_text(tip);
    drive(ui, &resp, param, setter, Axis::Vertical, 220.0);
    let painter = ui.painter_at(rect.expand(panel.len(4.0)));
    let c = rect.center();
    let r = rect.width() / 2.0;
    let sweep = std::f32::consts::PI * 5.0 / 3.0;
    let angle = |norm: f32| -FRAC_PI_2 + (norm - 0.5) * sweep;
    let norm = param.unmodulated_normalized_value();
    let track = Stroke::new(r * 0.13, Color32::from_rgb(46, 42, 58));
    painter.add(Shape::line(arc(c, r * 0.88, angle(0.0), angle(1.0)), track));
    let from = if bipolar { 0.5 } else { 0.0 };
    if (norm - from).abs() > 0.004 {
        painter.add(Shape::line(arc(c, r * 0.88, angle(from), angle(norm)), Stroke::new(r * 0.13, color)));
    }
    painter.circle_filled(c + vec2(0.0, r * 0.06), r * 0.66, Color32::from_black_alpha(120));
    painter.circle_filled(c, r * 0.64, Color32::from_rgb(30, 28, 38));
    painter.circle_stroke(c, r * 0.64, Stroke::new(r * 0.05, Color32::from_rgb(58, 54, 70)));
    let dir = Vec2::angled(angle(norm));
    painter.line_segment([c + dir * r * 0.22, c + dir * r * 0.56], Stroke::new(r * 0.09, FACEPLATE.ink));
    value_tip(ui, &resp, param);
    resp
}

/// A round numbered button, lit in its color while on.
#[allow(clippy::too_many_arguments)]
fn round_button(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, param: &BoolParam, cx: f32, cy: f32, radius: f32, color: Color32, text: &str, tip: &str) -> Response {
    let rect = panel.square(cx, cy, radius * 2.2);
    let resp = ui.allocate_rect(rect, Sense::click()).on_hover_text(tip);
    if resp.clicked() {
        set_once(setter, param, if param.value() { 0.0 } else { 1.0 });
    }
    let painter = ui.painter_at(rect.expand(panel.len(6.0)));
    let c = rect.center();
    let r = panel.len(radius);
    let on = param.value();
    painter.circle_filled(c + vec2(0.0, r * 0.12), r * 1.05, Color32::from_black_alpha(130));
    painter.circle_filled(c, r, Color32::from_rgb(26, 24, 32));
    if on {
        painter.circle_filled(c, r * 1.5, color.gamma_multiply(0.12));
        painter.circle_filled(c, r * 0.78, color);
    } else {
        painter.circle_stroke(c, r * 0.72, Stroke::new(r * 0.12, color.gamma_multiply(0.45)));
    }
    painter.text(c, Align2::CENTER_CENTER, text, panel.font(radius * 0.95), if on { Color32::from_gray(20) } else { color.gamma_multiply(0.7) });
    resp
}

/// A flat button cap; true when clicked.
#[allow(clippy::too_many_arguments)]
fn pill(ui: &mut Ui, panel: &Panel, painter: &Painter, r: Rect, text: &str, lit: bool, color: Color32, tip: &str) -> Response {
    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
    let corner = CornerRadius::same((4.0 * panel.scale) as u8);
    let fill = if lit { color.gamma_multiply(0.28) } else if resp.hovered() { Color32::from_rgb(44, 40, 56) } else { Color32::from_rgb(32, 29, 42) };
    painter.rect_filled(r, corner, fill);
    painter.rect_stroke(r, corner, Stroke::new(panel.len(1.0), if lit { color } else { Color32::from_rgb(60, 56, 74) }), StrokeKind::Inside);
    painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(8.0), if lit { color } else { DIM });
    resp
}

/// A small downward triangle (the octave mark).
fn down_arrow(painter: &Painter, c: Pos2, size: f32, color: Color32) {
    painter.add(Shape::convex_polygon(vec![c + vec2(-size, -size * 0.6), c + vec2(size, -size * 0.6), c + vec2(0.0, size * 0.75)], color, Stroke::NONE));
}

/// Drags two parameters together from the pointer position.
fn drag_pair(resp: &Response, setter: &ParamSetter, a: &FloatParam, b: &FloatParam, map: impl Fn(Pos2) -> (f32, f32)) {
    if resp.drag_started() {
        setter.begin_set_parameter(a);
        setter.begin_set_parameter(b);
    }
    if resp.dragged() {
        if let Some(p) = resp.interact_pointer_pos() {
            let (va, vb) = map(p);
            setter.set_parameter(a, va);
            setter.set_parameter(b, vb);
        }
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(a);
        setter.end_set_parameter(b);
    }
}

/// A marker on a graph: a disc in its color (hollow while off) with a letter or number.
fn marker_shape(painter: &Painter, panel: &Panel, c: Pos2, color: Color32, text: &str, on: bool, hot: bool) {
    let r = panel.len(8.0);
    if hot {
        painter.circle_filled(c, r * 1.7, color.gamma_multiply(0.18));
    }
    painter.circle_filled(c + vec2(0.0, r * 0.15), r * 1.05, Color32::from_black_alpha(140));
    if on {
        painter.circle_filled(c, r, color);
        painter.circle_stroke(c, r, Stroke::new(panel.len(1.2), Color32::from_white_alpha(90)));
    } else {
        painter.circle_filled(c, r, SCREEN);
        painter.circle_stroke(c, r, Stroke::new(panel.len(1.5), color.gamma_multiply(0.6)));
    }
    painter.text(c, Align2::CENTER_CENTER, text, panel.font(8.5), if on { Color32::from_gray(18) } else { color.gamma_multiply(0.75) });
}

fn eq_x(f: f32) -> f32 {
    let (x, _, w, _) = EQ_PLOT;
    x + (f / FREQ_MIN).ln() / (FREQ_MAX / FREQ_MIN).ln() * w
}

fn eq_y(db: f32) -> f32 {
    let (_, y, _, h) = EQ_PLOT;
    y + (EQ_TOP_DB - db) / EQ_SPAN_DB * h
}

impl BDoubleEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BDoubleParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 540.0, 16.0, &crate::SERIES, 9.0, MINT);
        panel.text(&painter, 28.0, 34.0, Align2::LEFT_CENTER, "B-DOUBLE", panel.font(22.0), ink);
        panel.text(&painter, 150.0, 38.0, Align2::LEFT_CENTER, "SIX-VOICE DETUNER", panel.font(9.0), MINT);
        let (mono_in, mono_out) = (self.shared.mono_in.load(Ordering::Relaxed), self.shared.mono_out.load(Ordering::Relaxed));
        let format = match (mono_in, mono_out) {
            (true, true) => "MONO",
            (true, false) => "MONO > STEREO",
            _ => "STEREO",
        };
        panel.text(&painter, 960.0, 38.0, Align2::RIGHT_CENTER, format, panel.font(8.0), DIM);
        LampButton::new(&p.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(976.0, 24.0, 80.0, 24.0));

        self.pan_graph(ui, panel, &painter, setter, p, mono_out);
        self.delay_graph(ui, panel, &painter, setter, p);
        self.eq_graph(ui, panel, &painter, setter, p);
        self.master_row(ui, panel, &painter, setter, p);
        self.voice_strips(ui, panel, &painter, setter, p, mono_in);
        self.output(ui, panel, &painter, setter, p);
    }

    fn pan_graph(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BDoubleParams, mono_out: bool) {
        well(painter, panel, 16.0, 58.0, 336.0, 232.0);
        let area = panel.rect(22.0, 64.0, 324.0, 220.0);
        screen(painter, panel, area);
        let clip = painter.with_clip_rect(area.shrink(panel.len(2.0)));
        panel.text(&clip, 30.0, 74.0, Align2::LEFT_CENTER, "PAN / GAIN", panel.font(7.0), DIM);
        let origin = panel.pos(PAN_ORIGIN.0, PAN_ORIGIN.1);
        let at = |pan: f32, gain: f32| {
            let r = PAN_RADIUS * ((gain - GAIN_MIN_DB) / -GAIN_MIN_DB).clamp(0.0, 1.0);
            let a = pan.to_radians();
            panel.pos(PAN_ORIGIN.0 + r * a.sin(), PAN_ORIGIN.1 - r * a.cos())
        };
        for db in [0.0, -12.0, -24.0, -36.0] {
            let r = panel.len(PAN_RADIUS * (db - GAIN_MIN_DB) / -GAIN_MIN_DB);
            let color = if db == 0.0 { GRID.gamma_multiply(1.6) } else { GRID };
            clip.add(Shape::line(arc(origin, r, -std::f32::consts::PI, 0.0), Stroke::new(panel.len(1.0), color)));
            panel.text(&clip, PAN_ORIGIN.0 + 3.0, PAN_ORIGIN.1 - PAN_RADIUS * (db - GAIN_MIN_DB) / -GAIN_MIN_DB - 6.0, Align2::LEFT_CENTER, &format!("{db:.0}"), panel.font(6.0), DIM);
        }
        clip.line_segment([panel.pos(PAN_ORIGIN.0 - PAN_RADIUS, PAN_ORIGIN.1), panel.pos(PAN_ORIGIN.0 + PAN_RADIUS, PAN_ORIGIN.1)], Stroke::new(panel.len(1.0), GRID));
        for side in [-1.0f32, 0.0, 1.0] {
            clip.line_segment([origin, at(side * PAN_MAX, 0.0)], Stroke::new(panel.len(1.0), GRID.gamma_multiply(0.8)));
        }
        let (lx, ly) = (at(-PAN_MAX, 3.0), at(PAN_MAX, 3.0));
        clip.text(lx, Align2::CENTER_CENTER, "L", panel.font(7.5), DIM);
        clip.text(ly, Align2::CENTER_CENTER, "R", panel.font(7.5), DIM);
        if mono_out {
            panel.text(&clip, 338.0, 74.0, Align2::RIGHT_CENTER, "MONO OUT: PAN UNUSED", panel.font(6.5), AMBER);
        }

        // The direct signal, then the voices on top (later markers win the pointer)
        let direct = at(p.direct_pan.value(), p.direct_gain.value());
        let resp = ui.interact(Rect::from_center_size(direct, Vec2::splat(panel.len(18.0))), Id::unique("b_double_direct_dot"), Sense::click_and_drag());
        let resp = resp.on_hover_text(format!("Direct: {}, {}. Drag to pan and set its gain; double-click to switch it on or off", p.direct_pan, p.direct_gain));
        self.pan_drag(panel, &resp, setter, &p.direct_pan, &p.direct_gain, &p.direct_on);
        marker_shape(&clip, panel, direct, DIRECT_COLOR, "D", p.direct_on.value(), resp.hovered() || resp.dragged());
        for (i, v) in p.voices().iter().enumerate().rev() {
            let c = at(v.pan.value(), v.gain.value());
            let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(panel.len(18.0))), Id::unique(("b_double_pan_dot", i)), Sense::click_and_drag());
            let resp = resp.on_hover_text(format!("Voice {}: {}, {}. Drag to pan and set its gain; double-click to switch it on or off", i + 1, v.pan, v.gain));
            self.pan_drag(panel, &resp, setter, &v.pan, &v.gain, &v.on);
            marker_shape(&clip, panel, c, VOICE_COLORS[i], &format!("{}", i + 1), v.on.value(), resp.hovered() || resp.dragged());
        }
    }

    fn pan_drag(&self, panel: &Panel, resp: &Response, setter: &ParamSetter, pan: &FloatParam, gain: &FloatParam, on: &BoolParam) {
        let panel = *panel;
        drag_pair(resp, setter, pan, gain, |pt| {
            let d = design(&panel, pt);
            let (dx, dy) = (d.x - PAN_ORIGIN.0, PAN_ORIGIN.1 - d.y);
            let angle = dx.atan2(dy.max(0.0)).to_degrees().clamp(-PAN_MAX, PAN_MAX);
            let r = (dx * dx + dy.max(0.0) * dy.max(0.0)).sqrt();
            (angle, (GAIN_MIN_DB + r / PAN_RADIUS * -GAIN_MIN_DB).clamp(GAIN_MIN_DB, 0.0))
        });
        if resp.double_clicked() {
            set_once(setter, on, if on.value() { 0.0 } else { 1.0 });
        }
    }

    fn delay_graph(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BDoubleParams) {
        well(painter, panel, 360.0, 58.0, 360.0, 232.0);
        let area = panel.rect(366.0, 64.0, 348.0, 220.0);
        screen(painter, panel, area);
        let (px, py, pw, ph) = DELAY_PLOT;
        let x_of = |ms: f32| px + ms / DELAY_MAX_MS * pw;
        let y_of = |ct: f32| py + ph / 2.0 - ct.clamp(-DETUNE_MAX, DETUNE_MAX) / DETUNE_MAX * ph / 2.0;
        panel.text(painter, 374.0, 72.0, Align2::LEFT_CENTER, "DETUNE", panel.font(7.0), DIM);
        panel.text(painter, px + pw, py + ph + 18.0, Align2::RIGHT_CENTER, "DELAY ms", panel.font(7.0), DIM);
        // Delays the voices can't reach with the direct signal not aligned
        if !p.align.value() {
            let ms = if p.range.value() == Range::Hz20 { 24.0 } else { 7.0 };
            painter.rect_filled(panel.rect(px, py, ms / DELAY_MAX_MS * pw, ph), 0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 8));
            panel.text(painter, x_of(ms) + 3.0, py + ph - 8.0, Align2::LEFT_CENTER, "MIN", panel.font(6.0), DIM);
        }
        for k in 0..=5 {
            let ms = k as f32 * 20.0;
            panel.line(painter, (x_of(ms), py), (x_of(ms), py + ph), 1.0, GRID);
            panel.text(painter, x_of(ms), py + ph + 8.0, Align2::CENTER_CENTER, &format!("{ms:.0}"), panel.font(6.5), DIM);
        }
        for ct in [-100.0, -50.0, 0.0, 50.0, 100.0] {
            panel.line(painter, (px, y_of(ct)), (px + pw, y_of(ct)), 1.0, if ct == 0.0 { GRID.gamma_multiply(1.6) } else { GRID });
            panel.text(painter, px + pw + 4.0, y_of(ct), Align2::LEFT_CENTER, &format!("{ct:+.0}").replace("+0", "0"), panel.font(6.0), DIM);
        }

        for (i, v) in p.voices().iter().enumerate().rev() {
            let color = VOICE_COLORS[i];
            let (x, y) = (x_of(v.delay.value()), y_of(v.detune.value()));
            let on = v.on.value();
            // The modulation's swing and where the pitch is now
            let depth = v.depth.value().abs();
            if on && depth > 0.5 {
                let (top, bottom) = (y_of(v.detune.value() + depth), y_of(v.detune.value() - depth));
                painter.line_segment([panel.pos(x, top), panel.pos(x, bottom)], Stroke::new(panel.len(3.0), color.gamma_multiply(0.35)));
                let now = self.cents[i] + if v.octave.value() { 1200.0 } else { 0.0 };
                painter.circle_stroke(panel.pos(x, y_of(now)), panel.len(4.0), Stroke::new(panel.len(1.5), color));
            }
            let c = panel.pos(x, y);
            let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(panel.len(18.0))), Id::unique(("b_double_delay_dot", i)), Sense::click_and_drag());
            let resp = resp.on_hover_text(format!("Voice {}: {}, {}. Drag to set its delay (across) and detune (up and down); double-click to switch it on or off", i + 1, v.delay, v.detune));
            let panel_copy = *panel;
            drag_pair(&resp, setter, &v.delay, &v.detune, |pt| {
                let d = design(&panel_copy, pt);
                (((d.x - px) / pw * DELAY_MAX_MS).clamp(0.0, DELAY_MAX_MS), ((py + ph / 2.0 - d.y) / (ph / 2.0) * DETUNE_MAX).clamp(-DETUNE_MAX, DETUNE_MAX))
            });
            if resp.double_clicked() {
                set_once(setter, &v.on, if on { 0.0 } else { 1.0 });
            }
            marker_shape(painter, panel, c, color, &format!("{}", i + 1), on, resp.hovered() || resp.dragged());
            if v.octave.value() {
                down_arrow(painter, c + vec2(panel.len(11.0), panel.len(-8.0)), panel.len(3.5), color);
            }
        }
    }

    fn eq_graph(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BDoubleParams) {
        well(painter, panel, 728.0, 58.0, 336.0, 232.0);
        let area = panel.rect(734.0, 64.0, 324.0, 220.0);
        screen(painter, panel, area);
        let (px, py, pw, ph) = EQ_PLOT;
        panel.text(painter, 742.0, 72.0, Align2::LEFT_CENTER, "VOICE EQ", panel.font(7.0), DIM);
        for f in [62.0, 250.0, 1000.0, 4000.0, 16000.0] {
            panel.line(painter, (eq_x(f), py), (eq_x(f), py + ph), 1.0, GRID);
            let label = if f >= 1000.0 { format!("{:.0}k", f / 1000.0) } else { format!("{f:.0}") };
            panel.text(painter, eq_x(f), py + ph + 10.0, Align2::CENTER_CENTER, &label, panel.font(6.5), DIM);
        }
        for db in [12.0, 0.0, -12.0, -24.0] {
            panel.line(painter, (px, eq_y(db)), (px + pw, eq_y(db)), 1.0, if db == 0.0 { GRID.gamma_multiply(1.6) } else { GRID });
            panel.text(painter, px + pw + 4.0, eq_y(db), Align2::LEFT_CENTER, &format!("{db:+.0}").replace("+0", "0"), panel.font(6.0), DIM);
        }

        let low = ShelfSettings { on: p.low_on.value(), gain_db: p.low_gain.value(), freq: p.low_freq.value() };
        let high = ShelfSettings { on: p.high_on.value(), gain_db: p.high_gain.value(), freq: p.high_freq.value() };
        let sr = self.shared.sample_rate.load(Ordering::Relaxed).max(44_100.0);
        let clip = painter.with_clip_rect(panel.rect(px, py, pw, ph));
        let n = 120;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let f = FREQ_MIN * (FREQ_MAX / FREQ_MIN).powf(i as f32 / n as f32);
                let db = eq_response_db(&low, &high, f.min(sr * 0.49), sr).max(-EQ_SPAN_DB);
                panel.pos(eq_x(f), eq_y(db))
            })
            .collect();
        let zero = panel.pos(0.0, eq_y(0.0)).y;
        let mut fill = egui::Mesh::default();
        for (k, pt) in pts.iter().enumerate() {
            fill.colored_vertex(*pt, MINT.gamma_multiply(0.14));
            fill.colored_vertex(pos2(pt.x, zero), MINT.gamma_multiply(0.04));
            if k > 0 {
                let b = (2 * k) as u32;
                fill.add_triangle(b - 2, b - 1, b);
                fill.add_triangle(b - 1, b, b + 1);
            }
        }
        clip.add(fill);
        clip.add(Shape::line(pts, Stroke::new(panel.len(1.8), MINT)));

        let shelves = [("L", &p.low_on, &p.low_gain, &p.low_freq, "Low shelf"), ("H", &p.high_on, &p.high_gain, &p.high_freq, "High shelf")];
        for (k, (letter, on, gain, freq, name)) in shelves.into_iter().enumerate() {
            let c = panel.pos(eq_x(freq.value()), eq_y(gain.value().max(-24.0)));
            let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(panel.len(18.0))), Id::unique(("b_double_eq_dot", k)), Sense::click_and_drag());
            let resp = resp.on_hover_text(format!("{name}: {}, {}. Drag to set its frequency and gain (below the floor it becomes a cut, down to -88 dB); double-click to switch it on or off", freq, gain));
            let panel_copy = *panel;
            drag_pair(&resp, setter, freq, gain, |pt| {
                let d = design(&panel_copy, pt);
                let f = FREQ_MIN * (FREQ_MAX / FREQ_MIN).powf(((d.x - px) / pw).clamp(0.0, 1.0));
                (f, (EQ_TOP_DB - (d.y - py) / ph * EQ_SPAN_DB).clamp(SHELF_MIN_DB, SHELF_MAX_DB))
            });
            if resp.double_clicked() {
                set_once(setter, on, if on.value() { 0.0 } else { 1.0 });
            }
            marker_shape(painter, panel, c, DIRECT_COLOR, letter, on.value(), resp.hovered() || resp.dragged());
        }
    }

    fn master_row(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BDoubleParams) {
        well(painter, panel, 16.0, 298.0, 1048.0, 62.0);
        let label = |x: f32, text: &str| panel.text(painter, x, 310.0, Align2::CENTER_CENTER, text, panel.font(7.0), FACEPLATE.ink);
        let cy = 338.0;

        label(46.0, "DIRECT");
        round_button(ui, panel, setter, &p.direct_on, 46.0, cy, 10.0, DIRECT_COLOR, "D", "Direct: the unprocessed signal on or off (off for a send effect on an aux)");
        label(100.0, "GAIN");
        ring_knob(ui, panel, setter, &p.direct_gain, 100.0, cy, 34.0, DIRECT_COLOR, false, "Direct gain: 0 to -48 dB");
        label(150.0, "PAN");
        ring_knob(ui, panel, setter, &p.direct_pan, 150.0, cy, 34.0, DIRECT_COLOR, true, "Direct pan, 45 degrees each way (a balance control with a stereo source)");

        label(216.0, "ALIGN");
        let align = p.align.value();
        if pill(ui, panel, painter, panel.rect(192.0, cy - 11.0, 48.0, 22.0), if align { "YES" } else { "NO" }, align, MINT, "Align Direct: delay the direct signal by the voices' inherent latency (reported to the host) so voices can sit 0 ms from it. Off: no delay, and voices come no sooner than that latency").clicked() {
            set_once(setter, &p.align, if align { 0.0 } else { 1.0 });
        }

        label(292.0, "FB HI-PASS");
        let text = format!("{:.0}", p.fb_hp.value());
        SegmentReadout::new(&p.fb_hp, setter, READOUT).text(text).show(ui, panel.rect(260.0, cy - 11.0, 64.0, 22.0)).on_hover_text("Feedback high-pass (Hz): trims the lows from every voice's feedback so repeats thin out instead of building up mud");

        label(384.0, "RANGE");
        for (k, (range, text)) in [(Range::Hz20, "20 Hz"), (Range::Hz80, "80 Hz")].into_iter().enumerate() {
            let r = panel.rect(342.0 + k as f32 * 44.0, cy - 11.0, 40.0, 22.0);
            let tip = "Range: the lowest frequency the voices detune cleanly. 80 Hz (7 ms inherent latency) for vocals and guitars; 20 Hz (24 ms) for bass and full mixes";
            if pill(ui, panel, painter, r, text, p.range.value() == range, MINT, tip).clicked() {
                set_once(setter, &p.range, p.range.preview_normalized(range));
            }
        }

        label(474.0, "MODULATION");
        let r = panel.rect(444.0, cy - 11.0, 60.0, 22.0);
        let resp = ui.allocate_rect(r, Sense::click_and_drag()).on_hover_text("Mod Reset: restarts every voice's modulation together, so they start in step (automatable, to restart at a cue)");
        let down = resp.is_pointer_button_down_on();
        if down && !self.reset_down {
            set_once(setter, &p.mod_reset, 1.0);
        } else if !down && self.reset_down {
            set_once(setter, &p.mod_reset, 0.0);
        }
        self.reset_down = down;
        let corner = CornerRadius::same((4.0 * panel.scale) as u8);
        painter.rect_filled(if down { r.shrink(panel.len(1.0)) } else { r }, corner, if down || p.mod_reset.value() { MINT.gamma_multiply(0.35) } else { Color32::from_rgb(44, 40, 56) });
        painter.rect_stroke(r, corner, Stroke::new(panel.len(1.0), Color32::from_rgb(70, 66, 86)), StrokeKind::Inside);
        painter.text(r.center(), Align2::CENTER_CENTER, "RESET", panel.font(8.0), FACEPLATE.ink);

        label(562.0, "LATENCY");
        let latency = self.shared.latency.load(Ordering::Relaxed);
        panel.text(painter, 562.0, cy - 4.0, Align2::CENTER_CENTER, &format!("{latency:.1} ms"), panel.font(9.0), MINT);
        let inherent = if p.range.value() == Range::Hz20 { 24.0 } else { 7.0 };
        panel.text(painter, 562.0, cy + 9.0, Align2::CENTER_CENTER, &format!("voices {inherent:.0} ms"), panel.font(6.5), DIM);

        panel.line(painter, (612.0, 306.0), (612.0, 352.0), 1.0, Color32::from_rgb(52, 48, 64));
        let shelves = [(640.0, "L", "LOW SHELF", &p.low_on, &p.low_gain, &p.low_freq), (852.0, "H", "HIGH SHELF", &p.high_on, &p.high_gain, &p.high_freq)];
        for (x, letter, name, on, gain, freq) in shelves {
            round_button(ui, panel, setter, on, x, cy, 10.0, DIRECT_COLOR, letter, "Shelf on/off (affects the voices only)");
            panel.text(painter, x + 18.0, 310.0, Align2::LEFT_CENTER, name, panel.font(7.0), FACEPLATE.ink);
            ring_knob(ui, panel, setter, gain, x + 46.0, cy, 34.0, MINT, false, "Shelf gain: up to +12 dB of boost; cuts go down to -24 dB as a shelf and on to -88 dB, where it becomes a cut filter");
            panel.text(painter, x + 70.0, 324.0, Align2::LEFT_CENTER, &format!("{:+.1} dB", gain.value()), panel.font(7.0), DIM);
            let text = format!("{:.0}", freq.value());
            SegmentReadout::new(freq, setter, READOUT).text(text).show(ui, panel.rect(x + 120.0, cy - 11.0, 64.0, 22.0)).on_hover_text("Shelf frequency (Hz)");
            panel.text(painter, x + 188.0, cy, Align2::LEFT_CENTER, "Hz", panel.font(7.0), DIM);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn voice_strips(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BDoubleParams, mono_in: bool) {
        well(painter, panel, 16.0, 368.0, 784.0, 264.0);
        let heads = [(50.0, "VOICE"), (106.0, "GAIN"), (158.0, "PAN"), (226.0, "DELAY ms"), (300.0, "FDBK %"), (360.0, "OCT"), (426.0, "DETUNE"), (502.0, "DEPTH"), (582.0, "RATE Hz"), (690.0, "STEREO INPUT")];
        for (x, text) in heads {
            panel.text(painter, x, 384.0, Align2::CENTER_CENTER, text, panel.font(7.0), FACEPLATE.ink);
        }
        let display = |digits| SegmentDisplay { digits, ..READOUT };
        for (i, v) in p.voices().into_iter().enumerate() {
            let y = ROW_Y + i as f32 * ROW_DY;
            let color = VOICE_COLORS[i];
            let on = v.on.value();
            if i % 2 == 1 {
                painter.rect_filled(panel.rect(22.0, y - ROW_DY / 2.0, 772.0, ROW_DY), 0.0, Color32::from_white_alpha(3));
            }
            round_button(ui, panel, setter, &v.on, 50.0, y, 11.0, color, &format!("{}", i + 1), "Voice on/off");
            ring_knob(ui, panel, setter, &v.gain, 106.0, y, 32.0, color, false, "Voice gain: 0 to -48 dB, against the other voices");
            ring_knob(ui, panel, setter, &v.pan, 158.0, y, 32.0, color, true, "Voice pan, 45 degrees each way");
            let readout = |ui: &mut Ui, param: &FloatParam, x: f32, w: f32, text: String, digits: usize, tip: &str| {
                SegmentReadout::new(param, setter, display(digits)).text(text).show(ui, panel.rect(x - w / 2.0, y - 11.0, w, 22.0)).on_hover_text(tip);
            };
            readout(ui, &v.delay, 226.0, 64.0, format!("{:.1}", v.delay.value()), 5, "Delay after the direct signal (ms). With Align off, voices come no sooner than the inherent latency");
            readout(ui, &v.feedback, 300.0, 48.0, format!("{:.0}", v.feedback.value()), 3, "Feedback: how much of the voice goes back into its input (careful above 25 %: repeats build up and keep rising or falling in pitch)");
            let oct = v.octave.value();
            let r = panel.rect(345.0, y - 11.0, 30.0, 22.0);
            if pill(ui, panel, painter, r, "", oct, color, "Octave: shifts this voice an octave down, on top of its detune and modulation").clicked() {
                set_once(setter, &v.octave, if oct { 0.0 } else { 1.0 });
            }
            down_arrow(painter, r.center(), panel.len(4.5), if oct { color } else { DIM.gamma_multiply(0.7) });
            readout(ui, &v.detune, 426.0, 56.0, format!("{:.0}", v.detune.value()), 4, "Detune (cents, 100 to a semitone). 2 to 12 cents still sounds in tune; more sounds deliberately off");
            readout(ui, &v.depth, 502.0, 56.0, format!("{:.0}", v.depth.value()), 4, "Modulation depth (cents): the pitch swings this far either side of the detune; positive starts upward, negative downward");
            let rate = v.rate.value();
            readout(ui, &v.rate, 582.0, 64.0, if rate >= 100.0 { format!("{rate:.0}") } else if rate >= 10.0 { format!("{rate:.1}") } else { format!("{rate:.2}") }, 5, "Modulation rate (Hz): 1 Hz is one full cycle a second; above 20 Hz it turns into tone, not wobble");
            if mono_in {
                panel.text(painter, 690.0, y, Align2::CENTER_CENTER, "mono source", panel.font(7.0), DIM.gamma_multiply(0.6));
            } else {
                for (k, (route, text)) in [(Routing::Left, "L"), (Routing::Both, "L+R"), (Routing::Right, "R")].into_iter().enumerate() {
                    let r = panel.rect(648.0 + k as f32 * 29.0, y - 10.0, 27.0, 20.0);
                    if pill(ui, panel, painter, r, text, v.routing.value() == route, color, "Which input feeds this voice: left, right or both (summed)").clicked() {
                        set_once(setter, &v.routing, v.routing.preview_normalized(route));
                    }
                }
            }
            if !on {
                // Dim the rest of an inactive strip
                painter.rect_filled(panel.rect(66.0, y - ROW_DY / 2.0 + 2.0, 676.0, ROW_DY - 4.0), 0.0, Color32::from_black_alpha(110));
            }
            Self::detune_bar(painter, panel, v, y, color, self.cents[i]);
        }
    }

    /// A short bar right of the strip showing the voice's pitch right now.
    fn detune_bar(painter: &Painter, panel: &Panel, v: &VoiceParams, y: f32, color: Color32, cents: f32) {
        let (x0, w) = (746.0, 46.0);
        panel.line(painter, (x0, y), (x0 + w, y), 1.0, GRID);
        panel.line(painter, (x0 + w / 2.0, y - 5.0), (x0 + w / 2.0, y + 5.0), 1.0, GRID);
        if !v.on.value() {
            return;
        }
        let now = (cents + if v.octave.value() { 1200.0 } else { 0.0 }).clamp(-150.0, 150.0);
        let x = x0 + w / 2.0 + now / 150.0 * w / 2.0;
        painter.circle_filled(panel.pos(x, y), panel.len(2.6), color);
    }

    fn output(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BDoubleParams) {
        let ink = FACEPLATE.ink;
        well(painter, panel, 808.0, 368.0, 256.0, 264.0);
        panel.text(painter, 936.0, 384.0, Align2::CENTER_CENTER, "OUTPUT", panel.font(8.5), ink);
        panel.text(painter, 746.0 + 23.0, 384.0, Align2::CENTER_CENTER, "PITCH", panel.font(7.0), ink);

        // Master fader
        let cap = (28.0f32 * 0.55).min(METER_H * 0.18);
        for db in [0.0, -6.0, -12.0, -18.0, -24.0] {
            let y = METER_TOP + METER_H - cap / 2.0 - (METER_H - cap) * p.master.preview_normalized(db);
            panel.line(painter, (834.0, y), (839.0, y), 1.0, DIM);
            panel.text(painter, 832.0, y, Align2::RIGHT_CENTER, &format!("{db:.0}"), panel.font(6.5), DIM);
        }
        Fader::new(&p.master, setter).cap(Color32::from_gray(205)).ticks(9, Color32::from_rgb(70, 64, 86)).show(ui, panel.rect(842.0, METER_TOP, 28.0, METER_H)).on_hover_text("Master output: the whole output including the direct signal, 0 to -24 dB. Lower it if the output clips");
        let text = if p.master.value() > -0.05 { "0.0".to_owned() } else { format!("{:.1}", p.master.value()) };
        SegmentReadout::new(&p.master, setter, SegmentDisplay { digits: 5, ..READOUT }).text(text).show(ui, panel.rect(830.0, 594.0, 52.0, 22.0)).on_hover_text("Master output (dB)");

        // Peak meters, 2 dB a segment
        let segments: Vec<(f32, Color32)> = (0..24)
            .map(|k| {
                let db = -METER_RANGE + k as f32 * 2.0;
                (db, if db >= -2.0 { RED } else if db >= -12.0 { AMBER } else { MINT })
            })
            .collect();
        let mono_out = self.shared.mono_out.load(Ordering::Relaxed);
        for c in 0..2 {
            let x = 910.0 + c as f32 * 30.0;
            painter.rect_filled(panel.rect(x - 2.0, METER_TOP - 2.0, 24.0, METER_H + 4.0), 2.0, Color32::from_rgb(8, 7, 12));
            let level = if mono_out && c == 1 { self.level[0] } else { self.level[c] };
            led_ladder(painter, panel.rect(x, METER_TOP, 20.0, METER_H), level, &segments, true);
            panel.text(painter, x + 10.0, METER_TOP + METER_H + 8.0, Align2::CENTER_CENTER, ["L", "R"][c], panel.font(7.0), DIM);
        }
        for db in (0..=48).step_by(12) {
            let y = METER_TOP + db as f32 / METER_RANGE * METER_H;
            panel.line(painter, (964.0, y), (968.0, y), 1.0, DIM);
            panel.text(painter, 971.0, y, Align2::LEFT_CENTER, &format!("{}", -db), panel.font(6.5), DIM);
        }
        for c in 0..2 {
            let db = self.hold[c];
            let r = panel.rect(894.0 + c as f32 * 46.0, 594.0, 44.0, 22.0);
            let text = if db < -99.0 { "-INF".to_owned() } else { format!("{db:.1}") };
            SegmentDisplay { digits: 4, on: if db >= -0.005 { RED } else { READOUT.on }, ..READOUT }.paint(painter, r, &text);
            if ui.allocate_rect(r, Sense::click()).on_hover_text("Peak hold: click to reset").clicked() {
                self.hold = [-150.0; 2];
            }
        }

        // Clip light: latches until clicked
        let c = panel.pos(1028.0, 420.0);
        led(painter, c, panel.len(7.0), RED, if self.clip { 1.0 } else { 0.0 });
        panel.text(painter, 1028.0, 440.0, Align2::CENTER_CENTER, "CLIP", panel.font(7.0), ink);
        if ui.allocate_rect(Rect::from_center_size(c, Vec2::splat(panel.len(22.0))), Sense::click()).on_hover_text("Clip light: lit when the output reached 0 dBFS. Click to reset").clicked() {
            self.clip = false;
            self.hold = [-150.0; 2];
        }
    }
}
