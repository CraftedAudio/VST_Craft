//! The Kiln editor.

mod bands;
mod display;

use crate::params::{BandParams, KilnParams, Style};
use crate::shared::Shared;
use craft_gui::history::History;
use craft_gui::meter::Ballistics;
use craft_gui::presets::{ExtraState, PresetBrowser};
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{enum_combo, param_toggle, set_param, toggle_button};
use craft_gui::Knob;
use craft_mod::{ModHandle, ModUi, MAX_XY};
use egui::{pos2, vec2, Align, Align2, CornerRadius, Layout, Rect, Response, RichText, Stroke, Ui, UiBuilder};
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
const CONTROLS_HEIGHT: f32 = 150.0;
const MOD_HEIGHT: f32 = 206.0;
const METER_WIDTH: f32 = 28.0;
/// The smallest window: room for the display above the band controls and the sources.
pub const MIN_SIZE: egui::Vec2 = egui::vec2(980.0, 660.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(1000.0, 700.0), 0.0)
}

pub fn create(params: Arc<KilnParams>, shared: Arc<Shared>, mods: Arc<ModHandle>, state: Arc<EguiEditorState>) -> Option<EguiEditor<KilnEditor>> {
    let hint = ResizeHint { can_resize: true, can_resize_horizontally: true, can_resize_vertically: true, ..Default::default() };
    let repaint = shared.repaint.clone();
    let extra: Arc<dyn ExtraState> = mods.clone();
    let history = History::new(params.as_ref()).with_extra(extra.clone());
    let presets = PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS)
        .with_extra(extra, Some(crate::factory::factory_state));
    let root = craft_gui::presets::plugin_dir(crate::factory::PLUGIN);
    let mut mod_ui = ModUi::new(mods, root);
    let d = params.display.read().map(|d| *d).unwrap_or_default();
    mod_ui.show_all = d.show_all_sources;
    mod_ui.auto_collapse = d.auto_collapse;
    mod_ui.show_flow = d.show_flow;
    mod_ui.band_inputs = bands::count(&params) as u8;
    if cfg!(debug_assertions) {
        // FP_EXPAND=1 (the first source), xlfo, eg, ef or midi
        if let Ok(v) = std::env::var("FP_EXPAND") {
            use craft_mod::patch::Kind;
            let kind = match v.to_lowercase().as_str() {
                "xlfo" => Some(Kind::Xlfo),
                "eg" => Some(Kind::Eg),
                "ef" => Some(Kind::Ef),
                "midi" => Some(Kind::Midi),
                _ => None,
            };
            mod_ui.expand_first(kind);
        }
    }
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Kiln").with_resize_hint(hint),
        KilnEditor {
            params,
            shared,
            gui: None,
            spectrum: None,
            analyzer: Analyzer::default(),
            display: display::DisplayState::default(),
            meters: Default::default(),
            history,
            presets,
            mods: mod_ui,
            show_io: false,
            last_frame: Instant::now(),
        },
    )
}

pub struct KilnEditor {
    params: Arc<KilnParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    spectrum: Option<Consumer<f32>>,
    analyzer: Analyzer,
    display: display::DisplayState,
    meters: [Ballistics; 2],
    history: History,
    presets: PresetBrowser,
    mods: ModUi,
    show_io: bool,
    last_frame: Instant,
}

impl NiceEguiApp for KilnEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        if self.spectrum.is_none() {
            self.spectrum = self.shared.spectrum.lock().ok().and_then(|mut s| s.take());
        }
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.shared.set_audition(None);
        if let Some(s) = self.spectrum.take() {
            if let Ok(mut slot) = self.shared.spectrum.lock() {
                *slot = Some(s);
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
        ResizableWindow::new("kiln").min_size(MIN_SIZE).show(ui, |ui| {
            let setter = gui.param_setter();
            self.mods.begin_frame(ui);
            self.mods.band_inputs = bands::count(&params) as u8;
            self.display.overlays.clear();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP_BAR));
            let bottom = Rect::from_min_max(pos2(full.min.x, full.max.y - BOTTOM_BAR), full.max);
            let mod_rect = Rect::from_min_max(pos2(full.min.x + 8.0, bottom.min.y - 2.0 - MOD_HEIGHT), pos2(full.max.x - 8.0, bottom.min.y - 2.0));
            let controls = Rect::from_min_max(pos2(full.min.x + 8.0, mod_rect.min.y - 6.0 - CONTROLS_HEIGHT), pos2(full.max.x - 8.0, mod_rect.min.y - 6.0));
            let display = Rect::from_min_max(pos2(full.min.x, top.max.y), pos2(full.max.x - METER_WIDTH, controls.min.y - 6.0));
            let meter = Rect::from_min_max(pos2(display.max.x, display.min.y), pos2(full.max.x, display.max.y - 18.0));

            self.top_bar(ui, top, &gui, &params);
            ui.painter().rect_filled(controls, 8.0, theme::PANEL);
            let mut c_ui = ui.new_child(UiBuilder::new().max_rect(controls.shrink2(vec2(12.0, 6.0))).layout(Layout::left_to_right(Align::Center)));
            self.band_controls(&mut c_ui, &setter, &params, &shared);
            let xy: [(&FloatParam, &FloatParam); MAX_XY] = std::array::from_fn(|k| (&params.xy[k].x, &params.xy[k].y));
            self.mods.section(ui, mod_rect, &setter, &xy);
            self.bottom_bar(ui, bottom, &setter, &params, &shared);

            let mut d_ui = ui.new_child(UiBuilder::new().max_rect(display));
            display::show(&mut d_ui, &setter, &params, &mut self.display, &mut self.mods, &self.analyzer, shared.sample_rate());
            draw_meter(ui, meter, &self.meters, if shared.is_stereo() { 2 } else { 1 });

            self.mods.end_frame(ui);
            shared.set_audition(self.mods.audition);
            self.sync_display_settings();

            let (interacted, busy) = ui.input(|i| {
                (
                    i.pointer.any_released() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
                    i.pointer.any_down(),
                )
            });
            if interacted {
                self.history.touch();
            }
            if !busy && !self.display.is_busy() && !self.mods.is_busy() {
                self.history.commit_if_changed();
            }
        });

        let animating = !self.analyzer.is_idle() || !self.meters.iter().all(Ballistics::is_idle) || self.history.is_pending();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl KilnEditor {
    fn update(&mut self, dt: f32) {
        if let Some(s) = &mut self.spectrum {
            self.analyzer.feed(s);
        }
        let settings = AnalysisSettings { resolution: 4096, speed: 2, tilt: 4.5, freeze: false };
        self.analyzer.update(&settings, self.shared.sample_rate.load(Ordering::Relaxed), dt);
        for c in 0..2 {
            let peak = self.shared.output_peak[c].swap(0.0, Ordering::Relaxed);
            self.meters[c].update(20.0 * (peak + 1e-9).log10(), dt);
        }
    }

    fn sync_display_settings(&mut self) {
        let Ok(mut d) = self.params.display.write() else { return };
        let next = crate::params::DisplaySettings { show_all_sources: self.mods.show_all, auto_collapse: self.mods.auto_collapse, show_flow: self.mods.show_flow, ..*d };
        if next != *d {
            *d = next;
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &KilnParams) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        ui.label(RichText::new("KILN").color(theme::ACCENT).strong().size(15.0));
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

    /// A knob that is also a modulation target (and its pan ring, if any).
    fn knob<'a>(&mut self, ui: &mut Ui, mut k: Knob<'a>, key: &str, d: f32, ring: Option<(&'a FloatParam, String)>) -> Response {
        k = k.diameter(d).modulation(self.mods.knob(key));
        if let Some((r, _)) = &ring {
            k = k.pan_ring(r);
        }
        let resp = ui.add(k);
        if let Some((r, ring_key)) = ring {
            // The ring's drop area: the top of the knob
            let strip = Rect::from_min_max(resp.rect.min, pos2(resp.rect.max.x, resp.rect.min.y + 11.0));
            self.mods.target(ui, &ring_key, strip);
            if let Some((off, c)) = self.mods.knob(&ring_key) {
                let center = pos2(resp.rect.center().x, resp.rect.top() + 8.0 + d / 2.0);
                let rr = d / 2.0 + 6.5;
                let norm = r.unmodulated_normalized_value();
                let a = |n: f32| std::f32::consts::PI * (0.75 + 1.5 * n.clamp(0.0, 1.0));
                ui.painter().add(egui::Shape::line(arc(center, rr, a(norm), a(norm + off)), Stroke::new(2.0, c)));
            }
        }
        self.mods.target(ui, key, resp.rect);
        resp
    }

    fn band_controls(&mut self, ui: &mut Ui, setter: &ParamSetter, params: &KilnParams, shared: &Shared) {
        let n = bands::count(params);
        let selection = self.display.selection(n);
        let primary = if selection.contains(&self.display.primary) { self.display.primary } else { selection[0] };
        let others: Vec<usize> = selection.iter().copied().filter(|&k| k != primary).collect();
        let b = &params.bands[primary];
        let group = |f: fn(&BandParams) -> &FloatParam| -> Vec<&FloatParam> { others.iter().map(|&k| f(&params.bands[k])).collect() };
        let key = |base: &str| format!("{base}_{}", primary + 1);
        let stereo = shared.is_stereo();
        ui.spacing_mut().item_spacing.x = 12.0;
        let small = 44.0;

        ui.vertical(|ui| {
            let title = if selection.len() > 1 { format!("{} bands", selection.len()) } else { format!("Band {}", primary + 1) };
            ui.label(RichText::new(title).strong().color(theme::ACCENT));
            let on = b.enabled.value();
            if toggle_button(ui, on, if on { "Enabled" } else { "Bypassed" }, theme::OK).on_hover_text("Bypass the selected bands").clicked() {
                selection.iter().for_each(|&k| set_param(setter, &params.bands[k].enabled, !on));
            }
            if n > 1 && ui.button("Remove").on_hover_text("Remove the selected bands").clicked() {
                let mut sorted = selection.clone();
                sorted.sort_unstable_by(|a, b| b.cmp(a));
                // Removing several bands at once happens over frames; remove the highest here
                if let Some(&k) = sorted.first() {
                    bands::remove(setter, params, &mut self.mods, k);
                    self.display.select_only(k.saturating_sub(1));
                }
            }
        });
        self.knob(ui, Knob::new(&b.mix, setter, "MIX").linked(group(|p| &p.mix)), &key("mix"), small, None).on_hover_text("Dry/distorted balance of the band");
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                self.knob(ui, Knob::new(&b.feedback, setter, "FEEDBACK").linked(group(|p| &p.feedback)), &key("fb"), small, None)
                    .on_hover_text("Feeds the distorted band back into its input");
                self.knob(ui, Knob::new(&b.feedback_freq, setter, "FREQ").linked(group(|p| &p.feedback_freq)), &key("fbfreq"), 36.0, None)
                    .on_hover_text("The ringing frequency of the feedback loop");
            });
        });
        self.knob(ui, Knob::new(&b.dynamics, setter, "DYNAMICS").linked(group(|p| &p.dynamics)).bipolar(), &key("dyn"), small, None)
            .on_hover_text("Left: gating/expansion. Right: pumping compression");

        // Style menu, grouped by family
        ui.vertical(|ui| {
            ui.label(RichText::new("STYLE").size(10.0).color(theme::TEXT_DIM));
            let current = b.style.value();
            ui.menu_button(RichText::new(format!("{}  v", current.name())).strong().color(theme::ACCENT), |ui| {
                for family in Style::FAMILIES {
                    ui.menu_button(family, |ui| {
                        for s in Style::all().filter(|s| s.family() == family) {
                            if ui.selectable_label(s == current, s.name()).clicked() {
                                selection.iter().for_each(|&k| set_param(setter, &params.bands[k].style, s));
                                ui.close();
                            }
                        }
                    });
                }
            });
            ui.label(RichText::new(current.family()).size(10.0).color(theme::TEXT_DIM));
        });
        let ring = stereo.then(|| (&b.drive_pan, key("drivepan")));
        self.knob(ui, Knob::new(&b.drive, setter, "DRIVE").linked(group(|p| &p.drive)), &key("drive"), 64.0, ring)
            .on_hover_text("How hard the band is driven; the output level follows automatically. Ring: drive balance");

        ui.vertical(|ui| {
            ui.label(RichText::new("TONE").size(10.0).color(theme::TEXT_DIM));
            ui.horizontal(|ui| {
                self.knob(ui, Knob::new(&b.bass, setter, "BASS").linked(group(|p| &p.bass)).bipolar(), &key("bass"), 34.0, None);
                self.knob(ui, Knob::new(&b.mid, setter, "MID").linked(group(|p| &p.mid)).bipolar(), &key("mid"), 34.0, None);
                self.knob(ui, Knob::new(&b.treble, setter, "TREBLE").linked(group(|p| &p.treble)).bipolar(), &key("treble"), 34.0, None);
                self.knob(ui, Knob::new(&b.presence, setter, "PRESENCE").linked(group(|p| &p.presence)).bipolar(), &key("presence"), 34.0, None);
            });
        });
        let ring = stereo.then(|| (&b.level_pan, key("levelpan")));
        self.knob(ui, Knob::new(&b.level, setter, "LEVEL").linked(group(|p| &p.level)).bipolar(), &key("level"), 56.0, ring)
            .on_hover_text("Band output level. Ring: left/right (or mid/side) balance");
    }

    fn bottom_bar(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, params: &KilnParams, shared: &Shared) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        ui.label(RichText::new("High Quality").size(11.0).color(theme::TEXT_DIM));
        enum_combo(&mut ui, "quality", setter, &params.quality, 96.0);
        let latency = shared.latency.load(Ordering::Relaxed) as f64 / shared.sample_rate() * 1000.0;
        ui.label(RichText::new(format!("{latency:.1} ms")).size(10.0).color(theme::TEXT_DIM)).on_hover_text("Plugin latency");
        let mut d = params.display.read().map(|d| *d).unwrap_or_default();
        if toggle_button(&mut ui, d.analyzer, "Analyzer", theme::ACTIVE).on_hover_text("The output spectrum in the display").clicked() {
            d.analyzer = !d.analyzer;
            if let Ok(mut s) = params.display.write() {
                *s = d;
            }
        }
        if shared.sidechain.load(Ordering::Relaxed) {
            ui.label(RichText::new("Side chain connected").size(10.0).color(theme::OK));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            param_toggle(ui, setter, &params.bypass, "Bypass", theme::WARN);
            let label = format!("In {:+.1}  Out {:+.1}  Mix {:.0}%", params.input_level.value(), params.output_level.value(), params.mix.value());
            let r = toggle_button(ui, self.show_io, &label, theme::ACTIVE);
            if r.clicked() {
                self.show_io = !self.show_io;
            }
            if self.show_io {
                let stereo = shared.is_stereo();
                let area = egui::Area::new(egui::Id::unique("kiln_io"))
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
                                    param_toggle(ui, setter, &params.unrestricted_feedback, "Unrestricted FB", theme::WARN)
                                        .on_hover_text("Let feedback self-oscillate even when the input is silent");
                                    enum_combo(ui, "channel_mode", setter, &params.channel_mode, 80.0);
                                });
                                ui.horizontal(|ui| {
                                    let input = Knob::new(&params.input_level, setter, "INPUT").bipolar().reverse_linked([&params.output_level]);
                                    let output = Knob::new(&params.output_level, setter, "OUTPUT").bipolar().reverse_linked([&params.input_level]);
                                    self.knob(ui, input, "in_level", 50.0, stereo.then(|| (&params.input_pan, "in_pan".to_string())))
                                        .on_hover_text("Input level (ring: pan). Alt+drag moves the output the other way");
                                    self.knob(ui, output, "out_level", 50.0, stereo.then(|| (&params.output_pan, "out_pan".to_string()))).on_hover_text("Output level (ring: pan)");
                                    self.knob(ui, Knob::new(&params.mix, setter, "MIX"), "mix", 50.0, None);
                                });
                            });
                    });
                self.display.overlays.push(area.response.rect);
            }
        });
    }
}

fn arc(center: egui::Pos2, r: f32, a0: f32, a1: f32) -> Vec<egui::Pos2> {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let steps = ((a1 - a0) * 12.0).ceil().max(2.0) as usize;
    (0..=steps).map(|i| center + r * egui::Vec2::angled(a0 + (a1 - a0) * i as f32 / steps as f32)).collect()
}

fn draw_meter(ui: &mut Ui, rect: Rect, meters: &[Ballistics; 2], channels: usize) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::DISPLAY_BG);
    let scale = craft_gui::meter::MeterScale { top_db: 0.0, range_db: 60.0 };
    craft_gui::meter::draw_level(&painter, rect.shrink2(vec2(4.0, 8.0)), scale, &meters[..channels], &[]);
}
