//! The B-Comp front panel.
//!
//! Laid out in design units (`DESIGN`) and scaled with the window. The toolbar above the
//! panel holds presets, undo/redo and A/B.

use crate::params::{BCompParams, MeterMode, SyncMode};
use crate::Shared;
use breakers_kit::controls::{db48_position, led, DialScale, Needle, SegmentDisplay, SegmentReadout, VuScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel, VuMeter};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(760.0, 440.0);
const TOOLBAR: f32 = 30.0;

const FACEPLATE: Faceplate = Faceplate {
    base: Color32::from_rgb(86, 30, 32),
    ink: Color32::from_rgb(240, 228, 206),
    accent: Color32::from_rgb(234, 186, 92),
    finish: Finish::Satin,
    corner: 8.0,
};
const LAMP: Color32 = Color32::from_rgb(255, 190, 70);
const DISPLAY: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(255, 176, 40), ghost: 0.07, background: Color32::from_rgb(18, 12, 6), digits: 5, slant: 0.06 };

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BCompParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BCompEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Comp").with_resize_hint(hint),
        BCompEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            needle: Needle::vu(),
            levels: [-150.0; 3],
            clip_timer: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct BCompEditor {
    params: Arc<BCompParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    needle: Needle,
    /// Input dBFS, gain reduction dB, output dBFS (held peaks that fall back smoothly).
    levels: [f32; 3],
    clip_timer: f32,
    last_frame: Instant,
}

impl NiceEguiApp for BCompEditor {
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
        let s = &self.shared;
        let input = 20.0 * (s.input_peak.swap(0.0, Ordering::Relaxed) + 1e-9).log10();
        let out_peak = s.output_peak.swap(0.0, Ordering::Relaxed);
        let output = 20.0 * (out_peak + 1e-9).log10();
        let gr = s.gain_reduction.swap(0.0, Ordering::Relaxed);
        if out_peak > 0.999 {
            self.clip_timer = 1.5;
        }
        self.clip_timer = (self.clip_timer - dt).max(0.0);
        // Peaks fall back at 20 dB/s, gain reduction recovers at 40 dB/s; the needle adds its own inertia
        self.levels[0] = input.max(self.levels[0] - 20.0 * dt);
        self.levels[1] = gr.max(self.levels[1] - 40.0 * dt);
        self.levels[2] = output.max(self.levels[2] - 20.0 * dt);

        let params = self.params.clone();
        let mode = params.view.read().map(|v| v.meter).unwrap_or(MeterMode::GainReduction);
        let target = match mode {
            MeterMode::Input => db48_position(-self.levels[0]),
            MeterMode::GainReduction => db48_position(self.levels[1]),
            MeterMode::Output => db48_position(-self.levels[2]),
        };
        self.needle.update(target, dt);

        ResizableWindow::new("b_comp").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let toolbar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, toolbar.max.y), full.max);
            self.toolbar(ui, toolbar, &gui, &params);
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(12));
            self.panel(ui, &panel, &setter, &params, mode);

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
        keep_aspect(ui, DESIGN, TOOLBAR);
        let resting = (self.needle.position() - target).abs() < 1e-3 && self.levels.iter().all(|l| *l < -100.0 || *l <= 0.01);
        if !resting || self.undo.is_pending() || self.clip_timer > 0.0 {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl BCompEditor {
    fn toolbar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &BCompParams) {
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

    /// A lamp button that isn't a parameter (meter selection).
    fn mode_button(ui: &mut Ui, panel: &Panel, area: Rect, text: &str, lit: bool) -> bool {
        let r = panel.rect(area.min.x, area.min.y, area.width(), area.height());
        let response = ui.allocate_rect(r, Sense::click());
        let painter = ui.painter_at(r.expand(4.0));
        let corner = CornerRadius::same((3.0 * panel.scale) as u8);
        painter.rect_filled(r, corner, Color32::from_gray(30));
        let cap = r.shrink(2.0 * panel.scale);
        painter.rect_filled(cap, corner, if lit { LAMP } else { LAMP.gamma_multiply(0.22) });
        painter.rect_stroke(cap, corner, Stroke::new(panel.scale, Color32::from_black_alpha(140)), StrokeKind::Inside);
        painter.text(cap.center(), Align2::CENTER_CENTER, text, panel.font(9.0), if lit { Color32::from_gray(25) } else { Color32::from_gray(170) });
        response.clicked()
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BCompParams, mode: MeterMode) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 4.5);
        panel.series_badge(&painter, 380.0, 20.0, &crate::SERIES, 9.0, FACEPLATE.accent);

        // Meter, its mode buttons, the limiter and the peak lamp
        for (i, (m, text)) in [(MeterMode::Input, "IN"), (MeterMode::GainReduction, "GR"), (MeterMode::Output, "OUT")].into_iter().enumerate() {
            if Self::mode_button(ui, panel, Rect::from_min_size(pos2(262.0 + i as f32 * 54.0, 36.0), vec2(48.0, 20.0)), text, mode == m) {
                if let Ok(mut v) = p.view.write() {
                    v.meter = m;
                }
            }
        }
        LampButton::new(&p.limiter, setter).lamp(LAMP).text("LIMITER").show(ui, panel.rect(432.0, 36.0, 66.0, 20.0));
        led(&painter, panel.pos(516.0, 46.0), 5.0 * panel.scale, Color32::from_rgb(255, 60, 40), if self.clip_timer > 0.0 { 1.0 } else { 0.0 });
        let bezel = panel.rect(240.0, 64.0, 280.0, 168.0);
        painter.rect_filled(bezel, CornerRadius::same((10.0 * panel.scale) as u8), Color32::from_gray(22));
        painter.rect_stroke(bezel, CornerRadius::same((10.0 * panel.scale) as u8), Stroke::new(2.0 * panel.scale, Color32::from_black_alpha(160)), StrokeKind::Inside);
        for (x, y) in [(250.0, 74.0), (510.0, 74.0), (250.0, 222.0), (510.0, 222.0)] {
            panel.screw(&painter, x, y, 3.5);
        }
        let legend = match mode {
            MeterMode::Input => "IN",
            MeterMode::GainReduction => "GR",
            MeterMode::Output => "OUT",
        };
        VuMeter { scale: VuScale::Db48, legend, ..VuMeter::default() }.paint(&painter, panel.rect(262.0, 82.0, 236.0, 132.0), self.needle.position());

        let big = KnobLook::skirted().colors(Color32::from_gray(20), Color32::from_gray(62), Color32::from_rgb(250, 240, 220));
        let small = KnobLook::skirted().colors(Color32::from_gray(22), Color32::from_gray(70), Color32::WHITE);

        // Threshold
        HwKnob::new(&p.threshold, setter).look(big.clone()).scale(DialScale::ticks(13, ink).labels(&["0", "-48"])).show(ui, panel.square(380.0, 330.0, 156.0));
        panel.label(&painter, 380.0, 416.0, "THRESHOLD [dB]", 11.0, ink);

        // Left: analog, ratio, punch, attack
        HwKnob::new(&p.analog, setter)
            .look(KnobLook::chicken_head().colors(Color32::from_gray(18), Color32::from_gray(28), Color32::from_rgb(250, 240, 220)))
            .scale(DialScale::ticks(0, ink).step_labels())
            .show(ui, panel.square(110.0, 88.0, 74.0));
        panel.label(&painter, 110.0, 134.0, "ANALOG", 9.0, ink);
        HwKnob::new(&p.ratio, setter).look(big.clone()).scale(DialScale::ticks(11, ink).labels(&["1", "50"])).show(ui, panel.square(110.0, 222.0, 118.0));
        panel.label(&painter, 110.0, 288.0, "RATIO", 10.0, ink);
        HwKnob::new(&p.punch, setter).look(small.clone()).scale(DialScale::ticks(11, ink).labels(&["0", "30"])).show(ui, panel.square(70.0, 352.0, 64.0));
        panel.label(&painter, 70.0, 390.0, "PUNCH", 9.0, ink);
        HwKnob::new(&p.attack, setter).look(small.clone()).scale(DialScale::ticks(11, ink).labels(&["0.5", "100"])).show(ui, panel.square(160.0, 352.0, 64.0));
        panel.label(&painter, 160.0, 390.0, "ATTACK", 9.0, ink);

        // Right: output, mix, release with sync
        HwKnob::new(&p.output, setter).look(small.clone()).scale(DialScale::ticks(13, ink).labels(&["-18", "0", "+18"])).show(ui, panel.square(650.0, 88.0, 74.0));
        panel.label(&painter, 650.0, 134.0, "OUTPUT", 9.0, ink);
        HwKnob::new(&p.mix, setter).look(big).scale(DialScale::ticks(11, ink).labels(&["DRY", "WET"])).show(ui, panel.square(650.0, 222.0, 118.0));
        panel.label(&painter, 650.0, 288.0, "MIX", 10.0, ink);
        let sync = p.sync.value();
        if sync.synced() {
            HwKnob::new(&p.release_note, setter).look(small).scale(DialScale::ticks(0, ink).labels(&["1/64", "2/1"])).show(ui, panel.square(590.0, 352.0, 64.0));
        } else {
            HwKnob::new(&p.release, setter).look(small).scale(DialScale::ticks(11, ink).labels(&["3", "3K"])).show(ui, panel.square(590.0, 352.0, 64.0));
        }
        panel.label(&painter, 590.0, 390.0, "RELEASE", 9.0, ink);
        for (i, text) in ["HOST", "BPM", "MS"].iter().enumerate() {
            LampButton::new(&p.sync, setter).lamp(LAMP).text(text).selects(i).show(ui, panel.rect(668.0, 320.0 + i as f32 * 22.0, 54.0, 18.0));
        }
        let bpm_rect = panel.rect(650.0, 392.0, 86.0, 26.0);
        match sync {
            SyncMode::Bpm => {
                SegmentReadout::new(&p.bpm, setter, DISPLAY).text(format!("{:.0}", p.bpm.value())).show(ui, bpm_rect);
            }
            SyncMode::Host => {
                let bpm = self.shared.host_bpm.load(Ordering::Relaxed);
                DISPLAY.paint(&painter, bpm_rect, &if bpm > 0.0 { format!("{bpm:.0}") } else { "---".into() });
            }
            SyncMode::Ms => DISPLAY.paint(&painter, bpm_rect, "OFF"),
        }
        panel.text(&painter, 644.0, 405.0, Align2::RIGHT_CENTER, "BPM", panel.font(8.0), ink);

        // Name plate
        panel.text(&painter, 34.0, 414.0, Align2::LEFT_CENTER, "B-COMP", panel.font(22.0), ink);
        panel.text(&painter, 35.0, 432.0, Align2::LEFT_CENTER, "BREAKERS AUDIO", panel.font(8.0), FACEPLATE.accent);
    }
}
