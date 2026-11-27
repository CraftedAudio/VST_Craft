//! The B-Reverb front panel.
//!
//! The collapsed view holds the display and the main controls; Expand adds the advanced
//! sections below (the window grows to fit). Everything is laid out in design units and
//! scales with the window.

mod envelope;
mod graphs;

use crate::params::{BReverbParams, DynamicsMode, PredelayMode, TempoSource, TimeFilterMode};
use crate::{ir_settings, predelay_s, tempo, Shared};
use breakers_kit::controls::{DialScale, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::meter::Ballistics;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Painter, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const WIDTH: f32 = 960.0;
const COLLAPSED: f32 = 336.0;
const EXPANDED: f32 = 724.0;
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate {
    base: Color32::from_rgb(30, 35, 46),
    ink: Color32::from_rgb(214, 218, 226),
    accent: Color32::from_rgb(255, 156, 48),
    finish: Finish::Brushed,
    corner: 8.0,
};
const INK: Color32 = Color32::from_rgb(214, 218, 226);
const DIM: Color32 = Color32::from_rgb(140, 146, 160);
const AMBER: Color32 = Color32::from_rgb(255, 150, 40);
/// Section colors: input echoes, output echoes, dynamics, modulation.
const SECTION: [Color32; 4] = [Color32::from_rgb(232, 120, 52), Color32::from_rgb(236, 200, 64), Color32::from_rgb(110, 200, 100), Color32::from_rgb(80, 176, 230)];
const TIME_DISPLAY: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(255, 120, 36), ghost: 0.06, background: Color32::from_rgb(18, 10, 8), digits: 4, slant: 0.06 };

fn design(expanded: bool) -> Vec2 {
    vec2(WIDTH, if expanded { EXPANDED } else { COLLAPSED })
}

pub fn default_state() -> Arc<EguiEditorState> {
    // Opens at the width that also fits the expanded panel, since expanding keeps the width.
    let scale = craft_gui::window::open_scale(design(true), TOOLBAR);
    craft_gui::window::editor_state(design(false) * scale, TOOLBAR)
}

pub fn create(params: Arc<BReverbParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BReverbEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Reverb").with_resize_hint(hint),
        BReverbEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            meters: [Ballistics::default(); 4],
            last_frame: Instant::now(),
        },
    )
}

pub struct BReverbEditor {
    params: Arc<BReverbParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Input L/R, output L/R.
    meters: [Ballistics; 4],
    last_frame: Instant,
}

fn knob_look() -> KnobLook {
    KnobLook::skirted().colors(Color32::from_gray(18), Color32::from_gray(64), Color32::WHITE)
}

/// A knob with its label underneath and optional end labels.
#[allow(clippy::too_many_arguments)]
fn knob<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, at: (f32, f32), size: f32, label: &str, ends: &[&str]) {
    let scale = DialScale::ticks(if param.step_count().is_some_and(|s| s <= 24) { 0 } else { 11 }, DIM).labels(ends);
    HwKnob::new(param, setter).look(knob_look()).scale(scale).show(ui, panel.square(at.0, at.1, size));
    panel.label(painter, at.0, at.1 + size * 0.5 + 5.0, label, 8.0, INK);
}

/// A small arrow pointing left (-1), right (1), up (-2) or down (2).
fn triangle(painter: &Painter, c: egui::Pos2, s: f32, dir: f32, color: Color32) {
    let pts = match dir as i32 {
        -1 => vec![pos2(c.x - s, c.y), pos2(c.x + s, c.y - s), pos2(c.x + s, c.y + s)],
        1 => vec![pos2(c.x + s, c.y), pos2(c.x - s, c.y - s), pos2(c.x - s, c.y + s)],
        -2 => vec![pos2(c.x, c.y - s), pos2(c.x + s, c.y + s), pos2(c.x - s, c.y + s)],
        _ => vec![pos2(c.x, c.y + s), pos2(c.x - s, c.y - s), pos2(c.x + s, c.y - s)],
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// A value box with arrows that steps through an enum or integer parameter.
fn stepper<P: Param>(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, param: &P, area: Rect, text: &str) {
    let r = panel.rect(area.min.x, area.min.y, area.width(), area.height());
    let painter = ui.painter_at(r.expand(2.0));
    painter.rect_filled(r, CornerRadius::same(3), Color32::from_rgb(14, 15, 19));
    painter.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.0, Color32::from_gray(70)), StrokeKind::Inside);
    let arrow_w = r.height();
    let left = Rect::from_min_size(r.min, vec2(arrow_w, r.height()));
    let right = Rect::from_min_size(pos2(r.right() - arrow_w, r.top()), vec2(arrow_w, r.height()));
    triangle(&painter, left.center(), r.height() * 0.18, -1.0, INK);
    triangle(&painter, right.center(), r.height() * 0.18, 1.0, INK);
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional((r.height() * 0.5).min(13.0)), AMBER);
    let steps = param.step_count().unwrap_or(1).max(1);
    let index = (param.unmodulated_normalized_value() * steps as f32).round() as i32;
    for (rect, delta) in [(left, -1), (right, 1)] {
        if ui.allocate_rect(rect, Sense::click()).clicked() {
            let i = (index + delta).rem_euclid(steps as i32 + 1);
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, i as f32 / steps as f32);
            setter.end_set_parameter(param);
        }
    }
}

impl NiceEguiApp for BReverbEditor {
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
        for c in 0..2 {
            let i = self.shared.input_peak[c].swap(0.0, Ordering::Relaxed);
            let o = self.shared.output_peak[c].swap(0.0, Ordering::Relaxed);
            self.meters[c].update(20.0 * (i + 1e-9).log10(), dt);
            self.meters[2 + c].update(20.0 * (o + 1e-9).log10(), dt);
        }

        let params = self.params.clone();
        let view = *params.view.read().unwrap_or_else(|e| e.into_inner());
        ResizableWindow::new("b_reverb").min_size(vec2(WIDTH * 0.6, COLLAPSED * 0.6 + TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let toolbar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, toolbar.max.y), full.max);
            self.toolbar(ui, toolbar, &gui, &params);
            let panel = Panel::fit(area, design(view.expanded));
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(10));
            let painter = ui.painter_at(panel.rect);
            FACEPLATE.paint(&painter, &panel);
            self.main(ui, &panel, &setter, &params, view.zoom);
            if view.expanded {
                self.advanced(ui, &panel, &setter, &params);
            }

            let (interacted, busy) = ui.input(|i| {
                (
                    i.pointer.any_released() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
                    i.pointer.any_down(),
                )
            });
            if interacted {
                self.undo.touch();
            }
            if !busy {
                self.undo.commit_if_changed();
            }
        });
        let expanded = params.view.read().map(|v| v.expanded).unwrap_or(false);
        keep_aspect(ui, design(expanded), TOOLBAR);
        let idle = self.meters.iter().all(Ballistics::is_idle);
        if !idle || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl BReverbEditor {
    fn toolbar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &BReverbParams) {
        ui.painter().rect_filled(rect, 0.0, theme::BG);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 3.0))).layout(Layout::left_to_right(Align::Center)));
        if ui.add_enabled(self.undo.can_undo(), egui::Button::new("Undo")).clicked() {
            self.undo.undo(gui);
        }
        if ui.add_enabled(self.undo.can_redo(), egui::Button::new("Redo")).clicked() {
            self.undo.redo(gui);
        }
        let ab = if self.undo.active_ab == 0 { "A/B: A" } else { "A/B: B" };
        if ui.button(ab).clicked() {
            self.undo.toggle_ab(gui);
        }
        if ui.add_enabled(!self.undo.states_equal(), egui::Button::new("Copy A>B")).on_hover_text("Copy the current setup to the other one").clicked() {
            self.undo.copy_to_other();
        }
        ui.add_space(12.0);
        if self.presets.ui(&mut ui, gui, params).loaded {
            self.undo.touch();
        }
    }

    fn bpm(&self, params: &BReverbParams) -> f32 {
        let host = self.shared.host_bpm.load(Ordering::Relaxed);
        tempo(params, (host > 0.0).then_some(host))
    }

    fn set_expanded(&self, ui: &Ui, params: &BReverbParams, expanded: bool) {
        if let Ok(mut v) = params.view.write() {
            v.expanded = expanded;
        }
        let w = ui.ctx().content_rect().width();
        let h = (w * design(expanded).y / WIDTH + TOOLBAR).round();
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h)));
    }

    fn meter(&self, painter: &Painter, panel: &Panel, x: f32, which: usize) {
        for c in 0..2 {
            let r = panel.rect(x + c as f32 * 11.0, 32.0, 9.0, 142.0);
            painter.rect_filled(r, 1.0, Color32::from_rgb(10, 11, 14));
            let level = self.meters[which + c].level;
            let f = ((level + 60.0) / 60.0).clamp(0.0, 1.0);
            let fill = Rect::from_min_max(pos2(r.left(), r.bottom() - f * r.height()), r.max);
            let color = if level > -0.5 { Color32::from_rgb(255, 70, 50) } else if level > -9.0 { Color32::from_rgb(240, 200, 60) } else { Color32::from_rgb(60, 140, 200) };
            painter.rect_filled(fill, 1.0, color);
        }
    }

    fn main(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BReverbParams, zoom: f32) {
        let painter = ui.painter_at(panel.rect);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 480.0, 13.0, &crate::SERIES, 8.0, FACEPLATE.accent);
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let bpm = self.bpm(p);
        let s = ir_settings(p, sr, bpm);

        // Display bezel with meters, the envelope and its buttons
        let bezel = panel.rect(16.0, 24.0, 928.0, 170.0);
        painter.rect_filled(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Color32::from_rgb(20, 22, 27));
        painter.rect_stroke(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Stroke::new(1.5 * panel.scale, Color32::from_black_alpha(180)), StrokeKind::Inside);
        self.meter(&painter, panel, 26.0, 0);
        self.meter(&painter, panel, 912.0, 2);
        panel.label(&painter, 36.0, 182.0, "IN", 7.0, DIM);
        panel.label(&painter, 922.0, 182.0, "OUT", 7.0, DIM);
        let view = envelope::View { rect: panel.rect(56.0, 32.0, 848.0, 128.0), zoom, predelay: predelay_s(p, bpm) };
        let new_zoom = envelope::show(ui, &view, setter, p, &s, bpm);
        if (new_zoom - zoom).abs() > 1e-4 {
            if let Ok(mut v) = p.view.write() {
                v.zoom = new_zoom;
            }
        }
        // Test, zoom and reverse along the bottom of the display
        let test = panel.rect(56.0, 166.0, 52.0, 20.0);
        let r = ui.allocate_rect(test, Sense::click()).on_hover_text("Play a short burst into the reverb");
        if r.clicked() {
            self.shared.test.store(true, Ordering::Relaxed);
        }
        let down = r.is_pointer_button_down_on();
        painter.rect_filled(test, CornerRadius::same(3), Color32::from_gray(if down { 70 } else { 48 }));
        painter.text(test.center(), Align2::CENTER_CENTER, "TEST", panel.font(9.0), INK);
        self.zoom_slider(ui, panel, p, zoom);
        LampButton::new(&p.reverse, setter).lamp(AMBER).text("REVERSE").show(ui, panel.rect(836.0, 166.0, 68.0, 20.0));

        // Left: pre-delay, build up, size
        let synced = p.predelay_mode.value() == PredelayMode::Sync;
        if synced {
            knob(ui, panel, &painter, setter, &p.predelay_note, (62.0, 240.0), 60.0, "PRE DELAY", &[]);
        } else {
            knob(ui, panel, &painter, setter, &p.predelay, (62.0, 240.0), 60.0, "PRE DELAY", &["0", "500"]);
        }
        LampButton::new(&p.predelay_mode, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(42.0, 280.0, 40.0, 14.0));
        knob(ui, panel, &painter, setter, &p.buildup, (134.0, 240.0), 60.0, "BUILD UP [s]", &["0", "2"]);
        knob(ui, panel, &painter, setter, &p.size, (206.0, 240.0), 60.0, "SIZE", &["0.5", "2"]);

        // Center: reverb time and ER select
        panel.label(&painter, 360.0, 206.0, "REVERB TIME", 9.0, INK);
        let t = p.time.value();
        let text = if t < 10.0 { format!("{t:.2}") } else { format!("{t:.1}") };
        SegmentReadout::new(&p.time, setter, TIME_DISPLAY).text(text).show(ui, panel.rect(270.0, 214.0, 180.0, 66.0));
        panel.label(&painter, 466.0, 268.0, "SEC", 9.0, AMBER);
        panel.label(&painter, 590.0, 206.0, "ER SELECT", 9.0, INK);
        let er = p.er_select.value();
        stepper(ui, panel, setter, &p.er_select, Rect::from_min_size(pos2(496.0, 216.0), vec2(96.0, 28.0)), &er.to_string());
        envelope::er_picture(ui, panel.rect(600.0, 216.0, 92.0, 28.0), (er - 1).clamp(0, 9) as usize, p.size.value());
        panel.label(&painter, 594.0, 256.0, crate::ir::ER_NAMES[(er - 1).clamp(0, 9) as usize], 9.0, AMBER);

        // Right: balance, mix, output
        knob(ui, panel, &painter, setter, &p.balance, (752.0, 240.0), 60.0, "ER/TAIL", &["ER", "TAIL"]);
        knob(ui, panel, &painter, setter, &p.mix, (824.0, 240.0), 60.0, "DRY/WET", &["DRY", "WET"]);
        knob(ui, panel, &painter, setter, &p.output, (896.0, 240.0), 60.0, "OUTPUT", &["-24", "18"]);

        // Bottom strip: name plate, section switches, expand
        panel.line(&painter, (16.0, 300.0), (944.0, 300.0), 1.0, Color32::from_black_alpha(120));
        panel.text(&painter, 24.0, 318.0, Align2::LEFT_CENTER, "B-REVERB", panel.font(20.0), INK);
        panel.text(&painter, 150.0, 322.0, Align2::LEFT_CENTER, "BREAKERS AUDIO", panel.font(8.0), FACEPLATE.accent);
        let sections: [(&BoolParam, &str); 4] = [(&p.ie_on, "INPUT ECHOES"), (&p.oe_on, "OUTPUT ECHOES"), (&p.dyn_on, "DYNAMICS"), (&p.mod_on, "MODULATION")];
        for (i, (param, text)) in sections.into_iter().enumerate() {
            LampButton::new(param, setter).lamp(SECTION[i]).text(text).show(ui, panel.rect(250.0 + i as f32 * 140.0, 308.0, 128.0, 22.0));
        }
        let expanded = p.view.read().map(|v| v.expanded).unwrap_or(false);
        let exp = panel.rect(820.0, 308.0, 124.0, 22.0);
        let r = ui.allocate_rect(exp, Sense::click());
        painter.rect_filled(exp, CornerRadius::same(3), Color32::from_gray(if r.hovered() { 58 } else { 44 }));
        painter.text(exp.center() - vec2(6.0 * panel.scale, 0.0), Align2::CENTER_CENTER, if expanded { "COLLAPSE" } else { "EXPAND" }, panel.font(9.0), INK);
        triangle(&painter, exp.center() + vec2(36.0 * panel.scale, 0.0), 4.0 * panel.scale, if expanded { -2.0 } else { 2.0 }, INK);
        if r.clicked() {
            self.set_expanded(ui, p, !expanded);
        }
    }

    fn zoom_slider(&mut self, ui: &mut Ui, panel: &Panel, p: &BReverbParams, zoom: f32) {
        let track = panel.rect(300.0, 172.0, 360.0, 8.0);
        let labels = ui.painter_at(panel.rect);
        let painter = ui.painter_at(track.expand(10.0 * panel.scale));
        panel.text(&labels, 292.0, 176.0, Align2::RIGHT_CENTER, "ZOOM", panel.font(8.0), DIM);
        painter.rect_filled(track, 3.0, Color32::from_rgb(12, 13, 16));
        // Longer spans to the left, like the time scale it controls
        let to_x = |z: f32| track.left() + (1.0 - (z / 0.3).ln() / (40.0f32).ln()) * track.width();
        let from_x = |x: f32| 0.3 * 40f32.powf(1.0 - ((x - track.left()) / track.width()).clamp(0.0, 1.0));
        let r = ui.allocate_rect(track.expand2(vec2(0.0, 6.0 * panel.scale)), Sense::click_and_drag());
        if let (true, Some(pos)) = (r.dragged() || r.clicked(), r.interact_pointer_pos()) {
            if let Ok(mut v) = p.view.write() {
                v.zoom = from_x(pos.x);
            }
        }
        let x = to_x(zoom);
        let tri = vec![pos2(x, track.top() - 1.0), pos2(x - 6.0 * panel.scale, track.top() - 9.0 * panel.scale), pos2(x + 6.0 * panel.scale, track.top() - 9.0 * panel.scale)];
        painter.add(egui::Shape::convex_polygon(tri, Color32::from_rgb(80, 176, 230), Stroke::NONE));
        panel.text(&labels, 668.0, 176.0, Align2::LEFT_CENTER, &format!("{zoom:.1} SEC"), panel.font(8.0), DIM);
    }

    fn section(&self, painter: &Painter, panel: &Panel, area: Rect, title: &str, color: Option<Color32>) {
        let r = panel.rect(area.min.x, area.min.y, area.width(), area.height());
        painter.rect_filled(r, CornerRadius::same((5.0 * panel.scale) as u8), Color32::from_black_alpha(60));
        painter.rect_stroke(r, CornerRadius::same((5.0 * panel.scale) as u8), Stroke::new(1.0, Color32::from_white_alpha(18)), StrokeKind::Inside);
        let x = area.min.x + 10.0;
        if let Some(c) = color {
            painter.rect_filled(panel.rect(x, area.min.y + 7.0, 8.0, 8.0), 1.0, c);
        }
        let tx = if color.is_some() { x + 14.0 } else { x };
        panel.text(painter, tx, area.min.y + 11.0, Align2::LEFT_CENTER, title, panel.font(9.0), INK);
    }

    fn advanced(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BReverbParams) {
        let painter = ui.painter_at(panel.rect);
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let bpm = self.bpm(p);
        let s = ir_settings(p, sr, bpm);
        panel.line(&painter, (16.0, 336.0), (944.0, 336.0), 1.0, Color32::from_black_alpha(120));

        // EQ
        let area = Rect::from_min_size(pos2(16.0, 344.0), vec2(330.0, 200.0));
        self.section(&painter, panel, area, "EQ", None);
        panel.text(&painter, 150.0, 355.0, Align2::LEFT_CENTER, &format!("ER FILTER  G {:.1}  F {}", p.er_gain.value(), craft_dsp::units::format_freq(p.er_freq.value() as f64)), panel.font(8.0), graphs::BAND_COLORS[0]);
        graphs::eq_graph(ui, panel.rect(24.0, 366.0, 314.0, 104.0), setter, p, &s);
        let bands: [(&BoolParam, &FloatParam, &FloatParam, Option<&FloatParam>, &str); 4] = [
            (&p.ls_on, &p.ls_freq, &p.ls_gain, None, "LO SHELF"),
            (&p.lb_on, &p.lb_freq, &p.lb_gain, Some(&p.lb_q), "LO BELL"),
            (&p.hb_on, &p.hb_freq, &p.hb_gain, Some(&p.hb_q), "HI BELL"),
            (&p.hs_on, &p.hs_freq, &p.hs_gain, None, "HI SHELF"),
        ];
        for (i, (on, f, g, q, name)) in bands.into_iter().enumerate() {
            let x = 30.0 + i as f32 * 78.0;
            LampButton::new(on, setter).lamp(graphs::BAND_COLORS[i + 1]).text(name).show(ui, panel.rect(x, 476.0, 70.0, 16.0));
            panel.text(&painter, x, 502.0, Align2::LEFT_CENTER, &format!("F {}", craft_dsp::units::format_freq(f.value() as f64)), panel.font(8.0), DIM);
            panel.text(&painter, x, 514.0, Align2::LEFT_CENTER, &format!("G {:.1}", g.value()), panel.font(8.0), DIM);
            if let Some(q) = q {
                HwKnob::new(q, setter).look(knob_look()).show(ui, panel.square(x + 56.0, 516.0, 26.0));
                panel.text(&painter, x, 528.0, Align2::LEFT_CENTER, &format!("Q {:.2}", q.value()), panel.font(8.0), DIM);
            }
        }

        // Time filter
        let area = Rect::from_min_size(pos2(354.0, 344.0), vec2(306.0, 200.0));
        self.section(&painter, panel, area, "TIME FILTER", None);
        let modes = ["DAMPING", "ENVELOPE", "LFO"];
        for (i, text) in modes.iter().enumerate() {
            LampButton::new(&p.tf_mode, setter).lamp(Color32::from_rgb(80, 176, 230)).text(text).selects(i).show(ui, panel.rect(456.0 + i as f32 * 66.0, 348.0, 62.0, 16.0));
        }
        graphs::time_filter_graph(ui, panel.rect(362.0, 370.0, 290.0, 100.0), setter, p, &s);
        let mode = p.tf_mode.value();
        let y = 498.0;
        match mode {
            TimeFilterMode::Damping => {
                knob(ui, panel, &painter, setter, &p.lf_cutoff, (392.0, y), 38.0, "LF CUT", &[]);
                knob(ui, panel, &painter, setter, &p.lf_ratio, (464.0, y), 38.0, "LF RATIO", &[]);
                knob(ui, panel, &painter, setter, &p.hf_cutoff, (548.0, y), 38.0, "HF CUT", &[]);
                knob(ui, panel, &painter, setter, &p.hf_ratio, (620.0, y), 38.0, "HF RATIO", &[]);
            }
            TimeFilterMode::Envelope | TimeFilterMode::Lfo => {
                let xs = [378.0, 414.0, 450.0, 486.0, 522.0, 558.0, 600.0, 640.0];
                knob(ui, panel, &painter, setter, &p.rf_f1, (xs[0], y), 30.0, "F1", &[]);
                knob(ui, panel, &painter, setter, &p.rf_f2, (xs[1], y), 30.0, "F2", &[]);
                LampButton::new(&p.rf_type, setter).lamp(AMBER).text(if p.rf_type.value() == crate::params::ResoType::LowPass { "LPF" } else { "HPF" }).show(ui, panel.rect(xs[2] - 15.0, y - 8.0, 30.0, 16.0));
                panel.label(&painter, xs[2], y + 20.0, "TYPE", 8.0, INK);
                knob(ui, panel, &painter, setter, &p.rf_q, (xs[3], y), 30.0, "Q", &[]);
                knob(ui, panel, &painter, setter, &p.rf_mix, (xs[4], y), 30.0, "MIX", &[]);
                LampButton::new(&p.rf_flip, setter).lamp(AMBER).text("FLIP").show(ui, panel.rect(xs[5] - 15.0, y - 8.0, 30.0, 16.0));
                panel.label(&painter, xs[5], y + 20.0, "FLIP", 8.0, INK);
                if mode == TimeFilterMode::Envelope {
                    knob(ui, panel, &painter, setter, &p.env_attack, (xs[6], y), 30.0, "ATTACK", &[]);
                    knob(ui, panel, &painter, setter, &p.env_decay, (xs[7], y), 30.0, "DECAY", &[]);
                } else {
                    if p.lfo_sync.value() {
                        knob(ui, panel, &painter, setter, &p.lfo_note, (xs[6], y), 30.0, "RATE", &[]);
                    } else {
                        knob(ui, panel, &painter, setter, &p.lfo_rate, (xs[6], y), 30.0, "RATE", &[]);
                    }
                    LampButton::new(&p.lfo_sync, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(xs[7] - 16.0, y - 8.0, 32.0, 16.0));
                }
            }
        }

        // Decay envelope
        let area = Rect::from_min_size(pos2(668.0, 344.0), vec2(118.0, 200.0));
        self.section(&painter, panel, area, "DECAY", None);
        knob(ui, panel, &painter, setter, &p.x_time, (727.0, 386.0), 42.0, "X-TIME", &[]);
        knob(ui, panel, &painter, setter, &p.x_gain, (727.0, 446.0), 42.0, "X-GAIN", &[]);
        knob(ui, panel, &painter, setter, &p.density, (727.0, 506.0), 42.0, "DENSITY", &[]);

        // Global
        let area = Rect::from_min_size(pos2(794.0, 344.0), vec2(150.0, 200.0));
        self.section(&painter, panel, area, "GLOBAL", None);
        knob(ui, panel, &painter, setter, &p.drive, (830.0, 390.0), 44.0, "DRIVE", &[]);
        HwKnob::new(&p.digital, setter).look(KnobLook::chicken_head()).scale(DialScale::ticks(0, DIM).labels(&["OFF", "12", "8"])).show(ui, panel.square(906.0, 390.0, 44.0));
        panel.label(&painter, 906.0, 417.0, "DIGITAL", 8.0, INK);
        LampButton::new(&p.analog, setter).lamp(AMBER).text("ANALOG").show(ui, panel.rect(806.0, 434.0, 126.0, 18.0));
        LampButton::new(&p.tempo_source, setter).lamp(AMBER).text("HOST").selects(0).show(ui, panel.rect(806.0, 462.0, 60.0, 18.0));
        LampButton::new(&p.tempo_source, setter).lamp(AMBER).text("INTERNAL").selects(1).show(ui, panel.rect(872.0, 462.0, 60.0, 18.0));
        let small = SegmentDisplay { digits: 5, ..TIME_DISPLAY };
        let tempo_rect = panel.rect(806.0, 488.0, 126.0, 30.0);
        if p.tempo_source.value() == TempoSource::Internal {
            SegmentReadout::new(&p.tempo, setter, small).text(format!("{:.1}", p.tempo.value())).show(ui, tempo_rect);
        } else {
            small.paint(&painter, tempo_rect, &format!("{bpm:.1}"));
        }
        panel.label(&painter, 869.0, 530.0, "TEMPO (BPM)", 8.0, INK);

        // Input echoes
        let area = Rect::from_min_size(pos2(16.0, 552.0), vec2(300.0, 162.0));
        self.section(&painter, panel, area, "INPUT ECHOES", Some(SECTION[0]));
        LampButton::new(&p.ie_on, setter).lamp(SECTION[0]).text("ON").show(ui, panel.rect(270.0, 556.0, 38.0, 16.0));
        stepper(ui, panel, setter, &p.ie_type, Rect::from_min_size(pos2(28.0, 590.0), vec2(150.0, 26.0)), &p.ie_type.to_string());
        panel.label(&painter, 103.0, 626.0, "TYPE", 8.0, INK);
        knob(ui, panel, &painter, setter, &p.ie_discrete, (216.0, 616.0), 50.0, "DISCRETE", &["OFF", "0"]);
        knob(ui, panel, &painter, setter, &p.ie_diffused, (280.0, 616.0), 50.0, "DIFFUSED", &["OFF", "0"]);

        // Output echoes
        let area = Rect::from_min_size(pos2(324.0, 552.0), vec2(230.0, 162.0));
        self.section(&painter, panel, area, "OUTPUT ECHOES", Some(SECTION[1]));
        LampButton::new(&p.oe_on, setter).lamp(SECTION[1]).text("ON").show(ui, panel.rect(508.0, 556.0, 38.0, 16.0));
        knob(ui, panel, &painter, setter, &p.oe_amount, (366.0, 626.0), 50.0, "AMOUNT", &["0", "10"]);
        knob(ui, panel, &painter, setter, &p.oe_size, (440.0, 626.0), 50.0, "SIZE", &["0", "100"]);
        knob(ui, panel, &painter, setter, &p.oe_tone, (514.0, 626.0), 50.0, "TONE", &["0", "10"]);

        // Dynamics
        let area = Rect::from_min_size(pos2(562.0, 552.0), vec2(224.0, 162.0));
        self.section(&painter, panel, area, "DYNAMICS", Some(SECTION[2]));
        LampButton::new(&p.dyn_on, setter).lamp(SECTION[2]).text("ON").show(ui, panel.rect(740.0, 556.0, 38.0, 16.0));
        for (i, text) in ["DUCK", "COMP", "DEESS"].iter().enumerate() {
            LampButton::new(&p.dyn_mode, setter).lamp(SECTION[2]).text(text).selects(i).show(ui, panel.rect(576.0 + i as f32 * 66.0, 582.0, 60.0, 18.0));
        }
        knob(ui, panel, &painter, setter, &p.dyn_threshold, (630.0, 648.0), 50.0, "THRESHOLD", &["-50", "0"]);
        if p.dyn_mode.value() == DynamicsMode::DeEss {
            knob(ui, panel, &painter, setter, &p.dyn_range, (724.0, 648.0), 50.0, "RANGE", &["-24", "0"]);
        } else {
            knob(ui, panel, &painter, setter, &p.dyn_recovery, (724.0, 648.0), 50.0, "RECOVERY", &["30", "3K"]);
        }

        // Modulation
        let area = Rect::from_min_size(pos2(794.0, 552.0), vec2(150.0, 162.0));
        self.section(&painter, panel, area, "MODULATION", Some(SECTION[3]));
        LampButton::new(&p.mod_on, setter).lamp(SECTION[3]).text("ON").show(ui, panel.rect(898.0, 556.0, 38.0, 16.0));
        knob(ui, panel, &painter, setter, &p.am_depth, (822.0, 610.0), 38.0, "AM DEPTH", &[]);
        knob(ui, panel, &painter, setter, &p.am_rate, (916.0, 610.0), 38.0, "AM RATE", &[]);
        knob(ui, panel, &painter, setter, &p.fm_mix, (869.0, 670.0), 38.0, "FM MIX", &[]);
    }
}
