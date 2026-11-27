//! Graph mode: track a performance, then draw and edit the correction objects over its pitch.
//!
//! The main graph shows pitch lanes (or lines) on a keyboard, the tracked waveform, the detected
//! pitch (red), the objects (notes, and curves and lines in blue), the output pitch (green), any
//! time ranges, the playhead and the cursor. Times are hops of the tracked data; with time edits
//! everything is drawn where it now plays.

use super::{note_label, Ctx};
use crate::engine::{TRACK_OFF, TRACK_PITCH, TRACK_PITCH_TIME};
use crate::graph_doc::{GraphDoc, Prefs};
use crate::params::VocalPitchProParams;
use aldebaran_dsp::graph::{curves_from_audio, curves_from_auto, notes_from_audio, notes_from_midi, Object, Shape};
use aldebaran_dsp::notes::{NoteState, Targets};
use aldebaran_dsp::warp::{Warp, WarpError};
use aldebaran_kit::canvas::Canvas;
use aldebaran_kit::draw::{arc, panel, pill};
use aldebaran_kit::theme::{self, mix, with_alpha};
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Shape as EShape, Stroke, StrokeKind, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::Enum;
use std::sync::atomic::Ordering;

/// Main graph: keyboard column, ruler and plot (design units).
const KEYS_X: f32 = 8.0;
const PLOT_X: f32 = 64.0;
const PLOT_R: f32 = 1192.0;
const RULER_Y: f32 = 182.0;
const PLOT_Y: f32 = 202.0;
const PLOT_B: f32 = 636.0;
const WAVE_Y: f32 = 642.0;
const WAVE_B: f32 = 704.0;
const INFO_Y: f32 = 710.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    Line,
    Curve,
    Note,
    #[default]
    Arrow,
    Range,
    Split,
    Zoom,
    Hand,
    Point,
    Region,
}

const TOOLS: [(Tool, &str, &str); 10] = [
    (Tool::Line, "Line", "Line tool (1): click anchor points; double-click or Esc to finish, Backspace removes the last. Alt keeps a segment level."),
    (Tool::Curve, "Curve", "Curve tool (2): drag to draw a freehand curve."),
    (Tool::Note, "Note", "Note tool (3): drag along a lane to draw a note."),
    (Tool::Arrow, "Arrow", "Arrow tool (4): select, move, stretch note ends, drag anchors; drag on empty space to select by time. Alt+drag moves in time too; double-click a line adds or removes an anchor."),
    (Tool::Range, "Range", "Range tool (5): select a stretch of time; Create Curves and Create Notes then work only there. Double-click selects everything."),
    (Tool::Split, "Split", "Split tool (6): click an object to cut it in two."),
    (Tool::Zoom, "Zoom", "Zoom tool (7): click to zoom in (Alt+click out), or drag around an area."),
    (Tool::Hand, "Hand", "Hand tool (8): drag to move the view. Ctrl+Shift switches to it while held."),
    (Tool::Point, "Point", "Point tool (9): drag to select a range of tracked audio, then drag inside it to move one moment earlier or later (Pitch & Time tracking only)."),
    (Tool::Region, "Region", "Region tool (0): select a range, then a region inside it, then drag the region to move it in time (Pitch & Time tracking only)."),
];

#[derive(Clone, Default)]
enum Drag {
    #[default]
    None,
    Move { start: (f64, f32), orig: Vec<Object>, time: bool },
    Resize { id: u64, left: bool, orig: Object },
    Anchor { id: u64, idx: usize, orig: Object },
    Select { from: f64 },
    Range { from: f64 },
    Pan { t0: f64, p_top: f32, at: Pos2 },
    ZoomBox { from: Pos2 },
    DrawNote { from: f64, pitch: f32 },
    DrawCurve { pts: Vec<(f64, f32)> },
    Point { from: f64 },
    RegionMove { from: f64 },
}

pub struct GraphView {
    t0: f64,
    hpp: f64,
    p_top: f32,
    spp: f32,
    fitted: bool,
    tool: Tool,
    selected: Vec<u64>,
    range: Option<(f64, f64)>,
    region: Option<(f64, f64)>,
    drag: Drag,
    line: Option<Vec<(f64, f32)>>,
    undo_stack: Vec<(Vec<Object>, Warp)>,
    redo_stack: Vec<(Vec<Object>, Warp)>,
    clipboard: Vec<Object>,
    zooms: [Option<(f64, f64, f32, f32)>; 4],
    cursor: Option<(f64, f32)>,
    menu: Option<&'static str>,
    tie: bool,
    pass: bool,
    notice: Option<(&'static str, f32)>,
}

impl Default for GraphView {
    fn default() -> Self {
        Self {
            t0: 0.0,
            hpp: 2.0,
            p_top: 72.0,
            spp: 0.06,
            fitted: false,
            tool: Tool::Arrow,
            selected: Vec::new(),
            range: None,
            region: None,
            drag: Drag::None,
            line: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            clipboard: Vec::new(),
            zooms: [None; 4],
            cursor: None,
            menu: None,
            tie: false,
            pass: false,
            notice: None,
        }
    }
}

fn targets_of(p: &VocalPitchProParams) -> Targets {
    let key = p.key.value().to_index() as u8;
    Targets::from_scale_edits(key, p.scale.value().scale(), |pc| p.degree(pc), |n| p.key_override(n))
}

/// A small knob for a plain value; returns the new value while it's dragged or scrolled.
#[allow(clippy::too_many_arguments)]
fn value_knob(ui: &mut Ui, cv: &Canvas, x: f32, y: f32, r: f32, v: f32, lo: f32, hi: f32, label: &str, text: String, enabled: bool) -> (egui::Response, Option<f32>) {
    let rect = cv.r(x - r - 4.0, y - r - 2.0, 2.0 * r + 8.0, 2.0 * r + 22.0);
    let resp = ui.interact(rect, ui.scope_id().with(("vknob", label)), if enabled { Sense::click_and_drag() } else { Sense::hover() });
    let mut out = None;
    let norm = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    if enabled {
        let fine = if ui.input(|i| i.modifiers.shift) { 0.15 } else { 1.0 };
        if resp.dragged() {
            out = Some(lo + (norm - resp.drag_delta().y / cv.len(160.0) * fine).clamp(0.0, 1.0) * (hi - lo));
        }
        if resp.hovered() {
            let s = ui.input(|i| i.smooth_scroll_delta.y);
            if s.abs() > 0.5 {
                out = Some(lo + (norm + s.signum() * 0.01 * fine).clamp(0.0, 1.0) * (hi - lo));
            }
        }
    }
    let painter = ui.painter();
    let c = cv.p(x, y);
    let rad = cv.len(r);
    let start = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    painter.add(EShape::line(arc(c, rad, start, start + sweep), Stroke::new(cv.len(3.0), theme::DISPLAY_BG)));
    if enabled {
        painter.add(EShape::line(arc(c, rad, start, start + norm * sweep), Stroke::new(cv.len(3.0), theme::GOLD)));
    }
    painter.circle_filled(c, rad * 0.65, theme::PANEL_HI);
    painter.text(cv.p(x, y - r - 7.0), Align2::CENTER_BOTTOM, label, cv.font(9.5), if enabled { theme::TEXT_DIM } else { theme::TEXT_FAINT });
    painter.text(cv.p(x, y + r + 9.0), Align2::CENTER_CENTER, if enabled { text } else { "–".into() }, cv.mono(9.5), if enabled { theme::TEXT } else { theme::TEXT_FAINT });
    (resp, out)
}

impl GraphView {
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn snapshot(&mut self, doc: &GraphDoc) {
        self.undo_stack.push((doc.objects.clone(), doc.warp.clone()));
        if self.undo_stack.len() > 99 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, p: &VocalPitchProParams) {
        if let (Some(prev), Ok(mut doc)) = (self.undo_stack.pop(), p.graph.write()) {
            self.redo_stack.push((std::mem::replace(&mut doc.objects, prev.0), std::mem::replace(&mut doc.warp, prev.1)));
            doc.touch();
        }
    }

    pub fn redo(&mut self, p: &VocalPitchProParams) {
        if let (Some(next), Ok(mut doc)) = (self.redo_stack.pop(), p.graph.write()) {
            self.undo_stack.push((std::mem::replace(&mut doc.objects, next.0), std::mem::replace(&mut doc.warp, next.1)));
            doc.touch();
        }
    }

    // ---- Coordinates (design units) ----

    fn x_of(&self, t: f64) -> f32 {
        PLOT_X + ((t - self.t0) / self.hpp) as f32
    }

    fn t_of(&self, x: f32) -> f64 {
        self.t0 + (x - PLOT_X) as f64 * self.hpp
    }

    fn y_of(&self, p: f32) -> f32 {
        PLOT_Y + (self.p_top - p) / self.spp
    }

    fn p_of(&self, y: f32) -> f32 {
        self.p_top - (y - PLOT_Y) * self.spp
    }

    /// Where source hop `t` plays (time edits), in hops.
    fn disp(doc: &GraphDoc, t: f64) -> f64 {
        if doc.time_enabled && !doc.warp.anchors.is_empty() {
            doc.warp.unmap(t * doc.hop.max(1) as f64) / doc.hop.max(1) as f64
        } else {
            t
        }
    }

    /// The source hop that plays at output hop `t`.
    fn src(doc: &GraphDoc, t: f64) -> f64 {
        if doc.time_enabled && !doc.warp.anchors.is_empty() {
            doc.warp.map(t * doc.hop.max(1) as f64) / doc.hop.max(1) as f64
        } else {
            t
        }
    }

    fn fit(&mut self, doc: &GraphDoc, playhead_hop: f64) {
        let span = PLOT_R - PLOT_X;
        if doc.track.is_empty() {
            self.t0 = playhead_hop - 200.0;
            self.hpp = 2.0;
            self.p_top = 70.0;
        } else {
            let (a, b) = (doc.track.start as f64, doc.track.end() as f64);
            // At least about seven seconds on screen (a pass that has only just started)
            self.hpp = ((b - a) / span as f64 * 1.05).max(2.0);
            self.t0 = a - (b - a) * 0.02;
            let voiced: Vec<f32> = doc.track.pitch.iter().copied().filter(|p| p.is_finite()).collect();
            if !voiced.is_empty() {
                let (lo, hi) = voiced.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
                self.spp = ((hi - lo + 6.0) / (PLOT_B - PLOT_Y)).clamp(0.02, 0.2);
                self.p_top = hi + 3.0;
            }
        }
        self.fitted = true;
    }

    pub fn show(&mut self, ui: &mut Ui, c: &mut Ctx, gui: &GuiContext) {
        let _ = gui;
        let cv = c.cv;
        let p = c.params;
        let prefs = p.prefs.read().map(|x| x.clone()).unwrap_or_default();
        let hop_samples = c.shared.hop.load(Ordering::Relaxed).max(1) as f64;
        let sr = c.shared.sample_rate.load(Ordering::Relaxed);
        let playhead_hop = c.shared.playhead.load(Ordering::Relaxed) as f64 / hop_samples;
        let playing = c.shared.playing.load(Ordering::Relaxed);
        if let Some((_, left)) = self.notice.as_mut() {
            *left -= c.dt;
            if *left <= 0.0 {
                self.notice = None;
            }
        }

        // After a tracking pass: objects for what was tracked, by preference
        let tracking = c.shared.tracking.load(Ordering::Relaxed) != TRACK_OFF;
        if tracking && playing {
            self.pass = true;
        } else if self.pass && !playing {
            self.pass = false;
            self.after_tracking(p, &prefs, sr);
            self.fitted = false;
        }

        {
            let doc = p.graph.read().unwrap_or_else(|e| e.into_inner());
            if !self.fitted && !doc.track.is_empty() {
                self.fit(&doc, playhead_hop);
            } else if !self.fitted && doc.track.is_empty() {
                self.fit(&doc, playhead_hop);
                self.fitted = false;
            }
        }
        // Follow the playhead
        if playing && prefs.auto_scroll && !matches!(self.drag, Drag::Pan { .. }) {
            let span = (PLOT_R - PLOT_X) as f64 * self.hpp;
            if prefs.page_scroll {
                if playhead_hop > self.t0 + span || playhead_hop < self.t0 {
                    self.t0 = playhead_hop;
                }
            } else {
                self.t0 = playhead_hop - span * 0.5;
            }
        }

        self.toolbar(ui, c, &prefs, sr);
        self.main_graph(ui, c, &prefs, playhead_hop, hop_samples, sr);
        if prefs.show_wave_graph {
            self.waveform(ui, c, playhead_hop, prefs.waveform_dual);
        }
        if prefs.info_bar {
            self.info_bar(ui, c, &prefs, playhead_hop, hop_samples, sr);
        }
        if let Some((text, _)) = self.notice {
            let r = cv.r(420.0, 210.0, 360.0, 28.0);
            ui.painter().rect_filled(r, cv.len(8.0), with_alpha(theme::GOLD, 0.92));
            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, cv.font(12.0), theme::BG);
        }
        // Tone while dragging a note
        let tone = match (&self.drag, prefs.play_tone) {
            (Drag::Move { orig, .. }, true) => {
                let doc = p.graph.read().unwrap_or_else(|e| e.into_inner());
                orig.first().and_then(|o| doc.objects.iter().find(|x| x.id == o.id)).and_then(|o| if let Shape::Note { pitch } = o.shape { Some(pitch) } else { None })
            }
            _ => None,
        };
        let a4 = aldebaran_dsp::notes::a4_for_detune(p.detune.value());
        c.shared.tone_hz.store(tone.map_or(f32::NAN, |n| aldebaran_dsp::notes::midi_to_hz(n, a4)), Ordering::Relaxed);
    }

    fn after_tracking(&mut self, p: &VocalPitchProParams, prefs: &Prefs, sr: f32) {
        if prefs.after_tracking == 3 {
            return;
        }
        let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
        if doc.track.is_empty() {
            return;
        }
        let hop_s = doc.hop.max(1) as f32 / sr;
        let mut id = doc.next_id;
        let (a, b) = (doc.track.start, doc.track.end());
        let made = match prefs.after_tracking {
            0 => notes_from_audio(&doc.track, a, b, prefs.density, &targets_of(p), &prefs.defaults, hop_s, &mut id),
            1 => curves_from_audio(&doc.track, a, b, &prefs.defaults, &mut id),
            _ => {
                let s = crate::tuner_settings(p).correct;
                curves_from_auto(&doc.track, a, b, &s, &targets_of(p), hop_s, &mut id)
            }
        };
        // Only where nothing has been drawn yet
        let fresh: Vec<Object> = made.into_iter().filter(|o| !doc.objects.iter().any(|e| e.start < o.end && e.end > o.start)).collect();
        if !fresh.is_empty() {
            self.undo_stack.push((doc.objects.clone(), doc.warp.clone()));
            doc.objects.extend(fresh);
            doc.next_id = id;
            doc.touch();
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, c: &mut Ctx, prefs: &Prefs, sr: f32) {
        let cv = c.cv;
        let p = c.params;
        panel(ui, &cv, Rect::from_min_size(pos2(8.0, 128.0), vec2(1184.0, 50.0)));
        let state = c.shared.tracking.load(Ordering::Relaxed);
        let classic = !c.modern();
        for (i, (s, text)) in [(TRACK_PITCH, "Track Pitch"), (TRACK_PITCH_TIME, "Pitch & Time")].into_iter().enumerate() {
            let on = state == s;
            let enabled = s != TRACK_PITCH_TIME || !classic;
            let r = pill(ui, &cv, 14.0, 132.0 + i as f32 * 22.0, 98.0, 20.0, on, text, theme::WARN, enabled);
            if r.clicked() {
                c.shared.tracking.store(if on { TRACK_OFF } else { s }, Ordering::Relaxed);
            }
            c.hint(&r, "Track Pitch: arm, then play the host: the pitch is read into the graph. Pitch & Time also records the audio so its timing can be edited.");
        }
        let r = pill(ui, &cv, 118.0, 132.0, 104.0, 20.0, self.menu == Some("curves"), "Create Curves", theme::INPUT, true);
        if r.clicked() {
            self.menu = if self.menu == Some("curves") { None } else { Some("curves") };
        }
        c.hint(&r, "Create Curves from the tracked pitch, or from what Auto mode would do with its current settings (within the Range, if one is selected).");
        let r = pill(ui, &cv, 118.0, 154.0, 104.0, 20.0, self.menu == Some("notes"), "Create Notes", theme::INPUT, true);
        if r.clicked() {
            self.menu = if self.menu == Some("notes") { None } else { Some("notes") };
        }
        c.hint(&r, "Create Notes from the tracked pitch (see Density) or from MIDI recorded while tracking.");
        let (r, v) = value_knob(ui, &cv, 248.0, 155.0, 11.0, prefs.density, 0.0, 1.0, "Density", format!("{:.0}", prefs.density * 100.0), true);
        if let Some(v) = v {
            if let Ok(mut pr) = p.prefs.write() {
                pr.density = v;
            }
        }
        c.hint(&r, "Density: how readily a change of pitch starts a new note when creating notes.");

        // Tools
        for (i, (tool, name, help)) in TOOLS.iter().enumerate() {
            let x = 278.0 + i as f32 * 50.0 + if i >= 8 { 10.0 } else { 0.0 };
            let time_tool = matches!(tool, Tool::Point | Tool::Region);
            let r = pill(ui, &cv, x, 140.0, 46.0, 26.0, self.tool == *tool, name, if time_tool { theme::GOLD } else { theme::ACCENT }, !(time_tool && classic));
            if r.clicked() {
                self.tool = *tool;
                self.line = None;
                self.range = None;
                self.region = None;
            }
            c.hint(&r, help);
        }
        // Nudge
        for (i, (text, d)) in [("+1¢", 0.01f32), ("-1¢", -0.01)].into_iter().enumerate() {
            let r = pill(ui, &cv, 798.0, 132.0 + i as f32 * 22.0, 40.0, 20.0, false, text.trim_end_matches('¢'), theme::ACCENT, !self.selected.is_empty());
            if r.clicked() || (r.is_pointer_button_down_on() && ui.input(|i| i.pointer.press_start_time().is_some_and(|t| i.time - t > 0.4))) {
                self.edit(p, |doc, sel| {
                    for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id)) {
                        o.shift(0.0, d);
                    }
                });
            }
            c.hint(&r, "Nudge the selected objects up or down by one cent (hold to keep moving).");
        }

        // Per-object controls
        let first = {
            let doc = p.graph.read().unwrap_or_else(|e| e.into_inner());
            doc.objects.iter().find(|o| self.selected.contains(&o.id)).cloned()
        };
        let has = first.is_some();
        let f = first.unwrap_or(Object { id: 0, start: 0.0, end: 0.0, shape: Shape::Note { pitch: 0.0 }, retune_ms: 0.0, vibrato: 0.0, formant: 0.0 });
        let (r1, v1) = value_knob(ui, &cv, 870.0, 155.0, 11.0, f.retune_ms, 0.0, 400.0, "Retune", format!("{:.0}", f.retune_ms), has);
        let (r2, v2) = value_knob(ui, &cv, 920.0, 155.0, 11.0, f.vibrato, -1.0, 1.0, "Vibrato", format!("{:+.0}", f.vibrato * 100.0), has);
        let (r3, v3) = value_knob(ui, &cv, 970.0, 155.0, 11.0, f.formant, -6.0, 6.0, "Formant", format!("{:+.1}", f.formant), has && !classic);
        c.hint(&r1, "Retune Speed of the selected objects (hold R and drag or scroll in the graph).");
        c.hint(&r2, "Vibrato of the selected objects: less or more of the singer's own (hold V).");
        c.hint(&r3, "Formant of the selected objects, in semitones (hold F).");
        let started = r1.drag_started() || r2.drag_started() || r3.drag_started();
        if started {
            let doc = p.graph.read().unwrap_or_else(|e| e.into_inner()).clone();
            self.snapshot(&doc);
        }
        if v1.is_some() || v2.is_some() || v3.is_some() {
            let sel = self.selected.clone();
            let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
            for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id)) {
                if let Some(v) = v1 {
                    o.retune_ms = v;
                }
                if let Some(v) = v2 {
                    o.vibrato = v;
                }
                if let Some(v) = v3 {
                    o.formant = v;
                }
            }
            doc.touch();
        }

        // Selection tools
        let buttons = ["Select All", "Clear", "Copy", "Cut", "Paste"];
        for (i, text) in buttons.into_iter().enumerate() {
            let (x, y) = (1004.0 + (i % 3) as f32 * 62.0, 132.0 + (i / 3) as f32 * 22.0);
            let enabled = match i {
                2 | 3 => !self.selected.is_empty(),
                4 => !self.clipboard.is_empty(),
                _ => true,
            };
            let r = pill(ui, &cv, x, y, 58.0, 20.0, i == 1 && self.menu == Some("clear"), text, theme::ACCENT, enabled);
            if r.clicked() {
                match i {
                    0 => self.select_all(p),
                    1 => self.menu = if self.menu == Some("clear") { None } else { Some("clear") },
                    2 => self.copy(p, false),
                    3 => self.copy(p, true),
                    _ => self.paste(p),
                }
            }
            c.hint(&r, "Select all objects, clear objects or time edits, copy, cut, and paste at the cursor.");
        }
        self.menus(ui, c, prefs, sr);
    }

    fn menus(&mut self, ui: &mut Ui, c: &mut Ctx, prefs: &Prefs, sr: f32) {
        let Some(which) = self.menu else { return };
        let cv = c.cv;
        let p = c.params;
        let (anchor, items): (Pos2, &[&str]) = match which {
            "curves" => (cv.p(118.0, 154.0), &["From Audio", "From Auto Mode"]),
            "notes" => (cv.p(118.0, 176.0), &["From Audio", "From MIDI"]),
            _ => (cv.p(1066.0, 154.0), &["Pitch Correction Objects", "Time Changes", "Both Pitch and Time", "All Data (cannot undo)"]),
        };
        let mut chosen = None;
        let area = egui::Area::new(egui::Id::unique(("graph_menu", which))).fixed_pos(anchor).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                for (i, item) in items.iter().enumerate() {
                    if ui.button(*item).clicked() {
                        chosen = Some(i);
                    }
                }
            });
        });
        if let Some(i) = chosen {
            self.menu = None;
            match which {
                "curves" | "notes" => self.create(p, prefs, sr, which == "notes", i == 1),
                _ => {
                    let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
                    if i < 3 {
                        self.undo_stack.push((doc.objects.clone(), doc.warp.clone()));
                    } else {
                        self.undo_stack.clear();
                        self.redo_stack.clear();
                    }
                    doc.clear(i == 0 || i == 2, i == 1 || i == 2, i == 3);
                    self.selected.clear();
                }
            }
        } else if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|q| !area.response.rect.contains(q) && q.y > cv.p(0.0, 180.0).y) {
            self.menu = None;
        }
    }

    fn create(&mut self, p: &VocalPitchProParams, prefs: &Prefs, sr: f32, notes: bool, second: bool) {
        let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
        if doc.track.is_empty() {
            self.notice = Some(("Track some pitch first (Track Pitch, then play)", 3.0));
            return;
        }
        let hop_s = doc.hop.max(1) as f32 / sr;
        let (a, b) = self.range.map_or((doc.track.start, doc.track.end()), |(a, b)| (Self::src(&doc, a).floor() as i64, Self::src(&doc, b).ceil() as i64));
        let mut id = doc.next_id;
        let made = match (notes, second) {
            (false, false) => curves_from_audio(&doc.track, a, b, &prefs.defaults, &mut id),
            (false, true) => curves_from_auto(&doc.track, a, b, &crate::tuner_settings(p).correct, &targets_of(p), hop_s, &mut id),
            (true, false) => notes_from_audio(&doc.track, a, b, prefs.density, &targets_of(p), &prefs.defaults, hop_s, &mut id),
            (true, true) => notes_from_midi(&doc.midi, a, b, &prefs.defaults, &mut id),
        };
        if made.is_empty() {
            self.notice = Some((if notes && second { "No MIDI was recorded there" } else { "Nothing pitched there" }, 2.5));
            return;
        }
        self.undo_stack.push((doc.objects.clone(), doc.warp.clone()));
        self.redo_stack.clear();
        // New objects replace what was there
        doc.objects.retain(|o| o.end < a as f64 || o.start > b as f64);
        self.selected = made.iter().map(|o| o.id).collect();
        doc.objects.extend(made);
        doc.next_id = id;
        doc.touch();
    }

    /// Applies an edit to the document (with an undo step) to the selection.
    fn edit(&mut self, p: &VocalPitchProParams, f: impl FnOnce(&mut GraphDoc, &[u64])) {
        let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
        self.undo_stack.push((doc.objects.clone(), doc.warp.clone()));
        if self.undo_stack.len() > 99 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        let sel = self.selected.clone();
        f(&mut doc, &sel);
        doc.touch();
    }

    fn select_all(&mut self, p: &VocalPitchProParams) {
        let doc = p.graph.read().unwrap_or_else(|e| e.into_inner());
        self.selected = doc.objects.iter().map(|o| o.id).collect();
    }

    fn copy(&mut self, p: &VocalPitchProParams, cut: bool) {
        {
            let doc = p.graph.read().unwrap_or_else(|e| e.into_inner());
            self.clipboard = doc.objects.iter().filter(|o| self.selected.contains(&o.id)).cloned().collect();
        }
        if cut {
            self.edit(p, |doc, sel| doc.objects.retain(|o| !sel.contains(&o.id)));
            self.selected.clear();
        }
    }

    fn paste(&mut self, p: &VocalPitchProParams) {
        if self.clipboard.is_empty() {
            return;
        }
        let at = self.cursor.map_or(self.t0 + 50.0 * self.hpp, |c| c.0);
        let first = self.clipboard.iter().map(|o| o.start).fold(f64::MAX, f64::min);
        let clip = self.clipboard.clone();
        let mut new_ids = Vec::new();
        self.edit(p, |doc, _| {
            let src_at = Self::src(doc, at);
            for mut o in clip {
                doc.next_id += 1;
                o.id = doc.next_id;
                o.shift(src_at - first, 0.0);
                // Pasted objects replace what they land on
                let (a, b) = (o.start, o.end);
                doc.objects.retain(|e| e.end < a || e.start > b);
                new_ids.push(o.id);
                doc.objects.push(o);
            }
        });
        self.selected = new_ids;
    }

    #[allow(clippy::too_many_arguments)]
    fn main_graph(&mut self, ui: &mut Ui, c: &mut Ctx, prefs: &Prefs, playhead: f64, hop_samples: f64, sr: f32) {
        let cv = c.cv;
        let p = c.params;
        let plot = cv.r(PLOT_X, PLOT_Y, PLOT_R - PLOT_X, PLOT_B - PLOT_Y);
        let outer = cv.r(KEYS_X, RULER_Y, PLOT_R - KEYS_X, PLOT_B - RULER_Y);
        ui.painter().rect_filled(outer, cv.len(6.0), theme::DISPLAY_BG);
        let clip = ui.painter().with_clip_rect(plot);
        let targets = targets_of(p);
        let flats = c.flats();
        let key = p.key.value().to_index() as i32;
        let detune = p.detune.value() / 100.0;

        // Lanes or lines
        let lo = self.p_of(PLOT_B).floor() as i32;
        let hi = self.p_of(PLOT_Y).ceil() as i32;
        for n in lo..=hi {
            let y0 = cv.p(0.0, self.y_of(n as f32 + 0.5 + detune)).y;
            let y1 = cv.p(0.0, self.y_of(n as f32 - 0.5 + detune)).y;
            let yc = cv.p(0.0, self.y_of(n as f32 + detune)).y;
            let in_scale = (0..128).contains(&n) && targets.states[n as usize] != NoteState::Removed;
            if prefs.pitch_lanes {
                let black = matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10);
                let fill = if !in_scale { theme::DISPLAY_BG } else if black { mix(theme::DISPLAY_BG, theme::PANEL, 0.7) } else { mix(theme::DISPLAY_BG, theme::PANEL_HI, 0.55) };
                clip.rect_filled(Rect::from_min_max(pos2(plot.left(), y0), pos2(plot.right(), y1)), 0.0, fill);
            } else if in_scale {
                clip.hline(plot.x_range(), yc, Stroke::new(1.0, theme::GRID));
            }
            if n.rem_euclid(12) == key.rem_euclid(12) {
                clip.hline(plot.x_range(), y1, Stroke::new(1.0, with_alpha(theme::GOLD, 0.25)));
            }
            // The keyboard column
            let kr = Rect::from_min_max(pos2(cv.p(KEYS_X, 0.0).x, y0), pos2(plot.left() - cv.len(2.0), y1));
            if kr.bottom() > plot.top() && kr.top() < plot.bottom() {
                let black = matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10);
                let kp = ui.painter().with_clip_rect(cv.r(KEYS_X, PLOT_Y, PLOT_X - KEYS_X, PLOT_B - PLOT_Y));
                kp.rect_filled(kr.shrink2(vec2(0.0, 0.5)), 1.0, if black { theme::PANEL_LO } else if in_scale { theme::TEXT_DIM } else { theme::PANEL_HI });
                let label = prefs.labels_all_keys || n.rem_euclid(12) == key.rem_euclid(12);
                if label && kr.height() > cv.len(7.0) {
                    let (name, oct) = note_label(n, flats);
                    kp.text(pos2(kr.right() - cv.len(3.0), kr.center().y), Align2::RIGHT_CENTER, format!("{name}{oct}"), cv.font((kr.height() / cv.scale * 0.8).clamp(6.0, 10.0)), if black { theme::TEXT_DIM } else { theme::BG });
                }
            }
        }

        let doc = p.graph.read().unwrap_or_else(|e| e.into_inner()).clone();
        let disp = |t: f64| Self::disp(&doc, t);
        // Time grid and ruler
        let seconds_per_hop = hop_samples / sr as f64;
        let tempo = c.shared.tempo.load(Ordering::Relaxed).max(1.0) as f64;
        let unit_hops = if prefs.bars_beats { 60.0 / tempo / seconds_per_hop } else { 1.0 / seconds_per_hop };
        let px_per_unit = unit_hops / self.hpp;
        let step = [0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0].into_iter().find(|s| s * px_per_unit > 70.0).unwrap_or(128.0);
        let first = (self.t0 / unit_hops / step).floor() as i64;
        let last = (self.t_of(PLOT_R) / unit_hops / step).ceil() as i64;
        let ruler = cv.r(PLOT_X, RULER_Y, PLOT_R - PLOT_X, PLOT_Y - RULER_Y - 2.0);
        ui.painter().rect_filled(ruler, 0.0, theme::PANEL_LO);
        let sig = c.shared.sig_num.load(Ordering::Relaxed).max(1) as f64;
        for k in first..=last {
            let t = k as f64 * step * unit_hops;
            let x = cv.p(self.x_of(t), 0.0).x;
            if x < plot.left() || x > plot.right() {
                continue;
            }
            clip.vline(x, plot.y_range(), Stroke::new(1.0, theme::GRID));
            let v = k as f64 * step;
            let label = if prefs.bars_beats { format!("{}.{}", (v / sig).floor() as i64 + 1, (v % sig).floor() as i64 + 1) } else { format!("{}:{:04.1}", (v / 60.0).floor() as i64, v % 60.0) };
            ui.painter().text(pos2(x + cv.len(3.0), ruler.center().y), Align2::LEFT_CENTER, label, cv.font(9.0), theme::TEXT_DIM);
        }

        // Waveform behind everything
        let (va, vb) = (self.t0, self.t_of(PLOT_R));
        let px_step = (self.hpp / cv.scale as f64).max(1.0);
        if prefs.show_wave_main && !doc.track.is_empty() {
            let mid = (plot.top() + plot.bottom()) / 2.0;
            let amp = plot.height() * 0.42;
            let cols = plot.width().ceil() as usize;
            for k in 0..cols {
                let ta = Self::src(&doc, self.t_of(cv.to_design(pos2(plot.left() + k as f32, 0.0)).x));
                let tb = Self::src(&doc, self.t_of(cv.to_design(pos2(plot.left() + k as f32 + 1.0, 0.0)).x));
                let (ia, ib) = ((ta.floor() as i64 - doc.track.start), (tb.ceil() as i64 - doc.track.start));
                if ib < 0 || ia >= doc.track.lo.len() as i64 {
                    continue;
                }
                let (ia, ib) = (ia.max(0) as usize, (ib.max(ia + 1) as usize).min(doc.track.lo.len()));
                let lo = doc.track.lo[ia..ib].iter().fold(0.0f32, |a, &v| a.min(v));
                let hi = doc.track.hi[ia..ib].iter().fold(0.0f32, |a, &v| a.max(v));
                if hi - lo > 0.002 {
                    let x = plot.left() + k as f32 + 0.5;
                    clip.vline(x, (mid - hi * amp)..=(mid - lo * amp), Stroke::new(1.0, with_alpha(theme::TEXT_FAINT, 0.35)));
                }
            }
        }
        let _ = px_step;
        // Tracked MIDI
        if prefs.show_midi {
            for m in doc.midi.iter().filter(|m| disp(m.end) > va && disp(m.start) < vb) {
                let r = Rect::from_min_max(cv.p(self.x_of(disp(m.start)), self.y_of(m.note as f32 + 0.15 + detune)), cv.p(self.x_of(disp(m.end)), self.y_of(m.note as f32 - 0.15 + detune)));
                clip.rect_stroke(r, 2.0, Stroke::new(1.0, with_alpha(theme::BYPASS, 0.7)), StrokeKind::Inside);
            }
        }
        // A polyline of a per-hop series (NaN breaks it)
        let series = |values: &[f32], start: i64, color: Color32, width: f32| {
            let mut pts: Vec<Pos2> = Vec::new();
            let flush = |pts: &mut Vec<Pos2>| {
                if pts.len() > 1 {
                    clip.add(EShape::line(std::mem::take(pts), Stroke::new(width, color)));
                }
                pts.clear();
            };
            let a = ((Self::src(&doc, va) as i64 - start).max(0)) as usize;
            let b = (((Self::src(&doc, vb) as i64 - start) + 2).max(0) as usize).min(values.len());
            let stride = ((self.hpp / cv.scale as f64 / 2.0).floor() as usize).max(1);
            let mut i = a;
            while i < b {
                let v = values[i];
                if v.is_finite() {
                    pts.push(cv.p(self.x_of(disp((start + i as i64) as f64)), self.y_of(v + detune)));
                } else {
                    flush(&mut pts);
                }
                i += stride;
            }
            flush(&mut pts);
        };
        if prefs.show_input {
            series(&doc.track.pitch, doc.track.start, Color32::from_rgb(0xe8, 0x4a, 0x4a), cv.len(1.4));
        }
        // Objects
        let sel_color = theme::GOLD;
        for o in doc.objects.iter().filter(|o| disp(o.end) > va && disp(o.start) < vb) {
            let selected = self.selected.contains(&o.id);
            match &o.shape {
                Shape::Note { pitch } => {
                    let r = Rect::from_min_max(cv.p(self.x_of(disp(o.start)), self.y_of(pitch + 0.42 + detune)), cv.p(self.x_of(disp(o.end)), self.y_of(pitch - 0.42 + detune)));
                    clip.rect_filled(r, cv.len(3.0), with_alpha(theme::ACCENT, if selected { 0.55 } else { 0.32 }));
                    clip.rect_stroke(r, cv.len(3.0), Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { sel_color } else { theme::ACCENT }), StrokeKind::Inside);
                }
                Shape::Curve { pts } | Shape::Line { pts } => {
                    let line: Vec<Pos2> = pts.iter().map(|(t, v)| cv.p(self.x_of(disp(*t)), self.y_of(*v + detune))).collect();
                    clip.add(EShape::line(line.clone(), Stroke::new(cv.len(if selected { 2.4 } else { 1.8 }), if selected { sel_color } else { theme::INPUT })));
                    if matches!(o.shape, Shape::Line { .. }) {
                        for q in &line {
                            clip.circle_filled(*q, cv.len(3.0), if selected { sel_color } else { theme::INPUT });
                        }
                    }
                }
            }
        }
        // Output (green)
        if prefs.show_output {
            if let Some(latest) = c.shared.latest.lock().ok().and_then(|l| l.clone()) {
                series(&latest.render.output, latest.render.start, Color32::from_rgb(0x5c, 0xd6, 0x7a), cv.len(1.4));
            }
        }
        // Drafts
        if let Some(line) = &self.line {
            let mut pts: Vec<Pos2> = line.iter().map(|(t, v)| cv.p(self.x_of(disp(*t)), self.y_of(*v + detune))).collect();
            if let Some((t, v)) = self.cursor {
                pts.push(cv.p(self.x_of(t), self.y_of(v + detune)));
            }
            clip.add(EShape::line(pts, Stroke::new(cv.len(1.8), theme::INPUT)));
        }
        if let Drag::DrawCurve { pts } = &self.drag {
            let line: Vec<Pos2> = pts.iter().map(|(t, v)| cv.p(self.x_of(disp(*t)), self.y_of(*v + detune))).collect();
            clip.add(EShape::line(line, Stroke::new(cv.len(1.8), theme::INPUT)));
        }
        if let (Drag::DrawNote { from, pitch }, Some((t, _))) = (&self.drag, self.cursor) {
            let r = Rect::from_min_max(cv.p(self.x_of(from.min(t)), self.y_of(pitch + 0.42 + detune)), cv.p(self.x_of(from.max(t)), self.y_of(pitch - 0.42 + detune)));
            clip.rect_filled(r, cv.len(3.0), with_alpha(theme::ACCENT, 0.4));
        }
        // Ranges
        let shade = |a: f64, b: f64, col: Color32| {
            let r = Rect::from_min_max(pos2(cv.p(self.x_of(a.min(b)), 0.0).x, plot.top()), pos2(cv.p(self.x_of(a.max(b)), 0.0).x, plot.bottom()));
            clip.rect_filled(r, 0.0, col);
        };
        if let Some((a, b)) = self.range {
            shade(a, b, with_alpha(theme::INPUT, 0.12));
        }
        if let Some((a, b)) = self.region {
            shade(a, b, with_alpha(theme::INPUT, 0.28));
        }
        if let (Drag::Select { from } | Drag::Range { from }, Some((t, _))) = (&self.drag, self.cursor) {
            shade(*from, t, with_alpha(theme::INPUT, 0.15));
        }
        if let (Drag::Point { from } | Drag::RegionMove { from }, Some((t, _))) = (&self.drag, self.cursor) {
            clip.vline(cv.p(self.x_of(*from), 0.0).x, plot.y_range(), Stroke::new(1.0, theme::GOLD));
            clip.vline(cv.p(self.x_of(t), 0.0).x, plot.y_range(), Stroke::new(2.0, theme::GOLD));
        }
        // Playhead and cursor line
        let px = cv.p(self.x_of(playhead), 0.0).x;
        clip.vline(px, plot.y_range(), Stroke::new(1.5, theme::TEXT));
        if prefs.cursor_line {
            if let Some((t, _)) = self.cursor {
                clip.vline(cv.p(self.x_of(t), 0.0).x, plot.y_range(), Stroke::new(1.0, theme::TEXT_FAINT));
            }
        }
        if doc.track.is_empty() {
            ui.painter().text(plot.center(), Align2::CENTER_CENTER, "Press Track Pitch (or Pitch & Time), then play the host to read the performance into the graph", cv.font(13.0), theme::TEXT_DIM);
        }
        drop(doc);
        self.interact(ui, c, prefs, plot);
    }

    fn hit(&self, doc: &GraphDoc, cv: &Canvas, pos: Pos2, detune: f32) -> Option<(u64, HitKind)> {
        let d = cv.to_design(pos);
        let tol_t = 5.0 * self.hpp;
        for o in doc.objects.iter().rev() {
            let (s, e) = (Self::disp(doc, o.start), Self::disp(doc, o.end));
            let t = self.t_of(d.x);
            if t < s - tol_t || t > e + tol_t {
                continue;
            }
            match &o.shape {
                Shape::Note { pitch } => {
                    let y = self.y_of(pitch + detune);
                    if (d.y - y).abs() <= (0.45 / self.spp).max(5.0) {
                        let edge = 6.0;
                        if (d.x - self.x_of(s)).abs() < edge {
                            return Some((o.id, HitKind::Left));
                        }
                        if (d.x - self.x_of(e)).abs() < edge {
                            return Some((o.id, HitKind::Right));
                        }
                        if t >= s && t <= e {
                            return Some((o.id, HitKind::Body));
                        }
                    }
                }
                Shape::Curve { pts } | Shape::Line { pts } => {
                    if matches!(o.shape, Shape::Line { .. }) {
                        for (i, (pt, pv)) in pts.iter().enumerate() {
                            if (self.x_of(Self::disp(doc, *pt)) - d.x).abs() < 6.0 && (self.y_of(pv + detune) - d.y).abs() < 6.0 {
                                return Some((o.id, HitKind::Anchor(i)));
                            }
                        }
                    }
                    if let Some(v) = o.target_at(Self::src(doc, t)) {
                        if (self.y_of(v + detune) - d.y).abs() < 7.0 {
                            return Some((o.id, HitKind::Body));
                        }
                    }
                }
            }
        }
        None
    }

    fn snap(&self, p: &VocalPitchProParams, prefs: &Prefs, pitch: f32, shift: bool) -> f32 {
        if prefs.snap_to_note != shift {
            targets_of(p).nearest(pitch).map_or(pitch.round(), |(n, _)| n as f32)
        } else {
            pitch
        }
    }

    fn interact(&mut self, ui: &mut Ui, c: &mut Ctx, prefs: &Prefs, plot: Rect) {
        let cv = c.cv;
        let p = c.params;
        let detune = p.detune.value() / 100.0;
        let resp = ui.interact(plot, ui.scope_id().with("graph_plot"), Sense::click_and_drag());
        let (mods, pointer, scroll, keys) = ui.input(|i| {
            (i.modifiers, i.pointer.hover_pos(), i.smooth_scroll_delta, (i.key_down(egui::Key::R), i.key_down(egui::Key::V), i.key_down(egui::Key::F)))
        });
        self.cursor = pointer.filter(|q| plot.contains(*q)).map(|q| {
            let d = cv.to_design(q);
            (self.t_of(d.x), self.p_of(d.y) - detune)
        });
        let hand = mods.command && mods.shift;
        let tool = if hand { Tool::Hand } else { self.tool };

        // Wheel: scroll, zoom, or per-object values (R/V/F held)
        if resp.hovered() && (scroll.x.abs() > 0.1 || scroll.y.abs() > 0.1) {
            if (keys.0 || keys.1 || keys.2) && !self.selected.is_empty() {
                let d = scroll.y.signum();
                let sel = self.selected.clone();
                let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
                for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id)) {
                    if keys.0 {
                        o.retune_ms = (o.retune_ms + d * 5.0).clamp(0.0, 400.0);
                    } else if keys.1 {
                        o.vibrato = (o.vibrato + d * 0.05).clamp(-1.0, 1.0);
                    } else {
                        o.formant = (o.formant + d * 0.1).clamp(-6.0, 6.0);
                    }
                }
                doc.touch();
            } else if mods.alt || mods.command {
                let f = (-scroll.y * 0.003).exp();
                if let Some((t, pv)) = self.cursor {
                    if mods.command {
                        self.hpp = (self.hpp * f as f64).clamp(0.05, 200.0);
                        self.t0 = t - (cv.to_design(pointer.unwrap()).x - PLOT_X) as f64 * self.hpp;
                    }
                    if mods.alt {
                        let y = cv.to_design(pointer.unwrap()).y;
                        self.spp = (self.spp * f).clamp(0.01, 0.4);
                        self.p_top = pv + detune + (y - PLOT_Y) * self.spp;
                    }
                }
            } else if mods.shift || scroll.x.abs() > scroll.y.abs() {
                let d = if scroll.x.abs() > scroll.y.abs() { scroll.x } else { scroll.y };
                self.t0 -= (d / cv.scale) as f64 * self.hpp;
            } else {
                self.p_top += scroll.y / cv.scale * self.spp;
            }
        }

        // Keys
        let (del, esc, back, sel_all, undo, redo) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Delete),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Backspace),
                i.modifiers.command && i.key_pressed(egui::Key::A),
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                i.modifiers.command && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
            )
        });
        let numbers = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9, egui::Key::Num0];
        for (k, key) in numbers.iter().enumerate() {
            if ui.input(|i| i.key_pressed(*key) && !i.modifiers.command) {
                self.tool = TOOLS[k].0;
                self.line = None;
            }
        }
        if sel_all {
            self.select_all(p);
        }
        if undo {
            self.undo(p);
        }
        if redo {
            self.redo(p);
        }
        if (del || (back && self.line.is_none())) && !self.selected.is_empty() {
            self.edit(p, |doc, sel| doc.objects.retain(|o| !sel.contains(&o.id)));
            self.selected.clear();
        }
        if let Some(line) = self.line.as_mut() {
            if back {
                line.pop();
            }
            if esc {
                let line = self.line.take().unwrap_or_default();
                self.finish_line(p, prefs, line);
            }
        }

        let Some((t, pitch)) = self.cursor else {
            if resp.drag_stopped() {
                self.drag = Drag::None;
            }
            return;
        };
        let doc_snapshot = p.graph.read().unwrap_or_else(|e| e.into_inner()).clone();
        let src_t = Self::src(&doc_snapshot, t);

        // R/V/F + drag: per-object values
        if (keys.0 || keys.1 || keys.2) && resp.dragged() && !self.selected.is_empty() {
            let d = -resp.drag_delta().y / cv.scale;
            let sel = self.selected.clone();
            let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
            for o in doc.objects.iter_mut().filter(|o| sel.contains(&o.id)) {
                if keys.0 {
                    o.retune_ms = (o.retune_ms + d * 2.0).clamp(0.0, 400.0);
                } else if keys.1 {
                    o.vibrato = (o.vibrato + d * 0.01).clamp(-1.0, 1.0);
                } else {
                    o.formant = (o.formant + d * 0.02).clamp(-6.0, 6.0);
                }
            }
            doc.touch();
            return;
        }

        match tool {
            Tool::Arrow => {
                if resp.double_clicked() {
                    // Add or remove a line anchor
                    if let Some((id, kind)) = self.hit(&doc_snapshot, &cv, pointer.unwrap(), detune) {
                        self.edit(p, |doc, _| {
                            if let Some(o) = doc.objects.iter_mut().find(|o| o.id == id) {
                                let before = o.clone();
                                if let Shape::Line { pts } = &mut o.shape {
                                    match kind {
                                        HitKind::Anchor(i) if pts.len() > 2 => {
                                            pts.remove(i);
                                        }
                                        HitKind::Body => {
                                            let v = before.target_at(src_t).unwrap_or(pitch);
                                            let at = pts.partition_point(|q| q.0 < src_t);
                                            pts.insert(at, (src_t, v));
                                        }
                                        _ => {}
                                    }
                                    o.start = pts.first().map_or(o.start, |q| q.0);
                                    o.end = pts.last().map_or(o.end, |q| q.0);
                                }
                            }
                        });
                    }
                } else if resp.drag_started() || resp.clicked() {
                    let hit = self.hit(&doc_snapshot, &cv, resp.interact_pointer_pos().unwrap_or(pointer.unwrap()), detune);
                    match hit {
                        Some((id, kind)) => {
                            if mods.command {
                                if let Some(i) = self.selected.iter().position(|s| *s == id) {
                                    self.selected.remove(i);
                                } else {
                                    self.selected.push(id);
                                }
                            } else if !self.selected.contains(&id) {
                                self.selected = vec![id];
                            }
                            if resp.drag_started() {
                                let orig_obj = doc_snapshot.objects.iter().find(|o| o.id == id).cloned();
                                self.snapshot(&doc_snapshot);
                                self.drag = match (kind, orig_obj) {
                                    (HitKind::Left, Some(o)) => Drag::Resize { id, left: true, orig: o },
                                    (HitKind::Right, Some(o)) => Drag::Resize { id, left: false, orig: o },
                                    (HitKind::Anchor(i), Some(o)) => Drag::Anchor { id, idx: i, orig: o },
                                    _ => Drag::Move { start: (src_t, pitch), orig: doc_snapshot.objects.iter().filter(|o| self.selected.contains(&o.id)).cloned().collect(), time: mods.alt },
                                };
                            }
                        }
                        None => {
                            if !mods.command {
                                self.selected.clear();
                            }
                            if resp.drag_started() {
                                self.drag = Drag::Select { from: t };
                            }
                        }
                    }
                }
            }
            Tool::Range => {
                if resp.double_clicked() {
                    self.range = (!doc_snapshot.track.is_empty()).then(|| (Self::disp(&doc_snapshot, doc_snapshot.track.start as f64), Self::disp(&doc_snapshot, doc_snapshot.track.end() as f64)));
                } else if resp.drag_started() {
                    self.drag = Drag::Range { from: t };
                } else if resp.clicked() {
                    self.range = None;
                }
            }
            Tool::Note => {
                if resp.drag_started() {
                    self.drag = Drag::DrawNote { from: t, pitch: pitch.round() };
                }
            }
            Tool::Curve => {
                if resp.drag_started() {
                    self.drag = Drag::DrawCurve { pts: vec![(src_t, pitch)] };
                }
            }
            Tool::Line => {
                if resp.double_clicked() {
                    if let Some(line) = self.line.take() {
                        self.finish_line(p, prefs, line);
                    }
                } else if resp.clicked() {
                    let snapped = if prefs.snap_to_note != mods.shift { self.snap(p, prefs, pitch, false) } else { pitch };
                    let v = if mods.alt { self.line.as_ref().and_then(|l| l.last()).map_or(snapped, |q| q.1) } else { snapped };
                    let line = self.line.get_or_insert_with(Vec::new);
                    if line.last().is_none_or(|q| src_t > q.0) {
                        line.push((src_t, v));
                    }
                }
            }
            Tool::Split => {
                if resp.clicked() {
                    if let Some((id, _)) = self.hit(&doc_snapshot, &cv, pointer.unwrap(), detune) {
                        self.edit(p, |doc, _| {
                            doc.next_id += 1;
                            let nid = doc.next_id;
                            if let Some(o) = doc.objects.iter_mut().find(|o| o.id == id) {
                                if let Some(r) = o.split(src_t, nid) {
                                    doc.objects.push(r);
                                }
                            }
                        });
                    }
                }
            }
            Tool::Zoom => {
                if resp.drag_started() {
                    self.drag = Drag::ZoomBox { from: pointer.unwrap() };
                } else if resp.clicked() {
                    let f = if mods.alt { 1.6 } else { 1.0 / 1.6 };
                    self.hpp = (self.hpp * f).clamp(0.05, 200.0);
                    self.spp = (self.spp * f as f32).clamp(0.01, 0.4);
                    self.t0 = t - (cv.to_design(pointer.unwrap()).x - PLOT_X) as f64 * self.hpp;
                    self.p_top = pitch + detune + (cv.to_design(pointer.unwrap()).y - PLOT_Y) * self.spp;
                }
            }
            Tool::Hand => {
                if resp.drag_started() {
                    self.drag = Drag::Pan { t0: self.t0, p_top: self.p_top, at: pointer.unwrap() };
                }
            }
            Tool::Point | Tool::Region => {
                if resp.drag_started() {
                    let inside_range = self.range.is_some_and(|(a, b)| t > a.min(b) && t < a.max(b));
                    let inside_region = self.region.is_some_and(|(a, b)| t > a.min(b) && t < a.max(b));
                    if tool == Tool::Point && inside_range {
                        self.drag = Drag::Point { from: t };
                    } else if tool == Tool::Region && inside_region {
                        self.drag = Drag::RegionMove { from: t };
                    } else if tool == Tool::Region && inside_range {
                        self.drag = Drag::Range { from: t };
                        self.region = Some((t, t));
                    } else {
                        self.region = None;
                        self.drag = Drag::Range { from: t };
                    }
                }
            }
        }

        // Dragging
        if resp.dragged() {
            match self.drag.clone() {
                Drag::Move { start, orig, time } => {
                    let dp = pitch - start.1;
                    let dt = if time || mods.alt { src_t - start.0 } else { 0.0 };
                    let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
                    for o in &orig {
                        if let Some(cur) = doc.objects.iter_mut().find(|x| x.id == o.id) {
                            *cur = o.clone();
                            let mut d = dp;
                            if let Shape::Note { pitch: np } = o.shape {
                                d = self.snap(p, prefs, np + dp, mods.shift) - np;
                            }
                            cur.shift(dt, d);
                        }
                    }
                    doc.touch();
                }
                Drag::Resize { id, left, orig } => {
                    let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
                    if let Some(o) = doc.objects.iter_mut().find(|x| x.id == id) {
                        if left {
                            o.start = src_t.min(orig.end - 2.0);
                        } else {
                            o.end = src_t.max(orig.start + 2.0);
                        }
                    }
                    doc.touch();
                }
                Drag::Anchor { id, idx, orig } => {
                    let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
                    if let Some(o) = doc.objects.iter_mut().find(|x| x.id == id) {
                        if let (Shape::Line { pts }, Shape::Line { pts: opts }) = (&mut o.shape, &orig.shape) {
                            let lo = if idx > 0 { opts[idx - 1].0 + 1.0 } else { f64::MIN };
                            let hi = if idx + 1 < opts.len() { opts[idx + 1].0 - 1.0 } else { f64::MAX };
                            let v = if prefs.snap_to_note != mods.shift { self.snap(p, prefs, pitch, false) } else { pitch };
                            pts[idx] = (src_t.clamp(lo, hi), v);
                            o.start = pts[0].0;
                            o.end = pts[pts.len() - 1].0;
                        }
                    }
                    doc.touch();
                }
                Drag::DrawCurve { mut pts } => {
                    if pts.last().is_none_or(|q| src_t > q.0 + 0.5) {
                        pts.push((src_t, pitch));
                    }
                    self.drag = Drag::DrawCurve { pts };
                }
                Drag::Pan { t0, p_top, at } => {
                    let d = (pointer.unwrap() - at) / cv.scale;
                    self.t0 = t0 - d.x as f64 * self.hpp;
                    self.p_top = p_top + d.y * self.spp;
                }
                Drag::Range { from } if tool == Tool::Region && self.region.is_some() && self.range.is_some_and(|(a, b)| from > a.min(b) && from < a.max(b)) => {
                    self.region = Some((from, t));
                }
                _ => {}
            }
        }

        // Releasing
        if resp.drag_stopped() {
            let drag = std::mem::take(&mut self.drag);
            match drag {
                Drag::Select { from } => {
                    let (a, b) = (Self::src(&doc_snapshot, from.min(t)), Self::src(&doc_snapshot, from.max(t)));
                    let picked: Vec<u64> = doc_snapshot.objects.iter().filter(|o| o.start < b && o.end > a).map(|o| o.id).collect();
                    if mods.command {
                        self.selected.extend(picked);
                    } else {
                        self.selected = picked;
                    }
                }
                Drag::Range { from } => {
                    if tool == Tool::Region && self.region.is_some() && self.range.is_some_and(|(a, b)| from > a.min(b) && from < a.max(b)) {
                        let (ra, rb) = self.range.unwrap();
                        let (x, y) = (from.min(t).max(ra.min(rb) + 1.0), from.max(t).min(ra.max(rb) - 1.0));
                        self.region = (y > x + 1.0).then_some((x, y));
                    } else {
                        let (a, b) = (from.min(t), from.max(t));
                        self.range = (b > a + 1.0).then_some((a, b));
                        self.region = None;
                    }
                }
                Drag::DrawNote { from, pitch: np } => {
                    let (a, b) = (Self::src(&doc_snapshot, from.min(t)), Self::src(&doc_snapshot, from.max(t)));
                    if b > a + 2.0 {
                        let pitch = self.snap(p, prefs, np, false);
                        let retune = prefs.defaults.note_ms;
                        self.edit(p, |doc, _| {
                            doc.next_id += 1;
                            let id = doc.next_id;
                            doc.objects.retain(|e| e.end < a || e.start > b);
                            doc.objects.push(Object { id, start: a, end: b, shape: Shape::Note { pitch }, retune_ms: retune, vibrato: 0.0, formant: 0.0 });
                        });
                    }
                }
                Drag::DrawCurve { pts } => {
                    if pts.len() > 2 {
                        let retune = prefs.defaults.curve_ms;
                        let (a, b) = (pts[0].0, pts[pts.len() - 1].0);
                        self.edit(p, |doc, _| {
                            doc.next_id += 1;
                            let id = doc.next_id;
                            doc.objects.retain(|e| e.end < a || e.start > b);
                            doc.objects.push(Object { id, start: a, end: b, shape: Shape::Curve { pts }, retune_ms: retune, vibrato: 0.0, formant: 0.0 });
                        });
                    }
                }
                Drag::ZoomBox { from } => {
                    let (a, b) = (cv.to_design(from), cv.to_design(pointer.unwrap()));
                    if (a.x - b.x).abs() > 8.0 {
                        let (t1, t2) = (self.t_of(a.x.min(b.x)), self.t_of(a.x.max(b.x)));
                        self.t0 = t1;
                        self.hpp = ((t2 - t1) / (PLOT_R - PLOT_X) as f64).clamp(0.05, 200.0);
                        if (a.y - b.y).abs() > 8.0 {
                            let (p1, p2) = (self.p_of(a.y.min(b.y)), self.p_of(a.y.max(b.y)));
                            self.p_top = p1;
                            self.spp = ((p1 - p2) / (PLOT_B - PLOT_Y)).clamp(0.01, 0.4);
                        }
                    }
                }
                Drag::Point { from } => {
                    let (a, b) = self.range.map(|(a, b)| (a.min(b), a.max(b))).unwrap_or((0.0, 0.0));
                    self.time_edit(p, |w, h| w.point_move(a * h, b * h, from * h, t * h));
                }
                Drag::RegionMove { from } => {
                    let (Some((a, b)), Some((r0, r1))) = (self.range, self.region) else { return };
                    let delta = t - from;
                    self.time_edit(p, |w, h| w.region_move(a.min(b) * h, a.max(b) * h, r0.min(r1) * h, r0.max(r1) * h, delta * h));
                    if let Some((r0, r1)) = self.region.as_mut() {
                        *r0 += delta;
                        *r1 += delta;
                    }
                }
                _ => {}
            }
        }
    }

    fn finish_line(&mut self, p: &VocalPitchProParams, prefs: &Prefs, line: Vec<(f64, f32)>) {
        if line.len() < 2 {
            return;
        }
        let (a, b) = (line[0].0, line[line.len() - 1].0);
        let retune = prefs.defaults.line_ms;
        self.edit(p, |doc, _| {
            doc.next_id += 1;
            let id = doc.next_id;
            doc.objects.retain(|e| e.end < a || e.start > b);
            doc.objects.push(Object { id, start: a, end: b, shape: Shape::Line { pts: line }, retune_ms: retune, vibrato: 0.0, formant: 0.0 });
        });
    }

    /// A time edit on the warp (hops in, samples inside), within captured audio only.
    fn time_edit(&mut self, p: &VocalPitchProParams, f: impl FnOnce(&Warp, f64) -> Result<Warp, WarpError>) {
        let mut doc = p.graph.write().unwrap_or_else(|e| e.into_inner());
        if doc.segments.is_empty() {
            self.notice = Some(("Time edits need audio tracked with Pitch & Time", 3.0));
            return;
        }
        let h = doc.hop.max(1) as f64;
        match f(&doc.warp, h) {
            Ok(mut w) => {
                w.simplify();
                self.undo_stack.push((doc.objects.clone(), doc.warp.clone()));
                self.redo_stack.clear();
                doc.warp = w;
                doc.touch();
            }
            Err(WarpError::Limit) => self.notice = Some(("Time shifting limit reached (10:1)", 3.0)),
            Err(WarpError::Range) => {}
        }
    }

    fn waveform(&mut self, ui: &mut Ui, c: &mut Ctx, playhead: f64, dual: bool) {
        let cv = c.cv;
        let p = c.params;
        let area = cv.r(PLOT_X, WAVE_Y, PLOT_R - PLOT_X - 150.0, WAVE_B - WAVE_Y);
        ui.painter().rect_filled(area, cv.len(5.0), theme::DISPLAY_BG);
        let doc = p.graph.read().unwrap_or_else(|e| e.into_inner()).clone();
        let span_view = (PLOT_R - PLOT_X) as f64 * self.hpp;
        let (a, b) = if self.tie {
            (self.t0 - span_view, self.t0 + 2.0 * span_view)
        } else if doc.track.is_empty() {
            (self.t0, self.t0 + span_view)
        } else {
            (Self::disp(&doc, doc.track.start as f64), Self::disp(&doc, doc.track.end() as f64).max(Self::disp(&doc, doc.track.start as f64) + 1.0))
        };
        let x_of = |t: f64| area.left() + ((t - a) / (b - a)) as f32 * area.width();
        let t_of = |x: f32| a + ((x - area.left()) / area.width()) as f64 * (b - a);
        if !doc.track.is_empty() {
            let painter = ui.painter().with_clip_rect(area);
            // With time edits and the preference on: the original above, the edited audio below
            let dual = dual && doc.time_enabled && !doc.warp.anchors.is_empty();
            let lanes: &[(bool, f32, f32)] = if dual {
                &[(false, area.top() + area.height() * 0.25, area.height() * 0.22), (true, area.top() + area.height() * 0.75, area.height() * 0.22)]
            } else {
                &[(true, area.center().y, area.height() * 0.45)]
            };
            for &(edited, mid, amp) in lanes {
                let color = if edited { theme::TEXT_FAINT } else { with_alpha(theme::TEXT_FAINT, 0.55) };
                for k in 0..area.width() as usize {
                    let (xa, xb) = (t_of(area.left() + k as f32), t_of(area.left() + k as f32 + 1.0));
                    let (ta, tb) = if edited { (Self::src(&doc, xa), Self::src(&doc, xb)) } else { (xa, xb) };
                    let (ia, ib) = (ta.floor() as i64 - doc.track.start, tb.ceil() as i64 - doc.track.start);
                    if ib <= 0 || ia >= doc.track.lo.len() as i64 {
                        continue;
                    }
                    let (ia, ib) = (ia.max(0) as usize, (ib as usize).min(doc.track.lo.len()).max(ia.max(0) as usize + 1));
                    let lo = doc.track.lo[ia..ib].iter().fold(0.0f32, |s, &v| s.min(v));
                    let hi = doc.track.hi[ia..ib].iter().fold(0.0f32, |s, &v| s.max(v));
                    painter.vline(area.left() + k as f32 + 0.5, (mid - hi * amp)..=(mid - lo * amp), Stroke::new(1.0, color));
                }
            }
            if dual {
                painter.hline(area.x_range(), area.center().y, Stroke::new(1.0, theme::GRID_STRONG));
                painter.text(pos2(area.left() + 4.0, area.top() + 2.0), Align2::LEFT_TOP, "Original", cv.font(8.5), theme::TEXT_DIM);
                painter.text(pos2(area.left() + 4.0, area.center().y + 2.0), Align2::LEFT_TOP, "Edited", cv.font(8.5), theme::TEXT_DIM);
            }
            // The zoom outline
            let (z0, z1) = (x_of(self.t0), x_of(self.t0 + span_view));
            let zr = Rect::from_min_max(pos2(z0.max(area.left()), area.top()), pos2(z1.min(area.right()), area.bottom()));
            painter.rect_filled(zr, 0.0, with_alpha(theme::ACCENT, 0.1));
            painter.rect_stroke(zr, 0.0, Stroke::new(1.0, theme::ACCENT), StrokeKind::Inside);
            painter.vline(x_of(playhead), area.y_range(), Stroke::new(1.0, theme::TEXT));
        }
        let resp = ui.interact(area, ui.scope_id().with("wave"), Sense::click_and_drag());
        if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
            let upper = q.y < area.center().y;
            let span_view = (PLOT_R - PLOT_X) as f64 * self.hpp;
            if resp.dragged() && upper {
                self.t0 += resp.drag_delta().x as f64 / area.width() as f64 * (b - a);
            } else if resp.dragged() && !upper {
                // The lower half sets a new zoom range from where the drag started
                if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                    let (t1, t2) = (t_of(origin.x.min(q.x)), t_of(origin.x.max(q.x)));
                    if t2 > t1 + 5.0 {
                        self.t0 = t1;
                        self.hpp = ((t2 - t1) / (PLOT_R - PLOT_X) as f64).clamp(0.05, 200.0);
                    }
                }
            } else {
                self.t0 = t_of(q.x) - span_view / 2.0;
            }
        }
        c.hint(&resp, "Waveform overview: click to jump; drag the top half to move the view, the bottom half to choose a new zoom range.");
        // All/Tie and zoom states
        let x = PLOT_R - 144.0;
        let r = pill(ui, &cv, x, WAVE_Y, 66.0, 20.0, !self.tie, "All", theme::ACCENT, true);
        if r.clicked() {
            self.tie = false;
        }
        let r2 = pill(ui, &cv, x + 72.0, WAVE_Y, 66.0, 20.0, self.tie, "Tie", theme::ACCENT, true);
        if r2.clicked() {
            self.tie = true;
        }
        c.hint(&r, "All: the overview shows everything tracked. Tie: it follows the main graph's view.");
        let alt = ui.input(|i| i.modifiers.alt);
        for k in 0..4 {
            let saved = self.zooms[k].is_some();
            let r = pill(ui, &cv, x + k as f32 * 35.0, WAVE_Y + 28.0, 32.0, 20.0, saved, &(k + 1).to_string(), theme::GOLD, true);
            if r.clicked() {
                if alt || !saved {
                    self.zooms[k] = Some((self.t0, self.hpp, self.p_top, self.spp));
                } else if let Some((t0, hpp, pt, spp)) = self.zooms[k] {
                    (self.t0, self.hpp, self.p_top, self.spp) = (t0, hpp, pt, spp);
                }
            }
            c.hint(&r, "Zoom states: click to recall; Alt+click (or click an empty one) to store the current view.");
        }
    }

    fn info_bar(&mut self, ui: &mut Ui, c: &mut Ctx, prefs: &Prefs, playhead: f64, hop_samples: f64, sr: f32) {
        let cv = c.cv;
        let p = c.params;
        panel(ui, &cv, Rect::from_min_size(pos2(8.0, INFO_Y), vec2(1184.0, 62.0)));
        let seconds = |hop: f64| hop * hop_samples / sr as f64;
        let tempo = c.shared.tempo.load(Ordering::Relaxed).max(1.0) as f64;
        let sig = c.shared.sig_num.load(Ordering::Relaxed).max(1) as f64;
        let fmt_time = |hop: f64| {
            let s = seconds(hop);
            if prefs.bars_beats {
                let beats = s * tempo / 60.0;
                format!("{}|{}|{:02}", (beats / sig).floor() as i64 + 1, (beats % sig).floor() as i64 + 1, ((beats.fract()) * 100.0) as i64)
            } else {
                format!("{}:{:06.3}", (s / 60.0).floor() as i64, s % 60.0)
            }
        };
        let doc = p.graph.read().unwrap_or_else(|e| e.into_inner()).clone();
        let flats = c.flats();
        let pitch_text = |v: Option<f32>| {
            v.map_or("–".to_owned(), |m| {
                let n = m.round() as i32;
                let (name, oct) = note_label(n, flats);
                format!("{name}{oct} {:+.0}c", (m - n as f32) * 100.0)
            })
        };
        let painter = ui.painter();
        let col = |x: f32, label: &str, value: String, color: Color32| {
            painter.text(cv.p(x, INFO_Y + 18.0), Align2::LEFT_CENTER, label, cv.font(9.5), theme::TEXT_FAINT);
            painter.text(cv.p(x, INFO_Y + 40.0), Align2::LEFT_CENTER, value, cv.mono(12.0), color);
        };
        col(24.0, "CLOCK", fmt_time(playhead), theme::TEXT);
        let (cursor_t, cursor_src) = self.cursor.map_or((None, None), |(t, _)| (Some(t), Some(Self::src(&doc, t))));
        col(170.0, "CURSOR", cursor_t.map_or("–".into(), fmt_time), theme::TEXT_DIM);
        let detected = cursor_src.and_then(|t| doc.track.pitch_at(t.round() as i64));
        let object = cursor_src.and_then(|t| doc.objects.iter().rev().find_map(|o| o.target_at(t)));
        let output = cursor_src.and_then(|t| {
            let latest = c.shared.latest.lock().ok()?.clone()?;
            let i = (t.round() as i64 - latest.render.start) as usize;
            latest.render.output.get(i).copied().filter(|v| v.is_finite())
        });
        col(330.0, "DETECTED", pitch_text(detected), Color32::from_rgb(0xe8, 0x4a, 0x4a));
        col(480.0, "OBJECT", pitch_text(object), theme::INPUT);
        col(630.0, "OUTPUT", pitch_text(output), Color32::from_rgb(0x5c, 0xd6, 0x7a));
        let tracking = c.shared.tracking.load(Ordering::Relaxed);
        let status = match tracking {
            TRACK_PITCH => "Tracking pitch: play the host",
            TRACK_PITCH_TIME => "Tracking pitch and time: play the host",
            _ => "",
        };
        painter.text(cv.p(800.0, INFO_Y + 31.0), Align2::LEFT_CENTER, status, cv.font(11.0), theme::WARN);
        for (k, (label, color)) in [("Detected", Color32::from_rgb(0xe8, 0x4a, 0x4a)), ("Objects", theme::INPUT), ("Output", Color32::from_rgb(0x5c, 0xd6, 0x7a))].into_iter().enumerate() {
            let y = INFO_Y + 14.0 + k as f32 * 16.0;
            painter.hline(cv.p(1090.0, 0.0).x..=cv.p(1110.0, 0.0).x, cv.p(0.0, y).y, Stroke::new(2.0, color));
            painter.text(cv.p(1116.0, y), Align2::LEFT_CENTER, label, cv.font(9.5), theme::TEXT_DIM);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HitKind {
    Body,
    Left,
    Right,
    Anchor(usize),
}
