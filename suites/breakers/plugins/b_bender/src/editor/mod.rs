//! The B-Bender editor: a graphite and copper panel. Flatten on the left, the big Pitch and
//! Formant knobs with Link and Fine between them, Mix on the right; under them the modulator bar
//! and the selected modulator's page (which folds away).
//!
//! Debug builds read `FP_PAGE` (0-3: M1, M2, AM, PT), `FP_BROWSE` and `FP_DRAW` to open a page,
//! the library or Draw for screenshots.

mod mods;
mod slots;

use crate::params::{BBenderParams, Dest, Quality, SHIFT_MAX};
use crate::Shared;
use breakers_kit::controls::{dial_angle, paint_knob, DialScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Rect, Response, Sense, Stroke, Ui};
use mods::{ModView, BAR_H, PAGE_H};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use slots::{mod_knob, set};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

const WIDTH: f32 = 920.0;
/// The modulator bar's top; the page goes under it.
const BAR_Y: f32 = 370.0;
const OPEN: egui::Vec2 = vec2(WIDTH, BAR_Y + BAR_H + 6.0 + PAGE_H + 10.0);
const CLOSED: egui::Vec2 = vec2(WIDTH, BAR_Y + BAR_H + 10.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(42, 39, 38), ink: INK, accent: COPPER, finish: Finish::Brushed, corner: 8.0 };
pub(crate) const INK: Color32 = Color32::from_rgb(236, 228, 218);
pub(crate) const DIM: Color32 = Color32::from_rgb(156, 146, 138);
pub(crate) const COPPER: Color32 = Color32::from_rgb(228, 134, 76);
const STAGE: Color32 = Color32::from_rgb(26, 24, 24);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(OPEN, TOOLBAR)
}

pub fn create(params: Arc<BBenderParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BBenderEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    let mut view = ModView::default();
    if cfg!(debug_assertions) {
        if let Some(page) = std::env::var("FP_PAGE").ok().and_then(|v| v.parse::<usize>().ok()) {
            view.page = page.min(3);
        }
        view.browse = std::env::var_os("FP_BROWSE").is_some();
        view.draw = std::env::var_os("FP_DRAW").is_some();
    }
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Bender").with_resize_hint(hint),
        BBenderEditor { params, shared, gui: None, undo, presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS), view },
    )
}

pub struct BBenderEditor {
    params: Arc<BBenderParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    view: ModView,
}

fn knob_look() -> KnobLook {
    KnobLook::skirted().colors(Color32::from_rgb(24, 22, 22), Color32::from_rgb(66, 58, 54), COPPER)
}

/// A knob with its label underneath and optional end labels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn knob<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, at: (f32, f32), size: f32, label: &str, ends: &[&str]) -> Response {
    let resp = HwKnob::new(param, setter).look(knob_look()).scale(DialScale::ticks(11, DIM).labels(ends)).show(ui, panel.square(at.0, at.1, size));
    panel.label(painter, at.0, at.1 + size * 0.5 + 6.0, label, 8.0, INK);
    resp
}

fn triangle(painter: &Painter, c: egui::Pos2, s: f32, dir: f32, color: Color32) {
    let pts = if dir < 0.0 {
        vec![pos2(c.x - s, c.y), pos2(c.x + s, c.y - s), pos2(c.x + s, c.y + s)]
    } else {
        vec![pos2(c.x + s, c.y), pos2(c.x - s, c.y - s), pos2(c.x - s, c.y + s)]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// A value box with arrows that steps an enum or integer parameter.
pub(crate) fn stepper<P: Param>(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, param: &P, area: Rect, text: &str) {
    let r = panel.rect(area.min.x, area.min.y, area.width(), area.height());
    let painter = ui.painter_at(r.expand(2.0));
    painter.rect_filled(r, CornerRadius::same((r.height() * 0.5) as u8), Color32::from_rgb(62, 56, 52));
    let arrow_w = r.height();
    let left = Rect::from_min_size(r.min, vec2(arrow_w, r.height()));
    let right = Rect::from_min_size(pos2(r.right() - arrow_w, r.top()), vec2(arrow_w, r.height()));
    triangle(&painter, left.center(), r.height() * 0.16, -1.0, DIM);
    triangle(&painter, right.center(), r.height() * 0.16, 1.0, DIM);
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional((r.height() * 0.5).min(16.0)), INK);
    let steps = param.step_count().unwrap_or(1).max(1);
    let index = (param.unmodulated_normalized_value() * steps as f32).round() as i32;
    for (rect, delta) in [(left, -1), (right, 1)] {
        if ui.allocate_rect(rect, Sense::click()).clicked() {
            let i = (index + delta).clamp(0, steps as i32);
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, i as f32 / steps as f32);
            setter.end_set_parameter(param);
        }
    }
}

/// With Fine off, Pitch and Formant move in whole semitones: drags snap, and the wheel steps by
/// one.
fn snap_semitones(ui: &Ui, setter: &ParamSetter, param: &FloatParam, before: f32, resp: &Response) {
    let v = param.value();
    if (v - before).abs() < 1e-6 {
        return;
    }
    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
    if resp.dragged() {
        if (v - v.round()).abs() > 1e-4 {
            setter.set_parameter(param, v.round());
        }
    } else if scroll != 0.0 {
        set(setter, param, (before.round() + scroll.signum()).clamp(-SHIFT_MAX, SHIFT_MAX));
    }
}

/// Text for a shift: semitones, or cents with Fine.
fn shift_text(v: f32, fine: bool) -> String {
    if fine { format!("{:+.0} ct", v * 100.0) } else { format!("{:+.0} st", v) }
}

impl NiceEguiApp for BBenderEditor {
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
        self.view.push(&self.shared);
        let params = self.params.clone();
        let open = params.mods_open.load(Ordering::Relaxed);
        let design = if open { OPEN } else { CLOSED };
        ResizableWindow::new("b_bender").min_size(design * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, design);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(10));
            self.panel(ui, &panel, &setter, &params, open);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, design, TOOLBAR);
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
}

impl BBenderEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BBenderParams, open: bool) {
        let painter = ui.painter_at(panel.rect);
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, WIDTH / 2.0, 16.0, &crate::SERIES, 9.0, COPPER);
        panel.text(&painter, 28.0, 36.0, Align2::LEFT_CENTER, "B-BENDER", panel.font(22.0), INK);
        panel.text(&painter, 160.0, 40.0, Align2::LEFT_CENTER, "VOICE PITCH & FORMANT SHIFTER", panel.font(9.0), COPPER);

        // Quality and bypass
        let hq = p.quality.value() == Quality::Hq;
        for (k, (q, text)) in [(Quality::Live, "LIVE"), (Quality::Hq, "HQ")].into_iter().enumerate() {
            let r = panel.rect(668.0 + k as f32 * 52.0, 26.0, 48.0, 20.0);
            let tip = if q == Quality::Live { "Live: no latency, for tracking and performing. The shifted voice is built from what has already been heard" } else { "HQ: looks ahead about 50 ms (reported to the host, which compensates) for cleaner shifts when mixing" };
            let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
            let on = (q == Quality::Hq) == hq;
            painter.rect_filled(r, CornerRadius::same(4), if on { COPPER } else { Color32::from_rgb(58, 52, 50) });
            painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(8.5), if on { Color32::from_gray(15) } else { DIM });
            if resp.clicked() {
                set(setter, &p.quality, q);
            }
        }
        let latency = self.shared.latency_ms.load(Ordering::Relaxed);
        panel.text(&painter, 718.0, 54.0, Align2::CENTER_CENTER, &format!("latency {latency:.0} ms"), panel.font(6.5), DIM);
        LampButton::new(&p.bypass, setter).lamp(Color32::from_rgb(255, 72, 52)).text("BYPASS").show(ui, panel.rect(814.0, 24.0, 80.0, 24.0));

        self.stage(ui, panel, &painter, setter, p);

        if mods::bar(ui, panel, &painter, &mut self.view, open, BAR_Y) {
            p.mods_open.store(!open, Ordering::Relaxed);
        }
        if open {
            mods::page(ui, panel, &painter, setter, p, &self.shared, &mut self.view, BAR_Y + BAR_H + 6.0);
        }
    }

    fn stage(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BBenderParams) {
        painter.rect_filled(panel.rect(16.0, 64.0, 888.0, 296.0), CornerRadius::same((10.0 * panel.scale) as u8), STAGE);
        let fine = p.fine.value();
        let live = |d: Dest| self.shared.live[d.index()].load(Ordering::Relaxed);
        let ends: &[&str] = if fine { &["-1200", "+1200"] } else { &["-12", "+12"] };

        // Copper rings behind the two main knobs
        for x in [292.0, 628.0] {
            let c = panel.pos(x, 200.0);
            painter.circle_filled(c, panel.len(118.0), Color32::from_rgb(34, 31, 30));
            painter.circle_stroke(c, panel.len(118.0), Stroke::new(panel.len(1.5), COPPER.gamma_multiply(0.45)));
        }

        // Flatten
        panel.text(painter, 92.0, 150.0, Align2::CENTER_CENTER, "FLATTEN", panel.font(10.0), INK);
        LampButton::new(&p.flatten, setter).lamp(COPPER).round().show(ui, panel.rect(40.0, 170.0, 24.0, 24.0)).on_hover_text("Flatten: forces the whole vocal onto the selected note, a monotone, robot-like voice. Pitch and its modulation still move it, so a sequencer on Pitch plays melodies");
        stepper(ui, panel, setter, &p.flat_note, Rect::from_min_size(pos2(72.0, 170.0), vec2(80.0, 24.0)), &p.flat_note.to_string());
        panel.text(painter, 112.0, 206.0, Align2::CENTER_CENTER, "C2 - B3", panel.font(6.5), DIM);

        // Pitch and Formant
        let before = p.pitch.value();
        let resp = mod_knob(ui, panel, painter, setter, p, Dest::Pitch, &p.pitch, (292.0, 200.0), 150.0, "PITCH", ends, live(Dest::Pitch));
        if !fine {
            snap_semitones(ui, setter, &p.pitch, before, &resp);
        }
        resp.on_hover_text("Pitch: moves the notes up or down without changing the timing or the voice's character. 12 semitones each way (cents with Fine)");
        panel.text(painter, 292.0, 88.0, Align2::CENTER_CENTER, &shift_text(p.pitch.value(), fine), panel.font(11.0), COPPER);

        let before = p.formant.value();
        let resp = mod_knob(ui, panel, painter, setter, p, Dest::Formant, &p.formant, (628.0, 200.0), 150.0, "FORMANT", ends, live(Dest::Formant));
        if !fine {
            snap_semitones(ui, setter, &p.formant, before, &resp);
        }
        resp.on_hover_text("Formant: changes the voice's character without changing the notes. Down sounds deeper and larger, a little up tighter, far up childlike or chipmunk-like");
        panel.text(painter, 628.0, 88.0, Align2::CENTER_CENTER, &shift_text(p.formant.value(), fine), panel.font(11.0), COPPER);

        self.link(ui, panel, painter, setter, p, fine);
        panel.text(painter, 460.0, 250.0, Align2::CENTER_CENTER, "FINE", panel.font(7.5), INK);
        LampButton::new(&p.fine, setter).lamp(COPPER).show(ui, panel.rect(440.0, 260.0, 40.0, 18.0)).on_hover_text("Fine: Pitch and Formant move in cents instead of whole semitones");

        // Mix
        mod_knob(ui, panel, painter, setter, p, Dest::Mix, &p.mix, (820.0, 200.0), 84.0, "MIX", &["0", "100"], live(Dest::Mix));
        panel.text(painter, 820.0, 136.0, Align2::CENTER_CENTER, &format!("{:.0} %", p.mix.value()), panel.font(9.0), COPPER);
    }

    /// The small knob between Pitch and Formant: moves both together, keeping their offset,
    /// as far as both can go.
    fn link(&self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, p: &BBenderParams, fine: bool) {
        panel.text(painter, 460.0, 152.0, Align2::CENTER_CENTER, "LINK", panel.font(7.5), INK);
        let rect = panel.square(460.0, 190.0, 48.0);
        let resp = ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_text("Link: turns Pitch and Formant together, keeping the difference between them");
        let id = resp.id.with("link");
        if resp.drag_started() {
            setter.begin_set_parameter(&p.pitch);
            setter.begin_set_parameter(&p.formant);
            ui.data_mut(|d| d.insert_temp(id, (p.pitch.value(), p.formant.value(), 0.0f32)));
        }
        if resp.dragged() {
            let (p0, f0, mut moved) = ui.data(|d| d.get_temp::<(f32, f32, f32)>(id)).unwrap_or((0.0, 0.0, 0.0));
            let speed = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
            moved -= resp.drag_delta().y / panel.scale * 24.0 / 220.0 * speed;
            let lo = (-SHIFT_MAX - p0).max(-SHIFT_MAX - f0);
            let hi = (SHIFT_MAX - p0).min(SHIFT_MAX - f0);
            let mut d = moved.clamp(lo, hi);
            if !fine {
                d = d.round().clamp(lo.ceil(), hi.floor());
            }
            setter.set_parameter(&p.pitch, p0 + d);
            setter.set_parameter(&p.formant, f0 + d);
            ui.data_mut(|data| data.insert_temp(id, (p0, f0, moved.clamp(lo, hi))));
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(&p.pitch);
            setter.end_set_parameter(&p.formant);
        }
        let norm = ((p.pitch.value() + p.formant.value()) / 2.0 / SHIFT_MAX * 0.5 + 0.5).clamp(0.0, 1.0);
        let c = rect.center();
        paint_knob(painter, &knob_look(), c, rect.width() * 0.42, dial_angle(norm, std::f32::consts::PI * 5.0 / 3.0), norm);
        painter.circle_stroke(c, rect.width() * 0.5, Stroke::new(panel.len(1.0), if resp.hovered() || resp.dragged() { COPPER } else { COPPER.gamma_multiply(0.4) }));
        // Arrows toward both knobs
        for dir in [-1.0f32, 1.0] {
            let x = 460.0 + dir * 36.0;
            panel.line(painter, (x, 190.0), (x + dir * 14.0, 190.0), 1.2, COPPER.gamma_multiply(0.6));
            let tip = panel.pos(x + dir * 18.0, 190.0);
            let s = panel.len(4.0);
            painter.add(egui::Shape::convex_polygon(vec![tip, tip + vec2(-dir * s, -s), tip + vec2(-dir * s, s)], COPPER.gamma_multiply(0.6), Stroke::NONE));
        }
    }
}
