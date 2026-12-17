//! The Contour EQ editor.

mod bands;
mod bottom;
mod coords;
mod display;
mod match_panel;
mod panel;
mod spectral_panel;

use crate::params::{EqParams, NUM_BANDS};
use crate::shared::{Shared, SpectrumStreams};
use craft_gui::theme;
use egui::{vec2, Align, Layout, Pos2, Rect, UiBuilder};
use craft_gui::history::History;
use craft_gui::presets::PresetBrowser;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DEFAULT_SIZE: (f32, f32) = (980.0, 580.0);
const MIN_SIZE: (f32, f32) = (760.0, 460.0);
const TOP_BAR: f32 = 32.0;
const BOTTOM_BAR: f32 = 34.0;
const METER_WIDTH: f32 = 30.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(DEFAULT_SIZE.0, DEFAULT_SIZE.1), 0.0)
}

pub fn create(
    params: Arc<EqParams>,
    shared: Arc<Shared>,
    state: Arc<EguiEditorState>,
) -> Option<EguiEditor<EqEditor>> {
    let mut resize_hint = ResizeHint::default();
    resize_hint.can_resize = true;
    resize_hint.can_resize_horizontally = true;
    resize_hint.can_resize_vertically = true;

    let repaint = shared.repaint.clone();
    let history = History::new(params.as_ref());
    let mut graphics = nice_plug_egui::GraphicsConfig::default();
    graphics.gl_config.samples = Some(4);
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new()
            .with_tile("Contour EQ")
            .with_resize_hint(resize_hint)
            .with_graphics_config(graphics),
        EqEditor {
            params,
            shared,
            gui: None,
            streams: None,
            analyzers: Default::default(),
            ui: {
                let mut ui = UiState::default();
                // Debug builds: `FP_SELECT=<band number>` opens with that band selected (screenshots)
                if let Some(band) = std::env::var("FP_SELECT").ok().filter(|_| cfg!(debug_assertions)).and_then(|b| b.parse::<usize>().ok()) {
                    if (1..=NUM_BANDS).contains(&band) {
                        ui.select_only(band - 1);
                    }
                }
                if cfg!(debug_assertions) {
                    let env_band = |k: &str| std::env::var(k).ok().and_then(|b| b.parse::<usize>().ok());
                    ui.debug_label = env_band("FP_HOVER").filter(|b| (1..=NUM_BANDS).contains(b)).map(|b| b - 1);
                    match std::env::var("FP_OPEN").as_deref() {
                        Ok("match") => ui.debug_open_match = true,
                        Ok("output") => ui.show_output = true,
                        Ok("analyzer") => ui.show_analyzer = true,
                        Ok("spectral") => ui.show_spectral = true,
                        Ok("spectral_eq") => {
                            ui.show_spectral = true;
                            ui.edit_layer = EditLayer::Spectral;
                        }
                        _ => {}
                    }
                }
                ui
            },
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

/// Which 24-band EQ layer is currently interactive on the display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditLayer {
    #[default]
    Main,
    Spectral,
}

/// Per-layer selection, hover, reservation and live-edit state shared by Main EQ and Spectral Weighting EQ.
pub struct LayerState {
    pub selected: [bool; NUM_BANDS],
    /// The band whose values the band panel shows.
    pub primary: Option<usize>,
    pub hover_band: Option<usize>,
    /// Slots claimed by a new band whose `used` flag hasn't come back from the host yet.
    pub reserved: [bool; NUM_BANDS],
    /// `used` flags as of the previous frame, to notice bands removed from elsewhere.
    pub prev_used: [bool; NUM_BANDS],
    /// Band values the editor just set. The host only reports them back with its next audio
    /// block, so the display draws these meanwhile to follow the mouse smoothly.
    pub live: [Option<display::Live>; NUM_BANDS],
}

impl Default for LayerState {
    fn default() -> Self {
        Self {
            selected: [false; NUM_BANDS],
            primary: None,
            hover_band: None,
            reserved: [false; NUM_BANDS],
            prev_used: [false; NUM_BANDS],
            live: [None; NUM_BANDS],
        }
    }
}

impl LayerState {
    pub fn selection(&self) -> Vec<usize> {
        (0..NUM_BANDS).filter(|&i| self.selected[i]).collect()
    }

    pub fn select_only(&mut self, i: usize) {
        self.selected = [false; NUM_BANDS];
        self.selected[i] = true;
        self.primary = Some(i);
    }

    /// Selects exactly these bands, with the first one shown in the band panel.
    pub fn select_many(&mut self, bands: &[usize]) {
        self.selected = [false; NUM_BANDS];
        for &i in bands {
            self.selected[i] = true;
        }
        self.primary = bands.first().copied();
    }

    pub fn deselect_all(&mut self) {
        self.selected = [false; NUM_BANDS];
        self.primary = None;
    }
}

/// Transient GUI state (selection, gestures, popups).
pub struct UiState {
    pub edit_layer: EditLayer,
    pub main: LayerState,
    pub weight: LayerState,
    pub drag: Option<display::Drag>,
    /// Band whose hover label is showing, and the label's last rect.
    pub label: Option<(usize, Rect)>,
    pub context_band: Option<usize>,
    pub value_entry: Option<display::ValueEntry>,
    pub fmin: f64,
    pub fmax: f64,
    pub soloing: Option<usize>,
    /// Where the Solo button was pressed, until the hold turns into a band drag.
    pub solo_press: Option<Pos2>,
    pub show_analyzer: bool,
    pub show_output: bool,
    pub show_spectral: bool,
    /// Screen areas covered by floating panels this frame; the display ignores the mouse there.
    pub overlays: Vec<Rect>,
    pub meter_hold: [f32; 2],
    pub meter_level: [f32; 2],
    /// EQ Sketch button: dragging the display draws a curve instead of selecting.
    pub sketch_mode: bool,
    /// The stroke being drawn, left to right.
    pub sketch: Option<Vec<craft_dsp::eqfit::SketchPoint>>,
    pub matching: match_panel::MatchUi,
    /// Debug builds only, for screenshots: a band whose hover label always shows (`FP_HOVER`)
    /// and a request to open EQ Match on the first frame (`FP_OPEN=match`).
    pub debug_label: Option<usize>,
    pub debug_open_match: bool,
    /// Frame-rate smoothed spectral reduction curve and dynamic band gains.
    pub smooth_spectral_gr: [f32; crate::spectral::SPECTRAL_BANDS],
    pub smooth_dyn_gain: [f32; NUM_BANDS],
    /// Reusable GPU curve/mesh buffers and per-band response cache.
    pub display_cache: display::DisplayCache,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            edit_layer: EditLayer::Main,
            main: LayerState::default(),
            weight: LayerState::default(),
            drag: None,
            label: None,
            context_band: None,
            value_entry: None,
            fmin: 10.0,
            fmax: 30_000.0,
            soloing: None,
            solo_press: None,
            show_analyzer: false,
            show_output: false,
            show_spectral: false,
            overlays: Vec::new(),
            meter_hold: [-100.0; 2],
            meter_level: [-100.0; 2],
            sketch_mode: false,
            sketch: None,
            matching: Default::default(),
            debug_label: None,
            debug_open_match: false,
            smooth_spectral_gr: [0.0; crate::spectral::SPECTRAL_BANDS],
            smooth_dyn_gain: [0.0; NUM_BANDS],
            display_cache: Default::default(),
        }
    }
}

impl UiState {
    pub fn active(&self) -> &LayerState {
        match self.edit_layer {
            EditLayer::Main => &self.main,
            EditLayer::Spectral => &self.weight,
        }
    }

    pub fn active_mut(&mut self) -> &mut LayerState {
        match self.edit_layer {
            EditLayer::Main => &mut self.main,
            EditLayer::Spectral => &mut self.weight,
        }
    }

    pub fn select_only(&mut self, i: usize) {
        self.active_mut().select_only(i);
    }

    pub fn over_overlay(&self, p: Pos2) -> bool {
        self.overlays.iter().any(|r| r.contains(p))
    }
}

pub struct EqEditor {
    params: Arc<EqParams>,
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

impl NiceEguiApp for EqEditor {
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
        self.ui.solo_press = None;
        if self.ui.soloing.take().is_some() {
            self.shared
                .solo_band
                .store(-1, std::sync::atomic::Ordering::Relaxed);
        }
        self.ui.matching.set_open(&self.shared, false);
        self.ui.sketch = None;
    }

    fn track_info_changed(&mut self, info: TrackInfo) {
        // Shown to other instances in the EQ Match reference list
        if !info.name().is_empty() {
            if let Ok(mut name) = self.shared.instance.name.lock() {
                *name = info.name().to_string();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else {
            return;
        };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;

        self.update_analyzers(dt);
        self.update_visual_smoothing(dt);

        let min = vec2(MIN_SIZE.0, MIN_SIZE.1);
        ResizableWindow::new("contour-eq")
            .min_size(min)
            .show(ui, |ui| {
                let setter = gui.param_setter();
                self.ui.overlays.clear();

                let full = ui.max_rect();
                let top = Rect::from_min_max(full.min, Pos2::new(full.max.x, full.min.y + TOP_BAR));
                let bottom =
                    Rect::from_min_max(Pos2::new(full.min.x, full.max.y - BOTTOM_BAR), full.max);
                let show_meter = self.params.display.read().map(|d| d.show_meter).unwrap_or(true);
                let meter_w = if show_meter { METER_WIDTH } else { 0.0 };
                let display = Rect::from_min_max(
                    Pos2::new(full.min.x, top.max.y),
                    Pos2::new(full.max.x - meter_w, bottom.min.y),
                );
                let meter = Rect::from_min_max(
                    Pos2::new(display.max.x, top.max.y),
                    Pos2::new(full.max.x, bottom.min.y),
                );

                ui.painter().rect_filled(full, 0.0, theme::BG);

                // Bars first so their popups register as overlays before the display handles input
                let mut top_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(top.shrink2(vec2(8.0, 4.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                let presets = bottom::top_bar(&mut top_ui, &gui, &self.params, &mut self.history, &mut self.presets);
                if let Some(r) = presets.overlay {
                    self.ui.overlays.push(r);
                }
                if presets.loaded {
                    self.ui.main.deselect_all();
                    self.ui.weight.deselect_all();
                    self.history.touch();
                }

                let mut bottom_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(bottom.shrink2(vec2(8.0, 4.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                );
                bottom::bottom_bar(
                    &mut bottom_ui,
                    &setter,
                    &self.params,
                    &self.shared,
                    &mut self.ui,
                );

                let mut display_ui = ui.new_child(UiBuilder::new().max_rect(display));
                display::show(
                    &mut display_ui,
                    &setter,
                    &self.params,
                    &self.shared,
                    &self.analyzers,
                    &mut self.ui,
                );

                if show_meter {
                    bottom::meter(ui, meter, &self.shared, &mut self.ui, dt);
                }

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

        // Input and host parameter changes trigger repaints on their own, and the audio thread
        // requests them while audio flows. Only keep animating while something is still decaying.
        let animating = self.analyzers.iter().any(|a| !a.is_idle())
            || self.ui.meter_level.iter().any(|&l| l > -99.0)
            || self.ui.soloing.is_some()
            || self.ui.matching.open
            || self.ui.show_spectral
            || self.shared.spectral_peak_gr_db.load(std::sync::atomic::Ordering::Relaxed) < -0.05
            || self.ui.smooth_spectral_gr.iter().any(|&g| g < -0.02)
            || self.ui.smooth_dyn_gain.iter().any(|&g| g.abs() > 0.02)
            || self.ui.main.live.iter().any(Option::is_some)
            || self.ui.weight.live.iter().any(Option::is_some)
            || self.history.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl EqEditor {
    fn update_visual_smoothing(&mut self, dt: f32) {
        let alpha_att = 1.0 - (-dt / 0.015).exp();
        let alpha_rel = 1.0 - (-dt / 0.070).exp();
        for (s, src) in self
            .ui
            .smooth_spectral_gr
            .iter_mut()
            .zip(&self.shared.spectral_gr_db)
        {
            let target = src.load(std::sync::atomic::Ordering::Relaxed);
            let a = if target < *s { alpha_att } else { alpha_rel };
            *s += (target - *s) * a;
            if target == 0.0 && s.abs() < 0.005 {
                *s = 0.0;
            }
        }
        for (s, src) in self
            .ui
            .smooth_dyn_gain
            .iter_mut()
            .zip(&self.shared.dyn_gain_db)
        {
            let target = src.load(std::sync::atomic::Ordering::Relaxed);
            let a = if target.abs() > s.abs() {
                alpha_att
            } else {
                alpha_rel
            };
            *s += (target - *s) * a;
            if target == 0.0 && s.abs() < 0.005 {
                *s = 0.0;
            }
        }
    }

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
}
