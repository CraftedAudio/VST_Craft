//! The B-Harmony editor.

mod graph;
mod keyboard;
mod mods;
mod modslots;
mod panel;

use crate::params::{BHarmonyParams, Snapshot};
use crate::Shared;
use breakers_kit::controls::{led_ladder, DialScale, SegmentDisplay, SegmentReadout};
use breakers_kit::panel::keep_aspect;
use breakers_kit::{toolbar, Faceplate, Finish, HwKnob, KnobLook, LampButton, Panel};
use craft_gui::history::History as UndoHistory;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Rect, Sense, Stroke, Ui};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;
use nice_plug_egui::resizable_window::ResizableWindow;
use nice_plug_egui::{create_egui_editor, EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: egui::Vec2 = vec2(1160.0, 880.0);
const TOOLBAR: f32 = 30.0;
const MAX_SNAPSHOTS: usize = 32;

const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(30, 28, 42), ink: Color32::from_rgb(226, 222, 236), accent: Color32::from_rgb(255, 170, 80), finish: Finish::Satin, corner: 8.0 };
pub(crate) const INK: Color32 = Color32::from_rgb(226, 222, 236);
pub(crate) const DIM: Color32 = Color32::from_rgb(150, 144, 170);
pub(crate) const AMBER: Color32 = Color32::from_rgb(255, 170, 80);
const TEAL: Color32 = Color32::from_rgb(80, 210, 200);
const READOUT: SegmentDisplay = SegmentDisplay { on: Color32::from_rgb(255, 170, 80), ghost: 0.06, background: Color32::from_rgb(16, 12, 20), digits: 5, slant: 0.0 };

pub fn default_state() -> Arc<EguiEditorState> {
    craft_gui::window::editor_state(DESIGN, TOOLBAR)
}

pub fn create(params: Arc<BHarmonyParams>, shared: Arc<Shared>, state: Arc<EguiEditorState>) -> Option<EguiEditor<BHarmonyEditor>> {
    let mut hint = ResizeHint::default();
    hint.can_resize = true;
    hint.can_resize_horizontally = true;
    hint.can_resize_vertically = true;
    let repaint = shared.repaint.clone();
    let undo = UndoHistory::new(params.as_ref());
    let min_note = params.min_note.value();
    let snapshot = params.snapshot.value();
    create_egui_editor(
        state,
        repaint,
        EguiNiceSettings::new().with_tile("B-Harmony").with_resize_hint(hint),
        BHarmonyEditor {
            params,
            shared,
            gui: None,
            undo,
            presets: PresetBrowser::new(crate::factory::PLUGIN, env!("CARGO_PKG_VERSION"), crate::factory::FACTORY, crate::factory::NOT_IN_PRESETS),
            last_min_note: min_note,
            last_snapshot: snapshot,
            levels: [-150.0; 2],
            last_frame: Instant::now(),
            histories: mods::Histories::default(),
        },
    )
}

pub struct BHarmonyEditor {
    params: Arc<BHarmonyParams>,
    shared: Arc<Shared>,
    gui: Option<GuiContext>,
    undo: UndoHistory,
    presets: PresetBrowser,
    last_min_note: i32,
    last_snapshot: i32,
    levels: [f32; 2],
    last_frame: Instant,
    histories: mods::Histories,
}

fn knob_look() -> KnobLook {
    KnobLook::skirted().colors(Color32::from_gray(20), Color32::from_rgb(62, 56, 82), Color32::WHITE)
}

/// A knob with its label underneath and optional end labels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn knob<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, at: (f32, f32), size: f32, label: &str, ends: &[&str]) {
    HwKnob::new(param, setter).look(knob_look()).scale(DialScale::ticks(11, DIM).labels(ends)).show(ui, panel.square(at.0, at.1, size));
    panel.label(painter, at.0, at.1 + size * 0.5 + 6.0, label, 8.0, INK);
}

fn triangle(painter: &Painter, c: egui::Pos2, s: f32, dir: f32, color: Color32) {
    let pts = if dir < 0.0 {
        vec![pos2(c.x - s, c.y), pos2(c.x + s, c.y - s), pos2(c.x + s, c.y + s)]
    } else {
        vec![pos2(c.x + s, c.y), pos2(c.x - s, c.y - s), pos2(c.x - s, c.y + s)]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// A value box with arrows that steps an enum or integer parameter.
pub(crate) fn stepper<P: Param>(ui: &mut Ui, panel: &Panel, setter: &ParamSetter, param: &P, area: Rect, text: &str) {
    let r = panel.rect(area.min.x, area.min.y, area.width(), area.height());
    let painter = ui.painter_at(r.expand(2.0));
    painter.rect_filled(r, CornerRadius::same((r.height() * 0.5) as u8), Color32::from_rgb(54, 46, 72));
    let arrow_w = r.height();
    let left = Rect::from_min_size(r.min, vec2(arrow_w, r.height()));
    let right = Rect::from_min_size(pos2(r.right() - arrow_w, r.top()), vec2(arrow_w, r.height()));
    triangle(&painter, left.center(), r.height() * 0.16, -1.0, DIM);
    triangle(&painter, right.center(), r.height() * 0.16, 1.0, DIM);
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional((r.height() * 0.5).min(16.0)), INK);
    let steps = param.step_count().unwrap_or(1).max(1);
    let index = (param.unmodulated_normalized_value() * steps as f32).round() as i32;
    for (rect, delta) in [(left, -1), (right, 1)] {
        if ui.allocate_rect(rect, Sense::click()).clicked() {
            let i = (index + delta).clamp(0, steps as i32);
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, i as f32 / steps as f32);
            setter.end_set_parameter(param);
        }
    }
}

/// Whether a parameter belongs in snapshots: the harmony controls and their modulation
/// assignments, not the modulators' own settings.
fn in_snapshot(id: &str) -> bool {
    if ["rule_", "m1_", "m2_", "m3_", "m4_"].iter().any(|p| id.starts_with(p)) {
        return false;
    }
    id.starts_with("note_") || (1..=8).any(|n| id.ends_with(&format!("_{n}")))
}

impl NiceEguiApp for BHarmonyEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        theme::apply(&egui_ctx);
        self.gui = Some(nice_gui_ctx);
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.shared.mouse_note.store(-1, Ordering::Relaxed);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.clone() else { return };
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        for c in 0..2 {
            let p = self.shared.output_peak[c].swap(0.0, Ordering::Relaxed);
            self.levels[c] = (20.0 * (p + 1e-9).log10()).max(self.levels[c] - 30.0 * dt);
        }
        let params = self.params.clone();

        // Min Note sets the detector and the latency: the host has to restart the plugin
        if params.min_note.value() != self.last_min_note {
            self.last_min_note = params.min_note.value();
            gui.request_restart();
        }
        // Snapshot recall (from the panel or from automation)
        let snap = params.snapshot.value();
        if snap != self.last_snapshot {
            self.last_snapshot = snap;
            if snap > 0 {
                self.recall(&gui, snap as usize - 1);
            }
        }

        ResizableWindow::new("b_harmony").min_size(DESIGN * 0.6 + vec2(0.0, TOOLBAR)).show(ui, |ui| {
            let setter = gui.param_setter();
            let full = ui.max_rect();
            let bar = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + TOOLBAR));
            let area = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
            // Lock keeps the key and scale when a preset loads
            let kept = (params.key.value(), params.scale.value(), params.key_on.value());
            let loaded = toolbar::show(ui, bar, &mut self.undo, &mut self.presets, &gui, params.as_ref());
            if loaded && params.view.read().map(|v| v.lock).unwrap_or(false) {
                let set_int = |p: &IntParam, v: i32| {
                    setter.begin_set_parameter(p);
                    setter.set_parameter(p, v);
                    setter.end_set_parameter(p);
                };
                set_int(&params.key, kept.0);
                set_int(&params.scale, kept.1);
                setter.begin_set_parameter(&params.key_on);
                setter.set_parameter(&params.key_on, kept.2);
                setter.end_set_parameter(&params.key_on);
            }
            let panel = Panel::fit(area, DESIGN);
            ui.painter().rect_filled(area, 0.0, Color32::from_gray(10));
            self.panel(ui, &panel, &setter, &gui, &params);
            toolbar::track_undo(ui, &mut self.undo);
        });
        keep_aspect(ui, DESIGN, TOOLBAR);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

impl BHarmonyEditor {
    fn capture(&self) -> Snapshot {
        let mut snap = Snapshot::default();
        for (id, ptr, _) in self.params.param_map() {
            if in_snapshot(&id) {
                // SAFETY: The pointers come from the plugin's own live parameters
                snap.values.insert(id, unsafe { ptr.unmodulated_normalized_value() });
            }
        }
        snap
    }

    fn recall(&self, gui: &GuiContext, index: usize) {
        let Some(snap) = self.params.snapshots.read().ok().and_then(|s| s.get(index).cloned()) else { return };
        for (id, ptr, _) in self.params.param_map() {
            if let Some(&norm) = snap.values.get(&id) {
                // SAFETY: As in `capture`
                unsafe {
                    if (ptr.unmodulated_normalized_value() - norm).abs() > 1e-7 {
                        gui.raw_begin_set_parameter(ptr);
                        gui.raw_set_parameter_normalized(ptr, norm);
                        gui.raw_end_set_parameter(ptr);
                    }
                }
            }
        }
    }

    fn section(painter: &Painter, panel: &Panel, x: f32, y: f32, w: f32, h: f32) {
        painter.rect_filled(panel.rect(x, y, w, h), (8.0 * panel.scale) as u8, Color32::from_rgb(40, 36, 54));
    }

    fn panel(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, gui: &GuiContext, p: &BHarmonyParams) {
        let painter = ui.painter_at(panel.rect);
        FACEPLATE.paint(&painter, panel);
        panel.series_badge(&painter, 580.0, 12.0, &crate::SERIES, 8.0, AMBER);
        let view = p.view.read().map(|v| v.clone()).unwrap_or_default();

        // Note generator
        Self::section(&painter, panel, 12.0, 22.0, 300.0, 80.0);
        panel.text(&painter, 24.0, 40.0, Align2::LEFT_CENTER, "B-HARMONY", panel.font(18.0), INK);
        LampButton::new(&p.generate, setter).lamp(TEAL).text("GENERATE NOTES").show(ui, panel.rect(186.0, 28.0, 116.0, 26.0)).on_hover_text("Create notes from the singing (they play through the chord map)");
        panel.text(&painter, 24.0, 64.0, Align2::LEFT_CENTER, "MIN NOTE", panel.font(7.0), DIM);
        stepper(ui, panel, setter, &p.min_note, Rect::from_min_size(pos2(22.0, 72.0), vec2(74.0, 22.0)), &crate::music::note_name(p.min_note.value()));
        panel.text(&painter, 110.0, 64.0, Align2::LEFT_CENTER, "TOLERANCE TIME", panel.font(7.0), DIM);
        if p.tol_sync.value() {
            stepper(ui, panel, setter, &p.tol_note, Rect::from_min_size(pos2(108.0, 72.0), vec2(84.0, 22.0)), &p.tol_note.to_string());
        } else {
            SegmentReadout::new(&p.tol_time, setter, READOUT).text(format!("{:.0}", p.tol_time.value())).show(ui, panel.rect(108.0, 72.0, 84.0, 22.0));
        }
        LampButton::new(&p.tol_sync, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(196.0, 74.0, 36.0, 18.0));
        panel.text(&painter, 242.0, 64.0, Align2::LEFT_CENTER, "CENTS", panel.font(7.0), DIM);
        let cents = p.tol_cents.value();
        SegmentReadout::new(&p.tol_cents, setter, SegmentDisplay { digits: 3, ..READOUT }).text(if cents >= crate::params::CENTS_OFF - 0.5 { "OFF".into() } else { format!("{cents:.0}") }).show(ui, panel.rect(240.0, 72.0, 64.0, 22.0));

        // Key, scale and chords
        Self::section(&painter, panel, 322.0, 22.0, 500.0, 80.0);
        LampButton::new(&p.key_on, setter).lamp(AMBER).text("KEY").round().show(ui, panel.rect(330.0, 30.0, 34.0, 30.0)).on_hover_text("Key & Scale on/off (off: chromatic)");
        stepper(ui, panel, setter, &p.key, Rect::from_min_size(pos2(370.0, 30.0), vec2(104.0, 30.0)), &p.key.to_string());
        stepper(ui, panel, setter, &p.scale, Rect::from_min_size(pos2(480.0, 30.0), vec2(214.0, 30.0)), &p.scale.to_string());
        let toggle = |ui: &mut Ui, rect: Rect, text: &str, on: bool, tip: &str| -> bool {
            let r = panel.rect(rect.min.x, rect.min.y, rect.width(), rect.height());
            let resp = ui.allocate_rect(r, Sense::click()).on_hover_text(tip);
            let painter = ui.painter_at(r);
            painter.rect_filled(r, CornerRadius::same((4.0 * panel.scale) as u8), if on { AMBER } else { Color32::from_rgb(54, 46, 72) });
            painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(9.0), if on { Color32::from_gray(20) } else { INK });
            resp.clicked()
        };
        if toggle(ui, Rect::from_min_size(pos2(700.0, 30.0), vec2(54.0, 30.0)), "LOCK", view.lock, "Keep the key and scale when loading presets") {
            if let Ok(mut v) = p.view.write() {
                v.lock = !v.lock;
            }
        }
        if toggle(ui, Rect::from_min_size(pos2(760.0, 30.0), vec2(54.0, 30.0)), "EDIT", view.show_scale_editor, "Edit the scale (which notes are legal)") {
            if let Ok(mut v) = p.view.write() {
                v.show_scale_editor = !v.show_scale_editor;
                v.show_global = false;
            }
        }
        panel.text(&painter, 390.0, 80.0, Align2::RIGHT_CENTER, "CHORDS", panel.font(8.0), DIM);
        stepper(ui, panel, setter, &p.chord_map, Rect::from_min_size(pos2(400.0, 68.0), vec2(300.0, 24.0)), &p.chord_map.to_string());

        // Mixer
        Self::section(&painter, panel, 832.0, 22.0, 316.0, 80.0);
        panel.text(&painter, 842.0, 36.0, Align2::LEFT_CENTER, "CORRECT", panel.font(8.0), DIM);
        stepper(ui, panel, setter, &p.correction, Rect::from_min_size(pos2(840.0, 48.0), vec2(104.0, 24.0)), &p.correction.to_string());
        knob(ui, panel, &painter, setter, &p.source, (982.0, 54.0), 46.0, "SOURCE", &[]);
        knob(ui, panel, &painter, setter, &p.harmony, (1038.0, 54.0), 46.0, "HARMONY", &[]);
        knob(ui, panel, &painter, setter, &p.output, (1094.0, 54.0), 46.0, "OUT", &[]);
        let segments: Vec<(f32, Color32)> = (0..10).map(|i| {
            let db = -45.0 + i as f32 * 5.0;
            (db, if db >= 0.0 { Color32::from_rgb(255, 70, 50) } else if db >= -10.0 { AMBER } else { TEAL })
        }).collect();
        for c in 0..2 {
            led_ladder(&painter, panel.rect(1126.0 + c as f32 * 9.0, 30.0, 7.0, 66.0), self.levels[c], &segments, true);
        }

        // Keyboard
        let input = Shared::notes(&self.shared.input_notes);
        let triggered = Shared::notes(&self.shared.triggered);
        let detected = Some(self.shared.detected.load(Ordering::Relaxed)).filter(|d| d.is_finite());
        let held = keyboard::show(ui, panel.rect(12.0, 110.0, 1050.0, 54.0), input, triggered, detected);
        self.shared.mouse_note.store(held.unwrap_or(-1), Ordering::Relaxed);
        if toggle(ui, Rect::from_min_size(pos2(1072.0, 124.0), vec2(76.0, 26.0)), "GLOBAL", view.show_global, "Glide, formant correction, global pitch and formant, spread") {
            if let Ok(mut v) = p.view.write() {
                v.show_global = !v.show_global;
                v.show_scale_editor = false;
            }
        }

        // The optional row: global controls or the scale editor
        let row_y = 170.0;
        let main_y = if view.show_global || view.show_scale_editor { 236.0 } else { 172.0 };
        if view.show_global {
            Self::section(&painter, panel, 12.0, row_y, 1136.0, 60.0);
            if p.glide_sync.value() {
                stepper(ui, panel, setter, &p.glide_note, Rect::from_min_size(pos2(24.0, row_y + 18.0), vec2(80.0, 22.0)), &p.glide_note.to_string());
            } else {
                knob(ui, panel, &painter, setter, &p.glide, (64.0, row_y + 26.0), 34.0, "GLIDE", &[]);
            }
            LampButton::new(&p.glide_sync, setter).lamp(AMBER).text("SYNC").show(ui, panel.rect(110.0, row_y + 20.0, 40.0, 18.0));
            knob(ui, panel, &painter, setter, &p.correct_formant, (250.0, row_y + 26.0), 34.0, "CORRECT FORMANT", &[]);
            knob(ui, panel, &painter, setter, &p.global_pitch, (400.0, row_y + 26.0), 34.0, "PITCH", &[]);
            knob(ui, panel, &painter, setter, &p.global_formant, (520.0, row_y + 26.0), 34.0, "FORMANT", &[]);
            knob(ui, panel, &painter, setter, &p.spread, (640.0, row_y + 26.0), 34.0, "SPREAD", &[]);
        } else if view.show_scale_editor {
            Self::section(&painter, panel, 12.0, row_y, 1136.0, 60.0);
            keyboard::scale_editor(ui, panel.rect(24.0, row_y + 6.0, 1112.0, 48.0), setter, p, INK);
        }

        // The modulator section at the bottom (the page can be hidden)
        let bottom = DESIGN.y - 10.0;
        let bar_y = if view.show_mods { bottom - mods::PAGE_H - mods::BAR_H - 4.0 } else { bottom - mods::BAR_H };
        let main_bottom = bar_y - 6.0;

        // Live modulation from the audio thread
        let live: [[f32; 7]; crate::params::VOICES + 1] = std::array::from_fn(|i| std::array::from_fn(|d| self.shared.modulation[i][d].load(Ordering::Relaxed)));
        self.histories.push(&self.shared);

        // Harmony panel, tabs and graph, snapshots
        let main_h = main_bottom - main_y;
        let selected = view.selected.filter(|i| p.voices[*i].active.value());
        let mut select: Option<Option<usize>> = None;
        let panel_live = &live[selected.unwrap_or(crate::params::VOICES)];
        if panel::show(ui, panel, setter, p, selected, Rect::from_min_size(pos2(12.0, main_y), vec2(250.0, main_h)), panel_live) {
            select = Some(None);
        }
        if let Some(s) = graph::tabs(ui, panel.rect(272.0, main_y, 720.0, 24.0), setter, p, selected) {
            select = Some(s);
        }
        let note_voices: Vec<graph::NoteMarker> = self
            .shared
            .note_voices
            .iter()
            .filter_map(|v| {
                let note = v.note.load(Ordering::Relaxed);
                (note >= 0).then(|| graph::NoteMarker {
                    note,
                    level: v.level.load(Ordering::Relaxed),
                    pan: v.pan.load(Ordering::Relaxed),
                    level_db: v.level_db.load(Ordering::Relaxed),
                })
            })
            .collect();
        if let Some(s) = graph::show(ui, panel.rect(272.0, main_y + 30.0, 720.0, main_h - 30.0), setter, p, selected, &note_voices, &live) {
            select = Some(s);
        }
        if let Some(s) = select {
            if let Ok(mut v) = p.view.write() {
                v.selected = s;
            }
        }
        self.snapshots(ui, panel, setter, gui, p, main_y, main_h);

        let (page, toggle) = mods::bar(ui, panel, &painter, view.mod_page, view.show_mods, bar_y);
        if page.is_some() || toggle {
            if let Ok(mut v) = p.view.write() {
                if let Some(page) = page {
                    // Clicking the open page's button closes the section
                    v.show_mods = !(v.show_mods && v.mod_page == page);
                    v.mod_page = page;
                }
                if toggle {
                    v.show_mods = !v.show_mods;
                }
            }
        }
        if view.show_mods {
            mods::page(ui, panel, &painter, setter, p, &self.shared, &self.histories, view.mod_page, bar_y + mods::BAR_H + 4.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn snapshots(&mut self, ui: &mut Ui, panel: &Panel, setter: &ParamSetter, _gui: &GuiContext, p: &BHarmonyParams, y: f32, h: f32) {
        let painter = ui.painter_at(panel.rect);
        Self::section(&painter, panel, 1002.0, y, 146.0, h);
        panel.label(&painter, 1075.0, y + 14.0, "SNAPSHOTS", 9.0, INK);
        let count = p.snapshots.read().map(|s| s.len()).unwrap_or(0);
        let current = p.snapshot.value();
        for i in 0..count {
            let (col, row) = (i % 4, i / 4);
            let r = panel.rect(1012.0 + col as f32 * 32.0, y + 30.0 + row as f32 * 28.0, 28.0, 24.0);
            let resp = ui.allocate_rect(r, Sense::click());
            let sel = current == i as i32 + 1;
            painter.rect_filled(r, CornerRadius::same((12.0 * panel.scale) as u8), if sel { AMBER } else { Color32::from_rgb(110, 50, 70) });
            painter.text(r.center(), Align2::CENTER_CENTER, format!("{}", i + 1), panel.font(9.0), if sel { Color32::from_gray(20) } else { INK });
            if resp.clicked() {
                setter.begin_set_parameter(&p.snapshot);
                setter.set_parameter(&p.snapshot, i as i32 + 1);
                setter.end_set_parameter(&p.snapshot);
            }
            if resp.secondary_clicked() {
                // Right-click overwrites the snapshot with the current harmonies
                let snap = self.capture();
                if let Ok(mut s) = p.snapshots.write() {
                    s[i] = snap;
                }
            }
        }
        // Add and delete
        let add = panel.rect(1012.0, y + h - 76.0, 60.0, 24.0);
        let del = panel.rect(1080.0, y + h - 76.0, 60.0, 24.0);
        for (r, text) in [(add, "+ ADD"), (del, "DELETE")] {
            painter.rect_filled(r, CornerRadius::same((4.0 * panel.scale) as u8), Color32::from_rgb(54, 46, 72));
            painter.text(r.center(), Align2::CENTER_CENTER, text, panel.font(8.0), INK);
        }
        if ui.allocate_rect(add, Sense::click()).on_hover_text("Store the current harmonies as a new snapshot").clicked() && count < MAX_SNAPSHOTS {
            let snap = self.capture();
            if let Ok(mut s) = p.snapshots.write() {
                s.push(snap);
            }
            self.last_snapshot = count as i32 + 1;
            setter.begin_set_parameter(&p.snapshot);
            setter.set_parameter(&p.snapshot, count as i32 + 1);
            setter.end_set_parameter(&p.snapshot);
        }
        if ui.allocate_rect(del, Sense::click()).on_hover_text("Delete the selected snapshot").clicked() && current > 0 {
            if let Ok(mut s) = p.snapshots.write() {
                if (current as usize) <= s.len() {
                    s.remove(current as usize - 1);
                }
            }
            self.last_snapshot = 0;
            setter.begin_set_parameter(&p.snapshot);
            setter.set_parameter(&p.snapshot, 0);
            setter.end_set_parameter(&p.snapshot);
        }
        HwKnob::new(&p.snapshot, setter).look(knob_look()).show(ui, panel.square(1075.0, y + h - 30.0, 40.0)).on_hover_text("Snapshot selection (automatable)");
    }
}
