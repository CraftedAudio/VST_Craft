//! The signal chain: one tile per module (power, solo, difference meter, remove), drag to
//! reorder, and the + menu to add modules.

use nice_plug::prelude::Enum;
use super::Ctx;
use crate::params::{ModuleKind, SLOTS};
use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, Sense, Stroke, Ui};
use nucleon_kit::theme::{self, with_alpha};
use nucleon_kit::widgets::{icon, power, set};

const TILE_W: f32 = 98.0;
const TILE_H: f32 = 60.0;
const GAP: f32 = 6.0;

/// Writes a new chain order to the slot parameters.
pub fn write_chain(c: &Ctx, order: &[ModuleKind]) {
    for (i, slot) in c.params.slots.iter().enumerate() {
        let k = order.get(i).copied().unwrap_or(ModuleKind::Empty);
        if slot.kind.value() != k {
            set(c.setter, &slot.kind, k);
        }
    }
}

pub fn chain_vec(c: &Ctx) -> Vec<ModuleKind> {
    let (chain, n) = c.params.chain();
    chain[..n].to_vec()
}

pub fn add_module(c: &mut Ctx, kind: ModuleKind) {
    let mut order = chain_vec(c);
    if order.contains(&kind) || order.len() >= SLOTS {
        return;
    }
    // A limiter belongs at the end: insert new modules before a trailing Maximizer
    let pos = if kind != ModuleKind::Maximizer && order.last() == Some(&ModuleKind::Maximizer) { order.len() - 1 } else { order.len() };
    order.insert(pos, kind);
    write_chain(c, &order);
    if let Some(h) = c.params.header(kind) {
        if !h.on.value() {
            set(c.setter, h.on, true);
        }
    }
    c.update_view(|v| v.selected = pos);
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx) {
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, theme::PANEL_LO);
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::GRID));
    let order = chain_vec(c);
    let selected = c.view.selected.min(order.len().saturating_sub(1));
    let top = rect.top() + (rect.height() - TILE_H) / 2.0;
    // Tiles share the width (the add button keeps its room)
    let available = rect.width() - 24.0 - TILE_W * 0.42 - GAP;
    let tile_w = if order.is_empty() { TILE_W } else { ((available - GAP * order.len() as f32) / order.len() as f32).clamp(34.0, TILE_W) };
    let any_solo = order.iter().any(|&k| c.params.header(k).is_some_and(|h| h.solo.value()));
    let mut x = rect.left() + 12.0;
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let mut drop_index: Option<usize> = None;
    let mut remove: Option<ModuleKind> = None;

    for (i, &kind) in order.iter().enumerate() {
        let tile = Rect::from_min_size(pos2(x, top), vec2(tile_w, TILE_H));
        let id = ui.scope_id().with(("tile", i));
        let resp = ui.interact(tile, id, Sense::click_and_drag());
        if resp.clicked() {
            c.update_view(|v| {
                v.selected = i;
                v.navigator = false;
            });
        }
        if resp.drag_started() {
            c.ui.drag_slot = Some((i, 0.0));
        }
        let dragging = c.ui.drag_slot.is_some_and(|(d, _)| d == i);
        let Some(h) = c.params.header(kind) else { continue };
        let on = h.on.value();
        let heard = on && (!any_solo || h.solo.value());
        let sel = i == selected;
        let fill = if sel { theme::PANEL_HI } else if resp.hovered() { theme::PANEL } else { theme::PANEL_LO };
        painter.rect_filled(tile, CornerRadius::same(6), if dragging { with_alpha(theme::ACCENT, 0.15) } else { fill });
        painter.rect_stroke(tile, CornerRadius::same(6), Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { theme::ACCENT } else { theme::GRID_STRONG }), egui::StrokeKind::Inside);
        let label = if tile_w < 80.0 { kind.short() } else { kind.name() };
        let size = if tile_w < 60.0 { 9.5 } else { 11.5 };
        painter.with_clip_rect(tile.shrink(2.0)).text(pos2(tile.left() + 5.0, tile.top() + 27.0), Align2::LEFT_CENTER, label, FontId::proportional(size), if heard { theme::TEXT } else { theme::TEXT_FAINT });

        // Power and solo
        let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(tile.min + vec2(4.0, 3.0), vec2(tile_w - 8.0, 16.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        tui.spacing_mut().item_spacing.x = 1.0;
        if power(&mut tui, on, 16.0).on_hover_text("Module on/off").clicked() {
            set(c.setter, h.on, !on);
        }
        if icon(&mut tui, "S", h.solo.value(), theme::SOLO, 16.0).on_hover_text("Solo this module").clicked() {
            set(c.setter, h.solo, !h.solo.value());
        }
        if resp.hovered() || tui.rect_contains_pointer(tui.max_rect()) {
            tui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon(ui, "×", false, theme::WARN, 16.0).on_hover_text("Remove from the chain").clicked() {
                    remove = Some(kind);
                }
            });
        }

        // Difference meter: level change through the module
        let d = c.shared.difference[kind.to_index()].load(std::sync::atomic::Ordering::Relaxed).clamp(-6.0, 6.0);
        let bar = Rect::from_min_max(pos2(tile.left() + 8.0, tile.bottom() - 13.0), pos2(tile.right() - 8.0, tile.bottom() - 8.0));
        painter.rect_filled(bar, 2.0, theme::DISPLAY_BG);
        let mid = bar.center().x;
        let end = mid + d / 6.0 * bar.width() / 2.0;
        if heard {
            let r = Rect::from_min_max(pos2(mid.min(end), bar.top()), pos2(mid.max(end), bar.bottom()));
            painter.rect_filled(r, 1.0, if d >= 0.0 { theme::ACCENT } else { theme::GOLD });
        }
        painter.vline(mid, bar.y_range(), Stroke::new(1.0, theme::TEXT_FAINT));
        resp.on_hover_text(format!("{}: {:+.1} dB through the module", kind.name(), d));

        if let (Some((_, _)), Some(p)) = (c.ui.drag_slot, pointer) {
            if p.x >= tile.left() - GAP && p.x < tile.right() + GAP / 2.0 && rect.contains(p) {
                drop_index = Some(if p.x < tile.center().x { i } else { i + 1 });
            }
        }
        x += tile_w + GAP;
    }

    // The add button
    let add = Rect::from_min_size(pos2(x, top), vec2(TILE_W * 0.42, TILE_H));
    let add_resp = ui.interact(add, ui.scope_id().with("add_module"), Sense::click());
    painter.rect_stroke(add, CornerRadius::same(6), Stroke::new(1.0, if add_resp.hovered() { theme::ACCENT } else { theme::GRID_STRONG }), egui::StrokeKind::Inside);
    painter.text(add.center(), Align2::CENTER_CENTER, "+", FontId::proportional(22.0), if add_resp.hovered() { theme::ACCENT } else { theme::TEXT_DIM });
    if order.is_empty() {
        painter.text(pos2(add.right() + 14.0, add.center().y), Align2::LEFT_CENTER, "Add modules to build a mastering chain, or let the Navigator build one", FontId::proportional(12.0), theme::TEXT_DIM);
    }
    let popup_id = ui.scope_id().with("add_menu");
    egui::Popup::menu(&add_resp).id(popup_id).show(|ui| {
        ui.set_min_width(190.0);
        for kind in ModuleKind::ALL {
            let present = order.contains(&kind);
            if ui.add_enabled(!present, egui::Button::new(kind.name()).frame(false)).clicked() {
                add_module(c, kind);
                ui.close();
            }
        }
    });

    // Finish a drag
    if let Some((from, _)) = c.ui.drag_slot {
        if let Some(to) = drop_index {
            let x = to as f32 * (tile_w + GAP);
            painter.vline(rect.left() + 12.0 + x - GAP / 2.0, (top - 2.0)..=(top + TILE_H + 2.0), Stroke::new(2.0, theme::ACCENT));
        }
        if ui.input(|i| i.pointer.any_released()) {
            if let Some(to) = drop_index {
                if to != from && to != from + 1 {
                    let mut new = order.clone();
                    let k = new.remove(from);
                    let to = if to > from { to - 1 } else { to };
                    new.insert(to, k);
                    write_chain(c, &new);
                    c.update_view(|v| v.selected = to);
                }
            }
            c.ui.drag_slot = None;
        }
    }

    if let Some(k) = remove {
        let new: Vec<ModuleKind> = order.iter().copied().filter(|&o| o != k).collect();
        write_chain(c, &new);
        if let Some(h) = c.params.header(k) {
            if h.solo.value() {
                set(c.setter, h.solo, false);
            }
        }
        c.update_view(|v| v.selected = v.selected.min(new.len().saturating_sub(1)));
    }
}
