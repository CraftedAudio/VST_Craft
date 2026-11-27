//! Colors and egui style of the Nucleon Audio suite: a deep blue-black with an ion-cyan accent
//! and a violet secondary.

use egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x0d, 0x10, 0x17);
pub const HEADER: Color32 = Color32::from_rgb(0x12, 0x16, 0x20);
pub const PANEL: Color32 = Color32::from_rgb(0x18, 0x1d, 0x29);
pub const PANEL_HI: Color32 = Color32::from_rgb(0x22, 0x29, 0x38);
pub const PANEL_LO: Color32 = Color32::from_rgb(0x14, 0x18, 0x22);
pub const DISPLAY_BG: Color32 = Color32::from_rgb(0x09, 0x0b, 0x11);
pub const GRID: Color32 = Color32::from_rgb(0x1b, 0x21, 0x2e);
pub const GRID_STRONG: Color32 = Color32::from_rgb(0x2a, 0x33, 0x45);
pub const TEXT: Color32 = Color32::from_rgb(0xdc, 0xe3, 0xf0);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x7d, 0x88, 0x9e);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x4c, 0x55, 0x68);
/// The main accent: active controls, curves.
pub const ACCENT: Color32 = Color32::from_rgb(0x38, 0xd6, 0xe8);
/// The secondary accent: selections, the assistant.
pub const VIOLET: Color32 = Color32::from_rgb(0x9b, 0x7b, 0xff);
pub const GOLD: Color32 = Color32::from_rgb(0xe8, 0xb9, 0x4a);
pub const WARN: Color32 = Color32::from_rgb(0xf0, 0x55, 0x5a);
pub const OK: Color32 = Color32::from_rgb(0x4c, 0xd4, 0x8a);
pub const SOLO: Color32 = Color32::from_rgb(0xf0, 0xc0, 0x3c);

/// Band colors of the multiband modules and EQ nodes.
pub fn band_color(index: usize) -> Color32 {
    const HUES: [Color32; 8] = [
        Color32::from_rgb(0xff, 0x8a, 0x4c),
        Color32::from_rgb(0xf5, 0xd0, 0x42),
        Color32::from_rgb(0x5c, 0xe0, 0x8a),
        Color32::from_rgb(0x4c, 0xb8, 0xff),
        Color32::from_rgb(0xb0, 0x7c, 0xff),
        Color32::from_rgb(0xff, 0x6b, 0xb8),
        Color32::from_rgb(0x3c, 0xe0, 0xd0),
        Color32::from_rgb(0xff, 0x6b, 0x6b),
    ];
    HUES[index % HUES.len()]
}

pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Linear blend from `a` (t = 0) to `b` (t = 1).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_array();
    let [br, bg, bb, ba] = b.to_array();
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(ar, br), l(ag, bg), l(ab, bb), l(aa, ba))
}

pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = DISPLAY_BG;
    visuals.faint_bg_color = PANEL_LO;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = with_alpha(ACCENT, 0.45);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.window_stroke = Stroke::new(1.0, GRID_STRONG);
    visuals.window_corner_radius = CornerRadius::same(6);
    visuals.menu_corner_radius = CornerRadius::same(6);

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, GRID_STRONG);
    w.inactive.bg_fill = PANEL_HI;
    w.inactive.weak_bg_fill = PANEL_HI;
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_fill = Color32::from_rgb(0x2c, 0x35, 0x48);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x2c, 0x35, 0x48);
    w.hovered.bg_stroke = Stroke::new(1.0, with_alpha(ACCENT, 0.5));
    w.active.bg_fill = Color32::from_rgb(0x34, 0x3e, 0x54);
    w.active.weak_bg_fill = Color32::from_rgb(0x34, 0x3e, 0x54);
    for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        v.corner_radius = CornerRadius::same(4);
    }

    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
        style.spacing.interact_size.y = 20.0;
    });
}
