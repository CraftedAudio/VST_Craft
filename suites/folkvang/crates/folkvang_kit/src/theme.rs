//! Folkvang Audio themes. Unlike the other suites, colors are chosen at run time: a plugin can
//! follow its era setting (warm ember for the 1970s, neon for the 1980s, cool slate for now) or
//! use a plain light or dark theme, with the era still tinting the accent.

use egui::{self, Color32, CornerRadius, Stroke, Visuals};

/// The era a palette is tinted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Era {
    Seventies,
    Eighties,
    Now,
}

/// Which palette family to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    /// Background and accents follow the era.
    #[default]
    Era,
    Light,
    Dark,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Era, ThemeChoice::Light, ThemeChoice::Dark];

    pub fn name(self) -> &'static str {
        match self {
            ThemeChoice::Era => "Era",
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ThemeChoice::Era => "era",
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "light" => ThemeChoice::Light,
            "dark" => ThemeChoice::Dark,
            _ => ThemeChoice::Era,
        }
    }
}

/// Every color an editor draws with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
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
    pub accent: Color32,
    /// Accent of each control group, left to right.
    pub groups: [Color32; 6],
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Palette {
    pub fn new(choice: ThemeChoice, era: Era) -> Self {
        match choice {
            ThemeChoice::Era => Self::era(era),
            ThemeChoice::Light => Self::light(era),
            ThemeChoice::Dark => Self::dark(era),
        }
    }

    fn era(era: Era) -> Self {
        match era {
            // Ember: walnut and glowing coals
            Era::Seventies => Self {
                dark: true,
                bg: rgb(0x24140e),
                bg_low: rgb(0x170c08),
                panel: rgb(0x2c1a12),
                panel_hi: rgb(0x3d2519),
                border: rgb(0x55331f),
                text: rgb(0xf7e8d4),
                muted: rgb(0xc9a88a),
                faint: rgb(0x80634f),
                track: rgb(0x3f271b),
                display: rgb(0x140a06),
                accent: rgb(0xf2a93b),
                groups: [rgb(0xf2c14e), rgb(0xf2a93b), rgb(0xec8a35), rgb(0xe36b32), rgb(0xd64f30), rgb(0xc23d2e)],
            },
            // Neon: night drive under pink and teal signs
            Era::Eighties => Self {
                dark: true,
                bg: rgb(0x16112b),
                bg_low: rgb(0x0c0a1a),
                panel: rgb(0x1d1738),
                panel_hi: rgb(0x2b2352),
                border: rgb(0x3d3270),
                text: rgb(0xf1ecff),
                muted: rgb(0xaea3d6),
                faint: rgb(0x6c6394),
                track: rgb(0x2c2550),
                display: rgb(0x0b0919),
                accent: rgb(0xf472b6),
                groups: [rgb(0xf472b6), rgb(0xe879f9), rgb(0xc084fc), rgb(0x9f8cfb), rgb(0x60a5fa), rgb(0x2dd4bf)],
            },
            // Slate: calm and cool
            Era::Now => Self {
                dark: true,
                bg: rgb(0x1a1d23),
                bg_low: rgb(0x121418),
                panel: rgb(0x1f232a),
                panel_hi: rgb(0x2b3038),
                border: rgb(0x2f343d),
                text: rgb(0xe8e6e1),
                muted: rgb(0x9aa0a8),
                faint: rgb(0x5f656e),
                track: rgb(0x2b3038),
                display: rgb(0x111317),
                accent: rgb(0x38bdf8),
                groups: [rgb(0x7dd3fc), rgb(0x38bdf8), rgb(0x22c4e8), rgb(0x22d3ee), rgb(0x2dd4bf), rgb(0x5eead4)],
            },
        }
    }

    fn light(era: Era) -> Self {
        let accent = match era {
            Era::Seventies => rgb(0xc2410c),
            Era::Eighties => rgb(0x9333ea),
            Era::Now => rgb(0x0369a1),
        };
        Self {
            dark: false,
            bg: rgb(0xf4f1ea),
            bg_low: rgb(0xebe6db),
            panel: rgb(0xffffff),
            panel_hi: rgb(0xf3efe6),
            border: rgb(0xd9d4c7),
            text: rgb(0x1f2328),
            muted: rgb(0x6b6f76),
            faint: rgb(0xa3a6ab),
            track: rgb(0xe7e2d6),
            display: rgb(0xf8f6f1),
            accent,
            groups: [accent; 6],
        }
    }

    fn dark(era: Era) -> Self {
        let accent = match era {
            Era::Seventies => rgb(0xf59e0b),
            Era::Eighties => rgb(0xc084fc),
            Era::Now => rgb(0x38bdf8),
        };
        Self {
            dark: true,
            bg: rgb(0x16181d),
            bg_low: rgb(0x111317),
            panel: rgb(0x1f232a),
            panel_hi: rgb(0x2b3038),
            border: rgb(0x2f343d),
            text: rgb(0xe8e6e1),
            muted: rgb(0x9aa0a8),
            faint: rgb(0x5f656e),
            track: rgb(0x2b3038),
            display: rgb(0x111317),
            accent,
            groups: [accent; 6],
        }
    }

    /// Text drawn on top of an accent-filled area.
    pub fn on_accent(&self) -> Color32 {
        if self.dark {
            self.bg_low
        } else {
            Color32::WHITE
        }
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
    let mut visuals = if p.dark { Visuals::dark() } else { Visuals::light() };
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
