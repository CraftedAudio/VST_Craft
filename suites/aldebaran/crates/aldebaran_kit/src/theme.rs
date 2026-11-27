//! Colors and egui style of the Aldebaran Audio suite: the brand's deep navy night sky with the
//! star's orange as the accent, a pale gold for highlights and a cool blue for the voice's input.

use egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const BG: Color32 = Color32::from_rgb(0x0e, 0x12, 0x30);
pub const HEADER: Color32 = Color32::from_rgb(0x12, 0x16, 0x38);
pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x1b, 0x40);
pub const PANEL_HI: Color32 = Color32::from_rgb(0x23, 0x29, 0x55);
pub const PANEL_LO: Color32 = Color32::from_rgb(0x11, 0x15, 0x33);
pub const DISPLAY_BG: Color32 = Color32::from_rgb(0x09, 0x0b, 0x1f);
pub const GRID: Color32 = Color32::from_rgb(0x1f, 0x25, 0x4c);
pub const GRID_STRONG: Color32 = Color32::from_rgb(0x30, 0x37, 0x66);
pub const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf3, 0xfa);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x92, 0x94, 0xa8);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x58, 0x5c, 0x7e);
/// The main accent: the star's orange (active controls, the corrected voice).
pub const ACCENT: Color32 = Color32::from_rgb(0xf2, 0x66, 0x2a);
/// Pale gold: the correction zone, highlights.
pub const GOLD: Color32 = Color32::from_rgb(0xf2, 0xc9, 0x6b);
/// Cool blue: what comes in (the detected pitch).
pub const INPUT: Color32 = Color32::from_rgb(0x6c, 0xb4, 0xf0);
/// Notes left uncorrected.
pub const BYPASS: Color32 = Color32::from_rgb(0xd9, 0x5c, 0xa0);
pub const WARN: Color32 = Color32::from_rgb(0xf0, 0x55, 0x5a);
pub const OK: Color32 = Color32::from_rgb(0x7c, 0xd4, 0x8a);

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
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, GRID_STRONG);
    w.inactive.bg_fill = PANEL_HI;
    w.inactive.weak_bg_fill = PANEL_HI;
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_fill = Color32::from_rgb(0x2a, 0x31, 0x62);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x2a, 0x31, 0x62);
    w.hovered.bg_stroke = Stroke::new(1.0, with_alpha(ACCENT, 0.5));
    w.active.bg_fill = Color32::from_rgb(0x34, 0x3c, 0x72);
    w.active.weak_bg_fill = Color32::from_rgb(0x34, 0x3c, 0x72);
    for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        v.corner_radius = CornerRadius::same(6);
    }

    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
        style.spacing.interact_size.y = 20.0;
    });
}
