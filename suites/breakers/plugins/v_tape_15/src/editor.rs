//! The V-Tape 15 front panel: a silver tape machine deck.

use crate::params::{MeterSource, VTape15Params};
use crate::Shared;
use breakers_kit::classic::{MeterMode, VuState};
use breakers_kit::controls::DialScale;
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, Toggle, VuMeter};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Response, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(900.0, 370.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(176, 178, 176), ink: Color32::from_rgb(34, 34, 36), accent: Color32::from_rgb(150, 38, 30), finish: Finish::Brushed, corner: 6.0 };
const LAMP: Color32 = Color32::from_rgb(236, 226, 150);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<VTape15Params>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VTape15Editor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    let record = params.record.value();
    let playback = params.playback.value();
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("V-Tape 15").with_resize_hint(hint),
        VTape15Editor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            vu: VuState::new(-18.0),
            last_levels: (record, playback),
            last_frame: Instant::now(),
        },
    )
}

pub struct VTape15Editor {
    params: Arc<VTape15Params>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    vu: VuState,
    /// Record and playback levels last frame (for Link I/O).
    last_levels: (f32, f32),
    last_frame: Instant,
}

impl NiceEguiApp for VTape15Editor {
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
        self.vu.set_reference(params.vu_cal.value());
        let mode = match params.meter.value() {
            MeterSource::Input => MeterMode::Input,
            MeterSource::Output => MeterMode::Output,
        };
        let moving = self.vu.update(mode, &self.shared.meter, dt);

        ResizableWindow::new("v_tape_15").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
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

/// An engraved ring around a control group, with its title along the top.
fn ring(panel: &Panel, painter: &egui::Painter, cx: f32, cy: f32, r: f32, title: &str, ink: Color32) {
    painter.circle_stroke(panel.pos(cx, cy), panel.len(r), Stroke::new(panel.len(1.2), Color32::from_black_alpha(90)));
    painter.circle_stroke(panel.pos(cx, cy) + vec2(0.0, panel.len(1.0)), panel.len(r), Stroke::new(panel.len(0.8), Color32::from_white_alpha(70)));
    panel.label(painter, cx, cy - r + 10.0, title, 8.0, ink);
}

impl VTape15Editor {
    /// Link I/O: a change of one level moves the other the opposite way (GUI changes only).
    fn link(&mut self, setter: &ParamSetter, p: &VTape15Params, record: &Response, playback: &Response) {
        let (rec, play) = (p.record.value(), p.playback.value());
        let touched = |r: &Response| r.dragged() || r.hovered() || r.has_focus();
        if p.link.value() {
            let d_rec = rec - self.last_levels.0;
            let d_play = play - self.last_levels.1;
            if d_rec.abs() > 1e-4 && touched(record) {
                let v = (play - d_rec).clamp(-18.0, 18.0);
                setter.begin_set_parameter(&p.playback);
                setter.set_parameter(&p.playback, v);
                setter.end_set_parameter(&p.playback);
            } else if d_play.abs() > 1e-4 && touched(playback) {
                let v = (rec - d_play).clamp(-18.0, 18.0);
                setter.begin_set_parameter(&p.record);
                setter.set_parameter(&p.record, v);
                setter.end_set_parameter(&p.record);
            }
        }
        self.last_levels = (p.record.value(), p.playback.value());
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &VTape15Params) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 4.5);
        panel.series_badge(&painter, 450.0, 18.0, &crate::SERIES, 9.0, ink);
        panel.line(&painter, (20.0, 210.0), (880.0, 210.0), 1.0, Color32::from_black_alpha(70));

        // Transport switches
        ring(panel, &painter, 72.0, 96.0, 44.0, "SPEED", ink);
        panel.text(&painter, 40.0, 100.0, Align2::CENTER_CENTER, "7.5", panel.font(8.0), ink);
        Toggle::new(&p.speed, setter).horizontal().show(ui, panel.square(72.0, 100.0, 40.0));
        panel.text(&painter, 104.0, 100.0, Align2::CENTER_CENTER, "15", panel.font(8.0), ink);
        panel.label(&painter, 72.0, 128.0, "IPS", 8.0, ink);
        ring(panel, &painter, 176.0, 96.0, 44.0, "MONITOR", ink);
        LampButton::new(&p.monitor, setter).lamp(LAMP).text("INPUT").show(ui, panel.square(176.0, 100.0, 40.0));
        panel.label(&painter, 176.0, 132.0, "REPRO", 8.0, ink);
        ring(panel, &painter, 280.0, 96.0, 44.0, "BIAS", ink);
        panel.text(&painter, 246.0, 100.0, Align2::CENTER_CENTER, "NOM", panel.font(7.0), ink);
        Toggle::new(&p.bias, setter).horizontal().show(ui, panel.square(280.0, 100.0, 40.0));
        panel.text(&painter, 314.0, 100.0, Align2::CENTER_CENTER, "OVER", panel.font(7.0), ink);
        panel.text(&painter, 40.0, 172.0, Align2::LEFT_CENTER, "V-TAPE 15", panel.font(26.0), ink);
        panel.text(&painter, 42.0, 194.0, Align2::LEFT_CENTER, "TUBE TAPE MACHINE", panel.font(8.0), FACEPLATE.accent);

        // Meter with its source switch and calibration screw
        let bezel = panel.rect(350.0, 36.0, 200.0, 150.0);
        painter.rect_filled(bezel, CornerRadius::same((10.0 * panel.scale) as u8), Color32::from_gray(26));
        painter.rect_stroke(bezel, CornerRadius::same((10.0 * panel.scale) as u8), Stroke::new(2.0 * panel.scale, Color32::from_black_alpha(160)), StrokeKind::Inside);
        VuMeter::default().paint(&painter, panel.rect(362.0, 48.0, 176.0, 104.0), self.vu.position());
        panel.text(&painter, 404.0, 170.0, Align2::RIGHT_CENTER, "IN", panel.font(7.0), Color32::from_gray(200));
        Toggle::new(&p.meter, setter).horizontal().show(ui, panel.square(420.0, 170.0, 26.0));
        panel.text(&painter, 436.0, 170.0, Align2::LEFT_CENTER, "OUT", panel.font(7.0), Color32::from_gray(200));
        HwKnob::new(&p.vu_cal, setter).look(KnobLook::knurled().colors(Color32::from_gray(150), Color32::from_gray(180), Color32::from_gray(40))).show(ui, panel.square(500.0, 170.0, 18.0)).on_hover_text("Meter calibration: the level shown as 0 VU");

        // Delay section
        let small = KnobLook::skirted().colors(Color32::from_gray(26), Color32::from_gray(60), Color32::WHITE);
        ring(panel, &painter, 620.0, 100.0, 50.0, "DELAY TIME", ink);
        HwKnob::new(&p.delay_time, setter).look(small.clone()).scale(DialScale::ticks(11, ink).labels(&["1", "500"])).show(ui, panel.square(620.0, 104.0, 62.0));
        ring(panel, &painter, 732.0, 100.0, 50.0, "DELAY LEVEL", ink);
        HwKnob::new(&p.delay_level, setter).look(small.clone()).scale(DialScale::ticks(11, ink).labels(&["OFF", "100"])).show(ui, panel.square(732.0, 104.0, 62.0));
        LampButton::new(&p.delay_type, setter).lamp(LAMP).text("FB").round().show(ui, panel.square(732.0, 168.0, 22.0)).on_hover_text("Slap (off) or Feedback (lit)");
        panel.text(&painter, 746.0, 168.0, Align2::LEFT_CENTER, "SLAP / FB", panel.font(7.0), ink);
        ring(panel, &painter, 844.0, 100.0, 46.0, "LOWPASS", ink);
        HwKnob::new(&p.lowpass, setter).look(small.clone()).scale(DialScale::ticks(11, ink).labels(&["0.2", "16K"])).show(ui, panel.square(844.0, 104.0, 56.0));

        // Levels, flux, wow and flutter, noise
        let big = KnobLook::skirted().colors(Color32::from_gray(20), Color32::from_gray(48), Color32::WHITE);
        let levels: &[&str] = &["-18", "-12", "-6", "0", "+6", "+12", "+18"];
        let rec = HwKnob::new(&p.record, setter).look(big.clone()).scale(DialScale::ticks(13, ink).labels(levels)).show(ui, panel.square(96.0, 286.0, 100.0));
        panel.label(&painter, 96.0, 352.0, "RECORD LEVEL", 9.0, ink);
        LampButton::new(&p.link, setter).lamp(LAMP).text("LINK").show(ui, panel.rect(166.0, 276.0, 40.0, 20.0)).on_hover_text("Link I/O: record and playback move in opposite directions");
        let play = HwKnob::new(&p.playback, setter).look(big.clone()).scale(DialScale::ticks(13, ink).labels(levels)).show(ui, panel.square(276.0, 286.0, 100.0));
        panel.label(&painter, 276.0, 352.0, "PLAYBACK LEVEL", 9.0, ink);
        self.link(setter, p, &rec, &play);
        HwKnob::new(&p.flux, setter).look(small).scale(DialScale::ticks(9, ink).labels(&["150", "1020"])).show(ui, panel.square(440.0, 286.0, 80.0));
        panel.label(&painter, 440.0, 352.0, "FLUX (nWb/m)", 9.0, ink);
        HwKnob::new(&p.wow_flutter, setter).look(big.clone()).scale(DialScale::ticks(11, ink).labels(&["0", "50", "100"])).show(ui, panel.square(610.0, 286.0, 100.0));
        panel.label(&painter, 610.0, 352.0, "WOW & FLUTTER", 9.0, ink);
        HwKnob::new(&p.noise, setter).look(big).scale(DialScale::ticks(11, ink).labels(&["OFF", "-20", "0"])).show(ui, panel.square(790.0, 286.0, 100.0));
        panel.label(&painter, 790.0, 352.0, "NOISE", 9.0, ink);
    }
}
