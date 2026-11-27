//! The Taper editor.

mod bars;
mod controls;
mod displays;
mod sidechain;

use crate::params::TaperParams;
use crate::shared::{LevelFrame, Shared, Streams};
use egui::{pos2, vec2, Align, Layout, Rect, UiBuilder};
use craft_gui::history::History;
use craft_gui::presets::PresetBrowser;
use craft_gui::meter::{Ballistics, MeterScale};
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use craft_gui::theme;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DEFAULT_SIZE: (f32, f32) = (960.0, 620.0);
const MIN_SIZE: (f32, f32) = (860.0, 420.0);
const TOP_BAR: f32 = 32.0;
const BOTTOM_BAR: f32 = 34.0;
const CONTROLS: f32 = 168.0;
const SC_TOGGLE: f32 = 26.0;
const SC_PANEL: f32 = 170.0;
const HISTORY_LEN: usize = 4000;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(DEFAULT_SIZE.0, DEFAULT_SIZE.1), 0.0)
}

pub fn create(
    params: Arc<TaperParams>,
    shared: Arc<Shared>,
    state: Arc<EguiEditorState>,
) -> Option<EguiEditor<TaperEditor>> {
    let mut resize_hint = ResizeHint::default();
    resize_hint.can_resize = true;
    resize_hint.can_resize_horizontally = true;
    resize_hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let history = History::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new()
            .with_tile("Taper")
            .with_resize_hint(resize_hint),
        TaperEditor {
            params,
            shared,
            gui: None,
            streams: None,
            history,
            presets: PresetBrowser::new(
                crate::factory::PLUGIN,
                env!("CARGO_PKG_VERSION"),
                crate::factory::FACTORY,
                crate::factory::NOT_IN_PRESETS,
            ),
            ui: UiState::default(),
            last_frame: Instant::now(),
        },
    )
}

pub struct UiState {
    pub levels: VecDeque<LevelFrame>,
    pub input: [Ballistics; 2],
    pub output: [Ballistics; 2],
    pub gain: Ballistics,
    pub gain_sign_up: bool,
    pub show_character: bool,
    pub show_output: bool,
    pub sc_eq: sidechain::EqState,
    pub sc_analyzer: Analyzer,
    /// Screen areas covered by popups this frame.
    pub overlays: Vec<Rect>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            levels: VecDeque::with_capacity(HISTORY_LEN),
            input: Default::default(),
            output: Default::default(),
            gain: Ballistics::resting_at(0.0),
            gain_sign_up: false,
            show_character: false,
            show_output: false,
            sc_eq: Default::default(),
            sc_analyzer: Analyzer::default(),
            overlays: Vec::new(),
        }
    }
}

pub struct TaperEditor {
    params: Arc<TaperParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    streams: Option<Streams>,
    history: History,
    presets: PresetBrowser,
    ui: UiState,
    last_frame: Instant,
}

impl NiceEguiApp for TaperEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        if self.streams.is_none() {
            self.streams = self.shared.streams.lock().ok().and_then(|mut s| s.take());
        }
        Ok(())
    }

    fn editor_closed(&mut self) {
        if let Some(s) = self.streams.take() {
            if let Ok(mut slot) = self.shared.streams.lock() {
                *slot = Some(s);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.pull_streams(dt);
        bars::update_meters(&self.shared, &mut self.ui, dt);

        let params = self.params.clone();
        let shared = self.shared.clone();
        ResizableWindow::new("taper")
            .min_size(vec2(MIN_SIZE.0, MIN_SIZE.1))
            .show(ui, |ui| {
                let setter = gui.param_setter();
                self.ui.overlays.clear();
                let display = params.display.read().map(|d| *d).unwrap_or_default();

                let full = ui.max_rect();
                ui.painter().rect_filled(full, 0.0, theme::BG);
                let meter_w = if display.show_input_meter { 120.0 } else { 84.0 };
                let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP_BAR));
                let bottom = Rect::from_min_max(pos2(full.min.x, full.max.y - BOTTOM_BAR), full.max);
                let meters = Rect::from_min_max(pos2(full.max.x - meter_w, top.max.y), pos2(full.max.x, bottom.min.y));
                let main = Rect::from_min_max(pos2(full.min.x + 8.0, top.max.y), pos2(meters.min.x - 4.0, bottom.min.y));

                let sc_h = if display.sidechain_open { SC_PANEL } else { 0.0 };
                let below = CONTROLS + SC_TOGGLE + sc_h;
                let display_rect = Rect::from_min_max(main.min, pos2(main.max.x, (main.max.y - below).max(main.min.y)));
                let controls_rect = Rect::from_min_size(pos2(main.min.x, display_rect.max.y + 4.0), vec2(main.width(), CONTROLS - 4.0));
                let toggle_rect = Rect::from_min_size(pos2(main.min.x, controls_rect.max.y), vec2(main.width(), SC_TOGGLE));
                let sc_rect = Rect::from_min_max(pos2(main.min.x, toggle_rect.max.y), pos2(main.max.x, main.max.y - 4.0));

                let mut top_ui = ui.new_child(UiBuilder::new().max_rect(top.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
                let presets = bars::top_bar(&mut top_ui, &gui, &params, &mut self.history, &mut self.presets);
                if let Some(r) = presets.overlay {
                    self.ui.overlays.push(r);
                }
                if presets.loaded {
                    self.history.touch();
                }
                let mut bottom_ui = ui.new_child(UiBuilder::new().max_rect(bottom.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
                bars::bottom_bar(&mut bottom_ui, &setter, &params, &shared, &mut self.ui);

                // Displays
                let scale = MeterScale {
                    top_db: 0.0,
                    range_db: display.meter_range,
                };
                if !display.compact && display_rect.height() > 40.0 {
                    let painter = ui.painter_at(display_rect);
                    displays::level_display(&painter, display_rect, scale, &self.ui.levels);
                    if display.show_knee {
                        let side = display_rect.height().min(display_rect.width() * 0.4);
                        let knee = Rect::from_min_size(
                            pos2(display_rect.max.x - side - 6.0, display_rect.min.y + 6.0),
                            vec2(side, side - 12.0),
                        );
                        displays::knee_display(
                            &painter,
                            knee,
                            scale,
                            &params,
                            shared.auto_threshold_shift.load(Ordering::Relaxed),
                            shared.detector_db.load(Ordering::Relaxed),
                        );
                    }
                }

                let mut controls_ui = ui.new_child(UiBuilder::new().max_rect(controls_rect.shrink2(vec2(4.0, 4.0))));
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(&mut controls_ui, |ui| {
                        ui.set_min_width(controls_rect.width() - 28.0);
                        controls::show(ui, &setter, &params, &shared, &mut self.ui);
                    });

                let mut toggle_ui = ui.new_child(UiBuilder::new().max_rect(toggle_rect).layout(Layout::top_down(Align::Center)));
                let open = display.sidechain_open;
                let active = params.sc_input.value() != crate::params::TriggerInput::Internal
                    || params.sc_bands.iter().any(|b| b.used.value())
                    || params.stereo_link.value() != 100.0
                    || params.sc_level.value().abs() > 0.01;
                let label = if open { "Hide Side Chain" } else { "Side Chain" };
                if craft_gui::widgets::toggle_button(&mut toggle_ui, open || active, label, if active { theme::ACCENT } else { theme::ACTIVE })
                    .on_hover_text("Side chain level, trigger input, stereo linking and EQ")
                    .clicked()
                {
                    if let Ok(mut d) = params.display.write() {
                        d.sidechain_open = !open;
                    }
                }

                if open {
                    let mut sc_ui = ui.new_child(UiBuilder::new().max_rect(sc_rect.shrink2(vec2(4.0, 2.0))));
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(&mut sc_ui, |ui| {
                            ui.set_min_size(sc_rect.size() - vec2(28.0, 16.0));
                            sidechain::show(ui, &setter, &params, &shared, &mut self.ui);
                        });
                }

                bars::meters(ui, meters, &params, &shared, &mut self.ui);

                // Undo bookkeeping
                let (interacted, busy) = ui.input(|i| {
                    (
                        i.pointer.any_released()
                            || i.smooth_scroll_delta != egui::Vec2::ZERO
                            || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
                        i.pointer.any_down(),
                    )
                });
                if interacted {
                    self.history.touch();
                }
                if !busy {
                    self.history.commit_if_changed();
                }
            });

        let animating = !self.ui.gain.is_idle_gain()
            || self.ui.input.iter().chain(&self.ui.output).any(|b| !b.is_idle())
            || !self.ui.sc_analyzer.is_idle()
            || self.history.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

trait GainIdle {
    fn is_idle_gain(&self) -> bool;
}

impl GainIdle for Ballistics {
    fn is_idle_gain(&self) -> bool {
        self.level < 0.01 && self.hold < 0.01
    }
}

impl TaperEditor {
    fn pull_streams(&mut self, dt: f32) {
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        if let Some(streams) = &mut self.streams {
            let n = streams.levels.slots();
            if let Ok(chunk) = streams.levels.read_chunk(n) {
                for f in chunk {
                    if self.ui.levels.len() == HISTORY_LEN {
                        self.ui.levels.pop_front();
                    }
                    self.ui.levels.push_back(f);
                }
            }
            self.ui.sc_analyzer.feed(&mut streams.sidechain);
        }
        self.ui.sc_analyzer.update(
            &AnalysisSettings {
                resolution: 2048,
                speed: 2,
                tilt: 4.5,
                freeze: false,
            },
            sr,
            dt,
        );
    }
}
