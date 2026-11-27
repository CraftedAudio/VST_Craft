//! The scrolling level display and the knee (transfer curve) display.

use crate::dynamics::{model, static_gain, Curve, Settings};
use crate::params::TaperParams;
use crate::shared::LevelFrame;
use egui::{pos2, Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke};
use craft_gui::meter::MeterScale;
use craft_gui::theme::{self, with_alpha};
use std::collections::VecDeque;

const INPUT_FILL: Color32 = Color32::from_rgb(0x3a, 0x3e, 0x48);
const OUTPUT_FILL: Color32 = Color32::from_rgb(0x8a, 0x90, 0x9c);
const GAIN_LINE: Color32 = Color32::from_rgb(0xff, 0x4d, 0x4d);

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

fn grid(painter: &Painter, rect: Rect, scale: MeterScale, labels: bool) {
    let step = if scale.range_db <= 12.0 {
        3.0
    } else if scale.range_db <= 30.0 {
        6.0
    } else {
        12.0
    };
    let mut db = scale.top_db;
    while db >= scale.top_db - scale.range_db - 0.01 {
        let y = scale.y(rect, db);
        painter.hline(rect.x_range(), y, Stroke::new(1.0, theme::GRID));
        if labels {
            painter.text(
                pos2(rect.left() + 4.0, y + 1.0),
                Align2::LEFT_TOP,
                format!("{db:.0}"),
                FontId::proportional(9.5),
                theme::TEXT_DIM,
            );
        }
        db -= step;
    }
}

/// Draws the history of input level, output level and gain change, newest on the right.
pub fn level_display(painter: &Painter, rect: Rect, scale: MeterScale, history: &VecDeque<LevelFrame>) {
    painter.rect_filled(rect, 4.0, theme::DISPLAY_BG);
    grid(painter, rect, scale, true);
    let columns = rect.width().max(1.0) as usize;
    let frames: Vec<&LevelFrame> = history.iter().rev().take(columns).collect();
    if frames.len() < 2 {
        return;
    }
    let x = |k: usize| rect.right() - k as f32;
    let inputs: Vec<Pos2> = frames
        .iter()
        .enumerate()
        .map(|(k, f)| pos2(x(k), scale.y(rect, f.input_db)))
        .collect();
    let outputs: Vec<Pos2> = frames
        .iter()
        .enumerate()
        .map(|(k, f)| pos2(x(k), scale.y(rect, f.output_db)))
        .collect();
    fill_under(painter, &inputs, rect.bottom(), INPUT_FILL);
    fill_under(painter, &outputs, rect.bottom(), with_alpha(OUTPUT_FILL, 0.55));
    painter.add(Shape::line(outputs, Stroke::new(1.0, theme::TEXT)));

    // Gain change hangs from the top: downward compression moves the line down
    let gains: Vec<Pos2> = frames
        .iter()
        .enumerate()
        .map(|(k, f)| {
            let t = (f.gain_db.abs() / scale.range_db).clamp(0.0, 1.0);
            pos2(x(k), rect.top() + t * rect.height())
        })
        .collect();
    let color = if frames.iter().any(|f| f.gain_db > 0.01) {
        theme::OK
    } else {
        GAIN_LINE
    };
    painter.add(Shape::line(gains, Stroke::new(1.5, color)));
}

/// The static transfer curve for the current settings.
pub fn settings_for_display(params: &TaperParams, threshold_shift: f32) -> Settings {
    Settings {
        threshold: params.threshold.value()
            + if params.auto_threshold.value() {
                threshold_shift
            } else {
                0.0
            },
        ratio: params.ratio.value(),
        knee: params.knee.value(),
        range: params.range.value(),
        attack_ms: params.attack.value(),
        release_ms: params.release.value(),
        hold_ms: params.hold.value(),
        auto_release: params.auto_release.value(),
    }
}

/// Input level on the horizontal axis, output level on the vertical axis.
pub fn knee_display(
    painter: &Painter,
    rect: Rect,
    scale: MeterScale,
    params: &TaperParams,
    threshold_shift: f32,
    input_db: f32,
) {
    painter.rect_filled(rect, 4.0, with_alpha(theme::BG, 0.92));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, theme::GRID_STRONG), egui::StrokeKind::Inside);
    let lo = scale.top_db - scale.range_db;
    let xmap = |db: f32| rect.left() + (db - lo) / scale.range_db * rect.width();
    let ymap = |db: f32| scale.y(rect, db);

    // Unity line
    painter.add(Shape::dashed_line(
        &[pos2(xmap(lo), ymap(lo)), pos2(xmap(scale.top_db), ymap(scale.top_db))],
        Stroke::new(1.0, theme::GRID_STRONG),
        4.0,
        4.0,
    ));

    let m = model(params.style.value());
    let s = settings_for_display(params, threshold_shift);
    let band = if m.curve == Curve::Ttm { 1 } else { 0 };
    let steps = 120;
    let points: Vec<(f32, Pos2)> = (0..=steps)
        .map(|i| {
            let x = lo + scale.range_db * i as f32 / steps as f32;
            let y = x + static_gain(&m, &s, x, band);
            (x, pos2(xmap(x), ymap(y)))
        })
        .collect();
    let active = input_db > lo;
    let (below, above): (Vec<&(f32, Pos2)>, Vec<&(f32, Pos2)>) =
        points.iter().partition(|(x, _)| active && *x <= input_db);
    if below.len() > 1 {
        painter.add(Shape::line(below.iter().map(|p| p.1).collect(), Stroke::new(2.0, theme::OK)));
    }
    let rest: Vec<Pos2> = if let Some(last) = below.last() {
        std::iter::once(last.1).chain(above.iter().map(|p| p.1)).collect()
    } else {
        above.iter().map(|p| p.1).collect()
    };
    if rest.len() > 1 {
        painter.add(Shape::line(rest, Stroke::new(2.0, theme::TEXT)));
    }
    if active {
        let y = input_db + static_gain(&m, &s, input_db, band);
        painter.circle_filled(pos2(xmap(input_db.min(scale.top_db)), ymap(y)), 4.0, theme::OK);
    }

    // Threshold marker
    let tx = xmap(s.threshold);
    if tx > rect.left() && tx < rect.right() {
        painter.vline(tx, rect.y_range(), Stroke::new(1.0, with_alpha(theme::ACCENT, 0.5)));
    }
    painter.text(
        rect.left_top() + egui::vec2(6.0, 4.0),
        Align2::LEFT_TOP,
        "KNEE",
        FontId::proportional(9.5),
        theme::TEXT_DIM,
    );
}
