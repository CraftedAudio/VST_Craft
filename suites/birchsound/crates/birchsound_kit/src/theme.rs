//! The birchsound theme: light birch bark, dark forest green and a leaf-green accent, after the
//! brand's logo.

use egui::{self, Color32, CornerRadius, Stroke, Visuals};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Window background (birch bark).
pub const BG: Color32 = rgb(0xf2efe8);
pub const BG_LOW: Color32 = rgb(0xe9e5da);
pub const PANEL: Color32 = rgb(0xfbfaf6);
pub const PANEL_HI: Color32 = rgb(0xe8e5da);
pub const BORDER: Color32 = rgb(0xd2cebf);
/// Forest green: text, knobs and curves.
pub const TEXT: Color32 = rgb(0x24352c);
pub const MUTED: Color32 = rgb(0x5c6b61);
pub const FAINT: Color32 = rgb(0xa2aba2);
pub const TRACK: Color32 = rgb(0xd9d6c8);
pub const FOREST: Color32 = rgb(0x24352c);
pub const CREAM: Color32 = rgb(0xf2efe8);
/// Leaf green: fills. Too light for text on birch; use [`LEAF_TEXT`] there.
pub const LEAF: Color32 = rgb(0x80ae4e);
pub const LEAF_TEXT: Color32 = rgb(0x47711f);
/// Second channel (right or side), and warnings.
pub const BARK: Color32 = rgb(0xb4703a);
pub const WARN: Color32 = rgb(0xb5462f);

/// Node colors, by band number.
pub const NODES: [Color32; 8] =
    [rgb(0xc4553f), rgb(0xcf8a2e), rgb(0x9a9a2f), rgb(0x4f9a4a), rgb(0x2f9488), rgb(0x3b7fb3), rgb(0x6d63b5), rgb(0xa9528f)];

pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Linear blend from `a` (t = 0) to `b` (t = 1), for opaque colors.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, _] = a.to_array();
    let [br, bg, bb, _] = b.to_array();
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(ar, br), l(ag, bg), l(ab, bb))
}

/// Applies the theme to egui's own widgets (buttons, combo boxes, popups, text fields).
pub fn apply(ctx: &egui::Context) {
    let mut visuals = Visuals::light();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = PANEL;
    visuals.faint_bg_color = PANEL_HI;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = with_alpha(LEAF, 0.4);
    visuals.selection.stroke = Stroke::new(1.0, FOREST);
    visuals.hyperlink_color = LEAF_TEXT;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);
    let hover = mix(PANEL_HI, LEAF, 0.2);
    let press = mix(PANEL_HI, LEAF, 0.4);
    let w = &mut visuals.widgets;
    for (v, fill, stroke) in [
        (&mut w.noninteractive, PANEL, BORDER),
        (&mut w.inactive, PANEL_HI, BORDER),
        (&mut w.hovered, hover, LEAF),
        (&mut w.active, press, LEAF),
        (&mut w.open, press, LEAF),
    ] {
        v.bg_fill = fill;
        v.weak_bg_fill = fill;
        v.bg_stroke = Stroke::new(1.0, stroke);
        v.fg_stroke = Stroke::new(1.0, TEXT);
        v.corner_radius = CornerRadius::same(6);
    }
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
        style.spacing.interact_size.y = 20.0;
    });
}
