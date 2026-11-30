//! The S-Vocals front panel: a graphite console unit under a violet header. Left, the input:
//! a speaker grille, the sensitivity light over the Input Sens fader, the input meter and the
//! balance knob. Center, the legend window naming each fader's three colors (the selected one
//! lit), the color buttons, and the Bass, Treble, Compress, Reverb, Delay and Pitch faders.
//! Right, the reduction window (compressor and de-esser), the output meter and the Output
//! fader.
//!
//! A color button steps up through the colors (green, blue, red, then clear); right-click steps
//! back. Clicking a name in the legend selects it, clicking the lit one clears it.

use crate::params::SVocalsParams;
use crate::Shared;
use breakers_kit::controls::{led, led_ladder};
use breakers_kit::panel::{keep_aspect, vertical_gradient};
use breakers_kit::session as ss;
use breakers_kit::{toolbar, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(900.0, 540.0);
const TOOLBAR: f32 = 30.0;

const BODY_TOP: Color32 = Color32::from_rgb(50, 50, 56);
const BODY_BOTTOM: Color32 = Color32::from_rgb(30, 30, 34);
const HEADER_TOP: Color32 = Color32::from_rgb(104, 52, 178);
const HEADER_BOTTOM: Color32 = Color32::from_rgb(50, 20, 98);
const GLASS: Color32 = Color32::from_rgb(13, 14, 18);
const INK: Color32 = Color32::from_rgb(206, 206, 212);
const DIM: Color32 = Color32::from_rgb(120, 120, 128);
const UNLIT: Color32 = Color32::from_rgb(66, 68, 76);
/// The colors of the three selector positions (green, blue, red).
const COLOR_INK: [Color32; 3] = [Color32::from_rgb(112, 222, 92), Color32::from_rgb(76, 172, 255), Color32::from_rgb(242, 74, 62)];
const AMBER: Color32 = Color32::from_rgb(250, 170, 60);

/// The six fader columns' centers.
const COLUMNS: [f32; 6] = [241.7, 325.0, 408.3, 491.7, 575.0, 658.3];
/// Fader travel (design units): top and height of the fader area.
const FADER_TOP: f32 = 200.0;
const FADER_H: f32 = 270.0;
const FADER_W: f32 = 26.0;
/// The level meters: -26 to 0 dBFS.
const METER_TOP: f32 = 192.0;
const METER_H: f32 = 236.0;
const METER_MIN: f32 = -26.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<SVocalsParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<SVocalsEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("S-Vocals").with_resize_hint(hint),
        SVocalsEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: [-150.0; 2],
            output: [-150.0; 2],
            input_clip: false,
            output_clip: false,
            sens: -150.0,
            comp_gr: 0.0,
            deess_gr: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct SVocalsEditor {
    params: Arc<SVocalsParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels with fall-back (dB) and the latched clip lights.
    input: [f32; 2],
    output: [f32; 2],
    input_clip: bool,
    output_clip: bool,
    /// The level the sensitivity light judges (peak, slow fall-back).
    sens: f32,
    comp_gr: f32,
    deess_gr: f32,
    last_frame: Instant,
}

impl NiceEguiApp for SVocalsEditor {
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
            self.input[c] = i.max(self.input[c] - 20.0 * dt);
            self.input_clip |= i > -0.01;
            let o = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            self.output[c] = o.max(self.output[c] - 20.0 * dt);
            self.output_clip |= o > -0.01;
        }
        let peak = self.input[0].max(self.input[1]);
        self.sens = peak.max(self.sens - 8.0 * dt);
        let g = s.comp_gr.swap(0.0, Ordering::Relaxed);
        self.comp_gr = g.max(self.comp_gr - 20.0 * dt);
        let d = s.deess_gr.swap(0.0, Ordering::Relaxed);
        self.deess_gr = d.max(self.deess_gr - 20.0 * dt);
        let active = self.input.iter().chain(&self.output).any(|v| *v > -100.0) || self.comp_gr > 0.01 || self.deess_gr > 0.01;

        let params = self.params.clone();
        ResizableWindow::new("s_vocals").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(14));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

/// The position (0..3) of a color selector.
fn color_index<P: Param>(p: &P) -> usize {
    (p.unmodulated_normalized_value() * 3.0).round() as usize
}

fn set_color<P: Param>(setter: &ParamSetter, p: &P, index: usize) {
    setter.begin_set_parameter(p);
    setter.set_parameter_normalized(p, index as f32 / 3.0);
    setter.end_set_parameter(p);
}

/// Design-space y of a fader position (-10..10) in a fader area.
fn fader_y(v: f32) -> f32 {
    let cap = FADER_W * 1.25;
    FADER_TOP + FADER_H - cap / 2.0 - (v + 10.0) / 20.0 * (FADER_H - cap)
}

fn meter_y(db: f32) -> f32 {
    METER_TOP + METER_H - (db - METER_MIN) / -METER_MIN * METER_H
}

fn value_text(v: f32) -> String {
    if v.abs() < 0.05 { "0.0".to_owned() } else { format!("{v:+.1}") }
}

impl SVocalsEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &SVocalsParams) {
        let painter = ui.painter_at(panel.rect);
        self.chassis(&painter, panel);
        LampButton::new(&p.bypass, setter).lamp(Color32::from_rgb(240, 70, 60)).text("BYPASS").show(ui, panel.rect(790.0, 37.0, 64.0, 20.0));
        self.input_section(ui, panel, &painter, setter, p);
        self.fader_section(ui, panel, &painter, setter, p);
        self.output_section(ui, panel, &painter, setter, p);
    }

    /// The body, the header and the section grooves.
    fn chassis(&self, painter: &Painter, panel: &Panel) {
        let body = panel.rect(8.0, 8.0, 884.0, 524.0);
        let corner = CornerRadius::same(panel.len(16.0) as u8);
        painter.rect_filled(body.translate(vec2(0.0, panel.len(3.0))), corner, Color32::from_black_alpha(120));
        painter.rect_filled(body, corner, BODY_BOTTOM);
        painter.add(vertical_gradient(body.shrink(panel.len(10.0)), BODY_TOP, BODY_BOTTOM));
        // Fine vertical grain on the body
        for i in 0..110 {
            let x = 20.0 + i as f32 * 7.9;
            let a = ((i * 37 % 11) as u8) + 2;
            panel.line(painter, (x, 84.0), (x, 526.0), 0.6, Color32::from_white_alpha(a));
        }
        painter.rect_stroke(body, corner, Stroke::new(panel.len(1.5), Color32::from_black_alpha(160)), StrokeKind::Inside);

        // The header
        let head = panel.rect(14.0, 14.0, 872.0, 64.0);
        let hc = CornerRadius { nw: panel.len(12.0) as u8, ne: panel.len(12.0) as u8, sw: panel.len(3.0) as u8, se: panel.len(3.0) as u8 };
        painter.rect_filled(head, hc, HEADER_BOTTOM);
        painter.add(vertical_gradient(head.shrink2(vec2(panel.len(8.0), panel.len(2.0))), HEADER_TOP, HEADER_BOTTOM));
        painter.rect_filled(Rect::from_min_max(head.min + vec2(panel.len(10.0), panel.len(3.0)), pos2(head.max.x - panel.len(10.0), head.min.y + head.height() * 0.42)), CornerRadius::same(panel.len(8.0) as u8), Color32::from_white_alpha(22));
        painter.rect_stroke(head, hc, Stroke::new(panel.len(1.2), Color32::from_black_alpha(150)), StrokeKind::Inside);
        panel.line(painter, (16.0, 79.0), (884.0, 79.0), 1.5, Color32::from_white_alpha(18));
        panel.screw(painter, 34.0, 46.0, 5.0);
        panel.screw(painter, 866.0, 46.0, 5.0);
        // The name, with a cut shadow
        let font = panel.font(30.0);
        panel.text(painter, 61.5, 47.5, Align2::LEFT_CENTER, "S-VOCALS", font.clone(), Color32::from_rgb(28, 8, 56));
        panel.text(painter, 60.0, 46.0, Align2::LEFT_CENTER, "S-VOCALS", font, Color32::from_rgb(244, 238, 252));
        panel.text(painter, 222.0, 54.0, Align2::LEFT_CENTER, "VOCAL CHAIN", panel.font(10.0), Color32::from_rgb(206, 186, 240));
        panel.series_badge(painter, 520.0, 46.0, &crate::SERIES, 9.0, Color32::from_rgb(214, 200, 240));

        // Section grooves
        for x in [200.0, 700.0] {
            panel.line(painter, (x, 86.0), (x, 524.0), 2.0, Color32::from_black_alpha(140));
            panel.line(painter, (x + 1.5, 86.0), (x + 1.5, 524.0), 1.0, Color32::from_white_alpha(16));
        }
    }

    /// A dark glass window.
    fn glass(painter: &Painter, panel: &Panel, area: Rect) {
        let r = panel.rect(area.left(), area.top(), area.width(), area.height());
        let c = CornerRadius::same(panel.len(5.0) as u8);
        painter.rect_filled(r.expand(panel.len(2.0)), CornerRadius::same(panel.len(7.0) as u8), Color32::from_rgb(8, 8, 10));
        painter.rect_filled(r, c, GLASS);
        painter.rect_filled(Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + r.height() * 0.35)), c, Color32::from_white_alpha(6));
        painter.rect_stroke(r, c, Stroke::new(panel.len(1.0), Color32::from_white_alpha(14)), StrokeKind::Inside);
    }

    /// A level meter (two ladders in a well) with clip lights; returns true when clicked.
    #[allow(clippy::too_many_arguments)]
    fn meter(ui: &mut Ui, panel: &Panel, painter: &Painter, x: f32, levels: [f32; 2], clip: bool, labels_right: bool, tip: &str) -> bool {
        let well = Rect::from_min_size(pos2(x, 176.0), vec2(34.0, 260.0));
        Self::glass(painter, panel, well);
        let n = 22;
        let segs: Vec<(f32, Color32)> = (0..n)
            .map(|i| {
                let th = METER_MIN + -METER_MIN * i as f32 / n as f32;
                let color = if th >= -3.0 { Color32::from_rgb(250, 200, 60) } else { Color32::from_rgb(96, 224, 84) };
                (th, color)
            })
            .collect();
        for (c, level) in levels.iter().enumerate() {
            let lx = x + 5.0 + c as f32 * 13.0;
            led_ladder(painter, panel.rect(lx, METER_TOP, 11.0, METER_H), *level, &segs, true);
            let clip_r = panel.rect(lx, 181.0, 11.0, 6.0);
            painter.rect_filled(clip_r, CornerRadius::same(1), if clip { Color32::from_rgb(250, 50, 40) } else { Color32::from_rgb(60, 18, 16) });
        }
        let lx = if labels_right { x + 42.0 } else { x - 8.0 };
        let align = if labels_right { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
        for db in [0.0, -6.0, -12.0, -18.0, -24.0] {
            panel.text(painter, lx, meter_y(db), align, &format!("{}", -db as i32), panel.font(8.0), DIM);
        }
        let resp = ui.allocate_rect(panel.rect(well.left(), well.top(), well.width(), well.height()), Sense::click()).on_hover_text(tip);
        resp.clicked()
    }

    /// The scale printed beside a fader (design-space x of the fader center).
    fn fader_scale(painter: &Painter, panel: &Panel, cx: f32) {
        for v in [10.0, 5.0, 0.0, -5.0, -10.0] {
            let y = fader_y(v);
            let major = (v as i32) % 10 == 0;
            let w = if major { 6.0 } else { 3.5 };
            panel.line(painter, (cx - 16.0 - w, y), (cx - 16.0, y), 1.0, DIM);
            panel.line(painter, (cx + 16.0, y), (cx + 16.0 + w, y), 1.0, DIM);
            if major {
                let text = if v > 0.0 { "+10".to_owned() } else { format!("{}", v as i32) };
                panel.text(painter, cx - 24.0, y, Align2::RIGHT_CENTER, &text, panel.font(7.5), DIM);
            }
        }
        // Screw caps at the ends of the slot, like the travel stops
        for y in [FADER_TOP - 6.0, FADER_TOP + FADER_H + 6.0] {
            let c = panel.pos(cx, y);
            painter.circle_filled(c, panel.len(3.2), Color32::from_rgb(16, 16, 18));
            painter.circle_stroke(c, panel.len(3.2), Stroke::new(panel.len(1.0), Color32::from_gray(90)));
        }
    }

    /// Left: grille, sensitivity light and fader, input meter, balance.
    fn input_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SVocalsParams) {
        // The speaker grille
        let grille = panel.rect(26.0, 92.0, 160.0, 64.0);
        painter.rect_filled(grille, CornerRadius::same(panel.len(5.0) as u8), Color32::from_rgb(20, 20, 23));
        painter.rect_stroke(grille, CornerRadius::same(panel.len(5.0) as u8), Stroke::new(panel.len(1.0), Color32::from_black_alpha(160)), StrokeKind::Inside);
        for row in 0..8 {
            for col in 0..22 {
                let x = 33.0 + col as f32 * 7.0 + if row % 2 == 1 { 3.5 } else { 0.0 };
                let y = 98.0 + row as f32 * 7.4;
                if x < 182.0 {
                    painter.circle_filled(panel.pos(x, y), panel.len(2.2), Color32::from_rgb(6, 6, 8));
                    painter.circle_filled(panel.pos(x - 0.4, y - 0.5), panel.len(0.9), Color32::from_white_alpha(10));
                }
            }
        }

        // The sensitivity light: dark when the level is low, then green, yellow (the sweet spot) and red (hot)
        let (color, level, state) = if self.sens >= -3.0 {
            (Color32::from_rgb(250, 50, 40), 1.0, "hot")
        } else if self.sens >= -10.0 {
            (Color32::from_rgb(250, 214, 60), 1.0, "sweet spot")
        } else if self.sens >= -20.0 {
            (Color32::from_rgb(96, 224, 84), 1.0, "green")
        } else {
            (Color32::from_rgb(250, 214, 60), 0.0, "low")
        };
        let lc = panel.pos(62.0, 178.0);
        led(painter, lc, panel.len(5.5), color, level);
        ui.allocate_rect(Rect::from_center_size(lc, egui::Vec2::splat(panel.len(16.0))), Sense::hover())
            .on_hover_text(format!("Sensitivity light: {state}. Raise Input Sens on the loudest part of the song until it lights green or yellow"));

        Self::fader_scale(painter, panel, 62.0);
        ss::fader(ui, panel, painter, setter, &[&p.sens], Rect::from_min_size(pos2(62.0 - FADER_W / 2.0, FADER_TOP), vec2(FADER_W, FADER_H)), "Input Sens: how hard the chain is driven (1.5 dB a step). It sets the amount of compression; the level is restored after it");

        let clicked = Self::meter(ui, panel, painter, 112.0, self.input, self.input_clip, true, "Input level after sensitivity (peak, -26 to 0 dBFS). Click to reset the clip lights");
        if clicked {
            self.input_clip = false;
        }

        let mono = self.shared.mono.load(Ordering::Relaxed);
        let tip = if mono { "Balance: stereo tracks only (this track is mono)" } else { "Balance: left/right offset, +/- 6 dB" };
        ss::knob(ui, panel, painter, setter, &[&p.balance], 129.0, 466.0, 11.0, "L", "R", false, tip);
        if mono {
            painter.circle_filled(panel.pos(129.0, 466.0), panel.len(13.0), Color32::from_black_alpha(130));
        }
        panel.text(painter, 106.0, 500.0, Align2::CENTER_CENTER, "INPUT SENS", panel.font(10.5), INK);
        panel.text(painter, 62.0, 516.0, Align2::CENTER_CENTER, &value_text(p.sens.value()), panel.font(8.5), DIM);
    }

    /// Center: legend, color buttons and the six faders.
    fn fader_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SVocalsParams) {
        Self::glass(painter, panel, Rect::from_min_size(pos2(214.0, 92.0), vec2(472.0, 66.0)));
        let bpm = self.shared.bpm.load(Ordering::Relaxed);
        let columns: [(&FloatParam, &dyn ColorParam, [&str; 3], &str, &str); 6] = [
            (&p.bass, &p.bass_color, ["SUB", "LOWER", "UPPER"], "BASS", "Bass: low-frequency gain (1 dB a step). Sub: shelf at 100 Hz; Lower: bell at 200 Hz; Upper: bell at 420 Hz. At zero the color makes no difference"),
            (&p.treble, &p.treble_color, ["BITE", "TOP", "ROOF"], "TREBLE", "Treble: high-frequency gain (1 dB a step). Bite: bell at 3.2 kHz; Top: shelf at 6.5 kHz; Roof: shelf at 12 kHz (air)"),
            (&p.compress, &p.comp_color, ["PUSH", "SPANK", "WALL"], "COMPRESS", "Compress: the amount of compression (zero is the house setting). Push: smooth leveling; Spank: fast and gritty; Wall: dense two-stage. Makeup is automatic"),
            (&p.reverb, &p.reverb_color, ["TIGHT", "LARGE", "CHAMBER"], "REVERB", "Reverb: return level, 1 dB a step around the house level (still in the mix at -10; clear the color to switch it off). Tight: short room (0.9 s); Large: hall (2.8 s); Chamber: deep, washy echo chamber (3.8 s)"),
            (&p.delay, &p.delay_color, ["SLAP", "EIGHTH", "QUARTER"], "DELAY", "Delay: return level, 1 dB a step around the house level (still in the mix at -10; clear the color to switch it off), synced to the host tempo. Slap: 1/16; Eighth: 1/8 ping-pong; Quarter: 1/4 ping-pong"),
            (&p.pitch, &p.pitch_color, ["STEREO", "WIDE", "SPREADER"], "PITCH", "Pitch: level of the detuned doubles, 1 dB a step around the house level (still in the mix at -10; clear the color to switch it off). Stereo: tight double; Wide: wider and more detuned; Spreader: four drifting voices"),
        ];
        for (i, (fader, color, names, label, tip)) in columns.iter().enumerate() {
            let cx = COLUMNS[i];
            let selected = color_index_dyn(*color);
            // The legend: red on top, then blue, then green
            for (k, name) in names.iter().enumerate() {
                let y = 144.0 - k as f32 * 19.0;
                let lit = selected == k + 1;
                panel.text(painter, cx, y, Align2::CENTER_CENTER, name, panel.font(9.5), if lit { COLOR_INK[k] } else { UNLIT });
                let resp = ui.allocate_rect(panel.rect(cx - 38.0, y - 9.0, 76.0, 18.0), Sense::click());
                if resp.hovered() && !lit {
                    panel.text(painter, cx, y, Align2::CENTER_CENTER, name, panel.font(9.5), COLOR_INK[k].gamma_multiply(0.45));
                }
                if resp.clicked() {
                    color.set(setter, if lit { 0 } else { k + 1 });
                }
            }

            // The color button
            let b = panel.rect(cx - 17.0, 169.0, 34.0, 22.0);
            let resp = ui.allocate_rect(b, Sense::click()).on_hover_text("Mode: click to step through the three modes and off (the light goes gray), right-click to step back. Or click a name above");
            let bc = CornerRadius::same(panel.len(3.0) as u8);
            painter.rect_filled(b.expand(panel.len(2.0)), CornerRadius::same(panel.len(4.0) as u8), Color32::from_rgb(10, 10, 12));
            let (fill, arrow) = if selected == 0 {
                (if resp.hovered() { Color32::from_rgb(70, 70, 76) } else { Color32::from_rgb(56, 56, 62) }, DIM)
            } else {
                let c = COLOR_INK[selected - 1];
                painter.rect_filled(b.expand(panel.len(3.0)), CornerRadius::same(panel.len(5.0) as u8), c.gamma_multiply(0.18));
                (c.gamma_multiply(if resp.hovered() { 0.85 } else { 0.7 }), Color32::from_rgb(20, 20, 22))
            };
            painter.rect_filled(b, bc, fill);
            painter.rect_filled(Rect::from_min_max(b.min, pos2(b.max.x, b.min.y + b.height() * 0.45)), bc, Color32::from_white_alpha(30));
            let c = b.center();
            let s = panel.len(5.0);
            painter.add(Shape::convex_polygon(vec![c + vec2(0.0, -s), c + vec2(s, s * 0.6), c + vec2(-s, s * 0.6)], arrow, Stroke::NONE));
            if resp.clicked() {
                color.set(setter, (selected + 1) % 4);
            } else if resp.secondary_clicked() {
                color.set(setter, (selected + 3) % 4);
            }

            Self::fader_scale(painter, panel, cx);
            ss::fader(ui, panel, painter, setter, &[*fader], Rect::from_min_size(pos2(cx - FADER_W / 2.0, FADER_TOP), vec2(FADER_W, FADER_H)), tip);
            panel.text(painter, cx, 494.0, Align2::CENTER_CENTER, label, panel.font(10.5), INK);
            let value = if selected == 0 { "CLEAR".to_owned() } else { value_text(fader.value()) };
            panel.text(painter, cx, 509.0, Align2::CENTER_CENTER, &value, panel.font(8.5), DIM);
            if i == 4 {
                panel.text(painter, cx, 521.0, Align2::CENTER_CENTER, &format!("{bpm:.0} BPM"), panel.font(7.5), DIM);
            }
        }
    }

    /// Right: reduction window, output meter and fader.
    fn output_section(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &SVocalsParams) {
        Self::glass(painter, panel, Rect::from_min_size(pos2(716.0, 92.0), vec2(156.0, 66.0)));
        for (label, gr, max, y, tip) in [
            ("COMP", self.comp_gr, 20.0, 111.0, "Compressor reduction, 0 to 20 dB"),
            ("DE-ESS", self.deess_gr, 8.0, 139.0, "De-esser reduction, 0 to 8 dB (always on)"),
        ] {
            panel.text(painter, 726.0, y, Align2::LEFT_CENTER, label, panel.font(8.5), DIM);
            let segs: Vec<(f32, Color32)> = (0..12).map(|i| (-max + max * i as f32 / 12.0 + 0.01, AMBER)).collect();
            // Reduction grows from the left: show it as a negative level against the scale
            led_ladder(painter, panel.rect(776.0, y - 4.5, 86.0, 9.0), -max + gr, &segs, false);
            ui.allocate_rect(panel.rect(722.0, y - 10.0, 144.0, 20.0), Sense::hover()).on_hover_text(format!("{tip}: {gr:.1} dB now"));
        }

        let clicked = Self::meter(ui, panel, painter, 742.0, self.output, self.output_clip, false, "Output level (peak, -26 to 0 dBFS). Click to reset the clip lights");
        if clicked {
            self.output_clip = false;
        }
        Self::fader_scale(painter, panel, 830.0);
        ss::fader(ui, panel, painter, setter, &[&p.output], Rect::from_min_size(pos2(830.0 - FADER_W / 2.0, FADER_TOP), vec2(FADER_W, FADER_H)), "Output: level, +/- 10 dB. Lower it if the output meter reaches the top");
        panel.text(painter, 794.0, 500.0, Align2::CENTER_CENTER, "OUTPUT", panel.font(10.5), INK);
        panel.text(painter, 830.0, 516.0, Align2::CENTER_CENTER, &format!("{} dB", value_text(p.output.value())), panel.font(8.5), DIM);
    }
}

/// A color selector of any of the six enum types.
trait ColorParam {
    fn index(&self) -> usize;
    fn set(&self, setter: &ParamSetter, index: usize);
}

impl<E: Enum + PartialEq + 'static> ColorParam for EnumParam<E> {
    fn index(&self) -> usize {
        color_index(self)
    }

    fn set(&self, setter: &ParamSetter, index: usize) {
        set_color(setter, self, index);
    }
}

fn color_index_dyn(p: &dyn ColorParam) -> usize {
    p.index().min(3)
}
