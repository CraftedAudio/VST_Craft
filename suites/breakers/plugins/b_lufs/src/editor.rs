//! The B-LUFS front panel: a broadcast loudness meter in a dark rack unit. Short Term, Long Term,
//! Range and Dynamics (PSR) on big segment readouts with the extras beside them (Max Short Term, Max Momentary
//! and the Peak to Loudness Ratio); the measurement strip (Unders, Overs, Play/Pause, Follow
//! Transport, the timer and Reset); the Momentary and True Peak bars with their peak holds; and
//! underneath the loudness history, sharing its space with the collapsible settings panel.
//!
//! The hidden Automation Warning parameter is driven from here (nice-plug can only send
//! parameter changes from the editor), so it steps only while this window is open.

use crate::log::{self, CsvLog, OFFLINE_ROWS};
use crate::params::{BLUFSParams, ChannelSel, Method, MomentaryScale, ShortTime, Slope, WeightingSel, HISTORY_SPANS};
use crate::Shared;
use breakers_dsp::loudness::{self as meter, Readings, TARGET_TOLERANCE};
use breakers_kit::controls::{led, set_once, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(860.0, 700.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(34, 36, 40), ink: INK, accent: TEAL, finish: Finish::Brushed, corner: 6.0 };
const INK: Color32 = Color32::from_rgb(226, 228, 230);
const TEAL: Color32 = Color32::from_rgb(64, 206, 196);
const DIM: Color32 = Color32::from_rgb(124, 130, 136);
const WELL: Color32 = Color32::from_rgb(14, 16, 19);
const VFD: Color32 = Color32::from_rgb(150, 236, 226);
const RED: Color32 = Color32::from_rgb(255, 72, 58);
const BLUE: Color32 = Color32::from_rgb(110, 186, 255);
const AMBER: Color32 = Color32::from_rgb(250, 190, 60);
const GREEN: Color32 = Color32::from_rgb(90, 230, 120);
const DISPLAY: SegmentDisplay = SegmentDisplay { on: VFD, ghost: 0.05, background: Color32::from_rgb(8, 12, 13), digits: 5, slant: 0.0 };

/// The bars: left and right ends of the travel (design units).
const BAR_X0: f32 = 30.0;
const BAR_X1: f32 = 750.0;
/// True Peak bar span (dBTP).
const TP_SPAN: (f32, f32) = (-58.0, 6.0);
/// Bar release (dB per second).
const BAR_RELEASE: f32 = 20.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BLUFSParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BLUFSEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    // Measurement controls and the warning lane aren't settings, so undo and A/B leave them alone
    let undo = UndoHistory::excluding(params.as_ref(), crate::factory::NOT_IN_PRESETS);
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-LUFS").with_resize_hint(hint),
        BLUFSEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            momentary_bar: f32::NEG_INFINITY,
            peak_bar: f32::NEG_INFINITY,
            warning_sent: 0,
            history: Vec::with_capacity(crate::HISTORY_POINTS),
            last_frame: Instant::now(),
        },
    )
}

pub struct BLUFSEditor {
    params: Arc<BLUFSParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Bar levels with release.
    momentary_bar: f32,
    peak_bar: f32,
    /// The Automation Warning state last sent to the host.
    warning_sent: i32,
    history: Vec<(f32, f32)>,
    last_frame: Instant,
}

/// What the meter shows, worked out once per frame.
struct Scene {
    r: Readings,
    layout: usize,
    unit: &'static str,
    method: Method,
    /// Limits and target in the meter's units.
    st_max: Option<f32>,
    st_min: Option<f32>,
    target: Option<f32>,
    /// The Momentary bar's span (absolute) and the reference its labels are relative to.
    span: (f32, f32),
    relative: Option<f32>,
}

impl NiceEguiApp for BLUFSEditor {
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
        let scene = self.scene();
        let fall = |bar: f32, v: f32| if v.is_finite() { v.max(bar - BAR_RELEASE * dt) } else { bar - BAR_RELEASE * dt };
        self.momentary_bar = fall(self.momentary_bar, scene.r.momentary).max(-200.0);
        self.peak_bar = fall(self.peak_bar, scene.r.true_peak).max(-200.0);

        let params = self.params.clone();
        ResizableWindow::new("b_lufs").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(8));
            self.panel(ui, &panel, &setter, &params, &scene);
            self.send_warning(&setter, &params, &scene.r);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

/// A dark well behind a group of readouts.
fn well(painter: &Painter, panel: &Panel, x: f32, y: f32, w: f32, h: f32) {
    let r = panel.rect(x, y, w, h);
    painter.rect_filled(r, CornerRadius::same((6.0 * panel.scale) as u8), WELL);
    painter.rect_stroke(r, CornerRadius::same((6.0 * panel.scale) as u8), Stroke::new(panel.len(1.0), Color32::from_white_alpha(14)), StrokeKind::Inside);
}

/// A reading with one decimal, or dashes before anything has been measured.
fn one_decimal(v: f32) -> String {
    if v.is_finite() {
        format!("{:.1}", v.clamp(-999.0, 999.0))
    } else {
        "---".to_owned()
    }
}

/// A reading rounded to the nearest whole number.
fn whole(v: f32) -> String {
    if v.is_finite() {
        let n = v.round().clamp(-99.0, 999.0) as i32;
        format!("{n}")
    } else {
        "--".to_owned()
    }
}

/// A push button that isn't tied to a parameter (Reset, the logging buttons).
fn push_button(ui: &mut Ui, panel: &Panel, rect: Rect, text: &str, color: Color32, tip: &str) -> Response {
    let resp = ui.allocate_rect(rect, Sense::click()).on_hover_text(tip);
    let painter = ui.painter();
    let pressed = resp.is_pointer_button_down_on();
    let corner = CornerRadius::same((rect.height() * 0.18) as u8);
    painter.rect_filled(rect.translate(vec2(0.0, panel.len(1.5))), corner, Color32::from_black_alpha(110));
    let cap = if pressed { rect.translate(vec2(0.0, panel.len(1.0))) } else { rect };
    painter.rect_filled(cap, corner, if resp.hovered() { Color32::from_gray(64) } else { Color32::from_gray(52) });
    painter.rect_filled(Rect::from_min_size(cap.min, vec2(cap.width(), cap.height() * 0.45)).shrink(panel.len(1.0)), corner, Color32::from_white_alpha(14));
    painter.rect_stroke(cap, corner, Stroke::new(panel.len(1.0), Color32::from_black_alpha(150)), StrokeKind::Inside);
    painter.text(cap.center(), Align2::CENTER_CENTER, text, panel.font(8.0), color);
    resp
}

/// A drop-down for an enum parameter, listing `options`.
fn selector<E: Enum + PartialEq + Copy + 'static>(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, param: &EnumParam<E>, rect: Rect, options: &[(E, &str)], current: &str, tip: &str) {
    let resp = ui.allocate_rect(rect, Sense::click()).on_hover_text(tip);
    let painter = ui.painter();
    let corner = CornerRadius::same((3.0 * panel.scale) as u8);
    painter.rect_filled(rect, corner, Color32::from_rgb(8, 12, 13));
    painter.rect_stroke(rect, corner, Stroke::new(panel.len(1.0), if resp.hovered() { TEAL.gamma_multiply(0.7) } else { Color32::from_white_alpha(30) }), StrokeKind::Inside);
    painter.text(rect.left_center() + vec2(panel.len(7.0), 0.0), Align2::LEFT_CENTER, current, panel.font(9.0), VFD);
    let c = rect.right_center() - vec2(panel.len(9.0), 0.0);
    let s = panel.len(3.5);
    painter.add(Shape::convex_polygon(vec![c + vec2(-s, -s * 0.6), c + vec2(s, -s * 0.6), c + vec2(0.0, s * 0.7)], DIM, Stroke::NONE));
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(rect.width());
        for (value, label) in options {
            if ui.selectable_label(param.value() == *value, *label).clicked() {
                setter.begin_set_parameter(param);
                setter.set_parameter(param, *value);
                setter.end_set_parameter(param);
                ui.close();
            }
        }
    });
}

/// Every variant of an enum parameter with its name.
fn all_options<E: Enum + PartialEq + Copy + 'static>(variants: &[E]) -> Vec<(E, &'static str)> {
    variants.iter().map(|v| (*v, E::variants()[v.to_index()])).collect()
}

/// A tick mark (on target) or an arrow (above or below it), centered on `c`.
fn target_mark(painter: &Painter, panel: &Panel, c: Pos2, diff: f32) {
    let s = panel.len(7.0);
    if diff.abs() <= TARGET_TOLERANCE {
        painter.circle_stroke(c, s * 1.25, Stroke::new(panel.len(1.5), GREEN));
        painter.line_segment([c + vec2(-s * 0.55, 0.0), c + vec2(-s * 0.1, s * 0.5)], Stroke::new(panel.len(2.0), GREEN));
        painter.line_segment([c + vec2(-s * 0.1, s * 0.5), c + vec2(s * 0.65, -s * 0.5)], Stroke::new(panel.len(2.0), GREEN));
    } else {
        let up = diff > 0.0;
        let d = if up { -1.0 } else { 1.0 };
        painter.add(Shape::convex_polygon(vec![c + vec2(0.0, d * s), c + vec2(-s * 0.8, -d * s * 0.5), c + vec2(s * 0.8, -d * s * 0.5)], AMBER, Stroke::NONE));
    }
}

impl BLUFSEditor {
    fn scene(&self) -> Scene {
        let p = &self.params;
        let r = self.shared.readings.lock().unwrap_or_else(|e| e.into_inner()).take_latest().unwrap_or_default();
        let w = p.weighting.value().meter();
        let settings = p.settings();
        let target = p.target().map(|t| meter::target_in(t, w));
        let (a, b, relative) = p.mom_scale.value().span();
        let (span, relative) = if relative {
            // Relative scales center on the Target (or the EBU's -23 when it's Off)
            let reference = target.unwrap_or(meter::target_in(-23.0, w));
            ((reference + a, reference + b), Some(reference))
        } else {
            let shift = meter::target_in(0.0, w);
            ((a + shift, b + shift), None)
        };
        Scene {
            r,
            layout: self.shared.layout.load(Ordering::Relaxed),
            unit: crate::unit(p),
            method: p.method.value(),
            st_max: settings.st_max,
            st_min: settings.st_min,
            target,
            span,
            relative,
        }
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BLUFSParams, scene: &Scene) {
        let painter = ui.painter_at(panel.rect);
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        self.header(ui, panel, &painter, scene);
        self.readouts(ui, panel, &painter, scene);
        self.strip(ui, panel, &painter, setter, p, scene);
        self.momentary(ui, panel, &painter, scene);
        self.true_peak(ui, panel, &painter, p, scene);
        let open = self.params.view.read().map(|v| v.settings).unwrap_or(true);
        if open {
            self.history(ui, panel, &painter, scene, 374.0, 132.0);
            self.settings(ui, panel, &painter, setter, p, scene);
        } else {
            self.history(ui, panel, &painter, scene, 374.0, 314.0);
        }
    }

    fn header(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, scene: &Scene) {
        panel.series_badge(painter, 430.0, 14.0, &crate::SERIES, 9.0, TEAL);
        panel.text(painter, 26.0, 36.0, Align2::LEFT_CENTER, "B-LUFS", panel.font(22.0), INK);
        panel.text(painter, 118.0, 40.0, Align2::LEFT_CENTER, "LOUDNESS METER", panel.font(9.0), TEAL);
        let layout = match scene.layout {
            1 => "MONO",
            2 => "STEREO",
            5 => "5.0",
            6 => "5.1",
            _ => "",
        };
        panel.text(painter, 560.0, 38.0, Align2::RIGHT_CENTER, layout, panel.font(8.5), DIM);
        let dialog = scene.r.dialog;
        led(painter, panel.pos(600.0, 38.0), panel.len(4.0), GREEN, if dialog { 1.0 } else { 0.0 });
        panel.text(painter, 609.0, 38.0, Align2::LEFT_CENTER, "DIALOG", panel.font(8.0), if dialog { INK } else { DIM });
        ui.allocate_rect(panel.rect(592.0, 30.0, 60.0, 16.0), Sense::hover()).on_hover_text("Dialog: lit while speech is detected. The DIAL method measures only these passages");
        let measuring = self.shared.measuring.load(Ordering::Relaxed);
        let (text, color) = if measuring {
            ("MEASURING", GREEN)
        } else if !self.params.measure.value() {
            ("PAUSED", AMBER)
        } else {
            ("WAITING FOR TRANSPORT", AMBER)
        };
        led(painter, panel.pos(682.0, 38.0), panel.len(4.0), color, if measuring { 1.0 } else { 0.5 });
        panel.text(painter, 691.0, 38.0, Align2::LEFT_CENTER, text, panel.font(8.0), if measuring { INK } else { DIM });
    }

    fn readouts(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, scene: &Scene) {
        let r = &scene.r;
        let big = SegmentDisplay { digits: 3, ..DISPLAY };
        let short_color = if r.over {
            RED
        } else if r.under {
            BLUE
        } else {
            VFD
        };
        let lt = r.long_term_for(scene.method.meter());
        let method_text = match scene.method {
            Method::Ebu => "EBU",
            Method::Lm1 => "LM1",
            Method::Dial => "DIAL",
        };
        let cells = [
            (16.0, 202.0, "SHORT TERM", r.short_term, scene.unit, short_color, "Short Term loudness (3 s in EBU mode, the Short Time setting in LM1 and DIAL). Red over Short Term Max, light blue under Short Term Min; each warning holds until the level has been back inside for 5 seconds"),
            (226.0, 202.0, "LONG TERM", lt, scene.unit, VFD, "Long Term loudness of everything measured since Reset, by the selected method. The mark shows whether it's within 1 LU of the Target"),
        ];
        for (x, w, title, value, unit, color, tip) in cells {
            well(painter, panel, x, 56.0, w, 150.0);
            panel.text(painter, x + w / 2.0, 70.0, Align2::CENTER_CENTER, title, panel.font(9.5), INK);
            SegmentDisplay { on: color, ..big }.paint(painter, panel.rect(x + 34.0, 82.0, w - 68.0, 88.0), &whole(value));
            SegmentDisplay { on: color, digits: 5, ..DISPLAY }.paint(painter, panel.rect(x + 14.0, 176.0, 74.0, 22.0), &one_decimal(value));
            panel.text(painter, x + w - 14.0, 187.0, Align2::RIGHT_CENTER, unit, panel.font(9.0), DIM);
            ui.allocate_rect(panel.rect(x, 56.0, w, 150.0), Sense::hover()).on_hover_text(tip);
        }
        panel.text(painter, 226.0 + 202.0 - 14.0, 70.0, Align2::RIGHT_CENTER, method_text, panel.font(8.0), TEAL);
        if let (Some(t), true) = (scene.target, lt.is_finite()) {
            target_mark(painter, panel, panel.pos(248.0, 72.0), lt - t);
        }

        // Loudness Range and Dynamic Range: two-digit readouts
        let lu_cell = |ui: &mut Ui, x: f32, title: &str, value: Option<f32>, unit: &str, tip: &str| {
            well(painter, panel, x, 56.0, 140.0, 150.0);
            panel.text(painter, x + 70.0, 70.0, Align2::CENTER_CENTER, title, panel.font(9.5), INK);
            SegmentDisplay { digits: 2, ..big }.paint(painter, panel.rect(x + 16.0, 82.0, 108.0, 88.0), &value.map_or("--".to_owned(), whole));
            SegmentDisplay { digits: 4, ..DISPLAY }.paint(painter, panel.rect(x + 12.0, 176.0, 60.0, 22.0), &value.map_or("---".to_owned(), one_decimal));
            panel.text(painter, x + 128.0, 187.0, Align2::RIGHT_CENTER, unit, panel.font(9.0), DIM);
            ui.allocate_rect(panel.rect(x, 56.0, 140.0, 150.0), Sense::hover()).on_hover_text(tip);
        };
        let has_range = r.range > 0.0 || r.long_term[0].is_finite();
        lu_cell(ui, 436.0, "RANGE", has_range.then_some(r.range), "LU", "Loudness Range (LU): how much the program's loudness varies, from the quiet passages to the loud ones (EBU Tech 3342)");
        let lu = if scene.unit.starts_with("LU") { "LU" } else { "dB" };
        lu_cell(
            ui,
            584.0,
            "DYNAMICS",
            r.psr.is_finite().then_some(r.psr),
            lu,
            "Dynamic Range (PSR): the highest True Peak over the Short Term window above the Short Term loudness, live. Lower means more compressed or limited: roughly 12 and up is open and punchy, 8 to 10 typical of modern pop and rock, under 6 heavily squashed",
        );

        // Extras
        well(painter, panel, 732.0, 56.0, 112.0, 150.0);
        let plr = r.plr(scene.method.meter());
        let extras = [
            ("MAX SHORT", r.short_term_max, "Max Short Term: the loudest Short Term reading since Reset"),
            ("MAX MOMENTARY", r.momentary_max, "Max Momentary: the loudest Momentary reading (the hold beside the Momentary bar; click it to clear)"),
            ("PLR", plr, "Peak to Loudness Ratio (LU): the True Peak hold above the Long Term reading"),
        ];
        for (k, (label, value, tip)) in extras.into_iter().enumerate() {
            let y = 64.0 + k as f32 * 47.0;
            panel.text(painter, 788.0, y + 6.0, Align2::CENTER_CENTER, label, panel.font(7.5), DIM);
            SegmentDisplay { digits: 5, ..DISPLAY }.paint(painter, panel.rect(744.0, y + 14.0, 88.0, 24.0), &one_decimal(value));
            ui.allocate_rect(panel.rect(736.0, y, 104.0, 44.0), Sense::hover()).on_hover_text(tip);
        }
    }

    fn strip(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BLUFSParams, scene: &Scene) {
        well(painter, panel, 16.0, 212.0, 828.0, 34.0);
        let r = &scene.r;
        let counter = SegmentDisplay { digits: 3, ..DISPLAY };
        panel.text(painter, 28.0, 229.0, Align2::LEFT_CENTER, "UNDERS", panel.font(8.0), INK);
        SegmentDisplay { on: if r.unders > 0 { BLUE } else { VFD }, ..counter }.paint(painter, panel.rect(76.0, 218.0, 46.0, 22.0), &format!("{}", r.unders.min(999)));
        panel.text(painter, 138.0, 229.0, Align2::LEFT_CENTER, "OVERS", panel.font(8.0), INK);
        SegmentDisplay { on: if r.overs > 0 { RED } else { VFD }, ..counter }.paint(painter, panel.rect(180.0, 218.0, 46.0, 22.0), &format!("{}", r.overs.min(999)));
        ui.allocate_rect(panel.rect(24.0, 216.0, 206.0, 26.0), Sense::hover()).on_hover_text("Unders and Overs: how many times Short Term went below Short Term Min or above Short Term Max since Reset");

        LampButton::new(&p.measure, setter).lamp(GREEN).text("PLAY").selects(1).show(ui, panel.rect(250.0, 218.0, 50.0, 22.0)).on_hover_text("Play: measure (Long Term, Range, the counters and the timer advance)");
        LampButton::new(&p.measure, setter).lamp(AMBER).text("PAUSE").selects(0).show(ui, panel.rect(304.0, 218.0, 50.0, 22.0)).on_hover_text("Pause: stop measuring. The meters keep running; nothing is added to the measurement");
        LampButton::new(&p.follow, setter).lamp(TEAL).text("FOLLOW TRANSPORT").show(ui, panel.rect(368.0, 218.0, 118.0, 22.0)).on_hover_text("Follow Transport: measure only while the host is playing (and Play is on)");

        // The timer: hh:mm:ss
        let secs = r.seconds.max(0.0) as u64;
        let parts = [secs / 3600, secs / 60 % 60, secs % 60];
        for (k, v) in parts.iter().enumerate() {
            let x = 560.0 + k as f32 * 52.0;
            SegmentDisplay { digits: 2, ..DISPLAY }.paint(painter, panel.rect(x, 218.0, 40.0, 22.0), &format!("{:02}", v.min(&99)));
            if k < 2 {
                for dy in [-4.0, 4.0] {
                    painter.circle_filled(panel.pos(x + 46.0, 229.0 + dy), panel.len(1.6), VFD);
                }
            }
        }
        panel.text(painter, 552.0, 229.0, Align2::RIGHT_CENTER, "TIME", panel.font(8.0), INK);
        ui.allocate_rect(panel.rect(520.0, 216.0, 196.0, 26.0), Sense::hover()).on_hover_text("Time measured since Reset");
        if push_button(ui, panel, panel.rect(760.0, 218.0, 74.0, 22.0), "RESET", INK, "Reset: clears Long Term, Range, Overs, Unders, Max Short Term and the timer").clicked() {
            self.shared.reset.store(true, Ordering::Relaxed);
        }
    }

    fn x_of(span: (f32, f32), v: f32) -> f32 {
        BAR_X0 + (v.clamp(span.0, span.1) - span.0) / (span.1 - span.0) * (BAR_X1 - BAR_X0)
    }

    /// Scale ticks under a bar.
    fn ticks(panel: &Panel, painter: &Painter, span: (f32, f32), y: f32, values: &[f32], label: impl Fn(f32) -> String) {
        for &v in values {
            if v < span.0 - 0.01 || v > span.1 + 0.01 {
                continue;
            }
            let x = Self::x_of(span, v);
            panel.line(painter, (x, y), (x, y + 3.0), 1.0, DIM);
            panel.text(painter, x, y + 9.0, Align2::CENTER_CENTER, &label(v), panel.font(6.5), DIM);
        }
    }

    fn momentary(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, scene: &Scene) {
        well(painter, panel, 16.0, 252.0, 828.0, 54.0);
        let rel = scene.relative;
        panel.text(painter, BAR_X0, 262.0, Align2::LEFT_CENTER, "MOMENTARY", panel.font(8.5), INK);
        panel.text(painter, BAR_X1, 262.0, Align2::RIGHT_CENTER, if rel.is_some() { "LU" } else { scene.unit }, panel.font(8.0), DIM);
        let span = scene.span;
        let (y, h) = (270.0, 14.0);
        painter.rect_filled(panel.rect(BAR_X0 - 2.0, y - 2.0, BAR_X1 - BAR_X0 + 4.0, h + 4.0), 2.0, Color32::from_rgb(6, 7, 8));
        // Zones: under the Min, inside, over the Max
        let lo = scene.st_min.unwrap_or(span.0).clamp(span.0, span.1);
        let hi = scene.st_max.unwrap_or(span.1).clamp(span.0, span.1);
        let zones = [(span.0, lo, BLUE), (lo, hi, VFD), (hi, span.1, RED)];
        let level = self.momentary_bar;
        for (a, b, color) in zones {
            if b <= a {
                continue;
            }
            let (xa, xb) = (Self::x_of(span, a), Self::x_of(span, b));
            painter.rect_filled(panel.rect(xa, y, xb - xa, h), 0.0, color.gamma_multiply(0.08));
            if level > a {
                let xl = Self::x_of(span, level.min(b));
                painter.rect_filled(panel.rect(xa, y + 2.0, xl - xa, h - 4.0), 0.0, color.gamma_multiply(0.9));
            }
        }
        if let Some(t) = scene.target {
            let x = Self::x_of(span, t);
            for (y0, d) in [(y - 1.0, -1.0), (y + h + 1.0, 1.0)] {
                painter.add(Shape::convex_polygon(vec![panel.pos(x, y0), panel.pos(x - 4.0, y0 + d * 5.0), panel.pos(x + 4.0, y0 + d * 5.0)], TEAL, Stroke::NONE));
            }
        }
        let step = if span.1 - span.0 > 30.0 { 6.0 } else { 3.0 };
        let base = rel.unwrap_or(0.0);
        let first = ((span.0 - base) / step).ceil() as i32;
        let last = ((span.1 - base) / step).floor() as i32;
        let values: Vec<f32> = (first..=last).map(|k| base + k as f32 * step).collect();
        Self::ticks(panel, painter, span, y + h + 2.0, &values, |v| {
            let shown = v - base;
            if rel.is_some() && shown > 0.0 {
                format!("+{shown:.0}")
            } else {
                format!("{shown:.0}")
            }
        });
        ui.allocate_rect(panel.rect(BAR_X0, y - 4.0, BAR_X1 - BAR_X0, h + 18.0), Sense::hover()).on_hover_text("Momentary loudness (400 ms). Light blue under Short Term Min, red over Short Term Max; the markers show the Target");

        let max = scene.r.momentary_max;
        let shown = if max.is_finite() { max - rel.unwrap_or(0.0) } else { max };
        let rect = panel.rect(764.0, 262.0, 72.0, 30.0);
        SegmentDisplay { digits: 5, ..DISPLAY }.paint(painter, rect, &one_decimal(shown));
        if ui.allocate_rect(rect, Sense::click()).on_hover_text("Momentary hold: the loudest Momentary reading. Click to clear").clicked() {
            self.shared.reset_momentary.store(true, Ordering::Relaxed);
        }
    }

    fn true_peak(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, p: &BLUFSParams, scene: &Scene) {
        well(painter, panel, 16.0, 312.0, 828.0, 54.0);
        panel.text(painter, BAR_X0, 322.0, Align2::LEFT_CENTER, "TRUE PEAK", panel.font(8.5), INK);
        panel.text(painter, BAR_X1, 322.0, Align2::RIGHT_CENTER, "dBTP", panel.font(8.0), DIM);
        let (y, h) = (330.0, 14.0);
        painter.rect_filled(panel.rect(BAR_X0 - 2.0, y - 2.0, BAR_X1 - BAR_X0 + 4.0, h + 4.0), 2.0, Color32::from_rgb(6, 7, 8));
        let limit = p.tp_max.value();
        let level = self.peak_bar;
        for (a, b, color) in [(TP_SPAN.0, limit, GREEN), (limit, TP_SPAN.1, RED)] {
            let (xa, xb) = (Self::x_of(TP_SPAN, a), Self::x_of(TP_SPAN, b));
            painter.rect_filled(panel.rect(xa, y, xb - xa, h), 0.0, color.gamma_multiply(0.07));
            if level > a {
                let xl = Self::x_of(TP_SPAN, level.min(b));
                painter.rect_filled(panel.rect(xa, y + 2.0, xl - xa, h - 4.0), 0.0, color.gamma_multiply(0.9));
            }
        }
        let xl = Self::x_of(TP_SPAN, limit);
        panel.line(painter, (xl, y - 2.0), (xl, y + h + 2.0), 1.5, RED.gamma_multiply(0.8));
        let values = [-54.0, -48.0, -42.0, -36.0, -30.0, -24.0, -18.0, -12.0, -6.0, -3.0, 0.0, 3.0, 6.0];
        Self::ticks(panel, painter, TP_SPAN, y + h + 2.0, &values, |v| if v > 0.0 { format!("+{v:.0}") } else { format!("{v:.0}") });
        ui.allocate_rect(panel.rect(BAR_X0, y - 4.0, BAR_X1 - BAR_X0, h + 18.0), Sense::hover()).on_hover_text("True Peak (dBTP): inter-sample peaks, found by 4x interpolation. The red line is True Peak Max");

        let r = &scene.r;
        let rect = panel.rect(764.0, 322.0, 72.0, 30.0);
        SegmentDisplay { on: if r.tp_over { RED } else { VFD }, digits: 5, ..DISPLAY }.paint(painter, rect, &one_decimal(r.true_peak_max));
        if ui.allocate_rect(rect, Sense::click()).on_hover_text("True Peak hold: the highest True Peak, red once it has passed True Peak Max. Click to clear").clicked() {
            self.shared.reset_true_peak.store(true, Ordering::Relaxed);
        }
    }

    fn history(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, scene: &Scene, top: f32, height: f32) {
        well(painter, panel, 16.0, top, 828.0, height);
        panel.text(painter, 28.0, top + 13.0, Align2::LEFT_CENTER, "HISTORY", panel.font(8.5), INK);
        let (span_index, open) = self.params.view.read().map(|v| (v.span, v.settings)).unwrap_or((0, true));
        for (k, minutes) in HISTORY_SPANS.iter().enumerate() {
            let rect = panel.rect(100.0 + k as f32 * 52.0, top + 5.0, 48.0, 17.0);
            let color = if k == span_index { TEAL } else { DIM };
            if push_button(ui, panel, rect, &format!("{minutes} MIN"), color, "How much of the history to show").clicked() {
                if let Ok(mut v) = self.params.view.write() {
                    v.span = k;
                }
            }
        }
        // Legend
        let legend = [("SHORT TERM", VFD), ("MOMENTARY", VFD.gamma_multiply(0.45)), ("TARGET", TEAL), ("MAX", RED), ("MIN", BLUE)];
        let mut x = 300.0;
        for (label, color) in legend {
            panel.line(painter, (x, top + 13.0), (x + 14.0, top + 13.0), 2.0, color);
            panel.text(painter, x + 18.0, top + 13.0, Align2::LEFT_CENTER, label, panel.font(6.5), DIM);
            x += 30.0 + label.len() as f32 * 4.6;
        }
        let toggle = panel.rect(748.0, top + 5.0, 86.0, 17.0);
        if push_button(ui, panel, toggle, if open { "HIDE SETTINGS" } else { "SHOW SETTINGS" }, INK, if open { "Hide the settings (the history takes their place)" } else { "Show the settings" }).clicked() {
            if let Ok(mut v) = self.params.view.write() {
                v.settings = !v.settings;
            }
        }

        // The graph
        let (gx0, gx1, gy0, gy1) = (52.0, 832.0, top + 28.0, top + height - 10.0);
        let span = scene.span;
        let y_of = |v: f32| gy1 - (v.clamp(span.0, span.1) - span.0) / (span.1 - span.0) * (gy1 - gy0);
        painter.rect_filled(panel.rect(gx0, gy0, gx1 - gx0, gy1 - gy0), 2.0, Color32::from_rgb(6, 7, 8));
        let step = if height > 200.0 { if span.1 - span.0 > 30.0 { 6.0 } else { 3.0 } } else if span.1 - span.0 > 30.0 { 12.0 } else { 6.0 };
        let base = scene.relative.unwrap_or(0.0);
        let mut v = ((span.0 - base) / step).ceil() * step + base;
        while v <= span.1 + 0.01 {
            let y = y_of(v);
            panel.line(painter, (gx0, y), (gx1, y), 1.0, Color32::from_white_alpha(10));
            let shown = v - base;
            let text = if scene.relative.is_some() && shown > 0.0 { format!("+{shown:.0}") } else { format!("{shown:.0}") };
            panel.text(painter, gx0 - 5.0, y, Align2::RIGHT_CENTER, &text, panel.font(6.5), DIM);
            v += step;
        }
        let dashed = |value: Option<f32>, color: Color32| {
            if let Some(v) = value.filter(|v| *v > span.0 && *v < span.1) {
                let y = y_of(v);
                painter.extend(Shape::dashed_line(&[panel.pos(gx0, y), panel.pos(gx1, y)], Stroke::new(panel.len(1.0), color), panel.len(6.0), panel.len(4.0)));
            }
        };
        dashed(scene.st_max, RED.gamma_multiply(0.7));
        dashed(scene.st_min, BLUE.gamma_multiply(0.7));
        dashed(scene.target, TEAL);

        let minutes = HISTORY_SPANS[span_index.min(HISTORY_SPANS.len() - 1)];
        let n = minutes as usize * 600;
        self.shared.history.latest(n, &mut self.history);
        let columns = ((gx1 - gx0) * panel.scale).max(1.0) as usize;
        let per = (n as f32 / columns as f32).max(1.0);
        let x_of = |i: f32| gx1 - (n as f32 - i) / n as f32 * (gx1 - gx0);
        let offset = (n - self.history.len()) as f32;
        let trace = |pick: fn(&(f32, f32)) -> f32, color: Color32, width: f32| {
            let mut line: Vec<Pos2> = Vec::new();
            let mut col = 0.0;
            while (col as usize) < self.history.len() {
                let end = ((col + per) as usize).min(self.history.len());
                let chunk = &self.history[col as usize..end];
                let v = chunk.iter().map(pick).fold(f32::NEG_INFINITY, f32::max);
                if v.is_finite() && v > span.0 - 30.0 {
                    line.push(panel.pos(x_of(offset + col), y_of(v)));
                } else if line.len() > 1 {
                    painter.add(Shape::line(std::mem::take(&mut line), Stroke::new(panel.len(width), color)));
                } else {
                    line.clear();
                }
                col += per;
            }
            if line.len() > 1 {
                painter.add(Shape::line(line, Stroke::new(panel.len(width), color)));
            }
        };
        trace(|v| v.0, VFD.gamma_multiply(0.45), 1.0);
        trace(|v| v.1, VFD, 1.8);
        ui.allocate_rect(panel.rect(gx0, gy0, gx1 - gx0, gy1 - gy0), Sense::hover()).on_hover_text("Loudness history: Short Term and Momentary over the last minutes, with the Target and the Short Term limits");
    }

    fn settings(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BLUFSParams, scene: &Scene) {
        well(painter, panel, 16.0, 512.0, 828.0, 176.0);
        let label = |x: f32, y: f32, text: &str| panel.text(painter, x, y, Align2::LEFT_CENTER, text, panel.font(8.0), INK);
        let heading = |x: f32, y: f32, text: &str| panel.text(painter, x, y, Align2::LEFT_CENTER, text, panel.font(7.5), TEAL);

        // Method, channel and weighting
        heading(28.0, 528.0, "METHOD");
        let methods = [
            ("EBU", "EBU: Long Term of the foreground (BS.1770 gating: quiet passages more than 10 LU below the program are left out); Short Term is always 3 s"),
            ("LM1", "LM1: Long Term of the whole program (only silence is left out)"),
            ("DIAL", "DIAL: Long Term of the dialog only, measured while speech is detected"),
        ];
        for (k, (text, tip)) in methods.into_iter().enumerate() {
            LampButton::new(&p.method, setter).lamp(TEAL).text(text).selects(k).show(ui, panel.rect(28.0 + k as f32 * 60.0, 538.0, 54.0, 22.0)).on_hover_text(tip);
        }
        heading(28.0, 578.0, "CHANNEL");
        let channels: Vec<(ChannelSel, &str)> = ChannelSel::ALL.iter().filter(|c| meter::Channels::available(scene.layout).contains(&c.meter())).map(|c| (*c, c.label(scene.layout))).collect();
        let current = p.channels.value();
        let current = if channels.iter().any(|(c, _)| *c == current) { current } else { ChannelSel::All };
        selector(ui, panel, setter, &p.channels, panel.rect(28.0, 588.0, 174.0, 22.0), &channels, current.label(scene.layout), "Channel: which channels are measured. The full layout sums them with the standard's weights (surrounds +1.5 dB, LFE left out of loudness)");
        heading(28.0, 628.0, "WEIGHTING");
        let weightings = all_options(&[WeightingSel::K, WeightingSel::A, WeightingSel::B, WeightingSel::C, WeightingSel::M, WeightingSel::Flat]);
        selector(ui, panel, setter, &p.weighting, panel.rect(28.0, 638.0, 174.0, 22.0), &weightings, &p.weighting.to_string(), "Weighting: ITU-R BS.1770 (K) for loudness in LUFS; A, B and C for Leq in dB; M for cinema Leq(M) in dB SPL; or none (plain RMS)");

        // Short Time and the limits
        let rows = [540.0, 568.0, 596.0, 624.0, 652.0];
        let box_at = |y: f32| panel.rect(332.0, y - 11.0, 84.0, 22.0);
        label(226.0, rows[0], "SHORT TIME");
        let short = all_options(&[ShortTime::Ms400, ShortTime::S1, ShortTime::S2, ShortTime::S3, ShortTime::S10, ShortTime::S30, ShortTime::M1, ShortTime::M2]);
        let ebu = p.method.value() == Method::Ebu;
        let short_text = if ebu { "3 sec".to_owned() } else { p.short_time.to_string() };
        selector(ui, panel, setter, &p.short_time, box_at(rows[0]), &short, &short_text, "Short Time: the Short Term window in LM1 and DIAL modes (EBU mode always uses 3 s)");
        let w = p.weighting.value().meter();
        let off_or = |v: Option<f32>| v.map_or("oFF".to_owned(), one_decimal);
        let limits: [(&str, &FloatParam, String, &str); 4] = [
            ("SHORT MAX", &p.st_max, off_or(p.st_max().map(|v| meter::st_max_in(v, w))), "Short Term Max: above it the Short Term readout turns red and an Over is counted (drag, or double-click to type; Off at the top)"),
            ("SHORT MIN", &p.st_min, off_or(p.st_min().map(|v| meter::st_min_in(v, w))), "Short Term Min: below it the Short Term readout turns light blue and an Under is counted (Off at the bottom). Silence doesn't count"),
            ("TRUE PEAK MAX", &p.tp_max, one_decimal(p.tp_max.value()), "True Peak Max (dBTP): above it the True Peak hold turns red until cleared"),
            ("TARGET", &p.target, off_or(scene.target), "Target: the loudness the program should average. Long Term shows a tick within 1 LU of it, and LU scales count from it (Off at the bottom)"),
        ];
        for (k, (text, param, value, tip)) in limits.into_iter().enumerate() {
            let y = rows[k + 1];
            label(226.0, y, text);
            SegmentReadout::new(param, setter, SegmentDisplay { digits: 5, ..DISPLAY }).text(value).show(ui, box_at(y)).on_hover_text(tip);
        }

        // Pre-filters
        heading(444.0, 528.0, "CUSTOM PRE-FILTERING");
        for (x, text) in [(492.0, "ON"), (548.0, "FREQ"), (612.0, "SLOPE")] {
            panel.text(painter, x, 544.0, Align2::CENTER_CENTER, text, panel.font(6.5), DIM);
        }
        let filters = [
            ("LPF", &p.lpf_on, &p.lpf_freq, &p.lpf_slope, 560.0, true, "Low-pass filter before measuring (2 to 18 kHz), for content heard on small speakers"),
            ("HPF", &p.hpf_on, &p.hpf_freq, &p.hpf_slope, 590.0, false, "High-pass filter before measuring (20 Hz to 2 kHz), for content heard on small speakers"),
        ];
        for (name, on, f, slope, y, khz, tip) in filters {
            label(444.0, y + 10.0, name);
            LampButton::new(on, setter).lamp(TEAL).show(ui, panel.rect(480.0, y, 24.0, 20.0)).on_hover_text(tip);
            let text = if khz { format!("{:.1}", f.value() / 1000.0) } else { format!("{:.0}", f.value()) };
            SegmentReadout::new(f, setter, SegmentDisplay { digits: 5, ..DISPLAY }).text(text).show(ui, panel.rect(516.0, y, 64.0, 20.0)).on_hover_text(if khz { "LPF frequency (kHz)" } else { "HPF frequency (Hz)" });
            let steep = slope.value() == Slope::Steep;
            let next = if steep { Slope::Gentle } else { Slope::Steep };
            if push_button(ui, panel, panel.rect(590.0, y, 44.0, 20.0), if steep { "12" } else { "6" }, VFD, "Slope: 12 or 6 dB per octave").clicked() {
                setter.begin_set_parameter(slope);
                setter.set_parameter(slope, next);
                setter.end_set_parameter(slope);
            }
        }
        heading(444.0, 628.0, "MOMENTARY SCALE");
        let scales = all_options(&[MomentaryScale::Lkfs, MomentaryScale::Lu18, MomentaryScale::Lufs18, MomentaryScale::Lu9, MomentaryScale::Lufs9]);
        selector(ui, panel, setter, &p.mom_scale, panel.rect(444.0, 638.0, 190.0, 22.0), &scales, &p.mom_scale.to_string(), "Momentary Scale: the bar and history in absolute units or in LU from the Target, spanning 18 or 9 LU either side");

        self.logging(ui, panel, painter, p, scene);
    }

    fn logging(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, p: &BLUFSParams, scene: &Scene) {
        let s = &self.shared;
        let heading = |y: f32, text: &str| panel.text(painter, 660.0, y, Align2::LEFT_CENTER, text, panel.font(7.5), TEAL);
        let note = |y: f32, text: &str, color: Color32| panel.text(painter, 660.0, y, Align2::LEFT_CENTER, text, panel.font(7.0), color);
        let name = |path: &std::path::Path| path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        heading(528.0, "LOGGING");

        let realtime = s.realtime.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|log| (name(&log.path), log.rows));
        let text = if realtime.is_some() { "STOP REAL-TIME LOG" } else { "REAL-TIME CSV…" };
        if push_button(ui, panel, panel.rect(660.0, 538.0, 176.0, 22.0), text, INK, "Real-time log: choose a CSV file first, then every measured second is written to it as it happens").clicked() {
            if realtime.is_some() {
                s.realtime_on.store(false, Ordering::Relaxed);
                *s.realtime.lock().unwrap_or_else(|e| e.into_inner()) = None;
            } else if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("B-LUFS real-time log.csv").save_file() {
                match CsvLog::create(&path, &log::header(p, scene.layout, "real-time")) {
                    Ok(file) => {
                        *s.realtime.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
                        s.realtime_on.store(true, Ordering::Relaxed);
                        *s.log_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    }
                    Err(e) => *s.log_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("Couldn't create {}: {e}", path.display())),
                }
            }
        }
        match &realtime {
            Some((file, rows)) => note(570.0, &format!("{file}: {} logged", log::clock(*rows as f64)), VFD),
            None => note(570.0, "Not logging in real time", DIM),
        }

        let offline = s.offline_path.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if push_button(ui, panel, panel.rect(660.0, 586.0, if offline.is_some() { 120.0 } else { 176.0 }, 22.0), "OFF-LINE CSV…", INK, "Off-line log: the first four hours measured by this instance, written to the file you choose when B-LUFS closes (so it works even if you forgot to start a real-time log)").clicked() {
            if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name("B-LUFS off-line log.csv").save_file() {
                *s.offline_path.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
            }
        }
        if offline.is_some() && push_button(ui, panel, panel.rect(786.0, 586.0, 50.0, 22.0), "CANCEL", INK, "Don't write the off-line log").clicked() {
            *s.offline_path.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        let held = s.offline_rows.load(Ordering::Relaxed);
        let full = if held >= OFFLINE_ROWS { " (full)" } else { "" };
        match &offline {
            Some(path) => {
                note(618.0, &format!("Written on close: {}", name(path)), VFD);
                note(632.0, &format!("{} of 04:00:00 held{full}", log::clock(held as f64)), DIM);
            }
            None => note(618.0, &format!("{} held for an off-line log{full}", log::clock(held as f64)), DIM),
        }
        if let Some(e) = s.log_error.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            painter.text(panel.pos(660.0, 660.0), Align2::LEFT_TOP, e, panel.font(7.0), RED);
        }
    }

    /// Steps the hidden Automation Warning parameter when a Short Term warning lights or clears.
    fn send_warning(&mut self, setter: &ParamSetter, p: &BLUFSParams, r: &Readings) {
        let state = if r.over {
            1
        } else if r.under {
            -1
        } else {
            0
        };
        if state != self.warning_sent {
            self.warning_sent = state;
            set_once(setter, &p.warning, p.warning.preview_normalized(state));
        }
    }
}
