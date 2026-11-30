//! The Shush editor.

mod display;
mod filter;

use crate::params::{Mode, Processing, ShushParams};
use crate::shared::{Shared, Streams};
use egui::{pos2, vec2, Align, Align2, ComboBox, CornerRadius, Layout, Pos2, Rect, RichText, Stroke, Ui, UiBuilder};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{enum_combo, param_toggle, set_param, toggle_button};
use craft_gui::Knob;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TOP_BAR: f32 = 32.0;
const BOTTOM_BAR: f32 = 34.0;
const METER_WIDTH: f32 = 84.0;
const CONTROLS_HEIGHT: f32 = 196.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(900.0, 560.0), 0.0)
}

pub fn create(params: Arc<ShushParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<ShushEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Shush").with_resize_hint(hint),
        ShushEditor {
            params,
            shared,
            gui: None,
            streams: None,
            history: display::History::default(),
            meters: display::Meters::default(),
            analyzer: Analyzer::default(),
            detector_db: -150.0,
            undo,
            presets: PresetBrowser::new(
                crate::factory::PLUGIN,
                env!("CARGO_PKG_VERSION"),
                crate::factory::FACTORY,
                crate::factory::NOT_IN_PRESETS,
            ),
            show_io: false,
            last_frame: Instant::now(),
        },
    )
}

pub struct ShushEditor {
    params: Arc<ShushParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    streams: Option<Streams>,
    history: display::History,
    meters: display::Meters,
    /// Spectrum of the trigger signal.
    analyzer: Analyzer,
    detector_db: f32,
    undo: UndoHistory,
    presets: PresetBrowser,
    show_io: bool,
    last_frame: Instant,
}

impl NiceEguiApp for ShushEditor {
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
        if let Some(streams) = self.streams.take() {
            if let Ok(mut s) = self.shared.streams.lock() {
                *s = Some(streams);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.update(dt);

        let params = self.params.clone();
        let shared = self.shared.clone();
        let display_settings = params.display.read().map(|d| *d).unwrap_or_default();
        ResizableWindow::new("shush").min_size(vec2(760.0, 480.0)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP_BAR));
            let bottom = Rect::from_min_max(pos2(full.min.x, full.max.y - BOTTOM_BAR), full.max);
            let controls = Rect::from_min_max(pos2(full.min.x + 8.0, bottom.min.y - CONTROLS_HEIGHT), pos2(full.max.x - 8.0, bottom.min.y - 4.0));
            let display = Rect::from_min_max(pos2(full.min.x + 8.0, top.max.y + 4.0), pos2(full.max.x - METER_WIDTH - 8.0, controls.min.y - 8.0));
            let meters = Rect::from_min_max(pos2(display.max.x + 4.0, display.min.y), pos2(full.max.x - 4.0, display.max.y));

            // Top bar
            let mut top_ui = ui.new_child(UiBuilder::new().max_rect(top.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
            top_ui.label(RichText::new("SHUSH").color(theme::ACCENT).strong().size(15.0));
            top_ui.add_space(12.0);
            if top_ui.add_enabled(self.undo.can_undo(), egui::Button::new("Undo")).clicked() {
                self.undo.undo(&gui);
            }
            if top_ui.add_enabled(self.undo.can_redo(), egui::Button::new("Redo")).clicked() {
                self.undo.redo(&gui);
            }
            let ab = if self.undo.active_ab == 0 { "A/B: A" } else { "A/B: B" };
            if toggle_button(&mut top_ui, self.undo.active_ab == 1, ab, theme::ACTIVE).clicked() {
                self.undo.toggle_ab(&gui);
            }
            if top_ui.add_enabled(!self.undo.states_equal(), egui::Button::new("Copy")).clicked() {
                self.undo.copy_to_other();
            }
            top_ui.add_space(12.0);
            if self.presets.ui(&mut top_ui, &gui, params.as_ref()).loaded {
                self.undo.touch();
            }
            top_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut d = display_settings;
                ComboBox::from_id_salt("display_range")
                    .width(64.0)
                    .selected_text(format!("{} dB", d.range_db))
                    .show_ui(ui, |ui| {
                        for r in [24.0, 48.0, 72.0] {
                            ui.selectable_value(&mut d.range_db, r, format!("{r} dB"));
                        }
                    })
                    .response
                    .on_hover_text("Level display range");
                if d != display_settings {
                    if let Ok(mut s) = params.display.write() {
                        *s = d;
                    }
                }
            });

            // Level display and meters
            display::draw_history(&ui.painter_at(display), display, &self.history, display_settings.range_db);
            let channels = if shared.is_stereo() { 2 } else { 1 };
            display::draw_meters(ui, meters, &mut self.meters, channels);

            // Controls
            let panel = ui.painter();
            panel.rect_filled(controls, 8.0, theme::PANEL);
            let mut c_ui = ui.new_child(UiBuilder::new().max_rect(controls.shrink2(vec2(12.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
            self.controls(&mut c_ui, &setter, &params, &shared);

            // Bottom bar
            let mut b_ui = ui.new_child(UiBuilder::new().max_rect(bottom.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
            b_ui.label(RichText::new("Oversampling").size(11.0).color(theme::TEXT_DIM));
            enum_combo(&mut b_ui, "oversampling", &setter, &params.oversampling, 52.0);
            let latency = shared.latency.load(Ordering::Relaxed) as f64 / shared.sample_rate() * 1000.0;
            b_ui.label(RichText::new(format!("{latency:.1} ms")).size(10.0).color(theme::TEXT_DIM)).on_hover_text("Plugin latency");
            b_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                param_toggle(ui, &setter, &params.bypass, "Bypass", theme::WARN);
                let label = format!("In {:+.1}  Out {:+.1}", params.input_level.value(), params.output_level.value());
                let r = toggle_button(ui, self.show_io, &label, theme::ACTIVE);
                if r.clicked() {
                    self.show_io = !self.show_io;
                }
                if self.show_io {
                    io_popup(ui, &setter, &params, shared.is_stereo(), r.rect);
                }
            });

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

        let animating = !self.meters.is_idle() || !self.history.is_quiet() || !self.analyzer.is_idle() || self.undo.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl ShushEditor {
    fn update(&mut self, dt: f32) {
        if let Some(streams) = &mut self.streams {
            let n = streams.levels.slots();
            if let Ok(chunk) = streams.levels.read_chunk(n) {
                for f in chunk {
                    self.history.push(f);
                }
            }
            self.analyzer.feed(&mut streams.trigger);
        }
        let settings = AnalysisSettings {
            resolution: 2048,
            speed: 3,
            tilt: 0.0,
            freeze: false,
        };
        self.analyzer.update(&settings, self.shared.sample_rate.load(Ordering::Relaxed), dt);
        for c in 0..2 {
            let peak = self.shared.output_peak[c].swap(0.0, Ordering::Relaxed);
            self.meters.output[c].update(20.0 * (peak + 1e-9).log10(), dt);
        }
        let gr = self.shared.reduction_db.swap(0.0, Ordering::Relaxed);
        self.meters.reduction.update(gr, dt);
        self.meters.reduction.level = self.meters.reduction.level.max(0.0);
        self.meters.reduction.hold = self.meters.reduction.hold.max(0.0);
        let det = self.shared.detector_db.swap(-150.0, Ordering::Relaxed);
        self.detector_db = det.max(self.detector_db - 40.0 * dt);
    }

    fn controls(&mut self, ui: &mut Ui, setter: &ParamSetter, params: &ShushParams, shared: &Shared) {
        ui.spacing_mut().item_spacing.x = 14.0;

        // Threshold with the side chain level ring and the Audition Triggering button
        let ring = (self.detector_db > -100.0).then(|| params.threshold.preview_normalized(self.detector_db));
        let threshold = ui
            .add(Knob::new(&params.threshold, setter, "THRESHOLD").diameter(84.0).meter(ring))
            .on_hover_text("Inner ring: level of the filtered trigger signal");
        audition_dot(ui, setter, &params.audition_trigger, threshold.rect.left_top() + vec2(6.0, 6.0));
        ui.add(Knob::new(&params.range, setter, "RANGE").diameter(84.0))
            .on_hover_text("Maximum amount of de-essing");

        // Mode, processing and side chain source
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let label = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).size(10.0).color(theme::TEXT_DIM));
            label(ui, "MODE");
            ui.horizontal(|ui| {
                let mode = params.mode.value();
                for (text, m, tip) in [
                    ("Single Vocal", Mode::SingleVocal, "Intelligent detection that separates sibilance from other sounds"),
                    ("Allround", Mode::Allround, "Triggers on the filtered frequency range only: for mixes, drums and other material"),
                ] {
                    if toggle_button(ui, mode == m, text, theme::ACCENT).on_hover_text(tip).clicked() {
                        set_param(setter, &params.mode, m);
                    }
                }
            });
            label(ui, "PROCESSING");
            ui.horizontal(|ui| {
                let p = params.processing.value();
                for (text, v, tip) in [
                    ("Wide Band", Processing::WideBand, "Lowers the whole signal on sibilance"),
                    ("Split Band", Processing::SplitBand, "Lowers only the frequencies above the high-pass setting"),
                ] {
                    if toggle_button(ui, p == v, text, theme::ACTIVE).on_hover_text(tip).clicked() {
                        set_param(setter, &params.processing, v);
                    }
                }
            });
            label(ui, "SIDE CHAIN");
            ui.horizontal(|ui| {
                let ext = params.sc_ext.value();
                for (text, v) in [("Internal", false), ("External", true)] {
                    if toggle_button(ui, ext == v, text, theme::ACTIVE).clicked() {
                        set_param(setter, &params.sc_ext, v);
                    }
                }
            });
        });

        // Side chain filter with spectrum
        ui.vertical(|ui| {
            ui.label(RichText::new("TRIGGER FREQUENCIES").size(10.0).color(theme::TEXT_DIM));
            let width = (ui.available_width() - 190.0).clamp(160.0, 420.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 112.0), egui::Sense::hover());
            filter::show(ui, rect, setter, params, &self.analyzer, shared.sample_rate() as f32);
            param_toggle(ui, setter, &params.audition_sidechain, "Audition Side Chain", theme::ACCENT)
                .on_hover_text("Listen to the filtered signal used for triggering");
        });

        // Stereo link and lookahead
        ui.vertical(|ui| {
            if shared.is_stereo() {
                ui.add(Knob::new(&params.link, setter, "STEREO LINK").diameter(44.0))
                    .on_hover_text("0-100%: unlinked to fully linked. Beyond 100%: mid-only or side-only processing");
                let side = params.link_side.value();
                if toggle_button(ui, side, if side { "Side" } else { "Mid" }, theme::ACTIVE)
                    .on_hover_text("Which signal is processed when Stereo Link is above 100%")
                    .clicked()
                {
                    set_param(setter, &params.link_side, !side);
                }
            }
        });
        ui.vertical(|ui| {
            ui.add(Knob::new(&params.lookahead, setter, "LOOKAHEAD").diameter(44.0).enabled(params.lookahead_on.value()))
                .on_hover_text("Look ahead up to 15 ms, so reduction is already under way when a sibilant crosses the threshold");
            param_toggle(ui, setter, &params.lookahead_on, "Enabled", theme::ACTIVE)
                .on_hover_text("Lookahead adds 15 ms latency; off (with Wide Band and no oversampling) is zero latency");
        });
    }
}

/// The small round Audition Triggering button at the top-left of the Threshold knob.
fn audition_dot(ui: &mut Ui, setter: &ParamSetter, param: &BoolParam, center: Pos2) {
    let rect = Rect::from_center_size(center, vec2(16.0, 16.0));
    let response = ui.interact(rect, ui.scope_id().with("audition_trigger"), egui::Sense::click());
    let on = param.value();
    let painter = ui.painter();
    painter.circle_filled(center, 7.0, if on { theme::ACCENT } else if response.hovered() { theme::PANEL_HI } else { theme::DISPLAY_BG });
    painter.circle_stroke(center, 7.0, Stroke::new(1.0, with_alpha(theme::ACCENT, 0.8)));
    painter.circle_filled(center, 2.5, if on { theme::DISPLAY_BG } else { with_alpha(theme::ACCENT, 0.8) });
    if response.on_hover_text("Audition Triggering: hear only what is being removed").clicked() {
        set_param(setter, param, !on);
    }
}

fn io_popup(ui: &mut Ui, setter: &ParamSetter, params: &ShushParams, stereo: bool, anchor: Rect) {
    egui::Area::new(egui::Id::unique("shush_io"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(anchor.right(), anchor.top() - 6.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(with_alpha(theme::PANEL, 0.98))
                .stroke(Stroke::new(1.0, theme::GRID_STRONG))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut input = Knob::new(&params.input_level, setter, "INPUT").bipolar().diameter(50.0).reverse_linked([&params.output_level]);
                        let mut output = Knob::new(&params.output_level, setter, "OUTPUT").bipolar().diameter(50.0).reverse_linked([&params.input_level]);
                        if stereo {
                            input = input.pan_ring(&params.input_pan);
                            output = output.pan_ring(&params.output_pan);
                        }
                        ui.add(input).on_hover_text("Input level (ring: pan). Alt+drag moves the output the other way");
                        ui.add(output).on_hover_text("Output level (ring: pan)");
                    });
                    ui.label(RichText::new("Levels shown in the display are after the input level").size(9.5).color(theme::TEXT_DIM));
                });
        });
}
