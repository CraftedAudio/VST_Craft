//! The source components: compact buttons, expanded editors, XY pads and sliders.

use super::widgets::{self, drag_value, knob, Map};
use super::ModUi;
use crate::engine::{segment, xlfo_value, Stage};
use crate::patch::*;
use craft_gui::theme::{self, with_alpha};
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder};
use nice_plug::prelude::*;
use std::collections::VecDeque;

const COMPACT: f32 = 96.0;
const LABEL: f32 = 16.0;
const TOP: f32 = 20.0;
const TRACE: usize = 120;

/// Step-space position of a cycle phase (the inverse of the balance warp shown in the editor).
fn warp(phase: f32, balance: f32) -> f32 {
    let split = 0.5 + 0.45 * balance.clamp(-1.0, 1.0);
    let phase = phase.rem_euclid(1.0);
    if phase < split {
        0.5 * phase / split
    } else {
        0.5 + 0.5 * (phase - split) / (1.0 - split)
    }
}

fn polyline(points: Vec<Pos2>, width: f32, color: Color32) -> Shape {
    Shape::line(points, Stroke::new(width, color))
}

/// The EG's outline in `r` (for the compact button and the editor).
struct EgGeometry {
    x: [f32; 7],
    top: f32,
    bottom: f32,
    sus_y: f32,
}

fn eg_geometry(e: &Eg, r: Rect) -> EgGeometry {
    let plateau = (r.width() * 0.12).max(10.0);
    let seg = (r.width() - plateau) / 5.0;
    let n = |t: f32| Map::Time.norm(t);
    let mut x = [r.left(); 7];
    x[1] = x[0] + seg * n(e.delay);
    x[2] = x[1] + seg * n(e.attack);
    x[3] = x[2] + seg * n(e.decay);
    x[4] = x[3] + plateau;
    x[5] = x[4] + seg * n(e.hold);
    x[6] = x[5] + seg * n(e.release);
    let (top, bottom) = (r.top() + 4.0, r.bottom() - 2.0);
    EgGeometry { x, top, bottom, sus_y: bottom - (bottom - top) * e.sustain }
}

fn eg_points(e: &Eg, g: &EgGeometry) -> Vec<Pos2> {
    let mut pts = vec![pos2(g.x[0], g.bottom), pos2(g.x[1], g.bottom)];
    let y = |l: f32| g.bottom - (g.bottom - g.top) * l;
    for k in 0..=16 {
        let u = k as f32 / 16.0;
        pts.push(pos2(g.x[1] + (g.x[2] - g.x[1]) * u, y(segment(u, e.attack_slope))));
    }
    for k in 1..=16 {
        let u = k as f32 / 16.0;
        pts.push(pos2(g.x[2] + (g.x[3] - g.x[2]) * u, y(1.0 - (1.0 - e.sustain) * segment(u, e.decay_slope))));
    }
    pts.push(pos2(g.x[4], g.sus_y));
    pts.push(pos2(g.x[5], g.sus_y));
    for k in 1..=16 {
        let u = k as f32 / 16.0;
        pts.push(pos2(g.x[5] + (g.x[6] - g.x[5]) * u, y(e.sustain * (1.0 - segment(u, e.release_slope)))));
    }
    pts
}

impl ModUi {
    pub(super) fn source_width(&self, src: &Source, h: f32) -> f32 {
        let expanded = self.expanded.contains(&src.id);
        match &src.kind {
            SourceKind::Xy(x) if x.slider => 70.0,
            SourceKind::Xy(_) => (h - TOP - LABEL + 4.0).max(80.0),
            SourceKind::Xlfo(_) if expanded => 506.0,
            SourceKind::Eg(_) if expanded => 456.0,
            SourceKind::Ef(_) if expanded => 346.0,
            SourceKind::Midi(_) if expanded => 300.0,
            _ => COMPACT,
        }
    }

    pub(super) fn source_ui(&mut self, ui: &mut Ui, id: u32, rect: Rect, setter: &ParamSetter, xy: &[(&FloatParam, &FloatParam); MAX_XY]) {
        let Some(src) = self.work.source(id).cloned() else { return };
        let color = self.color_of(id);
        ui.painter().rect_filled(rect, CornerRadius::same(6), theme::PANEL_HI);
        let label = Rect::from_min_max(pos2(rect.left() + 4.0, rect.bottom() - LABEL), pos2(rect.right() - 4.0, rect.bottom()));
        let body = Rect::from_min_max(pos2(rect.left() + 5.0, rect.top() + TOP), pos2(rect.right() - 5.0, label.top() - 2.0));
        let expanded = self.expanded.contains(&id);
        let mut kind = src.kind.clone();
        match &mut kind {
            SourceKind::Xy(x) => self.xy_ui(ui, id, x, rect, body, setter, xy),
            k => {
                self.handle(ui, id, 0, pos2(rect.center().x, rect.top() + 10.0), None);
                if expanded {
                    let r = Rect::from_min_size(rect.min + vec2(4.0, 3.0), vec2(22.0, 14.0));
                    let resp = ui.interact(r, Id::unique(("mod_collapse", id)), Sense::click()).on_hover_text("Collapse");
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, "<<", FontId::proportional(10.0), if resp.hovered() { theme::TEXT } else { theme::TEXT_DIM });
                    if resp.clicked() {
                        self.expanded.retain(|e| *e != id);
                    }
                    let mut c = ui.new_child(UiBuilder::new().max_rect(body));
                    match k {
                        SourceKind::Xlfo(x) => self.xlfo_editor(&mut c, id, x, body, color),
                        SourceKind::Eg(e) => self.eg_editor(&mut c, id, e, body, color),
                        SourceKind::Ef(e) => self.ef_editor(&mut c, id, e, body, color),
                        SourceKind::Midi(m) => self.midi_editor(&mut c, id, m, body, color),
                        SourceKind::Xy(_) => {}
                    }
                } else {
                    self.compact(ui, id, k, body, color);
                }
            }
        }
        if kind != src.kind {
            if let Some(s) = self.work.source_mut(id) {
                s.kind = kind;
            }
        }
        self.label_ui(ui, id, label, color);

        // Remove (on hover)
        if ui.rect_contains_pointer(rect) {
            let r = Rect::from_min_size(pos2(rect.right() - 17.0, rect.top() + 3.0), vec2(14.0, 14.0));
            let resp = ui.interact(r, Id::unique(("mod_remove", id)), Sense::click()).on_hover_text("Remove this source and its slots");
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "x", FontId::proportional(11.0), if resp.hovered() { theme::WARN } else { theme::TEXT_DIM });
            if resp.clicked() {
                self.work.remove_source(id);
            }
        }
    }

    fn label_ui(&mut self, ui: &mut Ui, id: u32, r: Rect, color: Color32) {
        let Some(src) = self.work.source(id).cloned() else { return };
        if let Some((rid, text)) = &mut self.rename {
            if *rid == id {
                let mut c = ui.new_child(UiBuilder::new().max_rect(r));
                let edit = c.add(egui::TextEdit::singleline(text).desired_width(r.width()).font(FontId::proportional(10.5)));
                edit.request_focus();
                let done = c.input(|i| i.key_pressed(egui::Key::Enter)) || edit.lost_focus();
                let cancel = c.input(|i| i.key_pressed(egui::Key::Escape));
                if done || cancel {
                    let name = text.trim().to_string();
                    if done && !cancel && !name.is_empty() {
                        if let Some(s) = self.work.source_mut(id) {
                            s.name = name;
                        }
                    }
                    self.rename = None;
                }
                return;
            }
        }
        let has_presets = src.kind.kind() != Kind::Xy;
        let text_rect = Rect::from_min_max(r.min, pos2(r.right() - 14.0, r.bottom()));
        let resp = ui.interact(text_rect, Id::unique(("mod_label", id)), Sense::click()).on_hover_text("Double-click to rename");
        ui.painter_at(text_rect).text(text_rect.center(), Align2::CENTER_CENTER, &src.name, FontId::proportional(10.5), color);
        if resp.double_clicked() {
            self.rename = Some((id, src.name.clone()));
        }
        let menu_rect = Rect::from_min_max(pos2(r.right() - 14.0, r.top()), r.max);
        let mut c = ui.new_child(UiBuilder::new().max_rect(menu_rect).layout(Layout::left_to_right(Align::Center)));
        c.spacing_mut().button_padding = vec2(1.0, 0.0);
        if has_presets {
            c.menu_button(RichText::new("v").size(9.0).color(theme::TEXT_DIM), |ui| self.preset_menu(ui, id)).response.on_hover_text("Section presets");
        } else {
            c.menu_button(RichText::new("...").size(9.0).color(theme::TEXT_DIM), |ui| self.xy_menu(ui, id)).response.on_hover_text("Mode and range");
        }
    }

    fn preset_menu(&mut self, ui: &mut Ui, id: u32) {
        let Some(src) = self.work.source(id).cloned() else { return };
        let kind = src.kind.kind();
        ui.label(RichText::new("Factory").size(10.0).color(theme::ACCENT));
        for (name, settings) in crate::presets::builtin(kind) {
            if ui.button(name).clicked() {
                if let Some(s) = self.work.source_mut(id) {
                    s.kind = settings;
                }
                ui.close();
            }
        }
        if let Some(root) = self.root.clone() {
            let user = crate::presets::list(&root, kind);
            if !user.is_empty() {
                ui.label(RichText::new("User").size(10.0).color(theme::ACCENT));
                for (name, path) in user {
                    if ui.button(&name).clicked() {
                        if let (Some(settings), Some(s)) = (crate::presets::load(&path, kind), self.work.source_mut(id)) {
                            s.kind = settings;
                        }
                        ui.close();
                    }
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.preset_name).hint_text("Name").desired_width(110.0));
                if ui.button("Save As").clicked() {
                    self.message = Some(match crate::presets::save(&root, &self.preset_name, &src.kind) {
                        Ok(()) => format!("Saved \"{}\"", self.preset_name.trim()),
                        Err(e) => e,
                    });
                    self.preset_name.clear();
                    ui.close();
                }
            });
            if ui.button("Save As Default").on_hover_text("New sources of this kind start with these settings").clicked() {
                self.message = crate::presets::save(&root, crate::presets::DEFAULT, &src.kind).err();
                ui.close();
            }
        }
    }

    fn xy_menu(&mut self, ui: &mut Ui, id: u32) {
        let Some(SourceKind::Xy(mut x)) = self.work.source(id).map(|s| s.kind.clone()) else { return };
        let before = x;
        ui.label(RichText::new("Mode").size(10.0).color(theme::ACCENT));
        if ui.radio(!x.slider, "XY Controller").clicked() {
            x.slider = false;
        }
        if ui.radio(x.slider, "Slider").clicked() {
            x.slider = true;
        }
        ui.label(RichText::new("Range").size(10.0).color(theme::ACCENT));
        if ui.radio(!x.unipolar, "Bipolar (-1 to 1)").clicked() {
            x.unipolar = false;
        }
        if ui.radio(x.unipolar, "Unipolar (0 to 1)").clicked() {
            x.unipolar = true;
        }
        if x != before {
            if x.slider {
                // A slider only has the vertical output
                let doomed: Vec<u32> = self.work.slots.iter().filter(|s| s.source == id && s.output == 0).map(|s| s.id).collect();
                for d in doomed {
                    self.work.remove_slot(d);
                }
                for s in self.work.slots.iter_mut().filter(|s| s.source == id) {
                    s.output = 1;
                }
            }
            if let Some(s) = self.work.source_mut(id) {
                s.kind = SourceKind::Xy(x);
            }
        }
    }

    fn toggle_expanded(&mut self, id: u32) {
        if self.expanded.contains(&id) {
            self.expanded.retain(|e| *e != id);
        } else {
            if self.auto_collapse {
                self.expanded.clear();
            }
            self.expanded.push(id);
        }
    }

    fn trace(&mut self, id: u32, v: f32) -> &VecDeque<f32> {
        let t = self.traces.entry(id).or_default();
        t.push_back(v);
        while t.len() > TRACE {
            t.pop_front();
        }
        t
    }

    /// The compact source button: click to expand, drag to change its main setting.
    #[allow(clippy::needless_late_init)]
    fn compact(&mut self, ui: &mut Ui, id: u32, kind: &mut SourceKind, body: Rect, color: Color32) {
        let resp = ui.interact(body, Id::unique(("mod_compact", id)), Sense::click_and_drag());
        if resp.clicked() {
            self.toggle_expanded(id);
        }
        let dy = if resp.dragged() { -resp.drag_delta().y * if ui.input(|i| i.modifiers.shift) { 0.001 } else { 0.006 } } else { 0.0 };
        let p = ui.painter_at(body);
        p.rect_filled(body, CornerRadius::same(4), theme::DISPLAY_BG);
        let g = body.shrink(3.0);
        let mid = g.center().y;
        let hover;
        match kind {
            SourceKind::Xlfo(x) => {
                if dy != 0.0 {
                    if x.sync.is_some() {
                        x.offset = widgets::OFFSET.map.plain(widgets::OFFSET.map.norm(x.offset) + dy);
                    } else {
                        x.rate_hz = widgets::RATE.map.plain(widgets::RATE.map.norm(x.rate_hz) + dy);
                    }
                }
                let rand: Vec<f32> = x.steps.iter().map(|_| 0.0).collect();
                let pts: Vec<Pos2> = (0..=64)
                    .map(|k| {
                        let t = k as f32 / 64.0;
                        let (v, _) = xlfo_value(&x.steps, t, 0.0, x.glide, x.snap, &rand);
                        pos2(g.left() + g.width() * t, mid - v * g.height() * 0.45)
                    })
                    .collect();
                p.add(polyline(pts, 1.5, color));
                let ph = warp((self.live().meter(id) + x.phase).rem_euclid(1.0), x.balance);
                let v = self.live().source_out(id, 0);
                p.circle_filled(pos2(g.left() + g.width() * ph, mid - v * g.height() * 0.45), 3.0, theme::TEXT);
                hover = match x.sync {
                    Some(k) => format!("{} x {}. Drag to change the speed, click to edit", SYNC_BARS[k as usize].0, (widgets::OFFSET.fmt)(x.offset)),
                    None => format!("{}. Drag to change the rate, click to edit", widgets::fmt_hz(x.rate_hz)),
                };
            }
            SourceKind::Eg(e) => {
                if dy != 0.0 {
                    e.threshold_db = (e.threshold_db + dy * 60.0).clamp(THRESHOLD_MIN, 0.0);
                }
                let geo = eg_geometry(e, g);
                p.add(polyline(eg_points(e, &geo), 1.5, color));
                let (_, level) = self.live().eg(id);
                p.hline(g.x_range(), geo.bottom - (geo.bottom - geo.top) * level, Stroke::new(1.0, with_alpha(theme::TEXT, 0.5)));
                hover = format!("{} trigger, threshold {:.0} dB. Drag for the threshold, click to edit", e.trigger.name(), e.threshold_db);
            }
            SourceKind::Ef(e) => {
                if dy != 0.0 {
                    e.gain_db = (e.gain_db + dy * 48.0).clamp(-24.0, 24.0);
                }
                let v = self.live().source_out(id, 0);
                let t: Vec<f32> = self.trace(id, v).iter().copied().collect();
                let pts: Vec<Pos2> = t.iter().enumerate().map(|(k, v)| pos2(g.left() + g.width() * k as f32 / (TRACE - 1) as f32, g.bottom() - v * g.height())).collect();
                if pts.len() > 1 {
                    p.add(polyline(pts, 1.5, color));
                }
                hover = format!("Gain {:+.1} dB. Drag for the gain, click to edit", e.gain_db);
            }
            SourceKind::Midi(m) => {
                let pts: Vec<Pos2> = (0..=32).map(|k| {
                    let t = k as f32 / 32.0;
                    pos2(g.left() + g.width() * t, g.bottom() - g.height() * m.response.apply(t))
                }).collect();
                p.add(polyline(pts, 1.5, color));
                let raw = self.live().meter(id).clamp(-1.0, 1.0).abs();
                p.circle_filled(pos2(g.left() + g.width() * raw, g.bottom() - g.height() * m.response.apply(raw)), 3.0, theme::TEXT);
                let input = if m.input == MidiInput::Controller { format!("CC {}", m.cc) } else { m.input.name().to_string() };
                p.text(g.left_top(), Align2::LEFT_TOP, input, FontId::proportional(9.5), theme::TEXT_DIM);
                hover = "Click to edit".to_string();
            }
            SourceKind::Xy(_) => hover = String::new(),
        }
        resp.on_hover_text(hover);
        ui.ctx().request_repaint();
    }

    fn xlfo_editor(&mut self, ui: &mut Ui, id: u32, x: &mut Xlfo, body: Rect, color: Color32) {
        let left = Rect::from_min_size(body.min, vec2(156.0, body.height()));
        let graph_all = Rect::from_min_max(pos2(left.right() + 6.0, body.top()), body.max);
        // Knobs
        let mut l = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)));
        l.spacing_mut().item_spacing = vec2(2.0, 2.0);
        l.horizontal(|ui| {
            let synced = x.sync.is_some();
            let r = if synced {
                knob(ui, Id::unique(("xo", id)), &mut x.offset, widgets::OFFSET, "OFFSET", 26.0, color, self.field_live(id, Field::Rate))
                    .on_hover_text("Cycle length relative to the synced length: 150% is dotted, 67% a triplet (type d or t)")
            } else {
                knob(ui, Id::unique(("xr", id)), &mut x.rate_hz, widgets::RATE, "RATE", 26.0, color, self.field_live(id, Field::Rate))
            };
            self.register(ui, Target::Source { id, field: Field::Rate }, r.rect);
            let r = knob(ui, Id::unique(("xb", id)), &mut x.balance, widgets::BIPOLAR, "BALANCE", 26.0, color, self.field_live(id, Field::Balance))
                .on_hover_text("Time balance of the first and last half of the steps");
            self.register(ui, Target::Source { id, field: Field::Balance }, r.rect);
            let r = knob(ui, Id::unique(("xg", id)), &mut x.glide, widgets::BIPOLAR, "GLIDE", 26.0, color, self.field_live(id, Field::Glide))
                .on_hover_text("Added to every step's glide");
            self.register(ui, Target::Source { id, field: Field::Glide }, r.rect);
        });
        l.horizontal(|ui| {
            let text = match x.sync {
                Some(k) => SYNC_BARS[k as usize].0.to_string(),
                None => "Free".into(),
            };
            egui::ComboBox::from_id_salt(("xsync", id)).width(68.0).selected_text(text).show_ui(ui, |ui| {
                if ui.selectable_label(x.sync.is_none(), "Free").clicked() {
                    x.sync = None;
                }
                for (k, (name, _)) in SYNC_BARS.iter().enumerate() {
                    if ui.selectable_label(x.sync == Some(k as u8), *name).clicked() {
                        x.sync = Some(k as u8);
                    }
                }
            });
            if widgets::pill(ui, x.snap, "Snap", color).on_hover_text("Steps snap to semitones over two octaves (an arpeggiator for frequencies)").clicked() {
                x.snap = !x.snap;
            }
        });
        l.horizontal(|ui| {
            ui.label(RichText::new("MIDI").size(10.0).color(theme::TEXT_DIM));
            let names = ["Off", "Retrigger", "Legato"];
            let cur = match x.midi {
                MidiSync::Off => 0,
                MidiSync::Retrigger => 1,
                MidiSync::Legato => 2,
            };
            egui::ComboBox::from_id_salt(("xmidi", id)).width(70.0).selected_text(names[cur]).show_ui(ui, |ui| {
                for (k, v) in [MidiSync::Off, MidiSync::Retrigger, MidiSync::Legato].into_iter().enumerate() {
                    if ui.selectable_label(x.midi == v, names[k]).clicked() {
                        x.midi = v;
                    }
                }
            })
            .response
            .on_hover_text("Restart the cycle on MIDI notes (Legato: only the first of overlapping notes)");
        });

        // Step editor
        let n = x.steps.len();
        let sel = self.selected_steps.entry(id).or_default();
        sel.resize(n, false);
        let any_sel = sel.iter().any(|&s| s);
        let row_h = 20.0;
        let graph = Rect::from_min_max(graph_all.min, pos2(graph_all.right() - 22.0, graph_all.bottom() - row_h - 12.0));
        let phase_bar = Rect::from_min_max(pos2(graph.left(), graph.bottom() + 2.0), pos2(graph.right(), graph.bottom() + 10.0));
        let p = ui.painter_at(graph_all);
        p.rect_filled(graph, CornerRadius::same(4), theme::DISPLAY_BG);
        p.hline(graph.x_range(), graph.center().y, Stroke::new(1.0, theme::GRID_STRONG));
        let sw = graph.width() / n as f32;
        let vy = |v: f32| graph.center().y - v * (graph.height() * 0.46);
        let mut sel = self.selected_steps.remove(&id).unwrap_or_default();
        let mods = ui.input(|i| i.modifiers);
        let mut drag_dy = 0.0;
        for (k, s) in x.steps.iter().enumerate() {
            let r = Rect::from_min_max(pos2(graph.left() + sw * k as f32, graph.top()), pos2(graph.left() + sw * (k + 1) as f32, graph.bottom()));
            let resp = ui.interact(r, Id::unique(("xstep", id, k)), Sense::click_and_drag());
            if resp.clicked() || resp.drag_started() {
                if mods.command {
                    if resp.clicked() {
                        sel[k] = !sel[k];
                    }
                } else if mods.shift {
                    let last = sel.iter().rposition(|&s| s).unwrap_or(k);
                    let (a, b) = if last < k { (last, k) } else { (k, last) };
                    for v in &mut sel[a..=b] {
                        *v = true;
                    }
                } else if !sel[k] || resp.clicked() {
                    sel.iter_mut().for_each(|v| *v = false);
                    sel[k] = true;
                }
            }
            if resp.dragged() {
                drag_dy = -resp.drag_delta().y / (graph.height() * 0.46) * if mods.shift { 0.2 } else { 1.0 };
            }
            let fill = if sel[k] { with_alpha(color, 0.45) } else { with_alpha(color, 0.18) };
            let v = if s.random { 1.0 } else { s.value };
            let bar = Rect::from_two_pos(pos2(r.left() + 1.5, vy(0.0)), pos2(r.right() - 1.5, vy(v)));
            p.rect_filled(bar, 0.0, fill);
            if s.random {
                p.rect_filled(Rect::from_two_pos(pos2(r.left() + 1.5, vy(-1.0)), pos2(r.right() - 1.5, vy(0.0))), 0.0, fill);
                p.text(r.center(), Align2::CENTER_CENTER, "?", FontId::proportional(12.0), theme::TEXT);
            }
            if k > 0 {
                p.vline(r.left(), graph.y_range(), Stroke::new(1.0, theme::GRID));
            }
        }
        if drag_dy != 0.0 {
            for (s, on) in x.steps.iter_mut().zip(&sel) {
                if *on {
                    s.value = (s.value + drag_dy).clamp(-1.0, 1.0);
                }
            }
        }
        // The waveform and the play position
        let rand = vec![0.0; n];
        let pts: Vec<Pos2> = (0..=160)
            .map(|k| {
                let t = k as f32 / 160.0;
                let (v, _) = xlfo_value(&x.steps, t, 0.0, x.glide, x.snap, &rand);
                pos2(graph.left() + graph.width() * t, vy(v))
            })
            .collect();
        p.add(polyline(pts, 1.6, color));
        let ph = warp((self.live().meter(id) + x.phase).rem_euclid(1.0), x.balance);
        let px = graph.left() + graph.width() * ph;
        p.vline(px, graph.y_range(), Stroke::new(1.0, with_alpha(theme::TEXT, 0.6)));
        p.circle_filled(pos2(px, vy(self.live().source_out(id, 0))), 3.0, theme::TEXT);
        // Add / remove steps
        let plus = Rect::from_min_size(pos2(graph.right() + 4.0, graph.top()), vec2(18.0, 18.0));
        let minus = Rect::from_min_size(pos2(graph.right() + 4.0, graph.top() + 22.0), vec2(18.0, 18.0));
        if ui.put(plus, egui::Button::new("+").small()).on_hover_text("Add a step").clicked() && n < MAX_STEPS {
            let at = sel.iter().rposition(|&s| s).map_or(n, |k| k + 1);
            let copy = x.steps.get(at.saturating_sub(1)).copied().unwrap_or_default();
            x.steps.insert(at, copy);
            sel.insert(at, false);
        }
        if ui.put(minus, egui::Button::new("-").small()).on_hover_text("Remove the selected steps (or the last)").clicked() && n > 1 {
            if any_sel {
                let mut k = 0;
                x.steps.retain(|_| {
                    let keep = !sel[k];
                    k += 1;
                    keep
                });
                if x.steps.is_empty() {
                    x.steps.push(Step::default());
                }
            } else {
                x.steps.pop();
            }
            sel = vec![false; x.steps.len()];
        }
        // Phase offset
        let pr = ui.interact(phase_bar.expand2(vec2(0.0, 3.0)), Id::unique(("xphase", id)), Sense::click_and_drag());
        if pr.dragged() {
            x.phase = (x.phase + pr.drag_delta().x / phase_bar.width()).rem_euclid(1.0);
        }
        if pr.clicked() && mods.command {
            x.phase = 0.0;
        }
        let pp = ui.painter();
        pp.rect_filled(phase_bar, CornerRadius::same(2), theme::DISPLAY_BG);
        let tx = phase_bar.left() + phase_bar.width() * x.phase;
        pp.add(Shape::convex_polygon(vec![pos2(tx, phase_bar.top()), pos2(tx + 5.0, phase_bar.bottom()), pos2(tx - 5.0, phase_bar.bottom())], color, Stroke::NONE));
        let pr = pr.on_hover_text(format!("Phase offset {:.0}%: where the cycle starts", x.phase * 100.0));
        let live = self.field_live(id, Field::Phase);
        if let Some((off, c)) = live {
            let lx = phase_bar.left() + phase_bar.width() * (x.phase + off).rem_euclid(1.0);
            pp.circle_filled(pos2(lx, phase_bar.center().y), 2.5, c);
        }
        self.register(ui, Target::Source { id, field: Field::Phase }, pr.rect);

        // The selected steps
        let row = Rect::from_min_max(pos2(graph_all.left(), graph_all.bottom() - row_h), graph_all.max);
        let mut r = ui.new_child(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)));
        r.spacing_mut().item_spacing.x = 4.0;
        if let Some(first) = sel.iter().position(|&s| s) {
            let mut s0 = x.steps[first];
            let before = s0;
            if widgets::pill(&mut r, s0.random, "Random", color).on_hover_text("A new random value each time the step plays").clicked() {
                s0.random = !s0.random;
            }
            drag_value(&mut r, &mut s0.value, widgets::BIPOLAR, 56.0, color).on_hover_text("Value");
            egui::ComboBox::from_id_salt(("xcurve", id)).width(56.0).selected_text(s0.curve.name()).show_ui(&mut r, |ui| {
                for c in Curve::ALL {
                    ui.selectable_value(&mut s0.curve, c, c.name());
                }
            });
            drag_value(&mut r, &mut s0.glide, widgets::UNIT, 56.0, color).on_hover_text("Glide: where in the step it starts moving to the next one");
            if s0 != before {
                for (s, on) in x.steps.iter_mut().zip(&sel) {
                    if *on {
                        if s0.random != before.random {
                            s.random = s0.random;
                        }
                        if s0.value != before.value {
                            s.value = s0.value;
                        }
                        if s0.curve != before.curve {
                            s.curve = s0.curve;
                        }
                        if s0.glide != before.glide {
                            s.glide = s0.glide;
                        }
                    }
                }
            }
        } else {
            r.label(RichText::new("Click a step to edit it, drag steps up and down").size(10.0).color(theme::TEXT_DIM));
        }
        self.selected_steps.insert(id, sel);
        ui.ctx().request_repaint();
    }

    fn trigger_combo(&self, ui: &mut Ui, id: u32, trigger: &mut Trigger, midi: bool) {
        let mut options = vec![Trigger::Input, Trigger::Sidechain];
        options.extend((0..self.band_inputs).map(Trigger::Band));
        if midi {
            options.push(Trigger::Midi);
        }
        // A band that no longer exists falls back to the main input
        if let Trigger::Band(b) = *trigger {
            if b >= self.band_inputs {
                *trigger = Trigger::Input;
            }
        }
        egui::ComboBox::from_id_salt(("trig", id)).width(84.0).selected_text(trigger.name()).show_ui(ui, |ui| {
            for t in options {
                ui.selectable_value(trigger, t, t.name());
            }
        })
        .response
        .on_hover_text("The signal that triggers this source");
    }

    fn audition_button(&mut self, ui: &mut Ui, trigger: Trigger) {
        let what = if trigger == Trigger::Sidechain { "the side chain input".to_string() } else { format!("the input of {}", trigger.name().to_lowercase()) };
        let r = widgets::pill(ui, self.audition == Some(trigger), "Listen", theme::ACTIVE).on_hover_text(format!("Hold to listen to {what}"));
        if r.is_pointer_button_down_on() {
            self.audition = Some(trigger);
        }
    }

    fn eg_editor(&mut self, ui: &mut Ui, id: u32, e: &mut Eg, body: Rect, color: Color32) {
        let left = Rect::from_min_size(body.min, vec2(122.0, body.height()));
        let graph = Rect::from_min_max(pos2(left.right() + 6.0, body.top()), body.max);
        let mut l = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)));
        l.spacing_mut().item_spacing = vec2(2.0, 3.0);
        self.trigger_combo(&mut l, id, &mut e.trigger, true);
        l.horizontal(|ui| {
            if e.trigger != Trigger::Midi {
                let r = knob(ui, Id::unique(("et", id)), &mut e.threshold_db, widgets::THRESHOLD, "THRESH", 26.0, color, self.field_live(id, Field::Threshold));
                // The trigger level around the knob
                let lv = widgets::THRESHOLD.map.norm(self.live().meter(id));
                let c = pos2(r.rect.center().x, r.rect.top() + 4.0 + 13.0);
                if lv > 0.0 {
                    ui.painter().add(Shape::line(widgets::arc(c, 17.5, std::f32::consts::PI * 0.75, std::f32::consts::PI * (0.75 + 1.5 * lv)), Stroke::new(2.0, with_alpha(theme::OK, 0.8))));
                }
                self.register(ui, Target::Source { id, field: Field::Threshold }, r.rect);
            }
            ui.vertical(|ui| {
                if widgets::pill(ui, e.neutral, "Neutral", color).on_hover_text("Neutral Sustain: the output is 0 while sustaining, negative before the attack and after the release").clicked() {
                    e.neutral = !e.neutral;
                }
                if e.trigger.can_audition() {
                    self.audition_button(ui, e.trigger);
                }
            });
        });
        let mut sustain = e.sustain;
        let r = drag_value(&mut l, &mut sustain, widgets::UNIT, 100.0, color).on_hover_text("Sustain level");
        e.sustain = sustain;
        self.register(&l, Target::Source { id, field: Field::Sustain }, r.rect);

        // The envelope
        let p = ui.painter_at(graph);
        p.rect_filled(graph, CornerRadius::same(4), theme::DISPLAY_BG);
        let g = graph.shrink2(vec2(6.0, 4.0));
        let geo = eg_geometry(e, g);
        if e.neutral {
            p.hline(g.x_range(), geo.sus_y, Stroke::new(1.0, theme::GRID_STRONG));
        }
        p.add(polyline(eg_points(e, &geo), 1.8, color));
        let (stage, level) = self.live().eg(id);
        if stage != Stage::Idle {
            p.hline(g.x_range(), geo.bottom - (geo.bottom - geo.top) * level, Stroke::new(1.0, with_alpha(theme::TEXT, 0.4)));
        }
        let mods = ui.input(|i| i.modifiers);
        let fine = if mods.shift { 0.2 } else { 1.0 };
        let seg = (g.width() - (g.width() * 0.12).max(10.0)) / 5.0;
        // (x, y, field) of each handle; times move horizontally
        let handles = [
            (geo.x[1], geo.bottom, Field::Delay),
            (geo.x[2], geo.top, Field::Attack),
            (geo.x[3], geo.sus_y, Field::Decay),
            (geo.x[5], geo.sus_y, Field::Hold),
            (geo.x[6], geo.bottom, Field::Release),
        ];
        for (hx, hy, field) in handles {
            let c = pos2(hx, hy);
            let rect = Rect::from_center_size(c, vec2(14.0, 14.0));
            let resp = ui.interact(rect, Id::unique(("egh", id, field.index())), Sense::click_and_drag());
            let value = match field {
                Field::Delay => &mut e.delay,
                Field::Attack => &mut e.attack,
                Field::Decay => &mut e.decay,
                Field::Hold => &mut e.hold,
                _ => &mut e.release,
            };
            if resp.dragged() {
                let n = Map::Time.norm(*value) + resp.drag_delta().x / seg * fine;
                *value = Map::Time.plain(n);
                if field == Field::Decay {
                    e.sustain = (e.sustain - resp.drag_delta().y / (geo.bottom - geo.top) * fine).clamp(0.0, 1.0);
                }
            }
            let value = match field {
                Field::Delay => e.delay,
                Field::Attack => e.attack,
                Field::Decay => e.decay,
                Field::Hold => e.hold,
                _ => e.release,
            };
            let hot = resp.hovered() || resp.dragged();
            p.circle_filled(c, if hot { 5.0 } else { 4.0 }, color);
            if let Some((_, lc)) = self.field_live(id, field) {
                p.circle_stroke(c, 7.0, Stroke::new(1.5, lc));
            }
            resp.on_hover_text(format!("{} {}", field.name(), widgets::fmt_time(value)));
            self.register(ui, Target::Source { id, field }, rect);
        }
        // Slope handles in the middle of the attack, decay and release
        let slopes = [(1usize, 2usize, 0usize), (2, 3, 1), (5, 6, 2)];
        for (a, b, which) in slopes {
            let mx = 0.5 * (geo.x[a] + geo.x[b]);
            if geo.x[b] - geo.x[a] < 8.0 {
                continue;
            }
            let (lo, hi) = match which {
                0 => (geo.bottom, geo.top),
                1 => (geo.top, geo.sus_y),
                _ => (geo.sus_y, geo.bottom),
            };
            let slope = match which {
                0 => &mut e.attack_slope,
                1 => &mut e.decay_slope,
                _ => &mut e.release_slope,
            };
            let y = lo + (hi - lo) * segment(0.5, *slope);
            let c = pos2(mx, y);
            let resp = ui.interact(Rect::from_center_size(c, vec2(12.0, 12.0)), Id::unique(("egs", id, which)), Sense::click_and_drag());
            if resp.dragged() {
                let dir = if hi < lo { -1.0 } else { 1.0 };
                *slope = (*slope + dir * resp.drag_delta().y / 60.0 * fine).clamp(-1.0, 1.0);
            }
            if resp.double_clicked() {
                *slope = 0.0;
            }
            p.circle_stroke(c, 3.5, Stroke::new(1.5, color));
            resp.on_hover_text("Drag to bend the curve, double-click for a straight line");
        }
        ui.ctx().request_repaint();
    }

    fn ef_editor(&mut self, ui: &mut Ui, id: u32, e: &mut Ef, body: Rect, color: Color32) {
        let left = Rect::from_min_size(body.min, vec2(122.0, body.height()));
        let graph = Rect::from_min_max(pos2(left.right() + 6.0, body.top()), body.max);
        let mut l = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)));
        l.spacing_mut().item_spacing = vec2(2.0, 3.0);
        if e.trigger == Trigger::Midi {
            e.trigger = Trigger::Input;
        }
        self.trigger_combo(&mut l, id, &mut e.trigger, false);
        l.horizontal(|ui| {
            knob(ui, Id::unique(("eg", id)), &mut e.gain_db, widgets::GAIN, "GAIN", 26.0, color, None).on_hover_text("Sensitivity");
            ui.vertical(|ui| {
                if widgets::pill(ui, e.transient, "Transient", color).on_hover_text("Only short bursts of energy (drum hits) produce output").clicked() {
                    e.transient = !e.transient;
                }
                if e.trigger.can_audition() {
                    self.audition_button(ui, e.trigger);
                }
            });
        });

        let p = ui.painter_at(graph);
        p.rect_filled(graph, CornerRadius::same(4), theme::DISPLAY_BG);
        let g = graph.shrink2(vec2(6.0, 5.0));
        let v = self.live().source_out(id, 0);
        let t: Vec<f32> = self.trace(id, v).iter().copied().collect();
        let pts: Vec<Pos2> = t.iter().enumerate().map(|(k, v)| pos2(g.left() + g.width() * k as f32 / (TRACE - 1) as f32, g.bottom() - v * g.height())).collect();
        if pts.len() > 1 {
            p.add(polyline(pts, 1.2, with_alpha(color, 0.5)));
        }
        // Attack and release handles on a stylized envelope
        let half = g.width() * 0.5;
        let ax = g.left() + half * Map::Time.norm(e.attack);
        let rx = ax + half * Map::Time.norm(e.release);
        p.add(polyline(vec![pos2(g.left(), g.bottom()), pos2(ax, g.top()), pos2(rx, g.bottom())], 1.6, color));
        let fine = if ui.input(|i| i.modifiers.shift) { 0.2 } else { 1.0 };
        for (field, c) in [(Field::Attack, pos2(ax, g.top())), (Field::Release, pos2(rx, g.bottom()))] {
            let rect = Rect::from_center_size(c, vec2(14.0, 14.0));
            let resp = ui.interact(rect, Id::unique(("efh", id, field.index())), Sense::click_and_drag());
            let value = if field == Field::Attack { &mut e.attack } else { &mut e.release };
            if resp.dragged() {
                *value = Map::Time.plain(Map::Time.norm(*value) + resp.drag_delta().x / half * fine).max(0.0001);
            }
            let shown = *value;
            p.circle_filled(c, 4.5, color);
            if let Some((_, lc)) = self.field_live(id, field) {
                p.circle_stroke(c, 7.0, Stroke::new(1.5, lc));
            }
            resp.on_hover_text(format!("{} {}", field.name(), widgets::fmt_time(shown)));
            self.register(ui, Target::Source { id, field }, rect);
        }
        ui.ctx().request_repaint();
    }

    fn midi_editor(&mut self, ui: &mut Ui, id: u32, m: &mut MidiSource, body: Rect, color: Color32) {
        let left = Rect::from_min_size(body.min, vec2(150.0, body.height()));
        let graph = Rect::from_min_max(pos2(left.right() + 6.0, body.top()), body.max);
        let mut l = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)));
        l.spacing_mut().item_spacing = vec2(2.0, 4.0);
        egui::ComboBox::from_id_salt(("min", id)).width(120.0).selected_text(m.input.name()).show_ui(&mut l, |ui| {
            for i in MidiInput::ALL {
                ui.selectable_value(&mut m.input, i, i.name());
            }
        });
        if m.input == MidiInput::Controller {
            l.horizontal(|ui| {
                ui.label(RichText::new("CC").size(10.0).color(theme::TEXT_DIM));
                let mut cc = m.cc as u32;
                ui.add(egui::DragValue::new(&mut cc).range(0..=127));
                m.cc = cc as u8;
            });
        }
        egui::ComboBox::from_id_salt(("mresp", id)).width(120.0).selected_text(m.response.name()).show_ui(&mut l, |ui| {
            for r in Response::ALL {
                ui.selectable_value(&mut m.response, r, r.name());
            }
        });
        let p = ui.painter_at(graph);
        p.rect_filled(graph, CornerRadius::same(4), theme::DISPLAY_BG);
        let g = graph.shrink(6.0);
        let pts: Vec<Pos2> = (0..=48).map(|k| {
            let t = k as f32 / 48.0;
            pos2(g.left() + g.width() * t, g.bottom() - g.height() * m.response.apply(t))
        }).collect();
        p.add(polyline(pts, 1.6, color));
        let raw = self.live().meter(id).clamp(-1.0, 1.0);
        p.circle_filled(pos2(g.left() + g.width() * raw.abs(), g.bottom() - g.height() * m.response.apply(raw.abs())), 3.5, theme::TEXT);
        p.text(g.left_top(), Align2::LEFT_TOP, format!("{:.0}%", raw * 100.0), FontId::proportional(10.0), theme::TEXT_DIM);
        ui.ctx().request_repaint();
    }

    #[allow(clippy::too_many_arguments)]
    fn xy_ui(&mut self, ui: &mut Ui, id: u32, x: &mut Xy, rect: Rect, body: Rect, setter: &ParamSetter, xy: &[(&FloatParam, &FloatParam); MAX_XY]) {
        let color = self.color_of(id);
        let (px, py) = xy[(x.index as usize).min(MAX_XY - 1)];
        if x.slider {
            self.handle(ui, id, 1, pos2(rect.center().x, rect.top() + 10.0), None);
        } else {
            self.handle(ui, id, 0, pos2(rect.left() + 14.0, rect.top() + 10.0), Some("X"));
            self.handle(ui, id, 1, pos2(rect.right() - 34.0, rect.top() + 10.0), Some("Y"));
        }
        let pad = body;
        let resp = ui.interact(pad, Id::unique(("xy_pad", id)), Sense::click_and_drag());
        let mods = ui.input(|i| i.modifiers);
        if resp.drag_started() {
            setter.begin_set_parameter(px);
            setter.begin_set_parameter(py);
        }
        if resp.dragged() {
            if let Some(p) = resp.interact_pointer_pos() {
                let nx = ((p.x - pad.left()) / pad.width()).clamp(0.0, 1.0);
                let ny = ((pad.bottom() - p.y) / pad.height()).clamp(0.0, 1.0);
                let d = resp.drag_delta();
                let horizontal_only = mods.shift && d.x.abs() > d.y.abs();
                let vertical_only = mods.shift && !horizontal_only;
                if !x.slider && !vertical_only {
                    setter.set_parameter_normalized(px, nx);
                }
                if !horizontal_only || x.slider {
                    setter.set_parameter_normalized(py, ny);
                }
            }
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(px);
            setter.end_set_parameter(py);
        }
        if resp.clicked() && mods.command {
            for prm in [px, py] {
                setter.begin_set_parameter(prm);
                setter.set_parameter(prm, prm.default_plain_value());
                setter.end_set_parameter(prm);
            }
        }
        let p = ui.painter_at(pad);
        p.rect_filled(pad, CornerRadius::same(4), theme::DISPLAY_BG);
        let nx = px.unmodulated_normalized_value();
        let ny = py.unmodulated_normalized_value();
        if x.slider {
            let y = pad.bottom() - pad.height() * ny;
            let base = if x.unipolar { pad.bottom() } else { pad.center().y };
            p.rect_filled(Rect::from_two_pos(pos2(pad.left() + 6.0, base), pos2(pad.right() - 6.0, y)), CornerRadius::same(2), with_alpha(color, 0.45));
            p.hline(pad.x_range(), y, Stroke::new(2.0, theme::TEXT));
        } else {
            p.hline(pad.x_range(), pad.center().y, Stroke::new(1.0, theme::GRID));
            p.vline(pad.center().x, pad.y_range(), Stroke::new(1.0, theme::GRID));
            let dot = pos2(pad.left() + pad.width() * nx, pad.bottom() - pad.height() * ny);
            p.line_segment([pos2(dot.x, pad.top()), pos2(dot.x, pad.bottom())], Stroke::new(1.0, with_alpha(color, 0.3)));
            p.line_segment([pos2(pad.left(), dot.y), pos2(pad.right(), dot.y)], Stroke::new(1.0, with_alpha(color, 0.3)));
            p.circle_filled(dot, 6.0, color);
            p.circle_stroke(dot, 6.0, Stroke::new(1.5, theme::TEXT));
        }
        let out = |n: f32| if x.unipolar { n } else { 2.0 * n - 1.0 };
        let tip = if x.slider { format!("{:.0}%", out(ny) * 100.0) } else { format!("X {:.0}%   Y {:.0}%", out(nx) * 100.0, out(ny) * 100.0) };
        resp.on_hover_text(format!("{tip}\nDrag to move (Shift: one direction), Ctrl+click to reset"));
    }
}
