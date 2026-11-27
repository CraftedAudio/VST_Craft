//! Colors and egui style shared by the suite.

use egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x16, 0x18, 0x1d);
pub const PANEL: Color32 = Color32::from_rgb(0x22, 0x25, 0x2c);
pub const PANEL_HI: Color32 = Color32::from_rgb(0x2d, 0x31, 0x3a);
pub const DISPLAY_BG: Color32 = Color32::from_rgb(0x0f, 0x11, 0x15);
pub const GRID: Color32 = Color32::from_rgb(0x26, 0x2a, 0x32);
pub const GRID_STRONG: Color32 = Color32::from_rgb(0x36, 0x3b, 0x46);
pub const TEXT: Color32 = Color32::from_rgb(0xd8, 0xdc, 0xe4);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x82, 0x89, 0x96);
/// Main accent, used for the overall response curve.
pub const ACCENT: Color32 = Color32::from_rgb(0xf2, 0xb8, 0x3c);
pub const ACTIVE: Color32 = Color32::from_rgb(0x4f, 0xa3, 0xf7);
pub const WARN: Color32 = Color32::from_rgb(0xe8, 0x4a, 0x4a);
pub const OK: Color32 = Color32::from_rgb(0x5c, 0xc9, 0x7b);

/// Distinct hues for numbered items (EQ bands etc.).
pub fn item_color(index: usize) -> Color32 {
    const HUES: [Color32; 12] = [
        Color32::from_rgb(0xff, 0x6b, 0x6b),
        Color32::from_rgb(0xff, 0x9f, 0x43),
        Color32::from_rgb(0xfe, 0xd3, 0x30),
        Color32::from_rgb(0x9b, 0xe5, 0x5a),
        Color32::from_rgb(0x2e, 0xd5, 0x73),
        Color32::from_rgb(0x1d, 0xd1, 0xc1),
        Color32::from_rgb(0x48, 0xc6, 0xef),
        Color32::from_rgb(0x54, 0x8c, 0xff),
        Color32::from_rgb(0x8e, 0x7c, 0xff),
        Color32::from_rgb(0xc5, 0x6c, 0xf0),
        Color32::from_rgb(0xff, 0x6b, 0xc9),
        Color32::from_rgb(0xff, 0x8a, 0x9a),
    ];
    HUES[index % HUES.len()]
}

pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = DISPLAY_BG;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = with_alpha(ACTIVE, 0.6);
    visuals.window_stroke = Stroke::new(1.0, GRID_STRONG);
    visuals.window_corner_radius = CornerRadius::same(6);
    visuals.menu_corner_radius = CornerRadius::same(6);

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, GRID_STRONG);
    w.inactive.bg_fill = PANEL_HI;
    w.inactive.weak_bg_fill = PANEL_HI;
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_fill = Color32::from_rgb(0x3a, 0x3f, 0x4a);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x3a, 0x3f, 0x4a);
    w.active.bg_fill = Color32::from_rgb(0x45, 0x4b, 0x58);
    w.active.weak_bg_fill = Color32::from_rgb(0x45, 0x4b, 0x58);
    for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        v.corner_radius = CornerRadius::same(4);
    }

    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
    });
}
