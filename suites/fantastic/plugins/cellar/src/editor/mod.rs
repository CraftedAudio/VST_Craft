//! The Cellar editor.

mod display;
mod settings;

use crate::engine::curve::DecayCurve;
use crate::engine::rooms::{self, ROOMS};
use crate::params::{AnalyzerMode, CellarParams, Style, Sync};
use crate::shared::{Shared, Streams};
use egui::{pos2, vec2, Align, Align2, ComboBox, CornerRadius, Layout, Rect, RichText, Stroke, Ui, UiBuilder};
use craft_gui::history::History;
use craft_gui::meter::Ballistics;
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
const CONTROLS_HEIGHT: f32 = 178.0;
const METER_WIDTH: f32 = 28.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(1000.0, 640.0), 0.0)
}

pub fn create(params: Arc<CellarParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<CellarEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let history = History::new(params.as_ref());
    let global = settings::load();
    let mut presets = PresetBrowser::new(
        crate::factory::PLUGIN,
        env!("CARGO_PKG_VERSION"),
        crate::factory::FACTORY,
        crate::factory::NOT_IN_PRESETS,
    );
    presets.set_locked(global.lock_mix.then_some(crate::factory::LOCKED_BY_LOCK_MIX));
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Cellar").with_resize_hint(hint),
        CellarEditor {
            params,
            shared,
            gui: None,
            streams: None,
            analyzers: Default::default(),
            display: display::DisplayState::default(),
            meters: Default::default(),
            history,
            presets,
            global,
            show_io: false,
            freeze_held: None,
            last_frame: Instant::now(),
        },
    )
}

pub struct CellarEditor {
    params: Arc<CellarParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    streams: Option<Streams>,
    /// Input, output and wet analyzers.
    analyzers: [Analyzer; 3],
    display: display::DisplayState,
    meters: [Ballistics; 2],
    history: History,
    presets: PresetBrowser,
    global: settings::GlobalSettings,
    show_io: bool,
    /// When Freeze was pressed, and whether it was off before (for press-and-hold freezing).
    freeze_held: Option<(Instant, bool)>,
    last_frame: Instant,
}

impl NiceEguiApp for CellarEditor {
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
        ResizableWindow::new("cellar").min_size(vec2(860.0, 540.0)).show(ui, |ui| {
            let setter = gui.param_setter();
            self.display.overlays.clear();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP_BAR));
            let bottom = Rect::from_min_max(pos2(full.min.x, full.max.y - BOTTOM_BAR), full.max);
            let controls = Rect::from_min_max(pos2(full.min.x + 8.0, top.max.y + 2.0), pos2(full.max.x - 8.0, top.max.y + 2.0 + CONTROLS_HEIGHT));
            let display = Rect::from_min_max(pos2(full.min.x, controls.max.y + 6.0), pos2(full.max.x - METER_WIDTH, bottom.min.y));
            let meter = Rect::from_min_max(pos2(display.max.x, display.min.y), pos2(full.max.x, display.max.y - 18.0));

            self.top_bar(ui, top, &gui, &params);
            ui.painter().rect_filled(controls, 8.0, theme::PANEL);
            let mut c_ui = ui.new_child(UiBuilder::new().max_rect(controls.shrink2(vec2(10.0, 6.0))).layout(Layout::left_to_right(Align::Center)));
            self.controls(&mut c_ui, &setter, &params, &shared);
            self.bottom_bar(ui, bottom, &setter, &params, &shared);

            let sr = shared.sample_rate();
            let curve = DecayCurve::new(&crate::curve_settings(&params, params.space.value(), params.decay_rate.value()), sr);
            let mut d_ui = ui.new_child(UiBuilder::new().max_rect(display));
            display::show(&mut d_ui, &setter, &params, &mut self.display, &self.analyzers, &curve, sr, dt);
            draw_meter(ui, meter, &self.meters, if shared.is_stereo() { 2 } else { 1 });

            let (interacted, busy) = ui.input(|i| {
                (
                    i.pointer.any_released() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
                    i.pointer.any_down(),
                )
            });
            if interacted {
                self.history.touch();
            }
            if !busy && !self.display.is_busy() {
                self.history.commit_if_changed();
            }
        });

        let animating = self.analyzers.iter().any(|a| !a.is_idle()) || !self.meters.iter().all(Ballistics::is_idle) || self.history.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl CellarEditor {
    fn update(&mut self, dt: f32) {
        if let Some(s) = &mut self.streams {
            let [input, output, wet] = &mut self.analyzers;
            input.feed(&mut s.input);
            output.feed(&mut s.output);
            wet.feed(&mut s.wet);
        }
        let settings = AnalysisSettings {
            resolution: 4096,
            speed: 2,
            tilt: 4.5,
            freeze: false,
        };
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        for a in &mut self.analyzers {
            a.update(&settings, sr, dt);
        }
        for c in 0..2 {
            let peak = self.shared.output_peak[c].swap(0.0, Ordering::Relaxed);
            self.meters[c].update(20.0 * (peak + 1e-9).log10(), dt);
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &CellarParams) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        ui.label(RichText::new("CELLAR").color(theme::ACCENT).strong().size(15.0));
        ui.add_space(12.0);
        if ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked() {
            self.history.undo(gui);
        }
        if ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked() {
            self.history.redo(gui);
        }
        let ab = if self.history.active_ab == 0 { "A/B: A" } else { "A/B: B" };
        if toggle_button(&mut ui, self.history.active_ab == 1, ab, theme::ACTIVE).clicked() {
            self.history.toggle_ab(gui);
        }
        if ui.add_enabled(!self.history.states_equal(), egui::Button::new("Copy")).clicked() {
            self.history.copy_to_other();
        }
        ui.add_space(12.0);
        let r = self.presets.ui(&mut ui, gui, params);
        if let Some(o) = r.overlay {
            self.display.overlays.push(o);
        }
        if r.loaded {
            self.history.touch();
        }
    }

    fn controls(&mut self, ui: &mut Ui, setter: &ParamSetter, params: &CellarParams, shared: &Shared) {
        ui.spacing_mut().item_spacing.x = 10.0;
        let small = 46.0;
        let tempo = shared.tempo.load(Ordering::Relaxed) as f64;

        // Predelay (with tempo sync)
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sync").size(10.0).color(theme::TEXT_DIM));
                enum_combo(ui, "predelay_sync", setter, &params.predelay_sync, 46.0);
            });
            if params.predelay_sync.value() == Sync::Off {
                ui.add(Knob::new(&params.predelay, setter, "PREDELAY").diameter(small));
            } else {
                ui.add(Knob::new(&params.predelay_offset, setter, "OFFSET").diameter(small))
                    .on_hover_text("Scales the synced predelay: 150% is dotted, 67% triplet");
                if let Some(ms) = crate::synced_ms(params.predelay_sync.value(), tempo) {
                    ui.label(RichText::new(format!("{:.0} ms", ms * params.predelay_offset.value() / 100.0)).size(10.0).color(theme::TEXT_DIM));
                }
            }
        });

        // Style above Character and Brightness
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let style = params.style.value();
                for (s, name, tip) in [
                    (Style::Modern, "Modern", "Natural, realistic spaces"),
                    (Style::Vintage, "Vintage", "Early digital reverb character with shimmer, best for large spaces"),
                    (Style::Plate, "Plate", "Fast build-up and a metallic plate sound"),
                ] {
                    if toggle_button(ui, style == s, name, theme::ACCENT).on_hover_text(tip).clicked() {
                        set_param(setter, &params.style, s);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(Knob::new(&params.character, setter, "CHARACTER").diameter(small))
                    .on_hover_text("From clean, to lively reflections and echoes, to a chorus-like modulated tail");
                ui.add(Knob::new(&params.brightness, setter, "BRIGHTNESS").diameter(small))
                    .on_hover_text("High frequency balance and how quickly the highs decay");
            });
        });
        ui.add(Knob::new(&params.distance, setter, "DISTANCE").diameter(small))
            .on_hover_text("Close: bright, pronounced early reflections. Far: slower build-up, more diffuse");

        // Space, with the decay time and the room shortcuts
        ui.vertical(|ui| {
            let space = ui.add(Knob::new(&params.space, setter, "SPACE").diameter(96.0));
            let room = rooms::at(params.space.value());
            let rate = params.decay_rate.value() / 100.0;
            let time = rooms::format_time(room.decay * rate);
            let painter = ui.painter();
            painter.text(
                pos2(space.rect.center().x, space.rect.top() + 4.0),
                Align2::CENTER_TOP,
                time,
                egui::FontId::proportional(13.0),
                theme::ACCENT,
            );
            ComboBox::from_id_salt("room")
                .width(96.0)
                .selected_text(room.name)
                .show_ui(ui, |ui| {
                    for (k, r) in ROOMS.iter().enumerate() {
                        if ui.selectable_label(r.name == room.name, format!("{}  ({})", r.name, rooms::format_time(r.decay))).clicked() {
                            set_param(setter, &params.space, rooms::position(k));
                        }
                    }
                })
                .response
                .on_hover_text("Jump to a room model");
        });
        ui.add(Knob::new(&params.decay_rate, setter, "DECAY RATE").diameter(small))
            .on_hover_text("Scales the room's decay time from 25% to 400%");
        ui.add(Knob::new(&params.thickness, setter, "THICKNESS").diameter(small))
            .on_hover_text("Density and subtle saturation: up is denser, down is airier");
        if shared.is_stereo() {
            ui.add(Knob::new(&params.width, setter, "STEREO WIDTH").diameter(small))
                .on_hover_text("0%: mono. 50%: maximum cross-feed. 100%: independent channels. Above: wider");
        }
        ui.add(Knob::new(&params.ducking, setter, "DUCKING").diameter(small))
            .on_hover_text("Lowers the reverb while the input is playing");

        // Auto gate
        ui.vertical(|ui| {
            param_toggle(ui, setter, &params.gate, "Auto Gate", theme::ACTIVE)
                .on_hover_text("Closes the reverb after the input stops, tuned for drums");
            enum_combo(ui, "gate_sync", setter, &params.gate_sync, 54.0);
            ui.add(
                Knob::new(&params.gate_time, setter, "HOLD")
                    .diameter(36.0)
                    .enabled(params.gate.value() && params.gate_sync.value() == Sync::Off),
            );
        });

        // Freeze, mix and lock mix
        ui.vertical(|ui| {
            let frozen = params.freeze.value();
            let r = toggle_button(ui, frozen, "Freeze", theme::ACTIVE)
                .on_hover_text("Endless decay of what is in the reverb now. Hold the button to freeze only while held");
            if r.is_pointer_button_down_on() && self.freeze_held.is_none() {
                self.freeze_held = Some((Instant::now(), frozen));
                set_param(setter, &params.freeze, !frozen);
            }
            if !r.is_pointer_button_down_on() {
                if let Some((t, was)) = self.freeze_held.take() {
                    // A long press only freezes while held
                    if t.elapsed() > Duration::from_millis(400) && !was {
                        set_param(setter, &params.freeze, false);
                    }
                }
            }
            ui.add(Knob::new(&params.mix, setter, "MIX").diameter(small));
            if toggle_button(ui, self.global.lock_mix, "Lock Mix", theme::ACCENT)
                .on_hover_text("Keep the mix when loading presets (remembered for new instances)")
                .clicked()
            {
                self.global.lock_mix = !self.global.lock_mix;
                settings::save(&self.global);
                self.presets.set_locked(self.global.lock_mix.then_some(crate::factory::LOCKED_BY_LOCK_MIX));
            }
        });
    }

    fn bottom_bar(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, params: &CellarParams, shared: &Shared) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        let mut d = params.display.read().map(|d| *d).unwrap_or_default();
        let before = d;
        ui.label(RichText::new("Analyzer").size(11.0).color(theme::TEXT_DIM));
        ComboBox::from_id_salt("analyzer_mode")
            .width(96.0)
            .selected_text(match d.analyzer {
                AnalyzerMode::ReverbPost => "Reverb+Post",
                AnalyzerMode::PrePost => "Pre+Post",
                AnalyzerMode::Off => "Off",
            })
            .show_ui(&mut ui, |ui| {
                ui.selectable_value(&mut d.analyzer, AnalyzerMode::ReverbPost, "Reverb+Post");
                ui.selectable_value(&mut d.analyzer, AnalyzerMode::PrePost, "Pre+Post");
                ui.selectable_value(&mut d.analyzer, AnalyzerMode::Off, "Off");
            });
        ui.label(RichText::new("Post EQ range").size(11.0).color(theme::TEXT_DIM));
        ComboBox::from_id_salt("post_range")
            .width(64.0)
            .selected_text(format!("±{} dB", d.post_range_db))
            .show_ui(&mut ui, |ui| {
                for r in [9.0, 18.0, 30.0] {
                    ui.selectable_value(&mut d.post_range_db, r, format!("±{r} dB"));
                }
            });
        if d != before {
            if let Ok(mut s) = params.display.write() {
                *s = d;
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            param_toggle(ui, setter, &params.bypass, "Bypass", theme::WARN);
            let label = format!("In {:+.1}  Out {:+.1}", params.input_level.value(), params.output_level.value());
            let r = toggle_button(ui, self.show_io, &label, theme::ACTIVE);
            if r.clicked() {
                self.show_io = !self.show_io;
            }
            if self.show_io {
                let stereo = shared.is_stereo();
                let area = egui::Area::new(egui::Id::unique("cellar_io"))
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
                                    let mut input = Knob::new(&params.input_level, setter, "INPUT").bipolar().diameter(50.0);
                                    let mut output = Knob::new(&params.output_level, setter, "OUTPUT").bipolar().diameter(50.0);
                                    if stereo {
                                        input = input.pan_ring(&params.input_pan);
                                        output = output.pan_ring(&params.output_pan);
                                    }
                                    ui.add(input).on_hover_text("Input level (ring: pan)");
                                    ui.add(output).on_hover_text("Output level (ring: pan)");
                                });
                            });
                    });
                self.display.overlays.push(area.response.rect);
            }
        });
    }
}

fn draw_meter(ui: &mut Ui, rect: Rect, meters: &[Ballistics; 2], channels: usize) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::DISPLAY_BG);
    let inner = rect.shrink2(vec2(4.0, 8.0));
    let scale = craft_gui::meter::MeterScale { top_db: 0.0, range_db: 60.0 };
    craft_gui::meter::draw_level(&painter, inner, scale, &meters[..channels], &[]);
}
