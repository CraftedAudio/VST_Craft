//! The Audio Crew look: the navy of the logo's card, cream text, and the logo's coral, gold and
//! teal, extended into a set of accents so every effect in a plugin can have a color of its own.

use egui::{self, Color32, CornerRadius, Stroke, Visuals};

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The brand colors, sampled from the logo files.
pub mod brand {
    use super::rgb;
    use egui::Color32;
    pub const NAVY: Color32 = rgb(0x161a2e);
    pub const CARD: Color32 = rgb(0x262b45);
    pub const CREAM: Color32 = rgb(0xf4f1ea);
    pub const CORAL: Color32 = rgb(0xff6b57);
    pub const GOLD: Color32 = rgb(0xffc145);
    pub const TEAL: Color32 = rgb(0x2ec4b6);
}

/// Accents around the color wheel, starting from the logo's three, for things that need telling
/// apart (effects, bands).
pub mod accents {
    use super::rgb;
    use egui::Color32;
    pub const PINK: Color32 = rgb(0xff7ab6);
    pub const CORAL: Color32 = rgb(0xff6b57);
    pub const ORANGE: Color32 = rgb(0xff9a3c);
    pub const GOLD: Color32 = rgb(0xffc145);
    pub const SAND: Color32 = rgb(0xe4d6aa);
    pub const LIME: Color32 = rgb(0xa3e06a);
    pub const MINT: Color32 = rgb(0x5ee6a8);
    pub const TEAL: Color32 = rgb(0x2ec4b6);
    pub const SKY: Color32 = rgb(0x4fb3ff);
    pub const PERIWINKLE: Color32 = rgb(0x7c8cff);
    pub const VIOLET: Color32 = rgb(0xb48cff);
    pub const ORCHID: Color32 = rgb(0xe58cff);
    pub const CREAM: Color32 = rgb(0xf4f1ea);
    pub const SLATE: Color32 = rgb(0x9aa3c4);
}

/// Every color an editor draws with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Window background, top and bottom of its gradient.
    pub bg: Color32,
    pub bg_low: Color32,
    pub panel: Color32,
    pub panel_hi: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// Knob tracks and display backgrounds.
    pub track: Color32,
    pub display: Color32,
    pub grid: Color32,
    pub accent: Color32,
    pub warn: Color32,
}

impl Default for Palette {
    fn default() -> Self {
        Self::navy()
    }
}

impl Palette {
    /// The dark navy theme of the logo.
    pub fn navy() -> Self {
        Self {
            bg: rgb(0x1a1f36),
            bg_low: rgb(0x121527),
            panel: rgb(0x20253f),
            panel_hi: rgb(0x2a3050),
            border: rgb(0x343b60),
            text: brand::CREAM,
            muted: rgb(0xa9aec8),
            faint: rgb(0x666d90),
            track: rgb(0x30365a),
            display: rgb(0x10132a),
            grid: rgb(0x262c4c),
            accent: brand::TEAL,
            warn: brand::CORAL,
        }
    }

    /// Text drawn on top of an accent-filled area.
    pub fn on_accent(&self) -> Color32 {
        self.bg_low
    }
}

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

/// Applies a palette to egui's own widgets (buttons, combo boxes, popups, text fields).
pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.panel;
    visuals.extreme_bg_color = p.display;
    visuals.faint_bg_color = p.panel_hi;
    visuals.override_text_color = Some(p.text);
    visuals.selection.bg_fill = with_alpha(p.accent, 0.35);
    visuals.selection.stroke = Stroke::new(1.0, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.window_stroke = Stroke::new(1.0, p.border);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);

    let hover = mix(p.panel_hi, p.accent, 0.12);
    let press = mix(p.panel_hi, p.accent, 0.22);
    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.bg_fill = p.panel_hi;
    w.inactive.weak_bg_fill = p.panel_hi;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.hovered.bg_fill = hover;
    w.hovered.weak_bg_fill = hover;
    w.hovered.bg_stroke = Stroke::new(1.0, with_alpha(p.accent, 0.6));
    w.hovered.fg_stroke = Stroke::new(1.0, p.text);
    w.active.bg_fill = press;
    w.active.weak_bg_fill = press;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text);
    w.open.bg_fill = press;
    w.open.weak_bg_fill = press;
    w.open.fg_stroke = Stroke::new(1.0, p.text);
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
