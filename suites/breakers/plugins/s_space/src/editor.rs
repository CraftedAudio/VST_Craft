//! The S-Space front panel: a graphite console under a violet header. Left, the input meters,
//! the mute overview and the Input fader. Center, the delay display (teal) over the four delay
//! strips, and the reverb display (amber) over the four reverb strips. Right, the output
//! meters, Mix (with its lock) and the Output fader.
//!
//! Touching a strip (or its name tab, or the arrows on a display) selects that processor; each
//! display shows the selected delay or reverb. The delay display's bottom row routes each delay
//! to the reverbs (A to D) and the mix (Out); the Routing tab swaps the display for the send
//! level faders.

use crate::params::{EchoParams, SSpaceParams, StripParams, Vso};
use crate::Shared;
use breakers_dsp::space::{mod_shape, slap_ms, OFF_DB};
use breakers_kit::controls::{drive, led_ladder, value_tip, Axis};
use breakers_kit::panel::{keep_aspect, vertical_gradient};
use breakers_kit::session as ss;
use breakers_kit::{toolbar, LampButton, Panel};
use craft_dsp::tempo::NOTES;
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(1000.0, 600.0);
const TOOLBAR: f32 = 30.0;

const BODY_TOP: Color32 = Color32::from_rgb(46, 47, 52);
const BODY_BOTTOM: Color32 = Color32::from_rgb(26, 27, 30);
const HEADER_TOP: Color32 = Color32::from_rgb(104, 52, 178);
const HEADER_BOTTOM: Color32 = Color32::from_rgb(50, 20, 98);
const STRIP_TOP: Color32 = Color32::from_rgb(44, 46, 51);
const STRIP_BOTTOM: Color32 = Color32::from_rgb(30, 31, 35);
const INK: Color32 = Color32::from_rgb(206, 206, 212);
const DIM: Color32 = Color32::from_rgb(118, 118, 126);
const SOLO: Color32 = Color32::from_rgb(250, 204, 60);

/// The two display colors: teal for the delays, amber for the reverbs.
#[derive(Clone, Copy)]
struct Lcd {
    bg: Color32,
    ink: Color32,
    dim: Color32,
}

const TEAL: Lcd = Lcd { bg: Color32::from_rgb(5, 24, 30), ink: Color32::from_rgb(96, 226, 232), dim: Color32::from_rgb(34, 92, 100) };
const AMBER: Lcd = Lcd { bg: Color32::from_rgb(30, 15, 5), ink: Color32::from_rgb(255, 172, 64), dim: Color32::from_rgb(110, 64, 26) };

const DELAY_NAMES: [&str; 4] = ["TAPE", "THROW", "SLAP", "CROWD"];
const REVERB_NAMES: [&str; 4] = ["PLATE", "ROOM", "HALL", "SPACE"];
const IDS: [&str; 8] = ["1", "2", "3", "4", "A", "B", "C", "D"];

/// Left edges of the delay and reverb sections; each strip is `STRIP_W` wide.
const DELAY_X: f32 = 104.0;
const REVERB_X: f32 = 504.0;
const STRIP_W: f32 = 98.0;
/// The displays and the strips.
const LCD_TOP: f32 = 52.0;
const LCD_H: f32 = 206.0;
const STRIP_TOP_Y: f32 = 266.0;
/// Fader travel (design units).
const FADER_TOP: f32 = 362.0;
const FADER_H: f32 = 190.0;
const FADER_W: f32 = 24.0;
const IO_FADER_TOP: f32 = 326.0;
const IO_FADER_H: f32 = 222.0;
/// Level meters: -36 to 0 dBFS.
const METER_MIN: f32 = -36.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<SSpaceParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<SSpaceEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("S-Space").with_resize_hint(hint),
        SSpaceEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            delay_sel: 0,
            reverb_sel: 0,
            sends_open: false,
            input: [-150.0; 2],
            output: [-150.0; 2],
            input_clip: false,
            output_clip: false,
            strips: [-150.0; 8],
            last_frame: Instant::now(),
        },
    )
}

pub struct SSpaceEditor {
    params: Arc<SSpaceParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// The processors shown on the two displays.
    delay_sel: usize,
    reverb_sel: usize,
    /// The delay display shows the send level faders.
    sends_open: bool,
    /// Meter levels with fall-back (dB) and the latched clip lights.
    input: [f32; 2],
    output: [f32; 2],
    input_clip: bool,
    output_clip: bool,
    strips: [f32; 8],
    last_frame: Instant,
}

impl NiceEguiApp for SSpaceEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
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
            self.input[c] = i.max(self.input[c] - 24.0 * dt);
            self.input_clip |= i > -0.01;
            let o = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            self.output[c] = o.max(self.output[c] - 24.0 * dt);
            self.output_clip |= o > -0.01;
        }
        for (level, peak) in self.strips.iter_mut().zip(&s.strip_peak) {
            *level = to_db(peak.swap(0.0, Ordering::Relaxed)).max(*level - 24.0 * dt);
        }
        let active = self.input.iter().chain(&self.output).chain(&self.strips).any(|v| *v > -100.0);

        let params = self.params.clone();
        let blinking = params.strips().iter().any(|st| st.solo.value() || st.mute.value());
        ResizableWindow::new("s_space").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            self.presets.set_locked(params.mix_lock.value().then_some(crate::factory::LOCKED_BY_MIX_LOCK));
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(14));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || blinking || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn mono(panel: &Panel, size: f32) -> FontId {
    FontId::monospace(panel.len(size))
}

/// Design-space y of a normalized fader position.
fn fader_y(top: f32, h: f32, norm: f32) -> f32 {
    let cap = FADER_W * 1.25;
    top + h - cap / 2.0 - norm * (h - cap)
}

fn meter_y(top: f32, h: f32, db: f32) -> f32 {
    top + h - (db - METER_MIN) / -METER_MIN * h
}

fn level_text(db: f32) -> String {
    if db <= OFF_DB + 0.05 { "-inf".to_owned() } else { format!("{db:.1}") }
}

/// A slow blink for flashing mute lights.
fn blink(ui: &Ui) -> bool {
    (ui.input(|i| i.time) * 2.5).fract() < 0.5
}

fn toggle_once(setter: &ParamSetter, p: &BoolParam, value: bool) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, value);
    setter.end_set_parameter(p);
}

impl SSpaceEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &SSpaceParams) {
        let painter = ui.painter_at(panel.rect);
        Self::chassis(&painter, panel);
        LampButton::new(&p.bypass, setter).lamp(Color32::from_rgb(240, 70, 60)).text("BYPASS").show(ui, panel.rect(900.0, 18.0, 64.0, 20.0));
        self.input_column(ui, panel, &painter, setter, p);
        self.output_column(ui, panel, &painter, setter, p);
        for i in 0..8 {
            self.strip(ui, panel, &painter, setter, p, i);
        }
        if self.sends_open {
            self.sends_display(ui, panel, &painter, setter, p);
        } else {
            self.delay_display(ui, panel, &painter, setter, p);
        }
        self.routing_row(ui, panel, &painter, setter, p);
        self.reverb_display(ui, panel, &painter, setter, p);
    }

    /// The body, the header and the section grooves.
    fn chassis(painter: &Painter, panel: &Panel) {
        let body = panel.rect(6.0, 6.0, 988.0, 588.0);
        let corner = CornerRadius::same(panel.len(14.0) as u8);
        painter.rect_filled(body.translate(vec2(0.0, panel.len(3.0))), corner, Color32::from_black_alpha(120));
        painter.rect_filled(body, corner, BODY_BOTTOM);
        painter.add(vertical_gradient(body.shrink(panel.len(8.0)), BODY_TOP, BODY_BOTTOM));
        painter.rect_stroke(body, corner, Stroke::new(panel.len(1.5), Color32::from_black_alpha(160)), StrokeKind::Inside);

        // The header
        let head = panel.rect(12.0, 10.0, 976.0, 36.0);
        let hc = CornerRadius { nw: panel.len(10.0) as u8, ne: panel.len(10.0) as u8, sw: panel.len(3.0) as u8, se: panel.len(3.0) as u8 };
        painter.rect_filled(head, hc, HEADER_BOTTOM);
        painter.add(vertical_gradient(head.shrink2(vec2(panel.len(8.0), panel.len(2.0))), HEADER_TOP, HEADER_BOTTOM));
        painter.rect_filled(Rect::from_min_max(head.min + vec2(panel.len(10.0), panel.len(2.0)), pos2(head.max.x - panel.len(10.0), head.min.y + head.height() * 0.42)), CornerRadius::same(panel.len(6.0) as u8), Color32::from_white_alpha(20));
        painter.rect_stroke(head, hc, Stroke::new(panel.len(1.2), Color32::from_black_alpha(150)), StrokeKind::Inside);
        panel.screw(painter, 28.0, 28.0, 4.5);
        panel.screw(painter, 972.0, 28.0, 4.5);
        let font = panel.font(22.0);
        panel.text(painter, 47.5, 29.5, Align2::LEFT_CENTER, "S-SPACE", font.clone(), Color32::from_rgb(28, 8, 56));
        panel.text(painter, 46.0, 28.0, Align2::LEFT_CENTER, "S-SPACE", font, Color32::from_rgb(244, 238, 252));
        panel.text(painter, 160.0, 32.0, Align2::LEFT_CENTER, "DELAY & REVERB CONSOLE", panel.font(9.5), Color32::from_rgb(206, 186, 240));
        panel.series_badge(painter, 560.0, 28.0, &crate::SERIES, 8.5, Color32::from_rgb(214, 200, 240));

        // Section grooves
        for x in [98.0, 500.0, 902.0] {
            panel.line(painter, (x, 52.0), (x, 590.0), 2.0, Color32::from_black_alpha(140));
            panel.line(painter, (x + 1.5, 52.0), (x + 1.5, 590.0), 1.0, Color32::from_white_alpha(14));
        }
    }

    /// A level meter (one or two ladders) with clip lights; returns true when clicked.
    #[allow(clippy::too_many_arguments)]
    fn meter(ui: &mut Ui, panel: &Panel, painter: &Painter, x: f32, levels: &[f32], clip: bool, tip: &str) -> bool {
        let (top, h) = (70.0, 112.0);
        let well = panel.rect(x, 56.0, 46.0, 132.0);
        painter.rect_filled(well, CornerRadius::same(panel.len(4.0) as u8), Color32::from_rgb(10, 10, 12));
        painter.rect_stroke(well, CornerRadius::same(panel.len(4.0) as u8), Stroke::new(panel.len(1.0), Color32::from_white_alpha(12)), StrokeKind::Inside);
        let segs: Vec<(f32, Color32)> = (0..18)
            .map(|i| {
                let th = METER_MIN + -METER_MIN * i as f32 / 18.0;
                let color = if th >= -4.0 { Color32::from_rgb(244, 64, 52) } else if th >= -12.0 { Color32::from_rgb(250, 206, 60) } else { Color32::from_rgb(96, 224, 84) };
                (th, color)
            })
            .collect();
        let n = levels.len() as f32;
        let w = if levels.len() == 1 { 10.0 } else { 8.0 };
        for (c, level) in levels.iter().enumerate() {
            let lx = x + 23.0 - n * (w + 2.0) / 2.0 + c as f32 * (w + 4.0) + 1.0;
            led_ladder(painter, panel.rect(lx, top, w, h), *level, &segs, true);
            painter.rect_filled(panel.rect(lx, 60.0, w, 5.0), CornerRadius::same(1), if clip { Color32::from_rgb(250, 50, 40) } else { Color32::from_rgb(60, 18, 16) });
        }
        for db in [0.0, -6.0, -12.0, -24.0, -36.0] {
            panel.text(painter, x + 41.0, meter_y(top, h, db).clamp(top + 3.0, top + h - 3.0), Align2::RIGHT_CENTER, &format!("{}", -db as i32), panel.font(6.5), DIM);
        }
        ui.allocate_rect(well, Sense::click()).on_hover_text(tip).clicked()
    }

    /// The scale beside a fader: (dB value, label) marks at their normalized positions.
    fn fader_scale(painter: &Painter, panel: &Panel, cx: f32, top: f32, h: f32, param: &FloatParam, marks: &[(f32, &str)]) {
        for (v, label) in marks {
            let y = fader_y(top, h, param.preview_normalized(*v));
            panel.line(painter, (cx + 14.0, y), (cx + 18.0, y), 1.0, DIM);
            panel.text(painter, cx + 20.0, y, Align2::LEFT_CENTER, label, panel.font(6.5), DIM);
        }
    }

    /// Left: input meters, mute overview, Input fader.
    fn input_column(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SSpaceParams) {
        let mono_in = self.shared.mono.load(Ordering::Relaxed);
        let levels: Vec<f32> = if mono_in { vec![self.input[0]] } else { self.input.to_vec() };
        if Self::meter(ui, panel, painter, 30.0, &levels, self.input_clip, "Input level after the input fader (peak, -36 to 0 dBFS). Click to clear the clip lights") {
            self.input_clip = false;
        }

        // The mute overview: every processor's mute, delays left, reverbs right
        panel.text(painter, 53.0, 202.0, Align2::CENTER_CENTER, "MUTE", panel.font(8.5), INK);
        let strips = p.strips();
        let any_solo = strips.iter().any(|st| st.solo.value());
        for (i, st) in strips.iter().enumerate() {
            let (col, row) = (i / 4, i % 4);
            let r = panel.rect(28.0 + col as f32 * 26.0, 212.0 + row as f32 * 23.0, 22.0, 19.0);
            let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(format!("{}: click to mute or unmute", if i < 4 { DELAY_NAMES[i] } else { REVERB_NAMES[i - 4] }));
            let lcd = if i < 4 { TEAL } else { AMBER };
            let muted = st.mute.value();
            let silenced = muted || (any_solo && !st.solo.value());
            painter.rect_filled(r, CornerRadius::same(panel.len(2.5) as u8), if muted { lcd.ink.gamma_multiply(0.75) } else if resp.hovered() { Color32::from_rgb(40, 42, 46) } else { Color32::from_rgb(24, 25, 28) });
            painter.rect_stroke(r, CornerRadius::same(panel.len(2.5) as u8), Stroke::new(panel.len(1.0), if silenced { lcd.ink } else { lcd.dim }), StrokeKind::Inside);
            painter.text(r.center(), Align2::CENTER_CENTER, IDS[i], mono(panel, 10.0), if muted { lcd.bg } else { lcd.ink });
            if resp.clicked() {
                toggle_once(setter, &st.mute, !muted);
            }
        }

        let cx = 54.0;
        Self::fader_scale(painter, panel, cx, IO_FADER_TOP, IO_FADER_H, &p.input, &[(12.0, "+12"), (6.0, "+6"), (0.0, "0"), (-6.0, "-6"), (-12.0, "-12")]);
        ss::fader(ui, panel, painter, setter, &[&p.input], Rect::from_min_size(pos2(cx - FADER_W / 2.0, IO_FADER_TOP), vec2(FADER_W, IO_FADER_H)), "Input: level into S-Space, -12 to +12 dB");
        panel.text(painter, cx, 566.0, Align2::CENTER_CENTER, "INPUT", panel.font(9.5), INK);
        panel.text(painter, cx, 582.0, Align2::CENTER_CENTER, &format!("{:+.1} dB", p.input.value()), panel.font(8.0), DIM);
    }

    /// Right: output meters, Mix with its lock, Output fader.
    fn output_column(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SSpaceParams) {
        if Self::meter(ui, panel, painter, 924.0, &self.output, self.output_clip, "Output level (peak, -36 to 0 dBFS). Click to clear the clip lights") {
            self.output_clip = false;
        }
        panel.text(painter, 946.0, 204.0, Align2::CENTER_CENTER, "MIX", panel.font(9.5), INK);
        ss::knob(ui, panel, painter, setter, &[&p.mix], 946.0, 238.0, 16.0, "DRY", "WET", false, "Mix: dry (0 %) to wet (100 %). The wet path is band-limited like a 44.1 kHz unit");
        ss::readout(painter, panel, 936.0, 282.0, 44.0, &format!("{:.1}", p.mix.value()));
        // The lock: keeps the mix when loading presets
        let locked = p.mix_lock.value();
        let lr = panel.rect(962.0, 273.0, 18.0, 18.0);
        let resp = ui.allocate_rect(lr, Sense::click()).on_hover_text(if locked { "Mix locked: loading a preset keeps the mix. Click to unlock" } else { "Lock the mix, so loading a preset doesn't change it" });
        painter.rect_filled(lr, CornerRadius::same(panel.len(2.0) as u8), if locked { ss::AMBER_FILL } else if resp.hovered() { Color32::from_rgb(66, 67, 72) } else { Color32::from_rgb(44, 45, 49) });
        let ink = if locked { Color32::from_rgb(40, 22, 10) } else { INK };
        let c = lr.center();
        let u = panel.len(1.0);
        painter.rect_filled(Rect::from_center_size(c + vec2(0.0, 2.5 * u), vec2(9.0 * u, 7.0 * u)), CornerRadius::same(1), ink);
        let arc: Vec<Pos2> = (0..=10).map(|k| {
            let a = std::f32::consts::PI * (1.0 + k as f32 / 10.0);
            c + vec2(a.cos() * 3.2 * u + if locked { 0.0 } else { 1.5 * u }, -1.0 * u + a.sin() * 4.0 * u)
        }).collect();
        painter.add(Shape::line(arc, Stroke::new(1.4 * u, ink)));
        if resp.clicked() {
            toggle_once(setter, &p.mix_lock, !locked);
        }

        let cx = 940.0;
        Self::fader_scale(painter, panel, cx, IO_FADER_TOP, IO_FADER_H, &p.output, &[(12.0, "+12"), (6.0, "+6"), (0.0, "0"), (-6.0, "-6"), (-12.0, "-12")]);
        ss::fader(ui, panel, painter, setter, &[&p.output], Rect::from_min_size(pos2(cx - FADER_W / 2.0, IO_FADER_TOP), vec2(FADER_W, IO_FADER_H)), "Output: level out of S-Space, -12 to +12 dB");
        panel.text(painter, 946.0, 566.0, Align2::CENTER_CENTER, "OUTPUT", panel.font(9.5), INK);
        panel.text(painter, 946.0, 582.0, Align2::CENTER_CENTER, &format!("{:+.1} dB", p.output.value()), panel.font(8.0), DIM);
    }

    /// A processor strip: fader readout, HP and LP, solo and mute, the fader and the name tab.
    fn strip(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SSpaceParams, i: usize) {
        let delay = i < 4;
        let k = i % 4;
        let x0 = if delay { DELAY_X } else { REVERB_X } + k as f32 * STRIP_W;
        let cx = x0 + STRIP_W / 2.0;
        let lcd = if delay { TEAL } else { AMBER };
        let st: &StripParams = p.strips()[i];
        let selected = if delay { self.delay_sel == k } else { self.reverb_sel == k };
        let name = if delay { DELAY_NAMES[k] } else { REVERB_NAMES[k] };

        // Background (clicking it selects the strip)
        let bg = panel.rect(x0 + 2.0, STRIP_TOP_Y, STRIP_W - 4.0, 326.0);
        if ui.allocate_rect(bg, Sense::click()).clicked() {
            self.select(i);
        }
        let c = CornerRadius::same(panel.len(4.0) as u8);
        painter.rect_filled(bg.expand(panel.len(1.0)), c, Color32::from_rgb(8, 8, 10));
        painter.add(vertical_gradient(bg, STRIP_TOP, STRIP_BOTTOM));
        painter.rect_stroke(bg, c, Stroke::new(panel.len(1.0), Color32::from_white_alpha(10)), StrokeKind::Inside);

        // Fader value
        let rr = panel.rect(cx - 34.0, 272.0, 68.0, 20.0);
        painter.rect_filled(rr, CornerRadius::same(panel.len(2.0) as u8), lcd.bg);
        painter.rect_stroke(rr, CornerRadius::same(panel.len(2.0) as u8), Stroke::new(panel.len(1.0), Color32::from_black_alpha(180)), StrokeKind::Inside);
        painter.text(rr.center(), Align2::CENTER_CENTER, level_text(st.fader.value()), mono(panel, 12.0), lcd.ink);

        // HP and LP
        let filter_tip = |f: &str| format!("{name} {f}: removes {} at the output of the processor", if f == "HP" { "lows (20 Hz is off)" } else { "highs (20 kHz is off)" });
        ss::knob(ui, panel, painter, setter, &[&st.hp], cx - 20.0, 310.0, 10.0, "", "", false, &filter_tip("HP"));
        ss::knob(ui, panel, painter, setter, &[&st.lp], cx + 20.0, 310.0, 10.0, "", "", false, &filter_tip("LP"));
        panel.text(painter, cx - 20.0, 329.0, Align2::CENTER_CENTER, "HP", panel.font(7.0), DIM);
        panel.text(painter, cx + 20.0, 329.0, Align2::CENTER_CENTER, "LP", panel.font(7.0), DIM);

        // Solo and mute. A mute light flashes while another processor is soloed; a reverb's
        // flashes gray when a delay routed to it is muted
        let flash = blink(ui);
        let any_solo = p.strips().iter().any(|s| s.solo.value());
        let solo = st.solo.value();
        let resp = ss::button(ui, panel, painter, Rect::from_min_size(pos2(cx - 30.0, 338.0), vec2(26.0, 16.0)), "", false, ss::Look::Fill, false, 8.0)
            .on_hover_text(format!("Solo {name}: only soloed processors reach the mix"));
        Self::paint_switch(painter, panel, resp.rect, "S", solo, SOLO);
        if resp.clicked() {
            toggle_once(setter, &st.solo, !solo);
        }
        let muted = st.mute.value();
        let starved = !delay && p.routes().iter().zip(p.strips()).any(|(r, d)| r.to()[k].value() && d.mute.value());
        let resp = ss::button(ui, panel, painter, Rect::from_min_size(pos2(cx + 4.0, 338.0), vec2(26.0, 16.0)), "", false, ss::Look::Fill, false, 8.0)
            .on_hover_text(if starved { format!("Mute {name}. A delay routed to it is muted, so it isn't getting that input") } else { format!("Mute {name} (sends included)") });
        let lit = muted || (any_solo && !solo && flash);
        Self::paint_switch(painter, panel, resp.rect, "M", lit, lcd.ink);
        if starved && !muted && flash {
            painter.rect_stroke(resp.rect.expand(panel.len(1.5)), CornerRadius::same(panel.len(3.0) as u8), Stroke::new(panel.len(1.5), Color32::from_gray(170)), StrokeKind::Outside);
        }
        if resp.clicked() {
            toggle_once(setter, &st.mute, !muted);
        }

        // The fader
        let marks = [(10.0, "10"), (5.0, "5"), (0.0, "0"), (-5.0, "-5"), (-10.0, "-10"), (-20.0, "-20"), (-30.0, "-30"), (OFF_DB, "-inf")];
        Self::fader_scale(painter, panel, cx, FADER_TOP, FADER_H, &st.fader, &marks);
        let resp = ss::fader(ui, panel, painter, setter, &[&st.fader], Rect::from_min_size(pos2(cx - FADER_W / 2.0, FADER_TOP), vec2(FADER_W, FADER_H)), &format!("{name}: output level, -inf to +10 dB"));
        if resp.drag_started() || resp.clicked() {
            self.select(i);
        }

        // The name tab, lit when selected, with an activity light
        let tab = panel.rect(x0 + 6.0, 560.0, STRIP_W - 12.0, 24.0);
        let resp = ui.allocate_rect(tab, Sense::click()).on_hover_text(format!("Show {name} on the display"));
        let tc = CornerRadius::same(panel.len(3.0) as u8);
        if selected {
            painter.rect_filled(tab.expand(panel.len(2.0)), CornerRadius::same(panel.len(5.0) as u8), lcd.ink.gamma_multiply(0.2));
            painter.rect_filled(tab, tc, lcd.ink.gamma_multiply(0.85));
        } else {
            painter.rect_filled(tab, tc, if resp.hovered() { Color32::from_rgb(40, 42, 46) } else { Color32::from_rgb(16, 16, 19) });
        }
        let ink = if selected { lcd.bg } else { lcd.ink };
        painter.text(panel.pos(x0 + 16.0, 572.0), Align2::LEFT_CENTER, IDS[i], mono(panel, 12.0), ink);
        painter.text(panel.pos(cx + 4.0, 572.0), Align2::CENTER_CENTER, name, panel.font(8.5), ink);
        let level = self.strips[i];
        let glow = ((level + 48.0) / 36.0).clamp(0.0, 1.0);
        painter.circle_filled(panel.pos(x0 + STRIP_W - 16.0, 572.0), panel.len(2.6), if selected { lcd.bg.gamma_multiply(0.4 + 0.6 * glow) } else { lcd.ink.gamma_multiply(0.15 + 0.85 * glow) });
        if resp.clicked() {
            self.select(i);
        }
    }

    fn paint_switch(painter: &Painter, panel: &Panel, r: Rect, text: &str, lit: bool, color: Color32) {
        let c = CornerRadius::same(panel.len(3.0) as u8);
        if lit {
            painter.rect_filled(r.expand(panel.len(2.0)), CornerRadius::same(panel.len(5.0) as u8), color.gamma_multiply(0.15));
            painter.rect_filled(r, c, color.gamma_multiply(0.85));
        }
        painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(8.5), if lit { Color32::from_rgb(20, 20, 22) } else { ss::LABEL });
    }

    fn select(&mut self, i: usize) {
        if i < 4 {
            self.delay_sel = i;
        } else {
            self.reverb_sel = i - 4;
        }
    }

    /// A display's glass and frame.
    fn glass(painter: &Painter, panel: &Panel, x: f32, lcd: &Lcd) -> Rect {
        let r = panel.rect(x + 4.0, LCD_TOP, 2.0 * 196.0 - 8.0 + 4.0, LCD_H);
        let c = CornerRadius::same(panel.len(5.0) as u8);
        painter.rect_filled(r.expand(panel.len(3.0)), CornerRadius::same(panel.len(7.0) as u8), Color32::from_rgb(8, 8, 10));
        painter.rect_filled(r, c, lcd.bg);
        // Faint scan lines and a sheen
        for k in 0..(LCD_H as usize / 3) {
            let y = LCD_TOP + k as f32 * 3.0;
            panel.line(painter, (x + 6.0, y), (x + 392.0, y), 0.6, Color32::from_black_alpha(30));
        }
        painter.rect_filled(Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + r.height() * 0.3)), c, Color32::from_white_alpha(5));
        painter.rect_stroke(r, c, Stroke::new(panel.len(1.0), Color32::from_white_alpha(14)), StrokeKind::Inside);
        r
    }

    /// A framed box inside a display.
    fn frame(painter: &Painter, panel: &Panel, area: Rect, lcd: &Lcd) {
        painter.rect_stroke(panel.rect(area.left(), area.top(), area.width(), area.height()), CornerRadius::same(panel.len(2.0) as u8), Stroke::new(panel.len(1.0), lcd.dim), StrokeKind::Inside);
    }

    /// The header of a display: ID, name, arrows and the MOD knob. Returns -1/+1 when an arrow
    /// was clicked.
    #[allow(clippy::too_many_arguments)]
    fn header(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, x: f32, id: &str, name: &str, modulation: &FloatParam, lcd: &Lcd, arrows: bool) -> i32 {
        let idr = panel.rect(x + 12.0, 60.0, 26.0, 28.0);
        painter.rect_filled(idr, CornerRadius::same(panel.len(2.0) as u8), lcd.ink);
        painter.text(idr.center(), Align2::CENTER_CENTER, id, mono(panel, 18.0), lcd.bg);
        panel.text(painter, x + 46.0, 74.0, Align2::LEFT_CENTER, name, mono(panel, 22.0), lcd.ink);
        let mut step = 0;
        if arrows {
            panel.text(painter, x + 158.0, 66.0, Align2::CENTER_CENTER, "FX", panel.font(7.5), lcd.dim);
            for (dx, dir, glyph) in [(176.0, -1, "<"), (196.0, 1, ">")] {
                let r = panel.rect(x + dx - 9.0, 63.0, 18.0, 22.0);
                let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(if dir < 0 { "Previous processor" } else { "Next processor" });
                painter.text(r.center(), Align2::CENTER_CENTER, glyph, mono(panel, 18.0), if resp.hovered() { Color32::WHITE } else { lcd.ink });
                if resp.clicked() {
                    step = dir;
                }
            }
        }
        // MOD: value and a ring knob with its four depth zones
        let v = modulation.value();
        panel.text(painter, x + 326.0, 64.0, Align2::RIGHT_CENTER, "MOD:", panel.font(7.5), lcd.dim);
        panel.text(painter, x + 326.0, 82.0, Align2::RIGHT_CENTER, &format!("{v:.1}"), mono(panel, 14.0), lcd.ink);
        let (cx, cy, r) = (x + 356.0, 74.0, 15.0);
        let c = panel.pos(cx, cy);
        let resp = ui.allocate_rect(Rect::from_center_size(c, egui::Vec2::splat(panel.len(r * 2.4))), Sense::click_and_drag());
        let (depth, rate) = mod_shape(v);
        let tip = if v <= 0.0 { "MOD: off. Four zones of rising depth; within each, the rate rises from slow to fast".to_owned() } else { format!("MOD: depth zone {} of 4, rate {rate:.2} Hz", (depth * 4.0) as u32) };
        let resp = resp.on_hover_text(tip);
        drive(ui, &resp, modulation, setter, Axis::Vertical, 250.0);
        let sweep = std::f32::consts::PI * 1.5;
        let angle = |t: f32| std::f32::consts::PI * 0.75 + t * sweep;
        for zone in 0..4 {
            let pts: Vec<Pos2> = (0..=8).map(|s| {
                let t = (zone as f32 + 0.08 + 0.84 * s as f32 / 8.0) / 4.0;
                c + egui::Vec2::angled(angle(t)) * panel.len(r + 4.0)
            }).collect();
            let lit = v > zone as f32 * 25.0;
            painter.add(Shape::line(pts, Stroke::new(panel.len(1.2 + zone as f32 * 0.7), if lit { lcd.ink } else { lcd.dim })));
        }
        painter.circle_stroke(c, panel.len(r), Stroke::new(panel.len(2.0), lcd.ink));
        let d = egui::Vec2::angled(angle(modulation.unmodulated_normalized_value()));
        painter.line_segment([c + d * panel.len(r * 0.25), c + d * panel.len(r * 0.85)], Stroke::new(panel.len(2.0), lcd.ink));
        panel.text(painter, cx - 12.0, cy + 22.0, Align2::CENTER_CENTER, "0", panel.font(6.5), lcd.dim);
        panel.text(painter, cx + 12.0, cy + 22.0, Align2::CENTER_CENTER, "100", panel.font(6.5), lcd.dim);
        step
    }

    /// A value field in a display: "LABEL value". Drag it (or use the wheel, double-click to
    /// type, Ctrl+click to reset); disabled fields are dimmed and show `text` if given.
    #[allow(clippy::too_many_arguments)]
    fn field<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, x: f32, y: f32, w: f32, label: &str, text: Option<String>, enabled: bool, lcd: &Lcd, tip: &str) -> Response {
        let r = panel.rect(x, y - 9.0, w, 18.0);
        let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
        let resp = ui.allocate_rect(r, sense).on_hover_text(tip);
        if enabled {
            drive(ui, &resp, param, setter, Axis::Vertical, 300.0);
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                painter.rect_filled(r, CornerRadius::same(panel.len(2.0) as u8), lcd.ink.gamma_multiply(0.08));
            }
        }
        let value = text.unwrap_or_else(|| param.to_string());
        let ink = if enabled { lcd.ink } else { lcd.dim };
        panel.text(painter, x + 3.0, y, Align2::LEFT_CENTER, label, mono(panel, 11.0), ink.gamma_multiply(0.85));
        panel.text(painter, x + w - 3.0, y, Align2::RIGHT_CENTER, &value, mono(panel, 13.0), ink);
        resp
    }

    /// A small ON/OFF switch in a display.
    #[allow(clippy::too_many_arguments)]
    fn pill(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &BoolParam, x: f32, y: f32, lcd: &Lcd, tip: &str) {
        let r = panel.rect(x, y - 7.0, 28.0, 14.0);
        let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
        let on = param.value();
        let c = CornerRadius::same(panel.len(7.0) as u8);
        if on {
            painter.rect_filled(r, c, lcd.ink);
        } else {
            painter.rect_stroke(r, c, Stroke::new(panel.len(1.0), if resp.hovered() { lcd.ink } else { lcd.dim }), StrokeKind::Inside);
        }
        painter.text(r.center(), Align2::CENTER_CENTER, if on { "ON" } else { "OFF" }, panel.font(7.5), if on { lcd.bg } else { lcd.ink });
        if resp.clicked() {
            toggle_once(setter, param, !on);
        }
    }

    fn note_text(p: &IntParam) -> String {
        NOTES[p.value().clamp(0, NOTES.len() as i32 - 1) as usize].0.to_owned()
    }

    /// The delay display for the selected delay.
    fn delay_display(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SSpaceParams) {
        let x = DELAY_X - 4.0;
        Self::glass(painter, panel, x, &TEAL);
        let k = self.delay_sel;
        let st = p.strips()[k];
        let step = Self::header(ui, panel, painter, setter, x, IDS[k], DELAY_NAMES[k], &st.modulation, &TEAL, true);
        if step != 0 {
            self.delay_sel = (k as i32 + step).rem_euclid(4) as usize;
        }
        let bpm = self.shared.bpm.load(Ordering::Relaxed);
        match k {
            0 => self.echo_body(ui, panel, painter, setter, &p.tape_echo, "Tape", bpm),
            1 => {
                // Throw: the trigger enable and the trigger itself
                panel.text(painter, x + 46.0, 98.0, Align2::LEFT_CENTER, "TRIGGER", panel.font(7.5), TEAL.ink);
                Self::pill(ui, panel, painter, setter, &p.throw_trig_on, x + 88.0, 98.0, &TEAL, "Trigger On: the input reaches the taps only while the trigger button is held (or automated)");
                let r = panel.rect(x + 122.0, 91.0, 30.0, 14.0);
                let enabled = p.throw_trig_on.value();
                let resp = ui.allocate_rect(r, Sense::click_and_drag()).on_hover_text("Hold to open the taps' input (when Trigger is on)");
                let held = enabled && resp.is_pointer_button_down_on();
                if held != p.throw_trigger.value() && (enabled || p.throw_trigger.value()) {
                    toggle_once(setter, &p.throw_trigger, held);
                }
                let c = CornerRadius::same(panel.len(3.0) as u8);
                let fill = if p.throw_trigger.value() { TEAL.ink } else if enabled && resp.hovered() { TEAL.dim } else { Color32::from_rgb(12, 40, 48) };
                painter.rect_filled(r, c, fill);
                painter.rect_stroke(r, c, Stroke::new(panel.len(1.0), if enabled { TEAL.ink } else { TEAL.dim }), StrokeKind::Inside);
                painter.circle_filled(r.center(), panel.len(2.5), if p.throw_trigger.value() { TEAL.bg } else if enabled { TEAL.ink } else { TEAL.dim });
                self.echo_body(ui, panel, painter, setter, &p.throw_echo, "Throw", bpm);
            }
            2 => {
                Self::frame(painter, panel, Rect::from_min_size(pos2(x + 12.0, 104.0), vec2(376.0, 96.0)), &TEAL);
                panel.text(painter, x + 200.0, 116.0, Align2::CENTER_CENTER, "DELAY TIME:", mono(panel, 12.0), TEAL.ink);
                panel.text(painter, x + 22.0, 140.0, Align2::LEFT_CENTER, "VSO:", mono(panel, 11.0), TEAL.ink.gamma_multiply(0.85));
                let vso = p.slap_vso.value();
                for (i, (v, label)) in [(Vso::Ips7, "7.5"), (Vso::Ips15, "15"), (Vso::Ips30, "30")].into_iter().enumerate() {
                    let r = panel.rect(x + 58.0 + i as f32 * 40.0, 131.0, 36.0, 18.0);
                    let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(format!("{label} ips: sets the slap to {:.1} ms and loads this tape speed's EQ curve", slap_ms(i)));
                    let lit = vso == v;
                    if lit {
                        painter.rect_filled(r, CornerRadius::same(panel.len(2.0) as u8), TEAL.ink.gamma_multiply(0.2));
                    }
                    painter.text(r.center(), Align2::CENTER_CENTER, label, mono(panel, 13.0), if lit { TEAL.ink } else if resp.hovered() { TEAL.ink.gamma_multiply(0.7) } else { TEAL.dim });
                    if resp.clicked() {
                        setter.begin_set_parameter(&p.slap_vso);
                        setter.set_parameter(&p.slap_vso, v);
                        setter.end_set_parameter(&p.slap_vso);
                        setter.begin_set_parameter(&p.slap_time);
                        setter.set_parameter(&p.slap_time, slap_ms(i));
                        setter.end_set_parameter(&p.slap_time);
                    }
                }
                let synced = p.slap_sync.value();
                let text = synced.then(|| format!("{:.1} ms", NOTES[p.slap_note.value() as usize].1 * 60_000.0 / bpm.max(1.0)));
                Self::field(ui, panel, painter, setter, &p.slap_time, x + 196.0, 140.0, 186.0, "", text, !synced, &TEAL, "Slap delay time, 1 to 5000 ms (the EQ curve stays with the tape speed)");
                Self::pill(ui, panel, painter, setter, &p.slap_sync, x + 22.0, 176.0, &TEAL, "Sync: set the time as a note value of the host tempo");
                Self::field(ui, panel, painter, setter, &p.slap_note, x + 54.0, 176.0, 134.0, "SYNC:", Some(Self::note_text(&p.slap_note)), synced, &TEAL, "Note value (with Sync on)");
                Self::field(ui, panel, painter, setter, &p.slap_fb, x + 206.0, 176.0, 176.0, "FDBK:", None, true, &TEAL, "Feedback: how much of the slap returns to its input");
            }
            _ => {
                // Crowd: Tight to Wide
                Self::frame(painter, panel, Rect::from_min_size(pos2(x + 12.0, 104.0), vec2(376.0, 96.0)), &TEAL);
                panel.text(painter, x + 200.0, 122.0, Align2::CENTER_CENTER, &format!("{:.1}", p.crowd_width.value()), mono(panel, 16.0), TEAL.ink);
                Self::people(painter, panel, x + 48.0, 138.0, 1, &TEAL);
                Self::people(painter, panel, x + 352.0, 138.0, 6, &TEAL);
                panel.text(painter, x + 48.0, 182.0, Align2::CENTER_CENTER, "TIGHT", mono(panel, 11.0), TEAL.ink);
                panel.text(painter, x + 352.0, 182.0, Align2::CENTER_CENTER, "WIDE", mono(panel, 11.0), TEAL.ink);
                let (x0, x1, y) = (x + 96.0, x + 304.0, 168.0);
                let r = panel.rect(x0 - 10.0, y - 12.0, x1 - x0 + 20.0, 24.0);
                let resp = ui.allocate_rect(r, Sense::click_and_drag()).on_hover_text("Crowd: from a tight crowd to a wide one. Short, dark echoes that blur into a thickening, each later, darker and wider apart");
                drive(ui, &resp, &p.crowd_width, setter, Axis::Horizontal, panel.len(x1 - x0));
                panel.line(painter, (x0, y), (x1, y), 1.5, TEAL.dim);
                for t in [0.5, 1.0] {
                    painter.circle_filled(panel.pos(x0 + (x1 - x0) * t, y - 6.0), panel.len(1.2), TEAL.dim);
                }
                let px = x0 + (x1 - x0) * p.crowd_width.unmodulated_normalized_value();
                painter.circle_filled(panel.pos(px, y), panel.len(8.0), TEAL.bg);
                painter.circle_stroke(panel.pos(px, y), panel.len(8.0), Stroke::new(panel.len(2.0), TEAL.ink));
            }
        }
    }

    /// Little people: one for Tight, a crowd for Wide.
    fn people(painter: &Painter, panel: &Panel, x: f32, y: f32, count: usize, lcd: &Lcd) {
        let (spots, s): (&[(f32, f32)], f32) = if count == 1 { (&[(0.0, 6.0)], 1.6) } else { (&[(-10.0, 0.0), (0.0, -2.0), (10.0, 0.0), (-5.0, 10.0), (5.0, 10.0), (0.0, 20.0)], 1.0) };
        for (dx, dy) in spots {
            painter.circle_filled(panel.pos(x + dx, y + dy - 4.0 * s), panel.len(2.6 * s), lcd.ink);
            painter.rect_filled(panel.rect(x + dx - 3.5 * s, y + dy, 7.0 * s, 7.0 * s), CornerRadius::same(panel.len(2.0 * s) as u8), lcd.ink);
        }
    }

    /// Tape and Throw: the two tap panels and Offset.
    #[allow(clippy::too_many_arguments)]
    fn echo_body(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, e: &EchoParams, name: &str, bpm: f32) {
        let x = DELAY_X - 4.0;
        let taps = [(&e.t1, &e.sync1, &e.note1, &e.fb1), (&e.t2, &e.sync2, &e.note2, &e.fb2)];
        for (t, (time, sync, note, fb)) in taps.into_iter().enumerate() {
            let bx = x + 12.0 + t as f32 * 190.0;
            Self::frame(painter, panel, Rect::from_min_size(pos2(bx, 104.0), vec2(186.0, 72.0)), &TEAL);
            let synced = sync.value();
            let text = synced.then(|| format!("{:.1} ms", NOTES[note.value() as usize].1 * 60_000.0 / bpm.max(1.0)));
            let side = if t == 0 { "left" } else { "right" };
            Self::field(ui, panel, painter, setter, time, bx + 4.0, 116.0, 178.0, &format!("TAP {}:", t + 1), text, !synced, &TEAL, &format!("{name} Tap {} ({side}): delay time, 1 to 5000 ms", t + 1));
            Self::pill(ui, panel, painter, setter, sync, bx + 8.0, 140.0, &TEAL, "Sync: set the time as a note value of the host tempo");
            Self::field(ui, panel, painter, setter, note, bx + 40.0, 140.0, 142.0, "SYNC:", Some(Self::note_text(note)), synced, &TEAL, "Note value (with Sync on)");
            Self::field(ui, panel, painter, setter, fb, bx + 4.0, 162.0, 178.0, "FDBK:", None, true, &TEAL, &format!("Tap {} feedback: how much of the tap returns to its input (delays of delays)", t + 1));
        }
        Self::field(ui, panel, painter, setter, &e.offset, x + 110.0, 190.0, 180.0, "OFFSET:", None, true, &TEAL, "Offset: pivots the taps apart by up to 20 % (Tap 1 longer, Tap 2 shorter), to open up two similar times");
    }

    /// The send level faders (instead of the delay controls).
    fn sends_display(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SSpaceParams) {
        let x = DELAY_X - 4.0;
        Self::glass(painter, panel, x, &TEAL);
        let k = self.delay_sel;
        let step = Self::header(ui, panel, painter, setter, x, IDS[k], DELAY_NAMES[k], &p.strips()[k].modulation, &TEAL, true);
        if step != 0 {
            self.delay_sel = (k as i32 + step).rem_euclid(4) as usize;
        }
        panel.line(painter, (x + 12.0, 102.0), (x + 388.0, 102.0), 1.0, TEAL.dim);
        for (d, route) in p.routes().iter().enumerate() {
            let gx = DELAY_X + d as f32 * STRIP_W;
            if d > 0 {
                panel.line(painter, (gx, 106.0), (gx, 200.0), 1.0, TEAL.dim);
            }
            for (r, (send, on)) in route.sends().iter().zip(route.to()).enumerate() {
                let fx = gx + 18.0 + r as f32 * 21.0;
                let (top, bottom) = (112.0, 194.0);
                let rect = panel.rect(fx - 8.0, top - 8.0, 16.0, bottom - top + 16.0);
                let enabled = on.value();
                let resp = ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_text(format!("{} to {} ({}): {} dB{}", DELAY_NAMES[d], REVERB_NAMES[r], IDS[4 + r], level_text(send.value()), if enabled { "" } else { " (route not on)" }));
                drive(ui, &resp, *send, setter, Axis::Vertical, panel.len(bottom - top));
                let color = if enabled { TEAL.ink } else { TEAL.dim };
                panel.line(painter, (fx, top), (fx, bottom), 1.5, TEAL.dim);
                let y = bottom - (bottom - top) * send.unmodulated_normalized_value();
                painter.circle_filled(panel.pos(fx, y), panel.len(5.5), TEAL.bg);
                painter.circle_stroke(panel.pos(fx, y), panel.len(5.5), Stroke::new(panel.len(1.6), if resp.hovered() || resp.dragged() { SOLO } else { color }));
                value_tip(ui, &resp, *send);
            }
        }
    }

    /// The bottom row of the delay display: each delay's A to D and Out buttons, its out level,
    /// and the Routing tab.
    fn routing_row(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SSpaceParams) {
        let lcd = TEAL;
        let x = DELAY_X - 4.0;
        panel.line(painter, (x + 12.0, 204.0), (x + 388.0, 204.0), 1.0, lcd.dim);
        for (d, route) in p.routes().iter().enumerate() {
            let gx = DELAY_X + d as f32 * STRIP_W;
            for (r, on) in route.to().iter().enumerate() {
                let rect = panel.rect(gx + 8.0 + r as f32 * 21.0, 210.0, 18.0, 14.0);
                let resp = ui.allocate_rect(rect, Sense::click()).on_hover_text(format!("Send {} into {} ({}). A reverb with any delay sent to it hears only its delays", DELAY_NAMES[d], REVERB_NAMES[r], IDS[4 + r]));
                let lit = on.value();
                let c = CornerRadius::same(panel.len(2.0) as u8);
                if lit {
                    painter.rect_filled(rect, c, AMBER.ink.gamma_multiply(0.9));
                } else {
                    painter.rect_stroke(rect, c, Stroke::new(panel.len(1.0), if resp.hovered() { lcd.ink } else { lcd.dim }), StrokeKind::Inside);
                }
                painter.text(rect.center(), Align2::CENTER_CENTER, IDS[4 + r], mono(panel, 10.0), if lit { AMBER.bg } else { lcd.ink.gamma_multiply(0.7) });
                if resp.clicked() {
                    toggle_once(setter, on, !lit);
                }
            }
            let out = route.to_out.value();
            let rect = panel.rect(gx + 8.0, 229.0, 30.0, 14.0);
            let resp = ui.allocate_rect(rect, Sense::click()).on_hover_text(format!("Send {} straight to the mix", DELAY_NAMES[d]));
            let c = CornerRadius::same(panel.len(2.0) as u8);
            if out {
                painter.rect_filled(rect, c, lcd.ink);
            } else {
                painter.rect_stroke(rect, c, Stroke::new(panel.len(1.0), if resp.hovered() { lcd.ink } else { lcd.dim }), StrokeKind::Inside);
            }
            painter.text(rect.center(), Align2::CENTER_CENTER, "OUT", panel.font(7.5), if out { lcd.bg } else { lcd.ink.gamma_multiply(0.7) });
            if resp.clicked() {
                toggle_once(setter, &route.to_out, !out);
            }
            Self::field(ui, panel, painter, setter, &route.out_level, gx + 40.0, 236.0, 52.0, "", Some(level_text(route.out_level.value())), out, &lcd, &format!("{}: level straight to the mix (with Out on)", DELAY_NAMES[d]));
        }
        // The Routing tab
        let tab = panel.rect(268.0, 247.0, 64.0, 11.0);
        let resp = ui.allocate_rect(tab, Sense::click()).on_hover_text(if self.sends_open { "Back to the delay controls" } else { "Show the send levels (delay into reverb)" });
        painter.text(panel.pos(292.0, 252.5), Align2::CENTER_CENTER, "ROUTING", panel.font(7.0), if resp.hovered() { Color32::WHITE } else { lcd.ink });
        let c = panel.pos(322.0, 252.5);
        let s = panel.len(3.0);
        let tri = if self.sends_open { vec![c + vec2(-s, s * 0.6), c + vec2(s, s * 0.6), c + vec2(0.0, -s * 0.6)] } else { vec![c + vec2(-s, -s * 0.6), c + vec2(s, -s * 0.6), c + vec2(0.0, s * 0.6)] };
        painter.add(Shape::convex_polygon(tri, lcd.ink, Stroke::NONE));
        if resp.clicked() {
            self.sends_open = !self.sends_open;
        }
    }

    /// The reverb display for the selected reverb, and what each reverb hears.
    fn reverb_display(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SSpaceParams) {
        let lcd = AMBER;
        let x = REVERB_X - 4.0;
        Self::glass(painter, panel, x, &lcd);
        let k = self.reverb_sel;
        let step = Self::header(ui, panel, painter, setter, x, IDS[4 + k], REVERB_NAMES[k], &p.strips()[4 + k].modulation, &lcd, true);
        if step != 0 {
            self.reverb_sel = (k as i32 + step).rem_euclid(4) as usize;
        }
        let v = p.verbs()[k];
        let name = REVERB_NAMES[k];
        // Pre-delay (and Space's Decay)
        let space = k == 3;
        let w = if space { 186.0 } else { 376.0 };
        Self::frame(painter, panel, Rect::from_min_size(pos2(x + 12.0, 104.0), vec2(w, 46.0)), &lcd);
        panel.text(painter, x + 12.0 + w / 2.0, 116.0, Align2::CENTER_CENTER, "PRE DELAY:", mono(panel, 12.0), lcd.ink);
        Self::field(ui, panel, painter, setter, &v.predelay, x + 12.0 + w / 2.0 - 70.0, 136.0, 140.0, "", None, true, &lcd, &format!("{name} pre-delay: the gap before the tail starts, 0 to 1000 ms"));
        if space {
            Self::frame(painter, panel, Rect::from_min_size(pos2(x + 202.0, 104.0), vec2(186.0, 46.0)), &lcd);
            panel.text(painter, x + 295.0, 116.0, Align2::CENTER_CENTER, "DECAY:", mono(panel, 12.0), lcd.ink);
            Self::field(ui, panel, painter, setter, &p.space_decay, x + 225.0, 136.0, 140.0, "", Some(format!("{:.2}", p.space_decay.value())), true, &lcd, "Decay: Space holds its tail full, then cuts it. Higher cuts sooner and harder, from a long hold with a soft end (0.04) to a hard gate (3.5)");
        }
        // Reverb time and the low and high multipliers
        Self::frame(painter, panel, Rect::from_min_size(pos2(x + 12.0, 154.0), vec2(376.0, 46.0)), &lcd);
        Self::field(ui, panel, painter, setter, &v.time, x + 80.0, 166.0, 240.0, "REVERB TIME:", Some(format!("{:.2} sec", v.time.value())), true, &lcd, &format!("{name} reverb time (RT60), 0.1 to 20 s"));
        Self::field(ui, panel, painter, setter, &v.rt_low, x + 24.0, 188.0, 160.0, "RT LOW:", None, true, &lcd, "RT Low: the decay of the lows relative to the reverb time. Above x1.00 warmer and roomier, below more articulate");
        Self::field(ui, panel, painter, setter, &v.rt_high, x + 214.0, 188.0, 160.0, "RT HIGH:", None, true, &lcd, "RT High: the decay of the highs relative to the reverb time. Higher is brighter");

        // What each reverb hears: the dry input, or the delays routed to it
        panel.line(painter, (x + 12.0, 204.0), (x + 388.0, 204.0), 1.0, lcd.dim);
        let routes = p.routes();
        let strips = p.strips();
        for r in 0..4 {
            let gx = REVERB_X + r as f32 * STRIP_W;
            let feeders: Vec<usize> = (0..4).filter(|d| routes[*d].to()[r].value()).collect();
            panel.text(painter, gx + 10.0, 216.0, Align2::LEFT_CENTER, IDS[4 + r], mono(panel, 11.0), lcd.ink);
            panel.text(painter, gx + 24.0, 216.0, Align2::LEFT_CENTER, "IN:", panel.font(7.5), lcd.dim);
            let rect = panel.rect(gx + 8.0, 207.0, 82.0, 42.0);
            let (text, tip) = if feeders.is_empty() {
                ("DRY".to_owned(), format!("{} hears the dry input (no delay is routed to it)", REVERB_NAMES[r]))
            } else {
                let names: Vec<&str> = feeders.iter().map(|d| DELAY_NAMES[*d]).collect();
                (feeders.iter().map(|d| IDS[*d]).collect::<Vec<_>>().join(" "), format!("{} hears only {}", REVERB_NAMES[r], names.join(", ")))
            };
            ui.allocate_rect(rect, Sense::hover()).on_hover_text(tip);
            let starved = feeders.iter().any(|d| strips[*d].mute.value());
            panel.text(painter, gx + 46.0, 236.0, Align2::CENTER_CENTER, &text, mono(panel, 13.0), if starved && blink(ui) { Color32::from_gray(150) } else { lcd.ink });
        }
    }
}
