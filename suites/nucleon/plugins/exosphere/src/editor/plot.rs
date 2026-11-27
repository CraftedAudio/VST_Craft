//! Frequency/level displays: axes, grids, spectra and curves.

use super::analysis::Spectrum;
use egui::{pos2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};
use nucleon_kit::theme::{self, with_alpha};

pub const FMIN: f64 = 20.0;
pub const FMAX: f64 = 20_000.0;

/// A log-frequency, linear-dB plot area.
#[derive(Debug, Clone, Copy)]
pub struct Plot {
    pub rect: Rect,
    pub top: f32,
    pub bottom: f32,
}

impl Plot {
    pub fn new(rect: Rect, top: f32, bottom: f32) -> Self {
        Self { rect, top, bottom }
    }

    pub fn x(&self, f: f64) -> f32 {
        let t = ((f.max(1.0) / FMIN).ln() / (FMAX / FMIN).ln()) as f32;
        self.rect.left() + t * self.rect.width()
    }

    pub fn freq(&self, x: f32) -> f64 {
        let t = ((x - self.rect.left()) / self.rect.width()) as f64;
        FMIN * (FMAX / FMIN).powf(t.clamp(0.0, 1.0))
    }

    pub fn y(&self, db: f32) -> f32 {
        let t = (self.top - db) / (self.top - self.bottom);
        self.rect.top() + t * self.rect.height()
    }

    pub fn db(&self, y: f32) -> f32 {
        let t = (y - self.rect.top()) / self.rect.height();
        self.top - t * (self.top - self.bottom)
    }

    pub fn pos(&self, f: f64, db: f32) -> Pos2 {
        pos2(self.x(f), self.y(db))
    }
}

pub fn format_freq_short(f: f64) -> String {
    if f >= 1000.0 {
        let k = f / 1000.0;
        if (k - k.round()).abs() < 0.01 {
            format!("{}k", k.round())
        } else {
            format!("{k:.1}k")
        }
    } else {
        format!("{}", f.round())
    }
}

/// Background, frequency grid and labels, and dB lines every `db_step`.
pub fn grid(painter: &Painter, p: &Plot, db_step: f32, right_labels: bool) {
    painter.rect_filled(p.rect, 4.0, theme::DISPLAY_BG);
    for &f in &[30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 200.0, 300.0, 400.0, 500.0, 600.0, 700.0, 800.0, 900.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 9000.0] {
        painter.vline(p.x(f), p.rect.y_range(), Stroke::new(1.0, theme::GRID));
    }
    for &f in &[50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
        let x = p.x(f);
        painter.vline(x, p.rect.y_range(), Stroke::new(1.0, theme::GRID_STRONG));
        painter.text(pos2(x + 3.0, p.rect.bottom() - 3.0), Align2::LEFT_BOTTOM, format_freq_short(f), FontId::proportional(9.5), theme::TEXT_FAINT.gamma_multiply(1.5));
    }
    if db_step > 0.0 {
        let mut db = (p.top / db_step).floor() * db_step;
        while db > p.bottom {
            let y = p.y(db);
            let strong = db.abs() < 1e-3;
            painter.hline(p.rect.x_range(), y, Stroke::new(1.0, if strong { theme::GRID_STRONG } else { theme::GRID }));
            if right_labels {
                painter.text(pos2(p.rect.right() - 3.0, y - 1.0), Align2::RIGHT_BOTTOM, format!("{db:+.0}"), FontId::proportional(9.5), theme::TEXT_FAINT.gamma_multiply(1.5));
            }
            db -= db_step;
        }
    }
}

/// Draws a spectrum (its own dB scale `spec_top..spec_bottom`), tilted `tilt` dB/oct around
/// 1 kHz so pink noise reads flat at the usual 3 dB/oct.
#[allow(clippy::too_many_arguments)]
pub fn spectrum(painter: &Painter, p: &Plot, s: &Spectrum, data: &[f32], sr: f32, tilt: f32, spec_top: f32, spec_bottom: f32, color: Color32, fill: bool) {
    let rect = p.rect;
    let step = 2.0;
    let mut pts = Vec::with_capacity((rect.width() / step) as usize + 2);
    let mut x = rect.left();
    while x <= rect.right() {
        let f0 = p.freq(x);
        let f1 = p.freq(x + step);
        let db = s.level(data, f0, f1, sr) + tilt * ((f0 * f1).sqrt() / 1000.0).log2() as f32;
        let t = ((spec_top - db) / (spec_top - spec_bottom)).clamp(0.0, 1.0);
        pts.push(pos2(x, rect.top() + t * rect.height()));
        x += step;
    }
    if pts.len() < 2 {
        return;
    }
    if fill {
        let mut poly = pts.clone();
        poly.push(pos2(rect.right(), rect.bottom()));
        poly.push(pos2(rect.left(), rect.bottom()));
        // Fill as vertical strips (the shape isn't convex)
        for w in pts.windows(2) {
            painter.add(Shape::convex_polygon(vec![w[0], w[1], pos2(w[1].x, rect.bottom()), pos2(w[0].x, rect.bottom())], with_alpha(color, 0.18), Stroke::NONE));
        }
    }
    painter.add(Shape::line(pts, Stroke::new(1.2, color)));
}

/// Draws `f(freq) -> dB` across the plot.
pub fn curve(painter: &Painter, p: &Plot, f: impl Fn(f64) -> f32, color: Color32, width: f32) {
    let pts: Vec<Pos2> = (0..=(p.rect.width() / 2.0) as usize)
        .map(|i| {
            let x = p.rect.left() + i as f32 * 2.0;
            pos2(x, p.y(f(p.freq(x))).clamp(p.rect.top() - 2.0, p.rect.bottom() + 2.0))
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(width, color)));
}

/// Fills between a curve and 0 dB.
pub fn curve_fill(painter: &Painter, p: &Plot, f: impl Fn(f64) -> f32, color: Color32) {
    let zero = p.y(0.0);
    let mut prev: Option<Pos2> = None;
    for i in 0..=(p.rect.width() / 3.0) as usize {
        let x = p.rect.left() + i as f32 * 3.0;
        let y = p.y(f(p.freq(x))).clamp(p.rect.top(), p.rect.bottom());
        let pt = pos2(x, y);
        if let Some(a) = prev {
            painter.add(Shape::convex_polygon(vec![a, pt, pos2(pt.x, zero), pos2(a.x, zero)], color, Stroke::NONE));
        }
        prev = Some(pt);
    }
}

/// Draws a curve given on the 128 display points.
pub fn display_curve(painter: &Painter, p: &Plot, values: &[f32], color: Color32, width: f32) {
    let pts: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, &v)| p.pos(nucleon_dsp::spectral::display_freq(i) as f64, v).clamp(p.rect.min, p.rect.max))
        .collect();
    painter.add(Shape::line(pts, Stroke::new(width, color)));
}

/// A scrolling gain trace in a strip (`values` oldest first, dB, positive draws down).
pub fn trace(painter: &Painter, rect: Rect, values: impl Iterator<Item = f32>, count: usize, range: f32, color: Color32, from_top: bool) {
    if count < 2 {
        return;
    }
    let dx = rect.width() / (count - 1) as f32;
    let pts: Vec<Pos2> = values
        .enumerate()
        .map(|(i, v)| {
            let t = (v / range).clamp(0.0, 1.0);
            let y = if from_top { rect.top() + t * rect.height() } else { rect.bottom() - t * rect.height() };
            pos2(rect.left() + i as f32 * dx, y)
        })
        .collect();
    painter.add(Shape::line(pts, Stroke::new(1.5, color)));
}
