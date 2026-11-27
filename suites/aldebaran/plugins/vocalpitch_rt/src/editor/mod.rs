//! The VocalPitch RT editor: a header with the global settings, the pitch display and the
//! target keyboard on the left, the correction controls on the right, and the formant and
//! vibrato sections along the bottom. Everything is laid out on a fixed design canvas that
//! scales with the window.

mod display;
mod draw;
mod keyboard;
mod vibrato;

use crate::params::{AlgorithmParam, KeyParam, LatencyParam, RangeParam, ScaleParam, VocalPitchRTParams, KEYS};
use crate::{Shared, RANGE_NOTHING, REQ_CANCEL, REQ_START};
use aldebaran_kit::canvas::Canvas;
use aldebaran_kit::keybus::KeyReceiver;
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::set;
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use draw::{dial, dropdown, icon, knob, panel, pill, Glyph};
use egui::{pos2, vec2, Align2, Rect, Stroke, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The design size; the window scales it.
pub const DESIGN: egui::Vec2 = egui::vec2(1000.0, 664.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

pub fn create(params: Arc<VocalPitchRTParams>, shared: Arc<Shared>, receiver: Arc<KeyReceiver>, state: Arc<EguiEditorState>) -> Option<EguiEditor<VocalPitchRTEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    // Debug builds only: open a panel at startup for screenshots (vibrato, settings, help)
    let shot = if cfg!(debug_assertions) { std::env::var("FP_SHOT").ok() } else { None };
    let overlay = match shot.as_deref() {
        Some("vibrato") => Overlay::Vibrato,
        Some("settings") => Overlay::Settings,
        _ => Overlay::None,
    };
    let open_list = match shot.as_deref() {
        Some("scale") => Some("scale"),
        Some("range") => Some("range"),
        _ => None,
    };
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("VocalPitch RT").with_resize_hint(hint),
        VocalPitchRTEditor {
            params,
            shared,
            seen_keys: receiver.received.load(Ordering::Relaxed),
            receiver,
            received_note: None,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            last_frame: Instant::now(),
            help_on: shot.as_deref() == Some("help"),
            help: None,
            overlay,
            open_list,
            detune_hz: true,
            view: display::DisplayState::default(),
            keys: keyboard::KeyboardState::default(),
        },
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    None,
    Vibrato,
    Settings,
}

pub struct VocalPitchRTEditor {
    params: Arc<VocalPitchRTParams>,
    shared: Arc<Shared>,
    /// Keys from KeySense: the receiver, how many had arrived when last looked, and a note
    /// about the last one.
    receiver: Arc<KeyReceiver>,
    seen_keys: u64,
    received_note: Option<(String, Instant)>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    last_frame: Instant,
    /// The help bar is showing, and what the control under the pointer does.
    help_on: bool,
    help: Option<&'static str>,
    overlay: Overlay,
    /// Which drop-down list is open.
    open_list: Option<&'static str>,
    /// Show the reference pitch in Hz (else cents).
    detune_hz: bool,
    view: display::DisplayState,
    keys: keyboard::KeyboardState,
}

/// Everything a section needs to draw itself.
pub(crate) struct Ctx<'a> {
    pub cv: Canvas,
    pub params: &'a VocalPitchRTParams,
    pub shared: &'a Shared,
    pub setter: &'a ParamSetter<'a>,
    pub help: &'a mut Option<&'static str>,
    pub dt: f32,
}

impl Ctx<'_> {
    /// Notes `text` as the help for `r` when it's under the pointer.
    pub fn hint(&mut self, r: &egui::Response, text: &'static str) {
        if r.hovered() || r.dragged() {
            *self.help = Some(text);
        }
    }

    pub fn modern(&self) -> bool {
        self.params.algorithm.value() == AlgorithmParam::Modern
    }
}

/// Clears every keyboard edit (the scale decides again).
pub(crate) fn reset_notes(setter: &ParamSetter, params: &VocalPitchRTParams) {
    for n in params.notes.iter().take(KEYS) {
        if n.state.value() != 0 {
            set(setter, &n.state, 0);
        }
    }
}

const HELP_IDLE: &str = "Hover over a control to see what it does.";

impl NiceEguiApp for VocalPitchRTEditor {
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
        let min = DESIGN * 0.72;

        ResizableWindow::new("vocalpitch_rt").min_size(min).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let cv = Canvas::fit(full, DESIGN);
            self.help = None;
            self.detection_results(&setter);
            self.received_keys();

            let mut help = None;
            {
                let mut c = Ctx { cv, params: &params, shared: &shared, setter: &setter, help: &mut help, dt };
                self.header(ui, &mut c, &gui);
                panel(ui, &cv, Rect::from_min_size(pos2(16.0, 64.0), vec2(684.0, 236.0)));
                display::show(ui, &mut c, &mut self.view, self.detune_hz);
                if self.overlay == Overlay::Vibrato {
                    vibrato::expanded(ui, &mut c);
                } else {
                    keyboard::show(ui, &mut c, &mut self.keys);
                    vibrato::footer(ui, &mut c);
                }
                self.right_column(ui, &mut c, &gui);
            }
            // Requests from the sections (see the flags below)
            if take_flag(ui, "open_vibrato") {
                self.overlay = Overlay::Vibrato;
            }
            if take_flag(ui, "close_vibrato") {
                self.overlay = Overlay::None;
            }
            if self.overlay == Overlay::Settings {
                self.settings(ui, &cv, &setter, &params);
            }
            self.help = help;
            self.help_bar(ui, &cv);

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

/// One-frame flags the sections raise for the editor (kept in egui's temporary memory).
pub(crate) fn raise_flag(ui: &Ui, name: &'static str) {
    ui.data_mut(|d| d.insert_temp(egui::Id::unique(("vprt_flag", name)), true));
}

fn take_flag(ui: &Ui, name: &'static str) -> bool {
    ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(("vprt_flag", name)))).unwrap_or(false)
}

impl VocalPitchRTEditor {
    /// A note when a key arrives from KeySense.
    fn received_keys(&mut self) {
        let n = self.receiver.received.load(Ordering::Relaxed);
        if n != self.seen_keys {
            self.seen_keys = n;
            if let Some(k) = self.receiver.last() {
                let tuning = k.a4.map(|a| format!(" and A = {a:.1} Hz")).unwrap_or_default();
                self.received_note = Some((format!("Key received from KeySense: {}{tuning}", k.label()), Instant::now()));
                self.undo.touch();
            }
        }
    }

    /// Key and range detection results arrive from the audio thread.
    fn detection_results(&mut self, setter: &ParamSetter) {
        let s = &self.shared;
        let r = Ordering::Relaxed;
        let key = s.key_result.swap(-1, r);
        if key >= 0 {
            let (pc, minor) = ((key / 2) as usize, key % 2 == 1);
            set(setter, &self.params.key, KeyParam::from_index(pc));
            set(setter, &self.params.scale, if minor { ScaleParam::Minor } else { ScaleParam::Major });
            reset_notes(setter, &self.params);
            self.undo.touch();
        }
        let range = s.range_result.swap(-1, r);
        if range >= 0 {
            set(setter, &self.params.range, RangeParam::from_index(range as usize));
            self.undo.touch();
        } else if range == RANGE_NOTHING {
            self.view.notice = Some(("No pitched input heard: the range is unchanged", 3.0));
        }
    }

    fn header(&mut self, ui: &mut Ui, c: &mut Ctx, gui: &GuiContext) {
        let cv = c.cv;
        let painter = ui.painter();
        let bar = cv.r(0.0, 0.0, DESIGN.x, 52.0);
        painter.rect_filled(bar, 0.0, theme::HEADER);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::GRID_STRONG));

        aldebaran_kit::mark::draw(painter, cv.p(33.0, 26.0), cv.len(17.0));
        painter.text(cv.p(56.0, 20.0), Align2::LEFT_CENTER, "VocalPitch RT", cv.font(17.0), theme::TEXT);
        painter.text(cv.p(57.0, 37.0), Align2::LEFT_CENTER, "ALDEBARAN AUDIO", cv.font(8.5), theme::TEXT_DIM);

        let p = c.params;
        // Vocal Range, with its detector
        let ranges: Vec<&str> = (0..5).map(|i| RangeParam::variants()[i]).collect();
        if let Some(i) = dropdown(ui, &cv, "range", 214.0, 7.0, 150.0, "Vocal Range", &ranges, p.range.value().to_index(), &mut self.open_list, 1) {
            set(c.setter, &p.range, RangeParam::from_index(i));
        }
        let progress = c.shared.range_progress.load(Ordering::Relaxed);
        let r = detect_pill(ui, &cv, 368.0, 15.0, progress);
        if r.clicked() {
            c.shared.range_request.store(if progress >= 0.0 { REQ_CANCEL } else { REQ_START }, Ordering::Relaxed);
        }
        c.hint(&r, "Detect the range: listens to five seconds of input and picks the Vocal Range that fits it.");

        // Key and scale, with the key detector
        let keys: Vec<&str> = (0..12).map(|i| KeyParam::variants()[i]).collect();
        if let Some(i) = dropdown(ui, &cv, "key", 432.0, 7.0, 86.0, "Key", &keys, p.key.value().to_index(), &mut self.open_list, 2) {
            set(c.setter, &p.key, KeyParam::from_index(i));
            reset_notes(c.setter, p);
        }
        let scales: Vec<&str> = (0..15).map(|i| ScaleParam::variants()[i]).collect();
        if let Some(i) = dropdown(ui, &cv, "scale", 522.0, 7.0, 150.0, "Scale", &scales, p.scale.value().to_index(), &mut self.open_list, 1) {
            set(c.setter, &p.scale, ScaleParam::from_index(i));
            reset_notes(c.setter, p);
        }
        let progress = c.shared.key_progress.load(Ordering::Relaxed);
        let r = detect_pill(ui, &cv, 676.0, 15.0, progress);
        if r.clicked() {
            c.shared.key_request.store(if progress >= 0.0 { REQ_CANCEL } else { REQ_START }, Ordering::Relaxed);
        }
        c.hint(&r, "Detect the key: sing (or play the track through) for about twelve seconds of notes; the major or minor key that fits is set.");

        let modes: Vec<&str> = (0..3).map(|i| LatencyParam::variants()[i]).collect();
        let classic = !c.modern();
        let shown = if classic { LatencyParam::Low.to_index() } else { p.latency.value().to_index() };
        if let Some(i) = dropdown(ui, &cv, "latency", 738.0, 7.0, 108.0, "Latency Mode", &modes, shown, &mut self.open_list, 1) {
            if !classic {
                set(c.setter, &p.latency, LatencyParam::from_index(i));
            }
        }

        // Undo, redo, help, settings, bypass
        let y = 14.0;
        let r = icon(ui, &cv, 856.0, y, 24.0, Glyph::Undo, false, theme::ACCENT, self.undo.can_undo());
        if r.clicked() {
            self.undo.undo(gui);
        }
        c.hint(&r, "Undo the last change.");
        let r = icon(ui, &cv, 882.0, y, 24.0, Glyph::Redo, false, theme::ACCENT, self.undo.can_redo());
        if r.clicked() {
            self.undo.redo(gui);
        }
        c.hint(&r, "Redo the last undone change.");
        let r = icon(ui, &cv, 908.0, y, 24.0, Glyph::Help, self.help_on, theme::GOLD, true);
        if r.clicked() {
            self.help_on = !self.help_on;
        }
        c.hint(&r, "Show or hide this help bar.");
        let r = icon(ui, &cv, 934.0, y, 24.0, Glyph::Gear, self.overlay == Overlay::Settings, theme::ACCENT, true);
        if r.clicked() {
            self.overlay = if self.overlay == Overlay::Settings { Overlay::None } else { Overlay::Settings };
        }
        c.hint(&r, "Settings: pitch tracking, the reference pitch's units, window size.");
        let on = !p.bypass.value();
        let r = icon(ui, &cv, 960.0, y, 24.0, Glyph::Power, on, theme::ACCENT, true);
        if r.clicked() {
            set(c.setter, &p.bypass, on);
        }
        c.hint(&r, "Bypass: lit while the tuner is working. The bypassed signal stays in time.");
    }

    fn right_column(&mut self, ui: &mut Ui, c: &mut Ctx, gui: &GuiContext) {
        let cv = c.cv;
        let p = c.params;
        // Presets
        panel(ui, &cv, Rect::from_min_size(pos2(712.0, 64.0), vec2(272.0, 40.0)));
        let preset_rect = cv.r(720.0, 68.0, 256.0, 32.0);
        let mut row = ui.new_child(UiBuilder::new().max_rect(preset_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if self.presets.ui(&mut row, gui, p).loaded {
            self.undo.touch();
        }

        // Retune Speed, Humanize, Expression
        panel(ui, &cv, Rect::from_min_size(pos2(712.0, 112.0), vec2(272.0, 376.0)));
        ui.painter().text(cv.p(848.0, 134.0), Align2::CENTER_CENTER, "Retune Speed", cv.font(14.0), theme::TEXT);
        let r = dial(ui, &cv, 848.0, 248.0, 92.0, &p.retune, c.setter, theme::ACCENT);
        c.hint(&r, "Retune Speed: how fast the voice is pulled onto the note. 0 ms snaps at once (the hard-tuned effect); 50 to 100+ ms sounds natural.");
        ui.painter().text(cv.p(770.0, 350.0), Align2::CENTER_CENTER, "fast", cv.font(10.0), theme::TEXT_FAINT);
        ui.painter().text(cv.p(926.0, 350.0), Align2::CENTER_CENTER, "natural", cv.font(10.0), theme::TEXT_FAINT);
        let r = knob(ui, &cv, 782.0, 416.0, 28.0, &p.humanize, c.setter, "Humanize", theme::GOLD, false, true);
        c.hint(&r, "Humanize: slows the correction on the sustained part of longer notes, so short notes snap in tune while long ones keep some natural movement.");
        let modern = c.modern();
        let r = knob(ui, &cv, 914.0, 416.0, 28.0, &p.expression, c.setter, "Expression", theme::GOLD, false, modern);
        c.hint(&r, "Expression: narrows the zone around each note where correction applies (gold brackets on the meter). Higher lets bends, scoops and deliberate off-notes through. Modern only.");

        // Algorithm
        panel(ui, &cv, Rect::from_min_size(pos2(712.0, 496.0), vec2(272.0, 108.0)));
        ui.painter().text(cv.p(728.0, 516.0), Align2::LEFT_CENTER, "Algorithm", cv.font(11.0), theme::TEXT_DIM);
        for (i, (alg, text)) in [(AlgorithmParam::Modern, "Modern"), (AlgorithmParam::Classic, "Classic")].into_iter().enumerate() {
            let on = p.algorithm.value() == alg;
            let r = pill(ui, &cv, 728.0 + i as f32 * 124.0, 530.0, 116.0, 30.0, on, text, theme::ACCENT, true);
            if r.clicked() && !on {
                set(c.setter, &p.algorithm, alg);
            }
            c.hint(
                &r,
                if alg == AlgorithmParam::Modern {
                    "Modern: the natural-sounding algorithm, with every latency mode, Expression, the formant section and the vibrato generator."
                } else {
                    "Classic: the older, harder character, with its warble between notes. Low Latency only; no Expression or formant section."
                },
            );
        }
        let lat = c.shared.latency_ms.load(Ordering::Relaxed);
        let mode = if modern { LatencyParam::variants()[p.latency.value().to_index()] } else { "Low Latency" };
        ui.painter().text(cv.p(728.0, 582.0), Align2::LEFT_CENTER, format!("{mode}  ·  {lat:.1} ms"), cv.font(10.5), theme::TEXT_FAINT);
    }

    fn settings(&mut self, ui: &mut Ui, cv: &Canvas, setter: &ParamSetter, params: &VocalPitchRTParams) {
        let anchor = cv.p(984.0, 46.0);
        let area = egui::Area::new(egui::Id::unique("vprt_settings")).pivot(Align2::RIGHT_TOP).fixed_pos(anchor).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(280.0);
                ui.label(egui::RichText::new("Settings").strong().color(theme::TEXT));
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Pitch Tracking").color(theme::TEXT_DIM).size(11.0));
                aldebaran_kit::widgets::hslider(ui, setter, &params.tracking, 260.0, "", theme::ACCENT, false);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("choosy").size(10.0).color(theme::TEXT_FAINT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new("relaxed").size(10.0).color(theme::TEXT_FAINT)));
                });
                ui.label(
                    egui::RichText::new("Lower for a close, clean studio voice (fewer clicks); higher for a noisy or breathy one, or a stage mic. 25 gives the classic hard-tuned feel.")
                        .size(10.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Reference shown in").size(11.0).color(theme::TEXT_DIM));
                    if aldebaran_kit::widgets::toggle(ui, self.detune_hz, "Hz", theme::ACCENT).clicked() {
                        self.detune_hz = true;
                    }
                    if aldebaran_kit::widgets::toggle(ui, !self.detune_hz, "Cents", theme::ACCENT).clicked() {
                        self.detune_hz = false;
                    }
                });
                ui.add_space(8.0);
                let receive = self.receiver.enabled.load(Ordering::Relaxed);
                if aldebaran_kit::widgets::toggle(ui, receive, "Receive Key from KeySense", theme::ACCENT).clicked() {
                    self.receiver.enabled.store(!receive, Ordering::Relaxed);
                }
                ui.label(egui::RichText::new("Keys sent from KeySense set this instance's Key and Scale (and Detune, if it sends tuning).").size(10.0).color(theme::TEXT_DIM));
                ui.add_space(8.0);
                if ui.button("Reset Window Size").clicked() {
                    nice_plug_egui::reset_window_size(ui.ctx());
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new(format!("VocalPitch RT {} by Aldebaran Audio", env!("CARGO_PKG_VERSION"))).size(10.0).color(theme::TEXT_FAINT));
            });
        });
        let rect = area.response.rect;
        let gear = cv.r(934.0, 14.0, 24.0, 24.0);
        if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !rect.contains(p) && !gear.contains(p)) {
            self.overlay = Overlay::None;
        }
    }

    fn help_bar(&self, ui: &mut Ui, cv: &Canvas) {
        if let Some((text, _)) = self.received_note.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(4)) {
            let r = cv.r(16.0, 614.0, 968.0, 38.0);
            ui.painter().rect_filled(r, cv.len(8.0), with_alpha(theme::GOLD, 0.12));
            ui.painter().text(r.left_center() + vec2(cv.len(14.0), 0.0), Align2::LEFT_CENTER, text, cv.font(11.5), theme::GOLD);
            return;
        }
        if let Some((text, _)) = self.view.notice {
            let r = cv.r(16.0, 614.0, 968.0, 38.0);
            ui.painter().rect_filled(r, cv.len(8.0), with_alpha(theme::GOLD, 0.12));
            ui.painter().text(r.left_center() + vec2(cv.len(14.0), 0.0), Align2::LEFT_CENTER, text, cv.font(11.5), theme::GOLD);
            return;
        }
        let r = cv.r(16.0, 614.0, 968.0, 38.0);
        ui.painter().rect_filled(r, cv.len(8.0), theme::PANEL_LO);
        ui.painter().rect_stroke(r, cv.len(8.0), Stroke::new(1.0, theme::GRID), egui::StrokeKind::Inside);
        if !self.help_on {
            // A status line: what the tuner is set to
            let p = &self.params;
            let modern = p.algorithm.value() == AlgorithmParam::Modern;
            let lat = self.shared.latency_ms.load(Ordering::Relaxed);
            let targets = if p.midi.value() { "MIDI targets".to_owned() } else { format!("{} {}", KeyParam::variants()[p.key.value().to_index()], ScaleParam::variants()[p.scale.value().to_index()]) };
            let mode = if modern { LatencyParam::variants()[p.latency.value().to_index()] } else { "Low Latency" };
            let status = format!(
                "{}  ·  {}  ·  {} ({lat:.1} ms)  ·  {}{}",
                RangeParam::variants()[p.range.value().to_index()],
                targets,
                mode,
                if modern { "Modern" } else { "Classic" },
                if p.bypass.value() { "  ·  BYPASSED" } else { "" }
            );
            ui.painter().text(r.left_center() + vec2(cv.len(14.0), 0.0), Align2::LEFT_CENTER, status, cv.font(11.0), theme::TEXT_FAINT);
            ui.painter().text(r.right_center() - vec2(cv.len(14.0), 0.0), Align2::RIGHT_CENTER, "?  for help on each control", cv.font(10.5), theme::TEXT_FAINT);
            return;
        }
        let text = self.help.unwrap_or(HELP_IDLE);
        let galley = ui.painter().layout(text.to_owned(), cv.font(11.5), if self.help.is_some() { theme::TEXT } else { theme::TEXT_DIM }, r.width() - cv.len(28.0));
        let pos = pos2(r.left() + cv.len(14.0), r.center().y - galley.size().y / 2.0);
        ui.painter().galley(pos, galley, theme::TEXT);
    }
}

/// The small "Detect" button; while listening it fills with progress and cancels on click.
fn detect_pill(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, progress: f32) -> egui::Response {
    let listening = progress >= 0.0;
    let r = pill(ui, cv, x, y, 54.0, 22.0, listening, if listening { "" } else { "Detect" }, theme::INPUT, true);
    if listening {
        let rect = cv.r(x, y, 54.0, 22.0);
        let fill = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * progress.clamp(0.0, 1.0), rect.bottom()));
        ui.painter().rect_filled(fill, rect.height() / 2.0, with_alpha(theme::INPUT, 0.35));
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("{:.0}%", progress * 100.0), cv.font(10.5), theme::TEXT);
    }
    r
}
