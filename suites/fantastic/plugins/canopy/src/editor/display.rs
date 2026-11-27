//! The real-time level display: input, output, gain reduction and loudness over time.

use crate::params::{DisplayMode, MeterScale};
use crate::shared::LevelFrame;
use egui::{pos2, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke};
use craft_gui::theme::{self, with_alpha};
use std::collections::VecDeque;

const INPUT_FILL: Color32 = Color32::from_rgb(0x5a, 0x6e, 0x86);
const OUTPUT_FILL: Color32 = Color32::from_rgb(0x2a, 0x4f, 0x8a);
const GAIN_LINE: Color32 = Color32::from_rgb(0xff, 0x4d, 0x4d);
const HISTORY_LEN: usize = 16_000;
const INFINITE_MAX: usize = 4096;

/// Level history kept by the editor.
pub struct History {
    frames: VecDeque<LevelFrame>,
    infinite: Vec<LevelFrame>,
    /// Frames merged into each `infinite` entry.
    infinite_span: usize,
    infinite_pending: Vec<LevelFrame>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            frames: VecDeque::with_capacity(HISTORY_LEN),
            infinite: Vec::with_capacity(INFINITE_MAX),
            infinite_span: 1,
            infinite_pending: Vec::new(),
        }
    }
}

fn merge(frames: &[LevelFrame]) -> LevelFrame {
    let mut m = LevelFrame::EMPTY;
    let mut loud = 0.0;
    for f in frames {
        m.input_db = m.input_db.max(f.input_db);
        m.output_db = m.output_db.max(f.output_db);
        m.gain_db = m.gain_db.min(f.gain_db);
        loud += f.loudness;
    }
    m.loudness = loud / frames.len().max(1) as f32;
    m
}

impl History {
    pub fn push(&mut self, f: LevelFrame) {
        if self.frames.len() == HISTORY_LEN {
            self.frames.pop_front();
        }
        self.frames.push_back(f);

        // Infinite mode keeps everything, halving the resolution whenever it fills up
        self.infinite_pending.push(f);
        if self.infinite_pending.len() >= self.infinite_span {
            let merged = merge(&self.infinite_pending);
            self.infinite.push(merged);
            self.infinite_pending.clear();
            if self.infinite.len() >= INFINITE_MAX {
                self.infinite = self.infinite.chunks(2).map(merge).collect();
                self.infinite_span *= 2;
            }
        }
    }

    pub fn clear_infinite(&mut self) {
        self.infinite.clear();
        self.infinite_pending.clear();
        self.infinite_span = 1;
    }

    fn columns(&self, mode: DisplayMode, width: usize) -> Vec<LevelFrame> {
        match mode {
            DisplayMode::Off => Vec::new(),
            DisplayMode::Fast => self.frames.iter().rev().take(width).rev().copied().collect(),
            DisplayMode::Slow => {
                let take = (width * 4).min(self.frames.len());
                let start = self.frames.len() - take;
                let recent: Vec<LevelFrame> = self.frames.iter().skip(start).copied().collect();
                recent.chunks(4).map(merge).collect()
            }
            DisplayMode::Infinite => {
                if self.infinite.len() <= width {
                    self.infinite.clone()
                } else {
                    let per = self.infinite.len().div_ceil(width);
                    self.infinite.chunks(per).map(merge).collect()
                }
            }
        }
    }
}

/// Maps dBFS to a y position for a meter scale.
pub fn level_y(scale: MeterScale, rect: Rect, db: f32) -> f32 {
    let t = (-db / scale.range_db()).clamp(0.0, 1.0);
    rect.top() + t * rect.height()
}

/// Scale labels (dBFS, or relative to the K reference).
pub fn scale_label(scale: MeterScale, db: f32) -> String {
    match scale.k_reference() {
        Some(k) => format!("{:+.0}", db - k),
        None => format!("{db:.0}"),
    }
}

pub fn scale_steps(scale: MeterScale) -> Vec<f32> {
    let step = match scale {
        MeterScale::Db16 => 2.0,
        MeterScale::Db32 | MeterScale::Loudness => 4.0,
        MeterScale::K12 | MeterScale::K14 | MeterScale::K20 => 4.0,
        MeterScale::Db48 => 6.0,
    };
    let mut v = Vec::new();
    let mut db = 0.0;
    while db >= -scale.range_db() + 0.01 {
        v.push(db);
        db -= step;
    }
    v
}

fn fill_under(painter: &Painter, points: &[Pos2], bottom: f32, color: Color32) {
    let mut mesh = Mesh::default();
    for (k, p) in points.iter().enumerate() {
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

pub fn draw(painter: &Painter, rect: Rect, history: &History, mode: DisplayMode, scale: MeterScale) {
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    for db in scale_steps(scale) {
        painter.hline(rect.x_range(), level_y(scale, rect, db), Stroke::new(1.0, theme::GRID));
    }
    draw_contents(painter, rect, history, mode, scale);
    for db in scale_steps(scale) {
        painter.text(
            pos2(rect.left() + 4.0, level_y(scale, rect, db) + 1.0),
            Align2::LEFT_TOP,
            scale_label(scale, db),
            FontId::proportional(9.5),
            theme::TEXT_DIM,
        );
    }
}

fn draw_contents(painter: &Painter, rect: Rect, history: &History, mode: DisplayMode, scale: MeterScale) {
    if mode == DisplayMode::Off {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Display off", FontId::proportional(12.0), theme::TEXT_DIM);
        return;
    }

    let width = rect.width().max(1.0) as usize;
    let cols = history.columns(mode, width);
    if cols.len() < 2 {
        return;
    }
    let step = if mode == DisplayMode::Infinite {
        rect.width() / (cols.len() - 1) as f32
    } else {
        1.0
    };
    let x = |k: usize| {
        if mode == DisplayMode::Infinite {
            rect.left() + k as f32 * step
        } else {
            rect.right() - (cols.len() - 1 - k) as f32
        }
    };
    let pts = |f: &dyn Fn(&LevelFrame) -> f32| -> Vec<Pos2> {
        cols.iter().enumerate().map(|(k, c)| pos2(x(k), f(c))).collect()
    };

    fill_under(painter, &pts(&|c| level_y(scale, rect, c.input_db)), rect.bottom(), with_alpha(INPUT_FILL, 0.6));
    let out = pts(&|c| level_y(scale, rect, c.output_db));
    fill_under(painter, &out, rect.bottom(), with_alpha(OUTPUT_FILL, 0.7));
    painter.add(Shape::line(out, Stroke::new(1.0, Color32::from_rgb(0x6f, 0x9c, 0xe8))));

    let loud: Vec<Pos2> = cols
        .iter()
        .enumerate()
        .filter(|(_, c)| c.loudness > -100.0)
        .map(|(k, c)| pos2(x(k), level_y(scale, rect, c.loudness)))
        .collect();
    if loud.len() > 1 {
        painter.add(Shape::line(loud, Stroke::new(1.0, with_alpha(Color32::WHITE, 0.7))));
    }

    // Gain reduction hangs from the top, on the same dB scale
    let gain = pts(&|c| rect.top() + (-c.gain_db / scale.range_db()).clamp(0.0, 1.0) * rect.height());
    painter.add(Shape::line(gain, Stroke::new(1.5, GAIN_LINE)));

    // Labels at the most significant gain reduction peaks
    let mut peaks: Vec<(usize, f32)> = Vec::new();
    for k in 1..cols.len() - 1 {
        let g = cols[k].gain_db;
        if g < -1.0 && g <= cols[k - 1].gain_db && g <= cols[k + 1].gain_db {
            peaks.push((k, g));
        }
    }
    peaks.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut shown: Vec<f32> = Vec::new();
    for (k, g) in peaks {
        let px = x(k);
        if shown.iter().any(|&s| (s - px).abs() < 70.0) {
            continue;
        }
        shown.push(px);
        let py = rect.top() + (-g / scale.range_db()).clamp(0.0, 1.0) * rect.height();
        painter.text(
            pos2(px, py + 4.0),
            Align2::CENTER_TOP,
            format!("{g:.1}"),
            FontId::proportional(10.0),
            theme::ACCENT,
        );
        if shown.len() >= 6 {
            break;
        }
    }
}
