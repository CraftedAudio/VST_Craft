//! The header: logo, Navigator/Modules tabs, Source Focus, presets, undo, snapshots, options.

use super::{Ctx, Overlay};
use crate::factory::NOT_IN_PRESETS;
use crate::params::SourceFocusParam;
use craft_gui::presets::PresetBrowser;
use egui::{pos2, vec2, Align, Align2, FontId, Layout, Rect, RichText, Stroke, Ui, UiBuilder};
use nucleon_kit::theme;
use nucleon_kit::widgets::{icon, segmented, toggle};

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx, presets: &mut PresetBrowser) {
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, theme::HEADER);
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, theme::GRID_STRONG));

    // Logo: an orbit around the name
    let logo = Rect::from_min_size(rect.min + vec2(14.0, 6.0), vec2(146.0, 34.0));
    let orbit_c = pos2(logo.left() + 14.0, logo.center().y);
    painter.circle_stroke(orbit_c, 11.0, Stroke::new(1.5, theme::with_alpha(theme::VIOLET, 0.8)));
    painter.circle_filled(orbit_c, 4.0, theme::ACCENT);
    painter.circle_filled(orbit_c + vec2(7.8, -7.8), 2.2, theme::VIOLET);
    painter.text(pos2(logo.left() + 32.0, logo.top() + 13.0), Align2::LEFT_CENTER, "EXOSPHERE", FontId::proportional(17.0), theme::TEXT);
    painter.text(pos2(logo.left() + 33.0, logo.top() + 28.0), Align2::LEFT_CENTER, "NUCLEON AUDIO", FontId::proportional(8.5), theme::TEXT_DIM);

    let mut row = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(logo.right() + 8.0, rect.top()), rect.max).shrink2(vec2(8.0, 8.0))).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut row;
    let nav = c.view.navigator;
    if toggle(ui, nav, "Navigator", theme::VIOLET).on_hover_text("The mastering navigator: analyze the track and build a chain toward a target").clicked() {
        c.update_view(|v| v.navigator = true);
    }
    if toggle(ui, !nav, "Modules", theme::ACCENT).clicked() {
        c.update_view(|v| v.navigator = false);
    }
    ui.add_space(10.0);
    ui.label(RichText::new("Focus").size(10.5).color(theme::TEXT_DIM));
    let all = [SourceFocusParam::FullMix, SourceFocusParam::Vocals, SourceFocusParam::Bass, SourceFocusParam::Drums];
    segmented(ui, c.setter, &c.params.source_focus, &all, theme::GOLD);
    ui.add_space(10.0);

    let response = presets.ui(ui, c.gui, c.params);
    if let Some(r) = response.overlay {
        c.ui.overlay_rects.push(r);
    }
    if response.loaded {
        c.history.touch();
        c.update_view(|v| v.selected = 0);
    }
    ui.add_space(6.0);
    if ui.add_enabled(c.history.can_undo(), egui::Button::new("Undo")).clicked() {
        c.history.undo(c.gui);
    }
    if ui.add_enabled(c.history.can_redo(), egui::Button::new("Redo")).clicked() {
        c.history.redo(c.gui);
    }
    ui.add_space(6.0);
    for (k, name) in ["A", "B", "C", "D"].iter().enumerate() {
        let active = c.ui.active_snapshot == k;
        let stored = c.ui.snapshots[k].is_some();
        let r = icon(ui, name, active, if stored || active { theme::VIOLET } else { theme::TEXT_FAINT }, 22.0).on_hover_text("Snapshots: the current settings are kept in the active letter; click another letter to switch to (or start) its settings");
        if r.clicked() && !active {
            switch_snapshot(c, k);
        }
    }

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if toggle(ui, c.ui.overlay == Overlay::Options, "Options", theme::ACCENT).clicked() {
            c.ui.overlay = if c.ui.overlay == Overlay::Options { Overlay::None } else { Overlay::Options };
        }
    });
}

fn capture(c: &Ctx) -> Vec<f32> {
    // SAFETY: the pointers come from the plugin's own parameters, which outlive the editor
    c.ptrs.iter().map(|(_, p)| unsafe { p.unmodulated_normalized_value() }).collect()
}

fn switch_snapshot(c: &mut Ctx, to: usize) {
    let now = capture(c);
    let from = c.ui.active_snapshot;
    c.ui.snapshots[from] = Some(now.clone());
    if let Some(target) = c.ui.snapshots[to].clone() {
        for ((id, p), (&want, &have)) in c.ptrs.iter().zip(target.iter().zip(&now)) {
            if NOT_IN_PRESETS.contains(&id.as_str()) || (want - have).abs() < 1e-7 {
                continue;
            }
            // SAFETY: see `capture`
            unsafe {
                c.gui.raw_begin_set_parameter(*p);
                c.gui.raw_set_parameter_normalized(*p, want);
                c.gui.raw_end_set_parameter(*p);
            }
        }
        c.history.touch();
    } else {
        c.ui.snapshots[to] = Some(now);
    }
    c.ui.active_snapshot = to;
}
