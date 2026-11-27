//! What the Florence Series panels share: the ivory faceplate, lapis blue for the gate and
//! terracotta for the compressor, deep navy display wells with dB scales, bar meters, peak
//! readouts and the level handle (a pill that sits on a scale and is dragged to its level).

use crate::panel::{Faceplate, Finish, Panel};
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use nice_plug::prelude::*;

pub const FACEPLATE: Faceplate = Faceplate { base: Color32::from_rgb(232, 226, 211), ink: Color32::from_rgb(64, 52, 44), accent: TERRACOTTA, finish: Finish::Satin, corner: 10.0 };
/// The raised bezel around a display well.
pub const BEZEL: Color32 = Color32::from_rgb(243, 239, 229);
pub const WELL: Color32 = Color32::from_rgb(20, 30, 50);
pub const WELL_GRID: Color32 = Color32::from_rgb(54, 70, 98);
pub const LAPIS: Color32 = Color32::from_rgb(58, 128, 214);
pub const TERRACOTTA: Color32 = Color32::from_rgb(224, 112, 48);
pub const CRIMSON: Color32 = Color32::from_rgb(178, 40, 44);
pub const GOLD: Color32 = Color32::from_rgb(220, 172, 64);
pub const MUTED: Color32 = Color32::from_rgb(130, 118, 104);

/// A vertical dB scale in design units: `max_db` at `top`, `min_db` at `top + height`.
#[derive(Debug, Clone, Copy)]
pub struct DbScale {
    pub top: f32,
    pub height: f32,
    pub max_db: f32,
    pub min_db: f32,
}

impl DbScale {
    pub fn y(&self, db: f32) -> f32 {
        self.top + ((self.max_db - db) / (self.max_db - self.min_db)).clamp(0.0, 1.0) * self.height
    }

    pub fn db(&self, y: f32) -> f32 {
        self.max_db - (y - self.top) / self.height * (self.max_db - self.min_db)
    }
}

/// A raised ivory bezel with a navy well inside it (`inset` design units in).
pub fn bezel(painter: &Painter, panel: &Panel, area: Rect, inset: f32) -> Rect {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let corner = CornerRadius::same(panel.len(14.0) as u8);
    painter.rect_filled(r.translate(vec2(0.0, panel.len(3.0))), corner, Color32::from_black_alpha(40));
    painter.rect_filled(r, corner, BEZEL);
    painter.rect_stroke(r, corner, Stroke::new(panel.len(1.0), Color32::from_black_alpha(30)), StrokeKind::Inside);
    let inner = Rect::from_min_max(area.min + vec2(inset, inset), area.max - vec2(inset, inset));
    well(painter, panel, inner);
    inner
}

/// A navy display well (design-space rect).
pub fn well(painter: &Painter, panel: &Panel, area: Rect) {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let corner = CornerRadius::same(panel.len(8.0) as u8);
    painter.rect_filled(r.expand(panel.len(2.0)), corner, Color32::from_rgb(10, 14, 24));
    painter.rect_filled(r, corner, WELL);
    // Inner shadow along the top
    painter.rect_filled(Rect::from_min_max(r.min, egui::pos2(r.max.x, r.min.y + panel.len(5.0))), corner, Color32::from_black_alpha(60));
}

/// Tick marks and labels every `step` dB from the scale's top to its bottom, on the left of `x`
/// (or the right when `right`), plus faint grid lines across `grid` (design x range).
#[allow(clippy::too_many_arguments)]
pub fn ticks(painter: &Painter, panel: &Panel, scale: &DbScale, x: f32, step: f32, right: bool, color: Color32, grid: Option<(f32, f32)>, show_zero: bool) {
    let mut db = scale.max_db;
    while db >= scale.min_db - 0.01 {
        let y = scale.y(db);
        if let Some((a, b)) = grid {
            panel.line(painter, (a, y), (b, y), 1.0, WELL_GRID.gamma_multiply(0.7));
        }
        if db < -0.01 || show_zero {
            let (a, b, align, tx) = if right { (x, x + 4.0, Align2::LEFT_CENTER, x + 6.0) } else { (x - 4.0, x, Align2::RIGHT_CENTER, x - 6.0) };
            panel.line(painter, (a, y), (b, y), 1.0, color);
            panel.text(painter, tx, y, align, &format!("{}", (-db).round() as i32), panel.font(8.0), color);
        }
        db -= step;
    }
}

/// A bar meter: filled from the bottom up to `db` (a level), or from the top down by `db`
/// (a reduction) when `from_top`.
#[allow(clippy::too_many_arguments)]
pub fn bar(painter: &Painter, panel: &Panel, x: f32, w: f32, scale: &DbScale, db: f32, color: Color32, from_top: bool) {
    let track = panel.rect(x, scale.top, w, scale.height);
    let corner = CornerRadius::same(panel.len(3.0) as u8);
    painter.rect_filled(track, corner, Color32::from_rgb(12, 18, 32));
    let r = if from_top {
        let bottom = scale.y(scale.max_db - db.max(0.0));
        panel.rect(x, scale.top, w, bottom - scale.top)
    } else {
        let top = scale.y(db);
        panel.rect(x, top, w, scale.top + scale.height - top)
    };
    if r.height() > 0.5 {
        painter.rect_filled(r, corner, color);
        // A lighter edge on the moving end
        let edge = if from_top { Rect::from_min_max(egui::pos2(r.min.x, r.max.y - panel.len(2.0)), r.max) } else { Rect::from_min_max(r.min, egui::pos2(r.max.x, r.min.y + panel.len(2.0))) };
        painter.rect_filled(edge, 0.0, Color32::from_white_alpha(90));
    }
}

/// A plain readout: dark text on the faceplate, clickable (returns the response).
pub fn readout(ui: &mut Ui, painter: &Painter, panel: &Panel, x: f32, y: f32, text: &str, size: f32, color: Color32, tip: &str) -> Response {
    let font = panel.font(size);
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    let rect = Rect::from_center_size(panel.pos(x, y), galley.size() + vec2(panel.len(8.0), panel.len(2.0)));
    let resp = ui.allocate_rect(rect, Sense::click());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, if resp.hovered() { color.gamma_multiply(0.7) } else { color });
    resp
}

/// A level in dB with one decimal, or "-INF" for the minus-infinity end.
pub fn db_text(db: f32, minus_inf: f32) -> String {
    if db <= minus_inf + 0.01 { "-INF".to_owned() } else { format!("{db:.1}") }
}

/// A peak value for a readout (dB, one decimal, "-INF" below -99).
pub fn peak_text(db: f32) -> String {
    if db < -99.0 { "-INF".to_owned() } else { format!("{db:.1}") }
}

/// A small value box (design-space rect) showing `text`: drag vertically to change the
/// parameter (Shift for fine), mouse wheel, double-click to type, Ctrl+click to reset.
pub fn value_box<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, area: Rect, text: &str, color: Color32, enabled: bool) -> Response {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let resp = ui.allocate_rect(r, if enabled { Sense::click_and_drag() } else { Sense::hover() });
    if enabled {
        crate::controls::drive(ui, &resp, param, setter, crate::controls::Axis::Vertical, panel.len(220.0));
    }
    let corner = CornerRadius::same(panel.len(5.0) as u8);
    painter.rect_filled(r, corner, if enabled { Color32::from_rgb(34, 42, 58) } else { Color32::from_rgb(160, 152, 140) });
    if enabled && (resp.hovered() || resp.dragged()) {
        painter.rect_stroke(r, corner, Stroke::new(panel.len(1.2), color), StrokeKind::Inside);
    }
    let ink = if enabled { Color32::from_gray(236) } else { Color32::from_gray(225) };
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(panel.len(area.height() * 0.55)), ink);
    resp
}

/// A pill button showing `text` that steps an enum (or bool) parameter: click for the next
/// value, right-click for the previous, Ctrl+click for the default. `lit` fills it with `color`.
#[allow(clippy::too_many_arguments)]
pub fn step_button<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, area: Rect, text: &str, color: Color32, lit: bool) -> Response {
    let r = panel.rect(area.left(), area.top(), area.width(), area.height());
    let resp = ui.allocate_rect(r, Sense::click());
    let (index, steps) = crate::controls::step_of(param);
    let target = if resp.clicked() && ui.input(|i| i.modifiers.command) {
        Some(param.default_normalized_value())
    } else if resp.clicked() {
        Some(((index + 1) % (steps + 1)) as f32 / steps as f32)
    } else if resp.secondary_clicked() {
        Some(((index + steps) % (steps + 1)) as f32 / steps as f32)
    } else {
        None
    };
    if let Some(t) = target {
        crate::controls::set_once(setter, param, t);
    }
    pill(painter, panel, r, text, color, lit, resp.hovered());
    resp
}

/// Paints a rounded pill: filled with `color` when lit, outlined otherwise.
pub fn pill(painter: &Painter, panel: &Panel, r: Rect, text: &str, color: Color32, lit: bool, hovered: bool) {
    let corner = CornerRadius::same((r.height() / 2.0) as u8);
    painter.rect_filled(r.translate(vec2(0.0, panel.len(1.2))), corner, Color32::from_black_alpha(45));
    painter.rect_filled(r, corner, if lit { color } else { BEZEL });
    painter.rect_stroke(r, corner, Stroke::new(panel.len(if hovered { 1.8 } else { 1.2 }), color), StrokeKind::Inside);
    let ink = if lit { Color32::WHITE } else { color.gamma_multiply(0.9) };
    painter.text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(panel.len((r.height() / panel.scale) * 0.5)), ink);
}

/// A horizontal slider: a groove from `x0` to `x1` at `y` (design units) with a pill of
/// `w` x `h` riding on it at the parameter's (normalized) position, showing `text`. Drag it to a
/// position, Shift for fine, the mouse wheel nudges, Ctrl+click resets and double-click types a
/// value.
#[allow(clippy::too_many_arguments)]
pub fn hslider<P: Param>(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &P, x0: f32, x1: f32, y: f32, w: f32, h: f32, color: Color32, text: &str, tip: &str) -> Response {
    let span = x1 - x0 - w;
    let norm = param.unmodulated_normalized_value();
    let hit = panel.rect(x0 - 2.0, y - h / 2.0 - 2.0, x1 - x0 + 4.0, h + 4.0);
    let resp = ui.allocate_rect(hit, Sense::click_and_drag()).on_hover_text(tip);
    let id = resp.id.with("florence_hslider");
    let (mods, scroll) = ui.input(|i| (i.modifiers, i.smooth_scroll_delta.y));
    let set = |n: f32| setter.set_parameter_normalized(param, n.clamp(0.0, 1.0));
    if resp.drag_started() {
        setter.begin_set_parameter(param);
        ui.data_mut(|d| d.insert_temp(id, (norm, resp.interact_pointer_pos().map_or(0.0, |p| p.x))));
    }
    if resp.dragged() {
        if let (Some(pos), Some((start_norm, start_x))) = (resp.interact_pointer_pos(), ui.data(|d| d.get_temp::<(f32, f32)>(id))) {
            if mods.shift {
                set(start_norm + (pos.x - start_x) / panel.scale / span * 0.1);
            } else {
                let design_x = (pos.x - panel.rect.left()) / panel.scale;
                set((design_x - x0 - w / 2.0) / span);
            }
        }
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if resp.clicked() && mods.command {
        crate::controls::set_once(setter, param, param.default_normalized_value());
    }
    if resp.hovered() && scroll.abs() > 0.0 {
        crate::controls::set_once(setter, param, (norm + if mods.shift { 0.002 } else { 0.01 } * scroll.signum()).clamp(0.0, 1.0));
    }
    let mut entry = ui.new_child(egui::UiBuilder::new().max_rect(resp.rect));
    craft_gui::knob::value_entry(&mut entry, &resp, &[param], setter);

    // The groove, the filled part up to the pill, and the pill
    let px = x0 + norm * span;
    painter.line_segment([panel.pos(x0, y), panel.pos(x1, y)], Stroke::new(panel.len(3.0), Color32::from_black_alpha(70)));
    painter.line_segment([panel.pos(x0, y), panel.pos(px + w / 2.0, y)], Stroke::new(panel.len(2.0), color));
    let pill = panel.rect(px, y - h / 2.0, w, h);
    let corner = CornerRadius::same((pill.height() / 2.0) as u8);
    let active = resp.hovered() || resp.dragged();
    painter.rect_filled(pill.translate(vec2(0.0, panel.len(1.5))), corner, Color32::from_black_alpha(90));
    painter.rect_filled(pill, corner, Color32::from_rgb(30, 36, 50));
    painter.rect_stroke(pill, corner, Stroke::new(panel.len(if active { 2.6 } else { 2.0 }), if active { color.gamma_multiply(1.2) } else { color }), StrokeKind::Inside);
    painter.text(pill.center(), Align2::CENTER_CENTER, text, FontId::proportional(panel.len(h * 0.55)), Color32::from_gray(238));
    resp
}

#[derive(Clone)]
struct HandleDrag {
    main: f32,
    linked: Vec<f32>,
}

/// A level handle: a pill across `x .. x + w` (design units) at the parameter's level on
/// `scale`, showing `text`. Drag it to a level (the pointer's position), Shift for fine, the
/// mouse wheel nudges, Ctrl+click resets and double-click types a value. `linked` parameters
/// move by the same number of dB. Below the bottom of the scale the parameter goes to its
/// minimum (minus infinity for a gate threshold).
#[allow(clippy::too_many_arguments)]
pub fn handle(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, linked: &[&FloatParam], scale: &DbScale, x: f32, w: f32, h: f32, color: Color32, text: &str, tip: &str) -> Response {
    let track = Track { top: scale.top, height: scale.height, y_of: &|v| scale.y(v), value_at: &|y| scale.db(y), round: 0.1, nudge: &|v, d| v + 0.5 * d, floor_below: true };
    handle_on(ui, panel, painter, setter, param, linked, &track, x, w, h, color, text, tip)
}

/// A vertical track for [`handle_on`]: how a value maps to a design y and back.
pub struct Track<'a> {
    pub top: f32,
    pub height: f32,
    pub y_of: &'a dyn Fn(f32) -> f32,
    pub value_at: &'a dyn Fn(f32) -> f32,
    /// Dragged values are rounded to multiples of this.
    pub round: f32,
    /// The value one mouse-wheel step (+1 or -1, a fifth of that with Shift) away.
    pub nudge: &'a dyn Fn(f32, f32) -> f32,
    /// Dragging below the track sets the parameter's minimum.
    pub floor_below: bool,
}

/// [`handle`] on any track (a ratio, for instance, rather than a dB scale).
#[allow(clippy::too_many_arguments)]
pub fn handle_on(ui: &mut Ui, panel: &Panel, painter: &Painter, setter: &ParamSetter, param: &FloatParam, linked: &[&FloatParam], track: &Track, x: f32, w: f32, h: f32, color: Color32, text: &str, tip: &str) -> Response {
    let y = (track.y_of)(param.unmodulated_plain_value());
    let hit = panel.rect(x - 4.0, track.top - h, w + 8.0, track.height + 2.0 * h);
    let resp = ui.allocate_rect(hit, Sense::click_and_drag()).on_hover_text(tip);
    let id = resp.id.with("florence_handle");
    let (mods, scroll) = ui.input(|i| (i.modifiers, i.smooth_scroll_delta.y));
    let range = param.preview_plain(1.0) - param.preview_plain(0.0);
    let apply = |value: f32, start: &HandleDrag| {
        setter.set_parameter(param, value);
        for (p, s) in linked.iter().zip(&start.linked) {
            setter.set_parameter(*p, s + (value - start.main));
        }
    };
    let begin = || {
        setter.begin_set_parameter(param);
        linked.iter().for_each(|p| setter.begin_set_parameter(*p));
    };
    let end = || {
        setter.end_set_parameter(param);
        linked.iter().for_each(|p| setter.end_set_parameter(*p));
    };
    let start_state = || HandleDrag { main: param.unmodulated_plain_value(), linked: linked.iter().map(|p| p.unmodulated_plain_value()).collect() };
    if resp.drag_started() {
        begin();
        ui.data_mut(|d| d.insert_temp(id, start_state()));
    }
    if resp.dragged() {
        if let (Some(pos), Some(start)) = (resp.interact_pointer_pos(), ui.data(|d| d.get_temp::<HandleDrag>(id))) {
            let design_y = (pos.y - panel.rect.top()) / panel.scale;
            let value = if mods.shift {
                // Fine: a tenth of the pointer's movement from where the drag started
                let start_y = (track.y_of)(start.main);
                (track.value_at)(start_y + (design_y - start_y) * 0.1)
            } else if track.floor_below && design_y > track.top + track.height + h * 0.5 {
                param.preview_plain(0.0)
            } else {
                (track.value_at)(design_y)
            };
            apply((value / track.round).round() * track.round, &start);
        }
    }
    if resp.drag_stopped() {
        end();
    }
    if resp.clicked() && mods.command {
        let start = start_state();
        begin();
        apply(param.default_plain_value(), &start);
        end();
    }
    if resp.hovered() && scroll.abs() > 0.0 {
        let start = start_state();
        let step = if mods.shift { 0.2 } else { 1.0 } * scroll.signum();
        begin();
        apply((track.nudge)(start.main, step).clamp(param.preview_plain(0.0), param.preview_plain(0.0) + range), &start);
        end();
    }
    let mut entry = ui.new_child(egui::UiBuilder::new().max_rect(resp.rect));
    let mut all = vec![param];
    all.extend_from_slice(linked);
    craft_gui::knob::value_entry(&mut entry, &resp, &all, setter);

    // The pill
    let pill = panel.rect(x, y - h / 2.0, w, h);
    let corner = CornerRadius::same((pill.height() / 2.0) as u8);
    let active = resp.hovered() || resp.dragged();
    // The level line through the well
    painter.line_segment([panel.pos(x - 6.0, y), panel.pos(x + w + 6.0, y)], Stroke::new(panel.len(2.0), color));
    painter.rect_filled(pill.translate(vec2(0.0, panel.len(1.5))), corner, Color32::from_black_alpha(90));
    painter.rect_filled(pill, corner, Color32::from_rgb(30, 36, 50));
    painter.rect_stroke(pill, corner, Stroke::new(panel.len(if active { 2.6 } else { 2.0 }), if active { color.gamma_multiply(1.2) } else { color }), StrokeKind::Inside);
    if !text.is_empty() {
        painter.text(pill.center(), Align2::CENTER_CENTER, text, FontId::proportional(panel.len(h * 0.55)), Color32::from_gray(238));
    }
    resp
}
