//! The B-DeBreath front panel: Breath and Energy history screens with their threshold
//! faders, the reduction fader and meter, fades, monitoring and room tone.

use crate::engine::Decision;
use crate::params::{BDeBreathParams, REDUCTION_OFF_DB};
use crate::Shared;
use breakers_kit::controls::{SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{Faceplate, Fader, Finish, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, Layout, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use rtrb::Consumer;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(760.0, 460.0);
const TOOLBAR: f32 = 30.0;
/// About five seconds of analysis hops.
const HISTORY: usize = 480;

const FACEPLATE: Faceplate = Faceplate {
    base: Color32::from_rgb(52, 60, 70),
    ink: Color32::from_rgb(222, 228, 234),
    accent: Color32::from_rgb(120, 214, 206),
    finish: Finish::Brushed,
    corner: 8.0,
};
const BREATH_COLOR: Color32 = Color32::from_rgb(255, 176, 70);
const ENERGY_COLOR: Color32 = Color32::from_rgb(90, 210, 220);
const REMOVED: Color32 = Color32::from_rgb(255, 110, 40);
const LAMP: Color32 = Color32::from_rgb(120, 230, 210);
const DISPLAY: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(120, 236, 214), ghost: 0.07, background: Color32::from_rgb(8, 16, 16), digits: 5, slant: 0.05 };

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BDeBreathParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BDeBreathEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-DeBreath").with_resize_hint(hint),
        BDeBreathEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            stream: None,
            history: VecDeque::with_capacity(HISTORY),
            reduction: 0.0,
            last_frame: Instant::now(),
        },
    )
}

pub struct BDeBreathEditor {
    params: Arc<BDeBreathParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    stream: Option<Consumer<Decision>>,
    history: VecDeque<Decision>,
    /// Displayed breath reduction in dB (positive).
    reduction: f32,
    last_frame: Instant,
}

impl NiceEguiApp for BDeBreathEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        if self.stream.is_none() {
            self.stream = self.shared.history.lock().ok().and_then(|mut s| s.take());
        }
        Ok(())
    }

    fn editor_closed(&mut self) {
        if let Some(s) = self.stream.take() {
            if let Ok(mut slot) = self.shared.history.lock() {
                *slot = Some(s);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let mut fresh = false;
        if let Some(stream) = &mut self.stream {
            while let Ok(d) = stream.pop() {
                if self.history.len() == HISTORY {
                    self.history.pop_front();
                }
                self.history.push_back(d);
                fresh = true;
            }
        }
        let r = self.shared.reduction_db.swap(0.0, Ordering::Relaxed);
        self.reduction = r.max(self.reduction - 60.0 * dt);

        let params = self.params.clone();
        ResizableWindow::new("b_debreath").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let toolbar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, toolbar.max.y), full.max);
            self.toolbar(ui, toolbar, &gui, &params);
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(12));
            self.panel(ui, &panel, &setter, &params);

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
        if fresh || self.reduction > 0.01 || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl BDeBreathEditor {
    fn toolbar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &BDeBreathParams) {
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

    /// The vertical inset faders keep at each end, so graph lines line up with fader caps.
    fn inset(panel: &Panel, fader_w: f32, fader_h: f32) -> f32 {
        panel.len((fader_w * 0.55).min(fader_h * 0.18) / 2.0)
    }

    /// One history screen. `value` maps a decision to 0..1 (bottom..top).
    #[allow(clippy::too_many_arguments)]
    fn screen(&self, painter: &Painter, rect: Rect, inset: f32, color: Color32, threshold: f32, value: impl Fn(&Decision) -> f32, grid: &[f32]) {
        let corner = CornerRadius::same(6);
        painter.rect_filled(rect, corner, Color32::from_rgb(10, 14, 18));
        let y = |v: f32| rect.bottom() - inset - v.clamp(0.0, 1.0) * (rect.height() - 2.0 * inset);
        for &g in grid {
            painter.line_segment([pos2(rect.left(), y(g)), pos2(rect.right(), y(g))], Stroke::new(1.0, Color32::from_gray(38)));
        }
        let col = rect.width() / HISTORY as f32;
        let x0 = rect.right() - self.history.len() as f32 * col;
        // Detected breaths: orange bands behind the curve
        let mut run: Option<f32> = None;
        for (i, d) in self.history.iter().enumerate() {
            let x = x0 + i as f32 * col;
            match (d.breath, run) {
                (true, None) => run = Some(x),
                (false, Some(start)) => {
                    painter.rect_filled(Rect::from_min_max(pos2(start, rect.top()), pos2(x, rect.bottom())), 0.0, REMOVED.gamma_multiply(0.28));
                    run = None;
                }
                _ => {}
            }
        }
        if let Some(start) = run {
            painter.rect_filled(Rect::from_min_max(pos2(start, rect.top()), pos2(rect.right(), rect.bottom())), 0.0, REMOVED.gamma_multiply(0.28));
        }
        // The curve, filled down to the floor
        if self.history.len() > 1 {
            let mut mesh = Mesh::default();
            let mut line: Vec<Pos2> = Vec::with_capacity(self.history.len());
            for (i, d) in self.history.iter().enumerate() {
                let x = x0 + i as f32 * col;
                let top = pos2(x, y(value(d)));
                line.push(top);
                let base = mesh.vertices.len() as u32;
                mesh.colored_vertex(top, color.gamma_multiply(0.55));
                mesh.colored_vertex(pos2(x, rect.bottom() - inset), color.gamma_multiply(0.12));
                if i > 0 {
                    mesh.add_triangle(base - 2, base - 1, base);
                    mesh.add_triangle(base - 1, base + 1, base);
                }
            }
            painter.add(Shape::mesh(mesh));
            painter.add(Shape::line(line, Stroke::new(1.5, color)));
        }
        painter.line_segment([pos2(rect.left(), y(threshold)), pos2(rect.right(), y(threshold))], Stroke::new(1.5, Color32::from_gray(235)));
        painter.rect_stroke(rect, corner, Stroke::new(1.5, Color32::from_black_alpha(180)), StrokeKind::Inside);
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &BDeBreathParams) {
        let painter = ui.painter_at(panel.rect);
        let ink = FACEPLATE.ink;
        FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 4.5);
        panel.series_badge(&painter, 380.0, 20.0, &crate::SERIES, 9.0, FACEPLATE.accent);
        let inset = Self::inset(panel, 30.0, 170.0);

        // Breath: rating 0..100
        panel.label(&painter, 335.0, 42.0, "BREATH", 10.0, ink);
        Fader::new(&p.breath_threshold, setter).cap(Color32::from_gray(210)).ticks(5, Color32::from_gray(150)).show(ui, panel.rect(34.0, 52.0, 30.0, 170.0));
        for (i, label) in ["0", "25", "50", "75", "100"].iter().enumerate() {
            let y = 52.0 + 170.0 - 8.25 - i as f32 * (170.0 - 16.5) / 4.0;
            panel.text(&painter, 90.0, y, Align2::RIGHT_CENTER, label, panel.font(8.0), Color32::from_gray(190));
        }
        let rect = panel.rect(100.0, 52.0, 470.0, 170.0);
        self.screen(&painter, rect, inset, BREATH_COLOR, p.breath_threshold.value() / 100.0, |d| d.analysis.rating / 100.0, &[0.25, 0.5, 0.75]);
        panel.text(&painter, 108.0, 62.0, Align2::LEFT_CENTER, &format!("THRESHOLD {:.1}", p.breath_threshold.value()), panel.font(8.0), BREATH_COLOR);

        // Energy: -64..0 dBFS
        panel.label(&painter, 335.0, 242.0, "ENERGY (GATE)", 10.0, ink);
        Fader::new(&p.energy_threshold, setter).cap(Color32::from_gray(210)).ticks(5, Color32::from_gray(150)).show(ui, panel.rect(34.0, 252.0, 30.0, 170.0));
        for (i, label) in ["-64", "-48", "-32", "-16", "0"].iter().enumerate() {
            let y = 252.0 + 170.0 - 8.25 - i as f32 * (170.0 - 16.5) / 4.0;
            panel.text(&painter, 90.0, y, Align2::RIGHT_CENTER, label, panel.font(8.0), Color32::from_gray(190));
        }
        let rect = panel.rect(100.0, 252.0, 470.0, 170.0);
        let norm = |db: f32| (db + 64.0) / 64.0;
        self.screen(&painter, rect, inset, ENERGY_COLOR, norm(p.energy_threshold.value()), |d| norm(d.analysis.energy_db), &[0.25, 0.5, 0.75]);
        panel.text(&painter, 108.0, 262.0, Align2::LEFT_CENTER, &format!("THRESHOLD {:.1} dB", p.energy_threshold.value()), panel.font(8.0), ENERGY_COLOR);

        // Reduction: meter and fader
        panel.label(&painter, 670.0, 42.0, "REDUCTION", 10.0, ink);
        let meter = panel.rect(616.0, 52.0, 16.0, 170.0);
        painter.rect_filled(meter, 2.0, Color32::from_rgb(10, 14, 18));
        let range = -REDUCTION_OFF_DB;
        let f = (self.reduction / range).clamp(0.0, 1.0);
        painter.rect_filled(Rect::from_min_max(meter.min, pos2(meter.right(), meter.top() + f * meter.height())), 2.0, REMOVED);
        Fader::new(&p.reduction, setter).cap(Color32::from_gray(210)).ticks(5, Color32::from_gray(150)).show(ui, panel.rect(660.0, 52.0, 30.0, 170.0));
        let red = p.reduction.value();
        let red_text = if red <= REDUCTION_OFF_DB + 0.05 { "-INF".to_owned() } else { format!("{red:.1}") };
        panel.text(&painter, 624.0, 234.0, Align2::CENTER_CENTER, &if self.reduction > 79.0 { "-INF".to_owned() } else { format!("{:.0}", -self.reduction) }, panel.font(9.0), REMOVED);
        panel.text(&painter, 675.0, 234.0, Align2::CENTER_CENTER, &red_text, panel.font(9.0), ink);

        // Fades
        panel.label(&painter, 670.0, 262.0, "FADE OUT (ms)", 9.0, ink);
        SegmentReadout::new(&p.fade_out, setter, DISPLAY).text(format!("{:.1}", p.fade_out.value())).show(ui, panel.rect(612.0, 272.0, 116.0, 30.0));
        panel.label(&painter, 670.0, 316.0, "FADE IN (ms)", 9.0, ink);
        SegmentReadout::new(&p.fade_in, setter, DISPLAY).text(format!("{:.1}", p.fade_in.value())).show(ui, panel.rect(612.0, 326.0, 116.0, 30.0));

        // Monitor and room tone
        panel.label(&painter, 670.0, 370.0, "MONITOR", 9.0, ink);
        LampButton::new(&p.monitor, setter).lamp(LAMP).text("VOICE").selects(0).show(ui, panel.rect(612.0, 378.0, 56.0, 20.0));
        LampButton::new(&p.monitor, setter).lamp(REMOVED).text("BREATH").selects(1).show(ui, panel.rect(672.0, 378.0, 56.0, 20.0));
        LampButton::new(&p.room_tone, setter).lamp(LAMP).text("ROOM TONE").show(ui, panel.rect(612.0, 406.0, 116.0, 20.0));

        // Name plate
        panel.text(&painter, 100.0, 442.0, Align2::LEFT_CENTER, "B-DEBREATH", panel.font(18.0), ink);
        panel.text(&painter, 250.0, 445.0, Align2::LEFT_CENTER, "BREAKERS AUDIO", panel.font(8.0), FACEPLATE.accent);
    }
}
