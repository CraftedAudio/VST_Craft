//! The B-Pitch window, in the Breakers studio look shared with B-Pitch RT.
//!
//! - **Header**: Export MIDI, Receive MIDI, Send Scale to All, Receive Key, the preferences and
//!   Bypass.
//! - **The pitch editing graph** (see [`graph`]): overview, ruler, piano roll, pitch editor.
//! - **Global Correction**: Reference pitch, Global Pitch Shift, Formant correction.
//! - **Segmentation**: Root, Scale (Edit Scale, Reset Scale, key detection), Tolerance and
//!   Vibrato segmentation. With notes selected, changes re-cut them.
//! - **Graphic Tools**: the eight tools, undo/redo with their histories, Select All, Clear
//!   Selection.
//! - **Correction Parameters**: Speed, Note Transition, Ratio and correction styles.
//! - **Vibrato**: Natural (on, Amount, Attack) and Synthetic (on, waveform, Pre-delay, Rate,
//!   Depth, Attack).
//!
//! Correction, segmentation and vibrato settings apply to the selected notes; with nothing
//! selected they set what new scans start with.

mod graph;
mod widgets;

use crate::doc::History;
use crate::engine::{Shared, REQ_CANCEL, REQ_START};
use crate::factory::STYLES;
use crate::params::{BPitchParams, TimeDisplay};
use breakers_kit::controls::{SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, LampButton, Panel};
use breakers_pitch::bus;
use breakers_pitch::look::{self, lamp, text_box, AMBER, CORRECTED, DETECTED, DIM, FACEPLATE, INK, READOUT, RED};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use craft_tune::grid::PRESETS;
use craft_tune::notes::NOTE_NAMES;
use craft_tune::segment::{NoteParams, SegParams, SynthShape};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect, Ui, Vec2};
use graph::{Drag, View};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use widgets::{fmt_ms, knob, KnobOut, Range};

const DESIGN: Vec2 = vec2(1200.0, 830.0);
const TOOLBAR: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Note,
    Zoom,
    Slice,
    Merge,
    Pencil,
    Curve,
    Line,
    Hand,
}

impl Tool {
    pub const ALL: [Tool; 8] = [Tool::Note, Tool::Zoom, Tool::Slice, Tool::Merge, Tool::Pencil, Tool::Curve, Tool::Line, Tool::Hand];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Note => "Note",
            Tool::Zoom => "Zoom",
            Tool::Slice => "Slice",
            Tool::Merge => "Merge",
            Tool::Pencil => "Pencil",
            Tool::Curve => "Curve",
            Tool::Line => "Line",
            Tool::Hand => "Hand",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Tool::Note => "Select notes, drag them to other notes, trim the border between touching notes",
            Tool::Zoom => "Drag a box to zoom in, Alt+click to zoom back out (or hold Ctrl with any tool)",
            Tool::Slice => "Click a note to cut it in two; drag across a note to cut a piece out",
            Tool::Merge => "Click a note to join it to the next; with several selected, brings them all to the clicked note",
            Tool::Pencil => "Draw a correction curve freehand",
            Tool::Curve => "Drag selected notes up or down smoothly; grab near an end to slant it into a slide",
            Tool::Line => "Click points of a straight correction line, double-click to finish",
            Tool::Hand => "Drag to move around (or hold Ctrl+Alt with any tool)",
        }
    }
}

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BPitchParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BPitchEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    let received = shared.received.load(Ordering::Relaxed);
    // Start where the scanned material is
    let view = {
        let doc = params.doc.read().unwrap_or_else(|e| e.into_inner());
        let mut v = View::default();
        if !doc.track.is_empty() {
            v.t0 = doc.track.start as f64 - 50.0;
            v.t1 = v.t0 + 2700.0;
            let voiced: Vec<f32> = doc.track.pitch.iter().copied().filter(|p| p.is_finite()).collect();
            if !voiced.is_empty() {
                let mid = voiced.iter().sum::<f32>() / voiced.len() as f32;
                v.lo = (mid - 12.0).round();
                v.hi = v.lo + 24.0;
            }
        }
        v
    };
    // Debug builds only: a selection to show (for screenshots)
    let selected = if cfg!(debug_assertions) && std::env::var_os("FP_SELECT").is_some() {
        let doc = params.doc.read().unwrap_or_else(|e| e.into_inner());
        doc.notes.iter().skip(2).take(2).map(|n| n.id).collect()
    } else {
        Vec::new()
    };
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Pitch").with_resize_hint(hint),
        BPitchEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            history: History::default(),
            view,
            zoom_stack: Vec::new(),
            tool: Tool::Note,
            selected,
            selected_drawn: Vec::new(),
            drag: None,
            line_pts: Vec::new(),
            edit_scale: false,
            view_before_edit: None,
            input: -150.0,
            output: -150.0,
            sent_at: None,
            received_seen: received,
            received_at: None,
            clear_armed: None,
            status: None,
            last_frame: Instant::now(),
        },
    )
}

pub struct BPitchEditor {
    params: Arc<BPitchParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    /// The graph's own undo history (notes and curves).
    history: History,
    view: View,
    zoom_stack: Vec<View>,
    tool: Tool,
    selected: Vec<u64>,
    selected_drawn: Vec<u64>,
    drag: Option<Drag>,
    line_pts: Vec<(f64, f32)>,
    edit_scale: bool,
    view_before_edit: Option<View>,
    input: f32,
    output: f32,
    sent_at: Option<Instant>,
    received_seen: u64,
    received_at: Option<Instant>,
    /// Clear All asks for a second click.
    clear_armed: Option<Instant>,
    status: Option<(String, Instant)>,
    last_frame: Instant,
}

impl NiceEguiApp for BPitchEditor {
    fn build(&mut self, egui_ctx: egui::Context, nice_gui_ctx: GuiContext, _frame: &mut nice_plug_egui::Frame) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.shared.tone_hz.store(f32::NAN, Ordering::Relaxed);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let r = Ordering::Relaxed;
        self.input = self.shared.in_peak.swap(-150.0, r).max(self.input - 20.0 * dt);
        self.output = self.shared.out_peak.swap(-150.0, r).max(self.output - 20.0 * dt);
        let received = self.shared.received.load(r);
        if received != self.received_seen {
            self.received_seen = received;
            self.received_at = Some(now);
        }
        // Keyboard: graph undo and redo
        let (undo_k, redo_k) = ui.input(|i| (i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z), i.modifiers.command && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z)))));
        if undo_k {
            self.graph_undo(1);
        }
        if redo_k {
            self.graph_redo(1);
        }

        let params = self.params.clone();
        ResizableWindow::new("b_pitch").min_size(DESIGN * 0.5 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(8));
            let panel = Panel::fit(area, DESIGN);
            let painter = ui.painter_at(area);
            FACEPLATE.paint(&painter, &panel);
            panel.screws(&painter, 9.0, 3.5);
            self.header(ui, &panel, &painter, &setter);
            self.graph(ui, &panel, Rect::from_min_max(pos2(16.0, 50.0), pos2(1184.0, 584.0)));
            self.global(ui, &panel, &painter, &setter);
            self.segmentation(ui, &panel, &painter);
            self.tools(ui, &panel, &painter);
            self.correction(ui, &panel, &painter);
            self.vibrato(ui, &panel, &painter);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        ui.ctx().request_repaint_after(Duration::from_millis(if self.drag.is_some() { 16 } else { 33 }));
    }
}

fn section(panel: &Panel, painter: &Painter, x: f32, y: f32, w: f32, h: f32, title: &str) {
    painter.rect_filled(panel.rect(x, y, w, h), panel.len(4.0), Color32::from_black_alpha(40));
    panel.section(painter, Rect::from_min_size(pos2(x, y), vec2(w, h)), title, 9.0, FACEPLATE.accent, FACEPLATE.base);
}

/// Bottom panels' top and height.
const BOT_Y: f32 = 598.0;
const BOT_H: f32 = 222.0;

impl BPitchEditor {
    fn select_all(&mut self) {
        let doc = self.params.doc.read().unwrap_or_else(|e| e.into_inner());
        self.selected = doc.notes.iter().map(|n| n.id).collect();
        self.selected_drawn.clear();
    }

    fn graph_undo(&mut self, steps: usize) {
        let doc_lock = self.params.doc.clone();
        let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
        self.history.undo(&mut doc, steps);
        self.forget_missing(&doc);
    }

    fn graph_redo(&mut self, steps: usize) {
        let doc_lock = self.params.doc.clone();
        let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
        self.history.redo(&mut doc, steps);
        self.forget_missing(&doc);
    }

    fn forget_missing(&mut self, doc: &crate::doc::TuneDoc) {
        self.selected.retain(|id| doc.notes.iter().any(|n| n.id == *id));
        self.selected_drawn.retain(|id| doc.drawn.iter().any(|d| d.id == *id));
    }

    /// The correction shown: the first selected note's, or the new-scan settings.
    fn shown(&self) -> (NoteParams, SegParams) {
        let doc = self.params.doc.read().unwrap_or_else(|e| e.into_inner());
        doc.notes.iter().find(|n| self.selected.contains(&n.id)).map_or((doc.new_params, doc.new_seg), |n| (n.params, n.seg))
    }

    /// Applies a correction change to the selection (or the new-scan settings).
    fn apply(&mut self, out: KnobOut, label: &str, f: impl Fn(&mut NoteParams, f32)) {
        let Some(v) = out.value else { return };
        let doc_lock = self.params.doc.clone();
        let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
        if out.started && !self.selected.is_empty() {
            self.history.record(&doc, label, None);
        }
        if self.selected.is_empty() {
            f(&mut doc.new_params, v);
        } else {
            for n in doc.notes.iter_mut().filter(|n| self.selected.contains(&n.id)) {
                f(&mut n.params, v);
            }
        }
        doc.touch();
    }

    fn apply_flag(&mut self, label: &str, f: impl Fn(&mut NoteParams)) {
        let doc_lock = self.params.doc.clone();
        let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
        if self.selected.is_empty() {
            f(&mut doc.new_params);
        } else {
            self.history.record(&doc, label, None);
            for n in doc.notes.iter_mut().filter(|n| self.selected.contains(&n.id)) {
                f(&mut n.params);
            }
        }
        doc.touch();
    }

    /// New segmentation settings: re-cuts the selection, or sets the new-scan settings.
    fn apply_seg(&mut self, seg: SegParams, label: &str) {
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let grid = self.params.scale.get().grid();
        let doc_lock = self.params.doc.clone();
        let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
        if self.selected.is_empty() {
            doc.new_seg = seg;
            doc.touch();
            return;
        }
        self.history.record(&doc, label, None);
        let hop_s = doc.hop_s(sr);
        let sel = self.selected.clone();
        self.selected = doc.resegment(&sel, &grid, seg, hop_s);
    }

    fn header(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter) {
        panel.text(painter, 20.0, 24.0, Align2::LEFT_CENTER, "B-PITCH", FontId::proportional(panel.len(19.0)), INK);
        panel.text(painter, 112.0, 25.0, Align2::LEFT_CENTER, "PITCH CORRECTION EDITOR", panel.font(8.5), DIM);
        panel.text(painter, 1182.0, 24.0, Align2::RIGHT_CENTER, crate::SERIES.badge, panel.font(8.5), FACEPLATE.accent);
        let p = self.params.clone();

        if lamp(ui, panel.rect(300.0, 12.0, 88.0, 24.0), "EXPORT MIDI", false, AMBER).on_hover_text("Saves the corrected notes as a MIDI file, with the pitch contour as pitch bend (±2 semitones)").clicked() {
            self.export_midi();
        }
        LampButton::new(&p.receive_midi, setter).lamp(CORRECTED).text("RECEIVE MIDI").show(ui, panel.rect(396.0, 12.0, 92.0, 24.0)).on_hover_text("MIDI notes held during playback become the target, overriding the notes");
        let flash = self.sent_at.is_some_and(|t| t.elapsed() < Duration::from_millis(600));
        if lamp(ui, panel.rect(500.0, 12.0, 92.0, 24.0), "SEND TO ALL", flash, AMBER).on_hover_text("Sends this root, scale and note rules to every other B-Pitch and B-Pitch RT that receives keys").clicked() {
            let _ = bus::send(self.shared.bus_id, &p.scale.get());
            self.sent_at = Some(Instant::now());
        }
        LampButton::new(&p.receive_key, setter).lamp(CORRECTED).text("RECEIVE KEY").show(ui, panel.rect(600.0, 12.0, 90.0, 24.0)).on_hover_text("Take scales sent from other instances");
        if self.received_at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            panel.text(painter, 645.0, 43.0, Align2::CENTER_CENTER, "scale received", panel.font(7.0), CORRECTED);
        }
        let prefs_resp = lamp(ui, panel.rect(702.0, 12.0, 96.0, 24.0), "PREFERENCES", false, AMBER);
        egui::Popup::menu(&prefs_resp).id(ui.scope_id().with("prefs_menu")).show(|ui| {
            let mut prefs = p.prefs.write().unwrap_or_else(|e| e.into_inner());
            ui.checkbox(&mut prefs.follow, "Follow Timeline");
            ui.separator();
            ui.label(egui::RichText::new("Time Display").small().color(DIM));
            ui.radio_value(&mut prefs.time, TimeDisplay::MinSec, "Minutes / Seconds");
            ui.radio_value(&mut prefs.time, TimeDisplay::BarsBeats, "Bars / Beats");
            ui.radio_value(&mut prefs.time, TimeDisplay::Samples, "Samples");
            ui.separator();
            ui.label(egui::RichText::new("Waveform Overview").small().color(DIM));
            let mut field = prefs.field_of_view;
            ui.radio_value(&mut field, false, "Track Overview");
            ui.radio_value(&mut field, true, "Field of View");
            prefs.field_of_view = field;
            ui.separator();
            ui.checkbox(&mut prefs.key_tone, "Piano keys play a tone");
        });
        LampButton::new(&p.bypass, setter).lamp(RED).text("BYPASS").show(ui, panel.rect(812.0, 12.0, 64.0, 24.0));
        // Meters
        for (k, (db, label)) in [(self.input, "IN"), (self.output, "OUT")].into_iter().enumerate() {
            let y = 14.0 + k as f32 * 12.0;
            panel.text(painter, 908.0, y + 4.0, Align2::RIGHT_CENTER, label, panel.font(7.0), DIM);
            look::hbar(painter, panel.rect(912.0, y, 120.0, 8.0), db, -28.0, 0.0);
        }
        if let Some((text, at)) = &self.status {
            if at.elapsed() < Duration::from_secs(4) {
                panel.text(painter, 300.0, 44.0, Align2::LEFT_CENTER, text, panel.font(7.5), CORRECTED);
            }
        }
    }

    fn export_midi(&mut self) {
        let sr = self.shared.sample_rate.load(Ordering::Relaxed);
        let tempo = self.shared.tempo.load(Ordering::Relaxed);
        let latest = self.shared.latest.lock().ok().and_then(|l| l.clone());
        let bytes = {
            let doc = self.params.doc.read().unwrap_or_else(|e| e.into_inner());
            if doc.notes.is_empty() {
                self.status = Some(("Nothing scanned to export yet".into(), Instant::now()));
                return;
            }
            let notes: Vec<_> = if self.selected.is_empty() { doc.notes.clone() } else { doc.notes.iter().filter(|n| self.selected.contains(&n.id)).cloned().collect() };
            let render = latest.map(|p| p.render.clone()).unwrap_or_default();
            craft_tune::segment::export_midi(&notes, &render, 0, doc.hop_s(sr), tempo)
        };
        let Some(path) = rfd::FileDialog::new().add_filter("MIDI file", &["mid"]).set_file_name("B-Pitch.mid").save_file() else { return };
        self.status = Some(match std::fs::write(&path, bytes) {
            Ok(()) => (format!("Exported {}", path.display()), Instant::now()),
            Err(e) => (format!("Couldn't write the MIDI file: {e}"), Instant::now()),
        });
    }

    fn global(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter) {
        section(panel, painter, 16.0, BOT_Y, 160.0, BOT_H, "GLOBAL CORRECTION");
        let p = self.params.clone();
        look::caption(panel, painter, 96.0, BOT_Y + 22.0, "REFERENCE  Hz");
        SegmentReadout::new(&p.reference, setter, SegmentDisplay { digits: 5, ..READOUT }).text(format!("{:.1}", p.reference.value())).show(ui, panel.rect(46.0, BOT_Y + 32.0, 100.0, 26.0)).on_hover_text("A = 440 Hz by default. Set it before scanning: changing it afterwards needs a new scan");
        let scan_ref = self.params.doc.read().map(|d| d.scan_ref_hz).unwrap_or(0.0);
        if scan_ref > 0.0 && (scan_ref - p.reference.value()).abs() > 0.05 {
            panel.text(painter, 96.0, BOT_Y + 66.0, Align2::CENTER_CENTER, &format!("scanned at {scan_ref:.1} Hz: rescan"), panel.font(7.0), RED);
        }
        look::caption(panel, painter, 96.0, BOT_Y + 82.0, "PITCH SHIFT  st");
        SegmentReadout::new(&p.shift, setter, SegmentDisplay { digits: 3, ..READOUT }).text(format!("{:+}", p.shift.value()).replace("+0", "0")).show(ui, panel.rect(60.0, BOT_Y + 92.0, 72.0, 26.0)).on_hover_text("Shifts everything scanned, in semitones");
        LampButton::new(&p.formant, setter).lamp(AMBER).text("FORMANT").show(ui, panel.rect(46.0, BOT_Y + 136.0, 100.0, 28.0)).on_hover_text("Formant corrected: the voice keeps its character as it's shifted");
        panel.text(painter, 96.0, BOT_Y + 174.0, Align2::CENTER_CENTER, if p.formant.value() { "corrected" } else { "non-corrected" }, panel.font(7.5), DIM);
        let ms = self.shared.latency.load(Ordering::Relaxed) as f32 / self.shared.sample_rate.load(Ordering::Relaxed).max(1.0) * 1000.0;
        panel.text(painter, 96.0, BOT_Y + 204.0, Align2::CENTER_CENTER, &format!("latency {ms:.1} ms"), panel.font(7.0), DIM);
    }

    fn segmentation(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter) {
        let (x0, w) = (186.0, 260.0);
        section(panel, painter, x0, BOT_Y, w, BOT_H, "SEGMENTATION");
        let store = self.params.scale.clone();
        let state = store.get();
        let retarget = !self.selected.is_empty();

        look::caption(panel, painter, x0 + 40.0, BOT_Y + 20.0, "ROOT");
        let root_resp = text_box(ui, panel.rect(x0 + 12.0, BOT_Y + 30.0, 56.0, 26.0), state.root_name(), AMBER, panel.len(12.0), "The scale's root");
        let mut changed_scale = false;
        egui::Popup::menu(&root_resp).id(ui.scope_id().with("root_menu")).show(|ui| {
            for (i, n) in NOTE_NAMES.iter().enumerate() {
                if ui.selectable_label(state.root as usize == i, *n).clicked() {
                    store.edit(|s| s.root = i as u8);
                    changed_scale = true;
                    ui.close();
                }
            }
        });
        look::caption(panel, painter, x0 + 160.0, BOT_Y + 20.0, "SCALE");
        let scale_resp = text_box(ui, panel.rect(x0 + 76.0, BOT_Y + 30.0, 172.0, 26.0), &state.label(), AMBER, panel.len(10.5), "The scale: it sets the correction grid (an asterisk means it has been edited)");
        egui::Popup::menu(&scale_resp).id(ui.scope_id().with("scale_menu")).show(|ui| {
            ui.set_min_width(200.0);
            let mut group = "";
            for (i, sc) in PRESETS.iter().enumerate() {
                if sc.group != group {
                    group = sc.group;
                    ui.label(egui::RichText::new(group).small().color(DIM));
                }
                if ui.selectable_label(state.preset == i, sc.name).clicked() {
                    store.edit(|s| s.set_preset(i));
                    changed_scale = true;
                    ui.close();
                }
            }
        });
        if lamp(ui, panel.rect(x0 + 12.0, BOT_Y + 66.0, 76.0, 24.0), "EDIT SCALE", self.edit_scale, AMBER).on_hover_text("One octave in view, with each note's tuning in cents to adjust").clicked() {
            self.edit_scale = !self.edit_scale;
            if self.edit_scale {
                self.view_before_edit = Some(self.view);
                let c = (((self.view.lo + self.view.hi) / 2.0 - 6.0 - state.root as f32) / 12.0).round() * 12.0 + state.root as f32;
                self.view.lo = c - 0.5;
                self.view.hi = c + 12.5;
            } else if let Some(v) = self.view_before_edit.take() {
                self.view.lo = v.lo;
                self.view.hi = v.hi;
            }
        }
        if lamp(ui, panel.rect(x0 + 94.0, BOT_Y + 66.0, 76.0, 24.0), "RESET SCALE", false, AMBER).on_hover_text("Undo every edit to the scale").clicked() {
            store.edit(|s| s.reset_scale());
            changed_scale = true;
        }
        let progress = self.shared.key_progress.load(Ordering::Relaxed);
        let listening = progress >= 0.0;
        let detect = if listening { format!("{:.0}%", progress * 100.0) } else { "DETECT".to_owned() };
        if lamp(ui, panel.rect(x0 + 176.0, BOT_Y + 66.0, 72.0, 24.0), &detect, listening, CORRECTED).on_hover_text("Listens during playback and sets the root and scale").clicked() {
            self.shared.key_request.store(if listening { REQ_CANCEL } else { REQ_START }, Ordering::Relaxed);
        }
        let result = self.shared.key_result.swap(-1, Ordering::Relaxed);
        if result >= 0 {
            let minor = result % 2 == 1;
            let preset = breakers_pitch::preset_for_detected(if minor { craft_tune::notes::Scale::Minor } else { craft_tune::notes::Scale::Major });
            store.edit(|s| {
                s.root = (result / 2) as u8 % 12;
                s.set_preset(preset);
            });
            changed_scale = true;
        }
        let group = self.params.group_octaves.load(Ordering::Relaxed);
        if lamp(ui, panel.rect(x0 + 12.0, BOT_Y + 96.0, 112.0, 22.0), "GROUP OCTAVES", group, AMBER).on_hover_text("Edits in the piano roll apply to the note in every octave").clicked() {
            self.params.group_octaves.store(!group, Ordering::Relaxed);
        }
        if lamp(ui, panel.rect(x0 + 130.0, BOT_Y + 96.0, 118.0, 22.0), "RE-SEGMENT", false, AMBER).on_hover_text("Cuts the selected notes again with the current scale, Tolerance and Vibrato").clicked() && retarget {
            let (_, seg) = self.shown();
            self.apply_seg(seg, "Re-Segment");
        }
        if changed_scale && retarget {
            let (_, seg) = self.shown();
            self.apply_seg(seg, "Scale");
        }

        // Tolerance and Vibrato segmentation
        let (_, seg) = self.shown();
        let (out, _) = knob(ui, panel, "tolerance", x0 + 64.0, BOT_Y + 160.0, 40.0, "TOLERANCE", seg.tolerance_ms, Range::lin(0.0, 300.0, 40.0), &format!("{:.0}", seg.tolerance_ms), true);
        if out.stopped {
            if let Some(v) = out.value.or(Some(seg.tolerance_ms)) {
                self.apply_seg(SegParams { tolerance_ms: v.round(), ..seg }, "Tolerance");
            }
        } else if let Some(v) = out.value {
            // Shown while dragging; applied on release (re-cutting is heavy)
            let doc_lock = self.params.doc.clone();
            let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
            if self.selected.is_empty() {
                doc.new_seg.tolerance_ms = v.round();
            } else {
                for n in doc.notes.iter_mut().filter(|n| self.selected.contains(&n.id)) {
                    n.seg.tolerance_ms = v.round();
                }
            }
        }
        if lamp(ui, panel.rect(x0 + 140.0, BOT_Y + 144.0, 96.0, 30.0), "VIBRATO", seg.vibrato, VIBRATO_LAMP).on_hover_text("Finds natural vibrato and keeps it inside one note (red highlight)").clicked() {
            self.apply_seg(SegParams { vibrato: !seg.vibrato, ..seg }, "Vibrato Segmentation");
        }
        panel.text(painter, x0 + 130.0, BOT_Y + 208.0, Align2::CENTER_CENTER, if retarget { "applies to the selected notes" } else { "sets new scans (nothing selected)" }, panel.font(7.0), DIM);
    }

    fn tools(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter) {
        let (x0, w) = (456.0, 220.0);
        section(panel, painter, x0, BOT_Y, w, BOT_H, "GRAPHIC TOOLS");
        for (i, t) in Tool::ALL.into_iter().enumerate() {
            let (col, row) = (i % 4, i / 4);
            let r = panel.rect(x0 + 10.0 + col as f32 * 51.0, BOT_Y + 18.0 + row as f32 * 30.0, 48.0, 26.0);
            if lamp(ui, r, t.name(), self.tool == t, AMBER).on_hover_text(t.tip()).clicked() {
                self.tool = t;
                self.line_pts.clear();
            }
        }
        // Undo / redo with their histories
        let undo_labels = self.history.undo_labels();
        let redo_labels = self.history.redo_labels();
        let ur = lamp(ui, panel.rect(x0 + 10.0, BOT_Y + 84.0, 64.0, 24.0), "UNDO", false, if self.history.can_undo() { AMBER } else { DIM });
        if ur.clicked() && self.history.can_undo() {
            self.graph_undo(1);
        }
        let mut jump: Option<(bool, usize)> = None;
        let um = lamp(ui, panel.rect(x0 + 76.0, BOT_Y + 84.0, 22.0, 24.0), "v", false, AMBER).on_hover_text("Undo history");
        egui::Popup::menu(&um).id(ui.scope_id().with("undo_menu")).show(|ui| {
            if undo_labels.is_empty() {
                ui.label("Nothing to undo");
            }
            for (k, l) in undo_labels.iter().enumerate() {
                if ui.button(format!("{}. {l}", k + 1)).clicked() {
                    jump = Some((true, k + 1));
                    ui.close();
                }
            }
        });
        let rr = lamp(ui, panel.rect(x0 + 108.0, BOT_Y + 84.0, 64.0, 24.0), "REDO", false, if self.history.can_redo() { AMBER } else { DIM });
        if rr.clicked() && self.history.can_redo() {
            self.graph_redo(1);
        }
        let rm = lamp(ui, panel.rect(x0 + 174.0, BOT_Y + 84.0, 22.0, 24.0), "v", false, AMBER).on_hover_text("Redo history");
        egui::Popup::menu(&rm).id(ui.scope_id().with("redo_menu")).show(|ui| {
            if redo_labels.is_empty() {
                ui.label("Nothing to redo");
            }
            for (k, l) in redo_labels.iter().enumerate() {
                if ui.button(format!("{}. {l}", k + 1)).clicked() {
                    jump = Some((false, k + 1));
                    ui.close();
                }
            }
        });
        match jump {
            Some((true, n)) => self.graph_undo(n),
            Some((false, n)) => self.graph_redo(n),
            None => {}
        }
        // Selection
        if lamp(ui, panel.rect(x0 + 10.0, BOT_Y + 122.0, 98.0, 26.0), "SELECT ALL", false, AMBER).on_hover_text("Selects every note (Ctrl+A)").clicked() {
            self.select_all();
        }
        if lamp(ui, panel.rect(x0 + 112.0, BOT_Y + 122.0, 98.0, 26.0), "CLEAR SEL.", false, RED).on_hover_text("Clear Selection: erases the selected notes and their scan, so the next playback scans them again").clicked() {
            let doc_lock = self.params.doc.clone();
            let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
            let span = doc.span_of(&self.selected);
            if span.is_some() || !self.selected_drawn.is_empty() {
                self.history.record(&doc, "Clear Selection", span);
                let (sel, drawn) = (self.selected.clone(), self.selected_drawn.clone());
                doc.clear(&sel, &drawn);
                self.selected.clear();
                self.selected_drawn.clear();
            }
        }
        let armed = self.clear_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        if lamp(ui, panel.rect(x0 + 10.0, BOT_Y + 156.0, 200.0, 24.0), if armed { "CLICK AGAIN TO CLEAR ALL" } else { "CLEAR ALL" }, armed, RED).on_hover_text("Erases the whole scan (after changing the reference pitch, or to start over)").clicked() {
            if armed {
                let doc_lock = self.params.doc.clone();
                let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                doc.clear_all();
                self.history = History::default();
                self.selected.clear();
                self.selected_drawn.clear();
                self.clear_armed = None;
            } else {
                self.clear_armed = Some(Instant::now());
            }
        }
        let count = self.selected.len();
        let text = match (count, self.selected_drawn.len()) {
            (0, 0) => "nothing selected".to_owned(),
            (0, _) => "drawn curve selected (Delete removes it)".to_owned(),
            (1, _) => "1 note selected".to_owned(),
            (n, _) => format!("{n} notes selected"),
        };
        panel.text(painter, x0 + w / 2.0, BOT_Y + 200.0, Align2::CENTER_CENTER, &text, panel.font(7.5), if count > 0 { DETECTED } else { DIM });
    }

    fn correction(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter) {
        let (x0, w) = (686.0, 170.0);
        section(panel, painter, x0, BOT_Y, w, BOT_H, "CORRECTION");
        let (np, _) = self.shown();
        // A selected drawn curve: its smoothing
        if !self.selected_drawn.is_empty() && self.selected.is_empty() {
            let doc_lock = self.params.doc.clone();
            let speed = doc_lock.read().map(|d| d.drawn.iter().find(|c| self.selected_drawn.contains(&c.id)).map_or(0.0, |c| c.speed_ms)).unwrap_or(0.0);
            let (out, _) = knob(ui, panel, "drawn_speed", x0 + 85.0, BOT_Y + 70.0, 50.0, "CURVE SPEED", speed.max(0.1), Range::log(0.1, 800.0, 0.1), &fmt_ms(speed.max(0.1)), true);
            if let Some(v) = out.value {
                let mut doc = doc_lock.write().unwrap_or_else(|e| e.into_inner());
                if out.started {
                    self.history.record(&doc, "Curve Speed", None);
                }
                for c in doc.drawn.iter_mut().filter(|c| self.selected_drawn.contains(&c.id)) {
                    c.speed_ms = if v <= 0.11 { 0.0 } else { v };
                }
                doc.touch();
            }
            panel.text(painter, x0 + 85.0, BOT_Y + 150.0, Align2::CENTER_CENTER, "smooths the drawn curve", panel.font(7.0), DIM);
            return;
        }
        let (out, _) = knob(ui, panel, "speed", x0 + 44.0, BOT_Y + 52.0, 42.0, "SPEED ms", np.speed_ms, Range::log(0.1, 800.0, 15.0), &fmt_ms(np.speed_ms), true);
        self.apply(out, "Speed", |p, v| p.speed_ms = (v * 10.0).round() / 10.0);
        let (out, _) = knob(ui, panel, "transition", x0 + 126.0, BOT_Y + 52.0, 42.0, "TRANSITION", np.transition_ms, Range::log(0.1, 800.0, 120.0), &fmt_ms(np.transition_ms), true);
        self.apply(out, "Note Transition", |p, v| p.transition_ms = (v * 10.0).round() / 10.0);
        let (out, _) = knob(ui, panel, "ratio", x0 + 44.0, BOT_Y + 148.0, 42.0, "RATIO %", np.ratio * 100.0, Range::lin(0.0, 100.0, 100.0), &format!("{:.1}", np.ratio * 100.0), true);
        self.apply(out, "Ratio", |p, v| p.ratio = (v * 10.0).round() / 1000.0);
        let styles = lamp(ui, panel.rect(x0 + 96.0, BOT_Y + 134.0, 62.0, 26.0), "STYLES", false, AMBER).on_hover_text("Correction styles for the selected notes (or new scans)");
        let mut pick: Option<usize> = None;
        egui::Popup::menu(&styles).id(ui.scope_id().with("styles_menu")).show(|ui| {
            for (i, s) in STYLES.iter().enumerate() {
                if ui.button(s.name).on_hover_text(s.description).clicked() {
                    pick = Some(i);
                    ui.close();
                }
            }
        });
        if let Some(i) = pick {
            let st = &STYLES[i];
            let params = st.params;
            self.apply_flag(st.name, |p| *p = params);
            if let Some(seg) = st.seg {
                self.apply_seg(seg, st.name);
            }
        }
        panel.text(painter, x0 + w / 2.0, BOT_Y + 208.0, Align2::CENTER_CENTER, if self.selected.is_empty() { "new scans" } else { "selected notes" }, panel.font(7.0), DIM);
    }

    fn vibrato(&mut self, ui: &mut Ui, panel: &Panel, painter: &Painter) {
        let (x0, w) = (866.0, 318.0);
        section(panel, painter, x0, BOT_Y, w, BOT_H, "VIBRATO");
        let (np, seg) = self.shown();
        // Natural
        panel.text(painter, x0 + 12.0, BOT_Y + 16.0, Align2::LEFT_CENTER, "NATURAL", panel.font(8.0), DIM);
        if lamp(ui, panel.rect(x0 + 12.0, BOT_Y + 30.0, 70.0, 26.0), "ON", np.natural_on, VIBRATO_LAMP).on_hover_text("Changes the natural vibrato where it was found (Vibrato segmentation must be on)").clicked() {
            let on = !np.natural_on;
            self.apply_flag("Natural Vibrato", move |p| p.natural_on = on);
        }
        if !seg.vibrato {
            panel.text(painter, x0 + 47.0, BOT_Y + 66.0, Align2::CENTER_CENTER, "needs Vibrato seg.", panel.font(6.5), DIM);
        }
        let en = np.natural_on;
        let (out, _) = knob(ui, panel, "nat_amount", x0 + 140.0, BOT_Y + 52.0, 38.0, "AMOUNT %", np.natural_amount * 100.0, Range::lin(0.0, 200.0, 100.0), &format!("{:.0}", np.natural_amount * 100.0), en);
        self.apply(out, "Vibrato Amount", |p, v| p.natural_amount = v.round() / 100.0);
        let (out, _) = knob(ui, panel, "nat_attack", x0 + 214.0, BOT_Y + 52.0, 38.0, "ATTACK ms", np.natural_attack_ms, Range::lin(0.0, 1000.0, 0.0), &format!("{:.0}", np.natural_attack_ms), en);
        self.apply(out, "Vibrato Attack", |p, v| p.natural_attack_ms = v.round());
        panel.line(painter, (x0 + 10.0, BOT_Y + 100.0), (x0 + w - 10.0, BOT_Y + 100.0), 1.0, Color32::from_white_alpha(18));

        // Synthetic
        panel.text(painter, x0 + 12.0, BOT_Y + 112.0, Align2::LEFT_CENTER, "SYNTHETIC", panel.font(8.0), DIM);
        if lamp(ui, panel.rect(x0 + 12.0, BOT_Y + 124.0, 56.0, 24.0), "ON", np.synth_on, CORRECTED).on_hover_text("Adds a vibrato of its own to each note").clicked() {
            let on = !np.synth_on;
            self.apply_flag("Synthetic Vibrato", move |p| p.synth_on = on);
        }
        let wave = text_box(ui, panel.rect(x0 + 12.0, BOT_Y + 154.0, 56.0, 22.0), np.synth_shape.name(), AMBER, panel.len(8.0), "The waveform");
        let mut shape: Option<SynthShape> = None;
        egui::Popup::menu(&wave).id(ui.scope_id().with("wave_menu")).show(|ui| {
            for s in SynthShape::ALL {
                if ui.selectable_label(np.synth_shape == s, s.name()).clicked() {
                    shape = Some(s);
                    ui.close();
                }
            }
        });
        if let Some(s) = shape {
            self.apply_flag("Vibrato Waveform", move |p| p.synth_shape = s);
        }
        let en = np.synth_on;
        let ks = 30.0;
        let (out, _) = knob(ui, panel, "syn_pre", x0 + 104.0, BOT_Y + 154.0, ks, "PRE-DELAY", np.synth_predelay_ms, Range::lin(0.0, 2000.0, 0.0), &format!("{:.0}", np.synth_predelay_ms), en);
        self.apply(out, "Vibrato Pre-delay", |p, v| p.synth_predelay_ms = v.round());
        let (out, _) = knob(ui, panel, "syn_rate", x0 + 158.0, BOT_Y + 154.0, ks, "RATE Hz", np.synth_rate_hz, Range::lin(1.0, 20.0, 5.0), &format!("{:.1}", np.synth_rate_hz), en);
        self.apply(out, "Vibrato Rate", |p, v| p.synth_rate_hz = (v * 10.0).round() / 10.0);
        let (out, _) = knob(ui, panel, "syn_depth", x0 + 212.0, BOT_Y + 154.0, ks, "DEPTH ct", np.synth_depth_cents, Range::lin(0.0, 400.0, 0.0), &format!("{:.0}", np.synth_depth_cents), en);
        self.apply(out, "Vibrato Depth", |p, v| p.synth_depth_cents = v.round());
        let (out, _) = knob(ui, panel, "syn_attack", x0 + 266.0, BOT_Y + 154.0, ks, "ATTACK", np.synth_attack_ms, Range::lin(0.0, 1000.0, 0.0), &format!("{:.0}", np.synth_attack_ms), en);
        self.apply(out, "Vibrato Attack", |p, v| p.synth_attack_ms = v.round());
    }
}

/// The natural vibrato lamp: the red of the vibrato highlights.
const VIBRATO_LAMP: Color32 = look::VIBRATO;
