//! The F-Vox front panel: an ivory unit with three navy wells. Left, the input Energy meter
//! with the Gate threshold handle on it; center, the total reduction display with the Comp
//! handle; right, the output meters with the Gain (ceiling) handle. Link makes Comp and Gain
//! move together. The readouts under the wells hold the peaks (click to reset).

use crate::params::FVoxParams;
use crate::Shared;
use breakers_dsp::florence::MINUS_INF_DB;
use breakers_kit::florence::{self as fl, DbScale};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, Rect, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(600.0, 430.0);
const TOOLBAR: f32 = 30.0;
const INK: Color32 = fl::FACEPLATE.ink;

/// The wells' scales: the energy meter covers 72 dB, the reduction and output meters 36.
const WELL_TOP: f32 = 128.0;
const WELL_H: f32 = 210.0;
const ENERGY: DbScale = DbScale { top: WELL_TOP, height: WELL_H, max_db: 0.0, min_db: -72.0 };
const SIX: DbScale = DbScale { top: WELL_TOP, height: WELL_H, max_db: 0.0, min_db: -36.0 };

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<FVoxParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<FVoxEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("F-Vox").with_resize_hint(hint),
        FVoxEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            energy: -150.0,
            reduction: 0.0,
            output: [-150.0; 2],
            energy_hold: -150.0,
            reduction_hold: 0.0,
            output_hold: [-150.0; 2],
            last_frame: Instant::now(),
        },
    )
}

pub struct FVoxEditor {
    params: Arc<FVoxParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// Meter levels with fall-back (dB) and their peak holds.
    energy: f32,
    reduction: f32,
    output: [f32; 2],
    energy_hold: f32,
    reduction_hold: f32,
    output_hold: [f32; 2],
    last_frame: Instant,
}

impl NiceEguiApp for FVoxEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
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
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        let e = to_db(s.energy.swap(0.0, Ordering::Relaxed));
        self.energy = e.max(self.energy - 30.0 * dt);
        self.energy_hold = self.energy_hold.max(e);
        let r = s.reduction.swap(0.0, Ordering::Relaxed);
        self.reduction = r.max(self.reduction - 24.0 * dt);
        self.reduction_hold = self.reduction_hold.max(r);
        for c in 0..2 {
            let o = to_db(s.output_peak[c].swap(0.0, Ordering::Relaxed));
            self.output[c] = o.max(self.output[c] - 24.0 * dt);
            self.output_hold[c] = self.output_hold[c].max(o);
        }
        let active = self.energy > -100.0 || self.reduction > 0.01 || self.output.iter().any(|o| *o > -100.0);

        let params = self.params.clone();
        ResizableWindow::new("f_vox").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(16));
            self.panel(ui, &panel, &setter, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        if active || self.undo.is_pending() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl FVoxEditor {
    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, p: &FVoxParams) {
        let painter = ui.painter_at(panel.rect);
        fl::FACEPLATE.paint(&painter, panel);
        panel.screws(&painter, 12.0, 4.0);
        panel.series_badge(&painter, 300.0, 18.0, &crate::SERIES, 8.5, fl::MUTED);
        panel.text(&painter, 300.0, 46.0, Align2::CENTER_CENTER, "F-VOX", panel.font(24.0), INK);
        panel.text(&painter, 300.0, 66.0, Align2::CENTER_CENTER, "VOCAL DYNAMICS", panel.font(8.5), fl::TERRACOTTA);

        // Gate: the energy meter with the threshold on it
        panel.text(&painter, 96.0, 88.0, Align2::CENTER_CENTER, "GATE", panel.font(10.0), INK);
        panel.text(&painter, 96.0, 106.0, Align2::CENTER_CENTER, &fl::db_text(p.gate.value(), MINUS_INF_DB), panel.font(15.0), INK);
        fl::well(&painter, panel, Rect::from_min_size(pos2(78.0, WELL_TOP - 8.0), vec2(36.0, WELL_H + 16.0)));
        fl::ticks(&painter, panel, &ENERGY, 72.0, 12.0, false, INK, None, false);
        fl::bar(&painter, panel, 86.0, 20.0, &ENERGY, self.energy, fl::LAPIS, false);
        let gate_text = if p.gate.value() <= MINUS_INF_DB + 0.01 { String::new() } else { format!("{:.0}", p.gate.value()) };
        fl::handle(ui, panel, &painter, setter, &p.gate, &[], &ENERGY, 76.0, 40.0, 18.0, fl::LAPIS, &gate_text, "Gate threshold: below it the expander gently turns the level down. Drag below the scale for off");
        panel.text(&painter, 96.0, 358.0, Align2::CENTER_CENTER, "ENERGY", panel.font(9.0), INK);
        if fl::readout(ui, &painter, panel, 96.0, 376.0, &fl::peak_text(self.energy_hold), 12.0, INK, "Peak input energy: click to reset").clicked() {
            self.energy_hold = -150.0;
        }

        // Comp: the total reduction display with the compression handle
        let inner = fl::bezel(&painter, panel, Rect::from_min_size(pos2(196.0, 80.0), vec2(208.0, 288.0)), 26.0);
        panel.text(&painter, 300.0, 94.0, Align2::CENTER_CENTER, "COMP", panel.font(10.0), INK);
        fl::ticks(&painter, panel, &SIX, inner.left() + 2.0 + 14.0, 6.0, false, fl::WELL_GRID.gamma_multiply(2.4), Some((inner.left() + 22.0, inner.right() - 10.0)), false);
        fl::bar(&painter, panel, inner.left() + 24.0, inner.width() - 36.0, &SIX, self.reduction, fl::CRIMSON, true);
        let comp_text = format!("{:.1}", p.comp.value());
        let linked: &[&FloatParam] = if p.link.value() { &[&p.gain] } else { &[] };
        fl::handle(ui, panel, &painter, setter, &p.comp, linked, &SIX, inner.left() + 30.0, inner.width() - 48.0, 24.0, fl::TERRACOTTA, &comp_text, "Compression: threshold and ratio in one. Lower it for more compression (and more level: the limiter holds the peaks)");
        if fl::readout(ui, &painter, panel, 300.0, 354.0, &if self.reduction_hold < 0.05 { "0.0".to_owned() } else { format!("{:.1}", -self.reduction_hold) }, 14.0, INK, "Peak total reduction (gate and compressor): click to reset").clicked() {
            self.reduction_hold = 0.0;
        }
        LampButton::new(&p.link, setter).lamp(fl::GOLD).text("LINK").show(ui, panel.rect(270.0, 384.0, 60.0, 24.0)).on_hover_text("Comp and Gain move together: hear the compression without the change in level");

        // Gain: the output meters with the ceiling handle
        panel.text(&painter, 504.0, 88.0, Align2::CENTER_CENTER, "GAIN", panel.font(10.0), INK);
        panel.text(&painter, 504.0, 106.0, Align2::CENTER_CENTER, &format!("{:.1}", p.gain.value()), panel.font(15.0), INK);
        fl::well(&painter, panel, Rect::from_min_size(pos2(480.0, WELL_TOP - 8.0), vec2(48.0, WELL_H + 16.0)));
        fl::ticks(&painter, panel, &SIX, 534.0, 6.0, true, INK, None, true);
        fl::bar(&painter, panel, 487.0, 15.0, &SIX, self.output[0], fl::GOLD, false);
        fl::bar(&painter, panel, 506.0, 15.0, &SIX, self.output[1], fl::GOLD, false);
        fl::handle(ui, panel, &painter, setter, &p.gain, &[], &SIX, 478.0, 52.0, 16.0, fl::TERRACOTTA, "", "Gain: the output ceiling. The limiter never lets a peak past it; how hard you hit it shapes the sound");
        panel.text(&painter, 504.0, 358.0, Align2::CENTER_CENTER, "OUTPUT", panel.font(9.0), INK);
        for (c, x) in [(0usize, 486.0), (1, 522.0)] {
            if fl::readout(ui, &painter, panel, x, 376.0, &fl::peak_text(self.output_hold[c]), 11.0, INK, "Peak output: click to reset").clicked() {
                self.output_hold = [-150.0; 2];
            }
        }

        LampButton::new(&p.bypass, setter).lamp(fl::CRIMSON).text("BYPASS").show(ui, panel.rect(26.0, 396.0, 64.0, 22.0));
    }
}
