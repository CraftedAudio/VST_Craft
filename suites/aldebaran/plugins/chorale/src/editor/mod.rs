//! The Chorale editor: choir size and the variations on the left, the stage in the middle
//! (every singer a light you can drag, the layouts, and the three sections), placement and the
//! room on the right. Laid out on a fixed design canvas that scales with the window.

mod stage_view;

use crate::params::{ChoirSize, ChoraleParams, SECTION_NAMES};
use crate::Shared;
use aldebaran_kit::canvas::Canvas;
use aldebaran_kit::draw::{icon, knob, panel, pill, Glyph};
use aldebaran_kit::theme::{self, with_alpha};
use aldebaran_kit::widgets::{drag_param, set};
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

/// The sections' colors, front to back.
pub const SECTION_COLORS: [egui::Color32; 3] = [theme::ACCENT, theme::GOLD, theme::INPUT];

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

/// Editor preferences, kept in `Documents/Aldebaran Audio/Chorale/Settings.json` by Save All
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

pub fn create(params: Arc<ChoraleParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<ChoraleEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    // Debug builds only: open the settings at startup, for screenshots
    let shot = if cfg!(debug_assertions) { std::env::var("FP_SHOT").ok() } else { None };
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("Chorale").with_resize_hint(hint),
        ChoraleEditor {
            params,
            shared,
            gui: None,
            prefs: load_prefs(),
            settings_open: shot.as_deref() == Some("settings"),
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            stage: stage_view::StageState::default(),
            saved_note: None,
        },
    )
}

pub struct ChoraleEditor {
    params: Arc<ChoraleParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    prefs: Prefs,
    settings_open: bool,
    presets: PresetBrowser,
    stage: stage_view::StageState,
    saved_note: Option<(String, std::time::Instant)>,
}

/// Everything a section of the editor needs to draw itself.
pub(crate) struct Ctx<'a> {
    pub cv: Canvas,
    pub params: &'a ChoraleParams,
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
}

impl NiceEguiApp for ChoraleEditor {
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
        ResizableWindow::new("chorale").min_size(min).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, theme::BG);
            let cv = Canvas::fit(full, DESIGN);
            let c = Ctx { cv, params: &params, shared: &shared, setter: &setter, tooltips: self.prefs.tooltips };
            self.header(ui, &c, &gui);
            left_column(ui, &c);
            stage_view::show(ui, &c, &mut self.stage);
            right_column(ui, &c);
            if self.settings_open {
                self.settings(ui, &c);
            }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

impl ChoraleEditor {
    fn header(&mut self, ui: &mut Ui, c: &Ctx, gui: &GuiContext) {
        let cv = c.cv;
        let painter = ui.painter();
        let bar = cv.r(0.0, 0.0, DESIGN.x, 52.0);
        painter.rect_filled(bar, 0.0, theme::HEADER);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::GRID_STRONG));
        aldebaran_kit::mark::draw(painter, cv.p(33.0, 26.0), cv.len(17.0));
        painter.text(cv.p(56.0, 20.0), Align2::LEFT_CENTER, "Chorale", cv.font(17.0), theme::TEXT);
        painter.text(cv.p(57.0, 37.0), Align2::LEFT_CENTER, "ALDEBARAN AUDIO", cv.font(8.5), theme::TEXT_DIM);
        painter.text(cv.p(232.0, 26.0), Align2::LEFT_CENTER, "one voice · a whole choir", cv.font(11.0), theme::TEXT_FAINT);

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
        c.tip(r, "Bypass: lit while the choir sings. Bypassed, the voice passes alone and stays in time.");
    }

    fn settings(&mut self, ui: &mut Ui, c: &Ctx) {
        let cv = c.cv;
        let anchor = cv.p(984.0, 46.0);
        let area = egui::Area::new(egui::Id::unique("chorale_settings")).pivot(Align2::RIGHT_TOP).fixed_pos(anchor).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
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
                ui.label(egui::RichText::new("New instances start with these settings and tooltips (the stage is the project's own).").size(10.0).color(theme::TEXT_DIM));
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
                ui.label(egui::RichText::new(format!("Chorale {} by Aldebaran Audio", env!("CARGO_PKG_VERSION"))).size(10.0).color(theme::TEXT_FAINT));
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
fn titled(ui: &Ui, cv: &Canvas, r: Rect, title: &str) {
    panel(ui, cv, r);
    ui.painter().text(cv.p(r.left() + 16.0, r.top() + 18.0), Align2::LEFT_CENTER, title, cv.font(10.5), theme::TEXT_DIM);
}

/// Choir size, the variations and the output.
fn left_column(ui: &mut Ui, c: &Ctx) {
    let cv = c.cv;
    let p = c.params;

    // Choir size: four big buttons
    titled(ui, &cv, Rect::from_min_size(pos2(16.0, 64.0), vec2(240.0, 100.0)), "CHOIR SIZE");
    let size = p.size.value();
    for (i, s) in [ChoirSize::Four, ChoirSize::Eight, ChoirSize::Sixteen, ChoirSize::ThirtyTwo].into_iter().enumerate() {
        let rect = cv.r(30.0 + i as f32 * 54.0, 92.0, 50.0, 46.0);
        let r = ui.interact(rect, ui.scope_id().with(("size", i)), Sense::click());
        let on = size == s;
        let painter = ui.painter();
        painter.rect_filled(rect, cv.len(8.0), if on { with_alpha(theme::ACCENT, 0.22) } else if r.hovered() { theme::PANEL_HI } else { theme::PANEL_LO });
        painter.rect_stroke(rect, cv.len(8.0), Stroke::new(1.0, if on { theme::ACCENT } else { theme::GRID_STRONG }), StrokeKind::Inside);
        painter.text(rect.center(), Align2::CENTER_CENTER, s.singers().to_string(), cv.font(19.0), if on { theme::TEXT } else { theme::TEXT_DIM });
        if r.clicked() && !on {
            set(c.setter, &p.size, s);
        }
        c.tip(r, "Choir Size: how many singers the voice becomes. Each size keeps its own stage arrangement.");
    }
    ui.painter().text(cv.p(136.0, 150.0), Align2::CENTER_CENTER, "singers", cv.font(10.0), theme::TEXT_FAINT);

    // Variation
    titled(ui, &cv, Rect::from_min_size(pos2(16.0, 176.0), vec2(240.0, 282.0)), "VARIATION");
    let r = knob(ui, &cv, 76.0, 256.0, 28.0, &p.vibrato, c.setter, "Vibrato", theme::ACCENT, false, true);
    c.tip(r, "Vibrato: how much each singer's own vibrato differs in depth (and they all differ in rate). It blooms a moment into each note, as trained singers' does. The voice's own vibrato is kept.");
    let r = knob(ui, &cv, 196.0, 256.0, 28.0, &p.pitch, c.setter, "Pitch", theme::ACCENT, false, true);
    c.tip(r, "Pitch: how far each singer lands from the note (up to about 20 cents, drawn again on every note), plus a slow drift. Higher is a looser, bigger-sounding choir.");
    let r = knob(ui, &cv, 76.0, 366.0, 28.0, &p.timing, c.setter, "Timing", theme::ACCENT, false, true);
    c.tip(r, "Timing: how late each singer comes in (up to 60 ms), drawn again on every phrase. Changes take effect between phrases, so a held note never bends.");
    let r = knob(ui, &cv, 196.0, 366.0, 28.0, &p.timbre, c.setter, "Timbre", theme::GOLD, false, true);
    c.tip(r, "Timbre: how different the singers' voices are. Each one's formants move up or down a little, so they sound like different people rather than copies.");
    let seed = p.stage.read().map(|s| s.seed).unwrap_or(1);
    let r = pill(ui, &cv, 32.0, 422.0, 208.0, 24.0, false, &format!("Re-roll Singers  (choir #{seed})"), theme::GOLD, true);
    if r.clicked() {
        if let Ok(mut s) = p.stage.write() {
            s.seed = reroll(s.seed);
        }
        c.shared.stage_changed();
    }
    c.tip(r, "Re-roll Singers: a new choir. Every singer gets another character (sharp or flat, early or late, vibrato, voice). The choir number is saved with the project.");

    // Output
    titled(ui, &cv, Rect::from_min_size(pos2(16.0, 470.0), vec2(240.0, 154.0)), "OUTPUT");
    let r = knob(ui, &cv, 56.0, 550.0, 24.0, &p.low_cut, c.setter, "Low Cut", theme::INPUT, false, true);
    c.tip(r, "Low Cut: thins the choir below this frequency (the voice is left alone), to keep many voices from muddying the mix. Off at the bottom.");
    let r = knob(ui, &cv, 136.0, 550.0, 24.0, &p.mix, c.setter, "Mix", theme::ACCENT, false, true);
    c.tip(r, "Mix: the voice and the choir. 0 % is the voice alone, 50 % both, 100 % the choir alone (for a choir track of its own).");
    let r = knob(ui, &cv, 216.0, 550.0, 24.0, &p.output, c.setter, "Output", theme::TEXT_DIM, true, true);
    c.tip(r, "Output: the level out.");
}

/// A new seed, different from the last.
fn reroll(seed: u32) -> u32 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7);
    let next = (seed.wrapping_add(t) % 9_999) + 1;
    if next == seed {
        seed % 9_999 + 1
    } else {
        next
    }
}

/// Placement and the room.
fn right_column(ui: &mut Ui, c: &Ctx) {
    let cv = c.cv;
    let p = c.params;
    let stereo = c.stereo();

    titled(ui, &cv, Rect::from_min_size(pos2(744.0, 64.0), vec2(240.0, 176.0)), "PLACEMENT");
    let r = knob(ui, &cv, 804.0, 146.0, 30.0, &p.spread, c.setter, "Stereo Spread", theme::ACCENT, false, stereo);
    c.tip(r, "Stereo Spread: how widely the singers are panned. 0 puts every singer in the center; 100 spreads them across the whole stereo field, as they stand on the stage. Needs a stereo or mono-to-stereo track.");
    let r = knob(ui, &cv, 924.0, 146.0, 30.0, &p.depth, c.setter, "Depth", theme::ACCENT, false, true);
    c.tip(r, "Depth: how far back the stage reaches. Singers further back are quieter, a little later and duller, and more of them is room. 0 puts everyone at the front.");
    let note = if stereo { "Drag singers on the stage to place them." } else { "Mono track: Stereo Spread is off." };
    ui.painter().text(cv.p(864.0, 218.0), Align2::CENTER_CENTER, note, cv.font(10.0), if stereo { theme::TEXT_FAINT } else { theme::GOLD });

    titled(ui, &cv, Rect::from_min_size(pos2(744.0, 252.0), vec2(240.0, 220.0)), "ROOM");
    let room_on = p.room_on.value();
    let r = pill(ui, &cv, 760.0, 280.0, 208.0, 28.0, room_on, if room_on { "Room On" } else { "Room Off: dry placement" }, theme::GOLD, true);
    if r.clicked() {
        set(c.setter, &p.room_on, !room_on);
    }
    c.tip(r, "Room: the singers in one hall (early reflections and a short tail). Turn it off to keep only the dry placement cues (level, delay, air) and use your own reverb.");
    let r = knob(ui, &cv, 804.0, 374.0, 30.0, &p.room, c.setter, "Level", theme::GOLD, false, room_on);
    c.tip(r, "Room Level: how much of the room is heard. Distant singers send relatively more.");
    let r = knob(ui, &cv, 924.0, 374.0, 30.0, &p.room_size, c.setter, "Size", theme::GOLD, false, room_on);
    c.tip(r, "Room Size: from a small rehearsal room to a large hall (later reflections, a longer tail).");
    let painter = ui.painter();
    let text = if room_on { "Reflections and a short tail" } else { "Level, delay and air only" };
    painter.text(cv.p(864.0, 450.0), Align2::CENTER_CENTER, text, cv.font(10.0), theme::TEXT_FAINT);

    // How to work the stage
    titled(ui, &cv, Rect::from_min_size(pos2(744.0, 484.0), vec2(240.0, 140.0)), "THE STAGE");
    let lines = [
        "Drag a singer to move them.",
        "Section mode moves a whole row.",
        "Right-click a singer to change",
        "their section.",
        "Layouts arrange the stage again.",
    ];
    for (i, l) in lines.iter().enumerate() {
        painter.text(cv.p(760.0, 526.0 + i as f32 * 19.0), Align2::LEFT_CENTER, *l, cv.font(10.5), theme::TEXT_DIM);
    }
}

/// A horizontal slider on the canvas, bound to a parameter.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slider<P: Param>(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, w: f32, h: f32, p: &P, setter: &ParamSetter, color: egui::Color32, enabled: bool) -> egui::Response {
    let rect = cv.r(x, y, w, h);
    let response = ui.interact(rect, ui.scope_id().with(("slider", p.name())), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    if enabled {
        drag_param(ui, &response, setter, p, rect.width(), true);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, rect.height() / 2.0, theme::DISPLAY_BG);
    let norm = p.unmodulated_normalized_value();
    let col = if enabled { color } else { theme::TEXT_FAINT };
    let fill = Rect::from_min_max(rect.min, pos2(rect.left() + norm * rect.width(), rect.bottom()));
    painter.rect_filled(fill, rect.height() / 2.0, with_alpha(col, if response.hovered() || response.dragged() { 0.6 } else { 0.4 }));
    painter.text(rect.center(), Align2::CENTER_CENTER, p.to_string(), cv.font(10.0), if enabled { theme::TEXT } else { theme::TEXT_FAINT });
    response
}

/// The sections' level, mute and solo strips.
pub(crate) fn section_strips(ui: &mut Ui, c: &Ctx, x: f32, y: f32, counts: [usize; 3]) {
    let cv = c.cv;
    for (i, sp) in c.params.sections.iter().enumerate() {
        let yy = y + i as f32 * 34.0;
        let painter = ui.painter();
        let heard = c.params.section_gains()[i] > 0.0;
        painter.circle_filled(cv.p(x + 8.0, yy + 12.0), cv.len(5.0), if heard { SECTION_COLORS[i] } else { with_alpha(SECTION_COLORS[i], 0.3) });
        let name_color = if counts[i] == 0 { theme::TEXT_FAINT } else { theme::TEXT };
        painter.text(cv.p(x + 20.0, yy + 12.0), Align2::LEFT_CENTER, SECTION_NAMES[i], cv.font(11.5), name_color);
        painter.text(cv.p(x + 112.0, yy + 12.0), Align2::LEFT_CENTER, format!("{} singers", counts[i]), cv.font(10.0), theme::TEXT_FAINT);
        let r = slider(ui, &cv, x + 180.0, yy + 3.0, 170.0, 18.0, &sp.level, c.setter, SECTION_COLORS[i], true);
        c.tip(r, "Section level: this row's singers up or down.");
        let r = pill(ui, &cv, x + 360.0, yy, 32.0, 24.0, sp.mute.value(), "M", theme::WARN, true);
        if r.clicked() {
            set(c.setter, &sp.mute, !sp.mute.value());
        }
        c.tip(r, "Mute this section.");
        let r = pill(ui, &cv, x + 398.0, yy, 32.0, 24.0, sp.solo.value(), "S", theme::GOLD, true);
        if r.clicked() {
            set(c.setter, &sp.solo, !sp.solo.value());
        }
        c.tip(r, "Solo this section (several can be soloed).");
    }
}
