//! Mapping between screen positions and frequency/gain.

use egui::{Pos2, Rect};

#[derive(Clone, Copy)]
pub struct Coords {
    /// The plotting area (excludes the frequency scale strip).
    pub rect: Rect,
    pub fmin: f64,
    pub fmax: f64,
    /// EQ scale: +range at the top, -range at the bottom.
    pub db_range: f32,
    /// Analyzer scale: 0 dB at the top, -range at the bottom.
    pub spec_range: f32,
}

const PAD: f32 = 14.0;

impl Coords {
    pub fn x(&self, freq: f64) -> f32 {
        let fmin = self.fmin.max(1e-6);
        let fmax = self.fmax.max(fmin * 1.0001);
        let t = (freq.max(1e-6) / fmin).ln() / (fmax / fmin).ln();
        self.rect.left() + t as f32 * self.rect.width()
    }

    pub fn freq(&self, x: f32) -> f64 {
        let fmin = self.fmin.max(1e-6);
        let fmax = self.fmax.max(fmin * 1.0001);
        let w = self.rect.width().max(1.0) as f64;
        let t = (x - self.rect.left()) as f64 / w;
        fmin * (fmax / fmin).powf(t)
    }

    fn half_height(&self) -> f32 {
        (self.rect.height() / 2.0 - PAD).max(1.0)
    }

    pub fn y(&self, db: f32) -> f32 {
        self.rect.center().y - db / self.db_range * self.half_height()
    }

    pub fn db(&self, y: f32) -> f32 {
        (self.rect.center().y - y) / self.half_height() * self.db_range
    }

    pub fn spec_y(&self, db: f32) -> f32 {
        let t = (-db / self.spec_range).clamp(0.0, 1.0);
        self.rect.top() + t * self.rect.height()
    }

    pub fn pos(&self, freq: f64, db: f32) -> Pos2 {
        Pos2::new(self.x(freq), self.y(db))
    }

    /// Octaves spanned per pixel, for converting drags into frequency ratios.
    pub fn octaves_per_px(&self) -> f64 {
        (self.fmax / self.fmin).log2() / self.rect.width() as f64
    }
}
