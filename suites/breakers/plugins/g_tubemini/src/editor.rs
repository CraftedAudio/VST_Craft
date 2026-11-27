//! The G-TubeMini front panel: a small cream enamel box with one big Drive knob, the
//! Sensitivity switch and its light, a jewel light for the saturation, and Out.
//!
//! The panel is drawn in design units (see `DESIGN`) and scales with the window. The toolbar
//! above it holds presets, undo/redo and A/B.

use crate::params::GTubeMiniParams;
use crate::Shared;
use breakers_kit::controls::{led, DialScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, Toggle};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke, Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The panel's design size (its proportions are kept when the window is resized).
const DESIGN: Vec2 = vec2(640.0, 290.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(226, 216, 196), ink: Color32::from_rgb(56, 42, 34), accent: Color32::from_rgb(170, 90, 44), finish: Finish::Satin, corner: 10.0 };
const COPPER: Color32 = Color32::from_rgb(170, 90, 44);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<GTubeMiniParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<GTubeMiniEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("G-TubeMini").with_resize_hint(hint),
        GTubeMiniEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            input_db: -120.0,
            input_light: 0.0,
            drive_light: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct GTubeMiniEditor {
    params: Arc<GTubeMiniParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Held input peak (dB) and the two lights' brightness (0..1).
    input_db: f32,
    input_light: f32,
    drive_light: f32,
    last_frame: Instant,
}

impl NiceEguiApp for GTubeMiniEditor {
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

        // The input light follows the held peak (-40 dBFS dark, 0 dBFS full); the drive light
        // follows the distortion on a log scale (0.1 % dark, about 30 % full). Both glow up and
        // fade like filament lamps.
        let peak = self.shared.input_peak.swap(0.0, Ordering::Relaxed);
        self.input_db = (20.0 * (peak + 1e-9).log10()).max(self.input_db - 24.0 * dt);
        let input_target = ((self.input_db + 40.0) / 40.0).clamp(0.0, 1.0);
        let thd = self.shared.thd.load(Ordering::Relaxed);
        let drive_target = (((100.0 * thd).max(0.01).log10() + 1.0) / 2.5).clamp(0.0, 1.0);
        let k = 1.0 - (-dt / 0.06).exp();
        self.input_light += (input_target - self.input_light) * k;
        self.drive_light += (drive_target - self.drive_light) * k;
        let moving = (input_target - self.input_light).abs() > 1e-3 || (drive_target - self.drive_light).abs() > 1e-3 || self.input_db > -100.0;

        let params = self.params.clone();
        ResizableWindow::new("g_tubemini").min_size(DESIGN * 0.8 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(10));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if moving || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl GTubeMiniEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &GTubeMiniParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        let dim = ink.gamma_multiply(0.75);
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 13.0, 5.0);
        panel.series_badge(&painter, 320.0, 22.0, &crate::SERIES, 8.0, COPPER);

        // Name plate
        panel.text(&painter, 34.0, 46.0, Align2::LEFT_CENTER, "G-TUBEMINI", panel.font(19.0), COPPER);
        panel.text(&painter, 34.0, 66.0, Align2::LEFT_CENTER, "TUBE SATURATOR", panel.font(8.0), dim);

        // Sensitivity: the three-position switch in a printed bracket, and its light
        for (x, text) in [(78.0, "SOFT"), (118.0, "NORMAL"), (158.0, "HIGH")] {
            panel.label(&painter, x, 112.0, text, 8.0, ink);
        }
        panel.line(&painter, (78.0, 122.0), (78.0, 130.0), 1.0, dim);
        panel.line(&painter, (158.0, 122.0), (158.0, 130.0), 1.0, dim);
        panel.line(&painter, (118.0, 122.0), (118.0, 130.0), 1.0, dim);
        panel.line(&painter, (78.0, 130.0), (98.0, 130.0), 1.0, dim);
        panel.line(&painter, (138.0, 130.0), (158.0, 130.0), 1.0, dim);
        Toggle::new(&p.sensitivity, setter).horizontal().show(ui, panel.square(118.0, 150.0, 50.0));
        led(&painter, panel.pos(118.0, 196.0), panel.len(6.0), Color32::from_rgb(120, 235, 90), self.input_light);
        panel.label(&painter, 118.0, 222.0, "SENSITIVITY", 10.0, ink);

        // Drive, with the jewel light that shows the saturation
        let knob = KnobLook::skirted().colors(Color32::from_gray(16), Color32::from_gray(28), Color32::from_rgb(240, 232, 216));
        HwKnob::new(&p.drive, setter)
            .look(knob)
            .scale(DialScale::ticks(21, ink).labels(&["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]))
            .show(ui, panel.square(320.0, 158.0, 200.0));
        let plate = panel.rect(268.0, 252.0, 104.0, 26.0);
        painter.rect_filled(plate, panel.len(4.0), Color32::from_rgb(44, 34, 28));
        painter.text(plate.center(), Align2::CENTER_CENTER, "DRIVE", panel.font(15.0), FACEPLATE.base);
        jewel(&painter, panel, 448.0, 72.0, self.drive_light);

        // Out and bypass
        let small = KnobLook::skirted().colors(Color32::from_gray(20), Color32::from_gray(34), Color32::from_rgb(240, 232, 216));
        HwKnob::new(&p.out, setter).look(small).scale(DialScale::ticks(7, ink).labels(&["-18", "", "", "", "", "", "+18"])).show(ui, panel.square(540.0, 150.0, 82.0));
        panel.label(&painter, 540.0, 204.0, "OUT", 10.0, ink);
        LampButton::new(&p.bypass, setter).lamp(Color32::from_rgb(255, 80, 50)).text("BYPASS").show(ui, panel.rect(510.0, 246.0, 60.0, 22.0));
    }
}

/// A faceted amber jewel lamp in a chrome bezel; `level` 0..1 is its brightness.
fn jewel(painter: &egui::Painter, panel: &Panel, x: f32, y: f32, level: f32) {
    let c = panel.pos(x, y);
    let r = panel.len(13.0);
    let level = level.clamp(0.0, 1.0);
    painter.circle_filled(c + vec2(0.1, 0.15) * r, r * 1.3, Color32::from_black_alpha(70));
    painter.circle_filled(c, r * 1.3, Color32::from_gray(175));
    painter.circle_stroke(c, r * 1.3, Stroke::new(r * 0.08, Color32::from_gray(110)));
    painter.circle_filled(c, r * 1.05, Color32::from_gray(60));
    let lit = Color32::from_rgb(255, (120.0 + 80.0 * level) as u8, (30.0 + 40.0 * level) as u8);
    painter.circle_filled(c, r, Color32::from_rgb(90, 40, 20).lerp_to_gamma(lit, 0.15 + 0.85 * level));
    // Facets
    for i in 0..6 {
        let a = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_3);
        painter.line_segment([c + a * r * 0.35, c + a * r * 0.95], Stroke::new(r * 0.05, Color32::from_black_alpha(50)));
    }
    painter.circle_stroke(c, r * 0.35, Stroke::new(r * 0.05, Color32::from_black_alpha(50)));
    if level > 0.0 {
        for (grow, a) in [(2.4, 0.08), (1.8, 0.14)] {
            painter.circle_filled(c, r * grow, lit.gamma_multiply(a * level));
        }
    }
    painter.circle_filled(c - vec2(0.35, 0.4) * r, r * 0.22, Color32::from_white_alpha(170));
}
