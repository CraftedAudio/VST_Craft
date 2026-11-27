//! The module panels.

mod bass;
mod dynamics;
mod dyneq;
mod eq;
mod harmonics;
mod matcheq;
mod maximizer;
mod micro;
mod nodes;
mod restore;
mod retro;
mod sourceeq;
mod spectral;
mod width;

pub use dynamics::gr_trace;
pub use spectral::region as spectral_region;

use super::Ctx;
use crate::params::ModuleKind;
use egui::{Align2, FontId, Rect, Ui};
use nice_plug::prelude::*;
use nucleon_kit::theme;

/// Resets one parameter to its default.
pub fn reset_param<P: Param>(c: &Ctx, p: &P) {
    nucleon_kit::widgets::set(c.setter, p, p.default_plain_value());
}

pub fn show(ui: &mut Ui, rect: Rect, c: &mut Ctx, kind: ModuleKind) {
    match kind {
        ModuleKind::Empty => {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "No module selected: add one with + above, or open the Navigator", FontId::proportional(14.0), theme::TEXT_DIM);
        }
        ModuleKind::Equalizer1 | ModuleKind::Equalizer2 => eq::show(ui, rect, c, kind),
        ModuleKind::DynamicEq => dyneq::show(ui, rect, c),
        ModuleKind::Dynamics => dynamics::show(ui, rect, c),
        ModuleKind::Harmonics => harmonics::show(ui, rect, c),
        ModuleKind::StereoWidth => width::show(ui, rect, c),
        ModuleKind::Microdynamics => micro::show(ui, rect, c),
        ModuleKind::Maximizer => maximizer::show(ui, rect, c),
        ModuleKind::BassShaper => bass::show(ui, rect, c),
        ModuleKind::Clarifier => spectral::clarity(ui, rect, c),
        ModuleKind::LowContrast => spectral::low_contrast(ui, rect, c),
        ModuleKind::MixRebalance => spectral::rebalance(ui, rect, c),
        ModuleKind::ResonanceTamer => spectral::resonance(ui, rect, c),
        ModuleKind::TonalBalancer => spectral::tonal(ui, rect, c),
        ModuleKind::MatchEq => matcheq::show(ui, rect, c),
        ModuleKind::SourceEq => sourceeq::show(ui, rect, c),
        ModuleKind::PeakRestore => restore::show(ui, rect, c),
        ModuleKind::RetroCompressor => retro::compressor(ui, rect, c),
        ModuleKind::RetroEq => retro::eq(ui, rect, c),
        ModuleKind::RetroLimiter => retro::limiter(ui, rect, c),
        ModuleKind::RetroTape => retro::tape(ui, rect, c),
    }
}

/// Splits a content area into a display (top) and a control strip of `controls` height.
pub fn split(rect: Rect, controls: f32) -> (Rect, Rect) {
    let display = Rect::from_min_max(rect.min, egui::pos2(rect.max.x, (rect.max.y - controls - 6.0).max(rect.min.y + 60.0)));
    let strip = Rect::from_min_max(egui::pos2(rect.min.x, display.max.y + 6.0), rect.max);
    (display, strip)
}

/// A dim explanatory note that wraps within the strip's remaining width.
pub fn note(ui: &mut Ui, text: &str) {
    let size = egui::vec2(ui.available_width().max(160.0), ui.available_height());
    ui.allocate_ui(size, |ui| {
        ui.add(egui::Label::new(egui::RichText::new(text).size(11.0).color(theme::TEXT_DIM)).wrap());
    });
}

/// A child UI for a control strip, laid out left to right.
pub fn strip_ui(ui: &mut Ui, rect: Rect) -> Ui {
    ui.painter().rect_filled(rect, 6.0, theme::PANEL);
    ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(10.0, 8.0))).layout(egui::Layout::left_to_right(egui::Align::Min)))
}
