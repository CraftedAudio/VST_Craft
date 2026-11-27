//! The VocalPitch Pro editor: a header with the global controls, then Auto mode (correction
//! controls, pitch display, advanced vibrato and scale panels, the Harmony Player, the keyboard)
//! or Graph mode (toolbar, pitch graph, waveform overview, info bar). Everything is laid out on
//! a fixed design canvas that scales with the window.

mod auto;
mod graph;
mod harmony;

use crate::engine::{Shared, RANGE_NOTHING, REQ_CANCEL, REQ_START};
use crate::graph_doc::Prefs;
use crate::params::{AlgorithmParam, InputParam, KeyParam, ModeParam, ScaleParam, VocalPitchProParams};
use aldebaran_kit::canvas::Canvas;
use aldebaran_kit::draw::{dropdown, icon, knob, knob_text, panel, pill, Glyph};
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::set;
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use egui::{pos2, vec2, Align2, Rect, Stroke, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const DESIGN: egui::Vec2 = egui::vec2(1200.0, 780.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

pub fn create(params: Arc<VocalPitchProParams>, shared: Arc<Shared>, receiver: Arc<aldebaran_kit::keybus::KeyReceiver>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VocalPitchProEditor>> {
    let hint = ResizeHint { can_resize: true, can_resize_horizontally: true, can_resize_vertically: true, ..ResizeHint::default() };
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    let shot = if cfg!(debug_assertions) { std::env::var("FP_SHOT").ok() } else { None };
    let mut ed = VocalPitchProEditor {
        params,
        shared,
        seen_keys: receiver.received.load(std::sync::atomic::Ordering::Relaxed),
        receiver,
        gui: None,
        undo,
        presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
        last_frame: Instant::now(),
        open_list: None,
        menu: Menu::None,
        auto: auto::AutoState::default(),
        graph: graph::GraphView::default(),
        notice: None,
        capture_stats: None,
        missing_seen: 0,
    };
    match shot.as_deref() {
        Some("advanced") => ed.auto.advanced = true,
        Some("scale") => {
            ed.auto.advanced = true;
            ed.auto.scale_tab = true;
        }
        Some("settings") => ed.menu = Menu::Settings,
        Some("prefs") => ed.menu = Menu::Prefs,
        _ => {}
    }
    create_egui_editor(state, repaint, EguiNiceSettings::new().with_tile("VocalPitch Pro").with_resize_hint(hint), ed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    None,
    Settings,
    Prefs,
}

pub struct VocalPitchProEditor {
    params: Arc<VocalPitchProParams>,
    shared: Arc<Shared>,
    /// Keys from KeySense, and how many had arrived when last looked.
    receiver: Arc<aldebaran_kit::keybus::KeyReceiver>,
    seen_keys: u64,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    last_frame: Instant,
    open_list: Option<&'static str>,
    menu: Menu,
    auto: auto::AutoState,
    graph: graph::GraphView,
    notice: Option<(String, f32)>,
    capture_stats: Option<(crate::captures::Stats, Instant)>,
    missing_seen: usize,
}

/// Everything a section needs to draw itself.
pub(crate) struct Ctx<'a> {
    pub cv: Canvas,
    pub params: &'a VocalPitchProParams,
    pub shared: &'a Shared,
    pub setter: &'a ParamSetter<'a>,
    pub tooltips: bool,
    pub dt: f32,
    pub open_list: &'a mut Option<&'static str>,
}

impl Ctx<'_> {
    /// A tooltip for `r` when tooltips are on.
    pub fn hint(&self, r: &egui::Response, text: &'static str) {
        if self.tooltips {
            r.clone().on_hover_text(text);
        }
    }

    pub fn modern(&self) -> bool {
        self.params.algorithm.value() == AlgorithmParam::Modern
    }

    pub fn flats(&self) -> bool {
        self.params.scale.value().scale().prefers_flats(self.params.key.value().to_index() as u8)
    }
}

/// A note's name and octave, with flats when the key prefers them.
pub(crate) fn note_label(midi: i32, flats: bool) -> (&'static str, i32) {
    let names = if flats { &aldebaran_dsp::notes::FLAT_NAMES } else { &aldebaran_dsp::notes::NOTE_NAMES };
    (names[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 2)
}

/// Clears every keyboard edit (the scale decides again).
pub(crate) fn reset_keys(setter: &ParamSetter, params: &VocalPitchProParams) {
    for n in params.notes.iter() {
        if n.state.value() != 0 {
            set(setter, &n.state, 0);
        }
    }
}

impl NiceEguiApp for VocalPitchProEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.receiver.set_gui(nice_gui_ctx.clone());
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let params = self.params.clone();
        let shared = self.shared.clone();
        let tooltips = params.prefs.read().map(|p| p.tooltips).unwrap_or(false);

        ResizableWindow::new("vocalpitch_pro").min_size(DESIGN * 0.7).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let cv = Canvas::fit(full, DESIGN);
            self.detection_results(&setter);
            let keys = self.receiver.received.load(std::sync::atomic::Ordering::Relaxed);
            if keys != self.seen_keys {
                self.seen_keys = keys;
                if let Some(k) = self.receiver.last() {
                    let tuning = k.a4.map(|a| format!(" and A = {a:.1} Hz")).unwrap_or_default();
                    self.notice = Some((format!("Key received from KeySense: {}{tuning}", k.label()), 4.0));
                    self.undo.touch();
                }
            }
            let missing = params.graph.read().map(|d| d.missing.len()).unwrap_or(0);
            if missing > self.missing_seen {
                self.notice = Some((format!("{missing} capture file(s) not found: see Preferences > Captured Audio"), 6.0));
            }
            self.missing_seen = missing;
            let graph_mode = params.mode.value() == ModeParam::Graph;
            {
                let mut open_list = self.open_list;
                let mut c = Ctx { cv, params: &params, shared: &shared, setter: &setter, tooltips, dt, open_list: &mut open_list };
                // The body first (drop-down lists from the header draw over it)
                if graph_mode {
                    self.graph.show(ui, &mut c, &gui);
                } else {
                    auto::show(ui, &mut c, &mut self.auto);
                }
                self.header(ui, &mut c, &gui);
                self.open_list = open_list;
            }
            match self.menu {
                Menu::Settings => self.settings(ui, &cv, &setter, &params),
                Menu::Prefs => self.preferences(ui, &cv, &params),
                Menu::None => {}
            }
            if let Some((text, left)) = self.notice.as_mut() {
                *left -= dt;
                let r = cv.r(400.0, 132.0, 400.0, 30.0);
                ui.painter().rect_filled(r, cv.len(8.0), with_alpha(theme::GOLD, 0.92));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, text.as_str(), cv.font(12.0), theme::BG);
                if *left <= 0.0 {
                    self.notice = None;
                }
            }

            // Parameter undo (graph edits keep their own history)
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
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
}

impl VocalPitchProEditor {
    fn detection_results(&mut self, setter: &ParamSetter) {
        let s = &self.shared;
        let r = Ordering::Relaxed;
        let key = s.key_result.swap(-1, r);
        if key >= 0 {
            set(setter, &self.params.key, KeyParam::from_index((key / 2) as usize));
            set(setter, &self.params.scale, if key % 2 == 1 { ScaleParam::Minor } else { ScaleParam::Major });
            reset_keys(setter, &self.params);
            self.undo.touch();
        }
        let range = s.range_result.swap(-1, r);
        if range >= 0 {
            set(setter, &self.params.input_type, InputParam::from_index(range as usize));
            self.undo.touch();
        } else if range == RANGE_NOTHING {
            self.notice = Some(("No pitched input heard: the input type is unchanged".into(), 3.0));
        }
    }

    fn header(&mut self, ui: &mut Ui, c: &mut Ctx, gui: &GuiContext) {
        let cv = c.cv;
        let p = c.params;
        let painter = ui.painter();
        let bar = cv.r(0.0, 0.0, DESIGN.x, 44.0);
        painter.rect_filled(bar, 0.0, theme::HEADER);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::GRID_STRONG));
        aldebaran_kit::mark::draw(painter, cv.p(26.0, 22.0), cv.len(15.0));
        painter.text(cv.p(48.0, 16.0), Align2::LEFT_CENTER, "VocalPitch Pro", cv.font(16.0), theme::TEXT);
        painter.text(cv.p(49.0, 32.0), Align2::LEFT_CENTER, "ALDEBARAN AUDIO", cv.font(8.0), theme::TEXT_DIM);

        // Presets in the middle
        let mut row = ui.new_child(UiBuilder::new().max_rect(cv.r(440.0, 6.0, 320.0, 32.0)).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if self.presets.ui(&mut row, gui, p).loaded {
            self.undo.touch();
        }

        // Undo, redo, settings, bypass
        let graph = p.mode.value() == ModeParam::Graph;
        let (can_undo, can_redo) = if graph { (self.graph.can_undo(), self.graph.can_redo()) } else { (self.undo.can_undo(), self.undo.can_redo()) };
        let r = icon(ui, &cv, 1086.0, 10.0, 24.0, Glyph::Undo, false, theme::ACCENT, can_undo);
        if r.clicked() {
            if graph { self.graph.undo(p) } else { self.undo.undo(gui) }
        }
        c.hint(&r, "Undo (Graph mode: graph edits; Auto mode: control changes).");
        let r = icon(ui, &cv, 1112.0, 10.0, 24.0, Glyph::Redo, false, theme::ACCENT, can_redo);
        if r.clicked() {
            if graph { self.graph.redo(p) } else { self.undo.redo(gui) }
        }
        c.hint(&r, "Redo.");
        let r = icon(ui, &cv, 1138.0, 10.0, 24.0, Glyph::Gear, self.menu != Menu::None, theme::ACCENT, true);
        if r.clicked() {
            self.menu = if self.menu == Menu::None { Menu::Settings } else { Menu::None };
        }
        c.hint(&r, "Quick settings and preferences.");
        let on = !p.bypass.value();
        let r = icon(ui, &cv, 1164.0, 10.0, 24.0, Glyph::Power, on, theme::ACCENT, true);
        if r.clicked() {
            set(c.setter, &p.bypass, on);
        }
        c.hint(&r, "Bypass (lit while working). Time edits stay in place when bypassed.");

        // The global controls strip
        panel(ui, &cv, Rect::from_min_size(pos2(8.0, 50.0), vec2(1184.0, 72.0)));
        let r = knob(ui, &cv, 38.0, 94.0, 15.0, &p.tracking, c.setter, "Tracking", theme::ACCENT, false, true);
        c.hint(&r, "Tracking: how choosy pitch detection is. Lower for clean studio vocals (fewer clicks), higher for noisy or breathy ones.");
        let inputs: Vec<&str> = (0..5).map(|i| InputParam::variants()[i]).collect();
        if let Some(i) = dropdown(ui, &cv, "input", 68.0, 58.0, 128.0, "Input Type", &inputs, p.input_type.value().to_index(), c.open_list, 1) {
            set(c.setter, &p.input_type, InputParam::from_index(i));
        }
        let progress = c.shared.range_progress.load(Ordering::Relaxed);
        let r = detect_pill(ui, &cv, 200.0, 66.0, progress, "Learn");
        if r.clicked() {
            c.shared.range_request.store(if progress >= 0.0 { REQ_CANCEL } else { REQ_START }, Ordering::Relaxed);
        }
        c.hint(&r, "Learn: listens to five seconds of playback and picks the Input Type that fits.");
        let keys: Vec<&str> = (0..12).map(|i| KeyParam::variants()[i]).collect();
        if let Some(i) = dropdown(ui, &cv, "key", 262.0, 58.0, 80.0, "Key", &keys, p.key.value().to_index(), c.open_list, 2) {
            set(c.setter, &p.key, KeyParam::from_index(i));
            reset_keys(c.setter, p);
        }
        let scales: Vec<&str> = (0..15).map(|i| ScaleParam::variants()[i]).collect();
        let edited = p.notes.iter().any(|n| n.state.value() != 0) || (0..12).any(|d| p.degree_param(d).value() != 0);
        let caption = if edited { "Scale (edited)" } else { "Scale" };
        if let Some(i) = dropdown(ui, &cv, "scale", 346.0, 58.0, 150.0, caption, &scales, p.scale.value().to_index(), c.open_list, 1) {
            set(c.setter, &p.scale, ScaleParam::from_index(i));
            reset_keys(c.setter, p);
        }
        let progress = c.shared.key_progress.load(Ordering::Relaxed);
        let r = detect_pill(ui, &cv, 500.0, 66.0, progress, "Detect");
        if r.clicked() {
            c.shared.key_request.store(if progress >= 0.0 { REQ_CANCEL } else { REQ_START }, Ordering::Relaxed);
        }
        c.hint(&r, "Detect the key: play about twelve seconds of sung notes; the major or minor key that fits is set.");

        // Mode, algorithm, harmony
        for (i, (m, text)) in [(ModeParam::Auto, "Auto"), (ModeParam::Graph, "Graph")].into_iter().enumerate() {
            let on = p.mode.value() == m;
            let r = pill(ui, &cv, 570.0 + i as f32 * 66.0, 56.0, 62.0, 26.0, on, text, theme::ACCENT, true);
            if r.clicked() && !on {
                set(c.setter, &p.mode, m);
            }
            c.hint(&r, "Auto mode tunes to the key and scale in real time; Graph mode tunes to objects you draw over the tracked pitch. Only the mode shown is heard.");
        }
        for (i, (a, text)) in [(AlgorithmParam::Modern, "Modern"), (AlgorithmParam::Classic, "Classic")].into_iter().enumerate() {
            let on = p.algorithm.value() == a;
            let r = pill(ui, &cv, 570.0 + i as f32 * 66.0, 88.0, 62.0, 26.0, on, text, theme::GOLD, true);
            if r.clicked() && !on {
                set(c.setter, &p.algorithm, a);
            }
            c.hint(&r, "Classic: the older, brighter character with a harder attack between notes. Formant, Transpose, Expression and time editing are off in Classic.");
        }
        let hp_ok = p.scale.value().harmony_ok() && !graph;
        let r = pill(ui, &cv, 712.0, 56.0, 104.0, 26.0, p.harmony.value() && hp_ok, "Harmonies", theme::INPUT, hp_ok);
        if r.clicked() {
            set(c.setter, &p.harmony, !p.harmony.value());
        }
        c.hint(&r, "Harmony Player: up to four harmonies of the tuned voice (Auto mode, with Major, Minor or Chromatic scales).");

        // Formant, transpose, detune, mix
        let modern = c.modern();
        let r = pill(ui, &cv, 712.0, 88.0, 104.0, 26.0, p.formant_on.value() && modern, "Formant", theme::ACCENT, modern);
        if r.clicked() {
            set(c.setter, &p.formant_on, !p.formant_on.value());
        }
        c.hint(&r, "Formant Correction: keeps the voice's character as the pitch moves. Off, the formants move with the pitch (the sped-up tape sound).");
        let r = knob(ui, &cv, 852.0, 94.0, 15.0, &p.throat, c.setter, "Throat", theme::ACCENT, true, modern && p.formant_on.value());
        c.hint(&r, "Throat Length: shorter (left) is higher and thinner, longer (right) deeper and fuller. 100 is the voice as it is.");
        let r = knob(ui, &cv, 912.0, 94.0, 15.0, &p.transpose, c.setter, "Transpose", theme::ACCENT, true, modern);
        c.hint(&r, "Transpose: moves the voice up or down an octave in semitones, after correction (or by scale steps with Conform).");
        let conform_ok = modern && matches!(p.scale.value(), ScaleParam::Major | ScaleParam::Minor);
        let r = pill(ui, &cv, 938.0, 70.0, 66.0, 22.0, p.conform.value() && conform_ok, "Conform", theme::GOLD, conform_ok);
        if r.clicked() {
            set(c.setter, &p.conform, !p.conform.value());
        }
        c.hint(&r, "Conform to Scale: Transpose moves by steps of the key (up to 7), so transposed notes stay in key. Major and Minor scales only.");
        let in_hz = p.prefs.read().map(|x| x.detune_hz).unwrap_or(true);
        let text = in_hz.then(|| format!("A {:.1} Hz", aldebaran_dsp::notes::a4_for_detune(p.detune.value())));
        let r = knob_text(ui, &cv, 1040.0, 94.0, 15.0, &p.detune, c.setter, "Detune", theme::ACCENT, true, true, text);
        c.hint(&r, "Detune: the reference pitch, ±100 cents around A = 440 Hz (shown in Hz or cents, see Preferences).");
        let r = knob(ui, &cv, 1100.0, 94.0, 15.0, &p.mix, c.setter, "Mix", theme::ACCENT, false, true);
        c.hint(&r, "Mix: tuned against untuned. Below 100 the two blend into a chorus-like effect.");
        let lat = c.shared.latency_ms.load(Ordering::Relaxed);
        ui.painter().text(cv.p(1180.0, 66.0), Align2::RIGHT_CENTER, format!("{lat:.1} ms"), cv.font(9.5), theme::TEXT_FAINT);
    }

    fn settings(&mut self, ui: &mut Ui, cv: &Canvas, setter: &ParamSetter, params: &VocalPitchProParams) {
        let anchor = cv.p(1188.0, 40.0);
        let mut prefs = params.prefs.read().map(|p| p.clone()).unwrap_or_default();
        let before = prefs.clone();
        let mut open_prefs = false;
        let area = egui::Area::new(egui::Id::unique("vpp_settings")).pivot(Align2::RIGHT_TOP).fixed_pos(anchor).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(250.0);
                ui.label(egui::RichText::new("Quick Settings").strong());
                ui.add_space(4.0);
                if ui.button("Preferences...").clicked() {
                    open_prefs = true;
                }
                ui.checkbox(&mut prefs.tooltips, "View Tooltips");
                let mut low = params.low_latency.value();
                if ui.checkbox(&mut low, "Use Low Latency (Auto mode)").changed() {
                    set(setter, &params.low_latency, low);
                }
                let mut receive = self.receiver.enabled.load(std::sync::atomic::Ordering::Relaxed);
                if ui.checkbox(&mut receive, "Receive Key from KeySense").changed() {
                    self.receiver.enabled.store(receive, std::sync::atomic::Ordering::Relaxed);
                }
                if ui.button("Reset Window Size").clicked() {
                    nice_plug_egui::reset_window_size(ui.ctx());
                }
                ui.separator();
                ui.label(egui::RichText::new("Show in Graph Mode").color(theme::TEXT_DIM).size(11.0));
                ui.checkbox(&mut prefs.show_wave_main, "Waveform in Main Graph");
                ui.checkbox(&mut prefs.show_wave_graph, "Waveform Graph");
                ui.checkbox(&mut prefs.show_midi, "Tracked MIDI");
                ui.checkbox(&mut prefs.pitch_lanes, "Pitch Lanes");
                ui.separator();
                ui.label(egui::RichText::new("Graph Mode Settings").color(theme::TEXT_DIM).size(11.0));
                ui.checkbox(&mut prefs.auto_scroll, "Auto Scroll");
                ui.checkbox(&mut prefs.snap_to_note, "Snap to Note");
                ui.checkbox(&mut prefs.play_tone, "Play Tone When Moving Notes");
                ui.checkbox(&mut prefs.bars_beats, "Time Display: Bars|Beats");
                if let Ok(mut doc) = params.graph.write() {
                    let mut on = doc.time_enabled;
                    if ui.checkbox(&mut on, "Enable Time Correction Edits").changed() {
                        doc.time_enabled = on;
                        doc.touch();
                    }
                }
                ui.separator();
                ui.label(egui::RichText::new(format!("VocalPitch Pro {}", env!("CARGO_PKG_VERSION"))).size(10.0).color(theme::TEXT_FAINT));
            });
        });
        if prefs != before {
            if let Ok(mut p) = params.prefs.write() {
                *p = prefs;
            }
        }
        if open_prefs {
            self.menu = Menu::Prefs;
            return;
        }
        let rect = area.response.rect;
        let gear = cv.r(1138.0, 10.0, 24.0, 24.0);
        if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !rect.contains(p) && !gear.contains(p)) {
            self.menu = Menu::None;
        }
    }

    fn preferences(&mut self, ui: &mut Ui, cv: &Canvas, params: &VocalPitchProParams) {
        let mut prefs: Prefs = params.prefs.read().map(|p| p.clone()).unwrap_or_default();
        let before = prefs.clone();
        let mut close = false;
        // The folder is scanned now and then, not every frame
        if self.capture_stats.is_none_or(|(_, at)| at.elapsed() > Duration::from_secs(2)) {
            self.capture_stats = Some((crate::captures::stats(), Instant::now()));
        }
        let stats = self.capture_stats.map(|(s, _)| s).unwrap_or_default();
        let missing = params.graph.read().map(|d| d.missing.len()).unwrap_or(0);
        let mut action = None;
        egui::Area::new(egui::Id::unique("vpp_prefs")).pivot(Align2::CENTER_CENTER).fixed_pos(cv.p(600.0, 400.0)).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.set_width(420.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Preferences").strong().size(15.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.separator();
                ui.label(egui::RichText::new("General").color(theme::GOLD));
                ui.horizontal(|ui| {
                    ui.label("Detune display");
                    ui.radio_value(&mut prefs.detune_hz, false, "Cents");
                    ui.radio_value(&mut prefs.detune_hz, true, "Hz");
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Graph Mode").color(theme::GOLD));
                ui.horizontal(|ui| {
                    ui.label("After tracking");
                    for (v, t) in [(0u8, "Make Notes"), (1, "Make Curves"), (2, "Curves from Auto"), (3, "Do Nothing")] {
                        ui.radio_value(&mut prefs.after_tracking, v, t);
                    }
                });
                ui.checkbox(&mut prefs.show_input, "Show input pitch curves (red)");
                ui.checkbox(&mut prefs.show_output, "Show output pitch curves (green)");
                ui.checkbox(&mut prefs.cursor_line, "Vertical line at the cursor");
                ui.checkbox(&mut prefs.waveform_dual, "Waveform graph shows original and time-edited audio");
                ui.horizontal(|ui| {
                    ui.label("Scroll graph");
                    ui.radio_value(&mut prefs.page_scroll, false, "Continuous");
                    ui.radio_value(&mut prefs.page_scroll, true, "Page by page");
                });
                ui.horizontal(|ui| {
                    ui.label("Note labels on");
                    ui.radio_value(&mut prefs.labels_all_keys, true, "All keys");
                    ui.radio_value(&mut prefs.labels_all_keys, false, "Root notes only");
                });
                ui.label("Default Retune Speed for new objects (ms)");
                ui.horizontal(|ui| {
                    ui.label("Notes");
                    ui.add(egui::DragValue::new(&mut prefs.defaults.note_ms).range(0.0..=400.0));
                    ui.label("Curves");
                    ui.add(egui::DragValue::new(&mut prefs.defaults.curve_ms).range(0.0..=400.0));
                    ui.label("Lines");
                    ui.add(egui::DragValue::new(&mut prefs.defaults.line_ms).range(0.0..=400.0));
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Captured Audio").color(theme::GOLD));
                ui.label(egui::RichText::new("Track Pitch & Time keeps its audio as WAV files; projects refer to them.").size(10.5).color(theme::TEXT_DIM));
                if let Some(d) = crate::graph_doc::captures_dir() {
                    ui.label(egui::RichText::new(d.display().to_string()).size(10.5).color(theme::TEXT_DIM));
                }
                let s = stats;
                ui.label(format!(
                    "{} files, {} \u{2014} {} not used by any open instance ({})",
                    s.files,
                    crate::captures::size_text(s.bytes),
                    s.unused_files,
                    crate::captures::size_text(s.unused_bytes)
                ));
                if missing > 0 {
                    ui.label(egui::RichText::new(format!("This instance is missing {missing} capture file(s): use Import Missing.")).color(theme::ACCENT));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Open Folder").clicked() {
                        action = Some(CaptureAction::Open);
                    }
                    if ui.button("Export This Project's Audio...").on_hover_text("Copies the files this instance uses to a folder (send it along with the project)").clicked() {
                        action = Some(CaptureAction::Export);
                    }
                    if ui.add_enabled(missing > 0, egui::Button::new("Import Missing...")).on_hover_text("Brings in the files this instance is missing, from an exported or archived folder").clicked() {
                        action = Some(CaptureAction::Import);
                    }
                    if ui.add_enabled(s.unused_files > 0, egui::Button::new("Archive Unused...")).on_hover_text("Moves files no open instance uses to a folder of your choice").clicked() {
                        action = Some(CaptureAction::Archive);
                    }
                    if ui.add_enabled(s.unused_files > 0, egui::Button::new("Delete Unused...")).on_hover_text("Deletes files no open instance uses").clicked() {
                        action = Some(CaptureAction::Delete);
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Keys: 1-0 choose tools (Line, Curve, Note, Arrow, Range, Split, Zoom, Hand, Point, Region). Hold R, V or F and drag or scroll to set the selected objects' Retune, Vibrato or Formant.").size(10.5).color(theme::TEXT_DIM));
            });
        });
        if prefs != before {
            if let Ok(mut p) = params.prefs.write() {
                *p = prefs;
            }
        }
        if close {
            self.menu = Menu::None;
        }
        if let Some(a) = action {
            self.capture_action(a, params);
        }
    }

    fn capture_action(&mut self, a: CaptureAction, params: &VocalPitchProParams) {
        use crate::captures as cap;
        let say = |text: String| Some((text, 4.0));
        match a {
            CaptureAction::Open => {
                if let Some(d) = crate::graph_doc::captures_dir() {
                    let _ = std::fs::create_dir_all(&d);
                    craft_gui::presets::open_folder(&d);
                }
            }
            CaptureAction::Export => {
                if let Some(dir) = rfd::FileDialog::new().set_title("Export captured audio to").pick_folder() {
                    let doc = params.graph.read().unwrap_or_else(|e| e.into_inner()).clone();
                    self.notice = match cap::export(&doc, &dir) {
                        Ok(n) => say(format!("Exported {n} capture file(s)")),
                        Err(e) => say(format!("Export failed: {e}")),
                    };
                }
            }
            CaptureAction::Import => {
                if let Some(dir) = rfd::FileDialog::new().set_title("Import captured audio from").pick_folder() {
                    let mut doc = params.graph.write().unwrap_or_else(|e| e.into_inner());
                    self.notice = match cap::import(&mut doc, &dir) {
                        Ok(0) => say("None of the missing files are in that folder".into()),
                        Ok(n) => say(format!("Imported {n} capture file(s)")),
                        Err(e) => say(format!("Import failed: {e}")),
                    };
                }
            }
            CaptureAction::Archive => {
                if let Some(dir) = rfd::FileDialog::new().set_title("Move unused captured audio to").pick_folder() {
                    self.notice = match cap::archive_unused(&dir) {
                        Ok((n, b)) => say(format!("Moved {n} file(s), {}", cap::size_text(b))),
                        Err(e) => say(format!("Archive failed: {e}")),
                    };
                }
            }
            CaptureAction::Delete => {
                let ok = rfd::MessageDialog::new()
                    .set_title("Delete unused captured audio")
                    .set_description(
                        "Delete every capture file that no open VocalPitch Pro uses?\n\nProjects that aren't open now and used Track Pitch & Time will lose their time-corrected audio (their pitch edits stay). Archive Unused keeps a copy instead.",
                    )
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show();
                if ok == rfd::MessageDialogResult::Yes {
                    let (n, b) = cap::clear_unused();
                    self.notice = say(format!("Deleted {n} file(s), {}", cap::size_text(b)));
                }
            }
        }
        self.capture_stats = None;
    }
}

#[derive(Clone, Copy)]
enum CaptureAction {
    Open,
    Export,
    Import,
    Archive,
    Delete,
}

/// A small detect/learn button; while listening it fills with progress and cancels on click.
pub(crate) fn detect_pill(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, progress: f32, text: &str) -> egui::Response {
    let listening = progress >= 0.0;
    let r = pill(ui, cv, x, y, 54.0, 22.0, listening, if listening { "" } else { text }, theme::INPUT, true);
    if listening {
        let rect = cv.r(x, y, 54.0, 22.0);
        let fill = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * progress.clamp(0.0, 1.0), rect.bottom()));
        ui.painter().rect_filled(fill, rect.height() / 2.0, with_alpha(theme::INPUT, 0.35));
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("{:.0}%", progress * 100.0), cv.font(10.5), theme::TEXT);
    }
    r
}
