//! The top bar (undo/redo, presets, sync status, global Time and Pitch, session bypass,
//! settings) and the windows it opens: the preset browser, the settings, the getting-started
//! wizard, and the notices.

use super::*;
use crate::model::Globals;
use crate::presets::{PresetFile, FACTORY};
use crate::session::{write, Status};
use crate::settings::{PlayheadMode, SoloMode, StereoMode};
use egui::{Align, Layout, RichText, UiBuilder};

/// A preset in the browser's order: factory ones first, then the user's.
#[derive(Clone)]
enum PresetRef {
    Factory(usize),
    User(String, std::path::PathBuf),
}

impl PresetRef {
    fn name(&self) -> &str {
        match self {
            PresetRef::Factory(i) => FACTORY[*i].name,
            PresetRef::User(n, _) => n,
        }
    }
}

fn all_presets() -> Vec<PresetRef> {
    (0..FACTORY.len()).map(PresetRef::Factory).chain(crate::presets::user_presets().into_iter().map(|(n, p)| PresetRef::User(n, p))).collect()
}

impl SStackEditor {
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui, rect: Rect, rows: &[Row]) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, STRIP_DARK);
        p.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, Color32::from_black_alpha(200)));
        let cy = rect.center().y;
        p.text(pos2(rect.left() + 14.0, cy - 5.0), Align2::LEFT_CENTER, "S-STACK", font(19.0), TEXT);
        p.text(pos2(rect.left() + 15.0, cy + 12.0), Align2::LEFT_CENTER, crate::SERIES.badge, font(7.5), AMBER);

        // Undo / redo
        let b = |x: f32, w: f32| Rect::from_center_size(pos2(rect.left() + x + w / 2.0, cy), vec2(w, 24.0));
        let can_undo = self.reg.can_undo();
        let can_redo = self.reg.can_redo();
        if glyph_button(ui, b(150.0, 30.0), Glyph::Undo, false, AMBER, "Undo (Ctrl+Z)").clicked() && can_undo {
            self.reg.undo();
        }
        if glyph_button(ui, b(184.0, 30.0), Glyph::Redo, false, AMBER, "Redo (Ctrl+Shift+Z)").clicked() && can_redo {
            self.reg.redo();
        }

        // Presets: name, previous / next, save
        let globals = read(&self.reg.globals).clone();
        let name_rect = b(226.0, 200.0);
        let resp = ui.allocate_rect(name_rect, egui::Sense::click());
        readout(ui.painter(), name_rect, if globals.preset.is_empty() { "No preset" } else { &globals.preset }, if resp.hovered() { AMBER } else { TEXT }, 12.0);
        if tip_if(resp, "Presets").clicked() {
            self.presets_open = !self.presets_open;
        }
        let list = all_presets();
        let current = list.iter().position(|x| x.name() == globals.preset);
        for (dx, step, g) in [(430.0, -1i64, Glyph::Left), (456.0, 1, Glyph::Right)] {
            if glyph_button(ui, b(dx, 24.0), g, false, AMBER, if step < 0 { "Previous preset" } else { "Next preset" }).clicked() && !list.is_empty() {
                let i = current.map_or(0, |c| (c as i64 + step).rem_euclid(list.len() as i64) as usize);
                self.load_preset(&list[i]);
            }
        }
        if button(ui, b(486.0, 46.0), "Save", false, AMBER, "Save the session's layout and settings as a preset").clicked() {
            match list.iter().find(|x| x.name() == globals.preset) {
                Some(PresetRef::User(name, path)) => {
                    let tracks: Vec<TrackState> = rows.iter().map(|r| r.st.clone()).collect();
                    match PresetFile::capture(name, &globals, &tracks).save(path) {
                        Ok(()) => self.say(format!("Saved \"{name}\"")),
                        Err(e) => self.say(format!("Couldn't save: {e}")),
                    }
                }
                _ => self.save_as = Some(if globals.preset.is_empty() { "My Preset".into() } else { format!("{} copy", globals.preset) }),
            }
        }

        // Session controls on the right
        let right = rect.right();
        if glyph_button(ui, Rect::from_center_size(pos2(right - 24.0, cy), vec2(30.0, 26.0)), Glyph::Menu, self.settings_open, AMBER, "Settings").clicked() {
            self.settings_open = !self.settings_open;
        }
        let power = Rect::from_center_size(pos2(right - 62.0, cy), vec2(30.0, 26.0));
        let bypassed = globals.bypass;
        if button(ui, power, "", bypassed, RED, "Bypass the whole session (every track plays unprocessed)").clicked() {
            self.reg.checkpoint();
            self.reg.edit_globals(|g| g.bypass = !g.bypass);
        }
        power_icon(ui.painter(), power.center(), 6.5, if bypassed { Color32::from_rgb(28, 18, 10) } else { LABEL });
        let mut x = right - 104.0;
        for pitch in [true, false] {
            let (on, mut value) = if pitch { (globals.pitch_on, globals.pitch) } else { (globals.time_on, globals.time) };
            let label = if pitch { "PITCH" } else { "TIME" };
            let knob_c = pos2(x, cy);
            let ch = knob(ui, knob_c, 14.0, &mut value, 100.0, on, if pitch { "Global pitch tightness (multiplies every track's and region's)" } else { "Global time tightness (multiplies every track's and region's)" });
            ui.painter().text(knob_c + vec2(0.0, 0.0), Align2::CENTER_CENTER, "", font(9.0), TEXT);
            let btn = Rect::from_center_size(pos2(x - 48.0, cy), vec2(52.0, 22.0));
            if button(ui, btn, label, on, AMBER, if pitch { "Pitch sync on/off for the whole session" } else { "Time sync on/off for the whole session" }).clicked() {
                self.reg.checkpoint();
                self.reg.edit_globals(|g| if pitch { g.pitch_on = !g.pitch_on } else { g.time_on = !g.time_on });
            }
            if ch.started || ch.discrete {
                self.reg.checkpoint();
            }
            if ch.changed {
                self.reg.edit_globals(|g| if pitch { g.pitch = value } else { g.time = value });
            }
            ui.painter().text(knob_c + vec2(0.0, 20.0), Align2::CENTER_CENTER, format!("{value:.0}"), font(8.5), LABEL);
            x -= 120.0;
        }

        // The status display between the presets and the session controls
        let left = rect.left() + 548.0;
        let right_edge = x + 40.0;
        if right_edge - left > 120.0 {
            let status = self.reg.status();
            let srect = Rect::from_center_size(pos2((left + right_edge) / 2.0, cy), vec2((right_edge - left).min(380.0), 30.0));
            let msg = self.message.as_ref().filter(|(_, t)| t.elapsed() < Duration::from_secs(4)).map(|(m, _)| m.clone());
            let (text, color) = match (&msg, &status) {
                (Some(m), _) => (m.clone(), AMBER),
                (None, Status::InSync) => (status.text(), Color32::from_rgb(120, 220, 140)),
                (None, Status::Missing) => (status.text(), RED),
                (None, Status::Syncing(_)) | (None, Status::Capturing) => (status.text(), YELLOW),
                (None, _) => (status.text(), TEXT),
            };
            let resp = ui.allocate_rect(srect, egui::Sense::click());
            let pnt = ui.painter();
            pnt.rect_filled(srect, egui::CornerRadius::same(5), Color32::from_rgb(214, 216, 220));
            pnt.rect_filled(srect.shrink(2.0), egui::CornerRadius::same(4), Color32::from_rgb(14, 15, 17));
            if let (None, Status::Syncing(f)) = (&msg, &status) {
                let bar = Rect::from_min_size(srect.shrink(2.0).min, vec2(srect.shrink(2.0).width() * f.clamp(0.0, 1.0), srect.height() - 4.0));
                pnt.rect_filled(bar, egui::CornerRadius::same(4), alpha(YELLOW, 0.18));
            }
            pnt.text(srect.center(), Align2::CENTER_CENTER, text, font(12.5), color);
            if resp.clicked() && status == Status::Missing {
                self.wizard = Some(9);
            }
        }
    }

    fn load_preset(&mut self, preset: &PresetRef) {
        match preset {
            PresetRef::Factory(i) => self.apply(|g, t| FACTORY[*i].apply(g, t)),
            PresetRef::User(name, path) => match PresetFile::load(path) {
                Ok(file) => {
                    if file.tracks.len() != self.reg.tracks().len() {
                        self.say(format!("\"{name}\" was saved with {} tracks; applied to the first ones in order", file.tracks.len()));
                    }
                    self.apply(|g, t| file.apply(g, t));
                }
                Err(e) => self.say(format!("Couldn't load \"{name}\": {e}")),
            },
        }
    }

    /// Applies a change to the global settings and every track (in view order), as one undo
    /// step.
    fn apply(&mut self, f: impl FnOnce(&mut Globals, &mut [TrackState])) {
        self.reg.checkpoint();
        let slots = self.reg.tracks();
        let mut states: Vec<TrackState> = slots.iter().map(|s| read(&s.state).clone()).collect();
        let mut g = read(&self.reg.globals).clone();
        f(&mut g, &mut states);
        for (s, st) in slots.iter().zip(states) {
            *write(&s.state) = st;
        }
        self.reg.edit_globals(|x| *x = g);
    }

    pub(super) fn windows(&mut self, ui: &mut egui::Ui, rows: &[Row]) {
        let ctx = ui.ctx().clone();
        if self.presets_open {
            self.preset_browser(&ctx, rows);
        }
        if let Some(name) = self.save_as.clone() {
            self.save_as_window(&ctx, name, rows);
        }
        if self.settings_open {
            self.settings_window(&ctx);
        }
        if let Some(page) = self.wizard {
            self.wizard_window(&ctx, page);
        }
    }

    fn preset_browser(&mut self, ctx: &egui::Context, rows: &[Row]) {
        let mut open = true;
        let current = read(&self.reg.globals).preset.clone();
        let mut chosen = None;
        let mut delete = None;
        egui::Window::new("Presets").open(&mut open).fixed_pos(pos2(226.0, TOP + 4.0)).collapsible(false).resizable(false).default_width(300.0).show(ctx, |ui| {
            ui.label(RichText::new("FACTORY").color(AMBER).small());
            for (i, f) in FACTORY.iter().enumerate() {
                if ui.selectable_label(current == f.name, f.name).on_hover_text(f.description).clicked() {
                    chosen = Some(PresetRef::Factory(i));
                }
            }
            ui.separator();
            ui.label(RichText::new("USER").color(AMBER).small());
            let user = crate::presets::user_presets();
            if user.is_empty() {
                ui.label(RichText::new("No user presets yet: use Save.").color(DIM));
            }
            for (n, path) in user {
                ui.horizontal(|ui| {
                    if ui.selectable_label(current == n, &n).clicked() {
                        chosen = Some(PresetRef::User(n.clone(), path.clone()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Delete").clicked() {
                            delete = Some(path.clone());
                        }
                    });
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Save As...").clicked() {
                    self.save_as = Some(if current.is_empty() { "My Preset".into() } else { current.clone() });
                }
                if ui.button("Open Folder").clicked() {
                    if let Some(d) = crate::settings::presets_dir() {
                        let _ = std::fs::create_dir_all(&d);
                        craft_gui::presets::open_folder(&d);
                    }
                }
            });
            ui.label(RichText::new("User presets store the track layout, regions, markers and selections; factory presets set the sound only.").color(DIM).small());
        });
        let _ = rows;
        if let Some(path) = delete {
            let _ = std::fs::remove_file(path);
        }
        if let Some(p) = chosen {
            self.load_preset(&p);
        }
        if !open {
            self.presets_open = false;
        }
    }

    fn save_as_window(&mut self, ctx: &egui::Context, mut name: String, rows: &[Row]) {
        let mut done = false;
        let mut cancel = false;
        egui::Window::new("Save Preset").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.label("Preset name:");
            let r = ui.text_edit_singleline(&mut name);
            r.request_focus();
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                done = true;
            }
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    done = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if cancel {
            self.save_as = None;
            return;
        }
        if done {
            let name = name.trim().to_owned();
            if let Some(path) = crate::presets::file_for(&name) {
                let globals = Globals { preset: name.clone(), ..read(&self.reg.globals).clone() };
                let tracks: Vec<TrackState> = rows.iter().map(|r| r.st.clone()).collect();
                match PresetFile::capture(&name, &globals, &tracks).save(&path) {
                    Ok(()) => {
                        self.reg.edit_globals(|g| g.preset = name.clone());
                        self.say(format!("Saved \"{name}\""));
                    }
                    Err(e) => self.say(format!("Couldn't save: {e}")),
                }
            }
            self.save_as = None;
        } else {
            self.save_as = Some(name);
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let before = read(&self.reg.settings).clone();
        let mut s = before.clone();
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Window::new("Settings").open(&mut open).fixed_pos(pos2(screen.right() - 390.0, TOP + 4.0)).collapsible(false).resizable(false).default_width(370.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(screen.height() - TOP - 60.0).show(ui, |ui| {
                egui::Grid::new("settings").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    ui.label("Playhead");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut s.playhead, PlayheadMode::Page, "Page").on_hover_text("The view turns a page when the playhead reaches its right edge");
                        ui.radio_value(&mut s.playhead, PlayheadMode::NoScrolling, "No Scrolling").on_hover_text("The view stays put");
                    });
                    ui.end_row();
                    ui.label("DeNoise for new REFs");
                    ui.horizontal(|ui| {
                        for d in [crate::model::Denoise::Auto, crate::model::Denoise::On, crate::model::Denoise::Off] {
                            ui.radio_value(&mut s.denoise, d, d.label());
                        }
                    });
                    ui.end_row();
                    ui.label("Stereo tracks");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut s.stereo, StereoMode::Average, "Average (L+R)/2");
                        ui.radio_value(&mut s.stereo, StereoMode::Left, "Left");
                        ui.radio_value(&mut s.stereo, StereoMode::Right, "Right");
                    });
                    ui.end_row();
                    ui.label("Solo");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut s.solo, SoloMode::Latch, "Latch");
                        ui.radio_value(&mut s.solo, SoloMode::Exclusive, "Exclusive");
                    });
                    ui.end_row();
                    ui.label("Tooltips");
                    ui.checkbox(&mut s.tooltips, "Show");
                    ui.end_row();
                    ui.label("Overlapping selections");
                    ui.checkbox(&mut s.overlap_warning, "Tell me when selections are merged");
                    ui.end_row();
                    ui.label("Error notifications");
                    ui.horizontal(|ui| {
                        ui.label(if s.hidden_errors.is_empty() { "All shown" } else { "Some hidden" });
                        if ui.add_enabled(!s.hidden_errors.is_empty(), egui::Button::new("Show all")).clicked() {
                            s.hidden_errors.clear();
                        }
                    });
                    ui.end_row();
                });
                ui.separator();
                ui.label(RichText::new("CAPTURED AUDIO").color(AMBER).small());
                if let Some(d) = crate::settings::captures_dir() {
                    ui.label(RichText::new(d.display().to_string()).color(DIM).small());
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Export Session Audio...").on_hover_text("Copies this session's captured audio to a folder (send it along with the project)").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().set_title("Export captured audio to").pick_folder() {
                            match crate::engine::export_captures(&self.reg, &dir) {
                                Ok(n) => self.say(format!("Exported {n} captures")),
                                Err(e) => self.say(format!("Export failed: {e}")),
                            }
                        }
                    }
                    if ui.button("Import...").on_hover_text("Brings in captured audio this session is missing, from an exported folder").clicked() {
                        self.import();
                    }
                    if ui.button("Clear Unused...").on_hover_text("Deletes captured audio no open track uses (older sessions will need capturing again)").clicked() {
                        let ok = rfd::MessageDialog::new()
                            .set_title("Clear captured audio")
                            .set_description("Delete all captured audio that no track in this session uses? Older sessions that used it will need to capture their tracks again.")
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show();
                        if ok == rfd::MessageDialogResult::Yes {
                            let n = crate::engine::clear_captures(&self.reg);
                            self.say(format!("Deleted {n} unused captures"));
                        }
                    }
                });
                ui.separator();
                ui.label(RichText::new("KEYBOARD SHORTCUTS").color(AMBER).small());
                egui::Grid::new("keys").num_columns(2).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
                    for (a, sc) in s.shortcuts.clone() {
                        ui.label(a.label());
                        let text = if self.rebinding == Some(a) { "press a key...".to_owned() } else { sc.text() };
                        if ui.button(text).on_hover_text("Click, then press the new key").clicked() {
                            self.rebinding = Some(a);
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Default Shortcuts").clicked() {
                        s.reset_shortcuts();
                    }
                    ui.label(RichText::new("Also: Delete, Ctrl+Z, Ctrl+Shift+Z").color(DIM).small());
                });
                ui.separator();
                if ui.button("Show the Getting Started Guide").clicked() {
                    self.wizard = Some(0);
                }
            });
        });
        // Rebinding writes the settings itself; don't overwrite it with the old copy
        if self.rebinding.is_none() && s != before {
            *write(&self.reg.settings) = s;
            self.reg.save_settings();
            self.reg.touch();
        }
        if !open {
            self.settings_open = false;
            self.rebinding = None;
        }
    }

    fn import(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Import captured audio from").pick_folder() {
            match crate::engine::import_captures(&self.reg, &dir) {
                Ok(0) => self.say("No captures for this session in that folder"),
                Ok(n) => self.say(format!("Imported {n} captures")),
                Err(e) => self.say(format!("Import failed: {e}")),
            }
        }
    }

    fn wizard_window(&mut self, ctx: &egui::Context, page: usize) {
        const PAGES: [(&str, &str); 3] = [
            (
                "1. One S-Stack per track",
                "Put S-Stack on every vocal track you want to sync, and on the tracks they should follow. All instances share one session: any S-Stack window shows and edits every track (up to 16).",
            ),
            (
                "2. Capture",
                "Capture is on for new tracks (the red dot). Play the song, or the part with the vocals, once: S-Stack records each track into the session. Freezing or bouncing the tracks captures faster than real time. Captured audio is kept in Documents/Breakers Audio/S-Stack/Captures.",
            ),
            (
                "3. Pick the reference",
                "Click a track's group tab (left of its name) and make the main vocal REF 1: every sync track that follows nothing syncs to it. Harmonies and backing parts can have their own references (REF 2 to 4). Play: the sync tracks now play in time and in tune with their reference. Adjust Time (T) and Pitch (P) to taste.",
            ),
        ];
        let mut close = false;
        let mut next = page;
        egui::Window::new(if page == 9 { "Missing Audio" } else { "Getting Started" }).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).default_width(440.0).show(ctx, |ui| {
            if page == 9 {
                ui.label("Some tracks' captured audio wasn't found (it was cleared, or the project came from another computer).");
                ui.add_space(6.0);
                ui.label("Either play those tracks with Capture on to capture them again, or import the captured audio that was exported with the project.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Import Captured Audio...").clicked() {
                        self.import();
                        close = true;
                    }
                    if ui.button("Capture Again").on_hover_text("Turns Capture on for every track: then play the song").clicked() {
                        self.apply(|_, t| t.iter_mut().for_each(|t| t.capture = true));
                        close = true;
                    }
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
                return;
            }
            let (title, text) = PAGES[page.min(PAGES.len() - 1)];
            ui.label(RichText::new(title).color(AMBER).size(15.0));
            ui.add_space(6.0);
            ui.label(text);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(page > 0, egui::Button::new("Back")).clicked() {
                    next = page - 1;
                }
                if page + 1 < PAGES.len() {
                    if ui.button("Next").clicked() {
                        next = page + 1;
                    }
                } else if ui.button("Done").clicked() {
                    close = true;
                }
                let mut dont = read(&self.reg.settings).wizard_done;
                if ui.checkbox(&mut dont, "Don't show again").changed() {
                    write(&self.reg.settings).wizard_done = dont;
                    self.reg.save_settings();
                }
            });
        });
        self.wizard = if close { None } else { Some(next) };
    }

    pub(super) fn notices(&mut self, ui: &mut egui::Ui, lanes: Rect) {
        let notices = lock(&self.reg.notices).clone();
        let mut y = lanes.bottom() - 10.0;
        for (i, n) in notices.iter().enumerate().rev() {
            let id = egui::Id::unique(("notice", i));
            let w = 340.0;
            let galley = ui.painter().layout(n.text.clone(), font(12.0), TEXT, w - 24.0);
            let h = galley.size().y + 40.0;
            let rect = Rect::from_min_size(pos2(lanes.right() - w - 10.0, y - h), vec2(w, h));
            y -= h + 8.0;
            let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id));
            let p = ui.painter().clone();
            p.rect_filled(rect, egui::CornerRadius::same(6), Color32::from_rgb(40, 34, 30));
            p.rect_stroke(rect, egui::CornerRadius::same(6), egui::Stroke::new(1.0, AMBER), egui::StrokeKind::Inside);
            p.galley(rect.min + vec2(12.0, 10.0), galley, TEXT);
            let close = Rect::from_min_size(pos2(rect.right() - 30.0, rect.bottom() - 26.0), vec2(22.0, 20.0));
            let hide = Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 26.0), vec2(120.0, 20.0));
            if glyph_button(&mut ui, close, Glyph::Close, false, AMBER, "Close").clicked() {
                lock(&self.reg.notices).retain(|x| x != n);
            }
            if button(&mut ui, hide, "Don't show again", false, AMBER, "Hide this kind of message (Settings brings them back)").clicked() {
                write(&self.reg.settings).hidden_errors.push(n.key.to_owned());
                self.reg.save_settings();
                lock(&self.reg.notices).retain(|x| x.key != n.key);
            }
        }
    }

    /// The row above the track controls: the track list button, sort by reference, capture all,
    /// grid resolution.
    pub(super) fn header_row(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, STRIP);
        let cy = rect.center().y;
        let globals = read(&self.reg.globals).clone();
        let mut x = rect.left() + 8.0;
        let r = |x: f32, w: f32| Rect::from_min_size(pos2(x, cy - 10.0), vec2(w, 20.0));
        if glyph_button(ui, r(x, 26.0), Glyph::Menu, globals.list_open, AMBER, "Show/hide the track list").clicked() {
            self.reg.edit_globals(|g| g.list_open = !g.list_open);
        }
        x += 32.0;
        if button(ui, r(x, 38.0), "REF", false, AMBER, "Sort the tracks into reference groups: each REF with its sync tracks below it").clicked() {
            self.sort_by_groups();
        }
        x += 44.0;
        let rows = self.reg.tracks();
        let all_on = !rows.is_empty() && rows.iter().all(|s| read(&s.state).capture);
        let rec = r(x, 46.0);
        if button(ui, rec, "  ALL", all_on, RED, "Capture on/off for every track").clicked() {
            self.apply(|_, t| t.iter_mut().for_each(|t| t.capture = !all_on));
        }
        ui.painter().circle_filled(pos2(rec.left() + 10.0, cy), 4.0, if all_on { Color32::from_rgb(28, 18, 10) } else { RED });
        x += 52.0;
        let grid = r(x, 56.0);
        if button(ui, grid, crate::model::GRIDS[globals.grid.min(crate::model::GRIDS.len() - 1)].0, false, AMBER, "Timeline grid").clicked() {
            self.popup = Some(Popup::Grid(grid.left_bottom()));
        }
    }

    fn sort_by_groups(&mut self) {
        self.apply(|_, tracks| {
            let mut keyed: Vec<(u8, u8, u32, usize)> = tracks.iter().enumerate().map(|(i, t)| (if t.group == 0 { 9 } else { t.group }, if t.is_ref() { 0 } else { 1 }, t.order, i)).collect();
            keyed.sort();
            for (n, (_, _, _, i)) in keyed.into_iter().enumerate() {
                tracks[i].order = n as u32;
            }
        });
    }
}
