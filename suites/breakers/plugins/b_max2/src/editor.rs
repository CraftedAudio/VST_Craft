//! The B-Max2 front panel: a black rack unit with amber meters. Threshold and Out Ceiling are
//! triangles beside the input and output meters (drag them, or their readouts); the single
//! attenuation meter has a peak-hold readout. Release and ARC on the right, then the
//! requantizer's Quantize, Dither and Shaping buttons (click to step through the choices).

use crate::params::BMax2Params;
use crate::Shared;
use breakers_kit::controls::{DialScale, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Rect, Sense, Shape, Stroke, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(900.0, 400.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(24, 24, 26), ink: Color32::from_rgb(214, 210, 200), accent: Color32::from_rgb(240, 170, 50), finish: Finish::Brushed, corner: 6.0 };
const AMBER: Color32 = Color32::from_rgb(250, 176, 52);
const RED: Color32 = Color32::from_rgb(255, 70, 46);
const DIM: Color32 = Color32::from_rgb(130, 126, 118);
const INSET: Color32 = Color32::from_rgb(12, 12, 13);
const READOUT: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(250, 176, 52), ghost: 0.07, background: Color32::from_rgb(10, 8, 6), digits: 5, slant: 0.0 };
/// The meters cover 30 dB.
const RANGE: f32 = 30.0;
/// Meter geometry (design units): top and height of the bars.
const METER_TOP: f32 = 86.0;
const METER_H: f32 = 236.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BMax2Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BMax2Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Max2").with_resize_hint(hint),
        BMax2Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: [-150.0; 2],
            output: [-150.0; 2],
            gr: 0.0,
            input_hold: -150.0,
            output_hold: -150.0,
            gr_hold: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct BMax2Editor {
    params: Arc<BMax2Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels (dBFS) with fall-back, and the reduction (dB).
    input: [f32; 2],
    output: [f32; 2],
    gr: f32,
    /// Peak holds for the readouts (click to reset).
    input_hold: f32,
    output_hold: f32,
    gr_hold: f32,
    last_frame: Instant,
}

impl NiceEguiApp for BMax2Editor {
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
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        for c in 0..2 {
            let i = to_db(s.input_peak[c].swap(0.0, Ordering::Relaxed));
            let o = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            self.input[c] = i.max(self.input[c] - 24.0 * dt);
            self.output[c] = o.max(self.output[c] - 24.0 * dt);
            self.input_hold = self.input_hold.max(i);
            self.output_hold = self.output_hold.max(o);
        }
        let gr = s.gain_reduction.swap(0.0, Ordering::Relaxed);
        self.gr = gr.max(self.gr - 30.0 * dt);
        self.gr_hold = self.gr_hold.max(gr);
        let active = self.input.iter().chain(&self.output).any(|l| *l > -100.0) || self.gr > 0.01;

        let params = self.params.clone();
        ResizableWindow::new("b_max2").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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
        // Segment k covers -(k+1) .. -k dB (top segment is 0..-1)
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

/// A button that steps an enum parameter through its values, showing the current one.
fn cycle<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, x: f32, y: f32, label: &str, text: &str) {
    panel.text(painter, x, y, Align2::LEFT_CENTER, label, panel.font(8.0), FACEPLATE.ink);
    let r = panel.rect(x, y + 10.0, 110.0, 26.0);
    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text("Click to step through the choices (right-click goes back)");
    // Plain lettering: seven segments can't spell the shaping names
    painter.rect_filled(r, CornerRadius::same(2), READOUT.background);
    painter.text(r.center(), Align2::CENTER_CENTER, text, egui::FontId::monospace(panel.len(13.0)), AMBER);
    if resp.hovered() {
        painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(panel.len(1.0), AMBER.gamma_multiply(0.6)), egui::StrokeKind::Outside);
    }
    let steps = param.step_count().unwrap_or(1).max(1) as i32;
    let index = (param.unmodulated_normalized_value() * steps as f32).round() as i32;
    let delta = if resp.clicked() { 1 } else if resp.secondary_clicked() { -1 } else { 0 };
    if delta != 0 {
        let next = (index + delta).rem_euclid(steps + 1);
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, next as f32 / steps as f32);
        setter.end_set_parameter(param);
    }
}

impl BMax2Editor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BMax2Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 450.0, 16.0, &crate::SERIES, 9.0, AMBER);
        panel.text(&painter, 28.0, 36.0, Align2::LEFT_CENTER, "B-MAX2", panel.font(22.0), ink);
        panel.text(&painter, 126.0, 40.0, Align2::LEFT_CENTER, "PEAK MAXIMIZER", panel.font(9.0), AMBER);

        // The meter window
        painter.rect_filled(panel.rect(20.0, 56.0, 480.0, 330.0), (6.0 * panel.scale) as u8, Color32::from_rgb(18, 18, 20));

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

        // Out ceiling: the output meters with the ceiling triangle on their right
        panel.label(&painter, 236.0, 70.0, "OUT CEILING", 9.0, ink);
        scale(&painter, panel, 198.0, false);
        level_bar(&painter, panel, 206.0, 22.0, self.output[0]);
        level_bar(&painter, panel, 234.0, 22.0, self.output[1]);
        triangle(ui, panel, &painter, setter, &p.ceiling, 262.0, false, "Out Ceiling: the highest peak out (double-click: 0 dB)");
        if peak_readout(ui, &painter, panel.rect(188.0, 328.0, 96.0, 22.0), self.output_hold, false) {
            self.output_hold = -150.0;
        }
        SegmentReadout::new(&p.ceiling, setter, READOUT).text(format!("{:.1}", p.ceiling.value())).show(ui, panel.rect(188.0, 356.0, 96.0, 24.0)).on_hover_text("Out Ceiling (drag)");

        // Attenuation
        panel.label(&painter, 400.0, 70.0, "ATTEN", 9.0, ink);
        attenuation_bar(&painter, panel, 384.0, 32.0, self.gr);
        scale(&painter, panel, 422.0, true);
        if peak_readout(ui, &painter, panel.rect(352.0, 328.0, 96.0, 22.0), self.gr_hold, true) {
            self.gr_hold = 0.0;
        }
        panel.label(&painter, 400.0, 368.0, "PEAK HOLD", 7.5, DIM);

        // Release and ARC
        painter.rect_filled(panel.rect(516.0, 56.0, 364.0, 140.0), (6.0 * panel.scale) as u8, Color32::from_rgb(18, 18, 20));
        panel.text(&painter, 530.0, 72.0, Align2::LEFT_CENTER, "RELEASE", panel.font(9.0), ink);
        let arc = p.arc.value();
        let look = KnobLook::knurled().colors(Color32::from_gray(150), Color32::from_gray(190), Color32::from_gray(20));
        HwKnob::new(&p.release, setter).look(look).scale(DialScale::ticks(11, DIM).labels(&[".01", "1000"])).enabled(!arc).show(ui, panel.square(600.0, 132.0, 86.0));
        SegmentReadout::new(&p.release, setter, SegmentDisplay { digits: 6, ..READOUT }).text(if arc { "ARC".to_owned() } else { p.release.to_string().replace(" ms", "") }).show(ui, panel.rect(670.0, 92.0, 120.0, 26.0));
        panel.text(&painter, 796.0, 105.0, Align2::LEFT_CENTER, if arc { "" } else { "ms" }, panel.font(8.0), DIM);
        LampButton::new(&p.arc, setter).lamp(AMBER).text("ARC").show(ui, panel.rect(670.0, 134.0, 60.0, 26.0)).on_hover_text("Auto Release Control: quick release for peaks, slower for sustained level");
        panel.text(&painter, 740.0, 147.0, Align2::LEFT_CENTER, "AUTO RELEASE", panel.font(7.5), DIM);

        // Requantizing
        painter.rect_filled(panel.rect(516.0, 206.0, 364.0, 180.0), (6.0 * panel.scale) as u8, Color32::from_rgb(18, 18, 20));
        panel.text(&painter, 530.0, 222.0, Align2::LEFT_CENTER, "REQUANTIZE", panel.font(9.0), ink);
        let q = format!("{} BIT", p.quantize.value().bits());
        cycle(ui, panel, &painter, setter, &p.quantize, 530.0, 246.0, "QUANTIZE (BITS)", &q);
        let d = match p.dither.value() {
            crate::params::DitherType::Type1 => "TYPE 1",
            crate::params::DitherType::Type2 => "TYPE 2",
            crate::params::DitherType::Off => "OFF",
        };
        cycle(ui, panel, &painter, setter, &p.dither, 656.0, 246.0, "DITHER", d);
        let sh = match p.shaping.value() {
            crate::params::ShapingType::Moderate => "MODERATE",
            crate::params::ShapingType::Normal => "NORMAL",
            crate::params::ShapingType::Ultra => "ULTRA",
            crate::params::ShapingType::Off => "OFF",
        };
        cycle(ui, panel, &painter, setter, &p.shaping, 530.0, 304.0, "SHAPING", sh);
        // Bypass
        LampButton::new(&p.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(780.0, 316.0, 80.0, 26.0));
        panel.text(&painter, 656.0, 330.0, Align2::LEFT_CENTER, "LAST IN THE CHAIN", panel.font(7.0), DIM);
    }
}
