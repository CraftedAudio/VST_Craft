//! The B-Stereo front panel: a slate rack unit laid out like the spec's. Gain, Width, Shuffle and
//! Freq faders on the left over the input section (mode, polarity, swap), Bass Trim and Reset;
//! the half-round vector display in the middle with Asymmetry and Rotation sliders under it
//! (drag between them to move both: a balance control); output meters with peak readouts,
//! meter mode and the correlation meter on the right.
//!
//! The display shows where the original left, centre and right sounds end up and how loud
//! (Gain, Width, Asymmetry and Rotation; not shuffling), with a faint trace of the input
//! behind them. Drag it to set Rotation (across) and Gain (up and down); hold Alt for Asymmetry
//! and Width.

use crate::params::BStereoParams;
use crate::{Shared, SCOPE_POINTS};
use breakers_dsp::imager::{vectors, ASYMMETRY_MAX, ROTATION_MAX, WIDTH_MAX};
use breakers_kit::controls::{set_once, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Fader, Faceplate, Finish, LampButton, Panel, Toggle};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(900.0, 440.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(34, 40, 50), ink: Color32::from_rgb(214, 220, 228), accent: Color32::from_rgb(96, 206, 232), finish: Finish::Brushed, corner: 6.0 };
const CYAN: Color32 = Color32::from_rgb(96, 206, 232);
const DIM: Color32 = Color32::from_rgb(128, 140, 152);
const WELL: Color32 = Color32::from_rgb(20, 24, 31);
const SCREEN: Color32 = Color32::from_rgb(7, 13, 19);
const RING: Color32 = Color32::from_rgb(34, 74, 92);
const VECTOR: Color32 = Color32::from_rgb(170, 238, 255);
const TRACE: Color32 = Color32::from_rgb(90, 225, 170);
const AMBER: Color32 = Color32::from_rgb(250, 176, 52);
const RED: Color32 = Color32::from_rgb(255, 70, 46);
const READOUT: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(120, 222, 248), ghost: 0.06, background: Color32::from_rgb(6, 11, 15), digits: 5, slant: 0.0 };

/// The display: area, the origin of the half circle and its radius (design units).
const SCREEN_RECT: (f32, f32, f32, f32) = (306.0, 66.0, 388.0, 252.0);
const ORIGIN: (f32, f32) = (500.0, 294.0);
const RADIUS: f32 = 184.0;
/// The display's level scale: -24 dB at the origin, +6 dB at the rim.
const DB_MIN: f32 = -24.0;
const DB_SPAN: f32 = 30.0;

/// Vertical faders: top and height.
const FADER_TOP: f32 = 96.0;
const FADER_H: f32 = 200.0;
/// Output meters cover 24 dB.
const METER_RANGE: f32 = 24.0;
const METER_TOP: f32 = 92.0;
const METER_H: f32 = 204.0;
/// Asymmetry and Rotation sliders.
const SLIDER_X: f32 = 396.0;
const SLIDER_W: f32 = 214.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BStereoParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BStereoEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Stereo").with_resize_hint(hint),
        BStereoEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            level: [-150.0; 2],
            ms_level: [-150.0; 2],
            hold: [-150.0; 2],
            ms_hold: [-150.0; 2],
            correlation: 1.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct BStereoEditor {
    params: Arc<BStereoParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Output meter levels (dBFS) with fall-back: L and R, and M and S.
    level: [f32; 2],
    ms_level: [f32; 2],
    /// Peak holds for the readouts (click to reset).
    hold: [f32; 2],
    ms_hold: [f32; 2],
    correlation: f32,
    last_frame: Instant,
}

/// What a drag on the display started from, and how far it has gone in each mode.
#[derive(Clone, Copy, Default)]
struct ScreenDrag {
    gain: f32,
    rotation: f32,
    width: f32,
    asymmetry: f32,
    /// Accumulated design-unit movement: (rotation, gain) without Alt, (asymmetry, width) with.
    plain: (f32, f32),
    alt: (f32, f32),
}

impl NiceEguiApp for BStereoEditor {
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
            let lr = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            let ms = to_db(s.output_ms_peak[c].swap(0.0, Ordering::Relaxed));
            self.level[c] = lr.max(self.level[c] - 24.0 * dt);
            self.ms_level[c] = ms.max(self.ms_level[c] - 24.0 * dt);
            self.hold[c] = self.hold[c].max(lr);
            self.ms_hold[c] = self.ms_hold[c].max(ms);
        }
        let target = s.correlation.load(Ordering::Relaxed);
        self.correlation += (target - self.correlation) * (dt * 8.0).min(1.0);
        let active = self.level.iter().any(|l| *l > -100.0);

        let params = self.params.clone();
        ResizableWindow::new("b_stereo").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

/// A vertical fader with its label, scale and readout.
#[allow(clippy::too_many_arguments)]
fn fader_column(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, x: f32, label: &str, marks: &[(f32, &str)], readout: String, tip: &str) {
    panel.text(painter, x, 80.0, Align2::CENTER_CENTER, label, panel.font(8.5), FACEPLATE.ink);
    // The cap travels within the slot less half a cap at each end
    let cap = (30.0f32 * 0.55).min(FADER_H * 0.18);
    for (value, text) in marks {
        let y = FADER_TOP + FADER_H - cap / 2.0 - (FADER_H - cap) * param.preview_normalized(*value);
        panel.line(painter, (x - 22.0, y), (x - 17.0, y), 1.0, DIM);
        panel.text(painter, x - 24.0, y, Align2::RIGHT_CENTER, text, panel.font(6.5), DIM);
    }
    Fader::new(param, setter).cap(Color32::from_gray(200)).ticks(13, Color32::from_rgb(70, 82, 94)).show(ui, panel.rect(x - 15.0, FADER_TOP, 30.0, FADER_H)).on_hover_text(tip);
    SegmentReadout::new(param, setter, READOUT).text(readout).show(ui, panel.rect(x - 28.0, 306.0, 56.0, 22.0)).on_hover_text(tip);
}

/// The position of a vector (direction in radians, level in dB) on the display.
fn polar(panel: &Panel, angle: f32, db: f32) -> Pos2 {
    let r = ((db - DB_MIN) / DB_SPAN).clamp(0.0, 1.06) * RADIUS;
    panel.pos(ORIGIN.0 + r * angle.sin(), ORIGIN.1 - r * angle.cos())
}

/// A small push button; true when clicked.
fn push_button(ui: &mut Ui, panel: &Panel, painter: &Painter, rect: Rect, text: &str, tip: &str) -> bool {
    let resp = ui.allocate_rect(rect, Sense::click()).on_hover_text(tip);
    let s = rect.height();
    let pressed = resp.is_pointer_button_down_on();
    painter.rect_filled(rect.translate(vec2(0.04, 0.07) * s), CornerRadius::same((s * 0.12) as u8), Color32::from_black_alpha(110));
    painter.rect_filled(rect, CornerRadius::same((s * 0.12) as u8), Color32::from_gray(35));
    let cap = rect.shrink(s * if pressed { 0.12 } else { 0.08 });
    painter.rect_filled(cap, CornerRadius::same((s * 0.12) as u8), if resp.hovered() { Color32::from_gray(78) } else { Color32::from_gray(64) });
    painter.text(cap.center(), Align2::CENTER_CENTER, text, panel.font(8.0), FACEPLATE.ink);
    resp.clicked()
}

/// An LED bar meter filling from the bottom (0 dB at the top, -24 at the bottom).
fn meter_bar(painter: &Painter, panel: &Panel, x: f32, w: f32, db: f32) {
    let segments = 24;
    let seg_h = METER_H / segments as f32;
    painter.rect_filled(panel.rect(x - 2.0, METER_TOP - 2.0, w + 4.0, METER_H + 4.0), 2.0, Color32::from_rgb(8, 10, 13));
    for k in 0..segments {
        let top_db = -(k as f32) * METER_RANGE / segments as f32;
        let lit = db > top_db - METER_RANGE / segments as f32;
        let color = if k == 0 { RED } else if k < 6 { AMBER } else { CYAN };
        let r = panel.rect(x, METER_TOP + k as f32 * seg_h + 0.6, w, seg_h - 1.2);
        painter.rect_filled(r, 1.0, if lit { color } else { color.gamma_multiply(0.09) });
    }
}

/// A peak readout (click to reset); red at or above 0 dBFS. Returns true when clicked.
fn peak_readout(ui: &mut Ui, painter: &Painter, rect: Rect, db: f32) -> bool {
    let text = if db < -99.0 { "-INF".to_owned() } else { format!("{db:.1}") };
    let display = SegmentDisplay { digits: 5, on: if db >= -0.005 { RED } else { READOUT.on }, ..READOUT };
    display.paint(painter, rect, &text);
    ui.allocate_rect(rect, Sense::click()).on_hover_text("Peak hold: click to reset (red: clipping)").clicked()
}

impl BStereoEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BStereoParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 450.0, 16.0, &crate::SERIES, 9.0, CYAN);
        panel.text(&painter, 28.0, 36.0, Align2::LEFT_CENTER, "B-STEREO", panel.font(22.0), ink);
        panel.text(&painter, 150.0, 40.0, Align2::LEFT_CENTER, "STEREO IMAGE PROCESSOR", panel.font(9.0), CYAN);
        LampButton::new(&p.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(796.0, 26.0, 80.0, 24.0));

        self.left_section(ui, panel, &painter, setter, p);
        self.display(ui, panel, &painter, setter, p);
        self.sliders(ui, panel, &painter, setter, p);
        self.meters(ui, panel, &painter, setter, p);
    }

    fn left_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BStereoParams) {
        let ink = FACEPLATE.ink;
        well(painter, panel, 16.0, 60.0, 272.0, 366.0);
        fader_column(ui, panel, painter, setter, &p.gain, 56.0, "GAIN", &[(0.0, "0"), (-6.0, "-6"), (-12.0, "-12"), (-18.0, "-18"), (-24.0, "-24")], format!("{:.1}", p.gain.value()), "Gain: overall output level, without changing the stereo. Lower it to make room for wider settings");
        fader_column(ui, panel, painter, setter, &p.width, 122.0, "WIDTH", &[(3.0, "3.0"), (2.0, "2.0"), (1.0, "1.0"), (0.0, "0.0")], format!("{:.2}", p.width.value()), "Width: 0 is mono, 1 unchanged, above 1 the edges move beyond the speakers");
        fader_column(ui, panel, painter, setter, &p.shuffle, 188.0, "SHUFFLE", &[(3.0, "3.0"), (2.0, "2.0"), (1.0, "1.0")], format!("{:.1}", p.shuffle.value()), "Shuffle: widens the bass, 1 (off) to 3. About 1.6 gives the sharpest images, 2.0 to 2.5 the most spaciousness");
        fader_column(ui, panel, painter, setter, &p.freq, 254.0, "FREQ", &[(1400.0, "1.4k"), (1000.0, "1k"), (650.0, "650"), (350.0, "350")], format!("{:.0}", p.freq.value()), "Shuffle frequency: Shuffle widens below this (350 to 1400 Hz). 600-700 Hz suits normal speakers, higher close-set ones, lower spaced microphones");

        // The input section: mode, polarity and swap act on the input before anything else
        panel.line(painter, (26.0, 340.0), (278.0, 340.0), 1.0, Color32::from_rgb(44, 52, 62));
        let ms = p.ms_input.value();
        panel.text(painter, 30.0, 352.0, Align2::LEFT_CENTER, "INPUT MODE", panel.font(7.5), ink);
        panel.text(painter, 30.0, 374.0, Align2::LEFT_CENTER, "L-R", panel.font(8.0), if ms { DIM } else { CYAN });
        Toggle::new(&p.ms_input, setter).horizontal().show(ui, panel.rect(54.0, 362.0, 46.0, 24.0)).on_hover_text("Input mode: standard left/right, or M (left input) and S (right input) from an M/S microphone. The output is always left/right");
        panel.text(painter, 104.0, 374.0, Align2::LEFT_CENTER, "M-S", panel.font(8.0), if ms { CYAN } else { DIM });
        let (a, b) = if ms { ("M", "S") } else { ("L", "R") };
        let sign = |inv: bool| if inv { "-" } else { "+" };
        panel.text(painter, 46.0, 396.0, Align2::CENTER_CENTER, a, panel.font(7.0), DIM);
        panel.text(painter, 140.0, 396.0, Align2::CENTER_CENTER, b, panel.font(7.0), DIM);
        LampButton::new(&p.invert_1, setter).lamp(RED).text(sign(p.invert_1.value())).show(ui, panel.rect(30.0, 402.0, 32.0, 18.0)).on_hover_text(if ms { "M polarity. In M/S mode, inverting one input swaps left and right" } else { "Left input polarity: invert one side to fix an out-of-phase source" });
        LampButton::new(&p.swap, setter).lamp(AMBER).text("SWAP").show(ui, panel.rect(68.0, 402.0, 50.0, 18.0)).on_hover_text(if ms { "Swap M and S. In M/S mode this inverts one side rather than swapping them" } else { "Swap the left and right inputs" });
        LampButton::new(&p.invert_2, setter).lamp(RED).text(sign(p.invert_2.value())).show(ui, panel.rect(124.0, 402.0, 32.0, 18.0)).on_hover_text(if ms { "S polarity. In M/S mode, inverting one input swaps left and right" } else { "Right input polarity: invert one side to fix an out-of-phase source" });

        panel.text(painter, 230.0, 352.0, Align2::CENTER_CENTER, "BASS TRIM", panel.font(7.5), ink);
        SegmentReadout::new(&p.bass_trim, setter, SegmentDisplay { digits: 4, ..READOUT }).text(format!("{:.1}", p.bass_trim.value())).show(ui, panel.rect(196.0, 362.0, 68.0, 24.0)).on_hover_text("Bass Trim: the bass level (dB, drag). Wider shuffling can take a dB or two of boost");
        panel.text(painter, 268.0, 374.0, Align2::LEFT_CENTER, "dB", panel.font(7.0), DIM);
        if push_button(ui, panel, painter, panel.rect(196.0, 400.0, 68.0, 22.0), "RESET", "Reset Width, Asymmetry, Rotation and Shuffle to no effect (Gain, input mode, polarity and swap stay). Undo to compare") {
            set_once(setter, &p.width, p.width.default_normalized_value());
            set_once(setter, &p.asymmetry, p.asymmetry.default_normalized_value());
            set_once(setter, &p.rotation, p.rotation.default_normalized_value());
            set_once(setter, &p.shuffle, p.shuffle.default_normalized_value());
        }
    }

    fn display(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BStereoParams) {
        well(painter, panel, 296.0, 60.0, 408.0, 366.0);
        let (sx, sy, sw, sh) = SCREEN_RECT;
        let screen = panel.rect(sx, sy, sw, sh);
        painter.rect_filled(screen, CornerRadius::same((4.0 * panel.scale) as u8), SCREEN);
        painter.rect_stroke(screen, CornerRadius::same((4.0 * panel.scale) as u8), Stroke::new(panel.len(1.5), Color32::from_black_alpha(200)), StrokeKind::Inside);
        let clip = painter.with_clip_rect(screen.shrink(panel.len(2.0)));

        // Rings every 6 dB and the scale along the base
        let origin = panel.pos(ORIGIN.0, ORIGIN.1);
        for db in [6.0, 0.0, -6.0, -12.0, -18.0] {
            let r = panel.len((db - DB_MIN) / DB_SPAN * RADIUS);
            let pts: Vec<Pos2> = (0..=64)
                .map(|i| {
                    let a = -FRAC_PI_2 + i as f32 / 64.0 * std::f32::consts::PI;
                    origin + vec2(a.sin(), -a.cos()) * r
                })
                .collect();
            let color = if db == 0.0 { RING.gamma_multiply(1.6) } else { RING };
            clip.add(Shape::line(pts, Stroke::new(panel.len(1.0), color)));
            for side in [-1.0, 1.0] {
                let label = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
                panel.text(&clip, ORIGIN.0 + side * (db - DB_MIN) / DB_SPAN * RADIUS, ORIGIN.1 + 11.0, Align2::CENTER_CENTER, &label, panel.font(6.5), DIM);
            }
        }
        panel.text(&clip, ORIGIN.0, ORIGIN.1 + 11.0, Align2::CENTER_CENTER, "-24", panel.font(6.5), DIM);
        clip.line_segment([panel.pos(ORIGIN.0 - RADIUS, ORIGIN.1), panel.pos(ORIGIN.0 + RADIUS, ORIGIN.1)], Stroke::new(panel.len(1.0), RING));
        // The speaker directions
        for side in [-1.0f32, 1.0] {
            let a = side * std::f32::consts::FRAC_PI_4;
            clip.line_segment([origin, polar(panel, a, 6.0)], Stroke::new(panel.len(1.0), RING.gamma_multiply(0.6)));
        }

        // The input trace: each sample pair placed by its direction and level
        let shared = &self.shared;
        let newest = shared.scope_pos.load(Ordering::Relaxed);
        for k in 0..SCOPE_POINTS {
            let [l, r] = shared.scope_point(newest + k);
            let power = l * l + r * r;
            if power < 1e-7 {
                continue;
            }
            let (mid, side) = (0.5 * (l + r), 0.5 * (l - r));
            // Fold the lower half up so antiphase sits along the base
            let angle = if mid >= 0.0 { (-side).atan2(mid) } else { side.atan2(-mid) };
            let age = k as f32 / SCOPE_POINTS as f32;
            clip.circle_filled(polar(panel, angle, 10.0 * power.log10()), panel.len(1.1), TRACE.gamma_multiply(0.08 + 0.22 * age));
        }

        // The vectors: original left, centre and right
        let v = vectors(p.width.value(), p.asymmetry.value(), p.rotation.value(), p.gain.value());
        let tip = |(angle, db): (f32, f32)| polar(panel, angle.clamp(-FRAC_PI_2, FRAC_PI_2), db);
        let antiphase = |(angle, _): (f32, f32)| angle.abs() > FRAC_PI_2;
        let (pl, pc, pr) = (tip(v[0]), tip(v[1]), tip(v[2]));
        clip.add(Shape::convex_polygon(vec![origin, pl, pr], CYAN.gamma_multiply(0.16), Stroke::NONE));
        let stroke = |vec: (f32, f32)| Stroke::new(panel.len(2.0), if antiphase(vec) { AMBER } else { VECTOR });
        clip.line_segment([origin, pl], stroke(v[0]));
        clip.line_segment([origin, pr], stroke(v[2]));
        clip.line_segment([pl, pr], Stroke::new(panel.len(1.2), VECTOR.gamma_multiply(0.7)));
        clip.line_segment([origin, pc], stroke(v[1]));
        for (pt, name, vec) in [(pl, "L", v[0]), (pc, "C", v[1]), (pr, "R", v[2])] {
            let out = (pt - origin).normalized() * panel.len(10.0);
            clip.text(pt + out, Align2::CENTER_CENTER, name, panel.font(7.5), if antiphase(vec) { AMBER } else { VECTOR });
        }

        // Dragging: Rotation across and Gain up/down, or Asymmetry and Width with Alt
        let resp = ui.allocate_rect(screen, Sense::click_and_drag()).on_hover_text("Drag: Rotation (across) and Gain (up/down). Alt+drag: Asymmetry and Width. Shift for fine moves");
        let id = resp.id.with("screen_drag");
        let all = [&p.gain, &p.rotation, &p.width, &p.asymmetry];
        if resp.drag_started() {
            for param in all {
                setter.begin_set_parameter(param);
            }
            let start = ScreenDrag { gain: p.gain.value(), rotation: p.rotation.value(), width: p.width.value(), asymmetry: p.asymmetry.value(), ..Default::default() };
            ui.data_mut(|d| d.insert_temp(id, start));
        }
        if resp.dragged() {
            let mut state: ScreenDrag = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let mods = ui.input(|i| i.modifiers);
            let fine = if mods.shift { 0.15 } else { 1.0 };
            let delta = resp.drag_delta() / panel.scale * fine;
            let acc = if mods.alt { &mut state.alt } else { &mut state.plain };
            acc.0 += delta.x;
            acc.1 -= delta.y;
            // Scaled so the vectors follow the pointer
            let deg_per_unit = 57.3 / RADIUS;
            if mods.alt {
                setter.set_parameter(&p.asymmetry, (state.asymmetry + state.alt.0 * deg_per_unit * 2.0).clamp(-ASYMMETRY_MAX, ASYMMETRY_MAX));
                setter.set_parameter(&p.width, (state.width + state.alt.1 * 0.01).clamp(0.0, WIDTH_MAX));
            } else {
                setter.set_parameter(&p.rotation, (state.rotation + state.plain.0 * deg_per_unit).clamp(-ROTATION_MAX, ROTATION_MAX));
                setter.set_parameter(&p.gain, (state.gain + state.plain.1 * DB_SPAN / RADIUS).clamp(-24.0, 0.0));
            }
            ui.data_mut(|d| d.insert_temp(id, state));
        }
        if resp.drag_stopped() {
            for param in all {
                setter.end_set_parameter(param);
            }
            ui.data_mut(|d| d.remove::<ScreenDrag>(id));
        }
    }

    fn sliders(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BStereoParams) {
        let ink = FACEPLATE.ink;
        let rows = [
            (&p.asymmetry, "ASYMMETRY", 336.0, ASYMMETRY_MAX, format!("{:.0}", p.asymmetry.value()), "Asymmetry: changes the level of the left-side sounds against the right-side ones, keeping centre sounds in the centre (negative favours the left)"),
            (&p.rotation, "ROTATION", 390.0, ROTATION_MAX, format!("{:.1}", p.rotation.value()), "Rotation: turns the whole image left or right without changing any levels: a true stereo pan"),
        ];
        for (param, label, y, max, text, tip) in rows {
            panel.text(painter, 310.0, y, Align2::LEFT_CENTER, label, panel.font(7.5), ink);
            Fader::new(param, setter).horizontal().cap(Color32::from_gray(200)).ticks(9, Color32::from_rgb(70, 82, 94)).show(ui, panel.rect(SLIDER_X, y - 11.0, SLIDER_W, 22.0)).on_hover_text(tip);
            for (frac, mark) in [(0.0, format!("-{max:.0}")), (0.5, "0".to_owned()), (1.0, format!("{max:.0}"))] {
                let x = SLIDER_X + 6.0 + (SLIDER_W - 12.0) * frac;
                panel.text(painter, x, y + 16.0, Align2::CENTER_CENTER, &mark, panel.font(6.0), DIM);
            }
            SegmentReadout::new(param, setter, SegmentDisplay { digits: 5, ..READOUT }).text(text).show(ui, panel.rect(622.0, y - 12.0, 70.0, 24.0)).on_hover_text(tip);
        }

        // The grip between them drags both: Asymmetry and Rotation together act as a balance
        let grip = panel.rect(SLIDER_X + 30.0, 356.0, SLIDER_W - 60.0, 14.0);
        let resp = ui.allocate_rect(grip, Sense::click_and_drag()).on_hover_text("Drag here to move Asymmetry and Rotation together: a balance control acting after Width");
        let color = if resp.hovered() || resp.dragged() { CYAN } else { DIM.gamma_multiply(0.7) };
        for k in 0..9 {
            let x = SLIDER_X + 30.0 + (SLIDER_W - 60.0) * (k as f32 + 0.5) / 9.0;
            panel.line(painter, (x, 359.0), (x, 367.0), 1.0, color);
        }
        panel.text(painter, SLIDER_X + SLIDER_W - 24.0, 363.0, Align2::LEFT_CENTER, "BAL", panel.font(6.0), color);
        let id = resp.id.with("balance_drag");
        if resp.drag_started() {
            setter.begin_set_parameter(&p.asymmetry);
            setter.begin_set_parameter(&p.rotation);
            ui.data_mut(|d| d.insert_temp(id, (p.asymmetry.value(), p.rotation.value(), 0.0f32)));
        }
        if resp.dragged() {
            let (asym, rot, mut moved) = ui.data(|d| d.get_temp::<(f32, f32, f32)>(id)).unwrap_or((0.0, 0.0, 0.0));
            let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
            moved += resp.drag_delta().x / panel.scale * fine;
            // The same share of each slider's travel
            let share = moved / (SLIDER_W - 12.0);
            setter.set_parameter(&p.asymmetry, (asym + share * 2.0 * ASYMMETRY_MAX).clamp(-ASYMMETRY_MAX, ASYMMETRY_MAX));
            setter.set_parameter(&p.rotation, (rot + share * 2.0 * ROTATION_MAX).clamp(-ROTATION_MAX, ROTATION_MAX));
            ui.data_mut(|d| d.insert_temp(id, (asym, rot, moved)));
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(&p.asymmetry);
            setter.end_set_parameter(&p.rotation);
        }
    }

    fn meters(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BStereoParams) {
        let ink = FACEPLATE.ink;
        well(painter, panel, 712.0, 60.0, 172.0, 366.0);
        let ms = p.meter_ms.value();
        panel.text(painter, 798.0, 78.0, Align2::CENTER_CENTER, "OUTPUT", panel.font(8.5), ink);
        let (levels, holds) = if ms { (self.ms_level, &mut self.ms_hold) } else { (self.level, &mut self.hold) };
        let names = if ms { ["M", "S"] } else { ["L", "R"] };
        for c in 0..2 {
            let x = 744.0 + c as f32 * 34.0;
            meter_bar(painter, panel, x, 22.0, levels[c]);
            panel.text(painter, x + 11.0, 304.0, Align2::CENTER_CENTER, names[c], panel.font(7.0), DIM);
        }
        for db in (0..=24).step_by(6) {
            let y = METER_TOP + db as f32 / METER_RANGE * METER_H;
            panel.line(painter, (806.0, y), (810.0, y), 1.0, DIM);
            panel.text(painter, 813.0, y, Align2::LEFT_CENTER, &format!("{}", -db), panel.font(6.5), DIM);
        }
        for c in 0..2 {
            if peak_readout(ui, painter, panel.rect(724.0 + c as f32 * 76.0, 314.0, 72.0, 20.0), holds[c]) {
                *holds = [-150.0; 2];
            }
        }

        // Meter mode
        panel.text(painter, 798.0, 348.0, Align2::CENTER_CENTER, "METER MODE", panel.font(7.0), ink);
        panel.text(painter, 754.0, 368.0, Align2::RIGHT_CENTER, "L-R", panel.font(8.0), if ms { DIM } else { CYAN });
        Toggle::new(&p.meter_ms, setter).horizontal().show(ui, panel.rect(776.0, 356.0, 44.0, 24.0)).on_hover_text("Meter mode: left and right, or mid and side levels. Peak readouts are only reliable for clips in L-R mode");
        panel.text(painter, 842.0, 368.0, Align2::LEFT_CENTER, "M-S", panel.font(8.0), if ms { CYAN } else { DIM });

        // Correlation: +1 mono, 0 unrelated, -1 opposite polarity
        panel.text(painter, 798.0, 390.0, Align2::CENTER_CENTER, "CORRELATION", panel.font(6.5), DIM);
        let bar = panel.rect(728.0, 398.0, 140.0, 10.0);
        painter.rect_filled(bar, CornerRadius::same(2), Color32::from_rgb(8, 10, 13));
        let mid = bar.center().x;
        let x = mid + self.correlation.clamp(-1.0, 1.0) * bar.width() / 2.0;
        let fill = Rect::from_x_y_ranges(mid.min(x)..=mid.max(x), bar.y_range());
        painter.rect_filled(fill, CornerRadius::same(2), if self.correlation < 0.0 { RED } else { CYAN }.gamma_multiply(0.8));
        painter.line_segment([pos2(mid, bar.top()), pos2(mid, bar.bottom())], Stroke::new(panel.len(1.0), DIM));
        for (frac, text) in [(0.0, "-1"), (0.5, "0"), (1.0, "+1")] {
            panel.text(painter, 728.0 + 140.0 * frac, 416.0, Align2::CENTER_CENTER, text, panel.font(6.0), DIM);
        }
        let hover = ui.allocate_rect(bar.expand(panel.len(4.0)), Sense::hover());
        hover.on_hover_text(format!("Output correlation {:+.2}: +1 is mono, 0 unrelated channels, below 0 cancels in mono", self.correlation));
    }
}
