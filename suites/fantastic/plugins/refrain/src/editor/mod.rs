//! The Refrain editor.

mod delay_view;
mod filter_view;
mod settings;
mod taps;

use crate::params::{ChannelMode, PingPong, PitchRoute, ReadModeParam, RefrainParams, Sync};
use crate::shared::{Shared, Streams};
use craft_gui::history::History;
use craft_gui::meter::Ballistics;
use craft_gui::presets::{ExtraState, PresetBrowser};
use craft_gui::spectrum::{AnalysisSettings, Analyzer};
use craft_gui::theme::{self, with_alpha};
use craft_gui::widgets::{param_slider, param_toggle, set_param, toggle_button};
use craft_gui::Knob;
use craft_mod::{ModHandle, ModUi, MAX_XY};
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, Response, RichText, Stroke, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TOP_BAR: f32 = 32.0;
const BOTTOM_BAR: f32 = 34.0;
const DISPLAY_H: f32 = 236.0;
const CONTROLS_H: f32 = 164.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(egui::vec2(1000.0, 700.0), 0.0)
}

pub fn create(params: Arc<RefrainParams>, shared: Arc<Shared>, mods: Arc<ModHandle>, state: Arc<EguiEditorState>) -> Option<EguiEditor<RefrainEditor>> {
    let hint = ResizeHint { can_resize: true, can_resize_horizontally: true, can_resize_vertically: true, ..Default::default() };
    let repaint = shared.repaint.clone();
    let extra: Arc<dyn ExtraState> = mods.clone();
    let history = History::new(params.as_ref()).with_extra(extra.clone());
    let global = settings::load();
    let mut presets = PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS)
        .with_extra(extra, Some(crate::factory::factory_state));
    presets.set_locked(global.lock_mix.then_some(crate::factory::LOCKED_BY_LOCK_MIX));
    let root = craft_gui::presets::plugin_dir(crate::factory::PLUGIN);
    let mut mod_ui = ModUi::new(mods, root);
    let d = params.display.read().map(|d| *d).unwrap_or_default();
    mod_ui.show_all = d.show_all_sources;
    mod_ui.auto_collapse = d.auto_collapse;
    mod_ui.show_flow = d.show_flow;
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
        EguiNiceSettings::new().with_tile("Refrain").with_resize_hint(hint),
        RefrainEditor {
            params,
            shared,
            gui: None,
            streams: None,
            analyzer: Analyzer::default(),
            meters: Default::default(),
            history,
            presets,
            global,
            mods: mod_ui,
            delay: delay_view::DelayView::default(),
            filters: filter_view::FilterView::default(),
            overlays: Vec::new(),
            show_io: false,
            taps: Vec::new(),
            last_frame: Instant::now(),
        },
    )
}

pub struct RefrainEditor {
    params: Arc<RefrainParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    streams: Option<Streams>,
    analyzer: Analyzer,
    meters: [Ballistics; 2],
    history: History,
    presets: PresetBrowser,
    global: settings::GlobalSettings,
    mods: ModUi,
    delay: delay_view::DelayView,
    filters: filter_view::FilterView,
    overlays: Vec<Rect>,
    show_io: bool,
    /// Tap tempo clicks.
    taps: Vec<Instant>,
    last_frame: Instant,
}

impl NiceEguiApp for RefrainEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        if self.streams.is_none() {
            self.streams = self.shared.streams.lock().ok().and_then(|mut s| s.take());
        }
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.shared.audition.store(false, Ordering::Relaxed);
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
        ResizableWindow::new("refrain").min_size(vec2(940.0, 640.0)).show(ui, |ui| {
            let setter = gui.param_setter();
            self.mods.begin_frame(ui);
            let previous = std::mem::take(&mut self.overlays);
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let top = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOP_BAR));
            let bottom = Rect::from_min_max(pos2(full.min.x, full.max.y - BOTTOM_BAR), full.max);
            let displays = Rect::from_min_max(pos2(full.min.x + 8.0, top.max.y + 2.0), pos2(full.max.x - 8.0, top.max.y + 2.0 + DISPLAY_H));
            let split = displays.left() + displays.width() * 0.56;
            let delay_rect = Rect::from_min_max(displays.min, pos2(split - 4.0, displays.max.y));
            let filter_rect = Rect::from_min_max(pos2(split + 4.0, displays.min.y), displays.max);
            let controls = Rect::from_min_max(pos2(full.min.x + 8.0, displays.max.y + 6.0), pos2(full.max.x - 8.0, displays.max.y + 6.0 + CONTROLS_H));
            let mod_rect = Rect::from_min_max(pos2(full.min.x + 8.0, controls.max.y + 6.0), pos2(full.max.x - 8.0, bottom.min.y - 2.0));

            self.top_bar(ui, top, &gui, &params);
            ui.painter().rect_filled(controls, CornerRadius::same(8), theme::PANEL);
            let mut c_ui = ui.new_child(UiBuilder::new().max_rect(controls.shrink2(vec2(10.0, 6.0))).layout(Layout::left_to_right(Align::Min)));
            self.controls(&mut c_ui, &setter, &params, &shared);
            let xy: [(&FloatParam, &FloatParam); MAX_XY] = std::array::from_fn(|k| (&params.xy[k].x, &params.xy[k].y));
            self.mods.section(ui, mod_rect, &setter, &xy);
            self.bottom_bar(ui, bottom, &setter, &params, &shared);

            let mut d_ui = ui.new_child(UiBuilder::new().max_rect(delay_rect));
            delay_view::show(&mut d_ui, &setter, &params, &mut self.delay, &mut self.mods, &shared, &previous);
            let mut f_ui = ui.new_child(UiBuilder::new().max_rect(filter_rect));
            filter_view::show(&mut f_ui, &setter, &params, &mut self.filters, &mut self.mods, &self.analyzer, shared.sample_rate(), &previous);

            self.mods.end_frame(ui);
            shared.audition.store(self.mods.audition.is_some(), Ordering::Relaxed);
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
            if !busy && !self.delay.is_busy() && !self.filters.is_busy() && !self.mods.is_busy() {
                self.history.commit_if_changed();
            }
        });
        let animating = !self.analyzer.is_idle() || !self.meters.iter().all(Ballistics::is_idle) || self.history.is_pending() || !self.delay.history.is_empty();
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}

impl RefrainEditor {
    fn update(&mut self, dt: f32) {
        if let Some(s) = &mut self.streams {
            self.analyzer.feed(&mut s.wet);
            while let Ok(frame) = s.activity.pop() {
                self.delay.push(frame);
            }
        }
        let settings = AnalysisSettings { resolution: 4096, speed: 2, tilt: 4.5, freeze: false };
        self.analyzer.update(&settings, self.shared.sample_rate(), dt);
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

    fn top_bar(&mut self, ui: &mut Ui, rect: Rect, gui: &GuiContext, params: &RefrainParams) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        ui.label(RichText::new("REFRAIN").color(theme::ACCENT).strong().size(15.0));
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
            self.overlays.push(o);
        }
        if r.loaded {
            self.history.touch();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn knob(&mut self, ui: &mut Ui, setter: &ParamSetter, p: &FloatParam, key: &str, label: &str, d: f32, bipolar: bool, ring: Option<(&FloatParam, &str)>, color: Color32) -> Response {
        let mut k = Knob::new(p, setter, label).diameter(d).color(color).modulation(self.mods.knob(key));
        if bipolar {
            k = k.bipolar();
        }
        if let Some((r, _)) = ring {
            k = k.pan_ring(r);
        }
        let resp = ui.add(k);
        if let Some((_, ring_key)) = ring {
            // The ring's drop area: the top of the knob
            let strip = Rect::from_min_max(resp.rect.min, pos2(resp.rect.max.x, resp.rect.min.y + 11.0));
            self.mods.target(ui, ring_key, strip);
            if let Some((off, c)) = self.mods.knob(ring_key) {
                let center = pos2(resp.rect.center().x, resp.rect.top() + 8.0 + d / 2.0);
                let rr = d / 2.0 + 6.5;
                let norm = r_norm(ring.map(|r| r.0));
                let a = |n: f32| std::f32::consts::PI * (0.75 + 1.5 * n.clamp(0.0, 1.0));
                ui.painter().add(egui::Shape::line(arc(center, rr, a(norm), a(norm + off)), Stroke::new(2.0, c)));
            }
        }
        self.mods.target(ui, key, resp.rect);
        resp
    }

    fn group_title(ui: &mut Ui, text: &str) {
        ui.label(RichText::new(text).size(10.0).color(theme::TEXT_DIM).strong());
    }

    fn controls(&mut self, ui: &mut Ui, setter: &ParamSetter, p: &RefrainParams, shared: &Shared) {
        ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
        let stereo = shared.is_stereo();
        // Effects: click a knob to switch it on or off, drag for the amount
        ui.vertical(|ui| {
            Self::group_title(ui, "EFFECTS");
            ui.horizontal(|ui| {
                let effects: [(&BoolParam, &FloatParam, &str, &str, bool, &str); 5] = [
                    (&p.drive_on, &p.drive, "drive", "DRIVE", false, "Drives the delay's input into its saturation"),
                    (&p.lofi_on, &p.lofi, "lofi", "LO-FI", false, "Sample rate and bit depth reduction, from a vintage edge to total destruction"),
                    (&p.diffuse_on, &p.diffuse, "diffuse", "DIFFUSE", false, "Blurs the repeats: transients first, then a reverb-like wash"),
                    (&p.dynamics_on, &p.dynamics, "dynamics", "DYNAMICS", true, "Left: gating and expansion of the input. Right: pumping compression"),
                    (&p.pitch_on, &p.pitch, "pitch", "PITCH", true, "Pitch shifting, an octave down to an octave up (the shortest delay becomes 45 ms)"),
                ];
                for (on, amount, key, label, bipolar, tip) in effects {
                    let enabled = on.value();
                    ui.vertical(|ui| {
                        if key == "pitch" {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().button_padding = vec2(3.0, 1.0);
                                param_toggle(ui, setter, &p.pitch_mirror, "Mir", theme::ACTIVE).on_hover_text("Pitch Shift Mirroring: the right channel shifts the opposite way (chorus-like with small amounts)");
                                let in_loop = p.pitch_route.value() == PitchRoute::InLoop;
                                if toggle_button(ui, in_loop, if in_loop { "FB" } else { "Post" }, theme::ACTIVE)
                                    .on_hover_text("Pitch Shift Routing: in the feedback (each repeat shifts further) or after it (shifted once)")
                                    .clicked()
                                {
                                    set_param(setter, &p.pitch_route, if in_loop { PitchRoute::Out } else { PitchRoute::InLoop });
                                }
                            });
                        } else {
                            ui.add_space(22.0);
                        }
                        let color = if enabled { theme::ACCENT } else { theme::TEXT_DIM };
                        let r = self.knob(ui, setter, amount, key, label, 40.0, bipolar, None, color).on_hover_text(format!("{tip}\nClick to switch on or off, drag to set the amount"));
                        if r.clicked() && !ui.input(|i| i.modifiers.command) {
                            set_param(setter, on, !enabled);
                        }
                    });
                }
            });
        });
        ui.separator();

        // Delay time
        ui.vertical(|ui| {
            Self::group_title(ui, "DELAY");
            let synced = p.sync.value() != Sync::Off;
            ui.horizontal(|ui| {
                let r = param_toggle(ui, setter, &p.freeze, "Freeze", theme::ACTIVE).on_hover_text("Stop new input and loop what is in the delay, forever");
                self.mods.target(ui, "freeze", r.rect);
                ui.add_space(8.0);
                egui::ComboBox::from_id_salt("sync").width(64.0).selected_text(if synced { Sync::variants()[p.sync.value().to_index()] } else { "Free" }).show_ui(ui, |ui| {
                    for (k, name) in Sync::variants().iter().enumerate() {
                        let v = Sync::from_index(k);
                        let label = if v == Sync::Off { "Free (ms)" } else { name };
                        if ui.selectable_label(p.sync.value() == v, label).clicked() {
                            set_param(setter, &p.sync, v);
                        }
                    }
                })
                .response
                .on_hover_text("Delay Sync: lock the time to the host tempo (the knob becomes Offset, 50 to 200%)");
            });
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let (param, key) = if synced { (&p.offset, "offset") } else { (&p.time, "time") };
                    let r = self.knob(ui, setter, param, key, "", 74.0, synced, Some((&p.time_pan, "time_pan")), theme::ACCENT);
                    let ms = [shared.delay_ms[0].load(Ordering::Relaxed), shared.delay_ms[1].load(Ordering::Relaxed)];
                    let text = if (ms[0] - ms[1]).abs() > 0.5 { format!("{:.0} / {:.0} ms", ms[0], ms[1]) } else { format!("{:.0} ms", ms[0]) };
                    ui.painter().text(pos2(r.rect.center().x, r.rect.top() + 8.0 + 37.0 + 2.0), Align2::CENTER_TOP, text, FontId::proportional(10.0), theme::TEXT_DIM);
                    let r = r.on_hover_text("Delay time (ring: make the left or right side up to 400% longer)");
                    // Tap the DELAY label for the tempo
                    let label = ui.add(egui::Label::new(RichText::new("DELAY").size(11.0).color(if synced { theme::TEXT_DIM } else { theme::TEXT })).sense(egui::Sense::click()));
                    let label = label.on_hover_text("Tap a few times to set the delay time");
                    if label.clicked() && !synced {
                        let now = Instant::now();
                        self.taps.retain(|t| now.duration_since(*t) < Duration::from_secs(2));
                        self.taps.push(now);
                        if self.taps.len() >= 2 {
                            let span = now.duration_since(self.taps[0]).as_secs_f32() * 1000.0;
                            let interval = span / (self.taps.len() - 1) as f32;
                            set_param(setter, &p.time, interval.clamp(5.0, crate::params::MAX_TIME_MS));
                        }
                    }
                    let _ = r;
                });
                ui.vertical(|ui| {
                    let pp = p.ping_pong.value();
                    let label = match pp {
                        PingPong::Off => "Ping Pong",
                        PingPong::Left => "Ping Pong L",
                        PingPong::Right => "Ping Pong R",
                    };
                    if toggle_button(ui, pp != PingPong::Off, label, theme::ACTIVE).on_hover_text("Ping Pong: off, starting left, starting right").clicked() {
                        let next = match pp {
                            PingPong::Off => PingPong::Left,
                            PingPong::Left => PingPong::Right,
                            PingPong::Right => PingPong::Off,
                        };
                        set_param(setter, &p.ping_pong, next);
                    }
                    let tape = p.read_mode.value() == ReadModeParam::Tape;
                    if toggle_button(ui, true, if tape { "Tape" } else { "Stretch" }, theme::ACCENT)
                        .on_hover_text("Delay Read Mode. Tape: time changes bend the pitch like a tape echo. Stretch: the pitch stays the same")
                        .clicked()
                    {
                        set_param(setter, &p.read_mode, if tape { ReadModeParam::Stretch } else { ReadModeParam::Tape });
                    }
                });
            });
        });
        ui.separator();

        // Feedback
        ui.vertical(|ui| {
            Self::group_title(ui, "FEEDBACK");
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.add_space(18.0);
                    self.knob(ui, setter, &p.feedback, "feedback", "FEEDBACK", 54.0, false, Some((&p.feedback_pan, "fb_pan")), theme::ACCENT)
                        .on_hover_text("Feedback 0 to 200%: above 100% the repeats grow into the saturation (ring: per-side feedback)");
                });
                ui.vertical(|ui| {
                    ui.add_space(18.0);
                    param_toggle(ui, setter, &p.invert_l, "Inv L", theme::ACTIVE).on_hover_text("Invert the left feedback's polarity");
                    param_toggle(ui, setter, &p.invert_r, "Inv R", theme::ACTIVE).on_hover_text("Invert the right feedback's polarity");
                });
            });
            ui.label(RichText::new("CROSS").size(9.5).color(theme::TEXT_DIM));
            let r = param_slider(ui, setter, &p.cross, 110.0, theme::ACCENT).on_hover_text("Cross Feedback: mix between normal feedback and feedback to the other side");
            self.mods.target(ui, "cross", r.rect);
        });
        ui.separator();

        // Output
        ui.vertical(|ui| {
            Self::group_title(ui, "OUTPUT");
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    let ms = p.channel_mode.value() == ChannelMode::MidSide;
                    let ring = stereo.then_some((&p.wet_pan, "wet_pan"));
                    self.knob(ui, setter, &p.wet, "wet", "WET", 46.0, false, ring, theme::ACCENT)
                        .on_hover_text(if ms { "Wet level (ring: mid/side balance)" } else { "Wet level (ring: balance)" });
                });
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    if stereo {
                        ui.label(RichText::new("WIDTH").size(9.5).color(theme::TEXT_DIM));
                        let r = param_slider(ui, setter, &p.width, 92.0, theme::ACCENT).on_hover_text("Stereo Width: below 100% the input turns mono first, then the output");
                        self.mods.target(ui, "width", r.rect);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("MIX").size(9.5).color(theme::TEXT_DIM));
                        if toggle_button(ui, self.global.lock_mix, "Lock", theme::ACCENT).on_hover_text("Lock Mix: keep the mix when loading presets (remembered for new instances)").clicked() {
                            self.global.lock_mix = !self.global.lock_mix;
                            settings::save(&self.global);
                            self.presets.set_locked(self.global.lock_mix.then_some(crate::factory::LOCKED_BY_LOCK_MIX));
                        }
                    });
                    let r = param_slider(ui, setter, &p.mix, 92.0, theme::ACCENT).on_hover_text("Dry/wet mix (100% for send effects)");
                    self.mods.target(ui, "mix", r.rect);
                });
            });
        });
        ui.separator();

        // Ducking and tape character
        ui.vertical(|ui| {
            Self::group_title(ui, "DUCKING & TAPE");
            ui.horizontal(|ui| {
                self.knob(ui, setter, &p.duck, "duck", "DUCK", 34.0, false, None, theme::ACCENT).on_hover_text("Lowers the repeats while the input plays");
                self.knob(ui, setter, &p.duck_release, "duck_release", "RELEASE", 34.0, false, None, theme::ACCENT).on_hover_text("How fast the repeats come back");
            });
            ui.horizontal(|ui| {
                let tape = p.read_mode.value() == ReadModeParam::Tape;
                let color = if tape { theme::ACCENT } else { theme::TEXT_DIM };
                self.knob(ui, setter, &p.wow, "wow", "WOW", 34.0, false, None, color).on_hover_text("Wow and flutter of a tape transport (Tape mode)");
                self.knob(ui, setter, &p.age, "age", "AGE", 34.0, false, None, color).on_hover_text("An aging tape echo: head bump, duller highs, saturation and hiss in the loop (Tape mode)");
            });
        });
    }

    fn bottom_bar(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, p: &RefrainParams, shared: &Shared) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
        if shared.is_stereo() {
            let ms = p.channel_mode.value() == ChannelMode::MidSide;
            if toggle_button(&mut ui, ms, if ms { "Mid/Side" } else { "Left/Right" }, theme::ACTIVE).on_hover_text("Channel Mode: the delays process left and right, or mid and side").clicked() {
                set_param(setter, &p.channel_mode, if ms { ChannelMode::LeftRight } else { ChannelMode::MidSide });
            }
        }
        param_toggle(&mut ui, setter, &p.auto_mute, "Auto Mute Self-Osc", theme::ACTIVE).on_hover_text("Mutes ringing filters when the input to the filters goes silent");
        let mut d = p.display.read().map(|d| *d).unwrap_or_default();
        if toggle_button(&mut ui, d.analyzer, "Analyzer", theme::ACTIVE).on_hover_text("The wet spectrum in the filter display").clicked() {
            d.analyzer = !d.analyzer;
            if let Ok(mut s) = p.display.write() {
                *s = d;
            }
        }
        if shared.sidechain.load(Ordering::Relaxed) {
            ui.label(RichText::new("Side chain connected").size(10.0).color(theme::OK));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            draw_meter(ui, &self.meters, if shared.is_stereo() { 2 } else { 1 });
            param_toggle(ui, setter, &p.bypass, "Bypass", theme::WARN);
            let label = format!("In {:+.1}  Out {:+.1}", p.input_level.value(), p.output_level.value());
            let r = toggle_button(ui, self.show_io, &label, theme::ACTIVE).on_hover_text("Input and output level and pan of the wet signal");
            if r.clicked() {
                self.show_io = !self.show_io;
            }
            if self.show_io {
                let stereo = shared.is_stereo();
                let area = egui::Area::new(egui::Id::unique("refrain_io"))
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
                                    let ring_in = stereo.then_some((&p.input_pan, "in_pan"));
                                    let ring_out = stereo.then_some((&p.output_pan, "out_pan"));
                                    self.knob(ui, setter, &p.input_level, "in_level", "INPUT", 50.0, true, ring_in, theme::ACCENT)
                                        .on_hover_text("Wet input level (ring: pan). Raise it and lower the output to drive the filters");
                                    self.knob(ui, setter, &p.output_level, "out_level", "OUTPUT", 50.0, true, ring_out, theme::ACCENT).on_hover_text("Wet output level (ring: pan)");
                                });
                            });
                    });
                self.overlays.push(area.response.rect);
            }
        });
    }
}

fn r_norm(p: Option<&FloatParam>) -> f32 {
    p.map_or(0.5, |p| p.unmodulated_normalized_value())
}

fn arc(center: egui::Pos2, r: f32, a0: f32, a1: f32) -> Vec<egui::Pos2> {
    let (a0, a1) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let steps = ((a1 - a0) * 12.0).ceil().max(2.0) as usize;
    (0..=steps).map(|i| center + r * egui::Vec2::angled(a0 + (a1 - a0) * i as f32 / steps as f32)).collect()
}

fn draw_meter(ui: &mut Ui, meters: &[Ballistics; 2], channels: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(60.0, 14.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(2), theme::DISPLAY_BG);
    let h = rect.height() / channels as f32;
    for (c, m) in meters.iter().take(channels).enumerate() {
        let norm = ((m.level + 60.0) / 60.0).clamp(0.0, 1.0);
        let r = Rect::from_min_size(pos2(rect.left(), rect.top() + h * c as f32 + 1.0), vec2(rect.width() * norm, h - 2.0));
        painter.rect_filled(r, CornerRadius::same(1), if m.level > -0.5 { theme::WARN } else { theme::OK });
    }
}
