//! The KeySense editor: the three detection methods side by side (Listen, Use File, Manual),
//! the central display (key and scale, relative key, reference tuning, tempo, and the notes
//! heard), the scale keyboard, and Send to Tuners. Laid out on a fixed design canvas that
//! scales with the window.

mod keyboard;

use crate::engine::{Shared, KEY_AFTER_S, LISTEN_MAX_S, LISTEN_S};
use crate::params::{KeyScale, KeySenseParams, Mode, Session};
use aldebaran_kit::canvas::Canvas;
use aldebaran_kit::draw::{dropdown, icon, panel, pill, Glyph};
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::set;
use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

/// The design size; the window scales it.
pub const DESIGN: egui::Vec2 = egui::vec2(920.0, 600.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

/// Editor preferences, kept in `Documents/Aldebaran Audio/KeySense/Settings.json` by Save All
/// Settings As Default.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub tooltips: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { tooltips: true }
    }
}

fn prefs_path() -> Option<PathBuf> {
    craft_gui::presets::plugin_dir(crate::factory::PLUGIN).map(|d| d.join("Settings.json"))
}

fn load_prefs() -> Prefs {
    prefs_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn create(params: Arc<KeySenseParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<KeySenseEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    // Debug builds only: open the settings or the key list at startup, for screenshots
    let shot = if cfg!(debug_assertions) { std::env::var("FP_SHOT").ok() } else { None };
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("KeySense").with_resize_hint(hint),
        KeySenseEditor {
            params,
            shared,
            gui: None,
            prefs: load_prefs(),
            settings_open: shot.as_deref() == Some("settings"),
            open_list: if shot.as_deref() == Some("keys") { Some("key") } else { None },
            send_down: false,
            keys: keyboard::KeyboardState::default(),
            saved_note: None,
        },
    )
}

pub struct KeySenseEditor {
    params: Arc<KeySenseParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    prefs: Prefs,
    settings_open: bool,
    open_list: Option<&'static str>,
    /// Send to Tuners is held down (its parameter is mid-gesture).
    send_down: bool,
    keys: keyboard::KeyboardState,
    /// "Saved" feedback in the settings.
    saved_note: Option<(String, std::time::Instant)>,
}

/// Everything a section needs to draw itself.
pub(crate) struct Ctx<'a> {
    pub cv: Canvas,
    pub params: &'a KeySenseParams,
    pub shared: &'a Shared,
    pub setter: &'a ParamSetter<'a>,
    pub tooltips: bool,
    pub session: Session,
}

impl Ctx<'_> {
    /// The tooltip for a control, when tooltips are on.
    pub fn tip(&self, r: egui::Response, text: &str) -> egui::Response {
        if self.tooltips {
            r.on_hover_text(text)
        } else {
            r
        }
    }

    fn edit(&self, f: impl FnOnce(&mut Session)) {
        if let Ok(mut s) = self.params.session.write() {
            f(&mut s);
        }
    }
}

const KEY_TIP: &str = "The key and scale detected (or chosen in Manual mode): what Send to Tuners sends.";

impl NiceEguiApp for KeySenseEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let params = self.params.clone();
        let shared = self.shared.clone();
        let min = DESIGN * 0.7;
        // Files dropped anywhere on the window are analyzed
        ui.ctx().data_mut(|d| d.insert_temp(nice_plug_egui::accept_file_drops_id(), true));

        ResizableWindow::new("keysense").min_size(min).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let cv = Canvas::fit(full, DESIGN);
            let session = params.session.read().map(|s| s.clone()).unwrap_or_default();
            let c = Ctx { cv, params: &params, shared: &shared, setter: &setter, tooltips: self.prefs.tooltips, session };

            self.header(ui, &c);
            self.modes(ui, &c);
            display(ui, &c);
            keyboard::show(ui, &c, &mut self.keys);
            self.send_bar(ui, &c);
            self.drops(ui, &c);
            if self.settings_open {
                self.settings(ui, &c);
            }
        });
        let busy = shared.analyzing_file() || (shared.listening.load(Ordering::Relaxed) && shared.playing.load(Ordering::Relaxed));
        ui.ctx().request_repaint_after(Duration::from_millis(if busy { 33 } else { 100 }));
    }
}

impl KeySenseEditor {
    fn header(&mut self, ui: &mut Ui, c: &Ctx) {
        let cv = c.cv;
        let painter = ui.painter();
        let bar = cv.r(0.0, 0.0, DESIGN.x, 52.0);
        painter.rect_filled(bar, 0.0, theme::HEADER);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::GRID_STRONG));
        aldebaran_kit::mark::draw(painter, cv.p(33.0, 26.0), cv.len(17.0));
        painter.text(cv.p(56.0, 20.0), Align2::LEFT_CENTER, "KeySense", cv.font(17.0), theme::TEXT);
        painter.text(cv.p(57.0, 37.0), Align2::LEFT_CENTER, "ALDEBARAN AUDIO", cv.font(8.5), theme::TEXT_DIM);
        painter.text(cv.p(460.0, 26.0), Align2::CENTER_CENTER, "key · scale · tuning · tempo", cv.font(11.0), theme::TEXT_FAINT);

        let y = 14.0;
        let r = icon(ui, &cv, 828.0, y, 24.0, Glyph::Help, self.prefs.tooltips, theme::GOLD, true);
        if r.clicked() {
            self.prefs.tooltips = !self.prefs.tooltips;
        }
        c.tip(r, "Tooltips: show or hide these hints.");
        let r = icon(ui, &cv, 856.0, y, 24.0, Glyph::Gear, self.settings_open, theme::ACCENT, true);
        if r.clicked() {
            self.settings_open = !self.settings_open;
        }
        c.tip(r, "Settings: tooltips, saving defaults, window size.");
        let on = !c.params.bypass.value();
        let r = icon(ui, &cv, 884.0, y, 24.0, Glyph::Power, on, theme::ACCENT, true);
        if r.clicked() {
            set(c.setter, &c.params.bypass, on);
        }
        c.tip(r, "Bypass: lit while KeySense is analyzing. Bypass it once the key is sent to save CPU; the audio always passes unchanged.");
    }

    /// The three detection methods.
    fn modes(&mut self, ui: &mut Ui, c: &Ctx) {
        let cv = c.cv;
        let s = c.shared;
        let r = Ordering::Relaxed;
        let mode = c.session.mode;
        let bypassed = c.params.bypass.value();

        // Listen
        let rect = Rect::from_min_size(pos2(16.0, 64.0), vec2(288.0, 112.0));
        let resp = card(ui, &cv, rect, "listen", mode == Mode::Listen, "Listen");
        listen_icon(ui, &cv, pos2(rect.left() + 26.0, rect.top() + 26.0), mode == Mode::Listen);
        let listening = s.listening.load(r);
        let heard = s.heard_s.load(r);
        let (status, progress) = if bypassed {
            ("Bypassed".to_owned(), None)
        } else if listening && !s.playing.load(r) {
            ("Waiting for transport: press play".to_owned(), Some(heard / LISTEN_S))
        } else if listening && heard >= LISTEN_S {
            // Past the usual length: still waiting for a clear beat
            ("Listening… (finding the tempo)".to_owned(), Some(((heard - LISTEN_S) / (LISTEN_MAX_S - LISTEN_S)).min(1.0)))
        } else if listening {
            (if heard < KEY_AFTER_S { "Listening…".to_owned() } else { "Listening… (refining)".to_owned() }, Some(heard / LISTEN_S))
        } else if c.session.listen.is_some() {
            ("Done. Click to listen again".to_owned(), None)
        } else {
            ("Click, then play the song".to_owned(), None)
        };
        let painter = ui.painter();
        painter.text(cv.p(rect.left() + 16.0, rect.top() + 62.0), Align2::LEFT_CENTER, status, cv.font(11.5), if mode == Mode::Listen { theme::TEXT } else { theme::TEXT_DIM });
        if let Some(p) = progress.filter(|_| mode == Mode::Listen) {
            bar(ui, &cv, Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 82.0), vec2(rect.width() - 32.0, 6.0)), p, theme::INPUT);
            // The input's level
            let level = (s.level.load(r).max(1e-6).log10() * 20.0 + 60.0).clamp(0.0, 60.0) / 60.0;
            painter.circle_filled(cv.p(rect.right() - 20.0, rect.top() + 26.0), cv.len(4.0), with_alpha(theme::INPUT, 0.2 + 0.8 * level));
        } else {
            painter.text(cv.p(rect.left() + 16.0, rect.top() + 88.0), Align2::LEFT_CENTER, "Analyzes the song as it plays (master bus).", cv.font(10.0), theme::TEXT_FAINT);
        }
        if resp.clicked() {
            s.restart.store(true, r);
            if bypassed {
                set(c.setter, &c.params.bypass, false);
            }
        }
        c.tip(resp, "Listen: analyzes the audio coming in while the transport plays. Play at least 5 seconds of the song's main chord progression; the tempo takes about 10 seconds. Click again to listen again (to another part of the song, say).");

        // Use File
        let rect = Rect::from_min_size(pos2(316.0, 64.0), vec2(288.0, 112.0));
        let resp = card(ui, &cv, rect, "file", mode == Mode::File, "Use File");
        file_icon(ui, &cv, pos2(rect.left() + 26.0, rect.top() + 26.0), mode == Mode::File);
        let painter = ui.painter();
        let fp = s.file_progress.load(r);
        if fp >= 0.0 {
            painter.text(cv.p(rect.left() + 16.0, rect.top() + 62.0), Align2::LEFT_CENTER, "Analyzing…", cv.font(11.5), theme::TEXT);
            bar(ui, &cv, Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 82.0), vec2(rect.width() - 32.0, 6.0)), fp, theme::GOLD);
        } else {
            let name = c.session.file_name.clone().unwrap_or_else(|| "Click to choose, or drop a file here".to_owned());
            let name = ellipsize(&name, 38);
            painter.text(cv.p(rect.left() + 16.0, rect.top() + 62.0), Align2::LEFT_CENTER, name, cv.font(11.5), if mode == Mode::File { theme::TEXT } else { theme::TEXT_DIM });
            painter.text(cv.p(rect.left() + 16.0, rect.top() + 88.0), Align2::LEFT_CENTER, "WAV, AIFF, FLAC or MP3", cv.font(10.0), theme::TEXT_FAINT);
        }
        if resp.clicked() {
            let ext: Vec<&str> = crate::file::EXTENSIONS.to_vec();
            if let Some(path) = rfd::FileDialog::new().set_title("Analyze an audio file").add_filter("Audio files", &ext).pick_file() {
                s.open_file(path);
            }
        }
        c.tip(resp, "Use File: analyzes a whole audio file (WAV, AIFF, FLAC or MP3) from disk. You can also drag a file onto the window.");

        // Manual
        let rect = Rect::from_min_size(pos2(616.0, 64.0), vec2(288.0, 112.0));
        let resp = card(ui, &cv, rect, "manual", mode == Mode::Manual, "Manual");
        manual_icon(ui, &cv, pos2(rect.left() + 26.0, rect.top() + 26.0), mode == Mode::Manual);
        if resp.clicked() && mode != Mode::Manual {
            // Manual starts on Chromatic
            c.edit(|ss| ss.mode = Mode::Manual);
            set(c.setter, &c.params.key, KeyScale::Chromatic);
        }
        c.tip(resp, "Manual: choose the key and scale yourself, to send to every tuner at once. Automate the Key / Scale and Send to Tuners parameters for songs that change key.");
        let items: Vec<&str> = KeyScale::variants().to_vec();
        if let Some(i) = dropdown(ui, &cv, "key", rect.left() + 16.0, rect.top() + 54.0, rect.width() - 32.0, "Key / Scale", &items, c.params.key.value().to_index(), &mut self.open_list, 3) {
            c.edit(|ss| ss.mode = Mode::Manual);
            set(c.setter, &c.params.key, KeyScale::from_index(i));
        }
    }

    fn send_bar(&mut self, ui: &mut Ui, c: &Ctx) {
        let cv = c.cv;
        let s = c.shared;
        let p = c.params;
        let rect = cv.r(16.0, 540.0, 300.0, 44.0);
        let resp = ui.interact(rect, ui.scope_id().with("send"), Sense::click_and_drag());
        let message = c.session.message(p.key.value(), p.tuning.value());
        let enabled = message.is_some();
        let down = resp.is_pointer_button_down_on();
        let painter = ui.painter();
        let fill = if !enabled {
            theme::PANEL_LO
        } else if down {
            with_alpha(theme::ACCENT, 0.55)
        } else if resp.hovered() {
            with_alpha(theme::ACCENT, 0.32)
        } else {
            with_alpha(theme::ACCENT, 0.22)
        };
        painter.rect_filled(rect, cv.len(10.0), fill);
        painter.rect_stroke(rect, cv.len(10.0), Stroke::new(1.0, if enabled { theme::ACCENT } else { theme::GRID_STRONG }), StrokeKind::Inside);
        let label = match message {
            Some(m) => format!("Send {} to Tuners", m.label()),
            None => "Send to Tuners".to_owned(),
        };
        painter.text(rect.center(), Align2::CENTER_CENTER, label, cv.font(14.0), if enabled { theme::TEXT } else { theme::TEXT_FAINT });
        // A momentary parameter, so hosts can record the press as automation
        if down && !self.send_down {
            self.send_down = true;
            c.setter.begin_set_parameter(&p.send);
            c.setter.set_parameter(&p.send, true);
            s.send_request.store(true, Ordering::Relaxed);
        } else if !down && self.send_down {
            self.send_down = false;
            c.setter.set_parameter(&p.send, false);
            c.setter.end_set_parameter(&p.send);
        }
        c.tip(resp, "Send to Tuners: sets the key and scale of every VocalPitch RT and VocalPitch Pro with Receive Key on, in this project and others open. Record it as automation to send key changes as the song plays.");

        let r = pill(ui, &cv, 328.0, 548.0, 150.0, 28.0, p.tuning.value(), "Include Tuning", theme::GOLD, true);
        if r.clicked() {
            set(c.setter, &p.tuning, !p.tuning.value());
        }
        c.tip(r, "Include Tuning: sends also set the tuners' Detune to the reference tuning detected (Listen and File modes).");

        // What happened last
        let painter = ui.painter();
        let at = cv.p(496.0, 562.0);
        if let Some(text) = s.current_notice() {
            painter.text(at, Align2::LEFT_CENTER, ellipsize(&text, 70), cv.font(11.0), theme::GOLD);
        } else if let Some((m, when)) = s.last_sent() {
            let ago = when.elapsed().as_secs();
            let ago = if ago < 5 { "just now".to_owned() } else if ago < 120 { format!("{ago} s ago") } else { format!("{} min ago", ago / 60) };
            let tuning = m.a4.map(|a| format!(" (A = {a:.1} Hz)")).unwrap_or_default();
            painter.text(at, Align2::LEFT_CENTER, format!("Sent {}{} to the tuners {}", m.label(), tuning, ago), cv.font(11.0), theme::OK);
        } else {
            painter.text(at, Align2::LEFT_CENTER, "Tuners take keys while their Receive Key setting is on.", cv.font(11.0), theme::TEXT_FAINT);
        }
    }

    /// Audio files dropped on the window.
    fn drops(&mut self, ui: &mut Ui, c: &Ctx) {
        let (hovered, dropped) = ui.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<PathBuf>>()));
        if hovered {
            let r = ui.max_rect();
            ui.painter().rect_filled(r, 0.0, with_alpha(theme::BG, 0.8));
            ui.painter().rect_stroke(r.shrink(c.cv.len(10.0)), c.cv.len(12.0), Stroke::new(c.cv.len(2.0), theme::GOLD), StrokeKind::Inside);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Drop an audio file to analyze it", c.cv.font(18.0), theme::GOLD);
        }
        if let Some(path) = dropped.into_iter().next() {
            if crate::file::supported(&path) {
                c.shared.open_file(path);
            } else {
                c.shared.notify("That isn't a WAV, AIFF, FLAC or MP3 file.");
            }
        }
    }

    fn settings(&mut self, ui: &mut Ui, c: &Ctx) {
        let cv = c.cv;
        let anchor = cv.p(908.0, 46.0);
        let area = egui::Area::new(egui::Id::unique("ks_settings")).pivot(Align2::RIGHT_TOP).fixed_pos(anchor).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(290.0);
                ui.label(egui::RichText::new("Settings").strong().color(theme::TEXT));
                ui.add_space(6.0);
                if aldebaran_kit::widgets::toggle(ui, self.prefs.tooltips, "View Tooltips", theme::GOLD).clicked() {
                    self.prefs.tooltips = !self.prefs.tooltips;
                }
                ui.add_space(8.0);
                if ui.button("Save All Settings As Default").clicked() {
                    self.saved_note = Some((self.save_defaults(c), std::time::Instant::now()));
                }
                ui.label(egui::RichText::new("New instances start with these tooltips and Include Tuning setting.").size(10.0).color(theme::TEXT_DIM));
                if let Some((text, at)) = &self.saved_note {
                    if at.elapsed() < Duration::from_secs(4) {
                        ui.label(egui::RichText::new(text).size(10.0).color(theme::OK));
                    }
                }
                ui.add_space(8.0);
                if ui.button("Reset Window Size").clicked() {
                    nice_plug_egui::reset_window_size(ui.ctx());
                }
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("Keys go to VocalPitch RT and VocalPitch Pro, in this host and any other open, while their Receive Key setting is on.")
                        .size(10.0)
                        .color(theme::TEXT_DIM),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new(format!("KeySense {} by Aldebaran Audio", env!("CARGO_PKG_VERSION"))).size(10.0).color(theme::TEXT_FAINT));
            });
        });
        let rect = area.response.rect;
        let gear = cv.r(856.0, 14.0, 24.0, 24.0);
        if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !rect.contains(p) && !gear.contains(p)) {
            self.settings_open = false;
        }
    }

    fn save_defaults(&self, c: &Ctx) -> String {
        use craft_gui::presets::{capture, presets_dir, DEFAULT_NAME, EXTENSION};
        let f = crate::factory::PLUGIN;
        let preset = capture(c.params, f.name, env!("CARGO_PKG_VERSION"), DEFAULT_NAME, crate::factory::NOT_IN_PRESETS);
        let saved = presets_dir(f).ok_or("No Documents folder found".to_owned()).and_then(|d| preset.save(&d.join(format!("{DEFAULT_NAME}.{EXTENSION}"))));
        let prefs = prefs_path().ok_or("No Documents folder found".to_owned()).and_then(|p| {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(p, serde_json::to_string_pretty(&self.prefs).unwrap_or_default()).map_err(|e| e.to_string())
        });
        match saved.and(prefs) {
            Ok(()) => "Saved. New instances start this way.".to_owned(),
            Err(e) => format!("Couldn't save: {e}"),
        }
    }
}

/// The central display.
fn display(ui: &mut Ui, c: &Ctx) {
    let cv = c.cv;
    let s = &c.session;
    panel(ui, &cv, Rect::from_min_size(pos2(16.0, 188.0), vec2(888.0, 232.0)));
    let key = s.key(c.params.key.value());
    let detected = s.detected();
    let painter = ui.painter();

    // Key and scale
    painter.text(cv.p(288.0, 210.0), Align2::CENTER_CENTER, "KEY / SCALE", cv.font(10.0), theme::TEXT_DIM);
    let key_rect = cv.r(40.0, 222.0, 496.0, 64.0);
    let key_text = key.map_or("– – –".to_owned(), |k| k.name().to_owned());
    painter.text(key_rect.center(), Align2::CENTER_CENTER, &key_text, cv.font(44.0), if key.is_some() { theme::TEXT } else { theme::TEXT_FAINT });
    let r = ui.interact(key_rect, ui.scope_id().with("key_display"), Sense::hover());
    c.tip(r, KEY_TIP);

    // The relative key, with the swap
    if let (Some(k), true) = (key, s.mode != Mode::Manual || c.params.key.value() != KeyScale::Chromatic) {
        let (root, scale) = k.parts();
        if scale != aldebaran_kit::keybus::BusScale::Chromatic {
            let minor = scale == aldebaran_kit::keybus::BusScale::Minor;
            let (rr, rm) = craft_tune::songkey::relative(root, minor);
            let rel = KeyScale::of(rr, rm);
            painter.text(cv.p(250.0, 304.0), Align2::RIGHT_CENTER, format!("Relative: {}", rel.name()), cv.font(13.0), theme::TEXT_DIM);
            let r = pill(ui, &cv, 262.0, 292.0, 90.0, 24.0, s.mode != Mode::Manual && s.swapped, "Swap", theme::ACCENT, true);
            if r.clicked() {
                if s.mode == Mode::Manual {
                    set(c.setter, &c.params.key, rel);
                } else {
                    c.edit(|ss| ss.swapped = !ss.swapped);
                }
            }
            c.tip(r, "Relative Key Swap: switch to the relative major or minor (the same notes, another root). Detection can pick the wrong one of the pair; choose the one that fits the song.");
            if detected.is_some_and(|d| d.relative_margin < 0.03) {
                ui.painter().text(cv.p(372.0, 304.0), Align2::LEFT_CENTER, "close call: check the relative", cv.font(10.5), theme::GOLD);
            }
        }
    }

    // The notes heard
    chroma(ui, c, detected.map(|d| d.chroma), key);

    // Reference tuning
    let painter = ui.painter();
    let ref_rect = cv.r(568.0, 196.0, 328.0, 104.0);
    painter.rect_filled(ref_rect, cv.len(8.0), theme::PANEL_LO);
    painter.text(cv.p(584.0, 214.0), Align2::LEFT_CENTER, "REFERENCE", cv.font(10.0), theme::TEXT_DIM);
    let (a4, cents) = match detected {
        Some(d) => (d.a4, d.detune_cents()),
        None => (440.0, 0.0),
    };
    let off = cents.abs() >= 2.0;
    let color = if detected.is_none() { theme::TEXT_FAINT } else if off { theme::ACCENT } else { theme::TEXT };
    painter.text(cv.p(732.0, 250.0), Align2::CENTER_CENTER, format!("A = {a4:.1} Hz"), cv.font(28.0), color);
    let sub = if detected.is_none() { "standard tuning".to_owned() } else if off { format!("{cents:+.1} cents from A = 440: not standard tuning") } else { format!("{cents:+.1} cents: standard tuning") };
    painter.text(cv.p(732.0, 282.0), Align2::CENTER_CENTER, sub, cv.font(10.5), if off { theme::ACCENT } else { theme::TEXT_DIM });
    let r = ui.interact(ref_rect, ui.scope_id().with("ref"), Sense::hover());
    c.tip(r, "Reference frequency: the tuning the song was played at. Most music is tuned to A = 440 Hz; anything else shows in orange. Turn on Include Tuning to send it with the key, or set the tuner's Detune to match.");

    // Tempo
    let tempo_rect = cv.r(568.0, 308.0, 328.0, 104.0);
    painter.rect_filled(tempo_rect, cv.len(8.0), theme::PANEL_LO);
    painter.text(cv.p(584.0, 326.0), Align2::LEFT_CENTER, "TEMPO", cv.font(10.0), theme::TEXT_DIM);
    let bpm = s.bpm();
    let text = match bpm {
        Some(b) if (b - b.round()).abs() < 0.05 => format!("{:.0} BPM", b.round()),
        Some(b) => format!("{b:.1} BPM"),
        None => "--- BPM".to_owned(),
    };
    painter.text(cv.p(700.0, 364.0), Align2::CENTER_CENTER, text, cv.font(28.0), if bpm.is_some() { theme::TEXT } else { theme::TEXT_FAINT });
    let r = ui.interact(tempo_rect, ui.scope_id().with("tempo"), Sense::hover());
    c.tip(r, "Tempo: detected from 60 to 240 BPM (shown only; tuners don't take it). Half or double time can be detected instead of the real tempo; use /2 or x2.");
    let has = detected.and_then(|d| d.bpm).is_some();
    let r = pill(ui, &cv, 826.0, 334.0, 58.0, 24.0, s.tempo_scale == -1, "/2", theme::ACCENT, has);
    if r.clicked() {
        c.edit(|ss| ss.tempo_scale = if ss.tempo_scale == -1 { 0 } else { -1 });
    }
    c.tip(r, "Halve the tempo shown. Click again for the tempo detected.");
    let r = pill(ui, &cv, 826.0, 366.0, 58.0, 24.0, s.tempo_scale == 1, "x2", theme::ACCENT, has);
    if r.clicked() {
        c.edit(|ss| ss.tempo_scale = if ss.tempo_scale == 1 { 0 } else { 1 });
    }
    c.tip(r, "Double the tempo shown. Click again for the tempo detected.");
}

/// The pitch-class profile heard: how much of each note there was, the key's notes lit.
fn chroma(ui: &mut Ui, c: &Ctx, profile: Option<[f32; 12]>, key: Option<KeyScale>) {
    let cv = c.cv;
    let painter = ui.painter();
    let area = cv.r(40.0, 330.0, 496.0, 82.0);
    painter.text(cv.p(40.0, 330.0), Align2::LEFT_CENTER, "NOTES HEARD", cv.font(9.5), theme::TEXT_FAINT);
    let mask = key.map_or(0xfff, keyboard::scale_mask);
    let root = key.map(|k| k.parts().0);
    let w = area.width() / 12.0;
    let top = area.top() + cv.len(12.0);
    let h = area.bottom() - cv.len(16.0) - top;
    for pc in 0..12 {
        let x = area.left() + w * pc as f32;
        let in_key = mask & (1 << pc) != 0;
        let v = profile.map_or(0.0, |p| p[pc].clamp(0.0, 1.0));
        let bar_rect = Rect::from_min_max(pos2(x + w * 0.18, top + h * (1.0 - v)), pos2(x + w * 0.82, top + h));
        let back = Rect::from_min_max(pos2(x + w * 0.18, top), pos2(x + w * 0.82, top + h));
        painter.rect_filled(back, cv.len(3.0), theme::PANEL_LO);
        if v > 0.0 {
            painter.rect_filled(bar_rect, cv.len(3.0), if in_key { with_alpha(theme::ACCENT, 0.85) } else { with_alpha(theme::TEXT_DIM, 0.45) });
        }
        let name = keyboard::NOTE_NAMES[pc];
        let is_root = root == Some(pc as u8) && key != Some(KeyScale::Chromatic);
        painter.text(pos2(x + w / 2.0, area.bottom() - cv.len(6.0)), Align2::CENTER_CENTER, name, if is_root { egui::FontId::new(cv.len(11.0), egui::FontFamily::Proportional) } else { cv.font(9.5) }, if is_root { theme::GOLD } else if in_key { theme::TEXT } else { theme::TEXT_FAINT });
    }
    let r = ui.interact(area, ui.scope_id().with("chroma"), Sense::hover());
    c.tip(r, "Notes heard: how much of each note the analysis found, the key's notes in orange. A clear key shows its seven notes standing out.");
}

/// A mode card: a panel that lights when its mode is on. Returns the click response.
fn card(ui: &mut Ui, cv: &Canvas, rect: Rect, id: &str, on: bool, title: &str) -> egui::Response {
    let r = cv.r(rect.left(), rect.top(), rect.width(), rect.height());
    // The card's title row is the button (the rest may hold controls)
    let hit = cv.r(rect.left(), rect.top(), rect.width(), 46.0);
    let resp = ui.interact(hit, ui.scope_id().with(("card", id)), Sense::click());
    let painter = ui.painter();
    let fill = if on { with_alpha(theme::ACCENT, 0.10) } else if resp.hovered() { theme::PANEL_HI } else { theme::PANEL };
    painter.rect_filled(r, cv.len(10.0), fill);
    painter.rect_stroke(r, cv.len(10.0), Stroke::new(if on { cv.len(1.5) } else { 1.0 }, if on { theme::ACCENT } else { theme::GRID_STRONG }), StrokeKind::Inside);
    painter.text(cv.p(rect.left() + 48.0, rect.top() + 26.0), Align2::LEFT_CENTER, title, cv.font(15.0), if on { theme::TEXT } else { theme::TEXT_DIM });
    if on {
        painter.circle_filled(cv.p(rect.right() - 20.0, rect.top() + 26.0), cv.len(4.0), theme::ACCENT);
    }
    resp
}

fn bar(ui: &Ui, cv: &Canvas, rect: Rect, progress: f32, color: egui::Color32) {
    let r = cv.r(rect.left(), rect.top(), rect.width(), rect.height());
    let painter = ui.painter();
    painter.rect_filled(r, r.height() / 2.0, theme::PANEL_LO);
    let fill = Rect::from_min_max(r.min, pos2(r.left() + r.width() * progress.clamp(0.0, 1.0), r.bottom()));
    painter.rect_filled(fill, r.height() / 2.0, color);
}

/// An ear-like set of waves: Listen.
fn listen_icon(ui: &Ui, cv: &Canvas, at: egui::Pos2, on: bool) {
    let painter = ui.painter();
    let c = cv.p(at.x, at.y);
    let col = if on { theme::INPUT } else { theme::TEXT_DIM };
    for (i, h) in [6.0, 12.0, 18.0, 10.0, 4.0].iter().enumerate() {
        let x = c.x + cv.len(-8.0 + 4.0 * i as f32);
        painter.line_segment([pos2(x, c.y - cv.len(h / 2.0)), pos2(x, c.y + cv.len(h / 2.0))], Stroke::new(cv.len(2.0), col));
    }
}

/// A page with a folded corner: Use File.
fn file_icon(ui: &Ui, cv: &Canvas, at: egui::Pos2, on: bool) {
    let painter = ui.painter();
    let col = if on { theme::GOLD } else { theme::TEXT_DIM };
    let st = Stroke::new(cv.len(1.5), col);
    let (x, y) = (at.x - 7.0, at.y - 9.0);
    let pts = vec![cv.p(x, y), cv.p(x + 9.0, y), cv.p(x + 14.0, y + 5.0), cv.p(x + 14.0, y + 18.0), cv.p(x, y + 18.0), cv.p(x, y)];
    painter.add(egui::Shape::line(pts, st));
    painter.line_segment([cv.p(x + 9.0, y), cv.p(x + 9.0, y + 5.0)], st);
    painter.line_segment([cv.p(x + 9.0, y + 5.0), cv.p(x + 14.0, y + 5.0)], st);
}

/// Three piano keys: Manual.
fn manual_icon(ui: &Ui, cv: &Canvas, at: egui::Pos2, on: bool) {
    let painter = ui.painter();
    let col = if on { theme::ACCENT } else { theme::TEXT_DIM };
    for i in 0..3 {
        let r = cv.r(at.x - 9.0 + 6.0 * i as f32, at.y - 9.0, 5.0, 18.0);
        painter.rect_stroke(r, cv.len(1.0), Stroke::new(cv.len(1.3), col), StrokeKind::Inside);
    }
    painter.rect_filled(cv.r(at.x - 5.5, at.y - 9.0, 3.5, 10.0), 0.0, col);
    painter.rect_filled(cv.r(at.x + 0.5, at.y - 9.0, 3.5, 10.0), 0.0, col);
}

fn ellipsize(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        format!("{}…", text.chars().take(max - 1).collect::<String>())
    }
}
