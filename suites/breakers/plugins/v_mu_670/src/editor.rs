//! The V-Mu 670 front panel: a dark, weathered tube limiter with two gain reduction meters.

use crate::params::{Link, VMu670Params};
use crate::Shared;
use breakers_kit::controls::{led, vu_position, DialScale, Needle};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, Panel, Toggle, VuMeter};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(1000.0, 520.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(32, 30, 28), ink: Color32::from_rgb(222, 212, 190), accent: Color32::from_rgb(206, 52, 40), finish: Finish::Satin, corner: 6.0 };
const GOLD: Color32 = Color32::from_rgb(236, 192, 92);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<VMu670Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VMu670Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("V-Mu 670").with_resize_hint(hint),
        VMu670Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            needles: [Needle::vu(), Needle::vu()],
            held: [0.0; 2],
            last_frame: Instant::now(),
        },
    )
}

pub struct VMu670Editor {
    params: Arc<VMu670Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    needles: [Needle; 2],
    held: [f32; 2],
    last_frame: Instant,
}

impl NiceEguiApp for VMu670Editor {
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
        let mut moving = false;
        for c in 0..2 {
            let gr = self.shared.gain_reduction[c].swap(0.0, Ordering::Relaxed);
            self.held[c] = gr.max(self.held[c] - 30.0 * dt);
            let target = vu_position(-self.held[c].min(20.0));
            let before = self.needles[c].position();
            let pos = self.needles[c].update(target, dt);
            moving |= (pos - before).abs() > 1e-4 || (pos - target).abs() > 1e-3;
        }
        let params = self.params.clone();
        ResizableWindow::new("v_mu_670").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

impl VMu670Editor {
    fn meter(&self, painter: &egui::Painter, panel: &Panel, y: f32, channel: usize) {
        let bezel = panel.rect(140.0, y, 230.0, 190.0);
        painter.rect_filled(bezel, CornerRadius::same((14.0 * panel.scale) as u8), Color32::from_gray(14));
        painter.rect_stroke(bezel, CornerRadius::same((14.0 * panel.scale) as u8), Stroke::new(2.0 * panel.scale, Color32::from_white_alpha(20)), StrokeKind::Inside);
        let face = VuMeter { legend: "GR", face: Color32::from_rgb(226, 206, 160), ..VuMeter::default() };
        face.paint(painter, panel.rect(158.0, y + 16.0, 194.0, 128.0), self.needles[channel].position());
        panel.screw(painter, 255.0, y + 168.0, 8.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, y: f32, enabled: bool, side: &str, controls: (&FloatParam, &FloatParam, &IntParam, &FloatParam)) {
        let painter = ui.painter_at(panel.rect);
        let ink = if enabled { FACEPLATE.ink } else { FACEPLATE.ink.gamma_multiply(0.4) };
        let knob = KnobLook::skirted().colors(Color32::from_gray(16), Color32::from_gray(30), GOLD);
        let label = |x: f32, text: &str| {
            panel.text(&painter, x, y - 78.0, Align2::CENTER_CENTER, &format!("{side} {text}"), panel.font(9.0), ink);
        };
        let (input, thr, tc, out) = controls;
        label(480.0, "INPUT GAIN");
        HwKnob::new(input, setter).look(knob.clone()).enabled(enabled).scale(DialScale::ticks(11, ink).labels(&["20", "15", "10", "5", "0"])).show(ui, panel.square(480.0, y, 112.0));
        label(630.0, "THRESHOLD");
        HwKnob::new(thr, setter).look(knob.clone()).enabled(enabled).scale(DialScale::ticks(11, ink).labels(&["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"])).show(ui, panel.square(630.0, y, 112.0));
        label(770.0, "TIME CONSTANT");
        HwKnob::new(tc, setter)
            .look(KnobLook::chicken_head().colors(Color32::from_gray(14), Color32::from_gray(24), GOLD))
            .enabled(enabled)
            .sweep(std::f32::consts::PI)
            .scale(DialScale::ticks(0, ink).step_labels())
            .show(ui, panel.square(770.0, y, 84.0));
        label(910.0, "OUTPUT GAIN");
        HwKnob::new(out, setter).look(knob).enabled(enabled).scale(DialScale::ticks(13, ink).labels(&["-18", "0", "+18"])).show(ui, panel.square(910.0, y, 112.0));
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VMu670Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 5.0);
        panel.series_badge(&painter, 600.0, 20.0, &crate::SERIES, 9.0, GOLD);

        // Power and mains
        panel.label(&painter, 70.0, 96.0, "ON", 9.0, GOLD);
        Toggle::new(&p.on, setter).show(ui, panel.square(70.0, 132.0, 52.0));
        led(&painter, panel.pos(70.0, 230.0), panel.len(10.0), Color32::from_rgb(255, 200, 70), if p.on.value() { 1.0 } else { 0.15 });
        panel.label(&painter, 70.0, 318.0, "OFF", 8.0, ink);
        Toggle::new(&p.mains, setter).show(ui, panel.square(70.0, 360.0, 52.0));
        panel.label(&painter, 110.0, 340.0, "60Hz", 8.0, GOLD);
        panel.label(&painter, 70.0, 402.0, "50Hz", 8.0, ink);
        panel.label(&painter, 70.0, 420.0, "MAINS", 8.0, ink);

        // Meters
        self.meter(&painter, panel, 50.0, 0);
        self.meter(&painter, panel, 290.0, 1);

        // Controls: the upper row is left (or lateral), the lower right (or vertical)
        let link = p.link.value();
        let (upper, lower) = match link {
            Link::LatVert => ("LAT", "VERT"),
            _ => ("LEFT", "RIGHT"),
        };
        self.row(ui, panel, setter, 150.0, true, upper, (&p.input_l, &p.threshold_l, &p.time_l, &p.output_l));
        self.row(ui, panel, setter, 390.0, link != Link::Linked, lower, (&p.input_r, &p.threshold_r, &p.time_r, &p.output_r));

        // Link selector between the rows
        panel.text(&painter, 704.0, 268.0, Align2::RIGHT_CENTER, "LEFT/RIGHT", panel.font(8.0), ink);
        panel.label(&painter, 770.0, 232.0, "LINKED", 8.0, ink);
        panel.text(&painter, 836.0, 268.0, Align2::LEFT_CENTER, "LAT/VERT", panel.font(8.0), ink);
        HwKnob::new(&p.link, setter)
            .look(KnobLook::chicken_head().colors(Color32::from_gray(14), Color32::from_gray(24), GOLD))
            .sweep(std::f32::consts::FRAC_PI_2 * 1.6)
            .show(ui, panel.square(770.0, 270.0, 64.0));

        // Name plate
        panel.text(&painter, 470.0, 490.0, Align2::LEFT_CENTER, "V-MU 670", panel.font(26.0), FACEPLATE.accent);
        panel.text(&painter, 600.0, 494.0, Align2::LEFT_CENTER, "VARIABLE-MU TUBE LIMITER", panel.font(9.0), ink);
    }
}
