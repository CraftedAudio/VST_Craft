//! The Tandem editor: the input and the doubles on the left, the performance scope (the voice
//! and its doubles in pitch and time) and the stereo field in the middle, variation, levels and
//! pans on the right. Laid out on a fixed design canvas that scales with the window.

mod scope;

use crate::params::{Doubles, IntervalChoice, Range, TandemParams};
use crate::Shared;
use aldebaran_kit::canvas::Canvas;
use aldebaran_kit::draw::{icon, knob, panel, pill, Glyph};
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::set;
use craft_gui::presets::PresetBrowser;
use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

/// The design size; the window scales it.
pub const DESIGN: egui::Vec2 = egui::vec2(1000.0, 640.0);

/// The voice's and the doubles' colors.
pub const VOICE_COLOR: egui::Color32 = theme::INPUT;
pub const DOUBLE_COLORS: [egui::Color32; 2] = [theme::ACCENT, theme::GOLD];

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

/// Editor preferences, kept in `Documents/Aldebaran Audio/Tandem/Settings.json` by Save All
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

pub fn create(params: Arc<TandemParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<TandemEditor>> {
    let hint = ResizeHint { can_resize: true, can_resize_horizontally: true, can_resize_vertically: true, ..Default::default() };
    let repaint = shared.repaint.clone();
    // Debug builds only: open the settings at startup, for screenshots
    let shot = if cfg!(debug_assertions) { std::env::var("FP_SHOT").ok() } else { None };
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Tandem").with_resize_hint(hint),
        TandemEditor {
            params,
            shared,
            gui: None,
            prefs: load_prefs(),
            settings_open: shot.as_deref() == Some("settings"),
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            scope: scope::ScopeState::default(),
            saved_note: None,
        },
    )
}

pub struct TandemEditor {
    params: Arc<TandemParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    prefs: Prefs,
    settings_open: bool,
    presets: PresetBrowser,
    scope: scope::ScopeState,
    saved_note: Option<(String, std::time::Instant)>,
}

/// Everything a section of the editor needs to draw itself.
pub(crate) struct Ctx<'a> {
    pub cv: Canvas,
    pub params: &'a TandemParams,
    pub shared: &'a Shared,
    pub setter: &'a ParamSetter<'a>,
    pub tooltips: bool,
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

    pub fn stereo(&self) -> bool {
        self.shared.stereo.load(Ordering::Relaxed)
    }

    pub fn pair(&self) -> bool {
        self.params.doubles.value() == Doubles::Pair
    }
}

impl NiceEguiApp for TandemEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let params = self.params.clone();
        let shared = self.shared.clone();
        let min = DESIGN * 0.65;
        ResizableWindow::new("tandem").min_size(min).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let cv = Canvas::fit(full, DESIGN);
            let c = Ctx { cv, params: &params, shared: &shared, setter: &setter, tooltips: self.prefs.tooltips };
            self.header(ui, &c, &gui);
            left_column(ui, &c);
            scope::show(ui, &c, &mut self.scope);
            scope::stereo(ui, &c);
            right_column(ui, &c);
            if self.settings_open {
                self.settings(ui, &c);
            }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

impl TandemEditor {
    fn header(&mut self, ui: &mut Ui, c: &Ctx, gui: &GuiContext) {
        let cv = c.cv;
        let painter = ui.painter();
        let bar = cv.r(0.0, 0.0, DESIGN.x, 52.0);
        painter.rect_filled(bar, 0.0, theme::HEADER);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::GRID_STRONG));
        aldebaran_kit::mark::draw(painter, cv.p(33.0, 26.0), cv.len(17.0));
        painter.text(cv.p(56.0, 20.0), Align2::LEFT_CENTER, "Tandem", cv.font(17.0), theme::TEXT);
        painter.text(cv.p(57.0, 37.0), Align2::LEFT_CENTER, "ALDEBARAN AUDIO", cv.font(8.5), theme::TEXT_DIM);
        painter.text(cv.p(232.0, 26.0), Align2::LEFT_CENTER, "a second take, from the first", cv.font(11.0), theme::TEXT_FAINT);

        // Presets
        let preset_rect = cv.r(470.0, 10.0, 360.0, 32.0);
        let mut row = ui.new_child(UiBuilder::new().max_rect(preset_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let _ = self.presets.ui(&mut row, gui, c.params);

        let y = 14.0;
        let r = icon(ui, &cv, 904.0, y, 24.0, Glyph::Help, self.prefs.tooltips, theme::GOLD, true);
        if r.clicked() {
            self.prefs.tooltips = !self.prefs.tooltips;
        }
        c.tip(r, "Tooltips: show or hide these hints.");
        let r = icon(ui, &cv, 932.0, y, 24.0, Glyph::Gear, self.settings_open, theme::ACCENT, true);
        if r.clicked() {
            self.settings_open = !self.settings_open;
        }
        c.tip(r, "Settings: tooltips, saving defaults, window size.");
        let on = !c.params.bypass.value();
        let r = icon(ui, &cv, 960.0, y, 24.0, Glyph::Power, on, theme::ACCENT, true);
        if r.clicked() {
            set(c.setter, &c.params.bypass, on);
        }
        c.tip(r, "Bypass: lit while the doubles sing. Bypassed, the voice passes alone, in the middle and in time.");
    }

    fn settings(&mut self, ui: &mut Ui, c: &Ctx) {
        let cv = c.cv;
        let anchor = cv.p(984.0, 46.0);
        let area = egui::Area::new(egui::Id::unique("tandem_settings")).pivot(Align2::RIGHT_TOP).fixed_pos(anchor).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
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
                ui.label(egui::RichText::new("New instances start with these settings and tooltips (the vocal range and Low Latency stay each track's own).").size(10.0).color(theme::TEXT_DIM));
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
                ui.label(egui::RichText::new(format!("Tandem {} by Aldebaran Audio", env!("CARGO_PKG_VERSION"))).size(10.0).color(theme::TEXT_FAINT));
            });
        });
        let rect = area.response.rect;
        let gear = cv.r(932.0, 14.0, 24.0, 24.0);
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

/// A panel with a title.
pub(crate) fn titled(ui: &Ui, cv: &Canvas, r: Rect, title: &str) {
    panel(ui, cv, r);
    ui.painter().text(cv.p(r.left() + 16.0, r.top() + 18.0), Align2::LEFT_CENTER, title, cv.font(10.5), theme::TEXT_DIM);
}

/// A big choice button; returns true when clicked.
#[allow(clippy::too_many_arguments)]
fn choice(ui: &mut Ui, cv: &Canvas, id: (&str, usize), x: f32, y: f32, w: f32, h: f32, text: &str, on: bool, enabled: bool) -> egui::Response {
    let rect = cv.r(x, y, w, h);
    let r = ui.interact(rect, ui.scope_id().with(id), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    let fill = if on && enabled {
        with_alpha(theme::ACCENT, 0.22)
    } else if r.hovered() && enabled {
        theme::PANEL_HI
    } else {
        theme::PANEL_LO
    };
    painter.rect_filled(rect, cv.len(7.0), fill);
    painter.rect_stroke(rect, cv.len(7.0), Stroke::new(1.0, if on && enabled { theme::ACCENT } else { theme::GRID_STRONG }), StrokeKind::Inside);
    let tc = if !enabled {
        theme::TEXT_FAINT
    } else if on {
        theme::TEXT
    } else {
        theme::TEXT_DIM
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, cv.font(if h > 30.0 { 13.0 } else { 11.5 }), tc);
    r
}

/// The input (vocal range, latency), the doubles, and their tone.
fn left_column(ui: &mut Ui, c: &Ctx) {
    let cv = c.cv;
    let p = c.params;

    titled(ui, &cv, Rect::from_min_size(pos2(16.0, 64.0), vec2(240.0, 166.0)), "VOCAL RANGE");
    let range = p.range.value();
    for (i, (r, name)) in [(Range::Soprano, "Soprano"), (Range::AltoTenor, "Alto/Tenor"), (Range::BaritoneBass, "Baritone/Bass"), (Range::Instrument, "Instrument")].into_iter().enumerate() {
        let (x, y) = (30.0 + (i % 2) as f32 * 110.0, 90.0 + (i / 2) as f32 * 36.0);
        let resp = choice(ui, &cv, ("range", i), x, y, 104.0, 30.0, name, range == r, true);
        if resp.clicked() && range != r {
            set(c.setter, &p.range, r);
        }
        c.tip(resp, "Vocal Range: the range of the track, so the pitch tracking works best. Lower ranges look further ahead (more latency). Instrument is for solo instruments of any range.");
    }
    let low = p.low_latency.value();
    let r = pill(ui, &cv, 30.0, 166.0, 214.0, 26.0, low, "Low Latency", theme::GOLD, true);
    if r.clicked() {
        set(c.setter, &p.low_latency, !low);
    }
    c.tip(r, "Low Latency: for recording and live monitoring. Tandem looks only about 2 ms ahead, so the doubles can only come in late and their grains are a little less clean. Turn it off for mixing.");
    let ms = c.shared.latency_ms.load(Ordering::Relaxed);
    ui.painter().text(cv.p(136.0, 212.0), Align2::CENTER_CENTER, format!("Latency {ms:.1} ms, compensated by the host"), cv.font(10.0), theme::TEXT_FAINT);

    titled(ui, &cv, Rect::from_min_size(pos2(16.0, 242.0), vec2(240.0, 176.0)), "DOUBLES");
    let pair = c.pair();
    for (i, (d, name)) in [(Doubles::Single, "Single"), (Doubles::Pair, "Pair")].into_iter().enumerate() {
        let resp = choice(ui, &cv, ("doubles", i), 30.0 + i as f32 * 110.0, 268.0, 104.0, 34.0, name, p.doubles.value() == d, true);
        if resp.clicked() && p.doubles.value() != d {
            set(c.setter, &p.doubles, d);
        }
        c.tip(resp, "Doubles: one double, or a pair (two doubles, each its own take, panned as mirror images by Double Pan: a classic stacked lead).");
    }
    let rows = [(&p.interval_1, "Double 1", true), (&p.interval_2, "Double 2", pair)];
    for (row, (param, name, enabled)) in rows.into_iter().enumerate() {
        let y = 318.0 + row as f32 * 34.0;
        let painter = ui.painter();
        painter.circle_filled(cv.p(36.0, y + 12.0), cv.len(4.0), if enabled { DOUBLE_COLORS[row] } else { theme::TEXT_FAINT });
        painter.text(cv.p(46.0, y + 12.0), Align2::LEFT_CENTER, name, cv.font(11.0), if enabled { theme::TEXT } else { theme::TEXT_FAINT });
        let v = param.value();
        for (k, (choice_v, label)) in [(IntervalChoice::Unison, "Unison"), (IntervalChoice::OctaveDown, "8vb"), (IntervalChoice::OctaveUp, "8va")].into_iter().enumerate() {
            let w = if k == 0 { 58.0 } else { 40.0 };
            let x = [106.0, 168.0, 212.0][k];
            let resp = choice(ui, &cv, ("interval", row * 3 + k), x, y, w, 24.0, label, v == choice_v, enabled);
            if resp.clicked() && v != choice_v {
                set(c.setter, param, choice_v);
            }
            c.tip(resp, "Interval: the double in unison with the voice, an octave below (8vb) or an octave above (8va). Its formants stay where they are, so it still sounds like a voice.");
        }
    }
    let note = if pair { "Double Pan places both, mirrored." } else { "One double: Double Pan places it." };
    ui.painter().text(cv.p(136.0, 400.0), Align2::CENTER_CENTER, note, cv.font(10.0), theme::TEXT_FAINT);

    titled(ui, &cv, Rect::from_min_size(pos2(16.0, 430.0), vec2(240.0, 194.0)), "DOUBLE TONE");
    let r = knob(ui, &cv, 56.0, 512.0, 24.0, &p.sibilance, c.setter, "Sibilance", theme::GOLD, false, true);
    c.tip(r, "Sibilance Tamer: ducks the doubles on the voice's S, T and breath sounds. Stacked sibilants are what gives a double away; engineers de-ess doubles hard. 0 leaves them alone.");
    let r = knob(ui, &cv, 136.0, 512.0, 24.0, &p.low_cut, c.setter, "Low Cut", theme::INPUT, false, true);
    c.tip(r, "Low Cut: thins the doubles below this frequency, so they sit behind the voice without muddying it. Off at the bottom.");
    let r = knob(ui, &cv, 216.0, 512.0, 24.0, &p.high_cut, c.setter, "High Cut", theme::INPUT, false, true);
    c.tip(r, "High Cut: darkens the doubles above this frequency. Off at the top.");
    ui.painter().text(cv.p(136.0, 594.0), Align2::CENTER_CENTER, "These act on the doubles only.", cv.font(10.0), theme::TEXT_FAINT);
}

/// Variation, levels and pans.
fn right_column(ui: &mut Ui, c: &Ctx) {
    let cv = c.cv;
    let p = c.params;
    let stereo = c.stereo();
    let pair = c.pair();

    titled(ui, &cv, Rect::from_min_size(pos2(744.0, 64.0), vec2(240.0, 290.0)), "VARIATION");
    let r = knob(ui, &cv, 804.0, 142.0, 28.0, &p.pitch, c.setter, "Pitch", theme::ACCENT, false, true);
    c.tip(r, "Pitch Variation: how far the double lands from the voice's pitch (up to about 25 cents, drawn again on every note), and how much it drifts. Higher is a looser take.");
    let r = knob(ui, &cv, 924.0, 142.0, 28.0, &p.timing, c.setter, "Timing", theme::ACCENT, false, true);
    c.tip(r, "Timing Variation: how early or late the double comes in (up to 15 ms early and 35 ms late), drawn again on every word. It moves between words, so a held note never bends.");
    let r = knob(ui, &cv, 804.0, 266.0, 28.0, &p.timbre, c.setter, "Timbre", theme::GOLD, true, true);
    c.tip(r, "Vocal Timbre: the double's throat. Positive values lengthen the vocal tract (lower formants, a deeper voice), negative values shorten it (higher formants). 0 is the same singer.");
    let r = knob(ui, &cv, 924.0, 266.0, 28.0, &p.vibrato, c.setter, "Vibrato", theme::GOLD, true, true);
    c.tip(r, "Vibrato: the double's vibrato against the voice's. Positive values deepen it (up to 2.5 times), negative values flatten it (-100 is no vibrato at all). 0 keeps the voice's own.");

    titled(ui, &cv, Rect::from_min_size(pos2(744.0, 366.0), vec2(240.0, 258.0)), "LEVEL & PAN");
    let r = knob(ui, &cv, 784.0, 438.0, 22.0, &p.original_level, c.setter, "Original", VOICE_COLOR, false, true);
    c.tip(r, "Original Level: the voice's level. Off leaves only the doubles.");
    let r = knob(ui, &cv, 864.0, 438.0, 22.0, &p.double_level, c.setter, "Double", DOUBLE_COLORS[0], false, true);
    c.tip(r, "Double Level: the (first) double's level.");
    let r = knob(ui, &cv, 944.0, 438.0, 22.0, &p.double2_level, c.setter, "Double 2", DOUBLE_COLORS[1], false, pair);
    c.tip(r, "Double 2 Level: the second double's level (Pair only).");
    let r = knob(ui, &cv, 804.0, 540.0, 24.0, &p.original_pan, c.setter, "Original Pan", VOICE_COLOR, true, stereo);
    c.tip(r, "Original Pan: where the voice sits, left to right. Needs a stereo or mono-to-stereo track.");
    let r = knob(ui, &cv, 924.0, 540.0, 24.0, &p.double_pan, c.setter, "Double Pan", DOUBLE_COLORS[0], true, stereo);
    c.tip(r, "Double Pan: where the double sits. With a pair, the second double sits at the mirror image (L 60 and R 60). Needs a stereo or mono-to-stereo track.");
    let (text, color) = if stereo { ("Drag the dots in the stereo field too.", theme::TEXT_FAINT) } else { ("Mono track: the pans are off.", theme::GOLD) };
    ui.painter().text(cv.p(864.0, 608.0), Align2::CENTER_CENTER, text, cv.font(10.0), color);
}
