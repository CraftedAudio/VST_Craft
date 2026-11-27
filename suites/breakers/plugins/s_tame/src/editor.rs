//! The S-Tame front panel: a gunmetal unit with a bronze-framed oxblood panel holding the three
//! bands (De-Box, De-Harsh, De-Ess). Each band has its threshold on a big black knob, a BP
//! (bypass) button, an arc meter of the attenuation beside the knob, a listen button and a
//! curved FREQ slider with the center frequency under it. Tall level meters stand at the sides
//! with the Input and Output knobs below them, and the name plate sits at the bottom center.

use crate::params::{BandParams, STameParams};
use crate::Shared;
use breakers_dsp::tame::{band_center, METER_DB};
use breakers_kit::controls::{drive, value_tip, Axis};
use breakers_kit::panel::{keep_aspect, vertical_gradient};
use breakers_kit::{toolbar, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(900.0, 520.0);
const TOOLBAR: f32 = 30.0;

const METAL_TOP: Color32 = Color32::from_rgb(74, 74, 76);
const METAL_BOTTOM: Color32 = Color32::from_rgb(40, 40, 43);
const OXBLOOD: Color32 = Color32::from_rgb(92, 26, 30);
const OXBLOOD_DARK: Color32 = Color32::from_rgb(58, 14, 18);
const BRONZE: Color32 = Color32::from_rgb(176, 140, 82);
const BRONZE_DARK: Color32 = Color32::from_rgb(96, 72, 38);
const CREAM: Color32 = Color32::from_rgb(238, 226, 204);
const AMBER: Color32 = Color32::from_rgb(255, 176, 52);
const YELLOW: Color32 = Color32::from_rgb(246, 222, 40);
const RED: Color32 = Color32::from_rgb(238, 58, 48);

/// The three band sections' centers, and the knobs' height.
const SECTIONS: [f32; 3] = [270.0, 450.0, 630.0];
const KNOB_Y: f32 = 168.0;
const KNOB_R: f32 = 44.0;
const NAMES: [&str; 3] = ["DE-BOX", "DE-HARSH", "DE-ESS"];

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<STameParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<STameEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("S-Tame").with_resize_hint(hint),
        STameEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input: [-150.0; 2],
            output: [-150.0; 2],
            gr: [0.0; 3],
            last_frame: Instant::now(),
        },
    )
}

pub struct STameEditor {
    params: Arc<STameParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels (dB) and attenuation (dB), with fall-back.
    input: [f32; 2],
    output: [f32; 2],
    gr: [f32; 3],
    last_frame: Instant,
}

impl NiceEguiApp for STameEditor {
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
            self.input[c] = to_db(s.input_peak[c].swap(0.0, Ordering::Relaxed)).max(self.input[c] - 24.0 * dt);
            self.output[c] = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed)).max(self.output[c] - 24.0 * dt);
        }
        for k in 0..3 {
            self.gr[k] = s.gr[k].swap(0.0, Ordering::Relaxed).max(self.gr[k] - 30.0 * dt);
        }
        let active = self.input.iter().chain(&self.output).any(|v| *v > -100.0) || self.gr.iter().any(|g| *g > 0.01);

        let params = self.params.clone();
        ResizableWindow::new("s_tame").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

/// Points on an arc around a center (design units), angles in radians (0 = right, clockwise
/// on screen since y points down).
fn arc_points(panel: &Panel, c: (f32, f32), r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n).map(|i| {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        panel.pos(c.0 + r * a.cos(), c.1 + r * a.sin())
    }).collect()
}

/// The FREQ slider's curve: a shallow smile under the knob, `t` from 0 (left) to 1.
fn freq_point(cx: f32, t: f32) -> (f32, f32) {
    (cx - 56.0 + 112.0 * t, 262.0 + 14.0 * (PI * t).sin())
}

fn hz_text(hz: f32) -> String {
    if hz >= 1000.0 { format!("{:.1} kHz", hz / 1000.0) } else { format!("{hz:.0} Hz") }
}

impl STameEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &STameParams) {
        let painter = ui.painter_at(panel.rect);
        self.chassis(&painter, panel);
        for (k, band) in p.bands().into_iter().enumerate() {
            self.band(ui, panel, &painter, setter, p, k, band);
        }
        self.io(ui, panel, &painter, setter, p);
        self.plate(&painter, panel);
        LampButton::new(&p.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(418.0, 484.0, 64.0, 20.0));
    }

    /// The gunmetal body and the framed oxblood panel.
    fn chassis(&self, painter: &Painter, panel: &Panel) {
        let body = panel.rect(6.0, 6.0, 888.0, 508.0);
        let corner = CornerRadius::same(panel.len(26.0) as u8);
        painter.rect_filled(body.translate(vec2(0.0, panel.len(3.0))), corner, Color32::from_black_alpha(140));
        painter.rect_filled(body, corner, METAL_BOTTOM);
        painter.add(vertical_gradient(body.shrink(panel.len(18.0)), METAL_TOP, METAL_BOTTOM));
        // Worn speckle
        for i in 0..900u32 {
            let h = |k: u32| ((k as f32 * 12.9898).sin() * 43758.547).rem_euclid(1.0);
            let (x, y) = (12.0 + h(i * 3) * 876.0, 12.0 + h(i * 3 + 1) * 496.0);
            let v = h(i * 3 + 2);
            let c = if v > 0.5 { Color32::from_white_alpha((v * 14.0) as u8) } else { Color32::from_black_alpha((v * 40.0) as u8) };
            painter.circle_filled(panel.pos(x, y), panel.len(0.7 + v), c);
        }
        painter.rect_stroke(body, corner, Stroke::new(panel.len(2.0), Color32::from_black_alpha(170)), StrokeKind::Inside);
        painter.rect_stroke(body.shrink(panel.len(3.0)), corner, Stroke::new(panel.len(1.0), Color32::from_white_alpha(20)), StrokeKind::Inside);

        // The framed panel: a rounded top and a bottom that curves down at the middle
        let outline = |inset: f32| -> Vec<Pos2> {
            let (x0, x1, y0) = (150.0 + inset, 750.0 - inset, 34.0 + inset);
            let r = 26.0 - inset * 0.5;
            let mut pts = Vec::new();
            pts.extend(arc_points(panel, (x0 + r, y0 + r), r, PI, 1.5 * PI, 8));
            pts.extend(arc_points(panel, (x1 - r, y0 + r), r, 1.5 * PI, TAU, 8));
            for i in 0..=24 {
                let t = i as f32 / 24.0;
                let x = x1 - (x1 - x0) * t;
                let y = 318.0 - inset + 26.0 * (PI * t).sin();
                pts.push(panel.pos(x, y));
            }
            pts
        };
        painter.add(Shape::convex_polygon(outline(-6.0), Color32::from_black_alpha(120), Stroke::NONE));
        painter.add(Shape::convex_polygon(outline(-3.0), BRONZE_DARK, Stroke::new(panel.len(1.0), BRONZE)));
        painter.add(Shape::convex_polygon(outline(2.0), OXBLOOD, Stroke::new(panel.len(1.5), Color32::from_black_alpha(160))));
        // A fine diamond lattice, drawn in short pieces so it stays inside the panel's outline
        let inside = |x: f32, y: f32| {
            let (x0, x1, y0, r) = (156.0, 744.0, 40.0, 24.0);
            if x < x0 || x > x1 || y < y0 {
                return false;
            }
            let t = (x1 - x) / (x1 - x0);
            if y > 314.0 + 26.0 * (PI * t).sin() {
                return false;
            }
            let corner = |cx: f32| (x - cx).powi(2) + (y - (y0 + r)).powi(2) <= r * r;
            !(y < y0 + r && ((x < x0 + r && !corner(x0 + r)) || (x > x1 - r && !corner(x1 - r))))
        };
        let piece = 6.0;
        let mut d = -340.0;
        while d < 640.0 {
            for dir in [1.0f32, -1.0] {
                let (mut x, mut y) = (if dir > 0.0 { 150.0 + d } else { 150.0 + d + 310.0 }, 36.0);
                while y < 346.0 {
                    let (nx, ny) = (x + dir * piece, y + piece);
                    if inside(x, y) && inside(nx, ny) {
                        painter.line_segment([panel.pos(x, y), panel.pos(nx, ny)], Stroke::new(panel.len(0.8), OXBLOOD_DARK));
                    }
                    (x, y) = (nx, ny);
                }
            }
            d += 18.0;
        }
        // Shade the lattice back so the controls stand out
        painter.add(Shape::convex_polygon(outline(2.0), Color32::from_black_alpha(40), Stroke::NONE));
        // Section dividers
        for x in [360.0, 540.0] {
            panel.line(painter, (x, 56.0), (x, 300.0), 1.0, Color32::from_black_alpha(90));
            panel.line(painter, (x + 1.0, 56.0), (x + 1.0, 300.0), 1.0, Color32::from_rgba_unmultiplied(255, 200, 180, 10));
        }
        for (x, y) in [(162.0, 330.0), (738.0, 330.0)] {
            panel.screw(painter, x, y, 4.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn band(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &STameParams, k: usize, b: &BandParams) {
        let cx = SECTIONS[k];
        let bypassed = b.bypass.value();
        panel.text(painter, cx + 1.0, 69.0, Align2::CENTER_CENTER, NAMES[k], panel.font(15.0), Color32::from_black_alpha(140));
        panel.text(painter, cx, 68.0, Align2::CENTER_CENTER, NAMES[k], panel.font(15.0), CREAM);

        // The attenuation meter: an arc to the left of the knob, filling down from the top
        let mc = (cx, KNOB_Y);
        let (a_top, a_bottom) = (1.18 * PI, 0.82 * PI);
        painter.add(Shape::line(arc_points(panel, mc, KNOB_R + 18.0, a_top, a_bottom, 24), Stroke::new(panel.len(9.0), Color32::from_rgb(20, 8, 8))));
        painter.add(Shape::line(arc_points(panel, mc, KNOB_R + 18.0, a_top, a_bottom, 24), Stroke::new(panel.len(7.0), Color32::from_rgb(40, 22, 18))));
        let fill = (self.gr[k] / METER_DB).clamp(0.0, 1.0);
        if fill > 0.005 {
            let a1 = a_top + (a_bottom - a_top) * fill;
            painter.add(Shape::line(arc_points(panel, mc, KNOB_R + 18.0, a_top, a1, 24), Stroke::new(panel.len(6.0), if self.gr[k] > METER_DB { RED } else { AMBER })));
        }
        let mr = Rect::from_center_size(panel.pos(cx - KNOB_R - 18.0, KNOB_Y), vec2(panel.len(16.0), panel.len(80.0)));
        ui.allocate_rect(mr, Sense::hover()).on_hover_text(format!("{} attenuation: {:.1} dB (fills completely past 12 dB)", NAMES[k], self.gr[k]));

        // The threshold knob
        self.knob(ui, panel, painter, setter, &b.threshold, (cx, KNOB_Y), KNOB_R, bypassed, &format!("{} threshold: 0 never attenuates, 100 is the lowest threshold (most attenuation)", NAMES[k]));

        // BP (bypass) and listen buttons
        let bp = self.round_button(ui, panel, painter, (cx - 60.0, 104.0), 11.0, "BP", bypassed, RED)
            .on_hover_text(format!("Bypass {}", NAMES[k]));
        if bp.clicked() {
            setter.begin_set_parameter(&b.bypass);
            setter.set_parameter(&b.bypass, !bypassed);
            setter.end_set_parameter(&b.bypass);
        }
        let listening = b.listen.value();
        let ls = self.round_button(ui, panel, painter, (cx + 60.0, 228.0), 11.0, "", listening, AMBER)
            .on_hover_text(format!("Listen: hear only the range {} works on, unattenuated (the other bands' listen switches off)", NAMES[k]));
        self.speaker(painter, panel, (cx + 60.0, 228.0), if listening { Color32::from_rgb(40, 20, 6) } else { CREAM });
        if ls.clicked() {
            for (j, other) in p.bands().into_iter().enumerate() {
                let on = j == k && !listening;
                if other.listen.value() != on {
                    setter.begin_set_parameter(&other.listen);
                    setter.set_parameter(&other.listen, on);
                    setter.end_set_parameter(&other.listen);
                }
            }
        }

        // The curved FREQ slider
        let track: Vec<Pos2> = (0..=24).map(|i| {
            let (x, y) = freq_point(cx, i as f32 / 24.0);
            panel.pos(x, y)
        }).collect();
        painter.add(Shape::line(track.clone(), Stroke::new(panel.len(10.0), Color32::from_rgb(24, 8, 8))));
        painter.add(Shape::line(track, Stroke::new(panel.len(6.0), BRONZE_DARK)));
        let t = b.freq.unmodulated_normalized_value();
        let (hx, hy) = freq_point(cx, t);
        let area = panel.rect(cx - 66.0, 248.0, 132.0, 36.0);
        let resp = ui.allocate_rect(area, Sense::click_and_drag()).on_hover_text(format!("{} frequency: the center of the range it works on", NAMES[k]));
        drive(ui, &resp, &b.freq, setter, Axis::Horizontal, panel.len(112.0));
        let h = panel.pos(hx, hy);
        painter.circle_filled(h + vec2(panel.len(1.0), panel.len(2.0)), panel.len(9.0), Color32::from_black_alpha(130));
        painter.circle_filled(h, panel.len(9.0), Color32::from_rgb(200, 196, 188));
        painter.circle_filled(h - vec2(panel.len(2.5), panel.len(3.0)), panel.len(4.0), Color32::from_white_alpha(140));
        painter.circle_stroke(h, panel.len(9.0), Stroke::new(panel.len(1.0), Color32::from_black_alpha(120)));
        value_tip(ui, &resp, &b.freq);
        panel.text(painter, cx, 296.0, Align2::CENTER_CENTER, "FREQ", panel.font(10.0), CREAM);
        panel.text(painter, cx, 310.0, Align2::CENTER_CENTER, &hz_text(band_center(k, b.freq.value())), panel.font(9.5), BRONZE);
    }

    /// A black ribbed knob with a brushed cap and a cream pointer, and a 0-100 scale.
    #[allow(clippy::too_many_arguments)]
    fn knob(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, c: (f32, f32), r: f32, dim: bool, tip: &str) {
        let center = panel.pos(c.0, c.1);
        let rr = panel.len(r);
        let resp = ui.allocate_rect(Rect::from_center_size(center, Vec2::splat(rr * 2.2)), Sense::click_and_drag()).on_hover_text(tip);
        drive(ui, &resp, param, setter, Axis::Vertical, 220.0);
        let norm = param.unmodulated_normalized_value();
        let (start, sweep) = (0.75 * PI, 1.5 * PI);
        let a = start + norm * sweep;
        // Scale
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let d = Vec2::angled(start + t * sweep);
            let (r0, r1) = if i % 5 == 0 { (1.1, 1.24) } else { (1.12, 1.19) };
            painter.line_segment([center + d * rr * r0, center + d * rr * r1], Stroke::new(panel.len(1.4), CREAM.gamma_multiply(0.7)));
        }
        for (t, label) in [(0.0, "0"), (0.5, "50"), (1.0, "100")] {
            let d = Vec2::angled(start + t * sweep);
            painter.text(center + d * rr * 1.42, Align2::CENTER_CENTER, label, panel.font(8.5), CREAM.gamma_multiply(0.8));
        }
        // Body: a dark skirt with ribs, then the cap
        painter.circle_filled(center + vec2(rr * 0.05, rr * 0.1), rr * 1.03, Color32::from_black_alpha(150));
        painter.circle_filled(center, rr, Color32::from_rgb(18, 18, 20));
        for i in 0..36 {
            let d = Vec2::angled(a + i as f32 * TAU / 36.0);
            painter.line_segment([center + d * rr * 0.86, center + d * rr * 0.99], Stroke::new(panel.len(1.6), Color32::from_gray(40)));
        }
        let cap = rr * 0.78;
        painter.circle_filled(center, cap, Color32::from_rgb(34, 34, 38));
        for i in 0..14 {
            let rg = cap * (0.15 + 0.06 * i as f32);
            painter.circle_stroke(center, rg, Stroke::new(panel.len(0.6), Color32::from_white_alpha(6 + (i % 3) as u8 * 3)));
        }
        painter.circle_filled(center - vec2(cap * 0.3, cap * 0.35), cap * 0.4, Color32::from_white_alpha(10));
        let d = Vec2::angled(a);
        painter.line_segment([center + d * cap * 0.15, center + d * cap * 0.95], Stroke::new(panel.len(3.0), if dim { CREAM.gamma_multiply(0.4) } else { CREAM }));
        value_tip(ui, &resp, param);
    }

    /// A small round metal button with a lamp ring.
    #[allow(clippy::too_many_arguments)]
    fn round_button(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, c: (f32, f32), r: f32, text: &str, lit: bool, color: Color32) -> egui::Response {
        let center = panel.pos(c.0, c.1);
        let rr = panel.len(r);
        let resp = ui.allocate_rect(Rect::from_center_size(center, Vec2::splat(rr * 2.4)), Sense::click());
        painter.circle_filled(center + vec2(0.0, panel.len(1.5)), rr * 1.15, Color32::from_black_alpha(150));
        painter.circle_filled(center, rr * 1.15, Color32::from_rgb(30, 30, 32));
        let face = if lit { color } else if resp.hovered() { Color32::from_rgb(120, 116, 110) } else { Color32::from_rgb(96, 92, 88) };
        if lit {
            painter.circle_filled(center, rr * 1.8, color.gamma_multiply(0.18));
        }
        painter.circle_filled(center, rr, face);
        painter.circle_filled(center - vec2(rr * 0.25, rr * 0.3), rr * 0.5, Color32::from_white_alpha(50));
        if !text.is_empty() {
            painter.text(center, Align2::CENTER_CENTER, text, panel.font(8.5), if lit { Color32::from_rgb(40, 10, 8) } else { CREAM });
        }
        resp
    }

    fn speaker(&self, painter: &Painter, panel: &Panel, c: (f32, f32), color: Color32) {
        let p = |x: f32, y: f32| panel.pos(c.0 + x, c.1 + y);
        painter.add(Shape::convex_polygon(vec![p(-5.0, -2.0), p(-2.0, -2.0), p(2.0, -5.5), p(2.0, 5.5), p(-2.0, 2.0), p(-5.0, 2.0)], color, Stroke::NONE));
        painter.add(Shape::line(arc_points(panel, (c.0 + 2.0, c.1), 4.0, -0.25 * PI, 0.25 * PI, 6), Stroke::new(panel.len(1.2), color)));
    }

    /// The tall level meters and the Input and Output knobs.
    fn io(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &STameParams) {
        for (x, levels, param, label, tip) in [
            (70.0, self.input, &p.input, "INPUT", "Input: the level into S-Tame, +/- 18 dB. The bands react to absolute level, so this sets how hard all three work"),
            (830.0, self.output, &p.output, "OUTPUT", "Output: the level out of S-Tame, +/- 18 dB"),
        ] {
            // A rounded metal housing with a dark window
            let housing = panel.rect(x - 30.0, 36.0, 60.0, 300.0);
            let hc = CornerRadius::same(panel.len(30.0) as u8);
            painter.rect_filled(housing.translate(vec2(0.0, panel.len(2.0))), hc, Color32::from_black_alpha(140));
            painter.rect_filled(housing, hc, Color32::from_rgb(54, 54, 58));
            painter.rect_stroke(housing, hc, Stroke::new(panel.len(1.5), Color32::from_white_alpha(28)), StrokeKind::Inside);
            let window = panel.rect(x - 14.0, 74.0, 28.0, 240.0);
            painter.rect_filled(window, CornerRadius::same(panel.len(14.0) as u8), Color32::from_rgb(12, 12, 12));
            painter.circle_filled(panel.pos(x, 54.0), panel.len(7.0), Color32::from_rgb(20, 20, 22));
            painter.circle_stroke(panel.pos(x, 54.0), panel.len(7.0), Stroke::new(panel.len(1.5), Color32::from_gray(90)));
            // Two bars, 48 dB tall
            for (c, level) in levels.iter().enumerate() {
                let bx = x - 9.0 + c as f32 * 10.0;
                let t = ((level + 48.0) / 48.0).clamp(0.0, 1.0);
                let h = 224.0 * t;
                if h > 0.5 {
                    let bar = panel.rect(bx, 82.0 + 224.0 - h, 8.0, h);
                    painter.rect_filled(bar, CornerRadius::same(panel.len(3.0) as u8), if *level > -0.5 { RED } else { YELLOW });
                }
            }
            let wr = panel.rect(x - 14.0, 74.0, 28.0, 240.0);
            let peak = levels[0].max(levels[1]);
            ui.allocate_rect(wr, Sense::hover()).on_hover_text(format!("{label} level: {}", if peak < -100.0 { "-inf".to_owned() } else { format!("{peak:.1} dBFS") }));
            self.gain_knob(ui, panel, painter, setter, param, (x, 404.0), tip);
            panel.text(painter, x, 452.0, Align2::CENTER_CENTER, label, panel.font(11.0), CREAM.gamma_multiply(0.85));
            panel.text(painter, x, 468.0, Align2::CENTER_CENTER, &format!("{:+.1} dB", param.value()), panel.font(9.5), BRONZE);
        }
    }

    fn gain_knob(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, c: (f32, f32), tip: &str) {
        let center = panel.pos(c.0, c.1);
        let rr = panel.len(28.0);
        let resp = ui.allocate_rect(Rect::from_center_size(center, Vec2::splat(rr * 2.2)), Sense::click_and_drag()).on_hover_text(tip);
        drive(ui, &resp, param, setter, Axis::Vertical, 220.0);
        let norm = param.unmodulated_normalized_value();
        let a = 0.75 * PI + norm * 1.5 * PI;
        // The zero mark at the top
        painter.circle_filled(panel.pos(c.0, c.1 - 37.0), panel.len(2.2), AMBER);
        painter.circle_filled(center + vec2(rr * 0.05, rr * 0.1), rr * 1.04, Color32::from_black_alpha(150));
        painter.circle_filled(center, rr, Color32::from_rgb(16, 16, 18));
        painter.circle_filled(center, rr * 0.8, Color32::from_rgb(30, 30, 34));
        painter.circle_filled(center - vec2(rr * 0.25, rr * 0.3), rr * 0.35, Color32::from_white_alpha(10));
        let d = Vec2::angled(a);
        painter.line_segment([center + d * rr * 0.1, center + d * rr * 0.75], Stroke::new(panel.len(2.5), CREAM));
        value_tip(ui, &resp, param);
    }

    /// The name plate at the bottom center.
    fn plate(&self, painter: &Painter, panel: &Panel) {
        let r = panel.rect(330.0, 372.0, 240.0, 92.0);
        let c = CornerRadius::same(panel.len(8.0) as u8);
        painter.rect_filled(r.translate(vec2(0.0, panel.len(3.0))), c, Color32::from_black_alpha(150));
        painter.rect_filled(r, c, Color32::from_rgb(140, 138, 132));
        painter.add(vertical_gradient(r.shrink(panel.len(3.0)), Color32::from_rgb(196, 194, 188), Color32::from_rgb(112, 110, 104)));
        painter.rect_stroke(r, c, Stroke::new(panel.len(2.0), Color32::from_rgb(60, 58, 54)), StrokeKind::Inside);
        let inner = r.shrink(panel.len(8.0));
        painter.rect_stroke(inner, CornerRadius::same(panel.len(4.0) as u8), Stroke::new(panel.len(1.0), Color32::from_black_alpha(80)), StrokeKind::Inside);
        let font = panel.font(30.0);
        panel.text(painter, 451.0, 405.0, Align2::CENTER_CENTER, "S-TAME", font.clone(), Color32::from_white_alpha(120));
        panel.text(painter, 450.0, 404.0, Align2::CENTER_CENTER, "S-TAME", font, Color32::from_rgb(40, 38, 36));
        panel.text(painter, 450.0, 430.0, Align2::CENTER_CENTER, "VOCAL SMOOTHER", panel.font(9.5), Color32::from_rgb(60, 56, 50));
        panel.series_badge(painter, 450.0, 448.0, &crate::SERIES, 7.5, Color32::from_rgb(70, 64, 56));
    }
}
