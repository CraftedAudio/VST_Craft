//! The on-screen keyboard: the correction rules above the keys, the range, and the keys
//! themselves (they play the reference tone or set the target pitch).
//!
//! - Click a rule cell to step the note to the next rule (right-click steps back). With Group
//!   Octaves on, the change applies to that note in every octave.
//! - Drag either border of the grayed-out area to set the range: notes outside it are never
//!   corrected.
//! - Hold a key to play it.
//!
//! The sung note is lit orange, the target note carries a green mark, MIDI notes held are
//! tinted blue.

use breakers_kit::Panel;
use breakers_pitch::look::{self, AMBER, CORRECTED, DETECTED};
use breakers_pitch::ScaleStore;
use craft_tune::notes::note_name;
use egui::{pos2, Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui};

/// The keys shown: C0 to C7 (middle C is C3).
pub const FIRST: i32 = 24;
pub const LAST: i32 = 108;

fn is_white(n: i32) -> bool {
    matches!(n.rem_euclid(12), 0 | 2 | 4 | 5 | 7 | 9 | 11)
}

/// What the keyboard reports.
pub struct Played {
    /// The key held under the pointer.
    pub note: Option<i32>,
}

/// The keyboard's geometry in design units.
struct Geometry {
    x0: f32,
    white_w: f32,
    black_w: f32,
}

impl Geometry {
    fn new(x0: f32, width: f32) -> Self {
        let whites = (FIRST..=LAST).filter(|&n| is_white(n)).count() as f32;
        let white_w = width / whites;
        Self { x0, white_w, black_w: white_w * 0.62 }
    }

    /// The left edge and width of key `n`.
    fn span(&self, n: i32) -> (f32, f32) {
        let whites_before = (FIRST..n).filter(|&k| is_white(k)).count() as f32;
        if is_white(n) {
            (self.x0 + whites_before * self.white_w, self.white_w)
        } else {
            (self.x0 + whites_before * self.white_w - self.black_w / 2.0, self.black_w)
        }
    }

    /// The border position between notes `n - 1` and `n` (for the range).
    fn border(&self, n: i32) -> f32 {
        let whites_before = (FIRST..n).filter(|&k| is_white(k)).count() as f32;
        if is_white(n) {
            self.x0 + whites_before * self.white_w
        } else {
            self.x0 + whites_before * self.white_w - self.black_w / 2.0
        }
    }
}

/// Draws the keyboard in design area `area` (rule strip on top).
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, panel: &Panel, area: Rect, store: &ScaleStore, group_octaves: bool, detected: Option<f32>, target: Option<i32>, held: [u64; 2]) -> Played {
    let painter = ui.painter().clone();
    let g = Geometry::new(area.left(), area.width());
    let strip_h = 30.0;
    let row_h = strip_h / 2.0;
    let keys_top = area.top() + strip_h + 2.0;
    let keys_h = area.bottom() - keys_top;
    let black_h = keys_h * 0.62;
    let state = store.get();
    let is_held = |n: i32| (0..128).contains(&n) && held[n as usize / 64] & (1 << (n % 64)) != 0;
    let sung = detected.map(|d| d.round() as i32);

    // Rule cells
    painter.rect_filled(panel.rect(area.left(), area.top(), area.width(), strip_h), 2.0, look::INSET);
    for n in FIRST..=LAST {
        let (x, w) = g.span(n);
        let y = if is_white(n) { area.top() + row_h } else { area.top() };
        let cell = panel.rect(x + 0.5, y + 0.5, w - 1.0, row_h - 1.0);
        let id = ui.scope_id().with(("rule_cell", n));
        let resp = ui.interact(cell, id, Sense::click()).on_hover_text(format!("{}: {}\nClick: next rule, right-click: back{}", note_name(n), state.rule(n).name(), if group_octaves { " (every octave)" } else { "" }));
        let hot = resp.hovered();
        if hot {
            painter.rect_filled(cell, 1.0, Color32::from_white_alpha(14));
        }
        look::rule_mark(&painter, cell, state.rule(n), hot);
        if resp.clicked() || resp.secondary_clicked() {
            let next = if resp.clicked() { state.rule(n).next() } else { state.rule(n).prev() };
            store.edit(|s| s.set_rule(n, next, group_octaves));
        }
    }

    // Keys: whites, then blacks over them
    let key_rect = |n: i32| {
        let (x, w) = g.span(n);
        if is_white(n) {
            panel.rect(x + 0.4, keys_top, w - 0.8, keys_h)
        } else {
            panel.rect(x, keys_top, w, black_h)
        }
    };
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let down = ui.input(|i| i.pointer.primary_down());
    // The key under the pointer (blacks first: they sit on top)
    let under = pointer.and_then(|p| (FIRST..=LAST).filter(|&n| !is_white(n)).find(|&n| key_rect(n).contains(p)).or_else(|| (FIRST..=LAST).filter(|&n| is_white(n)).find(|&n| key_rect(n).contains(p))));
    for pass in [true, false] {
        for n in (FIRST..=LAST).filter(|&n| is_white(n) == pass) {
            let r = key_rect(n);
            let base = if pass { Color32::from_gray(222) } else { Color32::from_gray(26) };
            let mut fill = base;
            if is_held(n) {
                fill = if pass { Color32::from_rgb(150, 190, 240) } else { Color32::from_rgb(50, 90, 150) };
            }
            if sung == Some(n) {
                fill = if pass { DETECTED } else { DETECTED.gamma_multiply(0.8) };
            }
            painter.rect_filled(r, CornerRadius { nw: 0, ne: 0, sw: 2, se: 2 }, fill);
            painter.rect_stroke(r, CornerRadius { nw: 0, ne: 0, sw: 2, se: 2 }, Stroke::new(panel.len(0.8), Color32::from_black_alpha(200)), StrokeKind::Inside);
            if target == Some(n) {
                let c = pos2(r.center().x, r.bottom() - r.width().min(panel.len(14.0)) * 0.6);
                painter.circle_filled(c, r.width() * 0.28, CORRECTED);
                painter.circle_stroke(c, r.width() * 0.28, Stroke::new(panel.len(0.8), Color32::from_black_alpha(160)));
            }
            if pass && n.rem_euclid(12) == 0 {
                painter.text(pos2(r.center().x, r.bottom() - panel.len(4.0)), Align2::CENTER_BOTTOM, note_name(n), panel.font(7.0), Color32::from_gray(90));
            }
        }
    }

    // The range: gray outside, borders to drag
    let lo_x = g.border(state.lo);
    let hi_x = g.border(state.hi + 1).min(area.right());
    let shade = Color32::from_black_alpha(150);
    if lo_x > area.left() {
        painter.rect_filled(panel.rect(area.left(), keys_top, lo_x - area.left(), keys_h), 0.0, shade);
    }
    if hi_x < area.right() {
        painter.rect_filled(panel.rect(hi_x, keys_top, area.right() - hi_x, keys_h), 0.0, shade);
    }
    let drag_id = ui.scope_id().with("range_drag");
    let mut dragging: Option<bool> = ui.data(|d| d.get_temp(drag_id));
    let near = |x: f32| pointer.is_some_and(|p| ((p.x - panel.pos(x, 0.0).x).abs() < panel.len(4.0)) && p.y > panel.pos(0.0, keys_top).y && p.y < panel.pos(0.0, keys_top + keys_h).y);
    let over_border = if near(lo_x) { Some(true) } else if near(hi_x) { Some(false) } else { None };
    for (x, lo) in [(lo_x, true), (hi_x, false)] {
        let hot = over_border == Some(lo) || dragging == Some(lo);
        painter.line_segment([panel.pos(x, keys_top), panel.pos(x, keys_top + keys_h)], Stroke::new(panel.len(if hot { 3.0 } else { 2.0 }), if hot { Color32::WHITE } else { AMBER }));
        let tab = panel.rect(x - 4.0, keys_top + keys_h * 0.5 - 9.0, 8.0, 18.0);
        painter.rect_filled(tab, 2.0, if hot { Color32::WHITE } else { AMBER });
    }
    let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
    if primary_pressed && over_border.is_some() {
        dragging = over_border;
    }
    if over_border.is_some() || dragging.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    if let (Some(lo), Some(p)) = (dragging, pointer) {
        if down {
            // The note whose border is nearest the pointer
            let x = (p.x - panel.rect.left()) / panel.scale;
            let n = (FIRST..=LAST + 1).min_by(|&a, &b| (g.border(a) - x).abs().total_cmp(&(g.border(b) - x).abs())).unwrap_or(FIRST);
            store.edit(|s| if lo { s.set_range(n.min(s.hi - 1), s.hi) } else { s.set_range(s.lo, (n - 1).max(s.lo + 1)) });
        }
    }
    if !down {
        dragging = None;
    }
    ui.data_mut(|d| {
        if let Some(v) = dragging {
            d.insert_temp(drag_id, v);
        } else {
            d.remove::<bool>(drag_id);
        }
    });

    // Playing a key (not while setting the range)
    let keys_area = panel.rect(area.left(), keys_top, area.width(), keys_h);
    let resp = ui.interact(keys_area, ui.scope_id().with("keys"), Sense::click_and_drag());
    let playing = dragging.is_none() && over_border.is_none() && down && (resp.is_pointer_button_down_on() || resp.dragged());
    let note = if playing { under } else { None };
    if let Some(n) = note {
        let r = key_rect(n);
        painter.rect_stroke(r, 2.0, Stroke::new(panel.len(1.5), Color32::WHITE), StrokeKind::Inside);
    }
    if resp.hovered() && dragging.is_none() && over_border.is_none() {
        if let Some(n) = under {
            resp.clone().on_hover_text(format!("{}{}", note_name(n), if (n < state.lo) || (n > state.hi) { " (outside the range: not corrected)" } else { "" }));
        }
    }
    Played { note }
}
