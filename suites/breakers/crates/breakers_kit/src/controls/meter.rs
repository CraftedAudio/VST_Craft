//! Analog meters and LEDs.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::f32::consts::FRAC_PI_2;

/// VU reading at full scale.
const VU_MAX_DB: f32 = 3.0;

/// The needle position (0..1 of the scale) for a level in VU (dB relative to the meter's
/// reference). A VU scale is linear in voltage, so -20 sits near the left end and 0 at about
/// 70 % across.
pub fn vu_position(vu_db: f32) -> f32 {
    10f32.powf((vu_db - VU_MAX_DB) / 20.0)
}

/// Mechanical needle ballistics: a damped spring. [`Needle::vu`] follows the VU standard
/// (99 % of a step in 300 ms with about 1.5 % overshoot); feed it the rectified signal level
/// (as a scale position) and it does the averaging a real movement does.
#[derive(Debug, Clone, Copy)]
pub struct Needle {
    position: f32,
    velocity: f32,
    /// Natural frequency in radians per second.
    pub omega: f32,
    /// Damping ratio (1 = critically damped).
    pub damping: f32,
}

impl Needle {
    pub fn new(omega: f32, damping: f32) -> Self {
        Self { position: 0.0, velocity: 0.0, omega, damping }
    }

    pub fn vu() -> Self {
        Self::new(13.0, 0.80)
    }

    pub fn position(&self) -> f32 {
        self.position
    }

    /// Advances by `dt` seconds toward `target` and returns the new position. Stable for any
    /// frame time (it substeps at 1 ms).
    pub fn update(&mut self, target: f32, dt: f32) -> f32 {
        let steps = (dt / 0.001).ceil().clamp(1.0, 200.0) as usize;
        let h = dt.min(0.2) / steps as f32;
        for _ in 0..steps {
            let accel = self.omega * self.omega * (target - self.position) - 2.0 * self.damping * self.omega * self.velocity;
            self.velocity += accel * h;
            self.position += self.velocity * h;
        }
        // The pins stop the needle just past both ends of the scale
        if !(-0.05..=1.08).contains(&self.position) {
            self.position = self.position.clamp(-0.05, 1.08);
            self.velocity = 0.0;
        }
        self.position
    }
}

/// The printed scale of a [`VuMeter`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VuScale {
    /// -20 to +3 VU, linear in voltage (see [`vu_position`]).
    Vu,
    /// 48 dB down to 0 at the right end, spaced logarithmically like compressor meters (see
    /// [`db48_position`]). Used for gain reduction as well as levels below full scale.
    Db48,
    /// 0 to 20 dB of gain reduction, 0 at the right end (see [`gr20_position`]), with the
    /// small amounts spread out, as on console bus compressor meters.
    Gr20,
}

/// The needle position (0..1) for gr dB of gain reduction on a [`VuScale::Gr20`] scale.
pub fn gr20_position(gr: f32) -> f32 {
    1.0 - (gr.clamp(0.0, 24.0) / 20.0).powf(0.7)
}

/// The needle position (0..1) for a level `db_below` dB under the right end of a
/// [`VuScale::Db48`] scale (0 = right end, 48 = left end).
pub fn db48_position(db_below: f32) -> f32 {
    let x = db_below.clamp(0.0, 60.0);
    1.0 - (1.0 + x / 1.5).ln() / (1.0 + 48.0f32 / 1.5).ln()
}

/// A classic VU meter face.
#[derive(Debug, Clone, Copy)]
pub struct VuMeter<'a> {
    pub scale: VuScale,
    pub face: Color32,
    pub ink: Color32,
    pub red: Color32,
    pub needle: Color32,
    pub legend: &'a str,
    /// Backlight glow over the face (0 = off).
    pub backlight: f32,
}

impl Default for VuMeter<'_> {
    fn default() -> Self {
        Self {
            scale: VuScale::Vu,
            face: Color32::from_rgb(236, 222, 180),
            ink: Color32::from_gray(25),
            red: Color32::from_rgb(200, 30, 25),
            needle: Color32::from_gray(15),
            legend: "VU",
            backlight: 0.0,
        }
    }
}

impl VuMeter<'_> {
    /// Draws the meter in `rect` with the needle at `position` (see [`vu_position`] and
    /// [`Needle`]).
    pub fn paint(&self, painter: &Painter, rect: Rect, position: f32) {
        let h = rect.height();
        let corner = CornerRadius::same((h * 0.04) as u8);
        painter.rect_filled(rect.expand(h * 0.04), corner, Color32::from_gray(15));
        painter.rect_filled(rect, corner, self.face);
        if self.backlight > 0.0 {
            painter.circle_filled(rect.center_bottom(), rect.width() * 0.5, Color32::from_rgba_unmultiplied(255, 190, 90, (self.backlight * 45.0) as u8));
        }
        let painter = painter.with_clip_rect(rect);
        let pivot = pos2(rect.center().x, rect.bottom() + h * 0.3);
        let radius = h * 1.15;
        let half = 0.85f32.min((rect.width() * 0.45 / radius).asin());
        let angle = |pos: f32| -FRAC_PI_2 - half + pos.clamp(-0.05, 1.08) * 2.0 * half;
        let at = |pos: f32, r: f32| pivot + Vec2::angled(angle(pos)) * r;

        let arc = |from: f32, to: f32, r: f32| -> Vec<Pos2> { (0..=24).map(|i| at(from + (to - from) * i as f32 / 24.0, r)).collect() };
        let font = FontId::proportional((h * 0.1).max(7.0));
        // (position, label, red, major)
        let marks: Vec<(f32, String, bool, bool)> = match self.scale {
            VuScale::Vu => [-20.0f32, -10.0, -7.0, -5.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0]
                .iter()
                .map(|&db| (vu_position(db), if db > 0.0 { format!("+{}", db as i32) } else { format!("{}", db.abs() as i32) }, db > 0.0, !matches!(db as i32, -2 | -1 | 1 | 2)))
                .collect(),
            VuScale::Db48 => [48.0f32, 36.0, 24.0, 18.0, 12.0, 9.0, 6.0, 3.0, 0.0]
                .iter()
                .map(|&db| (db48_position(db), format!("{}", db as i32), db <= 6.0, !matches!(db as i32, 36 | 18 | 9)))
                .collect(),
            VuScale::Gr20 => [20.0f32, 16.0, 12.0, 8.0, 6.0, 4.0, 3.0, 2.0, 1.0, 0.0]
                .iter()
                .map(|&db| (gr20_position(db), format!("{}", db as i32), false, matches!(db as i32, 20 | 16 | 12 | 8 | 4 | 0)))
                .collect(),
        };
        // Scale arc: ink, then red toward the right end
        let red_from = match self.scale {
            VuScale::Vu => vu_position(0.0),
            VuScale::Db48 => db48_position(6.0),
            VuScale::Gr20 => 1.0,
        };
        let left = marks.first().map_or(0.0, |m| m.0);
        painter.add(Shape::line(arc(left, red_from, radius * 0.78), Stroke::new(h * 0.012, self.ink)));
        if red_from < 1.0 {
            painter.add(Shape::line(arc(red_from, 1.0, radius * 0.78), Stroke::new(h * 0.05, self.red)));
        }
        for (p, text, red, major) in marks {
            let color = if red { self.red } else { self.ink };
            painter.line_segment([at(p, radius * 0.76), at(p, radius * if major { 0.86 } else { 0.82 })], Stroke::new(h * 0.012, color));
            if major {
                painter.text(at(p, radius * 0.94), Align2::CENTER_CENTER, text, font.clone(), color);
            }
        }
        painter.text(pos2(rect.center().x, rect.bottom() - h * 0.22), Align2::CENTER_CENTER, self.legend, FontId::proportional(h * 0.16), self.ink);

        // Needle with a soft shadow
        let base = at(position, radius * 0.25);
        let tip = at(position, radius * 0.95);
        painter.line_segment([base + vec2(h * 0.02, h * 0.03), tip + vec2(h * 0.02, h * 0.03)], Stroke::new(h * 0.012, Color32::from_black_alpha(50)));
        painter.line_segment([base, tip], Stroke::new(h * 0.012, self.needle));
        painter.rect_stroke(rect, corner, Stroke::new(h * 0.02, Color32::from_black_alpha(120)), StrokeKind::Inside);
    }
}

/// A round LED. `level` is the brightness (0 = off, 1 = fully lit).
pub fn led(painter: &Painter, center: Pos2, radius: f32, color: Color32, level: f32) {
    let level = level.clamp(0.0, 1.0);
    painter.circle_filled(center, radius * 1.25, Color32::from_gray(25));
    let off = color.gamma_multiply(0.2);
    let lit = lerp_color(off, color, level);
    painter.circle_filled(center, radius, lit);
    if level > 0.0 {
        painter.circle_filled(center, radius * 2.2, color.gamma_multiply(0.18 * level));
    }
    painter.circle_filled(center - vec2(0.3, 0.35) * radius, radius * 0.35, Color32::from_white_alpha((40.0 + 120.0 * level) as u8));
}

/// A segmented LED meter. `segments` are (threshold dB, color) from the bottom (or left); a
/// segment lights when `level_db` reaches its threshold.
pub fn led_ladder(painter: &Painter, rect: Rect, level_db: f32, segments: &[(f32, Color32)], vertical: bool) {
    let n = segments.len().max(1) as f32;
    for (i, &(threshold, color)) in segments.iter().enumerate() {
        let (a, b) = (i as f32 / n, (i + 1) as f32 / n);
        let seg = if vertical {
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - b * rect.height()), pos2(rect.right(), rect.bottom() - a * rect.height()))
        } else {
            Rect::from_min_max(pos2(rect.left() + a * rect.width(), rect.top()), pos2(rect.left() + b * rect.width(), rect.bottom()))
        };
        let gap = if vertical { seg.height() } else { seg.width() } * 0.15;
        let seg = if vertical { seg.shrink2(vec2(0.0, gap)) } else { seg.shrink2(vec2(gap, 0.0)) };
        let on = level_db >= threshold;
        painter.rect_filled(seg, CornerRadius::same(1), if on { color } else { color.gamma_multiply(0.15) });
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vu_scale_positions() {
        assert!((vu_position(3.0) - 1.0).abs() < 1e-6);
        assert!((vu_position(0.0) - 0.708).abs() < 0.01);
        assert!(vu_position(-20.0) < 0.08);
    }

    #[test]
    fn vu_needle_meets_the_standard() {
        let mut needle = Needle::vu();
        let target = vu_position(0.0);
        let mut t = 0.0;
        let mut reached = None;
        let mut peak = 0.0f32;
        while t < 1.5 {
            let p = needle.update(target, 1.0 / 1000.0);
            t += 1.0 / 1000.0;
            if reached.is_none() && p >= 0.99 * target {
                reached = Some(t);
            }
            peak = peak.max(p);
        }
        let reached = reached.unwrap();
        assert!((0.27..=0.33).contains(&reached), "99 % after {reached} s");
        let overshoot = peak / target - 1.0;
        assert!((0.005..=0.02).contains(&overshoot), "overshoot {overshoot}");
        // Large frame times stay stable
        let mut n = Needle::vu();
        for _ in 0..20 {
            n.update(target, 0.1);
        }
        assert!((n.position() - target).abs() < 1e-3);
    }
}
