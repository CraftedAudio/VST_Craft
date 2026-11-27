//! The real-time level display and the output / gain reduction meters.

use crate::shared::LevelFrame;
use egui::{pos2, vec2, Align2, Color32, FontId, Mesh, Painter, Rect, Stroke, Ui};
use craft_gui::meter::{self, Ballistics};
use craft_gui::theme::{self, with_alpha};
use std::collections::VecDeque;

const HISTORY_LEN: usize = 4096;
/// The part of the signal removed by de-essing.
const REDUCED: Color32 = Color32::from_rgb(0x9b, 0xe5, 0x8a);
/// The signal that remains where de-essing happens.
const RESULT: Color32 = Color32::from_rgb(0x2e, 0x9e, 0x5b);
const UNAFFECTED: Color32 = Color32::from_rgb(0x8a, 0x92, 0xa0);
/// Range of the gain reduction meter in dB.
pub const GR_RANGE: f32 = 24.0;

#[derive(Default)]
pub struct History {
    frames: VecDeque<LevelFrame>,
}

impl History {
    pub fn push(&mut self, f: LevelFrame) {
        if self.frames.len() == HISTORY_LEN {
            self.frames.pop_front();
        }
        self.frames.push_back(f);
    }

    pub fn is_quiet(&self) -> bool {
        self.frames.back().is_none_or(|f| f.input_db < -100.0)
    }
}

/// Half-height of a column for a level, on a dB scale from 0 down to `-range`.
fn amplitude(db: f32, range: f32) -> f32 {
    ((db + range) / range).clamp(0.0, 1.0)
}

/// Draws the scrolling waveform: unaffected audio dimmed, de-essed parts highlighted with the
/// removed part in light green and what remains in darker green.
pub fn draw_history(painter: &Painter, rect: Rect, history: &History, range_db: f32) {
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    let mid = rect.center().y;
    let half = rect.height() / 2.0 - 6.0;
    for db in [-6.0, -12.0, -24.0, -36.0, -48.0, -60.0] {
        if -db >= range_db {
            continue;
        }
        let a = amplitude(db, range_db) * half;
        for y in [mid - a, mid + a] {
            painter.hline(rect.x_range(), y, Stroke::new(1.0, theme::GRID));
        }
        painter.text(pos2(rect.left() + 4.0, mid - a), Align2::LEFT_BOTTOM, format!("{db:.0}"), FontId::proportional(9.0), theme::TEXT_DIM);
    }
    painter.hline(rect.x_range(), mid, Stroke::new(1.0, theme::GRID_STRONG));

    let width = rect.width().max(1.0) as usize;
    let mut mesh = Mesh::default();
    let mut quad = |x: f32, top: f32, bottom: f32, color: Color32| {
        if bottom - top < 0.05 {
            return;
        }
        let r = Rect::from_min_max(pos2(x, top), pos2(x + 1.0, bottom));
        mesh.add_colored_rect(r, color);
    };
    let count = history.frames.len().min(width);
    for (k, f) in history.frames.iter().skip(history.frames.len() - count).enumerate() {
        let x = rect.right() - (count - k) as f32;
        let a_in = amplitude(f.input_db, range_db) * half;
        if f.reduction_db > 0.2 {
            let a_out = amplitude(f.input_db - f.reduction_db, range_db) * half;
            quad(x, mid - a_out, mid + a_out, with_alpha(RESULT, 0.9));
            quad(x, mid - a_in, mid - a_out, with_alpha(REDUCED, 0.9));
            quad(x, mid + a_out, mid + a_in, with_alpha(REDUCED, 0.9));
        } else {
            quad(x, mid - a_in, mid + a_in, with_alpha(UNAFFECTED, 0.35));
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

pub struct Meters {
    pub output: [Ballistics; 2],
    pub reduction: Ballistics,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            output: Default::default(),
            reduction: Ballistics::resting_at(0.0),
        }
    }
}

impl Meters {
    pub fn is_idle(&self) -> bool {
        self.output.iter().all(Ballistics::is_idle) && self.reduction.level < 0.01
    }
}

/// Gain reduction and output meters with clickable peak readouts.
pub fn draw_meters(ui: &mut Ui, rect: Rect, meters: &mut Meters, channels: usize) {
    let painter = ui.painter_at(rect);
    let top = rect.top() + 18.0;
    let bottom = rect.bottom() - 16.0;
    let gr = Rect::from_min_max(pos2(rect.left() + 4.0, top), pos2(rect.left() + 20.0, bottom));
    meter::draw_gain_reduction(&painter, gr, GR_RANGE, &meters.reduction);
    if meter::readout(ui, Rect::from_min_size(pos2(gr.left() - 6.0, rect.top()), vec2(28.0, 16.0)), -meters.reduction.max, "gr_max") {
        meters.reduction.reset_max();
    }
    let out = Rect::from_min_max(pos2(gr.right() + 8.0, top), pos2(rect.right() - 24.0, bottom));
    let scale = meter::MeterScale { top_db: 0.0, range_db: 60.0 };
    meter::draw_level(&painter, out, scale, &meters.output[..channels], &[]);
    let max = meters.output[..channels].iter().fold(-150.0f32, |m, b| m.max(b.max));
    if meter::readout(ui, Rect::from_min_size(pos2(out.left(), rect.top()), vec2(out.width(), 16.0)), max, "out_max") {
        meters.output.iter_mut().for_each(Ballistics::reset_max);
    }
    // Clipping indicator: click the meter to reset
    if max > 0.0 {
        painter.rect_filled(Rect::from_min_size(out.min, vec2(out.width(), 3.0)), 0.0, theme::WARN);
    }
    if ui.interact(out, ui.scope_id().with("out_meter"), egui::Sense::click()).clicked() {
        meters.output.iter_mut().for_each(Ballistics::reset_max);
    }
    for db in [0.0, -12.0, -24.0, -36.0, -48.0] {
        painter.text(pos2(out.right() + 3.0, scale.y(out, db)), Align2::LEFT_CENTER, format!("{db:.0}"), FontId::proportional(9.0), theme::TEXT_DIM);
    }
    for (x, label) in [(gr.center().x, "GR"), (out.center().x, "OUT")] {
        painter.text(pos2(x, bottom + 8.0), Align2::CENTER_CENTER, label, FontId::proportional(9.5), theme::TEXT_DIM);
    }
}
