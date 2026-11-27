//! The Latch editor.

mod display;
mod expert;

use crate::params::{LatchParams, Style};
use crate::shared::{LevelFrame, Shared};
use egui::{pos2, vec2, Align, Align2, ComboBox, CornerRadius, Layout, Rect, RichText, Stroke, Ui, UiBuilder};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{enum_combo, param_toggle, set_param, toggle_button};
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
const EXPERT_HEIGHT: f32 = 92.0;
const SIDE_WIDTH: f32 = 200.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(940.0, 520.0), 0.0)
}

pub fn create(params: Arc<LatchParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<LatchEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Latch").with_resize_hint(hint),
        LatchEditor {
            params,
            shared,
            gui: None,
            levels: None,
            history: display::History::default(),
            meters: display::Meters::default(),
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

pub struct LatchEditor {
    params: Arc<LatchParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    levels: Option<Consumer<LevelFrame>>,
    history: display::History,
    meters: display::Meters,
    detector_db: f32,
    undo: UndoHistory,
    presets: PresetBrowser,
    show_io: bool,
    last_frame: Instant,
}

impl NiceEguiApp for LatchEditor {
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
        self.update(dt);

        let params = self.params.clone();
        let shared = self.shared.clone();
        ResizableWindow::new("latch").min_size(vec2(820.0, 440.0)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let expert = params.expert.value();
            let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP_BAR));
            let bottom = Rect::from_min_max(pos2(full.min.x, full.max.y - BOTTOM_BAR), full.max);
            let expert_h = if expert { EXPERT_HEIGHT } else { 0.0 };
            let main = Rect::from_min_max(pos2(full.min.x + 8.0, top.max.y + 4.0), pos2(full.max.x - 8.0, bottom.min.y - expert_h - 4.0));
            let left = Rect::from_min_max(main.min, pos2(main.min.x + SIDE_WIDTH * 0.6, main.max.y));
            let right = Rect::from_min_max(pos2(main.max.x - SIDE_WIDTH, main.min.y), main.max);
            let center = Rect::from_min_max(pos2(left.max.x + 8.0, main.min.y), pos2(right.min.x - 8.0, main.max.y));
            let toggles = Rect::from_min_max(pos2(center.min.x, center.max.y - 26.0), center.max);
            let meter = Rect::from_min_max(pos2(center.max.x - 34.0, center.min.y), pos2(center.max.x, toggles.min.y - 4.0));
            let display = Rect::from_min_max(center.min, pos2(meter.min.x - 6.0, toggles.min.y - 4.0));

            self.top_bar(ui, top, &gui, &params);

            // Dynamics on the left
            let style = params.style.value();
            let upward = style == Style::Upward;
            let mut l_ui = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Center)));
            let (threshold, ratio) = if upward { (&params.up_threshold, &params.up_ratio) } else { (&params.threshold, &params.ratio) };
            let ring = (self.detector_db > -100.0).then(|| threshold.preview_normalized(self.detector_db));
            l_ui.add(Knob::new(threshold, &setter, "THRESHOLD").meter(ring).diameter(72.0))
                .on_hover_text("Inner ring: the side chain level");
            l_ui.add(Knob::new(ratio, &setter, "RATIO").diameter(52.0))
                .on_hover_text("Above about 5:1 the expander acts more and more like a gate");
            l_ui.add(Knob::new(&params.range, &setter, "RANGE").diameter(52.0)).on_hover_text("The maximum gain change");

            // Display, meter and toggles
            let curve = display::Curve {
                style,
                threshold: threshold.value(),
                ratio: ratio.value(),
                range: params.range.value(),
                knee: params.knee.value(),
                detector_db: self.detector_db,
            };
            let show_history = params.display.read().map(|d| d.show_display).unwrap_or(true);
            display::draw(&ui.painter_at(display), display, &self.history, &curve, show_history);
            display::draw_meter(ui, meter, &mut self.meters);
            let mut t_ui = ui.new_child(UiBuilder::new().max_rect(toggles).layout(Layout::left_to_right(Align::Center)));
            param_toggle(&mut t_ui, &setter, &params.expert, "Expert", theme::ACTIVE)
                .on_hover_text("Side chain source, filtering and linking, and wet/dry levels. Off means none of these apply");
            t_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if toggle_button(ui, show_history, "Display", theme::ACTIVE).clicked() {
                    if let Ok(mut d) = params.display.write() {
                        d.show_display = !show_history;
                    }
                }
            });

            // Style and time controls on the right
            let mut r_ui = ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::top_down(Align::Min)));
            r_ui.label(RichText::new("STYLE").size(10.0).color(theme::TEXT_DIM));
            ComboBox::from_id_salt("style")
                .width(180.0)
                .selected_text(RichText::new(style.name()).strong().color(theme::ACCENT))
                .show_ui(&mut r_ui, |ui| {
                    for s in Style::ALL {
                        if ui.selectable_label(s == style, s.name()).on_hover_text(s.description()).clicked() {
                            set_param(&setter, &params.style, s);
                        }
                    }
                });
            r_ui.label(RichText::new(style.description()).size(10.0).color(theme::TEXT_DIM));
            r_ui.add_space(4.0);
            r_ui.horizontal(|ui| {
                ui.add(Knob::new(&params.attack, &setter, "ATTACK").diameter(44.0));
                ui.add(Knob::new(&params.release, &setter, "RELEASE").diameter(44.0));
                ui.add(Knob::new(&params.hold, &setter, "HOLD").diameter(44.0)).on_hover_text("Minimum time the gate stays fully open");
            });
            r_ui.horizontal(|ui| {
                ui.add(Knob::new(&params.knee, &setter, "KNEE").diameter(44.0));
                ui.add(Knob::new(&params.lookahead, &setter, "LOOKAHEAD").diameter(44.0).enabled(params.lookahead_on.value()))
                    .on_hover_text("Opens up to 10 ms before the level exceeds the threshold");
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    param_toggle(ui, &setter, &params.lookahead_on, "On", theme::ACTIVE)
                        .on_hover_text("Lookahead adds 10 ms latency; off (and no oversampling) is zero latency");
                });
            });

            if expert {
                let r = Rect::from_min_max(pos2(full.min.x + 8.0, bottom.min.y - EXPERT_HEIGHT), pos2(full.max.x - 8.0, bottom.min.y - 4.0));
                ui.painter().rect_filled(r, 8.0, theme::PANEL);
                let mut e_ui = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 6.0))).layout(Layout::left_to_right(Align::Center)));
                expert::show(&mut e_ui, &setter, &params, shared.is_stereo());
            }

            self.bottom_bar(ui, bottom, &setter, &params, &shared);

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

        let animating = !self.meters.is_idle() || !self.history.is_quiet() || self.undo.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl LatchEditor {
    fn update(&mut self, dt: f32) {
        if let Some(levels) = &mut self.levels {
            let n = levels.slots();
            if let Ok(chunk) = levels.read_chunk(n) {
                for f in chunk {
                    self.history.push(f);
                }
            }
        }
        let s = &self.shared;
        let to_db = |v: f32| 20.0 * (v + 1e-9).log10();
        let inp = s.input_peak.swap(0.0, Ordering::Relaxed);
        let out = s.output_peak.swap(0.0, Ordering::Relaxed);
        self.meters.input.update(to_db(inp), dt);
        self.meters.output.update(to_db(out), dt);
        if out > 1.0 {
            self.meters.clipped = true;
        }
        let g = s.gain_db.swap(0.0, Ordering::Relaxed);
        self.meters.gain.update(g.abs(), dt);
        let d = s.detector_db.swap(-150.0, Ordering::Relaxed);
        self.detector_db = d.max(self.detector_db - 40.0 * dt);
    }

    fn top_bar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &LatchParams) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        ui.label(RichText::new("LATCH").color(theme::ACCENT).strong().size(15.0));
        ui.add_space(12.0);
        if ui.add_enabled(self.undo.can_undo(), egui::Button::new("Undo")).clicked() {
            self.undo.undo(gui);
        }
        if ui.add_enabled(self.undo.can_redo(), egui::Button::new("Redo")).clicked() {
            self.undo.redo(gui);
        }
        let ab = if self.undo.active_ab == 0 { "A/B: A" } else { "A/B: B" };
        if toggle_button(&mut ui, self.undo.active_ab == 1, ab, theme::ACTIVE).clicked() {
            self.undo.toggle_ab(gui);
        }
        if ui.add_enabled(!self.undo.states_equal(), egui::Button::new("Copy")).clicked() {
            self.undo.copy_to_other();
        }
        ui.add_space(12.0);
        if self.presets.ui(&mut ui, gui, params).loaded {
            self.undo.touch();
        }
    }

    fn bottom_bar(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, params: &LatchParams, shared: &Shared) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        param_toggle(&mut ui, setter, &params.midi, "MIDI", theme::ACTIVE).on_hover_text("MIDI notes open the gate (a held note acts like a 0 dB side chain signal)");
        ui.label(RichText::new("Oversampling").size(11.0).color(theme::TEXT_DIM));
        enum_combo(&mut ui, "oversampling", setter, &params.oversampling, 52.0);
        ui.label(RichText::new("Channel Mode").size(11.0).color(theme::TEXT_DIM));
        enum_combo(&mut ui, "channel_mode", setter, &params.channel_mode, 86.0);
        let latency = shared.latency.load(Ordering::Relaxed) as f64 / shared.sample_rate() * 1000.0;
        ui.label(RichText::new(format!("{latency:.1} ms")).size(10.0).color(theme::TEXT_DIM)).on_hover_text("Plugin latency");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            param_toggle(ui, setter, &params.bypass, "Bypass", theme::WARN);
            let label = format!("In {:+.1}  Out {:+.1}", params.input_level.value(), params.output_level.value());
            let r = toggle_button(ui, self.show_io, &label, theme::ACTIVE);
            if r.clicked() {
                self.show_io = !self.show_io;
            }
            if self.show_io {
                let stereo = shared.is_stereo();
                egui::Area::new(egui::Id::unique("latch_io"))
                    .pivot(Align2::RIGHT_BOTTOM)
                    .fixed_pos(pos2(r.rect.right(), r.rect.top() - 6.0))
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
                            });
                    });
            }
        });
    }
}
