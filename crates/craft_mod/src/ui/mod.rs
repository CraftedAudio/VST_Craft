//! The modulation editor.
//!
//! Each frame:
//! 1. [`ModUi::begin_frame`] takes a working copy of the patch.
//! 2. The plugin draws its controls, registering every modulation target with
//!    [`ModUi::target`] (which also draws the indicator dots and makes them clickable), and asks
//!    [`ModUi::knob`] for each knob's live modulation ring.
//! 3. [`ModUi::section`] draws the sources.
//! 4. [`ModUi::end_frame`] draws the slot panel and the drag-and-drop line, connects a dropped
//!    source, and publishes the working copy if anything changed.

mod sources;
pub mod widgets;

use crate::engine::{index_of, Live};
use crate::handle::ModHandle;
use crate::patch::*;
use craft_gui::theme::{self, with_alpha};
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use nice_plug::prelude::*;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use widgets::{source_color, MIXED};

const HEADER: f32 = 22.0;
const FLOW: f32 = 10.0;
const SNAP: f32 = 28.0;

#[derive(Clone, Copy)]
struct Dragging {
    source: u32,
    output: u8,
    from: Pos2,
}

#[derive(Clone, PartialEq)]
enum PanelOf {
    Source(u32),
    Target(Target),
}

#[derive(Clone)]
struct Panel {
    of: PanelOf,
    anchor: Pos2,
}

pub struct ModUi {
    pub(crate) handle: Arc<ModHandle>,
    /// The plugin's folder, for section presets.
    pub(crate) root: Option<PathBuf>,
    pub(crate) work: Patch,
    base: Patch,
    /// Expanding a source collapses the others.
    pub auto_collapse: bool,
    /// The diffuse glow above the sources showing their activity.
    pub show_flow: bool,
    /// Show every source; otherwise only XY controllers and sliders.
    pub show_all: bool,
    pub(crate) expanded: Vec<u32>,
    drag: Option<Dragging>,
    registry: Vec<(Target, Rect)>,
    panel: Option<Panel>,
    panel_request: Option<Panel>,
    panel_rect: Option<Rect>,
    pub(crate) rename: Option<(u32, String)>,
    pub(crate) selected_steps: HashMap<u32, Vec<bool>>,
    pub(crate) traces: HashMap<u32, VecDeque<f32>>,
    pub(crate) preset_name: String,
    pub(crate) message: Option<String>,
    overlays: Vec<Rect>,
    next_overlays: Vec<Rect>,
    /// The trigger signal (side chain or a band input) the plugin should play while a Listen
    /// button is held.
    pub audition: Option<Trigger>,
    /// Band inputs the plugin offers as EG/EF triggers (0 for a single-band plugin).
    pub band_inputs: u8,
    pub(crate) time: f64,
}

impl ModUi {
    pub fn new(handle: Arc<ModHandle>, root: Option<PathBuf>) -> Self {
        let work = handle.snapshot();
        Self {
            handle,
            root,
            base: work.clone(),
            work,
            auto_collapse: true,
            show_flow: true,
            show_all: true,
            expanded: Vec::new(),
            drag: None,
            registry: Vec::new(),
            panel: None,
            panel_request: None,
            panel_rect: None,
            rename: None,
            selected_steps: HashMap::new(),
            traces: HashMap::new(),
            preset_name: String::new(),
            message: None,
            overlays: Vec::new(),
            next_overlays: Vec::new(),
            audition: None,
            band_inputs: 0,
            time: 0.0,
        }
    }

    /// Expands the first source of `kind` (any with an editor when `None`), for screenshots.
    pub fn expand_first(&mut self, kind: Option<Kind>) {
        if let Some(s) = self.work.sources.iter().find(|s| s.kind.kind() != Kind::Xy && kind.is_none_or(|k| s.kind.kind() == k)) {
            self.expanded = vec![s.id];
        }
    }

    pub(crate) fn live(&self) -> &Live {
        &self.handle.shared.live
    }

    pub fn begin_frame(&mut self, ui: &Ui) {
        self.work = self.handle.snapshot();
        self.base = self.work.clone();
        self.registry.clear();
        self.overlays = std::mem::take(&mut self.next_overlays);
        self.time = ui.input(|i| i.time);
        self.expanded.retain(|id| self.base.source(*id).is_some());
        if let Some(Panel { of: PanelOf::Source(id), .. }) = &self.panel {
            if self.base.source(*id).is_none() {
                self.panel = None;
            }
        }
        self.audition = None;
    }

    /// Changes this frame's working copy of the patch (published by [`ModUi::end_frame`]), for
    /// plugin operations that move targets around.
    pub fn edit(&mut self, f: impl FnOnce(&mut Patch)) {
        f(&mut self.work);
    }

    /// Whether any slot modulates one of these plugin targets (for a band's indicator).
    pub fn any_modulated<'a>(&self, keys: impl IntoIterator<Item = &'a str>) -> Option<Color32> {
        let mut found: Option<Color32> = None;
        for k in keys {
            if let Some(c) = self.target_color(&Target::Param(k.to_string())) {
                found = Some(match found {
                    Some(prev) if prev != c => MIXED,
                    _ => c,
                });
            }
        }
        found
    }

    /// Areas covered by the modulation popups (from the last frame); displays should ignore the
    /// mouse there.
    pub fn overlays(&self) -> &[Rect] {
        &self.overlays
    }

    /// Whether a source is being dragged onto a target (displays should leave the mouse alone).
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether the mouse is busy with a modulation gesture (for undo grouping).
    pub fn is_busy(&self) -> bool {
        self.drag.is_some()
    }

    fn nth(&self, id: u32) -> usize {
        let Some(src) = self.work.source(id) else { return 0 };
        let kind = src.kind.kind();
        self.work.sources.iter().filter(|s| s.kind.kind() == kind).position(|s| s.id == id).unwrap_or(0)
    }

    pub(crate) fn color_of(&self, id: u32) -> Color32 {
        self.work.source(id).map_or(theme::TEXT_DIM, |s| source_color(s.kind.kind(), self.nth(id)))
    }

    fn target_color(&self, t: &Target) -> Option<Color32> {
        let kinds = self.work.kinds_for(t);
        match kinds.as_slice() {
            [] => None,
            [(_, id)] => Some(self.color_of(*id)),
            [(k, id), rest @ ..] if rest.iter().all(|(r, _)| r == k) => Some(self.color_of(*id)),
            _ => Some(MIXED),
        }
    }

    /// The live modulation ring of a knob controlling target `key`: its normalized offset and
    /// color, or `None` when nothing modulates it.
    pub fn knob(&self, key: &str) -> Option<(f32, Color32)> {
        let t = Target::Param(key.to_string());
        let color = self.target_color(&t)?;
        let idx = index_of(self.handle.targets, key)?;
        Some((self.live().target(idx), color))
    }

    /// The live modulation of a patch target (source settings), for the panels' own knobs.
    pub(crate) fn field_live(&self, id: u32, field: Field) -> Option<(f32, Color32)> {
        let t = Target::Source { id, field };
        let color = self.target_color(&t)?;
        Some((self.live().field(id, field), color))
    }

    /// The current normalized modulation of target `key`.
    pub fn offset(&self, key: &str) -> f32 {
        index_of(self.handle.targets, key).map_or(0.0, |i| self.live().target(i))
    }

    pub fn is_modulated(&self, key: &str) -> bool {
        self.work.is_modulated(&Target::Param(key.to_string()))
    }

    /// Registers a plugin control as the drop area for target `key`, and draws its modulation
    /// indicator (click it to see the slots).
    pub fn target(&mut self, ui: &Ui, key: &str, rect: Rect) {
        self.register(ui, Target::Param(key.to_string()), rect);
    }

    pub(crate) fn register(&mut self, ui: &Ui, t: Target, rect: Rect) {
        let kinds = self.work.kinds_for(&t);
        if !kinds.is_empty() {
            let mut x = rect.right() - 4.0;
            let y = rect.top() + 4.0;
            for (_, id) in kinds.iter().take(4) {
                ui.painter().circle_filled(pos2(x, y), 3.0, self.color_of(*id));
                x -= 7.0;
            }
            let dots = Rect::from_min_max(pos2(x, y - 5.0), pos2(rect.right(), y + 5.0));
            // A target may have several drop areas (a knob and a display handle)
            let id = Id::unique(("mod_indicator", format!("{t:?}"), rect.min.x as i32, rect.min.y as i32));
            let r = ui.interact(dots, id, Sense::click()).on_hover_text("Show the modulation of this control");
            if r.clicked() {
                self.open_panel(PanelOf::Target(t.clone()), pos2(rect.right() + 4.0, rect.top()));
            }
        }
        self.registry.push((t, rect));
    }

    fn open_panel(&mut self, of: PanelOf, anchor: Pos2) {
        let same = self.panel.as_ref().is_some_and(|p| p.of == of);
        self.panel_request = if same { None } else { Some(Panel { of, anchor }) };
        if same {
            self.panel = None;
        }
    }

    /// Starts dragging a source output (called by the source handles).
    pub(crate) fn handle(&mut self, ui: &mut Ui, id: u32, output: u8, center: Pos2, label: Option<&str>) {
        let color = self.color_of(id);
        let used = self.work.slots.iter().any(|s| s.source == id && s.output == output);
        let rect = Rect::from_center_size(center, vec2(16.0, 16.0));
        let r = ui.interact(rect, Id::unique(("mod_handle", id, output)), Sense::click_and_drag());
        let hot = r.hovered() || self.drag.is_some_and(|d| d.source == id && d.output == output);
        let p = ui.painter();
        p.circle_filled(center, 6.5, theme::DISPLAY_BG);
        p.circle_stroke(center, 6.5, Stroke::new(if hot { 2.2 } else { 1.5 }, color));
        if used {
            p.circle_filled(center, 3.2, color);
        }
        if let Some(l) = label {
            p.text(center + vec2(10.0, 0.0), Align2::LEFT_CENTER, l, FontId::proportional(9.5), color);
        }
        let r = r.on_hover_text("Drag onto a control to modulate it. Click to show this source's slots");
        if r.drag_started() {
            self.drag = Some(Dragging { source: id, output, from: center });
            self.panel = None;
        }
        if r.clicked() {
            self.open_panel(PanelOf::Source(id), center + vec2(10.0, -10.0));
        }
    }

    fn target_name(&self, t: &Target) -> String {
        match t {
            Target::Param(key) => self.handle.targets.iter().find(|d| d.key == key).map_or_else(|| key.clone(), |d| d.name.to_string()),
            Target::Source { id, field } => format!("{} {}", self.work.source(*id).map_or("?", |s| s.name.as_str()), field.name()),
            Target::Slot(id) => match self.work.slot(*id) {
                Some(s) => format!("Level of {} > {}", self.work.source(s.source).map_or("?".into(), |src| src.output_name(s.output)), self.target_name(&s.target)),
                None => "?".into(),
            },
        }
    }

    /// Every target a slot can be pointed at (for the slot panel's menus).
    fn all_targets(&self, source: u32) -> Vec<Target> {
        let mut out: Vec<Target> = self.handle.targets.iter().map(|d| Target::Param(d.key.to_string())).collect();
        for s in &self.work.sources {
            let fields: &[Field] = match s.kind {
                SourceKind::Xlfo(_) => &[Field::Rate, Field::Balance, Field::Glide, Field::Phase],
                SourceKind::Eg(_) => &[Field::Threshold, Field::Delay, Field::Attack, Field::Decay, Field::Sustain, Field::Hold, Field::Release],
                SourceKind::Ef(_) => &[Field::Attack, Field::Release],
                _ => &[],
            };
            out.extend(fields.iter().map(|&field| Target::Source { id: s.id, field }));
        }
        out.retain(|t| self.work.can_connect(source, t));
        out
    }

    /// Draws the source section in `rect`. `xy` are the XY parameter pairs (x, y) the
    /// controllers and sliders move.
    pub fn section(&mut self, ui: &mut Ui, rect: Rect, setter: &ParamSetter, xy: &[(&FloatParam, &FloatParam); MAX_XY]) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(8), theme::PANEL);
        let header = Rect::from_min_size(rect.min + vec2(10.0, 2.0), vec2(rect.width() - 20.0, HEADER));
        let mut hui = ui.new_child(UiBuilder::new().max_rect(header).layout(Layout::left_to_right(Align::Center)));
        hui.label(RichText::new("MODULATION").size(11.0).color(theme::TEXT_DIM).strong());
        hui.add_space(6.0);
        hui.menu_button(RichText::new(" + ").strong().color(theme::ACCENT), |ui| {
            let items = [
                ("New XLFO", Kind::Xlfo, false),
                ("New Envelope Generator", Kind::Eg, false),
                ("New Envelope Follower", Kind::Ef, false),
                ("New MIDI Source", Kind::Midi, false),
                ("New XY Controller", Kind::Xy, false),
                ("New Slider", Kind::Xy, true),
            ];
            for (label, kind, slider) in items {
                let enabled = self.work.sources.len() < MAX_SOURCES && (kind != Kind::Xy || self.work.free_xy().is_some());
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    let settings = crate::presets::initial(self.root.as_deref(), kind, slider);
                    if let Some(id) = self.work.add_source(settings) {
                        if kind != Kind::Xy {
                            self.show_all = true;
                            if self.auto_collapse {
                                self.expanded.clear();
                            }
                            self.expanded.push(id);
                        }
                    }
                    ui.close();
                }
            }
            ui.separator();
            ui.checkbox(&mut self.auto_collapse, "Auto-Collapse Sources");
            ui.checkbox(&mut self.show_flow, "Show Source Flow");
        })
        .response
        .on_hover_text("Add a modulation source");
        let hidden = self.work.sources.iter().filter(|s| s.kind.kind() != Kind::Xy).count();
        if hidden > 0 {
            let label = if self.show_all { "<<" } else { ">>" };
            let tip = if self.show_all { "Hide the sources except XY controllers and sliders" } else { "Show all modulation sources" };
            if hui.small_button(label).on_hover_text(tip).clicked() {
                self.show_all = !self.show_all;
            }
            if !self.show_all {
                hui.label(RichText::new(format!("{hidden} hidden")).size(10.0).color(theme::TEXT_DIM));
            }
        }
        if self.work.sources.is_empty() {
            hui.label(RichText::new("Click + to add a source, then drag its dot onto any control").size(11.0).color(theme::TEXT_DIM));
        }
        if let Some(m) = &self.message {
            hui.label(RichText::new(m).size(10.0).color(theme::ACCENT));
        }

        let flow = Rect::from_min_max(pos2(rect.left() + 8.0, header.bottom()), pos2(rect.right() - 8.0, header.bottom() + FLOW));
        let row = Rect::from_min_max(pos2(rect.left() + 8.0, flow.bottom() + 2.0), pos2(rect.right() - 8.0, rect.bottom() - 6.0));
        let mut placed: Vec<(u32, Rect)> = Vec::new();
        let mut rui = ui.new_child(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Min)));
        egui::ScrollArea::horizontal().id_salt("mod_sources").auto_shrink([false, false]).show(&mut rui, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let ids: Vec<u32> = self.work.sources.iter().map(|s| s.id).collect();
            for id in ids {
                let Some(src) = self.work.source(id) else { continue };
                if !self.show_all && src.kind.kind() != Kind::Xy {
                    continue;
                }
                let width = self.source_width(src, row.height());
                let (r, _) = ui.allocate_exact_size(vec2(width, row.height() - 4.0), Sense::hover());
                placed.push((id, r));
                let mut c = ui.new_child(UiBuilder::new().max_rect(r));
                self.source_ui(&mut c, id, r, setter, xy);
            }
        });

        if self.show_flow {
            let p = ui.painter_at(flow);
            for (id, r) in &placed {
                let Some(src) = self.work.source(*id) else { continue };
                let outs = src.kind.outputs().max(1);
                let level = (0..outs).map(|o| self.live().source_out(*id, o).abs()).fold(0.0f32, f32::max);
                let color = self.color_of(*id);
                let strip = Rect::from_min_max(pos2(r.left() + 6.0, flow.top()), pos2(r.right() - 6.0, flow.bottom()));
                p.rect_filled(strip, CornerRadius::same(3), with_alpha(color, 0.06 + 0.2 * level));
                // Particles drifting up, faster and brighter with more output
                for k in 0..6 {
                    let phase = ((self.time * (0.6 + 1.6 * level as f64) + k as f64 / 6.0 + *id as f64 * 0.37) % 1.0) as f32;
                    let x = strip.left() + strip.width() * ((k as f32 * 0.618 + *id as f32 * 0.21) % 1.0);
                    let y = strip.bottom() - phase * strip.height();
                    p.circle_filled(pos2(x, y), 1.4, with_alpha(color, level * (1.0 - phase) * 0.9));
                }
            }
            if placed.iter().any(|(id, _)| self.live().source_out(*id, 0).abs() > 1e-3) {
                ui.ctx().request_repaint();
            }
        }
    }

    /// The slot panel, the drag-and-drop line and the publication of changes.
    pub fn end_frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let (pressed, pointer, down) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos(), i.pointer.primary_down()));

        // Clicking elsewhere closes the panel (a click that opens another one replaces it)
        if pressed {
            if let (Some(r), Some(p)) = (self.panel_rect, pointer) {
                if !r.contains(p) && self.panel_request.is_none() {
                    self.panel = None;
                }
            }
        }
        if let Some(req) = self.panel_request.take() {
            self.panel = Some(req);
        }
        self.panel_rect = None;
        if let Some(panel) = self.panel.clone() {
            self.panel_ui(&ctx, &panel);
        }

        if let Some(d) = self.drag {
            let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("mod_drag"));
            let p = ctx.layer_painter(layer);
            p.rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(90));
            let color = self.color_of(d.source);
            let pointer = pointer.unwrap_or(d.from);
            let mut best: Option<(f32, usize)> = None;
            for (k, (t, r)) in self.registry.iter().enumerate() {
                if !self.work.can_connect(d.source, t) {
                    continue;
                }
                p.rect_stroke(r.expand(2.0), CornerRadius::same(4), Stroke::new(1.0, with_alpha(color, 0.55)), StrokeKind::Outside);
                let dist = if r.contains(pointer) { 0.0 } else { r.distance_to_pos(pointer) };
                if dist < SNAP && best.is_none_or(|(b, _)| dist < b) {
                    best = Some((dist, k));
                }
            }
            let end = match best {
                Some((_, k)) => {
                    let r = self.registry[k].1;
                    p.rect_filled(r.expand(2.0), CornerRadius::same(4), with_alpha(color, 0.22));
                    p.rect_stroke(r.expand(2.0), CornerRadius::same(4), Stroke::new(2.0, color), StrokeKind::Outside);
                    p.text(r.center_top() - vec2(0.0, 6.0), Align2::CENTER_BOTTOM, self.target_name(&self.registry[k].0), FontId::proportional(11.0), theme::TEXT);
                    r.center()
                }
                None => pointer,
            };
            p.line_segment([d.from, end], Stroke::new(2.0, color));
            p.circle_filled(end, 4.0, color);
            if !down {
                if let Some((_, k)) = best {
                    let (t, r) = self.registry[k].clone();
                    if self.work.connect(d.source, d.output, t.clone(), 0.5).is_some() {
                        self.panel = Some(Panel { of: PanelOf::Target(t), anchor: pos2(r.right() + 4.0, r.top()) });
                    }
                }
                self.drag = None;
            }
            ctx.request_repaint();
        }

        if self.work != self.base {
            self.handle.set(self.work.clone());
            self.base = self.work.clone();
        }
    }

    fn panel_ui(&mut self, ctx: &egui::Context, panel: &Panel) {
        let ids: Vec<u32> = match &panel.of {
            PanelOf::Source(id) => self.work.slots.iter().filter(|s| s.source == *id).map(|s| s.id).collect(),
            PanelOf::Target(t) => self.work.slots_for(t).map(|s| s.id).collect(),
        };
        let title = match &panel.of {
            PanelOf::Source(id) => self.work.source(*id).map_or("?".into(), |s| s.name.clone()),
            PanelOf::Target(t) => self.target_name(t),
        };
        let accent = match &panel.of {
            PanelOf::Source(id) => self.color_of(*id),
            PanelOf::Target(t) => self.target_color(t).unwrap_or(theme::TEXT_DIM),
        };
        let area = egui::Area::new(Id::unique("mod_slot_panel"))
            .fixed_pos(panel.anchor)
            .order(egui::Order::Foreground)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(with_alpha(theme::PANEL, 0.98))
                    .stroke(Stroke::new(1.0, with_alpha(accent, 0.7)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_min_width(330.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&title).color(accent).strong().size(12.0));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.menu_button("...", |ui| {
                                    if ui.button("Bypass All").clicked() {
                                        for id in &ids {
                                            if let Some(s) = self.work.slot_mut(*id) {
                                                s.enabled = false;
                                            }
                                        }
                                        ui.close();
                                    }
                                    if ui.button("Enable All").clicked() {
                                        for id in &ids {
                                            if let Some(s) = self.work.slot_mut(*id) {
                                                s.enabled = true;
                                            }
                                        }
                                        ui.close();
                                    }
                                    if ui.button("Invert All").clicked() {
                                        for id in &ids {
                                            if let Some(s) = self.work.slot_mut(*id) {
                                                s.invert = !s.invert;
                                            }
                                        }
                                        ui.close();
                                    }
                                    if ui.button("Delete All").clicked() {
                                        for id in &ids {
                                            self.work.remove_slot(*id);
                                        }
                                        ui.close();
                                    }
                                });
                            });
                        });
                        if ids.is_empty() {
                            ui.label(RichText::new("No modulation yet: drag a source's dot onto a control").size(11.0).color(theme::TEXT_DIM));
                        }
                        let for_target = matches!(panel.of, PanelOf::Target(_));
                        for id in &ids {
                            self.slot_row(ui, *id, 0, for_target);
                        }
                    });
            });
        self.panel_rect = Some(area.response.rect);
        self.next_overlays.push(area.response.rect);
    }

    fn slot_row(&mut self, ui: &mut Ui, id: u32, depth: usize, for_target: bool) {
        let Some(slot) = self.work.slot(id).cloned() else { return };
        let color = self.color_of(slot.source);
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if depth > 0 {
                ui.add_space(14.0 * depth as f32 - 4.0);
                ui.label(RichText::new("L").size(10.0).color(theme::TEXT_DIM));
            }
            let on = slot.enabled;
            if ui.add(egui::Button::new(RichText::new(if on { "On" } else { "Off" }).size(10.0).color(if on { color } else { theme::TEXT_DIM })).small()).on_hover_text("Enable or bypass this slot").clicked() {
                if let Some(s) = self.work.slot_mut(id) {
                    s.enabled = !on;
                }
            }
            if ui.add(egui::Button::new(RichText::new(if slot.invert { "-" } else { "+" }).size(11.0).strong()).small()).on_hover_text("Invert the modulation").clicked() {
                if let Some(s) = self.work.slot_mut(id) {
                    s.invert = !s.invert;
                }
            }
            // Level slider (also a target: drop a source on it to modulate the level)
            let (r, resp) = ui.allocate_exact_size(vec2(120.0, 18.0), Sense::click_and_drag());
            let mods = ui.input(|i| i.modifiers);
            let mut level = slot.level;
            if resp.dragged() {
                level = (level + resp.drag_delta().x / r.width() * if mods.shift { 0.15 } else { 1.0 }).clamp(0.0, 1.0);
            }
            if resp.clicked() && mods.command {
                level = 0.5;
            }
            if mods.alt && resp.dragged() {
                // Alt: every slot of this source moves by the same amount
                let delta = level - slot.level;
                for s in self.work.slots.iter_mut().filter(|s| s.source == slot.source && s.id != id) {
                    s.level = (s.level + delta).clamp(0.0, 1.0);
                }
            }
            if resp.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    level = (level + scroll.signum() * if mods.shift { 0.005 } else { 0.02 }).clamp(0.0, 1.0);
                }
            }
            widgets::entry(ui, &resp, &mut level, widgets::UNIT);
            if level != slot.level {
                if let Some(s) = self.work.slot_mut(id) {
                    s.level = level;
                }
            }
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(3), theme::DISPLAY_BG);
            let mut fill = r;
            fill.set_width(r.width() * level);
            p.rect_filled(fill, CornerRadius::same(3), with_alpha(color, if slot.enabled { 0.5 } else { 0.15 }));
            let live = self.live().slot(id).abs().min(1.0);
            let mut bar = r.shrink2(vec2(0.0, 7.0));
            bar.set_top(r.bottom() - 3.0);
            bar.set_width(r.width() * live);
            p.rect_filled(bar, 0.0, color);
            p.text(r.center(), Align2::CENTER_CENTER, format!("{:.0}%", level * 100.0), FontId::proportional(10.5), theme::TEXT);
            self.register(ui, Target::Slot(id), r);

            // The other end of the connection, changeable
            if for_target && depth == 0 {
                let current = self.work.source(slot.source).map_or("?".into(), |s| s.output_name(slot.output));
                egui::ComboBox::from_id_salt(("slot_src", id)).width(120.0).selected_text(current).show_ui(ui, |ui| {
                    let options: Vec<(u32, u8, String)> = self
                        .work
                        .sources
                        .iter()
                        .flat_map(|s| (0..s.kind.outputs()).map(move |o| (s.id, o, s.output_name(o))))
                        .collect();
                    for (sid, o, name) in options {
                        let selected = sid == slot.source && o == slot.output;
                        if ui.selectable_label(selected, name).clicked() && !selected && self.work.can_connect(sid, &slot.target) {
                            if let Some(s) = self.work.slot_mut(id) {
                                s.source = sid;
                                s.output = o;
                            }
                        }
                    }
                });
            } else {
                let current = self.target_name(&slot.target);
                egui::ComboBox::from_id_salt(("slot_tgt", id)).width(150.0).selected_text(current).show_ui(ui, |ui| {
                    ui.set_max_height(280.0);
                    for t in self.all_targets(slot.source) {
                        let selected = t == slot.target;
                        if ui.selectable_label(selected, self.target_name(&t)).clicked() && !selected {
                            if let Some(s) = self.work.slot_mut(id) {
                                s.target = t;
                            }
                        }
                    }
                });
            }
            if ui.add(egui::Button::new("x").small()).on_hover_text("Remove this slot").clicked() {
                remove = true;
            }
        });
        if remove {
            self.work.remove_slot(id);
            return;
        }
        let children: Vec<u32> = self.work.slots.iter().filter(|s| s.target == Target::Slot(id)).map(|s| s.id).collect();
        for c in children {
            self.slot_row(ui, c, depth + 1, false);
        }
    }
}
