//! The Exosphere editor: header, signal chain, the selected module (or the Navigator), and
//! the I/O panel.

mod analysis;
mod chain;
pub mod common;
mod header;
mod io;
mod navigator;
mod overlays;
mod panels;
mod plot;

use crate::factory;
use crate::params::{ExosphereParams, ModuleKind, ViewState};
use crate::shared::{Shared, Streams};
use analysis::Analysis;
use craft_gui::history::History;
use craft_gui::presets::PresetBrowser;
use egui::{pos2, vec2, Rect, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::LogicalSize;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use nucleon_kit::theme;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MIN_SIZE: (f32, f32) = (1100.0, 700.0);
const HEADER: f32 = 46.0;
const CHAIN: f32 = 74.0;
const IO_W: f32 = 178.0;

/// Opens at the minimum size: the layout doesn't scale, so it can't shrink to the suite-wide
/// opening cap ([`craft_gui::window::MAX_OPEN`]) without crowding, and this still fits a
/// 1920 x 1080 screen at 125 % display scaling.
pub fn default_state() -> Arc<EguiEditorState> {
    // Debug builds only: open at `FP_SIZE` ("WxH"), for checking the layout at other sizes
    let size = std::env::var("FP_SIZE")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or(MIN_SIZE);
    EguiEditorState::reset_on_open(LogicalSize::new(size.0 as f64, size.1 as f64), 1.0)
}

pub fn create(params: Arc<ExosphereParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<ExosphereEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let history = History::new(params.as_ref());
    let ptrs = params.param_map().into_iter().map(|(id, p, _)| (id, p)).collect();
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Exosphere").with_resize_hint(hint),
        ExosphereEditor {
            params,
            shared,
            gui: None,
            streams: None,
            history,
            presets: PresetBrowser::new(factory::PLUGIN, env!("CARGO_PKG_VERSION"), factory::FACTORY, factory::NOT_IN_PRESETS).with_reserved_folder(common::MODULE_FOLDER),
            analysis: Analysis::default(),
            ui: UiState::default(),
            ptrs,
            last_frame: Instant::now(),
        },
    )
}

/// What's open on top of the main view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overlay {
    #[default]
    None,
    Reference,
    Codec,
    Dither,
    Options,
    MeterOptions,
    ModulePresets,
}

/// Editor-only state.
pub struct UiState {
    pub overlay: Overlay,
    /// Selected channel set per module kind.
    pub lane: [usize; 22],
    /// Selected band or node per module kind.
    pub band: [Option<usize>; 22],
    /// Selected sub-view per module kind.
    pub view: [u8; 22],
    pub all_bands: [bool; 22],
    /// Crossover "learn" running since (per module kind).
    pub learn: [Option<Instant>; 22],
    pub meters: io::Meters,
    pub drag_slot: Option<(usize, f32)>,
    pub snapshots: [Option<Vec<f32>>; 4],
    pub active_snapshot: usize,
    pub nav: navigator::NavUi,
    pub reference: overlays::RefUi,
    pub module_presets: common::ModulePresets,
    pub message: Option<(String, Instant)>,
    /// Overlay rectangles (to keep clicks from reaching what's below).
    pub overlay_rects: Vec<Rect>,
    pub dt: f32,
    pub max_link: Option<(f32, f32)>,
    pub ind_link: Option<(f32, f32)>,
    pub rlim_link: Option<(f32, f32)>,
    pub restore_learn: Option<Instant>,
    pub tape_phase: f32,
    pub scope_mode: u8,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            overlay: Overlay::None,
            lane: [0; 22],
            band: [None; 22],
            view: [0; 22],
            all_bands: [false; 22],
            learn: [None; 22],
            meters: io::Meters::default(),
            drag_slot: None,
            snapshots: Default::default(),
            active_snapshot: 0,
            nav: navigator::NavUi::default(),
            reference: overlays::RefUi::default(),
            module_presets: common::ModulePresets::default(),
            message: None,
            overlay_rects: Vec::new(),
            dt: 0.016,
            max_link: None,
            ind_link: None,
            rlim_link: None,
            restore_learn: None,
            tape_phase: 0.0,
            scope_mode: 0,
        }
    }
}

impl UiState {
    pub fn flash(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }
}

/// Everything a panel needs.
pub struct Ctx<'a> {
    pub setter: &'a ParamSetter<'a>,
    pub gui: &'a GuiContext,
    pub params: &'a ExosphereParams,
    pub shared: &'a Shared,
    pub an: &'a mut Analysis,
    pub ui: &'a mut UiState,
    pub ptrs: &'a [(String, ParamPtr)],
    pub history: &'a mut History,
    pub sr: f32,
    pub view: ViewState,
}

impl Ctx<'_> {
    /// Sets parameters by ID (plain values), each as its own gesture.
    pub fn set_by_id(&self, id: &str, plain: f32) {
        if let Some((_, p)) = self.ptrs.iter().find(|(i, _)| i == id) {
            // SAFETY: the pointers come from the plugin's own parameters, which outlive the editor
            unsafe {
                let n = p.preview_normalized(plain);
                self.gui.raw_begin_set_parameter(*p);
                self.gui.raw_set_parameter_normalized(*p, n);
                self.gui.raw_end_set_parameter(*p);
            }
        }
    }

    pub fn set_enum_by_id(&self, id: &str, name: &str) {
        if let Some((_, p)) = self.ptrs.iter().find(|(i, _)| i == id) {
            // SAFETY: see `set_by_id`
            unsafe {
                if let Some(n) = p.string_to_normalized_value(name) {
                    self.gui.raw_begin_set_parameter(*p);
                    self.gui.raw_set_parameter_normalized(*p, n);
                    self.gui.raw_end_set_parameter(*p);
                }
            }
        }
    }

    pub fn update_view(&self, f: impl FnOnce(&mut ViewState)) {
        if let Ok(mut v) = self.params.view.write() {
            f(&mut v);
        }
    }

    /// The selected module (from the view state, clamped to the chain).
    pub fn selected(&self) -> ModuleKind {
        let (chain, n) = self.params.chain();
        if n == 0 {
            return ModuleKind::Empty;
        }
        chain[self.view.selected.min(n - 1)]
    }
}

pub struct ExosphereEditor {
    params: Arc<ExosphereParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    streams: Option<Streams>,
    history: History,
    presets: PresetBrowser,
    analysis: Analysis,
    ui: UiState,
    ptrs: Vec<(String, ParamPtr)>,
    last_frame: Instant,
}

impl NiceEguiApp for ExosphereEditor {
    fn build(&mut self, ctx: egui::Context, gui: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&ctx);
        self.gui = Some(gui);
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

    fn ui(&mut self, ui: &mut Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.ui.dt = dt;
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let view = self.params.view.read().map(|v| v.clone()).unwrap_or_default();
        if let Some(s) = &mut self.streams {
            self.analysis.pull(s, sr);
        }
        self.analysis.update(dt, view.spectrum_speed);

        let params = self.params.clone();
        let shared = self.shared.clone();
        ResizableWindow::new("exosphere").min_size(vec2(MIN_SIZE.0, MIN_SIZE.1)).show(ui, |ui| {
            let setter = gui.param_setter();
            self.ui.overlay_rects.clear();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let header = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + HEADER));
            let io = Rect::from_min_max(pos2(full.max.x - IO_W, header.max.y), full.max);
            let chain = Rect::from_min_max(pos2(full.min.x, header.max.y), pos2(io.min.x, header.max.y + CHAIN));
            let body = Rect::from_min_max(pos2(full.min.x + 8.0, chain.max.y + 4.0), pos2(io.min.x - 8.0, full.max.y - 8.0));

            let mut c = Ctx {
                setter: &setter,
                gui: &gui,
                params: &params,
                shared: &shared,
                an: &mut self.analysis,
                ui: &mut self.ui,
                ptrs: &self.ptrs,
                history: &mut self.history,
                sr,
                view,
            };
            // Tell the audio thread which module is on screen (for module-specific streams)
            let selected = c.selected();
            shared.focused.store(selected.to_index() as u8, Ordering::Relaxed);

            header::show(ui, header, &mut c, &mut self.presets);
            io::show(ui, io, &mut c);
            if c.view.navigator {
                navigator::show(ui, Rect::from_min_max(pos2(full.min.x, header.max.y), pos2(io.min.x, full.max.y)), &mut c);
            } else {
                chain::show(ui, chain, &mut c);
                let mut body_ui = ui.new_child(UiBuilder::new().max_rect(body));
                panels::show(&mut body_ui, body, &mut c, selected);
            }
            overlays::show(ui, full, &mut c);

            if let Some((msg, at)) = &c.ui.message {
                if at.elapsed() < Duration::from_secs(4) {
                    let r = Rect::from_center_size(pos2(full.center().x, full.max.y - 22.0), vec2(520.0, 26.0));
                    ui.painter().rect_filled(r, 6.0, theme::with_alpha(theme::PANEL_HI, 0.95));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(12.0), theme::TEXT);
                } else {
                    c.ui.message = None;
                }
            }

            // Undo bookkeeping
            let (interacted, busy) = ui.input(|i| {
                (
                    i.pointer.any_released() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
                    i.pointer.any_down(),
                )
            });
            if interacted {
                c.history.touch();
            }
            if !busy {
                c.history.commit_if_changed();
            }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(if self.analysis.is_idle() && !self.history.is_pending() { 50 } else { 16 }));
    }
}
