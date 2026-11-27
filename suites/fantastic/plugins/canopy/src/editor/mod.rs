//! The Canopy editor.

mod display;
mod meters;

use crate::params::{CanopyParams, DisplayMode, MeterScale, Style};
use crate::shared::{LevelFrame, Shared};
use egui::{pos2, vec2, Align, Align2, ComboBox, Layout, Rect, RichText, UiBuilder};
use craft_gui::history::History as UndoHistory;
use craft_gui::meter::Ballistics;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use craft_gui::widgets::{enum_combo, param_toggle, set_param, toggle_button, vertical_slider};
use craft_gui::Knob;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use rtrb::Consumer;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TOP_BAR: f32 = 32.0;
const BOTTOM_BAR: f32 = 34.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(980.0, 560.0), 0.0)
}

pub fn create(params: Arc<CanopyParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<CanopyEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Canopy").with_resize_hint(hint),
        CanopyEditor {
            params,
            shared,
            gui: None,
            levels: None,
            undo,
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
    pub history: display::History,
    pub output: [Ballistics; 2],
    pub gain: Ballistics,
    pub show_output: bool,
    last_mode: DisplayMode,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            history: display::History::default(),
            output: Default::default(),
            gain: Ballistics::resting_at(0.0),
            show_output: false,
            last_mode: DisplayMode::Fast,
        }
    }
}

pub struct CanopyEditor {
    params: Arc<CanopyParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    levels: Option<Consumer<LevelFrame>>,
    undo: UndoHistory,
    presets: PresetBrowser,
    ui: UiState,
    last_frame: Instant,
}

impl NiceEguiApp for CanopyEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        if self.levels.is_none() {
            self.levels = self.shared.levels.lock().ok().and_then(|mut l| l.take());
        }
        Ok(())
    }

    fn editor_closed(&mut self) {
        if let Some(l) = self.levels.take() {
            if let Ok(mut slot) = self.shared.levels.lock() {
                *slot = Some(l);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        if let Some(levels) = &mut self.levels {
            let n = levels.slots();
            if let Ok(chunk) = levels.read_chunk(n) {
                for f in chunk {
                    self.ui.history.push(f);
                }
            }
        }
        meters::update(&self.shared, &mut self.ui, dt);

        let params = self.params.clone();
        let shared = self.shared.clone();
        let d = params.display.read().map(|d| *d).unwrap_or_default();
        shared.true_peak_metering.store(d.true_peak_metering, Ordering::Relaxed);
        if d.display_mode == DisplayMode::Infinite && self.ui.last_mode != DisplayMode::Infinite {
            self.ui.history.clear_infinite();
        }
        self.ui.last_mode = d.display_mode;
        self.presets
            .set_locked(d.lock_output.then_some(crate::factory::LOCKED_BY_OUTPUT_LOCK));

        ResizableWindow::new("canopy").min_size(vec2(720.0, 420.0)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP_BAR));
            let bottom = Rect::from_min_max(pos2(full.min.x, full.max.y - BOTTOM_BAR), full.max);

            // Top bar
            let mut top_ui = ui.new_child(UiBuilder::new().max_rect(top.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
            top_ui.label(RichText::new("CANOPY").color(theme::ACCENT).strong().size(15.0));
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
            let presets = self.presets.ui(&mut top_ui, &gui, params.as_ref());
            if presets.loaded {
                self.undo.touch();
            }
            let mut nd = d;
            if toggle_button(&mut top_ui, d.lock_output, "Lock", theme::ACCENT)
                .on_hover_text("Lock Output: keep gain, output level, true peak, oversampling and dither when loading presets")
                .clicked()
            {
                nd.lock_output = !d.lock_output;
            }
            top_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ComboBox::from_id_salt("display_mode")
                    .width(80.0)
                    .selected_text(match nd.display_mode {
                        DisplayMode::Fast => "Fast",
                        DisplayMode::Slow => "Slow",
                        DisplayMode::Infinite => "Infinite",
                        DisplayMode::Off => "Off",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut nd.display_mode, DisplayMode::Fast, "Fast");
                        ui.selectable_value(&mut nd.display_mode, DisplayMode::Slow, "Slow");
                        ui.selectable_value(&mut nd.display_mode, DisplayMode::Infinite, "Infinite");
                        ui.selectable_value(&mut nd.display_mode, DisplayMode::Off, "Off");
                    })
                    .response
                    .on_hover_text("Level display mode");
            });

            // Bottom bar
            let mut bottom_ui = ui.new_child(UiBuilder::new().max_rect(bottom.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
            param_toggle(&mut bottom_ui, &setter, &params.true_peak, "True Peak", theme::OK)
                .on_hover_text("True Peak Limiting: the output never exceeds the Output Level in dBTP");
            bottom_ui.label(RichText::new("Oversampling").size(11.0).color(theme::TEXT_DIM));
            enum_combo(&mut bottom_ui, "os", &setter, &params.oversampling, 52.0);
            bottom_ui.label(RichText::new("Dither").size(11.0).color(theme::TEXT_DIM));
            enum_combo(&mut bottom_ui, "dither", &setter, &params.dither, 66.0);
            if params.dither.value().bits().is_some() {
                enum_combo(&mut bottom_ui, "shaping", &setter, &params.shaping, 74.0);
            }
            bottom_ui.label(RichText::new("Meter").size(11.0).color(theme::TEXT_DIM));
            ComboBox::from_id_salt("meter_scale")
                .width(70.0)
                .selected_text(nd.meter_scale.name())
                .show_ui(&mut bottom_ui, |ui| {
                    for s in MeterScale::ALL {
                        ui.selectable_value(&mut nd.meter_scale, s, s.name());
                    }
                });
            if toggle_button(&mut bottom_ui, nd.true_peak_metering, "TP", theme::OK)
                .on_hover_text("True peak metering")
                .clicked()
            {
                nd.true_peak_metering = !nd.true_peak_metering;
            }
            let latency = shared.latency.load(Ordering::Relaxed) as f32 / shared.sample_rate.load(Ordering::Relaxed) * 1000.0;
            bottom_ui.label(RichText::new(format!("{latency:.1} ms")).size(10.0).color(theme::TEXT_DIM))
                .on_hover_text("Plugin latency");
            let mut output_anchor = None;
            bottom_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if toggle_button(ui, nd.compact, "Compact", theme::ACTIVE).clicked() {
                    nd.compact = !nd.compact;
                }
                param_toggle(ui, &setter, &params.bypass, "Bypass", theme::WARN);
                let label = format!("Output {:.1} {}", params.output.value(), if params.true_peak.value() { "dBTP" } else { "dB" });
                let r = toggle_button(ui, self.ui.show_output, &label, theme::ACTIVE);
                if r.clicked() {
                    self.ui.show_output = !self.ui.show_output;
                }
                output_anchor = Some(r.rect);
            });
            if let (true, Some(anchor)) = (self.ui.show_output, output_anchor) {
                egui::Area::new(egui::Id::unique("canopy_output"))
                    .pivot(Align2::RIGHT_BOTTOM)
                    .fixed_pos(pos2(anchor.right(), anchor.top() - 6.0))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.add(Knob::new(&params.output, &setter, "OUTPUT LEVEL").diameter(60.0))
                                .on_hover_text("The ceiling: maximum output level");
                            ui.horizontal(|ui| {
                                param_toggle(ui, &setter, &params.dc_filter, "DC", theme::ACTIVE).on_hover_text("Filter DC offset");
                                param_toggle(ui, &setter, &params.sidechain_trigger, "SC", theme::ACTIVE).on_hover_text("Trigger from the external side chain");
                                param_toggle(ui, &setter, &params.unity_gain, "Unity", theme::ACCENT).on_hover_text("Unity Gain: listen to the limiting at the original level");
                                param_toggle(ui, &setter, &params.audition, "Delta", theme::WARN).on_hover_text("Audition Limiting: hear only what is removed");
                            });
                        });
                    });
            }

            // Main area: gain, advanced panel, display, meters
            let main = Rect::from_min_max(pos2(full.min.x + 6.0, top.max.y + 4.0), pos2(full.max.x - 6.0, bottom.min.y - 4.0));
            let loud_w = if nd.meter_scale == MeterScale::Loudness { meters::LOUDNESS_WIDTH } else { 0.0 };
            let meter_w = if nd.compact { 140.0 } else { 90.0 } + loud_w;
            let meters_rect = Rect::from_min_max(pos2(main.max.x - meter_w, main.min.y), main.max);
            let gain_rect = Rect::from_min_size(main.min, vec2(70.0, main.height()));

            let mut gain_ui = ui.new_child(UiBuilder::new().max_rect(gain_rect).layout(Layout::top_down(Align::Center)));
            vertical_slider(
                &mut gain_ui,
                &setter,
                &params.gain,
                &[&params.output],
                vec2(62.0, gain_rect.height() - 34.0),
                theme::ACCENT,
                "GAIN",
            )
            .on_hover_text("Drives the limiter. Alt+drag lowers the output by the same amount");
            if toggle_button(&mut gain_ui, nd.advanced_open, "Advanced", theme::ACTIVE).clicked() {
                nd.advanced_open = !nd.advanced_open;
            }

            let mut left = gain_rect.max.x + 6.0;
            if nd.advanced_open {
                let adv = Rect::from_min_max(pos2(left, main.min.y), pos2(left + 236.0, main.max.y));
                let mut adv_ui = ui.new_child(UiBuilder::new().max_rect(adv));
                egui::Frame::new().fill(theme::PANEL).corner_radius(8).inner_margin(egui::Margin::same(8)).show(&mut adv_ui, |ui| {
                    ui.set_min_size(adv.size() - vec2(16.0, 16.0));
                    advanced(ui, &setter, &params);
                });
                left = adv.max.x + 6.0;
            }

            if !nd.compact {
                let display_rect = Rect::from_min_max(pos2(left, main.min.y), pos2(meters_rect.min.x - 6.0, main.max.y));
                if display_rect.width() > 40.0 {
                    display::draw(&ui.painter_at(display_rect), display_rect, &self.ui.history, nd.display_mode, nd.meter_scale);
                }
            }
            meters::draw(ui, meters_rect, &params, &shared, &mut self.ui, &nd);

            if nd != d {
                if let Ok(mut s) = params.display.write() {
                    *s = nd;
                }
            }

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

        let animating = !self.ui.output.iter().all(Ballistics::is_idle) || self.ui.gain.level > 0.01 || self.undo.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn advanced(ui: &mut egui::Ui, setter: &ParamSetter, params: &CanopyParams) {
    ui.label(RichText::new("STYLE").size(10.0).color(theme::TEXT_DIM));
    let current = params.style.value();
    ComboBox::from_id_salt("style")
        .width(200.0)
        .selected_text(RichText::new(current.name()).strong())
        .show_ui(ui, |ui| {
            for s in Style::ALL {
                if ui.selectable_label(s == current, s.name()).on_hover_text(s.description()).clicked() {
                    set_param(setter, &params.style, s);
                }
            }
        });
    ui.label(RichText::new(current.description()).size(10.0).color(theme::TEXT_DIM));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add(Knob::new(&params.lookahead, setter, "LOOKAHEAD").diameter(44.0));
        ui.add(Knob::new(&params.attack, setter, "ATTACK").diameter(44.0));
        ui.add(Knob::new(&params.release, setter, "RELEASE").diameter(44.0));
    });
    ui.add_space(6.0);
    ui.label(RichText::new("CHANNEL LINK").size(10.0).color(theme::TEXT_DIM));
    ui.horizontal(|ui| {
        ui.add(Knob::new(&params.link_transient, setter, "TRANSIENTS").diameter(44.0))
            .on_hover_text("Linking for the fast transient stage (less than 100% often works well)");
        ui.add(Knob::new(&params.link_release, setter, "RELEASE").diameter(44.0))
            .on_hover_text("Linking for the slower release stage (start at 100%)");
    });
}
