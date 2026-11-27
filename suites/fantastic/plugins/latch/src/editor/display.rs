//! The real-time level display (output over input on a 60 dB scale) with the transfer curve,
//! and the level meter.

use crate::engine::{model, static_gain, Mode};
use crate::shared::LevelFrame;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, Ui};
use craft_gui::meter::{self, Ballistics};
use craft_gui::theme::{self, with_alpha};
use std::collections::VecDeque;

pub const RANGE_DB: f32 = 60.0;
const INPUT: Color32 = Color32::from_rgb(0x24, 0x3e, 0x6e);
const OUTPUT: Color32 = Color32::from_rgb(0x6f, 0xb0, 0xff);
const HISTORY_LEN: usize = 4096;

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

/// What the transfer curve needs.
pub struct Curve {
    pub style: crate::params::Style,
    pub threshold: f32,
    pub ratio: f32,
    pub range: f32,
    pub knee: f32,
    pub detector_db: f32,
}

fn y(rect: Rect, db: f32) -> f32 {
    rect.top() + (-db / RANGE_DB).clamp(0.0, 1.0) * rect.height()
}

fn fill(painter: &Painter, pts: &[Pos2], bottom: f32, color: Color32) {
    let mut mesh = Mesh::default();
    for (k, p) in pts.iter().enumerate() {
        mesh.colored_vertex(*p, color);
        mesh.colored_vertex(pos2(p.x, bottom), color);
        if k > 0 {
            let i = (k * 2) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

pub fn draw(painter: &Painter, rect: Rect, history: &History, curve: &Curve, show_history: bool) {
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    for db in (0..=6).map(|k| -(k as f32) * 10.0) {
        let yy = y(rect, db);
        painter.hline(rect.x_range(), yy, Stroke::new(1.0, theme::GRID));
        painter.text(pos2(rect.left() + 4.0, yy + 1.0), Align2::LEFT_TOP, format!("{db:.0}"), FontId::proportional(9.5), theme::TEXT_DIM);
    }

    if show_history && history.frames.len() > 1 {
        let width = rect.width() as usize;
        let count = history.frames.len().min(width);
        let frames: Vec<&LevelFrame> = history.frames.iter().skip(history.frames.len() - count).collect();
        let x = |k: usize| rect.right() - (count - 1 - k) as f32;
        let input: Vec<Pos2> = frames.iter().enumerate().map(|(k, f)| pos2(x(k), y(rect, f.input_db))).collect();
        let output: Vec<Pos2> = frames.iter().enumerate().map(|(k, f)| pos2(x(k), y(rect, f.output_db))).collect();
        fill(painter, &input, rect.bottom(), with_alpha(INPUT, 0.9));
        fill(painter, &output, rect.bottom(), with_alpha(OUTPUT, 0.55));
        painter.add(Shape::line(output, Stroke::new(1.0, OUTPUT)));
    }

    // Threshold line across the display
    let ty = y(rect, curve.threshold);
    painter.add(Shape::dashed_line(&[pos2(rect.left(), ty), pos2(rect.right(), ty)], Stroke::new(1.0, with_alpha(theme::ACCENT, 0.7)), 6.0, 4.0));

    // Transfer curve in a square at the right
    let side = (rect.height() * 0.62).min(rect.width() * 0.4);
    let square = Rect::from_min_size(pos2(rect.right() - side - 8.0, rect.top() + 8.0), vec2(side, side));
    painter.rect_filled(square, 4.0, with_alpha(theme::BG, 0.65));
    painter.rect_stroke(square, 4.0, Stroke::new(1.0, theme::GRID_STRONG), egui::StrokeKind::Inside);
    let m = model(curve.style);
    let sx = |db: f32| square.left() + (1.0 + db / RANGE_DB).clamp(0.0, 1.0) * square.width();
    let sy = |db: f32| square.top() + (-db / RANGE_DB).clamp(0.0, 1.0) * square.height();
    let knee = curve.knee + m.knee_add;
    let out_of = |i: f32| i + static_gain(m.mode, i, curve.threshold, curve.ratio, knee, curve.range);
    let pts: Vec<Pos2> = (0..=120).map(|k| -RANGE_DB + k as f32 * 0.5).map(|i| pos2(sx(i), sy(out_of(i)))).collect();
    painter.add(Shape::dashed_line(&[pos2(sx(-RANGE_DB), sy(-RANGE_DB)), pos2(sx(0.0), sy(0.0))], Stroke::new(1.0, theme::GRID_STRONG), 3.0, 3.0));
    for (a, b) in [(pos2(sx(curve.threshold), square.top()), pos2(sx(curve.threshold), square.bottom())), (pos2(square.left(), sy(curve.threshold)), pos2(square.right(), sy(curve.threshold)))] {
        painter.add(Shape::dashed_line(&[a, b], Stroke::new(1.0, with_alpha(theme::ACCENT, 0.5)), 4.0, 3.0));
    }
    painter.add(Shape::line(pts, Stroke::new(2.0, theme::ACCENT)));
    if curve.detector_db > -RANGE_DB {
        let d = curve.detector_db.min(0.0);
        painter.circle_filled(pos2(sx(d), sy(out_of(d))), 4.0, theme::TEXT);
    }
    let label = match m.mode {
        Mode::Down => "Expansion",
        Mode::Up => "Upward",
        Mode::Duck => "Ducking (side chain in)",
    };
    painter.text(square.left_top() + vec2(5.0, 4.0), Align2::LEFT_TOP, label, FontId::proportional(9.5), theme::TEXT_DIM);
}

pub struct Meters {
    pub input: Ballistics,
    pub output: Ballistics,
    pub gain: Ballistics,
    pub clipped: bool,
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            input: Ballistics::default(),
            output: Ballistics::default(),
            gain: Ballistics::resting_at(0.0),
            clipped: false,
        }
    }
}

impl Meters {
    pub fn is_idle(&self) -> bool {
        self.input.is_idle() && self.output.is_idle() && self.gain.level < 0.01
    }
}

/// Input and output meter with the peak readout and clip indicator.
pub fn draw_meter(ui: &mut Ui, rect: Rect, m: &mut Meters) {
    let painter = ui.painter_at(rect);
    let bars = Rect::from_min_max(pos2(rect.left() + 2.0, rect.top() + 18.0), pos2(rect.right() - 2.0, rect.bottom()));
    let scale = meter::MeterScale { top_db: 0.0, range_db: RANGE_DB };
    painter.rect_filled(bars, 2.0, theme::DISPLAY_BG);
    let w = (bars.width() - 2.0) / 2.0;
    for (k, (b, color)) in [(&m.input, INPUT), (&m.output, OUTPUT)].into_iter().enumerate() {
        let col = Rect::from_min_size(pos2(bars.left() + k as f32 * (w + 2.0), bars.top()), vec2(w, bars.height()));
        let top = scale.y(col, b.level);
        painter.rect_filled(Rect::from_min_max(pos2(col.left(), top), col.max), 1.0, color);
        painter.hline(col.x_range(), scale.y(col, b.hold), Stroke::new(1.5, theme::TEXT));
    }
    if m.clipped {
        painter.rect_filled(Rect::from_min_size(bars.min, vec2(bars.width(), 3.0)), CornerRadius::ZERO, theme::WARN);
    }
    let readout = Rect::from_min_size(rect.min, vec2(rect.width(), 16.0));
    let reset = meter::readout(ui, readout, m.output.max, "out_max")
        || ui.interact(bars, ui.scope_id().with("meter_area"), egui::Sense::click()).clicked();
    if reset {
        m.output.reset_max();
        m.clipped = false;
    }
}
