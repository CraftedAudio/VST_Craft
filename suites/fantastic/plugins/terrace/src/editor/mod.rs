//! The Terrace editor.

mod bands;
mod bars;
mod display;
mod panel;

use crate::params::{TerraceParams, NUM_BANDS};
use crate::shared::{Shared, SpectrumStreams};
use egui::{vec2, Align, Layout, Pos2, Rect, UiBuilder};
use craft_gui::history::History;
use craft_gui::presets::PresetBrowser;
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use craft_gui::theme;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TOP_BAR: f32 = 32.0;
const BOTTOM_BAR: f32 = 34.0;
const METER_WIDTH: f32 = 30.0;

/// Band colors, avoiding the yellow of the overall response curve.
pub fn band_color(i: usize) -> egui::Color32 {
    const PICK: [usize; NUM_BANDS] = [0, 4, 6, 8, 10, 1];
    theme::item_color(PICK[i % NUM_BANDS])
}

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(1000.0, 600.0), 0.0)
}

pub fn create(
    params: Arc<TerraceParams>,
    shared: Arc<Shared>,
    state: Arc<EguiEditorState>,
) -> Option<EguiEditor<TerraceEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let history = History::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Terrace").with_resize_hint(hint),
        TerraceEditor {
            params,
            shared,
            gui: None,
            streams: None,
            analyzers: Default::default(),
            ui: UiState::default(),
            history,
            presets: PresetBrowser::new(
                crate::factory::PLUGIN,
                env!("CARGO_PKG_VERSION"),
                crate::factory::FACTORY,
                crate::factory::NOT_IN_PRESETS,
            ),
            last_frame: Instant::now(),
        },
    )
}

/// Transient GUI state (selection, gestures, popups).
pub struct UiState {
    pub selected: [bool; NUM_BANDS],
    /// The band whose values the band panel shows.
    pub primary: Option<usize>,
    pub drag: Option<display::Drag>,
    pub hover_band: Option<usize>,
    pub fmin: f64,
    pub fmax: f64,
    pub show_analyzer: bool,
    pub show_output: bool,
    /// Screen areas covered by floating panels this frame; the display ignores the mouse there.
    pub overlays: Vec<Rect>,
    pub meter_hold: [f32; 2],
    pub meter_level: [f32; 2],
    /// Slots claimed by a new band whose `used` flag hasn't come back from the host yet.
    pub reserved: [bool; NUM_BANDS],
    /// `used` flags as of the previous frame, to notice bands removed from elsewhere.
    pub prev_used: [bool; NUM_BANDS],
    /// Smoothed live gain per band for drawing.
    pub live_db: [f32; NUM_BANDS],
    /// Smoothed detector level per band for the threshold ring.
    pub detector_db: [f32; NUM_BANDS],
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            selected: [false; NUM_BANDS],
            primary: None,
            drag: None,
            hover_band: None,
            fmin: crate::params::MIN_FREQ as f64,
            fmax: crate::params::MAX_FREQ as f64,
            show_analyzer: false,
            show_output: false,
            overlays: Vec::new(),
            meter_hold: [-100.0; 2],
            meter_level: [-100.0; 2],
            reserved: [false; NUM_BANDS],
            prev_used: [false; NUM_BANDS],
            live_db: [0.0; NUM_BANDS],
            detector_db: [-150.0; NUM_BANDS],
        }
    }
}

impl UiState {
    pub fn selection(&self) -> Vec<usize> {
        (0..NUM_BANDS).filter(|&i| self.selected[i]).collect()
    }

    pub fn select_only(&mut self, i: usize) {
        self.selected = [false; NUM_BANDS];
        self.selected[i] = true;
        self.primary = Some(i);
    }

    pub fn deselect_all(&mut self) {
        self.selected = [false; NUM_BANDS];
        self.primary = None;
    }

    pub fn over_overlay(&self, p: Pos2) -> bool {
        self.overlays.iter().any(|r| r.contains(p))
    }
}

pub struct TerraceEditor {
    params: Arc<TerraceParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    streams: Option<SpectrumStreams>,
    /// Pre, post and side chain analyzers.
    analyzers: [Analyzer; 3],
    ui: UiState,
    history: History,
    presets: PresetBrowser,
    last_frame: Instant,
}

impl NiceEguiApp for TerraceEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        if self.streams.is_none() {
            self.streams = self.shared.spectrum.lock().ok().and_then(|mut s| s.take());
        }
        Ok(())
    }

    fn editor_closed(&mut self) {
        if let Some(streams) = self.streams.take() {
            if let Ok(mut s) = self.shared.spectrum.lock() {
                *s = Some(streams);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.update_analyzers(dt);
        self.update_live(dt);

        ResizableWindow::new("terrace").min_size(vec2(780.0, 480.0)).show(ui, |ui| {
            let setter = gui.param_setter();
            self.ui.overlays.clear();

            let full = ui.max_rect();
            let top = Rect::from_min_max(full.min, Pos2::new(full.max.x, full.min.y + TOP_BAR));
            let bottom = Rect::from_min_max(Pos2::new(full.min.x, full.max.y - BOTTOM_BAR), full.max);
            let display = Rect::from_min_max(
                Pos2::new(full.min.x, top.max.y),
                Pos2::new(full.max.x - METER_WIDTH, bottom.min.y),
            );
            let meter = Rect::from_min_max(Pos2::new(display.max.x, top.max.y), Pos2::new(full.max.x, bottom.min.y));
            ui.painter().rect_filled(full, 0.0, theme::BG);

            // Bars first so their popups register as overlays before the display handles input
            let mut top_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(top.shrink2(vec2(8.0, 4.0)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            let presets = bars::top_bar(&mut top_ui, &gui, &self.params, &mut self.history, &mut self.presets);
            if let Some(r) = presets.overlay {
                self.ui.overlays.push(r);
            }
            if presets.loaded {
                self.ui.deselect_all();
                self.history.touch();
            }

            let mut bottom_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(bottom.shrink2(vec2(8.0, 4.0)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            bars::bottom_bar(&mut bottom_ui, &setter, &self.params, &self.shared, &mut self.ui);

            let mut display_ui = ui.new_child(UiBuilder::new().max_rect(display));
            display::show(&mut display_ui, &setter, &self.params, &self.shared, &self.analyzers, &mut self.ui);

            bars::meter(ui, meter, &self.shared, &mut self.ui, dt);

            // Undo bookkeeping: record a state once a gesture has finished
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
            if !busy && self.ui.drag.is_none() {
                self.history.commit_if_changed();
            }
        });

        let animating = self.analyzers.iter().any(|a| !a.is_idle())
            || self.ui.meter_level.iter().any(|&l| l > -99.0)
            || self.ui.live_db.iter().any(|g| g.abs() > 0.01)
            || self.history.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl TerraceEditor {
    fn update_analyzers(&mut self, dt: f32) {
        let a = self.params.analyzer.read().map(|a| *a).unwrap_or_default();
        let settings = AnalysisSettings {
            resolution: a.resolution,
            speed: a.speed,
            tilt: a.tilt,
            freeze: a.freeze,
        };
        let sr = self.shared.sample_rate.load(std::sync::atomic::Ordering::Relaxed);
        if let Some(streams) = &mut self.streams {
            let [pre, post, sc] = &mut self.analyzers;
            pre.feed(&mut streams.pre);
            post.feed(&mut streams.post);
            sc.feed(&mut streams.sidechain);
        }
        for a in &mut self.analyzers {
            a.update(&settings, sr, dt);
        }
    }

    fn update_live(&mut self, dt: f32) {
        use std::sync::atomic::Ordering;
        let k = 1.0 - (-dt / 0.03).exp();
        for i in 0..NUM_BANDS {
            let used = self.params.bands[i].used.value();
            let g = if used { self.shared.band_gain_db[i].load(Ordering::Relaxed) } else { 0.0 };
            self.ui.live_db[i] += (g - self.ui.live_db[i]) * k;
            if self.ui.live_db[i].abs() < 0.005 && g == 0.0 {
                self.ui.live_db[i] = 0.0;
            }
            let d = self.shared.band_detector_db[i].load(Ordering::Relaxed);
            self.ui.detector_db[i] = if d > self.ui.detector_db[i] {
                d
            } else {
                (self.ui.detector_db[i] - 30.0 * dt).max(d)
            };
        }
    }
}
