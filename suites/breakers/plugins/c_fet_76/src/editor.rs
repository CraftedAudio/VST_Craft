//! The C-FET 76 front panel. The faceplate follows the Revision switch: silver with a blue
//! stripe for the early revision, black for the low-noise one.

use crate::params::{CFET76Params, Revision};
use crate::Shared;
use breakers_kit::classic::VuState;
use breakers_kit::controls::DialScale;
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, VuMeter};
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

const DESIGN: egui::Vec2 = vec2(860.0, 330.0);
const TOOLBAR: f32 = 30.0;

const BLACKY: Faceplate = Faceplate { base: Color32::from_rgb(26, 26, 28), ink: Color32::from_rgb(232, 232, 228), accent: Color32::from_rgb(110, 160, 235), finish: Finish::Brushed, corner: 6.0 };
const BLUEY: Faceplate = Faceplate { base: Color32::from_rgb(196, 198, 200), ink: Color32::from_rgb(30, 32, 36), accent: Color32::from_rgb(40, 96, 190), finish: Finish::Brushed, corner: 6.0 };
const STRIP: Faceplate = Faceplate { base: Color32::from_rgb(58, 60, 64), ink: Color32::from_rgb(230, 230, 226), accent: Color32::from_rgb(110, 160, 235), finish: Finish::Satin, corner: 0.0 };
const WHITE_LAMP: Color32 = Color32::from_rgb(236, 236, 228);
const RED_LAMP: Color32 = Color32::from_rgb(230, 60, 46);
const YELLOW_LAMP: Color32 = Color32::from_rgb(240, 214, 120);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<CFET76Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<CFET76Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("C-FET 76").with_resize_hint(hint),
        CFET76Editor {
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

pub struct CFET76Editor {
    params: Arc<CFET76Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    vu: VuState,
    last_frame: Instant,
}

impl NiceEguiApp for CFET76Editor {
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

        ResizableWindow::new("c_fet_76").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

impl CFET76Editor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &CFET76Params) {
        let painter = ui.painter_at(panel.rect);
        let early = p.revision.value() == Revision::Bluey;
        let face = if early { BLUEY } else { BLACKY };
        let ink = face.ink;
        face.paint(&painter, panel);
        if early {
            // The blue stripe across the upper panel
            painter.rect_filled(panel.rect(0.0, 34.0, 860.0, 10.0), 0.0, face.accent);
        }
        STRIP.paint_area(&painter, panel, Rect::from_min_size(pos2(0.0, 262.0), vec2(860.0, 68.0)));
        panel.screws(&painter, 12.0, 4.5);
        panel.series_badge(&painter, 430.0, 20.0, &crate::SERIES, 9.0, if early { ink } else { face.accent });

        // Input and output
        let big = if early {
            KnobLook::skirted().colors(Color32::from_gray(24), Color32::from_gray(40), Color32::WHITE)
        } else {
            KnobLook::skirted().colors(Color32::from_gray(14), Color32::from_gray(44), Color32::WHITE)
        };
        let level_labels: &[&str] = &["OFF", "48", "36", "24", "12", "0"];
        HwKnob::new(&p.input, setter).look(big.clone()).scale(DialScale::ticks(13, ink).labels(level_labels)).show(ui, panel.square(116.0, 140.0, 140.0));
        panel.label(&painter, 116.0, 236.0, "INPUT", 11.0, ink);
        HwKnob::new(&p.output, setter).look(big).scale(DialScale::ticks(13, ink).labels(level_labels)).show(ui, panel.square(294.0, 140.0, 140.0));
        panel.label(&painter, 294.0, 236.0, "OUTPUT", 11.0, ink);

        // Attack and release (1 slow .. 7 fast)
        let small = KnobLook::skirted().colors(Color32::from_gray(20), Color32::from_gray(46), Color32::WHITE);
        let speeds: &[&str] = &["1", "", "3", "", "5", "", "7"];
        panel.label(&painter, 432.0, 50.0, "ATTACK", 9.0, ink);
        HwKnob::new(&p.attack, setter).look(small.clone()).scale(DialScale::ticks(7, ink).labels(speeds)).show(ui, panel.square(432.0, 98.0, 66.0));
        HwKnob::new(&p.release, setter).look(small).scale(DialScale::ticks(7, ink).labels(speeds)).show(ui, panel.square(432.0, 194.0, 66.0));
        panel.label(&painter, 432.0, 242.0, "RELEASE", 9.0, ink);

        // Ratio buttons, top to bottom: 20, 12, 8, 4, All
        panel.label(&painter, 532.0, 50.0, "RATIO", 9.0, ink);
        for (row, (index, text)) in [(3, "20"), (2, "12"), (1, "8"), (0, "4"), (4, "ALL")].into_iter().enumerate() {
            LampButton::new(&p.ratio, setter).lamp(WHITE_LAMP).text(text).selects(index).show(ui, panel.rect(512.0, 62.0 + row as f32 * 34.0, 40.0, 28.0));
        }

        // Meter
        let bezel = panel.rect(574.0, 50.0, 200.0, 142.0);
        painter.rect_filled(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Color32::from_gray(16));
        painter.rect_stroke(bezel, CornerRadius::same((6.0 * panel.scale) as u8), Stroke::new(2.0 * panel.scale, Color32::from_black_alpha(160)), StrokeKind::Inside);
        VuMeter::default().paint(&painter, panel.rect(586.0, 62.0, 176.0, 118.0), self.vu.position());
        panel.label(&painter, 674.0, 226.0, "C-FET 76", 28.0, ink);

        // Meter selection and comp off
        panel.label(&painter, 812.0, 50.0, "METER", 9.0, ink);
        for (row, (index, text)) in [(1, "GR"), (0, "IN"), (2, "OUT")].into_iter().enumerate() {
            LampButton::new(&p.meter, setter).lamp(WHITE_LAMP).text(text).selects(index).show(ui, panel.rect(792.0, 62.0 + row as f32 * 34.0, 40.0, 28.0));
        }
        LampButton::new(&p.comp_off, setter).lamp(RED_LAMP).text("COMP OFF").show(ui, panel.rect(788.0, 170.0, 48.0, 36.0));

        // Analog and revision in the lower strip
        let strip_ink = STRIP.ink;
        panel.text(&painter, 250.0, 296.0, Align2::RIGHT_CENTER, "ANALOG", panel.font(10.0), strip_ink);
        for (i, text) in ["50HZ", "60HZ", "OFF"].iter().enumerate() {
            LampButton::new(&p.analog, setter).lamp(YELLOW_LAMP).text(text).selects(i).show(ui, panel.rect(260.0 + i as f32 * 52.0, 286.0, 48.0, 20.0));
        }
        panel.text(&painter, 530.0, 296.0, Align2::RIGHT_CENTER, "REVISION", panel.font(10.0), strip_ink);
        for (i, text) in ["BLUEY", "BLACKY"].iter().enumerate() {
            LampButton::new(&p.revision, setter).lamp(YELLOW_LAMP).text(text).selects(i).show(ui, panel.rect(540.0 + i as f32 * 64.0, 286.0, 60.0, 20.0));
        }
    }
}
