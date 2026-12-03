//! The G-DrumTrigger window. Every instance's window shows the whole session: the channel tabs
//! along the top pick which drum track is being edited (the dot marks this track's own).
//!
//! - Left: the browser (built-in drums, presets, the sample library).
//! - Top row: Input with its meters (blue: the input, red: after suppression), the wave
//!   display, and Mix / Output with MIDI Capture.
//! - Middle row: triggering (Detail, Sensitivity, ReTrigger, the detection filters, latency),
//!   Leakage Suppression (amount, the bleed sources: other channels and the side chain) and the
//!   gate.
//! - Bottom: the eight slots, as a mixer or as curves, or the two pre-hit layers.
//!
//! Input, Mix, Output and Bypass are host parameters of each instance, so they can only be
//! changed in that track's own window; everything else can be edited from any window.

mod browser;
mod display;
mod kits_page;
mod prehit;
mod slots;
mod widgets;

use crate::model::{Channel, Source, ALIGN_MAX_MS, LATENCY_NAMES, SLOTS};
use crate::params::GDrumTriggerParams;
use crate::session::{lock, read, write, Member, Registry, SlotStatus};
use breakers_dsp::trigger::LATENCY_MS;
use breakers_kit::panel::keep_aspect;
use breakers_kit::Panel;
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp, RepaintNotifier};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use widgets::*;

const DESIGN: Vec2 = vec2(1040.0, 700.0);

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, 0.0)
}

pub fn create(params: Arc<GDrumTriggerParams>, reg: Arc<Registry>, member: Arc<Member>, state: Arc<EguiEditorState>) -> Option<EguiEditor<GDrumTriggerEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let selected = member.uid.load(Ordering::Relaxed);
    create_egui_editor(
        state,
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_tile("G-DrumTrigger").with_resize_hint(hint),
        GDrumTriggerEditor {
            params,
            reg,
            own: member,
            gui: None,
            selected,
            slot: 0,
            pre_sel: 0,
            bottom: slots::View::default(),
            view: display::View::default(),
            browser: browser::Browser::new(),
            overlay: None,
            message: None,
            meters: [-90.0; 3],
            last: Instant::now(),
            last_hits: 0,
            hit_light: 0.0,
            late_until: None,
            started: Instant::now(),
            report: None,
            pad_flash: None,
            kit_remove: None,
            kits_note: None,
            kits_finished: crate::kits::manager().finished.load(Ordering::Acquire),
        },
    )
}

#[derive(Clone, PartialEq)]
enum Overlay {
    Settings,
    Kits,
    /// The preset name being typed.
    Presets(String),
    Collect(CollectForm),
    Rename(u64, String),
}

#[derive(Clone, PartialEq)]
struct CollectForm {
    dest: String,
    all: bool,
    switch: bool,
    builtins: bool,
}

pub struct GDrumTriggerEditor {
    params: Arc<GDrumTriggerParams>,
    reg: Arc<Registry>,
    own: Arc<Member>,
    gui: Option<GuiContext>,
    /// The channel being edited (uid).
    selected: u64,
    /// The selected slot (where the browser's double-click loads).
    slot: usize,
    /// The selected pre-hit layer (where the browser's double-click loads in the PRE-HIT view).
    pre_sel: usize,
    /// What the slot panel shows.
    bottom: slots::View,
    view: display::View,
    browser: browser::Browser,
    overlay: Option<Overlay>,
    message: Option<(String, Instant)>,
    /// Held meter levels (dB): input, suppressed, output.
    meters: [f32; 3],
    last: Instant,
    last_hits: u64,
    hit_light: f32,
    late_until: Option<Instant>,
    started: Instant,
    /// The last Collect Samples result: a summary and its problems.
    report: Option<(String, Vec<String>, PathBuf)>,
    /// The test pad's last hit: where on the pad (0..1) and when.
    pad_flash: Option<(f32, Instant)>,
    /// The Get Kits page asks before removing this kit.
    kit_remove: Option<&'static str>,
    /// A note about the kits folder just chosen.
    kits_note: Option<String>,
    /// Finished kit installs already seen (the browser refreshes after one).
    kits_finished: u64,
}

/// Note names with middle C (60) as C3.
pub fn note_name(n: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{} ({n})", NAMES[n as usize % 12], n as i32 / 12 - 2)
}

impl NiceEguiApp for GDrumTriggerEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        craft_gui::theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        // The first time, point people at the free kits
        if !read(&self.reg.settings).kits_seen && !cfg!(debug_assertions) {
            self.overlay = Some(Overlay::Kits);
        }
        // Debug builds only: `FP_SHOT` opens a view for screenshots
        if cfg!(debug_assertions) {
            match std::env::var("FP_SHOT").as_deref() {
                Ok("curves") => self.bottom = slots::View::Curves,
                Ok("prehit") => self.bottom = slots::View::PreHit,
                Ok("settings") => self.overlay = Some(Overlay::Settings),
                Ok("kits") => self.overlay = Some(Overlay::Kits),
                Ok("browser") => self.browser.open_demo(),
                Ok("presets") => self.overlay = Some(Overlay::Presets("Snare".into())),
                Ok("collect") => self.overlay = Some(Overlay::Collect(CollectForm { dest: "D:\\Projects\\My Song".into(), all: true, switch: true, builtins: false })),
                _ => {}
            }
        }
        Ok(())
    }

    fn track_info_changed(&mut self, info: TrackInfo) {
        let name = info.name().to_owned();
        *lock(&self.own.host_name) = Some(name.clone());
        // A channel still called by its default name takes the track's name
        let default = read(&self.own.state).name.starts_with("Drum ");
        if default && !name.trim().is_empty() {
            self.reg.edit(&self.own, |c| {
                c.name = name.clone();
                if !c.midi_out {
                    c.midi_out_note = crate::model::default_note(&name);
                    c.midi_in_note = c.midi_out_note;
                }
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.1);
        self.last = now;
        self.poll_collect();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, BG);
        let p = Panel::fit(full, DESIGN);
        keep_aspect(ui, DESIGN, 0.0);
        ui.ctx().data_mut(|d| d.insert_temp(nice_plug_egui::accept_file_drops_id(), true));

        let member = self.reg.member(self.selected).unwrap_or_else(|| {
            self.selected = self.own.uid.load(Ordering::Relaxed);
            self.own.clone()
        });
        let own = Arc::ptr_eq(&member, &self.own);
        let mut c = member.channel();
        let before = c.clone();
        let mut ch = Change::default();
        let mut merge = |k: Change| {
            ch.started |= k.started;
            ch.changed |= k.changed;
            ch.discrete |= k.discrete;
        };
        self.update_meters(&member, dt);

        self.top_bar(ui, &p);
        // Browser
        {
            let painter = ui.painter().clone();
            section(&painter, &p, 8.0, 52.0, 228.0, 394.0, "BROWSER");
            let settings = read(&self.reg.settings).clone();
            if button(ui, p.rect(118.0, 56.0, 62.0, 14.0), if settings.audition { "AUDITION ON" } else { "AUDITION" }, settings.audition, TEAL, p.len(7.5), "Audition: a single click plays a sound").clicked() {
                write(&self.reg.settings).audition = !settings.audition;
                self.reg.save_settings();
            }
            if button(ui, p.rect(184.0, 56.0, 46.0, 14.0), "REFRESH", false, TEAL, p.len(7.5), "Read the library folder again (after adding files)").clicked() {
                self.browser.refresh();
            }
            let lib = settings.library_dir();
            let kits_dir = settings.separate_kits_dir();
            let actions = self.browser.show(ui, &p, p.rect(14.0, 74.0, 216.0, 338.0), lib.as_deref(), kits_dir.as_deref(), settings.double_click_load, settings.audition);
            let lib_text = lib.as_ref().map(|l| l.to_string_lossy().into_owned()).unwrap_or_else(|| "(no library folder)".into());
            let r = p.rect(14.0, 416.0, 150.0, 22.0);
            painter.with_clip_rect(r).text(r.left_center(), Align2::LEFT_CENTER, &lib_text, p.font(8.0), DIM);
            ui.interact(r, ui.scope_id().with("libpath"), Sense::hover()).on_hover_text(&lib_text);
            if button(ui, p.rect(168.0, 418.0, 62.0, 18.0), "GET KITS", false, TEAL, p.len(8.5), "Install free drum kits with one click").clicked() {
                self.overlay = Some(Overlay::Kits);
            }
            for a in actions {
                match a {
                    browser::Action::Load(s) if self.bottom == slots::View::PreHit => self.load_pre(&member, self.pre_sel, s),
                    browser::Action::Load(s) => self.load(&member, self.slot, s),
                    browser::Action::Audition(s) => self.reg.audition(&self.own, s),
                    browser::Action::Factory(i) => {
                        if let Some((name, _, preset)) = crate::presets::factory().into_iter().nth(i) {
                            self.reg.checkpoint();
                            self.reg.edit(&member, |x| crate::presets::apply(x, &preset));
                            self.say(format!("Preset {name} on {}", member.display_name()));
                        }
                        return;
                    }
                    browser::Action::UserPreset(path) => {
                        self.open_preset(&member, &path);
                        return;
                    }
                }
            }
        }

        self.input_section(ui, &p, &member, own, &gui);
        {
            let painter = ui.painter().clone();
            section(&painter, &p, 312.0, 52.0, 556.0, 198.0, "");
        }
        let mut detail = c.detail;
        let k = display::show(ui, &p, p.rect(316.0, 56.0, 548.0, 190.0), &member, &c, &mut self.view, &mut detail);
        if k.changed {
            c.detail = detail;
        }
        merge(k);
        self.output_section(ui, &p, &member, own, &gui);
        merge(self.trigger_section(ui, &p, &member, &mut c));
        merge(self.suppression_section(ui, &p, &member, &mut c));
        merge(self.gate_section(ui, &p, &mut c));

        // Files from the system
        let (hovered, dropped, pointer) = ui.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<PathBuf>>(), i.pointer.hover_pos()));
        let pre_view = self.bottom == slots::View::PreHit;
        let strip_at = |q: egui::Pos2| -> Option<usize> {
            let d = (q - p.rect.min) / p.scale;
            if pre_view {
                return prehit::layer_at(d.x, d.y);
            }
            (d.y >= slots::TOP + 24.0 && d.y <= 692.0 && d.x >= 8.0).then(|| (((d.x - 8.0) / 128.0) as usize).min(SLOTS - 1))
        };

        merge(slots::header(ui, &p, &mut c, &member, &mut self.bottom));
        self.test_pad(ui, &p, &member, &c);
        let blink = (self.started.elapsed().as_millis() / 400) % 2 == 0;
        let mut actions = Vec::new();
        let file_hover = if hovered { pointer } else { None };
        if self.bottom == slots::View::PreHit {
            merge(prehit::layers(ui, &p, &mut c, &member, self.pre_sel, blink, file_hover, &mut actions));
        } else {
            merge(slots::strips(ui, &p, &mut c, &member, self.slot, self.bottom == slots::View::Curves, blink, file_hover, &mut actions));
        }

        // Commit the channel's changes (one undo step per gesture)
        if ch.changed && c != before {
            if ch.started || ch.discrete {
                self.reg.checkpoint();
            }
            self.reg.edit(&member, |x| *x = c.clone());
        }
        if !dropped.is_empty() {
            match (slots::dropped_source(&dropped), pre_view) {
                (Some(s), true) => {
                    let at = pointer.and_then(strip_at).unwrap_or(self.pre_sel);
                    self.load_pre(&member, at, s);
                }
                (Some(s), false) => {
                    let at = pointer.and_then(strip_at).unwrap_or(self.slot);
                    self.load(&member, at, s);
                }
                (None, _) => self.say("Drop WAV files or a folder of samples on a slot"),
            }
        }
        for a in actions {
            match a {
                slots::Action::Select(i) => self.slot = i,
                slots::Action::SelectPre(k) => self.pre_sel = k,
                slots::Action::LoadPre(k, s) => self.load_pre(&member, k, s),
                slots::Action::PickPreFile(k) => {
                    let mut d = rfd::FileDialog::new().set_title("Load a WAV file as a pre-hit").add_filter("WAV", &["wav", "WAV"]);
                    if let Some(lib) = read(&self.reg.settings).library_dir() {
                        d = d.set_directory(lib);
                    }
                    if let Some(file) = d.pick_file() {
                        self.load_pre(&member, k, Source::Files { paths: vec![file.to_string_lossy().into_owned()] });
                    }
                }
                slots::Action::Load(i, s) => self.load(&member, i, s),
                slots::Action::PickFiles(i) => {
                    let mut d = rfd::FileDialog::new().set_title("Load WAV files (one-shots; several become velocity layers)").add_filter("WAV", &["wav", "WAV"]);
                    if let Some(lib) = read(&self.reg.settings).library_dir() {
                        d = d.set_directory(lib);
                    }
                    if let Some(files) = d.pick_files() {
                        if let Some(s) = slots::dropped_source(&files) {
                            self.load(&member, i, s);
                        }
                    }
                }
                slots::Action::PickFolder(i) => {
                    let mut d = rfd::FileDialog::new().set_title("Load a folder of drum samples as an instrument");
                    if let Some(lib) = read(&self.reg.settings).library_dir() {
                        d = d.set_directory(lib);
                    }
                    if let Some(dir) = d.pick_folder() {
                        self.load(&member, i, Source::Folder { path: dir.to_string_lossy().into_owned() });
                    }
                }
            }
        }

        // Dragged from the browser: its name follows the pointer
        if let (Some(payload), Some(q)) = (egui::DragAndDrop::payload::<browser::Dragged>(ui.ctx()), pointer) {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::NULL.with("dt_drag")));
            let text = payload.0.name();
            let g = painter.layout_no_wrap(text, FontId::proportional(p.len(10.0)), TEXT);
            let r = Rect::from_min_size(q + vec2(12.0, 6.0), g.size() + vec2(10.0, 4.0));
            painter.rect_filled(r, CornerRadius::same(3), alpha(TEAL_DEEP, 0.95));
            painter.galley(r.min + vec2(5.0, 2.0), g, TEXT);
        }

        self.overlays(ui, &p, &member);
        self.keys(ui);
        // The message line
        if let Some((m, t)) = &self.message {
            if t.elapsed() < Duration::from_secs(4) {
                let r = p.rect(316.0, 228.0, 548.0, 18.0);
                ui.painter().rect_filled(r, CornerRadius::same(3), alpha(TEAL_DEEP, 0.9));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, m, p.font(9.5), TEXT);
            } else {
                self.message = None;
            }
        }
        // Drag to resize; double-click for the default size
        nice_plug_egui::resizable_window::corner(ui, "g_drumtrigger", DESIGN * 0.6);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

impl GDrumTriggerEditor {
    /// The TEST HIT pad in the slots' header: a click plays all the channel's slots as one hit,
    /// softer on the left and harder on the right (so the velocity curves and ranges apply).
    fn test_pad(&mut self, ui: &mut egui::Ui, p: &Panel, member: &Arc<Member>, c: &Channel) {
        let painter = ui.painter().clone();
        let y = slots::TOP + 4.0;
        p.text(&painter, 590.0, y + 8.0, Align2::RIGHT_CENTER, "TEST HIT", p.font(8.5), LABEL);
        let r = p.rect(596.0, y, 236.0, 16.0);
        let usable = !c.listen_only;
        let resp = ui.interact(r, ui.scope_id().with("test_pad"), if usable { Sense::click() } else { Sense::hover() });
        let frac_at = |x: f32| ((x - r.left()) / r.width()).clamp(0.0, 1.0);
        // 0..1 across the pad to velocity 1..127
        let velocity = |f: f32| (1.0 + f * 126.0).round() / 127.0;

        // A soft-to-hard ramp
        let steps = 48;
        let (lo, hi) = (alpha(TEAL_DEEP, 0.55), alpha(ORANGE, 0.85));
        let mix = |a: Color32, b: Color32, t: f32| {
            let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
        };
        let clip = painter.with_clip_rect(r);
        for k in 0..steps {
            let t = k as f32 / (steps - 1) as f32;
            let x0 = r.left() + r.width() * k as f32 / steps as f32;
            let x1 = r.left() + r.width() * (k + 1) as f32 / steps as f32 + 1.0;
            let col = if usable { mix(lo, hi, t) } else { alpha(DIM, 0.25) };
            clip.rect_filled(Rect::from_min_max(egui::pos2(x0, r.top()), egui::pos2(x1, r.bottom())), 0.0, col);
        }
        // The last hit flashes where it was played
        if let Some((f, t)) = self.pad_flash {
            let age = t.elapsed().as_secs_f32();
            if age < 0.35 {
                let x = r.left() + f * r.width();
                let a = 1.0 - age / 0.35;
                clip.rect_filled(Rect::from_center_size(egui::pos2(x, r.center().y), vec2(p.len(14.0), r.height())), 0.0, alpha(Color32::WHITE, 0.45 * a));
            } else {
                self.pad_flash = None;
            }
        }
        let hover = resp.hover_pos().filter(|_| usable);
        if let Some(q) = hover {
            painter.line_segment([egui::pos2(q.x, r.top()), egui::pos2(q.x, r.bottom())], Stroke::new(p.len(1.0), TEXT));
        }
        let label = match hover {
            Some(q) => format!("velocity {}", (velocity(frac_at(q.x)) * 127.0).round() as u8),
            None if usable => "soft  . . .  click to hit  . . .  hard".to_owned(),
            None => "off (Listen Only)".to_owned(),
        };
        painter.text(r.center() + vec2(p.len(0.8), p.len(0.8)), Align2::CENTER_CENTER, &label, p.font(8.0), alpha(Color32::BLACK, 0.7));
        painter.text(r.center(), Align2::CENTER_CENTER, &label, p.font(8.0), TEXT);
        painter.rect_stroke(r, CornerRadius::same(2), Stroke::new(p.len(1.0), alpha(TEAL, 0.6)), egui::StrokeKind::Inside);

        let tip = if usable {
            "Plays all this channel's slots as one hit, without any audio playing: softer on the left, harder on the right. Velocity curves, ranges and round robins apply; the output follows Mix, Output and Bypass."
        } else {
            "A Listen Only channel plays no samples"
        };
        let resp = resp.on_hover_text(tip);
        if resp.clicked() {
            if let Some(q) = resp.interact_pointer_pos() {
                let f = frac_at(q.x);
                member.pad_hit(velocity(f));
                self.pad_flash = Some((f, Instant::now()));
                if c.slots.iter().all(|s| s.source.is_empty()) && c.prehit.layers.iter().all(|l| l.source.is_empty()) {
                    self.say("The slots are empty: load a sound first");
                }
            }
        }
    }

    fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }

    /// Loads a sound into a slot (an undo step).
    fn load(&mut self, member: &Arc<Member>, slot: usize, source: Source) {
        let name = source.name();
        self.reg.checkpoint();
        self.reg.edit(member, |c| {
            c.slots[slot].source = source.clone();
            c.slots[slot].articulation.clear();
        });
        self.slot = slot;
        self.say(format!("Slot {}: {name}", slot + 1));
    }

    /// Loads a sound into a pre-hit layer (an undo step).
    fn load_pre(&mut self, member: &Arc<Member>, layer: usize, source: Source) {
        let name = source.name();
        self.reg.checkpoint();
        self.reg.edit(member, |c| c.prehit.layers[layer].source = source.clone());
        self.pre_sel = layer;
        self.say(format!("Pre-hit {}: {name}", layer + 1));
    }

    fn update_meters(&mut self, member: &Member, dt: f32) {
        let fall = 30.0 * dt;
        let vals = [member.in_peak.swap(0.0, Ordering::Relaxed), member.sup_peak.swap(0.0, Ordering::Relaxed), member.out_peak.swap(0.0, Ordering::Relaxed)];
        for (m, v) in self.meters.iter_mut().zip(vals) {
            let db = breakers_dsp::trigger::db(v);
            *m = db.max(*m - fall);
        }
        let hits = member.hits.load(Ordering::Relaxed);
        if hits != self.last_hits {
            self.last_hits = hits;
            self.hit_light = 1.0;
        } else {
            self.hit_light = (self.hit_light - dt * 4.0).max(0.0);
        }
        if member.late_reference.swap(false, Ordering::Relaxed) {
            self.late_until = Some(Instant::now() + Duration::from_secs(2));
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, p: &Panel) {
        let painter = ui.painter().clone();
        let bar = p.rect(0.0, 0.0, 1040.0, 44.0);
        painter.rect_filled(bar, 0.0, Color32::from_rgb(24, 27, 31));
        painter.line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, Color32::from_black_alpha(200)));
        p.text(&painter, 14.0, 17.0, Align2::LEFT_CENTER, "G-DRUMTRIGGER", p.font(17.0), TEAL);
        p.text(&painter, 15.0, 34.0, Align2::LEFT_CENTER, "DRUM REPLACEMENT & REINFORCEMENT", p.font(7.0), LABEL);
        p.series_badge(&painter, 236.0, 22.0, &crate::SERIES, 7.0, alpha(TEAL, 0.8));

        // Channel tabs
        let chans = self.reg.channels();
        let left = 316.0;
        let right = 726.0;
        let tw = ((right - left) / chans.len().max(1) as f32).min(112.0);
        for (i, m) in chans.iter().enumerate() {
            let uid = m.uid.load(Ordering::Relaxed);
            let x = left + i as f32 * tw;
            let r = p.rect(x, 9.0, tw - 4.0, 26.0);
            let sel = uid == self.selected;
            let resp = tip(ui.interact(r, ui.scope_id().with(("tab", uid)), Sense::click()), "Edit this channel (double-click to rename)");
            painter.rect_filled(r, CornerRadius::same(4), if sel { TEAL_DEEP } else if resp.hovered() { BUTTON_HOVER } else { BUTTON });
            let c = read(&m.state);
            let name = m.display_name();
            let listen = c.listen_only;
            drop(c);
            let clip = painter.with_clip_rect(r.shrink(2.0));
            clip.text(r.center() + vec2(p.len(3.0), 0.0), Align2::CENTER_CENTER, &name, p.font(10.0), if sel { TEXT } else { LABEL });
            if Arc::ptr_eq(m, &self.own) {
                painter.circle_filled(r.left_center() + vec2(p.len(7.0), 0.0), p.len(3.0), TEAL);
            }
            if listen {
                painter.text(r.right_top() + vec2(-p.len(4.0), p.len(3.0)), Align2::RIGHT_TOP, "L", p.font(7.5), ORANGE);
            }
            if resp.clicked() {
                self.selected = uid;
            }
            if resp.double_clicked() {
                self.overlay = Some(Overlay::Rename(uid, read(&m.state).name.clone()));
            }
        }

        // Right side buttons
        let undo_ok = self.reg.can_undo();
        let redo_ok = self.reg.can_redo();
        if button(ui, p.rect(732.0, 13.0, 36.0, 18.0), "UNDO", false, TEAL, p.len(8.0), "Undo (Ctrl+Z): any channel's last change").clicked() && undo_ok {
            self.reg.undo();
        }
        if button(ui, p.rect(770.0, 13.0, 36.0, 18.0), "REDO", false, TEAL, p.len(8.0), "Redo (Ctrl+Shift+Z)").clicked() && redo_ok {
            self.reg.redo();
        }
        if button(ui, p.rect(812.0, 13.0, 58.0, 18.0), "PRESETS", matches!(self.overlay, Some(Overlay::Presets(_))), TEAL, p.len(8.0), "Save or open presets of this channel, or a session file of all channels").clicked() {
            let name = read(&self.reg.member(self.selected).unwrap_or(self.own.clone()).state).name.clone();
            self.overlay = Some(Overlay::Presets(name));
        }
        let running = lock(&self.reg.collect).is_some();
        if button(ui, p.rect(874.0, 13.0, 76.0, 18.0), "COLLECT", running || matches!(self.overlay, Some(Overlay::Collect(_))), TEAL, p.len(8.0), "Collect Samples: copy the samples in use into your project folder, and find missing samples").clicked() {
            self.open_collect();
        }
        if button(ui, p.rect(954.0, 13.0, 74.0, 18.0), "SETTINGS", self.overlay == Some(Overlay::Settings), TEAL, p.len(8.0), "Channel role, latency, MIDI, and the library folder").clicked() {
            self.overlay = if self.overlay == Some(Overlay::Settings) { None } else { Some(Overlay::Settings) };
        }
    }

    fn input_section(&mut self, ui: &mut egui::Ui, p: &Panel, member: &Arc<Member>, own: bool, gui: &GuiContext) {
        let painter = ui.painter().clone();
        section(&painter, p, 244.0, 52.0, 62.0, 198.0, "IN");
        let setter = gui.param_setter();
        let params = if own { Some(self.params.clone()) } else { member.host_params.get().cloned() };
        if let Some(pp) = &params {
            let tip_text = if own { "Input level: what the detector and the original track see" } else { "Input, Mix and Output belong to that track: change them in its own window" };
            param_knob(ui, p, 275.0, 100.0, 14.0, "INPUT", &pp.input, own.then_some(&setter), tip_text);
        }
        let suppress = read(&member.state).suppression > 0.0;
        meter(&painter, p.rect(260.0, 140.0, 12.0, 102.0), self.meters[0], BLUE);
        meter(&painter, p.rect(278.0, 140.0, 12.0, 102.0), if suppress { self.meters[1] } else { -90.0 }, RED);
        ui.interact(p.rect(258.0, 140.0, 34.0, 102.0), ui.scope_id().with("in_meters"), Sense::hover()).on_hover_text("Blue: the input. Red: the detection level after Leakage Suppression");
    }

    fn output_section(&mut self, ui: &mut egui::Ui, p: &Panel, member: &Arc<Member>, own: bool, gui: &GuiContext) {
        let painter = ui.painter().clone();
        section(&painter, p, 876.0, 52.0, 156.0, 198.0, "OUTPUT");
        let setter = gui.param_setter();
        let params = if own { Some(self.params.clone()) } else { member.host_params.get().cloned() };
        if let Some(pp) = &params {
            let s = own.then_some(&setter);
            let other = "Input, Mix and Output belong to that track: change them in its own window";
            param_knob(ui, p, 908.0, 100.0, 14.0, "MIX", &pp.mix, s, if own { "Mix: 0 % the original track only (gated if the gate is on), 100 % the triggered samples only" } else { other });
            param_knob(ui, p, 960.0, 100.0, 14.0, "OUTPUT", &pp.output, s, if own { "Output level" } else { other });
            let bypass = pp.bypass.value();
            if button(ui, p.rect(986.0, 56.0, 42.0, 14.0), "BYPASS", bypass, RED, p.len(7.0), if own { "Bypass this track (the latency stays)" } else { other }).clicked() && own {
                setter.begin_set_parameter(&pp.bypass);
                setter.set_parameter(&pp.bypass, !bypass);
                setter.end_set_parameter(&pp.bypass);
            }
        }
        meter(&painter, p.rect(1004.0, 78.0, 14.0, 58.0), self.meters[2], TEAL);

        // MIDI Capture
        p.text(&painter, 884.0, 150.0, Align2::LEFT_CENTER, "MIDI CAPTURE", p.font(8.5), TEAL);
        led(&painter, p.pos(972.0, 150.0), p.len(3.5), ORANGE, self.hit_light);
        member.drain_capture();
        let count = lock(&member.captured).len();
        p.text(&painter, 1024.0, 150.0, Align2::RIGHT_CENTER, &format!("{count} hits"), p.font(8.0), LABEL);
        if button(ui, p.rect(884.0, 160.0, 66.0, 18.0), "CLEAR BUFFER", false, TEAL, p.len(7.5), "Empty the capture before a pass (the light flashes for every hit)").clicked() {
            lock(&member.captured).clear();
            self.say("MIDI capture cleared: play the track from the start");
        }
        let save = button(ui, p.rect(954.0, 160.0, 70.0, 18.0), "SAVE .MID", false, TEAL, p.len(7.5), "Write the captured hits as a MIDI file and show it in Explorer");
        if save.clicked() {
            match self.write_capture(member) {
                Some(path) => {
                    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
                    self.say(format!("Saved {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                }
                None => self.say("Nothing captured yet: press Play in the host"),
            }
        }
        let drag = button(ui, p.rect(884.0, 184.0, 140.0, 26.0), "DRAG ONTO A TRACK", count > 0, ORANGE, p.len(9.0), "Drag the captured MIDI onto a host track. It starts at bar 1: drop it at the song's start");
        if drag.drag_started() {
            match self.write_capture(member) {
                Some(path) => {
                    if !crate::dragout::start(path) {
                        self.say("Dragging isn't available here: use SAVE .MID");
                    }
                }
                None => self.say("Nothing captured yet: press Play in the host"),
            }
        }
        p.text(&painter, 954.0, 226.0, Align2::CENTER_CENTER, "Notes from bar 1 of the song", p.font(7.5), DIM);
    }

    fn write_capture(&self, member: &Member) -> Option<PathBuf> {
        member.drain_capture();
        let events = lock(&member.captured).clone();
        if events.is_empty() {
            return None;
        }
        let dir = crate::session::midi_dir()?;
        crate::midifile::save(&events, &member.display_name(), &dir).ok()
    }

    fn trigger_section(&mut self, ui: &mut egui::Ui, p: &Panel, member: &Member, c: &mut Channel) -> Change {
        let painter = ui.painter().clone();
        section(&painter, p, 244.0, 258.0, 300.0, 188.0, "TRIGGERING");
        let on = !c.listen_only;
        let mut ch = Change::default();
        let mut merge = |k: Change| {
            ch.started |= k.started;
            ch.changed |= k.changed;
            ch.discrete |= k.discrete;
        };
        let mut v = c.detail;
        let k = knob(ui, p, 284.0, 306.0, 17.0, "DETAIL", &mut v, Spec::log(0.001, 1.0, 0.1), &|v| format!("{:.1} dB", breakers_dsp::trigger::db(v)), on, "Detail: the level hits must cross. Set it just above the bleed and noise (or drag the line in the display)");
        if k.changed {
            c.detail = v;
        }
        merge(k);
        let mut v = c.sensitivity;
        let k = knob(ui, p, 354.0, 306.0, 17.0, "SENSITIVITY", &mut v, Spec::lin(0.0, 100.0, 50.0), &|v| format!("{v:.0}"), on, "Sensitivity: 50 finds normal hits; 90-95 also finds ghost notes. Too high and bleed triggers too");
        if k.changed {
            c.sensitivity = v;
        }
        merge(k);
        let mut v = c.retrigger_ms;
        let k = knob(ui, p, 424.0, 306.0, 17.0, "RETRIGGER", &mut v, Spec::log(1.0, 1000.0, 30.0), &fmt_ms, on, "ReTrigger: the shortest time between hits; the detector is blind this long after each hit (orange in the display)");
        if k.changed {
            c.retrigger_ms = v;
        }
        merge(k);
        // Align: how far earlier is possible depends on the latency mode
        let mode = c.latency.min(2) as usize;
        let room = LATENCY_MS[mode] - breakers_dsp::trigger::MEASURE_MS[mode];
        let mut v = c.align_ms;
        let fmt_align = move |v: f32| {
            if v < -room {
                format!("{:.1} max", -room)
            } else if v.abs() < 0.05 {
                "0.0 ms".to_owned()
            } else {
                format!("{v:+.1} ms")
            }
        };
        let tip_align = format!(
            "Align: moves the triggered samples against the original hits, for blending with Mix below 100 %. Negative plays them earlier, positive later; double-click for 0. {} allows up to {room:.1} ms earlier (Normal the most).",
            LATENCY_NAMES[mode]
        );
        let k = knob(ui, p, 494.0, 306.0, 17.0, "ALIGN", &mut v, Spec::lin(-ALIGN_MAX_MS, ALIGN_MAX_MS, 0.0), &fmt_align, on, &tip_align);
        if k.changed {
            c.align_ms = v;
        }
        merge(k);
        let mut v = c.low_cut_hz;
        let k = knob(ui, p, 284.0, 396.0, 17.0, "LOW CUT", &mut v, Spec::log(20.0, 2000.0, 20.0), &|v| if v <= 20.5 { "Off".to_owned() } else { fmt_hz(v) }, on, "Low Cut on the detection only: removes low bleed (a kick in a snare track) from what the detector hears");
        if k.changed {
            c.low_cut_hz = v;
        }
        merge(k);
        let mut v = c.high_cut_hz;
        let k = knob(ui, p, 354.0, 396.0, 17.0, "HIGH CUT", &mut v, Spec::log(200.0, 20_000.0, 20_000.0), &|v| if v >= 19_900.0 { "Off".to_owned() } else { fmt_hz(v) }, on, "High Cut on the detection only: removes high bleed (cymbals, hi-hat) from what the detector hears");
        if k.changed {
            c.high_cut_hz = v;
        }
        merge(k);

        // Latency
        p.text(&painter, 470.0, 362.0, Align2::CENTER_CENTER, "LATENCY", p.font(9.0), LABEL);
        for (i, name) in LATENCY_NAMES.iter().enumerate() {
            let tip_text = format!("{name}: {} ms look-ahead. Longer finds hit levels more precisely and waits longer for other tracks' bleed", LATENCY_MS[i]);
            if button(ui, p.rect(410.0 + i as f32 * 41.0, 372.0, 39.0, 18.0), &name.to_uppercase(), c.latency as usize == i, TEAL, p.len(8.0), &tip_text).clicked() && c.latency as usize != i {
                c.latency = i as u8;
                ch.changed = true;
                ch.discrete = true;
            }
        }
        let lat = member.latency.load(Ordering::Relaxed);
        let pre = member.pre_latency.load(Ordering::Relaxed);
        let text = if pre > 0 {
            let sr = member.sample_rate.load(Ordering::Relaxed).max(1.0);
            format!("{:.1} ms + {:.1} ms pre-hit  /  {lat} samples", LATENCY_MS[c.latency as usize], pre as f32 * 1000.0 / sr)
        } else {
            format!("{:.1} ms  /  {lat} samples", LATENCY_MS[c.latency as usize])
        };
        p.text(&painter, 470.0, 404.0, Align2::CENTER_CENTER, &text, p.font(8.0), DIM);
        ch
    }

    fn suppression_section(&mut self, ui: &mut egui::Ui, p: &Panel, member: &Arc<Member>, c: &mut Channel) -> Change {
        let painter = ui.painter().clone();
        section(&painter, p, 552.0, 258.0, 262.0, 188.0, "LEAKAGE SUPPRESSION");
        let on = !c.listen_only;
        let mut ch = Change::default();
        let mut v = c.suppression;
        let k = knob(ui, p, 592.0, 306.0, 17.0, "AMOUNT", &mut v, Spec::lin(0.0, 100.0, 0.0), &|v| if v <= 0.0 { "Off".to_owned() } else { format!("{v:.0}") }, on, "How much of the bleed sources' level is taken off this track's before hits are found. Raise it until bleed stops triggering (red peaks a little above the bleed's)");
        if k.changed {
            c.suppression = v;
        }
        ch.started |= k.started;
        ch.changed |= k.changed;
        ch.discrete |= k.discrete;
        let sc_connected = member.sidechain_connected.load(Ordering::Relaxed);
        if button(ui, p.rect(562.0, 352.0, 62.0, 18.0), "SIDE CHAIN", c.sidechain, TEAL, p.len(7.5), "Also use the plugin's side-chain input as a bleed source (for hosts where the tracks can't share audio)").clicked() && on {
            c.sidechain = !c.sidechain;
            ch.changed = true;
            ch.discrete = true;
        }
        p.text(&painter, 593.0, 380.0, Align2::CENTER_CENTER, if sc_connected { "connected" } else { "not connected" }, p.font(7.5), if sc_connected { GREEN } else { DIM });

        // The other channels
        p.text(&painter, 640.0, 280.0, Align2::LEFT_CENTER, "BLEED SOURCES", p.font(8.5), LABEL);
        let others: Vec<Arc<Member>> = self.reg.channels().into_iter().filter(|m| !Arc::ptr_eq(m, member)).collect();
        if others.is_empty() {
            p.text(&painter, 640.0, 300.0, Align2::LEFT_TOP, "Put G-DrumTrigger on the other\ndrum tracks (or Listen Only on\nhi-hats and overheads) to pick\nthem here.", p.font(8.0), DIM);
        }
        for (i, m) in others.iter().enumerate().take(7) {
            let uid = m.uid.load(Ordering::Relaxed);
            let lit = c.bleed.contains(&uid);
            let r = p.rect(640.0, 290.0 + i as f32 * 19.0, 166.0, 17.0);
            let label = format!("{}{}", m.display_name(), if read(&m.state).listen_only { "  (listen)" } else { "" });
            if button(ui, r, &label, lit, TEAL, p.len(8.5), "Use this track's audio as a bleed source").clicked() && on {
                if lit {
                    c.bleed.retain(|u| *u != uid);
                } else {
                    c.bleed.push(uid);
                }
                ch.changed = true;
                ch.discrete = true;
            }
        }
        if others.len() > 7 {
            p.text(&painter, 723.0, 428.0, Align2::CENTER_CENTER, &format!("+{} more (the first 7 are shown)", others.len() - 7), p.font(7.5), DIM);
        }
        // Status
        let status = if self.late_until.is_some_and(|t| Instant::now() < t) {
            Some(("Bleed tracks arrive late: use a smaller buffer or a longer latency", ORANGE))
        } else if !c.bleed.is_empty() && !member.playing.load(Ordering::Relaxed) {
            Some(("Shared bleed works while the host plays", DIM))
        } else {
            let wait = member.wait.load(Ordering::Relaxed);
            let block = member.block.load(Ordering::Relaxed);
            (!c.bleed.is_empty() && block > wait).then_some(("Host buffer larger than this mode waits: try Normal", ORANGE))
        };
        if let Some((s, col)) = status {
            p.text(&painter, 683.0, 438.0, Align2::CENTER_CENTER, s, p.font(7.5), col);
        }
        ch
    }

    fn gate_section(&mut self, ui: &mut egui::Ui, p: &Panel, c: &mut Channel) -> Change {
        let painter = ui.painter().clone();
        section(&painter, p, 822.0, 258.0, 210.0, 188.0, "GATE");
        let on = !c.listen_only;
        let mut ch = Change::default();
        if button(ui, p.rect(966.0, 263.0, 58.0, 16.0), if c.gate { "GATE ON" } else { "GATE OFF" }, c.gate, TEAL, p.len(8.0), "A gate on the original track, opened by each detected hit (not by level). Hear it with Mix below 100 %").clicked() && on {
            c.gate = !c.gate;
            ch.changed = true;
            ch.discrete = true;
        }
        let g = on && c.gate;
        let mut merge = |k: Change| {
            ch.started |= k.started;
            ch.changed |= k.changed;
            ch.discrete |= k.discrete;
        };
        let mut v = c.gate_attack_ms;
        let k = knob(ui, p, 862.0, 316.0, 17.0, "ATTACK", &mut v, Spec::log(0.01, 100.0, 0.5), &fmt_ms, g, "How long the gate takes to open at a hit");
        if k.changed {
            c.gate_attack_ms = v;
        }
        merge(k);
        let mut v = c.gate_hold_ms;
        let k = knob(ui, p, 927.0, 316.0, 17.0, "HOLD", &mut v, Spec::lin(0.0, 2000.0, 60.0), &fmt_ms, g, "How long the gate stays open before it closes");
        if k.changed {
            c.gate_hold_ms = v;
        }
        merge(k);
        let mut v = c.gate_release_ms;
        let k = knob(ui, p, 992.0, 316.0, 17.0, "RELEASE", &mut v, Spec::log(1.0, 4000.0, 120.0), &fmt_ms, g, "How long the gate takes to close");
        if k.changed {
            c.gate_release_ms = v;
        }
        merge(k);
        p.text(&painter, 927.0, 386.0, Align2::CENTER_CENTER, "Opened by the detected hits:", p.font(8.0), DIM);
        p.text(&painter, 927.0, 400.0, Align2::CENTER_CENTER, "set Detail, Sensitivity and ReTrigger first.", p.font(8.0), DIM);
        p.text(&painter, 927.0, 418.0, Align2::CENTER_CENTER, "It shapes the original only (turn Mix down).", p.font(8.0), DIM);
        ch
    }

    fn keys(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().memory(|m| m.focused().is_some()) {
            return;
        }
        let (z, y, shift) = ui.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::Z), i.modifiers.command && i.key_pressed(egui::Key::Y), i.modifiers.shift));
        if z {
            if shift { self.reg.redo() } else { self.reg.undo() }
        } else if y {
            self.reg.redo();
        }
    }

    fn overlays(&mut self, ui: &mut egui::Ui, p: &Panel, member: &Arc<Member>) {
        let Some(overlay) = self.overlay.clone() else { return };
        let ctx = ui.ctx().clone();
        // Dim the window behind
        let layer = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::NULL.with("dt_dim")));
        layer.rect_filled(ui.max_rect(), 0.0, Color32::from_black_alpha(140));
        let size = match overlay {
            Overlay::Settings => vec2(520.0, 470.0),
            Overlay::Kits => vec2(760.0, 600.0),
            Overlay::Presets(_) => vec2(500.0, 296.0),
            Overlay::Collect(_) => vec2(580.0, 470.0),
            _ => vec2(360.0, 130.0),
        };
        let mut close = false;
        egui::Area::new(egui::Id::NULL.with("dt_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(p.rect.center() - size * 0.5)
            .show(&ctx, |ui| {
                egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, TEAL_DEEP)).corner_radius(6).inner_margin(14).show(ui, |ui| {
                    ui.set_width(size.x - 28.0);
                    ui.set_min_height(size.y - 28.0);
                    match overlay {
                        Overlay::Settings => close = self.settings_page(ui, member),
                        Overlay::Kits => close = self.kits_page(ui),
                        Overlay::Presets(mut name) => {
                            close = self.presets_page(ui, member, &mut name);
                            if !close && matches!(self.overlay, Some(Overlay::Presets(_))) {
                                self.overlay = Some(Overlay::Presets(name));
                            }
                        }
                        Overlay::Collect(mut form) => {
                            close = self.collect_page(ui, member, &mut form);
                            if !close && matches!(self.overlay, Some(Overlay::Collect(_))) {
                                self.overlay = Some(Overlay::Collect(form));
                            }
                        }
                        Overlay::Rename(uid, mut name) => {
                            ui.label(RichText::new("CHANNEL NAME").color(TEAL).strong());
                            let resp = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
                            resp.request_focus();
                            ui.horizontal(|ui| {
                                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if ui.button("OK").clicked() || enter {
                                    if let Some(m) = self.reg.member(uid) {
                                        self.reg.checkpoint();
                                        let n = name.trim().to_owned();
                                        self.reg.edit(&m, |c| c.name = n.clone());
                                    }
                                    close = true;
                                }
                                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    close = true;
                                }
                            });
                            if !close {
                                self.overlay = Some(Overlay::Rename(uid, name));
                            }
                        }
                    }
                });
            });
        if close {
            self.overlay = None;
        }
    }

    fn library(&self) -> Option<PathBuf> {
        read(&self.reg.settings).library_dir()
    }

    /// Where Save As and Open start: the channel's collected samples, else the preset library.
    fn start_dir(&self, member: &Member) -> Option<PathBuf> {
        let c = read(&member.state).collect_dir.clone();
        let d = (!c.is_empty()).then(|| crate::collect::root_for(Path::new(&c)));
        d.filter(|d| d.is_dir()).or_else(crate::session::presets_dir)
    }

    fn open_preset(&mut self, member: &Arc<Member>, path: &Path) {
        match crate::presets::load_file(path, self.library().as_deref()) {
            Some(pf) => {
                self.reg.checkpoint();
                self.reg.edit(member, |x| crate::presets::apply(x, &pf.channel));
                self.say(format!("Preset {} on {}", pf.name, member.display_name()));
            }
            None => self.say("That preset couldn't be read"),
        }
    }

    fn save_session_as(&mut self, member: &Member) {
        let ext = crate::presets::SESSION_EXT;
        let mut d = rfd::FileDialog::new().set_title("Save a session file (all channels)").add_filter("G-DrumTrigger session", &[ext]).set_file_name(format!("{}.{ext}", crate::collect::SESSION_FILE));
        if let Some(dir) = self.start_dir(member) {
            d = d.set_directory(dir);
        }
        let Some(mut path) = d.save_file() else { return };
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        let chans: Vec<Channel> = self.reg.channels().iter().map(|m| m.channel()).collect();
        match crate::presets::save_session(&path, &chans, self.library().as_deref()) {
            Ok(()) => self.say(format!("Saved the session ({} channels)", chans.len())),
            Err(e) => self.say(format!("Couldn't save: {e}")),
        }
    }

    fn open_session(&mut self, member: &Member) {
        let ext = crate::presets::SESSION_EXT;
        let mut d = rfd::FileDialog::new().set_title("Open a session file").add_filter("G-DrumTrigger session", &[ext]);
        if let Some(dir) = self.start_dir(member) {
            d = d.set_directory(dir);
        }
        let Some(path) = d.pick_file() else { return };
        let Some(entries) = crate::presets::load_session(&path, self.library().as_deref()) else {
            self.say("That session file couldn't be read");
            return;
        };
        let chans = self.reg.channels();
        let names: Vec<(u64, String)> = chans.iter().map(|m| (m.uid.load(Ordering::Relaxed), read(&m.state).name.clone())).collect();
        self.reg.checkpoint();
        let (mut matched, mut unmatched) = (0, Vec::new());
        for e in &entries {
            let Some((uid, _)) = names.iter().find(|(_, n)| crate::presets::same_name(n, &e.channel.name)) else {
                unmatched.push(e.channel.name.clone());
                continue;
            };
            let Some(m) = self.reg.member(*uid) else { continue };
            let bleed: Vec<u64> = e.bleed.iter().filter_map(|b| names.iter().find(|(u, n)| u != uid && crate::presets::same_name(n, b)).map(|(u, _)| *u)).collect();
            self.reg.edit(&m, |c| {
                crate::presets::apply_session(c, &e.channel);
                c.bleed = bleed;
            });
            matched += 1;
        }
        if unmatched.is_empty() {
            self.say(format!("Session opened: {matched} channels"));
        } else {
            self.say(format!("{matched} channels set; no channel named {}", unmatched.join(", ")));
        }
    }

    fn presets_page(&mut self, ui: &mut egui::Ui, member: &Arc<Member>, name: &mut String) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("PRESETS: {}", member.display_name())).color(TEAL).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        ui.label(RichText::new("THIS CHANNEL").color(LABEL).small());
        ui.label(RichText::new("The slots with their samples and curves, the pre-hit layers, and the triggering and gate settings (not the track's bleed sources, latency or MIDI). Sample paths are also saved relative to the preset file and to the library, so a preset kept with its samples still finds them after the folder moves.").color(DIM).small());
        ui.add_space(4.0);
        let (mut save, mut save_as, mut open) = (false, false, false);
        ui.horizontal(|ui| {
            ui.label("Name");
            let resp = ui.add(egui::TextEdit::singleline(name).desired_width(230.0));
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            save = ui.button("Save to the preset library").clicked() || enter;
        });
        ui.horizontal(|ui| {
            save_as = ui.button("Save As...").on_hover_text("Save the preset anywhere, such as the project folder").clicked();
            open = ui.button("Open...").on_hover_text("Open a preset file from anywhere").clicked();
        });
        let lib = self.library();
        if save && !name.trim().is_empty() {
            match crate::presets::save(name.trim(), &member.channel(), lib.as_deref()) {
                Ok(_) => {
                    self.browser.refresh();
                    self.say(format!("Saved preset {}", name.trim()));
                }
                Err(e) => self.say(format!("Couldn't save: {e}")),
            }
        }
        if save_as {
            let file = format!("{}.json", crate::midifile::safe_name(if name.trim().is_empty() { "Preset" } else { name.trim() }));
            let mut d = rfd::FileDialog::new().set_title("Save the channel's preset").add_filter("Preset", &["json"]).set_file_name(file);
            if let Some(dir) = self.start_dir(member) {
                d = d.set_directory(dir);
            }
            if let Some(mut path) = d.save_file() {
                if path.extension().is_none() {
                    path.set_extension("json");
                }
                let n = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                match crate::presets::save_to(&path, &n, &member.channel(), lib.as_deref()) {
                    Ok(()) => {
                        self.browser.refresh();
                        self.say(format!("Saved {}", path.display()));
                    }
                    Err(e) => self.say(format!("Couldn't save: {e}")),
                }
            }
        }
        if open {
            let mut d = rfd::FileDialog::new().set_title("Open a preset").add_filter("Preset", &["json"]);
            if let Some(dir) = self.start_dir(member) {
                d = d.set_directory(dir);
            }
            if let Some(path) = d.pick_file() {
                self.open_preset(member, &path);
                close = true;
            }
        }

        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new("SESSION: ALL CHANNELS").color(LABEL).small());
        ui.label(RichText::new("Every channel at once, with its track settings (Listen Only, latency, MIDI) and its bleed sources. Opening one sets each channel from the saved channel of the same name.").color(DIM).small());
        ui.add_space(4.0);
        let (mut s_save, mut s_open) = (false, false);
        ui.horizontal(|ui| {
            s_save = ui.button("Save Session As...").clicked();
            s_open = ui.button("Open Session...").clicked();
        });
        if s_save {
            self.save_session_as(member);
        }
        if s_open {
            self.open_session(member);
            close = true;
        }
        close || ui.input(|i| i.key_pressed(egui::Key::Escape))
    }

    fn open_collect(&mut self) {
        if matches!(self.overlay, Some(Overlay::Collect(_))) {
            self.overlay = None;
            return;
        }
        let sel = self.reg.member(self.selected).map(|m| read(&m.state).collect_dir.clone()).filter(|d| !d.is_empty());
        let any = self.reg.channels().iter().map(|m| read(&m.state).collect_dir.clone()).find(|d| !d.is_empty());
        self.overlay = Some(Overlay::Collect(CollectForm { dest: sel.or(any).unwrap_or_default(), all: true, switch: true, builtins: false }));
    }

    fn collect_page(&mut self, ui: &mut egui::Ui, member: &Arc<Member>, form: &mut CollectForm) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("COLLECT SAMPLES").color(TEAL).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        ui.label(RichText::new(format!("Copies the samples the channels use into a folder (normally your project's), so they're backed up and archived with the project. They go into a \"{}\" sub-folder: one folder per channel, with a preset of each channel next to them.", crate::collect::ROOT)).color(LABEL).small());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Folder");
            let mut text = if form.dest.is_empty() { "(choose a folder)".to_owned() } else { form.dest.clone() };
            ui.add_enabled(false, egui::TextEdit::singleline(&mut text).desired_width(380.0));
            if ui.button("Choose...").clicked() {
                let mut d = rfd::FileDialog::new().set_title("Collect the samples into this folder (your project folder)");
                if !form.dest.is_empty() {
                    d = d.set_directory(&form.dest);
                }
                if let Some(dir) = d.pick_folder() {
                    form.dest = dir.to_string_lossy().into_owned();
                }
            }
        });
        if !form.dest.is_empty() {
            ui.label(RichText::new(format!("Copies go to {}", crate::collect::root_for(Path::new(&form.dest)).display())).color(DIM).small());
        }
        let n = self.reg.channels().len();
        ui.horizontal(|ui| {
            ui.radio_value(&mut form.all, true, format!("All channels ({n})"));
            ui.radio_value(&mut form.all, false, format!("This channel only ({})", member.display_name()));
        });
        ui.checkbox(&mut form.switch, "Switch the session to the copies (the project then uses them; Undo switches back)");
        ui.checkbox(&mut form.builtins, "Also save the built-in drums as WAV files (frozen copies of how they sound now)");
        ui.add_space(4.0);
        let running = lock(&self.reg.collect).clone();
        match running {
            Some(p) => {
                let total = p.total.load(Ordering::Relaxed).max(1);
                let done = p.done.load(Ordering::Relaxed);
                ui.horizontal(|ui| {
                    ui.add(egui::ProgressBar::new(done as f32 / total as f32).desired_width(380.0).text(format!("{done} of {total} files")));
                    if ui.button("Cancel").clicked() {
                        p.cancel.store(true, Ordering::Relaxed);
                    }
                });
            }
            None => {
                let go = ui.add_enabled(!form.dest.is_empty(), egui::Button::new(RichText::new("  Collect  ").strong())).clicked();
                if go {
                    let channels: Vec<Channel> = if form.all { self.reg.channels().iter().map(|m| m.channel()).collect() } else { vec![member.channel()] };
                    let req = crate::collect::Request {
                        dest: PathBuf::from(&form.dest),
                        session_file: form.all,
                        channels,
                        builtins: form.builtins,
                        switch: form.switch,
                        sample_rate: self.reg.sample_rate.load(Ordering::Relaxed),
                        library: self.library(),
                    };
                    self.report = None;
                    *lock(&self.reg.collect) = Some(crate::collect::start(req));
                }
            }
        }
        if let Some((text, errors, root)) = &self.report {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).color(TEXT).small());
                if root.is_dir() && ui.small_button("Show in Explorer").clicked() {
                    let _ = std::process::Command::new("explorer").arg(root).spawn();
                }
            });
            if !errors.is_empty() {
                egui::ScrollArea::vertical().id_salt("dt_collect_errors").max_height(64.0).show(ui, |ui| {
                    for e in errors {
                        ui.label(RichText::new(e).color(ORANGE).small());
                    }
                });
            }
        }

        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("FIND MISSING SAMPLES").color(LABEL).small());
        let missing: usize = self.reg.channels().iter().map(|m| lock(&m.status).iter().filter(|s| matches!(s, SlotStatus::Missing(_))).count()).sum();
        ui.label(RichText::new("For a project that moved, or opened on another computer: pick a folder to search by name, such as the project's G-DrumTrigger Samples folder. The library folder and each channel's collect folder are always searched.").color(DIM).small());
        ui.horizontal(|ui| {
            if ui.button("Find missing samples in...").clicked() {
                if let Some(dir) = rfd::FileDialog::new().set_title("Search this folder for missing samples").pick_folder() {
                    let n = self.reg.find_missing_in(dir);
                    self.say(if n == 0 { "No slots are missing samples".to_owned() } else { format!("Looking for {n} missing samples...") });
                }
            }
            ui.label(RichText::new(if missing == 0 { "No missing samples".to_owned() } else { format!("{missing} slots are missing samples") }).color(if missing == 0 { DIM } else { ORANGE }).small());
        });
        close || ui.input(|i| i.key_pressed(egui::Key::Escape))
    }

    /// Picks up a finished Collect Samples run: remembers the folder and switches the slots.
    fn poll_collect(&mut self) {
        let finished = {
            let mut slot = lock(&self.reg.collect);
            match slot.as_ref() {
                Some(p) if p.finished.load(Ordering::Acquire) => slot.take(),
                _ => None,
            }
        };
        let Some(p) = finished else { return };
        let Some(out) = lock(&p.result).take() else { return };
        let dest = out.dest.to_string_lossy().into_owned();
        let switch = out.switch && !out.cancelled && !out.changes.is_empty();
        if switch {
            self.reg.checkpoint();
        }
        let mut switched = 0;
        for uid in &out.uids {
            let Some(m) = self.reg.member(*uid) else { continue };
            let mine: Vec<&crate::collect::Change> = out.changes.iter().filter(|c| c.uid == *uid).collect();
            if switch {
                for ch in &mine {
                    self.reg.alias(&ch.old, &ch.new);
                }
            }
            self.reg.edit(&m, |c| {
                if !dest.is_empty() && !out.cancelled {
                    c.collect_dir = dest.clone();
                }
                if switch {
                    for ch in &mine {
                        if *c.source_at(ch.slot) == ch.old {
                            *c.source_at_mut(ch.slot) = ch.new.clone();
                            switched += 1;
                        }
                    }
                }
            });
        }
        let size = crate::collect::size_text(out.bytes);
        let mut text = if out.cancelled {
            "Cancelled: the session still uses the original files.".to_owned()
        } else {
            let kept = if out.kept > 0 { format!(", {} already there", out.kept) } else { String::new() };
            let mut t = format!("Copied {} files ({size}){kept}.", out.copied);
            if out.switch {
                t += &format!(" {switched} slots now use the copies.");
            } else {
                t += " The session still uses the original files.";
            }
            t
        };
        if !out.errors.is_empty() {
            text += &format!(" {} problems:", out.errors.len());
        }
        self.say(if out.errors.is_empty() { format!("Collected {} files ({size})", out.copied) } else { format!("Collected, with {} problems (see COLLECT)", out.errors.len()) });
        self.report = Some((text, out.errors, out.root));
    }

    /// Returns true to close.
    fn settings_page(&mut self, ui: &mut egui::Ui, member: &Arc<Member>) -> bool {
        let mut close = false;
        let mut c = member.channel();
        let before = c.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("SETTINGS: {}", member.display_name())).color(TEAL).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        ui.label(RichText::new("THIS CHANNEL").color(LABEL).small());
        egui::Grid::new("dt_settings_channel").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(220.0));
            ui.end_row();
            ui.label("Role");
            ui.horizontal(|ui| {
                ui.radio_value(&mut c.listen_only, false, "Trigger");
                ui.radio_value(&mut c.listen_only, true, "Listen only").on_hover_text("Passes the track through untouched, with no latency, and shares its audio as a bleed source (hi-hats, overheads)");
            });
            ui.end_row();
            ui.label("Latency");
            ui.horizontal(|ui| {
                for (i, n) in LATENCY_NAMES.iter().enumerate() {
                    ui.radio_value(&mut c.latency, i as u8, format!("{n} ({} ms)", LATENCY_MS[i]));
                }
            });
            ui.end_row();
            ui.label("MIDI input");
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.midi_in, "Plays the slots");
                egui::ComboBox::from_id_salt("midi_in_ch").width(70.0).selected_text(if c.midi_in_channel == 0 { "Any ch".to_owned() } else { format!("Ch {}", c.midi_in_channel) }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut c.midi_in_channel, 0, "Any");
                    for k in 1..=16u8 {
                        ui.selectable_value(&mut c.midi_in_channel, k, format!("Ch {k}"));
                    }
                });
                note_box(ui, "midi_in_note", &mut c.midi_in_note);
            });
            ui.end_row();
            ui.label("MIDI output");
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.midi_out, "Sends the hits");
                egui::ComboBox::from_id_salt("midi_out_ch").width(70.0).selected_text(format!("Ch {}", c.midi_out_channel)).show_ui(ui, |ui| {
                    for k in 1..=16u8 {
                        ui.selectable_value(&mut c.midi_out_channel, k, format!("Ch {k}"));
                    }
                });
                note_box(ui, "midi_out_note", &mut c.midi_out_note);
            });
            ui.end_row();
        });
        let lat = member.latency.load(Ordering::Relaxed);
        let wait = member.wait.load(Ordering::Relaxed);
        let block = member.block.load(Ordering::Relaxed);
        ui.label(RichText::new(format!("Latency {lat} samples; waits up to {wait} samples for other tracks' bleed; largest host buffer seen {block} samples. MIDI Capture and output notes use the output note and channel.")).color(DIM).small());
        if c != before {
            if c.listen_only != before.listen_only || c.latency != before.latency || c.midi_in != before.midi_in || c.midi_out != before.midi_out {
                self.reg.checkpoint();
            }
            self.reg.edit(member, |x| *x = c.clone());
        }

        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("ALL INSTANCES").color(LABEL).small());
        let mut s = read(&self.reg.settings).clone();
        let s_before = s.clone();
        ui.horizontal(|ui| {
            ui.label("Library folder");
            let mut text = s.library.clone();
            ui.add_enabled(false, egui::TextEdit::singleline(&mut text).desired_width(250.0));
            if ui.button("Choose...").clicked() {
                if let Some(d) = rfd::FileDialog::new().set_title("The sample library (the browser's base directory)").pick_folder() {
                    s.library = d.to_string_lossy().into_owned();
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Open in Explorer").clicked() {
                if let Some(d) = s.library_dir() {
                    let _ = std::fs::create_dir_all(&d);
                    let _ = std::process::Command::new("explorer").arg(d).spawn();
                }
            }
            if ui.button("Use the default folder").clicked() {
                if let Some(d) = crate::session::default_library() {
                    let _ = std::fs::create_dir_all(&d);
                    s.library = d.to_string_lossy().into_owned();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Kits folder");
            let mut text = if s.kits_folder.is_empty() { "(asked on the first install)".to_owned() } else { s.kits_folder.clone() };
            ui.add_enabled(false, egui::TextEdit::singleline(&mut text).desired_width(250.0));
            if ui.button("Choose...").on_hover_text("Where GET KITS installs kits (kits already installed stay where they are)").clicked() {
                if let Some(d) = rfd::FileDialog::new().set_title("Where should G-DrumTrigger install kits?").pick_folder() {
                    s.kits_folder = d.to_string_lossy().into_owned();
                }
            }
        });
        ui.checkbox(&mut s.double_click_load, "Double-clicking an instrument in the browser loads it into the selected slot");
        ui.checkbox(&mut s.audition, "Audition: a single click in the browser plays the sound");
        ui.checkbox(&mut s.tooltips, "Tooltips");
        if s != s_before {
            if s.library != s_before.library || s.kits_folder != s_before.kits_folder {
                self.browser.refresh();
            }
            *write(&self.reg.settings) = s;
            self.reg.save_settings();
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Missing samples are looked for by name in the library folder, the kits folder and the channels' collect folders when a project opens (COLLECT > Find missing samples searches another folder).").color(DIM).small());
        close || ui.input(|i| i.key_pressed(egui::Key::Escape))
    }

}

/// A MIDI note picker.
fn note_box(ui: &mut egui::Ui, id: &str, note: &mut u8) {
    egui::ComboBox::from_id_salt(id).width(110.0).selected_text(note_name(*note)).show_ui(ui, |ui| {
        for n in (24..=96u8).rev() {
            ui.selectable_value(note, n, note_name(n));
        }
    });
}
