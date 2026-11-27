//! The V-PEQ 1A front panel: a cream rack equalizer.

use crate::params::VPEQ1AParams;
use crate::Shared;
use breakers_kit::controls::{db48_position, led, DialScale, Needle, VuScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, Panel, Toggle, VuMeter};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(960.0, 310.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(214, 205, 182), ink: Color32::from_rgb(92, 30, 26), accent: Color32::from_rgb(40, 40, 40), finish: Finish::Satin, corner: 6.0 };

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<VPEQ1AParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VPEQ1AEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("V-PEQ 1A").with_resize_hint(hint),
        VPEQ1AEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            needle: Needle::vu(),
            level: -150.0,
            clip: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct VPEQ1AEditor {
    params: Arc<VPEQ1AParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    needle: Needle,
    level: f32,
    clip: f32,
    last_frame: Instant,
}

impl NiceEguiApp for VPEQ1AEditor {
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
        let peak = self.shared.output_peak.swap(0.0, Ordering::Relaxed);
        if peak > 1.0 {
            self.clip = 1.5;
        }
        self.clip = (self.clip - dt).max(0.0);
        self.level = (20.0 * (peak + 1e-9).log10()).max(self.level - 20.0 * dt);
        let target = db48_position(-self.level);
        let before = self.needle.position();
        let pos = self.needle.update(target, dt);
        let moving = (pos - before).abs() > 1e-4 || (pos - target).abs() > 1e-3 || self.clip > 0.0;

        let params = self.params.clone();
        ResizableWindow::new("v_peq_1a").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

impl VPEQ1AEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VPEQ1AParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        for (x, y) in [(18.0, 80.0), (18.0, 230.0), (942.0, 80.0), (942.0, 230.0)] {
            panel.screw(&painter, x, y, 5.0);
        }
        panel.series_badge(&painter, 480.0, 18.0, &crate::SERIES, 9.0, ink);

        // Name plate
        panel.text(&painter, 44.0, 84.0, Align2::LEFT_CENTER, "V-PEQ 1A", panel.font(20.0), ink);
        panel.text(&painter, 45.0, 106.0, Align2::LEFT_CENTER, "PROGRAM EQUALIZER", panel.font(8.0), ink);
        panel.text(&painter, 45.0, 120.0, Align2::LEFT_CENTER, "BREAKERS AUDIO", panel.font(8.0), ink);

        let knob = KnobLook::skirted().colors(Color32::from_gray(18), Color32::from_gray(34), Color32::from_gray(235));
        let selector = KnobLook::chicken_head().colors(Color32::from_gray(16), Color32::from_gray(26), Color32::from_gray(235));
        let tens: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];

        // Low frequency section
        panel.label(&painter, 260.0, 46.0, "BOOST", 9.0, ink);
        HwKnob::new(&p.low_boost, setter).look(knob.clone()).scale(DialScale::ticks(11, ink).labels(tens)).show(ui, panel.square(260.0, 112.0, 96.0));
        panel.label(&painter, 380.0, 46.0, "ATTEN", 9.0, ink);
        HwKnob::new(&p.low_atten, setter).look(knob.clone()).scale(DialScale::ticks(11, ink).labels(tens)).show(ui, panel.square(380.0, 112.0, 96.0));
        panel.label(&painter, 260.0, 206.0, "CPS", 8.0, ink);
        HwKnob::new(&p.low_freq, setter).look(selector.clone()).sweep(std::f32::consts::FRAC_PI_2 * 1.4).scale(DialScale::ticks(0, ink).step_labels()).show(ui, panel.square(260.0, 248.0, 64.0));
        panel.label(&painter, 260.0, 296.0, "LOW FREQUENCY", 8.0, ink);

        // High boost
        panel.label(&painter, 530.0, 46.0, "BOOST", 9.0, ink);
        HwKnob::new(&p.high_boost, setter).look(knob.clone()).scale(DialScale::ticks(11, ink).labels(tens)).show(ui, panel.square(530.0, 112.0, 96.0));
        HwKnob::new(&p.bandwidth, setter).look(knob.clone()).scale(DialScale::ticks(11, ink).labels(&["SHARP", "BROAD"])).show(ui, panel.square(400.0, 250.0, 80.0));
        panel.label(&painter, 400.0, 296.0, "BANDWIDTH", 8.0, ink);
        panel.label(&painter, 540.0, 206.0, "KCS", 8.0, ink);
        HwKnob::new(&p.high_freq, setter).look(selector.clone()).sweep(std::f32::consts::PI * 1.2).scale(DialScale::ticks(0, ink).step_labels()).show(ui, panel.square(540.0, 248.0, 64.0));
        panel.label(&painter, 540.0, 296.0, "HIGH FREQUENCY", 8.0, ink);

        // High attenuation
        panel.label(&painter, 650.0, 46.0, "ATTEN", 9.0, ink);
        HwKnob::new(&p.high_atten, setter).look(knob.clone()).scale(DialScale::ticks(11, ink).labels(tens)).show(ui, panel.square(650.0, 112.0, 96.0));
        panel.label(&painter, 752.0, 46.0, "ATTEN SEL", 9.0, ink);
        HwKnob::new(&p.atten_sel, setter).look(selector).sweep(std::f32::consts::FRAC_PI_2 * 1.2).scale(DialScale::ticks(0, ink).step_labels()).show(ui, panel.square(752.0, 112.0, 60.0));

        // In switch and lamp, mains
        panel.label(&painter, 70.0, 186.0, "IN", 9.0, ink);
        Toggle::new(&p.eq_in, setter).show(ui, panel.square(70.0, 228.0, 50.0));
        led(&painter, panel.pos(130.0, 228.0), panel.len(8.0), Color32::from_rgb(230, 40, 30), if p.eq_in.value() { 1.0 } else { 0.0 });
        panel.text(&painter, 678.0, 228.0, Align2::RIGHT_CENTER, "50Hz", panel.font(8.0), ink);
        Toggle::new(&p.mains, setter).horizontal().show(ui, panel.square(706.0, 228.0, 44.0));
        panel.text(&painter, 734.0, 228.0, Align2::LEFT_CENTER, "OFF", panel.font(8.0), ink);
        panel.label(&painter, 706.0, 204.0, "60Hz", 8.0, ink);
        panel.label(&painter, 706.0, 262.0, "MAINS", 8.0, ink);

        // Output meter with clip lamp, and gain
        let bezel = panel.rect(806.0, 36.0, 132.0, 110.0);
        painter.rect_filled(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Color32::from_gray(22));
        painter.rect_stroke(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Stroke::new(2.0 * panel.scale, Color32::from_black_alpha(160)), StrokeKind::Inside);
        VuMeter { scale: VuScale::Db48, legend: "dBFS", ..VuMeter::default() }.paint(&painter, panel.rect(816.0, 46.0, 112.0, 82.0), self.needle.position());
        let lamp = panel.pos(922.0, 136.0);
        if ui.allocate_rect(Rect::from_center_size(lamp, vec2(14.0, 14.0) * panel.scale), Sense::click()).on_hover_text("Clip: lights when the output goes over 0 dBFS").clicked() {
            self.clip = 0.0;
        }
        led(&painter, lamp, panel.len(4.0), Color32::from_rgb(255, 50, 40), if self.clip > 0.0 { 1.0 } else { 0.0 });
        HwKnob::new(&p.gain, setter).look(knob).scale(DialScale::ticks(13, ink).labels(&["-18", "-12", "-6", "0", "+6", "+12", "+18"])).show(ui, panel.square(872.0, 236.0, 84.0));
        panel.label(&painter, 872.0, 296.0, "GAIN", 8.0, ink);
    }
}
