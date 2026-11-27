//! The C-Opto 3A front panel: a dark solid-state unit with chicken-head knobs and toggles.

use crate::params::COpto3AParams;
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

const DESIGN: egui::Vec2 = vec2(820.0, 340.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(42, 43, 46), ink: Color32::from_rgb(224, 224, 218), accent: Color32::from_rgb(242, 152, 40), finish: Finish::Brushed, corner: 6.0 };
const STRIP: Faceplate = Faceplate { base: Color32::from_rgb(92, 94, 98), ink: Color32::from_rgb(236, 236, 232), accent: Color32::from_rgb(242, 152, 40), finish: Finish::Satin, corner: 0.0 };
const LAMP: Color32 = Color32::from_rgb(240, 214, 120);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<COpto3AParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<COpto3AEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("C-Opto 3A").with_resize_hint(hint),
        COpto3AEditor {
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

pub struct COpto3AEditor {
    params: Arc<COpto3AParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    vu: VuState,
    last_frame: Instant,
}

impl NiceEguiApp for COpto3AEditor {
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

        ResizableWindow::new("c_opto_3a").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

impl COpto3AEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &COpto3AParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        let orange = FACEPLATE.accent;
        FACEPLATE.paint(&painter, panel);
        STRIP.paint_area(&painter, panel, Rect::from_min_size(pos2(0.0, 282.0), vec2(820.0, 58.0)));
        panel.screws(&painter, 12.0, 4.5);
        panel.series_badge(&painter, 410.0, 20.0, &crate::SERIES, 9.0, orange);

        // Gain and peak reduction: big chicken heads with 0-10 scales
        let knob = KnobLook::chicken_head().colors(Color32::from_gray(16), Color32::from_gray(26), Color32::from_gray(240));
        let numbers: &[&str] = &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
        panel.label(&painter, 120.0, 50.0, "GAIN", 11.0, ink);
        HwKnob::new(&p.gain, setter).look(knob.clone()).scale(DialScale::ticks(11, ink).labels(numbers)).show(ui, panel.square(120.0, 140.0, 140.0));
        panel.label(&painter, 700.0, 42.0, "PEAK", 11.0, ink);
        panel.label(&painter, 700.0, 56.0, "REDUCTION", 11.0, ink);
        HwKnob::new(&p.peak_reduction, setter).look(knob).scale(DialScale::ticks(11, ink).labels(numbers)).show(ui, panel.square(700.0, 140.0, 140.0));

        // Meter
        let bezel = panel.rect(296.0, 44.0, 228.0, 156.0);
        painter.rect_filled(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Color32::from_gray(18));
        painter.rect_stroke(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Stroke::new(2.0 * panel.scale, Color32::from_black_alpha(160)), StrokeKind::Inside);
        VuMeter::default().paint(&painter, panel.rect(310.0, 58.0, 200.0, 128.0), self.vu.position());
        panel.label(&painter, 410.0, 240.0, "C-OPTO 3A", 30.0, ink);

        // VU display: a three-way toggle
        panel.label(&painter, 140.0, 224.0, "VU DISPLAY", 9.0, ink);
        panel.text(&painter, 104.0, 252.0, Align2::RIGHT_CENTER, "IN", panel.font(9.0), ink);
        Toggle::new(&p.meter, setter).horizontal().show(ui, panel.square(140.0, 252.0, 46.0));
        panel.text(&painter, 176.0, 252.0, Align2::LEFT_CENTER, "OUT", panel.font(9.0), ink);
        panel.label(&painter, 140.0, 274.0, "GR", 9.0, orange);

        // Compress / limit toggle
        panel.text(&painter, 656.0, 252.0, Align2::RIGHT_CENTER, "COMP", panel.font(10.0), orange);
        Toggle::new(&p.mode, setter).horizontal().show(ui, panel.square(690.0, 252.0, 46.0));
        panel.text(&painter, 724.0, 252.0, Align2::LEFT_CENTER, "LIMITER", panel.font(10.0), ink);

        // Analog and HiFreq in the lower strip
        let strip_ink = STRIP.ink;
        panel.text(&painter, 270.0, 311.0, Align2::RIGHT_CENTER, "ANALOG", panel.font(10.0), strip_ink);
        for (i, text) in ["50HZ", "60HZ", "OFF"].iter().enumerate() {
            LampButton::new(&p.analog, setter).lamp(LAMP).text(text).selects(i).show(ui, panel.rect(280.0 + i as f32 * 52.0, 301.0, 48.0, 20.0));
        }
        panel.text(&painter, 520.0, 311.0, Align2::RIGHT_CENTER, "HIFREQ", panel.font(10.0), strip_ink);
        HwKnob::new(&p.hi_freq, setter).look(KnobLook::knurled()).show(ui, panel.square(552.0, 311.0, 40.0));
        panel.text(&painter, 580.0, 311.0, Align2::LEFT_CENTER, "[FLAT]", panel.font(9.0), strip_ink);
    }
}