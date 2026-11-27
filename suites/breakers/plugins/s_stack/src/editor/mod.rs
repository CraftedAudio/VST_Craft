//! The S-Stack window. Every instance's window shows (and edits) the whole session:
//!
//! - the top bar: undo/redo, presets, the sync status, the global Time and Pitch tightness,
//!   the session bypass and the settings menu
//! - the track list (left): every track by reference group, with its bypass and hide buttons
//! - the track controls: REF or sync, name, solo, mute, level, capture, on/off; for REF tracks
//!   DeNoise and the overlay, for sync tracks the Time and Pitch tightness and the
//!   transpose / formant / TimeWarp / pitch panel
//! - the timeline: the waveforms (sync tracks as they'll play, aligned), the host's playhead,
//!   ignored (REF) and bypassed (sync) stretches, regions with their own settings, sync markers
//!
//! Timeline shortcuts (editable in the settings): I ignore, B bypass, M marker, E split, C
//! capture, T / R zoom; Delete removes the selected item; Ctrl+Z / Ctrl+Shift+Z undo and redo.

mod timeline;
mod topbar;
mod tracks;
mod widgets;

use crate::capture::Peaks;
use crate::model::{Span, TrackState};
use crate::session::{lock, read, Registry, Slot};
use crate::settings::Action;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, Rect};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp, RepaintNotifier};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use widgets::*;

const TOP: f32 = 48.0;
const RULER: f32 = 26.0;
const LIST_W: f32 = 170.0;
const CTRL_W: f32 = 216.0;
const TAB_W: f32 = 26.0;
const GUTTER: f32 = 20.0;
const HSCROLL: f32 = 14.0;
const LANE_GAP: f32 = 4.0;

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(vec2(1280.0, 760.0), 0.0)
}

pub fn create(reg: Arc<Registry>, slot: Arc<Slot>, state: Arc<EguiEditorState>) -> Option<EguiEditor<SStackEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    create_egui_editor(
        state,
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_tile("S-Stack").with_resize_hint(hint),
        SStackEditor {
            reg,
            slot,
            gui: None,
            view: View { left: 0.0, spp: 0.01, scroll_y: 0.0, fitted: false },
            cursor: None,
            selection: None,
            selected_track: None,
            item: None,
            drag: None,
            popup: None,
            settings_open: false,
            presets_open: false,
            wizard: None,
            rename: None,
            save_as: None,
            rebinding: None,
            message: None,
            last_page: Instant::now(),
        },
    )
}

/// The visible stretch of the timeline: seconds at the left edge, seconds per point, and the
/// vertical scroll of the tracks.
#[derive(Clone, Copy)]
struct View {
    left: f64,
    spp: f64,
    scroll_y: f32,
    fitted: bool,
}

/// Something selected on the timeline (Delete removes it).
#[derive(Clone, Copy, PartialEq)]
enum Item {
    Marker(u64, u64),
    Ignore(u64, usize),
    Bypass(u64, usize),
    Split(u64, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum SpanKind {
    Ignore,
    Bypass,
}

/// A drag on the timeline in progress.
#[derive(Clone, Copy)]
enum Drag {
    /// Ruler: up/down zooms around `anchor`, sideways pans.
    Zoom { anchor: f64, x: f32 },
    Select { uid: u64, from: f64 },
    SpanEdge { uid: u64, kind: SpanKind, idx: usize, start: bool },
    SpanMove { uid: u64, kind: SpanKind, idx: usize, grab: f64 },
    Marker { uid: u64, id: u64 },
    MarkerBorder { uid: u64, id: u64, left: bool },
    Split { uid: u64, idx: usize },
    Reorder { uid: u64 },
    Height { uid: u64, all: bool },
    HScroll { grab: f64 },
}

/// Open popups.
#[derive(Clone, PartialEq)]
enum Popup {
    /// The group menu of a track.
    Role(u64, egui::Pos2),
    Level(u64, egui::Pos2),
    /// A sync track's transpose / formant / TimeWarp / pitch panel.
    TrackPanel(u64, egui::Pos2),
    /// A region's time panel (left) or pitch panel (right).
    Region { uid: u64, idx: usize, right: bool, at: egui::Pos2 },
    /// The timeline's right-click menu at a time.
    Context { uid: u64, t: f64, at: egui::Pos2 },
    Grid(egui::Pos2),
}

/// One track as drawn this frame.
#[derive(Clone)]
struct Row {
    st: TrackState,
    take: Option<Arc<Peaks>>,
    out: Option<Arc<Peaks>>,
    map: Option<Arc<Vec<f32>>>,
    missing: bool,
    own: bool,
    /// The lane on screen.
    rect: Rect,
}

pub struct SStackEditor {
    reg: Arc<Registry>,
    slot: Arc<Slot>,
    gui: Option<GuiContext>,
    view: View,
    /// The edit cursor (seconds), set by clicking the timeline; follows the playhead while
    /// the host plays.
    cursor: Option<f64>,
    selection: Option<(u64, Span)>,
    selected_track: Option<u64>,
    item: Option<Item>,
    drag: Option<Drag>,
    popup: Option<Popup>,
    settings_open: bool,
    presets_open: bool,
    /// The getting-started wizard's page (or the missing-audio page, 9).
    wizard: Option<usize>,
    /// A track being renamed, and the text so far.
    rename: Option<(u64, String)>,
    /// A preset name being typed.
    save_as: Option<String>,
    /// The shortcut waiting for a key in the settings.
    rebinding: Option<Action>,
    /// A short message under the status (and when it was shown).
    message: Option<(String, Instant)>,
    last_page: Instant,
}

impl NiceEguiApp for SStackEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        if !read(&self.reg.settings).wizard_done && !cfg!(debug_assertions) {
            self.wizard = Some(0);
        }
        Ok(())
    }

    fn track_info_changed(&mut self, info: TrackInfo) {
        *lock(&self.slot.host_name) = Some(info.name().to_owned());
        self.reg.wake();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, BG);
        if !self.slot.joined.load(Ordering::Relaxed) {
            ui.painter().text(full.center(), Align2::CENTER_CENTER, "This session already has 16 tracks.\nRemove S-Stack from this track, or from another one to make room.\nUntil then this track plays unprocessed.", font(15.0), TEXT);
            ui.ctx().request_repaint_after(Duration::from_millis(500));
            return;
        }
        let rows = self.rows();
        let playing = self.reg.playing.load(Ordering::Relaxed);
        if playing {
            self.cursor = Some(self.reg.playhead());
        }

        let list_open = read(&self.reg.globals).list_open;
        let top = Rect::from_min_size(full.min, vec2(full.width(), TOP));
        let list_w = if list_open { LIST_W } else { 0.0 };
        let body_top = top.bottom() + RULER;
        let lanes_left = full.left() + list_w + CTRL_W;
        let lanes = Rect::from_min_max(pos2(lanes_left, body_top), pos2(full.right() - GUTTER, full.bottom() - HSCROLL));

        self.top_bar(ui, top, &rows);
        let rows = self.layout(rows, lanes);
        self.fit_once(&rows, lanes);
        #[cfg(debug_assertions)]
        self.screenshot_setup(&rows, lanes);
        self.ruler(ui, Rect::from_min_max(pos2(lanes.left(), top.bottom()), pos2(lanes.right(), body_top)), lanes);
        self.header_row(ui, Rect::from_min_max(pos2(full.left(), top.bottom()), pos2(lanes.left(), body_top)));
        if list_open {
            self.track_list(ui, Rect::from_min_max(pos2(full.left(), body_top), pos2(full.left() + LIST_W, full.bottom())), &rows);
        }
        self.lanes(ui, lanes, &rows);
        self.controls(ui, Rect::from_min_max(pos2(full.left() + list_w, body_top), pos2(lanes.left(), full.bottom())), &rows);
        self.gutter(ui, Rect::from_min_max(pos2(lanes.right(), body_top), pos2(full.right(), full.bottom() - HSCROLL)), &rows, lanes);
        self.hscroll(ui, Rect::from_min_max(pos2(lanes.left(), full.bottom() - HSCROLL), pos2(lanes.right(), full.bottom())), &rows, lanes);
        self.popups(ui, &rows);
        self.windows(ui, &rows);
        self.notices(ui, lanes);
        self.keys(ui, &rows);
        self.follow_playhead(lanes, playing);
        // Drag to resize; double-click for the default size
        nice_plug_egui::resizable_window::corner(ui, "s_stack", vec2(900.0, 520.0));

        let busy = self.reg.busy.load(Ordering::Relaxed);
        let fast = playing || busy || self.drag.is_some();
        ui.ctx().request_repaint_after(Duration::from_millis(if fast { 30 } else { 250 }));
    }
}

impl SStackEditor {
    /// Debug builds only: `FP_SHOT` opens a window or popup on the demo session once it has
    /// audio (for the manual's screenshots): settings, presets, wizard, panel, region, role.
    #[cfg(debug_assertions)]
    fn screenshot_setup(&mut self, rows: &[Row], lanes: Rect) {
        static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let Some(shot) = std::env::var_os("FP_SHOT") else { return };
        if !self.view.fitted || DONE.swap(true, Ordering::Relaxed) {
            return;
        }
        let find = |name: &str| rows.iter().find(|r| r.st.name == name);
        match shot.to_str() {
            Some("settings") => self.settings_open = true,
            Some("presets") => self.presets_open = true,
            Some("wizard") => self.wizard = Some(2),
            Some("panel") => {
                if let Some(r) = find("Double 1") {
                    self.popup = Some(Popup::TrackPanel(r.st.uid, pos2(lanes.left() - CTRL_W / 2.0 - 15.0, r.rect.top() + 86.0)));
                }
            }
            Some("region") => {
                if let Some(r) = find("Harmony Dbl") {
                    self.popup = Some(Popup::Region { uid: r.st.uid, idx: 1, right: false, at: pos2(self.x_of(5.0, lanes) + 2.0, r.rect.top() + 23.0) });
                }
            }
            Some("role") => {
                if let Some(r) = find("Double 2") {
                    self.popup = Some(Popup::Role(r.st.uid, pos2(lanes.left() - CTRL_W + 30.0, r.rect.top() + 3.0)));
                }
            }
            _ => {}
        }
    }

    fn rows(&self) -> Vec<Row> {
        self.reg
            .tracks()
            .into_iter()
            .map(|slot| {
                let st = read(&slot.state).clone();
                let take = read(&slot.take_peaks).clone();
                let out = read(&slot.out_peaks).clone();
                let (map, missing) = {
                    let info = lock(&slot.info);
                    (info.map.clone(), info.missing)
                };
                let own = slot.instance == self.slot.instance;
                Row { st, take, out, map, missing, own, rect: Rect::NOTHING }
            })
            .collect()
    }

    /// Places the visible tracks' lanes (scrolled).
    fn layout(&mut self, mut rows: Vec<Row>, lanes: Rect) -> Vec<Row> {
        let total: f32 = rows.iter().filter(|r| r.st.visible).map(|r| r.st.height + LANE_GAP).sum();
        self.view.scroll_y = self.view.scroll_y.clamp(0.0, (total - lanes.height()).max(0.0));
        let mut y = lanes.top() - self.view.scroll_y;
        for r in rows.iter_mut() {
            if !r.st.visible {
                continue;
            }
            r.rect = Rect::from_min_size(pos2(lanes.left(), y), vec2(lanes.width(), r.st.height));
            y += r.st.height + LANE_GAP;
        }
        rows
    }

    /// Zooms to the whole session the first time there's audio.
    fn fit_once(&mut self, rows: &[Row], lanes: Rect) {
        if self.view.fitted {
            return;
        }
        if let Some((a, b)) = self.extent(rows) {
            let len = (b - a).max(1.0);
            self.view.left = (a - len * 0.03).max(0.0);
            self.view.spp = len * 1.06 / lanes.width().max(100.0) as f64;
            self.view.fitted = true;
        }
    }

    /// The first and last second with captured audio in the session.
    fn extent(&self, rows: &[Row]) -> Option<(f64, f64)> {
        let rate = self.rate();
        rows.iter().filter_map(|r| r.take.as_ref()).map(|p| (p.start as f64 / rate, (p.start + p.len) as f64 / rate)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    fn rate(&self) -> f64 {
        self.reg.sample_rate.load(Ordering::Relaxed).max(1.0) as f64
    }

    fn x_of(&self, t: f64, lanes: Rect) -> f32 {
        lanes.left() + ((t - self.view.left) / self.view.spp) as f32
    }

    fn t_of(&self, x: f32, lanes: Rect) -> f64 {
        self.view.left + (x - lanes.left()) as f64 * self.view.spp
    }

    /// Zooms by `factor` (above 1 zooms out) keeping time `anchor` at its place.
    fn zoom(&mut self, factor: f64, anchor: f64) {
        let spp = (self.view.spp * factor).clamp(1e-5, 0.5);
        self.view.left = (anchor - (anchor - self.view.left) * spp / self.view.spp).max(0.0);
        self.view.spp = spp;
    }

    fn follow_playhead(&mut self, lanes: Rect, playing: bool) {
        if !playing || read(&self.reg.settings).playhead != crate::settings::PlayheadMode::Page || self.drag.is_some() {
            return;
        }
        let t = self.reg.playhead();
        let width = lanes.width() as f64 * self.view.spp;
        if t > self.view.left + width || t < self.view.left {
            self.view.left = (t - width * 0.02).max(0.0);
            self.last_page = Instant::now();
        }
    }

    /// Records an undo step, then changes a track.
    fn edit(&self, uid: u64, f: impl FnOnce(&mut TrackState)) {
        self.reg.checkpoint();
        self.reg.edit_track(uid, f);
    }

    fn say(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }

    /// The time the timeline commands act at: the cursor, else the playhead.
    fn cursor_time(&self) -> f64 {
        self.cursor.unwrap_or_else(|| self.reg.playhead())
    }

    fn keys(&mut self, ui: &mut egui::Ui, rows: &[Row]) {
        if ui.ctx().memory(|m| m.focused().is_some()) || self.rename.is_some() || self.save_as.is_some() {
            return;
        }
        let events: Vec<(egui::Key, egui::Modifiers)> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, repeat: false, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, m) in events {
            if let Some(a) = self.rebinding.take() {
                if key != egui::Key::Escape {
                    let mut s = crate::session::write(&self.reg.settings);
                    if let Some(entry) = s.shortcuts.iter_mut().find(|(x, _)| *x == a) {
                        entry.1 = crate::settings::Shortcut { key: key.name().to_owned(), ctrl: m.command, shift: m.shift, alt: m.alt };
                    }
                    drop(s);
                    self.reg.save_settings();
                }
                continue;
            }
            if m.command && key == egui::Key::Z {
                if m.shift { self.reg.redo() } else { self.reg.undo() }
                continue;
            }
            if m.command && key == egui::Key::Y {
                self.reg.redo();
                continue;
            }
            if key == egui::Key::Delete || key == egui::Key::Backspace {
                self.delete_item();
                continue;
            }
            if key == egui::Key::Escape {
                self.popup = None;
                self.selection = None;
                self.item = None;
                continue;
            }
            let action = {
                let s = read(&self.reg.settings);
                Action::ALL.into_iter().find(|a| s.shortcut(*a).is_some_and(|sc| sc.matches(key, m)))
            };
            if let Some(a) = action {
                self.act(a, rows, ui.max_rect());
            }
        }
    }

    /// Runs a timeline command.
    fn act(&mut self, a: Action, rows: &[Row], area: Rect) {
        let target = self.selection.map(|(uid, _)| uid).or(self.selected_track);
        let row = target.and_then(|uid| rows.iter().find(|r| r.st.uid == uid));
        match a {
            Action::ZoomIn => self.zoom(0.7, self.cursor.unwrap_or(self.view.left + self.view.spp * area.width() as f64 * 0.5)),
            Action::ZoomOut => self.zoom(1.0 / 0.7, self.cursor.unwrap_or(self.view.left + self.view.spp * area.width() as f64 * 0.5)),
            Action::Ignore => self.span_from_selection(rows, SpanKind::Ignore),
            Action::Bypass => self.span_from_selection(rows, SpanKind::Bypass),
            Action::Marker => match row {
                Some(r) if !r.st.is_ref() => self.add_marker(r, self.cursor_time()),
                _ => self.say("Select a sync track for the marker"),
            },
            Action::Split => match row {
                Some(r) if !r.st.is_ref() => {
                    let t = self.cursor_time();
                    self.edit(r.st.uid, |s| {
                        s.split_at(t);
                    });
                }
                _ => self.say("Select a sync track to split"),
            },
            Action::Capture => {
                if let Some(r) = row {
                    let on = !r.st.capture;
                    self.edit(r.st.uid, |s| s.capture = on);
                }
            }
        }
    }

    /// Turns the selection into an ignored (REF) or bypassed (sync) stretch.
    fn span_from_selection(&mut self, rows: &[Row], kind: SpanKind) {
        let Some((uid, span)) = self.selection else {
            self.say("Drag across a track first to select a stretch");
            return;
        };
        let Some(r) = rows.iter().find(|r| r.st.uid == uid) else { return };
        match (kind, r.st.is_ref()) {
            (SpanKind::Ignore, false) => return self.say("Ignore works on REF tracks (use Bypass on sync tracks)"),
            (SpanKind::Bypass, true) => return self.say("Bypass works on sync tracks (use Ignore on REF tracks)"),
            _ => {}
        }
        let mut overlapped = false;
        self.edit(uid, |s| {
            let list = if kind == SpanKind::Ignore { &mut s.ignore } else { &mut s.bypass };
            overlapped = crate::model::add_span(list, span);
        });
        if overlapped && read(&self.reg.settings).overlap_warning {
            self.reg.notify("overlap", "The new selection overlapped another and they were merged into one.");
        }
        self.selection = None;
    }

    /// Adds a sync marker at `t` (the track must be in sync).
    fn add_marker(&mut self, r: &Row, t: f64) {
        let Some(map) = &r.map else {
            return self.say("Sync markers need the track to be in sync first");
        };
        let f = breakers_dsp::stack::FRAME_RATE as f64;
        let src = breakers_dsp::stack::at_frame(map, (t * f) as f32) as f64 / f;
        let border = crate::model::marker_border(0.0);
        let id = crate::model::new_id();
        self.edit(r.st.uid, |s| s.markers.push(crate::model::Marker { id, src, at: t, home: t, left: border, right: border }));
        self.item = Some(Item::Marker(r.st.uid, id));
    }

    fn delete_item(&mut self) {
        let Some(item) = self.item.take() else { return };
        match item {
            Item::Marker(uid, id) => self.edit(uid, |s| s.markers.retain(|m| m.id != id)),
            Item::Ignore(uid, i) => self.edit(uid, |s| {
                if i < s.ignore.len() {
                    s.ignore.remove(i);
                }
            }),
            Item::Bypass(uid, i) => self.edit(uid, |s| {
                if i < s.bypass.len() {
                    s.bypass.remove(i);
                }
            }),
            Item::Split(uid, i) => self.edit(uid, |s| s.remove_split(i)),
        }
    }
}

/// mm:ss.cc
fn clock(t: f64) -> String {
    let t = t.max(0.0);
    let m = (t / 60.0).floor();
    format!("{:02}:{:05.2}", m as u64, t - m * 60.0)
}

/// Text color on a group color.
fn ink_on(c: Color32) -> Color32 {
    if (c.r() as u32 + c.g() as u32 + c.b() as u32) > 420 { Color32::from_rgb(20, 16, 12) } else { TEXT }
}
