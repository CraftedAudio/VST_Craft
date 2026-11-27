//! The software strip above a hardware panel: undo/redo, A/B, copy and presets.

use craft_gui::history::History;
use craft_gui::presets::PresetBrowser;
use craft_gui::theme;
use egui::{vec2, Align, Layout, Rect, Ui, UiBuilder};
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::Params;

/// Draws the toolbar in `rect`. Returns whether a preset was loaded.
pub fn show(ui: &mut Ui, rect: Rect, undo: &mut History, presets: &mut PresetBrowser, gui: &GuiContext, params: &dyn Params) -> bool {
    ui.painter().rect_filled(rect, 0.0, theme::BG);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 3.0))).layout(Layout::left_to_right(Align::Center)));
    if ui.add_enabled(undo.can_undo(), egui::Button::new("Undo")).clicked() {
        undo.undo(gui);
    }
    if ui.add_enabled(undo.can_redo(), egui::Button::new("Redo")).clicked() {
        undo.redo(gui);
    }
    let ab = if undo.active_ab == 0 { "A/B: A" } else { "A/B: B" };
    if ui.button(ab).clicked() {
        undo.toggle_ab(gui);
    }
    if ui.add_enabled(!undo.states_equal(), egui::Button::new("Copy A>B")).on_hover_text("Copy the current setup to the other one").clicked() {
        undo.copy_to_other();
    }
    ui.add_space(12.0);
    let loaded = presets.ui(&mut ui, gui, params).loaded;
    if loaded {
        undo.touch();
    }
    loaded
}

/// Records undo steps: call once per frame after drawing the controls.
pub fn track_undo(ui: &Ui, undo: &mut History) {
    let (interacted, busy) = ui.input(|i| {
        (
            i.pointer.any_released() || i.smooth_scroll_delta != egui::Vec2::ZERO || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. })),
            i.pointer.any_down(),
        )
    });
    if interacted {
        undo.touch();
    }
    if !busy {
        undo.commit_if_changed();
    }
}
