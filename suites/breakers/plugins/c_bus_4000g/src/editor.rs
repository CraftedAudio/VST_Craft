//! The C-Bus 4000G front panel: a console center-section module with the compression meter,
//! the five compressor controls, and the In, Analogue, side chain and autofade controls.

use crate::params::{Attack, CBus4000GParams, Fade, Ratio, Release};
use crate::Shared;
use breakers_kit::controls::{gr20_position, led, DialScale, Needle, VuScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, Toggle, VuMeter};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Painter, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(980.0, 380.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(62, 66, 72), ink: Color32::from_rgb(232, 232, 228), accent: Color32::from_rgb(232, 232, 228), finish: Finish::Satin, corner: 6.0 };
const SECTION_BG: Color32 = Color32::from_rgb(50, 54, 60);
const WHITE: Color32 = Color32::from_rgb(232, 232, 226);
const RED: Color32 = Color32::from_rgb(196, 50, 44);
const GREY: Color32 = Color32::from_rgb(150, 154, 160);
const LAMP: Color32 = Color32::from_rgb(244, 206, 96);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<CBus4000GParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<CBus4000GEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("C-Bus 4000G").with_resize_hint(hint),
        CBus4000GEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            needle: Needle::new(18.0, 0.85),
            held: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct CBus4000GEditor {
    params: Arc<CBus4000GParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    needle: Needle,
    held: f32,
    last_frame: Instant,
}

fn knob_look(cap: Color32) -> KnobLook {
    KnobLook::skirted().colors(Color32::from_gray(20), cap, Color32::WHITE)
}

impl NiceEguiApp for CBus4000GEditor {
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
        let gr = self.shared.gain_reduction.swap(0.0, Ordering::Relaxed);
        self.held = gr.max(self.held - 40.0 * dt);
        let target = gr20_position(self.held);
        let before = self.needle.position();
        let pos = self.needle.update(target, dt);
        let fading = self.params.fade.value() != Fade::Off;
        let moving = (pos - before).abs() > 1e-4 || (pos - target).abs() > 1e-3 || fading;

        let params = self.params.clone();
        ResizableWindow::new("c_bus_4000g").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(12));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if moving || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl CBus4000GEditor {
    fn box_(painter: &Painter, panel: &Panel, x: f32, y: f32, w: f32, h: f32, title: &str) {
        painter.rect_filled(panel.rect(x, y, w, h), (6.0 * panel.scale) as u8, SECTION_BG);
        if !title.is_empty() {
            panel.text(painter, x + 10.0, y + 12.0, Align2::LEFT_CENTER, title, panel.font(9.0), FACEPLATE.ink);
        }
    }

    /// A knob with its legend underneath.
    #[allow(clippy::too_many_arguments)]
    fn knob<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, at: (f32, f32), size: f32, cap: Color32, label: &str, labels: &[&str]) {
        let ink = FACEPLATE.ink;
        // Stepped switches get one tick per position, continuous knobs eleven
        let ticks = if param.step_count().is_some_and(|s| s <= 8) { 0 } else { 11 };
        HwKnob::new(param, setter).look(knob_look(cap)).scale(DialScale::ticks(ticks, ink).labels(labels)).show(ui, panel.square(at.0, at.1, size));
        panel.label(painter, at.0, at.1 + size * 0.5 + 8.0, label, 8.5, ink);
    }

    /// A push button drawn as a lit square: `on` lights it; returns true when clicked.
    #[allow(clippy::too_many_arguments)]
    fn push(ui: &mut Ui, panel: &Panel, painter: &Painter, x: f32, y: f32, text: &str, on: bool, color: Color32, tip: &str) -> bool {
        let r = panel.rect(x, y, 46.0, 30.0);
        let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
        let radius = CornerRadius::same((3.0 * panel.scale) as u8);
        painter.rect_filled(r.translate(vec2(0.0, panel.len(2.0))), radius, Color32::from_black_alpha(90));
        painter.rect_filled(r, radius, if on { color } else { Color32::from_rgb(70, 72, 76) });
        painter.rect_stroke(r, radius, Stroke::new(panel.len(1.0), Color32::from_black_alpha(140)), StrokeKind::Inside);
        painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(8.5), if on { Color32::from_gray(25) } else { FACEPLATE.ink });
        resp.clicked()
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &CBus4000GParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 10.0, 4.0);
        panel.series_badge(&painter, 490.0, 16.0, &crate::SERIES, 9.0, ink);

        // The compression meter
        let bezel = panel.rect(24.0, 40.0, 300.0, 210.0);
        painter.rect_filled(bezel, CornerRadius::same((10.0 * panel.scale) as u8), Color32::from_gray(18));
        painter.rect_stroke(bezel, CornerRadius::same((10.0 * panel.scale) as u8), Stroke::new(panel.len(1.5), Color32::from_white_alpha(24)), StrokeKind::Inside);
        let face = VuMeter { scale: VuScale::Gr20, legend: "dB", face: Color32::from_rgb(232, 226, 204), ..VuMeter::default() };
        face.paint(&painter, panel.rect(40.0, 56.0, 268.0, 160.0), self.needle.position());
        panel.label(&painter, 174.0, 234.0, "COMPRESSION", 8.0, ink);

        // Name plate
        panel.text(&painter, 28.0, 300.0, Align2::LEFT_CENTER, "C-BUS 4000G", panel.font(22.0), ink);
        panel.text(&painter, 30.0, 322.0, Align2::LEFT_CENTER, "MASTER BUS COMPRESSOR", panel.font(8.0), ink);
        panel.text(&painter, 30.0, 350.0, Align2::LEFT_CENTER, "BREAKERS AUDIO  G SERIES", panel.font(8.0), GREY);

        // The compressor
        Self::box_(&painter, panel, 340.0, 40.0, 616.0, 190.0, "");
        Self::knob(ui, panel, &painter, setter, &p.threshold, (412.0, 122.0), 92.0, RED, "THRESHOLD", &["-15", "+15"]);
        Self::knob(ui, panel, &painter, setter, &p.ratio, (530.0, 122.0), 66.0, WHITE, "RATIO", &Ratio::LABELS);
        Self::knob(ui, panel, &painter, setter, &p.attack, (636.0, 122.0), 66.0, WHITE, "ATTACK (ms)", &Attack::LABELS);
        Self::knob(ui, panel, &painter, setter, &p.release, (742.0, 122.0), 66.0, WHITE, "RELEASE (s)", &Release::LABELS);
        Self::knob(ui, panel, &painter, setter, &p.makeup, (870.0, 122.0), 92.0, GREY, "MAKE UP", &["-5", "+15"]);

        // In, Analogue, side chain
        Self::box_(&painter, panel, 340.0, 240.0, 290.0, 124.0, "");
        // In is the opposite of bypass
        let active = !p.bypass.value();
        if Self::push(ui, panel, &painter, 360.0, 266.0, "IN", active, LAMP, "Compressor in (off: bypassed)") {
            setter.begin_set_parameter(&p.bypass);
            setter.set_parameter(&p.bypass, active);
            setter.end_set_parameter(&p.bypass);
        }
        panel.label(&painter, 383.0, 318.0, "IN", 7.5, ink);
        Toggle::new(&p.analog, setter).horizontal().inverted().show(ui, panel.square(470.0, 280.0, 34.0));
        panel.label(&painter, 470.0, 318.0, "ANALOGUE", 7.5, ink);
        LampButton::new(&p.external_sc, setter).lamp(LAMP).text("S/C").show(ui, panel.rect(540.0, 266.0, 46.0, 30.0)).on_hover_text("Side chain from the external input (if the host connects one)");
        let connected = self.shared.sc_connected.load(Ordering::Relaxed);
        led(&painter, panel.pos(602.0, 281.0), panel.len(4.0), Color32::from_rgb(90, 220, 110), if connected { 1.0 } else { 0.0 });
        panel.label(&painter, 563.0, 318.0, if connected { "EXT S/C" } else { "EXT S/C (none)" }, 7.5, ink);

        // Autofade
        Self::box_(&painter, panel, 640.0, 240.0, 316.0, 124.0, "AUTOFADE");
        let state = p.fade.value();
        let label = match state {
            Fade::Off => "FADE",
            Fade::Out => "OUT",
            Fade::In => "IN",
        };
        if Self::push(ui, panel, &painter, 664.0, 270.0, label, state != Fade::Off, Color32::from_rgb(230, 120, 60), "Fade out; press again to fade back in, a third time to skip back to unity") {
            setter.begin_set_parameter(&p.fade);
            setter.set_parameter(&p.fade, state.next());
            setter.end_set_parameter(&p.fade);
        }
        let gain = self.shared.fade_gain.load(Ordering::Relaxed);
        led(&painter, panel.pos(740.0, 276.0), panel.len(4.0), Color32::from_rgb(255, 90, 60), if state == Fade::Out { 1.0 } else { 0.0 });
        panel.text(&painter, 750.0, 276.0, Align2::LEFT_CENTER, "OUT", panel.font(7.5), ink);
        led(&painter, panel.pos(740.0, 296.0), panel.len(4.0), Color32::from_rgb(90, 220, 110), if state == Fade::In { 1.0 } else { 0.0 });
        panel.text(&painter, 750.0, 296.0, Align2::LEFT_CENTER, "IN", panel.font(7.5), ink);
        // The fade level as a small bar
        let bar = panel.rect(664.0, 318.0, 110.0, 8.0);
        painter.rect_filled(bar, 2.0, Color32::from_gray(25));
        painter.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * gain.clamp(0.0, 1.0), bar.height())), 2.0, Color32::from_rgb(230, 170, 80));
        panel.text(&painter, 664.0, 340.0, Align2::LEFT_CENTER, &format!("LEVEL {:.0}%", gain * 100.0), panel.font(7.5), GREY);
        Self::knob(ui, panel, &painter, setter, &p.fade_rate, (880.0, 296.0), 58.0, GREY, "RATE-S", &["1", "60"]);
    }
}
