//! The C-Opto 2A front panel: a silver broadcast-style unit.

use crate::params::COpto2AParams;
use crate::Shared;
use breakers_kit::classic::VuState;
use breakers_kit::controls::DialScale;
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, Toggle, VuMeter};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(900.0, 330.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(198, 200, 198), ink: Color32::from_rgb(38, 38, 40), accent: Color32::from_rgb(186, 36, 28), finish: Finish::Brushed, corner: 6.0 };
const STRIP: Faceplate = Faceplate { base: Color32::from_rgb(70, 72, 74), ink: Color32::from_rgb(226, 226, 222), accent: Color32::from_rgb(186, 36, 28), finish: Finish::Satin, corner: 0.0 };
const LAMP: Color32 = Color32::from_rgb(240, 214, 120);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<COpto2AParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<COpto2AEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("C-Opto 2A").with_resize_hint(hint),
        COpto2AEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            vu: VuState::new(breakers_dsp::REFERENCE_DBFS),
            last_frame: Instant::now(),
        },
    )
}

pub struct COpto2AEditor {
    params: Arc<COpto2AParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    vu: VuState,
    last_frame: Instant,
}

impl NiceEguiApp for COpto2AEditor {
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
        let params = self.params.clone();
        let moving = self.vu.update(params.meter.value(), &self.shared.meter, dt);

        ResizableWindow::new("c_opto_2a").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

impl COpto2AEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &COpto2AParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        let red = FACEPLATE.accent;
        FACEPLATE.paint(&painter, panel);
        STRIP.paint_area(&painter, panel, Rect::from_min_size(pos2(0.0, 262.0), vec2(900.0, 68.0)));
        panel.screws(&painter, 12.0, 4.5);
        panel.series_badge(&painter, 450.0, 20.0, &crate::SERIES, 9.0, ink);

        // Maker's plate and the compress/limit switch
        panel.label(&painter, 88.0, 62.0, "BREAKERS", 12.0, red);
        panel.label(&painter, 88.0, 78.0, "AUDIO", 12.0, red);
        panel.label(&painter, 88.0, 130.0, "COMPRESS", 9.0, red);
        Toggle::new(&p.mode, setter).inverted().show(ui, panel.square(88.0, 170.0, 54.0));
        panel.label(&painter, 88.0, 210.0, "LIMIT", 9.0, ink);

        // Gain and peak reduction
        let knob = KnobLook::skirted().colors(Color32::from_gray(28), Color32::from_gray(150), Color32::WHITE);
        let numbers: &[&str] = &["0", "10", "20", "30", "40", "50", "60", "70", "80", "90", "100"];
        HwKnob::new(&p.gain, setter).look(knob.clone()).scale(DialScale::ticks(21, ink).labels(numbers)).show(ui, panel.square(236.0, 140.0, 150.0));
        panel.label(&painter, 236.0, 236.0, "GAIN", 10.0, ink);
        HwKnob::new(&p.peak_reduction, setter).look(knob).scale(DialScale::ticks(21, ink).labels(numbers)).show(ui, panel.square(664.0, 140.0, 150.0));
        panel.label(&painter, 664.0, 236.0, "PEAK REDUCTION", 10.0, ink);

        // Meter
        let bezel = panel.rect(346.0, 44.0, 208.0, 150.0);
        painter.rect_filled(bezel, CornerRadius::same((8.0 * panel.scale) as u8), Color32::from_gray(30));
        painter.rect_stroke(bezel, CornerRadius::same((8.0 * panel.scale) as u8), Stroke::new(2.0 * panel.scale, Color32::from_black_alpha(160)), StrokeKind::Inside);
        VuMeter::default().paint(&painter, panel.rect(360.0, 58.0, 180.0, 122.0), self.vu.position());
        panel.label(&painter, 450.0, 228.0, "C-OPTO 2A", 28.0, ink);

        // VU display selector
        panel.label(&painter, 812.0, 84.0, "VU DISPLAY", 9.0, ink);
        HwKnob::new(&p.meter, setter)
            .look(KnobLook::chicken_head().colors(Color32::from_gray(26), Color32::from_gray(34), Color32::from_gray(230)))
            .sweep(std::f32::consts::FRAC_PI_2 * 1.2)
            .scale(DialScale::ticks(0, ink).labels(&["INPUT", "GR", "OUTPUT"]))
            .show(ui, panel.square(812.0, 150.0, 80.0));

        // Analog and HiFreq in the lower strip
        let strip_ink = STRIP.ink;
        panel.text(&painter, 300.0, 296.0, Align2::RIGHT_CENTER, "ANALOG", panel.font(10.0), strip_ink);
        for (i, text) in ["50HZ", "60HZ", "OFF"].iter().enumerate() {
            LampButton::new(&p.analog, setter).lamp(LAMP).text(text).selects(i).show(ui, panel.rect(310.0 + i as f32 * 52.0, 286.0, 48.0, 20.0));
        }
        panel.text(&painter, 560.0, 296.0, Align2::RIGHT_CENTER, "HIFREQ", panel.font(10.0), strip_ink);
        HwKnob::new(&p.hi_freq, setter).look(KnobLook::knurled()).show(ui, panel.square(592.0, 296.0, 40.0));
        panel.text(&painter, 620.0, 296.0, Align2::LEFT_CENTER, "[FLAT]", panel.font(9.0), strip_ink);
    }
}
