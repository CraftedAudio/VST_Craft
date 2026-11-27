//! Product lines within the Breakers Audio suite.
//!
//! Each plugin belongs to one series and shows its badge at the top of the faceplate. Add new
//! series here as the suite grows.

use crate::panel::Panel;
use egui::{Align2, Color32, Painter, Stroke};

/// A product line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Series {
    /// Display name, e.g. "Core Series".
    pub name: &'static str,
    /// The text printed on faceplates.
    pub badge: &'static str,
}

/// The core studio tools: delay, reverb and other everyday processors.
pub const CORE: Series = Series { name: "Core Series", badge: "BREAKERS CORE SERIES" };

/// Models of classic studio hardware (opto and FET compressors, ...).
pub const CLASSICS: Series = Series { name: "Classics Series", badge: "BREAKERS CLASSICS SERIES" };

/// Tube-era gear: tape, variable-mu limiting, passive equalization.
pub const VINTAGE: Series = Series { name: "Vintage Series", badge: "BREAKERS VINTAGE SERIES" };

/// Smooth, modern-classic channel processing: vocal dynamics and the channel strip.
pub const FLORENCE: Series = Series { name: "Florence Series", badge: "BREAKERS FLORENCE SERIES" };

/// Engineer-style tools for mixing sessions; each plugin has its own look.
pub const SESSION: Series = Series { name: "Session Series", badge: "BREAKERS SESSION SERIES" };

/// Small character boxes from a boutique workshop: tube saturation, drive and the like.
pub const GUILD: Series = Series { name: "Guild Series", badge: "BREAKERS GUILD SERIES" };

impl Panel {
    /// Prints a series badge centered on a design-space point, with short rules either side.
    pub fn series_badge(&self, painter: &Painter, x: f32, y: f32, series: &Series, size: f32, color: Color32) {
        let galley = painter.layout_no_wrap(series.badge.to_owned(), self.font(size), color);
        let center = self.pos(x, y);
        let half = galley.size().x / 2.0;
        painter.text(center, Align2::CENTER_CENTER, series.badge, self.font(size), color);
        let gap = self.len(6.0);
        let rule = self.len(28.0);
        let stroke = Stroke::new(self.len(1.0), color.gamma_multiply(0.7));
        painter.line_segment([center - egui::vec2(half + gap + rule, 0.0), center - egui::vec2(half + gap, 0.0)], stroke);
        painter.line_segment([center + egui::vec2(half + gap, 0.0), center + egui::vec2(half + gap + rule, 0.0)], stroke);
    }
}
